//! Explicit exchange of named branches over a standard Git remote.

use std::fmt;
use std::path::Path;

use super::actor::Actor;
use super::git::{Git, GitError};

/// Why transport failed.
#[derive(Debug)]
pub enum TransportError {
    Git(GitError),
    /// A refspec is not explicit or would force another person's work away.
    Invalid(String),
    Io(String),
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Git(error) => write!(f, "{error}"),
            Self::Invalid(message) => write!(f, "{message}"),
            Self::Io(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for TransportError {}

impl From<GitError> for TransportError {
    fn from(error: GitError) -> Self {
        Self::Git(error)
    }
}

/// What to exchange.
#[derive(Clone, Debug, PartialEq)]
pub struct Publish {
    pub remote: String,
    /// Explicit `source:destination` pairs, never a bare branch or a leading `+`.
    pub refspecs: Vec<String>,
    /// Preview only; the remote is not changed.
    pub dry_run: bool,
}

/// What the remote accepted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PublishReport {
    pub pushed: Vec<String>,
    pub rejected: Vec<String>,
    pub messages: Vec<String>,
    pub dry_run: bool,
    pub local_commits_remain: bool,
}

/// Fetch the named Work Items namespaces into the remote-tracking namespace.
pub fn fetch(root: &Path, remote: &str) -> Result<Vec<String>, TransportError> {
    if remote.is_empty() || remote.starts_with('-') {
        return Err(TransportError::Invalid("a remote name is required".into()));
    }
    let git = Git::open(root)?;
    let source = format!("+refs/heads/task/*:refs/remotes/{remote}/task/*");
    let output = git.output(&[
        "fetch",
        "--prune",
        remote,
        &source,
        &format!("+refs/heads/work/*:refs/remotes/{remote}/work/*"),
    ])?;
    if !output.status.success() {
        return Err(TransportError::Git(GitError::Failed {
            command: "fetch".into(),
            status: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }));
    }
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    Ok(text.lines().map(str::to_string).collect())
}

/// Push the selected refspecs without force. A rejection leaves the local commits intact.
pub fn publish(root: &Path, actor: &Actor, spec: &Publish) -> Result<PublishReport, TransportError> {
    super::policy::authorize(actor, &super::policy::Change::Publish)
        .map_err(|refusal| TransportError::Invalid(refusal.to_string()))?;
    if spec.remote.is_empty() || spec.remote.starts_with('-') {
        return Err(TransportError::Invalid("a remote name is required".into()));
    }
    if spec.refspecs.is_empty() {
        return Err(TransportError::Invalid(
            "select at least one explicit source:destination refspec".into(),
        ));
    }
    for refspec in &spec.refspecs {
        if refspec.starts_with('+')
            || refspec.starts_with('-')
            || refspec.contains(' ')
            || !refspec.contains(':')
        {
            return Err(TransportError::Invalid(format!(
                "`{refspec}` is not an explicit non-forcing source:destination refspec"
            )));
        }
    }
    let git = Git::open(root)?;
    let mut args: Vec<&str> = vec!["push", "--porcelain", "--no-force"];
    if spec.dry_run {
        args.push("--dry-run");
    }
    args.push(&spec.remote);
    args.extend(spec.refspecs.iter().map(String::as_str));
    let output = git.output(&args)?;
    let mut report = PublishReport {
        dry_run: spec.dry_run,
        local_commits_remain: true,
        ..Default::default()
    };
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        if line.starts_with("Done") || line.starts_with("To ") || line.trim().is_empty() {
            continue;
        }
        if line.starts_with('!') {
            report.rejected.push(line.to_string());
        } else {
            report.pushed.push(line.to_string());
        }
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if !stderr.is_empty() {
        report.messages.push(stderr);
    }
    if !output.status.success() && report.rejected.is_empty() {
        return Err(TransportError::Git(GitError::Failed {
            command: "push".into(),
            status: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }));
    }
    Ok(report)
}

/// The refspecs a release would publish for the named refs, with a preview string for the user.
pub fn release_refspecs(task_refs: &[(String, String)]) -> Vec<String> {
    task_refs
        .iter()
        .map(|(name, _)| format!("{name}:{name}"))
        .collect()
}

/// Whether a local branch is fully reachable from the remote-tracking ref.
pub fn remote_has(root: &Path, commit: &str, tracking: &str) -> Result<bool, TransportError> {
    let git = Git::open(root)?;
    let output = git.output(&["merge-base", "--is-ancestor", commit, tracking])?;
    Ok(output.status.success())
}
