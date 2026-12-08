//! Internal startup mode for the work-item editor; independent of CLI file opens.

use std::{ffi::OsStr, fs, path::Path};

#[derive(Clone, Copy)]
pub(crate) struct RuntimePolicy {
    pub(crate) allow_relaunch: bool,
    pub(crate) device_loss_exit_code: i32,
    pub(crate) start_host_integrations: bool,
    pub(crate) manage_document_locks: bool,
}

impl RuntimePolicy {
    pub(crate) fn new(third_editor: bool, automation: bool) -> Self {
        Self {
            allow_relaunch: !third_editor,
            device_loss_exit_code: i32::from(third_editor),
            start_host_integrations: !third_editor && !automation,
            manage_document_locks: !third_editor,
        }
    }
}

pub(crate) fn launch(args: &[String], settings: Option<&OsStr>, recovery: Option<&OsStr>) -> Result<Option<String>, String> {
    let Some(index) = args.iter().position(|arg| arg == "--work-item-editor") else { return Ok(None) };
    let [_, file, state] = args else { return Err("invalid third-result editor launch".into()) };
    let model = Path::new(file);
    let storage = Path::new(state);
    let scratch = model.parent().ok_or("missing third-result worktree")?;
    let state_parent = storage.parent().ok_or("missing third-result editor state")?;
    let worktrees = scratch.parent().ok_or("missing third-result worktree parent")?;
    let work_items = worktrees.parent().ok_or("missing third-result storage parent")?;
    if index != 0 || !model.is_absolute() || !storage.is_absolute()
        || model.file_name().and_then(OsStr::to_str) != Some("Result.sc")
        || worktrees.file_name().and_then(OsStr::to_str) != Some("worktrees")
        || state_parent.file_name().and_then(OsStr::to_str) != Some("editor-state")
        || work_items.file_name().and_then(OsStr::to_str) != Some("intcad-work-items")
        || Some(work_items) != state_parent.parent()
        || scratch.file_name() != storage.file_name()
        || ![work_items, worktrees, scratch, state_parent, storage].into_iter()
            .all(|dir| fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_dir()))
        || !fs::symlink_metadata(model).is_ok_and(|meta| meta.is_file())
        || settings != Some(storage.as_os_str())
        || recovery != Some(storage.join("recovery").as_os_str())
        || !matches!(fs::symlink_metadata(storage.join("recovery")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound)
    {
        return Err("invalid third-result editor paths".into());
    }
    Ok(Some(file.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn third_editor_launch_rejects_mixed_flags_and_other_storage() {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("intcad-editor-policy-{}-{now}", std::process::id()));
        let scratch = root.join("intcad-work-items/worktrees/one");
        let storage = root.join("intcad-work-items/editor-state/one");
        fs::create_dir_all(&scratch).unwrap();
        fs::create_dir_all(&storage).unwrap();
        let file = scratch.join("Result.sc");
        fs::write(&file, b"fixture").unwrap();
        let recovery = storage.join("recovery");
        let mut args = vec!["--work-item-editor".into(), file.to_str().unwrap().into(), storage.to_str().unwrap().into()];
        assert_eq!(launch(&args, Some(storage.as_os_str()), Some(recovery.as_os_str())).unwrap(), Some(args[1].clone()));
        assert!(launch(&args, Some(root.as_os_str()), Some(recovery.as_os_str())).is_err());
        assert!(launch(&args, Some(storage.as_os_str()), Some(root.as_os_str())).is_err());
        args.push("--sample".into());
        assert!(launch(&args, Some(storage.as_os_str()), Some(recovery.as_os_str())).is_err());
        args.pop();
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert!(launch(&args, Some(storage.as_os_str()), Some(recovery.as_os_str())).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn third_editor_has_no_detached_restart_host_integrations_or_document_lock() {
        let scratch = RuntimePolicy::new(true, false);
        assert!(!scratch.allow_relaunch);
        assert_ne!(scratch.device_loss_exit_code, 0);
        assert!(!scratch.start_host_integrations);
        assert!(!scratch.manage_document_locks);

        let normal = RuntimePolicy::new(false, false);
        assert!(normal.allow_relaunch && normal.start_host_integrations && normal.manage_document_locks);
        assert_eq!(normal.device_loss_exit_code, 0);
        assert!(!RuntimePolicy::new(false, true).start_host_integrations);
    }
}
