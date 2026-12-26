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
use solidcraft_engine::schema::ParamCheck;
use solidcraft_mcp::{Backend, GuardedCallError, GuardedReply, Server};

use super::backend::{Event, ToolStatus};
use crate::control::ControlRequest;

#[cfg(unix)]
use std::os::unix::io::{AsRawFd, RawFd};
#[cfg(unix)]
use std::os::unix::net::UnixStream;

/// Longest a single MCP tool call may wait for the app's answer.
const CALL_TIMEOUT: Duration = Duration::from_secs(3_600);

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
    tools: Sender<ControlRequest>,
    state: Arc<BridgeState>,
    events: Arc<Mutex<VecDeque<Event>>>,
    next_call: Arc<AtomicU64>,
    /// The ACP worker binds each request to the stamp captured by the owning window.
    acp_document: Option<DocumentStamp>,
    /// The published free helper (or `@resource`) this host MCP tool call belongs to.
    helper: Option<String>,
}

impl ChatBackend {
    fn raw_call(&mut self, method: &str, mut params: Value) -> Result<Value, String> {
        let turn = self.state.current()?;
        let mut stamped = false;
        if let Some(envelope) = params.as_object_mut() {
            if let Some(stamp) = self.acp_document.as_ref() {
                let guarded = matches!(method, "engine.execute" | "engine.batch" | "document.inspect" | "document.revision");
                if guarded && envelope.get("expectedDocument").is_none() {
                    envelope.insert("expectedDocument".into(), json!({"documentId": stamp.document_id, "revision": stamp.revision.to_string()}));
                    stamped = true;
                }
            }
            // A view change names no file (INT-1651): the screenshot helper's `ui.view` must stay
            // exactly `{view}` to be a free helper, and the folders would only make it refused.
            if (self.acp_document.is_some() || self.helper.is_some())
                && method != "ui.view"
                && let Some(scope) = solidcraft_engine::io::vfs::current_scope()
            {
                envelope.insert("allow_paths".into(), json!(scope.roots().iter().map(|root| root.to_string_lossy()).collect::<Vec<_>>()));
                envelope.insert("design_folders".into(), json!(scope.design_roots().iter().map(|root| root.to_string_lossy()).collect::<Vec<_>>()));
            }
        }
        let call = self.next_call.fetch_add(1, Ordering::Relaxed).saturating_add(1);
        let id = format!("bridge:{call}");
        let title = format!("mcp.{method}");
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
        let (mut request, reply) = match self.helper.as_deref() {
            Some(helper) => ControlRequest::trusted_bridge_helper(method, params, helper),
            None => ControlRequest::trusted_bridge(method, params),
        };
        request.chat_turn = Some(turn.active);
        if self.tools.send(request).is_err() {
            push_event(&self.events, bridge_result(&id, &title, false, Some("the agent chat bridge is closed")));
            return Err("not run: the agent chat bridge is closed".into());
        }
        match reply.recv_timeout(CALL_TIMEOUT) {
            Ok(value) => {
                let ok = value.get("ok").and_then(Value::as_bool) == Some(true);
                let text = bounded_json(&value);
                push_event(&self.events, bridge_result(&id, &title, ok, Some(&text)));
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
                }
                Ok(value)
            }
            Err(_) => {
                push_event(&self.events, bridge_result(&id, &title, false, Some("the Intcad chat bridge did not answer")));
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
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let raw = self.raw_call(method, params)?;
        self.legacy(&raw)
    }

    fn call_guarded(&mut self, method: &str, params: Value) -> Result<GuardedReply, GuardedCallError> {
        solidcraft_mcp::validate_guarded_request(method, &params)?;
        let raw = self.raw_call(method, params).map_err(GuardedCallError::CommandFailed)?;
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

    fn begin_tool_call(&mut self, helper: Option<&str>) {
        self.helper = helper.map(str::to_owned);
    }

    fn end_tool_call(&mut self) {
        self.helper = None;
    }
}

/// Host tests: an in-app MCP server over the chat's control queue.
#[cfg(feature = "test-support")]
pub(super) fn test_in_app_server(tools: Sender<ControlRequest>, active: Arc<AtomicBool>) -> Server {
    let state = Arc::new(BridgeState { turn: Mutex::new(None), generation: AtomicU64::new(0) });
    state.begin(active);
    Server::new(Box::new(ChatBackend { tools, state, events: Arc::default(), next_call: Arc::default(), acp_document: None, helper: None }))
        .with_path_scope(Some(solidcraft_mcp::agent_scope([super::working_dir()])))
}

/// Serve one ACP reverse request on a worker. The child supplies only the
/// tool and arguments; transport, document, and cancellation are supplied by the desktop.
/// This uses the same server as the inherited lane. The flag says the call may have changed the
/// design (or its outcome is unknown): such a turn must not be replayed automatically after a
/// provider sign-in.
pub(crate) fn serve_acp_cad(
    tools: Sender<ControlRequest>,
    active: Arc<AtomicBool>,
    document: DocumentStamp,
    working_dir: std::path::PathBuf,
    name: String,
    arguments: Value,
) -> (Result<Value, String>, bool) {
    let free = solidcraft_mcp::tool_is_free(&name);
    let state = Arc::new(BridgeState { turn: Mutex::new(None), generation: AtomicU64::new(0) });
    state.begin(active);
    let backend = ChatBackend {
        tools,
        state,
        events: Arc::new(Mutex::new(VecDeque::new())),
        next_call: Arc::new(AtomicU64::new(0)),
        acp_document: Some(document),
        helper: None,
    };
    let mut server = Server::new(Box::new(backend))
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
        tools,
        state,
        events: Arc::new(Mutex::new(VecDeque::new())),
        next_call: Arc::new(AtomicU64::new(0)),
        acp_document: Some(stamp),
        helper: None,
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
}

impl HostBridge {
    /// Create the lane and start serving MCP on the host end. `tools` is the chat's existing
    /// control queue.
    pub(crate) fn open(tools: Sender<ControlRequest>) -> Result<Self, String> {
        #[cfg(not(unix))]
        {
            let _ = tools;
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
            let backend = ChatBackend {
                tools,
                state: Arc::clone(&state),
                events: Arc::clone(&events),
                next_call: Arc::new(AtomicU64::new(0)),
                acp_document: None,
                helper: None,
            };
            let reported = Arc::clone(&error);
            let close_state = Arc::clone(&state);
            std::thread::Builder::new()
                .name("mastra-bridge".into())
                .spawn(move || {
                    let mut server = Server::new(Box::new(backend))
                        .with_path_scope(Some(solidcraft_mcp::agent_scope([super::working_dir()])));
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
            Ok(Self { host, child: Some(child), state, error, events })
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
        let mut bridge = HostBridge::open(tools).expect("the bridge opens");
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
        let mut bridge = HostBridge::open(tools).expect("the bridge opens");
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
