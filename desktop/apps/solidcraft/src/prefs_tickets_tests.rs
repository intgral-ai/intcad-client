//! In internal builds with unreleased features enabled, Tickets is reachable from Preferences and shown by
//! default. A fresh install, or saved preferences without the `part_tickets` key (v0.1.3 never
//! wrote it), show the rail item; an explicit saved choice, on or off, is kept. Unreleased builds
//! from 28 November 2026 on saved `part_tickets: false` by default, chosen or not; it reads as a
//! choice and is kept, not migrated.
//! The Layout page's Defaults turn the item back on without opening its panel, a hidden rail
//! stays hidden, the third-result editor keeps forcing Tickets off, and the visible item does not
//! lift the Work Items write rule (an installed account port and a signed-in account). Headless
//! egui through the real dialog and rail.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use intcad_entitlement::Refusal;
use serde_json::json;
use solidcraft_ui_egui::{
    self as ui,
    account::{AccountPort, AccountView, DeleteAccountGuide, DeviceCode, OwnModelView},
    scenario::Harness,
};

/// The app as a fresh install draws it: every preference at its default, which shows the rail
/// (the suite's harness turns the rail off), past Home.
fn fresh() -> Harness {
    let mut h = Harness::new();
    h.app.preferences.unreleased_features = true;
    h.app.preferences.right_rail = ui::prefs::Prefs::default().right_rail;
    h.app.home.open = false;
    h.frames(3);
    h
}

/// The app after loading a stored preferences file, past Home.
fn loaded(saved: &serde_json::Value) -> Harness {
    let mut h = Harness::new();
    h.app.load_prefs(&saved.to_string());
    h.app.preferences.unreleased_features = true;
    h.app.home.open = false;
    h.frames(3);
    h
}

fn tickets_item_shown() -> bool {
    ui::scenario::handle_at("rail:item:tickets").is_some()
}

fn tickets_panel_shown() -> bool {
    ui::scenario::handle_at("rail:panel").is_some()
}

#[test]
fn a_fresh_install_shows_tickets_in_the_visible_rail_without_opening_its_panel() {
    let defaults = ui::prefs::Prefs::default();
    assert!(defaults.part_tickets, "Tickets is on by default");
    assert!(defaults.right_rail, "the rail is on by default");
    assert!(defaults.right_rail_open.is_empty(), "no rail panel is open by default");

    let h = fresh();
    assert!(h.app.preferences.part_tickets);
    assert!(tickets_item_shown(), "a fresh visible rail shows the Tickets item");
    assert!(h.app.preferences.right_rail_open.is_empty(), "showing the item does not open its panel");
    assert!(!tickets_panel_shown(), "no Tickets panel is drawn");
}

#[test]
fn saved_preferences_without_the_tickets_key_show_tickets() {
    // Preferences saved before the key existed, or edited by hand without it, read the default.
    for saved in [json!({"preferences": {}}), json!({"preferences": {"right_rail": true, "status_bar": true}})] {
        let h = loaded(&saved);
        assert!(h.app.preferences.part_tickets, "a missing part_tickets reads as on: {saved}");
        assert!(tickets_item_shown(), "the rail shows the Tickets item: {saved}");
        assert!(h.app.preferences.right_rail_open.is_empty(), "the panel stays closed: {saved}");
    }
    // A file with no preferences object at all keeps the in-memory defaults.
    let h = loaded(&json!({"dark": true}));
    assert!(h.app.preferences.part_tickets, "no stored preferences: Tickets stays on");
    // The lenient reader gives the same answer, and so does a value it cannot read.
    assert!(ui::prefs::lenient(&json!({})).part_tickets);
    assert!(ui::prefs::lenient(&json!({"part_tickets": "yes"})).part_tickets, "an unreadable value falls back to the default");
}

#[test]
fn an_explicit_saved_choice_on_or_off_is_kept() {
    for stored in [true, false] {
        let h = loaded(&json!({"preferences": {"part_tickets": stored, "right_rail": true}}));
        assert_eq!(h.app.preferences.part_tickets, stored, "the stored choice is kept");
        assert_eq!(tickets_item_shown(), stored, "the rail follows the stored choice");
        assert!(h.app.preferences.right_rail_open.is_empty());

        // And it survives the app's own save and the next start.
        let saved = h.app.prefs();
        let next = loaded(&serde_json::from_str(&saved).unwrap());
        assert_eq!(next.app.preferences.part_tickets, stored, "the choice survives a save and reload");
        assert_eq!(tickets_item_shown(), stored);
    }
    // Known limitation: unreleased builds from 28 November 2026 on wrote `part_tickets: false`
    // with every preferences file, whether or not the person chose it. That file cannot be told
    // from an explicit off and is kept as one (no migration): the item stays hidden until the
    // Layout row turns it on. v0.1.3 wrote no such key, so an upgrade from it shows Tickets.
    let earlier = loaded(&json!({"preferences": {"part_tickets": false, "right_rail": true, "right_rail_open": "tickets"}}));
    assert!(!earlier.app.preferences.part_tickets, "an earlier build's stored off is kept");
    assert!(earlier.app.preferences.right_rail_open.is_empty(), "its stale Tickets panel is still forgotten");
    assert!(!tickets_item_shown());
}

#[test]
fn layout_defaults_turn_tickets_back_on_without_opening_its_panel() {
    let mut h = fresh();
    h.app.preferences.part_tickets = false;
    h.frames(3);
    assert!(!tickets_item_shown());

    h.call("ui.prefs", json!({"open":"Layout","button":"defaults"}));
    assert!(h.app.preferences.part_tickets, "Layout defaults turn Tickets on");
    assert!(h.app.preferences.right_rail, "and keep the rail on");
    assert!(h.app.preferences.right_rail_open.is_empty(), "defaults open no panel");
    h.call("ui.prefs", json!({"button":"ok"}));
    h.frames(3);
    assert!(tickets_item_shown(), "the rail shows the Tickets item again");
    assert!(!tickets_panel_shown(), "without its panel");
}

#[test]
fn a_hidden_rail_stays_hidden_with_tickets_on() {
    let h = loaded(&json!({"preferences": {"right_rail": false}}));
    assert!(h.app.preferences.part_tickets, "the missing key still reads as on");
    assert!(!h.app.preferences.right_rail, "the stored hidden rail is kept");
    assert!(ui::scenario::handles("rail:item:").is_empty(), "no rail item is drawn");
    assert!(!tickets_panel_shown());

    let mut h = fresh();
    h.app.preferences.right_rail = false;
    h.frames(3);
    assert!(h.app.preferences.part_tickets);
    assert!(!h.app.preferences.right_rail, "Tickets being on does not bring the rail back");
    assert!(!tickets_item_shown(), "the hidden rail shows no Tickets item");
}

#[test]
fn prefs_tickets_row_hides_and_shows_the_rail_item_without_reopening_its_panel() {
    let mut h = fresh();
    assert!(tickets_item_shown(), "Tickets is on by default");

    // With the panel open, turning the row off also closes it and forgets the stored open item.
    h.app.preferences.right_rail_open = "tickets".into();
    h.frames(3);
    assert!(tickets_panel_shown(), "the open Tickets panel is drawn");
    h.call("ui.prefs", json!({"language":"en","open":"Layout"}));
    h.app.prefs_window.filter = "Show Tickets in the right rail".into();
    h.frames(5);
    h.step(&json!({"click":{"handle":"prefs:part_tickets"}})).unwrap();
    assert!(!h.app.preferences.part_tickets, "the Layout row turns Tickets off");
    assert!(h.app.preferences.right_rail_open.is_empty(), "turning the row off clears the stored tickets panel");
    h.call("ui.prefs", json!({"button":"ok"}));
    h.frames(3);
    assert!(!tickets_item_shown(), "the rail hides the Tickets item");
    assert!(!tickets_panel_shown(), "no Tickets panel stays open");

    h.call("ui.prefs", json!({"open":"Layout"}));
    h.app.prefs_window.filter = "Show Tickets in the right rail".into();
    h.frames(5);
    h.step(&json!({"click":{"handle":"prefs:part_tickets"}})).unwrap();
    assert!(h.app.preferences.part_tickets, "the row turns Tickets on again");
    h.call("ui.prefs", json!({"button":"ok"}));
    h.frames(3);
    assert!(tickets_item_shown(), "the rail shows the Tickets item");
    assert!(!tickets_panel_shown(), "re-enabling does not silently reopen Tickets");
}

#[test]
fn the_layout_row_says_tickets_is_on_by_default() {
    for (language, label, note) in [
        ("en", "Show Tickets in the right rail", "Adds the project's part tickets to the right rail. On by default."),
        ("zh", "在右侧栏显示工单", "在右侧栏加入项目的零件工单。默认开启。"),
    ] {
        let _scope = ui::i18n::scope(language);
        assert_eq!(ui::i18n::tr("prefs.part_tickets.label"), label);
        assert_eq!(ui::i18n::tr("prefs.part_tickets.note"), note);
    }
}

#[test]
fn the_third_result_editor_still_forces_tickets_off() {
    let mut editor = ui::SolveApp::new(solidcraft_engine::Session::default(), ui::Services::default());
    assert!(editor.preferences.part_tickets, "the editor starts from the default, which is on");
    editor.preferences.right_rail_open = "tickets".into();
    editor.bind_work_item_editor("/tmp/result.sc".into());
    assert!(!editor.preferences.part_tickets, "the third-result editor forces Tickets off");
    assert!(editor.preferences.right_rail_open.is_empty(), "its forced-off state forgets the open panel too");
    assert!(!editor.preferences.right_rail, "and it draws no rail");
}

/// An installed account port with nobody signed in.
struct SignedOut;
impl AccountPort for SignedOut {
    fn view(&self) -> AccountView {
        AccountView::signed_out()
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
fn the_visible_entry_does_not_lift_the_work_items_write_rule() {
    let mut h = fresh();
    assert!(tickets_item_shown(), "the entry is visible");
    assert!(!ui::save_job::panel_write_allowed(&mut h.app), "no account port: no Work Items write");
    h.app.account = ui::account::State::with_port(Box::new(SignedOut));
    assert!(!ui::save_job::panel_write_allowed(&mut h.app), "signed out: the visible entry still grants no Work Items write");
}

/// A real project with an initialized Work Items repository, so the Tickets page has a live
/// snapshot and its narrow messages reach the Work Items write rule instead of a stale selection.
struct PanelProject {
    base: PathBuf,
    root: PathBuf,
    design: PathBuf,
}

impl Drop for PanelProject {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn panel_project(label: &str) -> PanelProject {
    static N: AtomicUsize = AtomicUsize::new(0);
    let base = std::env::temp_dir().join(format!(
        "intcad-prefs-tickets-{label}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&base).unwrap();
    let made = intcad_project::project::create(&base, "Bracket", "Bracket").unwrap();
    let plan = intcad_project::work_items::WorkItems::plan_init(made.project.root()).unwrap();
    intcad_project::work_items::WorkItems::apply_init_with_identity(&plan, Some(("Prefs Test", "prefs@example.invalid"))).unwrap();
    PanelProject { base, root: made.project.root().to_path_buf(), design: made.design }
}

fn git_text(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git").current_dir(root).args(args).output().unwrap();
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Every file under the project, including `.intcad/`, plus the refs and work-tree status.
fn project_files(root: &Path) -> BTreeMap<String, Vec<u8>> {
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
    files
}

#[test]
fn signed_out_panel_writes_are_refused_and_the_project_is_unchanged() {
    let project = panel_project("signed-out-writes");
    let mut h = Harness::new();
    h.app.session.path = Some(project.design.to_string_lossy().into_owned());
    h.app.preferences.part_tickets = true;
    h.app.preferences.unreleased_features = true;
    h.app.preferences.right_rail = true;
    h.app.preferences.right_rail_open = "tickets".into();
    h.app.home.open = false;
    h.app.account = ui::account::State::with_port(Box::new(SignedOut));
    ui::tickets::set_host(&mut h.app, true);
    let state: serde_json::Value = serde_json::from_str(&ui::tickets::page_state(&mut h.app)).unwrap();
    let context = state["workItemsContext"].as_str().expect("a live Work Items snapshot").to_string();
    assert!(!context.is_empty(), "the Tickets page must have a context for the narrow routes");

    let files = project_files(&project.root);
    let refs = git_text(&project.root, &["for-each-ref", "--format=%(refname) %(objectname)"]);
    let status = git_text(&project.root, &["status", "--porcelain"]);
    let head = git_text(&project.root, &["rev-parse", "HEAD"]);
    for kind in [
        "ticket_work_items_record_retry",
        "ticket_work_items_record_now",
        "ticket_work_items_recovery_run",
        "ticket_work_items_lock_recover",
        "ticket_work_items_recovery_force",
        "ticket_work_items_recovery_restore",
        "ticket_work_items_recovery_keep",
        "ticket_work_items_recovery_discard",
    ] {
        let action = json!({"type": kind, "context": context, "root": project.root, "action": "synthetic", "confirm": false});
        let error = ui::tickets::receive(&mut h.app, &h.ctx, &action.to_string())
            .unwrap_err();
        assert_eq!(error, "Sign in to make changes", "{kind}");
        let state: serde_json::Value = serde_json::from_str(&ui::tickets::page_state(&mut h.app)).unwrap();
        assert_eq!(state["refusal"], json!({"kind":"sign_in_to_make_changes"}), "{kind}");
    }
    let retry = ui::save_job::retry_record(&mut h.app).unwrap_err();
    assert_eq!(retry.refusal(), Some(intcad_project::work_items::RefusalReason::SignIn), "retry_record is refused by the Work Items write rule");
    assert_eq!(retry.details(), "sign in to record saved Work Items changes", "retry_record names the sign-in rule");
    assert_eq!(
        ui::save_job::record_now(&mut h.app).unwrap_err(),
        "sign in to record saved Work Items changes",
        "record_now is refused by the Work Items write rule"
    );
    assert_eq!(project_files(&project.root), files, "no panel write changed a file");
    assert_eq!(git_text(&project.root, &["for-each-ref", "--format=%(refname) %(objectname)"]), refs, "no ref moved");
    assert_eq!(git_text(&project.root, &["status", "--porcelain"]), status, "the work tree stayed as it was");
    assert_eq!(git_text(&project.root, &["rev-parse", "HEAD"]), head, "HEAD did not move");
}
