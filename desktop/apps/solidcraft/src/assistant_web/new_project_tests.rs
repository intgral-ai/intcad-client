//! T1: New Project makes the project files, saves the design, previews the Work Items baseline and
//! applies it only on confirmation. Real Git; a headless native owner.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use solidcraft_engine::Session;
use solidcraft_ui_egui as ui;

struct Host {
    app: ui::SolveApp,
    root: PathBuf,
}

impl Host {
    fn new() -> Self {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "intcad-new-project-host-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        let app = ui::SolveApp::new(Session::default(), Default::default());
        Self { app, root }
    }

    fn project(&mut self, name: &str) -> PathBuf {
        let parent = self.root.join("projects");
        std::fs::create_dir_all(&parent).unwrap();
        PathBuf::from(ui::new_project::create_project(&mut self.app, name, &parent.to_string_lossy()).unwrap())
    }

    fn state(&mut self) -> Value {
        serde_json::from_str(&ui::tickets::page_state(&mut self.app)).unwrap()
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Git's identity comes from this machine's configuration for most tests; the missing-identity
/// case runs this test executable again with an empty global configuration.
fn enter_identity(baseline: &mut ui::new_project_baseline::Baseline) {
    if baseline.needs_identity {
        baseline.name = "Work Items Test".into();
        baseline.email = "work-items@example.invalid".into();
    }
}

#[test]
fn new_project_missing_identity_is_written_to_the_repository_only() {
    let global = std::env::temp_dir().join(format!("intcad-new-project-identity-{}", std::process::id()));
    std::fs::create_dir_all(&global).unwrap();
    let global = global.join("gitconfig");
    std::fs::write(&global, "").unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "assistant_web::new_project_tests::new_project_missing_identity_child", "--nocapture", "--test-threads=1"])
        .env("INTCAD_IDENTITY_CHILD", "1")
        .env("GIT_CONFIG_GLOBAL", &global)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("GIT_AUTHOR_NAME")
        .env_remove("GIT_AUTHOR_EMAIL")
        .env_remove("GIT_COMMITTER_NAME")
        .env_remove("GIT_COMMITTER_EMAIL")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "the isolated identity test failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "the isolated identity test did not run:\n{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn new_project_missing_identity_child() {
    if std::env::var_os("INTCAD_IDENTITY_CHILD").is_none() {
        return;
    }
    let global = PathBuf::from(std::env::var_os("GIT_CONFIG_GLOBAL").expect("the parent names an empty global configuration"));
    let before = std::fs::read(&global).unwrap();
    let mut host = Host::new();
    let root = host.project("Identity");

    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    assert!(baseline.needs_identity, "the preview asks for a name and email");
    assert!(!baseline.ready(), "confirm waits for both fields");
    assert!(baseline.confirm().is_err(), "blank fields do not make a commit");
    baseline.name = "Local Person".into();
    baseline.email = "local@example.invalid".into();
    assert!(baseline.ready());
    assert_eq!(baseline.confirm().unwrap().branch, "main");
    assert_eq!(git_text(&root, &["config", "--local", "user.name"]), "Local Person");
    assert_eq!(git_text(&root, &["config", "--local", "user.email"]), "local@example.invalid");
    assert_eq!(std::fs::read(&global).unwrap(), before, "the global configuration is untouched");
}

fn git(root: &Path, args: &[&str]) -> std::process::Output {
    std::process::Command::new("git").current_dir(root).args(args).output().unwrap()
}

fn git_text(root: &Path, args: &[&str]) -> String {
    let output = git(root, args);
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn tree_files(root: &Path) -> BTreeSet<String> {
    git_text(root, &["ls-tree", "-r", "--name-only", "HEAD"]).lines().map(str::to_string).collect()
}

#[test]
fn new_project_create_saves_the_design_and_confirms_one_root_baseline() {
    let mut host = Host::new();
    let root = host.project("Bracket");
    assert!(root.join(".intcad/project.toml").is_file());
    assert!(root.join(".intcad/ci.toml").is_file());
    let design = root.join("Bracket.sc");
    assert!(design.is_file(), "the open design was saved into the project");
    assert_eq!(host.app.session.path.as_deref(), Some(design.to_string_lossy().as_ref()));
    assert!(!root.join(".git").exists(), "the project files come before the baseline");

    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    let plan = baseline.plan.as_ref().expect("the preview is available");
    assert!(plan.create_repository && plan.create_baseline);
    let preview: BTreeSet<String> = plan.baseline_files.keys().cloned().collect();
    assert!(preview.contains(".intcad/project.toml"));
    assert!(preview.contains("Bracket.sc"));
    assert!(!plan.exclusions.is_empty(), "the preview names its exclusions");
    enter_identity(&mut baseline);
    assert!(baseline.ready());
    let applied = baseline.confirm().unwrap();
    ui::tickets::project_changed(&mut host.app);

    assert_eq!(applied.branch, "main");
    assert_eq!(applied.commit.len(), 40);
    assert!(root.join(".git").is_dir());
    assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), "1", "exactly one root commit");
    assert_eq!(git_text(&root, &["rev-list", "--parents", "-n", "1", "HEAD"]).split_whitespace().count(), 1);
    assert_eq!(tree_files(&root), preview, "the root commit holds exactly the previewed files");
    for line in git_text(&root, &["status", "--porcelain"]).lines() {
        let path = line.get(3..).unwrap_or(line);
        assert!(path.contains("lock") || path.contains("backup") || path.ends_with(".bak") || path.ends_with('~'), "unexpected dirty path: {line}");
    }

    let state = host.state();
    assert!(state["workItems"].is_object(), "Tickets detects the project in the same session");
    assert!(state["workItems"]["baselineMissing"] != Value::Bool(true));
}

#[test]
fn new_project_beside_attaches_to_a_saved_design_without_a_repository() {
    let mut host = Host::new();
    let design = host.root.join("Beside.sc");
    host.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
    host.app.run("file.save_as", json!({"path": design.to_string_lossy()})).unwrap();
    let before = std::fs::read(&design).unwrap();

    let root = PathBuf::from(ui::new_project::attach_project(&mut host.app, &design.to_string_lossy()).unwrap());
    assert_eq!(root, host.root);
    assert!(root.join(".intcad/project.toml").is_file());
    assert_eq!(std::fs::read(&design).unwrap(), before, "the design is not rewritten");
    assert!(!root.join(".git").exists());

    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    assert!(baseline.plan.as_ref().unwrap().create_repository);
    enter_identity(&mut baseline);
    assert_eq!(baseline.confirm().unwrap().branch, "main");
    assert!(tree_files(&root).contains("Beside.sc"));
}

#[test]
fn new_project_existing_baseline_is_not_initialized_twice() {
    let mut host = Host::new();
    let root = host.project("Twice");
    let mut first = ui::new_project_baseline::Baseline::new(&root);
    enter_identity(&mut first);
    first.confirm().unwrap();
    let head = git_text(&root, &["rev-parse", "HEAD"]);

    let mut second = ui::new_project_baseline::Baseline::new(&root);
    let plan = second.plan.as_ref().unwrap();
    assert!(!plan.create_repository && !plan.create_baseline);
    assert!(!second.has_work() && !second.ready());
    assert!(second.confirm().is_err());
    assert_eq!(git_text(&root, &["rev-parse", "HEAD"]), head, "no second commit");
}

#[test]
fn new_project_nested_repository_is_refused_without_writing() {
    let mut host = Host::new();
    let outer = host.root.join("outer");
    std::fs::create_dir_all(&outer).unwrap();
    assert!(git(&outer, &["init", "-q", "-b", "main"]).status.success());
    let root = PathBuf::from(ui::new_project::create_project(&mut host.app, "Inner", &outer.to_string_lossy()).unwrap());

    let baseline = ui::new_project_baseline::Baseline::new(&root);
    let error = baseline.error.as_ref().expect("the nested repository is refused");
    assert!(error.contains("inside another Git repository"), "{error}");
    assert!(baseline.plan.is_none());
    assert!(!baseline.has_work() && !baseline.ready());
    assert!(!root.join(".git").exists(), "no nested repository is made");
}

#[test]
fn new_project_not_now_keeps_the_project_and_the_view_can_start_history_later() {
    let mut host = Host::new();
    let root = host.project("Later");
    let baseline = ui::new_project_baseline::Baseline::new(&root);
    host.app.new_project_baseline = Some(baseline);
    // Not now closes the step without confirming.
    host.app.new_project_baseline = None;
    assert!(!root.join(".git").exists(), "Not now writes no repository");

    let state = host.state();
    assert_eq!(state["workItemsSetup"], Value::Bool(true), "Tickets offers version history");
    ui::tickets::receive(&mut host.app, &egui::Context::default(), r#"{"type":"ticket_work_items_setup"}"#).unwrap();
    let baseline = host.app.new_project_baseline.as_mut().expect("the setup step opens");
    enter_identity(baseline);
    baseline.confirm().unwrap();
    ui::tickets::project_changed(&mut host.app);

    assert!(root.join(".git").is_dir());
    assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), "1");
    let state = host.state();
    assert!(state["workItems"].is_object(), "Tickets reads the initialized repository");
    assert!(state["workItemsSetup"].is_null());
}

#[test]
fn new_project_repository_without_a_baseline_offers_setup_in_the_view() {
    let mut host = Host::new();
    let root = host.project("Unborn");
    assert!(git(&root, &["init", "-q", "-b", "main"]).status.success());
    ui::tickets::project_changed(&mut host.app);
    let state = host.state();
    assert_eq!(state["workItems"]["baselineMissing"], Value::Bool(true), "the Work Items view names the missing baseline");
    assert!(state["workItemsSetup"].is_null(), "the setup entry lives in the Work Items view here");

    ui::tickets::receive(&mut host.app, &egui::Context::default(), r#"{"type":"ticket_work_items_setup"}"#).unwrap();
    let baseline = host.app.new_project_baseline.as_mut().expect("the setup step opens");
    assert!(!baseline.plan.as_ref().unwrap().create_repository);
    assert!(baseline.plan.as_ref().unwrap().create_baseline);
    enter_identity(baseline);
    baseline.confirm().unwrap();
    assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), "1");
}

#[test]
fn new_project_project_commands_stay_unknown_to_the_engine() {
    let mut host = Host::new();
    let folder = host.root.to_string_lossy().into_owned();
    let error = host.app.run("project.create", json!({"name": "Engine", "folder": folder})).unwrap_err();
    assert!(error.contains("unknown command `project.create`"), "{error}");
    let error = host.app.run("project.attach", json!({"path": "somewhere.sc"})).unwrap_err();
    assert!(error.contains("unknown command `project.attach`"), "{error}");
    assert!(!host.root.join("Engine").exists());
}
