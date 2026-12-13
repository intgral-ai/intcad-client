//! Receipt-bound Tickets writes. Workers can prepare objects, not publish refs.

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Output,
    sync::Arc,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use super::{
    Git, Lock, action, deliver, format,
    git::{DefinitionRefError, GitError, RefUpdate},
    git_history_process::capture_history_output,
    panel_definition,
};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum DeliveryChange {
    Undo,
    Restore {
        version: DeliveryVersion,
        path: String,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryVersion {
    Delivery,
    TargetParent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Request {
    #[serde(skip)]
    pub id: String,
    pub context: String,
    pub generation: String,
    pub item: String,
    pub target: String,
    pub tip: String,
    pub commit: String,
    pub receipt_path: String,
    #[serde(skip)]
    pub receipt_parent: String,
    #[serde(skip)]
    pub receipt_undone: bool,
    pub actor: String,
    #[serde(skip)]
    pub trailers: String,
    #[serde(flatten)]
    pub operation: DeliveryChange,
}

#[derive(Clone, Debug, Serialize)]
pub struct DeliveryParent {
    pub number: u32,
    pub commit: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DeliveryFile {
    pub mode: String,
    pub object: String,
}

/// What a host test asks the next real delivery-change publication to report instead of its
/// verified result. The Git write still happens; only the reported outcome changes.
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ForcedOutcome {
    Uncertain,
    NeedsRecovery,
}

#[cfg(any(test, feature = "test-support"))]
static TEST_FORCE_OUTCOMES: std::sync::Mutex<std::collections::BTreeMap<PathBuf, ForcedOutcome>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

#[cfg(any(test, feature = "test-support"))]
pub(super) fn test_force_next_outcome(root: &Path, outcome: ForcedOutcome) {
    TEST_FORCE_OUTCOMES.lock().expect("test forced delivery outcomes").insert(root.to_owned(), outcome);
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DeliveryPathChange {
    pub path: String,
    pub before: Option<DeliveryFile>,
    pub after: Option<DeliveryFile>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryChangePreview {
    pub id: String,
    #[serde(flatten)]
    pub(super) request: Request,
    pub parents: Vec<DeliveryParent>,
    pub paths: Vec<DeliveryPathChange>,
    pub source_commit: Option<String>,
    pub checkout_ref: Option<String>,
    pub checkout_tip: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DeliveryChangeOutcome {
    Recorded {
        target: String,
        commit: String,
        /// Files installed in this window's checked-out target; empty for another checkout.
        #[serde(skip)]
        paths: Vec<String>,
    },
    NoChange,
    Conflict {
        paths: Vec<String>,
    },
    Stale,
    Limited,
    Refused {
        error: super::PageError,
        /// Set only for Git's missing-author-identity refusal; the page offers the one form.
        identity: bool,
    },
    /// Never retry this automatically: only the caller can inspect the live ref.
    Uncertain {
        target: String,
        commit: String,
        error: super::PageError,
    },
    /// The ref moved but the publication journal or checkout is still incomplete. This is not
    /// success: the page shows `incomplete` with Recover.
    RecordedNeedsRecovery {
        target: String,
        commit: String,
        error: super::PageError,
    },
}

pub(super) fn refused(reason: super::RefusalReason, error: impl Into<String>) -> DeliveryChangeOutcome {
    DeliveryChangeOutcome::Refused {
        error: super::PageError::refused(reason, error),
        identity: false,
    }
}

fn invalid(message: impl Into<String>) -> GitError {
    GitError::Repository(message.into())
}

/// A budget exhaustion is the typed slow outcome on every path, never a generic refusal that
/// happens to carry the slow text.
fn typed_slow(outcome: DeliveryChangeOutcome) -> DeliveryChangeOutcome {
    match outcome {
        DeliveryChangeOutcome::Refused { error, .. }
            if error.situation() == super::Situation::Slow => DeliveryChangeOutcome::Limited,
        other => other,
    }
}

impl From<GitError> for DeliveryChangeOutcome {
    fn from(error: GitError) -> Self {
        match error {
            GitError::ReadLimited => Self::Limited,
            GitError::Identity(message) => Self::Refused {
                error: super::PageError::new(
                    super::Situation::Identity,
                    format!("Git has no author identity: {message}"),
                ),
                identity: true,
            },
            _ => DeliveryChangeOutcome::Refused {
                error: super::PageError::of_git_read(&error),
                identity: false,
            },
        }
    }
}

pub struct DeliveryChangePreviewJob {
    pub(super) git: Git,
    pub(super) request: Request,
    pub(super) flight: Arc<()>,
}

pub struct DeliveryChangePreviewCompletion {
    pub(super) request: Request,
    pub(super) result: Result<Review, DeliveryChangeOutcome>,
    pub(super) _flight: Arc<()>,
}

pub(super) struct Review {
    pub view: DeliveryChangePreview,
}

impl DeliveryChangePreviewJob {
    pub fn run(self) -> DeliveryChangePreviewCompletion {
        let result = preview(&self.git, &self.request).map_err(typed_slow);
        DeliveryChangePreviewCompletion {
            request: self.request,
            result,
            _flight: self.flight,
        }
    }

    pub fn unavailable(self) -> DeliveryChangePreviewCompletion {
        DeliveryChangePreviewCompletion {
            request: self.request,
            result: Err(DeliveryChangeOutcome::Refused {
                error: super::PageError::unknown("the delivery preview worker is unavailable"),
                identity: false,
            }),
            _flight: self.flight,
        }
    }
}

pub struct DeliveryChangeConfirmJob {
    pub(super) git: Git,
    pub(super) review: Review,
    pub(super) mainline: Option<u32>,
    pub(super) flight: Arc<()>,
}

pub struct DeliveryChangeConfirmCompletion {
    pub(super) request: Request,
    pub(super) result: Result<Prepared, DeliveryChangeOutcome>,
    pub(super) _flight: Arc<()>,
}

/// One owner-admitted delivery change publication. It keeps the single delivery flight until the
/// owner has reconciled its result, so no preview or second confirmation can start meanwhile.
pub struct DeliveryChangePublicationJob {
    pub(super) git: Git,
    pub(super) request: Request,
    pub(super) prepared: Option<Prepared>,
    pub(super) flight: Arc<()>,
    /// The checkout that admitted this publication, carried to completion for its hold.
    pub(super) root: PathBuf,
}

pub struct DeliveryChangePublicationCompletion {
    pub(super) request: Request,
    pub(super) result: DeliveryChangeOutcome,
    pub(super) root: PathBuf,
    pub(super) _flight: Arc<()>,
}

impl DeliveryChangePublicationJob {
    /// The checkout admitted with this publication.
    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    /// The subject is fixed when this publication is admitted.
    pub fn write(&self) -> DeliveryChangeWrite {
        DeliveryChangeWrite::from_request(&self.request)
    }

    pub(super) fn new(git: Git, request: Request, prepared: Prepared, flight: Arc<()>) -> Self {
        let root = git.root().to_owned();
        Self { git, request, prepared: Some(prepared), flight, root }
    }

    pub fn run(self) -> DeliveryChangePublicationCompletion {
        self.run_checked(|| Ok(()))
    }

    pub fn run_checked(mut self, admit: impl FnOnce() -> Result<(), action::ActionError>) -> DeliveryChangePublicationCompletion {
        let prepared = self.prepared.take().expect("one admitted delivery publication");
        DeliveryChangePublicationCompletion {
            request: self.request,
            result: publish_checked(&self.git, prepared, admit),
            root: self.root,
            _flight: self.flight,
        }
    }

    /// The worker stopped after admission. Reconcile the lost result as uncertain; a
    /// preparation with no candidate does not claim a change commit.
    pub fn unavailable(&self) -> DeliveryChangePublicationCompletion {
        let result = DeliveryChangeOutcome::Uncertain {
            target: self.request.target.clone(),
            commit: self.prepared.as_ref().and_then(|prepared| prepared.commit.clone()).unwrap_or_default(),
            error: super::PageError::incomplete("the delivery publication worker stopped"),
        };
        DeliveryChangePublicationCompletion {
            request: self.request.clone(), result, root: self.root.clone(), _flight: self.flight.clone(),
        }
    }
}

impl DeliveryChangeConfirmCompletion {
    /// The local branch this confirmation will publish to, for the owner's live guard.
    pub fn target(&self) -> &str {
        &self.request.target
    }
}

impl DeliveryChangePublicationCompletion {
    /// The checkout that admitted this publication, for the owner's hold and reload.
    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    /// What this confirmation was about, as the owner knows it before the typed outcome is
    /// consumed. The commit is the receipt's delivery commit, not the new change commit.
    pub fn write(&self) -> DeliveryChangeWrite {
        DeliveryChangeWrite::from_request(&self.request)
    }
}

/// A delivery-change confirmation's subject, kept beside its typed outcome so the owner can
/// report what was written without reading Git or the page again.
#[derive(Clone, Debug)]
pub struct DeliveryChangeWrite {
    pub item: String,
    pub target: String,
    pub receipt_commit: String,
    pub receipt_path: String,
    pub operation: DeliveryChange,
    pub tip: String,
}

impl DeliveryChangeWrite {
    fn from_request(request: &Request) -> Self {
        Self {
            item: request.item.clone(),
            target: request.target.clone(),
            receipt_commit: request.commit.clone(),
            receipt_path: request.receipt_path.clone(),
            operation: request.operation.clone(),
            tip: request.tip.clone(),
        }
    }
}

pub(super) struct Prepared {
    review: Review,
    commit: Option<String>,
}

impl DeliveryChangeConfirmJob {
    pub fn run(self) -> DeliveryChangeConfirmCompletion {
        self.run_checked(|| Ok(()))
    }

    pub fn run_checked(self, admit: impl FnOnce() -> Result<(), action::ActionError>) -> DeliveryChangeConfirmCompletion {
        let request = self.review.view.request.clone();
        let result = prepare_checked(&self.git, self.review, self.mainline, admit);
        DeliveryChangeConfirmCompletion {
            request,
            result,
            _flight: self.flight,
        }
    }

    pub fn unavailable(self) -> DeliveryChangeConfirmCompletion {
        DeliveryChangeConfirmCompletion {
            request: self.review.view.request,
            result: Err(DeliveryChangeOutcome::Refused {
                error: super::PageError::unknown("the delivery confirmation worker is unavailable"),
                identity: false,
            }),
            _flight: self.flight,
        }
    }
}

fn checkout(git: &Git) -> Result<(Option<String>, String), GitError> {
    let output = git.output(&["symbolic-ref", "--quiet", "--no-recurse", "HEAD"])?;
    let reference = match output.status.code() {
        Some(0) => {
            let reference = std::str::from_utf8(&output.stdout)
                .map_err(|_| invalid("invalid checkout ref"))?
                .trim_end();
            let resolved = git.text(&["symbolic-ref", "--quiet", "HEAD"])?;
            if !reference.starts_with("refs/heads/") || resolved != reference {
                return Err(invalid("the active checkout points to a symbolic alias"));
            }
            Some(reference.to_owned())
        }
        Some(1) if output.stderr.is_empty() => None,
        _ => return Err(invalid("could not inspect the active checkout ref")),
    };
    Ok((reference, git.resolve("HEAD^{commit}")?))
}

fn direct(git: &Git, target: &str, tip: &str) -> Result<bool, GitError> {
    Ok(git
        .direct_history_branches(target)?
        .iter()
        .any(|(name, oid)| name == target && oid == tip))
}

fn unchanged(git: &Git, view: &DeliveryChangePreview) -> Result<bool, GitError> {
    Ok(git.live_location_matches()?
        && direct(git, &view.request.target, &view.request.tip)?
        && checkout(git)? == (view.checkout_ref.clone(), view.checkout_tip.clone()))
}

fn require_delivery_target(git: &Git, target: &str) -> Result<(), GitError> {
    let branch = target.strip_prefix("refs/heads/").unwrap_or(target);
    for entry in git.worktrees()? {
        if entry.branch.as_deref() == Some(target)
            && !super::contribution::same_path(&entry.path, git.root())
        {
            return Err(invalid(format!(
                "`{branch}` is open in {}; deliver from the window that has it open",
                entry.path.display()
            )));
        }
    }
    Ok(())
}

fn preview(git: &Git, request: &Request) -> Result<Review, DeliveryChangeOutcome> {
    use DeliveryChangeOutcome::{NoChange, Stale};
    let read = git.bounded_history(false);
    if !read.live_location_matches()? || !direct(&read, &request.target, &request.tip)? {
        return Err(Stale);
    }
    let (checkout_ref, checkout_tip) = checkout(&read)?;
    // The native history generation already verified this receipt at this
    // exact immutable tip. Do not replay historical text merges in a preview:
    // history's verifier may need external scratch, while preview must not.
    if matches!(request.operation, DeliveryChange::Undo) && request.receipt_undone {
        return Err(NoChange);
    }
    let revisions = read.parents(&request.commit)?;
    let ([parent] | [parent, _]) = revisions.as_slice() else {
        return Err(refused(
            super::RefusalReason::CannotUndo,
            "the verified delivery does not have a supported parent list",
        ));
    };
    if parent != &request.receipt_parent {
        return Err(Stale);
    }
    let inverse = delta(&read, &request.commit, parent)?;
    let (paths, source_commit) = match &request.operation {
        DeliveryChange::Undo => {
            for entry in &inverse {
                safe_regular_change(entry)?;
                regular_file(&read, &request.tip, &entry.path)?;
            }
            (inverse, None)
        }
        DeliveryChange::Restore { version, path } => {
            safe_path(path)?;
            if !inverse.iter().any(|entry| &entry.path == path) {
                return Err(refused(super::RefusalReason::SelectItem, "choose a file changed by this delivery"));
            }
            let source = match version {
                DeliveryVersion::Delivery => &request.commit,
                DeliveryVersion::TargetParent => parent,
            };
            let after = regular_file(&read, source, path)?
                .ok_or_else(|| refused(super::RefusalReason::ItemUnavailable, "the chosen version does not contain this regular file"))?;
            let before = regular_file(&read, &request.tip, path)?;
            (
                vec![DeliveryPathChange {
                    path: path.clone(),
                    before,
                    after: Some(after),
                }],
                Some(source.clone()),
            )
        }
    };
    let view = DeliveryChangePreview {
        id: request.id.clone(),
        request: request.clone(),
        parents: revisions
            .into_iter()
            .enumerate()
            .map(|(index, commit)| DeliveryParent {
                number: index as u32 + 1,
                commit,
            })
            .collect(),
        paths,
        source_commit,
        checkout_ref,
        checkout_tip,
    };
    if !unchanged(&read, &view)? {
        return Err(Stale);
    }
    // History can always be read while checked out; a write review may target this window's
    // own checkout, but not another worktree's.
    require_delivery_target(&read, &request.target)?;
    Ok(Review { view })
}

fn safe_path(path: &str) -> Result<(), DeliveryChangeOutcome> {
    action::safe_path(path).map_err(|error| refused(super::RefusalReason::InvalidInput, error.to_string()))
}

fn is_regular(file: &DeliveryFile) -> bool {
    matches!(file.mode.as_str(), "100644" | "100755")
}

fn safe_regular_change(entry: &DeliveryPathChange) -> Result<(), DeliveryChangeOutcome> {
    safe_path(&entry.path)?;
    if !entry.before.iter().chain(&entry.after).all(is_regular) {
        return Err(invalid(format!("`{}` is not a regular file", entry.path)).into());
    }
    Ok(())
}

fn regular_file(git: &Git, commit: &str, path: &str) -> Result<Option<DeliveryFile>, GitError> {
    for (end, _) in path.match_indices('/') {
        if git
            .tree_entry(commit, &path[..end])?
            .is_some_and(|(mode, _)| mode != "040000")
        {
            return Err(invalid(format!(
                "`{path}` crosses a non-directory path in the selected tree"
            )));
        }
    }
    match git.tree_entry(commit, path)? {
        Some((mode, object)) if matches!(mode.as_str(), "100644" | "100755") => {
            Ok(Some(DeliveryFile { mode, object }))
        }
        None => Ok(None),
        _ => Err(invalid(format!(
            "`{path}` is not a regular file in the selected tree"
        ))),
    }
}

pub(super) fn delta(git: &Git, from: &str, to: &str) -> Result<Vec<DeliveryPathChange>, GitError> {
    let args = [
        "diff-tree",
        "--no-commit-id",
        "-r",
        "-z",
        "--raw",
        "--no-abbrev",
        "--no-renames",
        from,
        to,
    ];
    let output = git.output(&args)?;
    let malformed = || invalid("could not read the exact Git tree delta");
    if !output.status.success() || !output.stderr.is_empty() {
        return Err(invalid(format!(
            "could not read the exact Git tree delta: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let text = std::str::from_utf8(&output.stdout).map_err(|_| malformed())?;
    if !text.is_empty() && !text.ends_with('\0') {
        return Err(malformed());
    }
    let mut fields = text.split_terminator('\0');
    let mut paths = Vec::new();
    while let Some(header) = fields.next() {
        if paths.len() == 256 {
            return Err(GitError::ReadLimited);
        }
        let path = fields.next().ok_or_else(malformed)?;
        let mut meta = header
            .strip_prefix(':')
            .ok_or_else(malformed)?
            .split_ascii_whitespace();
        let [
            Some(old_mode),
            Some(new_mode),
            Some(old_oid),
            Some(new_oid),
            Some(_),
            None,
        ] = std::array::from_fn(|_| meta.next())
        else {
            return Err(malformed());
        };
        let file = |mode: &str, object: &str| {
            (mode != "000000").then(|| DeliveryFile {
                mode: mode.into(),
                object: object.into(),
            })
        };
        paths.push(DeliveryPathChange {
            path: path.into(),
            before: file(old_mode, old_oid),
            after: file(new_mode, new_oid),
        });
    }
    Ok(paths)
}

fn write_admission(git: &Git, target: &str, until: Instant) -> Result<(), GitError> {
    let checked_out = action::current_ref(git, target);
    let idle = if checked_out {
        action::require_checkout_idle(git, action::CheckoutAdmission::HoldingLock)
    } else {
        action::require_no_unfinished_action_bounded(git, until)
    };
    idle.map_err(|error| match error {
        action::ActionError::Git(error) => error,
        other => invalid(other.to_string()),
    })?;
    if let Err(error) = panel_definition::available(git) {
        if action::checkout_operation_active(git).map_err(|error| GitError::CheckoutRead(error.to_string()))? {
            let dirty = git.blocking_status().map_err(|error| GitError::CheckoutRead(error.to_string()))?;
            return Err(GitError::UnfinishedChanges(format!(
                "the project folder is in an unfinished merge, rebase or conflict state ({}); finish or undo it outside IntCAD",
                action::status_list(&dirty)
            )));
        }
        return Err(invalid(error.to_string()));
    }
    require_delivery_target(git, target)?;
    if action::bounded_worktree_operation_owns(git, target, until)
        .map_err(|error| invalid(error.to_string()))?
    {
        return Err(invalid(
            "the delivery target belongs to an in-progress rebase or bisect",
        ));
    }
    Ok(())
}

#[cfg(test)]
fn prepare(git: &Git, review: Review, mainline: Option<u32>) -> Result<Prepared, DeliveryChangeOutcome> {
    prepare_checked(git, review, mainline, || Ok(()))
}

fn prepare_checked(
    git: &Git,
    review: Review,
    mainline: Option<u32>,
    admit: impl FnOnce() -> Result<(), action::ActionError>,
) -> Result<Prepared, DeliveryChangeOutcome> {
    use DeliveryChangeOutcome::Stale;
    let view = &review.view;
    let request = &view.request;
    let until = Instant::now() + Duration::from_secs(60);
    let read = git.bounded_reads(until, 2048);
    if !unchanged(&read, view)? {
        return Err(Stale);
    }
    #[cfg(feature = "test-support")]
    super::panel::park_before_change_lock(&read, false);
    let _lock = Lock::acquire(&read).map_err(|error| invalid(error.to_string()))?;
    write_admission(&read, &request.target, until)?;
    if !unchanged(&read, view)? {
        return Err(Stale);
    }
    if matches!(request.operation, DeliveryChange::Restore { .. })
        && view.paths[0].before == view.paths[0].after
    {
        return Ok(Prepared {
            review,
            commit: None,
        });
    }
    admit().map_err(|error| DeliveryChangeOutcome::Refused { error: super::PageError::of_action(&error), identity: false })?;
    let scratch = PrivateGit::create(&read, until)?;
    let message = match &request.operation {
        DeliveryChange::Undo => {
            scratch.checked(
                ["checkout", "--detach", &request.tip],
                "check out the pinned tip in the private repository",
            )?;
            let mut args = vec!["revert", "--no-commit", "--strategy=ort", "-Xno-renames"];
            if mainline.is_some() {
                args.extend(["--mainline", "1"]);
            }
            args.push(&request.commit);
            let output = scratch.run(args, true)?;
            if !output.status.success() {
                return Err(scratch.revert_error(&output)?);
            }
            format!(
                "Work Items: undo delivery {}\n\nWork-Items-Reverts: {}\n{}",
                request.commit,
                request.commit,
                request.trailers
            )
        }
        DeliveryChange::Restore { .. } => {
            let change = &view.paths[0];
            let file = change
                .after
                .as_ref()
                .expect("review pins a regular source file");
            let base_tree = read.commit_tree(&request.tip)?;
            scratch.checked(
                ["read-tree", &base_tree],
                "read the target tree into the private index",
            )?;
            let entry = format!("{},{},{}", file.mode, file.object, change.path);
            scratch.checked(
                ["update-index", "--add", "--cacheinfo", &entry],
                "copy the pinned file entry into the private index",
            )?;
            format!(
                "Work Items: restore one file from {}\n\n{}",
                view.source_commit
                    .as_deref()
                    .expect("restore pins a source"),
                request.trailers
            )
        }
    };
    let tree = scratch.checked(["write-tree"], "write the prepared tree")?;
    if read.commit_tree(&request.tip)? == tree {
        return Ok(Prepared {
            review,
            commit: None,
        });
    }
    // No ref is written by commit-tree. Disable configured signing programs.
    // Publication is a different owner-only phase.
    read.require_identity().map_err(DeliveryChangeOutcome::from)?;
    let commit = read.text(&[
        "commit-tree",
        &tree,
        "-p",
        &request.tip,
        "--no-gpg-sign",
        "-m",
        &message,
    ])?;
    if read.parents(&commit)? != [request.tip.clone()] || read.commit_tree(&commit)? != tree {
        return Err(refused(super::RefusalReason::TryAgain, "could not verify the prepared delivery change"));
    }
    match &request.operation {
        DeliveryChange::Restore { .. } if delta(&read, &request.tip, &commit)? == view.paths => {}
        DeliveryChange::Undo
            if deliver::has_inverse_delta(&read, &commit, &request.commit).map_err(
                |error| match error {
                    deliver::DeliveryError::Git(error) => DeliveryChangeOutcome::from(error),
                    _ => DeliveryChangeOutcome::Refused {
                        error: super::PageError::new(super::Situation::from(&error), error.to_string()),
                        identity: error.is_identity(),
                    },
                },
            )? => {}
        _ => {
            return Err(refused(
                super::RefusalReason::TryAgain,
                "the prepared commit did not exactly match the reviewed change",
            ));
        }
    }
    Ok(Prepared {
        review,
        commit: Some(commit),
    })
}

/// A detached checkout with completely independent Git config/index/worktree
/// registration. A linked revert worktree would inherit merge/filter config
/// and local attributes; do not use one for untrusted repository content.
struct PrivateGit {
    path: PathBuf,
    objects: PathBuf,
    until: Instant,
}

impl PrivateGit {
    fn create(git: &Git, until: Instant) -> Result<Self, GitError> {
        let plain = |path: std::path::PathBuf| {
            crate::path::plain_path(&path).map_err(|error| scratch_io(std::io::Error::new(std::io::ErrorKind::InvalidInput, error.to_string())))
        };
        let temp = plain(std::env::temp_dir().canonicalize().map_err(scratch_io)?)?;
        let common = plain(
            git.root()
                .join(git.text(&["rev-parse", "--git-common-dir"])?)
                .canonicalize()
                .map_err(scratch_io)?,
        )?;
        let objects = plain(
            git.root()
                .join(git.text(&["rev-parse", "--git-path", "objects"])?)
                .canonicalize()
                .map_err(scratch_io)?,
        )?;
        if temp.starts_with(git.root())
            || temp.starts_with(git.git_dir())
            || temp.starts_with(&common)
            || temp.starts_with(&objects)
        {
            return Err(invalid(
                "preparing a delivery change requires a temporary directory outside the repository",
            ));
        }
        let object_format = git.text(&["rev-parse", "--show-object-format"])?;
        let format = match object_format.as_str() {
            "sha1" => "--object-format=sha1",
            "sha256" => "--object-format=sha256",
            _ => return Err(invalid("unsupported Git object format")),
        };
        let path = temp.join(format!("intcad-delivery-{}", format::new_id()));
        let builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        let mut builder = builder;
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&path).map_err(scratch_io)?;
        let scratch = Self {
            path,
            objects,
            until,
        };
        if !scratch
            .run(["init", "--quiet", "--template=", format], false)?
            .status
            .success()
        {
            return Err(invalid(
                "could not initialize the private delivery repository",
            ));
        }
        Ok(scratch)
    }

    fn run<I: IntoIterator<Item = S>, S: AsRef<OsStr>>(
        &self,
        args: I,
        shared_objects: bool,
    ) -> Result<Output, GitError> {
        let mut git = crate::path::git_command_in(&self.path)
            .map_err(|error| GitError::Repository(error.to_string()))?;
        // In particular, ignore injected config, templates, alternate object
        // paths and tracing destinations. Never consult system/global config.
        for (name, _) in std::env::vars_os() {
            if name
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("GIT_")
            {
                git.env_remove(name);
            }
        }
        let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
        git.env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", null)
            .env("GIT_ATTR_NOSYSTEM", "1")
            .env("GIT_ALLOW_PROTOCOL", "")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_AUTHOR_NAME", "IntCAD")
            .env("GIT_AUTHOR_EMAIL", "intcad@localhost")
            .env("GIT_COMMITTER_NAME", "IntCAD")
            .env("GIT_COMMITTER_EMAIL", "intcad@localhost")
            .env("LC_ALL", "C")
            .args([
                "--no-pager",
                "--no-replace-objects",
                "-c",
                "core.quotepath=true",
                "-c",
                "core.protectNTFS=true",
                "-c",
                "core.protectHFS=true",
                "-c",
                "core.attributesFile=",
                "-c",
                "gc.auto=0",
                "-c",
                "maintenance.auto=false",
                "-c",
                "rerere.enabled=false",
                "-c",
                "submodule.recurse=false",
                "-c",
                "commit.gpgSign=false",
            ])
            .args(args);
        if shared_objects {
            git.env("GIT_OBJECT_DIRECTORY", &self.objects);
        }
        capture_history_output(&mut git, 256 * 1024, self.until)
    }

    fn checked<const N: usize>(
        &self,
        args: [&str; N],
        operation: &str,
    ) -> Result<String, GitError> {
        let output = self.run(args, true)?;
        if !output.status.success() {
            return Err(invalid(format!(
                "Git could not {operation}: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        Ok(std::str::from_utf8(&output.stdout)
            .map_err(|_| invalid("invalid private Git output"))?
            .trim_end()
            .to_owned())
    }

    fn revert_error(&self, output: &Output) -> Result<DeliveryChangeOutcome, GitError> {
        let unmerged = self.checked(
            ["ls-files", "--unmerged", "-z"],
            "list private revert conflicts",
        )?;
        let mut paths = std::collections::BTreeSet::new();
        for row in unmerged.split_terminator('\0') {
            let (_, path) = row
                .split_once('\t')
                .ok_or_else(|| invalid("invalid private Git conflict entry"))?;
            if paths.len() == 256 {
                return Err(GitError::ReadLimited);
            }
            paths.insert(path.to_owned());
        }
        Ok(if paths.is_empty() {
            refused(
                super::RefusalReason::CannotUndo,
                format!(
                    "Git could not prepare a clean undo: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                ),
            )
        } else {
            DeliveryChangeOutcome::Conflict {
                paths: paths.into_iter().collect(),
            }
        })
    }
}

impl Drop for PrivateGit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn scratch_io(error: std::io::Error) -> GitError {
    invalid(format!("could not use private delivery scratch: {error}"))
}

#[cfg(test)]
fn publish(git: &Git, prepared: Prepared) -> DeliveryChangeOutcome {
    publish_checked(git, prepared, || Ok(()))
}

fn publish_checked(git: &Git, prepared: Prepared, admit: impl FnOnce() -> Result<(), action::ActionError>) -> DeliveryChangeOutcome {
    let outcome = publish_checked_with_ack(git, prepared, |result| result, admit).unwrap_or_else(Into::into);
    forced_outcome(git.root(), outcome)
}

/// Host tests: report the next verified publication as unverifiable or as needing recovery,
/// keeping the Git write and its hold. Mirror of the goal publication test hook.
fn forced_outcome(root: &Path, outcome: DeliveryChangeOutcome) -> DeliveryChangeOutcome {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(forced) = TEST_FORCE_OUTCOMES.lock().expect("test forced delivery outcomes").remove(root)
        && let DeliveryChangeOutcome::Recorded { target, commit, .. } = outcome
    {
        return match forced {
            ForcedOutcome::Uncertain => DeliveryChangeOutcome::Uncertain {
                target,
                commit,
                error: super::PageError::interrupted("the delivery change result could not be verified"),
            },
            ForcedOutcome::NeedsRecovery => DeliveryChangeOutcome::RecordedNeedsRecovery {
                target,
                commit,
                error: super::PageError::incomplete("the delivery change tests need recovery"),
            },
        };
    }
    let _ = root;
    outcome
}

#[cfg(test)]
fn publish_with_ack(
    git: &Git,
    prepared: Prepared,
    receive: impl FnOnce(Result<(), DefinitionRefError>) -> Result<(), DefinitionRefError>,
) -> Result<DeliveryChangeOutcome, GitError> {
    publish_checked_with_ack(git, prepared, receive, || Ok(()))
}

fn publish_checked_with_ack(
    git: &Git,
    prepared: Prepared,
    receive: impl FnOnce(Result<(), DefinitionRefError>) -> Result<(), DefinitionRefError>,
    admit: impl FnOnce() -> Result<(), action::ActionError>,
) -> Result<DeliveryChangeOutcome, GitError> {
    use DeliveryChangeOutcome::{Recorded, Stale, Uncertain};
    let Prepared { review, commit } = prepared;
    let view = &review.view;
    let request = &view.request;
    let until = Instant::now() + Duration::from_secs(60);
    let read = git.bounded_reads(until, 2048);
    if !unchanged(&read, view)? {
        return Ok(Stale);
    }
    #[cfg(feature = "test-support")]
    super::panel::park_before_change_lock(&read, true);
    let _lock = Lock::acquire(&read).map_err(|error| invalid(error.to_string()))?;
    // The publication below uses the caller's unbounded handle, not this bounded read handle.
    // Its repository-fact cache may predate the lock, so clear it on the handle that publishes.
    git.clear_facts();
    write_admission(&read, &request.target, until)?;
    let Some(commit) = commit else {
        return Ok(if unchanged(&read, view)? {
            DeliveryChangeOutcome::NoChange
        } else {
            Stale
        });
    };
    let update = RefUpdate {
        name: request.target.clone(),
        new: commit.clone(),
        old: request.tip.clone(),
    };
    // A target checked out in this window is installed through the publication journal; another
    // checkout was already refused by `write_admission`. Other Git clients do not honor the
    // Work Items lock, so confirmation requires exclusive repository editing access.
    let checked_out = action::current_ref(&read, &request.target);
    if let Err(error) = admit() {
        return Ok(DeliveryChangeOutcome::Refused { error: super::PageError::of_action(&error), identity: false });
    }
    let (ack, paths) = if checked_out {
        let mut may_have_written = false;
        match action::publish_target_tracked(git, update.clone(), &[], || {
            may_have_written = true;
            Ok(())
        }) {
            Ok(publication) => (receive(Ok(())), publication.paths),
            Err(error) => {
                let dirty = match &error {
                    action::ActionError::Dirty(_) => Some(GitError::UnrecordedChanges(error.to_string())),
                    action::ActionError::OtherChanges(_) => Some(GitError::OtherChanges(error.to_string())),
                    action::ActionError::UnfinishedChanges(_) => Some(GitError::UnfinishedChanges(error.to_string())),
                    _ => None,
                };
                let error = dirty.unwrap_or_else(|| match error {
                    action::ActionError::Git(error) => error,
                    other => GitError::Repository(other.to_string()),
                });
                let error = if may_have_written {
                    DefinitionRefError::PossiblyCommitted(error)
                } else {
                    DefinitionRefError::BeforeCommit(error)
                };
                (receive(Err(error)), Vec::new())
            }
        }
    } else {
        (receive(
            read.publish_definition_ref_bounded(&update, &view.checkout_tip, until, || {
                if !unchanged(&read, view)? {
                    return Err(invalid("the target or checkout changed during publication"));
                }
                write_admission(&read, &request.target, until)
            }),
        ), Vec::new())
    };
    let target = update.name;
    let old = view.request.tip.clone();
    // Recovery takes the writer lock; this function's admission lock must be released first.
    drop(_lock);
    let checked_out_outcome = |git: &Git| -> Result<DeliveryChangeOutcome, GitError> {
        match super::action::finish_checked_out_publication(git, &target, &old, &commit) {
            Ok(super::action::PublicationCompletion::Complete { paths }) => {
                Ok(Recorded { target: target.clone(), commit: commit.clone(), paths })
            }
            Ok(super::action::PublicationCompletion::NeedsRecovery) => {
                Ok(DeliveryChangeOutcome::RecordedNeedsRecovery {
                    target: target.clone(),
                    commit: commit.clone(),
                    error: super::PageError::incomplete(
                        "the delivery ref advanced but its checkout or journal needs recovery",
                    ),
                })
            }
            Err(error) => Ok(Uncertain {
                target: target.clone(), commit: commit.clone(),
                error: super::PageError::interrupted(error.to_string()),
            }),
        }
    };
    Ok(match ack {
        Err(DefinitionRefError::BeforeCommit(_))
            if unchanged(&read, view).is_ok_and(|same| !same) =>
        {
            Stale
        }
        Err(DefinitionRefError::BeforeCommit(error)) => error.into(),
        Err(DefinitionRefError::PossiblyCommitted(error)) => {
            if git.ref_published(&target, &commit).unwrap_or(false) {
                if checked_out { checked_out_outcome(git)? }
                else { Recorded { target, commit, paths: Vec::new() } }
            } else {
                Uncertain { target, commit, error: super::PageError::interrupted(error.to_string()) }
            }
        }
        // A checked-out publication must prove its journal, index and work tree even when the
        // ref already names the published commit; a `direct` ref alone is not success there.
        Ok(()) if checked_out => checked_out_outcome(git)?,
        Ok(()) if direct(&read, &target, &commit).unwrap_or(false) => Recorded { target, commit, paths },
        Ok(()) if git.ref_published(&target, &commit).unwrap_or(false) => {
            Recorded { target, commit, paths: Vec::new() }
        }
        Ok(()) => Uncertain {
            target,
            commit,
            error: super::PageError::interrupted(
                "Git acknowledged publication but the exact ref could not be verified",
            ),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::action::{PublicationCompletion, finish_checked_out_publication};

    fn publication_child_revision(root: &std::path::Path) -> (String, String, String) {
        let git = Git::open(root).unwrap();
        std::fs::write(root.join("model.txt"), b"old\n").unwrap();
        git.text(&["add", "model.txt"]).unwrap();
        git.text(&["commit", "-qm", "old model"]).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let tree = git.tree_from(Some(&base), &[("model.txt".into(), Some(b"new\n".to_vec()))]).unwrap();
        let incoming = git.commit_object(&tree, &[base.clone()], "incoming\n").unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::action::tests::interrupt_publication_child"])
            .env("INTCAD_TEST_ACTION_ROOT", root)
            .env("INTCAD_TEST_ACTION_STOP", "publication-ref")
            .env("INTCAD_TEST_PUBLICATION_REVISION", &incoming)
            .status().unwrap();
        assert_eq!(status.code(), Some(77), "the publication was not interrupted after its ref moved");
        (base, incoming, "model.txt".into())
    }

    #[test]
    fn a_checked_out_publication_with_a_changed_checkout_is_not_recorded_though_the_ref_is_direct() {
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        std::fs::write(root.join("model.txt"), b"base\n").unwrap();
        git.text(&["add", "model.txt"]).unwrap();
        git.text(&["commit", "-qm", "base"]).unwrap();
        let base = git.resolve("HEAD").unwrap();
        std::fs::write(root.join("model.txt"), b"delivered\n").unwrap();
        git.text(&["add", "model.txt"]).unwrap();
        git.text(&["commit", "-qm", "delivery"]).unwrap();
        let delivery = git.resolve("HEAD").unwrap();
        let target = "refs/heads/main";
        let request = Request {
            id: "id".into(), context: "1".into(), generation: "1".into(), item: "item".into(),
            target: target.into(), tip: delivery.clone(), commit: delivery.clone(),
            receipt_path: "path".into(), receipt_parent: base, receipt_undone: false,
            actor: "actor".into(), operation: DeliveryChange::Undo,
            trailers: crate::work_items::Actor::human("actor").unwrap().trailers(),
        };
        let prepared = prepare(&git, preview(&git, &request).unwrap(), None).unwrap();
        assert!(prepared.commit.is_some(), "the undo prepares a real commit");
        super::super::git::reset_test_fact_clear_count();
        let handle_clears = git.test_clear_count();
        let outcome = publish_with_ack(&git, prepared, |actual| {
            actual.expect("the checked-out publication succeeded");
            // The ref is now the exact published commit, so a `direct` ref check is true. A file
            // changed after the write must still make this a needs-recovery result, never success.
            std::fs::write(root.join("model.txt"), b"changed after publication\n").unwrap();
            Ok(())
        }).unwrap();
        assert!(super::super::git::test_fact_clear_count() >= 2,
            "the publication handle's repository facts were not cleared under the lock");
        assert!(git.test_clear_count() > handle_clears,
            "the exact publication handle did not clear its own repository facts; only a split bounded-read handle did");
        assert!(
            matches!(outcome, DeliveryChangeOutcome::RecordedNeedsRecovery { .. }),
            "a checked-out publication skipped its checkout verification: {outcome:?}"
        );
    }

    #[test]
    fn a_left_publication_journal_recovers_on_a_bounded_handle() {
        let root = super::super::test_support::scratch_repo();
        let (_base, _incoming, path) = publication_child_revision(&root);
        let git = crate::work_items::Git::open_bounded(
            &root,
            std::time::Instant::now() + std::time::Duration::from_secs(60),
            2048,
        ).unwrap();
        let outcomes = crate::work_items::recover(&git).unwrap();
        let installed = outcomes.iter().find_map(|outcome| match outcome {
            crate::work_items::Recovery::PublicationCompleted { paths, .. } => Some(paths.clone()),
            _ => None,
        }).expect("the interrupted checkout reports installed paths");
        assert_eq!(installed, vec![path.clone()], "recovery reports the relative installed path");
        assert_eq!(std::fs::read(root.join(&path)).unwrap(), b"new\n");
    }

    #[test]
    fn a_publication_with_a_left_journal_recovers_before_reporting_recorded() {
        let root = super::super::test_support::scratch_repo();
        let (_base, _incoming, path) = publication_child_revision(&root);
        let git = Git::open(&root).unwrap();
        // The journal names the old and new commits; recover must retire it.
        let journal_dir = git.private_read_path("journal");
        let journal_path = std::fs::read_dir(&journal_dir).unwrap().next().unwrap().unwrap().path();
        let journal: serde_json::Value = serde_json::from_slice(&std::fs::read(&journal_path).unwrap()).unwrap();
        let old = journal["publication"]["old"].as_str().unwrap().to_owned();
        let new = journal["publication"]["new"].as_str().unwrap().to_owned();
        assert_eq!(git.resolve("HEAD").unwrap(), new);
        let completion = finish_checked_out_publication(&git, "refs/heads/main", &old, &new).unwrap();
        assert!(matches!(completion, PublicationCompletion::Complete { .. }), "{completion:?}");
        assert!(!journal_path.exists(), "the recovered journal was left in place");
        assert_eq!(std::fs::read(root.join(&path)).unwrap(), b"new\n");
    }

    #[test]
    fn a_publication_with_a_mismatched_checkout_needs_recovery_and_recovery_fixes_it() {
        let root = super::super::test_support::scratch_repo();
        let (_base, _incoming, path) = publication_child_revision(&root);
        let git = Git::open(&root).unwrap();
        let journal_dir = git.private_read_path("journal");
        let journal_path = std::fs::read_dir(&journal_dir).unwrap().next().unwrap().unwrap().path();
        let journal: serde_json::Value = serde_json::from_slice(&std::fs::read(&journal_path).unwrap()).unwrap();
        let old = journal["publication"]["old"].as_str().unwrap().to_owned();
        let new = journal["publication"]["new"].as_str().unwrap().to_owned();
        std::fs::write(root.join(&path), b"mismatch\n").unwrap();
        assert!(matches!(
            finish_checked_out_publication(&git, "refs/heads/main", &old, &new).unwrap(),
            PublicationCompletion::NeedsRecovery
        ));
        std::fs::write(root.join(&path), b"new\n").unwrap();
        assert!(matches!(
            finish_checked_out_publication(&git, "refs/heads/main", &old, &new).unwrap(),
            PublicationCompletion::Complete { .. }
        ));
    }

    #[test]
    fn panel_delivery_change_lost_ack_is_recorded_after_a_fresh_ref_check() {
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let (checkout_ref, checkout_tip) = checkout(&git).unwrap();
        let target = "refs/heads/history-change-test";
        git.text(&["update-ref", target, &head]).unwrap();
        let tree = git
            .tree_from(
                Some(&head),
                &[("model.txt".into(), Some(b"prepared".to_vec()))],
            )
            .unwrap();
        let commit = git
            .definition_commit(&tree, &head, "prepared delivery change")
            .unwrap();
        let request = Request {
            id: "test".into(),
            context: "1".into(),
            generation: "1".into(),
            item: "item".into(),
            target: target.into(),
            tip: head,
            commit: checkout_tip.clone(),
            receipt_path: "test".into(),
            receipt_parent: String::new(),
            receipt_undone: false,
            actor: "reviewer".into(),
            trailers: crate::work_items::Actor::human("reviewer").unwrap().trailers(),
            operation: DeliveryChange::Undo,
        };
        let view = DeliveryChangePreview {
            id: request.id.clone(),
            request,
            parents: vec![],
            paths: vec![],
            source_commit: None,
            checkout_ref,
            checkout_tip,
        };
        let prepared = Prepared {
            review: Review { view },
            commit: Some(commit.clone()),
        };
        super::super::git::set_test_facts_disabled(false);
        super::super::git::reset_test_spawn_count();
        let outcome = publish_with_ack(&git, prepared, |actual| {
            actual.expect("real Git committed the transaction");
            Err(DefinitionRefError::PossiblyCommitted(invalid(
                "fixture lost the acknowledgement",
            )))
        })
        .unwrap();
        assert!(
            matches!(outcome, DeliveryChangeOutcome::Recorded { target: reported, commit: candidate, .. }
            if reported == target && candidate == commit)
        );
        assert_eq!(git.resolve(target).unwrap(), commit);
        eprintln!("undo publish spawns: {}", super::super::git::test_spawn_count());
    }

    #[test]
    fn undo_prepare_and_publish_keep_their_spawn_budget() {
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        std::fs::write(root.join("model.txt"), b"base\n").unwrap();
        git.text(&["add", "model.txt"]).unwrap();
        git.text(&["commit", "-qm", "base"]).unwrap();
        let base = git.resolve("HEAD").unwrap();
        std::fs::write(root.join("model.txt"), b"delivered\n").unwrap();
        git.text(&["add", "model.txt"]).unwrap();
        git.text(&["commit", "-qm", "delivery"]).unwrap();
        let delivery = git.resolve("HEAD").unwrap();
        let target = "refs/heads/undo-target";
        git.text(&["update-ref", target, &delivery]).unwrap();
        let request = Request {
            id: "id".into(), context: "1".into(), generation: "1".into(), item: "item".into(),
            target: target.into(), tip: delivery.clone(), commit: delivery.clone(),
            receipt_path: "path".into(), receipt_parent: base, receipt_undone: false,
            actor: "actor".into(), operation: DeliveryChange::Undo,
            trailers: crate::work_items::Actor::human("actor").unwrap().trailers(),
        };
        let review = preview(&git, &request).unwrap();
        super::super::git::reset_test_spawn_count();
        let prepared = prepare(&git, review, None).unwrap();
        let prepare_spawns = super::super::git::test_spawn_count();
        super::super::git::set_test_spawn_cost(Duration::from_millis(200));
        let slow_preview = preview(&git, &request).unwrap();
        assert!(prepare(&git, slow_preview, None).is_ok(),
            "undo prepare must finish at 200 ms per Git spawn");
        let timeout_review = preview(&git, &request).unwrap();
        super::super::git::set_test_spawn_cost(Duration::from_secs(2));
        assert!(matches!(prepare(&git, timeout_review, None), Err(DeliveryChangeOutcome::Limited)),
            "an exhausted budget must be the typed slow outcome");
        super::super::git::set_test_spawn_cost(Duration::ZERO);
        super::super::git::reset_test_spawn_count();
        let outcome = publish(&git, prepared);
        let publish_spawns = super::super::git::test_spawn_count();
        eprintln!("undo prepare spawns: {prepare_spawns} publish spawns: {publish_spawns}");
        assert!(matches!(outcome, DeliveryChangeOutcome::Recorded { .. }), "{outcome:?}");
        assert!(prepare_spawns > 0 && prepare_spawns <= 48, "undo prepare spawn count grew: {prepare_spawns}");
        assert!(publish_spawns > 0 && publish_spawns <= 51, "undo publish spawn count grew: {publish_spawns}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn windows_unsafe_name_in_old_history_is_explicitly_refused_for_undo_and_restore() {
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let path = "a:b.sc";
        let tree = git.tree_from(Some(&base), &[(path.into(), Some(b"legacy bytes".to_vec()))]).unwrap();
        let delivery = git.commit_object(&tree, &[base.clone()], "legacy delivery").unwrap();
        let target = "refs/heads/legacy";
        git.text(&["update-ref", target, &delivery]).unwrap();
        let request = Request {
            id: "test".into(), context: "1".into(), generation: "1".into(), item: "item".into(),
            target: target.into(), tip: delivery.clone(), commit: delivery,
            receipt_path: "path".into(), receipt_parent: base, receipt_undone: false,
            actor: "actor".into(), operation: DeliveryChange::Undo,
            trailers: crate::work_items::Actor::human("actor").unwrap().trailers(),
        };
        action::tests::without_checkout_writes(&git, || {
            for operation in [DeliveryChange::Undo,
                DeliveryChange::Restore { version: DeliveryVersion::Delivery, path: path.into() }]
            {
                let request = Request { operation, ..request.clone() };
                let Err(DeliveryChangeOutcome::Refused { error, .. }) = preview(&git, &request)
                    else { panic!("the legacy path must be refused before publication") };
                assert_eq!(error.refusal(), Some(crate::work_items::RefusalReason::InvalidInput));
                assert_eq!(error.action(), crate::work_items::Action::None);
                assert!(error.details().contains(path) && error.details().contains("not a safe repository-relative path"), "{error}");
            }
        });
    }
}
