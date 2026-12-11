//! Scratch repositories for the Work Items tests. Every call makes a new directory; nothing is
//! shared between tests, so they can run in parallel.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// A directory removed, recursively, when the test ends.
pub struct Temp {
    path: PathBuf,
}

impl Temp {
    pub fn new(label: &str) -> Self {
        let unique = format!(
            "intcad-work-items-{label}-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&path).expect("a scratch directory can be made");
        Self { path }
    }
    /// Keep the directory for inspection and return its path.
    pub fn keep(mut self) -> PathBuf {
        let path = std::mem::replace(&mut self.path, PathBuf::new());
        std::mem::forget(self);
        path
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        if !self.path.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

/// A new empty repository with one baseline commit and a fixed test identity.
pub fn scratch_repo() -> PathBuf {
    let temp = Temp::new("repo");
    let path = temp.keep();
    let run = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(&path)
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", &path)
            .env("LC_ALL", "C")
            .output()
            .expect("git runs");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    run(&["init", "-q", "-b", "main", "."]);
    run(&["config", "user.name", "IntCAD Test"]);
    run(&["config", "user.email", "test@example.invalid"]);
    // A commit can otherwise start a detached `git maintenance run --auto`, which creates
    // `.git/objects/maintenance.lock` after the commit returns and races scratch-folder removal.
    run(&["config", "gc.auto", "0"]);
    run(&["config", "maintenance.auto", "false"]);
    std::fs::write(path.join("README.md"), b"# Synthetic project\n").unwrap();
    run(&["add", "README.md"]);
    run(&["commit", "-q", "-m", "baseline"]);
    path
}
