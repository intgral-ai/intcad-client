//! Start a contribution copy of one Work Item without the Git CLI.
//!
//! A contribution is one new branch, `refs/heads/work/<item>/<uuid>`, whose start commit
//! has exactly the task tip's tree and the task tip as its only parent. The person's label
//! travels in the start commit's trailer, and `git worktree add` gives them a normal project
//! checkout to open in a new window. Planning is read-only; only [`start_contribution`]
//! writes a ref and a worktree.

use std::fmt;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::action::{self, ActionError};
use super::actor::Actor;
use super::format;
use super::git::{Git, GitError, RefUpdate};
use super::lock::{Lock, LockError};
use super::policy::{self, Change};
use super::store::{StoreError, WorkItems};

/// Why a contribution could not be planned or started.
#[derive(Debug)]
pub enum ContributionError {
    /// The project or item could not be read.
    Store(StoreError),
    /// Git was unavailable or refused the command.
    Git(GitError),
    /// The action boundary refused the start commit or ref.
    Action(ActionError),
    /// The task branch moved since the person saw it.
    Stale(String),
    /// The request is not valid for this checkout.
    Refused { reason: super::RefusalReason, message: String },
}

impl fmt::Display for ContributionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => write!(f, "{error}"),
            Self::Git(error) => write!(f, "{error}"),
            Self::Action(error) => write!(f, "{error}"),
            Self::Stale(message) => write!(f, "{message}"),
            Self::Refused { message, .. } => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for ContributionError {}

impl ContributionError {
    /// Whether the refusal is Git having no author identity, through any wrapping layer.
    pub fn is_identity(&self) -> bool {
        match self {
            Self::Store(error) => error.is_identity(),
            Self::Git(error) => error.is_identity(),
            Self::Action(error) => error.is_identity(),
            Self::Stale(_) | Self::Refused { .. } => false,
        }
    }
}

impl From<StoreError> for ContributionError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}
impl From<GitError> for ContributionError {
    fn from(error: GitError) -> Self {
        Self::Git(error)
    }
}
impl From<ActionError> for ContributionError {
    fn from(error: ActionError) -> Self {
        Self::Action(error)
    }
}
impl From<LockError> for ContributionError {
    fn from(error: LockError) -> Self {
        Self::Action(ActionError::Lock(error))
    }
}

fn refused(reason: super::RefusalReason, message: impl Into<String>) -> ContributionError {
    ContributionError::Refused { reason, message: message.into() }
}

fn stale(message: impl Into<String>) -> ContributionError {
    ContributionError::Stale(message.into())
}

/// What starting a contribution would write, before anything is written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContributionPlan {
    pub item: String,
    pub key: Option<String>,
    pub task_ref: String,
    pub task_tip: String,
    pub label: String,
    pub directory: PathBuf,
    pub reference: String,
}

/// The contribution copy a person can open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContributionStarted {
    pub reference: String,
    pub start_commit: String,
    pub directory: PathBuf,
    pub design: PathBuf,
}

/// An existing contribution worktree a row may open, resolved from Git's registration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContributionCopy {
    pub directory: PathBuf,
    pub design: PathBuf,
}

/// One plan request, correlated by the native page. `directory` is the folder the person edited
/// (or `None` for the proposed default); the plan validates exactly what they see.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ContributionPlanRequest {
    pub request: String,
    pub context: String,
    pub item: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<PathBuf>,
}

/// One start request, correlated by the native page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ContributionStartRequest {
    pub request: String,
    pub context: String,
    pub item: String,
    pub label: String,
    pub directory: PathBuf,
    pub task_tip: String,
    #[serde(skip)]
    pub(super) actor: Actor,
}

/// Read-only plan work for a background worker.
pub struct ContributionPlanJob {
    git: Git,
    request: ContributionPlanRequest,
}

/// The plan result, returned to the native owner.
pub struct ContributionPlanCompletion {
    pub(super) request: ContributionPlanRequest,
    pub(super) result: Result<ContributionPlan, ContributionError>,
}

impl ContributionPlanJob {
    pub fn new(git: Git, request: ContributionPlanRequest) -> Self {
        Self { git, request }
    }

    pub fn request(&self) -> &ContributionPlanRequest {
        &self.request
    }

    pub fn run(self) -> ContributionPlanCompletion {
        let result = plan_contribution(
            &self.git,
            &self.request.item,
            &self.request.label,
            self.request.directory.as_deref(),
        );
        ContributionPlanCompletion { request: self.request, result }
    }
}

/// The start write for a background worker. The worker has no publication authority beyond
/// the exact plan it built from the request; the native owner checks the live checkout and
/// account before this completion is accepted.
pub struct ContributionStartJob {
    git: Git,
    request: ContributionStartRequest,
}

pub struct ContributionStartCompletion {
    pub(super) request: ContributionStartRequest,
    pub(super) result: Result<ContributionStarted, ContributionError>,
    may_have_written: bool,
}

impl ContributionStartCompletion {
    pub fn may_have_written(&self) -> bool {
        self.may_have_written
    }
}

impl ContributionStartJob {
    pub fn new(git: Git, request: ContributionStartRequest) -> Self {
        Self { git, request }
    }

    pub fn request(&self) -> &ContributionStartRequest {
        &self.request
    }

    pub fn root(&self) -> &Path {
        self.git.root()
    }

    pub fn run(self) -> ContributionStartCompletion {
        self.run_verified(|_| true)
    }

    /// The native worker checks the checkout it captured before taking the writer lock
    /// and again after the store is opened, before creating any Git objects or refs.
    pub fn run_verified(self, verify: impl Fn(&Path) -> bool) -> ContributionStartCompletion {
        let mut may_have_written = false;
        let result = (|| {
            let task_ref = WorkItems::task_ref_for(&self.request.item);
            let current = self.git.ref_target(&task_ref)?;
            if current.as_deref() != Some(self.request.task_tip.as_str()) {
                return Err(stale(
                    "the task branch moved since the copy was shown; refresh Tickets before starting a contribution",
                ));
            }
            let plan = plan_contribution(
                &self.git,
                &self.request.item,
                &self.request.label,
                Some(&self.request.directory),
            )?;
            start_contribution_tracked(&self.git, &self.request.actor, &plan, None,
                |git, directory, branch| git.worktree_add_branch(directory, branch),
                || may_have_written = true,
                verify,
            )
        })();
        ContributionStartCompletion { request: self.request, result, may_have_written }
    }
}

/// Validate and propose a contribution. This reads Git and the filesystem only.
pub fn plan_contribution(
    git: &Git,
    item_id: &str,
    label: &str,
    directory: Option<&Path>,
) -> Result<ContributionPlan, ContributionError> {
    plan_contribution_with_design(git, item_id, label, directory, None)
}

/// Plan with the design the caller will open. When `design` is given, exactly that
/// project-relative file must be in the task version; the manifest's first design is only
/// required when the caller names none.
pub fn plan_contribution_with_design(
    git: &Git,
    item_id: &str,
    label: &str,
    directory: Option<&Path>,
    design: Option<&str>,
) -> Result<ContributionPlan, ContributionError> {
    format::safe_id(item_id).map_err(|error| refused(super::RefusalReason::ItemUnavailable, error.to_string()))?;
    let label = clean_label(label)?;
    let task_ref = WorkItems::task_ref_for(item_id);
    let task_tip = git
        .ref_target(&task_ref)?
        .ok_or_else(|| refused(super::RefusalReason::ItemUnavailable, "the Work Item has no local task branch to contribute to"))?;
    let store = WorkItems::open(git.root())?;
    let item = store.load_at(item_id, &task_tip)?;
    match design {
        Some(design) => {
            recorded_design(git, &task_tip, design)?;
        }
        None => {
            primary_design(git, &task_tip)?;
        }
    }
    let mut uuid = format::new_id();
    let mut reference = format!("refs/heads/work/{item_id}/{uuid}");
    let mut free = false;
    for _ in 0..16 {
        if git.ref_target(&reference)?.is_none() {
            free = true;
            break;
        }
        uuid = format::new_id();
        reference = format!("refs/heads/work/{item_id}/{uuid}");
    }
    if !free {
        return Err(refused(super::RefusalReason::TryAgain, "could not find a free contribution branch name; try again"));
    }
    let (directory, _) = match directory {
        Some(directory) => validate_directory(git, directory)?,
        None => {
            let proposal = default_directory(git.root(), &label, &uuid)?;
            validate_directory(git, &proposal)?
        }
    };
    Ok(ContributionPlan {
        item: item_id.into(),
        key: item.key,
        task_ref,
        task_tip,
        label,
        directory,
        reference,
    })
}

/// Create the contribution branch and its worktree. The plan is re-validated under the writer
/// lock; the new ref is created only if absent and removed again if the worktree cannot be added.
pub fn start_contribution(
    git: &Git,
    actor: &Actor,
    plan: &ContributionPlan,
) -> Result<ContributionStarted, ContributionError> {
    start_contribution_with(git, actor, plan, |git, directory, branch| {
        git.worktree_add_branch(directory, branch)
    })
}

pub fn start_contribution_checked(
    git: &Git, actor: &Actor, plan: &ContributionPlan, authorized: impl Fn() -> bool,
) -> Result<ContributionStarted, ContributionError> {
    start_contribution_checked_at(git, actor, plan, None, authorized)
}

/// Start the copy on the goal's recorded design (or the manifest's first when none is given).
pub fn start_contribution_checked_at(
    git: &Git, actor: &Actor, plan: &ContributionPlan, design: Option<&str>, authorized: impl Fn() -> bool,
) -> Result<ContributionStarted, ContributionError> {
    start_contribution_tracked(git, actor, plan, design, |git, directory, branch| {
        git.worktree_add_branch(directory, branch)
    }, || {}, |_| authorized())
}

fn start_contribution_with(
    git: &Git,
    actor: &Actor,
    plan: &ContributionPlan,
    add_worktree: impl FnOnce(&Git, &Path, &str) -> Result<(), GitError>,
) -> Result<ContributionStarted, ContributionError> {
    start_contribution_tracked(git, actor, plan, None, add_worktree, || {}, |_| true)
}

fn start_contribution_tracked(
    git: &Git,
    actor: &Actor,
    plan: &ContributionPlan,
    requested_design: Option<&str>,
    add_worktree: impl FnOnce(&Git, &Path, &str) -> Result<(), GitError>,
    begin: impl FnOnce(),
    verify: impl Fn(&Path) -> bool,
) -> Result<ContributionStarted, ContributionError> {
    format::safe_id(&plan.item).map_err(|error| refused(super::RefusalReason::ItemUnavailable, error.to_string()))?;
    let label = clean_label(&plan.label)?;
    let canonical_task = WorkItems::task_ref_for(&plan.item);
    if plan.task_ref != canonical_task {
        return Err(refused(super::RefusalReason::CheckoutChanged, "the plan names a different Work Item task branch"));
    }
    let prefix = format!("refs/heads/work/{}/", plan.item);
    if !plan.reference.starts_with(&prefix)
        || plan.reference[prefix.len()..].is_empty()
        || plan.reference[prefix.len()..].contains('/')
    {
        return Err(refused(super::RefusalReason::InvalidInput, "the contribution branch name is not one Work Item contribution"));
    }
    git.text(&["check-ref-format", &plan.reference])?;
    // A cheap first look, so an obviously bad folder is refused before taking the writer lock.
    validate_directory(git, &plan.directory)?;
    #[cfg(test)]
    tests::before_lock_gate();
    if !verify(git.root()) {
        return Err(refused(super::RefusalReason::CheckoutChanged, "the project checkout changed before creating the contribution"));
    }
    let _lock = Lock::acquire(git)?;
    policy::authorize(actor, &Change::StartContribution { label: &label })
        .map_err(|refusal| refused(super::RefusalReason::ContributionLabel, refusal.to_string()))?;
    // The folder is re-validated under the lock. Between the first look and this point another
    // start may have created and registered its worktree here; that copy must be left alone.
    let (directory, existed) = validate_directory(git, &plan.directory)?;
    action::require_checkout_idle(git, action::CheckoutAdmission::HoldingLock)?;
    if git.is_partial_clone()? {
        return Err(refused(super::RefusalReason::ProjectUnavailable, "starting a contribution requires a complete local repository"));
    }
    let configuration = git.unsafe_configuration()?;
    if !configuration.is_empty() {
        return Err(ContributionError::Action(ActionError::UnsafeConfiguration(configuration)));
    }
    git.require_identity()?;
    let current = git.ref_target(&plan.task_ref)?;
    match current {
        Some(tip) if tip == plan.task_tip => {}
        Some(_) => {
            return Err(stale(
                "the task branch moved since the copy was shown; refresh Tickets before starting a contribution",
            ));
        }
        None => return Err(refused(super::RefusalReason::ItemUnavailable, "the Work Item has no local task branch to contribute to")),
    }
    let store = WorkItems::open(git.root())?;
    if !verify(store.git().root()) {
        return Err(refused(super::RefusalReason::CheckoutChanged, "the project checkout changed before creating the contribution"));
    }
    let item = store.load_at(&plan.item, &plan.task_tip)?;
    if item.key != plan.key {
        return Err(stale(
            "the Work Item changed since the copy was planned; refresh Tickets before starting a contribution",
        ));
    }
    let design = match requested_design {
        Some(design) => recorded_design(git, &plan.task_tip, design)?,
        None => primary_design(git, &plan.task_tip)?,
    };
    if git.ref_target(&plan.reference)?.is_some() {
        return Err(refused(
            super::RefusalReason::AlreadyDone,
            format!("the contribution branch `{}` already exists; plan again", plan.reference),
        ));
    }
    let tree = git.commit_tree(&plan.task_tip)?;
    let message = format!(
        "Work Items: start contribution\n\nIntCAD-Contribution-Label: {label}\n{}",
        actor.trailers()
    );
    if super::action::require_write_admission(git).is_err() {
        return Err(refused(super::RefusalReason::CheckoutChanged, "the original writer or checkout changed before starting the contribution"));
    }
    let commit = git.definition_commit(&tree, &plan.task_tip, &message)?;
    if git.parents(&commit)? != [plan.task_tip.as_str()]
        || git.commit_tree(&commit)? != tree
    {
        return Err(ContributionError::Action(ActionError::Verification(
            "the start commit does not hold the task tip's tree and only parent".into(),
        )));
    }
    // Expected-absent: `update-ref` refuses to overwrite any contribution branch.
    // A crash between this ref and `worktree add` leaves an orphan contribution branch with no
    // checkout. That is tracked, not auto-repaired: the row is still listed (the label comes from
    // the start commit) but offers no Open, because no registered worktree exists for it.
    if !verify(git.root()) {
        return Err(refused(super::RefusalReason::CheckoutChanged, "the original writer or checkout changed before starting the contribution"));
    }
    begin();
    #[cfg(any(test, feature = "test-support"))]
    before_contribution_ref();
    if super::action::require_write_admission(git).is_err() {
        return Err(refused(super::RefusalReason::CheckoutChanged, "the original writer or checkout changed before starting the contribution"));
    }
    git.update_ref(&RefUpdate {
        name: plan.reference.clone(),
        new: commit.clone(),
        old: "0".repeat(commit.len()),
    })?;
    #[cfg(any(test, feature = "test-support"))]
    after_contribution_ref();
    let branch = plan
        .reference
        .strip_prefix("refs/heads/")
        .ok_or_else(|| refused(super::RefusalReason::ItemUnavailable, "the contribution branch is not a local branch"))?;
    let design_path = directory.join(&design);
    let checkout_check = || -> Result<(), String> {
        let root = std::fs::symlink_metadata(&directory).map_err(|error| {
            format!("the contribution checkout `{}` cannot be inspected: {error}", directory.display())
        })?;
        if !root.is_dir() || root.file_type().is_symlink() {
            return Err(format!("the contribution checkout `{}` is not a real folder", directory.display()));
        }
        let design = std::fs::symlink_metadata(&design_path).map_err(|error| {
            format!("the contribution checkout has no design `{}`: {error}", design_path.display())
        })?;
        if !design.is_file() || design.file_type().is_symlink() {
            return Err(format!("the contribution design `{}` is not a regular file", design_path.display()));
        }
        Ok(())
    };
    if super::action::require_write_admission(git).is_err() {
        return Err(after_publication_refusal(git, plan, &commit));
    }
    let added = add_worktree(git, &directory, branch)
        .map_err(|error| error.to_string())
        .and_then(|()| checkout_check());
    if let Err(error) = added {
        let cleanup = rollback_contribution(git, &plan.reference, &commit, &directory, existed);
        return Err(ContributionError::Git(GitError::Repository(format!(
            "could not add the contribution worktree: {error}{cleanup}"
        ))));
    }
    Ok(ContributionStarted {
        reference: plan.reference.clone(),
        start_commit: commit,
        directory: directory.clone(),
        design: directory.join(design),
    })
}

/// Undo a partly started contribution without touching anything that was not this call's: remove
/// only a worktree Git registers at this exact path on this start's own branch, delete only the
/// exact ref this call created, and remove the folder only when it was absent before the call and
/// is empty (or the symlink this call made). Cleanup failures are reported, never hidden, and
/// never escalate to a recursive delete of someone else's files.
fn rollback_contribution(
    git: &Git,
    reference: &str,
    commit: &str,
    directory: &Path,
    existed: bool,
) -> String {
    let mut cleanup = String::new();
    // A registered worktree at the same path may belong to a concurrent start (or an external
    // Git user). Only this start's branch may be removed; `worktree remove --force` on another
    // entry would delete that person's checkout and uncommitted work.
    let mut foreign_worktree = false;
    if std::fs::symlink_metadata(directory).is_ok() {
        match git.worktrees() {
            Ok(entries) => match entries.into_iter().find(|entry| same_path(&entry.path, directory)) {
                Some(entry) if entry.branch.as_deref() == Some(reference) => {
                    if let Err(error) = git.worktree_remove(directory) {
                        cleanup.push_str(&format!("; the contribution checkout could not be removed: {error}"));
                    }
                }
                Some(_) => {
                    foreign_worktree = true;
                    cleanup.push_str("; the folder is another branch's registered worktree and was left in place");
                }
                None => {}
            },
            Err(error) => {
                // Without the registration list this call cannot prove the folder is its own.
                foreign_worktree = true;
                cleanup.push_str(&format!("; the contribution checkout's registration could not be checked: {error}"));
            }
        }
    }
    match git.ref_target(reference) {
        Ok(Some(tip)) if tip == commit => {
            if let Err(error) = git.delete_ref_expected(reference, commit) {
                cleanup.push_str(&format!("; the new branch could not be removed: {error}"));
            }
        }
        Ok(_) => cleanup.push_str("; the new branch moved and was not removed"),
        Err(error) => cleanup.push_str(&format!("; the new branch could not be checked: {error}")),
    }
    if !foreign_worktree {
        match std::fs::symlink_metadata(directory) {
            // The folder this call created (or linked) is removed only when it was absent before.
            Ok(meta) if !existed && meta.file_type().is_symlink() => {
                if let Err(error) = std::fs::remove_file(directory) {
                    cleanup.push_str(&format!("; the link `{}` was left in place: {error}", directory.display()));
                }
            }
            Ok(meta) if !existed && meta.is_dir() => {
                if let Err(error) = std::fs::remove_dir(directory) {
                    cleanup.push_str(&format!("; the empty folder `{}` was left in place: {error}", directory.display()));
                }
            }
            Ok(_) if !existed => cleanup.push_str(&format!("; `{}` was left in place", directory.display())),
            // `git worktree remove` removes the checkout folder even when the person had made the
            // empty folder before starting. Roll back to that exact state: an empty folder, not a
            // missing one.
            Err(error) if existed && error.kind() == std::io::ErrorKind::NotFound => {
                if let Err(error) = std::fs::create_dir(directory) {
                    cleanup.push_str(&format!(
                        "; the pre-existing empty folder `{}` could not be restored: {error}",
                        directory.display()
                    ));
                }
            }
            _ => {}
        }
    }
    cleanup
}

/// One trimmed line of at most 64 characters; no control characters.
fn clean_label(raw: &str) -> Result<String, ContributionError> {
    super::panel_compare::sanitize_label(raw).ok_or_else(|| {
        refused(super::RefusalReason::ContributionLabel, "a contribution label must be 1–64 characters with no line breaks, control or bidi format characters")
    })
}

/// A safe folder suffix from the label: lowercase ASCII letters and digits, single hyphens.
fn label_slug(label: &str) -> Option<String> {
    let mut slug = String::new();
    for character in label.chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    (!slug.is_empty()).then(|| slug.to_owned())
}

fn short_uuid(id: &str) -> String {
    id.chars().filter(|character| character.is_ascii_hexdigit()).take(8).collect()
}

fn default_directory(
    root: &Path,
    label: &str,
    uuid: &str,
) -> Result<PathBuf, ContributionError> {
    let parent = root
        .parent()
        .ok_or_else(|| refused(super::RefusalReason::Folder, "the project folder has no parent for a sibling copy"))?;
    let project = root
        .file_name()
        .ok_or_else(|| refused(super::RefusalReason::Folder, "the project folder has no name for a sibling copy"))?
        .to_string_lossy();
    let suffix = label_slug(label).unwrap_or_else(|| short_uuid(uuid));
    let base = format!("{project}-{suffix}");
    for index in 1..=1000 {
        let name = if index == 1 { base.clone() } else { format!("{base}-{index}") };
        let candidate = parent.join(name);
        if std::fs::symlink_metadata(&candidate).is_err() {
            return Ok(candidate);
        }
    }
    Err(refused(super::RefusalReason::Folder, "could not find a free sibling folder for the contribution"))
}

/// Validate one directory and return its canonical path, plus whether it already existed.
fn validate_directory(git: &Git, directory: &Path) -> Result<(PathBuf, bool), ContributionError> {
    if !directory.is_absolute() {
        return Err(refused(super::RefusalReason::Folder, "the contribution folder must be an absolute path"));
    }
    let name = directory
        .file_name()
        .filter(|name| !name.is_empty())
        .ok_or_else(|| refused(super::RefusalReason::Folder, "the contribution folder must name a new or empty folder"))?;
    #[cfg(windows)]
    {
        // A contribution folder is local and never enters the repository, so its name follows
        // the Windows rule only where the folder is made.
        let name = name
            .to_str()
            .ok_or_else(|| refused(super::RefusalReason::Folder, "the contribution folder name is not valid Unicode"))?;
        if let Some(problem) = crate::path::component_problem(name) {
            return Err(refused(super::RefusalReason::Folder, problem.refusal(name)));
        }
    }
    let parent = directory
        .parent()
        .ok_or_else(|| refused(super::RefusalReason::Folder, "the contribution folder needs a parent folder"))?;
    let parent = std::fs::canonicalize(parent).map_err(|_| {
        refused(
            super::RefusalReason::Folder,
            format!("the contribution folder's parent `{}` does not exist", parent.display()),
        )
    })?;
    let parent = crate::path::plain_path(&parent).map_err(|error| refused(super::RefusalReason::Folder, error.to_string()))?;
    let metadata = std::fs::metadata(&parent)
        .map_err(|error| refused(super::RefusalReason::Folder, format!("could not inspect `{}`: {error}", parent.display())))?;
    if !metadata.is_dir() {
        return Err(refused(super::RefusalReason::Folder, format!("`{}` is not a folder", parent.display())));
    }
    if !parent_is_writable(&metadata) {
        return Err(refused(
            super::RefusalReason::Folder,
            format!("the contribution folder's parent `{}` is not writable", parent.display()),
        ));
    }
    let candidate = parent.join(name);
    let existed = match std::fs::symlink_metadata(&candidate) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(refused(super::RefusalReason::Folder, "the contribution folder must not be a symbolic link"));
            }
            if !metadata.is_dir() {
                return Err(refused(super::RefusalReason::Folder, "the contribution folder must be a new or empty folder"));
            }
            let mut entries = std::fs::read_dir(&candidate).map_err(|error| {
                refused(super::RefusalReason::Folder, format!("could not read `{}`: {error}", candidate.display()))
            })?;
            if entries.next().is_some() {
                return Err(refused(
                    super::RefusalReason::Folder,
                    "the contribution folder exists and is not empty; choose a new or empty folder",
                ));
            }
            true
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => {
            return Err(refused(
                super::RefusalReason::Folder,
                format!("could not inspect `{}`: {error}", candidate.display()),
            ));
        }
    };
    for entry in git.worktrees()? {
        if same_path(&entry.path, &candidate) {
            return Err(refused(
                super::RefusalReason::Folder,
                format!("the contribution folder `{}` is already a registered Git worktree", candidate.display()),
            ));
        }
    }
    for root in worktree_roots(git)? {
        if path_within(&candidate, &root) {
            return Err(refused(
                super::RefusalReason::Folder,
                format!(
                    "the contribution folder may not be inside the project repository or a Git worktree (`{}`)",
                    root.display()
                ),
            ));
        }
    }
    Ok((candidate, existed))
}

/// Whether two paths name the same folder, resolving what exists and normalizing the Windows
/// verbatim prefix and case. Used to compare a candidate, a registered worktree and the window's
/// own root.
pub(super) fn same_path(left: &Path, right: &Path) -> bool {
    let canonical = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let left = canonical(left);
    let right = canonical(right);
    #[cfg(windows)]
    {
        let left = left.to_string_lossy();
        let right = right.to_string_lossy();
        windows_path_within(&left, &right) && windows_path_within(&right, &left)
    }
    #[cfg(not(windows))]
    {
        left == right
    }
}

/// Whether `candidate` is `root` or below it. Windows paths are case-insensitive, so a
/// differently-cased spelling of the repository folder is still inside it.
fn path_within(candidate: &Path, root: &Path) -> bool {
    #[cfg(windows)]
    {
        windows_path_within(&candidate.to_string_lossy(), &root.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        candidate.starts_with(root)
    }
}

/// The Windows containment rule over strings, so it is testable on every platform. A Windows
/// canonical path carries a `\\?\` prefix (or `\\?\UNC\` for a share) that an ordinary spelling
/// does not; both sides are normalized the same way, and comparison ignores case.
#[cfg(any(windows, test))]
fn windows_path_within(candidate: &str, root: &str) -> bool {
    // A trailing separator names the same folder, including on a drive root (`C:\`): dropping it
    // makes the prefix test work there too (`C:\` -> `c:`, and `c:\repo` then has the separator
    // the test needs). A bare separator is kept so it still means the current drive's root.
    let normalize = |text: &str| {
        let text = crate::path::plain_path_text(text)
            .unwrap_or_else(|_| text.to_string())
            .replace('/', "\\")
            .to_lowercase();
        match text.trim_end_matches('\\') {
            "" => text,
            trimmed => trimmed.to_string(),
        }
    };
    let candidate = normalize(candidate);
    let root = normalize(root);
    candidate == root || candidate.strip_prefix(&root).is_some_and(|rest| rest.starts_with('\\'))
}

fn parent_is_writable(metadata: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o222 != 0
    }
    #[cfg(not(unix))]
    {
        !metadata.permissions().readonly()
    }
}

fn worktree_roots(git: &Git) -> Result<Vec<PathBuf>, ContributionError> {
    let mut roots = Vec::new();
    for line in git.text(&["worktree", "list", "--porcelain"])?.lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            let path = PathBuf::from(path);
            roots.push(crate::path::plain_path_or_self(&std::fs::canonicalize(&path).unwrap_or(path)));
        }
    }
    roots.push(git.root().to_path_buf());
    roots.sort();
    roots.dedup();
    Ok(roots)
}

/// The design a caller will open in the copy: a project-relative file in the task version.
fn recorded_design(git: &Git, tip: &str, design: &str) -> Result<String, ContributionError> {
    let path = Path::new(design);
    if design.is_empty()
        || path.is_absolute()
        || path.components().any(|component| matches!(component, std::path::Component::ParentDir))
        || git.tree_entry(tip, design)?.is_none()
    {
        return Err(refused(
            super::RefusalReason::ItemUnavailable,
            "the goal's recorded design is not in the contribution copy",
        ));
    }
    Ok(design.to_owned())
}

/// A refusal after the contribution ref is durable is read back: the ref may be this start's
/// own, so the caller must settle it as a partial write, never as "no effect".
fn after_publication_refusal(git: &Git, plan: &ContributionPlan, commit: &str) -> ContributionError {
    match git.ref_target(&plan.reference) {
        Ok(Some(found)) if found == commit => ContributionError::Action(ActionError::Verification(
            "the contribution branch was created but its checkout was not opened; refresh Tickets to see it".into(),
        )),
        Ok(Some(_)) => refused(
            super::RefusalReason::CheckoutChanged,
            "the original writer or checkout changed before starting the contribution",
        ),
        // The ref could not be read back, so the durable state is unknown: never claim no effect.
        _ => ContributionError::Action(ActionError::Verification(
            "the contribution branch may have been created; refresh Tickets to see whether the copy is listed".into(),
        )),
    }
}

/// The project's primary design at the task tip, repository-relative.
pub(super) fn primary_design(git: &Git, tip: &str) -> Result<String, ContributionError> {
    let bytes = git
        .blob(tip, ".intcad/project.toml")?
        .ok_or_else(|| refused(super::RefusalReason::ItemUnavailable, "the task version has no project manifest"))?;
    let manifest: crate::project::ProjectManifest = toml::from_str(
        std::str::from_utf8(&bytes)
            .map_err(|_| refused(super::RefusalReason::ItemUnavailable, "the task version's project manifest is not UTF-8"))?,
    )
    .map_err(|error| refused(super::RefusalReason::ItemUnavailable, format!("the task version's project manifest is invalid: {error}")))?;
    let design = manifest
        .designs
        .first()
        .cloned()
        .filter(|design| !design.is_empty())
        .ok_or_else(|| refused(super::RefusalReason::ItemUnavailable, "the project has no primary design to open in the contribution"))?;
    if Path::new(&design).is_absolute() || Path::new(&design).components().any(|component| {
        !matches!(component, std::path::Component::Normal(_))
    }) {
        return Err(refused(
            super::RefusalReason::ItemUnavailable,
            format!("the project's primary design `{design}` is not a project-relative file"),
        ));
    }
    match git.tree_entry(tip, &design)? {
        Some((mode, _)) if mode == "100644" || mode == "100755" => Ok(design),
        _ => Err(refused(
            super::RefusalReason::ItemUnavailable,
            format!("the project's primary design `{design}` is not in this task version"),
        )),
    }
}

/// The registered worktree for exactly `reference`, when its folder and the project's primary
/// design at `task_tip` are both real files. A started copy and a row's Open action share this
/// resolution; a folder name never comes from the page.
pub(super) fn registered_copy(
    git: &Git,
    reference: &str,
    task_tip: &str,
) -> Option<ContributionCopy> {
    let design = primary_design(git, task_tip).ok()?;
    let entry = git
        .worktrees()
        .ok()?
        .into_iter()
        // The window already has its own checkout open: opening it again as a contribution
        // would start a second window on the same folder and branch.
        .find(|entry| entry.branch.as_deref() == Some(reference) && !same_path(&entry.path, git.root()))?;
    let root = std::fs::symlink_metadata(&entry.path).ok()?;
    if !root.is_dir() || root.file_type().is_symlink() || super::git::metadata_is_reparse(&root) {
        return None;
    }
    let design_path = entry.path.join(&design);
    let metadata = std::fs::symlink_metadata(&design_path).ok()?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || super::git::metadata_is_reparse(&metadata) {
        return None;
    }
    Some(ContributionCopy { directory: entry.path, design: design_path })
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Run once, immediately before a contribution publish rechecks its writer. Test-only.
    static BEFORE_CONTRIBUTION_REF: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    /// Run once, immediately after a contribution publishes its ref. Test-only.
    static AFTER_CONTRIBUTION_REF: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(any(test, feature = "test-support"))]
pub fn set_test_before_contribution_ref(hook: Box<dyn FnOnce()>) {
    BEFORE_CONTRIBUTION_REF.with(|slot| *slot.borrow_mut() = Some(hook));
}

#[cfg(any(test, feature = "test-support"))]
pub fn set_test_after_contribution_ref(hook: Box<dyn FnOnce()>) {
    AFTER_CONTRIBUTION_REF.with(|slot| *slot.borrow_mut() = Some(hook));
}

#[cfg(any(test, feature = "test-support"))]
fn before_contribution_ref() {
    let hook = BEFORE_CONTRIBUTION_REF.with(|slot| slot.borrow_mut().take());
    if let Some(hook) = hook { hook(); }
}

#[cfg(any(test, feature = "test-support"))]
fn after_contribution_ref() {
    let hook = AFTER_CONTRIBUTION_REF.with(|slot| slot.borrow_mut().take());
    if let Some(hook) = hook { hook(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn human() -> Actor {
        Actor::human("alice").unwrap()
    }
    use crate::work_items::panel::Panel;
    use crate::work_items::test_support::Temp;
    use crate::work_items::integrate::Integration;
    use crate::work_items::Item;
    use serde_json::json;

    /// A test-only gate between folder validation and the writer lock, so a stale validation
    /// can be interleaved deterministically with a start that registers the same folder.
    static GATE_CLOSED: std::sync::Mutex<bool> = std::sync::Mutex::new(false);
    static GATE_OPENED: std::sync::Condvar = std::sync::Condvar::new();

    pub(super) fn before_lock_gate() {
        let mut closed = GATE_CLOSED.lock().unwrap();
        while *closed {
            closed = GATE_OPENED.wait(closed).unwrap();
        }
    }

    fn close_gate() {
        *GATE_CLOSED.lock().unwrap() = true;
    }

    fn open_gate() {
        *GATE_CLOSED.lock().unwrap() = false;
        GATE_OPENED.notify_all();
    }

    struct OpenGateOnDrop;
    impl Drop for OpenGateOnDrop {
        fn drop(&mut self) {
            open_gate();
        }
    }

    struct Fixture {
        root: PathBuf,
        git: Git,
        task_tip: String,
        item: String,
        reference: String,
        // Fields drop after Drop::drop in declaration order; the owned folder goes last.
        parent: Temp,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = self.git.text(&["worktree", "prune"]);
        }
    }

    impl Fixture {
        fn new() -> Self {
            let parent = Temp::new("contribution");
            let root = parent.join("project");
            std::fs::create_dir_all(&root).unwrap();
            let git = Git::open(&scratch_repo_into(&root)).unwrap();
            let design = root.join("Bracket.sc");
            std::fs::write(&design, b"").unwrap();
            crate::project::attach(&design).unwrap();
            git.text(&["add", "-A"]).unwrap();
            git.text(&["commit", "-qm", "project fixture"]).unwrap();
            let base = git.resolve("HEAD").unwrap();
            let item = format::new_id();
            let mut definition = Item::new(item.clone(), "ticket", "Deliver the bracket".into());
            definition.key = Some("T01".into());
            let tree = git
                .tree_from(
                    Some(&base),
                    &[(Item::path(&item), Some(format::item_bytes(&definition).unwrap()))],
                )
                .unwrap();
            let task_tip = git.commit_object(&tree, &[base], "task item\n").unwrap();
            let reference = WorkItems::task_ref_for(&item);
            git.text(&["update-ref", &reference, &task_tip]).unwrap();
            Self { root, git, task_tip, item, reference, parent }
        }

        fn plan(&self, label: &str, directory: Option<&Path>) -> ContributionPlan {
            plan_contribution(&self.git, &self.item, label, directory).unwrap()
        }

        fn cleanup(&self, plan: &ContributionPlan) {
            let _ = self.git.text(&["worktree", "remove", "--force", plan.directory.to_str().unwrap()]);
            let _ = std::fs::remove_dir_all(&plan.directory);
        }
    }

    fn scratch_repo_into(root: &Path) -> PathBuf {
        let git = |args: &[&str]| {
            let output = std::process::Command::new("git")
                .current_dir(root)
                .args(args)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("HOME", root)
                .env("LC_ALL", "C")
                .output()
                .expect("git runs");
            assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
        };
        git(&["init", "-q", "-b", "main", "."]);
        git(&["config", "user.name", "IntCAD Test"]);
        git(&["config", "user.email", "test@example.invalid"]);
        git(&["config", "gc.auto", "0"]);
        git(&["config", "maintenance.auto", "false"]);
        std::fs::write(root.join("README.md"), b"# Synthetic project\n").unwrap();
        git(&["add", "README.md"]);
        git(&["commit", "-q", "-m", "baseline"]);
        root.to_path_buf()
    }

    #[test]
    #[cfg(windows)]
    fn a_contribution_folder_name_that_windows_cannot_name_plainly_is_refused() {
        let fixture = Fixture::new();
        for name in ["CON", "com1.txt", "trailing.", "name:stream"] {
            let directory = fixture.parent.join(name);
            let error = validate_directory(&fixture.git, &directory).unwrap_err().to_string();
            assert!(error.contains("Windows cannot use"), "{name}: {error}");
            assert!(!directory.exists(), "{name} must not be created");
        }
    }

    #[test]
    #[cfg(not(windows))]
    fn a_contribution_folder_name_that_is_only_a_windows_problem_is_accepted() {
        let fixture = Fixture::new();
        let directory = fixture.parent.join("trailing.");
        let (candidate, existed) = validate_directory(&fixture.git, &directory).unwrap();
        assert_eq!(candidate, directory);
        assert!(!existed);
    }

    #[test]
    fn plan_proposes_a_sibling_folder_and_start_creates_the_expected_copy() {
        let fixture = Fixture::new();
        let plan = fixture.plan("Alice Smith", None);
        assert_eq!(plan.item, fixture.item);
        assert_eq!(plan.key.as_deref(), Some("T01"));
        assert_eq!(plan.task_ref, fixture.reference);
        assert_eq!(plan.task_tip, fixture.task_tip);
        assert_eq!(plan.label, "Alice Smith");
        assert!(plan.reference.starts_with(&format!("refs/heads/work/{}/", fixture.item)));
        let project_name = fixture.root.file_name().unwrap().to_string_lossy();
        assert_eq!(
            plan.directory,
            fixture.root.parent().unwrap().join(format!("{project_name}-alice-smith"))
        );
        assert!(!plan.directory.exists());

        let started = start_contribution(&fixture.git, &human(), &plan).unwrap();
        assert_eq!(started.reference, plan.reference);
        assert_eq!(started.directory, plan.directory);
        assert_eq!(started.design, plan.directory.join("Bracket.sc"));
        assert_eq!(fixture.git.resolve(&plan.reference).unwrap(), started.start_commit);
        assert_eq!(
            fixture.git.commit_tree(&started.start_commit).unwrap(),
            fixture.git.commit_tree(&fixture.task_tip).unwrap()
        );
        assert_eq!(fixture.git.parents(&started.start_commit).unwrap(), [fixture.task_tip.as_str()]);
        let message = fixture.git.text(&["show", "-s", "--no-show-signature", "--format=%B", &started.start_commit]).unwrap();
        assert_eq!(message, "Work Items: start contribution\n\nIntCAD-Contribution-Label: Alice Smith\nWork-Items-Actor: alice");
        let author = fixture.git.text(&["show", "-s", "--no-show-signature", "--format=%an", &started.start_commit]).unwrap();
        assert_eq!(author, "IntCAD Test");
        let branch = fixture.git.text(&["-C", plan.directory.to_str().unwrap(), "branch", "--show-current"]).unwrap();
        assert_eq!(branch, plan.reference.strip_prefix("refs/heads/").unwrap());
        assert_eq!(std::fs::read(plan.directory.join("Bracket.sc")).unwrap(), b"");
        assert!(plan.directory.join(".intcad/project.toml").is_file(), "the copy is a normal project checkout");

        let mut panel = Panel::default();
        panel.observe(Some(&plan.directory));
        panel.test_read_now();
        let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        assert_eq!(view["checkout"]["kind"], "contribution");
        assert_eq!(view["checkout"]["label"], "Alice Smith");
        assert_eq!(view["checkout"]["item"], fixture.item);
        assert_eq!(view["checkout"]["key"], "T01");
        assert_eq!(view["checkout"]["branch"], plan.reference);
        drop(panel);
        fixture.cleanup(&plan);
    }

    #[test]
    fn plan_uses_an_empty_folder_untouched_and_suffixes_taken_siblings() {
        let fixture = Fixture::new();
        let parent = fixture.root.parent().unwrap().to_path_buf();
        let project_name = fixture.root.file_name().unwrap().to_string_lossy();
        let first = fixture.plan("Alice", None);
        assert_eq!(first.directory, parent.join(format!("{project_name}-alice")));
        std::fs::create_dir_all(&first.directory).unwrap();
        let second = fixture.plan("Alice", None);
        assert_eq!(second.directory, parent.join(format!("{project_name}-alice-2")));
        std::fs::create_dir_all(&second.directory).unwrap();
        let third = fixture.plan("Alice", None);
        assert_eq!(third.directory, parent.join(format!("{project_name}-alice-3")));
        assert!(third.directory.starts_with(&parent), "the proposal is the project's sibling");

        let explicit = parent.join("explicit-empty");
        std::fs::create_dir_all(&explicit).unwrap();
        let plan = fixture.plan("Bob", Some(&explicit));
        assert_eq!(plan.directory, std::fs::canonicalize(&explicit).unwrap());

        let _ = std::fs::remove_dir_all(&third.directory);
        let _ = std::fs::remove_dir_all(&second.directory);
        let _ = std::fs::remove_dir_all(&first.directory);
        let _ = std::fs::remove_dir_all(&explicit);
    }

    #[test]
    fn plan_refuses_invalid_labels() {
        let fixture = Fixture::new();
        for label in ["", "   ", "line\nbreak", "control\u{7}char"] {
            let error = plan_contribution(&fixture.git, &fixture.item, label, None).unwrap_err();
            let text = error.to_string();
            assert!(text.contains("1–64") || text.contains("control"), "{label:?}: {text}");
        }
        let long = "x".repeat(65);
        let error = plan_contribution(&fixture.git, &fixture.item, &long, None).unwrap_err();
        assert!(error.to_string().contains("1–64"), "{error}");
    }

    #[test]
    fn plan_refuses_a_nonempty_folder_and_a_folder_inside_a_worktree() {
        let fixture = Fixture::new();
        let nonempty = fixture.root.parent().unwrap().join(format!("taken-{}", format::new_id()));
        std::fs::create_dir_all(&nonempty).unwrap();
        std::fs::write(nonempty.join("user.txt"), b"keep").unwrap();
        let error = plan_contribution(&fixture.git, &fixture.item, "Alice", Some(&nonempty)).unwrap_err();
        assert!(error.to_string().contains("empty"), "{error}");
        assert_eq!(std::fs::read(nonempty.join("user.txt")).unwrap(), b"keep");

        let inside = fixture.root.join("inside");
        let error = plan_contribution(&fixture.git, &fixture.item, "Alice", Some(&inside)).unwrap_err();
        assert!(error.to_string().contains("inside"), "{error}");

        // The start re-validates the folder, even when it was empty at plan time.
        let occupied = fixture.plan("Bob", None);
        std::fs::create_dir_all(&occupied.directory).unwrap();
        std::fs::write(occupied.directory.join("user.txt"), b"keep").unwrap();
        let error = start_contribution(&fixture.git, &human(), &occupied).unwrap_err();
        assert!(error.to_string().contains("not empty"), "{error}");
        assert!(fixture.git.ref_target(&occupied.reference).unwrap().is_none());
        assert_eq!(std::fs::read(occupied.directory.join("user.txt")).unwrap(), b"keep");
        let _ = std::fs::remove_dir_all(&occupied.directory);

        let contribution = fixture.plan("Alice", None);
        let started = start_contribution(&fixture.git, &human(), &contribution).unwrap();
        let nested = started.directory.join("nested");
        let error = plan_contribution(&fixture.git, &fixture.item, "Bob", Some(&nested)).unwrap_err();
        assert!(error.to_string().contains("worktree") || error.to_string().contains("inside"), "{error}");
        fixture.cleanup(&contribution);
        let _ = std::fs::remove_dir_all(nonempty);
    }

    #[test]
    fn a_plan_with_a_non_contribution_branch_is_invalid_input() {
        let fixture = Fixture::new();
        let mut plan = fixture.plan("Alice", None);
        plan.reference.push_str("/nested");
        let error = start_contribution(&fixture.git, &human(), &plan).unwrap_err();
        assert!(matches!(&error, ContributionError::Refused { reason: crate::work_items::RefusalReason::InvalidInput, .. }), "{error}");
        assert!(fixture.git.ref_target(&plan.reference).unwrap().is_none());
        assert!(!plan.directory.exists());
    }

    #[test]
    fn start_refuses_when_the_task_moved_since_the_plan() {
        let fixture = Fixture::new();
        let plan = fixture.plan("Alice", None);
        let tree = fixture.git.commit_tree(&fixture.task_tip).unwrap();
        let moved = fixture
            .git
            .commit_object(&tree, std::slice::from_ref(&fixture.task_tip), "moved task\n")
            .unwrap();
        fixture.git.text(&["update-ref", &fixture.reference, &moved, &fixture.task_tip]).unwrap();
        let error = start_contribution(&fixture.git, &human(), &plan).unwrap_err();
        assert!(matches!(&error, ContributionError::Stale(_)), "{error}");
        assert!(fixture.git.ref_target(&plan.reference).unwrap().is_none());
        assert!(!plan.directory.exists());
    }

    #[test]
    fn checkout_admission_blocks_contribution_install_during_a_clean_merge() {
        let fixture = Fixture::new();
        let git = &fixture.git;
        let plan = fixture.plan("Alice", None);
        let merge = git.git_dir().join("MERGE_HEAD");
        std::fs::write(&merge, format!("{}\n", git.resolve("HEAD").unwrap())).unwrap();
        assert!(git.blocking_status().unwrap().is_empty());
        action::tests::without_checkout_writes(git, || {
            let error = start_contribution(git, &human(), &plan).unwrap_err();
            assert!(matches!(error, ContributionError::Action(ActionError::Git(GitError::UnfinishedChanges(_)))), "{error:?}");
        });
        assert!(!plan.directory.exists());
        std::fs::remove_file(merge).unwrap();
        assert!(start_contribution(git, &human(), &plan).is_ok());
        fixture.cleanup(&plan);
    }

    #[test]
    fn start_refuses_an_unfinished_action_or_another_writer() {
        let fixture = Fixture::new();
        let plan = fixture.plan("Alice", None);
        let journal = fixture.git.private("journal").unwrap();
        std::fs::create_dir_all(&journal).unwrap();
        std::fs::write(journal.join("action.json"), b"{}").unwrap();
        let error = start_contribution(&fixture.git, &human(), &plan).unwrap_err();
        assert!(error.to_string().contains("unfinished action"), "{error}");
        assert!(fixture.git.ref_target(&plan.reference).unwrap().is_none());
        std::fs::remove_file(journal.join("action.json")).unwrap();

        let lock = Lock::acquire(&fixture.git).unwrap();
        let error = start_contribution(&fixture.git, &human(), &plan).unwrap_err();
        assert!(error.to_string().contains("lock"), "{error}");
        drop(lock);
    }

    #[test]
    fn contribution_requires_a_configured_identity() {
        let fixture = Fixture::new();
        fixture.git.text(&["config", "--unset", "user.name"]).unwrap();
        fixture.git.text(&["config", "--unset", "user.email"]).unwrap();
        let home = fixture.root.parent().unwrap().join(format!("home-{}", format::new_id()));
        std::fs::create_dir_all(&home).unwrap();
        let outcome = fixture.root.parent().unwrap().join(format!("outcome-{}.json", format::new_id()));
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::contribution::tests::contribution_identity_missing_child"])
            .env("INTCAD_TEST_CONTRIBUTION_ROOT", &fixture.root)
            .env("INTCAD_TEST_CONTRIBUTION_ITEM", &fixture.item)
            .env("INTCAD_TEST_CONTRIBUTION_LABEL", "Alice")
            .env("INTCAD_TEST_CONTRIBUTION_OUTCOME", &outcome)
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", &home)
            .env("GIT_CONFIG_GLOBAL", home.join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("GIT_AUTHOR_NAME")
            .env_remove("GIT_AUTHOR_EMAIL")
            .env_remove("GIT_COMMITTER_NAME")
            .env_remove("GIT_COMMITTER_EMAIL")
            .env_remove("EMAIL")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(0));
        let value: serde_json::Value = serde_json::from_slice(&std::fs::read(&outcome).unwrap()).unwrap();
        assert_eq!(value["status"], "refused", "{value}");
        let reason = value["error"].as_str().unwrap();
        assert!(reason.contains("identity") || reason.contains("user.name"), "{reason}");
        assert!(fixture.git.refs(&["refs/heads/work"]).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&home);
        let _ = std::fs::remove_file(&outcome);
    }

    #[test]
    #[ignore = "launched by contribution_requires_a_configured_identity"]
    fn contribution_identity_missing_child() {
        let Some(root) = std::env::var_os("INTCAD_TEST_CONTRIBUTION_ROOT") else { return };
        let root = PathBuf::from(root);
        let item = std::env::var("INTCAD_TEST_CONTRIBUTION_ITEM").unwrap();
        let label = std::env::var("INTCAD_TEST_CONTRIBUTION_LABEL").unwrap();
        let outcome = PathBuf::from(std::env::var_os("INTCAD_TEST_CONTRIBUTION_OUTCOME").unwrap());
        let git = Git::open(&root).unwrap();
        let plan = plan_contribution(&git, &item, &label, None).unwrap();
        let value = match start_contribution(&git, &human(), &plan) {
            Ok(_) => json!({"status": "started"}),
            Err(error) => json!({"status": "refused", "error": error.to_string()}),
        };
        std::fs::write(outcome, serde_json::to_vec(&value).unwrap()).unwrap();
    }

    #[test]
    fn worktree_added_without_the_design_is_rolled_back() {
        let fixture = Fixture::new();
        let directory = fixture.root.parent().unwrap().join(format!("missing-design-{}", format::new_id()));
        let plan = fixture.plan("Alice", Some(&directory));
        let error = start_contribution_with(&fixture.git, &human(), &plan, |_, directory, _| {
            // The add "succeeds" but the checkout has no design file.
            std::fs::create_dir_all(directory).map_err(|error| GitError::Repository(error.to_string()))
        })
        .unwrap_err();
        assert!(error.to_string().contains("design") || error.to_string().contains("checkout"), "{error}");
        assert!(fixture.git.ref_target(&plan.reference).unwrap().is_none(), "the ref was rolled back");
        assert!(!directory.exists(), "the folder this call created was removed");
    }

    #[cfg(unix)]
    #[test]
    fn worktree_whose_root_became_a_symlink_is_rolled_back() {
        use std::os::unix::fs::symlink;
        let fixture = Fixture::new();
        let directory = fixture.root.parent().unwrap().join(format!("symlink-root-{}", format::new_id()));
        let target = fixture.root.parent().unwrap().join(format!("symlink-target-{}", format::new_id()));
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("Bracket.sc"), b"").unwrap();
        let plan = fixture.plan("Alice", Some(&directory));
        let error = start_contribution_with(&fixture.git, &human(), &plan, |_, directory, _| {
            symlink(&target, directory).map_err(|error| GitError::Repository(error.to_string()))
        })
        .unwrap_err();
        assert!(error.to_string().contains("folder") || error.to_string().contains("checkout"), "{error}");
        assert!(fixture.git.ref_target(&plan.reference).unwrap().is_none(), "the ref was rolled back");
        assert!(std::fs::symlink_metadata(&directory).is_err(), "the symlink this call made was removed");
        assert!(target.join("Bracket.sc").is_file(), "the link target is never touched");
        let _ = std::fs::remove_dir_all(&target);
    }

    #[test]
    fn a_failed_add_removes_the_directory_this_call_created() {
        let fixture = Fixture::new();
        let directory = fixture.root.parent().unwrap().join(format!("created-then-failed-{}", format::new_id()));
        let plan = fixture.plan("Alice", Some(&directory));
        let error = start_contribution_with(&fixture.git, &human(), &plan, |_, directory, _| {
            std::fs::create_dir_all(directory).unwrap();
            Err(GitError::Repository("synthetic worktree failure".into()))
        })
        .unwrap_err();
        assert!(error.to_string().contains("synthetic worktree failure"), "{error}");
        assert!(fixture.git.ref_target(&plan.reference).unwrap().is_none());
        assert!(!directory.exists(), "a directory this call created is removed after the failure");
    }

    #[test]
    fn a_second_start_planned_for_the_same_folder_is_refused_after_the_first_registers_it() {
        let fixture = Fixture::new();
        let first = fixture.plan("Alice", None);
        // Both plans are made while the folder is still absent or empty.
        let second = fixture.plan("Bob", Some(&first.directory));
        let started = start_contribution(&fixture.git, &human(), &first).unwrap();
        std::fs::write(started.directory.join("uncommitted.txt"), b"keep me\n").unwrap();
        let error = start_contribution(&fixture.git, &human(), &second).unwrap_err();
        assert!(error.to_string().contains("empty") || error.to_string().contains("worktree"), "{error}");
        assert!(started.directory.join("uncommitted.txt").is_file(), "the first copy and its edit survive");
        assert!(fixture.git.ref_target(&second.reference).unwrap().is_none(), "the refused start leaves no ref");
        fixture.cleanup(&first);
    }

    #[test]
    fn rollback_never_removes_another_starts_registered_worktree() {
        let fixture = Fixture::new();
        let first = fixture.plan("Alice", None);
        let started = start_contribution(&fixture.git, &human(), &first).unwrap();
        std::fs::write(started.directory.join("uncommitted.txt"), b"keep me\n").unwrap();
        // A losing start rolls back a different branch at the same path. It must not touch a
        // registered worktree that belongs to another branch, even though the folder exists.
        let other = format!("refs/heads/work/{}/{}", fixture.item, format::new_id());
        let cleanup = rollback_contribution(&fixture.git, &other, &started.start_commit, &started.directory, false);
        assert!(!cleanup.is_empty(), "a rollback that leaves another worktree says so");
        assert!(started.directory.join("uncommitted.txt").is_file(), "the first copy and its edit survive");
        assert!(started.directory.join("Bracket.sc").is_file());
        let listed = fixture.git.text(&["worktree", "list", "--porcelain"]).unwrap();
        assert!(listed.lines().any(|line| line == format!("branch {}", first.reference)), "{listed}");
        assert_eq!(fixture.git.ref_target(&first.reference).unwrap().as_deref(), Some(started.start_commit.as_str()));
        fixture.cleanup(&first);
    }

    #[test]
    fn rollback_removes_only_the_registered_worktree_this_start_created() {
        let fixture = Fixture::new();
        let plan = fixture.plan("Alice", None);
        let started = start_contribution(&fixture.git, &human(), &plan).unwrap();
        let cleanup = rollback_contribution(&fixture.git, &started.reference, &started.start_commit, &started.directory, false);
        assert!(cleanup.is_empty(), "{cleanup}");
        assert!(fixture.git.ref_target(&started.reference).unwrap().is_none());
        assert!(!started.directory.exists());
        assert!(!fixture.git.text(&["worktree", "list", "--porcelain"]).unwrap().contains(&started.directory.display().to_string()),
            "the start's own registration is gone");
    }

    #[test]
    fn rollback_restores_a_preexisting_empty_folder() {
        let fixture = Fixture::new();
        let directory = fixture.root.parent().unwrap().join(format!("preexisting-{}", format::new_id()));
        std::fs::create_dir(&directory).unwrap();
        let plan = fixture.plan("Alice", Some(&directory));
        let started = start_contribution(&fixture.git, &human(), &plan).unwrap();
        assert_eq!(std::fs::canonicalize(&started.directory).unwrap(), std::fs::canonicalize(&directory).unwrap());
        let cleanup = rollback_contribution(&fixture.git, &started.reference, &started.start_commit, &started.directory, true);
        assert!(cleanup.is_empty(), "{cleanup}");
        assert!(fixture.git.ref_target(&started.reference).unwrap().is_none());
        assert!(!fixture.git.text(&["worktree", "list", "--porcelain"]).unwrap().contains(&directory.display().to_string()),
            "the start's own registration is gone");
        assert!(directory.is_dir(), "the folder that existed before the start is restored");
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 0, "it is restored empty");
        let _ = std::fs::remove_dir(&directory);
    }

    #[test]
    fn a_racing_second_start_leaves_the_first_copy_intact() {
        let fixture = Fixture::new();
        let first = fixture.plan("Alice", None);
        let second = fixture.plan("Bob", Some(&first.directory));
        assert_ne!(first.reference, second.reference);
        let (reached_send, reached) = std::sync::mpsc::channel::<()>();
        let (proceed_send, proceed) = std::sync::mpsc::channel::<()>();
        let (git, plan) = (fixture.git.clone(), first.clone());
        let winner = std::thread::spawn(move || {
            start_contribution_with(&git, &human(), &plan, move |git, directory, branch| {
                reached_send.send(()).expect("the test waits for the first start");
                proceed.recv().expect("the test releases the first start");
                git.worktree_add_branch(directory, branch)
            })
        });
        reached.recv_timeout(std::time::Duration::from_secs(10)).expect("the first start reaches worktree add");
        // The first start holds the writer lock and validated the empty folder. This start also
        // validates the empty folder, then holds at the gate until the first start finishes; its
        // validation is stale by the time it takes the lock.
        close_gate();
        let _gate = OpenGateOnDrop;
        let (git, plan) = (fixture.git.clone(), second.clone());
        let loser = std::thread::spawn(move || start_contribution(&git, &human(), &plan));
        std::thread::sleep(std::time::Duration::from_millis(100));
        proceed_send.send(()).expect("the first start is released");
        let started = winner.join().unwrap().expect("the first start succeeds");
        open_gate();
        let error = loser.join().unwrap().expect_err("the second start is refused");
        assert!(error.to_string().contains("empty") || error.to_string().contains("worktree"), "{error}");
        assert!(started.directory.join("Bracket.sc").is_file(), "the first copy survives the second start");
        let listed = fixture.git.text(&["worktree", "list", "--porcelain"]).unwrap();
        assert!(listed.lines().any(|line| line == format!("branch {}", first.reference)), "the first copy is still registered: {listed}");
        assert!(fixture.git.ref_target(&second.reference).unwrap().is_none(), "the refused start leaves no ref");
        fixture.cleanup(&first);
    }

    #[test]
    fn windows_containment_normalizes_verbatim_prefixes_and_case() {
        assert!(windows_path_within(r"\\?\C:\Repo", r"C:\Repo"));
        assert!(windows_path_within(r"\\?\C:\Repo\inside", r"C:\Repo"));
        assert!(windows_path_within(r"\\?\C:\Repo\nested", r"C:\Repo"));
        assert!(windows_path_within(r"c:\REPO\inside", r"C:\Repo"));
        assert!(windows_path_within(r"C:\Repo\inside/file.sc", r"C:\Repo"));
        assert!(windows_path_within(r"\\?\UNC\server\share\x", r"\\server\share"));
        assert!(windows_path_within(r"\\server\share\x", r"\\?\UNC\server\share"));
        // A trailing separator on the root, including a drive root, still contains its files.
        assert!(windows_path_within(r"C:\Repo\inside", r"C:\Repo\"));
        assert!(windows_path_within(r"C:\Repo", r"C:\Repo\"));
        assert!(windows_path_within(r"C:\Repo", r"C:\"));
        assert!(windows_path_within(r"C:\", r"C:\"));
        assert!(windows_path_within(r"c:\nested\file.sc", r"C:\"));
        assert!(windows_path_within(r"\\server\share\x", r"\\server\share\"));
    }

    #[test]
    fn windows_containment_does_not_match_a_sibling_with_a_shared_prefix() {
        assert!(!windows_path_within(r"C:\Repository", r"C:\Repo"));
        assert!(!windows_path_within(r"C:\Repo2\inside", r"C:\Repo"));
        assert!(!windows_path_within(r"\\?\C:\Repo\inside", r"C:\Other"));
        assert!(!windows_path_within(r"\\server\share2\x", r"\\server\share"));
        assert!(!windows_path_within(r"\\?\UNC\server\share2\x", r"\\server\share"));
        assert!(!windows_path_within(r"D:\Repo", r"C:\Repo"));
        assert!(!windows_path_within(r"D:\Repo", r"C:\"));
        assert!(!windows_path_within(r"C:\Repo2\inside", r"C:\Repo\"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_path_within_compares_paths_on_windows() {
        assert!(path_within(Path::new(r"\\?\C:\Repo\inside"), Path::new(r"C:\Repo")));
        assert!(path_within(Path::new(r"C:\REPO\inside"), Path::new(r"c:\repo")));
        assert!(!path_within(Path::new(r"C:\Repository"), Path::new(r"C:\Repo")));
    }

    #[test]
    fn worktree_failure_leaves_no_ref_and_no_user_file() {
        let fixture = Fixture::new();
        let directory = Temp::new("contribution-user");
        std::fs::write(fixture.root.join("keep.txt"), b"user data\n").unwrap();
        let plan = fixture.plan("Alice", Some(&directory));
        let error = start_contribution_with(&fixture.git, &human(), &plan, |_, _, _| {
            Err(GitError::Repository("synthetic worktree failure".into()))
        })
        .unwrap_err();
        assert!(error.to_string().contains("synthetic worktree failure"), "{error}");
        assert!(fixture.git.ref_target(&plan.reference).unwrap().is_none(), "the just-created ref was removed");
        assert!(directory.is_dir(), "a directory this call did not create is kept");
        assert_eq!(std::fs::read(fixture.root.join("keep.txt")).unwrap(), b"user data\n");
    }

    #[test]
    fn a_contribution_with_no_further_change_integrates_to_no_file_change() {
        let fixture = Fixture::new();
        let plan = fixture.plan("Alice", None);
        let started = start_contribution(&fixture.git, &human(), &plan).unwrap();
        let mut integration = Integration::start(&fixture.root, &started.reference, &fixture.reference).unwrap();
        assert!(integration.conflicts().unwrap().is_empty());
        let candidate = integration.finish(&crate::work_items::Actor::human("Alice").unwrap(), "integrate the contribution\n").unwrap();
        let delta = fixture.git.output(&[
            "diff-tree", "-r", "--no-renames", "--name-only", &fixture.task_tip, &candidate.commit,
        ]).unwrap();
        assert!(delta.status.success());
        assert!(delta.stdout.is_empty(), "no file changes: {}", String::from_utf8_lossy(&delta.stdout));
        assert_eq!(candidate.parents, [fixture.task_tip.clone(), started.start_commit.clone()]);
        fixture.cleanup(&plan);
    }

    #[test]
    fn plan_reuses_the_task_label_rules_and_refuses_a_bad_directory_argument() {
        let fixture = Fixture::new();
        let relative = Path::new("relative-copy");
        let error = plan_contribution(&fixture.git, &fixture.item, "Alice", Some(relative)).unwrap_err();
        assert!(error.to_string().contains("absolute"), "{error}");
        let missing_parent = fixture.root.parent().unwrap().join(format!("missing-{}/copy", format::new_id()));
        let error = plan_contribution(&fixture.git, &fixture.item, "Alice", Some(&missing_parent)).unwrap_err();
        assert!(error.to_string().contains("parent"), "{error}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let read_only = fixture.root.parent().unwrap().join(format!("read-only-{}", format::new_id()));
            std::fs::create_dir_all(&read_only).unwrap();
            std::fs::set_permissions(&read_only, std::fs::Permissions::from_mode(0o555)).unwrap();
            let error = plan_contribution(&fixture.git, &fixture.item, "Alice", Some(&read_only.join("copy"))).unwrap_err();
            std::fs::set_permissions(&read_only, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(error.to_string().contains("not writable"), "{error}");
            let _ = std::fs::remove_dir_all(&read_only);
        }
        // The plan's label is exactly what T4's trailer parser reads back.
        let plan = fixture.plan("  Alice  ", None);
        assert_eq!(plan.label, "Alice");
        let started = start_contribution(&fixture.git, &human(), &plan).unwrap();
        let label = super::super::panel_compare::contribution_label(
            &fixture.git, &started.reference, &fixture.reference,
        );
        assert_eq!(label.as_deref(), Some("Alice"));
        fixture.cleanup(&plan);
    }

    #[test]
    fn a_label_with_no_ascii_slug_uses_the_short_uuid_folder() {
        let fixture = Fixture::new();
        let plan = fixture.plan("设计者", None);
        let expected = fixture.root.parent().unwrap().join(format!(
            "{}-{}", fixture.root.file_name().unwrap().to_string_lossy(), &plan.reference.rsplit('/').next().unwrap()[..8]
        ));
        assert_eq!(plan.directory, expected);
    }

    #[test]
    fn linked_worktree_directories_are_refused() {
        let fixture = Fixture::new();
        let copy = fixture.root.parent().unwrap().join(format!("linked-{}", format::new_id()));
        let text = copy.to_string_lossy().into_owned();
        fixture.git.text(&["worktree", "add", "--detach", "--quiet", &text, &fixture.task_tip]).unwrap();
        let error = plan_contribution(&fixture.git, &fixture.item, "Alice", Some(&copy.join("child"))).unwrap_err();
        assert!(error.to_string().contains("worktree") || error.to_string().contains("inside"), "{error}");
        let _ = fixture.git.text(&["worktree", "remove", "--force", &text]);
        let _ = std::fs::remove_dir_all(&copy);
    }

    #[test]
    fn plan_requires_a_project_design_to_open() {
        let fixture = Fixture::new();
        let manifest = fixture.root.join(".intcad/project.toml");
        let original = std::fs::read_to_string(&manifest).unwrap();
        let without = original.lines()
            .filter(|line| !line.trim_start().starts_with("designs"))
            .collect::<Vec<_>>().join("\n") + "\n";
        let tree = fixture.git.tree_from(
            Some(&fixture.task_tip),
            &[(".intcad/project.toml".into(), Some(without.into_bytes()))],
        ).unwrap();
        let moved = fixture.git.commit_object(&tree, &[fixture.task_tip.clone()], "drop design\n").unwrap();
        fixture.git.text(&["update-ref", &fixture.reference, &moved, &fixture.task_tip]).unwrap();
        let error = plan_contribution(&fixture.git, &fixture.item, "Alice", None).unwrap_err();
        assert!(error.to_string().contains("design"), "{error}");
    }

    #[test]
    fn every_accepted_label_reads_back_identically() {
        let fixture = Fixture::new();
        let edge = "x".repeat(64);
        for label in ["A", "Alice Smith", "设计者", "أليس", "🚀 rocket", "x-y_z.1", edge.as_str()] {
            let plan = fixture.plan(label, None);
            let started = start_contribution(&fixture.git, &human(), &plan).unwrap();
            assert_eq!(
                super::super::panel_compare::contribution_label(
                    &fixture.git, &started.reference, &fixture.reference,
                ).as_deref(),
                Some(plan.label.as_str()),
                "label {label:?} round-trips"
            );
            fixture.cleanup(&plan);
        }
    }

    #[test]
    fn plan_refuses_bidi_and_format_characters_in_labels() {
        let fixture = Fixture::new();
        for label in [
            "Ali\u{202e}ce", "Ali\u{2066}ce", "Ali\u{2028}ce", "Ali\u{200b}ce",
            "Ali\u{feff}ce", "Ali\u{00ad}ce", "Ali\u{2060}ce",
        ] {
            let error = plan_contribution(&fixture.git, &fixture.item, label, None).unwrap_err();
            let text = error.to_string();
            assert!(text.contains("1–64") || text.contains("control") || text.contains("format"), "{label:?}: {text}");
            assert!(fixture.git.refs(&["refs/heads/work"]).unwrap().is_empty());
        }
    }

    #[test]
    fn label_lookup_verifies_the_start_commit_shape() {
        let fixture = Fixture::new();
        let main = fixture.git.resolve("HEAD").unwrap();
        let task_tree = fixture.git.commit_tree(&fixture.task_tip).unwrap();
        let main_tree = fixture.git.commit_tree(&main).unwrap();
        let commit = |tree: &str, parent: &str, message: &str| {
            fixture.git.commit_object(tree, &[parent.into()], message).unwrap()
        };
        let branch = |name: &str, start: &str| {
            let reference = format!("refs/heads/work/{}/{name}", fixture.item);
            fixture.git.text(&["update-ref", &reference, start]).unwrap();
            reference
        };
        let label = |reference: &str| {
            super::super::panel_compare::contribution_label(
                &fixture.git, reference, &fixture.reference,
            )
        };
        let subject = "Work Items: start contribution\n\nIntCAD-Contribution-Label: Alice\n";

        let wrong_subject = commit(&task_tree, &fixture.task_tip, "Work Items: begin contribution\n\nIntCAD-Contribution-Label: Alice\n");
        assert_eq!(label(&branch(&format::new_id(), &wrong_subject)), None, "a non-start subject is not read");
        let trailer_elsewhere = commit(&task_tree, &fixture.task_tip, "Work Items: publish contribution\n\nIntCAD-Contribution-Label: Alice\n");
        assert_eq!(label(&branch(&format::new_id(), &trailer_elsewhere)), None, "a trailer on a non-start commit is not read");
        let changed = fixture.git.tree_from(Some(&fixture.task_tip), &[("Bracket.sc".into(), Some(b"changed\n".to_vec()))]).unwrap();
        let tree_mismatch = commit(&changed, &fixture.task_tip, subject);
        assert_eq!(label(&branch(&format::new_id(), &tree_mismatch)), None, "a start commit must hold its parent's tree");
        let duplicate = commit(&task_tree, &fixture.task_tip, "Work Items: start contribution\n\nIntCAD-Contribution-Label: Alice\nIntCAD-Contribution-Label: Bob\n");
        assert_eq!(label(&branch(&format::new_id(), &duplicate)), None, "exactly one trailer is required");
        let based_on_main = commit(&main_tree, &main, subject);
        assert_eq!(label(&branch(&format::new_id(), &based_on_main)), None, "a branch based on main is not a contribution start");
        let two_parents = fixture.git.commit_object(&task_tree, &[fixture.task_tip.clone(), main.clone()], subject).unwrap();
        assert_eq!(label(&branch(&format::new_id(), &two_parents)), None, "a start commit has exactly one parent");

        let plan = fixture.plan("Alice", None);
        let started = start_contribution(&fixture.git, &human(), &plan).unwrap();
        assert_eq!(label(&started.reference).as_deref(), Some("Alice"));
        fixture.cleanup(&plan);
    }

    #[test]
    fn label_survives_a_task_that_now_contains_the_start() {
        let fixture = Fixture::new();
        let plan = fixture.plan("Alice", None);
        let started = start_contribution(&fixture.git, &human(), &plan).unwrap();
        let tree = fixture.git.commit_tree(&fixture.task_tip).unwrap();
        let published = fixture.git.commit_object(
            &tree,
            &[fixture.task_tip.clone(), started.start_commit.clone()],
            "Work Items: publish contribution\n",
        ).unwrap();
        fixture.git.text(&["update-ref", &fixture.reference, &published, &fixture.task_tip]).unwrap();
        assert_eq!(
            super::super::panel_compare::contribution_label(
                &fixture.git, &started.reference, &fixture.reference,
            ).as_deref(),
            Some("Alice"),
            "the start commit is still found by shape after the task contains it"
        );
        fixture.cleanup(&plan);
    }

    /// Move the task branch to a version whose manifest lists no design at all.
    fn without_primary_design(fixture: &Fixture) -> String {
        let manifest = fixture.root.join(".intcad/project.toml");
        let original = std::fs::read_to_string(&manifest).unwrap();
        let without = original.lines()
            .filter(|line| !line.trim_start().starts_with("designs"))
            .collect::<Vec<_>>().join("\n") + "\n";
        let tree = fixture.git.tree_from(
            Some(&fixture.task_tip),
            &[(".intcad/project.toml".into(), Some(without.into_bytes()))],
        ).unwrap();
        let moved = fixture.git.commit_object(&tree, &[fixture.task_tip.clone()], "drop design\n").unwrap();
        fixture.git.text(&["update-ref", &fixture.reference, &moved, &fixture.task_tip]).unwrap();
        moved
    }

    #[test]
    fn plan_uses_the_selected_design_when_the_manifest_lists_none() {
        let fixture = Fixture::new();
        without_primary_design(&fixture);
        let error = plan_contribution(&fixture.git, &fixture.item, "Alice", None).unwrap_err();
        assert!(error.to_string().contains("design"), "{error}");
        let plan = plan_contribution_with_design(
            &fixture.git, &fixture.item, "Alice", None, Some("Bracket.sc"),
        ).unwrap();
        assert_eq!(plan.item, fixture.item);
        assert_eq!(plan.task_tip, fixture.git.ref_target(&fixture.reference).unwrap().unwrap());
        let error = plan_contribution_with_design(
            &fixture.git, &fixture.item, "Alice", None, Some("Missing.sc"),
        ).unwrap_err();
        assert!(error.to_string().contains("recorded design"), "{error}");
    }

    #[test]
    fn a_revocation_just_before_publishing_the_contribution_ref_leaves_no_ref() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        let fixture = Fixture::new();
        let plan = fixture.plan("Alice", None);
        let revoked = Arc::new(AtomicBool::new(false));
        let hook = revoked.clone();
        set_test_before_contribution_ref(Box::new(move || hook.store(true, Ordering::Release)));
        let admission: action::WriteAdmission = {
            let revoked = revoked.clone();
            Arc::new(move || !revoked.load(Ordering::Acquire))
        };
        let error = action::with_write_admission(&admission, || {
            let scoped = Git::open(&fixture.root).unwrap();
            start_contribution(&scoped, &human(), &plan)
        })
        .unwrap_err();
        assert!(matches!(
            error,
            ContributionError::Refused { reason: super::super::RefusalReason::CheckoutChanged, .. }
        ), "{error}");
        assert!(fixture.git.ref_target(&plan.reference).unwrap().is_none(), "a last-moment refusal published the ref");
        assert!(!plan.directory.exists(), "a last-moment refusal created the checkout");
    }

    #[test]
    fn a_revocation_after_publishing_the_contribution_ref_is_read_back() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        let fixture = Fixture::new();
        let plan = fixture.plan("Alice", None);
        let revoked = Arc::new(AtomicBool::new(false));
        let hook = revoked.clone();
        set_test_after_contribution_ref(Box::new(move || hook.store(true, Ordering::Release)));
        let admission: action::WriteAdmission = {
            let revoked = revoked.clone();
            Arc::new(move || !revoked.load(Ordering::Acquire))
        };
        let error = action::with_write_admission(&admission, || {
            let scoped = Git::open(&fixture.root).unwrap();
            start_contribution(&scoped, &human(), &plan)
        })
        .unwrap_err();
        assert!(matches!(error, ContributionError::Action(ActionError::Verification(_))),
            "a published ref is settled as a partial write, never as no effect: {error}");
        assert!(fixture.git.ref_target(&plan.reference).unwrap().is_some(), "the published ref is read back");
        assert!(!plan.directory.exists(), "the checkout was not created");
    }
}
