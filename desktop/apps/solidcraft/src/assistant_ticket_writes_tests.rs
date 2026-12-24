//! Tickets is shown by default. The window holds record writes from all command origins,
//! with an earlier sign-in refusal for signed-out Assistant turns. Exercise synchronous
//! dispatch, the window queue, and the preview copy on projects with real Git history.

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

pub(super) fn sign_in_fixture(app: &mut ui::SolveApp) {
    install(app, Who::SignedIn);
}

pub(super) fn stamp_tickets_message(app: &mut ui::SolveApp, mut action: Value) -> String {
    if action.get("activation").is_none() {
        action["activation"] = ui::tickets::test_page_activation(app).into();
    }
    action.to_string()
}

fn app(who: Who) -> Harness {
    let mut h = Harness::new();
    h.app.preferences.unreleased_features = true;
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

#[test]
fn a_cancelled_held_request_releases_its_admission_once() {
    let project = project_fixture("cancelled-held");
    let mut h = project_app(Who::SignedIn, &project);
    let releases = install_admission(&mut h.app);
    let expected = stamp(&mut h);
    let (reply, turn) = ui::control::test_hold_chat_request(
        &mut h.app,
        "engine.execute",
        json!({"command":"ticket.list","params":{},"expectedDocument":expected}),
        true,
    );
    turn.store(false, Ordering::Relaxed);
    let reply = without_project_changes(&project, || {
        h.frames(1);
        reply.try_recv().expect("the queue answers the cancelled request")
    });
    assert_eq!(reply["ok"], false, "{reply}");
    assert_eq!(reply["errorDetails"]["code"], "CANCELLED", "{reply}");
    assert_eq!(releases.load(Ordering::Relaxed), 1, "the refused request released its held admission");
    h.frames(1);
    assert_eq!(releases.load(Ordering::Relaxed), 1, "nothing is released twice");
}

#[test]
fn a_stale_document_before_the_held_pop_releases_the_admission_once() {
    let project = project_fixture("stale-held");
    let mut h = project_app(Who::SignedIn, &project);
    let releases = install_admission(&mut h.app);
    let expected = stamp(&mut h);
    let (reply, _turn) = ui::control::test_hold_chat_request(
        &mut h.app,
        "engine.execute",
        json!({"command":"document.inspect","expectedDocument":expected}),
        true,
    );
    h.app.run("solid.box", json!({"length":2,"width":3,"height":4})).unwrap();
    let current = stamp(&mut h);
    let reply = without_project_changes(&project, || {
        h.frames(1);
        reply.try_recv().expect("the queue answers the refused request")
    });
    let error = "The document changed before this write could apply.";
    assert_eq!(reply, json!({
        "ok":false,"error":error,
        "errorDetails":{"code":"STALE_DOCUMENT","message":error,"details":{"expected":expected,"current":current},"retry":"never"}
    }));
    assert_eq!(releases.load(Ordering::Relaxed), 1, "the refused request released its held admission");
    h.frames(1);
    assert_eq!(releases.load(Ordering::Relaxed), 1, "nothing is released twice");

    // A request that never took an admission is unaffected by the release.
    let plain = without_project_changes(&project, || {
        let (plain, _turn) = ui::control::test_hold_chat_request(
            &mut h.app,
            "engine.execute",
            json!({"command":"ticket.update","params":{"id":"T-1","action":"comment","text":"held"}}),
            false,
        );
        h.frames(1);
        plain.try_recv().unwrap()
    });
    assert_eq!(plain, unsupported("ticket.update"));
    assert_eq!(releases.load(Ordering::Relaxed), 1, "a request that was never admitted is not released");
}

/// Run one request at the window's dispatch seam, from a chat turn or not.
fn send(h: &mut Harness, method: &str, params: Value, chat: bool) -> Value {
    let (req, _rx) = ControlRequest::trusted_gui(method, params);
    dispatch(h, if chat { req.in_chat_turn(turn()) } else { req })
}

fn dispatch(h: &mut Harness, mut req: ControlRequest) -> Value {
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
    item: intcad_project::work_items::Created,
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
    let actor = intcad_project::work_items::Actor::human("R22 Fixture").unwrap();
    let created = store
        .create_as(&actor, intcad_project::work_items::CreateDraft { kind: "goal".into(), title: "Goal".into(), ..Default::default() })
        .unwrap();
    store.comment(&created.item.id, &actor, "opened", None).unwrap();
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
    intcad_project::project::tickets::create_goal(
        made.project.root(),
        intcad_project::project::tickets::NewGoal { title: "Bracket goal".into(), request: "Make a bracket".into(), ..Default::default() },
        &by,
    )
    .unwrap();
    git_text(made.project.root(), &["remote", "add", "origin", "."]);
    ProjectFixture { base, root: made.project.root().to_path_buf(), design: made.design, item: created }
}

fn project_app(who: Who, project: &ProjectFixture) -> Harness {
    let mut h = app(who);
    h.app.session.path = Some(project.design.to_string_lossy().into_owned());
    h.app.preferences.part_tickets = true;
    h.app.preferences.unreleased_features = true;
    h.app.home.open = false;
    h.frames(1);
    h
}

fn git_text(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git").current_dir(root).args(args).output().unwrap();
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct ProjectEvidence {
    files: BTreeMap<String, Vec<u8>>,
    private_hashes: BTreeMap<String, String>,
    refs: String,
    status: String,
    head: String,
    symbolic_head: String,
}

pub(super) fn project_evidence(root: &Path) -> ProjectEvidence {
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
    walk(root, root, &mut files);
    let git = root.join(".git");
    let mut private_files = BTreeMap::new();
    for name in ["index", "config"] {
        let path = git.join(name);
        if path.is_file() {
            private_files.insert(name.to_string(), std::fs::read(path).unwrap());
        }
    }
    let work_items = git.join("intcad-work-items");
    if work_items.is_dir() {
        private_files.insert("intcad-work-items/".to_string(), Vec::new());
        walk(&git, &work_items, &mut private_files);
    }
    ProjectEvidence {
        files,
        private_hashes: private_files.into_iter().map(|(path, bytes)| (path, intcad_project::work_items::test_sha256(&bytes))).collect(),
        refs: git_text(root, &["for-each-ref", "--format=%(refname) %(objectname)"]),
        status: git_text(root, &["--no-optional-locks", "status", "--porcelain"]),
        head: git_text(root, &["rev-parse", "HEAD"]).trim().to_string(),
        symbolic_head: git_text(root, &["symbolic-ref", "HEAD"]).trim().to_string(),
    }
}

#[track_caller]
fn without_project_changes<T>(project: &ProjectFixture, request: impl FnOnce() -> T) -> T {
    let before = project_evidence(&project.root);
    let result = request();
    assert_eq!(project_evidence(&project.root), before, "a command request changed the project");
    result
}

#[path = "tickets_signed_out_tests.rs"]
mod tickets_signed_out_tests;

/// Every record write the project's command registry classifies as one, with parameters it
/// could run with: (canonical id, spelling sent, params).
fn writes(project: &ProjectFixture) -> Vec<(&'static str, &'static str, Value)> {
    use intcad_project::work_items::{Git, Link, WorkItems, action::commit_on_ref, format, integrate::Integration, migrate};

    let root = &project.root;
    let item = &project.item.item.id;
    let task = &project.item.branch;
    let main = git_text(root, &["symbolic-ref", "HEAD"]);
    let main = main.trim();
    let design = project.design.file_name().unwrap().to_str().unwrap();
    let head = git_text(root, &["rev-parse", "HEAD"]);
    let head = head.trim();
    let git = Git::open(root).unwrap();
    let source = "refs/heads/work/fixture-contribution";
    let requirement = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
    let mut rule = format::Item::new(requirement.into(), "requirement", "Bracket volume limit".into());
    rule.extra.insert("volume_limit".into(), json!({"path":design,"max_mm3":20.0}));
    let mut linked = project.item.item.clone();
    linked.links.push(Link { rel: "requires".into(), id: requirement.into(), extra: Default::default() });
    commit_on_ref(
        &git, source, Some(task),
        &[
            (format::Item::path(requirement), Some(format::item_bytes(&rule).unwrap())),
            (format::Item::path(item), Some(format::item_bytes(&linked).unwrap())),
        ],
        "Contribute a volume requirement", true,
    ).unwrap();
    let actor = intcad_project::work_items::Actor::human("R22 Fixture").unwrap();
    let review = Integration::start(root, source, task).unwrap().finish_review(Some(item), &actor, "Review the task contribution").unwrap();
    let pending = Integration::start(root, source, task).unwrap().checkpoint().unwrap();
    let delivery = Integration::start(root, task, main).unwrap().finish_review(Some(item), &actor, "Review delivery to main").unwrap();
    let init = WorkItems::plan_init(root).unwrap().confirmation().unwrap();
    let migration = serde_json::to_value(migrate::preview(root).unwrap()).unwrap();
    vec![
        ("ticket.create", "ticket.create", json!({"title":"Bracket"})),
        ("ticket.draft", "ticket.draft", json!({"title":"Bracket"})),
        ("ticket.edit", "ticket.edit", json!({"id":"T-1","title":"Bracket","why":"clearer"})),
        ("ticket.update", "ticket.update", json!({"id":"T-1","action":"comment","text":"a note"})),
        ("ticket.update", " TICKET.Update ", json!({"id":"T-1","action":"state","to":"done","text":"built and measured"})),
        ("goal.create", "goal.create", json!({"title":"Bracket","request":"make a bracket"})),
        ("goal.update", "goal.update", json!({"id":"G-1","action":"comment","text":"a note"})),
        ("work_item.create", "work_item.create", json!({"kind":"ticket","title":"Bracket"})),
        ("work_item.comment", "work_item.comment", json!({"id":item,"actor":"Fixture reviewer","text":"a note"})),
        ("work_item.edit", "work_item.edit", json!({"id":item,"title":"Bracket"})),
        ("work_item.check", "work_item.check", json!({"item":item,"actor":"Fixture reviewer","paths":[design],"result":"pass"})),
        ("work_item.measure_volume", "work_item.measure_volume", json!({"item":item,"candidate":review.commit,"requirement":requirement})),
        ("work_item.init", "work_item.init", json!({"confirmation":init})),
        ("work_item.migrate", "work_item.migrate", json!({"confirmation":migration["confirmation"]})),
        ("work_item.integrate", "work_item.integrate", json!({"source":source,"target":task,"item":item})),
        ("work_item.integrate_cancel", "work_item.integrate_cancel", json!({"integrationId":pending})),
        ("work_item.integrate_publish", "work_item.integrate_publish", json!({"item":item,"review":review.review,"expectedTarget":review.target})),
        ("work_item.deliver", "work_item.deliver", json!({"review":delivery.review,"item":item,"source":delivery.source,"target":main,"expectedTarget":delivery.target,"candidate":delivery.tree,"actor":"Fixture reviewer","decision":"approved"})),
        ("work_item.revert", "work_item.revert", json!({"ref":task,"commit":git.resolve(task).unwrap()})),
        ("work_item.restore", "work_item.restore", json!({"ref":main,"revision":head,"paths":[design],"message":"Restore the baseline design"})),
        ("work_item.fetch", "work_item.fetch", json!({"remote":"origin"})),
        ("work_item.publish", "work_item.publish", json!({"remote":"origin","refspecs":[format!("{task}:{task}")]})),
        ("work_item.commit", "work_item.commit", json!({"message":"Record the bracket decision","changes":[{"path":"decision.txt","text":"Build a bracket."}]})),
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
    assert_eq!(reply, &json!({
        "ok":false,
        "error":SIGN_IN,
        "errorDetails":{"code":"AUTH_REQUIRED","message":SIGN_IN,"details":{"command":command},"retry":"never"}
    }), "{what}");
}

#[test]
fn a_signed_in_label_does_not_override_sign_out_flags() {
    let project = project_fixture("revoking-view");
    let mut h = project_app(Who::SignedIn, &project);
    let signed_in = h.app.account.view().clone();
    let params = json!({"command":"ticket.update","params":{"id":"T-1","action":"comment","text":"after revocation"}});
    for (reason, view) in [
        ("pending", AccountView { sign_out_pending: true, ..signed_in.clone() }),
        ("recovery", AccountView { sign_out_recovery: true, ..signed_in.clone() }),
        ("cleanup error", AccountView { sign_out_error: Some(RefusalCode::AuthUnavailable), ..signed_in.clone() }),
    ] {
        h.app.account = ui::account::State::with_port(Box::new(Account { view, lifecycle: None }));
        let reply = without_project_changes(&project, || send(&mut h, "engine.execute", params.clone(), true));
        assert_sign_in(&reply, "ticket.update", reason);
    }
    let view = AccountView { tool_blocked: Some(RefusalCode::CreditsExhausted), ..signed_in };
    h.app.account = ui::account::State::with_port(Box::new(Account { view, lifecycle: None }));
    assert_eq!(without_project_changes(&project, || send(&mut h, "engine.execute", params, true)), unsupported("ticket.update"));
}

#[test]
fn a_queued_sign_out_refuses_a_record_write_before_the_view_refreshes() {
    let project = project_fixture("sign-out-queued");
    let mut h = project_app(Who::SignedIn, &project);
    h.app.account.request(Action::SignOut);
    assert!(h.app.account.view().signed_in);
    let params = json!({"command":"ticket.update","params":{"id":"T-1","action":"comment","text":"sign-out queued"}});
    let reply = without_project_changes(&project, || send(&mut h, "engine.execute", params, true));
    assert_sign_in(&reply, "ticket.update", "queued sign-out");
}

#[test]
fn an_account_event_refuses_a_record_write_before_the_window_drains_it() {
    let project = project_fixture("lifecycle-queued");
    let mut h = project_app(Who::SignedIn, &project);
    let view = h.app.account.view().clone();
    h.app.account = ui::account::State::with_port(Box::new(Account { view, lifecycle: Some(LifecycleEvent::AccountSwitched) }));
    h.app.account.process_actions();
    assert!(h.app.account.view().signed_in);
    let params = json!({"command":"ticket.update","params":{"id":"T-1","action":"comment","text":"lifecycle queued"}});
    let reply = without_project_changes(&project, || send(&mut h, "engine.execute", params, true));
    assert_sign_in(&reply, "ticket.update", "queued lifecycle event");
    assert_eq!(h.app.account.take_lifecycle_event(), Some(LifecycleEvent::AccountSwitched));
}


#[test]
fn a_signed_out_assistant_write_is_refused_in_every_shape_and_changes_nothing() {
    for who in [Who::SignedOut, Who::NoPort, Who::Unnamed] {
        let project = project_fixture(&format!("signed-out-{who:?}"));
        let mut h = project_app(who, &project);
        let stamp = stamp(&mut h);
        for (command, sent, params) in writes(&project) {
            for (what, method, envelope) in shapes(sent, &params, &stamp) {
                let reply = without_project_changes(&project, || send(&mut h, method, envelope, true));
                assert_sign_in(&reply, command, &format!("{who:?}, {sent} {params}, {what}"));
            }
        }
    }
}

#[test]
fn a_mixed_read_and_write_batch_is_refused_signed_out() {
    let project = project_fixture("mixed-batch");
    let mut h = project_app(Who::SignedOut, &project);
    for (command, params, read) in [
        ("ticket.update", json!({"id":"T-1","action":"comment","text":"Do not record this"}), "ticket.list"),
        ("work_item.commit", json!({"message":"Record","changes":[{"path":"decision.txt","text":"Build a bracket."}]}), "document.inspect"),
    ] {
        let steps = json!({"commands":[{"command":read,"params":{}},{"command":command,"params":params}]});
        let nested = json!({"commands":[{"command":"document.inspect"},{"command":"execute","params":{"command":command,"params":params}}]});
        for (what, method, envelope) in [
            ("batch", "engine.batch", steps.clone()),
            ("execute of the batch", "engine.execute", json!({"command":"engine.batch","params":steps.clone()})),
            ("script", "engine.script", steps),
            ("batch with a wrapper step", "engine.batch", nested),
        ] {
            let reply = without_project_changes(&project, || send(&mut h, method, envelope, true));
            assert_sign_in(&reply, command, &format!("{command} in a {what}"));
        }
    }
}

#[test]
fn a_signed_out_preview_hand_over_is_refused_and_changes_nothing() {
    let project = project_fixture("preview");
    let mut h = project_app(Who::SignedOut, &project);
    for (command, sent, params) in writes(&project) {
        let (req, reply) = ControlRequest::trusted_gui("engine.execute", json!({"command":sent,"params":params}));
        let reply = without_project_changes(&project, || {
            ui::agent_chat::test_preview_hand_over(&mut h.app, req.in_chat_turn(turn()));
            reply.try_recv().expect("the preview answers the refused request")
        });
        assert_sign_in(&reply, command, &format!("preview hand_over, {sent}"));
    }
}

#[test]
fn deeply_nested_wrappers_are_refused_signed_out() {
    let project = project_fixture("depth-limit");
    let mut h = project_app(Who::SignedOut, &project);
    let wrap = |levels: usize| {
        let mut envelope = json!({"command":"ticket.update","params":{"id":"T-1","action":"comment","text":"deep"}});
        for _ in 0..levels {
            envelope = json!({"command":"engine.execute","params":envelope});
        }
        envelope
    };
    for (levels, command) in [(10, "ticket.update"), (40, "command nesting")] {
        let request = wrap(levels);
        let reply = without_project_changes(&project, || send(&mut h, "engine.execute", request.clone(), true));
        assert_sign_in(&reply, command, &format!("{levels} execute wrappers"));
        let (req, _) = ControlRequest::trusted_control("engine.execute", request);
        assert_eq!(without_project_changes(&project, || dispatch(&mut h, req)), unsupported(command));
    }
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
    let mut cases = writes(&project);
    cases.push(("ticket.archive", " TICKET.Archive ", json!({"id":"T-1"})));
    for (id, sent, params) in cases {
        for (what, method, envelope) in shapes(sent, &params, &stamp) {
            let reply = without_project_changes(&project, || send(&mut h, method, envelope, true));
            assert_eq!(reply, unsupported(id), "{sent}: {what}");
        }
    }
}

#[test]
fn unmarked_control_and_mcp_forwarded_writes_are_held_at_dispatch() {
    let project = project_fixture("unmarked");
    let mut h = project_app(Who::SignedOut, &project);
    let stamp = stamp(&mut h);
    for (id, params) in [
        ("ticket.update", json!({"id":"T-1","action":"comment","text":"a note"})),
        ("ticket.archive", json!({"id":"T-1"})),
    ] {
        for (what, method, envelope) in shapes(id, &params, &stamp) {
            let (control, _) = ControlRequest::trusted_control(method, envelope.clone());
            let (mcp, _) = ControlRequest::trusted_bridge(method, envelope);
            for req in [control, mcp] {
                let origin = req.entry_category();
                let reply = without_project_changes(&project, || dispatch(&mut h, req));
                assert_eq!(reply, unsupported(id), "{origin:?}, {id}: {what}");
            }
        }
    }
}

#[test]
fn a_record_read_keeps_its_dispatch_reply_across_origins_and_wrappers() {
    let project = project_fixture("read-origins");
    let mut signed_out = project_app(Who::SignedOut, &project);
    let mut signed_in = project_app(Who::SignedIn, &project);
    for h in [&mut signed_out, &mut signed_in] {
        let stamp = stamp(h);
        for (what, method, envelope) in shapes("ticket.list", &json!({}), &stamp) {
            // The Engine is still the endpoint for an Assistant read; no desktop project
            // executor exists. Compare the full reply with the Engine's independent outcome.
            let mut engine = solidcraft_engine::Session::default();
            let expected = match method {
                "engine.execute" | "command" => {
                    let id = envelope["command"].as_str().or_else(|| envelope["id"].as_str()).unwrap();
                    let error = engine.execute(id, &envelope["params"]).unwrap_err().to_string();
                    json!({"ok":false,"error":error})
                }
                "engine.batch" => {
                    let steps = envelope["commands"].as_array().unwrap();
                    let refusal = solidcraft_engine::batch_preflight::check(steps, engine.param_check, &["view.pick"]).unwrap();
                    let mut expected = json!({"ok":true,"result":refusal.reply(steps.len())});
                    if envelope.get("expectedDocument").is_some() {
                        expected["documentStamp"] = stamp.clone();
                    }
                    expected
                }
                "engine.script" => json!({"ok":false,"error":engine.run_script(&envelope).unwrap_err().to_string()}),
                _ => unreachable!("{method}"),
            };
            let reply = without_project_changes(&project, || send(h, method, envelope.clone(), true));
            assert_eq!(reply, expected, "Assistant, {what}");

            let (control, _) = ControlRequest::trusted_control(method, envelope.clone());
            let (mcp, _) = ControlRequest::trusted_bridge(method, envelope);
            let error = if method == "engine.script" || what == "execute of a batch" {
                "controlled script execution has no enforced safe-stop yet; run the steps separately"
            } else {
                "this controlled entry has no verified safe-stop bound"
            };
            for req in [control, mcp] {
                let origin = req.entry_category();
                assert_eq!(
                    without_project_changes(&project, || dispatch(h, req)),
                    json!({"ok":false,"error":error,"errorDetails":{"code":"UnsafeToStart","retry":"never"}}),
                    "{origin:?}, {what}",
                );
            }
        }
    }
}

#[test]
fn a_signed_out_assistant_still_reads_tickets_and_work_items() {
    let project = project_fixture("assistant-reads");
    let mut h = project_app(Who::SignedOut, &project);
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
        ("work_item.gate", json!({"goal":"G-1"}), "", true),
        ("work_item.open_decisions", json!({}), "", true),
    ] {
        assert_unknown_today(&project, &mut h, id, &params, hints, id);
        let reply = without_project_changes(&project, || {
            send(&mut h, "engine.execute", json!({"command":id,"params":params,"expectedDocument":stamp}), true)
        });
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
fn queued(project: &ProjectFixture, who: Who, envelope: Value) -> Value {
    let mut h = project_app(who, project);
    let (tx, rx) = std::sync::mpsc::channel();
    let app = std::mem::replace(&mut h.app, ui::SolveApp::new(solidcraft_engine::Session::default(), ui::Services::default()));
    h.app = app.with_control(rx);
    without_project_changes(project, || {
        let (req, reply) = ControlRequest::trusted_gui("engine.execute", envelope);
        tx.send(req.in_chat_turn(turn())).unwrap();
        for _ in 0..30 {
            h.frames(1);
            if let Ok(reply) = reply.try_recv() {
                return reply;
            }
        }
        panic!("the queued request was not answered");
    })
}

#[test]
fn the_window_queue_refuses_a_signed_out_assistant_write_at_admission() {
    let project = project_fixture("queued");
    let envelope = json!({"command":"ticket.update","params":{"id":"T-1","action":"state","to":"blocked","text":"waiting"}});
    assert_sign_in(&queued(&project, Who::SignedOut, envelope.clone()), "ticket.update", "queued, signed out");
    assert_eq!(
        queued(&project, Who::SignedIn, envelope),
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



/// The unknown command the engine answers for a read before a project route exists.
fn unknown_command(id: &str, hints: &str) -> String {
    if hints.is_empty() { format!("unknown command `{id}`") } else { format!("unknown command `{id}` (did you mean {hints}?)") }
}

/// The exact reply today for `id` in each unguarded shape: the unknown-command diagnostic the
/// engine gives before any project route exists.
fn assert_unknown_today(project: &ProjectFixture, h: &mut Harness, id: &str, params: &Value, hints: &str, what: &str) {
    let error = unknown_command(id, hints);
    let execute = json!({"command":id,"params":params});
    let mut request = |method, envelope| without_project_changes(project, || send(h, method, envelope, true));
    assert_eq!(request("engine.execute", execute.clone()), json!({"ok":false,"error":error}), "{what}: execute");
    assert_eq!(
        request("engine.batch", json!({"commands":[{"command":"document.inspect"},execute.clone()]})),
        json!({"ok":true,"result":{"completed":0,"failed":{"command":id,"error":error,"index":1},"not_run":[0,1],"note":"nothing was run: the batch was checked before its first step","results":[],"rolled_back":false,"undone":0}}),
        "{what}: batch"
    );
    assert_eq!(
        request("engine.script", json!({"commands":[execute]})),
        json!({"ok":false,"error":format!("step 1 ({id}): {error}")}),
        "{what}: script"
    );
}

#[test]
fn unknown_record_ids_are_writes_in_every_shape() {
    let project = project_fixture("unknown-record");
    for who in [Who::SignedOut, Who::NoPort, Who::Unnamed] {
        let mut h = project_app(who, &project);
        let stamp = stamp(&mut h);
        for (command, sent) in [
            ("ticket.archive", "ticket.archive"),
            ("goal.archive", "goal.archive"),
            ("work_item.archive", "work_item.archive"),
            ("work_item.new_write", "work_item.new_write"),
            ("ticket.archive", " TICKET.Archive "),
        ] {
            for (what, method, envelope) in shapes(sent, &json!({}), &stamp) {
                let reply = without_project_changes(&project, || send(&mut h, method, envelope, true));
                assert_sign_in(&reply, command, &format!("{who:?}, {command} via {what}"));
            }
        }
    }
}

#[test]
fn bare_script_wrappers_find_record_writes() {
    let project = project_fixture("bare-script");
    let mut h = project_app(Who::SignedOut, &project);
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
        let reply = without_project_changes(&project, || send(&mut h, method, envelope, true));
        assert_sign_in(&reply, command, "bare script");
    }
}

#[test]
fn record_reads_stay_open_signed_out_with_todays_exact_outcome() {
    let project = project_fixture("signed-out-reads");
    let mut h = project_app(Who::SignedOut, &project);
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
        assert_unknown_today(&project, &mut h, id, &params, hints, id);
    }
}

#[test]
fn non_record_prefixes_are_not_writes() {
    let project = project_fixture("non-record");
    let mut h = project_app(Who::SignedOut, &project);
    for (id, hints) in [("tickets.archive", ""), ("project.archive", ""), ("workitems.archive", "")] {
        assert_unknown_today(&project, &mut h, id, &json!({}), hints, id);
    }
}

#[test]
fn ui_start_holds_record_writes_before_billing() {
    let project = project_fixture("ui-start-hold");
    let mut h = project_app(Who::SignedOut, &project);
    let params = json!({"command":" Work_Item.Recover "});
    let (request, _) = ControlRequest::trusted_control("ui.start", params.clone());
    assert_eq!(without_project_changes(&project, || dispatch(&mut h, request)), unsupported("work_item.recover"));
    let reply = without_project_changes(&project, || send(&mut h, "ui.start", params, true));
    assert_sign_in(&reply, "work_item.recover", "signed-out ui.start");
}

#[test]
fn the_runner_itself_holds_record_writes() {
    let project = project_fixture("runner-hold");
    let mut h = project_app(Who::SignedIn, &project);
    let reply = without_project_changes(&project, || h.app.run(" TICKET.Update ", json!({"id":"T-1","action":"comment","text":"hold this"})));
    assert_eq!(reply.unwrap_err(), "This execution path does not support guarded requests.");
    assert!(h.app.run("solid.box", json!({"length":2,"width":3,"height":4})).is_ok());
}

#[test]
fn a_substituted_batch_step_is_held_at_execution() {
    let project = project_fixture("substituted-batch");
    let mut h = project_app(Who::SignedIn, &project);
    let reply = without_project_changes(&project, || ui::control::disposal_test::substituted_step(&mut h.app, "engine.batch", "ticket.archive"));
    assert_eq!(reply["result"]["failed"]["error"], "This execution path does not support guarded requests.");
}

#[test]
fn a_substituted_script_step_is_held_at_execution() {
    let project = project_fixture("substituted-script");
    let mut h = project_app(Who::SignedIn, &project);
    let reply = without_project_changes(&project, || ui::control::disposal_test::substituted_step(&mut h.app, "engine.script", "ticket.archive"));
    assert_eq!(reply, unsupported("ticket.archive"));
}

#[test]
fn a_substituted_preview_step_is_held_when_accepted() {
    let project = project_fixture("substituted-preview");
    let mut h = project_app(Who::SignedIn, &project);
    let before = stamp(&mut h);
    let error = without_project_changes(&project, || ui::agent_chat::review::test_accept_substituted_step(&mut h.app, "ticket.archive")).unwrap_err();
    assert!(error.contains("This execution path does not support guarded requests."), "{error}");
    assert_eq!(stamp(&mut h)["documentId"], before["documentId"]);
}

mod disposal {
    use super::*;
    use intcad_entitlement::BillingResult;
    use std::sync::Mutex;
    use ui::control::disposal_test as seam;

    #[derive(Clone, Default)]
    struct Authority {
        operations: Arc<Mutex<BTreeMap<String, OperationStatus>>>,
        releases: Arc<AtomicUsize>,
    }

    impl AccountService for Authority {
        fn status(&self) -> Result<Availability, Refusal> {
            HeldOperations.status()
        }

        fn authorize(&mut self, scope: &AuthenticatedHostScope, capability: Capability) -> Result<Grant, Refusal> {
            HeldOperations.authorize(scope, capability)
        }

        fn begin(
            &mut self,
            _: &AuthenticatedHostScope,
            operation: &OperationId,
            capability: Capability,
            _: EntryCategory,
        ) -> Result<Admission, Refusal> {
            assert!(self.operations.lock().unwrap().insert(operation.as_str().into(), OperationStatus::Held).is_none());
            let grant = Grant::from_server(GrantId::new("fixture_release"), capability, MonotonicInstant::from_millis(60_000));
            Ok(Admission::NewlyAdmitted { operation: operation.clone(), grant })
        }

        fn operation(&self, _: &AuthenticatedHostScope, operation: &OperationId) -> Result<OperationStatus, Refusal> {
            Ok(self.operations.lock().unwrap().get(operation.as_str()).copied().unwrap_or(OperationStatus::Held))
        }

        fn finalize(
            &mut self,
            _: &AuthenticatedHostScope,
            operation: &OperationId,
            result: BillingResult,
        ) -> Result<OperationStatus, Refusal> {
            assert_eq!(result, BillingResult::FailedNoEffect);
            self.releases.fetch_add(1, Ordering::Relaxed);
            self.operations.lock().unwrap().insert(operation.as_str().into(), OperationStatus::Released);
            Ok(OperationStatus::Released)
        }
    }

    fn install(app: &mut ui::SolveApp, account: &str, session: &str) -> Authority {
        let scope = AuthenticatedHostScope::new(AccountId::new(account), InstallationId::new("fixture-install"), HostSessionBinding::new(session));
        let authority = Authority::default();
        app.install_commit_authority(scope, Box::new(authority.clone()), Box::new(TestClock));
        app.install_budget(budget());
        authority
    }

    fn budget() -> BudgetTable {
        let mut budget = BudgetTable::unverified_default();
        budget.set_verified(Capability::Harness, EntryCategory::Mastra, Duration::from_secs(30));
        budget
    }

    fn request() -> (ControlRequest, std::sync::mpsc::Receiver<Value>) {
        ControlRequest::trusted_mastra("engine.execute", json!({"command":"solid.box","params":{"length":2,"width":3,"height":4}}))
    }

    fn each_disposal(mut dispose: impl FnMut(&mut Harness, ControlRequest, std::sync::mpsc::Receiver<Value>)) {
        for (admitted, started) in [(false, false), (true, true), (true, false)] {
            let mut h = Harness::new();
            let authority = install(&mut h.app, "fixture-account", "fixture-session");
            let (mut req, reply) = request();
            let id = req.operation().unwrap().as_str().to_string();
            if admitted {
                assert!(matches!(seam::admit(&mut h.app, &mut req), Ok(Admission::NewlyAdmitted { .. })));
            }
            if started {
                seam::started(&req);
            }
            dispose(&mut h, req, reply);
            let released = admitted && !started;
            assert_eq!(authority.releases.load(Ordering::Relaxed), usize::from(released), "admitted={admitted}, started={started}");
            let status = authority.operations.lock().unwrap().get(&id).copied();
            assert_eq!(status, admitted.then_some(if released { OperationStatus::Released } else { OperationStatus::Held }));
        }
    }

    #[test]
    fn full_queue_discards_unstarted_admissions_once() {
        for screenshot in [false, true] {
            each_disposal(|h, req, reply| {
                seam::overflow(&mut h.app, req, screenshot);
                assert_eq!(reply.try_recv().unwrap(), json!({"ok":false,"error":"a file operation is in progress"}));
            });
        }
    }

    #[test]
    fn early_admission_refusals_discard_unstarted_admissions_once() {
        for path in ["entry", "async", "multi-step", "capture", "deadline", "binding"] {
            each_disposal(|h, mut req, _| {
                let code = match path {
                    "entry" => {
                        seam::entry_mismatch(&mut req);
                        RefusalCode::CapabilityDenied
                    }
                    "async" => {
                        req.method = "ui.file".into();
                        RefusalCode::UnsafeToStart
                    }
                    "multi-step" => {
                        req.method = "engine.script".into();
                        RefusalCode::UnsafeToStart
                    }
                    "capture" => {
                        req.method = "ui.screenshot".into();
                        RefusalCode::UnsafeToStart
                    }
                    "deadline" => {
                        seam::expired(&mut req);
                        RefusalCode::UnsafeToStart
                    }
                    "binding" => {
                        // This refusal only applies to an admission already on the request.
                        if seam::has_admission(&req) {
                            seam::wrong_operation(&mut req);
                        } else {
                            seam::entry_mismatch(&mut req);
                        }
                        RefusalCode::CapabilityDenied
                    }
                    _ => unreachable!(),
                };
                assert_eq!(seam::admit(&mut h.app, &mut req).unwrap_err().code, code, "{path}");
                if path != "binding" {
                    assert_eq!(seam::admit(&mut h.app, &mut req).unwrap_err().code, code, "{path}: repeated refusal");
                }
            });
        }
    }

    #[test]
    fn preview_refusals_discard_unstarted_admissions_once() {
        for window_only in [false, true] {
            each_disposal(|h, mut req, reply| {
                if window_only {
                    req.params = json!({"command":"view.pick"});
                }
                ui::agent_chat::test_preview_hand_over(&mut h.app, req);
                let reply = reply.try_recv().unwrap();
                assert_eq!(reply["ok"], false, "{reply}");
                if window_only {
                    assert!(reply["error"].as_str().unwrap().starts_with("not available while your changes are previewed"));
                } else {
                    assert_eq!(reply["errorDetails"]["code"], "UnsafeToStart");
                }
            });
        }
    }

    #[test]
    fn handover_guard_refusal_discards_an_unstarted_admission_once() {
        each_disposal(|h, mut req, reply| {
            req.method = "ui.workspace".into();
            req.params["expectedDocument"] = json!("invalid document stamp");
            ui::agent_chat::test_preview_hand_over(&mut h.app, req);
            assert_eq!(reply.try_recv().unwrap()["errorDetails"]["code"], "INVALID_REQUEST");
        });
    }

    #[test]
    fn window_offload_refusals_discard_unstarted_admissions_once() {
        for cancelled in [false, true] {
            each_disposal(|h, mut req, reply| {
                if cancelled {
                    req = req.in_chat_turn(Arc::new(AtomicBool::new(false)));
                } else {
                    req.params["expectedDocument"] = json!("invalid document stamp");
                }
                seam::offload(&mut h.app, req);
                assert_cancel_or_invalid(reply.try_recv().unwrap(), cancelled);
            });
        }
    }

    #[test]
    fn the_held_pop_and_reissue_cancel_keep_their_release_rules() {
        for cancelled in [false, true] {
            each_disposal(|h, mut req, reply| {
                if cancelled {
                    req = req.in_chat_turn(Arc::new(AtomicBool::new(false)));
                } else {
                    req.params["expectedDocument"] = json!("invalid document stamp");
                }
                seam::queued(&mut h.app, req);
                assert_cancel_or_invalid(reply.try_recv().unwrap(), cancelled);
            });
        }
        each_disposal(|h, req, _| seam::cancel_reissue(&mut h.app, req));
    }

    #[test]
    fn a_rejected_native_loader_or_worker_copy_releases_only_unstarted_work() {
        for copy in [false, true] {
            each_disposal(|h, mut req, reply| {
                if copy {
                    req.method = "document.inspect".into();
                    req.params = json!({});
                } else {
                    req.params = json!({"command":"doc.open","params":{"path":"unused.sc"}});
                }
                seam::copy_or_load(&mut h.app, req, copy);
                assert_eq!(reply.try_recv().unwrap()["errorDetails"]["code"], "UnsafeToStart");
            });
        }
    }

    #[test]
    fn the_loader_document_guard_releases_only_unstarted_work() {
        each_disposal(|h, mut req, reply| {
            req.params = json!({"command":"doc.open","params":{"path":"unused.sc"},"expectedDocument":"invalid"});
            seam::copy_or_load(&mut h.app, req, false);
            assert_eq!(reply.try_recv().unwrap()["errorDetails"]["code"], "INVALID_REQUEST");
        });
    }

    #[test]
    fn normal_exit_releases_held_unstarted_work_before_clearing_authority() {
        each_disposal(|h, req, _| {
            seam::exit_with_held(&mut h.app, [req]);
            seam::exit_with_held(&mut h.app, []);
        });
    }

    #[test]
    fn normal_exit_releases_ahead_and_cursor_admissions() {
        for cursor in [false, true] {
            each_disposal(|h, req, _| {
                seam::exit_with_worker(&mut h.app, req, cursor);
            });
        }
    }

    #[test]
    fn an_ahead_job_refusal_consumes_only_its_unstarted_admission() {
        for cancelled in [false, true] {
            each_disposal(|h, mut req, reply| {
                if cancelled {
                    req = req.in_chat_turn(Arc::new(AtomicBool::new(false)));
                } else {
                    req.params["expectedDocument"] = json!("invalid document stamp");
                }
                seam::poll_ahead(&mut h.app, req);
                assert_cancel_or_invalid(reply.try_recv().unwrap(), cancelled);
            });
        }
    }

    fn assert_cancel_or_invalid(reply: Value, cancelled: bool) {
        if cancelled {
            assert_eq!(reply, json!({"ok":false,"error":"not run: the agent chat turn ended or its document tab was left"}));
        } else {
            assert_eq!(reply["errorDetails"]["code"], "INVALID_REQUEST");
        }
    }

    #[test]
    fn a_replacement_scope_cannot_release_the_original_admission() {
        for (account, session) in [("other-account", "fixture-session"), ("fixture-account", "other-session")] {
            let mut h = Harness::new();
            let original = install(&mut h.app, "fixture-account", "fixture-session");
            let (mut req, _) = request();
            seam::admit(&mut h.app, &mut req).unwrap();
            let replacement = install(&mut h.app, account, session);
            assert_eq!(seam::admit(&mut h.app, &mut req).unwrap_err().code, RefusalCode::AuthRequired);
            seam::release(&mut h.app, &mut req);
            assert_eq!(replacement.releases.load(Ordering::Relaxed), 0);
            assert_eq!(original.releases.load(Ordering::Relaxed), 0);
        }
    }

    #[test]
    fn a_replacement_billing_port_cannot_release_even_under_the_same_scope() {
        let mut h = Harness::new();
        install(&mut h.app, "fixture-account", "fixture-session");
        let original = Arc::new(AtomicUsize::new(0));
        h.app.install_billing(Box::new(CountingBilling(Arc::clone(&original))), budget());
        let (mut req, _) = request();
        seam::admit(&mut h.app, &mut req).unwrap();
        let replacement = Arc::new(AtomicUsize::new(0));
        h.app.install_billing(Box::new(CountingBilling(Arc::clone(&replacement))), budget());
        seam::release(&mut h.app, &mut req);
        assert_eq!(original.load(Ordering::Relaxed), 0);
        assert_eq!(replacement.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn an_installed_billing_port_without_the_original_scope_cannot_release() {
        let mut h = Harness::new();
        install(&mut h.app, "fixture-account", "fixture-session");
        let releases = Arc::new(AtomicUsize::new(0));
        h.app.install_billing(Box::new(CountingBilling(Arc::clone(&releases))), budget());
        let (mut req, _) = request();
        seam::admit(&mut h.app, &mut req).unwrap();
        h.app.clear_commit_authority();
        seam::release(&mut h.app, &mut req);
        seam::release(&mut h.app, &mut req);
        assert_eq!(releases.load(Ordering::Relaxed), 0);
    }
}
