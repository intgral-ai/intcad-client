//! T5: start a contribution from Tickets without the Git CLI. Real Git and a headless native
//! owner; the page IPC plan -> start -> open path, its stale and signed-out refusals, and the exact
//! launch command line are exercised through the same host functions the WebView calls.

use std::{path::PathBuf, sync::{Arc, Mutex}, time::{Duration, Instant}};

use intcad_entitlement::Refusal;
use intcad_project::work_items::{CreateDraft, Git, WorkItems, format};
use serde_json::{Value, json};

use super::test_support::Temp;
use solidcraft_engine::Session;
use solidcraft_ui_egui::{self as ui, account::{AccountPort, AccountView, DeleteAccountGuide, DeviceCode, OwnModelView}};

use super::{AssistantWeb, SolveApp};

struct Account {
    signed_in: bool,
}

impl AccountPort for Account {
    fn view(&self) -> AccountView {
        AccountView {
            signed_in: self.signed_in,
            account_label: self.signed_in.then(|| "alice".into()),
            ..AccountView::signed_out()
        }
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

struct Contribution {
    app: SolveApp,
    web: AssistantWeb,
    ctx: egui::Context,
    root: PathBuf,
    git: Git,
    item: String,
    task_tip: String,
    worktrees: Vec<PathBuf>,
    launched: Arc<Mutex<Option<ui::tickets::ContributionLaunch>>>,
    // Fields drop after Drop::drop in declaration order; the owned folder goes last.
    #[allow(dead_code)] // owned for its Drop, never otherwise read
    root_owner: Temp,
}

impl Drop for Contribution {
    fn drop(&mut self) {
        for worktree in &self.worktrees {
            let _ = self.git.text(&["worktree", "remove", "--force", worktree.to_str().unwrap()]);
            let _ = std::fs::remove_dir_all(worktree);
        }
        let _ = self.git.text(&["worktree", "prune"]);
    }
}

impl Contribution {
    fn new(signed_in: bool) -> Self {
        let root_owner = Temp::new("contribution-host");
        let root = root_owner.to_path_buf();
        let output = std::process::Command::new("git").current_dir(&root).args(["init", "-qb", "main"]).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let git = Git::open(&root).unwrap();
        git.text(&["config", "user.name", "Contribution Host Test"]).unwrap();
        git.text(&["config", "user.email", "contribution-host@example.invalid"]).unwrap();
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
        let created = store.create_as(
            &intcad_project::work_items::Actor::human("test").unwrap(),
            CreateDraft {
                kind: "ticket".into(), title: "Deliver the bracket".into(), ..Default::default()
            },
        ).unwrap();
        let item = created.item.id;
        let task_tip = created.commit;

        session.path = Some(path.to_string_lossy().into_owned());
        session.mark_saved();
        let mut app = SolveApp::new(session, Default::default());
        app.account = ui::account::State::with_port(Box::new(Account { signed_in }));
        app.home.open = false;
        app.preferences.right_rail = true;
        app.preferences.part_tickets = true;
        app.preferences.unreleased_features = true;
        app.preferences.right_rail_open = "tickets".into();
        ui::tickets::set_host(&mut app, true);
        let launched = Arc::new(Mutex::new(None));
        let captured = launched.clone();
        app.services.launch_contribution = Some(Box::new(move |launch| {
            *captured.lock().unwrap() = Some(launch.clone());
            Ok(())
        }));
        let mut web = AssistantWeb::tickets();
        web.shown = true;
        let ctx = egui::Context::default();
        ui::fonts::setup_bundled_fonts(&ctx);
        web.finish_goal_frame(&mut app, &ctx);
        web.logic(&mut app, &ctx);
        let generation = ui::tickets::test_page_generation(&app);
        web.receive(&mut app, &ctx, &format!(r#"{{"type":"ready","generation":"{generation}"}}"#));
        let mut fixture = Self {
            app, web, ctx, root, git, item, task_tip,
            worktrees: Vec::new(), launched, root_owner,
        };
        let snapshot = fixture.state();
        let context = snapshot["workItemsContext"].as_str().unwrap().to_string();
        let item = fixture.item.clone();
        fixture.post(json!({"type":"ticket_work_items_open", "context":context, "id":item}));
        fixture.settle_read();
        fixture
    }

    fn state(&mut self) -> Value {
        serde_json::from_str(&ui::tickets::page_state(&mut self.app)).unwrap()
    }

    fn post(&mut self, payload: Value) {
        let message = crate::assistant_ticket_writes_tests::stamp_tickets_message(&mut self.app, payload);
        self.web.receive(&mut self.app, &self.ctx, &message);
    }

    fn settle_read(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(20);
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
        let deadline = Instant::now() + Duration::from_secs(20);
        while !ui::tickets::contribution_completion_ready(&self.app) {
            assert!(Instant::now() < deadline, "the contribution worker did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
        self.web.logic(&mut self.app, &self.ctx);
        self.web.finish_goal_frame(&mut self.app, &self.ctx);
    }

    fn page(&mut self) -> (String, String, String) {
        let state = self.state();
        let view = &state["workItems"];
        assert!(view["detail"].is_object(), "the Work Item detail is open: {state}");
        (
            state["workItemsContext"].as_str().unwrap().to_string(),
            state["workItemsContributionPage"].as_str().unwrap().to_string(),
            view["detail"]["locations"].as_array().unwrap().iter()
                .find(|entry| entry["reference"] == format!("refs/heads/task/{}", self.item))
                .and_then(|entry| entry["tip"].as_str()).unwrap().to_string(),
        )
    }

    fn plan(&mut self, label: &str, request: &str) -> (String, String, String) {
        self.plan_in(label, request, None)
    }

    fn plan_in(&mut self, label: &str, request: &str, directory: Option<&std::path::Path>) -> (String, String, String) {
        let (context, page, tip) = self.page();
        let mut payload = json!({
            "type": "ticket_work_items_contribution_plan", "page": page, "context": context,
            "item": self.item, "label": label, "request": request,
        });
        if let Some(directory) = directory {
            payload["directory"] = json!(directory.to_string_lossy());
        }
        self.post(payload);
        self.settle();
        (context, page, tip)
    }
}

#[test]
fn contribution_plan_carries_the_edited_label_and_folder() {
    let mut host = Contribution::new(true);
    let custom_owner = Temp::new("contribution-custom");
    let custom = custom_owner.to_path_buf();
    let (_context, _page, _tip) = host.plan_in("Bob", "plan-custom", Some(&custom));
    let state = host.state();
    let plan = &state["workItemsContributionPlan"];
    assert_eq!(plan["status"], "ready", "{state}");
    assert_eq!(plan["plan"]["label"], "Bob");
    assert_eq!(plan["plan"]["directory"].as_str().unwrap(), std::fs::canonicalize(&custom).unwrap().to_string_lossy(),
        "the plan uses the folder the page showed, not a new default");
}

#[test]
fn contribution_busy_reply_reaches_the_page() {
    let mut host = Contribution::new(true);
    let (context, page, _tip) = host.page();
    // Start a plan and do not reap its worker; a second request arrives while it runs.
    host.post(json!({
        "type": "ticket_work_items_contribution_plan", "page": page, "context": context,
        "item": host.item, "label": "Alice", "request": "plan-busy-first",
    }));
    // A second request arrives before the first worker is reaped: the page is told why instead
    // of waiting forever for a plan that was never started.
    host.post(json!({
        "type": "ticket_work_items_contribution_plan", "page": page, "context": context,
        "item": host.item, "label": "Bob", "request": "plan-busy-second",
    }));
    let state = host.state();
    assert_eq!(state["workItemsContributionPlan"]["request"], "plan-busy-second", "{state}");
    assert_eq!(state["workItemsContributionPlan"]["status"], "refused", "{state}");
    assert!(state["workItemsContributionPlan"]["error"]["details"].as_str().unwrap().contains("running")
        || state["workItemsContributionPlan"]["error"]["details"].as_str().unwrap().contains("already"), "{state}");
    assert_eq!(state["workItemsContributionPlan"]["error"]["situation"], "refused", "{state}");
    assert_eq!(state["workItemsContributionPlan"]["error"]["refusal"], "wait_for_operation", "{state}");
}

#[test]
fn contribution_open_refusal_reaches_the_page() {
    let mut host = Contribution::new(true);
    let (context, page, tip) = host.plan("Alice", "plan-open-error");
    let plan = host.state()["workItemsContributionPlan"]["plan"].clone();
    let directory = plan["directory"].as_str().unwrap().to_string();
    host.post(json!({
        "type": "ticket_work_items_contribution_start", "page": page, "context": context,
        "item": host.item, "label": "Alice", "directory": directory, "tip": tip, "request": "start-open-error",
    }));
    host.settle();
    host.worktrees.push(PathBuf::from(&directory));
    assert_eq!(host.state()["workItemsContribution"]["status"], "started");
    host.app.services.launch_contribution = Some(Box::new(|_| Err("no display is available".into())));
    host.post(json!({
        "type": "ticket_work_items_contribution_open", "page": page, "context": context,
        "item": host.item, "request": "start-open-error",
    }));
    let state = host.state();
    assert_eq!(state["workItemsContributionOpenError"]["details"], "no display is available", "{state}");
    assert_eq!(state["workItemsContributionOpenError"]["situation"], "unknown", "{state}");
}

#[test]
fn window_work_contribution_rebind() {
    let mut host = Contribution::new(true);
    let store = WorkItems::open(&host.root).unwrap();
    let goal = store.create_as(
        &intcad_project::work_items::Actor::human("test").unwrap(),
        CreateDraft { kind: "goal".into(), title: "Bound contribution".into(), ..Default::default() },
    ).unwrap().item.id;
    ui::tickets::set_host_agent(&mut host.app, Some("fixture-agent"));
    let original = ui::work_items_session::bind(&mut host.app, &goal).unwrap();

    let result = ui::agent_chat::test_run_work_command(
        &mut host.app, &host.ctx, "work_item.start_contribution", json!({"item": goal}),
    );
    assert_eq!(result["ok"], true, "{result}");
    let branches = host.git.text(&["for-each-ref", "--format=%(worktreepath)", &format!("refs/heads/work/{goal}/")]).unwrap();
    assert_eq!(branches.lines().count(), 1, "{branches}");
    let created_copy = PathBuf::from(branches);
    host.worktrees.push(created_copy.clone());
    let context = ui::work_items_session::context(&mut host.app);
    assert_eq!(context.copy().unwrap().root(), created_copy);
    assert_eq!(host.app.session.path.as_deref(), created_copy.join("Box.sc").to_str());
    assert!(ui::work_items_session::admit(&mut host.app, &original).is_err());
    let comment = ui::agent_chat::test_run_work_command(
        &mut host.app, &host.ctx, "work_item.comment", json!({"id":goal,"text":"The new copy is open."}),
    );
    assert_eq!(comment["ok"], true, "{comment}");
}

#[test]
fn window_work_contribution_opens_within_the_agents_folders() {
    use solidcraft_engine::io::vfs;
    let mut host = Contribution::new(true);
    let outside = vfs::temp_dir().join(format!("intcad-contribution-outside-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&outside);
    std::fs::create_dir_all(&outside).unwrap();
    let font = outside.join("f.ttf");
    std::fs::write(&font, solidcraft_engine::sketch::font_data(None).unwrap().bytes()).unwrap();
    let mut design = Session::default();
    design.execute("sketch.create", &json!({"plane": "XY"})).unwrap();
    design.execute("sketch.text", &json!({"text": "A", "at": [0, 0], "font": font.to_string_lossy()})).unwrap();
    design.execute("sketch.finish", &json!({})).unwrap();
    let store = WorkItems::open(&host.root).unwrap();
    let goal = store.create_as(
        &intcad_project::work_items::Actor::human("test").unwrap(),
        CreateDraft { kind: "goal".into(), title: "Text on the part".into(), ..Default::default() },
    ).unwrap();
    let bytes = solidcraft_engine::io::write_design(&design.doc);
    let tree = host.git.tree_from(Some(&goal.commit), &[("Box.sc".into(), Some(bytes))]).unwrap();
    let texted = host.git.commit_object(&tree, &[goal.commit], "Text design fixture").unwrap();
    host.git.text(&["update-ref", &goal.branch, &texted]).unwrap();
    ui::tickets::set_host_agent(&mut host.app, Some("fixture-agent"));
    ui::work_items_session::bind(&mut host.app, &goal.item.id).unwrap();

    // The agent's request names its folders; the work it starts must stay inside them. No
    // ambient scope is set: the request's own `allow_paths` must reach the worker.
    assert!(vfs::current_scope().is_none());
    let result = ui::agent_chat::test_run_work_command_in(
        &mut host.app, &host.ctx, "work_item.start_contribution", json!({"item": goal.item.id}),
        &[host.root.clone()],
    );
    let branch = format!("refs/heads/work/{}/", goal.item.id);
    let directory = host.git.text(&["for-each-ref", "--format=%(worktreepath)", &branch]).unwrap();
    host.worktrees.push(PathBuf::from(&directory));
    let _ = std::fs::remove_dir_all(&outside);
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(host.app.session.path.as_deref(), PathBuf::from(&directory).join("Box.sc").to_str());
    let warnings = host.app.session.model.results.iter()
        .filter_map(|result| result.warning.clone()).collect::<Vec<_>>().join("; ");
    assert!(warnings.contains("outside the folders this agent may use"), "the font outside was read: {warnings}");
}

#[test]
fn window_work_contribution_font_warning_reads_plainly_and_keeps_its_details_for_copying() {
    use solidcraft_engine::io::vfs;
    let mut host = Contribution::new(true);
    let outside = vfs::temp_dir().join(format!("intcad-contribution-font-copy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&outside);
    std::fs::create_dir_all(&outside).unwrap();
    let font = outside.join("f.ttf");
    std::fs::write(&font, solidcraft_engine::sketch::font_data(None).unwrap().bytes()).unwrap();
    let mut design = Session::default();
    design.execute("sketch.create", &json!({"plane": "XY"})).unwrap();
    design.execute("sketch.text", &json!({"text": "A", "at": [0, 0], "font": font.to_string_lossy()})).unwrap();
    design.execute("sketch.finish", &json!({})).unwrap();
    let store = WorkItems::open(&host.root).unwrap();
    let goal = store.create_as(
        &intcad_project::work_items::Actor::human("test").unwrap(),
        CreateDraft { kind: "goal".into(), title: "Text on the part".into(), ..Default::default() },
    ).unwrap();
    let bytes = solidcraft_engine::io::write_design(&design.doc);
    let tree = host.git.tree_from(Some(&goal.commit), &[("Box.sc".into(), Some(bytes))]).unwrap();
    let texted = host.git.commit_object(&tree, &[goal.commit], "Text design fixture").unwrap();
    host.git.text(&["update-ref", &goal.branch, &texted]).unwrap();
    ui::tickets::set_host_agent(&mut host.app, Some("fixture-agent"));
    ui::work_items_session::bind(&mut host.app, &goal.item.id).unwrap();
    let result = ui::agent_chat::test_run_work_command_in(
        &mut host.app, &host.ctx, "work_item.start_contribution", json!({"item": goal.item.id}),
        &[host.root.clone()],
    );
    let branch = format!("refs/heads/work/{}/", goal.item.id);
    let directory = host.git.text(&["for-each-ref", "--format=%(worktreepath)", &branch]).unwrap();
    host.worktrees.push(PathBuf::from(&directory));
    assert_eq!(result["ok"], true, "{result}");
    let warned = host.app.session.model.results.iter()
        .find(|result| result.warning.as_deref().is_some_and(|w| w.contains("outside the folders this agent may use")))
        .map(|result| result.id)
        .expect("the copy's font is outside the agent's folders");
    let raw = "outside the folders this agent may use";
    let outside_text = outside.to_string_lossy().to_string();
    let root_text = host.root.to_string_lossy().to_string();
    for (language, sentence) in [
        ("en", "This needs a file outside the folders the assistant may use."),
        ("zh", "这需要用到助手可使用的文件夹之外的文件。"),
    ] {
        let _language = ui::i18n::scope(language);
        let (shown, copied) = ui::timeline::test_feature_texts(&host.app, warned).expect("the font warning is shown");
        assert!(shown.contains(sentence), "{language}: the tip says it plainly: {shown}");
        for technical in [raw, "--allow-path", outside_text.as_str(), root_text.as_str(), "f.ttf"] {
            assert!(!shown.contains(technical), "{language}: the tip hides {technical:?}: {shown}");
        }
        assert!(copied.contains(raw) && copied.contains("--allow-path") && copied.contains(&outside_text),
            "{language}: the copied message keeps the refusal: {copied}");
    }
    let _ = std::fs::remove_dir_all(&outside);
}

#[test]
fn window_work_contribution_exists_when_its_design_cannot_open() {
    let mut host = Contribution::new(true);
    let store = WorkItems::open(&host.root).unwrap();
    let goal = store.create_as(
        &intcad_project::work_items::Actor::human("test").unwrap(),
        CreateDraft { kind: "goal".into(), title: "Unreadable design".into(), ..Default::default() },
    ).unwrap();
    let tree = host.git.tree_from(Some(&goal.commit), &[("Box.sc".into(), Some(b"not a design".to_vec()))]).unwrap();
    let broken = host.git.commit_object(&tree, &[goal.commit], "Unreadable design fixture").unwrap();
    host.git.text(&["update-ref", &goal.branch, &broken]).unwrap();
    ui::tickets::set_host_agent(&mut host.app, Some("fixture-agent"));
    let original = ui::work_items_session::bind(&mut host.app, &goal.item.id).unwrap();
    let result = ui::agent_chat::test_run_work_command(
        &mut host.app, &host.ctx, "work_item.start_contribution", json!({"item":goal.item.id}),
    );
    let branch = format!("refs/heads/work/{}/", goal.item.id);
    let directory = host.git.text(&["for-each-ref", "--format=%(worktreepath)", &branch]).unwrap();
    assert_eq!(directory.lines().count(), 1, "{directory}");
    host.worktrees.push(PathBuf::from(&directory));
    assert_eq!(std::fs::read(PathBuf::from(&directory).join("Box.sc")).unwrap(), b"not a design");
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["status"], "created_not_opened", "{result}");
    assert!(result["message"].as_str().unwrap().contains("Tickets"));
    assert!(ui::work_items_session::admit(&mut host.app, &original).is_ok());
}

#[test]
fn contribution_plan_start_open_use_the_exact_page_payloads() {
    let mut host = Contribution::new(true);
    let (context, page, tip) = host.plan("Alice Smith", "plan-1");
    let state = host.state();
    let plan = state["workItemsContributionPlan"].clone();
    assert_eq!(plan["status"], "ready", "{state}");
    assert_eq!(plan["request"], "plan-1");
    assert_eq!(plan["item"], host.item);
    assert_eq!(plan["plan"]["item"], host.item);
    assert_eq!(plan["plan"]["taskRef"], format!("refs/heads/task/{}", host.item));
    assert_eq!(plan["plan"]["taskTip"], host.task_tip);
    assert_eq!(plan["plan"]["label"], "Alice Smith");
    assert!(plan["plan"]["reference"].as_str().unwrap().starts_with(&format!("refs/heads/work/{}/", host.item)));
    let directory = plan["plan"]["directory"].as_str().unwrap().to_string();
    assert!(directory.ends_with("-alice-smith"), "{directory}");

    host.post(json!({
        "type": "ticket_work_items_contribution_start", "page": page, "context": context,
        "item": host.item, "label": "Alice Smith", "directory": directory, "tip": tip, "request": "start-1",
    }));
    host.settle();
    let state = host.state();
    let started = state["workItemsContribution"].clone();
    assert_eq!(started["status"], "started", "{state}");
    assert_eq!(started["request"], "start-1");
    assert_eq!(started["item"], host.item);
    assert_eq!(started["directory"], directory);
    assert_eq!(started["design"], format!("{}/Box.sc", directory.trim_end_matches('/')));
    let reference = started["reference"].as_str().unwrap().to_string();
    let commit = started["startCommit"].as_str().unwrap().to_string();
    host.worktrees.push(PathBuf::from(&directory));
    assert_eq!(host.git.resolve(&reference).unwrap(), commit);
    assert_eq!(host.git.parents(&commit).unwrap(), [host.task_tip.as_str()]);
    assert_eq!(host.git.commit_tree(&commit).unwrap(), host.git.commit_tree(&host.task_tip).unwrap());
    assert_eq!(
        host.git.text(&["show", "-s", "--no-show-signature", "--format=%B", &commit]).unwrap(),
        "Work Items: start contribution\n\nIntCAD-Contribution-Label: Alice Smith\nWork-Items-Actor: alice"
    );
    let design = format!("{}/Box.sc", directory.trim_end_matches('/'));
    let branch = host.git.text(&["-C", &directory, "branch", "--show-current"]).unwrap();
    assert_eq!(branch, reference.strip_prefix("refs/heads/").unwrap());
    assert_eq!(std::fs::read(&design).unwrap(), std::fs::read(host.root.join("Box.sc")).unwrap());

    let result = host.send(json!({
        "type": "ticket_work_items_contribution_open", "page": page, "context": context,
        "item": host.item, "request": "start-1",
    }));
    assert!(result.is_ok(), "the open route refused: {result:?}");
    let launch = host.launched.lock().unwrap().take().expect("the open route captured the launch");
    assert_eq!(launch.program, std::env::current_exe().unwrap());
    assert_eq!(launch.args, vec![design]);
    assert_eq!(launch.current_dir, PathBuf::from(&directory));
    assert!(!launch.args.iter().any(|arg| arg == "--work-item-editor"), "normal desktop mode only");
    let command = launch.spawn_command();
    let removed: std::collections::BTreeSet<String> = command.get_envs()
        .filter(|(_, value)| value.is_none())
        .map(|(key, _)| key.to_string_lossy().into_owned())
        .collect();
    for key in ["CONTROL_PORT", "SOLIDCRAFT_CONTROL_PORT", "SOLIDCRAFT_CONTROL_DIR", "SOLIDCRAFT_CONTROL_TOKEN",
        "SOLIDCRAFT_SETTINGS_DIR", "SOLIDCRAFT_RECOVERY_DIR"] {
        assert!(removed.contains(key), "the spawned window drops {key}: {removed:?}");
    }
}

#[test]
fn contribution_row_open_launches_the_registered_copy_and_ignores_a_page_path() {
    let mut host = Contribution::new(true);
    let (context, page, tip) = host.plan("Alice", "plan-row-open");
    let plan = host.state()["workItemsContributionPlan"]["plan"].clone();
    let directory = plan["directory"].as_str().unwrap().to_string();
    host.post(json!({
        "type": "ticket_work_items_contribution_start", "page": page, "context": context,
        "item": host.item, "label": "Alice", "directory": directory, "tip": tip, "request": "start-row-open",
    }));
    host.settle();
    host.worktrees.push(PathBuf::from(&directory));
    let started = host.state()["workItemsContribution"].clone();
    assert_eq!(started["status"], "started", "{started}");
    let reference = started["reference"].as_str().unwrap().to_string();
    let design = format!("{}/Box.sc", directory.trim_end_matches('/'));

    // The detail was read before the branch existed; refresh lists the new row.
    let context = host.state()["workItemsContext"].as_str().unwrap().to_string();
    host.post(json!({"type": "ticket_work_items_refresh", "context": context}));
    host.settle_read();
    let state = host.state();
    let row = state["workItems"]["detail"]["contributions"].as_array().unwrap().iter()
        .find(|row| row["reference"] == reference).expect("the started copy is a row");
    assert_eq!(row["open"], true, "{state}");
    let page = state["workItemsContributionPage"].as_str().unwrap().to_string();

    // A page-supplied path is ignored: only the reference and the registered worktree matter.
    host.send(json!({
        "type": "ticket_work_items_contribution_open", "page": page, "context": context,
        "item": host.item, "reference": reference, "design": "/tmp/invented.sc",
    })).unwrap();
    let launch = host.launched.lock().unwrap().take().expect("the row Open captured the launch");
    assert_eq!(launch.args, vec![design.clone()]);
    assert_eq!(launch.current_dir, PathBuf::from(&directory));
    assert_eq!(launch.program, std::env::current_exe().unwrap());

    let invented = format!("refs/heads/work/{}/{}", host.item, format::new_id());
    let error = host.send(json!({
        "type": "ticket_work_items_contribution_open", "page": page, "context": context,
        "item": host.item, "reference": invented,
    })).unwrap_err();
    assert!(error.contains("listed contribution"), "an unlisted branch is refused: {error}");

    // Without its design file the copy is still a row, but it offers no Open.
    std::fs::remove_file(&design).unwrap();
    host.post(json!({"type": "ticket_work_items_refresh", "context": context}));
    host.settle_read();
    let state = host.state();
    let row = state["workItems"]["detail"]["contributions"].as_array().unwrap().iter()
        .find(|row| row["reference"] == reference).unwrap();
    assert_eq!(row["open"], false, "{state}");
    let error = host.send(json!({
        "type": "ticket_work_items_contribution_open", "page": page, "context": context,
        "item": host.item, "reference": reference,
    })).unwrap_err();
    assert!(error.contains("not available on disk"), "{error}");
}

#[test]
fn contribution_is_refused_when_signed_out_or_the_page_is_stale() {
    let mut signed_out = Contribution::new(false);
    let state = signed_out.state();
    let context = state["workItemsContext"].as_str().unwrap().to_string();
    let page = state["workItemsContributionPage"].as_str().unwrap_or_default().to_string();
    let error = signed_out.send(json!({
        "type": "ticket_work_items_contribution_plan", "page": page, "context": context,
        "item": signed_out.item, "label": "Alice", "request": "plan-out",
    }));
    assert!(error.unwrap_err().contains("sign in"), "a signed-out plan is refused");
    let tip = signed_out.task_tip.clone();
    let error = signed_out.send(json!({
        "type": "ticket_work_items_contribution_start", "page": page, "context": context,
        "item": signed_out.item, "label": "Alice", "directory": "/tmp/elsewhere", "tip": tip, "request": "start-out",
    }));
    assert_eq!(error.unwrap_err(), "Sign in to make changes", "a signed-out start is refused");

    let mut host = Contribution::new(true);
    let (context, page, _tip) = host.plan("Alice", "plan-stale");
    let error = host.send(json!({
        "type": "ticket_work_items_contribution_plan", "page": "999", "context": context,
        "item": host.item, "label": "Alice", "request": "plan-old-page",
    }));
    assert!(error.unwrap_err().contains("no longer current"), "an old page generation is refused");
    assert_eq!(host.state()["workItemsContributionPlan"]["request"], "plan-stale");
    let error = host.send(json!({
        "type": "ticket_work_items_contribution_plan", "page": page, "context": "999",
        "item": host.item, "label": "Alice", "request": "plan-old-context",
    }));
    assert!(error.unwrap_err().contains("no longer current"), "an old checkout is refused");
}

#[test]
fn contribution_start_is_stale_when_the_task_moved_since_the_plan() {
    let mut host = Contribution::new(true);
    let (context, page, tip) = host.plan("Alice", "plan-moved");
    let plan = host.state()["workItemsContributionPlan"]["plan"].clone();
    let directory = plan["directory"].as_str().unwrap().to_string();
    let tree = host.git.commit_tree(&host.task_tip).unwrap();
    let moved = host.git.commit_object(&tree, std::slice::from_ref(&host.task_tip), "moved task\n").unwrap();
    host.git.text(&[
        "update-ref", &format!("refs/heads/task/{}", host.item), &moved, &host.task_tip,
    ]).unwrap();
    host.post(json!({
        "type": "ticket_work_items_contribution_start", "page": page, "context": context,
        "item": host.item, "label": "Alice", "directory": directory, "tip": tip, "request": "start-moved",
    }));
    host.settle();
    assert_eq!(host.state()["workItemsContribution"]["status"], "stale");
    assert!(host.git.refs(&["refs/heads/work"]).unwrap().is_empty(), "a stale start writes no branch");
}

#[test]
fn contribution_identity_refusal_is_structured() {
    let mut host = Contribution::new(true);
    host.git.text(&["config", "--unset", "user.name"]).unwrap();
    host.git.text(&["config", "--unset", "user.email"]).unwrap();
    let (context, page, tip) = host.plan("Alice", "plan-identity");
    let plan = host.state()["workItemsContributionPlan"]["plan"].clone();
    let directory = plan["directory"].as_str().unwrap().to_string();
    host.post(json!({
        "type": "ticket_work_items_contribution_start", "page": page, "context": context,
        "item": host.item, "label": "Alice", "directory": directory, "tip": tip, "request": "start-identity",
    }));
    host.settle();
    let started = host.state()["workItemsContribution"].clone();
    assert_eq!(started["status"], "refused", "{started}");
    assert_eq!(started["identity"], true, "the page gets a typed identity refusal: {started}");
    assert!(host.git.refs(&["refs/heads/work"]).unwrap().is_empty(), "a refused start writes no branch");
}

#[test]
fn revoked_writer_refuses_parked_contribution_start() {
    use crate::assistant_ticket_writes_tests::project_evidence;
    let mut host = Contribution::new(true);
    let (context, page, tip) = host.plan("Alice", "plan-before-sign-out");
    let directory = PathBuf::from(host.state()["workItemsContributionPlan"]["plan"]["directory"].as_str().unwrap());
    host.worktrees.push(directory.clone());
    let before = project_evidence(&host.root);
    let gate = ui::tickets::test_stall_next_contribution_start(&mut host.app);
    host.post(json!({
        "type": "ticket_work_items_contribution_start", "page": page, "context": context,
        "item": host.item, "label": "Alice", "directory": directory, "tip": tip, "request": "start-before-sign-out",
    }));
    assert_eq!(host.state()["workItemsContribution"]["status"], "pending");
    host.app.account = ui::account::State::default();
    ui::tickets::test_account_changed(&mut host.app);
    gate.send(()).unwrap();
    host.settle();
    assert!(project_evidence(&host.root) == before, "a revoked contribution changed the project");
    assert!(!directory.exists(), "a revoked contribution created a copy");
    let state = host.state();
    assert_eq!(state["workItemsContribution"]["error"]["refusal"], "sign_in");
    assert_eq!(state["workItemsOwned"], false);

    host.app.account = ui::account::State::with_port(Box::new(Account { signed_in: true }));
    ui::tickets::test_account_changed(&mut host.app);
    host.settle_read();
    let (context, page, tip) = host.plan("Alice", "plan-after-sign-in");
    host.post(json!({
        "type": "ticket_work_items_contribution_start", "page": page, "context": context,
        "item": host.item, "label": "Alice", "directory": directory, "tip": tip, "request": "start-after-sign-in",
    }));
    host.settle();
    assert_eq!(host.state()["workItemsContribution"]["status"], "started");
}

#[test]
fn contribution_start_result_survives_hiding_the_page() {
    let mut host = Contribution::new(true);
    let (context, page, tip) = host.plan("Alice", "plan-hide");
    let plan = host.state()["workItemsContributionPlan"]["plan"].clone();
    let directory = plan["directory"].as_str().unwrap().to_string();
    host.post(json!({
        "type": "ticket_work_items_contribution_start", "page": page, "context": context,
        "item": host.item, "label": "Alice", "directory": directory, "tip": tip, "request": "start-hide",
    }));
    // Hide Tickets before the worker has been reaped. The worker must not be detached; its
    // started result stays available for the re-shown page.
    host.web.shown = false;
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ui::tickets::contribution_completion_ready(&host.app) {
        assert!(Instant::now() < deadline, "the contribution worker did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
    ui::tickets::poll_background(&mut host.app, &host.ctx);
    host.web.shown = true;
    host.web.logic(&mut host.app, &host.ctx);
    host.web.finish_goal_frame(&mut host.app, &host.ctx);
    host.worktrees.push(PathBuf::from(&directory));
    let state = host.state();
    assert_eq!(state["workItemsContribution"]["status"], "started", "the hidden completion is kept: {state}");
    assert_eq!(state["workItemsContribution"]["request"], "start-hide");
}

#[test]
fn contribution_start_has_no_assistant_or_control_route() {
    let mut host = Contribution::new(true);
    let message = json!({
        "type": "ticket_work_items_contribution_start", "page": "1", "context": "1",
        "item": host.item, "label": "Alice", "directory": "/tmp/elsewhere", "tip": host.task_tip, "request": "start-assistant",
    }).to_string();
    let error = ui::agent_chat::web::act(&mut host.app, &host.ctx, &message).unwrap_err();
    assert!(error.contains("unknown action"), "{error}");
    assert!(intcad_project::command::find("work_item.start_contribution").is_none());
    assert!(intcad_project::command::find("work_item.contribution_start").is_none());
    assert!(intcad_project::command::find("work_item.contribution_plan").is_none());
    assert!(intcad_project::command::find("work_item.contribution_open").is_none());
}

impl Contribution {
    fn send(&mut self, payload: Value) -> Result<(), String> {
        let message = crate::assistant_ticket_writes_tests::stamp_tickets_message(&mut self.app, payload);
        ui::tickets::receive(&mut self.app, &self.ctx, &message)
    }
}
