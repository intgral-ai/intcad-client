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

    fn in_app_tool_call(h: &mut Harness, name: &str, arguments: serde_json::Value) -> (serde_json::Value, usize) {
        let reply = ui::agent_chat::test_in_app_tool_request(
            &mut h.app,
            json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":arguments}}),
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let mut approvals = 0;
        loop {
            if ui::agent_chat::test_pump_in_app_tools(&mut h.app).is_some() {
                approvals += 1;
                let approved = h.call("ui.agent_chat", json!({"approve": true}));
                assert_eq!(approved["ok"], true, "the held request approves: {approved}");
            }
            h.frame_with(vec![egui::Event::Screenshot {
                viewport_id: egui::ViewportId::ROOT,
                user_data: egui::UserData::new(1_u64),
                image: Arc::new(egui::ColorImage::filled([2, 2], egui::Color32::WHITE)),
            }]);
            if let Ok(answer) = reply.try_recv() {
                return (answer, approvals);
            }
            assert!(std::time::Instant::now() < deadline, "timed out waiting for in-app tool `{name}`");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn tool_picture(answer: &serde_json::Value) -> (&serde_json::Value, Option<serde_json::Value>) {
        let content = answer["result"]["content"].as_array().unwrap_or_else(|| panic!("the MCP tool answered content: {answer}"));
        let picture = content.iter().find(|block| block["type"] == "image").unwrap_or_else(|| panic!("the MCP tool returned a picture: {answer}"));
        let info = content
            .iter()
            .find_map(|block| (block["type"] == "text").then(|| block["text"].as_str()).flatten())
            .and_then(|text| serde_json::from_str(text).ok());
        (picture, info)
    }

    /// The in-app Assistant's `screenshot` tool over the real bridge and control gate. A window
    /// source is answered from the synthetic frame the test harness presents (never the desktop);
    /// a model source is drawn by the CPU picture renderer.
    #[test]
    fn in_app_screenshot_window_source_uses_a_presented_frame() {
        let mut h = Harness::new();
        let (answer, approvals) = in_app_tool_call(&mut h, "screenshot", json!({"source": "window"}));
        assert_eq!(approvals, 0, "the host scratch picture needs no approval: {answer}");
        assert_ne!(answer["result"]["isError"], true, "{answer}");
        let (picture, info) = tool_picture(&answer);
        assert_eq!(picture["mimeType"], "image/png");
        assert!(picture["data"].as_str().is_some_and(|data| data.starts_with("iVBORw0KGgo")), "{answer}");
        let info = info.expect("the screenshot tool reports its source");
        assert_eq!(info["source"], "window", "{info}");
        assert_eq!((info["width"].as_u64(), info["height"].as_u64()), (Some(2), Some(2)), "{info}");
    }

    #[test]
    fn in_app_screenshot_model_source_renders_with_the_cpu_renderer() {
        ui::gpu::install_cpu_picture_renderer();
        let mut h = Harness::new();
        h.app.run("solid.box", json!({"length": 10, "width": 20, "height": 5})).unwrap();
        let (answer, approvals) = in_app_tool_call(
            &mut h,
            "screenshot",
            json!({"source": "model", "view": "iso", "width": 64, "height": 48}),
        );
        assert_eq!(approvals, 0, "the host scratch render needs no approval: {answer}");
        assert_ne!(answer["result"]["isError"], true, "{answer}");
        let (picture, info) = tool_picture(&answer);
        assert_eq!(picture["mimeType"], "image/png");
        assert!(picture["data"].as_str().is_some_and(|data| data.starts_with("iVBORw0KGgo")), "{answer}");
        let info = info.expect("the screenshot tool reports its source");
        assert_eq!(info["source"], "model", "{info}");
        assert_eq!((info["width"].as_u64(), info["height"].as_u64()), (Some(64), Some(48)), "{info}");
        assert_eq!(info["renderer"], "cpu", "{info}");
        assert!(info["warning"].as_str().is_some_and(|warning| warning.contains("CPU rasterizer")), "{info}");
    }

    #[test]
    fn in_app_screenshot_keeps_path_approval_and_refuses_an_outside_path() {
        let mut h = Harness::new();
        let outside = h.dir.join("outside-shot.png");
        let (answer, approvals) = in_app_tool_call(&mut h, "screenshot", json!({"source": "model", "path": outside}));
        assert_eq!(approvals, 1, "a picture path outside the host folders asks first: {answer}");
        assert_eq!(answer["result"]["isError"], true, "{answer}");
        assert!(answer["result"].to_string().contains("outside the folders this agent may use"), "{answer}");
        assert!(!outside.exists(), "the refused render wrote no picture");
    }

    #[test]
    fn an_ordinary_in_app_bridge_picture_and_command_stay_restricted() {
        let mut refused = h_for_refusal();
        for (method, params) in [
            ("ui.screenshot", json!({"path": "/tmp/ordinary-shot.png"})),
            ("ui.render", json!({"path": "/tmp/ordinary-render.png"})),
        ] {
            let (mut req, _rx) = ui::ControlRequest::trusted_bridge(method, params);
            let refusal = seam::admit(&mut refused.app, &mut req).unwrap_err();
            assert_eq!(refusal.code, RefusalCode::UnsafeToStart, "{method}: {refusal:?}");
            assert!(refusal.message.contains("host-approved screenshot or render helper"), "{method}: {}", refusal.message);
        }
        // An ordinary `execute` call naming the exact screenshot camera still carries no host
        // helper marker, so without a verified bound it is refused before running.
        let mut h = Harness::new();
        let (answer, approvals) = in_app_tool_call(
            &mut h,
            "execute",
            json!({"command": "view.apply", "params": {"camera": {"target": [0, 0, 0], "yaw": 0, "pitch": 0, "distance": 10}}}),
        );
        assert_eq!(approvals, 0, "{answer}");
        assert_eq!(answer["result"]["isError"], true, "{answer}");
        let text = answer["result"]["content"][0]["text"].as_str().unwrap_or_default();
        assert!(text.contains("safe-stop bound"), "ordinary execute is not a free screenshot helper: {answer}");
    }

    fn h_for_refusal() -> Harness {
        let mut h = Harness::new();
        install(&mut h.app);
        h
    }

    #[test]
    fn a_cancelled_in_app_screenshot_runs_nothing() {
        let mut h = Harness::new();
        let reply = ui::agent_chat::test_in_app_tool_request(
            &mut h.app,
            json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"screenshot","arguments":{"source":"model"}}}),
        );
        ui::agent_chat::test_stop_turn(&mut h.app);
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let answer = loop {
            let _ = ui::agent_chat::test_pump_in_app_tools(&mut h.app);
            h.frames(1);
            if let Ok(answer) = reply.try_recv() {
                break answer;
            }
            assert!(std::time::Instant::now() < deadline, "the cancelled tool did not answer");
            std::thread::sleep(Duration::from_millis(2));
        };
        assert_eq!(answer["result"]["isError"], true, "{answer}");
        assert!(answer["result"]["content"].as_array().is_some_and(|blocks| blocks.iter().all(|b| b["type"] == "text")), "{answer}");
        assert!(answer["result"].to_string().contains("not run:"), "{answer}");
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
            let (mut req, reply) = ui::ControlRequest::trusted_mastra(method, params);
            assert_eq!(seam::admit(&mut h.app, &mut req), Ok(ui::control::Admission::Allowed));
            // The deadline is still open, but less than the reserved safe-stop bound remains when
            // the admitted request is reused.
            seam::deadline_after(&mut req, Duration::from_secs(10));
            seam::poll_ahead(&mut h.app, req);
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
    fn deferred_dispatch_after_valid_authorization_still_runs() {
        let mut h = Harness::new();
        install(&mut h.app);
        let (mut req, reply) = request();
        assert_eq!(seam::admit(&mut h.app, &mut req), Ok(ui::control::Admission::Allowed));
        // An ahead job or cursor animation can hold the admitted request for more than the
        // handoff's original one second before finish_control_ahead re-enters local admission.
        std::thread::sleep(Duration::from_millis(1_400));
        seam::poll_ahead(&mut h.app, req);
        let answer = reply.try_recv().expect("the delayed request dispatches");
        assert_eq!(answer["ok"], true, "{answer}");
        assert_eq!(h.app.session.doc.features.len(), 1);
    }

    #[test]
    fn deferred_dispatch_after_a_slow_precompute_still_runs() {
        let mut h = Harness::new();
        install(&mut h.app);
        let (mut req, reply) = request();
        assert_eq!(seam::admit(&mut h.app, &mut req), Ok(ui::control::Admission::Allowed));
        // A slower model's ahead computation holds the admitted request for about five seconds
        // before finish_control_ahead re-enters local admission.
        std::thread::sleep(Duration::from_secs(5));
        seam::poll_ahead(&mut h.app, req);
        let answer = reply.try_recv().expect("the delayed request dispatches");
        assert_eq!(answer["ok"], true, "{answer}");
        assert_eq!(h.app.session.doc.features.len(), 1);
    }

    #[test]
    fn cursor_animation_after_valid_authorization_still_runs() {
        let mut h = Harness::new();
        install(&mut h.app);
        assert_eq!(h.call("ui.agent_cursor", json!({"show": true, "speed": 1}))["ok"], true);
        let (mut req, reply) = request();
        assert!(ui::agent_cursor::intercept(&mut h.app, &mut req), "the pointer acts the command out");
        // A normal-speed animation with two stops lasts about 1.4 s before dispatch.
        std::thread::sleep(Duration::from_millis(1_400));
        h.frames(120);
        let answer = reply.try_recv().expect("the animated request dispatches");
        assert_eq!(answer["ok"], true, "{answer}");
        assert_eq!(h.app.session.doc.features.len(), 1);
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
        let (mut req, reply) = ui::ControlRequest::trusted_mastra("engine.batch", json!({"commands": steps}));
        // The 100 steps reserve 100 ms. A deadline one second from now passes the pre-check but
        // runs out while the delayed steps execute, so the batch stops midway and rolls back.
        seam::deadline_after(&mut req, Duration::from_secs(1));
        seam::set_batch_step_delay(Duration::from_millis(20));
        seam::queued(&mut h.app, req);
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

/// INT-1702: local permissions hide the file tools and refuse what the app will not run before
/// any approval card. The account fixture proves the same behavior signed in and signed out;
/// nothing here reaches a billing port or operation ledger (this local build has none).
mod int_1702 {
    use super::*;
    use solidcraft_ui_egui::account::{AccountPort, AccountView, DeleteAccountGuide, DeviceCode, OwnModelView};
    use intcad_entitlement::Refusal;
    use std::sync::atomic::AtomicUsize;
    use std::time::Instant;
    use ui::agent_chat as chat;

    /// An inert account port: the view says whether the person is signed in, while any explicit
    /// account action or status request is counted. Assistant file calls must trigger none.
    struct AccountProbe {
        signed_in: bool,
        calls: Arc<AtomicUsize>,
    }

    impl AccountProbe {
        fn hit(&self) {
            self.calls.fetch_add(1, Ordering::Relaxed);
        }
    }

    impl AccountPort for AccountProbe {
        fn view(&self) -> AccountView {
            let mut view = AccountView::signed_out();
            view.signed_in = self.signed_in;
            if self.signed_in {
                view.sign_in_visible = false;
                view.account_label = Some("Fixture account".into());
            }
            view
        }

        fn refresh_status(&mut self) -> Result<AccountView, Refusal> {
            self.hit();
            Ok(self.view())
        }

        fn sign_in(&mut self) -> Result<(), Refusal> {
            self.hit();
            Err(Refusal::new(RefusalCode::AuthUnavailable, "fixture accounts cannot sign in"))
        }

        fn sign_out(&mut self) -> Result<(), Refusal> {
            self.hit();
            Err(Refusal::new(RefusalCode::AuthUnavailable, "fixture accounts cannot sign out"))
        }

        fn switch_account(&mut self) -> Result<(), Refusal> {
            self.hit();
            Err(Refusal::new(RefusalCode::AuthUnavailable, "fixture accounts cannot switch"))
        }

        fn delete_account_guide(&self) -> DeleteAccountGuide {
            DeleteAccountGuide { help_url: "", steps: &[] }
        }

        fn begin_device_code(&self) -> Result<DeviceCode, Refusal> {
            self.hit();
            Err(Refusal::new(RefusalCode::AuthUnavailable, "fixture accounts have no device code"))
        }

        fn own_model_view(&self) -> Option<OwnModelView> {
            None
        }
    }

    fn fixture(signed_in: bool) -> (Harness, Arc<AtomicUsize>) {
        let mut h = Harness::new();
        let calls = Arc::new(AtomicUsize::new(0));
        h.app.account = ui::account::State::with_port(Box::new(AccountProbe {
            signed_in,
            calls: Arc::clone(&calls),
        }));
        // The in-app bridge calls are admitted under the bridge's own local bound; the
        // harness entry keeps the one the older cases use.
        let mut budget = BudgetTable::unverified_default();
        budget.set_verified(Capability::Harness, EntryCategory::Mastra, Duration::from_secs(30));
        budget.set_verified(Capability::Mcp, EntryCategory::GuiBridgeMcp, Duration::from_secs(30));
        h.app.install_budget(budget);
        (h, calls)
    }

    /// Call one in-app tool through the bridge and pump the chat until it answers. A held
    /// approval is counted and answered once, so a wrongly offered card is seen instead of
    /// hanging; `allow` chooses the answer for the expected modelling case.
    fn call_tool(h: &mut Harness, tool: &str, arguments: serde_json::Value, allow: bool) -> (serde_json::Value, bool) {
        let document = h.app.session.document_stamp();
        let reply = chat::test_packaged_cad_tool(&mut h.app, document, tool, arguments);
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut card = false;
        let mut answered = std::collections::HashSet::new();
        loop {
            if let Some(id) = chat::test_pump_in_app_tools(&mut h.app)
                && answered.insert(id)
            {
                card = true;
                let answer = h.call("ui.agent_chat", json!({"approve": allow}));
                assert_eq!(answer["ok"], true, "approval {id} is answered: {answer}");
            }
            h.frames(1);
            if let Ok(answer) = reply.try_recv() {
                return (answer, card);
            }
            assert!(Instant::now() < deadline, "timed out waiting for in-app tool `{tool}`");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn file_commands_are_refused_before_approval_signed_in_and_out() {
        for signed_in in [false, true] {
            let (mut h, account_calls) = fixture(signed_in);
            h.app.run("solid.box", json!({"length":2,"width":3,"height":4})).unwrap();
            let before = h.app.session.doc.features.len();
            let path = h.dir.join("int1702-part.step");
            for mode in [chat::agents::Mode::Ask, chat::agents::Mode::Edits, chat::agents::Mode::All] {
                h.app.preferences.ai_permissions = mode;
                for (command, params) in [
                    ("file.export", json!({"path":path})),
                    ("file.save_as", json!({"path":path})),
                    ("doc.open", json!({"path":path})),
                    ("file.new", json!({})),
                ] {
                    let (answer, card) = call_tool(&mut h, "execute", json!({"command":command,"params":params}), false);
                    assert!(!card, "signed_in={signed_in} {command} in {mode:?} must not ask: {answer}");
                    assert_eq!(answer["result"]["isError"], true, "signed_in={signed_in} {command} in {mode:?}: {answer}");
                    assert!(!h.app.agent_chat.items.iter().any(|item| matches!(item, chat::Item::Approval { .. })), "signed_in={signed_in} {command} in {mode:?} left a card");
                    assert!(!path.exists(), "signed_in={signed_in} {command} in {mode:?} wrote a file");
                    assert_eq!(h.app.session.doc.features.len(), before, "signed_in={signed_in} {command} in {mode:?} changed the design");
                    assert!(chat::test_pump_in_app_tools(&mut h.app).is_none(), "signed_in={signed_in} {command} in {mode:?} left a held request");
                }
            }
            assert_eq!(account_calls.load(Ordering::Relaxed), 0, "signed_in={signed_in}: no account or billing request is made");
            assert!(!path.exists(), "signed_in={signed_in}: no file was written");
        }
    }

    #[test]
    fn modelling_in_ask_mode_still_asks_and_runs_when_allowed() {
        let (mut h, account_calls) = fixture(false);
        h.app.preferences.ai_permissions = chat::agents::Mode::Ask;
        let before = h.app.session.doc.features.len();
        let (answer, card) = call_tool(&mut h, "execute", json!({"command":"solid.sphere","params":{"diameter":4}}), true);
        assert!(card, "a modelling change in Ask asks first: {answer}");
        assert_ne!(answer["result"]["isError"], true, "the approved modelling change runs: {answer}");
        assert_eq!(h.app.session.doc.features.len(), before + 1);
        assert_eq!(account_calls.load(Ordering::Relaxed), 0, "modelling needs no account or billing request");
    }

    #[test]
    #[cfg(unix)]
    fn packaged_assistant_hides_file_tools_and_says_they_are_by_hand() {
        let session = chat::test_packaged_session_new(false, true).to_string();
        for tool in ["save", "open", "export", "new_design"] {
            assert!(!session.contains(&format!("\"name\":\"{tool}\"")), "{tool} must not be offered: {session}");
        }
        assert!(session.contains("\"name\":\"execute\"") && session.contains("\"name\":\"measure\""), "{session}");
        let by_hand = "You cannot save, open, import or export designs here, and approval does not change that";
        let ask = "Saving, opening or exporting files waits for the user's approval in the chat.";
        assert!(session.contains(by_hand), "the packaged note tells the assistant to hand files back: {session}");
        assert!(!session.contains(ask), "the packaged note no longer promises an approval for files: {session}");
        assert!(chat::acp::SYSTEM_NOTE.contains(ask), "the replaced sentence comes from the shared note: {}", chat::acp::SYSTEM_NOTE);
    }
}
