//! v0.1.4 Tickets entry: the in-app Assistant writes tickets, goals and Work Items only while
//! someone is signed in to Intcad. Tickets is shown by default, and showing it grants no write.
//! The desktop command guard refuses such a write from a chat turn when the Work Items panel's
//! account rule fails (no account port, or no non-empty signed-in account): alone, inside
//! `engine.batch` and `engine.script`, inside nested execute and batch wrappers, and with or
//! without `expectedDocument`. Reads, requests without a chat turn and signed-in turns are
//! unchanged. Headless egui through `control::handle` and the window's request queue.

use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use intcad_entitlement::{
    AccountId, AccountService, AuthenticatedHostScope, Availability, BillingPort, BudgetTable, Capability, EntryCategory, Grant, GrantId,
    HostSessionBinding, InstallationId, MonotonicClock, MonotonicInstant, OperationId, OperationStatus, Refusal, RefusalCode,
};
use serde_json::{Value, json};
use solidcraft_ui_egui::{
    self as ui, ControlRequest,
    account::{AccountPort, AccountView, DeleteAccountGuide, DeviceCode, OwnModelView},
    control::Outcome,
    scenario::Harness,
};

/// The refusal the Assistant relays to the person.
const SIGN_IN: &str =
    "sign in to change tickets: the Assistant changes tickets, goals and Work Items only while someone is signed in to Intcad; reading them needs no sign-in";

/// An installed account port: signed in with `label`, or signed out.
struct Account {
    signed_in: bool,
    label: &'static str,
}

impl AccountPort for Account {
    fn view(&self) -> AccountView {
        if self.signed_in {
            AccountView { signed_in: true, account_label: Some(self.label.into()), ..AccountView::signed_out() }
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
    let account = match who {
        Who::NoPort => return,
        Who::SignedOut => Account { signed_in: false, label: "" },
        Who::Unnamed => Account { signed_in: true, label: "  " },
        Who::SignedIn => Account { signed_in: true, label: "synthetic-account" },
    };
    app.account = ui::account::State::with_port(Box::new(account));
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
    assert_eq!(plain.try_recv().unwrap()["errorDetails"]["code"], "AUTH_REQUIRED");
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

/// Every guarded write, with parameters it could run with: (canonical id, spelling sent, params).
fn writes() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("ticket.update", "ticket.update", json!({"id":"T1","action":"state","to":"done","text":"built and measured"})),
        ("ticket.update", "ticket.update", json!({"id":"T1","action":"comment","text":"a note"})),
        ("ticket.update", "ticket.update", json!({"id":"T1","action":"void","text":"not needed"})),
        ("ticket.update", "ticket.update", json!({"id":"T1","action":"restore"})),
        ("ticket.update", " TICKET.Update ", json!({"id":"T1","action":"comment","text":"respelled"})),
        ("ticket.edit", "ticket.edit", json!({"id":"T1","title":"Bracket","why":"clearer"})),
        ("ticket.create", "ticket.create", json!({"title":"Bracket"})),
        ("ticket.draft", "ticket.draft", json!({"title":"Bracket"})),
        ("goal.create", "goal.create", json!({"title":"Bracket","request":"make a bracket"})),
        ("goal.update", "goal.update", json!({"id":"G1","action":"comment","text":"a note"})),
        ("work_item.commit", "work_item.commit", json!({"message":"Record","changes":[]})),
        ("work_item.comment", "work_item.comment", json!({"id":"item","text":"a note"})),
        ("work_item.fetch", "work_item.fetch", json!({"remote":"origin"})),
        ("work_item.publish", "work_item.publish", json!({"remote":"origin","refspecs":[],"dryRun":true})),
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
        ("script as a list", "engine.script", json!([step])),
    ]
}

fn assert_sign_in(reply: &Value, command: &str, what: &str) {
    assert_eq!(reply["ok"], false, "{what}: {reply}");
    assert_eq!(reply["error"], SIGN_IN, "{what}: {reply}");
    assert_eq!(reply["errorDetails"]["code"], "AUTH_REQUIRED", "{what}: {reply}");
    assert_eq!(reply["errorDetails"]["message"], SIGN_IN, "{what}: {reply}");
    assert_eq!(reply["errorDetails"]["details"]["command"], command, "{what}: {reply}");
}

/// Past the sign-in rule: whatever the request does next, it was not refused for want of one.
fn assert_not_sign_in(reply: &Value, what: &str) {
    assert_ne!(reply["errorDetails"]["code"], "AUTH_REQUIRED", "{what}: {reply}");
    assert!(!reply.to_string().contains("sign in to change tickets"), "{what}: {reply}");
}

#[test]
fn a_signed_out_assistant_write_is_refused_in_every_shape() {
    for who in [Who::SignedOut, Who::NoPort, Who::Unnamed] {
        let mut h = app(who);
        let stamp = stamp(&mut h);
        for (command, sent, params) in writes() {
            for (what, method, envelope) in shapes(sent, &params, &stamp) {
                let reply = send(&mut h, method, envelope, true);
                assert_sign_in(&reply, command, &format!("{who:?}, {sent} {params}, {what}"));
            }
        }
        assert_eq!(stamp, self::stamp(&mut h), "{who:?}: nothing changed the design");
    }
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

#[test]
fn a_signed_in_assistant_write_passes_the_sign_in_rule() {
    let mut h = app(Who::SignedIn);
    let stamp = stamp(&mut h);
    for (_, sent, params) in writes() {
        for (what, method, envelope) in shapes(sent, &params, &stamp) {
            let reply = send(&mut h, method, envelope, true);
            assert_not_sign_in(&reply, &format!("signed in, {sent} {params}, {what}"));
        }
    }
}

#[test]
fn requests_without_a_chat_turn_are_unchanged() {
    for who in [Who::SignedOut, Who::NoPort] {
        let mut h = app(who);
        let stamp = stamp(&mut h);
        for (_, sent, params) in writes() {
            for (what, method, envelope) in shapes(sent, &params, &stamp) {
                let reply = send(&mut h, method, envelope, false);
                assert_not_sign_in(&reply, &format!("{who:?} without a chat turn, {sent} {params}, {what}"));
            }
        }
    }
}

#[test]
fn a_signed_out_assistant_still_reads_tickets_and_work_items() {
    let mut h = app(Who::SignedOut);
    let stamp = stamp(&mut h);
    let reads = [
        ("ticket.list", json!({})),
        ("ticket.inspect", json!({"id":"T1"})),
        ("work_item.list", json!({})),
        ("work_item.inspect", json!({"id":"item"})),
        ("work_item.history", json!({"item":"item"})),
        ("work_item.verify_volume", json!({"item":"item","current":"c","evidence":"e","event":"v","requirement":"r"})),
        ("work_item.init_preview", json!({})),
        ("work_item.migrate_preview", json!({})),
    ];
    for (sent, params) in reads {
        for (what, method, envelope) in shapes(sent, &params, &stamp) {
            let reply = send(&mut h, method, envelope, true);
            assert_not_sign_in(&reply, &format!("signed out read, {sent}, {what}"));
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
    assert_not_sign_in(&queued(Who::SignedIn, envelope), "queued, signed in");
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
