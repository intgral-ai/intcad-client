//! A writable single-design checkout separate from the pending merge.

use std::{fs, path::PathBuf};

use super::{Git, action::write_worktree_file, format,
    integrate::{owned_worktree, require_safe_scratch_config, run_text, write_owned_file},
    panel_preview::{ComparisonPreviewJob, MAX_BLOB_BYTES, reopen_editor_model}};

const FILE: &str = "Result.sc";
const OWNER: &str = "intcad-third-editor-owner";

/// The third-result editor's private state directory for one owner. `git.private` checks each
/// component with `symlink_metadata`, so even the dynamic owner name cannot follow a planted
/// link. Kept separate from `ThirdEdit` so the containment can be tested directly.
pub(super) fn editor_storage(git: &Git, owner: &str) -> Result<PathBuf, String> {
    git.private(&format!("editor-state/{owner}"))
        .map_err(|error| format!("could not create private editor state: {error}"))
}

pub(super) struct ThirdEdit {
    worktree: PathBuf,
    admin: PathBuf,
    owner: String,
    seed_blob: String,
    head: String,
    index: String,
    pub(super) actor: String,
    pub(super) path: String,
    pub(super) mode: String,
}

impl ThirdEdit {
    pub(super) fn start(pin: ComparisonPreviewJob, actor: &str) -> Result<Self, String> {
        let bytes = pin.checked_blob()?;
        reopen_editor_model(&bytes)?;
        let git = pin.git.exact_local_objects();
        let owner = format::new_id();
        let worktree = git.private("worktrees").map_err(|error| error.to_string())?.join(&owner);
        let tree = git.baseline_tree(&[(FILE.into(), pin.mode.clone(), pin.object.clone())])
            .map_err(|error| error.to_string())?;
        let head = git.commit_object(&tree, &[], "Work Items: third-result scratch seed\n").map_err(|error| error.to_string())?;
        git.worktree_add_unpopulated(&worktree, &head).map_err(|error| error.to_string())?;
        let result = (|| {
            let admin = owned_worktree(&git, &worktree).map_err(|error| error.to_string())?;
            require_safe_scratch_config(&worktree).map_err(|error| error.to_string())?;
            write_owned_file(&git, &admin, OWNER, owner.as_bytes(), false).map_err(|error| error.to_string())?;
            run_text(&worktree, &["read-tree", &tree]).map_err(|error| error.to_string())?;
            write_worktree_file(&worktree, FILE, &bytes, Some(&pin.mode)).map_err(|error| error.to_string())?;
            let status = run_text(&worktree, &["status", "--porcelain", "--untracked-files=all"]).map_err(|error| error.to_string())?;
            if !status.is_empty() {
                return Err("the third-result scratch seed is not a clean checkout".into());
            }
            let index = Self::index(&worktree)?;
            Ok(Self { worktree: worktree.clone(), admin, owner, seed_blob: pin.object, head, index, actor: actor.into(),
                path: pin.path, mode: pin.mode })
        })();
        result.map_err(|error: String| format!("{error}; check the retained scratch at `{}`", worktree.display()))
    }

    pub(super) fn file(&self) -> PathBuf {
        self.worktree.join(FILE)
    }

    pub(super) fn make_storage(&self, git: &Git) -> Result<PathBuf, String> {
        self.verify(git)?;
        editor_storage(git, &self.owner)
    }

    #[cfg(test)]
    pub(super) fn test_repo(label: &str) -> (PathBuf, PathBuf, Git) {
        let parent = crate::work_items::test_support::Temp::new(label).keep();
        let created = crate::project::create(&parent, "project", "Box").unwrap();
        let root = created.project.root().to_path_buf();
        let mut session = solidcraft_engine::Session::default();
        session.execute("solid.box", &serde_json::json!({"length": 10, "width": 10, "height": 10})).unwrap();
        std::fs::write(&created.design, solidcraft_engine::io::write_design(&session.doc)).unwrap();
        let run = |args: &[&str]| {
            let output = std::process::Command::new("git")
                .current_dir(&root)
                .args(args)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("HOME", &root)
                .env("LC_ALL", "C")
                .output()
                .unwrap();
            assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
        };
        run(&["init", "-q", "-b", "main", "."]);
        run(&["config", "user.name", "IntCAD Test"]);
        run(&["config", "user.email", "test@example.invalid"]);
        run(&["config", "gc.auto", "0"]);
        run(&["config", "maintenance.auto", "false"]);
        let git = Git::open(&root).unwrap();
        git.text(&["add", "--all"]).unwrap();
        git.text(&["commit", "-qm", "baseline"]).unwrap();
        (parent, root, git)
    }

    #[cfg(test)]
    pub(super) fn test_pin(git: &Git) -> ComparisonPreviewJob {
        let revision = git.resolve("HEAD").unwrap();
        let (mode, object) = git.tree_entry(&revision, "Box.sc").unwrap().unwrap();
        ComparisonPreviewJob { git: git.operation(), revision, path: "Box.sc".into(), stage: 0, mode, object }
    }

    fn index(worktree: &std::path::Path) -> Result<String, String> {
        run_text(worktree, &["ls-files", "--stage", "-v", "-z"]).map_err(|error| error.to_string())
    }

    fn verify(&self, git: &Git) -> Result<(), String> {
        let admin = owned_worktree(git, &self.worktree).map_err(|error| error.to_string())?;
        let matches = |name, expected: &str| fs::symlink_metadata(admin.join(name)).is_ok_and(|info| info.is_file())
            && fs::read_to_string(admin.join(name)).is_ok_and(|text| text.trim_end() == expected);
        if admin != self.admin || !matches(OWNER, &self.owner) || !matches("HEAD", &self.head) {
            return Err(format!("the third-result worktree identity changed; retained `{}`", self.worktree.display()));
        }
        require_safe_scratch_config(&self.worktree).map_err(|error| error.to_string())?;
        if Self::index(&self.worktree)? != self.index {
            return Err(format!("the third-result index changed; retained `{}`", self.worktree.display()));
        }
        for entry in fs::read_dir(&self.worktree).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let name = entry.file_name();
            // The normal editor atomically saves the previous version here.
            if !matches!(name.to_str(), Some(".git" | FILE | "Result.sc.bak"))
                || !entry.file_type().is_ok_and(|kind| kind.is_file())
            {
                return Err(format!("the third-result worktree has another file; retained `{}`", self.worktree.display()));
            }
        }
        Ok(())
    }

    /// Call only after the native host has stopped the editor process.
    pub(super) fn saved_bytes(&self, git: &Git) -> Result<Vec<u8>, String> {
        self.verify(git)?;
        let path = self.file();
        let bytes = super::action::read_contained_worktree_file(
            &self.worktree,
            &path,
            Some(MAX_BLOB_BYTES),
        )
        .map_err(|error| error.to_string())?;
        if git.hash_blob(&bytes).map_err(|error| error.to_string())? == self.seed_blob {
            return Err("save a changed design in the third-result editor before importing it".into());
        }
        reopen_editor_model(&bytes)?;
        self.verify(git)?;
        Ok(bytes)
    }

    /// Call only after the native host has stopped the editor process.
    pub(super) fn cancel(&self, git: &Git) -> Result<(), String> {
        self.verify(git)?;
        git.worktree_remove(&self.worktree).map_err(|error| format!("{error}; retained `{}`", self.worktree.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn third_result_start_refuses_a_symlinked_private_root() {
        let (parent, _root, git) = ThirdEdit::test_repo("third-symlink-root");
        let private = git.git_dir().join("intcad-work-items");
        let outside = crate::work_items::test_support::Temp::new("third-outside").keep();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, &private).unwrap();
        let error = match ThirdEdit::start(ThirdEdit::test_pin(&git), "alice") {
            Ok(_) => panic!("a symlinked private root must refuse the third-result start"),
            Err(error) => error,
        };
        assert!(error.contains("symlink") || error.contains("reparse"), "{error}");
        assert!(std::fs::read_dir(&outside).unwrap().next().is_none());
        std::fs::remove_dir_all(&outside).unwrap();
        std::fs::remove_dir_all(parent).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn third_edit_storage_refuses_a_symlinked_editor_state_after_start() {
        let (parent, _root, git) = ThirdEdit::test_repo("third-storage-symlink");
        let edit = ThirdEdit::start(ThirdEdit::test_pin(&git), "alice").unwrap();
        let private = git.git_dir().join("intcad-work-items");
        let outside = crate::work_items::test_support::Temp::new("third-storage-outside").keep();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, private.join("editor-state")).unwrap();
        let error = edit.make_storage(&git).unwrap_err();
        assert!(error.contains("symlink") || error.contains("reparse"), "{error}");
        assert!(std::fs::read_dir(&outside).unwrap().next().is_none());
        let _ = edit.cancel(&git);
        std::fs::remove_dir_all(&outside).unwrap();
        std::fs::remove_dir_all(parent).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn third_result_saved_bytes_refuses_a_fifo_result_file_without_blocking() {
        let (parent, _root, git) = ThirdEdit::test_repo("third-saved-fifo");
        let edit = ThirdEdit::start(ThirdEdit::test_pin(&git), "alice").unwrap();
        let result = edit.file();
        std::fs::remove_file(&result).unwrap();
        assert!(std::process::Command::new("mkfifo").arg(&result).status().unwrap().success());
        let git_in_thread = git.clone();
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = send.send(edit.saved_bytes(&git_in_thread));
        });
        let outcome = receive
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("a FIFO result file must be refused without blocking");
        assert!(outcome.is_err(), "{outcome:?}");
        std::fs::remove_file(&result).unwrap();
        std::fs::remove_dir_all(parent).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn third_result_saved_bytes_refuses_a_symlinked_result_file() {
        let (parent, _root, git) = ThirdEdit::test_repo("third-saved-symlink");
        let edit = ThirdEdit::start(ThirdEdit::test_pin(&git), "alice").unwrap();
        let outside = crate::work_items::test_support::Temp::new("third-saved-outside").keep();
        std::fs::create_dir_all(&outside).unwrap();
        let outside_file = outside.join("design.sc");
        std::fs::write(&outside_file, b"outside bytes").unwrap();
        let result = edit.file();
        std::fs::remove_file(&result).unwrap();
        std::os::unix::fs::symlink(&outside_file, &result).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let error = edit.saved_bytes(&git).unwrap_err();
        assert!(!error.is_empty());
        assert_eq!(git.resolve("HEAD").unwrap(), head, "nothing outside is committed");
        std::fs::remove_file(&result).unwrap();
        let _ = edit.cancel(&git);
        std::fs::remove_dir_all(&outside).unwrap();
        std::fs::remove_dir_all(parent).unwrap();
    }
}
