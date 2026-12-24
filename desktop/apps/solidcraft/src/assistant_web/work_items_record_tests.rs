//! T3: a save in a Work Items project records one local commit through the adoption path,
//! without changing the document, its undo history or its dirty state. Real Git; a headless
//! native owner. The Work Items page's record status, saved-changes banner and narrow IPC
//! routes are exercised through the same host functions the WebView calls.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use intcad_entitlement::Refusal;
use intcad_project::work_items::{Actor, CreateDraft, WorkItems};
use serde_json::{Value, json};

use super::test_support::Temp;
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
        AccountView { signed_in: true, account_label: Some("bob".into()), ..AccountView::signed_out() }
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
    // Fields drop after Drop::drop in declaration order; the owned folder goes last.
    #[allow(dead_code)] // owned for its Drop, never otherwise read
    root_owner: Temp,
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
        let root_owner = Temp::new(&format!(
            "record-host-{label}-{}",
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let root = root_owner.to_path_buf();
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
        app.preferences.unreleased_features = true;
        app.preferences.right_rail = true;
        app.preferences.right_rail_open = "tickets".into();
        ui::tickets::set_host(&mut app, true);
        ui::tickets::pass_host(&mut app);
        let ctx = egui::Context::default();
        ui::fonts::setup_bundled_fonts(&ctx);
        Self { app, ctx, root, design, root_owner }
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

    fn wait_recovery(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while ui::tickets::work_items_recovery_busy(&self.app) {
            ui::tickets::tick(&mut self.app);
            assert!(Instant::now() < deadline, "the recovery worker did not finish");
            std::thread::yield_now();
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
        let message = crate::assistant_ticket_writes_tests::stamp_tickets_message(&mut self.app, payload);
        ui::tickets::receive(&mut self.app, &self.ctx, &message)
    }

    /// A message from an archive control on this fixture's project.
    fn send_archive(&mut self, mut payload: Value) -> Result<(), String> {
        payload["root"] = json!(self.root);
        self.send(payload)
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
fn a_failed_recovery_keeps_the_goal_hold_and_a_successful_one_clears_it() {
    let mut host = Host::new("recovery-holds");
    let context = host.context();
    ui::tickets::test_mark_goal_uncertain(&mut host.app, "goal");
    assert!(ui::tickets::test_goal_held(&host.app, "goal"), "the test hold was not recorded");
    let gate = ui::tickets::test_stall_next_recovery_worker();
    ui::tickets::test_fail_next_recovery_worker();
    host.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
    assert!(ui::tickets::work_items_recovery_busy(&host.app));
    // Let a different owner finish recovery while this worker is still parked. It must not
    // consume the failure armed for this checkout's worker.
    let mut other = Host::new("interleaved-recovery");
    let other_context = other.context();
    other.send(json!({"type":"ticket_work_items_recovery_run","context":other_context})).unwrap();
    other.wait_recovery();
    gate.send(()).unwrap();
    host.wait_recovery();
    assert!(ui::tickets::test_goal_held(&host.app, "goal"),
        "a failed recovery cleared the uncertain goal hold");
    let state = host.state();
    assert!(state["workItemsUnrecorded"]["error"].is_object(),
        "a failed recovery must show an uncertain notice: {state}");
    assert!(other.state()["workItemsUnrecorded"]["error"].is_null(), "A's forced failure leaked into B");
    // A later, successful recovery of this checkout clears only its own hold.
    host.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
    host.wait_recovery();
    assert!(!ui::tickets::test_goal_held(&host.app, "goal"),
        "a successful recovery did not clear this checkout's hold");
}

#[test]
fn recovery_settlement_replaces_an_unverified_record_with_its_checked_result() {
    for landed in [false, true] {
        let mut host = Host::new("checked-record-recovery");
        let context = host.context();
        let journal = adoption_journal(&host, "checkedrecord", &design_bytes(5.0));
        let expected_commit = if landed {
            host.git_text(&["add", "--", &host.relative()]);
            host.git_text(&["commit", "-qm", "Save Box.sc"]);
            let mut saved: Value = serde_json::from_slice(&std::fs::read(&journal).unwrap()).unwrap();
            saved["commit"] = json!(host.head());
            saved["tree"] = json!(host.git_text(&["rev-parse", "HEAD^{tree}"]));
            std::fs::write(&journal, serde_json::to_vec(&saved).unwrap()).unwrap();
            Some(host.head())
        } else {
            None
        };
        let path = host.relative();
        ui::save_job::test_set_record_status(&mut host.app, host.root.clone(), Some(path),
            ui::save_job::RecordStateView::Unverified { reason: "lost record reply".into() });
        assert_eq!(host.state()["workItemsRecord"]["status"], "unverified");
        host.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
        host.wait_recovery();
        assert!(!journal.exists());
        let state = host.state();
        if let Some(commit) = expected_commit {
            assert_eq!(state["workItemsRecord"]["status"], "recorded", "{state}");
            assert_eq!(state["workItemsRecord"]["commit"], commit);
        } else {
            assert_eq!(state["workItemsRecord"]["status"], "notRecorded", "{state}");
            assert_eq!(state["workItemsUnrecorded"]["canRecord"], true);
            assert_eq!(state["workItemsUnrecorded"]["paths"], json!([host.relative()]));
        }
    }
}

#[test]
fn record_recovery_checks_saved_bytes_even_after_the_journal_is_gone() {
    for matches_history in [true, false] {
        let mut host = Host::new("recovery-without-journal");
        let context = host.context();
        let path = host.relative();
        let saved = if matches_history { std::fs::read(&host.design).unwrap() } else { design_bytes(7.0) };
        std::fs::remove_file(&host.design).unwrap();
        ui::save_job::test_set_record_status(&mut host.app, host.root.clone(), Some(path),
            ui::save_job::RecordStateView::Unverified { reason: "lost record reply".into() });
        host.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
        host.wait_recovery();
        let unavailable = host.state()["workItemsRecord"].clone();
        assert_eq!(unavailable["status"], "unverified");
        assert_eq!(unavailable["reason"]["action"], "recover");

        std::fs::write(&host.design, saved).unwrap();
        host.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
        host.wait_recovery();
        let checked = host.state()["workItemsRecord"].clone();
        if matches_history {
            assert_eq!(checked["status"], "recorded", "{checked}");
            assert_eq!(checked["commit"], host.head());
        } else {
            assert_eq!(checked["status"], "notRecorded", "{checked}");
            assert_eq!(checked["reason"]["action"], "retry");
        }
        assert_ne!(unavailable["reason"]["details"], "lost record reply", "read failure was silent");
    }
}

#[test]
fn record_now_recovery_checks_the_checkout_again_after_a_failed_readback() {
    for (language, previous_not_landed, saved_changes_left, neutral) in [
        ("en", false, false, "No saved changes are waiting to be recorded. The earlier recording could not be verified."),
        ("zh", true, false, "没有等待记录的已保存改动。之前的那次记录无法核实。"),
        ("en", true, true, ""),
    ] {
        let mut host = Host::new("record-now-recovery");
        host.app.preferences.language = language.into();
        let context = host.context();
        let base = host.head();
        let original = std::fs::read(&host.design).unwrap();
        if previous_not_landed {
            // A prior recovery can verify nonpublication and remove the journal without
            // there being a receipt available to this Check.
            let journal = adoption_journal(&host, "recordnow", &design_bytes(5.0));
            let git = intcad_project::work_items::Git::open(&host.root).unwrap();
            assert!(matches!(intcad_project::work_items::recover(&git).unwrap().as_slice(),
                [intcad_project::work_items::Recovery::SavedNotRecorded { .. }]));
            assert!(!journal.exists());
        } else {
            std::fs::write(&host.design, design_bytes(5.0)).unwrap();
        }
        std::fs::write(&host.design, original).unwrap();
        ui::save_job::test_set_record_status(&mut host.app, host.root.clone(), None,
            ui::save_job::RecordStateView::Unverified { reason: "lost Record now reply".into() });

        host.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
        intcad_project::work_items::git::set_test_fail_command_after("status", 0);
        host.wait_recovery();
        let unavailable = host.state()["workItemsRecord"].clone();
        assert_eq!(unavailable["status"], "unverified", "{unavailable}");
        assert_eq!(unavailable["reason"]["action"], "recover");
        assert!(unavailable["reason"]["details"].as_str().unwrap().contains("injected read failure"), "{unavailable}");

        if saved_changes_left {
            std::fs::write(&host.design, design_bytes(7.0)).unwrap();
        }
        host.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
        host.wait_recovery();
        let state = host.state();
        let checked = &state["workItemsRecord"];
        if saved_changes_left {
            assert_eq!(checked["status"], "notRecorded", "{checked}");
            assert_eq!(checked["reason"]["action"], "none", "Record now has no single-design Retry");
            assert_eq!(state["workItemsUnrecorded"]["canRecord"], true, "{state}");
            assert_eq!(state["workItemsUnrecorded"]["paths"], json!([host.relative()]));
        } else {
            assert_eq!(checked["status"], "checkSettled", "{checked}");
            assert!(checked["commit"].is_null() && checked["reason"].is_null(), "{checked}");
            assert_eq!(state["strings"]["workItemsRecordCheckSettled"], neutral);
            assert!(host.app.status.as_ref().is_some_and(|(text, _, error)| text == neutral && !*error));
        }
        assert_eq!(host.head(), base, "checking must not record another version");
    }
}

#[test]
fn record_now_recovery_uses_verified_adoption_even_if_the_status_read_fails() {
    for landed in [false, true] {
        let mut host = Host::new("record-now-verified");
        let context = host.context();
        let journal = adoption_journal(&host, "verifiedrecord", &design_bytes(5.0));
        if landed {
            host.git_text(&["add", "--", &host.relative()]);
            host.git_text(&["commit", "-qm", "Record saved designs"]);
            let mut saved: Value = serde_json::from_slice(&std::fs::read(&journal).unwrap()).unwrap();
            saved["commit"] = json!(host.head());
            saved["tree"] = json!(host.git_text(&["rev-parse", "HEAD^{tree}"]));
            std::fs::write(&journal, serde_json::to_vec(&saved).unwrap()).unwrap();
        }
        ui::save_job::test_set_record_status(&mut host.app, host.root.clone(), None,
            ui::save_job::RecordStateView::Unverified { reason: "lost Record now reply".into() });

        host.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
        intcad_project::work_items::git::set_test_fail_command_after("status", 0);
        host.wait_recovery();
        assert!(!journal.exists());
        let checked = host.state()["workItemsRecord"].clone();
        if landed {
            assert_eq!(checked["status"], "recorded", "{checked}");
            assert_eq!(checked["commit"], host.head());
        } else {
            assert_eq!(checked["status"], "notRecorded", "{checked}");
            assert_eq!(checked["reason"]["action"], "none");
        }
    }
}

#[test]
fn recovery_settlement_keeps_holds_while_a_manual_archive_is_unresolved() {
    let mut host = Host::new("manual-recovery-holds");
    let context = host.context();
    let journal = adoption_journal(&host, "manualholds", &design_bytes(6.0));
    let mut saved: Value = serde_json::from_slice(&std::fs::read(&journal).unwrap()).unwrap();
    saved["base"] = json!("0".repeat(40));
    std::fs::write(&journal, serde_json::to_vec(&saved).unwrap()).unwrap();
    ui::tickets::test_mark_goal_uncertain(&mut host.app, "goal");
    for _ in 0..2 {
        host.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
        host.wait_recovery();
        let state = host.state();
        assert!(!journal.exists(), "recovery did not archive the journal");
        assert!(state["workItemsUnrecorded"]["manual"].as_array().unwrap().iter()
            .any(|entry| entry.as_str().unwrap().ends_with("manualholds")), "{state}");
        assert!(ui::tickets::test_goal_held(&host.app, "goal"), "recovery cleared the hold for unresolved work");
    }
}

#[test]
fn a_hidden_tickets_view_still_completes_a_recovery_on_the_always_run_logic_path() {
    let mut host = Host::new("hidden-recovery");
    let context = host.context();
    let gate = ui::tickets::test_stall_next_recovery_worker();
    host.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
    assert!(ui::tickets::work_items_recovery_busy(&host.app));
    // Home skips the Tickets frame and the painted window; only the always-run logic remains.
    host.app.home.open = true;
    host.app.preferences.right_rail_open.clear();
    gate.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while ui::tickets::work_items_recovery_busy(&host.app) {
        host.app.logic(&host.ctx);
        assert!(Instant::now() < deadline,
            "a hidden view never reconciled the recovery from the always-run frame path");
        std::thread::yield_now();
    }
    assert!(!ui::tickets::work_items_recovery_busy(&host.app));
}

/// Open a second real project with `Box.sc` and make it the active tab.
fn open_second_project(app: &mut SolveApp) -> (PathBuf, u64, Temp) {
    let owner = Temp::new("record-second");
    let root = owner.to_path_buf();
    let out = std::process::Command::new("git").current_dir(&root).args(["init", "-qb", "main"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let git = |args: &[&str]| {
        let output = std::process::Command::new("git").current_dir(&root).args(args).output().unwrap();
        assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    };
    git(&["config", "user.name", "Second Project"]);
    git(&["config", "user.email", "second@example.invalid"]);
    let path = root.join("Box.sc");
    let mut session = Session::default();
    session.execute("solid.box", &json!({"length": 2, "width": 3, "height": 4})).unwrap();
    std::fs::write(&path, solidcraft_engine::io::write_design(&session.doc)).unwrap();
    intcad_project::project::attach(&path).unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "second"]);
    session.path = Some(path.to_string_lossy().into_owned());
    session.mark_saved();
    let uid = session.uid;
    ui::documents::open_tab(app, session).unwrap();
    let index = ui::documents::open_sessions(app).len() - 1;
    ui::documents::switch(app, index);
    (root, uid, owner)
}

#[test]
fn a_late_inspect_does_not_clobber_another_projects_banner() {
    let mut host = Host::new("inspect-stale");
    host.change_design();
    std::fs::write(&host.design, solidcraft_engine::io::write_design(&host.app.session.doc)).unwrap();
    ui::tickets::tick(&mut host.app);
    let context = host.context();
    let gate = ui::tickets::test_stall_next_inspect_worker();
    host.send(json!({"type":"ticket_work_items_record_inspect","context":context})).unwrap();
    assert!(ui::tickets::work_items_inspect_busy(&host.app));
    let (_root_b, _, _owner_b) = open_second_project(&mut host.app);
    ui::tickets::tick(&mut host.app);
    ui::tickets::test_set_record_error(&mut host.app,
        intcad_project::work_items::PageError::refused(
            intcad_project::work_items::RefusalReason::TryAgain, "B banner error marker"));
    gate.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while ui::tickets::work_items_inspect_busy(&host.app) {
        host.app.logic(&host.ctx);
        assert!(Instant::now() < deadline, "the late inspect did not finish");
        std::thread::yield_now();
    }
    let state = host.state();
    assert_eq!(state["workItemsUnrecorded"]["error"]["details"], "B banner error marker", "{state}");
    assert!(state["workItemsUnrecorded"]["paths"].as_array().unwrap().is_empty(),
        "A's inspected rows clobbered B's banner: {state}");
    assert!(state["workItemsUnrecorded"]["inspect"].is_null(), "{state}");
}

#[test]
fn an_inspect_worker_past_its_deadline_is_released_with_a_typed_error() {
    let mut host = Host::new("inspect-deadline");
    host.change_design();
    std::fs::write(&host.design, solidcraft_engine::io::write_design(&host.app.session.doc)).unwrap();
    ui::tickets::tick(&mut host.app);
    let context = host.context();
    let gate = ui::tickets::test_stall_next_inspect_worker();
    host.send(json!({"type":"ticket_work_items_record_inspect","context":context})).unwrap();
    assert!(ui::tickets::work_items_inspect_busy(&host.app));
    ui::tickets::test_age_inspect_worker(&mut host.app);
    host.app.logic(&host.ctx);
    assert!(!ui::tickets::work_items_inspect_busy(&host.app),
        "a hung Inspect kept owner_operation_busy forever");
    let state = host.state();
    let details = state["workItemsUnrecorded"]["error"]["details"].as_str().unwrap_or_default();
    assert!(details.contains("Inspect") || details.contains("inspect") || details.contains("too long"),
        "the released Inspect did not leave a typed error: {details}");
    drop(gate);
}

#[test]
fn a_late_recovery_queues_its_reload_for_its_admitted_root_only() {
    let mut host = Host::new("recovery-late-root");
    let root_a = host.root.clone();
    ui::tickets::test_set_recovery_worker_outcomes(&root_a, vec![
        intcad_project::work_items::Recovery::PublicationCompleted {
            action: "late-a".into(), paths: vec!["Box.sc".into()],
        },
    ]);
    let gate = ui::tickets::test_stall_next_recovery_worker();
    ui::tickets::test_start_recovery_worker(&mut host.app, &host.ctx).unwrap();
    let (root_b, _, _owner_b) = open_second_project(&mut host.app);
    ui::tickets::tick(&mut host.app);
    gate.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while ui::tickets::work_items_recovery_busy(&host.app) {
        host.app.logic(&host.ctx);
        assert!(Instant::now() < deadline, "the late recovery did not finish");
        std::thread::yield_now();
    }
    assert!(ui::tickets::test_pending_reload_roots(&host.app).contains(&root_a),
        "A's recovery reload was discarded when B was current");
    assert!(!ui::tickets::test_pending_reload_roots(&host.app).contains(&root_b));
    let state = host.state();
    assert!(state["workItemsUnrecorded"]["error"].is_null(), "{state}");
}

#[test]
fn an_unreadable_checkout_defers_a_recovery_result_and_its_reload() {
    let mut host = Host::new("recovery-unreadable");
    host.context();
    let root_a = host.root.clone();
    let old_uid = host.app.session.uid;
    ui::tickets::test_mark_goal_uncertain(&mut host.app, "goal");
    assert!(ui::tickets::test_goal_held_at(&host.app, &root_a, "goal"));
    ui::tickets::test_set_recovery_worker_outcomes(&root_a, vec![
        intcad_project::work_items::Recovery::PublicationCompleted {
            action: "late-unreadable".into(), paths: vec!["Box.sc".into()],
        },
    ]);
    let gate = ui::tickets::test_stall_next_recovery_worker();
    ui::tickets::test_start_recovery_worker(&mut host.app, &host.ctx).unwrap();
    let manifest = root_a.join(".intcad/project.toml");
    let original = std::fs::read(&manifest).unwrap();
    let installed = design_bytes(11.0);
    std::fs::write(&host.design, &installed).unwrap();
    std::fs::write(&manifest, b"[incomplete").unwrap();
    gate.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while ui::tickets::test_recovery_worker_running(&host.app) {
        host.app.logic(&host.ctx);
        assert!(Instant::now() < deadline, "the recovery worker did not finish");
        std::thread::yield_now();
    }
    assert!(ui::tickets::test_goal_held_at(&host.app, &root_a, "goal"));
    assert!(ui::tickets::test_pending_reload_roots(&host.app).is_empty());
    assert!(ui::tickets::work_items_recovery_busy(&host.app));
    assert!(!ui::save_job::start(&mut host.app, "file.save", json!({})));
    assert!(!ui::save_job::start(&mut host.app, "file.save_as", json!({"path": root_a.join("Copy.sc")})));
    assert!(ui::tickets::test_edit_blocked_path(&host.app, &host.design));
    assert_eq!(host.app.run("edit.undo", json!({})).unwrap_err(), "a file operation is in progress");
    let (root_b, _, _owner_b) = open_second_project(&mut host.app);
    std::fs::write(manifest, original).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ui::tickets::test_pending_reload_roots(&host.app).contains(&root_a) {
        assert!(ui::tickets::test_save_blocked(
            &host.app, "file.save_as", &json!({"path": root_a.join("Copy.sc")}),
        ));
        host.app.logic(&host.ctx);
        assert!(Instant::now() < deadline, "the deferred recovery did not queue its reload");
        std::thread::yield_now();
    }
    assert!(!ui::tickets::test_goal_held_at(&host.app, &root_a, "goal"));
    assert!(!ui::tickets::test_pending_reload_roots(&host.app).contains(&root_b));
    activate_root(&mut host.app, &root_a);
    let deadline = Instant::now() + Duration::from_secs(10);
    while host.app.session.uid == old_uid || !host.app.file_load.idle() {
        assert!(ui::tickets::test_save_blocked(
            &host.app, "file.save_as", &json!({"path": root_a.join("Copy.sc")}),
        ));
        ui::tickets::tick(&mut host.app);
        host.app.logic(&host.ctx);
        assert!(Instant::now() < deadline, "the installed design did not reload");
        std::thread::yield_now();
    }
    let mut expected = solidcraft_engine::io::read_design(&installed).unwrap();
    expected.name.clone_from(&host.app.session.doc.name);
    assert_eq!(solidcraft_engine::io::write_design(&host.app.session.doc), solidcraft_engine::io::write_design(&expected));
    std::fs::remove_dir_all(root_b).unwrap();
}

#[test]
fn a_late_lock_recovery_queues_its_reload_for_its_admitted_root_only() {
    let mut host = Host::new("lock-late-root");
    let root_a = host.root.clone();
    ui::tickets::test_set_lock_worker_outcomes(&root_a, vec![
        intcad_project::work_items::Recovery::PublicationRestored {
            action: "late-lock".into(), paths: vec!["Box.sc".into()],
        },
    ]);
    ui::tickets::test_start_lock_worker(&mut host.app, &host.ctx).unwrap();
    let (_root_b, _, _owner_b) = open_second_project(&mut host.app);
    ui::tickets::tick(&mut host.app);
    let deadline = Instant::now() + Duration::from_secs(20);
    while ui::tickets::work_items_lock_busy(&host.app) {
        host.app.logic(&host.ctx);
        assert!(Instant::now() < deadline, "the late lock recovery did not finish");
        std::thread::yield_now();
    }
    assert!(ui::tickets::test_pending_reload_roots(&host.app).contains(&root_a),
        "A's lock-recovery path install was discarded when B was current");
    let state = host.state();
    assert!(state["workItemsUnrecorded"]["error"].is_null(), "{state}");
}

#[test]
fn another_projects_inspect_does_not_take_the_arming_threads_gate() {
    let gate = ui::tickets::test_stall_next_inspect_worker();
    let completed = std::thread::spawn(|| {
        let mut host = Host::new("inspect-independent");
        host.change_design();
        std::fs::write(&host.design, solidcraft_engine::io::write_design(&host.app.session.doc)).unwrap();
        ui::tickets::tick(&mut host.app);
        let context = host.context();
        host.send(json!({"type":"ticket_work_items_record_inspect","context":context})).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while ui::tickets::work_items_inspect_busy(&host.app) && Instant::now() < deadline {
            host.app.logic(&host.ctx);
            std::thread::yield_now();
        }
        !ui::tickets::work_items_inspect_busy(&host.app)
    }).join().unwrap();
    drop(gate);
    assert!(completed, "an unrelated Inspect waited on the arming thread's gate");
}

#[test]
fn inspect_reads_the_reported_blobs_on_a_worker() {
    let mut host = Host::new("inspect-worker");
    host.change_design();
    std::fs::write(&host.design, solidcraft_engine::io::write_design(&host.app.session.doc)).unwrap();
    ui::tickets::tick(&mut host.app);
    let context = host.context();
    assert!(!ui::tickets::work_items_unrecorded(&host.app).is_empty(),
        "the fixture did not report an unrecorded change");
    let gate = ui::tickets::test_stall_next_inspect_worker();
    host.send(json!({"type":"ticket_work_items_record_inspect","context":context})).unwrap();
    assert!(ui::tickets::work_items_inspect_busy(&host.app),
        "Inspect ran on the window thread instead of a worker");
    let state = host.state();
    assert_eq!(state["workItemsUnrecorded"]["recoveryRunning"], true,
        "the page must show its reading state while Inspect runs: {state}");
    gate.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while ui::tickets::work_items_inspect_busy(&host.app) {
        host.app.logic(&host.ctx);
        assert!(Instant::now() < deadline, "the inspect worker did not finish");
        std::thread::yield_now();
    }
    let state = host.state();
    assert!(state["workItemsUnrecorded"]["inspect"].as_array().is_some_and(|entries| !entries.is_empty()),
        "Inspect did not show the reported blobs: {state}");
}

#[test]
fn a_recovery_request_waits_for_a_save_that_owns_the_checkout() {
    let mut host = Host::new("recovery-during-save");
    let context = host.context();
    let uid = host.app.session.uid;
    ui::save_job::begin_test_save(&mut host.app, uid);
    let error = host.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap_err();
    assert!(error.contains("Wait"), "recovery started while a save was writing: {error}");
    assert!(!ui::tickets::work_items_recovery_busy(&host.app));
    ui::save_job::end_test_save(&mut host.app);
}

#[test]
fn a_save_waits_for_a_recovery_that_owns_the_checkout() {
    let mut host = Host::new("save-during-recovery");
    host.change_design();
    let published = std::fs::read(&host.design).unwrap();
    let context = host.context();
    let gate = ui::tickets::test_stall_next_recovery_worker();
    host.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
    assert!(ui::tickets::work_items_recovery_busy(&host.app));
    assert!(!ui::save_job::start(&mut host.app, "file.save", json!({})),
        "a save started while recovery owned the design");
    assert!(host.app.status.as_ref().is_some_and(|(text, _, _)| text.contains("recording")),
        "the refused save must show a plain wait status");
    assert_eq!(std::fs::read(&host.design).unwrap(), published,
        "the refused save changed the design file during recovery");
    gate.send(()).unwrap();
    host.wait_recovery();
}

#[test]
fn recovery_runs_off_the_owner_and_reconciles_after_the_view_closes() {
    let mut host = Host::new("recovery-worker");
    let context = host.context();
    let gate = ui::tickets::test_stall_next_recovery_worker();
    host.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
    let state = host.state();
    assert_eq!(state["workItemsUnrecorded"]["recoveryRunning"], true,
        "recovery did not start on a worker: {}", state["workItemsUnrecorded"]);
    assert!(ui::tickets::work_items_recovery_busy(&host.app));
    let duplicate = host.send(json!({"type":"ticket_work_items_recovery_run","context":context}));
    assert!(duplicate.is_err(), "a visible running recovery refuses a second submission");
    assert!(duplicate.unwrap_err().contains("Wait"),
        "one owner-operation refusal covers a second recovery");
    let error = host.app.run("solid.box", json!({"length": 1, "width": 1, "height": 1})).unwrap_err();
    assert!(error.contains("file operation is in progress"), "recovery must gate design edits: {error}");
    host.app.preferences.right_rail_open.clear();
    gate.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while ui::tickets::work_items_recovery_busy(&host.app) {
        ui::tickets::tick(&mut host.app);
        assert!(Instant::now() < deadline, "recovery did not reconcile after the view closed");
        std::thread::yield_now();
    }
    let state = host.state();
    assert_eq!(state["workItemsUnrecorded"]["recoveryRunning"], false);
    assert!(state["workItemsUnrecorded"]["error"].is_null(), "{}", state["workItemsUnrecorded"]);
}

#[test]
fn a_forged_page_summary_action_and_file_are_overwritten_from_typed_codes() {
    let mut state = json!({
        "error": {
            "situation": "refused",
            "refusal": "save_or_discard_changes",
            "details": "raw git -c core.hooksPath=/tmp/x add -- Box.sc",
            "summary": "forged summary",
            "next": "forged next",
            "action": "recover",
            "file": "C:\\x\\evil\u{202E}.sc"
        }
    });
    ui::tickets::localize_for_test(&mut state, "en");
    let error = &state["error"];
    assert_eq!(error["summary"], "Your changes to \u{2068}evil.sc\u{2069} have not been saved.");
    assert_eq!(error["next"], "Save or discard them, then try again.");
    assert_eq!(error["action"], "none");
    assert_eq!(error["file"], "evil.sc");
    assert!(!error["summary"].as_str().unwrap().contains("forged"), "{error}");
}

#[test]
fn record_status_controls_match_the_route_that_can_succeed() {
    let mut host = Host::new("record-controls");
    let root = host.root.clone();
    let saved = host.relative();
    let failure = |retryable: bool, identity: bool| ui::save_job::RecordStateView::NotRecorded {
        reason: "the injector refused the record".into(),
        situation: intcad_project::work_items::Situation::NotRecorded,
        retryable,
        identity,
    };

    // A failed saved design may retry that same save.
    ui::save_job::test_set_record_status(&mut host.app, root.clone(), Some(saved.clone()), failure(true, false));
    let reason = host.state()["workItemsRecord"]["reason"].clone();
    assert_eq!(reason["action"], "retry", "{reason}");
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_record_retry","context":context})).unwrap();
    host.wait_record();
    ui::save_job::test_set_record_status(&mut host.app, root.clone(), Some(saved.clone()), failure(true, false));
    let second = root.join("Another.sc");
    std::fs::copy(&host.design, &second).unwrap();
    let mut other = Session::default();
    other.path = Some(second.to_string_lossy().into_owned());
    ui::documents::open_tab(&mut host.app, other).unwrap();
    let index = ui::documents::open_sessions(&host.app).len() - 1;
    ui::documents::switch(&mut host.app, index);
    let state = host.state();
    assert_eq!(state["workItemsRecord"]["reason"]["action"], "none", "{state}");
    assert!(state["workItemsRecord"]["reason"]["next"].as_str().unwrap().contains("Open"));
    assert!(host.send(json!({"type":"ticket_work_items_record_retry","context":state["workItemsContext"]})).is_err());
    ui::documents::switch(&mut host.app, 0);

    // A failed Record now is not a saved design: Retry would be refused natively.
    ui::save_job::test_set_record_status(&mut host.app, root.clone(), None, failure(true, false));
    let reason = host.state()["workItemsRecord"]["reason"].clone();
    assert_eq!(reason["action"], "none", "{reason}");
    let next = reason["next"].as_str().unwrap();
    assert!(next.contains("Refresh") && !next.contains("Retry"), "{reason}");

    // A non-retryable saved-design failure offers no retry and says what to do instead.
    ui::save_job::test_set_record_status(&mut host.app, root.clone(), Some(saved.clone()), failure(false, false));
    let reason = host.state()["workItemsRecord"]["reason"].clone();
    assert_eq!(reason["action"], "none", "{reason}");
    let next = reason["next"].as_str().unwrap();
    assert!(next.contains("Save the design again") && !next.contains("Retry"), "{reason}");

    // A missing identity keeps the one identity route even for Record now.
    ui::save_job::test_set_record_status(&mut host.app, root, None, failure(true, true));
    let reason = host.state()["workItemsRecord"]["reason"].clone();
    assert_eq!(reason["action"], "identity", "{reason}");
}

#[test]
fn uncertain_record_outcomes_never_offer_to_save_again() {
    use intcad_project::work_items::{RecordOutcome, Situation};
    for language in ["en", "zh"] {
        for (published, situation, path, retryable, identity) in [
            (true, Situation::NotRecorded, true, false, false),
            (true, Situation::NotRecorded, false, true, true),
            (false, Situation::Incomplete, false, true, false),
            (false, Situation::Interrupted, true, true, false),
        ] {
            let mut host = Host::new("record-outcome");
            host.app.preferences.language = language.into();
            let _language = ui::i18n::scope(language);
            let path = path.then(|| host.relative());
            ui::save_job::test_complete_record_outcome(&mut host.app, host.root.clone(), path,
                RecordOutcome::NotRecorded { reason: "internal detail".into(), published, situation, retryable, identity });
            let state = host.state();
            let reason = &state["workItemsRecord"]["reason"];
            assert_eq!(state["workItemsRecord"]["status"], "unverified", "{state}");
            assert_eq!(reason["action"], "recover");
            assert_eq!(reason["summary"], if language == "en" {
                "We couldn't verify what changed."
            } else { "无法确认发生了哪些更改。" });
            assert_eq!(reason["next"], if language == "en" {
                "Use Recover to check before trying again."
            } else { "请先使用“恢复”检查，再重试。" });
            assert_eq!(host.app.status.as_ref().unwrap().0, reason["summary"].as_str().unwrap());
        }
        let mut host = Host::new("record-incomplete-files");
        host.app.preferences.language = language.into();
        let _language = ui::i18n::scope(language);
        let commit = host.head();
        ui::save_job::test_complete_record_outcome(&mut host.app, host.root.clone(), None, RecordOutcome::Recorded {
            commit, tree: "tree-id".into(), paths: Vec::new(), warning: Some("raw journal error".into()),
        });
        let state = host.state();
        let warning = &state["workItemsRecord"]["warning"];
        let summary = if language == "en" {
            "Your change was recorded, but some project files may be incomplete."
        } else {
            "你的更改已记录，但部分项目文件可能不完整。"
        };
        assert_eq!(state["workItemsRecord"]["status"], "recordedIncomplete");
        assert_eq!(warning["summary"], summary);
        assert_eq!(warning["action"], "recover");
        assert_eq!(host.app.status.as_ref().unwrap().0, summary);
    }
}

#[test]
fn a_record_that_wrote_nothing_names_only_its_available_next_step() {
    use intcad_project::work_items::Situation;
    let mut host = Host::new("record-no-write");
    let matching = host.relative();
    for (path, retryable, action, summaries, next_steps) in [
        (Some(matching.as_str()), true, "retry",
            ["Your file is saved. It has not been recorded as a version yet.", "文件已保存，但尚未记录为版本。"],
            ["Use Retry to record it.", "请使用“重试”来记录。"]),
        (Some("Another.sc"), true, "none",
            ["Your saved design was not recorded.", "已保存的设计尚未记录。"],
            ["Open the design you saved, then use Retry.", "请打开之前保存的设计，再选择“重试”。"]),
        (Some(matching.as_str()), false, "none",
            ["Your change was saved but could not be recorded.", "更改已保存，但无法记录。"],
            ["Save the design again, then try recording it.", "请重新保存设计，然后再次尝试记录。"]),
        (None, true, "none",
            ["Record now did not record the project changes.", "“立即记录”未能记录项目更改。"],
            ["Refresh to check the project, then try again.", "请刷新以检查项目，然后重试。"]),
    ] {
        for (index, language) in ["en", "zh"].into_iter().enumerate() {
            host.app.preferences.language = language.into();
            ui::save_job::test_set_record_status(&mut host.app, host.root.clone(), path.map(str::to_owned),
                ui::save_job::RecordStateView::NotRecorded {
                    reason: "raw detail".into(), situation: Situation::NotRecorded, retryable, identity: false,
                });
            let state = host.state();
            let reason = &state["workItemsRecord"]["reason"];
            assert_eq!(reason["action"], action);
            assert_eq!(reason["summary"], if action == "retry" { "" } else { summaries[index] });
            assert_eq!(reason["next"], next_steps[index]);
            assert_eq!(host.app.status.as_ref().unwrap().0, summaries[index]);
        }
    }
}

#[test]
fn a_live_journal_reports_busy_before_recovery_is_available() {
    use intcad_project::work_items::{Git, Lock};
    let mut host = Host::new("record-live-journal");
    host.state(); // Spend the project-open admission before the journal appears.
    let writer = Git::open(&host.root).unwrap();
    let held = Lock::acquire(&writer).unwrap();
    let journal = writer.private("journal").unwrap().join("active.json");
    std::fs::write(&journal, b"{}").unwrap();
    let head = host.head();
    let context = host.context();
    host.change_design();
    host.save("file.save", json!({}));
    assert!(!host.app.session.is_dirty());
    for (route, expected_action) in [(None, "retry"), (Some("ticket_work_items_record_now"), "retry_read")] {
        if let Some(route) = route {
            host.send(json!({"type":route,"context":context})).unwrap();
            host.wait_record();
        }
        let state = host.state();
        let reason = &state["workItemsRecord"]["reason"];
        assert_eq!(reason["situation"], "busy", "{reason}");
        assert_eq!(reason["action"], expected_action, "{reason}");
        assert!(state["workItemsUnrecorded"]["lock"].is_null(), "a known live writer must not offer Recover");
        assert_ne!(state["workItemsUnrecorded"]["error"]["action"], "recover");
        assert_eq!(host.head(), head);
        assert_eq!(std::fs::read(&journal).unwrap(), b"{}");
    }
    drop(held);
    host.send(json!({"type":"ticket_work_items_record_now","context":context})).unwrap();
    host.wait_record();
    let state = host.state();
    assert_eq!(state["workItemsRecord"]["status"], "unverified");
    assert_eq!(state["workItemsRecord"]["reason"]["action"], "recover");
    assert_eq!(host.head(), head);
    assert_eq!(std::fs::read(&journal).unwrap(), b"{}");
}

#[test]
fn capture_read_failures_offer_the_read_again_control() {
    use intcad_project::work_items::{ActionError, GitError};
    let mut host = Host::new("record-capture-read");
    let head = host.head();
    for (failure, situation, summaries) in [
        ((|| GitError::CheckoutRead("injected capture read".into())) as fn() -> GitError, "checkout_read",
            ["The project folder could not be checked.", "无法检查项目文件夹。"]),
        ((|| GitError::ReadLimited) as fn() -> GitError, "slow",
            ["Reading the project history took too long.", "读取项目历史耗时过长。"]),
    ] {
        for (index, language) in ["en", "zh"].into_iter().enumerate() {
            host.app.preferences.language = language.into();
            ui::save_job::after_save(&mut host.app, Some(Err(ActionError::Git(failure()))));
            let page = host.state();
            let reason = &page["workItemsRecord"]["reason"];
            assert_eq!(reason["situation"], situation);
            assert_eq!(reason["action"], "retry_read");
            assert_eq!(reason["summary"], summaries[index]);
            host.send(json!({"type":"ticket_work_items_refresh","context":page["workItemsContext"]})).unwrap();
            assert!(!ui::save_job::record_busy(&host.app));
            assert_eq!(host.head(), head);
        }
    }
}

#[test]
fn save_during_an_outside_operation_does_not_capture_or_record() {
    let mut host = Host::new("save-with-operation");
    let git = intcad_project::work_items::Git::open(&host.root).unwrap();
    let head = host.head();
    let marker = git.git_dir().join("MERGE_HEAD");
    std::fs::write(&marker, format!("{head}\n")).unwrap();
    let before = std::fs::read(&host.design).unwrap();
    host.change_design();
    host.save("file.save", json!({}));
    assert_ne!(std::fs::read(&host.design).unwrap(), before, "the design itself was saved");
    assert!(!host.app.session.is_dirty());
    assert_eq!(host.head(), head);
    let object = git.text(&["hash-object", "--", &host.relative()]).unwrap();
    assert_eq!(git.object_kind(&object).unwrap(), None, "capture must not write an object");
    let state = host.state();
    let error = &state["workItemsRecord"]["reason"];
    assert_eq!(error["situation"], "unfinished_project");
    assert_eq!(error["action"], "none");
    assert_eq!(error["summary"], "Your design was saved but not recorded. An operation outside IntCAD has not finished.");
    std::fs::remove_file(marker).unwrap();
    host.change_design();
    host.save("file.save", json!({}));
    assert_ne!(host.head(), head);
}

#[test]
fn record_checkout_change_keeps_the_refresh_control() {
    let mut host = Host::new("record-checkout-change");
    for (language, summary, next) in [
        ("en", "The project changed since you looked.", "Refresh, then try again."),
        ("zh", "自你上次查看后项目已变化。", "请刷新后重试。"),
    ] {
        host.app.preferences.language = language.into();
        for path in [Some(host.relative()), None] {
            ui::save_job::test_complete_changed_record(&mut host.app, host.root.clone(), path);
            let state = host.state();
            let error = &state["workItemsRecord"]["reason"];
            assert_eq!(error["refusal"], "checkout_changed");
            assert_eq!(error["action"], "refresh");
            assert_eq!(error["summary"], summary);
            assert_eq!(error["next"], next);
            assert_eq!(host.app.status.as_ref().unwrap().0, summary);
        }
    }
}

#[test]
fn panel_save_failure_explains_and_recovers() {
    let mut host = Host::new("panel-save-retry");
    let count = host.count();
    let before = std::fs::read(&host.design).unwrap();
    host.change_design();
    ui::save_job::test_fail_record_spawn();
    host.save("file.save", json!({}));
    let saved = std::fs::read(&host.design).unwrap();
    assert_ne!(saved, before);
    assert_eq!(host.count(), count);
    let state = host.state();
    let record = &state["workItemsRecord"];
    assert_eq!(record["status"], "notRecorded", "{record}");
    assert!(record["commit"].is_null(), "{record}");
    assert_eq!(record["reason"]["action"], "retry", "{record}");
    host.send(json!({"type":"ticket_work_items_record_retry","context":state["workItemsContext"]})).unwrap();
    host.wait_record();
    assert_eq!(host.count(), count + 1);
    assert_eq!(host.show_bytes("HEAD:Box.sc"), saved);
    assert_eq!(host.state()["workItemsRecord"]["status"], "recorded");
    assert_eq!(record["fileOutcome"], "saved", "file result is independent of recording: {record}");
}

#[test]
fn panel_save_failure_reports_disk_failure_without_claiming_rollback() {
    let mut host = Host::new("panel-save-disk-failed");
    let before = host.head();
    host.change_design();
    // A directory at the file destination makes the actual disk replacement fail.
    let design = host.design.clone();
    ui::save_job::test_before_save(move || {
        std::fs::remove_file(&design).unwrap();
        std::fs::create_dir(&design).unwrap();
    });
    host.save("file.save", json!({"overwrite": true}));
    assert!(host.design.is_dir());
    assert!(host.app.session.is_dirty());
    assert_eq!(host.head(), before);
    let record = &host.state()["workItemsRecord"];
    assert_eq!(record["status"], "unverified", "disk failure must be visible: {record}");
    assert_eq!(record["fileOutcome"], "unverified", "{record}");
    assert_eq!(record["versionOutcome"], "notAttempted", "{record}");
    assert_eq!(record["reason"]["summary"], "We couldn't verify what changed.");
    assert_eq!(record["reason"]["action"], "none");
}

#[test]
fn panel_save_failure_does_not_guess_after_record_worker_loss() {
    let mut host = Host::new("panel-save-lost-reply");
    let count = host.count();
    host.change_design();
    ui::save_job::test_record_worker_hooks(|| {}, || panic!("drop the record reply after publication"));
    host.save("file.save", json!({}));
    assert_eq!(host.count(), count + 1, "the missing reply does not mean nothing changed");
    let record = &host.state()["workItemsRecord"];
    assert_eq!(record["status"], "unverified", "{record}");
    assert_eq!(record["fileOutcome"], "saved", "{record}");
    assert_eq!(record["reason"]["summary"], "We couldn't verify what changed.");
    assert_eq!(record["reason"]["action"], "recover");
}

#[test]
fn panel_save_failure_tracks_the_save_as_destination() {
    let mut host = Host::new("panel-save-as-destination");
    let source = host.design.clone();
    let destination = host.root.join("Other.sc");
    std::fs::create_dir(&destination).unwrap();
    host.save("file.save_as", json!({"path":destination,"overwrite":true}));
    assert_eq!(host.app.session.path.as_deref(), source.to_str());
    assert_eq!(ui::save_job::record_status(&host.app).unwrap().path.as_deref(), destination.to_str());
    assert!(host.state()["workItemsRecord"].is_null(), "the source file did not fail to save");

    host.app.session.path = None;
    let untitled_destination = host.root.join("Untitled copy.sc");
    std::fs::create_dir(&untitled_destination).unwrap();
    host.save("file.save_as", json!({"path":untitled_destination,"overwrite":true}));
    let status = ui::save_job::record_status(&host.app).unwrap();
    assert_eq!(status.root, host.root);
    assert_eq!(status.path.as_deref(), untitled_destination.to_str());
    assert!(host.state()["workItemsRecord"].is_null(),
        "an untitled design has no project file, so the panel shows no banner for it");
    let message = host.app.status.as_ref().unwrap().0.clone();
    assert!(!message.contains(untitled_destination.to_str().unwrap()), "the native message names no path");
    assert!(message.starts_with("Save As:"), "the native message names the failed save: {message}");
}

#[test]
fn panel_save_failure_clears_when_the_design_is_saved() {
    let mut host = Host::new("save-clears-refusal");
    host.change_design();
    let destination = host.root.join("Other.sc");
    std::fs::create_dir(&destination).unwrap();
    host.save("file.save_as", json!({"path": destination, "overwrite": true}));
    assert!(ui::save_job::record_status(&host.app).is_some(), "the failed Save As is shown");
    host.save("file.save", json!({}));
    let shown = host.state()["workItemsRecord"].to_string();
    assert!(!shown.contains("not been saved"), "a successful save clears the earlier 'not saved' refusal: {shown}");
}

#[test]
fn panel_save_failure_keeps_known_engine_refusals_actionable() {
    for (read_only, refusal) in [(true, "save_read_only"), (false, "save_changed_on_disk")] {
        let mut host = Host::new("panel-save-known-refusal");
        host.change_design();
        host.app.session.read_only = read_only;
        if !read_only {
            host.app.session.disk = solidcraft_engine::io::design_lock::stamp(host.design.to_str().unwrap());
            std::fs::write(&host.design, design_bytes(7.0)).unwrap();
        }
        host.save("file.save", json!({}));
        let record = &host.state()["workItemsRecord"];
        assert_eq!(record["fileOutcome"], "notSaved", "{record}");
        assert_eq!(record["reason"]["refusal"], refusal);
        assert_eq!(record["reason"]["action"], "none");
    }
}

#[test]
fn record_spawn_failure_is_a_retryable_saved_design() {
    let mut host = Host::new("record-spawn");
    let head = host.head();
    for (language, file, version, next) in [
        ("en", "Your file was saved.", "No version was recorded.", "Use Retry to record it."),
        ("zh", "文件已保存。", "尚未记录为版本。", "请使用“重试”来记录。"),
    ] {
        host.app.preferences.language = language.into();
        host.change_design();
        ui::save_job::test_fail_record_spawn();
        host.save("file.save", json!({}));
        let state = host.state();
        let error = &state["workItemsRecord"]["reason"];
        assert!(!host.app.session.is_dirty());
        assert_eq!(host.head(), head);
        assert_eq!(error["action"], "retry");
        assert_eq!(error["summary"], "");
        assert_eq!(state["workItemsRecord"]["fileSummary"], file);
        assert_eq!(state["workItemsRecord"]["versionSummary"], version);
        assert_eq!(error["next"], next);
        assert!(error["details"].as_str().unwrap().contains("injected record spawn loss"));
    }
}

#[test]
fn all_write_messages_wait_for_recovery_in_another_open_project() {
    let mut host = Host::new("other-project-owner");
    let gate = ui::tickets::test_stall_next_recovery_worker();
    let context = host.context();
    host.send(json!({"type": "ticket_work_items_recovery_run", "context": context})).unwrap();
    let (other, _, _owner_b) = open_second_project(&mut host.app);
    ui::tickets::tick(&mut host.app);
    ui::tickets::goal_page_reset(&mut host.app, true);
    let state = host.state();
    let context = state["workItemsContext"].as_str().unwrap();
    let page = state["workItemsGoalPage"].as_str().unwrap();
    let contribution_page = state["workItemsContributionPage"].as_str().unwrap();
    let reason = "Wait for recovery to finish in another open project.";
    assert_eq!(state["workItemsOwned"], true);
    assert_eq!(state["workItemsOwnerReason"], reason);
    for message in [
        json!({"type":"ticket_work_items_recovery_run","context":context}),
        json!({"type":"ticket_work_items_lock_recover","context":context}),
        json!({"type":"ticket_work_items_recovery_force","context":context}),
        json!({"type":"ticket_work_items_record_inspect","context":context}),
        json!({"type":"ticket_work_items_recovery_keep","context":context,"root":other,"action":"archive"}),
        json!({"type":"ticket_work_items_recovery_restore","context":context,"root":other,"action":"archive"}),
        json!({"type":"ticket_work_items_recovery_restore","context":context,"root":other,"action":"archive","confirm":true,"currentSha256":{"Box.sc":"digest"}}),
        json!({"type":"ticket_work_items_recovery_discard","context":context,"root":other,"action":"archive"}),
        json!({"type":"ticket_work_items_recovery_discard","context":context,"root":other,"action":"archive","confirm":true}),
        json!({"type":"ticket_work_items_record_retry","context":context}),
        json!({"type":"ticket_work_items_record_now","context":context}),
        json!({"type":"ticket_work_items_identity","context":context}),
        json!({"type":"ticket_work_items_setup","ask":1}),
        json!({"type":"ticket_work_items_create","context":context,"request":"1","draft":{"base":{"reference":"refs/heads/main","tip":"tip"},"kind":"ticket","title":"new","description":""}}),
        json!({"type":"ticket_work_items_edit","context":context,"request":"1","draft":{"item":"item","target":{"reference":"refs/heads/main","tip":"tip"},"title":"edit","description":""}}),
        json!({"type":"ticket_work_items_comment","context":context,"id":"item","tip":"tip","request":"1","text":"comment"}),
        json!({"type":"ticket_work_items_requirement_add","context":context,"request":"1","draft":{"item":"item","target":{"reference":"refs/heads/main","tip":"tip"},"path":"Box.sc","title":"limit","max_mm3":5}}),
        json!({"type":"ticket_work_items_contribution_start","context":context,"item":"item","label":"person","directory":"/another","tip":"tip","request":"1","page":contribution_page}),
        json!({"type":"ticket_work_items_delivery_confirm","context":context,"comparison":"1","targetTip":"tip","tree":"tree"}),
        json!({"type":"ticket_work_items_compare_publish","context":context,"comparison":"1","candidate":"candidate"}),
        json!({"type":"ticket_work_items_compare_prepare","context":context,"comparison":"1"}),
        json!({"type":"ticket_work_items_compare_choose","context":context,"comparison":"1","path":"Box.sc","choice":"incoming"}),
        json!({"type":"ticket_work_items_third_open","context":context,"comparison":"1","path":"Box.sc","stage":2}),
        json!({"type":"ticket_work_items_third_import","context":context,"comparison":"1"}),
        json!({"type":"ticket_work_items_goal_confirm","context":context,"page":page,"item":"item","request":"1","tip":"tip","tree":"tree","review":"1"}),
        json!({"type":"ticket_work_items_delivery_change_confirm","context":context,"page":page,"item":"item","request":"1","tip":"tip","review":"1","mainline":1,"exclusive":true}),
    ] {
        assert_eq!(host.send(message.clone()).unwrap_err(), reason, "{message}");
    }
    gate.send(()).unwrap();
    host.wait_recovery();
    let state = host.state();
    assert_eq!(state["workItemsOwned"], false);
    assert!(state["workItemsOwnerReason"].is_null());
    host.send(json!({"type":"ticket_work_items_record_now","context":state["workItemsContext"]})).unwrap();
    host.wait_record();
}

#[test]
fn record_controls_share_the_project_ownership_gate() {
    let mut host = Host::new("record-owned");
    let context = host.context();
    let gate = ui::tickets::test_stall_next_recovery_worker();
    host.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
    let page = host.state();
    assert_eq!(page["workItemsOwned"], true);
    assert_eq!(page["workItemsOwnerReason"], "Wait for recovery to finish.");
    assert!(ui::tickets::test_save_blocked(&host.app, "file.save", &json!({})));
    for route in ["ticket_work_items_recovery_run", "ticket_work_items_record_retry", "ticket_work_items_record_now"] {
        assert!(host.send(json!({"type":route,"context":context})).unwrap_err().contains("Wait"));
    }
    gate.send(()).unwrap();
    host.wait_recovery();
    assert_eq!(host.state()["workItemsOwned"], false);

    let mut host = Host::new("inspect-worker-owned");
    host.change_design();
    std::fs::write(&host.design, solidcraft_engine::io::write_design(&host.app.session.doc)).unwrap();
    ui::tickets::tick(&mut host.app);
    let gate = ui::tickets::test_stall_next_inspect_worker();
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_record_inspect","context":context})).unwrap();
    let page = host.state();
    assert_eq!(page["workItemsOwned"], true);
    assert_eq!(page["workItemsOwnerReason"], "Wait for the saved-change check to finish.");
    for route in ["ticket_work_items_recovery_run", "ticket_work_items_record_retry", "ticket_work_items_record_now"] {
        assert!(host.send(json!({"type":route,"context":context})).unwrap_err().contains("Wait"));
    }
    gate.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while ui::tickets::work_items_inspect_busy(&host.app) {
        host.app.logic(&host.ctx);
        assert!(Instant::now() < deadline, "Inspect did not release the project");
        std::thread::yield_now();
    }
    assert_eq!(host.state()["workItemsOwned"], false);

    let mut host = Host::new("record-worker-owned");
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_record_now","context":context})).unwrap();
    let page = host.state();
    assert_eq!(page["workItemsOwned"], true);
    assert_eq!(page["workItemsOwnerReason"], "Wait for the recording to finish.");
    for route in ["ticket_work_items_recovery_run", "ticket_work_items_record_retry", "ticket_work_items_record_now"] {
        assert!(host.send(json!({"type":route,"context":context})).unwrap_err().contains("Wait"));
    }
    host.wait_record();
    assert_eq!(host.state()["workItemsOwned"], false);
}

#[test]
fn tickets_notice_actions_reach_the_native_recovery_and_sign_in_routes() {
    let mut host = Host::new("notice-actions");
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
    host.wait_recovery();
    assert!(host.state()["workItemsUnrecorded"].is_object(), "recovery ran and the banner was reread");
}

#[test]
fn record_notice_action_matrix_matches_the_frontend_and_native_dispatch() {
    use intcad_project::work_items::{Action, PageError, RefusalReason, Situation};
    let frontend = include_str!("../../../../packages/assistant-web/src/tickets/ErrorNotice.tsx");
    for action in Action::ALL {
        let mut host = Host::new(action.code());
        let (error, route) = match action {
            Action::Recover => (PageError::interrupted("journal"), Some("ticket_work_items_recovery_run")),
            Action::Retry => (PageError::refused(RefusalReason::SavedNotRecorded, "saved"), Some("ticket_work_items_record_retry")),
            Action::RetryRead => (PageError::unknown("read"), Some("ticket_work_items_refresh")),
            Action::Refresh => (PageError::new(Situation::Changed, "changed"), Some("ticket_work_items_refresh")),
            Action::RecordNow => (PageError::new(Situation::UnrecordedChanges, "saved"), Some("ticket_work_items_record_now")),
            Action::SignIn => (PageError::refused(RefusalReason::SignIn, "account"), Some("ticket_work_items_sign_in")),
            Action::Identity => (PageError::new(Situation::Identity, "author"), Some("ticket_work_items_identity")),
            Action::None => (PageError::new(Situation::OtherProjectChanges, "other"), None),
        };
        let context = host.context();
        if action == Action::Retry {
            let path = host.relative();
            ui::save_job::test_set_record_status(&mut host.app, host.root.clone(), Some(path),
                ui::save_job::RecordStateView::NotRecorded {
                    situation: Situation::NotRecorded, reason: "saved".into(), retryable: true, identity: false,
                });
        }
        ui::tickets::test_set_record_error(&mut host.app, error);
        let state = host.state();
        assert_eq!(state["workItemsUnrecorded"]["error"]["action"], action.code(), "{state}");
        let Some(route) = route else {
            assert!(frontend.contains("case 'none': return null;"));
            continue;
        };
        let case = format!("case '{}':", action.code());
        let source = frontend.split_once(&case).unwrap().1.split("\n    case ").next().unwrap();
        assert_eq!(source.matches("post(").count(), 1, "extra post in {case}");
        let message = if action == Action::SignIn {
            assert!(source.contains(&format!("post({{ type: '{route}' }})")));
            json!({ "type": route })
        } else {
            assert!(source.contains(&format!("post({{ type: '{route}', context }})")));
            json!({ "type": route, "context": context })
        };
        host.send(message).unwrap_or_else(|error| panic!("{action:?}: {error}"));
        if action == Action::Recover {
            host.wait_recovery();
        }
        if matches!(action, Action::Retry | Action::RecordNow) {
            host.wait_record();
        }
    }
}

/// A signed-out build that still offers the title-bar account entry and its sign-in panel.
struct SignedOutAccount;
impl AccountPort for SignedOutAccount {
    fn view(&self) -> AccountView { AccountView::signed_out() }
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
fn the_notice_sign_in_action_opens_the_visible_account_entry() {
    for (label, ai_features, ticket_large) in [("sign-in-ai-off", false, false), ("sign-in-large", true, true)] {
        let mut host = Host::signed_out(label);
        host.app.account = ui::account::State::with_port(Box::new(SignedOutAccount));
        host.app.preferences.ai_features = ai_features;
        host.app.tickets.expanded = ticket_large;
        host.app.tickets.selected = ticket_large.then(|| "ticket".to_string());
        // A page-originated message is synthetic input: it may open the account entry, never
        // start sign-in on the person's behalf.
        ui::tickets::receive(&mut host.app, &host.ctx, r#"{"type":"ticket_work_items_sign_in"}"#).unwrap();
        assert!(
            !matches!(
                host.app.account.pending_action(),
                Some(ui::account::Action::SignIn | ui::account::Action::SignInWithBrowser { .. }
                    | ui::account::Action::RetrySignIn { .. })
            ),
            "{label}: a page message started sign-in"
        );
        assert!(!host.app.agent_chat.open, "{label}: the hidden Assistant is not the account entry");
        host.frame(vec![]);
        host.frame(vec![]);
        assert!(ui::scenario::handle_at("titlebar:account").is_some(), "{label}: the account entry is visible");
        assert!(ui::scenario::rect_of("dialog:report:account_panel_title").is_some(),
            "{label}: the account panel is open");
        assert!(ui::scenario::handle_at("account:sign_in").is_some(),
            "{label}: the panel shows the sign-in control the person can press");
    }

    // Without a title-bar account entry, the page is told so and withholds its Sign in button.
    let mut no_entry = Host::new("sign-in-no-entry");
    no_entry.app.account = ui::account::State::default();
    assert_eq!(no_entry.state()["workItemsAccountEntry"], false);
}

#[test]
fn tickets_copy_message_reaches_the_clipboard() {
    let mut app = ui::SolveApp::new(Session::default(), Default::default());
    let ctx = egui::Context::default();
    ui::tickets::receive(&mut app, &ctx, r#"{"type":"copy","text":"Technical details: git add failed"}"#).unwrap();
    let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
    let copied = output.platform_output.commands.iter().any(|command| matches!(
        command,
        egui::OutputCommand::CopyText(text) if text == "Technical details: git add failed"
    ));
    output.textures_delta.clear();
    assert!(copied, "the Tickets copy message must reach egui's clipboard command");
}

#[test]
fn record_quit_drains_the_save_and_its_record_on_the_exit_path() {
    // The GUI App owns native devices; pin its exit wiring without creating a window.
    let desktop = include_str!("../main.rs");
    let exit = desktop.split_once("    fn on_exit(&mut self) {").unwrap().1
        .split_once("\n    }").unwrap().0;
    assert!(exit.contains("save_job::finish_on_exit(&mut self.solve)"),
        "the native exit path waits for the file save but leaves its record worker running");
}

#[test]
fn record_quit_keeps_the_save_queued_behind_a_running_record() {
    use super::AssistantWeb;
    const EXIT_CHILD: &str = "INTCAD_TEST_QUEUED_SAVE_EXIT_CHILD";
    if std::env::var_os(EXIT_CHILD).is_none() {
        // The real exit path shuts down process-wide services. Exercise it in this test alone.
        let outcome = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "assistant_web::work_items_record_tests::record_quit_keeps_the_save_queued_behind_a_running_record", "--nocapture"])
            .env(EXIT_CHILD, "1").output().unwrap();
        assert!(outcome.status.success(), "{}\n{}", String::from_utf8_lossy(&outcome.stdout), String::from_utf8_lossy(&outcome.stderr));
        return;
    }
    let mut host = Host::new("quit-queued-record");
    host.context();
    let base = host.count();
    let (release, parked) = std::sync::mpsc::channel();
    let (entered, ready) = std::sync::mpsc::channel();
    ui::save_job::test_record_worker_hooks(|| {}, move || {
        entered.send(()).unwrap();
        parked.recv().unwrap();
    });
    host.change_design();
    assert!(ui::save_job::start(&mut host.app, "file.save", json!({})));
    ui::save_job::tick(&mut host.app, true);
    ready.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_eq!(host.count(), base + 1);

    host.change_design();
    assert!(ui::save_job::start(&mut host.app, "file.save", json!({})));
    ui::save_job::tick(&mut host.app, true);
    let saved = std::fs::read(&host.design).unwrap();
    assert_ne!(host.show_bytes(&format!("HEAD:{}", host.relative())), saved);
    let git = intcad_project::work_items::Git::open(&host.root).unwrap();
    let relative = host.relative();
    let shell = AssistantWeb::new(&mut host.app);
    let mut desktop = crate::App {
        solve: host.app,
        runtime_policy: crate::work_item_editor::RuntimePolicy::new(true, true),
        starting: None,
        frames: 0,
        take_focus_unwanted: false,
        come_forward: Default::default(),
        gpu: None,
        space_mouse: crate::space_mouse::SpaceMouse::test_inert(),
        #[cfg(target_os = "macos")]
        native_menu: None,
        assistant_web: shell,
        tickets_web: AssistantWeb::tickets(),
        nav_bridge: crate::nav_bridge::NavBridge::test_inert(),
        dialog_folder: Default::default(),
        #[cfg(target_os = "linux")]
        window_limits: Default::default(),
        prefs_writer: Default::default(),
    };
    release.send(()).unwrap();
    eframe::App::on_exit(&mut desktop);
    assert_eq!(git.blob("HEAD", &relative).unwrap().as_deref(), Some(saved.as_slice()),
        "normal Quit dropped the already-saved second design from version history");
    assert_eq!(git.text(&["rev-list", "--count", "HEAD"]).unwrap(), (base + 2).to_string());
}

#[test]
fn work_items_caption_quit_during_save_resumes_after_its_record() {
    let mut host = Host::new("quit-during-save");
    let base = host.count();
    let (finish_save, save_parked) = std::sync::mpsc::channel();
    let (finish_record, record_parked) = std::sync::mpsc::channel();
    ui::save_job::test_before_save(move || { let _ = save_parked.recv(); });
    ui::save_job::test_record_worker_hooks(move || { let _ = record_parked.recv(); }, || {});
    host.change_design();
    assert!(ui::save_job::start(&mut host.app, "file.save", json!({})));
    assert!(host.app.file_picker_busy(), "the file save should be outstanding");
    ui::titlebar::window_action(&mut host.app, &host.ctx, "close").unwrap();
    assert!(!host.app.quit_requested);
    finish_save.send(()).unwrap();
    ui::save_job::tick(&mut host.app, true);
    assert!(ui::save_job::record_busy(&host.app));
    host.app.logic(&host.ctx);
    assert!(!host.app.quit_requested, "Quit ran before recording finished");
    finish_record.send(()).unwrap();
    host.wait_record();
    host.app.logic(&host.ctx);
    assert_eq!(host.count(), base + 1);
    assert!(host.app.quit_requested, "the caption Quit was lost while the file save was pending");
}

#[test]
fn record_quit_finishes_a_pending_save_or_an_already_running_record() {
    for save_already_finished in [false, true] {
        let mut host = Host::new("quit-record");
        host.context();
        let base = host.count();
        host.change_design();
        assert!(ui::save_job::start(&mut host.app, "file.save", json!({})));
        if save_already_finished {
            ui::save_job::tick(&mut host.app, true);
            assert!(ui::save_job::record_busy(&host.app));
        }
        ui::save_job::finish_on_exit(&mut host.app);
        assert!(!ui::save_job::record_busy(&host.app));
        assert_eq!(host.count(), base + 1);
        assert_eq!(host.show_bytes(&format!("HEAD:{}", host.relative())), std::fs::read(&host.design).unwrap());
        // Reopen through the normal loading path with no record/recovery state from the old window.
        host.app = SolveApp::new(Session::default(), Default::default());
        host.app.open_path_async(&host.design.to_string_lossy());
        let deadline = Instant::now() + Duration::from_secs(20);
        while !host.app.file_load.idle() {
            host.app.logic(&host.ctx);
            assert!(Instant::now() < deadline, "the saved design did not reopen");
            std::thread::yield_now();
        }
        assert_eq!(host.app.session.path.as_deref(), host.design.to_str());
        assert_eq!(host.state()["workItemsUnrecorded"]["paths"], json!([]));
        assert_eq!(host.count(), base + 1);
    }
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
    let outside_owner = Temp::new("record-outside");
    let outside_root = outside_owner.join("outside");
    std::fs::create_dir(&outside_root).unwrap();
    let outside = outside_root.join("Free.sc");
    let before = outside_host.count();
    outside_host.save("file.save_as", json!({"path": outside.to_string_lossy(), "overwrite": true}));
    assert!(outside.is_file(), "the save outside the project wrote its design");
    assert!(!outside_host.app.session.is_dirty(), "the save outside the project succeeded");
    assert!(outside_host.app.status.as_ref().is_none_or(|(_, _, error)| !*error),
        "the save outside the project failed: {:?}", outside_host.app.status);
    assert_eq!(outside_host.count(), before, "a save outside Work Items records nothing");
    assert!(ui::save_job::record_status(&outside_host.app).is_none(), "no extra record status outside a repository");
}

#[test]
fn record_save_destinations_refuse_project_owned_work_items_data() {
    use crate::assistant_ticket_writes_tests::project_evidence;
    use intcad_project::{project::{self, tickets}, work_items::{CreateDraft, Item, WorkItems, format, migrate}};

    let mut host = Host::signed_out("reserved-save");
    let store = WorkItems::open(&host.root).unwrap();
    let actor = Actor::human("Fixture").unwrap();
    let item = store.create_as(&actor, CreateDraft { kind: "goal".into(), title: "Save destination".into(), ..Default::default() }).unwrap();
    store.comment(&item.item.id, &actor, "Keep this event", None).unwrap();
    host.git_text(&["switch", item.branch.strip_prefix("refs/heads/").unwrap()]);
    let events = store.events(&item.item.id).unwrap();
    assert_eq!(events.len(), 1);
    let event_dir = Item::event_dir(&item.item.id);
    let trees = [event_dir.clone(), migrate::RECEIPT_DIR.into(), migrate::LEGACY_DIR.into(), tickets::rounds_folder()];
    for tree in &trees {
        std::fs::create_dir_all(host.root.join(tree)).unwrap();
    }
    host.change_design();
    let before = project_evidence(&host.root);
    let mut destinations = Vec::new();
    for tree in trees {
        for extension in ["sc", "json"] {
            destinations.push(format!("{tree}/Wrong.{extension}"));
        }
    }
    for name in [format::ROOT, tickets::DIR, tickets::ROUNDS] {
        destinations.push(format!("{}/{}/Wrong.sc", project::FOLDER, name.to_ascii_uppercase()));
        destinations.push(format!("{}/{name}. /Wrong.json", project::FOLDER.to_ascii_uppercase()));
    }
    for (locale, reason) in [
        ("en", "Choose another folder: this one holds the project's own records"),
        ("zh", "请选择其他文件夹：此文件夹存放项目自己的记录"),
    ] {
        let _language = ui::i18n::scope(locale);
        for relative in &destinations {
            let path = host.root.join(relative);
            assert!(!ui::save_job::start(&mut host.app, "file.save_as", json!({"path": path, "overwrite": true})),
                "Save As admitted a worker for {relative}");
            assert!(host.app.status.as_ref().is_some_and(|(text, _, error)| *error && text == reason),
                "{locale} {relative}: {:?}", host.app.status);
            assert!(!path.exists(), "{relative}");
        }
        let path = host.root.join(&event_dir).join("Wrong.sc");
        assert!(!ui::save_job::start(&mut host.app, "file.save", json!({"path": path, "overwrite": true})),
            "Save admitted a worker for an explicit path inside the item event directory");
        assert!(host.app.status.as_ref().is_some_and(|(text, _, error)| *error && text == reason),
            "{locale} Save with a path: {:?}", host.app.status);
        host.app.session.path = Some(path.to_string_lossy().into_owned());
        assert!(!ui::save_job::start(&mut host.app, "file.save", json!({})));
        assert!(host.app.status.as_ref().is_some_and(|(text, _, error)| *error && text == reason),
            "{locale} Save: {:?}", host.app.status);
        assert!(!path.exists());
        host.app.session.path = Some(host.design.to_string_lossy().into_owned());
    }
    assert_eq!(project_evidence(&host.root), before);
    assert_eq!(store.events(&item.item.id).unwrap(), events);

    let base = host.count();
    let path = host.root.join("Other.sc");
    host.save("file.save_as", json!({"path": path, "overwrite": true}));
    assert!(path.is_file());
    assert_eq!(host.count(), base + 1);
    assert_eq!(host.commit_paths("HEAD"), ["Other.sc"]);
    assert_eq!(host.state()["workItemsRecord"]["status"], "recorded");
}

#[test]
#[cfg(unix)]
fn record_a_saved_design_with_a_nonportable_file_or_folder_name_in_en_and_zh() {
    for relative in ["a:b/Box.sc", "a:b.sc"] {
        let mut host = Host::new("record-name");
        let path = host.root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let base = host.head();
        host.change_design();
        host.save("file.save_as", json!({"path": path, "overwrite": true}));
        assert!(path.is_file(), "the design was not saved: {relative}");
        assert_eq!(host.head(), base);
        for (language, summary) in [
            ("en", "The design was saved, but its name or a folder name in its location cannot be kept in version history because the design would not open on every computer; save it under another name or in another folder."),
            ("zh", "设计已保存，但设计名称或所在位置的文件夹名称会导致设计无法在所有电脑上打开，因此不能记入版本历史；请换个名称或保存到其他文件夹。"),
        ] {
            host.app.preferences.language = language.into();
            let state = host.state();
            let record = &state["workItemsRecord"];
            assert_eq!(record["status"], "notRecorded", "{relative}: {record}");
            assert_eq!(record["reason"]["summary"], summary, "{relative}");
            assert_eq!(record["reason"]["action"], "none");
            assert_eq!(record["retryable"], false);
            assert!(!state["workItemsUnrecorded"]["paths"].as_array().unwrap().iter().any(|path| path == relative));
        }
    }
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

    // A successful status belongs to its saved design. Establish the other file as part of
    // the project so it cannot turn the following save into a retryable refusal.
    host.git_text(&["add", "--", "Other.sc"]);
    host.git_text(&["commit", "-m", "Add another design"]);
    host.app.session.path = Some(host.design.to_string_lossy().into_owned());
    host.change_design();
    host.save("file.save", json!({}));
    assert!(ui::save_job::record_status(&host.app).is_some(), "the save recorded a status");
    assert_eq!(ui::save_job::record_page(&host.app).unwrap()["status"], "recorded");
    host.app.session.path = Some(host.root.join("Other.sc").to_string_lossy().into_owned());
    assert!(ui::save_job::record_page(&host.app).is_none(), "another design in the project does not inherit the save status");
}

#[test]
fn record_page_state_clears_on_an_account_lifecycle() {
    let mut host = Host::new("lifecycle");
    let path = host.relative();
    ui::save_job::test_set_record_status(&mut host.app, host.root.clone(), Some(path),
        ui::save_job::RecordStateView::NotRecorded {
            reason: "previous account's failed record".into(),
            situation: intcad_project::work_items::Situation::NotRecorded, retryable: true, identity: false,
        });
    let page = host.state();
    assert_eq!(page["workItemsRecord"]["reason"]["action"], "retry");
    let event = std::sync::Arc::new(std::sync::Mutex::new(Some(ui::account::LifecycleEvent::AccountSwitched)));
    host.app.account = ui::account::State::with_port(Box::new(LifecycleAccount(event)));
    host.app.drain_account_lifecycle();
    assert_eq!(host.app.account.view().account_label.as_deref(), Some("bob"));
    assert!(ui::save_job::record_status(&host.app).is_none(), "an account change clears the record page state");
    let bob = host.state();
    assert_eq!(bob["workItemsCanComment"], true);
    assert!(bob["workItemsRecord"].is_null(), "the page no longer shows the previous account's record status");
    let head = host.head();
    assert!(host.send(json!({"type":"ticket_work_items_record_retry","context":page["workItemsContext"]})).is_err());
    assert!(host.send(json!({"type":"ticket_work_items_record_retry","context":bob["workItemsContext"]})).is_err());
    assert!(!ui::save_job::record_busy(&host.app));
    assert_eq!(host.head(), head);
}

#[test]
fn account_teardown_ends_the_working_chat_turn() {
    use std::sync::atomic::Ordering;
    let mut host = Host::new("teardown-turn");
    let (reply, turn) = ui::control::test_hold_chat_request(
        &mut host.app,
        "engine.execute",
        json!({"command":"ticket.list","params":{}}),
        false,
    );
    assert!(turn.load(Ordering::Relaxed), "the fixture starts a live turn");
    let event = std::sync::Arc::new(std::sync::Mutex::new(Some(ui::account::LifecycleEvent::SignedOut)));
    host.app.account = ui::account::State::with_port(Box::new(LifecycleAccount(event)));
    host.app.drain_account_lifecycle();
    assert!(!turn.load(Ordering::Relaxed), "account teardown left the chat turn alive");
    let state: Value = serde_json::from_str(&ui::agent_chat::web::state(&mut host.app)).unwrap();
    assert_eq!(state["stopped"], true, "the stopped state must be truthful");
    host.app.logic(&host.ctx);
    let refused = reply.try_recv().expect("the held request is answered");
    assert_eq!(refused["ok"], false, "{refused}");
    assert!(
        refused["error"].as_str().is_some_and(|error| error.contains("turn ended")),
        "{refused}"
    );
}

#[test]
fn a_window_write_completed_after_an_account_switch_is_not_reported_to_the_new_account() {
    use std::sync::atomic::Ordering;
    let mut host = Host::new("late-window-write");
    let goal = inbox_goal(&host, "A recorded write");
    ui::tickets::set_host_agent(&mut host.app, Some("fixture-agent"));
    ui::work_items_session::bind(&mut host.app, &goal).unwrap();
    let (billing, scope) = SaveBridgeAccount::install(&mut host);
    let (entered_tx, entered) = std::sync::mpsc::channel();
    let (release, wait) = std::sync::mpsc::channel();
    // The hook below is taken by the next window worker of any test in this process. Tests that
    // run many such workers wait here, so this test's own worker is the one that takes it.
    let armed = hold_window_write_hook();
    ui::work_items_session::test_after_window_write(move || {
        let _ = entered_tx.send(());
        let _ = wait.recv();
    });
    let request = ui::agent_chat::test_in_app_tool_request(&mut host.app, scope, true, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":"work_item.comment","arguments":{"id":goal,"text":"Recorded by A"}}
    }));
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(id) = ui::agent_chat::test_pump_in_app_tools(&mut host.app) {
            ui::agent_chat::approve(&mut host.app, id, true);
        }
        host.app.logic(&host.ctx);
        if entered.try_recv().is_ok() {
            break;
        }
        assert!(Instant::now() < deadline, "the window write never reached the account switch");
        std::thread::sleep(Duration::from_millis(2));
    }
    drop(armed);
    assert!(
        WorkItems::open(&host.root).unwrap().events(&goal).unwrap().iter()
            .any(|event| event.text.as_deref() == Some("Recorded by A")),
        "A's write must have happened before the switch"
    );
    host.set_account(Some("bob"));
    host.app.end_controlled_session();
    billing.live.store(false, Ordering::Release);
    let (bob_authority, _) = SaveBridgeAccount::install_for(&mut host, "bob");
    release.send(()).unwrap();
    let result = loop {
        host.app.logic(&host.ctx);
        if let Ok(result) = request.try_recv() {
            break result;
        }
        assert!(Instant::now() < deadline, "the switched write never answered");
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(
        result["result"]["structuredContent"]["ok"],
        false,
        "A's recorded success was reported to B: {result}"
    );
    assert!(bob_authority.begun.lock().unwrap().is_empty(), "B's operation was not started");
    let state: Value = serde_json::from_str(&ui::agent_chat::web::state(&mut host.app)).unwrap();
    assert_eq!(state["stopped"], true, "the stopped state must be truthful");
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
    let reason = &state["workItemsRecord"]["reason"];
    assert_eq!(reason["situation"], "foreign_changes", "{reason}");
    assert_eq!(reason["action"], "retry", "a retryable foreign-change record offers Retry: {reason}");
    assert!(reason["next"].as_str().unwrap().contains("Retry"), "the next step names its action: {reason}");
    assert!(reason["details"].as_str().unwrap().contains("notes.txt"), "{reason}");
    assert!(!reason["summary"].as_str().unwrap().contains("git "), "{reason}");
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
fn a_record_blocked_by_a_locked_index_is_busy_and_hides_the_git_command_in_details() {
    let mut host = Host::new("record-busy");
    host.change_design();
    std::fs::write(host.root.join(".git/index.lock"), b"").unwrap();
    host.save("file.save", json!({}));
    let state = host.state();
    assert_eq!(state["workItemsRecord"]["status"], "notRecorded", "{state}");
    let reason = &state["workItemsRecord"]["reason"];
    assert!(
        matches!(reason["situation"].as_str(), Some("busy" | "not_recorded")),
        "a failed record is busy or saved-but-not-recorded: {reason}"
    );
    let details = reason["details"].as_str().expect("the technical details");
    assert!(details.contains("git "), "the Git command line is in details: {details}");
    let summary = reason["summary"].as_str().expect("the plain summary");
    for forbidden in ["git ", "fatal:", "refs/", ".git", "`"] {
        assert!(!summary.contains(forbidden), "the summary must not show {forbidden:?}: {summary}");
    }
    assert!(!summary.split(|c: char| c.is_ascii_hexdigit()).any(|part| part.len() >= 40),
        "the summary must not show a 40-character hash: {summary}");
}

#[test]
fn record_snapshot_refusal_keeps_the_save_and_shows_saved_not_recorded() {
    let mut host = Host::new("snapshot-limit");
    let head = host.head();
    // The save worker takes the snapshot before reporting the save. If the bytes grow past the
    // design limit in between, `snapshot_saved` refuses them with `Err(UnsafeFile)`; the window
    // must show the save as made and the record as refused, never the save as failed.
    let reason = format!("`{}` is larger than the configured design limit", host.relative());
    ui::save_job::after_save(&mut host.app, Some(Err(intcad_project::work_items::ActionError::UnsafeFile(reason.clone()))));

    let status = ui::save_job::record_status(&host.app).expect("a record attempt was reported");
    assert_eq!(status.path.as_deref(), host.design.to_str());
    match &status.view {
        ui::save_job::RecordStateView::NotRecorded { reason: got, retryable, identity, .. } => {
            assert_eq!(got, &reason);
            assert!(retryable, "a later save may be recorded after the design shrinks");
            assert!(!identity);
        }
        other => panic!("{other:?}"),
    }
    let state = host.state();
    assert_eq!(state["workItemsRecord"]["status"], "notRecorded", "{state}");
    assert_eq!(state["workItemsRecord"]["reason"]["situation"], "not_recorded", "{state}");
    assert_eq!(state["workItemsRecord"]["reason"]["details"], reason, "{state}");
    assert!(!host.app.session.is_dirty(), "the save itself stays made");
    assert!(host.app.status.as_ref().is_some_and(|(_, _, error)| !*error),
        "not a failed save: {:?}", host.app.status);
    assert_eq!(host.head(), head, "no commit was attempted");
}

#[test]
fn record_missing_identity_offers_the_identity_form_and_records_after_it() {
    let global_owner = Temp::new("record-identity");
    let global = global_owner.join("gitconfig");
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
    let reason = &state["workItemsRecord"]["reason"];
    assert_eq!(reason["situation"], "identity", "{reason}");
    assert!(reason["details"].as_str().unwrap().to_ascii_lowercase().contains("identity"), "{reason}");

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

    // Saving a design is independent of the panel. Setting Git identity from the panel is not.
    let mut signed_out = Host::with_identity("identity-signed-out", false, false);
    let signed_out_base = signed_out.count();
    signed_out.change_design();
    signed_out.save("file.save", json!({}));
    assert_eq!(signed_out.state()["workItemsRecord"]["identity"], true);
    let context = signed_out.context();
    assert_eq!(signed_out.send(json!({"type":"ticket_work_items_identity","context":context})).unwrap_err(), "Sign in to make changes");
    assert!(signed_out.app.new_project_baseline.is_none());
    assert_eq!(signed_out.count(), signed_out_base);
    assert_eq!(signed_out.state()["refusal"], json!({"kind":"sign_in_to_make_changes"}));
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
    let deadline = Instant::now() + Duration::from_secs(20);
    while ui::tickets::work_items_inspect_busy(&host.app) {
        host.app.logic(&host.ctx);
        assert!(Instant::now() < deadline, "the inspect worker did not finish");
        std::thread::yield_now();
    }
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
    assert_eq!(state["workItemsRecord"]["actor"], state["workItemsSelfActor"]["human"],
        "a person's own Record now names the signed-in account: {state}");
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
fn a_read_retry_does_not_recover_a_journal_or_dismiss_a_pending_decision() {
    let mut host = Host::new("read-retry-journal");
    // A pending restore decision must survive every kind of read retry.
    let saved = design_bytes(7.0);
    let worktree = design_bytes(8.0);
    let base = design_bytes(9.0);
    adoption_archive(&mut host, "retryconfirm", &[("Box.sc", &saved, &worktree, Some(&base))]);
    let context = host.context();
    host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"retryconfirm"})).unwrap();
    assert!(host.state()["workItemsUnrecorded"]["restoreConfirm"].is_array(), "the fixture pins a decision");
    ui::tickets::test_mark_goal_uncertain(&mut host.app, "goal");

    // The first scan was clean; a crashed record leaves a journal after it.
    let journal_bytes = design_bytes(6.0);
    let journal = adoption_journal(&host, "readretryjournal", &journal_bytes);
    let head = host.head();
    let count = host.count();
    let published = std::fs::read(&host.design).unwrap();

    host.send(json!({"type":"ticket_work_items_refresh","context":context})).unwrap();
    for _ in 0..3 {
        host.app.logic(&host.ctx);
    }
    let state = host.state();
    assert!(journal.exists(), "an accepted read retry recovered the journal: {state}");
    assert_eq!(host.head(), head, "a read retry moved the recorded version");
    assert_eq!(host.count(), count, "a read retry recorded a version");
    assert_eq!(std::fs::read(&host.design).unwrap(), published, "a read retry changed the design");
    assert!(ui::tickets::test_goal_held(&host.app, "goal"), "a read retry cleared an uncertain-goal hold");
    assert!(state["workItemsUnrecorded"]["restoreConfirm"].is_array(), "a read retry dismissed a pending decision");

    // A deferred scan runs after the save settles, and still does not recover.
    let uid = host.app.session.uid;
    ui::save_job::begin_test_save(&mut host.app, uid);
    host.send(json!({"type":"ticket_work_items_refresh","context":context})).unwrap();
    host.app.logic(&host.ctx);
    assert!(journal.exists(), "the retry ran recovery while a save was writing");
    ui::save_job::end_test_save(&mut host.app);
    for _ in 0..6 {
        host.app.logic(&host.ctx);
    }
    assert!(journal.exists(), "the deferred read retry recovered once the save settled");
    assert_eq!(host.head(), head);
    assert_eq!(host.count(), count);
    assert!(ui::tickets::test_goal_held(&host.app, "goal"));
}

#[test]
fn an_explicit_recovery_still_resolves_a_journal_after_a_clean_scan() {
    let mut host = Host::new("explicit-recovery");
    host.state();
    let journal = adoption_journal(&host, "explicitjournal", &design_bytes(6.0));
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
    host.wait_recovery();
    assert!(!journal.exists(), "the explicit recovery did not resolve the journal");
}

#[test]
fn a_rejected_read_retry_changes_nothing_and_keeps_pending_decisions() {
    let mut host = Host::new("stale-read-retry");
    let saved = design_bytes(7.0);
    let worktree = design_bytes(8.0);
    let base = design_bytes(9.0);
    adoption_archive(&mut host, "staleconfirm", &[("Box.sc", &saved, &worktree, Some(&base))]);
    let context = host.context();
    host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"staleconfirm"})).unwrap();
    assert!(host.state()["workItemsUnrecorded"]["restoreConfirm"].is_array());
    ui::tickets::test_mark_goal_uncertain(&mut host.app, "goal");
    let journal_bytes = design_bytes(6.0);
    let journal = adoption_journal(&host, "stalejournal", &journal_bytes);
    let head = host.head();
    let count = host.count();
    let published = std::fs::read(&host.design).unwrap();

    let error = host.send(json!({"type":"ticket_work_items_refresh","context":"outdated"})).unwrap_err();
    assert!(error.contains("no longer current") || error.contains("selection"), "{error}");
    for _ in 0..3 {
        host.app.logic(&host.ctx);
    }
    let state = host.state();
    assert!(journal.exists(), "a rejected read retry recovered the journal: {state}");
    assert_eq!(host.head(), head);
    assert_eq!(host.count(), count);
    assert_eq!(std::fs::read(&host.design).unwrap(), published);
    assert!(ui::tickets::test_goal_held(&host.app, "goal"), "a rejected message cleared a hold");
    assert!(state["workItemsUnrecorded"]["restoreConfirm"].is_array(), "a rejected message dismissed a decision");
}

#[test]
fn window_work_save_third_result_editor_saves_and_imports_its_assigned_model() {
    use intcad_project::work_items::{Git, format, panel::Panel};
    let mut host = Host::new("third-editor-checkout");
    let (item, base) = host.create_ticket();
    let git = Git::open(&host.root).unwrap();
    let task = format!("refs/heads/task/{item}");
    let source = format!("refs/heads/work/{item}/{}", format::new_id());
    let commit = |parent: &str, diameter| {
        let tree = git.tree_from(Some(parent), &[("Box.sc".into(), Some(design_bytes(diameter)))]).unwrap();
        git.commit_object(&tree, &[parent.into()], "comparison fixture").unwrap()
    };
    let base = commit(&base, 2.0);
    let current = commit(&base, 3.0);
    let incoming = commit(&base, 5.0);
    git.text(&["update-ref", &task, &current]).unwrap();
    git.text(&["update-ref", &source, &incoming]).unwrap();
    let refs = git.text(&["for-each-ref", "refs/heads"]).unwrap();
    let person = intcad_project::project::tickets::Host {
        enabled: true, account: Some(intcad_project::project::tickets::Person {
            account: "alice".into(), name: "Alice".into(),
        }), ..Default::default()
    };
    let mut panel = Panel::default();
    panel.observe(Some(&host.root));
    let context = panel.context();
    assert!(panel.open(&context, &item));
    let job = panel.take_read_job().unwrap();
    assert!(panel.complete_read(job.run()));
    panel.start_comparison(&person, &context, &source, &incoming).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let comparison = view["comparison"]["id"].as_str().unwrap();
    let edit = panel.begin_third_edit(&person, &context, comparison, "Box.sc", 2).unwrap();
    assert!(edit.starts_with(git.private("worktrees").unwrap()));
    let path = edit.to_str().unwrap();
    host.app.bind_work_item_editor(path.into());
    host.app.run("doc.open", json!({"path":path})).unwrap();
    host.change_design();
    assert!(host.app.session.is_dirty());
    let before = std::fs::read(&edit).unwrap();
    let (reply, _turn) = ui::control::test_hold_chat_request(
        &mut host.app, "engine.execute", json!({"command":"file.save","params":{}}), false,
    );
    host.app.logic(&host.ctx);
    assert_eq!(reply.try_recv().unwrap()["ok"], false);
    assert_eq!(std::fs::read(&edit).unwrap(), before);
    host.save("file.save", json!({}));
    assert!(!host.app.session.is_dirty(), "the person's save must write the assigned scratch design");
    let saved = std::fs::read(&edit).unwrap();
    assert_ne!(saved, before);
    assert!(ui::save_job::record_status(&host.app).is_none());
    let other = intcad_project::project::tickets::Host {
        enabled: true, account: Some(intcad_project::project::tickets::Person {
            account: "bob".into(), name: "Bob".into(),
        }), ..Default::default()
    };
    assert!(panel.accept_third_edit(&other, &context, comparison).is_err());
    assert_eq!(std::fs::read(&edit).unwrap(), saved, "a refused import must retain the person's edit");
    panel.accept_third_edit(&person, &context, comparison).unwrap();
    // Leaving and reopening the saved comparison keeps the imported result.
    panel.cancel_comparison(&context, comparison).unwrap();
    assert!(panel.open(&context, &item));
    let job = panel.take_read_job().unwrap();
    assert!(panel.complete_read(job.run()));
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let saved_id = view["detail"]["integrations"][0]["id"].as_str()
        .expect("closing the comparison keeps it in the saved list").to_owned();
    panel.open_saved_comparison(&person, &context, &saved_id, false).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let reopened = view["comparison"]["id"].as_str().unwrap().to_owned();
    panel.prepare_comparison(&person, &context, &reopened).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let candidate = view["comparison"]["candidate"]["commit"].as_str().unwrap();
    assert_eq!(git.blob(candidate, "Box.sc").unwrap().unwrap(), saved,
        "the imported edit survives leaving and reopening the comparison");
    assert_eq!(git.text(&["for-each-ref", "refs/heads"]).unwrap(), refs);
}

#[test]
fn page_state_carries_the_signed_in_actor_labels() {
    let mut host = Host::new("self-actor");
    let state = host.state();
    assert_eq!(state["workItemsSelfActor"], json!({"human": "alice", "agent": null}),
        "a signed-in person's actor labels travel with the page");
    ui::tickets::set_host_agent(&mut host.app, Some("claude"));
    assert_eq!(host.state()["workItemsSelfActor"]["agent"], "agent claude for alice",
        "the assistant's label for this account is the one the app records");
    let mut signed_out = Host::signed_out("self-actor-out");
    assert_eq!(signed_out.state()["workItemsSelfActor"], serde_json::Value::Null,
        "signed out, no actor can be this session's own");
}

#[test]
fn tickets_page_words_avoid_git_jargon_in_delivery_and_history_labels() {
    let mut host = Host::new("plain-words");
    let state = host.state();
    let strings = &state["strings"];
    let keys = ["workItemsDeliveryTarget", "workItemsDeliveryHeading", "workItemsDeliveryPrepare",
        "workItemsDeliveryFrozen", "workItemsDeliveryNoChanges", "workItemsDeliveryModels",
        "workItemsDeliveryValidated", "workItemsHistoryScope", "workItemsHistoryBranch",
        "workItemsHistoryChoose", "workItemsHistoryReload", "workItemsHistoryPresent",
        "workItemsHistoryAbsent", "workItemsGoalPresent", "workItemsGoalAbsent",
        "workItemsCopyEditing", "workItemsSnapshotScope", "workItemsResultScope",
        "workItemsSnapshotEmpty", "workItemsResultEmpty"];
    for key in keys {
        let text = strings[key].as_str().unwrap_or_else(|| panic!("{key} is missing"));
        let lower = text.to_lowercase();
        for word in ["branch", "commit", " tip", " tree", "frozen", "receipt", "checkout", "candidate", "blob", "hash"] {
            assert!(!lower.contains(word), "{key} names Git as {word:?}: {text}");
        }
        for word in ["分支", "提交", "顶端", "检出", "冻结", "回执", "候选", "对象"] {
            assert!(!text.contains(word), "{key} names Git as {word:?}: {text}");
        }
    }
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
    assert!(!host.app.session.is_dirty(), "the scratch-file save itself succeeded");
    assert_eq!(host.count(), base, "the third-result editor's scratch model never records");
    assert!(ui::save_job::record_status(&host.app).is_none());
}

#[test]
fn a_retry_without_the_matching_failed_save_never_records() {
    let mut host = Host::new("unmatched-retry");
    let base = host.count();
    let head = host.head();
    let branch = host.git_text(&["symbolic-ref", "--short", "HEAD"]);
    // An unrecorded edit to the open design, with no save or record failure to retry.
    let mut changed = host.app.session.scratch();
    changed.execute("solid.sphere", &json!({"diameter": 5})).unwrap();
    std::fs::write(&host.design, solidcraft_engine::io::write_design(&changed.doc)).unwrap();
    let context = host.context();
    let error = host.send(json!({"type":"ticket_work_items_record_retry","context":context})).unwrap_err();
    host.wait_record();
    assert!(error.contains("failed save") || error.contains("retry") || error.contains("changed"), "{error}");
    assert_eq!(host.count(), base, "a page retry without a failed save records nothing");
    assert_eq!(host.head(), head, "the branch did not move");
    assert_eq!(host.git_text(&["symbolic-ref", "--short", "HEAD"]), branch, "the checkout did not change");
    assert_eq!(host.app.session.path.as_deref(), Some(host.design.to_string_lossy().as_ref()), "the open design did not change");
    assert!(!ui::save_job::record_busy(&host.app));
    // The read retry a read-only notice now uses is a real read and never a write.
    host.send(json!({"type":"ticket_work_items_refresh","context":context})).unwrap();
    host.wait_record();
    assert_eq!(host.count(), base, "a read retry records nothing");
    assert_eq!(host.head(), head);
}

#[test]
fn a_record_retry_records_only_the_matching_save_and_open_design() {
    let mut host = Host::new("matching-retry");
    let base = host.count();
    let notes = host.root.join("notes.txt");
    let baseline_notes = std::fs::read(&notes).unwrap();
    std::fs::write(&notes, b"unrelated change\n").unwrap();
    host.change_design();
    host.save("file.save", json!({}));
    assert!(!host.app.session.is_dirty(), "the save that the record refused itself succeeded");
    let state = host.state();
    assert_eq!(state["workItemsRecord"]["status"], "notRecorded", "{state}");
    assert_eq!(state["workItemsRecord"]["retryable"], true, "{state}");
    assert_eq!(host.count(), base, "nothing was recorded while another tracked file was modified");

    // The failure belongs to Box.sc. Opening another design must not retry it there.
    let other = host.root.join("Other.sc");
    std::fs::write(&other, std::fs::read(&host.design).unwrap()).unwrap();
    host.app.session.path = Some(other.to_string_lossy().into_owned());
    host.app.session.mark_saved();
    let context = host.context();
    let error = host.send(json!({"type":"ticket_work_items_record_retry","context":context})).unwrap_err();
    host.wait_record();
    assert!(error.contains("changed") || error.contains("open design") || error.contains("belongs"), "{error}");
    assert_eq!(host.count(), base, "a stale design does not record another file");

    host.app.session.path = Some(host.design.to_string_lossy().into_owned());
    host.app.session.mark_saved();
    std::fs::write(&notes, baseline_notes).unwrap();
    std::fs::remove_file(&other).unwrap();
    let stale = host.send(json!({"type":"ticket_work_items_record_retry","context":"stale"}));
    assert!(stale.is_err(), "a stale page context is rejected before any retry");
    host.wait_record();
    assert_eq!(host.count(), base, "a stale context records nothing");
    assert!(!ui::save_job::record_busy(&host.app));
    host.send(json!({"type":"ticket_work_items_record_retry","context":context})).unwrap();
    host.wait_record();
    assert_eq!(host.count(), base + 1, "the matching failed save is recorded");
    assert_eq!(host.commit_paths("HEAD"), vec![host.relative()]);
}

#[test]
fn a_nonretryable_record_failure_is_not_offered_as_a_retry() {
    let mut host = Host::with_identity("nonretryable-retry", false, true);
    let base = host.count();
    host.change_design();
    host.save("file.save", json!({}));
    let state = host.state();
    assert_eq!(state["workItemsRecord"]["status"], "notRecorded", "{state}");
    assert_eq!(state["workItemsRecord"]["retryable"], false, "{state}");
    assert_eq!(state["workItemsRecord"]["identity"], true, "{state}");
    let context = host.context();
    let error = host.send(json!({"type":"ticket_work_items_record_retry","context":context})).unwrap_err();
    host.wait_record();
    assert!(error.contains("identity") || error.contains("Git name") || error.contains("retry") || error.contains("cannot"), "{error}");
    assert_eq!(host.count(), base, "a nonretryable failure does not start a second record");
    assert!(!ui::save_job::record_busy(&host.app));
}

#[test]
fn a_read_refresh_without_a_work_items_snapshot_is_a_real_read() {
    let mut app = ui::SolveApp::new(Session::default(), Default::default());
    let ctx = egui::Context::default();
    ui::tickets::receive(&mut app, &ctx, r#"{"type":"ticket_work_items_refresh","context":"1"}"#)
        .expect("a read refresh in a view without a Work Items snapshot is answered");
    let state: Value = serde_json::from_str(&ui::tickets::page_state(&mut app)).unwrap();
    assert!(state.get("workItems").is_none(), "the view still has no Work Items snapshot: {state}");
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
    assert_eq!(error, "Sign in to make changes");
    let error = signed_out.send(json!({"type":"ticket_work_items_record_retry","context":context})).unwrap_err();
    assert_eq!(error, "Sign in to make changes");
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
    host.wait_recovery();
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
fn forced_recovery_waits_for_its_worker_result_to_admit_a_write() {
    let mut host = Host::new("force-worker");
    let context = host.context();
    let bytes = std::fs::read(&host.design).unwrap();
    let journal = adoption_journal(&host, "forceworker", &bytes);
    ui::tickets::work_items_record_read_again(&mut host.app);
    let uid = host.app.session.uid;
    ui::save_job::begin_test_save(&mut host.app, uid);
    ui::tickets::tick(&mut host.app);
    ui::tickets::test_age_recovery_wait(&mut host.app);
    let gate = ui::tickets::test_stall_next_recovery_worker();
    host.send(json!({"type":"ticket_work_items_recovery_force","context":context})).unwrap();
    assert!(journal.exists(), "force resolved the journal before its worker ran");
    assert!(ui::tickets::work_items_recovery_busy(&host.app));
    gate.send(()).unwrap();
    host.wait_recovery();
    assert!(!journal.exists(), "force did not run recovery");
    assert_eq!(std::fs::read(&host.design).unwrap(), bytes);
    ui::save_job::end_test_save(&mut host.app);
}

#[test]
fn recovery_force_is_signed_in_and_has_no_assistant_or_control_route() {
    let mut signed_out = Host::signed_out("force-out");
    let context = signed_out.context();
    let error = signed_out.send(json!({"type":"ticket_work_items_recovery_force","context":context})).unwrap_err();
    assert_eq!(error, "Sign in to make changes");

    let mut host = Host::new("force-routes");
    let message = json!({"type":"ticket_work_items_recovery_force","context":"1"}).to_string();
    let error = ui::agent_chat::web::act(&mut host.app, &host.ctx, &message).unwrap_err();
    assert!(error.contains("unknown") || error.contains("not"), "{error}");
    assert!(intcad_project::command::find("ticket_work_items_recovery_force").is_none());
    let signed_out_context = signed_out.context();
    for route in ["ticket_work_items_recovery_restore", "ticket_work_items_recovery_keep", "ticket_work_items_recovery_discard"] {
        let error = signed_out.send(json!({"type":route,"context":signed_out_context,"action":"test"})).unwrap_err();
        assert_eq!(error, "Sign in to make changes", "{route}");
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
    write_adoption_archive(&host.root, action, files);
    let state = host.state();
    assert!(state["workItemsUnrecorded"]["recoveryArchives"].as_array().unwrap().iter()
        .any(|archive| archive["action"] == action), "{state}");
}

fn write_adoption_archive(root: &std::path::Path, action: &str, files: &[(&str, &[u8], &[u8], Option<&[u8]>)]) {
    let git = intcad_project::work_items::Git::open(root).unwrap();
    let mut paths = Vec::new();
    for (path, saved, worktree, old) in files {
        let destination = root.join(path);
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
}

fn publication_archive(host: &mut Host, action: &str) -> String {
    let path = write_publication_archive(&host.root, action, true);
    // The archive was written outside the scan that listed the previous archives.
    ui::tickets::work_items_record_refreshed(&mut host.app);
    let state = host.state();
    assert!(state["workItemsUnrecorded"]["recoveryArchives"].as_array().unwrap().iter()
        .any(|archive| archive["action"] == action), "{}", state["workItemsUnrecorded"]);
    path
}

fn write_publication_archive(root: &std::path::Path, action: &str, installed: bool) -> String {
    let git = intcad_project::work_items::Git::open(root).unwrap();
    let old = git.resolve("HEAD").unwrap();
    let path = ".intcad/work-items/abc/item.json".to_string();
    let item = b"{\n  \"v\": 1,\n  \"id\": \"abc\"\n}\n";
    let tree = git.tree_from(Some(&old), &[(path.clone(), Some(item.to_vec()))]).unwrap();
    let new = git.commit_object(&tree, &[old.clone()], "candidate\n").unwrap();
    if installed {
        git.text(&["read-tree", &new]).unwrap();
        std::fs::create_dir_all(root.join(".intcad/work-items/abc")).unwrap();
        std::fs::write(root.join(&path), String::from_utf8(item.to_vec()).unwrap().replace('\n', "\r\n")).unwrap();
    }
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
    path
}

#[test]
fn record_keeps_a_moved_publication_and_settles_only_its_warning() {
    let mut host = Host::new("keep-moved-publication");
    write_publication_archive(&host.root, "moved", false);
    host.git_text(&["commit", "--allow-empty", "-qm", "A later version"]);
    ui::tickets::test_write_notice_for_target(&mut host.app, "deliver", "uncertain", "refs/heads/main");
    ui::tickets::test_write_notice_for_target(&mut host.app, "undo", "uncertain", "refs/heads/other");
    ui::tickets::work_items_record_refreshed(&mut host.app);
    let state = host.state();
    let context = state["workItemsContext"].clone();
    let archive = &state["workItemsUnrecorded"]["recoveryArchives"][0];
    assert_eq!(archive["decisions"], json!(["keep"]), "{archive}");
    let tip = host.head();
    let file = std::fs::read(&host.design).unwrap();
    let archive_dir = host.root.join(".git/intcad-work-items/recovery");
    let manifest = std::fs::read(archive_dir.join("moved/action.json")).unwrap();
    host.send_archive(json!({"type":"ticket_work_items_recovery_keep","context":context,"action":"moved"})).unwrap();
    let settled = host.state();
    assert_eq!(settled["workItemsNotice"]["target"], "refs/heads/other");
    assert_eq!(settled["workItemsUnrecorded"]["keptArchive"], archive_dir.join("resolved/moved").to_string_lossy().as_ref());
    assert_eq!(host.head(), tip);
    assert_eq!(std::fs::read(&host.design).unwrap(), file);
    assert_eq!(std::fs::read(archive_dir.join("resolved/moved/action.json")).unwrap(), manifest);
}

#[test]
fn publication_archive_can_be_discarded_only_after_confirmation() {
    let mut host = Host::new("discard-publication");
    let path = publication_archive(&mut host, "pubstuck");
    let context = host.context();
    host.send_archive(json!({"type":"ticket_work_items_recovery_discard","context":context,"action":"pubstuck"})).unwrap();
    let state = host.state();
    assert_eq!(state["workItemsUnrecorded"]["discardConfirm"]["action"], "pubstuck", "{state}");
    assert!(state["workItemsUnrecorded"]["discardConfirm"]["paths"].as_array().unwrap()
        .iter().any(|entry| entry == &json!(path)), "{state}");
    host.send_archive(json!({"type":"ticket_work_items_recovery_discard","context":context,"action":"pubstuck","confirm":true})).unwrap();
    let state = host.state();
    assert!(!state["workItemsUnrecorded"]["recoveryArchives"].as_array().unwrap().iter()
        .any(|archive| archive["action"] == "pubstuck"), "{state}");
    assert!(state["workItemsUnrecorded"]["discardConfirm"].is_null(), "{state}");
    assert!(!host.root.join(&path).exists(), "the discarded checkout still holds the delivered file");
    assert_eq!(host.git_text(&["write-tree"]), host.git_text(&["rev-parse", "HEAD^{tree}"]), "the index was not reset");
    assert!(host.root.join(".git/intcad-work-items/recovery/resolved/pubstuck").is_dir());
}

#[test]
fn publication_archive_discard_refuses_a_staged_edit_hidden_by_the_old_bytes() {
    let mut host = Host::new("discard-publication-staged");
    let path = publication_archive(&mut host, "pubstaged");
    // A person stages an edit at the journal path and then restores the work tree to the old
    // version. The work-tree bytes alone would look discardable; the index would be overwritten.
    std::fs::write(host.root.join(&path), b"staged edit\n").unwrap();
    host.git_text(&["add", "--", &path]);
    std::fs::remove_file(host.root.join(&path)).unwrap();
    let staged = host.git_text(&["rev-parse", &format!(":{}", path)]);
    let context = host.context();
    let error = host.send_archive(json!({"type":"ticket_work_items_recovery_discard","context":context,"action":"pubstaged","confirm":true})).unwrap_err();
    assert!(error.contains("neither the unfinished delivery's old nor new version"), "{error}");
    assert!(host.root.join(".git/intcad-work-items/recovery/pubstaged").is_dir(), "the archive was retired after a refusal");
    assert_eq!(host.git_text(&["rev-parse", &format!(":{}", path)]), staged, "the staged edit did not survive");
    assert!(!host.root.join(&path).exists(), "the old work-tree bytes were left alone");
}

#[test]
fn publication_archive_discard_refuses_bytes_that_are_neither_version() {
    let mut host = Host::new("discard-publication-external");
    let path = publication_archive(&mut host, "pubexternal");
    std::fs::write(host.root.join(&path), b"someone else's bytes\n").unwrap();
    let context = host.context();
    let error = host.send_archive(json!({"type":"ticket_work_items_recovery_discard","context":context,"action":"pubexternal","confirm":true})).unwrap_err();
    assert!(error.contains(&path), "{error}");
    assert!(host.root.join(".git/intcad-work-items/recovery/pubexternal").is_dir(), "the archive was retired after a refusal");
    assert_eq!(std::fs::read(host.root.join(&path)).unwrap(), b"someone else's bytes\n");
}


#[test]
fn a_pending_edit_blocks_updates_and_prompts_before_the_reload() {
    let mut host = Host::new("pending-edit");
    let root = host.root.clone();
    host.app.deferred_queue.push(("solid.box".into(), json!({})));
    let blocker = ui::tickets::test_session_update_blocker(&host.app, &root, "refs/heads/main")
        .expect("a queued edit command is dirty");
    assert!(blocker.contains("Finish or cancel the edit in"), "{blocker}");
    assert!(blocker.contains("Box.sc"), "{blocker}");
    let relative = host.relative();
    ui::tickets::test_reload_after_delivery(&mut host.app, &[relative]);
    assert!(ui::tickets::test_reload_modal_open(&host.app), "a pending edit must ask before the reload");
    host.app.deferred_queue.clear();
}

#[test]
fn a_chat_context_dialog_is_not_an_edit_of_the_active_design() {
    let mut host = Host::new("chat-dialog");
    let root = host.root.clone();
    host.app.dialog = Some(ui::dialogs::Dialog::chat_context(&[]));
    assert!(ui::tickets::test_session_update_blocker(&host.app, &root, "refs/heads/main").is_none(),
        "a picker that only selects chat context cannot change the design");
}

#[test]
fn a_confirmed_delivery_rechecks_the_live_edit() {
    let mut host = Host::new("confirm-edit");
    let root = host.root.clone();
    host.app.deferred_queue.push(("solid.box".into(), json!({})));
    // The same live guard the confirmation route calls, not only the review route.
    let blocker = ui::tickets::test_session_update_blocker(&host.app, &root, "refs/heads/main")
        .expect("the confirmation's live guard refuses");
    assert!(blocker.contains("Finish or cancel the edit in"), "{blocker}");
    host.app.deferred_queue.clear();
    assert!(ui::tickets::test_session_update_blocker(&host.app, &root, "refs/heads/main").is_none());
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
    let error = host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"nondesign","confirm":true})).unwrap_err();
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
    let error = source_host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":source_context,"action":"sourcefile","confirm":true})).unwrap_err();
    assert!(error.contains("design") || error.contains("safe"), "{error}");
    let error = source_host.send_archive(json!({"type":"ticket_work_items_recovery_keep","context":source_context,"action":"sourcefile"})).unwrap_err();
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
    let error = host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"guardtest","confirm":true})).unwrap_err();
    assert!(error.contains("Wait for the current save"), "{error}");
    ui::save_job::end_test_save(&mut host.app);
    let git = intcad_project::work_items::Git::open(&host.root).unwrap();
    let held = intcad_project::work_items::Lock::acquire(&git).unwrap();
    let error = host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"guardtest","confirm":true})).unwrap_err();
    assert!(error.contains("lock") || error.contains("writer"), "{error}");
    drop(held);
}

/// Write a valid interrupted adoption journal for the open design, leaving the work tree bytes.
fn adoption_journal(host: &Host, action: &str, bytes: &[u8]) -> PathBuf {
    let git = intcad_project::work_items::Git::open(&host.root).unwrap();
    std::fs::write(&host.design, bytes).unwrap();
    let head = host.head();
    let old_object = git.text(&["rev-parse", &format!("HEAD:{}", host.relative())]).unwrap();
    let object = git.write_blob(bytes).unwrap();
    let journal = json!({
        "kind": "adoption", "action": action, "branch": "main", "base": head,
        "commit": null, "tree": null,
        "paths": [{
            "path": host.relative(), "new_sha256": sha256_hex(bytes), "old_exists": true,
            "object": object, "old_object": old_object, "old_mode": "100644",
        }],
        "started_unix_nanos": 0,
    });
    let path = git.private("journal").unwrap().join(format!("{action}.json"));
    std::fs::write(&path, serde_json::to_vec(&journal).unwrap()).unwrap();
    path
}

fn design_bytes(diameter: f64) -> Vec<u8> {
    let mut session = Session::default();
    session.execute("solid.sphere", &json!({"diameter": diameter})).unwrap();
    solidcraft_engine::io::write_design_container(&session.doc).unwrap()
}

#[test]
fn work_items_save_as_picker_can_copy_out_of_a_paused_recovery_or_reserved_folder() {
    for paused in [true, false] {
        let mut host = Host::signed_out(if paused { "picker-paused" } else { "picker-reserved" });
        if paused {
            adoption_journal(&host, "pickercopy", &design_bytes(6.0));
            host.app.logic(&host.ctx);
            assert_eq!(host.state()["workItemsUnrecorded"]["waitingForWriter"], true);
        } else {
            let folder = host.root.join(intcad_project::work_items::migrate::RECEIPT_DIR);
            std::fs::create_dir_all(&folder).unwrap();
            let path = folder.join("Box.sc");
            std::fs::copy(&host.design, &path).unwrap();
            host.app.session.path = Some(path.to_string_lossy().into_owned());
        }
        assert!(ui::tickets::test_save_blocked(&host.app, "file.save", &json!({})));
        let outside_owner = Temp::new("picker-copy-destination");
        let outside = outside_owner.join("Copy.sc");
        let path = outside.to_string_lossy().into_owned();
        host.app.services.pick_save = Some(Box::new(move |_, _| Box::pin(std::future::ready(Some(path.clone())))));
        ui::toolbar::test_save_as_action(&mut host.app);
        assert!(host.app.file_picker_busy(), "Save As did not offer an outside copy (paused={paused}): {:?}", host.app.status);
        host.app.logic(&host.ctx);
        ui::save_job::tick(&mut host.app, true);
        assert!(outside.is_file(), "outside copy not saved (paused={paused}): {:?}", host.app.status);
    }
}

#[test]
fn recovery_on_open_waits_for_a_writer_without_spending_the_open_admission() {
    use crate::assistant_ticket_writes_tests::{project_evidence, sign_in_fixture};
    for marker_only in [false, true] {
        let mut host = Host::signed_out(if marker_only { "wait-stale-lock" } else { "wait-adoption" });
        let interrupted = if marker_only {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "assistant_web::work_items_record_tests::lock_marker_crash_child", "--test-threads=1"])
                .env("INTCAD_RECORD_LOCK_ROOT", &host.root).status().unwrap();
            assert_eq!(status.code(), Some(77));
            host.root.join(".git/intcad-work-items/lock/writer.lock")
        } else {
            adoption_journal(&host, "waitforwriter", &design_bytes(6.0))
        };
        let before = project_evidence(&host.root);
        for _ in 0..6 {
            host.app.logic(&host.ctx);
            let state = host.state();
            assert!(interrupted.exists(), "signed-out open changed the project (marker_only={marker_only})");
            assert_eq!(state["workItemsUnrecorded"]["waitingForWriter"], true, "{state}");
            assert!(state["workItems"].is_object(), "reading did not stop");
            assert_eq!(project_evidence(&host.root), before);
        }
        assert!(host.app.run("file.save", json!({})).is_err(), "the paused recovery still guards the save destination");
        assert_eq!(project_evidence(&host.root), before);
        // The project-open admission belongs to the window/checkout, not the old account.
        sign_in_fixture(&mut host.app); // synthetic-account, distinct from the record fixture's alice
        assert_eq!(host.state()["workItemsUnrecorded"]["waitingForWriter"], false);
        assert!(!interrupted.exists(), "sign-in did not spend the pending open admission");
        let subsequent = adoption_journal(&host, "secondjournal", &design_bytes(7.0));
        ui::tickets::work_items_record_refreshed(&mut host.app);
        host.state();
        assert!(subsequent.exists(), "the same open admission was spent twice");
    }
}

#[test]
fn an_unreadable_journal_directory_does_not_claim_an_interruption() {
    let mut host = Host::signed_out("unreadable-journal");
    let journal = host.root.join(".git/intcad-work-items/journal");
    std::fs::create_dir_all(journal.parent().unwrap()).unwrap();
    std::fs::write(journal, b"not a directory").unwrap();
    let state = host.state();
    assert!(state["workItemsUnrecorded"]["error"]["details"].as_str().unwrap().contains("journal could not be read"));
    assert_eq!(state["workItemsUnrecorded"]["waitingForWriter"], false, "an unreadable directory is not a confirmed interruption");
}

#[test]
fn sign_in_hides_the_recovery_prompt_even_while_a_save_defers_the_scan() {
    let mut host = Host::signed_out("sign-in-prompt-deferred");
    let journal = adoption_journal(&host, "deferredprompt", &design_bytes(6.0));
    assert_eq!(host.state()["workItemsUnrecorded"]["waitingForWriter"], true);
    let uid = host.app.session.uid;
    ui::save_job::begin_test_save(&mut host.app, uid);
    crate::assistant_ticket_writes_tests::sign_in_fixture(&mut host.app);
    let state = host.state();
    assert_eq!(state["workItemsUnrecorded"]["recoveryWait"]["waiting"], true);
    assert!(journal.exists(), "the save must still defer recovery");
    assert_eq!(state["workItemsUnrecorded"]["waitingForWriter"], false, "the writer is already signed in");
    ui::save_job::end_test_save(&mut host.app);
}

/// Make Git root discovery fail for this checkout: `.git` is present but not a repository.
/// Returns the moved real repository so the test can restore it.
fn break_git_root(root: &PathBuf) -> PathBuf {
    let moved = root.join(".git-real");
    std::fs::rename(root.join(".git"), &moved).unwrap();
    std::fs::create_dir(root.join(".git")).unwrap();
    moved
}

fn restore_git_root(root: &PathBuf, moved: &PathBuf) {
    std::fs::remove_dir(root.join(".git")).unwrap();
    std::fs::rename(moved, root.join(".git")).unwrap();
}

/// Make the design under `root` the active tab again.
fn activate_root(app: &mut SolveApp, root: &std::path::Path) {
    let index = ui::documents::open_sessions(app).iter()
        .position(|session| session.path.as_deref().is_some_and(|path| std::path::Path::new(path).starts_with(root)))
        .expect("the root still has an open design");
    ui::documents::switch(app, index);
}

#[test]
fn inspect_is_a_read_even_when_unsigned_or_stale() {
    use crate::assistant_ticket_writes_tests::project_evidence;

    let mut unsigned = Host::signed_out("inspect-unsigned");
    std::fs::write(&unsigned.design, design_bytes(4.0)).unwrap();
    let context = unsigned.context();
    let before = project_evidence(&unsigned.root);
    unsigned.send(json!({"type":"ticket_work_items_record_inspect","context":context})).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while ui::tickets::work_items_inspect_busy(&unsigned.app) {
        unsigned.app.logic(&unsigned.ctx);
        assert!(Instant::now() < deadline, "signed-out Inspect never answered");
        std::thread::yield_now();
    }
    assert_eq!(unsigned.state()["workItemsUnrecorded"]["inspect"][0]["path"], unsigned.relative());
    assert_eq!(project_evidence(&unsigned.root), before);

    unsigned.state();
    let journal = adoption_journal(&unsigned, "unsignedinspect", &design_bytes(5.0));
    let context = unsigned.context();
    unsigned.send(json!({"type":"ticket_work_items_refresh","context":context})).unwrap();
    unsigned.send(json!({"type":"ticket_work_items_record_inspect","context":context})).unwrap();
    assert!(journal.exists(), "an unsigned Inspect recovered a journal");
    // Settle the retained project-open admission before testing a stale Inspect. Only
    // the first journal can be resolved by that admission; the later one must survive.
    unsigned.app.account = ui::account::State::with_port(Box::new(Account));
    unsigned.state();
    assert!(!journal.exists(), "the signed-in scan did not use the open admission");
    let journal = adoption_journal(&unsigned, "staleinspect", &design_bytes(6.0));
    let error = unsigned.send(json!({"type":"ticket_work_items_record_inspect","context":"outdated"})).unwrap_err();
    assert!(error.contains("no longer current") || error.contains("selection"), "{error}");
    for _ in 0..2 { unsigned.app.logic(&unsigned.ctx); }
    assert!(journal.exists(), "a stale Inspect recovered a journal");
}

#[test]
fn revoked_writer_cannot_start_explicit_recovery_or_record_now() {
    use crate::assistant_ticket_writes_tests::project_evidence;

    let mut recovery = Host::new("revoked-recovery");
    let context = recovery.context();
    let journal = adoption_journal(&recovery, "revoked", &design_bytes(5.0));
    let before = project_evidence(&recovery.root);
    let gate = ui::tickets::test_stall_next_recovery_worker();
    recovery.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
    assert!(ui::tickets::test_recovery_worker_running(&recovery.app));
    recovery.app.account.request(ui::account::Action::SignOut);
    gate.send(()).unwrap();
    recovery.wait_recovery();
    assert!(journal.exists(), "recovery removed the journal after writer revocation");
    assert_eq!(project_evidence(&recovery.root), before);
    assert_eq!(ui::tickets::test_recovery_page(&recovery.app)["error"]["refusal"], "sign_in");

    let mut record = Host::new("revoked-record-now");
    let context = record.context();
    std::fs::write(&record.design, design_bytes(7.0)).unwrap();
    let before = project_evidence(&record.root);
    let (release, wait) = std::sync::mpsc::channel();
    ui::save_job::test_record_worker_hooks(move || { wait.recv().unwrap(); }, || {});
    record.send(json!({"type":"ticket_work_items_record_now","context":context})).unwrap();
    assert!(ui::save_job::record_busy(&record.app));
    record.app.account.request(ui::account::Action::SignOut);
    release.send(()).unwrap();
    record.wait_record();
    assert_eq!(project_evidence(&record.root), before);
    assert!(matches!(ui::save_job::record_status(&record.app).map(|status| &status.view),
        Some(ui::save_job::RecordStateView::Refused(error))
            if error.refusal() == Some(intcad_project::work_items::RefusalReason::SignIn)));
}

#[test]
fn a_valid_inspect_does_not_recover_and_explicit_recovery_does() {
    let mut host = Host::new("inspect-read-only");
    host.state();
    let journal = adoption_journal(&host, "validinspect", &design_bytes(5.0));
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_refresh","context":context})).unwrap();
    host.send(json!({"type":"ticket_work_items_record_inspect","context":context})).unwrap();
    for _ in 0..3 { host.app.logic(&host.ctx); }
    assert!(journal.exists(), "a valid read-only Inspect admitted recovery");
    // Save- and owner-gated Inspect messages are reads too and must not admit recovery.
    let uid = host.app.session.uid;
    ui::save_job::begin_test_save(&mut host.app, uid);
    let error = host.send(json!({"type":"ticket_work_items_record_inspect","context":context})).unwrap_err();
    assert!(error.contains("Wait") || error.contains("save"), "{error}");
    ui::save_job::end_test_save(&mut host.app);
    let gate = ui::tickets::test_stall_next_recovery_worker();
    host.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
    let error = host.send(json!({"type":"ticket_work_items_record_inspect","context":context})).unwrap_err();
    assert!(error.contains("in progress") || error.contains("Wait"), "{error}");
    assert!(journal.exists(), "an owner-gated Inspect recovered a journal");
    gate.send(()).unwrap();
    host.wait_recovery();
    assert!(!journal.exists(), "the explicit recovery did not resolve the journal");
}

#[test]
fn a_failed_first_scan_does_not_leave_a_project_open_admission() {
    let mut host = Host::new("first-scan-fails");
    host.change_design();
    std::fs::write(&host.design, solidcraft_engine::io::write_design(&host.app.session.doc)).unwrap();
    let moved = break_git_root(&host.root);
    let failed = host.state();
    assert_eq!(failed["workItemsUnrecorded"]["error"]["situation"], "unknown", "{failed}");
    restore_git_root(&host.root, &moved);
    let journal = adoption_journal(&host, "failedopen", &design_bytes(5.0));
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_refresh","context":context})).unwrap();
    for _ in 0..3 { host.app.logic(&host.ctx); }
    assert!(journal.exists(), "a failed first open left a free recovery admission");
}

fn private_entries(root: &std::path::Path) -> Vec<String> {
    let directory = root.join(".git/intcad-work-items");
    let mut entries = std::fs::read_dir(directory).map(|entries| entries.filter_map(Result::ok)
        .map(|entry| format!("{}:{:?}", entry.file_name().to_string_lossy(), entry.file_type().map(|kind| kind.is_dir())))
        .collect::<Vec<_>>()).unwrap_or_default();
    entries.sort();
    entries
}

#[test]
fn a_failed_optional_probe_still_offers_the_goal_view() {
    let mut host = Host::new("goal-probe-view");
    let git = intcad_project::work_items::Git::open(&host.root).unwrap();
    let head = git.resolve("HEAD").unwrap();
    let goal = intcad_project::work_items::Item::new("goal".into(), "goal", "Bounded goal".into());
    let tree = git.tree_from(Some(&head), &[
        (intcad_project::work_items::Item::path("goal"),
         Some(intcad_project::work_items::format::item_bytes(&goal).unwrap())),
    ]).unwrap();
    let tip = git.commit_object(&tree, &[head], "goal").unwrap();
    git.text(&["update-ref", "refs/heads/task/goal", &tip]).unwrap();
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_refresh","context":context})).unwrap();
    intcad_project::work_items::git::set_test_fail_command_after("for-each-ref", 0);
    host.send(json!({"type":"ticket_work_items_open","context":context,"id":"goal"})).unwrap();
    let state = host.state();
    let detail = &state["workItems"]["detail"];
    assert!(detail["error"].is_null(), "an optional probe hid the goal view: {detail}");
    assert_eq!(detail["definition"]["id"], "goal", "{detail}");
    assert!(!detail["locations"].as_array().unwrap().is_empty());
    assert_eq!(detail["probeError"]["situation"], "unknown", "the probe error is separate: {detail}");
    assert_eq!(detail["probeError"]["action"], "retry_read", "{detail}");
}


#[test]
fn pending_decisions_survive_a_transient_no_snapshot_frame() {
    let mut host = Host::new("no-snapshot-decisions");
    let saved = design_bytes(7.0);
    let worktree = design_bytes(8.0);
    let base = design_bytes(9.0);
    adoption_archive(&mut host, "nosnapshot", &[("Box.sc", &saved, &worktree, Some(&base))]);
    ui::tickets::test_set_pending_archive_decisions(&mut host.app, "nosnapshot");
    assert!(host.state()["workItemsUnrecorded"]["restoreConfirm"].is_array());
    // Hide the Work Items view for exactly one saved-changes tick, as a transient frame does.
    ui::tickets::test_no_snapshot_record_tick(&mut host.app);
    let state = host.state();
    assert!(state["workItemsUnrecorded"]["restoreConfirm"].is_array(),
        "a transient no-snapshot frame dropped the restore decision: {state}");
    assert!(state["workItemsUnrecorded"]["discardConfirm"].is_object(),
        "a transient no-snapshot frame dropped the discard decision: {state}");
}

fn close_root_design(host: &mut Host) {
    let index = ui::documents::open_sessions(&host.app).iter()
        .position(|session| session.path.as_deref().is_some_and(|path| std::path::Path::new(path).starts_with(&host.root)))
        .expect("the root has an open design");
    ui::documents::close(&mut host.app, index, true);
}

fn reopen_root_design(host: &mut Host) {
    let mut session = Session::default();
    session.path = Some(host.design.to_string_lossy().into_owned());
    session.mark_saved();
    ui::documents::open_tab(&mut host.app, session).unwrap();
}

#[test]
fn close_observed_then_reopen_admits_one_recovery() {
    let mut host = Host::new("close-reopen");
    host.state();
    close_root_design(&mut host);
    ui::tickets::tick(&mut host.app);
    let journal = adoption_journal(&host, "reopen", &design_bytes(5.0));
    reopen_root_design(&mut host);
    ui::tickets::work_items_record_refreshed(&mut host.app);
    host.state();
    assert!(!journal.exists(), "a real close and reopen did not admit its project-open recovery");
}

#[test]
fn same_frame_close_and_reopen_is_not_a_new_project_open() {
    let mut host = Host::new("same-frame-reopen");
    host.state();
    close_root_design(&mut host);
    reopen_root_design(&mut host);
    let journal = adoption_journal(&host, "sameframe", &design_bytes(5.0));
    // A real page_state runs the saved-changes tick; a mere refresh call would prove nothing.
    let state = host.state();
    assert!(journal.exists(), "a close+reopen between ticks admitted a new recovery: {state}");
}

#[test]
fn pending_decisions_survive_hidden_panel_and_root_switch_until_close() {
    let mut host = Host::new("decision-ownership");
    let saved = design_bytes(7.0);
    let worktree = design_bytes(8.0);
    let base = design_bytes(9.0);
    adoption_archive(&mut host, "ownerarchive", &[("Box.sc", &saved, &worktree, Some(&base))]);
    ui::tickets::test_set_pending_archive_decisions(&mut host.app, "ownerarchive");
    assert!(host.state()["workItemsUnrecorded"]["restoreConfirm"].is_array());
    // Hidden panel: the Tickets frame is not painted, but the saved-changes state is unchanged.
    host.app.home.open = true;
    host.app.logic(&host.ctx);
    host.app.home.open = false;
    let hidden = host.state();
    assert!(hidden["workItemsUnrecorded"]["restoreConfirm"].is_array());
    assert!(hidden["workItemsUnrecorded"]["discardConfirm"].is_object());
    // A→B→A keeps the decisions because A never closed.
    let (_root_b, _, _owner_b) = open_second_project(&mut host.app);
    ui::tickets::tick(&mut host.app);
    let b = host.state();
    assert!(b["workItemsUnrecorded"]["restoreConfirm"].is_null(),
        "A's prompt was offered while B was shown: {b}");
    activate_root(&mut host.app, &host.root);
    ui::tickets::tick(&mut host.app);
    let back = host.state();
    assert!(back["workItemsUnrecorded"]["restoreConfirm"].is_array());
    assert!(back["workItemsUnrecorded"]["discardConfirm"].is_object());
    // Closing every design of A ends its decisions.
    close_root_design(&mut host);
    ui::tickets::tick(&mut host.app);
    let closed = host.state();
    assert!(closed["workItemsUnrecorded"]["restoreConfirm"].is_null(), "{closed}");
    assert!(closed["workItemsUnrecorded"]["discardConfirm"].is_null(), "{closed}");
}

#[test]
#[ignore = "launched by a_record_that_landed_then_failed_its_read_admits_the_rescan"]
fn record_after_ref_read_failure_child() {
    if std::env::var_os("INTCAD_RECORD_AFTER_REF_CHILD").is_none() { return; }
    let mut host = Host::new("after-ref-child");
    intcad_project::work_items::set_test_fail_after_ref(true);
    host.change_design();
    host.save("file.save", json!({}));
    let journal_dir = intcad_project::work_items::Git::open(&host.root).unwrap()
        .private("journal").unwrap();
    let before = std::fs::read_dir(&journal_dir).unwrap().filter_map(Result::ok).count();
    assert!(before > 0, "the record did not land a journal before the failed read");
    for _ in 0..4 { ui::tickets::tick(&mut host.app); }
    let after = std::fs::read_dir(&journal_dir).unwrap().filter_map(Result::ok).count();
    assert_eq!(after, 0, "the may-have-written record did not admit its rescan");
}

#[test]
fn a_record_that_landed_then_failed_its_read_admits_the_rescan() {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "assistant_web::work_items_record_tests::record_after_ref_read_failure_child", "--test-threads=1", "--nocapture"])
        .env("INTCAD_RECORD_AFTER_REF_CHILD", "1")
        .env("INTCAD_TEST_ACTION_FAIL", "adoption-after-ref")
        .output().unwrap();
    assert!(output.status.success(), "the child record/read failure did not recover its journal:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "the child test did not execute:\n{}", String::from_utf8_lossy(&output.stdout));
}

#[test]
fn a_record_refused_before_writing_does_not_admit_recovery() {
    let mut host = Host::new("refused-before-write");
    host.state();
    let journal = adoption_journal(&host, "refusedrecord", &design_bytes(5.0));
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_record_now","context":context})).unwrap();
    host.wait_record();
    for _ in 0..3 { host.app.logic(&host.ctx); }
    assert!(journal.exists(), "a record refused before writing recovered the journal");
}

#[test]
fn a_record_worker_git_read_failure_leaves_an_unrelated_journal() {
    let mut host = Host::new("record-read-failure");
    let context = host.context();
    let tip = host.head();
    let bytes = design_bytes(5.0);
    let journal = adoption_journal(&host, "readfailure", &bytes);
    let (release, wait) = std::sync::mpsc::channel();
    ui::save_job::test_record_worker_hooks(move || wait.recv().unwrap(), || {});
    host.send(json!({"type":"ticket_work_items_record_now","context":context})).unwrap();
    let git = host.root.join(".git");
    let hidden = host.root.join(".git-test-hidden");
    std::fs::rename(&git, &hidden).unwrap();
    release.send(()).unwrap();
    host.wait_record();
    std::fs::rename(hidden, git).unwrap();
    let state = host.state();
    assert_eq!(state["workItemsRecord"]["reason"]["situation"], "incomplete", "{}", state["workItemsRecord"]);
    for _ in 0..3 { host.state(); }
    assert!(journal.exists(), "a Git read failure admitted recovery");
    assert_eq!(host.head(), tip);
    assert_eq!(std::fs::read(&host.design).unwrap(), bytes);
}

#[test]
fn a_record_worker_cannot_commit_into_a_replacement_checkout() {
    let mut host = Host::new("record-replaced");
    let context = host.context();
    let replacement = Host::new("record-replacement");
    let replacement_head = replacement.head();
    std::fs::write(&replacement.design, design_bytes(11.0)).unwrap();
    let (release, wait) = std::sync::mpsc::channel();
    ui::save_job::test_record_worker_hooks(move || wait.recv().unwrap(), || {});
    host.send(json!({"type":"ticket_work_items_record_now","context":context})).unwrap();
    let away = host.root.with_extension("record-away");
    std::fs::rename(&host.root, &away).unwrap();
    std::fs::rename(&replacement.root, &host.root).unwrap();
    release.send(()).unwrap();
    host.wait_record();
    let actual = host.head();
    std::fs::rename(&host.root, &replacement.root).unwrap();
    std::fs::rename(away, &host.root).unwrap();
    assert_eq!(actual, replacement_head, "the old worker recorded the replacement's design");
}

#[test]
fn a_disconnected_record_worker_admits_its_own_root() {
    let mut host = Host::new("record-disconnect");
    let context = host.context();
    let root_a = host.root.clone();
    let before = host.head();
    host.change_design();
    let bytes_a = solidcraft_engine::io::write_design(&host.app.session.doc);
    std::fs::write(&host.design, &bytes_a).unwrap();
    let (release, wait) = std::sync::mpsc::channel();
    ui::save_job::test_record_worker_hooks(|| {}, move || {
        wait.recv().unwrap();
        panic!("the record worker stopped after recording without reporting");
    });
    host.send(json!({"type":"ticket_work_items_record_now","context":context})).unwrap();
    let (root_b, _, _owner_b) = open_second_project(&mut host.app);
    let bytes_b = std::fs::read(root_b.join("Box.sc")).unwrap();
    let git_b = intcad_project::work_items::Git::open(&root_b).unwrap();
    let tip_b = git_b.resolve("HEAD").unwrap();
    release.send(()).unwrap();
    host.wait_record();
    let tip_a = host.head();
    assert_ne!(tip_a, before, "the worker did not record before disconnecting");
    let journal_a = adoption_journal(&host, "afterdisconnect", &bytes_a);
    host.state();
    activate_root(&mut host.app, &root_a);
    let state = host.state();
    assert!(!journal_a.exists(), "the disconnected worker did not admit its own root: {state}");
    assert_eq!(host.head(), tip_a);
    assert_eq!(git_b.resolve("HEAD").unwrap(), tip_b);
    assert_eq!(std::fs::read(root_b.join("Box.sc")).unwrap(), bytes_b);
    assert_eq!(std::fs::read(&host.design).unwrap(), bytes_a);
}

#[test]
fn pending_decisions_are_not_offered_or_acted_on_for_another_root() {
    let mut host = Host::new("cross-root-decisions");
    let saved = design_bytes(7.0);
    let worktree = design_bytes(8.0);
    let base = design_bytes(9.0);
    adoption_archive(&mut host, "crossroot", &[("Box.sc", &saved, &worktree, Some(&base))]);
    ui::tickets::test_set_pending_archive_decisions(&mut host.app, "crossroot");
    assert!(host.state()["workItemsUnrecorded"]["restoreConfirm"].is_array());
    let (root_b, _, _owner_b) = open_second_project(&mut host.app);
    let b = host.state();
    assert!(b["workItemsUnrecorded"]["restoreConfirm"].is_null(),
        "root A's prompt was offered while B was shown: {b}");
    assert!(b["workItemsUnrecorded"]["discardConfirm"].is_null(), "{b}");
    let context = b["workItemsContext"].as_str().unwrap().to_string();
    let error = host.send(json!({"type":"ticket_work_items_recovery_restore",
        "context":context,"action":"crossroot","root":root_b.to_string_lossy()}))
        .unwrap_err();
    assert!(error.contains("current") || error.contains("archive") || error.contains("root") || error.contains("belongs"), "{error}");
    let tip_a = host.head();
    let git_b = intcad_project::work_items::Git::open(&root_b).unwrap();
    let tip_b = git_b.resolve("HEAD").unwrap();
    let design_b = std::fs::read(root_b.join("Box.sc")).unwrap();
    for route in ["restore", "discard", "keep"] {
        let error = host.send(json!({"type":format!("ticket_work_items_recovery_{route}"),
            "context":context,"action":"crossroot","root":root_b,"confirm":true})).unwrap_err();
        assert!(error.contains("another project"), "{route} looked up A's decision in B: {error}");
    }
    let mut results = Vec::new();
    for route in ["restore", "discard", "keep"] {
        let result = host.send(json!({"type":format!("ticket_work_items_recovery_{route}"),
            "context":context,"action":"crossroot","root":host.root,"confirm":true}));
        results.push((route, result));
    }
    assert!(results.iter().all(|(_, result)| result.as_ref().is_err_and(|error| error.contains("another project"))),
        "the mismatched shown root must be refused before looking up the archive: {results:?}");
    assert_eq!(host.head(), tip_a);
    assert_eq!(std::fs::read(&host.design).unwrap(), worktree);
    assert_eq!(git_b.resolve("HEAD").unwrap(), tip_b);
    assert_eq!(std::fs::read(root_b.join("Box.sc")).unwrap(), design_b);
    assert!(host.state()["workItemsUnrecorded"]["restoreConfirm"].is_null());
    activate_root(&mut host.app, &host.root);
    let a = host.state();
    assert!(a["workItemsUnrecorded"]["restoreConfirm"].is_array(), "A's prompt was lost");
    host.send(json!({"type":"ticket_work_items_recovery_keep","context":a["workItemsContext"],
        "action":"crossroot","root":host.root.to_string_lossy()})).unwrap();
}

#[test]
fn archive_actions_accept_an_equivalent_checkout_spelling() {
    let mut host = Host::new("alias-decisions");
    let bytes = std::fs::read(&host.design).unwrap();
    let saved = design_bytes(7.0);
    let base = design_bytes(9.0);
    for action in ["aliasrestore", "aliaskeep"] {
        write_adoption_archive(&host.root, action, &[("Box.sc", &saved, &bytes, Some(&base))]);
    }
    write_publication_archive(&host.root, "aliasdiscard", false);
    let a_tip = host.head();
    let (root_b, _, _owner_b) = open_second_project(&mut host.app);
    let b_bytes = std::fs::read(root_b.join("Box.sc")).unwrap();
    let git_b = intcad_project::work_items::Git::open(&root_b).unwrap();
    let b_tip = git_b.resolve("HEAD").unwrap();
    host.state();
    activate_root(&mut host.app, &host.root);
    let context = host.context();
    let alternate = host.root.join(".git").join("..");
    host.send(json!({"type":"ticket_work_items_recovery_discard","context":context,"action":"aliasdiscard","root":alternate})).unwrap();
    host.send(json!({"type":"ticket_work_items_recovery_discard","context":context,"action":"aliasdiscard","root":alternate,"confirm":true})).unwrap();
    host.send(json!({"type":"ticket_work_items_recovery_keep","context":context,"action":"aliaskeep","root":alternate})).unwrap();
    assert_eq!(host.head(), a_tip);
    host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"aliasrestore","root":alternate})).unwrap();
    let state = host.state();
    let pin = &state["workItemsUnrecorded"]["restoreConfirm"][0]["currentSha256"];
    assert!(pin.is_string(), "an alternate spelling did not bind the real decision");
    host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"aliasrestore",
        "root":alternate,"confirm":true,"currentSha256":{"Box.sc":pin}})).unwrap();
    assert_eq!(std::fs::read(&host.design).unwrap(), saved);
    host.wait_record();
    assert_eq!(git_b.resolve("HEAD").unwrap(), b_tip);
    assert_eq!(std::fs::read(root_b.join("Box.sc")).unwrap(), b_bytes);
    std::fs::remove_dir_all(root_b).unwrap();
}

#[test]
fn a_colliding_archive_decision_applies_only_to_the_shown_checkout() {
    let mut host = Host::new("collision-a");
    let saved = design_bytes(7.0);
    let bytes = std::fs::read(&host.design).unwrap();
    let base = design_bytes(9.0);
    adoption_archive(&mut host, "sharedid", &[("Box.sc", &saved, &bytes, Some(&base))]);
    let context = host.context();
    host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"sharedid"})).unwrap();
    let (checkout_b, _, _owner_b) = open_second_project(&mut host.app);
    let b_bytes = std::fs::read(checkout_b.join("Box.sc")).unwrap();
    write_adoption_archive(&checkout_b, "sharedid", &[("Box.sc", &saved, &b_bytes, Some(&base))]);
    let context = host.context();
    assert!(host.state()["workItemsUnrecorded"]["recoveryArchives"].as_array().unwrap().iter()
        .any(|archive| archive["action"] == "sharedid"));
    ui::tickets::test_set_pending_archive_decisions(&mut host.app, "sharedid");
    host.send(json!({"type":"ticket_work_items_recovery_keep","context":context,"action":"sharedid","root":checkout_b})).unwrap();
    assert_eq!(std::fs::read(checkout_b.join("Box.sc")).unwrap(), b_bytes);
    assert!(checkout_b.join(".git/intcad-work-items/recovery/resolved/sharedid").is_dir());
    activate_root(&mut host.app, &host.root);
    assert!(host.state()["workItemsUnrecorded"]["restoreConfirm"].is_array());
    assert!(host.root.join(".git/intcad-work-items/recovery/sharedid").is_dir());
    assert_eq!(std::fs::read(&host.design).unwrap(), bytes);
    std::fs::remove_dir_all(checkout_b).unwrap();
}

#[test]
fn reporting_an_unopened_checkout_does_not_admit_recovery() {
    let mut host = Host::new("genuine-open");
    let other = Host::new("unopened");
    assert!(!ui::tickets::test_request_project_open(&mut host.app, &other.root));
    assert!(ui::tickets::test_request_project_open(&mut host.app, &host.root));
}

#[test]
fn a_record_in_root_b_does_not_drop_root_as_decisions() {
    let mut host = Host::new("record-cross-root");
    let saved = design_bytes(7.0);
    let worktree = std::fs::read(&host.design).unwrap();
    let base = design_bytes(9.0);
    adoption_archive(&mut host, "recordcross", &[("Box.sc", &saved, &worktree, Some(&base))]);
    write_publication_archive(&host.root, "recorddiscarda", false);
    let context = host.context();
    host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"recordcross"})).unwrap();
    host.send_archive(json!({"type":"ticket_work_items_recovery_discard","context":context,"action":"recorddiscarda"})).unwrap();
    assert!(host.state()["workItemsUnrecorded"]["restoreConfirm"].is_array());
    assert_eq!(host.state()["workItemsUnrecorded"]["discardConfirm"]["action"], "recorddiscarda");
    let (root_b, _, _owner_b) = open_second_project(&mut host.app);
    let bytes_b = std::fs::read(root_b.join("Box.sc")).unwrap();
    write_adoption_archive(&root_b, "recordcrossb", &[("Box.sc", &saved, &bytes_b, Some(&base))]);
    write_publication_archive(&root_b, "recorddiscardb", false);
    let context = host.state()["workItemsContext"].as_str().unwrap().to_string();
    host.send(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"recordcrossb","root":root_b})).unwrap();
    host.send(json!({"type":"ticket_work_items_recovery_discard","context":context,"action":"recorddiscardb","root":root_b})).unwrap();
    let git_b = intcad_project::work_items::Git::open(&root_b).unwrap();
    let tip_b = git_b.resolve("HEAD").unwrap();
    let tip_a = host.head();
    host.send(json!({"type":"ticket_work_items_record_now","context":context})).unwrap();
    host.wait_record();
    for _ in 0..3 { host.app.logic(&host.ctx); }
    let b = host.state();
    assert!(b["workItemsUnrecorded"]["restoreConfirm"].is_array(), "{b}");
    assert_eq!(b["workItemsUnrecorded"]["discardConfirm"]["action"], "recorddiscardb");
    // A landed record in B clears only B's decisions; A's prompts must survive.
    host.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    let design_b = host.app.session.path.clone().expect("B design");
    std::fs::write(&design_b, solidcraft_engine::io::write_design(&host.app.session.doc)).unwrap();
    host.save("file.save", json!({}));
    let b = host.state();
    assert_eq!(b["workItemsRecord"]["status"], "recorded", "{b}");
    assert_ne!(git_b.resolve("HEAD").unwrap(), tip_b);
    assert!(b["workItemsUnrecorded"]["restoreConfirm"].is_null(), "{b}");
    assert!(b["workItemsUnrecorded"]["discardConfirm"].is_null(), "{b}");
    activate_root(&mut host.app, &host.root);
    let a = host.state();
    assert!(a["workItemsUnrecorded"]["restoreConfirm"].is_array(),
        "a record in B dropped A's restore decision: {a}");
    assert_eq!(a["workItemsUnrecorded"]["discardConfirm"]["action"], "recorddiscarda");
    assert_eq!(host.head(), tip_a);
    assert_eq!(std::fs::read(&host.design).unwrap(), worktree);
}

#[test]
fn a_failed_lock_recovery_reports_its_started_write() {
    let mut host = Host::new("lock-failed");
    let saved = design_bytes(7.0);
    let worktree = design_bytes(8.0);
    let base = design_bytes(9.0);
    adoption_archive(&mut host, "lockarchive", &[("Box.sc", &saved, &worktree, Some(&base))]);
    ui::tickets::test_set_pending_archive_decisions(&mut host.app, "lockarchive");
    let tip = host.head();
    let context = host.context();
    let journal = adoption_journal(&host, "brokenlock", &worktree);
    std::fs::write(&journal, b"invalid journal").unwrap();
    host.send(json!({"type":"ticket_work_items_lock_recover","context":context})).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while ui::tickets::work_items_lock_busy(&host.app) {
        host.app.logic(&host.ctx);
        assert!(Instant::now() < deadline, "the lock worker did not finish");
        std::thread::yield_now();
    }
    let state = host.state();
    assert!(state["workItemsUnrecorded"]["error"].is_object(), "{state}");
    assert_eq!(std::fs::read(&journal).unwrap(), b"invalid journal");
    assert_eq!(std::fs::read(&host.design).unwrap(), worktree);
    assert_eq!(host.head(), tip);
    assert!(state["workItemsUnrecorded"]["restoreConfirm"].is_null(), "{state}");
    assert!(state["workItemsUnrecorded"]["discardConfirm"].is_null(), "{state}");
}

#[test]
fn a_read_scan_does_not_create_private_state() {
    let mut host = Host::new("scan-no-state");
    let before = private_entries(&host.root);
    assert!(!host.root.join(".git/intcad-work-items/recovery").is_dir(), "fixture starts without recovery state");
    host.change_design();
    std::fs::write(&host.design, solidcraft_engine::io::write_design(&host.app.session.doc)).unwrap();
    ui::tickets::tick(&mut host.app);
    assert_eq!(private_entries(&host.root), before, "a read scan created private state directories");
    assert!(!host.root.join(".git/intcad-work-items/recovery").is_dir());
}

#[test]
fn an_archive_read_failure_keeps_pending_decisions() {
    let mut host = Host::new("archive-read-error");
    let saved = design_bytes(7.0);
    let worktree = design_bytes(8.0);
    let base = design_bytes(9.0);
    adoption_archive(&mut host, "archivefailure", &[("Box.sc", &saved, &worktree, Some(&base))]);
    let context = host.context();
    ui::tickets::test_set_pending_archive_decisions(&mut host.app, "archivefailure");
    assert!(host.state()["workItemsUnrecorded"]["restoreConfirm"].is_array());
    assert_eq!(host.state()["workItemsUnrecorded"]["discardConfirm"]["action"], "archivefailure");
    let recovery = host.root.join(".git/intcad-work-items/recovery");
    std::fs::remove_dir_all(&recovery).unwrap();
    std::fs::write(&recovery, b"not a directory").unwrap();
    let before = private_entries(&host.root);
    host.send(json!({"type":"ticket_work_items_refresh","context":context})).unwrap();
    for _ in 0..3 { host.app.logic(&host.ctx); }
    let state = host.state();
    assert_eq!(state["workItemsUnrecorded"]["error"]["situation"], "unknown", "an archive read failure is a read: {state}");
    assert!(state["workItemsUnrecorded"]["restoreConfirm"].is_array(), "the restore decision was dropped: {state}");
    assert!(state["workItemsUnrecorded"]["discardConfirm"].is_object(), "the discard decision was dropped: {state}");
    assert_eq!(private_entries(&host.root), before, "the failed read created private state");
}

#[test]
fn switching_roots_is_not_a_new_project_open() {
    let mut host = Host::new("switch-roots");
    host.state();
    let (_root_b, _, _owner_b) = open_second_project(&mut host.app);
    ui::tickets::tick(&mut host.app);
    let journal = adoption_journal(&host, "switchjournal", &design_bytes(5.0));
    activate_root(&mut host.app, &host.root);
    for _ in 0..4 { host.app.logic(&host.ctx); }
    assert!(journal.exists(), "returning to A admitted another automatic recovery");
}
#[test]
fn a_failed_inspect_open_is_a_read_error_and_offers_no_recovery() {
    let mut host = Host::new("inspect-open-read");
    host.change_design();
    std::fs::write(&host.design, solidcraft_engine::io::write_design(&host.app.session.doc)).unwrap();
    ui::tickets::tick(&mut host.app);
    let context = host.context();
    assert!(!ui::tickets::work_items_unrecorded(&host.app).is_empty(), "the fixture has a saved change");
    let moved = break_git_root(&host.root);
    host.send(json!({"type":"ticket_work_items_record_inspect","context":context})).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while ui::tickets::work_items_inspect_busy(&host.app) {
        host.app.logic(&host.ctx);
        assert!(Instant::now() < deadline, "the failed Inspect worker did not finish");
        std::thread::yield_now();
    }
    let state = host.state();
    let error = &state["workItemsUnrecorded"]["error"];
    assert_eq!(error["situation"], "unknown", "an Inspect read never claims a partial write: {state}");
    assert_eq!(error["action"], "retry_read", "{state}");
    assert!(state["workItemsUnrecorded"]["inspect"].is_null(), "{state}");
    restore_git_root(&host.root, &moved);
}

#[test]
fn a_failed_banner_open_is_a_read_error_not_a_silent_empty_list() {
    let mut host = Host::new("banner-open-read");
    host.change_design();
    std::fs::write(&host.design, solidcraft_engine::io::write_design(&host.app.session.doc)).unwrap();
    let before = host.state();
    assert!(!before["workItemsUnrecorded"]["paths"].as_array().unwrap().is_empty(), "{before}");
    let moved = break_git_root(&host.root);
    ui::tickets::work_items_record_refreshed(&mut host.app);
    let state = host.state();
    let error = &state["workItemsUnrecorded"]["error"];
    assert_eq!(error["situation"], "unknown", "a failed banner open is a read failure: {state}");
    assert_eq!(error["action"], "retry_read", "{state}");
    assert!(state["workItemsUnrecorded"]["paths"].as_array().unwrap().is_empty(), "{state}");
    restore_git_root(&host.root, &moved);
}

#[test]
fn an_unreadable_journal_directory_is_a_read_error_not_a_journal() {
    let mut host = Host::new("journal-read-error");
    let git = intcad_project::work_items::Git::open(&host.root).unwrap();
    let journal = git.private("journal").unwrap();
    std::fs::remove_dir(&journal).unwrap();
    std::fs::write(&journal, b"not a directory").unwrap();
    ui::tickets::work_items_record_refreshed(&mut host.app);
    let state = host.state();
    let error = &state["workItemsUnrecorded"]["error"];
    assert_eq!(error["situation"], "unknown", "a journal read failure is a read error: {state}");
    assert_eq!(error["action"], "retry_read", "{state}");
    assert!(state["workItemsUnrecorded"]["lock"].is_null(), "{state}");
    assert_eq!(std::fs::read(&journal).unwrap(), b"not a directory", "recovery must not run on an unread journal");
}

#[test]
fn recovery_archive_restores_directly_when_current_matches_base() {
    let mut host = Host::new("archive-base");
    let saved = design_bytes(8.0);
    let base = design_bytes(9.0);
    adoption_archive(&mut host, "basetest", &[("Box.sc", &saved, &base, Some(&base))]);
    let context = host.context();
    host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"basetest"})).unwrap();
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
    let error = host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"rollbacktest","confirm":true})).unwrap_err();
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
    let error = host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"atomictest","confirm":true})).unwrap_err();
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
    let error = host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"oversizetest","confirm":true})).unwrap_err();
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
    host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"multiconfirm"})).unwrap();
    let state = host.state();
    let files = state["workItemsUnrecorded"]["restoreConfirm"].as_array().unwrap();
    assert_eq!(files.len(), 2, "{state}");
    let mut pins = serde_json::Map::new();
    for file in files {
        pins.insert(file["path"].as_str().unwrap().to_string(), file["currentSha256"].clone());
    }
    host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"multiconfirm","confirm":true,"currentSha256":pins})).unwrap();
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
    host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"confirmtest"})).unwrap();
    let state = host.state();
    assert_eq!(std::fs::read(host.root.join("Box.sc")).unwrap(), worktree, "nothing written before confirmation");
    let files = state["workItemsUnrecorded"]["restoreConfirm"].as_array().unwrap();
    assert!(!files.is_empty(), "{state}");
    let pins: serde_json::Map<String, serde_json::Value> = files.iter()
        .map(|file| (file["path"].as_str().unwrap().to_string(), file["currentSha256"].clone())).collect();
    let mut stale = pins.clone();
    stale.insert("Box.sc".into(), json!("0".repeat(64)));
    let error = host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"confirmtest","confirm":true,"currentSha256":stale})).unwrap_err();
    assert!(error.contains("the file changed since you looked; review it again"), "{error}");
    let mut missing = pins.clone();
    missing.remove("Box.sc");
    let error = host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"confirmtest","confirm":true,"currentSha256":missing})).unwrap_err();
    assert!(error.contains("the file changed since you looked; review it again"), "{error}");
    // A read-only retry keeps a pending decision; the confirmation is revalidated, not discarded.
    host.send(json!({"type":"ticket_work_items_refresh","context":context})).unwrap();
    let files = host.state()["workItemsUnrecorded"]["restoreConfirm"].as_array()
        .expect("a read retry keeps the pending confirmation").clone();
    let pins: serde_json::Map<String, serde_json::Value> = files.iter()
        .map(|file| (file["path"].as_str().unwrap().to_string(), file["currentSha256"].clone())).collect();
    host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"confirmtest","confirm":true,"currentSha256":pins})).unwrap();
    assert_eq!(std::fs::read(host.root.join("Box.sc")).unwrap(), saved);
}

#[test]
fn recovery_archive_restores_saved_bytes_and_records_them() {
    for inactive in [false, true] {
        assert_archive_restores_the_open_model(inactive);
    }
}

fn assert_archive_restores_the_open_model(inactive: bool) {
    let mut host = Host::new("archive-restore");
    let sibling = host.root.join("Sibling.sc");
    std::fs::copy(&host.design, &sibling).unwrap();
    host.git_text(&["add", "Sibling.sc"]);
    host.git_text(&["commit", "-qm", "Another open design"]);
    let mut saved = Session::default();
    saved.execute("solid.sphere", &json!({"diameter": 7})).unwrap();
    let saved = solidcraft_engine::io::write_design(&saved.doc);
    let mut worktree = Session::default();
    worktree.execute("solid.box", &json!({"length": 9, "width": 8, "height": 7})).unwrap();
    let worktree = solidcraft_engine::io::write_design(&worktree.doc);
    manual_adoption(&mut host, "restoretest", &saved, &worktree);
    assert_eq!(std::fs::read(&host.design).unwrap(), worktree);
    let design = host.design.to_string_lossy().into_owned();
    let sibling = sibling.to_string_lossy().into_owned();
    let matches_model = |session: &Session, bytes: &[u8]| {
        let expected = solidcraft_engine::io::read_design(bytes).unwrap();
        let mut actual = (*session.doc).clone();
        // Opening through the dialog uses the file name for the displayed design.
        actual.name.clone_from(&expected.name);
        solidcraft_engine::io::write_design(&actual) == solidcraft_engine::io::write_design(&expected)
    };
    let wait_for_open = |host: &mut Host, path: &str| {
        host.app.open_path_async(path);
        let deadline = Instant::now() + Duration::from_secs(20);
        while host.app.file_load.busy() {
            host.app.logic(&host.ctx);
            assert!(Instant::now() < deadline, "the dialog design did not open");
            std::thread::yield_now();
        }
        assert_eq!(host.app.session.path.as_deref(), Some(path));
    };
    wait_for_open(&mut host, &sibling);
    let index = ui::documents::open_sessions(&host.app).iter()
        .position(|session| session.path.as_deref() == Some(&design)).unwrap();
    ui::documents::close(&mut host.app, index, true);
    wait_for_open(&mut host, &design);
    assert!(matches_model(&host.app.session, &worktree), "the reopened design did not load the old model");
    let sibling_uid = ui::documents::open_sessions(&host.app).iter()
        .find(|session| session.path.as_deref() == Some(&sibling)).unwrap().uid;
    if inactive {
        let index = ui::documents::open_sessions(&host.app).iter()
            .position(|session| session.path.as_deref() == Some(&sibling)).unwrap();
        ui::documents::switch(&mut host.app, index);
        assert_eq!(host.app.session.uid, sibling_uid);
    }
    let context = host.context();
    host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"restoretest"})).unwrap();
    assert_eq!(std::fs::read(&host.design).unwrap(), worktree, "nothing written before confirmation");
    let files = host.state()["workItemsUnrecorded"]["restoreConfirm"].as_array().unwrap().clone();
    let pins: serde_json::Map<String, serde_json::Value> = files.iter()
        .map(|file| (file["path"].as_str().unwrap().to_string(), file["currentSha256"].clone())).collect();
    host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"restoretest","confirm":true,"currentSha256":pins})).unwrap();
    assert_eq!(std::fs::read(&host.design).unwrap(), saved, "the saved version is back");
    host.wait_record();
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ui::tickets::test_pending_reload_roots(&host.app).is_empty() || host.app.file_load.busy() {
        host.app.logic(&host.ctx);
        ui::tickets::tick(&mut host.app);
        assert!(Instant::now() < deadline, "archive reload did not settle (inactive={inactive}): \
            status={:?}, prompts={:?}, open={:?}, loads={:?}",
            host.app.status, ui::tickets::test_reload_queue(&host.app),
            ui::documents::open_sessions(&host.app).iter().map(|session| (&session.path, session.uid, session.is_dirty())).collect::<Vec<_>>(),
            host.app.file_load.busy_paths().collect::<Vec<_>>());
        std::thread::yield_now();
    }
    let restored = ui::documents::open_sessions(&host.app).into_iter()
        .find(|session| session.path.as_deref() == Some(&design)).unwrap();
    assert!(matches_model(restored, &saved), "the open design still shows the old model");
    assert!(ui::documents::open_sessions(&host.app).iter().any(|session| session.uid == sibling_uid),
        "restoring Box.sc replaced the unaffected sibling tab");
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
    host.send_archive(json!({"type":"ticket_work_items_recovery_keep","context":context,"action":"keeptest"})).unwrap();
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
    let error = host.send_archive(json!({"type":"ticket_work_items_recovery_restore","context":context,"action":"dirtytest"})).unwrap_err();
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
    host.send(json!({"type":"ticket_work_items_lock_recover","context":context})).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while ui::tickets::work_items_lock_busy(&host.app) {
        host.app.logic(&host.ctx);
        assert!(Instant::now() < deadline, "the lock recovery worker did not finish");
        std::thread::yield_now();
    }
    let state = host.state();
    let error = state["workItemsUnrecorded"]["error"]["details"].as_str().unwrap_or_default().to_string();
    assert!(error.contains("another writer") || error.contains("holds the project lock"), "{error}");
    assert!(marker.is_file(), "the Recover action never steals a live lock");

    holder.0.kill().unwrap();
    holder.0.wait().unwrap();
    // A read retry does not authorize retiring the dead writer's marker.
    host.send(json!({"type":"ticket_work_items_refresh","context":context})).unwrap();
    let state = host.state();
    assert!(state["workItemsUnrecorded"]["lock"].is_object(),
        "a refresh is not permission to retire a dead writer's marker: {state}");
    assert!(marker.is_file(), "the refreshed page keeps the interrupted marker");
    // The explicit Recover action is separately admitted and retires it.
    host.send(json!({"type":"ticket_work_items_lock_recover","context":context})).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while ui::tickets::work_items_lock_busy(&host.app) {
        host.app.logic(&host.ctx);
        assert!(Instant::now() < deadline, "the explicit lock recovery did not finish");
        std::thread::yield_now();
    }
    let state = host.state();
    assert!(state["workItemsUnrecorded"]["lock"].is_null(), "the explicit recovery left the lock notice: {state}");
    assert!(!marker.exists());
}

#[test]
fn lock_recovery_is_signed_in_and_has_no_assistant_or_control_route() {
    let mut signed_out = Host::signed_out("lock-out");
    let context = signed_out.context();
    let error = signed_out.send(json!({"type":"ticket_work_items_lock_recover","context":context})).unwrap_err();
    assert_eq!(error, "Sign in to make changes");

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
fn record_recovery_refusal_keeps_inspect_read_only_until_explicit_recovery() {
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
    assert!(matches!(status.view, ui::save_job::RecordStateView::Unverified { .. }), "{status:?}");
    let page = host.state();
    assert_eq!(page["workItemsRecord"]["status"], "unverified");
    assert_eq!(page["workItemsRecord"]["reason"]["action"], "recover");
    assert!(page["workItemsRecord"]["reason"]["next"].as_str().unwrap().contains("Recover"));
    assert_eq!(host.count(), base, "nothing is committed by the refused record");

    // Inspect is a read. Only the explicit Recover route may resolve the journal.
    host.send(json!({"type":"ticket_work_items_record_inspect","context":context})).unwrap();
    for _ in 0..2 { host.app.logic(&host.ctx); }
    assert!(journal_dir.join("recoverytest.json").exists(), "a read-only Inspect resolved the unfinished journal");
    host.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
    host.wait_recovery();
    assert!(!journal_dir.join("recoverytest.json").exists(), "the explicit recovery did not resolve the journal");
    assert_eq!(host.count(), base, "recovery never makes a second commit");
    host.send(json!({"type":"ticket_work_items_record_inspect","context":context})).unwrap();
    let state = host.state();
    assert_eq!(state["workItemsUnrecorded"]["paths"], json!([host.relative()]), "the saved bytes are offered now: {state}");
    assert_eq!(host.git_text(&["status", "--porcelain", "--untracked-files=no"]), "M Box.sc",
        "the saved bytes stay in the work tree");
}

#[test]
fn tickets_ipc_has_one_identity_action_and_it_needs_no_sign_in() {
    let global_owner = Temp::new("record-identity-ipc");
    let global = global_owner.join("gitconfig");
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
    let mut host = Host::with_identity("identity-action", false, true);
    let context = host.context();
    // The signed-in page can open the repository-local identity form.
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
fn window_work_save_unbound_agent_cannot_write_through_generic_commands() {
    use std::sync::{Arc, atomic::AtomicBool};
    use ui::control::{ControlRequest, Outcome};
    let mut host = Host::new("window-save-unbound");
    host.change_design();
    let bytes = std::fs::read(&host.design).unwrap();
    let head = host.head();
    let alternate = host.root.join("Other.sc");
    let save = json!({"command":"file.save","params":{}});
    for (method, payload) in [
        ("engine.execute", save.clone()),
        ("engine.batch", json!({"commands":[save.clone()]})),
        ("engine.script", json!({"commands":[save]})),
        ("engine.execute", json!({"command":"file.save_as","params":{"path":alternate}})),
    ] {
        let (req, _) = ControlRequest::trusted_gui(method, payload);
        let mut req = req.in_chat_turn(Arc::new(AtomicBool::new(true)));
        let Outcome::Done(reply) = ui::control::handle(&mut host.app, &host.ctx, &mut req) else {
            panic!("expected a save refusal")
        };
        assert_eq!(reply["ok"], false, "{method} bypassed Work Items recording: {reply}");
        assert_eq!(std::fs::read(&host.design).unwrap(), bytes);
        assert_eq!(host.head(), head);
        assert!(!alternate.exists());
    }
}

#[test]
fn window_work_save_protects_project_metadata_in_the_common_save_path() {
    let mut host = Host::new("window-save-metadata");
    let path = host.root.join(".intcad/Protected.sc");
    let result = host.app.run("file.save_as", json!({"path":path,"overwrite":true}));
    assert!(result.is_err(), "the common file-write path saved into project metadata");
    assert!(!path.exists());
}

#[test]
fn window_work_save_is_recorded() {
    let mut host = Host::new("window-save");
    let before = host.count();
    let (_, lease) = bind_window_save(&mut host);
    let admitted_actor = lease.actor().clone();
    let (request, reply) = window_save_request();
    ui::control::start_work_save(&mut host.app, request, lease);
    assert!(reply.try_recv().is_err(), "no completion before either worker finishes");
    ui::save_job::tick(&mut host.app, true);
    assert!(reply.try_recv().is_err(), "disk-only success is not completion");
    host.wait_record();
    assert_eq!(reply.try_recv().unwrap()["result"]["status"], "recorded");
    assert_eq!(host.count(), before + 1);
    assert_window_save_actor_and_bytes(&host, &admitted_actor);
}

#[test]
fn window_work_save_after_chat_close_requires_the_original_record_writer() {
    let mut host = Host::new("window-save-chat-close");
    let (binding, lease) = bind_window_save(&mut host);
    let before = host.head();
    let active = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let (request, reply) = window_save_request();
    let (checked, entered) = std::sync::mpsc::channel();
    let (release, wait) = std::sync::mpsc::channel();
    ui::save_job::test_after_save_writer_check(move || {
        checked.send(()).unwrap();
        wait.recv().unwrap();
    });
    ui::control::start_work_save(&mut host.app, request.in_chat_turn(active.clone()), lease);
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    active.store(false, std::sync::atomic::Ordering::Relaxed);
    ui::work_items_session::end(&mut host.app, &binding).unwrap();
    host.app.account.request(ui::account::Action::SignOut);
    host.set_account(Some("bob"));
    ui::save_job::clear_record_state(&mut host.app);
    release.send(()).unwrap();
    ui::save_job::tick(&mut host.app, true);
    host.wait_record();
    assert_eq!(reply.try_recv().unwrap()["result"]["status"], "savedNotRecorded");
    assert_eq!(host.head(), before);
    assert_ne!(host.show_bytes("HEAD:Box.sc"), std::fs::read(&host.design).unwrap());
}

#[test]
fn window_work_saved_not_recorded_on_worker_loss() {
    let mut host = Host::new("window-save-worker-lost");
    let before = host.head();
    let (_, lease) = bind_window_save(&mut host);
    let (request, reply) = window_save_request();
    ui::save_job::test_fail_record_spawn();
    ui::control::start_work_save(&mut host.app, request, lease);
    ui::save_job::tick(&mut host.app, true);
    host.wait_record();
    let actual = reply.try_recv().unwrap();
    assert_eq!(actual["ok"], false, "{actual}");
    assert_eq!(actual["result"]["status"], "savedNotRecorded", "{actual}");
    assert_eq!(host.head(), before);
    assert_ne!(host.show_bytes("HEAD:Box.sc"), std::fs::read(&host.design).unwrap());
    assert!(matches!(ui::save_job::record_status(&host.app).unwrap().view,
        ui::save_job::RecordStateView::NotRecorded { .. }));
    host.set_account(Some("bob"));
    assert!(ui::save_job::retry_record(&mut host.app).is_err());
    assert_eq!(host.head(), before);
}

#[test]
fn window_work_saved_not_recorded_when_the_capture_is_superseded() {
    let mut host = Host::new("window-save-superseded");
    let before = host.head();
    let (_, lease) = bind_window_save(&mut host);
    let (request, reply) = window_save_request();
    let (release, wait) = std::sync::mpsc::channel();
    ui::save_job::test_record_worker_hooks(move || wait.recv().unwrap(), || {});
    ui::control::start_work_save(&mut host.app, request, lease);
    ui::save_job::tick(&mut host.app, true);
    let replacement = design_bytes(13.0);
    std::fs::write(&host.design, &replacement).unwrap();
    release.send(()).unwrap();
    host.wait_record();
    let actual = reply.try_recv().unwrap();
    assert_eq!(actual["ok"], false);
    assert_eq!(actual["result"]["status"], "savedNotRecorded");
    assert_eq!(host.head(), before);
    assert_eq!(std::fs::read(&host.design).unwrap(), replacement);
}

fn bind_window_save(host: &mut Host) -> (ui::work_items_session::Binding, ui::work_items_session::WorkLease) {
    ui::tickets::set_host_agent(&mut host.app, Some("fixture-agent"));
    // The assistant saves only on the goal's own copy, never on the destination.
    host.git_text(&["update-ref", "refs/heads/task/g01", "HEAD"]);
    host.git_text(&["checkout", "-q", "task/g01"]);
    ui::work_items_session::dispatch::test_ready(&mut host.app);
    let binding = ui::work_items_session::bind(&mut host.app, "g01").unwrap();
    let lease = ui::work_items_session::admit(&mut host.app, &binding).unwrap();
    host.change_design();
    (binding, lease)
}

fn window_save_request() -> (ui::control::ControlRequest, std::sync::mpsc::Receiver<ui::control::ControlResponse>) {
    ui::control::ControlRequest::trusted_gui("engine.execute", json!({"command":"file.save","params":{}}))
}

fn assert_window_save_actor_and_bytes(host: &Host, admitted_actor: &Actor) {
    let recorded_actor = intcad_project::work_items::actor::actor_of_commit(&host.git_text(&["log", "-1", "--format=%B"])).unwrap();
    assert_eq!(&recorded_actor, admitted_actor);
    assert_eq!(host.commit_paths(&host.head()), vec!["Box.sc"]);
    assert_eq!(host.show_bytes("HEAD:Box.sc"), std::fs::read(&host.design).unwrap());
    let git = intcad_project::work_items::Git::open(&host.root).unwrap();
    assert!(git.blocking_status().unwrap().is_empty(), "the native backup is local-only");
    assert_eq!(host.git_text(&["status", "--porcelain"]), "?? Box.sc.bak");
    assert!(std::fs::read_dir(git.private("journal").unwrap()).unwrap().next().is_none(),
        "successful adoption retired its recovery journal");
    println!("Recorded design blob {} for {recorded_actor:?}; adoption journal retired", host.git_text(&["rev-parse", "HEAD:Box.sc"]));
}

#[test]
#[cfg(unix)]
fn window_work_save_export_checks_obj_material_destination() {
    assert_export_sidecar_destination("obj", "model.mesh", "model.mtl");
}

#[test]
#[cfg(unix)]
fn window_work_save_export_checks_urdf_mesh_destination() {
    assert_export_sidecar_destination("urdf", "my model.urdf", "my_model-base.stl");
}

#[cfg(unix)]
fn assert_export_sidecar_destination(format: &str, primary: &str, sidecar: &str) {
    let mut host = Host::new(format);
    if format == "obj" {
        let body = host.app.session.model.state().bodies[0].name.clone();
        host.app.run("appearance.assign", json!({"bodies":[body],"color":"#ff0000"})).unwrap();
    }
    let destination = host.root.join(primary);
    let link = host.root.join(sidecar);
    let params = json!({"path":destination,"format":format});
    for target in [".intcad/project.toml", ".git/new-sidecar"] {
        let before = std::fs::read(host.root.join(target)).ok();
        std::os::unix::fs::symlink(target, &link).unwrap();
        let error = host.app.run("file.export", params.clone()).unwrap_err();
        assert!(error.contains("holds the project's own records"), "{error}");
        assert!(std::fs::read(host.root.join(target)).ok() == before, "{format} wrote protected data");
        assert!(!destination.exists(), "the export wrote its primary file");
        std::fs::remove_file(&link).unwrap();
    }
    std::os::unix::fs::symlink("ordinary-output", &link).unwrap();
    std::fs::write(host.root.join("ordinary-output"), b"old sidecar").unwrap();
    host.app.run("file.export", params).unwrap();
    assert!(destination.is_file());
    assert_ne!(std::fs::read(host.root.join("ordinary-output")).unwrap(), b"old sidecar");
}

#[test]
#[cfg(unix)]
fn window_work_save_export_ignores_unrelated_urdf_link() {
    let mut host = Host::new("urdf-unrelated-link");
    std::os::unix::fs::symlink("untouched.stl", host.root.join("robot-other.stl")).unwrap();
    std::os::unix::fs::symlink(".git/unused-mesh", host.root.join("robot-unused.stl")).unwrap();
    host.app.run("file.export_urdf", json!({"path":host.root.join("robot.urdf")})).unwrap();
    assert!(host.root.join("robot-base.stl").is_file());
    assert!(!host.root.join("untouched.stl").exists());
    assert!(!host.root.join(".git/unused-mesh").exists());
}

#[test]
#[cfg(unix)]
fn window_work_save_export_ignores_mtl_when_no_material_is_written() {
    let mut host = Host::new("obj-no-material");
    std::os::unix::fs::symlink(".git/new-material", host.root.join("plain.mtl")).unwrap();
    host.app.run("file.export_obj", json!({"path":host.root.join("plain.obj")})).unwrap();
    assert!(host.root.join("plain.obj").is_file());
    assert!(!host.root.join(".git/new-material").exists());
}

#[test]
#[cfg(unix)]
fn window_work_save_export_reports_an_unresolvable_destination() {
    let mut host = Host::new("obj-loop");
    let body = host.app.session.model.state().bodies[0].name.clone();
    host.app.run("appearance.assign", json!({"bodies":[body],"color":"#ff0000"})).unwrap();
    std::os::unix::fs::symlink("loop.mtl", host.root.join("loop.mtl")).unwrap();
    let error = host.app.run("file.export_obj", json!({"path":host.root.join("loop.obj")})).unwrap_err();
    assert!(error.contains("Could not check the export destination"), "{error}");
    assert!(!host.root.join("loop.obj").exists());
}

#[test]
fn window_work_save_unbound_chat_refusal_says_to_save_in_the_window() {
    for (language, expected) in [
        ("en", "The assistant did not save this design. Save it in the window."),
        ("zh", "助手未保存此设计。请在窗口中保存。"),
    ] {
        let mut host = Host::new(language);
        host.app.preferences.language = language.into();
        host.change_design();
        let (reply, _turn) = ui::control::test_hold_chat_request(
            &mut host.app, "engine.execute", json!({"command":"file.save","params":{}}), false,
        );
        host.app.logic(&host.ctx);
        assert_eq!(reply.try_recv().unwrap()["error"], expected);
        assert_eq!(host.app.status.as_ref().unwrap().0, expected);
    }
}

#[test]
fn window_work_save_bridge_releases_known_engine_refusals() {
    use intcad_entitlement::{BillingResult, OperationStatus, OperationStore, RefusalCode, SettlementIntent};
    for read_only in [true, false] {
        let mut host = Host::new("window-save-engine-refused");
        let (_, lease) = bind_window_save(&mut host);
        host.app.session.read_only = read_only;
        if !read_only {
            host.app.session.disk = solidcraft_engine::io::design_lock::stamp(host.design.to_str().unwrap());
            std::fs::write(&host.design, design_bytes(7.0)).unwrap();
            assert!(host.app.session.disk_changed());
        }
        let bytes = std::fs::read(&host.design).unwrap();
        let before = host.head();
        let (authority, scope) = SaveBridgeAccount::install(&mut host);
        let (request, reply) = ui::control::test_forwarded_work_save(&scope);
        let operation = request.operation().unwrap().clone();
        let (checked, entered) = std::sync::mpsc::channel();
        let (resume, wait) = std::sync::mpsc::channel();
        ui::save_job::test_after_save_writer_check(move || { checked.send(()).unwrap(); wait.recv().unwrap(); });
        ui::control::start_work_save(&mut host.app, request, lease);
        pump_save_bridge(&mut host, entered, &reply);
        resume.send(()).unwrap();
        ui::save_job::tick(&mut host.app, true);
        let result = reply.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(std::fs::read(&host.design).unwrap(), bytes);
        assert_eq!(host.head(), before);
        assert_eq!(authority.store().settlement_intent(&operation).unwrap(),
            Some(SettlementIntent::Release(RefusalCode::UnsafeToStart)), "{result}");
        assert_eq!(authority.store().load(&operation).unwrap().unwrap().status, OperationStatus::Released);
        assert_eq!(*authority.finalized.lock().unwrap(), vec![BillingResult::FailedNoEffect]);
        assert_eq!(result["result"]["status"], "notSaved", "{result}");
        let message = result["error"].as_str().unwrap();
        assert!(message.contains(if read_only { "read-only" } else { "changed on disk" }), "{result}");
        assert!(!message.contains(host.design.to_str().unwrap()));
    }
}

#[test]
fn window_work_save_bridge_settles_once_after_the_record() {
    use intcad_entitlement::{BillingResult, OperationStatus, OperationStore};
    let mut host = Host::new("window-save-bridge");
    let (binding, lease) = bind_window_save(&mut host);
    let head = host.head();
    let (authority, scope) = SaveBridgeAccount::install(&mut host);
    let (request, reply) = ui::control::test_forwarded_work_save(&scope);
    let operation = request.operation().unwrap().clone();
    let active = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let (checked, entered) = std::sync::mpsc::channel();
    let (resume, wait) = std::sync::mpsc::channel();
    ui::save_job::test_after_save_writer_check(move || { checked.send(()).unwrap(); wait.recv().unwrap(); });
    ui::control::start_work_save(&mut host.app, request.in_chat_turn(active.clone()), lease);
    pump_save_bridge(&mut host, entered, &reply);
    active.store(false, std::sync::atomic::Ordering::Relaxed);
    ui::work_items_session::end(&mut host.app, &binding).unwrap();
    assert!(authority.finalized.lock().unwrap().is_empty());
    resume.send(()).unwrap();
    ui::save_job::tick(&mut host.app, true);
    assert!(authority.finalized.lock().unwrap().is_empty(), "disk success alone did not settle");
    host.wait_record();
    let result = reply.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(result["result"]["status"], "savedNotRecorded", "{result}");
    assert_eq!(*authority.finalized.lock().unwrap(), vec![BillingResult::Succeeded]);
    assert_eq!(authority.store().load(&operation).unwrap().unwrap().status, OperationStatus::Charged);
    assert_eq!(host.head(), head, "the cancelled turn recorded nothing");
}

#[test]
fn window_work_save_bridge_releases_only_under_its_original_account() {
    use intcad_entitlement::{OperationStore, RefusalCode, SettlementIntent};
    let mut host = Host::new("window-save-bridge-revoked");
    let before = host.head();
    let bytes = std::fs::read(&host.design).unwrap();
    let (_, lease) = bind_window_save(&mut host);
    let (authority, scope) = SaveBridgeAccount::install(&mut host);
    let (request, reply) = ui::control::test_forwarded_work_save(&scope);
    let operation = request.operation().unwrap().clone();
    let (waiting, entered) = std::sync::mpsc::channel();
    let (resume, wait) = std::sync::mpsc::channel();
    ui::save_job::test_before_save(move || { waiting.send(()).unwrap(); wait.recv().unwrap(); });
    ui::control::start_work_save(&mut host.app, request, lease);
    pump_save_bridge(&mut host, entered, &reply);
    host.app.account.request(ui::account::Action::SignOut);
    host.set_account(Some("bob"));
    authority.live.store(false, std::sync::atomic::Ordering::Release);
    let (new_authority, _) = SaveBridgeAccount::install_for(&mut host, "bob");
    resume.send(()).unwrap();
    ui::save_job::tick(&mut host.app, true);
    assert_eq!(reply.recv_timeout(Duration::from_secs(5)).unwrap()["ok"], false);
    assert_eq!(authority.store().settlement_intent(&operation).unwrap(),
        Some(SettlementIntent::Release(RefusalCode::UnsafeToStart)));
    assert!(new_authority.store().load(&operation).unwrap().is_none());
    assert!(authority.finalized.lock().unwrap().is_empty());
    assert!(new_authority.finalized.lock().unwrap().is_empty());
    assert_eq!(std::fs::read(&host.design).unwrap(), bytes);
    assert_eq!(host.head(), before);
}

fn pump_save_bridge(host: &mut Host, ready: std::sync::mpsc::Receiver<()>, reply: &std::sync::mpsc::Receiver<Value>) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        host.app.logic(&host.ctx);
        if ready.try_recv().is_ok() { return }
        if let Ok(reply) = reply.try_recv() { panic!("save answered before reaching the worker: {reply}") }
        assert!(Instant::now() < deadline, "the admitted bridge save did not reach the worker");
        std::thread::yield_now();
    }
}

pub(super) mod save_bridge_fixture {
    use super::*;
    use intcad_entitlement::*;
    use solidcraft_account_native::FileOperationStore;
    use std::sync::{Arc, Mutex, atomic::{AtomicBool, AtomicUsize, Ordering}};

    #[derive(Clone)]
    pub(crate) struct SaveBridgeAccount {
        root: PathBuf,
        scope: AuthenticatedHostScope,
        pub(super) live: Arc<AtomicBool>,
        pub(super) finalized: Arc<Mutex<Vec<BillingResult>>>,
        pub(super) begun: Arc<Mutex<Vec<OperationId>>>,
        pub(super) fail_finalize: Arc<AtomicBool>,
        /// The next `remaining` status reads fail with this refusal, for a transient gap or a
        /// revoked session test; exhausted or absent, status is the fixture's available snapshot.
        status_fail: Arc<Mutex<Option<(Refusal, usize)>>>,
        status_calls: Arc<AtomicUsize>,
    }

    impl SaveBridgeAccount {
        pub(super) fn install(host: &mut Host) -> (Self, AuthenticatedHostScope) {
            Self::install_for(host, "alice")
        }

        pub(super) fn install_for(host: &mut Host, name: &str) -> (Self, AuthenticatedHostScope) {
            Self::install_in(&mut host.app, &host.root, name)
        }

        pub(crate) fn install_in(app: &mut SolveApp, root: &std::path::Path, name: &str) -> (Self, AuthenticatedHostScope) {
            let scope = AuthenticatedHostScope::new(AccountId::new(name), InstallationId::new("fixture"), HostSessionBinding::new("save-session"));
            let authority = Self { root: root.join(".git").join(format!("test-billing-{name}")), scope: scope.clone(),
                live: Arc::new(AtomicBool::new(true)), finalized: Arc::default(), begun: Arc::default(), fail_finalize: Arc::default(),
                status_fail: Arc::default(), status_calls: Arc::default() };
            let mut budget = BudgetTable::unverified_default();
            budget.set_verified(Capability::Mcp, EntryCategory::GuiBridgeMcp, Duration::from_secs(30));
            app.install_budget(budget);
            app.install_commit_authority(scope.clone(), Box::new(authority.clone()), Box::new(Clock));
            (authority, scope)
        }

        pub(super) fn store(&self) -> FileOperationStore { FileOperationStore::open(&self.root).unwrap() }

        /// How many bridge operations the window started (`begin_covered_bridge`).
        pub(crate) fn began(&self) -> usize { self.begun.lock().unwrap().len() }

        /// Make the next `times` account status reads refuse with `refusal`.
        pub(crate) fn fail_status(&self, refusal: Refusal, times: usize) {
            *self.status_fail.lock().unwrap() = Some((refusal, times));
        }

        pub(crate) fn status_calls(&self) -> usize { self.status_calls.load(Ordering::SeqCst) }
    }

    struct Clock;
    impl MonotonicClock for Clock {
        fn now(&self) -> MonotonicInstant { MonotonicInstant::from_millis(0) }
        fn wall_now(&self) -> std::time::SystemTime { std::time::UNIX_EPOCH }
    }

    impl AccountService for SaveBridgeAccount {
        fn status(&self) -> Result<Availability, Refusal> {
            self.status_calls.fetch_add(1, Ordering::SeqCst);
            let mut failure = self.status_fail.lock().unwrap();
            if let Some((refusal, remaining)) = failure.as_mut()
                && *remaining > 0
            {
                *remaining -= 1;
                let refusal = refusal.clone();
                if *remaining == 0 {
                    *failure = None;
                }
                return Err(refusal);
            }
            Ok(Availability { online: true, version_supported: true, model_available: true, balance: 100, held: 0, reasons: Vec::new() })
        }
        fn authorize(&mut self, _: &AuthenticatedHostScope, _: Capability) -> Result<Grant, Refusal> { unreachable!() }
        fn begin(&mut self, _: &AuthenticatedHostScope, _: &OperationId, _: Capability, _: EntryCategory) -> Result<Admission, Refusal> { unreachable!() }
        fn begin_covered_bridge(&mut self, scope: &AuthenticatedHostScope, operation: &OperationId, _: Duration,
            _: Option<&ConservativeDeadline>) -> Result<Admission, Refusal> {
            assert_eq!(scope, &self.scope);
            self.begun.lock().unwrap().push(operation.clone());
            Ok(Admission::NewlyAdmitted { operation: operation.clone(),
                grant: Grant::from_server(GrantId::new("bridge-save"), Capability::Mcp, MonotonicInstant::from_millis(60_000)) })
        }
        fn operation(&self, scope: &AuthenticatedHostScope, operation: &OperationId) -> Result<OperationStatus, Refusal> {
            assert_eq!(scope, &self.scope);
            Ok(self.store().load(operation).unwrap().expect("the durable bridge row exists").status)
        }
        fn finalize(&mut self, scope: &AuthenticatedHostScope, _: &OperationId, result: BillingResult) -> Result<OperationStatus, Refusal> {
            assert_eq!(scope, &self.scope);
            assert!(self.live.load(Ordering::Acquire));
            self.finalized.lock().unwrap().push(result);
            if self.fail_finalize.load(Ordering::Acquire) {
                return Err(Refusal::new(intcad_entitlement::RefusalCode::AuthUnavailable, "test transport unavailable"));
            }
            Ok(match result {
                BillingResult::Succeeded | BillingResult::PartialRetained => OperationStatus::Charged,
                BillingResult::FailedNoEffect => OperationStatus::Released,
                other => panic!("unexpected settlement: {other:?}"),
            })
        }
        fn bridge_generation_matches(&self, scope: &AuthenticatedHostScope) -> bool {
            scope == &self.scope && self.live.load(Ordering::Acquire)
        }
        fn bridge_scope_check(&self, scope: &AuthenticatedHostScope) -> Option<BridgeScopeCheck> {
            if scope != &self.scope {
                return None;
            }
            let scope = self.scope.clone();
            let live = Arc::clone(&self.live);
            Some(Box::new(move || live.load(Ordering::Acquire).then(|| scope.clone())))
        }
        fn bridge_worker_account(&self) -> Option<Box<dyn AccountService + Send>> { Some(Box::new(self.clone())) }
        fn bridge_journal(&self) -> Option<BridgeJournal> {
            let root = self.root.clone();
            Some(Arc::new(move || FileOperationStore::open(&root).ok().map(|store| Box::new(store) as Box<dyn OperationStore>)))
        }
    }
}

use save_bridge_fixture::SaveBridgeAccount;

#[test]
fn window_work_tool_matrix() {
    use intcad_entitlement::{BillingResult, OperationStore, SettlementIntent};
    use ui::agent_chat::test_mcp::{Backend, Headless, Remote, Server};

    let mut host = Host::new("window-work-tool-matrix");
    let goal = inbox_goal(&host, "Tool matrix");
    ui::tickets::set_host_agent(&mut host.app, Some("fixture-agent"));
    ui::work_items_session::bind(&mut host.app, &goal).unwrap();
    let (billing, scope) = SaveBridgeAccount::install(&mut host);
    let rows = [
        ("list", true), ("inspect", true), ("history", true), ("gate", true), ("open_decisions", true),
        ("create", false), ("comment", false), ("edit", false), ("link_requirement", false),
        ("open_decision", false), ("check", false), ("integrate", false), ("integrate_publish", false),
        ("integrate_cancel", false), ("close_goal", false), ("deliver_goal", false), ("save", false),
        ("start_contribution", false),
    ];
    let offered: std::collections::BTreeMap<_, _> = rows.iter()
        .map(|(suffix, read)| (format!("work_item.{suffix}"), *read)).collect();
    let refs = host.git_text(&["show-ref"]);
    let mut generic_write_count = 0;
    // The generic desktop and MCP doors stay held even for names dedicated to the Assistant.
    for id in offered.keys().filter(|id| !offered[*id]).map(String::as_str)
        .chain(intcad_project::command::RECORD_COMMANDS.iter().filter_map(|(id, access)|
            (*access == intcad_project::command::RecordAccess::Write && !offered.contains_key(*id)).then_some(*id)))
        .chain(["work_item.unknown"])
    {
        for (method, params) in [
            ("engine.execute", json!({"command":id,"params":{}})),
            ("engine.batch", json!({"commands":[{"id":id,"params":{}}]})),
        ] {
            let (reply, _turn) = ui::control::test_hold_chat_request(&mut host.app, method, params.clone(), false);
            host.app.logic(&host.ctx);
            assert_eq!(reply.try_recv().unwrap()["errorDetails"]["code"], "UNSUPPORTED_CAPABILITY", "{method}: {id}");
            let mut headless = Headless::default();
            let mut remote = Remote::new("127.0.0.1:0", None);
            for backend in [&mut headless as &mut dyn Backend, &mut remote] {
                assert!(backend.call(method, params.clone()).unwrap_err().contains("ticket writes are not available"), "{method}: {id}");
            }
            generic_write_count += usize::from(host.git_text(&["show-ref"]) != refs);
        }
    }
    assert_eq!(generic_write_count, 0);

    let list = json!({"jsonrpc":"2.0","id":1,"method":"tools/list"});
    let work_tools = |reply: Value| -> std::collections::BTreeMap<String, bool> {
        reply["result"]["tools"].as_array().unwrap().iter().filter_map(|tool| {
            let name = tool["name"].as_str()?;
            name.starts_with("work_item.").then(|| (name.into(), tool["annotations"]["readOnlyHint"].as_bool().unwrap()))
        }).collect()
    };
    assert!(work_tools(Server::new(Box::new(Headless::default())).handle(list.clone()).unwrap()).is_empty());
    // The session lists once, when the chat opens, before any goal is handed over. A bridge with
    // host provenance offers the Work Items tools then; readiness is judged on each call.
    let bound_not_ready = ui::agent_chat::test_in_app_tool_request(&mut host.app, scope.clone(), false, list.clone());
    assert_eq!(work_tools(bound_not_ready.recv_timeout(Duration::from_secs(5)).unwrap()), offered);
    let refused = ui::agent_chat::test_in_app_tool_request(&mut host.app, scope.clone(), false, json!({
        "jsonrpc":"2.0","id":2,"method":"tools/call",
        "params":{"name":"work_item.comment","arguments":{"id":goal,"text":"No human controls yet"}}
    }));
    let refused = settle_matrix_tool(&mut host, refused, None);
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE",
        "a call before the window is ready is the plain refusal: {refused}");
    let ready = ui::agent_chat::test_in_app_tool_request(&mut host.app, scope.clone(), true, list);
    assert_eq!(work_tools(ready.recv_timeout(Duration::from_secs(5)).unwrap()), offered);

    let call = |id: &str, args: Value| {
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":id,"arguments":args}})
    };
    for id in intcad_project::command::RECORD_COMMANDS.iter().map(|(id, _)| *id)
        .filter(|id| id.starts_with("work_item.") && !offered.contains_key(*id))
        .chain(["work_item.commit", "work_item.waive", "work_item.unknown"])
    {
        let reply = ui::agent_chat::test_in_app_tool_request(&mut host.app, scope.clone(), true, call(id, json!({})));
        assert_eq!(reply.recv_timeout(Duration::from_secs(5)).unwrap()["error"]["code"], -32602, "{id}");
    }

    let mut signed_out = Host::signed_out("tool-matrix-signed-out");
    host.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    for (suffix, read) in rows {
        let id = format!("work_item.{suffix}");
        let refused = ui::agent_chat::test_in_app_tool_request(&mut signed_out.app, scope.clone(), true, call(&id, json!({})));
        let refusal = settle_matrix_tool(&mut signed_out, refused, None);
        assert_eq!(refusal["result"]["structuredContent"]["errorDetails"]["code"], "AUTH_REQUIRED", "{id}: {refusal}");

        // The window decoder refuses account, checkout and ref selectors before admission.
        for field in ["project", "account", "copy", "source", "destination"] {
            let request = ui::agent_chat::test_in_app_tool_request(
                &mut host.app, scope.clone(), true, call(&id, json!({(field):"elsewhere"})),
            );
            let approval = (!read).then_some(true);
            let result = settle_matrix_tool(&mut host, request, approval);
            assert_eq!(result["result"]["isError"], true, "{id} {field}: {result}");
            assert_eq!(result["result"]["structuredContent"]["errorDetails"]["code"], "INVALID_REQUEST", "{id} {field}: {result}");
        }
    }
    assert_eq!(host.git_text(&["show-ref"]), refs);
    assert!(billing.begun.lock().unwrap().is_empty());

    let comment = call("work_item.comment", json!({"id":goal,"text":"Paid and approved once"}));
    let declined = ui::agent_chat::test_in_app_tool_request(&mut host.app, scope.clone(), true, comment.clone());
    assert_eq!(
        settle_matrix_tool(&mut host, declined, Some(false))["result"]["structuredContent"]["errorDetails"]["code"],
        "APPROVAL_REQUIRED"
    );
    assert!(billing.begun.lock().unwrap().is_empty());
    let paid = ui::agent_chat::test_in_app_tool_request(&mut host.app, scope.clone(), true, comment);
    let result = settle_matrix_tool(&mut host, paid, Some(true));
    assert_eq!(result["result"]["structuredContent"]["ok"], true, "{result}");
    let operations = billing.begun.lock().unwrap();
    assert_eq!(operations.len(), 1);
    assert_eq!(*billing.finalized.lock().unwrap(), [BillingResult::Succeeded]);
    assert_eq!(billing.store().settlement_intent(&operations[0]).unwrap(), Some(SettlementIntent::Commit(BillingResult::Succeeded)));
    drop(operations);
    let events = WorkItems::open(&host.root).unwrap().events(&goal).unwrap();
    assert_eq!(events.iter().filter(|event| serde_json::to_string(event).unwrap().contains("Paid and approved once")).count(), 1);

    // Call every advertised read with its normal arguments through the same lane.
    for (suffix, _) in rows.into_iter().filter(|(_, read)| *read) {
        let args = if suffix == "inspect" { json!({"id":goal}) } else { json!({}) };
        let id = format!("work_item.{suffix}");
        let request = ui::agent_chat::test_in_app_tool_request(&mut host.app, scope.clone(), true, call(&id, args));
        let result = settle_matrix_tool(&mut host, request, None);
        assert_eq!(result["result"]["structuredContent"]["ok"], true, "{id}: {result}");
    }

    let operations = billing.begun.lock().unwrap();
    assert_eq!(operations.len(), 6);
    assert_eq!(operations.iter().map(|op| op.as_str()).collect::<std::collections::BTreeSet<_>>().len(), 6);
    assert_eq!(*billing.finalized.lock().unwrap(), [BillingResult::Succeeded; 6]);
    for operation in operations.iter() {
        assert_eq!(billing.store().settlement_intent(operation).unwrap(), Some(SettlementIntent::Commit(BillingResult::Succeeded)));
    }
}

fn settle_matrix_tool(host: &mut Host, reply: std::sync::mpsc::Receiver<Value>, approval: Option<bool>) -> Value {
    settle_bridge_tool(&mut host.app, &host.ctx, reply, approval)
}

#[test]
fn a_bridge_without_provenance_lists_no_work_items_tools() {
    let mut host = Host::new("unprovenanced-tools");
    let goal = inbox_goal(&host, "No provenance");
    ui::work_items_session::bind(&mut host.app, &goal).unwrap();
    // Even a ready window offers nothing to a lane that cannot prove the desktop account.
    let listed = ui::agent_chat::test_in_app_tool_request_without_provenance(&mut host.app, true, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/list"
    }));
    let listed = listed.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(listed["result"]["tools"].as_array().unwrap().iter()
        .all(|tool| !tool["name"].as_str().unwrap_or_default().starts_with("work_item.")),
        "a lane with no host provenance gets no Work Items tools: {listed}");
}

/// Held while a test's process-wide "after window write" hook is armed and not yet taken, and by
/// tests that start many window workers while they start one, so those workers cannot take a
/// hook that another test armed for its own worker.
static WINDOW_WRITE_HOOK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(super) fn hold_window_write_hook() -> std::sync::MutexGuard<'static, ()> {
    WINDOW_WRITE_HOOK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(super) fn settle_bridge_tool(
    app: &mut SolveApp, ctx: &egui::Context, reply: std::sync::mpsc::Receiver<Value>, approval: Option<bool>,
) -> Value {
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut approved = false;
    loop {
        if let Some(id) = ui::agent_chat::test_pump_in_app_tools(app) {
            assert!(!approved, "repeated approval");
            let allow = approval.expect("unexpected approval");
            assert!(matches!(reply.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)));
            ui::agent_chat::approve(app, id, allow);
            approved = true;
        }
        app.logic(ctx);
        if let Ok(result) = reply.try_recv() {
            assert_eq!(approved, approval.is_some(), "{result}");
            return result;
        }
        assert!(Instant::now() < deadline, "the Assistant tool did not answer");
        std::thread::yield_now();
    }
}

#[test]
fn window_work_refuses_malformed_tool_arguments_before_billing() {
    let mut host = Host::new("malformed-work-tool");
    let goal = inbox_goal(&host, "Malformed request");
    ui::tickets::set_host_agent(&mut host.app, Some("fixture-agent"));
    ui::work_items_session::bind(&mut host.app, &goal).unwrap();
    let (billing, scope) = SaveBridgeAccount::install(&mut host);
    let before = host.git_text(&["show-ref"]);
    let reply = ui::agent_chat::test_in_app_tool_request(&mut host.app, scope, true, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":"work_item.comment","arguments":{"id":goal,"text":"Invalid action","action":9}}
    }));
    let reply = settle_matrix_tool(&mut host, reply, Some(true));
    assert_eq!(reply["result"]["structuredContent"]["errorDetails"]["code"], "INVALID_REQUEST", "{reply}");
    assert!(billing.begun.lock().unwrap().is_empty());
    assert_eq!(host.git_text(&["show-ref"]), before);
}

/// One Assistant `work_item.create` through the in-app bridge, approved by the person.
fn bridge_create(host: &mut Host, scope: &intcad_entitlement::AuthenticatedHostScope, arguments: Value) -> Value {
    let reply = ui::agent_chat::test_in_app_tool_request(&mut host.app, scope.clone(), true, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create","arguments":arguments}
    }));
    settle_matrix_tool(host, reply, Some(true))
}

#[test]
fn window_work_create_accepts_a_parent_link_to_the_bound_goal() {
    use intcad_entitlement::BillingResult;
    let mut host = Host::new("create-own-parent");
    let goal = inbox_goal(&host, "Bound goal");
    ui::tickets::set_host_agent(&mut host.app, Some("fixture-agent"));
    ui::work_items_session::bind(&mut host.app, &goal).unwrap();
    let (billing, scope) = SaveBridgeAccount::install(&mut host);
    let refs = |host: &Host| host.git_text(&["show-ref"]).lines().count();
    let before = refs(&host);

    let plain = bridge_create(&mut host, &scope, json!({"kind":"ticket","title":"No link"}));
    let named = bridge_create(&mut host, &scope, json!({"kind":"ticket","title":"Names its goal",
        "links":[{"rel":"parent","id":goal}]}));
    for reply in [&plain, &named] {
        let result = &reply["result"]["structuredContent"];
        assert_eq!(result["ok"], true, "{reply}");
        assert_eq!(result["item"]["links"], json!([{"rel":"parent","id":goal}]),
            "the ticket has exactly the one parent the window supplies: {reply}");
    }
    assert_eq!(refs(&host), before + 2, "each create recorded one ticket");
    let named_id = named["result"]["structuredContent"]["item"]["id"].as_str().unwrap();
    let recorded = WorkItems::open(&host.root).unwrap().load(named_id).unwrap().item.unwrap();
    assert_eq!(recorded.links.iter().map(|link| (link.rel.as_str(), link.id.as_str())).collect::<Vec<_>>(),
        [("parent", goal.as_str())]);
    assert_eq!(*billing.finalized.lock().unwrap(), [BillingResult::Succeeded; 2]);
}

#[test]
fn window_work_create_the_project_cannot_use_is_an_invalid_request_that_was_not_performed() {
    let mut host = Host::new("create-invalid");
    let goal = inbox_goal(&host, "Bound goal");
    let other = inbox_goal(&host, "Another goal");
    ui::tickets::set_host_agent(&mut host.app, Some("fixture-agent"));
    ui::work_items_session::bind(&mut host.app, &goal).unwrap();
    let (billing, scope) = SaveBridgeAccount::install(&mut host);
    let before = host.git_text(&["show-ref"]);
    let unverified = "The result could not be verified. Check Part Tickets before trying again.";
    for (arguments, words) in [
        // The window supplies the goal; the Assistant cannot file its work under another one.
        (json!({"kind":"ticket","title":"Elsewhere","links":[{"rel":"parent","id":other}]}),
            "New work items here always go under the goal you are working on. Leave out the link that names a goal and try again."),
        (json!({"kind":"ticket","title":"Both","links":[{"rel":"parent","id":goal},{"rel":"parent","id":other}]}),
            "New work items here always go under the goal you are working on. Leave out the link that names a goal and try again."),
        // A member that belongs to another kind is rejected before the project is opened too.
        (json!({"kind":"ticket","title":"Wrong member","decision":{"alternatives":[]}}),
            "This action could not use the information it was given."),
        (json!({"kind":"ticket","title":"Half a link","links":[{"rel":"parent"}]}),
            "This action could not use the information it was given."),
    ] {
        let reply = bridge_create(&mut host, &scope, arguments.clone());
        let refusal = &reply["result"]["structuredContent"];
        assert_eq!(reply["result"]["isError"], true, "{arguments}: {reply}");
        assert_eq!(refusal["errorDetails"]["code"], "INVALID_REQUEST", "{arguments}: {reply}");
        assert_ne!(refusal["error"], unverified, "{arguments}: nothing was attempted, so nothing is unverified");
        assert_eq!(refusal["error"], words, "{arguments}: {reply}");
        assert_eq!(refusal["errorDetails"]["message"], words, "{arguments}: {reply}");
        assert_eq!(host.git_text(&["show-ref"]), before, "{arguments}: the refused create wrote nothing");
        // Not performed: no operation was opened, so none is left unsettled or charged.
        assert!(billing.begun.lock().unwrap().is_empty(), "{arguments}: an operation was billed");
        assert!(billing.finalized.lock().unwrap().is_empty(), "{arguments}: an operation was settled");
    }
}

/// One Assistant Work Items write through the in-app bridge, approved by the person.
fn bridge_write(host: &mut Host, scope: &intcad_entitlement::AuthenticatedHostScope, name: &str, arguments: Value) -> Value {
    let reply = ui::agent_chat::test_in_app_tool_request(&mut host.app, scope.clone(), true, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":arguments}
    }));
    settle_matrix_tool(host, reply, Some(true))
}

#[test]
fn window_work_write_the_project_rejects_for_its_shape_is_an_invalid_request_that_was_not_performed() {
    let mut host = Host::new("write-invalid-shape");
    let goal = inbox_goal(&host, "Bound goal");
    ui::tickets::set_host_agent(&mut host.app, Some("fixture-agent"));
    ui::work_items_session::bind(&mut host.app, &goal).unwrap();
    let (billing, scope) = SaveBridgeAccount::install(&mut host);
    let before = host.git_text(&["show-ref"]);
    let unverified = "The result could not be verified. Check Part Tickets before trying again.";
    let either = "A check takes either the result you report with its inputs, or the project files and requirements it covers, not both. Nothing was recorded.";
    let invalid = "This action could not use the information it was given.";
    let inputs = json!({"paths":[],"requirements":[],"selection":"whole_design","method":"measure","version":"1","units":"mm3"});
    for (name, arguments, words) in [
        // The real run: reported inputs together with requirements, and no files.
        ("work_item.check", json!({"item":goal,"result":"pass","inputs":inputs,"requirements":["limit"]}), either),
        ("work_item.check", json!({"item":goal,"result":"pass","inputs":inputs,"paths":["Box.sc"]}), either),
        ("work_item.check", json!({"item":goal,"result":"pass"}), invalid),
        ("work_item.check", json!({"item":goal,"result":"pass","paths":[]}), invalid),
        ("work_item.check", json!({"item":goal,"result":"pass","inputs":{"paths":"Box.sc"}}), invalid),
        // Another write whose own shape the project rejects before it opens the project.
        ("work_item.open_decision", json!({"title":"Choose","resolves":[goal],"alternatives":[{"id":"only-an-id"}]}), invalid),
    ] {
        let reply = bridge_write(&mut host, &scope, name, arguments.clone());
        let refusal = &reply["result"]["structuredContent"];
        assert_eq!(reply["result"]["isError"], true, "{name} {arguments}: {reply}");
        assert_eq!(refusal["errorDetails"]["code"], "INVALID_REQUEST", "{name} {arguments}: {reply}");
        assert_ne!(refusal["error"], unverified, "{name} {arguments}: nothing was attempted, so nothing is unverified");
        assert_eq!(refusal["error"], words, "{name} {arguments}: {reply}");
        assert_eq!(refusal["errorDetails"]["message"], words, "{name} {arguments}: {reply}");
        assert_eq!(host.git_text(&["show-ref"]), before, "{name} {arguments}: the refused write moved nothing");
        // Not performed: no operation was opened, so none is left unsettled, unknown or charged.
        assert!(billing.begun.lock().unwrap().is_empty(), "{name} {arguments}: an operation was billed");
        assert!(billing.finalized.lock().unwrap().is_empty(), "{name} {arguments}: an operation was settled");
    }
    // A well-formed report is still recorded and billed once.
    let reply = bridge_write(&mut host, &scope, "work_item.check", json!({"item":goal,"result":"pass","inputs":inputs}));
    assert_eq!(reply["result"]["structuredContent"]["ok"], true, "{reply}");
    assert_ne!(host.git_text(&["show-ref"]), before, "the well-formed report was recorded");
    assert_eq!(*billing.finalized.lock().unwrap(), [intcad_entitlement::BillingResult::Succeeded]);
}

#[test]
fn window_work_end_to_end_paid_save_and_record_failure() {
    use intcad_entitlement::{BillingResult, OperationStore, SettlementIntent};
    for fails in [false, true] {
        let mut host = Host::new("work-journey-save");
        let before = host.head();
        let (_, lease) = bind_window_save(&mut host);
        let (billing, scope) = SaveBridgeAccount::install(&mut host);
        if fails {
            ui::save_job::test_fail_record_spawn();
        }
        let reply = ui::agent_chat::test_in_app_tool_request(&mut host.app, scope, true, json!({
            "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.save","arguments":{}}
        }));
        let result = settle_matrix_tool(&mut host, reply, Some(true));
        let status = &result["result"]["structuredContent"]["result"]["status"];
        assert_eq!(status, if fails { "savedNotRecorded" } else { "recorded" }, "{result}");
        let ops = billing.begun.lock().unwrap();
        assert_eq!(ops.len(), 1);
        assert_eq!(*billing.finalized.lock().unwrap(), [BillingResult::Succeeded]);
        assert_eq!(billing.store().settlement_intent(&ops[0]).unwrap(), Some(SettlementIntent::Commit(BillingResult::Succeeded)));
        if fails {
            assert_eq!(host.head(), before);
            assert!(matches!(ui::save_job::record_status(&host.app).unwrap().view,
                ui::save_job::RecordStateView::NotRecorded { .. }));
        } else {
            assert_window_save_actor_and_bytes(&host, lease.actor());
        }
    }
}

#[test]
fn window_work_names_the_action_and_approval_is_once_only() {
    let mut host = Host::new("work-tool-approval");
    let goal = inbox_goal(&host, "Approval");
    ui::tickets::set_host_agent(&mut host.app, Some("fixture-agent"));
    ui::work_items_session::bind(&mut host.app, &goal).unwrap();
    let (_, scope) = SaveBridgeAccount::install(&mut host);
    ui::agent_chat::agents::remember(&mut host.app.preferences, "", "work_item.comment");
    for n in 1..=2 {
        let reply = ui::agent_chat::test_in_app_tool_request(&mut host.app, scope.clone(), true, json!({
            "jsonrpc":"2.0","id":n,"method":"tools/call",
            "params":{"name":"work_item.comment","arguments":{"id":goal,"text":format!("Comment {n}")}}
        }));
        let deadline = Instant::now() + Duration::from_secs(15);
        let approval = loop {
            if let Some(id) = ui::agent_chat::test_pump_in_app_tools(&mut host.app) { break id; }
            assert!(matches!(reply.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)));
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        };
        let state: Value = serde_json::from_str(&ui::agent_chat::web::state(&mut host.app)).unwrap();
        let card = state["items"].as_array().unwrap().iter().find(|item| item["kind"] == "approval" && item["id"] == approval).unwrap();
        assert_eq!(card["allowAlways"], false, "{card}");
        assert!(card["title"].as_str().unwrap().to_lowercase().contains("comment"), "{card}");
        ui::agent_chat::approve_always(&mut host.app, approval);
        assert_eq!(settle_matrix_tool(&mut host, reply, None)["result"]["structuredContent"]["ok"], true);
    }
}

#[test]
fn window_work_recovers_once_after_a_transient_account_status() {
    let mut host = Host::new("work-transient-status");
    let goal = inbox_goal(&host, "Recovered once");
    ui::tickets::set_host_agent(&mut host.app, Some("fixture-agent"));
    ui::work_items_session::bind(&mut host.app, &goal).unwrap();
    let (billing, scope) = SaveBridgeAccount::install(&mut host);
    billing.fail_status(Refusal::new(intcad_entitlement::RefusalCode::AuthUnavailable, "the account is briefly unavailable"), 1);
    let reply = ui::agent_chat::test_in_app_tool_request(&mut host.app, scope, true, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":"work_item.comment","arguments":{"id":goal,"text":"After the short gap"}}
    }));
    let reply = settle_matrix_tool(&mut host, reply, Some(true));
    assert_eq!(reply["result"]["structuredContent"]["ok"], true, "{reply}");
    assert!(billing.status_calls() >= 2, "the transient status was not checked again");
    assert_eq!(billing.began(), 1, "the write was admitted once");
    assert_eq!(*billing.finalized.lock().unwrap(), [intcad_entitlement::BillingResult::Succeeded]);
    let events = WorkItems::open(&host.root).unwrap().events(&goal).unwrap();
    assert_eq!(events.iter().filter(|event| event.text.as_deref() == Some("After the short gap")).count(), 1,
        "a recovered action wrote more than once");
}

#[test]
fn window_work_refuses_a_revoked_account_status_without_retry_or_write() {
    let mut host = Host::new("work-revoked-status");
    let goal = inbox_goal(&host, "Revoked session");
    ui::tickets::set_host_agent(&mut host.app, Some("fixture-agent"));
    ui::work_items_session::bind(&mut host.app, &goal).unwrap();
    let (billing, scope) = SaveBridgeAccount::install(&mut host);
    billing.fail_status(Refusal::new(intcad_entitlement::RefusalCode::AuthRequired, "the account session is no longer current"), 100);
    let reply = ui::agent_chat::test_in_app_tool_request(&mut host.app, scope, true, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":"work_item.comment","arguments":{"id":goal,"text":"Must not run"}}
    }));
    let reply = settle_matrix_tool(&mut host, reply, Some(true));
    let result = &reply["result"]["structuredContent"];
    assert_eq!(result["ok"], false, "{reply}");
    assert_eq!(result["errorDetails"]["code"], "AuthRequired", "{reply}");
    assert_eq!(result["errorDetails"]["retry"], "never", "{reply}");
    assert_eq!(billing.status_calls(), 1, "a revoked account status was retried");
    assert_eq!(billing.began(), 0, "a revoked account admitted a write");
    let events = WorkItems::open(&host.root).unwrap().events(&goal).unwrap();
    assert!(!events.iter().any(|event| event.text.as_deref() == Some("Must not run")));
}

#[test]
fn window_work_fails_closed_when_the_account_status_stays_unavailable() {
    let mut host = Host::new("work-unavailable-status");
    let goal = inbox_goal(&host, "Unavailable account");
    ui::tickets::set_host_agent(&mut host.app, Some("fixture-agent"));
    ui::work_items_session::bind(&mut host.app, &goal).unwrap();
    let (billing, scope) = SaveBridgeAccount::install(&mut host);
    billing.fail_status(Refusal::new(intcad_entitlement::RefusalCode::AuthUnavailable, "the account is unavailable"), 100);
    let reply = ui::agent_chat::test_in_app_tool_request(&mut host.app, scope, true, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":"work_item.comment","arguments":{"id":goal,"text":"Must not run"}}
    }));
    let started = Instant::now();
    let reply = settle_matrix_tool(&mut host, reply, Some(true));
    let result = &reply["result"]["structuredContent"];
    assert_eq!(result["ok"], false, "{reply}");
    assert_eq!(result["errorDetails"]["code"], "AuthUnavailable", "{reply}");
    assert_eq!(result["errorDetails"]["retry"], "never", "{reply}");
    assert_eq!(result["error"], "the current account status is unavailable", "{reply}");
    assert!(billing.status_calls() >= 2 && billing.status_calls() <= 6, "the status retry was unbounded: {}", billing.status_calls());
    assert!(started.elapsed() < Duration::from_secs(8), "the Assistant action waited too long to fail closed");
    assert_eq!(billing.began(), 0, "an unavailable account admitted a write");
    let events = WorkItems::open(&host.root).unwrap().events(&goal).unwrap();
    assert!(!events.iter().any(|event| event.text.as_deref() == Some("Must not run")));
}

#[test]
fn window_work_retains_the_recorded_reply_when_bridge_settlement_fails() {
    use intcad_entitlement::{BillingResult, OperationStore, SettlementIntent};
    let mut host = Host::new("bridge-settlement-failure");
    let goal = inbox_goal(&host, "Keep the outcome");
    ui::tickets::set_host_agent(&mut host.app, Some("fixture-agent"));
    ui::work_items_session::bind(&mut host.app, &goal).unwrap();
    let (billing, scope) = SaveBridgeAccount::install(&mut host);
    billing.fail_finalize.store(true, std::sync::atomic::Ordering::Release);
    let request = ui::agent_chat::test_in_app_tool_request(&mut host.app, scope, true, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":"work_item.comment","arguments":{"id":goal,"text":"Already recorded"}}
    }));
    let reply = settle_matrix_tool(&mut host, request, Some(true));
    let result = &reply["result"]["structuredContent"];
    assert_eq!(result["ok"], true, "{reply}");
    assert_eq!(result["settlement"]["state"], "pending_recovery", "{reply}");
    assert_eq!(result["settlement"]["retry"], "original-operation-only", "{reply}");
    let operations = billing.begun.lock().unwrap();
    assert_eq!(operations.len(), 1);
    assert_eq!(billing.store().settlement_intent(&operations[0]).unwrap(), Some(SettlementIntent::Commit(BillingResult::Succeeded)));
    assert_eq!(WorkItems::open(&host.root).unwrap().events(&goal).unwrap().iter().filter(|event| event.text.as_deref() == Some("Already recorded")).count(), 1);
}

#[test]
fn window_work_confirmed_write_holds_save_and_quit_through_bridge_admission() {
    let mut host = Host::new("confirmed-work-bridge");
    let goal = inbox_goal(&host, "Confirmed work");
    ui::tickets::set_host_agent(&mut host.app, Some("fixture-agent"));
    ui::work_items_session::bind(&mut host.app, &goal).unwrap();
    let (_, scope) = SaveBridgeAccount::install(&mut host);
    let request = ui::agent_chat::test_in_app_tool_request(&mut host.app, scope, true, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":"work_item.comment","arguments":{"id":goal,"text":"Finish this before Quit"}}
    }));
    let deadline = Instant::now() + Duration::from_secs(15);
    let approval = loop {
        if let Some(id) = ui::agent_chat::test_pump_in_app_tools(&mut host.app) { break id; }
        assert!(Instant::now() < deadline, "approval did not arrive");
        std::thread::yield_now();
    };
    assert!(!ui::tickets::test_save_blocked(&host.app, "file.save", &json!({})));
    ui::agent_chat::approve(&mut host.app, approval, true);
    // No owner frame has consumed the receipt, so the confirmation itself is the hold.
    assert!(ui::tickets::test_save_blocked(&host.app, "file.save", &json!({})));
    host.app.services.pick_save = Some(Box::new(|_, _| Box::pin(std::future::pending())));
    host.app.start("file.save_as");
    assert!(!host.app.file_picker_busy(), "Save As opened its picker during confirmation");
    ui::documents::request_quit(&mut host.app);
    assert!(!host.app.quit_requested, "Quit dropped the confirmed write");
    let reply = settle_matrix_tool(&mut host, request, None);
    assert_eq!(reply["result"]["structuredContent"]["ok"], true, "{reply}");
    while !host.app.quit_requested {
        host.app.logic(&host.ctx);
        assert!(Instant::now() < deadline, "Quit did not resume after settlement");
        std::thread::yield_now();
    }
    let events = WorkItems::open(&host.root).unwrap().events(&goal).unwrap();
    assert_eq!(events.iter().filter(|event| event.text.as_deref() == Some("Finish this before Quit")).count(), 1);
}

#[test]
fn window_work_inbox_shared_revision() {
    let mut host = Host::new("shared-inbox");
    let (goal, requirements, decision) = inbox_records(&host);
    ui::work_items_session::bind(&mut host.app, &goal).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        ui::tickets::poll_background(&mut host.app, &host.ctx);
        let sidebar: Value = serde_json::from_str(&ui::tickets::page_state(&mut host.app)).unwrap();
        let chat: Value = serde_json::from_str(&ui::agent_chat::web::state(&mut host.app)).unwrap();
        let (sidebar, chat) = (&sidebar["workItemsInbox"], &chat["workItemsInbox"]);
        assert!(sidebar.is_object() && chat.is_object(), "the two pages have no shared goal inbox");
        if let Some(requests) = sidebar["requests"].as_array().filter(|requests| requests.len() >= 3) {
            assert_eq!(chat["requests"], sidebar["requests"]);
            assert_eq!(chat["generation"], sidebar["generation"]);
            for id in requirements.iter().chain([&decision]) {
                assert!(requests.iter().any(|request| request["item"] == *id && request["seen"].is_string()));
            }
            assert_eq!(sidebar["humanControlsReady"], true);
            return;
        }
        assert!(Instant::now() < deadline, "the inbox did not load: {sidebar}");
        std::thread::yield_now();
    }
}

#[test]
fn window_work_requires_human() {
    use ui::control::ControlRequest;
    let mut host = Host::new("human-inbox");
    let (goal, requirements, decision) = inbox_records(&host);
    let before = host.git_text(&["for-each-ref", "refs/heads"]);
    let action = json!({"type":"ticket_work_items_human_response","item":requirements[0],"goal":goal});
    assert!(host.send(action.clone()).is_err(), "Tickets wire message invoked the native response");
    assert!(ui::agent_chat::web::act(&mut host.app, &host.ctx, &action.to_string()).is_err(), "Assistant wire message invoked the native response");
    let store = WorkItems::open(&host.root).unwrap();
    let seen = store.load(&decision).unwrap().tip;
    for (command, params) in [
        ("work_item.confirm_requirement", json!({"id":requirements[0],"seen":store.load(&requirements[0]).unwrap().tip})),
        ("work_item.choose_decision", json!({"id":decision,"seen":seen,"alternative":"one","reason":"reviewed"})),
        ("work_item.set_delivery_target", json!({"goal":goal,"seen":store.load(&goal).unwrap().tip,"target":"refs/heads/main"})),
    ] {
        let (request, reply) = ControlRequest::trusted_gui("engine.execute", json!({"command":command,"params":params}));
        ui::agent_chat::test_preview_hand_over(&mut host.app, request);
        let reply = reply.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(reply["errorDetails"]["code"], "UNSUPPORTED_CAPABILITY", "{reply}");
        assert_eq!(reply["errorDetails"]["details"]["capability"], command, "{reply}");
    }
    assert_eq!(host.git_text(&["for-each-ref", "refs/heads"]), before);

    host.set_account(None);
    let state: Value = serde_json::from_str(&ui::tickets::page_state(&mut host.app)).unwrap();
    assert_eq!(state["workItemsInbox"]["readOnly"], true, "signed-out windows need a read-only inbox");
}

fn inbox_records(host: &Host) -> (String, Vec<String>, String) {
    use intcad_project::work_items::format::Link;
    let store = WorkItems::open(&host.root).unwrap();
    let person = Actor::human("alice").unwrap();
    let requirements: Vec<String> = ["Opening width", "Fastener access"].into_iter().map(|title| {
        store.create_as(&person, CreateDraft { kind: "requirement".into(), title: title.into(),
            extra: serde_json::from_value(json!({"state":"pending"})).unwrap(), ..Default::default() }).unwrap().item.id
    }).collect();
    let goal = store.create_as(&person, CreateDraft { kind: "goal".into(), title: "Fit the cover".into(),
        links: requirements.iter().map(|id| Link { rel: "requires".into(), id: id.clone(), extra: Default::default() }).collect(),
        ..Default::default() }).unwrap().item.id;
    let decision = store.open_decision(&person, "Choose a handle", "", &[goal.clone()],
        serde_json::from_value(json!([{"id":"one","title":"Straight","note":"A straight handle"}])).unwrap(),
    ).unwrap().item.id;
    (goal, requirements, decision)
}

fn inbox_snapshot(host: &mut Host, ready: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        ui::tickets::poll_background(&mut host.app, &host.ctx);
        let sidebar: Value = serde_json::from_str(&ui::tickets::page_state(&mut host.app)).unwrap();
        let inbox = &sidebar["workItemsInbox"];
        if ready(inbox) {
            let chat: Value = serde_json::from_str(&ui::agent_chat::web::state(&mut host.app)).unwrap();
            assert_eq!(chat["workItemsInbox"], *inbox);
            return inbox.clone();
        }
        assert!(Instant::now() < deadline, "inbox did not settle: {inbox}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn inbox_goal(host: &Host, title: &str) -> String {
    WorkItems::open(&host.root).unwrap()
        .create_as(&Actor::human("alice").unwrap(), CreateDraft {
            kind: "goal".into(), title: title.into(), ..Default::default()
        }).unwrap().item.id
}

#[test]
fn window_work_inbox_budget_12_and_50() {
    let mut spawns = Vec::new();
    for size in [12, 50] {
        let mut host = Host::new(&format!("inbox-budget-{size}"));
        for index in 0..size {
            inbox_goal(&host, &format!("Goal {index}"));
        }
        let inbox = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true);
        assert_eq!(inbox["goals"].as_array().unwrap().len(), size, "{inbox}");
        assert_eq!(inbox["unknown"], false);
        spawns.push((size, inbox["testSpawnCount"].as_u64()));
    }
    eprintln!("Measured inbox Git spawns: {spawns:?}");
    assert!(spawns.iter().all(|(_, count)| count.is_some_and(|count| count <= 250)), "{spawns:?}");
}

#[test]
fn window_work_inbox_budget_retains_read_goals() {
    use std::{io::Write, process::{Command, Stdio}};
    let mut host = Host::new("inbox-budget-limit");
    let goal = inbox_goal(&host, "Still readable");
    let first = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true);
    assert_eq!(first["goals"][0]["goal"], goal);
    let main = host.git_text(&["rev-parse", "main"]);
    let mut bulk = Command::new("git").args(["update-ref", "--stdin"])
        .current_dir(&host.root).stdin(Stdio::piped()).spawn().unwrap();
    {
        let mut input = bulk.stdin.take().unwrap();
        for index in 0..1100 {
            writeln!(input, "create refs/heads/task/zz-budget-{index:04} {main}").unwrap();
        }
    }
    assert!(bulk.wait().unwrap().success());
    let limited = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true && inbox["unknown"] == true);
    assert_eq!(limited["goals"][0]["goal"], goal, "{limited}");
    assert_eq!(limited["goals"][0]["satisfied"], false);
    assert_eq!(limited["readLimited"], true);
}

#[test]
fn window_work_inbox_budget_retries_timeout_without_ref_change() {
    use ui::tickets::work_items_inbox::{HumanAction, HumanResponse, ResponseError, apply_human, test_final_probe_timeout};

    let mut host = Host::new("inbox-retry-timeout");
    let (goal, requirements, _) = inbox_records(&host);
    let item = &requirements[0];
    let before = host.git_text(&["for-each-ref"]);
    inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true);
    test_final_probe_timeout(&mut host.app, &host.ctx);
    let limited = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true);
    assert_eq!(limited["readLimited"], true);
    let response = |inbox: &Value| {
        let request = inbox["requests"].as_array().unwrap().iter().find(|row| row["item"] == *item).unwrap();
        HumanResponse {
            generation: inbox["generation"].as_u64().unwrap(), item: item.clone(), goal: goal.clone(),
            seen: request["seen"].as_str().unwrap().to_owned(), action: HumanAction::Confirm,
        }
    };
    assert_eq!(apply_human(&mut host.app, response(&limited)), Err(ResponseError::Unavailable));
    let recovered = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true && inbox["readLimited"] == false);
    assert_eq!(host.git_text(&["for-each-ref"]), before);
    apply_human(&mut host.app, response(&recovered)).unwrap();
    let confirmed = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true && inbox["lastResponse"]["item"] == *item);
    assert!(confirmed["lastResponse"]["error"].is_null(), "{confirmed}");
}

#[test]
fn window_work_inbox_retries_transient_destination_history_error() {
    use ui::tickets::work_items_inbox::{HumanAction, HumanResponse, ResponseError, apply_human, test_fail_next_inbox_git_read};

    let mut host = Host::new("inbox-retry-history");
    let (ready_goal, _, ready_decision) = inbox_records(&host);
    let (affected_goal, requirements, _) = inbox_records(&host);
    let affected_item = &requirements[0];
    let store = WorkItems::open(&host.root).unwrap();
    let base = host.git_text(&["rev-parse", "main"]);
    let tip = host.git_text(&["commit-tree", &store.git().commit_tree(&base).unwrap(), "-p", &base, "-m", "Separate destination"]);
    host.git_text(&["branch", "other-destination", &tip]);
    let seen = store.load(&affected_goal).unwrap().tip;
    store.set_delivery_target(&Actor::human("alice").unwrap(), &affected_goal, &seen, "refs/heads/other-destination").unwrap();
    let refs = host.git_text(&["for-each-ref"]);

    test_fail_next_inbox_git_read(&mut host.app, &tip);
    let incomplete = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true);
    let response = |inbox: &Value, goal: &str, item: &str, action| {
        let row = inbox["requests"].as_array().unwrap().iter().find(|row| row["item"] == item && row["goal"] == goal).unwrap();
        HumanResponse {
            generation: inbox["generation"].as_u64().unwrap(), item: item.into(), goal: goal.into(),
            seen: row["seen"].as_str().unwrap().into(), action,
        }
    };
    let confirm = |inbox: &Value| response(inbox, &affected_goal, affected_item, HumanAction::Confirm);
    assert_eq!(apply_human(&mut host.app, confirm(&incomplete)), Err(ResponseError::Unavailable));
    // An absent alternative is checked only after admitting the complete goal's request.
    // This proves it reaches response validation without a write that could force a refresh.
    assert_eq!(apply_human(&mut host.app, response(&incomplete, &ready_goal, &ready_decision, HumanAction::Choose {
        alternative: "absent".into(), reason: "Review fixture".into(), waive: None,
    })), Err(ResponseError::Changed));
    let affected = incomplete["goals"].as_array().unwrap().iter().find(|goal| goal["goal"] == affected_goal).unwrap();
    assert_eq!(affected["unknown"], true);
    assert_eq!(incomplete["readLimited"], false);
    assert!(incomplete["readNotice"].as_str().is_some_and(|notice| notice.contains("Could not read everything")), "{incomplete}");

    let recovered = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true && inbox["readNotice"].is_null());
    assert_eq!(host.git_text(&["for-each-ref"]), refs);
    apply_human(&mut host.app, confirm(&recovered)).unwrap();
    let confirmed = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true && inbox["lastResponse"]["item"] == *affected_item);
    assert!(confirmed["lastResponse"]["error"].is_null(), "{confirmed}");
}

#[test]
fn window_work_inbox_budget_only_blocks_the_incomplete_goal() {
    use std::{io::Write, process::{Command, Stdio}};
    use ui::tickets::work_items_inbox::{HumanAction, HumanResponse, ResponseError, apply_human};

    let mut host = Host::new("inbox-unrelated-history");
    let (ready_goal, ready_requirements, _) = inbox_records(&host);
    let (limited_goal, limited_requirements, _) = inbox_records(&host);
    let mut import = Command::new("git").args(["fast-import", "--quiet"])
        .current_dir(&host.root).stdin(Stdio::piped()).spawn().unwrap();
    {
        let mut input = import.stdin.take().unwrap();
        for _ in 0..2049 {
            writeln!(input, "commit refs/heads/long-history\ncommitter Fixture <fixture@example.invalid> 1735689600 +0000\ndata 1\nx").unwrap();
        }
    }
    assert!(import.wait().unwrap().success());
    let store = WorkItems::open(&host.root).unwrap();
    let actor = Actor::human("alice").unwrap();
    let seen = store.load(&limited_goal).unwrap().tip;
    store.set_delivery_target(&actor, &limited_goal, &seen, "refs/heads/long-history").unwrap();
    let snapshot = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true);
    assert_eq!(snapshot["readLimited"], true);
    let response = |goal: &str, item: &str| {
        let row = snapshot["requests"].as_array().unwrap().iter()
            .find(|row| row["item"] == item && row["goal"] == goal).unwrap();
        HumanResponse {
            generation: snapshot["generation"].as_u64().unwrap(), item: item.into(), goal: goal.into(),
            seen: row["seen"].as_str().unwrap().into(), action: HumanAction::Confirm,
        }
    };
    let blocked = response(&limited_goal, &limited_requirements[0]);
    let blocked_tip = blocked.seen.clone();
    assert_eq!(apply_human(&mut host.app, blocked), Err(ResponseError::Unavailable));
    assert_eq!(store.load(&limited_requirements[0]).unwrap().tip, blocked_tip);
    let ready = response(&ready_goal, &ready_requirements[0]);
    let ready_tip = ready.seen.clone();
    apply_human(&mut host.app, ready).expect("unrelated destination history must not disable a complete request");
    let completed = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true && inbox["lastResponse"]["item"] == ready_requirements[0]);
    assert!(completed["lastResponse"]["error"].is_null(), "{completed}");
    assert_ne!(store.load(&ready_requirements[0]).unwrap().tip, ready_tip);
}

#[test]
fn window_work_inbox_refresh_hides_old_success() {
    let mut host = Host::new("inbox-refresh");
    let goal = inbox_goal(&host, "Previously satisfied");
    let first = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true);
    assert_eq!(first["goals"][0]["satisfied"], true);
    WorkItems::open(&host.root).unwrap().open_decision(
        &Actor::human("alice").unwrap(), "New blocker", "", &[goal],
        serde_json::from_value(json!([{"id":"one","title":"Review","note":""}])).unwrap(),
    ).unwrap();
    std::thread::sleep(Duration::from_millis(2100));
    let refreshing = inbox_snapshot(&mut host, |_| true);
    assert_ne!(refreshing["goals"][0]["satisfied"], true, "both views still show stale success: {refreshing}");
    assert_eq!(refreshing["unknown"], true);
}

#[test]
fn window_work_inbox_records_outcome_after_redirect() {
    use intcad_project::work_items::{integrate::Integration, panel, deliver};
    let mut host = Host::new("inbox-outcome");
    let goal = inbox_goal(&host, "Recorded outcome");
    let store = WorkItems::open(&host.root).unwrap();
    let actor = Actor::human("alice").unwrap();
    let main = host.git_text(&["rev-parse", "main"]);
    host.git_text(&["branch", "next"]);
    let mut integration = Integration::start(&host.root, &WorkItems::task_ref_for(&goal), "refs/heads/main").unwrap();
    let closing = integration.finish_review(Some(&goal), &actor, "Review goal").unwrap();
    drop(integration);
    panel::close_goal(&host.root, &actor, &goal, &closing.review).unwrap();
    // Acceptance reviews the closed goal's exact tip: freeze the review after the closure.
    let mut integration = Integration::start(&host.root, &WorkItems::task_ref_for(&goal), "refs/heads/main").unwrap();
    let review = integration.finish_review(Some(&goal), &actor, "Accept the goal").unwrap();
    drop(integration);
    let closed = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true);
    let seen = store.load(&goal).unwrap().tip;
    // The fixture delivers through the person's acceptance route, with the exact stored review.
    let delivery = deliver::accept_and_deliver_goal(
        &host.root, &actor, &goal, &review.review, &main, &[],
    )
    .unwrap();
    assert_eq!(host.git_text(&["rev-parse", "main"]), delivery.commit);
    let receipts = deliver::history(&host.root, &goal, "refs/heads/main", &delivery.commit).unwrap();
    assert_eq!(receipts.receipts.len(), 1, "raw receipt: {}", host.git_text(&["show", &format!("{}:{}", delivery.commit, delivery.receipt)]));
    store.set_delivery_target(&actor, &goal, &seen, "refs/heads/next").unwrap();
    let redirected = inbox_snapshot(&mut host, |inbox| inbox["goals"][0]["target"]["name"] == "next");
    assert_eq!(closed["goals"][0]["outcome"]["kind"], "closed", "{closed}");
    assert_eq!(redirected["goals"][0]["outcome"]["kind"], "delivered", "{redirected}");
    assert_eq!(redirected["goals"][0]["outcome"]["actor"], "alice");
    assert_eq!(redirected["goals"][0]["outcome"]["destination"], "main");
    deliver::revert(&host.root, &Actor::human("bob").unwrap(), "refs/heads/main", &delivery.commit, Some(1)).unwrap();
    let undo = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true && inbox["generation"] != redirected["generation"]);
    assert_eq!(undo["goals"][0]["outcome"]["kind"], "undone", "{undo}");
    assert_eq!(undo["goals"][0]["outcome"]["actor"], "bob");
    ui::tickets::work_items_inbox::test_final_probe_timeout(&mut host.app, &host.ctx);
    let incomplete = host.state();
    assert!(incomplete["workItemsInbox"]["goals"][0]["outcome"].is_null(), "{incomplete}");
}

#[test]
fn window_work_inbox_orders_same_second_delivery_undo_and_delivery() {
    use intcad_project::work_items::deliver;
    let mut host = Host::new("inbox-outcome-order");
    let goal = inbox_goal(&host, "Deliver twice");
    let store = WorkItems::open(&host.root).unwrap();
    let git = store.git();
    let base = host.git_text(&["rev-parse", "main"]);
    let base_tree = git.commit_tree(&base).unwrap();
    let source = store.load(&goal).unwrap().tip;
    let first = timed_inbox_delivery(git, &goal, "main", &base, &source, "first", "alice");
    let undo = timed_inbox_commit(git, &base_tree, &[&first], &format!("Undo first\n\nWork-Items-Reverts: {first}\nWork-Items-Actor: bob"));
    let revised_source = timed_inbox_commit(git, &git.commit_tree(&source).unwrap(), &[&source], "New revision");
    let final_delivery = timed_inbox_delivery(git, &goal, "main", &undo, &revised_source, "second", "carol");
    host.git_text(&["update-ref", "refs/heads/main", &first, &base]);
    let delivered = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true);
    assert_eq!(delivered["goals"][0]["outcome"]["actor"], "alice");
    host.git_text(&["update-ref", "refs/heads/main", &undo, &first]);
    let undone = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true && inbox["generation"] != delivered["generation"]);
    assert_eq!(undone["goals"][0]["outcome"]["kind"], "undone");
    host.git_text(&["update-ref", "refs/heads/main", &final_delivery, &undo]);
    let history = deliver::history(&host.root, &goal, "refs/heads/main", &final_delivery).unwrap();
    assert_eq!(history.receipts.len(), 2);
    assert!(history.receipts[0].undone);
    let final_state = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true && inbox["generation"] != undone["generation"]);
    assert_eq!(final_state["goals"][0]["outcome"]["at"], undone["goals"][0]["outcome"]["at"]);
    assert_eq!(final_state["goals"][0]["outcome"]["kind"], "delivered", "{final_state}");
    assert_eq!(final_state["goals"][0]["outcome"]["actor"], "carol");
}

fn timed_inbox_commit(git: &intcad_project::work_items::Git, tree: &str, parents: &[&str], message: &str) -> String {
    let mut command = std::process::Command::new("git");
    command.current_dir(git.root()).args(["commit-tree", tree, "-m", message])
        .env("GIT_AUTHOR_DATE", "2025-01-01T00:00:00Z")
        .env("GIT_COMMITTER_DATE", "2025-01-01T00:00:00Z");
    for parent in parents { command.args(["-p", parent]); }
    let output = command.output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn timed_inbox_delivery(
    git: &intcad_project::work_items::Git, goal: &str, branch: &str, parent: &str, source: &str, id: &str, actor: &str,
) -> String {
    use intcad_project::work_items::format::{self, Event, Item};
    let tree = git.commit_tree(source).unwrap();
    let mut receipt = Event::new("delivery", actor.into(), None);
    receipt.extra = serde_json::from_value(json!({
        "target":parent,"target_ref":format!("refs/heads/{branch}"),"item":goal,"source":source,"candidate":tree,
    })).unwrap();
    let path = Item::event_path(goal, id);
    let delivered_tree = git.tree_from(Some(&tree), &[(path, Some(format::event_bytes(&receipt).unwrap()))]).unwrap();
    timed_inbox_commit(git, &delivered_tree, &[parent, source], "Verified delivery fixture")
}

#[test]
fn window_work_inbox_prefers_current_destination_in_same_second_redirect() {
    for (old, current) in [("aaa", "zzz"), ("zzz", "aaa")] {
        let mut host = Host::new("inbox-redirect-tie");
        let goal = inbox_goal(&host, "Redirect");
        let store = WorkItems::open(&host.root).unwrap();
        let person = Actor::human("alice").unwrap();
        let git = store.git();
        let base = host.git_text(&["rev-parse", "main"]);
        let tree = git.commit_tree(&base).unwrap();
        host.git_text(&["branch", old]);
        host.git_text(&["branch", current]);
        let seen = store.load(&goal).unwrap().tip;
        let source = store.set_delivery_target(&person, &goal, &seen, &format!("refs/heads/{old}")).unwrap().commit;
        let first = timed_inbox_delivery(git, &goal, old, &base, &source, "first", "alice");
        let undo = timed_inbox_commit(git, &tree, &[&first], &format!("Undo\n\nWork-Items-Reverts: {first}\nWork-Items-Actor: bob"));
        host.git_text(&["update-ref", &format!("refs/heads/{old}"), &undo]);
        let old_snapshot = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true);
        assert_eq!(old_snapshot["goals"][0]["outcome"]["kind"], "undone");

        let redirected = store.set_delivery_target(&person, &goal, &source, &format!("refs/heads/{current}")).unwrap().commit;
        let delivered = timed_inbox_delivery(git, &goal, current, &base, &redirected, "second", "carol");
        host.git_text(&["update-ref", &format!("refs/heads/{current}"), &delivered]);
        let inbox = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true && inbox["goals"][0]["target"]["name"] == current);
        assert_eq!(inbox["goals"][0]["outcome"]["at"], old_snapshot["goals"][0]["outcome"]["at"]);
        assert_eq!(inbox["goals"][0]["outcome"]["kind"], "delivered", "{old} → {current}: {inbox}");
        assert_eq!(inbox["goals"][0]["outcome"]["destination"], current);
    }
}

#[test]
fn window_work_inbox_scopes_reviewed_waiver_and_refuses_moved_choice() {
    use intcad_project::work_items::{integrate::Integration, kinds};
    use ui::tickets::work_items_inbox::{HumanAction, HumanResponse, apply_human};

    let mut host = Host::new("inbox-reviewed-waiver");
    let (goal, requirements, _) = inbox_records(&host);
    let store = WorkItems::open(&host.root).unwrap();
    let actor = Actor::human("alice").unwrap();
    let requirement = &requirements[0];
    store.confirm_requirement(&actor, requirement, &store.load(requirement).unwrap().tip).unwrap();
    std::fs::write(host.root.join("notes.txt"), "part of the reviewed destination").unwrap();
    host.git_text(&["commit", "-qam", "change reviewed tree"]);
    let main = host.git_text(&["rev-parse", "main"]);
    let mut integration = Integration::start(&host.root, &WorkItems::task_ref_for(&goal), "refs/heads/main").unwrap();
    let review = integration.finish_review(Some(&goal), &actor, "Review goal").unwrap();
    drop(integration);
    let decision = store.open_decision(&actor, "Waive a requirement", "", &[goal.clone(), requirement.clone()], vec![
        kinds::Alternative {
            id: "reviewed".into(), title: "Reviewed result".into(),
            candidate: Some(review.commit.clone()), review: Some(review.review.clone()), note: String::new(),
        },
    ]).unwrap().item.id;
    let respond = |inbox: &Value| HumanResponse {
        generation: inbox["generation"].as_u64().unwrap(), item: decision.clone(), goal: goal.clone(),
        seen: store.load(&decision).unwrap().tip,
        action: HumanAction::Choose {
            alternative: "reviewed".into(), reason: "Accept this result only".into(),
            waive: Some(kinds::Waiver { candidate_tree: review.tree.clone(), requirements: vec![requirement.clone()] }),
        },
    };
    let first = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true);
    host.git_text(&["commit", "--allow-empty", "-qm", "move destination after review"]);
    let changed = host.git_text(&["rev-parse", "main"]);
    let before = store.load(&decision).unwrap().tip;
    apply_human(&mut host.app, respond(&first)).unwrap();
    let moved = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true && inbox["lastResponse"]["error"] == "changed");
    assert_eq!(store.load(&decision).unwrap().tip, before);
    host.git_text(&["update-ref", "refs/heads/main", &main, &changed]);
    let ready = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true && inbox["generation"] != moved["generation"]);
    apply_human(&mut host.app, respond(&ready)).unwrap();
    let chosen = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true && inbox["lastResponse"]["item"] == decision && inbox["lastResponse"]["error"].is_null());
    let goal = &chosen["goals"][0];
    assert_eq!(goal["reviewedWaivers"][0]["candidateTree"], review.tree, "{goal}");
    assert_eq!(goal["reviewedWaivers"][0]["review"], review.review);
    assert_eq!(goal["reviewedWaivers"][0]["requirements"][0], *requirement);
    assert_ne!(goal["requirements"][0]["verdict"], "waived");
    assert_eq!(goal["satisfied"], false);
}

#[test]
fn window_work_inbox_retries_transient_waiver_evidence_error() {
    check_inbox_waiver_evidence(false);
}

#[test]
fn window_work_inbox_budget_refuses_unchecked_waiver_history() {
    check_inbox_waiver_evidence(true);
}

fn check_inbox_waiver_evidence(exceed_cap: bool) {
    use intcad_project::work_items::{integrate::Integration, kinds};
    use ui::tickets::work_items_inbox::{HumanAction, HumanResponse, ResponseError, apply_human, test_fail_next_inbox_git_read};

    let mut host = Host::new("inbox-retry-waiver");
    let (ready_goal, _, ready_decision) = inbox_records(&host);
    let (affected_goal, requirements, _) = inbox_records(&host);
    let [waived, pending] = &requirements[..] else { panic!("expected two requirements") };
    let store = WorkItems::open(&host.root).unwrap();
    let person = Actor::human("alice").unwrap();
    store.confirm_requirement(&person, waived, &store.load(waived).unwrap().tip).unwrap();
    let mut integration = Integration::start(&host.root, &WorkItems::task_ref_for(&affected_goal), "refs/heads/main").unwrap();
    let review = integration.finish_review(Some(&affected_goal), &person, "Review waiver").unwrap();
    drop(integration);
    let decision = store.open_decision(&person, "Waive a requirement", "", &[affected_goal.clone(), waived.clone()], vec![
        kinds::Alternative {
            id: "reviewed".into(), title: "Reviewed result".into(), candidate: Some(review.commit),
            review: Some(review.review), note: String::new(),
        },
    ]).unwrap();
    store.choose_decision(&person, &decision.item.id, &decision.commit, "reviewed", "This result is acceptable",
        Some(kinds::Waiver { candidate_tree: review.tree, requirements: vec![waived.clone()] }),
    ).unwrap();
    if exceed_cap {
        use std::{io::Write, process::{Command, Stdio}};
        use intcad_project::work_items::format::Item;
        let reference = WorkItems::task_ref_for(&decision.item.id);
        let tip = store.load(&decision.item.id).unwrap().tip;
        let path = Item::path(&decision.item.id);
        let original = store.git().blob(&tip, &path).unwrap().unwrap();
        let mut changed: Value = serde_json::from_slice(&original).unwrap();
        changed["title"] = "Alternate historical wording".into();
        let blobs = [store.git().write_blob(&original).unwrap(), store.git().write_blob(&serde_json::to_vec(&changed).unwrap()).unwrap()];
        let mut import = Command::new("git").args(["fast-import", "--quiet"])
            .current_dir(&host.root).stdin(Stdio::piped()).spawn().unwrap();
        {
            let mut input = import.stdin.take().unwrap();
            for index in 0..1025 {
                writeln!(input, "commit {reference}\ncommitter Fixture <fixture@example.invalid> 1735689600 +0000\ndata 1\nx").unwrap();
                if index == 0 {
                    writeln!(input, "from {tip}").unwrap();
                }
                writeln!(input, "M 100644 {} {path}\n", blobs[(index + 1) % 2]).unwrap();
            }
        }
        assert!(import.wait().unwrap().success());
    }
    let refs = host.git_text(&["for-each-ref"]);

    // The waiver's provenance walk is the first use of this option in the inbox worker.
    if !exceed_cap {
        test_fail_next_inbox_git_read(&mut host.app, "--no-show-signature");
    }
    let incomplete = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true);
    assert!(incomplete["readNotice"].as_str().is_some_and(|notice| notice.contains("Could not read everything")), "{incomplete}");
    assert_eq!(incomplete["readLimited"], exceed_cap);
    let response = |inbox: &Value, goal: &str, item: &str, action| {
        let row = inbox["requests"].as_array().unwrap().iter().find(|row| row["item"] == item && row["goal"] == goal).unwrap();
        HumanResponse {
            generation: inbox["generation"].as_u64().unwrap(), item: item.into(), goal: goal.into(),
            seen: row["seen"].as_str().unwrap().into(), action,
        }
    };
    let confirm = |inbox: &Value| response(inbox, &affected_goal, pending, HumanAction::Confirm);
    assert_eq!(apply_human(&mut host.app, confirm(&incomplete)), Err(ResponseError::Unavailable));
    assert_eq!(apply_human(&mut host.app, response(&incomplete, &ready_goal, &ready_decision, HumanAction::Choose {
        alternative: "absent".into(), reason: "Check eligibility without recording".into(), waive: None,
    })), Err(ResponseError::Changed));
    if exceed_cap {
        return;
    }
    let recovered = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true && inbox["readNotice"].is_null());
    assert_eq!(host.git_text(&["for-each-ref"]), refs);
    let goal = recovered["goals"].as_array().unwrap().iter().find(|goal| goal["goal"] == affected_goal).unwrap();
    assert_eq!(goal["reviewedWaivers"][0]["decision"], decision.item.id);
    apply_human(&mut host.app, confirm(&recovered)).unwrap();
    let recorded = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true && inbox["lastResponse"]["item"] == *pending);
    assert!(recorded["lastResponse"]["error"].is_null(), "{recorded}");
}

#[test]
fn window_work_inbox_retries_frozen_closure_review_io() {
    use intcad_project::work_items::{integrate::Integration, panel};
    use ui::tickets::work_items_inbox::{HumanAction, HumanResponse, ResponseError, apply_human};

    let mut host = Host::new("inbox-closure-review-io");
    let goal = inbox_goal(&host, "Recorded closure");
    let store = WorkItems::open(&host.root).unwrap();
    let person = Actor::human("alice").unwrap();
    host.git_text(&["branch", "alternate"]);
    let mut integration = Integration::start(&host.root, &WorkItems::task_ref_for(&goal), "refs/heads/main").unwrap();
    let review = integration.finish_review(Some(&goal), &person, "Review goal").unwrap();
    drop(integration);
    let closed = panel::close_goal(&host.root, &person, &goal, &review.review).unwrap();
    let directory = store.git().git_dir().join("intcad-work-items/reviews");
    let saved = directory.with_extension("fixture-saved");
    std::fs::rename(&directory, &saved).unwrap();
    std::fs::write(&directory, "fixture: a regular file where the directory belongs").unwrap();
    let refs = host.git_text(&["for-each-ref"]);
    let incomplete = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true);
    assert!(incomplete["readNotice"].is_string(), "{incomplete}");
    assert_eq!(incomplete["goals"][0]["unknown"], true);
    let respond = |inbox: &Value| HumanResponse {
        generation: inbox["generation"].as_u64().unwrap(), item: goal.clone(), goal: goal.clone(),
        seen: closed.commit.clone(), action: HumanAction::SetTarget { name: "alternate".into() },
    };
    assert_eq!(apply_human(&mut host.app, respond(&incomplete)), Err(ResponseError::Unavailable));
    std::fs::remove_file(&directory).unwrap();
    std::fs::rename(&saved, &directory).unwrap();
    let recovered = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true && inbox["readNotice"].is_null());
    assert_eq!(host.git_text(&["for-each-ref"]), refs);
    assert_eq!(recovered["goals"][0]["outcome"]["kind"], "closed");
    apply_human(&mut host.app, respond(&recovered)).unwrap();
    let changed = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true && inbox["lastResponse"]["item"] == goal);
    assert!(changed["lastResponse"]["error"].is_null(), "{changed}");
}

#[test]
fn window_work_inbox_refuses_malformed_present_history_events() {
    use intcad_project::work_items::format::Item;
    for destination in [false, true] {
        let mut host = Host::new("inbox-malformed-history");
        let goal = inbox_goal(&host, "Goal with unreadable activity");
        let store = WorkItems::open(&host.root).unwrap();
        let reference = if destination { "refs/heads/main".into() } else { WorkItems::task_ref_for(&goal) };
        let tip = host.git_text(&["rev-parse", &reference]);
        let path = Item::event_path(&goal, "present-but-malformed");
        let tree = store.git().tree_from(Some(&tip), &[(path, Some(b"{invalid json".to_vec()))]).unwrap();
        let commit = store.git().commit_object(&tree, &[tip], "Malformed present activity").unwrap();
        host.git_text(&["update-ref", &reference, &commit]);
        let inbox = inbox_snapshot(&mut host, |inbox| inbox["loaded"] == true);
        assert!(inbox["readNotice"].is_string(), "destination={destination}: {inbox}");
        assert_eq!(inbox["goals"][0]["satisfied"], false);
    }
}

#[test]
fn window_work_inbox_native_responses() {
    use ui::tickets::work_items_inbox::{HumanAction, HumanResponse, ResponseError, apply_human};

    fn snapshot(host: &mut Host, ready: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            ui::tickets::poll_background(&mut host.app, &host.ctx);
            let sidebar: Value = serde_json::from_str(&ui::tickets::page_state(&mut host.app)).unwrap();
            let inbox = &sidebar["workItemsInbox"];
            if inbox["loaded"] == true && ready(inbox) {
                let chat: Value = serde_json::from_str(&ui::agent_chat::web::state(&mut host.app)).unwrap();
                assert_eq!(chat["workItemsInbox"], *inbox);
                return inbox.clone();
            }
            assert!(Instant::now() < deadline, "the inbox did not settle: {inbox}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn response(inbox: &Value, id: &str, action: HumanAction) -> HumanResponse {
        let request = inbox["requests"].as_array().unwrap().iter()
            .find(|request| request["item"] == id)
            .or_else(|| inbox["goals"].as_array()?.iter().find(|goal| goal["goal"] == id))
            .unwrap();
        HumanResponse {
            generation: inbox["generation"].as_u64().unwrap(),
            item: id.into(),
            seen: request["seen"].as_str().unwrap().into(),
            goal: request["goal"].as_str().unwrap().into(),
            action,
        }
    }

    let mut host = Host::new("native-inbox");
    let (goal, requirements, decision) = inbox_records(&host);
    host.git_text(&["branch", "next"]);
    let first = snapshot(&mut host, |inbox| inbox["requests"].as_array().is_some_and(|items| items.len() == 3));
    apply_human(&mut host.app, response(&first, &requirements[0], HumanAction::Confirm)).unwrap();
    assert!(apply_human(&mut host.app, response(&first, &requirements[0], HumanAction::Confirm)).is_err());
    let confirmed = snapshot(&mut host, |inbox| inbox["requests"].as_array().is_some_and(|items| items.len() == 2));
    assert_eq!(confirmed["lastResponse"]["error"], Value::Null);
    assert!(confirmed["requests"].as_array().unwrap().iter().any(|row| row["item"] == requirements[1]));
    assert_eq!(apply_human(&mut host.app, response(&first, &requirements[0], HumanAction::Confirm)), Err(ResponseError::Changed));

    let set_target = || HumanAction::SetTarget { name: "next".into() };
    host.git_text(&["branch", "-f", "next", &format!("task/{goal}")]);
    let before = host.git_text(&["for-each-ref", "refs/heads"]);
    apply_human(&mut host.app, response(&confirmed, &goal, set_target())).unwrap();
    let moved = snapshot(&mut host, |inbox| inbox["lastResponse"]["error"] == "changed");
    assert_eq!(host.git_text(&["for-each-ref", "refs/heads"]), before);
    apply_human(&mut host.app, response(&moved, &goal, set_target())).unwrap();
    let targeted = snapshot(&mut host, |inbox| inbox["goals"][0]["target"]["name"] == "next");

    let choose = || HumanAction::Choose { alternative: "one".into(), reason: "Reviewed by a person".into(), waive: None };
    host.set_account(Some("another"));
    assert_eq!(apply_human(&mut host.app, response(&targeted, &decision, choose())), Err(ResponseError::Changed));
    let another = snapshot(&mut host, |inbox| inbox["generation"] != targeted["generation"]);
    host.set_account(None);
    assert_eq!(apply_human(&mut host.app, response(&another, &decision, choose())), Err(ResponseError::SignIn));
    let signed_out = snapshot(&mut host, |inbox| inbox["readOnly"] == true);
    assert!(signed_out["requests"].as_array().unwrap().iter().any(|row| row["item"] == decision));

    host.set_account(Some("reviewer"));
    let signed_in = snapshot(&mut host, |inbox| inbox["readOnly"] == false);
    apply_human(&mut host.app, response(&signed_in, &decision, choose())).unwrap();
    let chosen = snapshot(&mut host, |inbox| inbox["requests"].as_array().is_some_and(|items| items.len() == 1));
    assert_eq!(chosen["requests"][0]["item"], requirements[1]);
    assert_eq!(chosen["lastResponse"]["error"], Value::Null);
    assert_eq!(apply_human(&mut host.app, response(&signed_in, &decision, choose())), Err(ResponseError::Changed));
}

#[test]
fn window_work_chat_pump_requires_sign_in_and_writes_when_signed_in() {
    let mut host = Host::signed_out("window-work-chat-pump");
    host.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::Ask;
    let goal = inbox_goal(&host, "A bound goal");
    let item_ref = WorkItems::task_ref_for(&goal);
    let git = |root: &std::path::Path, args: &[&str]| {
        let output = std::process::Command::new("git").current_dir(root).args(args).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        output.stdout
    };
    let refs = git(&host.root, &["show-ref"]);
    let status = git(&host.root, &["status", "--porcelain", "-z"]);
    let item_files = git(&host.root, &["ls-tree", "-rz", &item_ref, "--", ".intcad"]);
    assert!(!item_files.is_empty());
    let params = json!({"id": goal, "text": "The assistant recorded this from the bound window."});
    let refused = ui::agent_chat::test_pump_work_command(&mut host.app, "work_item.comment", params.clone())
        .try_recv().expect("the signed-out tool receives a refusal");
    assert_eq!(refused["errorDetails"]["code"], "AUTH_REQUIRED", "{refused}");
    assert_eq!(refused["error"], "sign in to change tickets: the Assistant changes tickets, goals and Work Items only while someone is signed in to Intcad; reading them needs no sign-in");
    assert_eq!(git(&host.root, &["show-ref"]), refs);
    assert_eq!(git(&host.root, &["status", "--porcelain", "-z"]), status);
    assert_eq!(git(&host.root, &["ls-tree", "-rz", &item_ref, "--", ".intcad"]), item_files);

    host.app.account = ui::account::State::with_port(Box::new(Account));
    host.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    ui::tickets::set_host_agent(&mut host.app, Some("fixture-agent"));
    ui::work_items_session::bind(&mut host.app, &goal).unwrap();
    let reply = ui::agent_chat::test_pump_work_command(&mut host.app, "work_item.comment", params.clone());
    let deadline = Instant::now() + Duration::from_secs(10);
    let recorded = loop {
        host.app.logic(&host.ctx);
        if let Ok(result) = reply.try_recv() { break result }
        assert!(Instant::now() < deadline, "the admitted comment did not finish");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(recorded["ok"], true, "{recorded}");
    assert_ne!(git(&host.root, &["show-ref"]), refs);
    let events = WorkItems::open(&host.root).unwrap().events(&goal).unwrap();
    assert!(serde_json::to_value(events).unwrap().to_string().contains(params["text"].as_str().unwrap()));
}

#[test]
fn window_work_chat_pump_refuses_a_partial_clone_read() {
    let mut host = Host::new("window-work-partial");
    let goal = inbox_goal(&host, "A bound goal");
    ui::tickets::set_host_agent(&mut host.app, Some("fixture-agent"));
    ui::work_items_session::bind(&mut host.app, &goal).unwrap();
    host.git_text(&["config", "remote.origin.promisor", "true"]);
    let reply = ui::agent_chat::test_run_work_command(
        &mut host.app, &host.ctx, "work_item.list", json!({}),
    );
    assert_eq!(reply["ok"], false, "{reply}");
    assert_eq!(reply["errorDetails"]["code"], "INCOMPLETE_PROJECT", "{reply}");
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
