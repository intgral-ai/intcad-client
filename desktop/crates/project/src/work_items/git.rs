//! The installed Git CLI, invoked with argument arrays and a fixed working directory.
//!
//! Work Items deliberately uses the host's Git rather than a library: the same refs, worktrees,
//! conflict stages, credentials and policy apply to external tools. Every call here is explicit:
//! no shell, no project hooks, and only the commands this module names.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::git_history_process::{bounded_ref_transaction, capture_history_output, capture_history_output_stdin};

/// A Git command that did not succeed, or Git that is not installed.
#[derive(Debug)]
pub enum GitError {
    /// No `git` executable was found, or it could not run.
    Unavailable(String),
    /// Git can run, but is below the required floor.
    TooOld { found: Version, required: Version },
    /// The probe did not report a usable version. Its diagnostic is kept for support.
    VersionUnknown(String),
    /// A command returned a non-zero status.
    Failed {
        command: String,
        status: Option<i32>,
        stderr: String,
    },
    /// A command failed because another process holds Git's index or HEAD lock.
    Busy {
        command: String,
        status: Option<i32>,
        stderr: String,
    },
    /// Git has no author or committer identity to create a commit.
    Identity(String),
    /// The checkout has saved changes that are not recorded; a write admission refused before
    /// anything was written. Record now can record them.
    UnrecordedChanges(String),
    /// The checkout has changes IntCAD did not make or cannot record from here.
    OtherChanges(String),
    /// The checkout is in an unfinished merge, rebase or conflict state from outside IntCAD.
    UnfinishedChanges(String),
    /// An earlier Work Items operation left a journal that needs recovery.
    InterruptedAction(String),
    /// Admission could not check the project, before starting a write.
    CheckoutRead(String),
    /// The repository does not have the shape Work Items requires.
    Repository(String),
    /// The requested path is not inside this repository.
    OutsideRepository(String),
    /// The panel's read-only history budget was exhausted.
    ReadLimited,
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(message) => {
                write!(f, "{message}; install Git to use versioned Work Items")
            }
            Self::TooOld { found, required } => {
                write!(f, "Work Items needs Git {required} or later; this computer has Git {found}")
            }
            Self::VersionUnknown(message) => write!(f, "{message}"),
            Self::Failed {
                command,
                status,
                stderr,
            }
            | Self::Busy {
                command,
                status,
                stderr,
            } => {
                let code = status
                    .map(|code| code.to_string())
                    .unwrap_or_else(|| "signal".into());
                if stderr.trim().is_empty() {
                    write!(f, "`git {command}` failed ({code})")
                } else {
                    write!(f, "`git {command}` failed ({code}): {}", stderr.trim())
                }
            }
            Self::Identity(message) => write!(f, "Git has no author identity: {message}"),
            Self::UnrecordedChanges(message)
            | Self::OtherChanges(message)
            | Self::UnfinishedChanges(message)
            | Self::InterruptedAction(message)
            | Self::CheckoutRead(message) => write!(f, "{message}"),
            Self::Repository(message) | Self::OutsideRepository(message) => write!(f, "{message}"),
            Self::ReadLimited => write!(f, "reading the project history took too long; try again"),
        }
    }
}

impl std::error::Error for GitError {}

impl GitError {
    /// Whether Git refused only because the repository has no author identity. This is the one
    /// classifier the host uses; the message is never inspected.
    pub fn is_identity(&self) -> bool {
        matches!(self, Self::Identity(_))
    }
}

/// A version triple from `git version`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

/// The oldest Git every Work Items entry point accepts. `git config --show-scope` (Git 2.26)
/// decides the floor; narrower definition transactions keep their own stricter check.
pub const WORK_ITEMS_GIT: Version = Version(2, 26, 0);

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// Refuse a Git older than the Work Items floor with the exact version the computer has.
pub(super) fn require_version(version: Version) -> Result<Version, GitError> {
    if version < WORK_ITEMS_GIT {
        return Err(GitError::TooOld { found: version, required: WORK_ITEMS_GIT });
    }
    Ok(version)
}

/// One status entry: the two porcelain letters and the path, with both paths when renamed.
#[derive(Clone, Debug, PartialEq)]
pub struct StatusEntry {
    pub code: String,
    pub path: String,
    pub original: Option<String>,
}

/// A ref update with its expectation. `old` of 40 zeroes means "must be absent".
#[derive(Clone, Debug)]
pub struct RefUpdate {
    pub name: String,
    pub new: String,
    pub old: String,
}

/// Once we attempt to send `commit`, even a failed write, missing response or
/// abnormal child exit cannot prove that publication did not happen.
#[derive(Debug)]
pub(super) enum DefinitionRefError {
    BeforeCommit(GitError),
    PossiblyCommitted(GitError),
}

/// An open project repository. `index` is an override used by tree-only operations.
#[derive(Clone, Debug)]
pub struct Git {
    root: PathBuf,
    toplevel: PathBuf,
    git_dir: PathBuf,
    version: Version,
    index: Option<PathBuf>,
    exact_local_objects: bool,
    inbox_read: bool,
    strict_refs: bool,
    history_budget: Option<Arc<Mutex<HistoryBudget>>>,
    /// The window write scope this handle was opened in. It travels with clones and across
    /// threads; the shared record boundary refuses a stale token.
    window_write: Option<u64>,
    facts: RepoFacts,
}

/// Repository facts that cannot change during one operation: static hostile content is the
/// threat, while concurrent same-user processes that rewrite config, replace the repository or
/// toggle shallow/promisor state are out of scope. A `Git` handle is created per operation and
/// cloned into that operation's reads, so the cache never outlives the work it describes.
#[derive(Clone, Debug, Default)]
struct RepoFacts {
    common_dir: Arc<Mutex<Option<PathBuf>>>,
    partial_clone: Arc<Mutex<Option<bool>>>,
    shallow: Arc<Mutex<Option<bool>>>,
    configs: Arc<Mutex<std::collections::BTreeMap<String, Vec<ConfigEntry>>>>,
    /// A host test can prove that this exact handle, not only the split bounded-read handle
    /// beside it, had its cache cleared under the writer lock.
    #[cfg(any(test, feature = "test-support"))]
    clears: Arc<std::sync::atomic::AtomicUsize>,
}

/// Bounds apply to verification as well as traversal, including probes of malformed events.
/// Each scan has a best-effort 30 s I/O deadline, 129 commands, 16 MiB total stdout/stderr,
/// and at most 1 MiB captured per command. The final ref probe alone keeps a 1 s deadline, so a
/// limited scan can still report a ref race. The command cap is the measured 43-command goal
/// review ×3; the wall clock is that count × 200 ms × 3 (25.8 s, rounded up to 30 s), the
/// measured Windows spawn cost. Long scans get their whole remaining deadline per command: the
/// earlier 1 s per-command cap aborted a review after 12.6 s while its total budget had 32 s
/// left.
#[derive(Debug)]
struct HistoryBudget {
    until: Instant,
    commands: usize,
    bytes: usize,
    /// At most this long for one command. Long off-thread scans use their whole remaining
    /// deadline: a single slow `git.exe` start must not abort an operation that still has time.
    command_time: Duration,
    /// Unit tests: a simulated per-command cost, so a small real repository can prove the
    /// wall-clock budget at the measured Windows spawn rate without sleeping for it.
    #[cfg(any(test, feature = "test-support"))]
    simulated: Duration,
}

const HISTORY_COMMAND_BYTES: usize = 1024 * 1024;
const HISTORY_COMMAND_TIME: Duration = Duration::from_secs(1);

fn new_history_budget(until: Instant, commands: usize, command_time: Duration) -> Arc<Mutex<HistoryBudget>> {
    let budget = Arc::new(Mutex::new(HistoryBudget {
        until,
        commands,
        bytes: 16 * HISTORY_COMMAND_BYTES,
        command_time,
        #[cfg(any(test, feature = "test-support"))]
        simulated: Duration::ZERO,
    }));
    #[cfg(any(test, feature = "test-support"))]
    TEST_BUDGETS.with(|budgets| budgets.borrow_mut().push(Arc::downgrade(&budget)));
    budget
}

// Read budgets still alive on this thread. Host tests can spend one, as a long Windows write in
// the middle of a page would, without waiting for its deadline.
#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static TEST_BUDGETS: std::cell::RefCell<Vec<std::sync::Weak<Mutex<HistoryBudget>>>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Host tests: put every live read budget past its deadline. A budget created after this call
/// keeps its own, so a test can prove a page starts its reads over after a write.
#[cfg(any(test, feature = "test-support"))]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn test_expire_history_budgets() {
    let past = Instant::now()
        .checked_sub(Duration::from_secs(1))
        .unwrap_or_else(Instant::now);
    TEST_BUDGETS.with(|budgets| {
        budgets.borrow_mut().retain(|budget| {
            let Some(budget) = budget.upgrade() else {
                return false;
            };
            if let Ok(mut budget) = budget.lock() {
                budget.until = past;
            }
            true
        });
    });
}

/// One command charged to an already-created allowance, shared by startup probes and later reads.
fn budget_output<S: AsRef<OsStr>>(
    budget: &Arc<Mutex<HistoryBudget>>, directory: &Path, args: &[S],
) -> Result<Output, GitError> {
    let mut budget = budget.lock().map_err(|_| GitError::ReadLimited)?;
    budget.commands = budget.commands.checked_sub(1).ok_or(GitError::ReadLimited)?;
    #[cfg(any(test, feature = "test-support"))]
    {
        let cost = test_spawn_cost();
        if !cost.is_zero() {
            budget.simulated += cost;
            if Instant::now() + budget.simulated >= budget.until {
                return Err(GitError::ReadLimited);
            }
        }
    }
    let cap = budget.bytes.min(HISTORY_COMMAND_BYTES);
    let until = budget.until.min(Instant::now() + budget.command_time);
    note_budgeted_spawn();
    let output = bounded_history_output(directory, args, cap, until)?;
    budget.bytes -= output.stdout.len() + output.stderr.len();
    Ok(output)
}

/// A bounded startup path probe, trimmed and canonicalized.
fn bounded_text_path<S: AsRef<OsStr>>(
    budget: &Arc<Mutex<HistoryBudget>>, directory: &Path, args: &[S],
) -> Result<PathBuf, GitError> {
    let output = budget_output(budget, directory, args)?;
    if !output.status.success() {
        return Err(git_failed(display_command(args), &output));
    }
    canonical(Path::new(String::from_utf8_lossy(&output.stdout).trim()))
}


// Tests count every Git spawn and can charge a simulated spawn cost, matching the measured
// 95–207 ms of a Windows `git.exe` start. Thread-local so parallel tests do not see each
// other's fake clock.
#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static TEST_SPAWNS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static TEST_SPAWN_COST_MS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(any(test, feature = "test-support"))]
fn note_spawn() {
    TEST_SPAWNS.with(|count| count.set(count.get() + 1));
}
#[cfg(not(any(test, feature = "test-support")))]
fn note_spawn() {}

#[cfg(any(test, feature = "test-support"))]
#[cfg_attr(not(test), allow(dead_code))]
pub fn reset_test_spawn_count() {
    TEST_SPAWNS.with(|count| count.set(0));
}
#[cfg(any(test, feature = "test-support"))]
#[cfg_attr(not(test), allow(dead_code))]
pub fn test_spawn_count() -> usize {
    TEST_SPAWNS.with(std::cell::Cell::get)
}

// Spawns charged to a `bounded_reads`/`bounded_history` budget. A test can prove that every
// command in a scan used the one bounded handle.
#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static TEST_BUDGETED_SPAWNS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
#[cfg(any(test, feature = "test-support"))]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn reset_test_budgeted_spawn_count() {
    TEST_BUDGETED_SPAWNS.with(|count| count.set(0));
}
#[cfg(any(test, feature = "test-support"))]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn test_budgeted_spawn_count() -> usize {
    TEST_BUDGETED_SPAWNS.with(std::cell::Cell::get)
}
#[cfg(any(test, feature = "test-support"))]
fn note_budgeted_spawn() {
    TEST_BUDGETED_SPAWNS.with(|count| count.set(count.get() + 1));
}
#[cfg(not(any(test, feature = "test-support")))]
fn note_budgeted_spawn() {}

// Repository-fact cache clears. A test can prove the handle that publishes had its cache
// cleared, not only a split bounded-read handle.
#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static TEST_FACT_CLEARS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
#[cfg(any(test, feature = "test-support"))]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn reset_test_fact_clear_count() {
    TEST_FACT_CLEARS.with(|count| count.set(0));
}
#[cfg(any(test, feature = "test-support"))]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn test_fact_clear_count() -> usize {
    TEST_FACT_CLEARS.with(std::cell::Cell::get)
}
#[cfg(any(test, feature = "test-support"))]
pub fn set_test_spawn_cost(cost: Duration) {
    TEST_SPAWN_COST_MS.with(|ms| ms.set(cost.as_millis() as u64));
}
#[cfg(any(test, feature = "test-support"))]
fn test_spawn_cost() -> Duration {
    Duration::from_millis(TEST_SPAWN_COST_MS.with(std::cell::Cell::get))
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static TEST_FACTS_DISABLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
#[cfg(any(test, feature = "test-support"))]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn set_test_facts_disabled(disabled: bool) {
    TEST_FACTS_DISABLED.with(|value| value.set(disabled));
}
#[cfg(any(test, feature = "test-support"))]
fn test_facts_disabled() -> bool {
    TEST_FACTS_DISABLED.with(std::cell::Cell::get)
}
#[cfg(not(any(test, feature = "test-support")))]
fn test_facts_disabled() -> bool { false }

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Host tests: make every blob read report a typed failed Git command.
    static TEST_FAIL_BLOBS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Host tests: pass this many partial-clone probes, then report a failed Git command.
    static TEST_FAIL_PARTIAL_CLONE_AFTER: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    /// Host tests: pass this many runs of one Git subcommand, then report a failed command.
    static TEST_FAIL_COMMAND_AFTER: std::cell::RefCell<Option<(String, usize)>> = const { std::cell::RefCell::new(None) };
}
#[cfg(any(test, feature = "test-support"))]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn set_test_fail_blobs(fail: bool) {
    TEST_FAIL_BLOBS.with(|value| value.set(fail));
}
#[cfg(any(test, feature = "test-support"))]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn set_test_fail_partial_clone_after(passes: usize) {
    TEST_FAIL_PARTIAL_CLONE_AFTER.with(|value| value.set(Some(passes)));
}
#[cfg(any(test, feature = "test-support"))]
#[cfg_attr(not(test), allow(dead_code))]
pub fn set_test_fail_command_after(command: &str, passes: usize) {
    TEST_FAIL_COMMAND_AFTER.with(|value| *value.borrow_mut() = Some((command.to_owned(), passes)));
}
#[cfg(any(test, feature = "test-support"))]
fn take_test_blob_failure() -> Option<GitError> {
    TEST_FAIL_BLOBS.with(|fail| fail.get()).then(|| injected_read_failure("cat-file blob"))
}
#[cfg(any(test, feature = "test-support"))]
fn take_test_partial_clone_failure() -> Option<GitError> {
    TEST_FAIL_PARTIAL_CLONE_AFTER.with(|remaining| match remaining.get() {
        Some(0) => {
            remaining.set(None);
            Some(injected_read_failure("config --get extensions.partialclone"))
        }
        Some(passes) => {
            remaining.set(Some(passes - 1));
            None
        }
        None => None,
    })
}
#[cfg(any(test, feature = "test-support"))]
fn take_test_command_failure<S: AsRef<OsStr>>(args: &[S]) -> Option<GitError> {
    let matches = |name: &str| args.iter().any(|arg| arg.as_ref() == OsStr::new(name));
    TEST_FAIL_COMMAND_AFTER.with(|failure| {
        let mut failure = failure.borrow_mut();
        let (command, passes) = failure.as_mut()?;
        if !matches(command.as_str()) {
            return None;
        }
        if *passes == 0 {
            let command = command.clone();
            *failure = None;
            return Some(injected_read_failure(&format!("read {command}")));
        }
        *passes -= 1;
        None
    })
}
#[cfg(any(test, feature = "test-support"))]
fn injected_read_failure(command: &str) -> GitError {
    GitError::Failed {
        command: command.into(),
        status: Some(128),
        stderr: "injected read failure".into(),
    }
}

/// Configuration that makes a repository untrusted for Work Items writes. It can run a program
/// or rewrite content, and any scope the repository controls (`local`, `worktree`, or a scope we
/// do not recognize) is refused.
pub(super) const UNSAFE_WRITE_CONFIG: &str = r"^(filter\..*|merge\..*|core\.hooksPath)$";

/// Configuration that can run a program while Work Items inspects or writes a checkout.
pub(super) const UNSAFE_CHECKOUT_CONFIG: &str =
    r"^(filter\..*\.(clean|smudge|process)|core\.fsmonitor)$";

/// Configuration that can run a program inside a scratch comparison checkout.
pub(super) const UNSAFE_SCRATCH_CONFIG: &str =
    r"^(filter\..*\.(clean|smudge|process)|merge\..*\.driver|core\.fsmonitor)$";

impl Git {
    /// Apply one outer allowance to the read-only commands of a window request.
    pub(crate) fn with_window_evidence<T>(run: impl FnOnce() -> T) -> T {
        let until = Instant::now() + Duration::from_secs(60);
        let previous = WINDOW_EVIDENCE.replace(Some(new_history_budget(until, 2048, Duration::from_secs(60))));
        struct Restore(Option<Arc<Mutex<HistoryBudget>>>);
        impl Drop for Restore {
            fn drop(&mut self) {
                WINDOW_EVIDENCE.replace(self.0.take());
            }
        }
        let _restore = Restore(previous);
        run()
    }

    /// Open an existing repository whose root is exactly `root`. A design inside a larger
    /// repository is ambiguous for a project and is refused.
    pub fn open(root: &Path) -> Result<Self, GitError> {
        Self::open_with_version(root, require_version(version()?)?)
    }

    /// Open a repository after the caller checked the installed version for this operation.
    pub(super) fn open_with_version(root: &Path, version: Version) -> Result<Self, GitError> {
        let root = canonical(root)?;
        let toplevel = canonical(Path::new(
            String::from_utf8_lossy(
                &run_checked(&root, &["rev-parse", "--show-toplevel"], None)?.stdout,
            )
            .trim(),
        ))?;
        if toplevel != root {
            return Err(GitError::Repository(format!(
                "`{}` is not the root of its Git repository (`{}` is); create the project at the repository root or use a separate repository",
                root.display(),
                toplevel.display()
            )));
        }
        let git_dir = canonical(Path::new(
            String::from_utf8_lossy(
                &run_checked(&root, &["rev-parse", "--absolute-git-dir"], None)?.stdout,
            )
            .trim(),
        ))?;
        Ok(Self {
            root,
            toplevel,
            git_dir,
            version,
            index: None,
            exact_local_objects: false,
            inbox_read: WINDOW_EVIDENCE.with(|budget| budget.borrow().is_some()),
            strict_refs: false,
            history_budget: None,
            window_write: super::action::current_window_write(),
            facts: RepoFacts::default(),
        })
    }

    /// Open a project with one bounded allowance covering version discovery and both root
    /// probes, so a hung startup cannot outlive the background read budget.
    pub fn open_bounded(root: &Path, until: Instant, commands: usize) -> Result<Self, GitError> {
        let root = canonical(root)?;
        let budget = new_history_budget(until, commands, until.saturating_duration_since(Instant::now()));
        let version_output = budget_output(&budget, &root, &["version"])?;
        let version = require_version(version_from_output(&version_output)?)?;
        let toplevel = bounded_text_path(&budget, &root, &["rev-parse", "--show-toplevel"])?;
        if toplevel != root {
            return Err(GitError::Repository(format!(
                "`{}` is not the root of its Git repository (`{}` is); create the project at the repository root or use a separate repository",
                root.display(),
                toplevel.display()
            )));
        }
        let git_dir = bounded_text_path(&budget, &root, &["rev-parse", "--absolute-git-dir"])?;
        Ok(Self {
            root,
            toplevel,
            git_dir,
            version,
            index: None,
            exact_local_objects: true,
            inbox_read: WINDOW_EVIDENCE.with(|budget| budget.borrow().is_some()),
            strict_refs: false,
            history_budget: Some(budget),
            window_write: super::action::current_window_write(),
            facts: RepoFacts::default(),
        })
    }

    /// The symbolic `HEAD` of this exact checkout, with no parent-repository discovery and one
    /// command under a one-second deadline. `Ok(None)` is a detached or unborn checkout; any read
    /// failure is an error, never “unrelated”.
    pub fn checkout_symbolic_ref(root: &Path) -> Result<Option<String>, GitError> {
        let root = canonical(root)?;
        let metadata = std::fs::symlink_metadata(root.join(".git")).map_err(|_| {
            GitError::Repository(format!("no Git directory at `{}`", root.display()))
        })?;
        if !metadata.is_dir() && !metadata.is_file() {
            return Err(GitError::Repository(format!("`{}` has no usable Git directory", root.display())));
        }
        let mut command = git_command(&root, None, true)?;
        command.args(["symbolic-ref", "--quiet", "HEAD"]);
        let output = capture_history_output(
            &mut command, HISTORY_COMMAND_BYTES, Instant::now() + HISTORY_COMMAND_TIME,
        )?;
        match output.status.code() {
            Some(0) => Ok(Some(String::from_utf8_lossy(&output.stdout).trim_end().to_string())),
            Some(1) => Ok(None),
            _ => Err(git_failed("symbolic-ref", &output)),
        }
    }

    /// Capture a local definition for an approval without starting a transport.
    pub(super) fn approval_blob(root: &Path, object: &str) -> Result<Vec<u8>, GitError> {
        let root = canonical(root)?;
        let metadata = std::fs::symlink_metadata(root.join(".git"))
            .map_err(|error| GitError::Repository(error.to_string()))?;
        if !metadata.is_dir() && !metadata.is_file() {
            return Err(GitError::Repository("the project checkout is unavailable".into()));
        }
        let output = bounded_history_output(
            &root, &["cat-file", "blob", object], HISTORY_COMMAND_BYTES, Instant::now() + HISTORY_COMMAND_TIME,
        )?;
        if !output.status.success() || !output.stderr.is_empty() {
            return Err(git_failed("read approval definition", &output));
        }
        Ok(output.stdout)
    }

    /// The root Work Items treats as the project.
    pub fn root(&self) -> &Path {
        &self.root
    }
    /// The absolute Git directory; private Work Items state lives here.
    pub fn git_dir(&self) -> &Path {
        &self.git_dir
    }

    /// The repository's shared Git directory. Linked worktrees have their own `git_dir` for the
    /// index and HEAD but share this one; the writer lock lives here so two worktrees cannot
    /// write at once. Journals and other per-worktree state stay under [`Git::private`].
    pub(crate) fn common_dir(&self) -> Result<PathBuf, GitError> {
        if !test_facts_disabled() && let Some(path) = self.facts.common_dir.lock()
            .map_err(|_| GitError::Repository("the repository facts cache is unavailable".into()))?
            .clone()
        {
            return Ok(path);
        }
        let text = self.text(&["rev-parse", "--git-common-dir"])?;
        let path = Path::new(text.trim());
        let path = if path.is_absolute() { path.to_path_buf() } else { self.root.join(path) };
        let path = canonical(&path)?;
        if !test_facts_disabled() {
            *self.facts.common_dir.lock()
                .map_err(|_| GitError::Repository("the repository facts cache is unavailable".into()))? = Some(path.clone());
        }
        Ok(path)
    }
    /// The installed Git version.
    pub fn version(&self) -> Version {
        self.version
    }
    /// The work-tree root Git reports (equal to `root` for an open project).
    pub fn toplevel(&self) -> &Path {
        &self.toplevel
    }

    /// Whether the repository has at least one commit.
    pub fn has_head(&self) -> Result<bool, GitError> {
        let output = self.output(&["rev-parse", "--verify", "--quiet", "HEAD"])?;
        Ok(output.status.success())
    }

    /// Resolve a revision to an object id.
    pub fn resolve(&self, revision: &str) -> Result<String, GitError> {
        self.text(&["rev-parse", "--verify", revision])
    }

    /// The commit id of the current branch, refusing a detached or unborn HEAD.
    pub fn branch_tip(&self) -> Result<(String, String), GitError> {
        let branch = self.branch()?;
        let tip = self.resolve(&format!("refs/heads/{branch}"))?;
        Ok((branch, tip))
    }

    /// The checked-out branch name, refusing a detached HEAD.
    pub fn branch(&self) -> Result<String, GitError> {
        let output = self.output(&["symbolic-ref", "--quiet", "--short", "HEAD"])?;
        if !output.status.success() {
            return Err(GitError::Repository(
                "the work tree has a detached HEAD; check out a branch before recording work"
                    .into(),
            ));
        }
        let branch = String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_string();
        if branch.is_empty() {
            Err(GitError::Repository(
                "the work tree has a detached HEAD; check out a branch before recording work"
                    .into(),
            ))
        } else {
            Ok(branch)
        }
    }

    /// Run a command and return its trimmed standard output; a non-zero status is an error.
    pub fn text<S: AsRef<OsStr>>(&self, args: &[S]) -> Result<String, GitError> {
        // A configuration command can change the repository facts this handle cached. This
        // app's own writes are visible immediately; another process is outside the threat model.
        if args.first().is_some_and(|arg| arg.as_ref() == OsStr::new("config"))
            && let Ok(mut configs) = self.facts.configs.lock()
        {
            configs.clear();
        }
        let output = self.output(args)?;
        if !output.status.success() || (self.inbox_read && !output.stderr.is_empty()) {
            return Err(git_failed(display_command(args), &output));
        }
        if self.inbox_read {
            return std::str::from_utf8(&output.stdout).map(|text| text.trim_end().to_owned())
                .map_err(|_| GitError::Repository("could not decode the complete Git evidence".into()));
        }
        Ok(String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_string())
    }

    /// Run a command and return its complete output without judging the status.
    pub fn output<S: AsRef<OsStr>>(&self, args: &[S]) -> Result<Output, GitError> {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(error) = take_test_command_failure(args) {
            return Err(error);
        }
        if let Some(budget) = &self.history_budget {
            let mut budget = budget.lock().map_err(|_| GitError::ReadLimited)?;
            budget.commands = budget.commands.checked_sub(1).ok_or(GitError::ReadLimited)?;
            #[cfg(any(test, feature = "test-support"))]
            {
                let cost = test_spawn_cost();
                if !cost.is_zero() {
                    budget.simulated += cost;
                    if Instant::now() + budget.simulated >= budget.until {
                        return Err(GitError::ReadLimited);
                    }
                }
            }
            let cap = budget.bytes.min(HISTORY_COMMAND_BYTES);
            let until = budget.until.min(Instant::now() + budget.command_time);
            note_budgeted_spawn();
            let output = bounded_history_output(&self.toplevel, args, cap, until)?;
            budget.bytes -= output.stdout.len() + output.stderr.len();
            return Ok(output);
        }
        run_git_with(&self.toplevel, args, None, self.index.as_deref(), self.exact_local_objects)
    }

    /// Run a command with bytes on standard input.
    pub fn output_stdin<S: AsRef<OsStr>>(
        &self,
        args: &[S],
        input: &[u8],
    ) -> Result<Output, GitError> {
        if let Some(budget) = &self.history_budget {
            let mut budget = budget.lock().map_err(|_| GitError::ReadLimited)?;
            budget.commands = budget.commands.checked_sub(1).ok_or(GitError::ReadLimited)?;
            #[cfg(any(test, feature = "test-support"))]
            {
                let cost = test_spawn_cost();
                if !cost.is_zero() {
                    budget.simulated += cost;
                    if Instant::now() + budget.simulated >= budget.until {
                        return Err(GitError::ReadLimited);
                    }
                }
            }
            if input.len() > budget.bytes {
                return Err(GitError::ReadLimited);
            }
            let cap = budget.bytes.min(HISTORY_COMMAND_BYTES);
            let until = budget.until.min(Instant::now() + budget.command_time);
            note_budgeted_spawn();
            let output = bounded_history_output_stdin(&self.toplevel, args, input, cap, until)?;
            budget.bytes = budget.bytes.saturating_sub(input.len() + output.stdout.len() + output.stderr.len());
            return Ok(output);
        }
        run_git_with(&self.toplevel, args, Some(input), self.index.as_deref(), self.exact_local_objects)
    }

    /// Drop every cached repository fact. Called when the writer lock is acquired, so no fact
    /// cached before a writer-lock release can be reused after it.
    pub(crate) fn clear_facts(&self) {
        #[cfg(any(test, feature = "test-support"))]
        TEST_FACT_CLEARS.with(|count| count.set(count.get() + 1));
        #[cfg(any(test, feature = "test-support"))]
        self.facts.clears.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut common) = self.facts.common_dir.lock() { *common = None; }
        if let Ok(mut partial) = self.facts.partial_clone.lock() { *partial = None; }
        if let Ok(mut shallow) = self.facts.shallow.lock() { *shallow = None; }
        if let Ok(mut configs) = self.facts.configs.lock() { configs.clear(); }
    }

    /// How many times this handle's own repository-fact cache was cleared, for host tests.
    #[cfg(any(test, feature = "test-support"))]
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn test_clear_count(&self) -> usize {
        self.facts.clears.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The window write scope this handle was opened in, if any.
    pub(crate) fn window_write(&self) -> Option<u64> {
        self.window_write
    }

    /// A handle for one operation, with fresh repository-fact caches. Jobs capture this at
    /// admission; facts then cannot go stale across operations that reuse the store's handle.
    pub(crate) fn operation(&self) -> Self {
        let mut git = self.clone();
        git.facts = RepoFacts::default();
        git.history_budget = None;
        git
    }

    /// Read exact Git objects without replacement refs or lazy network fetches.
    pub(crate) fn exact_local_objects(mut self) -> Self {
        self.exact_local_objects = true;
        self
    }

    /// Opt in to the inbox projection's incomplete-read policy on this handle only.
    pub fn for_inbox_read(mut self) -> Self {
        self.inbox_read = true;
        self
    }

    pub(super) fn is_inbox_read(&self) -> bool {
        self.inbox_read
    }

    pub(super) fn with_strict_refs(mut self) -> Self {
        self.strict_refs = true;
        self
    }

    pub(super) fn bounded_history(&self, final_probe: bool) -> Self {
        let now = Instant::now();
        let until = now
            + if final_probe { HISTORY_COMMAND_TIME } else { Duration::from_secs(60) };
        self.bounded_reads_with_command_time(
            until,
            if final_probe { 1 } else { 2048 },
            until.saturating_duration_since(now),
        )
    }

    pub(super) fn bounded_reads(&self, until: Instant, commands: usize) -> Self {
        self.bounded_reads_with_command_time(until, commands, until.saturating_duration_since(Instant::now()))
    }

    /// One final, bounded owner-thread probe: a 1 s deadline and a single Git command.
    pub fn final_probe(&self) -> Self {
        self.bounded_history(true)
    }

    fn bounded_reads_with_command_time(&self, until: Instant, commands: usize, command_time: Duration) -> Self {
        let mut git = self.operation().exact_local_objects();
        git.history_budget = Some(new_history_budget(until, commands, command_time));
        git
    }

    pub(super) fn has_history_budget(&self) -> bool {
        self.history_budget.is_some()
    }

    /// Reuse the caller's read budget, or start one when entering from a writer.
    pub(super) fn evidence_reads(&self) -> Self {
        if self.has_history_budget() { self.clone() } else { self.bounded_history(false) }
    }

    /// Read a batch of exact object specifications using Git's length-framed protocol.
    /// Missing objects remain positional; a limit or invalid frame refuses the whole batch.
    pub(super) fn batch_blobs(&self, specs: &[String]) -> Result<Vec<Option<Vec<u8>>>, GitError> {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(error) = take_test_blob_failure() {
            return Err(error);
        }
        let git = self.evidence_reads();
        let invalid = || GitError::Repository("could not read the exact Git blob batch".into());
        let mut blobs = Vec::with_capacity(specs.len());
        for chunk in specs.chunks(32) {
            let mut input = String::new();
            for spec in chunk {
                if spec.is_empty() || spec.contains(['\n', '\r', '\0']) {
                    return Err(invalid());
                }
                input.push_str(spec);
                input.push('\n');
            }
            let output = git.output_stdin(&["cat-file", "--batch"], input.as_bytes())?;
            if !output.status.success() {
                return Err(git_failed("cat-file --batch", &output));
            }
            let mut rest = output.stdout.as_slice();
            for spec in chunk {
                let line = rest.iter().position(|byte| *byte == b'\n').ok_or_else(invalid)?;
                let header = std::str::from_utf8(&rest[..line]).map_err(|_| invalid())?;
                rest = &rest[line + 1..];
                if header.strip_suffix(" missing") == Some(spec.as_str()) {
                    blobs.push(None);
                    continue;
                }
                let mut fields = header.split(' ');
                let (Some(oid), Some(kind), Some(size), None) =
                    (fields.next(), fields.next(), fields.next(), fields.next())
                else { return Err(invalid()) };
                if !matches!(oid.len(), 40 | 64) || !oid.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(invalid());
                }
                let len = size.parse::<usize>().map_err(|_| invalid())?;
                if rest.get(len) != Some(&b'\n') {
                    return Err(invalid());
                }
                blobs.push((kind == "blob").then(|| rest[..len].to_vec()));
                rest = &rest[len + 1..];
            }
            if !rest.is_empty() {
                return Err(invalid());
            }
        }
        Ok(blobs)
    }

    /// Exact object types in request order, preserving missing objects.
    pub(super) fn batch_kinds(&self, objects: &[String]) -> Result<Vec<Option<String>>, GitError> {
        if objects.is_empty() {
            return Ok(Vec::new());
        }
        let invalid = || GitError::Repository("could not read the exact Git object types".into());
        let mut input = String::new();
        for oid in objects {
            if !matches!(oid.len(), 40 | 64) || !oid.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(invalid());
            }
            input.push_str(oid);
            input.push('\n');
        }
        let output = self.evidence_reads().output_stdin(
            &["cat-file", "--batch-check=%(objecttype)"], input.as_bytes(),
        )?;
        if !output.status.success() {
            return Err(git_failed("cat-file --batch-check", &output));
        }
        let text = std::str::from_utf8(&output.stdout).map_err(|_| invalid())?;
        if text.lines().count() != objects.len() {
            return Err(invalid());
        }
        objects.iter().zip(text.lines()).map(|(oid, kind)| match kind {
            "commit" | "blob" | "tree" | "tag" => Ok(Some(kind.into())),
            _ if kind.strip_suffix(" missing") == Some(oid.as_str()) => Ok(None),
            _ => Err(invalid()),
        }).collect()
    }

    /// Only real branch names, not symbolic aliases or peeled revisions. Run
    /// off-thread with a history budget; `--count` also caps picker result rows.
    pub fn direct_history_branches(&self, pattern: &str) -> Result<Vec<(String, String)>, GitError> {
        const MAX_PICKER_REFS: usize = 1024;
        debug_assert!(self.has_history_budget());
        let count = format!("--count={}", MAX_PICKER_REFS + 1);
        let output = self.output(&["for-each-ref", &count, "--format=%(refname)%00%(objectname)%00%(symref)", pattern])?;
        if !output.status.success() {
            return Err(git_failed("for-each-ref", &output));
        }
        // Git can exit 0 after omitting a broken ref. Neither partial output
        // nor a diagnostic-only result is evidence of a complete branch list.
        if !output.stderr.is_empty() {
            return Err(GitError::Repository("Git reported an incomplete local branch list".into()));
        }
        if output.stdout.is_empty() {
            return Ok(Vec::new());
        }
        let invalid = || GitError::Repository("could not decode the local Git branch list".into());
        let rows = output.stdout.strip_suffix(b"\n").ok_or_else(invalid)?;
        let mut branches = Vec::new();
        for (index, line) in rows.split(|&byte| byte == b'\n').enumerate() {
            if index == MAX_PICKER_REFS {
                return Err(GitError::ReadLimited);
            }
            let line = std::str::from_utf8(line.strip_suffix(b"\r").unwrap_or(line)).map_err(|_| invalid())?;
            let (reference, rest) = line.split_once('\0').ok_or_else(invalid)?;
            let (object, symbolic) = rest.split_once('\0').ok_or_else(invalid)?;
            if symbolic.is_empty() && reference.starts_with("refs/heads/") {
                if !matches!(object.len(), 40 | 64) || !object.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                    return Err(invalid());
                }
                branches.push((reference.to_owned(), object.to_owned()));
            }
        }
        Ok(branches)
    }

    pub(super) fn history_blob(&self, object: &str) -> Result<Vec<u8>, GitError> {
        let size = self.text(&["cat-file", "-s", object])?.parse::<u64>()
            .map_err(|_| GitError::Repository("could not read the history blob size".into()))?;
        if size > HISTORY_COMMAND_BYTES as u64 {
            return Err(GitError::ReadLimited);
        }
        let output = self.output(&["cat-file", "blob", object])?;
        if !output.status.success() || output.stdout.len() as u64 != size {
            return Err(git_failed("cat-file blob", &output));
        }
        Ok(output.stdout)
    }

    /// Older Git does not honor GIT_NO_LAZY_FETCH. Check before reading objects
    /// on a path that promises not to fetch, even on the supported Git floor.
    pub(super) fn is_partial_clone(&self) -> Result<bool, GitError> {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(error) = take_test_partial_clone_failure() {
            return Err(error);
        }
        if !test_facts_disabled() && let Some(answer) = *self.facts.partial_clone.lock()
            .map_err(|_| GitError::Repository("the repository facts cache is unavailable".into()))?
        {
            return Ok(answer);
        }
        let extension = self.output(&["config", "--get", "extensions.partialclone"])?;
        let remotes = self.output(&["config", "--bool", "--get-regexp", r"^remote\..*\.promisor$"])?;
        if !matches!(extension.status.code(), Some(0 | 1)) || !matches!(remotes.status.code(), Some(0 | 1)) {
            return Err(GitError::Repository("could not verify the repository's partial clone configuration".into()));
        }
        let answer = extension.status.success() || String::from_utf8_lossy(&remotes.stdout).lines().any(|line| line.ends_with(" true"));
        if !test_facts_disabled() {
            *self.facts.partial_clone.lock()
                .map_err(|_| GitError::Repository("the repository facts cache is unavailable".into()))? = Some(answer);
        }
        Ok(answer)
    }

    /// Whether the repository is shallow. Complete-local checks ask this more than once.
    pub(super) fn is_shallow(&self) -> Result<bool, GitError> {
        if !test_facts_disabled() && let Some(answer) = *self.facts.shallow.lock()
            .map_err(|_| GitError::Repository("the repository facts cache is unavailable".into()))?
        {
            return Ok(answer);
        }
        let answer = match self.text(&["rev-parse", "--is-shallow-repository"])?.as_str() {
            "true" => true,
            "false" => false,
            _ => return Err(GitError::Repository("could not verify whether local Git history is shallow".into())),
        };
        if !test_facts_disabled() {
            *self.facts.shallow.lock()
                .map_err(|_| GitError::Repository("the repository facts cache is unavailable".into()))? = Some(answer);
        }
        Ok(answer)
    }

    /// Refuse a repository whose local objects cannot prove complete evidence: a partial clone,
    /// a shallow repository, or a promisor pack (even if its remote setting was removed).
    pub(crate) fn require_complete_local_objects(&self) -> Result<(), GitError> {
        if self.is_partial_clone()? {
            return Err(GitError::Repository(
                "a partial clone has incomplete local objects; complete local Git evidence is required".into(),
            ));
        }
        if self.is_shallow()? {
            return Err(GitError::Repository(
                "a shallow repository has incomplete local history; complete local Git evidence is required".into(),
            ));
        }
        let packs = self.root().join(self.text(&["rev-parse", "--git-path", "objects/pack"])?);
        match std::fs::read_dir(packs) {
            Ok(entries) => {
                for (index, entry) in entries.enumerate() {
                    if index == 4096 {
                        return Err(GitError::ReadLimited);
                    }
                    let entry = entry.map_err(|_| {
                        GitError::Repository("could not inspect local Git packs".into())
                    })?;
                    if Path::new(&entry.file_name())
                        .extension()
                        .is_some_and(|extension| extension == "promisor")
                    {
                        return Err(GitError::Repository(
                            "a promisor pack has incomplete local objects; complete local Git evidence is required".into(),
                        ));
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {
                return Err(GitError::Repository(
                    "could not inspect local Git packs".into(),
                ))
            }
        }
        Ok(())
    }

    /// The status entries of the work tree and index.
    pub fn status(&self) -> Result<Vec<StatusEntry>, GitError> {
        let output = self.output(&[
            OsStr::new("-c"), self.no_hooks_option().as_os_str(),
            OsStr::new("--no-optional-locks"), OsStr::new("status"),
            OsStr::new("--porcelain=v1"), OsStr::new("-z"), OsStr::new("-M"),
            OsStr::new("--untracked-files=all"),
        ])?;
        if !output.status.success() {
            return Err(git_failed("status", &output));
        }
        let mut entries = Vec::new();
        let mut fields = output.stdout.split(|byte| *byte == 0);
        while let Some(field) = fields.next() {
            if field.len() < 4 {
                continue;
            }
            let code = String::from_utf8_lossy(&field[..2]).into_owned();
            let path = String::from_utf8_lossy(&field[3..]).into_owned();
            let original = if code
                .as_bytes()
                .iter()
                .any(|byte| matches!(byte, b'R' | b'C'))
            {
                fields
                    .next()
                    .map(|field| String::from_utf8_lossy(field).into_owned())
            } else {
                None
            };
            entries.push(StatusEntry {
                code,
                path,
                original,
            });
        }
        Ok(entries)
    }

    /// A cache path the app owns. Only an untracked instance is local-only;
    /// a tracked, staged or conflicted cache file is project content and still
    /// blocks a write, because `Writer::commit` writes the whole index.
    pub fn runtime_only(&self, path: &str) -> bool {
        path.starts_with(".intcad/cache/")
            || path == ".intcad/cache"
            || path.starts_with("cache/")
            || path == "cache"
    }

    /// The status entries that block a Work Items write. The desktop editor's
    /// own lock, backup and crash-left save files beside a design are local
    /// artifacts, not checkout changes (`docs/future/work-items.md`, "Where the
    /// work lives"): every gate that asks for a clean checkout uses this filter.
    pub fn blocking_status(&self) -> Result<Vec<StatusEntry>, GitError> {
        self.blocking_status_at(None)
    }

    /// As [`blocking_status`](Self::blocking_status), but an editor artifact is
    /// also local when its design was present at `base`. A checked-out
    /// publication renames or deletes the design, leaving its lock and backup
    /// untracked; the post-check and recovery still know the base tree.
    pub fn blocking_status_at(&self, base: Option<&str>) -> Result<Vec<StatusEntry>, GitError> {
        let mut blocking = Vec::new();
        for entry in self.status()? {
            if self.runtime_status_only(&entry) || self.editor_local(&entry, base)? {
                continue;
            }
            blocking.push(entry);
        }
        Ok(blocking)
    }

    /// Ignore an app-owned cache path only while Git reports it as untracked
    /// (`??`) or ignored (`!!`). A tracked edit under the same path blocks.
    fn runtime_status_only(&self, entry: &StatusEntry) -> bool {
        matches!(entry.code.as_str(), "??" | "!!") && self.runtime_only(&entry.path)
    }

    /// Only an untracked `.~<design>.lock`, `<design>.bak`, or Engine save temp
    /// beside a design is the editor's own artifact. Anything else, and every
    /// tracked change, still blocks. `.json` is a real design format here
    /// (`Session::save` format `json` and `read_design_file`'s non-container
    /// path), so it is not excluded from these names.
    fn editor_local(&self, entry: &StatusEntry, base: Option<&str>) -> Result<bool, GitError> {
        if entry.code != "??" {
            return Ok(false);
        }
        let path = self.root.join(&entry.path);
        let Some(name) = path.file_name().and_then(OsStr::to_str) else { return Ok(false) };
        let design = if let Some(design) = name.strip_prefix(".~").and_then(|name| name.strip_suffix(".lock")) {
            path.with_file_name(design)
        } else if let Some(design) = name.strip_suffix(".bak") {
            path.with_file_name(design)
        } else if let Some(design) = engine_temp_design(&path, name) {
            // Confirm with the Engine's own recognizer rather than trusting the
            // shape alone; `temp_beside` is private, `stale_temps` is its reader.
            if !solidcraft_io::safe_write::stale_temps(&design).iter().any(|temp| temp.file_name() == path.file_name()) {
                return Ok(false);
            }
            design
        } else {
            return Ok(false);
        };
        // Reuse the Engine's exact naming: `solidcraft_io::design_lock::lock_path`
        // and `solidcraft_io::safe_write::backup_path` write these beside a design.
        let exact = solidcraft_io::design_lock::lock_path(&design) == path
            || solidcraft_io::safe_write::backup_path(&design) == path
            || name.ends_with(".tmp");
        if !exact || !design.to_str().is_some_and(solidcraft_io::is_design_path) {
            return Ok(false);
        }
        if design.is_file() {
            return Ok(true);
        }
        let Some(base) = base else { return Ok(false) };
        let Some(relative) = design.strip_prefix(&self.root).ok().and_then(Path::to_str) else { return Ok(false) };
        Ok(self.tree_entry(base, relative)?.is_some())
    }

    /// Configuration in this repository's own scopes (`local` and `worktree`) that would
    /// silently rewrite files or merge content. Work Items refuses mutation while any is
    /// configured; inspection stays available.
    ///
    /// SYSTEM, GLOBAL and COMMAND configuration is the user's own, and is never returned: only
    /// content placed in the repository by someone else is untrusted.
    pub fn unsafe_configuration(&self) -> Result<Vec<String>, GitError> {
        Ok(self
            .untrusted_configuration(UNSAFE_WRITE_CONFIG)?
            .into_iter()
            .map(|entry| entry.summary())
            .collect())
    }

    /// The effective configuration entries Git reports for `pattern` whose scope the repository
    /// itself controls. Unknown scopes are treated as untrusted.
    pub(super) fn untrusted_configuration(
        &self,
        pattern: &str,
    ) -> Result<Vec<ConfigEntry>, GitError> {
        if !test_facts_disabled() && let Some(found) = self.facts.configs.lock()
            .map_err(|_| GitError::Repository("the repository facts cache is unavailable".into()))?
            .get(pattern)
            .cloned()
        {
            return Ok(found);
        }
        let found = untrusted_configuration(&self.toplevel, pattern)?;
        if !test_facts_disabled() {
            self.facts.configs.lock()
                .map_err(|_| GitError::Repository("the repository facts cache is unavailable".into()))?
                .insert(pattern.to_string(), found.clone());
        }
        Ok(found)
    }

    /// Set the repository's own author and committer identity; never the user's global one.
    ///
    /// A control character (including a newline) is refused: Git stores these values in config
    /// and the environment, and a line break would silently change the stored identity or the
    /// commit headers. The window trims the fields first; inner whitespace is allowed.
    ///
    /// In a linked worktree `git config --local` writes the repository's shared configuration
    /// (`.git/config` of the common directory), so the identity applies to every checkout of
    /// this repository. That is the intended scope: an identity is a property of the person and
    /// the repository, not of one worktree.
    ///
    /// The name and email are two separate Git config writes, not one atomic write. A crash
    /// between them can leave only one value; the form can be opened again and writes both.
    pub fn set_local_identity(&self, name: &str, email: &str) -> Result<(), GitError> {
        let name = name.trim();
        let email = email.trim();
        if name.is_empty() || email.is_empty() {
            return Err(GitError::Repository("a name and email are needed for the first commit".into()));
        }
        if name.chars().any(char::is_control) || email.chars().any(char::is_control) {
            return Err(GitError::Repository(
                "a Git name and email must not contain control characters or line breaks".into(),
            ));
        }
        self.text(&["config", "--local", "user.name", name])?;
        self.text(&["config", "--local", "user.email", email])?;
        Ok(())
    }

    /// The author and committer identities Git will use, if configured.
    pub fn identity(&self) -> Result<Vec<String>, GitError> {
        let mut identities = Vec::new();
        for name in ["GIT_AUTHOR_IDENT", "GIT_COMMITTER_IDENT"] {
            let output = self.output(&["var", name])?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let detail = stderr.trim();
                return Err(GitError::Identity(if detail.is_empty() {
                    "configure user.name and user.email in this repository".into()
                } else {
                    format!("configure user.name and user.email in this repository ({detail})")
                }));
            }
            identities.push(String::from_utf8_lossy(&output.stdout).trim().to_string());
        }
        Ok(identities)
    }

    /// Refuse a write before preparing a commit when Git has no complete author identity.
    /// Every Work Items write path calls this so a refusal is typed at its origin.
    pub fn require_identity(&self) -> Result<(), GitError> {
        let identities = self.identity()?;
        if identities.iter().any(|identity| identity.trim().is_empty()) {
            return Err(GitError::Identity(
                "configure user.name and user.email in this repository".into(),
            ));
        }
        Ok(())
    }

    /// All refs under the given patterns, as `(ref name, object id)`.
    pub fn refs(&self, patterns: &[&str]) -> Result<Vec<(String, String)>, GitError> {
        let mut args: Vec<OsString> = vec![
            "for-each-ref".into(),
            "--format=%(refname)%00%(objectname)".into(),
        ];
        args.extend(patterns.iter().map(OsString::from));
        let output = self.output(&args)?;
        let strict = self.inbox_read || self.strict_refs;
        if !output.status.success() || (strict && !output.stderr.is_empty()) {
            return Err(git_failed("for-each-ref", &output));
        }
        let mut refs = Vec::new();
        for line in output.stdout.split(|byte| *byte == b'\n') {
            if line.is_empty() {
                continue;
            }
            let malformed = || GitError::Repository("could not read the complete local ref list".into());
            if strict && (std::str::from_utf8(line).is_err() || !line.contains(&0)) {
                return Err(malformed());
            }
            let line = String::from_utf8_lossy(line);
            let Some((name, object)) = line.split_once('\0') else {
                continue;
            };
            if strict && (!name.starts_with("refs/") || !matches!(object.len(), 40 | 64)
                || !object.bytes().all(|byte| byte.is_ascii_hexdigit()))
            {
                return Err(malformed());
            }
            if name.is_empty() {
                continue;
            }
            refs.push((name.to_string(), object.to_string()));
        }
        Ok(refs)
    }

    /// Read the bytes of one existing object, such as a blob id from a conflict stage.
    pub fn object_bytes(&self, object: &str) -> Result<Option<Vec<u8>>, GitError> {
        let output = self.output(&["cat-file", "blob", object])?;
        if output.status.success() {
            Ok(Some(output.stdout))
        } else {
            Ok(None)
        }
    }

    /// Read a blob from a revision and path. Returns `None` when the path does not exist there.
    pub fn blob(&self, revision: &str, path: &str) -> Result<Option<Vec<u8>>, GitError> {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(error) = take_test_blob_failure() {
            return Err(error);
        }
        let spec = format!("{revision}:{path}");
        let output = self.output(&["cat-file", "blob", &spec])?;
        if output.status.success() {
            Ok(Some(output.stdout))
        } else {
            Ok(None)
        }
    }

    /// The tree id of a commit.
    pub fn commit_tree(&self, commit: &str) -> Result<String, GitError> {
        if commit.is_empty() || commit.starts_with('-') {
            return Err(GitError::Repository("expected a tree revision, not an option".into()));
        }
        // The Work Items floor (Git 2.26) is newer than `--end-of-options` (2.24), but the
        // `^{tree}` shape already refuses an option-shaped revision.
        self.text(&["rev-parse", "--verify", &format!("{commit}^{{tree}}")])
    }

    /// Total parent ids of a commit.
    pub fn parents(&self, commit: &str) -> Result<Vec<String>, GitError> {
        let text = self.text(&["rev-list", "--parents", "-n", "1", commit])?;
        Ok(text
            .split_whitespace()
            .skip(1)
            .map(str::to_string)
            .collect())
    }

    /// Whether the object exists and what kind it is.
    pub fn object_kind(&self, object: &str) -> Result<Option<String>, GitError> {
        let output = self.output(&["cat-file", "-t", object])?;
        if output.status.success() {
            Ok(Some(
                String::from_utf8_lossy(&output.stdout).trim().to_string(),
            ))
        } else {
            Ok(None)
        }
    }

    /// A private path under `.git/intcad-work-items`, created component by component.
    ///
    /// Threat model: the `.git` directory may come from someone else. Every component from
    /// `intcad-work-items` down is checked with `symlink_metadata`; a symlink or non-directory
    /// is refused rather than followed, so Work Items state can never write outside its private
    /// directory. This is the only directory creator used for private state.
    pub fn private(&self, name: &str) -> Result<PathBuf, GitError> {
        let mut path = self.git_dir.join("intcad-work-items");
        ensure_private_directory(&path)?;
        for component in name.split('/') {
            if component.is_empty() || component == "." || component == ".." {
                return Err(GitError::Repository(format!(
                    "`{name}` is not a valid Work Items private path"
                )));
            }
            path.push(component);
            ensure_private_directory(&path)?;
        }
        Ok(path)
    }

    /// Locate a private path without creating it. Read-only: never write through this path.
    pub(crate) fn private_read_path(&self, name: &str) -> PathBuf {
        self.git_dir.join("intcad-work-items").join(name)
    }

    /// Write bytes as a loose blob and return its id.
    pub fn write_blob(&self, bytes: &[u8]) -> Result<String, GitError> {
        self.blob_id(&["hash-object", "-w", "--stdin"], bytes)
    }

    /// Compute an object ID without writing an object.
    pub(super) fn hash_blob(&self, bytes: &[u8]) -> Result<String, GitError> {
        self.blob_id(&["hash-object", "--stdin"], bytes)
    }

    fn blob_id(&self, args: &[&str], bytes: &[u8]) -> Result<String, GitError> {
        let output = self.output_stdin(args, bytes)?;
        if !output.status.success() {
            return Err(git_failed("hash-object", &output));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    /// Build a tree from `base` after applying `changes` in a private temporary index. `changes`
    /// are `(path, Some(bytes))` writes or `(path, None)` deletions.
    pub fn tree_from(
        &self,
        base: Option<&str>,
        changes: &[(String, Option<Vec<u8>>)],
    ) -> Result<String, GitError> {
        self.with_temporary_index(|scoped| scoped.apply_changes(base, changes))
    }

    /// Build a definition tree without running hooks, using a private index.
    pub(super) fn definition_tree(&self, base: &str, path: &str, bytes: &[u8]) -> Result<String, GitError> {
        self.record_tree(base, &[(path, bytes)])
    }

    /// Build a tree of regular record files without touching the checkout index or invoking hooks.
    pub(super) fn record_tree(&self, base: &str, records: &[(&str, &[u8])]) -> Result<String, GitError> {
        self.with_temporary_index(|scoped| {
            let tree = scoped.commit_tree(base)?;
            scoped.text_without_hooks(&["read-tree", &tree])?;
            for (path, bytes) in records {
                let blob = scoped.write_blob(bytes)?;
                scoped.text_without_hooks(&["update-index", "--add", "--cacheinfo", &format!("100644,{blob},{path}")])?;
            }
            scoped.text_without_hooks(&["write-tree"])
        })
    }

    /// Create a tree from the exact regular files selected for a baseline.
    pub(super) fn baseline_tree(&self, entries: &[(String, String, String)]) -> Result<String, GitError> {
        self.with_temporary_index(|scoped| {
            for (path, mode, object) in entries {
                scoped.text(&["update-index", "--add", "--cacheinfo", &format!("{mode},{object},{path}")])?;
            }
            scoped.text_without_hooks(&["write-tree"])
        })
    }

    /// A tree that starts at `base` and replaces only the selected regular file entries.
    /// Used for the project-files commit an attached project needs on existing history.
    pub(super) fn tree_with_base(
        &self, base: &str, entries: &[(String, String, String)],
    ) -> Result<String, GitError> {
        self.with_temporary_index(|scoped| {
            scoped.text_without_hooks(&["read-tree", base])?;
            for (path, mode, object) in entries {
                scoped.text_without_hooks(&[
                    "update-index",
                    "--add",
                    "--cacheinfo",
                    &format!("{mode},{object},{path}"),
                ])?;
            }
            scoped.text_without_hooks(&["write-tree"])
        })
    }

    /// Copy selected regular file entries from an immutable tree, preserving their modes.
    /// An absent path means deletion only after the source tree was resolved successfully.
    pub(super) fn restore_tree(&self, base: &str, revision: &str, paths: &[String]) -> Result<String, GitError> {
        let source_tree = self.commit_tree(revision)?;
        let base_tree = self.commit_tree(base)?;
        self.with_temporary_index(|scoped| {
            scoped.text(&["read-tree", &base_tree])?;
            for path in paths {
                let target_entry = self.regular_tree_entry(&base_tree, path)?;
                if let Some((mode, object)) = self.regular_tree_entry(&source_tree, path)? {
                    scoped.text(&["update-index", "--add", "--cacheinfo", &format!("{mode},{object},{path}")])?;
                } else if target_entry.is_some() {
                    scoped.text(&["update-index", "--force-remove", "--", path])?;
                }
            }
            scoped.text(&["write-tree"])
        })
    }

    fn regular_tree_entry(&self, tree: &str, path: &str) -> Result<Option<(String, String)>, GitError> {
        match self.tree_entry(tree, path)? {
            Some((mode, object)) if matches!(mode.as_str(), "100644" | "100755") => Ok(Some((mode, object))),
            None => Ok(None),
            _ => Err(GitError::Repository(format!("`{path}` is not a regular file in the selected tree"))),
        }
    }

    pub(crate) fn tree_entry(&self, tree: &str, path: &str) -> Result<Option<(String, String)>, GitError> {
        let args = ["--literal-pathspecs", "ls-tree", "--full-tree", "-z", tree, "--", path];
        let output = self.output(&args)?;
        if !output.status.success() || (self.inbox_read && !output.stderr.is_empty()) {
            return Err(git_failed("ls-tree", &output));
        }
        if output.stdout.is_empty() {
            return Ok(None);
        }
        let entry = String::from_utf8_lossy(&output.stdout);
        let (metadata, found) = entry.split_once('\t').unwrap_or_default();
        let mut fields = metadata.split_whitespace();
        match (fields.next(), fields.next(), fields.next(), fields.next()) {
            (Some(mode), Some("blob" | "tree" | "commit"), Some(object), None)
                if found.strip_suffix('\0') == Some(path) =>
            {
                Ok(Some((mode.into(), object.into())))
            }
            _ => Err(GitError::Repository(format!("could not read the exact tree entry for `{path}`"))),
        }
    }

    /// Resolve a whole checkout write set without one process per path.
    pub(super) fn checkout_entries(
        &self,
        tree: &str,
        paths: &[String],
    ) -> Result<std::collections::BTreeMap<String, String>, GitError> {
        let mut entries = std::collections::BTreeMap::new();
        let invalid = || GitError::Repository("could not verify the exact checkout tree entries".into());
        for chunk in paths.chunks(16) {
            let mut args = vec!["--literal-pathspecs", "ls-tree", "--full-tree", "-z", tree, "--"];
            args.extend(chunk.iter().map(String::as_str));
            let output = self.output(&args)?;
            if !output.status.success() {
                return Err(git_failed("ls-tree", &output));
            }
            let text = std::str::from_utf8(&output.stdout).map_err(|_| invalid())?;
            for entry in text.split_terminator('\0') {
                let (meta, path) = entry.split_once('\t').ok_or_else(invalid)?;
                let (mode, _) = meta.split_once(' ').ok_or_else(invalid)?;
                if !chunk.iter().any(|name| name == path)
                    || entries.insert(path.to_owned(), mode.to_owned()).is_some()
                {
                    return Err(invalid());
                }
            }
        }
        Ok(entries)
    }

    fn with_temporary_index<T>(&self, use_index: impl FnOnce(&Self) -> Result<T, GitError>) -> Result<T, GitError> {
        let index = temporary_index_file(&self.private("tmp")?)?;
        let scoped = self.with_index(&index);
        let result = use_index(&scoped);
        let _ = std::fs::remove_file(&index);
        result
    }

    fn apply_changes(
        &self,
        base: Option<&str>,
        changes: &[(String, Option<Vec<u8>>)],
    ) -> Result<String, GitError> {
        if let Some(base) = base {
            let output = self.output(&["read-tree", base])?;
            if !output.status.success() {
                return Err(git_failed("read-tree", &output));
            }
        }
        for (path, bytes) in changes {
            match bytes {
                Some(bytes) => {
                    let blob = self.output_stdin(&["hash-object", "-w", "--stdin"], bytes)?;
                    if !blob.status.success() {
                        return Err(git_failed("hash-object", &blob));
                    }
                    let blob = String::from_utf8_lossy(&blob.stdout).trim().to_string();
                    let step = self.output(&[
                        "update-index",
                        "--add",
                        "--cacheinfo",
                        &format!("100644,{blob},{path}"),
                    ])?;
                    if !step.status.success() {
                        return Err(git_failed("update-index", &step));
                    }
                }
                None => {
                    let step = self.output(&["update-index", "--force-remove", "--", path])?;
                    if !step.status.success() {
                        return Err(git_failed("update-index", &step));
                    }
                }
            }
        }
        self.text(&["write-tree"])
    }

    /// A copy of this repository handle that uses a different index file.
    fn with_index(&self, index: &Path) -> Self {
        let mut scoped = self.clone();
        scoped.index = Some(index.to_path_buf());
        scoped
    }

    /// Commit a tree with the given parents and message, without running any hook.
    pub fn commit_object(
        &self,
        tree: &str,
        parents: &[String],
        message: &str,
    ) -> Result<String, GitError> {
        self.commit_object_with_options(tree, parents, message, &[])
    }

    /// Do not invoke an external signer configured in the project.
    pub(super) fn definition_commit(&self, tree: &str, parent: &str, message: &str) -> Result<String, GitError> {
        self.commit_object_with_options(tree, &[parent.into()], message, &["--no-gpg-sign"])
    }

    fn commit_object_with_options(
        &self, tree: &str, parents: &[String], message: &str, options: &[&str],
    ) -> Result<String, GitError> {
        let mut args: Vec<OsString> = vec!["commit-tree".into(), tree.into()];
        args.extend(options.iter().map(OsString::from));
        for parent in parents {
            args.push("-p".into());
            args.push(parent.into());
        }
        args.push("-F".into());
        args.push("-".into());
        let output = self.output_stdin(&args, message.as_bytes())?;
        if !output.status.success() {
            return Err(git_failed("commit-tree", &output));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    /// Update one ref only if it still has the expected object; 40 zeroes require absence.
    pub fn update_ref(&self, update: &RefUpdate) -> Result<(), GitError> {
        #[cfg(test)]
        if std::env::var("INTCAD_TEST_ACTION_FAIL").as_deref() == Ok("update-ref-before") {
            return Err(injected_read_failure("update-ref before landing"));
        }
        // A single expected-old update does not need the newer explicit transaction commands.
        self.text(&[
            OsStr::new("-c"), self.no_hooks_option().as_os_str(), OsStr::new("update-ref"),
            OsStr::new("--no-deref"), update.name.as_ref(), update.new.as_ref(), update.old.as_ref(),
        ])?;
        #[cfg(test)]
        if std::env::var("INTCAD_TEST_ACTION_FAIL").as_deref() == Ok("update-ref-after") {
            return Err(injected_read_failure("update-ref after landing"));
        }
        Ok(())
    }

    /// Update a set of refs in one transaction. `create` is used for an expected-absent ref.
    pub fn update_refs(&self, updates: &[RefUpdate]) -> Result<(), GitError> {
        self.update_refs_guarded(updates, &[])
    }

    /// Check read-only refs and publish the selected updates in the same transaction.
    pub(super) fn update_refs_guarded(&self, updates: &[RefUpdate], expected: &[(&str, &str)]) -> Result<(), GitError> {
        if updates.is_empty() {
            return Ok(());
        }
        let zero = "0000000000000000000000000000000000000000";
        // NUL framing leaves each ref name in one field. Git validates the exact names
        // when preparing the whole transaction; verifying each pin needs no separate child.
        let mut script = String::new();
        for (name, object) in expected {
            if !name.starts_with("refs/") || name.contains('\0') {
                return Err(GitError::Repository("expected a full ref name for the verification".into()));
            }
            if !matches!(object.len(), 40 | 64) || !object.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(GitError::Repository("expected a pinned Git object id".into()));
            }
            script.push_str(&format!("option no-deref\0verify {name}\0{object}\0"));
        }
        for update in updates {
            self.text(&["check-ref-format", &update.name])?;
            if [&update.new, &update.old].into_iter().any(|id| {
                !matches!(id.len(), 40 | 64) || !id.bytes().all(|byte| byte.is_ascii_hexdigit())
            }) {
                return Err(GitError::Repository("expected pinned object ids for the ref update".into()));
            }
            script.push_str("option no-deref\0");
            if update.old == zero {
                script.push_str(&format!("create {}\0{}\0", update.name, update.new));
            } else {
                script.push_str(&format!(
                    "update {}\0{}\0{}\0",
                    update.name, update.new, update.old
                ));
            }
        }
        let output = self.output_stdin(&[
            OsStr::new("-c"), self.no_hooks_option().as_os_str(),
            OsStr::new("update-ref"), OsStr::new("--stdin"), OsStr::new("-z"),
        ], script.as_bytes())?;
        if !output.status.success() {
            return Err(git_failed("update-ref --stdin", &output));
        }
        Ok(())
    }

    /// Lock the expected-old target and this checkout's HEAD (and its referent).
    /// The caller checks exact ref shape *while locked*: Git's OID comparisons
    /// alone accept symbolic aliases at the same OID.
    pub(super) fn publish_definition_ref(
        &self, update: &RefUpdate, head: &str, check: impl FnOnce() -> Result<(), GitError>,
    ) -> Result<(), DefinitionRefError> {
        use DefinitionRefError::{BeforeCommit, PossiblyCommitted};
        let script = self.definition_script(update, head).map_err(BeforeCommit)?;
        let hook = self.no_hooks_option();
        let mut child = git_command(&self.toplevel, None, self.exact_local_objects)
            .map_err(BeforeCommit)?
            .args([OsStr::new("-c"), hook.as_os_str(), OsStr::new("update-ref"), OsStr::new("--stdin")])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn().map_err(|error| BeforeCommit(GitError::Unavailable(format!("could not run `git`: {error}"))))?;
        let mut input = child.stdin.take().expect("piped Git stdin");
        let mut output = BufReader::new(child.stdout.take().expect("piped Git stdout"));
        let result = run_definition_protocol(&mut input, &mut output, script.as_bytes(), check);
        // EOF aborts an explicit transaction that has not received commit.
        drop(input);
        let phase = if matches!(result, Err(BeforeCommit(_))) { BeforeCommit } else { PossiblyCommitted };
        let output = child.wait_with_output().map_err(|error| phase(definition_io(error)))?;
        if !output.status.success() {
            return Err(phase(git_failed("update-ref --stdin", &output)));
        }
        result
    }

    pub(super) fn publish_definition_ref_bounded(
        &self, update: &RefUpdate, head: &str, until: Instant,
        check: impl FnOnce() -> Result<(), GitError>,
    ) -> Result<(), DefinitionRefError> {
        let script = self.bounded_reads(until, 1).definition_script(update, head).map_err(DefinitionRefError::BeforeCommit)?;
        let hook = self.no_hooks_option();
        let mut command = git_command(&self.toplevel, None, true)
            .map_err(DefinitionRefError::BeforeCommit)?;
        command.args([OsStr::new("-c"), hook.as_os_str(), OsStr::new("update-ref"), OsStr::new("--stdin")])
            .env("GIT_ALLOW_PROTOCOL", "");
        bounded_ref_transaction(&mut command, script.as_bytes(), until, check)
    }

    fn definition_script(&self, update: &RefUpdate, head: &str) -> Result<String, GitError> {
        self.text(&["check-ref-format", &update.name])?;
        if ![update.new.as_str(), update.old.as_str(), head].into_iter().all(|oid| {
            matches!(oid.len(), 40 | 64) && oid.bytes().all(|byte| byte.is_ascii_hexdigit())
        }) {
            return Err(GitError::Repository("expected pinned object ids for definition publication".into()));
        }
        // Deliberately dereference HEAD: Git holds HEAD and the branch whose
        // OID it verifies. The caller also checks the live symbolic branch.
        let mut script = format!("start\nverify HEAD {head}\noption no-deref\n");
        if update.old.bytes().all(|byte| byte == b'0') {
            script.push_str(&format!("create {} {}\n", update.name, update.new));
        } else {
            script.push_str(&format!("update {} {} {}\n", update.name, update.new, update.old));
        }
        script.push_str("prepare\n");
        Ok(script)
    }

    /// Revalidate an open handle without using the unbounded `Git::open` probes.
    pub(super) fn live_location_matches(&self) -> Result<bool, GitError> {
        let root = self.text(&["rev-parse", "--show-toplevel"])?;
        let git_dir = self.text(&["rev-parse", "--absolute-git-dir"])?;
        Ok(canonical(Path::new(&root))? == self.toplevel && canonical(Path::new(&git_dir))? == self.git_dir)
    }

    pub(super) fn no_hooks_option(&self) -> OsString {
        // HEAD is a file, so no hook path beneath it can resolve. Use an absolute path
        // rather than an empty hooksPath, which some Git versions resolve at the root.
        let mut option = OsString::from("core.hooksPath=");
        option.push(self.git_dir.join("HEAD"));
        option
    }

    pub(super) fn text_without_hooks<S: AsRef<OsStr>>(&self, args: &[S]) -> Result<String, GitError> {
        let option = self.no_hooks_option();
        let mut command: Vec<OsString> = vec![OsString::from("-c"), option];
        command.extend(args.iter().map(|arg| arg.as_ref().to_os_string()));
        self.text(&command)
    }

    /// Whether a publication's compare-and-swap landed, checked with one cheap command in a
    /// fresh 10 s / 4-command budget. Never reuse an exhausted read budget here: a slow
    /// verification must not turn a successful ref update into an "uncertain" result.
    pub(super) fn ref_published(&self, reference: &str, expected: &str) -> Result<bool, GitError> {
        let read = self.bounded_reads(Instant::now() + Duration::from_secs(10), 4);
        let output = read.output(&["rev-parse", "--verify", "--quiet", reference])?;
        Ok(output.status.success()
            && String::from_utf8_lossy(&output.stdout).trim_end() == expected)
    }

    /// The object id a ref currently points to, or `None` when absent.
    pub fn ref_target(&self, name: &str) -> Result<Option<String>, GitError> {
        // A test-only switch: an adoption that already advanced its ref must not treat a later
        // read error as proof that nothing was published.
        #[cfg(test)]
        if std::env::var_os("INTCAD_TEST_HIDE_REF").is_some() {
            return Err(GitError::Repository("injected ref read failure".into()));
        }
        let output = self.output(&["show-ref", "--verify", "--quiet", name])?;
        match output.status.code() {
            Some(0) => Ok(Some(self.resolve(name)?)),
            status if status == Some(1) || !self.inbox_read => Ok(None),
            _ => Err(git_failed("show-ref", &output)),
        }
    }

    /// Add a detached worktree at a private path, based on `revision`.
    pub fn worktree_add(&self, path: &Path, revision: &str) -> Result<(), GitError> {
        self.worktree_add_with_checkout(path, revision, true)
    }

    /// Add a normal checkout on a local branch, for a person to edit. No `--force`.
    ///
    /// The central Git constructor disables a person's fsmonitor for every command. Clean/smudge
    /// filters are deliberately kept, so a Git LFS project's design files are checked out as the
    /// project expects.
    pub(super) fn worktree_add_branch(&self, path: &Path, branch: &str) -> Result<(), GitError> {
        let path = plain_argument_path(path)?;
        let args: Vec<OsString> = vec![
            "-c".into(), self.no_hooks_option(),
            "worktree".into(),
            "add".into(),
            "--quiet".into(),
            path.as_os_str().into(),
            branch.into(),
        ];
        let output = self.output(&args)?;
        if !output.status.success() {
            return Err(git_failed("worktree add", &output));
        }
        Ok(())
    }

    /// Delete one ref only if it still points at `old`; used to undo a just-created ref. The
    /// symbolic form is what is deleted: `--no-deref` never follows an alias to another branch.
    pub(super) fn delete_ref_expected(&self, name: &str, old: &str) -> Result<(), GitError> {
        self.text(&[
            OsStr::new("-c"), self.no_hooks_option().as_os_str(), OsStr::new("update-ref"),
            OsStr::new("--no-deref"), OsStr::new("-d"), OsStr::new(name), OsStr::new(old),
        ])?;
        Ok(())
    }

    pub(super) fn worktree_add_unpopulated(&self, path: &Path, revision: &str) -> Result<(), GitError> {
        self.worktree_add_with_checkout(path, revision, false)
    }

    fn worktree_add_with_checkout(&self, path: &Path, revision: &str, checkout: bool) -> Result<(), GitError> {
        let path = plain_argument_path(path)?;
        let mut args: Vec<OsString> = vec![
            "-c".into(), self.no_hooks_option(),
            "worktree".into(),
            "add".into(),
            "--detach".into(),
            "--quiet".into(),
        ];
        if !checkout {
            args.push("--no-checkout".into());
        }
        args.push(path.as_os_str().into());
        args.push(revision.into());
        let output = self.output(&args)?;
        if !output.status.success() {
            return Err(git_failed("worktree add", &output));
        }
        Ok(())
    }

    /// Remove a worktree this module added.
    pub fn worktree_remove(&self, path: &Path) -> Result<(), GitError> {
        let path = plain_argument_path(path)?;
        let args: Vec<OsString> = vec![
            "worktree".into(),
            "remove".into(),
            "--force".into(),
            path.as_os_str().into(),
        ];
        let output = self.output(&args)?;
        if !output.status.success() {
            return Err(git_failed("worktree remove", &output));
        }
        Ok(())
    }

    /// Every registered worktree and the branch it has checked out, if any.
    ///
    /// `git worktree list --porcelain` writes one `worktree <path>` line per entry, then a
    /// `branch <ref>` line for an attached checkout and nothing for a detached one. The parser
    /// keeps the raw path; callers compare it with their own path.
    pub fn main_worktree_ref(&self) -> Result<Option<String>, GitError> {
        Ok(self.worktrees()?.into_iter().next().and_then(|worktree| worktree.branch))
    }

    pub(super) fn worktrees(&self) -> Result<Vec<WorktreeEntry>, GitError> {
        // `-z` first arrived in Git 2.36. Older Git is asked without it, and its C-quoted
        // paths are decoded here.
        let nul = self.version >= Version(2, 36, 0);
        let text = self.text(if nul {
            &["worktree", "list", "--porcelain", "-z"][..]
        } else {
            &["worktree", "list", "--porcelain"][..]
        })?;
        Ok(parse_worktrees(&text, nul))
    }
}

/// Read `git worktree list --porcelain` output. `nul` is its `-z` form: records are separated
/// by NUL, so paths are literal; otherwise each record is a group of lines and Git C-quotes a
/// path that needs it.
fn parse_worktrees(text: &str, nul: bool) -> Vec<WorktreeEntry> {
    let mut entries = Vec::new();
    let mut current: Option<WorktreeEntry> = None;
    let fields: Vec<&str> = if nul { text.split('\0').collect() } else { text.lines().collect() };
    for field in fields {
        if field.is_empty() {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            continue;
        }
        if let Some(path) = field.strip_prefix("worktree ") {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            let path = if nul {
                PathBuf::from(path)
            } else {
                let Some(path) = decode_git_path(path) else { continue };
                PathBuf::from(path)
            };
            // A registered checkout is shown and removed through Git; keep the ordinary
            // spelling rather than the `\\?\` form a person's shell does not show.
            let path = crate::path::plain_path(&path).unwrap_or(path);
            current = Some(WorktreeEntry { path, branch: None });
        } else if let Some(branch) = field.strip_prefix("branch ")
            && let Some(entry) = current.as_mut()
        {
            entry.branch = Some(branch.to_string());
        }
    }
    if let Some(entry) = current.take() {
        entries.push(entry);
    }
    entries
}

/// A path from a non-`-z` `git worktree list --porcelain` record. Git C-quotes a path that
/// contains a quote, a backslash, a control character or non-ASCII bytes; an unquoted path is
/// literal. Decoding leaves the path as Git's bytes, not its display spelling.
fn decode_git_path(text: &str) -> Option<String> {
    let Some(quoted) = text.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')) else {
        return if text.starts_with('"') { None } else { Some(text.to_string()) };
    };
    let bytes = quoted.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'\\' {
            out.push(bytes[i]);
            i += 1;
            continue;
        }
        i += 1;
        let &escaped = bytes.get(i)?;
        i += 1;
        match escaped {
            b'\\' => out.push(b'\\'),
            b'"' => out.push(b'"'),
            b'n' => out.push(b'\n'),
            b't' => out.push(b'\t'),
            b'a' => out.push(0x07),
            b'b' => out.push(0x08),
            b'f' => out.push(0x0c),
            b'r' => out.push(b'\r'),
            b'v' => out.push(0x0b),
            b'0'..=b'7' => {
                let mut value = u32::from(escaped - b'0');
                let mut digits = 1;
                while digits < 3 {
                    let Some(&next) = bytes.get(i) else { break };
                    if !(b'0'..=b'7').contains(&next) {
                        break;
                    }
                    value = value * 8 + u32::from(next - b'0');
                    i += 1;
                    digits += 1;
                }
                let Ok(byte) = u8::try_from(value) else { return None };
                out.push(byte);
            }
            _ => return None,
        }
    }
    String::from_utf8(out).ok()
}

/// One registered worktree, from [`Git::worktrees`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct WorktreeEntry {
    pub path: PathBuf,
    /// The checked-out branch reference, absent for a detached worktree.
    pub branch: Option<String>,
}

fn definition_io(error: std::io::Error) -> GitError {
    GitError::Repository(format!("could not communicate with Git's definition ref transaction: {error}"))
}

fn run_definition_protocol(
    input: &mut impl Write, output: &mut impl BufRead, script: &[u8],
    check: impl FnOnce() -> Result<(), GitError>,
) -> Result<(), DefinitionRefError> {
    use DefinitionRefError::{BeforeCommit, PossiblyCommitted};
    let mut ready = String::new();
    let mut expect = |line| {
        ready.clear();
        output.read_line(&mut ready).map_err(definition_io)?;
        if ready.trim_end_matches(['\r', '\n']) != line {
            return Err(GitError::Repository(format!("Git did not acknowledge `{line}` in the definition ref transaction")));
        }
        Ok(())
    };
    input.write_all(script).map_err(|error| BeforeCommit(definition_io(error)))?;
    expect("start: ok").map_err(BeforeCommit)?;
    expect("prepare: ok").map_err(BeforeCommit)?;
    check().map_err(BeforeCommit)?;
    input.write_all(b"commit\n").map_err(|error| PossiblyCommitted(definition_io(error)))?;
    expect("commit: ok").map_err(PossiblyCommitted)
}

/// The installed Git version.
pub fn version() -> Result<Version, GitError> {
    note_spawn();
    let output = crate::path::git_program()
        .arg("version")
        .env_remove("GIT_DIR")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("LC_ALL", "C")
        .output()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                GitError::Unavailable(format!("could not run `git`: {error}"))
            } else {
                GitError::VersionUnknown(format!("could not run `git version`: {error}"))
            }
        })?;
    version_from_output(&output)
}

fn version_from_output(output: &Output) -> Result<Version, GitError> {
    let parse = || {
        if !output.status.success() {
            return None;
        }
        // Git for Windows adds dot-separated components; some prereleases have a suffix.
        // Neither allows us to infer a missing numeric component.
        let text = std::str::from_utf8(&output.stdout).ok()?;
        let number = text.strip_prefix("git version ")?.split_whitespace().next()?;
        let mut parts = number.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next()?.split('-').next()?.parse().ok()?;
        Some(Version(major, minor, patch))
    };
    parse().ok_or_else(|| GitError::VersionUnknown(format!(
        "`git version` did not report a usable version ({}).\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    )))
}

/// A path that becomes a Git argument, in the ordinary spelling. It need not exist yet (a new
/// worktree's folder), so it is not canonicalized.
fn plain_argument_path(path: &Path) -> Result<PathBuf, GitError> {
    crate::path::plain_path(path).map_err(|error| GitError::Repository(error.to_string()))
}

/// A resolved directory in the ordinary spelling: Git for Windows refuses an index lock below a
/// verbatim path, so no path that later becomes a command argument or environment value keeps
/// the prefix.
fn canonical(path: &Path) -> Result<PathBuf, GitError> {
    let real = std::fs::canonicalize(path).map_err(|error| {
        GitError::Repository(format!(
            "`{}` is not a readable directory: {error}",
            path.display()
        ))
    })?;
    crate::path::plain_path(&real).map_err(|error| GitError::Repository(error.to_string()))
}

fn run_checked<S: AsRef<OsStr>>(
    directory: &Path,
    args: &[S],
    input: Option<&[u8]>,
) -> Result<Output, GitError> {
    let output = run_git_with(directory, args, input, None, false)?;
    if !output.status.success() {
        return Err(git_failed(display_command(args), &output));
    }
    Ok(output)
}

fn run_git_with<S: AsRef<OsStr>>(
    directory: &Path,
    args: &[S],
    input: Option<&[u8]>,
    index: Option<&Path>,
    exact_local_objects: bool,
) -> Result<Output, GitError> {
    if WINDOW_EVIDENCE.with(|budget| budget.borrow().is_some()) {
        return match input {
            Some(input) => bounded_history_output_stdin(directory, args, input, HISTORY_COMMAND_BYTES, Instant::now() + Duration::from_secs(60)),
            None => bounded_history_output(directory, args, HISTORY_COMMAND_BYTES, Instant::now() + Duration::from_secs(60)),
        };
    }
    let mut command = git_command(directory, index, exact_local_objects)?;
    command.args(args);
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| GitError::Unavailable(format!("could not run `git`: {error}")))?;
    if let Some(input) = input {
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| GitError::Repository("could not open git's standard input".into()))?;
        stdin.write_all(input).map_err(|error| {
            GitError::Repository(format!("could not send input to `git`: {error}"))
        })?;
    }
    child
        .wait_with_output()
        .map_err(|error| GitError::Repository(format!("`git` did not finish: {error}")))
}

thread_local! {
    static WINDOW_EVIDENCE: std::cell::RefCell<Option<Arc<Mutex<HistoryBudget>>>> = const { std::cell::RefCell::new(None) };
}

fn window_evidence_output(
    cap: usize, until: Instant, input: usize,
    run: impl FnOnce(usize, Instant) -> Result<Output, GitError>,
) -> Result<Output, GitError> {
    let Some(budget) = WINDOW_EVIDENCE.with(|budget| budget.borrow().clone()) else {
        return run(cap, until);
    };
    let mut budget = budget.lock().map_err(|_| GitError::ReadLimited)?;
    budget.commands = budget.commands.checked_sub(1).ok_or(GitError::ReadLimited)?;
    budget.bytes = budget.bytes.checked_sub(input).ok_or(GitError::ReadLimited)?;
    let output = run(cap.min(budget.bytes), until.min(budget.until))?;
    budget.bytes -= output.stdout.len() + output.stderr.len();
    Ok(output)
}

fn bounded_history_output<S: AsRef<OsStr>>(
    directory: &Path, args: &[S], cap: usize, until: Instant,
) -> Result<Output, GitError> {
    window_evidence_output(cap, until, 0, |cap, until| {
        let mut command = bounded_history_command(directory, args)?;
        capture_history_output(&mut command, cap, until)
    })
}

fn bounded_history_output_stdin<S: AsRef<OsStr>>(
    directory: &Path, args: &[S], input: &[u8], cap: usize, until: Instant,
) -> Result<Output, GitError> {
    window_evidence_output(cap, until, input.len(), |cap, until| {
        let mut command = bounded_history_command(directory, args)?;
        capture_history_output_stdin(&mut command, input, cap, until)
    })
}

fn bounded_history_command<S: AsRef<OsStr>>(directory: &Path, args: &[S]) -> Result<Command, GitError> {
    let mut command = git_command(directory, None, true)?;
    command
        // Do not invoke signature verification, transport helpers (even on old Git),
        // or use grafts/commit graphs in place of the recorded parent objects.
        .args(["-c", "log.showSignature=false", "-c", "core.commitGraph=false",
            "-c", "advice.graftFileDeprecated=false", "--literal-pathspecs"])
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_GRAFT_FILE", if cfg!(windows) { "NUL" } else { "/dev/null" })
        .env_remove("GIT_SHALLOW_FILE");
    match args.split_first() {
        Some((name, rest)) if name.as_ref() == "diff-tree" => {
            command.arg(name).args(["--no-ext-diff", "--no-textconv", "--ignore-submodules=none"]).args(rest);
        }
        Some((name, rest)) if name.as_ref() == "log" => {
            command.arg(name).arg("--no-notes").args(rest);
        }
        _ => { command.args(args); }
    }
    Ok(command)
}

/// A private temporary index path in the ordinary spelling. `GIT_INDEX_FILE` with a `\\?\`
/// prefix makes Git for Windows fail to create the index lock, so the path is made plain here as
/// the last step before it becomes an environment value.
fn temporary_index_file(directory: &Path) -> Result<PathBuf, GitError> {
    let directory = crate::path::plain_path(directory)
        .map_err(|error| GitError::Repository(error.to_string()))?;
    Ok(directory.join(format!("{}.index", crate::work_items::format::new_id())))
}

/// Every Git spawn that has a working directory starts here (the version probe has none). Paths
/// are plain (never `\\?\`), because Git for Windows refuses to create an index lock below a
/// verbatim index path. A project whose absolute path is longer than Windows `MAX_PATH` therefore
/// needs Windows long-path support enabled
/// (`HKLM\SYSTEM\CurrentControlSet\Control\FileSystem\LongPathsEnabled`); this layer never adds
/// the verbatim prefix back itself.
fn git_command(directory: &Path, index: Option<&Path>, exact_local_objects: bool) -> Result<Command, GitError> {
    note_spawn();
    let mut command = crate::path::git_command_in(directory)
        .map_err(|error| GitError::Repository(error.to_string()))?;
    command.args(["-c", "core.quotepath=false", "--no-pager"]);
    if exact_local_objects {
        command.arg("--no-replace-objects").env("GIT_NO_LAZY_FETCH", "1");
    }
    command
        .env_remove("GIT_DIR")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0");
    #[cfg(test)]
    if let Some(global) = test_global_config() {
        // Adoption unit tests are hermetic: a developer's global Git configuration (hooks,
        // filters, signing) must not change what a record does. The repository-local config is
        // still read, so the tests' identities and fixtures work. A child that deliberately
        // tests global configuration opts out with this variable.
        command
            .env("GIT_CONFIG_GLOBAL", global)
            .env("GIT_CONFIG_NOSYSTEM", "1");
    }
    if let Some(index) = index {
        command.env("GIT_INDEX_FILE", index);
    }
    Ok(command)
}

#[cfg(test)]
fn test_global_config() -> Option<&'static Path> {
    use std::sync::OnceLock;
    static CONFIG: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            if std::env::var_os("INTCAD_TEST_GIT_KEEP_GLOBAL").is_some() {
                return None;
            }
            Some(std::path::PathBuf::from(if cfg!(windows) { "NUL" } else { "/dev/null" }))
        })
        .as_deref()
}

/// Whether Windows metadata describes a reparse point (junction or other link). Kept as a pure
/// attribute predicate so the Windows rule is unit-testable without creating a junction.
#[cfg(windows)]
fn is_reparse_attributes(attributes: u32) -> bool {
    attributes & 0x0000_0400 != 0
}

#[cfg(windows)]
pub(super) fn metadata_is_reparse(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    is_reparse_attributes(metadata.file_attributes())
}

#[cfg(not(windows))]
pub(super) fn metadata_is_reparse(_metadata: &std::fs::Metadata) -> bool {
    false
}

pub(crate) fn ensure_private_directory(path: &Path) -> Result<(), GitError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || metadata_is_reparse(&metadata) => {
            Err(GitError::Repository(format!(
                "the Work Items state path `{}` is a symlink or reparse point; refusing to write through it",
                path.display()
            )))
        }
        Ok(metadata) if !metadata.is_dir() => Err(GitError::Repository(format!(
            "the Work Items state path `{}` is not a directory",
            path.display()
        ))),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir(path).map_err(|error| {
                GitError::Repository(format!(
                    "could not make Work Items state at `{}`: {error}",
                    path.display()
                ))
            })
        }
        Err(error) => Err(GitError::Repository(format!(
            "could not inspect the Work Items state path `{}`: {error}",
            path.display()
        ))),
    }
}

/// The design a `safe_write::temp_beside` name belongs to:
/// `.<design>.<tag>.<pid>.<nanos>.tmp`. The shape alone is not proof; the
/// caller confirms it with `solidcraft_io::safe_write::stale_temps`.
fn engine_temp_design(path: &Path, name: &str) -> Option<PathBuf> {
    let stem = name.strip_suffix(".tmp")?;
    let (rest, nanos) = stem.rsplit_once('.')?;
    if nanos.is_empty() || !nanos.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let (rest, pid) = rest.rsplit_once('.')?;
    if pid.is_empty() || !pid.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let (design, tag) = rest.rsplit_once('.')?;
    if tag.is_empty() {
        return None;
    }
    let design = design.strip_prefix('.')?;
    (!design.is_empty()).then(|| path.with_file_name(design))
}

/// One effective Git configuration entry together with the scope Git reported for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ConfigEntry {
    pub(super) scope: String,
    pub(super) key: String,
    pub(super) value: String,
}

impl ConfigEntry {
    /// A refusal sentence that names both the key and its scope.
    pub(super) fn refusal(&self) -> String {
        format!(
            "this repository's {} Git configuration defines `{}`; Work Items will not run it",
            self.scope, self.key
        )
    }

    /// A compact entry for callers that already build their own refusal sentence.
    pub(super) fn summary(&self) -> String {
        format!("{} {}={}", self.scope, self.key, self.value)
    }
}

/// Run `git config --show-scope --includes --null --get-regexp` in `directory` and keep only
/// entries in scopes the repository controls. `SYSTEM`, `GLOBAL` and `COMMAND` configuration
/// belongs to the person running Git, exactly as Git itself treats it; anything else, including a
/// scope this version of Git has not taught us, is content the repository can supply.
///
/// The `--null` format is required because both a quoted subsection (which may contain a space)
/// and a value may contain arbitrary text, including a newline. An include path that is a FIFO
/// can still block this probe; that is an availability edge, never a trust boundary.
pub(super) fn untrusted_configuration(
    directory: &Path,
    pattern: &str,
) -> Result<Vec<ConfigEntry>, GitError> {
    let mut command = git_command(directory, None, false)?;
    command.args(["config", "--show-scope", "--includes", "--null", "--get-regexp", pattern]);
    let output = command
        .output()
        .map_err(|error| GitError::Unavailable(format!("could not run `git`: {error}")))?;
    match output.status.code() {
        Some(0) => parse_untrusted_config(&output.stdout),
        Some(1) => Ok(Vec::new()),
        _ => Err(git_failed(
            format!("config --show-scope --includes --null --get-regexp {pattern}"),
            &output,
        )),
    }
}

/// Parse the NUL-delimited `git config --show-scope --null --get-regexp` output.
///
/// Each entry is `<scope>\0<key>\n<value>\0`; a key without a value is `<scope>\0<key>\0`, and an
/// empty value keeps the newline (`<scope>\0<key>\n\0`). Splitting on the first newline after the
/// NUL keeps spaces in quoted subsections and newlines inside values unambiguous. Pure so the
/// scope rule is testable without a child process: entries from `system`, `global` and `command`
/// are trusted; `local`, `worktree` and unknown scopes are not.
fn parse_untrusted_config(stdout: &[u8]) -> Result<Vec<ConfigEntry>, GitError> {
    let invalid = || GitError::Repository("could not parse the Git configuration listing".into());
    let mut chunks = stdout.split(|byte| *byte == 0).peekable();
    let mut found = Vec::new();
    while let Some(scope) = chunks.next() {
        if scope.is_empty() && chunks.peek().is_none() {
            break;
        }
        let Some(rest) = chunks.next() else {
            return Err(invalid());
        };
        if scope.is_empty() || rest.is_empty() {
            return Err(invalid());
        }
        let (key, value) = match rest.iter().position(|byte| *byte == b'\n') {
            Some(at) => (&rest[..at], &rest[at + 1..]),
            None => (rest, &[][..]),
        };
        let scope = std::str::from_utf8(scope).map_err(|_| invalid())?;
        let key = std::str::from_utf8(key).map_err(|_| invalid())?;
        let value = std::str::from_utf8(value).map_err(|_| invalid())?;
        if key.is_empty() {
            return Err(invalid());
        }
        if matches!(scope, "system" | "global" | "command") {
            continue;
        }
        found.push(ConfigEntry {
            scope: scope.to_string(),
            key: key.to_string(),
            value: value.to_string(),
        });
    }
    Ok(found)
}

fn git_failed(command: impl Into<String>, output: &Output) -> GitError {
    let command = command.into();
    let status = output.status.code();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    // Git's own lock refusal, not any stderr that merely names a .lock path.
    if stderr.contains("Unable to create") && stderr.contains(".lock") && stderr.contains("File exists") {
        GitError::Busy { command, status, stderr }
    } else {
        GitError::Failed { command, status, stderr }
    }
}

fn display_command<S: AsRef<OsStr>>(args: &[S]) -> String {
    args.iter()
        .map(|arg| arg.as_ref().to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bounded_open_counts_version_and_both_root_probes_in_one_allowance() {
        let root = crate::work_items::test_support::scratch_repo();
        // Version, `--show-toplevel`, and `--absolute-git-dir` are three commands. A two-command
        // allowance must fail before the handle is returned, not reset after opening.
        let error = Git::open_bounded(&root, Instant::now() + Duration::from_secs(60), 2)
            .expect_err("a two-command allowance opened a three-command project");
        assert!(matches!(error, GitError::ReadLimited), "{error:?}");
    }

    #[test]
    fn stdin_reads_use_the_history_budget() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let read = git.bounded_reads(Instant::now() + Duration::from_secs(1), 0);
        let error = read.output_stdin(&["hash-object", "--stdin"], b"design\n")
            .expect_err("an exhausted budget still ran a stdin read");
        assert!(matches!(error, GitError::ReadLimited), "{error:?}");
    }

    #[test]
    fn only_gits_own_lock_refusal_is_busy() {
        let mut output = std::process::Command::new("git")
            .args(["rev-parse", "--verify", "refs/heads/definitely-missing"])
            .output()
            .expect("git runs");
        assert!(!output.status.success());
        output.stderr = b"error: could not read refs/heads/x/index.lock\n".to_vec();
        assert!(matches!(git_failed("rev-parse", &output), GitError::Failed { .. }),
            "a mere .lock mention is not Git's lock refusal");
        output.stderr = b"fatal: Unable to create '/home/x/.git/index.lock': File exists.\n".to_vec();
        assert!(matches!(git_failed("add", &output), GitError::Busy { .. }),
            "Git's own lock refusal is busy");
    }


    #[test]
    fn worktree_paths_with_newlines_are_read_literally() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let owner = crate::work_items::test_support::Temp::new("newline-worktree");
        let other = owner.join("line\nbreak");
        git.text(&["worktree", "add", "--quiet", "--detach", other.to_str().unwrap(), "HEAD"]).unwrap();
        let entries = git.worktrees().unwrap();
        assert!(entries.iter().any(|entry| entry.path == other), "{entries:?}");
        let _ = git.text(&["worktree", "remove", "--force", other.to_str().unwrap()]);
    }

    #[test]
    fn old_git_worktree_list_decodes_a_c_quoted_path() {
        let text = "worktree \"/tmp/quoted-\\\"-back\\\\slash\\nline-\\303\\251\"\nHEAD abc\nbranch refs/heads/main\n\n";
        let entries = parse_worktrees(text, false);
        assert_eq!(entries.len(), 1, "{entries:?}");
        assert_eq!(entries[0].path, PathBuf::from("/tmp/quoted-\"-back\\slash\nline-é"));
        assert_eq!(entries[0].branch.as_deref(), Some("refs/heads/main"));
    }

    #[test]
    fn malformed_quoted_worktree_paths_are_skipped() {
        for path in ["\"unterminated", "\"bad-\\q\"", "\"bad-\\377\""] {
            let text = format!("worktree {path}\nHEAD abc\n\n");
            assert!(parse_worktrees(&text, false).is_empty(), "{path}");
        }
    }

    #[test]
    fn old_git_worktree_list_takes_an_unquoted_path_literally() {
        let text = "worktree /tmp/plain path\nHEAD abc\ndetached\n\n";
        let entries = parse_worktrees(text, false);
        assert_eq!(entries.len(), 1, "{entries:?}");
        assert_eq!(entries[0].path, PathBuf::from("/tmp/plain path"));
        assert_eq!(entries[0].branch, None);
    }

    #[test]
    fn a_temporary_index_built_from_a_verbatim_path_is_plain() {
        let path = temporary_index_file(Path::new(
            r"\\?\C:\Users\intcad\wi99\Bracket\.git\intcad-work-items\tmp",
        ))
        .unwrap();
        let text = path.to_string_lossy();
        assert!(!text.starts_with(r"\\?\"), "GIT_INDEX_FILE must not keep the verbatim prefix: {text}");
        assert!(
            text.starts_with(r"C:\Users\intcad\wi99\Bracket\.git\intcad-work-items\tmp"),
            "{text}"
        );
        assert!(text.ends_with(".index"), "{text}");
    }

    #[cfg(windows)]
    #[test]
    fn windows_reparse_attribute_predicate_matches_the_file_attribute_flag() {
        assert!(is_reparse_attributes(0x0000_0400));
        assert!(!is_reparse_attributes(0));
        assert!(is_reparse_attributes(0x0000_0400 | 0x10));
    }

    #[test]
    fn deleting_a_symbolic_ref_never_deletes_its_target() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let main = git.resolve("HEAD").unwrap();
        git.text(&["symbolic-ref", "refs/heads/alias", "refs/heads/main"]).unwrap();
        git.delete_ref_expected("refs/heads/alias", &main).unwrap();
        assert_eq!(git.resolve("refs/heads/main").unwrap(), main, "the symbolic ref's target stays");
        assert!(git.ref_target("refs/heads/alias").unwrap().is_none(), "the symbolic ref itself was removed");
    }

    #[test]
    #[cfg(any(unix, windows))]
    #[ignore = "subprocess fixture for the bounded history pipe"]
    #[allow(clippy::zombie_processes)] // the descendant outlives its parent on purpose
    fn history_pipe_child_fixture() {
        let Ok(role) = std::env::var("INTCAD_TEST_HISTORY_PIPE") else { return };
        let path = std::env::var_os("INTCAD_TEST_HISTORY_PIPE_PATH").unwrap();
        if role == "parent" {
            let _descendant = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "work_items::git::tests::history_pipe_child_fixture", "--ignored"])
                .env("INTCAD_TEST_HISTORY_PIPE", "descendant")
                .spawn().unwrap();
            std::thread::sleep(Duration::from_secs(4));
        } else if role == "noisy" {
            print!("{}", "o".repeat(700));
            eprint!("{}", "e".repeat(700));
        } else {
            std::fs::write(Path::new(&path).join("ready"), b"stdout inherited").unwrap();
            std::thread::sleep(Duration::from_millis(1500));
            std::fs::write(Path::new(&path).join("survived"), b"not terminated").unwrap();
            std::thread::sleep(Duration::from_secs(2));
        }
    }

    #[test]
    #[cfg(any(unix, windows))]
    fn panel_history_pipe_caps_combined_stdout_and_diagnostics() {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args(["--exact", "work_items::git::tests::history_pipe_child_fixture", "--ignored", "--nocapture"])
            .env("INTCAD_TEST_HISTORY_PIPE", "noisy").env("INTCAD_TEST_HISTORY_PIPE_PATH", ".");
        let output = capture_history_output(&mut command, 1024, Instant::now() + Duration::from_secs(2));
        assert!(matches!(output, Err(GitError::ReadLimited)));
    }

    #[test]
    #[cfg(any(unix, windows))]
    fn panel_history_pipe_deadline_terminates_child_with_inherited_stdout() {
        let scratch = crate::work_items::test_support::scratch_repo();
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args(["--exact", "work_items::git::tests::history_pipe_child_fixture", "--ignored"])
            .env("INTCAD_TEST_HISTORY_PIPE", "parent").env("INTCAD_TEST_HISTORY_PIPE_PATH", &scratch);
        let start = Instant::now();
        let output = capture_history_output(&mut command, 1024, start + Duration::from_secs(1));
        assert!(matches!(output, Err(GitError::ReadLimited)));
        assert!(start.elapsed() < Duration::from_millis(1400), "the inherited pipe must not delay cleanup");
        assert!(scratch.join("ready").is_file(), "the descendant inherited stdout before the deadline");
        std::thread::sleep(Duration::from_millis(800));
        assert!(!scratch.join("survived").exists(), "the descendant must not outlive cleanup");
    }

    #[test]
    fn installed_git_is_recent_enough() {
        require_version(version().unwrap()).unwrap();
    }

    #[test]
    fn git_version_rejects_malformed_success_without_guessing() {
        let mut output = crate::path::git_program().arg("version").output().unwrap();
        for raw in ["not a version", "git version 2.26.broken", "git version 2.26"] {
            output.stdout = raw.as_bytes().to_vec();
            let error = version_from_output(&output).unwrap_err();
            let notice = crate::work_items::PageError::of_git_read(&error);
            assert_eq!(notice.situation().code(), "git_version_unknown");
            assert!(notice.details().contains(raw), "{notice:?}");
        }
        output.stdout = b"git version 2.46.0.windows.1\n".to_vec();
        assert_eq!(version_from_output(&output).unwrap(), Version(2, 46, 0));
    }

    #[test]
    fn failed_git_version_preserves_stderr_and_is_not_missing() {
        let output = crate::path::git_program().arg("--intcad-test-invalid-option").output().unwrap();
        assert!(!output.status.success());
        let error = version_from_output(&output).unwrap_err();
        let notice = crate::work_items::PageError::of_git_read(&error);
        assert_eq!(notice.situation().code(), "git_version_unknown");
        assert!(notice.details().contains("--intcad-test-invalid-option"), "{notice:?}");
    }

    #[test]
    fn work_items_requires_git_2_26_with_a_clear_message() {
        let error = require_version(Version(2, 25, 9)).unwrap_err().to_string();
        assert_eq!(
            error,
            "Work Items needs Git 2.26.0 or later; this computer has Git 2.25.9"
        );
        assert_eq!(require_version(Version(2, 26, 0)).unwrap(), Version(2, 26, 0));
        assert!(require_version(Version(2, 26, 0)).is_ok());
    }

    #[test]
    fn a_failed_verification_in_the_ref_transaction_does_not_publish_its_update() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let tree = git.commit_tree(&base).unwrap();
        let next = git.commit_object(&tree, std::slice::from_ref(&base), "next\n").unwrap();
        let source = "refs/heads/source";
        git.update_ref(&RefUpdate { name: source.into(), new: next.clone(), old: "0".repeat(40) }).unwrap();

        let update = RefUpdate { name: "refs/heads/main".into(), new: next, old: base.clone() };
        assert!(git.update_refs_guarded(&[update], &[(source, &base)]).is_err());
        assert_eq!(git.resolve("refs/heads/main").unwrap(), base);
    }

    #[test]
    fn prepared_definition_transaction_holds_the_head_and_base_locks() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let reference = "refs/heads/main";
        let next = git.commit_object(&git.commit_tree(&base).unwrap(), std::slice::from_ref(&base), "next").unwrap();
        git.text(&["branch", "other"]).unwrap();
        let update = RefUpdate { name: "refs/heads/task/new".into(), new: next.clone(), old: "0".repeat(base.len()) };
        // Assert only after publish_definition_ref has waited for the Git child.
        let mut attempts = None;
        let external_result = git.publish_definition_ref(&update, &base, || {
            attempts = Some((
                git.output(&["symbolic-ref", "HEAD", "refs/heads/other"]),
                git.output(&["update-ref", reference, &next, &base]),
            ));
            // Refuse after prepare: closing without commit must discard the update.
            Err(GitError::Repository("simulated refusal before commit".into()))
        });
        let (switch, advance) = attempts.expect("the transaction prepared");
        assert!(!switch.unwrap().status.success(), "Git switched the locked HEAD");
        assert!(!advance.unwrap().status.success(), "Git advanced the locked base");
        assert!(matches!(external_result, Err(DefinitionRefError::BeforeCommit(_))));
        assert_eq!(git.ref_target(&update.name).unwrap(), None);
        assert_eq!(git.resolve(reference).unwrap(), base);
        git.text(&["update-ref", reference, &next, &base]).unwrap();
        let mut prepared = false;
        let moved_result = git.publish_definition_ref(&update, &base, || {
            prepared = true;
            Err(GitError::Repository("unexpected prepare after base moved".into()))
        });
        assert!(!prepared, "a moved base must not prepare");
        assert!(matches!(moved_result, Err(DefinitionRefError::BeforeCommit(_))));
        assert_eq!(git.ref_target(&update.name).unwrap(), None);
    }

    #[test]
    fn prepared_definition_edit_prevents_a_current_worktree_switch() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let name = "refs/heads/task/edit";
        git.text(&["branch", "task/edit"]).unwrap();
        let next = git.commit_object(&git.commit_tree(&base).unwrap(), std::slice::from_ref(&base), "next").unwrap();
        let update = RefUpdate { name: name.into(), new: next.clone(), old: base.clone() };
        let mut switch = None;
        let result = git.publish_definition_ref(&update, &base, || {
            switch = Some(git.output(&["switch", "task/edit"])?);
            Ok(())
        });
        let switch = switch.expect("the transaction prepared");
        assert!(!switch.status.success(), "Git switched to the edit target during prepare");
        assert!(String::from_utf8_lossy(&switch.stderr).contains("HEAD.lock"),
            "Git must refuse because of the prepared HEAD lock: {}", String::from_utf8_lossy(&switch.stderr));
        result.unwrap();
        assert_eq!(git.text(&["symbolic-ref", "HEAD"]).unwrap(), "refs/heads/main");
        assert_eq!(git.resolve("HEAD").unwrap(), base);
        assert_eq!(git.resolve(name).unwrap(), next);
    }

    #[test]
    fn definition_transaction_lost_ack_is_not_a_pre_commit_refusal() {
        use std::io::Read;
        struct DropCommitAck<R> { inner: R, lines: usize }
        impl<R: BufRead> Read for DropCommitAck<R> {
            fn read(&mut self, dst: &mut [u8]) -> std::io::Result<usize> { self.inner.read(dst) }
        }
        impl<R: BufRead> BufRead for DropCommitAck<R> {
            fn fill_buf(&mut self) -> std::io::Result<&[u8]> { self.inner.fill_buf() }
            fn consume(&mut self, size: usize) { self.inner.consume(size); }
            fn read_line(&mut self, line: &mut String) -> std::io::Result<usize> {
                let count = self.inner.read_line(line)?;
                self.lines += 1;
                if self.lines == 3 {
                    assert_eq!(line.trim_end(), "commit: ok");
                    line.clear();
                    return Ok(0);
                }
                Ok(count)
            }
        }
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let name = "refs/heads/task/ack";
        let script = format!("start\nverify HEAD {base}\ncreate {name} {base}\nprepare\n");
        let mut child = git_command(&root, None, true).unwrap().args(["update-ref", "--stdin"])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut output = DropCommitAck { inner: BufReader::new(child.stdout.take().unwrap()), lines: 0 };
        let result = run_definition_protocol(&mut input, &mut output, script.as_bytes(), || Ok(()));
        drop(input);
        assert!(child.wait().unwrap().success());
        assert!(matches!(result, Err(DefinitionRefError::PossiblyCommitted(_))));
        assert_eq!(git.ref_target(name).unwrap(), Some(base));
    }

    #[test]
    fn blocking_status_ignores_only_the_editors_own_lock_and_backup_beside_a_design() {
        let root = crate::work_items::test_support::scratch_repo();
        std::fs::write(root.join("Bracket.sc"), b"design").unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "Bracket.sc"]).unwrap();
        git.text(&["commit", "-qm", "design"]).unwrap();

        std::fs::write(root.join(".~Bracket.sc.lock"), b"lock").unwrap();
        std::fs::write(root.join("Bracket.sc.bak"), b"backup").unwrap();
        assert_eq!(git.status().unwrap().len(), 2, "raw status still reports the editor's files");
        assert!(git.blocking_status().unwrap().is_empty());

        for path in [".~other.lock", "missing.sc.bak", "notes.txt"] {
            std::fs::write(root.join(path), b"blocking").unwrap();
            assert!(!git.blocking_status().unwrap().is_empty(), "`{path}` must still block");
            std::fs::remove_file(root.join(path)).unwrap();
        }
        std::fs::write(root.join("Bracket.sc"), b"modified design").unwrap();
        assert!(!git.blocking_status().unwrap().is_empty(), "a tracked change must still block");
    }

    #[test]
    fn blocking_status_blocks_tracked_cache_edits_but_ignores_untracked_ones() {
        let root = crate::work_items::test_support::scratch_repo();
        std::fs::create_dir_all(root.join("cache")).unwrap();
        std::fs::create_dir_all(root.join(".intcad/cache")).unwrap();
        std::fs::write(root.join("cache/x.json"), b"one").unwrap();
        std::fs::write(root.join(".intcad/cache/y.json"), b"one").unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "--", "cache/x.json", ".intcad/cache/y.json"]).unwrap();
        git.text(&["commit", "-qm", "cache files"]).unwrap();

        std::fs::write(root.join("cache/untracked.json"), b"local").unwrap();
        std::fs::write(root.join(".intcad/cache/untracked.json"), b"local").unwrap();
        assert!(git.blocking_status().unwrap().is_empty(), "untracked caches are local-only");

        std::fs::write(root.join("cache/x.json"), b"two").unwrap();
        assert!(git.blocking_status().unwrap().iter().any(|entry| entry.path == "cache/x.json"),
            "a tracked cache edit is project content");
        git.text(&["checkout", "--", "cache/x.json"]).unwrap();

        std::fs::write(root.join(".intcad/cache/y.json"), b"two").unwrap();
        assert!(git.blocking_status().unwrap().iter().any(|entry| entry.path == ".intcad/cache/y.json"),
            "a tracked cache edit under .intcad is project content");
    }

    #[test]
    fn blocking_status_ignores_a_crash_left_engine_temp_beside_a_design() {
        let root = crate::work_items::test_support::scratch_repo();
        std::fs::write(root.join("Box.sc"), b"design").unwrap();
        std::fs::write(root.join("Part.json"), b"{}").unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "--", "Box.sc", "Part.json"]).unwrap();
        git.text(&["commit", "-qm", "designs"]).unwrap();

        let temp = format!(".Box.sc.new.{}.123456789.tmp", std::process::id());
        std::fs::write(root.join(&temp), b"half a save").unwrap();
        std::fs::write(root.join("Part.json.bak"), b"legacy json backup").unwrap();
        assert!(git.blocking_status().unwrap().is_empty(), "engine temp and a JSON design backup are local");

        let orphan = format!(".Missing.sc.new.{}.123456789.tmp", std::process::id());
        std::fs::write(root.join(&orphan), b"not beside a design").unwrap();
        assert!(git.blocking_status().unwrap().iter().any(|entry| entry.path == orphan),
            "the temp shape alone is not enough");
        std::fs::remove_file(root.join(&orphan)).unwrap();

        std::fs::write(root.join("notes.txt"), b"notes").unwrap();
        std::fs::write(root.join("notes.txt.bak"), b"not a design").unwrap();
        assert!(git.blocking_status().unwrap().iter().any(|entry| entry.path == "notes.txt.bak"),
            "a non-design backup still blocks");
    }

    #[test]
    fn status_entries_parse_renames_and_spaces() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        std::fs::write(root.join("a file.txt"), b"one").unwrap();
        git.output(&["add", "a file.txt"]).unwrap();
        let output = git
            .output(&[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "-m",
                "one",
            ])
            .unwrap();
        assert!(output.status.success());
        assert!(
            git.status().unwrap().is_empty(),
            "a committed clean tree has no entries"
        );
        std::fs::rename(root.join("a file.txt"), root.join("b file.txt")).unwrap();
        git.output(&["add", "-A"]).unwrap();
        let status = git.status().unwrap();
        let renamed = status
            .iter()
            .find(|entry| entry.code.starts_with('R'))
            .expect("rename is reported");
        assert_eq!(renamed.path, "b file.txt");
        assert_eq!(renamed.original.as_deref(), Some("a file.txt"));
    }

    #[test]
    fn unsafe_configuration_refuses_a_local_filter() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        git.text(&["config", "--local", "filter.guard.clean", "cat"]).unwrap();
        let found = git.unsafe_configuration().unwrap();
        assert!(
            found.iter().any(|entry| entry.contains("filter.guard.clean")),
            "{found:?}"
        );
    }

    #[test]
    fn unsafe_configuration_refuses_a_filter_in_a_local_include() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let included = root.join("included.gitconfig");
        std::fs::write(&included, b"[filter \"included\"]\n\tclean = cat\n").unwrap();
        git.text(&["config", "--local", "include.path", included.to_str().unwrap()]).unwrap();
        let found = git.unsafe_configuration().unwrap();
        assert!(
            found.iter().any(|entry| entry.contains("filter.included.clean")),
            "{found:?}"
        );
    }

    #[test]
    fn unsafe_configuration_refuses_a_worktree_filter() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        git.text(&["config", "--local", "extensions.worktreeConfig", "true"]).unwrap();
        git.text(&["config", "--worktree", "filter.worktree.clean", "cat"]).unwrap();
        let found = git.unsafe_configuration().unwrap();
        assert!(
            found.iter().any(|entry| entry.contains("filter.worktree.clean")),
            "{found:?}"
        );
    }

    #[test]
    fn unsafe_configuration_reads_spaced_subsections_and_multiline_values() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        git.text(&["config", "--local", "filter.my lfs.clean", "cat"]).unwrap();
        git.text(&["config", "--local", "filter.multiline.clean", "line one\nline two"]).unwrap();
        let found = git.unsafe_configuration().unwrap();
        assert!(
            found.iter().any(|entry| entry.contains("filter.my lfs.clean")),
            "{found:?}"
        );
        assert!(
            found.iter().any(|entry| entry.contains("line one\nline two")),
            "{found:?}"
        );
    }

    #[test]
    fn scoped_config_parser_trusts_user_scopes_and_refuses_repository_scopes() {
        let entries = parse_untrusted_config(
            b"system\0filter.lfs.clean\ngit-lfs clean -- %f\0\
              global\0filter.lfs.smudge\ngit-lfs smudge -- %f\0\
              command\0filter.lfs.process\ngit-lfs filter-process\0\
              local\0filter.local.clean\ncat\0\
              worktree\0core.fsmonitor\ntrue\0\
              submodule\0filter.unknown.clean\ncat\0",
        )
        .unwrap();
        let scopes: Vec<_> = entries
            .iter()
            .map(|entry| (entry.scope.as_str(), entry.key.as_str()))
            .collect();
        assert_eq!(
            scopes,
            [
                ("local", "filter.local.clean"),
                ("worktree", "core.fsmonitor"),
                ("submodule", "filter.unknown.clean"),
            ]
        );
    }

    #[test]
    fn scoped_config_parser_keeps_spaces_and_newlines_out_of_the_separators() {
        let entries = parse_untrusted_config(
            b"local\0filter.my lfs.clean\ncat\0\
              local\0filter.multi.clean\nline one\nline two\0\
              local\0filter.bare.clean\0\
              local\0filter.empty.clean\n\0",
        )
        .unwrap();
        assert_eq!(entries[0].key, "filter.my lfs.clean");
        assert_eq!(entries[0].value, "cat");
        assert_eq!(entries[1].key, "filter.multi.clean");
        assert_eq!(entries[1].value, "line one\nline two");
        assert_eq!(entries[2].key, "filter.bare.clean");
        assert_eq!(entries[2].value, "");
        assert_eq!(entries[3].key, "filter.empty.clean");
        assert_eq!(entries[3].value, "");
    }

    #[test]
    fn scoped_config_parser_rejects_output_it_cannot_read() {
        assert!(parse_untrusted_config(b"local\0").is_err());
        assert!(parse_untrusted_config(b"local").is_err());
        assert!(parse_untrusted_config(b"local\0\0filter.x.clean\ncat\0").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn git_open_refuses_a_git_older_than_2_26() {
        use std::os::unix::fs::PermissionsExt;
        let parent = crate::work_items::test_support::Temp::new("old-git-floor");
        let bin = parent.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let fake = bin.join("git");
        let git = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|directory| directory.join("git"))
            .find(|candidate| std::fs::metadata(candidate).is_ok_and(|metadata| {
                metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
            })).expect("real Git on PATH");
        std::fs::write(
            &fake,
            b"#!/bin/sh\nif [ -f \"$INTCAD_OLD_GIT_TEST/old\" ]; then\n\
              for last; do :; done\n\
              case \"$last\" in version|--version) echo 'git version 2.25.9'; exit 0;; esac\n\
              printf '%s\\n' \"$*\" >> \"$INTCAD_OLD_GIT_TEST/repository-commands\"\n\
              fi\nexec \"$INTCAD_REAL_GIT\" \"$@\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "work_items::git::tests::old_git_floor_child",
            ])
            .env("PATH", path)
            .env("INTCAD_OLD_GIT_TEST", &parent)
            .env("INTCAD_REAL_GIT", git)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"),
            "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
    }

    #[test]
    fn acquiring_the_writer_lock_drops_cached_repository_facts() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        assert!(git.unsafe_configuration().unwrap().is_empty());
        // Bypass Git::text, which invalidates its own config cache, to model a fact changed by
        // something other than this handle.
        let status = std::process::Command::new("git")
            .current_dir(&root)
            .args(["config", "filter.fixture.smudge", "cat"])
            .status().unwrap();
        assert!(status.success());
        let _lock = crate::work_items::Lock::acquire(&git).unwrap();
        assert!(git.unsafe_configuration().unwrap().iter().any(|entry| entry.contains("filter.fixture.smudge")),
            "the writer lock must start with fresh repository facts");
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "launched by git_open_refuses_a_git_older_than_2_26"]
    fn old_git_floor_child() {
        use crate::project::tickets::Host;
        use crate::work_items::{PageError, WorkItems};
        use serde_json::json;
        fn snapshot(root: &Path) -> std::collections::BTreeMap<PathBuf, Option<Vec<u8>>> {
            let mut entries = std::collections::BTreeMap::new();
            for entry in std::fs::read_dir(root).unwrap() {
                let entry = entry.unwrap();
                if entry.file_type().unwrap().is_dir() {
                    entries.insert(entry.path(), None);
                    entries.extend(snapshot(&entry.path()));
                } else {
                    entries.insert(entry.path(), Some(std::fs::read(entry.path()).unwrap()));
                }
            }
            entries
        }
        let parent = PathBuf::from(std::env::var_os("INTCAD_OLD_GIT_TEST").unwrap());
        let create = |name| {
            crate::project::create(&parent, name, name).unwrap();
            parent.join(name)
        };
        let blank = create("Blank");
        let existing = create("Existing");
        let apply = create("Apply");
        let command_root = create("Command");
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["config", "--local", "maintenance.auto", "false"],
            &["config", "--local", "gc.auto", "0"],
        ] {
            assert!(crate::path::git_program().current_dir(&existing).args(args).status().unwrap().success());
        }
        let good = WorkItems::plan_init(&apply).unwrap();
        let confirmation = WorkItems::plan_init(&command_root).unwrap().confirmation().unwrap();
        WorkItems::apply_init_with_identity(
            &WorkItems::plan_init(&existing).unwrap(), Some(("Test", "test@example.invalid")),
        ).unwrap();
        let before = [&blank, &existing, &apply, &command_root].map(|root| snapshot(root));
        std::fs::write(parent.join("old"), "").unwrap();
        let opened = Git::open(&existing).err().unwrap();
        let previews = [&blank, &existing].map(|root| WorkItems::plan_init(root).err());
        let applied = WorkItems::apply_init_with_identity(&good, Some(("Test", "test@example.invalid"))).err();
        let host = Host { enabled: true, ..Host::default() };
        let commands = ["work_item.init_preview", "work_item.init"].map(|cmd| {
            crate::command::execute(&mut solidcraft_engine::Session::default(), &host, cmd,
                &json!({"path": command_root, "confirmation": confirmation})).unwrap()
        });
        let after = [&blank, &existing, &apply, &command_root].map(|root| snapshot(root));
        assert_eq!(before, after, "no file or directory may be created or changed with unsupported Git");
        assert!(!parent.join("repository-commands").exists(), "old Git may only be asked its version");
        let found = Version(2, 25, 9);
        let required = Version(2, 26, 0);
        assert!(matches!(opened, GitError::TooOld { found: actual, required: floor }
            if (actual, floor) == (found, required)));
        assert_eq!(opened.to_string(), "Work Items needs Git 2.26.0 or later; this computer has Git 2.25.9");
        for notice in [PageError::of_git(&opened), PageError::of_git_read(&opened)] {
            assert_eq!(notice.situation().code(), "git_too_old");
        }
        for error in previews.into_iter().chain([applied]) {
            let error = error.expect("initialization refuses Git 2.25.9");
            assert!(matches!(error, crate::work_items::StoreError::Git(GitError::TooOld { found: actual, required: floor })
                if (actual, floor) == (found, required)), "{error:?}");
            for notice in [PageError::of_store(&error), PageError::of_store_read(&error)] {
                assert_eq!(notice.situation().code(), "git_too_old");
                assert_eq!(notice.localized(false).0, "The installed Git is too old.");
                assert_eq!(notice.localized(false).1, "Install a newer version of Git, then restart IntCAD.");
                assert!(notice.details().contains("2.25.9"));
            }
        }
        for result in commands {
            assert!(matches!(result, Err(solidcraft_engine::EngineError::Refused { ref reason, .. })
                if reason.contains("2.25.9") && reason.contains("2.26")), "{result:?}");
        }
    }
}
