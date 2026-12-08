//! A writable single-design checkout separate from the pending merge.

use std::{fs, io::{Read, Write}, path::PathBuf};

use super::{Git, format, integrate::{owned_worktree, require_safe_scratch_config, run_text},
    panel_preview::{ComparisonPreviewJob, MAX_BLOB_BYTES, reopen_editor_model}};

const FILE: &str = "Result.sc";
const OWNER: &str = "intcad-third-editor-owner";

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
        let tree = git.baseline_tree(&[(FILE.into(), "100644".into(), pin.object.clone())])
            .map_err(|error| error.to_string())?;
        let head = git.commit_object(&tree, &[], "Work Items: third-result scratch seed\n").map_err(|error| error.to_string())?;
        git.worktree_add_unpopulated(&worktree, &head).map_err(|error| error.to_string())?;
        let result = (|| {
            let admin = owned_worktree(&git, &worktree).map_err(|error| error.to_string())?;
            require_safe_scratch_config(&worktree).map_err(|error| error.to_string())?;
            fs::OpenOptions::new().write(true).create_new(true).open(admin.join(OWNER))
                .and_then(|mut file| file.write_all(owner.as_bytes())).map_err(|error| error.to_string())?;
            run_text(&worktree, &["read-tree", &tree]).map_err(|error| error.to_string())?;
            fs::OpenOptions::new().write(true).create_new(true).open(worktree.join(FILE))
                .and_then(|mut file| file.write_all(&bytes)).map_err(|error| error.to_string())?;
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
        let parent = git.private_path("editor-state");
        match fs::create_dir(&parent) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists
                && fs::symlink_metadata(&parent).is_ok_and(|info| info.is_dir()) => {}
            Err(error) => return Err(format!("could not create private editor state: {error}")),
        }
        let storage = parent.join(&self.owner);
        fs::create_dir(&storage).map_err(|error| error.to_string())?;
        Ok(storage)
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
        if !fs::symlink_metadata(&path).is_ok_and(|info| info.is_file() && info.len() <= MAX_BLOB_BYTES) {
            return Err("expected a regular saved third-result file within the size limit".into());
        }
        let mut bytes = Vec::new();
        fs::File::open(&path).and_then(|file| file.take(MAX_BLOB_BYTES + 1).read_to_end(&mut bytes))
            .map_err(|error| error.to_string())?;
        if bytes.len() as u64 > MAX_BLOB_BYTES {
            return Err("the saved third result exceeds the size limit".into());
        }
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
