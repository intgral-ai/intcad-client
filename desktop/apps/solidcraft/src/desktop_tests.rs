//! Desktop window regressions: tab switching, document open refusals, recovery offers, and the
//! tool-gate scratch containment rules.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use solidcraft_engine::Session;
use solidcraft_ui_egui::{self as ui, SolveApp};

static TEMP_COUNTER: AtomicU32 = AtomicU32::new(0);

/// Own only the directory we created. A borrowed path never takes over cleanup.
struct Temp(PathBuf);

impl Temp {
    fn new(label: &str) -> Self {
        let unique = format!(
            "intcad-desktop-test-{label}-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(unique);
        std::fs::create_dir(&path).expect("create a fresh scratch directory");
        Self(path)
    }
}

impl std::ops::Deref for Temp {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for Temp {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<OsStr> for Temp {
    fn as_ref(&self) -> &OsStr {
        self.0.as_os_str()
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Desktop {
    app: SolveApp,
    ctx: egui::Context,
    root: PathBuf,
    // Fields drop in declaration order; the owned folder goes last.
    #[allow(dead_code)]
    root_owner: Temp,
}

impl Desktop {
    fn new() -> Self {
        let root_owner = Temp::new("desktop-host");
        let root = root_owner.to_path_buf();
        let path = root.join("Box.sc");
        let mut session = Session::default();
        session.execute("solid.box", &json!({"length": 2, "width": 3, "height": 4})).unwrap();
        std::fs::write(&path, solidcraft_engine::io::write_design(&session.doc)).unwrap();
        session.path = Some(path.to_string_lossy().into_owned());
        session.mark_saved();
        let mut app = SolveApp::new(session, Default::default());
        app.home.open = false;
        app.preferences.unreleased_features = true;
        let ctx = egui::Context::default();
        Self { app, ctx, root, root_owner }
    }
}

#[test]
fn new_project_saves_a_new_design_in_a_fresh_folder() {
    let mut desktop = Desktop::new();
    let parent = desktop.root.join("projects");
    std::fs::create_dir_all(&parent).unwrap();
    let root = ui::new_project::create_project(&mut desktop.app, "Bracket", &parent.to_string_lossy()).unwrap();
    let root = PathBuf::from(root);
    let design = root.join("Bracket.sc");
    assert!(design.is_file(), "the new design is saved into the new project: {} missing", design.display());
    let saved = solidcraft_engine::io::read_design(&std::fs::read(&design).unwrap()).unwrap();
    assert!(saved.features.is_empty(), "the open box is not copied into the new project");
    assert_eq!(ui::documents::tabs_info(&desktop.app).len(), 2, "the box keeps its own tab");
    assert!(root.join(".intcad").is_dir(), "the project folder is made beside the design");
    assert!(!root.join(".git").exists());
    desktop.app.run("solid.sphere", json!({"diameter": 11})).unwrap();
    assert!(ui::save_job::start(&mut desktop.app, "file.save", json!({})));
    ui::save_job::tick(&mut desktop.app, true);
    assert!(!desktop.app.session.is_dirty());
    let reopened = solidcraft_engine::io::read_design(&std::fs::read(design).unwrap()).unwrap();
    assert!(reopened.features.len() > saved.features.len());
    assert!(!root.join(".git").exists());
}

#[test]
fn a_part_material_or_mass_window_does_not_follow_the_person_to_another_tab() {
    let mut desktop = Desktop::new();
    let app = &mut desktop.app;
    app.run("solid.box", json!({"length": 1, "width": 1, "height": 1})).unwrap();
    ui::part_record::open_material(app, 0);
    ui::part_record::open_mass(app, 0);
    assert!(app.part_record.material.is_some() && app.part_record.mass.is_some());
    let mut other = Session::default();
    other.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    other.path = Some(desktop.root.join("Other.sc").to_string_lossy().into_owned());
    ui::documents::open_tab(app, other).unwrap();
    assert!(app.part_record.material.is_none() && app.part_record.mass.is_none(),
        "the other design's root has the same id; a draft for the first design must not apply to it");
}

#[test]
fn switching_tabs_keeps_unsaved_changes_and_their_marker_without_asking() {
    let mut desktop = Desktop::new();
    let app = &mut desktop.app;
    app.run("solid.box", json!({"length": 1, "width": 1, "height": 1})).unwrap();
    assert!(app.session.is_dirty());
    let first_uid = app.session.uid;
    // Files ▸ Switch folder ▸ double-click another design adds a tab and leaves the first tab,
    // its edit and its unsaved marker as they were, without a prompt.
    let mut other = Session::default();
    other.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    other.path = Some(desktop.root.join("Other.sc").to_string_lossy().into_owned());
    ui::documents::open_tab(app, other).unwrap();
    assert_ne!(app.session.uid, first_uid, "the other design is shown in its own tab");
    let sheets = ui::documents::control(app, &json!({}));
    assert_eq!(sheets["documents"].as_array().map(Vec::len), Some(2), "{sheets}");
    assert!(sheets["closing"].is_null() && sheets["quitting"] == false, "switching never opens a save prompt: {sheets}");
    let first_index = ui::documents::open_sessions(app).iter()
        .position(|session| session.uid == first_uid).expect("the first tab stays open");
    let tabs = ui::documents::tabs_info(app);
    assert_eq!(tabs[first_index].1, true, "the waiting tab keeps its unsaved marker: {tabs:?}");
    assert!(ui::documents::open_sessions(app)[first_index].is_dirty(), "the waiting tab keeps its edits");
    // Switching by tab also keeps them and asks nothing.
    ui::documents::switch(app, first_index);
    assert_eq!(app.session.uid, first_uid);
    assert!(app.session.is_dirty());
    let sheets = ui::documents::control(app, &json!({}));
    assert!(sheets["closing"].is_null() && sheets["quitting"] == false, "switching tabs asks nothing: {sheets}");
    // Closing that design still asks first.
    ui::documents::close(app, first_index, false);
    let sheets = ui::documents::control(app, &json!({}));
    assert_eq!(sheets["closing"], json!(first_index), "closing the unsaved design asks first: {sheets}");
}

#[test]
fn a_copied_files_tab_shows_its_own_file_name() {
    let owner = Temp::new("copy-tab");
    let dir = owner.to_path_buf();
    let mut design = Session::default();
    design.execute("solid.box", &json!({"length": 19, "width": 28, "height": 37})).unwrap();
    design.doc_mut().name = "R2v2 Block".into();
    let bytes = solidcraft_engine::io::write_design(&design.doc);
    let original = dir.join("R2v2 Block.sc");
    let copy = dir.join("R2v2 Block (copy).sc");
    std::fs::write(&original, &bytes).unwrap();
    std::fs::copy(&original, &copy).unwrap();
    let mut desktop = Desktop::new();
    desktop.app.open_path(original.to_str().unwrap()).unwrap();
    desktop.app.open_path(copy.to_str().unwrap()).unwrap();
    assert_eq!(desktop.app.session.doc.name, "R2v2 Block", "the copied file still carries the design's own name");
    let tabs = ui::documents::tabs_info(&desktop.app);
    assert!(tabs.iter().any(|(name, _)| name == "R2v2 Block"), "{tabs:?}");
    assert!(tabs.iter().any(|(name, _)| name == "R2v2 Block (copy)"), "the copied file's tab shows its own name: {tabs:?}");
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
#[cfg(unix)]
fn a_blocked_switch_reports_the_design_as_not_opened() {
    let mut usable = Desktop::new();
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
fn a_blocked_switch_from_the_files_path_opens_no_tab_and_says_so_plainly() {
    let mut usable = Desktop::new();
    let other = usable.root.join("Other.sc");
    std::fs::copy(usable.root.join("Box.sc"), &other).unwrap();
    let tabs = ui::documents::open_sessions(&usable.app).len();
    let active = usable.app.session.path.clone();
    let uid = usable.app.session.uid;
    // A save holds the window while the Files open of the other design loads.
    let (finish_save, save_parked) = std::sync::mpsc::channel();
    ui::save_job::test_before_save(move || { let _ = save_parked.recv(); });
    assert!(ui::save_job::start(&mut usable.app, "file.save", json!({})));
    usable.app.open_path_async(&other.to_string_lossy());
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

/// The app's one refusal for a switch the window cannot make now.
#[cfg(unix)]
fn busy_words() -> String {
    ui::i18n::tr_reading("ui.document_action_busy").to_owned()
}

/// The plain words for a dialog or disk-change prompt that waits for the person.
#[cfg(unix)]
fn dialog_words() -> String {
    ui::i18n::tr_reading("render.ribbon_finish_dialog").to_owned()
}

#[cfg(unix)]
fn control_engine_execute(usable: &mut Desktop, command: &str, params: Value) -> Value {
    let (mut req, _reply) = ui::control::ControlRequest::trusted_gui(
        "engine.execute", json!({"command": command, "params": params}));
    match ui::control::handle(&mut usable.app, &usable.ctx, &mut req) {
        ui::control::Outcome::Done(reply) => reply,
        ui::control::Outcome::Screenshot { .. } => panic!("engine.execute answered with a screenshot"),
    }
}

#[cfg(unix)]
fn write_other_design(usable: &Desktop) -> PathBuf {
    let other = usable.root.join("Other.sc");
    let mut session = Session::default();
    session.execute("solid.sphere", &json!({"diameter": 7})).unwrap();
    std::fs::write(&other, solidcraft_engine::io::write_design(&session.doc)).unwrap();
    other
}

#[test]
#[cfg(unix)]
fn a_refused_control_doc_open_changes_nothing_and_says_the_dialog_words() {
    let mut usable = Desktop::new();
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
    let mut usable = Desktop::new();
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
    let mut usable = Desktop::new();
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
    let mut usable = Desktop::new();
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
    let mut usable = Desktop::new();
    let other = usable.root.join("Unmeshed.sc");
    let mut session = Session::default();
    session.execute("solid.sphere", &json!({"diameter": 8})).unwrap();
    std::fs::write(&other, solidcraft_engine::io::write_design(&session.doc)).unwrap();
    let tabs = ui::documents::open_sessions(&usable.app).len();
    usable.app.open_path_async(&other.to_string_lossy());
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
    let mut usable = Desktop::new();
    let other = usable.root.join("Refused.sc");
    let mut session = Session::default();
    session.execute("solid.sphere", &json!({"diameter": 9})).unwrap();
    std::fs::write(&other, solidcraft_engine::io::write_design(&session.doc)).unwrap();
    let framing_before = ui::test_open_meshing_framing(&usable.app);
    assert!(!framing_before, "no open framing is pending before the open");
    let path_before = usable.app.session.path.clone();
    let tabs = ui::documents::open_sessions(&usable.app).len();
    usable.app.disk_prompt = true;
    usable.app.open_path_async(&other.to_string_lossy());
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
fn a_blank_tab_replacement_is_refused_while_a_file_dialog_waits() {
    let mut usable = Desktop::new();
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
    let mut usable = Desktop::new();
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
    usable.app.open_path_async(&other.to_string_lossy());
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
    let mut usable = Desktop::new();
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
    let mut usable = Desktop::new();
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
fn an_auto_allowed_notice_uses_the_plain_tool_title() {
    let mut usable = Desktop::new();
    ui::agent_chat::test_as_builtin_running(&mut usable.app);
    let shown = ui::agent_chat::test_permission_notice(&mut usable.app, "intcad-app_set_parameter");
    assert_eq!(shown, "Auto-allowed: Intcad app set parameter (Intcad checks its own tools itself)", "{shown}");
}
