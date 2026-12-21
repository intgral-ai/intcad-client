//! Isolated integration of one contribution into a target, with explicit per-path choices.

use std::collections::BTreeMap;
use std::fmt;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::action::{ActionError, publish_target, safe_path, write_worktree_file};
use super::actor::Actor;
use super::format;
use super::git::{Git, GitError, RefUpdate, UNSAFE_SCRATCH_CONFIG, untrusted_configuration};
use super::lock::{Lock, LockError};

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static BEFORE_INTEGRATE_WRITE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    static BEFORE_INTEGRATE_CHECKPOINT: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    static AFTER_INTEGRATE_TREE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

/// Run once, immediately before an integration's first write. Test-only.
#[cfg(any(test, feature = "test-support"))]
pub fn set_test_before_integrate_write(hook: Box<dyn FnOnce()>) {
    BEFORE_INTEGRATE_WRITE.with(|slot| *slot.borrow_mut() = Some(hook));
}

/// Run once, immediately before a conflict checkpoint is recorded. Test-only.
#[cfg(any(test, feature = "test-support"))]
pub fn set_test_before_integrate_checkpoint(hook: Box<dyn FnOnce()>) {
    BEFORE_INTEGRATE_CHECKPOINT.with(|slot| *slot.borrow_mut() = Some(hook));
}

/// Run once, immediately after the candidate tree is written and before its review is
/// recorded. Test-only.
#[cfg(any(test, feature = "test-support"))]
pub fn set_test_after_integrate_tree(hook: Box<dyn FnOnce()>) {
    AFTER_INTEGRATE_TREE.with(|slot| *slot.borrow_mut() = Some(hook));
}

#[cfg(any(test, feature = "test-support"))]
fn after_integrate_tree() {
    let hook = AFTER_INTEGRATE_TREE.with(|slot| slot.borrow_mut().take());
    if let Some(hook) = hook {
        hook();
    }
}

#[cfg(any(test, feature = "test-support"))]
fn before_integrate_write() {
    let hook = BEFORE_INTEGRATE_WRITE.with(|slot| slot.borrow_mut().take());
    if let Some(hook) = hook {
        hook();
    }
}

#[cfg(any(test, feature = "test-support"))]
fn before_integrate_checkpoint() {
    let hook = BEFORE_INTEGRATE_CHECKPOINT.with(|slot| slot.borrow_mut().take());
    if let Some(hook) = hook {
        hook();
    }
}

/// Refuse a window integration whose admitted writer was revoked after admission.
fn require_write_admission(git: &Git) -> Result<(), IntegrationError> {
    super::action::require_write_admission(git).map_err(|error| IntegrationError::Refused {
        reason: super::RefusalReason::SignIn,
        message: error.to_string(),
    })
}

/// Why integration could not produce a candidate.
#[derive(Debug)]
pub enum IntegrationError {
    /// Git was unavailable or refused a command.
    Git(GitError),
    /// Another writer holds the lock.
    Lock(LockError),
    /// A ref does not exist.
    Missing(String),
    /// The two tips have no common ancestor.
    Unrelated { source: String, target: String },
    /// A path remains unresolved.
    Unresolved(Vec<String>),
    /// The choice or path is not valid for this integration.
    Invalid(String),
    Refused { reason: super::RefusalReason, message: String },
    /// This exact task was delivered to the target and that delivery is still undone.
    DeliveryUndone { source: String, target: String },
    /// Files could not be read or written.
    Io(String),
}

impl fmt::Display for IntegrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Git(error) => write!(f, "{error}"),
            Self::Lock(error) => write!(f, "{error}"),
            Self::Missing(name) => write!(f, "`{name}` does not exist"),
            Self::Unrelated { source, target } => write!(
                f,
                "`{source}` and `{target}` have no common ancestor; integration needs shared history"
            ),
            Self::Unresolved(paths) => write!(
                f,
                "integration still has unresolved paths: {}",
                paths.join(", ")
            ),
            Self::Invalid(message) => write!(f, "{message}"),
            Self::Refused { message, .. } => write!(f, "{message}"),
            Self::DeliveryUndone { source, target } => write!(
                f,
                "this task's delivery was undone for {source} to {target}; change the task and review it again, or restore the delivered files from its history"
            ),
            Self::Io(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for IntegrationError {}

impl IntegrationError {
    /// Whether the refusal is Git having no author identity, through any wrapping layer.
    pub fn is_identity(&self) -> bool {
        match self {
            Self::Git(error) => error.is_identity(),
            _ => false,
        }
    }
}

impl From<GitError> for IntegrationError {
    fn from(error: GitError) -> Self {
        Self::Git(error)
    }
}
impl From<LockError> for IntegrationError {
    fn from(error: LockError) -> Self {
        Self::Lock(error)
    }
}
impl From<ActionError> for IntegrationError {
    fn from(error: ActionError) -> Self {
        // A dirty checkout is a refusal before any write, not an I/O failure. Keep the typed
        // class so the page can name only a control that resolves it.
        let carrier = match &error {
            ActionError::Dirty(_) => Some(GitError::UnrecordedChanges(error.to_string())),
            ActionError::OtherChanges(_) => Some(GitError::OtherChanges(error.to_string())),
            ActionError::UnfinishedChanges(_) => Some(GitError::UnfinishedChanges(error.to_string())),
            _ => None,
        };
        if let Some(error) = carrier {
            return Self::Git(error);
        }
        match error {
            ActionError::Git(error) => Self::Git(error),
            ActionError::Lock(error) => Self::Lock(error),
            ActionError::Path(path) => Self::Invalid(format!("`{path}` is not a safe path")),
            ActionError::Refused { reason, message } => Self::Refused { reason, message },
            other => Self::Io(other.to_string()),
        }
    }
}

impl From<super::deliver::DeliveryError> for IntegrationError {
    fn from(error: super::deliver::DeliveryError) -> Self {
        use super::deliver::DeliveryError;
        match error {
            DeliveryError::Git(error) => Self::Git(error),
            DeliveryError::Lock(error) => Self::Lock(error),
            DeliveryError::Invalid(message) => Self::Invalid(message),
            DeliveryError::TargetOpenElsewhere { .. } => Self::Invalid(error.to_string()),
            DeliveryError::Undone { source, target } => Self::DeliveryUndone { source, target },
            DeliveryError::Io(message) => Self::Io(message),
            DeliveryError::Unresolved(paths) => Self::Unresolved(paths),
            other @ (DeliveryError::MissingCandidate(_) | DeliveryError::Stale { .. }
                | DeliveryError::GateBlocked(..) | DeliveryError::WriterRevoked
                | DeliveryError::ItemInGoal { .. } | DeliveryError::GoalWorkNotAccepted { .. }) => {
                Self::Invalid(other.to_string())
            }
        }
    }
}

/// A file choice during integration.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    /// Keep the target's version.
    Current,
    /// Take the contribution's version.
    Incoming,
    /// Use bytes assembled in the scratch editor.
    Third(Vec<u8>),
}

/// The Git mode a third-choice file gets: the regular-file mode of the highest present stage
/// (the incoming side when it has one, else the current or base side). An absent destination has
/// no worktree mode to preserve, so this is what keeps a new executable file executable.
fn third_choice_mode(conflict: &Conflict) -> Option<&str> {
    conflict.stages.iter().rev()
        .find_map(|stage| matches!(stage.mode.as_str(), "100644" | "100755").then_some(stage.mode.as_str()))
}

/// One side of an unresolved path.
#[derive(Clone, Debug, PartialEq)]
pub struct Stage {
    /// 1 is the common ancestor, 2 the target, 3 the contribution.
    pub stage: u8,
    /// The file mode Git recorded.
    pub mode: String,
    /// The blob id.
    pub object: String,
    /// The blob's bytes.
    pub bytes: Vec<u8>,
}

/// One unresolved path and its stages.
#[derive(Clone, Debug, PartialEq)]
pub struct Conflict {
    pub path: String,
    pub stages: Vec<Stage>,
}

/// A frozen candidate with two histories.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub review: String,
    pub commit: String,
    pub tree: String,
    pub source: String,
    pub target: String,
    pub base: String,
    pub parents: Vec<String>,
    pub conflicts: Vec<Conflict>,
}

/// Local record of the refs and object IDs presented for review.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FrozenReview {
    pub item: Option<String>,
    pub source_ref: String,
    pub source: String,
    pub target_ref: String,
    pub target: String,
    pub commit: String,
    pub tree: String,
    pub parents: Vec<String>,
}

/// A frozen contribution published locally to its owning task.
#[derive(Debug)]
pub struct TaskPublication {
    pub reference: String,
    pub previous: String,
    pub commit: String,
    pub tree: String,
}

/// Apply a frozen integration without recording a formal delivery or pushing a remote.
pub fn publish_task(
    root: &Path,
    actor: &Actor,
    item: &str,
    review_id: &str,
    expected_target: &str,
) -> Result<TaskPublication, IntegrationError> {
    publish_task_checked(root, actor, item, review_id, expected_target, || true)
}

pub fn publish_task_checked(
    root: &Path, actor: &Actor, item: &str, review_id: &str, expected_target: &str, authorized: impl FnOnce() -> bool,
) -> Result<TaskPublication, IntegrationError> {
    publish_task_with_review(root, actor, item, review_id, expected_target, None, authorized)
}

/// Apply the desktop comparison only if all of its trusted pins match the
/// on-disk review while holding the writer lock.
pub(super) fn publish_panel_task(
    root: &Path,
    actor: &Actor,
    item: &str,
    review_id: &str,
    shown: &FrozenReview,
) -> Result<TaskPublication, IntegrationError> {
    publish_task_with_review(root, actor, item, review_id, &shown.target, Some(shown), || true)
}

fn publish_task_with_review(
    root: &Path,
    actor: &Actor,
    item: &str,
    review_id: &str,
    expected_target: &str,
    shown: Option<&FrozenReview>,
    authorized: impl FnOnce() -> bool,
) -> Result<TaskPublication, IntegrationError> {
    super::policy::authorize(actor, &super::policy::Change::PublishTask)
        .map_err(|refusal| IntegrationError::Invalid(refusal.to_string()))?;
    format::safe_id(item).map_err(|error| IntegrationError::Invalid(error.to_string()))?;
    format::safe_id(review_id).map_err(|error| IntegrationError::Invalid(error.to_string()))?;
    let git = Git::open(root)?.exact_local_objects();
    if git.is_partial_clone()? {
        return Err(IntegrationError::Invalid("publication needs a complete local repository".into()));
    }
    let _lock = Lock::acquire(&git)?;
    let candidate_ref = format!("refs/intcad/candidates/{review_id}");
    let path = git.git_dir().join("intcad-work-items/reviews").join(format!("{review_id}.json"));
    let review: FrozenReview = serde_json::from_slice(&read_regular(&path)?)
        .map_err(|error| IntegrationError::Invalid(format!("invalid frozen review: {error}")))?;
    if shown.is_some_and(|pins| pins != &review) {
        return Err(IntegrationError::Invalid("the stored review no longer matches the fixed comparison shown in Tickets".into()));
    }
    let target_ref = format!("refs/heads/task/{item}");
    if review.item.as_deref() != Some(item) || review.target_ref != target_ref {
        return Err(IntegrationError::Invalid("the review does not belong to the named task branch".into()));
    }
    if review.target != expected_target {
        return Err(IntegrationError::Invalid("the expected target does not match the frozen review".into()));
    }
    if review.source_ref == target_ref
        || !(review.source_ref.starts_with("refs/heads/") || review.source_ref.starts_with("refs/remotes/"))
    {
        return Err(IntegrationError::Invalid("the review does not name a separate contribution ref".into()));
    }
    for (reference, pinned) in [
        (target_ref.as_str(), review.target.as_str()),
        (review.source_ref.as_str(), review.source.as_str()),
        (candidate_ref.as_str(), review.commit.as_str()),
    ] {
        if git.output(&["symbolic-ref", "--quiet", reference])?.status.code() != Some(1) {
            return Err(IntegrationError::Invalid(format!("`{reference}` is not a direct ref; open a new review")));
        }
        if git.ref_target(reference)?.as_deref() != Some(pinned) {
            return Err(IntegrationError::Invalid(format!("`{reference}` moved or is missing; open a new review")));
        }
    }
    let parents = git.parents(&review.commit)?;
    let expected_parents = match git.output(&["merge-base", "--is-ancestor", &review.source, &review.target])?.status.code() {
        Some(0) => vec![review.target.clone()],
        Some(1) => vec![review.target.clone(), review.source.clone()],
        _ => return Err(IntegrationError::Invalid("could not verify the contribution ancestry".into())),
    };
    if parents != expected_parents || parents != review.parents || git.commit_tree(&review.commit)? != review.tree {
        return Err(IntegrationError::Invalid("the candidate no longer matches the reviewed commit, tree and parents".into()));
    }
    if parents.len() == 1 && git.commit_tree(&review.target)? == review.tree {
        return Err(IntegrationError::Invalid("the contribution is already reachable and has no change to publish".into()));
    }
    let definition = git.blob(&review.commit, &format::Item::path(item))?
        .ok_or_else(|| IntegrationError::Invalid("the reviewed candidate is missing its work item definition".into()))?;
    if format::parse_item(&definition).map_err(|error| IntegrationError::Invalid(error.to_string()))?.id != item {
        return Err(IntegrationError::Invalid("the reviewed candidate contains a different work item".into()));
    }
    if actor.is_agent() {
        require_agent_task_topology(&git, &review.source_ref, &review.target_ref, &review.source, &review.target)?;
        let target_tree = git.commit_tree(&review.target)?;
        require_agent_work_record_provenance(&git, &review.tree, &target_tree)?;
        let review_message = git.text(&["log", "-1", "--format=%B", &review.commit])?;
        if super::actor::actor_of_commit(&review_message).as_ref() != Some(actor) {
            return Err(IntegrationError::Invalid(
                "an agent can only publish a review it froze".into(),
            ));
        }
    }
    if !authorized() {
        return Err(IntegrationError::Invalid("the original writer is no longer authorized".into()));
    }
    let publish = if shown.is_some() { super::action::publish_unchecked_out_target } else { publish_target };
    publish(
        &git, RefUpdate { name: target_ref.clone(), old: review.target.clone(), new: review.commit.clone() },
        &[(&review.source_ref, &review.source), (&candidate_ref, &review.commit)],
    )?;
    Ok(TaskPublication { reference: target_ref, previous: review.target, commit: review.commit, tree: review.tree })
}

/// An in-progress integration, held in its own detached worktree.
#[derive(Debug)]
pub struct Integration {
    git: Git,
    id: String,
    worktree: PathBuf,
    source: String,
    source_tip: String,
    target: String,
    target_tip: String,
    base: String,
    item: Option<String>,
    registration: Option<String>,
    last_snapshot: Option<Snapshot>,
    lock: Option<Lock>,
    finished: bool,
    preserve: bool,
    /// Whether this integration was opened for an agent, which restricts conflict choices.
    agent: bool,
}

#[derive(Serialize, Deserialize)]
struct Checkpoint {
    version: u32,
    source: String,
    source_tip: String,
    target: String,
    target_tip: String,
    base: String,
    #[serde(default)]
    item: Option<String>,
    registration: String,
    snapshot: Snapshot,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PendingIntegration {
    pub id: String,
    pub source: String,
    pub source_tip: String,
    pub target: String,
    pub target_tip: String,
    pub current: bool,
    /// The exact saved state of this comparison, so a stale page cannot discard or replace it.
    pub snapshot: String,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Snapshot {
    index: String,
    files: String,
    merge: Vec<Option<String>>,
}

impl Integration {
    /// The exact state this integration would save, for a caller that must pin it.
    pub(super) fn snapshot_id(&self) -> Result<String, IntegrationError> {
        let snapshot = self.last_snapshot.as_ref()
            .ok_or_else(|| IntegrationError::Invalid("the comparison has no saved state".into()))?;
        snapshot_id(snapshot)
    }

    /// Reopen without running another merge, only while the saved state is the one the caller saw.
    pub(super) fn resume_pinned(root: &Path, id: &str, expected: &str) -> Result<Self, IntegrationError> {
        let integration = Self::resume(root, id)?;
        if integration.snapshot_id()? != expected {
            return Err(IntegrationError::Invalid(
                "the saved comparison changed in another window; refresh and choose it again".into(),
            ));
        }
        Ok(integration)
    }

    /// Start a clean integration worktree from the target and merge the contribution without
    /// committing. Conflicts are reported, never resolved silently.
    pub fn start(root: &Path, source: &str, target: &str) -> Result<Self, IntegrationError> {
        Self::start_checked(root, source, target, None)
    }

    pub(super) fn start_pinned(root: &Path, source: (&str, &str), target: (&str, &str)) -> Result<Self, IntegrationError> {
        Self::start_checked(root, source.0, target.0, Some((source.1, target.1)))
    }

    fn start_checked(root: &Path, source: &str, target: &str, expected: Option<(&str, &str)>) -> Result<Self, IntegrationError> {
        let git = Git::open(root)?.exact_local_objects();
        if git.is_partial_clone()? {
            return Err(IntegrationError::Invalid("comparison needs a complete local repository".into()));
        }
        let lock = Lock::acquire(&git)?;
        super::action::require_no_unfinished_action(&git)?;
        let unsafe_configuration = git.unsafe_configuration()?;
        if !unsafe_configuration.is_empty() {
            return Err(IntegrationError::Invalid(format!(
                "the repository configures {}; integration is disabled until it is trusted",
                unsafe_configuration.join("; ")
            )));
        }
        require_safe_scratch_config(root)?;
        let resolve = |reference| if expected.is_some() { resolve_exact_ref(&git, reference) } else { resolve_ref(&git, reference) };
        let (source, source_tip) = resolve(source)?;
        let (target, target_tip) = resolve(target)?;
        if expected.is_some_and(|pair| pair != (source_tip.as_str(), target_tip.as_str())) {
            return Err(IntegrationError::Invalid("a branch changed; refresh before opening a new comparison".into()));
        }
        if source == target {
            return Err(IntegrationError::Invalid("source and target are the same ref".into()));
        }
        let base = git
            .text(&["merge-base", &target_tip, &source_tip])
            .map_err(|_| IntegrationError::Unrelated {
                source: source.clone(),
                target: target.clone(),
            })?;
        #[cfg(any(test, feature = "test-support"))]
        before_integrate_write();
        require_write_admission(&git)?;
        let id = format::new_id();
        let worktree = git.private("worktrees")?.join(&id);
        git.worktree_add_unpopulated(&worktree, &target_tip)?;
        let mut integration = Self {
            git,
            id,
            worktree,
            source,
            source_tip,
            target,
            target_tip,
            base,
            item: None,
            registration: None,
            last_snapshot: None,
            lock: Some(lock),
            finished: false,
            preserve: false,
            agent: false,
        };
        let admin = owned_worktree(&integration.git, &integration.worktree)?;
        #[cfg(test)]
        tests::plant_admin_symlink(&admin)?;
        let registration = format::new_id();
        write_owned_file(&integration.git, &admin, "intcad-integration-owner", registration.as_bytes(), false)?;
        integration.registration = Some(registration);
        require_safe_scratch_config(&integration.worktree)?;
        run_text(&integration.worktree, &["read-tree", "--reset", "-u", "HEAD"])?;
        let mut merge_args = Vec::new();
        let attributes;
        if expected.is_some() {
            attributes = comparison_attributes(&integration.git, &admin)?;
            // Tracked attributes have higher precedence. The postflight rejects
            // a protected path if those attributes silently resolved it.
            merge_args.extend(["-c", "merge.default=text", "-c", attributes.as_str()]);
        }
        merge_args.extend(["merge", "--no-ff", "--no-commit", "--no-edit", &integration.source_tip]);
        let merge = run_in(&integration.worktree, &merge_args)?;
        let conflicts = integration.conflicts()?;
        if !merge.status.success() && conflicts.is_empty() {
            let message = String::from_utf8_lossy(&merge.stderr).trim().to_string();
            return Err(IntegrationError::Git(GitError::Failed {
                command: "merge".into(),
                status: merge.status.code(),
                stderr: message,
            }));
        }
        if expected.is_some() {
            require_whole_files(&integration.git, &integration.base, &integration.target_tip, &integration.source_tip, &conflicts)?;
        }
        integration.last_snapshot = Some(snapshot(&integration.worktree, &admin)?);
        Ok(integration)
    }

    /// Keep this exact merge and release the project writer lock.
    pub fn checkpoint(mut self) -> Result<String, IntegrationError> {
        // Even a failed checkpoint must leave partial resolutions available for inspection.
        self.preserve = true;
        let admin = self.verify_registration()?;
        self.check_parents(&admin)?;
        self.verify_snapshot(&admin)?;
        let record = Checkpoint {
            version: 1,
            source: self.source.clone(),
            source_tip: self.source_tip.clone(),
            target: self.target.clone(),
            target_tip: self.target_tip.clone(),
            base: self.base.clone(),
            item: self.item.clone(),
            registration: self.registration.clone().expect("started integration has an owner"),
            snapshot: self.last_snapshot.take().expect("started integration has a snapshot"),
        };
        let path = self.checkpoint_path();
        let parent = path.parent().ok_or_else(|| IntegrationError::Invalid("the checkpoint path has no parent".into()))?;
        let name = path.file_name().and_then(|name| name.to_str())
            .ok_or_else(|| IntegrationError::Invalid("the checkpoint path is not UTF-8".into()))?;
        let bytes = serde_json::to_vec(&record).map_err(|error| IntegrationError::Io(error.to_string()))?;
        #[cfg(any(test, feature = "test-support"))]
        before_integrate_checkpoint();
        require_write_admission(&self.git)?;
        write_owned_file(&self.git, parent, name, &bytes, true)?;
        Ok(self.id.clone())
    }

    /// Reopen the owned detached worktree without running another merge.
    pub fn resume(root: &Path, id: &str) -> Result<Self, IntegrationError> {
        Self::resume_checked(root, id, true)
    }

    pub(super) fn find_checkpoint(
        git: &Git, item: &str, source: (&str, &str), target: (&str, &str),
    ) -> Result<Option<String>, IntegrationError> {
        let records = Self::pending(git, item)?;
        let mut matches = records.into_iter().filter(|record| {
            (record.source.as_str(), record.source_tip.as_str()) == source
                && (record.target.as_str(), record.target_tip.as_str()) == target
        });
        let found = matches.next();
        if matches.next().is_some() {
            return Err(IntegrationError::Invalid("more than one saved comparison matches this version".into()));
        }
        Ok(found.map(|record| record.id))
    }

    pub(super) fn pending(git: &Git, item: &str) -> Result<Vec<PendingIntegration>, IntegrationError> {
        let directory = git.private_read_path("worktrees");
        let common = git.common_dir()?;
        let mut found = Self::pending_in(git, item, &directory)?;
        // The Assistant runs integrations from the main project, even when
        // its editing session uses a linked copy.
        if common != git.git_dir() && common.file_name().is_some_and(|name| name == ".git") {
            found.extend(Self::pending_in(git, item, &common.join("intcad-work-items/worktrees"))?);
        }
        found.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(found)
    }

    fn private_integration_dir(directory: &Path) -> Result<bool, IntegrationError> {
        for path in [directory.parent().expect("private directory has a parent"), directory] {
            match std::fs::symlink_metadata(path) {
                Ok(metadata) if metadata.is_dir() => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
                _ => return Err(IntegrationError::Invalid("cannot read the private integration directory".into())),
            }
        }
        Ok(true)
    }

    fn pending_in(git: &Git, item: &str, directory: &Path) -> Result<Vec<PendingIntegration>, IntegrationError> {
        if !Self::private_integration_dir(directory)? {
            return Ok(Vec::new());
        }
        let read_error = |error: std::io::Error| IntegrationError::Io(error.to_string());
        let mut found = Vec::new();
        for (index, entry) in std::fs::read_dir(directory).map_err(read_error)?.enumerate() {
            if index >= 1024 {
                return Err(GitError::ReadLimited.into());
            }
            let entry = entry.map_err(read_error)?;
            let name = entry.file_name();
            let Some(id) = name.to_str().and_then(|name| name.strip_suffix(".json")) else { continue };
            if format::safe_id(id).is_err() || !entry.file_type().map_err(read_error)?.is_file() {
                continue;
            }
            let Ok(record) = serde_json::from_slice::<Checkpoint>(&read_regular(&entry.path())?) else { continue };
            if record.version == 1 && record.item.as_deref() == Some(item) {
                let current = git.ref_target(&record.source)?.as_deref() == Some(record.source_tip.as_str())
                    && git.ref_target(&record.target)?.as_deref() == Some(record.target_tip.as_str());
                found.push(PendingIntegration { id: id.to_owned(), source: record.source, source_tip: record.source_tip,
                    target: record.target, target_tip: record.target_tip, current,
                    snapshot: snapshot_id(&record.snapshot)? });
            }
        }
        Ok(found)
    }

    pub(super) fn abandon(root: &Path, item: &str, record: &PendingIntegration) -> Result<(), IntegrationError> {
        let mut integration = Self::resume_checked(root, &record.id, false)?;
        integration.bind_review_item(Some(item))?;
        if !integration.matches_pins((&record.source, &record.source_tip), (&record.target, &record.target_tip)) {
            return Err(IntegrationError::Invalid("the saved comparison changed".into()));
        }
        integration.close()
    }

    pub(super) fn matches_pins(&self, source: (&str, &str), target: (&str, &str)) -> bool {
        (self.source.as_str(), self.source_tip.as_str()) == source
            && (self.target.as_str(), self.target_tip.as_str()) == target
    }

    fn resume_checked(root: &Path, id: &str, check_live_refs: bool) -> Result<Self, IntegrationError> {
        format::safe_id(id).map_err(|error| IntegrationError::Invalid(error.to_string()))?;
        let mut git = Git::open(root)?.exact_local_objects();
        if git.is_partial_clone()? {
            return Err(IntegrationError::Invalid("comparison needs a complete local repository".into()));
        }
        let lock = Lock::acquire(&git)?;
        let record_name = format!("{id}.json");
        let local = git.private_read_path("worktrees");
        let common = git.common_dir()?;
        if common != git.git_dir() && common.file_name().is_some_and(|name| name == ".git") {
            let shared = common.join("intcad-work-items/worktrees");
            if Self::private_integration_dir(&shared)? && std::fs::symlink_metadata(shared.join(&record_name)).is_ok() {
                if Self::private_integration_dir(&local)? && std::fs::symlink_metadata(local.join(&record_name)).is_ok() {
                    return Err(IntegrationError::Invalid("the comparison is present in more than one copy".into()));
                }
                let main = Git::open(common.parent().expect("main Git directory has a parent"))?.exact_local_objects();
                if main.git_dir() != common {
                    return Err(IntegrationError::Invalid("the saved comparison does not belong to this project".into()));
                }
                git = main;
            }
        }
        if !git.unsafe_configuration()?.is_empty() {
            return Err(IntegrationError::Invalid("repository configuration changed; integration is disabled until it is trusted".into()));
        }
        let parent = git.git_dir().join("intcad-work-items/worktrees");
        let worktree = parent.join(id);
        let record_path = parent.join(record_name);
        let admin = owned_worktree(&git, &worktree)?;
        require_safe_scratch_config(&worktree)?;
        let bytes = read_regular(&record_path)?;
        let record: Checkpoint = serde_json::from_slice(&bytes)
            .map_err(|error| IntegrationError::Invalid(format!("invalid integration checkpoint `{id}`: {error}")))?;
        if record.version != 1 {
            return Err(IntegrationError::Invalid("unsupported integration checkpoint version".into()));
        }
        let integration = Self {
            git, id: id.into(), worktree, lock: Some(lock), finished: false, preserve: true,
            source: record.source, source_tip: record.source_tip,
            target: record.target, target_tip: record.target_tip, base: record.base, item: record.item,
            registration: Some(record.registration), last_snapshot: Some(record.snapshot),
            agent: false,
        };
        integration.verify_registration()?;
        if check_live_refs {
            integration.check_parents(&admin)?;
        } else {
            integration.check_scratch_parents(&admin)?;
        }
        integration.verify_snapshot(&admin)?;
        integration.conflicts()?;
        Ok(integration)
    }

    pub(crate) fn bind_review_item(&mut self, item: Option<&str>) -> Result<(), IntegrationError> {
        if self.preserve {
            if item.is_some() && self.item.as_deref() != item {
                return Err(IntegrationError::Invalid("the review item cannot change while resuming an integration".into()));
            }
        } else if let Some(item) = item {
            format::safe_id(item).map_err(|error| IntegrationError::Invalid(error.to_string()))?;
            self.item = Some(item.into());
        }
        Ok(())
    }

    /// Record whether this integration was opened for an agent. An agent may not choose how a
    /// `.intcad` path is resolved; Work Items records change only through the app's own writes.
    pub(crate) fn bind_actor(&mut self, actor: &Actor) {
        self.agent = actor.is_agent();
    }

    fn checkpoint_path(&self) -> PathBuf {
        self.worktree.with_file_name(format!("{}.json", self.id))
    }

    fn verify_registration(&self) -> Result<PathBuf, IntegrationError> {
        let admin = owned_worktree(&self.git, &self.worktree)?;
        if let Some(owner) = &self.registration
            && read_regular(&admin.join("intcad-integration-owner"))? != owner.as_bytes()
        {
            return Err(IntegrationError::Invalid("the integration worktree registration was replaced".into()));
        }
        Ok(admin)
    }

    fn verify_snapshot(&self, admin: &Path) -> Result<(), IntegrationError> {
        let current = snapshot(&self.worktree, admin)?;
        if self.last_snapshot.as_ref() != Some(&current) {
            return Err(IntegrationError::Invalid("the pending integration index, files or merge state changed; the scratch worktree was preserved".into()));
        }
        Ok(())
    }

    fn verify_before_edit(&mut self) -> Result<PathBuf, IntegrationError> {
        let result = self.verify_registration().and_then(|admin| {
            self.check_refs()?;
            self.verify_snapshot(&admin)?;
            Ok(admin)
        });
        if result.is_err() {
            self.preserve = true;
        }
        result
    }

    fn check_refs(&self) -> Result<(), IntegrationError> {
        for (reference, expected) in [(&self.source, &self.source_tip), (&self.target, &self.target_tip)] {
            if !(reference.starts_with("refs/heads/") || reference.starts_with("refs/remotes/"))
                || self.git.ref_target(reference)?.as_deref() != Some(expected)
            {
                return Err(IntegrationError::Invalid(format!("`{reference}` moved since integration started; the checkpoint was not resumed")));
            }
        }
        Ok(())
    }

    fn check_parents(&self, admin: &Path) -> Result<(), IntegrationError> {
        self.check_refs()?;
        self.check_scratch_parents(admin)
    }

    fn check_scratch_parents(&self, admin: &Path) -> Result<(), IntegrationError> {
        let head = read_regular(&admin.join("HEAD"))?;
        let merge_path = admin.join("MERGE_HEAD");
        let merge_matches = if self.base == self.source_tip {
            matches!(std::fs::symlink_metadata(&merge_path), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
        } else {
            read_regular(&merge_path)?.strip_suffix(b"\n") == Some(self.source_tip.as_bytes())
        };
        if head.strip_suffix(b"\n") != Some(self.target_tip.as_bytes())
            || !merge_matches
            || self.git.text(&["merge-base", &self.target_tip, &self.source_tip])? != self.base
        {
            return Err(IntegrationError::Invalid("the pending integration parents or merge state changed".into()));
        }
        Ok(())
    }

    /// The worktree this integration may be inspected in.
    pub fn worktree(&self) -> &Path {
        &self.worktree
    }
    /// The contribution's tip.
    pub fn source_tip(&self) -> &str {
        &self.source_tip
    }
    /// The target's tip at start.
    pub fn target_tip(&self) -> &str {
        &self.target_tip
    }
    /// The common ancestor.
    pub fn base_commit(&self) -> &str {
        &self.base
    }
    /// The target ref name.
    pub fn target(&self) -> &str {
        &self.target
    }

    /// Every unresolved path now.
    pub fn conflicts(&self) -> Result<Vec<Conflict>, IntegrationError> {
        conflicts_in(&self.worktree, &self.git)
    }

    /// Resolve one path with an explicit choice.
    pub fn resolve(
        &mut self,
        path: &str,
        choice: Choice,
    ) -> Result<Vec<Conflict>, IntegrationError> {
        safe_path(path).map_err(|error| IntegrationError::Invalid(error.to_string()))?;
        if self.agent && is_intcad_path(path) {
            return Err(IntegrationError::Invalid(
                "an agent cannot resolve Work Items records in an integration".into(),
            ));
        }
        let admin = self.verify_before_edit()?;
        let conflicts = self.conflicts()?;
        let conflict = conflicts.iter().find(|conflict| conflict.path == path)
            .ok_or_else(|| IntegrationError::Invalid(format!("`{path}` is not a conflicted path")))?;
        match &choice {
            Choice::Current | Choice::Incoming => {
                let (stage, flag) = if matches!(choice, Choice::Current) {
                    (2, "--ours")
                } else {
                    (3, "--theirs")
                };
                let Some(entry) = conflict.stages.iter().find(|entry| entry.stage == stage) else {
                    let remove = run_in(&self.worktree, &["--literal-pathspecs", "rm", "-f", "--", path])?;
                    if !remove.status.success() {
                        return Err(IntegrationError::Git(GitError::Failed {
                            command: "rm".into(),
                            status: remove.status.code(),
                            stderr: String::from_utf8_lossy(&remove.stderr).into_owned(),
                        }));
                    }
                    self.last_snapshot = Some(snapshot(&self.worktree, &admin)?);
                    return self.conflicts();
                };
                let checkout = run_in(&self.worktree, &["--literal-pathspecs", "checkout", flag, "--", path])?;
                if !checkout.status.success() {
                    return Err(IntegrationError::Invalid(format!(
                        "`{path}` is not a conflicted path, or Git could not take it: {}",
                        String::from_utf8_lossy(&checkout.stderr).trim()
                    )));
                }
                // Checkout materializes the chosen file for inspection, but
                // `git add` could normalize it. Index the pinned mode and blob.
                let cacheinfo = format!("{},{},{path}", entry.mode, entry.object);
                run_text(&self.worktree, &["update-index", "--add", "--cacheinfo", &cacheinfo])?;
                self.last_snapshot = Some(snapshot(&self.worktree, &admin)?);
                return self.conflicts();
            }
            Choice::Third(bytes) => {
                // The destination file may be absent (delete/modify conflicts), so carry the
                // conflict's Git mode; an existing file keeps its own mode in write_worktree_file.
                write_worktree_file(&self.worktree, path, bytes, third_choice_mode(conflict))?;
            }
        }
        let add = run_in(&self.worktree, &["add", "--", &format!(":(literal){path}")])?;
        if !add.status.success() {
            return Err(IntegrationError::Git(GitError::Failed {
                command: "add".into(),
                status: add.status.code(),
                stderr: String::from_utf8_lossy(&add.stderr).into_owned(),
            }));
        }
        self.last_snapshot = Some(snapshot(&self.worktree, &admin)?);
        self.conflicts()
    }

    /// Stage already reopened bytes without writing through the merge
    /// worktree or feeding them through a text filter.
    pub(super) fn stage_validated_model(&mut self, path: &str, mode: &str, bytes: &[u8]) -> Result<(), IntegrationError> {
        safe_path(path).map_err(|error| IntegrationError::Invalid(error.to_string()))?;
        if self.agent && is_intcad_path(path) {
            return Err(IntegrationError::Invalid(
                "an agent cannot resolve Work Items records in an integration".into(),
            ));
        }
        let admin = self.verify_before_edit()?;
        if !matches!(mode, "100644" | "100755")
            || !self.conflicts()?.iter().any(|conflict| conflict.path == path && conflict.stages.iter().any(|entry| entry.mode == mode))
        {
            return Err(IntegrationError::Invalid("the validated model no longer matches a regular conflict path".into()));
        }
        require_write_admission(&self.git)?;
        let object = self.git.write_blob(bytes)?;
        run_text(&self.worktree, &["update-index", "--add", "--cacheinfo", &format!("{mode},{object},{path}")])?;
        self.last_snapshot = Some(snapshot(&self.worktree, &admin)?);
        Ok(())
    }

    /// Put one path's merge conflict back after an imported result was staged over it. The
    /// saved comparison keeps the person's import until they choose another side for that file.
    pub(super) fn restore_conflict(&mut self, path: &str) -> Result<(), IntegrationError> {
        safe_path(path).map_err(|error| IntegrationError::Invalid(error.to_string()))?;
        let admin = self.verify_before_edit()?;
        let output = run_in(&self.worktree, &["--literal-pathspecs", "checkout", "-m", "--", path])?;
        if !output.status.success() {
            return Err(IntegrationError::Invalid(format!(
                "`{path}` could not be put back into the comparison: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        self.last_snapshot = Some(snapshot(&self.worktree, &admin)?);
        if !self.conflicts()?.iter().any(|conflict| conflict.path == path) {
            return Err(IntegrationError::Invalid("the file is not a conflict in this comparison".into()));
        }
        Ok(())
    }

    /// Freeze the resolved tree and record a two-parent candidate commit under a private ref.
    pub fn finish(&mut self, actor: &Actor, message: &str) -> Result<Candidate, IntegrationError> {
        self.finish_review(None, actor, message)
    }

    /// Freeze a delivery review for one particular item. A generic candidate cannot be delivered.
    pub fn finish_review(&mut self, item: Option<&str>, actor: &Actor, message: &str) -> Result<Candidate, IntegrationError> {
        self.finish_review_record(item, actor, message, None, None)
    }

    /// The panel passes its own live admission; the shared record boundary is checked as well.
    pub(crate) fn finish_review_authorized(
        &mut self, item: Option<&str>, actor: &Actor, message: &str, authorized: impl Fn() -> bool,
    ) -> Result<Candidate, IntegrationError> {
        self.finish_review_record(item, actor, message, Some(&authorized), None)
    }

    pub(super) fn finish_panel_review(
        &mut self, root: &Path, item: &str, actor: &Actor, message: &str,
    ) -> Result<Candidate, IntegrationError> {
        let panel = Git::open(root)?.exact_local_objects();
        if panel.common_dir()? != self.git.common_dir()? {
            return Err(IntegrationError::Invalid("the comparison belongs to another project".into()));
        }
        self.finish_review_record(Some(item), actor, message, None, Some(&panel))
    }

    fn finish_review_record(
        &mut self, item: Option<&str>, actor: &Actor, message: &str,
        authorized: Option<&dyn Fn() -> bool>,
        panel: Option<&Git>,
    ) -> Result<Candidate, IntegrationError> {
        super::policy::authorize(actor, &super::policy::Change::Integrate)
            .map_err(|refusal| IntegrationError::Invalid(refusal.to_string()))?;
        self.bind_review_item(item)?;
        let admin = self.verify_before_edit()?;
        if let Some(item) = item
            && super::deliver::prior_delivery(&self.git, item, &self.target, &self.target_tip, &self.source_tip)?
                == Some(super::deliver::PriorDelivery::Undone)
        {
            return Err(IntegrationError::DeliveryUndone {
                source: self.source_tip.clone(),
                target: self.target.clone(),
            });
        }
        let item = self.item.as_deref();
        if let Some(item) = item {
            format::safe_id(item).map_err(|error| IntegrationError::Invalid(error.to_string()))?;
        }
        let conflicts = self.conflicts()?;
        if !conflicts.is_empty() {
            return Err(IntegrationError::Unresolved(
                conflicts
                    .iter()
                    .map(|conflict| conflict.path.clone())
                    .collect(),
            ));
        }
        require_write_admission(&self.git)?;
        let tree = run_text(&self.worktree, &["write-tree"])?;
        #[cfg(any(test, feature = "test-support"))]
        after_integrate_tree();
        // Git can update its index's cache-tree extension while writing a tree.
        // Preserve this exact index if commit creation or review publication fails.
        self.last_snapshot = Some(snapshot(&self.worktree, &admin)?);
        if let Some(item) = item {
            let definition = format::Item::path(item);
            let bytes = self.git.blob(&tree, &definition)?
                .ok_or_else(|| IntegrationError::Invalid("the candidate does not contain the work item being reviewed".into()))?;
            let parsed = format::parse_item(&bytes).map_err(|error| IntegrationError::Invalid(error.to_string()))?;
            if parsed.id != item {
                return Err(IntegrationError::Invalid("the candidate definition has a different work item id".into()));
            }
        }
        if actor.is_agent() {
            require_agent_task_topology(&self.git, &self.source, &self.target, &self.source_tip, &self.target_tip)?;
            let target_tree = self.git.commit_tree(&self.target_tip)?;
            require_agent_work_record_provenance(&self.git, &tree, &target_tree)?;
        }
        let mut parents = vec![self.target_tip.clone()];
        if self.base != self.source_tip {
            parents.push(self.source_tip.clone());
        }
        let reviewer = panel.unwrap_or(&self.git);
        reviewer.require_identity()?;
        let message = super::actor::attributed_message(message, actor)
            .map_err(|error| IntegrationError::Invalid(error.into()))?;
        require_write_admission(&self.git)?;
        if let Some(authorized) = authorized
            && !authorized()
        {
            return Err(IntegrationError::Refused {
                reason: super::RefusalReason::SignIn,
                message: "sign in again before preparing this delivery review".into(),
            });
        }
        let commit = reviewer.commit_object(&tree, &parents, &message)?;
        let review = format::new_id();
        let candidate_ref = format!("refs/intcad/candidates/{review}");
        let record = FrozenReview {
            item: item.map(str::to_string),
            source_ref: self.source.clone(),
            source: self.source_tip.clone(),
            target_ref: self.target.clone(),
            target: self.target_tip.clone(),
            commit: commit.clone(),
            tree: tree.clone(),
            parents: parents.clone(),
        };
        let bytes = serde_json::to_vec(&record).map_err(|error| IntegrationError::Io(error.to_string()))?;
        require_write_admission(&self.git)?;
        let reviews = reviewer.private("reviews")?;
        write_owned_file(reviewer, &reviews, &format!("{review}.json"), &bytes, false)?;
        require_write_admission(&self.git)?;
        if let Err(error) = self.git.update_refs_guarded(
            &[super::git::RefUpdate { name: candidate_ref, new: commit.clone(), old: "0".repeat(40) }],
            &[(&self.source, &self.source_tip), (&self.target, &self.target_tip)],
        ) {
            self.preserve = true;
            return Err(error.into());
        }
        self.finished = true;
        self.preserve = false;
        Ok(Candidate {
            review,
            commit,
            tree,
            source: self.source.clone(),
            target: self.target.clone(),
            base: self.base.clone(),
            parents,
            conflicts,
        })
    }

    /// Abandon the integration. The target and the contribution are untouched.
    pub fn cancel(&mut self) -> Result<(), IntegrationError> {
        if self.lock.is_none() {
            return Ok(());
        }
        require_write_admission(&self.git)?;
        self.verify_before_edit()?;
        self.close()?;
        Ok(())
    }

    fn close(&mut self) -> Result<(), IntegrationError> {
        if self.lock.is_none() {
            return Ok(());
        }
        self.verify_registration()?;
        let path = self.checkpoint_path();
        let retired = path.with_extension(format!("{}.retired", format::new_id()));
        let had_checkpoint = match std::fs::rename(&path, &retired) {
            Ok(()) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(IntegrationError::Io(error.to_string())),
        };
        if let Err(error) = self.git.worktree_remove(&self.worktree) {
            if had_checkpoint {
                std::fs::rename(&retired, &path).map_err(|error| IntegrationError::Io(error.to_string()))?;
            }
            return Err(error.into());
        }
        self.lock.take();
        if had_checkpoint {
            let _ = std::fs::remove_file(retired);
        }
        Ok(())
    }
}

impl Drop for Integration {
    fn drop(&mut self) {
        if !self.preserve && !self.finished && self.lock.is_some() && self.last_snapshot.is_some() {
            let _ = self.verify_before_edit();
        }
        if !self.preserve {
            let _ = self.close();
        }
    }
}

/// Whether a path belongs to the app's own project settings and Work Items records.
fn is_intcad_path(path: &str) -> bool {
    path == ".intcad" || path.starts_with(".intcad/")
}

/// The item id a `.intcad/work-items/<id>/...` path names.
fn work_record_id(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(".intcad/work-items/")?;
    let (id, tail) = rest.split_once('/')?;
    (!id.is_empty()
        && !id.contains('/')
        && !tail.is_empty()
        && format::safe_id(id).is_ok())
    .then_some(id)
}

/// Every blob under `.intcad/work-items` in one tree, by path and exact mode/blob.
fn work_record_entries(
    git: &Git,
    tree: &str,
) -> Result<BTreeMap<String, (String, String)>, IntegrationError> {
    let output = git.output(&[
        "ls-tree",
        "-r",
        "-z",
        "--full-tree",
        tree,
        "--",
        ".intcad/work-items",
    ])?;
    if !output.status.success() || !output.stderr.is_empty() {
        return Err(IntegrationError::Invalid(
            "could not inspect the Work Items tree".into(),
        ));
    }
    let mut entries = BTreeMap::new();
    for entry in output.stdout.split(|byte| *byte == 0) {
        if entry.is_empty() {
            continue;
        }
        let text = std::str::from_utf8(entry).map_err(|_| {
            IntegrationError::Invalid("a Work Items tree path is not UTF-8".into())
        })?;
        let (metadata, path) = text
            .split_once('\t')
            .ok_or_else(|| IntegrationError::Invalid("invalid Work Items tree entry".into()))?;
        let mut fields = metadata.split(' ');
        let (Some(mode), Some(kind), Some(object), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return Err(IntegrationError::Invalid(
                "invalid Work Items tree metadata".into(),
            ));
        };
        if kind != "blob" || !path.starts_with(".intcad/work-items/") {
            continue;
        }
        entries.insert(path.into(), (mode.into(), object.into()));
    }
    Ok(entries)
}

/// Every entry under `.intcad` in one tree, with its exact mode, object kind and object. A
/// non-regular entry is kept so provenance can refuse it instead of silently skipping it.
fn protected_entries(
    git: &Git,
    tree: &str,
) -> Result<BTreeMap<String, (String, String, String)>, IntegrationError> {
    let output = git.output(&[
        "ls-tree",
        "-r",
        "-z",
        "--full-tree",
        tree,
        "--",
        ".intcad",
    ])?;
    if !output.status.success() || !output.stderr.is_empty() {
        return Err(IntegrationError::Invalid(
            "could not inspect the protected project tree".into(),
        ));
    }
    let mut entries = BTreeMap::new();
    for entry in output.stdout.split(|byte| *byte == 0) {
        if entry.is_empty() {
            continue;
        }
        let text = std::str::from_utf8(entry).map_err(|_| {
            IntegrationError::Invalid("a protected project tree path is not UTF-8".into())
        })?;
        let (metadata, path) = text
            .split_once('\t')
            .ok_or_else(|| IntegrationError::Invalid("invalid protected tree entry".into()))?;
        let mut fields = metadata.split(' ');
        let (Some(mode), Some(kind), Some(object), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return Err(IntegrationError::Invalid(
                "invalid protected tree metadata".into(),
            ));
        };
        if path != ".intcad" && !path.starts_with(".intcad/") {
            continue;
        }
        entries.insert(
            path.into(),
            (mode.into(), kind.into(), object.into()),
        );
    }
    Ok(entries)
}

fn item_definition(
    git: &Git,
    tip: &str,
    id: &str,
) -> Result<(format::Item, Vec<u8>), IntegrationError> {
    let path = format::Item::path(id);
    let bytes = git.blob(tip, &path)?.ok_or_else(|| {
        IntegrationError::Invalid(format!("`{id}` has no definition at {tip}"))
    })?;
    let item = format::parse_item(&bytes)
        .map_err(|error| IntegrationError::Invalid(error.to_string()))?;
    if item.id != id {
        return Err(IntegrationError::Invalid(format!(
            "`{path}` is not the definition of `{id}`"
        )));
    }
    Ok((item, bytes))
}

/// An agent's integration may only bring Work Items record bytes that are exactly the current
/// definition on the record's own task branch. Existing records stay in place; an agent cannot
/// forge or rewrite one through a conflict choice or a contribution commit.
fn require_agent_work_record_provenance(
    git: &Git,
    candidate_tree: &str,
    target_tree: &str,
) -> Result<(), IntegrationError> {
    let candidate = protected_entries(git, candidate_tree)?;
    let target = protected_entries(git, target_tree)?;
    let mut owning: BTreeMap<String, BTreeMap<String, (String, String)>> = BTreeMap::new();
    let paths: std::collections::BTreeSet<&String> =
        candidate.keys().chain(target.keys()).collect();
    for path in paths {
        let candidate_entry = candidate.get(path);
        if candidate_entry == target.get(path) {
            continue;
        }
        let Some((mode, kind, object)) = candidate_entry else {
            return Err(IntegrationError::Invalid(format!(
                "automatic integration cannot delete protected project metadata or Work Items record `{path}`"
            )));
        };
        if kind != "blob" || !matches!(mode.as_str(), "100644" | "100755") {
            return Err(IntegrationError::Invalid(format!(
                "automatic integration cannot land non-regular protected entry `{path}`"
            )));
        }
        let Some(id) = work_record_id(path) else {
            return Err(IntegrationError::Invalid(format!(
                "automatic integration cannot change protected project metadata `{path}`"
            )));
        };
        let entry = (mode.clone(), object.clone());
        if !owning.contains_key(id) {
            let reference = format!("refs/heads/task/{id}");
            let Some(tip) = git.ref_target(&reference)? else {
                return Err(IntegrationError::Invalid(format!(
                    "automatic integration cannot introduce `{path}`; `{reference}` does not exist"
                )));
            };
            owning.insert(id.into(), work_record_entries(git, &tip)?);
        }
        if owning[id].get(path) != Some(&entry) {
            return Err(IntegrationError::Invalid(format!(
                "automatic integration cannot change `{path}`; only the exact definition on `refs/heads/task/{id}` may land"
            )));
        }
    }
    Ok(())
}

/// The task topology an agent may integrate. A contribution goes only to the task it was copied
/// from; a child ticket's task goes only to its parent goal; and a goal's task goes only to the
/// delivery target the goal recorded, as a review-only candidate.
fn require_agent_task_topology(
    git: &Git,
    source_ref: &str,
    target_ref: &str,
    source_tip: &str,
    target_tip: &str,
) -> Result<(), IntegrationError> {
    let general = || {
        IntegrationError::Invalid(
            "an agent integrates only its item's contribution into its own task, or a child ticket into its parent goal".into(),
        )
    };
    if let Some(target_id) = target_ref.strip_prefix("refs/heads/task/") {
        if target_id.is_empty()
            || target_id.contains('/')
            || format::safe_id(target_id).is_err()
        {
            return Err(general());
        }
        let contribution = format!("refs/heads/work/{target_id}/");
        if let Some(branch) = source_ref.strip_prefix(&contribution)
            && !branch.is_empty()
            && !branch.contains('/')
        {
            return Ok(());
        }
        let Some(source_id) = source_ref.strip_prefix("refs/heads/task/") else {
            return Err(general());
        };
        if source_id.is_empty()
            || source_id.contains('/')
            || source_id == target_id
            || format::safe_id(source_id).is_err()
        {
            return Err(general());
        }
        let (target_item, _) = item_definition(git, target_tip, target_id)?;
        let (source_item, _) = item_definition(git, source_tip, source_id)?;
        let is_child = source_item.kind == "ticket"
            && source_item
                .links
                .iter()
                .any(|link| link.rel == "parent" && link.id == target_id);
        if target_item.kind != "goal" || !is_child {
            return Err(general());
        }
        return Ok(());
    }

    let Some(source_id) = source_ref.strip_prefix("refs/heads/task/") else {
        return Err(IntegrationError::Invalid(
            "an agent may only review the goal's recorded delivery target".into(),
        ));
    };
    if source_id.is_empty() || source_id.contains('/') || format::safe_id(source_id).is_err() {
        return Err(IntegrationError::Invalid(
            "an agent may only review the goal's recorded delivery target".into(),
        ));
    }
    let (source_item, source_bytes) = item_definition(git, source_tip, source_id)?;
    if source_item.kind != "goal" {
        return Err(IntegrationError::Invalid(
            "an agent may only review the goal's recorded delivery target".into(),
        ));
    }
    let recorded = super::kinds::goal(&source_bytes)
        .map_err(|error| IntegrationError::Invalid(error.to_string()))?
        .delivery_target;
    if recorded.as_deref() != Some(target_ref) {
        return Err(IntegrationError::Invalid(
            "an agent may only review the goal's recorded delivery target".into(),
        ));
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

fn apply_mode(path: &Path, metadata: &std::fs::Metadata, private: bool) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut mode = metadata.permissions().mode();
        if private {
            mode = (mode & 0o755) | 0o600;
        }
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    }
    #[cfg(windows)]
    {
        // Windows has no Unix permission bits; private state is protected by its directory ACL.
        let _ = private;
        let mut permissions = std::fs::metadata(path)?.permissions();
        permissions.set_readonly(metadata.permissions().readonly());
        std::fs::set_permissions(path, permissions)?;
    }
    #[cfg(not(any(unix, windows)))]
    let _ = (path, metadata, private);
    Ok(())
}

/// The mode a new private state file gets, so the umask can never leave it group/world writable.
fn restrict_private_mode(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = std::fs::metadata(path)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode((metadata.permissions().mode() & 0o755) | 0o600))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// Write one file in a Git admin directory owned by this app, or in private Work Items state.
///
/// The caller has already proved the directory belongs to an app-owned worktree (`owned_worktree`)
/// or to `git.private`. This function re-checks that the directory itself is a real directory (no
/// symlink/reparse point), refuses a symlink/reparse target, writes through a same-directory
/// `create_new` temp file with no-follow flags, and renames it into place. It never follows an
/// existing link at the target.
pub(super) fn write_owned_file(
    git: &Git,
    directory: &Path,
    name: &str,
    bytes: &[u8],
    replace: bool,
) -> Result<(), IntegrationError> {
    safe_path(name).map_err(|error| IntegrationError::Invalid(error.to_string()))?;
    if name.contains('/') {
        return Err(IntegrationError::Invalid(format!("`{name}` is not a single file name")));
    }
    let common = std::fs::canonicalize(
        git.root().join(git.text(&["rev-parse", "--git-common-dir"])?),
    )
    .map_err(|error| IntegrationError::Io(error.to_string()))?;
    let common = crate::path::plain_path(&common)
        .map_err(|error| IntegrationError::Invalid(error.to_string()))?;
    let directory_real = std::fs::canonicalize(directory)
        .map_err(|error| IntegrationError::Io(format!("could not resolve `{}`: {error}", directory.display())))?;
    let directory_real = crate::path::plain_path(&directory_real)
        .map_err(|error| IntegrationError::Invalid(error.to_string()))?;
    if !directory_real.starts_with(common.join("worktrees"))
        && !directory_real.starts_with(common.join("intcad-work-items"))
    {
        return Err(IntegrationError::Invalid(
            "the state directory is outside this app's owned worktree administration".into(),
        ));
    }
    let private = directory_real.starts_with(common.join("intcad-work-items"));
    let metadata = std::fs::symlink_metadata(directory)
        .map_err(|error| IntegrationError::Io(error.to_string()))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() || metadata_is_reparse(&metadata) {
        return Err(IntegrationError::Invalid(format!(
            "the state directory `{}` is a symlink or reparse point",
            directory.display()
        )));
    }
    let target = directory.join(name);
    let existing = match std::fs::symlink_metadata(&target) {
        Ok(metadata) if metadata.file_type().is_symlink() || metadata_is_reparse(&metadata) => {
            return Err(IntegrationError::Invalid(format!(
                "the state file `{}` is a symlink or reparse point",
                target.display()
            )));
        }
        Ok(metadata) if !metadata.is_file() => {
            return Err(IntegrationError::Invalid(format!(
                "the state file `{}` is not a regular file",
                target.display()
            )));
        }
        Ok(_) if !replace => {
            return Err(IntegrationError::Invalid(format!(
                "the state file `{}` already exists",
                target.display()
            )));
        }
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(IntegrationError::Io(error.to_string())),
    };
    let temporary = directory.join(format!(".{name}.tmp-{}", format::new_id()));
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
    let write = (|| -> std::io::Result<()> {
        let mut file = options.open(&temporary)?;
        let metadata = file.metadata()?;
        #[cfg(windows)]
        if metadata_is_reparse(&metadata) || !metadata.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "the temporary state file is a reparse point",
            ));
        }
        #[cfg(not(windows))]
        if !metadata.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "the temporary state file is not a regular file",
            ));
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        if let Some(metadata) = &existing {
            apply_mode(&temporary, metadata, private)?;
        } else if private {
            restrict_private_mode(&temporary)?;
        }
        if !replace {
            // Create-only publish: a target that appears after the precheck makes `hard_link`
            // fail with AlreadyExists instead of being overwritten.
            std::fs::hard_link(&temporary, &target).map_err(|error| {
                if error.kind() != std::io::ErrorKind::AlreadyExists {
                    std::io::Error::new(
                        error.kind(),
                        format!(
                            "this folder's filesystem does not support hard links, which Work Items needs to create `{}` safely: {error}",
                            target.display()
                        ),
                    )
                } else {
                    error
                }
            })?;
            std::fs::remove_file(&temporary)?;
            return Ok(());
        }
        std::fs::rename(&temporary, &target)
    })();
    if let Err(error) = write {
        let _ = std::fs::remove_file(&temporary);
        return Err(IntegrationError::Io(format!(
            "could not write `{}`: {error}",
            target.display()
        )));
    }
    #[cfg(unix)]
    std::fs::File::open(directory)
        .and_then(|file| file.sync_all())
        .map_err(|error| IntegrationError::Io(error.to_string()))?;
    Ok(())
}

fn read_regular(path: &Path) -> Result<Vec<u8>, IntegrationError> {
    if !std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file()) {
        return Err(IntegrationError::Invalid(format!("expected a regular integration state file at `{}`", path.display())));
    }
    std::fs::read(path).map_err(|error| IntegrationError::Io(format!("could not read `{}`: {error}", path.display())))
}

pub(super) fn owned_worktree(git: &Git, path: &Path) -> Result<PathBuf, IntegrationError> {
    let invalid = || IntegrationError::Invalid("the pending worktree is missing or is not owned by this project".into());
    let canonical = |p: &Path| {
        std::fs::canonicalize(p)
            .map_err(|_| invalid())
            .and_then(|real| crate::path::plain_path(&real).map_err(|_| invalid()))
    };
    let expected_parent = canonical(git.git_dir())?.join("intcad-work-items/worktrees");
    let expected = expected_parent.join(path.file_name().ok_or_else(invalid)?);
    if canonical(path)? != expected || !std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) {
        return Err(invalid());
    }
    let pointer = read_regular(&path.join(".git"))?;
    let text = std::str::from_utf8(&pointer).map_err(|_| invalid())?;
    let pointer = text.trim_end_matches(['\r', '\n']).strip_prefix("gitdir: ").ok_or_else(invalid)?;
    let admin = canonical(&path.join(pointer))?;
    let common = canonical(&git.root().join(git.text(&["rev-parse", "--git-common-dir"])?))?;
    if admin.parent() != Some(common.join("worktrees").as_path()) {
        return Err(invalid());
    }
    let backlink = read_regular(&admin.join("gitdir"))?;
    let backlink = std::str::from_utf8(&backlink).map_err(|_| invalid())?.trim_end_matches(['\r', '\n']);
    if canonical(&admin.join(backlink))? != expected.join(".git") {
        return Err(invalid());
    }
    let common_pointer = read_regular(&admin.join("commondir"))?;
    let common_pointer = std::str::from_utf8(&common_pointer).map_err(|_| invalid())?.trim_end_matches(['\r', '\n']);
    if common_pointer.is_empty() || canonical(&admin.join(common_pointer))? != common
        || canonical(&path.join(run_text(path, &["rev-parse", "--git-common-dir"])?))? != common
        || canonical(Path::new(&run_text(path, &["rev-parse", "--show-toplevel"])?))? != expected
    {
        return Err(invalid());
    }
    Ok(admin)
}

fn index_digest(worktree: &Path, admin: &Path) -> Result<String, IntegrationError> {
    // Split-index contents can change without changing the main index file.
    let shared = run_text(worktree, &["rev-parse", "--shared-index-path"])?;
    if !shared.is_empty() {
        return Err(IntegrationError::Invalid("integration checkpoints do not support a split index".into()));
    }
    Ok(format!("{:x}", Sha256::digest(read_regular(&admin.join("index"))?)))
}

fn snapshot_id(snapshot: &Snapshot) -> Result<String, IntegrationError> {
    let bytes = serde_json::to_vec(snapshot).map_err(|error| IntegrationError::Io(error.to_string()))?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

fn snapshot(worktree: &Path, admin: &Path) -> Result<Snapshot, IntegrationError> {
    let mut merge = Vec::new();
    for name in ["HEAD", "MERGE_HEAD", "MERGE_MODE", "MERGE_MSG", "MERGE_AUTOSTASH", "AUTO_MERGE", "ORIG_HEAD"] {
        let path = admin.join(name);
        match std::fs::symlink_metadata(&path) {
            Ok(_) => merge.push(Some(format!("{:x}", Sha256::digest(read_regular(&path)?)))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => merge.push(None),
            Err(error) => return Err(IntegrationError::Io(error.to_string())),
        }
    }
    Ok(Snapshot { index: index_digest(worktree, admin)?, files: worktree_digest(worktree)?, merge })
}

fn worktree_digest(root: &Path) -> Result<String, IntegrationError> {
    fn scan(root: &Path, directory: &Path, digest: &mut Sha256) -> std::io::Result<()> {
        let mut entries = std::fs::read_dir(directory)?.collect::<Result<Vec<_>, _>>()?;
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            if directory == root && entry.file_name() == ".git" { continue; }
            let path = entry.path();
            let meta = std::fs::symlink_metadata(&path)?;
            let relative = path.strip_prefix(root).expect("scan stays under root");
            let name = relative.as_os_str().as_encoded_bytes();
            digest.update((name.len() as u64).to_le_bytes());
            digest.update(name);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                digest.update(meta.permissions().mode().to_le_bytes());
            }
            if meta.is_dir() {
                digest.update(b"d");
                scan(root, &path, digest)?;
            } else if meta.is_file() {
                digest.update(b"f");
                let mut file = std::fs::File::open(&path)?;
                let mut contents = Sha256::new();
                let mut buffer = [0; 65536];
                loop {
                    let n = file.read(&mut buffer)?;
                    if n == 0 { break; }
                    contents.update(&buffer[..n]);
                }
                digest.update(contents.finalize());
            } else if meta.is_symlink() {
                digest.update(b"l");
                let link = std::fs::read_link(&path)?;
                digest.update(Sha256::digest(link.as_os_str().as_encoded_bytes()));
            } else {
                return Err(std::io::Error::other(format!("unsupported scratch entry `{}`", path.display())));
            }
        }
        Ok(())
    }
    let mut digest = Sha256::new();
    scan(root, root, &mut digest).map_err(|error| IntegrationError::Io(format!("could not verify scratch files: {error}")))?;
    Ok(format!("{:x}", digest.finalize()))
}

fn resolve_ref(git: &Git, name: &str) -> Result<(String, String), IntegrationError> {
    let candidates = [
        name.to_string(),
        format!("refs/heads/{name}"),
        format!("refs/remotes/{name}"),
        format!("refs/heads/task/{name}"),
    ];
    for candidate in candidates {
        if (candidate.starts_with("refs/heads/") || candidate.starts_with("refs/remotes/"))
            && let Some(tip) = git.ref_target(&candidate)?
        {
            return Ok((candidate, tip));
        }
    }
    Err(IntegrationError::Missing(name.into()))
}

fn resolve_exact_ref(git: &Git, name: &str) -> Result<(String, String), IntegrationError> {
    if (name.starts_with("refs/heads/") || name.starts_with("refs/remotes/"))
        && let Some(tip) = git.ref_target(name)?
    {
        return Ok((name.into(), tip));
    }
    Err(IntegrationError::Missing(name.into()))
}

const WHOLE_FILE_EXTS: &[&str] = &["json", "zip", "7z", "tar", "gz"];

fn whole_file_extensions() -> impl Iterator<Item = &'static str> {
    solidcraft_io::DESIGN_EXTS.into_iter().chain([solidcraft_io::DRAWING_EXT]).chain(WHOLE_FILE_EXTS.iter().copied())
}

fn comparison_attributes(git: &Git, admin: &Path) -> Result<String, IntegrationError> {
    let path = admin.join("intcad-comparison-attributes");
    let mut rules = String::new();
    for ext in whole_file_extensions() {
        rules.push_str("*.");
        for letter in ext.chars() {
            if letter.is_ascii_alphabetic() {
                rules.extend(['[', letter, letter.to_ascii_uppercase(), ']']);
            } else {
                rules.push(letter);
            }
        }
        rules.push_str(" -merge\n");
    }
    // Work Item JSON records are not CAD model serializations.
    rules.push_str(".intcad/work-items/** merge\n");
    write_owned_file(git, admin, "intcad-comparison-attributes", rules.as_bytes(), true)?;
    let path = path.to_str().ok_or_else(|| IntegrationError::Invalid("the comparison attributes path is not UTF-8".into()))?;
    Ok(format!("core.attributesFile={path}"))
}

fn require_whole_files(git: &Git, base: &str, target: &str, source: &str, conflicts: &[Conflict]) -> Result<(), IntegrationError> {
    let paths = |tip: &str| -> Result<Vec<String>, IntegrationError> {
        let result = git.output(&["diff-tree", "-r", "-z", "--no-renames", "--name-only", base, tip])?;
        if !result.status.success() {
            return Err(IntegrationError::Invalid("could not verify CAD merge paths".into()));
        }
        let names = String::from_utf8(result.stdout).map_err(|_| IntegrationError::Invalid("a merge path is not UTF-8".into()))?;
        Ok(names.split_terminator('\0').map(str::to_owned).collect())
    };
    let source_paths: std::collections::BTreeSet<_> = paths(source)?.into_iter().collect();
    for path in paths(target)? {
        let protected = !path.starts_with(".intcad/work-items/") && Path::new(&path).extension().and_then(|ext| ext.to_str())
            .is_some_and(|ext| whole_file_extensions().any(|known| known.eq_ignore_ascii_case(ext)));
        if protected && source_paths.contains(&path)
            && git.tree_entry(target, &path)? != git.tree_entry(source, &path)?
            && !conflicts.iter().any(|conflict| conflict.path == path)
        {
            return Err(IntegrationError::Invalid(format!("`{path}` changed on both sides; configure Git to merge it as a whole file and reopen the comparison")));
        }
    }
    Ok(())
}

pub(super) fn require_safe_scratch_config(directory: &Path) -> Result<(), IntegrationError> {
    let entries = untrusted_configuration(directory, UNSAFE_SCRATCH_CONFIG).map_err(|_| {
        IntegrationError::Invalid("the comparison checkout has executable Git filters, merge drivers, or fsmonitor (or its configuration could not be checked)".into())
    })?;
    if let Some(entry) = entries.first() {
        return Err(IntegrationError::Invalid(format!(
            "the comparison checkout is not safe: {}",
            entry.refusal()
        )));
    }
    Ok(())
}

fn conflicts_in(worktree: &Path, git: &Git) -> Result<Vec<Conflict>, IntegrationError> {
    let output = run_in(worktree, &["ls-files", "-u", "-z"])?;
    if !output.status.success() {
        return Err(IntegrationError::Git(GitError::Repository(
            "`git ls-files -u` failed".into(),
        )));
    }
    let mut entries = Vec::new();
    for field in output.stdout.split(|byte| *byte == 0) {
        if field.is_empty() {
            continue;
        }
        let text = std::str::from_utf8(field).map_err(|_| {
            IntegrationError::Invalid("a conflicted path is not UTF-8; resolve it with Git before retrying".into())
        })?;
        let Some((meta, path)) = text.split_once('\t') else {
            continue;
        };
        let mut parts = meta.split_whitespace();
        let mode = parts.next().unwrap_or("");
        let object = parts.next().unwrap_or("");
        let stage: u8 = parts
            .next()
            .and_then(|stage| stage.parse().ok())
            .unwrap_or(0);
        let bytes = git.object_bytes(object).ok().flatten().unwrap_or_default();
        entries.push((
            path.to_string(),
            Stage {
                stage,
                mode: mode.into(),
                object: object.into(),
                bytes,
            },
        ));
    }
    let mut conflicts: Vec<Conflict> = Vec::new();
    for (path, stage) in entries {
        match conflicts.iter_mut().find(|conflict| conflict.path == path) {
            Some(conflict) => conflict.stages.push(stage),
            None => conflicts.push(Conflict {
                path,
                stages: vec![stage],
            }),
        }
    }
    Ok(conflicts)
}

fn run_in(directory: &Path, args: &[&str]) -> Result<std::process::Output, IntegrationError> {
    let directory = crate::path::plain_path(directory)
        .map_err(|error| IntegrationError::Invalid(error.to_string()))?;
    let mut no_hooks = std::ffi::OsString::from("core.hooksPath=");
    no_hooks.push(directory.join(".git").join("intcad-no-hooks"));
    crate::path::git_command_in(&directory)
        .map_err(|error| IntegrationError::Io(error.to_string()))?
        .arg("-c").arg(no_hooks)
        .args(["-c", "core.quotepath=false", "-c", "rerere.enabled=false", "-c", "rerere.autoupdate=false", "--no-pager"])
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_NO_LAZY_FETCH", "1")
        .output()
        .map_err(|error| IntegrationError::Io(format!("could not run `git`: {error}")))
}

pub(super) fn run_text(directory: &Path, args: &[&str]) -> Result<String, IntegrationError> {
    let output = run_in(directory, args)?;
    if !output.status.success() {
        return Err(IntegrationError::Git(GitError::Failed {
            command: args.join(" "),
            status: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_safe_scratch_config_names_repository_configuration() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        git.text(&["config", "--local", "filter.scratch.clean", "cat"]).unwrap();
        let error = require_safe_scratch_config(&root).unwrap_err().to_string();
        assert!(
            error.contains("local Git configuration defines `filter.scratch.clean`"),
            "{error}"
        );
        git.text(&["config", "--local", "--unset", "filter.scratch.clean"]).unwrap();
        require_safe_scratch_config(&root).unwrap();
    }

    pub(super) fn plant_admin_symlink(admin: &Path) -> Result<(), IntegrationError> {
        let Some(outside) = std::env::var_os("INTCAD_TEST_ADMIN_OUTSIDE") else {
            return Ok(());
        };
        let name = std::env::var("INTCAD_TEST_ADMIN_NAME").unwrap_or_else(|_| "intcad-integration-owner".into());
        let target = admin.join(name);
        let _ = std::fs::remove_file(&target);
        #[cfg(unix)]
        std::os::unix::fs::symlink(PathBuf::from(outside), target)
            .map_err(|error| IntegrationError::Io(error.to_string()))?;
        #[cfg(not(unix))]
        let _ = (outside, target);
        Ok(())
    }

    #[cfg(unix)]
    fn conflicting_repo(label: &str) -> (crate::work_items::test_support::Temp, PathBuf, Git) {
        let owner = crate::work_items::test_support::scratch_repo();
        let root = owner.to_path_buf();
        let git = Git::open(&root).unwrap();
        std::fs::write(root.join("first.txt"), b"base\n").unwrap();
        git.text(&["add", "--", "first.txt"]).unwrap();
        git.text(&["commit", "-qm", "base"]).unwrap();
        git.text(&["switch", "-q", "-c", "incoming"]).unwrap();
        std::fs::write(root.join("first.txt"), b"incoming\n").unwrap();
        git.text(&["commit", "-qam", "incoming"]).unwrap();
        git.text(&["switch", "-q", "main"]).unwrap();
        std::fs::write(root.join("first.txt"), b"current\n").unwrap();
        git.text(&["commit", "-qam", "current"]).unwrap();
        let _ = label;
        (owner, root, git)
    }

    #[cfg(unix)]
    #[test]
    fn integration_start_refuses_a_symlink_at_the_owner_marker() {
        let (_owner, root, _git) = conflicting_repo("integration-owner-symlink");
        let outside = crate::work_items::test_support::Temp::new("integration-owner-outside");
        std::fs::create_dir_all(&outside).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::integrate::tests::integration_start_symlink_child"])
            .env("INTCAD_TEST_ADMIN_OUTSIDE", &outside)
            .env("INTCAD_TEST_ADMIN_NAME", "intcad-integration-owner")
            .env("INTCAD_TEST_INTEGRATION_ROOT", &root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(std::fs::read_dir(&outside).unwrap().next().is_none());
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "launched by integration_start_refuses_a_symlink_at_the_owner_marker"]
    fn integration_start_symlink_child() {
        let root = PathBuf::from(std::env::var_os("INTCAD_TEST_INTEGRATION_ROOT").unwrap());
        if Integration::start(&root, "incoming", "main").is_ok() {
            panic!("a symlinked owner marker must refuse integration start");
        }
    }

    #[cfg(unix)]
    #[test]
    fn admin_marker_symlinks_are_refused_without_writing_outside() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let admin = git.private("worktrees/admin-fixture").unwrap();
        let outside = crate::work_items::test_support::Temp::new("admin-outside");
        std::fs::create_dir_all(&outside).unwrap();
        for (name, replace) in [
            ("intcad-integration-owner", false),
            ("intcad-comparison-attributes", true),
        ] {
            let target = admin.join(name);
            let _ = std::fs::remove_file(&target);
            std::os::unix::fs::symlink(&outside, &target).unwrap();
            let error = write_owned_file(&git, &admin, name, b"state\n", replace).unwrap_err();
            assert!(
                error.to_string().contains("symlink") || error.to_string().contains("reparse"),
                "{name}: {error}"
            );
            assert!(
                std::fs::read_dir(&outside).unwrap().next().is_none(),
                "{name}: nothing is written through the link"
            );
            std::fs::remove_file(&target).unwrap();
        }
    }

    #[test]
    fn third_choice_mode_follows_the_conflict_stage_for_an_absent_file() {
        let stage = |stage: u8, mode: &str| Stage {
            stage, mode: mode.into(), object: "a".repeat(40), bytes: Vec::new(),
        };
        let conflict = |stages| Conflict { path: "script.sh".into(), stages };
        assert_eq!(third_choice_mode(&conflict(vec![stage(1, "100755"), stage(3, "100755")])), Some("100755"));
        assert_eq!(third_choice_mode(&conflict(vec![stage(1, "100644"), stage(2, "100644")])), Some("100644"));
        assert_eq!(third_choice_mode(&conflict(vec![stage(1, "120000")])), None, "links carry no regular mode");
        assert_eq!(third_choice_mode(&conflict(vec![])), None);
    }

    #[cfg(unix)]
    #[test]
    fn admin_replace_keeps_the_existing_file_mode() {        use std::os::unix::fs::PermissionsExt;
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let admin = git.private("worktrees/admin-mode").unwrap();
        write_owned_file(&git, &admin, "state", b"one", false).unwrap();
        let path = admin.join("state");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        write_owned_file(&git, &admin, "state", b"two", true).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[cfg(windows)]
    #[test]
    fn windows_reparse_attribute_predicate_matches_the_flag() {
        assert!(reparse_attributes(0x0000_0400));
        assert!(!reparse_attributes(0));
    }
}
