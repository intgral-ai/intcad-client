//! T1: New Project makes the project files, saves the design, previews the Work Items baseline and
//! applies it only on confirmation. Real Git; a headless native owner.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use intcad_entitlement::Refusal;
use intcad_project::work_items::{CreateDraft, WorkItems};
use serde_json::{Value, json};
use solidcraft_engine::Session;
use solidcraft_ui_egui::{self as ui, account::{AccountPort, AccountView, DeleteAccountGuide, DeviceCode, OwnModelView}};

/// A signed-in account for the Tickets-opened form's writer rule.
struct Account;
impl AccountPort for Account {
    fn view(&self) -> AccountView {
        AccountView { signed_in: true, account_label: Some("alice".into()), ..AccountView::signed_out() }
    }
    fn refresh_status(&mut self) -> Result<AccountView, Refusal> { Ok(self.view()) }
    fn delete_account_guide(&self) -> DeleteAccountGuide { DeleteAccountGuide { help_url: "", steps: &[] } }
    fn own_model_view(&self) -> Option<OwnModelView> { None }
    fn begin_device_code(&self) -> Result<DeviceCode, Refusal> { unreachable!() }
    fn sign_in(&mut self) -> Result<(), Refusal> { unreachable!() }
    fn sign_out(&mut self) -> Result<(), Refusal> { unreachable!() }
    fn switch_account(&mut self) -> Result<(), Refusal> { unreachable!() }
    fn take_lifecycle_event(&mut self) -> Option<ui::account::LifecycleEvent> { None }
}

fn signed_in(host: &mut Host) {
    host.app.account = ui::account::State::with_port(Box::new(Account));
    ui::tickets::set_host(&mut host.app, true);
    ui::tickets::pass_host(&mut host.app);
}

use super::test_support::Temp;

struct Host {
    app: ui::SolveApp,
    root: PathBuf,
    ctx: egui::Context,
    time: f64,
    // Fields drop in declaration order; the owned folder goes last.
    #[allow(dead_code)] // owned for its Drop, never otherwise read
    root_owner: Temp,
}

impl Host {
    fn new() -> Self {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root_owner = Temp::new(&format!(
            "new-project-host-{}",
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let root = root_owner.to_path_buf();
        let mut app = ui::SolveApp::new(Session::default(), Default::default());
        app.preferences.unreleased_features = true;
        let ctx = egui::Context::default();
        ui::fonts::setup_bundled_fonts(&ctx);
        // Read what the dialog says through the same accessibility tree a screen reader gets:
        // the plain words must be there, and the folded technical text must not.
        ctx.enable_accesskit();
        ctx.memory_mut(|memory| memory.options.screen_reader = true);
        Self { app, root, ctx, time: 0.0, root_owner }
    }

    fn project(&mut self, name: &str) -> PathBuf {
        let parent = self.root.join("projects");
        std::fs::create_dir_all(&parent).unwrap();
        PathBuf::from(ui::new_project::create_project(&mut self.app, name, &parent.to_string_lossy()).unwrap())
    }

    fn reopen(design: &Path) -> Self {
        let mut host = Self::new();
        let document = solidcraft_engine::io::read_design(&std::fs::read(design).unwrap()).unwrap();
        let mut session = Session::new(document);
        session.path = Some(design.to_string_lossy().into_owned());
        session.mark_saved();
        host.app = ui::SolveApp::new(session, Default::default());
        host.app.home.open = false;
        host.app.preferences.part_tickets = true;
        host.app.preferences.unreleased_features = true;
        ui::tickets::set_host(&mut host.app, true);
        host
    }

    fn state(&mut self) -> Value {
        serde_json::from_str(&ui::tickets::page_state(&mut self.app)).unwrap()
    }

    fn open_tickets_form(&mut self, kind: &str) {
        crate::assistant_ticket_writes_tests::sign_in_fixture(&mut self.app);
        let activation = self.state()["ticketActivation"].clone();
        ui::tickets::receive(&mut self.app, &self.ctx, &json!({"type":kind,"activation":activation}).to_string()).unwrap();
    }

    /// Draw the real desktop content, so a window's own action dispatch runs.
    fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        self.frame_at(egui::vec2(1400.0, 1000.0), events)
    }

    fn frame_at(&mut self, size: egui::Vec2, events: Vec<egui::Event>) -> egui::FullOutput {
        self.time += 1.0 / 60.0;
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            time: Some(self.time),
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
        self.time += 1.0 / 60.0;
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            time: Some(self.time),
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

/// Whether the accessibility tree shows a button with this exact label, and whether it is enabled.
fn button_enabled(output: &egui::FullOutput, label: &str) -> Option<bool> {
    let tree = output.platform_output.accesskit_update.as_ref()?;
    tree.nodes
        .iter()
        .rev()
        .find(|(_, node)| node.role() == egui::accesskit::Role::Button && node.label() == Some(label))
        .map(|(_, node)| !node.is_disabled())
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

fn edit_identity_field(host: &mut Host, language: &str, size: egui::Vec2, label: &str, text: &str) {
    settle_dialog(host, language, size);
    click_dialog(host, language, size, &format!("dialog:{label}"));
    host.dialog_frame(language, size, vec![key_event(egui::Key::A, egui::Modifiers::COMMAND)]);
    host.dialog_frame(language, size, vec![key_event(egui::Key::Backspace, egui::Modifiers::NONE)]);
    if !text.is_empty() {
        host.dialog_frame(language, size, vec![egui::Event::Text(text.to_owned())]);
    }
    settle_dialog(host, language, size);
}

/// Git words a plain New Project window never shows outside its folded Technical details.
fn forbidden_visible_word(text: &str) -> Option<&'static str> {
    let lowercase = text.to_ascii_lowercase();
    for word in ["repository", "branch", "checkout", "head"] {
        if lowercase.split(|c: char| !c.is_ascii_alphanumeric()).any(|part| part == word) {
            return Some(word);
        }
    }
    for word in ["仓库", "分支", "检出"] {
        if text.contains(word) {
            return Some(word);
        }
    }
    text.contains("HEAD").then_some("HEAD")
}

/// The plan rows that are on screen state their visible summary: what happens to the folder and
/// what the first version holds. The helper runs for every step, so a reworded row cannot pass
/// unnoticed because one test only asserted the step under it.
fn assert_plan_rows(host: &Host, language: &str, output: &egui::FullOutput) {
    let Some(baseline) = host.app.new_project_baseline.as_ref() else { return };
    let Some(plan) = baseline.plan.as_ref() else { return };
    if baseline.identity_mode
        || baseline.confirm_state != ui::new_project_baseline::ConfirmState::None
        || baseline.applied.is_some()
    {
        return;
    }
    let root = plan.root.display().to_string();
    let (history_label, history, first) = match (language, plan.create_repository, plan.project_files_commit(), plan.create_baseline) {
        ("zh", true, _, _) => (
            "版本历史",
            format!("将在 {root} 为此项目开始版本历史"),
            "将下列文件保存为初始版本".to_owned(),
        ),
        ("zh", false, true, _) => (
            "版本历史",
            "此项目的版本历史已存在".to_owned(),
            "将下列项目文件保存为新版本".to_owned(),
        ),
        ("zh", false, false, true) => (
            "版本历史",
            "此项目的版本历史已存在".to_owned(),
            "将下列文件保存为初始版本".to_owned(),
        ),
        ("zh", false, false, false) => (
            "版本历史",
            "此项目的版本历史已存在".to_owned(),
            "项目已有初始版本".to_owned(),
        ),
        (_, true, _, _) => (
            "Version history",
            format!("Version history will be started for this project in {root}"),
            "Save the files below as the first version".to_owned(),
        ),
        (_, false, true, _) => (
            "Version history",
            "This project's version history is already set up".to_owned(),
            "Save the project files below as a new version".to_owned(),
        ),
        (_, false, false, true) => (
            "Version history",
            "This project's version history is already set up".to_owned(),
            "Save the files below as the first version".to_owned(),
        ),
        _ => (
            "Version history",
            "This project's version history is already set up".to_owned(),
            "The project already has a first version".to_owned(),
        ),
    };
    assert!(
        ui::scenario::rect_of(&format!("dialog:row:{history_label}")).is_some(),
        "{language}: the version-history row is laid out"
    );
    assert!(says(output, &history), "{language}: the version-history row shows {history:?}: {:?}", accessible_texts(output));
    assert!(
        ui::scenario::rect_of(&format!("dialog:row:{}", if language == "zh" { "初始基线" } else { "First baseline" })).is_some(),
        "{language}: the first-version row is laid out"
    );
    assert!(says(output, &first), "{language}: the first-version row shows {first:?}: {:?}", accessible_texts(output));
}

fn assert_dialog_step(
    host: &mut Host,
    language: &str,
    size: egui::Vec2,
    sentence: &str,
    action: Option<&str>,
) -> Option<egui::FullOutput> {
    let output = settle_dialog(host, language, size);
    let mut steps = 0;
    for key in [
        "baseline_error_next",
        "baseline_install",
        "baseline_checkout_branch_next",
        "baseline_identity_fields_next",
        "baseline_confirm_error_next",
        "baseline_check_result",
        "baseline_next",
    ] {
        steps += usize::from(ui::scenario::rect_of(&format!("dialog:report:{key}")).is_some());
    }
    assert_eq!(steps, 1, "{language}: expected one next step: {:?}", accessible_texts(&output));
    assert!(says(&output, sentence), "{language}: expected {sentence:?}: {:?}", accessible_texts(&output));
    assert_plan_rows(host, language, &output);

    let check_handles = ["dialog:check_again", "dialog:refresh_preview"];
    assert!(
        check_handles.iter().filter(|key| ui::scenario::handle_at(key).is_some()).count() <= 1,
        "{language}: the two read actions share the same button label"
    );
    let details_handles = [
        "dialog:details:baseline_error",
        "dialog:details:baseline_confirm_error",
        "dialog:details:baseline_applied",
        "dialog:details:baseline_plan",
    ];
    assert!(
        details_handles.iter().filter(|key| ui::scenario::handle_at(key).is_some()).count() <= 1,
        "{language}: more than one Technical details button"
    );
    let tree = output.platform_output.accesskit_update.as_ref().unwrap();
    let mut labels = BTreeSet::new();
    for (_, node) in &tree.nodes {
        if node.role() == egui::accesskit::Role::Button
            && let Some(label) = node.label().filter(|label| !matches!(*label, "Close" | "关闭"))
        {
            assert!(labels.insert(label), "{language}: redundant button {label:?}");
        }
    }
    // The title-bar close control and the footer Close button perform the same action.
    let raw: Vec<_> = host.app.new_project_baseline.as_ref().unwrap().error.iter()
        .chain(host.app.new_project_baseline.as_ref().unwrap().confirm_error.iter())
        .map(|error| error.details().to_owned())
        .collect();
    let no_diagnostics = |output: &egui::FullOutput| {
        no_recover(output);
        for text in accessible_texts(output) {
            let lowercase = text.to_ascii_lowercase();
            assert!(
                [".git/", ".git\\", "refs/heads/", "symbolic-ref", "rev-parse",
                    "injected ", "could not run `git`", "could not lock config file", "filter.layout.smudge", "git config"]
                    .iter().all(|marker| !lowercase.contains(marker))
                    && !text.split(|c: char| !c.is_ascii_hexdigit()).any(|token| matches!(token.len(), 40 | 64))
                    && raw.iter().all(|details| !text.contains(details))
                    && forbidden_visible_word(&text).is_none(),
                "{language}: raw diagnostic or Git word escaped the disclosure: {text:?}"
            );
        }
    };
    no_diagnostics(&output);
    for handle in ["dialog:ok", "dialog:cancel", "dialog:close"]
        .into_iter().chain(check_handles).chain(details_handles)
    {
        if let Some(at) = ui::scenario::handle_at(handle).filter(|at| {
            egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains(*at)
        }) {
            host.dialog_frame(language, size, vec![egui::Event::PointerMoved(at)]);
            host.time += 1.0;
            no_diagnostics(&host.dialog_frame(language, size, Vec::new()));
        }
    }
    let mut named_action = None;
    for label in sentence.split('“').skip(1).filter_map(|tail| tail.split_once('”').map(|(label, _)| label)) {
        if !matches!(label, "Name" | "Email" | "姓名" | "邮箱") {
            assert_eq!(button_enabled(&output, label), Some(true), "{language}: {label:?} must be enabled");
            let handle = match label {
                "Close" | "关闭" => "dialog:cancel",
                "Check again" | "检查" => check_handles.into_iter()
                    .find(|key| ui::scenario::handle_at(key).is_some()).expect("Check again is laid out"),
                "Start version history" | "开始版本历史" | "Save name and email" | "保存姓名和邮箱" => "dialog:ok",
                _ => panic!("{language}: no action specified for {label:?}"),
            };
            assert!(named_action.replace(handle).is_none(), "{language}: one next action is expected");
        } else {
            assert!(ui::scenario::rect_of(&format!("dialog:widget:{label}")).is_some(), "{language}: field {label:?} is missing");
        }
    }
    assert_eq!(action, named_action, "{language}: exercise the action named by the step");
    action.map(|handle| {
        click_dialog(host, language, size, handle);
        settle_dialog(host, language, size)
    })
}

fn assert_close_step(host: &mut Host, language: &str, size: egui::Vec2) {
    let next = if language == "zh" { "请选择“关闭”。" } else { "Choose “Close”." };
    assert_dialog_step(host, language, size, next, Some("dialog:cancel"));
    assert!(host.app.new_project_baseline.is_none());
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
    click_dialog(host, language, size, &toggle);
    settle_dialog(host, language, size);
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
    let global_owner = Temp::new("new-project-identity");
    let global = global_owner.join("gitconfig");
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
    for bad in ["local", "local@", "@example.invalid", "a@b@c"] {
        baseline.email = bad.into();
        assert!(!baseline.ready(), "{bad:?} is not an email address");
    }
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
    store.create_as(&intcad_project::work_items::Actor::human("test").unwrap(), CreateDraft { kind: "ticket".into(), title: "Works after attach".into(), ..Default::default() }).unwrap();
}

#[test]
fn new_project_dialog_create_action_dispatches_without_engine_commands() {
    check_create_dialog(false);
    check_create_dialog(true);
}

fn check_create_dialog(internal: bool) {
    let mut host = Host::new();
    host.app.preferences.unreleased_features = internal;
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
    assert_eq!(host.app.new_project_baseline.is_some(), internal, "only internal Work Items ask for a baseline");
    assert!(!root.join(".git").exists());
}

/// Click a handle in the whole desktop content, as the person does.
fn click_window(host: &mut Host, handle: &str) -> egui::FullOutput {
    host.frame(vec![]);
    host.frame(vec![]);
    let at = ui::scenario::handle_at(handle).unwrap_or_else(|| panic!("{handle} is laid out"));
    let mut last = None;
    for event in [
        egui::Event::PointerMoved(at),
        egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() },
        egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() },
    ] {
        last = Some(host.frame(vec![event]));
    }
    host.frame(vec![]);
    last.expect("the click had frames")
}

/// The New Project window explains a refusal by type, keeps the typed name and folder, and keeps
/// the project layer's own text behind the shared Technical details control.
#[test]
fn new_project_window_refusals_explain_by_type_and_fold_raw_details() {
    for language in ["en", "zh"] {
        let words = Words(language);
        let mut host = Host::new();
        host.app.preferences.language = language.into();

        let check = |host: &mut Host, name: &str, folder: &str, beside: Option<&Path>, expected: String| {
            if let Some(design) = beside {
                ui::new_project::open_beside(&mut host.app, &design.to_string_lossy());
            } else {
                ui::new_project::open(&mut host.app);
                let dialog = host.app.new_project.as_mut().unwrap();
                dialog.name = name.into();
                dialog.folder = folder.into();
            }
            click_window(host, "dialog:ok");
            host.frame(vec![]);
            let output = host.frame(vec![]);
            let dialog = host.app.new_project.as_ref().expect("a refusal keeps the window open");
            let raw = dialog.error.clone().expect("the project layer's refusal is kept");
            assert_eq!(dialog.name, name, "{language}: the typed name is kept");
            assert_eq!(dialog.folder, folder, "{language}: the chosen folder is kept");
            assert!(says(&output, &expected), "{language}: the refusal is explained by type: {:?}", accessible_texts(&output));
            assert!(!says(&output, &raw), "{language}: the project layer's text stays folded: {:?}", accessible_texts(&output));
            assert_eq!(ui::scenario::rect_of("dialog:report:error").map(|_| 1).unwrap_or(0), 1, "{language}: one explanation");
            assert!(ui::scenario::rect_of("dialog:details_text:new_project").is_none(), "{language}: details start collapsed");
            click_window(host, "dialog:details:new_project");
            host.frame(vec![]);
            let details = host.frame(vec![]);
            assert!(says(&details, &raw), "{language}: opening details shows the raw text");
            let copy = click_window(host, "dialog:copy:new_project");
            assert_eq!(copied_text(&copy).as_deref(), Some(raw.as_str()), "{language}: Copy keeps the exact raw text");
            assert!(!raw.chars().any(|c| c.is_control()), "{language}");
            host.app.new_project = None;
        };

        // Inside another IntCAD project.
        let outer = host.project("RefusalOuter");
        let outer_folder = outer.to_string_lossy().into_owned();
        check(&mut host, "Inner", &outer_folder, None,
            words.text("ui.work_items_new_project_inside_project").to_owned());
        // The project's own root as the chosen folder: the new project folder "would be" inside it.
        check(&mut host, "AtRoot", &outer_folder, None,
            words.text("ui.work_items_new_project_inside_project").to_owned());

        // Inside another folder that keeps version history.
        let repo = host.root.join("versioned");
        std::fs::create_dir_all(&repo).unwrap();
        assert!(git(&repo, &["init", "-q", "-b", "main"]).status.success());
        check(&mut host, "Inner", &repo.to_string_lossy(), None,
            words.text("ui.work_items_new_project_inside_version_history").to_owned());
        // The version-history folder's own root as the chosen folder, likewise.
        check(&mut host, "AtRoot", &repo.to_string_lossy(), None,
            words.text("ui.work_items_new_project_inside_version_history").to_owned());

        // A folder of that name already exists.
        let parent = host.root.join("exists-parent");
        std::fs::create_dir_all(parent.join("Taken")).unwrap();
        check(&mut host, "Taken", &parent.to_string_lossy(), None,
            words.text("ui.work_items_new_project_folder_exists").to_owned());

        // A name this build cannot use.
        check(&mut host, "Bad/Name", &parent.to_string_lossy(), None,
            words.text("ui.work_items_new_project_name_separator").to_owned());

        // Beside a design that is already in a project.
        let project = host.project("RefusalBeside");
        let design = project.join("RefusalBeside.sc");
        check(&mut host, "RefusalBeside", &project.to_string_lossy(), Some(&design),
            words.text("ui.work_items_new_project_inside_project_beside").to_owned());

        // Beside a design in a subfolder of a larger versioned folder.
        let sub = repo.join("designs");
        std::fs::create_dir_all(&sub).unwrap();
        let sub_design = sub.join("Beside.sc");
        std::fs::write(&sub_design, b"design").unwrap();
        check(&mut host, "Beside", &sub.to_string_lossy(), Some(&sub_design),
            words.text("ui.work_items_new_project_inside_version_history_beside").to_owned());

        // Beside a design whose folder already holds unfinished project files.
        let unfinished = host.root.join("unfinished");
        std::fs::create_dir_all(unfinished.join(".intcad")).unwrap();
        let unfinished_design = unfinished.join("Unfinished.sc");
        std::fs::write(&unfinished_design, b"design").unwrap();
        check(&mut host, "Unfinished", &unfinished.to_string_lossy(), Some(&unfinished_design),
            words.text("ui.work_items_new_project_folder_exists_beside").to_owned());

        // Anything else: a folder whose version history cannot be inspected.
        let broken = host.root.join("broken-history");
        std::fs::create_dir_all(&broken).unwrap();
        std::fs::write(broken.join(".git"), b"not a git directory\n").unwrap();
        check(&mut host, "Broken", &broken.to_string_lossy(), None,
            words.text("ui.work_items_new_project_failed").to_owned());
    }
}

/// Every word these setup windows use has Chinese text of its own; otherwise a Chinese check
/// that reads the catalog would silently pass on the English fallback.
#[test]
fn setup_words_have_their_own_chinese_text() {
    for id in [
        "ui.work_items_new_project_inside_project",
        "ui.work_items_new_project_inside_project_beside",
        "ui.work_items_new_project_inside_version_history",
        "ui.work_items_new_project_inside_version_history_beside",
        "ui.work_items_new_project_folder_exists",
        "ui.work_items_new_project_folder_exists_beside",
        "ui.work_items_new_project_name_too_long",
        "ui.work_items_new_project_name_separator",
        "ui.work_items_new_project_name_unusable",
        "ui.work_items_new_project_failed",
        "ui.work_items_new_project_failed_beside",
        "ui.work_items_baseline_folder",
        "ui.work_items_baseline_result_line",
        "ui.work_items_baseline_result_saved",
        "ui.work_items_baseline_result_first",
        "ui.work_items_baseline_result_project_saved",
        "ui.work_items_baseline_applied",
        "ui.work_items_baseline_started_summary",
        "ui.work_items_baseline_git_absent",
        "ui.work_items_baseline_git_upgrade_cause",
        "ui.work_items_baseline_git_install_system",
        "ui.work_items_baseline_git_install_windows",
        "ui.work_items_baseline_install_link",
        "ui.work_items_baseline_git_write_refused",
        "ui.work_items_baseline_git_write_unverified",
        "ui.work_items_baseline_git_install_reopen_outcome",
        "ui.work_items_baseline_history",
        "ui.work_items_baseline_commit_label",
    ] {
        let en = ui::i18n::Locale::for_language("en").text(id);
        let zh = ui::i18n::Locale::for_language("zh").text(id);
        assert_ne!(en, id, "{id} has no English text");
        assert_ne!(zh, en, "{id} has no Chinese text; the window would show English");
    }
}

/// A project with enough baseline files that its preview scrolls at 1024×720.
fn tall_project(host: &mut Host, name: &str) -> PathBuf {
    let root = host.project(name);
    let manifest = intcad_project::project::Project::open(&root).unwrap();
    let mut designs = manifest.manifest().designs.clone();
    for index in 0..30 {
        let file = format!("extra-{index:02}.sc");
        std::fs::write(root.join(&file), b"# extra design\n").unwrap();
        designs.push(file);
    }
    let text = std::fs::read_to_string(root.join(".intcad/project.toml")).unwrap();
    let replacement = format!("designs = [{}]\n", designs.iter().map(|design| format!("\"{design}\"")).collect::<Vec<_>>().join(", "));
    let text = text.split('\n').map(|line| if line.starts_with("designs = [") { replacement.trim_end().to_owned() } else { line.to_owned() }).collect::<Vec<_>>().join("\n");
    std::fs::write(root.join(".intcad/project.toml"), text).unwrap();
    root
}

fn scroll_body(host: &mut Host, language: &str, size: egui::Vec2) {
    let window = ui::scenario::rect_of("dialog:window").expect("the window is laid out");
    let at = window.center();
    host.dialog_frame(language, size, vec![egui::Event::PointerMoved(at)]);
    for _ in 0..6 {
        host.dialog_frame(language, size, vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -240.0),
            phase: egui::TouchPhase::Move,
            modifiers: Default::default(),
        }]);
    }
    settle_dialog(host, language, size);
}

/// After a successful baseline the ready result and where it lives come first, even when the
/// preview body above was scrolled at 1024×720.
#[test]
fn an_applied_baseline_shows_its_result_first_at_1024x720() {
    for language in ["en", "zh"] {
        let words = Words(language);
        let mut host = Host::new();
        host.app.preferences.language = language.into();
        let root = tall_project(&mut host, "AppliedFirst");
        let mut baseline = ui::new_project_baseline::Baseline::new(&root);
        enter_identity(&mut baseline);
        assert!(baseline.ready());
        host.app.new_project_baseline = Some(baseline);
        let size = egui::vec2(1024.0, 720.0);
        settle_dialog(&mut host, language, size);
        let before = ui::scenario::rect_of(&format!("dialog:row:{}", words.text("ui.work_items_baseline_history"))).expect("the preview row is laid out");
        scroll_body(&mut host, language, size);
        let after = ui::scenario::rect_of(&format!("dialog:row:{}", words.text("ui.work_items_baseline_history"))).expect("the preview row is laid out");
        assert_ne!(before, after, "{language}: the preview body scrolled");

        click_dialog(&mut host, language, size, "dialog:ok");
        let output = settle_dialog(&mut host, language, size);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let ready = ui::scenario::rect_of("dialog:report:baseline_applied").expect("the result is shown first");
        assert!(screen.contains_rect(ready), "{language}: the ready result is visible at 1024x720: {ready:?}");
        assert!(says(&output, words.text("ui.work_items_baseline_applied")));
        for (id, value) in [
            ("ui.work_items_baseline_folder", root.display().to_string()),
            ("ui.work_items_baseline_result_line", "main".to_owned()),
            ("ui.work_items_baseline_result_saved", words.text("ui.work_items_baseline_result_first").to_owned()),
        ] {
            let label = words.text(id);
            let row = ui::scenario::rect_of(&format!("dialog:row:{label}"))
                .unwrap_or_else(|| panic!("{language}: {label:?} has a row"));
            assert!(screen.contains_rect(row), "{language}: {label:?} is visible at 1024x720: {row:?}");
            assert!(says(&output, &value), "{language}: {label:?} shows {value:?}: {:?}", accessible_texts(&output));
        }
        assert_close_step(&mut host, language, size);
    }
}

/// A baseline on top of existing history saves the project files as a new version: the saved
/// point says so, and its value (not only its label) is asserted.
#[test]
fn an_applied_project_files_baseline_shows_its_saved_point() {
    for language in ["en", "zh"] {
        let words = Words(language);
        let mut host = Host::new();
        host.app.preferences.language = language.into();
        let repo = host.root.join("applied-project-files");
        init_repository(&repo);
        let design = repo.join("Part.sc");
        host.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        host.app.run("file.save_as", json!({"path": design.to_string_lossy()})).unwrap();
        let root = PathBuf::from(ui::new_project::attach_project(&mut host.app, &design.to_string_lossy()).unwrap());
        let mut baseline = ui::new_project_baseline::Baseline::new(&root);
        assert!(baseline.plan.as_ref().unwrap().project_files_commit());
        enter_identity(&mut baseline);
        host.app.new_project_baseline = Some(baseline);
        let size = egui::vec2(1024.0, 720.0);
        settle_dialog(&mut host, language, size);
        click_dialog(&mut host, language, size, "dialog:ok");
        let output = settle_dialog(&mut host, language, size);
        let label = words.text("ui.work_items_baseline_result_saved");
        let row = ui::scenario::rect_of(&format!("dialog:row:{label}")).expect("the saved-point row is laid out");
        assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(row));
        assert!(says(&output, words.text("ui.work_items_baseline_result_project_saved")),
            "{language}: the saved point states the project files are saved: {:?}", accessible_texts(&output));
        assert_close_step(&mut host, language, size);
    }
}

/// The Tickets-opened form is signed out: one sign-in sentence, Close only.
#[test]
fn tickets_setup_signed_out_has_one_next_step_and_no_other_action() {
    for language in ["en", "zh"] {
        let words = Words(language);
        let mut host = Host::new();
        host.app.preferences.language = language.into();
        let root = host.project("SignedOutSetup");
        let mut baseline = ui::new_project_baseline::Baseline::new(&root);
        enter_identity(&mut baseline);
        assert!(baseline.ready());
        host.app.new_project_baseline = Some(baseline);
        ui::new_project_baseline::open_from_tickets(&mut host.app, &root, false);
        let size = egui::vec2(1400.0, 1000.0);
        let sentence = words.text("ui.tickets_sign_in_to_change");
        assert_dialog_step(&mut host, language, size, sentence, None);
        assert!(ui::scenario::handle_at("dialog:ok").is_none(), "{language}: Close is the only button");
        assert_eq!(button_enabled(&settle_dialog(&mut host, language, size), if language == "zh" { "关闭" } else { "Close" }), Some(true));
    }
}

/// The Tickets session behind the form changed: the stale-session sentence, Close only.
#[test]
fn tickets_setup_stale_session_has_one_next_step_and_no_other_action() {
    for language in ["en", "zh"] {
        let words = Words(language);
        let mut host = Host::new();
        signed_in(&mut host);
        host.app.preferences.language = language.into();
        let root = host.project("StaleSetup");
        let mut baseline = ui::new_project_baseline::Baseline::new(&root);
        enter_identity(&mut baseline);
        assert!(baseline.ready());
        host.app.new_project_baseline = Some(baseline);
        ui::new_project_baseline::open_from_tickets(&mut host.app, &root, false);
        // Opening another project is another Tickets session for this form.
        host.project("StaleSetupElsewhere");
        let size = egui::vec2(1400.0, 1000.0);
        let sentence = words.text("ui.tickets_project_changed");
        assert_dialog_step(&mut host, language, size, sentence, None);
        assert!(ui::scenario::handle_at("dialog:ok").is_none(), "{language}: Close is the only button");
    }
}

/// Another write owns this project: the owner-wait reason, Confirm disabled, and it returns
/// when the owner is gone.
#[test]
fn tickets_setup_waits_for_another_write_and_returns() {
    let language = "en";
    let mut host = Host::new();
    signed_in(&mut host);
    host.app.preferences.language = language.into();
    let root = host.project("OwnedSetup");
    assert!(git(&root, &["init", "-q", "-b", "main"]).status.success());
    assert!(git(&root, &["add", "--all"]).status.success());
    assert!(git(&root, &["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "baseline"]).status.success());
    let design = root.join("OwnedSetup.sc");
    host.app.run("solid.box", json!({"length": 2, "width": 3, "height": 4})).unwrap();
    std::fs::write(&design, solidcraft_engine::io::write_design(&host.app.session.doc)).unwrap();
    ui::tickets::tick(&mut host.app);
    let state = host.state();
    let context = state["workItemsContext"].as_str().expect("the project context").to_owned();
    let gate = ui::tickets::test_stall_next_recovery_worker();
    ui::tickets::receive(&mut host.app, &host.ctx, &json!({"type":"ticket_work_items_recovery_run","context":context,
        "activation":state["ticketActivation"]}).to_string()).unwrap();
    let reason = host.state()["workItemsOwnerReason"].as_str().expect("the owner reason").to_owned();

    ui::new_project_baseline::open_from_tickets(&mut host.app, &root, false);
    enter_identity(host.app.new_project_baseline.as_mut().unwrap());
    let size = egui::vec2(1400.0, 1000.0);
    assert_dialog_step(&mut host, language, size, &reason, None);
    assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(0.0), "Confirm is disabled while another write owns the project");

    gate.send(()).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while ui::tickets::work_items_recovery_busy(&host.app) {
        ui::tickets::tick(&mut host.app);
        assert!(std::time::Instant::now() < deadline, "recovery did not release the project");
        std::thread::yield_now();
    }
    settle_dialog(&mut host, language, size);
    assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(1.0), "Confirm returns when the owner is gone");
    assert!(!says(&settle_dialog(&mut host, language, size), &reason), "the wait sentence is gone");
    host.app.new_project_baseline = None;
}

#[cfg(unix)]
#[test]
fn project_files_result_survives_check_again() {
    use std::os::unix::fs::PermissionsExt;

    let base = std::env::temp_dir().join(format!("intcad-project-files-result-{}", std::process::id()));
    let bin = base.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let marker = base.join("fail-branch-read");
    let git = bin.join("git");
    std::fs::write(
        &git,
        "#!/bin/sh\nif [ -f \"$INTCAD_FAIL_PROJECT_FILES_READ\" ]; then\n  short=0\n  symbolic=0\n  for arg in \"$@\"; do\n    [ \"$arg\" = \"--short\" ] && short=1\n    [ \"$arg\" = \"symbolic-ref\" ] && symbolic=1\n  done\n  if [ \"$short\" = 1 ] && [ \"$symbolic\" = 1 ]; then\n    echo \"injected branch read failure\" >&2\n    exit 128\n  fi\nfi\nexec \"$INTCAD_REAL_GIT\" \"$@\"\n",
    ).unwrap();
    std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "assistant_web::new_project_tests::project_files_result_child", "--nocapture", "--test-threads=1"])
        .env("INTCAD_PROJECT_FILES_RESULT_CHILD", "1")
        .env("INTCAD_REAL_GIT", real_git())
        .env("INTCAD_FAIL_PROJECT_FILES_READ", &marker)
        .env("PATH", path)
        .output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"), "{}", String::from_utf8_lossy(&output.stdout));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn project_files_result_child() {
    let Some(marker) = std::env::var_os("INTCAD_FAIL_PROJECT_FILES_READ").map(PathBuf::from) else { return };
    for language in ["en", "zh"] {
        let words = Words(language);
        let mut host = Host::new();
        host.app.preferences.language = language.into();
        let repo = host.root.join("project-files-result");
        init_repository(&repo);
        let design = repo.join("Part.sc");
        host.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        host.app.run("file.save_as", json!({"path": design.to_string_lossy()})).unwrap();
        let root = PathBuf::from(ui::new_project::attach_project(&mut host.app, &design.to_string_lossy()).unwrap());
        let mut baseline = ui::new_project_baseline::Baseline::new(&root);
        assert!(baseline.plan.as_ref().unwrap().project_files_commit());
        enter_identity(&mut baseline);
        host.app.new_project_baseline = Some(baseline);
        let size = egui::vec2(1024.0, 720.0);
        settle_dialog(&mut host, language, size);
        std::fs::write(&marker, b"fail\n").unwrap();
        click_dialog(&mut host, language, size, "dialog:ok");
        let failed = settle_dialog(&mut host, language, size);
        assert!(says(&failed, words.text("ui.work_items_baseline_applied_unread_summary")), "{language}: the write is unconfirmed");
        std::fs::remove_file(&marker).unwrap();
        click_dialog(&mut host, language, size, "dialog:check_again");
        let output = settle_dialog(&mut host, language, size);
        assert!(says(&output, words.text("ui.work_items_baseline_result_project_saved")),
            "{language}: Check again keeps the attempted project-files operation: {:?}", accessible_texts(&output));
        assert_close_step(&mut host, language, size);
    }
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
    host.open_tickets_form("ticket_work_items_setup");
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
    host.open_tickets_form("ticket_work_items_identity");
    let baseline = host.app.new_project_baseline.as_ref().expect("the identity form opens");
    assert_eq!(std::fs::canonicalize(&baseline.root).unwrap(), std::fs::canonicalize(&root).unwrap());
}

#[test]
fn new_project_identity_is_offered_for_an_existing_baseline() {
    let global_owner = Temp::new("new-project-identity-baseline");
    let global = global_owner.join("gitconfig");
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
    host.open_tickets_form("ticket_work_items_identity");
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
fn new_project_identity_write_failure_is_plain_and_retries_once() {
    let global_owner = Temp::new("identity-write-failure");
    let global = global_owner.join("gitconfig");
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
    for (language, explicit_form, edit_during_failure) in [
        ("en", false, false), ("zh", false, false), ("en", true, true), ("zh", true, true),
        ("en", false, true), ("zh", false, true), ("en", true, false), ("zh", true, false),
    ] {
        let (summary, next, check, not_saved, save, create, name_label, email_label, invalid_note) = if language == "zh" {
            (
                "无法确认发生了哪些更改。",
                "请选择“检查”查看已写入的内容，然后再重试。",
                "检查",
                "姓名和邮箱未保存。请检查表单，然后选择“保存姓名和邮箱”。",
                "保存姓名和邮箱",
                "开始版本历史",
                "姓名",
                "邮箱",
                "请修正“姓名”和“邮箱”字段。",
            )
        } else {
            (
                "We couldn't verify what changed.",
                "Choose “Check again” to see what was written before trying again.",
                "Check again",
                "Your name and email were not saved. Review the form, then choose “Save name and email”.",
                "Save name and email",
                "Start version history",
                "Name",
                "Email",
                "Correct the “Name” and “Email” fields.",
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
        if explicit_form {
            ui::new_project_baseline::open_identity(&mut host.app, &root);
        } else {
            ui::new_project_baseline::open(&mut host.app, &root);
        }
        let baseline = host.app.new_project_baseline.as_mut().unwrap();
        assert!(baseline.needs_identity, "{language}: the empty global configuration leaves no identity");
        assert!(!baseline.has_work(), "{language}: the baseline already exists");
        baseline.name = "Local Person".into();
        baseline.email = "local@example.invalid".into();
        assert!(baseline.ready());
        std::fs::write(root.join(".git").join("config.lock"), b"blocked\n").unwrap();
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
        assert_eq!(button_enabled(&output, save), Some(false), "{language}: the identity-only primary is Save, disabled");
        let failed = host.app.new_project_baseline.as_ref().expect("the failed step stays open");
        assert!(failed.confirm_error.is_some(), "{language}: the failure is kept");
        assert_eq!(failed.name, "Local Person", "{language}: the typed name is kept");
        assert_eq!(failed.email, "local@example.invalid", "{language}: the typed email is kept");
        assert_eq!(failed.root, root, "{language}: the chosen folder is kept");
        assert!(!failed.ready(), "{language}: the stale form cannot be confirmed");

        let raw = check_folded_details(&mut host, language, "baseline_confirm_error", "could not lock config file");
        assert!(raw.contains("could not lock config file"), "{language}: the folded details keep Git's own text: {raw}");

        if edit_during_failure {
            edit_identity_field(&mut host, language, size, name_label, "");
            assert_eq!(host.app.new_project_baseline.as_ref().unwrap().name, "");
            assert_eq!(button_enabled(&settle_dialog(&mut host, language, size), save), Some(false));
        }

        // Checking again reads the current identity: it was not saved, so the form stays and Save
        // becomes usable. Checking writes nothing.
        std::fs::remove_file(root.join(".git").join("config.lock")).unwrap();
        assert!(!git(&root, &["config", "--local", "user.name"]).status.success(), "{language}: no identity before the check");
        let mut checked = assert_dialog_step(&mut host, language, size, next, Some("dialog:check_again")).unwrap();
        if edit_during_failure {
            let not_saved_summary = if language == "zh" { "姓名和邮箱未保存。" } else { "Your name and email were not saved." };
            assert!(says(&checked, not_saved_summary));
            assert_eq!(button_enabled(&checked, save), Some(false));
            assert_dialog_step(&mut host, language, size, invalid_note, None);
            edit_identity_field(&mut host, language, size, name_label, "Local Person");
            checked = settle_dialog(&mut host, language, size);
        }
        assert!(says(&checked, not_saved), "{language}: checking again says the identity was not saved: {:?}", accessible_texts(&checked));
        no_recover(&checked);
        assert!(host.app.new_project_baseline.is_some(), "{language}: the form stays for another try");
        assert!(host.app.new_project_baseline.as_ref().unwrap().confirm_error.is_none(), "{language}: the failure is cleared");
        assert!(ui::scenario::handle_at("dialog:ok").is_some(), "{language}: the named Save control is on screen");
        assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(1.0), "{language}: Save is usable once");
        assert_eq!(button_enabled(&checked, save), Some(true), "{language}: the named Save button is enabled after the check");
        assert!(!git(&root, &["config", "--local", "user.name"]).status.success(), "{language}: checking again wrote no identity");

        assert_dialog_step(&mut host, language, size, not_saved, Some("dialog:ok"));
        assert!(host.app.new_project_baseline.is_none(), "{language}: a saved identity closes the form");
        assert_eq!(git_text(&root, &["config", "--local", "user.name"]), "Local Person", "{language}");
        assert_eq!(git_text(&root, &["config", "--local", "user.email"]), "local@example.invalid", "{language}");
        assert_eq!(git_text(&root, &["rev-parse", "HEAD"]), head, "{language}: no duplicate baseline");

        if explicit_form || edit_during_failure {
            continue;
        }
        // An incomplete pair before confirmation points to the fields only. Correcting them
        // enables the primary, which then applies.
        let invalid_root = host.project(&format!("InvalidIdentity{}", if language == "zh" { "Zh" } else { "En" }));
        let mut invalid = ui::new_project_baseline::Baseline::new(&invalid_root);
        assert!(invalid.needs_identity, "{language}: the empty global configuration leaves no identity");
        invalid.email = "bad@example.invalid".into();
        host.app.new_project_baseline = Some(invalid);
        let output = settle_dialog(&mut host, language, size);
        assert_dialog_step(&mut host, language, size, invalid_note, None);
        assert!(ui::scenario::rect_of(&format!("dialog:widget:{name_label}")).is_some(), "{language}: the named Name field exists");
        assert!(ui::scenario::rect_of(&format!("dialog:widget:{email_label}")).is_some(), "{language}: the named Email field exists");
        assert_eq!(button_enabled(&output, create), Some(false), "{language}: Create is disabled until the fields are valid");
        no_recover(&output);

        edit_identity_field(&mut host, language, size, name_label, "Local Person");
        let corrected = settle_dialog(&mut host, language, size);
        assert!(!says(&corrected, invalid_note), "{language}: the note goes away once the fields are valid");
        assert_eq!(button_enabled(&corrected, create), Some(true), "{language}: correcting enables the named primary");
        click_dialog(&mut host, language, size, "dialog:ok");
        settle_dialog(&mut host, language, size);
        assert!(host.app.new_project_baseline.as_ref().and_then(|baseline| baseline.applied.as_ref()).is_some(),
            "{language}: the corrected form applies");
        assert_close_step(&mut host, language, size);

        let branch_root = host.project("DetachedAndInvalid");
        init_repository(&branch_root);
        for key in ["user.name", "user.email"] {
            assert!(git(&branch_root, &["config", "--local", "--unset", key]).status.success());
        }
        let head = git_text(&branch_root, &["rev-parse", "HEAD"]);
        assert!(git(&branch_root, &["checkout", "--detach"]).status.success());
        ui::new_project_baseline::open(&mut host.app, &branch_root);
        edit_identity_field(&mut host, language, size, email_label, "local@example.invalid");
        let checkout = if language == "zh" {
            "此文件夹不在项目的正常工作线上，因此无法在此开始或继续版本历史。请让设置此文件夹的人将其放回该工作线，然后选择“检查”再次检查。"
        } else {
            "This folder is not on the project's normal line of work, so version history cannot be started or continued here. Ask whoever set up this folder to put it back on that line, then choose “Check again” to check again."
        };
        assert!(git(&branch_root, &["checkout", "main"]).status.success());
        assert_dialog_step(&mut host, language, size, checkout, Some("dialog:refresh_preview"));
        assert_eq!(git_text(&branch_root, &["rev-parse", "HEAD"]), head);
        assert_dialog_step(&mut host, language, size, invalid_note, None);
        edit_identity_field(&mut host, language, size, name_label, "Local Person");
        click_dialog(&mut host, language, size, "dialog:ok");
        assert_eq!(git_text(&branch_root, &["rev-list", "--count", "HEAD"]), "2");
        assert_close_step(&mut host, language, size);

        let no_history = host.project("IdentityWithoutHistory");
        ui::new_project_baseline::open_identity(&mut host.app, &no_history);
        let next = if language == "zh" {
            "请选择“关闭”，然后为此项目设置版本历史。"
        } else {
            "Choose “Close”, then set up version history for this project."
        };
        assert_dialog_step(&mut host, language, size, next, Some("dialog:cancel"));
        assert!(host.app.new_project_baseline.is_none());
        assert!(!no_history.join(".git").exists());
    }
}

#[test]
fn new_project_detached_checkout_shows_a_plain_branch_step_and_rereads() {
    for language in ["en", "zh"] {
        let (note, check, create, later) = if language == "zh" {
            (
                "此文件夹不在项目的正常工作线上，因此无法在此开始或继续版本历史。请让设置此文件夹的人将其放回该工作线，然后选择“检查”再次检查。",
                "检查",
                "开始版本历史",
                "稍后",
            )
        } else {
            (
                "This folder is not on the project's normal line of work, so version history cannot be started or continued here. Ask whoever set up this folder to put it back on that line, then choose “Check again” to check again.",
                "Check again",
                "Start version history",
                "Not now",
            )
        };
        let mut host = Host::new();
        host.app.preferences.language = language.into();
        let root = host.project(&format!("DetachedChoice{}", if language == "zh" { "Zh" } else { "En" }));
        init_repository(&root);
        assert!(git(&root, &["checkout", "--detach"]).status.success());
        let mut baseline = ui::new_project_baseline::Baseline::new(&root);
        enter_identity(&mut baseline);
        assert!(baseline.branch_required(), "{language}: the project-files commit needs a branch");
        host.app.new_project_baseline = Some(baseline);
        let size = egui::vec2(1400.0, 1000.0);
        let output = settle_dialog(&mut host, language, size);
        assert!(says(&output, note), "{language}: the branch note is the next step: {:?}", accessible_texts(&output));
        assert_eq!(button_enabled(&output, check), Some(true), "{language}: the note names an enabled Check again button");
        assert_eq!(button_enabled(&output, create), Some(false), "{language}: the primary is disabled in a detached checkout");
        assert_eq!(button_enabled(&output, later), Some(true), "{language}: Not now is available");
        no_recover(&output);
        let detached = git_text(&root, &["rev-parse", "HEAD"]);
        let raw = check_folded_details(&mut host, language, "baseline_plan", &format!("HEAD {detached}"));
        assert!(raw.contains(&format!("HEAD {detached}")), "{language}: the folded details keep the raw saved version: {raw}");

        // Open a branch outside the dialog, then use the named control to re-read the preview.
        assert!(git(&root, &["checkout", "-b", "feature"]).status.success());
        let reread = assert_dialog_step(&mut host, language, size, note, Some("dialog:refresh_preview")).unwrap();
        assert!(!says(&reread, note), "{language}: the branch note goes away after the re-read");
        assert_eq!(button_enabled(&reread, create), Some(true), "{language}: the named re-read enables Create");
        // The project detaches after a ready preview. The original Create must not write, and
        // its readback owns the action while the refreshed plan is also detached.
        let original_head = git_text(&root, &["rev-parse", "HEAD"]);
        assert!(git(&root, &["checkout", "--detach"]).status.success());
        click_dialog(&mut host, language, size, "dialog:ok");
        let uncertain = if language == "zh" {
            "请选择“检查”查看已写入的内容，然后再重试。"
        } else {
            "Choose “Check again” to see what was written before trying again."
        };
        assert_dialog_step(&mut host, language, size, uncertain, Some("dialog:check_again"));
        assert_eq!(git_text(&root, &["rev-parse", "HEAD"]), original_head);
        assert_eq!(button_enabled(&settle_dialog(&mut host, language, size), create), Some(false));
        assert!(git(&root, &["checkout", "feature"]).status.success());
        assert_dialog_step(&mut host, language, size, note, Some("dialog:refresh_preview"));

        // If the branch is restored before checking the failed write, the fresh preview can be
        // confirmed. Existing history must not be described as never having been created.
        assert!(git(&root, &["checkout", "--detach"]).status.success());
        click_dialog(&mut host, language, size, "dialog:ok");
        assert!(git(&root, &["checkout", "feature"]).status.success());
        assert_dialog_step(&mut host, language, size, uncertain, Some("dialog:check_again"));
        assert_eq!(git_text(&root, &["rev-parse", "HEAD"]), original_head);
        let retry = if language == "zh" {
            "项目文件未保存到版本历史。请查看当前预览，然后选择“开始版本历史”。"
        } else {
            "The project files were not saved to version history. Review the current preview, then choose “Start version history”."
        };
        assert_dialog_step(&mut host, language, size, retry, Some("dialog:ok"));
        settle_dialog(&mut host, language, size);
        let applied = host.app.new_project_baseline.as_ref().and_then(|baseline| baseline.applied.as_ref()).expect("the project files commit applies");
        assert_eq!(applied.branch, "feature", "{language}");
        assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), "2", "{language}: prior history plus one project-files commit");
        assert_close_step(&mut host, language, size);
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

    let base_owner = Temp::new("read-after-write");
    let base = base_owner.to_path_buf();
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
}

#[cfg(unix)]
#[test]
fn new_project_read_after_applied_init_child() {
    if std::env::var_os("INTCAD_READ_AFTER_WRITE_CHILD").is_none() {
        return;
    }
    let marker = PathBuf::from(std::env::var_os("INTCAD_FAIL_BRANCH_READ").expect("the parent names the failure marker"));
    for language in ["en", "zh"] {
        let (summary, next, check, applied_text, still) = if language == "zh" {
            (
                "版本历史已创建，但无法确认。",
                "请选择“检查”以确认；不会写入其他内容。",
                "检查",
                "版本历史已就绪。",
                "仍然无法检查。请解决问题后再次选择“检查”。",
            )
        } else {
            (
                "Version history was created, but it could not be confirmed.",
                "Choose “Check again” to confirm it. Nothing else will be written.",
                "Check again",
                "Version history is ready.",
                "It still could not be checked. Choose “Check again” after fixing the cause.",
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

        // While the read still fails, Check again reports that it still could not check and
        // keeps the control; the page failure remains.
        let still_output = assert_dialog_step(&mut host, language, size, next, Some("dialog:check_again")).unwrap();
        assert!(says(&still_output, still), "{language}: a still-unreadable check says so: {:?}", accessible_texts(&still_output));
        assert!(says(&still_output, check), "{language}: the still-unreadable step names Check again");
        assert!(ui::scenario::handle_at("dialog:check_again").is_some(), "{language}: Check again stays offered");
        assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(0.0), "{language}: Create stays disabled while unchecked");
        assert!(host.state()["workItemsSetupError"].is_object(), "{language}: the page still carries the failure");
        assert!(ui::scenario::rect_of("dialog:report:baseline_error_next").is_none(), "{language}: no second preview next step competes with the still-unreadable line");

        std::fs::remove_file(&marker).unwrap();
        let checked = assert_dialog_step(&mut host, language, size, still, Some("dialog:check_again")).unwrap();
        let applied = host.app.new_project_baseline.as_ref().unwrap().applied.clone().expect("checking again finds the applied baseline");
        assert!(!applied.identity_saved, "{language}: the check reports the baseline, not an identity save");
        assert_eq!(applied.branch, "main", "{language}");
        assert_eq!(applied.commit.len(), 40, "{language}: the readback names the commit");
        assert!(says(&checked, applied_text), "{language}: the dialog says version history is ready: {:?}", accessible_texts(&checked));
        no_recover(&checked);
        assert_eq!(host.state()["workItemsSetupError"], Value::Null, "{language}: checking again clears the page's setup failure");
        assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), "1", "{language}: checking again writes nothing and makes no duplicate");
        assert_close_step(&mut host, language, size);
    }
}

#[cfg(unix)]
#[test]
fn new_project_identity_check_found_clears_the_page_failure() {
    use std::os::unix::fs::PermissionsExt;

    let base_owner = Temp::new("identity-found");
    let base = base_owner.to_path_buf();
    let bin = base.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let marker = base.join("fail-identity-after-write");
    let git = bin.join("git");
    std::fs::write(
        &git,
        "#!/bin/sh\nif [ -f \"$INTCAD_FAIL_IDENTITY_AFTER_WRITE\" ]; then\n  config=0\n  email=0\n  for arg in \"$@\"; do\n    [ \"$arg\" = \"config\" ] && config=1\n    [ \"$arg\" = \"user.email\" ] && email=1\n  done\n  if [ \"$config\" = 1 ] && [ \"$email\" = 1 ]; then\n    \"$INTCAD_REAL_GIT\" \"$@\"\n    rc=$?\n    if [ \"$rc\" = 0 ]; then\n      echo \"injected identity verification failure\" >&2\n      exit 1\n    fi\n    exit \"$rc\"\n  fi\nfi\nexec \"$INTCAD_REAL_GIT\" \"$@\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
    let global = base.join("gitconfig");
    std::fs::write(&global, "").unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "assistant_web::new_project_tests::new_project_identity_check_found_child", "--nocapture", "--test-threads=1"])
        .env("INTCAD_IDENTITY_FOUND_CHILD", "1")
        .env("INTCAD_REAL_GIT", real_git())
        .env("INTCAD_FAIL_IDENTITY_AFTER_WRITE", &marker)
        .env("GIT_CONFIG_GLOBAL", &global)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("PATH", path)
        .env_remove("GIT_AUTHOR_NAME")
        .env_remove("GIT_AUTHOR_EMAIL")
        .env_remove("GIT_COMMITTER_NAME")
        .env_remove("GIT_COMMITTER_EMAIL")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "the isolated identity-found test failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "the isolated identity-found test did not run:\n{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[cfg(unix)]
#[test]
fn new_project_identity_check_found_child() {
    if std::env::var_os("INTCAD_IDENTITY_FOUND_CHILD").is_none() {
        return;
    }
    let marker = PathBuf::from(std::env::var_os("INTCAD_FAIL_IDENTITY_AFTER_WRITE").expect("the parent names the failure marker"));
    for (language, explicit_form) in [("en", true), ("zh", true), ("en", false), ("zh", false)] {
        let (next, saved) = if language == "zh" {
            ("请选择“检查”查看已写入的内容，然后再重试。", "姓名和邮箱已保存。")
        } else {
            ("Choose “Check again” to see what was written before trying again.", "Name and email saved.")
        };
        let mut host = Host::new();
        host.app.preferences.language = language.into();
        let root = host.project(&format!("IdentityFound{}", if language == "zh" { "Zh" } else { "En" }));
        assert!(git(&root, &["init", "-q", "-b", "main", "."]).status.success());
        assert!(git(&root, &["add", "--all"]).status.success());
        assert!(
            git(&root, &["-c", "user.name=Temp", "-c", "user.email=temp@example.invalid", "commit", "-qm", "baseline"]).status.success()
        );
        let head = git_text(&root, &["rev-parse", "HEAD"]);
        if explicit_form {
            ui::new_project_baseline::open_identity(&mut host.app, &root);
        } else {
            ui::new_project_baseline::open(&mut host.app, &root);
        }
        let baseline = host.app.new_project_baseline.as_mut().expect("the identity form opens");
        assert!(baseline.needs_identity, "{language}: the empty global configuration leaves no identity");
        assert_eq!(baseline.identity_mode, explicit_form);
        assert!(baseline.identity_only());
        baseline.name = "Local Person".into();
        baseline.email = "local@example.invalid".into();
        assert!(baseline.ready());
        std::fs::write(&marker, b"fail\n").unwrap();

        let size = egui::vec2(1400.0, 1000.0);
        let name_label = if language == "zh" { "姓名" } else { "Name" };
        edit_identity_field(&mut host, language, size, name_label, "");
        let fields = if language == "zh" {
            "请修正“姓名”和“邮箱”字段。"
        } else {
            "Correct the “Name” and “Email” fields."
        };
        assert_dialog_step(&mut host, language, size, fields, None);
        assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(0.0));
        edit_identity_field(&mut host, language, size, name_label, "Local Person");
        settle_dialog(&mut host, language, size);
        click_dialog(&mut host, language, size, "dialog:ok");
        let failed = settle_dialog(&mut host, language, size);
        assert!(says(&failed, next), "{language}: the failed identity write is write-uncertain: {:?}", accessible_texts(&failed));
        assert!(ui::scenario::handle_at("dialog:check_again").is_some(), "{language}: Check again is offered");
        assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(0.0), "{language}: the primary is disabled while unchecked");

        let failure = host.app.new_project_baseline.as_ref().unwrap().confirm_error.clone().unwrap();
        ui::tickets::work_items_setup_changed(&mut host.app, Some(failure));
        assert!(host.state()["workItemsSetupError"].is_object(), "{language}: the page starts from a failure");

        std::fs::remove_file(&marker).unwrap();
        assert_eq!(git_text(&root, &["config", "--local", "user.name"]), "Local Person", "{language}: the name was written");
        assert_eq!(git_text(&root, &["config", "--local", "user.email"]), "local@example.invalid", "{language}: the email was written");
        let checked = assert_dialog_step(&mut host, language, size, next, Some("dialog:check_again")).unwrap();
        let applied = host.app.new_project_baseline.as_ref().and_then(|baseline| baseline.applied.as_ref());
        assert!(applied.is_some_and(|applied| applied.identity_saved), "{language}: the check finds the saved identity");
        assert!(says(&checked, saved), "{language}: the dialog says the identity is saved: {:?}", accessible_texts(&checked));
        assert_eq!(host.state()["workItemsSetupError"], Value::Null, "{language}: the check clears the page's setup failure");
        assert_eq!(git_text(&root, &["rev-parse", "HEAD"]), head, "{language}: the identity check writes no baseline");
        assert_close_step(&mut host, language, size);
    }
}

#[cfg(unix)]
#[test]
fn new_project_write_uncertain_then_unreadable_keeps_one_next_step() {
    use std::os::unix::fs::PermissionsExt;

    let base_owner = Temp::new("unsettled-unreadable");
    let base = base_owner.to_path_buf();
    let bin = base.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let mode = base.join("mode");
    let activation = base.join("activated");
    let git = bin.join("git");
    std::fs::write(
        &git,
        "#!/bin/sh\nmode=\"\"\nif [ -f \"$INTCAD_FAIL_MODE_FILE\" ]; then mode=$(cat \"$INTCAD_FAIL_MODE_FILE\"); fi\nif [ \"$mode\" = \"init\" ]; then\n  for arg in \"$@\"; do\n    if [ \"$arg\" = \"init\" ]; then echo \"injected init failure\" >&2; echo activated > \"$INTCAD_FAIL_ACTIVATION\"; exit 1; fi\n  done\nfi\nif [ \"$mode\" = \"branch\" ]; then\n  short=0\n  symbolic=0\n  for arg in \"$@\"; do\n    [ \"$arg\" = \"symbolic-ref\" ] && symbolic=1\n    [ \"$arg\" = \"--short\" ] && short=1\n  done\n  if [ \"$symbolic\" = 1 ] && [ \"$short\" = 1 ]; then\n    echo \"injected branch read failure\" >&2\n    echo activated > \"$INTCAD_FAIL_ACTIVATION\"\n    exit 128\n  fi\nfi\nif [ -f \"$INTCAD_FAIL_ACTIVATION\" ]; then\n  rev=0\n  top=0\n  for arg in \"$@\"; do\n    [ \"$arg\" = \"rev-parse\" ] && rev=1\n    [ \"$arg\" = \"--show-toplevel\" ] && top=1\n  done\n  if [ \"$rev\" = 1 ] && [ \"$top\" = 1 ]; then echo \"injected unreadable project\" >&2; exit 128; fi\nfi\nexec \"$INTCAD_REAL_GIT\" \"$@\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "assistant_web::new_project_tests::new_project_write_uncertain_unreadable_child", "--nocapture", "--test-threads=1"])
        .env("INTCAD_UNSETTLED_CHILD", "1")
        .env("INTCAD_REAL_GIT", real_git())
        .env("INTCAD_FAIL_MODE_FILE", &mode)
        .env("INTCAD_FAIL_ACTIVATION", &activation)
        .env("PATH", path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "the isolated unsettled-unreadable test failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "the isolated unsettled-unreadable test did not run:\n{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[cfg(unix)]
#[test]
fn new_project_write_uncertain_unreadable_child() {
    if std::env::var_os("INTCAD_UNSETTLED_CHILD").is_none() {
        return;
    }
    let mode_file = PathBuf::from(std::env::var_os("INTCAD_FAIL_MODE_FILE").expect("the parent names the mode file"));
    let activation = PathBuf::from(std::env::var_os("INTCAD_FAIL_ACTIVATION").expect("the parent names the activation file"));
    for mode in ["init", "branch"] {
        for language in ["en", "zh"] {
            let (summary, next, still) = if language == "zh" {
                let summary = if mode == "init" {
                    "无法确认发生了哪些更改。"
                } else {
                    "版本历史已创建，但无法确认。"
                };
                let next = if mode == "init" {
                    "请选择“检查”查看已写入的内容，然后再重试。"
                } else {
                    "请选择“检查”以确认；不会写入其他内容。"
                };
                (summary, next, "仍然无法检查。请解决问题后再次选择“检查”。")
            } else {
                let summary = if mode == "init" {
                    "We couldn't verify what changed."
                } else {
                    "Version history was created, but it could not be confirmed."
                };
                let next = if mode == "init" {
                    "Choose “Check again” to see what was written before trying again."
                } else {
                    "Choose “Check again” to confirm it. Nothing else will be written."
                };
                (summary, next, "It still could not be checked. Choose “Check again” after fixing the cause.")
            };
            std::fs::write(&mode_file, mode).unwrap();
            let _ = std::fs::remove_file(&activation);
            let mut host = Host::new();
            host.app.preferences.language = language.into();
            let root = host.project(&format!("Unsettled{}{}", if mode == "init" { "I" } else { "B" }, if language == "zh" { "Zh" } else { "En" }));
            let mut baseline = ui::new_project_baseline::Baseline::new(&root);
            enter_identity(&mut baseline);
            baseline.name = "Kept Person".into();
            baseline.email = "kept@example.invalid".into();
            assert!(baseline.ready(), "{mode}/{language}: the preview is ready before the write");
            host.app.new_project_baseline = Some(baseline);

            let size = egui::vec2(1400.0, 1000.0);
            settle_dialog(&mut host, language, size);
            click_dialog(&mut host, language, size, "dialog:ok");
            let failed = settle_dialog(&mut host, language, size);
            assert!(says(&failed, summary), "{mode}/{language}: the failure summary is visible: {:?}", accessible_texts(&failed));
            assert!(says(&failed, next), "{mode}/{language}: the next step is visible: {:?}", accessible_texts(&failed));
            let read_failed = if language == "zh" { "此项目无法用于工作项。" } else { "This project cannot be used for Work Items." };
            assert!(!says(&failed, read_failed), "{mode}/{language}: only the confirmation summary is shown");
            assert!(ui::scenario::handle_at("dialog:details:baseline_error").is_none());
            assert!(ui::scenario::handle_at("dialog:details:baseline_confirm_error").is_some());
            assert!(ui::scenario::rect_of("dialog:report:baseline_error_next").is_none(), "{mode}/{language}: the confirm failure owns the single next step");
            assert!(ui::scenario::rect_of("dialog:report:baseline_confirm_error_next").is_some(), "{mode}/{language}: the confirm next step is shown");
            assert!(ui::scenario::handle_at("dialog:check_again").is_some(), "{mode}/{language}: Check again is offered");
            assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(0.0), "{mode}/{language}: Create is disabled");

            // The immediate re-read failed, and a deliberate Check again still cannot read it.
            let still_output = assert_dialog_step(&mut host, language, size, next, Some("dialog:check_again")).unwrap();
            assert!(says(&still_output, still), "{mode}/{language}: the still-unreadable check says so: {:?}", accessible_texts(&still_output));
            assert!(ui::scenario::handle_at("dialog:check_again").is_some(), "{mode}/{language}: Check again stays offered");
            assert!(ui::scenario::rect_of("dialog:report:baseline_error_next").is_none(), "{mode}/{language}: no preview next step competes");
            assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(0.0), "{mode}/{language}: Create stays disabled");
            assert_dialog_step(&mut host, language, size, still, Some("dialog:check_again"));
            assert_eq!(host.app.new_project_baseline.as_ref().unwrap().check_outcome, ui::new_project_baseline::CheckOutcome::Unreadable);
        }
    }
    let _ = std::fs::remove_file(&mode_file);
    let _ = std::fs::remove_file(&activation);
}

#[cfg(unix)]
#[test]
fn new_project_check_again_with_missing_git_says_so_and_recovers() {
    use std::os::unix::fs::PermissionsExt;

    let base_owner = Temp::new("check-git-missing");
    let base = base_owner.to_path_buf();
    let bin = base.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let git = bin.join("git");
    std::fs::write(&git, "#!/bin/sh\nexec \"$INTCAD_REAL_GIT\" \"$@\"\n").unwrap();
    std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
    let global = base.join("gitconfig");
    std::fs::write(&global, "").unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "assistant_web::new_project_tests::new_project_check_again_git_missing_child", "--nocapture", "--test-threads=1"])
        .env("INTCAD_CHECK_GIT_MISSING_CHILD", "1")
        .env("INTCAD_GIT_DIR", &bin)
        .env("INTCAD_REAL_GIT", real_git())
        .env("PATH", &bin)
        .env("GIT_CONFIG_GLOBAL", global)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("GIT_AUTHOR_NAME")
        .env_remove("GIT_AUTHOR_EMAIL")
        .env_remove("GIT_COMMITTER_NAME")
        .env_remove("GIT_COMMITTER_EMAIL")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "the isolated missing-Git check test failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "the isolated missing-Git check test did not run:\n{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[cfg(unix)]
#[test]
fn new_project_check_again_git_missing_child() {
    if std::env::var_os("INTCAD_CHECK_GIT_MISSING_CHILD").is_none() {
        return;
    }
    use std::os::unix::fs::PermissionsExt;

    let git_dir = PathBuf::from(std::env::var_os("INTCAD_GIT_DIR").expect("the parent names the fake Git directory"));
    let real = PathBuf::from(std::env::var_os("INTCAD_REAL_GIT").expect("the parent names the real Git"));
    for language in ["en", "zh"] {
        let size = egui::vec2(1400.0, 1000.0);
        let git_path = git_dir.join("git");
        let hidden_git = git_dir.join("disabled-git");
        let mut host = Host::new();
        host.ctx.set_os(egui::os::OperatingSystem::Windows);
        let root = blocked_history_setup(&mut host, language, "CheckGitMissing", size);
        std::fs::remove_file(&git_path).unwrap();
        click_dialog(&mut host, language, size, "dialog:check_again");
        assert_git_install_step(&mut host, language, GitInstallCase::Missing, true, egui::os::OperatingSystem::Windows);
        std::fs::write(&git_path, format!("#!/bin/sh\nexec \"{}\" \"$@\"\n", real.display())).unwrap();
        std::fs::set_permissions(&git_path, std::fs::Permissions::from_mode(0o755)).unwrap();
        restart_and_finish_history(&host, language, &root);

        let os = egui::os::OperatingSystem::Nix;
        let mut initial = Host::new();
        initial.ctx.set_os(os);
        let initial_root = initial.project("GitGoneBeforeCreate");
        let mut baseline = ui::new_project_baseline::Baseline::new(&initial_root);
        enter_identity(&mut baseline);
        assert!(baseline.ready());
        initial.app.new_project_baseline = Some(baseline);
        settle_dialog(&mut initial, language, size);
        std::fs::rename(&git_path, &hidden_git).unwrap();
        click_dialog(&mut initial, language, size, "dialog:ok");
        assert_git_install_step(&mut initial, language, GitInstallCase::Missing, false, os);
        assert!(!initial_root.join(".git").exists());
        std::fs::rename(&hidden_git, &git_path).unwrap();

        for explicit_form in [false, true] {
            let mut identity = Host::new();
            identity.ctx.set_os(os);
            let root = identity.project("GitGoneBeforeSave");
            assert!(git(&root, &["init", "-q", "-b", "main", "."]).status.success());
            assert!(git(&root, &["add", "--all"]).status.success());
            assert!(
                git(&root, &["-c", "user.name=Temp", "-c", "user.email=temp@example.invalid", "commit", "-qm", "baseline"])
                    .status.success()
            );
            if explicit_form {
                ui::new_project_baseline::open_identity(&mut identity.app, &root);
            } else {
                ui::new_project_baseline::open(&mut identity.app, &root);
            }
            let baseline = identity.app.new_project_baseline.as_mut().unwrap();
            assert!(baseline.identity_only());
            enter_identity(baseline);
            settle_dialog(&mut identity, language, size);
            std::fs::rename(&git_path, &hidden_git).unwrap();
            click_dialog(&mut identity, language, size, "dialog:ok");
            assert_git_install_step(&mut identity, language, GitInstallCase::Missing, false, os);
            std::fs::rename(&hidden_git, &git_path).unwrap();
            assert!(!git(&root, &["config", "--local", "user.name"]).status.success());
        }

    }
}

#[test]
fn new_project_missing_git_is_reported_by_error_kind() {
    let empty_owner = Temp::new("no-git");
    let empty = empty_owner.to_path_buf();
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

    for language in ["en", "zh"] {
        for os in [egui::os::OperatingSystem::Windows, egui::os::OperatingSystem::Nix] {
            host.ctx.set_os(os);
            ui::new_project_baseline::open(&mut host.app, &root);
            assert_git_install_step(&mut host, language, GitInstallCase::Missing, false, os);
        }
    }

    // Without Git, an IntCAD project marker still makes the target root ambiguous.
    let error = intcad_project::project::create(&root, "Nested", "Nested").unwrap_err();
    assert!(error.to_string().contains("IntCAD project") || error.to_string().contains("inside another project"), "{error}");
    assert!(!root.join("Nested").exists(), "no nested project is written");
}

#[derive(Clone, Copy)]
enum GitInstallCase {
    Missing,
    Old,
    Unknown(&'static str),
}

fn assert_summary_ink(output: &egui::FullOutput, summary: &str, ink: egui::Color32) {
    fn paints(shape: &egui::Shape, summary: &str, ink: egui::Color32) -> bool {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().any(|shape| paints(shape, summary, ink)),
            egui::Shape::Text(text) if text.galley.text() == summary => {
                text.override_text_color.map_or_else(
                    || text.galley.job.sections.iter().all(|section| section.format.color == ink),
                    |color| color == ink,
                )
            }
            _ => false,
        }
    }
    assert!(output.shapes.iter().any(|shape| paints(&shape.shape, summary, ink)),
        "{summary:?} was not painted with {ink:?}");
}

fn assert_git_install_step(
    host: &mut Host, language: &str, cause: GitInstallCase, unresolved: bool, os: egui::os::OperatingSystem,
) {
    let size = egui::vec2(1024.0, 720.0);
    let zh = language == "zh";
    let windows = os == egui::os::OperatingSystem::Windows;
    let cause_text = match (zh, cause) {
        (true, GitInstallCase::Old) => "此电脑上的 Git 版本为 2.25.9，版本过旧，无法用于版本历史。",
        (false, GitInstallCase::Old) => "This computer has Git 2.25.9, which is too old for version history.",
        (true, GitInstallCase::Missing) => "未安装 Git。",
        (false, GitInstallCase::Missing) => "Git is not installed.",
        (true, GitInstallCase::Unknown(_)) => "IntCAD 无法确定 Git 的版本。",
        (false, GitInstallCase::Unknown(_)) => "IntCAD could not determine the Git version.",
    };
    let summary = match (zh, unresolved, cause) {
        (true, true, _) => format!("IntCAD 无法确认此文件夹中写入了哪些内容。{cause_text}"),
        (false, true, _) => format!("IntCAD could not verify what was written to this folder. {cause_text}"),
        (true, false, _) => format!("{cause_text}未写入任何内容。"),
        (false, false, _) => format!("{cause_text} Nothing was written."),
    };
    let install = match (zh, windows) {
        (true, true) => "请使用默认选项安装最新版 Git for Windows，然后重启 IntCAD。",
        (false, true) => "Install the current Git for Windows using the default options, then restart IntCAD.",
        (true, false) => "请为此系统安装最新版 Git，然后重启 IntCAD。",
        (false, false) => "Install a current version of Git for this system, then restart IntCAD.",
    };
    let next = if unresolved {
        if zh {
            format!("{install}重新打开此项目。如果工作项提供版本历史设置，请完成设置；如果记录更改时要求输入姓名和邮箱，请填写；如果两者都未要求，说明都已完成。")
        } else {
            format!("{install} Open this project again. If Work Items offers version history setup, finish it. If recording a change asks for your name and email, enter them. If you are not asked for either, both are already complete.")
        }
    } else {
        install.to_owned()
    };
    let versions = if zh {
        "版本历史需要 Git 2.26 或更高版本。在工作项面板中记录更改（例如定义、目标和任务）需要 Git 2.34 或更高版本。"
    } else {
        "Version history needs Git 2.26 or later. Recording changes in the Work Items panel, such as definitions, goals and tickets, needs Git 2.34 or later."
    };
    let urls = |output: &egui::FullOutput| output.platform_output.commands.iter()
        .filter_map(|command| match command {
            egui::OutputCommand::OpenUrl(url) => Some(url.url.clone()),
            _ => None,
        }).collect::<Vec<_>>();
    for _ in 0..2 {
        let frame = host.dialog_frame(language, size, Vec::new());
        assert!(urls(&frame).is_empty(), "no automatic navigation");
    }
    let output = settle_dialog(host, language, size);
    assert!(says(&output, &summary), "{language}: {summary}: {:?}", accessible_texts(&output));
    assert_summary_ink(&output, &summary, ui::theme::Tokens::get().form_error);
    assert!(says(&output, versions), "{language}: {versions}: {:?}", accessible_texts(&output));
    assert!(accessible_texts(&output).iter().all(|text| !text.contains("PATH")));
    assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(0.0));
    for handle in ["dialog:ok", "dialog:check_again", "dialog:refresh_preview"] {
        assert!(ui::scenario::handle_at(handle).is_none(), "{handle}");
    }
    let close = if zh { "关闭" } else { "Close" };
    assert_eq!(button_enabled(&output, close), Some(true));
    assert!(accessible_texts(&output).iter().all(|text| {
        !text.contains("Check again") && !text.contains("检查”") && !text.contains("0.0.0")
    }));
    let details = if unresolved { "baseline_confirm_error" } else { "baseline_error" };
    assert!(ui::scenario::rect_of(&format!("dialog:details_text:{details}")).is_none());
    let link = "dialog:baseline:git_for_windows";
    if windows {
        let label = if zh {
            "打开 Git for Windows 官方网站（gitforwindows.org）"
        } else {
            "Open the Git for Windows website (gitforwindows.org)"
        };
        assert!(says(&output, label));
        let at = ui::scenario::handle_at(link).expect("the official download link is visible");
        assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains(at));
        assert_eq!(urls(&click_dialog(host, language, size, link)), ["https://gitforwindows.org/"]);
        assert!(urls(&settle_dialog(host, language, size)).is_empty(), "one click opens exactly once");
    } else {
        assert!(ui::scenario::handle_at(link).is_none());
    }
    let needle = match cause {
        GitInstallCase::Old => "Work Items needs Git",
        GitInstallCase::Missing => "could not run",
        GitInstallCase::Unknown(raw) => raw,
    };
    let raw = check_folded_details(host, language, details, needle);
    assert!(raw.contains(needle));
    assert_dialog_step(host, language, size, &next, None);
    click_dialog(host, language, size, "dialog:cancel");
    assert!(host.app.new_project_baseline.is_none());
}

#[cfg(unix)]
#[test]
fn new_project_outdated_git_disables_confirm_before_any_write() {
    run_git_version_child("new_project_outdated_git_child");
}

#[cfg(unix)]
#[test]
fn new_project_unknown_git_version_uses_restart_without_guessing() {
    run_git_version_child("new_project_unknown_git_version_child");
}

#[cfg(unix)]
fn run_git_version_child(test: &str) {
    use std::os::unix::fs::PermissionsExt;
    let dir = Host::new();
    let wrapper = dir.root.join("git");
    std::fs::write(&wrapper,
        b"#!/bin/sh\nfor last; do :; done\n\
          case \"$last\" in version|--version)\n\
            if [ -f \"$INTCAD_OLD_GIT_DIR/old\" ]; then echo 'git version 2.25.9'; exit 0; fi\n\
            if [ -f \"$INTCAD_OLD_GIT_DIR/malformed\" ]; then echo 'git version bad-version-probe'; exit 0; fi\n\
            if [ -f \"$INTCAD_OLD_GIT_DIR/failed\" ]; then echo 'failed-version-probe' >&2; exit 1; fi\n\
          ;; esac\nexec \"$INTCAD_REAL_GIT\" \"$@\"\n").unwrap();
    std::fs::set_permissions(wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let config = dir.root.join("gitconfig");
    std::fs::write(&config, "").unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("assistant_web::new_project_tests::{test}"), "--nocapture", "--test-threads=1"])
        .env("INTCAD_OLD_GIT_DIR", &dir.root)
        .env("INTCAD_REAL_GIT", real_git())
        .env("PATH", &dir.root)
        .env("GIT_CONFIG_GLOBAL", config)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("GIT_AUTHOR_NAME").env_remove("GIT_AUTHOR_EMAIL")
        .env_remove("GIT_COMMITTER_NAME").env_remove("GIT_COMMITTER_EMAIL")
        .output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
}

#[cfg(unix)]
#[test]
fn new_project_unknown_git_version_child() {
    let Some(dir) = std::env::var_os("INTCAD_OLD_GIT_DIR").map(PathBuf::from) else { return };
    let size = egui::vec2(1024.0, 720.0);
    for language in ["en", "zh"] {
        for (mode, diagnostic) in [("malformed", "bad-version-probe"), ("failed", "failed-version-probe")] {
            for at_confirm in [false, true] {
                let mut host = Host::new();
                let root = host.project("UnknownGitVersion");
                let os = egui::os::OperatingSystem::Windows;
                host.ctx.set_os(os);
                let marker = dir.join(mode);
                if !at_confirm {
                    std::fs::write(&marker, "").unwrap();
                }
                ui::new_project_baseline::open(&mut host.app, &root);
                if at_confirm {
                    enter_identity(host.app.new_project_baseline.as_mut().unwrap());
                    settle_dialog(&mut host, language, size);
                    std::fs::write(&marker, "").unwrap();
                    click_dialog(&mut host, language, size, "dialog:ok");
                }
                let current = host.app.new_project_baseline.as_ref().unwrap();
                assert_eq!(current.error.as_ref().map(|error| error.situation().code()), Some("git_version_unknown"));
                assert!(current.confirm_error.is_none());
                assert!(!root.join(".git").exists());
                assert_git_install_step(&mut host, language, GitInstallCase::Unknown(diagnostic), false, os);
                std::fs::remove_file(marker).unwrap();
            }
            let mut host = Host::new();
            let os = egui::os::OperatingSystem::Windows;
            host.ctx.set_os(os);
            let root = blocked_history_setup(&mut host, language, "UnknownGitDuringVerification", size);
            let marker = dir.join(mode);
            std::fs::write(&marker, "").unwrap();
            assert_dialog_step(&mut host, language, size, verify_write_next(language), Some("dialog:check_again"));
            assert_git_install_step(&mut host, language, GitInstallCase::Unknown(diagnostic), true, os);
            std::fs::remove_file(marker).unwrap();
            assert!(!git(&root, &["rev-parse", "--verify", "HEAD"]).status.success());
        }
    }
}

fn verify_write_next(language: &str) -> &'static str {
    if language == "zh" {
        "请选择“检查”查看已写入的内容，然后再重试。"
    } else {
        "Choose “Check again” to see what was written before trying again."
    }
}

fn blocked_history_setup(host: &mut Host, language: &str, name: &str, size: egui::Vec2) -> PathBuf {
    host.app.preferences.language = language.into();
    let root = host.project(name);
    assert!(git(&root, &["init", "-q", "-b", "main"]).status.success());
    std::fs::write(root.join(".git/intcad-work-items"), b"blocked").unwrap();
    ui::new_project_baseline::open(&mut host.app, &root);
    enter_identity(host.app.new_project_baseline.as_mut().unwrap());
    settle_dialog(host, language, size);
    click_dialog(host, language, size, "dialog:ok");
    settle_dialog(host, language, size);
    assert_eq!(host.state()["workItemsSetupError"]["situation"], "busy");
    root
}

fn restart_and_finish_history(old_host: &Host, language: &str, root: &Path) {
    // The original test I/O blocker is independent of Git and must be removed separately.
    std::fs::remove_file(root.join(".git/intcad-work-items")).unwrap();
    let mut reopened = Host::reopen(Path::new(old_host.app.session.path.as_deref().unwrap()));
    finish_reopened_history(&mut reopened, language, root);
}

fn finish_reopened_history(host: &mut Host, language: &str, root: &Path) {
    assert!(!git(root, &["rev-parse", "--verify", "HEAD"]).status.success());
    let page = host.state();
    assert_eq!(page["workItems"]["baselineMissing"], true);
    assert!(page["workItemsSetupError"].is_null(), "the old process's transient error is gone");
    host.open_tickets_form("ticket_work_items_setup");
    enter_identity(host.app.new_project_baseline.as_mut().unwrap());
    let size = egui::vec2(1400.0, 1000.0);
    let (summary, next) = if language == "zh" {
        ("版本历史已开始设置，但尚未保存初始版本。", "请查看当前预览，然后选择“开始版本历史”。")
    } else {
        ("Version history was started, but the first version has not been saved.", "Review the preview, then choose “Start version history”.")
    };
    let output = settle_dialog(host, language, size);
    assert!(says(&output, summary));
    assert_summary_ink(&output, summary, ui::theme::Tokens::get().form_ink);
    assert_dialog_step(host, language, size, next, Some("dialog:ok"));
    assert_close_step(host, language, size);
    let page = host.state();
    assert!(page["workItemsSetupError"].is_null());
    assert_eq!(page["workItems"]["baselineMissing"], false);
    assert_eq!(git_text(root, &["rev-list", "--count", "HEAD"]), "1");
}

#[test]
fn new_project_fresh_setup_can_finish_history_started_before_restart() {
    for language in ["en", "zh"] {
        let mut host = Host::new();
        let root = host.project("HistoryStarted");
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["config", "--local", "user.name", "Test"],
            &["config", "--local", "user.email", "test@example.invalid"],
        ] {
            assert!(git(&root, args).status.success());
        }
        finish_reopened_history(&mut host, language, &root);
    }
}

#[test]
fn new_project_fresh_setup_recognizes_history_written_before_restart() {
    for language in ["en", "zh"] {
        let mut host = Host::new();
        let root = host.project("HistoryWritten");
        let plan = WorkItems::plan_init(&root).unwrap();
        WorkItems::apply_init_with_identity(&plan, Some(("Test", "test@example.invalid"))).unwrap();
        let head = git_text(&root, &["rev-parse", "HEAD"]);
        let mut host = Host::reopen(Path::new(host.app.session.path.as_deref().unwrap()));
        let state = host.state();
        assert_eq!(state["workItems"]["baselineMissing"], false);
        assert!(state["workItemsSetup"].is_null(), "the page does not offer setup after a completed write");
        ui::new_project_baseline::open(&mut host.app, &root);
        let size = egui::vec2(1400.0, 1000.0);
        let summary = if language == "zh" { "版本历史已就绪。" } else { "Version history is ready." };
        let output = settle_dialog(&mut host, language, size);
        assert!(says(&output, summary));
        assert_summary_ink(&output, summary, ui::theme::Tokens::get().form_ink);
        assert!(ui::scenario::handle_at("dialog:ok").is_none());
        assert_close_step(&mut host, language, size);
        assert_eq!(git_text(&root, &["rev-parse", "HEAD"]), head);
    }
}

#[test]
fn new_project_fresh_identity_setup_recognizes_identity_saved_before_restart() {
    for language in ["en", "zh"] {
        let mut host = Host::new();
        let root = host.project("IdentityWritten");
        let plan = WorkItems::plan_init(&root).unwrap();
        WorkItems::apply_init_with_identity(&plan, Some(("Test", "test@example.invalid"))).unwrap();
        WorkItems::set_local_identity(&root, "Saved Name", "saved@example.invalid").unwrap();
        let config = std::fs::read(root.join(".git/config")).unwrap();
        let mut reopened = Host::reopen(Path::new(host.app.session.path.as_deref().unwrap()));
        reopened.app.preferences.language = language.into();
        let page = reopened.state();
        assert_eq!(page["workItems"]["baselineMissing"], false);
        assert!(page["workItemsRecord"].is_null(), "reopening doesn't trigger an identity request");

        // Identity is requested only when needed for a write. Exercise that opportunity through
        // the same save/record flow a person reaches from the open design.
        reopened.app.session.execute("solid.box", &json!({"length": 2, "width": 3, "height": 4})).unwrap();
        assert!(ui::save_job::start(&mut reopened.app, "file.save", json!({})));
        ui::save_job::tick(&mut reopened.app, true);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while ui::save_job::record_busy(&reopened.app) {
            ui::save_job::tick_record(&mut reopened.app, false);
            assert!(std::time::Instant::now() < deadline, "the record worker did not finish");
            std::thread::yield_now();
        }
        let page = reopened.state();
        assert_eq!(page["workItemsRecord"]["status"], "recorded", "{page}");
        assert_ne!(page["workItemsRecord"]["identity"], true);
        assert_ne!(page["workItemsRecord"]["reason"]["action"], "identity");
        assert!(reopened.app.new_project_baseline.is_none());
        assert_eq!(std::fs::read(root.join(".git/config")).unwrap(), config);
        assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), "2");
    }
}

#[cfg(unix)]
#[test]
fn new_project_outdated_git_child() {
    fn directory_listing(root: &Path) -> BTreeSet<PathBuf> {
        let mut paths = BTreeSet::new();
        for entry in std::fs::read_dir(root).unwrap() {
            let entry = entry.unwrap();
            paths.insert(entry.path());
            if entry.file_type().unwrap().is_dir() {
                paths.extend(directory_listing(&entry.path()));
            }
        }
        paths
    }

    let Some(dir) = std::env::var_os("INTCAD_OLD_GIT_DIR").map(PathBuf::from) else { return };
    let marker = dir.join("old");
    let size = egui::vec2(1024.0, 720.0);
    for language in ["en", "zh"] {
        for (existing, changed_after_preview, os) in [
            (false, false, egui::os::OperatingSystem::Windows),
            (true, false, egui::os::OperatingSystem::Nix),
            (false, true, egui::os::OperatingSystem::Nix),
            (true, true, egui::os::OperatingSystem::Windows),
        ] {
            let mut host = Host::new();
            host.ctx.set_os(os);
            let root = host.project("OldGit");
            if existing {
                assert!(git(&root, &["init", "-q", "-b", "main"]).status.success());
                assert!(git(&root, &["add", "--all"]).status.success());
                // Keep the fixture's own commit from starting background maintenance during
                // the directory comparison.
                assert!(git(&root, &[
                    "-c", "maintenance.auto=false", "-c", "gc.auto=0",
                    "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                    "commit", "-qm", "baseline",
                ]).status.success());
            }
            let before = directory_listing(&root);
            let config_before = std::fs::read(root.join(".git/config")).ok();
            if !changed_after_preview {
                std::fs::write(&marker, "").unwrap();
            }
            ui::new_project_baseline::open(&mut host.app, &root);
            if changed_after_preview {
                let baseline = host.app.new_project_baseline.as_mut().unwrap();
                assert_eq!(baseline.identity_only(), existing);
                enter_identity(baseline);
                settle_dialog(&mut host, language, size);
                std::fs::write(&marker, "").unwrap();
                click_dialog(&mut host, language, size, "dialog:ok");
            }
            assert_eq!(directory_listing(&root), before, "nothing was created");
            assert_eq!(std::fs::read(root.join(".git/config")).ok(), config_before, "identity was not changed");
            assert_eq!(root.join(".git").exists(), existing);
            assert!(host.app.new_project_baseline.as_ref().unwrap().confirm_error.is_none());
            if existing && !changed_after_preview {
                host.app.preferences.language = language.into();
                let state = host.state();
                let notice = &state["workItems"]["error"];
                assert_eq!(notice["situation"], "git_too_old", "{state}");
                let (summary, next) = if language == "zh" {
                    ("已安装的 Git 版本过旧。", "请安装较新版本的 Git，然后重启 IntCAD。")
                } else {
                    ("The installed Git is too old.", "Install a newer version of Git, then restart IntCAD.")
                };
                assert_eq!(notice["summary"], summary);
                assert_eq!(notice["next"], next);
                assert!(notice["details"].as_str().unwrap().contains("2.25.9"));
            }
            assert_git_install_step(&mut host, language, GitInstallCase::Old, false, os);
            std::fs::remove_file(&marker).unwrap();
        }

        let mut host = Host::new();
        host.ctx.set_os(egui::os::OperatingSystem::Windows);
        let root = blocked_history_setup(&mut host, language, "OldGitDuringVerification", size);
        std::fs::write(&marker, "").unwrap();
        assert_dialog_step(&mut host, language, size, verify_write_next(language), Some("dialog:check_again"));
        assert_git_install_step(&mut host, language, GitInstallCase::Old, true, egui::os::OperatingSystem::Windows);
        std::fs::remove_file(&marker).unwrap();
        restart_and_finish_history(&host, language, &root);
    }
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
    assert_dialog_step(&mut host, language, egui::vec2(1400.0, 1000.0), next, Some("dialog:cancel"));
    assert!(host.app.new_project_baseline.is_none());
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
            "尚未创建版本历史。请查看当前预览，然后选择“开始版本历史”。",
            "开始版本历史",
        )
    } else {
        (
            "Another program is using this project. Nothing was lost.",
            "Choose “Check again” to see what was written before trying again.",
            "Check again",
            "No version history was created. Review the current preview, then choose “Start version history”.",
            "Start version history",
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
    let checked = assert_dialog_step(&mut host, language, size, next, Some("dialog:check_again")).unwrap();
    assert!(says(&checked, not_found), "{language}: checking again says nothing was written: {:?}", accessible_texts(&checked));
    assert!(says(&checked, action), "{language}: the result names the Create control");
    assert!(ui::scenario::handle_at("dialog:ok").is_some(), "{language}: the named Create control is on screen");
    no_recover(&checked);
    assert!(host.app.new_project_baseline.as_ref().unwrap().confirm_error.is_none(), "{language}: the failure is cleared");
    assert_eq!(host.state()["workItemsSetupError"], Value::Null, "{language}: the page's setup failure is cleared");
    assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(1.0), "{language}: Create is usable once");
    assert!(!git(&root, &["rev-parse", "--verify", "HEAD"]).status.success(), "{language}: checking again created no baseline");
    assert_eq!(git(&root, &["status", "--porcelain", "--untracked-files=all"]).stdout, status_before, "{language}: checking again changed no files");

    assert_dialog_step(&mut host, language, size, not_found, Some("dialog:ok"));
    let applied = host.app.new_project_baseline.as_ref().unwrap().applied.clone().expect("the retry applies the baseline");
    assert_eq!(applied.branch, "main", "{language}");
    assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), "1", "{language}: one baseline commit, no duplicate");
    assert_close_step(&mut host, language, size);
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
            "尚未创建版本历史。请查看当前预览，然后选择“开始版本历史”。",
            "检查",
            "开始版本历史",
        )
    } else {
        (
            "It still could not be checked. Choose “Check again” after fixing the cause.",
            "No version history was created. Review the current preview, then choose “Start version history”.",
            "Check again",
            "Start version history",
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
    let checked = assert_dialog_step(&mut host, language, size, still, Some("dialog:check_again")).unwrap();
    assert!(says(&checked, not_found), "{language}: the next check reports no version history was created: {:?}", accessible_texts(&checked));
    assert!(says(&checked, action), "{language}: the result names the Create control");
    assert!(ui::scenario::handle_at("dialog:ok").is_some(), "{language}: the named Create control is on screen");
    no_recover(&checked);
    assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(1.0), "{language}: Create is usable once");
    assert_eq!(host.state()["workItemsSetupError"], Value::Null, "{language}: the page's setup failure is cleared");
    assert_eq!(git(&root, &["status", "--porcelain", "--untracked-files=all"]).stdout, status_before, "{language}: checking again changed no files");
    std::fs::remove_file(root.join(".git").join("intcad-work-items")).unwrap();
    assert_dialog_step(&mut host, language, size, not_found, Some("dialog:ok"));
    assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), "1");
    assert_close_step(&mut host, language, size);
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
        says(&checked, "No version history was created. Review the current preview, then choose “Start version history”."),
        "Enter on Check again reports the readback: {:?}",
        accessible_texts(&checked)
    );
    assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(1.0), "Create is usable after the keyboard readback");
}

#[test]
fn new_project_collapsed_failure_tooltips_do_not_expose_raw_text() {
    let mut host = Host::new();
    let root = host.project("Tooltip");
    assert!(git(&root, &["init", "-q", "-b", "main"]).status.success());
    std::fs::write(root.join(".git").join("intcad-work-items"), b"blocked").unwrap();
    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    enter_identity(&mut baseline);
    host.app.new_project_baseline = Some(baseline);
    let size = egui::vec2(1400.0, 1000.0);
    settle_dialog(&mut host, "en", size);
    click_dialog(&mut host, "en", size, "dialog:ok");
    let collapsed = settle_dialog(&mut host, "en", size);
    assert!(ui::scenario::rect_of("dialog:details_text:baseline_confirm_error").is_none(), "the raw details stay folded");
    assert!(text_saying(&collapsed, "could not be used").is_none(), "the raw lock diagnostic is not visible while folded");
    no_recover(&collapsed);

    // The Technical details control's only configured hover text is its localized label. This
    // headless harness does not emit a separate tooltip node (the kit's backing tooltip has no
    // `kit:tooltip` geometry), so assert that hovering adds no raw wording to the accessibility
    // tree and that the control's own label is the only technical-details wording present.
    let at = ui::scenario::handle_at("dialog:details:baseline_confirm_error").expect("the details control is on screen");
    let mut tooltip_output = host.dialog_frame("en", size, vec![egui::Event::PointerMoved(at)]);
    let label = "Technical details (for reporting a problem)";
    for _ in 0..12 {
        tooltip_output = host.dialog_frame("en", size, Vec::new());
    }
    let hovered = accessible_texts(&tooltip_output);
    assert_eq!(
        hovered.iter().filter(|text| text.as_str() == label).count(),
        1,
        "the headless harness emits no separate tooltip node; the control label is the only hover wording: {hovered:?}"
    );
    assert!(
        hovered.iter().all(|text| !text.contains("could not be used") && !text.contains("Recover")),
        "hovering adds no raw diagnostic: {hovered:?}"
    );

    // Footer buttons have no raw hover text either.
    for handle in ["dialog:ok", "dialog:cancel"] {
        let at = ui::scenario::handle_at(handle).expect("the footer button is on screen");
        host.dialog_frame("en", size, vec![egui::Event::PointerMoved(at)]);
        let output = host.dialog_frame("en", size, Vec::new());
        let texts = accessible_texts(&output);
        assert!(
            texts.iter().all(|text| !text.contains("could not be used") && !text.contains("Recover")),
            "{handle} exposes no technical hover text: {texts:?}"
        );
        assert!(ui::scenario::rect_of("kit:tooltip").is_none(), "{handle} has no hover tooltip");
    }
}

#[test]
fn baseline_dialog_at_1024x720_keeps_long_technical_details_scrollable() {
    let mut host = Host::new();
    // Git reports the configuration value in the refusal; no long filesystem path or wrapper
    // is needed, and Work Items rejects the filter before it could run.
    let root = host.project("LongDetails");
    assert!(git(&root, &["init", "-q", "-b", "main"]).status.success());
    let value = "layout-only diagnostic\n".repeat(120);
    assert!(git(&root, &["config", "--local", "filter.layout.smudge", &value]).status.success());
    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    enter_identity(&mut baseline);
    host.app.new_project_baseline = Some(baseline);

    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 720.0));
    settle_dialog(&mut host, "en", screen.size());
    click_dialog(&mut host, "en", screen.size(), "dialog:ok");
    settle_dialog(&mut host, "en", screen.size());
    let raw = host
        .app
        .new_project_baseline
        .as_ref()
        .and_then(|baseline| baseline.confirm_error.as_ref())
        .expect("the real configuration refusal leaves a failure")
        .details()
        .to_owned();
    assert!(raw.chars().count() >= 2_000, "the real diagnostic is long enough: {}", raw.chars().count());
    assert!(raw.contains('\n'), "the real diagnostic is multi-line");
    let shown = accessible_texts(&host.dialog_frame("en", screen.size(), Vec::new()));
    assert!(shown.iter().any(|text| text == "This project cannot be used for Work Items."), "{shown:?}");
    assert!(shown.iter().any(|text| text == "Choose “Check again” to see what was written before trying again."), "{shown:?}");
    assert_eq!(ui::scenario::count_of("dialog:ok:enabled"), Some(0.0), "Create is disabled while the write is unchecked");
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
    click_dialog(&mut host, "en", screen.size(), "dialog:details:baseline_confirm_error");
    assert_dialog_step(
        &mut host, "en", screen.size(), "Choose “Check again” to see what was written before trying again.",
        Some("dialog:check_again"),
    );
    assert!(!git(&root, &["rev-parse", "--verify", "HEAD"]).status.success());
}

#[test]
fn new_project_direct_confirm_refuses_a_stale_plan_after_a_real_failure() {
    let mut host = Host::new();
    let root = host.project("StaleDirectConfirm");
    assert!(git(&root, &["init", "-q", "-b", "main"]).status.success());
    let blocker = root.join(".git").join("intcad-work-items");
    std::fs::write(&blocker, b"blocked").unwrap();
    let mut baseline = ui::new_project_baseline::Baseline::new(&root);
    enter_identity(&mut baseline);
    host.app.new_project_baseline = Some(baseline);
    let size = egui::vec2(1400.0, 1000.0);
    settle_dialog(&mut host, "en", size);
    click_dialog(&mut host, "en", size, "dialog:ok");
    settle_dialog(&mut host, "en", size);

    // Once the blocker is gone the plan could write again. The API guard itself must refuse,
    // independently of the disabled dialog button.
    std::fs::remove_file(blocker).unwrap();
    let baseline = host.app.new_project_baseline.as_mut().unwrap();
    assert!(baseline.plan.is_some());
    assert!(baseline.confirm().unwrap_err().details().contains("check again"));
    // The guard also applies when the write was known to land. This assignment isolates the
    // direct API guard; the separate, real applied-unread dialog fixture needs a Git wrapper.
    baseline.confirm_state = ui::new_project_baseline::ConfirmState::AppliedUnread;
    assert!(baseline.confirm().unwrap_err().details().contains("check again"));
    assert!(!git(&root, &["rev-parse", "--verify", "HEAD"]).status.success());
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
    host.open_tickets_form("ticket_work_items_setup");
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

    host.open_tickets_form("ticket_work_items_setup");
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
    let global_owner = Temp::new("identity-mode");
    let global = global_owner.join("gitconfig");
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
    host.open_tickets_form("ticket_work_items_identity");
    let mut baseline = host.app.new_project_baseline.take().expect("the identity form opens");
    assert!(baseline.needs_identity);
    baseline.name = "Local Person".into();
    for bad in ["local", "local@", "@example.invalid", "a@b@c"] {
        baseline.email = bad.into();
        assert!(!baseline.ready(), "{bad:?} is not an email address");
    }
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
    host.open_tickets_form("ticket_work_items_identity");
    let mut baseline = host.app.new_project_baseline.take().expect("the identity form opens");
    assert!(baseline.needs_identity);
    assert!(!baseline.ready(), "the form cannot confirm without a repository");
    baseline.name = "No History".into();
    baseline.email = "no-repo@example.invalid".into();
    let error = baseline.confirm().unwrap_err();
    assert!(error.contains("no Git repository") || error.contains("version history"), "{error}");
    assert!(!no_repo.join(".git").exists(), "identity mode never creates a repository");
    assert!(!git(&no_repo, &["config", "--local", "user.name"]).status.success(), "no identity is written without a repository");
    assert_eq!(std::fs::read(&global).unwrap(), before, "the global configuration is untouched");
}

#[test]
fn new_project_detached_identity_is_saved_without_a_branch_result() {
    let global_owner = Temp::new("detached-identity");
    let global = global_owner.join("gitconfig");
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
    let fake_owner = Temp::new("broken-git");
    let fake = fake_owner.to_path_buf();
    std::fs::create_dir_all(fake.join("git")).unwrap();
    let parent_owner = Temp::new("broken-git-root");
    let parent = parent_owner.to_path_buf();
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
