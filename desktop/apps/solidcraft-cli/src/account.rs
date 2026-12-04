//! Headless account composition. Programmatic calls never start a sign-in or open a browser.
//! The CLI may use the existing product session from the origin-bound OS credential store.
//! A reachable app control port or a request field is never authority for a charged tool.

use std::fs::File;
use std::time::{Duration, SystemTime};

use intcad_entitlement::{
    AuthenticatedHostScope, BudgetTable, Capability, EntryCategory, MonotonicClock, MonotonicInstant, OperationId, Refusal, RefusalCode,
    TrustedContext,
};
use solidcraft_account_native::{
    ACCOUNT_KEYRING_SERVICE, AccountPaths, CredentialSession, DeviceCodeFlow, DeviceCodeMode, DeviceCodePrompt, IdentityDomain, IdentityLifecycle,
    KeyringStore, MemorySession, NoPersistentStore, SessionBilling, StatusSessionVerifier, SystemIdentityClock, UreqDeviceCodeTransport,
    UreqTransport, WireConnection, WorkOsPublicClient,
};
use solidcraft_engine::io::vfs::PathScope;
use solidcraft_mcp::{Backend, Server, ToolCallContext};
use solidcraft_suspend_clock::SuspendClock;

/// A session that refuses every durable write: for a headless process with no secure store.
pub fn no_persistent_session() -> CredentialSession {
    CredentialSession::new(Box::new(NoPersistentStore))
}

/// The explicit short session: process memory only, gone when the process exits.
#[allow(dead_code)] // used by the explicit login seam below, which has no shipped command yet
pub fn process_memory_session() -> CredentialSession {
    CredentialSession::new(Box::new(MemorySession::default()))
}

/// Ordinary program paths must use this and surface the refusal; they must not begin a flow.
#[allow(dead_code)] // the shipped CLI has no explicit sign-in command yet
pub fn programmatic_login() -> Result<DeviceCodePrompt, Refusal> {
    Err(Refusal::new(RefusalCode::AuthRequired, "an explicit sign-in command is required"))
}

/// Start an explicitly requested device-code sign-in. The caller polls and completes the returned
/// flow; the prompt contains the verification URL and user code, never the device code.
#[allow(dead_code)] // the shipped CLI has no explicit sign-in command yet; programmatic calls never start one
pub fn begin_explicit_device_login(client_id: &str) -> Result<(DeviceCodeFlow<UreqDeviceCodeTransport>, DeviceCodePrompt), Refusal> {
    let client = WorkOsPublicClient::new(client_id).ok_or_else(|| Refusal::new(RefusalCode::AuthRequired, "no WorkOS client id is configured"))?;
    let mut flow = DeviceCodeFlow::new(client, UreqDeviceCodeTransport::new(), process_memory_session(), DeviceCodeMode::Explicit);
    let prompt = flow.start()?;
    Ok((flow, prompt))
}

/// Open the same origin-bound secure store under the same process lock as desktop.
/// No runtime setting or MCP argument controls the destination of a bearer.
pub fn configured_billing() -> Option<(SessionBilling, File)> {
    let connection = WireConnection::product_origin(option_env!("INTCAD_PRODUCT_HTTPS_ORIGIN")?, env!("CARGO_PKG_VERSION")).ok()?;
    let clock = BootClock::default();
    clock.sample()?;
    let paths = AccountPaths::for_current_user()?;
    let root = paths.root();
    let (journal, lock) = AccountPaths::lock_existing(root)?;
    let service = format!("{ACCOUNT_KEYRING_SERVICE} [{}]", connection.base_url());
    let transport = || UreqTransport::with_limits(Duration::from_secs(5), Duration::from_secs(3));
    let billing =
        SessionBilling::new(CredentialSession::new(Box::new(KeyringStore::new(&service))), connection.clone(), Box::new(transport()), journal, clock);
    // Without the build-time public client ID, keep the legacy status-verified
    // product session path; it cannot refresh. A configured but unusable identity
    // must not fall back to that path.
    let billing = if let Some(client_id) = option_env!("INTCAD_WORKOS_PUBLIC_CLIENT_ID") {
        let identity = IdentityDomain::new("desktop", client_id, connection.base_url()).and_then(|domain| {
            IdentityLifecycle::new(
                domain,
                Box::new(KeyringStore::new(service)),
                connection.clone(),
                Box::new(StatusSessionVerifier::new(transport(), connection)),
                Box::new(SystemIdentityClock::new()),
                root.to_owned(),
            )
            .ok()
        });
        match identity {
            Some(mut identity) => {
                identity.set_refresh_preserves_binding(true);
                billing.with_identity(identity)
            }
            None => billing.with_unavailable_identity(),
        }
    } else {
        billing
    };
    Some((billing, lock))
}

/// The native monotonic epoch includes suspend. A missing or contradictory reading expires leases.
#[derive(Default)]
struct BootClock(SuspendClock);

impl BootClock {
    fn sample(&self) -> Option<MonotonicInstant> {
        self.0.read().map(|elapsed| MonotonicInstant::from_millis(0).saturating_add(elapsed))
    }
}

impl MonotonicClock for BootClock {
    fn now(&self) -> MonotonicInstant {
        self.sample().unwrap_or_else(|| MonotonicInstant::from_millis(0).saturating_add(Duration::MAX))
    }

    fn wall_now(&self) -> SystemTime {
        // Retain the existing conservative margin for leases derived from absolute timestamps.
        let now = SystemTime::now();
        now.checked_add(Duration::from_millis(10)).unwrap_or(now)
    }
}

/// Which production MCP backend a call reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McpRoute {
    /// An in-process headless session (`--headless`, `--in`). It may settle against the CLI's own
    /// authority when a reviewed billing adapter exists.
    Headless,
    /// The running app's control port (`--connect`, discovery, or the automatic backend that may
    /// switch to it). The external control contract does not forward a host-minted operation yet.
    GuiBridge,
}

/// The MCP-side account decision for the process.
///
/// It is built once before `serve_mcp`; a request cannot add, replace or widen it.
pub struct McpAccount {
    live: Option<(SessionBilling, File)>,
}

impl McpAccount {
    /// Read the host's authenticated scope from one credential session.
    ///
    /// All four facts must hold together: a usable secure store, no durable logout marker, an
    /// active product session (never a provider-only login), and a provable account/installation/
    /// session binding. A missing one leaves the scope `None`; the MCP server then keeps its
    /// default refusal. This mirrors the desktop startup gate without creating a second policy.
    pub fn configured() -> Self {
        Self { live: configured_billing().filter(|(billing, _)| billing.scope().is_some()) }
    }

    pub fn closed() -> Self {
        Self { live: None }
    }
}

/// Compose the MCP server from the host route and account decision.
///
/// Free helpers and protocol reads keep working through every route because the server's free
/// catalog answers them without an operation. A GUI-bridged charged call is refused before
/// dispatch: a reachable app is transport, not proven authority.
pub fn compose_mcp_server(
    backend: Box<dyn Backend>,
    path_scope: Option<PathScope>,
    account: McpAccount,
    route: McpRoute,
    budget: BudgetTable,
) -> Server {
    // Transport is not authority. The app's control port may be local and token-bearing,
    // but the CLI has no reviewed authenticated protocol that proves the app may settle a
    // charged call. Keep the pre-dispatch refusal.
    if route == McpRoute::GuiBridge {
        return Server::new(backend).with_path_scope(path_scope);
    }
    if let Some((billing, lock)) = account.live
        && let Some(scope) = billing.scope()
    {
        let backend = HostScopedBackend { inner: backend, scope, _keyring_lock: lock };
        return Server::new(Box::new(backend)).with_path_scope(path_scope).with_billing(Box::new(billing), budget);
    }
    Server::new(backend).with_path_scope(path_scope)
}

/// One in-process MCP backend that mints a host operation per charged tool call.
///
/// The server calls [`Backend::tool_context`] once before dispatch. The operation, capability,
/// entry and account/session binding come from the injected host scope; tool arguments are only
/// data. A free helper returns `None`, so the server never bills it.
struct HostScopedBackend {
    inner: Box<dyn Backend>,
    scope: AuthenticatedHostScope,
    _keyring_lock: File,
}

impl Backend for HostScopedBackend {
    fn call(&mut self, method: &str, params: serde_json::Value) -> Result<serde_json::Value, String> {
        self.inner.call(method, params)
    }

    fn call_guarded(&mut self, method: &str, params: serde_json::Value) -> Result<solidcraft_mcp::GuardedReply, solidcraft_mcp::GuardedCallError> {
        self.inner.call_guarded(method, params)
    }

    fn has_ui(&self) -> bool {
        self.inner.has_ui()
    }

    fn describe(&self) -> String {
        self.inner.describe()
    }

    fn design_path(&self) -> Option<String> {
        self.inner.design_path()
    }

    fn in_process(&self) -> bool {
        self.inner.in_process()
    }

    fn notice(&self) -> Option<String> {
        self.inner.notice()
    }

    fn param_check(&self) -> solidcraft_engine::schema::ParamCheck {
        self.inner.param_check()
    }

    fn tool_context(&self, tool: &str) -> Option<ToolCallContext> {
        if solidcraft_mcp::tool_is_free(tool) {
            return None;
        }
        let mut entropy = [0_u8; 16];
        getrandom::fill(&mut entropy).ok()?;
        let operation = OperationId::mint_from_entropy(&entropy).ok()?;
        let trusted = TrustedContext::mint(&self.scope, operation.as_str(), Capability::Mcp, EntryCategory::HeadlessMcp).ok()?;
        Some(ToolCallContext::from_trusted(trusted))
    }

    fn begin_tool_call(&mut self, context: Option<&ToolCallContext>, helper: Option<&str>) {
        self.inner.begin_tool_call(context, helper);
    }

    fn end_tool_call(&mut self) {
        self.inner.end_tool_call();
    }
}
