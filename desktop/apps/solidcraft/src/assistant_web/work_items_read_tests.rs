//! R16c: the contribution rows and the open-copy header are read off the window thread.
//! Real Git and the real Tickets host routes; the read worker is paused deterministically so the
//! owner can be observed while it runs, then released for the success, empty, stale and failure
//! paths.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use intcad_entitlement::Refusal;
use intcad_project::work_items::{Actor, CreateDraft, Git, WorkItems, format};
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

struct ReadHost {
    app: SolveApp,
    ctx: egui::Context,
    root: PathBuf,
    git: Git,
    item: String,
    task_tip: String,
    // Fields drop after Drop::drop in declaration order; the owned folder goes last.
    #[allow(dead_code)] // owned for its Drop, never otherwise read
    root_owner: Temp,
}

impl ReadHost {
    fn new() -> Self {
        let root_owner = Temp::new("read-host");
        let root = root_owner.to_path_buf();
        let output = std::process::Command::new("git").current_dir(&root).args(["init", "-qb", "main"]).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let git = Git::open(&root).unwrap();
        git.text(&["config", "user.name", "Read Host Test"]).unwrap();
        git.text(&["config", "user.email", "read-host@example.invalid"]).unwrap();
        git.text(&["config", "gc.auto", "0"]).unwrap();
        git.text(&["config", "maintenance.auto", "false"]).unwrap();
        let path = root.join("Box.sc");
        let mut session = Session::default();
        session.execute("solid.box", &json!({"length": 2, "width": 3, "height": 4})).unwrap();
        std::fs::write(&path, solidcraft_engine::io::write_design(&session.doc)).unwrap();
        intcad_project::project::attach(&path).unwrap();
        git.text(&["add", "-A"]).unwrap();
        git.text(&["commit", "-qm", "checkout"]).unwrap();
        let store = WorkItems::open(&root).unwrap();
        let created = store.create_as(&Actor::human("alice").unwrap(), CreateDraft {
            kind: "ticket".into(), title: "Deliver the bracket".into(), ..Default::default()
        }).unwrap();
        let item = created.item.id;
        let task_tip = created.commit;

        session.path = Some(path.to_string_lossy().into_owned());
        session.mark_saved();
        let mut app = SolveApp::new(session, Default::default());
        app.account = ui::account::State::with_port(Box::new(Account));
        app.home.open = false;
        app.preferences.right_rail = true;
        app.preferences.part_tickets = true;
        app.preferences.unreleased_features = true;
        app.preferences.right_rail_open = "tickets".into();
        ui::tickets::set_host(&mut app, true);
        let ctx = egui::Context::default();
        ui::fonts::setup_bundled_fonts(&ctx);
        ui::tickets::pass_host(&mut app);
        app.logic(&ctx);
        let _ = ui::tickets::receive(&mut app, &ctx, r#"{"type":"ready"}"#);
        let mut host = Self { app, ctx, root, git, item, task_tip, root_owner };
        let context = host.context();
        let item = host.item.clone();
        host.open(&context, &item);
        host
    }

    fn context(&mut self) -> String {
        serde_json::from_str::<Value>(&ui::tickets::page_state(&mut self.app)).unwrap()["workItemsContext"]
            .as_str().unwrap().to_string()
    }

    fn state(&mut self) -> Value {
        serde_json::from_str(&ui::tickets::page_state(&mut self.app)).unwrap()
    }

    fn send(&mut self, payload: Value) -> Result<(), String> {
        let message = crate::assistant_ticket_writes_tests::stamp_tickets_message(&mut self.app, payload);
        ui::tickets::receive(&mut self.app, &self.ctx, &message)
    }

    fn post(&mut self, payload: Value) {
        let _ = self.send(payload);
    }

    /// Drive the always-run frame path until no read worker is running.
    fn settle_read(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            self.app.logic(&self.ctx);
            ui::tickets::poll_background(&mut self.app, &self.ctx);
            if !ui::tickets::work_items_read_busy(&self.app) {
                break;
            }
            assert!(Instant::now() < deadline, "the contribution read worker did not finish");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn open(&mut self, context: &str, item: &str) {
        self.post(json!({"type":"ticket_work_items_open", "context":context, "id":item}));
        self.settle_read();
    }

    fn refresh(&mut self) {
        let context = self.context();
        self.post(json!({"type":"ticket_work_items_refresh", "context":context}));
        self.settle_read();
    }

    fn canonical_root(&self) -> PathBuf {
        std::fs::canonicalize(&self.root).unwrap()
    }

    fn add_item(&self, title: &str) -> String {
        let store = WorkItems::open(&self.root).unwrap();
        store.create_as(&Actor::human("alice").unwrap(), CreateDraft { kind: "ticket".into(), title: title.into(), ..Default::default() })
            .unwrap().item.id
    }

    fn add_contribution(&self, label: &str) -> String {
        let uuid = format::new_id();
        let tree = self.git.commit_tree(&self.task_tip).unwrap();
        let message = format!("Work Items: start contribution\n\nIntCAD-Contribution-Label: {label}\n");
        let start = self.git.commit_object(&tree, std::slice::from_ref(&self.task_tip), &message).unwrap();
        let reference = format!("refs/heads/work/{}/{uuid}", self.item);
        self.git.text(&["update-ref", &reference, &start]).unwrap();
        reference
    }

    fn rows(&mut self) -> Vec<Value> {
        self.state()["workItems"]["detail"]["contributions"].as_array().cloned().unwrap_or_default()
    }
}

#[test]
fn tickets_contributions_and_the_copy_header_are_read_off_the_owner() {
    let mut host = ReadHost::new();
    let reference = host.add_contribution("Alice");
    host.refresh();
    assert_eq!(host.rows().len(), 1, "the fixture contribution was not listed");

    let gate = ui::tickets::test_stall_next_contribution_read(&host.canonical_root());
    let context = host.context();
    host.post(json!({"type":"ticket_work_items_refresh", "context":context}));
    assert!(ui::tickets::work_items_read_busy(&host.app),
        "the contribution read ran on the window thread instead of a worker");
    let state = host.state();
    assert_eq!(state["workItems"]["detail"]["contributionsPending"], true,
        "a pending read must say it is reading, not claim an empty list: {state}");
    assert_eq!(state["workItems"]["detail"]["contributionsError"], Value::Null,
        "a pending read must not show a failure: {state}");
    assert_eq!(state["workItems"]["checkoutPending"], true,
        "a pending checkout read must say it is reading: {state}");
    assert_eq!(state["workItems"]["detail"]["contributions"].as_array().map(Vec::len), Some(1),
        "known rows may stay while the read is identified as pending: {state}");

    // The owner keeps answering IPC and drawing frames while the worker is paused.
    host.app.logic(&host.ctx);
    let still = host.state();
    assert_eq!(still["workItems"]["detail"]["contributionsPending"], true,
        "the owner stopped answering while the read worker was paused: {still}");
    assert!(ui::tickets::work_items_read_busy(&host.app));

    gate.send(()).unwrap();
    host.settle_read();
    let state = host.state();
    assert_eq!(state["workItems"]["detail"]["contributionsPending"], false, "{state}");
    assert_eq!(state["workItems"]["detail"]["contributionsError"], Value::Null, "{state}");
    assert_eq!(state["workItems"]["checkoutPending"], false, "{state}");
    let row = state["workItems"]["detail"]["contributions"].as_array().unwrap().iter()
        .find(|row| row["reference"] == reference).expect("the refreshed contribution row");
    assert_eq!(row["label"], "Alice");
}

#[test]
fn tickets_a_stale_contribution_read_is_discarded_after_navigation() {
    let mut host = ReadHost::new();
    let first = host.add_contribution("Alice");
    let second_item = host.add_item("Second bracket");
    host.refresh();
    assert!(host.rows().iter().any(|row| row["reference"] == first));

    let gate = ui::tickets::test_stall_next_contribution_read(&host.canonical_root());
    let context = host.context();
    host.post(json!({"type":"ticket_work_items_refresh", "context":context}));
    assert!(ui::tickets::work_items_read_busy(&host.app));
    let context = host.context();
    host.post(json!({"type":"ticket_work_items_open", "context":context, "id":second_item}));
    gate.send(()).unwrap();
    host.settle_read();
    let state = host.state();
    assert_eq!(state["workItems"]["detail"]["id"], second_item, "the newer selection is shown: {state}");
    assert_eq!(state["workItems"]["detail"]["contributionsPending"], false, "{state}");
    assert!(!state["workItems"]["detail"]["contributions"].as_array().unwrap().iter()
        .any(|row| row["reference"] == first),
        "a completion for the older selection wrote into the newer detail: {state}");
}

#[test]
fn tickets_a_failed_contribution_read_is_a_typed_retry_not_an_empty_list() {
    let mut host = ReadHost::new();
    let reference = host.add_contribution("Alice");
    host.refresh();
    assert!(host.rows().iter().any(|row| row["reference"] == reference));

    ui::tickets::test_fail_next_contribution_read(&host.canonical_root());
    let context = host.context();
    host.post(json!({"type":"ticket_work_items_refresh", "context":context}));
    host.settle_read();
    let state = host.state();
    assert_eq!(state["workItems"]["detail"]["contributionsPending"], false, "{state}");
    let error = &state["workItems"]["detail"]["contributionsError"];
    assert_eq!(error["situation"], "slow", "a limited read is a typed read-only notice: {state}");
    assert_eq!(error["action"], "retry_read", "{state}");
    assert_eq!(state["workItems"]["detail"]["contributions"].as_array().map(Vec::len), Some(0),
        "a failed read must not look like a successful empty list: {state}");
    assert_eq!(state["workItems"]["checkoutPending"], false, "{state}");
    assert_eq!(state["workItems"]["checkoutError"]["situation"], "slow", "{state}");
}

#[test]
fn tickets_a_legitimately_empty_contribution_list_is_successful() {
    let mut host = ReadHost::new();
    let state = host.state();
    assert_eq!(state["workItems"]["detail"]["contributionsPending"], false, "{state}");
    assert_eq!(state["workItems"]["detail"]["contributionsError"], Value::Null,
        "a real zero is not a failure: {state}");
    assert_eq!(state["workItems"]["detail"]["contributions"].as_array().map(Vec::len), Some(0), "{state}");
    assert_eq!(state["workItems"]["checkoutPending"], false, "{state}");
    assert!(state["workItems"]["checkout"].is_object(),
        "the open copy's header is read once the scan completes: {state}");
}

#[test]
fn tickets_closing_detail_during_a_header_refresh_never_promotes_the_last_copy() {
    let mut host = ReadHost::new();
    ui::tickets::test_reset_work_items_read_starts(&host.canonical_root());
    let gate = ui::tickets::test_stall_next_contribution_read(&host.canonical_root());
    let context = host.context();
    host.post(json!({"type":"ticket_work_items_refresh", "context":context}));
    assert!(ui::tickets::work_items_read_busy(&host.app));
    assert_eq!(ui::tickets::test_work_items_read_starts(&host.canonical_root()), 1, "one refresh started one read");
    for _ in 0..50 {
        host.app.logic(&host.ctx);
        ui::tickets::poll_background(&mut host.app, &host.ctx);
    }
    assert_eq!(ui::tickets::test_work_items_read_starts(&host.canonical_root()), 1,
        "idle frames started a stream of duplicate reads while one was paused");

    let context = host.context();
    host.post(json!({"type":"ticket_work_items_close", "context":context}));
    let closed = host.state();
    assert_eq!(closed["workItems"]["detail"], Value::Null, "{closed}");
    assert_eq!(closed["workItems"]["checkoutPending"], true,
        "leaving detail presented the last header as current while its read was outstanding: {closed}");
    assert_eq!(ui::tickets::test_work_items_read_starts(&host.canonical_root()), 1,
        "close started a second worker while the first still occupied the slot");

    gate.send(()).unwrap();
    host.settle_read();
    assert_eq!(ui::tickets::test_work_items_read_starts(&host.canonical_root()), 2,
        "the close's header-only verification never started");
    for _ in 0..50 {
        host.app.logic(&host.ctx);
        ui::tickets::poll_background(&mut host.app, &host.ctx);
    }
    let done = host.state();
    assert_eq!(done["workItems"]["checkoutPending"], false, "{done}");
    assert!(done["workItems"]["checkout"].is_object(), "{done}");
    assert_eq!(done["workItems"]["checkout"]["branch"], "refs/heads/main", "{done}");
    assert_eq!(ui::tickets::test_work_items_read_starts(&host.canonical_root()), 2,
        "idle frames started more header reads after the verification completed");
}

#[test]
fn tickets_a_retained_row_cannot_start_a_comparison_while_the_list_is_pending() {
    let mut host = ReadHost::new();
    let reference = host.add_contribution("Alice");
    host.refresh();
    let row = host.rows().into_iter().find(|row| row["reference"] == reference).expect("the row");
    let tip = row["tip"].as_str().unwrap().to_string();
    let gate = ui::tickets::test_stall_next_contribution_read(&host.canonical_root());
    let context = host.context();
    host.post(json!({"type":"ticket_work_items_refresh", "context":context}));
    assert!(ui::tickets::work_items_read_busy(&host.app));
    let error = host.send(json!({"type":"ticket_work_items_compare", "context":context,
        "source":reference, "tip":tip})).unwrap_err();
    assert!(error.to_lowercase().contains("still being read"),
        "Compare accepted a retained row while its list was pending: {error}");
    gate.send(()).unwrap();
    host.settle_read();
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_compare", "context":context,
        "source":reference, "tip":tip})).unwrap();
    assert!(host.state()["workItems"]["comparison"].is_object());
}

#[test]
fn tickets_signed_in_comparison_prepares_and_publishes_the_exact_candidate() {
    let mut host = ReadHost::new();
    let reference = host.add_contribution("Alice");
    let parent = host.git.resolve(&reference).unwrap();
    let tree = host.git.tree_from(Some(&parent), &[("note.txt".into(), Some(b"Contribution\n".to_vec()))]).unwrap();
    let tip = host.git.commit_object(&tree, &[parent], "Local contribution").unwrap();
    host.git.text(&["update-ref", &reference, &tip]).unwrap();
    host.refresh();
    let context = host.context();
    let task = format!("refs/heads/task/{}", host.item);

    host.send(json!({"type":"ticket_work_items_compare", "context":context, "source":reference, "tip":tip})).unwrap();
    let state = host.state();
    let comparison = state["workItems"]["comparison"]["id"].as_str().unwrap();
    host.send(json!({"type":"ticket_work_items_compare_prepare", "context":context, "comparison":comparison})).unwrap();
    assert_eq!(host.git.resolve(&task).unwrap(), host.task_tip);
    let state = host.state();
    let candidate = state["workItems"]["comparison"]["candidate"]["commit"].as_str().unwrap();
    host.git.text(&["checkout", "-q", &format!("task/{}", host.item)]).unwrap();
    host.send(json!({"type":"ticket_work_items_compare_publish", "context":context, "comparison":comparison, "candidate":candidate})).unwrap_err();
    let error = host.state()["workItems"]["comparisonError"].clone();
    assert_eq!(error["action"], "none", "{error}");
    assert_eq!(error["summary"], "This task is open in this window, so the compared result cannot be published to it here.");
    host.app.preferences.language = "zh".into();
    assert_eq!(host.state()["strings"]["workItemsPublishOpenTask"], "此任务已在此窗口中打开，因此无法在这里将比较结果发布到此任务。");
    assert_eq!(host.git.resolve(&task).unwrap(), host.task_tip);
    host.git.text(&["checkout", "-q", "main"]).unwrap();
    host.send(json!({"type":"ticket_work_items_compare_publish", "context":context, "comparison":comparison, "candidate":candidate})).unwrap();
    assert_eq!(host.git.resolve(&task).unwrap(), candidate);
}

#[test]
fn tickets_stale_form_requests_receive_correlated_refusals_after_a_tab_switch() {
    let mut host = ReadHost::new();
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_comment", "context":context, "id":host.item,
        "tip":host.task_tip, "request":"already-recorded", "text":"First comment"})).unwrap();
    assert_eq!(host.state()["workItems"]["comment"]["status"], "recorded");
    host.send(json!({"type":"ticket_work_items_comment", "context":context, "id":host.item,
        "tip":"0".repeat(40), "request":"already-stale", "text":"Comment from an older version"})).unwrap();
    let old = host.state();
    assert_eq!(old["workItems"]["comment"]["status"], "stale");
    let other = host.root.join("Other.sc");
    std::fs::copy(host.root.join("Box.sc"), &other).unwrap();
    let mut session = host.app.session.scratch();
    session.path = Some(other.to_string_lossy().into_owned());
    ui::documents::open_tab(&mut host.app, session).unwrap();
    let live = host.state();
    assert_ne!(old["ticketActivation"], live["ticketActivation"]);
    assert_eq!(live["workItemsContext"], context);
    let before = crate::assistant_ticket_writes_tests::project_evidence(&host.root);
    for (kind, request) in [
        ("ticket_work_items_comment", "already-recorded"),
        ("ticket_work_items_comment", "already-stale"),
        ("ticket_work_items_comment", "comment-draft"),
        ("ticket_work_items_create", "create-draft"),
        ("ticket_work_items_edit", "edit-draft"),
        ("ticket_work_items_requirement_add", "requirement-draft"),
    ] {
        let stale = json!({"type":kind, "context":context, "activation":old["ticketActivation"],
            "id":host.item, "tip":host.task_tip, "request":request, "text":"Retained draft"});
        ui::tickets::receive(&mut host.app, &host.ctx, &stale.to_string()).unwrap_err();
        let state = host.state();
        let receipt = state["ticketWriteRefusals"].as_array().unwrap().iter().find(|reply| reply["request"] == request);
        if matches!(request, "already-recorded" | "already-stale") {
            assert!(receipt.is_none(), "a receipt already exists for that request");
        } else {
            assert_eq!(receipt, Some(&json!({"type":kind, "context":context, "request":request, "code":"stale_session"})));
        }
    }
    assert_eq!(crate::assistant_ticket_writes_tests::project_evidence(&host.root), before);
}

#[test]
fn tickets_read_version_advances_for_a_fresh_item_list_not_a_state_push() {
    let mut host = ReadHost::new();
    let before = host.state()["workItems"]["readVersion"].as_u64().expect("verified read version");
    assert_eq!(host.state()["workItems"]["readVersion"], before);
    host.refresh();
    let after = host.state()["workItems"]["readVersion"].as_u64().unwrap();
    assert!(after > before);
    assert_eq!(host.state()["workItems"]["readVersion"], after);
}

#[test]
fn tickets_read_version_waits_for_every_definition_in_the_list() {
    let mut host = ReadHost::new();
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_close", "context":context})).unwrap();
    host.settle_read();
    let state = host.state();
    assert!(state["workItems"]["detail"].is_null());
    let before = state["workItems"]["readVersion"].as_u64().unwrap();
    let task = format!("refs/heads/task/{}", host.item);
    let main = host.git.resolve("HEAD").unwrap();
    // The ref still exists, but the commit it points to has no definition for it.
    host.git.text(&["update-ref", &task, &main]).unwrap();
    host.refresh();
    let partial = host.state();
    assert!(partial["workItems"]["error"].is_null(), "discovery itself should succeed");
    assert!(partial["workItems"]["items"][0]["locations"][0]["error"].is_object(), "{partial}");
    assert_eq!(partial["workItems"]["readVersion"], before);

    host.git.text(&["update-ref", &task, &host.task_tip]).unwrap();
    host.refresh();
    let complete = host.state();
    assert!(complete["workItems"]["items"][0]["locations"][0]["error"].is_null());
    assert_eq!(complete["workItems"]["readVersion"], before + 1);
}

#[test]
fn tickets_a_comparison_keeps_its_review_while_the_header_retries() {
    let mut host = ReadHost::new();
    let reference = host.add_contribution("Alice");
    host.refresh();
    let row = host.rows().into_iter().find(|row| row["reference"] == reference).expect("the row");
    let tip = row["tip"].as_str().unwrap().to_string();
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_compare", "context":context,
        "source":reference, "tip":tip})).unwrap();
    assert!(host.state()["workItems"]["comparison"].is_object());
    let read_version = host.state()["workItems"]["readVersion"].clone();
    let comparison = host.state()["workItems"]["comparison"]["id"].as_str().unwrap().to_string();
    // A full refresh is refused with a comparison open, so the generic retry fallback cannot work.
    assert!(host.send(json!({"type":"ticket_work_items_refresh", "context":context})).is_err());

    ui::tickets::test_fail_next_contribution_read(&host.canonical_root());
    host.send(json!({"type":"ticket_work_items_read_retry", "context":context,
        "comparison":comparison})).unwrap();
    host.settle_read();
    let failed = host.state();
    assert!(failed["workItems"]["comparison"].is_object(),
        "the header retry dropped the open comparison: {failed}");
    assert_eq!(failed["workItems"]["checkoutError"]["situation"], "slow", "{failed}");
    host.send(json!({"type":"ticket_work_items_read_retry", "context":context,
        "comparison":comparison})).unwrap();
    host.settle_read();
    let recovered = host.state();
    assert_eq!(recovered["workItems"]["readVersion"], read_version);
    assert!(recovered["workItems"]["comparison"].is_object(),
        "the successful retry dropped the open comparison: {recovered}");
    assert_eq!(recovered["workItems"]["checkoutError"], Value::Null, "{recovered}");
    assert!(recovered["workItems"]["checkout"].is_object(), "{recovered}");
}

#[test]
fn tickets_a_stale_comparison_retry_does_not_discard_the_joint_refresh() {
    let mut host = ReadHost::new();
    let reference = host.add_contribution("Alice");
    host.refresh();
    let row = host.rows().into_iter().find(|row| row["reference"] == reference).expect("the row");
    let tip = row["tip"].as_str().unwrap().to_string();
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_compare", "context":context,
        "source":reference, "tip":tip})).unwrap();
    let comparison = host.state()["workItems"]["comparison"]["id"].as_str().unwrap().to_string();
    host.send(json!({"type":"ticket_work_items_compare_cancel", "context":context,
        "comparison":comparison})).unwrap();
    assert_eq!(host.state()["workItems"]["comparison"], Value::Null);

    let gate = ui::tickets::test_stall_next_contribution_read(&host.canonical_root());
    host.post(json!({"type":"ticket_work_items_refresh", "context":context}));
    assert!(ui::tickets::work_items_read_busy(&host.app));
    let error = host.send(json!({"type":"ticket_work_items_read_retry", "context":context,
        "comparison":comparison})).unwrap_err();
    assert!(error.to_lowercase().contains("comparison"),
        "a retry from a closed comparison was accepted: {error}");
    gate.send(()).unwrap();
    host.settle_read();
    let state = host.state();
    assert_eq!(state["workItems"]["detail"]["contributionsPending"], false,
        "the refused retry discarded the joint refresh: {state}");
    assert!(state["workItems"]["detail"]["contributions"].as_array().unwrap().iter()
        .any(|row| row["reference"] == reference), "{state}");
}

#[test]
fn tickets_a_duplicate_comparison_retry_waits_for_the_first() {
    let mut host = ReadHost::new();
    let reference = host.add_contribution("Alice");
    host.refresh();
    let row = host.rows().into_iter().find(|row| row["reference"] == reference).expect("the row");
    let tip = row["tip"].as_str().unwrap().to_string();
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_compare", "context":context,
        "source":reference, "tip":tip})).unwrap();
    let comparison = host.state()["workItems"]["comparison"]["id"].as_str().unwrap().to_string();
    ui::tickets::test_fail_next_contribution_read(&host.canonical_root());
    host.send(json!({"type":"ticket_work_items_read_retry", "context":context,
        "comparison":comparison})).unwrap();
    host.settle_read();
    assert_eq!(host.state()["workItems"]["checkoutError"]["situation"], "slow");

    let gate = ui::tickets::test_stall_next_contribution_read(&host.canonical_root());
    host.send(json!({"type":"ticket_work_items_read_retry", "context":context,
        "comparison":comparison})).unwrap();
    assert!(ui::tickets::work_items_read_busy(&host.app));
    let duplicate = host.send(json!({"type":"ticket_work_items_read_retry", "context":context,
        "comparison":comparison}));
    assert!(duplicate.is_err(), "a duplicate header retry replaced the running one");
    gate.send(()).unwrap();
    host.settle_read();
    let state = host.state();
    assert!(state["workItems"]["comparison"].is_object(), "the retry dropped the comparison: {state}");
    assert_eq!(state["workItems"]["checkoutError"], Value::Null, "{state}");
}

#[test]
fn tickets_a_contribution_read_completes_and_refreshes_known_rows() {
    let mut host = ReadHost::new();
    let reference = host.add_contribution("Alice");
    host.refresh();
    let row = host.rows().into_iter().find(|row| row["reference"] == reference).expect("the row");
    assert_eq!(row["label"], "Alice");
    assert_eq!(row["author"], "Read Host Test");
    let state = host.state();
    assert_eq!(state["workItems"]["detail"]["contributionsPending"], false, "{state}");
    assert_eq!(state["workItems"]["detail"]["contributionsError"], Value::Null, "{state}");
    assert_eq!(state["workItems"]["checkout"]["branch"], "refs/heads/main", "{state}");
    assert!(state["workItems"]["checkout"]["head"].as_str().is_some(), "{state}");
}
