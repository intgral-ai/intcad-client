//! T3: a save in a Work Items project records one local commit through the adoption path,
//! without changing the document, its undo history or its dirty state. Real Git; a headless
//! native owner. The Work Items page's record status, saved-changes banner and narrow IPC
//! routes are exercised through the same host functions the WebView calls.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use intcad_entitlement::Refusal;
use intcad_project::work_items::{Actor, CreateDraft, WorkItems};
use serde_json::{Value, json};
use solidcraft_engine::Session;
use solidcraft_ui_egui::{self as ui, account::{AccountPort, AccountView, DeleteAccountGuide, DeviceCode, OwnModelView}};

use super::SolveApp;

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

/// An account port that reports one explicit lifecycle event on demand.
struct LifecycleAccount(std::sync::Arc<std::sync::Mutex<Option<ui::account::LifecycleEvent>>>);

impl AccountPort for LifecycleAccount {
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
    fn take_lifecycle_event(&mut self) -> Option<ui::account::LifecycleEvent> { self.0.lock().unwrap().take() }
}

struct Host {
    app: SolveApp,
    ctx: egui::Context,
    root: PathBuf,
    design: PathBuf,
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Host {
    fn new(label: &str) -> Self {
        Self::with_identity(label, true, true)
    }

    fn signed_out(label: &str) -> Self {
        Self::with_identity(label, true, false)
    }

    fn with_identity(label: &str, identity: bool, signed_in: bool) -> Self {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "intcad-record-host-{label}-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        let git = |args: &[&str]| {
            let output = std::process::Command::new("git").current_dir(&root).args(args).output().unwrap();
            assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
            output
        };
        git(&["init", "-qb", "main"]);
        if identity {
            git(&["config", "user.name", "Work Items Record Test"]);
            git(&["config", "user.email", "record@example.invalid"]);
        }
        git(&["config", "gc.auto", "0"]);
        git(&["config", "maintenance.auto", "false"]);
        let design = root.join("Box.sc");
        let mut session = Session::default();
        session.execute("solid.box", &json!({"length": 2, "width": 3, "height": 4})).unwrap();
        std::fs::write(&design, solidcraft_engine::io::write_design(&session.doc)).unwrap();
        std::fs::write(root.join("notes.txt"), b"baseline notes\n").unwrap();
        intcad_project::project::attach(&design).unwrap();
        git(&["add", "-A"]);
        if identity {
            git(&["commit", "-qm", "baseline"]);
        } else {
            git(&["-c", "user.name=Baseline", "-c", "user.email=baseline@example.invalid", "commit", "-qm", "baseline"]);
        }
        session.path = Some(design.to_string_lossy().into_owned());
        session.mark_saved();
        let mut app = SolveApp::new(session, Default::default());
        if signed_in {
            app.account = ui::account::State::with_port(Box::new(Account));
        }
        app.home.open = false;
        app.preferences.part_tickets = true;
        app.preferences.right_rail = true;
        app.preferences.right_rail_open = "tickets".into();
        ui::tickets::set_host(&mut app, true);
        ui::tickets::pass_host(&mut app);
        let ctx = egui::Context::default();
        ui::fonts::setup_bundled_fonts(&ctx);
        Self { app, ctx, root, design }
    }

    fn git_text(&self, args: &[&str]) -> String {
        let output = std::process::Command::new("git").current_dir(&self.root).args(args).output().unwrap();
        assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    /// Draw the real desktop content, so a window's own action dispatch runs.
    fn frame(&mut self, events: Vec<egui::Event>) {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 1000.0))),
            events,
            ..Default::default()
        };
        let mut output = self.ctx.run_ui(raw, |ui| crate::content_ui(&mut self.app, ui));
        output.textures_delta.clear();
    }

    /// Press the open window's OK action as the person does, not `confirm()` behind its back.
    fn click_dialog_ok(&mut self) {
        self.frame(vec![]);
        self.frame(vec![]);
        let at = ui::scenario::handle_at("dialog:ok").expect("the window's OK button is laid out");
        for event in [
            egui::Event::PointerMoved(at),
            egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() },
            egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() },
        ] {
            self.frame(vec![event]);
        }
    }

    fn head(&self) -> String { self.git_text(&["rev-parse", "HEAD"]) }
    fn count(&self) -> usize { self.git_text(&["rev-list", "--count", "HEAD"]).parse().unwrap() }
    fn relative(&self) -> String { self.design.strip_prefix(&self.root).unwrap().to_string_lossy().into_owned() }

    fn save(&mut self, command: &'static str, params: Value) {
        if ui::save_job::start(&mut self.app, command, params) {
            ui::save_job::tick(&mut self.app, true);
        }
        self.wait_record();
    }

    fn wait_record(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            ui::save_job::tick_record(&mut self.app, false);
            if !ui::save_job::record_busy(&self.app) {
                break;
            }
            assert!(Instant::now() < deadline, "the record worker did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn state(&mut self) -> Value {
        ui::tickets::pass_host(&mut self.app);
        serde_json::from_str(&ui::tickets::page_state(&mut self.app)).unwrap()
    }

    fn context(&mut self) -> String {
        self.state()["workItemsContext"].as_str().unwrap().to_string()
    }

    fn send(&mut self, payload: Value) -> Result<(), String> {
        ui::tickets::receive(&mut self.app, &self.ctx, &payload.to_string())
    }

    fn change_design(&mut self) {
        self.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    }

    fn commit_paths(&self, commit: &str) -> Vec<String> {
        self.git_text(&["diff-tree", "--no-commit-id", "-r", "--name-only", commit])
            .lines().map(str::to_string).collect()
    }

    fn show_bytes(&self, spec: &str) -> Vec<u8> {
        let output = std::process::Command::new("git").current_dir(&self.root).args(["show", spec]).output().unwrap();
        assert!(output.status.success(), "git show {spec}: {}", String::from_utf8_lossy(&output.stderr));
        output.stdout
    }

    /// Replace the signed-in account the window reads; `None` signs out.
    fn set_account(&mut self, label: Option<&str>) {
        let view = match label {
            Some(label) => AccountView { signed_in: true, account_label: Some(label.into()), ..AccountView::signed_out() },
            None => AccountView::signed_out(),
        };
        self.app.account = ui::account::State::with_port(Box::new(WindowAccount(
            std::sync::Arc::new(std::sync::Mutex::new(view)),
        )));
    }

    /// One real ticket on its task branch: the item id and the branch tip.
    fn create_ticket(&self) -> (String, String) {
        let store = WorkItems::open(&self.root).unwrap();
        let created = store.create_as(
            &Actor::human("test").unwrap(),
            CreateDraft { kind: "ticket".into(), title: "Window work history".into(), ..Default::default() },
        ).unwrap();
        (created.item.id, created.commit)
    }

    /// Open a real read-only history preview for the ticket and wait for its receipts.
    fn open_ticket_history(&mut self, item: &str, tip: &str) -> Value {
        let context = self.context();
        self.send(json!({"type": "ticket_work_items_refresh", "context": context})).unwrap();
        let context = self.context();
        self.send(json!({"type": "ticket_work_items_open", "context": context, "id": item})).unwrap();
        self.send(json!({"type": "ticket_work_items_history_targets", "context": context, "item": item})).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            ui::tickets::poll_background(&mut self.app, &self.ctx);
            let state = self.state();
            let targets = &state["workItems"]["detail"]["historyTargets"];
            if targets["status"] == "ready" {
                let target = format!("refs/heads/task/{item}");
                assert!(targets["branches"].as_array().is_some_and(|branches| branches.iter().any(|branch| {
                    branch["reference"] == target && branch["tip"] == tip
                })), "the ticket task branch is a history target: {state}");
                self.send(json!({
                    "type": "ticket_work_items_history_read", "context": context, "item": item,
                    "target": target, "tip": tip,
                })).unwrap();
                break;
            }
            assert!(Instant::now() < deadline, "the history targets did not finish: {state}");
            std::thread::sleep(Duration::from_millis(5));
        }
        loop {
            ui::tickets::poll_background(&mut self.app, &self.ctx);
            let state = self.state();
            let history = &state["workItems"]["history"];
            // A real read-only history view: receipts when the branch has deliveries, empty
            // when the task branch has none. Both are the page's open history state.
            if !history.is_null() && history["status"] != "pending" {
                return state;
            }
            assert!(Instant::now() < deadline, "the history view did not finish: {state}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

struct WindowAccount(std::sync::Arc<std::sync::Mutex<AccountView>>);

impl AccountPort for WindowAccount {
    fn view(&self) -> AccountView { self.0.lock().unwrap().clone() }
    fn refresh_status(&mut self) -> Result<AccountView, Refusal> { Ok(self.view()) }
    fn delete_account_guide(&self) -> DeleteAccountGuide { DeleteAccountGuide { help_url: "", steps: &[] } }
    fn own_model_view(&self) -> Option<OwnModelView> { None }
    fn begin_device_code(&self) -> Result<DeviceCode, Refusal> { unreachable!() }
    fn sign_in(&mut self) -> Result<(), Refusal> { unreachable!() }
    fn sign_out(&mut self) -> Result<(), Refusal> { unreachable!() }
    fn switch_account(&mut self) -> Result<(), Refusal> { unreachable!() }
    fn take_lifecycle_event(&mut self) -> Option<ui::account::LifecycleEvent> { None }
}

#[test]
fn record_ctrl_s_save_commits_the_saved_design_without_touching_the_document() {
    let mut host = Host::new("ctrl-s");
    let base = host.count();
    let undo = host.app.session.undo.len();
    let features = host.app.session.doc.features.len();
    host.change_design();
    let undo_after_change = host.app.session.undo.len();
    assert!(undo_after_change > undo);

    host.save("file.save", json!({}));

    assert_eq!(host.count(), base + 1, "one commit on the open branch");
    assert_eq!(host.commit_paths("HEAD"), vec![host.relative()], "exactly the design path");
    let state = host.state();
    assert_eq!(state["workItemsRecord"]["status"], "recorded", "{state}");
    assert_eq!(state["workItemsRecord"]["commit"], host.head());
    assert!(host.app.status.as_ref().is_some_and(|(text, _, error)| !*error && text.contains("Recorded locally")),
        "{:?}", host.app.status);
    assert!(!host.app.session.is_dirty(), "the save still leaves the design saved");
    assert_eq!(host.app.session.undo.len(), undo_after_change, "record never edits undo history");
    assert_eq!(host.app.session.doc.features.len(), features + 1);
    assert_eq!(host.git_text(&["status", "--porcelain", "--untracked-files=no"]), "");
}

#[test]
fn record_save_as_into_the_project_records_and_outside_records_nothing() {
    let mut host = Host::new("save-as");
    let base = host.count();
    let second = host.root.join("Other.sc");
    host.save("file.save_as", json!({"path": second.to_string_lossy(), "overwrite": true}));
    assert_eq!(host.count(), base + 1);
    assert_eq!(host.commit_paths("HEAD"), vec!["Other.sc".to_string()]);
    assert_eq!(host.state()["workItemsRecord"]["status"], "recorded");

    let mut outside_host = Host::new("outside");
    let outside_root = outside_host
        .root
        .parent()
        .unwrap()
        .join(format!("intcad-record-outside-{}-{}", std::process::id(), outside_host.root.file_name().unwrap().to_string_lossy()));
    std::fs::create_dir_all(&outside_root).unwrap();
    let outside = outside_root.join("Free.sc");
    let before = outside_host.count();
    outside_host.save("file.save_as", json!({"path": outside.to_string_lossy(), "overwrite": true}));
    assert_eq!(outside_host.count(), before, "a save outside Work Items records nothing");
    assert!(ui::save_job::record_status(&outside_host.app).is_none(), "no extra record status outside a repository");
    let _ = std::fs::remove_dir_all(&outside_root);
}

#[test]
fn record_two_quick_saves_never_lose_the_last_save() {
    let mut host = Host::new("two-saves");
    let base = host.count();
    host.change_design();
    assert!(ui::save_job::start(&mut host.app, "file.save", json!({})));
    ui::save_job::tick(&mut host.app, true);
    // Start the second save before waiting for the first record: at least one is still queued.
    host.change_design();
    assert!(ui::save_job::start(&mut host.app, "file.save", json!({})));
    ui::save_job::tick(&mut host.app, true);
    host.wait_record();

    let count = host.count();
    assert!(count >= base + 1, "at least the last save is recorded");
    assert!(count <= base + 2, "each save records at most one commit");
    let bytes = std::fs::read(&host.design).unwrap();
    assert_eq!(host.show_bytes(&format!("HEAD:{}", host.relative())), bytes, "the final branch tree holds the final file");
    assert_eq!(host.git_text(&["status", "--porcelain", "--untracked-files=no"]), "");
    assert_eq!(host.state()["workItemsRecord"]["status"], "recorded");
}

#[test]
fn record_two_snapshots_in_flight_record_the_last_save() {
    let mut host = Host::new("two-snapshots");
    let base = host.count();
    // One snapshot for bytes changed outside the save path...
    let mut first_doc = host.app.session.scratch();
    first_doc.execute("solid.sphere", &json!({"diameter": 5})).unwrap();
    std::fs::write(&host.design, solidcraft_engine::io::write_design(&first_doc.doc)).unwrap();
    let first = intcad_project::work_items::snapshot_saved(std::path::Path::new(&host.design))
        .unwrap().expect("the changed design is a saved snapshot");
    ui::save_job::after_save(&mut host.app, Some(Ok(first)));
    // ...and a second save before that record has reported: it may queue behind or supersede
    // the first, but the last save must be the bytes recorded on the branch.
    host.change_design();
    assert!(ui::save_job::start(&mut host.app, "file.save", json!({})));
    ui::save_job::tick(&mut host.app, true);
    host.wait_record();
    let count = host.count();
    assert!((base + 1..=base + 2).contains(&count), "one or two commits, never a lost save: {count}");
    let bytes = std::fs::read(&host.design).unwrap();
    assert_eq!(host.show_bytes(&format!("HEAD:{}", host.relative())), bytes, "the last save is in the branch tree");
    assert_eq!(host.state()["workItemsRecord"]["status"], "recorded");
}

#[test]
fn record_status_and_banner_follow_the_open_design_in_one_project() {
    let mut host = Host::new("scope");
    // Scan the banner for the first design.
    host.frame(vec![]);
    let base = std::fs::read(&host.design).unwrap();
    // A tracked modification appears and another design in the same project is opened.
    let mut changed = host.app.session.scratch();
    changed.execute("solid.sphere", &json!({"diameter": 5})).unwrap();
    std::fs::write(&host.design, solidcraft_engine::io::write_design(&changed.doc)).unwrap();
    let other = host.root.join("Other.sc");
    std::fs::write(&other, &base).unwrap();
    host.app.session.path = Some(other.to_string_lossy().into_owned());
    host.frame(vec![]);
    let relative = host.relative();
    let state = host.state();
    assert!(state["workItemsUnrecorded"]["paths"].as_array().unwrap()
        .iter().any(|path| path == &relative), "the banner rescans for the new open design: {state}");

    // A record status belongs to the design whose save produced it, not to the whole project.
    host.app.session.path = Some(host.design.to_string_lossy().into_owned());
    host.change_design();
    host.save("file.save", json!({}));
    assert!(ui::save_job::record_status(&host.app).is_some(), "the save recorded a status");
    assert!(ui::save_job::record_page(&host.app).is_some());
    host.app.session.path = Some(host.root.join("Other.sc").to_string_lossy().into_owned());
    assert!(ui::save_job::record_page(&host.app).is_none(), "another design in the project does not inherit the save status");
}

#[test]
fn record_page_state_clears_on_an_account_lifecycle() {
    let mut host = Host::new("lifecycle");
    host.change_design();
    host.save("file.save", json!({}));
    assert!(ui::save_job::record_status(&host.app).is_some());
    let event = std::sync::Arc::new(std::sync::Mutex::new(Some(ui::account::LifecycleEvent::AccountSwitched)));
    host.app.account = ui::account::State::with_port(Box::new(LifecycleAccount(event)));
    host.app.drain_account_lifecycle();
    assert!(ui::save_job::record_status(&host.app).is_none(), "an account change clears the record page state");
    assert!(host.state()["workItemsRecord"].is_null(), "the page no longer shows the previous account's record status");
}

#[test]
fn record_failure_keeps_the_save_and_retry_records_after_the_other_change_is_removed() {
    let mut host = Host::new("failure");
    let base = host.count();
    let notes = host.root.join("notes.txt");
    let baseline_notes = std::fs::read(&notes).unwrap();
    std::fs::write(&notes, b"unrelated change\n").unwrap();
    host.change_design();
    host.save("file.save", json!({}));

    assert!(!host.app.session.is_dirty(), "the save itself succeeded");
    assert!(host.app.session.log.iter().any(|line| line.contains("Save")), "{:?}", host.app.session.log);
    assert_eq!(host.count(), base, "nothing was recorded while another tracked file was modified");
    let state = host.state();
    assert_eq!(state["workItemsRecord"]["status"], "notRecorded", "{state}");
    let reason = state["workItemsRecord"]["reason"].as_str().unwrap();
    assert!(reason.contains("notes.txt"), "{reason}");
    assert_eq!(state["workItemsRecord"]["retryable"], true);
    // Only tracked regular native designs are proposed for adoption; the unrelated notes file
    // blocks the record by name but is never listed as adoptable.
    assert_eq!(state["workItemsUnrecorded"]["paths"], json!([host.relative()]), "{state}");
    assert!(!ui::tickets::work_items_unrecorded(&host.app).contains(&"notes.txt".to_string()));

    std::fs::write(&notes, baseline_notes).unwrap();
    ui::save_job::retry_record(&mut host.app).unwrap();
    host.wait_record();
    assert_eq!(host.count(), base + 1, "Retry records after the other change is fixed");
    assert_eq!(host.commit_paths("HEAD"), vec![host.relative()]);
}

#[test]
fn record_snapshot_refusal_keeps_the_save_and_shows_saved_not_recorded() {
    let mut host = Host::new("snapshot-limit");
    let head = host.head();
    // The save worker takes the snapshot before reporting the save. If the bytes grow past the
    // design limit in between, `snapshot_saved` refuses them with `Err(UnsafeFile)`; the window
    // must show the save as made and the record as refused, never the save as failed.
    let reason = format!("`{}` is larger than the configured design limit", host.relative());
    ui::save_job::after_save(&mut host.app, Some(Err(reason.clone())));

    let status = ui::save_job::record_status(&host.app).expect("a record attempt was reported");
    assert_eq!(status.path.as_deref(), host.design.to_str());
    match &status.view {
        ui::save_job::RecordStateView::NotRecorded { reason: got, retryable, identity } => {
            assert_eq!(got, &reason);
            assert!(retryable, "a later save may be recorded after the design shrinks");
            assert!(!identity);
        }
        other => panic!("{other:?}"),
    }
    let state = host.state();
    assert_eq!(state["workItemsRecord"]["status"], "notRecorded", "{state}");
    assert_eq!(state["workItemsRecord"]["reason"], reason, "{state}");
    assert!(!host.app.session.is_dirty(), "the save itself stays made");
    assert!(host.app.status.as_ref().is_some_and(|(_, _, error)| !*error),
        "not a failed save: {:?}", host.app.status);
    assert_eq!(host.head(), head, "no commit was attempted");
}

#[test]
fn record_missing_identity_offers_the_identity_form_and_records_after_it() {
    let global = std::env::temp_dir().join(format!("intcad-record-identity-{}", std::process::id()));
    std::fs::create_dir_all(&global).unwrap();
    let global = global.join("gitconfig");
    std::fs::write(&global, "").unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "assistant_web::work_items_record_tests::record_missing_identity_child", "--nocapture", "--test-threads=1"])
        .env("INTCAD_RECORD_IDENTITY_CHILD", "1")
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
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"), "{}", String::from_utf8_lossy(&output.stdout));
}

#[test]
fn record_missing_identity_child() {
    if std::env::var_os("INTCAD_RECORD_IDENTITY_CHILD").is_none() {
        return;
    }
    let global = PathBuf::from(std::env::var_os("GIT_CONFIG_GLOBAL").expect("the parent names an empty global configuration"));
    let before = std::fs::read(&global).unwrap();
    let mut host = Host::with_identity("identity", false, true);
    let base = host.count();
    host.change_design();
    host.save("file.save", json!({}));
    assert_eq!(host.count(), base, "no identity means no commit");

    let state = host.state();
    assert_eq!(state["workItemsRecord"]["status"], "notRecorded", "{state}");
    assert_eq!(state["workItemsRecord"]["identity"], true, "{state}");
    let reason = state["workItemsRecord"]["reason"].as_str().unwrap();
    assert!(reason.to_ascii_lowercase().contains("identity"), "{reason}");

    // The page's identity action opens the form; its OK button (the real window action) writes
    // the repository-local identity and retries the record by itself.
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_identity","context":context})).unwrap();
    {
        let baseline = host.app.new_project_baseline.as_mut().expect("the identity form is open");
        assert!(baseline.identity_only() && baseline.needs_identity);
        assert!(!baseline.ready(), "the form waits for both fields");
        baseline.name = "Local Person".into();
        baseline.email = "local@example.invalid".into();
        assert!(baseline.ready());
    }
    host.click_dialog_ok();
    host.wait_record();

    assert_eq!(host.count(), base + 1, "the pending save records after the window's identity OK");
    assert_eq!(host.git_text(&["config", "--local", "user.name"]), "Local Person");
    assert_eq!(host.git_text(&["config", "--local", "user.email"]), "local@example.invalid");
    assert_eq!(std::fs::read(&global).unwrap(), before, "the global configuration is untouched");
    assert_eq!(host.state()["workItemsRecord"]["status"], "recorded");

    // A new untracked design has no banner entry, so only this save's retry can record it.
    let mut new_design = Host::with_identity("identity-new-design", false, true);
    let new_base = new_design.count();
    let added = new_design.root.join("New.sc");
    new_design.change_design();
    new_design.save("file.save_as", json!({"path": added.to_string_lossy(), "overwrite": true}));
    assert_eq!(new_design.count(), new_base, "no identity means no commit for the new design");
    assert_eq!(new_design.state()["workItemsRecord"]["identity"], true);
    let context = new_design.context();
    new_design.send(json!({"type":"ticket_work_items_identity","context":context})).unwrap();
    {
        let baseline = new_design.app.new_project_baseline.as_mut().expect("the identity form is open");
        baseline.name = "Local Person".into();
        baseline.email = "local@example.invalid".into();
    }
    new_design.click_dialog_ok();
    new_design.wait_record();
    assert_eq!(new_design.count(), new_base + 1, "the new untracked design records after identity");
    assert!(new_design.commit_paths("HEAD").contains(&"New.sc".to_string()), "{:?}", new_design.commit_paths("HEAD"));

    // A signed-out person may still set the repository-local identity and record a save whose
    // snapshot was already taken: neither needs the account.
    let mut signed_out = Host::with_identity("identity-signed-out", false, false);
    let signed_out_base = signed_out.count();
    signed_out.change_design();
    signed_out.save("file.save", json!({}));
    assert_eq!(signed_out.state()["workItemsRecord"]["identity"], true);
    let context = signed_out.context();
    signed_out.send(json!({"type":"ticket_work_items_identity","context":context})).unwrap();
    {
        let baseline = signed_out.app.new_project_baseline.as_mut().expect("the identity form opens signed out");
        baseline.name = "Signed Out Person".into();
        baseline.email = "signed-out@example.invalid".into();
    }
    signed_out.click_dialog_ok();
    signed_out.wait_record();
    assert_eq!(signed_out.count(), signed_out_base + 1, "the snapshot's record retries signed out");
    assert_eq!(signed_out.state()["workItemsRecord"]["status"], "recorded");
}

#[test]
fn record_reopen_banner_lists_saved_changes_and_record_now_commits() {
    let mut host = Host::new("banner");
    let base = host.count();
    // A design written outside the app (a crash between save and record has the same shape).
    let mut changed = host.app.session.scratch();
    changed.execute("solid.sphere", &json!({"diameter": 5})).unwrap();
    std::fs::write(&host.design, solidcraft_engine::io::write_design(&changed.doc)).unwrap();
    let file_before = std::fs::read(&host.design).unwrap();

    let state = host.state();
    assert_eq!(state["workItemsUnrecorded"]["paths"], json!([host.relative()]), "{state}");
    assert!(ui::tickets::work_items_unrecorded(&host.app).contains(&host.relative()));

    let context = host.context();
    host.send(json!({"type":"ticket_work_items_record_inspect","context":context})).unwrap();
    let state = host.state();
    let entry = &state["workItemsUnrecorded"]["inspect"][0];
    assert_eq!(entry["path"], host.relative());
    assert_ne!(entry["base"], Value::Null);
    assert_ne!(entry["current"], Value::Null);
    assert_ne!(entry["base"], entry["current"], "the inspected blobs differ");
    assert_eq!(host.count(), base, "Inspect writes nothing");
    assert_eq!(std::fs::read(&host.design).unwrap(), file_before);

    host.send(json!({"type":"ticket_work_items_record_now","context":context})).unwrap();
    host.wait_record();
    assert_eq!(host.count(), base + 1, "Record now adopts the current bytes");
    assert_eq!(host.commit_paths("HEAD"), vec![host.relative()]);
    let state = host.state();
    assert!(state["workItemsUnrecorded"]["paths"].as_array().unwrap().is_empty(), "{state}");
    assert!(ui::tickets::work_items_unrecorded(&host.app).is_empty());
    assert_eq!(state["workItemsRecord"]["status"], "recorded");
}

#[test]
fn record_interrupted_adoption_journal_is_recovered_without_a_second_commit() {
    let mut host = Host::new("journal");
    let base = host.count();
    let git = intcad_project::work_items::Git::open(&host.root).unwrap();
    let head = host.head();
    let old_object = git.text(&["rev-parse", &format!("HEAD:{}", host.relative())]).unwrap();
    let mut changed = host.app.session.scratch();
    changed.execute("solid.sphere", &json!({"diameter": 6})).unwrap();
    let bytes = solidcraft_engine::io::write_design(&changed.doc);
    std::fs::write(&host.design, &bytes).unwrap();
    let object = git.write_blob(&bytes).unwrap();
    let journal = json!({
        "kind": "adoption",
        "action": "adoptiontest",
        "branch": "main",
        "base": head,
        "commit": null,
        "tree": null,
        "paths": [{
            "path": host.relative(),
            "new_sha256": sha256_hex(&bytes),
            "old_exists": true,
            "object": object,
            "old_object": old_object,
            "old_mode": "100644",
        }],
        "started_unix_nanos": 0,
    });
    let journal_dir = git.private("journal").unwrap();
    std::fs::write(journal_dir.join("adoptiontest.json"), serde_json::to_vec(&journal).unwrap()).unwrap();

    let state = host.state();
    assert_eq!(state["workItemsUnrecorded"]["paths"], json!([host.relative()]), "{state}");
    assert!(state["workItemsUnrecorded"]["manual"].as_array().unwrap().is_empty(), "{state}");
    assert!(!journal_dir.join("adoptiontest.json").exists(), "recover finished the journal");
    assert_eq!(host.count(), base, "recovery never makes a second commit");
    assert!(ui::save_job::record_status(&host.app).is_none(), "recovery is not a save status");

    let context = host.context();
    host.send(json!({"type":"ticket_work_items_record_now","context":context})).unwrap();
    host.wait_record();
    assert_eq!(host.count(), base + 1);
    assert_eq!(host.commit_paths("HEAD"), vec![host.relative()]);
}

#[test]
fn record_third_result_editor_save_never_records() {
    let mut host = Host::new("third-editor");
    let base = host.count();
    let scratch = host.root.join("Scratch.sc");
    let mut session = host.app.session.scratch();
    session.execute("solid.box", &json!({"length": 8, "width": 8, "height": 8})).unwrap();
    std::fs::write(&scratch, solidcraft_engine::io::write_design(&session.doc)).unwrap();
    host.app.session.path = Some(scratch.to_string_lossy().into_owned());
    host.app.session.mark_saved();
    host.app.bind_work_item_editor(scratch.to_string_lossy().into_owned());
    host.save("file.save", json!({}));
    assert_eq!(host.count(), base, "the third-result editor's scratch model never records");
    assert!(ui::save_job::record_status(&host.app).is_none());
}

#[test]
fn record_page_ipc_requires_a_signed_in_host_and_record_now_records() {
    let mut signed_out = Host::signed_out("ipc-out");
    let mut changed = signed_out.app.session.scratch();
    changed.execute("solid.sphere", &json!({"diameter": 3})).unwrap();
    std::fs::write(&signed_out.design, solidcraft_engine::io::write_design(&changed.doc)).unwrap();
    let context = signed_out.context();
    let base = signed_out.count();
    let error = signed_out.send(json!({"type":"ticket_work_items_record_now","context":context})).unwrap_err();
    assert!(error.contains("sign in"), "{error}");
    let error = signed_out.send(json!({"type":"ticket_work_items_record_retry","context":context})).unwrap_err();
    assert!(error.contains("sign in"), "{error}");
    signed_out.wait_record();
    assert_eq!(signed_out.count(), base, "a signed-out page cannot record");

    let mut host = Host::new("ipc-in");
    let base = host.count();
    let mut changed = host.app.session.scratch();
    changed.execute("solid.sphere", &json!({"diameter": 3})).unwrap();
    std::fs::write(&host.design, solidcraft_engine::io::write_design(&changed.doc)).unwrap();
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_record_now","context":context})).unwrap();
    host.wait_record();
    assert_eq!(host.count(), base + 1);
    assert_eq!(host.state()["workItemsRecord"]["status"], "recorded");
}

#[test]
fn recovery_wait_is_visible_and_can_be_forced_after_timeout() {
    let mut host = Host::new("recovery-wait");
    let context = host.context();
    let path = host.design.to_string_lossy().into_owned();
    ui::tickets::test_pending_recovery(&mut host.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted { action: "waiting".into(), paths: vec![path] },
    ]);
    let uid = host.app.session.uid;
    ui::save_job::begin_test_save(&mut host.app, uid);
    ui::tickets::tick(&mut host.app);
    let state = host.state();
    assert_eq!(state["workItemsUnrecorded"]["recoveryWait"]["waiting"], true, "{state}");
    assert_eq!(state["workItemsUnrecorded"]["recoveryWait"]["canForce"], false, "{state}");
    ui::tickets::test_age_recovery_wait(&mut host.app);
    ui::tickets::tick(&mut host.app);
    let state = host.state();
    assert_eq!(state["workItemsUnrecorded"]["recoveryWait"]["canForce"], true, "{state}");
    host.send(json!({"type":"ticket_work_items_recovery_force","context":context})).unwrap();
    assert!(!ui::tickets::test_recovery_pending(&host.app), "the forced action runs recovery");
    assert_eq!(ui::tickets::test_recovery_page(&host.app)["recovered"]["completed"], true);
    ui::save_job::end_test_save(&mut host.app);
}

#[test]
fn app_windows_and_modals_hide_both_web_views() {
    let mut host = Host::new("app-windows");
    let assistant = egui::Rect::from_min_size(egui::pos2(0.0, 100.0), egui::vec2(200.0, 300.0));
    let tickets = egui::Rect::from_min_size(egui::pos2(800.0, 100.0), egui::vec2(200.0, 300.0));
    let place = |host: &mut Host| ui::tickets::test_web_placements_at(&mut host.app, &host.ctx, assistant, tickets);
    let advance = |host: &mut Host| {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 1000.0))),
            ..Default::default()
        };
        let mut output = host.ctx.run_ui(raw, |_| {});
        output.textures_delta.clear();
    };

    ui::ui_kit::note_surface_for_test(&host.ctx, egui::Rect::from_min_size(egui::pos2(50.0, 700.0), egui::vec2(100.0, 50.0)), false);
    let (a, t) = place(&mut host);
    assert!(a.is_some() && t.is_some(), "a surface away from the panels hides neither");

    ui::ui_kit::note_surface_for_test(&host.ctx, egui::Rect::from_min_size(egui::pos2(850.0, 150.0), egui::vec2(50.0, 50.0)), false);
    let (a, t) = place(&mut host);
    assert!(t.is_none() && a.is_some(), "an overlapping non-modal window hides only Tickets");

    ui::ui_kit::note_surface_for_test(&host.ctx, egui::Rect::from_min_size(egui::pos2(50.0, 700.0), egui::vec2(10.0, 10.0)), true);
    let (a, t) = place(&mut host);
    assert!(a.is_none() && t.is_none(), "a blocking modal hides both");

    // The previous-frame rule: the blocking surface still hides next frame, and clears after.
    advance(&mut host);
    let (a, t) = place(&mut host);
    assert!(a.is_none() && t.is_none(), "the previous frame still hides");
    advance(&mut host);
    let (a, t) = place(&mut host);
    assert!(a.is_some() && t.is_some(), "both return two frames later");
}

#[test]
fn a_required_window_is_blocking() {
    let mut host = Host::new("required-window");
    host.frame(vec![]);
    ui::ui_kit::Window::new(egui::Id::new("r7_required"), "restore", "Recover unsaved design?")
        .required().show_body(&host.ctx, |_| {});
    let assistant = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(10.0, 10.0));
    let tickets = egui::Rect::from_min_size(egui::pos2(2000.0, 2000.0), egui::vec2(10.0, 10.0));
    let (a, t) = ui::tickets::test_web_placements_at(&mut host.app, &host.ctx, assistant, tickets);
    assert!(a.is_none() && t.is_none(), "a required window hides both web views");
}

#[test]
fn command_dialog_hides_both_web_views() {
    let mut host = Host::new("command-dialog");
    host.app.start("solid.extrude");
    assert!(host.app.dialog.is_some(), "Extrude opens its command dialog");
    let (assistant, tickets) = ui::tickets::test_web_placements(&mut host.app, &host.ctx);
    assert!(assistant.is_none() && tickets.is_none(), "the command dialog hides both web views");
    host.app.dialog = None;
    let (assistant, tickets) = ui::tickets::test_web_placements(&mut host.app, &host.ctx);
    assert!(assistant.is_some() && tickets.is_some(), "both return after the dialog");
}

#[test]
fn an_app_modal_hides_both_web_views() {
    let mut host = Host::new("modal-views");
    host.app.docs.closing = Some(0);
    let (assistant, tickets) = ui::tickets::test_web_placements(&mut host.app, &host.ctx);
    assert!(assistant.is_none() && tickets.is_none(), "an app modal hides both web views");
    host.app.docs.closing = None;
    let (assistant, tickets) = ui::tickets::test_web_placements(&mut host.app, &host.ctx);
    assert!(assistant.is_some() && tickets.is_some(), "both web views return after the modal");
}

#[test]
fn a_normal_save_does_not_show_the_recovery_wait() {
    let mut host = Host::new("recovery-quiet");
    let _ = host.state();
    let uid = host.app.session.uid;
    ui::save_job::begin_test_save(&mut host.app, uid);
    ui::tickets::tick(&mut host.app);
    assert!(host.state()["workItemsUnrecorded"]["recoveryWait"].is_null(), "a normal save does not wait");
    ui::save_job::end_test_save(&mut host.app);
}

#[test]
fn forced_recovery_refuses_before_thirty_seconds() {
    let mut host = Host::new("recovery-early");
    let context = host.context();
    let error = host.send(json!({"type":"ticket_work_items_recovery_force","context":context})).unwrap_err();
    assert!(error.contains("30 seconds"), "{error}");
}

#[test]
fn recovery_force_is_signed_in_and_has_no_assistant_or_control_route() {
    let mut signed_out = Host::signed_out("force-out");
    let context = signed_out.context();
    let error = signed_out.send(json!({"type":"ticket_work_items_recovery_force","context":context})).unwrap_err();
    assert!(error.contains("sign in"), "{error}");

    let mut host = Host::new("force-routes");
    let message = json!({"type":"ticket_work_items_recovery_force","context":"1"}).to_string();
    let error = ui::agent_chat::web::act(&mut host.app, &host.ctx, &message).unwrap_err();
    assert!(error.contains("unknown") || error.contains("not"), "{error}");
    assert!(intcad_project::command::find("ticket_work_items_recovery_force").is_none());
    let signed_out_context = signed_out.context();
    for route in ["ticket_work_items_recovery_restore", "ticket_work_items_recovery_keep", "ticket_work_items_recovery_discard"] {
        let error = signed_out.send(json!({"type":route,"context":signed_out_context,"action":"test"})).unwrap_err();
        assert!(error.contains("sign in"), "{route}: {error}");
        let message = json!({"type":route,"context":"1","action":"test"}).to_string();
        assert!(ui::agent_chat::web::act(&mut host.app, &host.ctx, &message).is_err(), "{route}");
        assert!(intcad_project::command::find(route).is_none(), "{route}");
    }
}

fn manual_adoption(host: &mut Host, action: &str, saved: &[u8], worktree: &[u8]) {
    let git = intcad_project::work_items::Git::open(&host.root).unwrap();
    let old_object = git.text(&["rev-parse", &format!("HEAD:{}", host.relative())]).unwrap();
    let object = git.write_blob(saved).unwrap();
    std::fs::write(&host.design, worktree).unwrap();
    let journal = json!({
        "kind": "adoption",
        "action": action,
        "branch": "main",
        "base": "0".repeat(40),
        "commit": null,
        "tree": null,
        "paths": [{
            "path": host.relative(),
            "new_sha256": sha256_hex(saved),
            "old_exists": true,
            "object": object,
            "old_object": old_object,
            "old_mode": "100644",
        }],
        "started_unix_nanos": 0,
    });
    std::fs::write(git.private("journal").unwrap().join(format!("{action}.json")), serde_json::to_vec(&journal).unwrap()).unwrap();
    let state = host.state();
    assert!(state["workItemsUnrecorded"]["recoveryArchives"].as_array().unwrap().iter()
        .any(|archive| archive["action"] == action), "{state}");
}

fn adoption_archive(host: &mut Host, action: &str, files: &[(&str, &[u8], &[u8], Option<&[u8]>)]) {
    let git = intcad_project::work_items::Git::open(&host.root).unwrap();
    let mut paths = Vec::new();
    for (path, saved, worktree, old) in files {
        let destination = host.root.join(path);
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&destination, worktree).unwrap();
        let object = git.write_blob(saved).unwrap();
        let old_object = old.map(|old| git.write_blob(old).unwrap()).unwrap_or_else(|| "0".repeat(40));
        paths.push(json!({
            "path": path,
            "new_sha256": sha256_hex(saved),
            "old_sha256": old.map(sha256_hex),
            "old_exists": old.is_some(),
            "object": object,
            "old_object": old_object,
            "old_mode": "100644",
        }));
    }
    let journal = json!({
        "kind": "adoption", "action": action, "branch": "main", "base": "0".repeat(40),
        "commit": null, "tree": null, "paths": paths, "started_unix_nanos": 0,
    });
    std::fs::write(git.private("journal").unwrap().join(format!("{action}.json")), serde_json::to_vec(&journal).unwrap()).unwrap();
    let state = host.state();
    assert!(state["workItemsUnrecorded"]["recoveryArchives"].as_array().unwrap().iter()
        .any(|archive| archive["action"] == action), "{state}");
}

fn publication_archive(host: &mut Host, action: &str) -> String {
    let git = intcad_project::work_items::Git::open(&host.root).unwrap();
    let old = git.resolve("HEAD").unwrap();
    let path = ".intcad/work-items/abc/item.json".to_string();
    let item = b"{\n  \"v\": 1,\n  \"id\": \"abc\"\n}\n";
    let tree = git.tree_from(Some(&old), &[(path.clone(), Some(item.to_vec()))]).unwrap();
    let new = git.commit_object(&tree, &[old.clone()], "candidate\n").unwrap();
    git.text(&["read-tree", &new]).unwrap();
    std::fs::create_dir_all(host.root.join(".intcad/work-items/abc")).unwrap();
    std::fs::write(host.root.join(&path), String::from_utf8(item.to_vec()).unwrap().replace('\n', "\r\n")).unwrap();
    let journal = json!({
        "kind": "install",
        "action": action,
        "branch": "main",
        "base": old,
        "commit": new,
        "tree": tree,
        "paths": [{
            "path": path,
            "new_sha256": sha256_hex(item),
            "old_exists": false,
            "old_symlink": false,
            "new_symlink": false,
        }],
        "publication": {"reference": "refs/heads/main", "old": old, "new": new, "verify": []},
        "started_unix_nanos": 0,
    });
    let manifest = json!({
        "action": action,
        "files": [{"path": path, "sha256": sha256_hex(item), "mode": "100644", "kind": "install", "label": "new"}],
        "journal": journal,
    });
    let directory = git.private(&format!("recovery/{action}")).unwrap();
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("action.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
    let state = host.state();
    assert!(state["workItemsUnrecorded"]["recoveryArchives"].as_array().unwrap().iter()
        .any(|archive| archive["action"] == action), "{state}");
    path
}

#[test]
fn publication_archive_can_be_discarded_only_after_confirmation() {
    let mut host = Host::new("discard-publication");
    let path = publication_archive(&mut host, "pubstuck");
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_recovery_discard","context":context,"action":"pubstuck"})).unwrap();
    let state = host.state();
    assert_eq!(state["workItemsUnrecorded"]["discardConfirm"]["action"], "pubstuck", "{state}");
    assert!(state["workItemsUnrecorded"]["discardConfirm"]["paths"].as_array().unwrap()
        .iter().any(|entry| entry == &json!(path)), "{state}");
    host.send(json!({"type":"ticket_work_items_recovery_discard","context":context,"action":"pubstuck","confirm":true})).unwrap();
    let state = host.state();
    assert!(!state["workItemsUnrecorded"]["recoveryArchives"].as_array().unwrap().iter()
        .any(|archive| archive["action"] == "pubstuck"), "{state}");
    assert!(state["workItemsUnrecorded"]["discardConfirm"].is_null(), "{state}");
    assert!(!host.root.join(&path).exists(), "the discarded checkout still holds the delivered file");
    assert_eq!(host.git_text(&["write-tree"]), host.git_text(&["rev-parse", "HEAD^{tree}"]), "the index was not reset");
    assert!(host.root.join(".git/intcad-work-items/recovery/resolved/pubstuck").is_dir());
}

#[test]
fn publication_archive_discard_refuses_bytes_that_are_neither_version() {
    let mut host = Host::new("discard-publication-external");
    let path = publication_archive(&mut host, "pubexternal");
    std::fs::write(host.root.join(&path), b"someone else's bytes\n").unwrap();
    let context = host.context();
    let error = host.send(json!({"type":"ticket_work_items_recovery_discard","context":context,"action":"pubexternal","confirm":true})).unwrap_err();
    assert!(error.contains(&path), "{error}");
    assert!(host.root.join(".git/intcad-work-items/recovery/pubexternal").is_dir(), "the archive was retired after a refusal");
    assert_eq!(std::fs::read(host.root.join(&path)).unwrap(), b"someone else's bytes\n");
}


#[test]
fn recovery_archive_manual_only_names_the_file_and_reason() {
    let mut host = Host::new("r7-manual-reason");
    let saved = b"not a design";
    std::fs::create_dir_all(host.root.join("src")).unwrap();
    std::fs::write(host.root.join("src/main.rs"), b"old source\n").unwrap();
    adoption_archive(&mut host, "manualreason", &[("src/main.rs", saved, b"old source\n", Some(b"old source\n"))]);
    let state = host.state();
    let archive = state["workItemsUnrecorded"]["recoveryArchives"].as_array().unwrap().iter()
        .find(|archive| archive["action"] == "manualreason").unwrap().clone();
    let manual = archive["manual"].as_array().unwrap_or_else(|| panic!("no manual reason: {state}"));
    assert!(manual.iter().any(|entry| entry["path"] == "src/main.rs" && entry["reason"] == "not a design"), "{archive}");
}

#[test]
fn recovery_archive_refuses_non_design_paths() {
    let mut host = Host::new("archive-nondesign");
    let saved = b"not a design";
    let worktree = std::fs::read(host.root.join(".intcad/project.toml")).unwrap();
    adoption_archive(&mut host, "nondesign", &[(".intcad/project.toml", saved, &worktree, Some(&worktree))]);
    let state = host.state();
    let archive = state["workItemsUnrecorded"]["recoveryArchives"].as_array().unwrap().iter()
        .find(|archive| archive["action"] == "nondesign").unwrap().clone();
    assert_eq!(archive["manualOnly"], true, "{state}");
    assert_eq!(std::fs::read(host.root.join(".intcad/project.toml")).unwrap(), worktree);
    let context = host.context();
    let error = host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"nondesign","confirm":true})).unwrap_err();
    assert!(error.contains("design") || error.contains("safe"), "{error}");
    assert_eq!(std::fs::read(host.root.join(".intcad/project.toml")).unwrap(), worktree);

    let mut source_host = Host::new("archive-source");
    let source = b"fn main() {}\n";
    std::fs::create_dir_all(source_host.root.join("src")).unwrap();
    std::fs::write(source_host.root.join("src/main.rs"), b"old source\n").unwrap();
    adoption_archive(&mut source_host, "sourcefile", &[("src/main.rs", source, b"old source\n", Some(b"old source\n"))]);
    let state = source_host.state();
    let archive = state["workItemsUnrecorded"]["recoveryArchives"].as_array().unwrap().iter()
        .find(|archive| archive["action"] == "sourcefile").unwrap().clone();
    assert_eq!(archive["manualOnly"], true, "{state}");
    let source_context = source_host.context();
    let error = source_host.send(json!({"type":"ticket_work_items_recovery_restore","context":source_context,"action":"sourcefile","confirm":true})).unwrap_err();
    assert!(error.contains("design") || error.contains("safe"), "{error}");
    let error = source_host.send(json!({"type":"ticket_work_items_recovery_keep","context":source_context,"action":"sourcefile"})).unwrap_err();
    assert!(error.contains("manual only"), "{error}");
    assert_eq!(std::fs::read(source_host.root.join("src/main.rs")).unwrap(), b"old source\n");
}

#[test]
fn recovery_archive_restore_refuses_a_save_in_progress_and_a_held_lock() {
    let mut host = Host::new("archive-guard");
    let saved = b"saved design";
    let worktree = b"current design";
    adoption_archive(&mut host, "guardtest", &[("Box.sc", saved, worktree, Some(worktree))]);
    let uid = host.app.session.uid;
    ui::save_job::begin_test_save(&mut host.app, uid);
    let context = host.context();
    let error = host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"guardtest","confirm":true})).unwrap_err();
    assert!(error.contains("Wait for the current save"), "{error}");
    ui::save_job::end_test_save(&mut host.app);
    let git = intcad_project::work_items::Git::open(&host.root).unwrap();
    let held = intcad_project::work_items::Lock::acquire(&git).unwrap();
    let error = host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"guardtest","confirm":true})).unwrap_err();
    assert!(error.contains("lock") || error.contains("writer"), "{error}");
    drop(held);
}

fn design_bytes(diameter: f64) -> Vec<u8> {
    let mut session = Session::default();
    session.execute("solid.sphere", &json!({"diameter": diameter})).unwrap();
    solidcraft_engine::io::write_design_container(&session.doc).unwrap()
}

#[test]
fn recovery_archive_restores_directly_when_current_matches_base() {
    let mut host = Host::new("archive-base");
    let saved = design_bytes(8.0);
    let base = design_bytes(9.0);
    adoption_archive(&mut host, "basetest", &[("Box.sc", &saved, &base, Some(&base))]);
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"basetest"})).unwrap();
    assert_eq!(std::fs::read(host.root.join("Box.sc")).unwrap(), saved, "a base match restores directly");
    assert!(host.state()["workItemsUnrecorded"]["restoreConfirm"].is_null());
}

#[test]
fn recovery_archive_rolls_back_the_first_file_when_the_second_replacement_fails() {
    let mut host = Host::new("archive-rollback");
    let base = design_bytes(9.0);
    let saved_a = design_bytes(7.0);
    let saved_b = design_bytes(8.0);
    adoption_archive(&mut host, "rollbacktest", &[
        ("A.sc", &saved_a, &base, Some(&base)),
        ("B.sc", &saved_b, &base, Some(&base)),
    ]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(host.root.join("A.sc"), std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    intcad_project::work_items::set_test_replace_failure(1);
    let context = host.context();
    let error = host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"rollbacktest","confirm":true})).unwrap_err();
    intcad_project::work_items::set_test_replace_failure(usize::MAX);
    assert!(error.contains("injected replacement failure"), "{error}");
    assert_eq!(std::fs::read(host.root.join("A.sc")).unwrap(), base);
    assert_eq!(std::fs::read(host.root.join("B.sc")).unwrap(), base);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(host.root.join("A.sc")).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

#[test]
fn recovery_archive_multi_file_failure_writes_nothing() {
    let mut host = Host::new("archive-atomic");
    let base = design_bytes(9.0);
    let saved_a = design_bytes(7.0);
    let saved_b = design_bytes(8.0);
    adoption_archive(&mut host, "atomictest", &[
        ("A.sc", &saved_a, &base, Some(&base)),
        ("missing/B.sc", &saved_b, &base, None),
    ]);
    std::fs::remove_dir_all(host.root.join("missing")).unwrap();
    let before = std::fs::read(host.root.join("A.sc")).unwrap();
    let context = host.context();
    let error = host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"atomictest","confirm":true})).unwrap_err();
    assert!(error.contains("stage") || error.contains("could not"), "{error}");
    assert_eq!(std::fs::read(host.root.join("A.sc")).unwrap(), before, "the first file is unchanged");
    assert!(!host.root.join("missing/B.sc").exists());
}

#[test]
fn recovery_archive_refuses_an_oversize_current_file() {
    let mut host = Host::new("archive-oversize");
    let saved = design_bytes(8.0);
    let base = design_bytes(9.0);
    adoption_archive(&mut host, "oversizetest", &[("Box.sc", &saved, &base, Some(&base))]);
    let limit = solidcraft_engine::io::limits::Kind::Design.limit();
    let file = std::fs::OpenOptions::new().write(true).open(host.root.join("Box.sc")).unwrap();
    file.set_len(limit + 1).unwrap();
    drop(file);
    let context = host.context();
    let error = host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"oversizetest","confirm":true})).unwrap_err();
    assert!(error.contains("size limit") || error.contains("exceeds"), "{error}");
    assert_eq!(std::fs::metadata(host.root.join("Box.sc")).unwrap().len(), limit + 1);
}

#[test]
fn recovery_archive_multi_file_confirmation_uses_every_digest() {
    let mut host = Host::new("r7-multi-confirm");
    let base = design_bytes(9.0);
    let saved_a = design_bytes(7.0);
    let saved_b = design_bytes(8.0);
    let current_a = design_bytes(5.0);
    let current_b = design_bytes(6.0);
    adoption_archive(&mut host, "multiconfirm", &[
        ("A.sc", &saved_a, &current_a, Some(&base)),
        ("B.sc", &saved_b, &current_b, Some(&base)),
    ]);
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"multiconfirm"})).unwrap();
    let state = host.state();
    let files = state["workItemsUnrecorded"]["restoreConfirm"].as_array().unwrap();
    assert_eq!(files.len(), 2, "{state}");
    let mut pins = serde_json::Map::new();
    for file in files {
        pins.insert(file["path"].as_str().unwrap().to_string(), file["currentSha256"].clone());
    }
    host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"multiconfirm","confirm":true,"currentSha256":pins})).unwrap();
    assert_eq!(std::fs::read(host.root.join("A.sc")).unwrap(), saved_a);
    assert_eq!(std::fs::read(host.root.join("B.sc")).unwrap(), saved_b);
}

#[test]
fn recovery_archive_restore_requires_confirmation_for_a_differing_file() {
    let mut host = Host::new("archive-confirm");
    let saved = b"saved design";
    let worktree = b"current design";
    adoption_archive(&mut host, "confirmtest", &[("Box.sc", saved, worktree, Some(b"base design"))]);
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"confirmtest"})).unwrap();
    let state = host.state();
    assert_eq!(std::fs::read(host.root.join("Box.sc")).unwrap(), worktree, "nothing written before confirmation");
    let files = state["workItemsUnrecorded"]["restoreConfirm"].as_array().unwrap();
    assert!(!files.is_empty(), "{state}");
    let pins: serde_json::Map<String, serde_json::Value> = files.iter()
        .map(|file| (file["path"].as_str().unwrap().to_string(), file["currentSha256"].clone())).collect();
    let mut stale = pins.clone();
    stale.insert("Box.sc".into(), json!("0".repeat(64)));
    let error = host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"confirmtest","confirm":true,"currentSha256":stale})).unwrap_err();
    assert!(error.contains("the file changed since you looked; review it again"), "{error}");
    let mut missing = pins.clone();
    missing.remove("Box.sc");
    let error = host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"confirmtest","confirm":true,"currentSha256":missing})).unwrap_err();
    assert!(error.contains("the file changed since you looked; review it again"), "{error}");
    // A rescan drops the stale confirmation; ask again and pin the digest it shows now.
    host.send(json!({"type":"ticket_work_items_refresh","context":context})).unwrap();
    assert!(host.state()["workItemsUnrecorded"]["restoreConfirm"].is_null(), "a rescan clears the pinned confirmation");
    host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"confirmtest"})).unwrap();
    let files = host.state()["workItemsUnrecorded"]["restoreConfirm"].as_array().unwrap().clone();
    let pins: serde_json::Map<String, serde_json::Value> = files.iter()
        .map(|file| (file["path"].as_str().unwrap().to_string(), file["currentSha256"].clone())).collect();
    host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"confirmtest","confirm":true,"currentSha256":pins})).unwrap();
    assert_eq!(std::fs::read(host.root.join("Box.sc")).unwrap(), saved);
}

#[test]
fn recovery_archive_restores_saved_bytes_and_records_them() {
    let mut host = Host::new("archive-restore");
    let mut saved = Session::default();
    saved.execute("solid.sphere", &json!({"diameter": 7})).unwrap();
    let saved = solidcraft_engine::io::write_design(&saved.doc);
    let mut worktree = Session::default();
    worktree.execute("solid.box", &json!({"length": 9, "width": 8, "height": 7})).unwrap();
    let worktree = solidcraft_engine::io::write_design(&worktree.doc);
    manual_adoption(&mut host, "restoretest", &saved, &worktree);
    assert_eq!(std::fs::read(&host.design).unwrap(), worktree);
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"restoretest"})).unwrap();
    assert_eq!(std::fs::read(&host.design).unwrap(), worktree, "nothing written before confirmation");
    let files = host.state()["workItemsUnrecorded"]["restoreConfirm"].as_array().unwrap().clone();
    let pins: serde_json::Map<String, serde_json::Value> = files.iter()
        .map(|file| (file["path"].as_str().unwrap().to_string(), file["currentSha256"].clone())).collect();
    host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"restoretest","confirm":true,"currentSha256":pins})).unwrap();
    assert_eq!(std::fs::read(&host.design).unwrap(), saved, "the saved version is back");
    host.wait_record();
    let committed = host.git_text(&["show", &format!("HEAD:{}", host.relative())]);
    assert_eq!(committed.as_bytes(), saved.as_slice(), "the restored bytes were recorded");
    let state = host.state();
    assert!(!state["workItemsUnrecorded"]["recoveryArchives"].as_array().unwrap().iter()
        .any(|archive| archive["action"] == "restoretest"), "{state}");
    assert!(host.root.join(".git/intcad-work-items/recovery/resolved/restoretest").is_dir());
}

#[test]
fn recovery_archive_keep_leaves_the_file_and_resolves_it() {
    let mut host = Host::new("archive-keep");
    let mut saved = Session::default();
    saved.execute("solid.sphere", &json!({"diameter": 7})).unwrap();
    let saved = solidcraft_engine::io::write_design(&saved.doc);
    let mut worktree = Session::default();
    worktree.execute("solid.box", &json!({"length": 9, "width": 8, "height": 7})).unwrap();
    let worktree = solidcraft_engine::io::write_design(&worktree.doc);
    manual_adoption(&mut host, "keeptest", &saved, &worktree);
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_recovery_keep","context":context,"action":"keeptest"})).unwrap();
    assert_eq!(std::fs::read(&host.design).unwrap(), worktree, "Keep leaves the file");
    let state = host.state();
    assert!(!state["workItemsUnrecorded"]["recoveryArchives"].as_array().unwrap().iter()
        .any(|archive| archive["action"] == "keeptest"), "{state}");
    assert!(host.root.join(".git/intcad-work-items/recovery/resolved/keeptest").is_dir());
}

#[test]
fn recovery_archive_restore_refuses_a_dirty_design() {
    let mut host = Host::new("archive-dirty");
    let mut saved = Session::default();
    saved.execute("solid.sphere", &json!({"diameter": 7})).unwrap();
    let saved = solidcraft_engine::io::write_design(&saved.doc);
    let mut worktree = Session::default();
    worktree.execute("solid.box", &json!({"length": 9, "width": 8, "height": 7})).unwrap();
    let worktree = solidcraft_engine::io::write_design(&worktree.doc);
    manual_adoption(&mut host, "dirtytest", &saved, &worktree);
    host.change_design();
    assert!(host.app.session.is_dirty());
    let context = host.context();
    let error = host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"dirtytest"})).unwrap_err();
    assert!(error.contains("Save or discard"), "{error}");
    assert_eq!(std::fs::read(&host.design).unwrap(), worktree, "the dirty file is untouched");
    let state = host.state();
    assert!(state["workItemsUnrecorded"]["recoveryArchives"].as_array().unwrap().iter()
        .any(|archive| archive["action"] == "dirtytest"), "{state}");
}

#[test]
fn record_manual_recovery_shows_its_directory_without_record_now() {
    let mut host = Host::new("manual");
    let git = intcad_project::work_items::Git::open(&host.root).unwrap();
    let mut changed = host.app.session.scratch();
    changed.execute("solid.sphere", &json!({"diameter": 7})).unwrap();
    std::fs::write(&host.design, solidcraft_engine::io::write_design(&changed.doc)).unwrap();
    let bytes = std::fs::read(&host.design).unwrap();
    let old_object = git.text(&["rev-parse", &format!("HEAD:{}", host.relative())]).unwrap();
    let object = git.write_blob(&bytes).unwrap();
    let journal = json!({
        "kind": "adoption",
        "action": "manualtest",
        "branch": "main",
        "base": "0".repeat(40),
        "commit": null,
        "tree": null,
        "paths": [{
            "path": host.relative(),
            "new_sha256": sha256_hex(&bytes),
            "old_exists": true,
            "object": object,
            "old_object": old_object,
            "old_mode": "100644",
        }],
        "started_unix_nanos": 0,
    });
    let journal_dir = git.private("journal").unwrap();
    std::fs::write(journal_dir.join("manualtest.json"), serde_json::to_vec(&journal).unwrap()).unwrap();

    let state = host.state();
    let manual = state["workItemsUnrecorded"]["manual"].as_array().unwrap();
    assert!(!manual.is_empty(), "an ambiguous recovery keeps and shows its directory: {state}");
    let directory = manual[0].as_str().unwrap();
    assert!(directory.ends_with("recovery/manualtest"), "{directory}");
    assert!(std::path::Path::new(directory).is_dir());
    assert_eq!(state["workItemsUnrecorded"]["paths"], json!([host.relative()]), "the saved bytes are still offered");
    assert!(!journal_dir.join("manualtest.json").exists(), "the journal was archived");
}

/// T2's narrowed `unrecorded_changes` lists only tracked regular native container designs, so
/// an untracked JSON note is neither a saved design nor adoptable. This test was RED before the
/// T2 fix and now pins the stricter behavior; it is not weakened.
#[test]
fn record_untracked_notes_json_is_never_listed_or_recorded() {
    let mut host = Host::new("untracked");
    let notes = host.root.join("notes.json");
    std::fs::write(&notes, b"{\"secret\":\"never commit me\"}\n").unwrap();
    let state = host.state();
    assert_eq!(state["workItemsUnrecorded"]["paths"], json!([]), "an untracked JSON file is not a saved design");
    let base = host.count();
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_record_now","context":context})).unwrap();
    host.wait_record();
    assert_eq!(host.count(), base, "Record now cannot commit an untracked JSON file");
    assert!(!host.git_text(&["ls-tree", "-r", "--name-only", "HEAD"]).lines().any(|path| path == "notes.json"));
}

#[test]
fn stale_lock_marker_is_recovered_on_open_and_the_next_write_succeeds() {
    let mut host = Host::new("stale-lock");
    let root = host.root.clone();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "assistant_web::work_items_record_tests::lock_marker_crash_child", "--test-threads=1"])
        .env("INTCAD_RECORD_LOCK_ROOT", &root)
        .status().unwrap();
    assert_eq!(status.code(), Some(77), "the child exits after taking the lock and publishing its marker");
    let marker = intcad_project::work_items::Git::open(&root).unwrap()
        .private("lock").unwrap().join("writer.lock");
    assert!(marker.is_file(), "the crash left a published marker without a journal");

    let state = host.state();
    assert!(state["workItemsUnrecorded"]["lock"].is_null(), "the certain stale marker is recovered on open: {state}");
    assert!(!marker.exists(), "the interrupted marker was retired");
    assert!(!host.root.join(".git/intcad-work-items/journal").read_dir().is_ok_and(|mut entries| entries.next().is_some()),
        "recovery is not confused by a journal");

    let base = host.count();
    host.change_design();
    host.save("file.save", json!({}));
    assert_eq!(host.count(), base + 1, "the next write succeeds after the automatic recovery");
    assert_eq!(host.state()["workItemsRecord"]["status"], "recorded");
}

struct KillOnDrop(std::process::Child);
impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_live_lock_in_another_process_is_never_stolen_from_the_desktop() {
    let mut host = Host::new("live-lock");
    let root = host.root.clone();
    let ready = root.join("lock-ready");
    let mut holder = KillOnDrop(std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "assistant_web::work_items_record_tests::lock_holder_child", "--test-threads=1"])
        .env("INTCAD_RECORD_LOCK_ROOT", &root)
        .env("INTCAD_RECORD_LOCK_READY", &ready)
        .spawn().unwrap());
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ready.is_file() {
        assert!(Instant::now() < deadline, "the lock holder did not start");
        std::thread::sleep(Duration::from_millis(5));
    }
    let marker = intcad_project::work_items::Git::open(&root).unwrap()
        .private("lock").unwrap().join("writer.lock");
    let state = host.state();
    let lock = &state["workItemsUnrecorded"]["lock"];
    assert_ne!(lock, &Value::Null, "the page shows the live writer lock: {state}");
    assert_eq!(lock["pid"], holder.0.id());
    assert!(marker.is_file(), "the live lock marker stays");
    let context = host.context();
    let error = host.send(json!({"type":"ticket_work_items_lock_recover","context":context})).unwrap_err();
    assert!(error.contains("another writer") || error.contains("holds the project lock"), "{error}");
    assert!(marker.is_file(), "the Recover action never steals a live lock");

    holder.0.kill().unwrap();
    holder.0.wait().unwrap();
    host.send(json!({"type":"ticket_work_items_refresh","context":context})).unwrap();
    let state = host.state();
    assert!(state["workItemsUnrecorded"]["lock"].is_null(), "the killed writer's marker is recovered on refresh: {state}");
    assert!(!marker.exists());
}

#[test]
fn lock_recovery_is_signed_in_and_has_no_assistant_or_control_route() {
    let mut signed_out = Host::signed_out("lock-out");
    let context = signed_out.context();
    let error = signed_out.send(json!({"type":"ticket_work_items_lock_recover","context":context})).unwrap_err();
    assert!(error.contains("sign in"), "{error}");

    let mut host = Host::new("lock-routes");
    let message = json!({"type":"ticket_work_items_lock_recover","context":"1"}).to_string();
    let error = ui::agent_chat::web::act(&mut host.app, &host.ctx, &message).unwrap_err();
    assert!(error.contains("unknown") || error.contains("not"), "{error}");
    assert!(intcad_project::command::find("work_item.recover_lock").is_none());
    assert!(intcad_project::command::find("ticket_work_items_lock_recover").is_none());
}

#[test]
fn lock_marker_crash_child() {
    let Some(root) = std::env::var_os("INTCAD_RECORD_LOCK_ROOT") else { return };
    let git = intcad_project::work_items::Git::open(std::path::Path::new(&root)).unwrap();
    let _lock = intcad_project::work_items::Lock::acquire(&git).unwrap();
    // Exit without running `Lock::drop`: the published marker stays, the kernel guard is released.
    std::process::exit(77);
}

#[test]
fn lock_holder_child() {
    let Some(root) = std::env::var_os("INTCAD_RECORD_LOCK_ROOT") else { return };
    let ready = PathBuf::from(std::env::var_os("INTCAD_RECORD_LOCK_READY").expect("the parent names a ready file"));
    let git = intcad_project::work_items::Git::open(std::path::Path::new(&root)).unwrap();
    let _lock = intcad_project::work_items::Lock::acquire(&git).unwrap();
    std::fs::write(&ready, b"ready\n").unwrap();
    // Wait to be killed: a live writer still holds the guard.
    for _ in 0..1200 {
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    // The journal's digest rule, written out here so this test needs no extra dependency.
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let mut data = bytes.to_vec();
    let bit_len = (bytes.len() as u64).wrapping_mul(8);
    data.push(0x80);
    while data.len() % 64 != 56 {
        data.push(0);
    }
    data.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in data.chunks(64) {
        let mut w = [0u32; 64];
        for (at, word) in chunk.chunks(4).enumerate() {
            w[at] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for at in 16..64 {
            let s0 = w[at - 15].rotate_right(7) ^ w[at - 15].rotate_right(18) ^ (w[at - 15] >> 3);
            let s1 = w[at - 2].rotate_right(17) ^ w[at - 2].rotate_right(19) ^ (w[at - 2] >> 10);
            w[at] = w[at - 16].wrapping_add(s0).wrapping_add(w[at - 7]).wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for at in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[at]).wrapping_add(w[at]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, value) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(value);
        }
    }
    h.iter().map(|value| format!("{value:08x}")).collect()
}

#[test]
fn record_recovery_refusal_offers_inspect_and_inspect_recovers() {
    let mut host = Host::new("recovery-inspect");
    let base = host.count();
    let git = intcad_project::work_items::Git::open(&host.root).unwrap();
    // The first scan is clean; a valid unfinished adoption journal appears afterwards, as a
    // crashed record would leave it.
    host.state();
    let context = host.context();
    host.change_design();
    let mut changed = host.app.session.scratch();
    changed.execute("solid.sphere", &json!({"diameter": 9})).unwrap();
    let bytes = solidcraft_engine::io::write_design(&changed.doc);
    std::fs::write(&host.design, &bytes).unwrap();
    let head = host.head();
    let old_object = git.text(&["rev-parse", &format!("HEAD:{}", host.relative())]).unwrap();
    let object = git.write_blob(&bytes).unwrap();
    let journal = json!({
        "kind": "adoption", "action": "recoverytest", "branch": "main", "base": head,
        "commit": null, "tree": null,
        "paths": [{
            "path": host.relative(), "new_sha256": sha256_hex(&bytes), "old_exists": true,
            "object": object, "old_object": old_object, "old_mode": "100644",
        }],
        "started_unix_nanos": 0,
    });
    let journal_dir = git.private("journal").unwrap();
    std::fs::write(journal_dir.join("recoverytest.json"), serde_json::to_vec(&journal).unwrap()).unwrap();

    host.send(json!({"type":"ticket_work_items_record_now","context":context})).unwrap();
    host.wait_record();
    let status = ui::save_job::record_status(&host.app).expect("a record attempt ran");
    match &status.view {
        ui::save_job::RecordStateView::NotRecorded { reason, retryable, identity } => {
            assert!(!retryable, "a fresh retry cannot succeed: {reason}");
            assert!(!identity, "{reason}");
            assert!(reason.contains("recover"), "the refusal names recovery: {reason}");
        }
        other => panic!("expected a refused record, got {other:?}"),
    }
    assert_eq!(host.count(), base, "nothing is committed by the refused record");

    // Inspect is the page's recovery action for this state: it resolves the journal and rereads
    // the banner instead of failing because the banner list is empty.
    host.send(json!({"type":"ticket_work_items_record_inspect","context":context})).unwrap();
    assert!(!journal_dir.join("recoverytest.json").exists(), "Inspect resolved the unfinished journal");
    assert_eq!(host.count(), base, "recovery never makes a second commit");
    let state = host.state();
    assert_eq!(state["workItemsUnrecorded"]["paths"], json!([host.relative()]), "the saved bytes are offered now: {state}");
    assert_eq!(host.git_text(&["status", "--porcelain", "--untracked-files=no"]), "M Box.sc",
        "the saved bytes stay in the work tree");
}

#[test]
fn tickets_ipc_has_one_identity_action_and_it_needs_no_sign_in() {
    let global = std::env::temp_dir().join(format!("intcad-record-identity-ipc-{}", std::process::id()));
    std::fs::create_dir_all(&global).unwrap();
    let global = global.join("gitconfig");
    std::fs::write(&global, "").unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "assistant_web::work_items_record_tests::tickets_identity_child", "--nocapture", "--test-threads=1"])
        .env("INTCAD_RECORD_IDENTITY_IPC_CHILD", "1")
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
        "the isolated identity IPC test failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"), "{}", String::from_utf8_lossy(&output.stdout));
}

#[test]
fn tickets_identity_child() {
    if std::env::var_os("INTCAD_RECORD_IDENTITY_IPC_CHILD").is_none() {
        return;
    }
    let mut host = Host::with_identity("identity-action", false, false);
    let context = host.context();
    // It only writes the repository's local Git configuration, so the signed-out page may ask.
    host.send(json!({"type":"ticket_work_items_identity","context":context})).unwrap();
    let baseline = host.app.new_project_baseline.as_ref().expect("the identity form is open");
    let available = intcad_project::work_items::WorkItems::identity_available(&host.root);
    assert!(baseline.identity_mode, "the identity-only form opened (available={available:?}, plan={}, error={:?})",
        baseline.plan.is_some(), baseline.error);
    assert!(baseline.needs_identity, "Git has no identity here (available={available:?}, plan={}, error={:?})",
        baseline.plan.is_some(), baseline.error);

    // The old T3 name is gone: one identity IPC, not two.
    let error = host.send(json!({"type":"ticket_work_items_record_identity","context":context})).unwrap_err();
    assert!(error.contains("unknown") || error.contains("read-only"), "the old record route is gone: {error}");

    // The Assistant's own web actions and the control channel never reach the native form.
    let error = ui::agent_chat::web::act(&mut host.app, &host.ctx,
        r#"{"type":"ticket_work_items_identity","context":"1"}"#).unwrap_err();
    assert!(error.contains("unknown") || error.contains("not"), "{error}");
    assert!(host.app.new_project_baseline.is_some(), "the refused assistant action did not open the form");
    assert!(intcad_project::command::find("work_item.identity").is_none());
    assert!(intcad_project::command::find("project.identity").is_none());
    assert!(intcad_project::command::find("ticket_work_items_identity").is_none());
    assert!(intcad_project::command::find("ticket_work_items_record_identity").is_none());
}

#[test]
fn window_work_one_session() {
    let mut host = Host::new("window-one-session");
    let binding = ui::work_items_session::bind(&mut host.app, "g01")
        .expect("a signed-in window with a project and a copy binds");
    let lease = ui::work_items_session::admit(&mut host.app, &binding)
        .expect("an unchanged window admits its binding");
    assert_eq!(lease.actor().account, "alice");
    assert_eq!(lease.goal(), "g01");
    assert_eq!(lease.project(), host.root.as_path());
    assert_eq!(lease.copy(), host.root.as_path());
    assert_eq!(lease.branch(), Some("main"), "the active copy names its branch");

    let second = ui::work_items_session::bind(&mut host.app, "g02");
    assert!(second.is_err(), "a second bind in one window is refused: {second:?}");
    assert!(second.unwrap_err().to_string().contains("already has an assistant session"));

    // A page read and a real read-only history preview change no identity: only an
    // app-confirmed copy creation rebinds an active conversation.
    let (item, tip) = host.create_ticket();
    let history = host.open_ticket_history(&item, &tip);
    let open = &history["workItems"]["history"];
    assert!(matches!(open["status"].as_str(), Some("receipts" | "empty")), "a real history view is open: {history}");
    assert_eq!(open["item"], item);
    assert_eq!(open["target"], format!("refs/heads/task/{item}"));
    assert_eq!(open["tip"], tip);
    let _ = host.state();
    assert!(ui::work_items_session::admit(&mut host.app, &binding).is_ok(),
        "an open history preview and a page read do not rebind the conversation");
    let page = ui::agent_chat::web::act(&mut host.app, &host.ctx,
        &json!({"type": "window_work_bind", "goal": "g02"}).to_string()).unwrap_err();
    assert!(page.contains("unknown action"), "the page cannot bind a session: {page}");
    assert!(intcad_project::command::find("work_item.bind").is_none());
    assert!(intcad_project::command::find("assistant.bind").is_none());

    // Ending the conversation frees the slot. A lease already issued keeps its own work.
    ui::work_items_session::end(&mut host.app, &binding).expect("the active session ends");
    assert!(ui::work_items_session::admit(&mut host.app, &binding).is_err());
    assert_eq!(lease.actor().account, "alice", "an issued lease keeps its actor");
    assert_eq!(lease.goal(), "g01", "an issued lease keeps its goal");
    let next = ui::work_items_session::bind(&mut host.app, "g02").expect("the freed slot binds again");
    assert_eq!(next.session(), binding.session() + 1);
    assert!(ui::work_items_session::admit(&mut host.app, &next).is_ok());
    assert!(ui::work_items_session::admit(&mut host.app, &binding).is_err(),
        "the ended session's binding is not admitted");
}

#[test]
fn window_work_changed_before_approval() {
    let mut host = Host::new("window-changed-before-approval");
    let binding = ui::work_items_session::bind(&mut host.app, "g01").unwrap();
    let lease = ui::work_items_session::admit(&mut host.app, &binding).unwrap();

    host.set_account(None);
    let error = ui::work_items_session::admit(&mut host.app, &binding).unwrap_err();
    assert!(matches!(error, ui::work_items_session::BindError::SignedOut), "{error:?}");
    assert!(error.to_string().starts_with("sign in"), "{error}");
    assert_eq!(lease.actor().account, "alice", "a lease already issued keeps its work");

    host.set_account(Some("bob"));
    let error = ui::work_items_session::admit(&mut host.app, &binding).unwrap_err();
    assert!(matches!(error, ui::work_items_session::BindError::AccountChanged), "{error:?}");
    assert!(error.to_string().contains("account changed"), "{error}");

    host.set_account(Some("alice"));
    let error = ui::work_items_session::admit(&mut host.app, &binding).unwrap_err();
    assert!(matches!(error, ui::work_items_session::BindError::ContextChanged), "{error:?}");

    let other = Host::new("window-other-project");
    host.app.session.path = Some(other.design.to_string_lossy().into_owned());
    let error = ui::work_items_session::admit(&mut host.app, &binding).unwrap_err();
    assert!(matches!(error, ui::work_items_session::BindError::ProjectChanged), "{error:?}");
    assert!(error.to_string().contains("open project changed"), "{error}");

    host.app.session.path = Some(host.design.to_string_lossy().into_owned());
    host.git_text(&["switch", "-q", "-c", "work/window-alternate"]);
    let error = ui::work_items_session::admit(&mut host.app, &binding).unwrap_err();
    assert!(matches!(error, ui::work_items_session::BindError::CopyChanged), "{error:?}");
    assert!(error.to_string().contains("editing copy changed"), "{error}");
    host.git_text(&["switch", "-q", "main"]);

    ui::work_items_session::end(&mut host.app, &binding).unwrap();
    let error = ui::work_items_session::admit(&mut host.app, &binding).unwrap_err();
    assert!(matches!(error, ui::work_items_session::BindError::GoalEnded), "{error:?}");

    // The goal ended: the same window binds a new goal and the old binding stays refused.
    let next = ui::work_items_session::bind(&mut host.app, "g02").unwrap();
    assert!(ui::work_items_session::admit(&mut host.app, &next).is_ok());
    let old_admission = ui::work_items_session::admit(&mut host.app, &binding);
    assert!(old_admission.is_err(), "an ended goal does not admit its old binding");
    assert!(matches!(old_admission.unwrap_err(), ui::work_items_session::BindError::StaleBinding));

    // A second window is independent, and a restart is a different window.
    let mut second = Host::new("window-second");
    let second_binding = ui::work_items_session::bind(&mut second.app, "g01")
        .expect("a second window binds while the first one holds its session");
    let error = ui::work_items_session::admit(&mut second.app, &next).unwrap_err();
    assert!(matches!(error, ui::work_items_session::BindError::WrongWindow), "{error:?}");
    ui::work_items_session::end(&mut second.app, &second_binding).unwrap();
    assert!(ui::work_items_session::admit(&mut host.app, &next).is_ok(),
        "ending another window's session leaves this one bound");
}
