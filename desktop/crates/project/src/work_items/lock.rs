//! One writer at a time, for one project work tree.

use std::fmt;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::git::{Git, GitError};

/// Why the writer lock could not be taken.
#[derive(Debug)]
pub enum LockError {
    /// Another process is recording an action.
    Busy { pid: Option<u32>, path: PathBuf },
    /// The lock file could not be made or read.
    Io { path: PathBuf, message: String },
}

impl fmt::Display for LockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy { pid, path } => {
                let owner = pid.map(|pid| format!(" process {pid}")).unwrap_or_default();
                write!(
                    f,
                    "another writer{owner} holds the project lock at `{}`; wait for it to finish, or run Work Items recovery if it exited. For an unverifiable lock, confirm no writer is active before manual repair",
                    path.display()
                )
            }
            Self::Io { path, message } => write!(
                f,
                "the project lock at `{}` could not be used: {message}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for LockError {}

impl From<GitError> for LockError {
    fn from(error: GitError) -> Self {
        Self::Io {
            path: PathBuf::new(),
            message: error.to_string(),
        }
    }
}

/// The contents of a held lock.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Held {
    pub pid: u32,
    pub started_unix_nanos: u128,
}

#[derive(Serialize, Deserialize)]
struct OwnerRecord {
    pid: u32,
    started_unix_nanos: u128,
    #[serde(default)]
    guard_token: Option<String>,
    #[serde(default)]
    guard_identity: Option<[u64; 2]>,
}

// Valid guard tokens are IDs (at most 128 ASCII bytes). The owner record
// written below is much smaller than its separate diagnostic budget.
const MAX_GUARD_BYTES: u64 = 128;
const MAX_OWNER_BYTES: u64 = 4096;

#[cfg(test)]
thread_local! {
    static IGNORE_GUARD_IDENTITY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Test-only: run `f` as a platform that has no stable guard file identity (Windows), so
/// recovery must prove the marker by its token alone. Everywhere else the Unix dev/ino check
/// stays in force.
#[cfg(test)]
pub(crate) fn ignore_guard_identity_for_test<T>(f: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            IGNORE_GUARD_IDENTITY.with(|flag| flag.set(self.0));
        }
    }
    let previous = IGNORE_GUARD_IDENTITY.with(|flag| flag.replace(true));
    let _restore = Restore(previous);
    f()
}

fn read_lock_bytes(reader: impl Read, limit: u64) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "existing writer lock data exceeds its size limit"));
    }
    Ok(bytes)
}

fn read_owner_bytes(path: &Path) -> std::io::Result<Vec<u8>> {
    read_lock_bytes(File::open(path)?, MAX_OWNER_BYTES)
}

/// A kernel-locked guard and a diagnostic owner record. Never unlink the guard.
/// The local filesystem must support file locks and hard links.
#[derive(Debug)]
pub struct Lock {
    path: PathBuf,
    held: Held,
    token: String,
    _guard: KernelGuard,
    retire_marker: bool,
}

#[derive(Debug)]
struct KernelGuard(File);

impl Drop for KernelGuard {
    fn drop(&mut self) {
        // Unlock refusal paths too, even if a concurrent subprocess is still before exec.
        let _ = self.0.unlock();
    }
}

/// A read-only view of the writer lock, for a project open or refresh. It neither creates the
/// private state directories nor takes the lock, and it never retires anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// No marker file: no writer has published one, or the previous one was retired.
    None,
    /// A marker exists and this cannot prove its writer gone (its guard is held, or the guard
    /// cannot be inspected). It may be a live writer in another window or process.
    Live { pid: Option<u32> },
    /// A marker exists but no process holds its guard: the writer exited between publishing the
    /// marker and retiring it. Explicit recovery can safely retire it.
    Stale { pid: Option<u32> },
}

impl Lock {
    /// Take the lock beside the repository's private Work Items state.
    pub fn acquire(git: &Git) -> Result<Self, LockError> {
        Self::acquire_inner(git, false)
    }

    /// What a project open can see of the writer lock, without creating or taking anything.
    ///
    /// Staleness is decided by the kernel lock on the writer guard, not by a PID: a live writer
    /// holds it for its whole lock, so a guard this can lock has no live holder. A marker is also
    /// never called stale when the guard cannot be checked. `acquire_for_recovery` repeats this
    /// proof under the guard it locks and requires the marker's recorded guard token to equal the
    /// token in that locked guard, plus its file identity where the platform has one (Unix), so an
    /// explicit recovery cannot steal a live lock. Windows has no stable guard identity; the
    /// token, read only under the guard lock, is the proof there.
    pub fn presence(git: &Git) -> Result<Presence, LockError> {
        let dir = lock_directory_read_only(git).map_err(|error| LockError::Io {
            path: PathBuf::new(),
            message: error.to_string(),
        })?;
        let path = dir.join("writer.lock");
        let guard_path = dir.join("writer.guard");
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => {}
            Ok(_) => return Ok(Presence::Live { pid: None }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Presence::None),
            Err(error) => return Err(LockError::Io { path, message: error.to_string() }),
        }
        let pid = read_owner_bytes(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Held>(&bytes).ok())
            .map(|held| held.pid);
        if !std::fs::symlink_metadata(&guard_path).is_ok_and(|meta| meta.is_file()) {
            return Ok(Presence::Live { pid });
        }
        let guard = match OpenOptions::new().read(true).write(true).open(&guard_path) {
            Ok(guard) => guard,
            Err(_) => return Ok(Presence::Live { pid }),
        };
        match guard.try_lock() {
            Ok(()) => {
                let _ = guard.unlock();
                Ok(Presence::Stale { pid })
            }
            Err(TryLockError::WouldBlock) => Ok(Presence::Live { pid }),
            Err(TryLockError::Error(error)) => Err(LockError::Io { path: guard_path, message: error.to_string() }),
        }
    }

    /// Explicit recovery may retire the marker of a writer that no longer holds its guard.
    pub(super) fn acquire_for_recovery(git: &Git) -> Result<Self, LockError> {
        Self::acquire_inner(git, true)
    }

    fn acquire_inner(git: &Git, recover: bool) -> Result<Self, LockError> {
        let dir = lock_directory(git).map_err(|error| LockError::Io {
            path: PathBuf::new(),
            message: error.to_string(),
        })?;
        let path = dir.join("writer.lock");
        let guard_path = dir.join("writer.guard");
        let guard_io = |error: std::io::Error| LockError::Io {
            path: guard_path.clone(), message: error.to_string(),
        };
        match std::fs::symlink_metadata(&guard_path) {
            Ok(meta) if meta.is_file() => {}
            Ok(_) => return Err(LockError::Io { path: guard_path, message: "expected a regular writer guard".into() }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                // Publish a fully seeded guard without ever writing into an existing file.
                // An existing file can be a hard link even when its path is in scope.
                let token = super::format::new_id();
                let temporary = dir.join(format!("{token}.guard-preparing"));
                let mut file = OpenOptions::new().write(true).create_new(true)
                    .open(&temporary).map_err(guard_io)?;
                let prepared = file.write_all(token.as_bytes()).and_then(|()| file.sync_all());
                drop(file);
                let published = prepared.and_then(|()| match std::fs::hard_link(&temporary, &guard_path) {
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
                    result => result,
                });
                #[cfg(test)]
                if published.is_ok()
                    && std::env::var("INTCAD_TEST_ACTION_STOP").as_deref() == Ok("guard-published")
                {
                    std::process::exit(77);
                }
                let _ = std::fs::remove_file(&temporary);
                published.map_err(guard_io)?;
                if !std::fs::symlink_metadata(&guard_path).map_err(guard_io)?.is_file() {
                    return Err(LockError::Io { path: guard_path, message: "expected a regular writer guard".into() });
                }
            }
            Err(error) => return Err(guard_io(error)),
        }
        let guard = OpenOptions::new().read(true).write(true)
            .open(&guard_path).map_err(guard_io)?;
        match guard.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(busy(&path)),
            Err(TryLockError::Error(error)) => return Err(guard_io(error)),
        }
        let mut guard = KernelGuard(guard);
        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::MetadataExt;
            let metadata = guard.0.metadata().map_err(guard_io)?;
            Some([metadata.dev(), metadata.ino()])
        };
        #[cfg(not(unix))]
        let identity = None;
        #[cfg(test)]
        let identity = if IGNORE_GUARD_IDENTITY.with(|flag| flag.get()) { None } else { identity };
        let token = read_lock_bytes(&mut guard.0, MAX_GUARD_BYTES).map_err(guard_io)?;
        let token = String::from_utf8(token)
            .map_err(|error| guard_io(std::io::Error::new(std::io::ErrorKind::InvalidData, error)))?;
        super::format::safe_id(&token).map_err(|_| LockError::Io {
            path: guard_path.clone(), message: "the existing writer guard has no valid token; repair the guard before retrying".into(),
        })?;
        #[cfg(unix)]
        if recover {
            use std::os::unix::fs::MetadataExt;
            // Only retire the token-named staging entry if it is another name
            // for this exact locked guard. Never scan or remove unrelated files.
            let temporary = dir.join(format!("{token}.guard-preparing"));
            match std::fs::symlink_metadata(&temporary) {
                Ok(meta) if meta.is_file() && identity == Some([meta.dev(), meta.ino()]) => {
                    match std::fs::remove_file(&temporary) {
                        Ok(()) => {}
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                        Err(error) => return Err(guard_io(error)),
                    }
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(guard_io(error)),
            }
        }
        if recover {
            match std::fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_file() => {
                    let record = read_owner_bytes(&path).ok()
                        .and_then(|bytes| serde_json::from_slice::<OwnerRecord>(&bytes).ok())
                        // The token in the marker must equal the token in the guard this call
                        // locked; that proves no other writer published it. Where the platform
                        // gives the guard a stable file identity (Unix), the recorded identity
                        // must match too, so a replaced guard holding copied bytes is refused.
                        // Windows has no dev/ino pair here: the locked guard's token is its proof.
                        .filter(|record| record.guard_token.as_deref() == Some(token.as_str())
                            && identity.is_none_or(|identity| record.guard_identity == Some(identity)))
                        .ok_or_else(|| busy(&path))?;
                    // Keep the old marker in place so legacy writers cannot enter during recovery.
                    git.clear_facts();
                    return Ok(Self {
                        path, token, _guard: guard, retire_marker: false,
                        held: Held { pid: record.pid, started_unix_nanos: record.started_unix_nanos },
                    });
                }
                Ok(_) => return Err(busy(&path)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(LockError::Io { path, message: error.to_string() }),
            }
        }
        let held = Held {
            pid: std::process::id(),
            started_unix_nanos: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0),
        };
        let record = OwnerRecord {
            pid: held.pid, started_unix_nanos: held.started_unix_nanos,
            guard_token: Some(token.clone()), guard_identity: identity,
        };
        let text = serde_json::to_vec(&record).map_err(|error| LockError::Io {
            path: path.clone(), message: error.to_string(),
        })?;
        let temporary = dir.join(format!("{}.preparing", super::format::new_id()));
        let mut file = OpenOptions::new().write(true).create_new(true).open(&temporary)
            .map_err(|error| LockError::Io { path: temporary.clone(), message: error.to_string() })?;
        let prepared = file.write_all(&text).and_then(|()| file.sync_all());
        drop(file);
        let result = prepared.and_then(|()| {
            #[cfg(test)]
            if std::env::var("INTCAD_TEST_ACTION_STOP").as_deref() == Ok("lock-marker-prepared") {
                std::process::exit(77);
            }
            // Publication must not replace a marker installed by a legacy writer.
            std::fs::hard_link(&temporary, &path)
        });
        let _ = std::fs::remove_file(&temporary);
        match result {
            Ok(()) => {
                git.clear_facts();
                Ok(Self { path, held, token, _guard: guard, retire_marker: true })
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Err(busy(&path)),
            Err(error) => Err(LockError::Io {
                path,
                message: format!(
                    "could not publish the writer record as a hard link: {error}; use a local checkout on a filesystem that supports file locks and hard links"
                ),
            }),
        }
    }

    pub(super) fn finish_recovery(&mut self) {
        self.retire_marker = true;
    }

    /// The held lock's path, for diagnostics.
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// The process that holds it.
    pub fn pid(&self) -> u32 {
        self.held.pid
    }
}

/// The writer lock's directory under the repository's shared Git directory, so all linked
/// worktrees of one repository serialize their writes. Every component is checked; a symlink or
/// non-directory is refused instead of followed.
fn lock_directory(git: &Git) -> Result<PathBuf, GitError> {
    let mut path = git.common_dir()?.join("intcad-work-items");
    super::git::ensure_private_directory(&path)?;
    path.push("lock");
    super::git::ensure_private_directory(&path)?;
    Ok(path)
}

/// The same location without creating it, for a read-only presence check.
fn lock_directory_read_only(git: &Git) -> Result<PathBuf, GitError> {
    Ok(git.common_dir()?.join("intcad-work-items").join("lock"))
}

fn busy(path: &Path) -> LockError {
    let pid = if std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file()) {
        read_owner_bytes(path).ok().and_then(|bytes| serde_json::from_slice::<Held>(&bytes).ok()).map(|held| held.pid)
    } else { None };
    LockError::Busy { pid, path: path.to_path_buf() }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // Only the lock this process made is removed; a replaced lock belongs to another writer.
        if self.retire_marker
            && std::fs::symlink_metadata(&self.path).is_ok_and(|meta| meta.is_file())
            && let Ok(bytes) = read_owner_bytes(&self.path)
            && let Ok(found) = serde_json::from_slice::<OwnerRecord>(&bytes)
            && found.pid == self.held.pid
            && found.started_unix_nanos == self.held.started_unix_nanos
            && found.guard_token.as_deref() == Some(self.token.as_str())
        {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Whether a process that recorded a stale lock still exists. Linux exposes `/proc`; elsewhere
/// the caller must decide, so the answer is `None`.
pub fn owner_is_alive(pid: u32) -> Option<bool> {
    if cfg!(target_os = "linux") {
        Some(Path::new(&format!("/proc/{pid}")).exists())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_linked_worktree_waits_for_the_shared_writer_lock() {
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let copy = root.parent().unwrap().join(format!("intcad-lock-worktree-{}", super::super::format::new_id()));
        let text = copy.to_string_lossy().into_owned();
        git.text(&["worktree", "add", "--detach", "--quiet", &text, "HEAD"]).unwrap();
        let copy_git = Git::open(&copy).unwrap();
        let first = Lock::acquire(&git).unwrap();
        let second = Lock::acquire(&copy_git).unwrap_err();
        assert!(matches!(second, LockError::Busy { .. }), "a linked worktree shares the repository's writer lock: {second}");
        drop(first);
        drop(Lock::acquire(&copy_git).unwrap());
        let _ = git.text(&["worktree", "remove", "--force", &text]);
        let _ = std::fs::remove_dir_all(&copy);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_second_acquire_is_busy_until_the_first_drops() {
        let repo = super::super::test_support::scratch_repo();
        let git = Git::open(&repo).unwrap();
        let first = Lock::acquire(&git).unwrap();
        let second = Lock::acquire(&git).unwrap_err();
        assert!(matches!(second, LockError::Busy { .. }));
        assert!(super::super::action::recover(&git).is_err());
        assert!(ignore_guard_identity_for_test(|| super::super::action::recover(&git)).is_err(),
            "a live holder is never stolen, even where recovery proves the marker by token alone");
        assert!(!first.path().exists() || first.path().is_file());
        drop(first);
        let again = Lock::acquire(&git).unwrap();
        drop(again);
    }

    #[test]
    #[cfg(unix)]
    fn scoped_write_can_resume_after_interrupted_guard_publication() {
        use crate::project::tickets::{self, Actor, Draft, Limit, Person, Who};
        use solidcraft_io::vfs::{self, PathScope};
        use std::os::unix::fs::MetadataExt;
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::lock::tests::interrupt_guard_child"])
            .env("INTCAD_TEST_ACTION_ROOT", &root)
            .env("INTCAD_TEST_ACTION_STOP", "guard-published")
            .status().unwrap();
        assert_eq!(status.code(), Some(77));
        let guard = git.private("lock").unwrap().join("writer.guard");
        assert_eq!(std::fs::metadata(&guard).unwrap().nlink(), 2);
        let unrelated = guard.with_file_name("other.guard-preparing");
        std::fs::write(&unrelated, b"unrelated").unwrap();
        assert!(super::super::action::recover(&git).unwrap().is_empty());
        assert_eq!(std::fs::read(unrelated).unwrap(), b"unrelated");
        let person = Person { account: "fixture".into(), name: "Pat".into() };
        std::fs::create_dir_all(root.join(".intcad")).unwrap();
        vfs::scoped(Some(PathScope::new([root.clone()])), || {
            tickets::create(&root, Draft { title: "After recovery".into(), ..Default::default() },
                &Who::of(Actor::Person, Some(&person)), &Limit::default()).unwrap();
        });
        assert_eq!(std::fs::metadata(&guard).unwrap().nlink(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[cfg(unix)]
    #[ignore = "launched by scoped_write_can_resume_after_interrupted_guard_publication"]
    fn interrupt_guard_child() {
        let root = std::env::var_os("INTCAD_TEST_ACTION_ROOT").unwrap();
        Lock::acquire(&Git::open(std::path::Path::new(&root)).unwrap()).unwrap();
    }

    #[test]
    fn acquisition_does_not_seed_an_existing_empty_guard() {
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let file = root.join("unrelated.txt");
        std::fs::write(&file, b"").unwrap();
        let dir = git.private("lock").unwrap();
        std::fs::hard_link(&file, dir.join("writer.guard")).unwrap();
        assert!(Lock::acquire(&git).is_err());
        assert!(std::fs::read(&file).unwrap().is_empty());
        assert!(!dir.join("writer.lock").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn panel_delivery_acquisition_caps_an_existing_guard_before_decoding_its_contents() {
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let guard = git.private("lock").unwrap().join("writer.guard");
        let mut bytes = vec![b'a'; 4096];
        bytes.push(0xff);
        std::fs::write(&guard, &bytes).unwrap();
        let result = Lock::acquire(&git);
        assert!(result.unwrap_err().to_string().contains("size limit"));
        assert_eq!(std::fs::read(guard).unwrap(), bytes);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn presence_distinguishes_a_live_lock_from_a_crashed_marker() {
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        assert_eq!(Lock::presence(&git).unwrap(), Presence::None);
        let lock = Lock::acquire(&git).unwrap();
        match Lock::presence(&git).unwrap() {
            Presence::Live { pid } => assert_eq!(pid, Some(std::process::id()), "the live writer is reported"),
            other => panic!("a held lock is live: {other:?}"),
        }
        let marker = lock.path().to_path_buf();
        let record = std::fs::read(&marker).unwrap();
        drop(lock);
        std::fs::write(&marker, &record).unwrap();
        assert!(matches!(Lock::presence(&git).unwrap(), Presence::Stale { .. }),
            "a marker whose guard can be locked has no live writer");
        assert!(super::super::action::recover(&git).unwrap().is_empty());
        assert!(!marker.exists(), "recovery retires the interrupted marker");
        assert_eq!(Lock::presence(&git).unwrap(), Presence::None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn presence_does_not_create_private_state() {
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        assert_eq!(Lock::presence(&git).unwrap(), Presence::None);
        assert!(!git.common_dir().unwrap().join("intcad-work-items").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recovery_never_reclaims_a_legacy_lock_without_kernel_ownership_evidence() {
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let path = git.private("lock").unwrap().join("writer.lock");
        let bytes = serde_json::to_vec(&Held { pid: u32::MAX, started_unix_nanos: 0 }).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        assert!(super::super::action::recover(&git).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recovery_refuses_a_marker_whose_guard_token_does_not_match() {
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let lock = Lock::acquire(&git).unwrap();
        let marker = lock.path().to_path_buf();
        let mut record: serde_json::Value = serde_json::from_slice(&std::fs::read(&marker).unwrap()).unwrap();
        record["guard_token"] = serde_json::Value::from(super::super::format::new_id());
        std::fs::write(&marker, serde_json::to_vec(&record).unwrap()).unwrap();
        drop(lock);
        let before = std::fs::read(&marker).unwrap();
        assert!(ignore_guard_identity_for_test(|| super::super::action::recover(&git)).is_err(),
            "a marker naming another guard is not retired");
        assert_eq!(std::fs::read(&marker).unwrap(), before);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn recovery_refuses_a_marker_from_a_replaced_guard() {
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let lock = Lock::acquire(&git).unwrap();
        let marker = lock.path().to_path_buf();
        let old_record = std::fs::read(&marker).unwrap();
        let guard = marker.with_file_name("writer.guard");
        let displaced = guard.with_extension("displaced");
        std::fs::rename(&guard, &displaced).unwrap();
        std::fs::copy(displaced, guard).unwrap();
        assert!(Lock::acquire_for_recovery(&git).is_err());
        assert_eq!(std::fs::read(&marker).unwrap(), old_record);
        drop(lock);
        std::fs::remove_dir_all(root).unwrap();
    }
}
