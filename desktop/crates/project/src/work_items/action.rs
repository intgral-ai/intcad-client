//! The action boundary: one lock, one staging area, one verified commit.
//!
//! A finished action installs its complete write set, checks the project-owned paths, and records
//! exactly one ordinary commit if the tree changed. A failure keeps the pending bytes and the old
//! bytes outside tracked paths so a person can inspect and retry the same action.
//!
//! Threat model (narrowed):
//! 1. Writes are contained: nothing Work Items creates or writes under `.git` (including Git's
//!    worktree admin directories) or in the worktree follows a symlink, junction or other
//!    reparse point, and nothing is written outside `.git/intcad-work-items/`, the Git admin
//!    directory of a worktree this app created, or the selected worktree files.
//! 2. Worktree file contents that can enter a commit are read only through the contained
//!    no-follow reader.
//! 3. Private state (journals, receipts, reviews, checkpoints) is trusted only as hints: a
//!    crafted record cannot cause a write outside (1). Reads of private state may follow Git's
//!    own layout like Git itself does (alternates, gitdir files); that is out of scope.
//! 4. Concurrent external Git commands during cleanup are out of scope.
//!
//! Git configuration is trusted only from the person's own `system`, `global` and `command`
//! scopes, as Git itself treats them. Configuration stored in the repository (`local` and
//! `worktree`, including files those scopes include) is content placed there by someone else;
//! it may not name a filter, merge driver, monitor or hook that Work Items runs.
//!
//! This model covers static content placed in `.git` or the worktree by someone else. A
//! concurrently running malicious process with the user's privileges (for example swapping a
//! parent directory between a check and its use) is out of scope. The legacy Tickets store
//! (`project/tickets.rs`) and project creation into a freshly created folder (`project/mod.rs`)
//! are outside the Work Items model. Delivery-undo scratch files live in the system temp
//! directory by design.

use std::collections::BTreeMap;
use std::fmt;
use std::io::Write;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::format::{self, FormatError};
use super::git::{Git, GitError, RefUpdate, StatusEntry, UNSAFE_CHECKOUT_CONFIG};
use super::lock::{Lock, LockError, Presence};

/// The live writer predicate an admitted window write carries to the shared record boundary.
/// The window builds it from the writer it captured at admission; the boundary calls it just
/// before the first object is created.
pub type WriteAdmission = std::sync::Arc<dyn Fn() -> bool + Send + Sync>;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// Every live window write scope, keyed by the token its `Git` handles carry. A handle moved to
/// another thread still names its scope; once the scope ends the token is gone and the boundary
/// fails closed.
static WINDOW_WRITES: OnceLock<Mutex<std::collections::BTreeMap<u64, WriteAdmission>>> =
    OnceLock::new();
static NEXT_WINDOW_WRITE: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static WINDOW_WRITE: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
    /// Per-thread so concurrent tests cannot reset or inflate one another's proof.
    #[cfg(any(test, feature = "test-support"))]
    static ADMISSION_CHECKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Whether a pending publication journal names `commit` (its install may already have changed
/// the checkout, so a read-back must not call that "no effect").
pub(super) fn journal_matches_commit(git: &Git, commit: &str) -> Result<bool, GitError> {
    let directory = git.private("journal")?;
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(GitError::Repository(error.to_string())),
    };
    for entry in entries {
        let entry = entry.map_err(|error| GitError::Repository(error.to_string()))?;
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
            continue;
        }
        let bytes = std::fs::read(&path).map_err(|error| GitError::Repository(error.to_string()))?;
        let value: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|error| GitError::Repository(error.to_string()))?;
        if value.get("commit").and_then(serde_json::Value::as_str) == Some(commit)
            || value.get("publication").and_then(|publication| publication.get("new"))
                .and_then(serde_json::Value::as_str) == Some(commit)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn window_writes() -> &'static Mutex<std::collections::BTreeMap<u64, WriteAdmission>> {
    WINDOW_WRITES.get_or_init(|| Mutex::new(std::collections::BTreeMap::new()))
}

fn window_write_admission(token: u64) -> Option<WriteAdmission> {
    window_writes().lock().ok()?.get(&token).cloned()
}

/// The token a `Git` handle opened now would carry. `None` outside a window write.
pub(crate) fn current_window_write() -> Option<u64> {
    WINDOW_WRITE.with(std::cell::Cell::get)
}

/// The predicate installed for this thread's window write. The delivery writer uses it for its
/// own pre-object checks.
pub(crate) fn current_write_admission() -> Option<WriteAdmission> {
    window_write_admission(current_window_write()?)
}

/// Refuse a record write whose admitted writer is no longer authorized. A handle opened inside
/// a window write carries its scope token; the token is honored on any thread while the scope
/// is live, and a token whose scope has ended fails closed.
pub(crate) fn require_write_admission(git: &Git) -> Result<(), ActionError> {
    let Some(token) = git.window_write() else {
        return Ok(());
    };
    #[cfg(any(test, feature = "test-support"))]
    ADMISSION_CHECKS.with(|count| count.set(count.get() + 1));
    let Some(admit) = window_write_admission(token) else {
        // The scope ended (or the write reached this boundary on another thread after it
        // ended). Never run a window write unchecked.
        return Err(ActionError::Verification(
            "the original writer is no longer authorized".into(),
        ));
    };
    if admit() {
        Ok(())
    } else {
        Err(ActionError::Verification(
            "the original writer is no longer authorized".into(),
        ))
    }
}

/// Host tests: how many window-write boundaries consulted their admitted writer.
#[cfg(any(test, feature = "test-support"))]
pub fn test_admission_checks() -> usize {
    ADMISSION_CHECKS.with(std::cell::Cell::get)
}

/// Host tests: reset the boundary counter.
#[cfg(any(test, feature = "test-support"))]
pub fn reset_test_admission_checks() {
    ADMISSION_CHECKS.with(|count| count.set(0));
}

/// Run one window record write with its admitted writer. Nested scopes restore the previous
/// scope, so the boundary never sees a stale token.
pub fn with_write_admission<T>(admit: &WriteAdmission, run: impl FnOnce() -> T) -> T {
    let token = NEXT_WINDOW_WRITE.fetch_add(1, Ordering::Relaxed);
    window_writes().lock().unwrap().insert(token, admit.clone());
    let previous = WINDOW_WRITE.with(|slot| slot.replace(Some(token)));
    struct Restore {
        previous: Option<u64>,
        token: u64,
    }
    impl Drop for Restore {
        fn drop(&mut self) {
            let _ = window_writes().lock().map(|mut scopes| scopes.remove(&self.token));
            WINDOW_WRITE.with(|slot| slot.replace(self.previous));
        }
    }
    let _restore = Restore { previous, token };
    run()
}

/// Why an action was not recorded.
#[derive(Debug)]
pub enum ActionError {
    /// Git was unavailable or refused a command.
    Git(GitError),
    /// Another writer holds the lock.
    Lock(LockError),
    /// The repository configuration would rewrite or merge content implicitly.
    UnsafeConfiguration(Vec<String>),
    /// The work tree has only saved changes Record now can record.
    Dirty(Vec<StatusEntry>),
    /// The work tree has changes IntCAD did not make or cannot record from here.
    OtherChanges(Vec<StatusEntry>),
    /// The work tree is in an unfinished merge, rebase or conflict state from outside IntCAD.
    UnfinishedChanges(Vec<StatusEntry>),
    /// Git has no identity to author a commit.
    Identity(String),
    /// A path is not a safe repository-relative path.
    Path(String),
    /// A work-tree path is not a regular file inside the repository.
    UnsafeFile(String),
    /// The repository's attributes would convert a checked-out file's bytes.
    UnsupportedCheckout(String),
    /// Files could not be staged or installed.
    Io(String),
    /// The commit did not contain the staged bytes.
    Verification(String),
    /// The owner's live guards refused the action before anything was written.
    Refused { reason: super::RefusalReason, message: String },
    /// The ref moved after the caller read the tip it reviewed.
    RefMoved {
        ref_name: String,
        expected: String,
        found: String,
    },
    /// A definition could not be serialized.
    Format(FormatError),
}

impl fmt::Display for ActionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Git(error) => write!(f, "{error}"),
            Self::Lock(error) => write!(f, "{error}"),
            Self::UnsafeConfiguration(found) => {
                write!(
                    f,
                    "this repository configures content rewriting or merge drivers ({}); Work Items will not record while they are active",
                    found.join("; ")
                )
            }
            Self::Dirty(entries) => write!(
                f,
                "the project has saved changes that are not recorded ({}); record them before recording new work",
                status_list(entries)
            ),
            Self::OtherChanges(entries) => write!(
                f,
                "the project folder has changes IntCAD did not make or cannot record from here ({}); finish or put them back before recording new work",
                status_list(entries)
            ),
            Self::UnfinishedChanges(entries) => write!(
                f,
                "the project folder is in an unfinished merge, rebase or conflict state ({}); finish or undo it outside IntCAD before recording new work",
                status_list(entries)
            ),
            Self::Identity(message) => write!(f, "Git has no author identity: {message}"),
            Self::Path(path) => write!(f, "`{path}` is not a safe repository-relative path"),
            Self::UnsafeFile(message) => write!(f, "{message}"),
            Self::UnsupportedCheckout(message) => write!(f, "{message}"),
            Self::Io(message) => write!(f, "{message}"),
            Self::Verification(message) => write!(f, "{message}"),
            Self::Refused { message, .. } => write!(f, "{message}"),
            Self::RefMoved {
                ref_name,
                expected,
                found,
            } => write!(
                f,
                "`{ref_name}` moved from {expected} to {found}; reload the item before recording"
            ),
            Self::Format(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ActionError {}

pub(super) fn status_list(entries: &[StatusEntry]) -> String {
    entries
        .iter()
        .take(8)
        .map(|entry| format!("{} {}", entry.code, entry.path))
        .collect::<Vec<_>>()
        .join(", ")
}

/// What a dirty checkout can offer the person. `Recordable` is exactly the set
/// `record_current` accepts; `Unfinished` is an outside merge/rebase/conflict state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DirtyKind {
    Recordable,
    Other,
    Unfinished,
    Interrupted,
}

fn unmerged_status(code: &str) -> bool {
    matches!(code, "DD" | "AU" | "UD" | "UA" | "DU" | "AA" | "UU")
}

/// Reuse the caller's status and budget. Unbounded writer routes get a small read budget
/// for this classification, independent of their write transaction.
pub(super) fn classify_dirty(git: &Git, entries: &[StatusEntry]) -> Result<DirtyKind, GitError> {
    classify_dirty_except(git, entries, None)
}

fn classify_dirty_except(git: &Git, entries: &[StatusEntry], own_journal: Option<&Path>) -> Result<DirtyKind, GitError> {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let bounded;
    let git = if git.has_history_budget() {
        git
    } else {
        bounded = git.bounded_reads(until, 64);
        &bounded
    };
    if journal_pending_except(git, until, own_journal)? {
        return Ok(DirtyKind::Interrupted);
    }
    if entries.iter().any(|entry| unmerged_status(&entry.code)) || checkout_operation_active(git)
        .map_err(|error| GitError::CheckoutRead(error.to_string()))?
    {
        return Ok(DirtyKind::Unfinished);
    }
    if entries.is_empty() || entries.iter().any(|entry| entry.code != " M") {
        return Ok(DirtyKind::Other);
    }
    let recordable = recordable_entries(git, entries.iter().cloned())
        .map_err(|error| GitError::CheckoutRead(error.to_string()))?;
    if recordable.len() == entries.len() {
        Ok(DirtyKind::Recordable)
    } else {
        Ok(DirtyKind::Other)
    }
}

pub(super) fn dirty_action(git: &Git, entries: Vec<StatusEntry>) -> ActionError {
    dirty_action_except(git, entries, None)
}

fn dirty_action_except(git: &Git, entries: Vec<StatusEntry>, own_journal: Option<&Path>) -> ActionError {
    match classify_dirty_except(git, &entries, own_journal) {
        Ok(DirtyKind::Recordable) => ActionError::Dirty(entries),
        Ok(DirtyKind::Other) => ActionError::OtherChanges(entries),
        Ok(DirtyKind::Unfinished) => ActionError::UnfinishedChanges(entries),
        Ok(DirtyKind::Interrupted) => GitError::InterruptedAction("an earlier Work Items action still has a journal".into()).into(),
        Err(error) => error.into(),
    }
}

impl ActionError {
    /// A refusal with its closed-set person-facing summary.
    pub(crate) fn refused(reason: super::RefusalReason, message: impl Into<String>) -> Self {
        Self::Refused { reason, message: message.into() }
    }

    /// Whether the refusal comes from Git having no author identity, through either origin.
    pub fn is_identity(&self) -> bool {
        match self {
            Self::Identity(_) => true,
            Self::Git(error) => error.is_identity(),
            _ => false,
        }
    }
}

impl From<GitError> for ActionError {
    fn from(error: GitError) -> Self {
        Self::Git(error)
    }
}
impl From<LockError> for ActionError {
    fn from(error: LockError) -> Self {
        Self::Lock(error)
    }
}
impl From<FormatError> for ActionError {
    fn from(error: FormatError) -> Self {
        Self::Format(error)
    }
}

/// What one finished action recorded.
#[derive(Clone, Debug, PartialEq)]
pub struct ActionResult {
    /// The commit that now holds the action, or the base commit when the tree did not change.
    pub commit: String,
    /// The tree of that commit.
    pub tree: String,
    /// Repository-relative paths in the write set.
    pub paths: Vec<String>,
    /// Whether a new commit was made.
    pub recorded: bool,
}

/// A saved design file, captured immediately after the Engine wrote it.
///
/// The blob is already present in the repository object database; nothing in the work tree
/// or index has changed. The desktop save worker takes this snapshot before it reports the
/// save as finished, then hands it to [`record_saved`] on a background job.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedSnapshot {
    /// The canonical project root, which is also the Git top-level.
    pub root: PathBuf,
    /// The repository-relative path of the saved design.
    pub path: String,
    /// The Git blob of the bytes the save wrote.
    pub blob: String,
    /// The branch tip the save was made on.
    pub base_commit: String,
    /// The full local branch ref, such as `refs/heads/main`.
    pub branch_ref: String,
}

/// What an adoption attempt did with one or more saved files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum RecordOutcome {
    /// The saved bytes are now one local commit on the branch.
    Recorded {
        /// The new commit.
        commit: String,
        /// Its tree.
        tree: String,
        /// The repository-relative paths it changed.
        paths: Vec<String>,
        /// Set when the commit landed but its journal could not be removed. Ordinary writes stay
        /// blocked until `recover` retires it; the bytes are recorded and must not be saved again
        /// just because of this warning.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        warning: Option<String>,
    },
    /// The saved bytes already match the branch tip; nothing was committed.
    NoChange,
    /// A newer write replaced the file after the snapshot; the newer save records it.
    Superseded,
    /// The save was not recorded, and the work tree was left as saved.
    NotRecorded {
        /// A person-readable explanation, including any other changed paths.
        reason: String,
        /// The ref advanced, but a later read could not verify the result. This is a
        /// may-have-written outcome, not a refusal before writing.
        #[serde(default)]
        published: bool,
        /// The typed situation the page renders with the reason.
        #[serde(default)]
        situation: super::Situation,
        /// Whether taking a fresh snapshot and retrying can succeed.
        retryable: bool,
        /// Git refused only because the repository has no author identity. A typed flag, never
        /// a message test: the page offers the one identity form for exactly this refusal.
        #[serde(default)]
        identity: bool,
    },
}

/// One file in a write set, kept for recovery.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct JournalPath {
    path: String,
    new_sha256: String,
    old_sha256: Option<String>,
    old_exists: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    old_symlink: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    new_symlink: bool,
    /// The Git blob an adoption records at this path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    object: Option<String>,
    /// The Git blob the baseline holds at this path, if it held one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    old_object: Option<String>,
    /// The baseline mode of a tracked adoption path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    old_mode: Option<String>,
}

fn is_false(value: &bool) -> bool { !*value }

/// Which writer produced a journal. Older journals have no kind and are installs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum JournalKind {
    /// `Writer::commit`: the writer installs its own bytes, then commits.
    #[default]
    Install,
    /// A saved design written by the Engine is adopted through the index only.
    Adoption,
}

/// One saved byte file in a recovery archive. The filename is the digest, never the journal
/// path: a Windows-normalized path could otherwise address a different file on archive.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct ArchiveFile {
    path: String,
    sha256: String,
    mode: String,
    kind: String,
    label: String,
}

/// The manifest kept beside the flat digest files. One writer and one manifest format serve
/// both saved-design adoption archives and install/publication archives.
///
/// Compatibility choice: recovery never reads an archived directory. Archives written by the
/// previous `old/<path>` / `new/<path>` layout therefore remain untouched as manual artifacts;
/// only the active journal plus staging/backups are read while resolving an action. New
/// archives are self-describing through this manifest.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct ArchiveManifest {
    action: String,
    files: Vec<ArchiveFile>,
    journal: Journal,
}

/// The refs a publication-to-checkout must still update when recovery finishes it.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct PublicationGuard {
    reference: String,
    old: String,
    new: String,
    #[serde(default)]
    verify: Vec<(String, String)>,
}

/// The record written before any destination is replaced.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Journal {
    #[serde(default)]
    kind: JournalKind,
    action: String,
    branch: String,
    base: String,
    commit: Option<String>,
    tree: Option<String>,
    paths: Vec<JournalPath>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    import_refs: Option<Vec<(String, String)>>,
    /// Present for a publication that installs a checked-out target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    publication: Option<PublicationGuard>,
    started_unix_nanos: u128,
}

/// A writer that holds the project lock for one action.
#[derive(Debug)]
pub struct Writer<'a> {
    git: &'a Git,
    lock: Lock,
    base: String,
    branch: String,
}

impl<'a> Writer<'a> {
    /// Take the lock and verify that the repository may record an action right now.
    pub fn begin(git: &'a Git) -> Result<Self, ActionError> {
        let lock = Lock::acquire(git)?;
        require_checkout_idle(git, CheckoutAdmission::HoldingLock)?;
        if !git.has_head()? {
            return Err(ActionError::Io(
                "the project has no baseline commit; commit its files before recording Work Items"
                    .into(),
            ));
        }
        let unsafe_configuration = git.unsafe_configuration()?;
        if !unsafe_configuration.is_empty() {
            return Err(ActionError::UnsafeConfiguration(unsafe_configuration));
        }
        let dirty = git.blocking_status().map_err(|error| GitError::CheckoutRead(error.to_string()))?;
        if !dirty.is_empty() {
            return Err(dirty_action(git, dirty));
        }
        let (branch, base) = git.branch_tip()?;
        git.require_identity()?;
        Ok(Self {
            git,
            lock,
            base,
            branch,
        })
    }

    /// The lock this writer holds.
    pub fn lock(&self) -> &Lock {
        &self.lock
    }
    /// The branch this writer advances.
    pub fn branch(&self) -> &str {
        &self.branch
    }
    /// The commit the action starts from.
    pub fn base(&self) -> &str {
        &self.base
    }

    /// Install and record one write set. `changes` are `(path, Some(bytes))` writes or
    /// `(path, None)` deletions.
    pub fn commit(
        &mut self,
        message: &str,
        changes: &[(String, Option<Vec<u8>>)],
    ) -> Result<ActionResult, ActionError> {
        require_checkout_idle(self.git, CheckoutAdmission::HoldingLock)?;
        if changes.is_empty() {
            return Err(ActionError::Io(
                "an action with no file changes cannot be recorded".into(),
            ));
        }
        for (path, _) in changes {
            safe_path(path)?;
            if self.git.runtime_only(path) {
                return Err(ActionError::Path(format!(
                    "`{path}` is runtime state, not project work; it is never committed"
                )));
            }
        }
        let action = format::new_id();
        let staging = self.git.private(&format!("staging/{action}"))?;
        let install_files = self.git.private(&format!("install/{action}"))?;
        let backups = self.git.private(&format!("backups/{action}"))?;
        let journal_dir = self.git.private("journal")?;
        let journal_path = journal_dir.join(format!("{action}.json"));

        let mut entries = Vec::with_capacity(changes.len());
        let mut staged = Vec::with_capacity(changes.len());
        for (path, bytes) in changes {
            let destination = self.git.root().join(path);
            let old = std::fs::read(&destination).ok();
            if let Some(bytes) = &old {
                write_synced(&backups.join(path), bytes)?;
            }
            entries.push(JournalPath {
                path: path.clone(),
                new_sha256: bytes
                    .as_ref()
                    .map(|bytes| sha256(bytes))
                    .unwrap_or_default(),
                old_sha256: old.as_ref().map(|bytes| sha256(bytes)),
                old_exists: old.is_some(),
                old_symlink: false,
                new_symlink: false,
                object: None,
                old_object: None,
                old_mode: None,
            });
            // The installation consumes its copy. Recovery still needs the full write set.
            let stage = if let Some(bytes) = bytes {
                write_synced(&staging.join(path), bytes)?;
                let stage = install_files.join(path);
                write_synced(&stage, bytes)?;
                Some(stage)
            } else {
                None
            };
            staged.push(Staged {
                path: path.clone(),
                stage,
                destination,
            });
        }

        let mut journal = Journal {
            kind: JournalKind::Install,
            action: action.clone(),
            branch: self.branch.clone(),
            base: self.base.clone(),
            commit: None,
            tree: None,
            paths: entries,
            import_refs: None,
            publication: None,
            started_unix_nanos: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0),
        };
        write_json(&journal_path, &journal)?;

        let outcome = (|| -> Result<ActionResult, ActionError> {
            let dirty = self.git.blocking_status().map_err(|error| GitError::CheckoutRead(error.to_string()))?;
            if !dirty.is_empty() {
                // This action has written its own journal but has not installed anything.
                return Err(dirty_action_except(self.git, dirty, Some(&journal_path)));
            }
            if !original_is_intact(self.git, &journal, &backups)? {
                return Err(ActionError::Verification(
                    "the project no longer matches the captured branch and index; inspect the pending action before retrying".into(),
                ));
            }
            #[cfg(test)]
            tests::interrupt_at("before-install");
            install(self.git.root(), &staged)?;
            let mut add_args: Vec<String> = vec!["add".into(), "-A".into(), "--".into()];
            for (path, _) in changes {
                add_args.push(format!(":(literal){path}"));
            }
            let output = self.git.output(&add_args)?;
            if !output.status.success() {
                return Err(ActionError::Io(format!(
                    "`git add` failed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                )));
            }
            let tree = self.git.text(&["write-tree"])?;
            let base_tree = self.git.commit_tree(&self.base)?;
            if tree == base_tree {
                return Ok(ActionResult {
                    commit: self.base.clone(),
                    tree,
                    paths: changes.iter().map(|(path, _)| path.clone()).collect(),
                    recorded: false,
                });
            }
            let message = if message.lines().any(|line| line.starts_with("Work-Items-")) {
                // Keep the actor trailers in the final trailer paragraph; the action id follows
                // them and is ignored by the actor reader.
                format!("{message}Work-Items-Action: {action}\n")
            } else {
                format!("{message}\n\nWork-Items-Action: {action}\n")
            };
            let commit =
                self.git
                    .commit_object(&tree, std::slice::from_ref(&self.base), &message)?;
            journal.commit = Some(commit.clone());
            journal.tree = Some(tree.clone());
            write_json(&journal_path, &journal)?;
            let update = RefUpdate {
                name: format!("refs/heads/{}", self.branch),
                new: commit.clone(),
                old: self.base.clone(),
            };
            self.verify(&commit, changes)?;
            if self.git.text(&["write-tree"])? != tree {
                return Err(ActionError::Verification("the index changed before publication; inspect the pending action before retrying".into()));
            }
            #[cfg(test)]
            tests::interrupt_at("before-ref");
            self.git.update_ref(&update)?;
            #[cfg(test)]
            tests::interrupt_at("after-ref");
            if self.git.resolve(&format!("refs/heads/{}", self.branch))? != commit {
                return Err(ActionError::Verification(format!(
                    "the branch `{}` did not advance to {commit}",
                    self.branch
                )));
            }
            Ok(ActionResult {
                commit,
                tree,
                paths: changes.iter().map(|(path, _)| path.clone()).collect(),
                recorded: true,
            })
        })();

        let _ = std::fs::remove_dir_all(&install_files);
        match outcome {
            Ok(result) => {
                let _ = std::fs::remove_file(&journal_path);
                let _ = std::fs::remove_dir_all(&staging);
                let _ = std::fs::remove_dir_all(&backups);
                Ok(result)
            }
            // External Git does not hold our lock. Do not overwrite worktree files or the index
            // in an error handler: leave the complete journal for explicit recovery.
            Err(error) => Err(error),
        }
    }

    /// Verify that the candidate contains the selected bytes and no unrelated change.
    fn verify(
        &self,
        commit: &str,
        changes: &[(String, Option<Vec<u8>>)],
    ) -> Result<(), ActionError> {
        let delta = self.git.output(&["diff-tree", "-r", "-z", "--no-renames", "--name-only", &self.base, commit])?;
        if !delta.status.success() {
            return Err(ActionError::Verification("could not verify the candidate against the action baseline".into()));
        }
        for path in delta.stdout.strip_suffix(b"\0").unwrap_or(&delta.stdout).split(|&byte| byte == 0) {
            if !path.is_empty() && !changes.iter().any(|(selected, _)| selected.as_bytes() == path) {
                return Err(ActionError::Verification(format!(
                    "the index contains an unrelated change to `{}`; it was not published",
                    String::from_utf8_lossy(path)
                )));
            }
        }
        for (path, bytes) in changes {
            match bytes {
                Some(bytes) => {
                    if self.git.blob(commit, path)?.as_deref() != Some(bytes.as_slice()) {
                        return Err(ActionError::Verification(format!(
                            "the commit `{commit}` does not hold the staged bytes at `{path}`"
                        )));
                    }
                }
                None => {
                    if self.git.blob(commit, path)?.is_some() {
                        return Err(ActionError::Verification(format!(
                            "the commit `{commit}` still holds `{path}` after its deletion"
                        )));
                    }
                }
            }
        }
        Ok(())
    }

}

/// Refuse while a journal is unfinished. The caller must run [`recover`] first and then retry;
/// this refusal is not retryable by itself, so adoption reports it with `retryable: false`.
pub(super) fn require_no_unfinished_action(git: &Git) -> Result<(), ActionError> {
    inspect_journal(git, None)
}

/// The native delivery owner shares its ref-transaction deadline with this
/// inventory. As with bounded Git reads, this is not an OS filesystem timeout.
pub(super) fn require_no_unfinished_action_bounded(
    git: &Git, until: std::time::Instant,
) -> Result<(), ActionError> {
    inspect_journal(git, Some(until))
}

fn inspect_journal(git: &Git, until: Option<std::time::Instant>) -> Result<(), ActionError> {
    const MAX_ENTRIES: usize = 1024;
    let check_time = || {
        if until.is_some_and(|until| std::time::Instant::now() >= until) {
            return Err(ActionError::Git(GitError::ReadLimited));
        }
        Ok(())
    };
    check_time()?;
    let path = git.private_read_path("journal");
    for directory in [path.parent().expect("private journal has a parent"), path.as_path()] {
        match std::fs::symlink_metadata(directory) {
            Ok(metadata) if metadata.is_dir() && !metadata_is_reparse(&metadata) => {}
            Ok(_) => return Err(ActionError::Io(format!("expected a private directory at {}", directory.display()))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return check_time(),
            Err(error) => return Err(ActionError::Io(error.to_string())),
        }
    }
    for (index, entry) in std::fs::read_dir(path).map_err(|error| ActionError::Io(error.to_string()))?.enumerate() {
        check_time()?;
        if until.is_some() && index >= MAX_ENTRIES {
            return Err(GitError::ReadLimited.into());
        }
        let entry = entry.map_err(|error| ActionError::Io(error.to_string()))?;
        if entry.path().extension().is_some_and(|extension| extension == "json") {
            return Err(GitError::InterruptedAction(
                "an unfinished action needs recovery before recording more work".into(),
            ).into());
        }
    }
    check_time()
}

pub(super) fn current_ref(git: &Git, reference: &str) -> bool {
    git.text(&["symbolic-ref", "--quiet", "HEAD"]).is_ok_and(|head| head == reference)
}

pub(super) fn ensure_target_checkout(git: &Git, reference: &str) -> Result<(), ActionError> {
    let listings = git.text(&["worktree", "list", "--porcelain"])?;
    let checked_out = listings.lines().filter(|line| line.strip_prefix("branch ") == Some(reference)).count();
    if checked_out > usize::from(current_ref(git, reference)) {
        return Err(ActionError::Verification(format!(
            "`{reference}` is checked out in another worktree; finish the operation in that checkout"
        )));
    }
    if reference.starts_with("refs/heads/") && worktree_operation_owns(git, reference)? {
        return Err(ActionError::Verification(format!(
            "`{reference}` belongs to an in-progress rebase or bisect; finish that operation before publishing"
        )));
    }
    Ok(())
}

fn worktree_operation_owns(git: &Git, reference: &str) -> Result<bool, ActionError> {
    inspect_worktree_operations(git, reference, None)
}

/// Native delivery publication also needs to bound marker reads in the
/// authorization callback, not just the Git children it starts.
pub(super) fn bounded_worktree_operation_owns(
    git: &Git, reference: &str, until: std::time::Instant,
) -> Result<bool, ActionError> {
    inspect_worktree_operations(git, reference, Some(until))
}

fn inspect_worktree_operations(git: &Git, reference: &str, until: Option<std::time::Instant>) -> Result<bool, ActionError> {
    let budget = || ActionError::Verification("could not verify worktree operations within the publication budget".into());
    let within = || {
        if until.is_some_and(|until| std::time::Instant::now() >= until) { Err(budget()) } else { Ok(()) }
    };
    let common = git.root().join(git.text(&["rev-parse", "--git-common-dir"])?);
    let mut registrations = vec![common.clone()];
    match std::fs::read_dir(common.join("worktrees")) {
        Ok(entries) => {
            for (index, entry) in entries.enumerate() {
                within()?;
                if until.is_some() && index >= 1024 { return Err(budget()); }
                let entry = entry.map_err(|error| ActionError::Io(error.to_string()))?;
                let kind = entry.file_type().map_err(|error| ActionError::Io(error.to_string()))?;
                if kind.is_dir() {
                    registrations.push(entry.path());
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(ActionError::Io(error.to_string())),
    }
    let short = reference.strip_prefix("refs/heads/").unwrap_or(reference);
    for registration in registrations {
        for marker in ["rebase-merge/head-name", "rebase-apply/head-name", "BISECT_START"] {
            within()?;
            match read_worktree_marker(&registration, marker, until.is_some()) {
                Ok(branch) if branch.trim_end_matches(['\r', '\n']) == reference
                    || (marker == "BISECT_START" && branch.trim_end_matches(['\r', '\n']) == short) => return Ok(true),
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(ActionError::Io(format!("could not check `{marker}`: {error}"))),
            }
        }
        within()?;
        match read_worktree_marker(&registration, "rebase-merge/update-refs", until.is_some()) {
            Ok(pending) => {
                let mut rows = pending.lines();
                let object_id = |id: &str| matches!(id.len(), 40 | 64) && id.bytes().all(|byte| byte.is_ascii_hexdigit());
                while let Some(branch) = rows.next() {
                    if branch == reference {
                        return Ok(true);
                    }
                    if !branch.starts_with("refs/heads/")
                        || !rows.next().is_some_and(object_id)
                        || !rows.next().is_some_and(object_id)
                    {
                        return Err(ActionError::Verification("could not verify the in-progress rebase ref queue".into()));
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(ActionError::Io(format!("could not check the in-progress rebase ref queue: {error}"))),
        }
    }
    Ok(false)
}

fn read_worktree_marker(registration: &Path, marker: &str, bounded: bool) -> std::io::Result<String> {
    let path = registration.join(marker);
    if !bounded {
        return std::fs::read_to_string(path);
    }
    use std::io::{Error, ErrorKind, Read};
    let invalid = || Error::new(ErrorKind::InvalidData, "expected a small, regular Git operation marker");
    if let Some((dir, _)) = marker.split_once('/')
        && !std::fs::symlink_metadata(registration.join(dir))?.is_dir()
    {
        return Err(invalid());
    }
    let metadata = std::fs::symlink_metadata(&path)?;
    const MAX: u64 = 64 * 1024;
    if !metadata.is_file() || metadata.len() > MAX {
        return Err(invalid());
    }
    let mut text = String::new();
    std::fs::File::open(path)?.take(MAX + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MAX { return Err(invalid()); }
    Ok(text)
}

pub(super) fn require_no_publication_hooks(git: &Git) -> Result<(), ActionError> {
    if let Some(entry) = git
        .untrusted_configuration(r"^core\.hooksPath$")?
        .first()
    {
        return Err(ActionError::Verification(format!(
            "this repository's {} Git configuration defines `core.hooksPath`; Work Items will not run it",
            entry.scope
        )));
    }
    let hooks = git.common_dir()?.join("hooks");
    for hook in ["reference-transaction", "post-index-change"] {
        match std::fs::symlink_metadata(hooks.join(hook)) {
            Ok(_) => return Err(ActionError::Verification(format!("the Git `{hook}` hook prevents Work Items publication"))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(ActionError::Io(error.to_string())),
        }
    }
    Ok(())
}

/// What a target publication actually did, sampled while the writer lock was held.
pub(super) struct TargetPublication {
    pub checked_out: bool,
    /// The work-tree paths installed by a checked-out publication; empty otherwise.
    pub paths: Vec<String>,
}

/// Publish locally without switching checkouts. The caller holds the writer lock.
pub(super) fn publish_target(git: &Git, update: RefUpdate, expected: &[(&str, &str)]) -> Result<(), ActionError> {
    publish_target_outcome(git, update, expected).map(|_| ())
}

/// Publish and report the decision and installed write set for this exact attempt.
pub(super) fn publish_target_outcome(
    git: &Git, update: RefUpdate, expected: &[(&str, &str)],
) -> Result<TargetPublication, ActionError> {
    publish_target_tracked(git, update, expected, || Ok(()))
}

pub(super) fn publish_target_tracked(
    git: &Git, update: RefUpdate, expected: &[(&str, &str)], begin: impl FnOnce() -> Result<(), ActionError>,
) -> Result<TargetPublication, ActionError> {
    require_no_publication_hooks(git)?;
    ensure_target_checkout(git, &update.name)?;
    if current_ref(git, &update.name) {
        let paths = publish_checkout_tracked(git, &update, expected, None, || Ok(()), begin)?;
        Ok(TargetPublication { checked_out: true, paths })
    } else {
        require_no_unfinished_action(git)?;
        begin()?;
        require_write_admission(git)?;
        if expected.is_empty() {
            git.update_ref(&update)?;
        } else {
            git.update_refs_guarded(&[update], expected)?;
        }
        Ok(TargetPublication { checked_out: false, paths: Vec::new() })
    }
}

/// The desktop panel has no live-session reconciliation authority. Even its
/// own checkout must not have the task checked out when it takes this route.
/// As with other Work Items writes, callers must keep exclusive editing
/// access. An external `git checkout` does not take our project lock or
/// change the branch OID, so it cannot be serialized by the ref transaction.
pub(super) fn publish_unchecked_out_target(git: &Git, update: RefUpdate, expected: &[(&str, &str)]) -> Result<(), ActionError> {
    require_no_unfinished_action(git)?;
    require_no_publication_hooks(git)?;
    ensure_target_checkout(git, &update.name)?;
    if current_ref(git, &update.name) {
        return Err(ActionError::refused(super::RefusalReason::PublishOpenTask,
            "switch off the task branch before publishing from Tickets"));
    }
    git.update_refs_guarded(&[update], expected).map_err(Into::into)
}

/// Publish an existing commit to this checked-out branch. The caller holds the writer lock.
#[cfg(test)]
pub(super) fn publish_checked_out(git: &Git, update: &RefUpdate, expected: &[(&str, &str)]) -> Result<Vec<String>, ActionError> {
    publish_checkout(git, update, expected, None, || Ok(()))
}

/// Install the import receipt, then create the tasks and advance the base in one transaction.
/// The caller holds the shared writer lock.
pub(super) fn publish_import(
    git: &Git, base: &RefUpdate, tasks: &[RefUpdate],
) -> Result<(), ActionError> {
    require_no_publication_hooks(git)?;
    publish_checkout(git, base, &[], Some(tasks), || Ok(()))?;
    Ok(())
}

pub(super) fn checkout_operation_active(git: &Git) -> Result<bool, ActionError> {
    // These markers belong to the individual checkout, including a linked worktree.
    // Git already reported that checkout's absolute metadata directory when it opened.
    for marker in ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "REBASE_HEAD",
        "rebase-merge", "rebase-apply", "sequencer", "BISECT_START"] {
        let path = git.git_dir().join(marker);
        match std::fs::symlink_metadata(path) {
            Ok(_) => return Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(ActionError::Io(error.to_string())),
        }
    }
    Ok(false)
}

#[derive(Clone, Copy)]
pub(super) enum CheckoutAdmission<'a> {
    BeforeLock,
    HoldingLock,
    OwnJournal(&'a Path),
    Recovery,
}

fn record_journal_refusal(git: &Git, admission: CheckoutAdmission<'_>) -> ActionError {
    if matches!(admission, CheckoutAdmission::BeforeLock) {
        match Lock::presence(git) {
            Ok(Presence::Live { pid }) => {
                let path = match git.common_dir() {
                    Ok(common) => common.join("intcad-work-items/lock/writer.lock"),
                    Err(error) => return GitError::CheckoutRead(error.to_string()).into(),
                };
                return LockError::Busy { pid, path }.into();
            }
            Ok(Presence::None | Presence::Stale { .. }) => {}
            Err(error) => return GitError::CheckoutRead(error.to_string()).into(),
        }
    }
    // Once we hold the lock, its live marker is ours. Any journal still blocks the write.
    GitError::InterruptedAction("an unfinished action needs recovery before recording more work".into()).into()
}

/// Read-only admission for checkout writes. Recovery must be able to open existing journals.
pub(super) fn require_checkout_idle(git: &Git, admission: CheckoutAdmission<'_>) -> Result<(), ActionError> {
    let own = match admission {
        CheckoutAdmission::OwnJournal(path) => Some(path),
        _ => None,
    };
    if !matches!(admission, CheckoutAdmission::Recovery)
        && journal_pending_except(git, std::time::Instant::now() + std::time::Duration::from_secs(2), own)?
    {
        return Err(record_journal_refusal(git, admission));
    }
    if checkout_operation_active(git).map_err(|error| GitError::CheckoutRead(error.to_string()))? {
        return Err(GitError::UnfinishedChanges("an outside operation is still active".into()).into());
    }
    Ok(())
}

pub(super) fn checkout_write_set(git: &Git, from: &str, to: &str) -> Result<Vec<String>, ActionError> {
    let diff = git.output(&["diff-tree", "-r", "-z", "--no-renames", "--name-only", from, to])?;
    if !diff.status.success() {
        return Err(ActionError::Verification("could not determine the checkout write set".into()));
    }
    let names = std::str::from_utf8(&diff.stdout)
        .map_err(|_| ActionError::Verification("the checkout write set includes a non-UTF-8 path".into()))?;
    Ok(names.split_terminator('\0').map(str::to_owned).collect())
}

/// Batch ordinary publication payloads; large design files keep the original exact reads.
fn checkout_blobs(
    git: &Git, commit: &str, paths: &[String],
) -> Result<Vec<Option<Vec<u8>>>, GitError> {
    let specs = paths.iter().map(|path| format!("{commit}:{path}")).collect::<Vec<_>>();
    match git.batch_blobs(&specs) {
        Err(GitError::ReadLimited) => paths.iter().map(|path| git.blob(commit, path)).collect(),
        result => result,
    }
}

/// Install between two trees under the caller's writer lock. A copied or restored
/// checkout can have identical bytes with stale cached stat data. Refresh only
/// that cache; the two-tree merge must still refuse real worktree changes.
fn checkout_two_trees(git: &Git, old: &str, new: &str) -> Result<(), ActionError> {
    let _ = git.text_without_hooks(&["update-index", "-q", "--refresh"]);
    git.text_without_hooks(&["read-tree", "-m", "-u", old, new])?;
    Ok(())
}

fn publish_checkout(
    git: &Git,
    update: &RefUpdate,
    expected: &[(&str, &str)],
    import: Option<&[RefUpdate]>,
    after_checkout: impl FnOnce() -> Result<(), ActionError>,
) -> Result<Vec<String>, ActionError> {
    publish_checkout_tracked(git, update, expected, import, after_checkout, || Ok(()))
}

fn publish_checkout_tracked(
    git: &Git,
    update: &RefUpdate,
    expected: &[(&str, &str)],
    import: Option<&[RefUpdate]>,
    after_checkout: impl FnOnce() -> Result<(), ActionError>,
    begin: impl FnOnce() -> Result<(), ActionError>,
) -> Result<Vec<String>, ActionError> {
    require_checkout_idle(git, CheckoutAdmission::HoldingLock)?;
    let branch = update.name.strip_prefix("refs/heads/").ok_or_else(|| ActionError::Verification("expected a local target branch".into()))?;
    require_publication_base(git, &update.name, &update.old)?;
    if git.parents(&update.new)?.first() != Some(&update.old) {
        return Err(ActionError::Verification("publication does not start at the pinned target".into()));
    }
    let tree = git.commit_tree(&update.new)?;
    let action = format::new_id();
    let mut payloads = Vec::new();
    let mut paths = Vec::new();
    let names = checkout_write_set(git, &update.old, &update.new)?;
    for path in &names {
        safe_path(path)?;
        if git.runtime_only(path) {
            return Err(ActionError::Path(path.clone()));
        }
    }
    let old_modes = git.checkout_entries(&update.old, &names)?;
    let new_modes = git.checkout_entries(&update.new, &names)?;
    let old_bytes = checkout_blobs(git, &update.old, &names)?;
    let new_bytes = checkout_blobs(git, &update.new, &names)?;
    let raw_paths = checkout_paths_without_conversion(git, &names)?;
    for ((path, old), new) in names.iter().zip(old_bytes).zip(new_bytes) {
        let checkout_link = |mode: Option<&String>| -> Result<bool, ActionError> {
            let Some(mode) = mode else { return Ok(false) };
            let link = mode == "120000" && cfg!(unix);
            if !link && !matches!(mode.as_str(), "100644" | "100755") {
                return Err(ActionError::Path(format!("{path} (unsupported checkout entry)")));
            }
            Ok(link)
        };
        let old_symlink = checkout_link(old_modes.get(path))?;
        let new_symlink = checkout_link(new_modes.get(path))?;
        if old.is_some() != old_modes.contains_key(path) || new.is_some() != new_modes.contains_key(path) {
            return Err(ActionError::Verification(format!("the checkout tree is missing bytes for `{path}`")));
        }
        if !new_symlink && !raw_paths.contains(path.as_str()) && let Some(bytes) = &new {
            refuse_checkout_conversion(git, &update.new, path, bytes)?;
        }
        let old_sha256 = old.as_deref().map(sha256);
        if checkout_file_digest(git.root(), path, old_symlink)? != old_sha256 {
            return Err(ActionError::Verification(format!("`{path}` does not match the pinned checkout bytes")));
        }
        paths.push(JournalPath {
            path: path.into(), new_sha256: new.as_deref().map(sha256).unwrap_or_default(),
            old_exists: old.is_some(), old_sha256, old_symlink, new_symlink,
            object: None, old_object: None, old_mode: None,
        });
        payloads.push((path, old, new));
    }
    let backups = git.private(&format!("backups/{action}"))?;
    let staging = git.private(&format!("staging/{action}"))?;
    for (path, old, new) in payloads {
        for (directory, bytes) in [(&backups, old), (&staging, new)] {
            if let Some(bytes) = bytes {
                let path = directory.join(path);
                write_synced(&path, &bytes)?;
                sync_archive_parents(&path, git.git_dir())?;
            }
        }
    }
    let journal_path = git.private("journal")?.join(format!("{action}.json"));
    let journal = Journal {
        kind: JournalKind::Install,
        action,
        branch: branch.into(),
        base: update.old.clone(),
        commit: Some(update.new.clone()),
        tree: Some(tree.clone()),
        paths,
        import_refs: import.map(|refs| refs.iter().map(|r| (r.name.clone(), r.new.clone())).collect()),
        publication: import.is_none().then(|| PublicationGuard {
            reference: update.name.clone(),
            old: update.old.clone(),
            new: update.new.clone(),
            verify: expected.iter().map(|(name, value)| ((*name).into(), (*value).into())).collect(),
        }),
        started_unix_nanos: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).map(|duration| duration.as_nanos()).unwrap_or(0),
    };
    begin()?;
    write_publication_journal(git, &journal_path, &journal)?;
    #[cfg(feature = "test-support")]
    if TEST_FAIL_PUBLICATION.with(|value| value.get()) {
        return Err(ActionError::Io("injected publication failure after the journal".into()));
    }
    #[cfg(test)]
    tests::interrupt_at("publication-journal");
    ensure_target_checkout(git, &update.name)?;
    require_publication_base(git, &update.name, &update.old)?;
    require_checkout_idle(git, CheckoutAdmission::OwnJournal(&journal_path))?;
    #[cfg(any(test, feature = "test-support"))]
    before_publication_install();
    require_write_admission(git)?;
    if !original_is_intact(git, &journal, &backups)? {
        return Err(ActionError::Verification("the checked-out target changed; the publication was not installed".into()));
    }
    #[cfg(any(test, feature = "test-support"))]
    before_checkout_install();
    // Verification above may be long. Recheck immediately before installing so a writer that
    // was closed during it leaves the checkout untouched.
    require_write_admission(git)?;
    // Two-tree checkout refuses overwriting worktree changes instead of forcing a reset.
    checkout_two_trees(git, &update.old, &update.new)?;
    #[cfg(test)]
    tests::interrupt_at("publication-checkout");
    after_checkout()?;
    if git.text(&["symbolic-ref", "--quiet", "HEAD"])? != update.name {
        return Err(ActionError::Verification("the checkout changed during publication; recover the pending action".into()));
    }
    if let Some(reason) = checkout_status_is_safe(git)? {
        return Err(ActionError::Verification(reason));
    }
    if git.text_without_hooks(&["write-tree"])? != tree
        || git.blocking_status_at(Some(&update.old))?.iter().any(|entry| entry.code.as_bytes().get(1) != Some(&b' '))
        || !checkout_matches_payload(git, &journal, &update.new)?
    {
        return Err(ActionError::Verification("the checkout changed during publication; recover the pending action".into()));
    }
    ensure_target_checkout(git, &update.name)?;
    require_checkout_idle(git, CheckoutAdmission::OwnJournal(&journal_path))?;
    #[cfg(any(test, feature = "test-support"))]
    before_publication_ref();
    // Once installation starts, the checked-out publication finishes: the remaining window is
    // the local install, accepted by the severity rule.
    if let Some(tasks) = import {
        let mut updates = tasks.to_vec();
        updates.push(update.clone());
        git.update_refs(&updates)?;
    } else if expected.is_empty() {
        git.update_ref(update)?;
    } else {
        git.update_refs_guarded(std::slice::from_ref(update), expected)?;
    }
    #[cfg(test)]
    tests::interrupt_at("publication-ref");
    if !published_checkout_matches(git, &journal)? {
        return Err(ActionError::Verification("the ref advanced but its checkout needs recovery".into()));
    }
    #[cfg(test)]
    tests::interrupt_at("publication-retire");
    retire_published(git, &journal, &journal_path, &backups, &staging)?;
    Ok(names)
}

/// Git is pinned to autocrlf=false and LF. A path can skip the individual filter probe only
/// when Git reports every checkout-conversion attribute unspecified. Anything configured,
/// unreadable, or changing its attributes takes the same exact `cat-file --filters` path.
fn checkout_paths_without_conversion<'a>(
    git: &Git, paths: &'a [String],
) -> Result<std::collections::BTreeSet<&'a str>, ActionError> {
    const ATTRIBUTES: [&str; 6] = ["filter", "working-tree-encoding", "ident", "text", "eol", "crlf"];
    let mut raw = std::collections::BTreeSet::new();
    if paths.is_empty() || paths.iter().any(|path| path.rsplit('/').next().is_some_and(|name| name.eq_ignore_ascii_case(".gitattributes"))) {
        return Ok(raw);
    }
    let args = ["check-attr", "-z", "--stdin", ATTRIBUTES[0], ATTRIBUTES[1], ATTRIBUTES[2],
        ATTRIBUTES[3], ATTRIBUTES[4], ATTRIBUTES[5]];
    let mut input = paths.join("\0");
    input.push('\0');
    let output = git.evidence_reads().output_stdin(&args, input.as_bytes())?;
    if !output.status.success() {
        return Ok(raw);
    }
    let Some(data) = output.stdout.strip_suffix(&[0]) else { return Ok(raw) };
    let mut fields = data.split(|byte| *byte == b'\0');
    for path in paths {
        let mut unspecified = true;
        for attribute in ATTRIBUTES {
            let (Some(found), Some(name), Some(value)) = (fields.next(), fields.next(), fields.next())
            else { return Ok(Default::default()) };
            if found != path.as_bytes() || name != attribute.as_bytes() {
                return Ok(Default::default());
            }
            unspecified &= value == b"unspecified";
        }
        if unspecified {
            raw.insert(path.as_str());
        }
    }
    if fields.next().is_some() { return Ok(Default::default()); }
    Ok(raw)
}

/// Refuse a delivery whose checked-out bytes Git would convert. The central Git command builder
/// pins `core.autocrlf=false` and `core.eol=lf`, but a repository's own `.gitattributes` or
/// `.git/info/attributes` outranks `-c`. Git's own checkout filter is the ground truth: if the
/// filtered blob is not byte-identical to the blob, the person gets this refusal before the
/// journal, staging copy, index or work tree is touched. The attribute values that explain the
/// conversion are named so the person can find the offending rule.
fn refuse_checkout_conversion(
    git: &Git,
    commit: &str,
    path: &str,
    bytes: &[u8],
) -> Result<(), ActionError> {
    let spec = format!("{commit}:{path}");
    let filtered = git.output(&["cat-file", "--filters", &spec])?;
    if !filtered.status.success() {
        return Err(ActionError::Verification(format!(
            "could not inspect the checkout conversion for `{path}`"
        )));
    }
    if filtered.stdout == bytes {
        return Ok(());
    }
    let mut attributes = Vec::new();
    let checked = git.output(&[
        "check-attr",
        "-z",
        "filter",
        "working-tree-encoding",
        "ident",
        "text",
        "eol",
        "--",
        path,
    ])?;
    if checked.status.success() {
        for entry in checked.stdout.split(|byte| *byte == 0).collect::<Vec<_>>().chunks(3) {
            let [_, name, value] = entry else { continue };
            if *value == b"unspecified" || *value == b"unset" || value.is_empty() {
                continue;
            }
            attributes.push(format!(
                "{}={}",
                String::from_utf8_lossy(name),
                String::from_utf8_lossy(value)
            ));
        }
    }
    let attribute = if attributes.is_empty() {
        "Git's checkout conversion".to_string()
    } else {
        attributes.join(", ")
    };
    Err(ActionError::UnsupportedCheckout(format!(
        "checkout conversion would change `{path}` ({attribute}); change `.gitattributes` or `.git/info/attributes` before publishing"
    )))
}

pub(super) fn require_publication_base(git: &Git, reference: &str, commit: &str) -> Result<(), ActionError> {
    if let Some(reason) = checkout_status_is_safe(git)? {
        return Err(ActionError::Verification(reason));
    }
    let dirty = git.blocking_status().map_err(|error| GitError::CheckoutRead(error.to_string()))?;
    if !dirty.is_empty() {
        return Err(dirty_action(git, dirty));
    }
    if git.text(&["symbolic-ref", "--quiet", "HEAD"])? != reference
        || git.resolve("HEAD")? != commit
        || git.text_without_hooks(&["write-tree"])? != git.commit_tree(commit)?
    {
        return Err(ActionError::Verification("the target branch or index changed before publication".into()));
    }
    Ok(())
}

/// One staged change.
struct Staged {
    path: String,
    stage: Option<PathBuf>,
    destination: PathBuf,
}

fn install(root: &Path, staged: &[Staged]) -> Result<(), ActionError> {
    for entry in staged {
        if let Some(parent) = entry.destination.parent() {
            // Create/verify every parent under the worktree root; never follow a link/reparse.
            let relative = parent.strip_prefix(root).map_err(|_| {
                ActionError::UnsafeFile(format!("`{}` is outside the work tree", parent.display()))
            })?;
            let mut current = root.to_path_buf();
            for component in relative.components() {
                let std::path::Component::Normal(name) = component else {
                    return Err(ActionError::Path(entry.path.clone()));
                };
                current.push(name);
                match std::fs::symlink_metadata(&current) {
                    Ok(metadata)
                        if metadata.file_type().is_symlink() || metadata_is_reparse(&metadata) =>
                    {
                        return Err(ActionError::UnsafeFile(format!(
                            "`{}` is a symlink or reparse point; refusing to install through it",
                            current.display()
                        )));
                    }
                    Ok(metadata) if metadata.is_dir() => {}
                    Ok(_) => {
                        return Err(ActionError::Io(format!(
                            "`{}` is not a directory",
                            current.display()
                        )));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        std::fs::create_dir(&current).map_err(|error| {
                            ActionError::Io(format!("could not make `{}`: {error}", current.display()))
                        })?;
                    }
                    Err(error) => return Err(ActionError::Io(error.to_string())),
                }
            }
        }
        match &entry.stage {
            Some(stage) => {
                if std::fs::symlink_metadata(&entry.destination)
                    .is_ok_and(|metadata| metadata.file_type().is_symlink() || metadata_is_reparse(&metadata))
                {
                    return Err(ActionError::UnsafeFile(format!(
                        "`{}` is a symlink or reparse point; refusing to overwrite it",
                        entry.destination.display()
                    )));
                }
                std::fs::rename(stage, &entry.destination).map_err(|error| {
                    ActionError::Io(format!(
                        "could not install `{}` atomically: {error}",
                        entry.path
                    ))
                })?;
            }
            _ => match std::fs::remove_file(&entry.destination) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(ActionError::Io(format!(
                        "could not delete `{}`: {error}",
                        entry.destination.display()
                    )));
                }
            },
        }
        #[cfg(test)]
        tests::interrupt_at(&format!("installed:{}", entry.path));
    }
    Ok(())
}

/// The safe form of a path this action may write.
pub fn safe_path(path: &str) -> Result<(), ActionError> {
    // A repository-relative path is a sequence of ordinary components. Windows normalizes a
    // surprising set of names (trailing dots/spaces, device names, drive prefixes) and a link
    // could reinterpret a name on any platform, so refuse every spelling that could name
    // something other than one literal file component.
    let refuse = || ActionError::Path(path.into());
    if path.is_empty()
        || path.len() > 1024
        || path.split('/').count() > 32
        || path.chars().any(|c| c.is_control() || matches!(c, '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*'))
    {
        return Err(refuse());
    }
    for component in path.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            return Err(refuse());
        }
        // Windows strips trailing dots and spaces when resolving a name, so compare the trimmed
        // spelling with the names that would escape or address Git metadata.
        let trimmed = trim_component_end(component);
        if trimmed != component
            || trimmed.is_empty()
            || trimmed == "."
            || trimmed == ".."
            || trimmed.eq_ignore_ascii_case(".git")
            || trimmed.eq_ignore_ascii_case("git~1")
        {
            return Err(refuse());
        }
        // Windows reserved device names are reserved with any extension. Trailing dots/spaces
        // above are refused on Unix too: a project shared with Windows must not acquire a name
        // Windows silently aliases or rejects.
        let stem = trimmed.split('.').next().unwrap_or(trimmed).to_ascii_uppercase();
        let reserved = matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
                | "COM¹" | "COM²" | "COM³" | "LPT¹" | "LPT²" | "LPT³"
        ) || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
        if reserved {
            return Err(refuse());
        }
    }
    Ok(())
}

fn trim_component_end(component: &str) -> &str {
    component.trim_end_matches(['.', ' '])
}

/// Whether a project-relative path names a tree reserved for the project's work records.
/// Use the same spelling rules on every platform so a shared project cannot gain aliases.
pub fn is_work_items_data_path(path: &Path) -> bool {
    use crate::project::{FOLDER, tickets};

    let mut parts = path.iter().map(|part| part.to_str().map(trim_component_end));
    let (Some(Some(folder)), Some(Some(tree))) = (parts.next(), parts.next()) else {
        return false;
    };
    folder.eq_ignore_ascii_case(FOLDER)
        && [super::format::ROOT, tickets::DIR, tickets::ROUNDS]
            .iter().any(|name| tree.eq_ignore_ascii_case(name))
}

/// Reserved metadata is written only by the project and repository operations, never by
/// application file tools. Check both the supplied path and its existing on-disk ancestors.
pub fn is_protected_file_destination(path: &Path) -> bool {
    let reserved = |path: &Path| path.iter().any(|part| {
        part.to_str().map(trim_component_end).is_some_and(|part| {
            part.eq_ignore_ascii_case(".intcad") || part.eq_ignore_ascii_case(".git")
        })
    });
    reserved(path) || crate::path::canonical_with_missing(path).as_deref().is_some_and(reserved)
}

/// Commit a tree change on a named ref without touching the work tree or its index. Used for
/// item definitions and events on `task/<id>` branches.
pub fn commit_on_ref(
    git: &Git,
    ref_name: &str,
    base_for_new: Option<&str>,
    changes: &[(String, Option<Vec<u8>>)],
    message: &str,
    expect_absent: bool,
) -> Result<ActionResult, ActionError> {
    commit_on_ref_expecting(
        git,
        ref_name,
        base_for_new,
        None,
        changes,
        message,
        expect_absent,
    )
}

/// Commit a tree change on a named ref only while it still points at `expected`, when one is
/// given. The comparison happens under the writer lock, before anything is written, so the
/// bytes a caller reviewed can never land on a ref that moved in the meantime.
pub fn commit_on_ref_expecting(
    git: &Git,
    ref_name: &str,
    base_for_new: Option<&str>,
    expected: Option<&str>,
    changes: &[(String, Option<Vec<u8>>)],
    message: &str,
    expect_absent: bool,
) -> Result<ActionResult, ActionError> {
    let lock = Lock::acquire(git)?;
    commit_on_ref_expecting_held(
        git,
        &lock,
        ref_name,
        base_for_new,
        expected,
        changes,
        message,
        expect_absent,
        &[],
        |_| {},
    )
}

/// The same compare-and-swap commit while the caller already holds the project writer lock.
/// Nested acquisition would deadlock; the caller proves it holds this repository's lock.
#[allow(clippy::too_many_arguments)]
pub(super) fn commit_on_ref_expecting_held(
    git: &Git,
    _lock: &Lock,
    ref_name: &str,
    base_for_new: Option<&str>,
    expected: Option<&str>,
    changes: &[(String, Option<Vec<u8>>)],
    message: &str,
    expect_absent: bool,
    pins: &[(&str, &str)],
    began: impl FnOnce(&str),
) -> Result<ActionResult, ActionError> {
    for (path, _) in changes {
        safe_path(path)?;
    }
    require_no_unfinished_action(git)?;
    let unsafe_configuration = git.unsafe_configuration()?;
    if !unsafe_configuration.is_empty() {
        return Err(ActionError::UnsafeConfiguration(unsafe_configuration));
    }
    git.require_identity()?;
    // A tree-only update cannot install bytes into a checkout. Refuse a checked-out branch
    // rather than leaving its index and work tree behind the ref; an owner in another worktree
    // is refused exactly as the checked-out publication path refuses it.
    if ref_name.starts_with("refs/heads/") {
        if current_ref(git, ref_name) {
            return Err(ActionError::Verification(format!(
                "`{ref_name}` is checked out; switch off the task branch before recording Work Items changes"
            )));
        }
        ensure_target_checkout(git, ref_name)?;
    }
    let base = git.ref_target(ref_name)?;
    if expect_absent && let Some(base) = &base {
        return Err(ActionError::Verification(format!(
            "the ref `{ref_name}` already exists at {base}"
        )));
    }
    if let Some(expected) = expected
        && base.as_deref() != Some(expected)
    {
        return Err(ActionError::RefMoved {
            ref_name: ref_name.into(),
            expected: expected.into(),
            found: base.unwrap_or_else(|| "0".repeat(40)),
        });
    }
    let parent = match (&base, base_for_new) {
        (Some(base), _) => Some(base.clone()),
        (None, Some(base)) => Some(git.resolve(base)?),
        (None, None) => None,
    };
    #[cfg(any(test, feature = "test-support"))]
    before_shared_commit();
    require_write_admission(git)?;
    let tree = git.tree_from(parent.as_deref(), changes)?;
    #[cfg(any(test, feature = "test-support"))]
    after_shared_tree();
    if let Some(base) = &parent
        && base
            == &base_for_new
                .map(str::to_string)
                .unwrap_or_else(|| base.clone())
        && git.commit_tree(base)? == tree
    {
        return Ok(ActionResult {
            commit: base.clone(),
            tree,
            paths: changes.iter().map(|(path, _)| path.clone()).collect(),
            recorded: false,
        });
    }
    let parents: Vec<String> = parent.iter().cloned().collect();
    require_write_admission(git)?;
    let commit = git.commit_object(&tree, &parents, message)?;
    #[cfg(any(test, feature = "test-support"))]
    before_shared_ref();
    require_write_admission(git)?;
    let update = RefUpdate {
        name: ref_name.into(),
        new: commit.clone(),
        old: base.unwrap_or_else(|| "0".repeat(40)),
    };
    began(&commit);
    let publication = if pins.is_empty() {
        git.update_ref(&update)
    } else {
        git.update_refs_guarded(&[update], pins)
    };
    if let Err(error) = publication {
        if let Some(expected) = expected
            && let Ok(refs) = git.final_probe().refs(&[ref_name])
        {
            let found = refs.into_iter().find(|(name, _)| name == ref_name)
                .map_or_else(|| "0".repeat(expected.len()), |(_, tip)| tip);
            if found != expected && found != commit {
                return Err(ActionError::RefMoved {
                    ref_name: ref_name.into(), expected: expected.into(), found,
                });
            }
        }
        return Err(error.into());
    }
    for (path, bytes) in changes {
        match bytes {
            Some(bytes) if git.blob(&commit, path)?.as_deref() != Some(bytes.as_slice()) => {
                return Err(ActionError::Verification(format!(
                    "the commit `{commit}` does not hold the bytes at `{path}`"
                )));
            }
            None if git.blob(&commit, path)?.is_some() => {
                return Err(ActionError::Verification(format!(
                    "the commit `{commit}` still holds `{path}` after its deletion"
                )));
            }
            _ => {}
        }
    }
    Ok(ActionResult {
        commit,
        tree,
        paths: changes.iter().map(|(path, _)| path.clone()).collect(),
        recorded: true,
    })
}

/// Capture a saved design for later adoption, or `None` when it is not in a usable Work Items
/// project repository.
///
/// The project root must be the Git top-level, have a baseline commit, sit on an attached
/// branch, and open as a Work Items project. This only reads the file and writes its blob
/// object; the work tree and index are untouched. Call it from the save worker immediately
/// after the save returns, before reporting completion, so no newer save can intervene.
pub fn snapshot_saved(design_path: &Path) -> Result<Option<SavedSnapshot>, ActionError> {
    let Some(root) = crate::project::Project::locate(design_path) else {
        return Ok(None);
    };
    // `WorkItems::open` also proves the project root is exactly the Git top-level, the project
    // files are readable, and Git is new enough. Any failure means this design is not inside a
    // usable Work Items repository, so a save records nothing.
    let store = match super::WorkItems::open(&root) {
        Ok(store) => store,
        Err(_) => return Ok(None),
    };
    let git = store.git();
    if !matches!(git.has_head(), Ok(true)) {
        return Ok(None);
    }
    require_checkout_idle(git, CheckoutAdmission::BeforeLock)?;
    let Ok(branch) = git.branch() else {
        return Ok(None);
    };
    let branch_ref = format!("refs/heads/{branch}");
    let Ok(base_commit) = git.resolve(&branch_ref) else {
        return Ok(None);
    };
    // A baseline is a branch tip that already holds the project's own files. `plan_init` writes
    // those files as the baseline; a repository whose only commit predates the project (a README,
    // for example) is not a Work Items baseline yet, and a save there must not look recordable.
    match git.tree_entry(&base_commit, ".intcad/project.toml") {
        Ok(Some((mode, _))) if matches!(mode.as_str(), "100644" | "100755") => {}
        Ok(_) => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    // Open with no-follow/non-blocking and check the size before reading. An absent path is
    // simply not a saved design; a symlink, special file or oversize file is a refusal with a
    // reason, so the save job can say "Saved, but not recorded" instead of losing it silently.
    let limit = solidcraft_io::limits::Kind::Design.limit();
    let file = match open_regular_no_follow(design_path, Some(limit)) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => {
            return Err(ActionError::UnsafeFile(format!(
                "`{}` cannot be recorded: {error}",
                design_path.display()
            )));
        }
        Err(error) => {
            return Err(ActionError::Io(format!(
                "could not open the saved design `{}`: {error}",
                design_path.display()
            )));
        }
    };
    let canonical = std::fs::canonicalize(design_path).map_err(|error| {
        ActionError::Io(format!(
            "could not read the saved design `{}`: {error}",
            design_path.display()
        ))
    })?;
    let canonical = crate::path::plain_path(&canonical)
        .map_err(|error| ActionError::Path(error.to_string()))?;
    if !canonical.starts_with(git.root()) || !same_file_as(&file, &canonical).unwrap_or(false) {
        return Ok(None);
    }
    let Ok(relative) = canonical.strip_prefix(git.root()) else {
        return Ok(None);
    };
    let path = relative
        .to_str()
        .ok_or_else(|| ActionError::Path(design_path.display().to_string()))?;
    // Git paths always use `/`; a literal backslash is refused rather than silently retargeted.
    #[cfg(windows)]
    let path = path.replace('\\', "/");
    #[cfg(not(windows))]
    let path = path.to_string();
    safe_path(&path)?;
    if git.runtime_only(&path) || is_work_items_data_path(Path::new(&path)) || !solidcraft_io::is_design_path(&path) {
        return Ok(None);
    }
    let path = normalize_index_path(git, &path)?;
    let tracked = git.tree_entry(&base_commit, &path)?.is_some();
    let bytes = read_opened(file, &path, Some(limit))?;
    // Parse a JSON design at most once, and carry the answer to `record_saved`; a new file is
    // recordable only when this succeeds, and a tracked JSON file is held to the same rule.
    let native_design = native_design_file(&path, &bytes, tracked);
    if !native_design {
        return Ok(None);
    }
    require_checkout_idle(git, CheckoutAdmission::BeforeLock)?;
    let blob = git.write_blob(&bytes)?;
    Ok(Some(SavedSnapshot {
        root: git.root().to_path_buf(),
        path,
        blob,
        base_commit,
        branch_ref,
    }))
}

/// Whether new still-untracked bytes are the product's own design format.
///
/// `solidcraft_io::is_design_path` also accepts plain `.json`, because the Engine can save a
/// design as a JSON document. An arbitrary untracked `notes.json` or `credentials.json` must
/// never become adoptable merely by wearing that extension, so a `.json` new file is accepted
/// only when `solidcraft_io::read_design` parses it as a native design document. A `.sc` or
/// legacy container extension is accepted only when the bytes really start as a design
/// container (`is_design_container`). This check applies to new files only: a tracked project
/// file is already content the repository chose to hold.
fn native_design_file(path: &str, bytes: &[u8], tracked: bool) -> bool {
    let path = Path::new(path);
    if path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
    {
        // JSON is a design format only when the document actually parses as one. A tracked
        // arbitrary `credentials.json` is held to the same rule as a new one.
        return solidcraft_io::read_design(bytes).is_ok();
    }
    if solidcraft_io::is_design_container_path(path) {
        // A tracked container-extension file is already project content (older tests and
        // projects may hold non-container bytes); a new one must really start as a container.
        return tracked || solidcraft_io::is_design_container(bytes);
    }
    false
}

/// The index (or HEAD) spelling of `path`, only when the repository itself is case-insensitive
/// (`core.ignorecase` is true). On a case-sensitive repository the selected spelling is kept:
/// folding `box.sc` to `Box.sc` would record a different file. An exact tracked path returns
/// immediately, so the usual save path never scans the whole index or tree.
fn normalize_index_path(git: &Git, path: &str) -> Result<String, ActionError> {
    let literal = format!(":(literal){path}");
    let output = git.output(&["ls-files", "-z", "--", &literal])?;
    let mut exact_found = Vec::new();
    if output.status.success() {
        exact_found = output
            .stdout
            .split(|byte| *byte == 0)
            .filter(|field| !field.is_empty())
            .map(|field| String::from_utf8_lossy(field).into_owned())
            .collect();
        if exact_found.len() == 1 && exact_found[0] == path {
            return Ok(path.to_string());
        }
    }
    let ignore_case = git_ignorecase(git)?;
    if !ignore_case {
        return Ok(path.to_string());
    }
    if exact_found.len() == 1 {
        return Ok(exact_found.remove(0));
    }
    let output = git.output(&["ls-files", "-z"])?;
    if output.status.success() {
        let candidates: Vec<String> = output
            .stdout
            .split(|byte| *byte == 0)
            .filter(|field| !field.is_empty())
            .map(|field| String::from_utf8_lossy(field).into_owned())
            .collect();
        if let Some(normalized) = unique_index_spelling(path, candidates.iter().map(String::as_str), true) {
            return Ok(normalized);
        }
    }
    let output = git.output(&["ls-tree", "-r", "-z", "--name-only", "HEAD"])?;
    if output.status.success() {
        let candidates: Vec<String> = output
            .stdout
            .split(|byte| *byte == 0)
            .filter(|field| !field.is_empty())
            .map(|field| String::from_utf8_lossy(field).into_owned())
            .collect();
        if let Some(normalized) = unique_index_spelling(path, candidates.iter().map(String::as_str), true) {
            return Ok(normalized);
        }
    }
    Ok(path.to_string())
}

fn git_ignorecase(git: &Git) -> Result<bool, ActionError> {
    let output = git.output(&["config", "--get", "--bool", "core.ignorecase"])?;
    Ok(output.status.success() && String::from_utf8_lossy(&output.stdout).trim() == "true")
}

/// Open a regular file without following a final symlink, without blocking on a FIFO, and with
/// the opened handle (not a second path lookup) as the source of the bytes.
///
/// Unix opens with `O_NOFOLLOW | O_NONBLOCK`, `fstat`s the handle and compares its dev/inode with
/// `symlink_metadata` of the path; a swapped file is refused before any read. Other platforms open
/// and compare the handle's metadata with the path's metadata. `max` refuses an oversized file
/// from metadata before reading.
fn open_regular_no_follow(path: &Path, max: Option<u64>) -> std::io::Result<std::fs::File> {
    #[cfg(test)]
    tests::swap_to_fifo(path);
    let invalid = |message: &'static str| std::io::Error::new(std::io::ErrorKind::InvalidInput, message);
    #[cfg(unix)]
    let file = {
        use std::os::unix::fs::MetadataExt;
        let fd = rustix::fs::open(
            path,
            rustix::fs::OFlags::RDONLY
                | rustix::fs::OFlags::NOFOLLOW
                | rustix::fs::OFlags::NONBLOCK
                | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        )
        .map_err(|error| {
            let error = std::io::Error::from(error);
            if error.raw_os_error() == Some(rustix::io::Errno::LOOP.raw_os_error()) {
                // O_NOFOLLOW met a link: a permanent unsafe path, not a transient I/O error.
                invalid("not a regular file")
            } else {
                error
            }
        })?;
        let file = std::fs::File::from(fd);
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(invalid("not a regular file"));
        }
        let path_metadata = std::fs::symlink_metadata(path)?;
        if !path_metadata.is_file()
            || path_metadata.dev() != metadata.dev()
            || path_metadata.ino() != metadata.ino()
        {
            return Err(invalid("the file changed while it was opened"));
        }
        file
    };
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file()
            || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        {
            return Err(invalid("not a regular file"));
        }
        let path_metadata = std::fs::symlink_metadata(path)?;
        if !path_metadata.is_file()
            || path_metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || path_metadata.len() != metadata.len()
        {
            return Err(invalid("the file changed while it was opened"));
        }
        file
    };
    #[cfg(not(any(unix, windows)))]
    let file = {
        let file = std::fs::File::open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(invalid("not a regular file"));
        }
        let path_metadata = std::fs::symlink_metadata(path)?;
        if !path_metadata.is_file() || path_metadata.len() != metadata.len() {
            return Err(invalid("the file changed while it was opened"));
        }
        file
    };
    if let Some(max) = max {
        let metadata = file.metadata()?;
        if metadata.len() > max {
            return Err(invalid("larger than the design limit"));
        }
    }
    Ok(file)
}

fn read_opened(
    file: std::fs::File, path: &str, max: Option<u64>,
) -> Result<Vec<u8>, ActionError> {
    use std::io::Read;
    let mut bytes = Vec::new();
    let take = max.map_or(u64::MAX, |max| max.saturating_add(1));
    file.take(take)
        .read_to_end(&mut bytes)
        .map_err(|error| ActionError::Io(format!("could not read `{path}`: {error}")))?;
    if let Some(max) = max
        && bytes.len() as u64 > max
    {
        return Err(ActionError::UnsafeFile(format!(
            "`{path}` is larger than the configured design limit"
        )));
    }
    Ok(bytes)
}

fn same_file_as(file: &std::fs::File, path: &Path) -> std::io::Result<bool> {
    let opened = file.metadata()?;
    let named = std::fs::symlink_metadata(path)?;
    if !named.is_file() || !opened.is_file() {
        return Ok(false);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(named.dev() == opened.dev() && named.ino() == opened.ino())
    }
    #[cfg(not(unix))]
    {
        // `volume_serial_number`/`file_index` are not stable in std on this toolchain, so this
        // is the strongest portable identity check available: same length and modification time
        // as the path. A same-size rewrite inside one timestamp tick is out of the model on
        // those platforms.
        Ok(named.len() == opened.len() && named.modified().ok() == opened.modified().ok())
    }
}

/// Read a regular file inside a work-tree root through the contained no-follow reader.
///
/// Used for every work-tree read whose bytes can enter a commit. The path must resolve inside
/// `root`, the opened handle must be the same regular file, and `max` (when given) is enforced
/// while reading, not only from metadata.
pub(super) fn read_contained_worktree_file(
    root: &Path, path: &Path, max: Option<u64>,
) -> Result<Vec<u8>, ActionError> {
    let name = path.display().to_string();
    let file = match open_regular_no_follow(path, max) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(ActionError::Io(format!("`{name}` does not exist")));
        }
        Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => {
            return Err(ActionError::UnsafeFile(format!(
                "`{name}` is not a regular file inside the project; links, folders and special files are never read ({error})"
            )));
        }
        Err(error) => {
            return Err(ActionError::Io(format!("could not open `{name}`: {error}")));
        }
    };
    let canonical = std::fs::canonicalize(path)
        .map_err(|error| ActionError::Io(format!("could not resolve `{name}`: {error}")))?;
    let canonical = crate::path::plain_path(&canonical)
        .map_err(|error| ActionError::Path(error.to_string()))?;
    if !canonical.starts_with(root) || !same_file_as(&file, &canonical).unwrap_or(false) {
        return Err(ActionError::UnsafeFile(format!(
            "`{name}` resolves outside the project or changed while it was opened; it is never read"
        )));
    }
    read_opened(file, &name, max)
}

/// Read a work-tree path only when it is a regular file inside the repository, without following
/// a link and without blocking on a special file. The handle is checked against the path and
/// read directly, so a file swapped in after the check is never read.
fn read_regular_worktree_file(git: &Git, path: &str) -> Result<Vec<u8>, ActionError> {
    let limit = solidcraft_io::limits::Kind::Design.limit();
    read_contained_worktree_file(git.root(), &git.root().join(path), Some(limit))
}

/// Read the saved design and the exact current tree entry without creating an object.
/// A matching entry returns the version that last changed the design.
pub fn saved_design_version(git: &Git, path: &str) -> Result<Option<String>, ActionError> {
    safe_path(path)?;
    let head = git.resolve("HEAD")?;
    let bytes = read_regular_worktree_file(git, path)?;
    let saved = git.hash_blob(&bytes)?;
    let version = match git.tree_entry(&head, path)? {
        Some((mode, object)) if matches!(mode.as_str(), "100644" | "100755") && object == saved => {
            let version = git.text(&["--literal-pathspecs", "log", "-1", "--format=%H", &head, "--", path])?;
            if version.is_empty() {
                return Err(ActionError::Verification("could not identify the saved design's version".into()));
            }
            Some(version)
        }
        _ => None,
    };
    if git.resolve("HEAD")? != head {
        return Err(ActionError::Verification("the current version changed while checking the saved design".into()));
    }
    Ok(version)
}

/// Read a work-tree path for recovery: `None` when it is absent, an error when it is not a
/// regular file or cannot be read safely. Recovery must not follow a replaced link or block on
/// a FIFO either.
fn read_recovery_file(git: &Git, path: &str) -> Result<Option<Vec<u8>>, ActionError> {
    let candidate = git.root().join(path);
    let limit = solidcraft_io::limits::Kind::Design.limit();
    let file = match open_regular_no_follow(&candidate, Some(limit)) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => {
            return Err(ActionError::UnsafeFile(format!(
                "`{path}` is not a regular file during recovery ({error})"
            )));
        }
        Err(error) => {
            return Err(ActionError::Io(format!("could not open `{path}`: {error}")));
        }
    };
    let canonical = std::fs::canonicalize(&candidate)
        .map_err(|error| ActionError::Io(format!("could not resolve `{path}`: {error}")))?;
    let canonical = crate::path::plain_path(&canonical)
        .map_err(|error| ActionError::Path(error.to_string()))?;
    if !canonical.starts_with(git.root()) || !same_file_as(&file, &canonical).unwrap_or(false) {
        return Err(ActionError::UnsafeFile(format!(
            "`{path}` resolves outside the project or changed while it was opened"
        )));
    }
    read_opened(file, path, Some(limit)).map(Some)
}

/// Adopt the bytes a save already wrote into one local commit.
///
/// The writer never installs or rewrites the work-tree file. It stages exactly the snapshot
/// path, verifies the blob and tree, and advances the captured branch with an expected-old
/// ref update. On a changed branch the caller takes a fresh snapshot and retries.
pub fn record_saved(git: &Git, snapshot: &SavedSnapshot, message: &str) -> RecordOutcome {
    record_saved_checked(git, snapshot, message, || true)
}

fn record_saved_checked(git: &Git, snapshot: &SavedSnapshot, message: &str, authorized: impl Fn() -> bool) -> RecordOutcome {
    if git.root() != snapshot.root {
        return not_recorded(
            "the saved design belongs to a different project checkout; reopen it and save again",
            false,
        );
    }
    if let Err(error) = safe_path(&snapshot.path) {
        return not_recorded(error.to_string(), false);
    }
    if git.runtime_only(&snapshot.path) {
        return not_recorded(
            format!("`{}` is runtime state, not project work", snapshot.path),
            false,
        );
    }
    // A snapshot is serializable and may be replayed by a caller; re-check here that it still
    // names a design file, not any other project path.
    if is_work_items_data_path(Path::new(&snapshot.path)) {
        return not_recorded(
            format!("`{}` is part of the project's own records, not a design to record", snapshot.path),
            false,
        );
    }
    if !solidcraft_io::is_design_path(&snapshot.path) {
        return not_recorded(
            format!("`{}` is not a design file", snapshot.path),
            false,
        );
    }
    if !is_object_id(&snapshot.blob) {
        return not_recorded("the saved design snapshot has no valid Git blob", false);
    }
    if !snapshot.branch_ref.starts_with("refs/heads/") || !is_object_id(&snapshot.base_commit) {
        return not_recorded("the saved design snapshot has no valid branch baseline", false);
    }
    record_adoption(
        git,
        Some((&snapshot.branch_ref, &snapshot.base_commit)),
        vec![(snapshot.path.clone(), Some(snapshot.blob.clone()))],
        message,
        authorized,
    )
}

/// Record an admitted save under its frozen Work Items actor. The normal adoption worker
/// still verifies the saved blob, checkout, index, and expected branch tip.
pub fn record_saved_as(git: &Git, snapshot: &SavedSnapshot, message: &str, actor: &super::Actor) -> RecordOutcome {
    record_saved_as_checked(git, snapshot, message, actor, || true)
}

pub fn record_saved_as_checked(git: &Git, snapshot: &SavedSnapshot, message: &str, actor: &super::Actor, authorized: impl Fn() -> bool) -> RecordOutcome {
    match super::attributed_message(message, actor) {
        Ok(message) => record_saved_checked(git, snapshot, &message, authorized),
        Err(reason) => not_recorded(reason, false),
    }
}

/// Saved changes left in the work tree with no unfinished adoption journal.
///
/// Only a tracked regular native-design file with an unstaged work-tree modification (` M`) is
/// offered. A tracked `credentials.json`, cache path, symlink, submodule or other non-regular
/// HEAD entry is never listed. A brand-new design is recorded through the save path
/// ([`snapshot_saved`] + [`record_saved`]) with the saved path, never through "Record now": that
/// route cannot tell a saved design from an arbitrary untracked file. An active journal means
/// explicit recovery is needed instead. This only reads metadata and containment; it never opens
/// or reads the files, so a large or special file cannot slow the Tickets refresh.
pub fn unrecorded_changes(git: &Git) -> Vec<String> {
    try_unrecorded_changes(git).unwrap_or_default()
}

/// The same saved-modification list, but a failed status or HEAD read is reported instead of
/// silently becoming an empty banner. Read-only callers use this.
pub fn try_unrecorded_changes(git: &Git) -> Result<Vec<String>, GitError> {
    unrecorded_changes_inner(git)
}

fn unrecorded_changes_inner(git: &Git) -> Result<Vec<String>, GitError> {
    if journal_pending(git, std::time::Instant::now() + std::time::Duration::from_secs(2))? {
        return Ok(Vec::new());
    }
    recordable_entries(git, git.blocking_status()?)
}

/// Banner eligibility uses the same read as Record now's admission. The paths can still be
/// inspected when the entire checkout cannot be recorded from the banner.
pub fn record_banner(git: &Git) -> Result<(Vec<String>, bool), GitError> {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
    if journal_pending(git, until)? {
        return Ok((Vec::new(), false));
    }
    let bounded;
    let git = if git.has_history_budget() {
        git
    } else {
        bounded = git.bounded_reads(until, 64);
        &bounded
    };
    let entries = git.blocking_status().map_err(|error| GitError::CheckoutRead(error.to_string()))?;
    if entries.is_empty() {
        return Ok((Vec::new(), false));
    }
    let paths = recordable_entries(git, entries.iter().cloned())
        .map_err(|error| GitError::CheckoutRead(error.to_string()))?;
    let active = checkout_operation_active(git).map_err(|error| GitError::CheckoutRead(error.to_string()))?;
    let can_record = !active && !paths.is_empty() && paths.len() == entries.len();
    Ok((paths, can_record))
}

fn recordable_entries(git: &Git, entries: impl IntoIterator<Item = StatusEntry>) -> Result<Vec<String>, GitError> {
    let head = git.resolve("HEAD")?;
    let manifest_json = head_manifest_json_designs(git, &head)?;
    let limit = solidcraft_io::limits::Kind::Design.limit();
    let mut paths = std::collections::BTreeSet::new();
    for entry in entries {
        if entry.code != " M" || git.runtime_only(&entry.path) || is_work_items_data_path(Path::new(&entry.path))
            || safe_path(&entry.path).is_err()
        {
            continue;
        }
        let is_json_design = entry
            .path
            .rsplit_once('.')
            .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("json"))
            && manifest_json.contains(&entry.path);
        if !solidcraft_io::is_design_container_path(Path::new(&entry.path)) && !is_json_design {
            continue;
        }
        let regular = match git.tree_entry(&head, &entry.path)? {
            Some((mode, _)) => matches!(mode.as_str(), "100644" | "100755"),
            None => false,
        };
        if !regular {
            continue;
        }
        let candidate = git.root().join(&entry.path);
        let Ok(metadata) = std::fs::symlink_metadata(&candidate) else { continue };
        if !metadata.is_file() || metadata.len() > limit {
            continue;
        }
        let Ok(canonical) = std::fs::canonicalize(&candidate) else { continue };
        let Ok(canonical) = crate::path::plain_path(&canonical) else { continue };
        if canonical.starts_with(git.root()) {
            paths.insert(entry.path);
        }
    }
    Ok(paths.into_iter().collect())
}

/// JSON design paths declared by `.intcad/project.toml` at `head`. The work-tree manifest is
/// never read here: what Record now offers is what the committed project declared.
fn head_manifest_json_designs(git: &Git, head: &str) -> Result<std::collections::BTreeSet<String>, GitError> {
    const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
    const MANIFEST: &str = ".intcad/project.toml";
    // `tree_entry` distinguishes an absent manifest (no JSON designs by declaration) from a
    // failed read, which must stay a typed error rather than look like “none”.
    let Some((_mode, _blob)) = git.tree_entry(head, MANIFEST)? else {
        return Ok(std::collections::BTreeSet::new());
    };
    // Check the committed size before loading it: the manifest only decides which tracked JSON
    // designs Record now may list, and an oversized one lists none without a blob read.
    let spec = format!("{head}:{MANIFEST}");
    let size_output = git.output(&["cat-file", "-s", &spec])?;
    if !size_output.status.success() {
        return Err(GitError::Repository(
            "the committed project manifest size could not be read".into(),
        ));
    }
    let size = String::from_utf8_lossy(&size_output.stdout).trim().parse::<usize>()
        .map_err(|_| GitError::Repository("the committed project manifest size is not a number".into()))?;
    if size > MAX_MANIFEST_BYTES {
        eprintln!(
            "intcad-work-items: ignoring .intcad/project.toml at HEAD: {size} bytes is over the 1 MiB manifest limit"
        );
        return Ok(std::collections::BTreeSet::new());
    }
    let Some(bytes) = git.blob(head, MANIFEST)? else {
        return Err(GitError::Repository(
            "the committed project manifest could not be read".into(),
        ));
    };
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return Ok(std::collections::BTreeSet::new());
    };
    let Ok(value) = toml::from_str::<toml::Value>(text) else {
        return Ok(std::collections::BTreeSet::new());
    };
    let Some(designs) = value.get("designs").and_then(toml::Value::as_array) else {
        return Ok(std::collections::BTreeSet::new());
    };
    Ok(designs
        .iter()
        .filter_map(toml::Value::as_str)
        .filter(|path| safe_path(path).is_ok())
        .filter(|path| {
            path.rsplit_once('.')
                .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("json"))
        })
        .map(str::to_string)
        .collect())
}

/// Adopt the current bytes of exactly these paths through the same path as [`record_saved`].
///
/// This is the "Record now" route for a saved change whose background record job failed or
/// was interrupted. It accepts only paths in a fresh [`unrecorded_changes`] list, so an
/// arbitrary untracked file cannot be selected. It snapshots the current bytes first, so a
/// concurrent later save turns the attempt into [`RecordOutcome::Superseded`] rather than
/// recording the wrong bytes.
pub fn record_current(git: &Git, paths: &[String]) -> RecordOutcome {
    record_current_selection(git, Some(paths), || true)
}

/// Record now selects from a fresh checkout read rather than from the page's banner.
/// Recheck the caller's checkout identity after the reads and before the write.
pub fn record_current_changes(git: &Git, same_checkout: impl FnOnce() -> bool) -> RecordOutcome {
    record_current_selection(git, None, same_checkout)
}

fn record_current_selection(git: &Git, paths: Option<&[String]>, same_checkout: impl FnOnce() -> bool) -> RecordOutcome {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let read = git.bounded_reads(until, 64);
    let entries = match read.blocking_status() {
        Ok(entries) => entries,
        Err(error) => return not_recorded_situation(error.to_string(), super::Situation::CheckoutRead, false),
    };
    match classify_dirty(&read, &entries) {
        Ok(DirtyKind::Interrupted) => return record_admission_failure(record_journal_refusal(&read, CheckoutAdmission::BeforeLock)),
        Ok(DirtyKind::Unfinished) => return not_recorded_situation("an outside operation is still active", super::Situation::UnfinishedProject, false),
        Ok(DirtyKind::Other) if entries.is_empty() && paths.is_none() => return RecordOutcome::NoChange,
        Ok(DirtyKind::Other) if paths.is_none() => return not_recorded_situation("other project changes are present", super::Situation::OtherProjectChanges, false),
        Ok(_) => {}
        Err(error) => return not_recorded_situation(error.to_string(), super::Situation::of_git_read(&error), false),
    }
    let allowed = match paths {
        Some(_) => match recordable_entries(&read, entries) {
            Ok(paths) => paths,
            Err(error) => return not_recorded_situation(error.to_string(), super::Situation::CheckoutRead, false),
        },
        None => entries.into_iter().map(|entry| entry.path).collect(),
    };
    let paths = paths.unwrap_or(&allowed);
    if paths.is_empty() {
        return not_recorded("there are no saved project files to record", false);
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut requests = Vec::with_capacity(paths.len());
    for path in paths {
        let path = match normalize_index_path(git, path) {
            Ok(path) => path,
            Err(error) => return not_recorded(error.to_string(), true),
        };
        if let Err(error) = safe_path(&path) {
            return not_recorded(error.to_string(), false);
        }
        if !allowed.contains(&path) {
            return not_recorded(
                format!(
                    "`{path}` is not a tracked saved change awaiting recording; only tracked regular files reported by `unrecorded_changes` can be recorded now"
                ),
                false,
            );
        }
        if !seen.insert(path.clone()) {
            return not_recorded(format!("`{path}` was selected more than once"), false);
        }
        requests.push((path, None));
    }
    if !same_checkout() {
        return not_recorded_situation("the checkout changed while reading saved designs", super::Situation::Changed, false);
    }
    record_adoption(git, None, requests, RECORD_CURRENT_MESSAGE, || true)
}

fn not_recorded(reason: impl Into<String>, retryable: bool) -> RecordOutcome {
    not_recorded_flag(reason, retryable, false)
}

fn not_recorded_situation(reason: impl Into<String>, situation: super::Situation, retryable: bool) -> RecordOutcome {
    RecordOutcome::NotRecorded {
        reason: reason.into(),
        published: false,
        situation,
        retryable,
        identity: false,
    }
}

fn record_admission_failure(error: ActionError) -> RecordOutcome {
    let retryable = matches!(error, ActionError::Lock(LockError::Busy { .. }));
    not_recorded_situation(error.to_string(), super::PageError::of_action_read(&error).situation(), retryable)
}

fn not_recorded_flag(reason: impl Into<String>, retryable: bool, identity: bool) -> RecordOutcome {
    RecordOutcome::NotRecorded {
        reason: reason.into(),
        published: false,
        situation: super::Situation::NotRecorded,
        retryable,
        identity,
    }
}

fn not_recorded_error(error: &ActionError, retryable: bool) -> RecordOutcome {
    RecordOutcome::NotRecorded {
        reason: error.to_string(),
        published: false,
        situation: super::PageError::of_record(error).situation(),
        retryable,
        identity: error.is_identity(),
    }
}

fn is_object_id(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// The index spelling of a selected path.
///
/// A Windows checkout may report a design's path with a different case from the index or HEAD
/// (the file system is case-insensitive). Comparisons with `ls-tree`, the index and the status
/// must use one spelling, so this maps an exact or a unique ASCII-case-insensitive match back to
/// the index path. An exact match always wins; two different spellings are ambiguous and are left
/// to the ordinary "not a pending project change" refusal. No Windows host is available in this
/// checkout's tests; the pure match is unit-tested with a case-different spelling.
fn unique_index_spelling<'a>(
    path: &str,
    candidates: impl Iterator<Item = &'a str>,
    ignore_case: bool,
) -> Option<String> {
    let candidates: Vec<&str> = candidates.collect();
    if candidates.contains(&path) {
        return Some(path.to_string());
    }
    if !ignore_case {
        // A case-sensitive repository keeps the selected spelling: `box.sc` and `Box.sc` are
        // different files, and folding them would record the wrong one.
        return None;
    }
    let mut found: Option<&str> = None;
    for candidate in candidates {
        if candidate.eq_ignore_ascii_case(path) {
            if found.is_some_and(|existing| existing != candidate) {
                return None;
            }
            found = Some(candidate);
        }
    }
    found.map(str::to_string)
}

struct AdoptionPlan {
    path: String,
    blob: String,
    bytes: Vec<u8>,
    /// The baseline index entry: `(mode, object)` when the path was tracked.
    old: Option<(String, String)>,
}

/// Adopt saved bytes that the Engine already wrote. With `expected`, the branch must still be
/// the one the snapshot was taken on, at its captured baseline. A request without a blob
/// snapshots the file's current bytes now ("Record now").
fn record_adoption(
    git: &Git,
    expected: Option<(&str, &str)>,
    requests: Vec<(String, Option<String>)>,
    message: &str,
    authorized: impl Fn() -> bool,
) -> RecordOutcome {
    if let Err(error) = require_checkout_idle(git, CheckoutAdmission::BeforeLock) {
        return record_admission_failure(error);
    }
    let _lock = match Lock::acquire(git) {
        Ok(lock) => lock,
        Err(error) => return not_recorded_error(&error.into(), true),
    };
    if let Err(error) = require_checkout_idle(git, CheckoutAdmission::HoldingLock) {
        return record_admission_failure(error);
    }
    if !matches!(git.has_head(), Ok(true)) {
        return not_recorded(
            "the project has no baseline commit; commit its files before recording Work Items",
            false,
        );
    }
    match git.unsafe_configuration() {
        Ok(found) if !found.is_empty() => {
            return not_recorded(
                ActionError::UnsafeConfiguration(found).to_string(),
                false,
            );
        }
        Ok(_) => {}
        Err(error) => return not_recorded(error.to_string(), true),
    }
    // Publication refuses configured hooks and runs its own index/checkout writes with hooks
    // disabled. An adoption makes the same writes, so it takes the same gate: a configured
    // hooksPath or a reference-transaction/post-index-change hook would otherwise run inside the
    // record transaction.
    if let Err(error) = require_no_publication_hooks(git) {
        return not_recorded(error.to_string(), false);
    }
    match checkout_status_is_safe(git) {
        Ok(None) => {}
        Ok(Some(reason)) => return not_recorded(reason, false),
        Err(error) => return not_recorded(error.to_string(), true),
    }
    let (branch, base) = match git.branch_tip() {
        Ok(tip) => tip,
        Err(error) => return not_recorded(error.to_string(), false),
    };
    let branch_ref = format!("refs/heads/{branch}");
    if let Some((wanted_ref, wanted_base)) = expected {
        if branch_ref != wanted_ref {
            return not_recorded(
                "the checked-out branch changed since the save; retry the save on this branch",
                true,
            );
        }
        if base != wanted_base {
            return not_recorded(
                "the branch moved since the save was snapshotted; retry the save to record its new bytes",
                true,
            );
        }
    }
    if let Err(error) = git.require_identity() {
        return RecordOutcome::NotRecorded {
            reason: error.to_string(),
            published: false,
            situation: super::PageError::of_record(&super::ActionError::Git(error)).situation(),
            retryable: false,
            identity: true,
        };
    }

    // Normalize selected spellings to the index/HEAD spelling before comparing with status and
    // trees: a Windows save can name `box.sc` where the repository holds `Box.sc`.
    let mut normalized = Vec::with_capacity(requests.len());
    for (path, blob) in requests {
        match normalize_index_path(git, &path) {
            Ok(path) => normalized.push((path, blob)),
            Err(error) => return not_recorded(error.to_string(), true),
        }
    }
    let requests = normalized;

    let blocking = match git.blocking_status() {
        Ok(entries) => entries,
        Err(error) => return not_recorded(error.to_string(), true),
    };
    // A staged or conflicted entry is never part of an adoption. Refuse it by name before any
    // planning, rather than letting it fall through as an "outside the saved file(s)" list.
    if let Some(entry) = blocking.iter().find(|entry| {
        entry
            .code
            .as_bytes()
            .first()
            .is_some_and(|byte| !matches!(byte, b' ' | b'?'))
    }) {
        return not_recorded(
            format!(
                "the index already contains a change to `{}` (`{}`); commit, unstage or recover it, then retry",
                entry.path, entry.code
            ),
            false,
        );
    }
    let selected: std::collections::BTreeSet<&str> =
        requests.iter().map(|(path, _)| path.as_str()).collect();
    // A save records one observed save, so any other change is refused: the save job must not
    // claim a clean record while the project holds something else. "Record now" names the paths
    // the person chose, and stages exactly those; other changes stay in the work tree and stay
    // listed next time, but they do not block the explicit selection.
    if expected.is_some() {
        let mut others = Vec::new();
        for entry in &blocking {
            let allowed = selected.contains(entry.path.as_str())
                && matches!(entry.code.as_str(), " M" | "??");
            if !allowed {
                others.push(format!("{} {}", entry.code, entry.path));
            }
        }
        if !others.is_empty() {
            return not_recorded_situation(
                format!(
                    "the project has changes outside the saved file(s) ({}); inspect, commit or recover them, then retry",
                    others.join(", ")
                ),
                super::Situation::ForeignChanges,
                true,
            );
        }
    }

    let mut plans: Vec<AdoptionPlan> = Vec::new();
    for (path, wanted_blob) in requests {
        if let Err(error) = safe_path(&path) {
            return not_recorded(error.to_string(), false);
        }
        if git.runtime_only(&path) {
            return not_recorded(
                format!("`{path}` is runtime state, not project work"),
                false,
            );
        }
        let old = match git.tree_entry(&base, &path) {
            Ok(Some((mode, object))) if matches!(mode.as_str(), "100644" | "100755") => {
                Some((mode, object))
            }
            Ok(Some(_)) => {
                return not_recorded(
                    format!("`{path}` is not a regular project file"),
                    false,
                );
            }
            Ok(None) => None,
            Err(error) => return not_recorded(error.to_string(), true),
        };
        let bytes = match read_regular_worktree_file(git, &path) {
            Ok(bytes) => bytes,
            Err(ActionError::UnsafeFile(message)) => return not_recorded(message, false),
            Err(error) => return not_recorded(error.to_string(), true),
        };
        // Re-check the bytes that are actually being recorded; a snapshot's serialized fields
        // are not evidence. A JSON design is parsed once in this record job (bounded by the read
        // cap above); a container extension is a cheap header check, and a tracked container is
        // already project content. An arbitrary untracked JSON note or credential is never
        // adoptable.
        if !native_design_file(&path, &bytes, old.is_some()) {
            return not_recorded(
                format!(
                    "`{path}` is not a native IntCAD design; an arbitrary JSON or project file is never recorded as a design"
                ),
                false,
            );
        }
        let blob = match &wanted_blob {
            Some(wanted) => match git.hash_blob(&bytes) {
                Ok(current) if &current == wanted => wanted.clone(),
                Ok(_) => return RecordOutcome::Superseded,
                Err(error) => return not_recorded(error.to_string(), true),
            },
            None => match git.write_blob(&bytes) {
                Ok(blob) => blob,
                Err(error) => return not_recorded(error.to_string(), true),
            },
        };
        // Bytes identical to the baseline are not a change, even if Git refreshed the stat
        // cache and reports the path as modified.
        if old
            .as_ref()
            .is_some_and(|(_, old_blob)| old_blob == &blob)
        {
            continue;
        }
        let entry = blocking.iter().find(|entry| entry.path == path);
        match (entry.map(|entry| entry.code.as_str()), &old) {
            (Some("??"), None) => {}
            (Some(" M"), Some(_)) => {}
            (Some(code), _) => {
                return not_recorded(
                    format!("`{path}` is not a plain saved modification (`{code}`)"),
                    false,
                );
            }
            (None, _) => {
                return not_recorded(
                    format!(
                        "`{path}` is not a pending project change; it may be ignored or already committed"
                    ),
                    false,
                );
            }
        }
        plans.push(AdoptionPlan {
            path,
            blob,
            bytes,
            old,
        });
    }
    if plans.is_empty() {
        return RecordOutcome::NoChange;
    }

    if !authorized() {
        return not_recorded("the original writer is no longer authorized", false);
    }
    let action = format::new_id();
    let journal_path = match git.private("journal") {
        Ok(directory) => directory.join(format!("{action}.json")),
        Err(error) => return not_recorded(error.to_string(), true),
    };
    let mut journal = Journal {
        kind: JournalKind::Adoption,
        action: action.clone(),
        branch: branch.clone(),
        base: base.clone(),
        commit: None,
        tree: None,
        paths: plans
            .iter()
            .map(|plan| JournalPath {
                path: plan.path.clone(),
                new_sha256: sha256(&plan.bytes),
                old_sha256: None,
                old_exists: plan.old.is_some(),
                old_symlink: false,
                new_symlink: false,
                object: Some(plan.blob.clone()),
                old_object: plan.old.as_ref().map(|(_, object)| object.clone()),
                old_mode: plan.old.as_ref().map(|(mode, _)| mode.clone()),
            })
            .collect(),
        import_refs: None,
        publication: None,
        started_unix_nanos: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0),
    };
    if let Err(error) = write_json(&journal_path, &journal) {
        return not_recorded(error.to_string(), true);
    }
    #[cfg(test)]
    tests::interrupt_at("adoption-journal");
    #[cfg(test)]
    if let Err(error) = tests::move_branch_after_journal(git) {
        return not_recorded(error.to_string(), true);
    }
    #[cfg(test)]
    if let Err(error) = tests::stage_unrelated_after_journal(git) {
        return not_recorded(error.to_string(), true);
    }

    // May have published: keep the index and journal unless the ref is proved unchanged.
    let mut published = false;
    let outcome = (|| -> Result<RecordOutcome, ActionError> {
        #[cfg(test)]
        tests::install_late_index_hook(git);
        let mut add_args: Vec<String> = vec!["add".into(), "--".into()];
        for plan in &plans {
            add_args.push(format!(":(literal){}", plan.path));
        }
        // The index write is an internal publication step, never a user hook point. `git add`
        // can run post-index-change, so it disables hooks exactly like the publication path.
        git.text_without_hooks(&add_args)?;
        for plan in &plans {
            let entry = staged_entry(git, &plan.path)?;
            match entry {
                Some((mode, object, stage))
                    if stage == 0
                        && matches!(mode.as_str(), "100644" | "100755")
                        && object == plan.blob => {}
                Some(_) => {
                    return Err(ActionError::Verification(format!(
                        "the index did not stage exactly the saved bytes at `{}`",
                        plan.path
                    )));
                }
                None => {
                    return Err(ActionError::Verification(format!(
                        "the index has no entry for the saved path `{}`",
                        plan.path
                    )));
                }
            }
        }
        #[cfg(test)]
        tests::interrupt_at("adoption-staged");
        // `write-tree` may refresh the index, which can run post-index-change like `git add`.
        let tree = git.text_without_hooks(&["write-tree"])?;
        #[cfg(test)]
        tests::concurrent_index_after_staging(git)?;
        let base_tree = git.commit_tree(&base)?;
        if tree == base_tree {
            return Ok(RecordOutcome::NoChange);
        }
        verify_adoption_tree(git, &base_tree, &tree, &plans)?;
        if !authorized() {
            return Err(ActionError::Verification("the original writer is no longer authorized".into()));
        }
        let commit = git.commit_object(&tree, std::slice::from_ref(&base), message)?;
        journal.commit = Some(commit.clone());
        journal.tree = Some(tree.clone());
        write_json(&journal_path, &journal)?;
        verify_adoption_commit(git, &base, &commit, &plans)?;
        // Re-check the staged tree immediately before the ref update: an external index write
        // between verification and publication must not publish a tree nobody verified.
        if git.text_without_hooks(&["write-tree"])? != tree {
            return Err(ActionError::Verification(
                "the index changed before publication; inspect the pending action before retrying"
                    .into(),
            ));
        }
        if git.resolve(&branch_ref)? != base {
            return Err(ActionError::Verification("the branch changed before publication".into()));
        }
        if !authorized() {
            return Err(ActionError::Verification("the original writer is no longer authorized".into()));
        }
        let update = RefUpdate {
            name: branch_ref.clone(),
            new: commit.clone(),
            old: base.clone(),
        };
        if let Err((error, unchanged)) = update_ref_checked(git, &update) {
            published = !unchanged;
            return Err(error.into());
        }
        published = true;
        #[cfg(test)]
        tests::interrupt_at("adoption-ref");
        #[cfg(any(test, feature = "test-support"))]
        if take_test_fail_after_ref() {
            return Err(ActionError::Verification(
                "injected failure at `adoption-after-ref`".into(),
            ));
        }
        if git.ref_target(&branch_ref)?.as_deref() != Some(commit.as_str()) {
            return Err(ActionError::Verification(format!(
                "the branch `{branch}` did not advance to {commit}"
            )));
        }
        verify_adoption_commit(git, &base, &commit, &plans)?;
        Ok(RecordOutcome::Recorded {
            commit,
            tree,
            paths: plans.iter().map(|plan| plan.path.clone()).collect(),
            warning: None,
        })
    })();

    match outcome {
        Ok(RecordOutcome::NoChange) => {
            // A stat-dirty path can stage to the baseline tree. Restore the index entry so the
            // checkout remains clean, then retire the journal.
            if let Err(error) = restore_adoption_index_to_head(git, &plans) {
                return not_recorded(
                    format!(
                        "the index could not be restored after a no-change adoption ({error}); run recovery before recording again"
                    ),
                    false,
                );
            }
            if let Err(error) = remove_adoption_journal(&journal_path) {
                return not_recorded(
                    format!(
                        "the index was restored but its journal at `{}` could not be removed: {error}; run recover before recording again",
                        journal_path.display()
                    ),
                    false,
                );
            }
            RecordOutcome::NoChange
        }
        Ok(result) => {
            let mut result = result;
            if let Err(error) = remove_adoption_journal(&journal_path)
                && let RecordOutcome::Recorded { warning, .. } = &mut result
            {
                // The commit landed, so this is not a failed record. Report the blocked state
                // instead of silently claiming a clean checkout: only `recover` can retire the
                // journal, and until it does, later writes stay blocked.
                *warning = Some(format!(
                    "the commit landed but its journal at `{}` could not be removed: {error}; run recover before recording again",
                    journal_path.display()
                ));
            }
            result
        }
        Err(error) => {
            // Only roll the index back when the ref update definitely did not happen. A read
            // failure after an attempted update is not proof: keep the index and the journal so
            // `recover` can identify the landed commit and clean up without a second commit.
            if !published {
                if let Err(restore) = restore_adoption_index_to_head(git, &plans) {
                    return not_recorded(
                        format!(
                            "recording failed ({error}) and the index could not be restored ({restore}); run recovery before recording again"
                        ),
                        false,
                    );
                }
                if let Err(remove) = remove_adoption_journal(&journal_path) {
                    return not_recorded(
                        format!(
                            "recording failed ({error}), the index was restored, but its journal at `{}` could not be removed ({remove}); run recovery before recording again",
                            journal_path.display()
                        ),
                        false,
                    );
                }
                // The journal is gone and the selected entries are back at HEAD. An unrelated
                // staged entry (the same thing the pre-staged gate names) still makes a retry
                // dishonest until the person resolves it.
                let staged = match git.blocking_status() {
                    Ok(entries) => entries
                        .into_iter()
                        .filter(|entry| {
                            entry.code.as_bytes().first().is_some_and(|byte| !matches!(byte, b' ' | b'?'))
                        })
                        .map(|entry| format!("{} {}", entry.code, entry.path))
                        .collect::<Vec<_>>(),
                    Err(inspect) => {
                        return not_recorded(
                            format!(
                                "recording failed ({error}); the index could not be inspected after restoring ({inspect}); run recovery before recording again"
                            ),
                            false,
                        );
                    }
                };
                if !staged.is_empty() {
                    return not_recorded(
                        format!(
                            "recording failed ({error}); the index also has staged entries ({}); commit or unstage them, then retry",
                            staged.join(", ")
                        ),
                        false,
                    );
                }
                // A fresh snapshot (for example after an expected-old ref race) can retry.
                return not_recorded(error.to_string(), true);
            }
            // Once the ref may have advanced, only `recover` can resolve the journal; a fresh retry
            // would just hit the unfinished-action refusal.
            let mut outcome = not_recorded_error(&error, false);
            if let RecordOutcome::NotRecorded { published, .. } = &mut outcome {
                *published = true;
            }
            outcome
        }
    }
}

fn remove_adoption_journal(path: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    if tests::fail_journal_removal() {
        return Err(std::io::Error::other("injected journal removal failure"));
    }
    std::fs::remove_file(path)
}

/// The mode, object and stage of the index entry for one literal path.
pub(super) fn staged_entry(git: &Git, path: &str) -> Result<Option<(String, String, u32)>, ActionError> {
    // Bounded Git commands add `--literal-pathspecs`; asking for the same explicit rule here
    // makes the lookup identical on both handles and keeps magic characters literal.
    let output = git.output(&["--literal-pathspecs", "ls-files", "--stage", "-z", "--", path])?;
    if !output.status.success() {
        return Err(ActionError::Git(GitError::Repository(
            "`git ls-files` failed".into(),
        )));
    }
    let mut found = None;
    for field in output.stdout.split(|byte| *byte == 0) {
        if field.is_empty() {
            continue;
        }
        let Some(tab) = field.iter().position(|byte| *byte == b'\t') else {
            return Err(ActionError::Verification(
                "could not decode the index entry".into(),
            ));
        };
        if &field[tab + 1..] != path.as_bytes() {
            continue;
        }
        let text = std::str::from_utf8(&field[..tab]).map_err(|_| {
            ActionError::Verification("the index entry is not valid UTF-8".into())
        })?;
        let mut parts = text.split(' ');
        let (Some(mode), Some(object), Some(stage), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(ActionError::Verification(
                "could not decode the index entry".into(),
            ));
        };
        if found.is_some() {
            return Err(ActionError::Verification(format!(
                "more than one index entry matches `{path}`"
            )));
        }
        found = Some((
            mode.to_string(),
            object.to_string(),
            stage.parse::<u32>().map_err(|_| {
                ActionError::Verification("could not decode the index stage".into())
            })?,
        ));
    }
    Ok(found)
}

/// Read back a failed ref update. Only an exact old value permits index rollback.
pub(super) fn update_ref_checked(git: &Git, update: &RefUpdate) -> Result<(), (GitError, bool)> {
    let Err(error) = git.update_ref(update) else { return Ok(()) };
    let unchanged = match git.ref_target(&update.name) {
        Ok(Some(found)) if found == update.new => return Ok(()),
        Ok(Some(found)) => found == update.old,
        Ok(None) if update.old.bytes().all(|byte| byte == b'0') => {
            // ref_target also gives None for other unsuccessful show-ref statuses.
            git.output(&["show-ref", "--verify", "--quiet", &update.name])
                .is_ok_and(|output| output.status.code() == Some(1))
        }
        _ => false,
    };
    Err((error, unchanged))
}

/// Restore the selected index entries to the CURRENT HEAD tree after a clean pre-ref failure.
///
/// The branch may have moved while the journal existed. Restoring to the journal's adoption base
/// would then overwrite the branch's newer bytes in the index. Before changing anything, prove
/// that (a) every selected index entry is still either the journal base or the staged saved blob
/// (never a concurrent user change), and (b) HEAD holds either the base or the saved blob at that
/// path. Otherwise leave the index untouched and report a state that needs explicit recovery.
///
/// A person staging exactly the saved blob at the selected path is indistinguishable from this
/// app's own staging; that entry is restored to HEAD, while the work-tree bytes remain saved.
/// These checks are not atomic against a concurrent external Git command; such interleavings are
/// outside the threat model.
fn restore_adoption_index_to_head(git: &Git, plans: &[AdoptionPlan]) -> Result<(), ActionError> {
    let head = git.resolve("HEAD")?;
    let head_tree = git.commit_tree(&head)?;
    let same = |left: &Option<(String, String)>, right: &Option<(String, String)>| {
        left.as_ref().map(|(mode, object)| (mode.as_str(), object.as_str()))
            == right.as_ref().map(|(mode, object)| (mode.as_str(), object.as_str()))
    };
    let saved_entry = |entry: &Option<(String, String, u32)>, blob: &str| {
        entry.as_ref().is_some_and(|(mode, object, stage)| {
            *stage == 0 && matches!(mode.as_str(), "100644" | "100755") && object == blob
        })
    };
    for plan in plans {
        let index = staged_entry(git, &plan.path)?;
        let index_base = match (&index, &plan.old) {
            (None, None) => true,
            (Some((mode, object, 0)), Some((base_mode, base_object))) => {
                mode == base_mode && object == base_object
            }
            _ => false,
        };
        if !index_base && !saved_entry(&index, &plan.blob) {
            return Err(ActionError::Verification(format!(
                "the index entry for `{}` changed while recording; it was left untouched. Run recovery before recording again",
                plan.path
            )));
        }
        let head_entry = git.tree_entry(&head_tree, &plan.path)?;
        let head_is_base = same(&head_entry, &plan.old);
        let head_is_saved = head_entry.as_ref().is_some_and(|(mode, object)| {
            matches!(mode.as_str(), "100644" | "100755") && object == &plan.blob
        });
        if !head_is_base && !head_is_saved {
            return Err(ActionError::Verification(format!(
                "the branch now holds different bytes at `{}`; the index was left untouched. Run recovery before recording again",
                plan.path
            )));
        }
    }
    for plan in plans {
        let head_entry = git.tree_entry(&head_tree, &plan.path)?;
        match head_entry {
            Some((mode, object)) if matches!(mode.as_str(), "100644" | "100755") => {
                let args = [
                    "update-index",
                    "--add",
                    "--cacheinfo",
                    mode.as_str(),
                    object.as_str(),
                    plan.path.as_str(),
                ];
                git.text_without_hooks(&args)?;
            }
            None => {
                git.text_without_hooks(&[
                    "update-index",
                    "--force-remove",
                    "--",
                    plan.path.as_str(),
                ])?;
            }
            Some(_) => {
                return Err(ActionError::Verification(format!(
                    "`{}` is not a regular file in HEAD; the index was left untouched. Run recovery before recording again",
                    plan.path
                )));
            }
        }
    }
    Ok(())
}

fn changed_paths(git: &Git, from: &str, to: &str) -> Result<Vec<String>, ActionError> {
    let output = git.output(&[
        "diff-tree",
        "--no-commit-id",
        "-r",
        "-z",
        "--no-renames",
        "--name-only",
        from,
        to,
    ])?;
    if !output.status.success() {
        return Err(ActionError::Verification(
            "could not verify the adopted tree against its baseline".into(),
        ));
    }
    Ok(output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8_lossy(path).into_owned())
        .collect())
}

fn verify_adoption_tree(
    git: &Git,
    base_tree: &str,
    tree: &str,
    plans: &[AdoptionPlan],
) -> Result<(), ActionError> {
    let expected: std::collections::BTreeSet<&str> =
        plans.iter().map(|plan| plan.path.as_str()).collect();
    let changed: std::collections::BTreeSet<String> =
        changed_paths(git, base_tree, tree)?.into_iter().collect();
    if changed
        != expected.iter().map(|path| (*path).to_string()).collect()
    {
        return Err(ActionError::Verification(
            "the staged tree contains a change outside the saved paths".into(),
        ));
    }
    for plan in plans {
        match git.tree_entry(tree, &plan.path)? {
            Some((mode, object))
                if matches!(mode.as_str(), "100644" | "100755") && object == plan.blob => {}
            _ => {
                return Err(ActionError::Verification(format!(
                    "the staged tree does not hold the saved blob at `{}`",
                    plan.path
                )));
            }
        }
    }
    Ok(())
}

fn verify_adoption_commit(
    git: &Git,
    base: &str,
    commit: &str,
    plans: &[AdoptionPlan],
) -> Result<(), ActionError> {
    if git.parents(commit)? != [base.to_string()] {
        return Err(ActionError::Verification(
            "the adopted commit does not have the captured baseline as its only parent".into(),
        ));
    }
    let base_tree = git.commit_tree(base)?;
    let tree = git.commit_tree(commit)?;
    verify_adoption_tree(git, &base_tree, &tree, plans)
}

fn adoption_commit_matches(
    git: &Git,
    base: &str,
    commit: &str,
    entries: &[(String, String)],
) -> Result<bool, ActionError> {
    if !is_object_id(commit)
        || git.object_kind(commit)?.as_deref() != Some("commit")
        || git.parents(commit)? != [base.to_string()]
    {
        return Ok(false);
    }
    let base_tree = git.commit_tree(base)?;
    let tree = git.commit_tree(commit)?;
    let expected: std::collections::BTreeSet<&str> =
        entries.iter().map(|(path, _)| path.as_str()).collect();
    let changed: std::collections::BTreeSet<String> =
        changed_paths(git, &base_tree, &tree)?.into_iter().collect();
    if changed != expected.iter().map(|path| (*path).to_string()).collect() {
        return Ok(false);
    }
    for (path, object) in entries {
        match git.tree_entry(&tree, path)? {
            Some((mode, found))
                if matches!(mode.as_str(), "100644" | "100755") && &found == object => {}
            _ => return Ok(false),
        }
    }
    Ok(true)
}

/// Whether an unfinished action journal waits for `recover`. A caller that would otherwise say
/// "nothing to record" uses this to report the recovery refusal instead.
pub fn unfinished_action(git: &Git) -> bool {
    active_journal_exists(git)
}

fn active_journal_exists(git: &Git) -> bool {
    journal_pending(git, std::time::Instant::now() + std::time::Duration::from_secs(2)).unwrap_or(true)
}

fn journal_pending(git: &Git, until: std::time::Instant) -> Result<bool, GitError> {
    journal_pending_except(git, until, None)
}

fn journal_pending_except(git: &Git, until: std::time::Instant, own_journal: Option<&Path>) -> Result<bool, GitError> {
    let directory = git.private_read_path("journal");
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(GitError::CheckoutRead(error.to_string())),
    };
    for (index, entry) in entries.enumerate() {
        if index >= 1024 || std::time::Instant::now() >= until {
            return Err(GitError::ReadLimited);
        }
        let entry = entry.map_err(|error| GitError::CheckoutRead(error.to_string()))?;
        let path = entry.path();
        if Some(path.as_path()) != own_journal && path.extension().is_some_and(|extension| extension == "json") {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What a checked-out publication leaves after its ref update.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum PublicationCompletion {
    /// The ref, checkout and journal all describe the new commit. `paths` is the write set.
    Complete { paths: Vec<String> },
    /// The ref moved but the journal remains or the checkout does not match the new tree.
    NeedsRecovery,
}

/// Finish a checked-out publication whose compare-and-swap may have landed. If a publication
/// journal remains, run the existing recovery once; only then require all of: the exact ref, no
/// remaining journal for this publication, and a checkout equal to the new tree. Callers must
/// not hold the writer lock (recovery takes its own).
pub(super) fn finish_checked_out_publication(
    git: &Git,
    reference: &str,
    old: &str,
    new: &str,
) -> Result<PublicationCompletion, ActionError> {
    if publication_journal_pending(git, reference, new) {
        let _ = recover(git);
    }
    if publication_journal_pending(git, reference, new)
        || !publication_checkout_matches(git, reference, old, new)?
    {
        return Ok(PublicationCompletion::NeedsRecovery);
    }
    Ok(PublicationCompletion::Complete { paths: checkout_write_set(git, old, new)? })
}

/// Whether any active journal or preserved recovery archive names this publication.
fn publication_journal_pending(git: &Git, reference: &str, new: &str) -> bool {
    let active = git.private_read_path("journal");
    if let Ok(entries) = std::fs::read_dir(active) {
        for entry in entries.flatten() {
            if entry.path().extension().and_then(|extension| extension.to_str()) != Some("json") { continue; }
            let Ok(bytes) = std::fs::read(entry.path()) else { return true };
            let Ok(journal) = serde_json::from_slice::<Journal>(&bytes) else { return true };
            if journal.kind == JournalKind::Install
                && journal.publication.as_ref().is_some_and(|guard| guard.reference == reference && guard.new == new)
            {
                return true;
            }
        }
    }
    let recovery = git.private_read_path("recovery");
    if let Ok(entries) = std::fs::read_dir(recovery) {
        for entry in entries.flatten() {
            if entry.file_name() == "resolved" || !entry.file_type().is_ok_and(|kind| kind.is_dir()) { continue; }
            let Ok(bytes) = std::fs::read(entry.path().join("action.json")) else { continue };
            let Ok(manifest) = serde_json::from_slice::<ArchiveManifest>(&bytes) else { return true };
            if matches!(manifest.journal.kind, JournalKind::Install)
                && manifest.journal.publication.as_ref().is_some_and(|guard| guard.reference == reference && guard.new == new)
            {
                return true;
            }
        }
    }
    false
}

/// Whether the checkout is exactly the publication's new tree: ref, HEAD, index, and every
/// changed work-tree path.
fn publication_checkout_matches(
    git: &Git,
    reference: &str,
    old: &str,
    new: &str,
) -> Result<bool, ActionError> {
    if git.ref_target(reference)?.as_deref() != Some(new)
        || git.text(&["symbolic-ref", "--quiet", "HEAD"]).ok().as_deref() != Some(reference)
        || git.resolve("HEAD").ok().as_deref() != Some(new)
        || git.text_without_hooks(&["write-tree"]).ok().as_deref() != Some(git.commit_tree(new)?.as_str())
        || checkout_status_is_safe(git)?.is_some()
        || !git.blocking_status_at(Some(new))?.is_empty()
    {
        return Ok(false);
    }
    for path in checkout_write_set(git, old, new)? {
        let expected = git.blob(new, &path)?.as_deref().map(sha256);
        let installed = match checkout_file_digest(git.root(), &path, false) {
            Ok(digest) => digest,
            Err(ActionError::Path(_)) => return Ok(false),
            Err(error) => return Err(error),
        };
        if installed != expected { return Ok(false); }
    }
    Ok(true)
}

/// The commit message "Record now" uses for a saved change it did not observe a save for.
const RECORD_CURRENT_MESSAGE: &str = "Record saved design changes";

/// What recovery did with one unfinished journal.
#[derive(Clone, Debug, PartialEq)]
pub enum Recovery {
    /// The action had committed; cleanup finished without a second commit.
    Cleaned(String),
    /// The saved adoption's commit was verified and its journal removed.
    AdoptionRecorded { action: String, commit: String },
    /// The action had not committed; the original work-tree bytes were already intact.
    OriginalIntact {
        action: String,
        /// The settled journal belonged to a publication the person had confirmed.
        publication: bool,
    },
    /// A checked-out publication was finished after an interruption. `paths` are the files the
    /// publication installed, for the owner's guarded reload.
    PublicationCompleted { action: String, paths: Vec<String> },
    /// A checked-out publication was restored to the old tip after an interruption. `paths` are
    /// the files the restore put back.
    PublicationRestored { action: String, paths: Vec<String> },
    /// A saved adoption had not committed. The index entry is back at the baseline and the
    /// work-tree bytes were left alone, so the UI can show "saved changes not recorded" and
    /// offer Record now.
    SavedNotRecorded { action: String, paths: Vec<String> },
    /// Neither the old nor the new state could be proven; both were preserved.
    Manual { action: String, directory: PathBuf },
}

/// Finish or archive every unfinished journal. An intact unpublished import can safely roll back.
pub fn recover(git: &Git) -> Result<Vec<Recovery>, ActionError> {
    recover_tracked(git, || {})
}

/// Identifies the write-capable portion of recovery, after the writer lock is acquired.
pub fn recover_tracked(git: &Git, begin: impl FnOnce()) -> Result<Vec<Recovery>, ActionError> {
    let mut lock = Lock::acquire_for_recovery(git)?;
    require_checkout_idle(git, CheckoutAdmission::Recovery)?;
    begin();
    let outcomes = recover_journals(git)?;
    lock.finish_recovery();
    Ok(outcomes)
}

/// Resolve an adoption journal. Classification:
///
/// * The journal's commit is the branch tip and has the captured baseline as its only parent,
///   and its tree differs only at the journal paths with the saved blobs: the commit landed.
///   Remove the journal and report the verified adoption; never make a second commit.
/// * Otherwise, when the journal branch is still attached and at the baseline, put the index
///   entries back exactly as the baseline had them, leave the work-tree bytes untouched and
///   remove the journal. Report `SavedNotRecorded`: the UI offers Record now, and the saved
///   bytes remain (in the work tree, and as the journal's blob object). This is not `Manual`:
///   the adoption never installed anything, so there is no old/new work-tree state to
///   disambiguate even when a later external edit changed the file again.
/// * Only an ambiguous branch or index state is `Manual`: the branch moved somewhere else, the
///   checkout is detached from the journal branch, the baseline no longer exists, or the
///   journal entries cannot be restored. Then keep the journal in `recovery/<action>/` and
///   do not touch the index or the work tree.
fn recover_adoption(
    git: &Git,
    journal: Journal,
    journal_path: &Path,
) -> Result<Recovery, ActionError> {
    let mut entries = Vec::with_capacity(journal.paths.len());
    for entry in &journal.paths {
        safe_path(&entry.path)?;
        let Some(object) = entry.object.as_deref() else {
            return Err(ActionError::Verification(format!(
                "the adoption journal for `{}` has no saved object",
                entry.path
            )));
        };
        if !is_object_id(object) {
            return Err(ActionError::Verification(format!(
                "the adoption journal for `{}` has an invalid saved object",
                entry.path
            )));
        }
        entries.push((entry.path.clone(), object.to_string()));
    }
    if entries.is_empty() {
        return Err(ActionError::Verification(
            "the adoption journal has no paths".into(),
        ));
    }
    let branch_ref = format!("refs/heads/{}", journal.branch);
    let landed = match journal.commit.as_deref() {
        Some(commit) if git.ref_target(&branch_ref)?.as_deref() == Some(commit)
            && adoption_commit_matches(git, &journal.base, commit, &entries)? => Some(commit),
        _ => None,
    };
    if let Some(commit) = landed {
        std::fs::remove_file(journal_path).map_err(|error| {
            ActionError::Io(format!(
                "could not remove the finished adoption journal `{}`: {error}",
                journal_path.display()
            ))
        })?;
        #[cfg(unix)]
        sync_archive_parents(journal_path, git.git_dir())?;
        return Ok(Recovery::AdoptionRecorded { action: journal.action, commit: commit.to_owned() });
    }

    let attached = git
        .text(&["symbolic-ref", "--quiet", "HEAD"])
        .ok()
        .as_deref()
        == Some(branch_ref.as_str());
    let tip = git.ref_target(&branch_ref)?;
    if !attached || tip.as_deref() != Some(journal.base.as_str()) {
        let directory = archive_adoption_journal(git, &journal, journal_path)?;
        return Ok(Recovery::Manual {
            action: journal.action,
            directory,
        });
    }

    // The journal's "saved" blob is the only durable reference to bytes an external writer may
    // already have replaced. `SavedNotRecorded` is safe only when the work-tree file still holds
    // exactly B: then Record now can adopt it. If the file is missing, reverted to the baseline,
    // replaced by C, or is not a regular file, preserve B's bytes (and the journal) for a person
    // and report Manual. Never silently retire a journal that is the sole copy of a saved version.
    let mut ambiguous = false;
    for entry in &journal.paths {
        let Some(object) = entry.object.as_deref() else {
            ambiguous = true;
            break;
        };
        let Some(saved) = git.object_bytes(object)? else {
            ambiguous = true;
            break;
        };
        if sha256(&saved) != entry.new_sha256 {
            return Err(ActionError::Verification(format!(
                "the adoption journal's saved bytes for `{}` do not match its digest",
                entry.path
            )));
        }
        match read_recovery_file(git, &entry.path) {
            Ok(Some(bytes)) if sha256(&bytes) == entry.new_sha256 => {}
            Ok(Some(_)) | Ok(None) | Err(_) => {
                ambiguous = true;
                break;
            }
        }
    }
    if ambiguous {
        let directory = archive_adoption_journal(git, &journal, journal_path)?;
        return Ok(Recovery::Manual {
            action: journal.action,
            directory,
        });
    }

    for entry in &journal.paths {
        match (&entry.old_object, &entry.old_mode) {
            (Some(object), Some(mode)) if matches!(mode.as_str(), "100644" | "100755") => {
                let args = [
                    "update-index",
                    "--add",
                    "--cacheinfo",
                    mode.as_str(),
                    object.as_str(),
                    entry.path.as_str(),
                ];
                git.text_without_hooks(&args)?;
            }
            (None, None) => {
                git.text_without_hooks(&[
                    "update-index",
                    "--force-remove",
                    "--",
                    entry.path.as_str(),
                ])?;
            }
            _ => {
                let directory = archive_adoption_journal(git, &journal, journal_path)?;
                return Ok(Recovery::Manual {
                    action: journal.action,
                    directory,
                });
            }
        }
    }
    let base_tree = git.commit_tree(&journal.base)?;
    for entry in &journal.paths {
        let expected = git.tree_entry(&base_tree, &entry.path)?;
        let found = staged_entry(git, &entry.path)?;
        let matches = match (expected, found) {
            (None, None) => true,
            (Some((mode, object)), Some((found_mode, found_object, 0))) => {
                mode == found_mode && object == found_object
            }
            _ => false,
        };
        if !matches {
            return Err(ActionError::Verification(format!(
                "could not restore the index entry for `{}`; inspect the checkout before retrying recovery",
                entry.path
            )));
        }
    }
    std::fs::remove_file(journal_path).map_err(|error| {
        ActionError::Io(format!(
            "could not remove the saved adoption journal `{}`: {error}",
            journal_path.display()
        ))
    })?;
    #[cfg(unix)]
    sync_archive_parents(journal_path, git.git_dir())?;
    Ok(Recovery::SavedNotRecorded {
        action: journal.action,
        paths: entries.into_iter().map(|(path, _)| path).collect(),
    })
}

fn archive_adoption_journal(
    git: &Git,
    journal: &Journal,
    journal_path: &Path,
) -> Result<PathBuf, ActionError> {
    let directory = git.private(&format!("recovery/{}", journal.action))?;
    // The journal may be the only reference to the saved bytes; copy them out of the object
    // database before the journal is retired so `recover` never discards a saved version. The
    // saved file is named by its digest and the manifest maps the original path to it, so no
    // journal path ever becomes an archive filename.
    let mut files = Vec::with_capacity(journal.paths.len());
    for entry in &journal.paths {
        let object = entry.object.as_deref().ok_or_else(|| {
            ActionError::Verification(format!(
                "the adoption journal for `{}` has no saved object",
                entry.path
            ))
        })?;
        let bytes = git.object_bytes(object)?.ok_or_else(|| {
            ActionError::Verification(format!(
                "the adoption journal's saved object for `{}` is missing",
                entry.path
            ))
        })?;
        if sha256(&bytes) != entry.new_sha256 {
            return Err(ActionError::Verification(format!(
                "the adoption journal's saved bytes for `{}` do not match its digest",
                entry.path
            )));
        }
        write_or_verify_archive_file(
            git,
            &directory,
            &format!("saved/{}", entry.new_sha256),
            &bytes,
        )?;
        files.push(ArchiveFile {
            path: entry.path.clone(),
            sha256: entry.new_sha256.clone(),
            mode: entry.old_mode.clone().unwrap_or_else(|| "100644".into()),
            kind: "adoption".into(),
            label: "saved".into(),
        });
    }
    let archive = ArchiveManifest {
        action: journal.action.clone(),
        files,
        journal: journal.clone(),
    };
    let manifest = serde_json::to_vec_pretty(&archive)
        .map_err(|error| ActionError::Io(error.to_string()))?;
    write_or_verify_archive_json(git, &directory, "action.json", &manifest)?;
    std::fs::remove_file(journal_path).map_err(|error| {
        ActionError::Io(format!(
            "could not archive the adoption journal `{}`: {error}",
            journal_path.display()
        ))
    })?;
    #[cfg(unix)]
    sync_archive_parents(journal_path, git.git_dir())?;
    Ok(directory)
}

/// A saved design an interrupted adoption kept in a recovery archive, or an unfinished delivery
/// whose checkout recovery preserved. Adoption archives are under `saved/<sha256>` and
/// `action.json` maps the original path to its digest; publication archives carry the full
/// journal in `action.json` and can only be inspected or discarded.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryArchive {
    pub action: String,
    /// `adoption` or `publication`.
    pub kind: String,
    pub files: Vec<RecoveryArchiveFile>,
    /// At least one entry is not a design this window may restore; the archive is only a manual
    /// artifact.
    pub manual_only: bool,
    pub manual: Vec<RecoveryArchiveManual>,
    pub decisions: Vec<&'static str>,
    #[serde(skip)]
    pub publication_target: Option<String>,
}

/// The paths an unfinished delivery would reset, after the person asked once without confirming.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscardConfirmation {
    pub action: String,
    pub paths: Vec<String>,
}

/// What a discard did, or the confirmation it needs first.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DiscardOutcome {
    ConfirmationRequired { action: String, paths: Vec<String> },
    Discarded { action: String, paths: Vec<String> },
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryArchiveManual {
    pub path: String,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryArchiveFile {
    pub path: String,
    pub sha256: String,
    pub old_sha256: Option<String>,
    pub saved_size: u64,
    pub current_sha256: Option<String>,
    pub current_size: Option<u64>,
    /// The work-tree file differs from the archive's base and the person must confirm replacing it.
    pub needs_confirmation: bool,
}

/// What a restore did, or the replacement the person must confirm first.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RestoreOutcome {
    Restored { paths: Vec<String> },
    ConfirmationRequired { files: Vec<RestoreConflict> },
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreConflict {
    pub action: String,
    pub path: String,
    pub current_size: Option<u64>,
    pub current_sha256: Option<String>,
    pub saved_size: u64,
    pub saved_sha256: String,
}

/// Every unresolved adoption archive in this repository's private recovery area.
pub fn recovery_archives(git: &Git) -> Result<Vec<RecoveryArchive>, ActionError> {
    // A read must not create the private state directory. A missing archive area is empty; every
    // other failure is a typed read error the page keeps visible.
    let directory = git.private_read_path("recovery");
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(ActionError::Io(error.to_string())),
    };
    let mut archives = Vec::new();
    let idle = std::cell::OnceCell::new();
    for entry in entries {
        let entry = entry.map_err(|error| ActionError::Io(error.to_string()))?;
        if !entry.file_type().map_err(|error| ActionError::Io(error.to_string()))?.is_dir() {
            continue;
        }
        if entry.file_name() == "resolved" {
            continue;
        }
        let manifest_path = entry.path().join("action.json");
        let Ok(bytes) = read_private_regular(git, &manifest_path, Some(solidcraft_io::limits::Kind::Design.limit())) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_slice::<ArchiveManifest>(&bytes) else { continue };
        let decisions_available = format::safe_id(&manifest.action).is_ok()
            && entry.file_name() == std::ffi::OsStr::new(&manifest.action)
            && !directory.join("resolved").join(&manifest.action).exists()
            && *idle.get_or_init(|| require_checkout_idle(git, CheckoutAdmission::BeforeLock).is_ok());
        if !matches!(manifest.journal.kind, JournalKind::Adoption) {
            if manifest.journal.publication.is_none() {
                continue;
            }
            let Some(guard) = manifest.journal.publication.as_ref() else { continue };
            let files = manifest.journal.paths.iter().map(|entry| RecoveryArchiveFile {
                path: entry.path.clone(),
                sha256: entry.new_sha256.clone(),
                old_sha256: entry.old_sha256.clone(),
                saved_size: manifest.files.iter()
                    .filter(|file| file.path == entry.path)
                    .map(|file| file.sha256.len() as u64)
                    .max().unwrap_or(0),
                current_sha256: None,
                current_size: None,
                needs_confirmation: false,
            }).collect();
            let mut decisions = Vec::new();
            if decisions_available && matches!(manifest.journal.kind, JournalKind::Install) {
                if publication_keep_target(git, &manifest.journal).is_ok() {
                    decisions.push("keep");
                } else if check_discard_publication(git, &manifest.journal, guard).is_ok() {
                    decisions.push("discard");
                }
            }
            archives.push(RecoveryArchive {
                action: manifest.action,
                kind: "publication".into(),
                files,
                manual_only: false,
                manual: Vec::new(),
                decisions,
                publication_target: Some(guard.reference.clone()),
            });
            continue;
        }
        let head = git.resolve("HEAD").ok();
        let mut files = Vec::new();
        let mut manual = Vec::new();
        for file in &manifest.files {
            if file.kind != "adoption" || file.label != "saved" {
                manual.push(RecoveryArchiveManual { path: file.path.clone(), reason: "not a saved design".into() });
                continue;
            }
            if !is_sha256(&file.sha256) {
                manual.push(RecoveryArchiveManual { path: file.path.clone(), reason: "invalid digest".into() });
                continue;
            }
            if safe_path(&file.path).is_err() || !solidcraft_io::is_design_path(&file.path) {
                manual.push(RecoveryArchiveManual { path: file.path.clone(), reason: "not a design".into() });
                continue;
            }
            let Ok(saved) = read_private_regular(git, &entry.path().join("saved").join(&file.sha256), Some(solidcraft_io::limits::Kind::Design.limit())) else {
                manual.push(RecoveryArchiveManual { path: file.path.clone(), reason: "cannot be read".into() });
                continue;
            };
            let tracked = head.as_deref().is_some_and(|head| git.tree_entry(head, &file.path).ok().flatten().is_some());
            if sha256(&saved) != file.sha256 || !native_design_file(&file.path, &saved, tracked) {
                manual.push(RecoveryArchiveManual { path: file.path.clone(), reason: "not a native design".into() });
                continue;
            }
            let old_sha256 = manifest.journal.paths.iter()
                .find(|path| path.path == file.path)
                .and_then(|path| path.old_sha256.clone());
            let current = match current_worktree_bytes(git, &file.path) {
                Ok(current) => current,
                Err(error) => {
                    let reason = if error.to_string().contains("size limit") { "too large" } else { "cannot be read" };
                    manual.push(RecoveryArchiveManual { path: file.path.clone(), reason: reason.into() });
                    files.clear();
                    break;
                }
            };
            let current_sha256 = current.as_ref().map(|bytes| sha256(bytes));
            let needs_confirmation = current_sha256 != old_sha256;
            files.push(RecoveryArchiveFile {
                path: file.path.clone(),
                sha256: file.sha256.clone(),
                old_sha256,
                saved_size: saved.len() as u64,
                current_size: current.as_ref().map(|bytes| bytes.len() as u64),
                current_sha256,
                needs_confirmation,
            });
        }
        if !manual.is_empty() {
            files.clear();
        }
        if files.is_empty() && manual.is_empty() {
            continue;
        }
        let decisions = if decisions_available && manual.is_empty() { vec!["restore", "keep"] } else { Vec::new() };
        archives.push(RecoveryArchive { action: manifest.action, kind: "adoption".into(), files,
            manual_only: !manual.is_empty(), manual, decisions, publication_target: None });
    }
    archives.sort_by(|left, right| left.action.cmp(&right.action));
    Ok(archives)
}

/// Restore an adoption archive's saved bytes to the work tree. The owner guard runs under the
/// Work Items writer lock; a differing current file needs explicit confirmation.
pub fn restore_recovery_archive(
    git: &Git,
    action: &str,
    confirm: bool,
    expected_current: Option<&std::collections::BTreeMap<String, Option<String>>>,
    guard: impl FnOnce() -> Result<(), (super::RefusalReason, String)>,
) -> Result<RestoreOutcome, ActionError> {
    restore_recovery_archive_tracked(git, action, confirm, expected_current, guard, || {})
}

pub fn restore_recovery_archive_tracked(
    git: &Git,
    action: &str,
    confirm: bool,
    expected_current: Option<&std::collections::BTreeMap<String, Option<String>>>,
    guard: impl FnOnce() -> Result<(), (super::RefusalReason, String)>,
    begin: impl FnOnce(),
) -> Result<RestoreOutcome, ActionError> {
    format::safe_id(action)?;
    let _lock = Lock::acquire(git)?;
    require_checkout_idle(git, CheckoutAdmission::HoldingLock)?;
    guard().map_err(|(reason, message)| ActionError::refused(reason, message))?;
    let (directory, manifest) = load_recovery_archive(git, action)?;
    let head = git.resolve("HEAD")?;
    let limit = solidcraft_io::limits::Kind::Design.limit();
    let mut plans = Vec::new();
    let mut conflicts = Vec::new();
    for file in &manifest.files {
        if file.kind != "adoption" || file.label != "saved" {
            continue;
        }
        if !is_sha256(&file.sha256) {
            return Err(ActionError::UnsafeFile(format!("the recovery archive names an invalid digest for `{}`", file.path)));
        }
        safe_path(&file.path)?;
        if !solidcraft_io::is_design_path(&file.path) {
            return Err(ActionError::UnsafeFile(format!("`{}` is not a design file", file.path)));
        }
        let saved = read_private_regular(git, &directory.join("saved").join(&file.sha256), Some(limit))?;
        if sha256(&saved) != file.sha256 {
            return Err(ActionError::Verification(format!(
                "the saved recovery bytes for `{}` do not match their digest",
                file.path
            )));
        }
        let tracked = git.tree_entry(&head, &file.path)?.is_some();
        if !native_design_file(&file.path, &saved, tracked) {
            return Err(ActionError::UnsafeFile(format!("`{}` is not a native design", file.path)));
        }
        let old_sha256 = manifest.journal.paths.iter()
            .find(|path| path.path == file.path)
            .and_then(|path| path.old_sha256.clone());
        let current = current_worktree_bytes(git, &file.path)?;
        let current_sha256 = current.as_ref().map(|bytes| sha256(bytes));
        if current_sha256 != old_sha256 {
            conflicts.push(RestoreConflict {
                action: action.to_string(),
                path: file.path.clone(),
                current_size: current.as_ref().map(|bytes| bytes.len() as u64),
                current_sha256,
                saved_size: saved.len() as u64,
                saved_sha256: file.sha256.clone(),
            });
        }
        plans.push((file.path.clone(), saved));
    }
    if !conflicts.is_empty() {
        if !confirm {
            return Ok(RestoreOutcome::ConfirmationRequired { files: conflicts });
        }
        let pins_match = expected_current.is_some_and(|pins| {
            pins.len() == conflicts.len()
                && conflicts.iter().all(|file| pins.get(&file.path) == Some(&file.current_sha256))
        });
        if !pins_match {
            return Err(ActionError::refused(super::RefusalReason::FileChanged, "the file changed since you looked; review it again"));
        }
    }
    begin();
    if plans.is_empty() {
        resolve_recovery_archive(git, action)?;
        return Ok(RestoreOutcome::Restored { paths: Vec::new() });
    }
    write_restored_files(git, &plans)?;
    resolve_recovery_archive(git, action)?;
    Ok(RestoreOutcome::Restored { paths: plans.into_iter().map(|(path, _)| path).collect() })
}

/// Keep the checkout as it is and retain the archive under resolved recovery.
pub fn keep_recovery_archive(git: &Git, action: &str) -> Result<(), ActionError> {
    keep_recovery_archive_tracked(git, action, || {}).map(|_| ())
}

pub fn keep_recovery_archive_tracked(git: &Git, action: &str, begin: impl FnOnce()) -> Result<Option<String>, ActionError> {
    format::safe_id(action)?;
    let _lock = Lock::acquire(git)?;
    require_checkout_idle(git, CheckoutAdmission::HoldingLock)?;
    let (_, manifest) = load_archive_manifest(git, action)?;
    let target = if matches!(manifest.journal.kind, JournalKind::Adoption) {
        if recovery_archives(git)?.iter().any(|archive| archive.action == action && archive.manual_only) {
            return Err(ActionError::refused(super::RefusalReason::RecoveryManual, "this recovery archive is manual only"));
        }
        None
    } else {
        Some(publication_keep_target(git, &manifest.journal)?.to_owned())
    };
    begin();
    resolve_recovery_archive(git, action)?;
    Ok(target)
}

fn publication_keep_target<'a>(git: &Git, journal: &'a Journal) -> Result<&'a str, ActionError> {
    let publication = journal.publication.as_ref().filter(|_| matches!(journal.kind, JournalKind::Install))
        .ok_or_else(|| ActionError::refused(super::RefusalReason::RecoveryManual, "this recovery archive is manual only"))?;
    let target = git.ref_target(&publication.reference)?;
    if matches!(target.as_deref(), Some(tip) if tip == publication.old || tip == publication.new) {
        return Err(ActionError::refused(super::RefusalReason::InvalidInput,
            "the publication target still matches the archive; use Recover or Discard instead"));
    }
    Ok(&publication.reference)
}

/// Discard an unfinished delivery whose target ref never advanced. The first call returns the
/// paths it would reset; only a second, confirmed call writes. Every journal path must still hold
/// the old version, the new version, or a line-ending conversion of one of them. The target ref
/// must still equal the journal's `old`, so a delivery that moved is never discarded. Index and
/// work tree are reset path by path to that exact commit, leaving every other path untouched, and
/// the archive is moved to `recovery/resolved/<action>`.
pub fn discard_publication_archive(
    git: &Git,
    action: &str,
    confirm: bool,
    guard: impl FnOnce() -> Result<(), (super::RefusalReason, String)>,
) -> Result<DiscardOutcome, ActionError> {
    discard_publication_archive_tracked(git, action, confirm, guard, || {})
}

pub fn discard_publication_archive_tracked(
    git: &Git,
    action: &str,
    confirm: bool,
    guard: impl FnOnce() -> Result<(), (super::RefusalReason, String)>,
    begin: impl FnOnce(),
) -> Result<DiscardOutcome, ActionError> {
    format::safe_id(action)?;
    let _lock = Lock::acquire(git)?;
    require_checkout_idle(git, CheckoutAdmission::HoldingLock)?;
    let (_directory, manifest) = load_archive_manifest(git, action)?;
    if !matches!(manifest.journal.kind, JournalKind::Install) {
        return Err(ActionError::refused(super::RefusalReason::RecoveryNotDelivery, "this recovery archive is not an unfinished delivery"));
    }
    let publication = manifest.journal.publication.clone()
        .ok_or_else(|| ActionError::refused(super::RefusalReason::RecoveryNotDelivery, "this recovery archive is not an unfinished delivery"))?;
    guard().map_err(|(reason, message)| ActionError::refused(reason, message))?;
    let journal = &manifest.journal;
    let paths = check_discard_publication(git, journal, &publication)?;
    finish_discard_publication(git, action, confirm, begin, journal, &publication, paths)
}

fn check_discard_publication(git: &Git, journal: &Journal, publication: &PublicationGuard) -> Result<Vec<String>, ActionError> {
    let Some(commit) = journal.commit.as_deref() else {
        return Err(ActionError::refused(super::RefusalReason::RecoveryNotDelivery, "the unfinished delivery has no candidate commit"));
    };
    if git.ref_target(&publication.reference)?.as_deref() != Some(publication.old.as_str()) {
        return Err(ActionError::refused(
            super::RefusalReason::DeliveryMoved,
            format!("the delivery target `{}` moved; inspect it before discarding", publication.reference),
        ));
    }
    let branch = format!("refs/heads/{}", journal.branch);
    if git.text(&["symbolic-ref", "--quiet", "HEAD"]).ok().as_deref() != Some(branch.as_str())
        || git.resolve("HEAD").ok().as_deref() != Some(publication.old.as_str())
    {
        return Err(ActionError::refused(
            super::RefusalReason::CheckoutMoved,
            "the checkout is not at the unfinished delivery's starting commit",
        ));
    }
    let paths: Vec<String> = journal.paths.iter().map(|entry| entry.path.clone()).collect();
    for entry in &journal.paths {
        safe_path(&entry.path)?;
        if entry.old_symlink || entry.new_symlink {
            return Err(ActionError::refused(
                super::RefusalReason::RecoveryManual,
                format!("`{}` is a symbolic link; this window cannot discard it here", entry.path),
            ));
        }
        let current = read_recovery_file(git, &entry.path)?;
        if !publication_path_matches(git, commit, &publication.old, entry, current.as_deref())? {
            return Err(ActionError::refused(
                super::RefusalReason::FileChanged,
                format!("`{}` holds bytes that are neither the unfinished delivery's old nor new version", entry.path),
            ));
        }
        // The work-tree bytes are not the whole state: a staged edit at this path would be
        // replaced by `update-index` below even though the file on disk still matches. Accept
        // only the journal's old or new index entry (or no entry for a path absent from both).
        let old_entry = git.tree_entry(&publication.old, &entry.path)?;
        let new_entry = git.tree_entry(commit, &entry.path)?;
        let index_matches = match staged_entry(git, &entry.path) {
            Ok(Some((mode, object, 0))) => [old_entry, new_entry].into_iter().flatten()
                .any(|(expected_mode, expected_object)| expected_mode == mode && expected_object == object),
            Ok(None) => old_entry.is_none(),
            // A conflict stage, several entries or an unreadable entry are not either version.
            Ok(Some(_)) | Err(ActionError::Verification(_)) => false,
            Err(error) => return Err(error),
        };
        if !index_matches {
            return Err(ActionError::refused(
                super::RefusalReason::FileChanged,
                format!("`{}` holds bytes that are neither the unfinished delivery's old nor new version", entry.path),
            ));
        }
    }
    let journal_paths: std::collections::BTreeSet<&str> = paths.iter().map(String::as_str).collect();
    if let Some(entry) = git.blocking_status_at(Some(&publication.old))?
        .iter().find(|entry| !journal_paths.contains(entry.path.as_str()))
    {
        return Err(ActionError::refused(
            super::RefusalReason::FileChanged,
            format!("the project has changes outside the unfinished delivery: `{}`", entry.path),
        ));
    }
    Ok(paths)
}

fn finish_discard_publication(
    git: &Git, action: &str, confirm: bool, begin: impl FnOnce(),
    journal: &Journal, publication: &PublicationGuard, paths: Vec<String>,
) -> Result<DiscardOutcome, ActionError> {
    if !confirm {
        return Ok(DiscardOutcome::ConfirmationRequired { action: action.into(), paths });
    }
    let mut restore = Vec::new();
    let mut remove = Vec::new();
    for entry in &journal.paths {
        match git.tree_entry(&publication.old, &entry.path)? {
            Some((mode, object)) if matches!(mode.as_str(), "100644" | "100755") => {
                let bytes = git.blob(&publication.old, &entry.path)?.ok_or_else(|| {
                    ActionError::Verification(format!("the starting commit has no bytes for `{}`", entry.path))
                })?;
                restore.push((entry.path.clone(), bytes));
                remove.push((entry.path.clone(), Some((mode, object))));
            }
            Some(_) => {
                return Err(ActionError::refused(
                    super::RefusalReason::RecoveryManual,
                    format!("`{}` is not a regular file in the starting commit", entry.path),
                ));
            }
            None => remove.push((entry.path.clone(), None)),
        }
    }
    begin();
    if !restore.is_empty() {
        write_restored_files(git, &restore)?;
    }
    for (path, entry) in &remove {
        match entry {
            Some((mode, object)) => {
                git.text_without_hooks(&[
                    "update-index", "--add", "--cacheinfo", mode, object, path,
                ])?;
            }
            None => {
                git.text_without_hooks(&["update-index", "--force-remove", "--", path])?;
                let at = git.toplevel().join(path);
                match std::fs::remove_file(&at) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(ActionError::Io(format!("could not remove `{}`: {error}", at.display()))),
                }
            }
        }
    }
    let start_tree = git.commit_tree(&publication.old)?;
    if git.text_without_hooks(&["write-tree"])? != start_tree
        || !git.blocking_status_at(Some(&publication.old))?.is_empty()
    {
        return Err(ActionError::Verification(
            "the discard did not restore the checkout; the archive is kept".into(),
        ));
    }
    for entry in &journal.paths {
        let expected = entry.old_sha256.as_deref();
        let current = checkout_file_digest(git.root(), &entry.path, entry.old_symlink)?;
        if current.as_deref() != expected {
            return Err(ActionError::Verification(format!(
                "the discard did not restore `{}`; the archive is kept",
                entry.path
            )));
        }
    }
    resolve_recovery_archive(git, action)?;
    Ok(DiscardOutcome::Discarded { action: action.into(), paths })
}

/// Whether a work-tree path holds exactly one version's bytes, or Git's own line-ending/filter
/// conversion of them. `None` means absent. Both the journal's new version and the target's old
/// version are accepted.
fn publication_path_matches(
    git: &Git,
    new_commit: &str,
    old_commit: &str,
    entry: &JournalPath,
    current: Option<&[u8]>,
) -> Result<bool, ActionError> {
    if publication_version_matches(
        git,
        new_commit,
        &entry.path,
        current,
        &entry.new_sha256,
        !entry.new_sha256.is_empty(),
    )? {
        return Ok(true);
    }
    publication_version_matches(
        git,
        old_commit,
        &entry.path,
        current,
        entry.old_sha256.as_deref().unwrap_or_default(),
        entry.old_exists,
    )
}

/// Compare one version's digest with the current bytes, accepting the filtered checkout form.
fn publication_version_matches(
    git: &Git,
    commit: &str,
    path: &str,
    current: Option<&[u8]>,
    digest: &str,
    exists: bool,
) -> Result<bool, ActionError> {
    match (exists.then_some(digest).filter(|digest| !digest.is_empty()), current) {
        (None, None) => Ok(true),
        (Some(digest), Some(bytes)) if sha256(bytes) == digest => Ok(true),
        (Some(_), Some(bytes)) => {
            if let Some(blob) = git.blob(commit, path)? && line_endings_equal(bytes, &blob) {
                return Ok(true);
            }
            let filtered = git.output(&["cat-file", "--filters", &format!("{commit}:{path}")])?;
            Ok(filtered.status.success() && filtered.stdout == bytes)
        }
        _ => Ok(false),
    }
}

/// Whether two byte strings differ only by CRLF vs LF line endings.
fn line_endings_equal(left: &[u8], right: &[u8]) -> bool {
    fn plain(bytes: &[u8]) -> Vec<u8> {
        let mut plain = Vec::with_capacity(bytes.len());
        let mut index = 0;
        while let Some(&byte) = bytes.get(index) {
            if byte == b'\r' && bytes.get(index + 1) == Some(&b'\n') {
                index += 1;
                continue;
            }
            plain.push(byte);
            index += 1;
        }
        plain
    }
    left == right || plain(left) == plain(right)
}

fn current_worktree_bytes(git: &Git, path: &str) -> Result<Option<Vec<u8>>, ActionError> {
    let path = git.toplevel().join(path);
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(ActionError::Io(format!("could not inspect `{}`: {error}", path.display()))),
    };
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Ok(None);
    }
    let limit = solidcraft_io::limits::Kind::Design.limit();
    if metadata.len() > limit {
        return Err(ActionError::UnsafeFile(format!("`{}` exceeds the design size limit", path.display())));
    }
    let file = std::fs::File::open(&path)
        .map_err(|error| ActionError::Io(format!("could not open `{}`: {error}", path.display())))?;
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1)).read_to_end(&mut bytes)
        .map_err(|error| ActionError::Io(format!("could not read `{}`: {error}", path.display())))?;
    if bytes.len() as u64 > limit {
        return Err(ActionError::UnsafeFile(format!("`{}` exceeds the design size limit", path.display())));
    }
    Ok(Some(bytes))
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static BEFORE_SHARED_COMMIT: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

/// Run once, immediately before the shared record writer creates its first object. Test-only.
#[cfg(any(test, feature = "test-support"))]
pub fn set_test_before_shared_commit(hook: Box<dyn FnOnce()>) {
    BEFORE_SHARED_COMMIT.with(|slot| *slot.borrow_mut() = Some(hook));
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Run once before a checked-out publication installs its files. Test-only.
    static BEFORE_PUBLICATION_INSTALL: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    /// Run once after a checked-out publication verified its tree and before its ref update.
    static BEFORE_PUBLICATION_REF: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    /// Run once after a checked-out publication verified the checkout and before it installs.
    static BEFORE_CHECKOUT_INSTALL: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    /// Run once after the shared writer built its tree and before it commits. Test-only.
    static AFTER_SHARED_TREE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    /// Run once after the shared writer committed and before it updates the ref. Test-only.
    static BEFORE_SHARED_REF: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(any(test, feature = "test-support"))]
pub fn set_test_before_publication_install(hook: Box<dyn FnOnce()>) {
    BEFORE_PUBLICATION_INSTALL.with(|slot| *slot.borrow_mut() = Some(hook));
}

#[cfg(any(test, feature = "test-support"))]
pub fn set_test_before_checkout_install(hook: Box<dyn FnOnce()>) {
    BEFORE_CHECKOUT_INSTALL.with(|slot| *slot.borrow_mut() = Some(hook));
}

#[cfg(any(test, feature = "test-support"))]
pub fn set_test_before_publication_ref(hook: Box<dyn FnOnce()>) {
    BEFORE_PUBLICATION_REF.with(|slot| *slot.borrow_mut() = Some(hook));
}

#[cfg(any(test, feature = "test-support"))]
fn before_publication_install() {
    let hook = BEFORE_PUBLICATION_INSTALL.with(|slot| slot.borrow_mut().take());
    if let Some(hook) = hook { hook(); }
}

#[cfg(any(test, feature = "test-support"))]
fn before_publication_ref() {
    let hook = BEFORE_PUBLICATION_REF.with(|slot| slot.borrow_mut().take());
    if let Some(hook) = hook { hook(); }
}

#[cfg(any(test, feature = "test-support"))]
fn before_checkout_install() {
    let hook = BEFORE_CHECKOUT_INSTALL.with(|slot| slot.borrow_mut().take());
    if let Some(hook) = hook { hook(); }
}

#[cfg(any(test, feature = "test-support"))]
pub fn set_test_after_shared_tree(hook: Box<dyn FnOnce()>) {
    AFTER_SHARED_TREE.with(|slot| *slot.borrow_mut() = Some(hook));
}

#[cfg(any(test, feature = "test-support"))]
pub fn set_test_before_shared_ref(hook: Box<dyn FnOnce()>) {
    BEFORE_SHARED_REF.with(|slot| *slot.borrow_mut() = Some(hook));
}

#[cfg(any(test, feature = "test-support"))]
fn after_shared_tree() {
    let hook = AFTER_SHARED_TREE.with(|slot| slot.borrow_mut().take());
    if let Some(hook) = hook { hook(); }
}

#[cfg(any(test, feature = "test-support"))]
fn before_shared_ref() {
    let hook = BEFORE_SHARED_REF.with(|slot| slot.borrow_mut().take());
    if let Some(hook) = hook { hook(); }
}

#[cfg(any(test, feature = "test-support"))]
fn before_shared_commit() {
    let hook = BEFORE_SHARED_COMMIT.with(|slot| slot.borrow_mut().take());
    if let Some(hook) = hook {
        hook();
    }
}

#[cfg(feature = "test-support")]
thread_local! {
    static TEST_FAIL_PUBLICATION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(feature = "test-support")]
pub fn set_test_publication_failure(fail: bool) {
    TEST_FAIL_PUBLICATION.with(|value| value.set(fail));
}

#[cfg(feature = "test-support")]
thread_local! {
    static TEST_FAIL_REPLACE: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

#[cfg(feature = "test-support")]
pub fn set_test_replace_failure(index: usize) {
    TEST_FAIL_REPLACE.set(Some(index));
}

/// Stage every file, then replace them all. Any failure removes the staged and backup names and
/// puts every earlier file back, so a multi-file archive never leaves a half-written set.
fn write_restored_files(git: &Git, plans: &[(String, Vec<u8>)]) -> Result<(), ActionError> {
    let mut staged = Vec::new();
    let nonce = format::new_id();
    for (index, (path, bytes)) in plans.iter().enumerate() {
        let destination = git.toplevel().join(path);
        if crate::path::relative_within(&destination, git.toplevel()).is_none() {
            cleanup_staged(&staged);
            return Err(ActionError::UnsafeFile(format!("`{path}` is outside the project work tree")));
        }
        let parent = destination.parent().ok_or_else(|| ActionError::Path(path.clone()))?;
        let name = destination.file_name().ok_or_else(|| ActionError::Path(path.clone()))?;
        let temp = parent.join(format!(".{}.restore-{nonce}-{index}.tmp", name.to_string_lossy()));
        if solidcraft_io::safe_write::write_atomic_no_follow(&temp, bytes).is_err() {
            cleanup_staged(&staged);
            return Err(ActionError::Io(format!("could not stage `{path}`")));
        }
        staged.push((destination, temp, None::<PathBuf>));
    }
    #[cfg(feature = "test-support")]
    let fail_replace = TEST_FAIL_REPLACE.take();
    for index in 0..staged.len() {
        // Concurrent same-user processes are out of scope by this module's threat model; the
        // writer lock protects this application's own writers, not hostile peers.
        #[cfg(feature = "test-support")]
        if fail_replace == Some(index) {
            cleanup_staged(&staged);
            return Err(ActionError::Io(format!("injected replacement failure at {index}")));
        }
        let destination = staged[index].0.clone();
        let temp = staged[index].1.clone();
        if std::fs::symlink_metadata(&destination).is_ok() {
            let parent = destination.parent().ok_or_else(|| ActionError::Path(destination.display().to_string()))?;
            let name = destination.file_name().ok_or_else(|| ActionError::Path(destination.display().to_string()))?;
            let backup = parent.join(format!(".{}.restore-backup-{nonce}-{index}.tmp", name.to_string_lossy()));
            if std::fs::rename(&destination, &backup).is_err() {
                cleanup_staged(&staged);
                return Err(ActionError::Io(format!("could not back up `{}`", destination.display())));
            }
            staged[index].2 = Some(backup);
        }
        if std::fs::rename(&temp, &destination).is_err() {
            cleanup_staged(&staged);
            return Err(ActionError::Io(format!("could not replace `{}`", destination.display())));
        }
    }
    for (_, _, backup) in staged {
        if let Some(backup) = backup {
            let _ = std::fs::remove_file(backup);
        }
    }
    Ok(())
}

fn cleanup_staged(staged: &[(PathBuf, PathBuf, Option<PathBuf>)]) {
    for (destination, temp, backup) in staged {
        let _ = std::fs::remove_file(temp);
        if let Some(backup) = backup {
            if destination.exists() {
                let _ = std::fs::remove_file(destination);
            }
            let _ = std::fs::rename(backup, destination);
        }
    }
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn load_recovery_archive(git: &Git, action: &str) -> Result<(PathBuf, ArchiveManifest), ActionError> {
    let (directory, manifest) = load_archive_manifest(git, action)?;
    if !matches!(manifest.journal.kind, JournalKind::Adoption) {
        return Err(ActionError::Verification(format!("`{action}` is not an adoption recovery archive")));
    }
    Ok((directory, manifest))
}

fn load_archive_manifest(git: &Git, action: &str) -> Result<(PathBuf, ArchiveManifest), ActionError> {
    let directory = git.private(&format!("recovery/{action}"))?;
    let path = directory.join("action.json");
    let bytes = read_private_regular(git, &path, Some(solidcraft_io::limits::Kind::Design.limit()))?;
    let manifest = serde_json::from_slice::<ArchiveManifest>(&bytes)
        .map_err(|error| ActionError::Verification(format!("could not parse recovery archive `{action}`: {error}")))?;
    if manifest.action != action {
        return Err(ActionError::Verification(format!("`{action}` is not a recovery archive")));
    }
    Ok((directory, manifest))
}

fn resolve_recovery_archive(git: &Git, action: &str) -> Result<(), ActionError> {
    let directory = git.private(&format!("recovery/{action}"))?;
    let resolved = git.private("recovery/resolved")?;
    let target = resolved.join(action);
    if target.exists() {
        return Err(ActionError::Io(format!("the recovery archive `{action}` is already resolved")));
    }
    std::fs::rename(&directory, &target)
        .map_err(|error| ActionError::Io(format!("could not resolve recovery archive `{action}`: {error}")))
}

/// Finish or roll back a checked-out publication whose ref is still at the old tip and whose
/// index/work tree already hold the new payload. The guard list is rechecked before finishing;
/// a moved source/candidate restores the old set instead. Only an externally edited or otherwise
/// ambiguous checkout falls through to `Manual`.
/// Rewrite the journal's paths to the exact blob bytes when the work tree holds only Git's
/// filtered (for example CRLF) form of the new version. Returns `false`, without touching a file,
/// when any path holds anything else. This is the upgrade path for a delivery interrupted by the
/// old host line-ending configuration.
fn normalize_new_checkout(git: &Git, journal: &Journal, commit: &str) -> Result<bool, ActionError> {
    let mut plans = Vec::new();
    for entry in &journal.paths {
        safe_path(&entry.path)?;
        if entry.new_symlink {
            continue;
        }
        let current = read_recovery_file(git, &entry.path)?;
        let expected = (!entry.new_sha256.is_empty()).then_some(entry.new_sha256.as_str());
        match (expected, current) {
            (None, None) => {}
            (Some(expected), Some(bytes)) if sha256(&bytes) == expected => {}
            (Some(_), Some(bytes)) => {
                let blob = git.blob(commit, &entry.path)?.ok_or_else(|| {
                    ActionError::Verification(format!("the candidate commit has no bytes for `{}`", entry.path))
                })?;
                if line_endings_equal(&bytes, &blob) {
                    plans.push((entry.path.clone(), blob));
                    continue;
                }
                let filtered = git.output(&["cat-file", "--filters", &format!("{commit}:{}", entry.path)])?;
                if !filtered.status.success() || filtered.stdout != bytes {
                    return Ok(false);
                }
                plans.push((entry.path.clone(), blob));
            }
            _ => return Ok(false),
        }
    }
    if plans.is_empty() {
        return Ok(true);
    }
    write_restored_files(git, &plans)?;
    let mut refresh: Vec<String> = vec!["update-index".into(), "--refresh".into(), "--".into()];
    refresh.extend(plans.iter().map(|(path, _)| path.clone()));
    git.text_without_hooks(&refresh)?;
    for (path, bytes) in plans {
        if read_recovery_file(git, &path)?.as_deref() != Some(bytes.as_slice()) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether `read-tree` would write exactly the journal's blob bytes for the target version. A
/// repository attribute that converts them makes recovery manual instead of silently installing
/// bytes the journal does not name.
fn versions_are_checkoutable(git: &Git, journal: &Journal, commit: &str, new: bool) -> Result<bool, ActionError> {
    for entry in &journal.paths {
        if (new && entry.new_symlink) || (!new && entry.old_symlink) {
            continue;
        }
        let expected = if new {
            (!entry.new_sha256.is_empty()).then_some(entry.new_sha256.as_str())
        } else {
            entry.old_sha256.as_deref()
        };
        let Some(expected) = expected else { continue };
        let filtered = git.output(&["cat-file", "--filters", &format!("{commit}:{}", entry.path)])?;
        if !filtered.status.success() || sha256(&filtered.stdout) != expected {
            return Ok(false);
        }
    }
    Ok(true)
}

fn checkout_matches_old(git: &Git, journal: &Journal, commit: &str) -> Result<bool, ActionError> {
    for entry in &journal.paths {
        safe_path(&entry.path)?;
        let expected = entry.old_sha256.as_deref();
        let installed = match checkout_file_digest(git.root(), &entry.path, entry.old_symlink) {
            Ok(digest) => digest,
            Err(ActionError::Path(_)) => return Ok(false),
            Err(error) => return Err(error),
        };
        if git.blob(commit, &entry.path)?.as_deref().map(sha256).as_deref() != expected
            || installed.as_deref() != expected
            || entry.old_exists != expected.is_some()
        {
            return Ok(false);
        }
    }
    Ok(true)
}

fn recover_publication_checkout(
    git: &Git,
    journal: &Journal,
    guard: &PublicationGuard,
    journal_path: &Path,
    backups: &Path,
    staging: &Path,
) -> Result<Option<Recovery>, ActionError> {
    let Some(commit) = journal.commit.as_deref() else { return Ok(None) };
    let branch = format!("refs/heads/{}", journal.branch);
    if git.text(&["symbolic-ref", "--quiet", "HEAD"]).ok().as_deref() != Some(branch.as_str())
        || git.text_without_hooks(&["write-tree"]).ok().as_deref() != journal.tree.as_deref()
        || checkout_status_is_safe(git)?.is_some()
    {
        return Ok(None);
    }
    let head = git.resolve("HEAD").ok();
    let target = git.ref_target(&guard.reference)?;
    if target.as_deref() == Some(guard.new.as_str()) && head.as_deref() == Some(guard.new.as_str()) {
        if !normalize_new_checkout(git, journal, commit)?
            || git.text_without_hooks(&["write-tree"]).ok().as_deref() != journal.tree.as_deref()
        {
            return Ok(None);
        }
        if published_checkout_matches(git, journal)? {
            let paths = checkout_write_set(git, &guard.old, &guard.new)?;
            retire_published(git, journal, journal_path, backups, staging)?;
            return Ok(Some(Recovery::PublicationCompleted { action: journal.action.clone(), paths }));
        }
        return Ok(None);
    }
    // A target ref that still equals the journal's old is never advanced by recovery: roll the
    // checkout back so the person can review and deliver again.
    if target.as_deref() != Some(guard.old.as_str()) || head.as_deref() != Some(guard.old.as_str()) {
        return Ok(None);
    }
    if !normalize_new_checkout(git, journal, commit)?
        || git.text_without_hooks(&["write-tree"]).ok().as_deref() != journal.tree.as_deref()
        || git.blocking_status_at(Some(&guard.old))?.iter()
            .any(|entry| entry.code.as_bytes().get(1) != Some(&b' '))
        || !checkout_matches_payload(git, journal, commit)?
        || !versions_are_checkoutable(git, journal, &guard.old, false)?
    {
        return Ok(None);
    }
    let paths = checkout_write_set(git, &guard.new, &guard.old)?;
    checkout_two_trees(git, &guard.new, &guard.old)?;
    if !checkout_matches_old(git, journal, &guard.old)? {
        return Ok(None);
    }
    let pending = git.private(&format!("pending/{}", journal.action))?;
    archive_action(git, journal, journal_path, backups, staging, &pending)?;
    Ok(Some(Recovery::PublicationRestored { action: journal.action.clone(), paths }))
}

fn recover_journals(git: &Git) -> Result<Vec<Recovery>, ActionError> {
    let journal_dir = git.private("journal")?;
    let mut outcomes = Vec::new();
    let entries = match std::fs::read_dir(&journal_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            recover_archived_publications(git, &mut outcomes)?;
            return Ok(outcomes);
        }
        Err(error) => return Err(ActionError::Io(error.to_string())),
    };
    for entry in entries {
        let entry = entry.map_err(|error| ActionError::Io(format!("could not list recovery journals: {error}")))?;
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
            continue;
        }
        let bytes = std::fs::read(&path)
            .map_err(|error| ActionError::Io(format!("could not read recovery journal `{}`: {error}", path.display())))?;
        let journal: Journal = serde_json::from_slice(&bytes)
            .map_err(|error| ActionError::Verification(format!("could not parse recovery journal `{}`: {error}", path.display())))?;
        format::safe_id(&journal.action)?;
        if journal.kind == JournalKind::Adoption {
            outcomes.push(recover_adoption(git, journal, &path)?);
            continue;
        }
        let exact = git.clone().exact_local_objects();
        let git = if journal.import_refs.is_some() { &exact } else { git };
        let backups = git.private(&format!("backups/{}", journal.action))?;
        let staging = git.private(&format!("staging/{}", journal.action))?;
        if published_checkout_matches(git, &journal)? {
            let paths = journal.publication.as_ref()
                .map(|guard| checkout_write_set(git, &guard.old, &guard.new))
                .transpose()?;
            retire_published(git, &journal, &path, &backups, &staging)?;
            outcomes.push(match paths {
                Some(paths) => Recovery::PublicationCompleted { action: journal.action, paths },
                None => Recovery::Cleaned(journal.action),
            });
            continue;
        }
        if let Some(guard) = &journal.publication
            && let Some(outcome) = recover_publication_checkout(
                git, &journal, guard, &path, &backups, &staging,
            )?
        {
            outcomes.push(outcome);
            continue;
        }
        if original_is_intact(git, &journal, &backups)?
            || rollback_unpublished_import(git, &journal, &backups)?
        {
            let pending = git.private(&format!("pending/{}", journal.action))?;
            archive_action(git, &journal, &path, &backups, &staging, &pending)?;
            outcomes.push(Recovery::OriginalIntact { action: journal.action, publication: journal.publication.is_some() });
            continue;
        }
        // Neither state can be proven. Preserve both for a person and never overwrite a file.
        let recovery = git.private(&format!("recovery/{}", journal.action))?;
        archive_action(git, &journal, &path, &backups, &staging, &recovery)?;
        outcomes.push(Recovery::Manual {
            action: journal.action,
            directory: recovery,
        });
    }
    recover_archived_publications(git, &mut outcomes)?;
    Ok(outcomes)
}

/// Retry every preserved publication archive with the same line-ending-aware checks as an active
/// journal. A target ref still at the journal's old is rolled back; a target at the new commit is
/// completed. Archives whose checkout cannot be proven are left for Discard.
fn recover_archived_publications(git: &Git, outcomes: &mut Vec<Recovery>) -> Result<(), ActionError> {
    let mut archives = unresolved_publication_archives(git)?;
    archives.sort_by(|left, right| left.journal.action.cmp(&right.journal.action));
    for manifest in archives {
        if let Some(outcome) = resolve_archived_publication(git, &manifest)? {
            outcomes.push(outcome);
        }
    }
    Ok(())
}

/// Formal delivery must not move a target while its earlier publication can still be discarded.
pub(super) fn require_no_publication_archive(git: &Git, target: &str) -> Result<(), ActionError> {
    if unresolved_publication_archives(git)?.iter().any(|manifest| {
        manifest.journal.publication.as_ref().is_some_and(|guard| guard.reference == target)
    }) {
        return Err(GitError::InterruptedAction("the delivery target has a publication archive awaiting recovery".into()).into());
    }
    Ok(())
}

fn unresolved_publication_archives(git: &Git) -> Result<Vec<ArchiveManifest>, ActionError> {
    let directory = git.private_read_path("recovery");
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(GitError::CheckoutRead(error.to_string()).into()),
    };
    let mut archives = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| ActionError::Io(error.to_string()))?;
        if entry.file_name() == "resolved" || !entry.file_type().map_err(|error| ActionError::Io(error.to_string()))?.is_dir() {
            continue;
        }
        let manifest_path = entry.path().join("action.json");
        let Ok(bytes) = read_private_regular(git, &manifest_path, Some(solidcraft_io::limits::Kind::Design.limit())) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_slice::<ArchiveManifest>(&bytes) else { continue };
        if !matches!(manifest.journal.kind, JournalKind::Install)
            || manifest.journal.publication.is_none()
        {
            continue;
        }
        format::safe_id(&manifest.journal.action)?;
        archives.push(manifest);
    }
    Ok(archives)
}

fn resolve_archived_publication(git: &Git, manifest: &ArchiveManifest) -> Result<Option<Recovery>, ActionError> {
    let journal = &manifest.journal;
    let Some(guard) = journal.publication.as_ref() else { return Ok(None) };
    let Some(commit) = journal.commit.as_deref() else { return Ok(None) };
    let branch = format!("refs/heads/{}", journal.branch);
    if git.text(&["symbolic-ref", "--quiet", "HEAD"]).ok().as_deref() != Some(branch.as_str())
        || git.text_without_hooks(&["write-tree"]).ok().as_deref() != journal.tree.as_deref()
        || checkout_status_is_safe(git)?.is_some()
    {
        return Ok(None);
    }
    let head = git.resolve("HEAD").ok();
    if git.ref_target(&guard.reference)?.as_deref() == Some(guard.new.as_str())
        && head.as_deref() == Some(guard.new.as_str())
    {
        if !normalize_new_checkout(git, journal, commit)?
            || git.text_without_hooks(&["write-tree"]).ok().as_deref() != journal.tree.as_deref()
            || !published_checkout_matches(git, journal)?
        {
            return Ok(None);
        }
        let paths = checkout_write_set(git, &guard.old, &guard.new)?;
        resolve_recovery_archive(git, &journal.action)?;
        return Ok(Some(Recovery::PublicationCompleted { action: journal.action.clone(), paths }));
    }
    if git.ref_target(&guard.reference)?.as_deref() != Some(guard.old.as_str())
        || head.as_deref() != Some(guard.old.as_str())
        || !normalize_new_checkout(git, journal, commit)?
        || git.text_without_hooks(&["write-tree"]).ok().as_deref() != journal.tree.as_deref()
        || !checkout_matches_payload(git, journal, commit)?
        || !versions_are_checkoutable(git, journal, &guard.old, false)?
    {
        return Ok(None);
    }
    let paths = checkout_write_set(git, &guard.new, &guard.old)?;
    checkout_two_trees(git, &guard.new, &guard.old)?;
    if git.text_without_hooks(&["write-tree"]).ok().as_deref()
            != Some(git.commit_tree(&guard.old)?.as_str())
        || !checkout_matches_old(git, journal, &guard.old)?
        || git.blocking_status_at(Some(&guard.old))?.iter()
            .any(|entry| entry.code.as_bytes().get(1) != Some(&b' '))
    {
        return Ok(None);
    }
    resolve_recovery_archive(git, &journal.action)?;
    Ok(Some(Recovery::PublicationRestored { action: journal.action.clone(), paths }))
}

fn rollback_unpublished_import(git: &Git, journal: &Journal, backups: &Path) -> Result<bool, ActionError> {
    let (Some(tasks), Some(commit)) = (&journal.import_refs, &journal.commit) else { return Ok(false) };
    let branch = format!("refs/heads/{}", journal.branch);
    if git.text(&["symbolic-ref", "--quiet", "HEAD"]).ok().as_deref() != Some(branch.as_str())
        || git.ref_target(&branch)?.as_ref() != Some(&journal.base)
        || checkout_operation_active(git)?
        || checkout_status_is_safe(git)?.is_some()
        || git.parents(commit)?.as_slice() != [journal.base.as_str()]
        || journal.tree.as_deref() != Some(git.commit_tree(commit)?.as_str())
        || git.text_without_hooks(&["write-tree"]).ok().as_deref() != journal.tree.as_deref()
        || git.blocking_status_at(Some(&journal.base))?.iter().any(|entry| entry.code.as_bytes().get(1) != Some(&b' '))
        || !checkout_matches_payload(git, journal, commit)?
        || !checkout_write_set(git, commit, &journal.base)?.iter().map(String::as_str)
            .eq(journal.paths.iter().map(|entry| entry.path.as_str()))
    {
        return Ok(false);
    }
    for (name, _) in tasks {
        if git.ref_target(name)?.is_some() {
            return Ok(false);
        }
    }
    // No forced reset: even a last-minute worktree edit must block the rollback.
    checkout_two_trees(git, commit, &journal.base)?;
    original_is_intact(git, journal, backups)
}

fn published_checkout_matches(git: &Git, journal: &Journal) -> Result<bool, ActionError> {
    let Some(commit) = &journal.commit else { return Ok(false) };
    let branch = format!("refs/heads/{}", journal.branch);
    if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|byte| byte.is_ascii_hexdigit())
        || git.text(&["symbolic-ref", "--quiet", "HEAD"]).ok().as_deref() != Some(branch.as_str())
        || git.ref_target(&branch)?.as_ref() != Some(commit)
        || git.object_kind(commit)?.as_deref() != Some("commit")
        || git.parents(commit)?.first() != Some(&journal.base)
    {
        return Ok(false);
    }
    let tree = git.commit_tree(commit)?;
    if journal.tree.as_deref() != Some(tree.as_str())
        || checkout_status_is_safe(git)?.is_some()
        || git.text_without_hooks(&["write-tree"]).ok().as_deref() != Some(tree.as_str())
        || !git.blocking_status_at(Some(&journal.base))?.is_empty()
    {
        return Ok(false);
    }
    if let Some(tasks) = &journal.import_refs {
        for (name, tip) in tasks {
            if git.ref_target(name)?.as_ref() != Some(tip) {
                return Ok(false);
            }
        }
    }
    checkout_matches_payload(git, journal, commit)
}

fn checkout_matches_payload(git: &Git, journal: &Journal, commit: &str) -> Result<bool, ActionError> {
    let paths = journal.paths.iter().map(|entry| entry.path.clone()).collect::<Vec<_>>();
    for path in &paths {
        safe_path(path)?;
    }
    let bytes = checkout_blobs(git, commit, &paths)?;
    for (entry, bytes) in journal.paths.iter().zip(bytes) {
        let expected = (!entry.new_sha256.is_empty()).then_some(entry.new_sha256.as_str());
        let installed = match checkout_file_digest(git.root(), &entry.path, entry.new_symlink) {
            Ok(digest) => digest,
            Err(ActionError::Path(_)) => return Ok(false),
            Err(error) => return Err(error),
        };
        if bytes.as_deref().map(sha256).as_deref() != expected
            || installed.as_deref() != expected
        {
            return Ok(false);
        }
    }
    Ok(true)
}

fn retire_published(git: &Git, _journal: &Journal, path: &Path, backups: &Path, staging: &Path) -> Result<(), ActionError> {
    #[cfg(unix)]
    {
        std::fs::remove_file(path).map_err(|error| ActionError::Io(error.to_string()))?;
        sync_archive_parents(path, git.git_dir())?;
        let _ = std::fs::remove_dir_all(backups);
        let _ = std::fs::remove_dir_all(staging);
    }
    #[cfg(not(unix))]
    {
        let archive = git.private(&format!("published/{}", _journal.action))?;
        archive_action(git, _journal, path, backups, staging, &archive)?;
    }
    Ok(())
}

/// Why the checkout may not be inspected or written safely, or `None` when it is safe.
///
/// Only filters and monitors configured in the repository's own scopes are refused. A trusted
/// `core.fsmonitor` belongs to the person running Git; the central Git constructor passes
/// `-c core.fsmonitor=false` to every app command, so it never runs inside the window's Git.
fn checkout_status_is_safe(git: &Git) -> Result<Option<String>, ActionError> {
    const UNSAFE: &str =
        "the checkout cannot be inspected safely with its current Git configuration or index flags";
    match git.untrusted_configuration(UNSAFE_CHECKOUT_CONFIG) {
        Ok(entries) => {
            if let Some(entry) = entries.first() {
                return Ok(Some(entry.refusal()));
            }
        }
        Err(_) => return Ok(Some(UNSAFE.into())),
    }
    let files = git.output(&["ls-files", "-v", "--stage", "-z"])?;
    if !files.status.success() {
        return Ok(Some(UNSAFE.into()));
    }
    for entry in files.stdout.split(|&byte| byte == 0) {
        if entry.first().is_some_and(|&tag| tag == b'S' || tag.is_ascii_lowercase())
            || entry.get(2..).is_some_and(|metadata| metadata.starts_with(b"160000 "))
        {
            return Ok(Some(UNSAFE.into()));
        }
    }
    Ok(None)
}

fn original_is_intact(git: &Git, journal: &Journal, backups: &Path) -> Result<bool, ActionError> {
    let branch = format!("refs/heads/{}", journal.branch);
    if git.text(&["symbolic-ref", "--quiet", "HEAD"]).ok().as_deref() != Some(branch.as_str())
        || git.resolve("HEAD").ok().as_deref() != Some(journal.base.as_str())
        || git.text_without_hooks(&["write-tree"]).ok().as_deref() != Some(git.commit_tree(&journal.base)?.as_str())
    {
        return Ok(false);
    }
    for entry in &journal.paths {
        safe_path(&entry.path)?;
        let old = entry.old_sha256.as_deref();
        let current = match checkout_file_digest(git.root(), &entry.path, entry.old_symlink) {
            Ok(digest) => digest,
            Err(ActionError::Path(_)) => return Ok(false),
            Err(error) => return Err(error),
        };
        // Matching the intended bytes does not prove this writer installed them.
        // Without installation evidence, only an already intact original is automatic.
        if current.as_deref() != old
            || entry.old_exists != old.is_some()
            || regular_file_digest(backups, &entry.path)?.as_deref() != old
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Read only a regular file inside the recovery scope; never follow a replaced link.
fn regular_file_digest(root: &Path, path: &str) -> Result<Option<String>, ActionError> {
    checkout_file_digest(root, path, false)
}

fn checkout_file_digest(root: &Path, path: &str, symlink: bool) -> Result<Option<String>, ActionError> {
    let mut at = root.to_path_buf();
    let mut components = Path::new(path).components().peekable();
    while let Some(component) = components.next() {
        let std::path::Component::Normal(name) = component else {
            return Err(ActionError::Path(path.into()));
        };
        at.push(name);
        match std::fs::symlink_metadata(&at) {
            Ok(meta) if components.peek().is_some() && meta.is_dir() => {}
            Ok(meta) if components.peek().is_none() && meta.is_file() && !symlink => {
                return std::fs::read(&at).map(|bytes| Some(sha256(&bytes)))
                    .map_err(|error| ActionError::Io(error.to_string()));
            }
            #[cfg(unix)]
            Ok(meta) if components.peek().is_none() && meta.is_symlink() && symlink => {
                use std::os::unix::ffi::OsStrExt;
                return std::fs::read_link(&at).map(|target| Some(sha256(target.as_os_str().as_bytes())))
                    .map_err(|error| ActionError::Io(error.to_string()));
            }
            Ok(_) => return Err(ActionError::Path(path.into())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(ActionError::Io(error.to_string())),
        }
    }
    Err(ActionError::Path(path.into()))
}

fn archive_action(
    git: &Git,
    journal: &Journal,
    journal_path: &Path,
    backups: &Path,
    staging: &Path,
    archive: &Path,
) -> Result<(), ActionError> {
    let limit = solidcraft_io::limits::Kind::Design.limit();
    let mut files = Vec::new();
    for entry in &journal.paths {
        safe_path(&entry.path)?;
        for (source, label, expected) in [
            (backups, "old", entry.old_sha256.as_deref()),
            (staging, "new", (!entry.new_sha256.is_empty()).then_some(entry.new_sha256.as_str())),
        ] {
            if regular_file_digest(source, &entry.path)?.as_deref() != expected {
                return Err(ActionError::Verification(format!(
                    "the {label} recovery bytes for `{}` do not match the journal",
                    entry.path
                )));
            }
            if let Some(expected) = expected {
                let bytes = read_private_regular(git, &source.join(&entry.path), Some(limit))?;
                if sha256(&bytes) != expected {
                    return Err(ActionError::Verification(format!(
                        "the {label} recovery bytes for `{}` changed while reading",
                        entry.path
                    )));
                }
                write_or_verify_archive_file(
                    git,
                    archive,
                    &format!("{label}/{expected}"),
                    &bytes,
                )?;
                files.push(ArchiveFile {
                    path: entry.path.clone(),
                    sha256: expected.to_string(),
                    mode: entry.old_mode.clone().unwrap_or_else(|| "100644".into()),
                    kind: "install".into(),
                    label: label.into(),
                });
            }
        }
    }
    let manifest = ArchiveManifest {
        action: journal.action.clone(),
        files,
        journal: journal.clone(),
    };
    let bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|error| ActionError::Io(error.to_string()))?;
    write_or_verify_archive_json(git, archive, "action.json", &bytes)?;
    // Without a directory sync, retain the archived payload and manifest in the staging area
    // too, using the same contained writer rather than a path-following write.
    #[cfg(not(unix))]
    {
        write_or_verify_archive_json(git, staging, "action.json", &bytes)?;
    }
    std::fs::remove_file(journal_path).map_err(|error| ActionError::Io(error.to_string()))?;
    #[cfg(unix)]
    {
        sync_archive_parents(journal_path, git.git_dir())?;
        let _ = std::fs::remove_dir_all(backups);
        let _ = std::fs::remove_dir_all(staging);
    }
    Ok(())
}

#[cfg(windows)]
fn reparse_attributes(attributes: u32) -> bool {
    attributes & 0x0000_0400 != 0
}

#[cfg(windows)]
fn metadata_is_reparse(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    reparse_attributes(metadata.file_attributes())
}

#[cfg(not(windows))]
fn metadata_is_reparse(_metadata: &std::fs::Metadata) -> bool {
    false
}

/// Write one file below an archive root without following links and without overwriting.
/// Every intermediate component is checked with `symlink_metadata` (a Windows reparse point is
/// refused too); the final file is opened with `create_new` and, on Unix, `O_NOFOLLOW`. Nested
/// directories are fsynced as they are made.
fn archive_destination(git: &Git, root: &Path, relative: &str) -> Result<PathBuf, ActionError> {
    safe_path(relative)?;
    let components: Vec<&str> = relative.split('/').collect();
    let mut directory = root.to_path_buf();
    for (index, component) in components.iter().enumerate() {
        let path = directory.join(component);
        if index + 1 == components.len() {
            return Ok(path);
        }
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_symlink() || metadata_is_reparse(&metadata) => {
                return Err(ActionError::Verification(format!(
                    "the recovery archive path `{}` is a symlink or reparse point; refusing to write through it",
                    path.display()
                )));
            }
            Ok(metadata) if !metadata.is_dir() => {
                return Err(ActionError::Verification(format!(
                    "the recovery archive path `{}` is not a directory",
                    path.display()
                )));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir(&path).map_err(|error| {
                    ActionError::Io(format!(
                        "could not create the recovery archive `{}`: {error}",
                        path.display()
                    ))
                })?;
                sync_archive_parents(&path, git.git_dir())?;
            }
            Err(error) => {
                return Err(ActionError::Io(format!(
                    "could not inspect the recovery archive `{}`: {error}",
                    path.display()
                )));
            }
        }
        directory = path;
    }
    Err(ActionError::Io("the recovery archive path is empty".into()))
}

/// Read a private archive/staging file through a no-follow handle and prove it is still under
/// `.git/intcad-work-items`. Used for source payloads and for verifying existing digest files.
fn read_private_regular(git: &Git, path: &Path, max: Option<u64>) -> Result<Vec<u8>, ActionError> {
    let private = git.git_dir().join("intcad-work-items");
    let canonical = std::fs::canonicalize(path).map_err(|error| {
        ActionError::Io(format!("could not resolve `{}`: {error}", path.display()))
    })?;
    let canonical = crate::path::plain_path(&canonical)
        .map_err(|error| ActionError::Path(error.to_string()))?;
    if !canonical.starts_with(&private) {
        return Err(ActionError::UnsafeFile(format!(
            "`{}` is outside the Work Items private directory",
            path.display()
        )));
    }
    let file = open_regular_no_follow(path, max).map_err(|error| {
        if error.kind() == std::io::ErrorKind::InvalidInput {
            ActionError::UnsafeFile(format!(
                "`{}` is not a regular private file ({error})",
                path.display()
            ))
        } else {
            ActionError::Io(format!("could not open `{}`: {error}", path.display()))
        }
    })?;
    let name = path.to_string_lossy();
    read_opened(file, &name, max)
}

/// An interrupted archive may leave a saved digest file behind. Accept it only when its bytes
/// still hash to the digest its name claims; a different file at that name is never overwritten.
fn write_or_verify_archive_file(
    git: &Git,
    root: &Path,
    relative: &str,
    bytes: &[u8],
) -> Result<PathBuf, ActionError> {
    let path = archive_destination(git, root, relative)?;
    match std::fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() || metadata_is_reparse(&metadata) => {
            return Err(ActionError::Verification(format!(
                "the recovery archive file `{}` is a symlink or reparse point; refusing to write through it",
                path.display()
            )));
        }
        Ok(metadata) if !metadata.is_file() => {
            return Err(ActionError::Verification(format!(
                "the recovery archive file `{}` is not a regular file",
                path.display()
            )));
        }
        Ok(_) => {
            let limit = solidcraft_io::limits::Kind::Design.limit();
            let existing = read_private_regular(git, &path, Some(limit))?;
            if existing != bytes || sha256(&existing) != sha256(bytes) {
                return Err(ActionError::Verification(format!(
                    "the recovery archive file `{}` holds different bytes; it is never overwritten",
                    path.display()
                )));
            }
            // An interrupted archive may have left the right bytes with wider permissions. The
            // file is accepted, but it is private state and keeps the private mode.
            restrict_private_permissions(&path)?;
            return Ok(path);
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(ActionError::Io(format!(
                "could not inspect the recovery archive file `{}`: {error}",
                path.display()
            )));
        }
    }
    write_new_synced(&path, bytes)?;
    restrict_private_permissions(&path)?;
    sync_archive_parents(&path, git.git_dir())?;
    Ok(path)
}

/// Write the manifest through a same-directory temp file and rename. An identical manifest
/// left by an interrupted archive is accepted; a different one is refused.
fn write_or_verify_archive_json(
    git: &Git,
    root: &Path,
    relative: &str,
    bytes: &[u8],
) -> Result<PathBuf, ActionError> {
    let path = archive_destination(git, root, relative)?;
    match std::fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() || metadata_is_reparse(&metadata) => {
            return Err(ActionError::Verification(format!(
                "the recovery archive manifest `{}` is a symlink or reparse point; refusing to write through it",
                path.display()
            )));
        }
        Ok(metadata) if !metadata.is_file() => {
            return Err(ActionError::Verification(format!(
                "the recovery archive manifest `{}` is not a regular file",
                path.display()
            )));
        }
        Ok(_) => {
            let existing = read_private_regular(git, &path, Some(8 * 1024 * 1024))?;
            if existing != bytes {
                return Err(ActionError::Verification(format!(
                    "the recovery archive manifest `{}` already differs; it is never overwritten",
                    path.display()
                )));
            }
            return Ok(path);
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(ActionError::Io(format!(
                "could not inspect the recovery archive manifest `{}`: {error}",
                path.display()
            )));
        }
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("action.json");
    let temporary = path.with_file_name(format!("{name}.tmp-{}", format::new_id()));
    write_new_synced(&temporary, bytes)?;
    if let Err(error) = restrict_private_permissions(&temporary) {
        remove_temporary(&temporary);
        return Err(error);
    }
    if let Err(error) = std::fs::rename(&temporary, &path) {
        remove_temporary(&temporary);
        return Err(ActionError::Io(format!(
            "could not activate the recovery archive manifest `{}`: {error}",
            path.display()
        )));
    }
    sync_archive_parents(&path, git.git_dir())?;
    Ok(path)
}

fn write_new_synced(path: &Path, bytes: &[u8]) -> Result<(), ActionError> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let mut file = options.open(path).map_err(|error| {
        ActionError::Io(format!("could not create `{}`: {error}", path.display()))
    })?;
    let result = (|| -> Result<(), ActionError> {
        if metadata_is_reparse(&file.metadata().map_err(|error| {
            ActionError::Io(format!("could not inspect `{}`: {error}", path.display()))
        })?) {
            return Err(ActionError::Verification(format!(
                "`{}` is a reparse point; refusing to write through it",
                path.display()
            )));
        }
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(|error| {
                ActionError::Io(format!("could not flush `{}`: {error}", path.display()))
            })?;
        Ok(())
    })();
    // Windows cannot delete a file that still has an open handle; release it before the cleanup.
    drop(file);
    if result.is_err() {
        remove_temporary(path);
    }
    result
}

/// Remove a temp file this writer made, even on Windows where a read-only attribute blocks it.
fn remove_temporary(path: &Path) {
    #[cfg(windows)]
    if let Ok(metadata) = std::fs::metadata(path) {
        if metadata.permissions().readonly() {
            let mut permissions = metadata.permissions();
            permissions.set_readonly(false);
            let _ = std::fs::set_permissions(path, permissions);
        }
    }
    let _ = std::fs::remove_file(path);
}

fn sync_archive_parents(_path: &Path, _root: &Path) -> Result<(), ActionError> {
    #[cfg(unix)]
    for directory in _path.ancestors().skip(1) {
        std::fs::File::open(directory)
            .and_then(|file| file.sync_all())
            .map_err(|error| ActionError::Io(format!("could not sync `{}`: {error}", directory.display())))?;
        if directory == _root {
            break;
        }
    }
    Ok(())
}

/// Write one selected work-tree file through the contained path/write checks. Used by the
/// integration's third-result choice; the caller has already resolved the path from a conflict.
pub(super) fn write_worktree_file(
    root: &Path, path: &str, bytes: &[u8], mode: Option<&str>,
) -> Result<(), ActionError> {
    write_worktree_file_with_limit(root, path, bytes, mode, solidcraft_io::limits::Kind::Design.limit())
}

/// The same write with an explicit size cap, so the design-limit refusal is testable without a
/// 256 MiB fixture.
fn write_worktree_file_with_limit(
    root: &Path, path: &str, bytes: &[u8], mode: Option<&str>, limit: u64,
) -> Result<(), ActionError> {
    safe_path(path)?;
    if bytes.len() as u64 > limit {
        return Err(ActionError::Verification(format!(
            "`{path}` is larger than the configured design limit"
        )));
    }
    write_synced_mode(&root.join(path), bytes, mode, false)
}

fn write_synced(path: &Path, bytes: &[u8]) -> Result<(), ActionError> {
    write_synced_mode(path, bytes, None, true)
}

fn write_synced_mode(
    path: &Path, bytes: &[u8], new_mode: Option<&str>, private: bool,
) -> Result<(), ActionError> {
    // Every parent component is created or verified without following a link/reparse point.
    let mut current = PathBuf::new();
    for component in path.components() {
        current.push(component);
        if current == path {
            break;
        }
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() || metadata_is_reparse(&metadata) => {
                return Err(ActionError::UnsafeFile(format!(
                    "`{}` is a symlink or reparse point; refusing to write through it",
                    current.display()
                )));
            }
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => {
                return Err(ActionError::Io(format!(
                    "`{}` is not a directory",
                    current.display()
                )));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir(&current).map_err(|error| {
                    ActionError::Io(format!("could not create `{}`: {error}", current.display()))
                })?;
            }
            Err(error) => {
                return Err(ActionError::Io(format!(
                    "could not inspect `{}`: {error}",
                    current.display()
                )));
            }
        }
    }
    // Refuse a destination that is not a regular file before creating anything. A hard-linked
    // regular file is allowed: the temp+rename below replaces its directory entry without
    // touching the other inode.
    let existing = match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || metadata_is_reparse(&metadata) => {
            return Err(ActionError::UnsafeFile(format!(
                "`{}` is a symlink or reparse point; refusing to replace it",
                path.display()
            )));
        }
        Ok(metadata) if !metadata.is_file() => {
            return Err(ActionError::UnsafeFile(format!(
                "`{}` is not a regular file; refusing to replace it",
                path.display()
            )));
        }
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(ActionError::Io(format!(
                "could not inspect `{}`: {error}",
                path.display()
            )));
        }
    };
    let name = path.file_name().unwrap_or_else(|| std::ffi::OsStr::new("write"));
    let mut temporary_name = std::ffi::OsString::from(".");
    temporary_name.push(name);
    temporary_name.push(format!(".tmp-{}", format::new_id()));
    let temporary = path.with_file_name(temporary_name);
    // Windows cannot rename over a read-only destination. Refuse with a clear reason before
    // writing anything (and before a temp file could become hard to delete).
    #[cfg(windows)]
    if existing.as_ref().is_some_and(|metadata| metadata.permissions().readonly()) {
        return Err(ActionError::Io(format!(
            "`{}` is read-only; clear the file's read-only attribute before saving",
            path.display()
        )));
    }
    write_new_synced(&temporary, bytes)?;
    if private
        && let Err(error) = restrict_private_permissions(&temporary)
    {
        remove_temporary(&temporary);
        return Err(error);
    }
    let mode_result = match &existing {
        Some(metadata) => apply_existing_permissions(&temporary, metadata, private),
        None => match new_mode {
            Some(mode) => apply_git_mode(&temporary, mode),
            None => Ok(()),
        },
    };
    if let Err(error) = mode_result {
        remove_temporary(&temporary);
        return Err(error);
    }
    if let Err(error) = std::fs::rename(&temporary, path) {
        remove_temporary(&temporary);
        return Err(ActionError::Io(format!(
            "could not replace `{}` atomically: {error}",
            path.display()
        )));
    }
    sync_archive_parents(path, path.parent().unwrap_or(path))?;
    Ok(())
}

/// Carry an existing file's mode onto the replacement. Private Work Items state (under
/// `.git/intcad-work-items`) never inherits group/world write or setuid/setgid/sticky bits, so a
/// hostile existing file cannot widen who may edit journals, archives or reviews.
fn apply_existing_permissions(
    path: &Path, metadata: &std::fs::Metadata, private: bool,
) -> Result<(), ActionError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut mode = metadata.permissions().mode();
        if private {
            mode = private_mode(mode);
        }
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
            .map_err(|error| ActionError::Io(format!("could not preserve the mode of `{}`: {error}", path.display())))?;
    }
    #[cfg(windows)]
    {
        // Windows has no Unix permission bits; private state is protected by its directory ACL.
        let _ = private;
        let mut permissions = std::fs::metadata(path)
            .map_err(|error| ActionError::Io(error.to_string()))?
            .permissions();
        permissions.set_readonly(metadata.permissions().readonly());
        std::fs::set_permissions(path, permissions)
            .map_err(|error| ActionError::Io(format!("could not preserve the mode of `{}`: {error}", path.display())))?;
    }
    #[cfg(not(any(unix, windows)))]
    let _ = (path, metadata, private);
    Ok(())
}

/// A private state file's mode: owner read/write, no group/world write, no special bits.
#[cfg(unix)]
fn private_mode(mode: u32) -> u32 {
    (mode & 0o755) | 0o600
}

fn restrict_private_permissions(path: &Path) -> Result<(), ActionError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = std::fs::metadata(path)
            .map_err(|error| ActionError::Io(error.to_string()))?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(private_mode(metadata.permissions().mode())))
            .map_err(|error| ActionError::Io(format!("could not restrict the mode of `{}`: {error}", path.display())))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// The mode a new 100755 worktree file gets from what the umask allowed: owner read+execute
/// always, and group/other execute only where that class can also read (never execute-only).
/// Unix only: Windows has no execute bits, and its only caller is the Unix branch below.
#[cfg(unix)]
fn executable_mode(mode: u32) -> u32 {
    let mut mode = (mode & 0o777) | 0o500;
    if mode & 0o040 != 0 {
        mode |= 0o010;
    }
    if mode & 0o004 != 0 {
        mode |= 0o001;
    }
    mode
}

fn apply_git_mode(path: &Path, mode: &str) -> Result<(), ActionError> {
    if mode != "100755" {
        return Ok(());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = std::fs::metadata(path)
            .map_err(|error| ActionError::Io(error.to_string()))?;
        let mode = executable_mode(metadata.permissions().mode());
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
            .map_err(|error| ActionError::Io(format!("could not make `{}` executable: {error}", path.display())))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<(), ActionError> {
    let bytes =
        serde_json::to_vec_pretty(value).map_err(|error| ActionError::Io(error.to_string()))?;
    write_synced(path, &bytes)?;
    // A journal is only useful after a crash if its directory entry is durable too; syncing the
    // file alone can leave a renamed or newly created journal unreadable after power loss.
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        std::fs::File::open(parent)
            .and_then(|directory| directory.sync_all())
            .map_err(|error| {
                ActionError::Io(format!(
                    "could not sync the journal directory `{}`: {error}",
                    parent.display()
                ))
            })?;
    }
    Ok(())
}

fn write_publication_journal(git: &Git, path: &Path, journal: &Journal) -> Result<(), ActionError> {
    let temporary = path.with_extension(format!("{}.preparing", format::new_id()));
    let bytes = serde_json::to_vec_pretty(journal).map_err(|error| ActionError::Io(error.to_string()))?;
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&temporary)
        .map_err(|error| ActionError::Io(format!("could not open a temporary publication journal: {error}")))?;
    let prepared = file.write_all(&bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = prepared.and_then(|()| {
        #[cfg(test)]
        tests::interrupt_at("publication-manifest-prepared");
        std::fs::rename(&temporary, path)
    });
    if let Err(error) = result {
        let _ = std::fs::remove_file(&temporary);
        return Err(ActionError::Io(format!("could not activate the publication journal: {error}")));
    }
    sync_archive_parents(path, git.git_dir())
}

#[cfg(any(test, feature = "test-support"))]
pub fn test_sha256(bytes: &[u8]) -> String {
    sha256(bytes)
}

fn sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The bytes a path holds today, for diagnostics.
pub fn current_bytes(git: &Git, path: &str) -> Option<Vec<u8>> {
    std::fs::read(git.root().join(path)).ok()
}

/// Every path currently recorded in the index, relative to the root.
pub fn indexed_paths(git: &Git) -> Result<BTreeMap<String, String>, ActionError> {
    let output = git.output(&["ls-files", "--stage", "-z"])?;
    if !output.status.success() {
        return Err(ActionError::Git(GitError::Repository(
            "`git ls-files` failed".into(),
        )));
    }
    let mut paths = BTreeMap::new();
    for field in output.stdout.split(|byte| *byte == 0) {
        if field.is_empty() {
            continue;
        }
        let text = String::from_utf8_lossy(field);
        let Some((meta, path)) = text.split_once('\t') else {
            continue;
        };
        let object = meta.split_whitespace().nth(1).unwrap_or("");
        paths.insert(path.to_string(), object.to_string());
    }
    Ok(paths)
}

#[cfg(any(test, feature = "test-support"))]
static TEST_FAIL_AFTER_REF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Host tests: make the next adoption fail after its ref advanced, before read-back.
#[cfg(any(test, feature = "test-support"))]
pub fn set_test_fail_after_ref(fail: bool) {
    TEST_FAIL_AFTER_REF.store(fail, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(any(test, feature = "test-support"))]
fn take_test_fail_after_ref() -> bool {
    TEST_FAIL_AFTER_REF.swap(false, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn test_actor() -> crate::work_items::Actor {
        crate::work_items::Actor::human("alice").unwrap()
    }

    #[test]
    fn a_window_write_scope_still_checks_after_a_thread_hop_and_fails_closed_after_it_ends() {
        let root = crate::work_items::test_support::scratch_repo();
        let admit: WriteAdmission = std::sync::Arc::new(|| true);
        with_write_admission(&admit, || {
            let live = Git::open(&root).unwrap();
            assert!(require_write_admission(&live).is_ok(), "a live scope checks its predicate");
        });
        let stale = with_write_admission(&admit, || Git::open(&root).unwrap());
        let hopped = with_write_admission(&admit, || {
            let git = Git::open(&root).unwrap();
            std::thread::scope(|scope| {
                scope.spawn(|| require_write_admission(&git)).join().unwrap()
            })
        });
        assert!(hopped.is_ok(), "the scope token travels with the handle to another thread");
        assert!(
            require_write_admission(&stale).is_err(),
            "a scope that ended must fail closed, not run unchecked"
        );
        let outside = Git::open(&root).unwrap();
        assert!(require_write_admission(&outside).is_ok(), "a non-window writer stays allowed");
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn replacement_failure_stays_on_the_arming_thread_and_is_consumed_once() {
        let first = crate::work_items::test_support::scratch_repo();
        let other = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&first).unwrap();
        let other_git = Git::open(&other).unwrap();
        let plans = [("Box.sc".into(), b"saved bytes".to_vec())];

        set_test_replace_failure(0);
        let unrelated = std::thread::scope(|scope| {
            scope.spawn(|| write_restored_files(&other_git, &plans)).join().unwrap()
        });
        let injected = write_restored_files(&git, &plans);
        let retried = write_restored_files(&git, &plans);
        unrelated.expect("a restore on another thread must not inherit the failure");
        assert!(injected.unwrap_err().to_string().contains("injected replacement failure at 0"));
        retried.expect("the replacement loop must consume the failure");
    }

    pub(crate) fn interrupt_at(point: &str) {
        if std::env::var("INTCAD_TEST_ACTION_STOP").as_deref() == Ok(point) {
            // Exit without unwinding the writer or unlinking its lock and journals.
            std::process::exit(77);
        }
    }

    /// Make the next adoption journal removal fail, to prove the caller hears about it.
    pub(super) fn fail_journal_removal() -> bool {
        std::env::var_os("INTCAD_TEST_FAIL_JOURNAL_REMOVE").is_some()
    }

    /// Move the checked-out branch after the adoption journal was written, to exercise the
    /// expected-old ref race and its clean-failure classification.
    pub(super) fn move_branch_after_journal(git: &Git) -> Result<(), ActionError> {
        if std::env::var_os("INTCAD_TEST_MOVE_BRANCH_AFTER_JOURNAL").is_none() {
            return Ok(());
        }
        let branch = git.branch()?;
        let ref_name = format!("refs/heads/{branch}");
        let base = git.resolve(&ref_name)?;
        let path = ".intcad/cache/branch-move";
        let tree = git.tree_from(Some(&base), &[(path.into(), Some(b"moved elsewhere\n".to_vec()))])?;
        let moved = git.commit_object(&tree, &[base.clone()], "external branch move\n")?;
        git.update_ref(&RefUpdate { name: ref_name, new: moved, old: base })?;
        // A real checkout would also move the index with the branch.
        git.text_without_hooks(&["read-tree", &tree])?;
        // Keep the work tree in step with the new tree (this path is outside the selected design).
        std::fs::create_dir_all(git.root().join(".intcad/cache"))
            .map_err(|error| ActionError::Io(error.to_string()))?;
        std::fs::write(git.root().join(path), b"moved elsewhere\n")
            .map_err(|error| ActionError::Io(error.to_string()))?;
        Ok(())
    }

    /// Stage an unrelated file after the journal was written, without moving the branch.
    pub(super) fn stage_unrelated_after_journal(git: &Git) -> Result<(), ActionError> {
        if std::env::var_os("INTCAD_TEST_STAGE_UNRELATED").is_none() {
            return Ok(());
        }
        let path = "unrelated-staged.txt";
        std::fs::write(git.root().join(path), b"staged by the test\n")
            .map_err(|error| ActionError::Io(error.to_string()))?;
        git.text_without_hooks(&["add", "--", path])?;
        Ok(())
    }

    /// Put a different staged entry at the selected path after the saved bytes were staged, to
    /// prove a concurrent index change is never overwritten by the failure handler.
    pub(super) fn concurrent_index_after_staging(git: &Git) -> Result<(), ActionError> {
        if std::env::var_os("INTCAD_TEST_CONCURRENT_INDEX").is_none() {
            return Ok(());
        }
        let blob = git.write_blob(b"concurrent index content\n")?;
        git.text_without_hooks(&[
            "update-index",
            "--add",
            "--cacheinfo",
            "100644",
            &blob,
            "Box.sc",
        ])?;
        Ok(())
    }

    /// Replace a just-checked regular file with a FIFO, to exercise the open-after-check race.
    pub(super) fn swap_to_fifo(path: &Path) {
        if std::env::var_os("INTCAD_TEST_SWAP_FIFO").is_none() {
            return;
        }
        let _ = std::fs::remove_file(path);
        let _ = std::process::Command::new("mkfifo").arg(path).status();
    }

    /// Install a `post-index-change` hook after the hook gate ran: the index writes themselves
    /// must not run hooks even when one appears between the gate and the write.
    pub(super) fn install_late_index_hook(git: &Git) {
        let Some(directory) = std::env::var_os("INTCAD_TEST_LATE_INDEX_HOOK") else { return };
        let directory = PathBuf::from(directory);
        let _ = std::fs::create_dir_all(&directory);
        let hook = directory.join("post-index-change");
        if std::fs::write(&hook, b"#!/bin/sh\nprintf ran > ran-late-post-index-change\n").is_ok() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755));
            }
            let directory = directory.to_string_lossy();
            let _ = git.text(&["config", "core.hooksPath", directory.as_ref()]);
        }
    }

    /// A project made by the real project layer, placed at the root of its own Git repository
    /// with one baseline commit. Returns the owning parent guard, the project root and the design.
    pub(in crate::work_items) fn scratch_project(label: &str) -> (crate::work_items::test_support::Temp, PathBuf, PathBuf) {
        let parent = crate::work_items::test_support::Temp::new(label);
        let created = crate::project::create(&parent, "project", "Box").expect("a project is made");
        let root = created.project.root().to_path_buf();
        let design = created.design;
        let run = |args: &[&str]| {
            let output = std::process::Command::new("git")
                .current_dir(&root)
                .args(args)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("HOME", &root)
                .env("LC_ALL", "C")
                .output()
                .expect("git runs");
            assert!(
                output.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        };
        run(&["init", "-q", "-b", "main", "."]);
        run(&["config", "user.name", "IntCAD Test"]);
        run(&["config", "user.email", "test@example.invalid"]);
        // A commit can start automatic gc or maintenance in a detached child that keeps writing
        // into `.git` while the test removes the scratch folder (`DirectoryNotEmpty`).
        run(&["config", "gc.auto", "0"]);
        run(&["config", "maintenance.auto", "false"]);
        run(&["add", "--all"]);
        run(&["commit", "-q", "-m", "baseline"]);
        (parent, root, design)
    }

    pub(in crate::work_items) fn without_checkout_writes(git: &Git, refuse: impl FnOnce()) {
        let snapshot = || {
            let names = git.text(&["ls-files", "-z"]).unwrap();
            let files = names.split_terminator('\0').map(|name| std::fs::read(git.root().join(name)).ok()).collect::<Vec<_>>();
            (
                git.text(&["show-ref"]).unwrap(),
                git.text(&["count-objects", "-v"]).unwrap(),
                std::fs::read(git.git_dir().join("index")).unwrap(),
                std::fs::read(git.git_dir().join("config")).unwrap(),
                files,
            )
        };
        let before = snapshot();
        refuse();
        assert_eq!(snapshot(), before);
    }

    #[test]
    fn checkout_admission_blocks_recovery_during_a_clean_merge() {
        let (_parent, root, design) = scratch_project("recover-clean-merge");
        let git = Git::open(&root).unwrap();
        std::fs::write(&design, b"saved before the interruption\n").unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::action::tests::adoption_interrupt_child"])
            .env("INTCAD_TEST_ADOPTION_ROOT", &root)
            .env("INTCAD_TEST_ADOPTION_DESIGN", &design)
            .env("INTCAD_TEST_ACTION_STOP", "adoption-ref")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(77));
        assert!(git.blocking_status().unwrap().is_empty());
        let (journal, _) = only_adoption_journal(&git);
        let original = std::fs::read(&journal).unwrap();
        let merge = git.git_dir().join("MERGE_HEAD");
        std::fs::write(&merge, format!("{}\n", git.resolve("HEAD").unwrap())).unwrap();
        without_checkout_writes(&git, || {
            assert!(matches!(recover(&git), Err(ActionError::Git(GitError::UnfinishedChanges(_)))));
        });
        assert_eq!(std::fs::read(&journal).unwrap(), original);
        std::fs::remove_file(merge).unwrap();
        assert!(matches!(recover(&git).unwrap().as_slice(), [Recovery::AdoptionRecorded { .. }]));
        assert!(!journal.exists());
    }

    #[test]
    fn checkout_admission_blocks_setup_identity_and_writer_during_a_clean_merge() {
        let (_parent, root, _) = scratch_project("setup-clean-merge");
        let git = Git::open(&root).unwrap();
        let plan = super::super::WorkItems::plan_init(&root).unwrap();
        let merge = git.git_dir().join("MERGE_HEAD");
        std::fs::write(&merge, format!("{}\n", git.resolve("HEAD").unwrap())).unwrap();
        assert!(git.blocking_status().unwrap().is_empty());
        without_checkout_writes(&git, || {
            assert!(matches!(
                super::super::WorkItems::apply_init_with_identity(&plan, Some(("New Author", "new@example.invalid"))),
                Err(super::super::StoreError::Action(ActionError::Git(GitError::UnfinishedChanges(_))))
            ));
            assert!(matches!(Writer::begin(&git), Err(ActionError::Git(GitError::UnfinishedChanges(_)))));
        });
        std::fs::remove_file(merge).unwrap();
        let journal = git.private("journal").unwrap().join("unfinished.json");
        std::fs::write(&journal, b"{}").unwrap();
        without_checkout_writes(&git, || {
            assert!(matches!(
                super::super::WorkItems::apply_init_with_identity(&plan, Some(("New Author", "new@example.invalid"))),
                Err(super::super::StoreError::Action(ActionError::Git(GitError::InterruptedAction(_))))
            ));
        });
        std::fs::remove_file(journal).unwrap();
        super::super::WorkItems::apply_init_with_identity(&plan, Some(("New Author", "new@example.invalid"))).unwrap();
        assert_eq!(git.text(&["config", "--local", "--get", "user.name"]).unwrap(), "New Author");
        assert!(Writer::begin(&git).is_ok());
    }

    fn setup_after_index_failure(first_baseline: bool) {
        use crate::work_items::WorkItems;
        let (_parent, root, design) = scratch_project("setup-index-failure");
        let git = Git::open(&root).unwrap();
        if first_baseline {
            git.text(&["update-ref", "-d", "refs/heads/main"]).unwrap();
            git.text_without_hooks(&["read-tree", "--empty"]).unwrap();
        } else {
            let path = root.join(".intcad/ci.toml");
            let mut bytes = std::fs::read(&path).unwrap();
            bytes.extend_from_slice(b"\n# include project files\n");
            std::fs::write(path, bytes).unwrap();
        }
        let head = git.ref_target("refs/heads/main").unwrap();
        let plan = WorkItems::plan_init(&root).unwrap();
        assert!(plan.create_baseline);
        // Existing history first reads the base into the temporary index. Fail the real
        // index install, not that temporary read.
        super::super::git::set_test_fail_command_after("read-tree", usize::from(!first_baseline));
        assert!(WorkItems::apply_init(&plan).is_err());
        let retry = WorkItems::plan_init(&root).unwrap();
        assert!(retry.create_baseline, "setup appeared ready after the index install failed");
        assert_eq!(git.ref_target("refs/heads/main").unwrap(), head);

        // The other interruption point is after the index is installed, before advancing HEAD.
        let index_before = git.text(&["ls-files", "--stage"]).unwrap();
        super::super::git::set_test_fail_command_after("update-ref", 0);
        assert!(WorkItems::apply_init(&retry).is_err());
        assert_eq!(git.ref_target("refs/heads/main").unwrap(), head);
        let index_after = git.text(&["ls-files", "--stage"]).unwrap();
        let newer = b"a newer save before retrying setup\n";
        std::fs::write(&design, newer).unwrap();
        let retry = WorkItems::plan_init(&root).unwrap();
        assert!(retry.create_baseline);
        WorkItems::apply_init(&retry).unwrap();
        assert_eq!(index_after, index_before, "setup left its own staged entries behind");

        let baseline = git.resolve("HEAD").unwrap();
        assert_eq!(git.blob(&baseline, "Box.sc").unwrap().unwrap(), newer);
        assert_eq!(git.parents(&baseline).unwrap(), head.into_iter().collect::<Vec<_>>());
        assert_eq!(git.text(&["write-tree"]).unwrap(), git.commit_tree(&baseline).unwrap());
        assert!(!WorkItems::plan_init(&root).unwrap().create_baseline);
        std::fs::write(&design, b"saved after completing setup\n").unwrap();
        let snapshot = snapshot_saved(&design).unwrap().unwrap();
        assert!(matches!(record_saved(&git, &snapshot, "Save"), RecordOutcome::Recorded { .. }));
    }

    #[test]
    fn setup_resumes_a_first_baseline_after_failed_index_installation() {
        setup_after_index_failure(true);
    }

    #[test]
    fn setup_resumes_project_files_on_existing_history_after_failed_index_installation() {
        setup_after_index_failure(false);
    }

    #[test]
    fn setup_does_not_report_ready_when_the_index_differs_from_history() {
        let (_parent, root, design) = scratch_project("setup-index-not-ready");
        let git = Git::open(&root).unwrap();
        let bytes = std::fs::read(&design).unwrap();
        std::fs::write(&design, b"an independently staged version").unwrap();
        git.text(&["add", "--", "Box.sc"]).unwrap();
        std::fs::write(design, bytes).unwrap();
        assert!(crate::work_items::WorkItems::plan_init(&root).is_err());
    }

    fn commit_project_file(git: &Git, root: &Path, path: &str, bytes: &[u8], message: &str) -> String {
        std::fs::write(root.join(path), bytes).unwrap();
        git.text(&["add", "--", path]).unwrap();
        git.text(&["commit", "-qm", message]).unwrap();
        git.resolve("HEAD").unwrap()
    }

    fn archived_label(directory: &Path, label: &str, bytes: &[u8]) -> PathBuf {
        directory.join(label).join(sha256(bytes))
    }

    fn archived_saved(directory: &Path, bytes: &[u8]) -> PathBuf {
        archived_label(directory, "saved", bytes)
    }

    fn archive_manifest(directory: &Path) -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(directory.join("action.json")).unwrap()).unwrap()
    }

    fn only_adoption_journal(git: &Git) -> (PathBuf, Journal) {
        let directory = git.private("journal").unwrap();
        let entries: Vec<PathBuf> = std::fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "json"))
            .collect();
        assert_eq!(entries.len(), 1, "{entries:?}");
        let journal: Journal = serde_json::from_slice(&std::fs::read(&entries[0]).unwrap()).unwrap();
        (entries[0].clone(), journal)
    }

    #[test]
    fn adoption_records_an_external_save_and_ignores_editor_artifacts() {
        let (_parent, root, design) = scratch_project("adopt-external");
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        std::fs::write(&design, b"saved model bytes\n").unwrap();
        std::fs::write(root.join(".~Box.sc.lock"), b"editor lock").unwrap();
        std::fs::write(root.join("Box.sc.bak"), b"editor backup").unwrap();

        let snapshot = snapshot_saved(&design).unwrap().expect("inside a usable project");
        assert_eq!(snapshot.root, std::fs::canonicalize(&root).unwrap());
        assert_eq!(snapshot.path, "Box.sc");
        assert_eq!(snapshot.base_commit, base);
        assert_eq!(snapshot.branch_ref, "refs/heads/main");
        assert_eq!(snapshot.blob, git.hash_blob(b"saved model bytes\n").unwrap());
        let json = serde_json::to_value(&snapshot).unwrap();
        assert!(json.get("baseCommit").is_some(), "{json}");
        assert!(json.get("branchRef").is_some(), "{json}");

        let outcome = record_saved(&git, &snapshot, "Save Box.sc");
        let RecordOutcome::Recorded { commit, tree, paths, .. } = &outcome else { panic!("{outcome:?}") };
        assert_eq!(paths, &vec!["Box.sc".to_string()]);
        assert_eq!(git.resolve("HEAD").unwrap(), *commit);
        assert_eq!(git.parents(commit).unwrap(), [base.clone()]);
        assert_eq!(git.commit_tree(commit).unwrap(), *tree);
        assert_eq!(git.text(&["write-tree"]).unwrap(), *tree);
        assert_eq!(git.blob(commit, "Box.sc").unwrap().unwrap(), b"saved model bytes\n");
        assert_eq!(git.blob(commit, "Box.sc.bak").unwrap(), None);
        assert_eq!(git.blob(commit, ".~Box.sc.lock").unwrap(), None);
        assert_eq!(git.text(&["diff-tree", "--no-commit-id", "--name-only", "-r", &base, commit]).unwrap(), "Box.sc");
        assert_eq!(git.text(&["log", "-1", "--format=%B", commit]).unwrap(), "Save Box.sc");
        assert!(git.blocking_status().unwrap().is_empty());
        assert_eq!(serde_json::to_value(&outcome).unwrap()["status"], "recorded");
        assert_eq!(std::fs::read(&design).unwrap(), b"saved model bytes\n");
    }

    #[test]
    fn adoption_with_unchanged_bytes_is_a_no_change_with_a_clean_index() {
        let (_parent, root, design) = scratch_project("adopt-no-change");
        let git = Git::open(&root).unwrap();
        std::fs::write(&design, b"unchanged bytes\n").unwrap();
        let snapshot = snapshot_saved(&design).unwrap().unwrap();
        let RecordOutcome::Recorded { commit, .. } = record_saved(&git, &snapshot, "Save") else {
            panic!("the first save must record");
        };

        let again = snapshot_saved(&design).unwrap().unwrap();
        let outcome = record_saved(&git, &again, "Save again");
        assert_eq!(outcome, RecordOutcome::NoChange);
        assert_eq!(git.resolve("HEAD").unwrap(), commit);
        assert_eq!(git.text(&["write-tree"]).unwrap(), git.commit_tree(&commit).unwrap());
        let journal = git.private("journal").unwrap();
        assert_eq!(std::fs::read_dir(journal).unwrap().count(), 0);
    }

    #[test]
    fn adoption_refuses_unrelated_changes_without_staging_anything() {
        let (_parent, root, design) = scratch_project("adopt-unrelated");
        let git = Git::open(&root).unwrap();
        let base = commit_project_file(&git, &root, "Tracked.txt", b"one\n", "track");
        std::fs::write(&design, b"saved design\n").unwrap();
        let snapshot = snapshot_saved(&design).unwrap().unwrap();
        std::fs::write(root.join("Tracked.txt"), b"two\n").unwrap();
        std::fs::write(root.join("Untracked.txt"), b"new\n").unwrap();

        let outcome = record_saved(&git, &snapshot, "Save");
        let RecordOutcome::NotRecorded { reason, retryable, .. } = &outcome else { panic!("{outcome:?}") };
        assert!(*retryable);
        assert!(reason.contains("Tracked.txt"), "{reason}");
        assert!(reason.contains("Untracked.txt"), "{reason}");
        assert_eq!(git.resolve("HEAD").unwrap(), base);
        assert_eq!(git.text(&["write-tree"]).unwrap(), git.commit_tree(&base).unwrap());
        let journal = git.private("journal").unwrap();
        assert_eq!(std::fs::read_dir(journal).unwrap().count(), 0);
        assert_eq!(std::fs::read(root.join("Tracked.txt")).unwrap(), b"two\n");
    }

    #[test]
    fn adoption_refuses_a_moved_branch_and_a_fresh_snapshot_retries() {
        let (_parent, root, design) = scratch_project("adopt-moved");
        let git = Git::open(&root).unwrap();
        std::fs::write(&design, b"first bytes\n").unwrap();
        let snapshot = snapshot_saved(&design).unwrap().unwrap();
        let moved = commit_project_file(&git, &root, "Other.txt", b"elsewhere\n", "move the branch");

        let outcome = record_saved(&git, &snapshot, "Save");
        let RecordOutcome::NotRecorded { reason, retryable, .. } = &outcome else { panic!("{outcome:?}") };
        assert!(*retryable);
        assert!(reason.contains("branch moved"), "{reason}");
        assert_eq!(git.resolve("HEAD").unwrap(), moved);

        let fresh = snapshot_saved(&design).unwrap().unwrap();
        assert_eq!(fresh.base_commit, moved);
        let recorded = record_saved(&git, &fresh, "Save");
        let RecordOutcome::Recorded { commit, .. } = &recorded else { panic!("{recorded:?}") };
        assert_eq!(git.parents(commit).unwrap(), [moved]);
        assert_eq!(git.blob(commit, "Box.sc").unwrap().unwrap(), b"first bytes\n");
    }

    #[test]
    fn adoption_requires_a_configured_identity() {
        let (parent, root, design) = scratch_project("adopt-identity");
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        git.text(&["config", "--unset", "user.name"]).unwrap();
        git.text(&["config", "--unset", "user.email"]).unwrap();
        std::fs::write(&design, b"needs an identity\n").unwrap();
        let home = parent.join("empty-home");
        std::fs::create_dir_all(&home).unwrap();
        let outcome_path = parent.join("identity-outcome.json");
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::action::tests::adoption_identity_missing_child"])
            .env("INTCAD_TEST_ADOPTION_ROOT", &root)
            .env("INTCAD_TEST_ADOPTION_DESIGN", &design)
            .env("INTCAD_TEST_ADOPTION_OUTCOME", &outcome_path)
            .env("HOME", &home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("GIT_AUTHOR_NAME")
            .env_remove("GIT_AUTHOR_EMAIL")
            .env_remove("GIT_COMMITTER_NAME")
            .env_remove("GIT_COMMITTER_EMAIL")
            .env_remove("EMAIL")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(0));
        let value: serde_json::Value = serde_json::from_slice(&std::fs::read(&outcome_path).unwrap()).unwrap();
        assert_eq!(value["status"], "notRecorded", "{value}");
        assert_eq!(value["retryable"], false, "{value}");
        let reason = value["reason"].as_str().unwrap();
        assert!(reason.contains("identity") || reason.contains("user.name"), "{reason}");
        assert_eq!(git.resolve("HEAD").unwrap(), base);
        assert_eq!(git.text(&["write-tree"]).unwrap(), git.commit_tree(&base).unwrap());
    }

    #[test]
    #[ignore = "launched by adoption_requires_a_configured_identity"]
    fn adoption_identity_missing_child() {
        let root = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_ROOT").unwrap());
        let design = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_DESIGN").unwrap());
        let outcome_path = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_OUTCOME").unwrap());
        let git = Git::open(&root).unwrap();
        let snapshot = snapshot_saved(&design).unwrap().expect("inside a usable project");
        let outcome = record_saved(&git, &snapshot, "Save");
        std::fs::write(&outcome_path, serde_json::to_vec(&outcome).unwrap()).unwrap();
    }

    #[test]
    fn snapshot_refuses_a_project_that_is_not_a_usable_repository() {
        let parent = crate::work_items::test_support::Temp::new("snapshot-plain");
        let created = crate::project::create(&parent, "plain", "Box").unwrap();
        assert!(snapshot_saved(&created.design).unwrap().is_none());
        drop(parent);

        let parent = crate::work_items::test_support::Temp::new("snapshot-unborn");
        let created = crate::project::create(&parent, "unborn", "Box").unwrap();
        let root = created.project.root().to_path_buf();
        let output = std::process::Command::new("git")
            .current_dir(&root)
            .args(["init", "-q", "-b", "main", "."])
            .env("HOME", &root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(snapshot_saved(&created.design).unwrap().is_none());
        drop(parent);

        let (parent, root, design) = scratch_project("snapshot-detached");
        let git = Git::open(&root).unwrap();
        git.text(&["checkout", "--quiet", "--detach"]).unwrap();
        assert!(snapshot_saved(&design).unwrap().is_none());
        drop(parent);

        let repository = crate::work_items::test_support::scratch_repo();
        // `project::create` refuses to make a nested project now; build it outside and move it
        // in, which is the state an older checkout can still present.
        let building = crate::work_items::test_support::Temp::new("snapshot-nested-build");
        let nested = crate::project::create(&building, "nested", "Box").unwrap();
        let nested_root = nested.project.root().to_path_buf();
        std::fs::rename(&nested_root, repository.join("nested")).unwrap();
        assert!(snapshot_saved(&repository.join("nested/Box.sc")).unwrap().is_none(), "a project below the top level is ambiguous");
        drop(building);
        drop(repository);

        let outside = crate::work_items::test_support::Temp::new("snapshot-outside");
        std::fs::write(outside.join("Outside.sc"), b"not a project\n").unwrap();
        assert!(snapshot_saved(&outside.join("Outside.sc")).unwrap().is_none());
        drop(outside);
    }

    #[test]
    fn adoption_reports_a_superseded_snapshot_without_committing() {
        let (_parent, root, design) = scratch_project("adopt-superseded");
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        std::fs::write(&design, b"first save\n").unwrap();
        let snapshot = snapshot_saved(&design).unwrap().unwrap();
        std::fs::write(&design, b"second save\n").unwrap();

        let outcome = record_saved(&git, &snapshot, "Save");
        assert_eq!(outcome, RecordOutcome::Superseded);
        assert_eq!(git.resolve("HEAD").unwrap(), base);
        assert_eq!(git.text(&["write-tree"]).unwrap(), git.commit_tree(&base).unwrap());
        assert_eq!(std::fs::read(&design).unwrap(), b"second save\n");
        let journal = git.private("journal").unwrap();
        assert_eq!(std::fs::read_dir(journal).unwrap().count(), 0);
    }

    #[test]
    fn a_live_journal_is_busy_for_capture_and_both_record_forms() {
        let (parent, root, design) = scratch_project("live-record-journal");
        let git = Git::open(&root).unwrap();
        let writer = Git::open(&root).unwrap();
        std::fs::write(&design, b"saved before the other writer").unwrap();
        let snapshot = snapshot_saved(&design).unwrap().unwrap();
        let refs = git.text(&["show-ref"]).unwrap();
        let index = git.git_dir().join("index");
        let baseline = std::fs::read(&index).unwrap();
        let held = Lock::acquire(&writer).unwrap();
        let marker = writer.private("lock").unwrap().join("writer.lock");
        let marker_bytes = std::fs::read(&marker).unwrap();
        let journal = writer.private("journal").unwrap().join("active.json");
        std::fs::write(&journal, b"{}").unwrap();
        assert!(matches!(snapshot_saved(&design), Err(ActionError::Lock(LockError::Busy { .. }))));
        for result in [record_saved(&git, &snapshot, "Save"), record_current_changes(&git, || true)] {
            assert!(matches!(result, RecordOutcome::NotRecorded {
                situation: super::super::Situation::Busy, retryable: true, published: false, ..
            }), "{result:?}");
        }
        drop(held);
        for stale in [false, true] {
            if stale {
                std::fs::write(&marker, &marker_bytes).unwrap();
            }
            assert!(matches!(snapshot_saved(&design), Err(ActionError::Git(GitError::InterruptedAction(_)))));
            for result in [record_saved(&git, &snapshot, "Save"), record_current_changes(&git, || true)] {
                assert!(matches!(result, RecordOutcome::NotRecorded {
                    situation: super::super::Situation::Interrupted, retryable: false, published: false, ..
                }), "{result:?}");
            }
        }
        assert_eq!(git.text(&["show-ref"]).unwrap(), refs);
        assert_eq!(std::fs::read(index).unwrap(), baseline);
        assert_eq!(std::fs::read(journal).unwrap(), b"{}");
        std::fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn saved_record_rechecks_each_outside_operation_after_capture() {
        for marker in ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "REBASE_HEAD",
            "rebase-merge", "rebase-apply", "sequencer", "BISECT_START"]
        {
            let (parent, root, design) = scratch_project(marker);
            let git = Git::open(&root).unwrap();
            std::fs::write(&design, b"saved before the outside operation").unwrap();
            let snapshot = snapshot_saved(&design).unwrap().unwrap();
            let before = git.text(&["show-ref"]).unwrap();
            let index = std::fs::read(git.git_dir().join("index")).unwrap();
            let operation = git.git_dir().join(marker);
            std::fs::create_dir(&operation).unwrap();
            let result = record_saved(&git, &snapshot, "Save during outside operation");
            assert!(matches!(result, RecordOutcome::NotRecorded {
                published: false, retryable: false, situation: super::super::Situation::UnfinishedProject, ..
            }), "{marker}: {result:?}");
            assert_eq!(git.text(&["show-ref"]).unwrap(), before, "{marker}");
            assert_eq!(std::fs::read(git.git_dir().join("index")).unwrap(), index, "{marker}");
            std::fs::remove_dir(operation).unwrap();
            std::fs::write(&design, b"saved after the outside operation").unwrap();
            let next = snapshot_saved(&design).unwrap().unwrap();
            assert!(matches!(record_saved(&git, &next, "Save after outside operation"), RecordOutcome::Recorded { .. }));
            std::fs::remove_dir_all(parent).unwrap();
        }
    }

    #[test]
    fn dirty_checkout_with_an_active_journal_names_recovery() {
        let (parent, root, design) = scratch_project("classify-journal");
        let git = Git::open(&root).unwrap();
        std::fs::write(design, b"saved local bytes").unwrap();
        let entries = git.blocking_status().unwrap();
        let journal = git.private("journal").unwrap().join("active.json");
        std::fs::write(&journal, b"{}").unwrap();
        let page = super::super::PageError::of_action(&dirty_action(&git, entries.clone()));
        assert_eq!(page.action(), super::super::Action::Recover);
        assert!(page.localized(false).0.contains("did not finish"));
        let own = super::super::PageError::of_action(&dirty_action_except(&git, entries, Some(&journal)));
        assert_eq!(own.action(), super::super::Action::RecordNow, "a writer's own journal is not a previous operation");
        std::fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn dirty_checkout_classification_and_record_admission_agree() {
        use super::super::{Action, PageError};
        let (parent, root, _) = scratch_project("classify-status");
        let git = Git::open(&root).unwrap();
        let entry = |code: &str, path: &str| StatusEntry {
            code: code.into(), path: path.into(), original: (code == "R ").then(|| "Before.sc".into()),
        };
        let cases = [
            (vec![entry(" M", "Box.sc")], DirtyKind::Recordable, Action::RecordNow),
            (vec![entry(" M", ".intcad/project.toml")], DirtyKind::Other, Action::None),
            (vec![entry("??", "new.txt")], DirtyKind::Other, Action::None),
            (vec![entry("??", "New.sc")], DirtyKind::Other, Action::None),
            (vec![entry("M ", "Box.sc")], DirtyKind::Other, Action::None),
            (vec![entry("MM", "Box.sc")], DirtyKind::Other, Action::None),
            (vec![entry(" D", "Box.sc")], DirtyKind::Other, Action::None),
            (vec![entry("R ", "Box.sc")], DirtyKind::Other, Action::None),
            (vec![entry(" M", "Box.sc"), entry("??", "new.txt")], DirtyKind::Other, Action::None),
        ];
        for (entries, kind, action) in cases.into_iter().chain(
            ["DD", "AU", "UD", "UA", "DU", "AA", "UU"].map(|code|
                (vec![entry(code, "Box.sc")], DirtyKind::Unfinished, Action::None)),
        ) {
            assert_eq!(classify_dirty(&git, &entries).unwrap(), kind, "{entries:?}");
            assert_eq!(PageError::of_action(&dirty_action(&git, entries)).action(), action);
        }
        for marker in ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "REBASE_HEAD",
            "rebase-merge", "rebase-apply", "sequencer", "BISECT_START"]
        {
            let path = git.git_dir().join(marker);
            // A directory suffices for admission and does not manufacture a conflicted index.
            std::fs::create_dir(&path).unwrap();
            assert_eq!(classify_dirty(&git, &[]).unwrap(), DirtyKind::Unfinished, "{marker}");
            assert!(matches!(record_current_changes(&git, || true),
                RecordOutcome::NotRecorded { situation: super::super::Situation::UnfinishedProject, published: false, .. }
            ), "{marker}");
            std::fs::remove_dir(path).unwrap();
        }
        let journal = git.private("journal").unwrap();
        std::fs::remove_dir(&journal).unwrap();
        std::fs::write(&journal, b"not a directory").unwrap();
        assert!(matches!(classify_dirty(&git, &[]), Err(GitError::CheckoutRead(_))));
        assert_eq!(PageError::of_action(&dirty_action(&git, Vec::new())).action(), Action::RetryRead);
        std::fs::remove_file(journal).unwrap();
        std::fs::write(git.git_dir().join("index"), b"unreadable index").unwrap();
        assert!(matches!(record_current_changes(&git, || true),
            RecordOutcome::NotRecorded { situation: super::super::Situation::CheckoutRead, published: false, .. }
        ));
        std::fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn adoption_records_a_new_untracked_design_as_an_addition() {
        let (_parent, root, design) = scratch_project("adopt-new-design");
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let container = std::fs::read(&design).unwrap();
        let design = root.join("New.sc");
        std::fs::write(&design, &container).unwrap();
        let snapshot = snapshot_saved(&design).unwrap().expect("a new design is snapshotted");
        assert_eq!(snapshot.path, "New.sc");

        let outcome = record_saved(&git, &snapshot, "Add New.sc");
        let RecordOutcome::Recorded { commit, paths, .. } = &outcome else { panic!("{outcome:?}") };
        assert_eq!(paths, &vec!["New.sc".to_string()]);
        assert_eq!(git.parents(commit).unwrap(), [base]);
        assert_eq!(git.blob(commit, "New.sc").unwrap().unwrap(), container);
        assert!(git.blocking_status().unwrap().is_empty());
    }

    #[test]
    fn adoption_recovery_keeps_saved_bytes_when_the_commit_did_not_land() {
        let (_parent, root, design) = scratch_project("adopt-crash-before");
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        std::fs::write(&design, b"saved before the crash\n").unwrap();
        let snapshot = snapshot_saved(&design).unwrap().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::action::tests::adoption_interrupt_child"])
            .env("INTCAD_TEST_ADOPTION_ROOT", &root)
            .env("INTCAD_TEST_ADOPTION_DESIGN", &design)
            .env("INTCAD_TEST_ACTION_STOP", "adoption-journal")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(77));
        let (journal_path, journal) = only_adoption_journal(&git);
        assert_eq!(journal.kind, JournalKind::Adoption);
        assert_eq!(journal.commit, None);
        assert_eq!(git.resolve("HEAD").unwrap(), base);
        assert_eq!(git.text(&["write-tree"]).unwrap(), git.commit_tree(&base).unwrap());
        assert_eq!(std::fs::read(&design).unwrap(), b"saved before the crash\n");
        assert!(Writer::begin(&git).is_err(), "ordinary writes wait for explicit recovery");
        let blocked = record_saved(&git, &snapshot, "Save");
        assert!(matches!(blocked, RecordOutcome::NotRecorded { .. }), "{blocked:?}");

        let outcomes = recover(&git).unwrap();
        let [Recovery::SavedNotRecorded { action, paths }] = outcomes.as_slice() else {
            panic!("{outcomes:?}")
        };
        assert!(!action.is_empty());
        assert_eq!(paths, &vec!["Box.sc".to_string()]);
        assert!(!journal_path.exists());
        assert_eq!(git.resolve("HEAD").unwrap(), base);
        assert_eq!(git.text(&["write-tree"]).unwrap(), git.commit_tree(&base).unwrap());
        assert_eq!(std::fs::read(&design).unwrap(), b"saved before the crash\n");
        assert_eq!(unrecorded_changes(&git), vec!["Box.sc".to_string()]);

        let recorded = record_current(&git, &["Box.sc".to_string()]);
        let RecordOutcome::Recorded { commit, .. } = &recorded else { panic!("{recorded:?}") };
        assert_eq!(git.parents(commit).unwrap(), [base]);
        assert_eq!(git.blob(commit, "Box.sc").unwrap().unwrap(), b"saved before the crash\n");
        assert_eq!(git.text(&["log", "-1", "--format=%B", commit]).unwrap(), RECORD_CURRENT_MESSAGE);
        assert!(unrecorded_changes(&git).is_empty());
    }

    #[test]
    fn adoption_recovery_restores_a_staged_index_before_commit() {
        let (_parent, root, design) = scratch_project("adopt-crash-staged");
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let bytes = b"saved then staged before the crash\n";
        std::fs::write(&design, bytes).unwrap();
        let staged_tree = git
            .tree_from(Some(&base), &[("Box.sc".into(), Some(bytes.to_vec()))])
            .unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::action::tests::adoption_interrupt_child"])
            .env("INTCAD_TEST_ADOPTION_ROOT", &root)
            .env("INTCAD_TEST_ADOPTION_DESIGN", &design)
            .env("INTCAD_TEST_ACTION_STOP", "adoption-staged")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(77));
        let (journal_path, journal) = only_adoption_journal(&git);
        assert_eq!(journal.kind, JournalKind::Adoption);
        assert_eq!(journal.commit, None);
        assert_eq!(git.resolve("HEAD").unwrap(), base);
        assert_eq!(
            git.text(&["write-tree"]).unwrap(),
            staged_tree,
            "the interrupted child staged the saved blob"
        );

        let outcomes = recover(&git).unwrap();
        let [Recovery::SavedNotRecorded { paths, .. }] = outcomes.as_slice() else {
            panic!("{outcomes:?}")
        };
        assert_eq!(paths, &vec!["Box.sc".to_string()]);
        assert!(!journal_path.exists());
        assert_eq!(git.text(&["write-tree"]).unwrap(), git.commit_tree(&base).unwrap());
        assert_eq!(std::fs::read(&design).unwrap(), bytes);
        assert_eq!(unrecorded_changes(&git), vec!["Box.sc".to_string()]);
    }

    #[test]
    fn adoption_recovery_removes_a_staged_new_design_from_the_index() {
        let (_parent, root, existing) = scratch_project("adopt-crash-new-design");
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let container = std::fs::read(&existing).unwrap();
        let design = root.join("New.sc");
        std::fs::write(&design, &container).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::action::tests::adoption_interrupt_child"])
            .env("INTCAD_TEST_ADOPTION_ROOT", &root)
            .env("INTCAD_TEST_ADOPTION_DESIGN", &design)
            .env("INTCAD_TEST_ACTION_STOP", "adoption-staged")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(77));
        let (_journal_path, journal) = only_adoption_journal(&git);
        assert_eq!(journal.commit, None);
        assert_ne!(git.text(&["write-tree"]).unwrap(), git.commit_tree(&base).unwrap());

        let outcomes = recover(&git).unwrap();
        let [Recovery::SavedNotRecorded { paths, .. }] = outcomes.as_slice() else {
            panic!("{outcomes:?}")
        };
        assert_eq!(paths, &vec!["New.sc".to_string()]);
        assert_eq!(git.text(&["write-tree"]).unwrap(), git.commit_tree(&base).unwrap());
        assert_eq!(std::fs::read(&design).unwrap(), container);
        assert!(unrecorded_changes(&git).is_empty(), "a new design is recorded through its save, not Record now");
        let snapshot = snapshot_saved(&design).unwrap().expect("the saved design is still snapshotted");
        let recorded = record_saved(&git, &snapshot, "Add New.sc");
        assert!(matches!(recorded, RecordOutcome::Recorded { .. }), "{recorded:?}");
    }

    #[test]
    #[ignore = "launched by the adoption crash recovery tests"]
    fn adoption_interrupt_child() {
        let root = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_ROOT").unwrap());
        let design = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_DESIGN").unwrap());
        let git = Git::open(&root).unwrap();
        let snapshot = snapshot_saved(&design).unwrap().expect("inside a usable project");
        let outcome = record_saved(&git, &snapshot, "Save interrupted");
        panic!("the interrupt point was not reached: {outcome:?}");
    }

    #[test]
    fn adoption_recovery_cleans_a_landed_commit_without_a_second_commit() {
        let (_parent, root, design) = scratch_project("adopt-crash-after-ref");
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        std::fs::write(&design, b"saved after the ref update\n").unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::action::tests::adoption_interrupt_child"])
            .env("INTCAD_TEST_ADOPTION_ROOT", &root)
            .env("INTCAD_TEST_ADOPTION_DESIGN", &design)
            .env("INTCAD_TEST_ACTION_STOP", "adoption-ref")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(77));
        let (journal_path, journal) = only_adoption_journal(&git);
        assert_eq!(journal.kind, JournalKind::Adoption);
        let commit = journal.commit.clone().expect("the ref was updated before the crash");
        assert_eq!(git.resolve("HEAD").unwrap(), commit);
        assert_eq!(git.parents(&commit).unwrap(), [base.clone()]);
        assert_eq!(journal.tree.as_deref(), Some(git.commit_tree(&commit).unwrap().as_str()));
        assert_eq!(git.text(&["write-tree"]).unwrap(), journal.tree.clone().unwrap());
        assert_eq!(git.blob(&commit, "Box.sc").unwrap().unwrap(), b"saved after the ref update\n");
        assert_eq!(git.text(&["rev-list", "--count", "HEAD"]).unwrap(), "2");

        let outcomes = recover(&git).unwrap();
        assert!(matches!(outcomes.as_slice(),
            [Recovery::AdoptionRecorded { commit: verified, .. }] if verified == &commit), "{outcomes:?}");
        assert!(!journal_path.exists());
        assert_eq!(git.resolve("HEAD").unwrap(), commit);
        assert_eq!(git.parents(&commit).unwrap(), [base.clone()]);
        assert_eq!(git.text(&["rev-list", "--count", "HEAD"]).unwrap(), "2");
        assert_eq!(std::fs::read(&design).unwrap(), b"saved after the ref update\n");
        assert!(recover(&git).unwrap().is_empty());
    }

    #[test]
    fn a_failed_status_or_head_read_is_a_typed_error_not_an_empty_banner() {
        let root = super::super::test_support::scratch_repo();
        std::fs::write(root.join("Box.sc"), b"design\n").unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "Box.sc"]).unwrap();
        git.text(&["commit", "-qm", "base"]).unwrap();
        let head = git.git_dir().join("HEAD");
        let saved = git.git_dir().join("HEAD.r16d");
        std::fs::rename(&head, &saved).unwrap();
        let result = try_unrecorded_changes(&git);
        std::fs::rename(&saved, &head).unwrap();
        let error = result.expect_err("a failed HEAD read became an empty saved-changes list");
        assert!(!error.to_string().is_empty(), "{error}");
    }

    #[test]
    fn a_manifest_lookup_budget_exhaustion_is_a_typed_error_on_a_clean_project() {
        let (_parent, root, _) = scratch_project("manifest-lookup-budget");
        let git = Git::open(&root).unwrap();
        // No dirty design exists; status (1) and HEAD (2) fit, the manifest tree lookup (3)
        // does not. Nothing later can mask this as an empty complete list.
        let read = git.bounded_reads(std::time::Instant::now() + std::time::Duration::from_secs(60), 2);
        let error = try_unrecorded_changes(&read).expect_err("an exhausted manifest lookup looked complete");
        assert!(matches!(error, GitError::ReadLimited), "{error:?}");
    }

    #[test]
    fn a_manifest_size_budget_exhaustion_is_a_typed_error_on_a_clean_project() {
        let (_parent, root, _) = scratch_project("manifest-size-budget");
        let git = Git::open(&root).unwrap();
        // status (1), HEAD (2) and the manifest lookup (3) fit; the size probe (4) does not.
        let read = git.bounded_reads(std::time::Instant::now() + std::time::Duration::from_secs(60), 3);
        let error = try_unrecorded_changes(&read).expect_err("an exhausted manifest size read looked complete");
        assert!(matches!(error, GitError::ReadLimited), "{error:?}");
    }

    #[test]
    fn a_manifest_blob_budget_exhaustion_is_a_typed_error_on_a_clean_project() {
        let (_parent, root, _) = scratch_project("manifest-blob-budget");
        let git = Git::open(&root).unwrap();
        // status (1), HEAD (2), lookup (3) and the size probe (4) fit; the blob (5) does not.
        let read = git.bounded_reads(std::time::Instant::now() + std::time::Duration::from_secs(60), 4);
        let error = try_unrecorded_changes(&read).expect_err("an exhausted manifest blob read looked complete");
        assert!(matches!(error, GitError::ReadLimited), "{error:?}");
    }

    #[test]
    fn a_clean_project_with_a_manifest_reads_completely_within_its_allowance() {
        let (_parent, root, _) = scratch_project("manifest-budget-ok");
        let git = Git::open(&root).unwrap();
        let read = git.bounded_reads(std::time::Instant::now() + std::time::Duration::from_secs(60), 8);
        let paths = try_unrecorded_changes(&read).expect("a clean project read completely");
        assert!(paths.is_empty(), "a clean project has no saved changes: {paths:?}");
    }

    #[test]
    fn unrecorded_changes_lists_saved_designs_and_record_current_commits_them_together() {
        let (_parent, root, design) = scratch_project("adopt-record-current");
        let git = Git::open(&root).unwrap();
        let container = std::fs::read(&design).unwrap();
        let base = commit_project_file(&git, &root, "Frame.sc", b"frame baseline\n", "frame baseline");
        std::fs::write(&design, b"box edited\n").unwrap();
        std::fs::write(root.join("Frame.sc"), b"frame edited\n").unwrap();
        std::fs::write(root.join("New.sc"), &container).unwrap();
        std::fs::write(root.join("notes.txt"), b"not a design\n").unwrap();
        std::fs::write(root.join(".~Box.sc.lock"), b"editor lock").unwrap();
        std::fs::write(root.join("Box.sc.bak"), b"editor backup").unwrap();

        assert_eq!(
            unrecorded_changes(&git),
            vec!["Box.sc".to_string(), "Frame.sc".to_string()],
            "a new untracked design is recorded through its save, not Record now"
        );
        std::fs::remove_file(root.join("notes.txt")).unwrap();
        let outcome = record_current(&git, &["Box.sc".to_string(), "Frame.sc".to_string()]);
        let RecordOutcome::Recorded { commit, paths, .. } = &outcome else { panic!("{outcome:?}") };
        assert_eq!(paths, &vec!["Box.sc".to_string(), "Frame.sc".to_string()]);
        assert_eq!(git.parents(commit).unwrap(), [base]);
        assert_eq!(git.blob(commit, "Box.sc").unwrap().unwrap(), b"box edited\n");
        assert_eq!(git.blob(commit, "Frame.sc").unwrap().unwrap(), b"frame edited\n");
        assert_eq!(git.blob(commit, ".~Box.sc.lock").unwrap(), None);
        assert_eq!(git.blob(commit, "Box.sc.bak").unwrap(), None);
        assert_eq!(
            git.blocking_status().unwrap().iter().map(|entry| entry.path.as_str()).collect::<Vec<_>>(),
            vec!["New.sc"],
            "only the explicit selection was committed"
        );
        assert!(unrecorded_changes(&git).is_empty());
        assert_eq!(std::fs::read(&design).unwrap(), b"box edited\n");

        let snapshot = snapshot_saved(&root.join("New.sc")).unwrap().expect("the new design is a saved design");
        let added = record_saved(&git, &snapshot, "Add New.sc");
        let RecordOutcome::Recorded { commit, .. } = &added else { panic!("{added:?}") };
        assert_eq!(git.blob(commit, "New.sc").unwrap().unwrap(), container);
        assert!(git.blocking_status().unwrap().is_empty());
    }

    #[test]
    fn adoption_honors_the_writer_lock_and_the_unfinished_action_gate() {
        let (_parent, root, design) = scratch_project("adopt-lock");
        let git = Git::open(&root).unwrap();
        std::fs::write(&design, b"locked save\n").unwrap();
        let snapshot = snapshot_saved(&design).unwrap().unwrap();
        let lock = Lock::acquire(&git).unwrap();
        let held = record_saved(&git, &snapshot, "Save");
        let RecordOutcome::NotRecorded { reason, retryable, .. } = &held else { panic!("{held:?}") };
        assert!(*retryable);
        assert!(reason.contains("lock"), "{reason}");
        drop(lock);
        let recorded = record_saved(&git, &snapshot, "Save");
        assert!(matches!(recorded, RecordOutcome::Recorded { .. }), "{recorded:?}");

        let (_parent, root, design) = scratch_project("adopt-gate");
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let (mode, old_blob) = git.tree_entry(&base, "Box.sc").unwrap().unwrap();
        std::fs::write(&design, b"gated save\n").unwrap();
        let snapshot = snapshot_saved(&design).unwrap().unwrap();
        let new_blob = git.hash_blob(b"gated save\n").unwrap();
        let action = "adoption-gate-fixture";
        write_json(&git.private("journal").unwrap().join(format!("{action}.json")), &Journal {
            kind: JournalKind::Adoption,
            action: action.into(),
            branch: "main".into(),
            base: base.clone(),
            commit: None,
            tree: None,
            paths: vec![JournalPath {
                path: "Box.sc".into(),
                new_sha256: sha256(b"gated save\n"),
                old_sha256: None,
                old_exists: true,
                old_symlink: false,
                new_symlink: false,
                object: Some(new_blob),
                old_object: Some(old_blob),
                old_mode: Some(mode),
            }],
            import_refs: None,
            publication: None,
            started_unix_nanos: 0,
        }).unwrap();
        assert!(Writer::begin(&git).is_err(), "an adoption journal blocks ordinary writers");
        assert!(matches!(snapshot_saved(&design), Err(ActionError::Git(GitError::InterruptedAction(_)))),
            "an adoption journal blocks new capture");
        let blocked = record_saved(&git, &snapshot, "Save");
        assert!(matches!(blocked, RecordOutcome::NotRecorded {
            situation: super::super::Situation::Interrupted, retryable: false, published: false, ..
        }), "a captured save must wait for recovery: {blocked:?}");
        std::fs::remove_file(git.private("journal").unwrap().join(format!("{action}.json"))).unwrap();
        let recorded = record_saved(&git, &snapshot, "Save");
        assert!(matches!(recorded, RecordOutcome::Recorded { .. }), "{recorded:?}");
    }

    #[cfg(unix)]
    #[test]
    fn interrupted_import_can_retry_without_duplicate_receipts_or_tasks() {
        use super::super::migrate;
        for stop in ["publication-journal", "publication-checkout", "publication-ref", "edited-checkout",
            "replaced-base", "pending-merge", "competing-task"] {
            let root = crate::work_items::test_support::scratch_repo();
            let git = Git::open(&root).unwrap();
            std::fs::write(root.join("untouched.txt"), b"original\n").unwrap();
            let uid = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
            let legacy = format!(".intcad/tickets/{uid}.json");
            let source = serde_json::to_vec(&serde_json::json!({
                "schemaVersion":3, "uid":uid, "id":"T-1", "title":"Import me",
                "requirements":["Check clearance"]
            })).unwrap();
            std::fs::create_dir_all(root.join(migrate::LEGACY_DIR)).unwrap();
            std::fs::write(root.join(&legacy), &source).unwrap();
            git.text(&["add", "--", &legacy, "untouched.txt"]).unwrap();
            git.text(&["commit", "-qm", "legacy store"]).unwrap();
            let base = git.resolve("HEAD").unwrap();
            let checkpoint = match stop {
                "edited-checkout" | "replaced-base" | "pending-merge" | "competing-task" => "publication-checkout",
                _ => stop,
            };
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", "work_items::action::tests::interrupt_import_child"])
                .env("INTCAD_TEST_ACTION_ROOT", &root)
                .env("INTCAD_TEST_ACTION_STOP", checkpoint)
                .status().unwrap();
            assert_eq!(status.code(), Some(77), "{stop}");
            let marker = root.join(migrate::LEGACY_READ_ONLY);
            let task = format!("refs/heads/task/{uid}");
            let head = git.resolve("HEAD").unwrap();
            let tip = git.ref_target(&task).unwrap();
            let task_refs = || git.text(&["for-each-ref", "refs/heads/task"]).unwrap();
            assert_eq!(task_refs().lines().count(), if stop == "publication-ref" { 2 } else { 0 });
            assert_eq!(head != base, stop == "publication-ref", "{stop}");
            assert_eq!(tip.is_some(), stop == "publication-ref", "{stop}");
            if stop == "pending-merge" {
                let merge = git.git_dir().join("MERGE_HEAD");
                std::fs::write(&merge, format!("{base}\n")).unwrap();
                let before = std::fs::read(&marker).unwrap();
                let path = std::fs::read_dir(git.private("journal").unwrap()).unwrap().next().unwrap().unwrap().path();
                let journal = std::fs::read(&path).unwrap();
                without_checkout_writes(&git, || {
                    assert!(matches!(recover(&git), Err(ActionError::Git(GitError::UnfinishedChanges(_)))));
                });
                assert_eq!(std::fs::read(&marker).unwrap(), before);
                assert_eq!(std::fs::read(path).unwrap(), journal);
                std::fs::remove_file(merge).unwrap();
            } else if matches!(stop, "edited-checkout" | "competing-task") {
                if stop == "edited-checkout" {
                    std::fs::write(&marker, b"external edit").unwrap();
                } else {
                    git.text(&["update-ref", &task, &base]).unwrap();
                }
                let before = std::fs::read(&marker).unwrap();
                assert!(matches!(&recover(&git).unwrap()[..], [Recovery::Manual { .. }]));
                assert_eq!(std::fs::read(&marker).unwrap(), before);
                assert_eq!(git.resolve("HEAD").unwrap(), base);
                assert_eq!(git.ref_target(&task).unwrap().as_deref(),
                    (stop == "competing-task").then_some(base.as_str()));
                continue;
            }
            assert!(migrate::import(&root, &test_actor()).is_err(), "explicit recovery is required");
            if stop == "replaced-base" {
                let tree = git.tree_from(Some(&base), &[("untouched.txt".into(), Some(b"replacement\n".to_vec()))]).unwrap();
                let replacement = git.commit_object(&tree, &git.parents(&base).unwrap(), "replacement fixture\n").unwrap();
                git.text(&["replace", &base, &replacement]).unwrap();
            }
            let outcomes = recover(&git).unwrap();
            assert_eq!(std::fs::read(root.join("untouched.txt")).unwrap(), b"original\n");
            if stop == "replaced-base" {
                git.text(&["replace", "-d", &base]).unwrap();
            }
            if stop == "publication-ref" {
                assert!(matches!(&outcomes[..], [Recovery::Cleaned(_)]));
                assert_eq!(git.resolve("HEAD").unwrap(), head);
                assert_eq!(git.ref_target(&task).unwrap(), tip);
            } else {
                assert!(matches!(&outcomes[..], [Recovery::OriginalIntact { .. }]));
                assert!(!marker.exists());
                assert_eq!(git.resolve("HEAD").unwrap(), base);
                assert!(git.ref_target(&task).unwrap().is_none());
            }
            assert!(git.status().unwrap().is_empty());
            assert_eq!(std::fs::read(root.join(&legacy)).unwrap(), source);
            let retry = migrate::import(&root, &test_actor()).unwrap();
            assert_eq!(retry.rerun, stop == "publication-ref");
            assert_eq!(retry.items, 2);
            let published = git.resolve("HEAD").unwrap();
            let published_tasks = task_refs();
            assert_eq!(published_tasks.lines().count(), 2);
            assert_eq!(git.text(&["ls-tree", "-r", "--name-only", "HEAD", "--", migrate::RECEIPT_DIR])
                .unwrap().lines().count(), 1);
            assert_eq!(git.parents(&published).unwrap(), [base]);
            assert!(migrate::import(&root, &test_actor()).unwrap().rerun);
            assert_eq!(git.resolve("HEAD").unwrap(), published);
            assert_eq!(task_refs(), published_tasks);
            assert!(recover(&git).unwrap().is_empty());
        }
    }

    #[test]
    fn migration_refuses_merge_state_and_checkout_conversion_without_installing() {
        use super::super::migrate;
        for case in ["merge", "crlf"] {
            let root = crate::work_items::test_support::scratch_repo();
            let git = Git::open(&root).unwrap();
            let legacy = ".intcad/tickets/aa9994ea-90ae-44e2-ba69-2189ecab382d.json";
            std::fs::create_dir_all(root.join(migrate::LEGACY_DIR)).unwrap();
            std::fs::write(root.join(legacy), br#"{"schemaVersion":3,"uid":"aa9994ea-90ae-44e2-ba69-2189ecab382d","id":"T-1","title":"Import me"}"#).unwrap();
            if case == "crlf" {
                std::fs::write(root.join(".gitattributes"), b".intcad/work-items/import/*.json text eol=crlf\n").unwrap();
            }
            git.text(&["add", "--all"]).unwrap();
            git.text(&["commit", "-qm", "legacy store"]).unwrap();
            let base = git.resolve("HEAD").unwrap();
            if case == "merge" {
                let other = git.commit_object(&git.commit_tree(&base).unwrap(), &[base.clone()], "merge input\n").unwrap();
                git.text(&["merge", "--no-commit", "--no-ff", "-s", "ours", &other]).unwrap();
                assert!(git.status().unwrap().is_empty());
            }
            if case == "merge" {
                without_checkout_writes(&git, || {
                    assert!(matches!(migrate::import(&root, &test_actor()), Err(migrate::ImportError::Git(GitError::UnfinishedChanges(_)))));
                });
            } else {
                let error = migrate::import(&root, &test_actor()).unwrap_err();
                assert!(error.to_string().contains("checkout conversion"), "{error}");
            }
            assert_eq!(git.resolve("HEAD").unwrap(), base);
            assert!(git.status().unwrap().is_empty(), "{case}: import must not install anything");
            assert!(!root.join(migrate::LEGACY_READ_ONLY).exists());
            assert!(git.text(&["for-each-ref", "refs/heads/task"]).unwrap().is_empty());
            if case == "merge" {
                git.text(&["merge", "--abort"]).unwrap();
                assert!(!migrate::import(&root, &test_actor()).unwrap().rerun);
            } else {
                assert!(recover(&git).unwrap().is_empty());
            }
        }
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "launched by interrupted_import_can_retry_without_duplicate_receipts_or_tasks"]
    fn interrupt_import_child() {
        let root = std::env::var_os("INTCAD_TEST_ACTION_ROOT").unwrap();
        super::super::migrate::import(Path::new(&root), &crate::work_items::Actor::human("alice").unwrap()).unwrap();
    }

    #[test]
    fn checked_out_publication_recovers_without_overwriting_external_edits() {
        for (stop, external) in [
            ("publication-manifest-prepared", false),
            ("publication-journal", false),
            ("publication-checkout", true),
            ("publication-ref", true),
            ("publication-ref", false),
        ] {
            let root = crate::work_items::test_support::scratch_repo();
            let git = Git::open(&root).unwrap();
            let original = git.resolve("HEAD").unwrap();
            let blob = [("model.txt".into(), Some(b"candidate\n".to_vec()))];
            let target_tree = git.tree_from(Some(&original), &blob).unwrap();
            let incoming = git.commit_object(&target_tree, &[original], "candidate object\n").unwrap();
            std::fs::write(root.join("model.txt"), b"old\n").unwrap();
            git.text(&["add", "--", "model.txt"]).unwrap();
            git.text(&["commit", "-qm", "original model"]).unwrap();
            let base = git.resolve("HEAD").unwrap();
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", "work_items::action::tests::interrupt_publication_child"])
                .env("INTCAD_TEST_ACTION_ROOT", &root)
                .env("INTCAD_TEST_ACTION_STOP", stop)
                .env("INTCAD_TEST_PUBLICATION_REVISION", &incoming)
                .spawn().unwrap();
            let pid = child.id();
            assert_eq!(child.wait().unwrap().code(), Some(77), "{stop}");
            let lock = git.private("lock").unwrap().join("writer.lock");
            let holder: super::super::lock::Held = serde_json::from_slice(&std::fs::read(&lock).unwrap()).unwrap();
            assert_eq!(holder.pid, pid);
            assert!(Writer::begin(&git).is_err(), "ordinary writes wait for explicit recovery");
            #[cfg(not(unix))]
            verify_unverifiable_marker_then_remove_fixture(&git, &lock);
            let head = git.resolve("HEAD").unwrap();
            let expected_index = if matches!(stop, "publication-manifest-prepared" | "publication-journal") {
                git.commit_tree(&base).unwrap()
            } else { target_tree };
            assert_eq!(git.text(&["write-tree"]).unwrap(), expected_index);
            assert_eq!(head == base, stop != "publication-ref");
            let active_dir = git.private("journal").unwrap();
            if stop == "publication-manifest-prepared" {
                let entries: Vec<_> = std::fs::read_dir(active_dir).unwrap().map(Result::unwrap).collect();
                assert_eq!(entries.len(), 1);
                let pending = entries[0].path();
                assert_eq!(pending.extension().unwrap(), "preparing");
                let journal: Journal = serde_json::from_slice(&std::fs::read(pending).unwrap()).unwrap();
                assert_eq!(journal.base, base);
                assert!(recover(&git).unwrap().is_empty());
                assert!(!lock.exists());
                assert_eq!(std::fs::read(root.join("model.txt")).unwrap(), b"old\n");
                continue;
            }
            assert_eq!(std::fs::read_dir(&active_dir).unwrap().count(), 1);
            if external {
                std::fs::write(root.join("model.txt"), b"external edit\n").unwrap();
            }
            let installed = std::fs::read(root.join("model.txt")).unwrap();
            let retry_revision = if head == base { &incoming } else { &base };
            let retry = super::super::deliver::restore(&root, &test_actor(), "main", retry_revision, &["model.txt".into()], "retry").unwrap_err();
            assert!(retry.to_string().contains("holds the project lock") || retry.to_string().contains("unfinished action"), "{retry}");
            let outcomes = recover(&git).unwrap();
            assert!(!lock.exists());
            let archive = match (stop, external, outcomes.as_slice()) {
                ("publication-journal", false, [Recovery::OriginalIntact { action: id, publication: true }]) => Some(git.private("pending").unwrap().join(id)),
                ("publication-ref", false, [Recovery::PublicationCompleted { .. }]) => None,
                (_, true, [Recovery::Manual { directory, .. }]) => Some(directory.clone()),
                _ => panic!("{stop}: {outcomes:?}"),
            };
            if let Some(directory) = archive {
                assert_eq!(std::fs::read(archived_label(&directory, "old", b"old\n")).unwrap(), b"old\n");
                assert_eq!(std::fs::read(archived_label(&directory, "new", b"candidate\n")).unwrap(), b"candidate\n");
                let manifest = archive_manifest(&directory);
                assert!(manifest["files"].as_array().unwrap().iter().any(|file| {
                    file["path"] == "model.txt"
                        && file["label"] == "old"
                        && file["sha256"] == sha256(b"old\n")
                }));
                assert!(manifest["files"].as_array().unwrap().iter().any(|file| {
                    file["path"] == "model.txt"
                        && file["label"] == "new"
                        && file["sha256"] == sha256(b"candidate\n")
                }));
            }
            assert_eq!(git.resolve("HEAD").unwrap(), head);
            assert_eq!(git.text(&["write-tree"]).unwrap(), expected_index);
            assert_eq!(std::fs::read(root.join("model.txt")).unwrap(), installed);
        }
    }

    #[test]
    fn checked_out_publication_reports_the_files_it_installed() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        std::fs::write(root.join("model.txt"), b"old\n").unwrap();
        git.text(&["add", "--", "model.txt"]).unwrap();
        git.text(&["commit", "-qm", "original model"]).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let tree = git.tree_from(Some(&base), &[("model.txt".into(), Some(b"new\n".to_vec()))]).unwrap();
        let commit = git.commit_object(&tree, &[base.clone()], "candidate\n").unwrap();
        let publication = publish_target_outcome(
            &git,
            RefUpdate { name: "refs/heads/main".into(), new: commit.clone(), old: base },
            &[],
        ).unwrap();
        assert!(publication.checked_out);
        assert_eq!(publication.paths, ["model.txt"]);
        assert_eq!(git.resolve("HEAD").unwrap(), commit);
        assert_eq!(std::fs::read(root.join("model.txt")).unwrap(), b"new\n");
    }

    #[test]
    fn checked_out_publication_keeps_the_journal_when_a_guarded_ref_moves() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        std::fs::write(root.join("model.txt"), b"old\n").unwrap();
        git.text(&["add", "--", "model.txt"]).unwrap();
        git.text(&["commit", "-qm", "original model"]).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let tree = git.tree_from(Some(&base), &[("model.txt".into(), Some(b"new\n".to_vec()))]).unwrap();
        let commit = git.commit_object(&tree, &[base.clone()], "candidate\n").unwrap();
        let source = "refs/heads/contribution";
        git.text(&["update-ref", source, &base]).unwrap();
        let lock = Lock::acquire(&git).unwrap();
        let result = publish_checkout(&git, &RefUpdate {
            name: "refs/heads/main".into(), old: base.clone(), new: commit.clone(),
        }, &[(source, &base)], None, || {
            git.text(&["update-ref", source, &commit, &base])?;
            Ok(())
        });
        assert!(matches!(result, Err(ActionError::Git(_))), "{result:?}");
        drop(lock);
        assert_eq!(git.resolve("HEAD").unwrap(), base);
        assert_eq!(git.resolve(source).unwrap(), commit);
        assert_eq!(git.text(&["write-tree"]).unwrap(), tree);
        // Changing only the installed file's timestamp is equivalent to a stale
        // stat cache after restoring the interrupted project from a copy.
        std::fs::File::open(root.join("model.txt")).unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(10)).unwrap();
        let outcomes = recover(&git).unwrap();
        let [Recovery::PublicationRestored { action, paths }] = outcomes.as_slice() else { panic!("{outcomes:?}") };
        assert!(paths.iter().any(|path| path == "model.txt"), "{paths:?}");
        let directory = git.private("pending").unwrap().join(action);
        assert_eq!(std::fs::read(archived_label(&directory, "old", b"old\n")).unwrap(), b"old\n");
        assert_eq!(std::fs::read(archived_label(&directory, "new", b"new\n")).unwrap(), b"new\n");
        assert_eq!(git.resolve("HEAD").unwrap(), base);
        assert_eq!(git.resolve(source).unwrap(), commit);
        assert_eq!(git.text(&["write-tree"]).unwrap(), git.commit_tree(&base).unwrap());
        assert_eq!(std::fs::read(root.join("model.txt")).unwrap(), b"old\n");
    }

    fn archived_publication_fixture(_label: &str, move_ref: bool) -> (crate::work_items::test_support::Temp, PathBuf, Git, String, Vec<u8>, Vec<u8>) {
        let owner = crate::work_items::test_support::scratch_repo();
        let root = owner.to_path_buf();
        let git = Git::open(&root).unwrap();
        let old_bytes = b"old design bytes\n".to_vec();
        let new_bytes = b"new design bytes\n".to_vec();
        std::fs::write(root.join("Box.sc"), &old_bytes).unwrap();
        git.text(&["add", "Box.sc"]).unwrap();
        git.text(&["commit", "-qm", "old design"]).unwrap();
        let old = git.resolve("HEAD").unwrap();
        let path = ".intcad/work-items/abc/item.json";
        let item = b"{\n  \"v\": 1,\n  \"id\": \"abc\"\n}\n";
        let tree = git.tree_from(Some(&old), &[
            (path.into(), Some(item.to_vec())),
            ("Box.sc".into(), Some(new_bytes.clone())),
        ]).unwrap();
        let new = git.commit_object(&tree, &[old.clone()], "candidate").unwrap();
        git.text(&["read-tree", &new]).unwrap();
        std::fs::create_dir_all(root.join(".intcad/work-items/abc")).unwrap();
        std::fs::write(root.join(path), String::from_utf8(item.to_vec()).unwrap().replace('\n', "\r\n")).unwrap();
        std::fs::write(root.join("Box.sc"), &new_bytes).unwrap();
        let action = format!("stuck{}", if move_ref { "moved" } else { "old" });
        let journal = Journal {
            kind: JournalKind::Install,
            action: action.clone(),
            branch: "main".into(),
            base: old.clone(),
            commit: Some(new.clone()),
            tree: Some(tree.clone()),
            paths: vec![
                JournalPath {
                    path: path.into(), new_sha256: sha256(item), old_sha256: None,
                    old_exists: false, old_symlink: false, new_symlink: false,
                    object: None, old_object: None, old_mode: None,
                },
                JournalPath {
                    path: "Box.sc".into(), new_sha256: sha256(&new_bytes), old_sha256: Some(sha256(&old_bytes)),
                    old_exists: true, old_symlink: false, new_symlink: false,
                    object: None, old_object: None, old_mode: None,
                },
            ],
            import_refs: None,
            publication: Some(PublicationGuard {
                reference: "refs/heads/main".into(), old: old.clone(), new: new.clone(), verify: vec![],
            }),
            started_unix_nanos: 0,
        };
        let journal_path = git.private("journal").unwrap().join(format!("{action}.json"));
        std::fs::write(&journal_path, serde_json::to_vec(&journal).unwrap()).unwrap();
        let backups = git.private(&format!("backups/{action}")).unwrap();
        let staging = git.private(&format!("staging/{action}")).unwrap();
        std::fs::create_dir_all(&backups).unwrap();
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(backups.join("Box.sc"), &old_bytes).unwrap();
        std::fs::create_dir_all(staging.join(".intcad/work-items/abc")).unwrap();
        std::fs::write(staging.join(path), item).unwrap();
        std::fs::write(staging.join("Box.sc"), &new_bytes).unwrap();
        let recovery = git.private(&format!("recovery/{action}")).unwrap();
        archive_action(&git, &journal, &journal_path, &backups, &staging, &recovery).unwrap();
        if move_ref {
            git.text(&["update-ref", "refs/heads/main", &new, &old]).unwrap();
        }
        (owner, root, git, action, old_bytes, new_bytes)
    }

    #[test]
    fn archive_discard_waits_for_the_newer_journal() {
        let (_owner, root, git, archive, old, _) = archived_publication_fixture("discard-journal", false);
        git.text_without_hooks(&["read-tree", "--reset", "-u", "HEAD"]).unwrap();
        let newer = write_adoption_fixture(&git, "newer", "Later.sc", b"later saved bytes");
        let journal_bytes = std::fs::read(&newer).unwrap();
        let manifest = git.private_read_path("recovery").join(&archive).join("action.json");
        let archive_bytes = std::fs::read(&manifest).unwrap();
        without_checkout_writes(&git, || {
            let result = discard_publication_archive(&git, &archive, true, || Ok(()));
            assert!(matches!(result, Err(ActionError::Git(GitError::InterruptedAction(_)))), "{result:?}");
        });
        assert_eq!(std::fs::read(&newer).unwrap(), journal_bytes);
        assert_eq!(std::fs::read(&manifest).unwrap(), archive_bytes);
        assert!(matches!(recover(&git).unwrap().as_slice(), [Recovery::Manual { action, .. }] if action == "newer"));
        assert!(!newer.exists());
        assert!(matches!(discard_publication_archive(&git, &archive, true, || Ok(())).unwrap(), DiscardOutcome::Discarded { .. }));
        assert_eq!(std::fs::read(root.join("Box.sc")).unwrap(), old);
    }

    #[test]
    fn archive_restore_waits_for_the_newer_journal() {
        let (_owner, root, design) = scratch_project("restore-journal");
        let git = Git::open(&root).unwrap();
        let original = std::fs::read(&design).unwrap();
        let mut session = solidcraft_engine::Session::default();
        session.execute("solid.box", &serde_json::json!({"length": 2, "width": 3, "height": 4})).unwrap();
        let saved = solidcraft_engine::io::write_design(&session.doc);
        assert_ne!(saved, original);
        std::fs::write(&design, &saved).unwrap();
        crashed_adoption(&git, &root, &design, "adoption-journal");
        std::fs::write(&design, original).unwrap();
        let outcomes = recover(&git).unwrap();
        let [Recovery::Manual { action: archive, directory }] = outcomes.as_slice() else { panic!("{outcomes:?}") };
        let manifest = directory.join("action.json");
        let archive_bytes = std::fs::read(&manifest).unwrap();
        let RestoreOutcome::ConfirmationRequired { files } = restore_recovery_archive(&git, archive, false, None, || Ok(())).unwrap()
            else { panic!("the archive requires a reviewed replacement") };
        let pins = files.into_iter().map(|file| (file.path, file.current_sha256)).collect();
        let newer = write_adoption_fixture(&git, "newer", "Later.sc", b"later saved bytes");
        let journal_bytes = std::fs::read(&newer).unwrap();
        without_checkout_writes(&git, || {
            let result = restore_recovery_archive(&git, archive, true, Some(&pins), || Ok(()));
            assert!(matches!(result, Err(ActionError::Git(GitError::InterruptedAction(_)))), "{result:?}");
        });
        assert_eq!(std::fs::read(&newer).unwrap(), journal_bytes);
        assert_eq!(std::fs::read(&manifest).unwrap(), archive_bytes);
        assert!(matches!(recover(&git).unwrap().as_slice(), [Recovery::Manual { action, .. }] if action == "newer"));
        assert!(!newer.exists());
        assert!(matches!(restore_recovery_archive(&git, archive, true, Some(&pins), || Ok(())).unwrap(), RestoreOutcome::Restored { .. }));
        assert_eq!(std::fs::read(design).unwrap(), saved);
    }

    #[test]
    fn keep_releases_a_publication_archive_after_a_later_save_moves_the_target() {
        let (_owner, root, design) = scratch_project("keep-moved-archive");
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let payload = b"restored history payload\n";
        let tree = git.tree_from(Some(&base), &[("model.txt".into(), Some(payload.to_vec()))]).unwrap();
        let revision = git.commit_object(&tree, &[base.clone()], "restore source").unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::action::tests::interrupt_publication_child"])
            .env("INTCAD_TEST_ACTION_ROOT", &root)
            .env("INTCAD_TEST_PUBLICATION_REVISION", &revision)
            .env("INTCAD_TEST_ACTION_STOP", "publication-ref")
            .status().unwrap();
        assert_eq!(status.code(), Some(77));
        let landed = git.resolve("HEAD").unwrap();
        assert_ne!(landed, base);
        let unrelated = root.join("unrelated.txt");
        std::fs::write(&unrelated, b"blocks verification").unwrap();
        let outcomes = recover(&git).unwrap();
        let [Recovery::Manual { action: archive, directory }] = outcomes.as_slice() else { panic!("{outcomes:?}") };
        assert_eq!(std::fs::read(archived_label(directory, "new", payload)).unwrap(), payload);

        std::fs::remove_file(unrelated).unwrap();
        std::fs::write(&design, b"a later saved design\n").unwrap();
        let snapshot = snapshot_saved(&design).unwrap().unwrap();
        let RecordOutcome::Recorded { commit, .. } = record_saved(&git, &snapshot, "Later save")
            else { panic!("the save must advance the target after the archive") };
        assert_ne!(commit, landed);
        assert!(recover(&git).unwrap().is_empty(), "recovery cannot verify the advanced target as the archived tip");
        assert!(matches!(
            discard_publication_archive(&git, archive, true, || Ok(())),
            Err(ActionError::Refused { reason: crate::work_items::RefusalReason::DeliveryMoved, .. })
        ));
        let target = "refs/heads/main";
        assert!(matches!(require_no_publication_archive(&git, target),
            Err(ActionError::Git(GitError::InterruptedAction(_)))));

        let manifest = std::fs::read(directory.join("action.json")).unwrap();
        without_checkout_writes(&git, || keep_recovery_archive(&git, archive).unwrap());
        assert!(!directory.exists());
        let resolved = git.private_read_path("recovery").join("resolved").join(archive);
        assert_eq!(std::fs::read(resolved.join("action.json")).unwrap(), manifest);
        assert_eq!(std::fs::read(archived_label(&resolved, "new", payload)).unwrap(), payload);
        assert_eq!(git.resolve(target).unwrap(), commit);
        require_no_publication_archive(&git, target).unwrap();
    }

    #[test]
    fn archived_publication_recovery_rolls_back_a_crlf_checkout_or_completes_a_moved_ref() {
        for move_ref in [false, true] {
            let (_owner, root, git, action, old_bytes, new_bytes) = archived_publication_fixture("archived-crlf", move_ref);
            let item = ".intcad/work-items/abc/item.json";
            let expected_item = b"{\n  \"v\": 1,\n  \"id\": \"abc\"\n}\n";
            let outcomes = recover(&git).unwrap();
            if move_ref {
                assert!(matches!(outcomes.as_slice(), [Recovery::PublicationCompleted { action: found, .. }] if *found == action), "{outcomes:?}");
                assert_eq!(git.resolve("HEAD").unwrap(), git.resolve("refs/heads/main").unwrap());
                assert_eq!(std::fs::read(root.join(item)).unwrap(), expected_item, "the completed checkout is byte-identical to the blob");
            } else {
                assert!(matches!(outcomes.as_slice(), [Recovery::PublicationRestored { action: found, .. }] if *found == action), "{outcomes:?}");
                assert_eq!(git.resolve("HEAD").unwrap(), git.resolve("refs/heads/main").unwrap());
                assert_eq!(std::fs::read(root.join("Box.sc")).unwrap(), old_bytes, "the rolled-back design is the old version");
                assert!(!root.join(item).exists(), "the rolled-back checkout no longer has the delivered item");
                assert_eq!(git.text(&["write-tree"]).unwrap(), git.commit_tree(&git.resolve("HEAD").unwrap()).unwrap());
                assert!(git.status().unwrap().is_empty(), "the rollback left the checkout dirty");
            }
            assert!(outcomes.iter().any(|outcome| matches!(outcome, Recovery::PublicationCompleted { .. } | Recovery::PublicationRestored { .. })));
            assert!(!root.join(".git/intcad-work-items/recovery").join(&action).exists(), "the resolved archive was left in place");
            assert!(root.join(".git/intcad-work-items/recovery/resolved").join(&action).exists(), "the archive was not moved to resolved");
            let _ = new_bytes;
            }
    }

    #[cfg(unix)]
    #[test]
    fn checked_out_publication_verification_does_not_run_a_late_index_hook() {
        use std::os::unix::fs::PermissionsExt;
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let tree = git.tree_from(Some(&base), &[("model.txt".into(), Some(b"new\n".to_vec()))]).unwrap();
        let commit = git.commit_object(&tree, &[base.clone()], "candidate\n").unwrap();
        let lock = Lock::acquire(&git).unwrap();
        publish_checkout(&git, &RefUpdate { name: "refs/heads/main".into(), old: base, new: commit.clone() },
            &[], None, || {
                // Force a status refresh without changing the installed content.
                std::fs::File::open(root.join("model.txt")).unwrap()
                    .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1)).unwrap();
                let hooks = git.private("late-hooks").unwrap();
                let hook = hooks.join("post-index-change");
                std::fs::write(&hook, b"#!/bin/sh\nprintf ran > ran-late-index-hook\n").unwrap();
                std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
                git.text(&["config", "core.hooksPath", hooks.to_str().unwrap()])?;
                Ok(())
            },
        ).unwrap();
        assert!(!root.join("ran-late-index-hook").exists());
        assert_eq!(git.resolve("HEAD").unwrap(), commit);
        drop(lock);
    }

    #[test]
    #[ignore = "launched and joined by checked_out_publication_recovers_without_overwriting_external_edits"]
    fn interrupt_publication_child() {
        let root = PathBuf::from(std::env::var_os("INTCAD_TEST_ACTION_ROOT").unwrap());
        let revision = std::env::var("INTCAD_TEST_PUBLICATION_REVISION").unwrap();
        super::super::deliver::restore(&root, &test_actor(), "main", &revision, &["model.txt".into()], "restore model").unwrap();
    }

    #[test]
    fn checked_out_publication_refuses_an_ignored_destination_without_overwriting_it() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        std::fs::write(root.join(".gitignore"), b"model.txt\n").unwrap();
        git.text(&["add", "--", ".gitignore"]).unwrap();
        git.text(&["commit", "-qm", "ignore local model"]).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let tree = git.tree_from(Some(&base), &[("model.txt".into(), Some(b"incoming\n".to_vec()))]).unwrap();
        let incoming = git.commit_object(&tree, &[base.clone()], "incoming model\n").unwrap();
        std::fs::write(root.join("model.txt"), b"external untracked bytes\n").unwrap();

        let refused = super::super::deliver::restore(&root, &test_actor(), "main", &incoming, &["model.txt".into()], "restore");
        assert!(refused.is_err());
        assert_eq!(git.resolve("HEAD").unwrap(), base);
        assert_eq!(git.text(&["write-tree"]).unwrap(), git.commit_tree(&base).unwrap());
        assert_eq!(std::fs::read(root.join("model.txt")).unwrap(), b"external untracked bytes\n");
    }

    #[test]
    fn checked_out_publication_never_invokes_a_smudge_only_filter() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        std::fs::write(root.join(".gitattributes"), b"model.txt filter=publication\n").unwrap();
        git.text(&["add", "--", ".gitattributes"]).unwrap();
        git.text(&["commit", "-qm", "configure model attributes"]).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let tree = git.tree_from(Some(&base), &[("model.txt".into(), Some(b"incoming\n".to_vec()))]).unwrap();
        let incoming = git.commit_object(&tree, &[base.clone()], "incoming model\n").unwrap();
        git.text(&["config", "filter.publication.smudge", "echo invoked > ran-smudge; cat"]).unwrap();

        let result = super::super::deliver::restore(&root, &test_actor(), "main", &incoming, &["model.txt".into()], "restore");
        assert!(!root.join("ran-smudge").exists(), "checkout must not run the filter");
        assert!(result.is_err());
        assert_eq!(git.resolve("HEAD").unwrap(), base);
        assert!(!root.join("model.txt").exists());
    }

    #[test]
    fn recovery_preserves_actual_interrupted_install_and_publication() {
        for stop in ["lock-marker-prepared", "before-install", "installed:first.txt", "installed:second.txt", "before-ref", "after-ref"] {
            let root = crate::work_items::test_support::scratch_repo();
            let git = Git::open(&root).unwrap();
            for path in ["first.txt", "second.txt"] {
                std::fs::write(root.join(path), b"old\n").unwrap();
            }
            git.text(&["add", "--", "first.txt", "second.txt"]).unwrap();
            git.text(&["commit", "-qm", "original pair"]).unwrap();
            let base = git.resolve("HEAD").unwrap();
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", "work_items::action::tests::interrupt_writer_child"])
                .env("INTCAD_TEST_ACTION_ROOT", &root).env("INTCAD_TEST_ACTION_STOP", stop)
                .spawn().unwrap();
            let pid = child.id();
            let exit = child.wait_with_output().unwrap();
            assert_eq!(exit.status.code(), Some(77), "{stop}");
            let lock = git.private("lock").unwrap().join("writer.lock");
            if stop == "lock-marker-prepared" {
                assert!(!lock.exists(), "an interrupted preparation cannot leave a partial active marker");
                assert_eq!(git.resolve("HEAD").unwrap(), base);
                assert!(recover(&git).unwrap().is_empty());
                assert!(Writer::begin(&git).is_ok());
                continue;
            }
            let holder: super::super::lock::Held = serde_json::from_slice(&std::fs::read(&lock).unwrap()).unwrap();
            assert_eq!(holder.pid, pid);
            assert!(Writer::begin(&git).is_err(), "ordinary writes cannot bypass explicit recovery");
            #[cfg(not(unix))]
            verify_unverifiable_marker_then_remove_fixture(&git, &lock);
            let tip = git.resolve("HEAD").unwrap();
            assert_eq!(tip == base, stop != "after-ref");
            let first = std::fs::read(root.join("first.txt")).unwrap();
            let second = std::fs::read(root.join("second.txt")).unwrap();
            assert_eq!(first, if stop == "before-install" { b"old\n" } else { b"new\n" });
            assert_eq!(second, if matches!(stop, "before-install" | "installed:first.txt") { b"old\n" } else { b"new\n" });
            let index = git.text(&["write-tree"]).unwrap();
            let expected_index = if matches!(stop, "before-ref" | "after-ref") {
                git.tree_from(Some(&base), &[
                    ("first.txt".into(), Some(b"new\n".to_vec())),
                    ("second.txt".into(), Some(b"new\n".to_vec())),
                ]).unwrap()
            } else {
                git.commit_tree(&base).unwrap()
            };
            assert_eq!(index, expected_index, "{stop}: index at interruption");
            let active_dir = git.private("journal").unwrap();
            let active: Vec<_> = std::fs::read_dir(&active_dir).unwrap().map(Result::unwrap).collect();
            assert_eq!(active.len(), 1, "{stop}: active journal count");
            let manifest: Journal = serde_json::from_slice(&std::fs::read(active[0].path()).unwrap()).unwrap();
            assert_eq!(manifest.base, base);
            assert_eq!(manifest.paths.iter().map(|entry| entry.path.as_str()).collect::<Vec<_>>(), ["first.txt", "second.txt"]);
            #[cfg(unix)]
            if stop == "before-install" {
                let obstructed = active_dir.join("damaged.json");
                let original_marker = std::fs::read(&lock).unwrap();
                let suspended = active[0].path().with_extension("test-suspended");
                std::fs::rename(active[0].path(), &suspended).unwrap();
                std::fs::write(&obstructed, b"{").unwrap();
                assert!(recover(&git).is_err());
                assert_eq!(std::fs::read(&lock).unwrap(), original_marker);
                std::fs::remove_file(obstructed).unwrap();
                std::fs::rename(suspended, active[0].path()).unwrap();
                assert!(commit_on_ref(&git, "refs/heads/task/probe", Some(&base), &[
                    ("probe.txt".into(), Some(b"probe\n".to_vec())),
                ], "blocked", true).is_err());
            }
            // On Unix the guard file's dev/ino is a second proof of ownership. Force the
            // Windows path here: the child that exited is reclaimed by the guard token alone.
            let outcome = crate::work_items::lock::ignore_guard_identity_for_test(|| recover(&git)).unwrap();
            assert!(!lock.exists(), "recovery releases the reclaimed writer lock");
            let archive = match (stop, outcome.as_slice()) {
                ("before-install", [Recovery::OriginalIntact { action: id, publication: false }]) => Some(git.private("pending").unwrap().join(id)),
                ("after-ref", [Recovery::Cleaned(_)]) => None,
                ("installed:first.txt" | "installed:second.txt" | "before-ref",
                    [Recovery::Manual { directory, .. }]) => Some(directory.clone()),
                _ => panic!("{stop}: {outcome:?}"),
            };
            if let Some(archive) = archive {
                let saved = archive_manifest(&archive);
                let journal = &saved["journal"];
                assert_eq!(journal["action"].as_str(), Some(manifest.action.as_str()));
                assert_eq!(journal["base"].as_str(), Some(manifest.base.as_str()));
                assert_eq!(journal["commit"].as_str(), manifest.commit.as_deref());
                assert_eq!(journal["tree"].as_str(), manifest.tree.as_deref());
                for path in ["first.txt", "second.txt"] {
                    assert_eq!(std::fs::read(archived_label(&archive, "old", b"old\n")).unwrap(), b"old\n");
                    assert_eq!(std::fs::read(archived_label(&archive, "new", b"new\n")).unwrap(), b"new\n");
                    assert!(saved["files"].as_array().unwrap().iter().any(|file| {
                        file["path"] == path && file["label"] == "old" && file["sha256"] == sha256(b"old\n")
                    }));
                    assert!(saved["files"].as_array().unwrap().iter().any(|file| {
                        file["path"] == path && file["label"] == "new" && file["sha256"] == sha256(b"new\n")
                    }));
                }
            } else {
                assert_eq!(git.parents(&tip).unwrap(), [base]);
            }
            assert_eq!(std::fs::read_dir(&active_dir).unwrap().count(), 0);
            assert_eq!(git.resolve("HEAD").unwrap(), tip);
            assert_eq!(git.text(&["write-tree"]).unwrap(), index);
            assert_eq!(std::fs::read(root.join("first.txt")).unwrap(), first);
            assert_eq!(std::fs::read(root.join("second.txt")).unwrap(), second);
            assert!(recover(&git).unwrap().is_empty());
        }
    }

    #[cfg(not(unix))]
    fn verify_unverifiable_marker_then_remove_fixture(git: &Git, marker: &Path) {
        let before = std::fs::read(marker).unwrap();
        assert!(matches!(recover(git), Err(ActionError::Lock(LockError::Busy { .. }))));
        assert_eq!(std::fs::read(marker).unwrap(), before);
        // This is a test-owned marker and the writer process was already joined.
        std::fs::remove_file(marker).unwrap();
    }

    #[test]
    fn task_ref_writes_refuse_an_active_journal_even_without_a_writer_marker() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        std::fs::write(git.private("journal").unwrap().join("undisposed.json"), b"{}").unwrap();
        let reference = "refs/heads/task/probe";
        let result = commit_on_ref(&git, reference, Some(&base), &[("probe.txt".into(), Some(b"probe\n".to_vec()))], "probe", true);
        assert!(matches!(result, Err(ActionError::Git(GitError::InterruptedAction(_)))));
        assert!(git.ref_target(reference).unwrap().is_none());
    }

    #[test]
    #[ignore = "launched and joined by recovery_preserves_actual_interrupted_install_and_publication"]
    fn interrupt_writer_child() {
        let path = std::env::var_os("INTCAD_TEST_ACTION_ROOT").unwrap();
        let git = Git::open(Path::new(&path)).unwrap();
        Writer::begin(&git).unwrap().commit("interrupted save", &[
            ("first.txt".into(), Some(b"new\n".to_vec())),
            ("second.txt".into(), Some(b"new\n".to_vec())),
        ]).unwrap();
    }

    #[test]
    fn recovery_only_cleans_a_published_action_when_its_checkout_matches() {
        for state in ["consistent", "edited-file", "edited-index", "detached", "assume-unchanged", "skip-worktree", "filter"] {
            let root = crate::work_items::test_support::scratch_repo();
            let git = Git::open(&root).unwrap();
            std::fs::write(root.join("new.txt"), b"original\n").unwrap();
            std::fs::write(root.join("unrelated.txt"), b"untouched\n").unwrap();
            std::fs::write(root.join(".gitattributes"), b"unrelated.txt filter=evidence\n").unwrap();
            git.text(&["add", "--", "new.txt", "unrelated.txt", ".gitattributes"]).unwrap();
            git.text(&["commit", "-qm", "prepare files"]).unwrap();
            let base = git.resolve("HEAD").unwrap();
            let mut writer = Writer::begin(&git).unwrap();
            let result = writer.commit("save", &[("new.txt".into(), Some(b"saved\n".to_vec()))]).unwrap();
            drop(writer);
            let action = "interrupted-after-publication";
            let staging = git.private(&format!("staging/{action}")).unwrap();
            let backups = git.private(&format!("backups/{action}")).unwrap();
            write_synced(&staging.join("new.txt"), b"saved\n").unwrap();
            write_synced(&backups.join("new.txt"), b"original\n").unwrap();
            let path = git.private("journal").unwrap().join(format!("{action}.json"));
            write_json(&path, &Journal {
                kind: JournalKind::Install,
                action: action.into(), branch: "main".into(), base,
                commit: Some(result.commit.clone()), tree: Some(result.tree),
                paths: vec![JournalPath { path: "new.txt".into(), new_sha256: sha256(b"saved\n"),
                    old_sha256: Some(sha256(b"original\n")), old_exists: true,
                    old_symlink: false, new_symlink: false,
                    object: None, old_object: None, old_mode: None }],
                import_refs: None, publication: None, started_unix_nanos: 0,
            }).unwrap();
            match state {
                "edited-file" => std::fs::write(root.join("new.txt"), b"external\n").unwrap(),
                "edited-index" => {
                    std::fs::write(root.join("other.txt"), b"staged\n").unwrap();
                    git.text(&["add", "--", "other.txt"]).unwrap();
                }
                "detached" => { git.text(&["checkout", "--detach", &result.commit]).unwrap(); }
                "assume-unchanged" | "skip-worktree" => {
                    git.text(&["update-index", &format!("--{state}"), "unrelated.txt"]).unwrap();
                    std::fs::write(root.join("unrelated.txt"), b"external change\n").unwrap();
                }
                "filter" => {
                    git.text(&["config", "filter.evidence.clean", "echo ran > ran-filter; cat"]).unwrap();
                    std::fs::write(root.join("unrelated.txt"), b"changed for filter\n").unwrap();
                }
                _ => {}
            };
            let index = git.text(&["write-tree"]).unwrap();
            let file = std::fs::read(root.join("new.txt")).unwrap();
            let outcome = recover(&git).unwrap();
            if state == "consistent" {
                assert!(matches!(outcome.as_slice(), [Recovery::Cleaned(_)]), "{outcome:?}");
            } else {
                let [Recovery::Manual { directory, .. }] = outcome.as_slice() else { panic!("{state}: {outcome:?}") };
                assert_eq!(std::fs::read(archived_label(directory, "new", b"saved\n")).unwrap(), b"saved\n");
                assert_eq!(std::fs::read(archived_label(directory, "old", b"original\n")).unwrap(), b"original\n");
            }
            assert!(!path.exists());
            assert_eq!(git.text(&["symbolic-ref", "--quiet", "HEAD"]).is_err(), state == "detached");
            assert!(!root.join("ran-filter").exists());
            assert_eq!(git.resolve("HEAD").unwrap(), result.commit);
            assert_eq!(git.text(&["write-tree"]).unwrap(), index);
            assert_eq!(std::fs::read(root.join("new.txt")).unwrap(), file);
        }
    }

    #[test]
    fn staged_tree_verification_refuses_an_unselected_index_entry() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let writer = Writer::begin(&git).unwrap();
        let changes = [("selected.txt".into(), Some(b"selected\n".to_vec()))];
        let mut staged = changes.to_vec();
        staged.push(("unrelated.txt".into(), Some(b"external staged change\n".to_vec())));
        let tree = git.tree_from(Some(writer.base()), &staged).unwrap();
        let commit = git.commit_object(&tree, &[writer.base().into()], "candidate\n").unwrap();

        assert!(matches!(writer.verify(&commit, &changes), Err(ActionError::Verification(_))));
        drop(writer);
    }

    #[test]
    fn checked_out_publication_renames_or_deletes_a_design_with_its_editor_artifacts() {
        for (label, changes) in [
            ("rename", vec![
                ("Box.sc".into(), None),
                ("Frame.sc".into(), Some(b"design\n".to_vec())),
            ]),
            ("delete", vec![("Box.sc".into(), None)]),
        ] {
            let root = crate::work_items::test_support::scratch_repo();
            std::fs::write(root.join("Box.sc"), b"design\n").unwrap();
            let git = Git::open(&root).unwrap();
            git.text(&["add", "Box.sc"]).unwrap();
            git.text(&["commit", "-qm", "design"]).unwrap();
            let base = git.resolve("HEAD").unwrap();
            let tree = git.tree_from(Some(&base), &changes).unwrap();
            let commit = git.commit_object(&tree, &[base.clone()], label).unwrap();
            std::fs::write(root.join(".~Box.sc.lock"), b"editor lock").unwrap();
            std::fs::write(root.join("Box.sc.bak"), b"editor backup").unwrap();

            publish_checked_out(&git, &RefUpdate {
                name: "refs/heads/main".into(), old: base.clone(), new: commit.clone(),
            }, &[]).unwrap();

            assert_eq!(git.resolve("HEAD").unwrap(), commit, "{label}");
            assert_eq!(git.text(&["write-tree"]).unwrap(), tree, "{label}");
            assert!(!root.join("Box.sc").exists(), "{label}: the old design is gone");
            assert_eq!(root.join("Frame.sc").is_file(), label == "rename", "{label}: new design state");
            assert_eq!(std::fs::read(root.join(".~Box.sc.lock")).unwrap(), b"editor lock");
            assert_eq!(std::fs::read(root.join("Box.sc.bak")).unwrap(), b"editor backup");
            let status = git.status().unwrap();
            assert_eq!(status.len(), 2, "{label}: {status:?}");
            assert!(status.iter().all(|entry| entry.code == "??"
                && matches!(entry.path.as_str(), ".~Box.sc.lock" | "Box.sc.bak")), "{label}: {status:?}");
            assert!(recover(&git).unwrap().is_empty());
        }
    }

    #[test]
    fn checked_out_publication_recovery_ignores_editor_artifacts_whose_design_was_in_the_base() {
        for label in ["rename", "delete"] {
            for stop in ["publication-journal", "publication-ref"] {
                let root = crate::work_items::test_support::scratch_repo();
                std::fs::write(root.join("Box.sc"), b"design\n").unwrap();
                let git = Git::open(&root).unwrap();
                git.text(&["add", "Box.sc"]).unwrap();
                git.text(&["commit", "-qm", "design"]).unwrap();
                let base = git.resolve("HEAD").unwrap();
                let changes = if label == "rename" {
                    vec![("Box.sc".into(), None), ("Frame.sc".into(), Some(b"design\n".to_vec()))]
                } else {
                    vec![("Box.sc".into(), None)]
                };
                let tree = git.tree_from(Some(&base), &changes).unwrap();
                let commit = git.commit_object(&tree, &[base.clone()], label).unwrap();
                std::fs::write(root.join(".~Box.sc.lock"), b"editor lock").unwrap();
                std::fs::write(root.join("Box.sc.bak"), b"editor backup").unwrap();

                let status = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--ignored", "--exact", "work_items::action::tests::interrupt_publication_candidate_child"])
                    .env("INTCAD_TEST_ACTION_ROOT", &root)
                    .env("INTCAD_TEST_ACTION_STOP", stop)
                    .env("INTCAD_TEST_PUBLICATION_REF", "refs/heads/main")
                    .env("INTCAD_TEST_PUBLICATION_BASE", &base)
                    .env("INTCAD_TEST_PUBLICATION_REVISION", &commit)
                    .status().unwrap();
                assert_eq!(status.code(), Some(77), "{label}/{stop}");

                assert_eq!(git.resolve("HEAD").unwrap() == commit, stop == "publication-ref", "{label}/{stop}: ref");
                assert_eq!(root.join("Box.sc").is_file(), stop == "publication-journal", "{label}/{stop}: design removed");
                assert_eq!(root.join("Frame.sc").is_file(), stop == "publication-ref" && label == "rename",
                    "{label}/{stop}: renamed design");
                let outcomes = recover(&git).unwrap();
                match stop {
                    "publication-ref" => assert!(matches!(outcomes.as_slice(), [Recovery::PublicationCompleted { .. }]), "{label}/{stop}: {outcomes:?}"),
                    _ => assert!(matches!(outcomes.as_slice(), [Recovery::OriginalIntact { .. }]), "{label}/{stop}: {outcomes:?}"),
                }
                assert_eq!(std::fs::read(root.join(".~Box.sc.lock")).unwrap(), b"editor lock");
                assert_eq!(std::fs::read(root.join("Box.sc.bak")).unwrap(), b"editor backup");
                let remaining = git.status().unwrap();
                assert_eq!(remaining.len(), 2, "{label}/{stop}: {remaining:?}");
                assert!(remaining.iter().all(|entry| entry.code == "??"), "{label}/{stop}: {remaining:?}");
            }
        }
    }

    #[test]
    #[ignore = "launched by checked_out_publication_recovery_ignores_editor_artifacts_whose_design_was_in_the_base"]
    fn interrupt_publication_candidate_child() {
        let root = PathBuf::from(std::env::var_os("INTCAD_TEST_ACTION_ROOT").unwrap());
        let git = Git::open(&root).unwrap();
        let _lock = Lock::acquire(&git).unwrap();
        publish_checked_out(&git, &RefUpdate {
            name: std::env::var("INTCAD_TEST_PUBLICATION_REF").unwrap(),
            new: std::env::var("INTCAD_TEST_PUBLICATION_REVISION").unwrap(),
            old: std::env::var("INTCAD_TEST_PUBLICATION_BASE").unwrap(),
        }, &[]).unwrap();
    }

    #[test]
    fn checked_out_publication_admission_ignores_the_desktop_editors_own_local_artifacts() {
        let root = crate::work_items::test_support::scratch_repo();
        std::fs::write(root.join("Bracket.sc"), b"design bytes").unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "Bracket.sc"]).unwrap();
        git.text(&["commit", "-qm", "design"]).unwrap();
        let head = git.resolve("HEAD").unwrap();

        std::fs::write(root.join(".~Bracket.sc.lock"), b"desktop editor lock").unwrap();
        std::fs::write(root.join("Bracket.sc.bak"), b"desktop editor backup").unwrap();
        require_publication_base(&git, "refs/heads/main", &head).unwrap();

        std::fs::write(root.join("unrelated.txt"), b"unrelated").unwrap();
        assert!(matches!(
            require_publication_base(&git, "refs/heads/main", &head),
            Err(ActionError::OtherChanges(_))
        ), "an untracked note is not a saved change Record now can record");
        std::fs::remove_file(root.join("unrelated.txt")).unwrap();

        std::fs::write(root.join("Bracket.sc"), b"modified design").unwrap();
        assert!(matches!(
            require_publication_base(&git, "refs/heads/main", &head),
            Err(ActionError::Dirty(_))
        ), "a tracked design change must still block");
        git.text(&["checkout", "--", "Bracket.sc"]).unwrap();

        std::fs::write(root.join(".~other.lock"), b"no sibling design").unwrap();
        assert!(matches!(
            require_publication_base(&git, "refs/heads/main", &head),
            Err(ActionError::OtherChanges(_))
        ), "a lock without a sibling design must still block");
    }

    #[test]
    fn unrecorded_changes_lists_only_tracked_regular_file_modifications() {
        let (_parent, root, design) = scratch_project("unrecorded-narrow");
        let git = Git::open(&root).unwrap();
        std::fs::write(root.join("tracked.json"), b"{\"version\":1}\n").unwrap();
        git.text(&["add", "--", "tracked.json"]).unwrap();
        git.text(&["commit", "-qm", "tracked json"]).unwrap();

        std::fs::write(&design, b"box edited\n").unwrap();
        std::fs::write(root.join("tracked.json"), b"{\"version\":2}\n").unwrap();
        std::fs::write(root.join("notes.json"), b"{\"note\":\"local only\"}\n").unwrap();
        std::fs::write(root.join("credentials.json"), b"{\"token\":\"not for git\"}\n").unwrap();
        std::fs::write(root.join("Staged.sc"), b"staged but unsaved\n").unwrap();
        git.text(&["add", "--", "Staged.sc"]).unwrap();
        std::fs::create_dir_all(root.join(".intcad/cache")).unwrap();
        std::fs::write(root.join(".intcad/cache/data.json"), b"cache one\n").unwrap();
        git.text(&["add", "-f", "--", ".intcad/cache/data.json"]).unwrap();
        git.text(&["commit", "-qm", "cache fixture"]).unwrap();
        std::fs::write(root.join(".intcad/cache/data.json"), b"cache two\n").unwrap();

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("Box.sc", root.join("Link.json")).unwrap();
            git.text(&["add", "--", "Link.json"]).unwrap();
            git.text(&["commit", "-qm", "link fixture"]).unwrap();
            std::fs::remove_file(root.join("Link.json")).unwrap();
            std::os::unix::fs::symlink("Staged.sc", root.join("Link.json")).unwrap();
        }

        assert_eq!(
            unrecorded_changes(&git),
            vec!["Box.sc".to_string()],
            "only a native design extension is offered; a tracked JSON file is not"
        );
        for path in ["notes.json", "credentials.json", "tracked.json", "Staged.sc", ".intcad/cache/data.json"] {
            let outcome = record_current(&git, &[path.to_string()]);
            let RecordOutcome::NotRecorded { retryable, .. } = &outcome else { panic!("{path}: {outcome:?}") };
            assert!(!retryable, "{path}: {outcome:?}");
        }
        #[cfg(unix)]
        assert!(!unrecorded_changes(&git).contains(&"Link.json".to_string()));
        let notes_blob = git.hash_blob(b"{\"note\":\"local only\"}\n").unwrap();
        assert_eq!(git.object_kind(&notes_blob).unwrap(), None, "an untracked note's bytes are never hashed into the object database");

        let outcome = record_current(&git, &["Box.sc".to_string()]);
        let RecordOutcome::Recorded { commit, .. } = &outcome else { panic!("{outcome:?}") };
        assert_eq!(git.blob(commit, "Box.sc").unwrap().unwrap(), b"box edited\n");
        assert!(unrecorded_changes(&git).is_empty());
    }

    #[test]
    fn unrecorded_changes_does_not_list_a_tracked_submodule() {
        let (parent, root, design) = scratch_project("unrecorded-submodule");
        let git = Git::open(&root).unwrap();
        let subrepo = parent.join("subrepo");
        std::fs::create_dir_all(&subrepo).unwrap();
        for args in [
            &["init", "-q", "-b", "main", "."][..],
            &["config", "user.name", "IntCAD Test"],
            &["config", "user.email", "test@example.invalid"],
            &["config", "gc.auto", "0"],
            &["config", "maintenance.auto", "false"],
        ] {
            let output = std::process::Command::new("git").current_dir(&subrepo).args(args).output().unwrap();
            assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
        }
        std::fs::write(subrepo.join("part.txt"), b"submodule content\n").unwrap();
        let output = std::process::Command::new("git").current_dir(&subrepo).args(["add", "part.txt"]).output().unwrap();
        assert!(output.status.success());
        let output = std::process::Command::new("git").current_dir(&subrepo).args(["commit", "-qm", "sub one"]).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        git.text(&["-c", "protocol.file.allow=always", "submodule", "add", "-q", subrepo.to_str().unwrap(), "sub"]).unwrap();
        git.text(&["commit", "-qm", "submodule fixture"]).unwrap();
        std::fs::write(root.join("sub/second.txt"), b"submodule change\n").unwrap();
        git.text(&["-C", "sub", "-c", "user.name=IntCAD Test", "-c", "user.email=test@example.invalid", "add", "second.txt"]).unwrap();
        git.text(&["-C", "sub", "-c", "user.name=IntCAD Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "sub two"]).unwrap();
        assert!(git.status().unwrap().iter().any(|entry| entry.path == "sub" && entry.code == " M"), "the submodule is dirty");
        std::fs::write(&design, b"design edited beside a submodule\n").unwrap();

        assert_eq!(unrecorded_changes(&git), vec!["Box.sc".to_string()], "a gitlink is not a regular project file");
        let refused = record_current(&git, &["sub".to_string()]);
        assert!(matches!(refused, RecordOutcome::NotRecorded { .. }), "{refused:?}");
    }

    #[cfg(unix)]
    #[test]
    fn adoption_refuses_a_symlink_before_writing_its_target_blob() {
        let (parent, root, _) = scratch_project("adopt-symlink");
        let git = Git::open(&root).unwrap();
        let target = parent.join("outside-target.sc");
        let target_bytes = b"secret bytes that must not become an object\n";
        std::fs::write(&target, target_bytes).unwrap();
        std::os::unix::fs::symlink(&target, root.join("secrets.json")).unwrap();
        let target_blob = git.hash_blob(target_bytes).unwrap();
        assert_eq!(git.object_kind(&target_blob).unwrap(), None);

        let error = snapshot_saved(&root.join("secrets.json")).unwrap_err().to_string();
        assert!(error.contains("regular") || error.contains("cannot be recorded"), "{error}");
        assert_eq!(git.object_kind(&target_blob).unwrap(), None, "snapshot_saved wrote a symlink target");

        let forged = SavedSnapshot {
            root: std::fs::canonicalize(&root).unwrap(),
            path: "secrets.json".into(),
            blob: target_blob.clone(),
            base_commit: git.resolve("HEAD").unwrap(),
            branch_ref: "refs/heads/main".into(),
        };
        let outcome = record_saved(&git, &forged, "Save secrets");
        let RecordOutcome::NotRecorded { retryable, .. } = &outcome else { panic!("{outcome:?}") };
        assert!(!retryable, "a symlink is not a retryable state");
        let current = record_current(&git, &["secrets.json".to_string()]);
        assert!(matches!(current, RecordOutcome::NotRecorded { .. }), "{current:?}");
        assert_eq!(git.object_kind(&target_blob).unwrap(), None, "a read path wrote the symlink target's bytes");
        assert_eq!(git.resolve("HEAD").unwrap(), forged.base_commit);
    }

    #[cfg(unix)]
    #[test]
    fn adoption_refuses_a_fifo_without_blocking_under_the_lock() {
        let (_parent, root, _) = scratch_project("adopt-fifo");
        let status = std::process::Command::new("mkfifo")
            .arg(root.join("pipe.sc"))
            .status()
            .expect("mkfifo runs");
        assert!(status.success());
        let git = Git::open(&root).unwrap();
        let snapshot = SavedSnapshot {
            root: std::fs::canonicalize(&root).unwrap(),
            path: "pipe.sc".into(),
            blob: git.hash_blob(b"never read").unwrap(),
            base_commit: git.resolve("HEAD").unwrap(),
            branch_ref: "refs/heads/main".into(),
        };
        let root_in_thread = root.clone();
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let git = Git::open(&root_in_thread).unwrap();
            let _ = send.send(record_saved(&git, &snapshot, "Save pipe"));
        });
        let outcome = receive
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("a FIFO must be refused without blocking the record path");
        assert!(matches!(outcome, RecordOutcome::NotRecorded { .. }), "{outcome:?}");
    }

    #[test]
    fn adoption_recovery_archives_saved_bytes_when_the_worktree_holds_another_version() {
        let (_parent, root, design) = scratch_project("adopt-crash-external");
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        std::fs::write(&design, b"saved B\n").unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::action::tests::adoption_interrupt_child"])
            .env("INTCAD_TEST_ADOPTION_ROOT", &root)
            .env("INTCAD_TEST_ADOPTION_DESIGN", &design)
            .env("INTCAD_TEST_ACTION_STOP", "adoption-journal")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(77));
        std::fs::write(&design, b"external C\n").unwrap();

        let outcomes = recover(&git).unwrap();
        let [Recovery::Manual { action, directory }] = outcomes.as_slice() else {
            panic!("{outcomes:?}")
        };
        assert!(!action.is_empty());
        assert_eq!(std::fs::read(archived_saved(directory, b"saved B\n")).unwrap(), b"saved B\n");
        let manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(directory.join("action.json")).unwrap()).unwrap();
        assert!(
            manifest["files"].as_array().unwrap().iter().any(|file| {
                file["path"] == "Box.sc"
                    && file["sha256"] == sha256(b"saved B\n")
                    && file["mode"].is_string()
                    && file["kind"].is_string()
            }),
            "the archive manifest maps the path to its flat digest: {manifest}"
        );
        assert!(!git.private("journal").unwrap().join(format!("{action}.json")).exists());
        assert_eq!(std::fs::read(&design).unwrap(), b"external C\n");
        assert_eq!(git.resolve("HEAD").unwrap(), base);
        assert_eq!(git.text(&["write-tree"]).unwrap(), git.commit_tree(&base).unwrap());
    }

    #[test]
    fn snapshot_requires_a_committed_work_items_baseline() {
        let parent = crate::work_items::test_support::Temp::new("snapshot-baseline");
        let created = crate::project::create(&parent, "project", "Box").unwrap();
        let root = created.project.root().to_path_buf();
        let design = created.design.clone();
        let run = |args: &[&str]| {
            let output = std::process::Command::new("git")
                .current_dir(&root)
                .args(args)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("HOME", &root)
                .env("LC_ALL", "C")
                .output()
                .unwrap();
            assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
        };
        run(&["init", "-q", "-b", "main", "."]);
        run(&["config", "user.name", "IntCAD Test"]);
        run(&["config", "user.email", "test@example.invalid"]);
        run(&["config", "gc.auto", "0"]);
        run(&["config", "maintenance.auto", "false"]);
        std::fs::write(root.join("README.md"), b"prior history\n").unwrap();
        run(&["add", "README.md"]);
        run(&["commit", "-qm", "README only"]);
        std::fs::write(&design, b"saved design\n").unwrap();

        assert!(snapshot_saved(&design).unwrap().is_none(), "project files are not committed yet");
        run(&["add", "--all"]);
        run(&["commit", "-qm", "project files"]);
        assert!(snapshot_saved(&design).unwrap().is_some(), "the Work Items baseline now exists");
    }

    #[test]
    fn snapshot_refuses_a_tracked_json_that_is_not_a_native_design() {
        let (_parent, root, _) = scratch_project("tracked-json-not-design");
        let git = Git::open(&root).unwrap();
        let path = root.join("credentials.json");
        std::fs::write(&path, br#"{"token":"not a design"}"#).unwrap();
        git.text(&["add", "--", "credentials.json"]).unwrap();
        git.text(&["commit", "-qm", "credentials"]).unwrap();
        std::fs::write(&path, br#"{"token":"rotated"}"#).unwrap();
        assert!(snapshot_saved(&path).unwrap().is_none(), "a tracked arbitrary JSON is not a design");
    }

    #[cfg(unix)]
    #[test]
    fn third_editor_storage_refuses_symlinked_private_directories() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let private = git.git_dir().join("intcad-work-items");
        let outside = crate::work_items::test_support::Temp::new("editor-state-outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, &private).unwrap();
        let error = super::super::panel_third::editor_storage(&git, "owner").unwrap_err();
        assert!(error.contains("symlink") || error.contains("reparse"), "{error}");
        assert!(std::fs::read_dir(&outside).unwrap().next().is_none());
        std::fs::remove_file(&private).unwrap();

        std::fs::create_dir(&private).unwrap();
        std::os::unix::fs::symlink(&outside, private.join("editor-state")).unwrap();
        let error = super::super::panel_third::editor_storage(&git, "owner").unwrap_err();
        assert!(error.contains("symlink") || error.contains("reparse"), "{error}");
        assert!(std::fs::read_dir(&outside).unwrap().next().is_none());
    }

    #[test]
    fn windows_unsafe_names_and_other_unsafe_path_components_are_refused() {
        for path in [
            "",
            "/absolute",
            "C:/x",
            "a/C:/x",
            "\\\\server\\share",
            "a\\b",
            "a//b",
            "a/../b",
            "a/./b",
            ".. /x",
            ". /x",
            ".git.",
            "...",
            ".git",
            "a/.GIT/b",
            "NUL.sc",
            "con/x",
            "COM9.txt",
            "lpt0",
            "CONIN$",
            "CONOUT$.txt",
            "CLOCK$",
            "COM¹.sc",
            "LPT²",
            "a/",
            "a/\u{1}b",
            "a:b.sc",
            "a<b.sc",
            "a>b.sc",
            "a\"b.sc",
            "a|b.sc",
            "a?b.sc",
            "a*b.sc",
            "GIT~1/config",
        ] {
            assert!(safe_path(path).is_err(), "{path:?} must be refused");
        }
        for path in ["Box.sc", "designs/Part 1.sc", ".intcad/project.toml", "a/..b/c"] {
            assert!(safe_path(path).is_ok(), "{path:?} must be accepted");
        }
        assert!(safe_path(&format!("{}Box.sc", "x/".repeat(32))).is_err());
        assert!(safe_path(&"x".repeat(1025)).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn windows_unsafe_name_is_saved_but_cannot_enter_history() {
        let (_owner, root, design) = scratch_project("nonportable-design-name");
        let git = Git::open(&root).unwrap();
        let saved = root.join("a:b.sc");
        let bytes = std::fs::read(design).unwrap();
        std::fs::write(&saved, &bytes).unwrap();
        without_checkout_writes(&git, || {
            assert!(matches!(snapshot_saved(&saved), Err(ActionError::Path(path)) if path == "a:b.sc"));
        });
        assert_eq!(std::fs::read(&saved).unwrap(), bytes);

        git.text(&["update-ref", "-d", "refs/heads/main"]).unwrap();
        git.text_without_hooks(&["read-tree", "--empty"]).unwrap();
        std::fs::write(root.join("a?b.sc"), bytes).unwrap();
        assert!(matches!(
            crate::work_items::WorkItems::plan_init_with_paths(&root, &["a?b.sc".into()]),
            Err(crate::work_items::StoreError::Action(ActionError::Path(path))) if path == "a?b.sc"
        ));
    }

    #[test]
    fn record_saved_rechecks_that_the_path_is_a_design_file() {
        let (_parent, root, _) = scratch_project("adopt-not-design");
        let git = Git::open(&root).unwrap();
        std::fs::write(root.join(".intcad/project.toml"), b"schema_version = 1\nid = \"x\"\nname = \"edited\"\n").unwrap();
        let snapshot = SavedSnapshot {
            root: std::fs::canonicalize(&root).unwrap(),
            path: ".intcad/project.toml".into(),
            blob: git.hash_blob(b"schema_version = 1\nid = \"x\"\nname = \"edited\"\n").unwrap(),
            base_commit: git.resolve("HEAD").unwrap(),
            branch_ref: "refs/heads/main".into(),
        };
        let outcome = record_saved(&git, &snapshot, "Save project file");
        let RecordOutcome::NotRecorded { reason, retryable, .. } = &outcome else { panic!("{outcome:?}") };
        assert!(!retryable);
        assert!(reason.contains("design"), "{reason}");
    }

    fn record_item_checkout(label: &str) -> (crate::work_items::test_support::Temp, PathBuf, super::super::WorkItems, super::super::Created) {
        let (parent, root, design) = scratch_project(label);
        let store = super::super::WorkItems::open(&root).unwrap();
        let item = store.create_as(&test_actor(), super::super::CreateDraft {
            kind: "goal".into(), title: "Keep the item readable".into(), ..Default::default()
        }).unwrap();
        store.comment(&item.item.id, &test_actor(), "Keep this event", None).unwrap();
        store.git().text(&["switch", item.branch.strip_prefix("refs/heads/").unwrap()]).unwrap();
        (parent, design, store, item)
    }

    #[test]
    fn record_snapshot_skips_designs_in_item_events() {
        let (_parent, design, store, item) = record_item_checkout("reserved-snapshot");
        let git = store.git();
        let dir = super::super::Item::event_dir(&item.item.id);
        let path = git.root().join(dir).join("Wrong.sc");
        std::fs::copy(design, &path).unwrap();
        assert!(snapshot_saved(&path).unwrap().is_none(), "took a save snapshot in an item event directory");
        assert_eq!(store.events(&item.item.id).unwrap().len(), 1);
    }

    #[test]
    fn record_saved_refuses_a_snapshot_in_item_events() {
        let (_parent, design, store, item) = record_item_checkout("reserved-record");
        let git = store.git();
        let path = format!("{}/Wrong.sc", super::super::Item::event_dir(&item.item.id));
        std::fs::copy(&design, git.root().join(&path)).unwrap();
        let refs = || git.text(&["for-each-ref", "--format=%(refname) %(objectname)"]).unwrap();
        let before = refs();
        let events = store.events(&item.item.id).unwrap();
        let snapshot = SavedSnapshot {
            root: git.root().to_path_buf(),
            path,
            blob: git.hash_blob(&std::fs::read(design).unwrap()).unwrap(),
            base_commit: git.resolve("HEAD").unwrap(),
            branch_ref: item.branch,
        };
        let outcome = record_saved(git, &snapshot, "Save reserved design");
        assert!(matches!(outcome, RecordOutcome::NotRecorded {
            published: false, situation: super::super::Situation::NotRecorded, retryable: false, ..
        }), "{outcome:?}");
        assert_eq!(refs(), before);
        assert_eq!(store.events(&item.item.id).unwrap(), events);
    }

    #[test]
    fn record_current_refuses_a_tracked_design_in_item_data() {
        let (_parent, design, store, item) = record_item_checkout("reserved-current");
        let git = store.git();
        let path = super::super::Item::path(&item.item.id).replace(super::super::format::ITEM_FILE, "Old.sc");
        std::fs::copy(design, git.root().join(&path)).unwrap();
        git.text(&["add", "--", &path]).unwrap();
        git.text(&["commit", "-qm", "Pre-existing design alongside item definition"]).unwrap();
        std::fs::write(git.root().join(&path), b"edited tracked design").unwrap();
        let refs = || git.text(&["for-each-ref", "--format=%(refname) %(objectname)"]).unwrap();
        let before = refs();
        let events = store.events(&item.item.id).unwrap();
        let outcome = record_current(git, std::slice::from_ref(&path));
        assert!(matches!(outcome, RecordOutcome::NotRecorded {
            published: false, situation: super::super::Situation::NotRecorded, retryable: false, ..
        }), "{outcome:?}");
        assert!(!unrecorded_changes(git).contains(&path));
        assert_eq!(refs(), before);
        assert_eq!(store.events(&item.item.id).unwrap(), events);
    }

    #[test]
    fn index_path_spelling_normalization_only_folds_when_ignorecase_is_true() {
        // A case-sensitive repository keeps the selected spelling: these are different files.
        assert_eq!(
            unique_index_spelling("box.sc", ["Box.sc", "Frame.sc"].into_iter(), false),
            None
        );
        assert_eq!(
            unique_index_spelling("Box.sc", ["Box.sc", "Frame.sc"].into_iter(), false),
            Some("Box.sc".to_string()),
            "an exact match always wins"
        );
        // A case-insensitive repository (Windows) maps a unique folded spelling back to the index.
        assert_eq!(
            unique_index_spelling("box.sc", ["Box.sc", "Frame.sc"].into_iter(), true),
            Some("Box.sc".to_string())
        );
        assert_eq!(
            unique_index_spelling("BOX.SC", ["Box.sc", "box.sc"].into_iter(), true),
            None,
            "two spellings are ambiguous"
        );
        assert_eq!(unique_index_spelling("notes.json", ["Box.sc"].into_iter(), true), None);
        // Documented shape for a real Windows run; no Windows host is available here.
        assert_eq!(
            unique_index_spelling("BOX.SC", std::iter::once("Box.sc"), true),
            Some("Box.sc".to_string())
        );
    }

    #[cfg(unix)]
    #[test]
    fn adoption_refuses_configured_git_hooks_without_running_them() {
        use std::os::unix::fs::PermissionsExt;
        let (_parent, root, design) = scratch_project("adopt-hook-local");
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let hook = git.git_dir().join("hooks/post-index-change");
        std::fs::write(&hook, b"#!/bin/sh\nprintf ran > ran-post-index-change\n").unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(&design, b"hooked save\n").unwrap();
        let snapshot = snapshot_saved(&design).unwrap().unwrap();
        let outcome = record_saved(&git, &snapshot, "Save hooked");
        let RecordOutcome::NotRecorded { reason, retryable, .. } = &outcome else { panic!("{outcome:?}") };
        assert!(!retryable);
        assert!(reason.contains("hook"), "{reason}");
        assert!(!root.join("ran-post-index-change").exists(), "a configured hook ran");
        assert_eq!(git.resolve("HEAD").unwrap(), base);
        assert_eq!(git.text(&["write-tree"]).unwrap(), git.commit_tree(&base).unwrap());
        std::fs::remove_file(&hook).unwrap();

        // A global core.hooksPath is the person's own configuration: it does not refuse the
        // record, and the app's Git commands never run the hook.
        let (parent, root, design) = scratch_project("adopt-hook-global");
        let home = parent.join("home");
        let hooks = parent.join("global-hooks");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&hooks).unwrap();
        let hook = hooks.join("post-index-change");
        std::fs::write(&hook, b"#!/bin/sh\nprintf ran > ran-global-post-index-change\n").unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(home.join(".gitconfig"), format!("[core]\n\thooksPath = {}\n", hooks.display())).unwrap();
        std::fs::write(&design, b"globally hooked save\n").unwrap();
        let outcome_path = parent.join("hook-outcome.json");
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::action::tests::adoption_hook_child"])
            .env("INTCAD_TEST_ADOPTION_ROOT", &root)
            .env("INTCAD_TEST_ADOPTION_DESIGN", &design)
            .env("INTCAD_TEST_ADOPTION_OUTCOME", &outcome_path)
            .env("HOME", &home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("INTCAD_TEST_GIT_KEEP_GLOBAL", "1")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(0));
        let value: serde_json::Value = serde_json::from_slice(&std::fs::read(&outcome_path).unwrap()).unwrap();
        assert_eq!(value["status"], "recorded", "{value}");
        assert!(!root.join("ran-global-post-index-change").exists(), "a global hook ran");
    }

    #[test]
    #[ignore = "launched by adoption_refuses_configured_git_hooks_without_running_them"]
    fn adoption_hook_child() {
        let root = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_ROOT").unwrap());
        let design = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_DESIGN").unwrap());
        let outcome_path = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_OUTCOME").unwrap());
        let git = Git::open(&root).unwrap();
        let snapshot = snapshot_saved(&design).unwrap().expect("inside a usable project");
        let outcome = record_saved(&git, &snapshot, "Save");
        std::fs::write(&outcome_path, serde_json::to_vec(&outcome).unwrap()).unwrap();
    }

    #[test]
    fn adoption_reads_back_a_failed_ref_update() {
        for (point, hide_ref, landed) in [
            ("update-ref-before", false, false),
            ("update-ref-after", false, true),
            ("update-ref-after", true, true),
        ] {
            let (_parent, root, design) = scratch_project("adoption-ref-acknowledgment");
            let git = Git::open(&root).unwrap();
            let base = git.resolve("HEAD").unwrap();
            std::fs::write(&design, b"saved across the ref update\n").unwrap();
            let outcome_path = root.join(".git/outcome.json");
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child
                .args(["--ignored", "--exact", "work_items::action::tests::adoption_after_ref_child"])
                .env("INTCAD_TEST_ADOPTION_ROOT", &root)
                .env("INTCAD_TEST_ADOPTION_DESIGN", &design)
                .env("INTCAD_TEST_ADOPTION_OUTCOME", &outcome_path)
                .env("INTCAD_TEST_ACTION_FAIL", point);
            if hide_ref {
                child.env("INTCAD_TEST_HIDE_REF", "1");
            }
            assert!(child.status().unwrap().success());
            let value: serde_json::Value = serde_json::from_slice(&std::fs::read(outcome_path).unwrap()).unwrap();
            let head = git.resolve("HEAD").unwrap();
            assert_eq!(head != base, landed, "{point}");
            assert_eq!(std::fs::read(&design).unwrap(), b"saved across the ref update\n");
            assert_eq!(git.text(&["write-tree"]).unwrap(), git.commit_tree(&head).unwrap(), "{point}: {value}");
            if hide_ref {
                assert_eq!(value["published"], true, "{value}");
                assert_eq!(value["retryable"], false, "{value}");
                let (path, _) = only_adoption_journal(&git);
                assert!(matches!(recover(&git).unwrap().as_slice(), [Recovery::AdoptionRecorded { .. }]));
                assert!(!path.exists());
            } else if landed {
                assert_eq!(value["status"], "recorded", "{value}");
                assert_eq!(value["commit"], head);
            } else {
                assert_eq!(value["status"], "notRecorded", "{value}");
                assert_eq!(value["published"], false, "{value}");
                assert_eq!(value["retryable"], true, "{value}");
            }
            if landed {
                assert_eq!(git.parents(&head).unwrap(), [base]);
                assert_eq!(git.resolve("HEAD").unwrap(), head);
            }
            assert_eq!(std::fs::read_dir(git.private("journal").unwrap()).unwrap().count(), 0);
        }
    }

    #[test]
    fn adoption_keeps_the_index_and_journal_when_a_read_after_the_ref_update_fails() {
        let (parent, root, design) = scratch_project("adopt-ref-read-fail");
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        std::fs::write(&design, b"saved before the read failure\n").unwrap();
        let outcome_path = parent.join("outcome.json");
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::action::tests::adoption_after_ref_child"])
            .env("INTCAD_TEST_ADOPTION_ROOT", &root)
            .env("INTCAD_TEST_ADOPTION_DESIGN", &design)
            .env("INTCAD_TEST_ADOPTION_OUTCOME", &outcome_path)
            .env("INTCAD_TEST_ACTION_FAIL", "adoption-after-ref")
            .env("INTCAD_TEST_HIDE_REF", "1")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(0));
        let value: serde_json::Value = serde_json::from_slice(&std::fs::read(&outcome_path).unwrap()).unwrap();
        assert_eq!(value["status"], "notRecorded", "{value}");
        assert_eq!(value["published"], true, "a landed ref followed by a failed read is may-have-written: {value}");
        let (journal_path, journal) = only_adoption_journal(&git);
        let commit = journal.commit.clone().expect("the ref advanced before the injected failure");
        assert_eq!(git.resolve("HEAD").unwrap(), commit);
        assert_eq!(git.parents(&commit).unwrap(), [base]);
        assert_eq!(
            git.text(&["write-tree"]).unwrap(),
            journal.tree.clone().expect("the journal recorded the staged tree"),
            "a read failure after the ref update must not restore the index"
        );
        assert!(journal_path.exists(), "the journal must stay for recover");
        assert_eq!(std::fs::read(&design).unwrap(), b"saved before the read failure\n");
        let outcomes = recover(&git).unwrap();
        assert!(matches!(outcomes.as_slice(),
            [Recovery::AdoptionRecorded { commit: verified, .. }] if verified == &commit), "{outcomes:?}");
        assert!(!journal_path.exists());
        assert_eq!(git.resolve("HEAD").unwrap(), commit);
        assert_eq!(git.text(&["write-tree"]).unwrap(), git.commit_tree(&commit).unwrap());
    }

    #[test]
    #[ignore = "launched by adoption_keeps_the_index_and_journal_when_a_read_after_the_ref_update_fails"]
    fn adoption_after_ref_child() {
        let root = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_ROOT").unwrap());
        let design = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_DESIGN").unwrap());
        let outcome_path = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_OUTCOME").unwrap());
        let git = Git::open(&root).unwrap();
        let snapshot = snapshot_saved(&design).unwrap().expect("inside a usable project");
        let outcome = record_saved(&git, &snapshot, "Save");
        std::fs::write(&outcome_path, serde_json::to_vec(&outcome).unwrap()).unwrap();
    }

    #[test]
    fn adoption_reports_a_journal_that_could_not_be_removed() {
        let (parent, root, design) = scratch_project("adopt-journal-remove");
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        std::fs::write(&design, b"saved with a stuck journal\n").unwrap();
        let outcome_path = parent.join("outcome.json");
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::action::tests::adoption_journal_remove_child"])
            .env("INTCAD_TEST_ADOPTION_ROOT", &root)
            .env("INTCAD_TEST_ADOPTION_DESIGN", &design)
            .env("INTCAD_TEST_ADOPTION_OUTCOME", &outcome_path)
            .env("INTCAD_TEST_FAIL_JOURNAL_REMOVE", "1")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(0));
        let value: serde_json::Value = serde_json::from_slice(&std::fs::read(&outcome_path).unwrap()).unwrap();
        assert_eq!(value["status"], "recorded", "{value}");
        assert!(
            value.get("warning").and_then(serde_json::Value::as_str).is_some_and(|warning| warning.contains("journal")),
            "a commit whose journal stayed must not be reported as fully clean: {value}"
        );
        let commit = value["commit"].as_str().unwrap();
        assert_eq!(git.resolve("HEAD").unwrap(), commit);
        assert_eq!(git.parents(commit).unwrap(), [base]);
        let (journal_path, _) = only_adoption_journal(&git);
        assert!(journal_path.exists(), "the journal stayed for recovery");
        let outcomes = recover(&git).unwrap();
        assert!(matches!(outcomes.as_slice(),
            [Recovery::AdoptionRecorded { commit: verified, .. }] if verified == commit), "{outcomes:?}");
        assert!(recover(&git).unwrap().is_empty());
    }

    #[test]
    #[ignore = "launched by adoption_reports_a_journal_that_could_not_be_removed"]
    fn adoption_journal_remove_child() {
        let root = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_ROOT").unwrap());
        let design = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_DESIGN").unwrap());
        let outcome_path = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_OUTCOME").unwrap());
        let git = Git::open(&root).unwrap();
        let snapshot = snapshot_saved(&design).unwrap().expect("inside a usable project");
        let outcome = record_saved(&git, &snapshot, "Save");
        std::fs::write(&outcome_path, serde_json::to_vec(&outcome).unwrap()).unwrap();
    }

    #[test]
    #[ignore = "launched by adoption_refuses_configured_git_hooks_without_running_them"]
    fn adoption_late_index_hook_child() {
        let root = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_ROOT").unwrap());
        let design = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_DESIGN").unwrap());
        let outcome_path = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_OUTCOME").unwrap());
        let git = Git::open(&root).unwrap();
        let snapshot = snapshot_saved(&design).unwrap().expect("inside a usable project");
        let outcome = record_saved(&git, &snapshot, "Save");
        std::fs::write(&outcome_path, serde_json::to_vec(&outcome).unwrap()).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn adoption_index_writes_do_not_run_a_hook_installed_after_the_gate() {
        use std::os::unix::fs::PermissionsExt;
        let (parent, root, design) = scratch_project("adopt-late-hook");
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let hooks = parent.join("late-hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        let hook = hooks.join("post-index-change");
        std::fs::write(&hook, b"#!/bin/sh\nprintf ran > ran-late-post-index-change\n").unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(&design, b"late hook save\n").unwrap();
        let outcome_path = parent.join("late-outcome.json");
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::action::tests::adoption_late_index_hook_child"])
            .env("INTCAD_TEST_ADOPTION_ROOT", &root)
            .env("INTCAD_TEST_ADOPTION_DESIGN", &design)
            .env("INTCAD_TEST_ADOPTION_OUTCOME", &outcome_path)
            .env("INTCAD_TEST_LATE_INDEX_HOOK", &hooks)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(0));
        let value: serde_json::Value = serde_json::from_slice(&std::fs::read(&outcome_path).unwrap()).unwrap();
        assert_eq!(value["status"], "recorded", "{value}");
        assert!(!root.join("ran-late-post-index-change").exists(), "the adoption's index write ran a late hook");
        let commit = value["commit"].as_str().unwrap();
        assert_eq!(git.parents(commit).unwrap(), [base]);
        assert_eq!(git.blob(commit, "Box.sc").unwrap().unwrap(), b"late hook save\n");
    }

    /// Write an unfinished adoption journal and return its path.
    fn write_adoption_fixture(
        git: &Git, action: &str, path: &str, saved: &[u8],
    ) -> PathBuf {
        let base = git.resolve("HEAD").unwrap();
        let old = git.tree_entry(&base, path).unwrap();
        let object = git.write_blob(saved).unwrap();
        let journal = Journal {
            kind: JournalKind::Adoption,
            action: action.into(),
            branch: "main".into(),
            base,
            commit: None,
            tree: None,
            paths: vec![JournalPath {
                path: path.into(),
                new_sha256: sha256(saved),
                old_sha256: None,
                old_exists: old.is_some(),
                old_symlink: false,
                new_symlink: false,
                object: Some(object),
                old_object: old.as_ref().map(|(_, object)| object.clone()),
                old_mode: old.as_ref().map(|(mode, _)| mode.clone()),
            }],
            import_refs: None,
            publication: None,
            started_unix_nanos: 0,
        };
        let journal_path = git.private("journal").unwrap().join(format!("{action}.json"));
        write_json(&journal_path, &journal).unwrap();
        journal_path
    }

    fn crashed_adoption(git: &Git, root: &Path, design: &Path, stop: &str) -> (PathBuf, Journal) {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::action::tests::adoption_interrupt_child"])
            .env("INTCAD_TEST_ADOPTION_ROOT", root)
            .env("INTCAD_TEST_ADOPTION_DESIGN", design)
            .env("INTCAD_TEST_ACTION_STOP", stop)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(77));
        only_adoption_journal(git)
    }

    #[test]
    fn recovery_preserves_saved_bytes_when_the_worktree_was_reverted_to_the_baseline() {
        let (_parent, root, design) = scratch_project("recover-reverted");
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let baseline = git.blob(&base, "Box.sc").unwrap().unwrap();
        std::fs::write(&design, b"saved B before the crash\n").unwrap();
        let (_journal_path, journal) = crashed_adoption(&git, &root, &design, "adoption-journal");
        assert_eq!(journal.commit, None);
        git.text(&["checkout", "--", "Box.sc"]).unwrap();
        assert_eq!(std::fs::read(&design).unwrap(), baseline);

        let outcomes = recover(&git).unwrap();
        let [Recovery::Manual { action, directory }] = outcomes.as_slice() else {
            panic!("{outcomes:?}")
        };
        assert_eq!(std::fs::read(archived_saved(directory, b"saved B before the crash\n")).unwrap(), b"saved B before the crash\n");
        assert!(directory.join("action.json").is_file());
        assert!(!git.private("journal").unwrap().join(format!("{action}.json")).exists());
        assert_eq!(std::fs::read(&design).unwrap(), baseline);
        assert_eq!(git.resolve("HEAD").unwrap(), base);
    }

    #[test]
    fn recovery_preserves_a_new_design_whose_worktree_copy_was_removed() {
        let (_parent, root, existing) = scratch_project("recover-absent-new");
        let git = Git::open(&root).unwrap();
        let container = std::fs::read(&existing).unwrap();
        let design = root.join("New.sc");
        std::fs::write(&design, &container).unwrap();
        let (_journal_path, journal) = crashed_adoption(&git, &root, &design, "adoption-journal");
        assert_eq!(journal.commit, None);
        std::fs::remove_file(&design).unwrap();

        let outcomes = recover(&git).unwrap();
        let [Recovery::Manual { action, directory }] = outcomes.as_slice() else {
            panic!("{outcomes:?}")
        };
        assert_eq!(std::fs::read(archived_saved(directory, &container)).unwrap(), container);
        assert!(directory.join("action.json").is_file());
        assert!(!git.private("journal").unwrap().join(format!("{action}.json")).exists());
        assert!(!design.exists());
    }

    #[test]
    fn recovery_keeps_saved_not_recorded_only_when_the_worktree_still_has_the_saved_bytes() {
        let (_parent, root, design) = scratch_project("recover-equals-saved");
        let git = Git::open(&root).unwrap();
        std::fs::write(&design, b"saved B stays here\n").unwrap();
        crashed_adoption(&git, &root, &design, "adoption-journal");

        let outcomes = recover(&git).unwrap();
        assert!(matches!(outcomes.as_slice(), [Recovery::SavedNotRecorded { .. }]), "{outcomes:?}");
        assert!(!git.private_read_path("recovery").exists() || std::fs::read_dir(git.private("recovery").unwrap()).unwrap().next().is_none(),
            "no archive is made when the worktree holds B");
        assert_eq!(std::fs::read(&design).unwrap(), b"saved B stays here\n");
    }

    #[test]
    fn recovery_refuses_a_crafted_windows_or_parent_path_and_keeps_the_journal() {
        for path in ["C:/x", ".. /x", ". /x", ".git.", "...", "a/C:/x", "NUL.sc", "con/x"] {
            let (_parent, root, _) = scratch_project("recover-crafted");
            let git = Git::open(&root).unwrap();
            let journal_path = write_adoption_fixture(&git, "crafted-path", path, b"not writable outside\n");
            let error = recover(&git).unwrap_err();
            assert!(journal_path.exists(), "{path}: the journal is kept after a refusal");
            assert!(!root.join("C:").exists());
            assert!(!root.join("C.x").exists());
            assert!(error.to_string().contains("safe") || error.to_string().contains("path"), "{path}: {error}");
            }
    }

    #[cfg(unix)]
    #[test]
    fn recovery_refuses_symlinks_planted_in_private_archive_directories() {
        for planted in ["action", "recovery-root", "old"] {
            let root = crate::work_items::test_support::scratch_repo();
            let git = Git::open(&root).unwrap();
            for path in ["first.txt", "second.txt"] {
                std::fs::write(root.join(path), b"original\n").unwrap();
            }
            git.text(&["add", "--", "first.txt", "second.txt"]).unwrap();
            git.text(&["commit", "-qm", "original"]).unwrap();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", "work_items::action::tests::interrupt_writer_child"])
                .env("INTCAD_TEST_ACTION_ROOT", &root)
                .env("INTCAD_TEST_ACTION_STOP", "before-ref")
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(77));
            let (journal_path, journal) = only_adoption_journal(&git);
            let action = journal.action.clone();
            let outside = crate::work_items::test_support::Temp::new("archive-outside");
            std::fs::create_dir_all(&outside).unwrap();
            let private = git.git_dir().join("intcad-work-items");
            match planted {
                "action" => {
                    let recovery = private.join("recovery");
                    std::fs::create_dir_all(&recovery).unwrap();
                    std::os::unix::fs::symlink(&outside, recovery.join(&action)).unwrap();
                }
                "recovery-root" => {
                    std::os::unix::fs::symlink(&outside, private.join("recovery")).unwrap();
                }
                "old" => {
                    let archive = git.private(&format!("recovery/{action}")).unwrap();
                    std::os::unix::fs::symlink(&outside, archive.join("old")).unwrap();
                }
                _ => unreachable!(),
            }
            let error = recover(&git).unwrap_err();
            assert!(
                error.to_string().contains("symlink")
                    || error.to_string().contains("archive")
                    || error.to_string().contains("Work Items state"),
                "{planted}: {error}"
            );
            assert!(journal_path.exists(), "{planted}: the journal is kept");
            assert!(
                std::fs::read_dir(&outside).unwrap().next().is_none(),
                "{planted}: nothing is written outside"
            );
                }
    }

    #[cfg(unix)]
    #[test]
    fn recovery_refuses_a_symlink_inside_the_archive_directory() {
        let (parent, root, design) = scratch_project("recover-archive-symlink");
        let git = Git::open(&root).unwrap();
        std::fs::write(&design, b"saved B\n").unwrap();
        let (_journal_path, journal) = crashed_adoption(&git, &root, &design, "adoption-journal");
        std::fs::write(&design, b"external C\n").unwrap();
        let action = journal.action.clone();
        let recovery = git.private("recovery").unwrap().join(&action);
        let outside = parent.join("outside");
        std::fs::create_dir_all(&recovery).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, recovery.join("saved")).unwrap();

        let error = recover(&git).unwrap_err();
        assert!(error.to_string().contains("symlink") || error.to_string().contains("archive"), "{error}");
        assert!(git.private("journal").unwrap().join(format!("{action}.json")).exists());
        assert!(
            std::fs::read_dir(&outside).unwrap().next().is_none(),
            "nothing is written through the symlink"
        );
    }

    #[test]
    fn recovery_accepts_a_preexisting_saved_digest_and_a_stale_manifest_temp() {
        for stale_temp in [false, true] {
            let (_parent, root, design) = scratch_project("recover-idempotent");
            let git = Git::open(&root).unwrap();
            let saved = b"saved B after an interrupted archive\n";
            std::fs::write(&design, saved).unwrap();
            let (_journal_path, journal) = crashed_adoption(&git, &root, &design, "adoption-journal");
            std::fs::write(&design, b"external C\n").unwrap();
            let action = journal.action.clone();
            let recovery = git.private("recovery").unwrap().join(&action);
            let saved_dir = recovery.join("saved");
            std::fs::create_dir_all(&saved_dir).unwrap();
            std::fs::write(saved_dir.join(sha256(saved)), saved).unwrap();
            if stale_temp {
                std::fs::write(recovery.join("action.json.tmp-stale"), b"interrupted write").unwrap();
            }

            let outcomes = recover(&git).unwrap();
            let [Recovery::Manual { directory, .. }] = outcomes.as_slice() else {
                panic!("{outcomes:?}")
            };
            assert_eq!(std::fs::read(archived_saved(directory, saved)).unwrap(), saved);
            assert_eq!(
                std::fs::read_dir(directory.join("saved")).unwrap().count(),
                1,
                "the saved directory stays flat and holds one digest file"
            );
            assert!(directory.join("action.json").is_file());
            assert!(!git.private("journal").unwrap().join(format!("{action}.json")).exists());
            assert!(recover(&git).unwrap().is_empty(), "the journal was retired");
            }
    }

    #[cfg(unix)]
    #[test]
    fn recovery_restricts_an_existing_identical_archive_file() {
        use std::os::unix::fs::PermissionsExt;
        let (_parent, root, design) = scratch_project("recover-idempotent-mode");
        let git = Git::open(&root).unwrap();
        let saved = b"saved B with wide permissions\n";
        std::fs::write(&design, saved).unwrap();
        let (_journal_path, journal) = crashed_adoption(&git, &root, &design, "adoption-journal");
        std::fs::write(&design, b"external C\n").unwrap();
        let recovery = git.private("recovery").unwrap().join(&journal.action);
        let saved_dir = recovery.join("saved");
        std::fs::create_dir_all(&saved_dir).unwrap();
        let existing = saved_dir.join(sha256(saved));
        std::fs::write(&existing, saved).unwrap();
        std::fs::set_permissions(&existing, std::fs::Permissions::from_mode(0o666)).unwrap();

        let outcomes = recover(&git).unwrap();
        let [Recovery::Manual { directory, .. }] = outcomes.as_slice() else {
            panic!("{outcomes:?}")
        };
        let archived = archived_saved(directory, saved);
        let mode = std::fs::metadata(&archived).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode & 0o022, 0, "an existing identical archive file is restricted too: {mode:o}");
        assert_eq!(std::fs::read(&archived).unwrap(), saved);
        assert!(!git.private("journal").unwrap().join(format!("{}.json", journal.action)).exists());
    }

    #[test]
    fn write_worktree_file_replaces_a_hard_link_without_changing_the_other_name() {
        let (parent, root, _) = scratch_project("write-hardlink");
        let outside = parent.join("outside.txt");
        std::fs::write(&outside, b"outside bytes\n").unwrap();
        let destination = root.join("replaced.txt");
        std::fs::hard_link(&outside, &destination).unwrap();

        write_worktree_file(&root, "replaced.txt", b"new worktree bytes\n", None).unwrap();
        assert_eq!(std::fs::read(&outside).unwrap(), b"outside bytes\n", "the other hard link keeps its inode/content");
        assert_eq!(std::fs::read(&destination).unwrap(), b"new worktree bytes\n");
    }

    #[cfg(unix)]
    #[test]
    fn atomic_replace_keeps_the_existing_mode_and_sets_a_new_git_executable_mode() {
        use std::os::unix::fs::PermissionsExt;
        let (_parent, root, _) = scratch_project("write-mode");
        let script = root.join("script.sh");
        std::fs::write(&script, b"#!/bin/sh\necho old\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "--", "script.sh"]).unwrap();
        git.text(&["commit", "-qm", "executable"]).unwrap();
        write_worktree_file(&root, "script.sh", b"#!/bin/sh\necho new\n", None).unwrap();
        assert_eq!(std::fs::metadata(&script).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(git.text(&["diff", "--summary"]).unwrap(), "", "Git sees no mode change");
        assert_eq!(git.text(&["ls-files", "--stage", "--", "script.sh"]).unwrap().split_whitespace().next(), Some("100755"));

        let private = git.private("journal").unwrap().join("mode.json");
        write_synced(&private, b"one").unwrap();
        std::fs::set_permissions(&private, std::fs::Permissions::from_mode(0o600)).unwrap();
        write_synced(&private, b"two").unwrap();
        assert_eq!(std::fs::metadata(&private).unwrap().permissions().mode() & 0o777, 0o600);

        // Private state keeps owner read/write only; group/world write and special bits are
        // dropped even when an existing file has them.
        std::fs::set_permissions(&private, std::fs::Permissions::from_mode(0o6777)).unwrap();
        write_synced(&private, b"three").unwrap();
        let mode = std::fs::metadata(&private).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode, 0o755, "private mode is masked: {mode:o}");
        assert_eq!(mode & 0o7022, 0, "no group/world write or setuid/setgid/sticky: {mode:o}");

        let new_script = root.join("new.sh");
        write_worktree_file(&root, "new.sh", b"#!/bin/sh\n", Some("100755")).unwrap();
        assert_ne!(std::fs::metadata(&new_script).unwrap().permissions().mode() & 0o111, 0);
    }

    #[cfg(unix)]
    #[test]
    fn a_new_executable_always_has_owner_read_and_never_execute_without_read() {
        assert_eq!(executable_mode(0o000), 0o500);
        assert_eq!(executable_mode(0o600), 0o700);
        assert_eq!(executable_mode(0o644), 0o755);
        assert_eq!(executable_mode(0o666), 0o777);
        for mode in [0u32, 0o600, 0o640, 0o644, 0o660, 0o666, 0o777] {
            let mode = executable_mode(mode);
            assert_eq!(mode & 0o400, 0o400, "owner read");
            assert_eq!(mode & 0o100, 0o100, "owner execute");
            for (read, execute) in [(0o040, 0o010), (0o004, 0o001)] {
                if mode & read == 0 {
                    assert_eq!(mode & execute, 0, "no execute without read: {mode:o}");
                }
            }
        }
    }

    #[test]
    fn write_worktree_file_refuses_bytes_over_the_design_limit() {
        let (_parent, root, _) = scratch_project("write-limit");
        let error = write_worktree_file_with_limit(&root, "big.sc", b"12345", None, 4).unwrap_err();
        assert!(error.to_string().contains("design limit"), "{error}");
        assert!(!root.join("big.sc").exists(), "a refused write leaves no file");
        write_worktree_file_with_limit(&root, "big.sc", b"1234", None, 4).unwrap();
        assert!(root.join("big.sc").is_file(), "the exact limit is accepted");
    }

    #[cfg(unix)]
    #[test]
    fn write_worktree_file_refuses_a_fifo_destination_without_blocking() {
        let (_parent, root, _) = scratch_project("write-fifo");
        let status = std::process::Command::new("mkfifo")
            .arg(root.join("pipe.txt"))
            .status()
            .expect("mkfifo runs");
        assert!(status.success());
        let root_in_thread = root.clone();
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = send.send(write_worktree_file(&root_in_thread, "pipe.txt", b"never", None));
        });
        let outcome = receive
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("a FIFO destination must be refused without blocking");
        assert!(outcome.is_err(), "{outcome:?}");
        assert!(
            std::fs::read_dir(&root).unwrap().all(|entry| {
                entry.is_ok_and(|entry| !entry.file_name().to_string_lossy().contains(".tmp-"))
            }),
            "a refused destination leaves no temp file"
        );
    }

    #[test]
    fn read_opened_refuses_a_file_larger_than_its_cap() {
        let parent = crate::work_items::test_support::Temp::new("read-cap");
        let path = parent.join("grown.sc");
        std::fs::write(&path, b"eight by").unwrap();
        let file = std::fs::File::open(&path).unwrap();
        let error = read_opened(file, "grown.sc", Some(4)).unwrap_err();
        assert!(error.to_string().contains("design limit"), "{error}");
    }

    #[test]
    fn oversized_head_manifest_lists_no_json_designs() {
        let (_parent, root, _) = scratch_project("oversize-manifest");
        let git = Git::open(&root).unwrap();
        let mut manifest = std::fs::read_to_string(root.join(".intcad/project.toml")).unwrap();
        manifest = manifest.replace("designs = [\"Box.sc\"]", "designs = [\"Box.sc\", \"Design.json\"]");
        manifest.push_str("\n#");
        manifest.push_str(&"x".repeat(1024 * 1024 + 1));
        std::fs::write(root.join(".intcad/project.toml"), manifest).unwrap();
        std::fs::write(root.join("Design.json"), b"{\"not\":\"loaded\"}\n").unwrap();
        git.text(&["add", "--all"]).unwrap();
        git.text(&["commit", "-qm", "oversized manifest"]).unwrap();
        let head = git.resolve("HEAD").unwrap();
        assert!(
            head_manifest_json_designs(&git, &head).unwrap().is_empty(),
            "an oversized manifest is refused before its blob is loaded"
        );
        // The real background handle caps one command at 1 MiB. Refusing by size must happen
        // before a blob read, or this would be ReadLimited instead of a complete empty list.
        let bounded = git.bounded_reads(std::time::Instant::now() + std::time::Duration::from_secs(60), 8);
        assert!(
            head_manifest_json_designs(&bounded, &head).unwrap().is_empty(),
            "an oversized manifest forced a bounded blob/output-limit error"
        );
    }

    #[test]
    fn forged_native_design_flag_does_not_bypass_the_record_check() {
        let (_parent, root, _) = scratch_project("forged-native-flag");
        let git = Git::open(&root).unwrap();
        let path = root.join("New.json");
        let bytes = b"{\"not\":\"a design\"}\n";
        std::fs::write(&path, bytes).unwrap();
        let snapshot: SavedSnapshot = serde_json::from_value(serde_json::json!({
            "root": std::fs::canonicalize(&root).unwrap(),
            "path": "New.json",
            "blob": git.hash_blob(bytes).unwrap(),
            "baseCommit": git.resolve("HEAD").unwrap(),
            "branchRef": "refs/heads/main",
            "nativeDesign": true,
        }))
        .unwrap();
        let outcome = record_saved(&git, &snapshot, "Save forged");
        let RecordOutcome::NotRecorded { reason, retryable, .. } = &outcome else { panic!("{outcome:?}") };
        assert!(!retryable);
        assert!(reason.to_lowercase().contains("native"), "{reason}");
        assert_eq!(git.resolve("HEAD").unwrap(), snapshot.base_commit);
        assert!(!git.text(&["ls-files"]).unwrap().contains("New.json"));
    }

    #[test]
    fn unrecorded_lists_only_manifest_json_designs_and_record_current_parses_them() {
        let (_parent, root, _) = scratch_project("manifest-json-designs");
        let git = Git::open(&root).unwrap();
        let native = solidcraft_io::write_design(&solidcraft_engine::Session::default().doc);
        std::fs::write(root.join("Design.json"), &native).unwrap();
        std::fs::write(root.join("Broken.json"), b"{\"not\":\"a design\"}\n").unwrap();
        std::fs::write(root.join("credentials.json"), b"{\"token\":\"secret\"}\n").unwrap();
        let manifest = std::fs::read_to_string(root.join(".intcad/project.toml")).unwrap();
        let manifest = manifest.replace(
            "designs = [\"Box.sc\"]",
            "designs = [\"Box.sc\", \"Design.json\", \"Broken.json\"]",
        );
        assert!(manifest.contains("Design.json"));
        std::fs::write(root.join(".intcad/project.toml"), manifest).unwrap();
        git.text(&["add", "--all"]).unwrap();
        git.text(&["commit", "-qm", "manifest JSON designs"]).unwrap();

        let mut changed_native = native.clone();
        changed_native.push(b'\n');
        std::fs::write(root.join("Design.json"), &changed_native).unwrap();
        std::fs::write(root.join("Broken.json"), b"{\"still\":\"not a design\"}\n").unwrap();
        std::fs::write(root.join("credentials.json"), b"{\"token\":\"rotated\"}\n").unwrap();
        let listed = unrecorded_changes(&git);
        assert!(listed.contains(&"Design.json".to_string()), "{listed:?}");
        assert!(listed.contains(&"Broken.json".to_string()), "{listed:?}");
        assert!(!listed.contains(&"credentials.json".to_string()), "{listed:?}");

        let recorded = record_current(&git, &["Design.json".to_string()]);
        let RecordOutcome::Recorded { commit, .. } = &recorded else { panic!("{recorded:?}") };
        assert_eq!(git.blob(commit, "Design.json").unwrap().unwrap(), changed_native);
        let after_design = git.resolve("HEAD").unwrap();
        let refused = record_current(&git, &["Broken.json".to_string()]);
        let RecordOutcome::NotRecorded { reason, retryable, .. } = &refused else { panic!("{refused:?}") };
        assert!(!retryable);
        assert!(reason.to_lowercase().contains("native"), "{reason}");
        assert_eq!(git.resolve("HEAD").unwrap(), after_design, "a refused JSON design is not committed");
    }

    #[test]
    fn case_different_save_is_a_new_design_when_core_ignorecase_is_false() {
        let (_parent, root, design) = scratch_project("case-exact");
        let git = Git::open(&root).unwrap();
        let ignore = git.output(&["config", "--get", "--bool", "core.ignorecase"]).unwrap();
        if ignore.status.success() && String::from_utf8_lossy(&ignore.stdout).trim() == "true" {
            // A case-insensitive checkout cannot hold both spellings; skip rather than fail.
                return;
        }
        let base = git.resolve("HEAD").unwrap();
        let baseline = git.blob(&base, "Box.sc").unwrap().unwrap();
        let container = std::fs::read(&design).unwrap();
        let lower = root.join("box.sc");
        std::fs::write(&lower, &container).unwrap();

        let snapshot = snapshot_saved(&lower).unwrap().expect("the lower-case design is a save");
        assert_eq!(snapshot.path, "box.sc", "case is not folded on a case-sensitive repository");
        let outcome = record_saved(&git, &snapshot, "Add box.sc");
        let RecordOutcome::Recorded { commit, .. } = &outcome else { panic!("{outcome:?}") };
        assert_eq!(git.blob(commit, "box.sc").unwrap().unwrap(), container);
        assert_eq!(git.blob(commit, "Box.sc").unwrap().unwrap(), baseline, "the tracked design is untouched");
        assert_eq!(git.text(&["diff-tree", "-r", "--name-only", &base, commit]).unwrap(), "box.sc");
    }

    #[test]
    fn adoption_refuses_a_pre_staged_unrelated_index_entry_early() {
        let (_parent, root, design) = scratch_project("pre-staged");
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        std::fs::write(&design, b"saved design\n").unwrap();
        std::fs::write(root.join("prepared.txt"), b"prepared\n").unwrap();
        git.text(&["add", "--", "prepared.txt"]).unwrap();
        let staged_tree = git.text(&["write-tree"]).unwrap();
        let snapshot = snapshot_saved(&design).unwrap().unwrap();

        let outcome = record_saved(&git, &snapshot, "Save");
        let RecordOutcome::NotRecorded { reason, retryable, .. } = &outcome else { panic!("{outcome:?}") };
        assert!(!retryable);
        assert!(reason.contains("prepared.txt") && reason.to_lowercase().contains("index"), "{reason}");
        assert_eq!(git.resolve("HEAD").unwrap(), base);
        assert_eq!(git.text(&["write-tree"]).unwrap(), staged_tree, "the pre-staged entry is untouched");
        assert_eq!(std::fs::read_dir(git.private("journal").unwrap()).unwrap().count(), 0);
    }

    #[test]
    fn adoption_branch_race_after_journal_is_retryable_and_a_fresh_snapshot_records() {
        let (parent, root, design) = scratch_project("adopt-branch-race");
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        std::fs::write(&design, b"saved across a branch race\n").unwrap();
        let outcome_path = parent.join("race-outcome.json");
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::action::tests::adoption_branch_race_child"])
            .env("INTCAD_TEST_ADOPTION_ROOT", &root)
            .env("INTCAD_TEST_ADOPTION_DESIGN", &design)
            .env("INTCAD_TEST_ADOPTION_OUTCOME", &outcome_path)
            .env("INTCAD_TEST_MOVE_BRANCH_AFTER_JOURNAL", "1")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(0));
        let value: serde_json::Value = serde_json::from_slice(&std::fs::read(&outcome_path).unwrap()).unwrap();
        assert_eq!(value["status"], "notRecorded", "{value}");
        assert_eq!(value["retryable"], true, "a clean pre-ref failure can be retried: {value}");
        let moved = git.resolve("HEAD").unwrap();
        assert_ne!(moved, base, "the test hook moved the branch");
        assert_eq!(git.text(&["write-tree"]).unwrap(), git.commit_tree(&moved).unwrap(), "the index was restored");
        assert_eq!(std::fs::read_dir(git.private("journal").unwrap()).unwrap().count(), 0);
        assert_eq!(std::fs::read(&design).unwrap(), b"saved across a branch race\n");

        let fresh = snapshot_saved(&design).unwrap().expect("the fresh snapshot uses the moved branch");
        assert_eq!(fresh.base_commit, moved);
        let recorded = record_saved(&git, &fresh, "Save after race");
        let RecordOutcome::Recorded { commit, .. } = &recorded else { panic!("{recorded:?}") };
        assert_eq!(git.parents(commit).unwrap(), [moved]);
        assert_eq!(git.blob(commit, "Box.sc").unwrap().unwrap(), b"saved across a branch race\n");
    }

    #[test]
    fn clean_pre_ref_failure_with_unrelated_staged_entry_is_not_retryable() {
        let (parent, root, design) = scratch_project("adopt-staged-other");
        let git = Git::open(&root).unwrap();
        std::fs::write(&design, b"saved design\n").unwrap();
        let outcome_path = parent.join("staged-other-outcome.json");
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::action::tests::adoption_staged_other_child"])
            .env("INTCAD_TEST_ADOPTION_ROOT", &root)
            .env("INTCAD_TEST_ADOPTION_DESIGN", &design)
            .env("INTCAD_TEST_ADOPTION_OUTCOME", &outcome_path)
            .env("INTCAD_TEST_MOVE_BRANCH_AFTER_JOURNAL", "1")
            .env("INTCAD_TEST_STAGE_UNRELATED", "1")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(0));
        let value: serde_json::Value = serde_json::from_slice(&std::fs::read(&outcome_path).unwrap()).unwrap();
        assert_eq!(value["status"], "notRecorded", "{value}");
        assert_eq!(value["retryable"], false, "{value}");
        assert!(value["reason"].as_str().unwrap().contains("unrelated-staged.txt"), "{value}");
        assert_eq!(
            std::fs::read_dir(git.private("journal").unwrap()).unwrap().count(),
            0,
            "the selected cleanup completed"
        );
        let staged = git.text(&["diff", "--cached", "--name-only"]).unwrap();
        assert!(staged.contains("unrelated-staged.txt"), "{staged}");
    }

    #[test]
    #[ignore = "launched by clean_pre_ref_failure_with_unrelated_staged_entry_is_not_retryable"]
    fn adoption_staged_other_child() {
        let root = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_ROOT").unwrap());
        let design = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_DESIGN").unwrap());
        let outcome_path = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_OUTCOME").unwrap());
        let git = Git::open(&root).unwrap();
        let snapshot = snapshot_saved(&design).unwrap().expect("inside a usable project");
        let outcome = record_saved(&git, &snapshot, "Save with staged other");
        std::fs::write(&outcome_path, serde_json::to_vec(&outcome).unwrap()).unwrap();
    }

    #[test]
    fn adoption_concurrent_index_change_is_preserved_and_not_retryable() {
        let (parent, root, design) = scratch_project("adopt-concurrent-index");
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        std::fs::write(&design, b"saved design\n").unwrap();
        let outcome_path = parent.join("concurrent-outcome.json");
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::action::tests::adoption_concurrent_index_child"])
            .env("INTCAD_TEST_ADOPTION_ROOT", &root)
            .env("INTCAD_TEST_ADOPTION_DESIGN", &design)
            .env("INTCAD_TEST_ADOPTION_OUTCOME", &outcome_path)
            .env("INTCAD_TEST_CONCURRENT_INDEX", "1")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(0));
        let value: serde_json::Value = serde_json::from_slice(&std::fs::read(&outcome_path).unwrap()).unwrap();
        assert_eq!(value["status"], "notRecorded", "{value}");
        assert_eq!(value["retryable"], false, "{value}");
        assert!(value["reason"].as_str().unwrap().contains("Box.sc"), "{value}");
        assert_eq!(git.resolve("HEAD").unwrap(), base);
        let (_, index_blob, stage) = staged_entry(&git, "Box.sc").unwrap().unwrap();
        assert_eq!(stage, 0);
        assert_eq!(index_blob, git.hash_blob(b"concurrent index content\n").unwrap(), "the concurrent index entry is preserved");
        assert!(
            std::fs::read_dir(git.private("journal").unwrap()).unwrap().any(|entry| {
                entry.is_ok_and(|entry| entry.path().extension().is_some_and(|extension| extension == "json"))
            }),
            "the journal stays for explicit recovery"
        );
        assert_eq!(std::fs::read(&design).unwrap(), b"saved design\n");
    }

    #[test]
    #[ignore = "launched by adoption_concurrent_index_change_is_preserved_and_not_retryable"]
    fn adoption_concurrent_index_child() {
        let root = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_ROOT").unwrap());
        let design = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_DESIGN").unwrap());
        let outcome_path = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_OUTCOME").unwrap());
        let git = Git::open(&root).unwrap();
        let snapshot = snapshot_saved(&design).unwrap().expect("inside a usable project");
        let outcome = record_saved(&git, &snapshot, "Save during index change");
        std::fs::write(&outcome_path, serde_json::to_vec(&outcome).unwrap()).unwrap();
    }

    #[test]
    #[ignore = "launched by adoption_branch_race_after_journal_is_retryable_and_a_fresh_snapshot_records"]
    fn adoption_branch_race_child() {
        let root = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_ROOT").unwrap());
        let design = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_DESIGN").unwrap());
        let outcome_path = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_OUTCOME").unwrap());
        let git = Git::open(&root).unwrap();
        let snapshot = snapshot_saved(&design).unwrap().expect("inside a usable project");
        let outcome = record_saved(&git, &snapshot, "Save during race");
        std::fs::write(&outcome_path, serde_json::to_vec(&outcome).unwrap()).unwrap();
    }

    #[test]
    fn record_current_reports_an_unfinished_action_before_path_checks() {
        let (_parent, root, design) = scratch_project("record-current-gate");
        let git = Git::open(&root).unwrap();
        std::fs::write(&design, b"saved\n").unwrap();
        crashed_adoption(&git, &root, &design, "adoption-journal");
        let outcome = record_current(&git, &["Box.sc".to_string()]);
        let RecordOutcome::NotRecorded { reason, retryable, .. } = &outcome else { panic!("{outcome:?}") };
        assert!(!retryable);
        assert!(reason.to_lowercase().contains("recover"), "{reason}");
    }

    #[test]
    fn snapshot_refuses_a_design_over_the_configured_size_limit_without_reading_it() {
        let (_parent, root, _) = scratch_project("oversize");
        let limit = solidcraft_io::limits::Kind::Design.limit();
        let path = root.join("Huge.sc");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(limit.saturating_add(1)).unwrap();
        drop(file);
        let error = snapshot_saved(&path).unwrap_err().to_string();
        assert!(error.contains("design limit") || error.contains("cannot be recorded"), "{error}");
    }

    #[test]
    fn snapshot_saved_reports_a_refused_file_instead_of_nothing() {
        let (_parent, root, design) = scratch_project("snapshot-refusals");
        // A path that does not exist is simply not a saved design.
        assert!(snapshot_saved(&root.join("Gone.sc")).unwrap().is_none());

        // A symlink is not a saved design the app may record, and the refusal says so.
        #[cfg(unix)]
        {
            let link = root.join("Linked.sc");
            std::os::unix::fs::symlink(&design, &link).unwrap();
            let error = snapshot_saved(&link).unwrap_err().to_string();
            assert!(error.contains("regular") || error.contains("cannot be recorded"), "{error}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn adoption_refuses_a_regular_file_swapped_to_a_fifo_without_blocking() {
        let (parent, root, design) = scratch_project("adopt-fifo-swap");
        std::fs::write(&design, b"saved before the swap\n").unwrap();
        let snapshot = snapshot_saved(&design).unwrap().unwrap();
        let outcome_path = parent.join("swap-outcome.json");
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::action::tests::adoption_fifo_swap_child"])
            .env("INTCAD_TEST_ADOPTION_ROOT", &root)
            .env("INTCAD_TEST_ADOPTION_OUTCOME", &outcome_path)
            .env("INTCAD_TEST_ADOPTION_SNAPSHOT", serde_json::to_string(&snapshot).unwrap())
            .env("INTCAD_TEST_SWAP_FIFO", "1")
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if std::time::Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("the swapped FIFO blocked the record path");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert_eq!(status.code(), Some(0));
        let value: serde_json::Value = serde_json::from_slice(&std::fs::read(&outcome_path).unwrap()).unwrap();
        assert_eq!(value["status"], "notRecorded", "{value}");
    }

    #[test]
    #[ignore = "launched by adoption_refuses_a_regular_file_swapped_to_a_fifo_without_blocking"]
    fn adoption_fifo_swap_child() {
        let root = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_ROOT").unwrap());
        let outcome_path = PathBuf::from(std::env::var_os("INTCAD_TEST_ADOPTION_OUTCOME").unwrap());
        let snapshot: SavedSnapshot = serde_json::from_str(
            &std::env::var("INTCAD_TEST_ADOPTION_SNAPSHOT").unwrap(),
        ).unwrap();
        let git = Git::open(&root).unwrap();
        let outcome = record_saved(&git, &snapshot, "Save swapped");
        std::fs::write(&outcome_path, serde_json::to_vec(&outcome).unwrap()).unwrap();
    }

    #[test]
    fn trusted_command_scope_lfs_filters_do_not_block_recording_or_comparison() {
        let (parent, root, design) = scratch_project("trusted-command-filter");
        let outcome_path = parent.join("outcome.json");
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::action::tests::trusted_command_filter_child"])
            .env("INTCAD_TEST_TRUSTED_FILTER_ROOT", &root)
            .env("INTCAD_TEST_TRUSTED_FILTER_DESIGN", &design)
            .env("INTCAD_TEST_TRUSTED_FILTER_OUTCOME", &outcome_path)
            .env("GIT_CONFIG_COUNT", "3")
            .env("GIT_CONFIG_KEY_0", "filter.lfs.clean")
            .env("GIT_CONFIG_VALUE_0", "git-lfs clean -- %f")
            .env("GIT_CONFIG_KEY_1", "filter.lfs.smudge")
            .env("GIT_CONFIG_VALUE_1", "git-lfs smudge -- %f")
            .env("GIT_CONFIG_KEY_2", "filter.lfs.process")
            .env("GIT_CONFIG_VALUE_2", "git-lfs filter-process")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(0));
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&outcome_path).unwrap()).unwrap();
        assert_eq!(value["status"], "recorded", "{value}");
        assert_eq!(value["comparison"], "started", "{value}");
    }

    #[test]
    #[ignore = "launched by trusted_command_scope_lfs_filters_do_not_block_recording_or_comparison"]
    fn trusted_command_filter_child() {
        let root = PathBuf::from(std::env::var_os("INTCAD_TEST_TRUSTED_FILTER_ROOT").unwrap());
        let design = PathBuf::from(std::env::var_os("INTCAD_TEST_TRUSTED_FILTER_DESIGN").unwrap());
        let outcome_path = PathBuf::from(
            std::env::var_os("INTCAD_TEST_TRUSTED_FILTER_OUTCOME").unwrap(),
        );
        let git = Git::open(&root).unwrap();
        std::fs::write(&design, b"saved under the user's own LFS filter\n").unwrap();
        let snapshot = snapshot_saved(&design).unwrap().expect("the saved design is in the project");
        let recorded = record_saved(&git, &snapshot, "Save under trusted filters");
        git.text(&["switch", "-q", "-c", "incoming"]).unwrap();
        std::fs::write(root.join("incoming.txt"), b"incoming\n").unwrap();
        git.text(&["add", "--", "incoming.txt"]).unwrap();
        git.text(&["commit", "-qm", "incoming change"]).unwrap();
        git.text(&["switch", "-q", "main"]).unwrap();
        let (comparison, comparison_error) =
            match crate::work_items::integrate::Integration::start(&root, "incoming", "main") {
                Ok(mut integration) => {
                    let _ = integration.cancel();
                    ("started", None)
                }
                Err(error) => ("refused", Some(error.to_string())),
            };
        let value = serde_json::json!({
            "status": serde_json::to_value(&recorded).unwrap()["status"].clone(),
            "recorded": recorded,
            "comparison": comparison,
            "comparisonError": comparison_error,
        });
        std::fs::write(&outcome_path, serde_json::to_vec(&value).unwrap()).unwrap();
    }

    #[test]
    fn publication_refuses_a_repository_hook_path() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let hooks = root.join("repository-hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        git.text(&["config", "--local", "core.hooksPath", hooks.to_str().unwrap()]).unwrap();
        let error = require_no_publication_hooks(&git).unwrap_err().to_string();
        assert!(error.contains("core.hooksPath"), "{error}");
        assert!(error.contains("local"), "{error}");
        git.text(&["config", "--local", "--unset", "core.hooksPath"]).unwrap();
        require_no_publication_hooks(&git).unwrap();
    }

    #[cfg(unix)]
    fn marker_script(parent: &Path, label: &str) -> (PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let marker = parent.join(format!("{label}-ran"));
        let script = parent.join(format!("{label}.sh"));
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\ncat >/dev/null 2>&1 || true\ntouch '{}'\nprintf '\\0\\0\\0\\0'\n",
                marker.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        (script, marker)
    }

    #[cfg(unix)]
    #[test]
    fn local_fsmonitor_scripts_never_run_in_a_write_a_record_or_a_revert() {
        let (parent, root, _design) = scratch_project("fsmonitor-writer");
        let git = Git::open(&root).unwrap();
        let (script, marker) = marker_script(&parent, "writer-fsmonitor");
        git.text(&["config", "--local", "core.fsmonitor", script.to_str().unwrap()]).unwrap();
        Writer::begin(&git)
            .unwrap()
            .commit("note", &[("notes.txt".into(), Some(b"note\n".to_vec()))])
            .unwrap();
        assert!(!marker.exists(), "Writer::commit ran core.fsmonitor");

        let (parent, root, design) = scratch_project("fsmonitor-record");
        let git = Git::open(&root).unwrap();
        let (script, marker) = marker_script(&parent, "record-fsmonitor");
        git.text(&["config", "--local", "core.fsmonitor", script.to_str().unwrap()]).unwrap();
        std::fs::write(&design, b"saved under a repository monitor\n").unwrap();
        let snapshot = snapshot_saved(&design).unwrap().unwrap();
        let outcome = record_saved(&git, &snapshot, "Save under a repository monitor");
        let RecordOutcome::NotRecorded { reason, .. } = outcome else {
            panic!("{outcome:?}")
        };
        assert!(reason.contains("core.fsmonitor"), "{reason}");
        assert!(!marker.exists(), "record ran core.fsmonitor");

        let (parent, root, _design) = scratch_project("fsmonitor-revert");
        let git = Git::open(&root).unwrap();
        let (script, marker) = marker_script(&parent, "revert-fsmonitor");
        git.text(&["config", "--local", "core.fsmonitor", script.to_str().unwrap()]).unwrap();
        std::fs::write(root.join("model.txt"), b"first\n").unwrap();
        git.text(&["add", "--", "model.txt"]).unwrap();
        git.text(&["commit", "-qm", "first model"]).unwrap();
        std::fs::write(root.join("model.txt"), b"second\n").unwrap();
        git.text(&["add", "--", "model.txt"]).unwrap();
        git.text(&["commit", "-qm", "second model"]).unwrap();
        let second = git.resolve("HEAD").unwrap();
        git.text(&["update-ref", "refs/heads/release", &second]).unwrap();
        let reverted =
            crate::work_items::deliver::revert(&root, &test_actor(), "refs/heads/release", &second, None).unwrap();
        assert!(!reverted.is_empty());
        assert!(!marker.exists(), "delivery revert ran core.fsmonitor");
    }

    #[cfg(unix)]
    #[test]
    fn trusted_command_hooks_and_monitor_do_not_refuse_or_run() {
        use std::os::unix::fs::PermissionsExt;
        let (parent, root, design) = scratch_project("trusted-command-hooks");
        let hooks = parent.join("hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        let marker = parent.join("hook-ran");
        for hook in [
            "post-index-change",
            "reference-transaction",
            "post-commit",
            "pre-commit",
            "commit-msg",
            "post-merge",
        ] {
            let path = hooks.join(hook);
            std::fs::write(
                &path,
                format!(
                    "#!/bin/sh\ncat >/dev/null 2>&1 || true\ntouch '{}'\n",
                    marker.display()
                ),
            )
            .unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let (monitor, monitor_marker) = marker_script(&parent, "trusted-monitor");
        let outcome_path = parent.join("outcome.json");
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "work_items::action::tests::trusted_command_hooks_child",
            ])
            .env("INTCAD_TEST_TRUSTED_HOOKS_ROOT", &root)
            .env("INTCAD_TEST_TRUSTED_HOOKS_DESIGN", &design)
            .env("INTCAD_TEST_TRUSTED_HOOKS_OUTCOME", &outcome_path)
            .env("GIT_CONFIG_COUNT", "2")
            .env("GIT_CONFIG_KEY_0", "core.hooksPath")
            .env("GIT_CONFIG_VALUE_0", hooks.to_str().unwrap())
            .env("GIT_CONFIG_KEY_1", "core.fsmonitor")
            .env("GIT_CONFIG_VALUE_1", monitor.to_str().unwrap())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(0));
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&outcome_path).unwrap()).unwrap();
        assert_eq!(value["status"], "recorded", "{value}");
        assert_eq!(value["revert"]["ok"], true, "{value}");
        assert!(!marker.exists(), "a command-scope Git hook ran");
        assert!(!monitor_marker.exists(), "a command-scope fsmonitor ran");
    }

    const DELIVERY_ITEM: &str = ".intcad/work-items/abc/item.json";
    const DELIVERY_ITEM_BYTES: &[u8] = b"{\n  \"v\": 1,\n  \"id\": \"abc\"\n}\n";

    fn delivery_candidate(git: &Git, with_attributes: bool) -> (String, String) {
        std::fs::write(git.root().join("Box.sc"), b"PK\x03\x04\x00binary design").unwrap();
        if with_attributes {
            std::fs::write(git.root().join(".gitattributes"), b"* text=auto\n").unwrap();
        }
        git.text(&["add", "-A"]).unwrap();
        git.text(&["commit", "-qm", "design"]).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let tree = git.tree_from(Some(&base), &[(DELIVERY_ITEM.into(), Some(DELIVERY_ITEM_BYTES.to_vec()))]).unwrap();
        let commit = git.commit_object(&tree, &[base.clone()], "delivery\n").unwrap();
        (base, commit)
    }

    #[test]
    fn checked_out_delivery_refuses_a_converted_json_before_any_write() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        std::fs::write(root.join("Box.sc"), b"PK\x03\x04\x00binary design").unwrap();
        std::fs::write(root.join(".gitattributes"), b"*.json text eol=crlf\n").unwrap();
        git.text(&["add", "-A"]).unwrap();
        git.text(&["commit", "-qm", "design"]).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let tree = git.tree_from(Some(&base), &[(DELIVERY_ITEM.into(), Some(DELIVERY_ITEM_BYTES.to_vec()))]).unwrap();
        let commit = git.commit_object(&tree, &[base.clone()], "delivery\n").unwrap();
        let index = git.text(&["write-tree"]).unwrap();

        let error = publish_checked_out(&git, &RefUpdate {
            name: "refs/heads/main".into(), old: base.clone(), new: commit,
        }, &[]).unwrap_err();
        assert_eq!(
            error.to_string(),
            "checkout conversion would change `.intcad/work-items/abc/item.json` (text=set, eol=crlf); change `.gitattributes` or `.git/info/attributes` before publishing"
        );
        assert_eq!(git.resolve("HEAD").unwrap(), base, "the refused delivery moved the target ref");
        assert_eq!(git.text(&["write-tree"]).unwrap(), index, "the refused delivery changed the index");
        assert!(!root.join(DELIVERY_ITEM).exists(), "the refused delivery wrote a converted file");
        let journal = git.git_dir().join("intcad-work-items").join("journal");
        assert!(!journal.exists() || std::fs::read_dir(&journal).unwrap().next().is_none(),
            "the refused delivery left a journal");
    }

    #[test]
    fn checked_out_delivery_is_byte_identical_under_host_auto_crlf() {
        for (label, config, attributes) in [
            ("autocrlf", "[core]\n\tautocrlf = true\n\teol = crlf\n", false),
            ("eol-crlf-attributes", "[core]\n\tautocrlf = false\n\teol = crlf\n", true),
        ] {
            let root = crate::work_items::test_support::scratch_repo();
            let git = Git::open(&root).unwrap();
            let (_base, commit) = delivery_candidate(&git, attributes);
            let config_dir = crate::work_items::test_support::Temp::new(label);
            std::fs::create_dir_all(&config_dir).unwrap();
            let config_path = config_dir.join("gitconfig");
            std::fs::write(&config_path, config).unwrap();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "work_items::action::tests::delivery_auto_crlf_child",
                ])
                .env("INTCAD_TEST_ACTION_ROOT", &root)
                .env("INTCAD_TEST_PUBLICATION_REVISION", &commit)
                .env("INTCAD_TEST_GIT_KEEP_GLOBAL", "1")
                .env("GIT_CONFIG_GLOBAL", &config_path)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(0), "{label}: the child delivery failed");
            let installed = std::fs::read(root.join(DELIVERY_ITEM)).unwrap();
            assert_eq!(installed, DELIVERY_ITEM_BYTES, "{label}: the checkout converted the delivered bytes");
            assert_eq!(git.blob(&commit, DELIVERY_ITEM).unwrap().unwrap(), installed, "{label}: worktree bytes != blob bytes");
            assert_eq!(git.resolve("HEAD").unwrap(), commit, "{label}: the target ref did not advance");
            }
    }

    #[test]
    #[ignore = "launched by checked_out_delivery_is_byte_identical_under_host_auto_crlf"]
    fn delivery_auto_crlf_child() {
        let root = PathBuf::from(std::env::var_os("INTCAD_TEST_ACTION_ROOT").unwrap());
        let revision = std::env::var("INTCAD_TEST_PUBLICATION_REVISION").unwrap();
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        publish_checked_out(&git, &RefUpdate {
            name: "refs/heads/main".into(), old: base, new: revision.clone(),
        }, &[]).unwrap();
        let installed = std::fs::read(root.join(DELIVERY_ITEM)).unwrap();
        assert_eq!(installed, DELIVERY_ITEM_BYTES);
        assert_eq!(git.blob(&revision, DELIVERY_ITEM).unwrap().unwrap(), installed);
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "launched by trusted_command_hooks_and_monitor_do_not_refuse_or_run"]
    fn trusted_command_hooks_child() {
        let root = PathBuf::from(
            std::env::var_os("INTCAD_TEST_TRUSTED_HOOKS_ROOT").unwrap(),
        );
        let design = PathBuf::from(
            std::env::var_os("INTCAD_TEST_TRUSTED_HOOKS_DESIGN").unwrap(),
        );
        let outcome_path = PathBuf::from(
            std::env::var_os("INTCAD_TEST_TRUSTED_HOOKS_OUTCOME").unwrap(),
        );
        let git = Git::open(&root).unwrap();
        std::fs::write(&design, b"saved under the user's own hooks\n").unwrap();
        let snapshot = snapshot_saved(&design).unwrap().expect("the saved design is in the project");
        let recorded = record_saved(&git, &snapshot, "Save under trusted hooks");
        let revert = match &recorded {
            RecordOutcome::Recorded { commit, .. } => {
                git.text(&["update-ref", "refs/heads/release", commit]).unwrap();
                match crate::work_items::deliver::revert(
                    &root,
                    &test_actor(),
                    "refs/heads/release",
                    commit,
                    None,
                ) {
                    Ok(commit) => serde_json::json!({"ok": true, "commit": commit}),
                    Err(error) => serde_json::json!({"ok": false, "error": error.to_string()}),
                }
            }
            _ => serde_json::json!({"ok": false, "error": "record did not record"}),
        };
        let value = serde_json::json!({
            "status": serde_json::to_value(&recorded).unwrap()["status"].clone(),
            "recorded": recorded,
            "revert": revert,
        });
        std::fs::write(&outcome_path, serde_json::to_vec(&value).unwrap()).unwrap();
    }
    #[test]
    fn staged_entry_reads_glob_and_literal_magic_paths_on_both_git_handles() {
        let (_parent, root, _design) = scratch_project("staged-magic");
        let paths = ["glob[1].sc", "star*.sc", ":(magic).sc", "space name.sc"];
        for path in paths {
            std::fs::write(root.join(path), path.as_bytes()).unwrap();
        }
        let unbounded = Git::open(&root).unwrap();
        unbounded.text(&["add", "-A"]).unwrap();
        let bounded = Git::open_bounded(&root, std::time::Instant::now() + std::time::Duration::from_secs(30), 100).unwrap();
        for git in [&unbounded, &bounded] {
            for path in paths {
                let entry = staged_entry(git, path).unwrap();
                assert!(entry.is_some(), "`{path}` was not read on this handle");
            }
        }
    }

}
