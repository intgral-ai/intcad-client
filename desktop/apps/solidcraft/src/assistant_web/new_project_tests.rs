//! T1: New Project makes the project files, saves the design, previews the Work Items baseline and
//! applies it only on confirmation. Real Git; a headless native owner.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use intcad_project::work_items::{CreateDraft, WorkItems};
use serde_json::{Value, json};
use solidcraft_engine::Session;
use solidcraft_ui_egui as ui;

struct Host {
    app: ui::SolveApp,
    root: PathBuf,
    ctx: egui::Context,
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
        let ctx = egui::Context::default();
        ui::fonts::setup_bundled_fonts(&ctx);
        Self { app, root, ctx }
    }

    fn project(&mut self, name: &str) -> PathBuf {
        let parent = self.root.join("projects");
        std::fs::create_dir_all(&parent).unwrap();
        PathBuf::from(ui::new_project::create_project(&mut self.app, name, &parent.to_string_lossy()).unwrap())
    }

    fn state(&mut self) -> Value {
        serde_json::from_str(&ui::tickets::page_state(&mut self.app)).unwrap()
    }

    /// Draw the real desktop content, so a window's own action dispatch runs.
    fn frame(&mut self, events: Vec<egui::Event>) {
        self.frame_at(egui::vec2(1400.0, 1000.0), events);
    }

    fn frame_at(&mut self, size: egui::Vec2, events: Vec<egui::Event>) -> egui::FullOutput {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let mut output = self.ctx.run_ui(raw, |ui| crate::content_ui(&mut self.app, ui));
        output.textures_delta.clear();
        output
    }

    /// Lay the window out twice and return what the second frame painted and asked the platform.
    fn settle_at(&mut self, size: egui::Vec2) -> egui::FullOutput {
        self.frame_at(size, Vec::new());
        self.frame_at(size, Vec::new())
    }

    /// Click `at` like a person: move there, press and release. Returns every platform command
    /// (opened links, copied text) those frames produced.
    fn click_at(&mut self, size: egui::Vec2, at: egui::Pos2) -> Vec<egui::OutputCommand> {
        let mut commands = self.frame_at(size, vec![egui::Event::PointerMoved(at)]).platform_output.commands;
        for pressed in [true, false] {
            let output = self.frame_at(size, vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            }]);
            commands.extend(output.platform_output.commands);
        }
        commands.extend(self.frame_at(size, Vec::new()).platform_output.commands);
        commands
    }
}

/// Every string a frame painted. Raw diagnostics must not appear here until Technical details is
/// expanded.
fn painted_text(output: &egui::FullOutput) -> String {
    fn walk(shape: &egui::Shape, out: &mut String) {
        match shape {
            egui::Shape::Text(text) => {
                out.push_str(text.galley.text());
                out.push('\n');
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, out)),
            _ => {}
        }
    }
    let mut out = String::new();
    for clipped in &output.shapes {
        walk(&clipped.shape, &mut out);
    }
    out
}

fn opened_urls(commands: &[egui::OutputCommand]) -> Vec<String> {
    commands
        .iter()
        .filter_map(|command| match command {
            egui::OutputCommand::OpenUrl(open) => Some(open.url.clone()),
            _ => None,
        })
        .collect()
}

fn copied_text(commands: &[egui::OutputCommand]) -> Vec<String> {
    commands
        .iter()
        .filter_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// A handle the last frame drew inside `screen`, so a click lands on it.
fn visible_handle(name: &str, screen: egui::Rect) -> egui::Pos2 {
    let at = ui::scenario::handle_at(name).unwrap_or_else(|| panic!("{name} has no handle"));
    assert!(screen.contains(at), "{name} must be visible and clickable at {:?}: {at:?}", screen.size());
    at
}

/// The catalog words a check expects in `language`. `Locale::text` falls back to English, so a
/// Chinese check that compares against the same lookup would pass on English text. In Chinese,
/// every lookup here first proves the id has Chinese text of its own.
struct Words<'a>(&'a str);

impl Words<'_> {
    fn translated(&self, id: &str, text: &str, english: &str) {
        if self.0 == "zh" {
            assert_ne!(text, english, "zh: `{id}` has no Chinese text; the window would show English");
        }
    }

    fn text(&self, id: &'static str) -> &'static str {
        let text = ui::i18n::Locale::for_language(self.0).text(id);
        self.translated(id, text, ui::i18n::Locale::for_language("en").text(id));
        text
    }

    fn format(&self, id: &'static str, args: &[(&str, &str)]) -> String {
        let text = ui::i18n::Locale::for_language(self.0).format(id, args);
        self.translated(id, &text, &ui::i18n::Locale::for_language("en").format(id, args));
        text
    }
}

/// A directory this test made and owns. It is removed when the last user drops it, including
/// while a failed assertion unwinds; nothing scans the shared temporary directory for it.
struct OwnedDir(PathBuf);

impl OwnedDir {
    fn new(label: &str) -> Self {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "intcad-{label}-{}-{}",
                std::process::id(),
                N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            // `create_dir`, not `create_dir_all`: a directory that already exists belongs to
            // someone else and is skipped, never reused or removed.
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("{}: {error}", path.display()),
            }
        }
    }
}

impl Drop for OwnedDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn init_repository(root: &Path) {
    std::fs::create_dir_all(root).unwrap();
    for args in [
        &["init", "-q", "-b", "main", "."][..],
        &["config", "user.name", "IntCAD Test"],
        &["config", "user.email", "test@example.invalid"],
        &["config", "gc.auto", "0"],
        &["config", "maintenance.auto", "false"],
    ] {
        assert!(git(root, args).status.success(), "git {args:?}");
    }
    std::fs::write(root.join("README.md"), b"# Prior history\n").unwrap();
    assert!(git(root, &["add", "README.md"]).status.success());
    assert!(git(root, &["commit", "-qm", "prior history"]).status.success());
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
    let error = ui::new_project::create_project(&mut host.app, "Inner", &outer.to_string_lossy()).unwrap_err();
    assert!(error.contains("inside another Git repository"), "{error}");
    assert!(!outer.join("Inner").exists(), "the project folder was never made");
    assert!(!outer.join(".intcad").exists(), "no project files were written");
    assert!(!outer.join("requirements.md").exists(), "no Spec file was written");
    assert!(!outer.join("design-intent.md").exists(), "no Spec file was written");
    assert!(!outer.join("Inner.sc").exists(), "no design was written");

    // Beside mode on a subfolder of the same repository is refused before `.intcad/`.
    let sub = outer.join("designs");
    std::fs::create_dir_all(&sub).unwrap();
    let design = sub.join("Beside.sc");
    std::fs::write(&design, b"existing design\n").unwrap();
    let error = ui::new_project::attach_project(&mut host.app, &design.to_string_lossy()).unwrap_err();
    assert!(error.contains("inside another Git repository"), "{error}");
    assert!(!sub.join(".intcad").exists());
    assert!(!sub.join("requirements.md").exists());
    assert_eq!(std::fs::read(&design).unwrap(), b"existing design\n");
}

/// Click the New Project window's Create and return what the window keeps afterwards.
fn create_in_window(host: &mut Host, screen: egui::Rect) {
    host.settle_at(screen.size());
    host.click_at(screen.size(), visible_handle("dialog:ok", screen));
    host.settle_at(screen.size());
}

/// The New Project window's refusal, in English and Chinese: a short explanation with the next
/// action, the raw project error only behind Technical details, Copy exact, and the typed name
/// and folder kept. `explanation` is the expected text for a language.
fn check_new_project_refusal(host: &mut Host, screen: egui::Rect, raw: &str, name: &str, folder: &str, explanation: impl Fn(&str) -> String) {
    for language in ["en", "zh"] {
        host.app.preferences.language = language.into();
        let painted = painted_text(&host.settle_at(screen.size()));
        let expected = explanation(language);
        assert!(painted.contains(&expected), "{language}: the short explanation `{expected}`:\n{painted}");
        assert!(!painted.contains(raw), "{language}: the raw error stays behind Technical details:\n{painted}");
        let rect = ui::scenario::rect_of("dialog:report:error").expect("the explanation is laid out");
        assert!(screen.contains_rect(rect), "{language}: the explanation must be visible at 1024x720: {rect:?}");
        assert!(ui::scenario::rect_of("dialog:new_project:details_text").is_none(), "{language}: Technical details starts collapsed");
        host.click_at(screen.size(), visible_handle("dialog:new_project:details", screen));
        let painted = painted_text(&host.settle_at(screen.size()));
        assert!(painted.contains(raw), "{language}: the raw error shows once expanded:\n{painted}");
        let details = ui::scenario::rect_of("dialog:new_project:details_text").expect("the raw error is laid out");
        assert!(screen.contains_rect(details), "{language}: {details:?}");
        let commands = host.click_at(screen.size(), visible_handle("dialog:new_project:copy_details", screen));
        assert_eq!(copied_text(&commands), vec![raw.to_string()], "{language}: Copy puts exactly the raw error on the clipboard");
        host.click_at(screen.size(), visible_handle("dialog:new_project:details", screen));
        let dialog = host.app.new_project.as_ref().expect("the refused window stays open");
        assert_eq!((dialog.name.as_str(), dialog.folder.as_str()), (name, folder), "{language}: the typed name and folder are kept");
        assert_eq!(dialog.error.as_deref(), Some(raw), "{language}: the raw error is kept for Technical details");
    }
    host.app.preferences.language = "en".into();
}

#[test]
fn new_project_window_refusals_explain_the_folder_and_keep_the_inputs() {
    let mut host = Host::new();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 720.0));

    // Inside another IntCAD project.
    let outer = host.project("Outer");
    let folder = outer.to_string_lossy().into_owned();
    let raw = intcad_project::project::create(&outer, "Inner", "Inner").unwrap_err().to_string();
    let project = intcad_project::project::Project::locate(&outer).expect("the outer project is found").display().to_string();
    ui::new_project::open(&mut host.app);
    {
        let dialog = host.app.new_project.as_mut().expect("the window is open");
        dialog.name = "Inner".into();
        dialog.folder = folder.clone();
    }
    host.app.preferences.language = "en".into();
    create_in_window(&mut host, screen);
    let dialog = host.app.new_project.as_ref().expect("the refused window stays open");
    assert_eq!(dialog.refusal, Some(ui::new_project::Refusal::NestedProject(PathBuf::from(&project))), "{:?}", dialog.error);
    assert!(!outer.join("Inner").exists(), "nothing was made");
    check_new_project_refusal(&mut host, screen, &raw, "Inner", &folder, |language| {
        Words(language).format("ui.work_items_new_project_nested_project", &[("project", &project)])
    });

    // Inside another Git repository.
    let plain = host.root.join("in-repository");
    std::fs::create_dir_all(&plain).unwrap();
    assert!(git(&plain, &["init", "-q", "-b", "main"]).status.success());
    let folder = plain.to_string_lossy().into_owned();
    let raw = intcad_project::project::create(&plain, "InRepository", "InRepository").unwrap_err().to_string();
    {
        let dialog = host.app.new_project.as_mut().expect("the window is open");
        dialog.name = "InRepository".into();
        dialog.folder = folder.clone();
    }
    create_in_window(&mut host, screen);
    let dialog = host.app.new_project.as_ref().expect("the refused window stays open");
    assert_eq!(dialog.refusal, Some(ui::new_project::Refusal::NestedRepository), "{:?}", dialog.error);
    assert!(!plain.join("InRepository").exists(), "nothing was made");
    check_new_project_refusal(&mut host, screen, &raw, "InRepository", &folder, |language| {
        Words(language).text("ui.work_items_new_project_nested_repository").to_string()
    });

    // A folder of that name already exists.
    std::fs::create_dir_all(host.root.join("taken").join("Taken")).unwrap();
    let folder = host.root.join("taken").to_string_lossy().into_owned();
    {
        let dialog = host.app.new_project.as_mut().expect("the window is open");
        dialog.name = "Taken".into();
        dialog.folder = folder.clone();
    }
    create_in_window(&mut host, screen);
    let dialog = host.app.new_project.as_ref().expect("the refused window stays open");
    assert_eq!(dialog.refusal, Some(ui::new_project::Refusal::Exists), "{:?}", dialog.error);
    let painted = painted_text(&host.settle_at(screen.size()));
    let expected = ui::i18n::Locale::for_language("en").text("ui.work_items_new_project_exists").to_string();
    assert!(painted.contains(&expected), "{painted}");
    host.app.new_project = None;
}

#[test]
fn new_project_beside_refusals_explain_the_design_folder() {
    let mut host = Host::new();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 720.0));
    host.app.preferences.language = "en".into();

    // A design in a subfolder of a larger repository.
    let outer = host.root.join("outer");
    let sub = outer.join("designs");
    std::fs::create_dir_all(&sub).unwrap();
    assert!(git(&outer, &["init", "-q", "-b", "main"]).status.success());
    let design = sub.join("Beside.sc");
    std::fs::write(&design, b"existing design\n").unwrap();
    let raw = intcad_project::project::attach(&design).unwrap_err().to_string();
    ui::new_project::open_beside(&mut host.app, &design.to_string_lossy());
    let (name, folder) = {
        let dialog = host.app.new_project.as_ref().unwrap();
        (dialog.name.clone(), dialog.folder.clone())
    };
    create_in_window(&mut host, screen);
    let dialog = host.app.new_project.as_ref().expect("the refused window stays open");
    assert_eq!(dialog.refusal, Some(ui::new_project::Refusal::NestedRepository), "{:?}", dialog.error);
    assert!(!sub.join(".intcad").exists());
    check_new_project_refusal(&mut host, screen, &raw, &name, &folder, |language| {
        Words(language).text("ui.work_items_new_project_nested_repository_beside").to_string()
    });

    // A design already inside a project.
    let project_root = host.project("Holder");
    let design = project_root.join("Holder.sc");
    let raw = intcad_project::project::attach(&design).unwrap_err().to_string();
    let project = intcad_project::project::Project::locate(&project_root).unwrap().display().to_string();
    ui::new_project::open_beside(&mut host.app, &design.to_string_lossy());
    create_in_window(&mut host, screen);
    let dialog = host.app.new_project.as_ref().expect("the refused window stays open");
    assert_eq!(dialog.refusal, Some(ui::new_project::Refusal::NestedProject(PathBuf::from(&project))), "{:?}", dialog.error);
    assert_eq!(dialog.error.as_deref(), Some(raw.as_str()));
    let painted = painted_text(&host.settle_at(screen.size()));
    let expected = ui::i18n::Locale::for_language("en").format("ui.work_items_new_project_nested_project_beside", &[("project", &project)]);
    assert!(painted.contains(&expected), "{painted}");
    assert!(!painted.contains(&raw), "{painted}");
    host.app.new_project = None;
}

/// After Create, the step shows its result first: ready, the branch and the commit, visible
/// without scrolling at 1024x720 in both languages, and no plan in the future tense.
#[test]
fn an_applied_baseline_shows_its_result_first_at_1024x720() {
    let mut host = Host::new();
    let root = host.project("Applied");
    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    enter_identity(&mut baseline);
    let plan_root = baseline.plan.as_ref().expect("the preview is available").root.display().to_string();
    host.app.new_project_baseline = Some(baseline);
    host.app.preferences.language = "en".into();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 720.0));
    host.settle_at(screen.size());
    host.click_at(screen.size(), visible_handle("dialog:ok", screen));
    let applied = host.app.new_project_baseline.as_ref().expect("the step shows its result").applied.clone().expect("the baseline was made");
    assert_eq!(applied.commit.len(), 40);

    for language in ["en", "zh"] {
        host.app.preferences.language = language.into();
        let locale = Words(language);
        let painted = painted_text(&host.settle_at(screen.size()));
        assert!(painted.contains(locale.text("ui.work_items_baseline_applied")), "{language}: ready:\n{painted}");
        assert!(painted.contains(&applied.branch) && painted.contains(&applied.commit), "{language}: branch and commit:\n{painted}");
        for future in [
            locale.format("ui.work_items_baseline_repository_create", &[("root", &plan_root)]),
            locale.text("ui.work_items_baseline_create").to_string(),
            locale.text("ui.work_items_baseline_intro").to_string(),
        ] {
            assert!(!painted.contains(&future), "{language}: no plan in the future tense once applied (`{future}`):\n{painted}");
        }
        let footer = ui::scenario::rect_of("dialog:footer").expect("the footer is laid out");
        for name in ["dialog:report:baseline_applied", "dialog:note:baseline_branch", "dialog:note:baseline_commit_id"] {
            let rect = ui::scenario::rect_of(name).unwrap_or_else(|| panic!("{language}: {name} has no rect"));
            assert!(
                screen.contains_rect(rect) && rect.bottom() <= footer.top() + 0.5,
                "{language}: {name} must be visible above the footer at 1024x720 without scrolling: {rect:?}, footer {footer:?}"
            );
        }
    }
}

/// A newly opened version-history step starts at the top, even after an earlier step in the
/// same window was scrolled down.
#[test]
fn a_newly_opened_version_history_step_starts_at_the_top() {
    let mut host = Host::new();
    let root = host.project("Scrolled");
    host.app.preferences.language = "en".into();
    // A short window, so the baseline list scrolls.
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 420.0));
    ui::new_project_baseline::open(&mut host.app, &root);
    host.settle_at(screen.size());
    let top = ui::scenario::rect_of("dialog:note:baseline_intro").expect("the intro is laid out").top();
    let window = ui::scenario::rect_of("dialog:window").expect("the window is laid out");
    host.frame_at(screen.size(), vec![egui::Event::PointerMoved(window.center())]);
    for _ in 0..3 {
        host.frame_at(screen.size(), vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -400.0),
            phase: egui::TouchPhase::Move,
            modifiers: Default::default(),
        }]);
    }
    // Let egui's smoothed wheel input run out (about 0.1 s per 90%), so none of it is left for
    // the next window to absorb, then take the pointer away.
    for _ in 0..60 {
        host.frame_at(screen.size(), Vec::new());
    }
    host.frame_at(screen.size(), vec![egui::Event::PointerGone]);
    let scrolled = ui::scenario::rect_of("dialog:note:baseline_intro").expect("the intro is laid out").top();
    assert!(scrolled < top - 20.0, "the first step was scrolled down: {top} -> {scrolled}");

    host.app.new_project_baseline = None;
    host.settle_at(screen.size());
    ui::new_project_baseline::open(&mut host.app, &root);
    host.settle_at(screen.size());
    let reopened = ui::scenario::rect_of("dialog:note:baseline_intro").expect("the intro is laid out").top();
    assert!((reopened - top).abs() < 1.0, "a new step starts at the top: {top} vs {reopened}");
}

#[test]
fn new_project_existing_repository_commits_exactly_the_pending_project_files() {
    let mut host = Host::new();
    let repo = host.root.join("attached");
    init_repository(&repo);
    let prior = git_text(&repo, &["rev-parse", "HEAD"]);
    let design = repo.join("Part.sc");
    host.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
    host.app.run("file.save_as", json!({"path": design.to_string_lossy()})).unwrap();
    let root = PathBuf::from(ui::new_project::attach_project(&mut host.app, &design.to_string_lossy()).unwrap());
    assert_eq!(std::fs::canonicalize(&root).unwrap(), std::fs::canonicalize(&repo).unwrap());

    let baseline = ui::new_project_baseline::Baseline::new(&root);
    let plan = baseline.plan.as_ref().expect("the preview is available");
    assert!(!plan.create_repository);
    assert!(plan.create_baseline, "project files need one commit on top of HEAD");
    let preview: BTreeSet<String> = plan.baseline_files.keys().cloned().collect();
    for expected in [
        ".intcad/project.toml",
        ".intcad/ci.toml",
        ".intcad/.gitignore",
        "Part.sc",
        "requirements.md",
        "design-intent.md",
    ] {
        assert!(preview.contains(expected), "{expected}: {preview:?}");
    }
    assert!(!preview.contains("README.md"));
    for file in plan.baseline_files.values() {
        assert_eq!(file.sha256.len(), 64, "the preview keeps the full digest");
        assert!(file.mode == "100644" || file.mode == "100755", "{}", file.mode);
    }

    // Anything else dirty refuses with its path and leaves HEAD and the index untouched.
    std::fs::write(repo.join("private-notes.txt"), b"not committed\n").unwrap();
    let mut dirty = ui::new_project_baseline::Baseline::new(&root);
    enter_identity(&mut dirty);
    assert!(dirty.ready());
    let error = dirty.confirm().unwrap_err();
    assert!(error.contains("private-notes.txt"), "{error}");
    assert_eq!(git_text(&root, &["rev-parse", "HEAD"]), prior);
    assert!(!git_text(&root, &["ls-files"]).contains(".intcad/project.toml"));
    std::fs::remove_file(repo.join("private-notes.txt")).unwrap();

    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    let preview: BTreeSet<String> = baseline.plan.as_ref().unwrap().baseline_files.keys().cloned().collect();
    enter_identity(&mut baseline);
    let applied = baseline.confirm().unwrap();
    assert_eq!(applied.branch, "main");
    assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), "2");
    let head = git_text(&root, &["rev-parse", "HEAD"]);
    assert_eq!(git_text(&root, &["rev-parse", "HEAD^"]), prior);
    let changed: BTreeSet<String> = git_text(&root, &["diff-tree", "-r", "--name-only", &prior, &head])
        .lines().map(str::to_string).collect();
    assert_eq!(changed, preview, "one commit holds exactly the previewed project files");
    assert_eq!(git_text(&root, &["status", "--porcelain"]), "");
    assert_eq!(git_text(&root, &["rev-parse", "HEAD~1"]), prior, "the earlier history is the parent");

    let store = WorkItems::open(&root).unwrap();
    store.create_as(&intcad_project::work_items::Actor::human("test").unwrap(), CreateDraft { kind: "ticket".into(), title: "Works after attach".into(), ..Default::default() }).unwrap();
}

#[test]
fn new_project_dialog_create_action_dispatches_without_engine_commands() {
    let mut host = Host::new();
    let parent = host.root.join("dialog");
    std::fs::create_dir_all(&parent).unwrap();
    ui::new_project::open(&mut host.app);
    {
        let dialog = host.app.new_project.as_mut().expect("the window is open");
        dialog.name = "Dialog".into();
        dialog.folder = parent.to_string_lossy().into_owned();
    }
    host.frame(vec![]);
    host.frame(vec![]);
    let at = ui::scenario::handle_at("dialog:ok").expect("the real Create button is laid out");
    host.frame(vec![egui::Event::PointerMoved(at)]);
    host.frame(vec![egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    }]);
    host.frame(vec![egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    }]);

    let root = parent.join("Dialog");
    let design = root.join("Dialog.sc");
    assert!(root.join(".intcad/project.toml").is_file(), "the window's Create action made the project files");
    assert!(design.is_file(), "the window's Create action saved the open design");
    assert_eq!(host.app.session.path.as_deref(), Some(design.to_string_lossy().as_ref()));
    assert!(host.app.new_project_baseline.is_some(), "the baseline step follows Create");
}

#[test]
fn baseline_dialog_at_1024x720_keeps_identity_ok_and_error_visible() {
    let mut host = Host::new();
    let root = host.project("FitDialog");
    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    baseline.needs_identity = true;
    baseline.name = "Alice Designer".into();
    baseline.email = "alice@example.invalid".into();
    let raw = "`git update-index --add --cacheinfo 100644,e934adfd1b9e6221c1d83189148fb490f7e92f70,.intcad/.gitignore` failed (128): fatal: Unable to create 'C:\\Users\\intcad\\wi99\\Bracket\\.git\\intcad-work-items\\tmp\\20c161bb.index.lock': Invalid argument";
    baseline.confirm_error = Some(raw.into());
    // That Windows failure came after blobs were written: the window must ask for a readback.
    baseline.readback = ui::new_project_baseline::Readback::Required;
    host.app.new_project_baseline = Some(baseline);

    // The interrupted state in English and Chinese: collapsed first, then expanded, then
    // collapsed again for the next language.
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 720.0));
    for language in ["en", "zh"] {
        host.app.preferences.language = language.into();
        let locale = Words(language);
        let painted = painted_text(&host.settle_at(screen.size()));

        let window = ui::scenario::rect_of("dialog:window").expect("the baseline window is laid out");
        assert!(screen.contains_rect(window), "{language}: the dialog must fit the 1024x720 viewport: {window:?} in {screen:?}");
        for (name, rect) in [
            ("name field", ui::scenario::rect_of(&format!("dialog:widget:{}", locale.text("ui.work_items_baseline_name")))),
            ("email field", ui::scenario::rect_of(&format!("dialog:widget:{}", locale.text("ui.work_items_baseline_email")))),
            ("error text", ui::scenario::rect_of("dialog:report:baseline_confirm_error")),
            ("readback action", ui::scenario::rect_of("dialog:baseline:readback")),
            ("Technical details", ui::scenario::rect_of("dialog:baseline:details")),
        ] {
            let rect = rect.unwrap_or_else(|| panic!("{language}: {name} has no rect"));
            assert!(screen.contains_rect(rect), "{language}: {name} must be visible at 1024x720: {rect:?} in {screen:?}");
        }
        for handle in [
            format!("dialog:{}", locale.text("ui.work_items_baseline_name")),
            format!("dialog:{}", locale.text("ui.work_items_baseline_email")),
            "dialog:ok".into(),
            "dialog:baseline:readback".into(),
            "dialog:baseline:details".into(),
        ] {
            visible_handle(&handle, screen);
        }
        assert!(ui::scenario::handle_at("dialog:baseline:check_again").is_none(), "{language}: one recovery action, the readback");
        assert!(
            painted.contains(locale.text("ui.work_items_baseline_confirm_interrupted")),
            "{language}: the short explanation is shown:\n{painted}"
        );
        assert!(painted.contains(locale.text("ui.work_items_baseline_readback")), "{language}: the readback action is labelled:\n{painted}");
        assert!(!painted.contains("update-index"), "{language}: the raw error stays behind Technical details:\n{painted}");
        assert!(ui::scenario::rect_of("dialog:baseline:details_text").is_none(), "{language}: Technical details starts collapsed");

        // Expanded, the raw text and its Copy action fit the same window, and the fields stay.
        let at = visible_handle("dialog:baseline:details", screen);
        host.click_at(screen.size(), at);
        let painted = painted_text(&host.settle_at(screen.size()));
        assert!(painted.contains("update-index"), "{language}: Technical details shows the raw error once expanded:\n{painted}");
        assert!(painted.contains(locale.text("ui.work_items_baseline_copy_details")), "{language}: {painted}");
        for name in ["dialog:baseline:details_text", "dialog:baseline:copy_details"] {
            let rect = ui::scenario::rect_of(name).unwrap_or_else(|| panic!("{language}: {name} has no rect"));
            assert!(screen.contains_rect(rect), "{language}: {name} must be visible at 1024x720: {rect:?} in {screen:?}");
        }
        visible_handle("dialog:baseline:copy_details", screen);
        visible_handle("dialog:ok", screen);
        let baseline = host.app.new_project_baseline.as_ref().expect("the window stays open");
        assert_eq!((baseline.name.as_str(), baseline.email.as_str()), ("Alice Designer", "alice@example.invalid"));
        host.click_at(screen.size(), visible_handle("dialog:baseline:details", screen));
        assert!(painted_text(&host.settle_at(screen.size())).contains(locale.text("ui.work_items_baseline_details")));
        assert!(ui::scenario::rect_of("dialog:baseline:details_text").is_none(), "{language}: collapsed again");
    }
}

/// A confirmation that stopped after it could write keeps the folder and the typed identity,
/// hides its raw error behind a copyable Technical details, and refuses another write until the
/// project is read back. It never assumes the attempt changed nothing.
#[test]
fn an_interrupted_confirmation_requires_a_readback_before_another_write() {
    let mut host = Host::new();
    let repo = host.root.join("interrupted");
    init_repository(&repo);
    let design = repo.join("Part.sc");
    host.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
    host.app.run("file.save_as", json!({"path": design.to_string_lossy()})).unwrap();
    let root = PathBuf::from(ui::new_project::attach_project(&mut host.app, &design.to_string_lossy()).unwrap());
    let commits = git_text(&root, &["rev-list", "--count", "HEAD"]);
    assert_eq!(commits, "1");

    // The temporary index directory is a file: the confirmation takes the writer lock, may write
    // the identity and writes the blobs, then stops (the Windows `index.lock` symptom).
    let private = root.join(".git").join("intcad-work-items");
    std::fs::create_dir_all(&private).unwrap();
    std::fs::write(private.join("tmp"), b"blocked").unwrap();

    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    assert!(baseline.plan.as_ref().is_some_and(|plan| plan.create_baseline), "the project files need one commit");
    baseline.name = "Typed Person".into();
    baseline.email = "typed@example.invalid".into();
    assert!(baseline.ready());
    host.app.new_project_baseline = Some(baseline);
    host.app.preferences.language = "en".into();

    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 720.0));
    host.settle_at(screen.size());
    let ok = visible_handle("dialog:ok", screen);
    host.click_at(screen.size(), ok);
    let painted = painted_text(&host.settle_at(screen.size()));

    let failed = host.app.new_project_baseline.as_ref().expect("the failed step stays open");
    let raw = failed.confirm_error.clone().expect("the raw error is kept for Technical details");
    assert!(raw.contains("intcad-work-items"), "{raw}");
    assert_eq!(failed.readback, ui::new_project_baseline::Readback::Required, "a failure after a possible write asks for a readback");
    assert!(!failed.ready(), "writes stay disabled until the project is read back");
    assert_eq!(std::fs::canonicalize(&failed.root).unwrap(), std::fs::canonicalize(&root).unwrap(), "the folder is kept");
    assert_eq!((failed.name.as_str(), failed.email.as_str()), ("Typed Person", "typed@example.invalid"), "the typed identity is kept");
    assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), commits, "no commit was made");
    assert!(painted.contains(ui::i18n::tr("ui.work_items_baseline_confirm_interrupted")), "{painted}");
    assert!(!painted.contains(&raw), "the raw error stays behind Technical details:\n{painted}");
    let summary = ui::scenario::rect_of("dialog:report:baseline_confirm_error").expect("the short explanation is laid out");
    assert!(screen.contains_rect(summary), "{summary:?}");
    assert!(ui::scenario::rect_of("dialog:baseline:details_text").is_none(), "Technical details starts collapsed");

    // OK does nothing now, and a direct confirm refuses without writing.
    host.click_at(screen.size(), visible_handle("dialog:ok", screen));
    let mut baseline = host.app.new_project_baseline.take().expect("the step stays open");
    assert_eq!(baseline.confirm_error.as_deref(), Some(raw.as_str()), "a disabled OK did not try again");
    let refused = baseline.confirm().unwrap_err();
    assert!(refused.contains("read"), "{refused}");
    assert_eq!(baseline.readback, ui::new_project_baseline::Readback::Required);
    assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), commits, "the refused retry wrote no commit");
    host.app.new_project_baseline = Some(baseline);
    host.settle_at(screen.size());

    // Technical details: collapsed until opened, then the exact raw text is copyable.
    host.click_at(screen.size(), visible_handle("dialog:baseline:details", screen));
    let painted = painted_text(&host.settle_at(screen.size()));
    assert!(painted.contains(&raw), "the raw error shows once expanded:\n{painted}");
    let commands = host.click_at(screen.size(), visible_handle("dialog:baseline:copy_details", screen));
    assert_eq!(copied_text(&commands), vec![raw.clone()], "Copy puts exactly the raw error on the clipboard");
    assert!(opened_urls(&commands).is_empty());

    // A readback that itself fails keeps writes disabled and offers one recovery action: read
    // the project again, not also "Check again".
    let manifest = root.join(".intcad").join("project.toml");
    let hidden = root.join(".intcad").join("project.toml.hidden");
    std::fs::rename(&manifest, &hidden).unwrap();
    host.click_at(screen.size(), visible_handle("dialog:baseline:readback", screen));
    let unread = host.app.new_project_baseline.as_ref().expect("the step stays open");
    let readback_error = unread.error.clone().expect("the readback is refused without the project manifest");
    assert_eq!(unread.readback, ui::new_project_baseline::Readback::Required, "a failed readback is not a readback");
    assert!(!unread.ready(), "writes stay disabled after a failed readback");
    assert_eq!((unread.name.as_str(), unread.email.as_str()), ("Typed Person", "typed@example.invalid"));
    let painted = painted_text(&host.settle_at(screen.size()));
    assert!(painted.contains(ui::i18n::tr("ui.work_items_baseline_readback_failed")), "{painted}");
    assert!(painted.contains(ui::i18n::tr("ui.work_items_baseline_confirm_interrupted")), "{painted}");
    assert!(!painted.contains(ui::i18n::tr("ui.work_items_baseline_preview_failed")), "{painted}");
    assert!(!painted.contains(&readback_error) && !painted.contains(&raw), "raw errors stay behind Technical details:\n{painted}");
    visible_handle("dialog:baseline:readback", screen);
    assert!(ui::scenario::handle_at("dialog:baseline:check_again").is_none(), "one recovery action after a failed readback");
    host.click_at(screen.size(), visible_handle("dialog:baseline:details", screen));
    let painted = painted_text(&host.settle_at(screen.size()));
    assert!(painted.contains(&readback_error) && painted.contains(&raw), "both raw errors are in Technical details:\n{painted}");
    assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), commits, "the failed readback wrote nothing");
    std::fs::rename(&hidden, &manifest).unwrap();

    // Read the project back: the preview is current again and a retry is allowed.
    host.click_at(screen.size(), visible_handle("dialog:baseline:readback", screen));
    let read = host.app.new_project_baseline.as_ref().expect("the step stays open");
    assert_eq!(read.readback, ui::new_project_baseline::Readback::Done);
    assert!(read.plan.is_some(), "the readback previews the project's current state");
    assert_eq!((read.name.as_str(), read.email.as_str()), ("Typed Person", "typed@example.invalid"), "the readback keeps the typed identity");
    assert!(read.ready(), "a retry is allowed after the readback");
    assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), commits, "reading back wrote nothing");
    let painted = painted_text(&host.settle_at(screen.size()));
    assert!(painted.contains(ui::i18n::tr("ui.work_items_baseline_confirm_read_back")), "{painted}");
    assert!(!painted.contains(&raw), "the readback collapses Technical details again:\n{painted}");
    assert_eq!(host.state()["workItemsSetupError"], Value::String(raw.clone()), "the page keeps the failure reason after the readback");

    std::fs::remove_file(private.join("tmp")).unwrap();
    host.settle_at(screen.size());
    host.click_at(screen.size(), visible_handle("dialog:ok", screen));
    let done = host.app.new_project_baseline.as_ref().expect("the step shows its result");
    assert!(done.applied.is_some(), "the retry after a readback commits: {:?}", done.confirm_error);
    assert_eq!(done.readback, ui::new_project_baseline::Readback::NotNeeded);
    assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), "2", "exactly one commit after the retry");
}

/// The confirmation's answer was lost, but the readback finds the baseline made and nothing left
/// to do: the step says it finished instead of asking for another try, and the page drops the
/// stale failure reason.
#[test]
fn a_readback_that_finds_the_work_done_says_it_finished() {
    let mut host = Host::new();
    let root = host.project("Finished");
    let mut first = ui::new_project_baseline::Baseline::new(&root);
    enter_identity(&mut first);
    first.confirm().unwrap();
    let head = git_text(&root, &["rev-parse", "HEAD"]);

    // The state a failure after `update-ref` leaves: the write landed, the error came anyway.
    let raw = "`git read-tree` failed (signal): the connection to Git was lost after `update-ref`";
    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    baseline.confirm_error = Some(raw.into());
    baseline.readback = ui::new_project_baseline::Readback::Required;
    host.app.new_project_baseline = Some(baseline);
    ui::tickets::work_items_setup_changed(&mut host.app, Some(raw.into()));
    assert_eq!(host.state()["workItemsSetupError"], Value::String(raw.into()), "the page shows the failure first");

    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 720.0));
    host.app.preferences.language = "en".into();
    host.settle_at(screen.size());
    host.click_at(screen.size(), visible_handle("dialog:baseline:readback", screen));
    let read = host.app.new_project_baseline.as_ref().expect("the step stays open");
    assert_eq!(read.readback, ui::new_project_baseline::Readback::Done);
    assert!(!read.has_work() && !read.ready(), "nothing is left to do");
    assert_eq!(host.state()["workItemsSetupError"], Value::Null, "a finished setup keeps no failure reason on the page");
    for language in ["en", "zh"] {
        host.app.preferences.language = language.into();
        let locale = Words(language);
        let painted = painted_text(&host.settle_at(screen.size()));
        assert!(painted.contains(locale.text("ui.work_items_baseline_confirm_finished")), "{language}: it says it finished:\n{painted}");
        assert!(!painted.contains(locale.text("ui.work_items_baseline_confirm_read_back")), "{language}: no request to try again:\n{painted}");
        assert!(!painted.contains(raw), "{language}: the raw error stays behind Technical details:\n{painted}");
        visible_handle("dialog:baseline:details", screen);
    }
    assert_eq!(git_text(&root, &["rev-parse", "HEAD"]), head, "the readback wrote nothing");
}

/// A refused preview explains itself in a short sentence with a next action, keeps the raw
/// reason behind Technical details and the typed identity, and can be checked again.
#[test]
fn a_refused_preview_explains_the_next_action_and_checks_again() {
    let mut host = Host::new();
    let root = host.project("Nested");
    // A repository made around the project after it was created: the preview refuses.
    let outer = root.parent().unwrap().to_path_buf();
    assert!(git(&outer, &["init", "-q", "-b", "main"]).status.success());
    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    let raw = baseline.error.clone().expect("the preview is refused");
    assert!(raw.contains("inside another Git repository"), "{raw}");
    assert!(!baseline.git_missing);
    baseline.name = "Typed Person".into();
    baseline.email = "typed@example.invalid".into();
    host.app.new_project_baseline = Some(baseline);

    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 720.0));
    for language in ["en", "zh"] {
        host.app.preferences.language = language.into();
        let painted = painted_text(&host.settle_at(screen.size()));
        let locale = Words(language);
        assert!(painted.contains(locale.text("ui.work_items_baseline_preview_failed")), "{language}: the short explanation:\n{painted}");
        assert!(!painted.contains(&raw), "{language}: the raw error stays behind Technical details:\n{painted}");
        assert!(ui::scenario::rect_of("dialog:baseline:details_text").is_none(), "{language}: collapsed");
        visible_handle("dialog:baseline:details", screen);
        visible_handle("dialog:baseline:check_again", screen);
    }
    host.app.preferences.language = "en".into();
    host.settle_at(screen.size());

    host.click_at(screen.size(), visible_handle("dialog:baseline:details", screen));
    let painted = painted_text(&host.settle_at(screen.size()));
    assert!(painted.contains(&raw), "{painted}");
    let commands = host.click_at(screen.size(), visible_handle("dialog:baseline:copy_details", screen));
    assert_eq!(copied_text(&commands), vec![raw.clone()]);

    // The person removes the outer repository and checks again: the preview is available.
    std::fs::remove_dir_all(outer.join(".git")).unwrap();
    host.click_at(screen.size(), visible_handle("dialog:baseline:check_again", screen));
    let checked = host.app.new_project_baseline.as_ref().expect("the step stays open");
    assert!(checked.error.is_none(), "{:?}", checked.error);
    assert!(checked.plan.is_some());
    assert_eq!((checked.name.as_str(), checked.email.as_str()), ("Typed Person", "typed@example.invalid"));
    assert!(!root.join(".git").exists(), "checking again writes nothing");
}

#[test]
fn a_failed_baseline_keeps_the_setup_banner_and_disables_new_work_item() {
    let mut host = Host::new();
    let root = host.project("FailedSetup");
    let before = host.state();
    assert_eq!(before["workItemsSetup"], Value::Bool(true), "setup starts from a project with no repository");
    assert!(before["workItems"].is_null(), "there is no Work Items view before a repository exists");

    // Leave the repository the failed attempt leaves: `git init` succeeded, HEAD is unborn, and
    // the private state path cannot be made (the failure the page must recover from).
    assert!(git(&root, &["init", "-q", "-b", "main"]).status.success());
    std::fs::write(root.join(".git").join("intcad-work-items"), b"blocked").unwrap();
    ui::tickets::receive(&mut host.app, &egui::Context::default(), r#"{"type":"ticket_work_items_setup"}"#).unwrap();
    enter_identity(host.app.new_project_baseline.as_mut().expect("the setup step opens"));

    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 720.0));
    host.frame_at(screen.size(), Vec::new());
    host.frame_at(screen.size(), Vec::new());
    let at = ui::scenario::handle_at("dialog:ok").expect("the dialog's OK is visible");
    host.frame_at(screen.size(), vec![egui::Event::PointerMoved(at)]);
    for pressed in [true, false] {
        host.frame_at(screen.size(), vec![egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }]);
    }

    host.frame_at(screen.size(), Vec::new());
    host.frame_at(screen.size(), Vec::new());
    let failed = host.app.new_project_baseline.as_ref().expect("the failed step stays open");
    let error = failed.confirm_error.clone().expect("a failed confirm shows its error text");
    assert!(error.contains("intcad-work-items") || error.contains("lock") || error.contains("directory"), "{error}");
    let rect = ui::scenario::rect_of("dialog:report:baseline_confirm_error").expect("the error text is laid out");
    assert!(screen.contains_rect(rect), "the failed confirm's error must be visible at 1024x720: {rect:?}");
    host.app.new_project_baseline = None;

    let state = host.state();
    assert_eq!(state["workItemsSetupError"], Value::String(error), "the page keeps the failure reason");
    assert_eq!(state["workItems"]["baselineMissing"], Value::Bool(true), "the banner returns from the repository state");
    assert!(state["workItems"]["createBase"].is_null(), "no creation pin exists without a baseline");
    assert!(state["workItemsSetup"].is_null(), "the setup entry lives in the Work Items view now");

    // The banner and a visibly disabled New Work Item are what the page renders for this state;
    // the browser fixture checks the same state next to this test's JSON.
}

#[test]
fn new_project_set_identity_action_opens_the_same_form() {
    let mut host = Host::new();
    let root = host.project("SetIdentity");
    ui::tickets::project_changed(&mut host.app);
    ui::tickets::receive(&mut host.app, &egui::Context::default(), r#"{"type":"ticket_work_items_identity"}"#).unwrap();
    let baseline = host.app.new_project_baseline.as_ref().expect("the identity form opens");
    assert_eq!(std::fs::canonicalize(&baseline.root).unwrap(), std::fs::canonicalize(&root).unwrap());
}

#[test]
fn new_project_identity_is_offered_for_an_existing_baseline() {
    let global = std::env::temp_dir().join(format!("intcad-new-project-identity-baseline-{}", std::process::id()));
    std::fs::create_dir_all(&global).unwrap();
    let global = global.join("gitconfig");
    std::fs::write(&global, "").unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "assistant_web::new_project_tests::new_project_identity_existing_baseline_child", "--nocapture", "--test-threads=1"])
        .env("INTCAD_IDENTITY_BASELINE_CHILD", "1")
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
        "the isolated identity-baseline test failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "the isolated identity-baseline test did not run:\n{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn new_project_identity_existing_baseline_child() {
    if std::env::var_os("INTCAD_IDENTITY_BASELINE_CHILD").is_none() {
        return;
    }
    let global = PathBuf::from(std::env::var_os("GIT_CONFIG_GLOBAL").expect("the parent names an empty global configuration"));
    let before = std::fs::read(&global).unwrap();
    let mut host = Host::new();
    let root = host.project("IdentityBaseline");
    assert!(git(&root, &["init", "-q", "-b", "main", "."]).status.success());
    for args in [&["config", "user.name", "Temporary"][..], &["config", "user.email", "temporary@example.invalid"]] {
        assert!(git(&root, args).status.success());
    }
    assert!(git(&root, &["add", "--all"]).status.success());
    assert!(git(&root, &["commit", "-qm", "baseline with a temporary identity"]).status.success());
    let head = git_text(&root, &["rev-parse", "HEAD"]);
    for key in ["user.name", "user.email"] {
        assert!(git(&root, &["config", "--unset", key]).status.success());
    }

    ui::tickets::project_changed(&mut host.app);
    ui::tickets::receive(&mut host.app, &egui::Context::default(), r#"{"type":"ticket_work_items_identity"}"#).unwrap();
    let mut baseline = host.app.new_project_baseline.take().expect("the set-identity action opens the form");
    assert!(baseline.needs_identity, "an existing baseline still offers the identity form");
    assert!(!baseline.has_work(), "there is no repository or baseline to create");
    assert!(!baseline.ready());
    baseline.name = "Bad\nName".into();
    baseline.email = "local@example.invalid".into();
    assert!(!baseline.ready(), "control characters never enable OK");
    let error = baseline.confirm().unwrap_err();
    assert!(error.contains("control") || error.contains("line break"), "{error}");
    assert!(!git(&root, &["config", "--local", "user.name"]).status.success(), "no partial identity is written");
    assert_eq!(git_text(&root, &["rev-parse", "HEAD"]), head);

    baseline.name = "Local Person".into();
    let applied = baseline.confirm();
    assert!(applied.is_ok(), "{applied:?}");
    assert_eq!(git_text(&root, &["config", "--local", "user.name"]), "Local Person");
    assert_eq!(git_text(&root, &["config", "--local", "user.email"]), "local@example.invalid");
    assert_eq!(std::fs::read(&global).unwrap(), before, "the global configuration is untouched");
    WorkItems::open(&root).unwrap()
        .create_as(
            &intcad_project::work_items::Actor::human("test").unwrap(),
            CreateDraft { kind: "ticket".into(), title: "Definition after identity".into(), ..Default::default() },
        )
        .unwrap();
}

#[test]
fn new_project_missing_git_is_reported_by_error_kind() {
    // PATH and HOME name a directory this test owns: removed when the guard drops, also when an
    // assertion below fails.
    let empty = OwnedDir::new("no-git");
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "assistant_web::new_project_tests::new_project_missing_git_child", "--nocapture", "--test-threads=1"])
        .env("INTCAD_MISSING_GIT_CHILD", "1")
        .env("PATH", &empty.0)
        .env("HOME", &empty.0)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "the isolated missing-Git test failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "the isolated missing-Git test did not run:\n{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let path = empty.0.clone();
    drop(empty);
    assert!(!path.exists(), "the empty PATH directory is removed with its owner");
}

#[test]
fn new_project_missing_git_child() {
    if std::env::var_os("INTCAD_MISSING_GIT_CHILD").is_none() {
        return;
    }
    let mut host = Host::new();
    let root = host.project("NoGit");
    assert!(root.join(".intcad/project.toml").is_file(), "project files do not need Git");
    assert!(root.join("NoGit.sc").is_file());
    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    assert!(baseline.git_missing, "the missing executable is recognised by error kind");
    assert!(baseline.plan.is_none());
    let raw = baseline.error.clone().expect("the preview is refused");
    assert!(raw.contains("install Git"), "{raw}");
    assert!(!root.join(".git").exists());
    baseline.name = "Typed Person".into();
    baseline.email = "typed@example.invalid".into();
    host.app.new_project_baseline = Some(baseline);

    // The guidance in both languages: Git for Windows from its official site, PATH, a restart,
    // and the 2.26 floor kept apart from the 2.34 operations. No version is claimed as tested.
    for language in ["en", "zh"] {
        let locale = Words(language);
        let windows = locale.text("ui.work_items_baseline_install_windows");
        assert!(windows.contains("Git for Windows") && windows.contains("PATH") && windows.contains("Intcad"), "{language}: {windows}");
        let versions = locale.text("ui.work_items_baseline_git_versions");
        assert!(versions.contains("2.26") && versions.contains("2.34"), "{language}: {versions}");
        let other = locale.text("ui.work_items_baseline_install");
        assert!(other.contains("PATH") && other.contains("Intcad") && !other.contains("Git for Windows"), "{language}: {other}");
        for text in [windows, versions, other] {
            assert!(!text.contains("tested") && !text.contains("测试"), "{language}: no version is claimed as tested: {text}");
        }
    }
    assert_eq!(ui::new_project_baseline::GIT_FOR_WINDOWS_URL, "https://gitforwindows.org/");

    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 720.0));
    host.ctx.set_os(egui::os::OperatingSystem::Windows);
    for language in ["en", "zh"] {
        host.app.preferences.language = language.into();
        let locale = Words(language);
        let mut commands = host.frame_at(screen.size(), Vec::new()).platform_output.commands;
        let output = host.frame_at(screen.size(), Vec::new());
        commands.extend(output.platform_output.commands.iter().cloned());
        let painted = painted_text(&output);
        assert!(painted.contains(locale.text("ui.work_items_baseline_install_windows")), "{language}: Windows guidance:\n{painted}");
        assert!(painted.contains(locale.text("ui.work_items_baseline_git_versions")), "{language}: versions:\n{painted}");
        assert!(!painted.contains(&raw), "{language}: the raw error stays behind Technical details:\n{painted}");
        assert!(ui::scenario::rect_of("dialog:baseline:details_text").is_none(), "{language}: collapsed");
        visible_handle("dialog:baseline:details", screen);
        for name in ["dialog:report:baseline_install", "dialog:baseline:git_for_windows"] {
            let rect = ui::scenario::rect_of(name).unwrap_or_else(|| panic!("{language}: {name} has no rect"));
            assert!(screen.contains_rect(rect), "{language}: {name} must be visible at 1024x720: {rect:?}");
        }
        assert!(opened_urls(&commands).is_empty(), "{language}: nothing opens before the person activates the link");

        let link = visible_handle("dialog:baseline:git_for_windows", screen);
        let commands = host.click_at(screen.size(), link);
        assert_eq!(opened_urls(&commands), vec!["https://gitforwindows.org/".to_string()], "{language}: the fixed official link");
        let baseline = host.app.new_project_baseline.as_ref().expect("the step stays open");
        assert_eq!((baseline.name.as_str(), baseline.email.as_str()), ("Typed Person", "typed@example.invalid"));
        assert!(!root.join(".git").exists(), "{language}: nothing is installed or written");
    }

    // Elsewhere the guidance names PATH and a restart without the Windows download.
    host.ctx.set_os(egui::os::OperatingSystem::Nix);
    host.app.preferences.language = "en".into();
    let output = host.settle_at(screen.size());
    let painted = painted_text(&output);
    assert!(painted.contains(ui::i18n::Locale::for_language("en").text("ui.work_items_baseline_install")), "{painted}");
    assert!(ui::scenario::handle_at("dialog:baseline:git_for_windows").is_none(), "no Windows link off Windows");
    assert!(opened_urls(&output.platform_output.commands).is_empty());

    // Technical details keeps the exact raw error for copying.
    host.click_at(screen.size(), visible_handle("dialog:baseline:details", screen));
    let painted = painted_text(&host.settle_at(screen.size()));
    assert!(painted.contains(&raw), "{painted}");
    let commands = host.click_at(screen.size(), visible_handle("dialog:baseline:copy_details", screen));
    assert_eq!(copied_text(&commands), vec![raw.clone()]);
    host.app.new_project_baseline = None;

    // Without Git, an IntCAD project marker still makes the target root ambiguous.
    let error = intcad_project::project::create(&root, "Nested", "Nested").unwrap_err();
    assert!(error.to_string().contains("IntCAD project") || error.to_string().contains("inside another project"), "{error}");
    assert!(!root.join("Nested").exists(), "no nested project is written");
}

/// The first executable called `name` on this process's PATH.
#[cfg(unix)]
fn find_program(name: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = std::env::var_os("PATH").expect("the test runs with a PATH");
    std::env::split_paths(&path)
        .map(|directory| directory.join(name))
        .find(|candidate| std::fs::metadata(candidate).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0))
        .unwrap_or_else(|| panic!("no `{name}` on PATH"))
}

/// Git 2.25.9 as Work Items sees it: `git version` answers 2.25.9 and every other command runs
/// the real Git, so a project without a repository previews successfully.
#[cfg(unix)]
#[test]
fn new_project_outdated_git_disables_confirm_before_any_write() {
    use std::os::unix::fs::PermissionsExt;
    let bin = OwnedDir::new("old-git");
    let wrapper = bin.0.join("git");
    let script = format!(
        "#!{}\nfor last; do :; done\nif [ \"$last\" = version ]; then echo 'git version 2.25.9'; exit 0; fi\nexec '{}' \"$@\"\n",
        find_program("sh").display(),
        find_program("git").display()
    );
    std::fs::write(&wrapper, script).unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "assistant_web::new_project_tests::new_project_outdated_git_child", "--nocapture", "--test-threads=1"])
        .env("INTCAD_OUTDATED_GIT_CHILD", "1")
        .env("PATH", &bin.0)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "the isolated outdated-Git test failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "the isolated outdated-Git test did not run:\n{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn new_project_outdated_git_child() {
    use intcad_project::work_items::git::Version;
    if std::env::var_os("INTCAD_OUTDATED_GIT_CHILD").is_none() {
        return;
    }
    assert_eq!(intcad_project::work_items::git::version().unwrap(), Version(2, 25, 9), "the wrapper reports an old Git");
    let mut host = Host::new();
    let root = host.project("OldGit");
    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    assert!(baseline.plan.is_some() && baseline.error.is_none(), "a project without a repository previews without opening one");
    assert!(!baseline.git_missing);
    assert_eq!(baseline.outdated_git, Some(Version(2, 25, 9)), "the step checks the floor itself");
    baseline.name = "Typed Person".into();
    baseline.email = "typed@example.invalid".into();
    assert!(!baseline.ready(), "confirm stays disabled for a Git older than 2.26");
    assert!(baseline.confirm().is_err(), "a direct confirm refuses too");
    assert_eq!(baseline.readback, ui::new_project_baseline::Readback::NotNeeded, "the refusal comes before any write");
    assert!(!root.join(".git").exists(), "no repository is started for a Git the floor refuses");
    host.app.new_project_baseline = Some(baseline);

    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 720.0));
    host.ctx.set_os(egui::os::OperatingSystem::Windows);
    for language in ["en", "zh"] {
        host.app.preferences.language = language.into();
        let locale = Words(language);
        let guidance = locale.format("ui.work_items_baseline_git_outdated_windows", &[("version", "2.25.9")]);
        assert!(guidance.contains("2.25.9") && guidance.contains("Git for Windows") && guidance.contains("PATH") && guidance.contains("Intcad"), "{language}: {guidance}");
        let other = locale.format("ui.work_items_baseline_git_outdated", &[("version", "2.25.9")]);
        assert!(other.contains("2.25.9") && other.contains("2.26") && other.contains("PATH") && !other.contains("Git for Windows"), "{language}: {other}");
        for text in [&guidance, &other] {
            assert!(!text.contains("tested") && !text.contains("测试"), "{language}: no version is claimed as tested: {text}");
        }
        let mut commands = host.frame_at(screen.size(), Vec::new()).platform_output.commands;
        let output = host.frame_at(screen.size(), Vec::new());
        commands.extend(output.platform_output.commands.iter().cloned());
        let painted = painted_text(&output);
        assert!(painted.contains(&guidance), "{language}: the installed version and the Windows guidance:\n{painted}");
        assert!(painted.contains(locale.text("ui.work_items_baseline_git_versions")), "{language}: the 2.26/2.34 note:\n{painted}");
        assert!(ui::scenario::handle_at("dialog:baseline:check_again").is_none(), "{language}: no Check again for an old Git");
        let rect = ui::scenario::rect_of("dialog:report:baseline_install").expect("the guidance is laid out");
        assert!(screen.contains_rect(rect), "{language}: the guidance must be visible at 1024x720: {rect:?}");
        assert!(opened_urls(&commands).is_empty(), "{language}: nothing opens before the person activates the link");
        let commands = host.click_at(screen.size(), visible_handle("dialog:baseline:git_for_windows", screen));
        assert_eq!(opened_urls(&commands), vec!["https://gitforwindows.org/".to_string()], "{language}: the fixed official link");
        host.click_at(screen.size(), visible_handle("dialog:ok", screen));
        assert!(!root.join(".git").exists(), "{language}: the disabled OK starts no repository");
    }

    host.ctx.set_os(egui::os::OperatingSystem::Nix);
    host.app.preferences.language = "en".into();
    let painted = painted_text(&host.settle_at(screen.size()));
    let other = ui::i18n::Locale::for_language("en").format("ui.work_items_baseline_git_outdated", &[("version", "2.25.9")]);
    assert!(painted.contains(&other), "{painted}");
    assert!(ui::scenario::handle_at("dialog:baseline:git_for_windows").is_none(), "no Windows link off Windows");

    // A repository's preview is refused by the floor itself: the step names the old Git and how
    // to upgrade, not "check the folder" and Check again.
    let repo = host.project("OldGitRepository");
    assert!(git(&repo, &["init", "-q", "-b", "main"]).status.success());
    let refused = ui::new_project_baseline::Baseline::new(&repo);
    assert!(refused.error.is_some() && !refused.git_missing, "{:?}", refused.error);
    assert_eq!(refused.outdated_git, Some(Version(2, 25, 9)));
    assert!(!refused.ready());
    let raw = refused.error.clone().unwrap();
    host.app.new_project_baseline = Some(refused);
    let painted = painted_text(&host.settle_at(screen.size()));
    assert!(painted.contains(&other), "{painted}");
    assert!(!painted.contains(ui::i18n::tr("ui.work_items_baseline_preview_failed")), "{painted}");
    assert!(!painted.contains(&raw), "{painted}");
    assert!(ui::scenario::handle_at("dialog:baseline:check_again").is_none());
    visible_handle("dialog:baseline:details", screen);
    host.app.new_project_baseline = None;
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
fn new_project_detached_head_does_not_offer_the_project_files_commit() {
    let mut host = Host::new();
    let repo = host.root.join("detached");
    init_repository(&repo);
    let prior = git_text(&repo, &["rev-parse", "HEAD"]);
    let design = repo.join("Part.sc");
    host.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
    host.app.run("file.save_as", json!({"path": design.to_string_lossy()})).unwrap();
    let root = PathBuf::from(ui::new_project::attach_project(&mut host.app, &design.to_string_lossy()).unwrap());
    assert!(git(&root, &["checkout", "--detach"]).status.success());

    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    let plan = baseline.plan.as_ref().expect("the preview is available");
    assert!(plan.create_baseline && plan.project_files_commit());
    assert!(plan.target_ref.is_none(), "a detached HEAD has no branch the commit could advance");
    assert!(!baseline.ready(), "OK is disabled until a branch is checked out");
    let error = baseline.confirm().unwrap_err();
    assert!(error.contains("branch"), "{error}");
    assert_eq!(git_text(&root, &["rev-parse", "HEAD"]), prior);
    assert!(git_text(&root, &["status", "--porcelain", "--untracked-files=all"]).contains(".intcad/project.toml"));
    assert!(!git_text(&root, &["ls-files"]).contains(".intcad/project.toml"));
}

#[test]
fn new_project_create_inside_an_intcad_project_is_refused_without_writing() {
    let mut host = Host::new();
    let outer = host.project("Outer");
    let error = ui::new_project::create_project(&mut host.app, "Inner", &outer.to_string_lossy()).unwrap_err();
    assert!(error.contains("IntCAD project") || error.contains("inside another project"), "{error}");
    assert!(!outer.join("Inner").exists());
    assert!(!outer.join("Inner/.intcad").exists());
    assert!(!outer.join("requirements.md.bak").exists());
}

#[test]
fn new_project_project_files_commit_uses_the_current_non_default_branch() {
    let mut host = Host::new();
    let repo = host.root.join("feature");
    init_repository(&repo);
    let main_tip = git_text(&repo, &["rev-parse", "main"]);
    assert!(git(&repo, &["checkout", "-q", "-b", "feature"]).status.success());
    let design = repo.join("Part.sc");
    host.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
    host.app.run("file.save_as", json!({"path": design.to_string_lossy()})).unwrap();
    let root = PathBuf::from(ui::new_project::attach_project(&mut host.app, &design.to_string_lossy()).unwrap());
    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    assert_eq!(baseline.plan.as_ref().unwrap().target_ref.as_deref(), Some("refs/heads/feature"));
    enter_identity(&mut baseline);
    let applied = baseline.confirm().unwrap();
    assert_eq!(git_text(&root, &["rev-parse", "feature"]), applied.commit);
    assert_eq!(git_text(&root, &["rev-parse", "main"]), main_tip, "main is not advanced");
    assert_eq!(git_text(&root, &["symbolic-ref", "--short", "HEAD"]), "feature");
}

#[test]
fn new_project_identity_mode_never_commits_project_files() {
    let global = std::env::temp_dir().join(format!("intcad-identity-mode-{}", std::process::id()));
    std::fs::create_dir_all(&global).unwrap();
    let global = global.join("gitconfig");
    std::fs::write(&global, "").unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "assistant_web::new_project_tests::new_project_identity_mode_child", "--nocapture", "--test-threads=1"])
        .env("INTCAD_IDENTITY_MODE_CHILD", "1")
        .env("GIT_CONFIG_GLOBAL", &global)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("GIT_AUTHOR_NAME")
        .env_remove("GIT_AUTHOR_EMAIL")
        .env_remove("GIT_COMMITTER_NAME")
        .env_remove("GIT_COMMITTER_EMAIL")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"), "{}", String::from_utf8_lossy(&output.stdout));
}

#[test]
fn new_project_identity_mode_child() {
    if std::env::var_os("INTCAD_IDENTITY_MODE_CHILD").is_none() {
        return;
    }
    let global = PathBuf::from(std::env::var_os("GIT_CONFIG_GLOBAL").expect("the parent names an empty global configuration"));
    let before = std::fs::read(&global).unwrap();
    let mut host = Host::new();
    let repo = host.root.join("identity-mode");
    init_repository(&repo);
    let prior = git_text(&repo, &["rev-parse", "HEAD"]);
    let design = repo.join("Part.sc");
    host.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
    host.app.run("file.save_as", json!({"path": design.to_string_lossy()})).unwrap();
    let root = PathBuf::from(ui::new_project::attach_project(&mut host.app, &design.to_string_lossy()).unwrap());
    for key in ["user.name", "user.email"] {
        assert!(git(&root, &["config", "--unset", key]).status.success());
    }
    ui::tickets::project_changed(&mut host.app);
    ui::tickets::receive(&mut host.app, &egui::Context::default(), r#"{"type":"ticket_work_items_identity"}"#).unwrap();
    let mut baseline = host.app.new_project_baseline.take().expect("the identity form opens");
    assert!(baseline.needs_identity);
    baseline.name = "Local Person".into();
    baseline.email = "local@example.invalid".into();
    assert!(baseline.ready());
    let applied = baseline.confirm().unwrap();
    assert!(applied.identity_saved, "identity-only mode reports an identity save");
    assert_eq!(git_text(&root, &["config", "--local", "user.name"]), "Local Person");
    assert_eq!(git_text(&root, &["rev-parse", "HEAD"]), prior, "no project-files commit was made");
    assert!(!git_text(&root, &["ls-files"]).contains(".intcad/project.toml"));

    // Identity mode in a project without a repository refuses before writing: the form may not
    // create a repository or global configuration behind the baseline step's back.
    let no_repo = host.project("NoRepoIdentity");
    assert!(!no_repo.join(".git").exists());
    ui::tickets::project_changed(&mut host.app);
    ui::tickets::receive(&mut host.app, &egui::Context::default(), r#"{"type":"ticket_work_items_identity"}"#).unwrap();
    let mut baseline = host.app.new_project_baseline.take().expect("the identity form opens");
    assert!(baseline.needs_identity);
    assert!(!baseline.ready(), "the form cannot confirm without a repository");
    baseline.name = "No Repository".into();
    baseline.email = "no-repo@example.invalid".into();
    let error = baseline.confirm().unwrap_err();
    assert!(error.contains("no Git repository") || error.contains("version history"), "{error}");
    assert!(!no_repo.join(".git").exists(), "identity mode never creates a repository");
    assert!(!git(&no_repo, &["config", "--local", "user.name"]).status.success(), "no identity is written without a repository");
    assert_eq!(std::fs::read(&global).unwrap(), before, "the global configuration is untouched");
}

#[test]
fn new_project_detached_identity_is_saved_without_a_branch_result() {
    let global = std::env::temp_dir().join(format!("intcad-detached-identity-{}", std::process::id()));
    std::fs::create_dir_all(&global).unwrap();
    let global = global.join("gitconfig");
    std::fs::write(&global, "").unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "assistant_web::new_project_tests::new_project_detached_identity_child", "--nocapture", "--test-threads=1"])
        .env("INTCAD_DETACHED_IDENTITY_CHILD", "1")
        .env("GIT_CONFIG_GLOBAL", &global)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("GIT_AUTHOR_NAME")
        .env_remove("GIT_AUTHOR_EMAIL")
        .env_remove("GIT_COMMITTER_NAME")
        .env_remove("GIT_COMMITTER_EMAIL")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"), "{}", String::from_utf8_lossy(&output.stdout));
}

#[test]
fn new_project_detached_identity_child() {
    if std::env::var_os("INTCAD_DETACHED_IDENTITY_CHILD").is_none() {
        return;
    }
    let mut host = Host::new();
    let repo = host.root.join("detached-identity");
    init_repository(&repo);
    let design = repo.join("Part.sc");
    host.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
    host.app.run("file.save_as", json!({"path": design.to_string_lossy()})).unwrap();
    let root = PathBuf::from(ui::new_project::attach_project(&mut host.app, &design.to_string_lossy()).unwrap());
    assert!(git(&root, &["add", "--all"]).status.success());
    assert!(git(&root, &["commit", "-qm", "project files"]).status.success());
    for key in ["user.name", "user.email"] {
        assert!(git(&root, &["config", "--unset", key]).status.success());
    }
    assert!(git(&root, &["checkout", "--detach"]).status.success());
    let head = git_text(&root, &["rev-parse", "HEAD"]);
    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    assert!(baseline.needs_identity);
    assert!(!baseline.has_work(), "there is no baseline commit to make");
    baseline.name = "Detached Person".into();
    baseline.email = "detached@example.invalid".into();
    assert!(baseline.ready());
    let applied = baseline.confirm().expect("an identity save needs no branch");
    assert!(applied.identity_saved);
    assert!(applied.branch.is_empty() && applied.commit.is_empty());
    assert_eq!(git_text(&root, &["config", "--local", "user.name"]), "Detached Person");
    assert_eq!(git_text(&root, &["rev-parse", "HEAD"]), head);
}

#[test]
fn new_project_unreadable_git_directory_is_refused_without_writing() {
    let mut host = Host::new();
    let parent = host.root.join("broken-repo");
    std::fs::create_dir_all(&parent).unwrap();
    std::fs::write(parent.join(".git"), b"not a git directory\n").unwrap();
    let error = ui::new_project::create_project(&mut host.app, "Inner", &parent.to_string_lossy()).unwrap_err();
    assert!(error.contains("could not inspect the Git repository"), "{error}");
    assert!(!parent.join("Inner").exists(), "no project is written when the repository cannot be inspected");
    assert!(!parent.join("Inner.sc").exists());
}

#[test]
fn new_project_broken_git_refuses_creation_instead_of_guessing() {
    let fake = std::env::temp_dir().join(format!("intcad-broken-git-{}", std::process::id()));
    std::fs::create_dir_all(fake.join("git")).unwrap();
    let parent = std::env::temp_dir().join(format!("intcad-broken-git-root-{}", std::process::id()));
    std::fs::create_dir_all(&parent).unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "assistant_web::new_project_tests::new_project_broken_git_child", "--nocapture", "--test-threads=1"])
        .env("INTCAD_BROKEN_GIT_CHILD", "1")
        .env("INTCAD_BROKEN_GIT_PARENT", &parent)
        .env("PATH", &fake)
        .env("HOME", &fake)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"), "{}", String::from_utf8_lossy(&output.stdout));
    let _ = std::fs::remove_dir_all(&fake);
    let _ = std::fs::remove_dir_all(&parent);
}

#[test]
fn new_project_broken_git_child() {
    if std::env::var_os("INTCAD_BROKEN_GIT_CHILD").is_none() {
        return;
    }
    let parent = PathBuf::from(std::env::var_os("INTCAD_BROKEN_GIT_PARENT").unwrap());
    let error = intcad_project::project::create(&parent, "Broken", "Broken").unwrap_err();
    assert!(error.to_string().contains("could not inspect the Git repository"), "{error}");
    assert!(!parent.join("Broken").exists());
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
