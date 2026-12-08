use std::{path::PathBuf, time::{Duration, Instant}};

use intcad_entitlement::Refusal;
use intcad_project::work_items::{Git, Item, Link, format};
use serde_json::{Value, json};
use solidcraft_engine::Session;
use solidcraft_ui_egui::{self as ui, account::{AccountPort, AccountView, DeleteAccountGuide, DeviceCode, OwnModelView}};

use super::{AssistantWeb, SolveApp};

const GOAL_REF: &str = "refs/heads/task/goal";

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
}

struct Goal {
    app: SolveApp,
    web: AssistantWeb,
    ctx: egui::Context,
    root: PathBuf,
    git: Git,
    tip: String,
}

impl Drop for Goal {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Goal {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("intcad-goal-host-{}", format::new_id()));
        std::fs::create_dir(&root).unwrap();
        let output = std::process::Command::new("git").current_dir(&root).args(["init", "-qb", "main"]).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let git = Git::open(&root).unwrap();
        git.text(&["config", "user.name", "Goal Host Test"]).unwrap();
        git.text(&["config", "user.email", "goal-host@example.invalid"]).unwrap();
        let path = root.join("Box.sc");
        let mut session = Session::default();
        session.execute("solid.box", &json!({"length": 2, "width": 3, "height": 4})).unwrap();
        std::fs::write(&path, solidcraft_engine::io::write_design(&session.doc)).unwrap();
        intcad_project::project::attach(&path).unwrap();
        git.text(&["add", "-A"]).unwrap();
        git.text(&["commit", "-qm", "checkout"]).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let mut goal = Item::new("goal".into(), "goal", "Bounded volume".into());
        goal.links.push(Link { rel: "requires".into(), id: "limit".into(), extra: Default::default() });
        let mut requirement = Item::new("limit".into(), "requirement", "Volume limit".into());
        requirement.extra.insert("volume_limit".into(), json!({"path":"Box.sc","max_mm3":25}));
        let tree = git.tree_from(Some(&head), &[goal, requirement].map(|item| (Item::path(&item.id), Some(format::item_bytes(&item).unwrap())))).unwrap();
        let tip = git.commit_object(&tree, &[head], "goal").unwrap();
        git.text(&["update-ref", GOAL_REF, &tip]).unwrap();

        session.path = Some(path.to_string_lossy().into_owned());
        session.mark_saved();
        let mut app = SolveApp::new(session, Default::default());
        app.account = ui::account::State::with_port(Box::new(Account));
        app.home.open = false;
        app.preferences.right_rail = true;
        app.preferences.part_tickets = true;
        app.preferences.right_rail_open = "tickets".into();
        ui::tickets::set_host(&mut app, true);
        let mut web = AssistantWeb::tickets();
        web.shown = true;
        let ctx = egui::Context::default();
        ui::fonts::setup_bundled_fonts(&ctx);
        web.finish_goal_frame(&mut app, &ctx);
        web.logic(&mut app, &ctx);
        web.receive(&mut app, &ctx, r#"{"type":"ready"}"#);
        let mut fixture = Self { app, web, ctx, root, git, tip };
        let snapshot = fixture.state();
        fixture.post(json!({"type":"ticket_work_items_open","context":snapshot["workItemsContext"],"id":"goal"}));
        fixture
    }

    fn state(&mut self) -> Value {
        serde_json::from_str(&ui::tickets::page_state(&mut self.app)).unwrap()
    }

    fn post(&mut self, payload: Value) {
        self.web.receive(&mut self.app, &self.ctx, &payload.to_string());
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

    fn settle(&mut self) {
        self.ready();
        self.web.logic(&mut self.app, &self.ctx);
        self.web.finish_goal_frame(&mut self.app, &self.ctx);
    }

    fn prepare_confirmation(&mut self) {
        let review = self.request("review", "review");
        self.post(review);
        self.settle();
        let reply = self.state()["workItemsGoal"]["review"].clone();
        assert_eq!(reply["canConfirm"], true, "{reply}");
        let mut confirm = self.request("confirm", "confirm");
        confirm["review"] = reply["id"].clone();
        confirm["tree"] = reply["tree"].clone();
        self.post(confirm);
        self.ready();
        self.assert_not_published();
    }

    fn assert_not_published(&self) {
        assert_eq!(self.git.resolve(GOAL_REF).unwrap(), self.tip, "the real owner publication gate updated the goal ref");
    }

    fn frame(&mut self, events: Vec<egui::Event>, os_close: bool, action: impl FnOnce(&mut SolveApp)) {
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
    }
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
fn tickets_goal_host_ready_worker_cannot_publish_on_os_close_with_unsaved_prompt() {
    let mut goal = Goal::new();
    goal.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    assert!(goal.app.session.is_dirty());
    goal.prepare_confirmation();
    goal.frame(vec![], true, |_| {});
    assert!(!goal.app.quit_requested, "OS close asked about the unsaved design");
    assert!(ui::documents::any_dirty(&goal.app));
    goal.assert_not_published();
    assert_eq!(goal.state()["workItemsGoalBusy"], false);
    goal.frame(vec![], false, |app| ui::documents::answer_prompt(app, ui::documents::Answer::Cancel));
    goal.assert_not_published();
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
fn tickets_goal_host_ready_worker_can_publish_in_the_still_visible_frame() {
    let mut goal = Goal::new();
    goal.prepare_confirmation();
    let (git, original) = (goal.git.clone(), goal.tip.clone());
    goal.frame(vec![], false, move |_| {
        assert_eq!(git.resolve(GOAL_REF).unwrap(), original, "logic must not publish before this frame lays out the rail");
    });
    let tip = goal.git.resolve(GOAL_REF).unwrap();
    assert_ne!(tip, goal.tip);
    assert_eq!(goal.state()["workItemsGoal"]["publication"]["receipt"]["commit"], tip);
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
    goal.post(json!({"type":"ready"}));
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

fn prepare_delivery(before: impl FnOnce(&mut Goal)) -> (Goal, String, Value) {
    use intcad_project::work_items::{deliver::{self, Confirm}, integrate::Integration};
    let mut fixture = Goal::new();
    let git = fixture.git.clone();
    let base = git.resolve(DELIVERY_REF).unwrap();
    let review = Integration::start(&fixture.root, GOAL_REF, "main").unwrap()
        .finish_review(Some("goal"), "review\n").unwrap();
    let delivery = deliver::deliver(&fixture.root, &Confirm {
        item: "goal".into(), source: fixture.tip.clone(), target_ref: DELIVERY_REF.into(), target: base.clone(),
        candidate: review.tree, review: review.review,
    }, "original", "approved").unwrap();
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
        "item":"goal","target":DELIVERY_REF,"tip":delivery.commit}));
    let history = loop {
        ui::tickets::poll_background(&mut fixture.app, &fixture.ctx);
        let history = fixture.state()["workItems"]["history"].clone();
        if history["status"] == "receipts" { break history; }
        assert!(Instant::now() < until, "receipt scan did not complete: {history}");
        std::thread::yield_now();
    };
    before(&mut fixture);
    let page = fixture.state()["workItemsGoalPage"].clone();
    let preview = json!({"type":"ticket_work_items_delivery_change_preview", "page":page, "context":context,
        "generation":history["generation"], "item":"goal","target":DELIVERY_REF,"tip":delivery.commit,"request":"delivery-review",
        "commit":delivery.commit,"receiptPath":delivery.receipt,"change":{"operation":"undo"}});
    fixture.post(preview);
    assert_eq!(fixture.state()["workItemsDeliveryChange"]["status"], "pending", "native preview was not admitted");
    fixture.settle();
    let state = fixture.state();
    assert_eq!(state["workItemsDeliveryChange"]["status"], "delivery_ready", "{state}");
    let view = &state["workItemsDeliveryChange"]["review"];
    assert_eq!(view["commit"], delivery.commit);
    assert_eq!(git.resolve(DELIVERY_REF).unwrap(), delivery.commit);
    let mut confirm = json!({"type":"ticket_work_items_delivery_change_confirm", "page":page, "context":context,
        "item":"goal","tip":delivery.commit,"request":"delivery-confirm","review":view["id"],"exclusive":true});
    if view["parents"].as_array().unwrap().len() == 2 { confirm["mainline"] = 1.into(); }
    fixture.post(confirm.clone());
    fixture.ready();
    assert_eq!(git.resolve(DELIVERY_REF).unwrap(), delivery.commit, "worker must not publish");
    (fixture, delivery.commit, confirm)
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
fn tickets_delivery_host_drops_ready_confirmation_on_os_close_with_unsaved_prompt() {
    let (mut fixture, tip, _) = prepare_delivery(|_| {});
    fixture.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    fixture.frame(vec![], true, |_| {});
    assert!(!fixture.app.quit_requested && ui::documents::any_dirty(&fixture.app));
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), tip);
    assert_eq!(fixture.state()["workItemsGoalBusy"], false);
    fixture.frame(vec![], false, |app| ui::documents::answer_prompt(app, ui::documents::Answer::Cancel));
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), tip);
}

#[test]
fn tickets_delivery_host_records_only_in_the_visible_post_layout_frame() {
    let (mut fixture, tip, _) = prepare_delivery(|_| {});
    let git = fixture.git.clone();
    fixture.frame(vec![], false, |_| assert_eq!(git.resolve(DELIVERY_REF).unwrap(), tip));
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
    assert_eq!(fixture.git.resolve(DELIVERY_REF).unwrap(), tip);
    assert_eq!(fixture.state()["workItemsDeliveryChange"]["result"]["status"], "stale");
}
