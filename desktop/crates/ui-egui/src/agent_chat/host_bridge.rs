//! The host half of #9: one MCP lane from the Mastra runtime to this window's chat document.
//!
//! The runtime opens `--bridge-fd <fd>` as a duplex stream and starts one MCP session per turn.
//! This side owns the other end, serves the existing `solidcraft_mcp::Server` over it, and sends
//! every tool call through the chat's existing control queue. The turn's cancellation flag is
//! attached here, not read from tool arguments, so a stopped or replaced turn cannot inherit the
//! next turn's permission.

use std::collections::VecDeque;
use std::io::{BufReader, BufWriter};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::{Value, json};
use solidcraft_engine::DocumentStamp;
use intcad_entitlement::{
    AuthenticatedHostScope, BridgeScopeCheck, Capability, ConservativeDeadline, EntryCategory, MonotonicInstant, OperationId, TrustedContext,
};
use solidcraft_engine::schema::ParamCheck;
use solidcraft_mcp::{Backend, GuardedCallError, GuardedReply, Server, ToolCallContext};

use super::backend::{Event, ToolStatus};
use crate::control::ControlRequest;

#[cfg(unix)]
use std::os::unix::io::{AsRawFd, RawFd};
#[cfg(unix)]
use std::os::unix::net::UnixStream;

/// Longest a single MCP tool call may wait for the app's answer.
const CALL_TIMEOUT: Duration = Duration::from_secs(3_600);

/// The host-owned provenance a bridge may bind forwarded calls to.
///
/// It is created only by the host composition root from an authenticated
/// [`AuthenticatedHostScope`]. Each Intcad logical tool call gets a fresh operation; Mastra's own
/// prompt/plan tools never reach the bridge and therefore never mint one.
#[derive(Clone)]
pub(crate) struct HostProvenance {
    scope: AuthenticatedHostScope,
    /// The window's language, so a refusal the bridge makes before the window is at hand is in
    /// the words the person would see.
    locale: crate::i18n::Locale,
    deadline: Option<ConservativeDeadline>,
    now: Option<MonotonicInstant>,
    minted: Arc<AtomicUsize>,
}

impl HostProvenance {
    /// Bind a bridge to the host's authenticated account, installation and session, for a
    /// window in `locale`.
    pub(crate) fn new_in(scope: AuthenticatedHostScope, locale: crate::i18n::Locale) -> Self {
        Self { scope, locale, deadline: None, now: None, minted: Arc::new(AtomicUsize::new(0)) }
    }

    /// The host's conservative authorization window, when the composition root has one. A
    /// forwarded call with a window that has already passed is refused before dispatch.
    #[cfg(test)]
    pub(crate) fn with_deadline(mut self, deadline: ConservativeDeadline, now: MonotonicInstant) -> Self {
        self.deadline = Some(deadline);
        self.now = Some(now);
        self
    }

    pub(crate) fn scope(&self) -> &AuthenticatedHostScope {
        &self.scope
    }

    #[cfg(test)]
    pub(crate) fn minted(&self) -> usize {
        self.minted.load(Ordering::Relaxed)
    }

    /// Mint one logical operation for one Intcad tool call. The operation comes from host
    /// entropy; the caller cannot supply it.
    pub(crate) fn begin_logical_call(&self, entry: EntryCategory, tool: &str) -> Result<LogicalCall, String> {
        if !tool.is_empty() && solidcraft_mcp::tool_is_free(tool) {
            return Err("a free helper does not create a billed logical operation".into());
        }
        let capability: Capability = crate::control::entry_capability(entry).ok_or_else(|| "this host entry has no billed capability".to_string())?;
        let mut entropy = [0_u8; 16];
        getrandom::fill(&mut entropy).map_err(|error| format!("the host could not mint an operation: {error}"))?;
        let operation = OperationId::mint_from_entropy(&entropy).map_err(|_| "the host could not mint a valid operation id".to_string())?;
        let trusted = TrustedContext::mint(&self.scope, operation.as_str(), capability, entry)
            .map_err(|_| "the host could not mint a trusted operation context".to_string())?;
        self.minted.fetch_add(1, Ordering::Relaxed);
        Ok(LogicalCall { trusted, remaining: None, deadline: self.deadline.clone(), now: self.now })
    }
}

/// One logical Intcad tool call. Its internal substeps share this operation id.
#[derive(Clone)]
pub(crate) struct LogicalCall {
    trusted: TrustedContext,
    remaining: Option<Duration>,
    deadline: Option<ConservativeDeadline>,
    now: Option<MonotonicInstant>,
}

impl LogicalCall {
    #[cfg(test)]
    pub(crate) fn operation_id(&self) -> &OperationId {
        self.trusted.operation()
    }

    #[cfg(test)]
    pub(crate) fn trusted(&self) -> &TrustedContext {
        &self.trusted
    }

    /// A substep of the same logical call, for example `validate` then `apply` inside one bridge
    /// tool call. It keeps the operation, capability, entry and host binding.
    pub(crate) fn substep(&self, _step: &str) -> ToolCallContext {
        let mut context = ToolCallContext::from_trusted(self.trusted.clone());
        if let Some(remaining) = self.remaining {
            context = context.with_safe_stop(remaining);
        }
        if let Some(deadline) = &self.deadline {
            context = context.with_deadline(deadline.clone());
        }
        if let Some(now) = self.now {
            context = context.with_now(now);
        }
        context
    }

    pub(crate) fn context(&self) -> ToolCallContext {
        self.substep("call")
    }
}

/// The turn currently allowed to use the lane.
#[derive(Clone)]
pub(crate) struct BridgeTurn {
    pub(crate) active: Arc<AtomicBool>,
    pub(crate) generation: u64,
}

struct BridgeState {
    turn: Mutex<Option<BridgeTurn>>,
    generation: AtomicU64,
}

impl BridgeState {
    fn current(&self) -> Result<BridgeTurn, String> {
        let turn = self.turn.lock().map_err(|_| "the bridge turn state is unavailable".to_string())?.clone();
        let Some(turn) = turn else {
            return Err("not run: the agent chat turn ended or was replaced".into());
        };
        if !turn.active.load(Ordering::Relaxed) {
            return Err("not run: the agent chat turn was stopped".into());
        }
        Ok(turn)
    }

    fn begin(&self, active: Arc<AtomicBool>) -> u64 {
        let generation = self.generation.fetch_add(1, Ordering::Relaxed).saturating_add(1);
        if let Ok(mut turn) = self.turn.lock() {
            *turn = Some(BridgeTurn { active, generation });
        }
        generation
    }

    fn end(&self, generation: u64) {
        if let Ok(mut turn) = self.turn.lock()
            && turn.as_ref().is_some_and(|turn| turn.generation == generation)
            && let Some(turn) = turn.take()
        {
            turn.active.store(false, Ordering::Relaxed);
        }
    }

    fn cancel(&self) {
        if let Ok(mut turn) = self.turn.lock()
            && let Some(turn) = turn.take()
        {
            turn.active.store(false, Ordering::Relaxed);
        }
    }
}

/// A backend over the chat's existing control queue. Every request carries the turn's trusted
/// cancellation flag; the control gate repeats the check at actual application.
struct ChatBackend {
    /// The owning session's catalog, never another window's process-wide MCP switch.
    tickets: bool,
    tools: Sender<ControlRequest>,
    state: Arc<BridgeState>,
    events: Arc<Mutex<VecDeque<Event>>>,
    next_call: Arc<AtomicU64>,
    /// Host-minted provenance. Without a verified desktop scope the bridge stays closed to
    /// charged calls. Provenance is never read from the runtime's wire messages.
    provenance: Option<HostProvenance>,
    /// The logical call the server announced for the current request. Replaced on every call
    /// and cleared at [`Backend::end_tool_call`], so protocol/resource paths cannot inherit it.
    forwarded: Option<ToolCallContext>,
    /// This request is a host-selected free helper or protocol read, named so control can admit
    /// only that tool's exact methods. It never mints or bills.
    helper: Option<String>,
    /// The ACP worker binds each request to the stamp captured by the owning window.
    acp_document: Option<DocumentStamp>,
    /// The inherited lane's latest window stamp, written each frame by the backend that owns it.
    turn_document: Option<Arc<Mutex<Option<DocumentStamp>>>>,
    /// The design revision the lane actually gave the agent for its current turn. A Work Items
    /// call is judged against this, never the stamp UI polling refreshes while the model thinks.
    turn_pin: Option<Arc<Mutex<Option<DocumentStamp>>>>,
    /// The window's live readiness, account epoch and the pins a turn carried. The catalog is
    /// offered whenever a turn can reach the window, but a call is answered at once with the
    /// window's plain refusal while the pins say it cannot be taken.
    work_ready: std::sync::Arc<std::sync::atomic::AtomicU64>,
    work_expected: std::sync::Arc<std::sync::atomic::AtomicU64>,
    work_account: std::sync::Arc<std::sync::atomic::AtomicU64>,
    work_expected_account: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl ChatBackend {
    fn raw_call(&mut self, method: &str, mut params: Value, work_label: Option<&str>) -> Result<Value, String> {
        let turn = self.state.current()?;
        let mut stamped = false;
        // The effective guarded precondition this call ran under, injected or explicit: the
        // turn pin advances only to the result of a call whose precondition was the pin itself.
        let mut precondition: Option<(String, u64)> = None;
        // A Work Items call carries its own capture and document pin; it does not take the
        // generic guarded `expectedDocument` precondition, whose allowlist would refuse it.
        let work = work_label.is_some();
        if !work
            && let Some(stamp) = self.acp_document.as_ref()
            && let Some(envelope) = params.as_object_mut()
        {
            let guarded = matches!(method, "engine.execute" | "engine.batch" | "document.inspect" | "document.revision");
            if guarded && let Some(explicit) = envelope.get("expectedDocument") {
                // The caller's own precondition stays first: advancing it here would let a request
                // conditioned on an older revision commit against the current one.
                let document = explicit["documentId"].as_str().map(str::to_owned);
                let revision = explicit["revision"].as_u64().or_else(|| explicit["revision"].as_str().and_then(|r| r.parse().ok()));
                if let (Some(document), Some(revision)) = (document, revision) {
                    precondition = Some((document, revision));
                }
            } else if guarded {
                envelope.insert("expectedDocument".into(), json!({"documentId": stamp.document_id, "revision": stamp.revision.to_string()}));
                stamped = true;
                precondition = Some((stamp.document_id.clone(), stamp.revision));
            }
            // A view change names no file (INT-1651): the screenshot helper's `ui.view` must stay
            // exactly `{view}` to be a free helper, and the folders would only make it refused.
            if method != "ui.view"
                && let Some(scope) = solidcraft_engine::io::vfs::current_scope()
            {
                envelope.insert("allow_paths".into(), json!(scope.roots().iter().map(|root| root.to_string_lossy()).collect::<Vec<_>>()));
                envelope.insert("design_folders".into(), json!(scope.design_roots().iter().map(|root| root.to_string_lossy()).collect::<Vec<_>>()));
            }
        }
        let call = self.next_call.fetch_add(1, Ordering::Relaxed).saturating_add(1);
        let id = format!("bridge:{call}");
        let title = work_label.map(str::to_owned).unwrap_or_else(|| format!("mcp.{method}"));
        push_event(
            &self.events,
            Event::Tool {
                id: id.clone(),
                title: Some(title.clone()),
                kind: Some("bridge".into()),
                status: Some(ToolStatus::InProgress),
                input: None,
                output: None,
            },
        );
        let forwarded = self.forwarded.as_ref().map(|context| {
            let trusted = context.trusted().cloned();
            (trusted, context.deadline().cloned(), context.now())
        });
        let (mut request, reply) = if let Some(helper) = self.helper.as_deref() {
            // A published free helper or resource read: no operation, no billing. The tool name
            // lets control accept only that tool's exact fixed methods.
            ControlRequest::trusted_bridge_helper(method, params, helper)
        } else {
            match forwarded {
                Some((Some(trusted), deadline, now)) => ControlRequest::trusted_bridge_forwarded(method, params, trusted, deadline, now),
                // A charged call through an authenticated bridge must have its host context.
                // Nothing else may quietly mint a substitute operation.
                Some((None, ..)) | None if self.provenance.is_some() || work_label.is_some() => {
                    push_event(&self.events, bridge_result(&id, &title, false, work_label.is_none().then_some("not run: this call has no host operation context")));
                    return Err("not run: this call has no host operation context".into());
                }
                _ => ControlRequest::trusted_bridge(method, params),
            }
        };
        request.dedicated_window_work = work_label.is_some();
        request.chat_turn = Some(turn.active);
        // The pin belongs to the turn that queued this call, not to the window at approval.
        request.work_admission = Some(self.work_expected.load(std::sync::atomic::Ordering::Acquire));
        // The design the call was made on goes with it, so the Work Items capture cannot take it
        // on a revision the agent never saw: the packaged lane's own arrival stamp, the inherited
        // lane's stamp for the turn the agent was given, or its last window stamp when it has no
        // turn pin.
        if work {
            request.work_pin = self.turn_pin.clone();
            request.work_document = self.turn_pin.as_ref().and_then(|slot| slot.lock().ok().and_then(|stamp| stamp.clone()))
                .or_else(|| self.acp_document.clone())
                .or_else(|| {
                    self.turn_document.as_ref().and_then(|slot| slot.lock().ok().and_then(|stamp| stamp.clone()))
                });
        }
        if self.tools.send(request).is_err() {
            push_event(&self.events, bridge_result(&id, &title, false, work_label.is_none().then_some("the agent chat bridge is closed")));
            return Err("not run: the agent chat bridge is closed".into());
        }
        match reply.recv_timeout(CALL_TIMEOUT) {
            Ok(value) => {
                let ok = value.get("ok").and_then(Value::as_bool) == Some(true);
                let text = work_label.is_none().then(|| bounded_json(&value));
                push_event(&self.events, bridge_result(&id, &title, ok, text.as_deref()));
                // INT-1531: the app admitted this request on the stamp given here and answers with
                // the design's stamp right after it ran, so the call's next request (the measure
                // after a write with `expect`) is bound to the state this call left. A change by
                // anyone else in between still makes that request stale. Only within this one
                // tool call: the next one starts from the window's stamp again.
                if let Ok(answer) = solidcraft_mcp::decode_guarded_reply(&value) {
                    if stamped
                        && self.acp_document.as_ref().is_some_and(|stamp| stamp.document_id == answer.document_stamp.document_id)
                    {
                        self.acp_document = Some(answer.document_stamp.clone());
                    }
                    // The turn pin moves only when this command actually ran on it (its effective
                    // precondition, injected or explicit, equalled the pin), to the revision the
                    // command left: a refused call or one preconditioned on a person's newer
                    // design never becomes what the agent is judged to have seen.
                    if let Some((document, revision)) = precondition.as_ref()
                        && answer.document_stamp.document_id == *document
                        && let Some(pin) = self.turn_pin.as_ref()
                        && let Ok(mut pin) = pin.lock()
                        && pin.as_ref().is_some_and(|pin| pin.document_id == *document && pin.revision == *revision)
                    {
                        *pin = Some(answer.document_stamp);
                    }
                }
                Ok(value)
            }
            Err(_) => {
                push_event(&self.events, bridge_result(&id, &title, false, work_label.is_none().then_some("the Intcad chat bridge did not answer")));
                Err("the Intcad chat bridge did not answer".into())
            }
        }
    }

    fn legacy(&self, raw: &Value) -> Result<Value, String> {
        if raw.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(raw.get("result").cloned().unwrap_or(Value::Null))
        } else {
            let error = raw.get("error").and_then(Value::as_str).unwrap_or("the chat bridge refused the call");
            Err(refused_before_work(raw, error).unwrap_or_else(|| error.to_string()))
        }
    }
}

/// INT-1532: what the agent reads for a refusal the app made before any work: that nothing ran
/// (`not run:`, which the MCP side reads as no effect), which command and what to do. `None` for
/// a reply that is not such a refusal: a command's own failure reads as the command wrote it.
/// Only a registered command id is named, so nothing from the wire is echoed.
fn refused_before_work(raw: &Value, error: &str) -> Option<String> {
    let details = raw.get("errorDetails")?;
    let code = details.get("code").and_then(Value::as_str);
    let named =
        |key: &str| details.pointer(&format!("/details/{key}")).and_then(Value::as_str).and_then(solidcraft_engine::find_command).map(|spec| spec.id);
    let text = match code {
        Some("UNSUPPORTED_CAPABILITY") => match named("capability") {
            Some(id) => format!(
                "not run: Intcad does not let you run `{id}` here, or not with these parameters (commands that open, save, export \
                 or import files, work on another design, or name a file or folder). Use another command, or ask the person to do \
                 it in Intcad."
            ),
            None => "not run: Intcad does not take this kind of request from you.".into(),
        },
        Some("STALE_DOCUMENT") => {
            "not run: the design changed before this call could apply (someone else edited it). Inspect it, then call again.".into()
        }
        Some("FORBIDDEN") => match named("command") {
            Some(id) => format!("not run: `{id}` is a setting only the person can change, in Intcad: ask them."),
            None => "not run: this is a setting only the person can change, in Intcad: ask them.".into(),
        },
        _ if before_work(details) && error.starts_with("not run: ") => error.to_string(),
        _ if before_work(details) => format!("not run: {error}"),
        _ => return None,
    };
    Some(text)
}

impl Backend for ChatBackend {
    fn part_tickets(&mut self) -> bool {
        self.tickets
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let raw = self.raw_call(method, params, None)?;
        self.legacy(&raw)
    }

    fn call_guarded(&mut self, method: &str, params: Value) -> Result<GuardedReply, GuardedCallError> {
        solidcraft_mcp::validate_guarded_request(method, &params)?;
        let raw = self.raw_call(method, params, None).map_err(GuardedCallError::CommandFailed)?;
        solidcraft_mcp::decode_guarded_reply(&raw)
    }

    fn has_ui(&self) -> bool {
        true
    }

    fn describe(&self) -> String {
        "the Intcad chat bridge (one turn at a time)".into()
    }

    fn param_check(&self) -> ParamCheck {
        ParamCheck::Off
    }

    fn tool_context(&self, tool: &str) -> Option<ToolCallContext> {
        if solidcraft_mcp::tool_is_free(tool) {
            return None;
        }
        let provenance = self.provenance.as_ref()?;
        provenance.begin_logical_call(EntryCategory::GuiBridgeMcp, tool).ok().map(|call| call.context())
    }

    fn begin_tool_call(&mut self, context: Option<&ToolCallContext>, helper: Option<&str>) {
        self.forwarded = context.cloned();
        self.helper = helper.map(str::to_owned);
    }

    fn end_tool_call(&mut self) {
        self.forwarded = None;
        self.helper = None;
    }

    fn host_tools(&self) -> Vec<Value> {
        // One MCP session lists its tools once, when the chat opens. The hand-off later binds the
        // goal in that same session without starting a new one, so a bridge with host provenance
        // offers the catalog up front. A call is judged when it arrives: one the window cannot
        // take is answered with its plain refusal, never captured or billed.
        if self.provenance.is_some() && self.tickets {
            crate::work_items_session::dispatch::tool_catalog().collect()
        } else {
            Vec::new()
        }
    }

    fn call_host_tool(&mut self, name: &str, args: &Value) -> Option<Value> {
        // Only a bridge with host provenance carries the desktop's authority. A call from a lane
        // without it is not this tool at all: the generic path refuses the unknown name.
        if !self.tickets || self.provenance.is_none() {
            return None;
        }
        // The packaged agent is offered `work_item_list`, its names allow no dot; from here it is
        // the exact command, so it takes this host path and not the generic command route. The
        // inherited lane offers only the dotted names, so an agent-safe spelling there is not a
        // tool it was given.
        let name = if self.acp_document.is_some() {
            crate::work_items_session::dispatch::command_of_agent_tool(name).unwrap_or(name)
        } else {
            if crate::work_items_session::dispatch::command_of_agent_tool(name).is_some() {
                return None;
            }
            name
        };
        let label = crate::work_items_session::dispatch::tool_label(name)?;
        // The window judges the call, but one it plainly cannot take now (no goal bound, the
        // window not ready, another account epoch) is answered here at once: no capture, no
        // admission and no billing row for it. The pins belong to the turn, not the window.
        let ready = self.work_ready.load(std::sync::atomic::Ordering::Acquire);
        let expected = self.work_expected.load(std::sync::atomic::Ordering::Acquire);
        let account = self.work_account.load(std::sync::atomic::Ordering::Acquire);
        let expected_account = self.work_expected_account.load(std::sync::atomic::Ordering::Acquire);
        if expected == 0 || ready != expected || account != expected_account {
            let locale = self.provenance.as_ref().map_or(crate::i18n::Locale::for_language(""), |p| p.locale);
            return Some(crate::work_items_session::dispatch::unavailable_in(locale));
        }
        let context = self.tool_context(name);
        self.begin_tool_call(context.as_ref(), None);
        let result = self.raw_call("engine.execute", json!({"command":name,"params":args}), Some(label));
        self.end_tool_call();
        Some(result.unwrap_or_else(|_| json!({
            "ok":false, "error":"The assistant could not send the request to the window.",
            "errorDetails":{"code":"WINDOW_UNAVAILABLE"}
        })))
    }
}

#[cfg(feature = "test-support")]
pub(super) fn test_in_app_server(
    tools: Sender<ControlRequest>, active: Arc<AtomicBool>, scope: AuthenticatedHostScope,
    document: Option<Arc<Mutex<Option<DocumentStamp>>>>,
    work_ready: std::sync::Arc<std::sync::atomic::AtomicU64>,
    work_expected: std::sync::Arc<std::sync::atomic::AtomicU64>,
    work_account: std::sync::Arc<std::sync::atomic::AtomicU64>,
    work_expected_account: std::sync::Arc<std::sync::atomic::AtomicU64>,
) -> Server {
    let state = Arc::new(BridgeState { turn: Mutex::new(None), generation: AtomicU64::new(0) });
    state.begin(active);
    Server::with_forwarded_authority(Box::new(ChatBackend {
        tickets: true,
        tools, state, events: Arc::default(), next_call: Arc::default(),
        provenance: Some(HostProvenance::new_in(scope, crate::i18n::Locale::for_language(""))), forwarded: None, helper: None, acp_document: None,
        turn_document: document,
        turn_pin: None,
        work_ready, work_expected, work_account, work_expected_account,
    }))
}

/// A host test whose turn was given `turn_document` for its current turn, while the window's
/// stamp (the `document` slot) keeps advancing as UI polling writes it.
#[cfg(feature = "test-support")]
pub(super) fn test_in_app_server_at_turn(
    tools: Sender<ControlRequest>, active: Arc<AtomicBool>, scope: AuthenticatedHostScope,
    turn_document: Option<DocumentStamp>,
    document: Option<Arc<Mutex<Option<DocumentStamp>>>>,
    work_ready: std::sync::Arc<std::sync::atomic::AtomicU64>,
    work_expected: std::sync::Arc<std::sync::atomic::AtomicU64>,
    work_account: std::sync::Arc<std::sync::atomic::AtomicU64>,
    work_expected_account: std::sync::Arc<std::sync::atomic::AtomicU64>,
) -> Server {
    let state = Arc::new(BridgeState { turn: Mutex::new(None), generation: AtomicU64::new(0) });
    state.begin(active);
    Server::with_forwarded_authority(Box::new(ChatBackend {
        tickets: true,
        tools, state, events: Arc::default(), next_call: Arc::default(),
        provenance: Some(HostProvenance::new_in(scope, crate::i18n::Locale::for_language(""))), forwarded: None, helper: None, acp_document: None,
        turn_document: document,
        turn_pin: Some(Arc::new(Mutex::new(turn_document))),
        work_ready, work_expected, work_account, work_expected_account,
    }))
}

/// Host tests: an in-app bridge with no host provenance, as a lane that cannot prove the
/// desktop's account gets it.
#[cfg(feature = "test-support")]
pub(super) fn test_in_app_server_without_provenance(
    tools: Sender<ControlRequest>, active: Arc<AtomicBool>,
    document: Option<Arc<Mutex<Option<DocumentStamp>>>>,
    work_ready: std::sync::Arc<std::sync::atomic::AtomicU64>,
    work_expected: std::sync::Arc<std::sync::atomic::AtomicU64>,
    work_account: std::sync::Arc<std::sync::atomic::AtomicU64>,
    work_expected_account: std::sync::Arc<std::sync::atomic::AtomicU64>,
) -> Server {
    let state = Arc::new(BridgeState { turn: Mutex::new(None), generation: AtomicU64::new(0) });
    state.begin(active);
    Server::new(Box::new(ChatBackend {
        tickets: false,
        tools, state, events: Arc::default(), next_call: Arc::default(),
        provenance: None, forwarded: None, helper: None, acp_document: None, turn_document: document,
        turn_pin: None,
        work_ready, work_expected, work_account, work_expected_account,
    }))
}

/// Serve one ACP reverse request on a worker. The child supplies only the
/// tool and arguments; transport, account scope, document, and cancellation
/// are supplied by the desktop. This uses the same server as the inherited lane.
/// The flag says the call may have changed the design (or its outcome is unknown):
/// such a turn must not be replayed automatically after a provider sign-in.
pub(crate) fn serve_acp_cad(
    tools: Sender<ControlRequest>,
    tickets: bool,
    check: Option<BridgeScopeCheck>,
    ready: Arc<std::sync::atomic::AtomicU64>,
    expected: Arc<std::sync::atomic::AtomicU64>,
    account: Arc<std::sync::atomic::AtomicU64>,
    expected_account: Arc<std::sync::atomic::AtomicU64>,
    active: Arc<AtomicBool>,
    document: DocumentStamp,
    turn_pin: Option<Arc<Mutex<Option<DocumentStamp>>>>,
    working_dir: std::path::PathBuf,
    locale: crate::i18n::Locale,
    name: String,
    arguments: Value,
) -> (Result<Value, String>, bool) {
    let free = solidcraft_mcp::tool_is_free(&name);
    let provenance = check.and_then(|check| check()).filter(AuthenticatedHostScope::is_provable)
        .map(|scope| HostProvenance::new_in(scope, locale));
    let state = Arc::new(BridgeState { turn: Mutex::new(None), generation: AtomicU64::new(0) });
    state.begin(active);
    let backend = ChatBackend {
        tickets,
        tools,
        state,
        events: Arc::new(Mutex::new(VecDeque::new())),
        next_call: Arc::new(AtomicU64::new(0)),
        provenance: provenance.clone(),
        forwarded: None,
        helper: None,
        acp_document: Some(document),
        turn_document: None,
        turn_pin: turn_pin.clone(),
        work_ready: ready,
        work_expected: expected,
        work_account: account,
        work_expected_account: expected_account,
    };
    let mut server = if provenance.is_some() { Server::with_forwarded_authority(Box::new(backend)) } else { Server::new(Box::new(backend)) }
        .with_path_scope(Some(solidcraft_mcp::agent_scope([working_dir])));
    let mut reply = match server
        .handle(json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":arguments}}))
        .ok_or_else(|| "The desktop CAD worker did not answer".to_string())
    {
        Ok(reply) => reply,
        Err(error) => return (Err(error), !free),
    };
    if let Some(result) = reply.get_mut("result") {
        let result = result.take();
        let effect = !free && !proven_no_design_effect(&result);
        return (Ok(result), effect);
    }
    let error = reply.pointer("/error/message").and_then(Value::as_str).unwrap_or("The desktop CAD worker refused the request").to_string();
    (Err(error), !free)
}

/// The desktop CAD worker's backend for one tool call, bound to `stamp`, as [`serve_acp_cad`]
/// makes it but with no MCP server around it: for the app's tests of the bridge (INT-1531).
#[cfg(all(test, unix))]
pub(crate) fn acp_backend_for_tests(tools: Sender<ControlRequest>, stamp: DocumentStamp) -> Box<dyn Backend> {
    let state = Arc::new(BridgeState { turn: Mutex::new(None), generation: AtomicU64::new(0) });
    state.begin(Arc::new(AtomicBool::new(true)));
    Box::new(ChatBackend {
        tickets: false,
        tools,
        state,
        events: Arc::new(Mutex::new(VecDeque::new())),
        next_call: Arc::new(AtomicU64::new(0)),
        provenance: None,
        forwarded: None,
        helper: None,
        acp_document: Some(stamp),
        turn_document: None,
        turn_pin: None,
        work_ready: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        work_expected: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        work_account: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        work_expected_account: Arc::new(std::sync::atomic::AtomicU64::new(0)),
    })
}

/// Refusals the host made before any work: the document cannot have changed. The host's charged
/// refusal keeps `code: OP_REFUSED` and puts the reason in `reason`; a guard refusal puts its own
/// code in `code`.
fn proven_no_design_effect(result: &Value) -> bool {
    if result.get("noEffect").and_then(Value::as_bool) == Some(true) {
        return true;
    }
    let details = result.pointer("/structuredContent/errorDetails").or_else(|| result.pointer("/errorDetails"));
    details.is_some_and(before_work)
}

/// Whether a reply's `errorDetails` name a refusal the host made before any work.
fn before_work(details: &Value) -> bool {
    let reason = details.get("reason").and_then(Value::as_str);
    let code = details.get("code").and_then(Value::as_str).filter(|code| *code != "OP_REFUSED");
    reason.or(code).is_some_and(|code| {
        matches!(
            code,
            "STALE_DOCUMENT"
                | "STALE_PROJECT"
                | "PROJECT_UNAVAILABLE"
                | "INVALID_REQUEST"
                | "FORBIDDEN"
                | "CANCELLED"
                | "AUTH_REQUIRED"
                | "AUTH_UNAVAILABLE"
                | "UNSAFE_TO_START"
                | "OPERATION_CONFLICT"
                | "CAPABILITY_DENIED"
                // The Work Items refusal for a window that cannot take the call now: it was
                // decided before anything was captured, so the design cannot have changed.
                | "WORK_NOT_AVAILABLE"
        )
    })
}

/// The host end of the runtime's bridge lane.
pub(crate) struct HostBridge {
    #[cfg(unix)]
    host: UnixStream,
    #[cfg(unix)]
    child: Option<UnixStream>,
    state: Arc<BridgeState>,
    error: Arc<Mutex<Option<String>>>,
    events: Arc<Mutex<VecDeque<Event>>>,
    provenance: Arc<OnceLock<HostProvenance>>,
    /// The window stamp this lane last saw, written each frame by its backend. It is the fallback
    /// for a Work Items call when the turn has no pin; UI polling must not advance the turn's.
    document: Arc<Mutex<Option<DocumentStamp>>>,
    /// The design revision given to the agent for its current turn, written when the turn starts
    /// and never by UI polling. A Work Items call is judged against this revision.
    turn_pin: Arc<Mutex<Option<DocumentStamp>>>,
}

impl HostBridge {
    /// Create the lane and start serving MCP on the host end. `tools` is the chat's existing
    /// control queue; test fixtures may supply their own provenance.
    #[cfg(test)]
    pub(crate) fn open(tools: Sender<ControlRequest>, provenance: Option<HostProvenance>) -> Result<Self, String> {
        let slot = Arc::new(OnceLock::new());
        if let Some(provenance) = provenance {
            let _ = slot.set(provenance);
        }
        Self::open_lane(tools, false, slot, None, Arc::new(std::sync::atomic::AtomicU64::new(0)),
            Arc::new(std::sync::atomic::AtomicU64::new(0)),
            Arc::new(std::sync::atomic::AtomicU64::new(0)),
            Arc::new(std::sync::atomic::AtomicU64::new(0)),
            crate::i18n::Locale::for_language(""))
    }

    /// Run the host's live credential check on the MCP worker immediately before choosing the
    /// server's authority. A missing or failed check preserves the default closed server.
    pub(crate) fn open_checked(tools: Sender<ControlRequest>, tickets: bool, check: Option<BridgeScopeCheck>,
        ready: Arc<std::sync::atomic::AtomicU64>, expected: Arc<std::sync::atomic::AtomicU64>,
        account: Arc<std::sync::atomic::AtomicU64>, expected_account: Arc<std::sync::atomic::AtomicU64>,
        locale: crate::i18n::Locale) -> Result<Self, String> {
        Self::open_lane(tools, tickets, Arc::new(OnceLock::new()), check, ready, expected, account, expected_account, locale)
    }

    fn open_lane(tools: Sender<ControlRequest>, tickets: bool, provenance: Arc<OnceLock<HostProvenance>>, check: Option<BridgeScopeCheck>,
        ready: Arc<std::sync::atomic::AtomicU64>, expected: Arc<std::sync::atomic::AtomicU64>,
        account: Arc<std::sync::atomic::AtomicU64>, expected_account: Arc<std::sync::atomic::AtomicU64>,
        locale: crate::i18n::Locale) -> Result<Self, String> {
        #[cfg(not(unix))]
        {
            let _ = (tools, tickets, provenance, check, ready, expected, account, expected_account, locale);
            return Err("the Mastra bridge lane is unavailable on this platform".into());
        }
        #[cfg(unix)]
        {
            let (host, child) = UnixStream::pair().map_err(|error| format!("the Mastra bridge lane could not be created: {error}"))?;
            if !inheritable(child.as_raw_fd()) {
                return Err("the Mastra bridge descriptor is below fd 3 and cannot be inherited safely".into());
            }
            clear_cloexec(&child)?;
            host.set_nonblocking(false).map_err(|error| error.to_string())?;
            child.set_nonblocking(false).map_err(|error| error.to_string())?;
            let state = Arc::new(BridgeState { turn: Mutex::new(None), generation: AtomicU64::new(0) });
            let error = Arc::new(Mutex::new(None));
            let reader = host.try_clone().map_err(|error| format!("the Mastra bridge lane could not be cloned: {error}"))?;
            let writer = host.try_clone().map_err(|error| format!("the Mastra bridge lane could not be cloned: {error}"))?;
            let events = Arc::new(Mutex::new(VecDeque::new()));
            let document = Arc::new(Mutex::new(None));
            let turn_pin = Arc::new(Mutex::new(None));
            let mut backend = ChatBackend {
                tickets,
                tools,
                state: Arc::clone(&state),
                events: Arc::clone(&events),
                next_call: Arc::new(AtomicU64::new(0)),
                provenance: None,
                forwarded: None,
                helper: None,
                acp_document: None,
                turn_document: Some(Arc::clone(&document)),
                turn_pin: Some(Arc::clone(&turn_pin)),
                // Plan 3 supplies the native readiness check and human controls.
                work_ready: ready,
        work_expected: expected,
        work_account: account,
        work_expected_account: expected_account,
            };
            let reported = Arc::clone(&error);
            let close_state = Arc::clone(&state);
            let lane_provenance = Arc::clone(&provenance);
            std::thread::Builder::new()
                .name("mastra-bridge".into())
                .spawn(move || {
                    if let Some(scope) = check.and_then(|check| check()).filter(AuthenticatedHostScope::is_provable) {
                        let _ = lane_provenance.set(HostProvenance::new_in(scope, locale));
                    }
                    backend.provenance = lane_provenance.get().cloned();
                    let mut server = match lane_provenance.get() {
                        Some(_) => Server::with_forwarded_authority(Box::new(backend)),
                        None => Server::new(Box::new(backend)),
                    };
                    let failure = match server.serve(BufReader::new(reader), BufWriter::new(writer)) {
                        // EOF after the runtime normally retired its turn is not an error.
                        Ok(()) if close_state.current().is_err() => None,
                        Ok(()) => Some("the Mastra bridge lane closed during a turn".to_string()),
                        Err(failure) => Some(format!("the Mastra bridge stopped: {failure}")),
                    };
                    if let Some(failure) = failure
                        && let Ok(mut slot) = reported.lock()
                    {
                        *slot = Some(failure);
                    }
                })
                .map_err(|error| format!("the Mastra bridge server could not start: {error}"))?;
            Ok(Self { host, child: Some(child), state, error, events, provenance, document, turn_pin })
        }
    }

    /// The window stamp the lane last saw: a Work Items call it forwards is pinned to this design.
    pub(crate) fn set_document(&self, document: Option<DocumentStamp>) {
        if let Ok(mut slot) = self.document.lock() {
            *slot = document;
        }
    }

    /// The design revision the lane gave the agent for its current turn: the only stamp a Work
    /// Items call from that turn may be judged against.
    pub(crate) fn set_turn_document(&self, document: Option<DocumentStamp>) {
        if let Ok(mut slot) = self.turn_pin.lock() {
            *slot = document;
        }
    }

    /// The inherited descriptor number the runtime must receive.
    #[cfg(unix)]
    pub(crate) fn child_fd(&self) -> RawFd {
        self.child.as_ref().map(AsRawFd::as_raw_fd).unwrap_or(-1)
    }

    #[cfg(not(unix))]
    pub(crate) fn child_fd(&self) -> i32 {
        -1
    }

    #[cfg(all(test, unix))]
    pub(crate) fn take_child(&mut self) -> Option<UnixStream> {
        self.child.take()
    }

    /// Close the parent's copy after the child spawned; the child owns its inherited copy now.
    pub(crate) fn release_child(&mut self) {
        #[cfg(unix)]
        {
            self.child.take();
        }
    }

    /// Begin the turn the lane may serve. Returns a generation used to end only that turn.
    pub(crate) fn begin_turn(&self, active: Arc<AtomicBool>) -> u64 {
        self.state.begin(active)
    }

    pub(crate) fn end_turn(&self, generation: u64) {
        self.state.end(generation);
    }

    pub(crate) fn cancel_turn(&self) {
        self.state.cancel();
    }

    pub(crate) fn take_error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|mut error| error.take())
    }

    pub(crate) fn take_events(&self) -> Vec<Event> {
        self.events.lock().map(|mut events| events.drain(..).collect()).unwrap_or_default()
    }

    /// The authenticated host scope this lane can bind. `None` keeps it closed.
    pub(crate) fn scope(&self) -> Option<AuthenticatedHostScope> {
        self.provenance.get().map(|provenance| provenance.scope().clone())
    }

    /// Mint one logical call for the host bridge itself. Tests and the host composition root use
    /// this to prove that sub-steps share an id while separate calls do not.
    #[cfg(test)]
    pub(crate) fn begin_logical_call(&self, entry: EntryCategory, tool: &str) -> Result<LogicalCall, String> {
        self.provenance.get().ok_or_else(|| "the bridge has no authenticated host provenance".to_string())?.begin_logical_call(entry, tool)
    }

    /// How many logical operations this lane has minted (test evidence only).
    #[cfg(test)]
    pub(crate) fn minted_operations(&self) -> usize {
        self.provenance.get().map_or(0, HostProvenance::minted)
    }
}

impl Drop for HostBridge {
    fn drop(&mut self) {
        self.state.cancel();
        #[cfg(unix)]
        {
            self.child.take();
            // Shut down the socket, not just this handle: the server thread has its own clone
            // blocked on read and must see EOF so this thread does not outlive the backend.
            let _ = self.host.shutdown(std::net::Shutdown::Both);
        }
    }
}

fn push_event(events: &Mutex<VecDeque<Event>>, event: Event) {
    if let Ok(mut events) = events.lock() {
        if events.len() >= 64 {
            events.pop_front();
        }
        events.push_back(event);
    }
}

fn bridge_result(id: &str, title: &str, ok: bool, output: Option<&str>) -> Event {
    Event::Tool {
        id: id.to_owned(),
        title: Some(title.to_owned()),
        kind: Some("bridge".into()),
        status: Some(if ok { ToolStatus::Completed } else { ToolStatus::Failed }),
        input: None,
        output: output.map(bounded),
    }
}

fn bounded_json(value: &Value) -> String {
    bounded(&value.to_string())
}

fn bounded(text: &str) -> String {
    let mut out: String = text.chars().take(64 << 10).collect();
    if out.len() < text.len() {
        out.push('…');
    }
    out
}

#[cfg(unix)]
fn inheritable(fd: RawFd) -> bool {
    fd >= 3
}

#[cfg(unix)]
fn clear_cloexec(stream: &UnixStream) -> Result<(), String> {
    use nix::fcntl::{FcntlArg, FdFlag, fcntl};
    fcntl(stream, FcntlArg::F_SETFD(FdFlag::empty()))
        .map(|_| ())
        .map_err(|error| format!("the Mastra bridge descriptor could not be inherited: {error}"))
}

/// Whether the actual MCP tool schemas advertise the guarded `expectedDocument` path.
pub(crate) fn guarded_capabilities() -> (bool, bool) {
    let tools = solidcraft_mcp::tool_definitions();
    let guarded = |name: &str| {
        tools.iter().any(|tool| {
            tool.get("name").and_then(Value::as_str) == Some(name)
                && tool
                    .get("inputSchema")
                    .and_then(|schema| schema.get("properties"))
                    .and_then(|properties| properties.get("expectedDocument"))
                    .is_some()
        })
    };
    (guarded("execute"), guarded("batch"))
}

/// The launch argument the runtime uses to report the same guarded capabilities in `hello`.
pub(crate) fn capability_argument() -> Option<String> {
    let (execute, batch) = guarded_capabilities();
    if !execute && !batch {
        return None;
    }
    let list = match (execute, batch) {
        (true, true) => "execute,batch",
        (true, false) => "execute",
        (false, true) => "batch",
        (false, false) => return None,
    };
    Some(format!("--bridge-capabilities={list}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(unix)]
    fn the_host_end_serves_mcp_initialize_over_the_inherited_lane() {
        use std::io::{BufRead, BufReader, Write};
        let (tools, _rx) = std::sync::mpsc::channel();
        let mut bridge = HostBridge::open(tools, None).expect("the bridge opens");
        let child = bridge.take_child().expect("the child end");
        let active = Arc::new(AtomicBool::new(true));
        bridge.begin_turn(Arc::clone(&active));
        let mut writer = child.try_clone().expect("clone");
        let mut reader = BufReader::new(child);
        writer
            .write_all(br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#)
            .expect("write");
        writer.write_all(b"\n").expect("newline");
        writer.flush().expect("flush");
        let mut line = String::new();
        reader.read_line(&mut line).expect("read");
        assert!(line.contains("\"serverInfo\""), "{line}");
    }

    #[test]
    #[cfg(unix)]
    fn a_closed_bridge_lane_reports_an_actionable_error() {
        let (tools, _rx) = std::sync::mpsc::channel();
        let mut bridge = HostBridge::open(tools, None).expect("the bridge opens");
        bridge.begin_turn(Arc::new(AtomicBool::new(true)));
        drop(bridge.take_child());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while bridge.take_error().is_none() {
            assert!(std::time::Instant::now() < deadline, "the closed lane never reported");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    #[cfg(unix)]
    fn stdio_descriptors_are_not_accepted_as_the_bridge_fd() {
        assert!(!inheritable(0));
        assert!(!inheritable(1));
        assert!(!inheritable(2));
        assert!(inheritable(3));
    }

    #[test]
    fn guarded_capabilities_match_the_mcp_schemas() {
        let (execute, batch) = guarded_capabilities();
        assert!(execute && batch, "the existing MCP execute/batch tools carry expectedDocument");
        assert_eq!(capability_argument().as_deref(), Some("--bridge-capabilities=execute,batch"));
    }

    /// The host's charged refusal keeps `code: OP_REFUSED` and names the cause in `reason`. It
    /// proves no effect just as a guard's own `STALE_DOCUMENT` code does.
    #[test]
    fn a_host_refusal_proves_no_design_effect() {
        let refused = json!({"content":[{"type":"text","text":"no"}],"isError":true,
            "structuredContent":{"error":"no authority","errorDetails":{"code":"OP_REFUSED","reason":"AUTH_UNAVAILABLE"}}});
        assert!(proven_no_design_effect(&refused));
        let stale = json!({"isError":true,"structuredContent":{"error":"changed","errorDetails":{"code":"STALE_DOCUMENT"}}});
        assert!(proven_no_design_effect(&stale));
        assert!(!proven_no_design_effect(&json!({"isError":true,"structuredContent":{"code":"OP_OUTCOME_UNKNOWN"}})));
        assert!(!proven_no_design_effect(&json!({"isError":false,"structuredContent":{"result":{}}})));
    }
}
