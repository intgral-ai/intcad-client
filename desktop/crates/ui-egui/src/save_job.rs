//! Save and Save As off the window's thread (#3044): writing a large design (and the model a
//! save keeps with it) takes long enough that the window must keep drawing meanwhile. The
//! command runs on a copy of the session on a worker; the design waits for it like it waits for
//! a file picker, and the outcome is taken up as running the command here would have left it.
//!
//! A save in a Work Items project also records the saved design as one local commit (#93) while
//! Tickets are enabled (`crate::tickets::enabled`): the worker takes the adoption snapshot before
//! it reports completion, then the owner starts one background record job. Recording never
//! changes the document, its undo history or dirty state, and a failed record never turns the
//! save itself into a failure. While Tickets are disabled a save only writes its files and reports
//! a write failure; it takes no snapshot, starts no record and arms no identity retry.

use std::path::{Path, PathBuf};

use serde_json::Value;
use solidcraft_engine::Session;

use crate::SolveApp;

/// Only the isolated editor's assigned regular file may use its private write scope.
pub(crate) fn assigned_editor_save(path: &str, session: &Session, command: &str, params: &Value) -> bool {
    command == "file.save" && session.path.as_deref() == Some(path)
        && params.get("path").is_none_or(|value| value.as_str() == Some(path))
        && (params.is_object() || params.is_null())
        && std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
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
        if intcad_project::work_items::action::is_protected_file_destination(Path::new(path)) {
            return Some("ui.work_items_save_project_records");
        }
        match protected_export_sidecar(session, command, path, params) {
            Ok(true) => Some("ui.work_items_save_project_records"),
            Ok(false) => None,
            Err(()) => Some("ui.window_work_export_destination_unchecked"),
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
        return Ok(intcad_project::work_items::action::is_protected_file_destination(&resolved));
    }
    Err(())
}

/// What a finished save captured for Work Items adoption: a snapshot, why one could not be
/// taken, or nothing when the save is not in a Work Items project.
pub type SavedCapture = Option<Result<intcad_project::work_items::SavedSnapshot, intcad_project::work_items::ActionError>>;

/// What the record job is doing, as the window and the Work Items page show it.
#[derive(Clone, Debug, PartialEq)]
pub enum RecordStateView {
    Recording,
    Recorded { commit: String, warning: Option<String> },
    NoChange,
    CheckSettled,
    Superseded,
    SaveFailed(intcad_project::work_items::PageError),
    Unverified { reason: String },
    Refused(intcad_project::work_items::PageError),
    NotRecorded { reason: String, situation: intcad_project::work_items::Situation, retryable: bool, identity: bool },
}

/// The last record job's state, scoped to the checkout that produced it.
#[derive(Clone, Debug)]
pub struct RecordStatus {
    pub root: PathBuf,
    pub path: Option<String>,
    pub view: RecordStateView,
    /// Who wrote this record, in the page's actor form (an account id, or the agent acting for
    /// it), when the job knows. `None` for a check that adopted an earlier write.
    pub actor: Option<String>,
}

/// A save being written on a worker thread.
pub struct Saving {
    command: &'static str,
    session_uid: u64,
    /// The file this save writes, recorded when it starts: it still names the checkout after a
    /// delivery or reload replaces the session.
    path: Option<String>,
    /// The project root at save start, for an unsaved design with no path yet.
    root: Option<PathBuf>,
    done: std::sync::mpsc::Receiver<(Session, Result<Value, SaveError>, SavedCapture)>,
    #[cfg(not(target_arch = "wasm32"))]
    work: Option<WorkSave>,
}

enum SaveError {
    Engine(String),
    WriterGone,
    #[cfg(not(target_arch = "wasm32"))]
    Refused(intcad_project::work_items::PageError),
    #[cfg(not(target_arch = "wasm32"))]
    ProtectedDestination,
    #[cfg(not(target_arch = "wasm32"))]
    CopyChanged,
    #[cfg(not(target_arch = "wasm32"))]
    Cancelled,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
struct WorkSaveTarget {
    checkout: crate::tickets::WorkItemsRootKey,
    branch: String,
    path: PathBuf,
    turn: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// The Assistant's admission pin, checked again by the disk worker.
    admission: Option<(std::sync::Arc<std::sync::atomic::AtomicU64>, u64)>,
}

struct WorkSave {
    #[cfg(not(target_arch = "wasm32"))]
    target: WorkSaveTarget,
    #[cfg(not(target_arch = "wasm32"))]
    actor: intcad_project::work_items::Actor,
    #[cfg(not(target_arch = "wasm32"))]
    writer: crate::account::RecordWriter,
    #[cfg(not(target_arch = "wasm32"))]
    account: crate::tickets::AccountEpoch,
    #[cfg(not(target_arch = "wasm32"))]
    session_uid: u64,
    #[cfg(not(target_arch = "wasm32"))]
    completion: Option<crate::control::WorkSaveCompletion>,
    #[cfg(not(target_arch = "wasm32"))]
    admission: Option<(std::sync::Arc<std::sync::atomic::AtomicU64>, u64)>,
}

/// Whether a save still writing belongs to an open design in this checkout. A save in another
/// project, or one whose design was already replaced, does not hold this window's files.
pub(crate) fn save_in_progress_within(app: &SolveApp, root: &Path) -> bool {
    app.saving.as_ref().is_some_and(|saving| {
        saving.path.as_deref().is_some_and(|path| {
            intcad_project::path::relative_within(Path::new(path), root).is_some()
        }) || saving.root.as_deref().is_some_and(|saved_root| {
            intcad_project::path::relative_within(saved_root, root).is_some()
                || intcad_project::path::relative_within(root, saved_root).is_some()
        })
    })
}

/// A save that stays in flight until [`end_test_save`]: the desktop host tests the deferred
/// Work Items guard without timing a real write.
#[cfg(feature = "test-support")]
pub fn begin_test_save(app: &mut SolveApp, session_uid: u64) {
    let (send, done) = std::sync::mpsc::channel();
    std::mem::forget(send);
    let path = crate::documents::open_sessions(app).into_iter()
        .find(|session| session.uid == session_uid)
        .and_then(|session| session.path.clone());
    let root = if path.is_none() { crate::tickets::root(app) } else { None };
    app.saving = Some(Saving { command: "file.save", session_uid, path, root, done,
        #[cfg(not(target_arch = "wasm32"))]
        work: None,
    });
}

#[cfg(feature = "test-support")]
pub fn begin_test_save_unsaved(app: &mut SolveApp, root: std::path::PathBuf) {
    let (send, done) = std::sync::mpsc::channel();
    std::mem::forget(send);
    app.saving = Some(Saving { command: "file.save", session_uid: app.session.uid, path: None, root: Some(root), done,
        #[cfg(not(target_arch = "wasm32"))]
        work: None,
    });
}

#[cfg(feature = "test-support")]
pub fn end_test_save(app: &mut SolveApp) {
    app.saving = None;
}

/// One unit of background record work. A newer save replaces a queued older one.
#[derive(Clone)]
enum RecordTask {
    Snapshot {
        snapshot: intcad_project::work_items::SavedSnapshot,
        owner: Option<(intcad_project::work_items::Actor, crate::account::RecordWriter)>,
        /// The admission the save was captured under, checked at adoption's durable stages.
        admission: Option<(std::sync::Arc<std::sync::atomic::AtomicU64>, u64)>,
        /// The Assistant's chat turn, checked at adoption's durable stages.
        turn: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    },
    Resnapshot { root: PathBuf, path: PathBuf, writer: crate::account::RecordWriter },
    Current { root: PathBuf, writer: Option<crate::account::RecordWriter> },
}

impl RecordTask {
    fn root(&self) -> PathBuf {
        match self {
            Self::Snapshot { snapshot, .. } => snapshot.root.clone(),
            Self::Resnapshot { root, .. } => root.clone(),
            Self::Current { root, .. } => root.clone(),
        }
    }

    fn path(&self) -> Option<String> {
        match self {
            Self::Snapshot { snapshot, .. } => Some(snapshot.path.clone()),
            Self::Resnapshot { path, .. } => Some(path.to_string_lossy().into_owned()),
            Self::Current { .. } => None,
        }
    }
}

struct RecordReply {
    task: RecordTask,
    root: PathBuf,
    path: Option<String>,
    outcome: Result<intcad_project::work_items::RecordOutcome, intcad_project::work_items::PageError>,
}

#[cfg(not(target_arch = "wasm32"))]
struct RunningRecord {
    result: std::sync::mpsc::Receiver<RecordReply>,
    root: crate::tickets::WorkItemsRootKey,
    path: Option<String>,
    generation: u64,
    account: crate::tickets::AccountEpoch,
    work: Option<WorkSave>,
}

/// The saved design being recorded, and the last outcome.
#[derive(Default)]
pub struct RecordState {
    #[cfg(not(target_arch = "wasm32"))]
    running: Option<RunningRecord>,
    #[cfg(not(target_arch = "wasm32"))]
    queued: Option<(RecordTask, crate::tickets::WorkItemsRootKey)>,
    /// The task that failed only for a missing Git identity: after the identity form writes the
    /// repository's own `user.name` and `user.email`, run it again.
    #[cfg(not(target_arch = "wasm32"))]
    identity_retry: Option<RecordTask>,
    /// Bumped when an account change revokes the page state: a reply from an older generation is
    /// dropped instead of restoring another account's status.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) generation: u64,
    pub(crate) last: Option<RecordStatus>,
    #[cfg(not(target_arch = "wasm32"))]
    last_checkout: Option<crate::tickets::WorkItemsRootKey>,
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn retire_record_checkout(app: &mut SolveApp, checkout: &crate::tickets::WorkItemsRootKey) {
    if app.save_record.queued.as_ref().is_some_and(|(_, queued)| queued == checkout) {
        app.save_record.queued = None;
    }
    if app.save_record.last_checkout.as_ref() == Some(checkout) {
        app.save_record.last = None;
        app.save_record.last_checkout = None;
        app.save_record.identity_retry = None;
    }
}

impl RecordState {
    /// Whether a record job is running or one waits behind it.
    pub fn busy(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.running.is_some() || self.queued.is_some()
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }
}

/// Run `file.save` or `file.save_as` with `params`. On the desktop it runs on a worker and is
/// taken up by [`tick`] (true: it is under way); in the browser, or when no thread can start, it
/// runs here and is finished on return (false).
pub fn start(app: &mut SolveApp, command: &'static str, params: Value) -> bool {
    start_with_writer(app, command, params, None, None)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn start_for_ticket_closure(app: &mut SolveApp, writer: crate::account::RecordWriter) {
    start_with_writer(app, "file.save", serde_json::json!({}), Some(writer), None);
}

/// Save the admitted active design through the same disk worker and adoption path as Ctrl+S.
/// An agent save never falls back to a synchronous or unrecorded command.
#[cfg(not(target_arch = "wasm32"))]
pub fn start_for_work(
    app: &mut SolveApp, lease: crate::work_items_session::WorkLease,
) -> Result<(), crate::work_items_session::BindError> {
    start_for_work_with_turn(app, lease, None)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn start_for_work_with_turn(
    app: &mut SolveApp, lease: crate::work_items_session::WorkLease,
    turn: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
) -> Result<(), crate::work_items_session::BindError> {
    let readiness = crate::tickets::readiness_generation(app);
    start_for_work_with_turn_admitted(app, lease, turn, readiness)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn start_for_work_with_turn_admitted(
    app: &mut SolveApp, lease: crate::work_items_session::WorkLease,
    turn: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>, readiness: u64,
) -> Result<(), crate::work_items_session::BindError> {
    use crate::work_items_session::{BindError, check_save_lease};
    check_save_lease(app, &lease)?;
    let writer = app.account.record_writer().ok_or(BindError::SignedOut)?;
    let path = PathBuf::from(app.session.path.as_deref().ok_or(BindError::NoCopy)?);
    let checkout = crate::tickets::WorkItemsRootKey::new(lease.copy());
    if app.save_record.busy() || app.work_item_editor.is_some()
        || !checkout.verifies_opened(lease.copy())
        || intcad_project::path::relative_within(&path, checkout.as_path()).is_none()
    {
        return Err(BindError::SaveUnavailable);
    }
    let work = WorkSave {
        target: WorkSaveTarget {
            checkout,
            branch: lease.branch().ok_or(BindError::InvalidCopy)?.into(),
            path,
            turn,
            admission: Some((app.work_items_ready.clone(), readiness)),
        },
        actor: lease.actor().clone(),
        writer: writer.clone(),
        account: crate::tickets::work_items_account_epoch(app),
        session_uid: app.session.uid,
        completion: None,
        admission: Some((app.work_items_ready.clone(), readiness)),
    };
    start_with_writer(app, "file.save", serde_json::json!({}), Some(writer), Some(work))
        .then_some(()).ok_or(BindError::SaveUnavailable)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn attach_work_completion(app: &mut SolveApp, completion: crate::control::WorkSaveCompletion) {
    let work = app.saving.as_mut().and_then(|save| save.work.as_mut()).expect("a bound save was just started");
    work.completion = Some(completion);
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_start_for_ticket_closure(app: &mut SolveApp) {
    let writer = app.account.record_writer().expect("the closure fixture must have a live writer");
    start_for_ticket_closure(app, writer);
}

fn start_with_writer(
    app: &mut SolveApp, command: &'static str, mut params: Value,
    writer: Option<crate::account::RecordWriter>, work: Option<WorkSave>,
) -> bool {
    if let Err(error) = app.guard_work_item_save(command, &mut params) {
        app.set_status(error, true);
        return false;
    }
    // While a publication or recovery worker owns this checkout, a save would race the
    // publication's bytes and could land after its verification. Refuse every save entry point.
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(reason) = crate::tickets::work_items_save_block_reason(app, command, &params) {
        app.set_status(crate::i18n::format(reason, &[]), true);
        return false;
    }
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
        let scope = app.work_item_editor_scope().or_else(solidcraft_engine::io::vfs::current_scope);
        // The third-result editor works in its own scratch model; never record its save. A
        // normal save records only while Tickets are enabled; a disabled install writes the
        // files only and never touches Work Items Git state.
        let editor = app.work_item_editor.clone();
        let record = records_after_save(app);
        #[cfg(feature = "test-support")]
        let before = TEST_BEFORE_SAVE.with(|hook| hook.take());
        #[cfg(feature = "test-support")]
        let after_check = TEST_AFTER_WRITER_CHECK.with(|hook| hook.take());
        let worker_writer = writer.clone();
        let target = work.as_ref().map(|save| save.target.clone());
        let job = std::thread::Builder::new().name("save".into()).spawn(move || {
            #[cfg(feature = "test-support")]
            if let Some(before) = before {
                before();
            }
            let r = solidcraft_engine::io::vfs::scoped(scope, || {
                let assigned_editor = editor.as_deref().is_some_and(|path| assigned_editor_save(path, &copy, command, &given));
                if !assigned_editor && destination_refusal(&copy, command, &given).is_some() {
                    return Err(SaveError::ProtectedDestination);
                }
                if target.as_ref().is_some_and(|target| {
                    !target.checkout.verifies_opened(target.checkout.as_path())
                        || !crate::work_items_session::save_branch_matches(target.checkout.as_path(), &target.branch)
                        || copy.path.as_deref().map(Path::new) != Some(target.path.as_path())
                        || intcad_project::path::relative_within(&target.path, target.checkout.as_path()).is_none()
                }) {
                    return Err(SaveError::CopyChanged);
                }
                if target.as_ref().is_some_and(|target| crate::control::chat_turn_cancelled(target.turn.as_deref())) {
                    return Err(SaveError::Cancelled);
                }
                // The Assistant's pin and turn are checked again immediately before the disk
                // write; a missing or stale pin refuses before anything is written.
                if let Some(target) = target.as_ref()
                    && !target.admission.as_ref().is_some_and(|(live, id)| {
                        *id != 0 && live.load(std::sync::atomic::Ordering::Acquire) == *id
                    })
                {
                    return Err(SaveError::Cancelled);
                }
                if worker_writer.as_ref().is_some_and(|writer| !writer.may_start()) {
                    return Err(SaveError::WriterGone);
                }
                #[cfg(feature = "test-support")]
                if let Some(after_check) = after_check {
                    after_check();
                }
                copy.execute(command, &given).map_err(|error| {
                    if let Some(reason) = engine_save_refusal(&copy, &error) {
                        SaveError::Refused(intcad_project::work_items::PageError::refused(reason, error.to_string()))
                    } else {
                        SaveError::Engine(error.to_string())
                    }
                })
            });
            let capture = if record && r.is_ok() {
                let same_disk_save = || copy.path.as_deref().is_some_and(|path| {
                    copy.disk.is_some()
                        && solidcraft_engine::io::design_lock::stamp(path) == copy.disk
                });
                if target.is_none() || same_disk_save() {
                    let capture = snapshot_after_save(&copy.path);
                    if target.is_none() || same_disk_save() { capture } else { None }
                } else {
                    None
                }
            } else {
                None
            };
            let _ = tx.send((copy, r, capture));
        });
        if job.is_ok() {
            let path = if command == "file.save_as" {
                params.get("path").and_then(Value::as_str).map(str::to_string).or_else(|| app.session.path.clone())
            } else {
                app.session.path.clone()
            };
            let root = if path.is_none() { crate::tickets::root(app) } else { None };
            app.saving = Some(Saving { command, session_uid: app.session.uid, path, root, done: rx, work });
            return true;
        }
        // No thread to write on: save here, as before.
    }
    if work.is_some() {
        return false;
    }
    #[cfg(not(target_arch = "wasm32"))]
    if writer.as_ref().is_some_and(|writer| !writer.may_start()) {
        crate::tickets::page_sign_in_refusal(app);
        return false;
    }
    #[cfg(target_arch = "wasm32")]
    let _ = writer;
    let result = app.run(command, params);
    // The synchronous save follows the same rule as the worker: only an enabled Tickets install
    // captures a Work Items snapshot after writing the files.
    let capture = if records_after_save(app) && result.is_ok() {
        snapshot_after_save(&app.session.path)
    } else {
        None
    };
    after_save(app, capture);
    false
}

/// The pinned Engine returns these two no-write refusals as `Other`, with
/// the exact destination prepended. Match its full reason, never a substring
/// of a filesystem error or of a filename supplied by the caller.
#[cfg(not(target_arch = "wasm32"))]
fn engine_save_refusal(session: &Session, error: &solidcraft_engine::EngineError) -> Option<intcad_project::work_items::RefusalReason> {
    use intcad_project::work_items::RefusalReason;
    let solidcraft_engine::EngineError::Other(message) = error else { return None };
    let reason = message.strip_prefix(session.path.as_deref()?)?.strip_prefix(": ")?;
    match reason {
        "the design was opened read-only; save it to another file with file.save_as" =>
            Some(RefusalReason::SaveReadOnly),
        "the file was changed by another program or computer since it was opened or last saved; save to another file with file.save_as, or pass `overwrite: true` to replace it" =>
            Some(RefusalReason::SaveChangedOnDisk),
        _ => None,
    }
}

#[cfg(feature = "test-support")]
thread_local! {
    static TEST_BEFORE_SAVE: std::cell::RefCell<Option<Box<dyn FnOnce() + Send>>> = std::cell::RefCell::new(None);
    static TEST_AFTER_WRITER_CHECK: std::cell::RefCell<Option<Box<dyn FnOnce() + Send>>> = std::cell::RefCell::new(None);
}

#[doc(hidden)]
#[cfg(feature = "test-support")]
pub fn test_before_save(before: impl FnOnce() + Send + 'static) {
    TEST_BEFORE_SAVE.with(|hook| hook.replace(Some(Box::new(before))));
}

#[doc(hidden)]
#[cfg(feature = "test-support")]
pub fn test_after_save_writer_check(after_check: impl FnOnce() + Send + 'static) {
    TEST_AFTER_WRITER_CHECK.with(|hook| hook.replace(Some(Box::new(after_check))));
}

/// Whether a successful manual save may capture a Work Items snapshot for recording. The
/// third-result editor saves its own scratch model, and a disabled Tickets install records
/// nothing, whether the save runs on the worker or synchronously.
fn records_after_save(app: &SolveApp) -> bool {
    app.work_item_editor.is_none() && crate::tickets::enabled(app)
}

/// Take the adoption snapshot on the save worker, before completion is reported, so a newer
/// save cannot replace the file first.
fn snapshot_after_save(path: &Option<String>) -> SavedCapture {
    let Some(path) = path else { return None };
    match intcad_project::work_items::snapshot_saved(Path::new(path)) {
        Ok(Some(snapshot)) => Some(Ok(snapshot)),
        Ok(None) => None,
        Err(error) => Some(Err(error)),
    }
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
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(work) = saving.work {
        use crate::control::WorkSaveResult;
        match outcome {
            Some((copy, Ok(_), capture)) => {
                let post_save = adopt_saved_copy(app, session_uid, &copy);
                after_work_save(app, capture, work, post_save);
                if session_uid == app.session.uid {
                    crate::documents::saved_for_close(app);
                }
            }
            Some((_, Err(SaveError::WriterGone), _)) => work.finish(app, WorkSaveResult::Refused("ui.tickets_sign_in_to_change")),
            Some((_, Err(SaveError::CopyChanged), _)) => work.finish(app, WorkSaveResult::Refused("ui.window_work_save_context_changed")),
            Some((_, Err(SaveError::ProtectedDestination), _)) => work.finish(app, WorkSaveResult::Refused("ui.work_items_save_project_records")),
            Some((_, Err(SaveError::Cancelled), _)) => work.finish(app, WorkSaveResult::Refused("ui.window_work_save_cancelled")),
            Some((_, Err(SaveError::Refused(error)), _)) => {
                let message = if error.refusal() == Some(intcad_project::work_items::RefusalReason::SaveReadOnly) {
                    "ui.window_work_save_read_only"
                } else {
                    "ui.window_work_save_changed_on_disk"
                };
                work.report(app, RecordStateView::SaveFailed(error));
                work.finish(app, WorkSaveResult::Refused(message));
            }
            Some((_, Err(SaveError::Engine(reason)), _)) => {
                work.report(app, RecordStateView::SaveFailed(unverified_save(reason)));
                work.finish(app, WorkSaveResult::SaveUnverified);
            }
            None => {
                work.report(app, RecordStateView::SaveFailed(unverified_save("the save worker stopped")));
                work.finish(app, WorkSaveResult::SaveUnverified);
            }
        }
        return;
    }
    if !crate::documents::open_sessions(app).iter().any(|session| session.uid == session_uid) {
        // A delivery or file reload closed the design while the save worker was still writing.
        // Its result belongs to the closed design, never to the replacement.
        app.finish_command(command, &Err("the save belonged to a design that was replaced".into()));
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    let save_failure = match outcome.as_ref() {
        Some((_, Err(SaveError::Engine(reason)), _)) => Some(unverified_save(reason)),
        Some((_, Err(SaveError::Refused(error)), _)) => Some(error.clone()),
        None => Some(unverified_save("the save worker stopped")),
        _ => None,
    };
    let (r, capture, copy) = match outcome {
        Some((copy, Ok(v), capture)) => (Ok(v), capture, Some(copy)),
        Some((_, Err(SaveError::Engine(error)), _)) => (Err(error), None, None),
        Some((_, Err(SaveError::WriterGone), _)) => {
            #[cfg(not(target_arch = "wasm32"))]
            let message = crate::tickets::page_sign_in_refusal(app);
            #[cfg(target_arch = "wasm32")]
            let message = crate::i18n::format_reading("ui.tickets_sign_in_to_change", &[]);
            (Err(message), None, None)
        }
        #[cfg(not(target_arch = "wasm32"))]
        Some((_, Err(SaveError::ProtectedDestination), _)) => (Err(
            crate::i18n::Locale::for_language(&app.preferences.language).format("ui.work_items_save_project_records", &[])
        ), None, None),
        #[cfg(not(target_arch = "wasm32"))]
        Some((_, Err(SaveError::Refused(error)), _)) => (Err(error.details().into()), None, None),
        #[cfg(not(target_arch = "wasm32"))]
        Some((_, Err(SaveError::CopyChanged | SaveError::Cancelled), _)) => {
            unreachable!("only bound saves return attributed save refusals")
        }
        None => (Err(format!("{command}: the save stopped")), None, None),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let r = if matches!(command, "file.save" | "file.save_as")
        && let Some(error) = save_failure
    {
        let _language = crate::i18n::scope(&app.preferences.language);
        let (summary, next) = error.localized(crate::i18n::language() == "zh");
        if crate::tickets::enabled(app)
            && let Some(path) = saving.path
            && let Some(root) = intcad_project::project::Project::locate(Path::new(&path))
        {
            let checkout = crate::tickets::WorkItemsRootKey::new(&root);
            app.save_record.last_checkout = Some(checkout);
            app.save_record.last = Some(RecordStatus { root, path: Some(path), view: RecordStateView::SaveFailed(error), actor: None });
        }
        Err(format!("{summary} {next}"))
    } else { r };
    if let Some(copy) = &copy {
        adopt_saved_copy(app, session_uid, copy);
    }
    if r.is_ok()
        && let Some(failed) = app.save_record.last.as_ref()
        && matches!(failed.view, RecordStateView::SaveFailed(_))
    {
        // The save that the refusal asked for succeeded; the earlier refusal no longer applies.
        app.save_record.last = None;
        #[cfg(not(target_arch = "wasm32"))]
        {
            app.save_record.last_checkout = None;
        }
    }
    if session_uid == app.session.uid {
        app.finish_command(command, &r);
    } else {
        finish_background_save(app, session_uid, command, &r);
    }
    if r.is_ok() {
        after_save(app, capture);
    }
    if session_uid == app.session.uid {
        crate::documents::saved_for_close(app);
    }
}

/// Adopt the saved copy and return the exact design stamp it produced: the Assistant's turn pin
/// advances only to this stamp, never to a later revision a person edits.
fn adopt_saved_copy(app: &mut SolveApp, session_uid: u64, copy: &Session) -> Option<solidcraft_engine::DocumentStamp> {
    let opened = crate::documents::session_by_uid_mut(app, session_uid).and_then(|session| {
        session.adopt_save(copy);
        session.path.clone()
    });
    // The save gave this open session a path, perhaps one whose tab was closed earlier.
    if let Some(path) = opened {
        crate::file_tree::reload_opened(app, &path);
    }
    crate::documents::session_by_uid_mut(app, session_uid).map(|session| session.document_stamp())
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

/// Keep the save snapshot for one background record job. A job already running keeps only the
/// latest snapshot; an older queued one is superseded by design.
///
/// A capture error — including `snapshot_saved` refusing bytes that grew past the design limit
/// after the save itself succeeded — is reported as "not recorded"; the save is never failed.
/// Public so the desktop host test can drive exactly that branch.
pub fn after_save(app: &mut SolveApp, capture: SavedCapture) {
    if !crate::tickets::enabled(app) {
        return;
    }
    match capture {
        None => {}
        Some(Ok(snapshot)) => {
            start_record(app, RecordTask::Snapshot { snapshot, owner: None, admission: None, turn: None });
        }
        Some(Err(error)) => {
            let Some(root) = current_root(app) else { return };
            use intcad_project::work_items::{ActionError, PageError, RefusalReason};
            let status = RecordStatus {
                root,
                path: app.session.path.clone(),
                view: match error {
                    ActionError::Path(_) => RecordStateView::Refused(PageError::refused(RefusalReason::SavedDesignName, error.to_string())),
                    _ => record_outcome_view(&capture_failure(&error)),
                },
                actor: None,
            };
            report(app, status);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn after_work_save(app: &mut SolveApp, capture: SavedCapture, mut work: WorkSave, post_save: Option<solidcraft_engine::DocumentStamp>) {
    use crate::control::WorkSaveResult;
    use intcad_project::work_items::Situation;
    if let Some(stamp) = post_save {
        work.set_post_save(stamp);
    }
    match capture {
        Some(Ok(snapshot)) if work.target.checkout.verifies_opened(&snapshot.root)
            && snapshot.branch_ref.strip_prefix("refs/heads/") == Some(work.target.branch.as_str())
            && crate::documents::same_path(&snapshot.root.join(&snapshot.path).to_string_lossy(), &work.target.path.to_string_lossy())
            && app.save_record.running.is_none() && app.save_record.queued.is_none() =>
        {
            app.save_record.identity_retry = None;
            let task = RecordTask::Snapshot {
                snapshot,
                owner: Some((work.actor.clone(), work.writer.clone())),
                admission: work.admission.clone(),
                turn: work.target.turn.clone(),
            };
            let checkout = work.target.checkout.clone();
            work.report(app, RecordStateView::Recording);
            work.notice(app, "ui.window_work_save_recording");
            spawn_record(app, task, checkout, Some(work));
        }
        Some(Err(error)) if matches!(
            record_outcome_view(&capture_failure(&error)), RecordStateView::Unverified { .. }
        ) => {
            work.report(app, RecordStateView::Unverified { reason: error.to_string() });
            work.finish(app, WorkSaveResult::RecordUnverified);
        }
        _ => {
            work.report(app, RecordStateView::NotRecorded {
                reason: "the admitted design could not be recorded".into(),
                situation: Situation::NotRecorded, retryable: false, identity: false,
            });
            work.finish(app, WorkSaveResult::SavedNotRecorded);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl WorkSave {
    fn set_post_save(&mut self, stamp: solidcraft_engine::DocumentStamp) {
        if let Some(completion) = self.completion.as_mut() {
            completion.set_post_save(stamp);
        }
    }

    fn report(&self, app: &mut SolveApp, view: RecordStateView) {
        if self.account == crate::tickets::work_items_account_epoch(app)
            && app.account.record_writer_account() == Some(&self.actor.account)
        {
            let root = self.target.checkout.as_path().to_owned();
            let path = self.target.path.to_string_lossy().into_owned();
            app.save_record.last_checkout = Some(self.target.checkout.clone());
            app.save_record.last = Some(RecordStatus {
                root, path: Some(path), view, actor: Some(self.actor.label()),
            });
        }
    }

    fn finish(self, app: &mut SolveApp, result: crate::control::WorkSaveResult) {
        if let Some(completion) = self.completion {
            completion.finish(app, result);
        } else {
            self.notice(app, result.status_and_key().1);
        }
    }

    fn notice(&self, app: &mut SolveApp, key: &'static str) {
        crate::tickets::record_design_notice(app, self.target.checkout.clone(),
            self.target.path.to_string_lossy().into_owned(), self.actor.account.clone(),
            crate::tickets::DesignNotice::SaveStatus(key));
    }
}

fn current_root(app: &SolveApp) -> Option<PathBuf> {
    app.session
        .path
        .as_deref()
        .and_then(|path| intcad_project::project::Project::locate(Path::new(path)))
}

fn same_checkout(a: &Path, b: &Path) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    { crate::tickets::WorkItemsRootKey::new(a) == crate::tickets::WorkItemsRootKey::new(b) }
    #[cfg(target_arch = "wasm32")]
    { a == b }
}

/// Start one record job, or queue it behind the running one.
fn start_record(app: &mut SolveApp, task: RecordTask) {
    if !crate::tickets::enabled(app) {
        return;
    }
    let status = RecordStatus {
        root: task.root(),
        path: task.path(),
        view: RecordStateView::Recording,
        actor: None,
    };
    #[cfg(target_arch = "wasm32")]
    report(app, status);
    #[cfg(not(target_arch = "wasm32"))]
    {
        // A new save or an explicit retry replaces an older identity retry.
        app.save_record.identity_retry = None;
        let checkout = crate::tickets::WorkItemsRootKey::new(&status.root);
        report_for_checkout(app, status, checkout.clone());
        if app.save_record.running.is_some() {
            app.save_record.queued = Some((task, checkout));
            return;
        }
        spawn_record(app, task, checkout, None);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn spawn_record(app: &mut SolveApp, task: RecordTask, captured: crate::tickets::WorkItemsRootKey, work: Option<WorkSave>) {
    use crate::control::WorkSaveResult;
    let (tx, rx) = std::sync::mpsc::channel();
    let generation = app.save_record.generation;
    let account = crate::tickets::work_items_account_epoch(app);
    let root = task.root();
    let path = task.path();
    let blocked = crate::tickets::work_items_checkout_owner_reason(app, &captured);
    let verified = blocked.is_none() && crate::tickets::work_items_verify_checkout(app, &captured);
    if !verified && let Some(work) = work {
        work.report(app, RecordStateView::NotRecorded {
            reason: blocked.unwrap_or_else(|| "the editing copy changed".into()),
            situation: intcad_project::work_items::Situation::NotRecorded, retryable: false, identity: false,
        });
        work.finish(app, WorkSaveResult::SavedNotRecorded);
        return;
    }
    if let Some(reason) = blocked {
        report_for_checkout(app, RecordStatus {
            root, path, view: RecordStateView::NotRecorded {
                reason,
                situation: intcad_project::work_items::Situation::Busy,
                retryable: true,
                identity: false,
            },
            actor: None,
        }, captured);
        return;
    }
    if !verified {
        report_for_checkout(app, RecordStatus {
            root, path, view: RecordStateView::NotRecorded {
                reason: "the project checkout could not be verified".into(),
                situation: intcad_project::work_items::Situation::Slow,
                retryable: true,
                identity: false,
            },
            actor: None,
        }, captured);
        return;
    }
    #[cfg(feature = "test-support")]
    let hooks = TEST_RECORD_HOOKS.take();
    let checkout = captured.clone();
    let spawn = || std::thread::Builder::new().name("work-item-record".into()).spawn(move || {
        #[cfg(feature = "test-support")]
        let after = hooks.map(|(before, after)| {
            before();
            after
        });
        let reply = RecordReply { root: task.root(), path: task.path(), outcome: run_record_task(&task, &checkout), task };
        #[cfg(feature = "test-support")]
        if let Some(after) = after { after(); }
        let _ = tx.send(reply);
    });
    #[cfg(feature = "test-support")]
    let spawned = if TEST_RECORD_SPAWN_FAILURE.take() {
        Err(std::io::Error::other("injected record spawn loss"))
    } else {
        spawn()
    };
    #[cfg(not(feature = "test-support"))]
    let spawned = spawn();
    match spawned {
        Ok(_) => {
            app.save_record.running = Some(RunningRecord { result: rx, root: captured, path, generation, account, work });
        }
        Err(error) => {
            crate::tickets::work_items_record_read_again(app);
            if let Some(work) = work {
                work.report(app, RecordStateView::NotRecorded {
                    reason: error.to_string(),
                    situation: intcad_project::work_items::Situation::NotRecorded, retryable: false, identity: false,
                });
                work.finish(app, WorkSaveResult::SavedNotRecorded);
                return;
            }
            report(
                app,
                RecordStatus {
                    root,
                    path,
                    view: RecordStateView::NotRecorded {
                        reason: format!("could not start the record job; nothing was recorded: {error}"),
                        situation: intcad_project::work_items::Situation::NotRecorded,
                        retryable: true,
                        identity: false,
                    },
                    actor: None,
                },
            );
        }
    }
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
type TestRecordHook = Box<dyn FnOnce() + Send>;

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
thread_local! {
    static TEST_RECORD_SPAWN_FAILURE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static TEST_RECORD_HOOKS: std::cell::Cell<Option<(TestRecordHook, TestRecordHook)>> =
        const { std::cell::Cell::new(None) };
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_fail_record_spawn() {
    TEST_RECORD_SPAWN_FAILURE.set(true);
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_record_worker_hooks(before: impl FnOnce() + Send + 'static, after: impl FnOnce() + Send + 'static) {
    TEST_RECORD_HOOKS.set(Some((Box::new(before), Box::new(after))));
}

/// Poll the record worker from the owner thread (`wait`: block until the running and queued
/// jobs finish).
pub fn tick_record(app: &mut SolveApp, wait: bool) {
    tick_record_until(app, wait, None);
}

/// Finish the final Save and give its record (and any earlier record) a bounded shutdown wait.
#[cfg(not(target_arch = "wasm32"))]
pub fn finish_on_exit(app: &mut SolveApp) {
    tick(app, true);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    tick_record_until(app, true, Some(deadline));
    if app.save_record.busy() {
        log::warn!("the saved design's local record was still running when the window closed");
    }
}

fn tick_record_until(app: &mut SolveApp, wait: bool, deadline: Option<std::time::Instant>) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (app, wait, deadline);
    }
    #[cfg(not(target_arch = "wasm32"))]
    loop {
        let reply = {
            let Some(run) = app.save_record.running.as_ref() else {
                // Nothing runs; start the latest queued job, if any.
                if let Some((task, checkout)) = app.save_record.queued.take() {
                    spawn_record(app, task, checkout, None);
                    if wait {
                        continue;
                    }
                }
                return;
            };
            if let Some(deadline) = deadline {
                match run.result.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())) {
                    Ok(reply) => Ok(reply),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(std::sync::mpsc::RecvError),
                }
            } else if wait {
                run.result.recv()
            } else {
                match run.result.try_recv() {
                    Ok(reply) => Ok(reply),
                    Err(std::sync::mpsc::TryRecvError::Empty) => return,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(std::sync::mpsc::RecvError),
                }
            }
        };
        let run = app.save_record.running.take().expect("polled a running record");
        if let Some(work) = run.work {
            complete_work_record(app, reply, work);
            continue;
        }
        if run.generation != app.save_record.generation {
            continue;
        }
        if crate::tickets::work_items_checkout_was_replaced(app, &run.root) {
            continue;
        }
        let reply = match reply {
          Ok(reply) => reply,
          Err(error) => {
            let RunningRecord { root, path, account, .. } = run;
            let write = crate::tickets::WriteReport::record(root.clone(), Err(error), account);
            report_for_checkout(
                app,
                RecordStatus {
                    root: root.as_path().to_owned(),
                    path,
                    view: RecordStateView::Unverified {
                        reason: "the record worker stopped".into(),
                    },
                    actor: None,
                },
                root,
            );
            crate::tickets::work_items_record_write_finished(app, write);
            continue;
          }
        };
        complete_record(app, reply, run.root, run.account);
        if !wait {
            return;
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn run_record_task(
    task: &RecordTask, checkout: &crate::tickets::WorkItemsRootKey,
) -> Result<intcad_project::work_items::RecordOutcome, intcad_project::work_items::PageError> {
    use intcad_project::work_items::{Git, RecordOutcome, record_current_changes, snapshot_saved};
    let outcome = match task {
        RecordTask::Snapshot { snapshot, owner, admission, turn } => {
            run_snapshot(snapshot, checkout, owner.as_ref(), admission.as_ref(), turn.as_ref())?
        }
        RecordTask::Resnapshot { root, path, writer } => {
            if !checkout.verifies_opened(root) {
                return Err(crate::tickets::work_items_checkout_changed_error());
            }
            // Capturing the snapshot itself writes the blob. A retry past this check can finish.
            if !writer.may_start() {
                return Err(record_writer_gone());
            }
            match snapshot_saved(path) {
                Ok(Some(snapshot)) if same_checkout(&snapshot.root, root) => run_snapshot(&snapshot, checkout, None, None, None)?,
                Ok(Some(_)) => RecordOutcome::Superseded,
                Ok(None) => RecordOutcome::NotRecorded {
                    published: false,
                    reason: "the saved design is not in a usable Work Items repository".into(),
                    situation: intcad_project::work_items::Situation::ProjectUnusable,
                    retryable: false,
                    identity: false,
                },
                Err(error) => capture_failure(&error),
            }
        }
        RecordTask::Current { root, writer } => match Git::open(root) {
            Ok(git) => {
                if !checkout.verifies_opened(git.root()) {
                    return Err(crate::tickets::work_items_checkout_changed_error());
                }
                let mut revoked = false;
                let outcome = record_current_changes(&git, || {
                    let current = checkout.verifies_opened(git.root());
                    revoked = writer.as_ref().is_none_or(|writer| !writer.may_start());
                    current && !revoked
                });
                if revoked {
                    return Err(record_writer_gone());
                }
                outcome
            }
            Err(error) => RecordOutcome::NotRecorded {
                published: false,
                reason: error.to_string(),
                situation: intcad_project::work_items::PageError::of_git(&error).situation(),
                retryable: true,
                identity: false,
            },
        },
    };
    Ok(outcome)
}

/// Record one saved snapshot. A retryable refusal takes one fresh snapshot, but only while the
/// same branch is still checked out; the fresh snapshot must hold the same bytes, or the newer
/// save records itself (`Superseded`). A changed checkout is never adopted on another branch.
#[cfg(not(target_arch = "wasm32"))]
fn run_snapshot(
    snapshot: &intcad_project::work_items::SavedSnapshot, checkout: &crate::tickets::WorkItemsRootKey,
    owner: Option<&(intcad_project::work_items::Actor, crate::account::RecordWriter)>,
    admission: Option<&(std::sync::Arc<std::sync::atomic::AtomicU64>, u64)>,
    turn: Option<&std::sync::Arc<std::sync::atomic::AtomicBool>>,
) -> Result<intcad_project::work_items::RecordOutcome, intcad_project::work_items::PageError> {
    use intcad_project::work_items::{Git, RecordOutcome, record_saved, snapshot_saved};
    let Ok(git) = Git::open(&snapshot.root) else {
        return Ok(RecordOutcome::NotRecorded {
            published: false,
            reason: "the saved design belongs to a checkout that is no longer readable".into(),
            situation: intcad_project::work_items::Situation::ProjectUnusable,
            retryable: false,
            identity: false,
        });
    };
    if !checkout.verifies_opened(git.root()) {
        return Err(crate::tickets::work_items_checkout_changed_error());
    }
    let message = format!("Save {}", snapshot.path);
    let outcome = if let Some((actor, writer)) = owner {
        // An admitted capture records its exact bytes once. A new snapshot would require
        // a new admission; neither an account change, a page close/reopen nor a moving tip can
        // transfer this one.
        let admitted = || {
            writer.may_start()
                && !crate::control::chat_turn_cancelled(turn.map(std::convert::AsRef::as_ref))
                && admission.is_some_and(|(live, id)| {
                    *id != 0 && live.load(std::sync::atomic::Ordering::Acquire) == *id
                })
        };
        if !admitted() {
            return Err(record_writer_gone());
        }
        return Ok(intcad_project::work_items::action::record_saved_as_checked(
            &git, snapshot, &message, actor, admitted,
        ));
    } else {
        record_saved(&git, snapshot, &message)
    };
    let RecordOutcome::NotRecorded { retryable: true, .. } = outcome else { return Ok(outcome) };
    let same_branch = git.branch().ok()
        .is_some_and(|branch| format!("refs/heads/{branch}") == snapshot.branch_ref);
    if !same_branch {
        return Ok(outcome);
    }
    let path = snapshot.root.join(&snapshot.path);
    Ok(match snapshot_saved(&path) {
        // The branch can change between the check above and this fresh snapshot. A snapshot on
        // another branch is not the one the save was taken on: never record it there.
        Ok(Some(fresh)) if fresh.blob == snapshot.blob && fresh.branch_ref == snapshot.branch_ref => {
            if !checkout.verifies_opened(&fresh.root) {
                return Err(crate::tickets::work_items_checkout_changed_error());
            }
            record_saved(&git, &fresh, &message)
        }
        Ok(Some(_)) => RecordOutcome::Superseded,
        Ok(None) => outcome,
        Err(error) => capture_failure(&error),
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn complete_record(app: &mut SolveApp, reply: RecordReply, root: crate::tickets::WorkItemsRootKey, account: crate::tickets::AccountEpoch) {
    let outcome = match reply.outcome {
        Ok(outcome) => outcome,
        Err(error) => {
            report_for_checkout(app, RecordStatus {
                root: reply.root, path: reply.path,
                view: RecordStateView::Refused(error),
                actor: None,
            }, root);
            return;
        }
    };
    let view = record_outcome_view(&outcome);
    if matches!(view, RecordStateView::NotRecorded { identity: true, .. }) {
        app.save_record.identity_retry = Some(reply.task.clone());
    }
    let write = crate::tickets::WriteReport::record(root.clone(), Ok(&outcome), account);
    let status = RecordStatus {
        root: reply.root.clone(), path: reply.path, view,
        actor: crate::tickets::self_account(&app.tickets).map(str::to_owned),
    };
    report_for_checkout(app, status, root);
    crate::tickets::work_items_record_write_finished(app, write);
    if let Some((task, checkout)) = app.save_record.queued.take() {
        spawn_record(app, task, checkout, None);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn complete_work_record(app: &mut SolveApp, reply: Result<RecordReply, std::sync::mpsc::RecvError>, work: WorkSave) {
    use crate::control::WorkSaveResult;
    use intcad_project::work_items::RecordOutcome;
    let root = work.target.checkout.clone();
    let (view, result, write) = match reply {
        Ok(RecordReply { outcome: Ok(outcome), .. }) => {
            let mut view = record_outcome_view(&outcome);
            if let RecordStateView::NotRecorded { retryable, identity, .. } = &mut view {
                *retryable = false;
                *identity = false;
            }
            let result = match &outcome {
                RecordOutcome::Recorded { warning: Some(_), .. } => WorkSaveResult::RecordedNeedsRecovery,
                RecordOutcome::Recorded { .. } if crate::documents::open_sessions(app).iter()
                    .any(|session| session.uid == work.session_uid && !session.is_dirty()) => WorkSaveResult::Recorded,
                RecordOutcome::Recorded { .. } => WorkSaveResult::EarlierVersionRecorded,
                RecordOutcome::NoChange => WorkSaveResult::Unchanged,
                _ if matches!(view, RecordStateView::Unverified { .. }) => WorkSaveResult::RecordUnverified,
                _ => WorkSaveResult::SavedNotRecorded,
            };
            let write = crate::tickets::WriteReport::record(root, Ok(&outcome), work.account);
            (view, result, Some(write))
        }
        Ok(RecordReply { outcome: Err(error), .. }) => (RecordStateView::Refused(error), WorkSaveResult::SavedNotRecorded, None),
        Err(error) => {
            let view = RecordStateView::Unverified { reason: "the record worker stopped".into() };
            let write = crate::tickets::WriteReport::record(root, Err(error), work.account);
            (view, WorkSaveResult::RecordUnverified, Some(write))
        }
    };
    if !crate::tickets::work_items_checkout_was_replaced(app, &work.target.checkout) {
        work.report(app, view);
        if let Some(write) = write {
            crate::tickets::work_items_record_write_finished(app, write);
        }
        work.finish(app, result);
    } else {
        work.finish(app, WorkSaveResult::RecordUnverified);
    }
}

fn capture_failure(error: &intcad_project::work_items::ActionError) -> intcad_project::work_items::RecordOutcome {
    use intcad_project::work_items::{ActionError, GitError, PageError, RecordOutcome, Situation};
    let (situation, retryable) = match error {
        ActionError::Git(GitError::UnfinishedChanges(_) | GitError::InterruptedAction(_) |
            GitError::CheckoutRead(_) | GitError::ReadLimited) => (PageError::of_action_read(error).situation(), false),
        _ => (PageError::of_record(error).situation(), true),
    };
    RecordOutcome::NotRecorded {
        reason: error.to_string(), situation, retryable, published: false,
        identity: situation == Situation::Identity,
    }
}

fn record_outcome_view(outcome: &intcad_project::work_items::RecordOutcome) -> RecordStateView {
    match outcome {
        intcad_project::work_items::RecordOutcome::Recorded { commit, warning, .. } => {
            RecordStateView::Recorded { commit: commit.clone(), warning: warning.clone() }
        }
        intcad_project::work_items::RecordOutcome::NoChange => RecordStateView::NoChange,
        intcad_project::work_items::RecordOutcome::Superseded => RecordStateView::Superseded,
        intcad_project::work_items::RecordOutcome::NotRecorded { reason, situation, retryable, identity, published } => {
            failed_record(reason, *situation, *retryable, *identity, *published)
        }
    }
}

fn failed_record(reason: &str, situation: intcad_project::work_items::Situation, retryable: bool, identity: bool, published: bool) -> RecordStateView {
    use intcad_project::work_items::Situation;
    if published || matches!(situation, Situation::Incomplete | Situation::Interrupted) {
        RecordStateView::Unverified { reason: reason.into() }
    } else {
        RecordStateView::NotRecorded { reason: reason.into(), situation, retryable, identity }
    }
}

/// Show the last outcome beside the save's own status, and in the Work Items page.
fn report(app: &mut SolveApp, status: RecordStatus) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let checkout = crate::tickets::WorkItemsRootKey::new(&status.root);
        report_for_checkout(app, status, checkout);
    }
    #[cfg(target_arch = "wasm32")]
    show_record_status(app, status);
}

#[cfg(not(target_arch = "wasm32"))]
fn report_for_checkout(app: &mut SolveApp, status: RecordStatus, checkout: crate::tickets::WorkItemsRootKey) {
    app.save_record.last_checkout = Some(checkout);
    show_record_status(app, status);
}

/// Replace a stale record warning only with facts checked during this checkout's recovery.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn settle_recovered_record(
    app: &mut SolveApp, checkout: &crate::tickets::WorkItemsRootKey,
    git: &intcad_project::work_items::Git, outcomes: &[intcad_project::work_items::Recovery],
) {
    use intcad_project::work_items::{GitError, Recovery, Situation};
    if app.save_record.last_checkout.as_ref() != Some(checkout) {
        return;
    }
    let Some(status) = app.save_record.last.as_ref() else { return };
    if !matches!(status.view, RecordStateView::Unverified { .. }) {
        return;
    }
    let path = status.path.as_deref().and_then(|path| {
        intcad_project::path::relative_within(Path::new(path), git.root())
            .and_then(|relative| relative.to_str().map(str::to_owned))
    });
    #[cfg(windows)]
    let path = path.map(|path| path.replace('\\', "/"));
    if status.path.is_some() && path.is_none() {
        return;
    }
    let not_recorded = |reason: &str| RecordStateView::NotRecorded {
        reason: reason.into(), situation: Situation::NotRecorded, retryable: path.is_some(), identity: false,
    };
    let view = if let Some(path) = path.as_deref() {
        if outcomes.iter().any(|outcome| matches!(outcome,
            Recovery::SavedNotRecorded { paths, .. } if paths.iter().any(|saved| saved == path)
        )) {
            not_recorded("recovery confirmed the saved changes were not recorded")
        } else {
            match intcad_project::work_items::action::saved_design_version(git, path) {
                Ok(Some(commit)) => RecordStateView::Recorded { commit, warning: None },
                Ok(None) => not_recorded("the saved design differs from the current version"),
                Err(error) => RecordStateView::Unverified { reason: error.to_string() },
            }
        }
    } else {
        let mut adoptions = outcomes.iter().filter_map(|outcome| match outcome {
            Recovery::AdoptionRecorded { commit, .. } => Some(RecordStateView::Recorded { commit: commit.clone(), warning: None }),
            Recovery::SavedNotRecorded { .. } => Some(not_recorded("recovery confirmed the saved changes were not recorded")),
            _ => None,
        });
        if let (Some(verified), None) = (adoptions.next(), adoptions.next()) {
            verified
        } else {
            // With no single verified adoption, status can only say what is still unrecorded.
            let checked = (|| {
                let head = git.resolve("HEAD")?;
                let entries = git.status()?;
                if git.resolve("HEAD")? != head {
                    return Err(GitError::CheckoutRead("the current version changed while checking the saved changes".into()));
                }
                Ok(entries.iter().any(|entry| entry.code != "??"))
            })();
            match checked {
                Ok(false) => RecordStateView::CheckSettled,
                Ok(true) => not_recorded("tracked changes remain outside the current version"),
                Err(error) => RecordStateView::Unverified { reason: error.to_string() },
            }
        }
    };
    let status = RecordStatus { view, ..status.clone() };
    if crate::tickets::work_items_readable_checkout(app) == Some(checkout) {
        report_for_checkout(app, status, checkout.clone());
    } else {
        app.save_record.last = Some(status);
    }
}

fn show_record_status(app: &mut SolveApp, status: RecordStatus) {
    let _language = crate::i18n::scope(&app.preferences.language);
    let notice = record_notice(app, &status);
    let view = status.view.clone();
    app.save_record.last = Some(status);
    if let Some(notice) = notice {
        let needs_checking = notice.action() == intcad_project::work_items::Action::Recover;
        let summary = notice.refusal().and_then(crate::tickets::page_error_summary)
            .unwrap_or_else(|| notice.localized(crate::i18n::language() == "zh").0);
        app.set_status(summary, needs_checking);
        return;
    }
    match view {
        RecordStateView::Recording => {}
        RecordStateView::Recorded { .. } => {
            app.set_status(crate::i18n::tr("ui.work_items_record_recorded_plain").to_string(), false);
        }
        RecordStateView::NoChange => {
            app.set_status(crate::i18n::tr("ui.work_items_record_no_change").to_string(), false);
        }
        RecordStateView::CheckSettled => {
            app.set_status(crate::i18n::tr("ui.work_items_record_check_settled").to_string(), false);
        }
        RecordStateView::Superseded => {
            app.set_status(crate::i18n::tr("ui.work_items_record_superseded").to_string(), false);
        }
        RecordStateView::NotRecorded { .. } | RecordStateView::Unverified { .. }
        | RecordStateView::SaveFailed(_) | RecordStateView::Refused(_) => unreachable!("handled by the record notice"),
    }
}

fn same_saved_design(app: &SolveApp, status: &RecordStatus) -> bool {
    let (Some(path), Some(open)) = (status.path.as_deref(), app.session.path.as_deref()) else { return false };
    let absolute = status.root.join(path);
    absolute.as_os_str() == open || crate::documents::same_path(&absolute.to_string_lossy(), open)
}

#[cfg(not(target_arch = "wasm32"))]
fn unverified_save(details: impl Into<String>) -> intcad_project::work_items::PageError {
    use intcad_project::work_items::{PageError, RefusalReason};
    PageError::refused(RefusalReason::SaveUnverified, details)
}

fn record_notice(app: &SolveApp, status: &RecordStatus) -> Option<intcad_project::work_items::PageError> {
    use intcad_project::work_items::{Action, PageError, RefusalReason};
    Some(match &status.view {
        RecordStateView::SaveFailed(error) => error.clone(),
        RecordStateView::Unverified { reason } => PageError::unverified_record(reason),
        RecordStateView::Refused(error) => error.clone(),
        RecordStateView::Recorded { commit, warning: Some(warning) } =>
            PageError::incomplete_record_files(format!("{commit}\n{warning}")),
        RecordStateView::NotRecorded { reason, situation, retryable, identity } => {
            let notice = PageError::of_record_status_for(status.path.is_some(), *situation, *retryable, *identity, reason);
            if notice.action() == Action::Retry && !same_saved_design(app, status) {
                PageError::refused(RefusalReason::RecordOpenDesign, reason)
            } else {
                notice
            }
        }
        _ => return None,
    })
}

/// Retry only the saved design whose own record failed. A page click is accepted only while
/// the last record status is still the retryable failure of this open design in this checkout:
/// a stale status, another design, a changed checkout or a nonretryable refusal is rejected and
/// never starts a record of whatever happens to be open. Only a signed-in native host may ask.
pub fn retry_record(app: &mut SolveApp) -> Result<(), intcad_project::work_items::PageError> {
    use intcad_project::work_items::{PageError, RefusalReason, Situation};
    if !panel_write_allowed(app) {
        return Err(record_writer_gone());
    }
    #[cfg(not(target_arch = "wasm32"))]
    if bound_save_active(app) {
        return Err(PageError::refused(RefusalReason::WaitForSave, "wait for the admitted save to finish"));
    }
    let root = current_root(app).ok_or_else(|| PageError::refused(
        RefusalReason::ProjectUnavailable,
        "the open design is not in a project",
    ))?;
    let Some(open) = app.session.path.clone() else {
        return Err(PageError::refused(RefusalReason::ItemUnavailable, "the open design has no file to record"));
    };
    let Some(status) = app.save_record.last.as_ref() else {
        return Err(PageError::refused(RefusalReason::NothingToRecord, "there is no failed save to retry"));
    };
    if !same_checkout(&status.root, &root) {
        return Err(PageError::refused(RefusalReason::CheckoutChanged, "the failed save belongs to another project"));
    }
    if !same_saved_design(app, status) {
        return Err(PageError::refused(RefusalReason::CheckoutChanged, "the failed save belongs to another open design"));
    }
    match &status.view {
        RecordStateView::NotRecorded { identity: true, .. } => {
            return Err(PageError::new(Situation::Identity, "the failed save needs Git name and email; use Set Git name and email"));
        }
        RecordStateView::NotRecorded { .. }
            if record_notice(app, status).is_some_and(|notice| notice.action() == intcad_project::work_items::Action::Retry) => {}
        RecordStateView::Unverified { .. } => return Err(PageError::incomplete("check the unverified record before trying again")),
        RecordStateView::SaveFailed(error) => return Err(error.clone()),
        RecordStateView::Refused(error) => return Err(error.clone()),
        RecordStateView::NotRecorded { .. } => {
            return Err(PageError::refused(RefusalReason::Unspecified, "the failed save cannot be retried; use Recover or Record now"));
        }
        RecordStateView::Recording => {
            return Err(PageError::refused(RefusalReason::WaitForSave, "a record is already running"));
        }
        RecordStateView::CheckSettled => {
            return Err(PageError::refused(RefusalReason::NothingToRecord, "the check found no saved changes to record"));
        }
        RecordStateView::Recorded { .. } | RecordStateView::NoChange | RecordStateView::Superseded => {
            return Err(PageError::refused(RefusalReason::AlreadyDone, "the saved design has already been recorded"));
        }
    }
    let writer = app.account.record_writer().ok_or_else(record_writer_gone)?;
    start_record(app, RecordTask::Resnapshot { root, path: PathBuf::from(open), writer });
    Ok(())
}

/// Record the tracked saved changes the banner lists. The worker re-reads the list right before
/// recording, so no path comes from the page or from an older refresh.
pub fn record_now(app: &mut SolveApp) -> Result<(), String> {
    if !panel_write_allowed(app) {
        return Err("sign in to record saved Work Items changes".into());
    }
    #[cfg(not(target_arch = "wasm32"))]
    if bound_save_active(app) {
        return Err(crate::i18n::format("ui.window_work_save_recording", &[]));
    }
    let root = crate::tickets::root(app).or_else(|| current_root(app)).ok_or("the open design is not in a project")?;
    let writer = app.account.record_writer().ok_or_else(|| record_writer_gone().details().to_string())?;
    start_record(app, RecordTask::Current { root, writer: Some(writer) });
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn bound_save_active(app: &SolveApp) -> bool {
    app.saving.as_ref().is_some_and(|save| save.work.is_some())
        || app.save_record.running.as_ref().is_some_and(|record| record.work.is_some())
}

fn record_writer_gone() -> intcad_project::work_items::PageError {
    use intcad_project::work_items::{PageError, RefusalReason};
    PageError::refused(RefusalReason::SignIn, "sign in to record saved Work Items changes")
}

/// Run the task that failed only for a missing identity, after the form wrote it locally.
pub fn after_identity(app: &mut SolveApp) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if !crate::tickets::enabled(app) {
            app.save_record.identity_retry = None;
            return;
        }
        if let Some(task) = app.save_record.identity_retry.take() {
            start_record(app, task);
        }
    }
}

/// An explicit sign-out or account switch revokes the page's record state: the status, the
/// queued job and any identity retry belong to the previous account. A worker already running
/// still finishes, but its reply is discarded by the generation check.
pub fn clear_record_state(app: &mut SolveApp) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        app.save_record.generation = app.save_record.generation.wrapping_add(1);
        app.save_record.queued = None;
        app.save_record.identity_retry = None;
    }
    app.save_record.last = None;
}

/// The account half of the Work Items write rule: the native account port is installed and the
/// host carries a non-empty signed-in account. The Assistant's ticket, goal and Work Items writes
/// follow it too (`execution_guard`). The embedded page never supplies an identity.
pub fn signed_in_writer(app: &mut SolveApp) -> bool {
    if app.account.record_writer_account().is_none() {
        return false;
    }
    crate::tickets::pass_host(app);
    app.tickets.host.account.as_ref().is_some_and(|person| !person.account.trim().is_empty())
}

/// The rule every new Work Items write follows: [`signed_in_writer`], with part tickets enabled
/// (`workItemsCanComment`).
pub fn panel_write_allowed(app: &mut SolveApp) -> bool {
    signed_in_writer(app) && app.tickets.host.enabled && crate::tickets::enabled(app)
}

/// The same rule read from `&SolveApp`, without refreshing the host, for page state. It fails
/// closed during an account transition exactly as [`signed_in_writer`] does.
pub(crate) fn panel_write_available(app: &SolveApp) -> bool {
    let account = app.account.view();
    crate::tickets::enabled(app) && app.account.is_installed() && !app.account.record_writer_revoked()
        && account.signed_in
        && account.account_label.as_deref().is_some_and(|label| !label.trim().is_empty())
}

/// The last record state for the Work Items page, when it belongs to the open checkout and the
/// open design. A status from a save of another design in the same project is not shown.
pub fn record_page(app: &SolveApp) -> Option<serde_json::Value> {
    let status = app.save_record.last.as_ref()?;
    #[cfg(not(target_arch = "wasm32"))]
    {
        let checkout = crate::tickets::work_items_readable_checkout(app)?;
        if app.save_record.last_checkout.as_ref() != Some(checkout) {
            return None;
        }
    }
    let notice = record_notice(app, status);
    if status.path.is_some() && !same_saved_design(app, status)
        && (matches!(status.view, RecordStateView::SaveFailed(_)) || !notice.as_ref().is_some_and(|error| {
            matches!(error.action(), intcad_project::work_items::Action::Recover | intcad_project::work_items::Action::Refresh)
                || error.refusal() == Some(intcad_project::work_items::RefusalReason::RecordOpenDesign)
        }))
    {
        return None;
    }
    let short = |commit: &str| commit.chars().take(7).collect::<String>();
    let mut page = match &status.view {
        RecordStateView::Recording => serde_json::json!({ "status": "recording", "path": status.path }),
        RecordStateView::Recorded { commit, warning } => serde_json::json!({
            "status": if warning.is_some() { "recordedIncomplete" } else { "recorded" },
            "path": status.path, "commit": commit, "shortCommit": short(commit),
            "warning": notice.as_ref().map(|error| localized_record_error(app, error)),
        }),
        RecordStateView::NoChange => serde_json::json!({ "status": "noChange", "path": status.path }),
        RecordStateView::CheckSettled => serde_json::json!({ "status": "checkSettled", "path": status.path }),
        RecordStateView::Superseded => serde_json::json!({ "status": "superseded", "path": status.path }),
        RecordStateView::NotRecorded { .. } | RecordStateView::Refused(_) => {
            let retryable = notice.as_ref().is_some_and(|notice| notice.action() == intcad_project::work_items::Action::Retry);
            let identity = notice.as_ref().is_some_and(|notice| notice.action() == intcad_project::work_items::Action::Identity);
            serde_json::json!({
                "status": "notRecorded", "path": status.path,
                "reason": notice.as_ref().map(|error| localized_record_error(app, error)),
                "retryable": retryable, "identity": identity,
            })
        },
        RecordStateView::SaveFailed(_) | RecordStateView::Unverified { .. } => serde_json::json!({
            "status": "unverified", "path": status.path,
            "reason": notice.as_ref().map(|error| localized_record_error(app, error)),
        }),
    };
    if let Some(actor) = &status.actor {
        page["actor"] = actor.clone().into();
    }
    let locale = crate::i18n::Locale::for_language(&app.preferences.language);
    if let RecordStateView::SaveFailed(error) = &status.view {
        page["fileOutcome"] = if error.refusal() == Some(intcad_project::work_items::RefusalReason::SaveUnverified) { "unverified" } else { "notSaved" }.into();
        page["versionOutcome"] = "notAttempted".into();
        page["versionSummary"] = locale.text("ui.work_items_record_version_missing").into();
    } else if status.path.is_some() {
        page["fileOutcome"] = "saved".into();
        page["fileSummary"] = locale.text("ui.work_items_record_file_saved").into();
        let version = match &status.view {
            RecordStateView::Recorded { .. } => Some("ui.work_items_record_recorded_plain"),
            RecordStateView::NotRecorded { .. } | RecordStateView::Refused(_) => Some("ui.work_items_record_version_missing"),
            RecordStateView::Unverified { .. } => Some("ui.work_items_record_version_unverified"),
            _ => None,
        };
        if let Some(version) = version {
            page["versionSummary"] = locale.text(version).into();
        }
        if notice.as_ref().and_then(|error| error.refusal()) == Some(intcad_project::work_items::RefusalReason::SavedNotRecorded) {
            page["reason"]["summary"] = "".into();
        }
    }
    Some(page)
}

fn localized_record_error(app: &SolveApp, error: &intcad_project::work_items::PageError) -> serde_json::Value {
    let _language = crate::i18n::scope(&app.preferences.language);
    let (summary, next) = error.localized(crate::i18n::language() == "zh");
    let summary = error.refusal().and_then(crate::tickets::page_error_summary).unwrap_or(summary);
    let mut value = serde_json::to_value(error).expect("serializable record notice");
    value["summary"] = summary.into();
    value["next"] = next.into();
    value
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn recording_checkout(app: &SolveApp) -> Option<&crate::tickets::WorkItemsRootKey> {
    app.save_record.running.as_ref().map(|run| &run.root)
        .or_else(|| app.save_record.queued.as_ref().map(|(_, checkout)| checkout))
}

/// The last status, for host tests and diagnostics.
pub fn record_status(app: &SolveApp) -> Option<&RecordStatus> {
    app.save_record.last.as_ref()
}

/// Replace the last record status, for host tests of the page's control choices.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_set_record_status(app: &mut SolveApp, root: PathBuf, path: Option<String>, view: RecordStateView) {
    report(app, RecordStatus { root, path, view, actor: None });
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_complete_record_outcome(
    app: &mut SolveApp, root: PathBuf, path: Option<String>, outcome: intcad_project::work_items::RecordOutcome,
) {
    let checkout = crate::tickets::WorkItemsRootKey::new(&root);
    let account = crate::tickets::work_items_account_epoch(app);
    complete_record(app, RecordReply {
        task: RecordTask::Current { root: root.clone(), writer: None }, root, path, outcome: Ok(outcome),
    }, checkout, account);
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_complete_changed_record(app: &mut SolveApp, root: PathBuf, path: Option<String>) {
    let checkout = crate::tickets::WorkItemsRootKey::new(&root);
    let account = crate::tickets::work_items_account_epoch(app);
    complete_record(app, RecordReply {
        task: RecordTask::Current { root: root.clone(), writer: None }, root, path,
        outcome: Err(crate::tickets::work_items_checkout_changed_error()),
    }, checkout, account);
}

/// Whether a record job is running or queued, for host tests and diagnostics.
pub fn record_busy(app: &SolveApp) -> bool {
    app.save_record.busy()
}

#[cfg(test)]
mod tests {
    #[cfg(not(target_arch = "wasm32"))]
    use std::path::{Path, PathBuf};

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
        h.app.saving = Some(super::Saving { command: "file.save", session_uid: h.app.session.uid, path: h.app.session.path.clone(), root: crate::tickets::root(&mut h.app), done: save_done });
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
        h.app.saving = Some(super::Saving { command: "file.save_as", session_uid: h.app.session.uid, path: h.app.session.path.clone(), root: crate::tickets::root(&mut h.app), done });
        let (tx, rx) = std::sync::mpsc::channel();
        h.app.control_rx = Some(rx);
        let (req, reply) =
            crate::control::ControlRequest::trusted_gui("engine.script", json!([{"command": "solid.sphere", "params": {"diameter": 4}}]));
        tx.send(req).unwrap();
        h.app.drain_control(&h.ctx);
        assert!(reply.try_recv().is_err(), "held while the save is written");
        assert_eq!(h.app.session.doc.features.len(), 1);
        finish.send((copy, Ok(json!({})), None)).unwrap();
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
        h.app.saving = Some(super::Saving { command: "file.save_as", session_uid: h.app.session.uid, path: h.app.session.path.clone(), root: crate::tickets::root(&mut h.app), done });
        // A change that reaches the session past the window's guards.
        h.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
        finish.send((copy, Ok(json!({})), None)).unwrap();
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

    fn reply(outcome: intcad_project::work_items::RecordOutcome) -> super::RecordReply {
        let root = std::env::temp_dir();
        super::RecordReply {
            task: super::RecordTask::Current { root: root.clone(), writer: None }, root,
            path: Some("Box.sc".into()), outcome: Ok(outcome),
        }
    }

    #[test]
    fn a_recorded_warning_is_kept_on_the_page_and_in_the_status() {
        let mut h = crate::scenario::Harness::new();
        super::complete_record(&mut h.app, reply(intcad_project::work_items::RecordOutcome::Recorded {
            commit: "abcdef1234567".into(), tree: "tree".into(), paths: vec!["Box.sc".into()],
            warning: Some("the commit landed but its journal could not be removed; run recover before recording again".into()),
        }), crate::tickets::WorkItemsRootKey::new(&std::env::temp_dir()), crate::tickets::AccountEpoch::default());
        match &h.app.save_record.last.as_ref().expect("the last outcome").view {
            super::RecordStateView::Recorded { commit, warning } => {
                assert_eq!(commit, "abcdef1234567");
                assert!(warning.as_deref().is_some_and(|warning| warning.contains("recover")), "{warning:?}");
            }
            other => panic!("expected a recorded warning, got {other:?}"),
        }
        let (text, _, error) = h.app.status.as_ref().expect("a status line");
        assert!(text.contains("Recorded locally") && text.contains("journal"), "{text}");
        assert!(*error, "a blocked record is not a quiet success");
    }

    #[test]
    fn a_not_recorded_identity_flag_comes_from_the_outcome_and_arms_the_retry() {
        let mut h = crate::scenario::Harness::new();
        super::complete_record(&mut h.app, reply(intcad_project::work_items::RecordOutcome::NotRecorded {
            published: false,
            reason: "Git has no author identity: configure user.name and user.email".into(),
            situation: intcad_project::work_items::Situation::Identity,
            retryable: false,
            identity: true,
        }), crate::tickets::WorkItemsRootKey::new(&std::env::temp_dir()), crate::tickets::AccountEpoch::default());
        match &h.app.save_record.last.as_ref().expect("the last outcome").view {
            super::RecordStateView::NotRecorded { retryable, identity, .. } => {
                assert!(!retryable);
                assert!(*identity, "the typed outcome flag, not the message, marks identity");
            }
            other => panic!("expected a refused record, got {other:?}"),
        }
        assert!(h.app.save_record.identity_retry.is_some(), "the identity form retries this task");
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn git_text(root: &Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git").current_dir(root).args(args).output().unwrap();
        assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn git_objects(root: &Path) -> std::collections::BTreeSet<String> {
        git_text(root, &["cat-file", "--batch-all-objects", "--batch-check=%(objectname) %(objecttype)"])
            .lines().map(str::to_owned).collect()
    }

    /// A real Work Items project baseline holding the current box design and local Git identity.
    #[cfg(not(target_arch = "wasm32"))]
    fn work_items_fixture(h: &mut crate::scenario::Harness, label: &str) -> (PathBuf, PathBuf) {
        let root = h.dir.join(label);
        std::fs::create_dir_all(&root).unwrap();
        let design = root.join("Box.sc");
        std::fs::write(&design, solidcraft_engine::io::write_design(&h.app.session.doc)).unwrap();
        intcad_project::project::attach(&design).unwrap();
        git_text(&root, &["init", "-qb", "main"]);
        git_text(&root, &["config", "user.name", "Save Job Test"]);
        git_text(&root, &["config", "user.email", "save-job@example.invalid"]);
        git_text(&root, &["config", "gc.auto", "0"]);
        git_text(&root, &["config", "maintenance.auto", "false"]);
        git_text(&root, &["add", "-A"]);
        git_text(&root, &["commit", "-qm", "baseline"]);
        h.app.session.path = Some(design.to_string_lossy().into_owned());
        h.app.session.mark_saved();
        (root, design)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn assert_no_work_items_activity(h: &mut crate::scenario::Harness, root: &Path, head: &str, objects: &std::collections::BTreeSet<String>) {
        super::tick_record(&mut h.app, true);
        assert!(super::record_status(&h.app).is_none(), "no record status is shown: {:?}", super::record_status(&h.app));
        assert!(!super::record_busy(&h.app), "no record job runs or waits");
        assert!(h.app.save_record.identity_retry.is_none(), "no identity retry is armed");
        assert_eq!(git_text(root, &["rev-parse", "HEAD"]), head, "HEAD did not move");
        assert_eq!(&git_objects(root), objects, "no Work Items Git object was written");
    }

    /// A normal save while Tickets are disabled writes the design and its failure reports, but
    /// creates no Work Items snapshot, commit, identity retry or record status.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn disabled_manual_save_and_save_as_do_not_touch_work_items() {
        let mut h = crate::scenario::Harness::new();
        h.app.home.open = false;
        h.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        let (root, design) = work_items_fixture(&mut h, "disabled-saves");
        // The formal release default: the stored Tickets preference may be on, but the release
        // switch is off, so Tickets and Work Items recording are disabled.
        assert!(h.app.preferences.part_tickets && !h.app.preferences.unreleased_features);
        assert!(!crate::tickets::enabled(&h.app), "the fixture disables Tickets");
        assert!(!super::records_after_save(&h.app), "worker and synchronous saves both skip recording");
        h.app.run("solid.sphere", json!({"diameter": 4})).unwrap();

        let head = git_text(&root, &["rev-parse", "HEAD"]);
        let objects = git_objects(&root);
        let before = std::fs::read(&design).unwrap();
        assert!(super::start(&mut h.app, "file.save", json!({})), "manual save runs on the worker");
        super::tick(&mut h.app, true);
        assert!(h.app.saving.is_none() && !h.app.session.is_dirty());
        assert_ne!(std::fs::read(&design).unwrap(), before, "the design itself is saved");
        assert_no_work_items_activity(&mut h, &root, &head, &objects);

        // Save As inside the same project also captures nothing.
        let copy = root.join("Copy.sc");
        h.app.run("solid.cylinder", json!({"diameter": 3, "height": 8})).unwrap();
        assert!(super::start(&mut h.app, "file.save_as", json!({"path": copy.to_string_lossy()})), "Save As runs on the worker");
        super::tick(&mut h.app, true);
        assert_eq!(h.app.session.path.as_deref(), copy.to_str());
        assert!(copy.is_file(), "Save As writes its file");
        assert_no_work_items_activity(&mut h, &root, &head, &objects);
        assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), "1", "only the baseline commit exists");
    }

    /// A save that cannot write still reports the file failure when Tickets are disabled, and
    /// must not convert it into a Work Items record status or identity prompt.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn disabled_save_failure_keeps_the_file_error_and_shows_no_record_status() {
        let mut h = crate::scenario::Harness::new();
        h.app.home.open = false;
        h.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        let (root, _design) = work_items_fixture(&mut h, "disabled-failure");
        assert!(!crate::tickets::enabled(&h.app), "release defaults disable Tickets");
        h.app.run("solid.sphere", json!({"diameter": 4})).unwrap();
        let head = git_text(&root, &["rev-parse", "HEAD"]);
        let objects = git_objects(&root);

        let bad = root.join("missing").join("x.solidcraft");
        assert!(super::start(&mut h.app, "file.save_as", json!({"path": bad.to_string_lossy()})));
        super::tick(&mut h.app, true);
        assert!(h.app.session.is_dirty(), "the failed save leaves the change unsaved");
        let (text, _, error) = h.app.status.as_ref().expect("a file write failure status");
        assert!(error && !text.trim().is_empty(), "the write failure is shown: {text:?}");
        assert_no_work_items_activity(&mut h, &root, &head, &objects);
        assert!(!bad.exists());
    }

    /// Disabling Tickets keeps the protected-destination refusal for Work Items metadata.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn disabled_tickets_still_refuse_protected_project_destinations() {
        let mut h = crate::scenario::Harness::new();
        h.app.home.open = false;
        h.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        let (root, _design) = work_items_fixture(&mut h, "disabled-protection");
        assert!(!crate::tickets::enabled(&h.app), "release defaults disable Tickets");
        h.app.run("solid.sphere", json!({"diameter": 4})).unwrap();

        for protected in [root.join(".git").join("hooks").join("x.sc"), root.join(".intcad").join("x.sc")] {
            let params = json!({"path": protected.to_string_lossy()});
            assert_eq!(
                super::destination_refusal(&h.app.session, "file.save_as", &params),
                Some("ui.work_items_save_project_records"),
                "protected destination {}",
                protected.display(),
            );
            assert!(!super::start(&mut h.app, "file.save_as", params), "the save is refused");
            assert!(!protected.exists(), "nothing is written to {}", protected.display());
        }
        assert!(h.app.status.as_ref().is_some_and(|(_, _, error)| *error));
        assert!(h.app.session.is_dirty());
        assert!(super::record_status(&h.app).is_none());
    }

    /// A stale identity retry or snapshot callback must not start anything while disabled.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn disabled_tickets_cancel_identity_retries_and_ignore_saved_snapshots() {
        let mut h = crate::scenario::Harness::new();
        h.app.home.open = false;
        h.app.preferences.unreleased_features = true;
        h.app.preferences.part_tickets = false;
        assert!(!crate::tickets::enabled(&h.app), "the layout switch still turns Tickets off");
        h.app.save_record.identity_retry = Some(super::RecordTask::Current {
            root: h.dir.clone(), writer: None,
        });
        super::after_identity(&mut h.app);
        assert!(h.app.save_record.identity_retry.is_none(), "disabled Tickets clear a pending identity retry");
        assert!(!super::record_busy(&h.app));

        let capture = Some(Err(intcad_project::work_items::ActionError::UnsafeFile("a snapshot that must be ignored".into())));
        super::after_save(&mut h.app, capture);
        assert!(super::record_status(&h.app).is_none(), "no snapshot or record notice is shown");
        assert!(!super::record_busy(&h.app));
        assert!(h.app.save_record.identity_retry.is_none());
    }

    /// The internal enabled Tickets path still records a manual save once.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn enabled_manual_save_still_records_once() {
        let mut h = crate::scenario::Harness::new();
        h.app.home.open = false;
        h.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        let (root, _design) = work_items_fixture(&mut h, "enabled-save");
        h.app.preferences.unreleased_features = true;
        h.app.preferences.part_tickets = true;
        assert!(crate::tickets::enabled(&h.app), "internal switches enable Tickets");
        assert!(super::records_after_save(&h.app), "worker and synchronous saves both record");
        h.app.run("solid.sphere", json!({"diameter": 4})).unwrap();
        let head_before = git_text(&root, &["rev-parse", "HEAD"]);
        assert!(super::start(&mut h.app, "file.save", json!({})));
        super::tick(&mut h.app, true);
        super::tick_record(&mut h.app, true);
        assert!(!super::record_busy(&h.app));
        let head = git_text(&root, &["rev-parse", "HEAD"]);
        assert_eq!(git_text(&root, &["show", "-s", "--format=%P", &head]), head_before, "one new commit");
        assert_eq!(git_text(&root, &["rev-list", "--count", "HEAD"]), "2");
        match super::record_status(&h.app).map(|status| &status.view) {
            Some(super::RecordStateView::Recorded { commit, warning: None }) => assert_eq!(commit, &head),
            other => panic!("expected the save to be recorded, got {other:?}"),
        }
        assert!(!h.app.session.is_dirty());
    }
}
