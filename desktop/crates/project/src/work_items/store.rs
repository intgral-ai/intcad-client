//! Project initialization, item creation, discovery and reading.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use super::action::{self, ActionError};
use super::actor::{Actor, actor_of_commit};
use super::format::{self, Event, FormatError, Item, KINDS, Link};
use super::git::{self, Git, GitError, Version};
use super::kinds;
use super::lock;
use super::policy::{self, Change, KIND_CHANGE, PARENT_FIXED, Refusal};

/// The most alternatives one decision may offer.
const MAX_DECISION_ALTERNATIVES: usize = 16;
/// The bounded decision history checked before attributing an alternative a person may waive.
/// Measured with headroom: the worst scan uses one path log, one blob read per version and one
/// actor log per candidate/review change, well inside the normal-operation spawn budget.
const MAX_DECISION_PROPOSAL_HISTORY: usize = 64;
/// The longest accepted reason in a decision choice, in bytes.
const MAX_CHOICE_REASON_BYTES: usize = 2000;
/// The refusal for two alternatives of one decision that name the same frozen review.
pub(crate) const SHARED_REVIEW: &str =
    "two alternatives name the same frozen review; offer one alternative for each reviewed design";
/// The most local task and contribution refs checked for one alternative's candidate.
const MAX_CANDIDATE_REFS: usize = 1024;

/// Linked local goal ids with the tips they were read at, and goals skipped with a reason.
type LinkedGoals = (Vec<(String, String)>, Vec<(String, String)>);

/// Why the store refused an operation.
#[derive(Debug)]
pub enum StoreError {
    /// The folder is not a project or has an ambiguous repository root.
    NotAProject(String),
    /// Git could not be used, or a Git command failed.
    Git(GitError),
    /// A definition or event is malformed.
    Format(FormatError),
    /// More than one tip has the same id, and none was chosen.
    Ambiguous { id: String, tips: Vec<String> },
    /// The named item or branch does not exist.
    Missing(String),
    /// The caller's expected revision no longer matches the branch.
    Conflict {
        ref_name: String,
        expected: String,
        found: String,
    },
    /// An action could not be recorded.
    Action(ActionError),
    /// The policy refused the change, with its text unchanged.
    Refused(String),
    /// The definition on a branch is for a different item than the branch names.
    Mismatch(String),
    /// Another writer holds the project lock.
    Lock(lock::LockError),
    /// A file could not be read or written.
    Io(String),
    /// The `git` executable could not be started at all (usually it is not installed).
    GitMissing(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAProject(message) => write!(f, "{message}"),
            Self::Git(error) => write!(f, "{error}"),
            Self::Format(error) => write!(f, "{error}"),
            Self::Ambiguous { id, tips } => write!(
                f,
                "`{id}` has different tips ({}); inspect the refs and choose one explicitly",
                tips.join(", ")
            ),
            Self::Missing(id) => write!(f, "`{id}` does not exist as a Work Item definition"),
            Self::Conflict {
                ref_name,
                expected,
                found,
            } => write!(
                f,
                "`{ref_name}` moved from {expected} to {found}; reload the item before recording"
            ),
            Self::Action(error) => write!(f, "{error}"),
            Self::Refused(message) => write!(f, "{message}"),
            Self::Mismatch(message) => write!(f, "{message}"),
            Self::Lock(error) => write!(f, "{error}"),
            Self::Io(message) => write!(f, "{message}"),
            Self::GitMissing(message) => write!(f, "{message}; install Git to use versioned Work Items"),
        }
    }
}

impl std::error::Error for StoreError {}

impl StoreError {
    /// Whether the refusal comes from Git having no author identity.
    pub fn is_identity(&self) -> bool {
        match self {
            Self::Git(error) => error.is_identity(),
            Self::Action(error) => error.is_identity(),
            _ => false,
        }
    }
}

impl From<GitError> for StoreError {
    fn from(error: GitError) -> Self {
        Self::Git(error)
    }
}

fn init_git_version() -> Result<Version, StoreError> {
    match git::version().and_then(git::require_version) {
        Err(GitError::Unavailable(message)) => Err(StoreError::GitMissing(message)),
        result => result.map_err(StoreError::from),
    }
}
impl From<FormatError> for StoreError {
    fn from(error: FormatError) -> Self {
        Self::Format(error)
    }
}
impl From<ActionError> for StoreError {
    fn from(error: ActionError) -> Self {
        Self::Action(error)
    }
}
impl From<Refusal> for StoreError {
    fn from(error: Refusal) -> Self {
        Self::Refused(error.0)
    }
}
impl From<lock::LockError> for StoreError {
    fn from(error: lock::LockError) -> Self {
        Self::Lock(error)
    }
}

/// What a caller may create. Unknown extension members are preserved.
#[derive(Clone, Debug, Default)]
pub struct CreateDraft {
    pub kind: String,
    pub title: String,
    pub key: Option<String>,
    pub description: String,
    pub links: Vec<Link>,
    pub extra: Map<String, Value>,
}

/// A person's handoff, already parsed by the native panel. Request identity is separate.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoalDelegation {
    pub description: String,
    pub design: String,
    pub requirements: Vec<DelegatedRequirement>,
    #[serde(default)]
    pub extract: bool,
}

/// One requirement of a handoff: the person's own words, and the limit the app measures
/// when they chose one. `Manual` is plain text the person checks.
#[derive(Clone, Debug, PartialEq)]
pub struct DelegatedRequirement {
    pub text: String,
    pub constraint: kinds::Constraint,
}

impl From<&str> for DelegatedRequirement {
    fn from(text: &str) -> Self {
        Self { text: text.into(), constraint: kinds::Constraint::Manual }
    }
}

impl From<String> for DelegatedRequirement {
    fn from(text: String) -> Self {
        Self { text, constraint: kinds::Constraint::Manual }
    }
}

/// The limit beside a requirement's text, as the panel's pages send and read it: the same
/// shape the requirement card uses.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum DelegatedLimit {
    Manual,
    Volume { design: String, max_mm3: f64 },
    Envelope { design: String, max_mm: [f64; 3] },
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct TypedRequirement {
    text: String,
    constraint: DelegatedLimit,
}

/// Plain text alone is a requirement a person checks, exactly as the form has always sent it.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
enum DelegatedRequirementWire {
    Text(String),
    Typed(TypedRequirement),
}

impl<'de> serde::Deserialize<'de> for DelegatedRequirement {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match DelegatedRequirementWire::deserialize(deserializer)? {
            DelegatedRequirementWire::Text(text) => text.into(),
            DelegatedRequirementWire::Typed(TypedRequirement { text, constraint }) => Self {
                text,
                constraint: match constraint {
                    DelegatedLimit::Manual => kinds::Constraint::Manual,
                    DelegatedLimit::Volume { design, max_mm3 } => kinds::Constraint::VolumeLimit { path: design, max_mm3 },
                    DelegatedLimit::Envelope { design, max_mm } => kinds::Constraint::Envelope { path: design, max_mm },
                },
            },
        })
    }
}

impl serde::Serialize for DelegatedRequirement {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let constraint = match &self.constraint {
            kinds::Constraint::Manual => return DelegatedRequirementWire::Text(self.text.clone()).serialize(serializer),
            kinds::Constraint::VolumeLimit { path, max_mm3 } => DelegatedLimit::Volume { design: path.clone(), max_mm3: *max_mm3 },
            kinds::Constraint::Envelope { path, max_mm } => DelegatedLimit::Envelope { design: path.clone(), max_mm: *max_mm },
        };
        DelegatedRequirementWire::Typed(TypedRequirement { text: self.text.clone(), constraint }).serialize(serializer)
    }
}

impl GoalDelegation {
    /// What is wrong with a requirement's limit, decided from the handoff alone: a limit must be
    /// on the design the goal is for and within what the app can measure. It reads nothing.
    pub fn limit_fault(&self) -> Option<String> {
        self.requirements.iter().find_map(|requirement| {
            match &requirement.constraint {
                kinds::Constraint::VolumeLimit { path, .. } | kinds::Constraint::Envelope { path, .. }
                    if path != &self.design => return Some("a requirement's limit names a design the goal is not for".into()),
                _ => {}
            }
            kinds::validate_constraint(&requirement.constraint).err().map(|error| error.to_string())
        })
    }

    /// Everything a handoff must satisfy before any of it is recorded. It reads nothing.
    pub fn validate(&self) -> Result<(), StoreError> {
        if self.description.trim().is_empty() || self.description.len() > 8_000 || self.requirements.len() > 64
            || self.requirements.iter().any(|requirement| requirement.text.trim().is_empty() || requirement.text.len() > 800)
        {
            return Err(StoreError::Refused("the handoff needs a person's goal and valid requirement text".into()));
        }
        match self.limit_fault() {
            Some(fault) => Err(StoreError::Refused(fault)),
            None => Ok(()),
        }
    }
}

fn require_inventory_design(git: &Git, base: &str, path: &str) -> Result<(), StoreError> {
    if super::panel_definition::requirement_models(git, base)?.iter().any(|design| design == path) {
        Ok(())
    } else {
        Err(StoreError::Refused("the design is not in the project's recorded inventory".into()))
    }
}

fn reserved_panel_id(request: &str, part: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(b"IntCAD panel creation\0");
    digest.update(request.as_bytes());
    digest.update(b"\0");
    digest.update(part.as_bytes());
    format!("{:x}", digest.finalize())[..32].to_owned()
}

/// An item definition now committed on its task branch.
#[derive(Clone, Debug, PartialEq)]
pub struct Created {
    pub item: Item,
    pub branch: String,
    pub commit: String,
    pub tree: String,
}

/// Where one definition was found.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub ref_name: String,
    pub tip: String,
    pub source: Source,
    pub item: Option<Item>,
    pub error: Option<String>,
    /// The typed situation that belongs with `error`; `Changed` when there is none.
    pub error_situation: super::Situation,
}

/// A local or fetched ref.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Local,
    Remote(String),
}

/// One item id and every tip that claims it.
#[derive(Clone, Debug, PartialEq)]
pub struct Discovery {
    pub id: String,
    pub found: Vec<Found>,
}

impl Discovery {
    /// The tips, deduplicated by object id.
    pub fn tips(&self) -> Vec<String> {
        let mut seen = BTreeSet::new();
        let mut tips = Vec::new();
        for found in &self.found {
            if seen.insert(found.tip.clone()) {
                tips.push(found.tip.clone());
            }
        }
        tips
    }
    /// Whether two locations hold different definitions for this id.
    pub fn divergent(&self) -> bool {
        self.tips().len() > 1
    }

    /// The errors reported at any tip.
    pub fn errors(&self) -> Vec<String> {
        self.found
            .iter()
            .filter_map(|found| found.error.clone())
            .collect()
    }
}

/// The proposed initialization, shown before anything is written.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct InitPlan {
    pub root: PathBuf,
    pub create_repository: bool,
    /// Whether confirmation writes a baseline commit. This is a root commit in an unborn
    /// repository, and a "project files" commit on top of HEAD when an existing repository
    /// already has history but not this project's files.
    pub create_baseline: bool,
    pub tracked_files: usize,
    /// Changes already in the work tree that must be inspected or committed first.
    pub pending: Vec<String>,
    pub exclusions: Vec<String>,
    /// The exact baseline files, with their byte digests and Git modes. In an unborn
    /// repository this is the whole root commit; with existing history it is only the project
    /// files that are untracked or differ from HEAD.
    pub baseline_files: BTreeMap<String, BaselineFile>,
    pub target_ref: Option<String>,
    additional_paths: Vec<String>,
    observed_head: Option<String>,
}

impl InitPlan {
    /// Whether the baseline commit goes on top of an existing HEAD instead of being rootless.
    pub fn project_files_commit(&self) -> bool {
        self.create_baseline && self.observed_head.is_some()
    }

    /// The commit the preview read HEAD at, for the folded Technical details. `None` in an
    /// unborn repository.
    pub fn observed_head(&self) -> Option<&str> {
        self.observed_head.as_deref()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BaselineFile {
    pub sha256: String,
    pub mode: String,
    /// For a tracked file that differs from HEAD, the digest of the bytes HEAD holds. `None` for
    /// a new file or an unborn baseline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_sha256: Option<String>,
}

impl InitPlan {
    /// A confirmation for this project, file set and revision, not a write permission.
    pub fn confirmation(&self) -> Result<String, StoreError> {
        let bytes = serde_json::to_vec(self).map_err(|error| StoreError::Io(error.to_string()))?;
        Ok(init_digest(&bytes))
    }
}

/// A commit's relation to a Work Items ref.
#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    pub ref_name: String,
    pub commit: String,
    pub tree: String,
    pub recorded: bool,
}

/// A confirmed requirement and the goal branches that received its definition.
///
/// `carried` holds one commit for each goal branch this call updated. `skipped` names every
/// linked goal that could not be updated, every local ref that mentions this requirement but
/// whose definition cannot be read, and any failure that applies to no single goal under `"*"`,
/// with the reason. Unrelated broken refs are not listed.
#[derive(Clone, Debug, PartialEq)]
pub struct Confirmed {
    pub requirement: Commit,
    pub carried: Vec<Commit>,
    pub skipped: Vec<(String, String)>,
}

/// One definition edit recorded for an actor.
///
/// `skipped` names every linked goal that could not receive a newly edited confirmed
/// requirement, and any failure that applies to no single goal under `"*"`, with the reason.
/// The edit itself is already committed: later failures are reported here, never as an `Err`.
#[derive(Clone, Debug, PartialEq)]
pub struct Edited {
    pub commit: Commit,
    pub skipped: Vec<(String, String)>,
}

impl std::ops::Deref for Edited {
    type Target = Commit;

    fn deref(&self) -> &Self::Target {
        &self.commit
    }
}

/// A Work Items store over one repository. Cheap to reopen; no index is cached.
#[derive(Debug)]
pub struct WorkItems {
    git: Git,
}

impl WorkItems {
    /// Open a project that has `.intcad/` and whose root is the repository root.
    pub fn open(root: &Path) -> Result<Self, StoreError> {
        let project = crate::project::Project::open(root)
            .map_err(|error| StoreError::NotAProject(error.to_string()))?;
        let root = project.root();
        let git = Git::open(root)?;
        Ok(Self { git })
    }

    /// Open a project and give every later read one bounded Git handle. Background readers use
    /// this so a hung command ends with a typed error instead of holding the owner slot forever.
    pub fn open_bounded(root: &Path, until: std::time::Instant, commands: usize) -> Result<Self, StoreError> {
        let project = crate::project::Project::open(root)
            .map_err(|error| StoreError::NotAProject(error.to_string()))?;
        let git = Git::open_bounded(project.root(), until, commands)?;
        Ok(Self { git })
    }

    pub fn open_evidence_read(root: &Path) -> Result<Self, StoreError> {
        Self::open_bounded(root, std::time::Instant::now() + std::time::Duration::from_secs(60), 2048)?
            .exact_local_reads()
    }

    /// Open a writer for a response to exact local evidence, never replacement objects.
    pub fn open_exact_writer(root: &Path) -> Result<Self, StoreError> {
        Self::open(root)?.exact_local_reads()
    }

    /// The repository this store reads.
    pub fn git(&self) -> &Git {
        &self.git
    }

    pub(super) fn exact_local_reads(self) -> Result<Self, StoreError> {
        let git = self.git.exact_local_objects();
        if git.is_partial_clone()? {
            return Err(StoreError::NotAProject("read-only discovery requires a complete local repository, not a partial clone".into()));
        }
        Ok(Self { git })
    }
    /// The project root.
    pub fn root(&self) -> &Path {
        self.git.root()
    }

    /// What initialization would create. Nothing is written.
    pub fn plan_init(root: &Path) -> Result<InitPlan, StoreError> {
        Self::plan_init_with_paths(root, &[])
    }

    /// Preview the project manifest's files and explicit additional dependency paths.
    pub fn plan_init_with_paths(root: &Path, additional_paths: &[String]) -> Result<InitPlan, StoreError> {
        let project = crate::project::Project::open(root)
            .map_err(|error| StoreError::NotAProject(error.to_string()))?;
        let root = std::fs::canonicalize(project.root()).map_err(|error| StoreError::Io(error.to_string()))?;
        let root = crate::path::plain_path(&root)
            .map_err(|error| StoreError::NotAProject(error.to_string()))?;
        let version = init_git_version()?;
        let output = crate::path::git_command_in(&root)
            .map_err(|error| StoreError::NotAProject(error.to_string()))?
            .args(["rev-parse", "--show-toplevel"])
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env("LC_ALL", "C")
            .output()
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    StoreError::GitMissing(format!("could not run `git`: {error}"))
                } else {
                    StoreError::NotAProject(format!("could not run `git`: {error}"))
                }
            })?;
        let create_repository = if output.status.success() {
            let toplevel = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
            let toplevel = std::fs::canonicalize(&toplevel)
                .ok()
                .and_then(|path| crate::path::plain_path(&path).ok())
                .unwrap_or(toplevel);
            if toplevel != root {
                return Err(StoreError::NotAProject(format!(
                    "the project is inside another Git repository rooted at `{}`",
                    toplevel.display()
                )));
            }
            false
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if !stderr.contains("not a git repository") {
                return Err(StoreError::NotAProject(format!(
                    "`git rev-parse` failed: {}",
                    stderr.trim()
                )));
            }
            true
        };
        let mut observed_head = None;
        let mut target_ref = create_repository.then(|| "refs/heads/main".to_string());
        let mut tracked_files = 0;
        let mut pending = Vec::new();
        let mut existing_git = None;
        if !create_repository {
            let git = Git::open_with_version(&root, version)?;
            let head = if git.has_head()? { Some(git.resolve("HEAD")?) } else { None };
            target_ref = match git.text(&["symbolic-ref", "--quiet", "HEAD"]) {
                Ok(target) => Some(target),
                Err(_) if head.is_some() => None,
                Err(error) => return Err(error.into()),
            };
            tracked_files = git.text(&["ls-files", "-z"])?.split_terminator('\0').count();
            pending = git.blocking_status()?
                .into_iter().map(|entry| format!("{} {}", entry.code, entry.path)).collect();
            observed_head = head;
            existing_git = Some(git);
        }
        let additional_paths: Vec<String> = additional_paths.iter().cloned().collect::<BTreeSet<_>>().into_iter().collect();
        let (create_baseline, baseline_files) = if let Some(head) = observed_head.as_deref() {
            // Existing history: include exactly the project baseline files that are untracked
            // or differ from HEAD. Committing them is what makes Work Items writes possible;
            // every other dirty path stays out of the commit (and blocks confirmation).
            if !additional_paths.is_empty() {
                return Err(StoreError::NotAProject("an existing baseline cannot be extended by initialization".into()));
            }
            let git = existing_git.as_ref().expect("an existing repository has a Git handle");
            let mut files = BTreeMap::new();
            for path in baseline_paths(&root, &project, &[])? {
                let (mut file, bytes) = init_file(&root, &path)?;
                let blob = git.hash_blob(&bytes)?;
                let tracked = git.tree_entry(head, &path)?;
                let same = matches!(
                    &tracked,
                    Some((mode, object)) if mode == &file.mode && object == &blob
                );
                if !same {
                    file.old_sha256 = git.blob(head, &path)?.as_deref().map(init_digest);
                    files.insert(path, file);
                }
            }
            if files.is_empty() && !init_index_matches(git, head)? {
                return Err(GitError::OtherChanges("the index does not match the existing project history".into()).into());
            }
            (!files.is_empty(), files)
        } else {
            let files = baseline_paths(&root, &project, &additional_paths)?.into_iter()
                .map(|path| init_file(&root, &path).map(|(file, _)| (path, file)))
                .collect::<Result<_, _>>()?;
            (true, files)
        };
        let exclusions = vec![
            ".intcad/cache/ (local cache, never committed)".to_string(),
            "draft staging and recovery journals under .git/intcad-work-items/".to_string(),
            "Files not named in the baseline preview are excluded. Select additional project dependencies explicitly.".to_string(),
        ];
        Ok(InitPlan {
            root,
            create_repository,
            create_baseline,
            tracked_files,
            pending,
            exclusions,
            baseline_files,
            target_ref,
            additional_paths,
            observed_head,
        })
    }

    /// Whether Git can name an author and committer for this project now, from its repository,
    /// user or system configuration. An unborn repository has no local configuration to read yet.
    pub fn identity_available(root: &Path) -> Result<bool, StoreError> {
        let root = crate::path::plain_path(root)
            .map_err(|error| StoreError::NotAProject(error.to_string()))?;
        // Inside a repository, ask the same command path every writer uses: the answer must not
        // differ from what `Git::require_identity` will decide when the person confirms.
        match Git::open(&root) {
            Ok(git) => return Ok(git.require_identity().is_ok()),
            Err(GitError::Unavailable(message)) => return Err(StoreError::GitMissing(message)),
            Err(error @ (GitError::TooOld { .. } | GitError::VersionUnknown(_))) => return Err(error.into()),
            Err(_) => {}
        }
        for name in ["GIT_AUTHOR_IDENT", "GIT_COMMITTER_IDENT"] {
            let output = crate::path::git_command_in(&root)
                .map_err(|error| StoreError::NotAProject(error.to_string()))?
                .args(["var", name])
                .env_remove("GIT_DIR")
                .env_remove("GIT_WORK_TREE")
                .env("LC_ALL", "C")
                .output()
                .map_err(|error| {
                    if error.kind() == std::io::ErrorKind::NotFound {
                        StoreError::GitMissing(format!("could not run `git`: {error}"))
                    } else {
                        StoreError::NotAProject(format!("could not run `git`: {error}"))
                    }
                })?;
            if !output.status.success() {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Write the repository-local author identity without touching a branch, HEAD or any
    /// project file. Used by the desktop's "Set Git name and email" form, including on a
    /// detached HEAD. In a linked worktree `git config --local` writes the shared repository
    /// configuration, which is the identity every checkout of this repository uses.
    pub fn set_local_identity(root: &Path, name: &str, email: &str) -> Result<(), StoreError> {
        let git = Git::open(root)?;
        let _guard = lock::Lock::acquire(&git)?;
        git.set_local_identity(name, email)?;
        Ok(())
    }

    /// Apply a previewed initialization. A repository is made at the project root; a baseline
    /// commit is written before any task branch exists.
    pub fn apply_init(plan: &InitPlan) -> Result<Self, StoreError> {
        Self::apply_init_with_identity(plan, None)
    }

    /// Apply a previewed initialization, optionally writing a name and email into the
    /// repository's local configuration first. Global Git configuration is never changed.
    pub fn apply_init_with_identity(
        plan: &InitPlan,
        identity: Option<(&str, &str)>,
    ) -> Result<Self, StoreError> {
        if &Self::plan_init_with_paths(&plan.root, &plan.additional_paths)? != plan {
            return Err(StoreError::NotAProject("the project changed after the preview; review a new initialization plan".into()));
        }
        // Check at the write boundary as well as at the start of read-only revalidation.
        let version = init_git_version()?;
        if plan.create_repository {
            let output = crate::path::git_command_in(&plan.root)
                .map_err(|error| StoreError::Io(error.to_string()))?
                .args(["-c", "init.templateDir=", "init", "-q"])
                .env_remove("GIT_DIR")
                .env_remove("GIT_WORK_TREE")
                .env("LC_ALL", "C")
                .output()
                .map_err(|error| StoreError::Io(format!("could not run `git init`: {error}")))?;
            if !output.status.success() {
                return Err(StoreError::Io(format!(
                    "`git init` failed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                )));
            }
        }
        let git = Git::open_with_version(&plan.root, version)?;
        let _guard = lock::Lock::acquire(&git)?;
        action::require_checkout_idle(&git, action::CheckoutAdmission::HoldingLock)?;
        if plan.create_repository && !git.has_head()? {
            git.text(&["symbolic-ref", "HEAD", "refs/heads/main"])?;
        }
        if let Some((name, email)) = identity {
            git.set_local_identity(name, email)?;
        }
        let unsafe_configuration = git.unsafe_configuration()?;
        if !unsafe_configuration.is_empty() {
            return Err(StoreError::Action(ActionError::UnsafeConfiguration(
                unsafe_configuration,
            )));
        }
        git.identity()?;
        let head = if git.has_head()? { Some(git.resolve("HEAD")?) } else { None };
        if head != plan.observed_head {
            return Err(StoreError::NotAProject("the project baseline moved after the preview".into()));
        }
        if plan.create_baseline {
            let mut selected = Vec::with_capacity(plan.baseline_files.len());
            for (path, reviewed) in &plan.baseline_files {
                let (file, bytes) = init_file(&plan.root, path)?;
                // The old digest describes HEAD, not the work-tree bytes; compare the bytes and
                // mode that are about to be committed.
                if file.sha256 != reviewed.sha256 || file.mode != reviewed.mode {
                    return Err(StoreError::NotAProject(format!("`{path}` changed after the preview")));
                }
                selected.push((path.clone(), file.mode, git.write_blob(&bytes)?));
            }
            let branch = git.text(&["symbolic-ref", "--quiet", "HEAD"])?;
            if plan.target_ref.as_deref() != Some(branch.as_str()) {
                return Err(StoreError::NotAProject("the target branch changed after the preview".into()));
            }
            let (tree, message, old, staged_baseline) = if let Some(parent) = head.as_deref() {
                // Existing history: commit exactly the previewed project files on top of HEAD.
                // Anything else dirty in the repository refuses with the list; no other path is
                // ever part of this commit.
                let tree = git.tree_with_base(parent, &selected)?;
                let staged_baseline = init_index_matches(&git, &tree)?;
                let status = git.blocking_status().map_err(|error| GitError::CheckoutRead(error.to_string()))?;
                let unexpected: Vec<_> = status
                    .into_iter()
                    .filter(|entry| {
                        !plan.baseline_files.contains_key(&entry.path)
                            || !(matches!(entry.code.as_str(), " M" | "??")
                                || staged_baseline && matches!(entry.code.as_str(), "M " | "A "))
                    })
                    .collect();
                if !unexpected.is_empty() {
                    return Err(StoreError::Action(super::action::dirty_action(&git, unexpected)));
                }
                (tree, "Commit the project files\n", Some(parent.to_string()), staged_baseline)
            } else {
                let tree = git.baseline_tree(&selected)?;
                let staged_baseline = init_index_matches(&git, &tree)?;
                let status = git.status()?;
                if status.iter().any(|entry| !(entry.code == "??" || staged_baseline && entry.code == "A "))
                    || !staged_baseline && !git.text(&["ls-files", "-z"])?.is_empty()
                {
                    return Err(StoreError::NotAProject("the index already contains staged files; commit or review them before initializing Work Items".into()));
                }
                (tree, "Initialize the project baseline\n", None, staged_baseline)
            };
            let commit = git.commit_object(&tree, old.as_slice(), message)?;
            // Install and verify the index before advertising the baseline in history.
            if !staged_baseline {
                git.text_without_hooks(&["read-tree", &tree])?;
            }
            if !init_index_matches(&git, &tree)? {
                return Err(GitError::OtherChanges("the index does not match the reviewed project baseline".into()).into());
            }
            let update = super::git::RefUpdate {
                name: branch,
                old: old.clone().unwrap_or_else(|| "0".repeat(commit.len())),
                new: commit,
            };
            if let Err((error, unchanged)) = action::update_ref_checked(&git, &update) {
                if unchanged && !staged_baseline {
                    rollback_setup_index(&git, old.as_deref(), &selected).map_err(|restore| {
                        ActionError::Verification(format!("setup failed ({error}) and its index entries could not be restored ({restore})"))
                    })?;
                }
                return Err(error.into());
            }
        } else if identity.is_none() {
            // A bare no-op confirmation keeps the old refusal for a dirty existing repository;
            // the identity-only form must be usable precisely when a write is refused for a
            // missing name and email, so writing the identity does not demand a clean tree.
            let dirty = git.blocking_status().map_err(|error| GitError::CheckoutRead(error.to_string()))?;
            if !dirty.is_empty() {
                return Err(StoreError::Action(super::action::dirty_action(&git, dirty)));
            }
        }
        Ok(Self { git })
    }

    /// Check ref names only; this does not need objects in a partial clone.
    pub(super) fn has_task_refs(&self) -> Result<bool, StoreError> {
        Ok(self.git.refs(&["refs/heads/task", "refs/remotes"])?.iter()
            .any(|(name, _)| task_ref_parts(name).is_some_and(|(_, id)| !id.is_empty())))
    }

    /// Create one definition for an actor: authorize it, base it on the right branch, then
    /// record it with the actor's trailers. The caller cannot choose the base.
    pub fn create_as(&self, actor: &Actor, draft: CreateDraft) -> Result<Created, StoreError> {
        self.create_as_subject(actor, draft, None, None, None)
    }

    /// The same design inventory used by the typed definition forms.
    pub fn panel_designs(&self) -> Result<Vec<String>, StoreError> {
        let tip = self.default_branch_tip()?;
        Ok(super::panel_definition::requirement_models(&self.git, &tip)?)
    }

    /// A retry looks for exactly the records this request can have made. It never
    /// retries an uncertain create under a different item id.
    pub fn record_delegated_goal(
        &self, actor: &Actor, request: &str, draft: &GoalDelegation, verify_only: bool,
    ) -> Result<String, StoreError> {
        format::safe_id(request)?;
        if actor.is_agent() {
            return Err(StoreError::Refused("the handoff needs a person's goal and valid requirement text".into()));
        }
        draft.validate()?;
        // Build every requirement before the first write: a handoff with one requirement
        // that cannot be recorded leaves none of the others behind.
        let detached = draft.requirements.iter()
            .map(|requirement| self.person_requirement_draft(actor, &requirement.text, "", requirement.constraint.clone()))
            .collect::<Result<Vec<_>, _>>()?;
        let goal_id = reserved_panel_id(request, "goal");
        let existing = self.local_definition(&goal_id)?;
        if existing.is_none() && !verify_only {
            require_inventory_design(&self.git, &self.default_branch_tip()?, &draft.design)?;
        }
        let verify_only = verify_only || existing.is_some();
        let mut requirements = Vec::new();
        for (index, detached) in detached.into_iter().enumerate() {
            let id = reserved_panel_id(request, &format!("requirement/{index}"));
            let (_, bytes, _) = self.ensure_panel_created(actor, &id, detached, verify_only)?;
            requirements.push((id, bytes));
        }
        let description = draft.description.trim();
        let mut goal = CreateDraft {
            kind: "goal".into(),
            title: description.lines().next().unwrap_or_default().chars().take(200).collect(),
            description: description.into(),
            links: requirements.iter().map(|(id, _)| Link { rel: "requires".into(), id: id.clone(), extra: Map::new() }).collect(),
            ..Default::default()
        };
        goal.extra.insert("design_path".into(), serde_json::json!(draft.design));
        if draft.extract {
            goal.extra.insert("extract_requirements".into(), Value::Bool(true));
        }
        let (tip, _, _) = self.ensure_panel_created(actor, &goal_id, goal, verify_only)?;
        for (id, bytes) in requirements {
            if self.git.blob(&tip, &Item::path(&id))?.as_deref() != Some(bytes.as_slice()) {
                return Err(StoreError::Mismatch("the goal does not carry the exact confirmed requirement".into()));
            }
        }
        Ok(goal_id)
    }

    /// Resolve a pending publication using its reserved identity and original author.
    pub fn check_delegated_goal(
        &self, actor: &Actor, request: &str, draft: &GoalDelegation,
    ) -> Result<super::panel::DefinitionResult, StoreError> {
        format::safe_id(request)?;
        let reference = task_ref(&reserved_panel_id(request, "goal"));
        if self.git.ref_target(&reference)?.is_none() {
            // A stopped write can leave some of the request's requirements and no goal. Name
            // them, so the person finishes this request instead of starting a second set.
            let mut recorded = Vec::new();
            for index in 0..draft.requirements.len() {
                let id = reserved_panel_id(request, &format!("requirement/{index}"));
                if let Some((_, _, item)) = self.local_definition(&id)? {
                    recorded.push(item.title);
                }
            }
            return Ok(if recorded.is_empty() {
                super::panel::DefinitionResult::Absent
            } else {
                super::panel::DefinitionResult::Partial { recorded }
            });
        }
        let item = self.record_delegated_goal(actor, request, draft, true)?;
        let commit = self.load(&item)?.tip;
        Ok(super::panel::DefinitionResult::Recorded { item, reference, commit, actor: actor.label() })
    }

    /// Read the current goal and its exact carries before opening an Assistant.
    /// Later human edits can change the definition without changing its identity.
    pub fn handoff_design(&self, id: &str, seen: &str) -> Result<(String, bool), StoreError> {
        let (tip, item) = self.panel_goal(id)?;
        if tip != seen {
            return Err(StoreError::Conflict { ref_name: task_ref(id), expected: seen.into(), found: tip });
        }
        let bytes = format::item_bytes(&item)?;
        let spec = kinds::goal(&bytes).map_err(|error| StoreError::Refused(error.to_string()))?;
        let design = spec.design_path.ok_or_else(|| StoreError::Refused("the goal does not name a design".into()))?;
        let target = spec.delivery_target.expect("panel_goal checked the target");
        let base = self.git.ref_target(&target)?.ok_or_else(|| StoreError::Missing(target.clone()))?;
        require_inventory_design(&self.git, &base, &design)?;
        for link in item.links.iter().filter(|link| link.rel == "requires") {
            let (_, bytes, _) = self.local_definition(&link.id)?.ok_or_else(|| StoreError::Missing(link.id.clone()))?;
            let rule = kinds::requirement(&bytes).map_err(|error| StoreError::Refused(error.to_string()))?;
            if rule.state == kinds::RequirementState::Confirmed
                && self.git.blob(seen, &Item::path(&link.id))?.as_deref() != Some(bytes.as_slice())
            {
                return Err(StoreError::Mismatch("the current goal does not carry the confirmed requirement".into()));
            }
        }
        Ok((design, item.extra.get("extract_requirements").and_then(Value::as_bool).unwrap_or(false)))
    }

    fn local_definition(&self, id: &str) -> Result<Option<(String, Vec<u8>, Item)>, StoreError> {
        format::safe_id(id)?;
        let Some(tip) = self.git.ref_target(&task_ref(id))? else { return Ok(None) };
        let bytes = self.git.blob(&tip, &Item::path(id))?.ok_or_else(|| StoreError::Missing(id.into()))?;
        let item = format::parse_item(&bytes)?;
        if item.id != id {
            return Err(StoreError::Mismatch("the definition belongs to another Work Item".into()));
        }
        Ok(Some((tip, bytes, item)))
    }

    fn ensure_panel_created(
        &self, actor: &Actor, id: &str, draft: CreateDraft, verify_only: bool,
    ) -> Result<(String, Vec<u8>, Item), StoreError> {
        if self.local_definition(id)?.is_none() && !verify_only {
            self.create_as_subject(actor, draft.clone(), None, None, Some(id))?;
        }
        let (tip, bytes, item) = self.local_definition(id)?.ok_or_else(|| StoreError::Missing(id.into()))?;
        // Comments move the task tip without publishing a definition. Match the
        // actor of the actual definition so they do not invalidate a handoff retry.
        let definition = latest_definition_commit(&self.git, &tip, &Item::path(id))?
            .ok_or_else(|| StoreError::Missing(id.into()))?;
        let commit = self.git.text(&["show", "-s", "--format=%B", &definition])?;
        if actor_of_commit(&commit).as_ref() != Some(actor) || item.kind != draft.kind
            || item.title != draft.title.trim() || item.description != draft.description || item.links != draft.links
            || draft.extra.iter().any(|(key, value)| item.extra.get(key) != Some(value))
        {
            return Err(StoreError::Mismatch("the record no longer matches the person's request".into()));
        }
        if item.kind == "requirement" && item.extra != draft.extra {
            return Err(StoreError::Mismatch("the requirement has changed since it was recorded".into()));
        }
        if item.kind == "goal" && kinds::goal(&bytes).ok().and_then(|spec| spec.delivery_target).is_none() {
            return Err(StoreError::Mismatch("the goal does not have a recorded destination".into()));
        }
        Ok((tip, bytes, item))
    }

    fn person_requirement_draft(
        &self, actor: &Actor, title: &str, description: &str, constraint: kinds::Constraint,
    ) -> Result<CreateDraft, StoreError> {
        if actor.is_agent() || title.trim().is_empty() || title.len() > 800 || description.len() > 8_000 {
            return Err(StoreError::Refused("a person must provide valid requirement text".into()));
        }
        let mut item = Item::new("requirement".into(), "requirement", title.trim().into());
        kinds::set_requirement(&mut item, &kinds::RequirementSpec {
            state: kinds::RequirementState::Confirmed, constraint,
            source: None, proposed_by: Some(actor.label()), confirmed_by: Some(actor.account.clone()),
        });
        kinds::requirement(&format::item_bytes(&item)?).map_err(|error| StoreError::Refused(error.to_string()))?;
        Ok(CreateDraft {
            kind: item.kind, title: item.title, description: description.into(), extra: item.extra, ..Default::default()
        })
    }

    /// A typed requirement lives on its own task ref, then its verified bytes are
    /// carried to the goal by the ordinary requirement link operation.
    pub fn create_panel_requirement(
        &self, actor: &Actor, request: &str, goal: &str, seen: &str,
        title: &str, constraint: kinds::Constraint,
    ) -> Result<String, StoreError> {
        format::safe_id(request)?;
        let (tip, item) = self.panel_goal(goal)?;
        let id = reserved_panel_id(request, "standalone requirement");
        let linked = item.links.iter().any(|link| link.rel == "requires" && link.id == id);
        if !linked && tip != seen
            && self.git.blob(seen, &Item::path(goal))? != self.git.blob(&tip, &Item::path(goal))?
        {
            return Err(StoreError::Conflict { ref_name: task_ref(goal), expected: seen.into(), found: tip });
        }
        if let kinds::Constraint::VolumeLimit { path, .. } | kinds::Constraint::Envelope { path, .. } = &constraint {
            require_inventory_design(&self.git, &self.default_branch_tip()?, path)?;
        }
        let draft = self.person_requirement_draft(actor, title, "", constraint)?;
        let (_, bytes, _) = self.ensure_panel_created(actor, &id, draft, linked)?;
        let tip = if linked { tip } else { self.link_requirement(actor, goal, &id, &tip)?.commit };
        if self.git.blob(&tip, &Item::path(&id))?.as_deref() != Some(bytes.as_slice()) {
            return Err(StoreError::Mismatch("the goal does not carry the confirmed requirement".into()));
        }
        Ok(id)
    }

    /// Edit the standalone definition; the existing edit operation carries its exact
    /// committed revision to each local goal and reports any carry that still needs attention.
    pub fn edit_panel_requirement(
        &self, actor: &Actor, id: &str, seen: &str, title: &str, constraint: Option<kinds::Constraint>,
    ) -> Result<Edited, StoreError> {
        self.edit_panel_requirement_pinned(actor, id, seen, title, constraint, &[])
    }

    pub fn edit_panel_requirement_pinned(
        &self, actor: &Actor, id: &str, seen: &str, title: &str, constraint: Option<kinds::Constraint>, pins: &[(&str, &str)],
    ) -> Result<Edited, StoreError> {
        let (tip, bytes, mut item) = self.local_definition(id)?.ok_or_else(|| StoreError::Missing(id.into()))?;
        let mut spec = kinds::requirement(&bytes).map_err(|error| StoreError::Refused(error.to_string()))?;
        if actor.is_agent() || title.trim().is_empty() || title.len() > 800 {
            return Err(StoreError::Refused("a person must provide valid requirement text".into()));
        }
        item.title = title.trim().into();
        if let Some(constraint) = constraint {
            if let kinds::Constraint::VolumeLimit { path, .. } | kinds::Constraint::Envelope { path, .. } = &constraint {
                require_inventory_design(&self.git, &self.default_branch_tip()?, path)?;
            }
            spec.constraint = constraint;
        }
        kinds::set_requirement(&mut item, &spec);
        if pins.is_empty() && tip != seen && format::parse_item(&bytes)? == item {
            // Acknowledgement was lost after the edit. Do not reapply it over an
            // advanced definition. A missed carry can be retried separately.
            return Ok(Edited { commit: Commit { ref_name: task_ref(id), tree: self.git.commit_tree(&tip)?,
                commit: tip, recorded: false }, skipped: self.linked_local_goals(id)?.0.into_iter()
                    .map(|(goal, _)| (goal, "verify the carry".into())).collect() });
        }
        self.edit_as_pinned(actor, &item, Some(seen), None, pins)
    }

    /// Reject old embedded records before taking a standalone writer route.
    pub fn panel_goal(&self, id: &str) -> Result<(String, Item), StoreError> {
        let (tip, bytes, item) = self.local_definition(id)?.ok_or_else(|| StoreError::Missing(id.into()))?;
        let spec = kinds::goal(&bytes).map_err(|error| StoreError::Refused(error.to_string()))?;
        if !item.editable() || spec.delivery_target.is_none() {
            return Err(StoreError::Refused("the old goal is read-only".into()));
        }
        for link in item.links.iter().filter(|link| link.rel == "requires") {
            let (_, bytes, _) = self.local_definition(&link.id)?.ok_or_else(|| StoreError::Missing(link.id.clone()))?;
            kinds::requirement(&bytes).map_err(|error| StoreError::Refused(error.to_string()))?;
        }
        Ok((tip, item))
    }

    /// Read the enclosing destination when the window puts a phase creation up for approval.
    pub fn phase_destination(root: &Path, enclosing: &str) -> Result<String, StoreError> {
        format::safe_id(enclosing)?;
        let object = format!("{}:{}", task_ref(enclosing), Item::path(enclosing));
        let bytes = Git::approval_blob(root, &object)?;
        Self::phase_target(enclosing, &bytes)
    }

    fn phase_target(enclosing: &str, bytes: &[u8]) -> Result<String, StoreError> {
        let parent = format::parse_item(bytes)?;
        if parent.id != enclosing || parent.kind != "goal" {
            return Err(StoreError::Mismatch("the enclosing goal changed".into()));
        }
        kinds::goal(bytes).map_err(|error| StoreError::Refused(error.to_string()))?
            .delivery_target.ok_or_else(|| StoreError::Refused("the enclosing goal has no recorded delivery target".into()))
    }

    /// Create a phase goal using the enclosing destination captured by the window.
    pub(crate) fn create_phase_goal(
        &self, actor: &Actor, draft: CreateDraft, enclosing: &str, destination: &str,
    ) -> Result<Created, StoreError> {
        self.create_as_subject(actor, draft, None, Some((enclosing, destination)), None)
    }

    /// The one creation path, with an optional exact commit subject. [`Self::create_as`] uses the
    /// generic `Work Items: create ...` subject; an operation whose subject the format fixes uses
    /// its own. The base is always chosen here, never by the caller.
    fn create_as_subject(
        &self,
        actor: &Actor,
        draft: CreateDraft,
        subject: Option<&str>,
        enclosing: Option<(&str, &str)>,
        reserved_id: Option<&str>,
    ) -> Result<Created, StoreError> {
        if let Some(member) = format::ITEM_MEMBERS
            .iter()
            .find(|member| draft.extra.contains_key(**member))
        {
            return Err(StoreError::NotAProject(format!(
                "extra cannot set {member}"
            )));
        }
        let (prepared, mut bytes, ref_name) = self.prepare_create(draft, reserved_id)?;
        // These bytes are authoritative: parse them before any typed kind reader, so a caller
        // that disagrees with them cannot get a different kind past the policy.
        let mut item = format::parse_item(&bytes)?;
        if item.id != prepared.id {
            return Err(StoreError::Mismatch(
                "this definition is for another Work Item".into(),
            ));
        }
        policy::authorize(
            actor,
            &Change::Create {
                kind: &prepared.kind,
                after: &bytes,
            },
        )?;
        let mut goal_spec = if item.kind == "goal" {
            Some(kinds::goal(&bytes).map_err(|error| StoreError::Refused(error.to_string()))?)
        } else {
            None
        };
        // A goal with no explicit person target records the project default once. The app, not
        // the agent, resolves it, and the branch starts from the exact commit that target names.
        let carried_goal = reserved_id.is_some() && item.kind == "goal";
        let held = (enclosing.is_some() || carried_goal).then(|| lock::Lock::acquire(&self.git)).transpose()?;
        let mut pins = Vec::new();
        let default_base = if let Some(spec) = &mut goal_spec && spec.delivery_target.is_none() {
            let (target, tip) = if let Some((enclosing, expected)) = enclosing {
                let parent_ref = task_ref(enclosing);
                let parent_tip = self.git.ref_target(&parent_ref)?.ok_or_else(|| StoreError::Missing(enclosing.into()))?;
                let bytes = self.git.blob(&parent_tip, &Item::path(enclosing))?
                    .ok_or_else(|| StoreError::Missing(enclosing.into()))?;
                let target = Self::phase_target(enclosing, &bytes)?;
                if target != expected {
                    return Err(StoreError::Conflict { ref_name: parent_ref, expected: expected.into(), found: target });
                }
                let tip = self.git.ref_target(&target)?.ok_or_else(|| StoreError::Missing(target.clone()))?;
                pins.push((parent_ref, parent_tip));
                pins.push((target.clone(), tip.clone()));
                (target, tip)
            } else {
                self.default_branch()?
            };
            spec.delivery_target = Some(target);
            kinds::set_goal(&mut item, spec);
            bytes = format::item_bytes(&item)?;
            let checked = format::parse_item(&bytes)?;
            if checked.id != item.id || checked.kind != "goal" {
                return Err(StoreError::Mismatch(
                    "this definition is for another Work Item".into(),
                ));
            }
            kinds::goal(&bytes).map_err(|error| StoreError::Refused(error.to_string()))?;
            Some(tip)
        } else {
            None
        };
        let base = match default_base {
            Some(tip) => tip,
            None => self.base_for_target(&item.kind, &item.links,
                goal_spec.as_ref().and_then(|spec| spec.delivery_target.as_deref()))?,
        };
        if let Some(design) = goal_spec.as_ref().and_then(|spec| spec.design_path.as_deref()) {
            require_inventory_design(&self.git, &base, design)?;
        }
        let message = match subject {
            Some(subject) => super::actor::attributed_message(subject, actor)
                .map_err(|reason| StoreError::Refused(reason.into()))?,
            None => super::actor::attributed_message(
                &format!(
                    "Work Items: create {} {}: {}",
                    item.kind,
                    item.key.as_deref().unwrap_or(&item.id),
                    item.title
                ),
                actor,
            )
            .map_err(|reason| StoreError::Refused(reason.into()))?,
        };
        let mut changes = vec![(Item::path(&item.id), Some(bytes))];
        if carried_goal {
            for link in &item.links {
                let (tip, bytes, requirement) = self.local_definition(&link.id)?
                    .ok_or_else(|| StoreError::Missing(link.id.clone()))?;
                let spec = kinds::requirement(&bytes).map_err(|error| StoreError::Refused(error.to_string()))?;
                if link.rel != "requires" || requirement.kind != "requirement" || spec.state != kinds::RequirementState::Confirmed {
                    return Err(StoreError::Refused("only confirmed requirements can be carried into a new goal".into()));
                }
                self.require_person_authored_latest_definition(&link.id, &tip)?;
                pins.push((task_ref(&link.id), tip));
                changes.push((Item::path(&link.id), Some(bytes)));
            }
        }
        let result = if let Some(lock) = held.as_ref() {
            let pins: Vec<_> = pins.iter().map(|(name, tip)| (name.as_str(), tip.as_str())).collect();
            action::commit_on_ref_expecting_held(&self.git, lock, &ref_name, Some(&base), None, &changes, &message, true, &pins, |_| {})?
        } else {
            action::commit_on_ref(&self.git, &ref_name, Some(&base), &changes, &message, true)?
        };
        Ok(Created {
            item,
            branch: ref_name,
            commit: result.commit,
            tree: result.tree,
        })
    }

    /// Open a decision for a person. An agent may open one; only a person chooses.
    ///
    /// Every id in `resolves` must name a local goal, ticket or requirement. The decision offers
    /// 1 to 16 alternatives with unique, safe ids; a candidate must be a commit reachable from a
    /// local `task/*` or `work/*` branch. It starts from the default branch and carries no choice.
    pub fn open_decision(
        &self,
        actor: &Actor,
        title: &str,
        description: &str,
        resolves: &[String],
        mut alternatives: Vec<kinds::Alternative>,
    ) -> Result<Created, StoreError> {
        if resolves.is_empty() {
            return Err(StoreError::Refused(
                "a decision must say what it resolves".into(),
            ));
        }
        let mut links = Vec::with_capacity(resolves.len());
        for id in resolves {
            if format::safe_id(id).is_err() {
                return Err(StoreError::Refused(
                    "a decision can only resolve an existing Work Item".into(),
                ));
            }
            match self.local_item_kind(id)?.as_deref() {
                Some("goal" | "ticket" | "requirement") => {}
                Some("decision") => {
                    return Err(StoreError::Refused(
                        "a decision cannot resolve another decision".into(),
                    ));
                }
                Some(_) => {
                    return Err(StoreError::Refused(
                        "a decision can only resolve a goal, a ticket or a requirement".into(),
                    ));
                }
                None => {
                    return Err(StoreError::Refused(
                        "a decision can only resolve an existing Work Item".into(),
                    ));
                }
            }
            links.push(Link {
                rel: "resolves".into(),
                id: id.clone(),
                extra: Map::new(),
            });
        }

        if alternatives.is_empty() {
            return Err(StoreError::Refused(
                "a decision needs at least one alternative".into(),
            ));
        }
        if alternatives.len() > MAX_DECISION_ALTERNATIVES {
            return Err(StoreError::Refused(
                "a decision offers at most 16 alternatives".into(),
            ));
        }
        let resolved_ids: BTreeSet<String> = links.iter().map(|link| link.id.clone()).collect();
        // Choosing an alternative accepts its reviewed design, excusing what that design misses.
        // Two alternatives on one review would do the same thing whatever their titles say; a
        // person who wants none of them declines the decision instead.
        let mut reviews = BTreeSet::new();
        for alternative in &alternatives {
            if let Some(review) = &alternative.review
                && !reviews.insert(review.as_str())
            {
                return Err(StoreError::Refused(SHARED_REVIEW.into()));
            }
        }
        let mut alternative_ids = BTreeSet::new();
        for alternative in &mut alternatives {
            if format::safe_id(&alternative.id).is_err() {
                return Err(StoreError::Refused(
                    "an alternative id must be a safe name".into(),
                ));
            }
            if !alternative_ids.insert(alternative.id.as_str()) {
                return Err(StoreError::Refused(
                    "each alternative needs its own id".into(),
                ));
            }
            if let Some(review_id) = &alternative.review {
                format::safe_id(review_id)?;
                let review = super::deliver::read_review_record(&self.git, review_id)
                    .map_err(|error| StoreError::Refused(error.to_string()))?;
                if alternative
                    .candidate
                    .as_deref()
                    .is_some_and(|candidate| candidate != review.commit)
                {
                    return Err(StoreError::Refused(
                        "the alternative's candidate must be the frozen review's candidate".into(),
                    ));
                }
                let Some(review_item) = review.item.as_deref() else {
                    return Err(StoreError::Refused(
                        "a frozen review alternative must belong to one of the decision's work items"
                            .into(),
                    ));
                };
                if !resolved_ids.contains(review_item) {
                    return Err(StoreError::Refused(
                        "a frozen review alternative must belong to one of the decision's work items"
                            .into(),
                    ));
                }
                if !super::deliver::is_panel_destination(&review.target_ref) {
                    return Err(StoreError::Refused(
                        "a frozen review alternative must be a delivery review, not a task publication"
                            .into(),
                    ));
                }
                alternative.candidate = Some(review.commit);
                continue;
            }
            if let Some(candidate) = &alternative.candidate
                && !self.candidate_on_task_or_work(candidate)?
            {
                return Err(StoreError::Refused(
                    "an alternative's candidate must be a commit on a task or contribution branch"
                        .into(),
                ));
            }
        }

        // The draft carries only the typed members; `create_as_subject` generates the identity,
        // key and base exactly as it does for every other creation.
        let mut typed = Item::new(String::new(), "decision", String::new());
        kinds::set_decision(
            &mut typed,
            &kinds::DecisionSpec {
                alternatives,
                choice: None,
            },
        );
        let draft = CreateDraft {
            kind: "decision".into(),
            title: title.into(),
            key: None,
            description: description.into(),
            links,
            extra: typed.extra,
        };
        self.create_as_subject(actor, draft, Some("Work Items: open decision"), None, None)
    }

    /// Whether a candidate is a commit reachable from a local task or contribution branch.
    fn candidate_on_task_or_work(&self, candidate: &str) -> Result<bool, StoreError> {
        let well_formed = matches!(candidate.len(), 40 | 64)
            && candidate
                .bytes()
                .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'));
        if !well_formed || self.git.object_kind(candidate)?.as_deref() != Some("commit") {
            return Ok(false);
        }
        let refs = self
            .git
            .refs(&["refs/heads/task", "refs/heads/work"])?;
        for (_, tip) in refs.iter().take(MAX_CANDIDATE_REFS) {
            if self
                .git
                .output(&["merge-base", "--is-ancestor", candidate, tip])?
                .status
                .success()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Validate a draft and build its definition bytes without writing anything.
    fn prepare_create(&self, draft: CreateDraft, reserved_id: Option<&str>) -> Result<(Item, Vec<u8>, String), StoreError> {
        if !KINDS.contains(&draft.kind.as_str()) {
            return Err(StoreError::NotAProject(format!(
                "`{}` is not a Work Item kind; use goal, ticket, requirement or decision",
                draft.kind
            )));
        }
        let title = draft.title.trim().to_string();
        if title.is_empty() {
            return Err(StoreError::NotAProject("an item needs a title".into()));
        }
        let id = reserved_id.map_or_else(format::new_id, str::to_owned);
        let discoveries = self.discover()?;
        let taken: Vec<String> = discoveries
            .iter()
            .filter_map(|discovery| {
                discovery
                    .found
                    .iter()
                    .find_map(|found| found.item.as_ref().and_then(|item| item.key.clone()))
            })
            .collect();
        let key = Some(
            draft
                .key
                .filter(|key| !key.trim().is_empty())
                .unwrap_or_else(|| format::next_key(&draft.kind, &taken)),
        );
        let mut item = Item::new(id.clone(), &draft.kind, title);
        item.key = key;
        item.description = draft.description;
        item.links = draft.links;
        item.extra = draft.extra;
        item.validate()?;
        let bytes = format::item_bytes(&item)?;
        let ref_name = task_ref(&id);
        if self.git.ref_target(&ref_name)?.is_some() {
            return Err(StoreError::Action(ActionError::Verification(format!(
                "`{ref_name}` already exists"
            ))));
        }
        Ok((item, bytes, ref_name))
    }

    /// The commit a new item starts from. A goal's typed delivery target is not part of
    /// `kind`/`links`; [`Self::create_as`] supplies it through the private selection.
    pub fn base_for(&self, kind: &str, links: &[Link]) -> Result<String, StoreError> {
        self.base_for_target(kind, links, None)
    }

    fn base_for_target(
        &self,
        kind: &str,
        links: &[Link],
        delivery_target: Option<&str>,
    ) -> Result<String, StoreError> {
        match kind {
            "goal" => match delivery_target {
                Some(target) => Ok(self.git.resolve(target)?),
                None => self.default_branch_tip(),
            },
            "ticket" => {
                for link in links.iter().filter(|link| link.rel == "parent") {
                    let ref_name = task_ref(&link.id);
                    let Some(tip) = self.git.ref_target(&ref_name)? else {
                        continue;
                    };
                    let Some(bytes) = self.git.blob(&tip, &Item::path(&link.id))? else {
                        continue;
                    };
                    let parent = format::parse_item(&bytes)?;
                    if parent.id == link.id && parent.kind == "goal" {
                        return Ok(tip);
                    }
                }
                self.default_branch_tip()
            }
            _ => self.default_branch_tip(),
        }
    }

    /// The branch the main worktree has checked out, with its tip. A detached main worktree has
    /// no project default branch.
    fn default_branch(&self) -> Result<(String, String), StoreError> {
        let worktrees = self.git.text(&["worktree", "list", "--porcelain"])?;
        let mut lines = worktrees.lines().map(str::trim_end);
        lines.next();
        for line in lines {
            if line.is_empty() {
                break;
            }
            if let Some(branch) = line.strip_prefix("branch ") {
                return Ok((branch.to_string(), self.git.resolve(branch)?));
            }
        }
        Err(StoreError::Refused(
            "the project has no default branch checked out".into(),
        ))
    }

    /// The tip of the branch the main worktree has checked out. A detached main worktree has no
    /// project default branch.
    fn default_branch_tip(&self) -> Result<String, StoreError> {
        Ok(self.default_branch()?.1)
    }

    /// Every item id under local and fetched task refs, with every tip that claims it.
    pub fn discover(&self) -> Result<Vec<Discovery>, StoreError> {
        self.discover_from(&["refs/heads/task", "refs/remotes"])
    }

    /// Local task definitions for read-only window projections.
    pub fn discover_local(&self) -> Result<Vec<Discovery>, StoreError> {
        self.discover_from(&["refs/heads/task"])
    }

    /// Read the regular definition file at the exact revision returned by discovery.
    pub fn definition_bytes(&self, found: &Found) -> Result<Option<Vec<u8>>, StoreError> {
        let Some(item) = &found.item else { return Ok(None) };
        let path = Item::path(&item.id);
        let regular = self.git.tree_entry(&found.tip, &path)?
            .is_some_and(|(mode, _)| matches!(mode.as_str(), "100644" | "100755"));
        if regular {
            Ok(self.git.blob(&found.tip, &path)?)
        } else {
            Ok(None)
        }
    }

    fn discover_from(&self, patterns: &[&str]) -> Result<Vec<Discovery>, StoreError> {
        let refs = self.git.refs(patterns)?;
        let mut by_id: BTreeMap<String, Vec<Found>> = BTreeMap::new();
        for (name, tip) in refs {
            let Some((source, id)) = task_ref_parts(&name) else {
                continue;
            };
            if id.is_empty() {
                continue;
            }
            let found = self.read_definition(&name, &tip, &id, source)?;
            by_id.entry(id).or_default().push(found);
        }
        Ok(by_id
            .into_iter()
            .map(|(id, found)| Discovery { id, found })
            .collect())
    }

    fn read_definition(&self, ref_name: &str, tip: &str, id: &str, source: Source) -> Result<Found, StoreError> {
        let path = Item::path(id);
        Ok(match self.git.blob(tip, &path) {
            Ok(None) => Found {
                ref_name: ref_name.into(),
                tip: tip.into(),
                source,
                item: None,
                error: Some(format!("no definition at `{path}`")),
                error_situation: super::Situation::ProjectUnusable,
            },
            Ok(Some(bytes)) => match format::parse_item(&bytes) {
                Ok(item) if item.id == id => Found {
                    ref_name: ref_name.into(),
                    tip: tip.into(),
                    source,
                    item: Some(item),
                    error: None,
                    error_situation: super::Situation::Changed,
                },
                Ok(item) => Found {
                    ref_name: ref_name.into(),
                    tip: tip.into(),
                    source,
                    item: None,
                    error: Some(format!(
                        "the definition's id `{}` does not match the ref's `{id}`",
                        item.id
                    )),
                    error_situation: super::Situation::ProjectUnusable,
                },
                Err(error) => Found {
                    ref_name: ref_name.into(),
                    tip: tip.into(),
                    source,
                    item: None,
                    error: Some(error.to_string()),
                    error_situation: super::Situation::ProjectUnusable,
                },
            },
            Err(GitError::ReadLimited) => return Err(GitError::ReadLimited.into()),
            Err(error) => Found {
                ref_name: ref_name.into(),
                tip: tip.into(),
                source,
                item: None,
                error: Some(error.to_string()),
                error_situation: super::Situation::of_git_read(&error),
            },
        })
    }

    /// One item, when its tips agree. Different tips are an explicit error, not a silent choice.
    pub fn load(&self, id: &str) -> Result<Found, StoreError> {
        format::safe_id(id)?;
        let discoveries = self.discover()?;
        let Some(discovery) = discoveries.into_iter().find(|discovery| discovery.id == id) else {
            return Err(StoreError::Missing(id.into()));
        };
        if discovery.divergent() {
            return Err(StoreError::Ambiguous {
                id: id.into(),
                tips: discovery.tips(),
            });
        }
        let Some(found) = discovery
            .found
            .iter()
            .find(|found| found.item.is_some())
            .cloned()
        else {
            return Err(StoreError::Format(FormatError::Missing(
                "item",
                discovery.errors().join("; "),
            )));
        };
        Ok(found)
    }

    /// Every local unresolved decision whose `resolves` links name any of `ids`.
    ///
    /// Only local task refs are read. A decision whose typed members are malformed cannot be
    /// known to be open, but it blocks the same work until a person repairs it: it is returned
    /// with `error` set, as an unreadable definition is.
    pub fn open_decisions_for(&self, ids: &[String]) -> Result<Vec<Found>, StoreError> {
        let wanted: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let mut open = Vec::new();
        for discovery in self.discover_from(&["refs/heads/task"])? {
            for found in &discovery.found {
                if found.source != Source::Local {
                    continue;
                }
                let path = Item::path(&discovery.id);
                let Some(item) = &found.item else {
                    // The gate keeps an unreadable or mismatched definition that mentions the
                    // work item as an open decision. Do the same here rather than hiding it.
                    let Some(bytes) = self.git.blob(&found.tip, &path)? else {
                        continue;
                    };
                    if wanted.iter().any(|id| mentions(&bytes, id)) {
                        open.push(found.clone());
                    }
                    continue;
                };
                if item.kind != "decision"
                    || !item
                        .links
                        .iter()
                        .any(|link| link.rel == "resolves" && wanted.contains(link.id.as_str()))
                {
                    continue;
                }
                let Some(bytes) = self.git.blob(&found.tip, &path)? else {
                    continue;
                };
                match kinds::decision(&bytes) {
                    Ok(spec) if spec.choice.is_none() => open.push(found.clone()),
                    Ok(_) => {}
                    Err(error) => {
                        let mut blocked = found.clone();
                        blocked.error = Some(error.to_string());
                        open.push(blocked);
                    }
                }
            }
        }
        Ok(open)
    }

    /// Read one definition at an explicit ref tip without checking the work tree out.
    pub fn load_at(&self, id: &str, tip: &str) -> Result<Item, StoreError> {
        format::safe_id(id)?;
        let path = Item::path(id);
        let bytes = self
            .git
            .blob(tip, &path)?
            .ok_or_else(|| StoreError::Missing(format!("{id} at {tip}")))?;
        let item = format::parse_item(&bytes)?;
        if item.id != id {
            return Err(StoreError::Mismatch(
                "this definition is for another Work Item".into(),
            ));
        }
        Ok(item)
    }

    /// The events at the local task tip, sorted by their file name.
    pub fn events(&self, id: &str) -> Result<Vec<Event>, StoreError> {
        format::safe_id(id)?;
        let ref_name = task_ref(id);
        let Some(tip) = self.git.ref_target(&ref_name)? else {
            return Err(StoreError::Missing(id.into()));
        };
        self.events_at(id, &tip)
    }

    /// The events at one tip.
    pub fn events_at(&self, id: &str, tip: &str) -> Result<Vec<Event>, StoreError> {
        self.read_events(id, tip, false)
    }

    pub(super) fn panel_events_at(&self, id: &str, tip: &str) -> Result<Vec<Event>, StoreError> {
        self.read_events(id, tip, true)
    }

    fn read_events(&self, id: &str, tip: &str, chronological: bool) -> Result<Vec<Event>, StoreError> {
        format::safe_id(id)?;
        let git = self.git.evidence_reads();
        let dir = Item::event_dir(id);
        let output = git.output(&["ls-tree", "-r", "-z", "--name-only", tip, "--", &dir])?;
        if !output.status.success() {
            return Err(StoreError::Missing(format!("{id} at {tip}")));
        }
        let mut paths = std::str::from_utf8(&output.stdout)
            .map_err(|_| StoreError::Mismatch("the event history contains a non-UTF-8 path".into()))?
            .split_terminator('\0').collect::<Vec<_>>();
        let mut origins = BTreeMap::new();
        if chronological && !paths.is_empty() {
            // Event file names are identities, not dates. Walk the actual history once, oldest
            // first, so messages on a merged copy retain their ordering with the other events.
            let log = git.text(&["log", "--full-history", "--reverse", "--topo-order", "--no-show-signature",
                "--format=@%cI", "--name-only", "--no-renames", "--diff-filter=A", tip, "--", &dir])?;
            let mut at = "";
            for (index, line) in log.lines().enumerate() {
                if let Some(stamp) = line.strip_prefix('@') {
                    at = stamp;
                } else if !at.is_empty() && line.starts_with(&dir) {
                    origins.entry(line.to_owned()).or_insert((index, at.to_owned()));
                }
            }
            paths.sort_by_key(|path| origins.get(*path).map(|(index, _)| *index).unwrap_or(usize::MAX));
        }
        let specs = paths.iter().map(|path| format!("{tip}:{path}")).collect::<Vec<_>>();
        git.batch_blobs(&specs)?.into_iter().zip(specs).zip(paths).map(|((bytes, spec), path)| {
            let bytes = bytes.ok_or(StoreError::Missing(spec))?;
            let mut event = format::parse_event(&bytes)?;
            if chronological {
                event.extra.remove("recordedAt");
                if let Some((_, at)) = origins.get(path) {
                    event.extra.insert("recordedAt".into(), Value::String(at.clone()));
                }
            }
            Ok(event)
        }).collect()
    }

    /// Append one event to the item's task branch. When `action` is supplied, the event's file
    /// name is that action id, so a duplicate callback cannot add a second completion.
    pub fn comment(
        &self,
        id: &str,
        actor: &Actor,
        text: &str,
        action: Option<&str>,
    ) -> Result<Commit, StoreError> {
        super::policy::authorize(actor, &super::policy::Change::Comment)?;
        format::safe_id(id)?;
        let ref_name = task_ref(id);
        let Some(tip) = self.git.ref_target(&ref_name)? else {
            return Err(StoreError::Missing(id.into()));
        };
        let event_id = match action {
            Some(action) => {
                format::safe_id(action)?;
                action.to_string()
            }
            None => format::new_id(),
        };
        let path = Item::event_path(id, &event_id);
        if action.is_some() && self.git.blob(&tip, &path)?.is_some() {
            return Ok(Commit {
                ref_name,
                commit: tip.clone(),
                tree: self.git.commit_tree(&tip)?,
                recorded: false,
            });
        }
        let event = Event::new("comment", actor.label(), Some(text.into()));
        let bytes = format::event_bytes(&event)?;
        let subject = format!("Work Items: comment on {id}");
        let message = format!(
            "{}\n\n{}",
            subject,
            actor.trailers()
        );
        let result = action::commit_on_ref(
            &self.git,
            &ref_name,
            None,
            &[(path, Some(bytes))],
            &message,
            false,
        )?;
        Ok(Commit {
            ref_name,
            commit: result.commit,
            tree: result.tree,
            recorded: result.recorded,
        })
    }

    /// Replace one definition for an actor. The bytes before the edit come from the task tip,
    /// never from the caller; a definition for another item or another kind is refused before
    /// the policy sees it.
    ///
    /// When a person edits a requirement that is Confirmed after the edit, the exact committed
    /// definition is carried to every linked local goal in this same call. A goal that cannot be
    /// updated is reported in [`Edited::skipped`]; once the edit commit exists this is still
    /// `Ok`, exactly as [`Self::confirm_requirement`] reports a partial carry.
    pub fn edit_as(
        &self,
        actor: &Actor,
        item: &Item,
        seen: Option<&str>,
        why: Option<&str>,
    ) -> Result<Edited, StoreError> {
        self.edit_as_pinned(actor, item, seen, why, &[])
    }

    /// Remove just this goal's link. Keep the requirement and its history intact.
    pub fn unlink_requirement_pinned(
        &self, actor: &Actor, goal: &str, seen_goal: &str, requirement: &str, seen_requirement: &str,
    ) -> Result<Edited, StoreError> {
        format::safe_id(requirement)?;
        let (_, _, mut item) = self.local_definition(goal)?
            .ok_or_else(|| StoreError::Missing(goal.into()))?;
        if item.kind != "goal" {
            return Err(StoreError::Refused("this Work Item is not a goal".into()));
        }
        let count = item.links.len();
        item.links.retain(|link| link.rel != "requires" || link.id != requirement);
        if item.links.len() == count {
            return Err(StoreError::Missing(requirement.into()));
        }
        self.edit_as_pinned(actor, &item, Some(seen_goal), None, &[
            (&task_ref(requirement), seen_requirement),
        ])
    }

    fn edit_as_pinned(
        &self, actor: &Actor, item: &Item, seen: Option<&str>, why: Option<&str>, pins: &[(&str, &str)],
    ) -> Result<Edited, StoreError> {
        let mut item = item.clone();
        item.validate()?;
        let ref_name = task_ref(&item.id);
        // The test pause sits where a caller's seen tip is already stale: before the lock.
        #[cfg(any(test, feature = "test-support"))]
        test_before_edit_commit();
        let Some(tip) = self.git.ref_target(&ref_name)? else {
            return Err(StoreError::Missing(item.id.clone()));
        };
        if let Some(seen) = seen
            && seen != tip
        {
            return Err(StoreError::Conflict {
                ref_name,
                expected: seen.into(),
                found: tip,
            });
        }
        let path = Item::path(&item.id);
        let before_bytes = self
            .git
            .blob(&tip, &path)?
            .ok_or_else(|| StoreError::Missing(format!("{} at {tip}", item.id)))?;
        let before = format::parse_item(&before_bytes)?;
        if before.id != item.id {
            return Err(StoreError::Mismatch(
                "this definition is for another Work Item".into(),
            ));
        }
        if before.kind != item.kind {
            return Err(StoreError::Refused(KIND_CHANGE.into()));
        }
        if !actor.is_agent() && item.kind == "goal" {
            reconcile_removed_goal_requirements(&before, &before_bytes, &mut item);
        }
        let bytes = format::item_bytes(&item)?;
        // The typed bytes are the ones the policy reads: parse them first so no kinds reader can
        // choose a different top-level kind than the definition names.
        let after = format::parse_item(&bytes)?;
        if after.id != item.id {
            return Err(StoreError::Mismatch(
                "this definition is for another Work Item".into(),
            ));
        }
        if after.kind != item.kind {
            return Err(StoreError::Refused(KIND_CHANGE.into()));
        }
        if parents(&before) != parents(&after) {
            return Err(StoreError::Refused(PARENT_FIXED.into()));
        }
        policy::authorize(
            actor,
            &Change::Edit {
                before: &before_bytes,
                after: &bytes,
            },
        )?;
        let message = match why {
            Some(why) if !why.trim().is_empty() => super::actor::attributed_message(
                &format!(
                    "Work Items: edit {}: {}\n\n{}",
                    item.id,
                    item.title,
                    why.trim()
                ),
                actor,
            )
            .map_err(|reason| StoreError::Refused(reason.into()))?,
            _ => super::actor::attributed_message(
                &format!("Work Items: edit {}: {}", item.id, item.title),
                actor,
            )
            .map_err(|reason| StoreError::Refused(reason.into()))?,
        };
        #[cfg(any(test, feature = "test-support"))]
        test_hooks::before_checked_commit();
        let commit = commit_reviewed_pinned(
            &self.git,
            &ref_name,
            &tip,
            &[(path, Some(bytes.clone()))],
            &message,
            pins,
        )?;
        let mut skipped = Vec::new();
        let confirmed = item.kind == "requirement"
            && kinds::requirement(&bytes)
                .map(|spec| spec.state == kinds::RequirementState::Confirmed)
                .unwrap_or(false);
        if commit.recorded && confirmed {
            match self.linked_local_goals(&item.id) {
                Ok((goals, goal_skipped)) => {
                    skipped.extend(goal_skipped);
                    for (goal, goal_tip) in goals {
                        match self.carry_on_tip(actor, &goal, &goal_tip, &item.id, &bytes) {
                            Ok(_) => {}
                            Err(StoreError::Conflict { .. }) => {
                                skipped.push((goal, "the goal changed; carry again".into()));
                            }
                            Err(error) => skipped.push((goal, error.to_string())),
                        }
                    }
                }
                Err(error) => skipped.push(("*".into(), error.to_string())),
            }
        }
        Ok(Edited { commit, skipped })
    }

    /// Set a goal's delivery target to an existing local branch. Only a person may choose it.
    ///
    /// The target must pass the goal's typed `delivery_target` rules and exist as a local
    /// branch. The write is one compare-and-swap commit against the reviewed goal tip with the
    /// actor's trailers.
    pub fn set_delivery_target(
        &self,
        actor: &Actor,
        goal: &str,
        seen: &str,
        target_ref: &str,
    ) -> Result<Commit, StoreError> {
        self.set_delivery_target_pinned(actor, goal, seen, target_ref, &[])
    }

    /// Change the destination only while all the displayed refs still match.
    pub fn set_delivery_target_pinned(
        &self, actor: &Actor, goal: &str, seen: &str, target_ref: &str, pins: &[(&str, &str)],
    ) -> Result<Commit, StoreError> {
        format::safe_id(goal)?;
        let ref_name = task_ref(goal);
        let Some(tip) = self.git.ref_target(&ref_name)? else {
            return Err(StoreError::Missing(goal.into()));
        };
        if seen != tip {
            return Err(StoreError::Conflict {
                ref_name,
                expected: seen.into(),
                found: tip,
            });
        }
        let path = Item::path(goal);
        let before_bytes = self
            .git
            .blob(&tip, &path)?
            .ok_or_else(|| StoreError::Missing(format!("{goal} at {tip}")))?;
        let mut item = format::parse_item(&before_bytes)?;
        if item.id != goal {
            return Err(StoreError::Mismatch(
                "this definition is for another Work Item".into(),
            ));
        }
        if item.kind != "goal" {
            return Err(StoreError::Refused(
                "this Work Item is not a goal".into(),
            ));
        }
        let mut spec = kinds::goal(&before_bytes)
            .map_err(|error| StoreError::Refused(error.to_string()))?;
        policy::authorize(actor, &Change::SetDeliveryTarget)?;
        if !kinds::valid_delivery_target(target_ref) {
            return Err(StoreError::Refused(format!(
                "`{target_ref}` must name a branch under `refs/heads/`, outside `task/` and `work/`"
            )));
        }
        if self.git.ref_target(target_ref)?.is_none() {
            return Err(StoreError::Refused(format!(
                "`{target_ref}` is not a local branch"
            )));
        }
        if spec.delivery_target.as_deref() == Some(target_ref) && !pins.is_empty() {
            return Err(StoreError::Refused("the destination is already selected".into()));
        }
        spec.delivery_target = Some(target_ref.into());
        kinds::set_goal(&mut item, &spec);
        let after_bytes = format::item_bytes(&item)?;
        let after = format::parse_item(&after_bytes)?;
        if after.id != goal {
            return Err(StoreError::Mismatch(
                "this definition is for another Work Item".into(),
            ));
        }
        if after.kind != "goal" {
            return Err(StoreError::Refused(
                "this Work Item is not a goal".into(),
            ));
        }
        kinds::goal(&after_bytes).map_err(|error| StoreError::Refused(error.to_string()))?;
        let message = format!("Work Items: set delivery target\n\n{}", actor.trailers());
        #[cfg(test)]
        test_hooks::before_checked_commit();
        commit_reviewed_pinned(&self.git, &ref_name, &tip, &[(path, Some(after_bytes))], &message, pins)
    }

    /// Record a person's choice in one open decision, optionally waiving named requirements for
    /// the chosen candidate's exact tree.
    ///
    /// The decision is read at the caller's reviewed tip; a moved ref refuses with
    /// [`StoreError::Conflict`] and records nothing. The policy already makes a resolved decision
    /// read-only for everyone, so choosing twice is refused here. An agent may never choose.
    pub fn choose_decision(
        &self,
        actor: &Actor,
        id: &str,
        seen: &str,
        alternative: &str,
        reason: &str,
        waive: Option<kinds::Waiver>,
    ) -> Result<Commit, StoreError> {
        self.choose_decision_pinned(actor, id, seen, alternative, reason, waive, None)
    }

    /// Record that a person takes none of an open decision's alternatives. See
    /// [`Self::decline_decision_pinned`].
    pub fn decline_decision(&self, actor: &Actor, id: &str, seen: &str, reason: &str) -> Result<Commit, StoreError> {
        self.decline_decision_pinned(actor, id, seen, reason, None)
    }

    /// Record a native reviewed response, atomically checking context and frozen review refs.
    #[allow(clippy::too_many_arguments)]
    pub fn choose_decision_pinned(
        &self, actor: &Actor, id: &str, seen: &str, alternative: &str, reason: &str,
        waive: Option<kinds::Waiver>, reviewed: Option<&[(&str, &str)]>,
    ) -> Result<Commit, StoreError> {
        self.answer_decision_pinned(actor, id, seen, Some(alternative), reason, waive, reviewed)
    }

    /// Record that a person takes none of an open decision's alternatives.
    ///
    /// The decision is answered: it no longer holds its goal, and nothing is excused, so a
    /// requirement the decision was about is judged as before. A reason is welcome but not
    /// required. Like a choice, only a person declines, and an answered decision is read-only.
    pub fn decline_decision_pinned(
        &self, actor: &Actor, id: &str, seen: &str, reason: &str, reviewed: Option<&[(&str, &str)]>,
    ) -> Result<Commit, StoreError> {
        self.answer_decision_pinned(actor, id, seen, None, reason, None, reviewed)
    }

    /// A person's answer to one open decision: one of its alternatives, or none of them.
    #[allow(clippy::too_many_arguments)]
    fn answer_decision_pinned(
        &self, actor: &Actor, id: &str, seen: &str, alternative: Option<&str>, reason: &str,
        waive: Option<kinds::Waiver>, reviewed: Option<&[(&str, &str)]>,
    ) -> Result<Commit, StoreError> {
        format::safe_id(id)?;
        let ref_name = task_ref(id);
        let Some(tip) = self.git.ref_target(&ref_name)? else {
            return Err(StoreError::Missing(id.into()));
        };
        if seen != tip {
            return Err(StoreError::Conflict {
                ref_name,
                expected: seen.into(),
                found: tip,
            });
        }
        let path = Item::path(id);
        let exact_git = self.git.clone().exact_local_objects();
        let before_bytes = exact_git
            .blob(&tip, &path)?
            .ok_or_else(|| StoreError::Missing(format!("{id} at {tip}")))?;
        let mut item = format::parse_item(&before_bytes)?;
        if item.id != id {
            return Err(StoreError::Mismatch(
                "this definition is for another Work Item".into(),
            ));
        }
        if item.kind != "decision" {
            return Err(StoreError::Refused(
                "this Work Item is not a decision".into(),
            ));
        }
        let mut spec = kinds::decision(&before_bytes)
            .map_err(|error| StoreError::Refused(error.to_string()))?;
        policy::authorize(actor, &Change::ChooseDecision { before: &before_bytes })?;

        let reason = reason.trim();
        if (reason.is_empty() && alternative.is_some())
            || reason.len() > MAX_CHOICE_REASON_BYTES
            || reason
                .chars()
                .any(|character| character.is_control() && character != '\n')
        {
            return Err(StoreError::Refused(if alternative.is_some() {
                "a reason must be non-blank, at most 2000 bytes, and have no control characters other than newlines".into()
            } else {
                "a reason must be at most 2000 bytes and have no control characters other than newlines".into()
            }));
        }
        let mut pins: Vec<(String, String)> = reviewed.unwrap_or_default().iter()
            .map(|(reference, tip)| ((*reference).into(), (*tip).into())).collect();
        if waive.is_some() && alternative.is_none() {
            return Err(StoreError::Refused(
                "an answer that takes no alternative cannot excuse a requirement".into(),
            ));
        }
        if let Some(alternative) = alternative {
            let Some(chosen) = spec
                .alternatives
                .iter()
                .find(|candidate| candidate.id == alternative)
            else {
                return Err(StoreError::Refused(
                    "that alternative is not in this decision".into(),
                ));
            };
            // The caller displays the replace-affected view. The exact object view above decides
            // what is recorded; a different candidate/review identity means the person did not see
            // the alternative that would be written, so fail closed and record nothing.
            let displayed_bytes = self
                .git
                .blob(&tip, &path)?
                .ok_or_else(|| {
                    StoreError::Refused(
                        "the decision cannot be read consistently; reload it before recording".into(),
                    )
                })?;
            if displayed_bytes != before_bytes {
                let displayed = kinds::decision(&displayed_bytes).map_err(|_| {
                    StoreError::Refused(
                        "the decision cannot be read consistently; reload it before recording".into(),
                    )
                })?;
                let Some(displayed) = displayed
                    .alternatives
                    .iter()
                    .find(|candidate| candidate.id == alternative)
                else {
                    return Err(StoreError::Refused(
                        "the decision's alternative changed; reload it before recording".into(),
                    ));
                };
                if (displayed.candidate.clone(), displayed.review.clone())
                    != (chosen.candidate.clone(), chosen.review.clone())
                {
                    return Err(StoreError::Refused(
                        "the decision's alternative changed; reload it before recording".into(),
                    ));
                }
            }
            // One reviewed design, one option. Two alternatives on one frozen review would excuse
            // the same thing whatever they are called, so neither can be chosen and the person
            // takes none of them. `open_decision` writes no such decision; an edit still can.
            if let Some(review_id) = &chosen.review
                && spec.alternatives.iter().filter(|other| other.review.as_ref() == Some(review_id)).count() > 1
            {
                return Err(StoreError::Refused(SHARED_REVIEW.into()));
            }
            if let Some(review_id) = &chosen.review {
                format::safe_id(review_id)?;
                let review = super::deliver::read_review_record(&exact_git, review_id)
                    .map_err(|error| StoreError::Refused(error.to_string()))?;
                if chosen.candidate.as_deref() != Some(review.commit.as_str())
                    || review.tree != exact_git.commit_tree(&review.commit)?
                {
                    return Err(StoreError::Refused(
                        "the frozen review alternative no longer matches its candidate".into(),
                    ));
                }
                let Some(review_item) = review.item.as_deref() else {
                    return Err(StoreError::Refused(
                        "a frozen review alternative must belong to one of the decision's work items"
                            .into(),
                    ));
                };
                if !item
                    .links
                    .iter()
                    .any(|link| link.rel == "resolves" && link.id == review_item)
                {
                    return Err(StoreError::Refused(
                        "a frozen review alternative must belong to one of the decision's work items"
                            .into(),
                    ));
                }
                if reviewed.is_some() {
                    pins.extend([
                        (review.source_ref, review.source),
                        (review.target_ref, review.target),
                        (format!("refs/intcad/candidates/{review_id}"), review.commit),
                    ]);
                }
            }
            if waive.is_some()
                && self.alternative_needs_review_for_waiver(&tip, &path, chosen)?
            {
                return Err(StoreError::Refused(
                    "a waiver needs the app-reviewed alternative when an agent supplied or changed the chosen alternative".into(),
                ));
            }
            if let Some(waiver) = &waive {
                let tree = if let Some(review_id) = &chosen.review {
                    super::deliver::read_review_record(&exact_git, review_id)
                        .map_err(|error| StoreError::Refused(error.to_string()))?
                        .tree
                } else {
                    let Some(candidate) = &chosen.candidate else {
                        return Err(StoreError::Refused(
                            "a waiver needs an alternative with a candidate".into(),
                        ));
                    };
                    match exact_git.object_kind(candidate)?.as_deref() {
                        Some("commit") => exact_git.commit_tree(candidate)?,
                        _ => {
                            return Err(StoreError::Refused(
                                "the waiver must name the chosen candidate's tree".into(),
                            ));
                        }
                    }
                };
                if waiver.candidate_tree != tree {
                    return Err(StoreError::Refused(
                        "the waiver must name the chosen candidate's tree".into(),
                    ));
                }
                if waiver.requirements.is_empty() {
                    return Err(StoreError::Refused(
                        "a waiver needs at least one requirement".into(),
                    ));
                }
                let mut unique = BTreeSet::new();
                for requirement in &waiver.requirements {
                    if !unique.insert(requirement.as_str()) {
                        return Err(StoreError::Refused(
                            "a waiver names each requirement once".into(),
                        ));
                    }
                    let resolved = item
                        .links
                        .iter()
                        .any(|link| link.rel == "resolves" && link.id == *requirement);
                    if !resolved
                        || self.local_item_kind_with(&exact_git, requirement)?.as_deref()
                            != Some("requirement")
                    {
                        return Err(StoreError::Refused(
                            "a waiver can only name a requirement this decision resolves".into(),
                        ));
                    }
                }
            }
        }

        spec.choice = Some(kinds::Choice {
            alternative: alternative.map(str::to_owned),
            by: actor.account.clone(),
            reason: reason.into(),
            waiver: waive,
        });
        kinds::set_decision(&mut item, &spec);
        let after_bytes = format::item_bytes(&item)?;
        let after = format::parse_item(&after_bytes)?;
        if after.id != id {
            return Err(StoreError::Mismatch(
                "this definition is for another Work Item".into(),
            ));
        }
        if after.kind != "decision" {
            return Err(StoreError::Refused(
                "this Work Item is not a decision".into(),
            ));
        }
        kinds::decision(&after_bytes).map_err(|error| StoreError::Refused(error.to_string()))?;
        let subject = if alternative.is_some() { "choose in decision" } else { "decline decision" };
        let message = format!("Work Items: {subject}\n\n{}", actor.trailers());
        #[cfg(test)]
        test_hooks::before_checked_commit();
        let pins: Vec<_> = pins.iter().map(|(reference, tip)| (reference.as_str(), tip.as_str())).collect();
        commit_reviewed_pinned(&exact_git, &ref_name, &tip, &[(path, Some(after_bytes))], &message, &pins)
    }

    /// Whether a waiver on this chosen alternative needs the app's reviewed alternative.
    ///
    /// Attribute the chosen alternative's candidate/review identity across a bounded path
    /// history. A candidate or review introduced or last changed by an agent requires a review;
    /// so do missing history, an unreadable blob or definition, a removal, more history than the
    /// bound, and an unattributed commit. Title/note wording is deliberately ignored, so a
    /// person's copy edit does not relabel an agent-supplied candidate.
    fn alternative_needs_review_for_waiver(
        &self,
        tip: &str,
        path: &str,
        chosen: &kinds::Alternative,
    ) -> Result<bool, StoreError> {
        if chosen.review.is_some() {
            return Ok(false);
        }
        // This scan is evidence: ignore replacement refs and lazy fetches, and refuse a shallow
        // or incomplete local repository instead of reading a truncated boundary.
        let git = self.git.clone().exact_local_objects();
        git.require_complete_local_objects()?;
        let versions = match super::gate::path_versions(
            &git,
            tip,
            path,
            MAX_DECISION_PROPOSAL_HISTORY,
        ) {
            Ok(versions) => versions,
            Err(_) => return Ok(true),
        };
        if versions.is_empty() || versions.len() > MAX_DECISION_PROPOSAL_HISTORY {
            return Ok(true);
        }
        let mut previous: Option<(Option<String>, Option<String>)> = None;
        let mut needs_review = true;
        for version in versions.iter().rev() {
            if !matches!(version.mode.as_str(), "100644" | "100755")
                || version.blob.bytes().all(|byte| byte == b'0')
            {
                return Ok(true);
            }
            let Ok(bytes) = super::check::read_object(&git, &version.blob) else {
                return Ok(true);
            };
            let Ok(item) = format::parse_item(&bytes) else {
                return Ok(true);
            };
            if item.kind != "decision" {
                return Ok(true);
            }
            let Ok(spec) = kinds::decision(&bytes) else {
                return Ok(true);
            };
            let Some(alternative) = spec
                .alternatives
                .iter()
                .find(|alternative| alternative.id == chosen.id)
            else {
                previous = None;
                needs_review = true;
                continue;
            };
            let identity = (
                alternative.candidate.clone(),
                alternative.review.clone(),
            );
            if previous.as_ref() != Some(&identity) {
                let message = git.text(&["log", "-1", "--format=%B", &version.commit])?;
                needs_review = match actor_of_commit(&message) {
                    Some(actor) => actor.is_agent(),
                    None => true,
                };
                previous = Some(identity);
            }
        }
        Ok(needs_review)
    }

    /// The local task branch's item kind, when its definition parses and names the same id.
    fn local_item_kind(&self, id: &str) -> Result<Option<String>, StoreError> {
        self.local_item_kind_with(&self.git, id)
    }

    /// The same read through a caller-supplied handle, so an exact-local decision view also
    /// checks requirement kinds without replacement refs.
    fn local_item_kind_with(&self, git: &Git, id: &str) -> Result<Option<String>, StoreError> {
        let Some(tip) = git.ref_target(&task_ref(id))? else {
            return Ok(None);
        };
        let Some(bytes) = git.blob(&tip, &Item::path(id))? else {
            return Ok(None);
        };
        match format::parse_item(&bytes) {
            Ok(item) if item.id == id => Ok(Some(item.kind)),
            _ => Ok(None),
        }
    }    /// Confirm a pending requirement as a person, then carry its exact confirmed definition to
    /// every local goal branch whose definition links `requires` to it.
    ///
    /// The confirmation is one compare-and-swap commit on the requirement's reviewed tip. Each
    /// linked goal gets one commit with the same compare-and-swap rule; the definition carried
    /// is the requirement branch tip, so a person's later edit of a confirmed requirement binds.
    /// A goal that moved while the confirmation was being written is reported in
    /// [`Confirmed::skipped`] and can be carried again with [`Self::carry_requirement`].
    /// Once the confirmation commit exists this always returns `Ok`; every later failure is a
    /// `skipped` entry instead of hiding the confirmation that was already committed.
    pub fn confirm_requirement(
        &self,
        actor: &Actor,
        id: &str,
        seen: &str,
    ) -> Result<Confirmed, StoreError> {
        self.confirm_requirement_pinned(actor, id, seen, &[])
    }

    /// Confirm a requirement while the goal whose request was shown is still current.
    pub fn confirm_requirement_pinned(
        &self, actor: &Actor, id: &str, seen: &str, pins: &[(&str, &str)],
    ) -> Result<Confirmed, StoreError> {
        format::safe_id(id)?;
        let ref_name = task_ref(id);
        let Some(tip) = self.git.ref_target(&ref_name)? else {
            return Err(StoreError::Missing(id.into()));
        };
        if seen != tip {
            return Err(StoreError::Conflict {
                ref_name,
                expected: seen.into(),
                found: tip,
            });
        }
        let path = Item::path(id);
        let before_bytes = self
            .git
            .blob(&tip, &path)?
            .ok_or_else(|| StoreError::Missing(format!("{id} at {tip}")))?;
        let mut item = format::parse_item(&before_bytes)?;
        if item.id != id {
            return Err(StoreError::Mismatch(
                "this definition is for another Work Item".into(),
            ));
        }
        if item.kind != "requirement" {
            return Err(StoreError::Refused(
                "this Work Item is not a requirement".into(),
            ));
        }
        let mut spec = kinds::requirement(&before_bytes)
            .map_err(|error| StoreError::Refused(error.to_string()))?;
        if spec.state == kinds::RequirementState::Confirmed {
            return Err(StoreError::Refused(
                "this requirement is already confirmed".into(),
            ));
        }
        policy::authorize(actor, &Change::ConfirmRequirement { before: &before_bytes })?;
        spec.state = kinds::RequirementState::Confirmed;
        spec.confirmed_by = Some(actor.account.clone());
        kinds::set_requirement(&mut item, &spec);
        let after_bytes = format::item_bytes(&item)?;
        // The serialized bytes are authoritative: policy and the commit never see a different
        // definition than the one the confirmation built.
        let after = format::parse_item(&after_bytes)?;
        if after.id != id {
            return Err(StoreError::Mismatch(
                "this definition is for another Work Item".into(),
            ));
        }
        if after.kind != "requirement" {
            return Err(StoreError::Refused(
                "this Work Item is not a requirement".into(),
            ));
        }
        let message = format!("Work Items: confirm requirement\n\n{}", actor.trailers());
        let requirement = commit_reviewed_pinned(
            &self.git,
            &ref_name,
            &tip,
            &[(path.clone(), Some(after_bytes))],
            &message,
            pins,
        )?;
        #[cfg(test)]
        test_hooks::after_confirmation_commit();
        let mut skipped = Vec::new();
        let mut carried = Vec::new();
        match self.carried_requirement_bytes(id) {
            Ok(confirmed_bytes) => match self.linked_local_goals(id) {
                Ok((goals, goal_skipped)) => {
                    skipped.extend(goal_skipped);
                    for (goal, goal_tip) in goals {
                        match self.carry_on_tip(actor, &goal, &goal_tip, id, &confirmed_bytes) {
                            Ok(commit) if commit.recorded => carried.push(commit),
                            Ok(_) => {}
                            Err(StoreError::Conflict { .. }) => {
                                skipped.push((goal, "the goal changed; carry again".into()));
                            }
                            Err(error) => skipped.push((goal, error.to_string())),
                        }
                    }
                }
                Err(error) => skipped.push(("*".into(), error.to_string())),
            },
            Err(error) => skipped.push(("*".into(), error.to_string())),
        }
        Ok(Confirmed {
            requirement,
            carried,
            skipped,
        })
    }

    /// Copy an already confirmed requirement's exact definition onto one goal branch whose
    /// definition links `requires` to it. Either actor may carry; the commit names the actor.
    /// Carrying needs no policy authorization of its own: it only copies a definition a person
    /// already confirmed, verbatim.
    /// A goal that already holds those exact bytes makes no commit and returns its existing tip
    /// with `recorded: false`.
    pub fn carry_requirement(
        &self,
        actor: &Actor,
        goal: &str,
        requirement: &str,
        seen_goal: &str,
    ) -> Result<Commit, StoreError> {
        self.carry_requirement_pinned(actor, goal, requirement, seen_goal, None)
    }

    /// Copy the exact requirement shown in the inbox while its goal still has the shown revision.
    pub fn carry_requirement_pinned(
        &self, actor: &Actor, goal: &str, requirement: &str, seen_goal: &str, seen_requirement: Option<&str>,
    ) -> Result<Commit, StoreError> {
        format::safe_id(goal)?;
        format::safe_id(requirement)?;
        let goal_ref = task_ref(goal);
        let Some(goal_tip) = self.git.ref_target(&goal_ref)? else {
            return Err(StoreError::Missing(goal.into()));
        };
        if seen_goal != goal_tip {
            return Err(StoreError::Conflict {
                ref_name: goal_ref,
                expected: seen_goal.into(),
                found: goal_tip,
            });
        }
        let goal_path = Item::path(goal);
        let goal_bytes = self
            .git
            .blob(&goal_tip, &goal_path)?
            .ok_or_else(|| StoreError::Missing(format!("{goal} at {goal_tip}")))?;
        let goal_item = format::parse_item(&goal_bytes)?;
        if goal_item.id != goal {
            return Err(StoreError::Mismatch(
                "this definition is for another Work Item".into(),
            ));
        }
        if goal_item.kind != "goal" {
            return Err(StoreError::Refused(
                "this Work Item is not a goal".into(),
            ));
        }
        kinds::goal(&goal_bytes).map_err(|error| StoreError::Refused(error.to_string()))?;
        if !goal_item
            .links
            .iter()
            .any(|link| link.rel == "requires" && link.id == requirement)
        {
            return Err(StoreError::Refused(
                "this goal does not require that requirement".into(),
            ));
        }
        let reference = task_ref(requirement);
        if let Some(seen) = seen_requirement {
            let current = self.git.ref_target(&reference)?.ok_or_else(|| StoreError::Missing(requirement.into()))?;
            if current != seen {
                return Err(StoreError::Conflict { ref_name: reference, expected: seen.into(), found: current });
            }
            let bytes = self.confirmed_requirement_at(requirement, seen)?;
            return self.carry_on_tip_pinned(actor, goal, &goal_tip, requirement, &bytes, &[(&reference, seen)]);
        }
        let bytes = self.carried_requirement_bytes(requirement)?;
        self.carry_on_tip(actor, goal, &goal_tip, requirement, &bytes)
    }

    /// Add a `requires` link from a goal to a requirement. Both actors may add links. When the
    /// requirement is already confirmed, its exact definition is carried in the same commit.
    pub fn link_requirement(
        &self,
        actor: &Actor,
        goal: &str,
        requirement: &str,
        seen_goal: &str,
    ) -> Result<Commit, StoreError> {
        format::safe_id(goal)?;
        format::safe_id(requirement)?;
        let goal_ref = task_ref(goal);
        let Some(goal_tip) = self.git.ref_target(&goal_ref)? else {
            return Err(StoreError::Missing(goal.into()));
        };
        if seen_goal != goal_tip {
            return Err(StoreError::Conflict {
                ref_name: goal_ref,
                expected: seen_goal.into(),
                found: goal_tip,
            });
        }
        let goal_path = Item::path(goal);
        let goal_bytes = self
            .git
            .blob(&goal_tip, &goal_path)?
            .ok_or_else(|| StoreError::Missing(format!("{goal} at {goal_tip}")))?;
        let mut goal_item = format::parse_item(&goal_bytes)?;
        if goal_item.id != goal {
            return Err(StoreError::Mismatch(
                "this definition is for another Work Item".into(),
            ));
        }
        if goal_item.kind != "goal" {
            return Err(StoreError::Refused(
                "this Work Item is not a goal".into(),
            ));
        }
        if goal_item
            .links
            .iter()
            .any(|link| link.rel == "requires" && link.id == requirement)
        {
            return Err(StoreError::Refused(
                "this goal already requires that requirement".into(),
            ));
        }
        let requirement_ref = task_ref(requirement);
        let Some(requirement_tip) = self.git.ref_target(&requirement_ref)? else {
            return Err(StoreError::Missing(requirement.into()));
        };
        let requirement_bytes = self
            .git
            .blob(&requirement_tip, &Item::path(requirement))?
            .ok_or_else(|| StoreError::Missing(format!("{requirement} at {requirement_tip}")))?;
        let requirement_item = format::parse_item(&requirement_bytes)?;
        if requirement_item.id != requirement {
            return Err(StoreError::Mismatch(
                "this definition is for another Work Item".into(),
            ));
        }
        if requirement_item.kind != "requirement" {
            return Err(StoreError::Refused(
                "this Work Item is not a requirement".into(),
            ));
        }
        let spec = kinds::requirement(&requirement_bytes)
            .map_err(|error| StoreError::Refused(error.to_string()))?;
        goal_item.links.push(Link {
            rel: "requires".into(),
            id: requirement.into(),
            extra: Map::new(),
        });
        if !actor.is_agent()
            && let Ok(mut goal_spec) = kinds::goal(&goal_bytes)
            && goal_spec.removed_requirements.iter().any(|id| id == requirement)
        {
            goal_spec.removed_requirements.retain(|id| id != requirement);
            kinds::set_goal(&mut goal_item, &goal_spec);
        }
        let after_bytes = format::item_bytes(&goal_item)?;
        let after = format::parse_item(&after_bytes)?;
        if after.id != goal {
            return Err(StoreError::Mismatch(
                "this definition is for another Work Item".into(),
            ));
        }
        if after.kind != "goal" {
            return Err(StoreError::Refused(
                "this Work Item is not a goal".into(),
            ));
        }
        policy::authorize(
            actor,
            &Change::Edit {
                before: &goal_bytes,
                after: &after_bytes,
            },
        )?;
        let mut changes = vec![(goal_path, Some(after_bytes))];
        if spec.state == kinds::RequirementState::Confirmed {
            self.require_person_authored_latest_definition(requirement, &requirement_tip)?;
            changes.push((Item::path(requirement), Some(requirement_bytes)));
        }
        let message = format!("Work Items: link requirement\n\n{}", actor.trailers());
        commit_reviewed_pinned(&self.git, &goal_ref, &goal_tip, &changes, &message, &[(&requirement_ref, &requirement_tip)])
    }

    /// Every local goal branch whose tip definition links `requires` to `requirement`, with the
    /// tip it was read at. A recognisable goal whose typed members are malformed is reported
    /// instead of being carried. A local task ref whose definition cannot be read is reported
    /// when its raw bytes mention the requirement id; unrelated broken refs are not listed.
    fn linked_local_goals(
        &self,
        requirement: &str,
    ) -> Result<LinkedGoals, StoreError> {
        let mut goals = Vec::new();
        let mut skipped = Vec::new();
        let reader = Self { git: self.git.evidence_reads() };
        for discovery in reader.discover_from(&["refs/heads/task"])? {
            for found in &discovery.found {
                if found.source != Source::Local {
                    continue;
                }
                if found.item.as_ref().is_some_and(|item| {
                    item.kind != "goal" || !item.links.iter()
                        .any(|link| link.rel == "requires" && link.id == requirement)
                }) {
                    continue;
                }
                let path = Item::path(&discovery.id);
                let Some(bytes) = reader.git.blob(&found.tip, &path)? else {
                    continue;
                };
                if found.item.is_none() {
                    if mentions(&bytes, requirement) {
                        skipped.push((
                            discovery.id.clone(),
                            "its definition cannot be read".into(),
                        ));
                    }
                    continue;
                }
                if let Err(error) = kinds::goal(&bytes) {
                    skipped.push((
                        discovery.id.clone(),
                        format!("the goal definition is malformed: {error}"),
                    ));
                    continue;
                }
                goals.push((discovery.id.clone(), found.tip.clone()));
            }
        }
        Ok((goals, skipped))
    }

    /// Read the requirement definition a carry copies from the branch tip. The tip must still be
    /// a Confirmed requirement, and the commit that last changed that `item.json` must not be
    /// attributed to an agent: a person's latest edit of a confirmed requirement binds.
    fn carried_requirement_bytes(&self, requirement: &str) -> Result<Vec<u8>, StoreError> {
        let requirement_ref = task_ref(requirement);
        let Some(tip) = self.git.ref_target(&requirement_ref)? else {
            return Err(StoreError::Missing(requirement.into()));
        };
        self.confirmed_requirement_at(requirement, &tip)
    }

    fn confirmed_requirement_at(&self, requirement: &str, tip: &str) -> Result<Vec<u8>, StoreError> {
        let path = Item::path(requirement);
        let bytes = self
            .git
            .blob(tip, &path)?
            .ok_or_else(|| StoreError::Missing(format!("{requirement} at {tip}")))?;
        let item = format::parse_item(&bytes)?;
        if item.id != requirement {
            return Err(StoreError::Mismatch(
                "this definition is for another Work Item".into(),
            ));
        }
        if item.kind != "requirement" {
            return Err(StoreError::Refused(
                "this Work Item is not a requirement".into(),
            ));
        }
        let spec = kinds::requirement(&bytes)
            .map_err(|error| StoreError::Refused(error.to_string()))?;
        if spec.state != kinds::RequirementState::Confirmed {
            return Err(StoreError::Refused(
                "this requirement is not confirmed".into(),
            ));
        }
        self.require_person_authored_latest_definition(requirement, tip)?;
        Ok(bytes)
    }

    /// Refuse to copy a requirement definition whose latest change at `tip` is attributed to an
    /// agent. The check reads the commit message, not the author Git configuration.
    fn require_person_authored_latest_definition(
        &self,
        requirement: &str,
        tip: &str,
    ) -> Result<(), StoreError> {
        let path = Item::path(requirement);
        let Some(last) = latest_definition_commit(&self.git, tip, &path)? else {
            return Ok(());
        };
        if commit_is_agent_authored(&self.git, &last)? {
            return Err(StoreError::Refused(
                "this requirement's latest definition was written by an agent; a person must confirm it"
                    .into(),
            ));
        }
        Ok(())
    }

    /// One carry commit on a goal branch, compare-and-swap against the tip whose definition was
    /// read. The bytes are copied verbatim; a goal that already holds them records nothing.
    fn carry_on_tip(
        &self,
        actor: &Actor,
        goal: &str,
        goal_tip: &str,
        requirement: &str,
        bytes: &[u8],
    ) -> Result<Commit, StoreError> {
        self.carry_on_tip_pinned(actor, goal, goal_tip, requirement, bytes, &[])
    }

    fn carry_on_tip_pinned(
        &self, actor: &Actor, goal: &str, goal_tip: &str, requirement: &str, bytes: &[u8], pins: &[(&str, &str)],
    ) -> Result<Commit, StoreError> {
        let message = format!(
            "Work Items: carry confirmed requirement {requirement}\n\n{}",
            actor.trailers()
        );
        #[cfg(test)]
        test_hooks::before_carry_commit();
        commit_reviewed_pinned(
            &self.git,
            &task_ref(goal),
            goal_tip,
            &[(Item::path(requirement), Some(bytes.to_vec()))],
            &message,
            pins,
        )
    }

    /// `refs/heads/task/<id>` for a new or existing item.
    pub fn task_ref_for(id: &str) -> String {
        task_ref(id)
    }

    /// Finish every unfinished action journal; safe to call at open.
    pub fn recover(&self) -> Result<Vec<action::Recovery>, StoreError> {
        action::recover(&self.git).map_err(StoreError::Action)
    }
}

fn requires_ids(links: &[Link]) -> BTreeSet<&str> {
    links
        .iter()
        .filter(|link| link.rel == "requires")
        .map(|link| link.id.as_str())
        .collect()
}

/// A person's edit of a goal records each requirement link they remove and forgets each one they
/// add back, so a removed requirement stays removed until a person restores it. Only that record
/// is written onto the proposed definition: the goal's other fields (its design, its delivery
/// branch) keep what the same edit set.
fn reconcile_removed_goal_requirements(before_item: &Item, before_bytes: &[u8], after: &mut Item) {
    let Ok(before_spec) = kinds::goal(before_bytes) else {
        return;
    };
    let mut removed = before_spec.removed_requirements;
    let before_requires = requires_ids(&before_item.links);
    let after_requires = requires_ids(&after.links);
    let mut changed = false;
    for id in before_requires.difference(&after_requires) {
        if format::safe_id(id).is_ok() && !removed.iter().any(|known| known.as_str() == *id) {
            removed.push((*id).to_string());
            changed = true;
        }
    }
    for id in after_requires.difference(&before_requires) {
        let count = removed.len();
        removed.retain(|known| known.as_str() != *id);
        if removed.len() != count {
            changed = true;
        }
    }
    if changed {
        kinds::set_goal_removed_requirements(after, &removed);
    }
}

/// Commit reviewed bytes on a ref only while it still points at `reviewed_tip`.
///
/// Other refs the person reviewed must still match as well.
fn commit_reviewed_pinned(
    git: &Git, ref_name: &str, reviewed_tip: &str, changes: &[(String, Option<Vec<u8>>)],
    message: &str, pins: &[(&str, &str)],
) -> Result<Commit, StoreError> {
    let lock = super::lock::Lock::acquire(git)?;
    let mut distinct = BTreeMap::new();
    for &(reference, expected) in pins {
        let found = git.ref_target(reference)?;
        if found.as_deref() != Some(expected) || reference == ref_name && expected != reviewed_tip {
            return Err(StoreError::Conflict {
                ref_name: reference.into(), expected: expected.into(), found: found.unwrap_or_default(),
            });
        }
        if reference != ref_name {
            distinct.insert(reference, expected);
        }
    }
    commit_reviewed_with_lock(git, &lock, ref_name, reviewed_tip, changes, message, &distinct.into_iter().collect::<Vec<_>>(), |_| {})
}

/// The same reviewed-tip commit while the caller already holds the project writer lock.
fn parents(item: &Item) -> Vec<(String, String)> {
    let mut links: Vec<_> = item.links.iter()
        .filter(|link| link.rel == "parent")
        .map(|link| (link.id.clone(), serde_json::to_string(&link.extra).unwrap_or_default()))
        .collect();
    links.sort();
    links
}

#[allow(clippy::too_many_arguments)]
pub(super) fn commit_reviewed_with_lock(
    git: &Git, lock: &super::lock::Lock, ref_name: &str, reviewed_tip: &str,
    changes: &[(String, Option<Vec<u8>>)], message: &str, pins: &[(&str, &str)],
    began: impl FnOnce(&str),
) -> Result<Commit, StoreError> {
    let result = match action::commit_on_ref_expecting_held(
        git,
        lock,
        ref_name,
        None,
        Some(reviewed_tip),
        changes,
        message,
        false,
        pins,
        began,
    ) {
        Ok(result) => result,
        Err(ActionError::RefMoved {
            ref_name,
            expected,
            found,
        }) => {
            return Err(StoreError::Conflict {
                ref_name,
                expected,
                found,
            });
        }
        Err(error) => return Err(StoreError::Action(error)),
    };
    Ok(Commit {
        ref_name: ref_name.into(),
        commit: result.commit,
        tree: result.tree,
        recorded: result.recorded,
    })
}

/// The commit that last changed one definition path at `revision`, when it has one.
pub(super) fn latest_definition_commit(
    git: &Git,
    revision: &str,
    path: &str,
) -> Result<Option<String>, GitError> {
    let last = git.text(&["log", "--no-show-signature", "--max-count=1", "--format=%H", revision, "--", path])?;
    Ok((!last.is_empty()).then_some(last))
}

/// Whether a commit's final trailers attribute it to an agent. The check reads the commit
/// message, never the author Git configuration.
pub(super) fn commit_is_agent_authored(git: &Git, commit: &str) -> Result<bool, GitError> {
    commit_is_agent_authored_at(git, commit, false)
}

pub(super) fn commit_is_agent_authored_at(git: &Git, commit: &str, inbox: bool) -> Result<bool, GitError> {
    let message = git.text(&["log", "-1", "--format=%B", commit])?;
    let actor = if inbox {
        super::actor::read_recorded_actor(&message).map_err(|error| GitError::Repository(error.into()))?
    } else {
        actor_of_commit(&message)
    };
    Ok(actor.is_some_and(|actor| actor.is_agent()))
}

fn task_ref(id: &str) -> String {
    format!("refs/heads/task/{id}")
}

pub(super) fn task_ref_parts(name: &str) -> Option<(Source, String)> {
    if let Some(id) = name.strip_prefix("refs/heads/task/") {
        return Some((Source::Local, id.to_string()));
    }
    let rest = name.strip_prefix("refs/remotes/")?;
    let (remote, id) = rest.split_once("/task/")?;
    if remote.is_empty() {
        return None;
    }
    Some((Source::Remote(remote.to_string()), id.to_string()))
}

/// Whether raw definition bytes mention an id, used to report an unreadable ref that names the
/// requirement without flooding `skipped` with every unrelated broken branch.
pub(super) fn mentions(bytes: &[u8], id: &str) -> bool {
    !id.is_empty() && bytes.windows(id.len()).any(|window| window == id.as_bytes())
}

fn init_index_matches(git: &Git, tree: &str) -> Result<bool, GitError> {
    let output = git.output(&["diff-index", "--cached", "--quiet", "--ignore-submodules=none", tree, "--"])?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(GitError::CheckoutRead(String::from_utf8_lossy(&output.stderr).trim().to_string())),
    }
}

fn rollback_setup_index(
    git: &Git, old: Option<&str>, selected: &[(String, String, String)],
) -> Result<(), ActionError> {
    for (path, mode, object) in selected {
        if !action::staged_entry(git, path)?.is_some_and(|(found_mode, found_object, stage)| {
            stage == 0 && found_mode == *mode && found_object == *object
        }) {
            // An outside tool may have staged something else since setup installed its tree.
            continue;
        }
        let before = match old {
            Some(base) => git.tree_entry(base, path)?,
            None => None,
        };
        if let Some((mode, object)) = before {
            git.text_without_hooks(&["update-index", "--add", "--cacheinfo", &mode, &object, path])?;
        } else {
            git.text_without_hooks(&["update-index", "--force-remove", "--", path])?;
        }
    }
    Ok(())
}

fn baseline_paths(root: &Path, project: &crate::project::Project, extra: &[String]) -> Result<BTreeSet<String>, StoreError> {
    let mut paths = BTreeSet::from([".intcad/project.toml".into(), ".intcad/ci.toml".into()]);
    paths.extend(project.manifest().designs.iter().cloned());
    if !project.ci().data.file.is_empty() {
        paths.insert(project.ci().data.file.clone());
    }
    for path in [".intcad/.gitignore", ".intcad/critical.toml", ".intcad/tickets.toml", "requirements.md", "design-intent.md"] {
        match std::fs::symlink_metadata(root.join(path)) {
            Ok(_) => { paths.insert(path.into()); }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(StoreError::Io(format!("could not inspect `{path}`: {error}"))),
        }
    }
    paths.extend(extra.iter().cloned());
    Ok(paths)
}

fn init_file(root: &Path, path: &str) -> Result<(BaselineFile, Vec<u8>), StoreError> {
    action::safe_path(path)?;
    let normalized = path.to_ascii_lowercase();
    if [".intcad/cache", "cache"].iter().any(|cache| normalized == *cache || normalized.strip_prefix(cache).is_some_and(|tail| tail.starts_with('/')))
    {
        return Err(StoreError::NotAProject(format!("`{path}` cannot be selected for the project baseline")));
    }
    let mut file = root.to_path_buf();
    let mut parts = Path::new(path).components().peekable();
    while let Some(part) = parts.next() {
        let std::path::Component::Normal(name) = part else {
            return Err(StoreError::NotAProject(format!("`{path}` is not a project-relative file")));
        };
        file.push(name);
        let meta = std::fs::symlink_metadata(&file)
            .map_err(|error| StoreError::Io(format!("could not read `{path}`: {error}")))?;
        let directory = parts.peek().is_some();
        if (directory && !meta.is_dir()) || (!directory && !meta.is_file()) {
            return Err(StoreError::NotAProject(format!("`{path}` must name a regular file inside the project, not a link")));
        }
        if directory {
            if marker_exists(&file.join(".git"))?
                || marker_exists(&file.join(".intcad/project.toml"))?
                || (marker_exists(&file.join("HEAD"))? && marker_exists(&file.join("objects"))?)
            {
                return Err(StoreError::NotAProject(format!("`{path}` crosses a nested repository or project")));
            }
        } else {
            #[cfg(unix)]
            let executable = {
                use std::os::unix::fs::PermissionsExt;
                meta.permissions().mode() & 0o100 != 0
            };
            #[cfg(not(unix))]
            let executable = false;
            let mode = if executable { "100755" } else { "100644" }.into();
            const MAX_BASELINE_BYTES: u64 = 64 * 1024 * 1024;
            let cap = if solidcraft_io::is_design_path(path) {
                solidcraft_io::limits::Kind::Design.limit()
            } else {
                MAX_BASELINE_BYTES
            };
            let bytes = action::read_contained_worktree_file(root, &file, Some(cap))
                .map_err(|error| {
                    let text = error.to_string();
                    if text.contains("larger than") {
                        StoreError::NotAProject(format!(
                            "`{path}` is larger than the {} MiB baseline limit",
                            cap / (1024 * 1024)
                        ))
                    } else {
                        StoreError::Io(format!("could not read `{path}`: {text}"))
                    }
                })?;
            return Ok((BaselineFile { sha256: init_digest(&bytes), mode, old_sha256: None }, bytes));
        }
    }
    Err(StoreError::NotAProject(format!("`{path}` does not name a regular file")))
}

fn marker_exists(path: &Path) -> Result<bool, StoreError> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(StoreError::Io(format!("could not check `{}`: {error}", path.display()))),
    }
}

fn init_digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Test-only interruption points for otherwise impossible interleavings.
#[cfg(any(test, feature = "test-support"))]
pub mod test_hooks {
    use std::cell::RefCell;

    thread_local! {
        static BEFORE_EDIT_LOAD: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
        static BEFORE_CREATE: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
        static BEFORE_CHECKED_COMMIT: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
        static BEFORE_CARRY_COMMIT: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
        static AFTER_CONFIRMATION_COMMIT: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
        static BEFORE_CLOSURE_COMMIT: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
    }

    /// Run once, after a command loaded an item and before it calls the store edit.
    pub fn set_before_edit_load(hook: Box<dyn FnOnce()>) {
        BEFORE_EDIT_LOAD.with(|slot| *slot.borrow_mut() = Some(hook));
    }

    /// Run once, after a command opened its store and before it calls the store create.
    pub fn set_before_create(hook: Box<dyn FnOnce()>) {
        BEFORE_CREATE.with(|slot| *slot.borrow_mut() = Some(hook));
    }

    #[allow(dead_code)]
    pub(crate) fn before_create() {
        let hook = BEFORE_CREATE.with(|slot| slot.borrow_mut().take());
        if let Some(hook) = hook {
            hook();
        }
    }

    #[allow(dead_code)]
    pub(crate) fn before_edit_load() {
        let hook = BEFORE_EDIT_LOAD.with(|slot| slot.borrow_mut().take());
        if let Some(hook) = hook {
            hook();
        }
    }

    /// Run once, immediately before the gated goal closure commit.
    pub fn set_before_closure_commit(hook: Box<dyn FnOnce()>) {
        BEFORE_CLOSURE_COMMIT.with(|slot| *slot.borrow_mut() = Some(hook));
    }

    #[allow(dead_code)]
    pub(crate) fn before_closure_commit() {
        let hook = BEFORE_CLOSURE_COMMIT.with(|slot| slot.borrow_mut().take());
        if let Some(hook) = hook {
            hook();
        }
    }

    /// Run once, immediately before [`super::WorkItems::commit_on_reviewed_tip`].
    pub fn set_before_checked_commit(hook: Box<dyn FnOnce()>) {
        BEFORE_CHECKED_COMMIT.with(|slot| *slot.borrow_mut() = Some(hook));
    }

    /// Run once, immediately before one carry commit in [`super::WorkItems::carry_on_tip`].
    pub fn set_before_carry_commit(hook: Box<dyn FnOnce()>) {
        BEFORE_CARRY_COMMIT.with(|slot| *slot.borrow_mut() = Some(hook));
    }

    /// Run once, after the confirmation commit and before its goals are read.
    pub fn set_after_confirmation_commit(hook: Box<dyn FnOnce()>) {
        AFTER_CONFIRMATION_COMMIT.with(|slot| *slot.borrow_mut() = Some(hook));
    }

    pub(super) fn before_checked_commit() {
        let hook = BEFORE_CHECKED_COMMIT.with(|slot| slot.borrow_mut().take());
        if let Some(hook) = hook {
            hook();
        }
    }

    #[allow(dead_code)]
    pub(super) fn before_carry_commit() {
        let hook = BEFORE_CARRY_COMMIT.with(|slot| slot.borrow_mut().take());
        if let Some(hook) = hook {
            hook();
        }
    }

    #[allow(dead_code)]
    pub(super) fn after_confirmation_commit() {
        let hook = AFTER_CONFIRMATION_COMMIT.with(|slot| slot.borrow_mut().take());
        if let Some(hook) = hook {
            hook();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work_items::actor::Actor;
    use crate::work_items::kinds::{Alternative, RequirementState};
    use crate::work_items::test_support;
    use serde_json::json;

    fn project_fixture() -> (test_support::Temp, Git) {
        let root = test_support::scratch_repo();
        crate::project::attach(&root.join("README.md")).expect("a project can be attached");
        let git = Git::open(&root).expect("the repository opens");
        git.text(&["add", "-A"]).expect("the project files stage");
        git.text(&["commit", "-qm", "project files"])
            .expect("the project files commit");
        (root, git)
    }

    #[test]
    fn edit_as_refuses_a_ref_that_moved_after_authorization() {
        let (root, git) = project_fixture();
        let store = WorkItems::open(&root).unwrap();
        let agent = Actor::agent("alice", "claude").unwrap();
        let mut draft = CreateDraft {
            kind: "requirement".into(),
            title: "Keep the bracket light".into(),
            ..Default::default()
        };
        draft.extra.insert("state".into(), json!("pending"));
        let created = store.create_as(&agent, draft).unwrap();
        let reviewed_tip = created.commit.clone();
        let path = Item::path(&created.item.id);

        // A person confirms the requirement after the edit read and authorized `reviewed_tip`.
        let mut confirmed = created.item.clone();
        confirmed.extra.remove("state");
        let confirmed_bytes = format::item_bytes(&confirmed).unwrap();
        let hook_git = git.clone();
        let hook_ref = created.branch.clone();
        let hook_path = path.clone();
        test_hooks::set_before_checked_commit(Box::new(move || {
            action::commit_on_ref(
                &hook_git,
                &hook_ref,
                None,
                &[(hook_path, Some(confirmed_bytes))],
                "Work Items: confirm requirement\n",
                false,
            )
            .unwrap();
        }));

        let mut edit = created.item.clone();
        edit.title = "Relaxed".into();
        let error = store
            .edit_as(&agent, &edit, Some(&reviewed_tip), None)
            .unwrap_err();
        let StoreError::Conflict {
            ref_name,
            expected,
            found,
        } = error
        else {
            panic!("expected a conflict, got {error}");
        };
        assert_eq!(ref_name, created.branch);
        assert_eq!(expected, reviewed_tip);
        assert_ne!(found, reviewed_tip);
        assert_eq!(git.ref_target(&created.branch).unwrap().unwrap(), found);
        let bytes = git.blob(&found, &path).unwrap().unwrap();
        assert_eq!(
            kinds::requirement(&bytes).unwrap().state,
            RequirementState::Confirmed,
            "the confirmed requirement is unchanged"
        );
    }

    #[test]
    fn choose_decision_refuses_a_ref_that_moved_after_it_was_read() {
        let (root, git) = project_fixture();
        let store = WorkItems::open(&root).unwrap();
        let alice = Actor::human("alice").unwrap();
        let claude = Actor::agent("alice", "claude").unwrap();
        let requirement = pending_requirement(&store, &claude);
        let decision = store
            .open_decision(
                &claude,
                "Which bracket",
                "",
                &[requirement.item.id.clone()],
                vec![Alternative {
                    id: "a1".into(),
                    title: "Thin bracket".into(),
                    candidate: None,
                    review: None,
                    note: String::new(),
                }],
            )
            .unwrap();
        let reviewed_tip = decision.commit.clone();

        let hook_git = git.clone();
        let hook_ref = decision.branch.clone();
        test_hooks::set_before_checked_commit(Box::new(move || {
            action::commit_on_ref(
                &hook_git,
                &hook_ref,
                None,
                &[("moved.txt".into(), Some(b"moved\n".to_vec()))],
                "Move the decision branch\n",
                false,
            )
            .unwrap();
        }));

        let error = store
            .choose_decision(
                &alice,
                &decision.item.id,
                &reviewed_tip,
                "a1",
                "it is enough",
                None,
            )
            .unwrap_err();
        let StoreError::Conflict {
            ref_name,
            expected,
            found,
        } = error
        else {
            panic!("expected a conflict, got {error}");
        };
        assert_eq!(ref_name, decision.branch);
        assert_eq!(expected, reviewed_tip);
        assert_ne!(found, reviewed_tip);
        assert_eq!(git.ref_target(&decision.branch).unwrap().unwrap(), found);
        let bytes = git
            .blob(&found, &Item::path(&decision.item.id))
            .unwrap()
            .unwrap();
        assert!(
            kinds::decision(&bytes).unwrap().choice.is_none(),
            "a moved ref leaves no choice"
        );
    }

    fn pending_requirement(store: &WorkItems, agent: &Actor) -> Created {
        let mut draft = CreateDraft {
            kind: "requirement".into(),
            title: "Keep the bracket light".into(),
            ..Default::default()
        };
        draft.extra.insert("state".into(), json!("pending"));
        store.create_as(agent, draft).unwrap()
    }

    #[test]
    fn a_goal_that_moves_during_the_carry_is_skipped_and_can_be_carried_again() {
        let (root, git) = project_fixture();
        let store = WorkItems::open(&root).unwrap();
        let alice = Actor::human("alice").unwrap();
        let claude = Actor::agent("alice", "claude").unwrap();
        let requirement = pending_requirement(&store, &claude);
        let mut goal_draft = CreateDraft {
            kind: "goal".into(),
            title: "Ship the bracket".into(),
            ..Default::default()
        };
        goal_draft.links.push(Link {
            rel: "requires".into(),
            id: requirement.item.id.clone(),
            extra: Map::new(),
        });
        let goal = store.create_as(&alice, goal_draft).unwrap();

        // The goal moves after the confirmation read its tip and before the carry's compare-and-swap.
        let hook_git = git.clone();
        let hook_ref = goal.branch.clone();
        test_hooks::set_before_carry_commit(Box::new(move || {
            action::commit_on_ref(
                &hook_git,
                &hook_ref,
                None,
                &[("goal-moved.txt".into(), Some(b"moved\n".to_vec()))],
                "Move the goal branch\n",
                false,
            )
            .unwrap();
        }));
        let confirmed = store
            .confirm_requirement(&alice, &requirement.item.id, &requirement.commit)
            .unwrap();
        assert!(confirmed.carried.is_empty());
        assert_eq!(confirmed.skipped.len(), 1);
        assert_eq!(confirmed.skipped[0].0, goal.item.id);
        assert_eq!(confirmed.skipped[0].1, "the goal changed; carry again");
        let moved_tip = git.ref_target(&goal.branch).unwrap().unwrap();
        assert_ne!(moved_tip, goal.commit, "the hook moved the goal branch");

        let carried = store
            .carry_requirement(&alice, &goal.item.id, &requirement.item.id, &moved_tip)
            .unwrap();
        assert!(carried.recorded);
        assert_eq!(git.parents(&carried.commit).unwrap(), vec![moved_tip]);
        let confirmed_bytes = git
            .blob(
                &confirmed.requirement.commit,
                &Item::path(&requirement.item.id),
            )
            .unwrap()
            .unwrap();
        assert_eq!(
            git.blob(&carried.commit, &Item::path(&requirement.item.id))
                .unwrap()
                .unwrap(),
            confirmed_bytes
        );
    }

    #[test]
    fn a_goal_with_a_malformed_typed_definition_is_reported_as_skipped() {
        let (root, git) = project_fixture();
        let store = WorkItems::open(&root).unwrap();
        let alice = Actor::human("alice").unwrap();
        let claude = Actor::agent("alice", "claude").unwrap();
        let requirement = pending_requirement(&store, &claude);

        let goal_id = "goal-malformed";
        let mut goal = Item::new(goal_id.into(), "goal", "Ship the bracket".into());
        goal.links.push(Link {
            rel: "requires".into(),
            id: requirement.item.id.clone(),
            extra: Map::new(),
        });
        goal.extra.insert("delivery_target".into(), json!(3));
        let goal_bytes = format::item_bytes(&goal).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let goal_ref = WorkItems::task_ref_for(goal_id);
        action::commit_on_ref(
            &git,
            &goal_ref,
            Some(&base),
            &[(Item::path(goal_id), Some(goal_bytes))],
            "A goal whose typed member is malformed\n",
            true,
        )
        .unwrap();
        let goal_tip = git.ref_target(&goal_ref).unwrap().unwrap();

        let confirmed = store
            .confirm_requirement(&alice, &requirement.item.id, &requirement.commit)
            .unwrap();
        assert!(confirmed.carried.is_empty());
        assert_eq!(confirmed.skipped.len(), 1);
        assert_eq!(confirmed.skipped[0].0, goal_id);
        assert!(
            confirmed.skipped[0].1.contains("malformed"),
            "{:?}",
            confirmed.skipped
        );
        assert_eq!(
            git.ref_target(&goal_ref).unwrap().unwrap(),
            goal_tip,
            "a malformed goal is left unchanged"
        );
    }

    #[test]
    fn a_non_conflict_carry_failure_is_reported_after_the_confirmation() {
        let (root, git) = project_fixture();
        let store = WorkItems::open(&root).unwrap();
        let alice = Actor::human("alice").unwrap();
        let claude = Actor::agent("alice", "claude").unwrap();
        let requirement = pending_requirement(&store, &claude);
        let mut goal_draft = CreateDraft {
            kind: "goal".into(),
            title: "Ship the bracket".into(),
            ..Default::default()
        };
        goal_draft.links.push(Link {
            rel: "requires".into(),
            id: requirement.item.id.clone(),
            extra: Map::new(),
        });
        let goal = store.create_as(&alice, goal_draft).unwrap();

        // The carry itself fails for a reason that is not a moved ref.
        let hook_git = git.clone();
        test_hooks::set_before_carry_commit(Box::new(move || {
            hook_git
                .text(&["config", "filter.demo.clean", "cat"])
                .unwrap();
        }));
        let confirmed = store
            .confirm_requirement(&alice, &requirement.item.id, &requirement.commit)
            .unwrap();
        assert!(confirmed.requirement.recorded);
        assert!(confirmed.carried.is_empty());
        assert_eq!(confirmed.skipped.len(), 1, "{:?}", confirmed.skipped);
        assert_eq!(confirmed.skipped[0].0, goal.item.id);
        assert!(
            confirmed.skipped[0].1.contains("content rewriting"),
            "{:?}",
            confirmed.skipped
        );
    }

    #[test]
    fn an_agent_rewrite_after_the_confirmation_is_reported_after_the_confirmation() {
        let (root, git) = project_fixture();
        let store = WorkItems::open(&root).unwrap();
        let alice = Actor::human("alice").unwrap();
        let claude = Actor::agent("alice", "claude").unwrap();
        let requirement = pending_requirement(&store, &claude);
        let mut goal_draft = CreateDraft {
            kind: "goal".into(),
            title: "Ship the bracket".into(),
            ..Default::default()
        };
        goal_draft.links.push(Link {
            rel: "requires".into(),
            id: requirement.item.id.clone(),
            extra: Map::new(),
        });
        let goal = store.create_as(&alice, goal_draft).unwrap();
        let goal_tip = goal.commit.clone();

        // A hostile writer rewrites the confirmed requirement as an agent before the carry reads it.
        let hook_git = git.clone();
        let hook_ref = requirement.branch.clone();
        let path = Item::path(&requirement.item.id);
        let id = requirement.item.id.clone();
        let agent = claude.clone();
        test_hooks::set_after_confirmation_commit(Box::new(move || {
            let tip = hook_git.ref_target(&hook_ref).unwrap().unwrap();
            let mut item = format::parse_item(&hook_git.blob(&tip, &path).unwrap().unwrap()).unwrap();
            item.title = "Agent rewrite".into();
            let bytes = format::item_bytes(&item).unwrap();
            let message = format!(
                "Work Items: edit {id}: {}\n\n{}",
                item.title,
                agent.trailers()
            );
            action::commit_on_ref(
                &hook_git,
                &hook_ref,
                None,
                &[(path.clone(), Some(bytes))],
                &message,
                false,
            )
            .unwrap();
        }));
        let confirmed = store
            .confirm_requirement(&alice, &requirement.item.id, &requirement.commit)
            .unwrap();
        assert!(confirmed.requirement.recorded);
        assert!(confirmed.carried.is_empty());
        assert_eq!(confirmed.skipped.len(), 1, "{:?}", confirmed.skipped);
        assert_eq!(confirmed.skipped[0].0, "*");
        assert_eq!(
            confirmed.skipped[0].1,
            "this requirement's latest definition was written by an agent; a person must confirm it"
        );
        assert_eq!(git.ref_target(&goal.branch).unwrap().unwrap(), goal_tip);
    }

    #[test]
    fn a_stopped_delegation_reads_back_its_recorded_requirements_and_resubmits_without_duplicates() {
        let root = test_support::scratch_repo();
        let design = root.join("Bracket.sc");
        let mut engine = solidcraft_engine::Session::default();
        engine.execute("solid.box", &json!({"length":2,"width":3,"height":4})).unwrap();
        std::fs::write(&design, solidcraft_io::write_design(&engine.doc)).unwrap();
        crate::project::attach(&design).expect("a project can be attached");
        let git = Git::open(&root).expect("the repository opens");
        git.text(&["add", "-A"]).expect("the project files stage");
        git.text(&["commit", "-qm", "project files"]).expect("the project files commit");
        let store = WorkItems::open(&root).unwrap();
        let alice = Actor::human("alice").unwrap();
        let draft = GoalDelegation {
            description: "Improve the bracket".into(),
            design: "Bracket.sc".into(),
            requirements: vec!["Keep the mounting holes".into(), "Stay light".into()],
            extract: false,
        };
        // A sign-out stopped the write after the first requirement and before the goal.
        let first = reserved_panel_id("delegated", "requirement/0");
        let requirement = store
            .person_requirement_draft(&alice, "Keep the mounting holes", "", kinds::Constraint::Manual)
            .unwrap();
        let (first_tip, _, _) = store.ensure_panel_created(&alice, &first, requirement, false).unwrap();
        // The read-back names what is already recorded instead of reporting nothing at all.
        let checked = serde_json::to_value(store.check_delegated_goal(&alice, "delegated", &draft).unwrap()).unwrap();
        assert_eq!(checked["status"], "partial", "a stopped write is partial, not absent: {checked}");
        assert_eq!(checked["recorded"], json!(["Keep the mounting holes"]));
        // Submitting the same request again finishes it and recreates nothing.
        let second = reserved_panel_id("delegated", "requirement/1");
        let goal = store.record_delegated_goal(&alice, "delegated", &draft, false).unwrap();
        let ids: Vec<String> = store.discover_local().unwrap().into_iter().map(|found| found.id).collect();
        assert_eq!(ids.len(), 3, "two requirements and one goal, no duplicates: {ids:?}");
        assert_eq!(ids.iter().filter(|id| *id == &first).count(), 1, "{ids:?}");
        assert_eq!(git.ref_target(&task_ref(&first)).unwrap(), Some(first_tip));
        let (_, _, goal_item) = store.local_definition(&goal).unwrap().expect("the goal is recorded");
        let links: Vec<&str> = goal_item.links.iter().filter(|link| link.rel == "requires")
            .map(|link| link.id.as_str()).collect();
        assert_eq!(links, [first.as_str(), second.as_str()], "the goal carries both recorded requirements");
    }
}

// Host tests: run one closure after a caller supplied a seen tip and before an edit takes the
// writer lock, so a competing commit can be placed deterministically in the gap.
#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static TEST_BEFORE_EDIT_COMMIT: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(any(test, feature = "test-support"))]
#[cfg_attr(not(test), allow(dead_code))]
pub fn set_test_before_edit_commit(hook: Box<dyn FnOnce()>) {
    TEST_BEFORE_EDIT_COMMIT.with(|slot| *slot.borrow_mut() = Some(hook));
}

#[cfg(any(test, feature = "test-support"))]
fn test_before_edit_commit() {
    if let Some(hook) = TEST_BEFORE_EDIT_COMMIT.with(|slot| slot.borrow_mut().take()) {
        hook();
    }
}
