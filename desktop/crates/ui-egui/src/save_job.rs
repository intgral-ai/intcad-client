//! Save and Save As off the window's thread (#3044): writing a large design (and the model a
//! save keeps with it) takes long enough that the window must keep drawing meanwhile. The
//! command runs on a copy of the session on a worker; the design waits for it like it waits for
//! a file picker, and the outcome is taken up as running the command here would have left it.

#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use serde_json::Value;
use solidcraft_engine::Session;

use crate::SolveApp;

/// Reserved metadata is written only by the project and repository operations, never by
/// application file tools. Check both the supplied path and its existing on-disk ancestors.
#[cfg(not(target_arch = "wasm32"))]
fn protected_component(path: &Path) -> bool {
    path.iter().any(|part| {
        part.to_str().map(|part| part.trim_end_matches(['.', ' '])).is_some_and(|part| {
            part.eq_ignore_ascii_case(".intcad") || part.eq_ignore_ascii_case(".git")
        })
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn is_protected_file_destination(path: &Path) -> bool {
    protected_component(path)
        || intcad_project::path::canonical_with_missing(path).as_deref().is_some_and(protected_component)
}

/// Shared destination check for app saves and exports, including copies used by workers.
pub(crate) fn destination_refusal(session: &Session, command: &str, params: &Value) -> Option<&'static str> {
    #[cfg(target_arch = "wasm32")]
    { let _ = (session, command, params); None }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if !matches!(command, "file.save" | "file.save_as" | "file.save_mesh")
            && !command.starts_with("file.export")
            && !matches!(command, "view.export_dxf" | "sketch.export_dxf" | "library.export")
        {
            return None;
        }
        let explicit = params.get("path").and_then(Value::as_str).filter(|path| !path.trim().is_empty());
        let path = explicit.or_else(|| if command == "file.save" { session.path.as_deref() } else { None })?;
        if is_protected_file_destination(Path::new(path)) {
            return Some("ui.save_project_records");
        }
        match protected_export_sidecar(session, command, path, params) {
            Ok(true) => Some("ui.save_project_records"),
            Ok(false) => None,
            Err(()) => Some("ui.export_destination_unchecked"),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn protected_export_sidecar(session: &Session, command: &str, path: &str, params: &Value) -> Result<bool, ()> {
    use solidcraft_engine::io::Format;
    let format = match command {
        "file.export_obj" => Format::Obj,
        "file.export_urdf" => Format::Urdf,
        "file.export" => match Format::from_name(params.get("format").and_then(Value::as_str).unwrap_or(path)) {
            Ok(format) => format,
            Err(_) => return Ok(false), // The Engine refuses unsupported formats before writing.
        },
        _ => return Ok(false),
    };
    let path = Path::new(path);
    match format {
        Format::Obj => {
            let protected = protected_sidecar_target(&path.with_extension("mtl"));
            if protected == Ok(false) {
                return protected;
            }
            // OBJ only writes a material library if a selected body has a color.
            let Ok(bodies) = solidcraft_engine::params::string_list(command, params, "bodies") else {
                return Ok(false);
            };
            if session.model.is_stale() {
                return Err(());
            }
            let world = session.world_state().map_err(|_| ())?;
            let painted = session.doc.painted(&world);
            if painted.bodies.iter().any(|body| (bodies.is_empty() || bodies.contains(&body.name)) && body.body.color().is_some()) {
                protected
            } else {
                Ok(false)
            }
        }
        Format::Urdf => {
            // The pinned exporter sanitizes `{stem}-{label}` (with optional
            // collision and uniqueness suffixes). Check every existing name
            // in that family without generating the meshes twice.
            let stem = path.file_stem().map(|name| name.to_string_lossy())
                .unwrap_or_else(|| session.doc.name.as_str().into());
            let mut prefix: String = stem.chars().map(|ch| match ch {
                'A'..='Z' => ch.to_ascii_lowercase(),
                'a'..='z' | '0'..='9' | '_' | '-' => ch,
                _ => '_',
            }).collect();
            prefix.push('-');
            let dir = path.parent().filter(|dir| !dir.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
            let entries = match std::fs::read_dir(dir) {
                Ok(entries) => entries,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
                Err(_) => return Err(()),
            };
            for entry in entries {
                let entry = entry.map_err(|_| ())?;
                let name = entry.file_name().to_string_lossy().trim_end_matches(['.', ' ']).to_ascii_lowercase();
                let Some(label) = name.strip_prefix(&prefix).and_then(|name| name.strip_suffix(".stl")) else {
                    continue;
                };
                // With no instances there are no other components or name collisions.
                if session.doc.occurrences.is_empty() && !matches!(label, "base" | "base-collision") {
                    continue;
                }
                if protected_sidecar_target(&entry.path())? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        _ => Ok(false),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn protected_sidecar_target(path: &Path) -> Result<bool, ()> {
    let mut target = std::path::absolute(path).map_err(|_| ())?;
    // canonicalize alone cannot follow a dangling final link. Resolve that
    // name explicitly first, including chains of relative links.
    for _ in 0..40 {
        match std::fs::symlink_metadata(&target) {
            Ok(metadata) if metadata.is_symlink() => {
                let link = std::fs::read_link(&target).map_err(|_| ())?;
                target = target.parent().ok_or(())?.join(link);
                continue;
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(()),
        }
        let resolved = intcad_project::path::canonical_with_missing(&target).ok_or(())?;
        return Ok(protected_component(&resolved));
    }
    Err(())
}

/// A save being written on a worker thread.
pub struct Saving {
    command: &'static str,
    session_uid: u64,
    done: std::sync::mpsc::Receiver<(Session, Result<Value, SaveError>)>,
}

enum SaveError {
    Engine,
    Refused(SaveRefusal),
    #[cfg(not(target_arch = "wasm32"))]
    ProtectedDestination,
}

/// The pinned Engine returns these two no-write refusals as `Other`, with the exact destination
/// prepended. Match its full reason, never a substring of a filesystem error or of a filename
/// supplied by the caller.
#[cfg(not(target_arch = "wasm32"))]
fn engine_save_refusal(session: &Session, error: &solidcraft_engine::EngineError) -> Option<SaveRefusal> {
    let solidcraft_engine::EngineError::Other(message) = error else { return None };
    let reason = message.strip_prefix(session.path.as_deref()?)?.strip_prefix(": ")?;
    match reason {
        "the design was opened read-only; save it to another file with file.save_as" =>
            Some(SaveRefusal::ReadOnly),
        "the file was changed by another program or computer since it was opened or last saved; save to another file with file.save_as, or pass `overwrite: true` to replace it" =>
            Some(SaveRefusal::ChangedOnDisk),
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum SaveRefusal {
    ReadOnly,
    ChangedOnDisk,
}

impl SaveRefusal {
    fn localized(self, zh: bool) -> String {
        let (summary, next) = match (self, zh) {
            (Self::ReadOnly, false) => ("The design is read-only.", "Use Save As to save a copy."),
            (Self::ReadOnly, true) => ("此设计为只读。", "请使用“另存为”保存副本。"),
            (Self::ChangedOnDisk, false) => ("The file changed on disk.", "Review the changes on disk before saving."),
            (Self::ChangedOnDisk, true) => ("磁盘上的文件已更改。", "请先检查磁盘上的更改，再保存。"),
        };
        format!("{summary} {next}")
    }
}

#[cfg(feature = "test-support")]
thread_local! {
    static TEST_BEFORE_SAVE: std::cell::RefCell<Option<Box<dyn FnOnce() + Send>>> = std::cell::RefCell::new(None);
}

#[doc(hidden)]
#[cfg(feature = "test-support")]
pub fn test_before_save(before: impl FnOnce() + Send + 'static) {
    TEST_BEFORE_SAVE.with(|hook| hook.replace(Some(Box::new(before))));
}

/// Run `file.save` or `file.save_as` with `params`. On the desktop it runs on a worker and is
/// taken up by [`tick`] (true: it is under way); in the browser, or when no thread can start, it
/// runs here and is finished on return (false).
pub fn start(app: &mut SolveApp, command: &'static str, params: Value) -> bool {
    // An assembly reading its links for a part edited in place takes them up when the read is
    // done: a save before then would record a design that is about to change as saved.
    if let Some(name) = crate::edit_in_place::refreshing_assembly(app) {
        app.set_status(crate::i18n::format("ui.edit_in_place_save_waits", &[("name", &name)]), true);
        return false;
    }
    #[cfg(not(target_arch = "wasm32"))]
    if app.saving.is_none() && app.file_picker.is_none() && !app.file_load.busy() {
        let mut copy = app.session.scratch();
        // The copy has no file: the command saves to this session's (and names the design after it).
        copy.path.clone_from(&app.session.path);
        let (tx, rx) = std::sync::mpsc::channel();
        let given = params.clone();
        let scope = solidcraft_engine::io::vfs::current_scope();
        #[cfg(feature = "test-support")]
        let before = TEST_BEFORE_SAVE.with(|hook| hook.take());
        let job = std::thread::Builder::new().name("save".into()).spawn(move || {
            #[cfg(feature = "test-support")]
            if let Some(before) = before {
                before();
            }
            let r = solidcraft_engine::io::vfs::scoped(scope, || {
                if destination_refusal(&copy, command, &given).is_some() {
                    return Err(SaveError::ProtectedDestination);
                }
                copy.execute(command, &given).map_err(|error| {
                    if let Some(refusal) = engine_save_refusal(&copy, &error) {
                        SaveError::Refused(refusal)
                    } else {
                        SaveError::Engine
                    }
                })
            });
            let _ = tx.send((copy, r));
        });
        if job.is_ok() {
            app.saving = Some(Saving { command, session_uid: app.session.uid, done: rx });
            return true;
        }
        // No thread to write on: save here, as before.
    }
    let _ = app.run(command, params);
    false
}

/// Take up a finished save (`wait`: wait for a running one).
pub fn tick(app: &mut SolveApp, wait: bool) {
    let Some(saving) = app.saving.as_ref() else { return };
    let outcome = if wait {
        saving.done.recv().ok()
    } else {
        match saving.done.try_recv() {
            Ok(outcome) => Some(outcome),
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
        }
    };
    let Some(saving) = app.saving.take() else { return };
    let (command, session_uid) = (saving.command, saving.session_uid);
    if !crate::documents::open_sessions(app).iter().any(|session| session.uid == session_uid) {
        // A file reload closed the design while the save worker was still writing.
        // Its result belongs to the closed design, never to the replacement.
        app.finish_command(command, &Err("the save belonged to a design that was replaced".into()));
        return;
    }
    let (r, copy) = match outcome {
        Some((copy, Ok(v))) => (Ok(v), Some(copy)),
        Some((_, Err(error))) => (Err(localized_save_error(app, error)), None),
        None => (Err(format!("{command}: the save stopped")), None),
    };
    if let Some(copy) = &copy {
        adopt_saved_copy(app, session_uid, copy);
    }
    if session_uid == app.session.uid {
        app.finish_command(command, &r);
        crate::documents::saved_for_close(app);
    } else {
        finish_background_save(app, session_uid, command, &r);
    }
}

fn localized_save_error(app: &SolveApp, error: SaveError) -> String {
    let _language = crate::i18n::scope(&app.preferences.language);
    let zh = crate::i18n::language() == "zh";
    match error {
        SaveError::Refused(refusal) => refusal.localized(zh),
        SaveError::Engine => {
            if zh {
                "无法确认设计是否已保存。请先检查磁盘上的文件，再重新保存。".into()
            } else {
                "We couldn't verify what changed. Check the file on disk before saving again.".into()
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        SaveError::ProtectedDestination => {
            crate::i18n::Locale::for_language(&app.preferences.language).format("ui.save_project_records", &[])
        }
    }
}

fn adopt_saved_copy(app: &mut SolveApp, session_uid: u64, copy: &Session) {
    let opened = crate::documents::session_by_uid_mut(app, session_uid).and_then(|session| {
        session.adopt_save(copy);
        session.path.clone()
    });
    // The save gave this open session a path, perhaps one whose tab was closed earlier.
    if let Some(path) = opened {
        crate::file_tree::reload_opened(app, &path);
    }
}

/// Finish a save whose tab is not the one shown. It must not echo in, rename or mark the shown
/// design; the saved design and the window get the result.
fn finish_background_save(app: &mut SolveApp, uid: u64, command: &str, result: &Result<Value, String>) {
    let path = crate::documents::session_by_uid_mut(app, uid).and_then(|session| session.path.clone());
    match result {
        Ok(_) => {
            let Some(path) = path else { return };
            app.home.add_recent(&path);
            let language = crate::i18n::Locale::for_language(&app.preferences.language);
            let saved = language.format("ui.design_saved", &[("path", &path)]);
            app.set_status(saved.clone(), false);
            if let Some(session) = crate::documents::session_by_uid_mut(app, uid) {
                session.echo(saved);
            }
        }
        Err(error) => {
            let message = crate::friendly_error(command, error);
            app.set_status(message.clone(), true);
            if let Some(session) = crate::documents::session_by_uid_mut(app, uid) {
                session.echo(message);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn a_pending_save_blocks_feature_computation_and_completed_transaction_adoption() {
        let mut h = crate::scenario::Harness::new();
        h.app.home.open = false;
        h.app.run("sketch.create", json!({"plane":"XY"})).unwrap();
        h.app.run("sketch.rectangle.two_point", json!({"p0":[0,0],"p1":[10,10]})).unwrap();
        h.app.finish_sketch();
        h.app.start("solid.extrude");
        h.frames(2);
        let dialog = h.app.dialog.as_ref().unwrap().clone();
        let cmds = crate::dialogs::apply_commands(&h.app, &dialog).unwrap();
        let prepared = h.app.session.scratch().compute_commands(&cmds, None).unwrap();
        let document = h.app.session.doc.clone();
        let history = h.app.session.undo.len();
        let (_save_finish, save_done) = std::sync::mpsc::channel();
        h.app.saving = Some(super::Saving { command: "file.save", session_uid: h.app.session.uid, done: save_done });
        h.app.apply_off_thread = Some(std::time::Duration::ZERO);
        assert!(crate::dialogs::begin_applying(&h.app, &dialog).is_none());
        assert!(crate::dialogs::run_dialog(&mut h.app, &dialog).unwrap_err().contains("file operation"));
        let (finish, done) = std::sync::mpsc::channel();
        h.app.applying = Some(crate::dialogs::Applying {
            done,
            ready: None,
            seen: true,
            started: crate::now_ms(),
            cmds,
            progress: Default::default(),
            quality: Default::default(),
        });
        finish.send(Ok(prepared)).ok().unwrap();
        // Run just the dialog, without the normal frame's save polling.
        let mut out = h.ctx.run_ui(Default::default(), |ui| crate::dialogs::show(&mut h.app, ui.ctx()));
        // Not drawn: discard the texture updates explicitly.
        out.textures_delta.clear();
        assert!(std::sync::Arc::ptr_eq(&document, &h.app.session.doc));
        assert_eq!(h.app.session.undo.len(), history);
        assert!(h.app.dialog.as_ref().unwrap().error.as_ref().unwrap().contains("file operation"));
    }

    /// #6003: an agent's `engine.script` that arrives while the window's Save is being written
    /// waits for the save, as the other design-changing requests do, and runs after it: the
    /// file has the design as it was when Save was pressed, and the script's change is left
    /// unsaved. Before, the script ran at once, and taking up the save marked its change saved.
    #[test]
    fn a_script_waits_for_a_save_being_written() {
        let mut h = crate::scenario::Harness::new();
        h.app.home.open = false;
        h.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        let path = h.dir.join("Plate.solidcraft");
        // The save, written on a worker, finishes when the test says.
        let mut copy = h.app.session.scratch();
        copy.execute("file.save_as", &json!({"path": path.to_string_lossy()})).unwrap();
        let (finish, done) = std::sync::mpsc::channel();
        h.app.saving = Some(super::Saving { command: "file.save_as", session_uid: h.app.session.uid, done });
        let (tx, rx) = std::sync::mpsc::channel();
        h.app.control_rx = Some(rx);
        let (req, reply) =
            crate::control::ControlRequest::trusted_gui("engine.script", json!([{"command": "solid.sphere", "params": {"diameter": 4}}]));
        tx.send(req).unwrap();
        h.app.drain_control(&h.ctx);
        assert!(reply.try_recv().is_err(), "held while the save is written");
        assert_eq!(h.app.session.doc.features.len(), 1);
        finish.send((copy, Ok(json!({})))).unwrap();
        super::tick(&mut h.app, false);
        assert!(h.app.saving.is_none() && !h.app.session.is_dirty());
        h.app.drain_control(&h.ctx);
        assert!(reply.try_recv().is_ok(), "run once the save is taken up");
        assert_eq!(h.app.session.doc.features.len(), 2);
        assert!(h.app.session.is_dirty(), "the script's change is not in the file");
    }

    /// #6003: a save is taken up as saved only for the design it wrote. A design changed while
    /// the save was being written keeps its file and name from the save, but stays unsaved.
    #[test]
    fn a_design_changed_during_its_save_stays_unsaved() {
        let mut h = crate::scenario::Harness::new();
        h.app.home.open = false;
        h.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        let path = h.dir.join("Plate.solidcraft");
        let mut copy = h.app.session.scratch();
        copy.execute("file.save_as", &json!({"path": path.to_string_lossy()})).unwrap();
        let (finish, done) = std::sync::mpsc::channel();
        h.app.saving = Some(super::Saving { command: "file.save_as", session_uid: h.app.session.uid, done });
        // A change that reaches the session past the window's guards.
        h.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
        finish.send((copy, Ok(json!({})))).unwrap();
        super::tick(&mut h.app, false);
        assert_eq!(h.app.session.path.as_deref(), path.to_str());
        assert_eq!(h.app.session.doc.name, "Plate");
        assert!(h.app.session.is_dirty(), "the sphere is not in the file");
    }

    /// #3044: Save writes on a worker while the window keeps drawing; the design waits (commands
    /// are refused) until the save is taken up, which leaves it saved under its file, in the
    /// recent files, with the command echoed, as a save run here does.
    #[test]
    fn save_writes_on_a_worker_and_is_taken_up_like_a_save_here() {
        let mut h = crate::scenario::Harness::new();
        h.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        let path = h.dir.join("Plate.solidcraft");
        assert!(super::start(&mut h.app, "file.save_as", json!({"path": path.to_string_lossy()})), "under way on a worker");
        assert!(h.app.file_picker_busy() && h.app.run("solid.sphere", json!({"diameter": 4})).is_err(), "the design waits for it");
        h.frame();
        h.settle();
        assert!(h.app.saving.is_none() && !h.app.session.is_dirty());
        assert_eq!(h.app.session.path.as_deref(), path.to_str());
        assert_eq!(h.app.session.doc.name, "Plate");
        assert!(h.app.home.recent.iter().any(|r| r.as_str() == path.to_str().unwrap()), "{:?}", h.app.home.recent);
        assert!(h.app.session.log.iter().any(|l| l.contains("Save As")), "{:?}", h.app.session.log);
        // A failing save reports why, and leaves the changes unsaved.
        h.app.run("solid.sphere", json!({"diameter": 4})).unwrap();
        let bad = h.dir.join("missing").join("x.solidcraft");
        super::start(&mut h.app, "file.save_as", json!({"path": bad.to_string_lossy()}));
        super::tick(&mut h.app, true);
        assert!(h.app.session.is_dirty() && h.app.status.as_ref().is_some_and(|(_, _, error)| *error));
    }

    /// Protected project metadata (.git and .intcad) is refused for saves and exports.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn protected_project_destinations_are_refused() {
        let mut h = crate::scenario::Harness::new();
        h.app.home.open = false;
        h.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        let root = h.dir.join("protected");
        std::fs::create_dir_all(&root).unwrap();
        let design = root.join("Box.sc");
        std::fs::write(&design, solidcraft_engine::io::write_design(&h.app.session.doc)).unwrap();
        h.app.session.path = Some(design.to_string_lossy().into_owned());
        h.app.session.mark_saved();
        h.app.run("solid.sphere", json!({"diameter": 4})).unwrap();

        for protected in [root.join(".git").join("hooks").join("x.sc"), root.join(".intcad").join("x.sc")] {
            let params = json!({"path": protected.to_string_lossy()});
            assert_eq!(
                super::destination_refusal(&h.app.session, "file.save_as", &params),
                Some("ui.save_project_records"),
                "protected destination {}",
                protected.display(),
            );
            assert!(!super::start(&mut h.app, "file.save_as", params), "the save is refused");
            assert!(!protected.exists(), "nothing is written to {}", protected.display());
        }
        assert!(h.app.status.as_ref().is_some_and(|(_, _, error)| *error));
        assert!(h.app.session.is_dirty());
    }
}
