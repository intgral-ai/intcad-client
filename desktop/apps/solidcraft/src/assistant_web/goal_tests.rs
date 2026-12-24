use std::{path::PathBuf, time::{Duration, Instant}};

use intcad_entitlement::Refusal;
use intcad_project::work_items::{Git, Item, Link, format};
use serde_json::{Value, json};
use solidcraft_engine::Session;
use solidcraft_ui_egui::{self as ui, account::{AccountPort, AccountView, DeleteAccountGuide, DeviceCode, OwnModelView}};

use super::test_support::Temp;

use super::{AssistantWeb, SolveApp};

const GOAL_REF: &str = "refs/heads/task/goal";

fn decision_review_fixture(fixture: &mut Goal) -> (String, String, String) {
    use intcad_project::work_items::{Actor, WorkItems, integrate::Integration, kinds::Alternative};
    let receipt = delegate(fixture);
    let goal = receipt["item"].as_str().unwrap().to_owned();
    let store = WorkItems::open(&fixture.root).unwrap();
    let person = Actor::human("alice").unwrap();
    let requirement = store.load(&goal).unwrap().item.unwrap().links[0].id.clone();
    let mut integration = Integration::start(&fixture.root, &WorkItems::task_ref_for(&goal), "refs/heads/main").unwrap();
    let review = integration.finish_review(Some(&goal), &person, "Review this model").unwrap();
    drop(integration);
    let decision = store.open_decision(&person, "Choose the shape", "The bracket can be made two ways.",
        &[goal.clone(), requirement], vec![
            Alternative { id: "reviewed".into(), title: "Reviewed shape".into(), candidate: Some(review.commit),
                review: Some(review.review), note: "Use the wide feet".into() },
            Alternative { id: "unchecked".into(), title: "Unreviewed shape".into(), candidate: None,
                review: None, note: String::new() },
        ]).unwrap();
    let context = fixture.state()["workItemsContext"].clone();
    fixture.send(json!({"type":"ticket_work_items_refresh","context":context})).unwrap();
    fixture.settle_read();
    ui::work_items_session::bind(&mut fixture.app, &goal).unwrap();
    (goal, decision.item.id, decision.commit)
}

fn open_decision_review(fixture: &mut Goal, goal: &str, decision: &str, seen: &str) -> Value {
    let inbox = fixture.inbox(|inbox| inbox["requests"].as_array().unwrap().iter().any(|row| row["item"] == decision));
    let context = fixture.state()["workItemsContext"].clone();
    fixture.send(json!({"type":"ticket_work_items_request_open","context":context,
        "generation":inbox["generation"],"goal":goal,"item":decision,"seen":seen})).unwrap();
    assert!(fixture.state()["workItemsDecision"].is_object(),
        "panel_decision: the main area needs a native review of this exact request");
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        fixture.app.logic(&fixture.ctx);
        ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
        let state = fixture.state();
        let review = &state["workItemsDecision"];
        if review["options"].as_array().is_some_and(|options| !options.is_empty()) {
            assert_eq!(review["item"], decision);
            return review.clone();
        }
        assert!(Instant::now() < deadline, "panel_decision: the main area needs a native review of this exact request");
        std::thread::yield_now();
    }
}

#[test]
fn panel_decision_returns_to_goal_and_resumes_once() {
    use intcad_project::work_items::WorkItems;
    let mut fixture = Goal::bare();
    let (goal, decision, seen) = decision_review_fixture(&mut fixture);
    let original = fixture.git.text(&["show-ref"]).unwrap();
    let review = open_decision_review(&mut fixture, &goal, &decision, &seen);
    let context = fixture.state()["workItemsContext"].clone();
    let close = json!({"type":"ticket_work_items_decision_close","context":context,"review":review["id"]});
    fixture.send(close).unwrap();
    assert_eq!(fixture.git.text(&["show-ref"]).unwrap(), original);
    assert_eq!(fixture.state()["workItems"]["detail"]["id"], goal);
    let mut review = open_decision_review(&mut fixture, &goal, &decision, &seen);
    let mut choice = json!({"type":"ticket_work_items_decision_choose","context":context,"review":review["id"],
        "option":"unchecked","reason":"The reviewed bracket is acceptable."});
    assert!(fixture.send(choice.clone()).is_err());
    assert_eq!(fixture.git.text(&["show-ref"]).unwrap(), original);
    choice["option"] = json!("reviewed");
    let store = WorkItems::open(&fixture.root).unwrap();
    let main = fixture.git.resolve("main").unwrap();
    fixture.git.text(&["commit", "--allow-empty", "-qm", "Move the reviewed destination"]).unwrap();
    if fixture.send(choice.clone()).is_ok() {
        let result = fixture.inbox(|inbox| inbox["lastResponse"]["item"] == decision);
        assert_eq!(result["lastResponse"]["error"], "changed");
    }
    assert_eq!(store.load(&decision).unwrap().tip, seen);
    assert!(fixture.app.agent_chat.items.is_empty());
    let stale = fixture.inbox(|_| true);
    fixture.git.text(&["update-ref", "refs/heads/main", &main]).unwrap();
    fixture.inbox(|inbox| inbox["generation"] != stale["generation"]);
    fixture.send(json!({"type":"ticket_work_items_decision_close","context":context,"review":review["id"]})).unwrap();
    review = open_decision_review(&mut fixture, &goal, &decision, &seen);
    choice["review"] = review["id"].clone();
    // The decision fixture already binds this goal to the Assistant session; the goal page is
    // loaded so the continuation turn has the Work Items entry.
    ready_assistant(&mut fixture);
    ui::tickets::goal_page_reset(&mut fixture.app, true);
    fixture.app.logic(&fixture.ctx);
    fixture.send(choice.clone()).unwrap();
    let saved = fixture.inbox(|inbox| inbox["lastResponse"]["item"] == decision && inbox["lastResponse"]["error"].is_null());
    assert_eq!(saved["lastResponse"]["operation"], "choose");
    assert!(fixture.send(choice).is_err());
    let selected = store.load(&decision).unwrap();
    assert_ne!(selected.tip, seen);
    let item = selected.item.unwrap();
    let decision = intcad_project::work_items::kinds::decision(&format::item_bytes(&item).unwrap()).unwrap();
    let choice = decision.choice.unwrap();
    assert_eq!(choice.waiver.unwrap().requirements.len(), 1);
    assert_eq!(fixture.state()["workItems"]["detail"]["id"], goal);
    let deadline = Instant::now() + Duration::from_secs(15);
    while !fixture.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })) {
        let inbox = fixture.inbox(|_| true);
        let _ = inbox;
        assert!(Instant::now() < deadline, "the recorded choice did not start a continuation turn");
        fixture.frame(vec![], false, |_| {});
        fixture.app.logic(&fixture.ctx);
        ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
        std::thread::yield_now();
    }
    let turns: Vec<_> = fixture.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::User { text, .. } => Some(text.clone()),
        _ => None,
    }).collect();
    assert_eq!(turns.len(), 1, "exactly one continuation turn: {turns:?}");
    assert_eq!(turns[0], "The person chose Reviewed shape. Continue.",
        "the continuation names the reviewed option's title");
    assert!(!turns[0].contains("reviewed"), "the option's internal id is not shown: {turns:?}");
    assert_eq!(saved["lastResponse"]["optionTitle"], "Reviewed shape",
        "the recorded choice keeps its title for a retry");
    // A stalled retry sends the recorded choice again, not the acceptance-conflict sentence.
    ui::agent_chat::test_stop_turn(&mut fixture.app);
    assert_eq!(ui::agent_chat::test_queue_continuation(&mut fixture.app, "waiting"), true);
    ui::agent_chat::test_expire_handoff(&mut fixture.app);
    ui::agent_chat::test_poll_goal_handoff(&mut fixture.app, &fixture.ctx);
    let context = fixture.state()["workItemsContext"].clone();
    fixture.send(json!({"type":"ticket_work_items_continue_goal","context":context,"goal":goal})).unwrap();
    assert_eq!(ui::agent_chat::test_handoff_text(&fixture.app).as_deref(),
        Some("The person chose Reviewed shape. Continue."),
        "a retried recorded choice names its title");
}

#[test]
fn panel_accept_delivery_reconciles_interruption() {
    let mut fixture = acceptance_goal();
    let main = fixture.git.resolve("main").unwrap();
    let request = fixture.request("accept_review", "acceptance");
    let result = fixture.send(request);
    assert!(result.is_ok(), "panel_accept_delivery: the host opens a review for exact acceptance: {result:?}");
    fixture.settle();
    let shown = fixture.state();
    let reply = &shown["workItemsGoal"];
    assert_eq!(reply["status"], "acceptance_ready", "{reply}");
    assert_eq!(shown["expanded"], true, "the exact acceptance review owns the main area");
    assert_eq!(fixture.git.resolve("main").unwrap(), main, "review alone must not publish");
    let mut accept = fixture.request("accept_deliver", "deliver");
    accept["type"] = json!("ticket_work_items_accept_deliver");
    accept["review"] = reply["review"]["id"].clone();
    accept["checked"] = json!([]);
    ui::tickets::test_panic_next_publication_worker(&fixture.root);
    let release = ui::tickets::test_stall_next_tickets_worker(&mut fixture.app);
    fixture.send(accept.clone()).unwrap();
    assert!(ui::tickets::goal_publishing(&fixture.app));
    assert!(ui::tickets::test_save_blocked(&fixture.app, "file.save", &json!({})));
    assert!(ui::tickets::test_save_blocked(&fixture.app, "file.save_as", &json!({"path": fixture.root.join("Copy.sc")})));
    release.send(()).unwrap();
    fixture.settle_publication();
    let reply = fixture.state()["workItemsGoal"].clone();
    assert_eq!(reply["result"]["status"], "uncertain", "{reply}");
    assert_eq!(fixture.git.resolve("main").unwrap(), main, "a disconnected worker must not claim delivery");
    accept["request"] = json!("retry-old-review");
    assert!(fixture.send(accept).is_err(), "a disconnected approval cannot be replayed");
}

#[test]
fn panel_accept_delivery_reconciles_a_lost_acknowledgement_after_the_write() {
    let mut fixture = acceptance_goal();
    let main = fixture.git.resolve("main").unwrap();
    let request = fixture.request("accept_review", "acceptance");
    fixture.send(request).unwrap();
    fixture.settle();
    let reply = fixture.state()["workItemsGoal"].clone();
    assert_eq!(reply["status"], "acceptance_ready", "{reply}");
    let mut accept = fixture.request("accept_deliver", "deliver");
    accept["type"] = json!("ticket_work_items_accept_deliver");
    accept["review"] = reply["review"]["id"].clone();
    accept["checked"] = json!([]);
    ui::tickets::test_lose_next_publication_completion(&fixture.root);
    fixture.send(accept).unwrap();
    fixture.settle_publication();
    // The accepted delivery wrote its receipt; only the answer was lost.
    let after = fixture.git.resolve("main").unwrap();
    assert_ne!(after, main, "the accepted delivery wrote its receipt");
    let receipts = intcad_project::work_items::deliver::history(&fixture.root, "goal", "refs/heads/main", &after)
        .unwrap().receipts;
    assert_eq!(receipts.len(), 1);
    assert!(receipts[0].present && !receipts[0].undone, "the exact delivery receipt is present");
    let reply = fixture.state()["workItemsGoal"].clone();
    let status = reply["result"]["status"].as_str().unwrap_or("");
    assert!(status == "recorded" || status == "uncertain",
        "a lost acknowledgement after the write reads as recorded or uncertain, never a refusal: {reply}");
}

#[test]
fn panel_accept_delivery_records_only_the_action_the_person_chose() {
    for action in ["deliver", "later", "decline"] {
        let mut fixture = acceptance_goal();
        let main = fixture.git.resolve("main").unwrap();
        let request = fixture.request("accept_review", "acceptance");
        fixture.send(request).unwrap();
        fixture.settle();
        let reply = fixture.state()["workItemsGoal"].clone();
        assert_eq!(reply["status"], "acceptance_ready", "{reply}");
        let mut accept = fixture.request("accept_deliver", "respond");
        accept["type"] = json!(format!("ticket_work_items_accept_{action}"));
        accept["review"] = reply["review"]["id"].clone();
        accept["checked"] = json!([]);
        accept["reason"] = json!("Check the mounting faces again");
        fixture.send(accept).unwrap();
        fixture.settle_publication();
        let reply = fixture.state()["workItemsGoal"].clone();
        assert_eq!(reply["result"]["status"], "recorded", "{action}: {reply}");
        let after = fixture.git.resolve("main").unwrap();
        let tip = fixture.git.resolve(GOAL_REF).unwrap();
        let events = intcad_project::work_items::WorkItems::open(&fixture.root).unwrap().events_at("goal", &tip).unwrap();
        match action {
            "deliver" => {
                assert_ne!(main, after);
                assert_eq!(tip, fixture.tip, "delivery is the only persisted completion");
                let receipts = intcad_project::work_items::deliver::history(&fixture.root, "goal", "refs/heads/main", &after).unwrap().receipts;
                assert_eq!(receipts.len(), 1);
                assert_eq!(receipts[0].event.extra["acceptance"]["reviewer"], "alice");
            }
            "later" => {
                assert_eq!(main, after);
                assert!(events.iter().any(|event| event.kind == "goal_closure" && event.extra.contains_key("acceptance")));
            }
            _ => {
                assert_eq!(main, after);
                assert!(events.iter().any(|event| event.text.as_deref() == Some("Check the mounting faces again")));
                assert_eq!(reply["handed_back"], false);
            }
        }
        let mut close = fixture.request("close", "respond");
        close["tip"] = reply["tip"].clone();
        fixture.send(close).unwrap();
        assert_eq!(fixture.state()["expanded"], false, "closing acceptance returns the main area");
    }
}

#[test]
fn panel_accept_delivery_is_the_only_goal_publication() {
    let mut fixture = acceptance_goal();
    let main = fixture.git.resolve("main").unwrap();
    let confirm = prepare_formal_comparison(&mut fixture, DELIVERY_REF);
    let result = fixture.send(confirm);
    assert!(result.is_err(), "panel_accept_delivery: a goal comparison may not publish");
    assert_eq!(fixture.git.resolve("main").unwrap(), main);
}

#[test]
fn panel_accept_delivery_review_cannot_freeze_after_account_change() {
    let mut fixture = acceptance_goal();
    let before = fixture.git.refs(&["refs/intcad/candidates"]).unwrap();
    let release = ui::tickets::test_stall_next_tickets_worker(&mut fixture.app);
    let request = fixture.request("accept_review", "parked-acceptance");
    fixture.send(request).unwrap();
    fixture.app.account = ui::account::State::with_port(Box::new(Account::signed_in("bob")));
    release.send(()).unwrap();
    fixture.settle();
    assert_eq!(fixture.git.refs(&["refs/intcad/candidates"]).unwrap(), before,
        "panel_accept_delivery: a revoked writer must not freeze a candidate");
}

#[test]
fn panel_accept_delivery_later_refuses_dirty_destination() {
    let mut fixture = acceptance_goal();
    let request = fixture.request("accept_review", "acceptance");
    fixture.send(request).unwrap();
    fixture.settle();
    let reply = fixture.state()["workItemsGoal"].clone();
    assert_eq!(reply["status"], "acceptance_ready", "{reply}");
    std::fs::write(fixture.root.join("Box.sc"), b"saved but unrecorded").unwrap();
    let mut accept = fixture.request("accept_deliver", "accept-later-dirty");
    accept["type"] = json!("ticket_work_items_accept_later");
    accept["review"] = reply["review"]["id"].clone();
    accept["checked"] = json!([]);
    fixture.send(accept).unwrap();
    fixture.settle_publication();
    assert_eq!(fixture.git.resolve(GOAL_REF).unwrap(), fixture.tip,
        "panel_accept_delivery: accepting for later must not close against unrecorded changes");
}

#[test]
fn panel_accept_delivery_decline_projects_the_recorded_return() {
    let mut fixture = acceptance_goal();
    let request = fixture.request("accept_review", "acceptance");
    fixture.send(request).unwrap();
    fixture.settle();
    let reply = fixture.state()["workItemsGoal"].clone();
    let mut accept = fixture.request("accept_deliver", "return-review");
    accept["type"] = json!("ticket_work_items_accept_decline");
    accept["review"] = reply["review"]["id"].clone();
    accept["reason"] = json!("The mounting edge needs another pass");
    fixture.send(accept).unwrap();
    fixture.settle_publication();
    let inbox = fixture.inbox(|inbox| {
        inbox["goals"][0]["seen"].as_str().is_some_and(|seen| Some(seen) != reply["tip"].as_str())
    });
    assert_eq!(inbox["goals"][0]["outcome"]["kind"], "returned",
        "panel_accept_delivery: a recorded return must replace the review offer");
    let store = intcad_project::work_items::WorkItems::open(&fixture.root).unwrap();
    let actor = intcad_project::work_items::Actor::human("alice").unwrap();
    store.comment("goal", &actor, "I have added a note about the edge.", None).unwrap();
    let tip = fixture.git.resolve(GOAL_REF).unwrap();
    let inbox = fixture.inbox(|inbox| inbox["goals"][0]["seen"] == tip);
    assert_eq!(inbox["goals"][0]["outcome"]["kind"], "returned",
        "panel_accept_delivery: a follow-up comment must not bring back the same acceptance offer");
}

fn acceptance_goal() -> Goal {
    let mut fixture = Goal::bare();
    let mut goal = Item::new("goal".into(), "goal", "Finish the box".into());
    intcad_project::work_items::kinds::set_goal(&mut goal, &intcad_project::work_items::kinds::GoalSpec {
        delivery_target: Some("refs/heads/main".into()), design_path: Some("Box.sc".into()),
        removed_requirements: Vec::new(),
    });
    let tree = fixture.git.tree_from(Some(&fixture.tip), &[(Item::path("goal"), Some(format::item_bytes(&goal).unwrap()))]).unwrap();
    let actor = intcad_project::work_items::Actor::human("alice").unwrap();
    let tip = fixture.git.commit_object(&tree, &[fixture.tip.clone()],
        &format!("Work Items: prepare goal\n\n{}", actor.trailers())).unwrap();
    fixture.git.text(&["update-ref", GOAL_REF, &tip, &fixture.tip]).unwrap();
    fixture.tip = tip;
    let context = fixture.state()["workItemsContext"].clone();
    fixture.post(json!({"type":"ticket_work_items_refresh","context":context}));
    fixture.settle_read();
    fixture
}

#[test]
fn panel_delivery_result_reads_evidence_and_undoes() {
    use intcad_project::work_items::{Actor, Integration, deliver::accept_and_deliver_goal};
    let mut fixture = acceptance_goal();
    let actor = Actor::human("alice").unwrap();
    let parent = fixture.git.resolve("main").unwrap();
    let mut integration = Integration::start(&fixture.root, GOAL_REF, DELIVERY_REF).unwrap();
    let review = integration.finish_review(Some("goal"), &actor, "Reviewed box").unwrap();
    drop(integration);
    let delivery = accept_and_deliver_goal(&fixture.root, &actor, "goal", &review.review, &parent, &[]).unwrap();
    let outcome = |inbox: &Value| inbox["goals"].as_array().unwrap().iter().find(|row| row["goal"] == "goal")
        .map_or(Value::Null, |goal| goal["outcome"].clone());
    let delivered = outcome(&fixture.inbox(|inbox| outcome(inbox)["kind"] == "delivered"));
    assert_eq!(delivered["delivery"]["commit"], delivery.commit,
        "panel_delivery_result: the goal must explain the exact recorded delivery");
    assert_eq!(delivered["delivery"]["evidence"]["reviewer"], "alice");
    assert_eq!(delivered["delivery"]["designPath"], "Box.sc",
        "panel_delivery_result: the delivered model entry pins the exact project path");
    assert_eq!(delivered["delivery"]["evidence"]["rows"], json!([]));
    let history = open_goal_history(&mut fixture, &delivery.commit);
    let open = snapshot_open(&mut fixture, &history, "delivered-model");
    fixture.post(open.clone());
    settle_snapshot(&mut fixture);
    let inventory = fixture.state()["workItemsSnapshot"]["view"].clone();
    assert_eq!(inventory["request"]["commit"], delivery.commit);
    let model = snapshot_model(&open, &inventory["request"], "Box.sc", "delivery-model");
    fixture.post(model);
    settle_snapshot(&mut fixture);
    let model = fixture.state()["workItemsSnapshot"]["model"].clone();
    if model["status"] == "ready" {
        let picture = &model["png"];
        let mut move_camera = json!({"type":"ticket_work_items_snapshot_camera","page":open["page"],
            "context":open["context"],"snapshot":inventory["request"]["id"],"model":"obsolete-model",
            "motion":{"mode":"orbit","dx":64,"dy":0}});
        fixture.post(move_camera.clone());
        assert_eq!(fixture.state()["workItemsSnapshot"]["model"]["png"], *picture, "obsolete model cannot turn the preview");
        move_camera["model"] = json!("delivery-model");
        fixture.post(move_camera.clone());
        assert_ne!(fixture.state()["workItemsSnapshot"]["model"]["png"], *picture, "turning shows a different detached view");
        move_camera["motion"] = json!({"mode":"reset"});
        fixture.post(move_camera);
        assert_eq!(fixture.state()["workItemsSnapshot"]["model"]["png"], *picture);
    } else {
        assert_eq!(model["status"], "render_failed", "{model}");
    }
    fixture.post(json!({"type":"ticket_work_items_snapshot_close","page":open["page"],
        "context":open["context"],"snapshot":open["request"]}));
    let page = fixture.state()["workItemsGoalPage"].clone();
    let request = json!({"type":"ticket_work_items_delivery_change_preview", "page":page, "context":history["context"],
        "generation":history["generation"], "item":"goal","target":DELIVERY_REF,"tip":history["tip"],"request":"undo-explained-delivery",
        "commit":delivery.commit,"receiptPath":delivery.receipt,"change":{"operation":"undo"}});
    confirm_delivery_change(&mut fixture, request);
    assert_eq!(fixture.state()["workItemsDeliveryChange"]["result"]["status"], "recorded");
    let undone = outcome(&fixture.inbox(|inbox| outcome(inbox)["kind"] == "undone"));
    assert_eq!(undone["delivery"]["commit"], delivery.commit, "undo still refers to the same delivery");
    open_goal_page(&mut fixture);
    assert_eq!(outcome(&fixture.inbox(|inbox| outcome(inbox)["kind"] == "undone"))["delivery"]["path"], delivery.receipt);
}

#[test]
fn panel_decision_refuses_an_older_requirement_definition() {
    use intcad_project::work_items::WorkItems;
    let mut fixture = Goal::bare();
    let (goal, decision, seen) = decision_review_fixture(&mut fixture);
    let store = WorkItems::open(&fixture.root).unwrap();
    let requirement = store.load(&goal).unwrap().item.unwrap().links[0].id.clone();
    let previous = store.load(&requirement).unwrap();
    let mut revised = previous.item.unwrap();
    revised.title.push_str(" and the slots");
    // Model a valid human definition edit whose carry has not reached the goal.
    let tree = fixture.git.tree_from(Some(&previous.tip), &[
        (Item::path(&requirement), Some(format::item_bytes(&revised).unwrap())),
    ]).unwrap();
    let person = intcad_project::work_items::Actor::human("alice").unwrap();
    let edited = fixture.git.commit_object(&tree, &[previous.tip.clone()],
        &format!("Work Items: edit requirement\n\n{}", person.trailers())).unwrap();
    fixture.git.text(&["update-ref", &WorkItems::task_ref_for(&requirement), &edited, &previous.tip]).unwrap();
    let review = open_decision_review(&mut fixture, &goal, &decision, &seen);
    let option = &review["options"][0];
    assert_eq!(option["ready"], false, "panel_decision: an older requirement cannot be waived by this review");
    assert_eq!(option["requirementChanged"], true, "the person needs to know why this review is stale");
    assert!(option["checks"].as_array().unwrap().iter().any(|check| check["verdict"] == "requirement_changed"),
        "panel_decision: the check row must explain the changed requirement");
    let context = fixture.state()["workItemsContext"].clone();
    assert!(fixture.send(json!({"type":"ticket_work_items_decision_choose","context":context,"review":review["id"],
        "option":"reviewed","reason":"Accept it"})).is_err());
    assert_eq!(store.load(&decision).unwrap().tip, seen);
}

#[test]
fn panel_preview_does_not_drive_pending_recovery() {
    use intcad_project::work_items::Recovery;
    let mut fixture = Goal::bare();
    let (goal, decision, seen) = decision_review_fixture(&mut fixture);
    let review = open_decision_review(&mut fixture, &goal, &decision, &seen);
    let context = fixture.state()["workItemsContext"].clone();
    let action = |kind| json!({"type":kind,"context":context,"review":review["id"],
        "option":"reviewed","dx":25,"dy":12}).to_string();
    ui::tickets::test_pending_recovery(&mut fixture.app, vec![
        Recovery::PublicationCompleted { action: "preview-must-not-recover".into(), paths: vec!["Box.sc".into()] },
    ]);
    for kind in ["ticket_work_items_preview_open", "ticket_work_items_preview_orbit", "ticket_work_items_preview_pan",
        "ticket_work_items_preview_zoom", "ticket_work_items_preview_reset", "ticket_work_items_preview_close",
        "ticket_work_items_decision_close"]
    {
        ui::tickets::receive(&mut fixture.app, &fixture.ctx, &action(kind)).unwrap();
        assert!(ui::tickets::test_recovery_pending(&fixture.app), "{kind} drove recovery on the preview command path");
    }
    fixture.state();
    assert!(!ui::tickets::test_recovery_pending(&fixture.app), "normal lifecycle still owns recovery");
}

#[test]
fn panel_preview_and_review_can_close_without_a_readable_checkout() {
    let mut fixture = Goal::bare();
    let (goal, decision, seen) = decision_review_fixture(&mut fixture);
    let review = open_decision_review(&mut fixture, &goal, &decision, &seen);
    let context = fixture.state()["workItemsContext"].clone();
    fixture.send(json!({"type":"ticket_work_items_preview_open","context":context,
        "review":review["id"],"option":"reviewed"})).unwrap();
    let git = fixture.root.join(".git");
    let unavailable = fixture.root.join(".git-unavailable");
    std::fs::rename(&git, &unavailable).unwrap();
    let close = |kind| json!({"type":kind,"context":context,"review":review["id"],"option":"reviewed"}).to_string();
    let preview = ui::tickets::receive(&mut fixture.app, &fixture.ctx, &close("ticket_work_items_preview_close"));
    let decision = ui::tickets::receive(&mut fixture.app, &fixture.ctx, &close("ticket_work_items_decision_close"));
    std::fs::rename(&unavailable, &git).unwrap();
    assert!(preview.is_ok() && decision.is_ok(), "local dismissal must not require a readable checkout: {preview:?} {decision:?}");
    assert!(fixture.state()["workItemsDecision"].is_null());
}

#[test]
fn panel_preview_keeps_dirty_document_and_binding() {
    let render_picture = std::env::var_os("INTCAD_TEST_DECISION_CAPTURE").is_some();
    if render_picture { ui::gpu::install_cpu_picture_renderer(); }
    let mut fixture = Goal::bare();
    let (goal, decision, seen) = decision_review_fixture(&mut fixture);
    fixture.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    fixture.app.session.selection = vec![solidcraft_engine::Sel::Body { name: "Sphere".into() }];
    assert!(fixture.app.session.is_dirty());
    let design = solidcraft_engine::io::write_design(&fixture.app.session.design());
    let uid = fixture.app.session.uid;
    let camera = fixture.app.cam;
    let selection = fixture.app.session.selection.clone();
    let path = fixture.app.session.path.clone().unwrap();
    let saved = std::fs::read(&path).unwrap();
    let bound = fixture.inbox(|inbox| inbox["goals"].as_array().unwrap().iter()
        .any(|row| row["goal"] == goal && row["session"].is_number()));
    let session = bound["goals"].as_array().unwrap().iter().find(|row| row["goal"] == goal).unwrap()["session"].clone();
    let review = open_decision_review(&mut fixture, &goal, &decision, &seen);
    let context = fixture.state()["workItemsContext"].clone();
    let pin = json!({"type":"ticket_work_items_preview_open","context":context,"review":review["id"],"option":"reviewed"});
    fixture.send(pin).unwrap();
    let first = fixture.state()["workItemsDecision"]["preview"].clone();
    fixture.send(json!({"type":"ticket_work_items_preview_orbit","context":context,"review":review["id"],
        "option":"reviewed","dx":35,"dy":17})).unwrap();
    let rotated = fixture.state()["workItemsDecision"]["preview"].clone();
    assert_ne!(rotated["pose"], first["pose"]);
    if render_picture {
        assert!(first["picture"].as_str().unwrap().starts_with("iVBOR"));
        assert!(rotated["picture"].as_str().unwrap().starts_with("iVBOR"));
        assert_ne!(rotated["picture"], first["picture"]);
    }
    let move_camera = |fixture: &mut Goal, kind| {
        let sent = fixture.send(json!({"type":kind,"context":context,"review":review["id"],"option":"reviewed","dx":30,"dy":-40}));
        assert!(sent.is_ok(), "panel_preview: the detached camera accepts {kind}: {sent:?}");
        fixture.state()["workItemsDecision"]["preview"].clone()
    };
    let zoomed = move_camera(&mut fixture, "ticket_work_items_preview_zoom");
    assert_ne!(zoomed["pose"], rotated["pose"]);
    let panned = move_camera(&mut fixture, "ticket_work_items_preview_pan");
    assert_ne!(panned["pose"], zoomed["pose"]);
    if render_picture {
        assert_ne!(zoomed["picture"], rotated["picture"]);
        assert_ne!(panned["picture"], zoomed["picture"]);
    }
    let reset = move_camera(&mut fixture, "ticket_work_items_preview_reset");
    assert_eq!(reset, first, "Reset restores the initial camera and picture");
    fixture.send(json!({"type":"ticket_work_items_preview_close","context":context,"review":review["id"],"option":"reviewed"})).unwrap();
    assert_eq!(fixture.state()["workItemsDecision"]["id"], review["id"]);
    assert_eq!(fixture.app.session.uid, uid);
    assert_eq!(fixture.app.cam, camera);
    assert_eq!(fixture.app.session.selection, selection);
    assert!(fixture.app.session.is_dirty());
    assert_eq!(solidcraft_engine::io::write_design(&fixture.app.session.design()), design);
    assert_eq!(fixture.app.session.path.as_deref(), Some(path.as_str()));
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    let after = fixture.state();
    assert_eq!(after["workItemsInbox"]["goals"].as_array().unwrap().iter().find(|row| row["goal"] == goal).unwrap()["session"], session);
}


#[test]
fn panel_partial_confirmation_refuses_the_previous_assistant_page_activation() {
    use intcad_project::work_items::{Actor, CreateDraft, WorkItems};

    let mut fixture = Goal::bare();
    let store = WorkItems::open(&fixture.root).unwrap();
    let person = Actor::human("alice").unwrap();
    let requirement = store.create_as(&person, CreateDraft {
        kind: "requirement".into(), title: "Keep the mounting holes".into(),
        description: "Leave the four slots open".into(), extra: serde_json::from_value(json!({"state":"pending"})).unwrap(),
        ..Default::default()
    }).unwrap();
    let goal = store.create_as(&person, CreateDraft {
        kind: "goal".into(), title: "Bracket".into(),
        links: vec![Link { rel: "requires".into(), id: requirement.item.id.clone(), extra: Default::default() }],
        ..Default::default()
    }).unwrap().item.id;
    ui::work_items_session::bind(&mut fixture.app, &goal).unwrap();
    let inbox = fixture.inbox(|inbox| inbox["requests"].as_array().unwrap().iter()
        .any(|row| row["item"] == requirement.item.id));
    let mut web = AssistantWeb::default();
    let mut state = || serde_json::from_str::<Value>(&ui::agent_chat::web::state(&mut fixture.app)).unwrap();
    let old = state();
    web.receive(&mut fixture.app, &fixture.ctx, r#"{"type":"ready"}"#);
    let live: Value = serde_json::from_str(&ui::agent_chat::web::state(&mut fixture.app)).unwrap();
    let mut action = json!({"type":"ticket_work_items_request_respond","activation":old["ticketActivation"],
        "generation":inbox["generation"],"goal":goal,"item":requirement.item.id,"seen":requirement.commit,
        "response":{"kind":"confirm"}});
    assert!(ui::agent_chat::web::act(&mut fixture.app, &fixture.ctx, &action.to_string()).is_err(),
        "panel_partial_confirmation: an earlier Assistant page cannot respond after the page reload");
    assert_ne!(old["ticketActivation"], live["ticketActivation"]);
    assert_eq!(old["workItemsInbox"]["generation"], live["workItemsInbox"]["generation"]);
    assert_eq!(store.load(&requirement.item.id).unwrap().tip, requirement.commit);
    action["activation"] = live["ticketActivation"].clone();
    ui::agent_chat::web::act(&mut fixture.app, &fixture.ctx, &action.to_string()).unwrap();
    fixture.inbox(|inbox| inbox["lastResponse"]["item"] == requirement.item.id && inbox["lastResponse"]["error"].is_null());
    assert_ne!(store.load(&requirement.item.id).unwrap().tip, requirement.commit);
}

#[test]
fn panel_partial_confirmation_and_stale_card() {
    use intcad_project::work_items::{Actor, CreateDraft, WorkItems};
    use ui::tickets::work_items_inbox::{HumanAction, HumanResponse, apply_human};

    let mut fixture = Goal::bare();
    let store = WorkItems::open(&fixture.root).unwrap();
    let person = Actor::human("alice").unwrap();
    let ideas: Vec<_> = ["Keep the mounting holes", "Inspect the finish"].into_iter().map(|title| {
        store.create_as(&person, CreateDraft {
            kind: "requirement".into(), title: title.into(),
            extra: serde_json::from_value(json!({"state":"pending","source":{"kind":"person","quote":title}})).unwrap(),
            ..Default::default()
        }).unwrap().item.id
    }).collect();
    let goal = store.create_as(&person, CreateDraft {
        kind: "goal".into(), title: "Bracket".into(), links: ideas.iter().map(|id| Link {
            rel: "requires".into(), id: id.clone(), extra: Default::default(),
        }).collect(), ..Default::default()
    }).unwrap();
    let id = &goal.item.id;
    // An already-open task branch lets confirmation land but prevents its tree-only carry.
    let owner = Temp::new("pending-carry");
    let copy = owner.join("copy");
    fixture.git.text(&["worktree", "add", copy.to_str().unwrap(), &format!("task/{id}")]).unwrap();
    fixture.worktrees.push(copy.clone());
    fixture.worktree_owners.push(owner);
    ui::work_items_session::bind(&mut fixture.app, id).unwrap();
    let first = fixture.inbox(|inbox| inbox["requests"].as_array().unwrap().iter().filter(|row| row["goal"] == *id).count() == 2);
    let request = first["requests"].as_array().unwrap().iter().find(|row| row["item"] == ideas[0]).unwrap();
    let saved = |action| HumanResponse {
        generation: first["generation"].as_u64().unwrap(), goal: id.clone(), item: ideas[0].clone(),
        seen: request["seen"].as_str().unwrap().into(), action,
    };
    apply_human(&mut fixture.app, saved(HumanAction::Confirm)).unwrap();
    let partial = fixture.inbox(|inbox| inbox["lastResponse"]["item"] == ideas[0]);
    assert_eq!(partial["lastResponse"]["skippedGoals"], json!([id]));
    let outstanding = partial["requests"].as_array().unwrap();
    assert!(outstanding.iter().any(|row| row["item"] == ideas[1] && row["kind"] == "confirm"));
    let carry = outstanding.iter().find(|row| row["item"] == ideas[0] && row["kind"] == "carry")
        .expect("panel_partial_confirmation: the confirmed requirement still has a derived carry request");
    let mut reopened_session = Session::default();
    reopened_session.path = fixture.app.session.path.clone();
    reopened_session.mark_saved();
    let mut reopened = SolveApp::new(reopened_session, Default::default());
    reopened.account = ui::account::State::with_port(Box::new(Account::signed_in("alice")));
    reopened.preferences.part_tickets = true;
    reopened.preferences.unreleased_features = true;
    ui::tickets::set_host(&mut reopened, true);
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        reopened.logic(&fixture.ctx);
        ui::tickets::poll_background(&mut reopened, &fixture.ctx);
        let state: Value = serde_json::from_str(&ui::tickets::page_state(&mut reopened)).unwrap();
        let inbox = &state["workItemsInbox"];
        if inbox["loaded"] == true {
            assert!(inbox["lastResponse"].is_null());
            let rows = inbox["requests"].as_array().unwrap();
            assert!(rows.iter().any(|row| row["item"] == ideas[0] && row["kind"] == "carry"));
            assert!(rows.iter().any(|row| row["item"] == ideas[1] && row["kind"] == "confirm"));
            break;
        }
        assert!(Instant::now() < deadline, "the reopened inbox did not load");
        std::thread::yield_now();
    }
    let before = fixture.git.text(&["show-ref"]).unwrap();
    let chat_state: Value = serde_json::from_str(&ui::agent_chat::web::state(&mut fixture.app)).unwrap();
    let stale = json!({"type":"ticket_work_items_request_respond","activation":chat_state["ticketActivation"],"generation":first["generation"],"goal":id,
        "item":ideas[0],"seen":request["seen"],"response":{"kind":"confirm"}});
    assert!(ui::agent_chat::web::act(&mut fixture.app, &fixture.ctx, &stale.to_string()).is_err());
    assert_eq!(fixture.git.text(&["show-ref"]).unwrap(), before);
    assert!(!fixture.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })));

    fixture.git.text(&["worktree", "remove", copy.to_str().unwrap()]).unwrap();
    let response = |row: &Value, action: Value| json!({
        "type":"ticket_work_items_request_respond","generation":partial["generation"],"goal":id,
        "item":row["item"],"seen":row["seen"],"response":action,
    });
    let mut retry = response(carry, json!({"kind":"carry"}));
    retry["context"] = fixture.state()["workItemsContext"].clone();
    fixture.send(retry).unwrap();
    let after = fixture.inbox(|inbox| inbox["requests"].as_array().unwrap().iter().all(|row| row["kind"] != "carry"));
    let definition = store.load(&ideas[0]).unwrap();
    let tip = store.load(id).unwrap().tip;
    let path = Item::path(&ideas[0]);
    assert_eq!(fixture.git.blob(&tip, &path).unwrap(), fixture.git.blob(&definition.tip, &path).unwrap());
    let pending = after["requests"].as_array().unwrap().iter().find(|row| row["item"] == ideas[1]).unwrap();
    let edit = json!({"type":"ticket_work_items_request_respond","activation":chat_state["ticketActivation"],"generation":after["generation"],"goal":id,
        "item":ideas[1],"seen":pending["seen"],"response":{"kind":"edit","title":"Keep the finish intact",
        "constraint":{"kind":"volume","design":"Box.sc","max_mm3":123.0}}});
    ui::agent_chat::web::act(&mut fixture.app, &fixture.ctx, &edit.to_string()).unwrap();
    let edited = fixture.inbox(|inbox| inbox["requests"].as_array().unwrap().iter().any(|row| row["item"] == ideas[1] && row["edited"] == true));
    let row = edited["requests"].as_array().unwrap().iter().find(|row| row["item"] == ideas[1]).unwrap();
    assert_eq!(row["kind"], "confirm");
    assert_eq!(row["source"]["quote"], "Inspect the finish");
    assert_eq!(row["constraint"]["max_mm3"], 123.0);
    let chat: Value = serde_json::from_str(&ui::agent_chat::web::state(&mut fixture.app)).unwrap();
    assert_eq!(chat["workItemsInbox"], edited);
    fixture.app.account = ui::account::State::with_port(Box::new(Account::signed_in("")));
    assert!(ui::agent_chat::web::act(&mut fixture.app, &fixture.ctx, &edit.to_string()).is_err());
}

#[test]
fn a_person_removes_a_requirement_from_the_goal_and_only_that_link_changes() {
    use intcad_project::work_items::{Actor, CreateDraft, WorkItems};

    let mut fixture = Goal::bare();
    let store = WorkItems::open(&fixture.root).unwrap();
    let person = Actor::human("alice").unwrap();
    let ideas: Vec<_> = ["Keep the mounting holes", "Inspect the finish"].into_iter().map(|title| {
        store.create_as(&person, CreateDraft {
            kind: "requirement".into(), title: title.into(),
            extra: serde_json::from_value(json!({"state":"pending","source":{"kind":"person","quote":title}})).unwrap(),
            ..Default::default()
        }).unwrap().item.id
    }).collect();
    let goal = store.create_as(&person, CreateDraft {
        kind: "goal".into(), title: "Bracket".into(), links: ideas.iter().map(|id| Link {
            rel: "requires".into(), id: id.clone(), extra: Default::default(),
        }).collect(), ..Default::default()
    }).unwrap();
    let id = &goal.item.id;
    ui::work_items_session::bind(&mut fixture.app, id).unwrap();
    let goal_row = |inbox: &Value| inbox["goals"].as_array().unwrap().iter().find(|row| row["goal"] == *id).cloned();
    let first = fixture.inbox(|inbox| goal_row(inbox).is_some_and(|row| row["requirements"].as_array().unwrap().len() == 2));
    let row = goal_row(&first).unwrap();
    let removed = row["requirements"].as_array().unwrap().iter().find(|row| row["item"] == ideas[0]).unwrap().clone();
    let context = fixture.state()["workItemsContext"].clone();
    let unlink = |goal_seen: &Value| json!({
        "type":"ticket_work_items_request_respond","context":context,"generation":first["generation"],"goal":id,
        "item":ideas[0],"seen":removed["seen"],"response":{"kind":"unlink","goalSeen":goal_seen},
    });
    let before = fixture.git.text(&["show-ref"]).unwrap();
    let _ = fixture.send(unlink(&json!("an-older-goal-tip")));
    assert_eq!(fixture.git.text(&["show-ref"]).unwrap(), before, "a removal pinned to an older goal writes nothing");

    let requirement_tips: Vec<_> = ideas.iter().map(|idea| store.load(idea).unwrap().tip).collect();
    fixture.send(unlink(&row["seen"])).unwrap();
    let after = fixture.inbox(|inbox| inbox["lastResponse"]["operation"] == "unlink"
        && goal_row(inbox).is_some_and(|row| row["requirements"].as_array().unwrap().len() == 1));
    assert!(after["lastResponse"]["error"].is_null(), "{after}");
    let left = goal_row(&after).unwrap();
    assert_eq!(left["requirements"][0]["item"], ideas[1]);
    assert_ne!(left["seen"], row["seen"], "the goal moved, so its review is read again");
    let definition = store.load(id).unwrap();
    assert_eq!(definition.item.as_ref().unwrap().links.iter().filter(|link| link.rel == "requires").map(|link| &link.id).collect::<Vec<_>>(), vec![&ideas[1]]);
    let now: Vec<_> = ideas.iter().map(|idea| store.load(idea).unwrap().tip).collect();
    assert_eq!(now, requirement_tips, "the requirements themselves are kept unchanged");
}

fn delegate(fixture: &mut Goal) -> Value {
    let state = fixture.state();
    let context = &state["workItemsContext"];
    fixture.send(json!({"type":"ticket_work_items_delegate_goal","context":context,"request":"delegate",
        "draft":{"description":"Improve the bracket","design":"Box.sc","requirements":["Keep the mounting holes","Check the finish"],"extract":true}}))
        .expect("the native handoff admits a goal with requirements");
    settle_delegation(fixture)
}

fn settle_delegation(fixture: &mut Goal) -> Value {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        fixture.app.logic(&fixture.ctx);
        ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
        let receipt = fixture.state()["workItems"]["definitionReceipt"].clone();
        if receipt["request"] == "delegate" {
            return receipt;
        }
        assert!(Instant::now() < deadline, "{receipt}");
        std::thread::yield_now();
    }
}

fn ready_assistant(fixture: &mut Goal) {
    ready_assistant_offering(fixture, None);
}

/// A ready assistant whose open session says whether it was offered the Work Items tools
/// (`None`: a test backend with no such session).
fn ready_assistant_offering(fixture: &mut Goal, offered: Option<bool>) {
    use ui::agent_chat::backend::{ChatBackend, Event, PromptPart};
    struct Ready(Option<bool>);
    impl ChatBackend for Ready {
        fn poll(&mut self) -> Vec<Event> { Vec::new() }
        fn prompt(&mut self, _: &[PromptPart]) {}
        fn cancel(&mut self) {}
        fn new_session(&mut self) {}
        fn answer_permission(&mut self, _: u64, _: Option<&str>) {}
        fn authenticate(&mut self, _: &str) {}
        fn shutdown(&mut self, _: bool) {}
        fn offered_work_tools(&self) -> Option<bool> { self.0 }
    }
    ui::agent_chat::install_test_backend(&mut fixture.app, Box::new(Ready(offered)));
}

fn open_assistant_action(fixture: &mut Goal, id: &str, title: Option<&str>) -> Value {
    let inbox = fixture.inbox(|inbox| inbox["goals"].as_array().unwrap().iter()
        .any(|goal| goal["goal"] == id && title.is_none_or(|title| goal["title"] == title)));
    let goal = inbox["goals"].as_array().unwrap().iter().find(|goal| goal["goal"] == id).unwrap();
    // A person's press sends no attempt id, exactly as the page does.
    json!({"type":"ticket_work_items_resume_goal","context":fixture.state()["workItemsContext"],
        "generation":inbox["generation"],"goal":id,"seen":goal["seen"]})
}

fn await_preset(fixture: &mut Goal) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !fixture.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })) {
        assert!(Instant::now() < deadline, "the goal's preset was not sent");
        fixture.frame(vec![], false, |_| {});
        fixture.app.logic(&fixture.ctx);
        ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
        std::thread::yield_now();
    }
}

#[test]
fn panel_delegate_records_two_requirements_before_chat() {
    use intcad_project::work_items::{WorkItems, kinds};
    let mut fixture = Goal::bare();
    let receipt = delegate(&mut fixture);
    assert_eq!(receipt["status"], "recorded", "{receipt}");
    assert_eq!(receipt["actor"], fixture.state()["workItemsSelfActor"]["human"],
        "a person's own create names the signed-in account: {receipt}");
    let id = receipt["item"].as_str().unwrap();
    let store = WorkItems::open(&fixture.root).unwrap();
    let found = store.load(id).unwrap();
    let item = found.item.unwrap();
    assert_eq!(item.links.len(), 2, "{item:?}");
    let goal = store.git().blob(&found.tip, &Item::path(id)).unwrap().unwrap();
    let spec = kinds::goal(&goal).unwrap();
    assert_eq!(spec.delivery_target.as_deref(), Some("refs/heads/main"));
    assert_eq!(item.extra["design_path"], "Box.sc");
    for link in item.links {
        let requirement = store.load(&link.id).unwrap();
        let path = Item::path(&link.id);
        let carried = store.git().blob(&found.tip, &path).unwrap().unwrap();
        assert_eq!(store.git().blob(&requirement.tip, &path).unwrap().unwrap(), carried);
        assert_eq!(kinds::requirement(&carried).unwrap().state, kinds::RequirementState::Confirmed);
    }
    assert!(!fixture.app.agent_chat.open);
    ready_assistant(&mut fixture);
    let action = auto_open_assistant_action(&mut fixture, id, None);
    fixture.send(action).unwrap();
    await_preset(&mut fixture);
    let prompts: Vec<_> = fixture.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::User { text, .. } => Some(text),
        _ => None,
    }).collect();
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].contains("documents") && prompts[0].contains("contribution copy"), "{prompts:?}");
    assert!(fixture.app.agent_chat.open);
    let inbox = fixture.inbox(|inbox| inbox["goals"].as_array().unwrap().iter().any(|goal| goal["goal"] == id && goal["session"].is_number()));
    let goal = inbox["goals"].as_array().unwrap().iter().find(|goal| goal["goal"] == id).unwrap();
    assert_eq!(goal["designName"], "Box");
    assert_eq!(goal["assistantAvailable"], true);
}

#[test]
fn panel_delegate_opens_the_design_from_the_project_inventory() {
    let mut fixture = Goal::bare();
    let other = fixture.root.join("Other.sc");
    std::fs::copy(fixture.root.join("Box.sc"), &other).unwrap();
    let manifest = fixture.root.join(".intcad/project.toml");
    let input = std::fs::read_to_string(&manifest).unwrap();
    assert!(input.contains("designs = [\"Box.sc\"]"));
    std::fs::write(&manifest, input.replace("designs = [\"Box.sc\"]", "designs = [\"Box.sc\", \"Other.sc\"]")).unwrap();
    fixture.git.text(&["add", ".intcad/project.toml", "Other.sc"]).unwrap();
    fixture.git.text(&["commit", "-m", "Add second design"]).unwrap();
    let state = fixture.state();
    fixture.send(json!({"type":"ticket_work_items_delegate_goal","context":state["workItemsContext"],"request":"delegate",
        "draft":{"description":"Improve the second design","design":"Other.sc","requirements":[]}})).unwrap();
    let receipt = settle_delegation(&mut fixture);
    assert_eq!(receipt["status"], "recorded", "{receipt}");
    let action = auto_open_assistant_action(&mut fixture, receipt["item"].as_str().unwrap(), None);
    fixture.send(action).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while !fixture.app.agent_chat.open {
        assert!(Instant::now() < deadline);
        fixture.app.logic(&fixture.ctx);
        ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
    }
    assert_eq!(fixture.app.session.path.as_deref(), other.to_str());
    assert_eq!(ui::documents::open_sessions(&fixture.app).len(), 2);
}

#[test]
fn panel_delegate_retry_does_not_duplicate_goal() {
    use intcad_project::work_items::{Actor, WorkItems};
    let mut fixture = Goal::bare();
    let unrelated = ui::work_items_session::bind(&mut fixture.app, "unrelated").unwrap();
    let first = delegate(&mut fixture);
    assert_eq!(first["status"], "recorded", "{first}");
    let store = WorkItems::open(&fixture.root).unwrap();
    let id = first["item"].as_str().unwrap();
    store.comment(id, &Actor::human("bob").unwrap(), "I can review the finish.", None).unwrap();
    let found = store.load(id).unwrap();
    let mut goal = found.item.unwrap();
    goal.title = "Improve the bracket and its finish".into();
    store.edit_as(&Actor::human("alice").unwrap(), &goal, Some(&found.tip), None).unwrap();
    let refs = fixture.git.text(&["show-ref"]).unwrap();
    assert!(!fixture.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })));
    ui::work_items_session::end(&mut fixture.app, &unrelated).unwrap();
    ready_assistant(&mut fixture);
    let action = auto_open_assistant_action(&mut fixture, id, Some(&goal.title));
    fixture.send(action.clone()).unwrap();
    await_preset(&mut fixture);
    assert!(fixture.send(action).is_err());
    assert_eq!(fixture.app.agent_chat.items.iter().filter(|item| matches!(item, ui::agent_chat::Item::User { .. })).count(), 1);
    assert_eq!(fixture.git.text(&["show-ref"]).unwrap(), refs);
}

const A01_VOLUME: &str = "Volume at most 20,000 cubic millimeters";
const A01_ENVELOPE: &str = "Fits in 20 x 30 x 35 mm";

/// Acceptance case A01's hand-off as the New goal form sends it: each requirement keeps the
/// person's words and carries the limit they chose for it.
fn a01_draft() -> Value {
    json!({"description":"Make the box fit the pocket","design":"Box.sc","extract":false,"requirements":[
        {"text":A01_VOLUME,"constraint":{"kind":"volume","design":"Box.sc","max_mm3":20000.0}},
        {"text":A01_ENVELOPE,"constraint":{"kind":"envelope","design":"Box.sc","max_mm":[20.0,30.0,35.0]}},
        "Keep the corners sharp",
    ]})
}

fn delegate_a01(fixture: &mut Goal) -> Value {
    delegate_draft(fixture, a01_draft())
}

/// Hand a goal over with the panel's own message, as the New goal form sends it.
fn delegate_draft(fixture: &mut Goal, draft: Value) -> Value {
    let context = fixture.state()["workItemsContext"].clone();
    fixture.send(json!({"type":"ticket_work_items_delegate_goal","context":context,"request":"delegate","draft":draft}))
        .expect("the native hand-off admits requirements typed in the form");
    settle_delegation(fixture)
}

#[test]
fn panel_delegate_records_the_limits_typed_in_the_form_and_shows_them_as_app_measured() {
    use intcad_project::work_items::{WorkItems, kinds};
    let mut fixture = Goal::bare_box([40, 40, 40]);
    let receipt = delegate_a01(&mut fixture);
    assert_eq!(receipt["status"], "recorded", "{receipt}");
    let id = receipt["item"].as_str().unwrap().to_owned();
    let store = WorkItems::open(&fixture.root).unwrap();
    let found = store.load(&id).unwrap();
    let links: Vec<String> = found.item.unwrap().links.into_iter().map(|link| link.id).collect();
    assert_eq!(links.len(), 3);
    let stored = |at: usize| store.load(&links[at]).unwrap().item.unwrap();
    assert_eq!(stored(0).title, A01_VOLUME);
    assert_eq!(stored(0).extra["volume_limit"], json!({"path":"Box.sc","max_mm3":20000.0}));
    assert_eq!(stored(1).title, A01_ENVELOPE);
    assert_eq!(stored(1).extra["envelope"], json!({"path":"Box.sc","max_mm":[20.0,30.0,35.0]}));
    assert!(stored(2).extra.get("volume_limit").is_none() && stored(2).extra.get("envelope").is_none());
    for link in &links {
        let carried = store.git().blob(&found.tip, &Item::path(link)).unwrap().unwrap();
        let spec = kinds::requirement(&carried).unwrap();
        assert_eq!(spec.state, kinds::RequirementState::Confirmed, "a form requirement is in force at once");
    }
    // Goal detail and the acceptance page read these rows: the two limits are the app's to
    // measure (and it measured the 40 mm box as too big), the plain one is the person's.
    let inbox = fixture.inbox(|inbox| inbox["goals"].as_array().unwrap().iter()
        .any(|goal| goal["goal"] == id.as_str() && goal["requirements"].as_array().is_some_and(|rows| rows.len() == 3)));
    let goal = inbox["goals"].as_array().unwrap().iter().find(|goal| goal["goal"] == id.as_str()).unwrap();
    let row = |item: &str| goal["requirements"].as_array().unwrap().iter().find(|row| row["item"] == item).unwrap().clone();
    let volume = row(&links[0]);
    assert_eq!(volume["title"], A01_VOLUME);
    assert_eq!(volume["constraint"], json!({"kind":"volume","design":"Box.sc","max_mm3":20000.0}), "{volume}");
    assert_eq!(volume["verdict"], "miss", "the app measured it: {volume}");
    assert_eq!(volume["measured"], 64000.0, "{volume}");
    let envelope = row(&links[1]);
    assert_eq!(envelope["constraint"], json!({"kind":"envelope","design":"Box.sc","max_mm":[20.0,30.0,35.0]}), "{envelope}");
    assert_eq!(envelope["verdict"], "miss", "the app measured it: {envelope}");
    assert_eq!(envelope["extentsMm"], json!([40.0, 40.0, 40.0]), "{envelope}");
    let plain = row(&links[2]);
    assert_eq!(plain["constraint"], json!({"kind":"manual"}), "{plain}");
    assert_eq!(plain["verdict"], "uncovered", "{plain}");
}

#[test]
fn panel_delegate_refuses_an_invalid_limit_natively_and_records_nothing() {
    let mut fixture = Goal::bare_box([40, 40, 40]);
    let before = fixture.git.text(&["show-ref"]).unwrap();
    let context = fixture.state()["workItemsContext"].clone();
    let limit = |constraint: Value| {
        let mut draft = a01_draft();
        draft["requirements"][1]["constraint"] = constraint;
        draft
    };
    for (name, draft) in [
        ("a zero extent", limit(json!({"kind":"envelope","design":"Box.sc","max_mm":[20.0,0.0,35.0]}))),
        ("a negative volume", limit(json!({"kind":"volume","design":"Box.sc","max_mm3":-5.0}))),
        ("a missing extent", limit(json!({"kind":"envelope","design":"Box.sc","max_mm":[20.0,30.0]}))),
        ("a limit on a design that is not the goal's", limit(json!({"kind":"volume","design":"Other.sc","max_mm3":5.0}))),
    ] {
        let refused = fixture.send(json!({"type":"ticket_work_items_delegate_goal","context":context,
            "request":"refused","draft":draft}));
        assert!(refused.is_err(), "{name} is refused when the form sends it");
        fixture.app.logic(&fixture.ctx);
        ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
        let state = fixture.state();
        assert!(state["workItemsDelegatedDefinitionPending"].is_null(), "{name}: nothing waits to be checked: {state}");
        assert_eq!(state["workItemsHandoffNotice"],
            "A requirement\u{2019}s limit is not valid, so the goal was not saved. Correct the limit and hand the goal over again.",
            "{name}: the refusal says what was wrong in plain words");
        assert_eq!(fixture.git.text(&["show-ref"]).unwrap(), before, "{name}: nothing was recorded");
    }
    // The refusal leaves the form usable: the corrected hand-off is recorded.
    let receipt = delegate_a01(&mut fixture);
    assert_eq!(receipt["status"], "recorded", "{receipt}");
}

#[test]
fn panel_delegate_goal_opens_from_goal_home_without_a_refresh() {
    let mut fixture = Goal::bare();
    let receipt = delegate(&mut fixture);
    assert_eq!(receipt["status"], "recorded", "{receipt}");
    let id = receipt["item"].as_str().unwrap().to_owned();
    // Goal Home renders its own inbox scan, so the recorded goal is listed there. Its card and
    // "Review work" post this open, with no manual Refresh first.
    fixture.inbox(|inbox| inbox["goals"].as_array().unwrap().iter().any(|goal| goal["goal"] == id));
    let context = fixture.state()["workItemsContext"].clone();
    fixture.send(json!({"type":"ticket_work_items_open","context":context,"id":id}))
        .expect("the goal the hand-off recorded answers this open, from Goal Home without a manual Refresh");
    fixture.settle_read();
    let state = fixture.state();
    assert_eq!(state["workItems"]["detail"]["id"], id,
        "the goal the hand-off recorded opens from Goal Home without a manual Refresh: {state}");
}

#[test]
fn panel_delegate_worker_keeps_the_persons_selection() {
    let mut fixture = Goal::bare();
    // The person leaves the goal form to read the goal already listed while the worker writes.
    let context = fixture.state()["workItemsContext"].clone();
    fixture.send(json!({"type":"ticket_work_items_open","context":context,"id":"goal"}))
        .expect("the goal already listed opens before the worker finishes");
    fixture.settle_read();
    assert_eq!(fixture.state()["workItems"]["detail"]["id"], "goal");
    let receipt = delegate(&mut fixture);
    assert_eq!(receipt["status"], "recorded", "{receipt}");
    let id = receipt["item"].as_str().unwrap().to_owned();
    assert_ne!(id, "goal");
    let state = fixture.state();
    assert_eq!(state["workItems"]["detail"]["id"], "goal",
        "the worker finishing does not move the person off the item they were reading: {state}");
    assert!(state["workItems"]["items"].as_array().unwrap().iter().any(|row| row["id"] == id),
        "the list gains the goal the worker recorded without moving the person: {state}");
    // The goal still opens when the person chooses it.
    let context = state["workItemsContext"].clone();
    fixture.send(json!({"type":"ticket_work_items_open","context":context,"id":id}))
        .expect("the recorded goal answers this open when the person chooses it");
    fixture.settle_read();
    assert_eq!(fixture.state()["workItems"]["detail"]["id"], id,
        "the recorded goal opens when the person chooses it: {}", fixture.state());
}

#[test]
fn panel_delegate_changed_account_cannot_retry_the_recorded_goal() {
    let mut fixture = Goal::bare();
    let unrelated = ui::work_items_session::bind(&mut fixture.app, "unrelated").unwrap();
    let first = delegate(&mut fixture);
    assert_eq!(first["status"], "recorded", "{first}");
    ui::work_items_session::end(&mut fixture.app, &unrelated).unwrap();
    let action = auto_open_assistant_action(&mut fixture, first["item"].as_str().unwrap(), None);
    let refs = fixture.git.text(&["show-ref"]).unwrap();
    fixture.app.account = ui::account::State::with_port(Box::new(Account::signed_in("bob")));
    assert!(fixture.send(action).is_err());
    assert_eq!(fixture.git.text(&["show-ref"]).unwrap(), refs);
    assert!(!fixture.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })));
}

#[test]
fn panel_delegate_pending_is_read_only_for_the_next_account() {
    for written in [false, true] {
        let mut fixture = Goal::bare();
        let mut draft = json!({"type":"ticket_work_items_delegate_goal","context":fixture.state()["workItemsContext"],
            "request":"earlier","draft":{"description":"Pending goal","design":if written { "Box.sc" } else { "Missing.sc" },"requirements":[]}});
        fixture.send(draft.clone()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        if written {
            while fixture.git.text(&["for-each-ref", "refs/heads/task"]).unwrap().lines().count() < 2 {
                assert!(Instant::now() < deadline, "the original write did not reach the repository");
                std::thread::yield_now();
            }
        }
        fixture.app.account = ui::account::State::with_port(Box::new(Account::signed_in("bob")));
        loop {
            fixture.app.logic(&fixture.ctx);
            ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
            if fixture.state()["workItemsOwned"] != true { break }
            assert!(Instant::now() < deadline, "the original write did not settle");
            std::thread::yield_now();
        }
        let state = fixture.state();
        assert_eq!(state["workItemsDelegatedDefinitionPending"]["request"], "earlier",
            "panel_delegate_pending: preserve Alice's unresolved request across account switch");
        assert_eq!(state["workItemsDelegatedDefinitionPending"]["description"], "Pending goal",
            "panel_delegate_pending: the stopped request keeps the text that finishes it");
        draft["context"] = state["workItemsContext"].clone();
        draft["draft"]["design"] = json!("Box.sc");
        assert!(fixture.send(draft.clone()).is_err());
        draft["request"] = json!("fresh");
        assert!(fixture.send(draft.clone()).is_err());
        fixture.send(json!({"type":"ticket_work_items_delegate_goal_check","context":state["workItemsContext"],"request":"earlier"})).unwrap();
        loop {
            fixture.app.logic(&fixture.ctx);
            ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
            let state = fixture.state();
            if state["workItemsDelegatedDefinitionPending"].is_null() {
                assert_eq!(state["workItems"]["definitionReceipt"]["status"], if written { "recorded" } else { "absent" });
                break;
            }
            assert!(Instant::now() < deadline, "the original write did not reconcile");
            std::thread::yield_now();
        }
        assert_eq!(fixture.git.text(&["for-each-ref", "refs/heads/task"]).unwrap().lines().count(), if written { 2 } else { 1 });
        assert!(!fixture.app.agent_chat.open);
    }
}

#[test]
fn a_stopped_handoff_keeps_its_draft_when_tickets_reopens() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    let (_, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let context = usable.state()["workItemsContext"].clone();
    usable.send(json!({"type":"ticket_work_items_delegate_goal","context":context,"request":"stopped",
        "draft":{"description":"Improve the bracket","design":"Missing.sc","requirements":["Keep the holes"],"extract":true}})).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    let stopped = loop {
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
        let state = usable.state();
        let pending = &state["workItemsDelegatedDefinitionPending"];
        if pending["request"] == "stopped" { break pending.clone(); }
        assert!(Instant::now() < deadline, "the stopped handoff was not kept: {}", state["workItems"]);
        std::thread::yield_now();
    };
    assert_eq!(stopped["description"], "Improve the bracket",
        "the stopped request keeps the text that would finish it");
    assert_eq!(stopped["design"], "Missing.sc");
    assert_eq!(stopped["requirements"], json!(["Keep the holes"]));
    assert_eq!(stopped["extract"], true);
    // Closing and reopening Tickets keeps the action and the text it would resubmit.
    ui::tickets::test_close_page(&mut usable.app);
    ui::tickets::page_reopened(&mut usable.app);
    settle_ready_window(&mut usable);
    let reopened = usable.state();
    assert_eq!(reopened["workItemsDelegatedDefinitionPending"]["request"], "stopped",
        "reopening Tickets keeps the handoff that can be finished");
    assert_eq!(reopened["workItemsDelegatedDefinitionPending"]["description"], "Improve the bracket");
}

#[test]
fn panel_delegate_explains_existing_conversation_on_both_attempts() {
    let mut fixture = Goal::bare();
    fixture.app.agent_chat.input = "Unsent message".into();
    let receipt = delegate(&mut fixture);
    let action = auto_open_assistant_action(&mut fixture, receipt["item"].as_str().unwrap(), None);
    for _ in 0..2 {
        fixture.send(action.clone()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            fixture.app.logic(&fixture.ctx);
            ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
            let state = fixture.state();
            if let Some(notice) = state["workItemsHandoffNotice"].as_str() {
                assert!(notice.contains("already has a conversation") && notice.contains("start a new conversation"), "{notice}");
                break;
            }
            assert!(Instant::now() < deadline, "panel_delegate: the existing conversation needs an explanation and next step");
            std::thread::yield_now();
        }
    }
    assert_eq!(fixture.app.agent_chat.input, "Unsent message");
}

#[test]
fn panel_delegate_closing_the_owning_tab_releases_the_binding() {
    let mut fixture = Goal::bare();
    ui::work_items_session::bind(&mut fixture.app, "goal").unwrap();
    open_other_work_design(&mut fixture);
    ui::documents::close(&mut fixture.app, 0, true);
    ui::work_items_session::bind(&mut fixture.app, "next-goal").expect("closing the owner frees the binding");
}

struct Account {
    label: &'static str,
    event: Option<ui::account::LifecycleEvent>,
}
impl Account {
    fn signed_in(label: &'static str) -> Self { Self { label, event: None } }
    fn lifecycle(label: &'static str, event: ui::account::LifecycleEvent) -> Self { Self { label, event: Some(event) } }
}
impl AccountPort for Account {
    fn view(&self) -> AccountView {
        AccountView { signed_in: !self.label.is_empty(), account_label: (!self.label.is_empty()).then(|| self.label.into()), ..AccountView::signed_out() }
    }
    fn refresh_status(&mut self) -> Result<AccountView, Refusal> { Ok(self.view()) }
    fn delete_account_guide(&self) -> DeleteAccountGuide { DeleteAccountGuide { help_url: "", steps: &[] } }
    fn own_model_view(&self) -> Option<OwnModelView> { None }
    fn begin_device_code(&self) -> Result<DeviceCode, Refusal> { unreachable!() }
    fn sign_in(&mut self) -> Result<(), Refusal> { unreachable!() }
    fn sign_out(&mut self) -> Result<(), Refusal> { unreachable!() }
    fn switch_account(&mut self) -> Result<(), Refusal> { unreachable!() }
    fn take_lifecycle_event(&mut self) -> Option<ui::account::LifecycleEvent> { self.event.take() }
}

struct Goal {
    app: SolveApp,
    web: AssistantWeb,
    ctx: egui::Context,
    root: PathBuf,
    git: Git,
    tip: String,
    worktrees: Vec<PathBuf>,
    worktree_owners: Vec<Temp>,
    // Fields drop after Drop::drop in declaration order; the owned folder goes last.
    #[allow(dead_code)] // owned for its Drop, never otherwise read
    root_owner: Temp,
}

impl Drop for Goal {
    fn drop(&mut self) {
        for worktree in &self.worktrees {
            let _ = self.git.text(&["worktree", "remove", "--force", worktree.to_str().unwrap()]);
            let _ = std::fs::remove_dir_all(worktree);
        }
        let _ = self.git.text(&["worktree", "prune"]);
    }
}

impl Goal {
    fn new() -> Self {
        Self::build(&[], true, true)
    }

    fn bare() -> Self {
        Self::build(&[], false, true)
    }

    fn bare_signed_out() -> Self {
        Self::build(&[], false, false)
    }

    fn with_branches(branches: &[&str]) -> Self {
        Self::build(branches, true, true)
    }

    /// A project whose design is one box of this size, with no recorded requirement.
    fn bare_box(size: [u32; 3]) -> Self {
        Self::build_box(&[], false, true, size)
    }

    fn build(branches: &[&str], with_requirement: bool, signed_in: bool) -> Self {
        Self::build_box(branches, with_requirement, signed_in, [2, 3, 4])
    }

    /// A project whose design is these boxes, one feature each: more than one is a design the
    /// app's own measurement does not cover.
    fn bare_boxes(boxes: &[[u32; 3]]) -> Self {
        Self::build_boxes(&[], false, true, boxes)
    }

    fn build_box(branches: &[&str], with_requirement: bool, signed_in: bool, size: [u32; 3]) -> Self {
        Self::build_boxes(branches, with_requirement, signed_in, &[size])
    }

    fn build_boxes(branches: &[&str], with_requirement: bool, signed_in: bool, boxes: &[[u32; 3]]) -> Self {
        let root_owner = Temp::new("goal-host");
        let root = root_owner.to_path_buf();
        let output = std::process::Command::new("git").current_dir(&root).args(["init", "-qb", "main"]).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let git = Git::open(&root).unwrap();
        git.text(&["config", "user.name", "Goal Host Test"]).unwrap();
        git.text(&["config", "user.email", "goal-host@example.invalid"]).unwrap();
        git.text(&["config", "gc.auto", "0"]).unwrap();
        git.text(&["config", "maintenance.auto", "false"]).unwrap();
        let path = root.join("Box.sc");
        let mut session = Session::default();
        for size in boxes {
            session.execute("solid.box", &json!({"length": size[0], "width": size[1], "height": size[2]})).unwrap();
        }
        std::fs::write(&path, solidcraft_engine::io::write_design(&session.doc)).unwrap();
        intcad_project::project::attach(&path).unwrap();
        git.text(&["add", "-A"]).unwrap();
        git.text(&["commit", "-qm", "checkout"]).unwrap();
        let head = git.resolve("HEAD").unwrap();
        for branch in branches {
            git.text(&["update-ref", &format!("refs/heads/{branch}"), &head]).unwrap();
        }
        let mut goal = Item::new("goal".into(), "goal", "Bounded volume".into());
        let items = if with_requirement {
            goal.links.push(Link { rel: "requires".into(), id: "limit".into(), extra: Default::default() });
            let mut requirement = Item::new("limit".into(), "requirement", "Volume limit".into());
            requirement.extra.insert("volume_limit".into(), json!({"path":"Box.sc","max_mm3":25}));
            vec![goal, requirement]
        } else {
            vec![goal]
        };
        let tree = git.tree_from(Some(&head), &items.into_iter()
            .map(|item| (Item::path(&item.id), Some(format::item_bytes(&item).unwrap())))
            .collect::<Vec<_>>()).unwrap();
        let tip = git.commit_object(&tree, &[head], "goal").unwrap();
        git.text(&["update-ref", GOAL_REF, &tip]).unwrap();

        session.path = Some(path.to_string_lossy().into_owned());
        session.mark_saved();
        let mut app = SolveApp::new(session, Default::default());
        app.account = ui::account::State::with_port(Box::new(Account::signed_in(if signed_in { "alice" } else { "" })));
        app.home.open = false;
        app.preferences.right_rail = true;
        app.preferences.part_tickets = true;
        app.preferences.unreleased_features = true;
        app.preferences.right_rail_open = "tickets".into();
        ui::tickets::set_host(&mut app, true);
        let mut web = AssistantWeb::tickets();
        web.shown = true;
        let ctx = egui::Context::default();
        ui::fonts::setup_bundled_fonts(&ctx);
        web.finish_goal_frame(&mut app, &ctx);
        web.logic(&mut app, &ctx);
        let generation = ui::tickets::test_page_generation(&app);
        web.receive(&mut app, &ctx, &format!(r#"{{"type":"ready","generation":"{generation}"}}"#));
        let mut fixture = Self { app, web, ctx, git, tip, worktrees: Vec::new(), worktree_owners: Vec::new(), root, root_owner };
        let snapshot = fixture.state();
        fixture.post(json!({"type":"ticket_work_items_open","context":snapshot["workItemsContext"],"id":"goal"}));
        fixture.settle_read();
        fixture
    }

    fn state(&mut self) -> Value {
        serde_json::from_str(&ui::tickets::page_state(&mut self.app)).unwrap()
    }

    fn inbox(&mut self, ready: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            self.app.logic(&self.ctx);
            ui::tickets::poll_background(&mut self.app, &self.ctx);
            let inbox = self.state()["workItemsInbox"].clone();
            if inbox["loaded"] == true && ready(&inbox) { return inbox; }
            assert!(Instant::now() < deadline, "waiting for inbox: {inbox}");
            std::thread::yield_now();
        }
    }

    fn post(&mut self, payload: Value) {
        let message = crate::assistant_ticket_writes_tests::stamp_tickets_message(&mut self.app, payload);
        self.web.receive(&mut self.app, &self.ctx, &message);
    }

    fn send(&mut self, payload: Value) -> Result<(), String> {
        let message = crate::assistant_ticket_writes_tests::stamp_tickets_message(&mut self.app, payload);
        ui::tickets::receive(&mut self.app, &self.ctx, &message)
    }

    /// The page instance's own handshake, echoing the generation the host gave it.
    fn report_page_ready(&mut self) {
        let generation = ui::tickets::test_page_generation(&self.app);
        self.web.receive(&mut self.app, &self.ctx, &format!(r#"{{"type":"ready","generation":"{generation}"}}"#));
    }

    fn request(&mut self, operation: &str, id: &str) -> Value {
        let snapshot = self.state();
        json!({"type":format!("ticket_work_items_goal_{operation}"), "page":snapshot["workItemsGoalPage"],
            "context":snapshot["workItemsContext"], "item":"goal", "tip": self.tip, "request":id})
    }

    fn ready(&self) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !ui::tickets::goal_completion_ready(&self.app) {
            assert!(Instant::now() < deadline, "the real Git Tickets review worker never completed");
            std::thread::yield_now();
        }
    }

    fn settle_read(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            self.web.logic(&mut self.app, &self.ctx);
            ui::tickets::poll_background(&mut self.app, &self.ctx);
            if !ui::tickets::work_items_read_busy(&self.app) {
                break;
            }
            assert!(Instant::now() < deadline, "the contribution read worker did not finish");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn settle(&mut self) {
        self.ready();
        self.web.logic(&mut self.app, &self.ctx);
        self.web.finish_goal_frame(&mut self.app, &self.ctx);
        self.settle_publication();
    }

    /// Drive the owner frames until an admitted publication's worker result is reconciled.
    fn settle_publication(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while ui::tickets::goal_busy(&self.app) {
            self.web.logic(&mut self.app, &self.ctx);
            self.web.finish_goal_frame(&mut self.app, &self.ctx);
            assert!(Instant::now() < deadline, "the admitted publication did not finish");
            std::thread::yield_now();
        }
    }

    fn prepare_confirmation(&mut self) {
        self.prepare_confirmation_with_ids("review", "confirm");
    }

    fn prepare_confirmation_with_ids(&mut self, review_id: &str, confirmation_id: &str) {
        let review = self.request("review", review_id);
        self.post(review);
        self.settle();
        self.submit_confirmation(confirmation_id);
        self.ready();
        self.assert_not_published();
    }

    fn submit_confirmation(&mut self, confirmation_id: &str) {
        let reply = self.state()["workItemsGoal"]["review"].clone();
        assert_eq!(reply["canConfirm"], true, "{reply}");
        let mut confirm = self.request("confirm", confirmation_id);
        confirm["review"] = reply["id"].clone();
        confirm["tree"] = reply["tree"].clone();
        self.post(confirm);
    }

    /// Prepare a confirmation and stop its publication worker, returning the release gate.
    fn start_publication(&mut self) -> std::sync::mpsc::Sender<()> {
        self.prepare_confirmation();
        let publish = ui::tickets::test_stall_next_tickets_worker(&mut self.app);
        self.admit_publication();
        publish
    }

    fn park_after_publication_writer_check(&mut self) -> std::sync::mpsc::Sender<()> {
        let (release, parked) = std::sync::mpsc::channel();
        let (entered, checked) = std::sync::mpsc::channel();
        ui::tickets::test_after_publication_writer_check(&mut self.app, move || {
            let _ = entered.send(());
            let _ = parked.recv();
        });
        self.admit_publication();
        checked.recv_timeout(Duration::from_secs(15)).expect("publication did not check the writer");
        release
    }

    fn admit_publication(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !ui::tickets::goal_publishing(&self.app) {
            self.web.logic(&mut self.app, &self.ctx);
            self.web.finish_goal_frame(&mut self.app, &self.ctx);
            assert!(Instant::now() < deadline, "the owner never admitted the prepared publication");
            std::thread::yield_now();
        }
    }

    fn assert_not_published(&self) {
        assert_eq!(self.git.resolve(GOAL_REF).unwrap(), self.tip, "the real owner publication gate updated the goal ref");
    }

    fn contribution(&mut self, label: &str) -> (PathBuf, String, String) {
        let uuid = format::new_id();
        let tree = self.git.commit_tree(&self.tip).unwrap();
        let message = format!("Work Items: start contribution\n\nIntCAD-Contribution-Label: {label}\n");
        let start = self.git.commit_object(&tree, std::slice::from_ref(&self.tip), &message).unwrap();
        let reference = format!("refs/heads/work/goal/{uuid}");
        self.git.text(&["update-ref", &reference, &start]).unwrap();
        let owner = Temp::new("goal-contrib");
        let path = owner.join("checkout");
        let text = path.to_string_lossy().into_owned();
        let branch = reference.strip_prefix("refs/heads/").unwrap();
        self.git.text(&["worktree", "add", "--quiet", &text, branch]).unwrap();
        self.worktrees.push(path.clone());
        self.worktree_owners.push(owner);
        (path, reference, start)
    }

    fn frame(&mut self, events: Vec<egui::Event>, os_close: bool, action: impl FnOnce(&mut SolveApp)) -> egui::FullOutput {
        let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400., 1000.))),
            events, ..Default::default() };
        if os_close {
            input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().events.push(egui::ViewportEvent::Close);
        }
        let mut action = Some(action);
        let mut output = self.ctx.run_ui(input, |panel| {
            crate::handle_window_close(&mut self.app, panel.ctx());
            self.web.logic(&mut self.app, panel.ctx());
            if let Some(action) = action.take() { action(&mut self.app); }
            crate::content_ui(&mut self.app, panel);
            // Use the frame's real Tickets placement but do not create a system WebView in a test.
            self.web.shown = ui::tickets::placement(&mut self.app, panel.ctx()).is_some();
            self.web.finish_goal_frame(&mut self.app, panel.ctx());
        });
        output.textures_delta.clear();
        output
    }
}

#[test]
fn window_work_delivery_reconciles() {
    let mut fixture = Goal::new();
    bind_window_goal(&mut fixture);
    let mut changed = Session::default();
    changed.execute("solid.box", &json!({"length": 1, "width": 3, "height": 4})).unwrap();
    let delivered = solidcraft_engine::io::write_design(&changed.doc);
    let tree = fixture.git.tree_from(Some(&fixture.tip), &[("Box.sc".into(), Some(delivered.clone()))]).unwrap();
    let source = fixture.git.commit_object(&tree, &[fixture.tip.clone()], "Passing design change").unwrap();
    fixture.git.text(&["update-ref", GOAL_REF, &source]).unwrap();
    let original = fixture.git.resolve("HEAD").unwrap();

    let run = ui::agent_chat::test_run_work_command;
    let review = run(&mut fixture.app, &fixture.ctx, "work_item.integrate", json!({"item":"goal"}));
    assert_eq!(review["ok"], true, "{review}");
    let closed = run(&mut fixture.app, &fixture.ctx, "work_item.close_goal", json!({}));
    assert_eq!(closed["ok"], true, "{closed}");

    let main = "refs/heads/main";
    let target_tree = fixture.git.commit_tree(&original).unwrap();
    let moved = fixture.git.commit_object(&target_tree, std::slice::from_ref(&original), "Move the destination").unwrap();
    fixture.git.text(&["update-ref", main, &moved, &original]).unwrap();
    let stale = run(&mut fixture.app, &fixture.ctx, "work_item.deliver_goal", json!({}));
    assert_eq!(stale["errorDetails"]["code"], "WORK_CHANGED", "{stale}");
    assert_eq!(fixture.git.resolve(main).unwrap(), moved);
    fixture.git.text(&["update-ref", main, &original, &moved]).unwrap();

    fixture.app.run("solid.sphere", json!({"diameter": 1})).unwrap();
    let edited = solidcraft_engine::io::write_design(&fixture.app.session.doc);
    let refused = run(&mut fixture.app, &fixture.ctx, "work_item.deliver_goal", json!({}));
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(fixture.git.resolve("HEAD").unwrap(), original);
    assert_eq!(solidcraft_engine::io::write_design(&fixture.app.session.doc), edited);
    fixture.app.run("edit.undo", json!({})).unwrap();
    assert!(!fixture.app.session.is_dirty());

    let result = run(&mut fixture.app, &fixture.ctx, "work_item.deliver_goal", json!({}));
    assert_eq!(result["ok"], true, "{result}");
    assert!(result.get("paths").is_none() && !result.to_string().contains("Box.sc"), "{result}");
    settle_delivery_reload(&mut fixture);
    // INT-1654: the Assistant delivered, and its notice says so. The page reads `agent <name> for
    // <account>` as "The assistant, for you"; the bare account would read as the person's "You".
    let notice = fixture.state()["workItemsNotice"].clone();
    assert_eq!(notice["operation"], "delivered", "{notice}");
    assert!(notice["actor"].as_str().is_some_and(|actor| actor.starts_with("agent ") && actor.contains(" for ")),
        "the Assistant's delivery notice names the Assistant: {notice}");
    assert_ne!(fixture.git.resolve("HEAD").unwrap(), original);
    assert_eq!(head_design_bytes(&fixture), delivered);
    assert_design_matches(&fixture, &delivered);
}

#[test]
fn window_work_delivery_before_closing_says_to_close_the_goal_first() {
    // INT-1679: the project refuses an Assistant delivery of a goal it has not closed for the
    // reviewed version. The window must say exactly that, so the Assistant closes the goal and
    // delivers, instead of reading "the goal or the open design changed" and reviewing again.
    let mut fixture = Goal::new();
    bind_window_goal(&mut fixture);
    let mut changed = Session::default();
    changed.execute("solid.box", &json!({"length": 1, "width": 3, "height": 4})).unwrap();
    let delivered = solidcraft_engine::io::write_design(&changed.doc);
    let tree = fixture.git.tree_from(Some(&fixture.tip), &[("Box.sc".into(), Some(delivered.clone()))]).unwrap();
    let source = fixture.git.commit_object(&tree, &[fixture.tip.clone()], "Passing design change").unwrap();
    fixture.git.text(&["update-ref", GOAL_REF, &source]).unwrap();
    let original = fixture.git.resolve("HEAD").unwrap();

    let run = ui::agent_chat::test_run_work_command;
    let review = run(&mut fixture.app, &fixture.ctx, "work_item.integrate", json!({"item":"goal"}));
    assert_eq!(review["ok"], true, "{review}");
    let before = fixture.git.text(&["show-ref"]).unwrap();
    let refused = run(&mut fixture.app, &fixture.ctx, "work_item.deliver_goal", json!({}));
    assert_eq!(refused["ok"], false, "{refused}");
    assert_ne!(refused["errorDetails"]["code"], "WORK_CHANGED", "{refused}");
    assert_eq!(refused["errorDetails"]["code"], "CLOSE_REQUIRED", "{refused}");
    let message = refused["error"].as_str().unwrap_or_default();
    assert!(message.contains("Close the goal") && message.contains("Nothing was delivered"), "{refused}");
    assert_eq!(fixture.git.text(&["show-ref"]).unwrap(), before, "a refused delivery records nothing");
    assert_eq!(fixture.git.resolve("HEAD").unwrap(), original);

    let closed = run(&mut fixture.app, &fixture.ctx, "work_item.close_goal", json!({}));
    assert_eq!(closed["ok"], true, "{closed}");
    let result = run(&mut fixture.app, &fixture.ctx, "work_item.deliver_goal", json!({}));
    assert_eq!(result["ok"], true, "{result}");
    settle_delivery_reload(&mut fixture);
    assert_eq!(head_design_bytes(&fixture), delivered);
}

#[test]
fn window_work_stops_for_decision() {
    let mut fixture = Goal::new();
    bind_window_goal(&mut fixture);
    change_goal_design(&mut fixture);
    let original = fixture.git.resolve("HEAD").unwrap();
    let run = ui::agent_chat::test_run_work_command;
    let review = run(&mut fixture.app, &fixture.ctx, "work_item.integrate", json!({"item":"goal"}));
    assert_eq!(review["ok"], true, "{review}");
    let gate = run(&mut fixture.app, &fixture.ctx, "work_item.gate", json!({}));
    assert_eq!(gate["satisfied"], false, "{gate}");
    let refused = run(&mut fixture.app, &fixture.ctx, "work_item.close_goal", json!({}));
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused["errorDetails"]["code"], "DECISION_REQUIRED", "{refused}");
    let decision = run(&mut fixture.app, &fixture.ctx, "work_item.open_decision", json!({
        "title":"Review the measured volume", "resolves":["goal","limit"],
        // One reviewed design, one option; "revise" is the person's None of these (INT-1640).
        "alternatives":[{"id":"accept","title":"Accept this version","review":review["review"],"note":"The measured volume is above the limit."}]
    }));
    assert_eq!(decision["ok"], true, "{decision}");
    let id = decision["item"]["id"].as_str().expect("a real recorded Decision");
    let refused = run(&mut fixture.app, &fixture.ctx, "work_item.deliver_goal", json!({}));
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused["errorDetails"]["code"], "WAIT_FOR_DECISION", "{refused}");
    assert_eq!(refused["requests"], json!([id]));
    assert_eq!(fixture.git.resolve("HEAD").unwrap(), original);
    let recorded = intcad_project::work_items::WorkItems::open(&fixture.root).unwrap()
        .load_at(id, &format!("refs/heads/task/{id}")).unwrap();
    assert_eq!(recorded.kind, "decision");
}

struct WindowJourney {
    fixture: Goal,
    scope: intcad_entitlement::AuthenticatedHostScope,
}

#[test]
fn window_work_close_and_deliver_budget_12_and_50_goals() {
    use intcad_project::work_items::{Actor, CreateDraft, WorkItems};
    for size in [12, 50] {
        let mut fixture = Goal::new();
        let store = WorkItems::open(&fixture.root).unwrap();
        for index in 1..size {
            store.create_as(&Actor::human("alice").unwrap(), CreateDraft {
                kind: "goal".into(), title: format!("Other goal {index}"), ..Default::default()
            }).unwrap();
        }
        bind_window_goal(&mut fixture);
        let run = ui::agent_chat::test_run_work_command;
        let review = run(&mut fixture.app, &fixture.ctx, "work_item.integrate", json!({}));
        assert_eq!(review["ok"], true, "{review}");
        for tool in ["work_item.close_goal", "work_item.deliver_goal"] {
            let result = run(&mut fixture.app, &fixture.ctx, tool, json!({}));
            assert_eq!(result["ok"], true, "{result}");
            let count = ui::work_items_session::test_last_worker_spawns(&fixture.app);
            eprintln!("{size} goals {tool}: {count} Git spawns");
            assert!(count <= 250, "{size} goals {tool}: {count} Git spawns");
        }
    }
}

#[test]
fn window_work_inspect_returns_what_the_item_asks_for() {
    let mut fixture = Goal::new();
    bind_window_goal(&mut fixture);
    set_goal_member(&mut fixture, "description", json!("Keep the bracket light."));
    set_goal_member(&mut fixture, "design_path", json!("Box.sc"));
    let run = ui::agent_chat::test_run_work_command;
    let goal = run(&mut fixture.app, &fixture.ctx, "work_item.inspect", json!({"id": "goal"}));
    assert_eq!(goal["ok"], true, "{goal}");
    assert_eq!(goal["item"]["description"], "Keep the bracket light.", "{goal}");
    assert_eq!(goal["item"]["design_path"], "Box.sc", "{goal}");
    let limit = run(&mut fixture.app, &fixture.ctx, "work_item.inspect", json!({"id": "limit"}));
    assert_eq!(limit["ok"], true, "{limit}");
    assert_eq!(limit["item"]["volume_limit"], json!({"path": "Box.sc", "max_mm3": 25}), "{limit}");
    // A list stays a summary: the assistant inspects an item for its details.
    let list = run(&mut fixture.app, &fixture.ctx, "work_item.list", json!({}));
    assert_eq!(list["ok"], true, "{list}");
    let rows = list["items"].as_array().expect("listed items");
    assert!(rows.iter().all(|row| row.get("description").is_none() && row.get("volume_limit").is_none()), "{list}");
}

#[test]
fn window_work_inspect_refuses_a_malformed_typed_definition() {
    let mut fixture = Goal::new();
    bind_window_goal(&mut fixture);
    set_goal_member(&mut fixture, "delivery_target", json!(7));
    let run = ui::agent_chat::test_run_work_command;
    let refused = run(&mut fixture.app, &fixture.ctx, "work_item.inspect", json!({"id": "goal"}));
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused["errorDetails"]["code"], "INCOMPLETE_PROJECT", "{refused}");
    assert!(refused.get("item").is_none(), "a partial definition leaked: {refused}");
    assert!(refused.get("version").is_none(), "a partial version leaked: {refused}");
}

#[test]
fn window_work_decision_lookup_reuses_the_inbox_inventory() {
    use intcad_project::work_items::{
        Actor, CreateDraft, WorkItems, kinds::Alternative,
    };
    for size in [12, 50] {
        let mut fixture = Goal::new();
        let store = WorkItems::open(&fixture.root).unwrap();
        let actor = Actor::human("alice").unwrap();
        let decision = store
            .open_decision(
                &actor,
                "Review the volume",
                "",
                &["goal".into()],
                vec![Alternative {
                    id: "keep".into(),
                    title: "Keep it".into(),
                    candidate: None,
                    review: None,
                    note: String::new(),
                }],
            )
            .unwrap();
        for index in 1..size {
            store
                .create_as(
                    &actor,
                    CreateDraft {
                        kind: "goal".into(),
                        title: format!("Other goal {index}"),
                        ..Default::default()
                    },
                )
                .unwrap();
        }
        bind_window_goal(&mut fixture);
        let inbox = fixture.inbox(|inbox| inbox["loaded"] == true);
        let inbox_spawns = inbox["testSpawnCount"]
            .as_u64()
            .expect("the inbox reports its Git spawns") as usize;
        let run = ui::agent_chat::test_run_work_command;
        let listed = run(&mut fixture.app, &fixture.ctx, "work_item.open_decisions", json!({}));
        assert_eq!(listed["ok"], true, "{listed}");
        assert!(
            listed["decisions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == decision.item.id),
            "{listed}"
        );
        let lookup = ui::work_items_session::test_last_worker_spawns(&fixture.app);
        let comment = run(
            &mut fixture.app,
            &fixture.ctx,
            "work_item.comment",
            json!({"id": "goal", "text": "budget"}),
        );
        assert_eq!(comment["ok"], true, "{comment}");
        let write = ui::work_items_session::test_last_worker_spawns(&fixture.app);
        eprintln!(
            "{size} goals: inbox {inbox_spawns} Git spawns, Decision lookup {lookup}, same-scope write {write}"
        );
        assert!(lookup <= 250, "{size} goals: the Decision lookup used {lookup} Git spawns");
        assert!(write <= 250, "{size} goals: the same-scope write used {write} Git spawns");
        assert!(
            lookup <= write,
            "{size} goals: the Decision lookup scanned the inventory again ({lookup} > {write})"
        );
    }
}

#[test]
fn window_work_bound_goal_scope_and_decisions() {
    use intcad_project::work_items::{Actor, CreateDraft, WorkItems};
    let mut journey = WindowJourney::new(Goal::new());
    let review = journey.review(json!({}));
    let actor = Actor::human("alice").unwrap();
    let store = WorkItems::open(&journey.fixture.root).unwrap();
    let other = store.create_as(&actor, CreateDraft {
        kind: "goal".into(), title: "Unrelated".into(), ..Default::default()
    }).unwrap();
    let linked = journey.write("open_decision", json!({
        "title":"Review the volume", "resolves":["goal","limit"],
        "alternatives":[{"id":"one","title":"Review","note":"A person reviews this", "review":review["review"]}]
    }));
    assert_eq!(linked["ok"], true, "{linked}");
    assert_eq!(journey.call("open_decisions", json!({}), None)["decisions"][0]["id"], linked["item"]["id"]);
    let before = journey.fixture.git.text(&["show-ref"]).unwrap();
    for (tool, args) in [
        ("comment", json!({"id":other.item.id,"text":"No"})),
        ("edit", json!({"id":other.item.id,"seen":other.commit,"title":"No"})),
        ("check", json!({"item":other.item.id,"result":"manual","paths":["Box.sc"]})),
        ("open_decision", json!({
            "title":"Out of scope","resolves":[other.item.id],
            "alternatives":[{"id":"one","title":"Review","note":"A person reviews this","review":review["review"]}]
        })),
    ] {
        let result = journey.write(tool, args);
        assert_eq!(result["errorDetails"]["code"], "INVALID_REQUEST", "{tool}: {result}");
    }
    assert_eq!(journey.fixture.git.text(&["show-ref"]).unwrap(), before);
}

#[test]
fn window_work_binding_belongs_to_one_conversation_even_on_the_same_design() {
    let mut fixture = Goal::new();
    bind_window_goal(&mut fixture);
    let owner = std::mem::take(&mut fixture.app.agent_chat);
    let run = ui::agent_chat::test_run_work_command;
    let refused = run(&mut fixture.app, &fixture.ctx, "work_item.gate", json!({}));
    assert_eq!(refused["errorDetails"]["code"], "WORK_CONVERSATION_ACTIVE", "{refused}");
    fixture.app.agent_chat = owner;
    assert_eq!(run(&mut fixture.app, &fixture.ctx, "work_item.gate", json!({}))["ok"], true);
    ui::agent_chat::new_chat(&mut fixture.app);
    assert!(ui::work_items_session::bind(&mut fixture.app, "goal").is_ok());
}

#[test]
fn window_work_recorded_save_notice_follows_its_design_and_account() {
    let mut journey = WindowJourney::new_on_goal_copy(Goal::new());
    journey.fixture.app.session.execute("solid.sphere", &json!({"diameter":1})).unwrap();
    let saved = journey.write("save", json!({}));
    assert_eq!(saved["result"]["status"], "recorded", "{saved}");
    let message = saved["result"]["message"].as_str().unwrap();
    assert!(shows_design_notice(&mut journey.fixture, message));
    open_other_work_design(&mut journey.fixture);
    assert!(!shows_design_notice(&mut journey.fixture, message));
    ui::documents::switch(&mut journey.fixture.app, 0);
    journey.fixture.app.account = ui::account::State::with_port(Box::new(Account::signed_in("bob")));
    assert!(!shows_design_notice(&mut journey.fixture, message));
    journey.fixture.app.account = ui::account::State::with_port(Box::new(Account::signed_in("alice")));
    assert!(shows_design_notice(&mut journey.fixture, message));
}

impl WindowJourney {
    fn new(mut fixture: Goal) -> Self {
        bind_window_goal(&mut fixture);
        Self::from_bound(fixture)
    }

    /// The assistant works in the goal's own copy, as a real goal conversation does.
    fn new_on_goal_copy(mut fixture: Goal) -> Self {
        bind_window_goal_on_copy(&mut fixture);
        Self::from_bound(fixture)
    }

    fn from_bound(mut fixture: Goal) -> Self {
        let (_, scope) = super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount::install_in(
            &mut fixture.app, &fixture.root, "alice",
        );
        Self { fixture, scope }
    }

    fn call(&mut self, tool: &str, args: Value, approve: Option<bool>) -> Value {
        let fixture = &mut self.fixture;
        let request = ui::agent_chat::test_in_app_tool_request(&mut fixture.app, self.scope.clone(), true, json!({
            "jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":format!("work_item.{tool}"),"arguments":args}
        }));
        let response = super::work_items_record_tests::settle_bridge_tool(&mut fixture.app, &fixture.ctx, request, approve);
        response.pointer("/result/structuredContent").cloned().unwrap_or(response)
    }

    fn write(&mut self, tool: &str, args: Value) -> Value {
        self.call(tool, args, Some(true))
    }

    fn review(&mut self, args: Value) -> Value {
        let result = self.write("integrate", args);
        assert_eq!(result["ok"], true, "{result}");
        result
    }

    fn review_tree(&self, review: &Value) -> String {
        let candidate = format!("refs/intcad/candidates/{}", review["review"].as_str().unwrap());
        self.fixture.git.commit_tree(&candidate).unwrap()
    }

    fn gate(&mut self) -> Value {
        let result = self.call("gate", json!({}), None);
        assert_eq!(result["ok"], true, "{result}");
        result
    }

    fn inbox(&mut self, ready: impl Fn(&Value) -> bool) -> Value {
        self.fixture.inbox(ready)
    }

    fn respond(&mut self, item: &str, action: ui::tickets::work_items_inbox::HumanAction) {
        use ui::tickets::work_items_inbox::{HumanResponse, apply_human};
        let inbox = self.inbox(|inbox| inbox["requests"].as_array().unwrap().iter().any(|row| row["item"] == item));
        let row = inbox["requests"].as_array().unwrap().iter().find(|row| row["item"] == item).unwrap();
        let response = HumanResponse {
            generation: inbox["generation"].as_u64().unwrap(), goal: "goal".into(), item: item.into(),
            seen: row["seen"].as_str().unwrap().into(), action,
        };
        apply_human(&mut self.fixture.app, response).unwrap();
        let after = self.inbox(|inbox| inbox["lastResponse"]["item"] == item);
        assert!(after["lastResponse"]["error"].is_null(), "{after}");
    }
}

fn goal_with_extra_requirement(id: &str, constraint: Option<Value>) -> Goal {
    let mut fixture = Goal::new();
    let mut goal = format::parse_item(&fixture.git.blob(&fixture.tip, &Item::path("goal")).unwrap().unwrap()).unwrap();
    goal.links.push(Link { rel: "requires".into(), id: id.into(), extra: Default::default() });
    let mut requirement = Item::new(id.into(), "requirement", "Person’s requirement".into());
    if let Some(constraint) = constraint {
        requirement.extra.insert("envelope".into(), constraint);
    }
    let tree = fixture.git.tree_from(Some(&fixture.tip), &[
        (Item::path("goal"), Some(format::item_bytes(&goal).unwrap())),
        (Item::path(id), Some(format::item_bytes(&requirement).unwrap())),
    ]).unwrap();
    fixture.tip = fixture.git.commit_object(&tree, &[fixture.tip.clone()], "Person sets a requirement").unwrap();
    for reference in [GOAL_REF.to_owned(), format!("refs/heads/task/{id}")] {
        fixture.git.text(&["update-ref", &reference, &fixture.tip]).unwrap();
    }
    fixture
}

#[test]
fn every_advertised_work_item_argument_has_the_shape_its_parser_accepts() {
    let host = intcad_project::project::tickets::Host {
        enabled: true,
        account: Some(intcad_project::project::tickets::Person {
            account: "alice".into(),
            name: String::new(),
        }),
        agent: Some("fixture-agent".into()),
        limit: Default::default(),
    };
    let catalog = ui::work_items_session::dispatch::test_tool_catalog();
    let tool = |name: &str| {
        catalog.iter().find(|tool| tool["name"] == name).unwrap_or_else(|| panic!("missing {name}"))
    };
    let description = tool("work_item.open_decision")["description"].as_str().unwrap();
    assert!(
        description.contains("resolves")
            && description.contains("item ids")
            && description.contains("list")
            && description.contains("inspect")
            && description.contains("not the keys a person sees")
            && description.contains("work_item.integrate")
            && description.contains("goal")
            && description.contains("ticket")
            && description.contains("`review`")
            && description.contains("`candidate`")
            && description.contains("cannot be chosen")
            && description.contains("same `review`")
            && description.contains("None of these"),
        "the decision tool says resolves takes item ids, what a choosable option needs, and that one review gets one option: {description}"
    );
    for (name, field) in [
        ("work_item.open_decision", "alternatives"),
        ("work_item.open_decision", "resolves"),
        ("work_item.create", "links"),
        ("work_item.create", "requirement"),
        ("work_item.create", "decision"),
        ("work_item.edit", "requirement"),
        ("work_item.edit", "decision"),
        ("work_item.check", "inputs"),
    ] {
        let schema = &tool(name)["inputSchema"]["properties"][field];
        assert_ne!(schema, &json!({"type":"object"}), "{name}.{field} is still a bare object");
        assert_ne!(
            schema,
            &json!({"type":"array","items":{"type":"object"}}),
            "{name}.{field} is still a bare object array"
        );
    }
    let open = &tool("work_item.open_decision")["inputSchema"];
    assert_eq!(open["properties"]["resolves"]["minItems"], 1, "{open}");
    assert!(
        open["properties"]["resolves"]["description"].as_str().is_some_and(|text|
            text.contains("goal") && text.contains("requirement") && text.contains("waive")),
        "resolves names the goal and the requirements the choice may waive: {open}"
    );
    assert_eq!(open["properties"]["alternatives"]["minItems"], 1, "{open}");
    assert_eq!(open["properties"]["alternatives"]["maxItems"], 16, "{open}");
    assert_eq!(open["properties"]["alternatives"]["items"]["required"], json!(["id", "title", "note"]));
    assert_eq!(open["properties"]["alternatives"]["items"]["additionalProperties"], false);
    assert!(
        open["properties"]["alternatives"]["description"].as_str().is_some_and(|text|
            text.contains("review") && text.contains("work_item.integrate") && text.contains("cannot be chosen")),
        "alternatives says every option needs a review from the goal's integration: {open}"
    );
    let alt = &open["properties"]["alternatives"]["items"]["properties"];
    assert!(
        alt["review"]["description"].as_str().is_some_and(|text|
            text.contains("work_item.integrate") && text.contains("goal") && text.contains("ticket")
                && text.contains("cannot be chosen")),
        "review names the goal's integration id and what happens without it: {open}"
    );
    assert!(
        alt["candidate"]["description"].as_str().is_some_and(|text| text.contains("filled by the app")),
        "candidate says the app fills it in: {open}"
    );
    let requirement = &tool("work_item.create")["inputSchema"]["properties"]["requirement"];
    assert_eq!(requirement["additionalProperties"], false, "{requirement}");
    assert_eq!(requirement["properties"]["constraint"]["additionalProperties"], false, "{requirement}");
    assert!(
        requirement["properties"]["constraint"]["description"].as_str().is_some_and(|text|
            text.contains("at most one") && text.contains("volume_limit") && text.contains("envelope") && text.contains("never both")),
        "the constraint description keeps volume_limit and envelope exclusive: {requirement}"
    );
    assert!(
        requirement["description"].as_str().is_some_and(|text|
            text.contains("only when `kind` is `requirement`") && text.contains("never with a decision")),
        "the create requirement description names its kind: {requirement}"
    );
    let decision = &tool("work_item.create")["inputSchema"]["properties"]["decision"];
    assert!(
        decision["description"].as_str().is_some_and(|text|
            text.contains("only when `kind` is `decision`") && text.contains("never with a requirement")),
        "the create decision description names its kind: {decision}"
    );
    assert_eq!(
        requirement["properties"]["source"]["properties"]["kind"]["enum"],
        json!(["person", "project_file"])
    );
    assert_eq!(requirement["properties"]["source"]["additionalProperties"], false);
    let check = &tool("work_item.check")["inputSchema"];
    let inputs = &check["properties"]["inputs"];
    assert!(
        inputs["description"].as_str().is_some_and(|text|
            text.contains("either") && text.contains("inputs") && text.contains("paths") && text.contains("not both")),
        "the check inputs description keeps inputs and paths exclusive: {check}"
    );
    assert!(
        check["properties"]["paths"]["description"].as_str().is_some_and(|text|
            text.contains("not together with `inputs`")),
        "the check paths description keeps inputs and paths exclusive: {check}"
    );
    assert!(
        check["properties"]["requirements"]["description"].as_str().is_some_and(|text|
            text.contains("with `paths`") && text.contains("not together with `inputs`")),
        "the check requirements description keeps inputs and paths exclusive: {check}"
    );
    assert_eq!(inputs["properties"]["paths"]["items"]["required"], json!(["path", "blob"]));
    assert_eq!(inputs["properties"]["requirements"]["items"]["required"], json!(["id", "blob"]));
    assert_eq!(inputs["additionalProperties"], false);
    let create_description = tool("work_item.create")["description"].as_str().unwrap();
    assert!(
        create_description.contains("kind `requirement` only")
            && create_description.contains("kind `decision` only")
            && create_description.contains("do not combine"),
        "the create description keeps kind-specific members apart: {create_description}"
    );
    let check_description = tool("work_item.check")["description"].as_str().unwrap();
    assert!(
        check_description.contains("either") && check_description.contains("not both"),
        "the check description keeps inputs and paths apart: {check_description}"
    );

    let long = "a".repeat(40);
    let seventeen: Vec<Value> = (0..17)
        .map(|index| json!({"id":format!("a{index}"), "title":"An option", "note":"It does something"}))
        .collect();
    let accepts = |command: &str, arguments: &Value| -> (bool, bool) {
        let schema = ui::work_items_session::dispatch::test_tool_schema_accepts(command, arguments);
        let parser = match command {
            "work_item.create" => {
                intcad_project::command::window_create_refusal(&host, arguments, "goal").is_none()
            }
            "work_item.check" | "work_item.open_decision" => {
                intcad_project::command::window_write_refusal(&host, command, arguments).is_none()
            }
            _ => schema,
        };
        (schema, parser)
    };
    let cases = [
        ("work_item.create", json!({"kind":"ticket","title":"Fix"}), true),
        ("work_item.create", json!({"kind":"ticket","title":"Fix","links":[{"rel":"parent","id":"goal"}]}), true),
        ("work_item.create", json!({"kind":"requirement","title":"Volume",
            "requirement":{"constraint":{"volume_limit":{"path":"Box.sc","max_mm3":20000.0}},
                "source":{"kind":"project_file","path":"brief.md","locator":"Limits","quote":"At most 20 cm3"}}}), true),
        ("work_item.create", json!({"kind":"requirement","title":"Envelope",
            "requirement":{"constraint":{"envelope":{"path":"Box.sc","max_mm":[20.0,30.0,35.0]}}}}), true),
        ("work_item.create", json!({"kind":"requirement","title":"Manual","requirement":{}}), true),
        ("work_item.create", json!({"kind":"decision","title":"Choose",
            "decision":{"alternatives":[{"id":"a1","title":"Ship as is","note":"Accept the measured design"}]}}), true),
        ("work_item.create", json!({"kind":"decision","title":"Choose",
            "decision":{"alternatives":[{"id":"a1","title":"Ship as is","note":"Accept the measured design",
                "candidate":long.clone(),"review":"review-1"}]}}), true),
        ("work_item.create", json!({"kind":"ticket","title":"Half a link","links":[{"rel":"parent"}]}), false),
        ("work_item.create", json!({"kind":"ticket","title":"Extra link key",
            "links":[{"rel":"parent","id":"goal","extra":true}]}), false),
        ("work_item.create", json!({"kind":"requirement","title":"Unknown requirement member",
            "requirement":{"unknown":true}}), false),
        ("work_item.create", json!({"kind":"requirement","title":"Unknown constraint member",
            "requirement":{"constraint":{"max_mm3":10.0}}}), false),
        ("work_item.create", json!({"kind":"requirement","title":"Short envelope",
            "requirement":{"constraint":{"envelope":{"path":"Box.sc","max_mm":[1.0,2.0]}}}}), false),
        ("work_item.create", json!({"kind":"requirement","title":"Bad source",
            "requirement":{"source":{"kind":"person","extra":1}}}), false),
        ("work_item.create", json!({"kind":"decision","title":"No options","decision":{"alternatives":[]}}), false),
        ("work_item.create", json!({"kind":"decision","title":"Too many","decision":{"alternatives":seventeen.clone()}}), false),
        ("work_item.create", json!({"kind":"decision","title":"Half an option",
            "decision":{"alternatives":[{"id":"a1","title":"Ship"}]}}), false),
        ("work_item.create", json!({"kind":"epic","title":"Not a Work Item kind"}), false),
        ("work_item.open_decision", json!({"title":"Choose","resolves":["goal","limit"],
            "alternatives":[{"id":"a1","title":"Ship as is","note":"Accept the measured design","review":"review-1"}]}), true),
        ("work_item.open_decision", json!({"title":"Choose","resolves":["goal","limit"],
            "alternatives":[{"id":"a1","title":"Ship as is","note":"Accept the measured design","review":"review-1"},
                {"id":"a2","title":"Revise","note":"Make it smaller","candidate":long.clone(),"review":"review-2"}]}), true),
        ("work_item.open_decision", json!({"title":"Choose","resolves":[],"alternatives":[{"id":"a1","title":"Ship","note":"n"}]}), false),
        ("work_item.open_decision", json!({"title":"Choose","resolves":["goal"],"alternatives":[]}), false),
        ("work_item.open_decision", json!({"title":"Choose","resolves":["goal"],
            "alternatives":[{"id":"a1","title":"Ship"}]}), false),
        ("work_item.open_decision", json!({"title":"Choose","resolves":["goal"],
            "alternatives":[{"id":"a1","title":"Ship","note":"n","extra":1}]}), false),
        ("work_item.open_decision", json!({"title":"Choose","resolves":["goal"],"alternatives":seventeen.clone()}), false),
        ("work_item.open_decision", json!({"title":"Choose","resolves":["goal"],
            "alternatives":[{"id":"a1","title":"Ship","note":"n"}],"extra":1}), false),
        ("work_item.check", json!({"item":"goal","result":"pass","inputs":{
            "paths":[{"path":"Box.sc","blob":"abc"}],
            "requirements":[{"id":"limit","blob":"def"}],
            "selection":{},"method":"measure","version":"1","units":"mm3"}}), true),
        ("work_item.check", json!({"item":"goal","result":"manual","paths":["Box.sc"],"requirements":["limit"]}), true),
        ("work_item.check", json!({"item":"goal","result":"pass","inputs":{"paths":[],"requirements":[]}}), true),
        ("work_item.check", json!({"item":"goal","result":"pass","paths":[]}), false),
        ("work_item.check", json!({"item":"goal","result":"pass","inputs":{"paths":[{"path":"Box.sc"}]}}), false),
        ("work_item.check", json!({"item":"goal","result":"pass","inputs":{"requirements":[{"id":"limit"}]}}), false),
        ("work_item.check", json!({"item":"goal","result":"maybe","inputs":{}}), false),
        ("work_item.check", json!({"item":"goal","result":"pass","inputs":{},"unexpected":true}), false),
    ];
    for (command, arguments, expected) in cases {
        let (schema, parser) = accepts(command, &arguments);
        assert_eq!(schema, parser, "{command} {arguments}: the advertised schema and parser disagree");
        assert_eq!(parser, expected, "{command} {arguments}: parser expectation");
    }
    // These rules cannot be expressed portably in the advertised schema (provider tool
    // schemas reject combinators), so the property descriptions state them and the project
    // parser enforces them; the refusal names the parameter field.
    for (command, arguments, field) in [
        ("work_item.create", json!({"kind":"ticket","title":"Wrong member",
            "decision":{"alternatives":[{"id":"a1","title":"t","note":"n"}]}}), "decision"),
        ("work_item.create", json!({"kind":"ticket","title":"Wrong member",
            "requirement":{"constraint":{"volume_limit":{"path":"Box.sc","max_mm3":1.0}},"source":{"kind":"person"}}}), "requirement"),
        ("work_item.create", json!({"kind":"requirement","title":"Both",
            "requirement":{"constraint":{"volume_limit":{"path":"Box.sc","max_mm3":1.0},
                "envelope":{"path":"Box.sc","max_mm":[1.0,2.0,3.0]}}}}), "requirement"),
        ("work_item.check", json!({"item":"goal","result":"pass"}), "inputs"),
        ("work_item.check", json!({"item":"goal","result":"pass","inputs":{},"paths":["Box.sc"]}), "inputs"),
        ("work_item.check", json!({"item":"goal","result":"pass","inputs":{},"requirements":["limit"]}), "inputs"),
        ("work_item.open_decision", json!({"title":"Choose","resolves":["goal","limit"],
            "alternatives":[{"id":"a1","title":"Ship as is","note":"Accept the measured design"}]}), "alternatives"),
        // One reviewed design, one option: uniqueness across options is not a portable schema rule.
        ("work_item.open_decision", json!({"title":"Choose","resolves":["goal","limit"],
            "alternatives":[{"id":"a1","title":"Ship as is","note":"Accept the measured design","review":"review-1"},
                {"id":"a2","title":"Keep the limit","note":"Do not ship it","review":"review-1"}]}), "alternatives"),
    ] {
        assert!(ui::work_items_session::dispatch::test_tool_schema_accepts(command, &arguments),
            "{command} {arguments}: the shape itself is portable; the exclusivity rule is parser-owned");
        let refused_field = if command == "work_item.create" {
            intcad_project::command::window_create_refusal(&host, &arguments, "goal")
                .unwrap_or_else(|| panic!("{command} {arguments}: the parser accepted an exclusive call"))
                .field()
                .to_owned()
        } else {
            intcad_project::command::window_write_refusal(&host, command, &arguments)
                .unwrap_or_else(|| panic!("{command} {arguments}: the parser accepted an exclusive call"))
                .field()
                .to_owned()
        };
        assert_eq!(refused_field, field, "{command} {arguments}: wrong field");
    }
    for (arguments, expected) in [
        (json!({"id":"goal","seen":"seen","requirement":{"constraint":{"envelope":{"path":"Box.sc","max_mm":[1.0,2.0,3.0]}},
            "source":{"kind":"person","quote":"Keep it small"}}}), true),
        (json!({"id":"goal","seen":"seen","requirement":{"constraint":{"volume_limit":{"path":"Box.sc","max_mm3":1.0},
            "envelope":{"path":"Box.sc","max_mm":[1.0,2.0,3.0]}}}}), true),
        (json!({"id":"goal","seen":"seen","links":[{"rel":"parent","id":"goal"}]}), true),
        (json!({"id":"goal","seen":"seen","decision":{"alternatives":[{"id":"a1","title":"t","note":"n"}]}}), true),
        (json!({"id":"goal","seen":"seen","decision":{"alternatives":[{"id":"a1","title":"t"}]}}), false),
    ] {
        assert_eq!(
            ui::work_items_session::dispatch::test_tool_schema_accepts("work_item.edit", &arguments),
            expected,
            "work_item.edit {arguments}"
        );
    }
}

#[test]
fn work_item_tool_schemas_use_only_plain_portable_keywords() {
    /// The keywords model tool input schemas accept everywhere; provider adapters reject top-level
    /// or nested combinators, refs and pattern properties, which can refuse the whole request.
    const ALLOWED: &[&str] = &[
        "type",
        "properties",
        "required",
        "additionalProperties",
        "items",
        "enum",
        "minItems",
        "maxItems",
        "description",
    ];
    fn walk(value: &Value, path: &str, bad: &mut Vec<String>) {
        let Some(object) = value.as_object() else { return };
        for (key, child) in object {
            if !ALLOWED.contains(&key.as_str()) {
                bad.push(format!("{path}.{key}"));
                continue;
            }
            match key.as_str() {
                "properties" => {
                    if let Some(properties) = child.as_object() {
                        for (name, property) in properties {
                            walk(property, &format!("{path}.properties.{name}"), bad);
                        }
                    }
                }
                "items" => walk(child, &format!("{path}.items"), bad),
                "additionalProperties" if child.is_object() => {
                    walk(child, &format!("{path}.additionalProperties"), bad);
                }
                _ => {}
            }
        }
    }
    let mut bad = Vec::new();
    let catalog = ui::work_items_session::dispatch::test_tool_catalog();
    for tool in &catalog {
        let name = tool["name"].as_str().unwrap_or("unknown");
        let schema = &tool["inputSchema"];
        assert_eq!(schema["type"], "object", "{name}: the root is a plain object: {schema}");
        assert!(schema["properties"].is_object(), "{name}: the root has properties: {schema}");
        assert!(schema["required"].is_array(), "{name}: the root lists required fields: {schema}");
        assert_eq!(schema["additionalProperties"], false, "{name}: the root refuses extras: {schema}");
        walk(schema, name, &mut bad);
    }
    assert!(
        bad.is_empty(),
        "advertised work-item tool schemas use provider-restricted or unsupported keywords: {bad:?}"
    );
}

#[test]
fn window_work_names_the_refused_field_in_error_details() {
    let mut journey = WindowJourney::new(Goal::new());
    for (tool, arguments, field) in [
        ("open_decision", json!({"title":"Choose","resolves":["goal"],
            "alternatives":[{"id":"a1","title":"Ship"}]}), "alternatives"),
        ("open_decision", json!({"title":"Choose","resolves":[],
            "alternatives":[{"id":"a1","title":"Ship","note":"n"}]}), "resolves"),
        ("check", json!({"item":"goal","result":"pass","inputs":{},"paths":["Box.sc"]}), "inputs"),
        ("create", json!({"kind":"ticket","title":"Half a link","links":[{"rel":"parent"}]}), "links"),
        ("create", json!({"kind":"requirement","title":"Both",
            "requirement":{"constraint":{"volume_limit":{"path":"Box.sc","max_mm3":1.0},
                "envelope":{"path":"Box.sc","max_mm":[1.0,2.0,3.0]}}}}), "requirement"),
        ("create", json!({"kind":"ticket","title":"Wrong decision member",
            "decision":{"alternatives":[{"id":"a1","title":"t","note":"n"}]}}), "decision"),
        ("create", json!({"kind":"ticket","title":"Wrong requirement member",
            "requirement":{"constraint":{"volume_limit":{"path":"Box.sc","max_mm3":1.0}}}}), "requirement"),
        ("create", json!({"kind":"ticket","title":"Unknown","bogus":1}), "bogus"),
    ] {
        let refused = journey.write(tool, arguments.clone());
        assert_eq!(refused["ok"], false, "{tool} {arguments}: {refused}");
        assert_eq!(refused["errorDetails"]["code"], "INVALID_REQUEST", "{tool} {arguments}: {refused}");
        assert_eq!(refused["errorDetails"]["details"]["field"], field, "{tool} {arguments}: {refused}");
    }
}

#[test]
fn window_work_decision_option_without_a_review_is_refused_before_anything_is_recorded() {
    let mut journey = WindowJourney::new(Goal::new());
    let before = journey.fixture.git.text(&["show-ref"]).unwrap();
    let refused = journey.write("open_decision", json!({
        "title":"Choose", "resolves":["goal","limit"],
        "alternatives":[{"id":"one","title":"Review","note":"A person reviews this"}]
    }));
    let sentence = "Every option in a Decision needs a `review` id from `work_item.integrate` called for the goal. Call `work_item.integrate` for the goal, then pass the id it returned in each option's `review`. Nothing was recorded.";
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused["errorDetails"]["code"], "INVALID_REQUEST", "{refused}");
    assert_eq!(refused["errorDetails"]["details"]["field"], "alternatives", "{refused}");
    assert_eq!(refused["error"], sentence, "{refused}");
    assert_eq!(refused["errorDetails"]["message"], sentence, "{refused}");
    let listed = journey.call("open_decisions", json!({}), None);
    assert_eq!(listed["ok"], true, "{listed}");
    assert_eq!(listed["decisions"], json!([]), "nothing was recorded: {listed}");
    assert_eq!(journey.fixture.git.text(&["show-ref"]).unwrap(), before, "the refused decision moved no ref");
}

/// INT-1640. Each option accepts the design its review froze. Two options on one review would do
/// the same thing whatever their titles say (the real case offered "Deliver it as it is" and
/// "Keep the size limit" on one review), so the Decision is refused and the Assistant is told
/// what a person does instead of picking a "no" option.
#[test]
fn window_work_decision_two_options_on_one_review_are_refused_before_anything_is_recorded() {
    let mut journey = WindowJourney::new(goal_with_extra_requirement(
        "envelope", Some(json!({"path":"Box.sc","max_mm":[1,9,9]})),
    ));
    let review = journey.review(json!({}));
    let before = journey.fixture.git.text(&["show-ref"]).unwrap();
    let refused = journey.write("open_decision", json!({
        "title":"Deliver the wider box", "resolves":["goal","envelope"],
        "alternatives":[
            {"id":"deliver_as_is","title":"Deliver it as it is","note":"Accept the wider box.","review":review["review"]},
            {"id":"keep_the_limit","title":"Keep the size limit","note":"Do not deliver the wider box.","review":review["review"]}
        ]
    }));
    let sentence = "Two options in a Decision name the same `review`, so choosing either would do the same thing. Offer one option for each reviewed design. Do not add an option for saying no: the person can answer None of these, which answers the Decision with nothing excused, and you are then told to continue. Nothing was recorded.";
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused["errorDetails"]["code"], "INVALID_REQUEST", "{refused}");
    assert_eq!(refused["errorDetails"]["details"]["field"], "alternatives", "{refused}");
    assert_eq!(refused["error"], sentence, "{refused}");
    assert_eq!(refused["errorDetails"]["message"], sentence, "{refused}");
    assert_eq!(journey.fixture.git.text(&["show-ref"]).unwrap(), before, "the refused decision moved no ref");
    let listed = journey.call("open_decisions", json!({}), None);
    assert_eq!(listed["decisions"], json!([]), "nothing was recorded: {listed}");
    let opened = journey.write("open_decision", json!({
        "title":"Deliver the wider box", "resolves":["goal","envelope"],
        "alternatives":[{"id":"deliver_as_is","title":"Deliver it as it is","note":"Accept the wider box.","review":review["review"]}]
    }));
    assert_eq!(opened["ok"], true, "one option for the reviewed design is a Decision: {opened}");
}

#[test]
fn window_work_decision_review_from_a_ticket_is_refused_where_the_option_is_named() {
    let mut journey = WindowJourney::new(Goal::new());
    let created = journey.write("create", json!({"kind":"ticket","title":"A ticket"}));
    assert_eq!(created["ok"], true, "{created}");
    let ticket = created["item"]["id"].as_str().unwrap().to_owned();
    let ticket_review = journey.review(json!({"item":ticket}));
    let before = journey.fixture.git.text(&["show-ref"]).unwrap();
    let refused = journey.write("open_decision", json!({
        "title":"Choose", "resolves":["goal","limit",ticket],
        "alternatives":[{"id":"one","title":"Ticket work","note":"Not the goal's delivery review",
            "review":ticket_review["review"]}]
    }));
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused["errorDetails"]["code"], "INVALID_REQUEST", "{refused}");
    assert_eq!(refused["errorDetails"]["details"]["field"], "alternatives", "{refused}");
    assert!(refused["errorDetails"]["message"].as_str().is_some_and(|text|
        text.contains("work_item.integrate") && text.contains("goal") && text.contains("Nothing was recorded")),
        "the refusal says how to make an option choosable: {refused}");
    assert_eq!(journey.fixture.git.text(&["show-ref"]).unwrap(), before, "the refused decision moved no ref");
    let listed = journey.call("open_decisions", json!({}), None);
    assert_eq!(listed["decisions"], json!([]), "{listed}");
    let belonging = journey.write("open_decision", json!({
        "title":"Choose", "resolves":["limit"],
        "alternatives":[{"id":"one","title":"Another item's review","note":"Not this decision's item",
            "review":ticket_review["review"]}]
    }));
    assert_eq!(belonging["ok"], false, "{belonging}");
    assert_eq!(belonging["errorDetails"]["code"], "INVALID_REQUEST", "{belonging}");
    assert_eq!(belonging["errorDetails"]["details"]["field"], "alternatives", "{belonging}");
    assert_eq!(belonging["errorDetails"]["message"], refused["errorDetails"]["message"], "{belonging}");
    assert_eq!(journey.fixture.git.text(&["show-ref"]).unwrap(), before, "the refused decision moved no ref");
}

#[test]
fn window_work_decision_review_reaches_the_page_and_chooses_through_it() {
    let mut journey = WindowJourney::new(goal_with_extra_requirement(
        "envelope", Some(json!({"path":"Box.sc","max_mm":[1,9,9]})),
    ));
    let review = journey.review(json!({}));
    let gate = journey.gate();
    assert!(gate["requirements"].as_array().unwrap().iter().any(|row| row["id"] == "envelope" && row["verdict"] == "miss"), "{gate}");
    let decision = journey.write("open_decision", json!({
        "title":"Review the envelope", "resolves":["goal","envelope"],
        "alternatives":[{"id":"accept","title":"Accept this measured design","note":"The box is wider than requested.",
            "review":review["review"]}]
    }));
    assert_eq!(decision["ok"], true, "{decision}");
    let id = decision["item"]["id"].as_str().expect("a recorded Decision").to_owned();
    let seen = decision["version"].as_str().expect("the decision's version").to_owned();
    let page = open_decision_review(&mut journey.fixture, "goal", &id, &seen);
    let option = page["options"].as_array().unwrap().iter().find(|option| option["id"] == "accept")
        .unwrap_or_else(|| panic!("the native page shows the reviewed option: {page}"));
    assert_eq!(option["ready"], true, "the option is choosable in the native page: {page}");
    let checks = option["checks"].as_array().unwrap_or_else(|| panic!("the option shows its checks: {page}"));
    assert!(checks.iter().any(|row| row["verdict"] == "miss" && row["waiver"] == true),
        "the option shows the missed requirement it may waive: {page}");
    let context = journey.fixture.state()["workItemsContext"].clone();
    journey.fixture.send(json!({
        "type":"ticket_work_items_decision_choose", "context":context, "review":page["id"],
        "option":"accept", "reason":"Accept this measured result."
    })).unwrap();
    let saved = journey.inbox(|inbox| inbox["lastResponse"]["item"] == id.as_str() && inbox["lastResponse"]["error"].is_null());
    assert_eq!(saved["lastResponse"]["operation"], "choose", "{saved}");
    use intcad_project::work_items::{WorkItems, kinds};
    let store = WorkItems::open(&journey.fixture.root).unwrap();
    let selected = store.load(&id).unwrap().item.unwrap();
    let chosen = kinds::decision(&format::item_bytes(&selected).unwrap()).unwrap().choice.unwrap();
    assert_eq!(chosen.alternative.as_deref(), Some("accept"), "the person's choice was recorded");
}

/// INT-1640. "None of these" answers the Decision without accepting a design: it is recorded with
/// no option, the miss it was about still counts, and nothing waits for the person any more.
#[test]
fn window_work_decision_none_of_these_is_an_answer_that_excuses_nothing() {
    let mut journey = WindowJourney::new(goal_with_extra_requirement(
        "envelope", Some(json!({"path":"Box.sc","max_mm":[1,9,9]})),
    ));
    let review = journey.review(json!({}));
    let decision = journey.write("open_decision", json!({
        "title":"Review the envelope", "resolves":["goal","envelope"],
        "alternatives":[{"id":"accept","title":"Accept this measured design","note":"The box is wider than requested.",
            "review":review["review"]}]
    }));
    assert_eq!(decision["ok"], true, "{decision}");
    let id = decision["item"]["id"].as_str().expect("a recorded Decision").to_owned();
    let seen = decision["version"].as_str().expect("the decision's version").to_owned();
    let waiting = journey.gate();
    assert_eq!(waiting["openDecisions"].as_array().map(Vec::len), Some(1), "the Decision waits for the person: {waiting}");
    let page = open_decision_review(&mut journey.fixture, "goal", &id, &seen);
    let context = journey.fixture.state()["workItemsContext"].clone();
    journey.fixture.send(json!({
        "type":"ticket_work_items_decision_choose", "context":context, "review":page["id"],
        "none":true, "reason":"  Keep the box inside the envelope.  "
    })).unwrap();
    let saved = journey.inbox(|inbox| inbox["lastResponse"]["item"] == id.as_str() && inbox["lastResponse"]["error"].is_null());
    assert_eq!(saved["lastResponse"]["operation"], "decline", "{saved}");
    assert!(saved["lastResponse"]["option"].is_null(), "no option was taken: {saved}");
    use intcad_project::work_items::{WorkItems, kinds};
    let store = WorkItems::open(&journey.fixture.root).unwrap();
    let answered = store.load(&id).unwrap().item.unwrap();
    let choice = kinds::decision(&format::item_bytes(&answered).unwrap()).unwrap().choice.expect("the answer is recorded");
    assert_eq!(choice.alternative, None, "no option was taken");
    assert_eq!(choice.waiver, None, "nothing is excused");
    assert_eq!(choice.reason, "Keep the box inside the envelope.");
    let gate = journey.gate();
    assert_eq!(gate["openDecisions"], json!([]), "the Decision is answered: {gate}");
    assert!(gate["requirements"].as_array().unwrap().iter().any(|row| row["id"] == "envelope" && row["verdict"] == "miss"),
        "the miss still counts: {gate}");
    assert_eq!(gate["satisfied"], false, "{gate}");
    let listed = journey.call("open_decisions", json!({}), None);
    assert_eq!(listed["decisions"], json!([]), "{listed}");
    // A second answer to the same request has nothing to answer.
    assert!(journey.fixture.send(json!({
        "type":"ticket_work_items_decision_choose", "context":context, "review":page["id"],
        "option":"accept", "reason":"After all."
    })).is_err(), "an answered Decision takes no second answer");
}

/// INT-1639. The Assistant works in its contribution copy, so that copy's design is the open one
/// when its decision arrives. The review was frozen through the project's own checkout; the
/// decision page and the choice must find it from the copy, which is a linked worktree with a
/// private Git directory of its own.
#[test]
fn window_work_decision_is_reviewed_and_chosen_from_the_contribution_copy() {
    let mut journey = WindowJourney::new(goal_with_extra_requirement(
        "envelope", Some(json!({"path":"Box.sc","max_mm":[1,2,9]})),
    ));
    let created = journey.write("create", json!({"kind":"ticket","title":"Adjust the box"}));
    assert_eq!(created["ok"], true, "{created}");
    let ticket = created["item"]["id"].as_str().unwrap().to_owned();
    let copy = journey.write("start_contribution", json!({"item":ticket}));
    assert_eq!(copy, json!({"ok":true}), "{copy}");
    let design = PathBuf::from(journey.fixture.app.session.path.as_ref().unwrap());
    let copy_root = design.parent().unwrap().to_path_buf();
    journey.fixture.worktrees.push(copy_root.clone());
    let project_root: &std::path::Path = journey.fixture.root.as_ref();
    assert_ne!(copy_root.as_path(), project_root, "the window is in the contribution copy");
    let mut changed = Session::default();
    changed.execute("solid.box", &json!({"length":1,"width":3,"height":4})).unwrap();
    journey.fixture.app.session.doc = changed.doc;
    let saved = journey.write("save", json!({}));
    assert_eq!(saved["result"]["status"], "recorded", "{saved}");
    for _ in 0..2 {
        journey.review(json!({"item":ticket}));
        let published = journey.write("integrate_publish", json!({}));
        assert_eq!(published["ok"], true, "{published}");
    }
    let review = journey.review(json!({}));
    let gate = journey.gate();
    assert!(gate["requirements"].as_array().unwrap().iter().any(|row| row["id"] == "envelope" && row["verdict"] == "miss"), "{gate}");
    let decision = journey.write("open_decision", json!({
        "title":"Review the envelope", "resolves":["goal","envelope"],
        "alternatives":[{"id":"accept","title":"Accept this measured design","note":"The box is wider than requested.",
            "review":review["review"]}]
    }));
    assert_eq!(decision["ok"], true, "{decision}");
    let id = decision["item"]["id"].as_str().expect("a recorded Decision").to_owned();
    let seen = decision["version"].as_str().expect("the decision's version").to_owned();
    assert_eq!(journey.fixture.app.session.path.as_deref(), design.to_str(), "the copy's design is still the open one");
    let page = open_decision_review(&mut journey.fixture, "goal", &id, &seen);
    let option = page["options"].as_array().unwrap().iter().find(|option| option["id"] == "accept")
        .unwrap_or_else(|| panic!("the native page shows the reviewed option: {page}"));
    assert_eq!(option["ready"], true, "the option is choosable from the contribution copy: {page}");
    assert!(option["checks"].as_array().unwrap().iter().any(|row| row["verdict"] == "miss" && row["waiver"] == true),
        "the option shows the missed requirement it may waive: {page}");
    let context = journey.fixture.state()["workItemsContext"].clone();
    journey.fixture.send(json!({
        "type":"ticket_work_items_decision_choose", "context":context, "review":page["id"],
        "option":"accept", "reason":"Accept this measured result."
    })).unwrap();
    let saved = journey.inbox(|inbox| inbox["lastResponse"]["item"] == id.as_str() && inbox["lastResponse"]["error"].is_null());
    assert_eq!(saved["lastResponse"]["operation"], "choose", "{saved}");
    use intcad_project::work_items::{WorkItems, kinds};
    let store = WorkItems::open(&journey.fixture.root).unwrap();
    let selected = store.load(&id).unwrap().item.unwrap();
    let chosen = kinds::decision(&format::item_bytes(&selected).unwrap()).unwrap().choice.unwrap();
    assert_eq!(chosen.alternative.as_deref(), Some("accept"), "the person's choice was recorded from the copy");
}

/// INT-1664. Right after opening its decision the Assistant commented on its own ticket. A
/// comment is activity, not work: the gate does not ask for the ticket to be brought in, so a
/// close is refused only for the open decision and nothing moves the goal. The person's option
/// stays verifiable and choosable, and once chosen the waiver for the reviewed design is in force.
#[test]
fn window_work_decision_stays_choosable_after_the_assistant_comments_on_its_ticket() {
    let mut journey = WindowJourney::new(goal_with_extra_requirement(
        "envelope", Some(json!({"path":"Box.sc","max_mm":[1,2,9]})),
    ));
    let created = journey.write("create", json!({"kind":"ticket","title":"Adjust the box"}));
    assert_eq!(created["ok"], true, "{created}");
    let ticket = created["item"]["id"].as_str().unwrap().to_owned();
    let copy = journey.write("start_contribution", json!({"item":ticket}));
    assert_eq!(copy, json!({"ok":true}), "{copy}");
    let design = PathBuf::from(journey.fixture.app.session.path.as_ref().unwrap());
    journey.fixture.worktrees.push(design.parent().unwrap().to_path_buf());
    let mut changed = Session::default();
    changed.execute("solid.box", &json!({"length":1,"width":3,"height":4})).unwrap();
    journey.fixture.app.session.doc = changed.doc;
    let saved = journey.write("save", json!({}));
    assert_eq!(saved["result"]["status"], "recorded", "{saved}");
    for _ in 0..2 {
        journey.review(json!({"item":ticket}));
        let published = journey.write("integrate_publish", json!({}));
        assert_eq!(published["ok"], true, "{published}");
    }
    let review = journey.review(json!({}));
    let decision = journey.write("open_decision", json!({
        "title":"Review the envelope", "resolves":["goal","envelope"],
        "alternatives":[{"id":"accept","title":"Accept this measured design","note":"The box is wider than requested.",
            "review":review["review"]}]
    }));
    assert_eq!(decision["ok"], true, "{decision}");
    let id = decision["item"]["id"].as_str().expect("a recorded Decision").to_owned();
    let seen = decision["version"].as_str().expect("the decision's version").to_owned();
    let goal_before = journey.fixture.git.resolve(GOAL_REF).unwrap();

    let comment = journey.write("comment", json!({"id":ticket,"text":"Waiting for the person's decision.","action":"blocked"}));
    assert_eq!(comment["ok"], true, "{comment}");
    let gate = journey.gate();
    assert_eq!(gate["unintegratedTickets"], json!([]), "a comment is not work to bring in: {gate}");
    let closed = journey.write("close_goal", json!({}));
    assert_eq!(closed["errorDetails"]["code"], "WAIT_FOR_DECISION", "{closed}");
    assert!(!closed["error"].as_str().unwrap_or_default().contains("Integrate"),
        "the refusal does not send the Assistant to integrate its comment: {closed}");
    assert_eq!(journey.fixture.git.resolve(GOAL_REF).unwrap(), goal_before, "nothing moved the goal");

    let page = open_decision_review(&mut journey.fixture, "goal", &id, &seen);
    let option = page["options"].as_array().unwrap().iter().find(|option| option["id"] == "accept")
        .unwrap_or_else(|| panic!("the native page shows the reviewed option: {page}"));
    assert_eq!(option["ready"], true, "the option stays choosable after the comment: {page}");
    let context = journey.fixture.state()["workItemsContext"].clone();
    journey.fixture.send(json!({
        "type":"ticket_work_items_decision_choose", "context":context, "review":page["id"],
        "option":"accept", "reason":"Accept this measured result."
    })).unwrap();
    let saved = journey.inbox(|inbox| inbox["lastResponse"]["item"] == id.as_str() && inbox["lastResponse"]["error"].is_null());
    assert_eq!(saved["lastResponse"]["operation"], "choose", "{saved}");
    let gate = journey.gate();
    assert!(gate["requirements"].as_array().unwrap().iter().any(|row| row["id"] == "envelope" && row["verdict"] == "waived"),
        "the waiver for the reviewed design is in force: {gate}");
    assert_eq!(gate["satisfied"], true, "{gate}");
}

#[test]
fn window_work_end_to_end_measured_pass() {
    let mut journey = WindowJourney::new(goal_with_extra_requirement(
        "envelope", Some(json!({"path":"Box.sc","max_mm":[5,5,5]})),
    ));
    let created = journey.write("create", json!({"kind":"ticket","title":"Adjust the box"}));
    assert_eq!(created["ok"], true, "{created}");
    let ticket = created["item"]["id"].as_str().unwrap();
    let edited = journey.write("edit", json!({"id":ticket,"seen":created["version"],"description":"Keep the design within both limits."}));
    assert_eq!(edited["ok"], true, "{edited}");
    let cancelled = journey.write("integrate_cancel", json!({}));
    assert_eq!(cancelled["errorDetails"]["code"], "REVIEW_REQUIRED", "{cancelled}");
    let copy = journey.write("start_contribution", json!({"item":ticket}));
    assert_eq!(copy, json!({"ok":true}), "{copy}");
    let design = PathBuf::from(journey.fixture.app.session.path.as_ref().unwrap());
    journey.fixture.worktrees.push(design.parent().unwrap().to_path_buf());
    // Replace the design with another single box so both measurements remain covered.
    let mut changed = Session::default();
    changed.execute("solid.box", &json!({"length":1,"width":3,"height":4})).unwrap();
    journey.fixture.app.session.doc = changed.doc;
    let saved = journey.write("save", json!({}));
    assert_eq!(saved["result"]["status"], "recorded", "{saved}");
    let work_commit = Git::open(design.parent().unwrap()).unwrap().resolve("HEAD").unwrap();
    let checked = journey.write("check", json!({
        "item":ticket, "paths":["Box.sc"], "result":"pass", "measured":12
    }));
    assert_eq!(checked["ok"], true, "{checked}");

    for _ in 0..2 {
        journey.review(json!({"item":ticket}));
        let published = journey.write("integrate_publish", json!({}));
        assert_eq!(published["ok"], true, "{published}");
    }
    let review = journey.review(json!({}));
    let reviewed_tree = journey.review_tree(&review);
    let gate = journey.gate();
    assert_eq!(gate["satisfied"], true, "{gate}");
    assert_eq!(gate["confirmedRequirements"], 2, "{gate}");
    assert!(gate["requirements"].as_array().unwrap().iter().all(|row| row["verdict"] == "pass"), "{gate}");
    let closed = journey.write("close_goal", json!({}));
    assert_eq!(closed["ok"], true, "{closed}");
    let delivered = journey.write("deliver_goal", json!({}));
    assert_eq!(delivered["ok"], true, "{delivered}");

    let git = &journey.fixture.git;
    let tip = git.resolve("refs/heads/main").unwrap();
    let paths = git.text(&["diff", "--name-only", &reviewed_tree, &tip]).unwrap();
    assert_eq!(paths.lines().count(), 1, "{paths}");
    let receipt = format::parse_event(&git.blob(&tip, &paths).unwrap().unwrap()).unwrap();
    assert_eq!(receipt.kind, "delivery");
    let delivered_tree = git.tree_from(Some(&tip), &[(paths, None)]).unwrap();
    assert_eq!(delivered_tree, reviewed_tree);
    for commit in [created["version"].as_str().unwrap(), &work_commit, &tip, &git.resolve(GOAL_REF).unwrap()] {
        let message = git.text(&["show", "-s", "--format=%B", commit]).unwrap();
        let actor = intcad_project::work_items::actor::actor_of_commit(&message).unwrap();
        assert_eq!(actor.agent.as_deref(), Some("fixture-agent"), "{commit}: {message}");
    }
}

#[test]
fn panel_goal_projection_is_derived() {
    let mut old = Goal::new();
    let seen = old.git.text(&["show-ref"]).unwrap();
    let inbox = old.inbox(|inbox| !inbox["goals"].as_array().unwrap().is_empty());
    let legacy = &inbox["goals"][0];
    assert_eq!(legacy["legacy"], true, "{legacy}");
    assert_eq!(legacy["title"], "Bounded volume");
    assert_eq!(legacy["requirements"][0]["title"], "Volume limit");
    assert!(legacy["target"].is_null());
    assert!(inbox["requests"].as_array().unwrap().is_empty(), "{inbox}");
    assert_eq!(old.git.text(&["show-ref"]).unwrap(), seen);

    let mut modern = Goal::bare();
    let mut goal = format::parse_item(&modern.git.blob(&modern.tip, &Item::path("goal")).unwrap().unwrap()).unwrap();
    goal.extra.insert("delivery_target".into(), json!("refs/heads/main"));
    let tree = modern.git.tree_from(Some(&modern.tip), &[(Item::path("goal"), Some(format::item_bytes(&goal).unwrap()))]).unwrap();
    let tip = modern.git.commit_object(&tree, &[modern.tip.clone()], "Set delivery destination").unwrap();
    modern.git.text(&["update-ref", GOAL_REF, &tip]).unwrap();
    let inbox = modern.inbox(|inbox| inbox["goals"][0]["seen"] == tip);
    let stopped = &inbox["goals"][0];
    assert!(stopped["session"].is_null(), "{stopped}");
    assert_eq!(stopped["satisfied"], true, "{stopped}");
    assert_eq!(stopped["assistantClosureReady"], false, "{stopped}");
}

#[test]
fn panel_goal_projection_distinguishes_uncovered_from_unreadable() {
    let mut journey = WindowJourney::new(goal_with_extra_requirement("manual", None));
    let inbox = journey.inbox(|inbox| inbox["goals"][0]["requirements"].is_array());
    let rows = inbox["goals"][0]["requirements"].as_array().unwrap();
    let manual = rows.iter().find(|row| row["item"] == "manual").unwrap();
    assert_eq!(manual["verdict"], "uncovered", "{inbox}");
}

#[test]
fn panel_goal_projection_reads_embedded_requirement_when_gate_fails() {
    let mut fixture = Goal::new();
    let mut item = format::parse_item(&fixture.git.blob(&fixture.tip, &Item::path("goal")).unwrap().unwrap()).unwrap();
    item.extra.insert("delivery_target".into(), json!("refs/heads/main"));
    let tree = fixture.git.tree_from(Some(&fixture.tip), &[(Item::path("goal"), Some(format::item_bytes(&item).unwrap()))]).unwrap();
    let tip = fixture.git.commit_object(&tree, &[fixture.tip.clone()], "Set destination").unwrap();
    fixture.git.text(&["update-ref", GOAL_REF, &tip]).unwrap();
    ui::tickets::work_items_inbox::test_fail_next_inbox_git_read(&mut fixture.app, &format!("{tip}^{{tree}}"));
    let inbox = fixture.inbox(|inbox| inbox["goals"][0]["seen"] == tip);
    let goal = &inbox["goals"][0];
    assert_eq!(goal["unknown"], true, "{goal}");
    assert_eq!(goal["legacy"], true, "{goal}");
    assert_eq!(goal["requirements"][0]["title"], "Volume limit", "{goal}");
    assert!(inbox["requests"].as_array().unwrap().is_empty(), "{inbox}");
}

#[test]
fn panel_goal_projection_returns_to_the_main_design_without_losing_copy_edits() {
    let mut goal = Goal::bare();
    let (copy, _, _) = goal.contribution("Alice");
    let editing = copy.join("Box.sc").to_string_lossy().into_owned();
    goal.app.session.path = Some(editing.clone());
    goal.app.session.execute("solid.box", &json!({"length": 6, "width": 3, "height": 4})).unwrap();
    let bytes = std::fs::read(&editing).unwrap();
    goal.settle_read();
    let state = goal.state();
    assert_eq!(state["workItemsCanReturnToMain"], true);
    assert!(goal.send(json!({"type":"ticket_work_items_return_to_main","context":"stale"})).is_err());
    assert_eq!(goal.app.session.path.as_deref(), Some(editing.as_str()));
    goal.send(json!({"type":"ticket_work_items_return_to_main","context":state["workItemsContext"],
        "path":copy.join("Ignored.sc")})).unwrap();
    let main = goal.root.join("Box.sc");
    let deadline = Instant::now() + Duration::from_secs(15);
    while goal.app.session.path.as_deref() != main.to_str() {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < deadline, "the main design did not open");
        std::thread::yield_now();
    }
    let copy_session = ui::documents::open_sessions(&goal.app).into_iter()
        .find(|session| session.path.as_deref() == Some(editing.as_str())).unwrap();
    assert!(copy_session.is_dirty());
    assert_eq!(std::fs::read(&editing).unwrap(), bytes);
}

#[test]
fn a_part_material_or_mass_window_does_not_follow_the_person_to_another_tab() {
    let mut goal = Goal::bare();
    goal.app.run("solid.box", json!({"length": 1, "width": 1, "height": 1})).unwrap();
    ui::part_record::open_material(&mut goal.app, 0);
    ui::part_record::open_mass(&mut goal.app, 0);
    assert!(goal.app.part_record.material.is_some() && goal.app.part_record.mass.is_some());
    let mut other = Session::default();
    other.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    other.path = Some(goal.root.join("Other.sc").to_string_lossy().into_owned());
    ui::documents::open_tab(&mut goal.app, other).unwrap();
    assert!(goal.app.part_record.material.is_none() && goal.app.part_record.mass.is_none(),
        "the other design's root has the same id; a draft for the first design must not apply to it");
}

#[test]
fn a_release_package_is_refused_inside_the_projects_own_records_before_a_worker_starts() {
    let mut goal = Goal::bare();
    goal.app.run("solid.box", json!({"length": 1, "width": 1, "height": 1})).unwrap();
    goal.app.apply_off_thread = Some(Duration::ZERO);
    let inside = goal.root.join(".intcad").join("package");
    ui::release_package::export(&mut goal.app, inside.to_string_lossy().into_owned());
    let window = goal.app.release.as_ref().expect("the window opens on the refusal");
    assert!(matches!(window.outcome, Some(Err(_))), "the export is refused at once, not started beside the window");
    assert!(!inside.exists(), "nothing was written into the project's records");
}

#[test]
fn switching_tabs_keeps_unsaved_changes_and_their_marker_without_asking() {
    let mut goal = Goal::bare();
    goal.app.run("solid.box", json!({"length": 1, "width": 1, "height": 1})).unwrap();
    assert!(goal.app.session.is_dirty());
    let first_uid = goal.app.session.uid;
    // Files ▸ Switch folder ▸ double-click another design adds a tab and leaves the first tab,
    // its edit and its unsaved marker as they were, without a prompt.
    let mut other = Session::default();
    other.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    other.path = Some(goal.root.join("Other.sc").to_string_lossy().into_owned());
    ui::documents::open_tab(&mut goal.app, other).unwrap();
    assert_ne!(goal.app.session.uid, first_uid, "the other design is shown in its own tab");
    let sheets = ui::documents::control(&mut goal.app, &json!({}));
    assert_eq!(sheets["documents"].as_array().map(Vec::len), Some(2), "{sheets}");
    assert!(sheets["closing"].is_null() && sheets["quitting"] == false, "switching never opens a save prompt: {sheets}");
    let first_index = ui::documents::open_sessions(&goal.app).iter()
        .position(|session| session.uid == first_uid).expect("the first tab stays open");
    let tabs = ui::documents::tabs_info(&goal.app);
    assert_eq!(tabs[first_index].1, true, "the waiting tab keeps its unsaved marker: {tabs:?}");
    assert!(ui::documents::open_sessions(&goal.app)[first_index].is_dirty(), "the waiting tab keeps its edits");
    // Switching by tab also keeps them and asks nothing.
    ui::documents::switch(&mut goal.app, first_index);
    assert_eq!(goal.app.session.uid, first_uid);
    assert!(goal.app.session.is_dirty());
    let sheets = ui::documents::control(&mut goal.app, &json!({}));
    assert!(sheets["closing"].is_null() && sheets["quitting"] == false, "switching tabs asks nothing: {sheets}");
    // Closing that design still asks first.
    ui::documents::close(&mut goal.app, first_index, false);
    let sheets = ui::documents::control(&mut goal.app, &json!({}));
    assert_eq!(sheets["closing"], json!(first_index), "closing the unsaved design asks first: {sheets}");
}

#[test]
fn a_copied_files_tab_shows_its_own_file_name() {
    let owner = Temp::new("goal-copy-tab");
    let dir = owner.to_path_buf();
    let mut design = Session::default();
    design.execute("solid.box", &json!({"length": 19, "width": 28, "height": 37})).unwrap();
    design.doc_mut().name = "R2v2 Block".into();
    let bytes = solidcraft_engine::io::write_design(&design.doc);
    let original = dir.join("R2v2 Block.sc");
    let copy = dir.join("R2v2 Block (copy).sc");
    std::fs::write(&original, &bytes).unwrap();
    std::fs::copy(&original, &copy).unwrap();
    let mut goal = Goal::bare();
    goal.app.open_path(original.to_str().unwrap()).unwrap();
    goal.app.open_path(copy.to_str().unwrap()).unwrap();
    assert_eq!(goal.app.session.doc.name, "R2v2 Block", "the copied file still carries the design's own name");
    let tabs = ui::documents::tabs_info(&goal.app);
    assert!(tabs.iter().any(|(name, _)| name == "R2v2 Block"), "{tabs:?}");
    assert!(tabs.iter().any(|(name, _)| name == "R2v2 Block (copy)"), "the copied file's tab shows its own name: {tabs:?}");
}

#[test]
fn tab_copy_name_follows_save_as_between_a_copy_and_a_non_copy_path() {
    let mut goal = Goal::bare();
    let (copy_root, _, _) = goal.contribution("Alice");
    goal.app.session.doc_mut().name = "R2v2 Block".into();
    let plain_name = ui::documents::tabs_info(&goal.app)[0].0.clone();
    // Save As into the contribution copy checkout: the tab gets the copy wording.
    let into_copy = copy_root.join("R2v2 Block.sc");
    goal.app.run("file.save_as", json!({"path": into_copy.to_string_lossy()})).unwrap();
    let copy_name = ui::documents::tabs_info(&goal.app)[0].0.clone();
    assert_ne!(copy_name, plain_name);
    assert!(copy_name.to_lowercase().contains("copy"), "the copied checkout names the copy: {copy_name}");
    // The same saved path keeps the cached answer without another lookup.
    assert_eq!(ui::documents::tabs_info(&goal.app)[0].0, copy_name);
    // Save As outside the copy checkout: the cache notices the new path and drops the copy wording.
    let owner = Temp::new("goal-save-as-tab");
    let outside = owner.join("R2v2 Block.sc");
    goal.app.run("file.save_as", json!({"path": outside.to_string_lossy()})).unwrap();
    let outside_name = ui::documents::tabs_info(&goal.app)[0].0.clone();
    assert_eq!(outside_name, "R2v2 Block", "a non-copy path drops the copy wording: {outside_name}");
    assert!(!outside_name.to_lowercase().contains("copy"), "{outside_name}");
}

#[test]
fn a_narrow_tab_keeps_the_end_of_its_name_visible() {
    let room = |text: &str| text.chars().count() <= 10;
    // Fits: unchanged.
    assert_eq!(ui::documents::elide_middle("R2v2-Block", 0, room), "R2v2-Block");
    // Too long: keep as much of the start as fits, then `…`, then the distinguishing tail.
    let copy = ui::documents::elide_middle("R2v2-Block copy •", 7, room);
    assert_eq!(copy.chars().count(), 10, "{copy}");
    assert!(copy.starts_with("R2"), "{copy}");
    assert!(copy.contains('…'), "{copy}");
    assert!(copy.ends_with(" copy •"), "the dirty copy keeps its copy wording and unsaved dot: {copy}");
    let main = ui::documents::elide_middle("R2v2-Block •", 2, room);
    assert_ne!(main, copy, "the main design and the dirty copy still read differently: {main} vs {copy}");
    assert!(main.ends_with(" •") && main.contains('…') && !main.contains("copy"), "{main}");
    // A room too small for even `…` and the tail keeps the tail as far as it fits.
    let tiny = ui::documents::elide_middle("R2v2-Block copy •", 7, |s| s.chars().count() <= 6);
    assert_eq!(tiny, "copy •");
    let none = ui::documents::elide_middle("R2v2-Block", 0, |_| false);
    assert!(none.is_empty(), "{none:?}");
    // Non-ASCII names count characters, not bytes, including right-to-left names.
    let unicode = ui::documents::elide_middle("ブラケット copy •", 7, |s| s.chars().count() <= 9);
    assert_eq!(unicode.chars().count(), 9, "{unicode}");
    assert!(unicode.starts_with('ブ') && unicode.contains('…') && unicode.ends_with(" copy •"), "{unicode}");
    let rtl = ui::documents::elide_middle("עותק של R2v2 Block", 4, |s| s.chars().count() <= 9);
    assert_eq!(rtl.chars().count(), 9, "{rtl}");
    assert!(rtl.ends_with("lock") && rtl.contains('…'), "{rtl}");
    // No width of room makes the result longer than the room.
    for max in 0..=18 {
        let text = ui::documents::elide_middle("R2v2-Block copy •", 7, |s| s.chars().count() <= max);
        assert!(text.chars().count() <= max, "{max}: {text:?}");
    }
}

#[test]
fn a_narrow_tab_keeps_copy_wording_at_whichever_end_the_language_puts_it() {
    use ui::documents::{copy_tail_chars, elide_middle};
    let room = |text: &str| text.chars().count() <= 10;
    // `{name} copy`: the wording is the label's tail, and a narrow tab keeps it.
    assert_eq!(copy_tail_chars("R2v2-Block copy", "R2v2-Block", Some(5)), 5);
    // `Copia de {name}`: the wording leads. Keeping as many characters of the name's end in its
    // place showed `…2v2-Block`, which no longer says the tab is a copy.
    assert_eq!(copy_tail_chars("Copia de R2v2-Block", "R2v2-Block", None), 0);
    let leading = elide_middle("Copia de R2v2-Block", 0, room);
    assert_eq!(leading, "Copia de …", "the copy wording stays where the language puts it");
    let unsaved = elide_middle("Copia de R2v2-Block •", 2, room);
    assert_eq!(unsaved, "Copia d… •", "an unsaved copy keeps its wording's start and its dot");
    assert_ne!(elide_middle("R2v2-Block •", 2, |text: &str| text.chars().count() <= 8), unsaved);
    // A right-to-left catalog's wording is drawn after the name.
    assert_eq!(copy_tail_chars("R2v2 של עותק", "R2v2", Some(8)), 8);
    // The name stands at both ends (it repeats the wording): the catalog's own order decides.
    assert_eq!(copy_tail_chars("copy copy", "copy", Some(5)), 5);
    assert_eq!(copy_tail_chars("Kopie van Kopie van", "Kopie van", None), 0);
    // The name is not found in the shown one at all: the catalog's own wording is the tail, not
    // a difference of two unrelated lengths (`Untitl…ia` lost the wording of `Untitled copia`).
    assert_eq!(copy_tail_chars("Untitled copia", "Senza titolo", Some(6)), 6);
    assert_eq!(elide_middle("Untitled copia", 6, room), "Unt… copia");
    assert_eq!(copy_tail_chars("Copia de Untitled", "Sin título", None), 0);
}

#[test]
#[cfg(unix)]
fn a_narrow_contribution_copy_tab_reads_as_a_copy_in_every_language() {
    let mut goal = Goal::bare();
    let (copy_root, _, _) = goal.contribution("Alice");
    let mut copy_session = Session::opened(
        solidcraft_engine::io::read_design(&std::fs::read(copy_root.join("Box.sc")).unwrap()).unwrap(), None,
    );
    copy_session.path = Some(copy_root.join("Box.sc").to_string_lossy().into_owned());
    ui::documents::open_tab(&mut goal.app, copy_session).unwrap();
    // The same copy checkout holds a design whose file has a default name.
    std::fs::copy(copy_root.join("Box.sc"), copy_root.join("Untitled.sc")).unwrap();
    let mut untitled_session = Session::opened(
        solidcraft_engine::io::read_design(&std::fs::read(copy_root.join("Untitled.sc")).unwrap()).unwrap(), None,
    );
    untitled_session.path = Some(copy_root.join("Untitled.sc").to_string_lossy().into_owned());
    ui::documents::open_tab(&mut goal.app, untitled_session).unwrap();
    let (mut leading, mut trailing) = (0, 0);
    for catalog in ui::i18n::LOCALES {
        let language = catalog.id;
        goal.app.preferences.language = language.into();
        let labels = ui::documents::tab_labels(&goal.app);
        assert_eq!(labels.len(), 3, "{language}: {labels:?}");
        let (main, main_tail) = &labels[0];
        let (copy, copy_tail) = &labels[1];
        assert_eq!(*main_tail, 0, "{language}: the main design has nothing to keep: {labels:?}");
        // The copy's label is the main design's name with the language's wording at one end.
        let (wording, trails) = match (copy.strip_prefix(main.as_str()), copy.strip_suffix(main.as_str())) {
            (Some(rest), _) if !rest.is_empty() => (rest, true),
            (_, Some(rest)) if !rest.is_empty() => (rest, false),
            _ => panic!("{language}: the copy's label is the name with wording at one end: {labels:?}"),
        };
        if trails { trailing += 1 } else { leading += 1 }
        // Room for the wording and the ellipsis, and not for the name as well.
        let width = wording.chars().count() + 1;
        let short = ui::documents::elide_middle(copy, *copy_tail, |text: &str| text.chars().count() <= width);
        let expected = if trails { format!("…{wording}") } else { format!("{wording}…") };
        assert_eq!(short, expected, "{language}: a narrow copy tab keeps its copy wording ({copy})");
        // A copy whose file has a default name, which the language words on its own for the main
        // design (`Untitled` is `Senza titolo`), keeps the same wording: the tail is the
        // wording's, whatever the plain name is shown as.
        let (untitled, untitled_tail) = &labels[2];
        assert_eq!(*untitled, copy.replace(main.as_str(), "Untitled"), "{language}: {labels:?}");
        assert_eq!(untitled_tail, copy_tail, "{language}: a default-named copy keeps the same wording: {labels:?}");
    }
    assert!(leading > 0 && trailing > 0, "catalogs of both orders were checked: {leading} leading, {trailing} trailing");
}

#[test]
#[cfg(unix)]
fn main_and_contribution_copy_tabs_show_which_design_is_the_copy() {
    let mut goal = Goal::bare();
    let (copy_root, _, _) = goal.contribution("Alice");
    goal.app.session.doc_mut().name = "R2v2 Block".into();
    let mut copy_session = Session::opened(
        solidcraft_engine::io::read_design(&std::fs::read(copy_root.join("Box.sc")).unwrap()).unwrap(), None,
    );
    copy_session.path = Some(copy_root.join("Box.sc").to_string_lossy().into_owned());
    copy_session.doc_mut().name = "R2v2 Block".into();
    ui::documents::open_tab(&mut goal.app, copy_session).unwrap();
    let tabs = ui::documents::tabs_info(&goal.app);
    assert_eq!(tabs.len(), 2, "{tabs:?}");
    let main_name = &tabs[0].0;
    assert!(!main_name.is_empty(), "{tabs:?}");
    assert_ne!(tabs[1].0, *main_name, "the contribution copy's tab differs from the main design's: {tabs:?}");
    assert!(tabs[1].0.to_lowercase().contains("copy"), "the copy's tab says it is a copy: {tabs:?}");
}

#[test]
#[cfg(unix)]
fn delivering_from_a_copy_tab_says_to_switch_to_the_main_design_tab() {
    let mut fixture = acceptance_goal();
    let (copy_root, _, _) = fixture.contribution("Alice");
    fixture.app.session.path = Some(copy_root.join("Box.sc").to_string_lossy().into_owned());
    open_goal_page(&mut fixture);
    let state = fixture.state();
    assert_eq!(state["workItemsCanReturnToMain"], true, "{state}");
    let review = fixture.request("accept_review", "acceptance-in-copy");
    fixture.post(review);
    fixture.settle();
    let reply = fixture.state()["workItemsGoal"].clone();
    assert_eq!(reply["status"], "acceptance_ready", "{reply}");
    let main = fixture.git.resolve("refs/heads/main").unwrap();
    let mut accept = fixture.request("accept_deliver", "deliver-from-copy");
    accept["type"] = json!("ticket_work_items_accept_deliver");
    accept["review"] = reply["review"]["id"].clone();
    accept["checked"] = json!([]);
    fixture.send(accept).unwrap();
    fixture.settle_publication();
    let reply = fixture.state()["workItemsGoal"].clone();
    let error = &reply["result"]["error"];
    assert_eq!(error["situation"], "delivery_target_open", "{reply}");
    assert_eq!(error["summary"], "The main design is open in another tab or window.", "{reply}");
    assert_eq!(error["next"], "Switch to the main design's tab, then deliver again.", "{reply}");
    assert_eq!(error["action"], "none", "no generic Retry button: {reply}");
    assert!(error["details"].as_str().unwrap_or_default().contains("`main` is open in"), "{reply}");
    assert_eq!(fixture.git.resolve("refs/heads/main").unwrap(), main, "the refused delivery changed nothing");
}

#[test]
fn panel_goal_projection_reads_goal_activity_in_history_order() {
    use intcad_project::work_items::{Actor, WorkItems};
    let mut goal = Goal::bare();
    let store = WorkItems::open(&goal.root).unwrap();
    let person = Actor::human("alice").unwrap();
    store.comment("goal", &person, "First", Some("z-first")).unwrap();
    store.comment("goal", &person, "Second", Some("a-second")).unwrap();
    let state = goal.state();
    goal.send(json!({"type":"ticket_work_items_refresh","context":state["workItemsContext"]})).unwrap();
    goal.settle_read();
    let state = goal.state();
    let events = state["workItems"]["detail"]["events"].as_array().unwrap();
    assert_eq!(events.iter().map(|event| event["text"].as_str().unwrap()).collect::<Vec<_>>(), ["First", "Second"]);
    assert!(events.iter().all(|event| event["recordedAt"].is_string()), "{events:?}");
}

#[test]
fn window_work_end_to_end_uncovered() {
    let mut journey = WindowJourney::new(goal_with_extra_requirement("manual", None));
    let review = journey.review(json!({}));
    let gate = journey.gate();
    assert!(gate["requirements"].as_array().unwrap().iter().any(|row| row["id"] == "manual" && row["verdict"] == "uncovered"), "{gate}");
    let closed = journey.write("close_goal", json!({}));
    assert_eq!(closed["errorDetails"]["code"], "DECISION_REQUIRED", "{closed}");
    let decision = journey.write("open_decision", json!({
        "title":"Review the requirement", "resolves":["goal","manual"],
        "alternatives":[{"id":"measure","title":"Arrange a manual check","review":review["review"],"note":"Review before continuing"}]
    }));
    assert_eq!(decision["ok"], true, "{decision}");
}

#[test]
fn window_work_end_to_end_miss_human_waiver_and_changed_tree() {
    use intcad_project::work_items::kinds::Waiver;
    use ui::tickets::work_items_inbox::HumanAction;
    let mut journey = WindowJourney::new(goal_with_extra_requirement(
        "envelope", Some(json!({"path":"Box.sc","max_mm":[1,9,9]})),
    ));
    let review = journey.review(json!({}));
    let gate = journey.gate();
    assert!(gate["requirements"].as_array().unwrap().iter().any(|row| row["id"] == "envelope" && row["verdict"] == "miss"), "{gate}");
    let before = journey.fixture.git.resolve("HEAD").unwrap();
    for tool in ["close_goal", "deliver_goal"] {
        let refused = journey.write(tool, json!({}));
        assert_eq!(refused["errorDetails"]["code"], "DECISION_REQUIRED", "{refused}");
    }
    let decision = journey.write("open_decision", json!({
        "title":"Review the envelope", "resolves":["goal","envelope"],
        "alternatives":[{"id":"accept","title":"Accept this measured design","review":review["review"],"note":"The box is wider than requested."}]
    }));
    let id = decision["item"]["id"].as_str().expect("a recorded Decision");
    let reviewed_tree = journey.review_tree(&review);
    assert_eq!(journey.fixture.git.resolve("HEAD").unwrap(), before);

    // Reopen the project in a fresh window state. The pending Decision is read from disk;
    // the old in-memory review cannot be used to deliver.
    let fixture = &mut journey.fixture;
    let mut session = Session::default();
    session.doc = fixture.app.session.doc.clone();
    session.path = fixture.app.session.path.clone();
    session.mark_saved();
    let mut app = SolveApp::new(session, Default::default());
    app.preferences = fixture.app.preferences.clone();
    app.home.open = false;
    app.account = ui::account::State::with_port(Box::new(Account::signed_in("alice")));
    ui::tickets::set_host(&mut app, true);
    ui::tickets::set_host_agent(&mut app, Some("fixture-agent"));
    ui::work_items_session::bind(&mut app, "goal").unwrap();
    let (_, scope) = super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount::install_in(&mut app, &fixture.root, "alice");
    fixture.app = app;
    journey.scope = scope;
    assert_eq!(journey.call("open_decisions", json!({}), None)["decisions"][0]["id"], id);
    let blocked = journey.write("deliver_goal", json!({}));
    assert_eq!(blocked["errorDetails"]["code"], "REVIEW_REQUIRED", "{blocked}");
    journey.respond(id, HumanAction::Choose {
        alternative:"accept".into(), reason:"Accept just this measured result.".into(),
        waive: Some(Waiver { candidate_tree:reviewed_tree.clone(), requirements:vec!["envelope".into()] }),
    });
    let refreshed = journey.review(json!({}));
    assert_eq!(journey.review_tree(&refreshed), reviewed_tree);
    assert_eq!(journey.gate()["satisfied"], true);

    let git = &journey.fixture.git;
    let tip = git.resolve(GOAL_REF).unwrap();
    let tree = git.tree_from(Some(&tip), &[("changed.txt".into(), Some(b"A change after the decision".to_vec()))]).unwrap();
    let changed = git.commit_object(&tree, &[tip], "Change after the decision").unwrap();
    git.text(&["update-ref", GOAL_REF, &changed]).unwrap();
    journey.review(json!({}));
    assert_eq!(journey.gate()["satisfied"], false);
    let refused = journey.write("deliver_goal", json!({}));
    assert_eq!(refused["errorDetails"]["code"], "DECISION_REQUIRED", "{refused}");
    assert_eq!(journey.fixture.git.resolve("HEAD").unwrap(), before);
}

#[test]
fn window_work_end_to_end_miss_decision_delivers_as_is_after_waiver() {
    use intcad_project::work_items::kinds::Waiver;
    use ui::tickets::work_items_inbox::HumanAction;
    let mut journey = WindowJourney::new(goal_with_extra_requirement(
        "envelope", Some(json!({"path":"Box.sc","max_mm":[1,9,9]})),
    ));
    let review = journey.review(json!({}));
    let gate = journey.gate();
    assert!(gate["requirements"].as_array().unwrap().iter().any(|row| row["id"] == "envelope" && row["verdict"] == "miss"), "{gate}");
    let before = journey.fixture.git.resolve("HEAD").unwrap();
    for tool in ["close_goal", "deliver_goal"] {
        let refused = journey.write(tool, json!({}));
        assert_eq!(refused["errorDetails"]["code"], "DECISION_REQUIRED", "{refused}");
    }
    let decision = journey.write("open_decision", json!({
        "title":"Review the envelope", "resolves":["goal","envelope"],
        "alternatives":[{"id":"accept","title":"Accept this measured design","review":review["review"],"note":"The box is wider than requested."}]
    }));
    assert_eq!(decision["ok"], true, "{decision}");
    let id = decision["item"]["id"].as_str().expect("a recorded Decision");
    let reviewed_tree = journey.review_tree(&review);
    journey.respond(id, HumanAction::Choose {
        alternative:"accept".into(), reason:"Accept just this measured result.".into(),
        waive: Some(Waiver { candidate_tree:reviewed_tree.clone(), requirements:vec!["envelope".into()] }),
    });
    let refreshed = journey.review(json!({}));
    assert_eq!(journey.review_tree(&refreshed), reviewed_tree);
    let gate = journey.gate();
    assert_eq!(gate["satisfied"], true, "{gate}");
    assert!(gate["requirements"].as_array().unwrap().iter().any(|row| row["id"] == "envelope" && row["verdict"] == "waived" && row["decision"] == id), "{gate}");

    let closed = journey.write("close_goal", json!({}));
    assert_eq!(closed["ok"], true, "{closed}");
    let delivered = journey.write("deliver_goal", json!({}));
    assert_eq!(delivered["ok"], true, "{delivered}");
    let git = &journey.fixture.git;
    let tip = git.resolve("refs/heads/main").unwrap();
    let paths = git.text(&["diff", "--name-only", &reviewed_tree, &tip]).unwrap();
    assert_eq!(paths.lines().count(), 1, "{paths}");
    let receipt = format::parse_event(&git.blob(&tip, &paths).unwrap().unwrap()).unwrap();
    assert_eq!(receipt.kind, "delivery");
    assert_eq!(receipt.extra["decision"], "evidence");
    assert!(receipt.extra["waiver_versions"][id].is_string(),
        "the delivery receipt keeps the waived decision's version: {}", receipt.extra["waiver_versions"]);
    let delivered_tree = git.tree_from(Some(&tip), &[(paths, None)]).unwrap();
    assert_eq!(delivered_tree, reviewed_tree, "the waived design is delivered as reviewed");
    assert_ne!(git.resolve("HEAD").unwrap(), before);
}

#[test]
fn window_work_end_to_end_miss_decision_person_delivers_as_is_after_waiver() {
    use intcad_project::work_items::kinds::Waiver;
    use ui::tickets::work_items_inbox::HumanAction;
    let mut journey = WindowJourney::new(goal_with_extra_requirement(
        "envelope", Some(json!({"path":"Box.sc","max_mm":[1,9,9]})),
    ));
    let review = journey.review(json!({}));
    let reviewed_tree = journey.review_tree(&review);
    let decision = journey.write("open_decision", json!({
        "title":"Review the envelope", "resolves":["goal","envelope"],
        "alternatives":[{"id":"accept","title":"Accept this measured design","review":review["review"],"note":"The box is wider than requested."}]
    }));
    assert_eq!(decision["ok"], true, "{decision}");
    let id = decision["item"]["id"].as_str().expect("a recorded Decision");
    journey.respond(id, HumanAction::Choose {
        alternative:"accept".into(), reason:"Accept just this measured result.".into(),
        waive: Some(Waiver { candidate_tree:reviewed_tree.clone(), requirements:vec!["envelope".into()] }),
    });
    let gate = journey.gate();
    assert_eq!(gate["satisfied"], true, "{gate}");
    let fixture = &mut journey.fixture;
    open_goal_page(fixture);
    let main = fixture.git.resolve("refs/heads/main").unwrap();
    let request = fixture.request("accept_review", "acceptance");
    let result = fixture.send(request);
    assert!(result.is_ok(), "a waived miss opens the person's acceptance review: {result:?}");
    fixture.settle();
    let shown = fixture.state();
    let reply = &shown["workItemsGoal"];
    assert_eq!(reply["status"], "acceptance_ready", "{reply}");
    assert_eq!(reply["review"]["canAccept"], true, "a waived miss is ready for acceptance: {reply}");
    assert_eq!(fixture.git.resolve("refs/heads/main").unwrap(), main, "review alone must not publish");
    let mut accept = fixture.request("accept_deliver", "deliver");
    accept["type"] = json!("ticket_work_items_accept_deliver");
    accept["review"] = reply["review"]["id"].clone();
    accept["checked"] = json!([]);
    fixture.send(accept).unwrap();
    fixture.settle_publication();
    let reply = fixture.state()["workItemsGoal"].clone();
    assert_eq!(reply["result"]["status"], "recorded", "{reply}");
    let after = fixture.git.resolve("refs/heads/main").unwrap();
    assert_ne!(after, main, "the person's delivery published the reviewed design");
    let receipts = intcad_project::work_items::deliver::history(fixture.root.as_path(), "goal", "refs/heads/main", &after)
        .unwrap().receipts;
    assert_eq!(receipts.len(), 1);
    assert!(receipts[0].present && !receipts[0].undone);
    assert_eq!(receipts[0].event.extra["acceptance"]["reviewer"], "alice");
    let delivered_tree = fixture.git.tree_from(Some(&after), &[(receipts[0].path.clone(), None)]).unwrap();
    assert_eq!(delivered_tree, reviewed_tree, "the waived design is delivered as reviewed");
}

#[test]
fn window_work_end_to_end_protected_changes() {
    let mut journey = WindowJourney::new(Goal::new());
    let before = journey.fixture.git.text(&["show-ref"]).unwrap();
    let before_status = journey.fixture.git.text(&["status","--porcelain"]).unwrap();
    let seen = journey.fixture.git.resolve("refs/heads/task/limit").unwrap();
    let refused = journey.write("edit", json!({
        "id":"limit","seen":seen,"requirement":{"constraint":{"kind":"manual"}}
    }));
    assert_eq!(refused["errorDetails"]["code"], "PERSON_MUST_DECIDE", "{refused}");
    let refused = journey.write("edit", json!({"id":"goal","seen":journey.fixture.tip,"links":[]}));
    assert_eq!(refused["errorDetails"]["code"], "PERSON_MUST_DECIDE", "{refused}");
    for tool in ["confirm_requirement", "choose_decision"] {
        let refused = journey.call(tool, json!({"id":"limit","seen":seen}), None);
        assert_eq!(refused["error"]["code"], -32602, "{refused}");
    }
    let file = journey.fixture.root.join(".intcad/overwrite.sc");
    journey.fixture.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let reply = ui::agent_chat::test_in_app_tool_request(&mut journey.fixture.app, journey.scope.clone(), true, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":"execute","arguments":{"command":"file.save_as","params":{"path":file}}}
    }));
    let result = super::work_items_record_tests::settle_bridge_tool(&mut journey.fixture.app, &journey.fixture.ctx, reply, None);
    assert_eq!(result["result"]["isError"], true, "{result}");
    assert!(!file.exists());
    assert_eq!(journey.fixture.git.text(&["show-ref"]).unwrap(), before);
    assert_eq!(journey.fixture.git.text(&["status","--porcelain"]).unwrap(), before_status);
}

#[test]
fn window_work_end_to_end_pending_then_confirmed() {
    use ui::tickets::work_items_inbox::HumanAction;
    let mut journey = WindowJourney::new(Goal::bare());
    let proposed = journey.write("create", json!({"kind":"requirement","title":"From the brief"}));
    assert_eq!(proposed["ok"], true, "{proposed}");
    let id = proposed["item"]["id"].as_str().unwrap();
    let linked = journey.write("link_requirement", json!({"requirement":id,"seen":journey.fixture.tip}));
    assert_eq!(linked["ok"], true, "{linked}");
    assert_eq!(journey.gate()["confirmedRequirements"], 0);
    journey.respond(id, HumanAction::Confirm);
    assert_eq!(journey.gate()["confirmedRequirements"], 1);
}

#[test]
fn window_work_refuses_relinking_a_requirement_the_person_removed_and_says_why() {
    // INT-1680: the project refuses the Assistant's attempt to link back a requirement the person
    // removed. The window must report that refusal as a refusal (nothing was recorded, a person
    // must do it), with the project's reason, never as an unverified result to be retried.
    use intcad_project::work_items::{Actor, WorkItems};
    let mut journey = WindowJourney::new(Goal::new());
    let store = WorkItems::open(&journey.fixture.root).unwrap();
    let person = Actor::human("alice").unwrap();
    let limit_tip = journey.fixture.git.resolve("refs/heads/task/limit").unwrap();
    let removed = store
        .unlink_requirement_pinned(&person, "goal", &journey.fixture.tip, "limit", &limit_tip)
        .unwrap()
        .commit
        .commit;
    let before = journey.fixture.git.text(&["show-ref"]).unwrap();
    let refused = journey.write("link_requirement", json!({"requirement":"limit","seen":removed}));
    assert_eq!(refused["ok"], false, "{refused}");
    assert_ne!(refused["errorDetails"]["code"], "RESULT_UNVERIFIED", "{refused}");
    assert_eq!(refused["errorDetails"]["code"], "PERSON_MUST_DECIDE", "{refused}");
    let message = refused["error"].as_str().unwrap_or_default();
    assert!(message.contains("only a person can add it back"), "{refused}");
    assert!(message.contains("Nothing was recorded"), "{refused}");
    assert_eq!(journey.fixture.git.text(&["show-ref"]).unwrap(), before, "a refused link records nothing");
}

#[test]
fn window_work_end_to_end_signed_out() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut fixture = Goal::bare_signed_out();
    let before = fixture.git.text(&["show-ref"]).unwrap();
    let (_, scope) = SaveBridgeAccount::install_in(&mut fixture.app, &fixture.root, "alice");
    let reply = ui::agent_chat::test_in_app_tool_request(&mut fixture.app, scope, true, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.comment",
            "arguments":{"id":"goal","text":"This must be refused"}}
    }));
    let reply = settle_bridge_tool(&mut fixture.app, &fixture.ctx, reply, None);
    assert_eq!(reply["result"]["structuredContent"]["errorDetails"]["code"], "AUTH_REQUIRED", "{reply}");
    assert_eq!(fixture.git.text(&["show-ref"]).unwrap(), before);
}

#[test]
fn panel_readiness_requires_real_human_controls() {
    // A real, signed-in, opted-in window whose Tickets page is loaded and activated is ready:
    // the page state carries the live readiness the Assistant admission reads.
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    settle_ready_window(&mut usable);
    assert_eq!(usable.state()["workItemsReady"], true, "a usable human entry is ready");

    // A window that never showed the page is not ready, and it admits nothing.
    let mut closed = Goal::new();
    let before = closed.git.text(&["show-ref"]).unwrap();
    assert_ne!(closed.state()["workItemsReady"], true, "a window with no page is not ready");
    let refused = ui::agent_chat::test_run_work_command(&mut closed.app, &closed.ctx,
        "work_item.create", json!({"kind":"ticket","title":"Not admitted without a page"}));
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(closed.git.text(&["show-ref"]).unwrap(), before, "the refused write changed no ref");

    // The Tickets entry being off is not readiness.
    let mut disabled = Goal::new();
    disabled.app.preferences.part_tickets = false;
    assert_ne!(disabled.state()["workItemsReady"], true, "an opted-out window is not ready");

    // Signed out is not readiness.
    let mut signed_out = Goal::bare_signed_out();
    assert_ne!(signed_out.state()["workItemsReady"], true, "a signed-out window is not ready");
}

#[test]
fn panel_readiness_admits_only_through_the_live_in_app_bridge() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let create = || json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
        "arguments":{"kind":"ticket","title":"Through the human entry"}}});

    // A usable window admits a goal write through the in-app bridge, still behind approval,
    // and records it.
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    let (_, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let before = usable.git.text(&["show-ref"]).unwrap();
    let request = ui::agent_chat::test_in_app_tool_request_live(&mut usable.app, scope.clone(), create());
    let admitted = settle_bridge_tool(&mut usable.app, &usable.ctx, request, Some(true));
    assert_ne!(admitted["result"]["isError"], true, "{admitted}");
    assert_ne!(usable.git.text(&["show-ref"]).unwrap(), before, "the admitted write recorded");

    // No human page: the live bridge offers no Work Items tool and nothing moves.
    let mut closed = Goal::new();
    let (_, closed_scope) = SaveBridgeAccount::install_in(&mut closed.app, &closed.root, "alice");
    let before = closed.git.text(&["show-ref"]).unwrap();
    let request = ui::agent_chat::test_in_app_tool_request_live(&mut closed.app, closed_scope, create());
    let refused = settle_bridge_tool(&mut closed.app, &closed.ctx, request, None);
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE",
        "no human page refuses the tool in plain words: {refused}");
    assert_eq!(closed.git.text(&["show-ref"]).unwrap(), before, "the refused write changed no ref");

    // The Tickets entry off is not readiness either.
    let mut disabled = Goal::new();
    bind_window_goal(&mut disabled);
    disabled.frame(vec![], false, |_| {});
    disabled.app.preferences.part_tickets = false;
    let (_, disabled_scope) = SaveBridgeAccount::install_in(&mut disabled.app, &disabled.root, "alice");
    let before = disabled.git.text(&["show-ref"]).unwrap();
    let request = ui::agent_chat::test_in_app_tool_request_live(&mut disabled.app, disabled_scope, create());
    let refused = settle_bridge_tool(&mut disabled.app, &disabled.ctx, request, None);
    assert!(refused["error"].is_object() || refused["result"]["isError"] == true, "{refused}");
    assert_eq!(disabled.git.text(&["show-ref"]).unwrap(), before);

    let generic = ui::agent_chat::test_in_app_tool_request_live(&mut usable.app, scope, json!({
        "jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"execute",
            "arguments":{"command":"work_item.create","params":{"kind":"ticket","title":"Generic"}}}}));
    let before = usable.git.text(&["show-ref"]).unwrap();
    let refused = settle_bridge_tool(&mut usable.app, &usable.ctx, generic, None);
    assert!(refused["error"].is_object() || refused["result"]["isError"] == true, "{refused}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the generic route wrote nothing");
}

#[test]
fn a_stale_page_generation_refuses_a_bridged_write() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    settle_ready_window(&mut usable);
    let generation = ui::tickets::test_readiness_generation(&usable.app);
    assert_ne!(generation, 0, "the page is ready before the turn");
    let (_, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    // The page reloads under the same window before the admitted call runs.
    ui::tickets::test_bump_page_activation(&mut usable.app);
    usable.app.logic(&usable.ctx);
    let before = usable.git.text(&["show-ref"]).unwrap();
    let request = ui::agent_chat::test_in_app_tool_request_at_generation(&mut usable.app, scope, generation, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
            "arguments":{"kind":"ticket","title":"Stale page"}}
    }));
    // The bridge answers a call its turn's stale pin names at once, with the plain refusal.
    let refused = settle_bridge_tool(&mut usable.app, &usable.ctx, request, None);
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE",
        "a stale generation is refused in plain words: {refused}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the stale write changed no ref");
}

#[test]
fn a_page_closed_mid_turn_refuses_a_bridged_write() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    settle_ready_window(&mut usable);
    let generation = ui::tickets::test_readiness_generation(&usable.app);
    let (_, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    ui::tickets::test_close_page(&mut usable.app);
    usable.app.logic(&usable.ctx);
    let before = usable.git.text(&["show-ref"]).unwrap();
    let request = ui::agent_chat::test_in_app_tool_request_at_generation(&mut usable.app, scope, generation, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
            "arguments":{"kind":"ticket","title":"Closed page"}}
    }));
    let refused = settle_bridge_tool(&mut usable.app, &usable.ctx, request, None);
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE",
        "a closed page is refused in plain words: {refused}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the closed-page write changed no ref");
}

#[test]
fn an_account_switched_mid_turn_refuses_a_bridged_write() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    settle_ready_window(&mut usable);
    let (_, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    // The turn and its admission were authorized for alice.
    let generation = ui::tickets::pin_readiness_generation(&mut usable.app);
    // The account changes after admission.
    SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "bob");
    usable.app.logic(&usable.ctx);
    let before = usable.git.text(&["show-ref"]).unwrap();
    let request = ui::agent_chat::test_in_app_tool_request_at_generation(&mut usable.app, scope, generation, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
            "arguments":{"kind":"ticket","title":"Switched account"}}
    }));
    // Whether the bridge withholds the tool or the window refuses it after approval, the write
    // is typed and nothing moves.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    let mut approved = false;
    let refused = loop {
        if let Some(id) = ui::agent_chat::test_pump_in_app_tools(&mut usable.app) {
            ui::agent_chat::approve(&mut usable.app, id, true);
            approved = true;
        }
        usable.app.logic(&usable.ctx);
        if let Ok(result) = request.try_recv() {
            break result;
        }
        assert!(std::time::Instant::now() < deadline, "the switched-account request never answered");
        std::thread::yield_now();
    };
    let _ = approved;
    let code = &refused["result"]["structuredContent"]["errorDetails"]["code"];
    assert!(refused["error"]["code"] == -32602
        || code == "WORK_CHANGED" || code == "AuthRequired",
        "the switched account refused with a typed code: {refused}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the switched-account write changed no ref");
}

#[test]
fn an_assistant_delivery_with_an_unreadable_readback_is_uncertain() {
    let mut fixture = Goal::new();
    bind_window_goal(&mut fixture);
    let mut changed = Session::default();
    changed.execute("solid.box", &json!({"length": 1, "width": 3, "height": 4})).unwrap();
    let delivered = solidcraft_engine::io::write_design(&changed.doc);
    let tree = fixture.git.tree_from(Some(&fixture.tip), &[("Box.sc".into(), Some(delivered))]).unwrap();
    let source = fixture.git.commit_object(&tree, &[fixture.tip.clone()], "Passing design change").unwrap();
    fixture.git.text(&["update-ref", GOAL_REF, &source]).unwrap();
    let run = ui::agent_chat::test_run_work_command;
    let review = run(&mut fixture.app, &fixture.ctx, "work_item.integrate", json!({"item":"goal"}));
    assert_eq!(review["ok"], true, "{review}");
    let closed = run(&mut fixture.app, &fixture.ctx, "work_item.close_goal", json!({}));
    assert_eq!(closed["ok"], true, "{closed}");
    intcad_project::work_items::set_test_after_delivery_ref(&fixture.root);
    intcad_project::work_items::set_test_delivery_readback_fail(&fixture.root);
    let result = run(&mut fixture.app, &fixture.ctx, "work_item.deliver_goal", json!({}));
    assert_eq!(result["errorDetails"]["code"], "RESULT_UNVERIFIED",
        "an unreadable read-back is uncertain, never no effect: {result}");
    assert_ne!(fixture.git.resolve("refs/heads/main").unwrap(), fixture.tip,
        "the publication happened before the unreadable read-back");
}

#[test]
fn the_handoff_keeps_tickets_open_and_the_assistant_works_in_a_copy() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    let destination = usable.git.resolve("refs/heads/main").unwrap();
    let (_, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    // The handoff opens the Assistant panel; the Tickets page stays loaded and usable.
    ui::agent_chat::toggle(&mut usable.app);
    settle_ready_window(&mut usable);
    assert_eq!(usable.state()["workItemsReady"], true, "the handoff keeps the human entry usable");
    // The assistant creates a ticket under the goal.
    let create = ui::agent_chat::test_in_app_tool_request_live(&mut usable.app, scope.clone(), json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
            "arguments":{"kind":"ticket","title":"Assistant handoff ticket"}}
    }));
    let created = settle_bridge_tool(&mut usable.app, &usable.ctx, create, Some(true));
    let ticket = created["result"]["structuredContent"]["item"]["id"].as_str()
        .expect("the assistant created a ticket").to_string();
    // It starts a contribution copy for that ticket.
    let start = ui::agent_chat::test_in_app_tool_request_live(&mut usable.app, scope.clone(), json!({
        "jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"work_item.start_contribution",
            "arguments":{"item":ticket}}
    }));
    let started = settle_bridge_tool(&mut usable.app, &usable.ctx, start, Some(true));
    assert_eq!(started["result"]["isError"], false, "{started}");
    // The window now works in the contribution copy; its save records there.
    settle_ready_window(&mut usable);
    usable.app.session.execute("solid.sphere", &json!({"diameter": 2})).unwrap();
    let save = ui::agent_chat::test_in_app_tool_request_live(&mut usable.app, scope, json!({
        "jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"work_item.save","arguments":{}}
    }));
    let saved = settle_bridge_tool(&mut usable.app, &usable.ctx, save, Some(true));
    assert_eq!(saved["result"]["structuredContent"]["result"]["status"], "recorded", "{saved}");
    let branches = usable.git.text(&["for-each-ref", "--format=%(refname)", "refs/heads/work/"]).unwrap();
    assert!(branches.lines().any(|branch| branch.starts_with(&format!("refs/heads/work/{ticket}/"))),
        "the copy branch exists: {branches}");
    assert_eq!(usable.git.resolve("refs/heads/main").unwrap(), destination,
        "the destination was not recorded on");
}

#[test]
fn a_turn_admitted_on_one_generation_refuses_after_a_reload() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    let (_, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let pinned = ui::tickets::pin_readiness_generation(&mut usable.app);
    assert_ne!(pinned, 0, "the turn starts on a ready generation");
    // The page reloads while the turn is running. Polling must not adopt the new generation.
    ui::tickets::test_reload_page(&mut usable.app);
    usable.app.logic(&usable.ctx);
    usable.frame(vec![], false, |_| {});
    assert_eq!(ui::tickets::test_expected_readiness(&usable.app), pinned,
        "the running turn kept its original admission");
    let before = usable.git.text(&["show-ref"]).unwrap();
    let request = ui::agent_chat::test_in_app_tool_request_with_expected(&mut usable.app, scope, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
            "arguments":{"kind":"ticket","title":"After the reload"}}
    }));
    let refused = settle_bridge_tool(&mut usable.app, &usable.ctx, request, None);
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE",
        "a reloaded turn is a typed readiness refusal: {refused}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the reloaded turn wrote nothing");
}

#[test]
fn the_assistant_panel_keeps_the_human_entry_ready_and_an_explicit_close_ends_it() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    let (_, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let before = ui::tickets::test_readiness_generation(&usable.app);
    assert_ne!(before, 0);
    // Opening the Assistant (its panel is its own) keeps the loaded Tickets page usable.
    ui::agent_chat::toggle(&mut usable.app);
    settle_ready_window(&mut usable);
    assert_eq!(usable.state()["workItemsReady"], true, "the hidden Tickets page stays usable");
    // An explicit close ends it.
    ui::tickets::page_closed(&mut usable.app);
    usable.app.logic(&usable.ctx);
    assert_ne!(usable.state()["workItemsReady"], true, "an explicit close ends readiness");
    // Reopening mints a new admission; it never revives the old one.
    ui::tickets::goal_page_reset(&mut usable.app, true);
    settle_ready_window(&mut usable);
    let after = ui::tickets::test_readiness_generation(&usable.app);
    assert_ne!(after, 0, "the reopened page is ready again");
    assert_ne!(after, before, "a reopen never revives the old admission");
}

#[test]
fn closing_and_reopening_the_page_refuses_the_old_save_admission() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    let binding = bind_window_goal(&mut usable);
    let (_, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let lease = ui::work_items_session::admit(&mut usable.app, &binding).unwrap();
    let old = ui::tickets::test_readiness_generation(&usable.app);
    assert_ne!(old, 0);
    ui::tickets::test_close_page(&mut usable.app);
    ui::tickets::goal_page_reset(&mut usable.app, true);
    settle_ready_window(&mut usable);
    let reopened = ui::tickets::test_readiness_generation(&usable.app);
    assert_ne!(reopened, 0);
    assert_ne!(reopened, old);
    let before = usable.git.resolve("refs/heads/task/goal").unwrap();
    let (req, reply) = ui::control::ControlRequest::trusted_gui(
        "engine.execute", json!({"command":"file.save","params":{}}),
    );
    let active = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    ui::control::test_start_work_save_admitted(&mut usable.app, req.in_chat_turn(active), lease, old);
    let result = reply.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    assert_eq!(result["result"]["status"], "notSaved", "the old continuation is refused: {result}");
    assert_eq!(usable.git.resolve("refs/heads/task/goal").unwrap(), before,
        "the refused continuation recorded nothing");
}

#[test]
fn a_revocation_after_the_disk_save_saves_the_file_but_records_nothing() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    bind_window_goal_on_copy(&mut usable);
    let (_, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let before_bytes = std::fs::read(usable.app.session.path.as_ref().unwrap()).unwrap();
    usable.app.session.execute("solid.sphere", &json!({"diameter": 2})).unwrap();
    let live = ui::tickets::test_readiness_handle(&usable.app);
    ui::save_job::test_after_save_writer_check(move || {
        live.store(0, std::sync::atomic::Ordering::Release);
    });
    let before = usable.git.resolve("refs/heads/task/goal").unwrap();
    let request = ui::agent_chat::test_in_app_tool_request_live(&mut usable.app, scope, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.save","arguments":{}}
    }));
    let result = settle_bridge_tool(&mut usable.app, &usable.ctx, request, Some(true));
    let status = &result["result"]["structuredContent"]["result"]["status"];
    assert_eq!(status, "savedNotRecorded", "the save is saved but not recorded: {result}");
    assert_eq!(usable.git.resolve("refs/heads/task/goal").unwrap(), before,
        "the revoked admission recorded nothing");
    assert_ne!(std::fs::read(&usable.app.session.path.as_ref().unwrap()).unwrap(), before_bytes,
        "the file itself was saved");
    assert!(!usable.app.session.is_dirty(), "the saved session is clean");
}

#[test]
fn panel_readiness_is_revoked_by_a_page_reload() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let create = || json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
        "arguments":{"kind":"ticket","title":"After a reload"}}});
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    usable.frame(vec![], false, |_| {});
    let (_, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let generation = ui::tickets::test_readiness_generation(&usable.app);
    assert_ne!(generation, 0, "the page is ready before the reload");
    // A real reload turns the page generation over; the old generation is no longer ready.
    ui::tickets::test_reload_page(&mut usable.app);
    usable.app.logic(&usable.ctx);
    assert_ne!(usable.state()["workItemsReady"], true, "a reloaded page is not ready in the old generation");
    let before = usable.git.text(&["show-ref"]).unwrap();
    let request = ui::agent_chat::test_in_app_tool_request_at_generation(
        &mut usable.app, scope, generation, create(),
    );
    let refused = settle_bridge_tool(&mut usable.app, &usable.ctx, request, None);
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE",
        "a reloaded page is refused in plain words: {refused}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the reloaded write changed no ref");
}

#[test]
fn a_worker_paused_before_its_first_write_refuses_after_the_page_closes() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    let (_, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let before = usable.git.text(&["show-ref"]).unwrap();
    let request = ui::agent_chat::test_in_app_tool_request_live(&mut usable.app, scope, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
            "arguments":{"kind":"ticket","title":"Paused then closed"}}
    }));
    let root = usable.root.clone();
    let refused = settle_paused_bridge(&mut usable.app, &usable.ctx, request, &root, true, |app| {
        ui::tickets::test_close_page(app);
    });
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE",
        "a closed page refuses the paused write: {refused}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the paused write created nothing");
}

#[test]
fn a_stalled_choice_shows_stopped_and_continues_once() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    let (_, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    // No assistant is ready, so the continuation cannot be queued: say how, never success.
    let context = usable.state()["workItemsContext"].clone();
    assert!(usable.send(json!({"type":"ticket_work_items_continue_goal","context":context,"goal":"goal"})).is_err(),
        "a continuation the queue refused is not reported as success");
    let stalled = usable.inbox(|inbox| inbox["continuationStalled"] == true);
    assert_eq!(stalled["continuationStalled"], true,
        "a choice whose continuation was refused is stalled, not silent");
    assert_eq!(usable.state()["strings"]["workItemsGoalContinueUnavailable"],
        "The assistant is not connected. Open the Assistant, then press Let the assistant continue again.",
        "the stopped goal says exactly how to resume");
    // The same action starts exactly one continuation once the assistant is ready, with the
    // sentence that matches the situation: nothing was chosen here.
    ready_assistant(&mut usable);
    usable.send(json!({"type":"ticket_work_items_continue_goal","context":context,"goal":"goal"})).unwrap();
    assert_eq!(ui::agent_chat::test_handoff_text(&usable.app).as_deref(), Some("Continue the goal."),
        "a bare stop asks to continue the goal, not to accept a review");
    settle_ready_window(&mut usable);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        let prompts: Vec<String> = usable.app.agent_chat.items.iter().filter_map(|item| match item {
            ui::agent_chat::Item::User { text, .. } => Some(text.clone()),
            _ => None,
        }).collect();
        if prompts.iter().any(|text| text == "Continue the goal.") {
            assert_eq!(prompts.len(), 1, "exactly one continuation: {prompts:?}");
            break;
        }
        assert!(std::time::Instant::now() < deadline, "the stalled choice did not continue: {prompts:?}");
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
        std::thread::yield_now();
    }
}

#[test]
fn a_continuation_past_its_deadline_does_not_stall_a_running_or_waiting_turn() {
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    ready_assistant(&mut usable);
    settle_ready_window(&mut usable);
    assert_eq!(ui::agent_chat::test_queue_continuation(&mut usable.app, "Continue the goal."), true);
    ui::agent_chat::test_hold_turn(&mut usable.app);
    ui::agent_chat::test_expire_handoff(&mut usable.app);
    ui::agent_chat::test_poll_goal_handoff(&mut usable.app, &usable.ctx);
    assert_eq!(usable.state()["workItemsInbox"]["continuationStalled"], false,
        "a continuation past its deadline does not report Stopped while the turn runs");
    assert_eq!(ui::agent_chat::test_handoff_pending(&usable.app), Some(true),
        "the continuation keeps waiting for the running turn");
    // Waiting for the person (an unanswered permission card) is also not a stall.
    let flag = ui::agent_chat::test_turn_flag(&usable.app).expect("the held turn");
    flag.store(false, std::sync::atomic::Ordering::Relaxed);
    let _ = ui::agent_chat::test_permission_title(&mut usable.app, "Run this tool?");
    ui::agent_chat::test_poll_goal_handoff(&mut usable.app, &usable.ctx);
    assert_eq!(usable.state()["workItemsInbox"]["continuationStalled"], false,
        "a continuation past its deadline does not report Stopped while the person must answer");
    assert_eq!(ui::agent_chat::test_handoff_pending(&usable.app), Some(true),
        "the continuation keeps waiting for the person");
    // Once no turn runs or waits, the expired continuation still reports Stopped.
    let index = usable.app.agent_chat.items.iter()
        .rposition(|item| matches!(item, ui::agent_chat::Item::Permission { answer: None, .. }))
        .expect("the permission card waits");
    ui::agent_chat::answer_permission(&mut usable.app, index, None);
    ui::agent_chat::test_poll_goal_handoff(&mut usable.app, &usable.ctx);
    assert_eq!(usable.state()["workItemsInbox"]["continuationStalled"], true,
        "with no turn running or waiting, the expired continuation reports Stopped");
    assert_eq!(ui::agent_chat::test_handoff_pending(&usable.app), None, "the expired continuation is cleared");
}

#[test]
fn choices_recorded_while_a_turn_runs_share_one_continuation_that_waits_for_it() {
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    ready_assistant(&mut usable);
    settle_ready_window(&mut usable);
    assert_eq!(ui::agent_chat::test_queue_continuation(&mut usable.app, "Keep the first shape."), true);
    ui::agent_chat::test_hold_turn(&mut usable.app);
    assert_eq!(ui::agent_chat::test_queue_continuation(&mut usable.app, "Keep the second shape."), true);
    assert_eq!(ui::agent_chat::test_handoff_pending(&usable.app), Some(true), "one continuation waits");
    assert_eq!(ui::agent_chat::test_handoff_text(&usable.app).as_deref(),
        Some("Keep the first shape.\nKeep the second shape."), "the one continuation names every recorded choice");
    ui::agent_chat::test_expire_handoff(&mut usable.app);
    ui::agent_chat::test_poll_goal_handoff(&mut usable.app, &usable.ctx);
    assert_eq!(usable.state()["workItemsInbox"]["continuationStalled"], false,
        "the merged continuation waits while the turn is still running");
    assert_eq!(ui::agent_chat::test_handoff_pending(&usable.app), Some(true));
    let flag = ui::agent_chat::test_turn_flag(&usable.app).expect("the held turn");
    flag.store(false, std::sync::atomic::Ordering::Relaxed);
    ui::agent_chat::test_poll_goal_handoff(&mut usable.app, &usable.ctx);
    assert_eq!(usable.state()["workItemsInbox"]["continuationStalled"], true,
        "the merged continuation still stops once no turn runs");
}

#[test]
fn a_shared_review_open_state_expands_the_tickets_page() {
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    settle_ready_window(&mut usable);
    let context = usable.state()["workItemsContext"].clone();
    usable.send(json!({"type":"ticket_work_items_review_open","context":context,"open":true})).unwrap();
    assert_eq!(usable.state()["expanded"], true, "a shared review owns the main area");
    usable.send(json!({"type":"ticket_work_items_review_open","context":context,"open":false})).unwrap();
    assert_eq!(usable.state()["expanded"], false, "closing the review returns the main area");
    // A page closed with a review open must not widen the page it reopens: the shared review
    // state belongs to the page that opened it, not to the window.
    usable.send(json!({"type":"ticket_work_items_review_open","context":context,"open":true})).unwrap();
    assert_eq!(usable.state()["expanded"], true, "a review opened again owns the main area");
    ui::tickets::test_close_page(&mut usable.app);
    ui::tickets::page_reopened(&mut usable.app);
    assert_eq!(usable.state()["expanded"], false,
        "closing Tickets ends the review state instead of leaving the reopened page wide");
}

#[test]
fn the_acceptance_conflict_asks_the_bound_assistant_to_bring_the_changes() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    ready_assistant(&mut usable);
    let (_, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let context = usable.state()["workItemsContext"].clone();
    usable.send(json!({"type":"ticket_work_items_continue_goal","context":context,"goal":"goal","conflict":true})).unwrap();
    settle_ready_window(&mut usable);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        let prompts: Vec<String> = usable.app.agent_chat.items.iter().filter_map(|item| match item {
            ui::agent_chat::Item::User { text, .. } => Some(text.clone()),
            _ => None,
        }).collect();
        if prompts.iter().any(|text| text == "Bring the main design's changes into the goal, then continue.") {
            assert_eq!(prompts.len(), 1, "exactly one continuation: {prompts:?}");
            break;
        }
        assert!(std::time::Instant::now() < deadline, "the acceptance continuation started: {prompts:?}");
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
        std::thread::yield_now();
    }
}

#[test]
fn a_routine_inbox_probe_keeps_the_turn_and_its_tools() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    let (_, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let pinned = ui::tickets::pin_readiness_generation(&mut usable.app);
    assert_ne!(pinned, 0);
    // Several routine probes run during the turn: none may retire its admission.
    for _ in 0..3 {
        ui::tickets::work_items_inbox::test_stalled_inbox_read(&mut usable.app);
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
    }
    assert_eq!(usable.state()["workItemsReady"], true, "a routine probe keeps readiness");
    let before = usable.git.text(&["show-ref"]).unwrap();
    let request = ui::agent_chat::test_in_app_tool_request_with_expected(&mut usable.app, scope, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
            "arguments":{"kind":"ticket","title":"After routine probes"}}
    }));
    let admitted = settle_bridge_tool(&mut usable.app, &usable.ctx, request, Some(true));
    assert_ne!(admitted["result"]["isError"], true, "the turn kept its tools: {admitted}");
    assert_ne!(usable.git.text(&["show-ref"]).unwrap(), before, "the turn's write recorded");
}

#[test]
fn a_call_queued_before_a_reload_is_refused_after_approval() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    let (_, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let before = usable.git.text(&["show-ref"]).unwrap();
    let request = ui::agent_chat::test_in_app_tool_request_live(&mut usable.app, scope, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
            "arguments":{"kind":"ticket","title":"Queued before the reload"}}
    }));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let id = loop {
        if let Some(id) = ui::agent_chat::test_pump_in_app_tools(&mut usable.app) {
            break id;
        }
        usable.app.logic(&usable.ctx);
        assert!(std::time::Instant::now() < deadline, "the bridge never asked for approval");
        std::thread::yield_now();
    };
    // The page reloads to a new ready generation while the call waits for its approval.
    ui::tickets::test_bump_page_activation(&mut usable.app);
    usable.app.logic(&usable.ctx);
    assert_eq!(usable.state()["workItemsReady"], true, "the new generation is ready");
    ui::agent_chat::approve(&mut usable.app, id, true);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    let refused = loop {
        usable.app.logic(&usable.ctx);
        if let Ok(result) = request.try_recv() {
            break result;
        }
        assert!(std::time::Instant::now() < deadline, "the queued call never answered");
        std::thread::yield_now();
    };
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE",
        "a queued call keeps its own pin: {refused}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the queued write changed nothing");
}

#[test]
fn an_incomplete_inbox_row_is_not_ready() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    let (_, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    assert_eq!(usable.state()["workItemsReady"], true);
    ui::tickets::work_items_inbox::test_final_probe_timeout(&mut usable.app, &usable.ctx);
    usable.app.logic(&usable.ctx);
    let _ = usable.state();
    assert_ne!(usable.state()["workItemsReady"], true, "an incomplete goal row is not ready");
}

#[test]
fn a_completed_scan_that_cannot_read_an_item_is_not_ready() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    let (_, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    assert_eq!(usable.state()["workItemsReady"], true);
    // A write the window admitted while it was ready waits for the person's approval.
    let request = ui::agent_chat::test_in_app_tool_request_live(&mut usable.app, scope, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
            "arguments":{"kind":"ticket","title":"Unreadable scan"}}
    }));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let held = loop {
        if let Some(id) = ui::agent_chat::test_pump_in_app_tools(&mut usable.app) {
            break id;
        }
        usable.app.logic(&usable.ctx);
        assert!(std::time::Instant::now() < deadline, "the bridge never asked for approval");
        std::thread::yield_now();
    };
    // A task whose definition is gone from its tip: the scan completes, but the item cannot be
    // read, so the bound goal's outcome is unknown.
    let head = usable.git.resolve("HEAD").unwrap();
    usable.git.text(&["update-ref", "refs/heads/task/lost", &head]).unwrap();
    let before = usable.git.text(&["show-ref"]).unwrap();
    let scanned = usable.inbox(|inbox| inbox["goals"][0]["unknown"] == true);
    assert_eq!(scanned["goals"][0]["goal"], "goal");
    assert_ne!(usable.state()["workItemsReady"], true,
        "a completed scan that cannot read an item is not ready");
    ui::agent_chat::approve(&mut usable.app, held, true);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    let refused = loop {
        usable.app.logic(&usable.ctx);
        if let Ok(result) = request.try_recv() {
            break result;
        }
        assert!(std::time::Instant::now() < deadline, "the queued call never answered");
        std::thread::yield_now();
    };
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE",
        "the write is refused with the readiness code: {refused}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the refused write changed nothing");
    // The next completed scan reads everything again, and readiness comes back.
    usable.git.text(&["update-ref", "-d", "refs/heads/task/lost"]).unwrap();
    usable.inbox(|inbox| inbox["goals"][0]["unknown"] == false);
    settle_ready_window(&mut usable);
    assert_eq!(usable.state()["workItemsReady"], true);
    // A scan still running only pauses: the last completed readiness stays.
    ui::tickets::work_items_inbox::test_stalled_inbox_read(&mut usable.app);
    usable.app.logic(&usable.ctx);
    assert_eq!(usable.state()["workItemsReady"], true, "a running scan changes nothing");
}

#[test]
fn an_assistant_save_closed_before_the_disk_write_writes_nothing() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    bind_window_goal_on_copy(&mut usable);
    let (_, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let before_bytes = std::fs::read(usable.app.session.path.as_ref().unwrap()).unwrap();
    let live = ui::tickets::test_readiness_handle(&usable.app);
    ui::save_job::test_before_save(move || {
        live.store(0, std::sync::atomic::Ordering::Release);
    });
    let before = usable.git.resolve("refs/heads/task/goal").unwrap();
    usable.app.session.execute("solid.sphere", &json!({"diameter": 3})).unwrap();
    let request = ui::agent_chat::test_in_app_tool_request_live(&mut usable.app, scope, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.save","arguments":{}}
    }));
    let result = settle_bridge_tool(&mut usable.app, &usable.ctx, request, Some(true));
    assert_eq!(result["result"]["structuredContent"]["result"]["status"], "notSaved", "{result}");
    assert_eq!(std::fs::read(usable.app.session.path.as_ref().unwrap()).unwrap(), before_bytes,
        "a closed page wrote nothing to disk");
    assert_eq!(usable.git.resolve("refs/heads/task/goal").unwrap(), before, "nothing was recorded");
}

#[test]
fn an_assistant_save_cancelled_after_the_disk_write_is_saved_not_recorded() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    bind_window_goal_on_copy(&mut usable);
    let (_, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let before_bytes = std::fs::read(usable.app.session.path.as_ref().unwrap()).unwrap();
    usable.app.session.execute("solid.sphere", &json!({"diameter": 3})).unwrap();
    let request = ui::agent_chat::test_in_app_tool_request_live(&mut usable.app, scope, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.save","arguments":{}}
    }));
    let turn = ui::agent_chat::test_turn_flag(&usable.app).expect("the save has a chat turn");
    ui::save_job::test_after_save_writer_check(move || {
        turn.store(false, std::sync::atomic::Ordering::Release);
    });
    let before = usable.git.resolve("refs/heads/task/goal").unwrap();
    let result = settle_bridge_tool(&mut usable.app, &usable.ctx, request, Some(true));
    assert_eq!(result["result"]["structuredContent"]["result"]["status"], "savedNotRecorded", "{result}");
    assert_ne!(std::fs::read(usable.app.session.path.as_ref().unwrap()).unwrap(), before_bytes,
        "the disk write happened");
    assert_eq!(usable.git.resolve("refs/heads/task/goal").unwrap(), before,
        "the cancelled turn recorded nothing");
}

#[test]
fn closing_and_reopening_the_rail_restores_readiness_in_a_new_generation() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    let (_, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let before = ui::tickets::pin_readiness_generation(&mut usable.app);
    assert_ne!(before, 0);
    ui::tickets::page_closed(&mut usable.app);
    usable.app.logic(&usable.ctx);
    assert_ne!(usable.state()["workItemsReady"], true, "a close ends readiness");
    ui::tickets::page_reopened(&mut usable.app);
    usable.app.logic(&usable.ctx);
    assert_eq!(ui::tickets::take_page_reload(&mut usable.app), true,
        "a reopen asks the host to reload the reused page");
    assert_ne!(usable.state()["workItemsReady"], true,
        "a reopen is not ready before the page's own handshake");
    // The reloaded page reports ready: only now does the new generation become usable.
    ui::tickets::goal_page_reset(&mut usable.app, true);
    settle_ready_window(&mut usable);
    let after = ui::tickets::test_readiness_generation(&usable.app);
    assert_ne!(after, 0, "the page's ready handshake restores readiness");
    assert_ne!(after, before, "a reopen mints a new generation");
    let request = ui::agent_chat::test_in_app_tool_request_with_expected(&mut usable.app, scope, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
            "arguments":{"kind":"ticket","title":"Old turn after reopen"}}
    }));
    let refused = super::work_items_record_tests::settle_bridge_tool(
        &mut usable.app, &usable.ctx, request, None,
    );
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE",
        "the old turn is not revived: {refused}");
}

#[test]
fn the_ticket_card_reopens_tickets_through_the_one_reactivation_path() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    let _ = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    assert_eq!(usable.state()["workItemsReady"], true);
    // An explicit close unloads the page and withdraws admission.
    usable.app.preferences.right_rail_open = String::new();
    ui::tickets::page_closed(&mut usable.app);
    usable.app.logic(&usable.ctx);
    assert_ne!(usable.state()["workItemsReady"], true, "a close ends readiness");
    // The conversation's card of a drafted ticket goes through the same reopen as the rail.
    ui::agent_chat::web::act(&mut usable.app, &usable.ctx, r#"{"type":"ticket_show","id":"T-1"}"#).unwrap();
    assert_eq!(usable.app.preferences.right_rail_open, "tickets");
    assert_eq!(usable.app.tickets.selected.as_deref(), Some("T-1"));
    assert_eq!(ui::tickets::take_page_reload(&mut usable.app), true,
        "the card asks the host to reload the page, as the rail does");
    assert_ne!(usable.state()["workItemsReady"], true,
        "the reopened page is not ready before its own handshake");
    usable.report_page_ready();
    settle_ready_window(&mut usable);
    assert_eq!(usable.state()["workItemsReady"], true, "the reopened page's handshake admits again");
}

#[test]
fn a_late_ready_from_a_closed_tickets_page_is_ignored() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    let _ = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    assert_eq!(usable.state()["workItemsReady"], true);
    usable.app.preferences.right_rail_open = String::new();
    ui::tickets::page_closed(&mut usable.app);
    usable.app.logic(&usable.ctx);
    assert_ne!(usable.state()["workItemsReady"], true, "a close ends readiness");
    // The hidden page finishes its load after the close; no generation was opened for it.
    usable.report_page_ready();
    usable.app.logic(&usable.ctx);
    assert_ne!(usable.state()["workItemsReady"], true, "a closed page's late ready admits nothing");
    // Only a page opened again is admitted, by its own ready handshake.
    ui::tickets::show_page(&mut usable.app);
    assert_eq!(ui::tickets::take_page_reload(&mut usable.app), true);
    usable.report_page_ready();
    settle_ready_window(&mut usable);
    assert_eq!(usable.state()["workItemsReady"], true);
}

#[test]
fn a_stale_page_ready_does_not_make_a_reopened_page_ready() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    let _ = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    assert_eq!(usable.state()["workItemsReady"], true);
    // The page the host is replacing is still alive: its own handshake waits in the inbox when
    // the reopen lands, before the old view is destroyed.
    usable.web.inbox.borrow_mut().push(r#"{"type":"ready","generation":"0"}"#.into());
    // The reopen itself, as the rail does it: `show_page` leaves a page that is showing alone.
    ui::tickets::page_reopened(&mut usable.app);
    usable.app.logic(&usable.ctx);
    usable.web.logic(&mut usable.app, &usable.ctx);
    assert!(usable.web.inbox.borrow().is_empty(), "the old page's queued ready was taken");
    assert_ne!(usable.state()["workItemsReady"], true,
        "a stale page's ready does not make the reopened page ready");
    // The replacement page echoes the generation the host gave its own instance.
    usable.web.receive(&mut usable.app, &usable.ctx, r#"{"type":"ready","generation":"1"}"#);
    settle_ready_window(&mut usable);
    assert_eq!(usable.state()["workItemsReady"], true, "the reopened page's own ready admits");
}

#[test]
fn the_handoff_waits_for_readiness_and_starts_a_successor_in_the_copy() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    ready_assistant(&mut usable);
    // The goal has its destination and agent; the session starts through the handoff itself.
    let existing = bind_window_goal(&mut usable);
    ui::work_items_session::end(&mut usable.app, &existing).unwrap();
    let (_, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    // The handoff is asked for before the new session's inbox has loaded.
    ui::agent_chat::test_start_goal_handoff(&mut usable.app, &usable.ctx, "goal").unwrap();
    assert!(!usable.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })),
        "no first turn starts before readiness");
    settle_ready_window(&mut usable);
    assert_eq!(usable.state()["workItemsReady"], true, "the new session became ready");
    ui::agent_chat::test_poll_goal_handoff(&mut usable.app, &usable.ctx);
    let prompts: Vec<String> = usable.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::User { text, .. } => Some(text.clone()),
        _ => None,
    }).collect();
    assert!(prompts.iter().any(|text| text.contains("contribution copy")),
        "the handoff's first turn started with the goal prompt: {prompts:?}");
    // The assistant creates a ticket and starts its contribution copy.
    let create = ui::agent_chat::test_in_app_tool_request_live(&mut usable.app, scope.clone(), json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
            "arguments":{"kind":"ticket","title":"Handoff copy ticket"}}
    }));
    let created = settle_bridge_tool(&mut usable.app, &usable.ctx, create, Some(true));
    let ticket = created["result"]["structuredContent"]["item"]["id"].as_str().unwrap().to_string();
    let start = ui::agent_chat::test_in_app_tool_request_live(&mut usable.app, scope.clone(), json!({
        "jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"work_item.start_contribution",
            "arguments":{"item":ticket}}
    }));
    let started = settle_bridge_tool(&mut usable.app, &usable.ctx, start, Some(true));
    assert_eq!(started["result"]["isError"], false, "{started}");
    // The assistant's current message ends once it has started the copy; one successor follows.
    ui::agent_chat::test_stop_turn(&mut usable.app);
    settle_ready_window(&mut usable);
    // The copy's save records there.
    usable.app.session.execute("solid.sphere", &json!({"diameter": 2})).unwrap();
    let save = ui::agent_chat::test_in_app_tool_request_live(&mut usable.app, scope, json!({
        "jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"work_item.save","arguments":{}}
    }));
    let saved = settle_bridge_tool(&mut usable.app, &usable.ctx, save, Some(true));
    assert_eq!(saved["result"]["structuredContent"]["result"]["status"], "recorded", "{saved}");
}

#[test]
fn the_inbox_publishes_the_bound_goals_turn_state() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    ready_assistant(&mut usable);
    let existing = bind_window_goal(&mut usable);
    ui::work_items_session::end(&mut usable.app, &existing).unwrap();
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let turn = |usable: &mut Goal| usable.state()["workItemsInbox"]["assistantTurn"].clone();
    // Binding before the first turn starts is still a working turn.
    ui::agent_chat::test_start_goal_handoff(&mut usable.app, &usable.ctx, "goal").unwrap();
    assert_eq!(turn(&mut usable), "running", "a bound goal waiting for its first turn is working");
    // The first turn starts and runs.
    settle_ready_window(&mut usable);
    ui::agent_chat::test_poll_goal_handoff(&mut usable.app, &usable.ctx);
    assert_eq!(turn(&mut usable), "running", "the running first turn is working");
    // The agent asks the person to allow a step: the card waits for the person, not working.
    usable.app.agent_chat.items.push(ui::agent_chat::Item::Permission {
        key: 1, title: "Run a command".into(), tool: "Run a command".into(), options: Vec::new(), answer: None,
    });
    assert_eq!(turn(&mut usable), "waitingForPerson", "an approval prompt waits for the person");
    // Answering it returns the turn to working.
    let index = usable.app.agent_chat.items.len() - 1;
    ui::agent_chat::answer_permission(&mut usable.app, index, None);
    assert_eq!(turn(&mut usable), "running", "an answered prompt returns to working");
    // The turn ends with the goal still bound: the conversation is idle, not working.
    ui::agent_chat::test_stop_turn(&mut usable.app);
    ready_assistant(&mut usable);
    assert_eq!(turn(&mut usable), "idle", "a finished turn with the goal bound is idle");
}

#[test]
fn a_chat_created_before_the_handoff_lists_and_later_uses_the_work_items_tools() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let work_tools = |reply: &Value| -> Vec<String> {
        reply["result"]["tools"].as_array().unwrap().iter().filter_map(|tool| {
            let name = tool["name"].as_str()?;
            name.starts_with("work_item.").then(|| name.to_string())
        }).collect()
    };
    let list = json!({"jsonrpc":"2.0","id":1,"method":"tools/list"});
    let create = |id: u64| json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{
        "name":"work_item.create","arguments":{"kind":"ticket","title":"From the early chat"}}});

    // The person opens the Assistant / New chat before any goal is handed over: the session
    // exists, its MCP tool list is served, and no goal is bound yet.
    let mut early = Goal::new();
    let (_, scope) = SaveBridgeAccount::install_in(&mut early.app, &early.root, "alice");
    assert_ne!(early.state()["workItemsReady"], true, "the window is not ready before the hand-off");
    let listed = ui::agent_chat::test_in_app_tool_request_live(&mut early.app, scope.clone(), list);
    let listed = listed.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(work_tools(&listed).iter().any(|name| name == "work_item.create"),
        "a chat that exists before binding still lists the Work Items tools: {listed}");

    // A call made before binding is the existing plain refusal and records nothing.
    let before = early.git.text(&["show-ref"]).unwrap();
    let refused = ui::agent_chat::test_in_app_tool_request_live(&mut early.app, scope.clone(), create(2));
    let refused = settle_bridge_tool(&mut early.app, &early.ctx, refused, None);
    let structured = &refused["result"]["structuredContent"];
    assert_eq!(structured["errorDetails"]["code"], "WORK_NOT_AVAILABLE", "{refused}");
    assert_eq!(structured["error"], "This Work Items action is not available in this window.");
    assert_eq!(early.git.text(&["show-ref"]).unwrap(), before, "the refused call wrote nothing");

    // The hand-off binds the goal and the window becomes ready; the same chat admits the call.
    bind_window_goal(&mut early);
    settle_ready_window(&mut early);
    assert_eq!(early.state()["workItemsReady"], true);
    let admitted = ui::agent_chat::test_in_app_tool_request_live(&mut early.app, scope, create(3));
    let admitted = settle_bridge_tool(&mut early.app, &early.ctx, admitted, Some(true));
    assert_ne!(admitted["result"]["isError"], true, "{admitted}");
    assert!(admitted["result"]["structuredContent"]["item"]["id"].is_string(), "{admitted}");
    assert_ne!(early.git.text(&["show-ref"]).unwrap(), before, "the admitted call recorded");
}

#[test]
fn a_message_typed_during_the_handoff_wait_stays_in_the_box_and_is_not_sent() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    ready_assistant(&mut usable);
    let existing = bind_window_goal(&mut usable);
    ui::work_items_session::end(&mut usable.app, &existing).unwrap();
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    ui::agent_chat::test_start_goal_handoff(&mut usable.app, &usable.ctx, "goal").unwrap();
    // The person types while the goal opens: the words are refused, unsent, and the host copies
    // nothing into its own box (the page's composer keeps the draft).
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Also rename the bracket".into());
    assert!(!usable.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })),
        "a message typed during the wait is not sent into the old conversation");
    assert!(usable.app.agent_chat.input.trim().is_empty(),
        "the host does not copy the WebView composer's draft into AgentChat.input");
    let notices: Vec<String> = usable.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::Notice { text, .. } => Some(text.words()),
        _ => None,
    }).collect();
    assert!(notices.iter().any(|text| text == "Preparing the goal and Assistant conversation…"),
        "the wait is stated plainly: {notices:?}");
    // The hand-off then starts its first turn on the empty conversation, without the words.
    settle_ready_window(&mut usable);
    ui::agent_chat::test_poll_goal_handoff(&mut usable.app, &usable.ctx);
    let sent: Vec<String> = usable.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::User { text, .. } => Some(text.clone()),
        _ => None,
    }).collect();
    assert_eq!(sent.len(), 1, "only the hand-off's own first turn started: {sent:?}");
    assert!(sent[0].contains("contribution copy"), "the first turn is the goal preset: {sent:?}");
    assert!(!sent.iter().any(|text| text.contains("Also rename the bracket")), "{sent:?}");
}

/// Whether the page is told a goal hand-off is under way, as the WebView's composer reads it.
fn handoff_under_way(fixture: &mut Goal) -> bool {
    let state: Value = serde_json::from_str(&ui::agent_chat::web::state(&mut fixture.app)).unwrap();
    state["handoffUnderWay"] == true
}

/// Pump the owner frames until `ready`, or fail with what the page last said.
fn pump_until(fixture: &mut Goal, ready: impl Fn(&mut Goal) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        fixture.app.logic(&fixture.ctx);
        ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
        if ready(fixture) { return; }
        assert!(Instant::now() < deadline, "the hand-off did not settle: {}", fixture.state());
        std::thread::yield_now();
    }
}

/// The words a hand-off keeps back, and the plain wait it shows instead of sending them. The
/// Page's composer keeps the draft itself; the host only refuses and says why.
fn held_by_the_handoff(fixture: &mut Goal, _words: &str) {
    assert!(handoff_under_way(fixture), "the page is told the hand-off is under way");
    assert!(!fixture.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })),
        "a message typed while the goal hands over is not sent into the conversation it is about to start");
    assert!(fixture.app.agent_chat.input.trim().is_empty(),
        "the host keeps no copy of the page's draft");
    let notices: Vec<String> = fixture.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::Notice { text, .. } => Some(text.words()),
        _ => None,
    }).collect();
    assert!(notices.iter().any(|text| text == "Preparing the goal and Assistant conversation…"),
        "the wait is stated plainly: {notices:?}");
}

#[test]
fn a_message_typed_while_a_goal_definition_records_waits_for_the_hand_off() {
    // The recording that will open the Assistant keeps the person's message until it is done.
    let mut fixture = Goal::bare();
    ready_assistant(&mut fixture);
    let state = fixture.state();
    fixture.send(json!({"type":"ticket_work_items_delegate_goal","context":state["workItemsContext"],"request":"recording",
        "draft":{"description":"Improve the bracket","design":"Box.sc","requirements":["Keep the mounting holes"],"extract":true}}))
        .expect("the native handoff admits a goal");
    ui::agent_chat::send(&mut fixture.app, &fixture.ctx, "Also rename the bracket".into());
    held_by_the_handoff(&mut fixture, "Also rename the bracket");
}

#[test]
fn a_message_typed_while_the_goal_opens_waits_and_the_handoff_still_opens() {
    let mut usable = Goal::bare();
    let receipt = delegate(&mut usable);
    ready_assistant(&mut usable);
    // The person pressed Open Assistant; the open is under way (Verify → Open → Connect).
    let action = auto_open_assistant_action(&mut usable, receipt["item"].as_str().unwrap(), None);
    usable.send(action).unwrap();
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Also rename the bracket".into());
    held_by_the_handoff(&mut usable, "Also rename the bracket");
    // The hand-off still opens on the empty conversation: the held words are no refusal.
    await_preset(&mut usable);
    let sent: Vec<String> = usable.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::User { text, .. } => Some(text.clone()),
        _ => None,
    }).collect();
    assert_eq!(sent.len(), 1, "only the hand-off's own first turn started: {sent:?}");
    assert!(sent[0].contains("contribution copy"), "{sent:?}");
    let refusal = usable.state()["workItemsHandoffNotice"].clone();
    assert!(refusal.is_null() || !refusal.as_str().unwrap().contains("conversation"),
        "the held message did not make the hand-off refuse: {refusal}");
    assert!(usable.app.agent_chat.input.trim().is_empty(),
        "the host keeps no copy of the page's draft after the first turn starts");
    assert!(!handoff_under_way(&mut usable), "the first turn started: the composer sends again");
    // Once the first turn started, the box sends normally again: the message joins the turn's
    // queue (or the conversation) instead of waiting for the hand-off.
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Thanks".into());
    let queued = usable.app.agent_chat.pending.iter().any(|pending| pending.text.contains("Thanks"));
    assert!(queued || usable.app.agent_chat.items.iter().any(|item| matches!(item,
        ui::agent_chat::Item::User { text, .. } if text.contains("Thanks"))),
        "a message after the first turn is sent: {:?}", usable.app.agent_chat.items.len());
}

#[test]
fn a_message_held_by_a_stopped_handoff_sends_once_it_stops() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    ready_assistant(&mut usable);
    let existing = bind_window_goal(&mut usable);
    ui::work_items_session::end(&mut usable.app, &existing).unwrap();
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    ui::agent_chat::test_start_goal_handoff(&mut usable.app, &usable.ctx, "goal").unwrap();
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Also rename the bracket".into());
    held_by_the_handoff(&mut usable, "Also rename the bracket");
    // The wait ends without a turn: the words are free to go as the person's own message.
    ui::agent_chat::test_expire_handoff(&mut usable.app);
    ui::agent_chat::test_poll_goal_handoff(&mut usable.app, &usable.ctx);
    assert_eq!(ui::agent_chat::test_handoff_pending(&usable.app), None, "the hand-off stopped");
    assert!(!handoff_under_way(&mut usable), "a stopped hand-off ends the hold");
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Also rename the bracket".into());
    assert!(usable.app.agent_chat.items.iter().any(|item| matches!(item,
        ui::agent_chat::Item::User { text, .. } if text.contains("Also rename the bracket"))),
        "the words send once the hand-off stops");
}

/// Start a delegated goal definition that will auto-open the Assistant, and stop before its
/// record settles: the hand-off holds the composer from this press on.
fn begin_recording_hold(fixture: &mut Goal) {
    let context = fixture.state()["workItemsContext"].clone();
    fixture.send(json!({"type":"ticket_work_items_delegate_goal","context":context,"request":"hold",
        "draft":{"description":"Improve the bracket","design":"Box.sc","requirements":[],"extract":false}}))
        .expect("the native handoff admits a goal");
    assert!(handoff_under_way(fixture), "the hold starts with the press");
}

fn live_attempt(fixture: &mut Goal) -> String {
    ui::tickets::test_handoff_attempt_id(&fixture.app).expect("a hand-off attempt is running")
}

/// The open the page posts, naming the attempt it belongs to (an auto-open) or a person's.
fn open_assistant_attempt_action(fixture: &mut Goal, id: &str, attempt: Option<&str>, auto: bool) -> Value {
    let mut action = open_assistant_action(fixture, id, None);
    if let Some(attempt) = attempt { action["attempt"] = json!(attempt); }
    if auto { action["autoOpen"] = json!(true); }
    action
}

/// The auto-open the page posts after its own goal's recording receipt.
fn auto_open_assistant_action(fixture: &mut Goal, id: &str, title: Option<&str>) -> Value {
    let attempt = live_attempt(fixture);
    let mut action = open_assistant_action(fixture, id, title);
    action["attempt"] = json!(attempt);
    action["autoOpen"] = json!(true);
    action
}

/// Whether Tickets now offers Open Assistant for the goal: no live conversation is bound.
fn goal_offers_open(fixture: &mut Goal, id: &str) -> bool {
    let inbox = fixture.inbox(|inbox| inbox["goals"].as_array().unwrap().iter().any(|goal| goal["goal"] == id));
    let goal = inbox["goals"].as_array().unwrap().iter().find(|goal| goal["goal"] == id).unwrap();
    // No conversation is bound: Tickets offers Open Assistant for the goal again.
    goal["session"].is_null()
}

fn chat_notices(fixture: &Goal) -> Vec<String> {
    fixture.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::Notice { text, .. } => Some(text.words()),
        _ => None,
    }).collect()
}

fn add_second_design(fixture: &mut Goal) -> PathBuf {
    let other = fixture.root.join("Other.sc");
    std::fs::copy(fixture.root.join("Box.sc"), &other).unwrap();
    let manifest = fixture.root.join(".intcad/project.toml");
    let input = std::fs::read_to_string(&manifest).unwrap();
    assert!(input.contains("designs = [\"Box.sc\"]"));
    std::fs::write(&manifest, input.replace("designs = [\"Box.sc\"]", "designs = [\"Box.sc\", \"Other.sc\"]")).unwrap();
    fixture.git.text(&["add", ".intcad/project.toml", "Other.sc"]).unwrap();
    fixture.git.text(&["commit", "-m", "Add second design"]).unwrap();
    other
}

fn record_second_design_goal(fixture: &mut Goal) -> Value {
    let context = fixture.state()["workItemsContext"].clone();
    fixture.send(json!({"type":"ticket_work_items_delegate_goal","context":context,"request":"delegate",
        "draft":{"description":"Improve the second design","design":"Other.sc","requirements":[],"extract":false}}))
        .expect("the native handoff admits a goal");
    let receipt = settle_delegation(fixture);
    assert_eq!(receipt["status"], "recorded", "{receipt}");
    receipt
}

#[test]
fn the_hand_off_holds_the_composer_from_the_press_to_the_first_turn() {
    let mut fixture = Goal::bare();
    ready_assistant(&mut fixture);
    let context = fixture.state()["workItemsContext"].clone();
    fixture.send(json!({"type":"ticket_work_items_delegate_goal","context":context,"request":"delegate",
        "draft":{"description":"Improve the bracket","design":"Box.sc","requirements":[],"extract":false}}))
        .expect("the native handoff admits a goal");
    assert!(handoff_under_way(&mut fixture), "the hold starts with the press (recording)");
    let receipt = settle_delegation(&mut fixture);
    assert_eq!(receipt["status"], "recorded", "{receipt}");
    assert!(handoff_under_way(&mut fixture), "the hold covers the receipt before the page's auto-open");
    let action = auto_open_assistant_action(&mut fixture, receipt["item"].as_str().unwrap(), None);
    fixture.send(action).unwrap();
    assert!(handoff_under_way(&mut fixture), "the hold covers the open's stages");
    pump_until(&mut fixture, |fixture| ui::agent_chat::test_handoff_pending(&fixture.app).is_some());
    assert!(handoff_under_way(&mut fixture), "the hold covers the first-turn wait");
    await_preset(&mut fixture);
    assert!(!handoff_under_way(&mut fixture), "the first turn started: the hold ends");
}

#[test]
fn the_hand_off_hold_ends_when_the_open_is_refused() {
    let mut fixture = Goal::bare();
    ready_assistant(&mut fixture);
    let receipt = delegate(&mut fixture);
    assert!(handoff_under_way(&mut fixture), "the recorded goal still holds before its open");
    let _other = ui::work_items_session::bind(&mut fixture.app, "other").unwrap();
    // A typed draft makes the active conversation non-replaceable, so the open is refused.
    fixture.app.agent_chat.input = "An unsent draft".into();
    let action = auto_open_assistant_action(&mut fixture, receipt["item"].as_str().unwrap(), None);
    assert!(fixture.send(action).is_err(), "a bound conversation refuses the open");
    assert!(!handoff_under_way(&mut fixture), "a refusal ends the hold");
}

#[test]
fn the_hand_off_hold_ends_on_stop_or_new_chat() {
    let mut stopped = Goal::bare();
    begin_recording_hold(&mut stopped);
    ui::agent_chat::cancel(&mut stopped.app);
    assert!(!handoff_under_way(&mut stopped), "Stop ends the hold");

    let mut cleared = Goal::bare();
    begin_recording_hold(&mut cleared);
    ui::agent_chat::new_chat(&mut cleared.app);
    assert!(!handoff_under_way(&mut cleared), "New chat ends the hold");
}

#[test]
fn the_hand_off_hold_ends_when_the_account_changes() {
    let mut fixture = Goal::bare();
    begin_recording_hold(&mut fixture);
    fixture.app.account = ui::account::State::with_port(Box::new(
        Account::lifecycle("bob", ui::account::LifecycleEvent::SignedOut)));
    fixture.app.drain_account_lifecycle();
    assert!(!handoff_under_way(&mut fixture), "a sign-out ends the hold");
}

#[test]
fn the_hand_off_hold_ends_when_the_assistant_asks_for_a_sign_in() {
    let mut fixture = Goal::bare();
    let receipt = delegate(&mut fixture);
    ready_assistant(&mut fixture);
    let action = auto_open_assistant_action(&mut fixture, receipt["item"].as_str().unwrap(), None);
    fixture.send(action).unwrap();
    assert!(handoff_under_way(&mut fixture), "the open holds before the sign-in is asked for");
    ui::agent_chat::test_set_chat_state(&mut fixture.app, ui::agent_chat::State::NeedsAuth);
    pump_until(&mut fixture, |fixture| !handoff_under_way(fixture));
}

#[test]
fn the_hand_off_hold_ends_when_the_assistant_cannot_take_it() {
    let mut fixture = Goal::bare();
    let receipt = delegate(&mut fixture);
    ready_assistant(&mut fixture);
    let action = auto_open_assistant_action(&mut fixture, receipt["item"].as_str().unwrap(), None);
    fixture.send(action).unwrap();
    assert!(handoff_under_way(&mut fixture), "the open holds before the session is seen busy");
    ui::agent_chat::test_set_chat_state(&mut fixture.app, ui::agent_chat::State::Busy);
    pump_until(&mut fixture, |fixture| !handoff_under_way(fixture));
}

#[test]
fn the_hand_off_hold_is_bounded_by_time() {
    let mut fixture = Goal::bare();
    begin_recording_hold(&mut fixture);
    ui::agent_chat::test_expire_handoff_hold(&mut fixture.app);
    fixture.app.logic(&fixture.ctx);
    assert!(!handoff_under_way(&mut fixture), "the hard bound ends the hold");
    let notices: Vec<String> = fixture.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::Notice { text, .. } => Some(text.words()),
        _ => None,
    }).collect();
    assert!(notices.iter().any(|text| text == "The goal could not be opened for the assistant. Retry from Tickets."),
        "the bound ends with the existing plain notice: {notices:?}");
}


#[test]
fn a_handoff_that_opens_another_tab_holds_the_target_composer() {
    let mut fixture = Goal::bare();
    let other = add_second_design(&mut fixture);
    // The target tab already exists with its own chat: open it once, give it a session, then
    // come back to Box so the hand-off opens it as another tab, as a person's second design is.
    let mut target = Session::default();
    target.path = Some(other.to_string_lossy().into_owned());
    target.mark_saved();
    ui::documents::open_tab(&mut fixture.app, target).unwrap();
    // A session without the Work Items tools keeps waiting for them: the target tab's composer
    // holds in the open's own stages rather than already running the first turn.
    ready_assistant_offering(&mut fixture, Some(false));
    ui::documents::switch(&mut fixture.app, 0);
    assert_eq!(fixture.app.session.path.as_deref(), fixture.root.join("Box.sc").to_str());
    let receipt = record_second_design_goal(&mut fixture);
    let id = receipt["item"].as_str().unwrap();
    let attempt = live_attempt(&mut fixture);
    let action = open_assistant_attempt_action(&mut fixture, id, Some(&attempt), true);
    fixture.send(action).unwrap();
    pump_until(&mut fixture, |fixture| fixture.app.session.path.as_deref() == other.to_str());
    assert_ne!(fixture.app.session.path.as_deref(), Some(fixture.root.join("Box.sc").to_str().unwrap()),
        "the hand-off opened the goal's design in its own tab");
    assert!(handoff_under_way(&mut fixture), "the target tab's composer is told to hold");
    ui::agent_chat::send(&mut fixture.app, &fixture.ctx, "Thanks".into());
    assert!(!fixture.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })),
        "a message typed in the target tab is not sent into the conversation the hand-off starts");
    assert!(fixture.app.agent_chat.input.trim().is_empty(), "the host keeps no copy of the page's draft");
    // The assistant can take Work Items from here: the first turn starts in the target tab.
    ready_assistant(&mut fixture);
    await_preset(&mut fixture);
    let sent: Vec<String> = fixture.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::User { text, .. } => Some(text.clone()),
        _ => None,
    }).collect();
    assert_eq!(sent.len(), 1, "only the hand-off's own first turn started in the target tab: {sent:?}");
    assert!(sent[0].contains("contribution copy"), "{sent:?}");
    assert!(!handoff_under_way(&mut fixture), "the first turn started: every composer sends again");
}

#[test]
fn stop_during_recording_ignores_the_late_receipt() {
    let mut fixture = Goal::bare();
    begin_recording_hold(&mut fixture);
    ui::agent_chat::cancel(&mut fixture.app);
    assert!(!handoff_under_way(&mut fixture), "Stop ends the attempt");
    assert_eq!(ui::tickets::test_handoff_attempt_id(&fixture.app), None);
    fixture.app.logic(&fixture.ctx);
    ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
    let receipt = fixture.state()["workItems"]["definitionReceipt"].clone();
    assert!(receipt.is_null() || receipt["request"] != "hold",
        "a receipt that arrives after Stop is not applied: {receipt}");
}

#[test]
fn stop_during_opening_starts_nothing_later() {
    let mut fixture = Goal::bare();
    ready_assistant(&mut fixture);
    let receipt = delegate(&mut fixture);
    let id = receipt["item"].as_str().unwrap().to_owned();
    let attempt = live_attempt(&mut fixture);
    let action = open_assistant_attempt_action(&mut fixture, &id, Some(&attempt), true);
    fixture.send(action).unwrap();
    ui::agent_chat::cancel(&mut fixture.app);
    pump_until(&mut fixture, |fixture| !handoff_under_way(fixture));
    assert_eq!(ui::agent_chat::test_handoff_pending(&fixture.app), None, "no first turn waits");
    assert!(!fixture.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })),
        "nothing was sent after Stop");
    assert!(goal_offers_open(&mut fixture, &id), "the goal is released and offered again");
    // The ended attempt's late open completion and auto-open do nothing.
    let late = open_assistant_attempt_action(&mut fixture, &id, Some(&attempt), true);
    fixture.send(late).expect("a late auto-open of an ended attempt is ignored");
    pump_until(&mut fixture, |fixture| ui::agent_chat::test_handoff_pending(&fixture.app).is_none());
    assert!(!fixture.app.agent_chat.open, "nothing re-opened the Assistant");
    assert!(!fixture.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })));
}

#[test]
fn new_chat_during_recording_and_opening_starts_nothing_later() {
    let mut recording = Goal::bare();
    begin_recording_hold(&mut recording);
    ui::agent_chat::new_chat(&mut recording.app);
    assert!(!handoff_under_way(&mut recording), "New chat ends a recording attempt");

    let mut opening = Goal::bare();
    ready_assistant(&mut opening);
    let receipt = delegate(&mut opening);
    let id = receipt["item"].as_str().unwrap().to_owned();
    let attempt = live_attempt(&mut opening);
    let action = open_assistant_attempt_action(&mut opening, &id, Some(&attempt), true);
    opening.send(action).unwrap();
    ui::agent_chat::new_chat(&mut opening.app);
    pump_until(&mut opening, |fixture| !handoff_under_way(fixture));
    assert_eq!(ui::agent_chat::test_handoff_pending(&opening.app), None);
    assert!(!opening.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })));
    assert!(goal_offers_open(&mut opening, &id));
}

#[test]
fn a_missing_or_unreadable_design_ends_with_the_plain_notice() {
    for unreadable in [false, true] {
        let mut fixture = Goal::bare();
        let other = add_second_design(&mut fixture);
        ready_assistant(&mut fixture);
        let receipt = record_second_design_goal(&mut fixture);
        let id = receipt["item"].as_str().unwrap().to_owned();
        if unreadable {
            std::fs::write(&other, b"not a design").unwrap();
        } else {
            std::fs::remove_file(&other).unwrap();
        }
        let attempt = live_attempt(&mut fixture);
        let action = open_assistant_attempt_action(&mut fixture, &id, Some(&attempt), true);
        fixture.send(action).unwrap();
        pump_until(&mut fixture, |fixture| !handoff_under_way(fixture));
        assert!(chat_notices(&fixture).iter().any(|text| text == "The goal could not be opened for the assistant. Retry from Tickets."),
            "the failure is stated plainly: {:?}", chat_notices(&fixture));
        assert!(goal_offers_open(&mut fixture, &id), "the goal is released");
        assert_eq!(ui::agent_chat::test_handoff_pending(&fixture.app), None);
    }
}

#[test]
fn a_manual_open_press_during_the_first_turn_wait_is_busy_and_the_hand_off_starts() {
    let mut fixture = Goal::bare();
    ready_assistant(&mut fixture);
    let receipt = delegate(&mut fixture);
    let id = receipt["item"].as_str().unwrap().to_owned();
    let attempt = live_attempt(&mut fixture);
    let action = auto_open_assistant_action(&mut fixture, &id, None);
    fixture.send(action).unwrap();
    pump_until(&mut fixture, |fixture| ui::agent_chat::test_handoff_pending(&fixture.app).is_some());
    assert!(handoff_under_way(&mut fixture));
    let press = open_assistant_action(&mut fixture, &id, None);
    let refusal = fixture.send(press).unwrap_err();
    assert!(refusal.contains("Another change is in progress"), "the press is refused busy: {refusal}");
    assert_eq!(live_attempt(&mut fixture), attempt, "the waiting hand-off is not replaced");
    await_preset(&mut fixture);
    let sent: Vec<String> = fixture.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::User { text, .. } => Some(text.clone()),
        _ => None,
    }).collect();
    assert_eq!(sent.len(), 1, "the first hand-off still starts: {sent:?}");
    assert!(sent[0].contains("contribution copy"), "{sent:?}");
}

#[test]
fn a_late_auto_open_without_or_with_an_ended_id_starts_nothing() {
    let mut fixture = Goal::bare();
    ready_assistant(&mut fixture);
    let receipt = delegate(&mut fixture);
    let id = receipt["item"].as_str().unwrap().to_owned();
    let attempt = live_attempt(&mut fixture);
    ui::tickets::test_expire_handoff_attempt(&mut fixture.app);
    ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
    assert!(!handoff_under_way(&mut fixture));
    // What the page sends if its auto-open arrives after the attempt ended: no id.
    let mut no_id = open_assistant_action(&mut fixture, &id, None);
    no_id["autoOpen"] = json!(true);
    fixture.send(no_id).expect("a late auto-open without an id is ignored");
    let ended = open_assistant_attempt_action(&mut fixture, &id, Some(&attempt), true);
    fixture.send(ended).expect("a late auto-open with an ended id is ignored");
    fixture.app.logic(&fixture.ctx);
    ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
    assert!(!fixture.app.agent_chat.open, "nothing opened the Assistant");
    assert_eq!(ui::agent_chat::test_handoff_pending(&fixture.app), None, "nothing started a turn");
    assert_eq!(ui::tickets::test_handoff_attempt_id(&fixture.app), None, "no attempt was started");
    // A person's press still starts a fresh attempt.
    let fresh = open_assistant_action(&mut fixture, &id, None);
    fixture.send(fresh).unwrap();
    assert!(handoff_under_way(&mut fixture));
}

#[test]
fn ending_during_recording_still_records_the_goal_and_leaves_no_preparing() {
    for ending in ["stop", "new chat", "deadline"] {
        let mut fixture = Goal::bare();
        let context = fixture.state()["workItemsContext"].clone();
        fixture.send(json!({"type":"ticket_work_items_delegate_goal","context":context,"request":"hold",
            "draft":{"description":"Improve the bracket","design":"Box.sc","requirements":[],"extract":false}}))
            .expect("the native handoff admits a goal");
        assert!(handoff_under_way(&mut fixture));
        match ending {
            "stop" => ui::agent_chat::cancel(&mut fixture.app),
            "new chat" => ui::agent_chat::new_chat(&mut fixture.app),
            _ => {
                ui::tickets::test_expire_handoff_attempt(&mut fixture.app);
                ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
            }
        }
        assert!(!handoff_under_way(&mut fixture), "{ending} ends the attempt");
        pump_until(&mut fixture, |fixture| fixture.state()["workItems"]["definitionReceipt"]["request"] == "hold");
        let state = fixture.state();
        assert_eq!(state["workItems"]["definitionReceipt"]["status"], "recorded",
            "{ending}: the write still records the goal: {}", state["workItems"]);
        assert!(state["workItemsDelegatedDefinitionPending"].is_null(),
            "{ending}: Tickets is not left in Preparing: {state}");
        assert!(!fixture.app.agent_chat.open, "{ending}: nothing auto-opened");
        assert!(!fixture.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })));
        let id = state["workItems"]["definitionReceipt"]["item"].as_str().unwrap().to_owned();
        assert!(goal_offers_open(&mut fixture, &id), "{ending}: the recorded goal offers Open Assistant");
    }
}

#[test]
fn ending_during_the_design_load_does_not_open_it_for_the_hand_off() {
    for ending in ["stop", "new chat", "deadline"] {
        let mut fixture = Goal::bare();
        let other = add_second_design(&mut fixture);
        ready_assistant(&mut fixture);
        let receipt = record_second_design_goal(&mut fixture);
        let id = receipt["item"].as_str().unwrap().to_owned();
        let attempt = live_attempt(&mut fixture);
        let (started, release) = ui::tickets::test_hold_next_file_load(&mut fixture.app);
        let action = open_assistant_attempt_action(&mut fixture, &id, Some(&attempt), true);
        fixture.send(action).unwrap();
        let until = Instant::now() + Duration::from_secs(15);
        while started.try_recv().is_err() {
            fixture.app.logic(&fixture.ctx);
            ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
            ui::tickets::tick(&mut fixture.app);
            assert!(Instant::now() < until, "the hand-off's design load started");
            std::thread::yield_now();
        }
        match ending {
            "stop" => ui::agent_chat::cancel(&mut fixture.app),
            "new chat" => ui::agent_chat::new_chat(&mut fixture.app),
            _ => {
                ui::tickets::test_expire_handoff_attempt(&mut fixture.app);
                ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
            }
        }
        release.send(()).unwrap();
        pump_until(&mut fixture, |fixture| fixture.app.file_load.idle());
        fixture.app.logic(&fixture.ctx);
        assert_eq!(fixture.app.session.path.as_deref(), fixture.root.join("Box.sc").to_str(),
            "{ending}: the ended hand-off's design was not opened");
        assert!(!fixture.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })));
        assert_eq!(ui::agent_chat::test_handoff_pending(&fixture.app), None, "{ending}: nothing started");
        let _ = other;
    }
}

#[test]
fn a_second_open_press_during_the_open_is_busy_and_the_first_hand_off_continues() {
    let mut fixture = Goal::bare();
    ready_assistant(&mut fixture);
    let receipt = delegate(&mut fixture);
    let id = receipt["item"].as_str().unwrap().to_owned();
    let attempt = live_attempt(&mut fixture);
    let first = open_assistant_attempt_action(&mut fixture, &id, Some(&attempt), true);
    fixture.send(first).unwrap();
    assert!(handoff_under_way(&mut fixture), "the first press starts the one attempt");
    // The page can be pressed again while the open runs; it carries no attempt this time.
    let mut second = open_assistant_action(&mut fixture, &id, None);
    second.as_object_mut().unwrap().remove("attempt");
    let refusal = fixture.send(second).unwrap_err();
    assert!(refusal.contains("Another change is in progress"), "the second press is refused busy: {refusal}");
    assert_eq!(live_attempt(&mut fixture), attempt, "the running attempt is not replaced");
    assert!(handoff_under_way(&mut fixture), "the first hand-off keeps holding");
    await_preset(&mut fixture);
    let sent: Vec<String> = fixture.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::User { text, .. } => Some(text.clone()),
        _ => None,
    }).collect();
    assert_eq!(sent.len(), 1, "the first hand-off reached its first turn: {sent:?}");
    assert!(sent[0].contains("contribution copy"), "{sent:?}");
    assert!(!handoff_under_way(&mut fixture), "the first turn started: the hold ends");
}

#[test]
fn the_attempt_bound_is_fixed_at_the_press_and_a_late_open_starts_nothing() {
    let mut fixture = Goal::bare();
    ready_assistant(&mut fixture);
    let receipt = delegate(&mut fixture);
    let id = receipt["item"].as_str().unwrap().to_owned();
    let attempt = live_attempt(&mut fixture);
    ui::tickets::test_expire_handoff_attempt(&mut fixture.app);
    ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
    assert!(!handoff_under_way(&mut fixture), "the fixed bound ends the attempt");
    assert_eq!(ui::tickets::test_handoff_attempt_id(&fixture.app), None);
    assert!(chat_notices(&fixture).iter().any(|text| text == "The goal could not be opened for the assistant. Retry from Tickets."),
        "the bound ends with the plain notice: {:?}", chat_notices(&fixture));
    let late = open_assistant_attempt_action(&mut fixture, &id, Some(&attempt), true);
    fixture.send(late).expect("a late auto-open after the bound is ignored");
    pump_until(&mut fixture, |fixture| !handoff_under_way(fixture));
    assert_eq!(ui::agent_chat::test_handoff_pending(&fixture.app), None, "no first turn starts after the bound");
    assert!(!fixture.app.agent_chat.open);
    // A person's Open Assistant after the ending starts a fresh attempt, not the ended one.
    let fresh = open_assistant_action(&mut fixture, &id, None);
    fixture.send(fresh).unwrap();
    assert!(handoff_under_way(&mut fixture));
    assert_ne!(live_attempt(&mut fixture), attempt, "the person's open is a new attempt");
}

#[test]
fn the_handoff_stops_plainly_before_replacing_a_conversation_that_gained_a_message() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    // An old session without the Work Items tools has to be replaced for the hand-off.
    ready_assistant_offering(&mut usable, Some(false));
    let existing = bind_window_goal(&mut usable);
    ui::work_items_session::end(&mut usable.app, &existing).unwrap();
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    ui::agent_chat::test_start_goal_handoff(&mut usable.app, &usable.ctx, "goal").unwrap();
    // A message that did reach that conversation is visible; replacing it would lose it.
    usable.app.agent_chat.items.push(ui::agent_chat::Item::User {
        text: "A message the old conversation already shows".into(),
        image: false,
        pictures: Vec::new(),
        context: Default::default(),
        files: Vec::new(),
    });
    settle_ready_window(&mut usable);
    assert_eq!(ui::agent_chat::test_handoff_pending(&usable.app), None, "the hand-off stopped");
    assert_eq!(ui::work_items_session::test_active_binding(&usable.app), None,
        "the stopped hand-off released its goal binding");
    let notices: Vec<String> = usable.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::Notice { text, .. } => Some(text.words()),
        _ => None,
    }).collect();
    assert!(notices.iter().any(|text| text == "The goal could not be opened for the assistant. Retry from Tickets."),
        "the stop is the plain notice: {notices:?}");
}

#[test]
fn signing_out_while_the_handoff_replaces_its_session_releases_the_goal() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    ready_assistant_offering(&mut usable, Some(false));
    let existing = bind_window_goal(&mut usable);
    ui::work_items_session::end(&mut usable.app, &existing).unwrap();
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    ui::agent_chat::test_start_goal_handoff(&mut usable.app, &usable.ctx, "goal").unwrap();
    settle_ready_window(&mut usable);
    assert_eq!(usable.app.agent_chat.state(), ui::agent_chat::State::Starting,
        "the replacement session is opening when the person signs out");
    assert!(ui::agent_chat::test_handoff_waiting(&usable.app));
    // An explicit sign-out ends the account's session and clears the waiting hand-off.
    usable.app.account = ui::account::State::with_port(Box::new(Account::lifecycle("", ui::account::LifecycleEvent::SignedOut)));
    usable.app.drain_account_lifecycle();
    assert_eq!(ui::agent_chat::test_handoff_pending(&usable.app), None, "the hand-off was cleared");
    assert_eq!(ui::work_items_session::test_active_binding(&usable.app), None,
        "signing out released the goal binding through the same release the timeout uses");
    // After signing in again, Tickets offers Open Assistant for that goal once more.
    usable.app.account = ui::account::State::with_port(Box::new(Account::signed_in("alice")));
    let (_billing_again, _scope_again) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    ui::agent_chat::test_start_goal_handoff(&mut usable.app, &usable.ctx, "goal")
        .expect("Tickets offers Open Assistant again after sign-in");
}

#[test]
fn the_handoff_starts_its_first_turn_after_eight_seconds_but_before_sixty() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    ready_assistant(&mut usable);
    let existing = bind_window_goal(&mut usable);
    ui::work_items_session::end(&mut usable.app, &existing).unwrap();
    let (_, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    ui::agent_chat::test_start_goal_handoff(&mut usable.app, &usable.ctx, "goal").unwrap();
    // Eight seconds pass with the goal still not open: the old bound had expired already, but
    // the hand-off must keep waiting for its first turn.
    ui::agent_chat::test_handoff_elapse(&mut usable.app, 8_000);
    ui::agent_chat::test_poll_goal_handoff(&mut usable.app, &usable.ctx);
    assert!(!usable.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })),
        "no first turn starts before readiness");
    assert!(ui::agent_chat::test_handoff_waiting(&usable.app), "the hand-off is still waiting after eight seconds");
    settle_ready_window(&mut usable);
    ui::agent_chat::test_poll_goal_handoff(&mut usable.app, &usable.ctx);
    let prompts: Vec<String> = usable.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::User { text, .. } => Some(text.clone()),
        _ => None,
    }).collect();
    assert!(prompts.iter().any(|text| text.contains("contribution copy")),
        "the handoff's first turn started once readiness arrived: {prompts:?}");
}


#[test]
fn a_page_close_revokes_before_the_next_frame() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    let (_, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let before = usable.git.text(&["show-ref"]).unwrap();
    let request = ui::agent_chat::test_in_app_tool_request_live(&mut usable.app, scope, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
            "arguments":{"kind":"ticket","title":"Closed before the next frame"}}
    }));
    let root = usable.root.clone();
    // The close happens without a logic frame before the held worker continues: the token must
    // already be withdrawn.
    let refused = settle_paused_bridge(&mut usable.app, &usable.ctx, request, &root, false, |app| {
        ui::tickets::test_close_page(app);
    });
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE",
        "an explicit close revokes at once: {refused}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the closed page wrote nothing");
}

#[test]
fn a_worker_paused_before_its_first_write_refuses_after_the_turn_is_cancelled() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    let (_, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let before = usable.git.text(&["show-ref"]).unwrap();
    let request = ui::agent_chat::test_in_app_tool_request_live(&mut usable.app, scope, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
            "arguments":{"kind":"ticket","title":"Paused then stopped"}}
    }));
    let root = usable.root.clone();
    let refused = settle_paused_bridge(&mut usable.app, &usable.ctx, request, &root, true, |app| {
        // The message is stopped while its admitted worker is held before its first write.
        ui::agent_chat::test_stop_turn(app);
    });
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE",
        "a stopped turn refuses the paused write: {refused}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the paused write created nothing");
}

#[test]
fn the_assistant_saves_only_on_the_goals_own_copy() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let save = || json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.save","arguments":{}}});
    // On the destination the save is refused in plain words and nothing is recorded there.
    let mut destination = Goal::new();
    bind_window_goal_at(&mut destination, false);
    let (_, scope) = SaveBridgeAccount::install_in(&mut destination.app, &destination.root, "alice");
    settle_ready_window(&mut destination);
    let before = destination.git.text(&["show-ref"]).unwrap();
    let request = ui::agent_chat::test_in_app_tool_request_live(&mut destination.app, scope, save());
    let refused = settle_bridge_tool(&mut destination.app, &destination.ctx, request, Some(true));
    let structured = &refused["result"]["structuredContent"];
    let message = structured["errorDetails"]["message"].as_str()
        .or_else(|| structured["error"].as_str())
        .or_else(|| structured["result"]["message"].as_str())
        .unwrap_or_default();
    assert!(message.contains("goal's own copy"), "the refusal says where to work: {refused}");
    assert_eq!(destination.git.text(&["show-ref"]).unwrap(), before, "nothing is recorded on the destination");

    // On the goal's own copy the same save records.
    let mut copy = Goal::new();
    bind_window_goal_on_copy(&mut copy);
    let (_, scope) = SaveBridgeAccount::install_in(&mut copy.app, &copy.root, "alice");
    settle_ready_window(&mut copy);
    let before = copy.git.resolve("refs/heads/task/goal").unwrap();
    let request = ui::agent_chat::test_in_app_tool_request_live(&mut copy.app, scope, save());
    let saved = settle_bridge_tool(&mut copy.app, &copy.ctx, request, Some(true));
    assert_eq!(saved["result"]["structuredContent"]["result"]["status"], "recorded", "{saved}");
    assert_ne!(copy.git.resolve("refs/heads/task/goal").unwrap(), before, "the goal copy recorded the save");
}

#[test]
fn an_assistant_delivery_that_lost_its_answer_after_publication_is_never_no_effect() {
    let mut fixture = Goal::new();
    bind_window_goal(&mut fixture);
    let mut changed = Session::default();
    changed.execute("solid.box", &json!({"length": 1, "width": 3, "height": 4})).unwrap();
    let delivered = solidcraft_engine::io::write_design(&changed.doc);
    let tree = fixture.git.tree_from(Some(&fixture.tip), &[("Box.sc".into(), Some(delivered))]).unwrap();
    let source = fixture.git.commit_object(&tree, &[fixture.tip.clone()], "Passing design change").unwrap();
    fixture.git.text(&["update-ref", GOAL_REF, &source]).unwrap();
    let run = ui::agent_chat::test_run_work_command;
    let review = run(&mut fixture.app, &fixture.ctx, "work_item.integrate", json!({"item":"goal"}));
    assert_eq!(review["ok"], true, "{review}");
    let closed = run(&mut fixture.app, &fixture.ctx, "work_item.close_goal", json!({}));
    assert_eq!(closed["ok"], true, "{closed}");
    intcad_project::work_items::set_test_after_delivery_ref(&fixture.root);
    let result = run(&mut fixture.app, &fixture.ctx, "work_item.deliver_goal", json!({}));
    // The publication happened and its exact receipt is present: read it back as recorded.
    assert_eq!(result["ok"], true, "a published delivery with its receipt reads recorded: {result}");
}

#[test]
fn window_work_end_to_end_replayed_comment_request() {
    let mut journey = WindowJourney::new(Goal::new());
    let args = json!({"id":"goal","text":"One note","action":"same-request"});
    let first = journey.write("comment", args.clone());
    assert_eq!(first["ok"], true, "{first}");
    let after = journey.fixture.git.resolve(GOAL_REF).unwrap();
    let replay = journey.write("comment", args);
    assert_eq!(replay["ok"], true, "{replay}");
    assert_eq!(journey.fixture.git.resolve(GOAL_REF).unwrap(), after);
}

#[test]
fn window_work_phase_goal_inherits_the_enclosing_goals_destination() {
    use intcad_project::work_items::{Actor, WorkItems, kinds};
    let mut fixture = Goal::with_branches(&["release"]);
    let target = "refs/heads/release";
    let store = WorkItems::open(&fixture.root).unwrap();
    store.set_delivery_target(&Actor::human("alice").unwrap(), "goal", &fixture.tip, target).unwrap();
    ui::tickets::set_host_agent(&mut fixture.app, Some("fixture-agent"));
    ui::work_items_session::bind(&mut fixture.app, "goal").unwrap();
    let run = ui::agent_chat::test_run_work_command;
    let refused = run(&mut fixture.app, &fixture.ctx, "work_item.create", json!({
        "kind":"goal", "title":"Untrusted target", "goal":{"deliveryTarget":"refs/heads/main"}
    }));
    assert_eq!(refused["ok"], false, "{refused}");
    let result = run(&mut fixture.app, &fixture.ctx, "work_item.create", json!({"kind":"goal","title":"A phase goal"}));
    assert_eq!(result["ok"], true, "{result}");
    let id = result["item"]["id"].as_str().unwrap();
    let task = WorkItems::task_ref_for(id);
    let child = store.load_at(id, &task).unwrap();
    assert!(child.links.iter().any(|link| link.rel == "parent" && link.id == "goal"));
    assert_eq!(kinds::goal(&format::item_bytes(&child).unwrap()).unwrap().delivery_target.as_deref(), Some(target));
    assert_eq!(fixture.git.parents(&task).unwrap(), [fixture.git.resolve(target).unwrap()]);
}

#[test]
fn window_work_pending_phase_refuses_the_redirected_destination() {
    use intcad_project::work_items::{Actor, WorkItems};
    let mut fixture = Goal::with_branches(&["release"]);
    bind_window_goal(&mut fixture);
    fixture.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::Ask;
    let reply = ui::agent_chat::test_pump_work_command(
        &mut fixture.app, "work_item.create", json!({"kind":"goal","title":"An approved phase"}),
    );
    assert!(matches!(reply.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)));
    let store = WorkItems::open(&fixture.root).unwrap();
    store.set_delivery_target(&Actor::human("alice").unwrap(), "goal", &fixture.tip, "refs/heads/release").unwrap();
    let refs = fixture.git.text(&["show-ref"]).unwrap();
    ui::agent_chat::approve(&mut fixture.app, 1, true);
    let result = settle_work_reply(&mut fixture, reply);
    assert_eq!(result["errorDetails"]["code"], "WORK_CHANGED", "{result}");
    assert_eq!(fixture.git.text(&["show-ref"]).unwrap(), refs);
}

#[test]
fn window_work_decision_edit_cannot_remove_the_gate_blocker() {
    let mut fixture = Goal::new();
    bind_window_goal(&mut fixture);
    let run = ui::agent_chat::test_run_work_command;
    let review = run(&mut fixture.app, &fixture.ctx, "work_item.integrate", json!({}));
    assert_eq!(review["ok"], true, "{review}");
    let passing = run(&mut fixture.app, &fixture.ctx, "work_item.gate", json!({}));
    assert_eq!(passing["satisfied"], true, "{passing}");
    let decision = run(&mut fixture.app, &fixture.ctx, "work_item.open_decision", json!({
        "title":"A person decides", "resolves":["goal"],
        "alternatives":[{"id":"accept","title":"Accept","review":review["review"],"note":"The current design"}]
    }));
    let id = decision["item"]["id"].as_str().expect("a recorded Decision");
    let version = decision["version"].as_str().unwrap();
    let refs = fixture.git.text(&["show-ref"]).unwrap();
    let files = fixture.git.text(&["ls-tree", "-r", version, "--", ".intcad"]).unwrap();
    let status = fixture.git.status().unwrap();
    let edited = run(&mut fixture.app, &fixture.ctx, "work_item.edit", json!({"id":id,"seen":version,"links":[]}));
    assert_eq!(edited["errorDetails"]["code"], "PERSON_MUST_DECIDE", "{edited}");
    assert!(edited["error"].as_str().unwrap().contains("Tickets"));
    assert_eq!(fixture.git.text(&["show-ref"]).unwrap(), refs);
    let branch = format!("refs/heads/task/{id}");
    assert_eq!(fixture.git.text(&["ls-tree", "-r", &branch, "--", ".intcad"]).unwrap(), files);
    assert_eq!(fixture.git.status().unwrap(), status);
    let gate = run(&mut fixture.app, &fixture.ctx, "work_item.gate", json!({}));
    assert_eq!(gate["satisfied"], false, "{gate}");
    assert_eq!(gate["openDecisions"], json!([id]));
}

#[test]
fn window_work_gate_keeps_the_unintegrated_ticket_and_explains_it() {
    use intcad_project::work_items::{Actor, CreateDraft, WorkItems};
    let mut fixture = Goal::new();
    bind_window_goal(&mut fixture);
    let ticket = WorkItems::open(&fixture.root).unwrap().create_as(&Actor::human("alice").unwrap(), CreateDraft {
        kind: "ticket".into(), title: "A ticket to integrate".into(),
        links: vec![Link { rel: "parent".into(), id: "goal".into(), extra: Default::default() }],
        ..Default::default()
    }).unwrap().item.id;
    let run = ui::agent_chat::test_run_work_command;
    let review = run(&mut fixture.app, &fixture.ctx, "work_item.integrate", json!({}));
    assert_eq!(review["ok"], true, "{review}");
    let gate = run(&mut fixture.app, &fixture.ctx, "work_item.gate", json!({}));
    assert_eq!(gate["unintegratedTickets"], json!([ticket]), "{gate}");
    let refused = run(&mut fixture.app, &fixture.ctx, "work_item.close_goal", json!({}));
    assert_eq!(refused["errorDetails"]["code"], "INTEGRATION_REQUIRED", "{refused}");
    assert!(refused["error"].as_str().unwrap().contains("Integrate"));
}

#[test]
fn window_work_tab_switch_keeps_the_cancelled_approval_in_its_original_design() {
    let mut fixture = Goal::new();
    bind_window_goal(&mut fixture);
    fixture.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::Ask;
    let refs = fixture.git.text(&["show-ref"]).unwrap();
    let reply = ui::agent_chat::test_pump_work_command(
        &mut fixture.app, "work_item.comment", json!({"id":"goal","text":"An unapproved comment"}),
    );
    assert!(matches!(reply.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)));
    open_other_work_design(&mut fixture);
    assert_eq!(reply.try_recv().unwrap()["ok"], false);
    let notice = "The assistant's request was not carried out because you switched designs. Nothing changed. Ask again if you still want it.";
    assert!(!shows_design_notice(&mut fixture, notice), "B displayed A's cancellation");
    ui::documents::switch(&mut fixture.app, 0);
    assert!(shows_design_notice(&mut fixture, notice), "A did not display its cancellation");
    assert!(!shows_cancelled_restore(&mut fixture), "An unapproved comment was described as confirmed");
    fixture.app.account = ui::account::State::with_port(Box::new(Account::signed_in("bob")));
    assert!(!shows_design_notice(&mut fixture, notice), "Bob saw Alice's cancellation");
    fixture.app.account = ui::account::State::with_port(Box::new(Account::signed_in("alice")));
    assert!(!shows_design_notice(&mut fixture, notice), "Alice got an outdated cancellation back");
    assert_eq!(fixture.git.text(&["show-ref"]).unwrap(), refs);
}

#[test]
fn window_work_successful_retry_clears_the_unapproved_notice() {
    let mut fixture = Goal::new();
    bind_window_goal(&mut fixture);
    fixture.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::Ask;
    let params = json!({"id":"goal","text":"Retry this comment"});
    let reply = ui::agent_chat::test_pump_work_command(&mut fixture.app, "work_item.comment", params.clone());
    open_other_work_design(&mut fixture);
    assert_eq!(reply.try_recv().unwrap()["ok"], false);
    ui::documents::switch(&mut fixture.app, 0);
    let notice = "The assistant's request was not carried out because you switched designs.";
    assert!(shows_design_notice(&mut fixture, notice));
    fixture.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let result = ui::agent_chat::test_run_work_command(&mut fixture.app, &fixture.ctx, "work_item.comment", params);
    assert_eq!(result["ok"], true, "{result}");
    assert!(!shows_design_notice(&mut fixture, notice), "the completed retry left its old cancellation");
}

#[test]
fn window_work_tab_switch_revokes_an_unstarted_contribution() {
    let mut fixture = Goal::new();
    bind_window_goal(&mut fixture);
    fixture.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let reply = ui::agent_chat::test_pump_work_command(&mut fixture.app, "work_item.start_contribution", json!({}));
    assert!(matches!(reply.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)));
    // Leaving the design ends the turn before the contribution wrote its first object.
    open_other_work_design(&mut fixture);
    let result = settle_work_reply(&mut fixture, reply);
    let created = fixture.git.text(&["for-each-ref", "--format=%(worktreepath)", "refs/heads/work/goal/"]).unwrap();
    assert_eq!(created.lines().count(), 0, "the revoked contribution left no copy: {created} {result}");
    assert_eq!(result["errorDetails"]["code"], "WORK_NOT_AVAILABLE", "{result}");
}

#[test]
fn window_work_requires_a_confirmed_requirement_before_closure_or_delivery() {
    let mut fixture = Goal::bare();
    bind_window_goal(&mut fixture);
    let run = ui::agent_chat::test_run_work_command;
    let review = run(&mut fixture.app, &fixture.ctx, "work_item.integrate", json!({}));
    assert_eq!(review["ok"], true, "{review}");
    let gate = run(&mut fixture.app, &fixture.ctx, "work_item.gate", json!({}));
    assert_eq!(gate["satisfied"], true, "{gate}");
    let refs = fixture.git.text(&["show-ref"]).unwrap();
    for command in ["work_item.close_goal", "work_item.deliver_goal"] {
        let result = run(&mut fixture.app, &fixture.ctx, command, json!({}));
        assert_eq!(result["errorDetails"]["code"], "REQUIREMENT_CONFIRMATION_REQUIRED", "{result}");
        assert!(result["error"].as_str().unwrap().contains("confirm at least one requirement in the Tickets panel"));
    }
    assert_eq!(fixture.git.text(&["show-ref"]).unwrap(), refs);
}

fn open_other_work_design(fixture: &mut Goal) {
    let other_path = fixture.root.join("Other.sc");
    std::fs::copy(fixture.root.join("Box.sc"), &other_path).unwrap();
    let mut other = Session::default();
    other.path = Some(other_path.to_string_lossy().into_owned());
    other.mark_saved();
    ui::documents::open_tab(&mut fixture.app, other).unwrap();
}

fn settle_work_reply(fixture: &mut Goal, reply: std::sync::mpsc::Receiver<Value>) -> Value {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        fixture.app.logic(&fixture.ctx);
        if let Ok(value) = reply.try_recv() {
            return value;
        }
        assert!(Instant::now() < deadline, "the project action never replied");
        std::thread::yield_now();
    }
}

/// Replace one typed member on an item's branch, keeping the definition parseable as an item.
fn set_item_member(fixture: &mut Goal, id: &str, member: &str, value: serde_json::Value) {
    let reference = format!("refs/heads/task/{id}");
    let tip = fixture.git.resolve(&reference).unwrap();
    let path = Item::path(id);
    let bytes = fixture.git.blob(&tip, &path).unwrap().unwrap();
    let mut definition: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    definition[member] = value;
    let bytes = serde_json::to_vec_pretty(&definition).unwrap();
    let tree = fixture.git.tree_from(Some(&tip), &[(path, Some(bytes))]).unwrap();
    let changed = fixture.git.commit_object(&tree, &[tip.clone()], "malformed item member").unwrap();
    fixture.git.text(&["update-ref", &reference, &changed, &tip]).unwrap();
}

fn set_goal_member(fixture: &mut Goal, member: &str, value: serde_json::Value) {
    set_item_member(fixture, "goal", member, value);
}

#[test]
fn window_work_open_decisions_refuses_a_malformed_decision() {
    use intcad_project::work_items::{Actor, WorkItems, kinds::Alternative};
    let mut fixture = Goal::new();
    let store = WorkItems::open(&fixture.root).unwrap();
    let decision = store
        .open_decision(
            &Actor::human("alice").unwrap(),
            "Choose the handle",
            "",
            &["goal".into()],
            vec![Alternative {
                id: "straight".into(),
                title: "Straight".into(),
                candidate: None,
                review: None,
                note: String::new(),
            }],
        )
        .unwrap();
    bind_window_goal(&mut fixture);
    set_item_member(&mut fixture, &decision.item.id, "alternatives", json!(7));
    let run = ui::agent_chat::test_run_work_command;
    let refused = run(&mut fixture.app, &fixture.ctx, "work_item.open_decisions", json!({}));
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused["errorDetails"]["code"], "INCOMPLETE_PROJECT", "{refused}");
    assert!(refused.get("decisions").is_none(), "a malformed Decision leaked: {refused}");
}

fn bind_window_goal(fixture: &mut Goal) -> ui::work_items_session::Binding {
    bind_window_goal_at(fixture, false)
}

fn bind_window_goal_on_copy(fixture: &mut Goal) -> ui::work_items_session::Binding {
    bind_window_goal_at(fixture, true)
}

/// Bind the goal with the window on its own copy, or on the destination when `goal_copy` is false.
fn bind_window_goal_at(fixture: &mut Goal, goal_copy: bool) -> ui::work_items_session::Binding {
    use intcad_project::work_items::{Actor, WorkItems};
    let store = WorkItems::open(&fixture.root).unwrap();
    if fixture.git.blob(&fixture.tip, &Item::path("limit")).unwrap().is_some() {
        fixture.git.text(&["update-ref", "refs/heads/task/limit", &fixture.tip]).unwrap();
    }
    fixture.tip = store.set_delivery_target(
        &Actor::human("alice").unwrap(), "goal", &fixture.tip, "refs/heads/main",
    ).unwrap().commit;
    // The assistant works in the goal's own copy; the destination remains the delivery target.
    if goal_copy {
        fixture.git.text(&["checkout", "-q", "task/goal"]).unwrap();
    }
    ui::tickets::set_host_agent(&mut fixture.app, Some("fixture-agent"));
    ui::work_items_session::bind(&mut fixture.app, "goal").unwrap()
}

/// Paint the page and let its inbox load, so the window is genuinely ready.
fn settle_ready_window(fixture: &mut Goal) {
    fixture.frame(vec![], false, |_| {});
    fixture.inbox(|_| true);
    fixture.app.logic(&fixture.ctx);
}

/// Approve the one bridge call, hold its worker on `root`, run `while_paused`, then release it.
fn settle_paused_bridge(
    app: &mut SolveApp, ctx: &egui::Context, reply: std::sync::mpsc::Receiver<Value>, root: &std::path::Path,
    observe: bool, while_paused: impl FnOnce(&mut SolveApp),
) -> Value {
    let (reached, reached_rx) = std::sync::mpsc::channel();
    let (release, release_rx) = std::sync::mpsc::channel();
    ui::work_items_session::dispatch::test_pause_next_worker(root, reached, release_rx);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    let mut approved = false;
    let mut paused = false;
    let mut while_paused = Some(while_paused);
    loop {
        if let Some(id) = ui::agent_chat::test_pump_in_app_tools(app) {
            assert!(!approved, "repeated approval");
            assert!(matches!(reply.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)));
            ui::agent_chat::approve(app, id, true);
            approved = true;
        }
        app.logic(ctx);
        ui::tickets::poll_background(app, ctx);
        if !paused && reached_rx.try_recv().is_ok() {
            while_paused.take().expect("the worker reached its pause once")(app);
            // Observe the change on the window before the held worker is allowed to continue.
            if observe {
                app.logic(ctx);
            }
            let _ = release.send(());
            paused = true;
        }
        if let Ok(result) = reply.try_recv() {
            assert!(approved, "{result}");
            ui::work_items_session::dispatch::test_disarm_worker_pause(root);
            return result;
        }
        assert!(std::time::Instant::now() < deadline, "the Assistant tool did not answer");
        std::thread::yield_now();
    }
}

#[test]
fn tickets_requirement_host_adds_the_closure_shape_and_a_goal_review_measures_it() {
    let mut goal = Goal::bare();
    let state = goal.state();
    let context = state["workItemsContext"].as_str().unwrap().to_string();
    let target = state["workItems"]["detail"]["editTarget"].clone();
    assert_eq!(state["workItems"]["detail"]["requirementModels"], json!(["Box.sc"]));
    let result = goal.send(json!({
        "type": "ticket_work_items_requirement_add", "context": context, "request": "requirement-1",
        "draft": {"item": "goal", "target": target, "title": "Volume bound", "path": "Box.sc", "max_mm3": 25.0},
    }));
    assert!(result.is_ok(), "the page payload was refused: {result:?}");
    let state = goal.state();
    let receipt = state["workItems"]["requirementReceipt"].clone();
    let commit = receipt["commit"].as_str().unwrap().to_string();
    let requirement = receipt["requirement"].as_str().unwrap().to_string();
    assert_eq!(receipt, json!({
        "request": "requirement-1", "status": "recorded", "item": "goal", "requirement": requirement.clone(),
        "reference": GOAL_REF, "commit": commit.clone(),
    }));
    assert_eq!(goal.git.resolve(GOAL_REF).unwrap(), commit);
    assert_eq!(goal.git.parents(&commit).unwrap(), [goal.tip.as_str()]);
    assert_eq!(
        goal.git.text(&["show", "-s", "--no-show-signature", "--format=%B", &commit]).unwrap(),
        "Work Items: add volume requirement\n\nWork-Items-Actor: alice",
    );
    let goal_item = format::parse_item(&goal.git.blob(&commit, &Item::path("goal")).unwrap().unwrap()).unwrap();
    assert_eq!(goal_item.links.len(), 1);
    assert_eq!((goal_item.links[0].rel.as_str(), goal_item.links[0].id.as_str()), ("requires", requirement.as_str()));
    let rule = format::parse_item(&goal.git.blob(&commit, &Item::path(&requirement)).unwrap().unwrap()).unwrap();
    assert_eq!(rule.kind, "requirement");
    assert_eq!(rule.extra["volume_limit"], json!({"path": "Box.sc", "max_mm3": 25.0}));
    let detail = state["workItems"]["detail"].clone();
    assert_eq!(detail["volumeRequirement"], json!({
        "id": requirement.clone(), "title": "Volume bound", "path": "Box.sc", "maxMm3": 25.0,
    }));

    goal.tip = commit;
    goal.prepare_confirmation();
    goal.frame(vec![], false, |_| {});
    goal.settle_publication();
    let closed = goal.git.resolve(GOAL_REF).unwrap();
    assert_ne!(closed, goal.tip, "the confirmed closure advanced the goal");
    assert_eq!(goal.state()["workItemsGoal"]["publication"]["receipt"]["commit"], closed);
}

#[test]
fn tickets_requirement_host_refuses_signed_out_stale_extra_fields_and_has_no_other_route() {
    let mut signed_out = Goal::bare_signed_out();
    let state = signed_out.state();
    let context = state["workItemsContext"].as_str().unwrap().to_string();
    let target = state["workItems"]["detail"]["editTarget"].clone();
    let payload = |target: Value, extra: Option<(&str, Value)>| {
        let mut draft = json!({"item": "goal", "target": target, "title": "Volume bound", "path": "Box.sc", "max_mm3": 25.0});
        if let Some((key, value)) = extra {
            draft[key] = value;
        }
        json!({"type": "ticket_work_items_requirement_add", "context": context, "request": "requirement-1", "draft": draft})
    };
    assert_eq!(signed_out.send(payload(target.clone(), None)).unwrap_err(), "Sign in to make changes");
    let refused = signed_out.state();
    assert!(refused["workItems"]["requirementReceipt"].is_null(), "{refused}");
    assert_eq!(refused["refusal"], json!({"kind":"sign_in_to_make_changes"}));

    let mut goal = Goal::bare();
    let state = goal.state();
    let context = state["workItemsContext"].as_str().unwrap().to_string();
    let target = state["workItems"]["detail"]["editTarget"].clone();
    let mut wrong = target.clone();
    wrong["tip"] = json!("f".repeat(40));
    let result = goal.send(json!({
        "type": "ticket_work_items_requirement_add", "context": context, "request": "requirement-moved",
        "draft": {"item": "goal", "target": wrong, "title": "Volume bound", "path": "Box.sc", "max_mm3": 25.0},
    }));
    assert!(result.is_ok());
    assert_eq!(goal.state()["workItems"]["requirementReceipt"]["status"], "stale");
    let error = goal.send(json!({
        "type": "ticket_work_items_requirement_add", "context": context, "request": "requirement-extra",
        "draft": {"item": "goal", "target": target, "title": "Volume bound", "path": "Box.sc", "max_mm3": 25.0, "actor": "mallory"},
    })).unwrap_err();
    assert!(error.contains("invalid Work Item requirement draft"), "{error}");
    assert_eq!(goal.git.resolve(GOAL_REF).unwrap(), goal.tip, "no refused draft wrote a commit");

    let message = json!({
        "type": "ticket_work_items_requirement_add", "context": context, "request": "requirement-assistant",
        "draft": {"item": "goal", "target": target, "title": "Volume bound", "path": "Box.sc", "max_mm3": 25.0},
    }).to_string();
    let error = ui::agent_chat::web::act(&mut goal.app, &goal.ctx, &message).unwrap_err();
    assert!(error.contains("unknown action"), "{error}");
    assert!(intcad_project::command::find("work_item.requirement_add").is_none());
    assert!(intcad_project::command::find("work_item.add_volume_requirement").is_none());
}

#[test]
fn delivery_confirm_rechecks_a_pending_edit_after_the_review_opened() {
    let (mut fixture, history) = delivered_history();
    fixture.git.text(&["checkout", "--quiet", "main"]).unwrap();
    let preview = delivery_preview(&mut fixture, &history);
    let tip = preview["tip"].as_str().unwrap().to_owned();
    fixture.post(preview.clone());
    fixture.settle();
    let state = fixture.state();
    let view = state["workItemsDeliveryChange"]["review"].clone();
    assert_eq!(view["commit"], tip);
    fixture.app.deferred_queue.push(("solid.box".into(), json!({})));
    fixture.post(delivery_confirm(&preview, &view));
    fixture.settle();
    let state = fixture.state();
    let text = state["workItemsDeliveryChange"].to_string();
    assert!(text.contains("Finish or cancel the edit in"), "{text}");
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), tip, "the refused confirmation must not publish");
}

#[test]
fn tickets_goal_host_ready_worker_cannot_publish_on_the_rail_close_frame() {
    let mut goal = Goal::new();
    goal.frame(vec![], false, |_| {});
    let pos = ui::scenario::handle_at("rail:item:tickets").expect("laid-out Tickets rail button");
    let pointer = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    goal.frame(vec![egui::Event::PointerMoved(pos), pointer(true)], false, |_| {});
    goal.prepare_confirmation();
    goal.frame(vec![pointer(false)], false, |_| {});
    assert!(goal.app.preferences.right_rail_open.is_empty(), "the actual egui rail button was closed");
    goal.assert_not_published();
    assert_eq!(goal.state()["workItemsGoalBusy"], false);
    goal.frame(vec![], false, |app| app.preferences.right_rail_open = "tickets".into());
    goal.assert_not_published();
}

#[test]
fn tickets_goal_host_finishes_confirmed_closure_before_the_os_close_unsaved_prompt() {
    let mut goal = Goal::new();
    assert_ne!(Git::checkout_symbolic_ref(&goal.root).unwrap().as_deref(), Some(GOAL_REF));
    goal.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    assert!(goal.app.session.is_dirty());
    goal.prepare_confirmation();
    goal.frame(vec![], true, |_| {});
    assert!(!goal.app.quit_requested, "OS close is waiting for the confirmed closure");
    assert!(ui::documents::any_dirty(&goal.app));
    goal.settle_publication();
    let recorded = goal.git.resolve(GOAL_REF).unwrap();
    assert_ne!(recorded, goal.tip);
    goal.app.logic(&goal.ctx);
    assert!(goal.app.docs.closing.is_some(), "Quit still asks about the unrelated dirty design");
    goal.frame(vec![], false, |app| ui::documents::answer_prompt(app, ui::documents::Answer::Cancel));
    assert!(!goal.app.quit_requested && ui::documents::any_dirty(&goal.app));
    assert_eq!(goal.git.resolve(GOAL_REF).unwrap(), recorded);
}

#[test]
fn tickets_goal_host_ready_worker_cannot_publish_when_app_requests_quit_this_frame() {
    let mut goal = Goal::new();
    goal.prepare_confirmation();
    goal.frame(vec![], false, |app| app.quit_requested = true);
    assert!(goal.app.quit_requested);
    goal.assert_not_published();
    assert_eq!(goal.state()["workItemsGoalBusy"], false);
}

#[test]
fn a_save_waits_while_an_admitted_publication_owns_the_checkout() {
    let mut goal = Goal::new();
    goal.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    goal.prepare_confirmation();
    let publish = ui::tickets::test_stall_next_tickets_worker(&mut goal.app);
    let deadline = Instant::now() + Duration::from_secs(15);
    while !ui::tickets::goal_publishing(&goal.app) {
        goal.web.logic(&mut goal.app, &goal.ctx);
        goal.web.finish_goal_frame(&mut goal.app, &goal.ctx);
        assert!(Instant::now() < deadline, "the owner never admitted the prepared publication");
        std::thread::yield_now();
    }
    let published = std::fs::read(goal.root.join("Box.sc")).unwrap();
    assert!(!ui::save_job::start(&mut goal.app, "file.save", json!({})),
        "a save started while a publication owned the design");
    assert!(goal.app.status.as_ref().is_some_and(|(text, _, _)| text.contains("recording")),
        "the refused save must show a plain wait status");
    assert_eq!(std::fs::read(goal.root.join("Box.sc")).unwrap(), published,
        "the save changed the design file during publication");
    let other = goal.root.join("Other.sc");
    assert!(!ui::save_job::start(&mut goal.app, "file.save_as", json!({"path": other.to_string_lossy(), "overwrite": true})),
        "Save As onto a tracked path in the publishing project started");
    publish.send(()).unwrap();
    goal.settle_publication();
}

#[test]
fn a_save_in_flight_refuses_a_goal_publication_admission() {
    let mut goal = Goal::new();
    let review = goal.request("review", "review");
    goal.post(review);
    goal.settle();
    let ready = goal.state()["workItemsGoal"]["review"].clone();
    let mut confirm = goal.request("confirm", "confirm");
    confirm["review"] = ready["id"].clone();
    confirm["tree"] = ready["tree"].clone();
    // Prepare the confirmation, then let a save start before the owner admits publication.
    let prepare = ui::tickets::test_stall_next_tickets_worker(&mut goal.app);
    goal.post(confirm);
    let uid = goal.app.session.uid;
    ui::save_job::begin_test_save(&mut goal.app, uid);
    prepare.send(()).unwrap();
    goal.ready();
    goal.web.logic(&mut goal.app, &goal.ctx);
    goal.web.finish_goal_frame(&mut goal.app, &goal.ctx);
    assert!(!ui::tickets::goal_publishing(&goal.app),
        "an admitted publication started while a save was still writing the design");
    let state = goal.state();
    assert_ne!(state["workItemsGoal"]["status"], "pending",
        "the refused confirmation must not look like a running publication: {state}");
    goal.assert_not_published();
    ui::save_job::end_test_save(&mut goal.app);
    goal.settle_publication();
}

#[test]
fn tickets_page_actions_wait_for_a_running_publication() {
    let mut goal = Goal::new();
    goal.prepare_confirmation();
    let publish = ui::tickets::test_stall_next_tickets_worker(&mut goal.app);
    let deadline = Instant::now() + Duration::from_secs(15);
    while !ui::tickets::goal_publishing(&goal.app) {
        goal.web.logic(&mut goal.app, &goal.ctx);
        goal.web.finish_goal_frame(&mut goal.app, &goal.ctx);
        assert!(Instant::now() < deadline, "the owner never admitted the prepared publication");
        std::thread::yield_now();
    }
    let context = goal.state()["workItemsContext"].as_str().unwrap().to_string();
    for kind in ["ticket_work_items_record_now", "ticket_work_items_record_inspect", "ticket_work_items_lock_recover"] {
        let error = goal.send(json!({"type":kind, "context":context})).unwrap_err();
        assert!(error.contains("operation") || error.contains("wait") || error.contains("Wait"),
            "{kind} was not refused while a publication ran: {error}");
    }
    publish.send(()).unwrap();
    goal.settle_publication();
}

#[test]
fn a_hidden_tickets_view_keeps_an_uncertain_publication_hold() {
    let mut goal = Goal::new();
    ui::tickets::test_force_next_goal_publication_uncertain(&goal.root);
    goal.prepare_confirmation();
    let publish = ui::tickets::test_stall_next_tickets_worker(&mut goal.app);
    let deadline = Instant::now() + Duration::from_secs(15);
    while !ui::tickets::goal_publishing(&goal.app) {
        goal.web.logic(&mut goal.app, &goal.ctx);
        goal.web.finish_goal_frame(&mut goal.app, &goal.ctx);
        assert!(Instant::now() < deadline, "the owner never admitted the prepared publication");
        std::thread::yield_now();
    }
    goal.app.preferences.right_rail_open.clear();
    publish.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while ui::tickets::goal_busy(&goal.app) {
        goal.web.logic(&mut goal.app, &goal.ctx);
        assert!(Instant::now() < deadline, "the hidden publication did not reconcile");
        std::thread::yield_now();
    }
    assert!(ui::tickets::test_goal_held(&goal.app, "goal"),
        "a hidden view lost the uncertain publication's propose-and-recover hold");
}

#[test]
fn a_direct_file_tree_design_copy_waits_for_a_publication() {
    let mut goal = Goal::new();
    let publish = goal.start_publication();
    goal.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    let error = ui::tickets::test_file_tree_save_copies(&mut goal.app, std::slice::from_ref(&goal.root))
        .expect_err("the direct file-tree save copy wrote a dirty design during publication");
    assert!(error.contains("recording") || error.contains("Wait"), "{error}");
    publish.send(()).unwrap();
    goal.settle_publication();
}

#[test]
fn the_always_run_path_never_admits_a_hidden_preparation() {
    let mut goal = Goal::new();
    let gate = ui::tickets::test_stall_next_tickets_worker(&mut goal.app);
    let review = goal.request("review", "hidden-review");
    goal.post(review);
    goal.web.page = super::Page::Assistant;
    goal.app.home.open = true;
    gate.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while !ui::tickets::goal_completion_ready(&goal.app) {
        ui::tickets::poll_background(&mut goal.app, &goal.ctx);
        assert!(Instant::now() < deadline, "the review worker did not finish");
        std::thread::yield_now();
    }
    // The worker is finished but unadmitted: the always-run path must leave it alone.
    ui::tickets::poll_background(&mut goal.app, &goal.ctx);
    assert!(ui::tickets::goal_busy(&goal.app),
        "the always-run path admitted or dropped a hidden preparation");
    goal.web.page = super::Page::Tickets;
    goal.settle();
}

#[test]
fn a_checked_out_publication_reloads_only_its_own_root_after_a_switch() {
    let (mut fixture, history) = delivered_history();
    fixture.git.text(&["checkout", "--quiet", "main"]).unwrap();
    let preview = delivery_preview(&mut fixture, &history);
    fixture.post(preview.clone());
    fixture.settle();
    let view = fixture.state()["workItemsDeliveryChange"]["review"].clone();
    let confirm = delivery_confirm(&preview, &view);
    fixture.post(confirm);
    fixture.ready();
    let publish = ui::tickets::test_stall_next_tickets_worker(&mut fixture.app);
    let deadline = Instant::now() + Duration::from_secs(15);
    while !ui::tickets::goal_publishing(&fixture.app) {
        fixture.web.logic(&mut fixture.app, &fixture.ctx);
        fixture.web.finish_goal_frame(&mut fixture.app, &fixture.ctx);
        assert!(Instant::now() < deadline, "the checked-out publication was not admitted");
        std::thread::yield_now();
    }
    let root_a = fixture.root.clone();
    let (root_b, uid_b, _owner_b) = open_second_project(&mut fixture.app);
    ui::tickets::tick(&mut fixture.app);
    publish.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while ui::tickets::goal_busy(&fixture.app) {
        ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
        assert!(Instant::now() < deadline, "the publication did not reconcile");
        std::thread::yield_now();
    }
    let published = std::fs::read(root_a.join("Box.sc")).unwrap();
    assert!(ui::tickets::test_pending_reload_roots(&fixture.app).contains(&root_a),
        "A's reconciled publication did not keep a reload for its own checkout");
    assert!(!ui::tickets::test_pending_reload_roots(&fixture.app).contains(&root_b),
        "B inherited A's pending reload");
    let uid_b_after = fixture.app.session.uid;
    assert_eq!(uid_b_after, uid_b, "the completed publication reloaded B's tab");
    assert!(!ui::save_job::start(&mut fixture.app, "file.save_as",
        json!({"path": root_a.join("Box.sc").to_string_lossy(), "overwrite": true})),
        "Save As wrote into A while its reload was pending and B was active");
    assert_eq!(std::fs::read(root_a.join("Box.sc")).unwrap(), published);
    // Return to A: the queued reload must now run, guarded by the pending-reload save gate.
    ui::documents::switch(&mut fixture.app, 0);
    assert_eq!(fixture.app.session.path.as_deref(), Some(root_a.join("Box.sc").to_string_lossy().as_ref()));
    ui::tickets::tick(&mut fixture.app);
    assert!(!ui::save_job::start(&mut fixture.app, "file.save", json!({})),
        "a save ran onto A's stale model during its queued reload");
    assert_eq!(std::fs::read(root_a.join("Box.sc")).unwrap(), published);
    let until = Instant::now() + Duration::from_secs(20);
    while !fixture.app.file_load.idle() || ui::tickets::test_pending_reload_roots(&fixture.app).contains(&root_a) {
        fixture.app.logic(&fixture.ctx);
        assert!(Instant::now() < until, "A's queued reload did not finish and settle");
        std::thread::yield_now();
    }
    let a_index = ui::documents::open_sessions(&fixture.app).into_iter()
        .position(|session| session.path.as_deref() == Some(root_a.join("Box.sc").to_string_lossy().as_ref()))
        .expect("A's reloaded design is open");
    ui::documents::switch(&mut fixture.app, a_index);
    assert!(!fixture.app.session.is_dirty() && !fixture.app.session.disk_changed(),
        "A's open model does not match the installed bytes after its reload");
    assert_eq!(std::fs::read(root_a.join("Box.sc")).unwrap(), published);
    assert!(!ui::tickets::test_pending_reload_roots(&fixture.app).contains(&root_a));
    assert!(ui::save_job::start(&mut fixture.app, "file.save", json!({})),
        "a save after A's reload was still refused");
    ui::save_job::tick(&mut fixture.app, true);
}

#[test]
fn a_cross_project_reload_applies_the_changed_box_bytes() {
    let mut goal = Goal::with_branches(&[]);
    let path = goal.root.join("Box.sc");
    let rel = path.to_string_lossy().into_owned();
    let changed = write_changed_box(&goal, 12, 7, 3);
    let main_before = goal.git.resolve("refs/heads/main").unwrap();
    ui::tickets::test_apply_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted { action: "changed-box".into(), paths: vec!["Box.sc".into()] },
    ]);
    let (_root_b, _, _owner_b) = open_second_project(&mut goal.app);
    ui::tickets::tick(&mut goal.app);
    assert!(ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root));
    assert!(!ui::save_job::start(&mut goal.app, "file.save_as",
        json!({"path": rel, "overwrite": true})),
        "Save As overwrote the installed changed Box bytes");
    ui::documents::switch(&mut goal.app, 0);
    ui::tickets::tick(&mut goal.app);
    let until = Instant::now() + Duration::from_secs(20);
    while !goal.app.file_load.idle() || ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root) {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "the changed Box reload did not settle");
        std::thread::yield_now();
    }
    let index = ui::documents::open_sessions(&goal.app).into_iter()
        .position(|session| session.path.as_deref() == Some(rel.as_str()))
        .expect("the changed Box is open");
    ui::documents::switch(&mut goal.app, index);
    assert_eq!(solidcraft_engine::io::write_design(&goal.app.session.doc), changed,
        "the reloaded model is not the changed Box bytes");
    assert_eq!(std::fs::read(&path).unwrap(), changed);
    assert_eq!(goal.git.resolve("refs/heads/main").unwrap(), main_before);
}

#[test]
fn a_pending_reload_in_one_project_is_not_masked_by_an_owner_in_another() {
    let mut goal = Goal::with_branches(&[]);
    let root_a = goal.root.clone();
    let path_a = root_a.join("Box.sc").to_string_lossy().into_owned();
    ui::tickets::test_apply_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted { action: "reload-a".into(), paths: vec!["Box.sc".into()] },
    ]);
    let (_root_b, _, _owner_b) = open_second_project(&mut goal.app);
    let gate = ui::tickets::test_stall_next_recovery_worker();
    ui::tickets::test_start_recovery_worker(&mut goal.app, &goal.ctx).unwrap();
    assert!(ui::tickets::work_items_recovery_busy(&goal.app));
    assert!(!ui::save_job::start(&mut goal.app, "file.save_as",
        json!({"path": path_a, "overwrite": true})),
        "an owner in B masked A's pending reload and let Save As overwrite A");
    assert!(ui::tickets::test_pending_reload_roots(&goal.app).contains(&root_a));
    gate.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while ui::tickets::work_items_recovery_busy(&goal.app) {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < deadline, "the recovery worker did not finish");
        std::thread::yield_now();
    }
}

#[test]
fn a_dialog_reopened_design_still_reloads_after_a_write_while_another_project_is_shown() {
    let mut goal = Goal::with_branches(&[]);
    let root_a = goal.root.clone();
    let path_a = root_a.join("Box.sc");
    let rel_a = path_a.to_string_lossy().into_owned();
    // The observed route: another design's tab is open when A's tab is closed and reopened,
    // so the dialog installs A through `documents::open_tab`, not `adopt`.
    let (root_b, uid_b, _owner_b) = open_second_project(&mut goal.app);
    let path_b = root_b.join("Box.sc");
    let rel_b = path_b.to_string_lossy().into_owned();
    let bytes_b = std::fs::read(&path_b).unwrap();
    let main_b = Git::open(&root_b).unwrap().resolve("refs/heads/main").unwrap();
    assert_eq!(goal.app.session.path.as_deref(), Some(rel_b.as_str()), "B is the shown tab");
    let reopened_uid = close_and_reopen_by_dialog(&mut goal, &path_a);
    assert!(!ui::tickets::test_reload_closed(&goal.app, &rel_a),
        "the close marker outlived the reopen through open_tab");
    // B stays open and shown for the write that completes in A.
    let b_index = ui::documents::open_sessions(&goal.app).into_iter()
        .position(|session| session.path.as_deref() == Some(rel_b.as_str()))
        .expect("B's tab is still open after A's reopen");
    ui::documents::switch(&mut goal.app, b_index);
    assert_eq!(goal.app.session.path.as_deref(), Some(rel_b.as_str()));
    let installed = write_changed_box(&goal, 20, 25, 45);
    // The write completes in A while B is the shown tab.
    ui::tickets::test_apply_recovery_for_root(&mut goal.app, &root_a, vec![
        intcad_project::work_items::Recovery::PublicationCompleted {
            action: "dialog-reopen".into(), paths: vec!["Box.sc".into()],
        },
    ]);
    assert!(ui::tickets::test_pending_reload_roots(&goal.app).contains(&root_a),
        "a write in A queued no reload for its checkout");
    for frame in 0..3 {
        // The real frame order: the always-run path (which settles), then the Tickets tick.
        goal.app.logic(&goal.ctx);
        ui::tickets::tick(&mut goal.app);
        assert!(ui::tickets::test_pending_reload_roots(&goal.app).contains(&root_a),
            "frame {frame} on B dropped A's pending reload");
        assert_eq!(open_uid(&goal.app, &path_b), Some(uid_b), "frame {frame} replaced B's session");
        assert_eq!(std::fs::read(&path_b).unwrap(), bytes_b, "frame {frame} touched B's bytes");
        assert_eq!(Git::open(&root_b).unwrap().resolve("refs/heads/main").unwrap(), main_b,
            "frame {frame} touched B's refs");
        assert_eq!(std::fs::read(&path_a).unwrap(), installed, "frame {frame} touched A's installed bytes");
        assert!(!ui::save_job::start(&mut goal.app, "file.save_as",
            json!({"path": rel_a, "overwrite": true})),
            "frame {frame} let Save As overwrite A while its reload was pending");
    }
    assert_eq!(std::fs::read(&path_a).unwrap(), installed, "a refused Save As still wrote A");
    // Return to A: the pending reload runs and the stale pre-install model is replaced.
    let a_index = ui::documents::open_sessions(&goal.app).into_iter()
        .position(|session| session.path.as_deref() == Some(rel_a.as_str()))
        .expect("A's tab is still open after the write");
    ui::documents::switch(&mut goal.app, a_index);
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        goal.app.logic(&goal.ctx);
        ui::tickets::tick(&mut goal.app);
        if goal.app.file_load.idle() && !ui::tickets::test_pending_reload_roots(&goal.app).contains(&root_a) {
            break;
        }
        assert!(Instant::now() < until, "A's pending reload did not run after the return");
        std::thread::yield_now();
    }
    assert_ne!(goal.app.session.uid, reopened_uid, "A's stale session was not reloaded");
    assert_eq!(solidcraft_engine::io::write_design(&goal.app.session.doc), installed,
        "A's open model is still the pre-install design");
    assert!(!ui::tickets::test_reload_closed(&goal.app, &rel_a),
        "the explicit-close marker outlived the dialog reopen");
    assert!(ui::save_job::start(&mut goal.app, "file.save", json!({})),
        "a save after A's reload was still refused");
    ui::save_job::tick(&mut goal.app, true);
}

#[test]
fn a_dialog_reopened_design_reloads_when_it_is_the_shown_tab() {
    let mut goal = Goal::with_branches(&[]);
    let path = goal.root.join("Box.sc");
    let rel = path.to_string_lossy().into_owned();
    let reopened_uid = close_and_reopen_by_dialog(&mut goal, &path);
    let installed = write_changed_box(&goal, 20, 25, 45);
    ui::tickets::test_apply_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted {
            action: "shown-reopen".into(), paths: vec!["Box.sc".into()],
        },
    ]);
    // The design stays shown. The always-run settle must not retire its reload before the pump.
    goal.app.logic(&goal.ctx);
    assert!(ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root),
        "the always-run settle dropped A's reload before the pump could run");
    assert!(goal.app.file_load.idle(), "a reload ran before its pending guard was checked");
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        goal.app.logic(&goal.ctx);
        ui::tickets::tick(&mut goal.app);
        if goal.app.file_load.idle() && !ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root) {
            break;
        }
        assert!(Instant::now() < until, "the shown design's reload did not finish");
        std::thread::yield_now();
    }
    assert_ne!(goal.app.session.uid, reopened_uid, "the shown stale session was not reloaded");
    assert_eq!(solidcraft_engine::io::write_design(&goal.app.session.doc), installed,
        "the shown model is still the pre-install design");
    assert!(!ui::tickets::test_reload_closed(&goal.app, &rel),
        "the explicit-close marker outlived the dialog reopen");
}

#[test]
fn a_dialog_reopened_dirty_design_gets_the_existing_question_and_keeps_its_edits() {
    let mut goal = Goal::with_branches(&[]);
    let path = goal.root.join("Box.sc");
    let reopened_uid = close_and_reopen_by_dialog(&mut goal, &path);
    goal.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    assert!(goal.app.session.is_dirty());
    let edited = solidcraft_engine::io::write_design(&goal.app.session.doc);
    let installed = write_changed_box(&goal, 20, 25, 45);
    assert_ne!(edited, installed);
    ui::tickets::test_apply_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted {
            action: "dirty-reopen".into(), paths: vec!["Box.sc".into()],
        },
    ]);
    goal.app.logic(&goal.ctx);
    assert!(ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root),
        "the always-run settle dropped a dirty design's reload without asking");
    ui::tickets::tick(&mut goal.app);
    assert_eq!(ui::tickets::test_reload_queue(&goal.app).len(), 1,
        "the existing discard question is not shown for a reopened dirty design");
    assert_eq!(goal.app.session.uid, reopened_uid, "the dirty design was reloaded without asking");
    assert!(goal.app.session.is_dirty(), "the question discarded the edits");
    assert_eq!(solidcraft_engine::io::write_design(&goal.app.session.doc), edited,
        "the question changed the in-memory model");
    assert_eq!(std::fs::read(&path).unwrap(), installed, "the question touched the installed bytes");
    assert!(!ui::save_job::start(&mut goal.app, "file.save", json!({})),
        "a save over the installed bytes was allowed while the question waits");
    ui::tickets::test_answer_reload(&mut goal.app, false);
    goal.app.logic(&goal.ctx);
    assert!(!ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root),
        "an explicit Keep did not release the pending-reload guard");
    assert!(goal.app.session.is_dirty(), "the kept edits remain unsaved");
    assert!(ui::save_job::start(&mut goal.app, "file.save", json!({})),
        "an explicit Keep left the design unsavable");
    ui::save_job::tick(&mut goal.app, true);
}

#[test]
fn a_reload_runs_with_a_right_rail_panel_other_than_tickets_open() {
    let mut goal = Goal::with_branches(&[]);
    let path = goal.root.join("Box.sc");
    let before_uid = goal.app.session.uid;
    let installed = write_changed_box(&goal, 20, 25, 45);
    ui::tickets::test_apply_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted {
            action: "files-panel".into(), paths: vec!["Box.sc".into()],
        },
    ]);
    goal.app.preferences.right_rail_open = "files".into();
    // A real frame draws the Files panel, then the always-run Tickets tick.
    goal.frame(vec![], false, |_| {});
    let until = Instant::now() + Duration::from_secs(20);
    while !goal.app.file_load.idle() || ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root) {
        goal.app.logic(&goal.ctx);
        ui::tickets::tick(&mut goal.app);
        assert!(Instant::now() < until, "the reload did not run with the Files panel open");
        std::thread::yield_now();
    }
    assert_ne!(goal.app.session.uid, before_uid, "the reload did not run with the Files panel open");
    assert_eq!(solidcraft_engine::io::write_design(&goal.app.session.doc), installed,
        "the model is not the installed bytes after reloading with the Files panel open");
    assert_eq!(std::fs::read(&path).unwrap(), installed);
}

#[test]
fn a_tab_closed_while_its_reload_is_pending_stays_closed_and_reopens_with_installed_bytes() {
    let mut goal = Goal::with_branches(&[]);
    let root_a = goal.root.clone();
    let path = root_a.join("Box.sc");
    let rel = path.to_string_lossy().into_owned();
    let installed = write_changed_box(&goal, 20, 25, 45);
    ui::tickets::test_apply_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted {
            action: "closed-pending".into(), paths: vec!["Box.sc".into()],
        },
    ]);
    let index = ui::documents::open_sessions(&goal.app).into_iter()
        .position(|session| session.path.as_deref() == Some(rel.as_str()))
        .expect("A starts open");
    ui::documents::close(&mut goal.app, index, true);
    for _ in 0..3 {
        goal.app.logic(&goal.ctx);
        ui::tickets::tick(&mut goal.app);
        assert_eq!(open_uid(&goal.app, &path), None, "the person's closed tab was reopened behind them");
    }
    assert!(!ui::tickets::test_pending_reload_roots(&goal.app).contains(&root_a),
        "an explicit close of the absent design left a reload guard behind");
    // Reopening by the dialog gives the installed bytes and leaves no guard or close marker.
    goal.app.open_path_async(&rel);
    let until = Instant::now() + Duration::from_secs(20);
    uiload(&mut goal, &until);
    let session = ui::documents::open_sessions(&goal.app).into_iter()
        .find(|session| session.path.as_deref() == Some(rel.as_str()))
        .expect("the dialog reopened the design");
    assert_eq!(solidcraft_engine::io::write_design(&session.doc), installed,
        "the reopened design is not the installed bytes");
    assert!(!ui::tickets::test_pending_reload_roots(&goal.app).contains(&root_a),
        "the reopened design left a reload guard");
    assert!(!ui::tickets::test_reload_closed(&goal.app, &rel),
        "the explicit-close marker outlived the reopen");
    assert!(ui::save_job::start(&mut goal.app, "file.save", json!({})),
        "the reopened design cannot be saved");
    ui::save_job::tick(&mut goal.app, true);
}

#[test]
fn a_save_as_onto_a_closed_designs_path_clears_the_close_marker_and_still_reloads() {
    let mut goal = Goal::with_branches(&[]);
    let root = goal.root.clone();
    let path = root.join("Box.sc");
    let rel = path.to_string_lossy().into_owned();
    let index = ui::documents::open_sessions(&goal.app).into_iter()
        .position(|session| session.path.as_deref() == Some(rel.as_str()))
        .expect("Box starts open");
    ui::documents::close(&mut goal.app, index, true);
    assert!(ui::tickets::test_reload_closed(&goal.app, &rel), "closing Box set the close marker");
    // Another design is saved onto Box's now-unowned path: the open session comes to hold it.
    open_project_tab(&mut goal, "Other.sc");
    assert!(ui::save_job::start(&mut goal.app, "file.save_as",
        json!({"path": rel, "overwrite": true})), "Save As onto Box's path was refused");
    ui::save_job::tick(&mut goal.app, true);
    assert_eq!(goal.app.session.path.as_deref(), Some(rel.as_str()),
        "Save As did not give the design Box's path");
    assert!(!ui::tickets::test_reload_closed(&goal.app, &rel),
        "the close marker outlived the Save As that gave this tab Box's path");
    // A write to Box's project reaches this tab like any admitted session.
    let before_uid = goal.app.session.uid;
    let installed = write_changed_box(&goal, 20, 25, 45);
    ui::tickets::test_apply_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted {
            action: "save-as-onto".into(), paths: vec!["Box.sc".into()],
        },
    ]);
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        goal.app.logic(&goal.ctx);
        ui::tickets::tick(&mut goal.app);
        if goal.app.file_load.idle() && !ui::tickets::test_pending_reload_roots(&goal.app).contains(&root) {
            break;
        }
        assert!(Instant::now() < until, "the saved-as design did not reload the written file");
        std::thread::yield_now();
    }
    assert_ne!(goal.app.session.uid, before_uid,
        "a write to the saved-as design's project did not reload it");
    assert_eq!(solidcraft_engine::io::write_design(&goal.app.session.doc), installed,
        "the saved-as tab kept the bytes it had before the write");
    assert!(!ui::tickets::test_reload_closed(&goal.app, &rel), "the marker outlived its reload");
    assert!(ui::save_job::start(&mut goal.app, "file.save", json!({})),
        "the reloaded saved-as design cannot be saved");
    ui::save_job::tick(&mut goal.app, true);
}

#[test]
fn an_open_admitted_session_is_not_settled_by_an_explicit_close_marker() {
    let mut goal = Goal::with_branches(&[]);
    let path = goal.root.join("Box.sc");
    let rel = path.to_string_lossy().into_owned();
    let before_uid = goal.app.session.uid;
    let installed = write_changed_box(&goal, 20, 25, 45);
    ui::tickets::test_apply_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted {
            action: "marker-rule".into(), paths: vec!["Box.sc".into()],
        },
    ]);
    // The bug's own state: the person's close marker is still set on a design that is open with
    // the session this install admitted.
    ui::tickets::test_mark_reload_closed(&mut goal.app, &rel);
    // The always-run settle alone, without the pump.
    goal.app.logic(&goal.ctx);
    assert!(ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root),
        "the settle rule excused an open, stale design by its close marker");
    assert!(ui::tickets::test_reload_closed(&goal.app, &rel));
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        goal.app.logic(&goal.ctx);
        ui::tickets::tick(&mut goal.app);
        if goal.app.file_load.idle() && !ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root) {
            break;
        }
        assert!(Instant::now() < until, "the marked design's reload did not run");
        std::thread::yield_now();
    }
    assert_ne!(goal.app.session.uid, before_uid, "the marked design kept its stale session");
    assert_eq!(solidcraft_engine::io::write_design(&goal.app.session.doc), installed);
    assert!(!ui::tickets::test_reload_closed(&goal.app, &rel),
        "the marker outlived its reload");
}

#[test]
fn a_dirty_design_keeps_its_reload_prompt_and_an_explicit_keep_releases_the_guard() {
    let mut goal = Goal::with_branches(&[]);
        goal.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    assert!(goal.app.session.is_dirty());
    ui::tickets::test_apply_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted {
            action: "dirty-reload".into(), paths: vec!["Box.sc".into()],
        },
    ]);
    ui::tickets::tick(&mut goal.app);
    assert!(ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root),
        "a dirty design's pending reload was dropped without an answer");
    assert_eq!(ui::tickets::test_reload_queue(&goal.app).len(), 1, "the discard question is shown");
    ui::tickets::test_answer_reload(&mut goal.app, false);
    goal.app.logic(&goal.ctx);
    assert!(!ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root),
        "an explicit keep did not release the pending-reload guard");
    assert!(goal.app.session.is_dirty(), "the kept edits remain unsaved");
    assert!(ui::save_job::start(&mut goal.app, "file.save", json!({})),
        "an explicit keep left the design unsavable");
    ui::save_job::tick(&mut goal.app, true);
}

#[test]
fn the_owner_checkout_probe_costs_one_bounded_spawn() {
    let goal = Goal::with_branches(&[]);
    let (blocker, spawns) = ui::tickets::test_checkout_probe_spawns(
        &goal.app, &goal.root, "refs/heads/main");
    assert!(blocker.is_none(), "the checked-out main is not blocked: {blocker:?}");
    assert_eq!(spawns, 1, "the owner-thread checkout probe used {spawns} Git spawns");
}

/// Write a changed Box design to A's Box.sc, returning its serialized bytes.
fn uiload(goal: &mut Goal, until: &Instant) {
    while !goal.app.file_load.idle() {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < *until, "a file load did not finish");
        std::thread::yield_now();
    }
}

fn write_changed_box(goal: &Goal, length: u32, width: u32, height: u32) -> Vec<u8> {
    let mut session = Session::default();
    session.execute("solid.box", &json!({"length": length, "width": width, "height": height})).unwrap();
    std::sync::Arc::make_mut(&mut session.doc).name = "Box".into();
    let bytes = solidcraft_engine::io::write_design(&session.doc);
    std::fs::write(goal.root.join("Box.sc"), &bytes).unwrap();
    bytes
}

/// Whether the status line or the kept messages ask the person to reopen a design by hand.
fn manual_reopen_instruction(app: &SolveApp) -> bool {
    app.status.as_ref().is_some_and(|(text, _, _)| text.contains("Reopen the design"))
        || app.messages.iter().any(|message| message.text.contains("Reopen the design"))
}

/// How many kept messages ask for that manual reopen.
fn manual_reopen_history(app: &SolveApp) -> usize {
    app.messages.iter().filter(|message| message.text.contains("Reopen the design")).count()
}

/// A second real project with its own Box.sc, written but not opened.
fn second_project_box(length: u32, width: u32, height: u32) -> (PathBuf, Vec<u8>, Temp) {
    let owner = Temp::new("goal-held");
    let root = owner.join("project");
    std::fs::create_dir(&root).unwrap();
    let out = std::process::Command::new("git").current_dir(&root).args(["init", "-qb", "main"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let git = Git::open(&root).unwrap();
    git.text(&["config", "user.name", "Held Project"]).unwrap();
    git.text(&["config", "user.email", "held@example.invalid"]).unwrap();
    let path = root.join("Box.sc");
    let mut session = Session::default();
    session.execute("solid.box", &json!({"length": length, "width": width, "height": height})).unwrap();
    std::sync::Arc::make_mut(&mut session.doc).name = "Box".into();
    let bytes = solidcraft_engine::io::write_design(&session.doc);
    std::fs::write(&path, &bytes).unwrap();
    intcad_project::project::attach(&path).unwrap();
    git.text(&["add", "-A"]).unwrap();
    git.text(&["commit", "-qm", "held"]).unwrap();
    (path, bytes, owner)
}

/// The uid of the open session whose file is `path`, or `None` when no tab holds it.
fn open_uid(app: &SolveApp, path: &std::path::Path) -> Option<u64> {
    ui::documents::open_sessions(app).into_iter()
        .find(|session| session.path.as_deref() == Some(path.to_string_lossy().as_ref()))
        .map(|session| session.uid)
}

/// Close the design's tab and reopen it through the File > Open dialog route (not the Files
/// tree), returning the uid of the reopened session.
fn close_and_reopen_by_dialog(goal: &mut Goal, path: &std::path::Path) -> u64 {
    let text = path.to_string_lossy().into_owned();
    let index = ui::documents::open_sessions(&goal.app).into_iter()
        .position(|session| session.path.as_deref() == Some(text.as_str()))
        .expect("the design is open before its tab is closed");
    ui::documents::close(&mut goal.app, index, true);
    assert_eq!(open_uid(&goal.app, path), None, "the closed design still has a tab");
    goal.app.open_path_async(&text);
    let until = Instant::now() + Duration::from_secs(20);
    uiload(goal, &until);
    open_uid(&goal.app, path).expect("the dialog reopened the design")
}

/// Open a clean design file in the goal's project as another tab.
fn open_project_tab(goal: &mut Goal, name: &str) -> (PathBuf, u64) {
    let path = goal.root.join(name);
    let mut session = Session::default();
    session.execute("solid.box", &json!({"length": 2, "width": 3, "height": 4})).unwrap();
    std::fs::write(&path, solidcraft_engine::io::write_design(&session.doc)).unwrap();
    session.path = Some(path.to_string_lossy().into_owned());
    session.mark_saved();
    let uid = session.uid;
    ui::documents::open_tab(&mut goal.app, session).unwrap();
    (path, uid)
}

#[test]
fn a_keep_is_only_for_one_install_and_the_next_install_prompts_again() {
    let mut goal = Goal::with_branches(&[]);
    let path = goal.root.join("Box.sc").to_string_lossy().into_owned();
    goal.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    let install1 = write_changed_box(&goal, 12, 7, 3);
    ui::tickets::test_apply_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted { action: "install-1".into(), paths: vec!["Box.sc".into()] },
    ]);
    ui::tickets::tick(&mut goal.app);
    assert_eq!(ui::tickets::test_reload_queue(&goal.app).len(), 1, "install 1 asks to reload");
    ui::tickets::test_answer_reload(&mut goal.app, false);
    goal.app.logic(&goal.ctx);
    assert!(!ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root));
    assert!(goal.app.session.is_dirty(), "Keep preserves the edits from install 1");
    // A tab opened between the two installs must be included in the next install's sessions.
    let (_, other_uid) = open_project_tab(&mut goal, "Other.sc");
    let install2 = write_changed_box(&goal, 14, 8, 4);
    assert_ne!(install1, install2);
    ui::tickets::test_apply_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted { action: "install-2".into(), paths: vec!["Box.sc".into()] },
    ]);
    // The tab opened between installs is explicitly closed by the person; that explicit
    // decision must settle its side while Box's install-2 prompt still requires an answer.
    let other_index = ui::documents::open_sessions(&goal.app).into_iter()
        .position(|session| session.path.as_deref() == Some(goal.root.join("Other.sc").to_string_lossy().as_ref()))
        .expect("the intervening tab is open");
    ui::documents::close(&mut goal.app, other_index, true);
    ui::tickets::tick(&mut goal.app);
    assert!(ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root),
        "install 2 was not guarded after install 1's Keep");
    assert_eq!(ui::tickets::test_reload_queue(&goal.app).len(), 1,
        "install 2 must ask again after install 1's Keep");
    assert!(ui::tickets::test_edit_blocked_path(&goal.app, &goal.root.join("Box.sc")),
        "a direct edit is not protected by install 2's pending reload");
    assert!(ui::tickets::test_edit_blocked_path(&goal.app, &goal.root.join("Other.sc")),
        "the tab opened between installs is not part of install 2's sessions");
    assert!(!ui::save_job::start(&mut goal.app, "file.save", json!({})),
        "a save overwrote install 2 after install 1's Keep");
    ui::tickets::test_answer_reload(&mut goal.app, true);
    let until = Instant::now() + Duration::from_secs(20);
    while !goal.app.file_load.idle() || ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root) {
        ui::tickets::tick(&mut goal.app);
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "install 2's reload did not settle");
        std::thread::yield_now();
    }
    assert_eq!(std::fs::read(&path).unwrap(), install2);
    let _ = other_uid;
}

#[test]
fn a_clean_sibling_reloads_once_while_a_dirty_prompt_remains() {
    let mut goal = Goal::with_branches(&[]);
        let (other_path, sibling_before) = open_project_tab(&mut goal, "Other.sc");
    // Measure the inactive clean sibling; dirty the active Box tab instead.
    ui::documents::switch(&mut goal.app, 0);
    assert_eq!(goal.app.session.path.as_deref(), Some(goal.root.join("Box.sc").to_string_lossy().as_ref()));
    goal.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    let sibling = ui::documents::open_sessions(&goal.app).into_iter()
        .find(|session| session.path.as_deref() == Some(other_path.to_string_lossy().as_ref()))
        .expect("the clean sibling is open");
    assert!(!sibling.is_dirty(), "the measured sibling must start clean");
    write_changed_box(&goal, 12, 7, 3);
    ui::tickets::test_apply_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted { action: "sibling".into(), paths: vec!["Box.sc".into()] },
    ]);
    ui::tickets::tick(&mut goal.app);
    let until = Instant::now() + Duration::from_secs(20);
    while !goal.app.file_load.idle() {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "the clean sibling did not reload");
        std::thread::yield_now();
    }
    assert_eq!(ui::tickets::test_reload_queue(&goal.app).len(), 1,
        "the dirty Box prompt is the only outstanding question");
    let sibling_uid = ui::documents::open_sessions(&goal.app).into_iter()
        .find(|session| session.path.as_deref() == Some(other_path.to_string_lossy().as_ref()))
        .map(|session| session.uid)
        .expect("the clean sibling is open");
    assert_ne!(sibling_uid, sibling_before, "the clean sibling reloaded exactly once");
    for _ in 0..3 {
        ui::tickets::tick(&mut goal.app);
        while !goal.app.file_load.idle() {
            goal.app.logic(&goal.ctx);
            assert!(Instant::now() < until, "the repeated tick did not settle");
            std::thread::yield_now();
        }
        let uid = ui::documents::open_sessions(&goal.app).into_iter()
            .find(|session| session.path.as_deref() == Some(other_path.to_string_lossy().as_ref()))
            .map(|session| session.uid);
        assert_eq!(uid, Some(sibling_uid), "the clean sibling was reloaded again while the dirty prompt remained");
    }
}

#[cfg(unix)]
#[test]
fn a_failed_reload_keeps_the_guard_and_does_not_retry_endlessly() {
    let mut goal = Goal::with_branches(&[]);
    let path = goal.root.join("Box.sc");
    let install = write_changed_box(&goal, 12, 7, 3);
    ui::tickets::test_apply_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted { action: "unreadable".into(), paths: vec!["Box.sc".into()] },
    ]);
    use std::os::unix::fs::PermissionsExt;
    let original_mode = std::fs::metadata(&path).unwrap().permissions();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
    ui::tickets::tick(&mut goal.app);
    let until = Instant::now() + Duration::from_secs(20);
    while !goal.app.file_load.idle() {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "the failing load never ended");
        std::thread::yield_now();
    }
    assert!(ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root),
        "a failed load was treated as a successful reload because the tab was absent");
    let installed = path.to_string_lossy().into_owned();
    assert!(!ui::save_job::start(&mut goal.app, "file.save_as",
        json!({"path": installed, "overwrite": true})),
        "Save As overwrote the installed bytes after the reload failed");
    assert!(!manual_reopen_instruction(&goal.app),
        "the first failed load asked for a manual reopen before its automatic retry");
    // One automatic retry is allowed, with a neutral state rather than the reopen instruction.
    ui::tickets::tick(&mut goal.app);
    assert!(!goal.app.file_load.idle(), "the failed reload did not start its one automatic retry");
    assert!(!manual_reopen_instruction(&goal.app),
        "the automatic retry was announced as failed before it ran");
    while !goal.app.file_load.idle() {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "the retrying load never ended");
        std::thread::yield_now();
    }
    // Only the second failure may ask the person to reopen the design, and only once.
    ui::tickets::tick(&mut goal.app);
    assert!(goal.app.status.as_ref().is_some_and(|(text, _, _)| text.contains("could not be reloaded")),
        "the second failed load did not publish the manual reopen instruction");
    assert_eq!(manual_reopen_history(&goal.app), 1,
        "the manual reopen instruction was kept more than once");
    goal.app.logic(&goal.ctx);
    ui::tickets::tick(&mut goal.app);
    assert!(!goal.app.file_load.busy(), "the failed reload retried endlessly");
    assert_eq!(manual_reopen_history(&goal.app), 1,
        "the manual reopen instruction was asked again on a later frame");
    assert!(ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root));
    std::fs::set_permissions(&path, original_mode).unwrap();
    ui::tickets::test_open_design(&mut goal.app, &path);
    while !goal.app.file_load.idle() {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "the reopened design did not load");
        std::thread::yield_now();
    }
    goal.app.logic(&goal.ctx);
    assert!(!ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root),
        "a manually reopened design did not clear the failed reload guard");
    assert_eq!(std::fs::read(&path).unwrap(), install);
}

#[cfg(unix)]
#[test]
fn a_successful_automatic_reload_never_asks_for_a_manual_reopen() {
    let mut goal = Goal::with_branches(&[]);
    let path = goal.root.join("Box.sc");
    let install = write_changed_box(&goal, 12, 7, 3);
    ui::tickets::test_apply_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted { action: "retry-succeeds".into(), paths: vec!["Box.sc".into()] },
    ]);
    use std::os::unix::fs::PermissionsExt;
    let original_mode = std::fs::metadata(&path).unwrap().permissions();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
    ui::tickets::tick(&mut goal.app);
    let until = Instant::now() + Duration::from_secs(20);
    while !goal.app.file_load.idle() {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "the first failing load never ended");
        std::thread::yield_now();
    }
    assert!(ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root),
        "the first failure released the guard");
    assert!(!manual_reopen_instruction(&goal.app),
        "the first failed load asked for a manual reopen before its automatic retry");
    // The retry can now read: the person repaired the file, so one automatic attempt must suffice.
    std::fs::set_permissions(&path, original_mode).unwrap();
    ui::tickets::tick(&mut goal.app);
    assert!(!goal.app.file_load.idle(), "the automatic retry did not start");
    assert!(!manual_reopen_instruction(&goal.app),
        "the automatic retry was announced as failed before it ran");
    while !goal.app.file_load.idle() {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "the successful retry never ended");
        std::thread::yield_now();
    }
    ui::tickets::tick(&mut goal.app);
    assert!(!ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root),
        "the successful retry left the reload guard");
    let reopened = ui::documents::open_sessions(&goal.app).into_iter()
        .find(|session| session.path.as_deref() == Some(path.to_string_lossy().as_ref()))
        .expect("the successful retry did not reopen the design");
    assert_eq!(solidcraft_engine::io::write_design(&reopened.doc), install);
    assert!(!manual_reopen_instruction(&goal.app),
        "a successful automatic reload left a manual reopen instruction in the status or messages");
    assert!(!ui::tickets::test_save_blocked(&goal.app, "file.save_as",
        &json!({"path": path.to_string_lossy(), "overwrite": true})),
        "a successful automatic reload left the design guarded");
    assert!(ui::save_job::start(&mut goal.app, "file.save", json!({})),
        "a successfully reloaded design cannot be saved");
    ui::save_job::tick(&mut goal.app, true);
}

#[test]
fn a_direct_file_tree_copy_waits_for_a_pending_reload() {
    let mut goal = Goal::with_branches(&[]);
        goal.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    write_changed_box(&goal, 12, 7, 3);
    ui::tickets::test_apply_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted { action: "copy-guard".into(), paths: vec!["Box.sc".into()] },
    ]);
    let error = ui::tickets::test_file_tree_save_copies(&mut goal.app, std::slice::from_ref(&goal.root))
        .expect_err("the file tree copied a design over a pending installed reload");
    assert!(error.contains("recording") || error.contains("Wait"), "{error}");
}

#[test]
fn a_real_file_save_handler_waits_for_a_publication() {
    let mut goal = Goal::new();
    goal.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    let publish = goal.start_publication();
    let before = std::fs::read(goal.root.join("Box.sc")).unwrap();
    ui::toolbar::save(&mut goal.app);
    assert!(goal.app.status.as_ref().is_some_and(|(text, _, _)| text.contains("recording")),
        "the real Save handler did not refuse while a publication owned the design");
    assert_eq!(std::fs::read(goal.root.join("Box.sc")).unwrap(), before,
        "the Save handler wrote the design file during publication");
    publish.send(()).unwrap();
    goal.settle_publication();
}

#[test]
fn a_publication_keeps_its_admitted_root_across_a_project_switch() {
    let mut goal = Goal::new();
    let publish = goal.start_publication();
    assert_publication_blocks_save_after_project_switch(goal, publish);
}

#[test]
fn a_review_on_another_fixture_cannot_consume_the_publication_stall() {
    let mut goal = Goal::new();
    let mut other = Goal::new();
    goal.prepare_confirmation();
    let review = other.request("review", "other-review");
    let publish = ui::tickets::test_stall_next_tickets_worker(&mut goal.app);

    // Both spawns take their test gate on the owner thread. Order the unrelated
    // review's spawn between arming A's gate and admitting A's publication.
    other.send(review).unwrap();
    goal.admit_publication();
    let deadline = Instant::now() + Duration::from_secs(15);
    while !ui::tickets::goal_completion_ready(&goal.app) && !ui::tickets::goal_completion_ready(&other.app) {
        assert!(Instant::now() < deadline, "neither worker completed while the publication stall was held");
        std::thread::yield_now();
    }
    let publication_completed = ui::tickets::goal_completion_ready(&goal.app);
    let other_review_completed = ui::tickets::goal_completion_ready(&other.app);
    eprintln!("Before releasing A's stall: A publication completed={publication_completed}; other review completed={other_review_completed}");
    assert_publication_blocks_save_after_project_switch(goal, publish);
    assert!(other_review_completed && !publication_completed, "A's stall was consumed by another fixture");
    other.settle();
}

fn assert_publication_blocks_save_after_project_switch(mut goal: Goal, publish: std::sync::mpsc::Sender<()>) {
    // A second project the window switches to while A's publication still runs.
    let root_b = Temp::new("goal-b");
    let out = std::process::Command::new("git").current_dir(&root_b).args(["init", "-qb", "main"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let git_b = Git::open(&root_b).unwrap();
    git_b.text(&["config", "user.name", "B Test"]).unwrap();
    git_b.text(&["config", "user.email", "b@example.invalid"]).unwrap();
    let path_b = root_b.join("Other.sc");
    let mut session_b = Session::default();
    session_b.execute("solid.box", &json!({"length": 2, "width": 3, "height": 4})).unwrap();
    std::fs::write(&path_b, solidcraft_engine::io::write_design(&session_b.doc)).unwrap();
    intcad_project::project::attach(&path_b).unwrap();
    git_b.text(&["add", "-A"]).unwrap();
    git_b.text(&["commit", "-qm", "b"]).unwrap();
    session_b.path = Some(path_b.to_string_lossy().into_owned());
    session_b.mark_saved();
    ui::documents::open_tab(&mut goal.app, session_b).unwrap();
    ui::documents::switch(&mut goal.app, 1);
    // Observe the switched project while the publication is still running.
    goal.web.logic(&mut goal.app, &goal.ctx);
    ui::tickets::test_force_next_goal_publication_uncertain(&goal.root);
    let before_a = std::fs::read(goal.root.join("Box.sc")).unwrap();
    assert!(!ui::save_job::start(&mut goal.app, "file.save_as",
        json!({"path": goal.root.join("Box.sc").to_string_lossy(), "overwrite": true})),
        "Save As wrote into A while A's publication owned it after the switch");
    assert_eq!(std::fs::read(goal.root.join("Box.sc")).unwrap(), before_a);
    publish.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while ui::tickets::goal_busy(&goal.app) {
        ui::tickets::poll_background(&mut goal.app, &goal.ctx);
        assert!(Instant::now() < deadline, "the publication did not reconcile after the switch");
        std::thread::yield_now();
    }
    assert!(ui::tickets::test_goal_held_at(&goal.app, &goal.root, "goal"),
        "A's uncertain hold was not keyed by the admitted root");
    assert!(!ui::tickets::test_goal_held_at(&goal.app, &root_b, "goal"),
        "B inherited A's uncertain hold");
}

#[test]
fn a_deferred_delivery_confirmation_waits_for_a_recovery_worker() {
    let (mut fixture, tip, _) = prepare_delivery(|_| {});
    let gate = ui::tickets::test_stall_next_recovery_worker();
    ui::tickets::test_start_recovery_worker(&mut fixture.app, &fixture.ctx).unwrap();
    assert!(ui::tickets::work_items_recovery_busy(&fixture.app));
    fixture.web.logic(&mut fixture.app, &fixture.ctx);
    fixture.web.finish_goal_frame(&mut fixture.app, &fixture.ctx);
    assert!(!ui::tickets::goal_publishing(&fixture.app),
        "a delivery publication was admitted while recovery owned the checkout");
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), tip);
    let state = fixture.state();
    assert_ne!(state["workItemsDeliveryChange"]["result"]["status"], "recorded", "{state}");
    gate.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while ui::tickets::work_items_recovery_busy(&fixture.app) {
        fixture.app.logic(&fixture.ctx);
        assert!(Instant::now() < deadline, "the recovery worker did not finish");
        std::thread::yield_now();
    }
    fixture.settle_publication();
}

#[test]
fn a_failed_checkout_probe_is_not_proof_the_target_is_unrelated() {
    let goal = Goal::new();
    let head = goal.root.join(".git").join("HEAD");
    let saved = goal.root.join(".git").join("HEAD.r16b");
    std::fs::rename(&head, &saved).unwrap();
    let blocker = ui::tickets::test_session_update_blocker(&goal.app, &goal.root, DELIVERY_REF);
    std::fs::rename(&saved, &head).unwrap();
    assert!(blocker.is_some(),
        "a failed checkout probe was treated as proof that the target is unrelated");
}

#[test]
fn a_publication_completes_on_the_always_run_path_on_the_assistant_page() {
    let (mut fixture, tip, _) = prepare_delivery(|_| {});
    let publish = ui::tickets::test_stall_next_tickets_worker(&mut fixture.app);
    let deadline = Instant::now() + Duration::from_secs(15);
    while !ui::tickets::goal_publishing(&fixture.app) {
        fixture.web.logic(&mut fixture.app, &fixture.ctx);
        fixture.web.finish_goal_frame(&mut fixture.app, &fixture.ctx);
        assert!(Instant::now() < deadline, "the owner never admitted the delivery publication");
        std::thread::yield_now();
    }
    let state = fixture.state();
    assert_eq!(state["workItemsOwned"], true);
    assert_eq!(state["workItemsOwnerReason"], "Wait for the delivery recording to finish.");
    for route in ["ticket_work_items_recovery_run", "ticket_work_items_record_retry", "ticket_work_items_record_now"] {
        let result = ui::tickets::receive(&mut fixture.app, &fixture.ctx,
            &json!({"type": route, "context": state["workItemsContext"], "activation": state["ticketActivation"]}).to_string());
        assert!(result.unwrap_err().contains("Wait"), "{route}");
    }
    fixture.web.page = super::Page::Assistant;
    fixture.app.home.open = true;
    publish.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while ui::tickets::goal_busy(&fixture.app) {
        ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
        assert!(Instant::now() < deadline,
            "a protected publication was not reaped on the always-run path");
        std::thread::yield_now();
    }
    let state = fixture.state();
    assert_eq!(state["workItemsDeliveryChange"]["result"]["status"], "recorded", "{state}");
    assert_ne!(fixture.git.resolve(DELIVERY_REF).unwrap(), tip);
    // A second poll must not reconcile the same completion again.
    ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
    assert!(!ui::tickets::goal_busy(&fixture.app));
}

#[test]
fn an_uncertain_publication_hold_survives_on_the_always_run_path() {
    let mut goal = Goal::new();
    ui::tickets::test_force_next_goal_publication_uncertain(&goal.root);
    let publish = goal.start_publication();
    goal.web.page = super::Page::Assistant;
    goal.app.home.open = true;
    publish.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while ui::tickets::goal_busy(&goal.app) {
        ui::tickets::poll_background(&mut goal.app, &goal.ctx);
        assert!(Instant::now() < deadline,
            "a protected publication was not reaped on the always-run path");
        std::thread::yield_now();
    }
    assert!(ui::tickets::test_goal_held_at(&goal.app, &goal.root, "goal"),
        "an uncertain publication lost its hold on the always-run path");
}

#[test]
fn a_disconnected_publication_worker_keeps_one_uncertain_hold() {
    let mut goal = Goal::new();
    ui::tickets::test_panic_next_publication_worker(&goal.root);
    let publish = goal.start_publication();
    goal.web.page = super::Page::Assistant;
    goal.app.home.open = true;
    publish.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while ui::tickets::goal_busy(&goal.app) {
        ui::tickets::poll_background(&mut goal.app, &goal.ctx);
        assert!(Instant::now() < deadline, "the stopped publication was not reaped");
        std::thread::yield_now();
    }
    assert!(ui::tickets::test_goal_held_at(&goal.app, &goal.root, "goal"),
        "a stopped publication lost its propose-and-recover hold");
    ui::tickets::poll_background(&mut goal.app, &goal.ctx);
    assert!(!ui::tickets::goal_busy(&goal.app), "the stopped publication was reconciled twice");
}

#[test]
fn a_save_waits_for_the_queued_delivery_reload() {
    let mut goal = Goal::with_branches(&[]);
    let path = goal.root.join("Box.sc").to_string_lossy().into_owned();
    ui::tickets::test_apply_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted { action: "r16b".into(), paths: vec![path.clone()] },
    ]);
    assert!(ui::tickets::test_reload_pending(&goal.app));
    let before = std::fs::read(&path).unwrap();
    ui::toolbar::save(&mut goal.app);
    assert!(goal.app.status.as_ref().is_some_and(|(text, _, _)| text.contains("recording")),
        "a save was allowed onto the stale model before its delivery reload");
    assert_eq!(std::fs::read(&path).unwrap(), before);
    ui::tickets::tick(&mut goal.app);
    let until = Instant::now() + Duration::from_secs(10);
    while !goal.app.file_load.idle() {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "the queued delivery reload did not finish");
        std::thread::yield_now();
    }
    assert!(!ui::tickets::test_reload_pending(&goal.app));
}

#[test]
fn tickets_goal_host_ready_worker_can_publish_in_the_still_visible_frame() {
    let mut goal = Goal::new();
    goal.prepare_confirmation();
    let (git, original) = (goal.git.clone(), goal.tip.clone());
    goal.frame(vec![], false, move |_| {
        assert_eq!(git.resolve(GOAL_REF).unwrap(), original, "logic must not publish before this frame lays out the rail");
    });
    goal.settle_publication();
    let tip = goal.git.resolve(GOAL_REF).unwrap();
    assert_ne!(tip, goal.tip);
    assert_eq!(goal.state()["workItemsGoal"]["publication"]["receipt"]["commit"], tip);
}

#[test]
fn tickets_goal_publication_runs_off_the_owner_after_admission_and_survives_closing_the_view() {
    let mut goal = Goal::new();
    let review = goal.request("review", "review");
    goal.post(review);
    goal.settle();
    let ready = goal.state()["workItemsGoal"]["review"].clone();
    let mut confirm = goal.request("confirm", "confirm");
    confirm["review"] = ready["id"].clone();
    confirm["tree"] = ready["tree"].clone();
    let prepare = ui::tickets::test_stall_next_tickets_worker(&mut goal.app);
    goal.post(confirm);
    assert_eq!(goal.state()["workItemsGoalBusy"], true, "the preparation worker was not admitted");
    assert_eq!(goal.git.resolve(GOAL_REF).unwrap(), goal.tip, "the worker must not publish while preparing");
    prepare.send(()).unwrap();
    goal.ready();
    let publish = ui::tickets::test_stall_next_tickets_worker(&mut goal.app);
    let deadline = Instant::now() + Duration::from_secs(15);
    while !ui::tickets::goal_publishing(&goal.app) {
        goal.web.logic(&mut goal.app, &goal.ctx);
        goal.web.finish_goal_frame(&mut goal.app, &goal.ctx);
        assert!(Instant::now() < deadline, "the owner never admitted the prepared publication");
        std::thread::yield_now();
    }
    let state = goal.state();
    assert_eq!(state["workItemsGoalBusy"], true, "the owner did not start a publication worker");
    assert_eq!(state["workItemsGoal"]["status"], "pending");
    let words = state["strings"]["workItemsGoalConfirming"].as_str().unwrap();
    assert!(words.contains("Recording"), "the page must say it is recording: {words}");
    assert_eq!(goal.git.resolve(GOAL_REF).unwrap(), goal.tip, "the owner published on its thread");
    let error = goal.app.run("solid.box", json!({"length": 1, "width": 1, "height": 1})).unwrap_err();
    assert!(error.contains("file operation is in progress"), "an admitted publication must gate design edits: {error}");
    goal.app.preferences.right_rail_open.clear();
    goal.frame(vec![], false, |_| {});
    assert_eq!(ui::tickets::goal_busy(&goal.app), true, "leaving the view lost the admitted publication");
    publish.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while ui::tickets::goal_busy(&goal.app) {
        ui::tickets::poll_goal(&mut goal.app, &goal.ctx);
        assert!(Instant::now() < deadline, "the admitted publication did not reconcile after the view closed");
        std::thread::yield_now();
    }
    assert_ne!(goal.git.resolve(GOAL_REF).unwrap(), goal.tip, "the admitted publication was lost");
}

#[test]
fn tickets_goal_confirm_with_saved_changes_names_recording_them_first() {
    for language in ["en", "zh"] {
        let (summary, next, record) = if language == "zh" {
            (
                "项目中存在已保存但尚未记录的更改。",
                "请使用“立即记录”记录这些已保存的更改，然后重试。",
                "立即记录",
            )
        } else {
            (
                "The project has saved changes that are not recorded yet.",
                "Use Record now to record the saved changes, then try again.",
                "Record now",
            )
        };
        let mut goal = Goal::new();
        goal.app.preferences.language = language.into();
        let review = goal.request("review", "review");
        goal.post(review);
        goal.settle();
        let reply = goal.state()["workItemsGoal"]["review"].clone();
        assert_eq!(reply["canConfirm"], true, "{language}: {reply}");
        assert_eq!(goal.state()["strings"]["workItemsRecordNow"], record, "{language}");

        // The person saved a changed design in the open checkout. The project is usable; the
        // change only has to be recorded before another write may start.
        let mut changed = Session::default();
        changed.execute("solid.box", &json!({"length": 9, "width": 4, "height": 3})).unwrap();
        std::fs::write(goal.root.join("Box.sc"), solidcraft_engine::io::write_design(&changed.doc)).unwrap();

        let mut confirm = goal.request("confirm", "confirm");
        confirm["review"] = reply["id"].clone();
        confirm["tree"] = reply["tree"].clone();
        goal.post(confirm.clone());
        goal.settle();
        let state = goal.state();
        let failure = &state["workItemsGoal"]["publication"];
        assert_eq!(failure["status"], "refused", "{language}: {state}");
        let error = &failure["error"];
        assert_eq!(error["situation"], "unrecorded_changes", "{language}: {state}");
        assert_eq!(error["action"], "record_now", "{language}: {state}");
        assert_eq!(error["summary"], summary, "{language}: {state}");
        assert_eq!(error["next"], next, "{language}: {state}");
        let details = error["details"].as_str().unwrap_or_else(|| panic!("{language}: {state}"));
        assert!(details.contains("save or recover checkout changes"), "{language}: {details}");
        assert!(details.contains("Box.sc"), "{language}: {details}");
        let unrecorded = &state["workItemsUnrecorded"];
        assert_eq!(state["workItemsCanComment"], true, "{language}: {state}");
        assert!(
            unrecorded["paths"].as_array().is_some_and(|paths| paths.iter().any(|path| path == "Box.sc")),
            "{language}: the Record now control is offered for the saved design: {state}"
        );
        assert_eq!(goal.git.resolve(GOAL_REF).unwrap(), goal.tip, "{language}: the refused confirmation wrote nothing");

        // Pressing the named control records the saved design, and the same write is then admitted.
        let mut close = confirm.clone();
        close["type"] = "ticket_work_items_goal_close".into();
        goal.post(close);
        let context = goal.state()["workItemsContext"].as_str().unwrap().to_string();
        goal.send(json!({"type": "ticket_work_items_record_now", "context": context})).unwrap();
        ui::save_job::tick_record(&mut goal.app, true);
        ui::tickets::tick(&mut goal.app);
        assert!(goal.git.status().unwrap().is_empty(), "{language}: Record now left the saved change unrecorded");

        let review = goal.request("review", "after-record");
        goal.post(review);
        goal.settle();
        let reply = goal.state()["workItemsGoal"]["review"].clone();
        assert_eq!(reply["canConfirm"], true, "{language}: {reply}");
        let mut confirm = goal.request("confirm", "after-record-confirm");
        confirm["review"] = reply["id"].clone();
        confirm["tree"] = reply["tree"].clone();
        goal.post(confirm);
        goal.settle();
        let state = goal.state();
        assert_eq!(state["workItemsGoal"]["publication"]["status"], "recorded", "{language}: {state}");
        assert_ne!(goal.git.resolve(GOAL_REF).unwrap(), goal.tip, "{language}: the admitted confirmation wrote the goal");
    }
}

#[test]
fn tickets_goal_confirm_with_other_changes_offers_no_record_now() {
    for language in ["en", "zh"] {
        let (summary, next) = if language == "zh" {
            (
                "项目文件夹中有 IntCAD 未做或无法从这里记录的更改。",
                "请在文件夹中完成或放回这些更改，然后重试。",
            )
        } else {
            (
                "The project folder has changes IntCAD did not make or cannot record from here.",
                "Finish or put back those changes in the folder, then try again.",
            )
        };
        let mut goal = Goal::new();
        goal.app.preferences.language = language.into();
        goal.prepare_confirmation();
        // An untracked note is not a saved design: Record now cannot record it.
        std::fs::write(goal.root.join("notes.txt"), b"not a design\n").unwrap();
        goal.settle();
        let state = goal.state();
        let failure = &state["workItemsGoal"]["publication"];
        assert_eq!(failure["status"], "refused", "{language}: {state}");
        let error = &failure["error"];
        assert_eq!(error["situation"], "other_project_changes", "{language}: {state}");
        assert_eq!(error["action"], "none", "{language}: {state}");
        assert_eq!(error["summary"], summary, "{language}: {state}");
        assert_eq!(error["next"], next, "{language}: {state}");
        let details = error["details"].as_str().unwrap_or_else(|| panic!("{language}: {state}"));
        assert!(details.contains("notes.txt"), "{language}: {details}");
        assert!(state["workItemsUnrecorded"]["paths"].as_array().is_some_and(|paths| paths.is_empty()),
            "{language}: an untracked note was offered for recording: {state}");
        assert_eq!(goal.git.resolve(GOAL_REF).unwrap(), goal.tip, "{language}: the refused confirmation wrote nothing");
    }
}

#[test]
fn tickets_goal_confirm_with_an_unfinished_merge_offers_no_record_now() {
    for language in ["en", "zh"] {
        let (summary, next) = if language == "zh" {
            (
                "项目文件夹处于由外部操作留下的未完成状态。",
                "请让管理此文件夹的人完成或撤销该操作，然后重试。",
            )
        } else {
            (
                "The project folder is in an unfinished state from outside IntCAD.",
                "Ask whoever manages the folder to finish or undo that operation, then try again.",
            )
        };
        let mut goal = Goal::new();
        goal.app.preferences.language = language.into();
        let base = goal.git.resolve("refs/heads/main").unwrap();
        let mut main_design = Session::default();
        main_design.execute("solid.box", &json!({"length": 7, "width": 5, "height": 2})).unwrap();
        let main_tree = goal.git.tree_from(Some(&base), &[("Box.sc".into(), Some(solidcraft_engine::io::write_design(&main_design.doc)))]).unwrap();
        let main_commit = goal.git.commit_object(&main_tree, &[base.clone()], "save on main\n").unwrap();
        goal.git.text(&["update-ref", "refs/heads/main", &main_commit]).unwrap();
        goal.git.text(&["reset", "--hard", "refs/heads/main"]).unwrap();
        let mut side_design = Session::default();
        side_design.execute("solid.box", &json!({"length": 11, "width": 3, "height": 4})).unwrap();
        let side_tree = goal.git.tree_from(Some(&base), &[("Box.sc".into(), Some(solidcraft_engine::io::write_design(&side_design.doc)))]).unwrap();
        let side = goal.git.commit_object(&side_tree, &[base], "change on the side\n").unwrap();
        goal.git.text(&["update-ref", "refs/heads/side", &side]).unwrap();

        goal.prepare_confirmation();
        let merge = goal.git.output(&["merge", "--no-edit", "side"]).unwrap();
        assert!(!merge.status.success(), "{language}: the side change did not conflict");
        assert!(goal.git.status().unwrap().iter().any(|entry| entry.code == "UU"), "{language}: no conflicted entry");
        goal.settle();
        let state = goal.state();
        let failure = &state["workItemsGoal"]["publication"];
        assert_eq!(failure["status"], "refused", "{language}: {state}");
        let error = &failure["error"];
        assert_eq!(error["situation"], "unfinished_project", "{language}: {state}");
        assert_eq!(error["action"], "none", "{language}: {state}");
        assert_eq!(error["summary"], summary, "{language}: {state}");
        assert_eq!(error["next"], next, "{language}: {state}");
        let details = error["details"].as_str().unwrap_or_else(|| panic!("{language}: {state}"));
        assert!(details.contains("UU Box.sc"), "{language}: {details}");
        assert_eq!(goal.git.resolve(GOAL_REF).unwrap(), goal.tip, "{language}: the refused confirmation wrote nothing");
        let _ = goal.git.output(&["merge", "--abort"]);
    }
}

#[test]
fn tickets_goal_host_request_capacity_cannot_evict_an_accepted_id() {
    let mut goal = Goal::new();
    let first = goal.request("history", "first");
    goal.post(first.clone());
    goal.settle();
    let mut close = first.clone();
    close["type"] = "ticket_work_items_goal_close".into();
    goal.post(close);
    for i in 1..512 {
        let mut request = first.clone();
        request["request"] = format!("invalid-pin-{i}").into();
        request["tip"] = "wrong pin".into();
        goal.post(request);
    }
    let full = goal.state()["workItemsGoal"].clone();
    let new = goal.request("history", "new-at-capacity");
    goal.post(new);
    goal.post(first.clone());
    let after = goal.state();
    assert_eq!(after["workItemsGoal"], full);
    assert_eq!(after["workItemsGoalBusy"], false);
    goal.report_page_ready();
    goal.post(first);
    assert_eq!(goal.state()["workItemsGoalBusy"], false, "old page token is still rejected");
    let fresh = goal.request("history", "first");
    goal.post(fresh);
    goal.settle();
    assert_eq!(goal.state()["workItemsGoal"]["status"], "history");
}

fn retired_request_cannot_replace_a_new_ready_review(operation: &str, terminal_status: &str) {
    let mut goal = Goal::new();
    let first = goal.request(operation, "first");
    goal.post(first.clone());
    goal.settle();
    assert_eq!(goal.state()["workItemsGoal"]["status"], terminal_status);
    let mut close = first.clone();
    close["type"] = "ticket_work_items_goal_close".into();
    goal.post(close);
    assert!(goal.state()["workItemsGoal"].is_null());
    let fresh = goal.request("review", "fresh");
    goal.post(fresh);
    goal.settle();
    let ready = goal.state()["workItemsGoal"].clone();
    assert_eq!(ready["status"], "ready");
    goal.post(first);
    let after = goal.state();
    assert_eq!(after["workItemsGoal"], ready, "late duplicate {operation} replaced the newer review");
    assert_eq!(after["workItemsGoalBusy"], false, "late duplicate {operation} started a worker");
}

#[test]
fn tickets_goal_host_retired_review_cannot_replace_a_new_ready_review() {
    retired_request_cannot_replace_a_new_ready_review("review", "ready");
}

#[test]
fn tickets_goal_host_retired_history_cannot_replace_a_new_ready_review() {
    retired_request_cannot_replace_a_new_ready_review("history", "history");
}

const DELIVERY_REF: &str = "refs/heads/main";

fn delivered_history() -> (Goal, Value) {
    use intcad_project::work_items::{actor, format::{self, Event}, integrate::Integration};
    let mut fixture = Goal::new();
    let git = fixture.git.clone();
    let base = git.resolve(DELIVERY_REF).unwrap();
    let actor = intcad_project::work_items::Actor::human("original").unwrap();
    let review = Integration::start(&fixture.root, GOAL_REF, "main").unwrap()
        .finish_review(Some("goal"), &actor, "review\n").unwrap();
    // These history fixtures need a recorded goal result, not the acceptance gate's verdict.
    // Record the same receipt the goal writer records for this candidate on the destination.
    let mut receipt = Event::new("delivery", actor.label().to_string(), None);
    receipt.extra = serde_json::from_value(json!({
        "actor_provenance": "reported_unverified", "source_ref": GOAL_REF, "item": "goal",
        "source": fixture.tip, "target_ref": DELIVERY_REF, "target": base,
        "candidate": review.tree, "decision": "approved",
    })).unwrap();
    let path = Item::event_path("goal", &format::new_id());
    let tree = git.tree_from(Some(&review.tree),
        &[(path, Some(format::event_bytes(&receipt).unwrap()))]).unwrap();
    let message = actor::attributed_message("Work Items: deliver goal to main", &actor).unwrap();
    let delivery = git.commit_object(&tree, &review.parents, &message).unwrap();
    git.text(&["update-ref", DELIVERY_REF, &delivery, &base]).unwrap();
    git.text(&["checkout", "--detach", &base]).unwrap();
    let context = fixture.state()["workItemsContext"].clone();
    fixture.post(json!({"type":"ticket_work_items_refresh","context":context}));
    fixture.post(json!({"type":"ticket_work_items_history_targets","context":context,"item":"goal"}));
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
        if fixture.state()["workItems"]["detail"]["historyTargets"]["status"] == "ready" { break; }
        assert!(Instant::now() < until, "branch picker did not complete: {}", fixture.state()["workItems"]);
        std::thread::yield_now();
    }
    fixture.post(json!({"type":"ticket_work_items_history_read","context":context,
        "item":"goal","target":DELIVERY_REF,"tip":delivery}));
    let history = loop {
        ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
        let history = fixture.state()["workItems"]["history"].clone();
        if history["status"] == "receipts" { break history; }
        assert!(Instant::now() < until, "receipt scan did not complete: {history}");
        std::thread::yield_now();
    };
    (fixture, history)
}

fn delivery_preview(fixture: &mut Goal, history: &Value) -> Value {
    let page = fixture.state()["workItemsGoalPage"].clone();
    let receipt = &history["receipts"][0];
    json!({"type":"ticket_work_items_delivery_change_preview", "page":page, "context":history["context"],
        "generation":history["generation"], "item":"goal","target":DELIVERY_REF,"tip":history["tip"],"request":"delivery-review",
        "commit":receipt["commit"],"receiptPath":receipt["path"],"change":{"operation":"undo"}})
}

fn prepare_delivery(before: impl FnOnce(&mut Goal)) -> (Goal, String, Value) {
    let (mut fixture, history) = delivered_history();
    before(&mut fixture);
    let preview = delivery_preview(&mut fixture, &history);
    let tip = preview["tip"].as_str().unwrap().to_owned();
    fixture.post(preview.clone());
    assert_eq!(fixture.state()["workItemsDeliveryChange"]["status"], "pending", "native preview was not admitted");
    fixture.settle();
    let state = fixture.state();
    assert_eq!(state["workItemsDeliveryChange"]["status"], "delivery_ready", "{state}");
    let view = &state["workItemsDeliveryChange"]["review"];
    assert_eq!(view["commit"], tip);
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), tip);
    let confirm = delivery_confirm(&preview, view);
    fixture.post(confirm.clone());
    fixture.ready();
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), tip, "worker must not publish");
    (fixture, tip, confirm)
}

fn delivery_confirm(preview: &Value, view: &Value) -> Value {
    let mut confirm = json!({"type":"ticket_work_items_delivery_change_confirm", "page":preview["page"], "context":preview["context"],
        "item":"goal","tip":preview["tip"],"request":"delivery-confirm","review":view["id"],"exclusive":true});
    if preview["change"]["operation"] == "undo" && view["parents"].as_array().unwrap().len() == 2 {
        confirm["mainline"] = 1.into();
    }
    confirm
}

/// Make the checked-out `main`'s next delivery carry a changed `Box.sc`, as the real comparison
/// review does. Returns the current and delivered design bytes.
fn change_goal_design(fixture: &mut Goal) -> (Vec<u8>, Vec<u8>) {
    let base = std::fs::read(fixture.root.join("Box.sc")).unwrap();
    let task = format!("refs/heads/task/{}", "goal");
    let task_tip = fixture.git.resolve(&task).unwrap();
    let mut changed = Session::default();
    changed.execute("solid.box", &json!({"length": 12, "width": 7, "height": 3})).unwrap();
    std::sync::Arc::make_mut(&mut changed.doc).name = "Box".into();
    let delivered = solidcraft_engine::io::write_design(&changed.doc);
    let tree = fixture.git.tree_from(Some(&task_tip), &[("Box.sc".into(), Some(delivered.clone()))]).unwrap();
    let source = fixture.git.commit_object(&tree, &[task_tip], "design change\n").unwrap();
    fixture.git.text(&["update-ref", &task, &source]).unwrap();
    fixture.tip = source;
    (base, delivered)
}

/// Reread the snapshot and keep the goal item selected, as opening the page does after a reload.
fn open_goal_page(fixture: &mut Goal) {
    let context = fixture.state()["workItemsContext"].clone();
    fixture.post(json!({"type":"ticket_work_items_refresh","context":context}));
    fixture.post(json!({"type":"ticket_work_items_open","context":context,"id":"goal"}));
    fixture.settle_read();
}

/// Run the real formal delivery comparison into the checked-out `main`. Returns the delivery
/// commit, its receipt path, and the current and delivered design bytes.
fn deliver_checked_out_change(fixture: &mut Goal) -> (String, String, Vec<u8>, Vec<u8>) {
    let (base, delivered) = change_goal_design(fixture);
    let confirm = prepare_notice_comparison(fixture, DELIVERY_REF);
    fixture.send(confirm).unwrap();
    let state = fixture.state();
    let delivery = &state["workItems"]["comparison"]["delivery"];
    let commit = delivery["commit"].as_str().unwrap_or_else(|| panic!("the delivery recorded: {state}")).to_string();
    let receipt = delivery["receipt"].as_str().unwrap_or_else(|| panic!("the delivery receipt exists: {state}")).to_string();
    (commit, receipt, base, delivered)
}

fn prepare_notice_comparison(fixture: &mut Goal, target: &str) -> Value {
    use_non_goal_delivery_item(fixture);
    prepare_formal_comparison(fixture, target)
}

fn use_non_goal_delivery_item(fixture: &mut Goal) {
    // Exercise the foundation comparison writer with a non-goal Work Item.
    let tip = fixture.git.resolve(GOAL_REF).unwrap();
    let path = Item::path("goal");
    let mut item = format::parse_item(&fixture.git.blob(&tip, &path).unwrap().unwrap()).unwrap();
    if item.kind == "ticket" { return; }
    item.kind = "ticket".into();
    item.links.clear();
    item.extra.clear();
    let tree = fixture.git.tree_from(Some(&tip), &[(path, Some(format::item_bytes(&item).unwrap()))]).unwrap();
    let commit = fixture.git.commit_object(&tree, &[tip.clone()], "Use a ticket for the comparison fixture").unwrap();
    fixture.git.text(&["update-ref", GOAL_REF, &commit, &tip]).unwrap();
    fixture.tip = commit;
}

fn prepare_formal_comparison(fixture: &mut Goal, target: &str) -> Value {
    open_goal_page(fixture);
    let state = fixture.state();
    let context = state["workItemsContext"].as_str().unwrap().to_string();
    let tip = fixture.git.resolve(target).unwrap();
    fixture.send(json!({"type":"ticket_work_items_delivery_open","context":context,"target":target,"targetTip":tip})).unwrap();
    let state = fixture.state();
    let comparison = state["workItems"]["comparison"]["id"].as_str().unwrap().to_string();
    fixture.send(json!({"type":"ticket_work_items_compare_prepare","context":context,"comparison":comparison})).unwrap();
    let state = fixture.state();
    let candidate = state["workItems"]["comparison"]["candidate"]["tree"].as_str()
        .unwrap_or_else(|| panic!("the checked-out delivery candidate is ready: {state}")).to_string();
    json!({"type":"ticket_work_items_delivery_confirm","context":context,"comparison":comparison,"targetTip":tip,"tree":candidate})
}

/// The design bytes the checked-out branch names now, as the reloaded session must hold them.
fn head_design_bytes(fixture: &Goal) -> Vec<u8> {
    let output = std::process::Command::new("git").current_dir(&fixture.root)
        .args(["show", "HEAD:Box.sc"]).output().unwrap();
    assert!(output.status.success(), "git show HEAD:Box.sc: {}", String::from_utf8_lossy(&output.stderr));
    output.stdout
}

/// Compare a reloaded design to installed bytes as geometry and parameters, ignoring the top-level
/// name: the window names an opened design after its file, while the container may store another.
fn assert_design_matches(fixture: &Goal, expected: &[u8]) {
    let expected = solidcraft_engine::io::read_design(expected).expect("a readable installed design");
    let mut actual = (*fixture.app.session.doc).clone();
    actual.name.clone_from(&expected.name);
    assert_eq!(solidcraft_engine::io::write_design(&actual), solidcraft_engine::io::write_design(&expected),
        "the reloaded design does not match the installed one");
}

/// Drive the production reload pump and the app's real file load until the installed design is open.
fn settle_delivery_reload(fixture: &mut Goal) {
    let until = Instant::now() + Duration::from_secs(20);
    while ui::tickets::test_reload_pending(&fixture.app) || !fixture.app.file_load.idle() {
        ui::tickets::tick(&mut fixture.app);
        fixture.app.logic(&fixture.ctx);
        assert!(Instant::now() < until, "the delivered design did not reload");
        std::thread::yield_now();
    }
}

/// Read the delivery receipts at a selected local branch tip through the page's own routes.
fn open_goal_history(fixture: &mut Goal, tip: &str) -> Value {
    open_goal_page(fixture);
    let context = fixture.state()["workItemsContext"].clone();
    fixture.post(json!({"type":"ticket_work_items_history_targets","context":context,"item":"goal"}));
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
        if fixture.state()["workItems"]["detail"]["historyTargets"]["status"] == "ready" { break; }
        assert!(Instant::now() < until, "the history branch choices did not load: {}", fixture.state()["workItems"]);
        std::thread::yield_now();
    }
    fixture.post(json!({"type":"ticket_work_items_history_read","context":context,"item":"goal","target":DELIVERY_REF,"tip":tip}));
    loop {
        ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
        let history = fixture.state()["workItems"]["history"].clone();
        if history["status"] == "receipts" { return history; }
        assert!(Instant::now() < until, "the receipt scan did not complete: {history}");
        std::thread::yield_now();
    }
}

/// The delivery-change preview for restoring `Box.sc` to the version before the delivery.
fn restore_preview(fixture: &mut Goal, history: &Value) -> Value {
    let page = fixture.state()["workItemsGoalPage"].clone();
    let receipt = &history["receipts"][0];
    json!({"type":"ticket_work_items_delivery_change_preview", "page":page, "context":history["context"],
        "generation":history["generation"], "item":"goal","target":DELIVERY_REF,"tip":history["tip"],"request":"delivery-restore",
        "commit":receipt["commit"],"receiptPath":receipt["path"],
        "change":{"operation":"restore","version":"target_parent","path":"Box.sc"}})
}

/// Run one delivery-change confirmation through the page and settle its publication.
fn confirm_delivery_change(fixture: &mut Goal, preview: Value) {
    prepare_notice_change(fixture, preview);
    fixture.settle();
}

fn prepare_notice_change(fixture: &mut Goal, preview: Value) {
    submit_notice_change(fixture, preview);
    fixture.ready();
}

fn submit_notice_change(fixture: &mut Goal, preview: Value) {
    fixture.post(preview.clone());
    assert_eq!(fixture.state()["workItemsDeliveryChange"]["status"], "pending", "native preview was not admitted");
    fixture.settle();
    let state = fixture.state();
    let view = state["workItemsDeliveryChange"]["review"].clone();
    fixture.post(delivery_confirm(&preview, &view));
}

/// Open a second real project with `Box.sc` and make it the active tab.
fn open_second_project(app: &mut SolveApp) -> (PathBuf, u64, Temp) {
    let owner = Temp::new("goal-second");
    let root = owner.join("project");
    std::fs::create_dir(&root).unwrap();
    let out = std::process::Command::new("git").current_dir(&root).args(["init", "-qb", "main"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let git = Git::open(&root).unwrap();
    git.text(&["config", "user.name", "Second Project"]).unwrap();
    git.text(&["config", "user.email", "second@example.invalid"]).unwrap();
    let path = root.join("Box.sc");
    let mut session = Session::default();
    session.execute("solid.box", &json!({"length": 2, "width": 3, "height": 4})).unwrap();
    std::fs::write(&path, solidcraft_engine::io::write_design(&session.doc)).unwrap();
    intcad_project::project::attach(&path).unwrap();
    git.text(&["add", "-A"]).unwrap();
    git.text(&["commit", "-qm", "second"]).unwrap();
    session.path = Some(path.to_string_lossy().into_owned());
    session.mark_saved();
    let uid = session.uid;
    ui::documents::open_tab(app, session).unwrap();
    let index = ui::documents::open_sessions(app).len() - 1;
    ui::documents::switch(app, index);
    (root, uid, owner)
}

fn snapshot_open(fixture: &mut Goal, history: &Value, request: &str) -> Value {
    json!({"type":"ticket_work_items_snapshot_open", "page":fixture.state()["workItemsGoalPage"], "context":history["context"],
        "item":"goal", "generation":history["generation"], "commit":history["receipts"][0]["commit"],
        "receiptPath":history["receipts"][0]["path"], "request":request})
}

fn snapshot_model(open: &Value, inventory: &Value, path: &str, request: &str) -> Value {
    json!({"type":"ticket_work_items_snapshot_model", "page":open["page"], "context":open["context"],
        "snapshot":inventory["id"], "path":path, "request":request})
}

fn assert_snapshot_refusal(state: &Value, action: &Value, status: &str) {
    let reply = state["workItemsSnapshotRefusals"].as_array().unwrap().iter()
        .find(|reply| reply["request"] == action["request"]).expect("correlated snapshot refusal");
    assert_eq!(reply["page"], action["page"]);
    assert_eq!(reply["request"], action["request"]);
    assert_eq!(reply["snapshot"], action["snapshot"]);
    assert_eq!(reply["status"], status);
}

#[test]
fn tickets_snapshot_host_refresh_retires_ready_or_working_snapshot_without_releasing_the_worker_or_ids() {
    for phase in ["ready", "inventory", "model"] {
        let (mut fixture, history) = delivered_history();
        let open = snapshot_open(&mut fixture, &history, "inventory");
        fixture.post(open.clone());
        if phase == "inventory" {
            assert_eq!(fixture.state()["workItemsSnapshot"]["status"], "pending");
        } else {
            settle_snapshot(&mut fixture);
            let ready = fixture.state();
            assert_eq!(ready["workItemsSnapshot"]["status"], "ready");
            if phase == "model" {
                fixture.post(snapshot_model(&open, &ready["workItemsSnapshot"]["view"]["request"], "Box.sc", "model"));
                assert_eq!(fixture.state()["workItemsSnapshot"]["model"]["status"], "pending");
            }
        }
        fixture.post(json!({"type":"ticket_work_items_refresh","context":"obsolete","ask":1}));
        assert!(!fixture.state()["workItemsSnapshot"].is_null(), "refused Refresh must not dismiss the snapshot");
        fixture.post(json!({"type":"ticket_work_items_refresh","context":open["context"],"ask":2}));
        let refreshed = fixture.state();
        assert_eq!(refreshed["workItemsGoalPage"], open["page"]);
        assert_eq!(refreshed["workItemsContext"], open["context"]);
        assert_eq!(refreshed["answered"].as_array().unwrap().last().unwrap()["ok"], true);
        assert!(refreshed["workItems"]["history"].is_null());
        assert!(refreshed["workItemsSnapshot"].is_null(), "Refresh kept invalid ownership");
        assert_eq!(refreshed["workItemsSnapshotBusy"], phase != "ready", "Refresh must not release a still-owned worker");
        fixture.post(open.clone());
        assert_eq!(fixture.state()["workItemsSnapshotRefusals"], json!([]), "Refresh allowed the retired ID to replay");
        settle_snapshot(&mut fixture);
        assert!(fixture.state()["workItemsSnapshot"].is_null(), "late completion revived ownership");
        let mut obsolete = open.clone();
        obsolete["request"] = "new-request-old-history".into();
        fixture.post(obsolete.clone());
        let stale = fixture.state();
        assert_snapshot_refusal(&stale, &obsolete, "stale");
        assert!(stale["workItemsSnapshot"].is_null());
        let review = fixture.request("review", "after-refresh");
        fixture.post(review);
        fixture.settle();
        let review = fixture.state()["workItemsGoal"].clone();
        assert_eq!(review["status"], "ready");
        fixture.post(json!({"type":"ticket_work_items_refresh","context":open["context"],"ask":3}));
        assert_eq!(fixture.state()["workItemsGoal"], review, "same-context Refresh must preserve the unchanged goal review");
    }
}

#[test]
fn tickets_snapshot_host_late_open_cannot_take_ownership_from_a_ready_review() {
    for delivery in [false, true] {
        let (mut fixture, history) = delivered_history();
        let open = snapshot_open(&mut fixture, &history, "late-open");
        let preview = if delivery { delivery_preview(&mut fixture, &history) } else { fixture.request("review", "goal-ready") };
        fixture.post(preview.clone());
        fixture.settle();
        let key = if delivery { "workItemsDeliveryChange" } else { "workItemsGoal" };
        let ready = fixture.state()[key].clone();
        assert_eq!(ready["status"], if delivery { "delivery_ready" } else { "ready" });
        fixture.post(open.clone());
        let refused = fixture.state();
        assert_snapshot_refusal(&refused, &open, "busy");
        assert_eq!(refused[key], ready, "late Open replaced the actionable review");
        assert!(refused["workItemsSnapshot"].is_null(), "refusal became ownership");
        assert_eq!(refused["workItemsSnapshotBusy"], false);
        let confirm = if delivery { delivery_confirm(&preview, &ready["review"]) } else {
            let mut confirm = fixture.request("confirm", "goal-confirm");
            confirm["review"] = ready["review"]["id"].clone();
            confirm["tree"] = ready["review"]["tree"].clone();
            confirm
        };
        fixture.post(confirm);
        assert_eq!(fixture.state()["workItemsGoalBusy"], true);
        fixture.ready();
        fixture.frame(vec![], false, |_| {});
        fixture.settle_publication();
        if delivery {
            assert_eq!(fixture.state()[key]["result"]["status"], "recorded");
        } else {
            assert_eq!(fixture.state()[key]["publication"]["status"], "recorded");
        }
    }
}

#[test]
fn tickets_snapshot_host_late_review_cannot_take_ownership_from_a_ready_snapshot() {
    for delivery in [false, true] {
        let (mut fixture, history) = delivered_history();
        let open = snapshot_open(&mut fixture, &history, "inventory");
        fixture.post(open.clone());
        settle_snapshot(&mut fixture);
        let ready = fixture.state();
        let owner = &ready["workItemsSnapshot"];
        assert_eq!(owner["status"], "ready");
        assert_eq!(ready["workItemsSnapshotBusy"], false);

        let late = if delivery { delivery_preview(&mut fixture, &history) } else { fixture.request("review", "late-review") };
        let key = if delivery { "workItemsDeliveryChange" } else { "workItemsGoal" };
        fixture.post(late.clone());
        let refused = fixture.state();
        assert!(refused[key].is_null(), "late review created an owner-like reply: {}", refused[key]);
        assert_eq!(refused["workItemsGoalBusy"], false);
        assert_eq!(refused["workItemsSnapshot"], *owner);
        let close_review = if delivery { "ticket_work_items_delivery_change_close" } else { "ticket_work_items_goal_close" };
        let mut late_close = late.clone();
        late_close["type"] = close_review.into();
        fixture.post(late_close.clone());
        assert_eq!(fixture.state()["workItemsSnapshot"], *owner);

        let pin = &owner["view"]["request"];
        fixture.post(snapshot_model(&open, pin, "Box.sc", "still-owns-model"));
        assert_eq!(fixture.state()["workItemsSnapshot"]["model"]["status"], "pending");
        settle_snapshot(&mut fixture);
        let model = fixture.state()["workItemsSnapshot"]["model"].clone();
        assert_eq!(model["pin"]["snapshot"], *pin);
        assert!(matches!(model["status"].as_str(), Some("ready" | "render_failed")), "{model}");

        fixture.post(json!({"type":"ticket_work_items_snapshot_close","page":open["page"],"context":open["context"],"snapshot":open["request"]}));
        assert!(fixture.state()["workItemsSnapshot"].is_null());
        fixture.post(late.clone());
        assert_eq!(fixture.state()["workItemsGoalBusy"], false, "refused review ID was not retired");
        let mut fresh = late;
        fresh["request"] = "fresh-review".into();
        fixture.post(fresh.clone());
        assert_eq!(fixture.state()[key]["status"], "pending");
        fixture.settle();
        let review = fixture.state()[key].clone();
        assert_eq!(review["status"], if delivery { "delivery_ready" } else { "ready" });
        fixture.post(late_close);
        assert_eq!(fixture.state()[key], review, "late Close dismissed the fresh review");
        fresh["type"] = close_review.into();
        fixture.post(fresh);
        assert!(fixture.state()[key].is_null(), "matching Close did not dismiss the fresh review");
    }
}

#[test]
fn tickets_snapshot_host_second_open_cannot_replace_a_ready_idle_snapshot() {
    let (mut fixture, history) = delivered_history();
    let original = snapshot_open(&mut fixture, &history, "original");
    fixture.post(original.clone());
    settle_snapshot(&mut fixture);
    let ready = fixture.state();
    let owner = &ready["workItemsSnapshot"];
    assert_eq!(owner["status"], "ready");
    assert_eq!(ready["workItemsSnapshotBusy"], false);

    let competing = snapshot_open(&mut fixture, &history, "competing");
    fixture.post(competing.clone());
    let refused = fixture.state();
    assert_eq!(refused["workItemsSnapshot"], *owner, "an idle worker slot did not grant replacement authority");
    assert_eq!(refused["workItemsSnapshotBusy"], false);
    assert_snapshot_refusal(&refused, &competing, "busy");
    let close = |open: &Value| json!({"type":"ticket_work_items_snapshot_close","page":open["page"],"context":open["context"],"snapshot":open["request"]});
    fixture.post(close(&competing));
    assert_eq!(fixture.state()["workItemsSnapshot"], *owner);
    fixture.post(close(&original));
    assert!(fixture.state()["workItemsSnapshot"].is_null(), "original owner's Close was lost");
    fixture.post(competing);
    assert!(fixture.state()["workItemsSnapshot"].is_null(), "an old refused request replayed after Close");

    let fresh = snapshot_open(&mut fixture, &history, "fresh");
    fixture.post(fresh.clone());
    assert_eq!(fixture.state()["workItemsSnapshot"]["status"], "pending");
    settle_snapshot(&mut fixture);
    let new_owner = fixture.state()["workItemsSnapshot"].clone();
    assert_eq!(new_owner["status"], "ready");
    assert_ne!(new_owner["view"]["request"]["id"], owner["view"]["request"]["id"]);
    fixture.post(close(&original));
    assert_eq!(fixture.state()["workItemsSnapshot"], new_owner);
    fixture.post(close(&fresh));
    assert!(fixture.state()["workItemsSnapshot"].is_null());
}

#[test]
fn tickets_snapshot_host_capacity_refuses_both_operations_without_evicting_ids_or_ownership() {
    let (mut fixture, history) = delivered_history();
    let open = snapshot_open(&mut fixture, &history, "inventory");
    fixture.post(open.clone());
    settle_snapshot(&mut fixture);
    let active = fixture.state()["workItemsSnapshot"].clone();
    assert_eq!(active["status"], "ready");
    let pin = &active["view"]["request"];
    for i in 1..512 {
        let invalid = snapshot_model(&open, pin, "not-listed.sc", &format!("invalid-model-{i}"));
        fixture.post(invalid);
    }
    let full_open = snapshot_open(&mut fixture, &history, "inventory-over-capacity");
    fixture.post(full_open.clone());
    let full = fixture.state();
    assert_snapshot_refusal(&full, &full_open, "request_limit");
    assert_eq!(full["workItemsSnapshot"]["view"], active["view"]);
    let full_model = snapshot_model(&open, pin, "Box.sc", "model-over-capacity");
    fixture.post(full_model.clone());
    let full = fixture.state();
    assert_snapshot_refusal(&full, &full_model, "request_limit");
    assert_eq!(full["workItemsSnapshotBusy"], false);
    fixture.post(open.clone());
    fixture.post(snapshot_model(&open, pin, "Box.sc", "invalid-model-1"));
    let replay = fixture.state();
    assert_eq!(replay["workItemsSnapshotRefusals"], full["workItemsSnapshotRefusals"], "a retained ID must remain retired at capacity");
    assert_eq!(replay["workItemsSnapshot"], full["workItemsSnapshot"]);
    fixture.report_page_ready();
    let fresh = snapshot_open(&mut fixture, &history, "inventory");
    fixture.post(fresh);
    settle_snapshot(&mut fixture);
    assert_eq!(fixture.state()["workItemsSnapshot"]["status"], "ready");
}

#[test]
fn tickets_snapshot_host_replayed_capacity_refusal_cannot_displace_newer_request_in_same_inbox() {
    let (mut fixture, history) = delivered_history();
    let stale = snapshot_open(&mut fixture, &history, "fill");
    for i in 0..512 {
        let mut action = stale.clone();
        action["request"] = format!("fill-{i}").into();
        action["generation"] = "obsolete".into();
        fixture.post(action);
    }
    let a = snapshot_open(&mut fixture, &history, "limit-a");
    let b = snapshot_open(&mut fixture, &history, "limit-b");
    let close_a = json!({"type":"ticket_work_items_snapshot_close","page":a["page"],"context":a["context"],"snapshot":a["request"]});
    // All four requests reach the host before its next page_state packet.
    fixture.web.inbox.borrow_mut().extend([a.clone(), close_a, b.clone(), a.clone()].map(|v| v.to_string()));
    fixture.web.logic(&mut fixture.app, &fixture.ctx);
    let state = fixture.state();
    assert_snapshot_refusal(&state, &b, "request_limit");
    assert_snapshot_refusal(&state, &a, "request_limit");
    assert!(state["workItemsSnapshot"].is_null());
    assert_eq!(state["workItemsSnapshotBusy"], false);

    for i in 0..128 {
        let mut action = b.clone();
        action["request"] = format!("overflow-{i}").into();
        fixture.post(action);
    }
    let overflow = fixture.state();
    assert_eq!(overflow["workItemsSnapshotRefusalOverflow"], true);
    let retained = overflow["workItemsSnapshotRefusals"].as_array().unwrap();
    assert_eq!(retained.len(), 512 + 16);
    assert!(retained.iter().any(|r| r["request"] == a["request"]));
    assert!(retained.iter().any(|r| r["request"] == b["request"]));
    fixture.report_page_ready();
    assert_eq!(fixture.state()["workItemsSnapshotRefusalOverflow"], false);
}

#[test]
fn tickets_delivery_host_rejects_undocumented_goal_delivery_aliases() {
    let (mut fixture, history) = delivered_history();
    let preview = delivery_preview(&mut fixture, &history);
    let mut alias = preview.clone();
    alias["type"] = "ticket_work_items_goal_delivery_preview".into();
    fixture.post(alias);
    let result = fixture.state();
    assert_eq!(result["workItemsGoalBusy"], false, "alias started a worker");
    assert!(result["workItemsDeliveryChange"].is_null(), "alias changed the review");
    fixture.post(preview.clone()); // Same ID: the alias must not have consumed it.
    fixture.settle();
    let ready = fixture.state()["workItemsDeliveryChange"].clone();
    assert_eq!(ready["status"], "delivery_ready");
    let mut close = preview.clone();
    close["type"] = "ticket_work_items_goal_delivery_close".into();
    fixture.post(close);
    assert_eq!(fixture.state()["workItemsDeliveryChange"], ready, "close alias dismissed the review");
    let confirm = delivery_confirm(&preview, &ready["review"]);
    let mut alias = confirm.clone();
    alias["type"] = "ticket_work_items_goal_delivery_confirm".into();
    fixture.post(alias);
    assert_eq!(fixture.state()["workItemsGoalBusy"], false, "confirm alias started a worker");
    assert_eq!(fixture.state()["workItemsDeliveryChange"], ready, "confirm alias consumed the review");
    fixture.frame(vec![], false, |_| {});
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), preview["tip"]);
    fixture.post(confirm); // Same ID and review remain usable on the documented route.
    fixture.ready();
    fixture.frame(vec![], false, |_| {});
    fixture.settle_publication();
    assert_eq!(fixture.state()["workItemsDeliveryChange"]["result"]["status"], "recorded");
}

#[test]
fn tickets_snapshot_host_keeps_open_design_save_and_assistant_target_live() {
    use ui::agent_chat::skill::{Binding, Skill, SkillSupport};
    // Optional isolated run; the default host test needs neither a window nor
    // a renderer. Do not install a process-wide GPU during ordinary tests.
    let require_gpu = std::env::var_os("INTCAD_TEST_SNAPSHOT_GPU").is_some();
    if require_gpu {
        let renderer = solidcraft_gpu::capture::shared().expect("headless GPU capture requested");
        eprintln!("headless snapshot capture renderer: {}", renderer.renderer());
        solidcraft_engine::capture::install(std::sync::Arc::new(move |scene, camera, width, height| {
            renderer.rgba(scene, camera, width, height)
                .map(|rgba| solidcraft_engine::capture::Picture { rgba, renderer: renderer.renderer() })
                .map_err(|error| error.to_string())
        }));
    }
    let (mut fixture, history) = delivered_history();
    let live_path = fixture.root.join("Box.sc");
    let live_path = live_path.to_str().unwrap();
    // Open through the real SolveApp file path, not by swapping a Panel or session.
    fixture.app.session.path = None;
    fixture.app.open_path(live_path).unwrap();
    fixture.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    let stamp = fixture.app.session.document_stamp();
    let live_design = solidcraft_engine::io::write_design(&fixture.app.session.design());
    let open_docs = ui::documents::open_sessions(&fixture.app).len();
    let head = fixture.git.resolve("HEAD").unwrap();
    let file_before = std::fs::read(live_path).unwrap();
    fixture.app.agent_chat.skill_binding = Some(Binding::new(
        Skill::Anatomy, stamp.document_id.clone(), stamp.revision, "test-model", "test-connection", vec!["sphere".into()], SkillSupport::Supported,
    ));
    fixture.app.agent_chat.input = "Keep this live draft".into();
    fixture.app.account = ui::account::State::default();
    fixture.frame(vec![], false, |_| {});
    let state = fixture.state();
    assert_eq!(state["workItemsCanComment"], false);
    let page = &state["workItemsGoalPage"];
    let context = &state["workItemsContext"];
    let receipt = &history["receipts"][0];
    let open = json!({"type":"ticket_work_items_snapshot_open","page":page,"context":context,"item":"goal",
        "generation":history["generation"],"commit":receipt["commit"],"receiptPath":receipt["path"],"request":"inventory"});
    let mut wrong = open.clone();
    wrong["request"] = "not-a-receipt".into();
    wrong["receiptPath"] = "Box.sc".into();
    fixture.post(wrong.clone());
    assert_snapshot_refusal(&fixture.state(), &wrong, "refused");
    assert_eq!(fixture.state()["workItemsSnapshotBusy"], false);
    fixture.post(open.clone());
    let pending = fixture.state()["workItemsSnapshot"].clone();
    assert_eq!(pending["status"], "pending");
    let mut overlap = open.clone();
    overlap["request"] = "overlap".into();
    fixture.post(overlap.clone());
    let overlapped = fixture.state();
    assert_snapshot_refusal(&overlapped, &overlap, "busy");
    assert_eq!(overlapped["workItemsSnapshot"], pending, "a second request displaced the running inventory");
    settle_snapshot(&mut fixture);
    let view = fixture.state()["workItemsSnapshot"]["view"].clone();
    assert_eq!(view["definition"]["title"], "Bounded volume");
    assert!(view["activity"].as_array().unwrap().iter().any(|entry| entry["event"]["type"] == "delivery"));
    let pin = &view["request"];
    assert_eq!(pin, &pending["pin"]);
    assert_eq!(pin["commit"], receipt["commit"]);
    assert_eq!(view["models"][0]["path"], "Box.sc");
    let mut model = json!({"type":"ticket_work_items_snapshot_model","page":page,"context":context,
        "snapshot":pin["id"],"path":"Box.sc","request":"model"});
    let mut wrong_model = model.clone();
    wrong_model["snapshot"] = "other-native-id".into();
    fixture.post(wrong_model);
    assert!(fixture.state()["workItemsSnapshot"]["model"].is_null());
    fixture.post(model.clone());
    let pending_model = fixture.state()["workItemsSnapshot"]["model"].clone();
    assert_eq!(pending_model["status"], "pending");
    fixture.post(json!({"type":"ticket_work_items_snapshot_close","page":page,"context":"obsolete","snapshot":"inventory"}));
    assert_eq!(fixture.state()["workItemsSnapshot"]["model"], pending_model, "obsolete context closed the live request");
    settle_snapshot(&mut fixture);
    let result = fixture.state()["workItemsSnapshot"]["model"].clone();
    assert_eq!(result["pin"], pending_model["pin"]);
    assert_eq!(result["pin"]["snapshot"], *pin);
    assert_eq!(result["pin"]["model"], view["models"][0]);
    if result["status"] == "ready" {
        assert!(result["png"].as_str().unwrap().starts_with("iVBORw0KGgo"));
        eprintln!("native owner captured a historical PNG");
    } else {
        assert!(!require_gpu, "GPU capture was requested: {result}");
        assert_eq!(result["status"], "render_failed", "headless renderer failure must not be reported as unsupported: {result}");
        eprintln!("headless native render unavailable: {}", result["error"]);
    }
    model["request"] = "late-model".into();
    fixture.post(model.clone());
    fixture.post(json!({"type":"ticket_work_items_snapshot_close","page":page,"context":context,"snapshot":"inventory"}));
    assert_eq!(fixture.state()["workItemsSnapshotBusy"], true, "close cannot release a still-owned worker");
    settle_snapshot(&mut fixture);
    assert!(fixture.state()["workItemsSnapshot"].is_null(), "late model reopened a closed view");
    fixture.post(open.clone());
    assert!(fixture.state()["workItemsSnapshot"].is_null(), "a retired open must not restart");
    let mut next = open.clone();
    next["request"] = "inventory-again".into();
    fixture.post(next.clone());
    assert_eq!(fixture.state()["workItemsSnapshot"]["status"], "pending");
    fixture.report_page_ready();
    settle_snapshot(&mut fixture);
    fixture.post(next);
    assert!(fixture.state()["workItemsSnapshot"].is_null(), "reload retired the pending request and page");
    assert_eq!(ui::documents::open_sessions(&fixture.app).len(), open_docs);
    let after = fixture.app.session.document_stamp();
    assert_eq!((after.document_id, after.revision), (stamp.document_id.clone(), stamp.revision));
    assert_eq!(fixture.app.session.path.as_deref(), Some(live_path));
    assert!(fixture.app.session.is_dirty());
    assert_eq!(fixture.app.agent_chat.input, "Keep this live draft");
    let binding = fixture.app.agent_chat.skill_binding.as_ref().unwrap();
    assert!(!binding.is_stale(&stamp.document_id, stamp.revision));
    assert_eq!((&*binding.model, &*binding.connection, &binding.selection[..]), ("test-model", "test-connection", &["sphere".to_owned()][..]));
    assert_eq!(fixture.git.resolve("HEAD").unwrap(), head);
    assert_eq!(std::fs::read(live_path).unwrap(), file_before);
    fixture.app.run("file.save", json!({})).unwrap();
    let saved = solidcraft_engine::io::read_design(&std::fs::read(live_path).unwrap()).unwrap();
    assert_eq!(solidcraft_engine::io::write_design(&saved), live_design);
}

fn settle_snapshot(fixture: &mut Goal) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while fixture.state()["workItemsSnapshotBusy"] == true {
        fixture.frame(vec![], false, |_| {});
        assert!(Instant::now() < deadline, "snapshot worker did not settle");
        std::thread::yield_now();
    }
}

fn recorded_delivery(fixture: &mut Goal, history: &Value) -> String {
    let preview = delivery_preview(fixture, history);
    fixture.post(preview.clone());
    fixture.settle();
    let view = fixture.state()["workItemsDeliveryChange"]["review"].clone();
    let confirm = delivery_confirm(&preview, &view);
    fixture.post(confirm);
    fixture.ready();
    fixture.frame(vec![], false, |_| {});
    fixture.settle_publication();
    let state = fixture.state();
    let result = state["workItemsDeliveryChange"]["result"].clone();
    assert_eq!(result["status"], "recorded", "{state}");
    result["commit"].as_str().unwrap().to_owned()
}

fn result_open(fixture: &mut Goal, history: &Value, commit: &str, request: &str) -> Value {
    json!({"type":"ticket_work_items_result_open", "page":fixture.state()["workItemsGoalPage"],
        "context":history["context"], "generation":history["generation"], "commit":commit, "request":request})
}

fn assert_view_refusal(state: &Value, action: &Value, kind: &str, status: &str) -> Value {
    state["workItemsSnapshotRefusals"].as_array().unwrap().iter()
        .find(|reply| reply["request"] == action["request"]).cloned()
        .map(|reply| {
            assert_eq!(reply["page"], action["page"]);
            assert_eq!(reply["kind"], kind, "{reply}");
            assert_eq!(reply["status"], status, "{reply}");
            reply
        }).expect("correlated read-only view refusal")
}

#[test]
fn tickets_result_host_inspects_recorded_result_before_refresh_and_refuses_after() {
    let (mut fixture, history) = delivered_history();
    let commit = recorded_delivery(&mut fixture, &history);
    let open = result_open(&mut fixture, &history, &commit, "result");
    fixture.post(open.clone());
    let pending = fixture.state();
    assert_eq!(pending["workItemsSnapshot"]["kind"], "result", "{pending}");
    assert_eq!(pending["workItemsSnapshot"]["status"], "pending", "{pending}");
    assert_eq!(pending["workItemsSnapshotBusy"], true);
    settle_snapshot(&mut fixture);
    let ready = fixture.state();
    let result = &ready["workItemsSnapshot"];
    assert_eq!(result["kind"], "result");
    assert_eq!(result["status"], "ready");
    assert_eq!(result["view"]["header"]["commit"], commit);
    assert_eq!(result["view"]["header"]["parent"], history["tip"]);
    assert_eq!(result["view"]["header"]["partial"], false);
    assert_eq!(result["view"]["header"]["operation"], "undo");
    assert!(result["view"]["definition"].is_null(), "undo of a first delivery restored a tree before the definition");
    assert!(result["view"]["models"].as_array().unwrap().iter().any(|model| model["path"] == "Box.sc"));
    assert_eq!(result["view"]["request"]["commit"], commit);

    // Refresh is an explicit separate action and retires the retained result pin.
    fixture.post(json!({"type":"ticket_work_items_refresh","context":history["context"],"ask":1}));
    let refreshed = fixture.state();
    assert!(refreshed["workItemsSnapshot"].is_null(), "Refresh kept the result view");
    assert_eq!(refreshed["workItemsSnapshotBusy"], false);
    assert!(refreshed["workItems"]["history"].is_null());
    let stale = result_open(&mut fixture, &history, &commit, "after-refresh");
    fixture.post(stale.clone());
    let refused = fixture.state();
    assert!(refused["workItemsSnapshot"].is_null(), "a stale result became ownership");
    assert_view_refusal(&refused, &stale, "result", "stale");
    fixture.post(open);
    assert!(fixture.state()["workItemsSnapshot"].is_null(), "a retired open replayed after Refresh");
}

#[test]
fn tickets_result_host_shares_snapshot_worker_and_review_ownership() {
    let (mut fixture, history) = delivered_history();
    let snapshot = snapshot_open(&mut fixture, &history, "snapshot-owner");
    fixture.post(snapshot.clone());
    settle_snapshot(&mut fixture);
    let owner = fixture.state()["workItemsSnapshot"].clone();
    assert_eq!(owner["status"], "ready");
    let receipt_commit = history["receipts"][0]["commit"].as_str().unwrap().to_owned();
    let result = result_open(&mut fixture, &history, &receipt_commit, "result-busy");
    fixture.post(result.clone());
    let refused = fixture.state();
    assert_view_refusal(&refused, &result, "result", "busy");
    assert_eq!(refused["workItemsSnapshot"], owner, "a refused result took snapshot ownership");
    fixture.post(json!({"type":"ticket_work_items_snapshot_close","page":snapshot["page"],
        "context":snapshot["context"],"snapshot":snapshot["request"]}));
    assert!(fixture.state()["workItemsSnapshot"].is_null());

    let commit = recorded_delivery(&mut fixture, &history);
    let open = result_open(&mut fixture, &history, &commit, "result-owner");
    fixture.post(open.clone());
    settle_snapshot(&mut fixture);
    let result_owner = fixture.state()["workItemsSnapshot"].clone();
    assert_eq!(result_owner["kind"], "result");
    assert_eq!(result_owner["status"], "ready");
    let late_snapshot = snapshot_open(&mut fixture, &history, "late-snapshot");
    fixture.post(late_snapshot.clone());
    let refused = fixture.state();
    assert_view_refusal(&refused, &late_snapshot, "snapshot", "busy");
    assert_eq!(refused["workItemsSnapshot"], result_owner, "a late snapshot replaced the ready result");
    // A result view blocks an actionable goal review through the same ownership rule.
    let review = fixture.request("review", "late-goal");
    fixture.post(review);
    let refused = fixture.state();
    assert!(refused["workItemsGoal"].is_null(), "a late review displaced the result view");
    assert_eq!(refused["workItemsGoalBusy"], false);
    assert_eq!(refused["workItemsSnapshot"], result_owner);
    fixture.post(json!({"type":"ticket_work_items_result_close","page":open["page"],"context":open["context"],"result":open["request"]}));
    assert!(fixture.state()["workItemsSnapshot"].is_null());
}

#[test]
fn tickets_result_host_close_before_complete_drops_the_completion_and_keeps_the_slot() {
    let (mut fixture, history) = delivered_history();
    let commit = recorded_delivery(&mut fixture, &history);
    let open = result_open(&mut fixture, &history, &commit, "result-close");
    fixture.post(open.clone());
    assert_eq!(fixture.state()["workItemsSnapshot"]["status"], "pending");
    fixture.post(json!({"type":"ticket_work_items_result_close","page":open["page"],
        "context":open["context"],"result":open["request"]}));
    let closed = fixture.state();
    assert!(closed["workItemsSnapshot"].is_null());
    assert_eq!(closed["workItemsSnapshotBusy"], true, "Close must not free a still-owned result worker");
    fixture.post(open.clone());
    assert!(fixture.state()["workItemsSnapshot"].is_null(), "a closed request restarted a worker");
    settle_snapshot(&mut fixture);
    let settled = fixture.state();
    assert!(settled["workItemsSnapshot"].is_null(), "a late result completion revived the closed view");
    assert_eq!(settled["workItemsSnapshotBusy"], false);

    let fresh = result_open(&mut fixture, &history, &commit, "result-fresh");
    fixture.post(fresh.clone());
    assert_eq!(fixture.state()["workItemsSnapshot"]["status"], "pending");
    settle_snapshot(&mut fixture);
    assert_eq!(fixture.state()["workItemsSnapshot"]["status"], "ready");
}

#[test]
fn tickets_result_host_late_result_cannot_take_ownership_from_a_ready_delivery_review() {
    let (mut fixture, history) = delivered_history();
    let preview = delivery_preview(&mut fixture, &history);
    fixture.post(preview.clone());
    fixture.settle();
    let ready = fixture.state()["workItemsDeliveryChange"].clone();
    assert_eq!(ready["status"], "delivery_ready");
    let commit = history["receipts"][0]["commit"].as_str().unwrap().to_owned();
    let open = result_open(&mut fixture, &history, &commit, "late-result");
    fixture.post(open.clone());
    let refused = fixture.state();
    assert_view_refusal(&refused, &open, "result", "busy");
    assert_eq!(refused["workItemsDeliveryChange"], ready, "a refused result took the delivery review");
    assert!(refused["workItemsSnapshot"].is_null());
    assert_eq!(refused["workItemsSnapshotBusy"], false);
}

#[test]
fn tickets_result_host_keeps_recorded_result_across_account_transitions() {
    let (mut fixture, history) = delivered_history();
    let commit = recorded_delivery(&mut fixture, &history);
    // Sign-out is an account transition, not a checkout change. The terminal
    // Recorded outcome stays visible; every actionable review is gone.
    fixture.frame(vec![], false, |app| app.account = ui::account::State::default());
    let signed_out = fixture.state();
    assert_eq!(signed_out["workItemsCanComment"], false);
    assert_eq!(signed_out["workItemsDeliveryChange"]["result"]["status"], "recorded", "{signed_out}");
    assert_eq!(signed_out["workItemsDeliveryChange"]["result"]["commit"], commit);
    let open = result_open(&mut fixture, &history, &commit, "after-sign-out");
    fixture.post(open.clone());
    assert_eq!(fixture.state()["workItemsSnapshot"]["kind"], "result");
    settle_snapshot(&mut fixture);
    assert_eq!(fixture.state()["workItemsSnapshot"]["status"], "ready");
    assert_eq!(fixture.state()["workItemsSnapshot"]["view"]["header"]["commit"], commit);

    // A switch to a different account keeps an open result inspection and the
    // recorded outcome, then still admits a fresh inspection.
    fixture.frame(vec![], false, |app| {
        app.account = ui::account::State::with_port(Box::new(Account::signed_in("bob")));
    });
    let switched = fixture.state();
    assert_eq!(switched["workItemsSnapshot"]["status"], "ready", "{switched}");
    assert_eq!(switched["workItemsSnapshot"]["view"]["request"]["commit"], commit);
    assert_eq!(switched["workItemsDeliveryChange"]["result"]["status"], "recorded");
    fixture.post(json!({"type":"ticket_work_items_result_close","page":open["page"],
        "context":open["context"],"result":open["request"]}));
    assert!(fixture.state()["workItemsSnapshot"].is_null());
    let again = result_open(&mut fixture, &history, &commit, "after-switch");
    fixture.post(again);
    settle_snapshot(&mut fixture);
    assert_eq!(fixture.state()["workItemsSnapshot"]["status"], "ready");
}

#[test]
fn tickets_result_host_keeps_recorded_result_across_a_direct_account_switch() {
    let (mut fixture, history) = delivered_history();
    let commit = recorded_delivery(&mut fixture, &history);
    fixture.frame(vec![], false, |app| {
        app.account = ui::account::State::with_port(Box::new(Account::signed_in("bob")));
    });
    let state = fixture.state();
    assert_eq!(state["workItemsDeliveryChange"]["result"]["status"], "recorded", "{state}");
    assert_eq!(state["workItemsDeliveryChange"]["result"]["commit"], commit);
    let open = result_open(&mut fixture, &history, &commit, "after-direct-switch");
    fixture.post(open);
    settle_snapshot(&mut fixture);
    assert_eq!(fixture.state()["workItemsSnapshot"]["status"], "ready");
}

#[test]
fn tickets_result_host_account_transition_drops_a_pending_confirmation() {
    let (mut fixture, tip, _) = prepare_delivery(|_| {});
    fixture.frame(vec![], false, |app| app.account = ui::account::State::default());
    let state = fixture.state();
    assert!(state["workItemsDeliveryChange"].is_null(), "a pending confirmation survived sign-out");
    assert_eq!(state["workItemsGoalBusy"], false);
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), tip);
}

#[test]
fn tickets_result_host_models_the_recorded_result_with_correlated_errors() {
    let (mut fixture, history) = delivered_history();
    let commit = recorded_delivery(&mut fixture, &history);
    let open = result_open(&mut fixture, &history, &commit, "result-model");
    fixture.post(open.clone());
    settle_snapshot(&mut fixture);
    let ready = fixture.state()["workItemsSnapshot"].clone();
    let result_id = ready["view"]["request"]["id"].clone();
    let invalid = json!({"type":"ticket_work_items_result_model","page":open["page"],"context":open["context"],
        "request":"result-model-invalid","result":result_id,"path":"not-listed.sc"});
    fixture.post(invalid.clone());
    let refused = fixture.state();
    let reply = assert_view_refusal(&refused, &invalid, "result", "refused");
    assert_eq!(reply["snapshot"], result_id);
    assert!(refused["workItemsSnapshot"]["model"].is_null());
    let model = json!({"type":"ticket_work_items_result_model","page":open["page"],"context":open["context"],
        "request":"result-model-valid","result":result_id,"path":"Box.sc"});
    fixture.post(model.clone());
    assert_eq!(fixture.state()["workItemsSnapshot"]["model"]["status"], "pending");
    settle_snapshot(&mut fixture);
    let shown = fixture.state();
    let reply = shown["workItemsSnapshot"]["model"].clone();
    assert_eq!(reply["request"], model["request"]);
    assert_eq!(reply["pin"]["result"], ready["view"]["request"]);
    assert_eq!(reply["pin"]["model"]["path"], "Box.sc");
    assert!(matches!(reply["status"].as_str(), Some("ready" | "render_failed")), "{reply}");
    if reply["status"] == "ready" {
        assert!(reply["png"].as_str().unwrap().starts_with("iVBORw0KGgo"));
    }
}

#[test]
fn tickets_result_host_keeps_recorded_result_through_drained_sign_out() {
    use ui::account::LifecycleEvent;
    let (mut fixture, history) = delivered_history();
    let commit = recorded_delivery(&mut fixture, &history);
    let open = result_open(&mut fixture, &history, &commit, "pending-before-sign-out");
    fixture.post(open.clone());
    assert_eq!(fixture.state()["workItemsSnapshot"]["status"], "pending");
    // The production path: account::poll raises an event, drain_account_lifecycle
    // ends the old session and revokes Tickets authority before the next paint.
    fixture.app.account = ui::account::State::with_port(Box::new(Account::lifecycle("", LifecycleEvent::SignedOut)));
    fixture.app.drain_account_lifecycle();
    let state = fixture.state();
    assert_eq!(state["workItemsCanComment"], false);
    assert_eq!(state["workItemsDeliveryChange"]["result"]["status"], "recorded", "drained sign-out lost the recorded result");
    assert_eq!(state["workItemsDeliveryChange"]["result"]["commit"], commit);
    assert!(!state["workItemsSnapshot"].is_null(), "drained sign-out dismissed the pending result inspection");
    settle_snapshot(&mut fixture);
    assert_eq!(fixture.state()["workItemsSnapshot"]["status"], "ready");
    fixture.post(json!({"type":"ticket_work_items_result_close","page":open["page"],
        "context":open["context"],"result":open["request"]}));
    let again = result_open(&mut fixture, &history, &commit, "after-drained-sign-out");
    fixture.post(again);
    settle_snapshot(&mut fixture);
    assert_eq!(fixture.state()["workItemsSnapshot"]["status"], "ready");
}

#[test]
fn tickets_result_host_keeps_recorded_result_through_drained_account_switch() {
    use ui::account::LifecycleEvent;
    let (mut fixture, history) = delivered_history();
    let commit = recorded_delivery(&mut fixture, &history);
    fixture.app.account = ui::account::State::with_port(Box::new(Account::lifecycle("bob", LifecycleEvent::AccountSwitched)));
    fixture.app.drain_account_lifecycle();
    let state = fixture.state();
    assert_eq!(state["workItemsDeliveryChange"]["result"]["status"], "recorded", "drained switch lost the recorded result");
    assert_eq!(state["workItemsDeliveryChange"]["result"]["commit"], commit);
    let open = result_open(&mut fixture, &history, &commit, "after-drained-switch");
    fixture.post(open);
    settle_snapshot(&mut fixture);
    assert_eq!(fixture.state()["workItemsSnapshot"]["status"], "ready");
}

#[test]
fn tickets_result_host_drained_account_change_drops_pending_confirmation_and_late_reply() {
    use ui::account::LifecycleEvent;
    let (mut fixture, tip, confirm) = prepare_delivery(|_| {});
    fixture.app.account = ui::account::State::with_port(Box::new(Account::lifecycle("bob", LifecycleEvent::AccountSwitched)));
    fixture.app.drain_account_lifecycle();
    let state = fixture.state();
    assert!(state["workItemsDeliveryChange"].is_null(), "a pending confirmation survived the drained switch");
    assert_eq!(state["workItemsGoalBusy"], true, "a still-running confirmation keeps its worker slot");
    fixture.ready();
    fixture.frame(vec![], false, |_| {});
    let late = fixture.state();
    assert!(late["workItemsDeliveryChange"].is_null(), "a late completion took ownership after the account changed");
    assert_eq!(late["workItemsGoalBusy"], false);
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), tip);
    fixture.post(confirm);
    assert_eq!(fixture.state()["workItemsGoalBusy"], false, "the retired confirmation restarted a worker");
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), tip);
}

fn declared_ticket_keys(host: &str) -> std::collections::BTreeSet<String> {
    let start = host.find("export type TicketStringKey =").expect("Tickets word type");
    let union = &host[start..start + host[start..].find(';').expect("end of the Tickets word type")];
    let mut keys = std::collections::BTreeSet::new();
    // Literal members, in source order: 'title' | 'workItemsNew' | ...
    for token in union.split('\'').skip(1).step_by(2) {
        if !token.is_empty() && token.chars().all(|character| character.is_ascii_alphanumeric()) {
            keys.insert(token.to_owned());
        }
    }
    // Template-literal members: `workItemsResult${'Heading' | 'Close' | ...}`.
    for prefix in ["WorkItemsSnapshotString", "WorkItemsDeliveryChangeString", "WorkItemsResultString", "WorkItemsGoalString",
        "WorkItemsCopyString", "WorkItemsContributionString", "WorkItemsContributionFormString"] {
        let marker = format!("type {prefix} = `");
        let start = host.find(&marker).unwrap_or_else(|| panic!("missing {prefix}"));
        let template = &host[start + marker.len()..];
        let open = template.find("${").expect("template member list");
        let close = template.find('}').expect("template member list end");
        let stem = &template[..open];
        for name in template[open + 2..close].split('|') {
            let name = name.trim().trim_matches('\'');
            if !name.is_empty() {
                keys.insert(format!("{stem}{name}"));
            }
        }
    }
    keys
}

#[test]
fn tickets_page_strings_cover_every_key_the_page_declares_in_english_and_chinese() {
    let host = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../packages/assistant-web/src/host.ts")).unwrap();
    let keys = declared_ticket_keys(&host);
    assert!(keys.len() > 150, "the page declares {} Tickets words", keys.len());
    assert!(keys.contains("workItemsResultEvidenceOverflow"));
    assert!(keys.contains("workItemsResultDefinitionAbsentRestore"));
    let mut fixture = Goal::new();
    for language in ["en", "zh"] {
        fixture.app.preferences.language = language.into();
        let strings = fixture.state()["strings"].clone();
        let missing: Vec<_> = keys.iter().filter(|key| strings.get(*key).is_none()).collect();
        assert!(missing.is_empty(), "{language} page_strings is missing {missing:?}");
    }
}

/// A goal that could not be opened, and a review that cannot open yet, read
/// plainly in the installed window: the host serves both words in either language.
#[test]
fn tickets_page_strings_serve_the_goal_open_refusal_and_blocked_review_words() {
    let mut fixture = Goal::new();
    for language in ["en", "zh"] {
        fixture.app.preferences.language = language.into();
        let strings = fixture.state()["strings"].clone();
        let word = |key: &str| strings[key].as_str()
            .unwrap_or_else(|| panic!("{language} page_strings is missing {key}")).to_owned();
        for key in ["workItemsOpenStale", "workItemsAcceptReviewBlocked"] {
            assert!(!word(key).trim().is_empty(), "{language} {key} is empty");
        }
        let refused = word("workItemsOpenStale");
        let blocked = word("workItemsAcceptReviewBlocked");
        let refresh = if language == "zh" { "刷新" } else { "refresh" };
        assert!(refused.to_lowercase().contains(refresh), "{language} refusal does not say to refresh: {refused}");
        assert!(blocked.to_lowercase().contains(refresh), "{language} blocked review does not say to refresh: {blocked}");
        // The list is reread after a hand-off, so a refusal no longer means it is stale.
        for stale in ["out of date", "stale", "过期"] {
            assert!(!refused.to_lowercase().contains(stale), "{language} refusal claims the list is {stale}: {refused}");
        }
        if language == "zh" {
            assert!(refused.contains("工单"), "zh refusal does not name the panel as 工单: {refused}");
        }
    }
}

/// The goal components read the Tickets strings; the shared card reads the
/// inbox's strings in either WebView.
fn work_items_word_names(request_card: bool) -> std::collections::BTreeSet<String> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/assistant-web/src/tickets");
    let mut names = std::collections::BTreeSet::new();
    for entry in std::fs::read_dir(dir).unwrap().filter_map(Result::ok) {
        let file = entry.file_name().to_string_lossy().into_owned();
        if !file.ends_with(".tsx") || !(file.starts_with("WorkItems") || file.starts_with("WorkItemDefinition")) {
            continue;
        }
        if (file == "WorkItemsRequestCard.tsx") != request_card {
            continue;
        }
        let text = std::fs::read_to_string(entry.path()).unwrap();
        names.extend(text.split("words.").skip(1).filter_map(|tail| {
            let name: String = tail.chars().take_while(|character| character.is_ascii_alphanumeric() || *character == '_').collect();
            (!name.is_empty()).then_some(name)
        }));
    }
    // The no-project shell reads these, and it is shown without a Work Item snapshot.
    if !request_card {
        for name in ["workItemsTitle", "workItemsNew", "workItemsEmpty", "workItemsNoProject", "workItemsThirdRetained"] {
            names.insert(name.into());
        }
    }
    names
}

#[test]
fn tickets_work_items_words_never_show_a_raw_locale_key_in_english_or_chinese() {
    let words = work_items_word_names(false);
    let request_words = work_items_word_names(true);
    assert!(words.contains("workItemsActivity") && words.contains("workItemsComment"));
    assert!(words.contains("workItemsFieldTitle") && words.contains("workItemsCancel"));
    let mut fixture = Goal::new();
    for (language, expected) in [
        ("en", [
            ("workItemsTitle", "Tickets"),
            ("workItemsNew", "New Work Item"),
            ("workItemsNoProject", "Open a project folder to use Tickets."),
            ("workItemsFieldTitle", "Title"),
            ("workItemsActivity", "Activity"),
            ("workItemsComment", "Comment"),
            ("workItemsCancel", "Cancel"),
        ]),
        ("zh", [
            ("workItemsTitle", "工单"),
            ("workItemsNew", "新建工作项"),
            ("workItemsNoProject", "打开项目文件夹即可使用工单。"),
            ("workItemsFieldTitle", "标题"),
            ("workItemsActivity", "活动"),
            ("workItemsComment", "评论"),
            ("workItemsCancel", "取消"),
        ]),
    ] {
        fixture.app.preferences.language = language.into();
        let state = fixture.state();
        let strings = &state["strings"];
        let inbox = &state["workItemsInbox"]["words"];
        for (names, catalog) in [(&words, strings), (&request_words, inbox)] {
            for name in names {
                let value = catalog.get(name)
                    .unwrap_or_else(|| panic!("{language}: the page lacks the Work Items word `{name}`"))
                    .as_str().unwrap();
                assert_ne!(value, name, "{language}: `{name}` is still a word name, not text");
                assert!(!value.starts_with("ui."), "{language}: `{name}` shows the raw locale key `{value}`");
            }
        }
        for (name, text) in expected {
            assert_eq!(strings[name], text, "{language}: `{name}`");
        }
    }
}

#[test]
fn tickets_contribution_worktree_page_state_names_the_checkout_in_english_and_chinese() {
    let mut goal = Goal::new();
    let (worktree, reference, start) = goal.contribution("Alice");
    goal.app.session.path = Some(worktree.join("Box.sc").to_string_lossy().into_owned());
    goal.settle_read();
    let checkout = goal.state()["workItems"]["checkout"].clone();
    let contribution = reference.rsplit('/').next().unwrap().to_owned();
    assert_eq!(checkout["kind"], "contribution", "{checkout}");
    assert_eq!(checkout["branch"], reference);
    assert_eq!(checkout["head"], start);
    assert_eq!(checkout["item"], "goal");
    assert_eq!(checkout["contribution"], contribution);
    assert_eq!(checkout["label"], "Alice");
    let root = std::fs::canonicalize(&worktree).unwrap().to_string_lossy().into_owned();
    assert_eq!(checkout["root"], root);

    for (language, expected) in [
        ("en", format!("Editing Alice's contribution to goal · {root}")),
        ("zh", format!("正在编辑 Alice 对 goal 的贡献 · {root}")),
    ] {
        goal.app.preferences.language = language.into();
        let state = goal.state();
        let template = state["strings"]["workItemsCopyEditingContribution"].as_str()
            .unwrap_or_else(|| panic!("{language}: the contribution header word is missing"));
        assert!(!template.starts_with("ui."), "{language}: raw locale key `{template}`");
        let text = template.replace("{label}", "Alice").replace("{key}", "goal").replace("{root}", &root);
        assert_eq!(text, expected, "{language}");
    }
}

#[test]
fn tickets_page_detail_lists_each_local_delivery_target_and_opens_the_exact_one() {
    let mut goal = Goal::with_branches(&["release"]);
    let main = goal.git.resolve("refs/heads/main").unwrap();
    let release = goal.git.resolve("refs/heads/release").unwrap();
    assert_eq!(main, release, "both local destinations name the same checked-in design");
    let state = goal.state();
    let updated_at = goal.git.text(&["show", "-s", "--format=%cI", &release]).unwrap();
    let updated_by = goal.git.text(&["show", "-s", "--format=%an", &release]).unwrap();
    assert_eq!(state["workItems"]["detail"]["deliveryTargets"], json!([
        {"reference": "refs/heads/main", "tip": main, "open": true,
            "destination": {"main": true, "designName": "Box", "updatedAt": null, "updatedBy": null}},
        {"reference": "refs/heads/release", "tip": release, "open": false,
            "destination": {"main": false, "designName": "Box", "updatedAt": updated_at, "updatedBy": updated_by}},
    ]));
    assert_eq!(state["workItemsMainDeliveryTarget"], "refs/heads/main");
    goal.post(json!({
        "type": "ticket_work_items_delivery_open",
        "context": state["workItemsContext"],
        "target": "refs/heads/release",
        "targetTip": release,
    }));
    let state = goal.state();
    assert!(state["workItems"]["error"].is_null(), "{}", state["workItems"]);
    let comparison = &state["workItems"]["comparison"];
    assert_eq!(comparison["sourceRef"], "refs/heads/task/goal", "{}", state["workItems"]);
    assert_eq!(comparison["targetRef"], "refs/heads/release");
    assert_eq!(comparison["targetTip"], release);
    assert_eq!(comparison["formalDelivery"], true);
}

#[test]
fn tickets_delivery_removing_the_open_design_closes_its_tab() {
    let mut goal = Goal::with_branches(&[]);
    use_non_goal_delivery_item(&mut goal);
    let task = format!("refs/heads/task/{}", "goal");
    let task_tip = goal.git.resolve(&task).unwrap();
    let mut changed = Session::default();
    changed.execute("solid.box", &json!({"length": 12, "width": 7, "height": 3})).unwrap();
    std::sync::Arc::make_mut(&mut changed.doc).name = "Frame".into();
    let replacement = solidcraft_engine::io::write_design(&changed.doc);
    let tree = goal.git.tree_from(Some(&task_tip), &[
        ("Box.sc".into(), None),
        ("Frame.sc".into(), Some(replacement)),
    ]).unwrap();
    let source = goal.git.commit_object(&tree, &[task_tip], "replace design\n").unwrap();
    goal.git.text(&["update-ref", &task, &source]).unwrap();
    goal.tip = source;
    let state = goal.state();
    let context = state["workItemsContext"].as_str().unwrap().to_string();
    goal.send(json!({"type": "ticket_work_items_refresh", "context": context})).unwrap();
    let main = goal.git.resolve("refs/heads/main").unwrap();
    goal.send(json!({
        "type": "ticket_work_items_delivery_open", "context": context,
        "target": "refs/heads/main", "targetTip": main,
    })).unwrap();
    let state = goal.state();
    let comparison = state["workItems"]["comparison"]["id"].as_str().unwrap().to_string();
    goal.send(json!({
        "type": "ticket_work_items_compare_prepare", "context": context, "comparison": comparison,
    })).unwrap();
    let state = goal.state();
    let candidate = state["workItems"]["comparison"]["candidate"]["tree"].as_str()
        .unwrap_or_else(|| panic!("the replacement candidate is ready: {state}")).to_string();
    goal.send(json!({
        "type": "ticket_work_items_delivery_confirm", "context": context, "comparison": comparison,
        "targetTip": main, "tree": candidate,
    })).unwrap();

    ui::tickets::tick(&mut goal.app);
    let until = Instant::now() + Duration::from_secs(10);
    while !goal.app.file_load.idle() {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "the removed design's tab did not settle");
        std::thread::yield_now();
    }
    assert!(!goal.root.join("Box.sc").exists());
    assert_ne!(goal.app.session.path.as_deref(), Some(goal.root.join("Box.sc").to_string_lossy().as_ref()));
    assert!(goal.git.status().unwrap().is_empty());
}

#[test]
fn tickets_closed_tab_leaves_the_reload_queue() {
    let mut goal = Goal::with_branches(&[]);
    let mut opened = Vec::new();
    for name in ["A.sc", "B.sc"] {
        let path = goal.root.join(name);
        let mut session = Session::default();
        session.execute("solid.box", &json!({"length": 2, "width": 3, "height": 4})).unwrap();
        session.path = Some(path.to_string_lossy().into_owned());
        std::fs::write(&path, solidcraft_engine::io::write_design(&session.doc)).unwrap();
        ui::documents::open_tab(&mut goal.app, session).unwrap();
        opened.push(path.to_string_lossy().into_owned());
    }
    ui::documents::switch(&mut goal.app, 1);
    goal.app.session.execute("solid.sphere", &json!({"diameter": 2})).unwrap();
    ui::documents::switch(&mut goal.app, 2);
    goal.app.session.execute("solid.sphere", &json!({"diameter": 3})).unwrap();
    ui::tickets::test_reload_after_delivery(&mut goal.app, &opened);
    ui::tickets::test_reload_after_delivery(&mut goal.app, &opened);
    assert_eq!(ui::tickets::test_reload_queue(&goal.app).len(), 2, "one request per path");
    let index = ui::documents::open_sessions(&goal.app).iter()
        .position(|session| session.path.as_deref() == Some(opened[0].as_str())).unwrap();
    ui::documents::close(&mut goal.app, index, true);
    assert!(!ui::tickets::test_reload_queue(&goal.app).iter().any(|(path, _)| path == &opened[0]),
        "closing a tab removes its queued request");
    let tabs = ui::documents::open_sessions(&goal.app).len();
    ui::tickets::test_answer_reload(&mut goal.app, true);
    let until = Instant::now() + Duration::from_secs(10);
    while !goal.app.file_load.idle() {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "the queued design did not reload");
        std::thread::yield_now();
    }
    assert!(!ui::documents::open_sessions(&goal.app).iter()
        .any(|session| session.path.as_deref() == Some(opened[0].as_str())), "a closed tab is not reopened");
    assert_eq!(ui::documents::open_sessions(&goal.app).len(), tabs, "no tab was reopened");
    ui::tickets::test_reload_after_delivery(&mut goal.app, &opened);
    ui::tickets::test_set_file_tree_root(&mut goal.app, None);
    assert!(ui::tickets::test_reload_queue(&goal.app).is_empty(), "a project change clears the queue");
}

#[test]
fn tickets_removed_dirty_design_prompts_as_removed() {
    let mut goal = Goal::with_branches(&[]);
    let path = goal.root.join("Box.sc").to_string_lossy().into_owned();
    goal.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    std::fs::remove_file(&path).unwrap();
    ui::tickets::test_reload_after_delivery(&mut goal.app, std::slice::from_ref(&path));
    assert_eq!(ui::tickets::test_reload_queue(&goal.app), vec![(path.clone(), true)]);
    let tabs = ui::documents::open_sessions(&goal.app).len();
    ui::tickets::test_answer_reload(&mut goal.app, false);
    assert!(ui::tickets::test_reload_queue(&goal.app).is_empty());
    assert_eq!(ui::documents::open_sessions(&goal.app).len(), tabs, "keeping the design keeps its tab");
    assert_eq!(goal.app.session.path.as_deref(), Some(path.as_str()));
    assert!(goal.app.session.is_dirty(), "keeping the design keeps its edits");
}

#[test]
fn tickets_removed_dirty_design_discard_settles_and_allows_other_saves() {
    let mut goal = Goal::with_branches(&[]);
    let path = goal.root.join("Box.sc").to_string_lossy().into_owned();
    goal.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    std::fs::remove_file(&path).unwrap();
    ui::tickets::test_reload_after_delivery(&mut goal.app, std::slice::from_ref(&path));
    assert_eq!(ui::tickets::test_reload_queue(&goal.app), vec![(path.clone(), true)]);
    ui::tickets::test_answer_reload(&mut goal.app, true);
    let until = Instant::now() + Duration::from_secs(20);
    while ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root)
        || goal.app.file_load.busy()
    {
        ui::tickets::tick(&mut goal.app);
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "discarding a removed design left the reload guard stuck");
        std::thread::yield_now();
    }
    assert!(!ui::documents::open_sessions(&goal.app).iter()
        .any(|session| session.path.as_deref() == Some(path.as_str())), "the removed design reopened");
    let other = goal.root.join("Other.sc");
    assert!(!ui::tickets::test_save_blocked(&goal.app, "file.save_as",
        &json!({"path": other.to_string_lossy(), "overwrite": true})),
        "a save in the same checkout stayed blocked after the removal was discarded");
    assert!(ui::save_job::start(&mut goal.app, "file.save_as",
        json!({"path": other.to_string_lossy(), "overwrite": true})));
    ui::save_job::tick(&mut goal.app, true);
    assert!(other.is_file());
}

#[test]
fn a_consecutive_install_with_a_mixed_root_load_reopens_the_install2_bytes() {
    let mut goal = Goal::with_branches(&[]);
    let (b_path, _, _owner_b) = open_second_project(&mut goal.app);
    let b_index = ui::documents::open_sessions(&goal.app).into_iter()
        .position(|session| session.path.as_deref() == Some(b_path.join("Box.sc").to_string_lossy().as_ref()))
        .expect("the second project is open");
    ui::documents::close(&mut goal.app, b_index, true);
    let a_path = goal.root.join("Box.sc").to_string_lossy().into_owned();
    let (b_started, b_release) = ui::tickets::test_hold_next_file_load(&mut goal.app);
    ui::tickets::test_open_design(&mut goal.app, &b_path.join("Box.sc"));
    b_started.recv_timeout(Duration::from_secs(10)).expect("B's real read did not start");
    ui::tickets::test_file_load_busy(&mut goal.app, Some(&a_path));
    let install2 = write_changed_box(&goal, 14, 8, 4);
    ui::tickets::test_apply_recovery_for_root(&mut goal.app, &goal.root, vec![
        intcad_project::work_items::Recovery::PublicationCompleted {
            action: "mixed-install".into(), paths: vec!["Box.sc".into()],
        },
    ]);
    ui::tickets::test_file_load_busy(&mut goal.app, None);
    assert!(!ui::save_job::start(&mut goal.app, "file.save_as",
        json!({"path": a_path, "overwrite": true})),
        "save was allowed while install 2 still owned A");
    // B's real read completes and owns its tab; A is not reloaded while another project is shown.
    b_release.send(()).unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    uiload(&mut goal, &until);
    let a_index = ui::documents::open_sessions(&goal.app).into_iter()
        .position(|session| session.path.as_deref() == Some(a_path.as_str()))
        .expect("A is still open with its pre-install model");
    ui::documents::switch(&mut goal.app, a_index);
    while ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root)
        || goal.app.file_load.busy()
    {
        ui::tickets::tick(&mut goal.app);
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "the mixed A/B reload did not settle");
        std::thread::yield_now();
    }
    let a_session = ui::documents::open_sessions(&goal.app).into_iter()
        .find(|session| session.path.as_deref() == Some(a_path.as_str()))
        .expect("A reopened with install 2");
    assert_eq!(solidcraft_engine::io::write_design(&a_session.doc), install2,
        "A did not reopen with install 2's changed bytes");
    assert!(ui::documents::open_sessions(&goal.app).iter()
        .any(|session| session.path.as_deref() == Some(b_path.join("Box.sc").to_string_lossy().as_ref())),
        "the unrelated B load was lost");
    assert_eq!(std::fs::read(&a_path).unwrap(), install2);
}

#[test]
fn a_pre_install_result_held_across_the_next_install_never_unlocks_a_stale_save() {
    let mut goal = Goal::with_branches(&[]);
    let a_path = goal.root.join("Box.sc");
    let a_rel = a_path.to_string_lossy().into_owned();
    // Install 1 changes A's bytes. Its real reload is the next load, and it computes install 1
    // before the window receives the result; the production pump closes A's tab to start it.
    let install1 = write_changed_box(&goal, 12, 7, 3);
    let (a_computed, a_release) = ui::tickets::test_hold_next_file_load_result(&mut goal.app);
    ui::tickets::test_apply_recovery_for_root(&mut goal.app, &goal.root, vec![
        intcad_project::work_items::Recovery::PublicationCompleted {
            action: "install-1".into(), paths: vec!["Box.sc".into()],
        },
    ]);
    ui::tickets::tick(&mut goal.app);
    a_computed.recv_timeout(Duration::from_secs(10)).expect("A's real install-1 read did not compute");
    assert!(goal.app.file_load.busy_paths().any(|path| path == a_rel),
        "A's held read is not the actual busy path");
    // B is queued through the real loader while A holds its computed result.
    let (b_path, b_install, _owner_b) = second_project_box(5, 6, 7);
    let b_rel = b_path.to_string_lossy().into_owned();
    ui::tickets::test_open_design(&mut goal.app, &b_path);
    assert!(goal.app.file_load.busy_paths().any(|path| path == a_rel));
    assert!(goal.app.file_load.busy_paths().any(|path| path == b_rel),
        "B's real read was not queued while A was held");
    // Install 2 writes real changed bytes and admits relative installed paths (the recovery
    // outcomes are injected; the file bytes and the reload is the production path).
    let install2 = write_changed_box(&goal, 14, 8, 4);
    assert_ne!(install1, install2);
    ui::tickets::test_apply_recovery_for_root(&mut goal.app, &goal.root, vec![
        intcad_project::work_items::Recovery::PublicationCompleted {
            action: "install-2".into(), paths: vec!["Box.sc".into()],
        },
    ]);
    // Pump the single pending root A with no current project, before A's old result lands.
    ui::tickets::tick(&mut goal.app);
    assert!(ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root),
        "the pump did not keep install 2 guarded");
    a_release.send(()).unwrap();
    // The always-run logic path receives A's install-1 result with no Tickets frame.
    let until = Instant::now() + Duration::from_secs(20);
    while !ui::documents::open_sessions(&goal.app).iter()
        .any(|session| session.path.as_deref() == Some(a_rel.as_str()))
    {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "A's held result did not reopen");
        std::thread::yield_now();
    }
    let stale = ui::documents::open_sessions(&goal.app).into_iter()
        .find(|session| session.path.as_deref() == Some(a_rel.as_str()))
        .expect("A's held result did not reopen");
    assert_eq!(solidcraft_engine::io::write_design(&stale.doc), install1,
        "A did not hold the pre-install bytes");
    assert_eq!(std::fs::read(&a_path).unwrap(), install2, "install 2 was not written");
    // A's stale session must stay guarded even while B is shown, on the always-run path too.
    assert!(ui::tickets::test_save_blocked(&goal.app, "file.save_as",
        &json!({"path": a_rel, "overwrite": true})),
        "A's pre-install model was unguarded on the always-run path after its held result");
    assert_eq!(std::fs::read(&a_path).unwrap(), install2, "the refused save still wrote install 2");
    uiload(&mut goal, &until);
    let b_shown = ui::documents::open_sessions(&goal.app).into_iter()
        .find(|session| session.path.as_deref() == Some(b_rel.as_str()))
        .expect("B was lost when A's held result landed");
    assert_eq!(solidcraft_engine::io::write_design(&b_shown.doc), b_install);
    assert_eq!(goal.app.session.path.as_deref(), Some(b_rel.as_str()), "B is not shown");
    assert!(!ui::save_job::start(&mut goal.app, "file.save_as",
        json!({"path": a_rel, "overwrite": true})),
        "A's installed file was savable while B was shown: {:?}", goal.app.status);
    assert!(ui::tickets::test_edit_blocked_path(&goal.app, &a_path),
        "A's direct edit was not guarded while B was shown");
    // Pump A to completion: it reopens install 2 exactly and both files stay as installed.
    let a_index = ui::documents::open_sessions(&goal.app).into_iter()
        .position(|session| session.path.as_deref() == Some(a_rel.as_str()))
        .expect("A is open");
    ui::documents::switch(&mut goal.app, a_index);
    while ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root)
        || goal.app.file_load.busy()
    {
        ui::tickets::tick(&mut goal.app);
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "A's install-2 reload did not settle");
        std::thread::yield_now();
    }
    let a_session = ui::documents::open_sessions(&goal.app).into_iter()
        .find(|session| session.path.as_deref() == Some(a_rel.as_str()))
        .expect("A did not reopen with install 2");
    assert_eq!(solidcraft_engine::io::write_design(&a_session.doc), install2,
        "A did not reopen with install 2 exactly");
    let b_session = ui::documents::open_sessions(&goal.app).into_iter()
        .find(|session| session.path.as_deref() == Some(b_rel.as_str()))
        .expect("B was lost by A's install-2 reload");
    assert_eq!(solidcraft_engine::io::write_design(&b_session.doc), b_install);
    assert_eq!(std::fs::read(&a_path).unwrap(), install2);
    assert_eq!(std::fs::read(&b_path).unwrap(), b_install);
    assert!(!ui::tickets::test_save_blocked(&goal.app, "file.save_as",
        &json!({"path": a_rel, "overwrite": true})),
        "A stayed guarded after its install-2 reload settled");
    assert!(ui::save_job::start(&mut goal.app, "file.save_as",
        json!({"path": goal.root.join("Saved.sc").to_string_lossy(), "overwrite": true})));
    ui::save_job::tick(&mut goal.app, true);
}

#[test]
fn a_consecutive_install_after_a_closed_a_load_reopens_install2() {
    let mut goal = Goal::with_branches(&[]);
    let a_path = goal.root.join("Box.sc");
    let a_rel = a_path.to_string_lossy().into_owned();
    // Install 1's real reload closes A's tab itself and its read computes before the window
    // receives it. The close is therefore an automatic one, not a deliberate person's close.
    let install1 = write_changed_box(&goal, 12, 7, 3);
    let (a_computed, a_release) = ui::tickets::test_hold_next_file_load_result(&mut goal.app);
    ui::tickets::test_apply_recovery_for_root(&mut goal.app, &goal.root, vec![
        intcad_project::work_items::Recovery::PublicationCompleted {
            action: "closed-a-install-1".into(), paths: vec!["Box.sc".into()],
        },
    ]);
    ui::tickets::tick(&mut goal.app);
    a_computed.recv_timeout(Duration::from_secs(10))
        .expect("A's real install-1 read did not compute");
    assert!(goal.app.file_load.busy_paths().any(|path| path == a_rel),
        "A's closed tab load is not the actual busy path");
    // Install 2 changes A again while the pre-install read is held; its admission supersedes it.
    let install2 = write_changed_box(&goal, 14, 8, 4);
    assert_ne!(install1, install2);
    ui::tickets::test_apply_recovery_for_root(&mut goal.app, &goal.root, vec![
        intcad_project::work_items::Recovery::PublicationCompleted {
            action: "closed-a-install-2".into(), paths: vec!["Box.sc".into()],
        },
    ]);
    a_release.send(()).unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    while ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root)
        || goal.app.file_load.busy()
    {
        ui::tickets::tick(&mut goal.app);
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "A's install-2 reopen did not settle");
        std::thread::yield_now();
    }
    let a_session = ui::documents::open_sessions(&goal.app).into_iter()
        .find(|session| session.path.as_deref() == Some(a_rel.as_str()))
        .expect("A reopened after the cancelled pre-install load");
    assert_eq!(solidcraft_engine::io::write_design(&a_session.doc), install2);
}

#[test]
fn an_unrelated_busy_path_does_not_pin_the_install_guard_and_its_open_survives() {
    let mut goal = Goal::with_branches(&[]);
    let a_path = goal.root.join("Box.sc");
    let a_rel = a_path.to_string_lossy().into_owned();
    // An unrelated design open reads real bytes; a real invalid read that never opens a session
    // queues before it. Both are inside A and busy before the install is admitted.
    let other_path = goal.root.join("Other.sc");
    let mut other_session = Session::default();
    other_session.execute("solid.box", &json!({"length": 4, "width": 5, "height": 6})).unwrap();
    std::sync::Arc::make_mut(&mut other_session.doc).name = "Other".into();
    let other_bytes = solidcraft_engine::io::write_design(&other_session.doc);
    std::fs::write(&other_path, &other_bytes).unwrap();
    let broken_path = goal.root.join("Broken.sc");
    std::fs::write(&broken_path, b"not a design file\n").unwrap();
    let broken_rel = broken_path.to_string_lossy().into_owned();
    let other_rel = other_path.to_string_lossy().into_owned();
    let (broken_computed, broken_release) = ui::tickets::test_hold_next_file_load_result(&mut goal.app);
    ui::tickets::test_open_design(&mut goal.app, &broken_path);
    broken_computed.recv_timeout(Duration::from_secs(10))
        .expect("the unrelated invalid read did not compute");
    ui::tickets::test_open_design(&mut goal.app, &other_path);
    assert!(goal.app.file_load.busy_paths().any(|path| path == broken_rel),
        "the unrelated invalid read is not the actual busy path");
    assert!(goal.app.file_load.busy_paths().any(|path| path == other_rel),
        "the unrelated design open was not queued before the install");
    // Install 2 writes real changed bytes and admits the relative installed path.
    let install = write_changed_box(&goal, 14, 8, 4);
    ui::tickets::test_apply_recovery_for_root(&mut goal.app, &goal.root, vec![
        intcad_project::work_items::Recovery::PublicationCompleted {
            action: "unrelated-busy-install".into(), paths: vec!["Box.sc".into()],
        },
    ]);
    broken_release.send(()).unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    // The first pump must start A's reload; wait for it and every surviving unrelated read.
    let mut wait = true;
    while wait {
        ui::tickets::tick(&mut goal.app);
        goal.app.logic(&goal.ctx);
        wait = !goal.app.file_load.idle();
        assert!(Instant::now() < until, "the install or the unrelated reads did not settle");
        std::thread::yield_now();
    }
    // Everyone is idle: an unrelated completion may not pin the guard or start a reload by itself.
    for _ in 0..5 {
        ui::tickets::tick(&mut goal.app);
        goal.app.logic(&goal.ctx);
    }
    assert!(!goal.app.file_load.busy(), "an idle frame started a reload for an unrelated path");
    assert!(!ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root),
        "an unrelated busy path pinned the install guard on idle frames: {:?}", goal.app.status);
    let a_session = ui::documents::open_sessions(&goal.app).into_iter()
        .find(|session| session.path.as_deref() == Some(a_rel.as_str()))
        .expect("A did not reopen with the installed bytes");
    assert_eq!(solidcraft_engine::io::write_design(&a_session.doc), install,
        "A did not hold install 2 exactly");
    assert_eq!(std::fs::read(&a_path).unwrap(), install);
    // The unrelated successful open survives the install and keeps its own bytes.
    let other_open = ui::documents::open_sessions(&goal.app).into_iter()
        .find(|session| session.path.as_deref() == Some(other_rel.as_str()))
        .expect("the unrelated successful open was cancelled by the install");
    assert_eq!(solidcraft_engine::io::write_design(&other_open.doc), other_bytes,
        "the unrelated open did not keep its own bytes");
    assert!(!ui::documents::open_sessions(&goal.app).iter()
        .any(|session| session.path.as_deref() == Some(broken_rel.as_str())),
        "the invalid read opened a session");
    assert!(!ui::tickets::test_save_blocked(&goal.app, "file.save_as",
        &json!({"path": a_rel, "overwrite": true})),
        "saves stayed blocked after the unrelated work settled: {:?}", goal.app.status);
    assert!(ui::save_job::start(&mut goal.app, "file.save_as",
        json!({"path": goal.root.join("Saved.sc").to_string_lossy(), "overwrite": true})),
        "the installed checkout stayed unsavable");
    ui::save_job::tick(&mut goal.app, true);
}

#[test]
fn a_second_install_does_not_reopen_an_explicitly_closed_tab() {
    let mut goal = Goal::with_branches(&[]);
    let box_path = goal.root.join("Box.sc");
    let box_rel = box_path.to_string_lossy().into_owned();
    let (other_path, _) = open_project_tab(&mut goal, "Other.sc");
    let other_rel = other_path.to_string_lossy().into_owned();
    ui::documents::switch(&mut goal.app, 0);
    assert_eq!(goal.app.session.path.as_deref(), Some(box_rel.as_str()));
    // Install 1 changes both designs. Box is dirty, so its decision keeps install 1 pending;
    // the clean sibling Other reloads by itself.
    goal.app.session.execute("solid.sphere", &json!({"diameter": 6})).unwrap();
    let install1_box = write_changed_box(&goal, 12, 7, 3);
    let mut other_session = Session::default();
    other_session.execute("solid.box", &json!({"length": 5, "width": 6, "height": 7})).unwrap();
    std::sync::Arc::make_mut(&mut other_session.doc).name = "Other".into();
    let install1_other = solidcraft_engine::io::write_design(&other_session.doc);
    std::fs::write(&other_path, &install1_other).unwrap();
    ui::tickets::test_apply_recovery_for_root(&mut goal.app, &goal.root, vec![
        intcad_project::work_items::Recovery::PublicationCompleted {
            action: "closed-sibling-install-1".into(), paths: vec!["Box.sc".into(), "Other.sc".into()],
        },
    ]);
    let until = Instant::now() + Duration::from_secs(20);
    ui::tickets::tick(&mut goal.app);
    uiload(&mut goal, &until);
    ui::tickets::tick(&mut goal.app);
    uiload(&mut goal, &until);
    assert!(ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root),
        "install 1 must stay pending on Box's dirty decision");
    assert_eq!(ui::tickets::test_reload_queue(&goal.app).len(), 1,
        "install 1 asks only about the dirty design");
    let reloaded_other = ui::documents::open_sessions(&goal.app).into_iter()
        .find(|session| session.path.as_deref() == Some(other_rel.as_str()))
        .expect("the clean sibling was not reloaded automatically");
    assert_eq!(solidcraft_engine::io::write_design(&reloaded_other.doc), install1_other,
        "the automatically closed sibling did not reopen install 1");
    // While install 1 still waits on Box, the person deliberately closes Other.
    let other_index = ui::documents::open_sessions(&goal.app).into_iter()
        .position(|session| session.path.as_deref() == Some(other_rel.as_str()))
        .expect("the sibling is open");
    ui::documents::close(&mut goal.app, other_index, true);
    assert!(!ui::documents::open_sessions(&goal.app).iter()
        .any(|session| session.path.as_deref() == Some(other_rel.as_str())),
        "the sibling did not close");
    // Install 2 through the real queue in the same root (not the coalescing test helper).
    let install2_box = write_changed_box(&goal, 14, 8, 4);
    assert_ne!(install1_box, install2_box);
    ui::tickets::test_apply_recovery_for_root(&mut goal.app, &goal.root, vec![
        intcad_project::work_items::Recovery::PublicationCompleted {
            action: "closed-sibling-install-2".into(), paths: vec!["Box.sc".into()],
        },
    ]);
    let mut wait = true;
    while wait {
        ui::tickets::tick(&mut goal.app);
        goal.app.logic(&goal.ctx);
        wait = !goal.app.file_load.idle();
        assert!(Instant::now() < until, "install 2's reload did not settle");
        std::thread::yield_now();
    }
    for _ in 0..5 {
        ui::tickets::tick(&mut goal.app);
        goal.app.logic(&goal.ctx);
    }
    assert!(!goal.app.file_load.busy(), "an idle frame started a reload");
    assert!(!ui::documents::open_sessions(&goal.app).iter()
        .any(|session| session.path.as_deref() == Some(other_rel.as_str())),
        "install 2 auto-reopened the explicitly closed tab");
    assert!(!ui::tickets::test_reload_queue(&goal.app).iter()
        .any(|(path, _)| path == &other_rel),
        "the explicitly closed tab was queued for a reload");
    assert!(ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root),
        "install 2's prompt for Box disappeared");
    assert_eq!(ui::tickets::test_reload_queue(&goal.app).len(), 1,
        "install 2 did not renew Box's prompt");
    assert!(ui::tickets::test_save_blocked(&goal.app, "file.save", &json!({})),
        "install 2's pending prompt stopped guarding saves");
    // Answering install 2's prompt releases the guard; the deliberate close stays closed.
    ui::tickets::test_answer_reload(&mut goal.app, true);
    while !goal.app.file_load.idle() || ui::tickets::test_pending_reload_roots(&goal.app).contains(&goal.root) {
        ui::tickets::tick(&mut goal.app);
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "install 2's discarded prompt did not settle");
        std::thread::yield_now();
    }
    assert!(!ui::documents::open_sessions(&goal.app).iter()
        .any(|session| session.path.as_deref() == Some(other_rel.as_str())),
        "the closed tab reopened while the prompt settled");
    let box_session = ui::documents::open_sessions(&goal.app).into_iter()
        .find(|session| session.path.as_deref() == Some(box_rel.as_str()))
        .expect("Box is open");
    assert_eq!(solidcraft_engine::io::write_design(&box_session.doc), install2_box,
        "Box did not take install 2's bytes");
    assert!(!ui::tickets::test_save_blocked(&goal.app, "file.save_as",
        &json!({"path": other_rel, "overwrite": true})),
        "saves stayed blocked after install 2's decision");
    assert!(ui::save_job::start(&mut goal.app, "file.save_as",
        json!({"path": goal.root.join("Saved.sc").to_string_lossy(), "overwrite": true})),
        "the checkout stayed unsavable after the deliberate close");
    ui::save_job::tick(&mut goal.app, true);
    // A later explicit reopen works normally and reads install 1's unchanged Other bytes.
    ui::tickets::test_open_design(&mut goal.app, &other_path);
    uiload(&mut goal, &until);
    let reopened = ui::documents::open_sessions(&goal.app).into_iter()
        .find(|session| session.path.as_deref() == Some(other_rel.as_str()))
        .expect("the explicit reopen did not open the closed design");
    assert_eq!(solidcraft_engine::io::write_design(&reopened.doc), install1_other,
        "the explicit reopen did not read the install 1 bytes");
}

#[test]
fn tickets_recovery_waits_for_a_save_in_this_checkout() {
    let mut goal = Goal::with_branches(&[]);
    let _ = goal.state();
    let path = goal.root.join("Box.sc").to_string_lossy().into_owned();
    let uid = goal.app.session.uid;
    ui::tickets::test_pending_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted { action: "waiting".into(), paths: vec![path] },
    ]);
    ui::save_job::begin_test_save(&mut goal.app, uid);
    ui::tickets::tick(&mut goal.app);
    assert!(ui::tickets::test_recovery_pending(&goal.app), "recovery waits for the save");
    assert_eq!(ui::tickets::test_recovery_page(&goal.app)["recovered"], serde_json::Value::Null);
    ui::save_job::end_test_save(&mut goal.app);
    ui::tickets::tick(&mut goal.app);
    assert!(!ui::tickets::test_recovery_pending(&goal.app), "recovery runs once the save is done");
    assert_eq!(ui::tickets::test_recovery_page(&goal.app)["recovered"]["completed"], true);
    ui::tickets::tick(&mut goal.app);
    let until = Instant::now() + Duration::from_secs(10);
    while !goal.app.file_load.idle() {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "the recovered design did not reload");
        std::thread::yield_now();
    }
    assert_ne!(goal.app.session.uid, uid, "the open design reloaded");
}

#[test]
fn tickets_recovery_notice_and_reload_follow_the_publication() {
    let mut goal = Goal::with_branches(&[]);
    let path = goal.root.join("Box.sc").to_string_lossy().into_owned();
    let uid = goal.app.session.uid;
    ui::tickets::test_apply_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted { action: "recovered".into(), paths: vec![path.clone()] },
    ]);
    assert_eq!(goal.state()["workItemsUnrecorded"]["recovered"]["completed"], true);
    ui::tickets::tick(&mut goal.app);
    let until = Instant::now() + Duration::from_secs(10);
    while !goal.app.file_load.idle() {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "the finished publication did not reload");
        std::thread::yield_now();
    }
    assert_ne!(goal.app.session.uid, uid, "the open design reloaded");

    ui::tickets::test_apply_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationRestored { action: "restored".into(), paths: vec![path] },
    ]);
    assert_eq!(ui::tickets::test_recovery_page(&goal.app)["recovered"]["undone"], true);
    ui::tickets::test_apply_recovery(&mut goal.app, vec![
        intcad_project::work_items::Recovery::PublicationCompleted { action: "again".into(), paths: Vec::new() },
        intcad_project::work_items::Recovery::PublicationRestored { action: "again".into(), paths: Vec::new() },
    ]);
    let combined = ui::tickets::test_recovery_page(&goal.app);
    assert_eq!(combined["recovered"]["completed"], true, "{combined}");
    assert_eq!(combined["recovered"]["undone"], true, "{combined}");
}

#[test]
fn tickets_reload_asks_for_each_dirty_design_in_turn() {
    let mut goal = Goal::with_branches(&[]);
    let mut opened = Vec::new();
    for name in ["A.sc", "B.sc"] {
        let path = goal.root.join(name);
        let mut session = Session::default();
        session.execute("solid.box", &json!({"length": 2, "width": 3, "height": 4})).unwrap();
        session.path = Some(path.to_string_lossy().into_owned());
        std::fs::write(&path, solidcraft_engine::io::write_design(&session.doc)).unwrap();
        ui::documents::open_tab(&mut goal.app, session).unwrap();
        opened.push(path.to_string_lossy().into_owned());
    }
    // Both added designs have unsaved edits.
    ui::documents::switch(&mut goal.app, 1);
    goal.app.session.execute("solid.sphere", &json!({"diameter": 2})).unwrap();
    ui::documents::switch(&mut goal.app, 2);
    goal.app.session.execute("solid.sphere", &json!({"diameter": 3})).unwrap();
    ui::tickets::test_reload_after_delivery(&mut goal.app, &opened);
    let queued = ui::tickets::test_reload_queue(&goal.app);
    assert_eq!(queued.iter().map(|(path, _)| path.as_str()).collect::<Vec<_>>(), opened,
        "{queued:?}");
    ui::tickets::test_answer_reload(&mut goal.app, false);
    assert_eq!(ui::tickets::test_reload_queue(&goal.app).len(), 1, "the next design is asked");
    assert!(ui::documents::open_sessions(&goal.app).iter().any(|session| {
        session.path.as_deref() == Some(opened[0].as_str()) && session.is_dirty()
    }), "keeping the first design leaves it as it was");
    ui::tickets::test_answer_reload(&mut goal.app, true);
    assert!(ui::tickets::test_reload_queue(&goal.app).is_empty());
    let until = Instant::now() + Duration::from_secs(10);
    while !goal.app.file_load.idle() {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "the discarded design did not reload");
        std::thread::yield_now();
    }
    assert!(ui::documents::open_sessions(&goal.app).iter().any(|session| {
        session.path.as_deref() == Some(opened[1].as_str()) && !session.is_dirty()
    }), "discarding the second design reloads it from the file");
    assert!(ui::documents::open_sessions(&goal.app).iter().any(|session| {
        session.path.as_deref() == Some(opened[0].as_str()) && session.is_dirty()
    }), "the kept design is untouched");
}

#[test]
fn tickets_save_lands_in_the_tab_that_started_it() {
    let mut goal = Goal::with_branches(&[]);
    goal.app.session.execute("solid.sphere", &json!({"diameter": 5})).unwrap();
    assert!(goal.app.session.is_dirty());
    // Another design is open when the save of the first starts; switching to it while the
    // save runs must not let the save replace the design now shown.
    let mut other = Session::default();
    other.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    ui::documents::open_tab(&mut goal.app, other).unwrap();
    ui::documents::test_switch(&mut goal.app, 0);
    assert_eq!(goal.app.session.path.as_deref(), Some(goal.root.join("Box.sc").to_string_lossy().as_ref()));
    assert!(ui::save_job::start(&mut goal.app, "file.save", json!({})), "the save runs on a worker");
    ui::documents::test_switch(&mut goal.app, 1);
    let active = goal.app.session.uid;
    ui::save_job::tick(&mut goal.app, true);
    assert_eq!(goal.app.session.uid, active, "the save switched tabs");
    assert!(goal.app.status.as_ref().is_none_or(|(text, _, _)| !text.contains("replaced")),
        "{:?}", goal.app.status);
    ui::documents::switch(&mut goal.app, 0);
    assert_eq!(goal.app.session.path.as_deref(), Some(goal.root.join("Box.sc").to_string_lossy().as_ref()));
    assert!(!goal.app.session.is_dirty(), "the save was taken up in its own tab");
}

#[test]
fn tickets_unrelated_project_save_does_not_block_delivery() {
    let mut goal = Goal::with_branches(&[]);
    let other = std::env::temp_dir().join(format!("intcad-other-project-{}-{}.sc", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    let mut session = Session::default();
    session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    session.path = Some(other.to_string_lossy().into_owned());
    let uid = session.uid;
    ui::documents::open_tab(&mut goal.app, session).unwrap();
    ui::documents::switch(&mut goal.app, 0);
    ui::save_job::begin_test_save(&mut goal.app, uid);
    let state = goal.state();
    let context = state["workItemsContext"].as_str().unwrap().to_string();
    let main = goal.git.resolve("refs/heads/main").unwrap();
    let result = goal.send(json!({
        "type": "ticket_work_items_delivery_open", "context": context,
        "target": "refs/heads/main", "targetTip": main,
    }));
    ui::save_job::end_test_save(&mut goal.app);
    assert!(result.is_ok(), "an unrelated project's save must not block: {result:?}");
}

#[test]
fn tickets_delivery_confirmation_rechecks_the_guard_before_publishing() {
    let (mut fixture, tip, _) = prepare_delivery(|fixture| {
        fixture.git.text(&["checkout", "-q", "main"]).unwrap();
    });
    let uid = fixture.app.session.uid;
    ui::save_job::begin_test_save(&mut fixture.app, uid);
    fixture.frame(vec![], false, |_| {});
    ui::save_job::end_test_save(&mut fixture.app);
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), tip, "the save blocked publication");
    let state = fixture.state();
    assert_eq!(state["workItemsDeliveryChange"]["status"], "failed", "{state}");
    assert!(state["workItemsDeliveryChange"]["error"]["details"].as_str()
        .is_some_and(|error| error.contains("Wait for the current save")), "{state}");
    assert_eq!(state["workItemsDeliveryChange"]["error"]["situation"], "refused", "{state}");
    assert_eq!(state["workItemsDeliveryChange"]["error"]["refusal"], "wait_for_save", "{state}");
}

#[test]
fn tickets_guard_isolates_a_right_to_left_path() {
    let mut goal = Goal::with_branches(&[]);
    let path = goal.root.join("עברית.sc");
    let mut session = Session::default();
    session.execute("solid.box", &json!({"length": 2, "width": 3, "height": 4})).unwrap();
    session.path = Some(path.to_string_lossy().into_owned());
    std::fs::write(&path, solidcraft_engine::io::write_design(&session.doc)).unwrap();
    ui::documents::open_tab(&mut goal.app, session).unwrap();
    goal.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    let state = goal.state();
    let context = state["workItemsContext"].as_str().unwrap().to_string();
    let main = goal.git.resolve("refs/heads/main").unwrap();
    let error = goal.send(json!({
        "type": "ticket_work_items_delivery_open", "context": context,
        "target": "refs/heads/main", "targetTip": main,
    })).unwrap_err();
    assert!(error.contains("עברית.sc"), "{error}");
    assert!(error.contains('\u{2068}') && error.contains('\u{2069}'), "the path is bidi-isolated: {error}");
}

#[test]
fn tickets_guard_refusal_clears_after_a_successful_open() {
    let mut goal = Goal::with_branches(&[]);
    goal.app.session.execute("solid.sphere", &json!({"diameter": 5})).unwrap();
    let state = goal.state();
    let context = state["workItemsContext"].as_str().unwrap().to_string();
    let main = goal.git.resolve("refs/heads/main").unwrap();
    let open = |goal: &mut Goal| goal.send(json!({
        "type": "ticket_work_items_delivery_open", "context": context,
        "target": "refs/heads/main", "targetTip": main,
    }));
    open(&mut goal).unwrap_err();
    assert!(goal.state()["workItems"]["comparisonError"]["details"].as_str()
        .is_some_and(|error| error.contains("Save or discard")), "the refusal is shown");
    assert_eq!(goal.state()["workItems"]["comparisonError"]["situation"], "refused");
    assert!(goal.state()["workItems"]["comparisonError"]["refusal"].is_string());
    goal.app.run("file.save", json!({})).unwrap();
    assert!(!goal.app.session.is_dirty());
    open(&mut goal).unwrap();
    assert!(goal.state()["workItems"]["comparisonError"].is_null(), "the next open clears the refusal");
}

#[test]
fn tickets_guard_sees_saves_and_loads_in_this_checkout() {
    let mut goal = Goal::with_branches(&[]);
    let state = goal.state();
    let context = state["workItemsContext"].as_str().unwrap().to_string();
    let main = goal.git.resolve("refs/heads/main").unwrap();
    let open = |goal: &mut Goal| goal.send(json!({
        "type": "ticket_work_items_delivery_open", "context": context,
        "target": "refs/heads/main", "targetTip": main,
    }));
    let uid = goal.app.session.uid;
    ui::save_job::begin_test_save(&mut goal.app, uid);
    let error = open(&mut goal).unwrap_err();
    assert!(error.contains("Wait for the current save"), "{error}");
    let mut replacement = Session::default();
    replacement.path = Some(goal.root.join("Box.sc").to_string_lossy().into_owned());
    goal.app.session = replacement;
    let error = open(&mut goal).unwrap_err();
    assert!(error.contains("Wait for the current save"), "a replaced session's save still holds its file: {error}");
    ui::save_job::end_test_save(&mut goal.app);
    ui::save_job::begin_test_save_unsaved(&mut goal.app, goal.root.clone());
    let error = open(&mut goal).unwrap_err();
    assert!(error.contains("Wait for the current save"), "an unsaved save still holds its project: {error}");
    ui::save_job::end_test_save(&mut goal.app);
    ui::tickets::test_file_load_busy(&mut goal.app, Some(&goal.root.join("Box.sc").to_string_lossy()));
    let error = open(&mut goal).unwrap_err();
    ui::tickets::test_file_load_busy(&mut goal.app, None);
    assert!(error.contains("Wait for the current save or file load"), "{error}");
}

#[test]
fn tickets_formal_delivery_confirmation_guard_is_visible() {
    let mut goal = Goal::with_branches(&[]);
    let task = format!("refs/heads/task/{}", "goal");
    let task_tip = goal.git.resolve(&task).unwrap();
    let mut changed = Session::default();
    changed.execute("solid.box", &json!({"length": 12, "width": 7, "height": 3})).unwrap();
    let delivered = solidcraft_engine::io::write_design(&changed.doc);
    let tree = goal.git.tree_from(Some(&task_tip), &[("Box.sc".into(), Some(delivered))]).unwrap();
    let source = goal.git.commit_object(&tree, &[task_tip], "design change\n").unwrap();
    goal.git.text(&["update-ref", &task, &source]).unwrap();
    goal.tip = source;
    let state = goal.state();
    let context = state["workItemsContext"].as_str().unwrap().to_string();
    goal.send(json!({"type": "ticket_work_items_refresh", "context": context})).unwrap();
    let main = goal.git.resolve("refs/heads/main").unwrap();
    goal.send(json!({
        "type": "ticket_work_items_delivery_open", "context": context,
        "target": "refs/heads/main", "targetTip": main,
    })).unwrap();
    let state = goal.state();
    let comparison = state["workItems"]["comparison"]["id"].as_str().unwrap().to_string();
    goal.send(json!({
        "type": "ticket_work_items_compare_prepare", "context": context, "comparison": comparison,
    })).unwrap();
    let state = goal.state();
    let candidate = state["workItems"]["comparison"]["candidate"]["tree"].as_str()
        .unwrap_or_else(|| panic!("the candidate is ready: {state}")).to_string();
    goal.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    let error = goal.send(json!({
        "type": "ticket_work_items_delivery_confirm", "context": context, "comparison": comparison,
        "targetTip": main, "tree": candidate,
    })).unwrap_err();
    assert!(error.contains("Save or discard") && error.contains("Box.sc"), "{error}");
    let state = goal.state();
    assert!(state["workItems"]["comparisonError"]["details"].as_str()
        .is_some_and(|error| error.contains("Save or discard")), "{state}");
    assert_eq!(state["workItems"]["comparisonError"]["situation"], "refused", "{state}");
    assert!(state["workItems"]["comparisonError"]["refusal"].is_string(), "{state}");
    assert_eq!(goal.git.resolve("refs/heads/main").unwrap(), main, "nothing published");
}

#[test]
fn tickets_delivery_guard_refusal_reaches_the_page_and_answers_the_ask() {
    let mut goal = Goal::with_branches(&[]);
    goal.app.session.execute("solid.sphere", &json!({"diameter": 5})).unwrap();
    let state = goal.state();
    let context = state["workItemsContext"].as_str().unwrap().to_string();
    let main = goal.git.resolve("refs/heads/main").unwrap();
    let error = goal.send(json!({
        "type": "ticket_work_items_delivery_open", "context": context,
        "target": "refs/heads/main", "targetTip": main, "ask": 41,
    })).unwrap_err();
    assert!(error.contains("Save or discard") && error.contains("Box.sc"), "{error}");
    let state = goal.state();
    assert!(state["workItems"]["comparisonError"]["details"].as_str()
        .is_some_and(|error| error.contains("Save or discard") && error.contains("Box.sc")), "{state}");
    assert_eq!(state["workItems"]["comparisonError"]["situation"], "refused", "{state}");
    assert!(state["workItems"]["comparisonError"]["refusal"].is_string(), "{state}");
    assert!(goal.app.tickets.answered.iter().any(|(_, ask, ok)| *ask == Some(41) && !*ok),
        "the page's ask is answered with the refusal: {:?}", goal.app.tickets.answered);
}

#[test]
fn tickets_delivery_preview_guard_refusal_is_a_failed_page_reply() {
    let (mut fixture, history) = delivered_history();
    fixture.git.text(&["checkout", "-q", "main"]).unwrap();
    fixture.app.session.execute("solid.sphere", &json!({"diameter": 5})).unwrap();
    let mut preview = delivery_preview(&mut fixture, &history);
    preview["ask"] = 42.into();
    let error = fixture.send(preview).unwrap_err();
    assert!(error.contains("Save or discard") && error.contains("Box.sc"), "{error}");
    let state = fixture.state();
    let reply = &state["workItemsDeliveryChange"];
    assert_eq!(reply["status"], "failed", "{state}");
    assert!(reply["error"]["details"].as_str()
        .is_some_and(|error| error.contains("Save or discard") && error.contains("Box.sc")), "{state}");
    assert_eq!(reply["error"]["situation"], "refused", "{state}");
    assert!(reply["error"]["refusal"].is_string(), "{state}");
    assert!(fixture.app.tickets.answered.iter().any(|(_, ask, ok)| *ask == Some(42) && !*ok),
        "the page's ask is answered with the refusal: {:?}", fixture.app.tickets.answered);
}

#[test]
fn tickets_save_that_finishes_after_a_reload_is_not_taken_up() {
    let mut goal = Goal::with_branches(&[]);
    let path = goal.root.join("SaveRace.sc");
    assert!(ui::save_job::start(&mut goal.app, "file.save_as", json!({"path": path.to_string_lossy()})),
        "the save runs on a worker");
    // A delivery reload replaces the design while the save is still being written.
    let mut replacement = Session::default();
    replacement.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    let features = replacement.doc.features.len();
    goal.app.session = replacement;
    ui::save_job::tick(&mut goal.app, true);
    assert_eq!(goal.app.session.doc.features.len(), features, "the stale save adopted its copy");
    assert!(goal.app.session.path.is_none(), "the stale save named the replacement");
    assert!(goal.app.status.as_ref().is_some_and(|(text, _, error)| *error && text.contains("replaced")),
        "{:?}", goal.app.status);
}

#[test]
fn tickets_delivery_and_undo_refuse_unsaved_edits_in_the_checked_out_target() {
    let mut goal = Goal::with_branches(&[]);
    goal.app.session.execute("solid.sphere", &json!({"diameter": 5})).unwrap();
    assert!(goal.app.session.is_dirty());
    let features = goal.app.session.doc.features.len();
    let state = goal.state();
    let context = state["workItemsContext"].as_str().unwrap().to_string();
    let main = goal.git.resolve("refs/heads/main").unwrap();
    let error = goal.send(json!({
        "type": "ticket_work_items_delivery_open", "context": context,
        "target": "refs/heads/main", "targetTip": main,
    })).unwrap_err();
    assert!(error.contains("Save or discard") && error.contains("Box.sc"), "{error}");
    assert!(goal.app.session.is_dirty());
    assert_eq!(goal.app.session.doc.features.len(), features);

    let (mut undo, history) = delivered_history();
    undo.git.text(&["checkout", "-q", "main"]).unwrap();
    undo.app.session.execute("solid.sphere", &json!({"diameter": 5})).unwrap();
    let dirty_features = undo.app.session.doc.features.len();
    let preview = delivery_preview(&mut undo, &history);
    let error = undo.send(preview.clone()).unwrap_err();
    assert!(error.contains("Save or discard") && error.contains("Box.sc"), "{error}");
    let mut restore = preview;
    restore["change"] = json!({"operation": "restore", "version": "delivery", "path": "Box.sc"});
    let error = undo.send(restore).unwrap_err();
    assert!(error.contains("Save or discard") && error.contains("Box.sc"), "{error}");
    assert!(undo.app.session.is_dirty());
    assert_eq!(undo.app.session.doc.features.len(), dirty_features);
}

#[test]
fn a_failed_delivery_rescans_recovery_without_refresh() {
    let mut goal = Goal::with_branches(&[]);
    use_non_goal_delivery_item(&mut goal);
    let task = format!("refs/heads/task/{}", "goal");
    let task_tip = goal.git.resolve(&task).unwrap();
    let mut changed = Session::default();
    changed.execute("solid.box", &json!({"length": 12, "width": 7, "height": 3})).unwrap();
    let delivered = solidcraft_engine::io::write_design(&changed.doc);
    let tree = goal.git.tree_from(Some(&task_tip), &[("Box.sc".into(), Some(delivered))]).unwrap();
    let source = goal.git.commit_object(&tree, &[task_tip], "design change\n").unwrap();
    goal.git.text(&["update-ref", &task, &source]).unwrap();
    goal.tip = source;
    let state = goal.state();
    let context = state["workItemsContext"].as_str().unwrap().to_string();
    goal.send(json!({"type":"ticket_work_items_refresh","context":context})).unwrap();
    let main = goal.git.resolve("refs/heads/main").unwrap();
    goal.send(json!({"type":"ticket_work_items_delivery_open","context":context,"target":"refs/heads/main","targetTip":main})).unwrap();
    let comparison = goal.state()["workItems"]["comparison"]["id"].as_str().unwrap().to_string();
    goal.send(json!({"type":"ticket_work_items_compare_prepare","context":context,"comparison":comparison})).unwrap();
    let candidate = goal.state()["workItems"]["comparison"]["candidate"]["tree"].as_str().unwrap().to_string();
    intcad_project::work_items::set_test_publication_failure(true);
    let error = goal.send(json!({"type":"ticket_work_items_delivery_confirm","context":context,"comparison":comparison,"targetTip":main,"tree":candidate})).unwrap_err();
    intcad_project::work_items::set_test_publication_failure(false);
    assert!(error.contains("injected publication failure"), "{error}");
    ui::tickets::tick(&mut goal.app);
    let journals = std::fs::read_dir(goal.git.private("journal").unwrap()).unwrap()
        .filter_map(Result::ok).filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json")).count();
    assert_eq!(journals, 0, "the failed delivery journal is recovered without Refresh");
}

#[test]
fn a_deferred_failed_delivery_rescan_keeps_its_recovery_admission() {
    let mut goal = Goal::with_branches(&[]);
    use_non_goal_delivery_item(&mut goal);
    let task = format!("refs/heads/task/{}", "goal");
    let task_tip = goal.git.resolve(&task).unwrap();
    let mut changed = Session::default();
    changed.execute("solid.box", &json!({"length": 12, "width": 7, "height": 3})).unwrap();
    let delivered = solidcraft_engine::io::write_design(&changed.doc);
    let tree = goal.git.tree_from(Some(&task_tip), &[("Box.sc".into(), Some(delivered))]).unwrap();
    let source = goal.git.commit_object(&tree, &[task_tip], "design change\n").unwrap();
    goal.git.text(&["update-ref", &task, &source]).unwrap();
    goal.tip = source;
    let state = goal.state();
    let context = state["workItemsContext"].as_str().unwrap().to_string();
    goal.send(json!({"type":"ticket_work_items_refresh","context":context})).unwrap();
    let main = goal.git.resolve("refs/heads/main").unwrap();
    goal.send(json!({"type":"ticket_work_items_delivery_open","context":context,"target":"refs/heads/main","targetTip":main})).unwrap();
    let comparison = goal.state()["workItems"]["comparison"]["id"].as_str().unwrap().to_string();
    goal.send(json!({"type":"ticket_work_items_compare_prepare","context":context,"comparison":comparison})).unwrap();
    let candidate = goal.state()["workItems"]["comparison"]["candidate"]["tree"].as_str().unwrap().to_string();
    intcad_project::work_items::set_test_publication_failure(true);
    let error = goal.send(json!({"type":"ticket_work_items_delivery_confirm","context":context,"comparison":comparison,"targetTip":main,"tree":candidate})).unwrap_err();
    intcad_project::work_items::set_test_publication_failure(false);
    assert!(error.contains("injected publication failure"), "{error}");
    // The admitted write's rescan is deferred behind a save; a read retry happens in between.
    let uid = goal.app.session.uid;
    ui::save_job::begin_test_save(&mut goal.app, uid);
    ui::tickets::tick(&mut goal.app);
    let context = goal.state()["workItemsContext"].as_str().unwrap().to_string();
    let _ = goal.send(json!({"type":"ticket_work_items_refresh","context":context}));
    ui::tickets::tick(&mut goal.app);
    ui::save_job::end_test_save(&mut goal.app);
    for _ in 0..4 { ui::tickets::tick(&mut goal.app); goal.web.logic(&mut goal.app, &goal.ctx); }
    let journals = std::fs::read_dir(goal.git.private("journal").unwrap()).unwrap()
        .filter_map(Result::ok).filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json")).count();
    assert_eq!(journals, 0, "the deferred admitted write lost its recovery admission");
}

#[test]
fn tickets_delivery_into_the_open_main_reloads_the_design_session() {
    let mut goal = Goal::with_branches(&[]);
    use_non_goal_delivery_item(&mut goal);
    let task = format!("refs/heads/task/{}", "goal");
    let task_tip = goal.git.resolve(&task).unwrap();
    let mut changed = Session::default();
    changed.execute("solid.box", &json!({"length": 12, "width": 7, "height": 3})).unwrap();
    std::sync::Arc::make_mut(&mut changed.doc).name = "Box".into();
    let delivered = solidcraft_engine::io::write_design(&changed.doc);
    let tree = goal.git.tree_from(Some(&task_tip), &[("Box.sc".into(), Some(delivered.clone()))]).unwrap();
    let source = goal.git.commit_object(&tree, &[task_tip], "design change\n").unwrap();
    goal.git.text(&["update-ref", &task, &source]).unwrap();
    goal.tip = source;

    let state = goal.state();
    let context = state["workItemsContext"].as_str().unwrap().to_string();
    goal.send(json!({"type": "ticket_work_items_refresh", "context": context})).unwrap();
    let main = goal.git.resolve("refs/heads/main").unwrap();
    goal.send(json!({
        "type": "ticket_work_items_delivery_open", "context": context,
        "target": "refs/heads/main", "targetTip": main,
    })).unwrap();
    let state = goal.state();
    let comparison = state["workItems"]["comparison"]["id"].as_str().unwrap().to_string();
    goal.send(json!({
        "type": "ticket_work_items_compare_prepare", "context": context, "comparison": comparison,
    })).unwrap();
    let state = goal.state();
    let candidate = state["workItems"]["comparison"]["candidate"]["tree"].as_str()
        .unwrap_or_else(|| panic!("the checked-out delivery candidate is ready: {state}")).to_string();
    goal.send(json!({
        "type": "ticket_work_items_delivery_confirm", "context": context, "comparison": comparison,
        "targetTip": main, "tree": candidate,
    })).unwrap();

    ui::tickets::tick(&mut goal.app);
    let until = Instant::now() + Duration::from_secs(10);
    while !goal.app.file_load.idle() {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < until, "the delivered design did not reload");
        std::thread::yield_now();
    }
    assert_eq!(solidcraft_engine::io::write_design(&goal.app.session.doc), delivered);
    assert_eq!(goal.git.resolve("refs/heads/main").unwrap(), goal.git.resolve("HEAD").unwrap());
    assert!(goal.git.status().unwrap().is_empty());
}

#[test]
fn tickets_delivery_notice_survives_the_open_design_reload() {
    let mut fixture = Goal::with_branches(&[]);
    let uid = fixture.app.session.uid;
    let (commit, receipt, _base, delivered) = deliver_checked_out_change(&mut fixture);
    settle_delivery_reload(&mut fixture);
    assert_ne!(fixture.app.session.uid, uid, "the delivery did not really reload the open design");
    assert_eq!(solidcraft_engine::io::write_design(&fixture.app.session.doc), delivered,
        "the reloaded design is not the delivered one");
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), commit);
    assert_eq!(fixture.git.resolve("HEAD").unwrap(), commit);
    let state = fixture.state();
    let notice = &state["workItemsNotice"];
    assert_eq!(notice["outcome"], "recorded", "the delivered result was lost after the reload: {state}");
    assert_eq!(notice["operation"], "delivered", "{state}");
    assert_eq!(notice["commit"], commit, "{state}");
    assert_eq!(notice["receiptPath"], receipt, "{state}");
    assert_eq!(notice["paths"], json!(["Box.sc"]), "{state}");
    assert!(notice["at"].as_u64().is_some(), "the notice records when it happened: {state}");
    for language in ["en", "zh"] {
        fixture.app.preferences.language = language.into();
        let notice = fixture.state()["workItemsNotice"].clone();
        assert!(notice["headline"].as_str().unwrap().contains("Box.sc"), "{language}: {notice}");
        if language == "zh" {
            let item = notice["itemName"].as_str().unwrap();
            assert_eq!(notice["headline"], format!("对 {item} 的更改已确认并交付到此项目。涉及的设计：Box.sc。"));
        }
    }
}

fn cancelled_restore() -> (Goal, usize, usize, Temp, String) {
    let mut fixture = Goal::with_branches(&[]);
    let path_a = fixture.root.join("Box.sc");
    let (delivery, _, _, delivered) = deliver_checked_out_change(&mut fixture);
    settle_delivery_reload(&mut fixture);
    let (root_b, uid_b, _owner_b) = open_second_project(&mut fixture.app);
    close_and_reopen_by_dialog(&mut fixture, &path_a);
    let history = open_goal_history(&mut fixture, &delivery);
    let preview = restore_preview(&mut fixture, &history);
    fixture.post(preview.clone());
    fixture.settle();
    let review = fixture.state()["workItemsDeliveryChange"]["review"].clone();
    let preparation = ui::tickets::test_stall_next_tickets_worker(&mut fixture.app);
    fixture.post(delivery_confirm(&preview, &review));
    assert_eq!(fixture.state()["workItemsDeliveryChange"]["status"], "pending");
    assert!(!ui::tickets::goal_publishing(&fixture.app));

    let b = ui::documents::open_sessions(&fixture.app).iter().position(|session| session.uid == uid_b).unwrap();
    ui::documents::switch(&mut fixture.app, b);
    fixture.web.logic(&mut fixture.app, &fixture.ctx);
    fixture.web.finish_goal_frame(&mut fixture.app, &fixture.ctx);
    preparation.send(()).unwrap();
    fixture.settle();
    let state_b = fixture.state();
    assert!(fixture.app.session.path.as_deref().unwrap().starts_with(root_b.to_str().unwrap()));
    assert!(state_b["workItemsUnrecorded"]["error"].is_null(), "{state_b}");
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), delivery);
    assert_eq!(std::fs::read(&path_a).unwrap(), delivered);

    let a = ui::documents::open_sessions(&fixture.app).iter()
        .position(|session| session.path.as_deref() == path_a.to_str()).unwrap();
    fixture.app.status = None;
    (fixture, a, b, _owner_b, delivery)
}

fn shows_cancelled_restore(fixture: &mut Goal) -> bool {
    shows_design_notice(fixture, "Switching designs stopped the confirmed change.")
}

fn shows_design_notice(fixture: &mut Goal, message: &str) -> bool {
    fn contains_notice(shape: &egui::Shape, message: &str) -> bool {
        match shape {
            egui::Shape::Text(text) => text.galley.text().contains(message),
            egui::Shape::Vec(shapes) => shapes.iter().any(|shape| contains_notice(shape, message)),
            _ => false,
        }
    }
    ui::scenario::clear_handles();
    fixture.app.logic(&fixture.ctx);
    fixture.frame(vec![], false, |_| {}).shapes.iter().any(|shape| contains_notice(&shape.shape, message))
}

#[test]
fn tickets_restore_confirmation_leaves_a_result_when_its_project_tab_changes() {
    let (mut fixture, a, b, _owner_b, _) = cancelled_restore();
    fixture.app.preferences.right_rail_open = "files".into();
    ui::documents::switch(&mut fixture.app, a);
    assert!(shows_cancelled_restore(&mut fixture), "A had no native result with Files open");
    ui::documents::switch(&mut fixture.app, b);
    assert!(!shows_cancelled_restore(&mut fixture), "B showed A's cancellation");
    ui::documents::switch(&mut fixture.app, a);
    fixture.app.preferences.right_rail_open = "tickets".into();
    assert!(shows_cancelled_restore(&mut fixture), "A had no native result with Tickets open");
    assert!(fixture.state()["workItemsUnrecorded"]["error"].is_null(), "do not show the generic failure as well");
}

#[test]
fn tickets_cancelled_restore_clears_on_account_switch() {
    for visible in [false, true] {
        let (mut fixture, a, _, _owner_b, _) = cancelled_restore();
        if visible {
            ui::documents::switch(&mut fixture.app, a);
            assert!(shows_cancelled_restore(&mut fixture));
        }
        fixture.app.account = ui::account::State::with_port(Box::new(Account::lifecycle(
            "bob", ui::account::LifecycleEvent::AccountSwitched,
        )));
        fixture.app.drain_account_lifecycle();
        ui::documents::switch(&mut fixture.app, a);
        assert!(!shows_cancelled_restore(&mut fixture), "Bob saw Alice's cancellation (visible={visible})");
        fixture.app.account = ui::account::State::with_port(Box::new(Account::lifecycle(
            "alice", ui::account::LifecycleEvent::AccountSwitched,
        )));
        fixture.app.drain_account_lifecycle();
        assert!(!shows_cancelled_restore(&mut fixture), "the old notice came back with Alice (visible={visible})");
    }
}

#[test]
fn tickets_cancelled_restore_clears_on_reconfirmation() {
    let (mut fixture, a, _, _owner_b, delivery) = cancelled_restore();
    ui::documents::switch(&mut fixture.app, a);
    assert!(shows_cancelled_restore(&mut fixture));
    let history = open_goal_history(&mut fixture, &delivery);
    let preview = restore_preview(&mut fixture, &history);
    fixture.post(preview.clone());
    fixture.settle();
    let review = fixture.state()["workItemsDeliveryChange"]["review"].clone();
    assert!(shows_cancelled_restore(&mut fixture), "reopening the review cleared the notice before confirmation");
    let preparation = ui::tickets::test_stall_next_tickets_worker(&mut fixture.app);
    fixture.post(delivery_confirm(&preview, &review));
    assert_eq!(fixture.state()["workItemsDeliveryChange"]["status"], "pending");
    assert!(!shows_cancelled_restore(&mut fixture), "confirmation left the old notice visible");
    preparation.send(()).unwrap();
    fixture.settle();
}

#[test]
fn tickets_cancelled_restore_stays_dismissed_across_tabs() {
    let (mut fixture, a, b, _owner_b, _) = cancelled_restore();
    ui::documents::switch(&mut fixture.app, a);
    assert!(shows_cancelled_restore(&mut fixture));
    let pos = ui::scenario::handle_at("toast:cancelled_delivery:close")
        .or_else(|| ui::scenario::handle_at("toast:status:close")).expect("the notice has a close button");
    for pressed in [true, false] {
        fixture.frame(vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        }], false, |_| {});
    }
    assert!(!shows_cancelled_restore(&mut fixture), "the close button did not dismiss the notice");
    ui::documents::switch(&mut fixture.app, b);
    ui::documents::switch(&mut fixture.app, a);
    assert!(!shows_cancelled_restore(&mut fixture), "the dismissed notice came back");
}

#[test]
fn tickets_caption_quit_waits_for_an_admitted_restore_but_not_for_checkout_verification() {
    for unreadable in [false, true] {
        let mut fixture = Goal::new();
        let (delivery, _, base, _) = deliver_checked_out_change(&mut fixture);
        settle_delivery_reload(&mut fixture);
        let history = open_goal_history(&mut fixture, &delivery);
        let preview = restore_preview(&mut fixture, &history);
        prepare_notice_change(&mut fixture, preview);
        let release = fixture.park_after_publication_writer_check();
        fixture.app.preferences.right_rail_open = "files".into();
        ui::titlebar::window_action(&mut fixture.app, &fixture.ctx, "close").unwrap();
        fixture.app.logic(&fixture.ctx);
        assert!(!fixture.app.quit_requested, "Quit interrupted an admitted restore");
        release.send(()).unwrap();
        fixture.ready();
        let manifest = fixture.root.join(".intcad/project.toml");
        if unreadable {
            std::fs::write(&manifest, b"[incomplete").unwrap();
        }
        fixture.app.logic(&fixture.ctx);
        assert!(fixture.app.quit_requested, "Quit did not resume after the publication worker ended");
        assert_ne!(fixture.git.resolve(DELIVERY_REF).unwrap(), delivery);
        assert_eq!(std::fs::read(fixture.root.join("Box.sc")).unwrap(), base);
        if unreadable {
            assert!(ui::tickets::goal_publishing(&fixture.app), "the result should still await checkout verification");
        }
    }
}

#[test]
fn tickets_checked_out_delivery_accepts_stale_index_stat_data() {
    let mut fixture = Goal::new();
    let (_, delivered) = change_goal_design(&mut fixture);
    let confirm = prepare_notice_comparison(&mut fixture, DELIVERY_REF);
    make_box_index_stat_stale(&fixture);
    fixture.send(confirm).unwrap();
    let state = fixture.state();
    assert_eq!(state["workItemsNotice"]["outcome"], "recorded", "delivery should not need recovery: {}", state["workItems"]["comparison"]);
    settle_delivery_reload(&mut fixture);
    assert_design_matches(&fixture, &delivered);
}

fn make_box_index_stat_stale(fixture: &Goal) {
    std::fs::File::open(fixture.root.join("Box.sc")).unwrap()
        .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(10)).unwrap();
}

#[test]
fn tickets_checked_out_undo_and_restore_accept_stale_index_stat_data() {
    for undo in [true, false] {
        let mut fixture = Goal::new();
        let (delivery, _, base, _) = deliver_checked_out_change(&mut fixture);
        settle_delivery_reload(&mut fixture);
        let history = open_goal_history(&mut fixture, &delivery);
        let preview = if undo { delivery_preview(&mut fixture, &history) }
            else { restore_preview(&mut fixture, &history) };
        fixture.post(preview.clone());
        fixture.settle();
        let review = fixture.state()["workItemsDeliveryChange"]["review"].clone();
        make_box_index_stat_stale(&fixture);
        fixture.post(delivery_confirm(&preview, &review));
        fixture.settle();
        let state = fixture.state();
        assert_eq!(state["workItemsDeliveryChange"]["result"]["status"], "recorded",
            "undo={undo}: {}", state["workItemsDeliveryChange"]);
        assert_ne!(fixture.git.resolve(DELIVERY_REF).unwrap(), delivery);
        settle_delivery_reload(&mut fixture);
        assert_design_matches(&fixture, &base);
    }
}

#[test]
fn tickets_checked_out_undo_rechecks_the_delivery_jsons_after_stat_changes() {
    for changed in [false, true] {
        let mut fixture = Goal::new();
        let (delivery, _, base, _) = deliver_checked_out_change(&mut fixture);
        settle_delivery_reload(&mut fixture);
        let history = open_goal_history(&mut fixture, &delivery);
        let preview = delivery_preview(&mut fixture, &history);
        fixture.post(preview.clone());
        fixture.settle();
        let review = fixture.state()["workItemsDeliveryChange"]["review"].clone();
        let paths = fixture.git.text(&["diff-tree", "-r", "--name-only", &format!("{delivery}^1"), &delivery]).unwrap();
        let mut edited = None;
        for (index, path) in paths.lines().filter(|path| path.starts_with(".intcad/work-items/") && path.ends_with(".json")).enumerate() {
            let path = fixture.root.join(path);
            let mut bytes = std::fs::read(&path).unwrap();
            if changed && index == 0 {
                bytes.push(b' ');
                edited = Some((path.clone(), bytes.clone()));
            }
            let fresh = path.with_extension("copied");
            std::fs::write(&fresh, bytes).unwrap();
            std::fs::File::open(&fresh).unwrap()
                .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(10)).unwrap();
            std::fs::rename(fresh, path).unwrap();
        }
        assert_eq!(edited.is_some(), changed);
        assert!(paths.lines().filter(|path| path.starts_with(".intcad/work-items/") && path.ends_with(".json")).count() > 1);
        fixture.post(delivery_confirm(&preview, &review));
        fixture.settle();
        let state = fixture.state();
        let result = &state["workItemsDeliveryChange"]["result"];
        if let Some((path, bytes)) = edited {
            assert_eq!(result["status"], "refused", "{result}");
            assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), delivery);
            assert_eq!(std::fs::read(path).unwrap(), bytes);
            let journal = fixture.git.git_dir().join("intcad-work-items/journal");
            assert!(!journal.exists() || std::fs::read_dir(journal).unwrap().next().is_none());
        } else {
            assert_eq!(result["status"], "recorded", "{result}");
            assert_ne!(fixture.git.resolve(DELIVERY_REF).unwrap(), delivery);
            settle_delivery_reload(&mut fixture);
            assert_design_matches(&fixture, &base);
        }
    }
}

#[test]
fn tickets_checked_out_delivery_still_refuses_changed_file_bytes() {
    let mut fixture = Goal::new();
    let base = fixture.git.resolve(DELIVERY_REF).unwrap();
    change_goal_design(&mut fixture);
    let confirm = prepare_notice_comparison(&mut fixture, DELIVERY_REF);
    let external = b"external edit, do not replace\n";
    std::fs::write(fixture.root.join("Box.sc"), external).unwrap();
    assert!(fixture.send(confirm).is_err());
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), base);
    assert_eq!(std::fs::read(fixture.root.join("Box.sc")).unwrap(), external);
    let journal = fixture.git.git_dir().join("intcad-work-items/journal");
    assert!(!journal.exists() || std::fs::read_dir(journal).unwrap().next().is_none());
}

#[test]
fn tickets_undo_notice_replaces_the_delivery_notice_after_the_reload() {
    let mut fixture = Goal::with_branches(&[]);
    let uid = fixture.app.session.uid;
    let (delivery, receipt, _base, _delivered) = deliver_checked_out_change(&mut fixture);
    settle_delivery_reload(&mut fixture);
    assert_eq!(fixture.state()["workItemsNotice"]["operation"], "delivered");

    let history = open_goal_history(&mut fixture, &delivery);
    let preview = delivery_preview(&mut fixture, &history);
    confirm_delivery_change(&mut fixture, preview);
    let undo = fixture.git.resolve(DELIVERY_REF).unwrap();
    settle_delivery_reload(&mut fixture);
    assert_ne!(fixture.app.session.uid, uid, "the undo did not really reload the open design");
    assert_design_matches(&fixture, &head_design_bytes(&fixture));
    let state = fixture.state();
    let notice = &state["workItemsNotice"];
    assert_eq!(notice["outcome"], "recorded", "{state}");
    assert_eq!(notice["operation"], "delivery_undone", "the undoing write did not replace the delivery notice: {state}");
    assert_eq!(notice["commit"], undo, "{state}");
    assert_eq!(notice["receiptPath"], receipt, "{state}");
    assert_eq!(notice["paths"], json!(["Box.sc"]), "{state}");
    for language in ["en", "zh"] {
        fixture.app.preferences.language = language.into();
        let notice = fixture.state()["workItemsNotice"].clone();
        let item = notice["itemName"].as_str().unwrap();
        let expected = if language == "zh" {
            format!("对 {item} 的交付已撤销。涉及的设计：Box.sc。")
        } else {
            format!("The delivery to {item} was undone. Changed designs: Box.sc.")
        };
        assert_eq!(notice["headline"], expected, "{language}");
    }
}

#[test]
fn tickets_delivery_review_after_undo_names_the_real_remedies() {
    for language in ["en", "zh"] {
        let (summary, next) = if language == "zh" {
            (
                "此任务的交付已被撤销，且任务此后没有更改。",
                "请更改任务后重新审查，或从任务历史中恢复已交付的文件。",
            )
        } else {
            (
                "This task's delivery was undone and the task has not changed since.",
                "Change the task and review it again, or restore the delivered files from the task's history.",
            )
        };
        let mut fixture = Goal::with_branches(&[]);
        fixture.app.preferences.language = language.into();
        let (delivery, _receipt, _base, _delivered) = deliver_checked_out_change(&mut fixture);
        settle_delivery_reload(&mut fixture);
        let history = open_goal_history(&mut fixture, &delivery);
        let preview = delivery_preview(&mut fixture, &history);
        confirm_delivery_change(&mut fixture, preview);
        settle_delivery_reload(&mut fixture);
        let undo_tip = fixture.git.resolve(DELIVERY_REF).unwrap();
        assert_ne!(undo_tip, delivery, "{language}: the delivery was not undone");

        // The same unchanged task cannot be reviewed and delivered again. The refusal names
        // the two routes that exist; it offers no action the host would reject.
        open_goal_page(&mut fixture);
        let context = fixture.state()["workItemsContext"].as_str().unwrap().to_string();
        let error = fixture.send(json!({
            "type": "ticket_work_items_delivery_open", "context": context,
            "target": DELIVERY_REF, "targetTip": undo_tip,
        })).unwrap_err();
        assert!(error.contains("delivery was undone"), "{language}: {error}");
        let state = fixture.state();
        assert!(state["workItems"]["comparison"].is_null(), "{language}: a refused review was opened: {state}");
        let error = &state["workItems"]["comparisonError"];
        assert_eq!(error["situation"], "delivery_undone", "{language}: {state}");
        assert_eq!(error["action"], "none", "{language}: {state}");
        assert_eq!(error["summary"], summary, "{language}: {state}");
        assert_eq!(error["next"], next, "{language}: {state}");
        let details = error["details"].as_str().unwrap_or_else(|| panic!("{language}: {state}"));
        assert!(details.contains("delivery was undone"), "{language}: {details}");
        assert!(details.contains(&fixture.tip), "{language}: the refused source is in details: {details}");
    }
}

#[test]
fn tickets_restore_notice_survives_the_reload_and_replaces_the_delivery_notice() {
    let mut fixture = Goal::with_branches(&[]);
    let uid = fixture.app.session.uid;
    let (delivery, receipt, _base, _delivered) = deliver_checked_out_change(&mut fixture);
    settle_delivery_reload(&mut fixture);
    assert_eq!(fixture.state()["workItemsNotice"]["operation"], "delivered");

    let history = open_goal_history(&mut fixture, &delivery);
    let preview = restore_preview(&mut fixture, &history);
    confirm_delivery_change(&mut fixture, preview);
    let restored = fixture.git.resolve(DELIVERY_REF).unwrap();
    settle_delivery_reload(&mut fixture);
    assert_ne!(fixture.app.session.uid, uid, "the restore did not really reload the open design");
    assert_design_matches(&fixture, &head_design_bytes(&fixture));
    assert_ne!(restored, delivery);
    let state = fixture.state();
    let notice = &state["workItemsNotice"];
    assert_eq!(notice["outcome"], "recorded", "{state}");
    assert_eq!(notice["operation"], "file_restored", "{state}");
    assert_eq!(notice["commit"], restored, "{state}");
    assert_eq!(notice["receiptPath"], receipt, "{state}");
    assert_eq!(notice["paths"], json!(["Box.sc"]), "{state}");
    assert_eq!(notice["file"], "Box.sc", "{state}");
}

/// Sign the window in as an account whose id differs from the computer user's display name —
/// the name `Person::shown` gives people. The override is test-support and thread-local.
fn sign_in_as(fixture: &mut Goal, account: &'static str, display_name: &str) {
    ui::tickets::test_set_computer_user_name(Some(display_name));
    fixture.app.account = ui::account::State::with_port(Box::new(Account::signed_in(account)));
    ui::tickets::pass_host(&mut fixture.app);
    // The account change opens a new window generation; the page must acknowledge it before any
    // goal or delivery command from this page is admitted.
    fixture.report_page_ready();
    assert_eq!(ui::tickets::test_computer_user_name().as_deref(), Some(display_name));
    assert_ne!(Some(display_name), Some(account), "the fixture must sign in with an id unlike its display name");
}

/// The page classifies a notice actor as self only when it equals `workItemsSelfActor.human`.
/// Assert that relation between the two values the host sends in one state, never a literal id.
fn assert_notice_actor_is_self(state: &Value, operation: &str) {
    let notice = &state["workItemsNotice"];
    assert_eq!(notice["operation"], operation, "the write left its notice: {state}");
    let self_actor = state["workItemsSelfActor"]["human"].as_str()
        .unwrap_or_else(|| panic!("signed in, the state carries the self actor: {state}"));
    let actor = notice["actor"].as_str()
        .unwrap_or_else(|| panic!("{operation}: the notice carries its actor: {state}"));
    assert_eq!(actor, self_actor,
        "{operation}: a notice for the signed-in person must carry the account id the page classifies as self: {state}");
}

#[test]
fn a_persons_own_delivery_notice_carries_their_account_id() {
    let mut fixture = Goal::with_branches(&[]);
    sign_in_as(&mut fixture, "acct_123", "Alice");
    let (commit, _, _, _) = deliver_checked_out_change(&mut fixture);
    settle_delivery_reload(&mut fixture);
    let state = fixture.state();
    assert_eq!(state["workItemsSelfActor"]["human"], "acct_123", "{state}");
    assert_eq!(state["workItemsNotice"]["commit"], commit, "{state}");
    assert_notice_actor_is_self(&state, "delivered");
    ui::tickets::test_set_computer_user_name(None);
}

#[test]
fn a_persons_own_acceptance_delivery_notice_carries_their_account_id() {
    let mut fixture = acceptance_goal();
    sign_in_as(&mut fixture, "acct_123", "Alice");
    assert_eq!(fixture.state()["workItemsSelfActor"]["human"], "acct_123");
    // Signing in opens a new window generation and retires the goal view; the person returns to
    // the goal before accepting it.
    let context = fixture.state()["workItemsContext"].clone();
    fixture.post(json!({"type":"ticket_work_items_open","context":context,"id":"goal"}));
    fixture.settle_read();
    let request = fixture.request("accept_review", "acceptance");
    fixture.send(request).unwrap();
    fixture.settle();
    let reply = fixture.state()["workItemsGoal"].clone();
    assert_eq!(reply["status"], "acceptance_ready", "{reply}");
    let mut accept = fixture.request("accept_deliver", "deliver");
    accept["type"] = json!("ticket_work_items_accept_deliver");
    accept["review"] = reply["review"]["id"].clone();
    accept["checked"] = json!([]);
    fixture.send(accept).unwrap();
    fixture.settle_publication();
    let state = fixture.state();
    assert_eq!(state["workItemsGoal"]["result"]["status"], "recorded", "{state}");
    assert_notice_actor_is_self(&state, "delivered");
    ui::tickets::test_set_computer_user_name(None);
}

#[test]
fn a_persons_own_undo_notice_carries_their_account_id() {
    let mut fixture = Goal::with_branches(&[]);
    sign_in_as(&mut fixture, "acct_123", "Alice");
    let (delivery, _, _, _) = deliver_checked_out_change(&mut fixture);
    settle_delivery_reload(&mut fixture);
    assert_notice_actor_is_self(&fixture.state(), "delivered");
    let history = open_goal_history(&mut fixture, &delivery);
    let preview = delivery_preview(&mut fixture, &history);
    confirm_delivery_change(&mut fixture, preview);
    settle_delivery_reload(&mut fixture);
    let state = fixture.state();
    assert_eq!(state["workItemsNotice"]["outcome"], "recorded", "{state}");
    assert_notice_actor_is_self(&state, "delivery_undone");
    ui::tickets::test_set_computer_user_name(None);
}

#[test]
fn a_persons_own_restore_notice_carries_their_account_id() {
    let mut fixture = Goal::with_branches(&[]);
    sign_in_as(&mut fixture, "acct_123", "Alice");
    let (delivery, _, _, _) = deliver_checked_out_change(&mut fixture);
    settle_delivery_reload(&mut fixture);
    let history = open_goal_history(&mut fixture, &delivery);
    let preview = restore_preview(&mut fixture, &history);
    confirm_delivery_change(&mut fixture, preview);
    settle_delivery_reload(&mut fixture);
    let state = fixture.state();
    assert_eq!(state["workItemsNotice"]["outcome"], "recorded", "{state}");
    assert_eq!(state["workItemsNotice"]["file"], "Box.sc", "{state}");
    assert_notice_actor_is_self(&state, "file_restored");
    ui::tickets::test_set_computer_user_name(None);
}

#[test]
fn another_accounts_notice_is_not_self_and_keeps_ids_out_of_plain_text() {
    let mut fixture = Goal::with_branches(&[]);
    sign_in_as(&mut fixture, "acct_123", "Alice");
    deliver_checked_out_change(&mut fixture);
    settle_delivery_reload(&mut fixture);
    let under_a = fixture.state();
    let a_self = under_a["workItemsSelfActor"]["human"].as_str().expect("A is signed in").to_owned();
    assert_eq!(under_a["workItemsNotice"]["actor"].as_str(), Some(a_self.as_str()),
        "A's own notice carries A's account id: {under_a}");

    sign_in_as(&mut fixture, "acct_456", "Bob");
    ui::tickets::test_account_changed(&mut fixture.app);
    let under_b = fixture.state();
    let b_self = under_b["workItemsSelfActor"]["human"].as_str().expect("B is signed in").to_owned();
    assert_ne!(b_self, a_self, "the fixture switched account: {under_b}");
    let notice = &under_b["workItemsNotice"];
    assert_eq!(notice["operation"], "delivered", "{under_b}");
    assert_eq!(notice["actor"].as_str(), Some(a_self.as_str()),
        "another account's notice keeps the account that wrote it: {under_b}");
    assert_ne!(notice["actor"].as_str(), Some(b_self.as_str()),
        "A's change is not self for B: {under_b}");
    // The page names an unknown account "Another account"; the raw id belongs to its technical
    // details only. The host's own plain text must never embed the id.
    for field in ["headline", "summary", "title", "itemName"] {
        let text = notice[field].as_str().unwrap_or_default();
        assert!(!text.contains(&a_self) && !text.contains(&b_self),
            "{field} carries no raw account id: {text:?}");
    }
    ui::tickets::test_set_computer_user_name(None);
}

#[test]
fn forced_uncertain_and_needs_recovery_notices_keep_the_hold_and_survive_the_project() {
    for (force_uncertain, expected) in [(true, "uncertain"), (false, "needs_recovery")] {
        let mut fixture = Goal::with_branches(&[]);
        let (delivery, _receipt, _base, _delivered) = deliver_checked_out_change(&mut fixture);
        settle_delivery_reload(&mut fixture);
        let history = open_goal_history(&mut fixture, &delivery);
        let preview = restore_preview(&mut fixture, &history);
        if force_uncertain {
            ui::tickets::test_force_next_delivery_change_uncertain(&fixture.root);
        } else {
            ui::tickets::test_force_next_delivery_change_needs_recovery(&fixture.root);
        }
        confirm_delivery_change(&mut fixture, preview.clone());
        let state = fixture.state();
        let notice = &state["workItemsNotice"];
        assert_eq!(notice["outcome"], expected, "the forced result was not kept: {state}");
        assert_eq!(notice["operation"], "file_restored", "{state}");
        assert!(notice["error"].is_object(), "the uncertainty keeps its typed evidence: {state}");
        assert!(ui::tickets::test_delivery_change_held(&fixture.app, &fixture.root, DELIVERY_REF),
            "the forced {expected} result did not keep the retry hold");
        let uncertain_word = state["strings"]["workItemsNoticeUncertain"].as_str().unwrap();
        let recovery_word = state["strings"]["workItemsNoticeNeedsRecovery"].as_str().unwrap();
        for wording in [uncertain_word, recovery_word] {
            assert!(!wording.to_lowercase().contains("nothing changed"), "the notice claims nothing changed: {wording}");
            assert!(!wording.to_lowercase().contains("nothing was recorded"), "the notice claims nothing was recorded: {wording}");
        }

        // A second preview is refused while the hold stands, even at the new branch tip.
        let tip = fixture.git.resolve(DELIVERY_REF).unwrap();
        let history = open_goal_history(&mut fixture, &tip);
        let second = restore_preview(&mut fixture, &history);
        fixture.post(second);
        let refused = fixture.state()["workItemsDeliveryChange"].clone();
        assert_eq!(refused["status"], "delivery_result", "{refused}");
        assert_eq!(refused["result"]["status"], "refused", "{refused}");
        assert!(refused["result"]["error"]["details"].as_str()
            .is_some_and(|details| details.contains("may have been recorded")), "{refused}");

        // The notice and its hold survive a design switch in the same project.
        open_project_tab(&mut fixture, "Other.sc");
        ui::tickets::tick(&mut fixture.app);
        let switched = fixture.state();
        assert_eq!(switched["workItemsNotice"]["outcome"], expected, "a design switch lost the notice: {switched}");
        assert!(ui::tickets::test_delivery_change_held(&fixture.app, &fixture.root, DELIVERY_REF));

        // Closing every design of the project and reopening it keeps the fact and the hold.
        loop {
            let index = ui::documents::open_sessions(&fixture.app).iter()
                .position(|session| session.path.as_deref().is_some_and(|path| std::path::Path::new(path).starts_with(&fixture.root)));
            let Some(index) = index else { break };
            ui::documents::close(&mut fixture.app, index, true);
        }
        ui::tickets::tick(&mut fixture.app);
        let mut session = Session::new(solidcraft_engine::io::read_design(&std::fs::read(fixture.root.join("Box.sc")).unwrap()).unwrap());
        session.path = Some(fixture.root.join("Box.sc").to_string_lossy().into_owned());
        session.mark_saved();
        ui::documents::open_tab(&mut fixture.app, session).unwrap();
        ui::tickets::tick(&mut fixture.app);
        let reopened = fixture.state();
        assert_eq!(reopened["workItemsNotice"]["outcome"], expected, "a tab close/reopen lost the notice: {reopened}");
        assert!(ui::tickets::test_delivery_change_held(&fixture.app, &fixture.root, DELIVERY_REF));

        // A successful recovery resolves the hold and takes the warning away.
        let context = reopened["workItemsContext"].clone();
        fixture.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
        let until = Instant::now() + Duration::from_secs(15);
        while ui::tickets::work_items_recovery_busy(&fixture.app) {
            fixture.app.logic(&fixture.ctx);
            assert!(Instant::now() < until, "the recovery did not finish");
            std::thread::yield_now();
        }
        assert!(!ui::tickets::test_delivery_change_held(&fixture.app, &fixture.root, DELIVERY_REF),
            "a successful recovery kept the retry hold");
        assert!(fixture.state()["workItemsNotice"].is_null(),
            "a resolved hold left its warning behind");
    }
}

#[test]
fn tickets_delivery_notice_is_per_project_and_dismisses_without_a_sign_in() {
    let mut fixture = Goal::with_branches(&[]);
    let (_commit, _receipt, _base, _delivered) = deliver_checked_out_change(&mut fixture);
    settle_delivery_reload(&mut fixture);
    let shown = fixture.state()["workItemsNotice"].clone();
    assert_eq!(shown["outcome"], "recorded");

    let (_root_b, _, _owner_b) = open_second_project(&mut fixture.app);
    ui::tickets::tick(&mut fixture.app);
    let other = fixture.state();
    assert!(other["workItemsNotice"].is_null(), "another project showed A's result: {other}");
    let index = ui::documents::open_sessions(&fixture.app).iter()
        .position(|session| session.path.as_deref().is_some_and(|path| std::path::Path::new(path).starts_with(&fixture.root)))
        .expect("A is still open");
    ui::documents::switch(&mut fixture.app, index);
    ui::tickets::tick(&mut fixture.app);
    assert_eq!(fixture.state()["workItemsNotice"], shown, "returning to A lost its result");

    // Signing out keeps the fact; the page re-gates every write/recover control itself.
    fixture.app.account = ui::account::State::with_port(Box::new(Account::signed_in("")));
    ui::tickets::test_account_changed(&mut fixture.app);
    let signed_out = fixture.state();
    assert_eq!(signed_out["workItemsNotice"], shown, "signing out dropped the project fact");
    assert_eq!(signed_out["workItemsCanComment"], false, "signing out did not re-gate the controls");
    let context = signed_out["workItemsContext"].clone();
    fixture.send(json!({"type":"ticket_work_items_notice_dismiss","context":context,
        "root":shown["root"],"commit":shown["commit"],"at":shown["at"]})).unwrap();
    assert!(fixture.state()["workItemsNotice"].is_null(), "the result could not be dismissed while signed out");
}

#[test]
fn the_host_words_each_notice_operation_and_outcome_in_en_and_zh() {
    let mut mismatches = Vec::new();
    for (language, recorded, attempted, status) in [
        ("en",
            ["The confirmed change to Example item was delivered to this project.",
             "The delivery to Example item was undone.",
             "An earlier version of Box.sc was restored for Example item."],
            ["Delivery to Example item.", "Undo of the delivery to Example item.", "Restore of Box.sc for Example item."],
            ["It was recorded in this project's history.",
             "The change may have been recorded, but the app could not verify what changed. Check and recover before trying again.",
             "The change was recorded, but this project's files may not be complete. Check and recover before continuing."]),
        ("zh",
            ["对 Example item 的更改已确认并交付到此项目。", "已撤销对 Example item 的交付。", "已为 Example item 恢复 Box.sc 的较早版本。"],
            ["向 Example item 交付更改。", "撤销对 Example item 的交付。", "为 Example item 恢复 Box.sc。"],
            ["已记录到此项目的历史中。",
             "更改可能已被记录，但应用无法确认更改了什么。重试前请检查并恢复。",
             "更改已被记录，但此项目的文件可能不完整。继续前请检查并恢复。"]),
    ] {
        for (operation_index, operation) in ["deliver", "undo", "restore"].into_iter().enumerate() {
            for (outcome_index, outcome) in ["recorded", "uncertain", "needs_recovery"].into_iter().enumerate() {
                let mut fixture = Goal::new();
                fixture.app.preferences.language = language.into();
                ui::tickets::test_write_notice(&mut fixture.app, operation, outcome);
                let state = fixture.state();
                let notice = &state["workItemsNotice"];
                let headline = if outcome == "recorded" { recorded[operation_index] } else { attempted[operation_index] };
                if notice["headline"].as_str() != Some(headline)
                    || notice["summary"].as_str() != Some(status[outcome_index])
                {
                    mismatches.push(format!("{language}/{operation}/{outcome}: {} / {}", notice["headline"], notice["summary"]));
                }
            }
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

#[test]
fn refusals_and_stale_requests_do_not_dismiss_a_recorded_notice() {
    let mut fixture = Goal::new();
    let (commit, _, _, _) = deliver_checked_out_change(&mut fixture);
    settle_delivery_reload(&mut fixture);
    let shown = fixture.state()["workItemsNotice"].clone();
    assert_eq!(shown["commit"], commit);
    let context = fixture.state()["workItemsContext"].clone();
    let _ = fixture.send(json!({"type":"ticket_work_items_compare_publish","context":"stale","comparison":"closed","commit":"invalid"}));
    assert_eq!(fixture.state()["workItemsNotice"], shown, "a stale request dropped the receipt");
    let _ = fixture.send(json!({"type":"ticket_work_items_delivery_confirm","context":context,
        "comparison":"closed","targetTip":commit,"tree":"invalid"}));
    assert_eq!(fixture.state()["workItemsNotice"], shown, "a refused confirmation dropped the receipt");
    fixture.app.account = ui::account::State::with_port(Box::new(Account::signed_in("")));
    fixture.app.drain_account_lifecycle();
    let state = fixture.state();
    assert!(fixture.send(json!({"type":"ticket_work_items_record_now","context":state["workItemsContext"]})).is_err());
    assert_eq!(fixture.state()["workItemsNotice"]["commit"], commit, "signed-out Record now dropped the receipt");
}

#[test]
fn a_notice_control_needs_the_exact_recorded_identity_and_available_history() {
    let mut fixture = Goal::new();
    let (commit, _, _, _) = deliver_checked_out_change(&mut fixture);
    settle_delivery_reload(&mut fixture);
    let state = fixture.state();
    let notice = &state["workItemsNotice"];
    let offered_history = notice["primaryAction"].clone();
    let context = &state["workItemsContext"];
    fixture.send(json!({"type":"ticket_work_items_notice_dismiss","context":context,
        "root":notice["root"],"commit":commit,"at":0})).unwrap();
    let retained = fixture.state()["workItemsNotice"].clone();
    // Open a new comparison while keeping the notice around.
    change_goal_design(&mut fixture);
    open_goal_page(&mut fixture);
    let context = fixture.state()["workItemsContext"].clone();
    fixture.send(json!({"type":"ticket_work_items_delivery_open","context":context,"target":DELIVERY_REF,"targetTip":commit})).unwrap();
    let comparison = fixture.state();
    assert!(comparison["workItems"]["comparison"].is_object());
    assert_eq!(retained["commit"], commit, "stale dismissal removed a recorded result");
    assert_eq!(offered_history, "history", "the recorded notice did not offer usable history");
    assert_eq!(comparison["workItemsNotice"]["commit"], commit);
    assert!(comparison["workItemsNotice"]["primaryAction"].is_null(), "history was offered while a comparison owned the view");
}

#[test]
fn a_delivery_to_an_unchecked_branch_still_reports_the_receipt() {
    let mut fixture = Goal::with_branches(&["release"]);
    let head = fixture.git.resolve("HEAD").unwrap();
    let (base, _) = change_goal_design(&mut fixture);
    let target = "refs/heads/release";
    let confirm = prepare_notice_comparison(&mut fixture, target);
    fixture.send(confirm).unwrap();
    let state = fixture.state();
    let notice = &state["workItemsNotice"];
    let delivered = &state["workItems"]["comparison"]["delivery"];
    assert_eq!(fixture.git.resolve("HEAD").unwrap(), head);
    assert_eq!(std::fs::read(fixture.root.join("Box.sc")).unwrap(), base);
    assert_eq!(notice["outcome"], "recorded");
    assert_eq!(notice["target"], target);
    assert_eq!(notice["commit"], delivered["commit"]);
    assert_eq!(notice["receiptPath"], delivered["receipt"]);
    assert_eq!(notice["paths"], json!([]));
}

#[test]
fn a_comparison_failure_after_the_journal_reports_an_unverified_result() {
    let mut fixture = Goal::new();
    let (base, _) = change_goal_design(&mut fixture);
    let tip = fixture.git.resolve("HEAD").unwrap();
    let confirm = prepare_notice_comparison(&mut fixture, DELIVERY_REF);
    intcad_project::work_items::set_test_publication_failure(true);
    let result = fixture.send(confirm);
    intcad_project::work_items::set_test_publication_failure(false);
    assert!(result.unwrap_err().contains("after the journal"));
    // A later save defers the first recovery scan. Verify what the publication reported
    // while its real journal is still unresolved, then let the normal scan settle it.
    let uid = fixture.app.session.uid;
    ui::save_job::begin_test_save(&mut fixture.app, uid);
    let journal = fixture.git.private("journal").unwrap();
    assert!(std::fs::read_dir(journal).unwrap().any(|entry| entry.unwrap().path().extension().is_some_and(|ext| ext == "json")));
    let state = fixture.state();
    let notice = &state["workItemsNotice"];
    assert_eq!(fixture.git.resolve("HEAD").unwrap(), tip);
    assert_eq!(std::fs::read(fixture.root.join("Box.sc")).unwrap(), base);
    assert_eq!(notice["operation"], "delivered");
    assert_eq!(notice["outcome"], "uncertain");
    assert_eq!(notice["target"], DELIVERY_REF);
    assert!(notice["error"].is_object());
    assert!(notice["primaryAction"].is_null(), "the save would refuse recovery");
    ui::save_job::end_test_save(&mut fixture.app);
    assert!(fixture.state()["workItemsNotice"].is_null(), "the recovered attempt kept an unresolved warning");
}

#[test]
fn an_unverified_notice_and_its_hold_outlive_a_newer_delivery() {
    fn files_under(root: &std::path::Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
        let mut files = std::collections::BTreeMap::new();
        for entry in std::fs::read_dir(root).unwrap() {
            let entry = entry.unwrap();
            if entry.file_name() == ".git" { continue; }
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                files.extend(files_under(&path));
            } else {
                files.insert(path.clone(), std::fs::read(path).unwrap());
            }
        }
        files
    }

    const OTHER_TARGET: &str = "refs/heads/release";
    let mut fixture = Goal::with_branches(&["release"]);
    use_non_goal_delivery_item(&mut fixture);
    fixture.app.preferences.language = "en".into();
    // The checkout already contains this item independently of the delivery. Undoing the
    // delivery reverses its design change; it does not delete the item from the target.
    let old = fixture.git.resolve("HEAD").unwrap();
    let files = ["goal", "limit"].map(|id| {
        let path = Item::path(id);
        let bytes = fixture.git.blob(&fixture.tip, &path).unwrap().unwrap();
        (path, Some(bytes))
    });
    let tree = fixture.git.tree_from(Some(&old), &files).unwrap();
    let new = fixture.git.commit_object(&tree, &[old.clone()], "list the shared work items\n").unwrap();
    fixture.git.text(&["read-tree", "-m", "-u", &old, &new]).unwrap();
    fixture.git.text(&["update-ref", DELIVERY_REF, &new, &old]).unwrap();
    let (delivery, _, _, _) = deliver_checked_out_change(&mut fixture);
    settle_delivery_reload(&mut fixture);
    let history = open_goal_history(&mut fixture, &delivery);
    let preview = delivery_preview(&mut fixture, &history);
    ui::tickets::test_force_next_delivery_change_uncertain(&fixture.root);
    confirm_delivery_change(&mut fixture, preview);
    let state = fixture.state();
    let warning = state["workItemsNotice"].clone();
    assert_eq!(warning["outcome"], "uncertain");
    assert!(ui::tickets::test_delivery_change_held(&fixture.app, &fixture.root, DELIVERY_REF));
    assert!(state["workItemsDeliveryHold"].is_object());

    fixture.send(json!({"type":"ticket_work_items_notice_dismiss","context":state["workItemsContext"],
        "root":warning["root"],"commit":warning["commit"],"at":warning["at"]})).unwrap();
    let after_dismiss = fixture.state()["workItemsNotice"].clone();
    fixture.app.account = ui::account::State::with_port(Box::new(Account::lifecycle(
        "", ui::account::LifecycleEvent::SignedOut,
    )));
    fixture.app.drain_account_lifecycle();
    let signed_out = fixture.state();
    assert_eq!(signed_out["workItemsNotice"]["commit"], warning["commit"]);
    assert_eq!(signed_out["workItemsCanComment"], false);
    assert_eq!(signed_out["workItemsNotice"]["primaryAction"], "recover",
        "the terminal notice needs the recovery intent to offer sign-in");
    assert_eq!(signed_out["workItemsNotice"]["summary"], warning["summary"]);
    assert!(ui::tickets::test_delivery_change_held(&fixture.app, &fixture.root, DELIVERY_REF));
    fixture.app.account = ui::account::State::with_port(Box::new(Account::signed_in("alice")));
    ui::tickets::pass_host(&mut fixture.app);
    // Retire the terminal history view and open the currently installed design again.
    ui::tickets::tick(&mut fixture.app);
    let disk = std::fs::read(fixture.root.join("Box.sc")).unwrap();
    fixture.app.session.doc = std::sync::Arc::new(solidcraft_engine::io::read_design(&disk).unwrap());
    fixture.app.session.mark_saved();
    change_goal_design(&mut fixture);
    open_goal_page(&mut fixture);

    let snapshot = |fixture: &Goal| {
        let git_dir = fixture.git.git_dir();
        let journal = git_dir.join("intcad-work-items/journal");
        (
            fixture.git.text(&["show-ref"]).unwrap(),
            fixture.git.text(&["cat-file", "--batch-all-objects", "--batch-check=%(objectname)"]).unwrap(),
            std::fs::read(git_dir.join("index")).unwrap(),
            files_under(&fixture.root),
            journal.is_dir().then(|| files_under(&journal)),
        )
    };
    let before = snapshot(&fixture);
    let tip = fixture.git.resolve(DELIVERY_REF).unwrap();
    let open_delivery = |context: &Value| json!({
        "type":"ticket_work_items_delivery_open", "context":context,
        "target":DELIVERY_REF, "targetTip":tip,
    });
    for (language, summary, next, recover, check) in [
        ("en", "We couldn't verify what changed.",
            "Use Recover to check before trying again.", "Recover", "Check and recover"),
        ("zh", "无法确认发生了哪些更改。", "请先使用“恢复”检查，再重试。", "恢复", "检查并恢复"),
    ] {
        fixture.app.preferences.language = language.into();
        let previous = fixture.state();
        let details = fixture.send(open_delivery(&previous["workItemsContext"])).unwrap_err();
        let refused = fixture.state();
        let error = &refused["workItems"]["comparisonError"];
        assert!(refused["workItems"]["comparison"].is_null());
        assert_eq!(error["situation"], "incomplete", "{language}: {error}");
        assert_eq!(error["refusal"], "record_unverified", "{language}: {error}");
        assert_eq!(error["summary"], summary);
        assert_eq!(error["next"], next);
        assert_eq!(error["action"], "recover");
        assert_eq!(error["details"], details);
        assert_eq!(refused["strings"]["workItemsRecordInspect"], recover);
        assert_eq!(refused["strings"]["workItemsNoticeRecover"], check);
        assert_eq!(refused["workItemsCanComment"], true);
        assert_eq!(refused["workItemsOwned"], false, "Recover must be enabled");
        assert_eq!(refused["workItemsNotice"], previous["workItemsNotice"]);
        assert_eq!(refused["workItemsDeliveryHold"], previous["workItemsDeliveryHold"]);
        assert!(ui::tickets::test_delivery_change_held(&fixture.app, &fixture.root, DELIVERY_REF));
        assert!(snapshot(&fixture) == before, "{language}: the refused review wrote to the project");
    }

    fixture.app.preferences.language = "en".into();
    let other = prepare_notice_comparison(&mut fixture, OTHER_TARGET);
    fixture.send(other.clone()).unwrap();
    let state = fixture.state();
    let recorded = fixture.git.resolve(OTHER_TARGET).unwrap();
    assert_eq!(after_dismiss, warning, "an unverified notice accepted dismissal");
    assert_eq!(state["workItemsNotice"], warning, "the later result hid the warning");
    assert_eq!(state["workItemsNotice"]["primaryAction"], "recover");
    assert_eq!(state["workItemsRecordedNotice"]["commit"], recorded);
    assert!(state["workItemsRecordedNotice"]["primaryAction"].is_null());
    assert!(ui::tickets::test_delivery_change_held(&fixture.app, &fixture.root, DELIVERY_REF));
    fixture.send(json!({"type":"ticket_work_items_compare_cancel", "context":other["context"],
        "comparison":other["comparison"]})).unwrap();

    let context = fixture.state()["workItemsContext"].clone();
    fixture.send(open_delivery(&context)).unwrap_err();
    let refused = fixture.state();
    assert_eq!(refused["workItems"]["comparisonError"]["action"], "recover");
    fixture.send(json!({"type":"ticket_work_items_recovery_run","context":refused["workItemsContext"]})).unwrap();
    let until = Instant::now() + Duration::from_secs(15);
    while ui::tickets::work_items_recovery_busy(&fixture.app) {
        fixture.app.logic(&fixture.ctx);
        assert!(Instant::now() < until, "recovery did not finish");
    }
    let recovered = fixture.state();
    assert!(recovered["workItemsDeliveryHold"].is_null(), "history kept a resolved hold");
    assert_eq!(recovered["workItemsNotice"]["commit"], recorded);
    assert!(!ui::tickets::test_delivery_change_held(&fixture.app, &fixture.root, DELIVERY_REF));
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), tip);
    let confirm = prepare_notice_comparison(&mut fixture, DELIVERY_REF);
    fixture.send(confirm).unwrap();
    settle_delivery_reload(&mut fixture);
    let delivered = fixture.git.resolve(DELIVERY_REF).unwrap();
    assert_ne!(delivered, tip, "the delivery did not proceed after recovery");
    let notice = fixture.state()["workItemsNotice"].clone();
    assert_eq!(notice["outcome"], "recorded");
    assert_eq!(notice["commit"], delivered);
}

#[test]
fn unresolved_notices_show_the_latest_attempt_per_target_and_one_primary_action() {
    let mut fixture = Goal::new();
    open_goal_page(&mut fixture);
    ui::tickets::test_write_notice_for_target(&mut fixture.app, "deliver", "uncertain", "refs/heads/main");
    ui::tickets::test_write_notice_for_target(&mut fixture.app, "undo", "uncertain", "refs/heads/release");
    let state = fixture.state();
    assert_eq!(state["workItemsNotice"]["target"], "refs/heads/release");
    assert_eq!(state["workItemsAdditionalNotices"][0]["target"], "refs/heads/main");
    ui::tickets::test_write_notice_for_target(&mut fixture.app, "restore", "needs_recovery", "refs/heads/main");
    ui::tickets::test_write_notice_for_target(&mut fixture.app, "deliver", "recorded", "refs/heads/release");
    let state = fixture.state();
    assert_eq!(state["workItemsNotice"]["target"], "refs/heads/main");
    assert_eq!(state["workItemsNotice"]["operation"], "file_restored");
    assert_eq!(state["workItemsNotice"]["outcome"], "needs_recovery");
    assert_eq!(state["workItemsAdditionalNotices"].as_array().unwrap().len(), 1);
    assert_eq!(state["workItemsAdditionalNotices"][0]["target"], "refs/heads/release");
    assert_eq!(state["workItemsNotice"]["primaryAction"], "recover");
    assert!(state["workItemsAdditionalNotices"][0]["primaryAction"].is_null());
    assert!(state["workItemsRecordedNotice"]["primaryAction"].is_null());
    for (language, warning, recorded) in [
        ("en", "Change needs checking", "Last change"),
        ("zh", "更改需要检查", "最近一次更改"),
    ] {
        fixture.app.preferences.language = language.into();
        let state = fixture.state();
        assert_eq!(state["workItemsNotice"]["title"], warning);
        assert_eq!(state["workItemsAdditionalNotices"][0]["title"], warning);
        assert_eq!(state["workItemsRecordedNotice"]["title"], recorded);
    }
}

#[test]
fn more_than_four_unverified_targets_are_folded_into_one_visible_line() {
    let mut fixture = Goal::new();
    open_goal_page(&mut fixture);
    for index in 0..6 {
        ui::tickets::test_write_notice_for_target(
            &mut fixture.app, "undo", "uncertain", &format!("refs/heads/release-{index}"),
        );
    }
    let state = fixture.state();
    let additional = state["workItemsAdditionalNotices"].as_array().unwrap();
    assert_eq!(additional.len(), 3);
    let warnings: Vec<_> = std::iter::once(&state["workItemsNotice"]).chain(additional).collect();
    let targets: Vec<_> = warnings.iter().map(|warning| warning["target"].as_str().unwrap()).collect();
    assert_eq!(targets, ["refs/heads/release-5", "refs/heads/release-4", "refs/heads/release-3", "refs/heads/release-2"]);
    assert_eq!(warnings[0]["primaryAction"], "recover");
    assert!(warnings[1..].iter().all(|warning| warning["primaryAction"].is_null()));
    assert!(warnings[..3].iter().all(|warning| warning["moreUnverified"].is_null()));
    assert_eq!(warnings[3]["moreUnverified"], "More changes need checking. Use Check and recover to review them.");
    fixture.app.preferences.language = "zh".into();
    let state = fixture.state();
    assert_eq!(state["workItemsAdditionalNotices"][2]["moreUnverified"], "还有更改需要检查。请选择“检查并恢复”进行查看。");
}

#[test]
fn a_late_restore_notice_uses_its_own_projects_item_title_and_actor() {
    let mut fixture = Goal::new();
    let (delivery, _, base, delivered) = deliver_checked_out_change(&mut fixture);
    settle_delivery_reload(&mut fixture);
    assert_ne!(base, delivered);
    assert_design_matches(&fixture, &delivered);
    let uid = fixture.app.session.uid;
    let actor = fixture.state()["workItemsNotice"]["actor"].clone();
    assert!(actor.is_string());
    let history = open_goal_history(&mut fixture, &delivery);
    let preview = restore_preview(&mut fixture, &history);
    prepare_notice_change(&mut fixture, preview);
    let release = fixture.park_after_publication_writer_check();
    let (root_b, _, _owner_b) = open_second_project(&mut fixture.app);
    let b = Git::open(&root_b).unwrap();
    let head = b.resolve("HEAD").unwrap();
    let item = Item::new("goal".into(), "goal", "The other project".into());
    let tree = b.tree_from(Some(&head), &[(Item::path("goal"), Some(format::item_bytes(&item).unwrap()))]).unwrap();
    let tip = b.commit_object(&tree, &[head], "other project's goal\n").unwrap();
    b.text(&["update-ref", GOAL_REF, &tip]).unwrap();
    open_goal_page(&mut fixture);
    let other = fixture.state();
    assert_eq!(other["workItems"]["detail"]["definition"]["title"], "The other project");
    fixture.app.account = ui::account::State::with_port(Box::new(Account::lifecycle(
        "", ui::account::LifecycleEvent::SignedOut,
    )));
    fixture.app.drain_account_lifecycle();
    release.send(()).unwrap();
    fixture.settle_publication();
    let restored = fixture.git.resolve(DELIVERY_REF).unwrap();
    assert_ne!(restored, delivery, "the late restore did not record a commit");
    assert_eq!(head_design_bytes(&fixture), base, "the restore commit did not restore the design");
    assert!(fixture.state()["workItemsNotice"].is_null(), "A's result leaked into B's page");
    let index = ui::documents::open_sessions(&fixture.app).iter()
        .position(|session| session.path.as_deref().is_some_and(|path| std::path::Path::new(path).starts_with(&fixture.root)))
        .unwrap();
    ui::documents::switch(&mut fixture.app, index);
    settle_delivery_reload(&mut fixture);
    assert_ne!(fixture.app.session.uid, uid, "A's design was not reloaded");
    assert_design_matches(&fixture, &base);
    let notice = fixture.state()["workItemsNotice"].clone();
    assert_eq!(notice["operation"], "file_restored");
    assert_eq!(notice["commit"], restored);
    assert_eq!(notice["itemName"], "Bounded volume");
    assert_eq!(notice["actor"], actor);
}

#[test]
fn an_old_account_warning_for_the_same_target_still_shows_overflow() {
    let mut fixture = Goal::new();
    let (delivery, _, _, _) = deliver_checked_out_change(&mut fixture);
    settle_delivery_reload(&mut fixture);
    let history = open_goal_history(&mut fixture, &delivery);
    let preview = restore_preview(&mut fixture, &history);
    prepare_notice_change(&mut fixture, preview);
    let release = fixture.park_after_publication_writer_check();
    ui::tickets::test_force_next_delivery_change_uncertain(&fixture.root);
    ui::tickets::test_account_changed(&mut fixture.app);
    fixture.app.account = ui::account::State::with_port(Box::new(Account::signed_in("bob")));
    ui::tickets::test_write_notice(&mut fixture.app, "deliver", "uncertain");
    release.send(()).unwrap();
    fixture.settle_publication();
    let page = fixture.state();
    assert_eq!(page["workItemsNotice"]["commit"], "test-commit");
    assert!(page["workItemsAdditionalNotices"].as_array().unwrap().is_empty());
    assert!(page["workItemsNotice"]["moreUnverified"].is_string(), "{page}");
    let context = page["workItemsContext"].clone();
    fixture.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
    let until = Instant::now() + Duration::from_secs(15);
    while ui::tickets::work_items_recovery_busy(&fixture.app) {
        fixture.app.logic(&fixture.ctx);
        assert!(Instant::now() < until, "recovery did not finish");
    }
    assert!(fixture.state()["workItemsNotice"]["moreUnverified"].is_null());
    assert!(!ui::tickets::test_delivery_change_held(&fixture.app, &fixture.root, DELIVERY_REF));
}

#[test]
fn tickets_goal_closure_preparation_blocks_saves_until_the_recorded_result() {
    let mut goal = Goal::new();
    let design = goal.root.join("Box.sc");
    let bytes = std::fs::read(&design).unwrap();
    let mtime = std::fs::metadata(&design).unwrap().modified().unwrap();
    let head = goal.git.resolve("HEAD").unwrap();
    let preparation = park_goal_closure(&mut goal);
    goal.frame(vec![], false, |_| {});
    let key = |modifiers, pressed| egui::Event::Key {
        key: egui::Key::S, physical_key: None, pressed, repeat: false, modifiers,
    };
    let wait = |goal: &Goal| {
        assert!(!goal.app.file_picker_busy(), "a refused save opened a picker");
        assert_eq!(goal.app.status.as_ref().map(|(text, _, error)| (text.as_str(), *error)),
            Some(("Wait for the recording to finish before saving this design.", true)));
    };
    for shift in [false, true] {
        let modifiers = egui::Modifiers { command: true, ctrl: true, shift, ..Default::default() };
        goal.app.status = None;
        let mut output = goal.ctx.run_ui(egui::RawInput {
            events: vec![key(modifiers, true), key(modifiers, false)],
            ..Default::default()
        }, |panel| goal.app.logic(panel.ctx()));
        output.textures_delta.clear();
        wait(&goal);
        assert_eq!(goal.state()["workItemsGoal"]["status"], "pending");
    }
    goal.app.status = None;
    ui::toolbar::test_save_as_action(&mut goal.app);
    wait(&goal);
    preparation.send(()).unwrap();
    goal.settle();
    let tip = goal.git.resolve(GOAL_REF).unwrap();
    assert_eq!(goal.git.parents(&tip).unwrap(), [goal.tip.as_str()]);
    let state = goal.state();
    assert_eq!(state["workItemsGoal"]["publication"]["status"], "recorded", "{state}");
    assert_eq!(state["workItemsGoal"]["publication"]["receipt"]["commit"], tip);
    assert!(state["workItemsUnrecorded"]["error"].is_null(), "{state}");
    assert!(!ui::tickets::test_goal_held_at(&goal.app, &goal.root, "goal"));
    assert_eq!(goal.git.resolve("HEAD").unwrap(), head);
    assert_eq!(std::fs::read(&design).unwrap(), bytes);
    assert_eq!(std::fs::metadata(&design).unwrap().modified().unwrap(), mtime);
    assert!(!ui::tickets::test_save_blocked(&goal.app, "file.save", &json!({})));
}

#[test]
fn tickets_goal_closure_preparation_keeps_quit_pending_until_publication() {
    let mut goal = Goal::new();
    let preparation = park_goal_closure(&mut goal);
    let ctx = goal.ctx.clone();
    goal.frame(vec![], false, |app| ui::titlebar::window_action(app, &ctx, "close").unwrap());
    assert!(!goal.app.quit_requested, "Quit discarded the confirmed goal closure");
    goal.assert_not_published();
    preparation.send(()).unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    while !goal.app.quit_requested {
        goal.app.logic(&goal.ctx);
        goal.frame(vec![], false, |_| {});
        assert!(Instant::now() < until, "Quit did not resume after goal closure");
        std::thread::yield_now();
    }
    assert_ne!(goal.git.resolve(GOAL_REF).unwrap(), goal.tip);
}

#[test]
fn tickets_goal_closure_hold_releases_on_refusal_tab_switch_and_account_change() {
    for interrupt in ["refusal", "tab switch", "account change"] {
        let mut goal = Goal::new();
        let path = goal.root.join("Box.sc");
        let (_root_b, uid_b, _owner_b) = open_second_project(&mut goal.app);
        close_and_reopen_by_dialog(&mut goal, &path);
        open_goal_page(&mut goal);
        let preparation = park_goal_closure(&mut goal);
        let held = |goal: &Goal| ui::tickets::test_save_blocked(&goal.app, "file.save", &json!({"path": path}));
        assert!(held(&goal), "no confirmed hold before {interrupt}");
        match interrupt {
            "refusal" => {
                let uid = goal.app.session.uid;
                ui::save_job::begin_test_save(&mut goal.app, uid);
                preparation.send(()).unwrap();
                goal.settle();
                assert_eq!(goal.state()["workItemsGoal"]["status"], "failed");
                ui::save_job::end_test_save(&mut goal.app);
            }
            "tab switch" => {
                let b = ui::documents::open_sessions(&goal.app).iter()
                    .position(|session| session.uid == uid_b).unwrap();
                ui::documents::switch(&mut goal.app, b);
                goal.web.logic(&mut goal.app, &goal.ctx);
                assert!(!held(&goal), "the abandoned checkout retained the hold");
                preparation.send(()).unwrap();
                goal.settle();
            }
            "account change" => {
                goal.app.account = ui::account::State::with_port(Box::new(Account::lifecycle(
                    "bob", ui::account::LifecycleEvent::AccountSwitched,
                )));
                goal.app.drain_account_lifecycle();
                assert!(!held(&goal), "the old account retained the hold");
                preparation.send(()).unwrap();
                goal.settle();
            }
            _ => unreachable!(),
        }
        assert!(!held(&goal), "{interrupt} left the write hold active");
        goal.assert_not_published();
    }
}

fn park_goal_closure(goal: &mut Goal) -> std::sync::mpsc::Sender<()> {
    let review = goal.request("review", "closure-review");
    goal.post(review);
    goal.settle();
    let preparation = ui::tickets::test_stall_next_tickets_worker(&mut goal.app);
    goal.submit_confirmation("closure-confirm");
    assert_eq!(goal.state()["workItemsGoal"]["status"], "pending");
    assert!(!ui::tickets::goal_publishing(&goal.app));
    preparation
}

#[test]
fn tickets_confirmed_undo_preparation_blocks_ctrl_s() {
    check_shortcut_during_undo_preparation(false);
}

#[test]
fn tickets_confirmed_undo_preparation_blocks_ctrl_shift_s() {
    check_shortcut_during_undo_preparation(true);
}

fn check_shortcut_during_undo_preparation(shift: bool) {
    let mut fixture = Goal::new();
    let (delivery, _, base, delivered) = deliver_checked_out_change(&mut fixture);
    settle_delivery_reload(&mut fixture);
    let history = open_goal_history(&mut fixture, &delivery);
    let preview = delivery_preview(&mut fixture, &history);
    let preparation = park_delivery_confirmation(&mut fixture, preview);
    fixture.app.services.pick_save = Some(Box::new(|_, _| Box::pin(std::future::pending())));
    let modifiers = egui::Modifiers { command: true, ctrl: true, shift, ..Default::default() };
    let key = |pressed| egui::Event::Key {
        key: egui::Key::S, physical_key: None, pressed, repeat: false, modifiers,
    };
    // Finish a clean input frame after the synthetic load ticks before sending the chord.
    fixture.frame(vec![], false, |_| {});
    let raw = egui::RawInput {
        events: vec![key(true), key(false)],
        ..Default::default()
    };
    fixture.app.status = None;
    let mut output = fixture.ctx.run_ui(raw, |panel| fixture.app.logic(panel.ctx()));
    output.textures_delta.clear();
    assert!(!fixture.app.file_picker_busy(), "the shortcut started a save or opened a picker during preparation");
    assert_eq!(fixture.app.status.as_ref().map(|(text, _, error)| (text.as_str(), *error)),
        Some(("Wait for the recording to finish before saving this design.", true)));
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), delivery);
    assert_eq!(std::fs::read(fixture.root.join("Box.sc")).unwrap(), delivered);

    preparation.send(()).unwrap();
    fixture.settle();
    settle_delivery_reload(&mut fixture);
    assert_ne!(fixture.git.resolve(DELIVERY_REF).unwrap(), delivery);
    assert_design_matches(&fixture, &base);
    assert!(!fixture.app.file_picker_busy() && !ui::save_job::record_busy(&fixture.app));
    assert!(ui::save_job::record_status(&fixture.app).is_none(), "no save was admitted, so no record failure or Retry may remain");
}

fn park_delivery_confirmation(fixture: &mut Goal, preview: Value) -> std::sync::mpsc::Sender<()> {
    fixture.post(preview.clone());
    fixture.settle();
    let state = fixture.state();
    assert_eq!(state["workItemsDeliveryChange"]["status"], "delivery_ready", "{state}");
    let preparation = ui::tickets::test_stall_next_tickets_worker(&mut fixture.app);
    fixture.post(delivery_confirm(&preview, &state["workItemsDeliveryChange"]["review"]));
    assert_eq!(fixture.state()["workItemsDeliveryChange"]["status"], "pending");
    assert!(!ui::tickets::goal_publishing(&fixture.app), "publication has not been admitted");
    preparation
}

#[test]
fn tickets_caption_quit_retains_a_restore_still_in_preparation() {
    let mut fixture = Goal::new();
    let (delivery, _, base, _) = deliver_checked_out_change(&mut fixture);
    settle_delivery_reload(&mut fixture);
    let history = open_goal_history(&mut fixture, &delivery);
    let preview = restore_preview(&mut fixture, &history);
    let preparation = park_delivery_confirmation(&mut fixture, preview);
    let ctx = fixture.ctx.clone();
    fixture.frame(vec![], false, |app| ui::titlebar::window_action(app, &ctx, "close").unwrap());
    assert!(!fixture.app.quit_requested, "Quit dropped a confirmed restore still in preparation");
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), delivery);
    preparation.send(()).unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    while !fixture.app.quit_requested {
        fixture.app.logic(&fixture.ctx);
        fixture.frame(vec![], false, |_| {});
        assert!(Instant::now() < until, "Quit did not resume after the restore");
        std::thread::yield_now();
    }
    assert_ne!(fixture.git.resolve(DELIVERY_REF).unwrap(), delivery, "the confirmed restore was lost");
    assert_eq!(std::fs::read(fixture.root.join("Box.sc")).unwrap(), base);
}

#[test]
fn saving_during_a_work_items_write_or_its_reload_says_why_it_is_refused() {
    let mut fixture = Goal::with_branches(&[]);
    let (delivery, _receipt, _base, _delivered) = deliver_checked_out_change(&mut fixture);
    settle_delivery_reload(&mut fixture);
    let history = open_goal_history(&mut fixture, &delivery);
    let preview = delivery_preview(&mut fixture, &history);
    fixture.post(preview.clone());
    assert_eq!(fixture.state()["workItemsDeliveryChange"]["status"], "pending", "native preview was not admitted");
    fixture.settle();
    let view = fixture.state()["workItemsDeliveryChange"]["review"].clone();
    fixture.post(delivery_confirm(&preview, &view));
    fixture.ready();

    // Stall the admitted publication, so the page is recording the confirmed change.
    let publish = ui::tickets::test_stall_next_tickets_worker(&mut fixture.app);
    let until = Instant::now() + Duration::from_secs(15);
    while !ui::tickets::goal_publishing(&fixture.app) {
        fixture.web.logic(&mut fixture.app, &fixture.ctx);
        fixture.web.finish_goal_frame(&mut fixture.app, &fixture.ctx);
        assert!(Instant::now() < until, "the owner never admitted the publication");
        std::thread::yield_now();
    }
    let expected = ui::i18n::tr("ui.work_items_owner_operation_save").to_string();
    assert!(ui::tickets::test_save_blocked(&fixture.app, "file.save", &json!({})),
        "the publication did not own the save gate");
    let ctrl_s = egui::Modifiers { command: true, ctrl: true, ..Default::default() };
    let ctrl_shift_s = egui::Modifiers { command: true, ctrl: true, shift: true, ..Default::default() };
    let key = |modifiers, pressed| egui::Event::Key {
        key: egui::Key::S, physical_key: None, pressed, repeat: false, modifiers,
    };
    let press = |fixture: &mut Goal, modifiers| {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 1000.0))),
            events: vec![key(modifiers, true), key(modifiers, false)],
            ..Default::default()
        };
        let mut output = fixture.ctx.run_ui(raw, |panel| fixture.app.logic(panel.ctx()));
        output.textures_delta.clear();
    };
    fixture.app.status = None;
    ui::toolbar::save(&mut fixture.app);
    assert_eq!(fixture.app.status.as_ref().map(|(text, _, error)| (text.as_str(), *error)), Some((expected.as_str(), true)),
        "a save during the recording was refused silently: {:?}", fixture.app.status);
    fixture.app.status = None;
    ui::toolbar::test_save_as_action(&mut fixture.app);
    assert_eq!(fixture.app.status.as_ref().map(|(text, _, error)| (text.as_str(), *error)), Some((expected.as_str(), true)),
        "the Save As button during recording was refused silently: {:?}", fixture.app.status);
    assert!(!fixture.app.file_picker_busy(), "the refused Save As opened a picker");
    // The preceding load used a synthetic owner tick, outside an egui frame.
    // Give keyboard arbitration a settled frame before testing the shortcut.
    let mut output = fixture.ctx.run_ui(egui::RawInput::default(), |panel| fixture.app.logic(panel.ctx()));
    output.textures_delta.clear();
    fixture.app.status = None;
    press(&mut fixture, ctrl_shift_s);
    assert_eq!(fixture.app.status.as_ref().map(|(text, _, error)| (text.as_str(), *error)), Some((expected.as_str(), true)),
        "Ctrl+Shift+S during recording was refused silently: {:?}", fixture.app.status);
    assert!(!fixture.app.file_picker_busy(), "the refused shortcut opened a picker");

    // Hold the reload that the publication queues, as a real window shows while its design reloads.
    let (started, release) = ui::tickets::test_hold_next_file_load(&mut fixture.app);
    publish.send(()).unwrap();
    let until = Instant::now() + Duration::from_secs(15);
    while !fixture.app.file_load.busy() {
        fixture.web.logic(&mut fixture.app, &fixture.ctx);
        fixture.web.finish_goal_frame(&mut fixture.app, &fixture.ctx);
        ui::tickets::tick(&mut fixture.app);
        assert!(Instant::now() < until, "the delivery reload never started");
        std::thread::yield_now();
    }
    started.recv_timeout(Duration::from_secs(10)).expect("the reload read never started");
    fixture.app.status = None;
    press(&mut fixture, ctrl_s);
    assert_eq!(fixture.app.status.as_ref().map(|(text, _, error)| (text.as_str(), *error)), Some((expected.as_str(), true)),
        "Ctrl+S during the reload was refused silently: {:?}", fixture.app.status);
    fixture.app.status = None;
    press(&mut fixture, ctrl_shift_s);
    assert_eq!(fixture.app.status.as_ref().map(|(text, _, error)| (text.as_str(), *error)), Some((expected.as_str(), true)),
        "Ctrl+Shift+S during the reload was refused silently: {:?}", fixture.app.status);

    release.send(()).unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    while ui::tickets::test_reload_pending(&fixture.app) || !fixture.app.file_load.idle() {
        ui::tickets::tick(&mut fixture.app);
        fixture.app.logic(&fixture.ctx);
        assert!(Instant::now() < until, "the reload did not settle");
        std::thread::yield_now();
    }
    assert!(ui::save_job::start(&mut fixture.app, "file.save", json!({})),
        "a save after the recording and reload was still refused: {:?}", fixture.app.status);
    ui::save_job::tick(&mut fixture.app, true);
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        ui::save_job::tick_record(&mut fixture.app, false);
        if !ui::save_job::record_busy(&fixture.app) { break; }
        assert!(Instant::now() < until, "the record after the save did not finish");
        std::thread::yield_now();
    }
}

#[test]
fn tickets_identity_save_keeps_an_open_delivery_comparison() {
    let mut goal = Goal::with_branches(&["release"]);
    let release = goal.git.resolve("refs/heads/release").unwrap();
    let state = goal.state();
    goal.post(json!({
        "type": "ticket_work_items_delivery_open",
        "context": state["workItemsContext"],
        "target": "refs/heads/release",
        "targetTip": release,
    }));
    let state = goal.state();
    let comparison = state["workItems"]["comparison"]["id"].as_str()
        .unwrap_or_else(|| panic!("the delivery comparison is open: {state}"))
        .to_string();

    // A write refused for the missing identity: preparing the comparison needs a commit.
    for key in ["user.name", "user.email"] {
        goal.git.text(&["config", "--unset", key]).unwrap();
    }
    let prepare = json!({
        "type": "ticket_work_items_compare_prepare",
        "context": state["workItemsContext"],
        "comparison": comparison,
    });
    goal.post(prepare.clone());
    let refused = goal.state();
    assert_eq!(refused["workItems"]["comparisonIdentity"], true, "the refusal is typed as identity: {refused}");
    assert!(refused["workItems"]["comparisonError"]["details"].as_str().is_some_and(|error| error.contains("identity")), "{refused}");
    assert_eq!(refused["workItems"]["comparisonError"]["situation"], "identity", "{refused}");
    assert_eq!(refused["workItems"]["comparison"]["id"], comparison, "the refused comparison stays open");

    // An identity form can outlive the project it was opened for. Saving another project's
    // identity must not clear this project's comparison refusal.
    ui::tickets::work_items_identity_saved(&mut goal.app, &goal.root.with_file_name("other-project"));
    let untouched = goal.state();
    assert_eq!(untouched["workItems"]["comparisonIdentity"], true,
        "another project's identity save must leave this refusal untouched: {untouched}");
    assert!(untouched["workItems"]["comparisonError"]["details"].as_str().is_some(), "{untouched}");
    assert_eq!(untouched["workItems"]["comparisonError"]["situation"], "identity", "{untouched}");

    // The identity-only form is what that refusal opens. Saving it must not re-observe the
    // project panel: that would discard the comparison the person is reviewing.
    let mut baseline = ui::new_project_baseline::Baseline::new(&goal.root);
    assert!(baseline.needs_identity, "the repository has no identity now");
    baseline.identity_mode = true;
    baseline.name = "Local Person".into();
    baseline.email = "local@example.invalid".into();
    assert!(baseline.identity_only() && baseline.ready());
    goal.app.new_project_baseline = Some(baseline);
    goal.frame(vec![], false, |_| {});
    goal.frame(vec![], false, |_| {});
    let at = ui::scenario::handle_at("dialog:ok").expect("the identity form's OK is laid out");
    for event in [
        egui::Event::PointerMoved(at),
        egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() },
        egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() },
    ] {
        goal.frame(vec![event], false, |_| {});
    }
    goal.frame(vec![], false, |_| {});

    assert_eq!(goal.git.text(&["config", "--local", "user.name"]).unwrap(), "Local Person");
    let state = goal.state();
    assert_eq!(state["workItems"]["comparison"]["id"], comparison,
        "an identity-only save must keep the open comparison: {state}");
    assert_eq!(state["workItems"]["comparisonIdentity"], false,
        "the identity save clears the comparison's identity refusal: {state}");
    assert!(state["workItems"]["comparisonError"].is_null(),
        "the identity save clears the refusal text: {state}");

    goal.post(prepare);
    let retried = goal.state();
    assert_eq!(retried["workItems"]["comparison"]["id"], comparison, "the refused write can be retried: {retried}");
    assert!(retried["workItems"]["comparisonError"].is_null(), "{retried}");
    assert_eq!(retried["workItems"]["comparisonIdentity"], false, "{retried}");
    // The failure path is identity-only too: it writes no repository or baseline state, so the
    // comparison also survives a refused identity save.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        struct Restore(std::path::PathBuf, u32);
        impl Drop for Restore {
            fn drop(&mut self) {
                let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(self.1));
            }
        }
        // Preview while the repository is still writable; the failure comes from the save.
        for key in ["user.name", "user.email"] {
            goal.git.text(&["config", "--unset", key]).unwrap();
        }
        let mut failed = ui::new_project_baseline::Baseline::new(&goal.root);
        assert!(failed.needs_identity, "no identity after the unset");
        failed.identity_mode = true;
        failed.name = "Local Person".into();
        failed.email = "local@example.invalid".into();
        assert!(failed.identity_only() && failed.ready());
        let git_dir = goal.root.join(".git");
        let original = std::fs::metadata(&git_dir).unwrap().permissions().mode();
        let _restore = Restore(git_dir.clone(), original);
        std::fs::set_permissions(&git_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        goal.app.new_project_baseline = Some(failed);
        goal.frame(vec![], false, |_| {});
        goal.frame(vec![], false, |_| {});
        let at = ui::scenario::handle_at("dialog:ok").expect("the identity form's OK is laid out");
        for event in [
            egui::Event::PointerMoved(at),
            egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() },
            egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() },
        ] {
            goal.frame(vec![event], false, |_| {});
        }
        goal.frame(vec![], false, |_| {});
        assert!(goal.app.new_project_baseline.as_ref().is_some_and(|baseline| baseline.confirm_error.is_some()),
            "the read-only Git directory refuses the identity save");
        goal.app.new_project_baseline = None;
        assert_eq!(goal.state()["workItems"]["comparison"]["id"], comparison,
            "a failed identity-only save must keep the open comparison");
    }

    let retried = goal.state();
    goal.post(json!({
        "type": "ticket_work_items_compare_cancel",
        "context": retried["workItemsContext"],
        "comparison": comparison,
    }));
    assert!(goal.state()["workItems"]["comparison"].is_null(), "the preserved comparison can still be closed");
}

#[test]
fn tickets_goal_host_records_closure_with_the_desktop_editor_lock_and_backup_beside_the_design() {
    let mut goal = Goal::new();
    std::fs::write(goal.root.join(".~Box.sc.lock"), b"desktop editor lock").unwrap();
    std::fs::write(goal.root.join("Box.sc.bak"), b"desktop editor backup").unwrap();
    goal.frame(vec![], false, |_| {});
    goal.prepare_confirmation();
    goal.frame(vec![], false, |_| {});
    goal.settle_publication();
    let tip = goal.git.resolve(GOAL_REF).unwrap();
    assert_ne!(tip, goal.tip, "the editor's own local files must not block a goal closure");
    let publication = goal.state()["workItemsGoal"]["publication"].clone();
    assert_eq!(publication["status"], "recorded", "{publication}");
    assert_eq!(publication["receipt"]["commit"], tip);
}

#[test]
fn tickets_delivery_host_drops_ready_confirmation_on_rail_close_and_rejects_old_page() {
    let mut release = None;
    let (mut fixture, tip, confirm) = prepare_delivery(|fixture| {
        fixture.frame(vec![], false, |_| {});
        let pos = ui::scenario::handle_at("rail:item:tickets").expect("laid-out Tickets rail button");
        let pointer = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        fixture.frame(vec![egui::Event::PointerMoved(pos), pointer(true)], false, |_| {});
        release = Some(pointer(false));
    });
    fixture.frame(vec![release.unwrap()], false, |_| {});
    assert!(fixture.app.preferences.right_rail_open.is_empty(), "the actual egui rail button was closed");
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), tip);
    assert_eq!(fixture.state()["workItemsGoalBusy"], false);
    fixture.frame(vec![], false, |app| app.preferences.right_rail_open = "tickets".into());
    fixture.post(confirm);
    assert_eq!(fixture.state()["workItemsGoalBusy"], false);
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), tip);
}

#[test]
fn tickets_delivery_host_finishes_ready_confirmation_before_an_unrelated_unsaved_prompt() {
    let (mut fixture, tip, _) = prepare_delivery(|_| {});
    assert_eq!(Git::checkout_symbolic_ref(&fixture.root).unwrap(), None);
    fixture.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    fixture.frame(vec![], true, |_| {});
    assert!(!fixture.app.quit_requested && ui::documents::any_dirty(&fixture.app));
    fixture.settle_publication();
    let recorded = fixture.git.resolve(DELIVERY_REF).unwrap();
    assert_ne!(recorded, tip, "Quit must finish the confirmed change on the other branch");
    fixture.app.logic(&fixture.ctx);
    assert!(fixture.app.docs.closing.is_some(), "Quit must still ask about the dirty design");
    fixture.frame(vec![], false, |app| ui::documents::answer_prompt(app, ui::documents::Answer::Cancel));
    assert!(!fixture.app.quit_requested && ui::documents::any_dirty(&fixture.app));
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), recorded);
}

#[test]
fn tickets_delivery_host_records_only_in_the_visible_post_layout_frame() {
    let (mut fixture, tip, _) = prepare_delivery(|_| {});
    let git = fixture.git.clone();
    fixture.frame(vec![], false, |_| assert_eq!(git.resolve(DELIVERY_REF).unwrap(), tip));
    fixture.settle_publication();
    let recorded = git.resolve(DELIVERY_REF).unwrap();
    assert_ne!(recorded, tip);
    assert_eq!(fixture.state()["workItemsDeliveryChange"]["result"]["status"], "recorded");
    assert_eq!(fixture.state()["workItemsDeliveryChange"]["result"]["commit"], recorded);
}

#[test]
fn tickets_delivery_host_drains_queued_review_close_before_completing() {
    let (mut fixture, tip, confirm) = prepare_delivery(|_| {});
    let mut close = confirm.clone();
    close["type"] = "ticket_work_items_delivery_change_close".into();
    fixture.web.inbox.borrow_mut().push(close.to_string());
    fixture.web.finish_goal_frame(&mut fixture.app, &fixture.ctx);
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), tip);
    assert_eq!(fixture.state()["workItemsGoalBusy"], true, "the close IPC is still queued");
    fixture.web.logic(&mut fixture.app, &fixture.ctx);
    fixture.web.finish_goal_frame(&mut fixture.app, &fixture.ctx);
    assert!(fixture.state()["workItemsDeliveryChange"].is_null());
    fixture.post(confirm);
    assert_eq!(fixture.state()["workItemsGoalBusy"], false);
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), tip);
}

#[test]
fn tickets_delivery_host_reloads_live_account_before_completing() {
    let (mut fixture, tip, confirm) = prepare_delivery(|_| {});
    fixture.frame(vec![], false, |app| app.account = ui::account::State::default());
    let state = fixture.state();
    assert!(state["workItemsDeliveryChange"].is_null());
    assert_eq!(state["workItemsGoalBusy"], false);
    assert_ne!(state["workItemsGoalPage"], confirm["page"]);
    assert_eq!(state["workItemsCanComment"], false);
    assert_eq!(state["workItems"]["history"]["status"], "receipts");
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), tip);
}

#[test]
fn tickets_delivery_host_checks_live_git_checkout_before_completing() {
    let (mut fixture, tip, _) = prepare_delivery(|_| {});
    let git = fixture.git.clone();
    fixture.frame(vec![], false, |_| {
        git.text(&["switch", "-qc", "other-checkout"]).unwrap();
    });
    // The owner admission runs after the branch switch; a real publication revalidates the
    // checkout and reports Stale instead of writing.
    fixture.settle_publication();
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), tip);
    assert_eq!(fixture.state()["workItemsDeliveryChange"]["result"]["status"], "stale");
}

/// Write a valid adoption archive through the real recovery path, leaving the work tree bytes.
fn goal_adoption_archive(goal: &mut Goal, action: &str, saved: &[u8], worktree: &[u8], base: &[u8]) {
    let git = goal.git.clone();
    let path = goal.root.join("Box.sc");
    std::fs::write(&path, worktree).unwrap();
    let object = git.write_blob(saved).unwrap();
    let old_object = git.write_blob(base).unwrap();
    let journal = git.private("journal").unwrap().join(format!("{action}.json"));
    std::fs::write(&journal, serde_json::to_vec(&json!({
        "kind": "adoption", "action": action, "branch": "main", "base": "0".repeat(40),
        "commit": null, "tree": null,
        "paths": [{
            "path": "Box.sc", "new_sha256": intcad_project::work_items::test_sha256(saved),
            "old_sha256": intcad_project::work_items::test_sha256(base), "old_exists": true,
            "object": object, "old_object": old_object, "old_mode": "100644",
        }],
        "started_unix_nanos": 0,
    })).unwrap()).unwrap();
    intcad_project::work_items::recover(&git).unwrap();
    ui::tickets::work_items_record_refreshed(&mut goal.app);
    let state = goal.state();
    assert!(state["workItemsUnrecorded"]["recoveryArchives"].as_array().unwrap().iter()
        .any(|archive| archive["action"] == action), "{state}");
}


fn goal_adoption_journal(goal: &mut Goal, action: &str, bytes: &[u8]) {
    let git = goal.git.clone();
    std::fs::write(goal.root.join("Box.sc"), bytes).unwrap();
    let head = git.resolve("HEAD").unwrap();
    let old_object = git.text(&["rev-parse", "HEAD:Box.sc"]).unwrap();
    let object = git.write_blob(bytes).unwrap();
    let journal = json!({
        "kind": "adoption", "action": action, "branch": "main", "base": head,
        "commit": null, "tree": null,
        "paths": [{
            "path": "Box.sc", "new_sha256": intcad_project::work_items::test_sha256(bytes),
            "old_exists": true, "object": object, "old_object": old_object, "old_mode": "100644",
        }],
        "started_unix_nanos": 0,
    });
    let path = git.private("journal").unwrap().join(format!("{action}.json"));
    std::fs::write(&path, serde_json::to_vec(&journal).unwrap()).unwrap();
}

fn goal_pending_decisions(goal: &mut Goal, action: &str) {
    let saved = Session::default();
    let mut saved_session = saved;
    saved_session.execute("solid.sphere", &json!({"diameter": 7})).unwrap();
    let saved = solidcraft_engine::io::write_design(&saved_session.doc);
    let mut base_session = Session::default();
    base_session.execute("solid.box", &json!({"length": 3, "width": 4, "height": 5})).unwrap();
    let base = solidcraft_engine::io::write_design(&base_session.doc);
    let mut worktree_session = Session::default();
    worktree_session.execute("solid.sphere", &json!({"diameter": 8})).unwrap();
    let worktree = solidcraft_engine::io::write_design(&worktree_session.doc);
    goal_adoption_archive(goal, action, &saved, &worktree, &base);
    ui::tickets::test_set_pending_archive_decisions(&mut goal.app, action);
    assert!(goal.state()["workItemsUnrecorded"]["restoreConfirm"].is_array(), "no restore decision");
    assert_eq!(goal.state()["workItemsUnrecorded"]["discardConfirm"]["action"], action);
}

fn assert_goal_reply_is_a_read(goal: &mut Goal, settle: impl FnOnce(&mut Goal)) {
    let action = format::new_id();
    goal_pending_decisions(goal, &format!("{action}restore"));
    let journal_action = format!("{action}journal");
    goal_adoption_journal(goal, &journal_action, b"journal design\n");
    let journal = goal.root.join(".git/intcad-work-items/journal").join(format!("{journal_action}.json"));
    let head = goal.git.resolve("HEAD").unwrap();
    settle(goal);
    for _ in 0..4 {
        goal.web.logic(&mut goal.app, &goal.ctx);
        goal.web.finish_goal_frame(&mut goal.app, &goal.ctx);
    }
    let state = goal.state();
    assert!(journal.exists(), "a goal read reply recovered the journal: {state}");
    assert!(state["workItemsUnrecorded"]["restoreConfirm"].is_array(), "a goal read reply dropped the restore decision");
    assert!(state["workItemsUnrecorded"]["discardConfirm"].is_object(), "a goal read reply dropped the discard decision");
    assert_eq!(goal.git.resolve("HEAD").unwrap(), head, "a goal read reply moved the checkout");
}

#[test]
fn goal_review_reply_is_a_read_for_the_saved_changes_banner() {
    let mut goal = Goal::new();
    let reply = goal.request("review", "pending-review");
    assert_goal_reply_is_a_read(&mut goal, |goal| {
        goal.post(reply.clone());
        goal.settle();
    });
}

#[test]
fn goal_history_replies_are_reads_for_the_saved_changes_banner() {
    let mut goal = Goal::new();
    let reply = goal.request("history", "goal-history");
    assert_goal_reply_is_a_read(&mut goal, |goal| {
        goal.post(reply.clone());
        goal.settle();
    });
}


#[test]
fn refused_delivery_confirm_is_a_read_for_the_saved_changes_banner() {
    let (mut goal, _tip, confirm) = prepare_delivery(|_| {});
    goal_pending_decisions(&mut goal, "refuseddelivery");
    goal_adoption_journal(&mut goal, "refuseddeliveryjournal", b"journal design\n");
    let journal = goal.root.join(".git/intcad-work-items/journal/refuseddeliveryjournal.json");
    let mut refused = confirm;
    refused["comparison"] = json!("no-such-comparison");
    let _ = goal.send(refused);
    for _ in 0..4 {
        goal.web.logic(&mut goal.app, &goal.ctx);
        goal.web.finish_goal_frame(&mut goal.app, &goal.ctx);
    }
    let state = goal.state();
    assert!(journal.exists(), "a refused delivery confirm recovered the journal: {state}");
    assert!(state["workItemsUnrecorded"]["restoreConfirm"].is_array());
    assert!(state["workItemsUnrecorded"]["discardConfirm"].is_object());
}

#[test]
fn refused_goal_confirm_is_a_read_for_the_saved_changes_banner() {
    let mut goal = Goal::new();
    let review = goal.request("review", "refused-confirm-review");
    goal.post(review);
    goal.settle();
    let ready = goal.state()["workItemsGoal"]["review"].clone();
    let mut confirm = goal.request("confirm", "refused-confirm");
    confirm["review"] = ready["id"].clone();
    confirm["tree"] = json!("f".repeat(40));
    goal_pending_decisions(&mut goal, "refusedgoal");
    goal_adoption_journal(&mut goal, "refusedgoaljournal", b"journal design\n");
    let journal = goal.root.join(".git/intcad-work-items/journal/refusedgoaljournal.json");
    goal.post(confirm);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    for _ in 0..50 {
        goal.web.logic(&mut goal.app, &goal.ctx);
        goal.web.finish_goal_frame(&mut goal.app, &goal.ctx);
        if !ui::tickets::goal_busy(&goal.app) { break; }
        assert!(std::time::Instant::now() < deadline, "the refused goal confirm never completed");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let state = goal.state();
    assert!(journal.exists(), "a refused goal confirm recovered the journal: {state}");
    assert!(state["workItemsUnrecorded"]["restoreConfirm"].is_array());
    assert!(state["workItemsUnrecorded"]["discardConfirm"].is_object());
}

#[test]
fn stale_goal_history_reply_is_a_read_for_the_saved_changes_banner() {
    let mut goal = Goal::new();
    let mut request = goal.request("history", "stale-history");
    request["tip"] = json!("f".repeat(40));
    goal_pending_decisions(&mut goal, "stalehistory");
    goal_adoption_journal(&mut goal, "stalehistoryjournal", b"journal design\n");
    let journal = goal.root.join(".git/intcad-work-items/journal/stalehistoryjournal.json");
    goal.post(request);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    for _ in 0..50 {
        goal.web.logic(&mut goal.app, &goal.ctx);
        goal.web.finish_goal_frame(&mut goal.app, &goal.ctx);
        ui::tickets::poll_background(&mut goal.app, &goal.ctx);
        if !ui::tickets::goal_busy(&goal.app) && !goal.state()["workItemsHistoryBusy"].as_bool().unwrap_or(false) { break; }
        assert!(std::time::Instant::now() < deadline, "stale history never completed");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    for _ in 0..4 { goal.web.logic(&mut goal.app, &goal.ctx); goal.web.finish_goal_frame(&mut goal.app, &goal.ctx); }
    let state = goal.state();
    assert!(journal.exists(), "a stale History reply recovered the journal: {state}");
    assert!(state["workItemsUnrecorded"]["restoreConfirm"].is_array());
    assert!(state["workItemsUnrecorded"]["discardConfirm"].is_object());
}

#[test]
fn a_write_admission_for_root_a_is_not_consumed_by_a_scan_of_root_b() {
    let mut goal = Goal::with_branches(&[]);
    use_non_goal_delivery_item(&mut goal);
    let task = format!("refs/heads/task/{}", "goal");
    let task_tip = goal.git.resolve(&task).unwrap();
    let mut changed = Session::default();
    changed.execute("solid.box", &json!({"length": 12, "width": 7, "height": 3})).unwrap();
    let delivered = solidcraft_engine::io::write_design(&changed.doc);
    let tree = goal.git.tree_from(Some(&task_tip), &[("Box.sc".into(), Some(delivered))]).unwrap();
    let source = goal.git.commit_object(&tree, &[task_tip], "design change\n").unwrap();
    goal.git.text(&["update-ref", &task, &source]).unwrap();
    goal.tip = source;
    let state = goal.state();
    let context = state["workItemsContext"].as_str().unwrap().to_string();
    goal.send(json!({"type":"ticket_work_items_refresh","context":context})).unwrap();
    let main = goal.git.resolve("refs/heads/main").unwrap();
    goal.send(json!({"type":"ticket_work_items_delivery_open","context":context,"target":"refs/heads/main","targetTip":main})).unwrap();
    let comparison = goal.state()["workItems"]["comparison"]["id"].as_str().unwrap().to_string();
    goal.send(json!({"type":"ticket_work_items_compare_prepare","context":context,"comparison":comparison})).unwrap();
    let candidate = goal.state()["workItems"]["comparison"]["candidate"]["tree"].as_str().unwrap().to_string();
    intcad_project::work_items::set_test_publication_failure(true);
    let _ = goal.send(json!({"type":"ticket_work_items_delivery_confirm","context":context,"comparison":comparison,"targetTip":main,"tree":candidate}));
    intcad_project::work_items::set_test_publication_failure(false);
    let journal_dir = goal.git.private("journal").unwrap();
    let journal = std::fs::read_dir(&journal_dir).unwrap().filter_map(Result::ok)
        .find(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .expect("the failed delivery left a journal").path();
    let (_root_b, _, _owner_b) = open_second_project(&mut goal.app);
    ui::tickets::tick(&mut goal.app);
    goal.web.logic(&mut goal.app, &goal.ctx);
    assert!(journal.exists(), "scanning B consumed A's write admission");
    let index = ui::documents::open_sessions(&goal.app).iter()
        .position(|session| session.path.as_deref().is_some_and(|path| std::path::Path::new(path).starts_with(&goal.root)))
        .expect("A remains open");
    ui::documents::switch(&mut goal.app, index);
    for _ in 0..4 { ui::tickets::tick(&mut goal.app); goal.web.logic(&mut goal.app, &goal.ctx); }
    assert!(!journal.exists(), "returning to A did not resolve its admitted journal");
}

fn failed_delivery_with_journal() -> Goal {
    let mut goal = Goal::with_branches(&[]);
    use_non_goal_delivery_item(&mut goal);
    let task = format!("refs/heads/task/{}", "goal");
    let task_tip = goal.git.resolve(&task).unwrap();
    let mut changed = Session::default();
    changed.execute("solid.box", &json!({"length": 12, "width": 7, "height": 3})).unwrap();
    let delivered = solidcraft_engine::io::write_design(&changed.doc);
    let tree = goal.git.tree_from(Some(&task_tip), &[("Box.sc".into(), Some(delivered))]).unwrap();
    let source = goal.git.commit_object(&tree, &[task_tip], "design change\n").unwrap();
    goal.git.text(&["update-ref", &task, &source]).unwrap();
    goal.tip = source;
    let state = goal.state();
    let context = state["workItemsContext"].as_str().unwrap().to_string();
    goal.send(json!({"type":"ticket_work_items_refresh","context":context})).unwrap();
    let main = goal.git.resolve("refs/heads/main").unwrap();
    goal.send(json!({"type":"ticket_work_items_delivery_open","context":context,"target":"refs/heads/main","targetTip":main})).unwrap();
    let comparison = goal.state()["workItems"]["comparison"]["id"].as_str().unwrap().to_string();
    goal.send(json!({"type":"ticket_work_items_compare_prepare","context":context,"comparison":comparison})).unwrap();
    let candidate = goal.state()["workItems"]["comparison"]["candidate"]["tree"].as_str().unwrap().to_string();
    intcad_project::work_items::set_test_publication_failure(true);
    let error = goal.send(json!({"type":"ticket_work_items_delivery_confirm","context":context,"comparison":comparison,"targetTip":main,"tree":candidate})).unwrap_err();
    intcad_project::work_items::set_test_publication_failure(false);
    assert!(error.contains("injected publication failure"), "{error}");
    goal
}

#[test]
fn a_pending_write_admission_does_not_survive_an_account_transition() {
    for (label, account) in [
        ("sign-out", ui::account::State::default()),
        ("switch", ui::account::State::with_port(Box::new(Account::signed_in("bob")))),
    ] {
        let mut goal = failed_delivery_with_journal();
        let journal_dir = goal.git.private("journal").unwrap();
        let before = std::fs::read_dir(&journal_dir).unwrap().filter_map(Result::ok).count();
        assert!(before > 0, "the fixture did not leave a journal");
        ui::tickets::test_account_changed(&mut goal.app);
        goal.app.account = account;
        for _ in 0..4 { ui::tickets::tick(&mut goal.app); goal.web.logic(&mut goal.app, &goal.ctx); }
        let after = std::fs::read_dir(&journal_dir).unwrap().filter_map(Result::ok).count();
        assert_eq!(after, before, "the {label} transition let the old admission recover its journal");
    }
}

#[test]
fn a_publication_spawn_failure_never_admits_recovery() {
    let (mut goal, tip, _) = prepare_delivery(|_| {});
    goal_pending_decisions(&mut goal, "spawnfailure");
    goal_adoption_journal(&mut goal, "spawnfailurejournal", b"journal design\n");
    let journal = goal.root.join(".git/intcad-work-items/journal/spawnfailurejournal.json");
    ui::tickets::test_fail_next_publication_spawn(&goal.root);
    goal.settle();
    let state = goal.state();
    assert!(journal.exists(), "a publication that never spawned recovered the journal: {state}");
    assert!(state["workItemsUnrecorded"]["restoreConfirm"].is_array());
    assert!(state["workItemsUnrecorded"]["discardConfirm"].is_object());
    assert_eq!(goal.git.resolve(DELIVERY_REF).unwrap(), tip);
    assert!(state["workItemsNotice"].is_null(), "{state}");
    assert_eq!(state["workItemsDeliveryChange"]["result"]["status"], "refused", "{state}");
    assert!(!ui::tickets::test_delivery_change_held(&goal.app, &goal.root, DELIVERY_REF));
    std::fs::remove_file(journal).unwrap();
    goal.git.text(&["checkout", "HEAD", "--", "Box.sc"]).unwrap();
    let history = open_goal_history(&mut goal, &tip);
    let preview = delivery_preview(&mut goal, &history);
    goal.post(preview);
    goal.settle();
    let state = goal.state();
    assert_eq!(state["workItemsDeliveryChange"]["status"], "delivery_ready", "{state}");
}

#[test]
fn a_goal_spawn_failure_leaves_no_uncertain_hold() {
    let mut goal = Goal::new();
    goal.prepare_confirmation();
    ui::tickets::test_fail_next_publication_spawn(&goal.root);
    goal.settle();
    let state = goal.state();
    goal.assert_not_published();
    assert!(state["workItemsGoalUncertain"].is_null(), "{state}");
    assert!(state["workItemsNotice"].is_null(), "{state}");
    assert!(!ui::tickets::test_goal_held_at(&goal.app, &goal.root, "goal"));
    goal.prepare_confirmation_with_ids("review-retry", "confirm-retry");
    goal.settle();
    assert_ne!(goal.git.resolve(GOAL_REF).unwrap(), goal.tip);
}

#[test]
fn revoked_writer_refuses_parked_goal_publication() {
    check_revoked_goal_phase(true);
}

#[test]
fn revoked_writer_refuses_parked_goal_preparation() {
    check_revoked_goal_phase(false);
}

fn check_revoked_goal_phase(publishing: bool) {
    let mut goal = Goal::new();
    let (release, entered) = park_before_change_lock(&goal, publishing);
    if publishing {
        goal.prepare_confirmation();
        goal.admit_publication();
    } else {
        let review = goal.request("review", "review");
        goal.post(review);
        goal.settle();
        goal.submit_confirmation("confirm");
    }
    entered.recv_timeout(Duration::from_secs(15)).expect("goal worker never reached the project lock");
    assert_revoked_publication(&mut goal, release, false);
    goal.prepare_confirmation_with_ids("review-again", "confirm-again");
    goal.settle();
    assert_ne!(goal.git.resolve(GOAL_REF).unwrap(), goal.tip);
}

#[test]
fn revoked_writer_refuses_parked_delivery_undo() {
    check_revoked_delivery_phase(false, true);
}

#[test]
fn panel_manual_actions_remain_distinct_when_a_restore_file_changes() {
    let mut fixture = Goal::new();
    let (delivery, _, _, _) = deliver_checked_out_change(&mut fixture);
    settle_delivery_reload(&mut fixture);
    let history = open_goal_history(&mut fixture, &delivery);
    let preview = restore_preview(&mut fixture, &history);
    fixture.post(preview.clone());
    fixture.settle();
    let review = fixture.state()["workItemsDeliveryChange"]["review"].clone();
    assert!(review.is_object(), "the restore must have been reviewed");
    let path = fixture.root.join("Box.sc");
    let changed = b"edited outside the window after the restore preview";
    std::fs::write(&path, changed).unwrap();
    let _ = fixture.send(delivery_confirm(&preview, &review));
    fixture.settle();
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), delivery);
    assert_eq!(std::fs::read(path).unwrap(), changed);
    assert_ne!(fixture.state()["workItemsDeliveryChange"]["result"]["status"], "recorded");
}

#[test]
fn revoked_writer_refuses_parked_file_restore() {
    check_revoked_delivery_phase(true, true);
}

#[test]
fn revoked_writer_refuses_parked_undo_preparation() {
    check_revoked_delivery_phase(false, false);
}

#[test]
fn revoked_writer_refuses_parked_restore_preparation() {
    check_revoked_delivery_phase(true, false);
}

fn check_revoked_delivery_phase(restore: bool, publishing: bool) {
    let mut goal = Goal::new();
    let (delivery, _, _, _) = deliver_checked_out_change(&mut goal);
    settle_delivery_reload(&mut goal);
    let preview = |goal: &mut Goal| {
        let history = open_goal_history(goal, &delivery);
        if restore { restore_preview(goal, &history) } else { delivery_preview(goal, &history) }
    };
    let request = preview(&mut goal);
    let (release, entered) = park_before_change_lock(&goal, publishing);
    submit_notice_change(&mut goal, request);
    if publishing {
        goal.admit_publication();
    }
    entered.recv_timeout(Duration::from_secs(15)).expect("delivery worker never reached the project lock");
    assert_revoked_publication(&mut goal, release, true);
    let request = preview(&mut goal);
    confirm_delivery_change(&mut goal, request);
    assert_eq!(goal.state()["workItemsDeliveryChange"]["result"]["status"], "recorded");
}

fn park_before_change_lock(goal: &Goal, publishing: bool) -> (std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>) {
    // A first acquisition initializes lock bookkeeping even if its transaction is refused.
    drop(intcad_project::work_items::Lock::acquire(&goal.git).unwrap());
    let (release, parked) = std::sync::mpsc::channel();
    let (entered, at_lock) = std::sync::mpsc::channel();
    intcad_project::work_items::panel::test_before_change_lock(goal.git.root().to_owned(), publishing, move || {
        let _ = entered.send(());
        let _ = parked.recv();
    });
    (release, at_lock)
}

fn assert_revoked_publication(goal: &mut Goal, gate: std::sync::mpsc::Sender<()>, delivery: bool) {
    use crate::assistant_ticket_writes_tests::project_evidence;
    let objects = || ["cat-file", "--batch-all-objects", "--batch-check=%(objectname)"];
    let before_objects = goal.git.text(&objects()).unwrap();
    let before = project_evidence(&goal.root);
    goal.app.account = ui::account::State::default();
    ui::tickets::test_account_changed(&mut goal.app);
    gate.send(()).unwrap();
    goal.settle_publication();
    assert_eq!(goal.git.text(&objects()).unwrap(), before_objects, "a revoked worker wrote candidate objects");
    assert_eq!(project_evidence(&goal.root), before, "a revoked publication changed the project");
    let state = goal.state();
    let reply = &state[if delivery { "workItemsDeliveryChange" } else { "workItemsGoal" }];
    assert_eq!(reply["error"]["refusal"], "sign_in", "{reply}");
    assert!(!ui::tickets::goal_busy(&goal.app));
    assert!(!ui::tickets::test_goal_held_at(&goal.app, &goal.root, "goal"));
    assert!(!ui::tickets::test_delivery_change_held(&goal.app, &goal.root, DELIVERY_REF));
    goal.app.account = ui::account::State::with_port(Box::new(Account::signed_in("alice")));
    ui::tickets::test_account_changed(&mut goal.app);
    open_goal_page(goal);
}

#[test]
fn an_old_account_completion_without_a_notice_cannot_replace_the_new_accounts_result() {
    let mut goal = Goal::new();
    goal.prepare_confirmation();
    let gate = goal.park_after_publication_writer_check();
    ui::tickets::test_account_changed(&mut goal.app);
    goal.app.account = ui::account::State::with_port(Box::new(Account::signed_in("bob")));
    ui::tickets::test_write_notice(&mut goal.app, "deliver", "recorded");
    let newer = goal.state()["workItemsNotice"]["commit"].clone();
    assert!(newer.is_string());
    gate.send(()).unwrap();
    goal.settle_publication();
    assert_ne!(goal.git.resolve(GOAL_REF).unwrap(), goal.tip, "the old worker actually wrote");
    assert_eq!(goal.state()["workItemsNotice"]["commit"], newer, "the old worker erased the new receipt");
}

#[cfg(unix)]
#[test]
fn a_goal_publication_from_a_symlinked_design_admits_its_canonical_checkout() {
    let mut goal = Goal::new();
    let alias = goal.root.with_extension("alias");
    std::os::unix::fs::symlink(&goal.root, &alias).unwrap();
    goal.app.session.path = Some(alias.join("Box.sc").to_string_lossy().into_owned());
    ui::tickets::project_changed(&mut goal.app);
    open_goal_page(&mut goal);
    let bytes = std::fs::read(goal.root.join("Box.sc")).unwrap();
    let gate = goal.start_publication();
    goal_pending_decisions(&mut goal, "symlinkdecision");
    std::fs::write(goal.root.join("Box.sc"), &bytes).unwrap();
    let (other, _, _owner_b) = open_second_project(&mut goal.app);
    let other_bytes = std::fs::read(other.join("Box.sc")).unwrap();
    goal.state();
    gate.send(()).unwrap();
    goal.settle_publication();
    assert_ne!(goal.git.resolve(GOAL_REF).unwrap(), goal.tip);
    goal_adoption_journal(&mut goal, "symlinkjournal", &bytes);
    let journal = goal.root.join(".git/intcad-work-items/journal/symlinkjournal.json");
    goal.state();
    assert!(journal.exists(), "B consumed A's admission");
    let index = ui::documents::open_sessions(&goal.app).iter()
        .position(|session| session.path.as_deref().is_some_and(|path| std::path::Path::new(path).starts_with(&alias)))
        .unwrap();
    ui::documents::switch(&mut goal.app, index);
    let state = goal.state();
    assert!(!journal.exists(), "the canonical worker's admission did not reach the aliased checkout");
    assert!(state["workItemsUnrecorded"]["restoreConfirm"].is_null());
    assert!(state["workItemsUnrecorded"]["discardConfirm"].is_null());
    assert_eq!(std::fs::read(goal.root.join("Box.sc")).unwrap(), bytes);
    assert_eq!(std::fs::read(other.join("Box.sc")).unwrap(), other_bytes);
    std::fs::remove_file(alias).unwrap();
    std::fs::remove_dir_all(other).unwrap();
}

#[test]
fn a_moved_checkout_does_not_offer_its_notice_on_another_project() {
    let mut goal = Goal::new();
    ui::tickets::test_write_notice(&mut goal.app, "deliver", "recorded");
    let recorded = goal.state()["workItemsNotice"]["commit"].clone();
    assert!(recorded.is_string());
    let moved = goal.root.with_extension("moved");
    std::fs::rename(&goal.root, &moved).unwrap();
    wait_for_checkout_state(&mut goal, |page| page["workItemsNotice"].is_null());
    let (other, _, _owner_b) = open_second_project(&mut goal.app);
    assert!(goal.state()["workItemsNotice"].is_null());
    std::fs::rename(moved, &goal.root).unwrap();
    let original = ui::documents::open_sessions(&goal.app).iter()
        .position(|session| session.path.as_deref().is_some_and(|path| std::path::Path::new(path).starts_with(&goal.root)))
        .unwrap();
    ui::documents::switch(&mut goal.app, original);
    wait_for_checkout_state(&mut goal, |page| page["workItemsNotice"]["commit"] == recorded);
    std::fs::remove_dir_all(other).unwrap();
}

fn wait_for_checkout_state(goal: &mut Goal, ready: impl Fn(&Value) -> bool) -> Value {
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        let state = goal.state();
        if ready(&state) {
            return state;
        }
        assert!(Instant::now() < until, "the checkout observation did not reach the required state");
        std::thread::yield_now();
    }
}

#[test]
fn replacing_a_checkout_at_the_same_path_does_not_inherit_its_notice_or_decisions() {
    let mut goal = Goal::new();
    goal_pending_decisions(&mut goal, "replacedcheckout");
    ui::tickets::test_write_notice(&mut goal.app, "deliver", "recorded");
    let original = goal.state();
    assert!(original["workItemsNotice"].is_object());
    // Repopulate the prompts after the successful write invalidated them.
    ui::tickets::test_set_pending_archive_decisions(&mut goal.app, "replacedcheckout");
    assert!(goal.state()["workItemsUnrecorded"]["restoreConfirm"].is_array());
    let mut other = Goal::new();
    let replacement_bytes = std::fs::read(other.root.join("Box.sc")).unwrap();
    goal_adoption_journal(&mut other, "replacementjournal", &replacement_bytes);
    let moved = goal.root.with_extension("replaced");
    std::fs::rename(&goal.root, &moved).unwrap();
    std::fs::rename(&other.root, &goal.root).unwrap();
    let replacement = wait_for_checkout_state(&mut goal, |page| {
        page["workItemsContext"] != original["workItemsContext"]
    });
    assert_ne!(replacement["workItemsContext"], original["workItemsContext"]);
    assert!(replacement["workItemsNotice"].is_null());
    assert!(replacement["workItemsUnrecorded"]["restoreConfirm"].is_null());
    assert!(replacement["workItemsUnrecorded"]["discardConfirm"].is_null());
    assert!(goal.root.join(".git/intcad-work-items/journal/replacementjournal.json").exists(),
        "the old design tab was mistaken for opening the replacement project");
    assert_eq!(std::fs::read(goal.root.join("Box.sc")).unwrap(), replacement_bytes);
    std::fs::rename(&goal.root, &other.root).unwrap();
    std::fs::rename(moved, &goal.root).unwrap();
}

#[test]
fn a_proven_replacement_releases_the_old_checkouts_panel_goal_hold() {
    let mut goal = Goal::new();
    open_goal_page(&mut goal);
    ui::tickets::test_mark_goal_uncertain(&mut goal.app, "goal");
    assert!(ui::tickets::test_goal_held_at(&goal.app, &goal.root, "goal"));
    let replacement = Goal::new();
    let away = goal.root.with_extension("held-away");
    std::fs::rename(&goal.root, &away).unwrap();
    std::fs::rename(&replacement.root, &goal.root).unwrap();
    let context = goal.state()["workItemsContext"].clone();
    let until = Instant::now() + Duration::from_secs(3);
    while ui::tickets::test_goal_held_at(&goal.app, &goal.root, "goal") && Instant::now() < until {
        goal.state();
        std::thread::yield_now();
    }
    let held = ui::tickets::test_goal_held_at(&goal.app, &goal.root, "goal");
    std::fs::rename(&goal.root, &replacement.root).unwrap();
    std::fs::rename(&away, &goal.root).unwrap();
    assert!(!held, "the replacement inherited a goal hold (context {context})");
}

#[test]
fn an_installed_delivery_waits_to_reload_while_the_project_is_unreadable() {
    let mut fixture = Goal::with_branches(&[]);
    let uid = fixture.app.session.uid;
    let (_, _, _, installed) = deliver_checked_out_change(&mut fixture);
    assert!(ui::tickets::test_reload_pending(&fixture.app));
    let context = fixture.state()["workItemsContext"].clone();
    let manifest = fixture.root.join(".intcad/project.toml");
    let original = std::fs::read(&manifest).unwrap();
    std::fs::write(&manifest, b"[incomplete").unwrap();
    assert!(fixture.send(json!({"type": "ticket_work_items_refresh", "context": context})).is_err());
    for _ in 0..3 {
        ui::tickets::tick(&mut fixture.app);
        fixture.app.logic(&fixture.ctx);
        assert_eq!(fixture.app.session.uid, uid, "the reload started while identity was unknown");
        assert!(!ui::save_job::start(&mut fixture.app, "file.save", json!({})));
        assert!(fixture.app.status.as_ref().is_some_and(|(text, _, _)| text.contains("cannot be read")));
    }
    std::fs::write(&manifest, original).unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while fixture.app.session.uid == uid {
        assert!(ui::tickets::test_save_blocked(&fixture.app, "file.save", &json!({})));
        assert!(ui::tickets::test_save_blocked(
            &fixture.app, "file.save_as", &json!({"path": fixture.root.join("nested/Copy.sc")}),
        ));
        fixture.app.logic(&fixture.ctx);
        ui::tickets::tick(&mut fixture.app);
        assert!(Instant::now() < until, "the delivery failed to reload after the project came back");
        std::thread::yield_now();
    }
    settle_delivery_reload(&mut fixture);
    assert_design_matches(&fixture, &installed);
}

#[test]
fn an_unreadable_manifest_does_not_lose_a_started_delivery_completion() {
    check_deferred_delivery_change(false, false, false);
}

#[test]
fn an_unreadable_manifest_keeps_the_design_owned_through_undo_and_reload() {
    check_deferred_delivery_change(true, false, false);
}

#[test]
fn a_deferred_restore_does_not_replace_a_newer_same_account_receipt() {
    check_deferred_delivery_change(false, true, false);
}

#[test]
fn an_unreadable_project_can_save_a_copy_outside_while_the_delivery_is_deferred() {
    check_deferred_delivery_change(false, false, true);
}

fn check_deferred_delivery_change(undo: bool, newer_receipt: bool, save_copy: bool) {
    let mut fixture = Goal::new();
    let (delivery, _, _, _) = deliver_checked_out_change(&mut fixture);
    settle_delivery_reload(&mut fixture);
    let history = open_goal_history(&mut fixture, &delivery);
    let preview = if undo { delivery_preview(&mut fixture, &history) }
        else { restore_preview(&mut fixture, &history) };
    prepare_notice_change(&mut fixture, preview);
    let release = ui::tickets::test_stall_next_tickets_worker(&mut fixture.app);
    let until = Instant::now() + Duration::from_secs(15);
    while !ui::tickets::goal_publishing(&fixture.app) {
        fixture.web.logic(&mut fixture.app, &fixture.ctx);
        fixture.web.finish_goal_frame(&mut fixture.app, &fixture.ctx);
        assert!(Instant::now() < until, "restore did not reach publication");
    }
    release.send(()).unwrap();
    fixture.ready();
    let restored = fixture.git.resolve(DELIVERY_REF).unwrap();
    assert_ne!(restored, delivery);
    let manifest = fixture.root.join(".intcad/project.toml");
    let original = std::fs::read(&manifest).unwrap();
    std::fs::write(&manifest, b"[incomplete").unwrap();
    ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
    let hidden = fixture.state();
    assert!(hidden["workItemsNotice"]["primaryAction"].is_null());
    assert_eq!(hidden["workItemsOwned"], true, "a deferred publication still owns the project");
    assert_eq!(hidden["workItemsOwnerReason"], ui::i18n::tr_reading("ui.work_items_owner_operation_unreadable"));
    let inside = fixture.root.join("Another.sc");
    let outside = fixture.root.with_extension("copy.sc");
    if !newer_receipt {
        assert!(ui::tickets::goal_publishing(&fixture.app), "the finished write no longer owns the checkout");
        for (command, params) in [("file.save", json!({})), ("file.save_as", json!({"path": inside}))] {
            assert!(!ui::save_job::start(&mut fixture.app, command, params));
            assert!(fixture.app.status.as_ref().is_some_and(|(text, _, _)| text.contains("cannot be read")));
        }
        assert!(!ui::tickets::test_save_blocked(&fixture.app, "file.save_as", &json!({"path": outside})));
        assert!(ui::tickets::test_edit_blocked_path(&fixture.app, &fixture.root.join("Box.sc")));
        for (command, params) in [
            ("solid.sphere", json!({"diameter": 9})), ("edit.undo", json!({})), ("edit.redo", json!({})),
        ] {
            assert_eq!(fixture.app.run(command, params).unwrap_err(), "a file operation is in progress");
        }
    }
    if save_copy {
        let opened = std::rc::Rc::new(std::cell::Cell::new(0));
        let calls = opened.clone();
        fixture.app.services.pick_save = Some(Box::new(move |_, _| {
            calls.set(calls.get() + 1);
            Box::pin(std::future::pending())
        }));
        fixture.app.status = None;
        // Ctrl+Shift+S calls the same Save As entry after keyboard focus arbitration.
        ui::toolbar::test_save_as_action(&mut fixture.app);
        assert_eq!(opened.get(), 0, "Save As opened a picker during the held restore");
        assert!(!fixture.app.file_picker_busy());
        assert!(fixture.app.status.as_ref().is_some_and(|(text, _, error)| *error && text.contains("cannot be read")), "{:?}", fixture.app.status);
        let uid_a = fixture.app.session.uid;
        let (_, _, _owner_b) = open_second_project(&mut fixture.app);
        fixture.state(); // Observe B as the current project before opening its picker.
        let path = inside.to_string_lossy().into_owned();
        fixture.app.services.pick_save = Some(Box::new(move |_, _| Box::pin(std::future::ready(Some(path.clone())))));
        fixture.app.status = None;
        ui::toolbar::test_save_as_action(&mut fixture.app);
        assert!(fixture.app.file_picker_busy(), "B should be able to open the picker");
        fixture.app.logic(&fixture.ctx);
        assert!(!fixture.app.file_picker_busy(), "the returned path should have been refused immediately");
        assert!(!inside.exists(), "the picker wrote into A's held checkout");
        assert!(fixture.app.status.as_ref().is_some_and(|(text, _, error)| *error && text.contains("cannot be read")));
        let a = ui::documents::open_sessions(&fixture.app).iter().position(|session| session.uid == uid_a).unwrap();
        ui::documents::switch(&mut fixture.app, a);
        let installed = std::fs::read(fixture.root.join("Box.sc")).unwrap();
        assert!(ui::save_job::start(&mut fixture.app, "file.save_as", json!({"path": outside})));
        ui::save_job::tick(&mut fixture.app, true);
        assert!(outside.is_file());
        assert_eq!(std::fs::read(fixture.root.join("Box.sc")).unwrap(), installed);
        assert!(ui::tickets::goal_publishing(&fixture.app), "the copy released the original checkout");
        std::fs::remove_file(outside).unwrap();
        std::fs::write(&manifest, original).unwrap();
        return;
    }
    std::fs::write(&manifest, original).unwrap();
    if newer_receipt {
        ui::tickets::test_write_notice(&mut fixture.app, "deliver", "recorded");
    }
    let installed = std::fs::read(fixture.root.join("Box.sc")).unwrap();
    let expected_uid = fixture.app.session.uid;
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
        fixture.state();
        ui::tickets::tick(&mut fixture.app);
        if !newer_receipt && fixture.app.session.uid == expected_uid {
            assert!(ui::tickets::test_save_blocked(&fixture.app, "file.save", &json!({})),
                "saving was admitted before the installed design reloaded");
        }
        fixture.app.logic(&fixture.ctx);
        if fixture.app.session.uid != expected_uid && fixture.app.file_load.idle() {
            break;
        }
        assert!(Instant::now() < until, "a started delivery change did not reload");
        std::thread::yield_now();
    }
    assert_design_matches(&fixture, &installed);
    let state = fixture.state();
    if newer_receipt {
        assert_eq!(state["workItemsNotice"]["commit"], "test-commit");
    } else {
        assert_eq!(state["workItemsNotice"]["commit"], restored);
        assert_eq!(state["workItemsNotice"]["operation"], if undo { "delivery_undone" } else { "file_restored" });
    }
}

#[test]
fn a_new_account_can_explicitly_recover_an_old_accounts_warning() {
    fn project_bytes(path: &std::path::Path) -> std::collections::BTreeMap<std::path::PathBuf, Vec<u8>> {
        let mut files = std::collections::BTreeMap::new();
        for entry in std::fs::read_dir(path).unwrap() {
            let entry = entry.unwrap();
            if entry.file_name() == ".git" { continue; }
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                files.extend(project_bytes(&path));
            } else {
                files.insert(path.clone(), std::fs::read(path).unwrap());
            }
        }
        files
    }
    let mut goal = failed_delivery_with_journal();
    assert_eq!(goal.app.account.view().account_label.as_deref(), Some("alice"));
    let journal = std::fs::read_dir(goal.git.private("journal").unwrap()).unwrap().next().unwrap().unwrap().path();
    let journal_bytes = std::fs::read(&journal).unwrap();
    let refs = goal.git.text(&["show-ref"]).unwrap();
    let index = goal.git.git_dir().join("index");
    let index_bytes = std::fs::read(&index).unwrap();
    let files = project_bytes(&goal.root);
    goal.app.account = ui::account::State::with_port(Box::new(Account::lifecycle("", ui::account::LifecycleEvent::SignedOut)));
    goal.app.drain_account_lifecycle();
    for (label, signed_in) in [("signed out", false), ("bob", true)] {
        if signed_in {
            goal.app.account = ui::account::State::with_port(Box::new(Account::signed_in(label)));
            ui::tickets::pass_host(&mut goal.app);
        }
        for _ in 0..4 {
            goal.web.logic(&mut goal.app, &goal.ctx);
            goal.web.finish_goal_frame(&mut goal.app, &goal.ctx);
            ui::tickets::tick(&mut goal.app);
            assert!(!ui::tickets::test_write_recovery_admitted(&goal.app), "{label}");
            assert!(!ui::tickets::work_items_recovery_busy(&goal.app), "{label}");
        }
        let state = goal.state();
        assert_eq!(state["workItemsCanComment"], signed_in);
        assert_eq!(state["workItemsNotice"]["outcome"], "uncertain");
        assert_eq!(state["workItemsNotice"]["primaryAction"], "recover");
        assert!(!ui::tickets::test_write_recovery_admitted(&goal.app), "{label}");
        assert_eq!(project_bytes(&goal.root), files, "{label}");
        assert_eq!(goal.git.text(&["show-ref"]).unwrap(), refs, "{label}");
        assert_eq!(std::fs::read(&index).unwrap(), index_bytes, "{label}");
        assert_eq!(std::fs::read(&journal).unwrap(), journal_bytes, "{label}");
        if !signed_in {
            assert_eq!(
                goal.send(json!({"type":"ticket_work_items_recovery_run","context":state["workItemsContext"]})).unwrap_err(),
                "Sign in to make changes",
            );
            assert_eq!(goal.state()["refusal"], json!({"kind":"sign_in_to_make_changes"}));
        }
    }
    let state = goal.state();
    assert_eq!(goal.app.account.view().account_label.as_deref(), Some("bob"));
    goal.send(json!({"type":"ticket_work_items_recovery_run","context":state["workItemsContext"]})).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while ui::tickets::work_items_recovery_busy(&goal.app) {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < deadline, "Bob's recovery did not finish");
        std::thread::yield_now();
    }
    assert!(!journal.exists());
    assert_eq!(goal.git.text(&["show-ref"]).unwrap(), refs, "repair does not add a commit attributed to either account");
}

#[test]
fn signing_back_into_the_same_account_does_not_restore_its_write_admission() {
    let mut goal = failed_delivery_with_journal();
    let account = goal.app.account.view().account_label.clone().unwrap();
    let journal = std::fs::read_dir(goal.git.private("journal").unwrap()).unwrap()
        .next().unwrap().unwrap().path();
    goal.app.account = ui::account::State::with_port(Box::new(Account::lifecycle(
        "", ui::account::LifecycleEvent::SignedOut,
    )));
    goal.app.drain_account_lifecycle();
    assert_eq!(account, "alice", "sign back into the fixture's original account");
    goal.app.account = ui::account::State::with_port(Box::new(Account::signed_in("alice")));
    for _ in 0..3 { goal.state(); }
    assert!(journal.exists(), "signing in again restored the old write admission");
    let context = goal.state()["workItemsContext"].clone();
    goal.send(json!({"type":"ticket_work_items_recovery_run","context":context})).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while ui::tickets::work_items_recovery_busy(&goal.app) {
        goal.app.logic(&goal.ctx);
        assert!(Instant::now() < deadline, "explicit recovery did not finish");
        std::thread::yield_now();
    }
    assert!(!journal.exists());
}

#[test]
fn an_in_flight_publication_does_not_admit_under_the_new_account() {
    for (label, account) in [
        ("sign-out", ui::account::State::default()),
        ("switch", ui::account::State::with_port(Box::new(Account::signed_in("bob")))),
    ] {
        let mut goal = Goal::new();
        let gate = goal.start_publication();
        goal_pending_decisions(&mut goal, &format!("inflight{label}"));
        goal_adoption_journal(&mut goal, &format!("inflightjournal{label}"), b"journal design\n");
        let journal = goal.root.join(format!(".git/intcad-work-items/journal/inflightjournal{label}.json"));
        ui::tickets::test_account_changed(&mut goal.app);
        goal.app.account = account;
        gate.send(()).unwrap();
        goal.settle_publication();
        for _ in 0..4 { goal.web.logic(&mut goal.app, &goal.ctx); goal.web.finish_goal_frame(&mut goal.app, &goal.ctx); }
        let state = goal.state();
        assert!(journal.exists(), "{label}: the old account's in-flight publication admitted recovery: {state}");
        assert!(state["workItemsUnrecorded"]["restoreConfirm"].is_array(), "{label}");
        assert!(state["workItemsUnrecorded"]["discardConfirm"].is_object(), "{label}");
    }
}

#[test]
fn refused_delivery_confirmation_kinds_never_recover() {
    for case in ["signed-out", "stale-context", "closed-comparison", "session-blocked"] {
        let (mut goal, _tip, confirm) = prepare_delivery(|_| {});
        let context = confirm["context"].as_str().unwrap().to_string();
        goal_pending_decisions(&mut goal, &format!("refusal{case}"));
        goal_adoption_journal(&mut goal, &format!("journal{case}"), b"journal design\n");
        let journal = goal.root.join(format!(".git/intcad-work-items/journal/journal{case}.json"));
        let mut message = confirm.clone();
        match case {
            "signed-out" => goal.app.account = ui::account::State::default(),
            "stale-context" => message["context"] = json!("outdated"),
            "closed-comparison" => {
                goal.post(json!({"type":"ticket_work_items_compare_cancel","context":context,"comparison":"retired"}));
            }
            "session-blocked" => { goal.app.session.execute("solid.sphere", &json!({"diameter": 2})).unwrap(); }
            _ => unreachable!(),
        }
        let _ = goal.send(message);
        for _ in 0..4 { goal.web.logic(&mut goal.app, &goal.ctx); goal.web.finish_goal_frame(&mut goal.app, &goal.ctx); }
        let state = goal.state();
        assert!(journal.exists(), "{case}: a refused delivery confirmation recovered the journal: {state}");
        assert!(state["workItemsUnrecorded"]["restoreConfirm"].is_array(), "{case}");
        assert!(state["workItemsUnrecorded"]["discardConfirm"].is_object(), "{case}");
    }
}

#[test]
fn refused_goal_confirmation_kinds_never_recover() {
    for case in ["signed-out", "stale-context", "session-blocked"] {
        let mut goal = Goal::new();
        let review = goal.request("review", &format!("review{case}"));
        goal.post(review);
        goal.settle();
        let ready = goal.state()["workItemsGoal"]["review"].clone();
        let mut confirm = goal.request("confirm", &format!("confirm{case}"));
        confirm["review"] = ready["id"].clone();
        confirm["tree"] = ready["tree"].clone();
        goal_pending_decisions(&mut goal, &format!("goalrefusal{case}"));
        goal_adoption_journal(&mut goal, &format!("goaljournal{case}"), b"journal design\n");
        let journal = goal.root.join(format!(".git/intcad-work-items/journal/goaljournal{case}.json"));
        match case {
            "signed-out" => goal.app.account = ui::account::State::default(),
            "stale-context" => confirm["context"] = json!("outdated"),
            "session-blocked" => { goal.app.session.execute("solid.sphere", &json!({"diameter": 2})).unwrap(); }
            _ => unreachable!(),
        }
        goal.post(confirm);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        for _ in 0..50 {
            goal.web.logic(&mut goal.app, &goal.ctx);
            goal.web.finish_goal_frame(&mut goal.app, &goal.ctx);
            if !ui::tickets::goal_busy(&goal.app) { break; }
            assert!(std::time::Instant::now() < deadline, "{case}: confirm never completed");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        for _ in 0..4 { goal.web.logic(&mut goal.app, &goal.ctx); goal.web.finish_goal_frame(&mut goal.app, &goal.ctx); }
        let state = goal.state();
        assert!(journal.exists(), "{case}: a refused goal confirmation recovered the journal: {state}");
        assert!(state["workItemsUnrecorded"]["restoreConfirm"].is_array(), "{case}");
        assert!(state["workItemsUnrecorded"]["discardConfirm"].is_object(), "{case}");
    }
}

#[test]
fn goal_delivery_preview_reply_is_a_read_for_the_saved_changes_banner() {
    let (mut goal, history) = delivered_history();
    let preview = delivery_preview(&mut goal, &history);
    assert_goal_reply_is_a_read(&mut goal, |goal| {
        goal.post(preview.clone());
        goal.settle();
    });
}

#[test]
#[cfg(unix)]
fn a_packaged_session_offers_the_work_items_tools_under_agent_safe_names() {
    let chat = ui::agent_chat::test_packaged_session_new(Some("Part tickets are on."), false, true);
    let bridge = &chat["params"]["_meta"]["intcad"]["cadBridge"];
    assert_eq!(bridge["version"], 1, "{chat}");
    let tools = bridge["tools"].as_array().expect("the packaged session is handed a catalog");
    let names: Vec<&str> = tools.iter().filter_map(|tool| tool["name"].as_str()).collect();
    let agent_safe = |name: &str| {
        name.char_indices().all(|(index, c)| if index == 0 { c.is_ascii_lowercase() } else { c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' })
            && name.len() <= 64
    };
    assert!(names.iter().all(|name| agent_safe(name)), "the agent accepts every offered name: {names:?}");
    for wanted in ["work_item_list", "work_item_inspect", "work_item_create", "work_item_comment"] {
        assert!(names.contains(&wanted), "{wanted} is offered: {names:?}");
    }
    assert!(!names.iter().any(|name| name.starts_with("work_item.")), "no dotted name reaches the agent: {names:?}");
    assert_eq!(names.len(), names.iter().collect::<std::collections::BTreeSet<_>>().len(), "no duplicate name: {names:?}");
    assert!(names.len() <= 128, "the agent's catalog limit: {}", names.len());
    let create = tools.iter().find(|tool| tool["name"] == "work_item_create").expect("the create tool");
    assert_eq!(create["inputSchema"]["required"], json!(["kind", "title"]), "{create}");
    assert_eq!(create["inputSchema"]["properties"]["kind"]["enum"], json!(["goal", "ticket", "requirement", "decision"]));
    assert_eq!(create["annotations"]["readOnlyHint"], false);

    // Without the Tickets block the session gets the design's tools and no Work Items ones.
    let plain = ui::agent_chat::test_packaged_session_new(None, false, true);
    let plain_tools = plain["params"]["_meta"]["intcad"]["cadBridge"]["tools"].as_array().unwrap();
    assert!(plain_tools.iter().all(|tool| !tool["name"].as_str().unwrap_or_default().starts_with("work_item_")));

    // With Tickets but no host provenance (signed out) the session lists no Work Items tools.
    let signed_out = ui::agent_chat::test_packaged_session_new(Some("Part tickets are on."), false, false);
    let signed_out_tools = signed_out["params"]["_meta"]["intcad"]["cadBridge"]["tools"].as_array().unwrap();
    assert!(signed_out_tools.iter().all(|tool| !tool["name"].as_str().unwrap_or_default().starts_with("work_item_")),
        "a signed-out session is not offered the Work Items tools: {signed_out_tools:?}");

    // A next-step guessing session has no design tools at all.
    let guess = ui::agent_chat::test_packaged_session_new(Some("Part tickets are on."), true, true);
    assert!(guess["params"]["_meta"]["intcad"].get("cadBridge").is_none(), "a guess gets no design tools: {guess}");
}

#[test]
#[cfg(unix)]
fn a_packaged_handoff_keeps_its_session_and_admits_the_goal_read() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    let (billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let record = ui::agent_chat::test_install_packaged_chat(&mut usable.app, &usable.ctx);
    ui::agent_chat::new_chat(&mut usable.app);
    let lines = drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(&lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    let first = packaged_session_new(&lines, 0);
    assert_eq!(packaged_tool_names(&first).iter().any(|name| name == "work_item_list"), true,
        "a signed-in session with Tickets is offered the Work Items tools: {first}");
    let s1 = packaged_session_id(&lines, 0);
    prepare_handoff_goal(&mut usable);
    ui::agent_chat::test_start_goal_handoff(&mut usable.app, &usable.ctx, "goal").unwrap();
    settle_ready_window(&mut usable);
    let lines = drive_packaged_chat(&mut usable, &record, |lines, _| packaged_callback_reply(lines).is_some());
    let prompt = packaged_prompt(&lines, 0);
    assert_eq!(prompt["params"]["sessionId"], s1, "the first turn goes on the offered session: {prompt}");
    let callback = packaged_callback(&lines).expect("the agent's callback");
    assert_eq!(callback["params"]["sessionId"], s1, "{callback}");
    assert_eq!(callback["params"]["turn"], prompt["params"]["_meta"]["intcad"]["cadTurn"], "{callback}");
    let reply = packaged_callback_reply(&lines).unwrap();
    let items = reply["result"]["structuredContent"]["items"].as_array().unwrap_or_else(|| panic!("the goal's items: {reply}"));
    assert!(items.iter().any(|item| item["id"] == "goal"), "the admitted read returns the goal: {reply}");
    assert_eq!(billing.began(), 1, "the admitted read was billed once");
}

#[test]
#[cfg(unix)]
fn a_signed_out_session_is_replaced_before_the_handoff_tools() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    let record = ui::agent_chat::test_install_packaged_chat(&mut usable.app, &usable.ctx);
    ui::agent_chat::new_chat(&mut usable.app);
    let lines = drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(&lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    assert!(packaged_tool_names(&packaged_session_new(&lines, 0)).iter().all(|name| !name.starts_with("work_item_")),
        "a signed-out session lists no Work Items tools");
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    prepare_handoff_goal(&mut usable);
    ui::agent_chat::test_start_goal_handoff(&mut usable.app, &usable.ctx, "goal").unwrap();
    settle_ready_window(&mut usable);
    let lines = drive_packaged_chat(&mut usable, &record, |lines, _| packaged_callback_reply(lines).is_some());
    assert_eq!(packaged_results(&lines, "session/new").len(), 2, "the hand-off opened a fresh session after sign-in");
    assert!(packaged_tool_names(&packaged_session_new(&lines, 1)).iter().any(|name| name == "work_item_list"),
        "the fresh session lists the Work Items tools");
    let s2 = packaged_session_id(&lines, 1);
    assert_eq!(packaged_prompt(&lines, 0)["params"]["sessionId"], s2, "the first turn goes on the fresh session");
    let reply = packaged_callback_reply(&lines).unwrap();
    assert_ne!(reply["result"]["isError"], true, "the callback on the fresh session is admitted: {reply}");
}

#[test]
#[cfg(unix)]
fn a_tickets_off_session_cannot_call_a_mapped_name_once_tickets_turn_on() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    usable.app.preferences.part_tickets = false;
    let record = ui::agent_chat::test_install_packaged_chat(&mut usable.app, &usable.ctx);
    ui::agent_chat::new_chat(&mut usable.app);
    let lines = drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(&lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    assert!(packaged_tool_names(&packaged_session_new(&lines, 0)).iter().all(|name| !name.starts_with("work_item_")),
        "a session opened with Tickets off is not offered the Work Items tools");
    usable.app.preferences.part_tickets = true;
    let (billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let before = usable.git.text(&["show-ref"]).unwrap();
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Check the list".into());
    let lines = drive_packaged_chat(&mut usable, &record, |lines, _| packaged_callback_reply(lines).is_some());
    let reply = packaged_callback_reply(&lines).unwrap();
    assert_eq!(reply["error"]["code"], -32602, "the unoffered mapped name is refused: {reply}");
    assert_eq!(reply["error"]["message"], "This Work Items action is not available in this window.");
    assert!(!ui::agent_chat::test_bridge_admission_pending(&usable.app), "the refused call captured nothing");
    assert_eq!(billing.began(), 0, "the refused call was not billed");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the refused call wrote nothing");
}

#[test]
#[cfg(unix)]
fn a_packaged_dotted_work_item_callback_is_refused_even_from_the_offered_session() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    let (billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let record = ui::agent_chat::test_install_packaged_chat_pair(
        &mut usable.app, &usable.ctx,
        "work_item.list", &json!({}),
        "work_item_list", &json!({}),
    );
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    assert!(packaged_tool_names(&packaged_session_new(&chat_lines(&record), 0)).iter().any(|name| name == "work_item_list"),
        "the session was offered the mapped Work Items tools");
    bind_window_goal_on_copy(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let before = usable.git.text(&["show-ref"]).unwrap();
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Read the list".into());
    let lines = drive_packaged_chat(&mut usable, &record, |lines, _| {
        let callbacks: Vec<&Value> = lines.iter().filter(|line| line["method"] == "_intcad/cad/tool").collect();
        callbacks.len() == 2 && callbacks.iter().all(|callback| packaged_reply_for(lines, callback).is_some())
    });
    let dotted = packaged_callback_named(&lines, "work_item.list").expect("the dotted callback");
    let refused = packaged_reply_for(&lines, dotted).expect("the dotted reply");
    assert_eq!(refused["error"]["code"], -32602, "the dotted spelling is not an offered name: {refused}");
    assert_eq!(refused["error"]["message"], "This Work Items action is not available in this window.");
    let mapped = packaged_callback_named(&lines, "work_item_list").expect("the mapped callback");
    let admitted = packaged_reply_for(&lines, mapped).expect("the mapped reply");
    assert_ne!(admitted["result"]["isError"], true, "the mapped name the session was offered is admitted: {admitted}");
    assert_eq!(billing.began(), 1, "only the admitted read was billed");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "nothing was written");
}

#[test]
#[cfg(unix)]
fn a_packaged_dotted_work_item_callback_from_an_unoffered_session_is_refused() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    let record = ui::agent_chat::test_install_packaged_chat_pair(
        &mut usable.app, &usable.ctx,
        "work_item.list", &json!({}),
        "work_item_list", &json!({}),
    );
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    assert!(packaged_tool_names(&packaged_session_new(&chat_lines(&record), 0)).iter().all(|name| !name.starts_with("work_item_")),
        "a session opened signed out was offered no Work Items tools");
    let (billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    bind_window_goal_on_copy(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let before = usable.git.text(&["show-ref"]).unwrap();
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Read the list".into());
    let lines = drive_packaged_chat(&mut usable, &record, |lines, _| {
        let callbacks: Vec<&Value> = lines.iter().filter(|line| line["method"] == "_intcad/cad/tool").collect();
        callbacks.len() == 2 && callbacks.iter().all(|callback| packaged_reply_for(lines, callback).is_some())
    });
    for name in ["work_item.list", "work_item_list"] {
        let callback = packaged_callback_named(&lines, name).expect("the callback");
        let refused = packaged_reply_for(&lines, callback).expect("the reply");
        assert_eq!(refused["error"]["code"], -32602, "{name} is not an offered name: {refused}");
        assert_eq!(refused["error"]["message"], "This Work Items action is not available in this window.");
    }
    assert!(!ui::agent_chat::test_bridge_admission_pending(&usable.app), "nothing was captured");
    assert_eq!(billing.began(), 0, "nothing was billed");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "nothing was written");
}

#[test]
#[cfg(unix)]
fn a_handoff_from_a_tickets_off_session_starts_a_fresh_session() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    usable.app.preferences.part_tickets = false;
    let record = ui::agent_chat::test_install_packaged_chat(&mut usable.app, &usable.ctx);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(&lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    usable.app.preferences.part_tickets = true;
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    prepare_handoff_goal(&mut usable);
    ui::agent_chat::test_start_goal_handoff(&mut usable.app, &usable.ctx, "goal").unwrap();
    settle_ready_window(&mut usable);
    let lines = drive_packaged_chat(&mut usable, &record, |lines, _| packaged_callback_reply(lines).is_some());
    assert_eq!(packaged_results(&lines, "session/new").len(), 2, "the hand-off opened a fresh session");
    let s2 = packaged_session_id(&lines, 1);
    assert!(packaged_tool_names(&packaged_session_new(&lines, 1)).iter().any(|name| name == "work_item_list"));
    assert_eq!(packaged_prompt(&lines, 0)["params"]["sessionId"], s2, "the first turn goes on the fresh session");
}

#[test]
fn packaged_work_item_approval_titles_are_plain_in_english_and_chinese() {
    let mut usable = Goal::new();
    // A title is a string the agent writes: only the built-in Assistant's tools read plainly.
    ui::agent_chat::test_as_builtin_running(&mut usable.app);
    for (language, expected) in [("en", "Create this work item?"), ("zh", "创建这项工作事项？")] {
        usable.app.preferences.language = language.into();
        for title in ["intcad-app_work_item_create", "work_item.create"] {
            let shown = ui::agent_chat::test_permission_title(&mut usable.app, title);
            assert_eq!(shown, expected, "{language}: {title} is shown plainly");
        }
        // A read has no question of its own: it still says what it is in plain words.
        let generic = ui::agent_chat::test_permission_title(&mut usable.app, "intcad-app_work_item_list");
        assert_eq!(generic, if language == "en" { "Run this Work Items action?" } else { "是否执行这项工作事项操作？" });
        usable.app.agent_chat.items.clear();
    }
}

#[test]
#[cfg(unix)]
fn a_work_item_tool_progress_card_shows_the_plain_approval_title() {
    use ui::agent_chat::Item;
    for (language, expected) in [("en", "Create this work item?"), ("zh", "创建这项工作事项？")] {
        let mut usable = Goal::new();
        usable.app.preferences.ai_features = true;
        usable.app.preferences.language = language.into();
        let record = ui::agent_chat::test_install_packaged_chat_tool_card(&mut usable.app, &usable.ctx);
        ui::agent_chat::new_chat(&mut usable.app);
        drive_packaged_chat(&mut usable, &record, |lines, app| {
            !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
        });
        ui::agent_chat::send(&mut usable.app, &usable.ctx, "Create a ticket".into());
        drive_packaged_chat(&mut usable, &record, |_lines, app| {
            app.agent_chat.items.iter().any(|item| matches!(item, Item::Tool { .. }))
        });
        let state: Value = serde_json::from_str(&ui::agent_chat::web::state(&mut usable.app)).unwrap();
        let card = state["items"].as_array().and_then(|items| items.iter().find(|item| item["kind"] == "tool"))
            .unwrap_or_else(|| panic!("{language}: the tool progress card: {state}"));
        assert_eq!(card["title"], expected, "{language}: the card is not the agent's raw title: {card}");
        assert!(!card["title"].as_str().unwrap_or_default().contains("intcad-app_"), "{language}: {card}");
        assert!(!card["words"].as_str().unwrap_or_default().contains("intcad-app_"), "{language}: {card}");
    }
}

#[test]
fn the_packaged_bridge_refuses_early_in_the_windows_language() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut early = Goal::new();
    early.app.preferences.language = "zh".into();
    let (billing, scope) = SaveBridgeAccount::install_in(&mut early.app, &early.root, "alice");
    let document = early.app.session.document_stamp();
    let request = ui::agent_chat::test_packaged_cad_tool(
        &mut early.app, scope, document, "work_item_create", json!({"kind":"ticket","title":"Before the hand-off"}),
    );
    let refused = settle_bridge_tool(&mut early.app, &early.ctx, request, None);
    let structured = &refused["result"]["structuredContent"];
    assert_eq!(structured["errorDetails"]["code"], "WORK_NOT_AVAILABLE", "{refused}");
    assert_eq!(structured["error"], "此窗口无法执行这项工作事项操作。", "the bridge answers in the window's language");
    assert_eq!(billing.began(), 0);
}

#[cfg(unix)]
fn chat_lines(record: &std::path::Path) -> Vec<Value> {
    std::fs::read_to_string(record).unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

#[cfg(unix)]
fn prepare_handoff_goal(usable: &mut Goal) {
    let existing = bind_window_goal(usable);
    ui::work_items_session::end(&mut usable.app, &existing).unwrap();
}

#[cfg(unix)]
fn drive_packaged_chat(usable: &mut Goal, record: &std::path::Path, done: impl Fn(&[Value], &SolveApp) -> bool) -> Vec<Value> {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
        let lines = chat_lines(record);
        if done(&lines, &usable.app) {
            return lines;
        }
        assert!(Instant::now() < deadline, "the packaged chat did not reach the expected point: state {:?}, methods {:?}, results {:?}, found {}", usable.app.agent_chat.state(), lines.iter().filter_map(|line| line["method"].as_str()).collect::<Vec<_>>(), lines.iter().filter(|line| line.get("result").is_some()).map(|line| line["id"].clone()).collect::<Vec<_>>(), packaged_results(&lines, "session/new").len());
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[cfg(unix)]
fn packaged_results<'a>(lines: &'a [Value], method: &str) -> Vec<&'a Value> {
    let ids: Vec<Value> = lines.iter()
        .filter(|line| line["method"].as_str() == Some(method))
        .map(|line| line["id"].clone())
        .collect();
    lines.iter().filter(|line| line.get("result").is_some() && ids.contains(&line["id"])).collect()
}

#[cfg(unix)]
fn packaged_session_new(lines: &[Value], index: usize) -> Value {
    lines.iter().filter(|line| line["method"] == "session/new").nth(index).cloned().expect("a session/new request")
}

#[cfg(unix)]
fn packaged_session_id(lines: &[Value], index: usize) -> Value {
    let request = packaged_session_new(lines, index);
    lines.iter()
        .find(|line| line["id"] == request["id"] && line.get("result").is_some())
        .map(|line| line["result"]["sessionId"].clone())
        .expect("the session/new result")
}

#[cfg(unix)]
fn packaged_tool_names(session_new: &Value) -> Vec<String> {
    session_new["params"]["_meta"]["intcad"]["cadBridge"]["tools"].as_array().map(|tools| {
        tools.iter().filter_map(|tool| tool["name"].as_str().map(str::to_owned)).collect()
    }).unwrap_or_default()
}

#[cfg(unix)]
fn packaged_prompt(lines: &[Value], index: usize) -> Value {
    lines.iter().filter(|line| line["method"] == "session/prompt").nth(index).cloned().expect("a prompt")
}

#[cfg(unix)]
fn packaged_callback(lines: &[Value]) -> Option<Value> {
    lines.iter().find(|line| line["method"] == "_intcad/cad/tool").cloned()
}

#[cfg(unix)]
fn packaged_callback_reply(lines: &[Value]) -> Option<Value> {
    let callback = packaged_callback(lines)?;
    lines.iter().find(|line| line["id"] == callback["id"] && (line.get("result").is_some() || line.get("error").is_some())).cloned()
}

#[cfg(unix)]
fn packaged_callback_id(lines: &[Value], id: u64) -> Option<Value> {
    lines.iter().find(|line| line["method"] == "_intcad/cad/tool" && line["id"] == id).cloned()
}

#[cfg(unix)]
fn packaged_callback_named<'a>(lines: &'a [Value], name: &str) -> Option<&'a Value> {
    lines.iter().find(|line| line["method"] == "_intcad/cad/tool" && line["params"]["name"] == name)
}

#[cfg(unix)]
fn packaged_reply_for(lines: &[Value], callback: &Value) -> Option<Value> {
    lines.iter().find(|line| line["id"] == callback["id"] && (line.get("result").is_some() || line.get("error").is_some())).cloned()
}

#[test]
fn an_inherited_lane_does_not_accept_the_packaged_spelling() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut host = Goal::new();
    bind_window_goal_on_copy(&mut host);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut host.app, &host.root, "alice");
    settle_ready_window(&mut host);
    let before = host.git.text(&["show-ref"]).unwrap();
    let reply = ui::agent_chat::test_in_app_tool_request(&mut host.app, scope, true, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":"work_item_list","arguments":{}}
    })).recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(reply["error"]["code"], -32602, "the packaged spelling is not the inherited lane's tool: {reply}");
    assert!(reply["error"]["message"].as_str().unwrap_or_default().contains("unknown tool"), "{reply}");
    assert_eq!(billing.began(), 0, "the unknown name was not billed");
    assert_eq!(host.git.text(&["show-ref"]).unwrap(), before, "the unknown name wrote nothing");
}

#[test]
fn a_packaged_work_item_call_before_the_handoff_is_the_plain_refusal() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut early = Goal::new();
    let (billing, scope) = SaveBridgeAccount::install_in(&mut early.app, &early.root, "alice");
    let document = early.app.session.document_stamp();
    let before = early.git.text(&["show-ref"]).unwrap();
    let request = ui::agent_chat::test_packaged_cad_tool(
        &mut early.app, scope, document, "work_item_create", json!({"kind":"ticket","title":"Before the hand-off"}),
    );
    let refused = settle_bridge_tool(&mut early.app, &early.ctx, request, None);
    let structured = &refused["result"]["structuredContent"];
    assert_eq!(structured["errorDetails"]["code"], "WORK_NOT_AVAILABLE", "{refused}");
    assert_eq!(structured["error"], "This Work Items action is not available in this window.");
    assert_eq!(billing.began(), 0, "no goal is bound: nothing was billed");
    assert_eq!(early.git.text(&["show-ref"]).unwrap(), before, "the refused call wrote nothing");
}

#[test]
fn a_packaged_work_item_read_and_write_stay_on_the_goal_copy() {
    use intcad_project::work_items::WorkItems;
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    bind_window_goal_on_copy(&mut usable);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let destination = usable.git.resolve("refs/heads/main").unwrap();
    let before = usable.git.text(&["show-ref"]).unwrap();

    let document = usable.app.session.document_stamp();
    let listed = ui::agent_chat::test_packaged_cad_tool(&mut usable.app, scope.clone(), document.clone(), "work_item_list", json!({}));
    let listed = settle_bridge_tool(&mut usable.app, &usable.ctx, listed, None);
    assert_ne!(listed["result"]["isError"], true, "the mapped read is admitted in the same session: {listed}");
    assert!(listed["result"]["structuredContent"]["items"].is_array(), "{listed}");

    let created = ui::agent_chat::test_packaged_cad_tool(
        &mut usable.app, scope, document, "work_item_create", json!({"kind":"ticket","title":"From the packaged assistant"}),
    );
    let created = settle_bridge_tool(&mut usable.app, &usable.ctx, created, Some(true));
    assert_ne!(created["result"]["isError"], true, "the mapped write is admitted on the goal's copy: {created}");
    let ticket = created["result"]["structuredContent"]["item"]["id"].as_str().expect("a created ticket");
    assert!(WorkItems::open(&usable.root).unwrap().load(ticket).is_ok(), "the ticket is in the goal's project");
    assert_eq!(usable.git.resolve("refs/heads/main").unwrap(), destination, "the destination was not written");
    assert_ne!(usable.git.text(&["show-ref"]).unwrap(), before, "the goal's copy recorded the ticket");
    assert_eq!(billing.began(), 2, "the admitted read and write were each billed once");
}

/// The person looks around the Tickets panel while the Assistant's turn runs: one page message,
/// then the frames in which the window reads what it now shows.
fn navigate_tickets(usable: &mut Goal, kind: &str) {
    let context = usable.state()["workItemsContext"].clone();
    usable.send(json!({"type":kind,"context":context,"id":"goal"})).unwrap();
    usable.settle_read();
    settle_ready_window(usable);
}

/// One mapped Work Items read of the running turn, under the admission the turn pinned.
fn packaged_list(usable: &mut Goal, scope: &intcad_entitlement::AuthenticatedHostScope) -> Value {
    // Not while another test has armed the process-wide window-write hook for its own worker.
    let _hook = super::work_items_record_tests::hold_window_write_hook();
    let document = usable.app.session.document_stamp();
    let listed = ui::agent_chat::test_packaged_cad_tool(&mut usable.app, scope.clone(), document, "work_item_list", json!({}));
    super::work_items_record_tests::settle_bridge_tool(&mut usable.app, &usable.ctx, listed, None)
}

#[test]
fn viewing_the_goal_in_tickets_keeps_the_running_turns_work_items_tools() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal_on_copy(&mut usable);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let pinned = ui::tickets::pin_readiness_generation(&mut usable.app);
    assert_ne!(pinned, 0, "the turn starts on a ready window");
    let listed = packaged_list(&mut usable, &scope);
    assert_ne!(listed["result"]["isError"], true, "the turn reads before the person looks around: {listed}");

    // Leaving the goal's detail, then pressing "View progress" on it again, is the same loaded
    // page for the same person in the same project: the turn keeps the admission it pinned.
    for kind in ["ticket_work_items_close", "ticket_work_items_open"] {
        navigate_tickets(&mut usable, kind);
        assert_eq!(usable.state()["workItemsReady"], true, "{kind}: the window is still ready");
        assert_eq!(ui::tickets::test_readiness_generation(&usable.app), pinned,
            "{kind}: looking around the panel minted a new admission");
        let listed = packaged_list(&mut usable, &scope);
        assert_ne!(listed["result"]["isError"], true, "{kind}: the same turn's read is still admitted: {listed}");
        assert!(listed["result"]["structuredContent"]["items"].is_array(), "{kind}: {listed}");
    }
    assert_eq!(billing.began(), 3, "each admitted read was billed once");
}

#[test]
fn a_create_held_for_approval_is_recorded_once_after_the_person_views_the_goal() {
    use intcad_project::work_items::WorkItems;
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal_on_copy(&mut usable);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let before = usable.git.text(&["show-ref"]).unwrap();
    let document = usable.app.session.document_stamp();
    let request = ui::agent_chat::test_packaged_cad_tool(
        &mut usable.app, scope, document, "work_item_create", json!({"kind":"ticket","title":"Held while the person looked"}),
    );
    let deadline = Instant::now() + Duration::from_secs(15);
    let approval = loop {
        if let Some(id) = ui::agent_chat::test_pump_in_app_tools(&mut usable.app) {
            break id;
        }
        usable.app.logic(&usable.ctx);
        assert!(Instant::now() < deadline, "the create never asked for approval");
        std::thread::yield_now();
    };
    // "Create this work item?" waits. The person leaves the goal's detail and views it again.
    navigate_tickets(&mut usable, "ticket_work_items_close");
    navigate_tickets(&mut usable, "ticket_work_items_open");
    assert!(request.try_recv().is_err(), "the held create was answered before the person decided");
    ui::agent_chat::approve(&mut usable.app, approval, true);
    let deadline = Instant::now() + Duration::from_secs(15);
    let created = loop {
        usable.app.logic(&usable.ctx);
        if let Ok(reply) = request.try_recv() {
            break reply;
        }
        assert!(Instant::now() < deadline, "the approved create never answered");
        std::thread::yield_now();
    };
    assert_ne!(created["result"]["isError"], true, "the approval the person gave is honoured: {created}");
    let self_actor = usable.state()["workItemsSelfActor"]["agent"].clone();
    assert!(self_actor.is_string(), "the fixture names the Assistant: {}", usable.state()["workItemsSelfActor"]);
    assert_eq!(created["result"]["structuredContent"]["actor"], self_actor,
        "the Assistant's create result names the agent acting for the account: {created}");
    let ticket = created["result"]["structuredContent"]["item"]["id"].as_str().expect("a created ticket").to_owned();
    let new_refs: Vec<String> = usable.git.text(&["show-ref"]).unwrap().lines()
        .filter(|line| !before.lines().any(|old| old == *line)).map(str::to_owned).collect();
    assert_eq!(new_refs.len(), 1, "exactly one ticket was written: {new_refs:?}");
    assert!(new_refs[0].ends_with(&format!("refs/heads/task/{ticket}")), "{new_refs:?}");
    let recorded = WorkItems::open(&usable.root).unwrap().load(&ticket).unwrap().item.unwrap();
    assert_eq!(recorded.links.iter().map(|link| (link.rel.as_str(), link.id.as_str())).collect::<Vec<_>>(),
        [("parent", "goal")], "the ticket is under the bound goal");
    let tip = usable.git.resolve(&format!("refs/heads/task/{ticket}")).unwrap();
    let message = usable.git.text(&["show", "-s", "--format=%B", &tip]).unwrap();
    let actor = intcad_project::work_items::actor::actor_of_commit(&message).unwrap();
    assert_eq!(actor.agent.as_deref(), Some("fixture-agent"), "the ticket is recorded as the agent: {message}");
    assert_eq!(billing.began(), 1, "the one create was billed once");
}

#[test]
fn what_ends_a_turns_work_items_tools_still_ends_them_after_the_person_views_the_goal() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    for ended_by in ["reload", "reopen", "sign-out", "account", "project"] {
        let mut usable = Goal::new();
        bind_window_goal_on_copy(&mut usable);
        let (billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
        settle_ready_window(&mut usable);
        let pinned = ui::tickets::pin_readiness_generation(&mut usable.app);
        navigate_tickets(&mut usable, "ticket_work_items_close");
        navigate_tickets(&mut usable, "ticket_work_items_open");
        assert_eq!(ui::tickets::test_readiness_generation(&usable.app), pinned, "{ended_by}: viewing kept the admission");
        let document = usable.app.session.document_stamp();
        let _second;
        match ended_by {
            // The page reloads and reports ready again: a new page instance, a new admission.
            "reload" => {
                ui::tickets::test_reload_page(&mut usable.app);
                usable.app.logic(&usable.ctx);
                ui::tickets::goal_page_reset(&mut usable.app, true);
            }
            "reopen" => {
                ui::tickets::page_closed(&mut usable.app);
                usable.app.logic(&usable.ctx);
                ui::tickets::page_reopened(&mut usable.app);
                ui::tickets::goal_page_reset(&mut usable.app, true);
            }
            "sign-out" => {
                usable.app.account = ui::account::State::default();
                ui::tickets::test_account_changed(&mut usable.app);
            }
            "account" => {
                usable.app.account = ui::account::State::with_port(Box::new(Account::signed_in("bob")));
                ui::tickets::test_account_changed(&mut usable.app);
                ui::tickets::pass_host(&mut usable.app);
            }
            _ => _second = open_second_project(&mut usable.app),
        }
        // Let the window settle as far as it can: where it becomes ready again, it is under a
        // different admission than the one the turn pinned.
        usable.frame(vec![], false, |_| {});
        for _ in 0..200 {
            usable.app.logic(&usable.ctx);
            ui::tickets::poll_background(&mut usable.app, &usable.ctx);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_ne!(ui::tickets::test_readiness_generation(&usable.app), pinned,
            "{ended_by}: the turn's admission is still the live one");
        assert_eq!(ui::tickets::test_expected_readiness(&usable.app), pinned, "{ended_by}: the turn was re-pinned");
        let before = usable.git.text(&["show-ref"]).unwrap();
        let began = billing.began();
        for (name, arguments) in [
            ("work_item_list", json!({})),
            ("work_item_create", json!({"kind":"ticket","title":"After the window changed"})),
        ] {
            let request = ui::agent_chat::test_packaged_cad_tool(&mut usable.app, scope.clone(), document.clone(), name, arguments);
            let refused = super::work_items_record_tests::settle_bridge_tool(&mut usable.app, &usable.ctx, request, None);
            assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE",
                "{ended_by}: {name} is refused as it was before: {refused}");
        }
        assert_eq!(billing.began(), began, "{ended_by}: a refused call opened no billing operation");
        assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "{ended_by}: a refused call wrote nothing");
    }
}

/// The view-only Tickets messages that reach the window's shared dispatch, where a change
/// replaces the Work Items admission and a view does not. These are the ones a wrong
/// classification breaks, so each is sent here on the path its handler accepts.
const DISPATCHED_VIEWS: &[&str] = &[
    "ticket_work_items_open", "ticket_work_items_close",
    "ticket_work_items_history_targets", "ticket_work_items_history_read", "ticket_work_items_history_close",
    "ticket_work_items_compare_preview", "ticket_work_items_read_retry",
    // Its handler returns before the shared dispatch, like the sign-in entry's. It is sent here
    // all the same, because it shows and unfolds the Assistant, and that must not end the
    // running turn's Work Items tools either.
    "ticket_work_items_open_connections",
];

/// The other rows the window's table marks as views. Their handlers return before the shared
/// dispatch (or, for refresh, are exempt from it), so the classification does not decide
/// anything for them: on develop too they never replaced the admission. They are listed so a
/// view added to the table is either exercised above or named here on purpose; this test does
/// not send them.
const INERT_VIEWS: &[&str] = &[
    "ticket_work_items_refresh", "ticket_work_items_notice_dismiss", "ticket_work_items_sign_in",
    "ticket_work_items_review_open", "ticket_work_items_decision_close",
    "ticket_work_items_preview_open", "ticket_work_items_preview_close", "ticket_work_items_preview_orbit",
    "ticket_work_items_preview_pan", "ticket_work_items_preview_zoom", "ticket_work_items_preview_reset",
    "ticket_work_items_snapshot_open", "ticket_work_items_snapshot_model", "ticket_work_items_snapshot_camera",
    "ticket_work_items_snapshot_close", "ticket_work_items_result_open", "ticket_work_items_result_model",
    "ticket_work_items_result_close", "ticket_work_items_goal_history", "ticket_work_items_goal_close",
    "ticket_work_items_goal_acceptance_camera", "ticket_work_items_delivery_change_close",
];

/// Bring the page to the state in which `kind` is a thing the person can do, before the turn
/// starts, and return the message the page then sends for it.
fn dispatched_view_message(usable: &mut Goal, kind: &str) -> Value {
    let context = usable.state()["workItemsContext"].clone();
    let main = usable.git.resolve("refs/heads/main").unwrap();
    let wait = |usable: &mut Goal, what: &str, ready: &dyn Fn(&Value) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            usable.web.logic(&mut usable.app, &usable.ctx);
            ui::tickets::poll_background(&mut usable.app, &usable.ctx);
            let state = usable.state();
            if ready(&state) { return state; }
            assert!(Instant::now() < deadline, "{kind}: {what} never happened: {}", state["workItems"]);
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    let mut message = match kind {
        "ticket_work_items_open" => json!({"id":"goal"}),
        "ticket_work_items_close" => json!({}),
        "ticket_work_items_history_targets" => json!({"item":"goal"}),
        "ticket_work_items_history_read" | "ticket_work_items_history_close" => {
            // The branch choices are loaded first, as the page does before it reads one.
            usable.send(json!({"type":"ticket_work_items_history_targets","context":context,"item":"goal"})).unwrap();
            wait(usable, "the branch choices", &|state| state["workItems"]["detail"]["historyTargets"]["status"] == "ready");
            json!({"item":"goal","target":"refs/heads/main","tip":main})
        }
        "ticket_work_items_compare_preview" | "ticket_work_items_read_retry" => {
            // Both act on an open comparison: the person opened the delivery review first.
            open_goal_page(usable);
            let context = usable.state()["workItemsContext"].clone();
            usable.send(json!({"type":"ticket_work_items_delivery_open","context":context,"target":"refs/heads/main","targetTip":main})).unwrap();
            let state = wait(usable, "the comparison", &|state| state["workItems"]["comparison"]["id"].is_string());
            json!({"comparison":state["workItems"]["comparison"]["id"],"path":"Box.sc","stage":2})
        }
        // The no-model notice's button: it needs no page state of its own.
        "ticket_work_items_open_connections" => json!({}),
        other => panic!("no page state is prepared for the view {other}"),
    };
    message["type"] = kind.into();
    message["context"] = usable.state()["workItemsContext"].clone();
    message
}

/// Send one page message and run the frames in which the window reads what it now shows.
fn settle_panel_message(usable: &mut Goal, message: Value) -> Result<(), String> {
    let sent = usable.send(message);
    usable.settle_read();
    for _ in 0..40 {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
        std::thread::sleep(Duration::from_millis(2));
    }
    settle_ready_window(usable);
    sent
}

#[test]
fn every_view_only_tickets_message_keeps_the_running_turns_work_items_tools() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let classified: std::collections::BTreeSet<String> = ui::tickets::test_work_items_messages().into_iter()
        .filter(|(_, view, _)| *view).map(|(name, _, _)| name.to_owned()).collect();
    let mut wrong = Vec::new();
    // The window's table and these two lists name the same views: a view added to one without
    // the other, or a view the window still treats as a change, fails here.
    let listed: std::collections::BTreeSet<String> = DISPATCHED_VIEWS.iter().chain(INERT_VIEWS).map(|kind| (*kind).to_owned()).collect();
    assert_eq!(listed.len(), DISPATCHED_VIEWS.len() + INERT_VIEWS.len(), "a view is listed twice");
    for kind in listed.symmetric_difference(&classified) {
        wrong.push(format!("{kind}: {}", if classified.contains(kind) { "a view this test does not account for" } else { "not classified as a view" }));
    }
    for kind in DISPATCHED_VIEWS {
        let mut usable = Goal::new();
        bind_window_goal_on_copy(&mut usable);
        let (_billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
        settle_ready_window(&mut usable);
        let message = dispatched_view_message(&mut usable, kind);
        settle_ready_window(&mut usable);
        let pinned = ui::tickets::pin_readiness_generation(&mut usable.app);
        assert_ne!(pinned, 0, "{kind}: the turn starts on a ready window");
        // The handler must take the message: a refusal for a missing prerequisite would prove
        // nothing about what the accepted message does. The one exception is the comparison
        // preview: this fixture's open comparison has no conflicting design to draw, so its
        // handler answers exactly that, after the shared dispatch has already run for it.
        let expected = if *kind == "ticket_work_items_compare_preview" {
            Err("this comparison has no file at the selected stage".to_owned())
        } else {
            Ok(())
        };
        let answered = settle_panel_message(&mut usable, message.clone());
        if answered != expected {
            wrong.push(format!("{kind}: the window answered {answered:?} to {message}, not {expected:?}"));
            continue;
        }
        if usable.state()["workItemsReady"] != true {
            wrong.push(format!("{kind}: the window is no longer ready"));
            continue;
        }
        let live = ui::tickets::test_readiness_generation(&usable.app);
        if live != pinned {
            wrong.push(format!("{kind}: minted admission {live}, the turn pinned {pinned}"));
            continue;
        }
        let listed = packaged_list(&mut usable, &scope);
        if listed["result"]["isError"] == true || !listed["result"]["structuredContent"]["items"].is_array() {
            wrong.push(format!("{kind}: the same turn's read was refused: {listed}"));
        }
    }
    assert!(wrong.is_empty(), "{} problem(s) with the view-only Tickets messages:\n  {}", wrong.len(), wrong.join("\n  "));
}

#[test]
fn a_tickets_message_that_changes_something_still_ends_the_turns_work_items_tools() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    // Opening a request shows Tickets through the page's reactivation, which replaces the
    // admission itself: it is not a view. (Its own tests cover what it does to a turn.)
    assert!(!ui::tickets::test_work_items_message_is_view("ticket_work_items_request_open"));
    for kind in [
        "ticket_work_items_comment", "ticket_work_items_compare", "ticket_work_items_delivery_open",
        "ticket_work_items_compare_cancel", "ticket_work_items_setup",
    ] {
        assert!(!ui::tickets::test_work_items_message_is_view(kind), "{kind} is a change");
        let mut usable = Goal::new();
        bind_window_goal_on_copy(&mut usable);
        let (billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
        settle_ready_window(&mut usable);
        let pinned = ui::tickets::pin_readiness_generation(&mut usable.app);
        let state = usable.state();
        let main = usable.git.resolve("refs/heads/main").unwrap();
        let message = json!({"type":kind, "context":state["workItemsContext"],
            "page":state["workItemsGoalPage"], "id":"goal", "tip":usable.tip, "request":"change-1",
            "text":"From the person", "source":"refs/heads/main", "target":"refs/heads/main", "targetTip":main,
            "comparison":"none"});
        let _ = settle_panel_message(&mut usable, message);
        assert_ne!(ui::tickets::test_readiness_generation(&usable.app), pinned,
            "{kind}: the admission the turn pinned is still the live one");
        assert_eq!(ui::tickets::test_expected_readiness(&usable.app), pinned, "{kind}: the turn was re-pinned");
        let before = usable.git.text(&["show-ref"]).unwrap();
        let began = billing.began();
        let document = usable.app.session.document_stamp();
        for (name, arguments) in [
            ("work_item_list", json!({})),
            ("work_item_create", json!({"kind":"ticket","title":"After the person's change"})),
        ] {
            let request = ui::agent_chat::test_packaged_cad_tool(&mut usable.app, scope.clone(), document.clone(), name, arguments);
            let refused = super::work_items_record_tests::settle_bridge_tool(&mut usable.app, &usable.ctx, request, None);
            assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE",
                "{kind}: {name} is refused as it was before: {refused}");
        }
        assert_eq!(billing.began(), began, "{kind}: a refused call opened no billing operation");
        assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "{kind}: a refused call wrote nothing");
    }
}

/// Every `ticket_work_items_<name>` a source text spells out in full (a trailing `_` is a prefix).
fn work_items_message_names(text: &str, names: &mut std::collections::BTreeSet<String>) {
    const PREFIX: &str = "ticket_work_items_";
    let mut rest = text;
    while let Some(at) = rest.find(PREFIX) {
        let tail = &rest[at + PREFIX.len()..];
        let length = tail.find(|c: char| !(c.is_ascii_lowercase() || c == '_')).unwrap_or(tail.len());
        if length > 0 && !tail[..length].ends_with('_') {
            names.insert(format!("{PREFIX}{}", &tail[..length]));
        }
        rest = &tail[length..];
    }
}

fn source_texts(directory: &std::path::Path, texts: &mut Vec<String>) {
    for entry in std::fs::read_dir(directory).unwrap_or_else(|error| panic!("{}: {error}", directory.display())) {
        let path = entry.unwrap().path();
        if path.is_dir() {
            source_texts(&path, texts);
        } else if path.extension().is_some_and(|extension| extension == "rs" || extension == "ts" || extension == "tsx") {
            texts.push(std::fs::read_to_string(&path).unwrap());
        }
    }
}

#[test]
fn every_tickets_panel_message_is_classified() {
    let desktop = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // What the page can post, and what the window receives.
    let mut texts = vec![std::fs::read_to_string(desktop.join("crates/ui-egui/src/tickets.rs")).unwrap()];
    source_texts(&desktop.join("crates/ui-egui/src/tickets"), &mut texts);
    source_texts(&desktop.join("packages/assistant-web/src"), &mut texts);
    let mut named = std::collections::BTreeSet::new();
    for text in &texts {
        work_items_message_names(text, &mut named);
    }
    assert!(named.len() >= 76, "the sources were not read: {named:?}");
    let table = ui::tickets::test_work_items_messages();
    let classified: std::collections::BTreeSet<String> = table.iter().map(|(name, _, _)| (*name).to_owned()).collect();
    assert_eq!(classified.len(), table.len(), "a message is classified twice");
    let unclassified: Vec<&String> = named.difference(&classified).collect();
    assert!(unclassified.is_empty(),
        "classify these Tickets messages as a view or a change in `WORK_ITEMS_MESSAGES`: {unclassified:?}");
    let gone: Vec<&String> = classified.difference(&named).collect();
    assert!(gone.is_empty(), "classified messages no source names any more: {gone:?}");
    for (name, view, read) in &table {
        // A message the request boundary treats as a write can never be a view.
        assert!(read.is_some(), "{name} is classified but the page's request boundary does not know it");
        assert!(!*view || *read == Some(true), "{name} is classified as a view but is not a read at the request boundary");
    }
    // Anything the table does not name is a change.
    for unknown in ["ticket_work_items_added_later", "ticket_work_items_", "ticket_open", ""] {
        assert!(!ui::tickets::test_work_items_message_is_view(unknown), "{unknown:?} was treated as a view");
    }
}

/// A running bound turn on a ready window, with what the Tickets page shows the person:
/// `detail` (the goal's detail), `history` (its recorded closures) or `review` (a goal review
/// the person could confirm).
fn bound_turn_showing(shows: &str) -> (Goal, super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount,
    intcad_entitlement::AuthenticatedHostScope, u64)
{
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal_on_copy(&mut usable);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    if shows != "detail" {
        // The page shows the goal as it is now recorded, then the person asks for the reply.
        open_goal_page(&mut usable);
        let request = usable.request(shows, "shown-1");
        usable.post(request);
        usable.settle();
        let expected = if shows == "review" { "ready" } else { "history" };
        assert_eq!(usable.state()["workItemsGoal"]["status"], expected, "{shows}: {}", usable.state()["workItemsGoal"]);
        settle_ready_window(&mut usable);
    }
    let pinned = ui::tickets::pin_readiness_generation(&mut usable.app);
    assert_ne!(pinned, 0, "{shows}: the turn starts on a ready window");
    (usable, billing, scope, pinned)
}

/// Frames of the window, with the Tickets page covered by a blocking surface (a dialog) or not.
fn window_frames(usable: &mut Goal, covered: bool) {
    for _ in 0..4 {
        if covered {
            ui::ui_kit::note_surface_for_test(&usable.ctx, egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(10.0, 10.0)), true);
        }
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
    }
    assert_eq!(usable.web.shown, !covered, "the Tickets page is {}", if covered { "still placed" } else { "not placed" });
}

/// Press a right-rail item with the pointer, as the person does.
fn press_rail_item(usable: &mut Goal, item: &str) {
    usable.frame(vec![], false, |_| {});
    let pos = ui::scenario::handle_at(&format!("rail:item:{item}")).expect("a laid-out rail button");
    let pointer = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    usable.frame(vec![egui::Event::PointerMoved(pos), pointer(true)], false, |_| {});
    usable.frame(vec![pointer(false)], false, |_| {});
    for _ in 0..3 {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
    }
}

/// The running turn still has the admission it pinned, and its read is admitted.
fn assert_turn_keeps_its_tools(usable: &mut Goal, scope: &intcad_entitlement::AuthenticatedHostScope, pinned: u64, when: &str) {
    settle_ready_window(usable);
    assert_eq!(usable.state()["workItemsReady"], true, "{when}: the window is still ready");
    assert_eq!(ui::tickets::test_readiness_generation(&usable.app), pinned, "{when}: a new admission was minted");
    let listed = packaged_list(usable, scope);
    assert_ne!(listed["result"]["isError"], true, "{when}: the same turn's read is still admitted: {listed}");
    assert!(listed["result"]["structuredContent"]["items"].is_array(), "{when}: {listed}");
}

#[test]
fn hiding_and_showing_tickets_keeps_the_running_turns_work_items_tools() {
    use intcad_project::work_items::WorkItems;
    for shows in ["detail", "history", "review"] {
        let (mut usable, billing, scope, pinned) = bound_turn_showing(shows);
        let page = usable.state()["workItemsGoalPage"].clone();
        let before = usable.git.text(&["show-ref"]).unwrap();
        // Something covers the Tickets page (a dialog): the page is loaded, only not placed.
        window_frames(&mut usable, true);
        if shows != "detail" {
            // What the person was shown is withdrawn, as it always was when the page is hidden.
            assert!(usable.state()["workItemsGoal"].is_null(), "{shows}: the hidden page kept its reply: {}", usable.state()["workItemsGoal"]);
            assert_ne!(usable.state()["workItemsGoalPage"], page, "{shows}: the hidden page kept its review generation");
        }
        assert_turn_keeps_its_tools(&mut usable, &scope, pinned, &format!("{shows}, covered"));
        // The page comes back as it was: no reload, the same page instance.
        window_frames(&mut usable, false);
        assert_turn_keeps_its_tools(&mut usable, &scope, pinned, &format!("{shows}, shown again"));

        // A create of the turn now waits for the person's approval.
        let hook = super::work_items_record_tests::hold_window_write_hook();
        let document = usable.app.session.document_stamp();
        let request = ui::agent_chat::test_packaged_cad_tool(
            &mut usable.app, scope.clone(), document, "work_item_create", json!({"kind":"ticket","title":"Held while Tickets was hidden"}),
        );
        let deadline = Instant::now() + Duration::from_secs(15);
        let approval = loop {
            if let Some(id) = ui::agent_chat::test_pump_in_app_tools(&mut usable.app) {
                break id;
            }
            usable.app.logic(&usable.ctx);
            assert!(Instant::now() < deadline, "{shows}: the create never asked for approval");
            std::thread::yield_now();
        };
        // While it waits the page is covered and shown again, and then the person switches the
        // rail to Files: Tickets stays loaded behind another panel.
        window_frames(&mut usable, true);
        window_frames(&mut usable, false);
        press_rail_item(&mut usable, "files");
        assert_eq!(usable.app.preferences.right_rail_open, "files", "{shows}: the rail button switched panels");
        assert!(!usable.web.shown, "{shows}: Tickets is hidden behind Files");
        settle_ready_window(&mut usable);
        assert_eq!(ui::tickets::test_readiness_generation(&usable.app), pinned, "{shows}: switching the rail minted a new admission");
        assert!(request.try_recv().is_err(), "{shows}: the held create was answered before the person decided");
        ui::agent_chat::approve(&mut usable.app, approval, true);
        let deadline = Instant::now() + Duration::from_secs(15);
        let created = loop {
            usable.app.logic(&usable.ctx);
            if let Ok(reply) = request.try_recv() {
                break reply;
            }
            assert!(Instant::now() < deadline, "{shows}: the approved create never answered");
            std::thread::yield_now();
        };
        drop(hook);
        assert_ne!(created["result"]["isError"], true, "{shows}: the approval the person gave is honoured: {created}");
        let ticket = created["result"]["structuredContent"]["item"]["id"].as_str().expect("a created ticket").to_owned();
        let new_refs: Vec<String> = usable.git.text(&["show-ref"]).unwrap().lines()
            .filter(|line| !before.lines().any(|old| old == *line)).map(str::to_owned).collect();
        assert_eq!(new_refs.len(), 1, "{shows}: exactly one ticket was written: {new_refs:?}");
        assert!(new_refs[0].ends_with(&format!("refs/heads/task/{ticket}")), "{shows}: {new_refs:?}");
        let recorded = WorkItems::open(&usable.root).unwrap().load(&ticket).unwrap().item.unwrap();
        assert_eq!(recorded.links.iter().map(|link| (link.rel.as_str(), link.id.as_str())).collect::<Vec<_>>(),
            [("parent", "goal")], "{shows}: the ticket is under the bound goal");
        let tip = usable.git.resolve(&format!("refs/heads/task/{ticket}")).unwrap();
        let message = usable.git.text(&["show", "-s", "--format=%B", &tip]).unwrap();
        let actor = intcad_project::work_items::actor::actor_of_commit(&message).unwrap();
        assert_eq!(actor.agent.as_deref(), Some("fixture-agent"), "{shows}: the ticket is recorded as the agent: {message}");
        // Tickets is still behind Files, and the turn still reads.
        assert_turn_keeps_its_tools(&mut usable, &scope, pinned, &format!("{shows}, behind Files"));
        assert_eq!(billing.began(), 4, "{shows}: three reads and the one create were each billed once");
    }
}

#[test]
fn a_review_the_person_was_shown_does_not_survive_hiding_tickets() {
    for hidden_by in ["cover", "files"] {
        // The person's own review of a goal they can close, on the destination checkout.
        let mut usable = Goal::new();
        let request = usable.request("review", "shown-1");
        usable.post(request);
        usable.settle();
        let page = usable.state()["workItemsGoalPage"].clone();
        let review = usable.state()["workItemsGoal"]["review"].clone();
        assert_eq!(review["canConfirm"], true, "{hidden_by}: {review}");
        let mut confirm = usable.request("confirm", "confirm-after-hiding");
        confirm["review"] = review["id"].clone();
        confirm["tree"] = review["tree"].clone();
        let goal_tip = usable.git.resolve(GOAL_REF).unwrap();
        if hidden_by == "cover" {
            window_frames(&mut usable, true);
            window_frames(&mut usable, false);
        } else {
            press_rail_item(&mut usable, "files");
        }
        let state = usable.state();
        assert!(state["workItemsGoal"].is_null(), "{hidden_by}: the review is withdrawn: {}", state["workItemsGoal"]);
        assert_ne!(state["workItemsGoalPage"], page, "{hidden_by}: the page's review generation turned over");
        // The confirmation the person could have pressed names the review that was shown.
        usable.post(confirm);
        let deadline = Instant::now() + Duration::from_millis(600);
        while Instant::now() < deadline {
            usable.web.logic(&mut usable.app, &usable.ctx);
            usable.web.finish_goal_frame(&mut usable.app, &usable.ctx);
            ui::tickets::poll_background(&mut usable.app, &usable.ctx);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(usable.state()["workItemsGoalBusy"], false, "{hidden_by}: the stale confirmation started a worker");
        assert!(usable.state()["workItemsGoal"].is_null(), "{hidden_by}: the stale confirmation was taken up");
        assert_eq!(usable.git.resolve(GOAL_REF).unwrap(), goal_tip, "{hidden_by}: the stale confirmation recorded a closure");
    }
}

#[test]
fn what_ends_a_turns_work_items_tools_still_ends_them_after_tickets_was_hidden() {
    for ended_by in ["reload", "collapse", "back from files", "sign-out", "account", "project"] {
        let (mut usable, billing, scope, pinned) = bound_turn_showing("history");
        window_frames(&mut usable, true);
        window_frames(&mut usable, false);
        settle_ready_window(&mut usable);
        assert_eq!(ui::tickets::test_readiness_generation(&usable.app), pinned, "{ended_by}: hiding kept the admission");
        let document = usable.app.session.document_stamp();
        let _second;
        match ended_by {
            "reload" => {
                ui::tickets::test_reload_page(&mut usable.app);
                usable.app.logic(&usable.ctx);
                ui::tickets::goal_page_reset(&mut usable.app, true);
            }
            // Pressing the open Tickets item closes the panel: an explicit close.
            "collapse" => {
                press_rail_item(&mut usable, "tickets");
                assert!(usable.app.preferences.right_rail_open.is_empty(), "the rail button closed the panel");
            }
            // Pressing Tickets from another panel reactivates the page: the host reloads it.
            "back from files" => {
                press_rail_item(&mut usable, "files");
                press_rail_item(&mut usable, "tickets");
                assert_eq!(usable.app.preferences.right_rail_open, "tickets");
                usable.report_page_ready();
            }
            "sign-out" => {
                usable.app.account = ui::account::State::default();
                ui::tickets::test_account_changed(&mut usable.app);
            }
            "account" => {
                usable.app.account = ui::account::State::with_port(Box::new(Account::signed_in("bob")));
                ui::tickets::test_account_changed(&mut usable.app);
                ui::tickets::pass_host(&mut usable.app);
            }
            _ => _second = open_second_project(&mut usable.app),
        }
        usable.frame(vec![], false, |_| {});
        for _ in 0..200 {
            usable.app.logic(&usable.ctx);
            ui::tickets::poll_background(&mut usable.app, &usable.ctx);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_ne!(ui::tickets::test_readiness_generation(&usable.app), pinned,
            "{ended_by}: the turn's admission is still the live one");
        assert_eq!(ui::tickets::test_expected_readiness(&usable.app), pinned, "{ended_by}: the turn was re-pinned");
        let before = usable.git.text(&["show-ref"]).unwrap();
        let began = billing.began();
        for (name, arguments) in [
            ("work_item_list", json!({})),
            ("work_item_create", json!({"kind":"ticket","title":"After the window changed"})),
        ] {
            let request = ui::agent_chat::test_packaged_cad_tool(&mut usable.app, scope.clone(), document.clone(), name, arguments);
            let refused = super::work_items_record_tests::settle_bridge_tool(&mut usable.app, &usable.ctx, request, None);
            assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE",
                "{ended_by}: {name} is refused as it was before: {refused}");
        }
        assert_eq!(billing.began(), began, "{ended_by}: a refused call opened no billing operation");
        assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "{ended_by}: a refused call wrote nothing");
    }
}

/// A running bound turn on a ready window whose goal has an open decision for the person.
struct DecisionTurn {
    usable: Goal,
    scope: intcad_entitlement::AuthenticatedHostScope,
    pinned: u64,
    goal: String,
    decision: String,
    seen: String,
}

fn bound_turn_with_a_decision() -> DecisionTurn {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::bare();
    // The Assistant's binding names its agent label, pinned when the fixture binds the goal.
    ui::tickets::set_host_agent(&mut usable.app, Some("fixture-agent"));
    let (goal, decision, seen) = decision_review_fixture(&mut usable);
    let (_billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    ui::tickets::goal_page_reset(&mut usable.app, true);
    settle_ready_window(&mut usable);
    usable.inbox(|inbox| inbox["requests"].as_array().unwrap().iter().any(|row| row["item"] == decision));
    usable.app.logic(&usable.ctx);
    let pinned = ui::tickets::pin_readiness_generation(&mut usable.app);
    assert_ne!(pinned, 0, "the turn starts on a ready window: {}", usable.state()["workItemsInbox"]);
    DecisionTurn { usable, scope, pinned, goal, decision, seen }
}

/// The message a request card sends to open its request: from the Tickets inbox, or from the
/// chat's own card (which names the Assistant page it was drawn on).
fn request_open_message(turn: &mut DecisionTurn, from_chat: bool) -> Value {
    let decision = turn.decision.clone();
    let inbox = turn.usable.inbox(|inbox| inbox["requests"].as_array().unwrap().iter().any(|row| row["item"] == decision));
    let mut message = json!({"type":"ticket_work_items_request_open","generation":inbox["generation"],
        "goal":turn.goal,"item":turn.decision,"seen":turn.seen});
    if from_chat {
        let chat: Value = serde_json::from_str(&ui::agent_chat::web::state(&mut turn.usable.app)).unwrap();
        message["activation"] = chat["ticketActivation"].clone();
    } else {
        message["context"] = turn.usable.state()["workItemsContext"].clone();
    }
    message
}

fn send_request_open(turn: &mut DecisionTurn, from_chat: bool) {
    let message = request_open_message(turn, from_chat);
    if from_chat {
        ui::agent_chat::web::act(&mut turn.usable.app, &turn.usable.ctx, &message.to_string()).unwrap();
    } else {
        turn.usable.send(message).unwrap();
    }
    assert!(turn.usable.state()["workItemsDecision"].is_object(), "the decision is shown for review");
}

#[test]
fn opening_a_request_while_tickets_is_shown_keeps_the_running_turns_work_items_tools() {
    for from_chat in [false, true] {
        let when = if from_chat { "from the chat card" } else { "from the Tickets inbox" };
        let mut turn = bound_turn_with_a_decision();
        let (scope, pinned) = (turn.scope.clone(), turn.pinned);
        let page = ui::tickets::test_page_generation(&turn.usable.app);
        send_request_open(&mut turn, from_chat);
        // Tickets was already the shown, loaded page: selecting a request in it is not a reload.
        assert!(!ui::tickets::take_page_reload(&mut turn.usable.app), "{when}: the shown page was asked to reload");
        assert_eq!(ui::tickets::test_page_generation(&turn.usable.app), page, "{when}: a new page generation was started");
        assert_eq!(turn.usable.app.preferences.right_rail_open, "tickets", "{when}");
        assert_turn_keeps_its_tools(&mut turn.usable, &scope, pinned, when);
    }
}

/// INT-1640. The bound Assistant is told about "None of these" once, in a sentence that says
/// which Decision, that nothing is excused, and the person's reason.
#[test]
fn none_of_these_made_while_a_turn_runs_queues_one_continuation_that_says_so() {
    let mut turn = bound_turn_with_a_decision();
    ready_assistant_offering(&mut turn.usable, Some(true));
    let (goal, decision, seen) = (turn.goal.clone(), turn.decision.clone(), turn.seen.clone());
    let review = open_decision_review(&mut turn.usable, &goal, &decision, &seen);
    let context = turn.usable.state()["workItemsContext"].clone();
    turn.usable.send(json!({"type":"ticket_work_items_decision_choose","context":context,"review":review["id"],
        "none":true,"reason":"Keep the bracket light.\nThe wide feet add mass."})).unwrap();
    let saved = turn.usable.inbox(|inbox| inbox["lastResponse"]["item"] == decision && inbox["lastResponse"]["error"].is_null());
    assert_eq!(saved["lastResponse"]["operation"], "decline", "{saved}");
    let recorded = intcad_project::work_items::WorkItems::open(&turn.usable.root).unwrap().load(&decision).unwrap().item.unwrap();
    let choice = intcad_project::work_items::kinds::decision(&format::item_bytes(&recorded).unwrap()).unwrap().choice.expect("the answer is recorded");
    assert_eq!((choice.alternative, choice.waiver), (None, None), "no option was taken and nothing is excused");
    assert_eq!(choice.reason, "Keep the bracket light.\nThe wide feet add mass.", "the record keeps the reason as written");
    assert_eq!(ui::agent_chat::test_handoff_pending(&turn.usable.app), Some(true), "a continuation is queued");
    let told = "The person took none of the options in “Choose the shape”, so nothing is excused and that Decision is closed. Do not open it again. Look at what the goal still needs: change the work to meet it, or ask the person what they want instead. Their reason: Keep the bracket light. The wide feet add mass.";
    assert_eq!(ui::agent_chat::test_handoff_text(&turn.usable.app).as_deref(), Some(told));
    assert!(!turn.usable.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })),
        "no new turn started while this one runs");
    // A retried continuation says the same thing again, once.
    let context = turn.usable.state()["workItemsContext"].clone();
    turn.usable.send(json!({"type":"ticket_work_items_continue_goal","context":context,"goal":goal})).unwrap();
    assert_eq!(ui::agent_chat::test_handoff_text(&turn.usable.app).as_deref(), Some(told), "the answer is told once");
}

/// INT-1640. A "None of these" that could not be recorded says so on the Decision page, as a
/// choice that could not be recorded does, and records nothing.
#[test]
fn none_of_these_that_cannot_be_recorded_says_so_on_the_page() {
    use intcad_project::work_items::WorkItems;
    let mut fixture = Goal::bare();
    let (goal, decision, seen) = decision_review_fixture(&mut fixture);
    let review = open_decision_review(&mut fixture, &goal, &decision, &seen);
    let context = fixture.state()["workItemsContext"].clone();
    // The reviewed destination moves after the page was shown, so what the person saw is stale.
    fixture.git.text(&["commit", "--allow-empty", "-qm", "Move the reviewed destination"]).unwrap();
    let answer = json!({"type":"ticket_work_items_decision_choose","context":context,"review":review["id"],
        "none":true,"reason":"None of them."});
    if fixture.send(answer).is_ok() {
        let result = fixture.inbox(|inbox| inbox["lastResponse"]["item"] == decision);
        assert_eq!(result["lastResponse"]["operation"], "decline", "{result}");
        assert_eq!(result["lastResponse"]["error"], "changed", "{result}");
        let page = fixture.state()["workItemsDecision"].clone();
        assert!(page["error"].is_string(), "the page says the answer was not recorded: {page}");
        assert_eq!(page["choosing"], false, "the page can be answered again: {page}");
    }
    assert_eq!(WorkItems::open(&fixture.root).unwrap().load(&decision).unwrap().tip, seen, "nothing was recorded");
    assert_eq!(ui::agent_chat::test_handoff_pending(&fixture.app), None, "nothing was told to the Assistant");
}

/// INT-1640. An answer recorded while no Assistant conversation is open for the goal starts
/// nothing by itself. The goal's next hand-off tells the Assistant, and only that one does.
#[test]
fn an_answer_recorded_without_a_conversation_is_kept_until_a_handoff_tells_it() {
    let mut fixture = Goal::bare();
    let (goal, decision, seen) = decision_review_fixture(&mut fixture);
    assert!(ui::work_items_session::test_end_active_binding(&mut fixture.app), "no conversation holds the goal");
    let review = open_decision_review(&mut fixture, &goal, &decision, &seen);
    let context = fixture.state()["workItemsContext"].clone();
    fixture.send(json!({"type":"ticket_work_items_decision_choose","context":context,"review":review["id"],
        "none":true,"reason":""})).unwrap();
    let saved = fixture.inbox(|inbox| inbox["lastResponse"]["item"] == decision && inbox["lastResponse"]["error"].is_null());
    assert_eq!(saved["lastResponse"]["operation"], "decline", "{saved}");
    assert_eq!(ui::agent_chat::test_handoff_pending(&fixture.app), None, "nothing continues by itself");
    assert!(!fixture.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })),
        "no turn started");
    fixture.app.preferences.ai_features = true;
    ready_assistant(&mut fixture);
    ui::agent_chat::test_start_goal_handoff(&mut fixture.app, &fixture.ctx, &goal).unwrap();
    let first = ui::agent_chat::test_handoff_text(&fixture.app).expect("the hand-off waits for its first turn");
    let told = "The person took none of the options in “Choose the shape”, so nothing is excused and that Decision is closed. Do not open it again. Look at what the goal still needs: change the work to meet it, or ask the person what they want instead.";
    let lines: Vec<&str> = first.split('\n').collect();
    assert!(lines[0].starts_with("The goal and your requirements are saved."), "the hand-off starts as it always does: {first}");
    assert_eq!(lines.last().copied(), Some(told), "the hand-off tells the Assistant the person's answer: {first}");
    assert_eq!(lines.iter().filter(|line| **line == told).count(), 1, "{first}");
    // That hand-off ends before its first turn is sent: nothing was told, so the answer stays
    // kept and the next hand-off of the same goal tells it, once.
    ui::agent_chat::test_expire_handoff(&mut fixture.app);
    ui::agent_chat::test_poll_goal_handoff(&mut fixture.app, &fixture.ctx);
    assert_eq!(ui::agent_chat::test_handoff_pending(&fixture.app), None, "the first hand-off ended");
    let _ = ui::work_items_session::test_end_active_binding(&mut fixture.app);
    ui::agent_chat::test_start_goal_handoff(&mut fixture.app, &fixture.ctx, &goal).unwrap();
    let second = ui::agent_chat::test_handoff_text(&fixture.app).expect("the second hand-off waits");
    assert_eq!(second.split('\n').filter(|line| *line == told).count(), 1,
        "an answer an unsent hand-off carried is kept for the next one: {second}");
}

/// INT-1640. A kept answer belongs to its project. Another project in the same window with a goal
/// of the same id (a copy of the repository elsewhere) neither sees nor takes it; back in its own
/// project, the answer is still kept.
#[test]
fn a_kept_answer_stays_with_its_own_project() {
    let mut fixture = Goal::new();
    fixture.inbox(|inbox| inbox["goals"].as_array().is_some_and(|goals| goals.iter().any(|row| row["goal"] == "goal")));
    let told = "While no conversation was open for this goal, the person chose Wide feet.";
    ui::tickets::work_items_inbox::test_keep_unannounced_answer(&mut fixture.app, "goal", told);
    assert_eq!(ui::tickets::work_items_inbox::unannounced_answers(&fixture.app, "goal"), Some(told));
    let (root_b, _, _owner_b) = open_second_project(&mut fixture.app);
    let b = Git::open(&root_b).unwrap();
    let head = b.resolve("HEAD").unwrap();
    let item = Item::new("goal".into(), "goal", "The other project".into());
    let tree = b.tree_from(Some(&head), &[(Item::path("goal"), Some(format::item_bytes(&item).unwrap()))]).unwrap();
    let tip = b.commit_object(&tree, &[head], "other project's goal\n").unwrap();
    b.text(&["update-ref", GOAL_REF, &tip]).unwrap();
    let _ = fixture.state();
    assert_eq!(ui::tickets::work_items_inbox::unannounced_answers(&fixture.app, "goal"), None,
        "the other project's goal of the same id is told nothing");
    assert_eq!(ui::tickets::work_items_inbox::take_unannounced_answers(&mut fixture.app, "goal"), None,
        "and takes nothing");
    let index = ui::documents::open_sessions(&fixture.app).iter()
        .position(|session| session.path.as_deref().is_some_and(|path| std::path::Path::new(path).starts_with(&fixture.root)))
        .unwrap();
    ui::documents::switch(&mut fixture.app, index);
    let _ = fixture.state();
    assert_eq!(ui::tickets::work_items_inbox::unannounced_answers(&fixture.app, "goal"), Some(told),
        "back in its own project the answer is still kept");
}

/// INT-1640. A kept answer is told with the first turn that is sent, and then no longer kept.
#[test]
fn a_kept_answer_is_let_go_once_the_first_turn_is_sent() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    ready_assistant(&mut usable);
    let existing = bind_window_goal(&mut usable);
    ui::work_items_session::end(&mut usable.app, &existing).unwrap();
    let (_, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let told = "While no conversation was open for this goal, the person chose Wide feet.";
    ui::tickets::work_items_inbox::test_keep_unannounced_answer(&mut usable.app, "goal", told);
    ui::agent_chat::test_start_goal_handoff(&mut usable.app, &usable.ctx, "goal").unwrap();
    settle_ready_window(&mut usable);
    ui::agent_chat::test_poll_goal_handoff(&mut usable.app, &usable.ctx);
    let prompts: Vec<String> = usable.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::User { text, .. } => Some(text.clone()),
        _ => None,
    }).collect();
    assert_eq!(prompts.len(), 1, "the first turn was sent: {prompts:?}");
    assert_eq!(prompts[0].split('\n').last(), Some(told), "it told the kept answer: {prompts:?}");
    assert_eq!(ui::tickets::work_items_inbox::unannounced_answers(&usable.app, "goal"), None,
        "the told answer is no longer kept");
}

/// INT-1640. Answers kept for two goals stay apart: answering a second goal's decision before the
/// first goal is handed over loses nothing, and each hand-off carries only its own goal's answers.
#[test]
fn answers_kept_for_two_goals_are_each_told_at_their_own_handoff() {
    let mut fixture = Goal::bare();
    let (goal, decision, seen) = decision_review_fixture(&mut fixture);
    assert!(ui::work_items_session::test_end_active_binding(&mut fixture.app), "no conversation holds the goal");
    // The real path keeps this goal's answer; another goal's answer is kept after it.
    let review = open_decision_review(&mut fixture, &goal, &decision, &seen);
    let context = fixture.state()["workItemsContext"].clone();
    fixture.send(json!({"type":"ticket_work_items_decision_choose","context":context,"review":review["id"],
        "none":true,"reason":""})).unwrap();
    let saved = fixture.inbox(|inbox| inbox["lastResponse"]["item"] == decision && inbox["lastResponse"]["error"].is_null());
    assert_eq!(saved["lastResponse"]["operation"], "decline", "{saved}");
    ui::tickets::work_items_inbox::test_keep_unannounced_answer(&mut fixture.app, "other-goal", "Another goal's answer.");
    assert_eq!(ui::tickets::work_items_inbox::take_unannounced_answers(&mut fixture.app, "other-goal").as_deref(),
        Some("Another goal's answer."), "the other goal keeps only its own answer");
    let first = ui::tickets::work_items_inbox::take_unannounced_answers(&mut fixture.app, &goal)
        .expect("the first goal's answer was not overwritten");
    assert!(first.starts_with("The person took none of the options in “Choose the shape”"), "{first}");
    assert!(!first.contains("Another goal's answer."), "{first}");
    assert_eq!(ui::tickets::work_items_inbox::take_unannounced_answers(&mut fixture.app, &goal), None, "told once");
}

/// INT-1640. A choice recorded while no conversation is open is told at the next hand-off as a
/// fact. The hand-off itself says what to do; "Continue." belongs to a conversation that waits.
#[test]
fn a_choice_recorded_without_a_conversation_is_told_at_the_next_handoff_as_a_fact() {
    let mut fixture = Goal::bare();
    let (goal, decision, seen) = decision_review_fixture(&mut fixture);
    assert!(ui::work_items_session::test_end_active_binding(&mut fixture.app), "no conversation holds the goal");
    let review = open_decision_review(&mut fixture, &goal, &decision, &seen);
    let context = fixture.state()["workItemsContext"].clone();
    fixture.send(json!({"type":"ticket_work_items_decision_choose","context":context,"review":review["id"],
        "option":"reviewed","reason":"The reviewed bracket is acceptable."})).unwrap();
    let saved = fixture.inbox(|inbox| inbox["lastResponse"]["item"] == decision && inbox["lastResponse"]["error"].is_null());
    assert_eq!(saved["lastResponse"]["operation"], "choose", "{saved}");
    assert_eq!(ui::agent_chat::test_handoff_pending(&fixture.app), None, "nothing continues by itself");
    fixture.app.preferences.ai_features = true;
    ready_assistant(&mut fixture);
    ui::agent_chat::test_start_goal_handoff(&mut fixture.app, &fixture.ctx, &goal).unwrap();
    let text = ui::agent_chat::test_handoff_text(&fixture.app).expect("the hand-off waits for its first turn");
    assert_eq!(text.split('\n').last(),
        Some("While no conversation was open for this goal, the person chose Reviewed shape."), "{text}");
    // The choice excused a requirement for the goal's reviewed version, which needed no ticket:
    // the goal is handed over as ready, not as work to do again.
    assert!(text.starts_with("This goal already has its work included and is ready for the person's review"),
        "a goal a person excused as it is is not handed over as work: {text}");
    assert!(!text.contains("Continue."), "the hand-off does not borrow the waiting conversation's words: {text}");
}

/// INT-1641. The goal's work is all included and the person can review it as it stands. Opening
/// the Assistant on it again must not ask for that work a second time: a new save makes a version
/// the person has not reviewed, and what they excused for the reviewed one does not cover it. In
/// the real case the Assistant saved the finished design again, the person's waiver stopped
/// applying, and the turn went round for 26 minutes.
#[test]
fn a_goal_ready_for_review_is_handed_over_without_asking_for_its_work_again() {
    let mut journey = WindowJourney::new(goal_with_extra_requirement(
        "envelope", Some(json!({"path":"Box.sc","max_mm":[5,5,5]})),
    ));
    let created = journey.write("create", json!({"kind":"ticket","title":"Adjust the box"}));
    assert_eq!(created["ok"], true, "{created}");
    let ticket = created["item"]["id"].as_str().unwrap().to_owned();
    let copy = journey.write("start_contribution", json!({"item":ticket}));
    assert_eq!(copy, json!({"ok":true}), "{copy}");
    let design = PathBuf::from(journey.fixture.app.session.path.as_ref().unwrap());
    journey.fixture.worktrees.push(design.parent().unwrap().to_path_buf());
    let mut changed = Session::default();
    changed.execute("solid.box", &json!({"length":1,"width":3,"height":4})).unwrap();
    journey.fixture.app.session.doc = changed.doc;
    let saved = journey.write("save", json!({}));
    assert_eq!(saved["result"]["status"], "recorded", "{saved}");
    for _ in 0..2 {
        journey.review(json!({"item":ticket}));
        let published = journey.write("integrate_publish", json!({}));
        assert_eq!(published["ok"], true, "{published}");
    }
    journey.review(json!({}));
    let gate = journey.gate();
    assert_eq!(gate["satisfied"], true, "{gate}");
    let context = journey.fixture.state()["workItemsContext"].clone();
    journey.fixture.send(json!({"type":"ticket_work_items_refresh","context":context})).unwrap();
    let ready = journey.inbox(|inbox| inbox["goals"].as_array().is_some_and(|goals| goals.iter().any(|row| {
        row["goal"] == "goal" && row["acceptanceReady"] == true
            && row["tasks"].as_array().is_some_and(|tasks| !tasks.is_empty() && tasks.iter().all(|task| task["integrated"] == true))
    })));
    assert_eq!(ready["loaded"], true, "the goal page shows the goal as ready for review: {ready}");
    // The conversation that held the goal is released as the person opens the Assistant again,
    // and the inbox is read again for the new session. The hand-off starts before that read
    // ends, while the inbox shows no goal: its first line must still be the finished goal's.
    assert!(ui::work_items_session::test_end_active_binding(&mut journey.fixture.app), "the conversation was released");
    let cleared = journey.fixture.state()["workItemsInbox"].clone();
    assert_eq!(cleared["goals"], json!([]), "the hand-off starts while the inbox is read again: {cleared}");
    let refs = journey.fixture.git.text(&["show-ref"]).unwrap();
    journey.fixture.app.preferences.ai_features = true;
    ready_assistant(&mut journey.fixture);
    ui::agent_chat::test_start_goal_handoff(&mut journey.fixture.app, &journey.fixture.ctx, "goal").unwrap();
    settle_ready_window(&mut journey.fixture);
    ui::agent_chat::test_poll_goal_handoff(&mut journey.fixture.app, &journey.fixture.ctx);
    let prompts: Vec<String> = journey.fixture.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::User { text, .. } => Some(text.clone()),
        _ => None,
    }).collect();
    assert_eq!(prompts.last().map(String::as_str),
        Some("This goal already has its work included and is ready for the person's review as it stands. Changing, saving or integrating anything now would make a new version the person has not reviewed, and what they excused for the current version would no longer be excused. Change nothing unless the person asks for a change in this conversation. Tell them the goal is ready for their review."),
        "a finished goal is not handed over as work to do: {prompts:?}");
    assert_eq!(journey.fixture.git.text(&["show-ref"]).unwrap(), refs, "the hand-off itself records nothing");
}

#[test]
fn a_choice_made_while_a_turn_runs_queues_one_continuation_and_the_turn_keeps_its_tools() {
    let mut turn = bound_turn_with_a_decision();
    let (scope, pinned) = (turn.scope.clone(), turn.pinned);
    // The assistant is running a turn of this conversation; the person opens the decision.
    ready_assistant_offering(&mut turn.usable, Some(true));
    let (goal, decision, seen) = (turn.goal.clone(), turn.decision.clone(), turn.seen.clone());
    let review = open_decision_review(&mut turn.usable, &goal, &decision, &seen);
    let listed = packaged_list(&mut turn.usable, &scope);
    assert_ne!(listed["result"]["isError"], true, "the turn reads while the decision is open: {listed}");
    let context = turn.usable.state()["workItemsContext"].clone();
    turn.usable.send(json!({"type":"ticket_work_items_decision_choose","context":context,"review":review["id"],
        "option":"reviewed","reason":"The reviewed bracket is acceptable."})).unwrap();
    let saved = turn.usable.inbox(|inbox| inbox["lastResponse"]["item"] == decision && inbox["lastResponse"]["error"].is_null());
    assert_eq!(saved["lastResponse"]["operation"], "choose");
    // The choice does not end the turn or start another now: one continuation waits for it.
    assert_eq!(ui::agent_chat::test_handoff_pending(&turn.usable.app), Some(true), "a continuation is queued");
    assert_eq!(ui::agent_chat::test_handoff_text(&turn.usable.app).as_deref(), Some("The person chose Reviewed shape. Continue."));
    assert!(!turn.usable.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })),
        "no new turn started while this one runs");
    // The person's recorded choice is a re-read of the same window, not a new admission.
    assert_turn_keeps_its_tools(&mut turn.usable, &scope, pinned, "after the person's choice");
}

#[test]
fn opening_a_request_while_tickets_is_not_shown_reactivates_the_page_as_before() {
    for hidden_by in ["files", "collapsed"] {
        let mut turn = bound_turn_with_a_decision();
        let (scope, pinned) = (turn.scope.clone(), turn.pinned);
        let message = request_open_message(&mut turn, true);
        let page = ui::tickets::test_page_generation(&turn.usable.app);
        if hidden_by == "files" {
            press_rail_item(&mut turn.usable, "files");
            assert_eq!(turn.usable.app.preferences.right_rail_open, "files");
        } else {
            turn.usable.app.preferences.right_rail_open.clear();
        }
        ui::agent_chat::web::act(&mut turn.usable.app, &turn.usable.ctx, &message.to_string()).unwrap();
        // Tickets comes back from not being shown: the one reactivation path reloads it.
        assert_eq!(turn.usable.app.preferences.right_rail_open, "tickets", "{hidden_by}: the request shows Tickets");
        assert_ne!(ui::tickets::test_page_generation(&turn.usable.app), page, "{hidden_by}: a new page generation");
        assert!(ui::tickets::take_page_reload(&mut turn.usable.app), "{hidden_by}: the host is asked to reload the page");
        turn.usable.report_page_ready();
        settle_ready_window(&mut turn.usable);
        assert_ne!(ui::tickets::test_readiness_generation(&turn.usable.app), pinned, "{hidden_by}: the old admission is still live");
        let document = turn.usable.app.session.document_stamp();
        let request = ui::agent_chat::test_packaged_cad_tool(&mut turn.usable.app, scope, document, "work_item_list", json!({}));
        let refused = super::work_items_record_tests::settle_bridge_tool(&mut turn.usable.app, &turn.usable.ctx, request, None);
        assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE", "{hidden_by}: {refused}");
    }
}

#[test]
fn a_ticket_card_opened_while_tickets_is_shown_does_not_reload_the_page() {
    let (mut usable, _billing, scope, pinned) = bound_turn_showing("detail");
    let page = ui::tickets::test_page_generation(&usable.app);
    ui::tickets::show(&mut usable.app, "a-ticket");
    assert!(!ui::tickets::take_page_reload(&mut usable.app), "the shown page was asked to reload");
    assert_eq!(ui::tickets::test_page_generation(&usable.app), page, "a new page generation was started");
    assert_turn_keeps_its_tools(&mut usable, &scope, pinned, "after a ticket card was opened");
    // From another panel the card shows Tickets through the reactivation, as before.
    press_rail_item(&mut usable, "files");
    ui::tickets::show(&mut usable.app, "a-ticket");
    assert_eq!(usable.app.preferences.right_rail_open, "tickets");
    assert!(ui::tickets::take_page_reload(&mut usable.app), "showing Tickets again reloads the page");
    assert_ne!(ui::tickets::test_page_generation(&usable.app), page);
}

/// One mapped Work Items call of the running turn that needs no approval.
fn packaged_read(usable: &mut Goal, scope: &intcad_entitlement::AuthenticatedHostScope, name: &str) -> Value {
    let _hook = super::work_items_record_tests::hold_window_write_hook();
    let document = usable.app.session.document_stamp();
    let call = ui::agent_chat::test_packaged_cad_tool(&mut usable.app, scope.clone(), document, name, json!({}));
    super::work_items_record_tests::settle_bridge_tool(&mut usable.app, &usable.ctx, call, None)
}

/// What the inbox says of its last reading: (the person is told it was incomplete, the bound
/// goal's row is read-only).
fn bound_goal_row_state(usable: &mut Goal) -> (Value, Value) {
    let inbox = usable.state()["workItemsInbox"].clone();
    let row = inbox["goals"].as_array().and_then(|rows| rows.iter().find(|row| row["goal"] == "goal")).cloned()
        .unwrap_or_else(|| panic!("the inbox lists the goal: {inbox}"));
    (json!(inbox["readNotice"].is_string()), row["readOnly"].clone())
}

/// How many consecutive overtaken scans the window rides out before it reports an incomplete
/// read, as the product fixes it.
const OVERTAKEN_SCANS_RIDDEN_OUT: u32 = 4;

#[test]
fn an_overtaken_inbox_scan_keeps_the_running_turns_work_items_tools() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal_on_copy(&mut usable);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let pinned = ui::tickets::pin_readiness_generation(&mut usable.app);
    assert_ne!(pinned, 0, "the turn starts on a ready window");
    let generation = usable.state()["workItemsInbox"]["generation"].clone();
    // A write landed while a routine scan was reading: the scan describes no single state.
    ui::tickets::work_items_inbox::test_overtaken_inbox_read(&mut usable.app, &usable.ctx);
    // The last complete reading is kept as it was, and the scan is made again at once.
    assert!(ui::tickets::work_items_inbox::test_inbox_read_in_flight(&usable.app),
        "the next scan was not started at once");
    assert_eq!(bound_goal_row_state(&mut usable), (json!(false), json!(false)), "the goal's row was marked unreadable");
    assert_eq!(usable.state()["workItemsInbox"]["generation"], generation, "the kept reading was republished");
    usable.app.logic(&usable.ctx);
    assert_eq!(ui::tickets::test_readiness_generation(&usable.app), pinned, "the admission was withdrawn");
    // The very next calls of the turn are taken, with no wait for another scan.
    for name in ["work_item_list", "work_item_gate"] {
        let reply = packaged_read(&mut usable, &scope, name);
        assert_ne!(reply["result"]["isError"], true, "{name} after an overtaken scan: {reply}");
    }
    assert_eq!(ui::tickets::test_readiness_generation(&usable.app), pinned);
    assert_eq!(billing.began(), 2, "the two reads were each billed once");
}

#[test]
fn inbox_scans_overtaken_again_and_again_end_as_an_incomplete_read() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal_on_copy(&mut usable);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let pinned = ui::tickets::pin_readiness_generation(&mut usable.app);
    let overtake = |usable: &mut Goal, times: u32| {
        for _ in 0..times {
            ui::tickets::work_items_inbox::test_overtaken_inbox_read(&mut usable.app, &usable.ctx);
        }
        usable.app.logic(&usable.ctx);
    };
    // A burst of writes overtakes scan after scan: the window rides it out.
    overtake(&mut usable, OVERTAKEN_SCANS_RIDDEN_OUT);
    assert_eq!(ui::tickets::test_readiness_generation(&usable.app), pinned, "a burst within the bound withdrew the admission");
    // A scan that completes starts the count again.
    settle_ready_window(&mut usable);
    assert!(!ui::tickets::work_items_inbox::test_inbox_read_in_flight(&usable.app), "the scan after the burst completed");
    overtake(&mut usable, OVERTAKEN_SCANS_RIDDEN_OUT);
    assert_eq!(ui::tickets::test_readiness_generation(&usable.app), pinned, "a completed scan did not reset the count");
    assert_eq!(bound_goal_row_state(&mut usable), (json!(false), json!(false)));
    // One more in the same run, with no completed scan between: the records never held still,
    // and the window says so exactly as it does for any read it could not finish.
    overtake(&mut usable, 1);
    assert!(!ui::tickets::work_items_inbox::test_inbox_read_in_flight(&usable.app),
        "an incomplete read is checked again later, not at once");
    assert_eq!(bound_goal_row_state(&mut usable), (json!(true), json!(true)), "the read is reported incomplete and the goal's row is read-only");
    assert_ne!(usable.state()["workItemsReady"], true, "an incomplete read is not ready");
    assert_eq!(ui::tickets::test_readiness_generation(&usable.app), 0);
    let before = usable.git.text(&["show-ref"]).unwrap();
    let refused = packaged_read(&mut usable, &scope, "work_item_list");
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE", "{refused}");
    assert_eq!(billing.began(), 0, "the refused call opened no billing operation");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before);
}

#[test]
fn an_overtaken_first_inbox_scan_does_not_make_the_window_ready() {
    let mut usable = Goal::new();
    // Binding the goal starts a new inbox scope: nothing has been read for it yet.
    bind_window_goal_on_copy(&mut usable);
    ui::tickets::work_items_inbox::test_overtaken_inbox_read(&mut usable.app, &usable.ctx);
    usable.app.logic(&usable.ctx);
    assert_ne!(usable.state()["workItemsReady"], true, "a window with no complete reading became ready");
    assert_eq!(ui::tickets::test_readiness_generation(&usable.app), 0);
    assert!(!ui::tickets::work_items_inbox::test_inbox_read_in_flight(&usable.app),
        "with nothing to keep, the read failed as before and is checked again later");
    let inbox = usable.state()["workItemsInbox"].clone();
    assert!(inbox["readNotice"].is_string(), "the person is told the read was incomplete: {inbox}");
}

#[test]
fn a_timed_out_inbox_scan_is_still_an_incomplete_read_at_once() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal_on_copy(&mut usable);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    // An overtaken scan just before does not soften a read that could not finish.
    ui::tickets::work_items_inbox::test_overtaken_inbox_read(&mut usable.app, &usable.ctx);
    ui::tickets::work_items_inbox::test_final_probe_timeout(&mut usable.app, &usable.ctx);
    usable.app.logic(&usable.ctx);
    assert!(!ui::tickets::work_items_inbox::test_inbox_read_in_flight(&usable.app), "a timed-out read is not retried at once");
    assert_eq!(bound_goal_row_state(&mut usable), (json!(true), json!(true)));
    assert_ne!(usable.state()["workItemsReady"], true);
    let refused = packaged_read(&mut usable, &scope, "work_item_list");
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE", "{refused}");
    assert_eq!(billing.began(), 0);
}

#[test]
fn the_assistants_write_landing_during_an_inbox_scan_does_not_cost_its_next_call() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    bind_window_goal_on_copy(&mut usable);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let pinned = ui::tickets::pin_readiness_generation(&mut usable.app);
    assert_eq!(ui::tickets::work_items_inbox::test_overtaken_inbox_reads(&usable.app), 0);
    // A routine scan has read the records and has not yet made its final check.
    let (reached, release) = ui::tickets::work_items_inbox::test_hold_next_inbox_read(&mut usable.app);
    let deadline = Instant::now() + Duration::from_secs(15);
    while reached.try_recv().is_err() {
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
        assert!(Instant::now() < deadline, "the inbox scan never reached its final check");
        std::thread::sleep(Duration::from_millis(2));
    }
    // The Assistant's own write lands now.
    let hook = super::work_items_record_tests::hold_window_write_hook();
    let document = usable.app.session.document_stamp();
    let created = ui::agent_chat::test_packaged_cad_tool(
        &mut usable.app, scope.clone(), document, "work_item_create", json!({"kind":"ticket","title":"Written during the scan"}),
    );
    let created = settle_bridge_tool(&mut usable.app, &usable.ctx, created, Some(true));
    drop(hook);
    assert_ne!(created["result"]["isError"], true, "the turn's write is admitted: {created}");
    // The scan finishes: what it read is no longer what the project holds.
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while ui::tickets::work_items_inbox::test_overtaken_inbox_reads(&usable.app) == 0 {
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
        assert!(Instant::now() < deadline, "the scan the write overtook never ended");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(ui::tickets::work_items_inbox::test_overtaken_inbox_reads(&usable.app), 1, "one scan was overtaken");
    usable.app.logic(&usable.ctx);
    assert_eq!(ui::tickets::test_readiness_generation(&usable.app), pinned, "the turn's own write withdrew its admission");
    // The very next calls of the same turn are taken.
    for name in ["work_item_list", "work_item_gate"] {
        let reply = packaged_read(&mut usable, &scope, name);
        assert_ne!(reply["result"]["isError"], true, "{name} right after the write: {reply}");
    }
    assert_eq!(billing.began(), 3, "the write and the two reads were each billed once");
    // And the scan made again reads the ticket the Assistant wrote.
    let ticket = created["result"]["structuredContent"]["item"]["id"].as_str().unwrap().to_owned();
    settle_ready_window(&mut usable);
    assert!(usable.git.resolve(&format!("refs/heads/task/{ticket}")).is_ok());
    assert_eq!(bound_goal_row_state(&mut usable), (json!(false), json!(false)));
    assert_eq!(ui::tickets::test_readiness_generation(&usable.app), pinned);
}

#[test]
fn a_packaged_work_item_call_after_sign_out_writes_nothing() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    bind_window_goal_on_copy(&mut usable);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let before = usable.git.text(&["show-ref"]).unwrap();
    // The person signs out while the turn's pins still name the ready, signed-in window.
    usable.app.account = ui::account::State::default();
    ui::tickets::test_account_changed(&mut usable.app);
    usable.app.logic(&usable.ctx);
    let document = usable.app.session.document_stamp();
    let request = ui::agent_chat::test_packaged_cad_tool(
        &mut usable.app, scope, document, "work_item_create", json!({"kind":"ticket","title":"After sign-out"}),
    );
    let refused = settle_bridge_tool(&mut usable.app, &usable.ctx, request, None);
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE", "{refused}");
    assert_eq!(billing.began(), 0, "a signed-out call opened no billing operation");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "a signed-out call wrote nothing");
}

#[test]
fn a_not_ready_window_refuses_a_bridged_work_call_before_any_billing() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal(&mut usable);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let before = usable.git.text(&["show-ref"]).unwrap();
    // A person's inbox response is in flight: the snapshot is no longer loaded, while the
    // frame that cached the readiness id has not run again. The call is answered at once
    // with the plain refusal, before any capture, admission or billing row.
    ui::tickets::work_items_inbox::test_response_in_flight(&mut usable.app);
    let request = ui::agent_chat::test_in_app_tool_request_with_expected(&mut usable.app, scope, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
            "arguments":{"kind":"ticket","title":"During the response"}}
    }));
    let deadline = Instant::now() + Duration::from_secs(10);
    let refused = loop {
        if billing.began() > 0 {
            panic!("a call the window cannot take opened a billing operation");
        }
        if let Ok(refused) = request.try_recv() {
            break refused;
        }
        assert!(ui::agent_chat::test_pump_in_app_tools(&mut usable.app).is_none(),
            "a call the window cannot take asked for approval");
        assert!(Instant::now() < deadline, "the not-ready call was not answered at once");
        std::thread::yield_now();
    };
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE", "{refused}");
    assert!(!ui::agent_chat::test_bridge_admission_pending(&usable.app), "no admission was started");
    assert_eq!(billing.began(), 0, "no billing operation");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the not-ready call wrote nothing");
}

#[test]
fn a_packaged_call_bound_to_another_design_revision_writes_nothing() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    bind_window_goal_on_copy(&mut usable);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let at_call = usable.app.session.document_stamp();
    let before = usable.git.text(&["show-ref"]).unwrap();
    // The person changes the design after the call left the assistant, before the window
    // takes it: its document pin names the design the call was made on.
    usable.app.session.execute("solid.sphere", &json!({"diameter": 2})).unwrap();
    let request = ui::agent_chat::test_packaged_cad_tool(
        &mut usable.app, scope, at_call, "work_item_create", json!({"kind":"ticket","title":"On another revision"}),
    );
    let refused = settle_bridge_tool(&mut usable.app, &usable.ctx, request, Some(true));
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_CHANGED", "{refused}");
    assert_eq!(billing.began(), 0, "the stale call opened no billing operation");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the stale call wrote nothing");
}

/// Drive the packaged turn until the second of the pair's callbacks waits behind the first: both
/// have then arrived, and the person's edit can follow before either reaches the window.
#[cfg(unix)]
fn packaged_second_call_arrived(usable: &mut Goal, record: &std::path::Path) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if ui::agent_chat::test_packaged_queued_calls(&usable.app) > 0 {
            return;
        }
        assert!(Instant::now() < deadline, "the scripted agent's second call never waited: {}", serde_json::to_string(&chat_lines(record)).unwrap_or_default());
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Drive the packaged turn to a named callback's reply, approving the one card a Work Items write
/// asks for (the packaged lane always asks before a change).
#[cfg(unix)]
fn settle_packaged_call(usable: &mut Goal, record: &std::path::Path, name: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        if let Some(id) = ui::agent_chat::test_pump_in_app_tools(&mut usable.app) {
            ui::agent_chat::approve(&mut usable.app, id, true);
        }
        let lines = chat_lines(record);
        if let Some(callback) = packaged_callback_named(&lines, name)
            && let Some(reply) = packaged_reply_for(&lines, callback)
        {
            return reply;
        }
        assert!(Instant::now() < deadline, "the packaged call did not answer");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// INT-1651. Through the built-in Assistant's real, account-charged bridge: its session is not
/// offered the calls the bridge refuses every time, `inspect_design` with no arguments reads the
/// document, and a model screenshot turned to a standard view is answered. Both used to be
/// refused (`… Task 9 adds; nothing was sent` and `this method is not an exact published free
/// helper`), and the Assistant spent the person's model on getting round them.
#[test]
#[cfg(unix)]
fn a_packaged_session_is_offered_only_calls_its_bridge_runs() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    usable.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let record = ui::agent_chat::test_install_packaged_chat_pair(
        &mut usable.app, &usable.ctx,
        "inspect_design", &json!({}),
        "screenshot", &json!({"source":"model","view":"iso","width":320,"height":200}),
    );
    ui::agent_chat::new_chat(&mut usable.app);
    let lines = drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    let session = packaged_session_new(&lines, 0);
    let names = packaged_tool_names(&session);
    for refused in ["body_topology", "batch", "check_parameters", "save"] {
        assert!(!names.iter().any(|name| name == refused), "{refused} is not offered: {names:?}");
    }
    for offered in ["inspect_design", "execute", "screenshot", "set_parameter"] {
        assert!(names.iter().any(|name| name == offered), "{offered} is offered: {names:?}");
    }
    let tools = session["params"]["_meta"]["intcad"]["cadBridge"]["tools"].as_array().unwrap();
    assert!(tools.iter().all(|tool| tool.pointer("/inputSchema/properties/expect").is_none()), "no `expect` check is offered");
    let inspect = tools.iter().find(|tool| tool["name"] == "inspect_design").unwrap();
    let properties = inspect.pointer("/inputSchema/properties").and_then(Value::as_object).unwrap();
    assert!(!properties.contains_key("sketches") && !properties.contains_key("joints"), "{inspect}");
    assert!(properties.contains_key("measure"), "the document read keeps its own options: {inspect}");
    assert!(inspect["description"].as_str().unwrap().contains("reads the document alone"), "{inspect}");
    let note = session.to_string();
    assert!(!note.contains("Prefer one `batch`"), "the note does not steer to a refused batch");
    bind_window_goal_on_copy(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Look at the design".into());
    let inspected = settle_packaged_call(&mut usable, &record, "inspect_design");
    let text = inspected.to_string();
    assert!(!text.contains("Task 9") && !text.contains("OP_REFUSED"), "inspect_design with no arguments runs: {inspected}");
    assert_ne!(inspected["result"]["isError"], true, "{inspected}");
    let shot = settle_packaged_call(&mut usable, &record, "screenshot");
    let text = shot.to_string();
    assert!(!text.contains("not an exact published free helper"), "a standard-view model render is not refused: {shot}");
    // The call reaches the render. This test process installs no renderer, so the render itself
    // may say so; in the app it draws the picture.
    assert!(shot["result"]["isError"] != true || text.contains("no renderer is installed"), "{shot}");
}

#[test]
#[cfg(unix)]
fn a_packaged_write_waiting_behind_another_call_is_bound_to_the_revision_it_arrived_on() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    usable.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let (billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let record = ui::agent_chat::test_install_packaged_chat_pair(
        &mut usable.app, &usable.ctx,
        "screenshot", &json!({"source":"model"}),
        "work_item_create", &json!({"kind":"ticket","title":"After the person edit"}),
    );
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    bind_window_goal_on_copy(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let before = usable.git.text(&["show-ref"]).unwrap();

    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Add the ticket".into());
    packaged_second_call_arrived(&mut usable, &record);

    // The person edits the design after the call arrived, while it waits behind the first one.
    usable.app.session.execute("solid.sphere", &json!({"diameter": 2})).unwrap();

    let reply = settle_packaged_call(&mut usable, &record, "work_item_create");
    assert_eq!(reply["result"]["structuredContent"]["errorDetails"]["code"], "WORK_CHANGED", "{reply}");
    assert_eq!(billing.began(), 0, "the stale write opened no billing operation");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the stale write recorded nothing");
}

#[test]
#[cfg(unix)]
fn a_packaged_read_waiting_behind_another_call_is_refused_when_the_revision_changed() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    usable.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let (billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let record = ui::agent_chat::test_install_packaged_chat_pair(
        &mut usable.app, &usable.ctx,
        "screenshot", &json!({"source":"model"}),
        "work_item_list", &json!({}),
    );
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    bind_window_goal_on_copy(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Read the list".into());
    packaged_second_call_arrived(&mut usable, &record);

    usable.app.session.execute("solid.sphere", &json!({"diameter": 2})).unwrap();

    let lines = drive_packaged_chat(&mut usable, &record, |lines, _| {
        let callbacks: Vec<&Value> = lines.iter()
            .filter(|line| line["method"] == "_intcad/cad/tool")
            .collect();
        callbacks.len() == 2 && callbacks.iter().all(|callback| packaged_reply_for(lines, callback).is_some())
    });
    let callbacks: Vec<&Value> = lines.iter().filter(|line| line["method"] == "_intcad/cad/tool").collect();
    let reply = packaged_reply_for(&lines, callbacks[1]).expect("the second read's reply");
    // The read is refused, not answered: the records it would return describe a revision the
    // agent never saw, and a new baseline must not be handed over in its place.
    assert_eq!(reply["result"]["structuredContent"]["errorDetails"]["code"], "WORK_CHANGED", "{reply}");
    assert_eq!(billing.began(), 0, "the stale read opened no billing operation");
}

#[test]
fn an_inherited_lane_work_item_call_is_bound_to_the_revision_it_was_forwarded_on() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut host = Goal::new();
    bind_window_goal_on_copy(&mut host);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut host.app, &host.root, "alice");
    settle_ready_window(&mut host);
    ui::tickets::pin_readiness_generation(&mut host.app);
    let before = host.git.text(&["show-ref"]).unwrap();
    let forwarded_at = host.app.session.document_stamp();
    let request = ui::agent_chat::test_in_app_tool_request_live_at_document(&mut host.app, scope, forwarded_at, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
            "arguments":{"kind":"ticket","title":"Forwarded before the edit"}}
    }));
    // The person edits the design after the lane forwarded the call, before the window captures
    // and admits it: the lane's own stamp is the baseline, not the window's newer one.
    host.app.session.execute("solid.sphere", &json!({"diameter": 2})).unwrap();
    let refused = settle_bridge_tool(&mut host.app, &host.ctx, request, Some(true));
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_CHANGED", "{refused}");
    assert_eq!(billing.began(), 0, "the stale call opened no billing operation");
    assert_eq!(host.git.text(&["show-ref"]).unwrap(), before, "the stale call wrote nothing");
}

#[test]
fn an_inherited_lane_write_after_the_turn_started_is_refused_on_the_turn_revision() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut host = Goal::new();
    bind_window_goal_on_copy(&mut host);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut host.app, &host.root, "alice");
    settle_ready_window(&mut host);
    ui::tickets::pin_readiness_generation(&mut host.app);
    let before = host.git.text(&["show-ref"]).unwrap();
    // The turn starts on this revision; UI polling later sees the person's edit, but the agent
    // was never given that revision.
    let turn_started = host.app.session.document_stamp();
    host.app.session.execute("solid.sphere", &json!({"diameter": 2})).unwrap();
    let live = host.app.session.document_stamp();
    assert_ne!(live, turn_started, "the person's edit advanced the window's stamp");
    let request = ui::agent_chat::test_in_app_tool_request_at_turn_document(&mut host.app, scope, turn_started, live, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
            "arguments":{"kind":"ticket","title":"Edited while the model thought"}}
    }));
    let refused = settle_bridge_tool(&mut host.app, &host.ctx, request, Some(true));
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_CHANGED", "{refused}");
    assert_eq!(billing.began(), 0, "the stale call opened no billing operation");
    assert_eq!(host.git.text(&["show-ref"]).unwrap(), before, "the stale call wrote nothing");
}

#[test]
fn an_inherited_lane_write_on_an_unedited_design_is_admitted() {
    use intcad_project::work_items::WorkItems;
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut host = Goal::new();
    bind_window_goal_on_copy(&mut host);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut host.app, &host.root, "alice");
    settle_ready_window(&mut host);
    ui::tickets::pin_readiness_generation(&mut host.app);
    let before = host.git.text(&["show-ref"]).unwrap();
    let turn_started = host.app.session.document_stamp();
    let request = ui::agent_chat::test_in_app_tool_request_at_turn_document(&mut host.app, scope, turn_started.clone(), turn_started, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
            "arguments":{"kind":"ticket","title":"On the turn's revision"}}
    }));
    let created = settle_bridge_tool(&mut host.app, &host.ctx, request, Some(true));
    assert_ne!(created["result"]["isError"], true, "an unedited design admits the call: {created}");
    let ticket = created["result"]["structuredContent"]["item"]["id"].as_str().expect("a created ticket");
    assert!(WorkItems::open(&host.root).unwrap().load(ticket).is_ok(), "the ticket is in the goal's project");
    assert_ne!(host.git.text(&["show-ref"]).unwrap(), before, "the goal's copy recorded the ticket");
    assert_eq!(billing.began(), 1, "the admitted write was billed once");
}

#[test]
fn an_approval_after_the_inbox_cleared_its_loaded_snapshot_is_refused_without_billing() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut host = Goal::new();
    bind_window_goal_on_copy(&mut host);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut host.app, &host.root, "alice");
    settle_ready_window(&mut host);
    ui::tickets::pin_readiness_generation(&mut host.app);
    let before = host.git.text(&["show-ref"]).unwrap();
    let request = ui::agent_chat::test_in_app_tool_request_live(&mut host.app, scope, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_item.create",
            "arguments":{"kind":"ticket","title":"Approved after the inbox cleared"}}
    }));
    let deadline = Instant::now() + Duration::from_secs(15);
    let approval = loop {
        if let Some(id) = ui::agent_chat::test_pump_in_app_tools(&mut host.app) { break id; }
        assert!(matches!(request.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)));
        assert!(Instant::now() < deadline, "the write was not held for approval");
        std::thread::yield_now();
    };
    // The person's inbox response clears `loaded` while the frame's cached readiness id is still
    // the one this approval was captured under. The approval path itself must see that.
    ui::tickets::work_items_inbox::test_response_in_flight(&mut host.app);
    ui::agent_chat::approve(&mut host.app, approval, true);
    let answered_by = Instant::now() + Duration::from_secs(15);
    let refused = loop {
        host.app.logic(&host.ctx);
        if let Ok(reply) = request.try_recv() { break reply; }
        assert!(Instant::now() < answered_by, "the approval did not answer");
        std::thread::yield_now();
    };
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE", "{refused}");
    assert!(billing.began() == 0, "the stale approval wrote no billing intent or operation");
    assert_eq!(host.git.text(&["show-ref"]).unwrap(), before, "the stale approval wrote nothing");
}

#[test]
fn the_handoff_gives_up_after_sixty_seconds_with_a_plain_notice_and_no_turn() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    ready_assistant(&mut usable);
    let existing = bind_window_goal(&mut usable);
    ui::work_items_session::end(&mut usable.app, &existing).unwrap();
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    ui::agent_chat::test_start_goal_handoff(&mut usable.app, &usable.ctx, "goal").unwrap();
    // The goal never becomes open: the bounded first-turn wait ends after sixty seconds.
    ui::agent_chat::test_handoff_elapse(&mut usable.app, 60_000);
    ui::agent_chat::test_poll_goal_handoff(&mut usable.app, &usable.ctx);
    assert_eq!(ui::agent_chat::test_handoff_pending(&usable.app), None, "the hand-off gave up");
    assert_eq!(ui::work_items_session::test_active_binding(&usable.app), None,
        "the gave-up hand-off released its goal binding");
    assert!(!usable.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })),
        "no first turn started");
    let notices: Vec<String> = usable.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::Notice { text, .. } => Some(text.words()),
        _ => None,
    }).collect();
    assert!(notices.iter().any(|text| text == "The goal could not be opened for the assistant. Retry from Tickets."),
        "the give-up is the plain notice: {notices:?}");
}

/// The window's inbox re-read while the turn runs: the snapshot is not loaded (a person's
/// response is in flight, as the real window showed while it said read-only), and the next
/// read brings the same readiness key back.
#[cfg(unix)]
fn settle_inbox_re_read(usable: &mut Goal) {
    ui::tickets::work_items_inbox::test_response_in_flight(&mut usable.app);
    usable.app.logic(&usable.ctx);
    assert_eq!(ui::tickets::test_readiness_generation(&usable.app), 0,
        "the window publishes 0 while the inbox is re-reading");
    let deadline = Instant::now() + Duration::from_secs(20);
    while usable.state()["workItemsInbox"]["loaded"] != true {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
        assert!(Instant::now() < deadline, "the inbox re-read did not settle: {}", usable.state()["workItemsInbox"]);
        std::thread::sleep(Duration::from_millis(2));
    }
    // The frame after the read publishes the admission that read's key earns.
    usable.app.logic(&usable.ctx);
}

#[test]
#[cfg(unix)]
fn a_packaged_write_and_the_inbox_re_read_keep_the_turns_admission() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    bind_window_goal_on_copy(&mut usable);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let pinned = ui::tickets::pin_readiness_generation(&mut usable.app);
    assert_ne!(pinned, 0, "the turn starts on a ready window");
    // The turn's first mapped call writes; the window records it and re-reads its inbox.
    let document = usable.app.session.document_stamp();
    let created = ui::agent_chat::test_packaged_cad_tool(
        &mut usable.app, scope.clone(), document.clone(), "work_item_create",
        json!({"kind":"ticket","title":"From the hand-off"}),
    );
    let created = settle_bridge_tool(&mut usable.app, &usable.ctx, created, Some(true));
    assert_ne!(created["result"]["isError"], true, "the turn's write is admitted: {created}");
    settle_inbox_re_read(&mut usable);
    assert_eq!(ui::tickets::test_readiness_generation(&usable.app), pinned,
        "the settled re-read returns the admission the turn pinned");
    // The same turn's next mapped call is admitted, not revoked by the re-read.
    let listed = ui::agent_chat::test_packaged_cad_tool(
        &mut usable.app, scope, document, "work_item_list", json!({}),
    );
    let listed = settle_bridge_tool(&mut usable.app, &usable.ctx, listed, None);
    assert_ne!(listed["result"]["isError"], true, "the same turn's later call is admitted: {listed}");
    assert_eq!(billing.began(), 2, "the admitted write and read were each billed once");
}

#[test]
#[cfg(unix)]
fn a_call_while_the_inbox_re_reads_is_refused_plainly_and_writes_nothing() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    bind_window_goal_on_copy(&mut usable);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let before = usable.git.text(&["show-ref"]).unwrap();
    ui::tickets::work_items_inbox::test_response_in_flight(&mut usable.app);
    usable.app.logic(&usable.ctx);
    let document = usable.app.session.document_stamp();
    let request = ui::agent_chat::test_packaged_cad_tool(
        &mut usable.app, scope, document, "work_item_create",
        json!({"kind":"ticket","title":"While the inbox reads"}),
    );
    let refused = super::work_items_record_tests::settle_bridge_tool(
        &mut usable.app, &usable.ctx, request, None,
    );
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE", "{refused}");
    assert_eq!(refused["result"]["structuredContent"]["error"], "This Work Items action is not available in this window.");
    assert_eq!(billing.began(), 0, "a call the window cannot take opened no billing operation");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the refused call wrote nothing");
}

#[test]
#[cfg(unix)]
fn an_account_change_still_revokes_a_turn_that_survived_an_inbox_re_read() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    bind_window_goal_on_copy(&mut usable);
    let (_billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let pinned = ui::tickets::pin_readiness_generation(&mut usable.app);
    // The turn writes first, so the re-read brings changed refs and restores the snapshot.
    let document = usable.app.session.document_stamp();
    let created = ui::agent_chat::test_packaged_cad_tool(
        &mut usable.app, scope.clone(), document.clone(), "work_item_create",
        json!({"kind":"ticket","title":"From the hand-off"}),
    );
    let created = settle_bridge_tool(&mut usable.app, &usable.ctx, created, Some(true));
    assert_ne!(created["result"]["isError"], true, "the turn's write is admitted: {created}");
    settle_inbox_re_read(&mut usable);
    assert_eq!(ui::tickets::test_readiness_generation(&usable.app), pinned,
        "the settled re-read returns the admission the turn pinned");
    // A different account is a different readiness key: the pinned turn is revoked.
    usable.app.account = ui::account::State::with_port(Box::new(Account::signed_in("bob")));
    ui::tickets::test_account_changed(&mut usable.app);
    ui::tickets::pass_host(&mut usable.app);
    settle_ready_window(&mut usable);
    let before = usable.git.text(&["show-ref"]).unwrap();
    let request = ui::agent_chat::test_packaged_cad_tool(
        &mut usable.app, scope, document, "work_item_create",
        json!({"kind":"ticket","title":"After the account change"}),
    );
    let refused = settle_bridge_tool(&mut usable.app, &usable.ctx, request, None);
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE",
        "a key change still revokes the turn: {refused}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the revoked turn wrote nothing");
}

#[test]
#[cfg(unix)]
fn a_packaged_session_offered_the_work_items_tools_lists_no_generic_ticket_tools() {
    let offered = ui::agent_chat::test_packaged_session_new(Some("Part tickets are on."), false, true);
    let names = packaged_tool_names(&offered);
    assert!(names.iter().any(|name| name == "work_item_list"), "the Work Items tools are offered: {names:?}");
    assert!(!names.iter().any(|name| name.starts_with("ticket_") || name.starts_with("goal_")),
        "the generic ticket tools are not offered beside them: {names:?}");
    // A session offered no Work Items tools (signed out) keeps today's ticket tools.
    let signed_out = ui::agent_chat::test_packaged_session_new(Some("Part tickets are on."), false, false);
    let plain = packaged_tool_names(&signed_out);
    assert!(plain.iter().any(|name| name.starts_with("ticket_")),
        "a session without the Work Items tools keeps the generic ticket tools: {plain:?}");
    // A session without the Tickets block keeps getting none of them.
    let no_tickets = ui::agent_chat::test_packaged_session_new(None, false, true);
    let none = packaged_tool_names(&no_tickets);
    assert!(!none.iter().any(|name| name.starts_with("ticket_") || name.starts_with("goal_")), "{none:?}");
}

/// The Work Items row for `goal`, asserting the page would not show it read-only or unverified.
#[cfg(unix)]
fn inbox_goal_row(usable: &mut Goal, goal: &str) -> Value {
    let inbox = usable.state()["workItemsInbox"].clone();
    let row = inbox["goals"].as_array().and_then(|goals| goals.iter().find(|row| row["goal"] == goal)).cloned();
    let row = row.unwrap_or_else(|| panic!("the goal's flow row is missing from the inbox: {inbox}"));
    assert_eq!(row["readOnly"], false, "the healthy goal's row is not read-only: {row}");
    assert_eq!(row["unknown"], false, "the healthy goal's row is verified: {row}");
    row
}

#[test]
#[cfg(unix)]
fn a_natural_handoff_admits_the_first_work_items_calls_in_its_turn() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::bare();
    usable.app.preferences.ai_features = true;
    let (billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let record = ui::agent_chat::test_install_packaged_chat_reading_twice(&mut usable.app, &usable.ctx);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    // A fresh goal recorded through the page, then the one Open Assistant click.
    let receipt = delegate(&mut usable);
    let goal = receipt["item"].as_str().expect("the recorded goal").to_owned();
    let action = auto_open_assistant_action(&mut usable, &goal, None);
    usable.send(action).unwrap();
    await_preset(&mut usable);
    let prompt = packaged_prompt(&chat_lines(&record), 0);
    let text = prompt["params"]["prompt"][0]["text"].as_str().unwrap_or_default();
    assert!(!text.contains("ticket_") && !text.contains("goal_"), "the prompt names no tool the session was not offered: {text}");
    // Both calls belong to the turn the hand-off started, and the goal's row stays in the inbox.
    let deadline = Instant::now() + Duration::from_secs(30);
    // The turn's one write: a ticket under the bound goal, recorded as the agent.
    let mut write = None;
    while write.is_none() {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        if let Some(handle) = ui::agent_chat::test_pump_in_app_tools(&mut usable.app) {
            ui::agent_chat::approve(&mut usable.app, handle, true);
        }
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
        inbox_goal_row(&mut usable, &goal);
        let lines = chat_lines(&record);
        if let Some(callback) = packaged_callback_id(&lines, 901)
            && let Some(reply) = packaged_reply_for(&lines, &callback)
        {
            write = Some(reply);
        }
        assert!(Instant::now() < deadline, "the first Work Items call never answered: {:?}", usable.app.agent_chat.state());
        std::thread::sleep(Duration::from_millis(2));
    }
    let write = write.expect("the write's reply");
    assert_ne!(write["result"]["isError"], true, "the write of the turn is admitted: {write}");
    let created = &write["result"]["structuredContent"]["item"];
    assert!(created["links"].as_array().is_some_and(|links| links.iter().any(|link| link["rel"] == "parent" && link["id"] == goal)),
        "the ticket hangs under the bound goal: {write}");
    let version = write["result"]["structuredContent"]["version"].as_str().expect("the ticket's version");
    let message = usable.git.text(&["show", "-s", "--format=%B", version]).unwrap();
    let actor = intcad_project::work_items::actor::actor_of_commit(&message).unwrap();
    assert_eq!(actor.agent.as_deref(), Some("fake"), "the ticket is recorded as the running agent: {message}");
    // A routine inbox scan runs before the agent's later call in the same turn.
    let before = usable.state()["workItemsInbox"]["generation"].clone();
    let scanned = Instant::now() + Duration::from_secs(15);
    while usable.state()["workItemsInbox"]["generation"] == before {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
        assert!(Instant::now() < scanned, "the inbox never re-read after the first call");
        std::thread::sleep(Duration::from_millis(5));
    }
    let later = Instant::now() + Duration::from_secs(20);
    // The turn's one read, after the inbox's own re-read.
    let read = loop {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
        inbox_goal_row(&mut usable, &goal);
        let lines = chat_lines(&record);
        if let Some(callback) = packaged_callback_id(&lines, 902)
            && let Some(reply) = packaged_reply_for(&lines, &callback)
        {
            break reply;
        }
        assert!(Instant::now() < later, "the later Work Items call never answered");
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_ne!(read["result"]["isError"], true, "the later read of the same turn is admitted: {read}");
    let lines = chat_lines(&record);
    let callbacks: Vec<&Value> = lines.iter().filter(|line| line["method"] == "_intcad/cad/tool").collect();
    assert_eq!(callbacks.len(), 2, "two callbacks in one turn: {lines:?}");
    assert_eq!(callbacks[0]["params"]["sessionId"], callbacks[1]["params"]["sessionId"], "the same session");
    assert_eq!(callbacks[0]["params"]["turn"], callbacks[1]["params"]["turn"], "the same ACP turn");
    assert_eq!(callbacks[0]["params"]["turn"], prompt["params"]["_meta"]["intcad"]["cadTurn"], "the hand-off's turn");
    assert_eq!(billing.began(), 2, "both admitted reads opened one billing operation each");
}

#[test]
#[cfg(unix)]
fn a_goal_bound_assistant_cannot_edit_the_main_design_but_still_reads_it() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    usable.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    bind_window_goal(&mut usable);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    let param = usable.app.session.doc.features.iter()
        .flat_map(|feature| feature.param_names.iter())
        .find(|name| !name.is_empty()).cloned().expect("the fixture box has a parameter");
    let document = usable.app.session.document_stamp();
    let bytes = solidcraft_engine::io::write_design(&usable.app.session.doc);
    let bodies = usable.app.session.doc.features.len();
    let undo = usable.app.session.undo.len();
    let dirty = usable.app.session.is_dirty();
    let attempts = [
        ("execute", json!({"command":"solid.box","params":{"length":4,"width":5,"height":6}})),
        ("batch", json!({"commands":[{"command":"solid.box","params":{"length":4,"width":5,"height":6}}]})),
        ("set_parameter", json!({"name": param, "expression": "9"})),
    ];
    for (name, arguments) in attempts {
        let request = ui::agent_chat::test_packaged_cad_tool(
            &mut usable.app, scope.clone(), document.clone(), name, arguments,
        );
        let reply = settle_bridge_tool(&mut usable.app, &mut usable.ctx, request, None);
        assert_eq!(reply["result"]["isError"], true, "{name} is refused: {reply}");
        let text = reply["result"]["content"][0]["text"].as_str().unwrap_or_default();
        assert!(text.starts_with("not run: "), "{name} says nothing ran: {reply}");
        assert!(text.contains("goal's own copy") || text.contains("contribution copy"),
            "{name} names the copy the assistant works in: {reply}");
        assert!(!usable.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::Approval { .. })),
            "{name} asked for approval instead of refusing");
        assert_eq!(solidcraft_engine::io::write_design(&usable.app.session.doc), bytes,
            "{name} left the design bytes unchanged");
        assert_eq!(usable.app.session.doc.features.len(), bodies, "{name} left the body count unchanged");
        assert_eq!(usable.app.session.is_dirty(), dirty, "{name} left the saved state unchanged");
        assert_eq!(usable.app.session.undo.len(), undo, "{name} left the undo depth unchanged");
    }
    assert_eq!(billing.began(), 0, "the refused design writes opened no billing operation");
    // A read on the main design is still answered.
    let request = ui::agent_chat::test_packaged_cad_tool(
        &mut usable.app, scope.clone(), document, "measure", json!({}),
    );
    let measured = settle_bridge_tool(&mut usable.app, &mut usable.ctx, request, None);
    assert_ne!(measured["result"]["isError"], true, "the main design is still readable: {measured}");
    // An unbound chat may still create a box on its design.
    let mut unbound = Goal::new();
    unbound.app.preferences.ai_features = true;
    unbound.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let (_billing, scope) = SaveBridgeAccount::install_in(&mut unbound.app, &unbound.root, "alice");
    settle_ready_window(&mut unbound);
    let before = unbound.app.session.doc.features.len();
    let document = unbound.app.session.document_stamp();
    let request = ui::agent_chat::test_packaged_cad_tool(
        &mut unbound.app, scope, document, "execute",
        json!({"command":"solid.box","params":{"length":4,"width":5,"height":6}}),
    );
    let created = settle_bridge_tool(&mut unbound.app, &mut unbound.ctx, request, None);
    assert_ne!(created["result"]["isError"], true, "an unbound chat creates a box: {created}");
    assert_eq!(unbound.app.session.doc.features.len(), before + 1,
        "the box was added to the unbound chat's design");
}

#[test]
#[cfg(unix)]
fn a_natural_handoff_keeps_the_main_design_and_records_the_first_create() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::bare_box([19, 28, 37]);
    usable.app.preferences.ai_features = true;
    usable.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let (billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let param = usable.app.session.doc.features.iter()
        .flat_map(|feature| feature.param_names.iter())
        .find(|name| !name.is_empty()).cloned().expect("the fixture box has a parameter");
    let record = ui::agent_chat::test_install_packaged_chat_plan(&mut usable.app, &usable.ctx, &[
        (200, "execute", json!({"command":"solid.box","params":{"length":4,"width":5,"height":6}})),
        (100, "batch", json!({"commands":[{"command":"solid.box","params":{"length":4,"width":5,"height":6}}]})),
        (100, "set_parameter", json!({"name": param, "expression": "9"})),
        (100, "work_item_create", json!({"kind":"ticket","title":"Fit the size limit"})),
        (100, "work_item_list", json!({})),
    ]);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    // Acceptance A02: one 19 x 28 x 37 mm box, a volume limit of 20,000 mm3 and a 20 x 30 x 35 mm envelope.
    let draft = json!({"description":"Make this block fit the size limit","design":"Box.sc","extract":false,"requirements":[
        {"text":"Maximum volume 20,000 mm3","constraint":{"kind":"volume","design":"Box.sc","max_mm3":20000.0}},
        {"text":"Maximum dimensions 20 x 30 x 35 mm","constraint":{"kind":"envelope","design":"Box.sc","max_mm":[20.0,30.0,35.0]}},
    ]});
    let receipt = delegate_draft(&mut usable, draft);
    assert_eq!(receipt["status"], "recorded", "{receipt}");
    let goal = receipt["item"].as_str().expect("the recorded goal").to_owned();
    let inbox = usable.inbox(|inbox| inbox["goals"].as_array().unwrap().iter()
        .any(|row| row["goal"] == goal.as_str() && row["requirements"].as_array().is_some_and(|rows| rows.len() == 2)));
    let row = inbox["goals"].as_array().unwrap().iter().find(|row| row["goal"] == goal.as_str()).unwrap();
    let requirements = row["requirements"].as_array().unwrap();
    let volume = requirements.iter().find(|row| row["constraint"]["kind"] == "volume").unwrap();
    assert_eq!(volume["verdict"], "pass", "the app measured the volume: {volume}");
    assert_eq!(volume["measured"], 19684.0, "{volume}");
    let envelope = requirements.iter().find(|row| row["constraint"]["kind"] == "envelope").unwrap();
    assert_eq!(envelope["verdict"], "miss", "the app measured the dimensions: {envelope}");
    assert_eq!(envelope["extentsMm"], json!([19.0, 28.0, 37.0]), "{envelope}");
    let action = auto_open_assistant_action(&mut usable, &goal, None);
    usable.send(action).unwrap();
    await_preset(&mut usable);
    let turn = plan_turn(&mut usable, &record, 0);
    let bytes = solidcraft_engine::io::write_design(&usable.app.session.doc);
    let bodies = usable.app.session.doc.features.len();
    let undo = usable.app.session.undo.len();
    let dirty = usable.app.session.is_dirty();
    let refs_before = usable.git.text(&["show-ref"]).unwrap();
    for (offset, name) in ["execute", "batch", "set_parameter"].iter().enumerate() {
        let reply = settle_plan_call(&mut usable, &record, 901 + offset as u64, &turn);
        assert_eq!(reply["result"]["isError"], true, "{name} was not refused: {reply}");
        let text = reply["result"]["content"][0]["text"].as_str().unwrap_or_default();
        assert!(text.starts_with("not run: "), "{name}: {text}");
        assert!(text.contains("goal's own copy") || text.contains("contribution copy"), "{name}: {text}");
    }
    assert_eq!(solidcraft_engine::io::write_design(&usable.app.session.doc), bytes,
        "the natural hand-off left the main design unchanged");
    assert_eq!(usable.app.session.doc.features.len(), bodies, "no body was added to the main design");
    assert_eq!(usable.app.session.is_dirty(), dirty, "the main design stayed as saved");
    assert_eq!(usable.app.session.undo.len(), undo, "the refused edits added no undo step");
    // The first valid create is admitted and records exactly one ticket under the goal.
    let created = settle_plan_call(&mut usable, &record, 904, &turn);
    assert_ne!(created["result"]["isError"], true, "the first valid create is admitted: {created}");
    let item = &created["result"]["structuredContent"]["item"];
    assert_eq!(item["kind"], "ticket", "{created}");
    let ticket = item["id"].as_str().expect("the created ticket id");
    assert!(item["links"].as_array().unwrap().iter().any(|link| link["rel"] == "parent" && link["id"] == goal),
        "the ticket hangs under the bound goal: {created}");
    let new_refs: Vec<String> = usable.git.text(&["show-ref"]).unwrap().lines()
        .filter(|line| !refs_before.lines().any(|old| old == *line)).map(str::to_owned).collect();
    assert_eq!(new_refs.len(), 1, "exactly one ticket was written: {new_refs:?}");
    assert!(new_refs[0].ends_with(&format!("refs/heads/task/{ticket}")), "{new_refs:?}");
    let listed = settle_plan_call(&mut usable, &record, 905, &turn);
    assert_ne!(listed["result"]["isError"], true, "the later read is admitted: {listed}");
    assert_eq!(billing.began(), 2, "only the admitted create and read opened billing operations");
}

#[test]
#[cfg(unix)]
fn a_bound_assistant_starts_a_copy_from_the_main_design_then_edits_and_saves_it() {
    use intcad_entitlement::{AccountId, AuthenticatedHostScope, HostSessionBinding, InstallationId};
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    usable.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let binding = bind_window_goal(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let document = usable.app.session.document_stamp();
    let scope = AuthenticatedHostScope::new(
        AccountId::new("alice"), InstallationId::new("fixture"), HostSessionBinding::new("save-session"),
    );
    let created = ui::agent_chat::test_packaged_cad_tool(
        &mut usable.app, scope, document, "work_item_create",
        json!({"kind":"ticket","title":"Resize in a copy"}),
    );
    let created = settle_bridge_tool(&mut usable.app, &mut usable.ctx, created, Some(true));
    assert_ne!(created["result"]["isError"], true, "{created}");
    let ticket = created["result"]["structuredContent"]["item"]["id"].as_str().expect("the ticket").to_owned();
    ui::work_items_session::end(&mut usable.app, &binding).unwrap();
    let record = ui::agent_chat::test_install_packaged_chat_plan(&mut usable.app, &usable.ctx, &[
        (100, "work_item_start_contribution", json!({"item": ticket})),
        (1500, "execute", json!({"command":"solid.sphere","params":{"diameter":2}})),
        (3000, "work_item_save", json!({})),
    ]);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    // The conversation starts on the delivery destination (main), as a natural hand-off does.
    ui::work_items_session::bind(&mut usable.app, "goal").unwrap();
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let destination = usable.git.resolve("refs/heads/main").unwrap();
    let edited_main = solidcraft_engine::io::write_design(&usable.app.session.doc);
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Work the ticket in its copy".into());
    let turn = plan_turn(&mut usable, &record, 0);
    let started = settle_plan_call(&mut usable, &record, 901, &turn);
    assert_ne!(started["result"]["isError"], true, "the copy starts: {started}");
    let edited = settle_plan_call(&mut usable, &record, 902, &turn);
    assert_ne!(edited["result"]["isError"], true, "the assistant edits its copy after starting it: {edited}");
    let saved = settle_plan_call(&mut usable, &record, 903, &turn);
    assert_ne!(saved["result"]["isError"], true, "the save in its copy is admitted: {saved}");
    assert_eq!(saved["result"]["structuredContent"]["result"]["status"], "recorded", "{saved}");
    let branches = usable.git.text(&["for-each-ref", "--format=%(refname)", "refs/heads/work/"]).unwrap();
    assert!(branches.lines().any(|branch| branch.starts_with(&format!("refs/heads/work/{ticket}/"))),
        "the copy branch exists: {branches}");
    assert_eq!(usable.git.resolve("refs/heads/main").unwrap(), destination,
        "the destination was not written");
    assert_ne!(solidcraft_engine::io::write_design(&usable.app.session.doc), edited_main,
        "the edit happened in the copy, not on the main design");
}

#[test]
#[cfg(unix)]
fn a_mapped_write_that_arrives_while_the_window_is_unready_never_runs() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::bare();
    // This test isolates the arrival check from the agent identity (the natural test proves that
    // separately, with no staging).
    ui::tickets::set_host_agent(&mut usable.app, Some("fixture-agent"));
    usable.app.preferences.ai_features = true;
    let (billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let record = ui::agent_chat::test_install_packaged_chat_two_writes(
        &mut usable.app, &usable.ctx, "The admitted one", "Arrived while unready",
    );
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    let receipt = delegate(&mut usable);
    let goal = receipt["item"].as_str().expect("the recorded goal").to_owned();
    // Hold the first write's worker after its approval, so the second call waits behind it.
    let (reached, reached_rx) = std::sync::mpsc::channel();
    let (release, release_rx) = std::sync::mpsc::channel();
    ui::work_items_session::dispatch::test_pause_next_worker(&usable.root, reached, release_rx);
    let action = auto_open_assistant_action(&mut usable, &goal, None);
    usable.send(action).unwrap();
    await_preset(&mut usable);
    let pinned = ui::tickets::test_expected_readiness(&usable.app);
    assert_ne!(pinned, 0, "the hand-off's turn is pinned on a ready window");
    // The first write is admitted, and its worker waits before its first durable write.
    let admitted = Instant::now() + Duration::from_secs(20);
    let mut approved = false;
    while reached_rx.try_recv().is_err() {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        if let Some(handle) = ui::agent_chat::test_pump_in_app_tools(&mut usable.app) {
            assert!(!approved, "one approval for the first write");
            ui::agent_chat::approve(&mut usable.app, handle, true);
            approved = true;
        }
        assert!(Instant::now() < admitted, "the first write's worker never started");
        std::thread::sleep(Duration::from_millis(2));
    }
    // The window is unready while the agent's later write arrives in the same turn.
    ui::tickets::work_items_inbox::test_response_in_flight(&mut usable.app);
    usable.app.logic(&usable.ctx);
    assert_eq!(ui::tickets::test_readiness_generation(&usable.app), 0, "the window is unready");
    let deadline = Instant::now() + Duration::from_secs(20);
    while packaged_callback_id(&chat_lines(&record), 902).is_none() {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        assert_eq!(ui::tickets::test_readiness_generation(&usable.app), 0, "the held window stays unready");
        assert!(Instant::now() < deadline, "the agent's later write never arrived");
        std::thread::sleep(Duration::from_millis(2));
    }
    // It is answered at arrival, before it can queue behind the first write and run once the
    // inbox recovers.
    let arrival = Instant::now() + Duration::from_secs(5);
    let later = loop {
        let lines = chat_lines(&record);
        if let Some(callback) = packaged_callback_id(&lines, 902)
            && let Some(reply) = packaged_reply_for(&lines, &callback)
        {
            break reply;
        }
        assert!(Instant::now() < arrival, "a mapped write that arrived while unready was queued instead of refused");
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(later["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE", "{later}");
    // A witness ref lets the held inbox scan recover, returning the turn's pin.
    let witness = usable.git.resolve("refs/heads/main").unwrap();
    usable.git.text(&["update-ref", "refs/heads/witness", &witness]).unwrap();
    let ready = Instant::now() + Duration::from_secs(15);
    while ui::tickets::test_readiness_generation(&usable.app) == 0 {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
        assert!(Instant::now() < ready, "the recovered inbox never returned the turn's pin");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(ui::tickets::test_readiness_generation(&usable.app), pinned, "the recovered window is the turn's");
    // Release the admitted write; the refused one must never run or ask for approval.
    let before = billing.began();
    let goal_tip = usable.git.resolve("refs/heads/task/goal").unwrap();
    release.send(()).unwrap();
    let answered = Instant::now() + Duration::from_secs(20);
    loop {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
        if let Some(handle) = ui::agent_chat::test_pump_in_app_tools(&mut usable.app) {
            panic!("the refused write asked for approval after the window recovered");
        }
        let lines = chat_lines(&record);
        if let Some(callback) = packaged_callback_id(&lines, 901)
            && packaged_reply_for(&lines, &callback).is_some()
        {
            break;
        }
        assert!(Instant::now() < answered, "the admitted write never answered");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(billing.began(), before, "the refused write opened no billing operation");
    assert_eq!(usable.git.resolve("refs/heads/task/goal").unwrap(), goal_tip, "the refused write changed no ref");
}

#[test]
#[cfg(unix)]
fn a_chat_that_is_not_the_builtin_assistant_gets_no_work_items_route() {
    use ui::agent_chat::backend::{ChatBackend, Event, PromptPart};
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    struct Other;
    impl ChatBackend for Other {
        fn poll(&mut self) -> Vec<Event> { Vec::new() }
        fn prompt(&mut self, _: &[PromptPart]) {}
        fn cancel(&mut self) {}
        fn new_session(&mut self) {}
        fn answer_permission(&mut self, _: u64, _: Option<&str>) {}
        fn authenticate(&mut self, _: &str) {}
        fn shutdown(&mut self, _: bool) {}
    }
    let mut usable = Goal::bare();
    usable.app.preferences.ai_features = true;
    ui::agent_chat::install_test_backend_other(&mut usable.app, Box::new(Other));
    // The page's Open Assistant cannot bind a chat that is not this package's Assistant.
    let receipt = delegate(&mut usable);
    let goal = receipt["item"].as_str().expect("the recorded goal").to_owned();
    let action = auto_open_assistant_action(&mut usable, &goal, None);
    usable.send(action).expect("the auto-open is accepted, then refused for a chat that is not the Assistant");
    for _ in 0..20 {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
    }
    assert!(ui::agent_chat::test_handoff_pending(&usable.app).is_none(),
        "a chat that is not the built-in Assistant gets no hand-off");
    assert!(ui::work_items_session::test_active_binding(&usable.app).is_none(),
        "and no goal is bound to it");
    // Nor does a Work Items call from it reach the window.
    bind_window_goal_on_copy(&mut usable);
    let (billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let before = usable.git.text(&["show-ref"]).unwrap();
    let document = usable.app.session.document_stamp();
    let request = ui::agent_chat::test_packaged_cad_tool(
        &mut usable.app, scope, document, "work_item_create", json!({"kind":"ticket","title":"From another chat"}),
    );
    let refused = super::work_items_record_tests::settle_bridge_tool(&mut usable.app, &usable.ctx, request, Some(true));
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE", "{refused}");
    assert_eq!(billing.began(), 0, "the refused call opened no billing operation");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the refused call wrote nothing");
}

#[test]
#[cfg(unix)]
fn a_person_edit_before_the_assistants_save_arrives_is_not_recorded_for_it() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    let (billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let record = ui::agent_chat::test_install_packaged_chat_save_after_a_pause(&mut usable.app, &usable.ctx);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    bind_window_goal_on_copy(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let before = usable.git.text(&["show-ref"]).unwrap();
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Save where it is".into());
    // The person edits the design after the turn started, before the save the agent asks for.
    usable.app.session.execute("solid.sphere", &json!({"diameter": 2})).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let lines = loop {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        if let Some(handle) = ui::agent_chat::test_pump_in_app_tools(&mut usable.app) {
            ui::agent_chat::approve(&mut usable.app, handle, true);
        }
        let lines = chat_lines(&record);
        if let Some(callback) = packaged_callback_named(&lines, "work_item_save")
            && packaged_reply_for(&lines, callback).is_some()
        {
            break lines;
        }
        assert!(Instant::now() < deadline, "the save the agent asked for never answered");
        std::thread::sleep(Duration::from_millis(2));
    };
    let save = packaged_callback_named(&lines, "work_item_save").expect("the save callback");
    let refused = packaged_reply_for(&lines, save).expect("the save's reply");
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_CHANGED",
        "a save that would carry the person's edit is refused as changed: {refused}");
    assert_eq!(billing.began(), 0, "the refused save opened no billing operation");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the refused save wrote nothing");
    let _ = lines;
}

#[test]
#[cfg(unix)]
fn the_assistants_own_edit_then_its_save_are_recorded_as_the_agent() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    let (billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let record = ui::agent_chat::test_install_packaged_chat_pair(
        &mut usable.app, &usable.ctx,
        "execute", &json!({"command":"solid.sphere","params":{"diameter":2}}),
        "work_item_save", &json!({}),
    );
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    bind_window_goal_on_copy(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let before = usable.git.resolve("refs/heads/task/goal").unwrap();
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Make a sphere and save it".into());
    let deadline = Instant::now() + Duration::from_secs(30);
    let lines = loop {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        if let Some(handle) = ui::agent_chat::test_pump_in_app_tools(&mut usable.app) {
            ui::agent_chat::approve(&mut usable.app, handle, true);
        }
        let lines = chat_lines(&record);
        let callbacks: Vec<&Value> = lines.iter().filter(|line| line["method"] == "_intcad/cad/tool").collect();
        if callbacks.len() == 2 && callbacks.iter().all(|callback| packaged_reply_for(&lines, callback).is_some()) {
            break lines;
        }
        assert!(Instant::now() < deadline, "the turn's calls never finished");
        std::thread::sleep(Duration::from_millis(2));
    };
    let save = packaged_callback_named(&lines, "work_item_save").expect("the save callback");
    let saved = packaged_reply_for(&lines, save).expect("the save's reply");
    assert_ne!(saved["result"]["isError"], true, "the agent's own save is admitted: {saved}");
    assert_eq!(saved["result"]["structuredContent"]["result"]["status"], "recorded", "{saved}");
    let self_actor = usable.state()["workItemsSelfActor"]["agent"].clone();
    assert!(self_actor.is_string(), "the fixture names the Assistant: {}", usable.state()["workItemsSelfActor"]);
    assert_eq!(saved["result"]["structuredContent"]["result"]["actor"], self_actor,
        "the Assistant's save result names the agent acting for the account: {saved}");
    let page = usable.state();
    assert_eq!(page["workItemsRecord"]["status"], "recorded", "{page}");
    assert_eq!(page["workItemsRecord"]["actor"], self_actor,
        "the Tickets record line names the agent acting for the account: {page}");
    assert_ne!(page["workItemsRecord"]["actor"], page["workItemsSelfActor"]["human"],
        "the Assistant's save is not the person's own: {page}");
    assert_ne!(usable.git.resolve("refs/heads/task/goal").unwrap(), before, "the save recorded the agent's design");
    assert_eq!(billing.began(), 2, "the agent's own edit and its save each opened one billing operation");
    let tip = usable.git.resolve("refs/heads/task/goal").unwrap();
    let message = usable.git.text(&["show", "-s", "--format=%B", &tip]).unwrap();
    let actor = intcad_project::work_items::actor::actor_of_commit(&message).unwrap();
    assert_eq!(actor.agent.as_deref(), Some("fixture-agent"),
        "the save is recorded as the agent the window names for the Assistant: {message}");
}

#[test]
#[cfg(unix)]
fn the_handoff_names_the_bound_goal_to_the_model_only() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::bare();
    usable.app.preferences.ai_features = true;
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let record = ui::agent_chat::test_install_packaged_chat_reading_twice(&mut usable.app, &usable.ctx);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    let receipt = delegate(&mut usable);
    let goal = receipt["item"].as_str().expect("the recorded goal").to_owned();
    let action = auto_open_assistant_action(&mut usable, &goal, None);
    usable.send(action).unwrap();
    await_preset(&mut usable);
    let prompt = packaged_prompt(&chat_lines(&record), 0);
    let text = prompt["params"]["prompt"][0]["text"].as_str().unwrap_or_default();
    assert!(text.contains("Work Items goal"), "the first turn is told which goal it is on: {text}");
    assert!(text.contains(&goal), "the context names the id the Work Items tools take: {text}");
    assert!(text.contains("G01"), "and the goal's key: {text}");
    let words: Vec<String> = usable.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::User { text, .. } => Some(text.clone()),
        _ => None,
    }).collect();
    assert!(words.iter().all(|words| !words.contains(&goal) && !words.contains("Work Items goal")),
        "the person's own bubble stays plain: {words:?}");
}

#[test]
#[cfg(unix)]
fn the_bound_goal_is_marked_in_the_list() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    bind_window_goal_on_copy(&mut usable);
    let (_, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let document = usable.app.session.document_stamp();
    let listed = ui::agent_chat::test_packaged_cad_tool(&mut usable.app, scope, document, "work_item_list", json!({}));
    let listed = settle_bridge_tool(&mut usable.app, &usable.ctx, listed, None);
    assert_ne!(listed["result"]["isError"], true, "{listed}");
    let items = listed["result"]["structuredContent"]["items"].as_array().expect("the list");
    let bound = items.iter().find(|item| item["id"] == "goal").expect("the bound goal is listed");
    assert_eq!(bound["bound"], true, "the list marks the goal the chat is bound to: {listed}");
}

#[test]
#[cfg(unix)]
fn the_packaged_prompt_names_only_offered_tools() {
    // The real session/new payload, with the real Tickets block, as the packaged child records it.
    let chat = ui::agent_chat::test_packaged_session_new(Some(ui::tickets::TICKETS_BLOCK), false, true);
    let offered = packaged_tool_names(&chat);
    assert!(offered.iter().any(|name| name == "work_item_list"), "{offered:?}");
    let note = chat["params"]["systemPrompt"]["content"][0]["text"].as_str()
        .or_else(|| chat["params"]["_meta"]["systemPrompt"]["append"].as_str())
        .unwrap_or_default();
    assert!(note.contains("## Tickets"), "the recorded payload carries the real block: {}", chat["params"]);
    for name in note.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        let named = name.starts_with("ticket_") || name.starts_with("goal_") || name.starts_with("work_item_");
        assert!(!named || offered.iter().any(|tool| tool == name),
            "the session/new note names `{name}`, which this session was not offered: {offered:?}");
    }
    // And the turn's model-only state names no tool either.
    assert!(!ui::tickets::STATE_OPENS.contains("ticket_") && !ui::tickets::STATE_CLOSES.contains("ticket_"));
}

#[test]
#[cfg(unix)]
fn the_assistant_label_is_pinned_at_binding() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    let (_, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let record = ui::agent_chat::test_install_packaged_chat_plan(&mut usable.app, &usable.ctx, &[
        (100, "work_item_create", json!({"kind":"ticket","title":"Pinned label ticket"})),
    ]);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    let first = bind_window_goal_on_copy(&mut usable);
    ui::work_items_session::end(&mut usable.app, &first).unwrap();
    // The binding pins one validated label, cut to the contribution rule's 64 characters.
    let long = "A very long Assistant display name that goes on and on and must not break the copy label at all";
    ui::tickets::set_host_agent(&mut usable.app, Some(long));
    ui::work_items_session::bind(&mut usable.app, "goal").unwrap();
    ui::tickets::set_host_agent(&mut usable.app, Some("Renamed Later"));
    settle_ready_window(&mut usable);
    let pin = ui::tickets::pin_readiness_generation(&mut usable.app);
    assert_ne!(pin, 0, "the window is ready for the turn");
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Make a ticket".into());
    let turn = plan_turn(&mut usable, &record, 0);
    let created = settle_plan_call(&mut usable, &record, 901, &turn);
    assert_ne!(created["result"]["isError"], true, "{created}");
    let version = created["result"]["structuredContent"]["version"].as_str().expect("the ticket's version");
    let message = usable.git.text(&["show", "-s", "--format=%B", version]).unwrap();
    let actor = intcad_project::work_items::actor::actor_of_commit(&message).unwrap();
    let expected: String = long.chars().take(64).collect::<String>().trim().to_owned();
    assert_eq!(actor.agent.as_deref(), Some(expected.as_str()),
        "the actor label is the one pinned at binding, not recomputed per call: {message}");
}

#[test]
#[cfg(unix)]
fn one_turn_starts_a_copy_edits_saves_then_reads_and_writes_are_admitted() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    usable.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let (billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    // A ticket under the goal, made through the Assistant's own tool before the hand-off turn.
    let binding = bind_window_goal_on_copy(&mut usable);
    let scope = intcad_entitlement::AuthenticatedHostScope::new(
        intcad_entitlement::AccountId::new("alice"), intcad_entitlement::InstallationId::new("fixture"),
        intcad_entitlement::HostSessionBinding::new("save-session"),
    );
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let document = usable.app.session.document_stamp();
    let created = ui::agent_chat::test_packaged_cad_tool(
        &mut usable.app, scope, document, "work_item_create", json!({"kind":"ticket","title":"Work in a copy"}),
    );
    let created = settle_bridge_tool(&mut usable.app, &usable.ctx, created, Some(true));
    let ticket = created["result"]["structuredContent"]["item"]["id"].as_str().expect("the ticket").to_owned();
    ui::work_items_session::end(&mut usable.app, &binding).unwrap();
    // One Assistant turn works the ticket through its copy, edits, saves, then reads and writes.
    let record = ui::agent_chat::test_install_packaged_chat_plan(&mut usable.app, &usable.ctx, &[
        (100, "work_item_start_contribution", json!({"item": ticket})),
        (300, "execute", json!({"command":"solid.sphere","params":{"diameter":2}})),
        (4000, "work_item_save", json!({})),
        (500, "work_item_list", json!({})),
        (200, "work_item_create", json!({"kind":"ticket","title":"After the save"})),
    ]);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    ui::work_items_session::bind(&mut usable.app, "goal").unwrap();
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let before = billing.began();
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Do the ticket in its copy".into());
    let turn = plan_turn(&mut usable, &record, 0);
    let started = settle_plan_call(&mut usable, &record, 901, &turn);
    assert_ne!(started["result"]["isError"], true, "the copy starts: {started}");
    let saved = settle_plan_call(&mut usable, &record, 903, &turn);
    assert_ne!(saved["result"]["isError"], true, "the save in the copy is admitted: {saved}");
    assert_eq!(saved["result"]["structuredContent"]["result"]["status"], "recorded", "{saved}");
    let listed = settle_plan_call(&mut usable, &record, 904, &turn);
    assert_ne!(listed["result"]["isError"], true, "a read after the save is admitted in the same turn: {listed}");
    let wrote = settle_plan_call(&mut usable, &record, 905, &turn);
    assert_ne!(wrote["result"]["isError"], true, "a write after the save is admitted in the same turn: {wrote}");
    let version = wrote["result"]["structuredContent"]["version"].as_str().expect("the second ticket's version");
    let message = usable.git.text(&["show", "-s", "--format=%B", version]).unwrap();
    let actor = intcad_project::work_items::actor::actor_of_commit(&message).unwrap();
    assert_eq!(actor.agent.as_deref(), Some("fixture-agent"), "the later write is recorded as the agent: {message}");
    assert!(billing.began() > before);
}

#[test]
#[cfg(unix)]
fn a_person_edit_after_the_save_refuses_the_turns_later_write() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    usable.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let (_, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let binding = bind_window_goal_on_copy(&mut usable);
    let scope = intcad_entitlement::AuthenticatedHostScope::new(
        intcad_entitlement::AccountId::new("alice"), intcad_entitlement::InstallationId::new("fixture"),
        intcad_entitlement::HostSessionBinding::new("save-session"),
    );
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let document = usable.app.session.document_stamp();
    let created = ui::agent_chat::test_packaged_cad_tool(
        &mut usable.app, scope, document, "work_item_create", json!({"kind":"ticket","title":"Work in a copy"}),
    );
    let created = settle_bridge_tool(&mut usable.app, &usable.ctx, created, Some(true));
    let ticket = created["result"]["structuredContent"]["item"]["id"].as_str().expect("the ticket").to_owned();
    ui::work_items_session::end(&mut usable.app, &binding).unwrap();
    let record = ui::agent_chat::test_install_packaged_chat_plan(&mut usable.app, &usable.ctx, &[
        (100, "work_item_start_contribution", json!({"item": ticket})),
        (300, "execute", json!({"command":"solid.sphere","params":{"diameter":2}})),
        (4000, "work_item_save", json!({})),
        (4000, "work_item_create", json!({"kind":"ticket","title":"After the person edit"})),
    ]);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    ui::work_items_session::bind(&mut usable.app, "goal").unwrap();
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Do the ticket in its copy".into());
    let turn = plan_turn(&mut usable, &record, 0);
    let started = settle_plan_call(&mut usable, &record, 901, &turn);
    assert_ne!(started["result"]["isError"], true, "the copy starts: {started}");
    let saved = settle_plan_call(&mut usable, &record, 903, &turn);
    assert_eq!(saved["result"]["structuredContent"]["result"]["status"], "recorded", "{saved}");
    // The person edits the copy before the agent's next call arrives.
    usable.app.session.execute("solid.sphere", &json!({"diameter": 3})).unwrap();
    let before = usable.git.text(&["show-ref"]).unwrap();
    let refused = settle_plan_call(&mut usable, &record, 904, &turn);
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_CHANGED",
        "a write after the person's edit is refused: {refused}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the refused write wrote nothing");
}

#[test]
#[cfg(unix)]
fn a_long_assistant_label_is_cut_to_a_valid_one() {
    let mut usable = Goal::new();
    let long = "A very long Assistant display name that goes on and on: it must not break the copy label";
    ui::tickets::set_host_agent(&mut usable.app, Some(long));
    let label = ui::agent_chat::test_work_actor_name(&usable.app);
    assert!(label.chars().count() <= 64, "the contribution label takes at most 64 characters: {label:?}");
    assert!(!label.contains(':') && !label.chars().any(char::is_control), "{label:?}");
    assert!(!label.trim().is_empty());
}

/// Wait for the prompt at `index` in the record, and return the cadTurn it carries.
#[cfg(unix)]
fn plan_turn(usable: &mut Goal, record: &std::path::Path, index: usize) -> String {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        let lines = chat_lines(record);
        if let Some(turn) = lines.iter().filter(|line| line["method"] == "session/prompt").nth(index)
            .and_then(|prompt| prompt["params"]["_meta"]["intcad"]["cadTurn"].as_str())
        {
            return turn.to_owned();
        }
        assert!(Instant::now() < deadline, "the prompt never appeared in the record");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Drive the packaged turn until the callback `id` of `turn` (the prompt's cadTurn) answered.
#[cfg(unix)]
fn settle_plan_call(usable: &mut Goal, record: &std::path::Path, id: u64, turn: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
        if let Some(handle) = ui::agent_chat::test_pump_in_app_tools(&mut usable.app) {
            ui::agent_chat::approve(&mut usable.app, handle, true);
        }
        if deadline.saturating_duration_since(Instant::now()).as_secs() % 5 == 0 && deadline.saturating_duration_since(Instant::now()).as_millis() % 100 < 10 {
        }
        let lines = chat_lines(record);
        if let Some(callback) = lines.iter().find(|line| {
            line["method"] == "_intcad/cad/tool" && line["id"] == id && line["params"]["turn"] == turn
        })
            && let Some(reply) = packaged_reply_for(&lines, callback)
        {
            return reply;
        }
        assert!(Instant::now() < deadline, "the planned call {id} never answered");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
#[cfg(unix)]
fn a_person_edit_then_a_read_only_inspection_does_not_move_the_pin() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    usable.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let record = ui::agent_chat::test_install_packaged_chat_plan(&mut usable.app, &usable.ctx, &[
        (600, "execute", json!({"command":"inspect.measure","params":{}})),
        (400, "work_item_save", json!({})),
    ]);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    bind_window_goal_on_copy(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let before = usable.git.text(&["show-ref"]).unwrap();
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Look, then save".into());
    // The turn has started on the design as it was; the person edits before the agent's read-only
    // inspection arrives.
    let turn = plan_turn(&mut usable, &record, 0);
    usable.app.session.execute("solid.sphere", &json!({"diameter": 2})).unwrap();
    let refused = settle_plan_call(&mut usable, &record, 902, &turn);
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_CHANGED",
        "a read-only inspection never adopts the person's revision: {refused}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the refused save wrote nothing");
}

#[test]
#[cfg(unix)]
fn a_refused_save_stays_refused_after_a_ui_poll_and_a_retry() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    usable.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let record = ui::agent_chat::test_install_packaged_chat_plan(&mut usable.app, &usable.ctx, &[
        (500, "work_item_save", json!({})),
        (1500, "work_item_save", json!({})),
    ]);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    bind_window_goal_on_copy(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let before = usable.git.text(&["show-ref"]).unwrap();
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Save it twice".into());
    let turn = plan_turn(&mut usable, &record, 0);
    usable.app.session.execute("solid.sphere", &json!({"diameter": 2})).unwrap();
    let first = settle_plan_call(&mut usable, &record, 901, &turn);
    assert_eq!(first["result"]["structuredContent"]["errorDetails"]["code"], "WORK_CHANGED", "{first}");
    // The window polls its design and its inbox between the two saves.
    for _ in 0..30 {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
        std::thread::sleep(Duration::from_millis(2));
    }
    let retry = settle_plan_call(&mut usable, &record, 902, &turn);
    assert_eq!(retry["result"]["structuredContent"]["errorDetails"]["code"], "WORK_CHANGED",
        "a same-turn retry after a refusal still refuses: {retry}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "neither save wrote anything");
}

#[test]
#[cfg(unix)]
fn the_assistants_own_edits_with_one_failure_then_save_are_recorded() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    usable.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let record = ui::agent_chat::test_install_packaged_chat_plan(&mut usable.app, &usable.ctx, &[
        (200, "execute", json!({"command":"solid.sphere","params":{"diameter":2}})),
        (100, "execute", json!({"command":"solid.nonexistent","params":{}})),
        (100, "execute", json!({"command":"solid.box","params":{"length":3,"width":4,"height":5}})),
        (300, "work_item_save", json!({})),
    ]);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    bind_window_goal_on_copy(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let before = usable.git.resolve("refs/heads/task/goal").unwrap();
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Build two shapes, then save".into());
    let turn = plan_turn(&mut usable, &record, 0);
    let saved = settle_plan_call(&mut usable, &record, 904, &turn);
    assert_ne!(saved["result"]["isError"], true, "the agent's own edits then a save are admitted: {saved}");
    assert_eq!(saved["result"]["structuredContent"]["result"]["status"], "recorded", "{saved}");
    assert_ne!(usable.git.resolve("refs/heads/task/goal").unwrap(), before, "the save recorded the agent's design");
    let tip = usable.git.resolve("refs/heads/task/goal").unwrap();
    let message = usable.git.text(&["show", "-s", "--format=%B", &tip]).unwrap();
    let actor = intcad_project::work_items::actor::actor_of_commit(&message).unwrap();
    assert_eq!(actor.agent.as_deref(), Some("fixture-agent"), "{message}");
}

#[test]
#[cfg(unix)]
fn the_next_turn_re_pins_after_a_persons_edit() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    usable.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let record = ui::agent_chat::test_install_packaged_chat_plan(&mut usable.app, &usable.ctx, &[
        (700, "work_item_save", json!({})),
    ]);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    bind_window_goal_on_copy(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let before = usable.git.text(&["show-ref"]).unwrap();
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Save where it is".into());
    let turn_one = plan_turn(&mut usable, &record, 0);
    usable.app.session.execute("solid.sphere", &json!({"diameter": 2})).unwrap();
    let refused = settle_plan_call(&mut usable, &record, 901, &turn_one);
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_CHANGED", "{refused}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the first turn's save wrote nothing");
    // A new turn starts on the design as it is now, so its save records the agent's own design.
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Now save it".into());
    let turn_two = plan_turn(&mut usable, &record, 1);
    let saved = settle_plan_call(&mut usable, &record, 1001, &turn_two);
    assert_ne!(saved["result"]["isError"], true, "the next turn's save is admitted: {saved}");
    assert_eq!(saved["result"]["structuredContent"]["result"]["status"], "recorded", "{saved}");
    assert_ne!(usable.git.text(&["show-ref"]).unwrap(), before, "the next turn recorded");
}

/// The ticket made through the Assistant's own tool before a turn, so a turn can work it.
#[cfg(unix)]
fn assistant_made_ticket(usable: &mut Goal, title: &str) -> String {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let _ = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let scope = intcad_entitlement::AuthenticatedHostScope::new(
        intcad_entitlement::AccountId::new("alice"), intcad_entitlement::InstallationId::new("fixture"),
        intcad_entitlement::HostSessionBinding::new("save-session"),
    );
    let document = usable.app.session.document_stamp();
    let created = ui::agent_chat::test_packaged_cad_tool(
        &mut usable.app, scope, document, "work_item_create", json!({"kind":"ticket","title": title}),
    );
    let created = settle_bridge_tool(&mut usable.app, &usable.ctx, created, Some(true));
    created["result"]["structuredContent"]["item"]["id"].as_str().expect("the ticket").to_owned()
}

#[test]
#[cfg(unix)]
fn a_person_edit_while_the_save_records_is_not_recorded_by_the_assistant() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    usable.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let _ = settle_bridge_tool;
    let record = ui::agent_chat::test_install_packaged_chat_plan(&mut usable.app, &usable.ctx, &[
        (100, "execute", json!({"command":"solid.sphere","params":{"diameter":2}})),
        (200, "work_item_save", json!({})),
        (300, "work_item_save", json!({})),
    ]);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    bind_window_goal_on_copy(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    // Park the record worker of the save: the disk save is adopted, recording is outstanding.
    let (entered_tx, entered_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    ui::save_job::test_record_worker_hooks(move || { let _ = entered_tx.send(()); let _ = release_rx.recv(); }, || {});
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Edit and save".into());
    let turn = plan_turn(&mut usable, &record, 0);
    let edited = settle_plan_call(&mut usable, &record, 901, &turn);
    assert_ne!(edited["result"]["isError"], true, "{edited}");
    // Approve and run the save until its recording is outstanding.
    let deadline = Instant::now() + Duration::from_secs(30);
    while entered_rx.try_recv().is_err() {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
        if let Some(handle) = ui::agent_chat::test_pump_in_app_tools(&mut usable.app) {
            ui::agent_chat::approve(&mut usable.app, handle, true);
        }
        assert!(Instant::now() < deadline, "the save never reached its recording");
        std::thread::sleep(Duration::from_millis(2));
    }
    // The person edits while the save's recording is still outstanding.
    usable.app.session.execute("solid.sphere", &json!({"diameter": 3})).unwrap();
    release_tx.send(()).unwrap();
    let saved = settle_plan_call(&mut usable, &record, 902, &turn);
    assert!(matches!(saved["result"]["structuredContent"]["result"]["status"].as_str(),
        Some("recorded" | "earlierVersionRecorded")), "the save recorded the design it saved: {saved}");
    let before = usable.git.text(&["show-ref"]).unwrap();
    // The later save still starts from the design the Assistant's own save left, not the edit.
    let later = settle_plan_call(&mut usable, &record, 903, &turn);
    assert_eq!(later["result"]["structuredContent"]["errorDetails"]["code"], "WORK_CHANGED",
        "the person's edit during recording is never recorded by the later save: {later}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the refused save wrote nothing");
}

#[test]
#[cfg(unix)]
fn a_revoked_turn_is_not_revived_by_its_own_copy_readiness() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let binding = bind_window_goal_on_copy(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let ticket = assistant_made_ticket(&mut usable, "Work in a copy");
    ui::work_items_session::end(&mut usable.app, &binding).unwrap();
    let record = ui::agent_chat::test_install_packaged_chat_plan(&mut usable.app, &usable.ctx, &[
        (100, "work_item_start_contribution", json!({"item": ticket})),
        (3000, "work_item_save", json!({})),
    ]);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    ui::work_items_session::bind(&mut usable.app, "goal").unwrap();
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Start the copy".into());
    let turn = plan_turn(&mut usable, &record, 0);
    let started = settle_plan_call(&mut usable, &record, 901, &turn);
    assert_ne!(started["result"]["isError"], true, "{started}");
    // The copy opened and waits for its window; the person closes and reopens Tickets meanwhile:
    // the revocation of the old turn stands, its own copy readiness does not revive it.
    ui::tickets::page_closed(&mut usable.app);
    usable.app.logic(&usable.ctx);
    ui::tickets::page_reopened(&mut usable.app);
    ui::tickets::goal_page_reset(&mut usable.app, true);
    settle_ready_window(&mut usable);
    let before = usable.git.text(&["show-ref"]).unwrap();
    let later = settle_plan_call(&mut usable, &record, 902, &turn);
    assert_eq!(later["result"]["structuredContent"]["errorDetails"]["code"], "WORK_NOT_AVAILABLE",
        "the old turn stays refused after its admission was revoked: {later}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the refused save wrote nothing");
}

#[test]
#[cfg(unix)]
fn an_account_change_after_the_copy_open_keeps_the_old_turn_refused() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let binding = bind_window_goal_on_copy(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let ticket = assistant_made_ticket(&mut usable, "Work in a copy");
    ui::work_items_session::end(&mut usable.app, &binding).unwrap();
    let record = ui::agent_chat::test_install_packaged_chat_plan(&mut usable.app, &usable.ctx, &[
        (100, "work_item_start_contribution", json!({"item": ticket})),
        (3000, "work_item_save", json!({})),
    ]);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    ui::work_items_session::bind(&mut usable.app, "goal").unwrap();
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Start the copy".into());
    let turn = plan_turn(&mut usable, &record, 0);
    let started = settle_plan_call(&mut usable, &record, 901, &turn);
    assert_ne!(started["result"]["isError"], true, "{started}");
    usable.app.account = ui::account::State::with_port(Box::new(Account::signed_in("bob")));
    ui::tickets::test_account_changed(&mut usable.app);
    ui::tickets::pass_host(&mut usable.app);
    settle_ready_window(&mut usable);
    let before = usable.git.text(&["show-ref"]).unwrap();
    let later = settle_plan_call(&mut usable, &record, 902, &turn);
    assert!(!later["result"]["structuredContent"]["ok"].as_bool().unwrap_or(false),
        "another account never revives the old turn: {later}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "the refused save wrote nothing");
}

#[test]
#[cfg(unix)]
fn a_blocked_switch_reports_the_design_as_not_opened() {
    let mut usable = Goal::new();
    let (finish_save, save_parked) = std::sync::mpsc::channel();
    ui::save_job::test_before_save(move || { let _ = save_parked.recv(); });
    assert!(ui::save_job::start(&mut usable.app, "file.save", json!({})));
    assert!(usable.app.file_picker_busy(), "the save holds the window");
    let other = Session::default();
    let opened = ui::documents::open_tab(&mut usable.app, other);
    assert!(opened.is_err(), "a switch blocked by a busy window is reported as not opened: {opened:?}");
    finish_save.send(()).unwrap();
    ui::save_job::tick(&mut usable.app, true);
}


#[test]
#[cfg(unix)]
fn an_explicit_matching_precondition_advances_the_pin() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    usable.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let binding = bind_window_goal_on_copy(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let _ = binding;
    let args = std::env::temp_dir().join(format!("intcad-explicit-{}-{}.json", std::process::id(), "matching"));
    let record = ui::agent_chat::test_install_packaged_chat_explicit_then_save(&mut usable.app, &usable.ctx, &args);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    ui::work_items_session::bind(&mut usable.app, "goal").unwrap();
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Edit with the stamp you were given, then save".into());
    let turn = plan_turn(&mut usable, &record, 0);
    // The explicit precondition names the turn's own pinned revision.
    let stamp = usable.app.session.document_stamp();
    std::fs::write(&args, json!({
        "command":"solid.sphere","params":{"diameter":2},
        "expectedDocument":{"documentId":stamp.document_id,"revision":stamp.revision.to_string()},
    }).to_string()).unwrap();
    let edited = settle_plan_call(&mut usable, &record, 901, &turn);
    assert_ne!(edited["result"]["isError"], true, "{edited}");
    let saved = settle_plan_call(&mut usable, &record, 902, &turn);
    assert_ne!(saved["result"]["isError"], true, "the save after the Assistant's own explicit-precondition edit is admitted: {saved}");
    assert_eq!(saved["result"]["structuredContent"]["result"]["status"], "recorded", "{saved}");
    let tip = usable.git.resolve("refs/heads/task/goal").unwrap();
    let message = usable.git.text(&["show", "-s", "--format=%B", &tip]).unwrap();
    let actor = intcad_project::work_items::actor::actor_of_commit(&message).unwrap();
    assert_eq!(actor.agent.as_deref(), Some("fixture-agent"), "recorded as the agent: {message}");
    let _ = std::fs::remove_file(&args);
}

#[test]
#[cfg(unix)]
fn an_explicit_person_revision_never_advances_the_pin() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    usable.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let binding = bind_window_goal_on_copy(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let _ = binding;
    let args = std::env::temp_dir().join(format!("intcad-explicit-{}-{}.json", std::process::id(), "person"));
    let record = ui::agent_chat::test_install_packaged_chat_explicit_then_save(&mut usable.app, &usable.ctx, &args);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    ui::work_items_session::bind(&mut usable.app, "goal").unwrap();
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Edit on the newer design".into());
    let turn = plan_turn(&mut usable, &record, 0);
    // The person edits: the explicit precondition names this newer revision, not the turn pin.
    usable.app.session.execute("solid.sphere", &json!({"diameter": 3})).unwrap();
    let newer = usable.app.session.document_stamp();
    std::fs::write(&args, json!({
        "command":"solid.sphere","params":{"diameter":2},
        "expectedDocument":{"documentId":newer.document_id,"revision":newer.revision.to_string()},
    }).to_string()).unwrap();
    let edited = settle_plan_call(&mut usable, &record, 901, &turn);
    assert_ne!(edited["result"]["isError"], true, "the explicit-precondition edit ran on that revision: {edited}");
    let before = usable.git.text(&["show-ref"]).unwrap();
    let saved = settle_plan_call(&mut usable, &record, 902, &turn);
    assert_eq!(saved["result"]["structuredContent"]["errorDetails"]["code"], "WORK_CHANGED",
        "the person's newer revision never becomes the turn's pin: {saved}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), before, "nothing was recorded");
    let _ = std::fs::remove_file(&args);
}

/// The app's one refusal for a switch the window cannot make now.
#[cfg(unix)]
fn busy_words() -> String {
    ui::i18n::tr_reading("ui.window_work_action_busy").to_owned()
}

#[test]
#[cfg(unix)]
fn a_blocked_switch_from_the_files_path_opens_no_tab_and_says_so_plainly() {
    let mut usable = Goal::new();
    let other = usable.root.join("Other.sc");
    std::fs::copy(usable.root.join("Box.sc"), &other).unwrap();
    let tabs = ui::documents::open_sessions(&usable.app).len();
    let active = usable.app.session.path.clone();
    let uid = usable.app.session.uid;
    // A save holds the window while the Files open of the other design loads.
    let (finish_save, save_parked) = std::sync::mpsc::channel();
    ui::save_job::test_before_save(move || { let _ = save_parked.recv(); });
    assert!(ui::save_job::start(&mut usable.app, "file.save", json!({})));
    ui::tickets::test_open_design(&mut usable.app, &other);
    let deadline = Instant::now() + Duration::from_secs(15);
    while !usable.app.file_load.idle() {
        usable.app.logic(&usable.ctx);
        assert!(Instant::now() < deadline, "the load did not finish");
        std::thread::sleep(Duration::from_millis(2));
    }
    usable.app.logic(&usable.ctx);
    assert_eq!(ui::documents::open_sessions(&usable.app).len(), tabs, "no tab was inserted for a blocked switch");
    assert_eq!(usable.app.session.uid, uid, "the active design stayed as it was");
    assert_eq!(usable.app.session.path, active, "the active design stayed as it was");
    let (text, error) = usable.app.status.as_ref().map(|(text, _, error)| (text.clone(), *error)).expect("a refusal is shown");
    assert_eq!(text, busy_words(), "the refusal carries the app's localized busy words");
    assert!(error, "shown as a refusal, not a success");
    assert!(!text.contains("done"), "no success for a design that did not open: {text}");
    finish_save.send(()).unwrap();
    ui::save_job::tick(&mut usable.app, true);
}

#[test]
#[cfg(unix)]
fn a_delivery_reload_while_the_switch_is_blocked_opens_nothing() {
    let mut usable = Goal::new();
    let box_path = usable.root.join("Box.sc");
    let box_text = box_path.to_string_lossy().into_owned();
    // Another design, outside this project, is open to stay active after the stale tab closes.
    let other = std::env::temp_dir().join(format!("intcad-delivery-reload-{}-{}.sc", std::process::id(), 1));
    let mut other_session = Session::default();
    other_session.execute("solid.sphere", &json!({"diameter": 2})).unwrap();
    other_session.path = Some(other.to_string_lossy().into_owned());
    ui::documents::open_tab(&mut usable.app, other_session).unwrap();
    // The delivery installs a new Box.sc; Box.sc is open and dirty, so its reload asks first.
    ui::documents::test_switch(&mut usable.app, 0);
    // A delivery notice is recorded and must stay truthful across the blocked reload.
    ui::tickets::test_write_notice(&mut usable.app, "deliver", "recorded");
    usable.app.session.execute("solid.sphere", &json!({"diameter": 5})).unwrap();
    ui::tickets::test_reload_after_delivery(&mut usable.app, std::slice::from_ref(&box_text));
    ui::documents::test_switch(&mut usable.app, 1);
    let other_uid = usable.app.session.uid;
    let other_path = usable.app.session.path.clone();
    for _ in 0..5 {
        usable.app.logic(&usable.ctx);
        ui::tickets::tick(&mut usable.app);
    }
    let notice_before = usable.state()["workItemsNotice"].clone();
    assert_eq!(ui::tickets::test_reload_queue(&usable.app).len(), 1, "the delivery reload asks first");
    // The person discards; the stale Box.sc tab closes and its reload starts. A prompt for
    // another design changed on disk holds the window before the reloaded design is adopted.
    ui::tickets::test_answer_reload(&mut usable.app, true);
    let tabs = ui::documents::open_sessions(&usable.app).len();
    usable.app.disk_prompt = true;
    let deadline = Instant::now() + Duration::from_secs(15);
    while !usable.app.file_load.idle() {
        usable.app.logic(&usable.ctx);
        assert!(Instant::now() < deadline, "the reload did not finish");
        std::thread::sleep(Duration::from_millis(2));
    }
    usable.app.logic(&usable.ctx);
    assert_eq!(ui::documents::open_sessions(&usable.app).len(), tabs,
        "the reloaded design opened no tab while the switch was blocked");
    assert_eq!(usable.app.session.uid, other_uid, "the active design stayed as it was");
    assert_eq!(usable.app.session.path, other_path, "the active design stayed as it was");
    let (text, error) = usable.app.status.as_ref().map(|(text, _, error)| (text.clone(), *error)).expect("a refusal is shown");
    assert_eq!(text, dialog_words(), "the refusal explains the waiting disk-change prompt");
    assert!(error, "shown as a refusal, not a success");
    assert_eq!(usable.state()["workItemsNotice"], notice_before, "the delivery's own notice stays truthful");
    usable.app.disk_prompt = false;
    let _ = std::fs::remove_file(&other);
}

#[test]
#[cfg(unix)]
fn a_blocked_contribution_copy_open_leaves_no_tab_and_keeps_the_turn_working() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let binding = bind_window_goal_on_copy(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let ticket = assistant_made_ticket(&mut usable, "Work in a copy");
    ui::work_items_session::end(&mut usable.app, &binding).unwrap();
    let record = ui::agent_chat::test_install_packaged_chat_plan(&mut usable.app, &usable.ctx, &[
        (100, "work_item_start_contribution", json!({"item": ticket})),
        (3000, "work_item_create", json!({"kind":"ticket","title":"After the blocked copy"})),
    ]);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    ui::work_items_session::bind(&mut usable.app, "goal").unwrap();
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let tabs = ui::documents::open_sessions(&usable.app).len();
    let design_before = usable.app.session.path.clone();
    let (reached_tx, reached_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    ui::work_items_session::dispatch::test_pause_next_worker(&usable.root, reached_tx, release_rx);
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Start the copy".into());
    let turn = plan_turn(&mut usable, &record, 0);
    // Approve the copy call; its worker waits before writing while a save holds the window.
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut approved = false;
    while reached_rx.try_recv().is_err() {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        if let Some(handle) = ui::agent_chat::test_pump_in_app_tools(&mut usable.app) {
            assert!(!approved, "one approval for the copy call");
            ui::agent_chat::approve(&mut usable.app, handle, true);
            approved = true;
        }
        assert!(Instant::now() < deadline, "the copy worker never started");
        std::thread::sleep(Duration::from_millis(2));
    }
    // A prompt for a design changed on disk holds the window while the copy opens.
    usable.app.disk_prompt = true;
    release_tx.send(()).unwrap();
    let blocked = settle_plan_call(&mut usable, &record, 901, &turn);
    assert_ne!(blocked["result"]["isError"], true, "{blocked}");
    let status = blocked["result"]["structuredContent"]["status"].as_str();
    assert_eq!(status, Some("created_not_opened"), "a blocked switch is reported as not opened: {blocked}");
    let message = blocked["result"]["structuredContent"]["message"].as_str().unwrap_or_default();
    assert_eq!(message, ui::i18n::tr_reading("ui.window_work_contribution_created_not_opened"),
        "the plain words say the copy could not be opened now and can be retried: {blocked}");
    assert_eq!(ui::documents::open_sessions(&usable.app).len(), tabs, "no copy tab was inserted");
    assert_eq!(usable.app.session.path, design_before, "the window stayed on its design");
    usable.app.disk_prompt = false;
    // The turn is unaffected: its later Work Items call is admitted and recorded as the agent.
    let wrote = settle_plan_call(&mut usable, &record, 902, &turn);
    assert_ne!(wrote["result"]["isError"], true, "the turn's later call is admitted: {wrote}");
    let version = wrote["result"]["structuredContent"]["version"].as_str().expect("the ticket's version");
    let text = usable.git.text(&["show", "-s", "--format=%B", version]).unwrap();
    let actor = intcad_project::work_items::actor::actor_of_commit(&text).unwrap();
    assert_eq!(actor.agent.as_deref(), Some("fixture-agent"), "{text}");
}


/// The plain words for a dialog or disk-change prompt that waits for the person.
#[cfg(unix)]
fn dialog_words() -> String {
    ui::i18n::tr_reading("render.ribbon_finish_dialog").to_owned()
}

#[cfg(unix)]
fn control_engine_execute(usable: &mut Goal, command: &str, params: Value) -> Value {
    let (mut req, _reply) = ui::control::ControlRequest::trusted_gui(
        "engine.execute", json!({"command": command, "params": params}));
    match ui::control::handle(&mut usable.app, &usable.ctx, &mut req) {
        ui::control::Outcome::Done(reply) => reply,
        ui::control::Outcome::Screenshot { .. } => panic!("engine.execute answered with a screenshot"),
    }
}

#[cfg(unix)]
fn write_other_design(usable: &Goal) -> PathBuf {
    let other = usable.root.join("Other.sc");
    let mut session = Session::default();
    session.execute("solid.sphere", &json!({"diameter": 7})).unwrap();
    std::fs::write(&other, solidcraft_engine::io::write_design(&session.doc)).unwrap();
    other
}

#[test]
#[cfg(unix)]
fn a_refused_control_doc_open_changes_nothing_and_says_the_dialog_words() {
    let mut usable = Goal::new();
    let other = write_other_design(&usable);
    let revision = usable.app.session.design_revision();
    let uid = usable.app.session.uid;
    let path = usable.app.session.path.clone();
    let tabs = ui::documents::open_sessions(&usable.app).len();
    usable.app.disk_prompt = true;
    let reply = control_engine_execute(&mut usable, "doc.open", json!({"path": other.to_string_lossy()}));
    assert_eq!(reply["ok"], false, "a blocked doc.open is refused: {reply}");
    assert_eq!(reply["error"], dialog_words(), "the refusal explains the waiting prompt: {reply}");
    assert_eq!(usable.app.session.uid, uid, "the active design stayed as it was");
    assert_eq!(usable.app.session.path, path, "the active design stayed as it was");
    assert_eq!(usable.app.session.design_revision(), revision, "the previous design was not changed");
    assert_eq!(ui::documents::open_sessions(&usable.app).len(), tabs, "no tab was opened");
    usable.app.disk_prompt = false;
}

#[test]
#[cfg(unix)]
fn a_refused_synchronous_open_changes_nothing_and_says_the_dialog_words() {
    let mut usable = Goal::new();
    let other = write_other_design(&usable);
    let revision = usable.app.session.design_revision();
    let uid = usable.app.session.uid;
    let path = usable.app.session.path.clone();
    let tabs = ui::documents::open_sessions(&usable.app).len();
    usable.app.disk_prompt = true;
    let _ = usable.app.open_path(other.to_string_lossy().as_ref());
    assert_eq!(usable.app.session.uid, uid, "the active design stayed as it was");
    assert_eq!(usable.app.session.path, path, "the active design stayed as it was");
    assert_eq!(usable.app.session.design_revision(), revision, "doc.open did not run on the previous design");
    assert_eq!(ui::documents::open_sessions(&usable.app).len(), tabs, "no tab was opened");
    let (text, error) = usable.app.status.as_ref().map(|(text, _, error)| (text.clone(), *error))
        .expect("a refusal is shown");
    assert_eq!(text, dialog_words(), "the refusal explains the waiting prompt");
    assert!(error, "shown as a refusal, not a success");
    usable.app.disk_prompt = false;
}

#[test]
#[cfg(unix)]
fn import_while_a_file_dialog_is_open_says_the_dialog_words() {
    let mut usable = Goal::new();
    usable.app.services.pick_open = Some(Box::new(|_| Box::pin(std::future::pending())));
    ui::toolbar::FileAction::Open.run(&mut usable.app);
    assert!(usable.app.file_picker_busy(), "the open dialog is waiting");
    let revision = usable.app.session.design_revision();
    let uid = usable.app.session.uid;
    let path = usable.app.session.path.clone();
    let tabs = ui::documents::open_sessions(&usable.app).len();
    let text = ui::documents::export(&mut usable.app).unwrap()["text"].as_str().unwrap().to_owned();
    let refused = ui::documents::import(&mut usable.app, &json!({"text": text}))
        .expect_err("import waits for the open dialog");
    assert_eq!(refused, dialog_words(), "the refusal explains the waiting dialog, not raw English: {refused}");
    assert_eq!(usable.app.session.uid, uid, "the active design stayed as it was");
    assert_eq!(usable.app.session.path, path, "the active design stayed as it was");
    assert_eq!(usable.app.session.design_revision(), revision, "the previous design was not changed");
    assert_eq!(ui::documents::open_sessions(&usable.app).len(), tabs, "no tab was opened");
}

#[test]
#[cfg(unix)]
fn a_refused_control_doc_open_while_a_save_runs_says_the_busy_words() {
    let mut usable = Goal::new();
    let other = write_other_design(&usable);
    let revision = usable.app.session.design_revision();
    let uid = usable.app.session.uid;
    let path = usable.app.session.path.clone();
    let tabs = ui::documents::open_sessions(&usable.app).len();
    let (finish_save, save_parked) = std::sync::mpsc::channel();
    ui::save_job::test_before_save(move || { let _ = save_parked.recv(); });
    assert!(ui::save_job::start(&mut usable.app, "file.save", json!({})));
    let reply = control_engine_execute(&mut usable, "doc.open", json!({"path": other.to_string_lossy()}));
    assert_eq!(reply["ok"], false, "a blocked doc.open is refused: {reply}");
    assert_eq!(reply["error"], busy_words(), "the refusal explains the running save: {reply}");
    assert_eq!(usable.app.session.uid, uid, "the active design stayed as it was");
    assert_eq!(usable.app.session.path, path, "the active design stayed as it was");
    assert_eq!(usable.app.session.design_revision(), revision, "the previous design was not changed");
    assert_eq!(ui::documents::open_sessions(&usable.app).len(), tabs, "no tab was opened");
    finish_save.send(()).unwrap();
    ui::save_job::tick(&mut usable.app, true);
}

#[test]
#[cfg(unix)]
fn a_non_insert_open_frames_from_outlines_without_meshing_on_the_ui_thread() {
    let mut usable = Goal::new();
    let other = usable.root.join("Unmeshed.sc");
    let mut session = Session::default();
    session.execute("solid.sphere", &json!({"diameter": 8})).unwrap();
    std::fs::write(&other, solidcraft_engine::io::write_design(&session.doc)).unwrap();
    let tabs = ui::documents::open_sessions(&usable.app).len();
    ui::tickets::test_open_design(&mut usable.app, &other);
    let deadline = Instant::now() + Duration::from_secs(15);
    ui::test_without_open_meshing_threads(|| {
        while !usable.app.file_load.idle() {
            usable.app.logic(&usable.ctx);
            assert!(Instant::now() < deadline, "the design did not open");
            std::thread::sleep(Duration::from_millis(2));
        }
    });
    assert_eq!(ui::documents::open_sessions(&usable.app).len(), tabs + 1, "the design opened in its own tab");
    assert_eq!(usable.app.session.path, Some(other.to_string_lossy().into_owned()), "the opened design is active");
    let world = usable.app.session.world_state().unwrap();
    assert!(!world.bodies.is_empty(), "the opened design has a body");
    assert!(world.bodies.iter().all(|body| body.cached_mesh().is_none()),
        "framing the non-insert open used the unmeshed outlines, building no display mesh on the UI thread");
    assert!(ui::test_open_meshing_framing(&usable.app), "the open meshes in the background and frames from outlines meanwhile");
}

#[test]
#[cfg(unix)]
fn a_refused_open_restores_the_open_meshing_framing_flag() {
    let mut usable = Goal::new();
    let other = usable.root.join("Refused.sc");
    let mut session = Session::default();
    session.execute("solid.sphere", &json!({"diameter": 9})).unwrap();
    std::fs::write(&other, solidcraft_engine::io::write_design(&session.doc)).unwrap();
    let framing_before = ui::test_open_meshing_framing(&usable.app);
    assert!(!framing_before, "no open framing is pending before the open");
    let path_before = usable.app.session.path.clone();
    let tabs = ui::documents::open_sessions(&usable.app).len();
    usable.app.disk_prompt = true;
    ui::tickets::test_open_design(&mut usable.app, &other);
    let deadline = Instant::now() + Duration::from_secs(15);
    while !usable.app.file_load.idle() {
        usable.app.logic(&usable.ctx);
        assert!(Instant::now() < deadline, "the refused load did not finish");
        std::thread::sleep(Duration::from_millis(2));
    }
    usable.app.logic(&usable.ctx);
    assert_eq!(ui::documents::open_sessions(&usable.app).len(), tabs, "no tab was opened");
    assert_eq!(usable.app.session.path, path_before, "the active design stayed as it was");
    assert_eq!(ui::test_open_meshing_framing(&usable.app), framing_before,
        "a refused open restores the open-meshing framing flag as it was");
    usable.app.disk_prompt = false;
}

#[test]
#[cfg(unix)]
fn a_copy_follow_does_not_schedule_a_continuation_turn() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let binding = bind_window_goal_on_copy(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let ticket = assistant_made_ticket(&mut usable, "Work in a copy");
    ui::work_items_session::end(&mut usable.app, &binding).unwrap();
    let record = ui::agent_chat::test_install_packaged_chat_plan(&mut usable.app, &usable.ctx, &[
        (100, "work_item_start_contribution", json!({"item": ticket})),
        (1500, "execute", json!({"command":"solid.sphere","params":{"diameter":2}})),
    ]);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    ui::work_items_session::bind(&mut usable.app, "goal").unwrap();
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Start the copy".into());
    let turn = plan_turn(&mut usable, &record, 0);
    let started = settle_plan_call(&mut usable, &record, 901, &turn);
    assert_ne!(started["result"]["isError"], true, "{started}");
    usable.frame(vec![], false, |_| {});
    usable.app.logic(&usable.ctx);
    assert!(ui::agent_chat::test_turn_flag(&usable.app).is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed)),
        "the original turn follows the copy and stays live");
    assert_eq!(ui::agent_chat::test_handoff_pending(&usable.app), None,
        "a successful copy follow schedules no continuation turn");
    ui::agent_chat::test_expire_handoff(&mut usable.app);
    ui::agent_chat::test_poll_goal_handoff(&mut usable.app, &usable.ctx);
    assert_eq!(usable.state()["workItemsInbox"]["continuationStalled"], false,
        "the live turn following the copy is never shown as stopped");
    let next = settle_plan_call(&mut usable, &record, 902, &turn);
    assert_ne!(next["result"]["isError"], true, "the same turn continues in the copy: {next}");
}

#[test]
#[cfg(unix)]
fn a_copy_open_after_its_turn_ended_still_schedules_a_continuation_that_can_stall() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let _binding = bind_window_goal_on_copy(&mut usable);
    ready_assistant(&mut usable);
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let ticket = assistant_made_ticket(&mut usable, "Work in a copy");
    let scope = intcad_entitlement::AuthenticatedHostScope::new(
        intcad_entitlement::AccountId::new("alice"), intcad_entitlement::InstallationId::new("fixture"),
        intcad_entitlement::HostSessionBinding::new("save-session"),
    );
    let start = ui::agent_chat::test_in_app_tool_request_live(&mut usable.app, scope, json!({
        "jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"work_item.start_contribution",
            "arguments":{"item":ticket}}
    }));
    let started = settle_bridge_tool(&mut usable.app, &usable.ctx, start, Some(true));
    assert_eq!(started["result"]["isError"], false, "{started}");
    assert_eq!(ui::agent_chat::test_handoff_pending(&usable.app), None,
        "a copy open with a live turn schedules no continuation yet");
    assert!(ui::agent_chat::test_turn_flag(&usable.app).is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed)),
        "the original turn is live after the copy opens");
    // This backend never adopts the copy: the original turn ends without following.
    ui::agent_chat::test_stop_turn(&mut usable.app);
    let _ = ui::agent_chat::test_permission_title(&mut usable.app, "Run this tool?");
    assert!(usable.app.agent_chat.waiting() > 0, "a permission card waits for the person");
    usable.app.logic(&usable.ctx);
    assert_eq!(ui::agent_chat::test_handoff_pending(&usable.app), Some(true),
        "a copy open with no following turn schedules a continuation");
    ui::agent_chat::test_expire_handoff(&mut usable.app);
    ui::agent_chat::test_poll_goal_handoff(&mut usable.app, &usable.ctx);
    assert_eq!(usable.state()["workItemsInbox"]["continuationStalled"], false,
        "waiting for the person is not a stalled continuation");
    let index = usable.app.agent_chat.items.iter()
        .rposition(|item| matches!(item, ui::agent_chat::Item::Permission { answer: None, .. }))
        .expect("the permission card waits");
    ui::agent_chat::answer_permission(&mut usable.app, index, None);
    ui::agent_chat::test_poll_goal_handoff(&mut usable.app, &usable.ctx);
    assert_eq!(usable.state()["workItemsInbox"]["continuationStalled"], true,
        "with no turn running or waiting, the continuation still stalls");
    assert_eq!(ui::agent_chat::test_handoff_pending(&usable.app), None, "the expired continuation is cleared");
}

#[test]
#[cfg(unix)]
fn a_blank_tab_replacement_is_refused_while_a_file_dialog_waits() {
    let mut usable = Goal::new();
    ui::documents::new_tab(&mut usable.app);
    assert!(ui::documents::active_is_blank(&usable.app), "the active design is a blank tab");
    let revision = usable.app.session.design_revision();
    let uid = usable.app.session.uid;
    let tabs = ui::documents::open_sessions(&usable.app).len();
    usable.app.services.pick_open = Some(Box::new(|_| Box::pin(std::future::pending())));
    ui::toolbar::FileAction::Open.run(&mut usable.app);
    assert!(usable.app.file_picker_busy(), "the open dialog waits for the person");
    let mut sample = Session::default();
    sample.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    let refused = ui::documents::adopt(&mut usable.app, sample)
        .expect_err("a waiting dialog refuses replacing the blank tab");
    assert_eq!(refused.words(), dialog_words(), "the refusal explains the waiting dialog");
    assert!(ui::documents::active_is_blank(&usable.app), "the blank design was not replaced");
    assert_eq!(usable.app.session.design_revision(), revision, "the blank design was not changed");
    assert_eq!(usable.app.session.uid, uid, "the active tab stayed as it was");
    assert_eq!(ui::documents::open_sessions(&usable.app).len(), tabs, "no tab was added or replaced");
}

#[test]
#[cfg(unix)]
fn an_async_open_on_a_blank_tab_is_refused_while_a_file_dialog_waits() {
    let mut usable = Goal::new();
    ui::documents::new_tab(&mut usable.app);
    assert!(ui::documents::active_is_blank(&usable.app), "the active design is a blank tab");
    let other = usable.root.join("Other.sc");
    let mut session = Session::default();
    session.execute("solid.sphere", &json!({"diameter": 6})).unwrap();
    std::fs::write(&other, solidcraft_engine::io::write_design(&session.doc)).unwrap();
    let revision = usable.app.session.design_revision();
    let uid = usable.app.session.uid;
    let path = usable.app.session.path.clone();
    let tabs = ui::documents::open_sessions(&usable.app).len();
    usable.app.services.pick_open = Some(Box::new(|_| Box::pin(std::future::pending())));
    ui::toolbar::FileAction::Open.run(&mut usable.app);
    assert!(usable.app.file_picker_busy(), "the open dialog waits for the person");
    ui::tickets::test_open_design(&mut usable.app, &other);
    let deadline = Instant::now() + Duration::from_secs(15);
    while !usable.app.file_load.idle() {
        usable.app.logic(&usable.ctx);
        assert!(Instant::now() < deadline, "the load did not finish");
        std::thread::sleep(Duration::from_millis(2));
    }
    usable.app.logic(&usable.ctx);
    assert!(ui::documents::active_is_blank(&usable.app), "the blank design was not replaced");
    assert_eq!(usable.app.session.design_revision(), revision, "the blank design was not changed");
    assert_eq!(usable.app.session.uid, uid, "the active tab stayed as it was");
    assert_eq!(usable.app.session.path, path, "the active design stayed as it was");
    assert_eq!(ui::documents::open_sessions(&usable.app).len(), tabs, "no tab was added or replaced");
    let (text, error) = usable.app.status.as_ref().map(|(text, _, error)| (text.clone(), *error))
        .expect("a refusal is shown");
    assert_eq!(text, dialog_words(), "the refusal explains the waiting dialog");
    assert!(error, "shown as a refusal, not a success");
}

#[cfg(unix)]
fn make_orphan_autosave(tag: &str) -> (std::path::PathBuf, solidcraft_engine::recovery::Entry, Vec<(std::path::PathBuf, Vec<u8>)>) {
    let dir = std::env::temp_dir().join(format!("intcad-recovery-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let id = format!("recovery-{tag}-{}", std::process::id());
    let mut session = Session::default();
    session.execute("solid.box", &json!({"length": 10, "width": 10, "height": 10})).unwrap();
    let design = solidcraft_engine::io::write_design(&session.doc);
    let sc = dir.join(format!("{id}.sc"));
    let json_path = dir.join(format!("{id}.json"));
    std::fs::write(&sc, &design).unwrap();
    let entry = solidcraft_engine::recovery::Entry {
        id,
        path: None,
        name: "Recovered Box".into(),
        saved_at: 1,
        features: session.doc.features.len(),
    };
    let json = serde_json::to_vec(&entry).unwrap();
    std::fs::write(&json_path, &json).unwrap();
    let files = vec![(json_path, json), (sc, design)];
    assert_eq!(solidcraft_engine::recovery::orphans(&dir).len(), 1, "one autosave is offered");
    (dir, entry, files)
}

#[test]
#[cfg(unix)]
fn a_recovery_at_the_tab_limit_keeps_its_autosave_offered_with_localized_words() {
    let mut usable = Goal::new();
    let (dir, entry, before) = make_orphan_autosave("tab-limit");
    ui::recovery_ui::start(&mut usable.app, &dir, Duration::ZERO);
    assert!(usable.app.recoverable.iter().any(|e| e.id == entry.id));
    for _ in 1..ui::documents::MAX_OPEN {
        ui::documents::new_tab(&mut usable.app);
    }
    ui::documents::switch(&mut usable.app, 0);
    assert_eq!(ui::documents::open_sessions(&usable.app).len(), ui::documents::MAX_OPEN);
    assert!(!ui::documents::active_is_blank(&usable.app), "the active design is a real design");
    ui::recovery_ui::test_apply(&mut usable.app, entry.clone(), true);
    let words = ui::i18n::tr_reading("ui.document_tab_limit").to_owned();
    let (text, error) = usable.app.status.as_ref().map(|(text, _, error)| (text.clone(), *error))
        .expect("a refusal is shown");
    assert_eq!(text, words, "the tab-limit refusal uses the localized Refusal words");
    assert!(error, "shown as a refusal");
    assert!(usable.app.recoverable.iter().any(|e| e.id == entry.id),
        "the autosave entry is still offered after the refusal");
    for (path, bytes) in &before {
        assert_eq!(&std::fs::read(path).unwrap(), bytes, "the autosave file stayed untouched: {}", path.display());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[cfg(unix)]
fn a_recovery_refused_by_a_waiting_dialog_keeps_its_autosave_offered() {
    let mut usable = Goal::new();
    let (dir, entry, before) = make_orphan_autosave("waiting-dialog");
    ui::recovery_ui::start(&mut usable.app, &dir, Duration::ZERO);
    assert!(usable.app.recoverable.iter().any(|e| e.id == entry.id));
    usable.app.services.pick_open = Some(Box::new(|_| Box::pin(std::future::pending())));
    ui::toolbar::FileAction::Open.run(&mut usable.app);
    assert!(usable.app.file_picker_busy(), "the open dialog waits for the person");
    let path = usable.app.session.path.clone();
    let tabs = ui::documents::open_sessions(&usable.app).len();
    ui::recovery_ui::test_apply(&mut usable.app, entry.clone(), true);
    let deadline = Instant::now() + Duration::from_secs(15);
    while !usable.app.file_load.idle() {
        usable.app.logic(&usable.ctx);
        assert!(Instant::now() < deadline, "the recovery load did not finish");
        std::thread::sleep(Duration::from_millis(2));
    }
    usable.app.logic(&usable.ctx);
    let (text, error) = usable.app.status.as_ref().map(|(text, _, error)| (text.clone(), *error))
        .expect("a refusal is shown");
    assert_eq!(text, dialog_words(), "the recovery refusal explains the waiting dialog");
    assert!(error, "shown as a refusal");
    assert!(usable.app.recoverable.iter().any(|e| e.id == entry.id),
        "the autosave entry is offered again after the refusal");
    assert_eq!(usable.app.session.path, path, "the active design stayed as it was");
    assert_eq!(ui::documents::open_sessions(&usable.app).len(), tabs, "no tab was opened");
    for (file, bytes) in &before {
        assert_eq!(&std::fs::read(file).unwrap(), bytes, "the autosave file stayed untouched: {}", file.display());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[cfg(unix)]
fn the_goal_bound_packaged_turn_carries_the_app_measured_chain_model_only() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::bare();
    usable.app.preferences.ai_features = true;
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let record = ui::agent_chat::test_install_packaged_chat_reading_twice(&mut usable.app, &usable.ctx);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    let receipt = delegate(&mut usable);
    let goal = receipt["item"].as_str().expect("the recorded goal").to_owned();
    let action = auto_open_assistant_action(&mut usable, &goal, None);
    usable.send(action).unwrap();
    await_preset(&mut usable);
    let lines = chat_lines(&record);
    let prompt = packaged_prompt(&lines, 0);
    let text = prompt["params"]["prompt"][0]["text"].as_str().unwrap_or_default();
    for needle in [
        "intcad-app_measure", "intcad-app_inspect_design", "expect", "not available",
        "intcad-app_set_parameter", "parameters.list", "work_item_save", "work_item_integrate",
        "work_item_integrate_publish", "work_item_gate", "ready for review",
    ] {
        assert!(text.contains(needle), "the model-only turn carries `{needle}`: {text}");
    }
    let words: Vec<String> = usable.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::User { text, .. } => Some(text.clone()),
        _ => None,
    }).collect();
    for bubble in &words {
        for tool in ["work_item_", "intcad-app_", "set_parameter", "parameters.list", "work_item_gate"] {
            assert!(!bubble.contains(tool), "the person's bubble names no tool `{tool}`: {bubble}");
        }
    }
    // A bound goal whose session was not offered the catalog keeps today's model-only text.
    let mut plain = Goal::new();
    bind_window_goal(&mut plain);
    ready_assistant_offering(&mut plain, Some(false));
    let note = ui::tickets::note(&mut plain.app).unwrap_or_default();
    assert!(note.contains("Work Items goal in hand"), "{note}");
    assert!(!note.contains("intcad-app_measure") && !note.contains("work_item_gate"),
        "no app-measured chain without the catalog: {note}");
}

#[test]
#[cfg(unix)]
fn the_builtin_assistants_running_helper_is_admitted_without_billing() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    let (billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    ready_assistant(&mut usable);
    for name in ["running", "pending"] {
        let request = ui::agent_chat::test_in_app_tool_request(&mut usable.app, scope.clone(), false, json!({
            "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":{}}
        }));
        let reply = settle_bridge_tool(&mut usable.app, &usable.ctx, request, None);
        assert_ne!(reply["result"]["isError"], true, "{name}: {reply}");
    }
    assert_eq!(billing.began(), 0, "the free helper reads are not billed");
    assert!(matches!(
        ui::agent_chat::gate::request("control.subscribe", &json!({}), 0),
        ui::agent_chat::gate::Verdict::Refuse(_)
    ), "a non-helper control method stays refused");
}

#[test]
fn a_windows_scratch_path_is_recognised_and_other_paths_ask_plainly() {
    use ui::agent_chat::gate::{request, test_is_scratch, Verdict};
    let scratch = json!({
        "path": r"C:\Users\u\AppData\Local\Temp\solidcraft-mcp-41-a3\shot-1.png",
        "allow_paths": [r"\\?\C:\Users\u\AppData\Local\Temp\solidcraft-mcp-41-a3"]
    });
    let reverse = json!({
        "path": r"\\?\C:\Users\u\AppData\Local\Temp\solidcraft-mcp-41-a3\shot-1.png",
        "allow_paths": [r"C:\Users\u\AppData\Local\Temp\solidcraft-mcp-41-a3"]
    });
    // The Windows rule, wherever the test runs; the gate itself applies it on Windows only.
    assert!(test_is_scratch(&scratch, true) && test_is_scratch(&reverse, true));
    if cfg!(windows) {
        assert_eq!(request("ui.screenshot", &scratch, 0), Verdict::Run { change: false });
        assert_eq!(request("ui.render", &reverse, 0), Verdict::Run { change: false });
    }
    for outside in [
        json!({
            "path": r"C:\Users\u\Desktop\shot.png",
            "allow_paths": [r"\\?\C:\Users\u\AppData\Local\Temp\solidcraft-mcp-41-a3"]
        }),
        json!({
            "path": r"C:\Users\u\AppData\Local\Temp\solidcraft-mcp-41-a3-evil\shot.png",
            "allow_paths": [r"\\?\C:\Users\u\AppData\Local\Temp\solidcraft-mcp-41-a3"]
        }),
        json!({
            "path": r"C:\Users\u\AppData\Local\Temp\solidcraft-mcp-41-a3\..\other\shot.png",
            "allow_paths": [r"\\?\C:\Users\u\AppData\Local\Temp\solidcraft-mcp-41-a3"]
        }),
    ] {
        match request("ui.screenshot", &outside, 0) {
            Verdict::Ask(title) => {
                assert!(title.contains("shot.png"), "{title}");
                assert!(!title.contains('/') && !title.contains('\\'), "no path separator in the visible text: {title}");
                assert!(!title.contains("ui.screenshot") && !title.contains("ui.render"), "no method id: {title}");
            }
            other => panic!("an outside path must ask: {other:?}"),
        }
    }
}

#[test]
fn an_auto_allowed_notice_uses_the_plain_tool_title() {
    let mut usable = Goal::new();
    ui::agent_chat::test_as_builtin_running(&mut usable.app);
    let shown = ui::agent_chat::test_permission_notice(&mut usable.app, "intcad-app_set_parameter");
    assert_eq!(shown, "Auto-allowed: Intcad app set parameter (Intcad checks its own tools itself)", "{shown}");
}

/// The packaged hand-off's first prompt text and the model-facing tool names its session was
/// offered (the packaged runtime prefixes every offered catalog name with `intcad-app_`).
#[cfg(unix)]
fn bound_goal_packaged_turn() -> (String, Vec<String>) {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::bare();
    usable.app.preferences.ai_features = true;
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let record = ui::agent_chat::test_install_packaged_chat_reading_twice(&mut usable.app, &usable.ctx);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    let receipt = delegate(&mut usable);
    let goal = receipt["item"].as_str().expect("the recorded goal").to_owned();
    let action = auto_open_assistant_action(&mut usable, &goal, None);
    usable.send(action).unwrap();
    await_preset(&mut usable);
    let lines = chat_lines(&record);
    let prompt = packaged_prompt(&lines, 0);
    let text = prompt["params"]["prompt"][0]["text"].as_str().unwrap_or_default().to_owned();
    let session_id = prompt["params"]["sessionId"].clone();
    let session = lines
        .iter()
        .filter(|line| line["method"] == "session/new")
        .find(|request| {
            let id = &request["id"];
            lines.iter().any(|reply| &reply["id"] == id && reply["result"]["sessionId"] == session_id)
        })
        .cloned()
        .expect("the session/new that opened the hand-off's session");
    let offered = packaged_tool_names(&session).into_iter().map(|name| format!("intcad-app_{name}")).collect();
    (text, offered)
}

#[test]
#[cfg(unix)]
fn the_model_only_chain_names_only_the_offered_model_tools() {
    let (text, offered) = bound_goal_packaged_turn();
    let mut named: Vec<String> = Vec::new();
    let mut rest = text.as_str();
    while !rest.is_empty() {
        if rest.starts_with("intcad-app_") || rest.starts_with("work_item_") {
            let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')).unwrap_or(rest.len());
            named.push(rest[..end].to_owned());
            rest = &rest[end..];
        } else {
            let step = rest.chars().next().map(char::len_utf8).unwrap_or(1);
            rest = &rest[step..];
        }
    }
    assert!(!named.is_empty(), "the chain names its tools: {text}");
    for name in &named {
        assert!(name.starts_with("intcad-app_"), "a model-facing tool keeps the packaged prefix: {name}");
        assert!(offered.contains(name), "{name} is offered in session/new under that spelling: {offered:?}");
    }
    for wanted in [
        "intcad-app_measure", "intcad-app_inspect_design", "intcad-app_execute",
        "intcad-app_set_parameter", "intcad-app_work_item_save", "intcad-app_work_item_integrate",
        "intcad-app_work_item_integrate_publish", "intcad-app_work_item_gate",
    ] {
        assert!(named.iter().any(|name| name == wanted), "the chain names {wanted}: {named:?}");
    }
    // INT-1651: `batch` is not offered to this session, so the chain does not name it.
    assert!(!named.iter().any(|name| name == "intcad-app_batch"), "{named:?}");
}

#[test]
#[cfg(unix)]
fn the_model_only_chain_matches_the_working_integration_order() {
    let (text, _) = bound_goal_packaged_turn();
    let calls = [
        "`intcad-app_work_item_save` with `{}`",
        "`intcad-app_work_item_integrate` with `{\"item\":\"<ticket>\"}`",
        "`intcad-app_work_item_integrate_publish` with `{}`",
        "`intcad-app_work_item_integrate` with `{\"item\":\"<ticket>\"}`",
        "`intcad-app_work_item_integrate_publish` with `{}`",
        "`intcad-app_work_item_integrate` with `{}`",
        "`intcad-app_work_item_gate` with `{}`",
    ];
    let mut at = 0;
    for call in calls {
        let found = text[at..].find(call).unwrap_or_else(|| panic!("missing `{call}` after byte {at}: {text}"));
        at += found + call.len();
    }
    assert!(text.contains("copy → ticket") && text.contains("ticket → goal"), "{text}");
    assert!(text.contains("goal review"), "{text}");
}

#[test]
#[cfg(unix)]
fn the_model_only_chain_does_not_promise_measured_values() {
    let (text, _) = bound_goal_packaged_turn();
    let lower = text.to_lowercase();
    for bad in ["app-measured values", "measured values", "returns measured", "returns the measured"] {
        assert!(!lower.contains(bad), "the gate does not promise `{bad}`: {text}");
    }
    assert!(lower.contains("verdict") && lower.contains("pass or not yet") && lower.contains("measured by the app"), "{text}");
    assert!(lower.contains("compute") && lower.contains("parameters"), "{text}");
}

#[test]
#[cfg(unix)]
fn the_model_only_chain_says_what_an_uncovered_requirement_means() {
    let (text, _) = bound_goal_packaged_turn();
    assert!(text.contains("A verdict of `uncovered` comes with a `reason`"), "{text}");
    assert!(text.contains("no tool call changes it"), "{text}");
    assert!(text.contains("do not call `intcad-app_work_item_check`"), "{text}");
    assert!(text.contains("edit links or repeat the chain"), "{text}");
    // The two kinds of uncovered are told apart: only one of them is the person's to check.
    assert!(text.contains("If the reason says the requirement has no measurable limit, the person checks it themselves."), "{text}");
    assert!(text.contains("Any other reason means the app could not measure this design for that limit: stop and tell the person which requirement the app could not measure and that they need to change it or decide about it, and do not say the goal is ready for review."), "{text}");
    // Ready for review is said only when the gate would really let the person open the review.
    // It mirrors the gate's own rule for opening the review, waived requirements included.
    assert!(text.contains("only when `current` is true, `openDecisions` and `unintegratedTickets` are both empty, and every requirement is `pass`, `waived`, `pending`, or `uncovered` for having no measurable limit"), "{text}");
    assert!(text.contains("Any other verdict (`miss`, `not_in_candidate`, `missing_task_branch`) is not ready."), "{text}");
    assert!(text.contains("naming the requirements they must check themselves"), "{text}");
    assert!(!text.contains("every requirement is either `pass` or `uncovered`"), "{text}");
    // The stop rule replaces "repeat until the gate passes", which an uncovered row never does.
    assert!(!text.contains("Repeat until the gate passes."), "{text}");
}

#[test]
#[cfg(unix)]
fn the_gate_reply_names_its_open_decisions_and_unintegrated_tickets_as_the_guidance_does() {
    let (reply, _, _, _, _usable) = a01_form_typed_gate(None);
    assert!(reply["openDecisions"].is_array() && reply["unintegratedTickets"].is_array(), "{reply}");
}

#[test]
#[cfg(unix)]
fn the_gate_reply_tells_a_limit_the_app_cannot_measure_apart_from_one_a_person_checks() {
    // Two boxes: a real design the app's own measurement does not cover.
    let (reply, _, requirements, goal, usable) = form_gate_on(Goal::bare_boxes(&[[40, 40, 40], [10, 10, 10]]), a01_draft(), None);
    let rows = reply["requirements"].as_array().expect("the gate names each requirement");
    let row = |id: &str| rows.iter().find(|row| row["id"] == id).unwrap_or_else(|| panic!("no row for {id}: {reply}")).clone();
    let cannot = "The app measures only a design that is a single box, so it cannot measure this limit on this design. The goal cannot go to review until the person changes this requirement or decides about it.";
    for id in &requirements[..2] {
        assert_eq!(row(id)["verdict"], "uncovered", "{reply}");
        assert_eq!(row(id)["reason"], cannot, "the measurer's own reason selects the single-box sentence: {reply}");
    }
    assert_eq!(row(&requirements[2])["reason"],
        "This requirement has no measurable limit, so the app cannot check it. A person checks it.", "{reply}");
    for id in &requirements {
        let text = row(id)["reason"].as_str().unwrap().to_owned();
        assert!(!text.contains('/') && !text.contains(".sc") && !text.contains(id.as_str()), "no id and no path: {text}");
    }
    // And the promise is true: the gate would not let a person open the review for this goal.
    use intcad_project::work_items::{Git, WorkItems, gate};
    let git = Git::open(&usable.root).unwrap();
    let tip = git.ref_target(&WorkItems::task_ref_for(&goal)).unwrap().unwrap();
    assert!(!gate::evaluate(&git, &goal, &tip).unwrap().ready_for_human_acceptance());
}

#[test]
#[cfg(unix)]
fn only_measured_requirements_from_the_form_make_the_goal_satisfied_and_ready_for_review() {
    use intcad_project::work_items::{Git, WorkItems, gate};
    let mut draft = a01_draft();
    draft["requirements"].as_array_mut().unwrap().truncate(2);
    let (reply, _, requirements, goal, mut usable) = form_gate(draft, Some(["20", "30", "32"]));
    assert_eq!(requirements.len(), 2);
    let rows = reply["requirements"].as_array().expect("the gate names each requirement");
    assert!(rows.len() == 2 && rows.iter().all(|row| row["verdict"] == "pass"), "{reply}");
    assert_eq!(reply["satisfied"], true, "{reply}");
    assert_eq!(reply["current"], true, "{reply}");
    assert_eq!(reply["openDecisions"], json!([]), "{reply}");
    assert_eq!(reply["unintegratedTickets"], json!([]), "{reply}");
    let git = Git::open(&usable.root).unwrap();
    let tip = git.ref_target(&WorkItems::task_ref_for(&goal)).unwrap().unwrap();
    let report = gate::evaluate(&git, &goal, &tip).unwrap();
    assert!(report.satisfied && report.ready_for_human_acceptance(), "the gate lets a person open the review");
    // The Assistant's turn ends after the gate. With it at rest, Tickets shows the goal as
    // ready for the person's review.
    let deadline = Instant::now() + Duration::from_secs(20);
    while usable.app.agent_chat.state() != ui::agent_chat::State::Ready {
        assert!(Instant::now() < deadline, "the Assistant's turn never ended");
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
        std::thread::sleep(Duration::from_millis(2));
    }
    let inbox = usable.inbox(|inbox| inbox["assistantTurn"] == "idle" && inbox["goals"].as_array().unwrap().iter()
        .any(|row| row["goal"] == goal.as_str() && row["acceptanceReady"] == true));
    let row = inbox["goals"].as_array().unwrap().iter().find(|row| row["goal"] == goal.as_str()).unwrap();
    assert_eq!(row["satisfied"], true, "{row}");
    assert_eq!(row["acceptanceReady"], true, "{row}");
    assert_eq!(row["unknown"], false, "{row}");
}

/// The goal's own pin as the page reads it from the open detail.
#[cfg(unix)]
fn shown_goal_pin(usable: &mut Goal, goal: &str) -> Value {
    let state = usable.state();
    let reference = format!("refs/heads/task/{goal}");
    state["workItems"]["detail"]["locations"].as_array().expect("the goal's detail lists where it is")
        .iter().find(|location| location["reference"] == reference.as_str() && location["error"].is_null())
        .unwrap_or_else(|| panic!("the detail pins the goal: {}", state["workItems"]["detail"]))["tip"].clone()
}

/// What the page sends for "Review delivery": the acceptance review pinned to the goal tip the
/// open detail shows.
#[cfg(unix)]
fn person_asks_for_the_review(usable: &mut Goal, goal: &str, request: &str) -> Value {
    let tip = shown_goal_pin(usable, goal);
    let state = usable.state();
    usable.send(json!({"type":"ticket_work_items_goal_accept_review","page":state["workItemsGoalPage"],
        "context":state["workItemsContext"],"item":goal,"tip":tip,"request":request})).unwrap();
    usable.settle();
    usable.state()["workItemsGoal"].clone()
}

/// A01 worked by the Assistant to a gate pass, with its turn at rest and the window still on
/// the Assistant's copy, as the person finds it.
#[cfg(unix)]
fn a01_ready_for_the_persons_review() -> (String, Goal) {
    let mut draft = a01_draft();
    draft["requirements"].as_array_mut().unwrap().truncate(2);
    let (gate, _, _, goal, mut usable) = form_gate(draft, Some(["20", "30", "32"]));
    assert_eq!(gate["satisfied"], true, "{gate}");
    let deadline = Instant::now() + Duration::from_secs(20);
    while usable.app.agent_chat.state() != ui::agent_chat::State::Ready {
        assert!(Instant::now() < deadline, "the Assistant's turn never ended");
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        ui::tickets::poll_background(&mut usable.app, &usable.ctx);
        std::thread::sleep(Duration::from_millis(2));
    }
    usable.inbox(|inbox| inbox["assistantTurn"] == "idle" && inbox["goals"].as_array().unwrap().iter()
        .any(|row| row["goal"] == goal.as_str() && row["acceptanceReady"] == true));
    // The person's project folder is on the delivery destination, as in a real window.
    usable.git.text(&["checkout", "-q", "main"]).unwrap();
    (goal, usable)
}

/// The real window, A01: the Assistant integrated its work into the goal while Tickets held a
/// list read before that. "Review work" opens the goal, "Review delivery" opens the acceptance
/// page, and "Deliver" records the delivery and its receipt.
#[test]
#[cfg(unix)]
fn a_person_reviews_and_delivers_a_form_created_goal_after_the_assistants_turn() {
    use intcad_project::work_items::WorkItems;
    let (goal, mut usable) = a01_ready_for_the_persons_review();
    let goal_tip = usable.git.resolve(&WorkItems::task_ref_for(&goal)).unwrap();
    let main = usable.git.resolve("refs/heads/main").unwrap();
    let context = usable.state()["workItemsContext"].clone();
    usable.send(json!({"type":"ticket_work_items_open","context":context,"id":goal})).unwrap();
    usable.settle_read();
    assert_eq!(shown_goal_pin(&mut usable, &goal), goal_tip.as_str(),
        "the goal the person opens is the goal as the Assistant left it");
    let reply = person_asks_for_the_review(&mut usable, &goal, "acceptance-in-the-copy");
    assert_eq!(reply["status"], "acceptance_ready", "the person's review opens beside the Assistant's copy: {reply}");
    // A delivery is written by the window that has the destination open: the person returns to
    // the main design with the page's own link, and reviews and delivers there.
    let state = usable.state();
    usable.send(json!({"type":"ticket_work_items_goal_close","page":state["workItemsGoalPage"],
        "context":state["workItemsContext"],"item":goal,"tip":reply["tip"],"request":"acceptance-in-the-copy"})).unwrap();
    assert_eq!(state["workItemsCanReturnToMain"], true, "{state}");
    usable.send(json!({"type":"ticket_work_items_return_to_main","context":state["workItemsContext"]})).unwrap();
    let main_design = usable.root.join("Box.sc");
    let deadline = Instant::now() + Duration::from_secs(15);
    while usable.app.session.path.as_deref() != main_design.to_str() {
        usable.frame(vec![], false, |_| {});
        usable.app.logic(&usable.ctx);
        assert!(Instant::now() < deadline, "the main design did not open");
        std::thread::yield_now();
    }
    settle_ready_window(&mut usable);
    usable.settle_read();
    let context = usable.state()["workItemsContext"].clone();
    assert_ne!(context, state["workItemsContext"], "the main design is another checkout");
    usable.send(json!({"type":"ticket_work_items_open","context":context,"id":goal})).unwrap();
    usable.settle_read();
    let reply = person_asks_for_the_review(&mut usable, &goal, "acceptance");
    assert_eq!(reply["status"], "acceptance_ready", "the person's review opens: {reply}");
    let rows = reply["review"]["rows"].as_array().expect("the review lists the requirements");
    assert!(rows.len() == 2 && rows.iter().all(|row| row["verdict"] == "pass" && row["manual"] == false), "{reply}");
    assert_eq!(reply["review"]["canAccept"], true, "{reply}");
    assert_eq!(usable.git.resolve("refs/heads/main").unwrap(), main, "review alone must not deliver");
    let state = usable.state();
    usable.send(json!({"type":"ticket_work_items_accept_deliver","page":state["workItemsGoalPage"],
        "context":state["workItemsContext"],"item":goal,"tip":reply["tip"],"request":"deliver",
        "review":reply["review"]["id"],"checked":[]})).unwrap();
    usable.settle_publication();
    let delivered = usable.state()["workItemsGoal"].clone();
    assert_eq!(delivered["result"]["status"], "recorded", "{delivered}");
    let after = usable.git.resolve("refs/heads/main").unwrap();
    assert_ne!(after, main, "the delivery moved the destination");
    let receipts = intcad_project::work_items::deliver::history(&usable.root, &goal, "refs/heads/main", &after)
        .unwrap().receipts;
    assert_eq!(receipts.len(), 1, "one delivery, one receipt");
    assert!(receipts[0].present && !receipts[0].undone);
    assert_eq!(receipts[0].event.extra["acceptance"]["reviewer"], "alice");
    // What was delivered is the box the Assistant resized, byte for byte.
    assert_eq!(usable.git.text(&["rev-parse", &format!("{after}:Box.sc")]).unwrap(),
        usable.git.text(&["rev-parse", &format!("{goal_tip}:Box.sc")]).unwrap());
}

/// The goal was already open when its branch moved: the review is refused as moved, and after
/// the page's Refresh the same person's next request opens it.
#[test]
#[cfg(unix)]
fn a_review_refused_because_the_goal_moved_opens_after_refresh() {
    use intcad_project::work_items::{Actor, WorkItems};
    let (goal, mut usable) = a01_ready_for_the_persons_review();
    let context = usable.state()["workItemsContext"].clone();
    usable.send(json!({"type":"ticket_work_items_open","context":context,"id":goal})).unwrap();
    usable.settle_read();
    // Something else records on the goal while its page is open.
    WorkItems::open(&usable.root).unwrap()
        .comment(&goal, &Actor::human("alice").unwrap(), "Looks close.", None).unwrap();
    let moved = usable.git.resolve(&WorkItems::task_ref_for(&goal)).unwrap();
    assert_ne!(shown_goal_pin(&mut usable, &goal), moved.as_str(), "the open page still shows the older goal");
    let refused = person_asks_for_the_review(&mut usable, &goal, "acceptance-stale");
    assert_eq!(refused["status"], "failed", "{refused}");
    assert_eq!(refused["error"]["refusal"], "checkout_changed", "{refused}");
    assert_eq!(refused["error"]["action"], "refresh", "the page offers Refresh: {refused}");
    let context = usable.state()["workItemsContext"].clone();
    usable.send(json!({"type":"ticket_work_items_refresh","context":context})).unwrap();
    usable.settle_read();
    assert_eq!(shown_goal_pin(&mut usable, &goal), moved.as_str(), "Refresh rereads the goal's branch");
    let reply = person_asks_for_the_review(&mut usable, &goal, "acceptance-again");
    assert_eq!(reply["status"], "acceptance_ready", "the review opens after Refresh: {reply}");
}

/// Changing tabs ends the conversation's hold on the goal. What Tickets then knows about the
/// goal is still everything the page needs to offer the review first.
#[test]
#[cfg(unix)]
fn a_goal_the_gate_passes_stays_ready_for_review_without_a_bound_conversation() {
    let (goal, mut usable) = a01_ready_for_the_persons_review();
    assert!(ui::work_items_session::test_end_active_binding(&mut usable.app), "the turn left its goal bound");
    let inbox = usable.inbox(|inbox| inbox["goals"].as_array().unwrap().iter()
        .any(|row| row["goal"] == goal.as_str() && row["session"].is_null()));
    let row = inbox["goals"].as_array().unwrap().iter().find(|row| row["goal"] == goal.as_str()).unwrap();
    assert_eq!(row["acceptanceReady"], true, "{row}");
    assert_eq!(row["satisfied"], true, "{row}");
    assert_eq!(row["unknown"], false, "{row}");
    assert!(row["outcome"].is_null(), "{row}");
    let tasks = row["tasks"].as_array().unwrap();
    assert!(tasks.len() == 1 && tasks[0]["integrated"] == true, "the Assistant's task is included: {row}");
    assert!(row["requirements"].as_array().unwrap().iter().all(|requirement| requirement["verdict"] == "pass"), "{row}");
}

/// A01 through the product's own form and the packaged lane: the goal and its requirements are
/// recorded by the panel's hand-off message, then the Assistant's chain runs to the gate.
/// `sizes` are the box's new length, width and height; `None` leaves the box as it is.
#[cfg(unix)]
fn a01_form_typed_gate(sizes: Option<[&str; 3]>) -> (Value, Vec<Value>, Vec<String>, String, Goal) {
    form_gate(a01_draft(), sizes)
}

/// The same journey for any hand-off the form can send.
#[cfg(unix)]
fn form_gate(draft: Value, sizes: Option<[&str; 3]>) -> (Value, Vec<Value>, Vec<String>, String, Goal) {
    form_gate_on(Goal::bare_box([40, 40, 40]), draft, sizes)
}

/// The same journey on a given project.
#[cfg(unix)]
fn form_gate_on(mut usable: Goal, draft: Value, sizes: Option<[&str; 3]>) -> (Value, Vec<Value>, Vec<String>, String, Goal) {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    use intcad_project::work_items::WorkItems;
    usable.app.preferences.ai_features = true;
    usable.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let (_billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let receipt = delegate_draft(&mut usable, draft);
    assert_eq!(receipt["status"], "recorded", "{receipt}");
    let goal = receipt["item"].as_str().expect("the recorded goal").to_owned();
    let requirements: Vec<String> = WorkItems::open(&usable.root).unwrap().load(&goal).unwrap().item.unwrap()
        .links.into_iter().filter(|link| link.rel == "requires").map(|link| link.id).collect();
    // The form's own auto-open is not what this test drives: end that attempt first.
    ui::tickets::test_expire_handoff_attempt(&mut usable.app);
    usable.app.logic(&usable.ctx);
    ui::tickets::poll_background(&mut usable.app, &usable.ctx);
    // The Assistant works in the goal's own copy; the destination stays the delivery target.
    usable.git.text(&["checkout", "-q", &format!("task/{goal}")]).unwrap();
    ui::tickets::set_host_agent(&mut usable.app, Some("fixture-agent"));
    let binding = ui::work_items_session::bind(&mut usable.app, &goal).unwrap();
    let scope = intcad_entitlement::AuthenticatedHostScope::new(
        intcad_entitlement::AccountId::new("alice"), intcad_entitlement::InstallationId::new("fixture"),
        intcad_entitlement::HostSessionBinding::new("save-session"),
    );
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let document = usable.app.session.document_stamp();
    let created = ui::agent_chat::test_packaged_cad_tool(
        &mut usable.app, scope, document, "work_item_create", json!({"kind":"ticket","title":"Resize the box"}),
    );
    let created = settle_bridge_tool(&mut usable.app, &usable.ctx, created, Some(true));
    assert_ne!(created["result"]["isError"], true, "{created}");
    let ticket = created["result"]["structuredContent"]["item"]["id"].as_str().expect("the ticket").to_owned();
    ui::work_items_session::end(&mut usable.app, &binding).unwrap();
    let params: Vec<String> = usable.app.session.doc.features.iter()
        .flat_map(|feature| feature.param_names.iter())
        .filter(|name| !name.is_empty())
        .cloned()
        .collect();
    assert!(sizes.is_none() || params.len() == 3, "the box has a length, a width and a height: {params:?}");
    let mut plan: Vec<(u64, &str, Value)> = requirements.iter()
        .map(|id| (100, "work_item_inspect", json!({"id": id})))
        .collect();
    if let Some(sizes) = sizes {
        plan.push((100, "work_item_start_contribution", json!({"item": ticket})));
        for (at, (name, size)) in params.iter().zip(sizes).enumerate() {
            plan.push((if at == 0 { 300 } else { 100 }, "set_parameter", json!({"name": name, "expression": size})));
        }
        plan.extend([
            (4000, "work_item_save", json!({})),
            (100, "work_item_integrate", json!({"item": ticket})),
            (100, "work_item_integrate_publish", json!({})),
            (100, "work_item_integrate", json!({"item": ticket})),
            (100, "work_item_integrate_publish", json!({})),
        ]);
    }
    plan.extend([(100, "work_item_integrate", json!({})), (100, "work_item_gate", json!({}))]);
    let record = ui::agent_chat::test_install_packaged_chat_plan(&mut usable.app, &usable.ctx, &plan);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    ui::work_items_session::bind(&mut usable.app, &goal).unwrap();
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Work the goal".into());
    let turn = plan_turn(&mut usable, &record, 0);
    let mut inspected = Vec::new();
    let mut gate = Value::Null;
    for (offset, (_, name, _)) in plan.iter().enumerate() {
        let id = 901 + offset as u64;
        let reply = settle_plan_call(&mut usable, &record, id, &turn);
        assert_ne!(reply["result"]["isError"], true, "{name} at {id}: {reply}");
        match *name {
            "work_item_inspect" => inspected.push(reply["result"]["structuredContent"].clone()),
            "work_item_gate" => gate = reply["result"]["structuredContent"].clone(),
            _ => {}
        }
    }
    (gate, inspected, requirements, goal, usable)
}

#[test]
#[cfg(unix)]
fn requirements_typed_in_the_new_goal_form_reach_a_gate_pass_measured_by_the_app() {
    use intcad_project::work_items::{Git, WorkItems, check::CheckResult, gate, gate::RequirementVerdict};
    let (reply, inspected, requirements, goal, usable) = a01_form_typed_gate(Some(["20", "30", "32"]));
    // What the Assistant reads back for each requirement is the stored limit, not only a title.
    assert_eq!(inspected[0]["item"]["title"], A01_VOLUME, "{inspected:?}");
    assert_eq!(inspected[0]["item"]["volume_limit"], json!({"path":"Box.sc","max_mm3":20000.0}), "{inspected:?}");
    assert_eq!(inspected[1]["item"]["title"], A01_ENVELOPE, "{inspected:?}");
    assert_eq!(inspected[1]["item"]["envelope"], json!({"path":"Box.sc","max_mm":[20.0,30.0,35.0]}), "{inspected:?}");
    assert!(inspected[2]["item"].get("volume_limit").is_none() && inspected[2]["item"].get("envelope").is_none(), "{inspected:?}");
    let rows = reply["requirements"].as_array().expect("the gate names each requirement");
    let verdict = |id: &str| rows.iter().find(|row| row["id"] == id).unwrap_or_else(|| panic!("no row for {id}: {reply}"))["verdict"].clone();
    assert_eq!(verdict(&requirements[0]), "pass", "the volume limit is met by the app's measurement: {reply}");
    assert_eq!(verdict(&requirements[1]), "pass", "the size limit is met by the app's measurement: {reply}");
    assert_eq!(verdict(&requirements[2]), "uncovered", "the plain requirement is the person's to check: {reply}");
    assert_eq!(reply["current"], true, "{reply}");
    // The app's own measurement is what passed them: 20 x 30 x 32 mm is 19,200 mm3.
    let git = Git::open(&usable.root).unwrap();
    let tip = git.ref_target(&WorkItems::task_ref_for(&goal)).unwrap().unwrap();
    let report = gate::evaluate(&git, &goal, &tip).unwrap();
    let measured = |id: &str| report.requirements.iter().find(|(row, _, _)| row == id).unwrap();
    let (_, verdict, check) = measured(&requirements[0]);
    assert!(matches!(verdict, RequirementVerdict::Pass), "{verdict:?}");
    let check = check.as_ref().expect("the volume was measured");
    assert_eq!(check.result, CheckResult::Pass);
    assert!((check.measured.unwrap() - 19200.0).abs() < 1e-6, "{:?}", check.measured);
    let (_, verdict, check) = measured(&requirements[1]);
    assert!(matches!(verdict, RequirementVerdict::Pass), "{verdict:?}");
    let check = check.as_ref().expect("the size was measured");
    assert_eq!(check.result, CheckResult::Pass);
    let extents = check.extents_mm.expect("three measured extents");
    for (measured, expected) in extents.iter().zip([20.0, 30.0, 32.0]) {
        assert!((measured - expected).abs() < 1e-6, "{extents:?}");
    }
}

#[test]
#[cfg(unix)]
fn requirements_typed_in_the_new_goal_form_are_measured_as_not_met_on_the_unchanged_box() {
    let (reply, _, requirements, _, _usable) = a01_form_typed_gate(None);
    let rows = reply["requirements"].as_array().expect("the gate names each requirement");
    let row = |id: &str| rows.iter().find(|row| row["id"] == id).unwrap_or_else(|| panic!("no row for {id}: {reply}")).clone();
    for id in &requirements[..2] {
        assert_eq!(row(id)["verdict"], "miss", "the 40 mm box was measured and does not meet it: {reply}");
        assert!(row(id).get("reason").is_none_or(Value::is_null), "a measured requirement needs no reason: {reply}");
    }
    assert_eq!(reply["satisfied"], false, "{reply}");
}

#[test]
#[cfg(unix)]
fn the_gate_reply_says_why_a_requirement_is_uncovered_in_plain_words() {
    // Plain requirements only, exactly as the form has always sent them.
    let (reply, _, requirements, _, _usable) = form_gate(json!({"description":"Make the box fit the pocket",
        "design":"Box.sc","extract":false,"requirements":["Keep the corners sharp"]}), None);
    let rows = reply["requirements"].as_array().expect("the gate names each requirement");
    let plain = rows.iter().find(|row| row["id"] == requirements[0].as_str()).expect("the plain requirement's row");
    assert_eq!(plain["verdict"], "uncovered", "{reply}");
    assert_eq!(plain["reason"], "This requirement has no measurable limit, so the app cannot check it. A person checks it.", "{reply}");
    let text = plain["reason"].as_str().unwrap();
    assert!(!text.contains('/') && !text.contains(".sc") && !requirements.iter().any(|id| text.contains(id.as_str())),
        "the reason names no id and no path: {text}");
}

#[test]
#[cfg(unix)]
fn the_packaged_lane_reaches_a_gate_pass_through_the_chain() {
    use super::work_items_record_tests::{save_bridge_fixture::SaveBridgeAccount, settle_bridge_tool};
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    usable.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let (billing, _scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let binding = bind_window_goal_on_copy(&mut usable);
    let scope = intcad_entitlement::AuthenticatedHostScope::new(
        intcad_entitlement::AccountId::new("alice"), intcad_entitlement::InstallationId::new("fixture"),
        intcad_entitlement::HostSessionBinding::new("save-session"),
    );
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    let document = usable.app.session.document_stamp();
    let created = ui::agent_chat::test_packaged_cad_tool(
        &mut usable.app, scope, document, "work_item_create", json!({"kind":"ticket","title":"Adjust the box"}),
    );
    let created = settle_bridge_tool(&mut usable.app, &usable.ctx, created, Some(true));
    assert_ne!(created["result"]["isError"], true, "{created}");
    let ticket = created["result"]["structuredContent"]["item"]["id"].as_str().expect("the ticket").to_owned();
    ui::work_items_session::end(&mut usable.app, &binding).unwrap();
    let param = usable.app.session.doc.features.iter()
        .flat_map(|feature| feature.param_names.iter())
        .find(|name| !name.is_empty())
        .cloned()
        .expect("the goal design has a parameter to edit");
    let record = ui::agent_chat::test_install_packaged_chat_plan(&mut usable.app, &usable.ctx, &[
        (100, "work_item_start_contribution", json!({"item": ticket})),
        (300, "set_parameter", json!({"name": param, "expression": "1"})),
        (4000, "work_item_save", json!({})),
        (100, "work_item_integrate", json!({"item": ticket})),
        (100, "work_item_integrate_publish", json!({})),
        (100, "work_item_integrate", json!({"item": ticket})),
        (100, "work_item_integrate_publish", json!({})),
        (100, "work_item_integrate", json!({})),
        (100, "work_item_gate", json!({})),
    ]);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    ui::work_items_session::bind(&mut usable.app, "goal").unwrap();
    settle_ready_window(&mut usable);
    ui::tickets::pin_readiness_generation(&mut usable.app);
    ui::agent_chat::send(&mut usable.app, &usable.ctx, "Work the goal".into());
    let turn = plan_turn(&mut usable, &record, 0);
    let text = packaged_prompt(&chat_lines(&record), 0)["params"]["prompt"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let calls = [
        "work_item_start_contribution", "set_parameter", "work_item_save",
        "work_item_integrate", "work_item_integrate_publish", "work_item_integrate",
        "work_item_integrate_publish", "work_item_integrate", "work_item_gate",
    ];
    for (offset, name) in calls.iter().enumerate() {
        let id = 901 + offset as u64;
        let reply = settle_plan_call(&mut usable, &record, id, &turn);
        assert_ne!(reply["result"]["isError"], true, "{name} at {id}: {reply}");
        if *name == "work_item_gate" {
            let gate = &reply["result"]["structuredContent"];
            assert_eq!(gate["satisfied"], true, "{gate}");
            assert!(gate["requirements"].as_array().is_some_and(|rows| {
                !rows.is_empty() && rows.iter().all(|row| row["verdict"] == "pass")
            }), "{gate}");
        }
    }
    let model_calls = [
        "intcad-app_work_item_save", "intcad-app_work_item_integrate",
        "intcad-app_work_item_integrate_publish", "intcad-app_work_item_integrate",
        "intcad-app_work_item_integrate_publish", "intcad-app_work_item_integrate",
        "intcad-app_work_item_gate",
    ];
    let mut at = 0;
    for call in model_calls {
        let found = text[at..].find(call).unwrap_or_else(|| panic!("the model-only text omits `{call}` after byte {at}: {text}"));
        at += found + call.len();
    }
    assert!(billing.began() > 0);
}

#[test]
fn scratch_containment_keeps_roots_and_namespaces_distinct() {
    use ui::agent_chat::gate::{request, test_is_scratch, Verdict};
    let unix = [(r"/tmp/solidcraft-mcp-41-a3/shot.png", r"/tmp/solidcraft-mcp-41-a3")];
    let windows = [
        (r"\\?\C:\Users\u\AppData\Local\Temp\solidcraft-mcp-41-a3\shot.png", r"C:\Users\u\AppData\Local\Temp\solidcraft-mcp-41-a3"),
        (r"C:\Users\u\AppData\Local\Temp\solidcraft-mcp-41-a3\shot.png", r"\\?\C:\Users\u\AppData\Local\Temp\solidcraft-mcp-41-a3"),
        (r"\\?\c:\USERS\u\AppData\Local\Temp\solidcraft-mcp-41-a3\shot.png", r"C:\Users\u\AppData\Local\Temp\solidcraft-mcp-41-a3"),
        (r"C:/Users/u/AppData/Local/Temp/solidcraft-mcp-41-a3/shot.png", r"C:\Users\u\AppData\Local\Temp\solidcraft-mcp-41-a3"),
        (r"\\?\UNC\server\share\solidcraft-mcp-41-a3\shot.png", r"\\server\share\solidcraft-mcp-41-a3"),
        (r"\\server\share\solidcraft-mcp-41-a3\shot.png", r"\\?\UNC\server\share\solidcraft-mcp-41-a3"),
    ];
    let never = [
        (r"tmp/solidcraft-mcp-41-a3/shot.png", r"/tmp/solidcraft-mcp-41-a3"),
        (r"/TMP/solidcraft-mcp-41-a3/shot.png", r"/tmp/solidcraft-mcp-41-a3"),
        (r"C:foo\shot.png", r"C:\foo"),
        (r"tmp\solidcraft-mcp-41-a3\shot.png", r"C:\tmp\solidcraft-mcp-41-a3"),
        (r"D:\tmp\solidcraft-mcp-41-a3\shot.png", r"C:\tmp\solidcraft-mcp-41-a3"),
        (r"C:\tmp\solidcraft-mcp-41-a3-evil\shot.png", r"C:\tmp\solidcraft-mcp-41-a3"),
        (r"C:\tmp\solidcraft-mcp-41-a3\..\other\shot.png", r"C:\tmp\solidcraft-mcp-41-a3"),
        (r"\tmp\solidcraft-mcp-41-a3\shot.png", r"C:\tmp\solidcraft-mcp-41-a3"),
        (r"\\server\share\solidcraft-mcp-41-a3\shot.png", r"C:\server\share\solidcraft-mcp-41-a3"),
        (r"C:\server\share\solidcraft-mcp-41-a3\shot.png", r"\\server\share\solidcraft-mcp-41-a3"),
        (r"/tmp/other/shot.png", r"/tmp/other"),
        (r"/tmp/solidcraft-mcp-41-a3-evil/shot.png", r"/tmp/solidcraft-mcp-41-a3"),
        (r"/tmp/solidcraft-mcp-41-a3/../other/shot.png", r"/tmp/solidcraft-mcp-41-a3"),
    ];
    let params = |path: &str, root: &str| json!({"path": path, "allow_paths": [root]});
    // Each platform's rule, wherever the test runs: Windows forms are scratch only under the
    // Windows rule, a native absolute path only under the native rule.
    for (path, root) in windows {
        assert!(test_is_scratch(&params(path, root), true), "Windows: {path} is inside {root}");
        assert!(!test_is_scratch(&params(path, root), false), "elsewhere {path} is not an absolute path");
    }
    for (path, root) in unix {
        assert!(!test_is_scratch(&params(path, root), true), "Windows: {path} has no drive or share");
        #[cfg(unix)]
        assert!(test_is_scratch(&params(path, root), false), "{path} is inside {root}");
    }
    for (path, root) in never {
        for rule in [true, false] {
            assert!(!test_is_scratch(&params(path, root), rule), "{path} is never inside {root} (Windows rule: {rule})");
        }
    }
    // The gate applies the rule of the platform it runs on.
    let here: &[(&str, &str)] = if cfg!(windows) { &windows } else { &unix };
    for (path, root) in here {
        assert_eq!(
            request("ui.screenshot", &params(path, root), 0),
            Verdict::Run { change: false },
            "{path} inside {root} is the server's scratch",
        );
    }
    let foreign: &[(&str, &str)] = if cfg!(windows) { &unix } else { &windows };
    for (path, root) in never.iter().chain(foreign) {
        match request("ui.screenshot", &params(path, root), 0) {
            Verdict::Ask(title) => {
                assert!(title.contains("shot.png"), "{title}");
                assert!(!title.contains('/') && !title.contains('\\'), "no path separator in the visible text: {title}");
                assert!(!title.contains("ui.screenshot") && !title.contains("ui.render"), "no method id: {title}");
            }
            other => panic!("{path} in {root} must ask, got {other:?}"),
        }
    }
}

#[test]
fn permission_identity_uses_exact_ownership_and_raw_keys() {
    let mut usable = Goal::new();
    let raw = "mcp__my-intcad-tools__set_parameter";
    assert_eq!(ui::agent_chat::test_permission_title(&mut usable.app, raw), raw,
        "a non-Intcad server is not labelled Intcad's");
    assert_eq!(ui::agent_chat::test_permission_title(&mut usable.app, "intcad-app_set_parameter"), "intcad-app_set_parameter",
        "the packaged spelling is only Intcad's for the built-in Assistant");
    // Another agent cannot borrow the window's Work Items sentence by naming its tool after one.
    for borrowed in ["work_item.create", "intcad-app_work_item_create"] {
        assert_eq!(ui::agent_chat::test_permission_title(&mut usable.app, borrowed), borrowed,
            "an agent that is not the built-in Assistant shows the name it wrote");
    }
    usable.app.agent_chat.items.clear();
    let first = ui::agent_chat::test_permission_offer(&mut usable.app, "their_tool_a").expect("the first asks");
    assert_eq!(first, "their_tool_a");
    let index = usable.app.agent_chat.items.len() - 1;
    ui::agent_chat::answer_permission(&mut usable.app, index, Some("always"));
    usable.app.agent_chat.items.clear();
    assert_eq!(ui::agent_chat::test_permission_offer(&mut usable.app, "their_tool_a"), None, "the remembered tool is allowed");
    assert_eq!(ui::agent_chat::test_permission_offer(&mut usable.app, "their_tool_b").as_deref(), Some("their_tool_b"),
        "a different raw tool still asks");

    // The built-in Assistant's Work Items tool reads plainly, and what is remembered is its raw name.
    let mut usable = Goal::new();
    ui::agent_chat::test_as_builtin_running(&mut usable.app);
    let first = ui::agent_chat::test_permission_offer(&mut usable.app, "work_item.create").expect("the first asks");
    assert_eq!(first, "Create this work item?");
    let index = usable.app.agent_chat.items.len() - 1;
    ui::agent_chat::answer_permission(&mut usable.app, index, Some("always"));
    assert!(usable.app.preferences.agent_always_allow.values().any(|tools| tools.iter().any(|tool| tool == "work_item.create")),
        "Always allow remembers the raw tool identity");
    assert!(usable.app.preferences.agent_always_allow.values().all(|tools| tools.iter().all(|tool| tool != "Create this work item?")),
        "the display title is never the remembered key");
}

/// Put the desktop's own account port, signed in, in place of the fixture's scripted one.
fn install_live_account(usable: &mut Goal) -> crate::account::live_account::LiveAccount {
    let account = crate::account::live_account::LiveAccount::signed_in();
    usable.app.account = ui::account::State::with_port(account.port());
    account
}

/// One logic tick's account work (adopt the finished check, retire what it ended), then the
/// frames in which the window reads the result.
fn adopt_account(usable: &mut Goal) {
    usable.app.account.process_actions();
    usable.app.drain_account_lifecycle();
    settle_ready_window(usable);
}

/// The Assistant's turn on a bound goal, with the window signed in through the desktop port:
/// the billing scope, the window generation, the bound session and the pinned admission.
fn live_bound_turn(usable: &mut Goal) -> (intcad_entitlement::AuthenticatedHostScope, u64, (String, u64), u64) {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    usable.app.preferences.ai_features = true;
    ready_assistant(usable);
    let existing = bind_window_goal(usable);
    ui::work_items_session::end(&mut usable.app, &existing).unwrap();
    let (_billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, crate::account::live_account::ACCOUNT);
    ui::agent_chat::test_start_goal_handoff(&mut usable.app, &usable.ctx, "goal").unwrap();
    settle_ready_window(usable);
    ui::agent_chat::test_poll_goal_handoff(&mut usable.app, &usable.ctx);
    let generation = ui::work_items_session::context(&mut usable.app).generation();
    let bound = ui::work_items_session::test_active_binding(&usable.app).expect("the hand-off bound the goal");
    let pinned = ui::tickets::pin_readiness_generation(&mut usable.app);
    assert_ne!(pinned, 0, "the turn starts on a ready window");
    (scope, generation, bound, pinned)
}

fn assistant_turn(usable: &mut Goal) -> Value {
    usable.state()["workItemsInbox"]["assistantTurn"].clone()
}

/// The two account lines of the real-window run, in its order: a status read that lost the
/// identity barrier to a billed operation, then a store that could not be read right after an
/// operation settled. Neither says the person is someone else, so the turn keeps its tools.
#[test]
fn background_sign_in_checks_that_could_not_tell_keep_the_assistants_turn() {
    use crate::account::live_account::Check;
    let mut usable = Goal::new();
    let account = install_live_account(&mut usable);
    adopt_account(&mut usable);
    let (scope, generation, bound, pinned) = live_bound_turn(&mut usable);
    assert_eq!(assistant_turn(&mut usable), "running");
    let listed = packaged_list(&mut usable, &scope);
    assert_ne!(listed["result"]["isError"], true, "the turn reads before any check: {listed}");

    for check in [Check::StatusReadRaced, Check::IdentityStoreUnreadable] {
        account.background_check(check);
        adopt_account(&mut usable);
        assert_eq!(ui::work_items_session::context(&mut usable.app).generation(), generation, "{check:?}: a new window generation");
        assert_eq!(ui::work_items_session::test_active_binding(&usable.app), Some(bound.clone()), "{check:?}: the session is bound");
        assert_eq!(usable.state()["workItemsReady"], true, "{check:?}: the window is ready");
        assert_eq!(ui::tickets::test_readiness_generation(&usable.app), pinned, "{check:?}: the admission was re-minted");
        let listed = packaged_list(&mut usable, &scope);
        assert_ne!(listed["result"]["isError"], true, "{check:?}: the same turn's read is still admitted: {listed}");
        assert!(listed["result"]["structuredContent"]["items"].is_array(), "{check:?}: {listed}");
        assert_eq!(assistant_turn(&mut usable), "running", "{check:?}: the goal card still says the assistant is working");
    }
}

/// A check that says the person signed out is an answer: the turn's tools are gone on the tick
/// that adopts it, whatever unsettled check came just before.
#[test]
fn a_background_sign_in_check_that_finds_a_sign_out_ends_the_assistants_turn_at_once() {
    use crate::account::live_account::Check;
    let mut usable = Goal::new();
    let account = install_live_account(&mut usable);
    adopt_account(&mut usable);
    let (scope, generation, _bound, pinned) = live_bound_turn(&mut usable);
    account.background_check(Check::IdentityStoreUnreadable);
    adopt_account(&mut usable);
    assert_eq!(ui::work_items_session::context(&mut usable.app).generation(), generation);

    account.background_check(Check::SignedOut);
    adopt_account(&mut usable);
    assert_ne!(ui::work_items_session::context(&mut usable.app).generation(), generation, "a sign-out is an identity change");
    assert_ne!(usable.state()["workItemsReady"], true, "a signed-out window is not ready");
    assert_ne!(ui::tickets::test_readiness_generation(&usable.app), pinned, "the admission is withdrawn");
    let refused = packaged_list(&mut usable, &scope);
    assert_eq!(refused["result"]["isError"], true, "the signed-out turn's read is refused: {refused}");
}

/// Each of these is an answer about who is signed in, so the bound turn loses its tools on the
/// tick that adopts it: another process's sign-out in progress, a different saved login, and a
/// verified check whose proof no longer matches this window's login.
#[test]
fn background_sign_in_checks_that_answer_end_the_assistants_turn_at_once() {
    use crate::account::live_account::Check;
    for case in ["sign-out in progress elsewhere", "different login", "proof mismatch"] {
        let mut usable = Goal::new();
        let account = install_live_account(&mut usable);
        adopt_account(&mut usable);
        let (scope, generation, _bound, pinned) = live_bound_turn(&mut usable);
        match case {
            "sign-out in progress elsewhere" => account.background_check(Check::SignOutInProgressElsewhere),
            "different login" => account.background_check(Check::DifferentLogin),
            _ => {
                account.background_check(Check::Clean);
                account.move_the_proof();
            }
        }
        adopt_account(&mut usable);
        assert_ne!(ui::work_items_session::context(&mut usable.app).generation(), generation, "{case}: the window generation stayed");
        assert_ne!(usable.state()["workItemsReady"], true, "{case}: the window is still ready");
        assert_ne!(ui::tickets::test_readiness_generation(&usable.app), pinned, "{case}: the admission was kept");
        let refused = packaged_list(&mut usable, &scope);
        assert_eq!(refused["result"]["isError"], true, "{case}: the turn's read is refused: {refused}");
    }
}

/// Hand a goal over with the panel's own message under a request id of its choosing, and wait
/// for its recorded receipt.
#[cfg(unix)]
fn delegate_request_as(fixture: &mut Goal, request: &str, description: &str, design: &str) -> Value {
    let context = fixture.state()["workItemsContext"].clone();
    fixture.send(json!({"type":"ticket_work_items_delegate_goal","context":context,"request":request,
        "draft":{"description":description,"design":design,"requirements":[],"extract":false}}))
        .expect("the native handoff admits a goal");
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        fixture.app.logic(&fixture.ctx);
        ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
        let receipt = fixture.state()["workItems"]["definitionReceipt"].clone();
        if receipt["request"] == request && receipt["status"].as_str().is_some() {
            return receipt;
        }
        assert!(Instant::now() < deadline, "waiting for the goal receipt {request}: {receipt}");
        std::thread::yield_now();
    }
}

/// Drive the owner frames until the active conversation has no running turn and is Ready.
#[cfg(unix)]
fn wait_chat_idle(fixture: &mut Goal) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        fixture.frame(vec![], false, |_| {});
        fixture.app.logic(&fixture.ctx);
        ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
        let active_turn = ui::agent_chat::test_turn_flag(&fixture.app)
            .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed));
        if fixture.app.agent_chat.state() == ui::agent_chat::State::Ready && !active_turn {
            return;
        }
        assert!(Instant::now() < deadline, "the turn did not end: state {:?}, active turn {active_turn}",
            fixture.app.agent_chat.state());
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Settle one packaged Work Items call, approving its card when one is shown.
#[cfg(unix)]
fn settle_work_call(app: &mut SolveApp, ctx: &egui::Context, reply: std::sync::mpsc::Receiver<Value>) -> Value {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(handle) = ui::agent_chat::test_pump_in_app_tools(app) {
            ui::agent_chat::approve(app, handle, true);
        }
        app.logic(ctx);
        if let Ok(value) = reply.try_recv() {
            return value;
        }
        assert!(Instant::now() < deadline, "the packaged Work Items call did not answer");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A test message in a conversation, so the person sees earlier messages there.
#[cfg(unix)]
fn earlier_message(app: &mut SolveApp, text: &str) {
    app.agent_chat.items.push(ui::agent_chat::Item::User {
        text: text.into(),
        image: false,
        pictures: Vec::new(),
        context: Default::default(),
        files: Vec::new(),
    });
}

/// (a) Goal 1's conversation follows into its contribution copy; after the turn ends the
/// person returns to the main design tab. Handing goal 2 releases the idle copy-tab hold (its
/// history stays there), binds goal 2, and refuses a later Work Items call from the old chat.
#[test]
#[cfg(unix)]
fn an_idle_copy_tab_hold_is_released_for_another_goal_and_the_old_chat_cannot_write() {
    use super::work_items_record_tests::save_bridge_fixture::SaveBridgeAccount;
    let mut usable = Goal::new();
    usable.app.preferences.ai_features = true;
    usable.app.preferences.ai_permissions = ui::agent_chat::agents::Mode::All;
    let (billing, scope) = SaveBridgeAccount::install_in(&mut usable.app, &usable.root, "alice");
    let record = ui::agent_chat::test_install_packaged_chat_plan(&mut usable.app, &usable.ctx, &[
        (100, "work_item_start_contribution", json!({})),
        (200, "work_item_list", json!({})),
    ]);
    ui::agent_chat::new_chat(&mut usable.app);
    drive_packaged_chat(&mut usable, &record, |lines, app| {
        !packaged_results(lines, "session/new").is_empty() && app.agent_chat.state() == ui::agent_chat::State::Ready
    });
    // Goal 1 is recorded and handed over; its first turn starts its own copy.
    let first = delegate_request_as(&mut usable, "first-goal", "Improve the first goal", "Box.sc");
    let goal1 = first["item"].as_str().expect("goal 1").to_owned();
    let auto = auto_open_assistant_action(&mut usable, &goal1, None);
    usable.send(auto).unwrap();
    await_preset(&mut usable);
    let turn = plan_turn(&mut usable, &record, 0);
    let started = settle_plan_call(&mut usable, &record, 901, &turn);
    assert_ne!(started["result"]["isError"], true, "goal 1 starts its contribution copy: {started}");
    let listed = settle_plan_call(&mut usable, &record, 902, &turn);
    assert_ne!(listed["result"]["isError"], true, "the same turn continues in its copy: {listed}");
    wait_chat_idle(&mut usable);
    assert_eq!(ui::agent_chat::test_handoff_pending(&usable.app), None, "the turn ended without a successor");
    assert_eq!(ui::work_items_session::test_active_binding(&usable.app).map(|(goal, _)| goal).as_deref(),
        Some(goal1.as_str()), "goal 1 stays bound in its idle conversation");
    let tabs: Vec<Option<String>> = ui::documents::open_sessions(&usable.app).iter()
        .map(|session| session.path.clone()).collect();
    let main_path = usable.root.join("Box.sc").to_string_lossy().into_owned();
    let main_index = tabs.iter().position(|path| path.as_deref() == Some(main_path.as_str()))
        .expect("the main design tab is open");
    let copy_index = tabs.iter().position(|path| path.as_deref() != Some(main_path.as_str()))
        .expect("the contribution copy opened its own tab");
    let active = ui::documents::control(&mut usable.app, &json!({}))["active"].as_u64().unwrap_or(9) as usize;
    assert_eq!(active, copy_index, "the conversation followed into the copy tab");
    // The person returns to the main design tab: the bound conversation stays in the copy tab.
    ui::documents::test_switch(&mut usable.app, main_index);
    assert_eq!(usable.app.session.path.as_deref(), Some(main_path.as_str()));
    settle_ready_window(&mut usable);
    // Goal 2 is handed over from the main design.
    ready_assistant(&mut usable);
    let second = delegate_request_as(&mut usable, "second-goal", "Improve the second goal", "Box.sc");
    let goal2 = second["item"].as_str().expect("goal 2").to_owned();
    let auto = auto_open_assistant_action(&mut usable, &goal2, None);
    usable.send(auto).expect("the idle copy-tab hold makes room for goal 2");
    await_preset(&mut usable);
    assert_eq!(ui::work_items_session::test_active_binding(&usable.app).map(|(goal, _)| goal).as_deref(),
        Some(goal2.as_str()), "the session is bound to goal 2");
    // The old conversation, now in the copy tab, cannot write for its old goal afterwards.
    ui::documents::test_switch(&mut usable.app, copy_index);
    assert_eq!(ui::work_items_session::test_active_binding(&usable.app).map(|(goal, _)| goal).as_deref(),
        Some(goal2.as_str()), "goal 2 stays bound while the old copy-tab chat is shown");
    let refs = usable.git.text(&["show-ref"]).unwrap();
    let billed = billing.began();
    let request = ui::agent_chat::test_in_app_tool_request(&mut usable.app, scope, true, json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{
            "name":"work_item.create","arguments":{"kind":"ticket","title":"From the old conversation"}}}
    ));
    let refused = settle_work_call(&mut usable.app, &usable.ctx, request);
    assert_eq!(refused["result"]["isError"], true, "the old conversation's call is refused: {refused}");
    assert_eq!(refused["result"]["structuredContent"]["errorDetails"]["code"], "WORK_CONVERSATION_ACTIVE", "{refused}");
    assert_eq!(usable.git.text(&["show-ref"]).unwrap(), refs, "the refused call recorded nothing");
    assert_eq!(billing.began(), billed, "the refused call opened no billing operation");
}

/// (b) Handing goal 2 while goal 1's turn still runs, and again while an approval waits, is
/// refused with the conversation sentence and leaves the goal 1 hold unchanged.
#[test]
#[cfg(unix)]
fn a_working_or_waiting_goal_conversation_still_refuses_another_handoff() {
    let sentence = "The Assistant already has a conversation in progress; start a new conversation there to continue with this goal.";
    // Running turn.
    let mut running = Goal::bare();
    ready_assistant(&mut running);
    let first = delegate_request_as(&mut running, "first-goal", "The first running goal", "Box.sc");
    let goal1 = first["item"].as_str().expect("goal 1").to_owned();
    let auto = auto_open_assistant_action(&mut running, &goal1, None);
    running.send(auto).unwrap();
    await_preset(&mut running);
    assert_eq!(running.app.agent_chat.state(), ui::agent_chat::State::Busy, "the first turn runs");
    let held = ui::work_items_session::test_active_binding(&running.app).expect("goal 1 bound");
    let second = delegate_request_as(&mut running, "second-goal", "A goal while the first runs", "Box.sc");
    let goal2 = second["item"].as_str().expect("goal 2").to_owned();
    let auto = auto_open_assistant_action(&mut running, &goal2, None);
    let refusal = running.send(auto).expect_err("a working conversation refuses the hand-off");
    assert_eq!(refusal, sentence);
    assert_eq!(ui::work_items_session::test_active_binding(&running.app), Some(held.clone()),
        "the goal 1 hold is unchanged");
    assert_eq!(held.0, goal1);
    // Approval waiting: the turn stopped, one approval question remains unanswered.
    let mut waiting = Goal::bare();
    ready_assistant(&mut waiting);
    let first = delegate_request_as(&mut waiting, "first-goal", "The first waiting goal", "Box.sc");
    let goal1 = first["item"].as_str().expect("goal 1").to_owned();
    let auto = auto_open_assistant_action(&mut waiting, &goal1, None);
    waiting.send(auto).unwrap();
    await_preset(&mut waiting);
    ui::agent_chat::test_stop_turn(&mut waiting.app);
    ready_assistant(&mut waiting);
    waiting.app.agent_chat.items.push(ui::agent_chat::Item::Approval {
        id: 1,
        title: "Allow a step".into(),
        tool: "Allow a step".into(),
        details: None,
        allow_always: false,
        answer: None,
    });
    let held = ui::work_items_session::test_active_binding(&waiting.app).expect("goal 1 bound");
    let second = delegate_request_as(&mut waiting, "second-goal", "A goal while approval waits", "Box.sc");
    let goal2 = second["item"].as_str().expect("goal 2").to_owned();
    let auto = auto_open_assistant_action(&mut waiting, &goal2, None);
    let refusal = waiting.send(auto).expect_err("a waiting approval refuses the hand-off");
    assert_eq!(refusal, sentence);
    assert_eq!(ui::work_items_session::test_active_binding(&waiting.app), Some(held.clone()),
        "the goal 1 hold is unchanged");
    assert_eq!(held.0, goal1);
}

/// (c) The active chat has earlier messages and is idle: a new conversation starts and the
/// hand-off is accepted.
#[test]
#[cfg(unix)]
fn an_idle_active_chat_with_earlier_messages_is_replaced_for_a_handoff() {
    let mut usable = Goal::bare();
    ready_assistant(&mut usable);
    earlier_message(&mut usable.app, "An earlier question");
    let receipt = delegate_request_as(&mut usable, "next-goal", "Improve the bracket", "Box.sc");
    let goal = receipt["item"].as_str().expect("goal").to_owned();
    let auto = auto_open_assistant_action(&mut usable, &goal, None);
    usable.send(auto).expect("the idle earlier conversation makes room for the hand-off");
    // The replacement session opens; the test backend reports Ready.
    ready_assistant(&mut usable);
    await_preset(&mut usable);
    assert_eq!(ui::work_items_session::test_active_binding(&usable.app).map(|(goal, _)| goal).as_deref(),
        Some(goal.as_str()));
    let messages: Vec<String> = usable.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::User { text, .. } => Some(text.clone()),
        _ => None,
    }).collect();
    assert!(!messages.iter().any(|text| text == "An earlier question"),
        "the earlier conversation was replaced: {messages:?}");
    assert_eq!(messages.len(), 1, "only the hand-off's own preset was sent: {messages:?}");
    assert!(messages[0].contains("contribution copy"), "{messages:?}");
}

/// (d) Text typed in the message box refuses the hand-off and leaves the draft there.
#[test]
fn a_typed_draft_refuses_the_handoff_and_stays_in_the_box() {
    let mut usable = Goal::bare();
    ready_assistant(&mut usable);
    earlier_message(&mut usable.app, "An earlier question");
    usable.app.agent_chat.input = "An unsent draft".into();
    let receipt = delegate(&mut usable);
    let goal = receipt["item"].as_str().expect("goal");
    let auto = auto_open_assistant_action(&mut usable, goal, None);
    let _ = usable.send(auto);
    pump_until(&mut usable, |fixture| {
        fixture.state()["workItemsHandoffNotice"].as_str()
            .is_some_and(|notice| notice.contains("already has a conversation"))
    });
    assert_eq!(usable.app.agent_chat.input, "An unsent draft", "the draft stays in the box");
    assert_eq!(usable.app.agent_chat.items.iter().filter(|item| matches!(item,
        ui::agent_chat::Item::User { text, .. } if text == "An earlier question")).count(), 1,
        "the earlier conversation was not replaced");
    assert_eq!(ui::work_items_session::test_active_binding(&usable.app), None,
        "no conversation was bound");
}

/// A chat that is not the Assistant this package ships can never take a goal, so a hand-off gives
/// up nothing of it: its earlier messages stay, it is not restarted, and the refusal is the plain
/// one from before room could be made. (Making room first replaced its idle conversation and
/// then refused the hand-off anyway.)
#[test]
fn a_handoff_gives_up_nothing_of_a_chat_that_is_not_the_builtin_assistant() {
    use ui::agent_chat::backend::{ChatBackend, Event, PromptPart};
    struct Other;
    impl ChatBackend for Other {
        fn poll(&mut self) -> Vec<Event> { Vec::new() }
        fn prompt(&mut self, _: &[PromptPart]) {}
        fn cancel(&mut self) {}
        fn new_session(&mut self) {}
        fn answer_permission(&mut self, _: u64, _: Option<&str>) {}
        fn authenticate(&mut self, _: &str) {}
        fn shutdown(&mut self, _: bool) {}
    }
    let mut usable = Goal::bare();
    usable.app.preferences.ai_features = true;
    ui::agent_chat::install_test_backend_other(&mut usable.app, Box::new(Other));
    earlier_message(&mut usable.app, "A question for another agent");
    let receipt = delegate_request_as(&mut usable, "other-chat-goal", "Improve the bracket", "Box.sc");
    let goal = receipt["item"].as_str().expect("the recorded goal").to_owned();
    let auto = auto_open_assistant_action(&mut usable, &goal, None);
    let _ = usable.send(auto);
    pump_until(&mut usable, |fixture| fixture.state()["workItemsHandoffNotice"].is_string());
    let texts = |fixture: &Goal| -> Vec<String> {
        fixture.app.agent_chat.items.iter().filter_map(|item| match item {
            ui::agent_chat::Item::User { text, .. } => Some(text.clone()),
            _ => None,
        }).collect()
    };
    assert_eq!(texts(&usable), ["A question for another agent"], "the other agent's conversation is untouched");
    assert_eq!(usable.app.agent_chat.state(), ui::agent_chat::State::Ready, "and it was not restarted");
    assert!(ui::agent_chat::test_handoff_pending(&usable.app).is_none(), "it gets no hand-off");
    assert!(ui::work_items_session::test_active_binding(&usable.app).is_none(), "and no goal is bound to it");
    // A person's own press on the goal is answered the same way, and gives up nothing either.
    pump_until(&mut usable, |fixture| ui::tickets::test_handoff_attempt_id(&fixture.app).is_none());
    let press = open_assistant_action(&mut usable, &goal, None);
    let _ = usable.send(press);
    pump_until(&mut usable, |fixture| ui::tickets::test_handoff_attempt_id(&fixture.app).is_none());
    assert_eq!(texts(&usable), ["A question for another agent"], "a person's press leaves it untouched too");
    assert_eq!(usable.app.agent_chat.state(), ui::agent_chat::State::Ready);
}

/// (e) The owning conversation was replaced in place (the reset path without a release): the
/// orphaned hold is released and the hand-off is accepted.
#[test]
fn an_orphaned_hold_from_a_replaced_chat_is_released_for_a_handoff() {
    let mut usable = Goal::bare();
    usable.app.preferences.ai_features = true;
    ready_assistant(&mut usable);
    let receipt = delegate_request_as(&mut usable, "orphan-goal", "Improve the bracket", "Box.sc");
    let goal = receipt["item"].as_str().expect("goal").to_owned();
    // End the recording's auto-open attempt; this test presses Open Assistant itself.
    ui::agent_chat::cancel(&mut usable.app);
    ready_assistant(&mut usable);
    let existing = ui::work_items_session::bind(&mut usable.app, &goal).unwrap();
    assert_eq!(existing.goal(), goal);
    earlier_message(&mut usable.app, "A message the replaced chat held");
    // Replacing the design in place replaces its conversation without releasing the hold.
    let box_path = usable.root.join("Box.sc").to_string_lossy().into_owned();
    usable.app.run("doc.open", json!({"path": box_path})).unwrap();
    assert!(ui::work_items_session::test_active_binding(&usable.app).is_some(),
        "the hold is orphaned: no tab's chat has its conversation any more");
    ready_assistant(&mut usable);
    settle_ready_window(&mut usable);
    let action = open_assistant_action(&mut usable, &goal, None);
    usable.send(action).expect("the orphaned hold is released for the hand-off");
    ready_assistant(&mut usable);
    await_preset(&mut usable);
    assert_eq!(ui::work_items_session::test_active_binding(&usable.app).map(|(goal, _)| goal).as_deref(),
        Some(goal.as_str()));
}

/// (f) Open Assistant on the same goal after Stop, when the chat that worked on it is idle:
/// the idle conversation is replaced and the hand-off is accepted.
#[test]
#[cfg(unix)]
fn open_assistant_on_the_same_goal_after_stop_replaces_the_idle_chat() {
    let mut usable = Goal::bare();
    ready_assistant(&mut usable);
    let receipt = delegate_request_as(&mut usable, "first-goal", "Improve the bracket", "Box.sc");
    let goal = receipt["item"].as_str().expect("goal").to_owned();
    let auto = auto_open_assistant_action(&mut usable, &goal, None);
    usable.send(auto).unwrap();
    await_preset(&mut usable);
    let first = ui::work_items_session::test_active_binding(&usable.app).expect("goal bound");
    // Stop: the turn is no longer running; the chat that worked on the goal is idle.
    ui::agent_chat::cancel(&mut usable.app);
    ui::agent_chat::test_stop_turn(&mut usable.app);
    ready_assistant(&mut usable);
    let press = open_assistant_action(&mut usable, &goal, None);
    usable.send(press).expect("Open Assistant on the same goal is accepted after Stop");
    ready_assistant(&mut usable);
    await_preset(&mut usable);
    let now = ui::work_items_session::test_active_binding(&usable.app).expect("goal bound again");
    assert_eq!(now.0, goal);
    assert_ne!(now.1, first.1, "the hand-off started a new conversation");
    let messages: Vec<String> = usable.app.agent_chat.items.iter().filter_map(|item| match item {
        ui::agent_chat::Item::User { text, .. } => Some(text.clone()),
        _ => None,
    }).collect();
    assert_eq!(messages.len(), 1, "the stopped conversation was replaced by the hand-off preset: {messages:?}");
    assert!(messages[0].contains("contribution copy"), "{messages:?}");
}

const NO_MODEL_NOTICE: &str = "The Assistant has no AI model connected yet. Open Connections, then sign in to a plan or add an API key. Your goal is saved: once a model is connected, press Open Assistant on the goal.";
const GENERIC_NOT_READY_NOTICE: &str = "The goal could not be opened for the assistant. Retry from Tickets.";

/// (a) A hand-off with no model connected says so, offers the Connections action, records the
/// goal, starts no turn and ends the hold — for the form's auto-open and a person's Open Assistant.
#[test]
fn a_handoff_with_no_model_connected_says_where_to_connect_and_offers_its_action() {
    for press in ["auto-open", "open assistant"] {
        let mut fixture = Goal::bare();
        fixture.app.preferences.ai_features = true;
        ready_assistant(&mut fixture);
        ui::agent_chat::test_set_chat_state(&mut fixture.app, ui::agent_chat::State::NeedsAuth);
        let receipt = delegate(&mut fixture);
        assert_eq!(receipt["status"], "recorded", "{press}: {receipt}");
        let goal = receipt["item"].as_str().expect("the recorded goal").to_owned();
        let action = if press == "auto-open" {
            auto_open_assistant_action(&mut fixture, &goal, None)
        } else {
            // End the recording's auto-open attempt; the person presses Open Assistant itself.
            ui::agent_chat::cancel(&mut fixture.app);
            ready_assistant(&mut fixture);
            ui::agent_chat::test_set_chat_state(&mut fixture.app, ui::agent_chat::State::NeedsAuth);
            open_assistant_action(&mut fixture, &goal, None)
        };
        fixture.send(action).unwrap_or_else(|error| panic!("{press}: the open is accepted for its refusal: {error}"));
        pump_until(&mut fixture, |fixture| {
            fixture.state()["workItemsHandoffNotice"] == NO_MODEL_NOTICE && !handoff_under_way(fixture)
        });
        let state = fixture.state();
        assert_eq!(state["workItemsHandoffNotice"], NO_MODEL_NOTICE, "{press}: {state}");
        assert_eq!(state["workItemsHandoffAction"], "open_connections", "{press}: {state}");
        assert!(!fixture.app.agent_chat.items.iter().any(|item| matches!(item, ui::agent_chat::Item::User { .. })),
            "{press}: no turn starts without a model");
        assert_eq!(ui::work_items_session::test_active_binding(&fixture.app), None, "{press}: no session is bound");
    }
}

/// (b) The page message opens the Assistant unfolded, raises the one-shot signal each time, and
/// starts no sign-in or write by itself.
#[test]
fn the_tickets_open_connections_message_opens_the_assistant_and_raises_the_signal() {
    let mut fixture = Goal::bare();
    fixture.app.preferences.ai_features = true;
    ready_assistant(&mut fixture);
    ui::agent_chat::test_set_chat_state(&mut fixture.app, ui::agent_chat::State::NeedsAuth);
    fixture.app.agent_chat.open = false;
    fixture.app.preferences.agent_chat_minimized = true;
    let signal = |fixture: &mut Goal| -> u64 {
        serde_json::from_str::<Value>(&ui::agent_chat::web::state(&mut fixture.app)).unwrap()
            .get("openConnections").and_then(Value::as_u64).unwrap_or(0)
    };
    let before = signal(&mut fixture);
    let refs = fixture.git.text(&["show-ref"]).unwrap();
    fixture.send(json!({"type":"ticket_work_items_open_connections"})).unwrap();
    assert!(fixture.app.agent_chat.open, "the Assistant is opened");
    assert!(!fixture.app.preferences.agent_chat_minimized, "the Assistant is not minimized");
    let once = signal(&mut fixture);
    assert!(once > before, "the one-shot signal changed: {before} -> {once}");
    let page: Value = serde_json::from_str(&ui::agent_chat::web::state(&mut fixture.app)).unwrap();
    assert!(page["connect"]["login"].is_null(), "no sign-in was started: {page}");
    assert_eq!(fixture.app.agent_chat.state(), ui::agent_chat::State::NeedsAuth, "the chat state is unchanged");
    assert_eq!(fixture.git.text(&["show-ref"]).unwrap(), refs, "nothing was recorded");
    assert_eq!(ui::work_items_session::test_active_binding(&fixture.app), None, "no session was bound");
    assert!(ui::agent_chat::test_turn_flag(&fixture.app).is_none(), "no turn was started");
    fixture.send(json!({"type":"ticket_work_items_open_connections"})).unwrap();
    assert_eq!(signal(&mut fixture), once + 1, "sending it twice raises the signal twice");
}

/// (c) Every other refusal cause keeps today's generic sentence and carries no action.
#[test]
fn a_handoff_refused_for_another_cause_keeps_the_generic_sentence_without_an_action() {
    use ui::agent_chat::backend::{ChatBackend, Event, PromptPart};
    struct Other;
    impl ChatBackend for Other {
        fn poll(&mut self) -> Vec<Event> { Vec::new() }
        fn prompt(&mut self, _: &[PromptPart]) {}
        fn cancel(&mut self) {}
        fn new_session(&mut self) {}
        fn answer_permission(&mut self, _: u64, _: Option<&str>) {}
        fn authenticate(&mut self, _: &str) {}
        fn shutdown(&mut self, _: bool) {}
    }
    for cause in ["busy", "failed", "exited", "other agent"] {
        let mut fixture = Goal::bare();
        fixture.app.preferences.ai_features = true;
        if cause == "other agent" {
            ui::agent_chat::install_test_backend_other(&mut fixture.app, Box::new(Other));
        } else {
            ready_assistant(&mut fixture);
            let state = match cause {
                "busy" => ui::agent_chat::State::Busy,
                "failed" => ui::agent_chat::State::Failed,
                _ => ui::agent_chat::State::Exited,
            };
            ui::agent_chat::test_set_chat_state(&mut fixture.app, state);
        }
        let receipt = delegate(&mut fixture);
        let goal = receipt["item"].as_str().expect("the recorded goal");
        let action = auto_open_assistant_action(&mut fixture, goal, None);
        let _ = fixture.send(action);
        let expected = match cause {
            // A busy chat is refused by the existing can_start check with the conversation sentence.
            "busy" => "The Assistant already has a conversation in progress; start a new conversation there to continue with this goal.",
            _ => GENERIC_NOT_READY_NOTICE,
        };
        pump_until(&mut fixture, |fixture| {
            fixture.state()["workItemsHandoffNotice"] == expected
        });
        let state = fixture.state();
        assert_eq!(state["workItemsHandoffNotice"], expected, "{cause}: {state}");
        assert!(state["workItemsHandoffAction"].is_null(), "{cause}: no action is offered: {state}");
        assert_eq!(ui::work_items_session::test_active_binding(&fixture.app), None, "{cause}: no session is bound");
    }
}

/// (d) Once a model is connected, Open Assistant starts the turn and clears the no-model notice
/// and its action.
#[test]
fn connecting_a_model_then_opening_the_assistant_starts_the_turn_and_clears_the_notice() {
    let mut fixture = Goal::bare();
    fixture.app.preferences.ai_features = true;
    ready_assistant(&mut fixture);
    ui::agent_chat::test_set_chat_state(&mut fixture.app, ui::agent_chat::State::NeedsAuth);
    let receipt = delegate(&mut fixture);
    let goal = receipt["item"].as_str().expect("the recorded goal").to_owned();
    let auto = auto_open_assistant_action(&mut fixture, &goal, None);
    fixture.send(auto).unwrap();
    pump_until(&mut fixture, |fixture| {
        fixture.state()["workItemsHandoffAction"] == "open_connections" && !handoff_under_way(fixture)
    });
    // The person connects a model; the same goal's Open Assistant press now starts its turn.
    ready_assistant(&mut fixture);
    let press = open_assistant_action(&mut fixture, &goal, None);
    fixture.send(press).unwrap();
    await_preset(&mut fixture);
    assert_eq!(ui::work_items_session::test_active_binding(&fixture.app).map(|(goal, _)| goal).as_deref(),
        Some(goal.as_str()), "the goal is bound and its turn starts");
    let state = fixture.state();
    assert!(state["workItemsHandoffNotice"].is_null(), "the no-model notice is cleared: {state}");
    assert!(state["workItemsHandoffAction"].is_null(), "the no-model action is cleared: {state}");
}

/// The Connections request counter belongs to the window: a request in another design tab raises
/// it, and switching back never lowers it under the count the page has seen.
#[test]
fn the_open_connections_signal_belongs_to_the_window_across_design_tabs() {
    let mut fixture = Goal::bare();
    fixture.app.preferences.ai_features = true;
    ready_assistant(&mut fixture);
    ui::agent_chat::test_set_chat_state(&mut fixture.app, ui::agent_chat::State::NeedsAuth);
    let signal = |fixture: &mut Goal| -> u64 {
        serde_json::from_str::<Value>(&ui::agent_chat::web::state(&mut fixture.app)).unwrap()
            .get("openConnections").and_then(Value::as_u64).unwrap_or(0)
    };
    fixture.send(json!({"type":"ticket_work_items_open_connections"})).unwrap();
    let first = signal(&mut fixture);
    assert!(first > 0, "the first request raises the counter: {first}");
    let first_path = fixture.app.session.path.clone().expect("the first design's path");
    let other = fixture.root.join("Other.sc");
    std::fs::copy(fixture.root.join("Box.sc"), &other).unwrap();
    let mut second = Session::default();
    second.path = Some(other.to_string_lossy().into_owned());
    second.mark_saved();
    ui::documents::open_tab(&mut fixture.app, second).unwrap();
    assert_eq!(fixture.app.session.path.as_deref(), other.to_str(), "the second design tab is shown");
    fixture.send(json!({"type":"ticket_work_items_open_connections"})).unwrap();
    let second_signal = signal(&mut fixture);
    assert!(second_signal > first, "a request on another design raises the window counter: {first} -> {second_signal}");
    let first_index = ui::documents::open_sessions(&fixture.app).iter()
        .position(|session| session.path.as_deref() == Some(first_path.as_str()))
        .expect("the first design tab stays open");
    ui::documents::test_switch(&mut fixture.app, first_index);
    assert_eq!(signal(&mut fixture), second_signal, "switching back keeps the count the page has seen");
}
