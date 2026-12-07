//! Isolated integration of one contribution into a target, with explicit per-path choices.

use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::action::{ActionError, safe_path};
use super::format;
use super::git::{Git, GitError};
use super::lock::{Lock, LockError};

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
            Self::Io(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for IntegrationError {}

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
        match error {
            ActionError::Git(error) => Self::Git(error),
            ActionError::Lock(error) => Self::Lock(error),
            ActionError::Path(path) => Self::Invalid(format!("`{path}` is not a safe path")),
            other => Self::Io(other.to_string()),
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
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct FrozenReview {
    pub item: Option<String>,
    pub source_ref: String,
    pub source: String,
    pub target_ref: String,
    pub target: String,
    pub commit: String,
    pub tree: String,
    pub parents: Vec<String>,
}

/// An in-progress integration, held in its own detached worktree.
#[derive(Debug)]
pub struct Integration {
    git: Git,
    worktree: PathBuf,
    source: String,
    source_tip: String,
    target: String,
    target_tip: String,
    base: String,
    lock: Option<Lock>,
    finished: bool,
}

impl Integration {
    /// Start a clean integration worktree from the target and merge the contribution without
    /// committing. Conflicts are reported, never resolved silently.
    pub fn start(root: &Path, source: &str, target: &str) -> Result<Self, IntegrationError> {
        let git = Git::open(root)?;
        let lock = Lock::acquire(&git)?;
        let unsafe_configuration = git.unsafe_configuration()?;
        if !unsafe_configuration.is_empty() {
            return Err(IntegrationError::Invalid(format!(
                "the repository configures {}; integration is disabled until it is trusted",
                unsafe_configuration.join("; ")
            )));
        }
        let (source, source_tip) = resolve_ref(&git, source)?;
        let (target, target_tip) = resolve_ref(&git, target)?;
        if source == target {
            return Err(IntegrationError::Invalid("source and target are the same ref".into()));
        }
        let base = git
            .text(&["merge-base", &target_tip, &source_tip])
            .map_err(|_| IntegrationError::Unrelated {
                source: source.clone(),
                target: target.clone(),
            })?;
        let worktree = git.private("worktrees")?.join(format::new_id());
        git.worktree_add(&worktree, &target_tip)?;
        let integration = Self {
            git,
            worktree,
            source,
            source_tip,
            target,
            target_tip,
            base,
            lock: Some(lock),
            finished: false,
        };
        let merge = run_in(
            &integration.worktree,
            &["merge", "--no-ff", "--no-commit", "--no-edit", &integration.source_tip],
        )?;
        let conflicts = integration.conflicts()?;
        if !merge.status.success() && conflicts.is_empty() {
            let message = String::from_utf8_lossy(&merge.stderr).trim().to_string();
            return Err(IntegrationError::Git(GitError::Failed {
                command: "merge".into(),
                status: merge.status.code(),
                stderr: message,
            }));
        }
        Ok(integration)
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
        let conflicts = self.conflicts()?;
        let conflict = conflicts.iter().find(|conflict| conflict.path == path)
            .ok_or_else(|| IntegrationError::Invalid(format!("`{path}` is not a conflicted path")))?;
        let destination = self.worktree.join(path);
        match &choice {
            Choice::Current | Choice::Incoming => {
                let (stage, flag) = if matches!(choice, Choice::Current) {
                    (2, "--ours")
                } else {
                    (3, "--theirs")
                };
                if !conflict.stages.iter().any(|entry| entry.stage == stage) {
                    let remove = run_in(&self.worktree, &["--literal-pathspecs", "rm", "-f", "--", path])?;
                    if !remove.status.success() {
                        return Err(IntegrationError::Git(GitError::Failed {
                            command: "rm".into(),
                            status: remove.status.code(),
                            stderr: String::from_utf8_lossy(&remove.stderr).into_owned(),
                        }));
                    }
                    return self.conflicts();
                }
                let checkout = run_in(&self.worktree, &["--literal-pathspecs", "checkout", flag, "--", path])?;
                if !checkout.status.success() {
                    return Err(IntegrationError::Invalid(format!(
                        "`{path}` is not a conflicted path, or Git could not take it: {}",
                        String::from_utf8_lossy(&checkout.stderr).trim()
                    )));
                }
            }
            Choice::Third(bytes) => {
                if let Some(parent) = destination.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|error| IntegrationError::Io(error.to_string()))?;
                }
                std::fs::write(&destination, bytes).map_err(|error| {
                    IntegrationError::Io(format!(
                        "could not write `{}`: {error}",
                        destination.display()
                    ))
                })?;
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
        self.conflicts()
    }

    /// Freeze the resolved tree and record a two-parent candidate commit under a private ref.
    pub fn finish(&mut self, message: &str) -> Result<Candidate, IntegrationError> {
        self.finish_review(None, message)
    }

    /// Freeze a delivery review for one particular item. A generic candidate cannot be delivered.
    pub fn finish_review(&mut self, item: Option<&str>, message: &str) -> Result<Candidate, IntegrationError> {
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
        let tree = run_text(&self.worktree, &["write-tree"])?;
        if let Some(item) = item {
            let definition = format::Item::path(item);
            let bytes = self.git.blob(&tree, &definition)?
                .ok_or_else(|| IntegrationError::Invalid("the candidate does not contain the work item being reviewed".into()))?;
            let parsed = format::parse_item(&bytes).map_err(|error| IntegrationError::Invalid(error.to_string()))?;
            if parsed.id != item {
                return Err(IntegrationError::Invalid("the candidate definition has a different work item id".into()));
            }
        }
        let mut parents = vec![self.target_tip.clone()];
        if self.base != self.source_tip {
            parents.push(self.source_tip.clone());
        }
        let commit = self.git.commit_object(&tree, &parents, message)?;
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
        let path = self.git.private("reviews")?.join(format!("{review}.json"));
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(path)
            .map_err(|error| IntegrationError::Io(error.to_string()))?;
        file.write_all(&bytes).and_then(|()| file.sync_all())
            .map_err(|error| IntegrationError::Io(error.to_string()))?;
        self.git.update_ref(&super::git::RefUpdate {
            name: candidate_ref,
            new: commit.clone(),
            old: "0".repeat(40),
        })?;
        self.finished = true;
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
        self.close()?;
        Ok(())
    }

    fn close(&mut self) -> Result<(), IntegrationError> {
        if !self.finished {
            let _ = run_in(&self.worktree, &["merge", "--abort"]);
        }
        let removal = self.git.worktree_remove(&self.worktree);
        self.lock.take();
        removal?;
        Ok(())
    }
}

impl Drop for Integration {
    fn drop(&mut self) {
        if self.worktree.exists() {
            let _ = run_in(&self.worktree, &["merge", "--abort"]);
            let _ = self.git.worktree_remove(&self.worktree);
        }
        self.lock.take();
        let _ = self.git.output(&["worktree", "prune"]);
    }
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
    std::process::Command::new("git")
        .current_dir(directory)
        .args(["-c", "core.quotepath=false", "--no-pager"])
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|error| IntegrationError::Io(format!("could not run `git`: {error}")))
}

fn run_text(directory: &Path, args: &[&str]) -> Result<String, IntegrationError> {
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
