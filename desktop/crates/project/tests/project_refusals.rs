//! Create and attach refuse with a typed reason chosen where the refusal is decided: the
//! window explains that type and never re-reads the disk or the error text.

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use common::Temp;
use intcad_project::project::{self, NameRule, ProjectError, Refusal};

fn git(directory: &Path, args: &[&str]) {
    let output = Command::new("git").current_dir(directory).args(args).output().unwrap();
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
}

fn toplevel(directory: &Path) -> String {
    let output = Command::new("git").current_dir(directory).args(["rev-parse", "--show-toplevel"]).output().unwrap();
    assert!(output.status.success());
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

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

    let repo = temp.join("versioned");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    let top = toplevel(&repo);
    let refused = project::create(&repo, "Inner", "Inner").unwrap_err();
    assert_eq!(refused.refusal(), Refusal::InsideVersionHistory { folder: top.clone() }, "{refused}");
    assert!(refused.to_string().contains("inside another Git repository"), "{refused}");
    let sub = repo.join("designs");
    fs::create_dir(&sub).unwrap();
    let refused = project::create(&sub, "Inner", "Inner").unwrap_err();
    assert_eq!(refused.refusal(), Refusal::InsideVersionHistory { folder: top.clone() }, "a folder above the target");

    // A design at the versioned folder's top level is its own project; one below it is not.
    let design = repo.join("Part.sc");
    fs::write(&design, b"design").unwrap();
    let attached = project::attach(&design).unwrap();
    assert_eq!(attached.project.root(), repo);

    // A design below a versioned folder that has no project files yet is refused as version
    // history, before `.intcad/` or a Spec file is written.
    let plain_repo = temp.join("versioned-without-project");
    fs::create_dir(&plain_repo).unwrap();
    git(&plain_repo, &["init", "-q", "-b", "main"]);
    let plain_top = toplevel(&plain_repo);
    let plain_sub = plain_repo.join("designs");
    fs::create_dir(&plain_sub).unwrap();
    let sub_design = plain_sub.join("Sub.sc");
    fs::write(&sub_design, b"design").unwrap();
    let refused = project::attach(&sub_design).unwrap_err();
    assert_eq!(refused.refusal(), Refusal::InsideVersionHistory { folder: plain_top.clone() }, "{refused}");
    assert!(!plain_sub.join(".intcad").exists());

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

    // A broken `.git` file is an inspection failure with its own text, not guessed as a folder
    // that keeps version history.
    let broken = temp.join("broken");
    fs::create_dir(&broken).unwrap();
    fs::write(broken.join(".git"), b"not a git directory\n").unwrap();
    let refused = project::create(&broken, "Inner", "Inner").unwrap_err();
    assert_eq!(refused.refusal(), Refusal::Other, "{refused}");
    assert!(refused.to_string().contains("could not inspect the Git repository"), "{refused}");
    assert!(!broken.join("Inner").exists());
}

#[cfg(unix)]
#[test]
fn a_symlinked_parent_is_not_misclassified_as_version_history() {
    use std::os::unix::fs::symlink;

    let plain_owner = Temp::new("plain-parent");
    let link_owner = Temp::new("link-parent");
    let link = link_owner.join("plain");
    symlink(&plain_owner, &link).unwrap();
    match project::create(&link, "Inner", "Inner") {
        Ok(made) => assert!(made.project.root().join(".intcad/project.toml").is_file()),
        Err(error) => {
            assert!(!matches!(error.refusal(), Refusal::InsideVersionHistory { .. }), "{error}");
            assert!(matches!(error, ProjectError::Io { .. } | ProjectError::Invalid { .. }), "{error}");
        }
    }
}
