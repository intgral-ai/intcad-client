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
                    "another writer{owner} holds the project lock at `{}`; wait for it to finish or remove the stale lock after checking",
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
}

/// A kernel-locked guard and a diagnostic owner record. Never unlink the guard.
#[derive(Debug)]
pub struct Lock {
    path: PathBuf,
    held: Held,
    token: String,
    guard: File,
}

impl Lock {
    /// Take the lock beside the repository's private Work Items state.
    pub fn acquire(git: &Git) -> Result<Self, LockError> {
        Self::acquire_inner(git, false)
    }

    /// Explicit recovery may retire the marker of a writer that no longer holds its guard.
    pub(super) fn acquire_for_recovery(git: &Git) -> Result<Self, LockError> {
        Self::acquire_inner(git, true)
    }

    fn acquire_inner(git: &Git, recover: bool) -> Result<Self, LockError> {
        let dir = git.private("lock").map_err(|error| LockError::Io {
            path: PathBuf::new(),
            message: error.to_string(),
        })?;
        let path = dir.join("writer.lock");
        let guard_path = dir.join("writer.guard");
        let guard_io = |error: std::io::Error| LockError::Io {
            path: guard_path.clone(), message: error.to_string(),
        };
        if std::fs::symlink_metadata(&guard_path).is_ok_and(|meta| !meta.is_file()) {
            return Err(LockError::Io { path: guard_path, message: "expected a regular writer guard".into() });
        }
        let mut guard = OpenOptions::new().read(true).write(true).create(true).truncate(false)
            .open(&guard_path).map_err(guard_io)?;
        match guard.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(busy(&path)),
            Err(TryLockError::Error(error)) => return Err(guard_io(error)),
        }
        let mut token = String::new();
        guard.read_to_string(&mut token).map_err(guard_io)?;
        if token.is_empty() {
            token = super::format::new_id();
            guard.write_all(token.as_bytes()).and_then(|()| guard.sync_all()).map_err(guard_io)?;
        }
        if recover {
            match std::fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_file() => {
                    let record = std::fs::read(&path).ok()
                        .and_then(|bytes| serde_json::from_slice::<OwnerRecord>(&bytes).ok());
                    if record.as_ref().and_then(|record| record.guard_token.as_deref()) != Some(token.as_str()) {
                        return Err(busy(&path));
                    }
                    // A current writer could not have made this record without the same guard.
                    std::fs::remove_file(&path).map_err(|error| LockError::Io {
                        path: path.clone(), message: error.to_string(),
                    })?;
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
        let record = OwnerRecord { pid: held.pid, started_unix_nanos: held.started_unix_nanos, guard_token: Some(token.clone()) };
        let text = serde_json::to_vec(&record).map_err(|error| LockError::Io {
            path: path.clone(), message: error.to_string(),
        })?;
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(&text)
                    .and_then(|()| file.sync_all())
                    .map_err(|error| LockError::Io {
                        path: path.clone(),
                        message: error.to_string(),
                    })?;
                Ok(Self { path, held, token, guard })
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Err(busy(&path)),
            Err(error) => Err(LockError::Io {
                path,
                message: error.to_string(),
            }),
        }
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

fn busy(path: &Path) -> LockError {
    let pid = if std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file()) {
        std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice::<Held>(&bytes).ok()).map(|held| held.pid)
    } else { None };
    LockError::Busy { pid, path: path.to_path_buf() }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // Only the lock this process made is removed; a replaced lock belongs to another writer.
        if std::fs::symlink_metadata(&self.path).is_ok_and(|meta| meta.is_file())
            && let Ok(text) = std::fs::read_to_string(&self.path)
            && let Ok(found) = serde_json::from_str::<OwnerRecord>(&text)
            && found.pid == self.held.pid
            && found.started_unix_nanos == self.held.started_unix_nanos
            && found.guard_token.as_deref() == Some(self.token.as_str())
        {
            let _ = std::fs::remove_file(&self.path);
        }
        let _ = self.guard.unlock();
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
    fn a_second_acquire_is_busy_until_the_first_drops() {
        let repo = super::super::test_support::scratch_repo();
        let git = Git::open(&repo).unwrap();
        let first = Lock::acquire(&git).unwrap();
        let second = Lock::acquire(&git).unwrap_err();
        assert!(matches!(second, LockError::Busy { .. }));
        assert!(super::super::action::recover(&git).is_err());
        assert!(!first.path().exists() || first.path().is_file());
        drop(first);
        let again = Lock::acquire(&git).unwrap();
        drop(again);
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
    fn recovery_refuses_a_marker_from_a_replaced_guard() {
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let lock = Lock::acquire(&git).unwrap();
        let marker = lock.path().to_path_buf();
        let old_record = std::fs::read(&marker).unwrap();
        drop(lock);
        std::fs::remove_file(marker.with_file_name("writer.guard")).unwrap();
        std::fs::write(&marker, &old_record).unwrap();
        assert!(Lock::acquire_for_recovery(&git).is_err());
        assert_eq!(std::fs::read(&marker).unwrap(), old_record);
        std::fs::remove_dir_all(root).unwrap();
    }
}
