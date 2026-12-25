//! Control admission and billing-disposal regressions: held requests, stale documents, and the
//! release rules for abandonments and replacements.

use std::collections::BTreeMap;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use intcad_entitlement::{
    AccountId, AccountService, Admission, AuthenticatedHostScope, Availability, BillingPort, BudgetTable, Capability, EntryCategory, Grant, GrantId,
    HostSessionBinding, InstallationId, MonotonicClock, MonotonicInstant, OperationId, OperationStatus, Refusal, RefusalCode,
};
use serde_json::json;
use solidcraft_ui_egui::{self as ui, scenario::Harness};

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

/// The open design's stamp, as `expectedDocument` names it.
fn stamp(h: &mut Harness) -> serde_json::Value {
    let stamp = h.app.session.document_stamp();
    json!({"documentId": stamp.document_id, "revision": stamp.revision.to_string()})
}

#[test]
fn a_cancelled_held_request_releases_its_admission_once() {
    let mut h = Harness::new();
    let releases = install_admission(&mut h.app);
    let expected = stamp(&mut h);
    let (reply, turn) = ui::control::test_hold_chat_request(
        &mut h.app,
        "engine.execute",
        json!({"command":"document.inspect","params":{},"expectedDocument":expected}),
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
fn a_stale_document_before_the_held_pop_releases_the_admission_once() {
    let mut h = Harness::new();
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
    h.frames(1);
    let reply = reply.try_recv().expect("the queue answers the refused request");
    let error = "The document changed before this write could apply.";
    assert_eq!(reply, json!({
        "ok":false,"error":error,
        "errorDetails":{"code":"STALE_DOCUMENT","message":error,"details":{"expected":expected,"current":current},"retry":"never"}
    }));
    assert_eq!(releases.load(Ordering::Relaxed), 1, "the refused request released its held admission");
    h.frames(1);
    assert_eq!(releases.load(Ordering::Relaxed), 1, "nothing is released twice");

    // A request that never took an admission is unaffected by the release.
    let (plain, _turn) = ui::control::test_hold_chat_request(
        &mut h.app,
        "engine.execute",
        json!({"command":"document.inspect","params":{}}),
        false,
    );
    h.frames(1);
    let plain = plain.try_recv().expect("the queued request answers");
    assert!(plain.get("ok").is_some(), "{plain}");
    assert_eq!(releases.load(Ordering::Relaxed), 1, "a request that was never admitted is not released");
}

/// The whole path the signed-in Assistant takes for `inspect_design` (it measures by default):
/// with work off the window thread enabled, the admitted read is answered with the design, not
/// refused for lacking a commit path on a worker.
#[test]
fn an_admitted_assistant_read_that_measures_is_answered_with_the_design() {
    for (method, params) in [
        ("document.inspect", json!({"measure": true})),
        ("engine.execute", json!({"command":"inspect.measure","params":{}})),
    ] {
        let mut h = Harness::new();
        let releases = install_admission(&mut h.app);
        h.app.apply_off_thread = Some(Duration::from_secs(1));
        h.app.run("solid.box", json!({"length":2,"width":3,"height":4})).unwrap();
        let (reply, _turn) = ui::control::test_hold_chat_request(&mut h.app, method, params, true);
        h.frames(3);
        let reply = reply.try_recv().unwrap_or_else(|_| panic!("{method}: the read is answered"));
        assert_eq!(reply["ok"], true, "{method}: {reply}");
        assert!(reply.to_string().contains("24"), "{method}: the 2 x 3 x 4 box is measured: {reply}");
        assert_eq!(releases.load(Ordering::Relaxed), 0, "{method}: a completed read releases nothing");
    }
}

mod disposal {
    use super::*;
    use intcad_entitlement::BillingResult;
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

    fn request() -> (ui::ControlRequest, std::sync::mpsc::Receiver<serde_json::Value>) {
        ui::ControlRequest::trusted_mastra("engine.execute", json!({"command":"solid.box","params":{"length":2,"width":3,"height":4}}))
    }

    fn each_disposal(mut dispose: impl FnMut(&mut Harness, ui::ControlRequest, std::sync::mpsc::Receiver<serde_json::Value>)) {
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
    fn a_rejected_native_loader_releases_only_unstarted_work() {
        each_disposal(|h, mut req, reply| {
            req.params = json!({"command":"doc.open","params":{"path":"unused.sc"}});
            seam::copy_or_load(&mut h.app, req, false);
            assert_eq!(reply.try_recv().unwrap()["errorDetails"]["code"], "UnsafeToStart");
        });
    }

    /// The signed-in Assistant reads the design (`inspect_design` measures by default). Off the
    /// window thread that read has no admission path, so it stays on the window thread: not
    /// refused and nothing released.
    #[test]
    fn a_controlled_read_stays_on_the_window_thread_instead_of_being_refused() {
        for (method, params) in [
            ("document.inspect", json!({"measure": true})),
            ("engine.execute", json!({"command":"inspect.measure","params":{}})),
        ] {
            let mut h = Harness::new();
            let authority = install(&mut h.app, "fixture-account", "fixture-session");
            let (mut req, reply) = request();
            req.method = method.into();
            req.params = params;
            let kept = seam::offload_or_keep(&mut h.app, req).expect("a controlled read is handed back, not refused");
            assert_eq!(kept.method, method);
            assert!(reply.try_recv().is_err(), "{method}: no refusal was sent");
            assert_eq!(authority.releases.load(Ordering::Relaxed), 0);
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

    fn assert_cancel_or_invalid(reply: serde_json::Value, cancelled: bool) {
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
