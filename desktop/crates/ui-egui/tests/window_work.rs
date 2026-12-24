#![cfg(not(target_arch = "wasm32"))]

//! The window's assistant session, exercised through the real library: one binding per window,
//! typed refusals when the account, project or editing copy changes, and a contribution copy
//! rebind that cannot redirect the session to another project, another branch or a stale
//! context.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use intcad_entitlement::Refusal;
use intcad_project::work_items::contribution::ContributionStarted;
use serde_json::json;
use solidcraft_engine::Session;
use solidcraft_ui_egui::{
    self as ui,
    account::{AccountPort, AccountView, DeleteAccountGuide, DeviceCode, OwnModelView},
    work_items_session::{self as window_work, BindError},
};

struct Port(Arc<Mutex<AccountView>>);

impl AccountPort for Port {
    fn view(&self) -> AccountView {
        self.0.lock().unwrap().clone()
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
    fn take_lifecycle_event(&mut self) -> Option<ui::account::LifecycleEvent> {
        None
    }
}

struct Window {
    root: PathBuf,
    design: PathBuf,
    app: ui::SolveApp,
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = std::process::Command::new("git")
            .current_dir(&self.root)
            .args(["worktree", "prune"])
            .output();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn git_in(root: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git").current_dir(root).args(args).output().unwrap();
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

impl Window {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "intcad-window-work-it-{label}-{}-{}",
            std::process::id(),
            intcad_project::work_items::format::new_id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        git_in(&root, &["init", "-qb", "main"]);
        git_in(&root, &["config", "user.name", "Window Work Integration"]);
        git_in(&root, &["config", "user.email", "window-work-it@example.invalid"]);
        git_in(&root, &["config", "gc.auto", "0"]);
        git_in(&root, &["config", "maintenance.auto", "false"]);
        let design = root.join("Box.sc");
        let mut session = Session::default();
        session.execute("solid.box", &json!({"length": 2, "width": 3, "height": 4})).unwrap();
        std::fs::write(&design, solidcraft_engine::io::write_design(&session.doc)).unwrap();
        intcad_project::project::attach(&design).unwrap();
        git_in(&root, &["add", "-A"]);
        git_in(&root, &["commit", "-qm", "baseline"]);
        session.path = Some(design.to_string_lossy().into_owned());
        session.mark_saved();
        let mut app = ui::SolveApp::new(session, Default::default());
        app.account = ui::account::State::with_port(Box::new(Port(Arc::new(Mutex::new(
            AccountView { signed_in: true, account_label: Some("alice".into()), ..AccountView::signed_out() },
        )))));
        app.home.open = false;
        app.preferences.part_tickets = true;
        app.preferences.unreleased_features = true;
        app.preferences.right_rail = true;
        app.preferences.right_rail_open = "tickets".into();
        ui::tickets::set_host(&mut app, true);
        Self { root, design, app }
    }

    fn sign_in(&mut self, label: Option<&str>) {
        let view = match label {
            Some(label) => AccountView { signed_in: true, account_label: Some(label.into()), ..AccountView::signed_out() },
            None => AccountView::signed_out(),
        };
        self.app.account = ui::account::State::with_port(Box::new(Port(Arc::new(Mutex::new(view)))));
    }

    fn git(&self, args: &[&str]) -> String {
        git_in(&self.root, args)
    }

    fn open_copy(&mut self, design: &Path) {
        self.app.session.path = Some(design.to_string_lossy().into_owned());
    }
}

struct Worktree {
    main: PathBuf,
    directory: PathBuf,
    branch: String,
}

impl Drop for Worktree {
    fn drop(&mut self) {
        let _ = std::process::Command::new("git")
            .current_dir(&self.main)
            .args(["worktree", "remove", "--force", self.directory.to_str().unwrap()])
            .output();
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}


fn contribution_started(copy: &Worktree) -> ContributionStarted {
    ContributionStarted {
        reference: format!("refs/heads/{}", copy.branch),
        start_commit: git_in(&copy.directory, &["rev-parse", "HEAD"]),
        directory: copy.directory.clone(),
        design: copy.directory.join("Box.sc"),
    }
}

fn linked_copy(window: &Window, label: &str) -> Worktree {
    let directory = window.root.parent().unwrap().join(format!(
        "intcad-window-work-it-copy-{label}-{}-{}",
        std::process::id(),
        intcad_project::work_items::format::new_id()
    ));
    let branch = format!("work/g01/{}", intcad_project::work_items::format::new_id());
    git_in(&window.root, &["worktree", "add", "-q", "-b", &branch, directory.to_str().unwrap(), "main"]);
    Worktree { main: window.root.clone(), directory, branch }
}

fn bind(window: &mut Window, goal: &str) -> window_work::Binding {
    window_work::bind(&mut window.app, goal).expect("the signed-in window binds")
}

#[test]
fn window_work_one_session_and_its_lease() {
    let mut window = Window::new("one-session");
    let binding = bind(&mut window, "g01");
    let lease = window_work::admit(&mut window.app, &binding).unwrap();
    assert_eq!(lease.goal(), "g01");
    assert_eq!(lease.actor().account, "alice");
    assert_eq!(lease.project(), window.root.as_path());
    assert_eq!(lease.copy(), window.root.as_path());
    assert_eq!(lease.branch(), Some("main"));
    assert_eq!(lease.session(), 1);

    let second = window_work::bind(&mut window.app, "g02");
    assert!(second.is_err(), "a second session in one window is refused");
    assert_eq!(second.unwrap_err(), BindError::SessionActive);

    window_work::end(&mut window.app, &binding).unwrap();
    assert_eq!(window_work::admit(&mut window.app, &binding).unwrap_err(), BindError::GoalEnded);
    assert_eq!(lease.goal(), "g01", "an issued lease carries its own work");
    assert_eq!(lease.actor().account, "alice", "an issued lease keeps its actor");

    let next = bind(&mut window, "g02");
    assert_eq!(next.session(), 2);
    assert_eq!(window_work::admit(&mut window.app, &binding).unwrap_err(), BindError::StaleBinding);
    assert!(window_work::admit(&mut window.app, &next).is_ok());
}

#[test]
fn window_work_reports_what_changed_before_approval() {
    let mut window = Window::new("changed");
    let binding = bind(&mut window, "g01");
    assert_eq!(window_work::admit(&mut window.app, &binding).unwrap().goal(), "g01");

    window.sign_in(None);
    assert_eq!(window_work::admit(&mut window.app, &binding).unwrap_err(), BindError::SignedOut);
    window.sign_in(Some("bob"));
    assert_eq!(window_work::admit(&mut window.app, &binding).unwrap_err(), BindError::AccountChanged);
    window.sign_in(Some("alice"));
    assert_eq!(window_work::admit(&mut window.app, &binding).unwrap_err(), BindError::ContextChanged);

    ui::tickets::set_host_agent(&mut window.app, Some("claude"));
    assert_eq!(window_work::admit(&mut window.app, &binding).unwrap_err(), BindError::AgentChanged);
    ui::tickets::set_host_agent(&mut window.app, None);

    window.app.preferences.part_tickets = false;
    assert_eq!(window_work::admit(&mut window.app, &binding).unwrap_err(), BindError::TicketsOff);
    window.app.preferences.part_tickets = true;

    let other = Window::new("changed-other");
    window.open_copy(&other.design);
    assert_eq!(window_work::admit(&mut window.app, &binding).unwrap_err(), BindError::ProjectChanged);
    window.open_copy(&window.design.clone());

    window.git(&["switch", "-q", "-c", "work/window-alternate"]);
    assert_eq!(window_work::admit(&mut window.app, &binding).unwrap_err(), BindError::CopyChanged);
}

#[test]
fn window_work_rebinds_a_linked_contribution_copy() {
    let mut window = Window::new("linked-copy");
    let binding = bind(&mut window, "g01");
    let lease = window_work::admit(&mut window.app, &binding).unwrap();
    let copy = linked_copy(&window, "linked");
    let rebound = open_and_rebind(&mut window, &binding, &contribution_started(&copy)).unwrap();
    assert_eq!(rebound.goal(), binding.goal());
    assert_eq!(rebound.session(), binding.session());
    assert_eq!(rebound.project(), binding.project(), "rebind changes only the copy");
    assert_eq!(rebound.copy().unwrap().root(), copy.directory.as_path());

    assert!(window_work::admit(&mut window.app, &rebound).is_ok());
    assert_eq!(window_work::admit(&mut window.app, &binding).unwrap_err(), BindError::CopyChanged);
    assert_eq!(lease.actor().account, "alice", "an already issued lease keeps its work");
}

fn open_and_rebind(window: &mut Window, binding: &window_work::Binding, started: &ContributionStarted)
    -> Result<window_work::Binding, BindError>
{
    let lease = window_work::admit(&mut window.app, binding)?;
    window.open_copy(&started.design);
    window_work::test_rebind_opened_contribution(&mut window.app, &lease, started)
}

#[test]
fn window_work_rebind_refuses_an_unrelated_project() {
    let mut window = Window::new("unrelated");
    let _binding = bind(&mut window, "g01");
    let other = Window::new("unrelated-other");
    let copy = linked_copy(&other, "unrelated");
    assert_eq!(
        open_and_rebind(&mut window, &_binding, &contribution_started(&copy)).unwrap_err(),
        BindError::InvalidCopy,
        "a checkout from another project may not replace this session's project"
    );
}

#[test]
fn window_work_rebind_refuses_a_branch_mismatch() {
    let mut window = Window::new("branch-mismatch");
    let binding = bind(&mut window, "g01");
    let copy = linked_copy(&window, "branch-mismatch");
    let mut started = contribution_started(&copy);
    started.reference = "refs/heads/work/g01/not-the-head".into();
    assert_eq!(
        open_and_rebind(&mut window, &binding, &started).unwrap_err(),
        BindError::InvalidCopy,
        "the supplied branch must be the copy's actual HEAD"
    );
}

#[test]
fn window_work_rebind_refuses_an_ordinary_checkout() {
    let mut window = Window::new("ordinary");
    let binding = bind(&mut window, "g01");
    let started = ContributionStarted {
        reference: "refs/heads/main".into(),
        start_commit: window.git(&["rev-parse", "HEAD"]),
        directory: window.root.clone(),
        design: window.design.clone(),
    };
    assert_eq!(
        open_and_rebind(&mut window, &binding, &started).unwrap_err(),
        BindError::InvalidCopy,
        "an ordinary checkout is not a linked contribution copy"
    );
}

#[test]
fn window_work_rebind_refuses_a_stale_account_change() {
    let mut window = Window::new("stale-account");
    let binding = bind(&mut window, "g01");
    window.sign_in(Some("bob"));
    let _ = window_work::context(&mut window.app);
    window.sign_in(Some("alice"));
    let _ = window_work::context(&mut window.app);
    let copy = linked_copy(&window, "stale-account");
    assert_eq!(
        open_and_rebind(&mut window, &binding, &contribution_started(&copy)).unwrap_err(),
        BindError::ContextChanged,
        "a change and return is not a live unchanged context"
    );
}

#[test]
fn window_work_old_binding_cannot_end_after_rebind() {
    let mut window = Window::new("old-end");
    let binding = bind(&mut window, "g01");
    let copy = linked_copy(&window, "old-end");
    let old_lease = window_work::admit(&mut window.app, &binding).unwrap();
    let rebound = open_and_rebind(&mut window, &binding, &contribution_started(&copy)).unwrap();
    assert_eq!(
        window_work::end(&mut window.app, &binding).unwrap_err(),
        BindError::StaleBinding,
        "an old binding cannot end the rebound session"
    );
    let another = linked_copy(&window, "old-end-another");
    assert_eq!(
        window_work::test_rebind_opened_contribution(&mut window.app, &old_lease, &contribution_started(&another)).unwrap_err(),
        BindError::ContextChanged,
        "an old binding cannot redirect the rebound session"
    );
    window_work::end(&mut window.app, &rebound).unwrap();
}

#[test]
fn window_work_end_remains_available_after_a_live_change() {
    let mut window = Window::new("end-after-change");
    let binding = bind(&mut window, "g01");
    assert!(window_work::admit(&mut window.app, &binding).is_ok());
    window.sign_in(None);
    let _ = window_work::context(&mut window.app);
    assert_eq!(window_work::admit(&mut window.app, &binding).unwrap_err(), BindError::SignedOut);
    window_work::end(&mut window.app, &binding)
        .expect("the current binding frees the slot even after a live change");
    window.sign_in(Some("alice"));
    assert!(window_work::bind(&mut window.app, "g02").is_ok());
}

#[test]
fn window_work_second_window_is_independent() {
    let mut first = Window::new("second-first");
    let first_binding = bind(&mut first, "g01");
    let mut second = Window::new("second-second");
    let second_binding = bind(&mut second, "g01");
    assert!(window_work::admit(&mut second.app, &second_binding).is_ok());
    assert_eq!(
        window_work::admit(&mut second.app, &first_binding).unwrap_err(),
        BindError::WrongWindow
    );
    window_work::end(&mut second.app, &second_binding).unwrap();
    assert!(window_work::admit(&mut first.app, &first_binding).is_ok());
}

#[test]
fn window_work_cached_context_cannot_admit_an_old_binding() {
    let mut window = Window::new("cached");
    let binding = bind(&mut window, "g01");
    let stale = window_work::context(&mut window.app);
    let copy = linked_copy(&window, "cached");
    let _rebound = open_and_rebind(&mut window, &binding, &contribution_started(&copy)).unwrap();
    assert_eq!(
        window_work::admit_with(&mut window.app, &binding, &stale).unwrap_err(),
        BindError::CopyChanged,
        "a cached old context must not re-admit the old binding after a rebind"
    );
}

#[test]
fn window_work_delayed_approval_refuses_an_unobserved_account_change() {
    let mut window = Window::new("delayed-account");
    let binding = bind(&mut window, "g01");
    let captured = window_work::context(&mut window.app);
    assert!(window_work::admit_with(&mut window.app, &binding, &captured).is_ok(),
        "positive control: an unchanged window admits the captured approval");
    window.sign_in(None);
    // No tick, no new context and no admission: the delayed approval arrives with its old
    // captured context while the window has already signed out.
    let error = window_work::admit_with(&mut window.app, &binding, &captured).unwrap_err();
    assert!(matches!(error, BindError::SignedOut), "the delayed approval is refused: {error:?}");
}

#[test]
fn window_work_delayed_approval_refuses_an_unobserved_project_change() {
    let mut window = Window::new("delayed-project");
    let binding = bind(&mut window, "g01");
    let captured = window_work::context(&mut window.app);
    let other = Window::new("delayed-project-other");
    window.open_copy(&other.design);
    // No root/context/admission observes the new design before the delayed approval.
    let error = window_work::admit_with(&mut window.app, &binding, &captured).unwrap_err();
    assert!(matches!(error, BindError::ProjectChanged), "the delayed approval is refused: {error:?}");
}

#[test]
fn window_work_delayed_approval_refuses_a_captured_context_after_a_rebind() {
    let mut window = Window::new("delayed-rebind");
    let binding = bind(&mut window, "g01");
    let captured = window_work::context(&mut window.app);
    let copy = linked_copy(&window, "delayed-rebind");
    let rebound = open_and_rebind(&mut window, &binding, &contribution_started(&copy)).unwrap();
    // The current binding and the live copy agree; the approval was captured before the rebind
    // and must not authorize work in the new session.
    let error = window_work::admit_with(&mut window.app, &rebound, &captured).unwrap_err();
    assert_eq!(error, BindError::ContextChanged, "the old captured authority is stale");
}

#[test]
fn an_opened_contribution_carries_its_evaluated_geometry() {
    let folder = std::env::temp_dir().join(format!("intcad-contribution-session-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let design = folder.join("part.solidcraft");
    let mut source = Session::default();
    source.execute("solid.box", &json!({"length": 10, "width": 20, "height": 30})).unwrap();
    std::fs::write(&design, solidcraft_engine::io::write_design(&source.doc)).unwrap();
    let started = ContributionStarted {
        reference: "refs/heads/work/goal/one".into(),
        start_commit: "0".repeat(40),
        directory: folder.clone(),
        design: design.clone(),
    };

    let session = window_work::dispatch::test_contribution_session(&started).expect("the contribution design opens");
    std::fs::remove_dir_all(&folder).unwrap();

    assert_eq!(session.path.as_deref(), design.to_str());
    assert_eq!(session.doc.features.len(), source.doc.features.len());
    // The view and model inspection read the evaluation: one result per feature, none failed.
    assert_eq!(session.model.results.len(), session.doc.features.len());
    assert!(session.model.results.iter().all(|result| result.error.is_none()));
    assert!(!session.is_dirty(), "a contribution opens as its saved design");
}

#[test]
fn an_agent_opened_contribution_reads_no_font_outside_its_folders() {
    use solidcraft_engine::io::vfs;
    let base = vfs::temp_dir().join(format!("intcad-contribution-font-scope-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (root, out) = (base.join("root"), base.join("out"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&out).unwrap();
    let font = out.join("f.ttf");
    std::fs::write(&font, solidcraft_engine::sketch::font_data(None).unwrap().bytes()).unwrap();
    let mut source = Session::default();
    source.execute("sketch.create", &json!({"plane": "XY"})).unwrap();
    source.execute("sketch.text", &json!({"text": "A", "at": [0, 0], "font": font.to_string_lossy()})).unwrap();
    source.execute("sketch.finish", &json!({})).unwrap();
    let design = root.join("text.solidcraft");
    std::fs::write(&design, solidcraft_engine::io::write_design(&source.doc)).unwrap();
    let started = ContributionStarted {
        reference: "refs/heads/work/goal/one".into(),
        start_commit: "0".repeat(40),
        directory: root.clone(),
        design: design.clone(),
    };
    let warnings = |session: &Session| {
        session.model.results.iter().filter_map(|result| result.warning.clone()).collect::<Vec<_>>().join("; ")
    };

    // The person's own open reads the font; an agent's request, scoped to its folders, does not.
    let own = window_work::dispatch::test_contribution_session(&started).expect("the design opens");
    assert!(warnings(&own).is_empty(), "{}", warnings(&own));
    let agent = vfs::scoped(Some(vfs::PathScope::new([base.join("elsewhere")])), || {
        window_work::dispatch::test_contribution_session(&started)
    })
    .expect("the design opens for the agent");
    let _ = std::fs::remove_dir_all(&base);
    assert!(warnings(&agent).contains("outside the folders this agent may use"), "{}", warnings(&agent));
}
