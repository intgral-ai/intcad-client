//! Programmatic control of the running app (agents, tests).
//!
//! Methods (JSON lines over the host's transport, `{"id", "method", "params"}`):
//! - `engine.execute {command, params}`: run any command with JSON parameters (no dialogs)
//! - `engine.script {commands: [...]}`: run a command script
//! - `engine.batch {commands: [...], rollback?}`: the steps in one request, each as
//!   `engine.execute` runs it; stops at the first failure and goes back to the checkpoint
//!   (per-step results, `failed`, `undone`, `rolled_back`). Refused (`engine.batch unavailable: …`)
//!   when a step loads a file; with the agent cursor shown, the pointer acts out a short summary
//!   of it first
//! - `engine.commands`: every command with tab, panel, params and enablement
//! - `document.inspect {measure?}`: the design (parameters, timeline, bodies, sketches)
//! - `document.export`, `document.import {text, name?}`, `document.saved {revision}`: the design
//!   for a host that keeps the files itself (#8517)
//! - `ui.inspect`: UI state, viewport rect, camera, tool and dialog
//! - `ui.rects {prefix?}`: the rects drawn last frame, in window points, with the scale to window
//!   pixels (a native child window is placed in those pixels; `ui.handles` gives their centres)
//! - `ui.drag {x0, y0, x1, y1, button?, shift?, ctrl?, steps?, hold?}` (box selection, navigation;
//!   `hold` keeps the button down that many frames before moving);
//!   `ui.selection` (selection, dialog inputs, hover, drawn sketch dimensions);
//!   `ui.sketchToScreen {points: [[x,y]…]}` (screen points of active-sketch coordinates); `ui.editFeature {feature}` (edit dialog)
//! - `ui.set {...UiState fields}`; `ui.view {view: front|back|top|bottom|left|right|iso|home|fit, animate?: bool}` (snaps unless animate)
//! - `ui.start {command}`: like clicking the toolbar button (starts tools/dialogs)
//! - `ui.click {x, y, button?, shift?}`, `ui.move {x, y}`: real
//!   pointer input in screen points; `ui.scroll {x, y, delta}`: mouse-wheel input in
//!   points (zooms); `ui.key {key, cmd?, shift?}`, `ui.text {text}`
//! - `ui.screenshot {path?}`: PNG of the window; `ui.render {path, width?, height?, grid?, axes?}`:
//!   headless CPU render of the model with the current camera, in the window's theme, with the
//!   section the viewport shows (no window needed); the ground grid and the origin's axes as the
//!   window shows them, unless `grid` or `axes` says
//! - `ui.icon_audit {reset?, stop?}`: collect/drain requested icon names, resolved masters and placeholder flags;
//! - `ui.menu {x?, y?, target?, close?}`: open a context menu at a point (the viewport's marking
//!   menu, or a browser menu with `target: {type: body|sketch|component, …}`); without a point,
//!   the open menu and its items. `ui.menuPick {item}` runs an item by id or label;
//!   `ui.rename {text?, commit?}` finishes the rename box
//! - `ui.window {action: minimize|maximize|restore|toggle|close}`: what the title bar's buttons do
//! - `ui.confirm {accept?}`: the Delete confirmation (without `accept`: what it lists)
//! - `ui.shortcut {command, key?, slot?, replace?}`: a command's keys, or bind one ("" clears)
//! - `ui.help {item?: about|updates|shortcuts|report}`: the Help menu; returns the version and diagnostics
//! - `ui.files {root?, show_hidden?, refresh?, open?, locate?}`: the Files panel's folder and its
//!   visible rows; `root` is a folder path or null
//! - `ui.prefs {...}`: the preferences (default_units, nav, zoom_reverse, orbit_around, msaa,
//!   length_decimals, angle_decimals); returns them all
//! - `ui.capture {action?: capture|revert|cancel}`: the Capture Position question
//! - `ui.agent_cursor {show?, speed?: 1–5 (times) | "instant", follow_camera?}`: the agent cursor
//!   (#35); while it is shown, `engine.execute` first glides to the command's button and picks
//!   and replies once the command has run (`"animate": false` skips that one call)
//! - `ui.resize {width, height}`, `app.quit`

use solidcraft_engine::geom::prelude::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use solidcraft_engine::batch::{CheckpointPolicy, run_document_steps, run_document_steps_gated};
use intcad_entitlement::{
    BudgetTable, Capability, ConservativeDeadline, EntryCategory, MonotonicInstant, Refusal, RefusalCode, UpperBound,
};
use solidcraft_engine::io::vfs;
use solidcraft_engine::render::{Camera, StandardView};
use solidcraft_engine::schema::ParamCheck;

use crate::SolveApp;

pub type ControlResponse = Value;
/// The local admission marker: a controlled request has passed local entry, budget and deadline
/// checks. It carries no server authority, hold or credit state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Admission {
    Allowed,
    Refused(Refusal),
}

pub struct ControlRequest {
    pub method: String,
    pub params: Value,
    pub reply: Sender<ControlResponse>,
    /// Set once the window starts on it; until then it waits its turn (`control.running`, #3654).
    pub started: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Chat requests already admitted by the gate may outlive a tab switch. This turn's
    /// validity follows them through queues, computation and cursor animation.
    pub(crate) chat_turn: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// Original document precondition and tab context, pinned at first host admission.
    pub(crate) guarded: Option<crate::execution_guard::GuardedAdmission>,
    /// Where this request entered Intcad. Only the host's named constructors set it from the
    /// path that actually produced the request; request parameters never choose it.
    pub(crate) entry: EntryCategory,
    /// Local admission marker. It is set once per request and is never server authority.
    pub(crate) admission: Option<Admission>,
    /// Set by the host at the actual dispatch boundary.
    pub(crate) work_started: std::sync::Arc<AtomicBool>,
    /// Host-known proof that this dispatch refused before it could touch the design.
    pub(crate) local_no_effect: std::sync::Arc<AtomicBool>,
    /// Host-known uncertainty about whether an effect was retained.
    pub(crate) local_unknown_effect: std::sync::Arc<AtomicBool>,
    /// The local authorization deadline for a controlled entry.
    pub(crate) deadline: Option<ConservativeDeadline>,
    /// The published free-helper or protocol read chosen by the host.
    pub(crate) helper: Option<String>,
}

/// Entries whose human host path is free even when it shares command dispatch.
pub fn free_entry(entry: EntryCategory) -> bool {
    entry.is_free()
}

/// The capability the frozen rev3 entry matrix pairs with a controlled entry.
/// `None` for free entries and for unclassified requests.
pub fn entry_capability(entry: EntryCategory) -> Option<Capability> {
    match entry {
        EntryCategory::HumanGuiFree | EntryCategory::WebGuiFree | EntryCategory::Unknown => None,
        EntryCategory::Mastra => Some(Capability::Harness),
        EntryCategory::ExternalAcpMcp | EntryCategory::HeadlessMcp | EntryCategory::GuiBridgeMcp => Some(Capability::Mcp),
        EntryCategory::DirectControl | EntryCategory::ExternalUiAutomation => Some(Capability::Control),
        EntryCategory::CliDfm => Some(Capability::Dfm),
        EntryCategory::ReviewPanel => Some(Capability::Review),
    }
}

/// Protocol, maintenance, navigation and rendering methods that no controlled entry bills.
/// They are checked only after the entry is classified, so an unclassified request stays
/// refused even for a navigation method.
fn auxiliary_method(method: &str) -> bool {
    matches!(
        method,
        "control.running"
            | "control.pending"
            | "control.capabilities"
            | "control.subscribe"
            | "engine.commands"
            | "ui.inspect"
            | "ui.rects"
            | "ui.view"
            | "ui.screenshot"
            | "ui.render"
            | "ui.icon_audit"
            | "ui.resize"
    )
}

/// The exact screenshot camera helper: `view.apply` with one `camera` object or one named-view
/// string and no other field. `view.apply` is transient view state (`s.camera`), never saved and
/// never an undo step; it cannot carry a design mutation.
fn exact_screenshot_camera(params: &Value) -> bool {
    let Some(object) = params.as_object() else { return false };
    if object.len() != 1 {
        return false;
    }
    match (object.get("camera"), object.get("view")) {
        (Some(camera), None) => camera.is_object(),
        (None, Some(view)) => view.is_string(),
        _ => false,
    }
}

/// The screenshot standard-view helper: `ui.view` with exactly one standard-view string.
fn exact_screenshot_view(params: &Value) -> bool {
    let Some(object) = params.as_object() else { return false };
    if object.len() != 1 {
        return false;
    }
    matches!(object.get("view").and_then(Value::as_str), Some("front" | "back" | "top" | "bottom" | "left" | "right" | "iso" | "home" | "fit"))
}

/// The exact host-selected methods a published MCP free helper or resource read may use.
///
/// Every branch is tied to the originating tool. Generic `engine.execute`, arbitrary commands
/// and design mutations are never free, even when a host marks one helper request.
fn mcp_helper_method(helper: &str, method: &str, params: &Value) -> bool {
    match helper {
        "@resource" => matches!(method, "document.inspect" | "engine.commands"),
        "pending" => method == "control.pending",
        "running" => method == "control.running",
        "list_commands" => method == "engine.commands",
        "describe_command" => method == "engine.execute" && params.get("command").and_then(Value::as_str) == Some("engine.describe"),
        "crash_reports" => {
            method == "engine.execute"
                && matches!(params.get("command").and_then(Value::as_str), Some("diagnostics.crash_reports" | "diagnostics.crash_report"))
        }
        "compare_picture" => method == "engine.execute" && params.get("command").and_then(Value::as_str) == Some("inspect.compare_picture"),
        "screenshot" => match method {
            "ui.view" => exact_screenshot_view(params),
            "ui.screenshot" | "ui.render" => true,
            "engine.execute" => {
                params.get("command").and_then(Value::as_str) == Some("view.apply") && params.get("params").is_some_and(exact_screenshot_camera)
            }
            _ => false,
        },
        _ => false,
    }
}

/// A host-marked helper must be one of the exact free methods and must not carry a billable
/// operation, trusted context or stale admission. Otherwise it is a controlled request and is
/// refused here rather than being dispatched for free.
fn helper_refusal(req: &ControlRequest) -> Option<Refusal> {
    let helper = req.helper.as_deref()?;
    if !matches!(req.entry, EntryCategory::GuiBridgeMcp | EntryCategory::HeadlessMcp | EntryCategory::ExternalAcpMcp) {
        return Some(Refusal::new(RefusalCode::CapabilityDenied, "a free helper cannot use this request entry"));
    }
    if req.admission.as_ref().is_some_and(|admission| !matches!(admission, Admission::Allowed)) {
        return Some(Refusal::new(RefusalCode::CapabilityDenied, "a free helper cannot carry refused admission"));
    }
    if !mcp_helper_method(helper, &req.method, &req.params) {
        return Some(Refusal::new(RefusalCode::CapabilityDenied, "this method is not an exact published free helper"));
    }
    None
}

/// Methods that start a native file operation answered later by a worker/save path, outside
/// the typed admission carried into the current request. A controlled entry cannot carry that
/// admission into their eventual commit yet, so it is refused before any admission or work.
/// `ui.documents` can launch an asynchronous save through its `answer` or `changed_on_disk`
/// fields, and an asynchronous re-open through `open_elsewhere`; navigation, tab moves and
/// prompts that only ask for an answer or cancel are not included.
fn starts_async_native_work(method: &str, params: &Value) -> bool {
    match method {
        "ui.file" => true,
        "ui.home" => params.get("sample").is_some(),
        "ui.documents" => {
            matches!(params.get("answer").and_then(Value::as_str), Some("save"))
                || matches!(params.get("changed_on_disk").and_then(Value::as_str), Some("save_copy" | "overwrite"))
                || matches!(params.get("open_elsewhere").and_then(Value::as_str), Some("read_only" | "anyway"))
        }
        _ => false,
    }
}

fn async_native_refusal(req: &ControlRequest) -> Option<Refusal> {
    (!free_entry(req.entry) && starts_async_native_work(&req.method, &req.params))
        .then(|| Refusal::new(RefusalCode::UnsafeToStart, "this controlled entry starts a native file operation that has no durable commit path yet"))
}

impl ControlRequest {
    /// Where the host constructed this request. The value is set only by a named constructor and
    /// is never read from wire parameters, so a diagnostic or test needs no mutable access.
    pub fn entry_category(&self) -> EntryCategory {
        self.entry
    }

    fn pending(entry: EntryCategory, method: impl Into<String>, params: Value) -> (Self, std::sync::mpsc::Receiver<ControlResponse>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let request = Self {
            method: method.into(),
            params,
            reply: tx,
            started: Default::default(),
            chat_turn: None,
            guarded: None,
            entry,
            admission: None,
            work_started: std::sync::Arc::new(AtomicBool::new(false)),
            local_no_effect: std::sync::Arc::new(AtomicBool::new(false)),
            local_unknown_effect: std::sync::Arc::new(AtomicBool::new(false)),
            deadline: None,
            helper: None,
        };
        (request, rx)
    }

    /// A person acting in this app's own window, including commands that reuse `engine.execute`.
    pub fn trusted_gui(method: impl Into<String>, params: Value) -> (Self, std::sync::mpsc::Receiver<ControlResponse>) {
        Self::pending(EntryCategory::HumanGuiFree, method, params)
    }

    /// A normal browser CAD request: anonymous, offline and free.
    pub fn trusted_web(method: impl Into<String>, params: Value) -> (Self, std::sync::mpsc::Receiver<ControlResponse>) {
        Self::pending(EntryCategory::WebGuiFree, method, params)
    }

    /// The built-in Mastra harness calling an Intcad logical tool.
    pub fn trusted_mastra(method: impl Into<String>, params: Value) -> (Self, std::sync::mpsc::Receiver<ControlResponse>) {
        Self::pending(EntryCategory::Mastra, method, params)
    }

    /// A trusted runtime bridge forwarding an Intcad tool call.
    pub fn trusted_bridge(method: impl Into<String>, params: Value) -> (Self, std::sync::mpsc::Receiver<ControlResponse>) {
        Self::pending(EntryCategory::GuiBridgeMcp, method, params)
    }

    /// A free helper or protocol/resource read chosen by the host bridge. `helper` names the
    /// originating tool (or `@resource`), so control admits only that tool's exact fixed methods.
    pub(crate) fn trusted_bridge_helper(
        method: impl Into<String>,
        params: Value,
        helper: impl Into<String>,
    ) -> (Self, std::sync::mpsc::Receiver<ControlResponse>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let request = Self {
            method: method.into(),
            params,
            reply: tx,
            started: Default::default(),
            chat_turn: None,
            guarded: None,
            entry: EntryCategory::GuiBridgeMcp,
            admission: None,
            work_started: std::sync::Arc::new(AtomicBool::new(false)),
            local_no_effect: std::sync::Arc::new(AtomicBool::new(false)),
            local_unknown_effect: std::sync::Arc::new(AtomicBool::new(false)),
            deadline: None,
            helper: Some(helper.into()),
        };
        (request, rx)
    }

    /// An external ACP client, arriving through MCP.
    pub fn trusted_acp(method: impl Into<String>, params: Value) -> (Self, std::sync::mpsc::Receiver<ControlResponse>) {
        Self::pending(EntryCategory::ExternalAcpMcp, method, params)
    }

    /// A standalone headless MCP server.
    pub fn trusted_mcp(method: impl Into<String>, params: Value) -> (Self, std::sync::mpsc::Receiver<ControlResponse>) {
        Self::pending(EntryCategory::HeadlessMcp, method, params)
    }

    /// An authenticated external control connection.
    pub fn trusted_control(method: impl Into<String>, params: Value) -> (Self, std::sync::mpsc::Receiver<ControlResponse>) {
        Self::pending(EntryCategory::DirectControl, method, params)
    }

    /// The Review panel's own logical check.
    pub fn trusted_review_panel(method: impl Into<String>, params: Value) -> (Self, std::sync::mpsc::Receiver<ControlResponse>) {
        Self::pending(EntryCategory::ReviewPanel, method, params)
    }

    /// A mixed CLI validation request that contains a DFM check.
    pub fn trusted_cli_dfm(method: impl Into<String>, params: Value) -> (Self, std::sync::mpsc::Receiver<ControlResponse>) {
        Self::pending(EntryCategory::CliDfm, method, params)
    }

    /// External UI automation driving real operations.
    pub fn trusted_external_ui(method: impl Into<String>, params: Value) -> (Self, std::sync::mpsc::Receiver<ControlResponse>) {
        Self::pending(EntryCategory::ExternalUiAutomation, method, params)
    }

    /// A request with no trusted origin, for ordering and fail-closed tests only.
    #[cfg(test)]
    pub(crate) fn unclassified_for_test(method: impl Into<String>, params: Value) -> Self {
        let (tx, _rx) = std::sync::mpsc::channel();
        Self {
            method: method.into(),
            params,
            reply: tx,
            started: Default::default(),
            chat_turn: None,
            guarded: None,
            entry: EntryCategory::Unknown,
            admission: None,
            work_started: std::sync::Arc::new(AtomicBool::new(false)),
            local_no_effect: std::sync::Arc::new(AtomicBool::new(false)),
            local_unknown_effect: std::sync::Arc::new(AtomicBool::new(false)),
            deadline: None,
            helper: None,
        }
    }

    pub fn entry(&self) -> EntryCategory {
        self.entry
    }

    /// The same request tied to the agent chat turn whose validity is `active`, as the chat's tool
    /// endpoint and its bridge tie theirs (host tests). A turn only adds the chat's checks; the
    /// host sets it, request parameters never do.
    #[doc(hidden)]
    pub fn in_chat_turn(mut self, active: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Self {
        self.chat_turn = Some(active);
        self
    }

    pub(crate) fn refuse_cancelled_chat(&self) -> bool {
        if chat_turn_cancelled(self.chat_turn.as_deref()) {
            let _ = self.reply.send(cancelled_request_response(&self.method, &self.params, self.guarded.is_some()));
            true
        } else {
            false
        }
    }
}

/// The trusted origin and typed admission of a request held back after host admission.
///
/// Fields are private so no module can invent an origin, operation, admission or host context.
/// The only constructor takes an already-classified request, and [`reissue`] consumes the value
/// once. A later caller cannot re-issue an arbitrary entry or grant.
pub(crate) struct Reissue {
    entry: EntryCategory,
    admission: Option<Admission>,
    work_started: std::sync::Arc<AtomicBool>,
    local_no_effect: std::sync::Arc<AtomicBool>,
    local_unknown_effect: std::sync::Arc<AtomicBool>,
    deadline: Option<ConservativeDeadline>,
    helper: Option<String>,
}

impl Reissue {
    pub(crate) fn from_request(req: &mut ControlRequest) -> Self {
        Self {
            entry: req.entry,
            admission: req.admission.take(),
            work_started: req.work_started.clone(),
            local_no_effect: req.local_no_effect.clone(),
            local_unknown_effect: req.local_unknown_effect.clone(),
            deadline: req.deadline.take(),
            helper: req.helper.clone(),
        }
    }

    pub(crate) fn has_started(&self) -> bool {
        self.work_started.load(Ordering::Relaxed)
    }
}

/// Rebuild a request the agent cursor held back, keeping the origin and local admission it had.
pub(crate) fn reissue(parts: Reissue, method: impl Into<String>, params: Value) -> (ControlRequest, std::sync::mpsc::Receiver<ControlResponse>) {
    let Reissue { entry, admission, work_started, local_no_effect, local_unknown_effect, deadline, helper } = parts;
    let (tx, rx) = std::sync::mpsc::channel();
    let request = ControlRequest {
        method: method.into(),
        params,
        reply: tx,
        started: Default::default(),
        chat_turn: None,
        guarded: None,
        entry,
        admission,
        work_started,
        local_no_effect,
        local_unknown_effect,
        deadline,
        helper,
    };
    (request, rx)
}

/// A monotonic clock for local safe-stop deadlines. The host process is the anchor; suspend
/// accounting is best effort and a backwards clock fails closed in [`ConservativeDeadline`].
pub(crate) fn local_now() -> MonotonicInstant {
    static START: std::sync::OnceLock<web_time::Instant> = std::sync::OnceLock::new();
    let start = START.get_or_init(web_time::Instant::now);
    let ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    MonotonicInstant::from_millis(ms)
}

/// Decide one request from its trusted entry and local safe-stop budget.
///
/// A free human/web entry is allowed without consulting the budget. An unclassified entry is
/// refused even for a navigation method. Direct control protocol/navigation/render helpers stay
/// available; other controlled entries need a classified entry and a verified local bound.
pub fn admit_control_request(req: &ControlRequest, budget: &BudgetTable) -> Admission {
    if let Some(refusal) = helper_refusal(req) {
        return Admission::Refused(refusal);
    }
    if req.helper.is_some() || free_entry(req.entry) {
        return Admission::Allowed;
    }
    let Some(capability) = entry_capability(req.entry) else {
        return Admission::Refused(Refusal::new(RefusalCode::CapabilityDenied, "the request entry is unclassified"));
    };
    if matches!(req.entry, EntryCategory::DirectControl | EntryCategory::ExternalUiAutomation) && auxiliary_method(&req.method) {
        return Admission::Allowed;
    }
    if let Some(refusal) = async_native_refusal(req) {
        return Admission::Refused(refusal);
    }
    if !budget.is_verified(capability, req.entry) {
        return Admission::Refused(Refusal::new(RefusalCode::UnsafeToStart, "this controlled entry has no verified safe-stop bound"));
    }
    Admission::Allowed
}

/// Local authorization headroom beyond a controlled request's safe-stop bound, covering the
/// handoff into dispatch and deferred computing or cursor animation. Before local billing was
/// removed, production authorizations lasted 300 s while Control, MCP, DFM and Harness entries
/// had a 280 s safe-stop budget, leaving 20 s; local admission keeps 30 s. Reuse never extends
/// this deadline.
const AUTHORIZATION_HEADROOM: Duration = Duration::from_secs(30);

/// Take local admission once, at the first trusted host seam. A stored marker is reused by held,
/// reissued, forwarded or offloaded requests; no server hold, grant or settlement is involved.
pub(crate) fn admit_once(app: &mut SolveApp, req: &mut ControlRequest) -> Result<Admission, Refusal> {
    if let Some(refusal) = predispatch_refusal(req) {
        release_unstarted_with(app, req, refusal.code);
        return Err(refusal);
    }
    if req.admission.is_some() {
        if let Some(refusal) = local_deadline_refusal(req) {
            release_unstarted_with(app, req, refusal.code);
            return Err(refusal);
        }
        // A held, reissued, forwarded or offloaded request reuses its admission, but the
        // original deadline must still cover the whole request before it starts again.
        if matches!(req.admission.as_ref(), Some(Admission::Allowed)) && !free_entry(req.entry) && req.helper.is_none() {
            let required = match request_bound(app, req) {
                Ok(required) => required,
                Err(refusal) => {
                    release_unstarted_with(app, req, refusal.code);
                    return Err(refusal);
                }
            };
            if req.deadline.as_ref().and_then(|deadline| deadline.remaining(local_now())).is_none_or(|remaining| remaining < required) {
                let refusal = Refusal::new(RefusalCode::UnsafeToStart, "the remaining local authorization is shorter than the safe-stop bound");
                release_unstarted_with(app, req, refusal.code);
                return Err(refusal);
            }
        }
        return match req.admission.as_ref() {
            Some(Admission::Allowed) => Ok(Admission::Allowed),
            Some(Admission::Refused(refusal)) => Err(refusal.clone()),
            None => unreachable!(),
        };
    }
    let admission = admit_control_request(req, &app.budget);
    if let Admission::Refused(refusal) = &admission {
        return Err(refusal.clone());
    }
    if !free_entry(req.entry) && req.helper.is_none() {
        let required = request_bound(app, req)?;
        let now = local_now();
        if let Some(existing) = req.deadline.as_ref() {
            if existing.remaining(now).is_none_or(|remaining| remaining < required) {
                return Err(Refusal::new(RefusalCode::UnsafeToStart, "the remaining local authorization is shorter than the safe-stop bound"));
            }
        } else {
            // Local admission must keep enough time for the handoff and deferred computing, while
            // reuse still requires the full safe-stop bound and never extends this deadline.
            req.deadline = Some(ConservativeDeadline::new(now, required.saturating_add(AUTHORIZATION_HEADROOM)));
        }
    }
    req.admission = Some(Admission::Allowed);
    Ok(Admission::Allowed)
}

fn local_deadline_refusal(req: &ControlRequest) -> Option<Refusal> {
    if free_entry(req.entry) || req.helper.is_some() {
        return None;
    }
    let deadline = req.deadline.as_ref()?;
    if deadline.remaining(local_now()).is_some() {
        None
    } else {
        Some(Refusal::new(RefusalCode::UnsafeToStart, "the local operation authorization has expired"))
    }
}

/// Local admissions hold no server credit, so releasing an unstarted one only drops its marker.
pub(crate) fn release_unstarted(_app: &mut SolveApp, req: &mut ControlRequest) {
    req.admission = None;
}

pub(crate) fn release_unstarted_with(_app: &mut SolveApp, req: &mut ControlRequest, _reason: RefusalCode) {
    req.admission = None;
}

pub(crate) fn release_reissue_unstarted(_app: &mut SolveApp, reissue: &mut Reissue, _reason: RefusalCode) {
    reissue.admission = None;
}

pub(crate) fn release_on_exit(_app: &mut SolveApp) {}

pub(crate) fn hold_unbound_save(app: &mut SolveApp, req: &mut ControlRequest) -> Option<ControlResponse> {
    if crate::execution_guard::unbound_save(app, req) {
        req.local_no_effect.store(true, Ordering::Relaxed);
        let message = crate::i18n::Locale::for_language(&app.preferences.language).format("ui.assistant_save_manually", &[]);
        app.set_status(message.clone(), true);
        return Some(json!({"ok":false,"result":{"status":"notSaved","message":message},"error":message}));
    }
    None
}

/// Host tests: build one in-app Assistant request and, when `admitted`, take exactly the
/// admission `agent_chat::hand_over` takes after an approval; then hold it in the window's
/// queue as a file operation does.
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub fn test_hold_chat_request(
    app: &mut SolveApp,
    method: impl Into<String>,
    params: Value,
    admitted: bool,
) -> (std::sync::mpsc::Receiver<ControlResponse>, std::sync::Arc<AtomicBool>) {
    let (mut req, rx) = ControlRequest::trusted_mastra(method, params);
    let turn = std::sync::Arc::new(AtomicBool::new(true));
    req.chat_turn = Some(std::sync::Arc::clone(&turn));
    if admitted {
        crate::execution_guard::admit(app, &mut req)
            .unwrap_or_else(|error| panic!("the held request must be admitted: {}", crate::execution_guard::refusal_json(&error)));
        admit_once(app, &mut req).unwrap_or_else(|refusal| panic!("the held request must take its admission: {}", refusal.message));
    }
    app.control_held.push_back(req);
    (rx, turn)
}

#[cfg(feature = "test-support")]
std::thread_local! {
    static TEST_BATCH_STEP_DELAY: std::cell::Cell<Duration> = const { std::cell::Cell::new(Duration::ZERO) };
}

#[cfg(feature = "test-support")]
pub(crate) fn set_test_batch_step_delay(delay: Duration) {
    TEST_BATCH_STEP_DELAY.with(|slot| slot.set(delay));
}

#[cfg(feature = "test-support")]
fn test_batch_step_delay() {
    let delay = TEST_BATCH_STEP_DELAY.with(std::cell::Cell::get);
    if !delay.is_zero() {
        std::thread::sleep(delay);
    }
}

fn execute_batch_step(app: &mut SolveApp, id: &str, params: Value) -> Result<Value, String> {
    #[cfg(feature = "test-support")]
    test_batch_step_delay();
    execute(app, id, params)
}

/// Host fixtures for exercising disposal of requests that already own a grant.
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub mod disposal_test {
    use super::*;

    pub fn admit(app: &mut SolveApp, req: &mut ControlRequest) -> Result<Admission, Refusal> {
        admit_once(app, req)
    }

    pub fn started(req: &ControlRequest) {
        req.work_started.store(true, Ordering::Relaxed);
    }

    pub fn entry_mismatch(req: &mut ControlRequest) {
        req.entry = EntryCategory::Unknown;
    }

    pub fn expired(req: &mut ControlRequest) {
        let start = MonotonicInstant::from_millis(0);
        req.deadline = Some(ConservativeDeadline::new(start, Duration::from_secs(1)));
    }

    /// Host fixture: give the request a local deadline `remaining` from now.
    pub fn deadline_after(req: &mut ControlRequest, remaining: Duration) {
        req.deadline = Some(ConservativeDeadline::new(local_now(), remaining));
    }

    pub fn set_batch_step_delay(delay: Duration) {
        super::set_test_batch_step_delay(delay);
    }

    pub fn has_admission(req: &ControlRequest) -> bool {
        req.admission.is_some()
    }

    pub fn release(app: &mut SolveApp, req: &mut ControlRequest) {
        release_unstarted(app, req);
    }

    pub fn overflow(app: &mut SolveApp, req: ControlRequest, screenshot: bool) {
        let (tx, rx) = std::sync::mpsc::channel();
        app.control_rx = Some(rx);
        if screenshot {
            crate::open_meshing::start(app, None);
        } else {
            app.pick_open(|_, _| {});
        }
        let method = if screenshot { "ui.screenshot" } else { "document.inspect" };
        for _ in 0..256 {
            app.control_held.push_back(ControlRequest::trusted_gui(method, json!({})).0);
        }
        tx.send(req).unwrap_or_else(|_| panic!("the test control receiver is installed"));
        app.drain_control(&egui::Context::default());
    }

    pub fn offload(app: &mut SolveApp, req: ControlRequest) {
        assert!(app.offload_control(&egui::Context::default(), req).is_none());
    }

    /// What the off-thread path does with `req`: `Some` hands it back to the window thread.
    pub fn offload_or_keep(app: &mut SolveApp, req: ControlRequest) -> Option<ControlRequest> {
        app.apply_off_thread = Some(Duration::from_secs(1));
        app.offload_control(&egui::Context::default(), req)
    }

    pub fn copy_or_load(app: &mut SolveApp, req: ControlRequest, copy: bool) {
        if copy {
            app.apply_off_thread = Some(Duration::from_secs(1));
            offload(app, req);
        } else {
            assert!(crate::file_load::control(app, req).is_none());
        }
    }

    pub fn exit_with_held(app: &mut SolveApp, requests: impl IntoIterator<Item = ControlRequest>) {
        app.control_held.extend(requests);
        app.end_desktop_controlled_session();
    }

    pub fn exit_with_worker(app: &mut SolveApp, req: ControlRequest, cursor: bool) {
        if cursor {
            crate::agent_cursor::test_stage_exit_cursor(app, req);
        } else {
            crate::control_job::test_stage_ahead(app, req);
        }
        exit_with_held(app, []);
    }

    pub fn substituted_step(app: &mut SolveApp, method: &str, replacement: &str) -> Value {
        let mut envelope = json!({"commands":[{"command":"solid.box","params":{"length":2,"width":3,"height":4}}]});
        let checked = envelope["commands"].as_array().unwrap();
        assert!(solidcraft_engine::batch_preflight::check(checked, app.session.param_check, &[]).is_none());
        envelope["commands"][0]["command"] = replacement.into();
        if method == "engine.batch" {
            let steps = envelope["commands"].as_array().unwrap();
            return json!({"ok":true,"result":run_document_steps(app, steps, &envelope, execute, SolveApp::run, CheckpointPolicy::Required)});
        }
        let (req, _) = ControlRequest::trusted_gui(method, envelope.clone());
        let Outcome::Done(reply) = dispatch(app, &egui::Context::default(), method, &envelope, false, &req, &Admission::Allowed) else {
            panic!("expected a command reply");
        };
        reply
    }

    pub fn poll_ahead(app: &mut SolveApp, req: ControlRequest) {
        crate::control_job::test_poll_ahead(app, req);
    }

    pub fn queued(app: &mut SolveApp, req: ControlRequest) {
        app.control_held.push_back(req);
        app.drain_control(&egui::Context::default());
    }

    pub fn cancel_reissue(app: &mut SolveApp, req: ControlRequest) {
        let mut req = req;
        let mut reissue = Reissue::from_request(&mut req);
        release_unstarted(app, &mut req);
        release_reissue_unstarted(app, &mut reissue, RefusalCode::UnsafeToStart);
        release_reissue_unstarted(app, &mut reissue, RefusalCode::UnsafeToStart);
    }
}

/// A path that answers a controlled entry from an async worker has no typed admission carried
/// into a durable commit gate yet. Refuse it before any work or grant, pending Task 8/9; free
/// human and browser entries stay on this path unchanged.
pub(crate) fn async_controlled_refusal(req: &ControlRequest) -> Option<Value> {
    if free_entry(req.entry) {
        return None;
    }
    Some(admission_refusal_json(&Refusal::new(
        RefusalCode::UnsafeToStart,
        "this controlled entry cannot run on a background copy",
    )))
}

pub(crate) fn admission_refusal_json(reason: &Refusal) -> Value {
    json!({
        "ok": false,
        "error": reason.message,
        "errorDetails": {"code": format!("{:?}", reason.code), "retry": "never"},
    })
}

fn admission_refusal(reason: &Refusal) -> Outcome {
    Outcome::Done(admission_refusal_json(reason))
}

/// The origin-only fail-closed check: no method, parameter or local task gate may run before an
/// unclassified request is refused.
fn entry_refusal(req: &ControlRequest) -> Option<Refusal> {
    if let Some(refusal) = helper_refusal(req) {
        return Some(refusal);
    }
    if free_entry(req.entry) || entry_capability(req.entry).is_some() {
        None
    } else {
        Some(Refusal::new(RefusalCode::CapabilityDenied, "the request entry is unclassified"))
    }
}

fn predispatch_refusal(req: &ControlRequest) -> Option<Refusal> {
    entry_refusal(req)
        .or_else(|| async_native_refusal(req))
        .or_else(|| controlled_multi_step_refusal(req))
        .or_else(|| controlled_capture_refusal(req))
}

fn controlled_capture_refusal(req: &ControlRequest) -> Option<Refusal> {
    if free_entry(req.entry) || req.helper.is_some() {
        return None;
    }
    if matches!(req.entry, EntryCategory::DirectControl | EntryCategory::ExternalUiAutomation) && auxiliary_method(&req.method) {
        return None;
    }
    if matches!(req.method.as_str(), "ui.screenshot" | "ui.render") {
        return Some(Refusal::new(
            RefusalCode::UnsafeToStart,
            "a controlled picture needs a host-approved screenshot or render helper",
        ));
    }
    None
}

/// Controlled script execution has no enforced mid-run stop yet. Free human CAD keeps its batch
/// and script paths unchanged.
fn controlled_multi_step_refusal(req: &ControlRequest) -> Option<Refusal> {
    if free_entry(req.entry) || req.helper.is_some() {
        return None;
    }
    let nested = req.params.get("command").and_then(Value::as_str).is_some_and(|command| matches!(command, "engine.batch" | "engine.script"));
    if req.method == "engine.script" || nested {
        return Some(Refusal::new(RefusalCode::UnsafeToStart, "controlled script execution has no enforced safe-stop yet; run the steps separately"));
    }
    None
}

/// The measured safe-stop bound a controlled request must fit before it may start.
fn required_bound(app: &SolveApp, req: &ControlRequest) -> Result<Duration, Refusal> {
    let capability = entry_capability(req.entry).ok_or_else(|| Refusal::new(RefusalCode::CapabilityDenied, "the request entry is unclassified"))?;
    match app.budget.bound(capability, req.entry) {
        UpperBound::Verified(required) => Ok(required),
        UpperBound::Unverified => Err(Refusal::new(RefusalCode::UnsafeToStart, "this controlled entry has no verified safe-stop bound")),
    }
}

/// The measured safe-stop bound for every step of a controlled batch, capped at the batch
/// step limit and saturating on overflow.
fn batch_bound(step_bound: Duration, steps: usize) -> Duration {
    let steps = steps.clamp(1, MAX_BATCH);
    step_bound.saturating_mul(u32::try_from(steps).unwrap_or(u32::MAX))
}

/// The measured safe-stop bound a controlled request must fit before it may start: one step
/// for ordinary requests, every step for a controlled batch.
fn request_bound(app: &SolveApp, req: &ControlRequest) -> Result<Duration, Refusal> {
    let step_bound = required_bound(app, req)?;
    if req.method == "engine.batch" && req.helper.is_none() && !free_entry(req.entry) {
        let steps = req.params.get("commands").and_then(Value::as_array).map_or(1, Vec::len);
        Ok(batch_bound(step_bound, steps))
    } else {
        Ok(step_bound)
    }
}

pub(crate) fn chat_turn_cancelled(turn: Option<&std::sync::atomic::AtomicBool>) -> bool {
    turn.is_some_and(|active| !active.load(std::sync::atomic::Ordering::Relaxed))
}

pub(crate) fn cancelled_chat_response() -> Value {
    json!({"ok": false, "error": "not run: the agent chat turn ended or its document tab was left"})
}

pub(crate) fn cancelled_request_response(method: &str, params: &Value, admitted: bool) -> Value {
    if admitted || params.get("expectedDocument").is_some() {
        crate::execution_guard::refusal_json(&crate::execution_guard::cancelled(method))
    } else {
        cancelled_chat_response()
    }
}

pub(crate) fn stopped_command_response(method: &str, params: &Value, admitted: bool, label: &str) -> Value {
    let mut reply = cancelled_request_response(method, params, admitted);
    reply["stopped"] = json!(true);
    reply["error"] = json!(format!("stopped: the person at the app stopped `{label}` while it computed; nothing was applied"));
    if reply.get("errorDetails").is_some() {
        reply["errorDetails"]["message"] = reply["error"].clone();
    }
    reply
}

/// The active design's id and revision for control connections that sent `control.subscribe`
/// (#6985): the window publishes them each frame while one is subscribed, and each such
/// connection waits for them to move, then sends a `design.changed` line.
#[derive(Default)]
pub struct DesignWatch {
    subscribers: AtomicUsize,
    now: Mutex<Option<(String, u64)>>,
    moved: Condvar,
}

/// The app's [`DesignWatch`].
pub static DESIGN_WATCH: DesignWatch = DesignWatch::new();

impl DesignWatch {
    pub const fn new() -> Self {
        DesignWatch { subscribers: AtomicUsize::new(0), now: Mutex::new(None), moved: Condvar::new() }
    }

    fn now(&self) -> MutexGuard<'_, Option<(String, u64)>> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The design as it is now; waiters wake only when it moved. Only the latest is kept, so
    /// changes made faster than a connection sends them go out as one.
    pub fn publish(&self, document_id: &str, revision: u64) {
        let mut now = self.now();
        if now.as_ref().is_some_and(|(id, r)| id == document_id && *r == revision) {
            return;
        }
        *now = Some((document_id.to_string(), revision));
        self.moved.notify_all();
    }

    /// Whether a connection is subscribed: the window publishes only then.
    pub fn subscribed(&self) -> bool {
        self.subscribers.load(Ordering::Relaxed) > 0
    }

    /// Count a subscribed connection until the returned guard is dropped.
    pub fn join(&'static self) -> Subscriber {
        self.subscribers.fetch_add(1, Ordering::Relaxed);
        Subscriber(self)
    }

    /// Wait up to `wait` for the design to differ from `seen`, or for `stop`; the design then
    /// (`None` before anything was published).
    pub fn wait(&self, seen: &(String, u64), stop: &AtomicBool, wait: Duration) -> Option<(String, u64)> {
        let unmoved = |now: &mut Option<(String, u64)>| now.as_ref() == Some(seen) && !stop.load(Ordering::Relaxed);
        let (now, _) = self.moved.wait_timeout_while(self.now(), wait, unmoved).unwrap_or_else(PoisonError::into_inner);
        now.clone()
    }
}

/// A subscribed connection, counted by its [`DesignWatch`] while this lives.
pub struct Subscriber(&'static DesignWatch);

impl Drop for Subscriber {
    fn drop(&mut self) {
        self.0.subscribers.fetch_sub(1, Ordering::Relaxed);
        // Under the lock, so a connection about to wait sees its `stop` set before it does.
        let _now = self.0.now();
        self.0.moved.notify_all();
    }
}

/// Publish the active design for subscribed connections ([`DesignWatch`]). Called at the end of
/// each frame's logic (which runs while the window is hidden too) and of its drawing, so a
/// change made in either goes out in that frame.
pub(crate) fn publish_design(app: &mut SolveApp, watch: &DesignWatch) {
    if watch.subscribed() {
        let revision = app.session.design_revision();
        watch.publish(&app.session.document_id, revision);
    }
}

pub enum Outcome {
    Done(Value),
    Screenshot { path: Option<String> },
}

fn ok(v: Value) -> Outcome {
    Outcome::Done(json!({"ok": true, "result": v}))
}
fn err(e: impl std::fmt::Display) -> Outcome {
    let text = e.to_string();
    let mut reply = json!({"ok": false, "error": text});
    if let Some(reason) = solidcraft_engine::panels::commands::structured_error(&text) {
        reply["panel_error"] = reason;
    }
    Outcome::Done(reply)
}
fn wrap(r: Result<Value, String>) -> Outcome {
    match r {
        Ok(v) => ok(v),
        Err(e) => err(e),
    }
}

/// The design's own Sketches folder (`Visibility::hidden_folders`), which `showSketches` sets.
const SKETCHES_FOLDER: &str = "c0/sketches";

/// The open dialog as `ui.inspect`, `ui.start` and `ui.editFeature` report it: its command, its
/// picks and what OK runs, in the commands' own terms rather than the form's internals (#9087).
fn dialog_state(app: &SolveApp) -> Value {
    let Some(d) = app.dialog.as_ref() else { return Value::Null };
    let runs = crate::dialogs::apply_commands(app, d);
    json!({
        "command": d.command(),
        "title": crate::dialogs::report_title(d),
        "editing": d.editing.map(|(feature, _)| feature),
        "inputs": d.inputs.iter().enumerate().map(|(i, input)| json!({"label": input.label, "items": input.items, "active": i == d.active})).collect::<Vec<_>>(),
        "error": d.error,
        "commands": runs.as_ref().ok().map(|cmds| cmds.iter().map(|(command, params)| json!({"command": command, "params": params})).collect::<Vec<_>>()),
        "waiting": runs.err(),
    })
}

/// The windows open beside the model (#9087), each named by what opens it: the command
/// `ui.start` takes, or the `ui.help` item; a component's Part Properties by the command that
/// reads them.
pub(crate) fn open_windows(app: &SolveApp) -> Vec<&'static str> {
    let properties = app.design_properties.as_ref().map(|d| d.component.is_some());
    [
        (app.params.is_some(), "parameters.change"),
        (properties == Some(false), "document.metadata"),
        (properties == Some(true), "component.metadata"),
        (app.sketch_report.is_some(), "sketch.inspect"),
        (app.bom.is_some(), "assembly.bom"),
        (app.release.is_some(), "file.export_release"),
        (app.part_record.material.is_some(), "component.material.set"),
        (app.part_record.mass.is_some(), "component.mass.set"),
        (app.material_card_review.is_some(), "material.properties.validate"),
        (app.help.about, "about"),
        (app.updater.open, "updates"),
        (app.keymap.open, "shortcuts"),
        (app.crashes.open, "crashes"),
        (app.issue_report.draft.is_some(), "report"),
        (app.messages.open, "messages"),
    ]
    .into_iter()
    .filter_map(|(open, command)| open.then_some(command))
    .collect()
}

/// What a start or an edit opened: the tool, the dialog and the windows. `pending` while it
/// waits for the history to compute first; it opens on a later frame (`ui.inspect` shows it).
fn started(app: &SolveApp) -> Value {
    json!({
        "tool": app.tool.as_ref().map(|t| t.cmd),
        "dialog": dialog_state(app),
        "windows": open_windows(app),
        "pending": app.pending_feature_edit.is_some() || app.start_after_roll.is_some(),
        "status": app.status.as_ref().map(|(text, _, error)| json!({"text": text, "error": error})),
    })
}

/// `UiState` as `ui.inspect` and `ui.set` report it, with the browser's view of the design
/// (kept in the session) under the names the UI state used to give it.
fn ui_state(app: &SolveApp) -> Value {
    let mut u = serde_json::to_value(&app.ui).unwrap_or_default();
    let v = &app.session.visibility;
    if let Some(o) = u.as_object_mut() {
        o.insert("showOrigin".into(), json!(app.origin_shown()));
        o.insert("showSketches".into(), json!(!app.session.folder_hidden(SKETCHES_FOLDER)));
        o.insert("hiddenProfiles".into(), json!(v.hidden_profiles));
        o.insert("shownDims".into(), json!(v.shown_dimensions));
        o.insert("lockedBodies".into(), json!(v.locked_bodies));
    }
    u
}

fn key_from(name: &str) -> Option<egui::Key> {
    egui::Key::from_name(name).or(match name.to_ascii_lowercase().as_str() {
        "enter" | "return" => Some(egui::Key::Enter),
        "esc" | "escape" => Some(egui::Key::Escape),
        "delete" => Some(egui::Key::Delete),
        "space" => Some(egui::Key::Space),
        "tab" => Some(egui::Key::Tab),
        _ => None,
    })
}

/// Run one command as `engine.execute` does: through `app.run`, then the first-body fit and the
/// camera the command asked for.
fn execute(app: &mut SolveApp, id: &str, params: Value) -> Result<Value, String> {
    // One spelling, as the engine resolves it: the id compared below (`engine.commands`,
    // `view.pick`) and the command that runs are the registered one.
    let id = solidcraft_engine::resolve_command_id(id).unwrap_or(id);
    if solidcraft_engine::panels::commands::is_command(id) {
        // No first-body meshing, camera-follow or fit tail for application layout.
        return app.run(id, params);
    }
    // User bindings live in the UI. A bridged agent needs the same key the menus show,
    // including null for a cleared binding; the standalone engine keeps its defaults.
    if id == "engine.commands" {
        let mut commands = app.session.execute(id, &params).map_err(|e| e.to_string())?;
        if let Some(rows) = commands.as_array_mut() {
            for row in rows.iter_mut().filter_map(Value::as_object_mut) {
                let key = row.get("id").and_then(Value::as_str).and_then(|id| crate::keymap::effective(app, id));
                row.insert("shortcut".into(), json!(key));
            }
        }
        return Ok(commands);
    }
    // `view.pick` is answered by the viewport, not the engine: pixels and rays need the
    // window's camera and pick index, and the command must not touch the document, the
    // selection or the undo stack. Intercepted here so `engine.execute` and `engine.batch`
    // (and through them MCP `execute` and `batch`) reach it like any other command.
    if id == "view.pick" {
        return crate::view_pick::pick_command(app, &params);
    }
    let r = app.run(id, params);
    // Update Links in a part edited in place reads the assembly around it too, as its button does.
    if r.is_ok() && is_command(Some(id), "component.update_links") && app.edit_in_place.active.is_some() {
        crate::edit_in_place::refresh(app);
    }
    if r.is_ok()
        && !matches!(
            id,
            "view.fit"
                | "view.home"
                | "view.tool"
                | "view.spin"
                | "view.visual_style"
                | "view.grid"
                | "view.ground_shadow"
                | "view.navigation_bar"
                | "view.next_tab"
                | "view.previous_tab"
                | "view.layout"
                | "view.navigate"
                | "view.ambient_occlusion"
                | "view.perspective"
                | "view.angle_readout"
                | "view.graphics_preset"
                | "view.history_layout"
                | "timeline.play"
                | "browser.expand_all"
                | "browser.collapse_all"
        )
        && !id.starts_with("settings.")
        && app.session.active_sketch.is_none()
        // Cheap test first: placing the world (`world_state`) after every step of a batch in a
        // design with components placed every component's bodies again once per step.
        && app.session.undo.len() <= 2
        && crate::open_meshing::session_world(&app.session).bodies.len() == 1
    {
        app.fit_view();
    }
    // After the first-body fit, so a camera the command asked for (`view.apply`) wins.
    app.follow_view_request(false);
    r
}

/// A batch step's command id.
fn command(step: &Value) -> Option<&str> {
    step.get("command").or_else(|| step.get("id")).and_then(Value::as_str)
}

/// Execute falls back to a string id when command is not a string. Batch intentionally
/// selects the first present value instead; its resolver above must keep that old behaviour.
pub(crate) fn execute_command(envelope: &Value) -> Option<&str> {
    envelope.get("command").and_then(Value::as_str).or_else(|| envelope.get("id").and_then(Value::as_str))
}

/// Most steps in one `engine.batch` (as in the MCP `batch` tool).
const MAX_BATCH: usize = 10_000;

/// Commands that load a file: through `engine.execute` they go to the app's file loader
/// (`file_load::control`: off the window thread, with progress and Cancel), which a batch would
/// bypass.
const LOADS_A_FILE: [&str; 4] = ["doc.open", "file.insert_step", "file.insert_mesh", "pointcloud.insert"];

/// Edit in Place, Finish Edit and the next or previous tab go to another design's tab: a batch's
/// rollback, or a script's later steps, would land in the wrong design.
const SWITCHES_DESIGN: [&str; 4] = ["component.edit_in_place", "component.finish_edit", "view.next_tab", "view.previous_tab"];

/// `command` names the command `id`, in any of the spellings the engine takes.
fn is_command(command: Option<&str>, id: &str) -> bool {
    command.and_then(solidcraft_engine::find_command).is_some_and(|spec| spec.id == id)
}

/// The command of `step` when it goes to another design's tab.
fn switches_design(step: &Value) -> Option<&'static str> {
    SWITCHES_DESIGN.into_iter().find(|id| is_command(command(step), id))
}

/// Why `engine.batch` refuses these steps before running any: a step loads a file or switches
/// to another design (send such steps one by one).
pub(crate) fn batch_refusal(steps: &[Value]) -> Option<String> {
    if let Some((i, c)) = steps.iter().enumerate().find_map(|(i, step)| switches_design(step).map(|c| (i, c))) {
        return Some(format!("engine.batch unavailable: step {i} ({c}) switches to another design"));
    }
    let (i, c) = steps.iter().enumerate().find_map(|(i, step)| command(step).filter(|c| LOADS_A_FILE.contains(c)).map(|c| (i, c)))?;
    Some(format!("engine.batch unavailable: step {i} ({c}) loads a file"))
}

/// A batch step's command id (the agent cursor points at its toolbar button).
pub(crate) fn batch_step_command(step: &Value) -> Option<&str> {
    command(step)
}

/// `engine.batch {commands, rollback?, timings?, profile?}`: the steps in one request, so in one
/// frame (#743). With `timings` the reply adds each step's time and `total_ms`, with `profile`
/// each step's kernel share too (`solidcraft_engine::timing`, #1833). Each
/// step runs as `engine.execute` runs it; the first failure stops the batch and, with
/// `rollback` (the default), the design goes back to its checkpoint. Step failures are part of
/// the reply; refusals (`engine.batch unavailable: …`) come before anything runs, so the client
/// can send the steps one by one instead.
/// A conservative exact allowlist of audited document-local commands for controlled batches.
/// Unknown commands, aliases resolving to anything else, file/import/link reads, external renders
/// and network-capable commands are refused before any step.
const CONTROLLED_BATCH_COMMANDS: &[&str] = &[
    "parameters.add",
    "parameters.change",
    "parameters.comment",
    "parameters.delete",
    "parameters.favorite",
    "parameters.graph",
    "parameters.list",
    "parameters.move",
    "parameters.rename",
    "parameters.users",
    "sketch.create",
    "sketch.line",
    "sketch.point",
    "sketch.finish",
    "solid.box",
    "solid.sphere",
    "solid.cylinder",
    "solid.cone",
    "solid.torus",
    "solid.extrude",
    "solid.revolve",
    "document.inspect",
    "engine.commands",
];

fn controlled_batch_step_allowed(step: &Value) -> bool {
    let Some(id) = command(step) else { return false };
    let Some(spec) = solidcraft_engine::find_command(id) else { return false };
    CONTROLLED_BATCH_COMMANDS.contains(&spec.id)
}

/// A step a controlled batch may not hold.
fn batch_steps_refusal(steps: &[Value]) -> Option<Refusal> {
    if steps.iter().any(|step| !controlled_batch_step_allowed(step)) {
        return Some(Refusal::new(
            RefusalCode::UnsafeToStart,
            "this batch step can have an external or non-rollbackable effect; run it separately",
        ));
    }
    steps
        .iter()
        .any(|step| command(step).is_some_and(solidcraft_engine::panels::commands::is_command))
        .then(|| Refusal::new(RefusalCode::UnsafeToStart, "controlled batches cannot mix panel steps"))
}

/// Whether the local authorization left is too short for every step of a controlled batch.
fn batch_time_refusal(app: &SolveApp, steps: &[Value], req: &ControlRequest) -> Option<Refusal> {
    let step_bound = required_bound(app, req).ok()?;
    let total = batch_bound(step_bound, steps.len());
    let remaining = req.deadline.as_ref().and_then(|deadline| deadline.remaining(local_now()));
    remaining.is_none_or(|remaining| remaining < total).then(|| {
        Refusal::new(RefusalCode::UnsafeToStart, "the remaining local authorization is shorter than the batch's safe-stop bound")
    })
}

/// Apply a controlled `engine.batch` with a verified per-step bound and the local deadline
/// checked before every step. A stop before the next step is reported truthfully.
fn controlled_batch(app: &mut SolveApp, steps: &[Value], p: &Value, req: &ControlRequest, admission: &Admission) -> Outcome {
    if let Some(refusal) = batch_steps_refusal(steps) {
        req.local_no_effect.store(true, Ordering::Relaxed);
        return admission_refusal(&refusal);
    }
    if let Some(why) = batch_refusal(steps) {
        req.local_no_effect.store(true, Ordering::Relaxed);
        return err(why);
    }
    if let Some(refusal) = solidcraft_engine::batch_preflight::check(steps, app.session.param_check, &["view.pick"]) {
        req.local_no_effect.store(true, Ordering::Relaxed);
        return ok(refusal.reply(steps.len()));
    }
    let step_bound = match required_bound(app, req) {
        Ok(bound) => bound,
        Err(refusal) => {
            req.local_no_effect.store(true, Ordering::Relaxed);
            return admission_refusal(&refusal);
        }
    };
    if let Some(refusal) = batch_time_refusal(app, steps, req) {
        req.local_no_effect.store(true, Ordering::Relaxed);
        return admission_refusal(&refusal);
    }
    let deadline = req.deadline.as_ref();
    let rollback = p.get("rollback").and_then(Value::as_bool).unwrap_or(true);
    let policy = if rollback { CheckpointPolicy::Required } else { CheckpointPolicy::BestEffort };
    let mut gate = |_app: &mut SolveApp, index: usize| -> Result<(), String> {
        if let Some(refusal) = local_deadline_refusal(req) {
            return Err(refusal.message);
        }
        let Some(remaining) = deadline.and_then(|deadline| deadline.remaining(local_now())) else { return Err("the local authorization expired".into()) };
        let left = steps.len().saturating_sub(index);
        let needed = batch_bound(step_bound, left);
        if remaining < needed {
            return Err("the remaining local authorization is shorter than the steps left to run".into());
        }
        Ok(())
    };
    let before_stamp = app.session.document_stamp();
    let reply = run_document_steps_gated(app, steps, p, execute_batch_step, SolveApp::run, policy, Some(&mut gate));
    let completed = reply.get("completed").and_then(Value::as_u64).unwrap_or(0);
    let rolled_back = reply.get("rolled_back").and_then(Value::as_bool).unwrap_or(false);
    let failed = reply.get("failed").is_some();
    let stopped = reply.get("stopped").and_then(Value::as_bool).unwrap_or(false);
    let after_stamp = app.session.document_stamp();
    if failed || stopped {
        if rolled_back || completed == 0 {
            req.local_no_effect.store(true, Ordering::Relaxed);
        } else if before_stamp.document_id != after_stamp.document_id {
            req.local_unknown_effect.store(true, Ordering::Relaxed);
        } else if before_stamp.revision == after_stamp.revision {
            req.local_no_effect.store(true, Ordering::Relaxed);
        } else {
            req.local_unknown_effect.store(true, Ordering::Relaxed);
        }
    }
    let _ = admission;
    ok(reply)
}

fn batch(app: &mut SolveApp, p: &Value, guarded: bool, req: &ControlRequest, admission: &Admission) -> Outcome {
    let Some(steps) = p.get("commands").and_then(Value::as_array).filter(|s| s.len() <= MAX_BATCH) else {
        req.local_no_effect.store(true, Ordering::Relaxed);
        return err(format!("engine.batch: commands must be an array of at most {MAX_BATCH} steps"));
    };
    let controlled = !free_entry(req.entry) && req.helper.is_none();
    if controlled {
        return controlled_batch(app, steps, p, req, admission);
    }
    let panels = steps.iter().filter(|step| command(step).is_some_and(solidcraft_engine::panels::commands::is_command)).count();
    if panels > 0 {
        if let Some(why) = batch_refusal(steps) {
            return err(why);
        }
        if let Some(refusal) = solidcraft_engine::batch_preflight::check(steps, app.session.param_check, &["view.pick"]) {
            return ok(refusal.reply(steps.len()));
        }
        let rollback = p.get("rollback").and_then(Value::as_bool).unwrap_or(true);
        if rollback {
            if panels != steps.len() {
                return err(solidcraft_engine::panels::commands::error_text(solidcraft_engine::panels::error(
                    solidcraft_engine::panels::Rule::Capability,
                    "atomic mixed document/layout batches are unavailable; use rollback:false or separate transactions",
                )));
            }
            return wrap(app.run_panel_batch(steps).map_err(solidcraft_engine::panels::commands::error_text));
        }
        // Explicit sequential mode has per-command atomicity and no document
        // checkpoint; previous application changes are truthfully retained.
        let mut results = Vec::new();
        for (i, step) in steps.iter().enumerate() {
            let result = command(step)
                .ok_or_else(|| "missing command".to_string())
                .and_then(|id| execute(app, id, step.get("params").cloned().filter(|p| !p.is_null()).unwrap_or(json!({}))));
            match result {
                Ok(result) => results.push(result),
                Err(error) => return ok(solidcraft_engine::panels::commands::sequential_failure(i, command(step), error, results)),
            }
        }
        return ok(json!({"completed":results.len(),"results":results,"undone":0}));
    }
    // (With the agent cursor shown, the pointer has already acted out a short summary of the
    // batch: `agent_cursor::intercept`.)
    if let Some(why) = batch_refusal(steps) {
        return err(why);
    }
    // A step the batch would refuse at its turn refuses it now, before anything runs (#5853).
    if let Some(refusal) = solidcraft_engine::batch_preflight::check(steps, app.session.param_check, &["view.pick"]) {
        return ok(refusal.reply(steps.len()));
    }
    let checkpoint_policy = if guarded { CheckpointPolicy::Required } else { CheckpointPolicy::BestEffort };
    ok(run_document_steps(app, steps, p, execute, SolveApp::run, checkpoint_policy))
}

/// A request from an MCP server carries the folders its agent may use (`allow_paths`); every
/// file the request reaches must lie inside them (docs/mcp.md). `None`: it names none.
pub fn request_scope(app: &SolveApp, params: &Value) -> Result<Option<vfs::PathScope>, String> {
    let Some(allowed) = params.get("allow_paths") else { return Ok(None) };
    let folders = |v: &Value| v.as_array().and_then(|a| a.iter().map(|r| r.as_str().map(std::path::PathBuf::from)).collect::<Option<Vec<_>>>());
    let Some(roots) = folders(allowed) else {
        return Err("`allow_paths` must be a list of folders".into());
    };
    // The folders the agent opened or saved a design in (#7181), judged as the open design's is.
    let designs = match params.get("design_folders") {
        None => Vec::new(),
        Some(v) => folders(v)
            .filter(|d| d.len() <= vfs::MAX_DESIGN_FOLDERS)
            .ok_or_else(|| format!("`design_folders` must be a list of at most {} folders", vfs::MAX_DESIGN_FOLDERS))?,
    };
    // Plus the app's own recovery folder and, when it is a safe one, the open design's folder.
    let roots = roots.into_iter().chain(solidcraft_engine::recovery::default_dir());
    let scope = designs.iter().fold(vfs::PathScope::new(roots), |s, d| s.with_design_folder(d));
    Ok(Some(scope.with_design(app.session.path.as_deref())))
}

/// What a picture of the view shows: the model as the window shows it (theme and colour vision
/// mode, the section the viewport shows: an open Section Analysis dialog's preview, a sketch's
/// Slice), with the grid and the origin's axes as `guides` says.
pub(crate) fn view_scene(app: &SolveApp, guides: solidcraft_engine::view::Guides) -> Result<solidcraft_engine::render::Scene, String> {
    scene_from(app, &app.cam, guides)
}

/// [`view_scene`] seen from `cam`.
fn scene_from(app: &SolveApp, cam: &Camera, guides: solidcraft_engine::view::Guides) -> Result<solidcraft_engine::render::Scene, String> {
    let mut palette = crate::viewport::scene_palette(app.viewport_dark(), app.preferences.color_vision);
    // The view's own background colour (#7688).
    if let Some([r, g, b]) = app.preferences.viewport_background {
        palette.background = (solidcraft_engine::render::Rgb(r, g, b), solidcraft_engine::render::Rgb(r, g, b));
    }
    let mut scene = solidcraft_engine::view::scene_with_thread_markings(
        &app.session,
        cam,
        crate::viewport::section_plane(app),
        solidcraft_engine::view::world_curve_parts,
        &palette,
        guides,
        app.preferences.cosmetic_threads,
    )
    .map_err(|e| e.to_string())?;
    scene.plain_cap = !crate::viewport::section_hatch(app);
    if app.preferences.section_hatch == crate::prefs::SectionHatch::One {
        scene.part_hatch = None;
    }
    Ok(scene)
}

/// The grid and the origin's axes as the window shows them (the Grid and Origin switches).
pub(crate) fn window_guides(app: &SolveApp) -> solidcraft_engine::view::Guides {
    solidcraft_engine::view::Guides {
        grid: (app.session.active_sketch.is_some() || app.ui.show_grid) && !crate::viewport::active_view(app).hide_grid,
        axes: app.origin_visible(),
    }
}

/// A picture of the view as the window shows it, RGBA, drawn on the GPU with the viewport's
/// pipelines (the renderer the app installs).
pub(crate) fn view_rgba(app: &SolveApp, w: u32, h: u32) -> Result<Vec<u8>, String> {
    camera_rgba(app, &app.cam, w, h)
}

/// [`view_rgba`] as PNG.
pub fn view_png(app: &SolveApp, w: u32, h: u32) -> Result<Vec<u8>, String> {
    let rgba = view_rgba(app, w, h)?;
    solidcraft_engine::render::png(w as usize, h as usize, rgba).ok_or_else(|| "PNG encoding failed".to_string())
}

/// A picture of the whole design: [`view_png`] from the view's camera fitted to everything shown
/// (its direction kept, as Fit frames it). The view's own camera does not move.
pub fn whole_design_png(app: &SolveApp, w: u32, h: u32) -> Result<Vec<u8>, String> {
    let rgba = camera_rgba(app, &whole_design_camera(app, w, h), w, h)?;
    solidcraft_engine::render::png(w as usize, h as usize, rgba).ok_or_else(|| "PNG encoding failed".to_string())
}

/// The camera of [`whole_design_png`] for a picture `w` × `h`; the view's camera when there is
/// nothing to fit.
pub(crate) fn whole_design_camera(app: &SolveApp, w: u32, h: u32) -> Camera {
    let mut cam = app.cam;
    cam.fit_aspect(&crate::viewport::view_bounds(app), f64::from(w) / f64::from(h.max(1)));
    cam
}

/// [`view_rgba`] seen from `cam`.
fn camera_rgba(app: &SolveApp, cam: &Camera, w: u32, h: u32) -> Result<Vec<u8>, String> {
    solidcraft_engine::capture::rgba(&scene_from(app, cam, window_guides(app))?, cam, w, h).map(|p| p.rgba)
}

pub fn handle(app: &mut SolveApp, ctx: &egui::Context, req: &mut ControlRequest) -> Outcome {
    let admission = match prepare_request(app, req) {
        Ok(admission) => admission,
        Err(out) => return out,
    };
    let out = crate::agent_chat::with_tool_request(app, req.chat_turn.as_ref(), |app| handle_request(app, ctx, req, &admission));
    finish_request(app, req, &admission, out)
}

fn prepare_request(app: &mut SolveApp, req: &mut ControlRequest) -> Result<Admission, Outcome> {
    req.local_no_effect.store(false, Ordering::Relaxed);
    req.local_unknown_effect.store(false, Ordering::Relaxed);
    // Apply the unbound-save hold before any classified entry can run.
    if (free_entry(req.entry) || entry_capability(req.entry).is_some())
        && !chat_turn_cancelled(req.chat_turn.as_deref())
        && let Some(reply) = hold_unbound_save(app, req)
    {
        return Err(Outcome::Done(reply));
    }
    if let Some(refusal) = predispatch_refusal(req) {
        release_unstarted_with(app, req, refusal.code);
        return Err(admission_refusal(&refusal));
    }
    if chat_turn_cancelled(req.chat_turn.as_deref()) {
        release_unstarted_with(app, req, RefusalCode::UnsafeToStart);
        return Err(Outcome::Done(cancelled_request_response(&req.method, &req.params, req.guarded.is_some())));
    }
    // The Text-to-CAD task narrows the existing gate before a request can reach it.
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(reason) = crate::agent_chat::task_runtime::before_tool(app, &req.method, &req.params, req.chat_turn.as_ref()) {
        release_unstarted_with(app, req, RefusalCode::UnsafeToStart);
        return Err(Outcome::Done(json!({"ok": false, "error": format!("refused by the host task: {reason}")})));
    }
    let admission = match admit_once(app, req) {
        Ok(admission) => admission,
        Err(refusal) => return Err(admission_refusal(&refusal)),
    };
    if let Some(refusal) = local_deadline_refusal(req) {
        release_unstarted_with(app, req, refusal.code);
        return Err(admission_refusal(&refusal));
    }
    // The host marks the actual dispatch boundary. Nothing reads this flag from request parameters.
    req.work_started.store(true, Ordering::Relaxed);
    Ok(admission)
}

/// Whether the agent's preview can carry this request on its copy of the design: a free entry or
/// a classified local entry whose local authorization passes. Unclassified entries stay refused.
pub(crate) fn preview_carries(req: &ControlRequest) -> bool {
    free_entry(req.entry) || (entry_capability(req.entry).is_some() && helper_refusal(req).is_none())
}

/// The checks of [`handle`] before a controlled request starts on the preview's copy, and its
/// start mark. `Err`: the refusal to answer; nothing ran.
pub(crate) fn prepare_preview(app: &mut SolveApp, req: &mut ControlRequest) -> Result<(), Value> {
    let answer = |out: Outcome| match out {
        Outcome::Done(reply) => reply,
        Outcome::Screenshot { .. } => admission_refusal_json(&Refusal::new(RefusalCode::UnsafeToStart, "a preview draws no picture")),
    };
    let _admission = prepare_request(app, req).map_err(answer)?;
    if req.method == "engine.batch"
        && req.helper.is_none()
        && !free_entry(req.entry)
        && let Some(steps) = req.params.get("commands").and_then(Value::as_array)
        && let Some(refusal) = batch_steps_refusal(steps).or_else(|| batch_time_refusal(app, steps, req))
    {
        discard_preview(req);
        return Err(admission_refusal_json(&refusal));
    }
    Ok(())
}

/// The commit point of a controlled request that ran on the preview's copy. `false`: its local
/// authorization no longer holds, so the caller puts the copy back as it was before the request.
pub(crate) fn finish_preview(_app: &mut SolveApp, req: &ControlRequest, reply: Value) -> (Value, bool) {
    if let Some(refusal) = local_deadline_refusal(req) {
        return (admission_refusal_json(&refusal), false);
    }
    (reply, true)
}

/// A request that started on the preview's copy and whose work is dropped (stopped, its turn
/// ended, or the copy lost): local admissions hold no server state, so there is nothing to release.
pub(crate) fn discard_preview(_req: &ControlRequest) {}

fn finish_request(app: &mut SolveApp, req: &ControlRequest, _admission: &Admission, out: Outcome) -> Outcome {
    if let Some(refusal) = local_deadline_refusal(req) {
        return Outcome::Done(admission_refusal_json(&refusal));
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Outcome::Done(reply) = &out {
        crate::agent_chat::task_runtime::after_tool(app, &req.method, &req.params, reply, req.chat_turn.as_ref());
    }
    out
}

fn handle_request(app: &mut SolveApp, ctx: &egui::Context, req: &ControlRequest, admission: &Admission) -> Outcome {
    let guarded = match crate::execution_guard::check_application(app, req) {
        Ok(stamp) => stamp.is_some(),
        Err(error) => {
            // The guard runs before any command applies; its refusal is host-known no-effect.
            req.local_no_effect.store(true, Ordering::Relaxed);
            return Outcome::Done(crate::execution_guard::refusal_json(&error));
        }
    };
    let out = dispatch_request(app, ctx, req, guarded, admission);
    if guarded { crate::execution_guard::stamp_outcome(app, out) } else { out }
}

fn dispatch_request(app: &mut SolveApp, ctx: &egui::Context, req: &ControlRequest, guarded: bool, admission: &Admission) -> Outcome {
    let level = match request_param_check(&req.method, &req.params) {
        Ok(level) => level,
        Err(e) => {
            req.local_no_effect.store(true, Ordering::Relaxed);
            return err(e);
        }
    };
    let scope = match request_scope(app, &req.params) {
        Ok(scope) => scope,
        Err(e) => {
            req.local_no_effect.store(true, Ordering::Relaxed);
            return err(e);
        }
    };
    if scope.is_none() && level.is_none() && !guarded {
        return dispatch(app, ctx, &req.method, &req.params, false, req, admission);
    }
    let mut p = req.params.clone();
    if let Some(o) = p.as_object_mut() {
        o.remove("allow_paths");
        o.remove("design_folders");
        o.remove("param_check");
        o.remove("expectedDocument");
    }
    let run = |app: &mut SolveApp| match level {
        Some(level) => dispatch_checked(app, ctx, &req.method, &p, level, guarded, &req.local_no_effect, req, admission),
        None => dispatch(app, ctx, &req.method, &p, guarded, req, admission),
    };
    match scope {
        Some(scope) => vfs::scoped(Some(scope), || run(app)),
        None => run(app),
    }
}

/// The request's `param_check` (#9184): how the commands of an `engine.execute`, `engine.batch`
/// or `engine.script` are checked against their contracts, whatever the app's own session level;
/// `None` when it names none (other methods ignore the field).
pub(crate) fn request_param_check(method: &str, params: &Value) -> Result<Option<ParamCheck>, String> {
    if !matches!(method, "engine.execute" | "command" | "engine.batch" | "engine.script") {
        return Ok(None);
    }
    match params.get("param_check") {
        None => Ok(None),
        Some(v) => v.as_str().and_then(ParamCheck::parse).map(Some).ok_or_else(|| "`param_check` must be off, warn or strict".to_string()),
    }
}

/// `dispatch` of an `engine.execute`, `engine.batch` or `engine.script` with its commands checked
/// at `level`, echoed in the reply as `param_check`, so a client can tell an app that checked
/// from an older one that ignored the field. The session goes back to its own level afterwards.
fn dispatch_checked(
    app: &mut SolveApp,
    ctx: &egui::Context,
    method: &str,
    p: &Value,
    level: ParamCheck,
    guarded: bool,
    no_effect: &AtomicBool,
    req: &ControlRequest,
    admission: &Admission,
) -> Outcome {
    // A strict contract refusal is host-known validation that runs before the command applies.
    if level == ParamCheck::Strict
        && matches!(method, "engine.execute" | "command")
        && let Some(id) = command(p)
        && let Some(spec) = solidcraft_engine::find_command(id)
        && !solidcraft_engine::panels::commands::is_command(spec.id)
        && let Some(first) = solidcraft_engine::schema::issues(spec.id, p.get("params").unwrap_or(&Value::Null)).first()
    {
        no_effect.store(true, Ordering::Relaxed);
        let mut out = err(solidcraft_engine::params::bad(spec.id, first.message.as_str()));
        if let Outcome::Done(Value::Object(o)) = &mut out {
            o.insert("param_check".into(), json!(level.name()));
        }
        return out;
    }
    let mut out = if switches_design(p).is_some() {
        switch_checked(app, ctx, method, p, level, guarded, no_effect, req, admission)
    } else {
        let own = app.session.param_check;
        app.session.param_check = level;
        let out = dispatch(app, ctx, method, p, guarded, req, admission);
        app.session.param_check = own;
        out
    };
    if let Outcome::Done(Value::Object(o)) = &mut out {
        o.insert("param_check".into(), json!(level.name()));
    }
    out
}

/// A command that switches to another design, checked at `level` before it runs: it runs at the
/// app's own level, since the session it leaves and the one it brings in each keep theirs.
fn switch_checked(
    app: &mut SolveApp,
    ctx: &egui::Context,
    method: &str,
    p: &Value,
    level: ParamCheck,
    guarded: bool,
    no_effect: &AtomicBool,
    req: &ControlRequest,
    admission: &Admission,
) -> Outcome {
    let id = command(p).unwrap_or_default();
    let issues: Vec<String> = solidcraft_engine::schema::issues(id, p.get("params").unwrap_or(&Value::Null)).into_iter().map(|i| i.message).collect();
    if level == ParamCheck::Strict
        && let Some(first) = issues.first()
    {
        no_effect.store(true, Ordering::Relaxed);
        return err(solidcraft_engine::params::bad(id, first.as_str()));
    }
    let mut out = dispatch(app, ctx, method, p, guarded, req, admission);
    if level == ParamCheck::Warn
        && !issues.is_empty()
        && let Outcome::Done(v) = &mut out
        && let Some(o) = v.get_mut("result").and_then(Value::as_object_mut)
    {
        o.insert("param_warnings".into(), json!(issues));
    }
    out
}

fn dispatch(app: &mut SolveApp, ctx: &egui::Context, method: &str, p: &Value, guarded: bool, req: &ControlRequest, admission: &Admission) -> Outcome {
    crate::render_workspace::sync_backend(app);
    let s = |k: &str| p.get(k).and_then(Value::as_str);
    let f = |k: &str| p.get(k).and_then(Value::as_f64).filter(|x| x.is_finite());
    let b = |k: &str| p.get(k).and_then(Value::as_bool).unwrap_or(false);
    match method {
        "ui.blur" => {
            // Internal rendering harness; deliberately no saved preference or product UI.
            let radius = if let Some(radius) = p.get("radius_px") {
                let Some(radius) = radius.as_f64().filter(|v| v.is_finite() && (0.0..=60.0).contains(v)) else {
                    return err("radius_px must be finite and between 0 and 60");
                };
                Some(radius as f32)
            } else {
                None
            };
            let alpha = if let Some(alpha) = p.get("surface_alpha") {
                let alpha = if alpha.is_null() {
                    None
                } else {
                    let Some(alpha) = alpha.as_f64().filter(|v| v.is_finite() && (0.0..=1.0).contains(v)) else {
                        return err("surface_alpha must be null or between 0 and 1");
                    };
                    Some((alpha * 255.0).round() as u8)
                };
                Some(alpha)
            } else {
                None
            };
            // Explicit, labelled evidence fixtures only. They can force a failure, never fake
            // real renderer support. All validation precedes mutation, including old fields.
            let fixture = if let Some(fixture) = p.get("fixture") {
                let Some(fixture) =
                    fixture.as_str().filter(|s| matches!(*s, "clear" | "gpu-software" | "reduce-transparency" | "web-unsupported" | "guard-60"))
                else {
                    return err("unknown blur evidence fixture");
                };
                Some(fixture)
            } else {
                None
            };
            if let Some(radius) = radius {
                if let Err(error) = app.blur.set_radius(radius) {
                    return err(error);
                }
                app.blur_session.harness_radius = Some(radius);
                ctx.request_repaint();
            }
            if let Some(alpha) = alpha {
                app.blur.set_surface_alpha(alpha);
                ctx.request_repaint();
            }
            if let Some(fixture) = fixture {
                match fixture {
                    "clear" => {
                        app.blur_session.harness_unavailable = None;
                        app.blur_session.harness_radius = None;
                        app.blur_session.evidence_fixture = None;
                    }
                    "gpu-software" => {
                        app.blur_session.harness_unavailable = Some("prefs.blur_software");
                        app.blur_session.evidence_fixture = Some("gpu-software");
                    }
                    "reduce-transparency" => {
                        app.blur_session.harness_unavailable = Some("prefs.blur_reduce_transparency");
                        app.blur_session.evidence_fixture = Some("reduce-transparency");
                    }
                    "web-unsupported" => {
                        app.blur_session.harness_unavailable = Some("prefs.blur_web");
                        app.blur_session.evidence_fixture = Some("web-unsupported");
                    }
                    "guard-60" => {
                        let radius = app.blur.radius();
                        for _ in 0..60 {
                            app.blur_session.guard.observe(radius, 23.0, true);
                        }
                        app.blur_session.evidence_fixture = Some("guard-60");
                    }
                    _ => {}
                }
                ctx.request_repaint();
            }
            let availability = crate::prefs::blur_availability(app);
            let reason = match availability {
                crate::theme_options::Availability::Unavailable(reason) => Some(app.tr(reason)),
                crate::theme_options::Availability::Available => None,
            };
            ok(
                json!({"radius_px":app.blur.radius(), "max_radius_px":60, "capability":app.blur.capability_for(ctx.viewport_id()), "counters":app.blur.counters(),
                    "available": availability == crate::theme_options::Availability::Available, "reason": reason,
                    "evidence_fixture": app.blur_session.evidence_fixture,
                    "guard": {"tier_cap": app.blur_session.guard.cap, "streak": app.blur_session.guard.streak,
                        "notice": app.blur_session.guard.notice, "opted_out": app.blur_session.guard.opted_out}}),
            )
        }
        "ui.status_fixture" => wrap(crate::viewport_status_fixture::control(app, p)),
        "ui.workspace" => {
            if let Some(workspace) = s("workspace") {
                if !matches!(workspace, "design" | "render") {
                    return err("workspace must be design or render");
                }
                if let Err(e) = crate::render_workspace::enter(app, workspace == "render") {
                    return err(e);
                }
            }
            ok(json!({"workspace":if crate::render_workspace::active(app) {"render"} else {"design"}}))
        }
        "engine.execute" | "command" => {
            let Some(id) = execute_command(p) else { return err("missing `command`") };
            wrap(execute(app, id, p.get("params").cloned().filter(|v| !v.is_null()).unwrap_or(json!({}))))
        }
        #[cfg(not(target_arch = "wasm32"))]
        "agent.task.revalidate" => wrap(crate::agent_chat::task_runtime::revalidate(app)),
        "engine.batch" => batch(app, p, guarded, req, admission),
        "ui.agent_cursor" => {
            let s = &mut app.ui.agent_cursor;
            if let Some(v) = p.get("show").and_then(Value::as_bool) {
                s.show = v;
            }
            if let Some(v) = p.get("follow_camera").and_then(Value::as_bool) {
                s.follow_camera = v;
            }
            if let Some(v) = p.get("speed") {
                match crate::agent_cursor::Speed::from_value(v) {
                    Some(sp) => s.speed = sp,
                    None => return err("speed must be a number from 1 to 5, or \"instant\""),
                }
            }
            ok(json!(app.ui.agent_cursor))
        }
        "engine.script" => {
            let steps = p.as_array().or_else(|| p.get("commands").and_then(Value::as_array));
            if let Some(c) = steps.and_then(|steps| steps.iter().find_map(switches_design)) {
                return err(format!("engine.script unavailable: {c} switches to another design (send it on its own)"));
            }
            if let Some(steps) =
                steps.filter(|steps| steps.iter().any(|step| command(step).is_some_and(solidcraft_engine::panels::commands::is_command)))
            {
                if steps.len() > 100_000 {
                    return err("script too long");
                }
                let mut results = Vec::new();
                for (i, step) in steps.iter().enumerate() {
                    let result = command(step)
                        .ok_or_else(|| "missing command".to_string())
                        .and_then(|id| execute(app, id, step.get("params").cloned().filter(|p| !p.is_null()).unwrap_or(json!({}))));
                    match result {
                        Ok(result) => results.push(result),
                        Err(error) => {
                            let mut reply = json!({"ok":false,"error":error,"step":i + 1});
                            if let Some(reason) = solidcraft_engine::panels::commands::structured_error(&error) {
                                reply["panel_error"] = reason;
                            }
                            return Outcome::Done(reply);
                        }
                    }
                }
                return ok(json!(results));
            }
            let mut replaced = false;
            // The immutable script is checked above. Keep the check on the actual Engine step
            // as well, including steps the native script runner resolves itself.
            let previous = app.session.command_check();
            let downstream = previous.clone();
            app.session.set_command_check(Some(Arc::new(move |id, params, session| {
                if let Some(reason) = crate::save_job::destination_refusal(session, id, params) {
                    return Err(crate::i18n::format(reason, &[]));
                }
                downstream.as_ref().map_or(Ok(()), |check| check(id, params, session))
            })));
            let r = app
                .session
                .run_script_each(p, &mut |i, _| {
                    let id = steps.and_then(|steps| steps.get(i)).and_then(command).and_then(solidcraft_engine::find_command).map(|spec| spec.id);
                    replaced |= matches!(id, Some("file.new" | "doc.open" | "doc.recover"));
                })
                .map(|v| json!(v))
                .map_err(|e| e.to_string());
            app.session.set_command_check(previous);
            // A successful replacement still happened if a later script step failed.
            if replaced {
                crate::documents::reset_chat(app);
                app.edit_in_place.active = None;
            }
            app.follow_view_request(false);
            wrap(r)
        }
        "engine.commands" => wrap(execute(app, "engine.commands", json!({}))),
        "document.inspect" => wrap(app.session.execute("document.inspect", p).map_err(|e| e.to_string())),
        "document.revision" => wrap(app.session.execute("document.revision", p).map_err(|e| e.to_string())),
        // A host that keeps the files itself (an editing embed, #8517).
        "document.export" => wrap(crate::documents::export(app)),
        "document.import" => wrap(crate::documents::import(app, p)),
        "document.saved" => wrap(crate::documents::saved(app, p)),
        // The connection already counts as subscribed (`DesignWatch::join`), and its events start
        // from this answer: published first, so no event repeats it and none older follows.
        "control.subscribe" => {
            let revision = app.session.design_revision();
            DESIGN_WATCH.publish(&app.session.document_id, revision);
            ok(json!({"document_id": app.session.document_id, "revision": revision}))
        }
        // Free helper reads the tools layer makes: this window runs its queued requests one at
        // a time, so none is left running behind a helper answered here.
        "control.running" => ok(json!({"running": []})),
        "control.pending" => ok(json!({"pending": null})),
        "ui.messages" => ok(crate::messages::control(app, p)),
        "ui.inspect" => ok(json!({
            "assistant": crate::agent_chat::inspect(app),
            "render": crate::render_workspace::inspect_state(app),
            "ui": ui_state(app),
            "visibility": app.session.visibility,
            "viewport": app.viewport.rect.map(|r| json!([r.left(), r.top(), r.width(), r.height()])),
            "camera": app.cam,
            "tool": app.tool.as_ref().map(|t| t.cmd),
            "dialog": dialog_state(app),
            "windows": open_windows(app),
            "status": app.status.as_ref().map(|(text, _, error)| json!({"text": text, "error": error})),
            "hover": app.viewport.hover,
            "renderer": if app.viewport.gpu.is_some() { "gpu" } else { "cpu" },
            "frame_ms": app.frame_ms,
            // The gaps between recent frames, so a caller can tell a slow frame from a frame
            // the event loop never asked for (100 ms apart is not 10 FPS of work).
            "frame_gaps_ms": app.frame_clock.gaps().map(|ms| (ms * 1000.0).round() / 1000.0).collect::<Vec<_>>(),
            "draw": app.viewport.draw_stats.as_ref().and_then(|s| s.lock().ok().map(|d| json!({
                "draw_calls": d.draw_calls, "triangles": d.triangles, "line_segments": d.line_segments, "supersampled": d.supersampled,
            }))),
            "adapter": app.viewport.adapter,
            "file_busy": app.file_load.busy(),
            "file_picker_busy": app.file_picker_busy(),
            "file_dialog_open": app.file_picker_busy(),
            "build_ms": app.viewport.build_ms,
            "display_lod": app.viewport.lod.lock().map(|l| serde_json::to_value(&l.stats).unwrap_or_default()).unwrap_or_default(),
            "preview": {"active": app.preview.active, "busy": app.preview.busy, "error": app.preview.error, "ms": app.preview.ms, "replaced": app.preview.replaced},
            "home": app.home.open,
            "recent_thumbnails_ready": app.home.ready_recents(),
            "sample_thumbnails_ready": app.home.ready_samples(),
            "documents": app.docs.count(),
            "quit_requested": app.quit_requested,
            "quitting": app.docs.quitting.is_some(),
        })),
        "ui.file" => {
            let Some(path) = s("path") else { return err("path is required") };
            if p.get("insert").and_then(Value::as_bool).unwrap_or(false) {
                app.insert_path_async(path);
            } else {
                app.open_path_async(path);
            }
            ok(json!({"busy": app.file_load.busy()}))
        }
        "ui.documents" => ok(crate::documents::control(app, p)),
        "ui.home" => {
            match p.get("open").and_then(Value::as_bool) {
                Some(true) => {
                    let rev = app.session.revision;
                    app.home.show(rev);
                }
                Some(false) => app.home.open = false,
                None => {}
            }
            if let Some(sample) = p.get("sample") {
                // The index is checked here: `open_sample` drops an index that names no sample
                // and says nothing, so the request would look like it had worked (#9087).
                let count = solidcraft_engine::sample::samples().len();
                let Some(index) = sample.as_i64() else {
                    return err(format!("`sample` must be an index from 0 to {}", count - 1));
                };
                if !(0..count as i64).contains(&index) {
                    return err(format!("`sample` must be an index from 0 to {}, not {index}", count - 1));
                }
                crate::home::open_sample(app, index as usize);
            }
            ok(json!({"open": app.home.open, "recent": app.home.recent}))
        }
        "ui.set" => {
            // What is hidden lives in the session (`browser.visibility`); `ui.set` still sets it.
            const VIS: [(&str, &str); 9] = [
                ("hiddenBodies", "hidden_bodies"),
                ("hiddenOrigin", "hidden_origin"),
                ("hiddenSketches", "hidden_sketches"),
                ("shownSketches", "shown_sketches"),
                ("hiddenJoints", "hidden_joints"),
                ("hiddenProfiles", "hidden_profiles"),
                ("shownDims", "shown_dimensions"),
                ("lockedBodies", "locked_bodies"),
                ("hiddenFolders", "hidden_folders"),
            ];
            let mut cur = serde_json::to_value(&app.ui).unwrap_or(json!({}));
            let mut vis = serde_json::to_value(&app.session.visibility).unwrap_or(json!({}));
            let mut sketches = None;
            if let (Some(o), Some(vo), Some(src)) = (cur.as_object_mut(), vis.as_object_mut(), p.as_object()) {
                for (k, v) in src {
                    let shown = |v: &Value| v.as_bool().map(|b| json!(!b)).unwrap_or_else(|| v.clone());
                    match (VIS.iter().find(|(camel, _)| camel == k), k.as_str()) {
                        (Some((_, snake)), _) => vo.insert(snake.to_string(), v.clone()),
                        (None, "showOrigin") => vo.insert("origin_hidden".into(), shown(v)),
                        (None, "showSketches") => {
                            sketches = Some(v.as_bool().ok_or_else(|| "`showSketches` must be true or false".to_string()));
                            None
                        }
                        _ => o.insert(k.clone(), v.clone()),
                    };
                }
            }
            let sketches = match sketches.transpose() {
                Ok(s) => s,
                Err(e) => return err(e),
            };
            match (serde_json::from_value::<crate::UiState>(cur), serde_json::from_value::<solidcraft_engine::Visibility>(vis)) {
                (Ok(mut u), Ok(mut v)) => {
                    if let Some(shown) = sketches {
                        v.hidden_folders.retain(|k| k != SKETCHES_FOLDER);
                        if !shown {
                            v.hidden_folders.push(SKETCHES_FOLDER.to_string());
                        }
                    }
                    if crate::workspace::render_tab(&u.tab) != crate::render_workspace::active(app)
                        && let Err(e) = crate::render_workspace::enter(app, crate::workspace::render_tab(&u.tab))
                    {
                        return err(e);
                    }
                    u.ribbon_context = app.ui.ribbon_context.clone();
                    app.ui = u;
                    app.session.visibility = v;
                    ok(ui_state(app))
                }
                (Err(e), _) | (_, Err(e)) => err(e),
            }
        }
        "ui.view" => {
            let v = s("view").unwrap_or("home");
            app.viewport.orbit_free = None;
            if p.get("animate").and_then(Value::as_bool).unwrap_or(false) {
                if v != "fit" && v != "home" && StandardView::parse(v).is_none() {
                    return err(format!("unknown view `{v}`"));
                }
                app.animate_view(v);
                return ok(json!({ "animating": true, "to": app.cam_anim.map(|a| a.to) }));
            }
            app.cancel_view_animation();
            match v {
                "fit" => app.fit_view(),
                "home" => {
                    app.cam.set_view(StandardView::Iso);
                    app.fit_view();
                }
                v => match StandardView::parse(v) {
                    Some(sv) => app.cam.set_view(sv),
                    None => return err(format!("unknown view `{v}`")),
                },
            }
            ok(json!(app.cam))
        }
        "ui.camera" => wrap(camera(app, p)),
        "ui.palette" => {
            if p.get("open").and_then(Value::as_bool) == Some(false) {
                app.ui.palette_open = false;
                app.sbox.text.clear();
            } else {
                app.start("ui.palette");
                if let Some(query) = s("text") {
                    app.sbox.text = query.chars().take(crate::shortcut_box::MAX_QUERY).collect();
                }
            }
            ok(json!({"open": app.ui.palette_open, "text": app.sbox.text}))
        }
        "ui.start" => {
            let Some(id) = s("command") else { return err("missing `command`") };
            // `params`: what the dialog opens on. Refused: nothing starts, or the dialog closes.
            let params = p.get("params").filter(|v| !v.is_null());
            if params.is_some() && id != "joint.drive" && id != "motion.study" {
                return err(format!("`{id}` takes no ui.start params yet (joint.drive takes joint, values; motion.study takes study)"));
            }
            app.start(id);
            if let Some(params) = params.filter(|_| id == "motion.study") {
                let Some(crate::dialogs::Kind::Motion(k)) = app.dialog.as_mut().map(|d| &mut d.kind) else {
                    return err("Motion Study did not open");
                };
                if let Err(e) = crate::dialogs_motion::preset(&app.session, k, params) {
                    crate::dialogs::cancel(app);
                    return err(e);
                }
            } else if let Some(params) = params {
                if app.tree.capture_prompt.is_some() {
                    return err("Drive Joints waits for the Capture Position question (ui.capture)");
                }
                let Some(crate::dialogs::Kind::Assembly(k)) = app.dialog.as_mut().map(|d| &mut d.kind) else {
                    let why = app.status.as_ref().filter(|s| s.2).map(|s| s.0.clone());
                    return err(why.unwrap_or_else(|| "Drive Joints did not open".into()));
                };
                if let Err(e) = crate::dialogs_assembly::preset(&app.session, k, params) {
                    crate::dialogs::cancel(app);
                    return err(e);
                }
            }
            ok(started(app))
        }
        "ui.move" | "ui.click" => {
            let (Some(x), Some(y)) = (f("x"), f("y")) else { return err("missing x/y") };
            if x.abs() > 1e6 || y.abs() > 1e6 {
                return err("x/y must be within ±1000000 screen points");
            }
            let pos = egui::pos2(x as f32, y as f32);
            let modifiers = if method == "ui.move" {
                egui::Modifiers { shift: b("shift"), alt: b("alt"), ctrl: b("ctrl"), command: b("ctrl") || b("cmd"), mac_cmd: b("cmd") }
            } else {
                egui::Modifiers::NONE
            };
            app.synthetic.push(egui::Event::ModifiersChanged(modifiers));
            app.synthetic.push(egui::Event::PointerMoved(pos));
            if method == "ui.click" {
                let button = match s("button") {
                    Some("right") => egui::PointerButton::Secondary,
                    Some("middle") => egui::PointerButton::Middle,
                    _ => egui::PointerButton::Primary,
                };
                let modifiers = egui::Modifiers { shift: b("shift"), ctrl: b("ctrl"), command: b("ctrl"), alt: b("alt"), ..Default::default() };
                // `double: true` sends two clicks in one frame, which egui reads as a double-click.
                for _ in 0..if b("double") { 2 } else { 1 } {
                    app.synthetic.push(egui::Event::PointerButton { pos, button, pressed: true, modifiers });
                    app.synthetic.push(egui::Event::PointerButton { pos, button, pressed: false, modifiers });
                }
            }
            ok(Value::Null)
        }
        "ui.drag" => {
            let (Some(x0), Some(y0), Some(x1), Some(y1)) = (f("x0"), f("y0"), f("x1"), f("y1")) else { return err("missing x0/y0/x1/y1") };
            let button = match s("button") {
                Some("right") => egui::PointerButton::Secondary,
                Some("middle") => egui::PointerButton::Middle,
                _ => egui::PointerButton::Primary,
            };
            let modifiers = egui::Modifiers { shift: b("shift"), ctrl: b("ctrl"), command: b("ctrl"), alt: b("alt"), ..Default::default() };
            let (a, z) = (egui::pos2(x0 as f32, y0 as f32), egui::pos2(x1 as f32, y1 as f32));
            // Positioning precedes the press by a frame: it is not a modifier-only gesture.
            app.synthetic.push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
            app.synthetic.push(egui::Event::PointerMoved(a));
            app.synthetic.push(egui::Event::PointerButton { pos: a, button, pressed: true, modifiers });
            // `hold`: frames to keep the button down before moving (press-and-hold).
            for _ in 0..f("hold").unwrap_or(0.0).clamp(0.0, 600.0) as usize {
                app.synthetic.push(egui::Event::PointerMoved(a));
            }
            let steps = f("steps").unwrap_or(10.0).clamp(1.0, 200.0) as usize;
            // `via`: [[x, y], ...] the pointer passes through on its way (a lasso's loop, #4376).
            let via: Vec<egui::Pos2> = p
                .get("via")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .take(500)
                .filter_map(|q| Some(egui::pos2(q.get(0)?.as_f64()? as f32, q.get(1)?.as_f64()? as f32)))
                .filter(|q| q.is_finite())
                .collect();
            let mut from = a;
            for to in via.into_iter().chain([z]) {
                for k in 1..=steps {
                    app.synthetic.push(egui::Event::PointerMoved(from + (to - from) * (k as f32 / steps as f32)));
                }
                from = to;
            }
            // `hold_end`: frames to keep the button down at the end (to look at a drag's snap).
            for _ in 0..f("hold_end").unwrap_or(0.0).clamp(0.0, 600.0) as usize {
                app.synthetic.push(egui::Event::PointerMoved(z));
            }
            app.synthetic.push(egui::Event::PointerButton { pos: z, button, pressed: false, modifiers });
            ok(Value::Null)
        }
        "ui.editFeature" => {
            let key = match p.get("feature") {
                Some(Value::Number(n)) => n.to_string(),
                Some(Value::String(x)) => x.clone(),
                _ => return err("`feature` must be an id or name"),
            };
            let Some(id) = app.session.doc.find_feature(&key).map(|f| f.id) else { return err(format!("no feature `{key}`")) };
            app.edit_feature(id);
            let mut reply = started(app);
            if let Some(o) = reply.as_object_mut() {
                o.insert("marker".into(), json!(app.session.doc.marker));
            }
            ok(reply)
        }
        "ui.selection" => ok(json!({
            "selection": app.session.selection,
            "dialog": app.dialog.as_ref().map(|d| d.inputs.iter().map(|i| json!({"label": i.label, "items": i.items})).collect::<Vec<_>>()),
            "hover": app.viewport.hover,
            "dimensions": crate::dim_view::drawn().into_iter().map(|(id, p)| json!({"id": id, "x": p.x, "y": p.y})).collect::<Vec<_>>(),
            "shown_dimensions": crate::dim_view::model_drawn()
                .into_iter()
                .map(|(sketch, id, p)| json!({"sketch": sketch, "id": id, "x": p.x, "y": p.y}))
                .collect::<Vec<_>>(),
            "dimension_selected": crate::dim_view::selected(app),
            "dimension_editing": crate::dim_view::editing(),
        })),
        "ui.triad" => {
            // Screen points of the 3D move triad's handles (x, y, z arrows and the plane square).
            let Some(rect) = app.viewport.rect else { return err("no viewport") };
            let proj = crate::viewport::projection(app, rect);
            ok(json!(
                crate::sketch3d::handle_points(app, &proj).into_iter().map(|(n, p)| json!({"handle": n, "x": p.x, "y": p.y})).collect::<Vec<_>>()
            ))
        }
        "ui.dialogInput" => {
            // What clicking a selection input's chip does: make it the one picks go to.
            let i = p.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
            match app.dialog.as_mut() {
                Some(d) if i < d.inputs.len() => {
                    d.active = i;
                    ok(json!({"label": d.inputs.get(i).map(|x| x.label)}))
                }
                _ => err("no dialog input with that index"),
            }
        }
        "ui.handles" => {
            // The handles drawn last frame (toolbar buttons `toolbar:<id>`, panels, browser rows…).
            let list = crate::scenario::handles(s("prefix").unwrap_or(""));
            ok(json!(list.into_iter().map(|(n, p)| json!({"name": n, "x": p.x, "y": p.y})).collect::<Vec<_>>()))
        }
        "ui.rects" => {
            // The rects drawn last frame, in the window's egui points, and the points-to-window
            // pixels scale: a native view placed over one of them is compared in real pixels.
            let list = crate::scenario::rects(s("prefix").unwrap_or(""));
            ok(json!({
                "rects": list.into_iter().map(|(n, r)| json!({"name": n, "x": r.left(), "y": r.top(), "width": r.width(), "height": r.height()})).collect::<Vec<_>>(),
                "pixelsPerPoint": ctx.pixels_per_point(),
            }))
        }
        "ui.pick" => wrap(crate::view_pick::pick_command(app, p)),
        "ui.at" => {
            if let Some(path) = p.get("occurrence").and_then(Value::as_array) {
                let ids: Option<Vec<u64>> = path.iter().map(Value::as_u64).collect();
                let Some(ids) = ids else { return err("occurrence path must contain integer ids") };
                let key = ids.iter().map(u64::to_string).collect::<Vec<_>>().join("/");
                let control = s("control").unwrap_or("row");
                return match crate::scenario::handle_at(&format!("{control}:occurrence:{key}")) {
                    Some(q) => ok(json!([q.x, q.y])),
                    None => err("occurrence row or control is not shown"),
                };
            }
            // A scenario point: {world: [x,y,z]} | {sketch: [x,y]} | {plane: "XY"} (the middle of an
            // origin plane's square) → screen point.
            if let Some(h) = p.get("handle").and_then(Value::as_str) {
                return match crate::scenario::handle_at(h) {
                    Some(q) => ok(json!([q.x, q.y])),
                    None => err(format!("handle {h} is not shown")),
                };
            }
            // A browser row by its label: the row itself, or its fold arrow.
            for (k, chevron) in [("browser", false), ("chevron", true)] {
                if let Some(label) = p.get(k).and_then(Value::as_str) {
                    let rows = crate::browser::drawn_rows();
                    let found = rows
                        .iter()
                        .find(|r| r.0 == label)
                        .and_then(|r| if chevron { r.2.map(|f| f.center()) } else { Some(r.1.left_center() + egui::vec2(120.0, 0.0)) });
                    return match found {
                        Some(q) => ok(json!([q.x, q.y])),
                        None => err(format!("no browser row `{label}`{} on screen", if chevron { " with a fold arrow" } else { "" })),
                    };
                }
            }
            if let Some(d) = p.get("dimension").and_then(Value::as_str) {
                return match crate::dim_view::text_at(d) {
                    Some(q) => ok(json!([q.x, q.y])),
                    None => err(format!("dimension {d} is not shown")),
                };
            }
            let Some(rect) = app.viewport.rect else { return err("no viewport") };
            let proj = crate::viewport::projection(app, rect);
            let num = |v: &Value, i: usize| v.get(i).and_then(Value::as_f64).unwrap_or(0.0);
            let world = if let Some(w) = p.get("world") {
                Some(solidcore_record::Vec3::new(num(w, 0), num(w, 1), num(w, 2)))
            } else if let Some(s) = p.get("sketch") {
                let st = crate::open_meshing::session_world(&app.session);
                app.session.active_sketch.and_then(|id| st.sketch(id)).map(|ss| ss.plane.to_world(solidcore_record::Vec2::new(num(s, 0), num(s, 1))))
            } else if let Some(n) = p.get("plane").and_then(Value::as_str) {
                crate::viewport::origin_plane_target(app, &proj, n)
            } else if let Some(n) = p.get("axis").and_then(Value::as_str) {
                // Along an origin axis, on its solid part.
                let size = crate::selection::origin_size(app.cam.half_height());
                crate::viewport::origin_axes(app).into_iter().find(|(name, _)| *name == n).map(|(_, d)| d * (size * 0.8))
            } else if let Some(n) = p.get("gizmo").and_then(Value::as_str) {
                // A handle of the move triad ("x", "xy", "rz", "ball"), moved `by` [x,y,z] mm or
                // turned `turn` degrees (rings).
                let by = p.get("by").map(|b| solidcore_record::Vec3::new(num(b, 0), num(b, 1), num(b, 2))).unwrap_or_default();
                crate::gizmo::handle_point(n, by, p.get("turn").and_then(Value::as_f64).unwrap_or(0.0))
            } else {
                None
            };
            match world.and_then(|w| proj.to_screen(w)) {
                Some(q) => ok(json!([q.x, q.y])),
                None => err(format!("not on screen: {}", p)),
            }
        }
        "ui.worldToScreen" => {
            let Some(rect) = app.viewport.rect else { return err("no viewport") };
            let proj = crate::viewport::projection(app, rect);
            let pts: Vec<Value> = p
                .get("points")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .take(1000)
                .map(|v| {
                    let c = |i: usize| v.get(i).and_then(Value::as_f64).unwrap_or(0.0);
                    proj.to_screen(solidcore_record::Vec3::new(c(0), c(1), c(2))).map_or(Value::Null, |q| json!([q.x, q.y]))
                })
                .collect();
            ok(json!(pts))
        }
        "ui.sketchToScreen" => {
            // Screen points of active-sketch coordinates (for driving sketch interaction).
            let st = crate::open_meshing::session_world(&app.session);
            let (Some(rect), Some(ss)) = (app.viewport.rect, app.session.active_sketch.and_then(|s| st.sketch(s))) else {
                return err("no active sketch in a drawn viewport");
            };
            let proj = crate::viewport::projection(app, rect);
            let pts: Vec<Value> = p
                .get("points")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .take(1000)
                .map(|v| {
                    let c = |i: usize| v.get(i).and_then(Value::as_f64).unwrap_or(0.0);
                    let q = solidcore_record::Vec2::new(c(0), c(1));
                    proj.to_screen(ss.plane.to_world(q)).map_or(Value::Null, |p| json!([p.x, p.y]))
                })
                .collect();
            ok(json!(pts))
        }
        "ui.scroll" => {
            let (Some(x), Some(y)) = (f("x"), f("y")) else { return err("missing x/y") };
            // Mouse-wheel semantics (lines): zooms regardless of the trackpad pan
            // preference, so scripts and agents keep working. Trackpads report points.
            // `ctrl: true` replays a Ctrl+wheel pinch in points (#8480). An explicit `unit`
            // overrides that choice; without ctrl the default remains a line wheel.
            let speed = ctx.options(|o| o.input_options.line_scroll_speed).max(1.0);
            let points = f("delta").unwrap_or(-100.0);
            let ctrl = b("ctrl");
            let unit = match p.get("unit") {
                Some(Value::String(unit)) if unit == "point" => egui::MouseWheelUnit::Point,
                Some(Value::String(unit)) if unit == "line" => egui::MouseWheelUnit::Line,
                Some(_) => return err("`unit` must be point or line"),
                None if ctrl => egui::MouseWheelUnit::Point,
                None => egui::MouseWheelUnit::Line,
            };
            let delta = match unit {
                // A point wheel reaches the app as points; a line wheel is scaled up by the
                // line scroll speed, so divide it out and both land on the same points.
                egui::MouseWheelUnit::Line => points / f64::from(speed),
                _ => points,
            };
            let (x, y, delta) = (x as f32, y as f32, delta as f32);
            if !x.is_finite() || !y.is_finite() || !delta.is_finite() {
                return err("x, y and delta must fit finite screen coordinates");
            }
            let modifiers = if ctrl { egui::Modifiers::CTRL } else { Default::default() };
            let explicit = p.get("ctrl").is_some();
            app.synthetic.push(egui::Event::PointerMoved(egui::pos2(x, y)));
            if explicit {
                app.synthetic.push(egui::Event::ModifiersChanged(modifiers));
            }
            app.synthetic.push(egui::Event::MouseWheel { unit, delta: egui::vec2(0.0, delta), modifiers, phase: egui::TouchPhase::Move });
            if explicit {
                app.synthetic.push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
            }
            ok(Value::Null)
        }
        "ui.key" => {
            let Some(key) = s("key").and_then(key_from) else { return err("unknown key") };
            // Preserve the control channel's legacy primary-modifier alias. An explicit
            // ctrl flag opts into physical Control/Command state (ctrl:false for Cmd alone).
            let explicit_ctrl = p.get("ctrl").is_some();
            let ctrl = if explicit_ctrl { b("ctrl") } else { b("cmd") };
            let modifiers = egui::Modifiers { shift: b("shift"), alt: b("alt"), ctrl, command: b("cmd") || ctrl, mac_cmd: b("cmd") && explicit_ctrl };
            let pressed = match p.get("pressed") {
                None => None,
                Some(Value::Bool(pressed)) => Some(*pressed),
                Some(_) => return err("pressed must be a boolean"),
            };
            app.synthetic.push(egui::Event::ModifiersChanged(modifiers));
            if pressed != Some(false) {
                app.synthetic.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
            }
            if pressed != Some(true) {
                app.synthetic.push(egui::Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers });
            }
            if pressed.is_none() {
                app.synthetic.push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
            }
            ok(Value::Null)
        }
        "ui.text" => {
            app.synthetic.push(egui::Event::Text(s("text").unwrap_or("").to_string()));
            ok(Value::Null)
        }
        "ui.icon_audit" => {
            if b("reset") {
                crate::icon_svg::audit::start();
            }
            let requested = crate::icon_svg::audit::take();
            if b("stop") {
                crate::icon_svg::audit::stop();
            }
            ok(json!({"requested": requested}))
        }
        "ui.menu" => {
            if b("close") {
                crate::context_menu::close(app);
                return ok(json!({"open": false}));
            }
            if let (Some(x), Some(y)) = (f("x"), f("y")) {
                let target = match p.get("target") {
                    Some(v) => match serde_json::from_value::<crate::context_menu::Target>(v.clone()) {
                        Ok(t) => t,
                        Err(e) => return err(e),
                    },
                    None => crate::context_menu::Target::Viewport,
                };
                crate::context_menu::request_open(app, egui::pos2(x as f32, y as f32), target);
                return ok(json!({"pending": true}));
            }
            ok(crate::context_menu::describe(app))
        }
        "ui.confirm" => match p.get("accept").and_then(Value::as_bool) {
            Some(a) => {
                if crate::delete::confirm(app, a) {
                    ok(json!({"accepted": a}))
                } else {
                    err("nothing is waiting for a confirmation")
                }
            }
            None => ok(json!({"pending": app.menu.confirm.as_ref().map(|c| c.report.clone())})),
        },
        "ui.shortcut" => {
            let Some(id) = s("command") else { return err("missing `command`") };
            let slot = p.get("slot").and_then(Value::as_u64).map(|n| usize::try_from(n).unwrap_or(usize::MAX));
            let report = |app: &SolveApp| ok(json!({"command": id, "key": crate::keymap::effective(app, id), "keys": crate::keymap::keys(app, id)}));
            match s("key") {
                Some(k) => match crate::keymap::bind_at(app, id, slot, k, b("replace")) {
                    Ok(()) => report(app),
                    Err(e) => err(e),
                },
                None => report(app),
            }
        }
        "ui.browser" => ok(json!({
            "occurrences": crate::browser::drawn_occurrences().iter().map(|(path, label, r, open)| json!({"path": path, "label": label, "y": r.center().y, "open": open})).collect::<Vec<_>>(),
            "rows": crate::browser::drawn_rows().iter().map(|(label, r, _, open)| json!({"label": label, "y": r.center().y, "open": open})).collect::<Vec<_>>(),
            "selection": app.session.selection,
            "picked_components": app.tree.picked_components,
        })),
        "ui.capture" => match s("action") {
            Some(a) => match crate::browser::answer_capture(app, a) {
                Ok(()) => ok(json!({"pending_moves": app.session.pending_moves.len()})),
                Err(e) => err(e),
            },
            None => ok(json!({"question": app.tree.capture_prompt, "pending_moves": app.session.pending_moves.len()})),
        },
        "ui.files" => wrap(crate::file_tree::control(app, p)),
        "ui.prefs" => wrap(crate::prefs::control(app, p)),
        "ui.agent_chat" => wrap(crate::agent_chat::control(app, ctx, p)),
        "ui.help" => match s("item") {
            Some(i @ ("about" | "updates" | "shortcuts" | "report" | "crashes")) => {
                crate::help::run(app, ctx, i);
                ok(
                    json!({"diagnostics": crate::help::diagnostics(app), "version": crate::help::VERSION, "commit": crate::help::COMMIT, "built": crate::help::BUILD_DATE}),
                )
            }
            _ => ok(
                json!({"diagnostics": crate::help::diagnostics(app), "version": crate::help::VERSION, "commit": crate::help::COMMIT, "built": crate::help::BUILD_DATE}),
            ),
        },
        "ui.selectOther" => wrap(crate::select_other::control(app, p)),
        "ui.menuPick" => {
            let Some(key) = s("item") else { return err("missing `item` (id or label)") };
            wrap(crate::context_menu::pick(app, key))
        }
        "ui.rename" => {
            if crate::context_menu::finish_rename(app, s("text"), p.get("commit").and_then(Value::as_bool).unwrap_or(true)) {
                ok(json!({"done": true}))
            } else {
                err("no rename in progress")
            }
        }
        "ui.window" => match crate::titlebar::window_action(app, ctx, s("action").unwrap_or("")) {
            Ok(()) => ok(json!({"custom_titlebar": app.custom_titlebar, "maximized": ctx.input(|i| i.viewport().maximized)})),
            Err(e) => err(e),
        },
        "ui.resize" => {
            let (Some(w), Some(h)) = (f("width"), f("height")) else { return err("missing width/height") };
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w.clamp(320.0, 8192.0) as f32, h.clamp(240.0, 8192.0) as f32)));
            ok(Value::Null)
        }
        "ui.screenshot" => match s("path").map(vfs::check) {
            Some(Err(e)) => err(e),
            _ => Outcome::Screenshot { path: s("path").map(str::to_string) },
        },
        "ui.render" => {
            let w = f("width").unwrap_or(1280.0).clamp(16.0, 8192.0) as u32;
            let h = f("height").unwrap_or(800.0).clamp(16.0, 8192.0) as u32;
            // As the window shows it (`view_scene`). The grid and the axes as the window shows
            // them, unless the request says: `grid` and `axes` leave them out or put them in.
            let shown = window_guides(app);
            let guides = solidcraft_engine::view::Guides {
                grid: p.get("grid").and_then(Value::as_bool).unwrap_or(shown.grid),
                axes: p.get("axes").and_then(Value::as_bool).unwrap_or(shown.axes),
            };
            // A path outside the request's folders is refused before anything is drawn.
            if let Some(Err(e)) = s("path").map(vfs::check) {
                return err(e);
            }
            let scene = match view_scene(app, guides) {
                Ok(scene) => scene,
                Err(e) => return err(e),
            };
            let png = match solidcraft_engine::capture::png(&scene, &app.cam, w, h) {
                Ok(png) => png,
                Err(e) => return err(format!("render failed: {e}")),
            };
            // What drew it (gpu, gpu-software or cpu), and the warning a CPU render carries.
            let (renderer, warning) = (png.renderer, solidcraft_engine::capture::warning(png.renderer));
            match s("path") {
                Some(path) => match vfs::check(path).and_then(|()| std::fs::write(path, &png.bytes)) {
                    Ok(()) => ok(json!({"path": path, "bytes": png.bytes.len(), "renderer": renderer, "warning": warning})),
                    Err(e) => err(e),
                },
                None => ok(json!({"bytes": png.bytes.len(), "renderer": renderer, "warning": warning})),
            }
        }
        "app.quit" => {
            // `force`: quit without asking about unsaved designs.
            if p.get("force").and_then(Value::as_bool).unwrap_or(false) {
                app.quit_requested = true;
            } else {
                crate::documents::request_quit(app);
            }
            if app.quit_requested {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ok(json!({"quitting": app.quit_requested, "asking": app.docs.closing.is_some()}))
        }
        other => err(format!("unknown method `{other}`")),
    }
}

/// `ui.camera`: the viewport's orbit camera (`target`, `yaw`, `pitch`, `roll` in radians,
/// `distance` in mm, `fov`, `up`), or a new one. A field left out keeps its value, so a reply
/// passed back sets the same view again. `fov` is the angle the window draws with (see [`drawn`]). `fit`: frame the listed occurrences (ids or names;
/// `root`: the bodies outside every component), or everything (`true`), keeping the direction;
/// `false` frames nothing.
/// Nothing changes when a field is refused.
fn camera(app: &mut SolveApp, p: &Value) -> Result<Value, String> {
    const FIELDS: [&str; 8] = ["target", "yaw", "pitch", "roll", "distance", "fov", "up", "fit"];
    let o = match p {
        Value::Null => serde_json::Map::new(),
        Value::Object(o) => o.clone(),
        _ => return Err("params must be an object".into()),
    };
    if let Some(k) = o.keys().find(|k| !FIELDS.contains(&k.as_str())) {
        return Err(format!("unknown camera field `{k}` (it takes {})", FIELDS.join(", ")));
    }
    let mut cam = drawn(app);
    let sets = o.keys().any(|k| k != "fit");
    if sets {
        let mut v = serde_json::to_value(cam).map_err(|e| e.to_string())?;
        for (k, x) in o.iter().filter(|(k, _)| *k != "fit") {
            v[k] = x.clone();
        }
        cam = serde_json::from_value(v).map_err(|e| format!("bad camera: {e}"))?;
        // The distance cap is far past any Fit (so every reply replays) and still finite in f32.
        if !cam.is_valid() || cam.distance > 1e15 || cam.pitch.abs() > std::f64::consts::FRAC_PI_2 {
            return Err("the camera must be finite, with a distance up to 1e15 mm and a pitch within ±π/2".into());
        }
        // Straight up or down keeps a heading, as the standard views do.
        let lim = std::f64::consts::FRAC_PI_2 - 1e-6;
        cam.pitch = cam.pitch.clamp(-lim, lim);
        // Perspective, its angle and the up axis are settings the camera follows, not its own.
        if cam.fov != drawn(app).fov {
            return Err("`fov` follows Perspective view (ui.set {perspective}) and its angle (ui.prefs {perspective_fov})".into());
        }
        cam.fov = app.cam.fov;
        if cam.up != app.cam.up {
            return Err("`up` follows the up axis preference (ui.prefs {up_axis})".into());
        }
    }
    let fit = match o.get("fit") {
        None | Some(Value::Bool(false)) => None,
        Some(Value::Bool(true)) if !crate::render_workspace::active(app) && crate::viewport::view_bounds(app).is_empty() => {
            return Err("nothing is shown to fit".into());
        }
        Some(Value::Bool(true)) => Some(None),
        Some(Value::Array(list)) if !list.is_empty() && list.len() <= 10_000 => {
            let occs = list.iter().map(|v| occurrence(&app.session, v)).collect::<Result<Vec<u64>, String>>()?;
            let b = crate::dialogs_assembly::occurrence_bounds(&app.session, &occs);
            if b.is_empty() {
                return Err("those occurrences show nothing to fit".into());
            }
            Some(Some(b))
        }
        Some(_) => return Err("`fit` must be true, false or a list of occurrences".into()),
    };
    // A read leaves a view change that is animating alone.
    if !sets && fit.is_none() {
        return serde_json::to_value(drawn(app)).map_err(|e| e.to_string());
    }
    app.cancel_view_animation();
    app.viewport.orbit_free = None;
    app.cam = cam;
    match fit {
        Some(None) => app.fit_view(),
        Some(Some(b)) => app.fit_bounds(b),
        None => {}
    }
    serde_json::to_value(drawn(app)).map_err(|e| e.to_string())
}

/// The camera as the window draws it: with the view's angle ([`SolveApp::view_fov`]), or in Render
/// with the Render camera's own.
fn drawn(app: &SolveApp) -> Camera {
    let mut cam = app.cam;
    if !crate::render_workspace::active(app) {
        cam.fov = app.view_fov();
    }
    cam
}

/// An occurrence by id or name (or a component's name: its first occurrence); 0 is the root.
fn occurrence(s: &solidcraft_engine::Session, v: &Value) -> Result<u64, String> {
    let key = match v {
        Value::Number(n) => n.to_string(),
        Value::String(x) => x.clone(),
        _ => return Err("an occurrence must be an id or a name".into()),
    };
    if key == "0" || key.eq_ignore_ascii_case("root") {
        return Ok(0);
    }
    s.doc
        .occurrences
        .iter()
        .find(|o| o.id.to_string() == key || o.name == key)
        .map(|o| o.id)
        .or_else(|| s.doc.find_component(&key).and_then(|c| s.doc.occurrence_of(c)).map(|o| o.id))
        .ok_or_else(|| format!("no occurrence `{key}`"))
}

/// Save a screenshot PNG; without a `path`, in the temporary folder ([`vfs::temp_dir`], which in
/// the browser keeps it in memory: std's would panic there).
pub fn save_screenshot(image: &egui::ColorImage, path: Option<&str>) -> Value {
    let [w, h] = image.size;
    let path = path.map(str::to_string).unwrap_or_else(|| vfs::temp_dir().join("solidcraft-shot.png").to_string_lossy().to_string());
    match write_screenshot(image, &path) {
        Ok(()) => json!({"ok": true, "result": {"path": path, "width": w, "height": h}}),
        Err(e) => json!({"ok": false, "error": e}),
    }
}

/// Write `image` to `path` in the format its extension names (a PNG for `.png`), through
/// [`vfs`] like every other save: the disk natively, a download or browser storage in the web
/// app (#7192).
pub(crate) fn write_screenshot(image: &egui::ColorImage, path: &str) -> Result<(), String> {
    let [w, h] = image.size;
    let mut buf = Vec::with_capacity(w * h * 4);
    for c in &image.pixels {
        buf.extend_from_slice(&c.to_array());
    }
    let img = image::RgbaImage::from_raw(w as u32, h as u32, buf).ok_or("bad image")?;
    let format = image::ImageFormat::from_path(path).map_err(|e| e.to_string())?;
    let mut bytes = std::io::Cursor::new(Vec::new());
    img.write_to(&mut bytes, format).map_err(|e| e.to_string())?;
    vfs::write(path, bytes.get_ref()).map_err(|e| e.to_string())
}
