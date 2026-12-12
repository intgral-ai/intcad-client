//! Scratch repositories for the Work Items tests. Every call makes a new directory; nothing is
//! shared between tests, so they can run in parallel.

#[path = "../../tests/common/mod.rs"]
mod common;

pub use common::Temp;
use std::path::PathBuf;
use std::process::Command;

/// A new empty repository with one baseline commit and a fixed test identity.
pub fn scratch_repo() -> Temp {
    let path = Temp::new("repo");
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

#[test]
fn scratch_repo_is_removed_on_scope_exit() {
    let path = {
        let repo = scratch_repo();
        assert!(repo.join(".git").is_dir());
        repo.to_path_buf()
    };
    assert!(!path.exists(), "leaked {}", path.display());
}

#[test]
fn scratch_repo_is_removed_on_unwind() {
    let panic = std::panic::catch_unwind(|| {
        let repo = scratch_repo();
        assert!(repo.join(".git").is_dir());
        std::panic::panic_any(repo.to_path_buf());
    })
    .unwrap_err();
    let path = panic.downcast::<PathBuf>().unwrap();
    assert!(!path.exists(), "leaked {}", path.display());
}
