//! v0.1.4 Tickets entry: the in-app Assistant writes tickets, goals and Work Items only while
//! someone is signed in to Intcad. Tickets is shown by default, and showing it grants no write.
//! The desktop command guard refuses such a write from a chat turn when the Work Items panel's
//! account rule fails (no account port, or no non-empty signed-in account): alone, inside
//! `engine.batch` and `engine.script`, inside nested execute and batch wrappers, and with or
//! without `expectedDocument`. Reads, requests without a chat turn and signed-in turns are
//! unchanged. Headless egui through `control::handle` and the window's request queue.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use intcad_entitlement::{
    AccountId, AccountService, Admission, AuthenticatedHostScope, Availability, BillingPort, BudgetTable, Capability, EntryCategory, Grant, GrantId,
    HostSessionBinding, InstallationId, MonotonicClock, MonotonicInstant, OperationId, OperationStatus, Refusal, RefusalCode,
};
use serde_json::{Value, json};
use solidcraft_ui_egui::{
    self as ui, ControlRequest,
    account::{AccountPort, AccountView, Action, DeleteAccountGuide, DeviceCode, LifecycleEvent, OwnModelView},
    control::Outcome,
    scenario::Harness,
};

/// The refusal the Assistant relays to the person.
const SIGN_IN: &str =
    "sign in to change tickets: the Assistant changes tickets, goals and Work Items only while someone is signed in to Intcad; reading them needs no sign-in";

struct Account {
    view: AccountView,
    lifecycle: Option<LifecycleEvent>,
}

impl AccountPort for Account {
    fn view(&self) -> AccountView {
        self.view.clone()
    }
    fn take_lifecycle_event(&mut self) -> Option<LifecycleEvent> {
        self.lifecycle.take()
    }
    fn refresh_status(&mut self) -> Result<AccountView, Refusal> {
        Ok(self.view())
    }
    fn delete_account_guide(&self) -> DeleteAccountGuide {
        DeleteAccountGuide { help_url: "", steps: &[] }
    }
    fn own_model_view(&self) -> Option<OwnModelView> {
        None
    }
    fn begin_device_code(&self) -> Result<DeviceCode, Refusal> {
        unreachable!()
    }
    fn sign_in(&mut self) -> Result<(), Refusal> {
        unreachable!()
    }
    fn sign_out(&mut self) -> Result<(), Refusal> {
        unreachable!()
    }
    fn switch_account(&mut self) -> Result<(), Refusal> {
        unreachable!()
    }
}

#[derive(Clone, Copy, Debug)]
enum Who {
    /// No account port installed.
    NoPort,
    SignedOut,
    /// Signed in, but the account has no name to record.
    Unnamed,
    SignedIn,
}

fn install(app: &mut ui::SolveApp, who: Who) {
    let signed_in = |label: &str| AccountView { signed_in: true, account_label: Some(label.into()), ..AccountView::signed_out() };
    let view = match who {
        Who::NoPort => return,
        Who::SignedOut => AccountView::signed_out(),
        Who::Unnamed => signed_in("  "),
        Who::SignedIn => signed_in("synthetic-account"),
    };
    app.account = ui::account::State::with_port(Box::new(Account { view, lifecycle: None }));
}

fn app(who: Who) -> Harness {
    let mut h = Harness::new();
    install(&mut h.app, who);
    h
}

fn turn() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(true))
}

/// A billing port that grants inside this test and counts releases.
struct CountingBilling(Arc<AtomicUsize>);

impl BillingPort for CountingBilling {
    fn admit(&mut self, operation: &OperationId, capability: Capability, _entry: EntryCategory) -> Result<Grant, Refusal> {
        Ok(Grant::from_server(GrantId::new(format!("grant_{}", operation.as_str())), capability, MonotonicInstant::from_millis(60_000)))
    }
    fn commit(&mut self, _operation: &OperationId, result: intcad_entitlement::BillingResult) -> Result<intcad_entitlement::BillingResult, Refusal> {
        Ok(result)
    }
    fn release(&mut self, _operation: &OperationId, _reason: RefusalCode) -> Result<(), Refusal> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

#[test]
fn the_control_port_classifies_only_ticket_reads_as_no_credit() {
    let mut budget = BudgetTable::unverified_default();
    budget.set_verified(Capability::Control, EntryCategory::DirectControl, Duration::from_secs(30));
    let mut billing = CountingBilling(Arc::new(AtomicUsize::new(0)));

    let (read, _) = ControlRequest::trusted_control("engine.execute", json!({"command":"ticket.list"}));
    assert!(matches!(ui::control::admit_control_request(&read, &budget, &mut billing), Admission::Allowed));
    let (write, _) = ControlRequest::trusted_control("engine.execute", json!({"command":"ticket.update"}));
    assert!(matches!(ui::control::admit_control_request(&write, &budget, &mut billing), Admission::NewlyAdmitted { .. }));
}

struct TestClock;

impl MonotonicClock for TestClock {
    fn now(&self) -> MonotonicInstant {
        MonotonicInstant::from_millis(0)
    }
    fn wall_now(&self) -> SystemTime {
        UNIX_EPOCH
    }
}

/// The operation journal seen by the admission: every operation stays held (non-terminal).
struct HeldOperations;

impl AccountService for HeldOperations {
    fn status(&self) -> Result<Availability, Refusal> {
        Ok(Availability { online: true, version_supported: true, model_available: true, balance: 100, held: 0, reasons: Vec::new() })
    }
    fn authorize(&mut self, _scope: &AuthenticatedHostScope, _capability: Capability) -> Result<Grant, Refusal> {
        Err(Refusal::new(RefusalCode::AuthUnavailable, "the fixture does not authorize"))
    }
    fn begin(
        &mut self,
        _scope: &AuthenticatedHostScope,
        _operation: &OperationId,
        _capability: Capability,
        _entry: EntryCategory,
    ) -> Result<intcad_entitlement::Admission, Refusal> {
        Err(Refusal::new(RefusalCode::AuthUnavailable, "the fixture does not admit"))
    }
    fn finalize(
        &mut self,
        _scope: &AuthenticatedHostScope,
        _operation: &OperationId,
        _result: intcad_entitlement::BillingResult,
    ) -> Result<OperationStatus, Refusal> {
        Err(Refusal::new(RefusalCode::AuthUnavailable, "the fixture does not finalize"))
    }
    fn operation(&self, _scope: &AuthenticatedHostScope, _operation: &OperationId) -> Result<OperationStatus, Refusal> {
        Ok(OperationStatus::Held)
    }
}

/// Install one held-operation admission for the in-app Assistant entry (`Mastra`), and return
/// the count of releases the billing port sees.
fn install_admission(app: &mut ui::SolveApp) -> Arc<AtomicUsize> {
    let releases = Arc::new(AtomicUsize::new(0));
    let mut budget = BudgetTable::unverified_default();
    budget.set_verified(Capability::Harness, EntryCategory::Mastra, Duration::from_secs(30));
    app.install_billing(Box::new(CountingBilling(Arc::clone(&releases))), budget);
    app.install_commit_authority(
        AuthenticatedHostScope::new(
            AccountId::new("held-account"),
            InstallationId::new("held-installation"),
            HostSessionBinding::new("held-session"),
        ),
        Box::new(HeldOperations),
        Box::new(TestClock),
    );
    releases
}

/// An installed account port whose answer follows a shared flag.
struct FlaggedAccount(Arc<AtomicBool>);

impl AccountPort for FlaggedAccount {
    fn view(&self) -> AccountView {
        if self.0.load(Ordering::Relaxed) {
            AccountView { signed_in: true, account_label: Some("synthetic-account".into()), ..AccountView::signed_out() }
        } else {
            AccountView::signed_out()
        }
    }
    fn refresh_status(&mut self) -> Result<AccountView, Refusal> {
        Ok(self.view())
    }
    fn delete_account_guide(&self) -> DeleteAccountGuide {
        DeleteAccountGuide { help_url: "", steps: &[] }
    }
    fn own_model_view(&self) -> Option<OwnModelView> {
        None
    }
    fn begin_device_code(&self) -> Result<DeviceCode, Refusal> {
        unreachable!()
    }
    fn sign_in(&mut self) -> Result<(), Refusal> {
        unreachable!()
    }
    fn sign_out(&mut self) -> Result<(), Refusal> {
        unreachable!()
    }
    fn switch_account(&mut self) -> Result<(), Refusal> {
        unreachable!()
    }
}

#[test]
fn a_cancelled_held_request_releases_its_admission_once() {
    let mut h = Harness::new();
    let releases = install_admission(&mut h.app);
    h.app.account = ui::account::State::with_port(Box::new(FlaggedAccount(Arc::new(AtomicBool::new(true)))));
    let expected = stamp(&mut h);
    let (reply, turn) = ui::control::test_hold_chat_request(
        &mut h.app,
        "engine.execute",
        json!({"command":"ticket.list","params":{},"expectedDocument":expected}),
        true,
    );
    turn.store(false, Ordering::Relaxed);
    h.frames(1);
    let reply = reply.try_recv().expect("the queue answers the cancelled request");
    assert_eq!(reply["ok"], false, "{reply}");
    assert_eq!(reply["errorDetails"]["code"], "CANCELLED", "{reply}");
    assert_eq!(releases.load(Ordering::Relaxed), 1, "the refused request released its held admission");
    h.frames(1);
    assert_eq!(releases.load(Ordering::Relaxed), 1, "nothing is released twice");
}

#[test]
fn a_sign_out_before_the_held_pop_releases_the_admission_once() {
    let mut h = Harness::new();
    let releases = install_admission(&mut h.app);
    let signed_in = Arc::new(AtomicBool::new(true));
    h.app.account = ui::account::State::with_port(Box::new(FlaggedAccount(Arc::clone(&signed_in))));
    let (reply, _turn) = ui::control::test_hold_chat_request(
        &mut h.app,
        "engine.execute",
        json!({"command":"ticket.update","params":{"id":"T-1","action":"comment","text":"held"}}),
        true,
    );
    signed_in.store(false, Ordering::Relaxed);
    h.app.account.process_actions();
    h.frames(1);
    let reply = reply.try_recv().expect("the queue answers the refused request");
    assert_eq!(reply["ok"], false, "{reply}");
    assert_eq!(reply["errorDetails"]["code"], "AUTH_REQUIRED", "{reply}");
    assert_eq!(releases.load(Ordering::Relaxed), 1, "the refused request released its held admission");
    h.frames(1);
    assert_eq!(releases.load(Ordering::Relaxed), 1, "nothing is released twice");

    // A request that never took an admission is unaffected by the release.
    let (plain, _turn) = ui::control::test_hold_chat_request(
        &mut h.app,
        "engine.execute",
        json!({"command":"ticket.update","params":{"id":"T-1","action":"comment","text":"held"}}),
        false,
    );
    h.frames(1);
    assert_sign_in(&plain.try_recv().unwrap(), "ticket.update", "a request that was never admitted");
    assert_eq!(releases.load(Ordering::Relaxed), 1, "a request that was never admitted is not released");
}

/// Run one request at the window's dispatch seam, from a chat turn or not.
fn send(h: &mut Harness, method: &str, params: Value, chat: bool) -> Value {
    let (req, _rx) = ControlRequest::trusted_gui(method, params);
    let mut req = if chat { req.in_chat_turn(turn()) } else { req };
    match ui::control::handle(&mut h.app, &egui::Context::default(), &mut req) {
        Outcome::Done(reply) => reply,
        Outcome::Screenshot { .. } => panic!("a command request answered with a screenshot"),
    }
}

/// The open design's stamp, as `expectedDocument` names it.
fn stamp(h: &mut Harness) -> Value {
    let stamp = h.app.session.document_stamp();
    json!({"documentId": stamp.document_id, "revision": stamp.revision.to_string()})
}

/// A real project with legacy tickets, an initialized Work Items repository, one Work Item and
/// its comment history. The whole folder is compared before and after a refused request.
struct ProjectFixture {
    base: PathBuf,
    root: PathBuf,
    design: PathBuf,
}

impl Drop for ProjectFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn project_fixture(label: &str) -> ProjectFixture {
    static N: AtomicUsize = AtomicUsize::new(0);
    let base = std::env::temp_dir().join(format!(
        "intcad-r22-{label}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&base).unwrap();
    let made = intcad_project::project::create(&base, "Bracket", "Bracket").unwrap();
    let plan = intcad_project::work_items::WorkItems::plan_init(made.project.root()).unwrap();
    let store = intcad_project::work_items::WorkItems::apply_init_with_identity(&plan, Some(("R22 Fixture", "r22@example.invalid"))).unwrap();
    let created = store
        .create(intcad_project::work_items::CreateDraft { kind: "goal".into(), title: "Goal".into(), ..Default::default() })
        .unwrap();
    store.comment(&created.item.id, "R22 Fixture", "opened", None).unwrap();
    let person = intcad_project::project::tickets::Person { account: "r22".into(), name: "R22 Fixture".into() };
    let by = intcad_project::project::tickets::Who::of(intcad_project::project::tickets::Actor::Person, Some(&person));
    let limit = intcad_project::project::tickets::Limit::default();
    for title in ["Bracket", "Plate"] {
        intcad_project::project::tickets::create(
            made.project.root(),
            intcad_project::project::tickets::Draft { title: title.into(), ..Default::default() },
            &by,
            &limit,
        )
        .unwrap();
    }
    ProjectFixture { base, root: made.project.root().to_path_buf(), design: made.design }
}

fn project_app(who: Who, project: &ProjectFixture) -> Harness {
    let mut h = app(who);
    h.app.session.path = Some(project.design.to_string_lossy().into_owned());
    h.app.preferences.part_tickets = true;
    h.app.home.open = false;
    h.frames(1);
    h
}

fn git_text(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git").current_dir(root).args(args).output().unwrap();
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Every file under the project (including `.intcad/`; `.git/` is covered by the ref and status
/// readings instead), directories as markers, plus the refs and work-tree status.
#[derive(Debug, PartialEq, Eq)]
struct ProjectEvidence {
    files: BTreeMap<String, Vec<u8>>,
    refs: String,
    status: String,
    head: String,
}

fn project_evidence(project: &ProjectFixture) -> ProjectEvidence {
    fn walk(root: &Path, dir: &Path, files: &mut BTreeMap<String, Vec<u8>>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().collect::<Result<_, _>>().unwrap();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            if dir == root && name == ".git" {
                continue;
            }
            let path = entry.path();
            let relative = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if path.is_dir() {
                files.insert(format!("{relative}/"), Vec::new());
                walk(root, &path, files);
            } else {
                files.insert(relative, std::fs::read(&path).unwrap());
            }
        }
    }
    let mut files = BTreeMap::new();
    walk(&project.root, &project.root, &mut files);
    ProjectEvidence {
        files,
        refs: git_text(&project.root, &["for-each-ref", "--format=%(refname) %(objectname)"]),
        status: git_text(&project.root, &["status", "--porcelain"]),
        head: git_text(&project.root, &["rev-parse", "HEAD"]).trim().to_string(),
    }
}

fn assert_unchanged(project: &ProjectFixture, before: &ProjectEvidence) {
    assert_eq!(project_evidence(project), *before, "a refused request changed the project");
}

/// Every record write the project's command registry classifies as one, with parameters it
/// could run with: (canonical id, spelling sent, params).
fn writes() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("ticket.create", "ticket.create", json!({"title":"Bracket"})),
        ("ticket.draft", "ticket.draft", json!({"title":"Bracket"})),
        ("ticket.edit", "ticket.edit", json!({"id":"T-1","title":"Bracket","why":"clearer"})),
        ("ticket.update", "ticket.update", json!({"id":"T-1","action":"comment","text":"a note"})),
        ("ticket.update", " TICKET.Update ", json!({"id":"T-1","action":"state","to":"done","text":"built and measured"})),
        ("goal.create", "goal.create", json!({"title":"Bracket","request":"make a bracket"})),
        ("goal.update", "goal.update", json!({"id":"G-1","action":"comment","text":"a note"})),
        ("work_item.create", "work_item.create", json!({"kind":"ticket","title":"Bracket"})),
        ("work_item.comment", "work_item.comment", json!({"id":"item","actor":"a","text":"a note"})),
        ("work_item.edit", "work_item.edit", json!({"id":"item","title":"Bracket"})),
        ("work_item.check", "work_item.check", json!({"item":"item","actor":"a","result":"pass"})),
        ("work_item.measure_volume", "work_item.measure_volume", json!({"item":"item","candidate":"c","requirement":"r"})),
        ("work_item.init", "work_item.init", json!({"confirmation":"c"})),
        ("work_item.migrate", "work_item.migrate", json!({"confirmation":"c"})),
        ("work_item.integrate", "work_item.integrate", json!({"source":"a","target":"b"})),
        ("work_item.integrate_cancel", "work_item.integrate_cancel", json!({"integrationId":"i"})),
        ("work_item.integrate_publish", "work_item.integrate_publish", json!({"item":"item","review":"r","expectedTarget":"t"})),
        ("work_item.deliver", "work_item.deliver", json!({"review":"r","item":"item","source":"s","target":"t","expectedTarget":"e","candidate":"c","actor":"a","decision":"approved"})),
        ("work_item.revert", "work_item.revert", json!({"ref":"r","commit":"c"})),
        ("work_item.restore", "work_item.restore", json!({"ref":"r","revision":"c","paths":["p"],"message":"m"})),
        ("work_item.fetch", "work_item.fetch", json!({"remote":"origin"})),
        ("work_item.publish", "work_item.publish", json!({"remote":"origin","refspecs":[],"dryRun":true})),
        ("work_item.commit", "work_item.commit", json!({"message":"Record","changes":[]})),
        ("work_item.recover", "work_item.recover", json!({})),
    ]
}

/// The shapes one command can arrive in: (what, method, envelope).
fn shapes(sent: &str, params: &Value, stamp: &Value) -> Vec<(&'static str, &'static str, Value)> {
    let step = json!({"command": sent, "params": params});
    vec![
        ("execute", "engine.execute", step.clone()),
        ("command alias, id spelling", "command", json!({"id": sent, "params": params})),
        ("execute with expectedDocument", "engine.execute", json!({"command": sent, "params": params, "expectedDocument": stamp})),
        ("batch", "engine.batch", json!({"commands": [{"command":"document.inspect"}, step.clone()]})),
        ("batch with expectedDocument", "engine.batch", json!({"commands": [step.clone()], "expectedDocument": stamp})),
        ("execute of a batch", "engine.execute", json!({"command":"engine.batch","params":{"commands":[step.clone()]}})),
        ("batch of an execute", "engine.batch", json!({"commands":[{"command":"execute","params":step.clone()}]})),
        (
            "batch of an execute of a batch",
            "engine.batch",
            json!({"commands":[{"command":"engine.execute","params":{"command":"batch","params":{"commands":[step.clone()]}}}]}),
        ),
        ("script", "engine.script", json!({"commands": [step.clone()]})),
        ("script as a list", "engine.script", json!([step.clone()])),
        ("bare script", "engine.execute", json!({"command":"script","params":{"commands":[step.clone()]}})),
        ("bare script step in a batch", "engine.batch", json!({"commands":[{"command":"script","params":{"commands":[step.clone()]}}]})),
        ("bare script in a script", "engine.script", json!({"commands":[{"command":"script","params":{"commands":[step]}}]})),
    ]
}

fn assert_sign_in(reply: &Value, command: &str, what: &str) {
    assert_eq!(reply["ok"], false, "{what}: {reply}");
    assert_eq!(reply["error"], SIGN_IN, "{what}: {reply}");
    assert_eq!(reply["errorDetails"]["code"], "AUTH_REQUIRED", "{what}: {reply}");
    assert_eq!(reply["errorDetails"]["message"], SIGN_IN, "{what}: {reply}");
    assert_eq!(reply["errorDetails"]["details"]["command"], command, "{what}: {reply}");
}

#[test]
fn a_signed_in_label_does_not_override_sign_out_flags() {
    let project = project_fixture("revoking-view");
    let mut h = project_app(Who::SignedIn, &project);
    let signed_in = h.app.account.view().clone();
    let before = project_evidence(&project);
    let params = json!({"command":"ticket.update","params":{"id":"T-1","action":"comment","text":"after revocation"}});
    for (reason, view) in [
        ("pending", AccountView { sign_out_pending: true, ..signed_in.clone() }),
        ("recovery", AccountView { sign_out_recovery: true, ..signed_in.clone() }),
        ("cleanup error", AccountView { sign_out_error: Some(RefusalCode::AuthUnavailable), ..signed_in.clone() }),
    ] {
        h.app.account = ui::account::State::with_port(Box::new(Account { view, lifecycle: None }));
        assert_sign_in(&send(&mut h, "engine.execute", params.clone(), true), "ticket.update", reason);
    }
    let view = AccountView { tool_blocked: Some(RefusalCode::CreditsExhausted), ..signed_in };
    h.app.account = ui::account::State::with_port(Box::new(Account { view, lifecycle: None }));
    assert_eq!(send(&mut h, "engine.execute", params, true), unsupported("ticket.update"));
    assert_unchanged(&project, &before);
}

#[test]
fn a_queued_sign_out_refuses_a_record_write_before_the_view_refreshes() {
    let project = project_fixture("sign-out-queued");
    let mut h = project_app(Who::SignedIn, &project);
    let before = project_evidence(&project);
    h.app.account.request(Action::SignOut);
    assert!(h.app.account.view().signed_in);
    let params = json!({"command":"ticket.update","params":{"id":"T-1","action":"comment","text":"sign-out queued"}});
    assert_sign_in(&send(&mut h, "engine.execute", params, true), "ticket.update", "queued sign-out");
    assert_unchanged(&project, &before);
}

#[test]
fn an_account_event_refuses_a_record_write_before_the_window_drains_it() {
    let project = project_fixture("lifecycle-queued");
    let mut h = project_app(Who::SignedIn, &project);
    let before = project_evidence(&project);
    let view = h.app.account.view().clone();
    h.app.account = ui::account::State::with_port(Box::new(Account { view, lifecycle: Some(LifecycleEvent::AccountSwitched) }));
    h.app.account.process_actions();
    assert!(h.app.account.view().signed_in);
    let params = json!({"command":"ticket.update","params":{"id":"T-1","action":"comment","text":"lifecycle queued"}});
    assert_sign_in(&send(&mut h, "engine.execute", params, true), "ticket.update", "queued lifecycle event");
    assert_eq!(h.app.account.take_lifecycle_event(), Some(LifecycleEvent::AccountSwitched));
    assert_unchanged(&project, &before);
}


#[test]
fn a_signed_out_assistant_write_is_refused_in_every_shape_and_changes_nothing() {
    for who in [Who::SignedOut, Who::NoPort, Who::Unnamed] {
        let project = project_fixture(&format!("signed-out-{who:?}"));
        let mut h = project_app(who, &project);
        let stamp = stamp(&mut h);
        let before = project_evidence(&project);
        for (command, sent, params) in writes() {
            for (what, method, envelope) in shapes(sent, &params, &stamp) {
                let reply = send(&mut h, method, envelope, true);
                assert_sign_in(&reply, command, &format!("{who:?}, {sent} {params}, {what}"));
            }
        }
        assert_unchanged(&project, &before);
    }
}

#[test]
fn a_mixed_read_and_write_batch_is_refused_signed_out() {
    let project = project_fixture("mixed-batch");
    let mut h = project_app(Who::SignedOut, &project);
    let before = project_evidence(&project);
    for (command, read) in [("ticket.update", "ticket.list"), ("work_item.commit", "document.inspect")] {
        let steps = json!({"commands":[{"command":read,"params":{}},{"command":command,"params":{}}]});
        let nested = json!({"commands":[{"command":"document.inspect"},{"command":"execute","params":{"command":command,"params":{}}}]});
        for (what, method, envelope) in [
            ("batch", "engine.batch", steps.clone()),
            ("execute of the batch", "engine.execute", json!({"command":"engine.batch","params":steps.clone()})),
            ("script", "engine.script", steps),
            ("batch with a wrapper step", "engine.batch", nested),
        ] {
            assert_sign_in(&send(&mut h, method, envelope, true), command, &format!("{command} in a {what}"));
        }
    }
    assert_unchanged(&project, &before);
}

#[test]
fn a_signed_out_preview_hand_over_is_refused_and_changes_nothing() {
    let project = project_fixture("preview");
    let mut h = project_app(Who::SignedOut, &project);
    let before = project_evidence(&project);
    for (command, sent, params) in writes() {
        let (req, reply) = ControlRequest::trusted_gui("engine.execute", json!({"command":sent,"params":params}));
        ui::agent_chat::test_preview_hand_over(&mut h.app, req.in_chat_turn(turn()));
        let reply = reply.try_recv().expect("the preview answers the refused request");
        assert_sign_in(&reply, command, &format!("preview hand_over, {sent}"));
    }
    assert_unchanged(&project, &before);
}

#[test]
fn deeply_nested_wrappers_are_refused_signed_out() {
    let mut h = app(Who::SignedOut);
    let wrap = |levels: usize| {
        let mut envelope = json!({"command":"ticket.update","params":{"id":"T1","action":"comment","text":"deep"}});
        for _ in 0..levels {
            envelope = json!({"command":"engine.execute","params":envelope});
        }
        envelope
    };
    assert_sign_in(&send(&mut h, "engine.execute", wrap(10), true), "ticket.update", "ten execute wrappers");
    // Past the scan's depth nothing can be proved: refused rather than let through.
    assert_sign_in(&send(&mut h, "engine.execute", wrap(40), true), "command nesting", "forty execute wrappers");
}

fn unsupported(id: &str) -> Value {
    json!({
        "ok":false,
        "error":"This execution path does not support guarded requests.",
        "errorDetails":{"code":"UNSUPPORTED_CAPABILITY","details":{"capability":id},"message":"This execution path does not support guarded requests.","retry":"never"}
    })
}

#[test]
fn a_signed_in_assistant_write_is_held_at_dispatch() {
    let project = project_fixture("signed-in");
    let mut h = project_app(Who::SignedIn, &project);
    let stamp = stamp(&mut h);
    let before = project_evidence(&project);
    for (id, sent, params) in writes() {
        for (what, method, envelope) in shapes(sent, &params, &stamp) {
            assert_eq!(send(&mut h, method, envelope, true), unsupported(id), "{sent}: {what}");
        }
    }
    assert_unchanged(&project, &before);
}

#[test]
fn unmarked_control_and_mcp_forwarded_writes_are_held_at_dispatch() {
    let project = project_fixture("unmarked");
    let mut h = project_app(Who::SignedOut, &project);
    let stamp = stamp(&mut h);
    let before = project_evidence(&project);
    for (id, params) in [
        ("ticket.update", json!({"id":"T-1","action":"comment","text":"a note"})),
        ("ticket.archive", json!({"id":"T-1"})),
    ] {
        for (what, method, envelope) in shapes(id, &params, &stamp) {
            let (control, _) = ControlRequest::trusted_control(method, envelope.clone());
            let (mcp, _) = ControlRequest::trusted_bridge(method, envelope);
            for mut req in [control, mcp] {
                let origin = req.entry_category();
                let Outcome::Done(reply) = ui::control::handle(&mut h.app, &egui::Context::default(), &mut req) else {
                    panic!("expected a refusal");
                };
                assert_eq!(reply, unsupported(id), "{origin:?}, {id}: {what}");
            }
        }
    }
    assert_unchanged(&project, &before);
}

#[test]
fn a_signed_out_assistant_still_reads_tickets_and_work_items() {
    let mut h = app(Who::SignedOut);
    let stamp = stamp(&mut h);
    for (id, params, hints, guarded_unsupported) in [
        ("ticket.list", json!({}), "`view.list`, `joint.list` or `panel.list`", false),
        ("ticket.inspect", json!({"id":"T-1"}), "`document.inspect`, `joint.inspect` or `sketch.inspect`", false),
        ("work_item.list", json!({}), "`contact.list`, `joint.list` or `motion.list`", true),
        ("work_item.inspect", json!({"id":"item"}), "`joint.inspect`, `sketch.inspect` or `timeline.inspect`", true),
        ("work_item.history", json!({"item":"item"}), "", true),
        (
            "work_item.verify_volume",
            json!({"item":"i","current":"c","evidence":"e","event":"v","requirement":"r"}),
            "",
            true,
        ),
        ("work_item.init_preview", json!({}), "", true),
        ("work_item.migrate_preview", json!({}), "", true),
        ("work_item.gate", json!({"goal":"G-1"}), "", false),
        ("work_item.open_decisions", json!({}), "", false),
    ] {
        assert_unknown_today(&mut h, id, &params, hints, id);
        let reply = send(&mut h, "engine.execute", json!({"command":id,"params":params,"expectedDocument":stamp}), true);
        if guarded_unsupported {
            assert_eq!(
                reply,
                json!({
                    "ok":false,
                    "error":"This execution path does not support guarded requests.",
                    "errorDetails":{"code":"UNSUPPORTED_CAPABILITY","details":{"capability":id},"message":"This execution path does not support guarded requests.","retry":"never"}
                }),
                "{id} with expectedDocument"
            );
        } else {
            assert_eq!(reply, json!({"ok":false,"error":unknown_command(id, hints)}), "{id} with expectedDocument");
        }
    }
    // A design command is not a project record either.
    let reply = send(&mut h, "engine.execute", json!({"command":"document.inspect"}), true);
    assert_eq!(reply["ok"], true, "{reply}");
}

/// The window's queue, as the control channel and the chat's tools reach it: admitted (and so
/// refused) before the cursor, the loader or an off-thread copy can take the request.
fn queued(who: Who, envelope: Value) -> Value {
    let mut h = Harness::new();
    let (tx, rx) = std::sync::mpsc::channel();
    let app = std::mem::replace(&mut h.app, ui::SolveApp::new(solidcraft_engine::Session::default(), ui::Services::default()));
    h.app = app.with_control(rx);
    install(&mut h.app, who);
    let (req, reply) = ControlRequest::trusted_gui("engine.execute", envelope);
    tx.send(req.in_chat_turn(turn())).unwrap();
    for _ in 0..30 {
        h.frames(1);
        if let Ok(reply) = reply.try_recv() {
            return reply;
        }
    }
    panic!("the queued request was not answered");
}

#[test]
fn the_window_queue_refuses_a_signed_out_assistant_write_at_admission() {
    let envelope = json!({"command":"ticket.update","params":{"id":"T1","action":"state","to":"blocked","text":"waiting"}});
    assert_sign_in(&queued(Who::SignedOut, envelope.clone()), "ticket.update", "queued, signed out");
    assert_eq!(
        queued(Who::SignedIn, envelope),
        unsupported("ticket.update"),
        "queued, signed in: the window holds record writes"
    );
}

#[test]
fn the_panel_write_rule_is_unchanged() {
    let mut h = app(Who::SignedIn);
    assert!(h.app.preferences.part_tickets);
    assert!(ui::save_job::panel_write_allowed(&mut h.app), "signed in with Tickets on: the panel may write");
    h.app.preferences.part_tickets = false;
    assert!(!ui::save_job::panel_write_allowed(&mut h.app), "Tickets off: no panel write");
    for who in [Who::NoPort, Who::SignedOut, Who::Unnamed] {
        let mut h = app(who);
        assert!(!ui::save_job::panel_write_allowed(&mut h.app), "{who:?}: no panel write");
    }
}



/// The unknown command the engine answers for `id` (the one a read or a passed-through write
/// has today), suggestions included.
fn unknown_command(id: &str, hints: &str) -> String {
    if hints.is_empty() { format!("unknown command `{id}`") } else { format!("unknown command `{id}` (did you mean {hints}?)") }
}

/// The exact reply today for `id` in each unguarded shape: the unknown-command diagnostic the
/// engine gives before any project route exists.
fn assert_unknown_today(h: &mut Harness, id: &str, params: &Value, hints: &str, what: &str) {
    let error = unknown_command(id, hints);
    let execute = json!({"command":id,"params":params});
    assert_eq!(send(h, "engine.execute", execute.clone(), true), json!({"ok":false,"error":error}), "{what}: execute");
    assert_eq!(
        send(h, "engine.batch", json!({"commands":[{"command":"document.inspect"},execute.clone()]}), true),
        json!({"ok":true,"result":{"completed":0,"failed":{"command":id,"error":error,"index":1},"not_run":[0,1],"note":"nothing was run: the batch was checked before its first step","results":[],"rolled_back":false,"undone":0}}),
        "{what}: batch"
    );
    assert_eq!(
        send(h, "engine.script", json!({"commands":[execute]}), true),
        json!({"ok":false,"error":format!("step 1 ({id}): {error}")}),
        "{what}: script"
    );
}

#[test]
fn unknown_record_ids_are_writes_in_every_shape() {
    for who in [Who::SignedOut, Who::NoPort, Who::Unnamed] {
        let mut h = app(who);
        let stamp = stamp(&mut h);
        for (command, sent) in [
            ("ticket.archive", "ticket.archive"),
            ("goal.archive", "goal.archive"),
            ("work_item.archive", "work_item.archive"),
            ("work_item.new_write", "work_item.new_write"),
            ("ticket.archive", " TICKET.Archive "),
        ] {
            for (what, method, envelope) in shapes(sent, &json!({}), &stamp) {
                assert_sign_in(&send(&mut h, method, envelope, true), command, &format!("{who:?}, {command} via {what}"));
            }
        }
    }
}

#[test]
fn bare_script_wrappers_find_record_writes() {
    let mut h = app(Who::SignedOut);
    let cases = [
        ("ticket.archive", "engine.execute", json!({"command":"script","params":{"commands":[{"command":"ticket.archive","params":{}}]}})),
        (
            "goal.archive",
            "engine.execute",
            json!({"command":"engine.execute","params":{"command":"script","params":{"commands":[{"command":"goal.archive","params":{}}]}}}),
        ),
        (
            "work_item.new_write",
            "engine.batch",
            json!({"commands":[{"command":"script","params":{"commands":[{"command":"work_item.new_write","params":{}}]}}]}),
        ),
    ];
    for (command, method, envelope) in cases {
        assert_sign_in(&send(&mut h, method, envelope, true), command, "bare script");
    }
}

#[test]
fn record_reads_stay_open_signed_out_with_todays_exact_outcome() {
    let mut h = app(Who::SignedOut);
    for (id, params, hints) in [
        ("ticket.list", json!({}), "`view.list`, `joint.list` or `panel.list`"),
        ("ticket.inspect", json!({"id":"T-1"}), "`document.inspect`, `joint.inspect` or `sketch.inspect`"),
        ("work_item.list", json!({}), "`contact.list`, `joint.list` or `motion.list`"),
        ("work_item.inspect", json!({"id":"item"}), "`joint.inspect`, `sketch.inspect` or `timeline.inspect`"),
        ("work_item.history", json!({"item":"item"}), ""),
        (
            "work_item.verify_volume",
            json!({"item":"i","current":"c","evidence":"e","event":"v","requirement":"r"}),
            "",
        ),
        ("work_item.init_preview", json!({}), ""),
        ("work_item.migrate_preview", json!({}), ""),
        ("work_item.gate", json!({"goal":"G-1"}), ""),
        ("work_item.open_decisions", json!({}), ""),
    ] {
        assert_unknown_today(&mut h, id, &params, hints, id);
    }
}

#[test]
fn non_record_prefixes_are_not_writes() {
    let mut h = app(Who::SignedOut);
    for (id, hints) in [("tickets.archive", ""), ("project.archive", ""), ("workitems.archive", "")] {
        assert_unknown_today(&mut h, id, &json!({}), hints, id);
    }
}
