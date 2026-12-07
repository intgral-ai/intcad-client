//! One writer at a time, for one project work tree.

use std::fmt;
use std::fs::OpenOptions;
use std::io::Write;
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

/// An exclusive writer lock, removed when the holder drops it.
#[derive(Debug)]
pub struct Lock {
    path: PathBuf,
    held: Held,
}

impl Lock {
    /// Take the lock beside the repository's private Work Items state.
    pub fn acquire(git: &Git) -> Result<Self, LockError> {
        let dir = git.private("lock").map_err(|error| LockError::Io {
            path: PathBuf::new(),
            message: error.to_string(),
        })?;
        let path = dir.join("writer.lock");
        let held = Held {
            pid: std::process::id(),
            started_unix_nanos: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0),
        };
        let text = serde_json::to_vec(&held).unwrap_or_default();
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(&text)
                    .and_then(|()| file.sync_all())
                    .map_err(|error| LockError::Io {
                        path: path.clone(),
                        message: error.to_string(),
                    })?;
                Ok(Self { path, held })
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let pid = std::fs::read_to_string(&path)
                    .ok()
                    .and_then(|text| serde_json::from_str::<Held>(&text).ok())
                    .map(|held| held.pid);
                Err(LockError::Busy { pid, path })
            }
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

impl Drop for Lock {
    fn drop(&mut self) {
        // Only the lock this process made is removed; a replaced lock belongs to another writer.
        if let Ok(text) = std::fs::read_to_string(&self.path)
            && let Ok(found) = serde_json::from_str::<Held>(&text)
            && found == self.held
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
    fn a_second_acquire_is_busy_until_the_first_drops() {
        let repo = super::super::test_support::scratch_repo();
        let git = Git::open(&repo).unwrap();
        let first = Lock::acquire(&git).unwrap();
        let second = Lock::acquire(&git).unwrap_err();
        assert!(matches!(second, LockError::Busy { .. }));
        assert!(!first.path().exists() || first.path().is_file());
        drop(first);
        let again = Lock::acquire(&git).unwrap();
        drop(again);
    }
}
