//! Host-owned wire validation, synchronous document pinning and guarded-route policy.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use intcad_entitlement::RefusalCode;
use serde_json::{Value, json};
use solidcraft_engine::DocumentStamp;

use crate::{ControlRequest, SolveApp, control};

/// What the assistant relays when it may not change a ticket, goal or Work Item.
pub(crate) const SIGN_IN_TO_CHANGE: &str =
    "sign in to change tickets: the Assistant changes tickets, goals and Work Items only while someone is signed in to Intcad; reading them needs no sign-in";

pub(crate) enum GuardRefusal {
    InvalidRequest {
        field: String,
        message: String,
    },
    Stale {
        expected: DocumentStamp,
        current: Option<DocumentStamp>,
    },
    StaleProject,
    ProjectUnavailable,
    Unsupported {
        capability: String,
    },
    /// A setting only the app may change, asked for by the assistant.
    Forbidden {
        command: String,
    },
    /// A ticket, goal or Work Items write asked for by the assistant while nobody is signed in.
    SignInRequired {
        command: String,
    },
    Cancelled {
        operation: String,
    },
}

impl GuardRefusal {
    /// The billing reason for releasing an admission this refusal stopped before dispatch: the
    /// account refusal it reports, or an unstarted local refusal for everything else.
    pub(crate) fn release_code(&self) -> RefusalCode {
        match self {
            Self::SignInRequired { .. } => RefusalCode::AuthRequired,
            _ => RefusalCode::UnsafeToStart,
        }
    }
}

#[derive(Clone)]
pub(crate) struct GuardedAdmission {
    pub(crate) expected: DocumentStamp,
    pub(crate) context: Arc<AtomicBool>,
    ticket_target: Option<intcad_project::command::TicketTarget>,
}

fn invalid(field: &str, message: &str) -> GuardRefusal {
    GuardRefusal::InvalidRequest { field: field.into(), message: message.into() }
}

pub(crate) fn parse_expected_document(envelope: &Value) -> Result<Option<DocumentStamp>, GuardRefusal> {
    let Some(value) = envelope.get("expectedDocument") else { return Ok(None) };
    let object = value.as_object().ok_or_else(|| invalid("expectedDocument", "expectedDocument must be an object"))?;
    if object.len() != 2 || !object.contains_key("documentId") || !object.contains_key("revision") {
        return Err(invalid("expectedDocument", "expectedDocument requires only documentId and revision"));
    }
    let id = value
        .get("documentId")
        .and_then(Value::as_str)
        .filter(|id| {
            (1..=128).contains(&id.len())
                && id.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
                && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
        })
        .ok_or_else(|| invalid("expectedDocument.documentId", "documentId must be a valid ASCII Id of at most 128 bytes"))?;
    let revision = value
        .get("revision")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 20 && (s.len() == 1 || !s.starts_with('0')) && s.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(|| invalid("expectedDocument.revision", "revision must be a canonical decimal u64 string"))?;
    Ok(Some(DocumentStamp { document_id: id.into(), revision }))
}

pub(crate) fn stamp_json(stamp: &DocumentStamp) -> Value {
    json!({"documentId":stamp.document_id,"revision":stamp.revision.to_string()})
}

pub(crate) fn refusal_json(error: &GuardRefusal) -> Value {
    // Messages are bounded static diagnostics; never echo hostile paths, command ids or bodies.
    let (code, message, details) = match error {
        GuardRefusal::InvalidRequest { field, message } => ("INVALID_REQUEST", message.as_str(), json!({"field":field})),
        GuardRefusal::Stale { expected, current } => (
            "STALE_DOCUMENT",
            "The document changed before this write could apply.",
            json!({"expected":stamp_json(expected),"current":current.as_ref().map(stamp_json)}),
        ),
        GuardRefusal::StaleProject => ("STALE_PROJECT", "The active project changed before this write could apply.", json!({})),
        GuardRefusal::ProjectUnavailable => ("PROJECT_UNAVAILABLE", "The active design is not in a readable project.", json!({})),
        GuardRefusal::Unsupported { capability } => {
            ("UNSUPPORTED_CAPABILITY", "This execution path does not support guarded requests.", json!({"capability":capability}))
        }
        GuardRefusal::Forbidden { command } => ("FORBIDDEN", "This setting can only be changed in the app.", json!({"command":command})),
        GuardRefusal::SignInRequired { command } => (RefusalCode::AuthRequired.as_str(), SIGN_IN_TO_CHANGE, json!({"command":command})),
        GuardRefusal::Cancelled { operation } => {
            ("CANCELLED", "not run: the agent chat turn ended or its document tab was left", json!({"operation":operation}))
        }
    };
    json!({"ok":false,"error":message,"errorDetails":{"code":code,"message":message,"retry":"never","details":details}})
}

fn unsupported(capability: &str) -> GuardRefusal {
    GuardRefusal::Unsupported { capability: capability.into() }
}

pub(crate) fn cancelled(method: &str) -> GuardRefusal {
    // Never copy an arbitrary wire method (or any parameters/turn identity) into diagnostics.
    let operation = match method {
        "engine.execute" | "command" | "engine.batch" | "document.inspect" | "document.revision" | "engine.commands" => method,
        _ => "control request",
    };
    GuardRefusal::Cancelled { operation: operation.into() }
}

/// Settings only a person may change: project data, checks and a rule's number. The assistant
/// cannot switch data, lower a threshold or turn checks off, directly or through a batch.
const UI_ONLY: &[&str] = &["dfm.override", "project.ci_set", "project.critical_set", "project.data_set", "project.settings_set"];

fn ui_only(command: &str) -> Option<&'static str> {
    let canonical = intcad_project::command::resolve_id(command).unwrap_or(command);
    UI_ONLY.iter().copied().find(|id| *id == canonical)
}

fn scan_id(id: Option<&str>, params: &Value, depth: usize) -> Option<&'static str> {
    if depth > 5 {
        return None;
    }
    let id = id?;
    if let Some(hit) = ui_only(id) {
        return Some(hit);
    }
    let canonical = intcad_project::command::resolve_id(id).unwrap_or(id);
    match canonical {
        "engine.batch" | "batch" => scan_batch(params, depth + 1),
        "engine.execute" | "command" => scan_envelope(params, depth + 1),
        _ => None,
    }
}

fn scan_batch(envelope: &Value, depth: usize) -> Option<&'static str> {
    if depth > 5 {
        return None;
    }
    let steps = envelope.get("commands").and_then(Value::as_array)?;
    for step in steps {
        let id = control::batch_step_command(step);
        if let Some(hit) = scan_id(id, step.get("params").unwrap_or(&Value::Null), depth + 1) {
            return Some(hit);
        }
    }
    None
}

fn scan_envelope(envelope: &Value, depth: usize) -> Option<&'static str> {
    if depth > 5 {
        return None;
    }
    let id = control::execute_command(envelope);
    scan_id(id, envelope.get("params").unwrap_or(&Value::Null), depth + 1)
}

/// The first UI-only command in an assistant request, including nested batches.
fn assistant_ui_only(method: &str, envelope: &Value) -> Option<&'static str> {
    match method {
        "engine.execute" | "command" => scan_envelope(envelope, 0),
        "engine.batch" => scan_batch(envelope, 0),
        _ => None,
    }
}

/// A command that writes the project's tickets, goals or Work Items: every Client `ticket.*`,
/// `goal.*` and `work_item.*` command but the project's explicit read list
/// ([`intcad_project::command::RECORD_COMMANDS`]), in any spelling dispatch resolves. Unknown ids
/// in those areas are writes.
fn record_write(raw: &str) -> Option<String> {
    intcad_project::command::record_write(raw)
        .or_else(|| solidcraft_engine::resolve_command_id(raw).and_then(intcad_project::command::record_write))
}

/// A name from a request. No wire argument or caller can turn it into a trusted exception.
pub(crate) struct RequestedCommand<'a>(pub(crate) &'a str);

/// The desktop runner's checked command, whether its caller is a request or in-process code.
/// No caller can construct one without the record hold; a future project executor must require
/// reviewed window authority itself before it can accept a record write.
pub(crate) struct RunnerCommand<'a> {
    raw: &'a str,
}

impl<'a> RunnerCommand<'a> {
    pub(crate) fn checked(raw: &'a str) -> Result<Self, GuardRefusal> {
        match record_write(raw) {
            Some(capability) => Err(GuardRefusal::Unsupported { capability }),
            None => Ok(Self { raw }),
        }
    }

    pub(crate) fn id(&self) -> &'a str {
        self.raw
    }
}

impl<'a> RequestedCommand<'a> {
    pub(crate) fn checked(self) -> Result<RunnerCommand<'a>, GuardRefusal> {
        RunnerCommand::checked(self.0)
    }

    pub(crate) fn execute(self, session: &mut solidcraft_engine::Session, params: &Value) -> Result<Value, String> {
        let command = self.checked().map_err(|error| refusal_message(&error))?;
        session.execute(command.id(), params).map_err(|error| error.to_string())
    }
}

pub(crate) fn refusal_message(error: &GuardRefusal) -> String {
    refusal_json(error)["error"].as_str().unwrap_or("This command was refused.").to_string()
}

pub(crate) fn check_runner_script(script: &Value) -> Result<(), GuardRefusal> {
    match first_record_write("engine.script", script, 0) {
        Some(capability) => Err(GuardRefusal::Unsupported { capability }),
        None => Ok(()),
    }
}

/// Deeper than this, a request's wrappers are not followed and the request counts as a write.
const MAX_RECORD_DEPTH: usize = 32;

/// The first ticket, goal or Work Items write in a request: the command itself, the steps of
/// `engine.batch` and `engine.script`, and execute and batch wrappers nested in any spelling, as
/// dispatch reads their command ids. Past [`MAX_RECORD_DEPTH`]: `command nesting`, so a deeper
/// request cannot hide one.
fn first_record_write(method: &str, envelope: &Value, depth: usize) -> Option<String> {
    first_matching_command(method, envelope, depth, &|id, _| record_write(id))
}

fn first_matching_command(
    method: &str, envelope: &Value, depth: usize, matches: &impl Fn(&str, &Value) -> Option<String>,
) -> Option<String> {
    if depth > MAX_RECORD_DEPTH {
        return Some("command nesting".into());
    }
    if let Some(id) = matches(method, envelope) {
        return Some(id);
    }
    match method.trim().to_ascii_lowercase().as_str() {
        "ui.start" => matches(envelope.get("command")?.as_str()?, &Value::Null),
        "engine.execute" | "command" | "execute" => {
            let id = control::execute_command(envelope)?;
            first_matching_command(id, envelope.get("params").unwrap_or(&Value::Null), depth + 1, matches)
        }
        "engine.batch" | "batch" | "engine.script" | "script" => {
            let steps = envelope.as_array().or_else(|| envelope.get("commands")?.as_array())?;
            steps.iter().find_map(|step| first_matching_command(control::batch_step_command(step)?, step.get("params").unwrap_or(&Value::Null), depth + 1, matches))
        }
        _ => None,
    }
}

/// Generic agent/control calls have no approved Work Items save lease. Refuse them before
/// dispatch (including scripts that otherwise write directly through the Engine).
pub(crate) fn unbound_save(app: &SolveApp, req: &ControlRequest) -> bool {
    if req.chat_turn.is_none() && control::free_entry(req.entry) && app.work_item_editor.is_none() {
        return false;
    }
    let in_project = |path: &str| {
        let path = std::path::Path::new(path);
        let locate = intcad_project::project::Project::locate;
        locate(path).is_some()
            || intcad_project::path::canonical_with_missing(path).as_deref().and_then(locate).is_some()
    };
    let open_project = || app.work_item_editor.is_some() || app.session.path.as_deref().is_some_and(in_project);
    let agent = req.chat_turn.is_some() || matches!(req.entry,
        intcad_entitlement::EntryCategory::Mastra | intcad_entitlement::EntryCategory::GuiBridgeMcp
        | intcad_entitlement::EntryCategory::ExternalAcpMcp | intcad_entitlement::EntryCategory::HeadlessMcp);
    if req.method == "ui.documents"
        && (req.params["answer"] == "save" || matches!(req.params["changed_on_disk"].as_str(), Some("overwrite" | "save_copy")))
    {
        return true;
    }
    first_matching_command(&req.method, &req.params, 0, &|raw, params| {
        let id = solidcraft_engine::resolve_command_id(raw).unwrap_or(raw);
        if !matches!(id, "file.save" | "file.save_as") {
            return None;
        }
        let path = params.get("path");
        (agent && (id == "file.save_as" || path.is_some())
            || path.and_then(Value::as_str).is_some_and(in_project) || open_project())
        .then(|| id.to_owned())
    }).is_some()
}

/// Dedicated Work Items tools and generic record writes require an Intcad account,
/// by the Work Items panel's account rule ([`crate::save_job::signed_in_writer`]). Generic reads and
/// requests without a chat turn (a person's own panel actions, the control channel) pass.
fn check_assistant_record_write(app: &mut SolveApp, req: &ControlRequest) -> Result<(), GuardRefusal> {
    if req.chat_turn.is_none() {
        return Ok(());
    }
    #[cfg(not(target_arch = "wasm32"))]
    if req.dedicated_window_work && !crate::save_job::signed_in_writer(app) {
        return Err(GuardRefusal::SignInRequired {
            command: control::execute_command(&req.params).unwrap_or_default().into(),
        });
    }
    match first_record_write(&req.method, &req.params, 0) {
        Some(command) if !crate::save_job::signed_in_writer(app) => Err(GuardRefusal::SignInRequired { command }),
        _ => Ok(()),
    }
}

/// Hold every record write at the desktop command door, regardless of its origin.
/// A future project executor must independently require reviewed window-bound authority;
/// it must not rely on its callers to enforce this hold.
pub(crate) fn record_dispatch_refusal(app: &mut SolveApp, req: &ControlRequest) -> Option<GuardRefusal> {
    let capability = first_record_write(&req.method, &req.params, 0)?;
    // Preserve the Assistant's sign-in refusal and the existing guarded-request checks.
    Some(check_application(app, req).err().unwrap_or(GuardRefusal::Unsupported { capability }))
}

fn check_step(step: &Value, raw: Option<&str>) -> Result<(), GuardRefusal> {
    let Some(raw) = raw else { return Ok(()) };
    // Canonical ids are for capability decisions only; dispatch receives the original spelling.
    let Some(id) = intcad_project::command::resolve_id(raw) else {
        return Ok(()); // Keep the engine's original unknown-command diagnostic.
    };
    let excluded =
        matches!(id, "component.edit_in_place" | "component.finish_edit" | "component.update_links" | "timeline.play" | "appearance.favorite")
            || ["export", "import", "save", "library"].iter().any(|word| id.contains(word));
    let area = id.split('.').next().unwrap_or_default();
    let supported = matches!(
        area,
        "appearance"
            | "assembly"
            | "body"
            | "component"
            | "config"
            | "construct"
            | "contact"
            | "explode"
            | "expr"
            | "face"
            | "joint"
            | "material"
            | "mesh"
            | "model"
            | "occurrence"
            | "parameters"
            | "plastic"
            | "sheet"
            | "sketch"
            | "solid"
            | "surface"
            | "timeline"
    ) || matches!(
        id,
        "document.inspect"
            | "document.revision"
            | "document.snapshot.capture"
            | "engine.commands"
            | "engine.describe"
            | "inspect.measure"
            | "inspect.clearance"
            | "inspect.interference"
            // Read-only viewport operation handled by the window, not the Engine registry.
            | "view.pick"
            // INT-1533: two reads the project brief points to. The DFM report reads the open
            // project's saved runs (a run id is checked against the runs folder); the settings
            // read names no file unless given `path`, which is refused below.
            | "inspect.dfm"
            | "project.inspect"
            | "browser.visibility"
            | "edit.undo"
            | "edit.redo"
            // The part tickets and goals: they write only the project's ticket files (and, at a
            // goal's close, a copy of the open design under `attachments/`), and the store keeps
            // their attachments and pictures to files of the project.
            | "ticket.list"
            | "ticket.inspect"
            | "ticket.create"
            | "ticket.draft"
            | "ticket.edit"
            | "ticket.update"
            | "goal.create"
            | "goal.update"
    );
    let names_file = step
        .get("params")
        .and_then(Value::as_object)
        .is_some_and(|params| ["path", "paths", "file", "files", "dir", "folder", "url", "out"].iter().any(|key| params.contains_key(*key)));
    // INT-1533: `solid.pipe`'s `path` lists the path sketch's curves, not a file: for that command
    // alone it counts only with another of the keys.
    let only_curves = |params: &serde_json::Map<String, Value>| {
        !["paths", "file", "files", "dir", "folder", "url", "out"].iter().any(|key| params.contains_key(*key))
    };
    let names_file = names_file && !(id == "solid.pipe" && step.get("params").and_then(Value::as_object).is_some_and(only_curves));
    if excluded || !supported || names_file { Err(unsupported(id)) } else { Ok(()) }
}

pub(crate) fn check_supported(method: &str, envelope: &Value) -> Result<(), GuardRefusal> {
    match method {
        "engine.execute" | "command" => check_step(envelope, control::execute_command(envelope)),
        "engine.batch" => {
            // The existing batch owns shape/length diagnostics and its 10,000-step limit.
            if let Some(steps) = envelope.get("commands").and_then(Value::as_array).filter(|s| s.len() <= 10_000) {
                for step in steps {
                    check_step(step, control::batch_step_command(step))?;
                }
            }
            Ok(())
        }
        "document.inspect" | "document.revision" | "engine.commands" => Ok(()),
        _ => Err(unsupported("guarded control method")),
    }
}

/// Only visit known control/tool envelopes, never arbitrary nested CAD business data.
fn check_nested_stamps(method: &str, envelope: &Value) -> Result<(), GuardRefusal> {
    let mut todo = vec![(method, envelope, 0)];
    while let Some((method, envelope, depth)) = todo.pop() {
        if depth > 32 {
            return Err(invalid("commands", "batch wrappers are nested too deeply"));
        }
        let refuse = || invalid("expectedDocument", "expectedDocument is only allowed on the outer execute or batch request, not a step");
        if method == "engine.batch"
            && let Some(steps) = envelope.get("commands").and_then(Value::as_array).filter(|s| s.len() <= 10_000)
        {
            // Oversized batches already refuse before any consumption; retain their native error.
            for step in steps {
                if step.get("expectedDocument").is_some() || step.get("params").is_some_and(|params| params.get("expectedDocument").is_some()) {
                    return Err(refuse());
                }
                if control::batch_step_command(step) == Some("execute") {
                    todo.push(("engine.execute", step.get("params").unwrap_or(&Value::Null), depth + 1));
                }
            }
        }
        if matches!(method, "engine.execute" | "command") {
            let params = envelope.get("params").unwrap_or(&Value::Null);
            if params.get("expectedDocument").is_some() {
                return Err(refuse());
            }
            if matches!(control::execute_command(envelope), Some("engine.batch" | "batch")) {
                todo.push(("engine.batch", params, depth + 1));
            }
        }
    }
    Ok(())
}

pub(crate) fn check_application(app: &mut SolveApp, req: &ControlRequest) -> Result<Option<DocumentStamp>, GuardRefusal> {
    // The trusted turn flag belongs to the request that carries it. Check it for every request,
    // including unguarded reads and mutations, and never consult the current turn instead: a
    // late request from a replaced turn must not inherit the new turn's permission.
    if control::chat_turn_cancelled(req.chat_turn.as_deref()) {
        return Err(cancelled(&req.method));
    }
    check_nested_stamps(&req.method, &req.params)?;
    if req.chat_turn.is_some()
        && let Some(command) = assistant_ui_only(&req.method, &req.params)
    {
        return Err(GuardRefusal::Forbidden { command: command.into() });
    }
    // Before the unguarded return below, so a request without `expectedDocument` is held too.
    check_assistant_record_write(app, req)?;
    let expected = match &req.guarded {
        Some(admission) => admission.expected.clone(),
        None => match parse_expected_document(&req.params)? {
            Some(expected) => expected,
            None => return Ok(None),
        },
    };
    check_supported(&req.method, &req.params)?;
    let target_open = app.session.document_id == expected.document_id || app.docs.background().any(|s| s.document_id == expected.document_id);
    let current = target_open.then(|| app.session.document_stamp());
    let context_live = req.guarded.as_ref().is_none_or(|a| a.context.load(Ordering::Relaxed));
    if !context_live || current.as_ref() != Some(&expected) {
        return Err(GuardRefusal::Stale { expected, current });
    }
    if let Some(target) = req.guarded.as_ref().and_then(|admission| admission.ticket_target.as_ref()) {
        target.check(&mut app.session).map_err(|_| GuardRefusal::StaleProject)?;
    }
    Ok(current)
}

fn single_ticket_write(req: &ControlRequest) -> bool {
    matches!(req.method.as_str(), "engine.execute" | "command")
        && control::execute_command(&req.params)
            .and_then(intcad_project::command::find)
            .is_some_and(|spec| matches!(spec.id, "ticket.create" | "ticket.draft" | "ticket.edit" | "ticket.update" | "goal.create" | "goal.update"))
}

pub(crate) fn admit(app: &mut SolveApp, req: &mut ControlRequest) -> Result<(), GuardRefusal> {
    if let Some(expected) = check_application(app, req)?
        && req.guarded.is_none()
    {
        let ticket_target = if single_ticket_write(req) {
            Some(intcad_project::command::TicketTarget::capture(&mut app.session, &expected).map_err(|_| GuardRefusal::ProjectUnavailable)?)
        } else {
            None
        };
        req.guarded = Some(GuardedAdmission { expected, context: Arc::clone(&app.guarded_context), ticket_target });
    }
    Ok(())
}

pub(crate) fn invalidate_context(app: &mut SolveApp) {
    app.guarded_context.store(false, Ordering::Relaxed);
    app.guarded_context = Arc::new(AtomicBool::new(true));
}

pub(crate) fn stamp_outcome(app: &mut SolveApp, mut out: control::Outcome) -> control::Outcome {
    if let control::Outcome::Done(reply) = &mut out
        && reply.get("ok") == Some(&Value::Bool(true))
        && let Some(object) = reply.as_object_mut()
    {
        object.insert("documentStamp".into(), stamp_json(&app.session.document_stamp()));
    }
    out
}
