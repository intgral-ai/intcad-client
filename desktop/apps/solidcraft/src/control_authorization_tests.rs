//! Local control authorization regressions: local safe-stop bounds, held requests, stale
//! documents, approvals, cancellation and refusal paths around the Assistant entry.
//! No account, billing port, grant or operation ledger is involved.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use intcad_entitlement::{BudgetTable, Capability, EntryCategory, RefusalCode};
use serde_json::json;
use solidcraft_ui_egui::{self as ui, scenario::Harness};

/// Install the local safe-stop budget for the in-app Assistant entry (`Mastra`).
/// Authorization is local: nothing here holds or settles credits.
fn install_admission(app: &mut ui::SolveApp) {
    let mut budget = BudgetTable::unverified_default();
    budget.set_verified(Capability::Harness, EntryCategory::Mastra, Duration::from_secs(30));
    app.install_budget(budget);
}

/// The open design's stamp, as `expectedDocument` names it.
fn stamp(h: &mut Harness) -> serde_json::Value {
    let stamp = h.app.session.document_stamp();
    json!({"documentId": stamp.document_id, "revision": stamp.revision.to_string()})
}

#[test]
fn a_cancelled_held_request_is_refused_once() {
    let mut h = Harness::new();
    install_admission(&mut h.app);
    let expected = stamp(&mut h);
    let (reply, turn) = ui::control::test_hold_chat_request(
        &mut h.app,
        "engine.execute",
        json!({"command":"document.inspect","params":{},"expectedDocument":expected}),
        true,
    );
    turn.store(false, Ordering::Relaxed);
    h.frames(1);
    let answer = reply.try_recv().expect("the queue answers the cancelled request");
    assert_eq!(answer["ok"], false, "{answer}");
    assert_eq!(answer["errorDetails"]["code"], "CANCELLED", "{answer}");
    h.frames(1);
    assert!(reply.try_recv().is_err(), "a cancelled request is answered only once");
}

#[test]
fn a_stale_document_before_the_held_pop_is_refused_without_side_effects() {
    let mut h = Harness::new();
    install_admission(&mut h.app);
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
    let answer = reply.try_recv().expect("the queue answers the refused request");
    let error = "The document changed before this write could apply.";
    assert_eq!(answer, json!({
        "ok":false,"error":error,
        "errorDetails":{"code":"STALE_DOCUMENT","message":error,"details":{"expected":expected,"current":current},"retry":"never"}
    }));
    h.frames(1);
    assert!(reply.try_recv().is_err(), "a stale request is refused only once");

    // A request that never named a document stamp is unaffected by the stale guard.
    let (plain, _turn) = ui::control::test_hold_chat_request(
        &mut h.app,
        "engine.execute",
        json!({"command":"document.inspect","params":{}}),
        false,
    );
    h.frames(1);
    let plain = plain.try_recv().expect("the queued request answers");
    assert!(plain.get("ok").is_some(), "{plain}");
}

/// The whole path the Assistant takes for `inspect_design` (it measures by default):
/// with work off the window thread enabled, the admitted read is answered with the design, not
/// refused for lacking a commit path on a worker.
#[test]
fn an_admitted_assistant_read_that_measures_is_answered_with_the_design() {
    for (method, params) in [
        ("document.inspect", json!({"measure": true})),
        ("engine.execute", json!({"command":"inspect.measure","params":{}})),
    ] {
        let mut h = Harness::new();
        install_admission(&mut h.app);
        h.app.apply_off_thread = Some(Duration::from_secs(1));
        h.app.run("solid.box", json!({"length":2,"width":3,"height":4})).unwrap();
        let (reply, _turn) = ui::control::test_hold_chat_request(&mut h.app, method, params, true);
        h.frames(3);
        let reply = reply.try_recv().unwrap_or_else(|_| panic!("{method}: the read is answered"));
        assert_eq!(reply["ok"], true, "{method}: {reply}");
        assert!(reply.to_string().contains("24"), "{method}: the 2 x 3 x 4 box is measured: {reply}");
    }
}

#[test]
fn a_controlled_entry_needs_a_verified_local_bound() {
    let mut h = Harness::new();
    let (mut req, _reply) = ui::ControlRequest::trusted_mastra("engine.execute", json!({"command":"document.inspect","params":{}}));
    assert_eq!(ui::control::disposal_test::admit(&mut h.app, &mut req).unwrap_err().code, RefusalCode::UnsafeToStart);
    install_admission(&mut h.app);
    assert_eq!(ui::control::disposal_test::admit(&mut h.app, &mut req), Ok(ui::control::Admission::Allowed));
}

mod disposal {
    use super::*;
    use ui::control::disposal_test as seam;

    fn install(app: &mut ui::SolveApp) {
        app.install_budget(budget());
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
            install(&mut h.app);
            let (mut req, reply) = request();
            if admitted {
                assert_eq!(seam::admit(&mut h.app, &mut req), Ok(ui::control::Admission::Allowed));
            }
            if started {
                seam::started(&req);
            }
            dispose(&mut h, req, reply);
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
    fn early_local_refusals_are_reported_before_any_work() {
        for path in ["entry", "async", "multi-step", "capture", "deadline"] {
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
                    _ => unreachable!(),
                };
                if path == "deadline" {
                    let mut refused = seam::admit(&mut h.app, &mut req);
                    for _ in 0..30 {
                        if refused.as_ref().is_err_and(|refusal| refusal.code == code) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                        refused = seam::admit(&mut h.app, &mut req);
                    }
                    assert_eq!(refused.unwrap_err().code, code, "{path}");
                } else {
                    assert_eq!(seam::admit(&mut h.app, &mut req).unwrap_err().code, code, "{path}");
                }
                assert_eq!(seam::admit(&mut h.app, &mut req).unwrap_err().code, code, "{path}: repeated refusal");
            });
        }
    }

    #[test]
    fn preview_runs_local_controlled_work_and_refuses_window_only_commands() {
        for window_only in [false, true] {
            each_disposal(|h, mut req, reply| {
                if window_only {
                    req.params = json!({"command":"view.pick"});
                }
                ui::agent_chat::test_preview_hand_over(&mut h.app, req);
                let reply = reply.try_recv().unwrap();
                if window_only {
                    assert_eq!(reply["ok"], false, "{reply}");
                    assert!(reply["error"].as_str().unwrap().starts_with("not available while your changes are previewed"));
                } else {
                    assert_eq!(reply["ok"], true, "{reply}");
                }
            });
        }
    }

    #[test]
    fn handover_guard_refuses_an_invalid_document_stamp() {
        each_disposal(|h, mut req, reply| {
            req.method = "ui.workspace".into();
            req.params["expectedDocument"] = json!("invalid document stamp");
            ui::agent_chat::test_preview_hand_over(&mut h.app, req);
            assert_eq!(reply.try_recv().unwrap()["errorDetails"]["code"], "INVALID_REQUEST");
        });
    }

    #[test]
    fn window_offload_refusals_stay_cancelled_or_invalid() {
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
    fn the_held_pop_and_reissue_cancel_keep_their_refusal_rules() {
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
    fn a_rejected_native_loader_is_refused_before_work() {
        each_disposal(|h, mut req, reply| {
            req.params = json!({"command":"doc.open","params":{"path":"unused.sc"}});
            seam::copy_or_load(&mut h.app, req, false);
            assert_eq!(reply.try_recv().unwrap()["errorDetails"]["code"], "UnsafeToStart");
        });
    }

    /// The Assistant reads the design (`inspect_design` measures by default). Off the
    /// window thread that read has no admission path, so it stays on the window thread: not
    /// refused.
    #[test]
    fn a_controlled_read_stays_on_the_window_thread_instead_of_being_refused() {
        for (method, params) in [
            ("document.inspect", json!({"measure": true})),
            ("engine.execute", json!({"command":"inspect.measure","params":{}})),
        ] {
            let mut h = Harness::new();
            install(&mut h.app);
            let (mut req, reply) = request();
            req.method = method.into();
            req.params = params;
            let kept = seam::offload_or_keep(&mut h.app, req).expect("a controlled read is handed back, not refused");
            assert_eq!(kept.method, method);
            assert!(reply.try_recv().is_err(), "{method}: no refusal was sent");
        }
    }

    #[test]
    fn the_loader_document_guard_refuses_a_stale_stamp() {
        each_disposal(|h, mut req, reply| {
            req.params = json!({"command":"doc.open","params":{"path":"unused.sc"},"expectedDocument":"invalid"});
            seam::copy_or_load(&mut h.app, req, false);
            assert_eq!(reply.try_recv().unwrap()["errorDetails"]["code"], "INVALID_REQUEST");
        });
    }

    #[test]
    fn normal_exit_cleans_held_and_unstarted_work() {
        each_disposal(|h, req, _| {
            seam::exit_with_held(&mut h.app, [req]);
            seam::exit_with_held(&mut h.app, []);
        });
    }

    #[test]
    fn normal_exit_cleans_ahead_and_cursor_work() {
        for cursor in [false, true] {
            each_disposal(|h, req, _| {
                seam::exit_with_worker(&mut h.app, req, cursor);
            });
        }
    }

    #[test]
    fn an_ahead_job_refusal_stays_cancelled_or_invalid() {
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

    fn two_step_batch() -> serde_json::Value {
        json!({"commands": [
            {"command": "solid.box", "params": {"length": 2, "width": 3, "height": 4}},
            {"command": "solid.cylinder", "params": {"diameter": 2, "height": 5}},
        ]})
    }

    #[test]
    fn controlled_batch_two_steps_fit_its_reserved_budget() {
        let mut h = Harness::new();
        install(&mut h.app);
        let (reply, _turn) = ui::control::test_hold_chat_request(&mut h.app, "engine.batch", two_step_batch(), true);
        h.frames(1);
        let answer = reply.try_recv().expect("the batch answers");
        assert_eq!(answer["ok"], true, "{answer}");
        assert_eq!(answer["result"]["completed"], 2, "{answer}");
        assert_eq!(h.app.session.doc.features.len(), 2);
    }

    #[test]
    fn preview_controlled_batch_two_steps_fit_its_reserved_budget() {
        let mut h = Harness::new();
        install(&mut h.app);
        let (req, reply) = ui::ControlRequest::trusted_mastra("engine.batch", two_step_batch());
        ui::agent_chat::test_preview_hand_over(&mut h.app, req);
        let answer = reply.try_recv().expect("the preview batch answers");
        assert_eq!(answer["ok"], true, "{answer}");
        assert_eq!(answer["result"]["completed"], 2, "{answer}");
        assert_eq!(h.app.session.doc.features.len(), 0, "the preview leaves the open design unchanged");
        ui::agent_chat::review::test_preview_end(&mut h.app);
        let id = ui::agent_chat::review::test_preview_id(&h.app).expect("the preview card waits");
        ui::agent_chat::review::accept(&mut h.app, id).expect("the two-step preview accepts");
        assert_eq!(h.app.session.doc.features.len(), 2);
    }

    #[test]
    fn controlled_single_step_fits_one_reserved_bound() {
        for (method, params) in [
            ("engine.execute", json!({"command": "solid.box", "params": {"length": 2, "width": 3, "height": 4}})),
            (
                "engine.batch",
                json!({"commands": [{"command": "solid.box", "params": {"length": 2, "width": 3, "height": 4}}]}),
            ),
        ] {
            let mut h = Harness::new();
            install(&mut h.app);
            let (reply, _turn) = ui::control::test_hold_chat_request(&mut h.app, method, params, true);
            h.frames(1);
            let answer = reply.try_recv().expect("the single-step request answers");
            assert_eq!(answer["ok"], true, "{method}: {answer}");
            if method == "engine.batch" {
                assert_eq!(answer["result"]["completed"], 1, "{method}: {answer}");
            }
            assert_eq!(h.app.session.doc.features.len(), 1, "{method}");
        }
    }

    #[test]
    fn delayed_reuse_of_an_admission_refuses_before_execution_when_budget_is_short() {
        for (method, params) in [
            ("engine.execute", json!({"command": "solid.box", "params": {"length": 2, "width": 3, "height": 4}})),
            ("engine.batch", two_step_batch()),
        ] {
            let mut h = Harness::new();
            install(&mut h.app);
            let (reply, _turn) = ui::control::test_hold_chat_request(&mut h.app, method, params, true);
            // Admission reserves 30 s per step plus 1 s slack; after this wait less than the
            // reserved bound remains even though the original deadline has not expired.
            std::thread::sleep(Duration::from_millis(1_200));
            h.frames(1);
            let answer = reply.try_recv().expect("the delayed request is refused");
            assert_eq!(answer["ok"], false, "{method}: {answer}");
            assert_eq!(answer["errorDetails"]["code"], "UnsafeToStart", "{method}: {answer}");
            assert!(
                answer["error"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("remaining local authorization is shorter than"),
                "{method}: {answer}"
            );
            assert_eq!(h.app.session.doc.features.len(), 0, "{method}: refused before execution");
        }
    }

    #[test]
    fn controlled_batch_stops_midway_and_rolls_back_when_budget_runs_out() {
        let mut h = Harness::new();
        let mut budget = BudgetTable::unverified_default();
        budget.set_verified(Capability::Harness, EntryCategory::Mastra, Duration::from_millis(1));
        h.app.install_budget(budget);
        let steps: Vec<_> = (0..100)
            .map(|_| json!({"command": "solid.box", "params": {"length": 2, "width": 3, "height": 4}}))
            .collect();
        let (reply, _turn) = ui::control::test_hold_chat_request(&mut h.app, "engine.batch", json!({"commands": steps}), true);
        seam::set_batch_step_delay(Duration::from_millis(20));
        h.frames(1);
        seam::set_batch_step_delay(Duration::ZERO);
        let answer = reply.try_recv().expect("the stopped batch answers");
        assert_eq!(answer["ok"], true, "{answer}");
        let result = &answer["result"];
        assert_eq!(result["stopped"], true, "{answer}");
        assert_eq!(result["rolled_back"], true, "{answer}");
        let completed = result["completed"].as_u64().unwrap_or(0);
        assert!(completed > 0 && completed < 100, "the batch stopped midway after {completed} steps: {answer}");
        assert_eq!(result["failed"]["stage"], "safe_stop", "{answer}");
        assert_eq!(h.app.session.doc.features.len(), 0, "the stopped batch rolled back");
    }

    #[test]
    fn controlled_batch_keeps_the_step_limit_before_budget_work() {
        let mut h = Harness::new();
        install(&mut h.app);
        let steps: Vec<_> = (0..10_001)
            .map(|_| json!({"command": "solid.box", "params": {"length": 2, "width": 3, "height": 4}}))
            .collect();
        let (reply, _turn) = ui::control::test_hold_chat_request(&mut h.app, "engine.batch", json!({"commands": steps}), true);
        h.frames(1);
        let answer = reply.try_recv().expect("the over-limit batch answers");
        assert_eq!(answer["ok"], false, "{answer}");
        assert!(answer["error"].as_str().unwrap_or_default().contains("at most 10000 steps"), "{answer}");
        assert_eq!(h.app.session.doc.features.len(), 0);
    }

    fn preview(h: &mut Harness, method: &str, params: serde_json::Value) -> serde_json::Value {
        install(&mut h.app);
        let (mut req, reply) = request();
        req.method = method.into();
        req.params = params;
        ui::agent_chat::test_preview_hand_over(&mut h.app, req);
        reply.try_recv().unwrap()
    }

    #[test]
    fn preview_enforces_allow_paths_on_file_commands() {
        for allowed in [false, true] {
            let mut h = Harness::new();
            let allowed_dir = h.dir.join("allowed");
            let outside_dir = h.dir.join("outside");
            std::fs::create_dir_all(&allowed_dir).unwrap();
            std::fs::create_dir_all(&outside_dir).unwrap();
            let target = if allowed { allowed_dir.join("bom.csv") } else { outside_dir.join("bom.csv") };
            let reply = preview(
                &mut h,
                "engine.execute",
                json!({
                    "command": "assembly.bom",
                    "params": {"path": target},
                    "allow_paths": [allowed_dir],
                }),
            );
            if allowed {
                assert_eq!(reply["ok"], true, "{reply}");
                assert!(target.is_file(), "a file inside allow_paths is written: {reply}");
            } else {
                assert_eq!(reply["ok"], false, "{reply}");
                assert!(
                    reply["error"].as_str().unwrap_or_default().contains("outside the folders this agent may use"),
                    "{reply}"
                );
                assert!(!target.exists(), "a file outside allow_paths was written");
            }
        }
    }

    #[test]
    fn preview_refuses_malformed_scope_parameters() {
        for (allow_paths, design_folders, expected) in [
            (json!([42]), None, "`allow_paths` must be a list of folders"),
            (
                json!(["."]),
                Some(json!(vec!["."; 17])),
                "`design_folders` must be a list of at most 16 folders",
            ),
        ] {
            let mut h = Harness::new();
            let mut params = json!({
                "command": "solid.box",
                "params": {"length": 2, "width": 3, "height": 4},
                "allow_paths": allow_paths,
            });
            if let Some(design_folders) = design_folders {
                params["design_folders"] = design_folders;
            }
            let reply = preview(&mut h, "engine.execute", params);
            assert_eq!(reply, json!({"ok": false, "error": expected}));
        }
    }

    #[test]
    fn preview_batch_refuses_paths_outside_allow_paths() {
        let mut h = Harness::new();
        let allowed_dir = h.dir.join("allowed");
        let outside = h.dir.join("outside.csv");
        std::fs::create_dir_all(&allowed_dir).unwrap();
        let (req, reply) = ui::ControlRequest::trusted_gui(
            "engine.batch",
            json!({
                "commands": [{"command": "assembly.bom", "params": {"path": outside}}],
                "allow_paths": [allowed_dir],
            }),
        );
        ui::agent_chat::test_preview_hand_over(&mut h.app, req);
        let reply = reply.try_recv().unwrap();
        let result = &reply["result"];
        assert_eq!(result["completed"], 0, "{reply}");
        assert!(
            result["failed"]["error"].as_str().unwrap_or_default().contains("outside the folders this agent may use"),
            "{reply}"
        );
        assert!(!outside.exists(), "a batch wrote a file outside allow_paths");
    }

    fn write_hdr(path: &std::path::Path) {
        let mut bytes = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\nPRIMARIES=0.64 0.33 0.30 0.60 0.15 0.06 0.3127 0.3290\n\n-Y 2 +X 4\n".to_vec();
        for _ in 0..8 {
            bytes.extend_from_slice(&[128, 64, 32, 129]);
        }
        std::fs::write(path, bytes).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn accept_replays_steps_under_their_request_path_scope() {
        for batch in [false, true] {
            let mut h = Harness::new();
            let allowed = h.dir.join("allowed");
            let outside = h.dir.join("outside");
            std::fs::create_dir_all(&allowed).unwrap();
            std::fs::create_dir_all(&outside).unwrap();
            let allowed_hdr = allowed.join("env.hdr");
            write_hdr(&allowed_hdr);
            write_hdr(&outside.join("env.hdr"));
            let command = json!({
                "command": "render.preflight",
                "params": {
                    "integrator": "raytrace",
                    "settings": {"width": 4, "height": 4},
                    "environment": {"path": allowed_hdr},
                },
            });
            let reply = if batch {
                let (req, reply) = ui::ControlRequest::trusted_gui(
                    "engine.batch",
                    json!({"commands": [command], "allow_paths": [allowed]}),
                );
                ui::agent_chat::test_preview_hand_over(&mut h.app, req);
                reply.try_recv().unwrap()
            } else {
                preview(
                    &mut h,
                    "engine.execute",
                    json!({"command": command["command"], "params": command["params"], "allow_paths": [allowed]}),
                )
            };
            assert_eq!(reply["ok"], true, "{reply}");
            if batch {
                assert_eq!(reply["result"]["completed"], 1, "{reply}");
            }
            ui::agent_chat::review::test_preview_end(&mut h.app);
            let id = ui::agent_chat::review::test_preview_id(&h.app).expect("a preview is waiting");
            // The recorded path now leads outside the scope saved with the step.
            std::fs::rename(&allowed, h.dir.join("moved")).unwrap();
            std::os::unix::fs::symlink(&outside, &allowed).unwrap();
            let error = ui::agent_chat::review::accept(&mut h.app, id).expect_err("accept must refuse a path outside the step's scope");
            assert!(
                error.reading().contains("outside the folders this agent may use"),
                "{error:?}"
            );
        }
    }
}
