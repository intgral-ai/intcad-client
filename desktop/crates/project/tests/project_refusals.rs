//! Create and attach refuse with a typed reason chosen where the refusal is decided: the
//! window explains that type and never re-reads the disk or the error text.

mod common;

use std::fs;

use common::Temp;
use intcad_project::project::{self, NameRule, ProjectError, Refusal};

#[test]
fn create_and_attach_decide_each_refusal_by_type() {
    let temp = Temp::new("refusals");
    let outer = project::create(&temp, "Outer", "Outer").unwrap();
    let outer_root = outer.project.root().to_path_buf();

    let nested = project::create(&outer_root, "Inner", "Inner").unwrap_err();
    assert_eq!(nested.refusal(), Refusal::InsideProject { folder: outer_root.display().to_string() });
    assert!(nested.to_string().contains("inside the IntCAD project"), "{nested}");
    assert!(!outer_root.join("Inner").exists());

    let taken = temp.join("Taken");
    fs::create_dir(&taken).unwrap();
    let exists = project::create(&temp, "Taken", "Taken").unwrap_err();
    assert_eq!(exists.refusal(), Refusal::FolderExists);
    assert!(exists.to_string().contains("already exists"), "{exists}");

    // The window disables Create for an empty name, so it maps to Other there; the project
    // layer still carries the typed rule for the CLI.
    let empty = project::create(&temp, "", "").unwrap_err();
    assert!(matches!(empty, ProjectError::Name { rule: NameRule::Empty, .. }), "{empty}");
    assert_eq!(empty.refusal(), Refusal::Other);
    let long = "n".repeat(project::MAX_NAME_CHARS + 1);
    for (name, design, rule) in [
        (long.as_str(), "", NameRule::TooLong { max: project::MAX_NAME_CHARS }),
        ("Bad/Name", "", NameRule::PathSeparator),
        (".", "", NameRule::PathSeparator),
        ("..", "", NameRule::PathSeparator),
        ("Named", "CON", NameRule::UnusableHere),
    ] {
        let error = project::create(&temp, name, design).unwrap_err();
        assert_eq!(error.refusal(), Refusal::Name { rule }, "{name:?}/{design:?}");
    }

    let in_project = outer_root.join("Outer.sc");
    let refused = project::attach(&in_project).unwrap_err();
    assert_eq!(refused.refusal(), Refusal::AlreadyInProject { folder: outer_root.display().to_string() });
    assert!(refused.to_string().contains("already inside a project"), "{refused}");

    let unfinished = temp.join("unfinished");
    fs::create_dir(&unfinished).unwrap();
    fs::write(unfinished.join(".intcad"), b"half-written").unwrap();
    let unfinished_design = unfinished.join("Unfinished.sc");
    fs::write(&unfinished_design, b"design").unwrap();
    let refused = project::attach(&unfinished_design).unwrap_err();
    assert_eq!(refused.refusal(), Refusal::FolderExists);
    assert!(!unfinished.join("requirements.md").exists());

    // Only a half-written `.intcad.new` exists: Technical details must name that path, not `.intcad`.
    let half = temp.join("half-written");
    fs::create_dir(&half).unwrap();
    fs::create_dir(half.join(".intcad.new")).unwrap();
    let half_design = half.join("Half.sc");
    fs::write(&half_design, b"design").unwrap();
    let refused = project::attach(&half_design).unwrap_err();
    assert_eq!(refused.refusal(), Refusal::FolderExists);
    match &refused {
        ProjectError::TargetExists { path } => assert!(path.ends_with(".intcad.new"), "{path}"),
        other => panic!("expected the existing path: {other}"),
    }
    assert!(refused.to_string().contains(".intcad.new"), "{refused}");

    let missing = temp.join("missing-parent");
    let io = project::create(&missing, "Inner", "Inner").unwrap_err();
    assert_eq!(io.refusal(), Refusal::Other);
    assert!(!missing.join("Inner").exists());
}

#[cfg(unix)]
#[test]
fn a_symlinked_parent_is_not_misdescribed() {
    use std::os::unix::fs::symlink;

    let plain_owner = Temp::new("plain-parent");
    let link_owner = Temp::new("link-parent");
    let link = link_owner.join("plain");
    symlink(&plain_owner, &link).unwrap();
    match project::create(&link, "Inner", "Inner") {
        Ok(made) => assert!(made.project.root().join(".intcad/project.toml").is_file()),
        Err(error) => {
            assert!(matches!(error, ProjectError::Io { .. } | ProjectError::Invalid { .. }), "{error}");
        }
    }
}
