//! T1: New Project makes the project files, saves the design, previews the Work Items baseline and
//! applies it only on confirmation. Real Git; a headless native owner.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use intcad_project::work_items::{CreateDraft, PageError, RefusalReason, Situation, WorkItems};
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
        // Read what the dialog says through the same accessibility tree a screen reader gets:
        // the plain words must be there, and the folded technical text must not.
        ctx.enable_accesskit();
        ctx.memory_mut(|memory| memory.options.screen_reader = true);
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
    fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        self.frame_at(egui::vec2(1400.0, 1000.0), events)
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

    /// Draw only the baseline window, in the app's language, with the real window layout and
    /// action dispatch. Other surfaces stay out of the accessibility text these tests read.
    fn dialog_frame(&mut self, language: &str, size: egui::Vec2, events: Vec<egui::Event>) -> egui::FullOutput {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let ctx = self.ctx.clone();
        let language = language.to_owned();
        // Drawing the window alone skips SolveApp::ui's per-frame reset; each frame publishes
        // its own handles and rects, and these tests read only the current frame.
        ui::scenario::clear_handles();
        let mut output = ctx.run_ui(raw, |_| {
            let _language = ui::i18n::scope(&language);
            ui::new_project_baseline::show(&mut self.app, &ctx);
        });
        output.textures_delta.clear();
        output
    }
}

/// The accessible text this frame published: labels and text-field values.
fn accessible_texts(output: &egui::FullOutput) -> Vec<String> {
    let Some(tree) = output.platform_output.accesskit_update.as_ref() else { return Vec::new() };
    let mut texts = Vec::new();
    for (_, node) in &tree.nodes {
        if let Some(label) = node.label() {
            texts.push(label.to_owned());
        }
        if let Some(value) = node.value() {
            texts.push(value.to_owned());
        }
    }
    texts
}

fn says(output: &egui::FullOutput, text: &str) -> bool {
    accessible_texts(output).iter().any(|shown| shown == text)
}

fn text_saying(output: &egui::FullOutput, needle: &str) -> Option<String> {
    // A text field can expose both its full value and a clipped label; the full diagnostics are
    // the longest text that contains the probe's text.
    accessible_texts(output).into_iter().filter(|shown| shown.contains(needle)).max_by_key(String::len)
}

fn copied_text(output: &egui::FullOutput) -> Option<String> {
    output.platform_output.commands.iter().find_map(|command| match command {
        egui::OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    })
}

/// No sentence may name Recover, a control this dialog does not offer.
fn no_recover(output: &egui::FullOutput) {
    let texts = accessible_texts(output);
    assert!(
        !texts.iter().any(|text| text.contains("Recover") || text.contains("恢复")),
        "the dialog names a control it does not offer: {texts:?}"
    );
}

/// The label or value of the widget that currently owns the keyboard focus.
fn focused_text(output: &egui::FullOutput) -> Option<String> {
    let tree = output.platform_output.accesskit_update.as_ref()?;
    let (_, node) = tree.nodes.iter().find(|(id, _)| *id == tree.focus)?;
    node.label().map(str::to_owned).or_else(|| node.value().map(str::to_owned))
}

/// Press Tab until the focused control's label is `wanted`, as a keyboard-only person would.
fn tab_until(host: &mut Host, language: &str, size: egui::Vec2, wanted: &str) -> egui::FullOutput {
    let mut output = host.dialog_frame(language, size, Vec::new());
    for _ in 0..160 {
        output = host.dialog_frame(language, size, vec![key_event(egui::Key::Tab, egui::Modifiers::NONE)]);
        if focused_text(&output).as_deref() == Some(wanted) {
            return output;
        }
    }
    panic!("Tab never reached {wanted:?}; the focus ended on {:?}", focused_text(&output));
}

fn activate(host: &mut Host, language: &str, size: egui::Vec2) -> egui::FullOutput {
    host.dialog_frame(language, size, vec![key_event(egui::Key::Enter, egui::Modifiers::NONE)])
}

/// The labels the visible text quotes with “…” — each must be a button in the same state.
fn quoted_labels(text: &str) -> Vec<&str> {
    text.split('“').skip(1).filter_map(|part| part.split('”').next()).collect()
}

/// Whether the accessibility tree shows a button with this exact label, and whether it is enabled.
fn button_enabled(output: &egui::FullOutput, label: &str) -> Option<bool> {
    let tree = output.platform_output.accesskit_update.as_ref()?;
    tree.nodes
        .iter()
        .rev()
        .find(|(_, node)| node.role() == egui::accesskit::Role::Button && node.label() == Some(label))
        .map(|(_, node)| !node.is_disabled())
}

fn no_technical_terms(output: &egui::FullOutput, sentences: &[&str]) {
    for sentence in sentences {
        for marker in ["`", "symbolic-ref", "intcad-work-items", ".git/", "detached HEAD", "git config"] {
            assert!(!sentence.contains(marker), "a plain sentence names technical detail: {sentence:?}");
        }
    }
    let texts = accessible_texts(output);
    for marker in ["technical detail", "inside another Git repository", "could not run", "the project could not be read"] {
        assert!(!texts.iter().any(|text| text.contains(marker)), "raw diagnostics escaped the folded details: {texts:?}");
    }
}

fn pointer_event(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }
}

fn key_event(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
}

fn click_at(host: &mut Host, language: &str, size: egui::Vec2, at: egui::Pos2) -> egui::FullOutput {
    host.dialog_frame(language, size, vec![egui::Event::PointerMoved(at)]);
    host.dialog_frame(language, size, vec![pointer_event(at, true)]);
    host.dialog_frame(language, size, vec![pointer_event(at, false)])
}

fn click_dialog(host: &mut Host, language: &str, size: egui::Vec2, handle: &str) -> egui::FullOutput {
    let at = ui::scenario::handle_at(handle).unwrap_or_else(|| panic!("{handle} is not laid out in the baseline window"));
    click_at(host, language, size, at)
}

/// One frame after a click, so the next layout is measured rather than the click frame.
fn settle_dialog(host: &mut Host, language: &str, size: egui::Vec2) -> egui::FullOutput {
    host.dialog_frame(language, size, Vec::new());
    host.dialog_frame(language, size, Vec::new())
}

/// Fold the raw text away, open it, prove Enter folds and unfolds it, and prove both copy paths
/// put exactly the shown text on egui's clipboard. Returns that text.
fn check_folded_details(host: &mut Host, language: &str, key: &str, needle: &str) -> String {
    let size = egui::vec2(1400.0, 1000.0);
    let toggle = format!("dialog:details:{key}");
    let details = format!("dialog:details_text:{key}");
    let copy = format!("dialog:copy:{key}");
    let collapsed = settle_dialog(host, language, size);
    assert!(ui::scenario::handle_at(&toggle).is_some(), "{key}: the Technical details control is laid out");
    assert!(text_saying(&collapsed, needle).is_none(), "{key}: the raw text is not visible while folded: {:?}", accessible_texts(&collapsed));
    assert!(ui::scenario::rect_of(&details).is_none(), "{key}: no raw details are laid out while folded");

    let _ = click_dialog(host, language, size, &toggle);
    let opened = settle_dialog(host, language, size);
    let raw = text_saying(&opened, needle).unwrap_or_else(|| panic!("{key}: opening Technical details shows the raw text: {:?}", accessible_texts(&opened)));
    assert!(ui::scenario::rect_of(&details).is_some(), "{key}: the raw details are laid out when open");

    // The disclosure keeps keyboard focus after a click; Enter folds and unfolds it.
    host.dialog_frame(language, size, vec![key_event(egui::Key::Enter, Default::default())]);
    let folded = settle_dialog(host, language, size);
    assert!(text_saying(&folded, needle).is_none(), "{key}: Enter folds the details away");
    host.dialog_frame(language, size, vec![key_event(egui::Key::Enter, Default::default())]);
    let unfolded = settle_dialog(host, language, size);
    assert!(text_saying(&unfolded, needle).is_some(), "{key}: Enter opens the details again");

    // Select all and copy from the read-only field: the keyboard path.
    let rect = ui::scenario::rect_of(&details).expect("the open raw text has a rectangle");
    let at = rect.left_top() + egui::vec2(20.0, 8.0);
    let _ = click_at(host, language, size, at);
    let field = egui::Id::new(("baseline_details_text", key));
    assert!(host.ctx.memory(|memory| memory.has_focus(field)), "{key}: clicking the raw text gives it the keyboard focus");
    host.dialog_frame(language, size, vec![key_event(egui::Key::A, egui::Modifiers::COMMAND)]);
    // The windowing backend turns Ctrl+C into egui's Copy event; send that event here.
    let keys = host.dialog_frame(language, size, vec![egui::Event::Copy]);
    assert_eq!(copied_text(&keys).as_deref(), Some(raw.as_str()), "{key}: Ctrl+A then Ctrl+C copies the raw text");

    // The explicit Copy action, by pointer.
    let button = click_dialog(host, language, size, &copy);
    assert_eq!(copied_text(&button).as_deref(), Some(raw.as_str()), "{key}: Copy puts exactly the raw text on the clipboard");
    raw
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
    store.create(CreateDraft { kind: "ticket".into(), title: "Works after attach".into(), ..Default::default() }).unwrap();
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
    for language in ["en", "zh"] {
        let mut host = Host::new();
        host.app.preferences.language = language.into();
        let root = host.project("FitDialog");
        assert!(git(&root, &["init", "-q", "-b", "main"]).status.success());
        std::fs::write(root.join(".git").join("intcad-work-items"), b"blocked").unwrap();
        let mut baseline = ui::new_project_baseline::Baseline::new(&root);
        baseline.needs_identity = true;
        baseline.name = "Alice Designer".into();
        baseline.email = "alice@example.invalid".into();
        host.app.new_project_baseline = Some(baseline);

        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 720.0));
        host.dialog_frame(language, screen.size(), Vec::new());
        host.dialog_frame(language, screen.size(), Vec::new());
        click_dialog(&mut host, language, screen.size(), "dialog:ok");
        settle_dialog(&mut host, language, screen.size());

        let window = ui::scenario::rect_of("dialog:window").expect("the baseline window is laid out");
        assert!(screen.contains_rect(window), "{language}: the dialog must fit the 1024x720 viewport: {window:?} in {screen:?}");
        let (name_label, email_label) = {
            let _language = ui::i18n::scope(language);
            (
                ui::i18n::tr("ui.work_items_baseline_name").to_owned(),
                ui::i18n::tr("ui.work_items_baseline_email").to_owned(),
            )
        };
        for (name, rect) in [
            ("name field", ui::scenario::rect_of(&format!("dialog:widget:{name_label}"))),
            ("email field", ui::scenario::rect_of(&format!("dialog:widget:{email_label}"))),
            ("failure text", ui::scenario::rect_of("dialog:report:baseline_confirm_error")),
            ("next step", ui::scenario::rect_of("dialog:report:baseline_confirm_error_next")),
        ] {
            let rect = rect.unwrap_or_else(|| panic!("{language}: {name} has no rect"));
            assert!(screen.contains_rect(rect), "{language}: {name} must be visible at 1024x720: {rect:?} in {screen:?}");
        }
        for handle in [
            "dialog:details:baseline_confirm_error".to_owned(),
            format!("dialog:{name_label}"),
            format!("dialog:{email_label}"),
            "dialog:ok".into(),
            "dialog:cancel".into(),
        ] {
            let at = ui::scenario::handle_at(&handle).unwrap_or_else(|| panic!("{language}: {handle} has no visible handle"));
            assert!(screen.contains(at), "{language}: {handle} must be clickable at 1024x720: {at:?}");
        }

        click_dialog(&mut host, language, screen.size(), "dialog:details:baseline_confirm_error");
        settle_dialog(&mut host, language, screen.size());
        for handle in ["dialog:ok", "dialog:cancel", "dialog:details:baseline_confirm_error"] {
            let at = ui::scenario::handle_at(handle).unwrap_or_else(|| panic!("{language}: {handle} has no handle with the details open"));
            assert!(screen.contains(at), "{language}: {handle} stays clickable with the details open: {at:?}");
        }
    }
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
    assert!(failed.confirm_error.is_some(), "a failed confirm keeps its typed error");
    assert!(failed.plan.is_some(), "the preview is re-read after the failed write");
    assert!(ui::scenario::handle_at("dialog:details:baseline_confirm_error").is_some(), "the failure has a folded technical-details control");
    let rect = ui::scenario::rect_of("dialog:report:baseline_confirm_error").expect("the error text is laid out");
    assert!(screen.contains_rect(rect), "the failed confirm's error must be visible at 1024x720: {rect:?}");
    let visible = accessible_texts(&host.dialog_frame("en", screen.size(), Vec::new()));
    assert!(
        visible.iter().any(|text| text == "Another program is using this project. Nothing was lost."),
        "the dialog says what happened in plain words: {visible:?}"
    );
    host.app.new_project_baseline = None;

    let state = host.state();
    let details = state["workItemsSetupError"]["details"].as_str().expect("the page keeps the failure reason").to_owned();
    assert!(details.contains("intcad-work-items") || details.contains("lock") || details.contains("directory"), "{details}");
    assert_eq!(state["workItemsSetupError"]["situation"], "busy", "{state}");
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
        .create(CreateDraft { kind: "ticket".into(), title: "Definition after identity".into(), ..Default::default() })
        .unwrap();
}

#[test]
fn new_project_identity_write_failure_is_plain_and_retries_once() {
    let global = std::env::temp_dir().join(format!("intcad-identity-write-failure-{}", std::process::id()));
    std::fs::create_dir_all(&global).unwrap();
    let global = global.join("gitconfig");
    std::fs::write(&global, "").unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "assistant_web::new_project_tests::new_project_identity_write_failure_child", "--nocapture", "--test-threads=1"])
        .env("INTCAD_IDENTITY_WRITE_CHILD", "1")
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
        "the isolated identity-write test failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "the isolated identity-write test did not run:\n{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn new_project_identity_write_failure_child() {
    if std::env::var_os("INTCAD_IDENTITY_WRITE_CHILD").is_none() {
        return;
    }
    for language in ["en", "zh"] {
        let (summary, next, check, not_saved) = if language == "zh" {
            (
                "此操作可能只完成了一部分。",
                "请选择“检查”查看已写入的内容，然后再重试。",
                "检查",
                "姓名和邮箱未保存。请检查表单，然后选择“保存姓名和邮箱”。",
            )
        } else {
            (
                "This may have been only partly done.",
                "Choose “Check again” to see what was written before trying again.",
                "Check again",
                "Your name and email were not saved. Review the form, then choose “Save name and email”.",
            )
        };
        let mut host = Host::new();
        host.app.preferences.language = language.into();
        let root = host.project(&format!("IdentityWrite{}", if language == "zh" { "Zh" } else { "En" }));
        assert!(git(&root, &["init", "-q", "-b", "main", "."]).status.success());
        assert!(git(&root, &["add", "--all"]).status.success());
        assert!(
            git(&root, &["-c", "user.name=Temp", "-c", "user.email=temp@example.invalid", "commit", "-qm", "baseline"]).status.success()
        );
        let head = git_text(&root, &["rev-parse", "HEAD"]);
        let mut baseline = ui::new_project_baseline::Baseline::new(&root);
        assert!(baseline.needs_identity, "{language}: the empty global configuration leaves no identity");
        assert!(!baseline.has_work(), "{language}: the baseline already exists");
        baseline.name = "Local Person".into();
        baseline.email = "local@example.invalid".into();
        assert!(baseline.ready());
        std::fs::write(root.join(".git").join("config.lock"), b"blocked\n").unwrap();
        host.app.new_project_baseline = Some(baseline);

        let size = egui::vec2(1400.0, 1000.0);
        settle_dialog(&mut host, language, size);
        click_dialog(&mut host, language, size, "dialog:ok");
        let output = settle_dialog(&mut host, language, size);
        assert!(says(&output, summary), "{language}: the identity write failure is explained in plain words: {:?}", accessible_texts(&output));
        assert!(says(&output, next), "{language}: the next step is shown: {:?}", accessible_texts(&output));
        assert!(says(&output, check), "{language}: the next step names the Check again control");
        assert!(ui::scenario::handle_at("dialog:check_again").is_some(), "{language}: a write-uncertain failure offers a readback");
        no_recover(&output);
        assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(0.0), "{language}: Save is disabled while the write may have happened");
        let failed = host.app.new_project_baseline.as_ref().expect("the failed step stays open");
        assert!(failed.confirm_error.is_some(), "{language}: the failure is kept");
        assert_eq!(failed.name, "Local Person", "{language}: the typed name is kept");
        assert_eq!(failed.email, "local@example.invalid", "{language}: the typed email is kept");
        assert_eq!(failed.root, root, "{language}: the chosen folder is kept");
        assert!(!failed.ready(), "{language}: the stale form cannot be confirmed");

        let raw = check_folded_details(&mut host, language, "baseline_confirm_error", "could not lock config file");
        assert!(raw.contains("could not lock config file"), "{language}: the folded details keep Git's own text: {raw}");

        // Checking again reads the current identity: it was not saved, so the form stays and Save
        // becomes usable. Checking writes nothing.
        std::fs::remove_file(root.join(".git").join("config.lock")).unwrap();
        assert!(!git(&root, &["config", "--local", "user.name"]).status.success(), "{language}: no identity before the check");
        click_dialog(&mut host, language, size, "dialog:check_again");
        let checked = settle_dialog(&mut host, language, size);
        assert!(says(&checked, not_saved), "{language}: checking again says the identity was not saved: {:?}", accessible_texts(&checked));
        no_recover(&checked);
        assert!(host.app.new_project_baseline.is_some(), "{language}: the form stays for another try");
        assert!(host.app.new_project_baseline.as_ref().unwrap().confirm_error.is_none(), "{language}: the failure is cleared");
        assert!(ui::scenario::handle_at("dialog:ok").is_some(), "{language}: the named Save control is on screen");
        assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(1.0), "{language}: Save is usable once");
        assert!(!git(&root, &["config", "--local", "user.name"]).status.success(), "{language}: checking again wrote no identity");

        click_dialog(&mut host, language, size, "dialog:ok");
        settle_dialog(&mut host, language, size);
        assert!(host.app.new_project_baseline.is_none(), "{language}: a saved identity closes the form");
        assert_eq!(git_text(&root, &["config", "--local", "user.name"]), "Local Person", "{language}");
        assert_eq!(git_text(&root, &["config", "--local", "user.email"]), "local@example.invalid", "{language}");
        assert_eq!(git_text(&root, &["rev-parse", "HEAD"]), head, "{language}: no duplicate baseline");
    }
}

#[cfg(unix)]
fn real_git() -> PathBuf {
    for directory in std::env::split_paths(&std::env::var_os("PATH").expect("PATH is set")) {
        for name in ["git", "git.exe"] {
            let candidate = directory.join(name);
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    panic!("git is on PATH");
}

#[cfg(unix)]
#[test]
fn new_project_read_after_applied_init_is_plain_and_checks_again() {
    use std::os::unix::fs::PermissionsExt;

    let base = std::env::temp_dir().join(format!("intcad-read-after-write-{}", std::process::id()));
    let bin = base.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let marker = base.join("fail-branch-read");
    let git = bin.join("git");
    std::fs::write(
        &git,
        "#!/bin/sh\nif [ -f \"$INTCAD_FAIL_BRANCH_READ\" ]; then\n  short=0\n  symbolic=0\n  for arg in \"$@\"; do\n    [ \"$arg\" = \"--short\" ] && short=1\n    [ \"$arg\" = \"symbolic-ref\" ] && symbolic=1\n  done\n  if [ \"$short\" = 1 ] && [ \"$symbolic\" = 1 ]; then\n    echo \"injected branch read failure\" >&2\n    exit 128\n  fi\nfi\nexec \"$INTCAD_REAL_GIT\" \"$@\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "assistant_web::new_project_tests::new_project_read_after_applied_init_child", "--nocapture", "--test-threads=1"])
        .env("INTCAD_READ_AFTER_WRITE_CHILD", "1")
        .env("INTCAD_REAL_GIT", real_git())
        .env("INTCAD_FAIL_BRANCH_READ", &marker)
        .env("PATH", path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "the isolated read-after-write test failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "the isolated read-after-write test did not run:\n{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[cfg(unix)]
#[test]
fn new_project_read_after_applied_init_child() {
    if std::env::var_os("INTCAD_READ_AFTER_WRITE_CHILD").is_none() {
        return;
    }
    let marker = PathBuf::from(std::env::var_os("INTCAD_FAIL_BRANCH_READ").expect("the parent names the failure marker"));
    for language in ["en", "zh"] {
        let (summary, next, check, applied_text) = if language == "zh" {
            (
                "版本历史已创建，但无法确认。",
                "请选择“检查”以确认；不会写入其他内容。",
                "检查",
                "版本历史已就绪。",
            )
        } else {
            (
                "Version history was created, but it could not be confirmed.",
                "Choose “Check again” to confirm it. Nothing else will be written.",
                "Check again",
                "Version history is ready.",
            )
        };
        let mut host = Host::new();
        host.app.preferences.language = language.into();
        let root = host.project(&format!("ReadAfter{}", if language == "zh" { "Zh" } else { "En" }));
        let mut baseline = ui::new_project_baseline::Baseline::new(&root);
        enter_identity(&mut baseline);
        baseline.name = "Kept Person".into();
        baseline.email = "kept@example.invalid".into();
        assert!(baseline.ready());
        std::fs::write(&marker, b"fail\n").unwrap();
        host.app.new_project_baseline = Some(baseline);

        let size = egui::vec2(1400.0, 1000.0);
        settle_dialog(&mut host, language, size);
        click_dialog(&mut host, language, size, "dialog:ok");
        let output = settle_dialog(&mut host, language, size);
        assert!(says(&output, summary), "{language}: the created baseline is named, not guessed: {:?}", accessible_texts(&output));
        assert!(says(&output, next), "{language}: the next step offers the check-again path: {:?}", accessible_texts(&output));
        assert!(says(&output, check), "{language}: the next step names the Check again control");
        assert!(ui::scenario::handle_at("dialog:check_again").is_some(), "{language}: the readback action is offered");
        no_recover(&output);
        assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(0.0), "{language}: Create is disabled while the plan is unsettled");
        let failed = host.app.new_project_baseline.as_ref().expect("the failed step stays open");
        assert!(failed.confirm_error.is_some(), "{language}: the failure is kept");
        assert_eq!(failed.name, "Kept Person", "{language}: the typed identity is kept");
        assert_eq!(failed.email, "kept@example.invalid", "{language}: the typed email is kept");
        assert_eq!(failed.root, root, "{language}: the chosen folder is kept");
        assert!(root.join(".git").is_dir(), "{language}: the repository was created before the read failed");
        assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), "1", "{language}: the baseline commit was written before the read failed");
        assert_eq!(host.state()["workItemsSetupError"], Value::Null, "{language}: a written baseline does not mark the page failed");

        // The primary action cannot replay the stale plan: it is disabled and does nothing.
        click_dialog(&mut host, language, size, "dialog:ok");
        settle_dialog(&mut host, language, size);
        assert!(host.app.new_project_baseline.as_ref().unwrap().applied.is_none(), "{language}: Create did not replay a stale plan");
        assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), "1", "{language}: Create did not initialize a second time");
        assert_eq!(host.state()["workItemsSetupError"], Value::Null, "{language}: Create did not mark the page failed");

        let raw = check_folded_details(&mut host, language, "baseline_confirm_error", "detached HEAD");
        assert!(raw.contains("detached HEAD"), "{language}: the folded details keep the read's own text: {raw}");

        // A page failure that was set earlier is cleared through the existing success hand-off.
        let failure = host.app.new_project_baseline.as_ref().unwrap().confirm_error.clone().unwrap();
        ui::tickets::work_items_setup_changed(&mut host.app, Some(failure));
        assert!(host.state()["workItemsSetupError"].is_object(), "{language}: the page starts from a failure");

        std::fs::remove_file(&marker).unwrap();
        click_dialog(&mut host, language, size, "dialog:check_again");
        let checked = settle_dialog(&mut host, language, size);
        let applied = host.app.new_project_baseline.as_ref().unwrap().applied.clone().expect("checking again finds the applied baseline");
        assert!(!applied.identity_saved, "{language}: the check reports the baseline, not an identity save");
        assert_eq!(applied.branch, "main", "{language}");
        assert_eq!(applied.commit.len(), 40, "{language}: the readback names the commit");
        assert!(says(&checked, applied_text), "{language}: the dialog says version history is ready: {:?}", accessible_texts(&checked));
        no_recover(&checked);
        assert_eq!(host.state()["workItemsSetupError"], Value::Null, "{language}: checking again clears the page's setup failure");
        assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), "1", "{language}: checking again writes nothing and makes no duplicate");
    }
}

#[test]
fn new_project_check_again_finds_an_already_created_baseline_on_any_platform() {
    let mut host = Host::new();
    let root = host.project("CheckFound");
    let mut first = ui::new_project_baseline::Baseline::new(&root);
    enter_identity(&mut first);
    let pre_write_plan = first.plan.clone();
    first.confirm().unwrap();
    let head = git_text(&root, &["rev-parse", "HEAD"]);

    // The dialog state left by an applied write whose read failed: the stale plan is still on
    // screen, and only a read-only check may settle it.
    let mut stale = ui::new_project_baseline::Baseline::new(&root);
    stale.plan = pre_write_plan;
    stale.confirm_error =
        Some(PageError::incomplete("the initialization was applied, but reading its branch failed: fixture"));
    stale.confirm_state = ui::new_project_baseline::ConfirmState::AppliedUnread;
    let error = stale.confirm().unwrap_err();
    assert!(error.contains("check again"), "the stale plan is refused before another write: {error}");
    assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), "1", "the stale plan was not replayed");
    host.app.new_project_baseline = Some(stale);

    let size = egui::vec2(1400.0, 1000.0);
    let output = settle_dialog(&mut host, "en", size);
    assert!(says(&output, "Version history was created, but it could not be confirmed."));
    assert!(says(&output, "Choose “Check again” to confirm it. Nothing else will be written."));
    assert!(ui::scenario::handle_at("dialog:check_again").is_some(), "Check again is on screen");
    assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(0.0), "Create is disabled on the stale plan");
    no_recover(&output);

    // A page failure set earlier is cleared through the existing hand-off when the check finds
    // the written baseline.
    let failure = host.app.new_project_baseline.as_ref().unwrap().confirm_error.clone().unwrap();
    ui::tickets::work_items_setup_changed(&mut host.app, Some(failure));
    assert!(host.state()["workItemsSetupError"].is_object(), "the page starts from a failure");

    click_dialog(&mut host, "en", size, "dialog:check_again");
    let checked = settle_dialog(&mut host, "en", size);
    let applied = host.app.new_project_baseline.as_ref().unwrap().applied.clone().expect("the check finds the baseline");
    assert_eq!(applied.branch, "main");
    assert!(says(&checked, "Version history is ready."));
    assert_eq!(host.state()["workItemsSetupError"], Value::Null, "the check clears the page's setup failure");
    assert_eq!(git_text(&root, &["rev-parse", "HEAD"]), head, "checking again writes nothing");
}

#[test]
fn new_project_missing_git_is_reported_by_error_kind() {
    let empty = std::env::temp_dir().join(format!("intcad-no-git-{}", std::process::id()));
    std::fs::create_dir_all(&empty).unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "assistant_web::new_project_tests::new_project_missing_git_child", "--nocapture", "--test-threads=1"])
        .env("INTCAD_MISSING_GIT_CHILD", "1")
        .env("PATH", &empty)
        .env("HOME", &empty)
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
    let baseline = ui::new_project_baseline::Baseline::new(&root);
    assert!(baseline.git_missing, "the missing executable is recognised by error kind");
    assert!(baseline.plan.is_none());
    assert!(!root.join(".git").exists());

    for (language, summary, install, close) in [
        (
            "en",
            "Something went wrong and this was not completed. Nothing was changed.",
            "Git is not installed. Install Git, then choose “Close” and reopen this step to create version history.",
            "Close",
        ),
        (
            "zh",
            "出了问题，此操作未完成。没有更改任何内容。",
            "未安装 Git。请先安装 Git，然后选择“关闭”并重新打开此步骤以创建版本历史。",
            "关闭",
        ),
    ] {
        host.app.new_project_baseline = Some(ui::new_project_baseline::Baseline::new(&root));
        let output = settle_dialog(&mut host, language, egui::vec2(1400.0, 1000.0));
        assert!(says(&output, summary), "{language}: the failure is explained in plain words: {:?}", accessible_texts(&output));
        assert!(says(&output, install), "{language}: the dedicated Git install guidance is the one next step: {:?}", accessible_texts(&output));
        assert!(ui::scenario::rect_of("dialog:report:baseline_error_next").is_none(), "{language}: no second next-step sentence competes with the install guidance");
        assert!(says(&output, close), "{language}: the next step names the Close control");
        assert!(ui::scenario::handle_at("dialog:cancel").is_some(), "{language}: Close is on screen");
        no_recover(&output);
        let raw = check_folded_details(&mut host, language, "baseline_error", "could not run");
        assert!(raw.contains("git"), "{language}: the folded details keep Git's own probe text: {raw}");
        host.app.new_project_baseline = None;
    }

    // Without Git, an IntCAD project marker still makes the target root ambiguous.
    let error = intcad_project::project::create(&root, "Nested", "Nested").unwrap_err();
    assert!(error.to_string().contains("IntCAD project") || error.to_string().contains("inside another project"), "{error}");
    assert!(!root.join("Nested").exists(), "no nested project is written");
}

fn assert_preview_failure_is_plain(language: &str) {
    let (summary, next, close) = if language == "zh" {
        (
            "此项目无法用于工作项。",
            "请解决问题，然后选择“关闭”并重新打开此步骤以重新检查。",
            "关闭",
        )
    } else {
        (
            "This project cannot be used for Work Items.",
            "Fix the cause, then choose “Close” and reopen this step to check again.",
            "Close",
        )
    };
    let mut host = Host::new();
    host.app.preferences.language = language.into();
    let root = host.project("PreviewFailure");
    // A real failing probe: the project sits inside another repository, so the preview refuses.
    assert!(git(&host.root, &["init", "-q", "-b", "main"]).status.success());
    let baseline = ui::new_project_baseline::Baseline::new(&root);
    assert!(baseline.error.is_some(), "{language}: the nested repository makes the preview fail");
    assert!(baseline.plan.is_none());
    assert!(!baseline.git_missing);
    assert!(!baseline.ready(), "{language}: Create is disabled without a baseline plan");
    host.app.new_project_baseline = Some(baseline);

    let output = settle_dialog(&mut host, language, egui::vec2(1400.0, 1000.0));
    assert!(says(&output, summary), "{language}: the preview failure is explained in plain words: {:?}", accessible_texts(&output));
    assert!(says(&output, next), "{language}: the next step tells the person what to do in this dialog: {:?}", accessible_texts(&output));
    assert!(says(&output, close), "{language}: the next step names the Close control the dialog offers");
    assert!(ui::scenario::handle_at("dialog:cancel").is_some(), "{language}: Close is on screen");
    no_recover(&output);
    assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(0.0), "{language}: Create stays disabled when the preview fails");

    let raw = check_folded_details(&mut host, language, "baseline_error", "inside another Git repository");
    assert!(raw.contains("inside another Git repository"), "{language}: the folded details keep the original reason: {raw}");
}

#[test]
fn new_project_preview_failure_is_plain_in_english_and_chinese() {
    for language in ["en", "zh"] {
        assert_preview_failure_is_plain(language);
    }
}

fn assert_failed_init_is_plain_and_retries(language: &str) {
    let (summary, next, check, not_found, action) = if language == "zh" {
        (
            "另一个程序正在使用此项目。没有丢失任何内容。",
            "请选择“检查”查看已写入的内容，然后再重试。",
            "检查",
            "尚未创建版本历史。请查看当前预览，然后选择“创建仓库和基线”。",
            "创建仓库和基线",
        )
    } else {
        (
            "Another program is using this project. Nothing was lost.",
            "Choose “Check again” to see what was written before trying again.",
            "Check again",
            "No version history was created. Review the current preview, then choose “Create repository and baseline”.",
            "Create repository and baseline",
        )
    };
    let mut host = Host::new();
    host.app.preferences.language = language.into();
    let root = host.project("FailedInit");
    assert!(git(&root, &["init", "-q", "-b", "main"]).status.success());
    std::fs::write(root.join(".git").join("intcad-work-items"), b"blocked").unwrap();
    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    enter_identity(&mut baseline);
    baseline.name = "Kept Person".into();
    baseline.email = "kept@example.invalid".into();
    assert!(baseline.ready(), "{language}: the preview is ready before the write");
    host.app.new_project_baseline = Some(baseline);

    let size = egui::vec2(1400.0, 1000.0);
    settle_dialog(&mut host, language, size);
    click_dialog(&mut host, language, size, "dialog:ok");
    let output = settle_dialog(&mut host, language, size);
    assert!(says(&output, summary), "{language}: the failed write is explained in plain words: {:?}", accessible_texts(&output));
    assert!(says(&output, next), "{language}: the next step is shown: {:?}", accessible_texts(&output));
    assert!(says(&output, check), "{language}: the next step names the Check again control");
    assert!(ui::scenario::handle_at("dialog:check_again").is_some(), "{language}: Check again is on screen");
    no_recover(&output);
    assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(0.0), "{language}: Create is disabled while a write may have happened");
    let failed = host.app.new_project_baseline.as_ref().expect("the failed step stays open");
    assert!(failed.confirm_error.is_some(), "{language}: the failure is kept");
    assert_eq!(failed.name, "Kept Person", "{language}: the typed identity is kept");
    assert_eq!(failed.email, "kept@example.invalid", "{language}: the typed email is kept");
    assert_eq!(failed.root, root, "{language}: the chosen folder is kept");
    assert_eq!(host.state()["workItemsSetupError"]["situation"], "busy", "{language}: the page keeps the failure");

    // The primary action cannot replay the stale plan: it is disabled and writes nothing.
    click_dialog(&mut host, language, size, "dialog:ok");
    settle_dialog(&mut host, language, size);
    assert!(host.app.new_project_baseline.as_ref().unwrap().applied.is_none(), "{language}: Create did not apply a stale plan");
    assert!(!git(&root, &["rev-parse", "--verify", "HEAD"]).status.success(), "{language}: Create did not write a baseline");
    assert_eq!(host.state()["workItemsSetupError"]["situation"], "busy", "{language}: Create did not mark the page unusable");

    let raw = check_folded_details(&mut host, language, "baseline_confirm_error", "is not a directory");
    assert!(raw.contains("intcad-work-items") || raw.contains("lock"), "{language}: the folded details keep the original reason: {raw}");

    // Fixing the cause and checking again reports that nothing was written, keeps a fresh preview
    // and makes Create usable once; checking itself writes nothing.
    std::fs::remove_file(root.join(".git").join("intcad-work-items")).unwrap();
    let status_before = git(&root, &["status", "--porcelain", "--untracked-files=all"]).stdout;
    click_dialog(&mut host, language, size, "dialog:check_again");
    let checked = settle_dialog(&mut host, language, size);
    assert!(says(&checked, not_found), "{language}: checking again says nothing was written: {:?}", accessible_texts(&checked));
    assert!(says(&checked, action), "{language}: the result names the Create control");
    assert!(ui::scenario::handle_at("dialog:ok").is_some(), "{language}: the named Create control is on screen");
    no_recover(&checked);
    assert!(host.app.new_project_baseline.as_ref().unwrap().confirm_error.is_none(), "{language}: the failure is cleared");
    assert_eq!(host.state()["workItemsSetupError"], Value::Null, "{language}: the page's setup failure is cleared");
    assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(1.0), "{language}: Create is usable once");
    assert!(!git(&root, &["rev-parse", "--verify", "HEAD"]).status.success(), "{language}: checking again created no baseline");
    assert_eq!(git(&root, &["status", "--porcelain", "--untracked-files=all"]).stdout, status_before, "{language}: checking again changed no files");

    click_dialog(&mut host, language, size, "dialog:ok");
    settle_dialog(&mut host, language, size);
    let applied = host.app.new_project_baseline.as_ref().unwrap().applied.clone().expect("the retry applies the baseline");
    assert_eq!(applied.branch, "main", "{language}");
    assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), "1", "{language}: one baseline commit, no duplicate");
}

#[test]
fn new_project_failed_init_is_plain_and_retries_once_in_english_and_chinese() {
    for language in ["en", "zh"] {
        assert_failed_init_is_plain_and_retries(language);
    }
}

fn assert_check_again_unreadable(language: &str) {
    let (still, not_found, check, action) = if language == "zh" {
        (
            "仍然无法检查。请解决问题后再次选择“检查”。",
            "尚未创建版本历史。请查看当前预览，然后选择“创建仓库和基线”。",
            "检查",
            "创建仓库和基线",
        )
    } else {
        (
            "It still could not be checked. Choose “Check again” after fixing the cause.",
            "No version history was created. Review the current preview, then choose “Create repository and baseline”.",
            "Check again",
            "Create repository and baseline",
        )
    };
    let mut host = Host::new();
    host.app.preferences.language = language.into();
    let root = host.project("UnreadableCheck");
    assert!(git(&root, &["init", "-q", "-b", "main"]).status.success());
    std::fs::write(root.join(".git").join("intcad-work-items"), b"blocked").unwrap();
    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    enter_identity(&mut baseline);
    host.app.new_project_baseline = Some(baseline);
    let size = egui::vec2(1400.0, 1000.0);
    settle_dialog(&mut host, language, size);
    click_dialog(&mut host, language, size, "dialog:ok");
    settle_dialog(&mut host, language, size);
    assert_eq!(host.state()["workItemsSetupError"]["situation"], "busy", "{language}: the page keeps the failure");

    // Make the next read fail too: the project folder disappears from under the dialog.
    let away = host.root.join("projects").join(format!("UnreadableCheckAway{}", if language == "zh" { "Zh" } else { "En" }));
    std::fs::rename(&root, &away).unwrap();
    let status_before = git(&away, &["status", "--porcelain", "--untracked-files=all"]).stdout;
    click_dialog(&mut host, language, size, "dialog:check_again");
    let output = settle_dialog(&mut host, language, size);
    assert!(says(&output, still), "{language}: a still-unreadable check says so: {:?}", accessible_texts(&output));
    assert!(says(&output, check), "{language}: the still-unreadable step names Check again");
    assert!(ui::scenario::handle_at("dialog:check_again").is_some(), "{language}: Check again stays offered");
    no_recover(&output);
    assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(0.0), "{language}: Create stays disabled while unchecked");
    assert_eq!(host.state()["workItemsSetupError"]["situation"], "busy", "{language}: the page keeps the failure");
    assert!(!git(&away, &["rev-parse", "--verify", "HEAD"]).status.success(), "{language}: the unreadable check wrote no baseline");
    assert_eq!(git(&away, &["status", "--porcelain", "--untracked-files=all"]).stdout, status_before, "{language}: the unreadable check changed no files");

    // The cause goes away and a deliberate retry reports the fresh outcome.
    std::fs::rename(&away, &root).unwrap();
    click_dialog(&mut host, language, size, "dialog:check_again");
    let checked = settle_dialog(&mut host, language, size);
    assert!(says(&checked, not_found), "{language}: the next check reports no version history was created: {:?}", accessible_texts(&checked));
    assert!(says(&checked, action), "{language}: the result names the Create control");
    assert!(ui::scenario::handle_at("dialog:ok").is_some(), "{language}: the named Create control is on screen");
    no_recover(&checked);
    assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(1.0), "{language}: Create is usable once");
    assert_eq!(host.state()["workItemsSetupError"], Value::Null, "{language}: the page's setup failure is cleared");
    assert_eq!(git(&root, &["status", "--porcelain", "--untracked-files=all"]).stdout, status_before, "{language}: checking again changed no files");
}

#[test]
fn new_project_check_again_reports_still_unreadable_and_recovers_in_english_and_chinese() {
    for language in ["en", "zh"] {
        assert_check_again_unreadable(language);
    }
}

#[test]
fn new_project_failure_controls_work_from_the_keyboard_only() {
    let language = "en";
    let details = ui::i18n::tr("ui.work_items_technical_details");
    let mut host = Host::new();
    host.app.preferences.language = language.into();
    let root = host.project("KeyboardOnly");
    assert!(git(&root, &["init", "-q", "-b", "main"]).status.success());
    std::fs::write(root.join(".git").join("intcad-work-items"), b"blocked").unwrap();
    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    enter_identity(&mut baseline);
    host.app.new_project_baseline = Some(baseline);
    let size = egui::vec2(1400.0, 1000.0);
    settle_dialog(&mut host, language, size);
    click_dialog(&mut host, language, size, "dialog:ok");
    settle_dialog(&mut host, language, size);

    // Tab to the details disclosure and open it with Enter.
    tab_until(&mut host, language, size, details);
    activate(&mut host, language, size);
    let opened = settle_dialog(&mut host, language, size);
    assert!(ui::scenario::rect_of("dialog:details_text:baseline_confirm_error").is_some(), "Enter opens the technical details");
    assert!(text_saying(&opened, "is not a directory").is_some(), "the opened details show the raw text");

    // Tab to Copy and put the raw text on the clipboard with Enter.
    tab_until(&mut host, language, size, "Copy");
    let copied = activate(&mut host, language, size);
    let raw = text_saying(&opened, "is not a directory").unwrap();
    assert_eq!(copied_text(&copied).as_deref(), Some(raw.as_str()), "Enter on Copy copies the raw text");

    // Fix the cause, then Tab to Check again and read the real outcome with Enter.
    std::fs::remove_file(root.join(".git").join("intcad-work-items")).unwrap();
    tab_until(&mut host, language, size, "Check again");
    activate(&mut host, language, size);
    let checked = settle_dialog(&mut host, language, size);
    assert!(
        says(&checked, "No version history was created. Review the current preview, then choose “Create repository and baseline”."),
        "Enter on Check again reports the readback: {:?}",
        accessible_texts(&checked)
    );
    assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(1.0), "Create is usable after the keyboard readback");
}

struct ExpectedRow {
    summaries: &'static [&'static str],
    next: &'static str,
    next_key: &'static str,
    buttons: &'static [(&'static str, bool)],
    disabled_quoted: &'static [&'static str],
}

const NEXT_KEYS: [&str; 4] = ["baseline_error_next", "baseline_install", "baseline_confirm_error_next", "baseline_check_result"];

fn state_fixture(host: &mut Host, language: &str, index: usize) -> ui::new_project_baseline::Baseline {
    use ui::new_project_baseline::{Baseline, CheckOutcome, ConfirmState};
    let suffix = if language == "zh" { "Zh" } else { "En" };
    let root = host.project(&format!("State{index}{suffix}"));
    let mut baseline = Baseline::new(&root);
    match index {
        0 => {
            baseline.plan = None;
            baseline.needs_identity = false;
            baseline.error = Some(PageError::new(Situation::ProjectUnusable, "inside another Git repository"));
        }
        1 => {
            baseline.plan = None;
            baseline.needs_identity = false;
            baseline.git_missing = true;
            baseline.error = Some(PageError::new(Situation::GitMissing, "could not run `git`"));
        }
        2 => {
            init_repository(&root);
            assert!(git(&root, &["checkout", "--detach"]).status.success());
            baseline = Baseline::new(&root);
            baseline.confirm_error = Some(PageError::refused(RefusalReason::CheckoutChanged, "technical detail"));
            baseline.confirm_state = ConfirmState::BeforeWrite;
        }
        3 => {
            baseline.needs_identity = true;
            baseline.name = "Bad\nName".into();
            baseline.email = "bad@example.invalid".into();
            let error = baseline.confirm().unwrap_err();
            baseline.confirm_error = Some(error);
        }
        4 => {
            enter_identity(&mut baseline);
            baseline.name = "Kept Person".into();
            baseline.email = "kept@example.invalid".into();
            baseline.confirm_error = Some(PageError::incomplete("technical detail"));
            baseline.confirm_state = ConfirmState::MayHaveWritten;
        }
        5 => {
            enter_identity(&mut baseline);
            baseline.name = "Kept Person".into();
            baseline.email = "kept@example.invalid".into();
            baseline.confirm_error = Some(PageError::incomplete("technical detail"));
            baseline.confirm_state = ConfirmState::AppliedUnread;
        }
        6 => {
            baseline.applied = Some(ui::new_project_baseline::Applied {
                branch: "main".into(),
                commit: "a".repeat(40),
                identity_saved: false,
            });
        }
        7 => {
            baseline.needs_identity = false;
            baseline.check_outcome = CheckOutcome::NotFoundBaseline;
        }
        8 => {
            init_repository(&root);
            baseline = Baseline::new(&root);
            baseline.identity_mode = true;
            baseline.needs_identity = true;
            baseline.name = "Local Person".into();
            baseline.email = "local@example.invalid".into();
            baseline.check_outcome = CheckOutcome::NotFoundIdentity;
        }
        9 => {
            enter_identity(&mut baseline);
            baseline.name = "Kept Person".into();
            baseline.email = "kept@example.invalid".into();
            baseline.confirm_error = Some(PageError::incomplete("technical detail"));
            baseline.confirm_state = ConfirmState::MayHaveWritten;
            baseline.check_outcome = CheckOutcome::Unreadable;
            baseline.error = Some(PageError::new(Situation::ProjectUnusable, "the project could not be read"));
        }
        10 => {
            enter_identity(&mut baseline);
            baseline.name = "Kept Person".into();
            baseline.email = "kept@example.invalid".into();
            baseline.confirm_error = Some(PageError::incomplete("technical detail"));
            baseline.confirm_state = ConfirmState::AppliedUnread;
            baseline.check_outcome = CheckOutcome::Unreadable;
            baseline.error = Some(PageError::new(Situation::ProjectUnusable, "the project could not be read"));
        }
        _ => unreachable!("state row {index}"),
    }
    baseline
}

fn assert_state_row(host: &mut Host, language: &str, index: usize, expected: &ExpectedRow, primary: &str) {
    let size = egui::vec2(1400.0, 1000.0);
    let output = settle_dialog(host, language, size);
    let texts = accessible_texts(&output);
    for summary in expected.summaries {
        assert!(says(&output, summary), "row {index} ({language}): the summary {summary:?} is visible: {texts:?}");
    }
    let shown_nexts: Vec<&str> = NEXT_KEYS
        .iter()
        .copied()
        .filter(|key| ui::scenario::rect_of(&format!("dialog:report:{key}")).is_some())
        .collect();
    if expected.next_key.is_empty() {
        assert!(shown_nexts.is_empty(), "row {index} ({language}): no next-step sentence is shown, got {shown_nexts:?}");
    } else {
        assert_eq!(shown_nexts, vec![expected.next_key], "row {index} ({language}): exactly one next-step sentence is shown");
        let next = expected.next;
        assert!(says(&output, next), "row {index} ({language}): the next step is {next:?}: {texts:?}");
    }
    for (label, enabled) in expected.buttons {
        assert_eq!(
            button_enabled(&output, label),
            Some(*enabled),
            "row {index} ({language}): button {label:?} exists and enabled={enabled}: {texts:?}"
        );
    }
    for label in quoted_labels(expected.next) {
        let wanted = !expected.disabled_quoted.contains(&label);
        assert_eq!(
            button_enabled(&output, label),
            Some(wanted),
            "row {index} ({language}): the quoted control {label:?} exists with enabled={wanted}"
        );
    }
    no_recover(&output);
    let mut sentences: Vec<&str> = expected.summaries.to_vec();
    if !expected.next.is_empty() {
        sentences.push(expected.next);
    }
    no_technical_terms(&output, &sentences);
    assert!(text_saying(&output, "technical detail").is_none(), "row {index} ({language}): raw text stays folded");

    if index == 3 {
        // The text says to correct the fields first; after that the named primary must work.
        host.app.new_project_baseline.as_mut().expect("the invalid-identity state stays open").name = "Good Name".into();
        let corrected = settle_dialog(host, language, size);
        assert_eq!(button_enabled(&corrected, primary), Some(true), "row 3 ({language}): correcting enables {primary:?}");
        click_dialog(host, language, size, "dialog:ok");
        settle_dialog(host, language, size);
        assert!(
            host.app.new_project_baseline.as_ref().and_then(|baseline| baseline.applied.as_ref()).is_some(),
            "row 3 ({language}): the corrected primary applies the preview"
        );
    }
}

#[test]
fn new_project_failure_state_table_names_only_controls_the_dialog_shows() {
    const CLOSE_EN: &str = "Close";
    const CLOSE_ZH: &str = "关闭";
    const LATER_EN: &str = "Not now";
    const LATER_ZH: &str = "暂不创建";
    const CHECK_EN: &str = "Check again";
    const CHECK_ZH: &str = "检查";
    const CREATE_EN: &str = "Create repository and baseline";
    const CREATE_ZH: &str = "创建仓库和基线";
    const SAVE_EN: &str = "Save name and email";
    const SAVE_ZH: &str = "保存姓名和邮箱";

    let en = [
        ExpectedRow {
            summaries: &["This project cannot be used for Work Items."],
            next: "Fix the cause, then choose “Close” and reopen this step to check again.",
            next_key: "baseline_error_next",
            buttons: &[(CLOSE_EN, true)],
            disabled_quoted: &[],
        },
        ExpectedRow {
            summaries: &["Git is not installed or is too old for Work Items."],
            next: "Git is not installed. Install Git, then choose “Close” and reopen this step to create version history.",
            next_key: "baseline_install",
            buttons: &[(CLOSE_EN, true)],
            disabled_quoted: &[],
        },
        ExpectedRow {
            summaries: &["The project changed since you looked."],
            next: "Fix the cause, then choose “Not now” and reopen this step to try again.",
            next_key: "baseline_confirm_error_next",
            buttons: &[(CREATE_EN, false), (LATER_EN, true)],
            disabled_quoted: &[],
        },
        ExpectedRow {
            summaries: &["Some information is missing or not valid."],
            next: "Correct the name or email, then choose “Create repository and baseline” again.",
            next_key: "baseline_confirm_error_next",
            buttons: &[(CREATE_EN, false), (LATER_EN, true)],
            disabled_quoted: &[CREATE_EN],
        },
        ExpectedRow {
            summaries: &["This may have been only partly done."],
            next: "Choose “Check again” to see what was written before trying again.",
            next_key: "baseline_confirm_error_next",
            buttons: &[(CHECK_EN, true), (CREATE_EN, false), (LATER_EN, true)],
            disabled_quoted: &[],
        },
        ExpectedRow {
            summaries: &["Version history was created, but it could not be confirmed."],
            next: "Choose “Check again” to confirm it. Nothing else will be written.",
            next_key: "baseline_confirm_error_next",
            buttons: &[(CHECK_EN, true), (CREATE_EN, false), (LATER_EN, true)],
            disabled_quoted: &[],
        },
        ExpectedRow {
            summaries: &["Version history is ready."],
            next: "",
            next_key: "",
            buttons: &[(CLOSE_EN, true)],
            disabled_quoted: &[],
        },
        ExpectedRow {
            summaries: &[],
            next: "No version history was created. Review the current preview, then choose “Create repository and baseline”.",
            next_key: "baseline_check_result",
            buttons: &[(CREATE_EN, true), (LATER_EN, true)],
            disabled_quoted: &[],
        },
        ExpectedRow {
            summaries: &[],
            next: "Your name and email were not saved. Review the form, then choose “Save name and email”.",
            next_key: "baseline_check_result",
            buttons: &[(SAVE_EN, true), (LATER_EN, true)],
            disabled_quoted: &[],
        },
        ExpectedRow {
            summaries: &["This may have been only partly done.", "This project cannot be used for Work Items."],
            next: "It still could not be checked. Choose “Check again” after fixing the cause.",
            next_key: "baseline_confirm_error_next",
            buttons: &[(CHECK_EN, true), (CREATE_EN, false), (LATER_EN, true)],
            disabled_quoted: &[],
        },
        ExpectedRow {
            summaries: &["Version history was created, but it could not be confirmed.", "This project cannot be used for Work Items."],
            next: "It still could not be checked. Choose “Check again” after fixing the cause.",
            next_key: "baseline_confirm_error_next",
            buttons: &[(CHECK_EN, true), (CREATE_EN, false), (LATER_EN, true)],
            disabled_quoted: &[],
        },
    ];
    let zh = [
        ExpectedRow {
            summaries: &["此项目无法用于工作项。"],
            next: "请解决问题，然后选择“关闭”并重新打开此步骤以重新检查。",
            next_key: "baseline_error_next",
            buttons: &[(CLOSE_ZH, true)],
            disabled_quoted: &[],
        },
        ExpectedRow {
            summaries: &["未安装 Git，或 Git 版本过旧，无法使用工作项。"],
            next: "未安装 Git。请先安装 Git，然后选择“关闭”并重新打开此步骤以创建版本历史。",
            next_key: "baseline_install",
            buttons: &[(CLOSE_ZH, true)],
            disabled_quoted: &[],
        },
        ExpectedRow {
            summaries: &["自你上次查看后项目已变化。"],
            next: "请解决问题，然后选择“暂不创建”并重新打开此步骤以重试。",
            next_key: "baseline_confirm_error_next",
            buttons: &[(CREATE_ZH, false), (LATER_ZH, true)],
            disabled_quoted: &[],
        },
        ExpectedRow {
            summaries: &["部分信息缺失或无效。"],
            next: "请修正姓名或邮箱，然后再次选择“创建仓库和基线”。",
            next_key: "baseline_confirm_error_next",
            buttons: &[(CREATE_ZH, false), (LATER_ZH, true)],
            disabled_quoted: &[CREATE_ZH],
        },
        ExpectedRow {
            summaries: &["此操作可能只完成了一部分。"],
            next: "请选择“检查”查看已写入的内容，然后再重试。",
            next_key: "baseline_confirm_error_next",
            buttons: &[(CHECK_ZH, true), (CREATE_ZH, false), (LATER_ZH, true)],
            disabled_quoted: &[],
        },
        ExpectedRow {
            summaries: &["版本历史已创建，但无法确认。"],
            next: "请选择“检查”以确认；不会写入其他内容。",
            next_key: "baseline_confirm_error_next",
            buttons: &[(CHECK_ZH, true), (CREATE_ZH, false), (LATER_ZH, true)],
            disabled_quoted: &[],
        },
        ExpectedRow {
            summaries: &["版本历史已就绪。"],
            next: "",
            next_key: "",
            buttons: &[(CLOSE_ZH, true)],
            disabled_quoted: &[],
        },
        ExpectedRow {
            summaries: &[],
            next: "尚未创建版本历史。请查看当前预览，然后选择“创建仓库和基线”。",
            next_key: "baseline_check_result",
            buttons: &[(CREATE_ZH, true), (LATER_ZH, true)],
            disabled_quoted: &[],
        },
        ExpectedRow {
            summaries: &[],
            next: "姓名和邮箱未保存。请检查表单，然后选择“保存姓名和邮箱”。",
            next_key: "baseline_check_result",
            buttons: &[(SAVE_ZH, true), (LATER_ZH, true)],
            disabled_quoted: &[],
        },
        ExpectedRow {
            summaries: &["此操作可能只完成了一部分。", "此项目无法用于工作项。"],
            next: "仍然无法检查。请解决问题后再次选择“检查”。",
            next_key: "baseline_confirm_error_next",
            buttons: &[(CHECK_ZH, true), (CREATE_ZH, false), (LATER_ZH, true)],
            disabled_quoted: &[],
        },
        ExpectedRow {
            summaries: &["版本历史已创建，但无法确认。", "此项目无法用于工作项。"],
            next: "仍然无法检查。请解决问题后再次选择“检查”。",
            next_key: "baseline_confirm_error_next",
            buttons: &[(CHECK_ZH, true), (CREATE_ZH, false), (LATER_ZH, true)],
            disabled_quoted: &[],
        },
    ];
    for (language, rows, primary) in [("en", &en[..], CREATE_EN), ("zh", &zh[..], CREATE_ZH)] {
        for (index, expected) in rows.iter().enumerate() {
            let mut host = Host::new();
            host.app.preferences.language = language.into();
            host.app.new_project_baseline = Some(state_fixture(&mut host, language, index));
            assert_state_row(&mut host, language, index, expected, primary);
        }
    }
}

#[test]
fn baseline_dialog_at_1024x720_keeps_long_technical_details_scrollable() {
    let mut host = Host::new();
    let root = host.project("LongDetails");
    let long = format!(
        "{}{}",
        "The baseline could not be read because the project changed on disk.\n".repeat(40),
        "a final line of technical detail\n".repeat(20)
    );
    assert!(long.chars().count() >= 2_000, "the fixture is long enough: {}", long.chars().count());
    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    enter_identity(&mut baseline);
    baseline.confirm_error = Some(PageError::incomplete(long));
    baseline.confirm_state = ui::new_project_baseline::ConfirmState::AppliedUnread;
    host.app.new_project_baseline = Some(baseline);

    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 720.0));
    host.dialog_frame("en", screen.size(), Vec::new());
    host.dialog_frame("en", screen.size(), Vec::new());
    let shown = accessible_texts(&host.dialog_frame("en", screen.size(), Vec::new()));
    assert!(shown.iter().any(|text| text == "Version history was created, but it could not be confirmed."), "{shown:?}");
    assert!(shown.iter().any(|text| text == "Choose “Check again” to confirm it. Nothing else will be written."), "{shown:?}");
    assert!(shown.iter().any(|text| text == "Check again"), "the next step names the Check again button: {shown:?}");
    assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(0.0), "Create is disabled while the result is unconfirmed");
    for (name, rect) in [
        ("window", ui::scenario::rect_of("dialog:window")),
        ("failure text", ui::scenario::rect_of("dialog:report:baseline_confirm_error")),
        ("next step", ui::scenario::rect_of("dialog:report:baseline_confirm_error_next")),
    ] {
        let rect = rect.unwrap_or_else(|| panic!("{name} has no rect"));
        assert!(screen.contains_rect(rect), "{name} must be visible at 1024x720: {rect:?} in {screen:?}");
    }
    for handle in ["dialog:ok", "dialog:cancel", "dialog:check_again", "dialog:details:baseline_confirm_error"] {
        let at = ui::scenario::handle_at(handle).unwrap_or_else(|| panic!("{handle} has no visible handle"));
        assert!(screen.contains(at), "{handle} must be clickable at 1024x720: {at:?}");
    }

    click_dialog(&mut host, "en", screen.size(), "dialog:details:baseline_confirm_error");
    settle_dialog(&mut host, "en", screen.size());
    let viewport = ui::scenario::rect_of("dialog:details:baseline_confirm_error:viewport").expect("the details scroll area is laid out");
    assert!(screen.contains_rect(viewport), "the details viewport fits the 1024x720 screen: {viewport:?}");
    let content = ui::scenario::count_of("dialog:details:baseline_confirm_error:content_height").expect("the details content is measured");
    assert!(content > f64::from(viewport.height()), "the long raw text scrolls inside its bounded area: {content} in {viewport:?}");
    for handle in ["dialog:ok", "dialog:cancel", "dialog:check_again", "dialog:details:baseline_confirm_error"] {
        let at = ui::scenario::handle_at(handle).unwrap_or_else(|| panic!("{handle} has no handle with the details open"));
        assert!(screen.contains(at), "{handle} stays clickable at 1024x720: {at:?}");
    }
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
