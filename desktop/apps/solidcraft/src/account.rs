//! Desktop account composition root (Task 11).
//!
//! The runtime owns the one credential session, the durable operation ledger, the conservative
//! budget and the monotonic clock, and installs the UI account port. It never opens a dialog or
//! the network on a render pass.
//!
//! Fail closed: the desktop wires an explicit sign-in action to the existing WorkOS device-code
//! flow and the reviewed `ServerVerifiedProductSession`, but this build ships no reviewed WorkOS
//! client id or product service origin. `DesktopAccountConfig` is the only source of those
//! values; without it the action refuses before any request. A verified session installs the
//! reviewed HTTP account service for the commit gate, but never promotes a provider token
//! implicitly and installs no model or chat authority. Ordinary CAD stays free and anonymous;
//! controlled entries keep their existing refusal until the host installs that service. A secure
//! store is probed before any session is restored, and sign-out, account switch or cancellation
//! ends the current attempt's authority immediately.

use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use solidcraft_account_native::{
    BootstrapPlatform, CredentialSession, DeviceCodeFlow, DeviceCodeMode, DeviceCodePoll, DeviceCodeTransport, FileOperationStore, FixedCredentials,
    HttpAccountService, IdentityDomain, IdentityError, IdentityLifecycle, IdentityStatus, IdentityTrigger, PRUNE_BATCH, ProductExchangeError,
    PrunedOperationStore, make_room_for_sign_out_marker, prune_terminal_operations,
    ProductSessionExchange, Secret, ServerVerifiedProductSession, StatusSessionVerifier, SystemIdentityClock, Transport, UreqDeviceCodeTransport,
    UreqTransport, WireConnection, WireCredentials, WorkOsPublicClient,
};
use intcad_entitlement::{
    AccountService, Admission, AuthenticatedHostScope, Availability, BillingResult, BudgetTable, Capability, CredentialErrorCode, EntryCategory,
    Grant, MonotonicClock, MonotonicInstant, OperationId, OperationStatus, OperationStore, Refusal, RefusalCode, SettlementIntent,
    UnsettledOperation,
};
use solidcraft_ui_egui::SolveApp;
use solidcraft_ui_egui::account::{
    AccountPort, AccountView, CommitAuthority, DeleteAccountGuide, DeviceCode, LifecycleEvent, OwnModelView, SignInState, State, Timestamp,
};

use crate::account_credits::{apply_credits, CreditSchedule, CreditSnapshot, SettlementReceipt, SettlementReporter};

#[derive(Clone, Default)]
struct RestartCancellation(Arc<AtomicBool>);
impl RestartCancellation {
    fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

type ProductTransportFactory = Arc<dyn Fn() -> Box<dyn Transport + Send + Sync> + Send + Sync>;

#[cfg(test)]
use legacy_device_tests::{BrowserOpener, DeviceTransportFactory, SignInConfig, SignInTiming};
#[cfg(test)]
pub(crate) use tests::live as live_account;
/// A rejected bearer needs status, refresh, then status again. Reserve five seconds per
/// request plus five seconds for local bookkeeping, all on the restart worker.
const RESTART_STATUS_TIMEOUT: Duration = Duration::from_secs(20);
const PRODUCT_REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const RESTART_STATUS_CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const IDENTITY_POLL_INTERVAL: Duration = Duration::from_secs(5);
// A bridge action can arrive while the background sign-in check is briefly re-verifying the
// same login and has paused new admissions (`identity_ready`). Wait for that check to finish
// before refusing; a revocation is refused at once and the wait is always bounded.
const ADMISSION_WAIT: Duration = Duration::from_secs(3);
const ADMISSION_WAIT_POLL: Duration = Duration::from_millis(10);

// Three five-second status requests and two five-second polling gaps, plus five
// seconds for local work. The monotonic deadline also covers a stalled worker.
const RESTORE_BUDGET: Duration = Duration::from_secs(30);
const RESTORE_MAX_FAILURES: u8 = 3;
const MAX_RESTART_WORKERS: usize = 4;
// One five-second WorkOS request plus a second to commit the replacement pair.
const RESTART_SHUTDOWN_TIMEOUT: Duration = PRODUCT_REQUEST_TIMEOUT.saturating_add(Duration::from_secs(1));

struct RestoreWindow {
    started: Instant,
    failures: u8,
    manual: bool,
}

#[derive(Default)]
struct RestartShared {
    /// The complete binding of an online-verified original pair. Presentation uses only its
    /// account label; the service installer requires the whole provable scope.
    scope: Option<AuthenticatedHostScope>,
    status: Option<IdentityStatus>,
    /// The last bounded check was refused because this build is too old for controlled work.
    version_unsupported: bool,
    retry_at: Option<Instant>,
    /// The automatic check could not tell whether the saved sign-in is still this sign-in
    /// ([`check_unsettled`]). It is not an answer; the next check asks again.
    unsettled: bool,
    /// The bounded check has finished, failed or been retired.
    done: bool,
}

/// Consecutive automatic checks that left the signed-in view's question open.
struct UnsettledChecks {
    started: Instant,
    failures: u8,
}

/// One bounded background restart check. It publishes the verified scope so the host can install
/// one account service for that exact session; it never invents a scope.
struct RestartJob {
    worker_id: std::thread::ThreadId,
    cancel: RestartCancellation,
    shared: Arc<Mutex<RestartShared>>,
}

/// The exact local facts a restart may try to verify: the account/installation/session scope plus
/// the two stored credentials that make it a complete pair. This is a candidate only; it never
/// backs presentation or authority.
#[derive(Clone, Debug)]
struct RestartBinding {
    scope: AuthenticatedHostScope,
    installation: Secret,
    /// The credential session's revocation generation when the binding was captured. A sign-out,
    /// switch or completed cleanup changes it, so a late result is discarded.
    generation: u64,
}

#[cfg(test)]
mod legacy_device_tests {
    use super::*;
    use solidcraft_account_native::{DeviceCodePrompt, ProductLogin};
    /// Explicit desktop sign-in configuration. Every value comes from the host; no origin is ever
    /// derived from a token, a response field or a guessed default, and no secret is baked in.
    #[derive(Clone, Debug)]
    pub(super) struct SignInConfig {
        pub(super) client: WorkOsPublicClient,
        pub(super) authkit: AuthKitOrigin,
        pub(super) product: WireConnection,
    }

    impl SignInConfig {
        pub(super) fn new(client_id: &str, authkit_origin: &str, product_origin: &str, client_version: &str) -> Result<Self, Refusal> {
            let client = WorkOsPublicClient::new(client_id).ok_or_else(|| account_unavailable("no WorkOS public client id is configured"))?;
            let authkit = AuthKitOrigin::new(authkit_origin).ok_or_else(|| account_unavailable("no trusted HTTPS AuthKit origin is configured"))?;
            let product = WireConnection::new(product_origin, client_version)
                .map_err(|_| account_unavailable("no trusted HTTPS product service origin is configured"))?;
            Ok(Self { client, authkit, product })
        }
    }

    /// A normalized HTTPS origin that a WorkOS verification page must match exactly.
    ///
    /// WorkOS returns the address of its own hosted page. The desktop trusts it only when its scheme,
    /// host and port equal the configured AuthKit origin; a path, query or fragment on the response
    /// does not change the origin.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(super) struct AuthKitOrigin {
        pub(super) origin: String,
    }

    impl AuthKitOrigin {
        pub(super) fn new(raw: &str) -> Option<Self> {
            let raw = raw.trim();
            // Configuration names an origin only, with no path, query or fragment. The returned
            // verification page may of course carry a path; `matches` compares origins alone.
            let rest = raw.strip_prefix("https://")?;
            let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            if !(rest.len() == authority_end || rest.get(authority_end..) == Some("/")) {
                return None;
            }
            normalized_https_origin(raw).map(|origin| Self { origin })
        }

        pub(super) fn matches(&self, uri: &str) -> bool {
            normalized_https_origin(uri).is_some_and(|origin| origin == self.origin)
        }
    }

    /// Parse only `https://host[:port]` (or that followed by `/`, `?` or `#`) and return a normalized
    /// lowercase origin. Userinfo, plain HTTP, control bytes and empty hosts are rejected.
    pub(super) fn normalized_https_origin(raw: &str) -> Option<String> {
        let rest = raw.strip_prefix("https://")?;
        if rest.is_empty() || rest.chars().any(|character| character.is_control() || character.is_whitespace() || matches!(character, '\\' | '@')) {
            return None;
        }
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if authority.is_empty() || authority.len() > 255 {
            return None;
        }
        let authority = authority.to_ascii_lowercase();
        let authority = authority.strip_suffix(":443").unwrap_or(&authority);
        let host = authority.split(':').next().unwrap_or_default();
        if host.is_empty() || !host.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-') {
            return None;
        }
        if let Some((host_part, port)) = authority.rsplit_once(':') {
            if host_part.is_empty() || host_part.contains(':') || port.is_empty() || port.len() > 5 || !port.bytes().all(|byte| byte.is_ascii_digit())
            {
                return None;
            }
            port.parse::<u16>().ok().filter(|port| *port != 0)?;
        }
        Some(format!("https://{authority}"))
    }

    /// A cancellation flag that wakes the worker immediately, so no sign-in keeps polling for its
    /// server interval after the user switches accounts or closes the session.
    #[derive(Clone, Default)]
    pub(super) struct SignInCancellation {
        cancelled: Arc<AtomicBool>,
    }

    impl SignInCancellation {
        pub(super) fn cancel(&self) {
            self.cancelled.store(true, Ordering::SeqCst);
        }

        pub(super) fn is_cancelled(&self) -> bool {
            self.cancelled.load(Ordering::SeqCst)
        }
    }

    /// The worker's only time source. Tests supply a virtual clock; production waits on the
    /// cancellation-aware condition variable.
    pub(super) trait SignInTiming: Send + Sync {
        fn now(&self) -> Duration;
        fn wait(&self, interval: Duration, cancel: &SignInCancellation) -> bool;
    }

    pub(super) fn auth_required(message: &'static str) -> Refusal {
        Refusal::new(RefusalCode::AuthRequired, message)
    }

    /// Drive one explicit WorkOS device-code login through to a verified product session.
    ///
    /// Only this function sends sign-in requests: it starts the documented device authorization,
    /// shows the prompt for an explicit browser action, polls on the server's interval and slow-down
    /// backoff until the user approves or the code's lifetime ends, then stores the provider login and
    /// asks the configured product service to verify it. Cancellation is checked before every request
    /// and before either credential write, so a late result after sign-out or account switch writes
    /// nothing. The caller never replays a request that already completed.
    pub(super) fn drive_device_sign_in<D, P>(
        flow: &mut DeviceCodeFlow<D>,
        authkit: &AuthKitOrigin,
        product: &WireConnection,
        transport: P,
        timing: &dyn SignInTiming,
        cancel: &SignInCancellation,
        publish: &mut dyn FnMut(&DeviceCodePrompt),
    ) -> Result<ProductLogin, Refusal>
    where
        D: DeviceCodeTransport,
        P: Transport,
    {
        let started_at = timing.now();
        let prompt = flow.start()?;
        if !authkit.matches(prompt.verification_uri()) || prompt.verification_uri_complete().is_some_and(|uri| !authkit.matches(uri)) {
            return Err(account_unavailable("the sign-in service returned an untrusted verification address"));
        }
        let deadline = started_at.saturating_add(prompt.expires_in());
        publish(&prompt);
        let mut interval = prompt.interval();
        loop {
            if cancel.is_cancelled() {
                return Err(auth_required("the sign-in was cancelled"));
            }
            if timing.now() >= deadline {
                return Err(auth_required("the sign-in code expired"));
            }
            if !timing.wait(interval, cancel) {
                return Err(auth_required("the sign-in was cancelled"));
            }
            if timing.now() >= deadline {
                return Err(auth_required("the sign-in code expired"));
            }
            match flow.poll()? {
                DeviceCodePoll::Pending { interval: next } | DeviceCodePoll::SlowDown { interval: next } => interval = next,
                DeviceCodePoll::Authorized => break,
                DeviceCodePoll::Denied => return Err(auth_required("the sign-in was denied in the browser")),
                DeviceCodePoll::Expired => return Err(auth_required("the sign-in code expired")),
                DeviceCodePoll::Failed(_) => return Err(auth_required("the sign-in service rejected the request")),
            }
            if cancel.is_cancelled() {
                return Err(auth_required("the sign-in was cancelled"));
            }
        }
        // The browser approval may have arrived just as the session was retired. Check before the
        // provider write, and again before the product exchange, so a cancelled worker stops here.
        if cancel.is_cancelled() {
            return Err(auth_required("the sign-in was cancelled"));
        }
        flow.complete()?;
        if cancel.is_cancelled() {
            return Err(auth_required("the sign-in was cancelled"));
        }
        let exchange = ServerVerifiedProductSession::new(&transport, product.clone());
        let login =
            flow.session().activate_product_session(&exchange).map_err(|_| account_unavailable("the product service did not verify the sign-in"))?;
        // The product service has verified the exact WorkOS session. Only now does the desktop ask
        // the same trusted origin to issue its first installation identity. No account or installation
        // scope is invented before that response, and a malformed or failed bootstrap refuses the
        // sign-in rather than leaving a partially bound session.
        if cancel.is_cancelled() {
            return Err(auth_required("the sign-in was cancelled"));
        }
        let session = flow.session().clone();
        let mut account = HttpAccountService::with_transport(
            &transport,
            product.clone(),
            Box::new(session.clone()),
            Box::new(session),
            Box::new(SystemMonotonicClock::new()),
        );
        account
            .bootstrap_first_installation(current_bootstrap_platform(), None)
            .map_err(|_| account_unavailable("the installation could not be bound"))?;
        Ok(login)
    }

    pub(super) fn current_bootstrap_platform() -> BootstrapPlatform {
        if cfg!(target_os = "windows") {
            BootstrapPlatform::Windows
        } else if cfg!(target_os = "macos") {
            BootstrapPlatform::Macos
        } else {
            BootstrapPlatform::Linux
        }
    }

    pub(super) type DeviceTransportFactory = Arc<dyn Fn() -> Box<dyn DeviceCodeTransport + Send + Sync> + Send + Sync>;
    pub(super) type BrowserOpener = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;
}

/// The durable sign-out state read once before the window exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StartupLogout {
    /// No marker: ordinary signed-out or signed-in restore rules apply.
    Clear,
    /// A marker is readable and present. No prior identity or authority may be restored; the UI
    /// offers a recovery action that finishes the durable cleanup.
    ReadableTombstone,
    /// The marker or the secure store could not be read. Every account action stays closed.
    Unreadable,
}

/// Account facts read once before the window exists.
#[derive(Clone, Debug)]
pub struct AccountStartup {
    identity_setup_error: Option<IdentityError>,
    identity_initialized: bool,
    secure_store: bool,
    /// A readable durable sign-out marker, or an unreadable safety state. Either way startup
    /// refuses to restore or admit anything until cleanup or a reviewed sign-in clears it.
    logout: StartupLogout,
    candidate: Option<AuthenticatedHostScope>,
    restart: Option<RestartBinding>,
    restored: Option<AuthenticatedHostScope>,
}

impl AccountStartup {
    #[cfg(test)]
    fn logout_pending(&self) -> bool {
        self.logout != StartupLogout::Clear
    }
}

/// The reviewed values a desktop provider sign-in needs. Neither value comes from an environment
/// heuristic, a token field or a server response: the WorkOS public client id and the bare HTTPS
/// product origin are supplied by explicit configuration, and malformed values refuse to load.
#[derive(Clone)]
pub struct DesktopAccountConfig {
    client: WorkOsPublicClient,
    product: WireConnection,
    verification_origin: String,
}

impl DesktopAccountConfig {
    /// The only constructor: all three values must be explicit. No reviewed production values
    /// ship in this build, so `trusted_desktop_config` passes `None`; tests and a trusted release
    /// builder can use this seam without inventing a runtime or environment fallback.
    pub fn new(workos_public_client_id: &str, product_https_origin: &str, authkit_verification_origin: &str) -> Option<Self> {
        let client = WorkOsPublicClient::new(workos_public_client_id)?;
        let product = crate::keyring_store::product_connection(product_https_origin, env!("CARGO_PKG_VERSION"))?;
        let verification = WireConnection::new(authkit_verification_origin, env!("CARGO_PKG_VERSION")).ok()?;
        Some(Self { client, product, verification_origin: verification.base_url().to_owned() })
    }
}

/// The build-time account configuration for a trusted release. The release builder supplies the
/// public WorkOS client id, the exact AuthKit verification origin and the exact product HTTPS
/// origin as build environment values. They are compiled in, cannot be changed from preferences,
/// MCP, a design file or a server response, and a missing or malformed value fails closed before
/// any request or browser launch. Local builds normally have none of them.
#[cfg(not(target_os = "macos"))]
pub fn trusted_desktop_config() -> Option<DesktopAccountConfig> {
    config_from_build_values(
        option_env!("INTCAD_WORKOS_PUBLIC_CLIENT_ID"),
        option_env!("INTCAD_AUTHKIT_VERIFICATION_ORIGIN"),
        option_env!("INTCAD_PRODUCT_HTTPS_ORIGIN"),
    )
}

#[cfg(target_os = "macos")]
pub fn trusted_desktop_config() -> Option<DesktopAccountConfig> {
    // Read the actual constructor inputs from the record checked in each installed slice.
    // Without the barrier, LTO can fold a field into noncontiguous immediate stores.
    let record = std::hint::black_box(include_str!(concat!(env!("OUT_DIR"), "/macos-account-v1")));
    let (_, fields) = record.split_once('\0')?; // build.rs writes the v1 marker before the fields.
    let mut values = fields.strip_suffix("\0\x1e")?.split('\0');
    let (client, authkit, product) = (values.next()?, values.next()?, values.next()?);
    if values.next().is_some() {
        return None;
    }
    config_from_build_values(Some(client), Some(authkit), Some(product))
}

fn config_from_build_values(client: Option<&str>, authkit: Option<&str>, product: Option<&str>) -> Option<DesktopAccountConfig> {
    DesktopAccountConfig::new(client?, product?, authkit?)
}

/// The browser seam. The production launcher starts the system browser only for the exact
/// provider-issued HTTPS verification address of the current attempt.
pub trait BrowserLauncher: Send + Sync {
    /// `allowed_origin` is supplied by the host configuration; the launcher repeats the exact
    /// check rather than trusting its caller to have done so.
    fn open(&self, url: &str, allowed_origin: &str) -> Result<(), Refusal>;
}

struct SystemBrowserLauncher;

impl BrowserLauncher for SystemBrowserLauncher {
    fn open(&self, url: &str, allowed_origin: &str) -> Result<(), Refusal> {
        if !trusted_browser_url(url, allowed_origin) {
            return Err(Refusal::new(RefusalCode::AuthUnavailable, "the sign-in page is not the configured HTTPS origin"));
        }
        #[cfg(target_os = "windows")]
        let mut command = {
            let mut command = std::process::Command::new("rundll32.exe");
            command.args(["url.dll,FileProtocolHandler", url]);
            command
        };
        #[cfg(target_os = "macos")]
        let mut command = {
            let mut command = std::process::Command::new("open");
            command.arg(url);
            command
        };
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let mut command = {
            let mut command = std::process::Command::new("xdg-open");
            command.arg(url);
            command
        };
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        command.spawn().map_err(|_| Refusal::new(RefusalCode::AuthUnavailable, "the system browser could not be started"))?;
        Ok(())
    }
}

/// The exact `https://host[:port]` origin of a URL, or `None` when the URL is malformed or not
/// HTTPS. Credentials, whitespace, control characters and backslashes are refused.
fn https_origin(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    if rest.is_empty() || url.len() > 2048 || url.bytes().any(|byte| byte.is_ascii_control() || byte.is_ascii_whitespace() || byte == b'\\') {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    Some(format!("https://{authority}"))
}

/// Only the configured provider verification origin may reach the system browser. The address
/// still comes from the current device-code prompt, never from a caller.
fn trusted_browser_url(url: &str, allowed_origin: &str) -> bool {
    https_origin(url).is_some_and(|origin| origin == allowed_origin)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoginPhase {
    Idle,
    Starting,
    Waiting,
    Done,
    Expired,
    Failed(RefusalCode),
}

enum LoginStartError {
    Busy(Refusal),
    Refused(Refusal),
}

impl From<Refusal> for LoginStartError {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

struct LoginStatus {
    attempt: u64,
    phase: LoginPhase,
    challenge: Option<LoginChallenge>,
    challenge_received: bool,
    account: Option<String>,
    binding: Option<RestartBinding>,
}

struct LoginChallenge {
    prompt: DeviceCode,
    received_at: Instant,
    deadline: Instant,
}

impl Default for LoginStatus {
    fn default() -> Self {
        Self { attempt: 0, phase: LoginPhase::Idle, challenge: None, challenge_received: false, account: None, binding: None }
    }
}

impl LoginStatus {
    fn waiting_challenge(&self, attempt: u64) -> Result<&LoginChallenge, Refusal> {
        self.challenge
            .as_ref()
            .filter(|_| self.attempt == attempt && self.phase == LoginPhase::Waiting)
            .ok_or_else(|| Refusal::new(RefusalCode::AuthRequired, "no current sign-in verification address"))
    }
}

struct LoginTask {
    attempt: u64,
    client: WorkOsPublicClient,
    connection: WireConnection,
    verification_origin: String,
    credentials: CredentialSession,
    identity: IdentityLifecycle,
    status: Arc<Mutex<LoginStatus>>,
    persist_gate: Arc<Mutex<()>>,
    bootstrap_transport: Option<Box<dyn Transport + Send + Sync>>,
}

type LoginWait = dyn Fn(Duration, Instant, &dyn Fn() -> bool) -> bool + Sync;

/// Canceled attempts may still be inside one bounded provider request. Keep a small fixed number
/// of their handles so retry never joins a live worker on the window thread.
const MAX_LOGIN_WORKERS: usize = 4;

type LoginRunner = Arc<dyn Fn(LoginTask) -> Result<std::thread::JoinHandle<()>, Refusal> + Send + Sync>;

fn production_login_runner() -> LoginRunner {
    Arc::new(|mut task| {
        task.bootstrap_transport = Some(Box::new(UreqTransport::new()));
        std::thread::Builder::new()
            .name("intcad-account-login".into())
            .spawn(move || {
                let exchange = ServerVerifiedProductSession::new(UreqTransport::new(), task.connection.clone());
                run_login(task, UreqDeviceCodeTransport::new(), &exchange, &interruptible_wait);
            })
            .map_err(|_| Refusal::new(RefusalCode::AuthUnavailable, "the sign-in worker could not start"))
    })
}

/// Wait the provider's full interval, waking at most every 100 ms only to observe cancellation.
/// The endpoint is never polled before the provider's `interval` or `slow_down` interval elapsed.
fn interruptible_wait(duration: Duration, _deadline: Instant, canceled: &dyn Fn() -> bool) -> bool {
    let started = Instant::now();
    loop {
        if canceled() {
            return false;
        }
        let elapsed = started.elapsed();
        if elapsed >= duration {
            return true;
        }
        std::thread::sleep((duration - elapsed).min(Duration::from_millis(100)));
    }
}

/// Poll one explicit device-code attempt off the window thread. Network work never holds the
/// attempt fence; only the final credential write does, together with cancellation.
fn run_login<T: DeviceCodeTransport>(task: LoginTask, transport: T, exchange: &dyn ProductSessionExchange, wait: &LoginWait) {
    let LoginTask { attempt, client, connection, verification_origin, credentials, identity, status, persist_gate, bootstrap_transport } = task;
    let mut flow = DeviceCodeFlow::new(client, transport, credentials.clone(), DeviceCodeMode::Explicit);
    let prompt = match flow.start() {
        Ok(prompt) => prompt,
        Err(error) => {
            finish(&status, attempt, LoginPhase::Failed(error.code), None);
            return;
        }
    };
    let received_at = Instant::now();
    if !trusted_browser_url(prompt.verification_uri(), &verification_origin)
        || prompt.verification_uri_complete().is_some_and(|url| !trusted_browser_url(url, &verification_origin))
    {
        // The provider returned an address outside the configured AuthKit origin. Never publish
        // it to the UI or launch it.
        finish(&status, attempt, LoginPhase::Failed(RefusalCode::AuthUnavailable), None);
        return;
    }
    let Some(deadline) = received_at.checked_add(prompt.expires_in()) else {
        finish(&status, attempt, LoginPhase::Expired, None);
        return;
    };
    let expires_at = Timestamp(unix_seconds().saturating_add(prompt.expires_in().as_secs()));
    let code = DeviceCode {
        user_code: prompt.user_code().to_owned(),
        verification_uri: prompt.verification_uri().to_owned(),
        verification_uri_complete: prompt.verification_uri_complete().map(str::to_owned),
        expires_at,
    };
    if !publish_challenge(&status, attempt, LoginChallenge { prompt: code, received_at, deadline }) {
        return;
    }

    let mut interval = prompt.interval();
    loop {
        if !current(&status, attempt) {
            return;
        }
        if Instant::now() >= deadline {
            finish(&status, attempt, LoginPhase::Expired, None);
            return;
        }
        let now = Instant::now();
        let interval_end = now.checked_add(interval).unwrap_or(now);
        let wait_until = deadline.min(interval_end);
        let duration = wait_until.saturating_duration_since(now);
        let canceled = || !current(&status, attempt);
        if !wait(duration, wait_until, &canceled) {
            return;
        }
        if !current(&status, attempt) {
            return;
        }
        if Instant::now() >= deadline {
            finish(&status, attempt, LoginPhase::Expired, None);
            return;
        }
        let poll = match flow.poll() {
            Ok(poll) => poll,
            Err(error) => {
                finish(&status, attempt, LoginPhase::Failed(error.code), None);
                return;
            }
        };
        match poll {
            DeviceCodePoll::Pending { interval: returned } => interval = returned,
            DeviceCodePoll::SlowDown { interval: returned } => interval = returned,
            DeviceCodePoll::Authorized => break,
            DeviceCodePoll::Denied => {
                finish(&status, attempt, LoginPhase::Failed(RefusalCode::AuthRequired), None);
                return;
            }
            DeviceCodePoll::Expired => {
                finish(&status, attempt, LoginPhase::Expired, None);
                return;
            }
            DeviceCodePoll::Failed(_) => {
                finish(&status, attempt, LoginPhase::Failed(RefusalCode::AuthUnavailable), None);
                return;
            }
        }
    }

    if !current(&status, attempt) {
        return;
    }
    let provider = match flow.authorized_provider() {
        Ok(provider) => provider,
        Err(error) => {
            finish(&status, attempt, LoginPhase::Failed(error.code), None);
            return;
        }
    };
    let Some(refresh) = provider.refresh() else {
        finish(&status, attempt, LoginPhase::Failed(RefusalCode::AuthUnavailable), None);
        return;
    };
    let product = match exchange.exchange(&provider) {
        Ok(product) => product,
        Err(ProductExchangeError::Rejected) => {
            finish(&status, attempt, LoginPhase::Failed(RefusalCode::AuthRequired), None);
            return;
        }
        Err(ProductExchangeError::VersionUnsupported) => {
            finish(&status, attempt, LoginPhase::Failed(RefusalCode::VersionUnsupported), None);
            return;
        }
        Err(ProductExchangeError::NotConfigured | ProductExchangeError::Unavailable) => {
            finish(&status, attempt, LoginPhase::Failed(RefusalCode::AuthUnavailable), None);
            return;
        }
    };
    if !current(&status, attempt) {
        return;
    }
    let installation = if let Some(transport) = bootstrap_transport {
        let client = HttpAccountService::with_transport(
            transport,
            connection,
            Box::new(FixedCredentials::none()),
            Box::new(credentials.clone()),
            Box::new(SystemMonotonicClock::new()),
        );
        let platform = if cfg!(target_os = "windows") {
            BootstrapPlatform::Windows
        } else if cfg!(target_os = "macos") {
            BootstrapPlatform::Macos
        } else {
            BootstrapPlatform::Linux
        };
        match client.request_first_installation(product.product_session(), platform, None) {
            Ok(result) => Some(result),
            Err(error) => {
                finish(&status, attempt, LoginPhase::Failed(error.code), None);
                return;
            }
        }
    } else {
        None
    };
    // The exchange above is network work. The write and a cancel or sign-out serialize here, so
    // a stale attempt either sees the new generation or is deleted by the new cleanup.
    let _gate = match persist_gate.lock() {
        Ok(gate) => gate,
        Err(_) => return,
    };
    if !current(&status, attempt) {
        return;
    }
    let generation_current = || current(&status, attempt) && !credentials.is_revoked();
    match credentials.stage_verified_login_with_installation(&provider, &product, installation, attempt, &generation_current) {
        Ok(staged) => {
            let adopted = identity.adopt_verified_login_if_current(
                provider.account_id(),
                staged.account_id(),
                provider.access_token().clone(),
                refresh.refresh_token().clone(),
                unix_seconds(),
                refresh.expires_at_unix_seconds(),
                staged.session_binding(),
                provider.email(),
                || generation_current() && credentials.staged_login_is_current(&staged),
            );
            if adopted.is_ok()
                && let Ok(login) = credentials.commit_staged_login(&staged, &generation_current)
            {
                let binding = read_restart_binding(&credentials).filter(|binding| binding.scope.account().as_str() == login.account_id);
                if let Ok(mut status) = status.lock()
                    && status.attempt == attempt
                {
                    status.phase = LoginPhase::Done;
                    status.challenge = None;
                    status.account = Some(login.account_id);
                    status.binding = binding;
                }
            } else {
                // A superseded worker must not write a logout marker or retire a newer pair.
                let _ = identity.abort_staged_login(&credentials, staged);
                finish(&status, attempt, LoginPhase::Failed(RefusalCode::AuthUnavailable), None);
            }
        }
        Err(error) => {
            let code = match error.code {
                CredentialErrorCode::NoPersistentCredential => RefusalCode::AuthRequired,
                _ => RefusalCode::AuthUnavailable,
            };
            finish(&status, attempt, LoginPhase::Failed(code), None);
        }
    }
}

fn current(status: &Arc<Mutex<LoginStatus>>, attempt: u64) -> bool {
    status.lock().map(|status| status.attempt == attempt).unwrap_or(false)
}

fn publish_challenge(status: &Arc<Mutex<LoginStatus>>, attempt: u64, challenge: LoginChallenge) -> bool {
    let Ok(mut status) = status.lock() else { return false };
    if status.attempt != attempt {
        return false;
    }
    status.phase = LoginPhase::Waiting;
    status.challenge = Some(challenge);
    status.challenge_received = true;
    true
}

fn finish(status: &Arc<Mutex<LoginStatus>>, attempt: u64, phase: LoginPhase, account: Option<String>) {
    let Ok(mut status) = status.lock() else { return };
    if status.attempt != attempt {
        return;
    }
    status.phase = phase;
    status.challenge = None;
    status.account = account;
}

fn unix_seconds() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|elapsed| elapsed.as_secs()).unwrap_or(0)
}

/// The one-time browser intent of a trusted press stays valid for fifteen seconds after it.
fn auto_open_due(intent_at: Instant, received_at: Instant) -> bool {
    received_at.checked_duration_since(intent_at).is_some_and(|elapsed| elapsed <= Duration::from_secs(15))
}

/// One operation's background renewal checkpoint. The window reads only a cached result.
struct ControlRenewalJob {
    scope: AuthenticatedHostScope,
    operation: intcad_entitlement::OperationId,
    grant: intcad_entitlement::Grant,
    generation: u64,
    cutoff: Arc<Mutex<Option<MonotonicInstant>>>,
    cancelled: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

type ControlRenewalFactory = Box<
    dyn FnMut(
            CredentialSession,
            AuthenticatedHostScope,
            intcad_entitlement::OperationId,
            intcad_entitlement::Grant,
        ) -> std::io::Result<ControlRenewalJob>
        + Send
        + Sync,
>;

type RenewalWait = Arc<dyn Fn(Duration, &AtomicBool) -> bool + Send + Sync>;

struct ControlRenewalSource {
    connection: WireConnection,
    transport: ProductTransportFactory,
    clock: Arc<dyn Fn() -> Box<dyn MonotonicClock> + Send + Sync>,
    wait: RenewalWait,
}

impl Drop for ControlRenewalJob {
    fn drop(&mut self) {
        self.cancel();
    }
}

// Re-sample the lease clock even if the OS wait itself excludes suspend.
#[cfg(any(target_os = "linux", test))]
fn native_renewal_wait(wait: Duration, cancelled: &AtomicBool) -> bool {
    if !cancelled.load(Ordering::SeqCst) {
        std::thread::park_timeout(wait.min(Duration::from_millis(250)));
    }
    !cancelled.load(Ordering::SeqCst)
}

impl ControlRenewalJob {
    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn<T: Transport + 'static>(
        session: CredentialSession,
        scope: AuthenticatedHostScope,
        operation: intcad_entitlement::OperationId,
        grant: intcad_entitlement::Grant,
        fixture_schedule: Option<(intcad_entitlement::ConservativeDeadline, Duration)>,
        identity_gate: Option<(IdentityLifecycle, Arc<AtomicBool>)>,
        setup: impl FnOnce() -> (T, WireConnection, Box<dyn MonotonicClock>) + Send + 'static,
        mut wait_until_due: impl FnMut(Duration, &AtomicBool) -> bool + Send + 'static,
    ) -> std::io::Result<Self> {
        let cutoff = Arc::new(Mutex::new(None));
        let published = Arc::clone(&cutoff);
        let cancelled = Arc::new(AtomicBool::new(false));
        let retired = Arc::clone(&cancelled);
        let generation = session.authority_generation();
        let credentials = session;
        let (worker_scope, worker_operation, worker_grant) = (scope.clone(), operation.clone(), grant.clone());
        let renewal_scope = scope.clone();
        let worker = std::thread::Builder::new().name("intcad-control-renewal".into()).spawn(move || {
            let (transport, connection, clock) = setup();
            let driver = match fixture_schedule {
                Some((initial, interval)) => solidcraft_account_native::OperationRenewal::new(
                    transport,
                    connection,
                    credentials.clone(),
                    clock,
                    worker_scope,
                    worker_operation,
                    worker_grant,
                    initial,
                    interval,
                ),
                None => solidcraft_account_native::OperationRenewal::from_admission(
                    transport,
                    connection,
                    credentials.clone(),
                    clock,
                    worker_scope,
                    worker_operation,
                    worker_grant,
                ),
            };
            let Ok(mut driver) = driver else {
                return;
            };
            let gate_retired = retired.clone();
            let gate = move || {
                if gate_retired.load(Ordering::Acquire) {
                    return None;
                }
                let Some((identity, ready)) = identity_gate.as_ref() else { return Some((0, 0)) };
                if !ready.load(Ordering::Acquire) {
                    return None;
                }
                identity.verified_generation_for(renewal_scope.account().as_str(), renewal_scope.session_binding().as_str())
            };
            driver = driver.with_gate(gate);
            while let Some(wait) = driver.wait_for_next_tick() {
                if retired.load(Ordering::SeqCst)
                    || !wait_until_due(wait, &retired)
                    || retired.load(Ordering::SeqCst)
                    || credentials.authority_generation() != generation
                {
                    break;
                }
                match driver.tick() {
                    Ok(true) => {
                        let Ok(mut slot) = published.lock() else { break };
                        if retired.load(Ordering::SeqCst) || credentials.authority_generation() != generation || credentials.is_revoked() {
                            break;
                        }
                        *slot = Some(driver.deadline().expires_at());
                    }
                    Ok(false) => {}
                    Err(_) => break,
                }
            }
        })?;
        Ok(Self { scope, operation, grant, generation, cutoff, cancelled, worker: Some(worker) })
    }

    #[cfg(test)]
    fn wait_for_fixture(&mut self) {
        if let Some(worker) = self.worker.take() {
            assert!(worker.join().is_ok());
        }
    }
}

fn desktop_budget() -> BudgetTable {
    let mut budget = BudgetTable::unverified_default();
    // docs/dfm-review-safe-stop-bound.md supports the Review panel's measured envelope.
    budget.set_verified(Capability::Review, EntryCategory::ReviewPanel, Duration::from_secs(600));
    // docs/account/control-safe-stop-bound.md derives this one-lease envelope from docs/controlled-safe-stop-bounds.md.
    let bound = Duration::from_secs(280);
    budget.set_verified(Capability::Control, EntryCategory::DirectControl, bound);
    budget.set_verified(Capability::Mcp, EntryCategory::HeadlessMcp, bound);
    budget.set_verified(Capability::Mcp, EntryCategory::GuiBridgeMcp, bound);
    budget.set_verified(Capability::Dfm, EntryCategory::CliDfm, bound);
    budget.set_verified(Capability::Harness, EntryCategory::Mastra, bound);
    // ExternalAcpMcp stays unverified: no measurement record for external ACP.
    // ExternalUiAutomation stays unverified: no measurement record for external UI automation.
    // Unknown stays unverified: unclassified entries are refused by design.
    budget
}

/// The host-owned account runtime. `service` stays `None` until a completed sign-in or the
/// bounded online restart check proves the current session's scope; a local persisted pair alone
/// never installs it.
pub struct AccountRuntime {
    credentials: CredentialSession,
    identity: Option<IdentityLifecycle>,
    /// A rejected domain and an inaccessible identity journal both leave `identity` absent.
    identity_setup_error: Option<IdentityError>,
    identity_root: Option<std::path::PathBuf>,
    /// Admission gate for services that have already been handed to the host. Pausing new work
    /// does not revoke the stable scope or retire an operation that still has a valid grant.
    identity_ready: Arc<AtomicBool>,
    ledger: Option<FileOperationStore>,
    ledger_root: Option<std::path::PathBuf>,
    /// Set until a sweep pass finds no more stored credentials of terminal operations. Stores
    /// written before credentials were pruned at settlement start with a backlog.
    prune_pending: Arc<AtomicBool>,
    /// Measured safe-stop bounds for desktop controlled entries.
    budget: BudgetTable,
    clock: Option<Arc<dyn MonotonicClock + Send + Sync>>,
    service: Option<Box<dyn AccountService + Send + Sync>>,
    settled: SettlementReporter,
    // The port must be Sync; only the logic thread reads this via exclusive access.
    settlement_receipts: Mutex<Receiver<SettlementReceipt>>,
    /// UI-only signal from the current service's existing requests; the panel does not query HTTP.
    service_version_unsupported: Option<Arc<AtomicBool>>,
    /// The scope checked against the live credentials and its revocation generation.
    service_proof: Option<(AuthenticatedHostScope, u64)>,
    control_renewal: Option<ControlRenewalJob>,
    control_renewal_factory: Option<ControlRenewalFactory>,
    control_renewal_source: Option<ControlRenewalSource>,
    config: Option<DesktopAccountConfig>,
    restart_transport: Option<ProductTransportFactory>,
    // Keep the per-user keyring lock even when the operation ledger uses an overridden path.
    _keyring_lock: Option<std::fs::File>,
    #[cfg(test)]
    login_seams: Option<(Arc<dyn BrowserLauncher>, LoginRunner)>,
    /// Runs on the check's worker between its verification and its follow-up status read.
    #[cfg(test)]
    after_verify: Option<Arc<dyn Fn() + Send + Sync>>,
    #[cfg(test)]
    _identity_scratch: Option<tests::IdentityScratch>,
}

impl AccountRuntime {
    /// The production desktop runtime: the operating-system credential store and the shared
    /// per-user ledger. Missing account storage fails closed.
    pub fn desktop() -> Self {
        Self::desktop_with_config(trusted_desktop_config())
    }

    /// The production desktop runtime with explicit trusted account configuration. A missing
    /// configuration keeps the same anonymous CAD and leaves the explicit sign-in refused.
    fn desktop_with_config(config: Option<DesktopAccountConfig>) -> Self {
        let paths = solidcraft_account_native::AccountPaths::for_current_user();
        Self::desktop_with_store(config, paths.as_ref().map(solidcraft_account_native::AccountPaths::root), |service| {
            Box::new(solidcraft_account_native::KeyringStore::new(service))
        })
    }

    fn desktop_with_store(
        config: Option<DesktopAccountConfig>,
        directory: Option<&Path>,
        mut open_store: impl FnMut(&str) -> Box<dyn intcad_entitlement::CredentialStore + Send>,
    ) -> Self {
        // No reviewed origin means there is no keyring namespace to open. Never fall back to
        // another origin or to pre-binding entries, even when a ledger is available.
        let keyring_lock =
            config.as_ref().and(directory).and_then(|directory| crate::keyring_store::try_lock_account_namespace(directory).ok().flatten());
        let ledger = keyring_lock.as_ref().and(directory).and_then(|directory| match FileOperationStore::open(directory.join("account")) {
            Ok(store) => Some(store),
            Err(error) => {
                solidcraft_engine::note!("account: the durable operation ledger could not be opened ({error})");
                None
            }
        });
        let credentials = match (&config, &ledger) {
            (Some(config), Some(_)) => CredentialSession::new(open_store(&crate::keyring_store::account_keyring_service(&config.product))),
            (config, _) => {
                if config.is_some() {
                    solidcraft_engine::note!("account: another desktop holds the secure store, or its lock is unavailable");
                }
                CredentialSession::without_persistence()
            }
        };
        let mut runtime = Self::new(credentials, ledger, config);
        if let Some(config) = &runtime.config {
            let domain = IdentityDomain::new("desktop", config.client.client_id(), config.product.base_url());
            let identity = domain.ok_or(IdentityError::NotConfigured).and_then(|domain| {
                let directory = keyring_lock.as_ref().and(directory).ok_or(IdentityError::Storage)?;
                runtime.identity_root = Some(directory.to_owned());
                IdentityLifecycle::new(
                    domain,
                    open_store(&crate::keyring_store::account_keyring_service(&config.product)),
                    config.product.clone(),
                    Box::new(StatusSessionVerifier::new(
                        UreqTransport::with_limits(PRODUCT_REQUEST_TIMEOUT, RESTART_STATUS_CONNECT_TIMEOUT),
                        config.product.clone(),
                    )),
                    Box::new(SystemIdentityClock::new()),
                    directory.to_owned(),
                )
            });
            match identity {
                Ok(mut identity) => {
                    identity.set_refresh_preserves_binding(true);
                    runtime.identity = Some(identity);
                }
                Err(error) => {
                    runtime.identity_setup_error = Some(error);
                    solidcraft_engine::note!("account: the identity lifecycle could not be opened; sign-in and controlled work stay unavailable");
                }
            }
        }
        runtime._keyring_lock = keyring_lock;
        #[cfg(target_os = "linux")]
        if let Some(config) = &runtime.config {
            // This installs transport and timing only. Without controlled admission
            // authority there is no grant and no worker or HTTPS request starts.
            runtime.control_renewal_source = Some(ControlRenewalSource {
                connection: config.product.clone(),
                transport: Arc::new(|| Box::new(UreqTransport::with_limits(Duration::from_secs(5), Duration::from_secs(3)))),
                clock: Arc::new(|| Box::new(SystemMonotonicClock::new())),
                wait: Arc::new(native_renewal_wait),
            });
        }
        if runtime.config.is_none() {
            solidcraft_engine::note!("account: no complete WorkOS/AuthKit/product origin configuration; sign-in stays unavailable");
        }
        runtime
    }

    /// A test-only runtime over a caller-supplied credential store.
    #[cfg(test)]
    pub fn with_store<S: intcad_entitlement::CredentialStore + Send + 'static>(store: S) -> Self {
        Self::new(CredentialSession::new(Box::new(store)), None, None)
    }

    /// A test-only runtime over an already composed credential session.
    #[cfg(test)]
    pub fn with_session(credentials: CredentialSession) -> Self {
        Self::new(credentials, None, None)
    }

    fn new(credentials: CredentialSession, ledger: Option<FileOperationStore>, config: Option<DesktopAccountConfig>) -> Self {
        let ledger_root = ledger.as_ref().map(|store| store.root().to_owned());
        let (settled, settlement_receipts) = SettlementReporter::channel();
        Self {
            credentials,
            identity: None,
            identity_setup_error: None,
            identity_root: None,
            identity_ready: Arc::new(AtomicBool::new(false)),
            ledger,
            ledger_root,
            prune_pending: Arc::new(AtomicBool::new(true)),
            budget: desktop_budget(),
            clock: Some(Arc::new(SystemMonotonicClock::new())),
            service: None,
            settled,
            settlement_receipts: Mutex::new(settlement_receipts),
            service_version_unsupported: None,
            service_proof: None,
            control_renewal: None,
            control_renewal_factory: None,
            control_renewal_source: None,
            config,
            restart_transport: None,
            _keyring_lock: None,
            #[cfg(test)]
            login_seams: None,
            #[cfg(test)]
            after_verify: None,
            #[cfg(test)]
            _identity_scratch: None,
        }
    }

    #[cfg(test)]
    fn with_sign_in_harness(
        mut self,
        config: SignInConfig,
        device: DeviceTransportFactory,
        product: ProductTransportFactory,
        _timing: Arc<dyn SignInTiming>,
        opener: BrowserOpener,
    ) -> Self {
        struct TestBrowser(BrowserOpener);
        impl BrowserLauncher for TestBrowser {
            fn open(&self, url: &str, _: &str) -> Result<(), Refusal> {
                (self.0)(url).map_err(|_| account_unavailable("test browser failed"))
            }
        }
        self.config = Some(DesktopAccountConfig { client: config.client, product: config.product, verification_origin: config.authkit.origin });
        self.restart_transport = Some(product.clone());
        self.login_seams = Some((
            Arc::new(TestBrowser(opener)),
            Arc::new(move |mut task| {
                let device = device();
                let exchange = ServerVerifiedProductSession::new(product(), task.connection.clone());
                task.bootstrap_transport = Some(product());
                Ok(std::thread::spawn(move || run_login(task, device, &exchange, &|_, _, canceled| !canceled())))
            }),
        ));
        self
    }

    /// The host's authenticated account, installation and session binding, or `None`.
    #[cfg(test)]
    fn authenticated_scope(&self) -> Option<AuthenticatedHostScope> {
        self.credentials.authenticated_scope()
    }

    /// Read the secure-store facts once, before the window exists, so `install` does no keyring
    /// work on the window's thread.
    ///
    /// A persisted pair is only a restart candidate and this call performs no network work. The
    /// window can open at once; after it exists, [`DesktopAccountPort`] runs one bounded,
    /// account-bound `GET /v1/status` on its own native worker. There is no bootstrap, browser or
    /// operation replay here. A verified result installs the reviewed account service for that
    /// exact scope; a candidate that does not verify installs nothing.
    pub fn startup(&self) -> AccountStartup {
        let secure_store = self.credentials.is_persistent();
        // A present marker is recoverable when it is readable; an unreadable one keeps the
        // process fully closed because revocation/safety cannot be confirmed.
        let logout = match self.credentials.logout_pending().and_then(|pending| if pending { Ok(true) } else { self.credentials.interrupted_login() })
        {
            Ok(true) => StartupLogout::ReadableTombstone,
            Ok(false) => StartupLogout::Clear,
            Err(_) => StartupLogout::Unreadable,
        };
        let restart = (logout == StartupLogout::Clear).then(|| self.restart_binding(secure_store)).flatten();
        let candidate = restart.as_ref().map(|binding| binding.scope.clone());
        AccountStartup {
            identity_setup_error: self.identity_setup_error,
            identity_initialized: self.identity.is_some(),
            secure_store,
            logout,
            candidate,
            restart,
            restored: None,
        }
    }

    /// Capture the complete persisted pair and its revocation generation. A missing installation
    /// credential, a product-only login, a failed read and a store change during the read all
    /// yield no candidate.
    fn restart_binding(&self, secure_store: bool) -> Option<RestartBinding> {
        if !secure_store || self.identity_root.is_none() || matches!(self.identity.as_ref()?.status(), IdentityStatus::SignedOut) {
            return None;
        }
        read_restart_binding(&self.credentials)
    }

    pub fn with_settlement_wake(mut self, wake: impl Fn() + Send + Sync + 'static) -> Self {
        self.settled.wake = Some(Arc::new(wake));
        self
    }

    /// Collect the immutable pieces a bounded restart worker needs. A missing sign-in
    /// configuration means no check can run and the candidate stays signed out.
    fn restart_verifier(&self) -> Option<RestartVerifier> {
        Some(RestartVerifier {
            product: self.config.as_ref()?.product.clone(),
            identity: self.identity.clone()?,
            identity_ready: Arc::clone(&self.identity_ready),
            credentials: self.credentials.clone(),
            transport: self.restart_transport.clone(),
            ledger_root: self.ledger.as_ref().map(|ledger| ledger.root().to_path_buf()),
            prune: self.ledger_root.clone().map(|root| (root, Arc::clone(&self.prune_pending))),
            settled: self.settled.clone(),
            #[cfg(test)]
            after_verify: self.after_verify.clone(),
        })
    }

    /// The current desktop safe-stop bounds.
    pub fn budget(&self) -> &BudgetTable {
        &self.budget
    }

    /// Install the account service for the exact session a completed sign-in or a bounded online
    /// restart check proved. A locally readable pair, an unprovable scope or a scope that no
    /// longer matches the live credentials installs nothing.
    #[cfg(test)]
    fn install_verified_service(&mut self) -> bool {
        let Some(scope) = self.authenticated_scope().filter(AuthenticatedHostScope::is_provable) else {
            return false;
        };
        self.install_verified_service_for(&scope)
    }

    /// Install the account service only when `scope` is provable and is still the live session's
    /// binding. A repeated call for the same scope keeps the installed service.
    #[cfg(test)]
    fn install_verified_service_for(&mut self, scope: &AuthenticatedHostScope) -> bool {
        let generation = self.credentials.authority_generation();
        if self.authenticated_scope().as_ref() != Some(scope) {
            return false;
        }
        self.install_proved_service(scope, generation)
    }

    /// Adopt a worker's proof using only the in-process revocation barrier.
    fn install_proved_service(&mut self, scope: &AuthenticatedHostScope, generation: u64) -> bool {
        if !scope.is_provable() || self.credentials.is_revoked() || self.credentials.authority_generation() != generation {
            return false;
        }
        if self.service.is_some() && self.service_proof.as_ref().is_some_and(|(proved, epoch)| proved == scope && *epoch == generation) {
            return true;
        }
        let Some(config) = self.config.as_ref() else { return false };
        let Some(clock) = self.clock.as_ref().map(|clock| SharedClock(Arc::clone(clock))) else { return false };
        let connection = config.product.clone();
        // Reuse the restart/settlement transport seam: a test scripts one product service and
        // production stays bounded and HTTPS-only.
        let transport: ProductTransportFactory = match self.restart_transport.clone() {
            Some(factory) => factory,
            None => Arc::new(|| Box::new(UreqTransport::with_limits(PRODUCT_REQUEST_TIMEOUT, RESTART_STATUS_CONNECT_TIMEOUT))),
        };
        let version_unsupported = Arc::new(AtomicBool::new(false));
        self.service = Some(Box::new(HttpSessionAccountService {
            connection,
            transport,
            credentials: self.credentials.clone(),
            clock,
            proved_scope: scope.clone(),
            generation,
            identity_ready: Arc::clone(&self.identity_ready),
            ledger_root: self.ledger_root.clone(),
            version_unsupported: Arc::clone(&version_unsupported),
            settled: self.settled.clone(),
        }));
        self.service_version_unsupported = Some(version_unsupported);
        self.service_proof = Some((scope.clone(), generation));
        true
    }

    /// Remove the in-process account service and its proof, so a later controlled entry cannot
    /// run on the old identity.
    fn clear_account_service(&mut self) {
        self.identity_ready.store(false, Ordering::Release);
        self.service = None;
        self.service_proof = None;
        self.service_version_unsupported = None;
    }

    /// Take the installed account service and clock only for the exact scope this runtime proved
    /// with a completed sign-in or the bounded restart check. A local candidate alone, an
    /// unprovable scope or a conflicting synchronous `restored` scope yields nothing.
    fn take_commit_authority(&mut self, restored: Option<&AuthenticatedHostScope>) -> Option<CommitAuthority> {
        let (scope, generation) = self.service_proof.as_ref()?;
        // The installation checked the exact live scope. Check the revocation barrier here
        // without returning to the keyring; subsequent service calls read live credentials.
        if restored.is_some_and(|restored| restored != scope)
            || self.credentials.is_revoked()
            || self.credentials.authority_generation() != *generation
        {
            return None;
        }
        let scope = scope.clone();
        let clock = self.clock.as_ref().map(|clock| SharedClock(Arc::clone(clock)))?;
        let service = self.service.take()?;
        self.service_proof = None;
        Some((scope, service, Box::new(clock)))
    }
}

/// A clock handle shared by the installed service and the commit gate, so a grant anchored by one
/// component is measured on the same epoch by the other.
#[derive(Clone)]
struct SharedClock(Arc<dyn MonotonicClock + Send + Sync>);

impl MonotonicClock for SharedClock {
    fn now(&self) -> MonotonicInstant {
        self.0.now()
    }

    fn wall_now(&self) -> SystemTime {
        self.0.wall_now()
    }
}

/// The sendable account service for one proved session.
///
/// `HttpAccountService` boxes its credentials, handoff and clock as plain trait objects, so it is
/// not itself `Send`. The commit authority requires a sendable service, so this adapter keeps the
/// sendable ingredients and builds the HTTP adapter per call. Every call therefore reads the live
/// [`CredentialSession`]: a signed-out, switched or expired session refuses instead of replaying a
/// token captured at install time.
#[derive(Clone)]
struct HttpSessionAccountService {
    connection: WireConnection,
    transport: ProductTransportFactory,
    credentials: CredentialSession,
    clock: SharedClock,
    proved_scope: AuthenticatedHostScope,
    generation: u64,
    identity_ready: Arc<AtomicBool>,
    ledger_root: Option<std::path::PathBuf>,
    version_unsupported: Arc<AtomicBool>,
    settled: SettlementReporter,
}

impl HttpSessionAccountService {
    /// Refuse a revoked or replaced session at once. A momentary pause of the readiness gate is
    /// a transient refusal ([`RefusalCode::AuthUnavailable`]); only that one may be waited out.
    fn check_admission(&self) -> Result<(), Refusal> {
        if self.credentials.is_revoked() || self.credentials.authority_generation() != self.generation {
            return Err(Refusal::new(RefusalCode::AuthRequired, "the account session is no longer current"));
        }
        if !self.identity_ready.load(Ordering::Acquire) {
            return Err(account_unavailable("account identity is not currently verified"));
        }
        Ok(())
    }

    /// Wait for a background check to finish pausing new admissions, up to a bounded budget.
    /// A revocation or generation change ends the wait at once; nothing is granted here.
    fn wait_for_admission(&self) -> Result<(), Refusal> {
        let started = Instant::now();
        loop {
            match self.check_admission() {
                Ok(()) => return Ok(()),
                Err(refusal) if refusal.code == RefusalCode::AuthUnavailable => {
                    let elapsed = started.elapsed();
                    if elapsed >= ADMISSION_WAIT {
                        return Err(refusal);
                    }
                    std::thread::sleep(ADMISSION_WAIT_POLL.min(ADMISSION_WAIT.saturating_sub(elapsed)));
                }
                Err(refusal) => return Err(refusal),
            }
        }
    }

    fn service(&self) -> HttpAccountService<Box<dyn Transport + Send + Sync>> {
        HttpAccountService::with_transport(
            (self.transport)(),
            self.connection.clone(),
            Box::new(self.credentials.clone()),
            Box::new(self.credentials.clone()),
            Box::new(self.clock.clone()),
        )
    }
}

impl AccountService for HttpSessionAccountService {
    fn bridge_generation_matches(&self, scope: &AuthenticatedHostScope) -> bool {
        scope == &self.proved_scope && !self.credentials.is_revoked() && self.credentials.authority_generation() == self.generation
    }

    fn bridge_worker_account(&self) -> Option<Box<dyn AccountService + Send>> {
        Some(Box::new(self.clone()))
    }

    fn bridge_journal(&self) -> Option<intcad_entitlement::BridgeJournal> {
        let root = self.ledger_root.clone()?;
        let credentials = self.credentials.clone();
        Some(Arc::new(move || {
            FileOperationStore::open(&root).ok().map(|store| Box::new(PrunedOperationStore::new(store, credentials.clone())) as Box<dyn OperationStore>)
        }))
    }

    fn bridge_scope_check(&self, scope: &AuthenticatedHostScope) -> Option<intcad_entitlement::BridgeScopeCheck> {
        if scope != &self.proved_scope {
            return None;
        }
        let scope = self.proved_scope.clone();
        let credentials = self.credentials.clone();
        let generation = self.generation;
        Some(Box::new(move || {
            // A cached scope can outlive sign-out or a credential-store change before the
            // window drains lifecycle events. On the bridge worker, recheck persistence, the
            // logout marker, the active product session and the provable scope under the
            // same revocation generation the installed service was verified with.
            if credentials.is_revoked() || credentials.authority_generation() != generation {
                return None;
            }
            let live = restorable_scope(&credentials)?;
            (live == scope && !credentials.is_revoked() && credentials.authority_generation() == generation).then_some(live)
        }))
    }

    fn status(&self) -> Result<Availability, Refusal> {
        let result = self.check_admission().and_then(|()| self.service().status());
        match &result {
            Ok(status) => self.version_unsupported.store(!status.version_supported, Ordering::Relaxed),
            Err(refusal) if refusal.code == RefusalCode::VersionUnsupported => self.version_unsupported.store(true, Ordering::Relaxed),
            Err(_) => {}
        }
        result
    }

    fn begin_covered_bridge(
        &mut self,
        scope: &AuthenticatedHostScope,
        operation: &OperationId,
        required: Duration,
        deadline: Option<&intcad_entitlement::ConservativeDeadline>,
    ) -> Result<Admission, Refusal> {
        self.check_admission()?;
        let Some(check) = self.bridge_scope_check(scope) else {
            return Err(Refusal::new(RefusalCode::AuthUnavailable, "the live bridge credential binding is no longer proved"));
        };
        if check().is_none() {
            return Err(Refusal::new(RefusalCode::AuthUnavailable, "the live bridge credential binding is no longer proved"));
        }
        self.service().begin_covered_bridge(scope, operation, required, deadline, || {
            self.check_admission().is_ok() && check().is_some()
        })
    }

    fn begin_covered_bridge_waiting(
        &mut self,
        scope: &AuthenticatedHostScope,
        operation: &OperationId,
        required: Duration,
        deadline: Option<&intcad_entitlement::ConservativeDeadline>,
    ) -> Result<Admission, Refusal> {
        self.wait_for_admission()?;
        let Some(check) = self.bridge_scope_check(scope) else {
            return Err(Refusal::new(RefusalCode::AuthUnavailable, "the live bridge credential binding is no longer proved"));
        };
        if check().is_none() {
            return Err(Refusal::new(RefusalCode::AuthUnavailable, "the live bridge credential binding is no longer proved"));
        }
        self.service().begin_covered_bridge(scope, operation, required, deadline, || {
            check().is_some() && self.wait_for_admission().is_ok()
        })
    }

    fn authorize(&mut self, scope: &AuthenticatedHostScope, capability: Capability) -> Result<Grant, Refusal> {
        self.check_admission()?;
        self.service().authorize(scope, capability)
    }

    fn begin(
        &mut self,
        scope: &AuthenticatedHostScope,
        operation: &OperationId,
        capability: Capability,
        entry: EntryCategory,
    ) -> Result<Admission, Refusal> {
        let result = self.check_admission().and_then(|()| self.service().begin(scope, operation, capability, entry));
        match &result {
            Ok(Admission::NewlyAdmitted { .. }) => self.version_unsupported.store(false, Ordering::Relaxed),
            Ok(Admission::Refused(refusal)) | Err(refusal) if refusal.code == RefusalCode::VersionUnsupported => {
                self.version_unsupported.store(true, Ordering::Relaxed);
            }
            _ => {}
        }
        result
    }

    fn finalize(&mut self, scope: &AuthenticatedHostScope, operation: &OperationId, result: BillingResult) -> Result<OperationStatus, Refusal> {
        let receipt = self.service().finalize(scope, operation, result);
        let received_at = Instant::now();
        if receipt.is_ok() && self.bridge_generation_matches(scope) {
            self.settled.received(scope, self.generation, received_at);
        }
        // An operation the ledger has a row for keeps its stored credentials until that row
        // is terminal, because a row that could not be written is settled again from them. An
        // operation with no row (Direct Control) has no such later step: the server's terminal
        // answer is its end. Its renewal was retired before this settlement, and nothing looks
        // it up again, so its proof and settlement credential go now. A ledger that cannot be
        // read, or an answer that is not terminal, keeps them.
        if matches!(&receipt, Ok(status) if status.is_terminal())
            && let Some(root) = &self.ledger_root
            && let Ok(ledger) = FileOperationStore::open(root)
            && matches!(ledger.load(operation), Ok(None))
        {
            let _ = self.credentials.forget_operation(operation);
        }
        receipt
    }

    fn operation(&self, scope: &AuthenticatedHostScope, operation: &OperationId) -> Result<OperationStatus, Refusal> {
        self.service().operation(scope, operation)
    }
}

/// The same persisted authority prerequisites for restart and a new bridge binding.
fn restorable_scope(credentials: &CredentialSession) -> Option<AuthenticatedHostScope> {
    if !credentials.is_persistent() || credentials.logout_pending().ok()? {
        return None;
    }
    let scope = credentials.authenticated_scope()?;
    crate::startup::can_restore_account_session(true, credentials.product_session_active(), scope.is_provable()).then_some(scope)
}

fn read_restart_binding(credentials: &CredentialSession) -> Option<RestartBinding> {
    let generation = credentials.authority_generation();
    let scope = restorable_scope(credentials)?;
    if !WireCredentials::installation_bound(credentials) {
        return None;
    }
    let installation = WireCredentials::installation_credential(credentials)?;
    (credentials.authority_generation() == generation).then_some(RestartBinding { scope, installation, generation })
}

fn account_unavailable(message: &'static str) -> Refusal {
    Refusal::new(RefusalCode::AuthUnavailable, message)
}

/// The immutable pieces of one bounded restart check that can move to a native worker.
struct RestartVerifier {
    product: WireConnection,
    identity: IdentityLifecycle,
    identity_ready: Arc<AtomicBool>,
    credentials: CredentialSession,
    transport: Option<ProductTransportFactory>,
    ledger_root: Option<std::path::PathBuf>,
    /// The ledger the sweep asks, and whether a backlog may be left.
    prune: Option<(std::path::PathBuf, Arc<AtomicBool>)>,
    settled: SettlementReporter,
    #[cfg(test)]
    after_verify: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl RestartVerifier {
    /// One bounded sweep pass on this worker, before the check: remove the stored credentials
    /// of operations the ledger holds as terminal. It needs no verified sign-in, only the local
    /// ledger, and it makes room before a renewal has to store a replacement. Passes repeat on
    /// later checks until one finds nothing more; after that, operations are pruned as they
    /// settle.
    fn prune_pass(&self) {
        let Some((root, pending)) = &self.prune else { return };
        if !pending.load(Ordering::Acquire) {
            return;
        }
        let Ok(ledger) = FileOperationStore::open(root) else { return };
        match prune_terminal_operations(&self.credentials, &ledger, PRUNE_BATCH) {
            Ok(report) => {
                if report.removed > 0 {
                    solidcraft_engine::note!("account: removed {} stored credentials of finished operations", report.removed);
                }
                // Also set after a refused delete. This runs once per background check, so a
                // key the store never deletes costs one small pass per check, not a loop.
                pending.store(report.more, Ordering::Release);
            }
            // Not now (a sign-out, or a store that cannot be read); a later check asks again.
            Err(_) => {}
        }
    }

    fn transport(&self) -> Box<dyn Transport + Send + Sync> {
        match self.transport.as_ref() {
            Some(factory) => factory(),
            None => Box::new(UreqTransport::with_limits(PRODUCT_REQUEST_TIMEOUT, RESTART_STATUS_CONNECT_TIMEOUT)),
        }
    }

    /// Verify an identity lease and publish its bearer only to the same local login.
    fn verify(
        &self,
        binding: &RestartBinding,
        cancel: &RestartCancellation,
        trigger: IdentityTrigger,
        recheck: bool,
    ) -> Result<(AuthenticatedHostScope, u64), IdentityError> {
        if cancel.is_cancelled() {
            return Err(IdentityError::SessionChanged);
        }
        let lease = if recheck {
            self.identity_ready.store(false, Ordering::Release);
            self.identity.recheck_status_cancellable(RESTART_STATUS_TIMEOUT, &cancel.0)
        } else {
            self.identity.ensure_cancellable(trigger, RESTART_STATUS_TIMEOUT, &cancel.0, || self.identity_ready.store(false, Ordering::Release))
        }?;
        if !lease.matches_binding(binding.scope.account().as_str(), binding.scope.session_binding().as_str()) {
            return Err(IdentityError::SessionChanged);
        }
        self.identity.with_current_lease(&lease, RESTART_STATUS_TIMEOUT, || {
            if cancel.is_cancelled() {
                return Err(IdentityError::SessionChanged);
            }
            let scope = match restart_binding_unchanged(&self.credentials, binding) {
                Some(scope) => scope,
                // The identity lifecycle has just confirmed this login. With nothing revoked in
                // this process and no sign-out marker, a product store that names no scope is
                // treated as unread. That is not proof: this process compares the stored account
                // and installation with the labels it cached, so a store that another process
                // re-bound also reads as no scope here. The identity check above is what rejects
                // a different login; this result only stays open within the check budget.
                None if restart_binding_unreadable(&self.credentials, binding) => return Err(IdentityError::Storage),
                None => return Err(IdentityError::SessionChanged),
            };
            if WireCredentials::product_session(&self.credentials).as_ref() != Some(lease.access_token()) {
                self.credentials.update_product_session(&scope, lease.access_token()).map_err(|_| IdentityError::Storage)?;
            }
            Ok((scope, lease.login_generation()))
        })?
    }

    /// Replay durable intent only. The original settlement credential is deliberately the
    /// only credential supplied to this adapter, and a refusal leaves the row unresolved.
    fn recover_settlement(&self, binding: &RestartBinding, cancel: &RestartCancellation) {
        const MAX_FINALIZE_ATTEMPTS: usize = 4;
        let Some(root) = &self.ledger_root else { return };
        if cancel.is_cancelled() {
            return;
        }
        let Ok(mut ledger) = FileOperationStore::open(root) else {
            solidcraft_engine::note!("account: startup settlement could not open the ledger");
            return;
        };
        let _recovery_lock = match ledger.try_lock_settlement_recovery(&binding.scope) {
            Ok(Some(lock)) => lock,
            Ok(None) => return,
            Err(_) => {
                solidcraft_engine::note!("account: startup settlement could not lock the recovery pass");
                return;
            }
        };
        let Ok(mut rows) = ledger.unsettled_operations(Some(&binding.scope)) else {
            solidcraft_engine::note!("account: startup settlement could not verify the ledger inventory");
            return;
        };
        // Inventory is sorted by operation ID, including when the prior cursor
        // no longer appears (for example, its receipt went terminal).
        if let Some(cursor) = ledger.settlement_cursor(&binding.scope) {
            let after = rows.partition_point(|row| row.record().operation <= cursor);
            rows.rotate_left(after);
        }
        let mut attempts = 0;
        for row in rows {
            if cancel.is_cancelled() || attempts == MAX_FINALIZE_ATTEMPTS {
                break;
            }
            let UnsettledOperation::Owned(record) = row else { continue };
            let operation = &record.operation;
            let Ok(Some(intent)) = ledger.settlement_intent(operation) else { continue };
            let result = match intent {
                SettlementIntent::Commit(result) => result,
                SettlementIntent::Release(_) => BillingResult::FailedNoEffect,
            };
            // Another process may already have persisted a receipt since the inventory read.
            if !matches!(ledger.load(operation), Ok(Some(current)) if !current.status.is_terminal()) {
                continue;
            }
            let Some(credential) = WireCredentials::settlement_credential(&self.credentials, operation) else { continue };
            let mut service = HttpAccountService::with_transport(
                self.transport(),
                self.product.clone(),
                Box::new(FixedCredentials::none().with_settlement_credential(credential.expose_secret())),
                Box::new(self.credentials.clone()),
                Box::new(SystemMonotonicClock::new()),
            );
            if restart_binding_unchanged(&self.credentials, binding).is_none() || cancel.is_cancelled() {
                break;
            }
            if ledger.advance_settlement_cursor(&binding.scope, operation).is_err() {
                solidcraft_engine::note!("account: startup settlement could not advance the retry cursor");
                break;
            }
            if cancel.is_cancelled() {
                break;
            }
            attempts += 1;
            let receipt = service.finalize(&binding.scope, operation, result);
            let received_at = Instant::now();
            if cancel.is_cancelled() || restart_binding_unchanged(&self.credentials, binding).is_none() {
                break;
            }
            if receipt.is_ok() {
                self.settled.received(&binding.scope, binding.generation, received_at);
            }
            if let Ok(status) = receipt
                && status.is_terminal()
            {
                match ledger.mark_terminal(operation, status) {
                    // The recovered row is terminal; its settlement credential has no reader left.
                    Ok(()) | Err(intcad_entitlement::OperationStoreError::TerminalState) => {
                        let _ = self.credentials.forget_operation(operation);
                    }
                    Err(_) => solidcraft_engine::note!("account: startup settlement could not persist the terminal receipt"),
                }
            }
        }
    }
}

/// Re-read the exact scope, installation credential and revocation generation after the
/// network read. Any difference means the result belongs to a session that is no longer current.
fn restart_binding_unchanged(credentials: &CredentialSession, binding: &RestartBinding) -> Option<AuthenticatedHostScope> {
    if credentials.authority_generation() != binding.generation {
        return None;
    }
    let scope = credentials.authenticated_scope()?;
    if scope != binding.scope {
        return None;
    }
    if WireCredentials::installation_credential(credentials).as_ref() != Some(&binding.installation) {
        return None;
    }
    if credentials.authority_generation() != binding.generation {
        return None;
    }
    Some(scope)
}

/// Whether a binding that did not compare equal merely could not be read: this process revoked
/// nothing and still holds the binding's authority generation, and the store named no scope and
/// no installation credential that differs from the binding's.
fn restart_binding_unreadable(credentials: &CredentialSession, binding: &RestartBinding) -> bool {
    if credentials.is_revoked() || credentials.authority_generation() != binding.generation || matches!(credentials.logout_pending(), Ok(true)) {
        return false;
    }
    let scope = credentials.authenticated_scope();
    let installation = WireCredentials::installation_credential(credentials);
    scope.as_ref().is_none_or(|scope| scope == &binding.scope)
        && installation.as_ref().is_none_or(|installation| installation == &binding.installation)
        && !credentials.is_revoked()
        && credentials.authority_generation() == binding.generation
}

/// Whether one finished check left open if the saved sign-in is still `account`'s sign-in.
///
/// Open, in three ways. The check verified the sign-in and only its follow-up status read
/// failed: that read takes the identity barrier without waiting, so a billed operation
/// publishing its bearer wins. The lifecycle was busy or could not read its storage, so it never
/// looked. Or a renewal or re-read was deferred or met a network failure while the lifecycle
/// still holds the verified login it had before.
///
/// Answered, and acted on at once as before: signed out, a changed session, a refusal by the
/// server, an invalid reply, an unsupported client, storage that names a different account or a
/// newer login than the one verified, and a lifecycle that no longer holds a verified login
/// (after a resume, a clock step or a replaced credential whose own verification is pending).
fn check_unsettled(account: &str, verified: &Result<(AuthenticatedHostScope, u64), IdentityError>, status: &IdentityStatus) -> bool {
    let same_account = match status {
        IdentityStatus::Recovering => true,
        IdentityStatus::Active { account_id, .. } | IdentityStatus::PendingVerification { account_id } => account_id == account,
        IdentityStatus::SignedOut => false,
    };
    let still_verified = matches!(status, IdentityStatus::Active { .. });
    match verified {
        Ok(_) => same_account && !still_verified,
        Err(IdentityError::Storage | IdentityError::Busy) => same_account,
        Err(IdentityError::Transient | IdentityError::Throttled(_) | IdentityError::VerificationPending) => same_account && still_verified,
        Err(
            IdentityError::SignedOut
            | IdentityError::SessionChanged
            | IdentityError::Rejected
            | IdentityError::VersionUnsupported
            | IdentityError::Protocol
            | IdentityError::NotConfigured,
        ) => false,
    }
}

/// Account deadlines use the platform's suspend-inclusive monotonic epoch. A missing or
/// unreliable source expires deadlines instead of falling back to a different clock.
struct SystemMonotonicClock {
    #[cfg(not(target_os = "linux"))]
    clock: solidcraft_suspend_clock::SuspendClock,
    #[cfg(target_os = "linux")]
    failed: AtomicBool,
}

impl SystemMonotonicClock {
    fn new() -> Self {
        Self {
            #[cfg(not(target_os = "linux"))]
            clock: solidcraft_suspend_clock::SuspendClock::default(),
            #[cfg(target_os = "linux")]
            failed: AtomicBool::new(false),
        }
    }
}

impl MonotonicClock for SystemMonotonicClock {
    #[cfg(target_os = "linux")]
    fn now(&self) -> MonotonicInstant {
        // Never fall back to a different epoch on a clock error. At the saturated value
        // no half-open deadline (including one constructed from this reading) is live.
        let expired = MonotonicInstant::from_millis(0).saturating_add(Duration::MAX);
        if self.failed.load(Ordering::SeqCst) {
            return expired;
        }
        let sample = rustix::time::clock_gettime_dynamic(rustix::time::DynamicClockId::Boottime).ok().and_then(|time| {
            let seconds = u64::try_from(time.tv_sec).ok()?;
            let nanos = u32::try_from(time.tv_nsec).ok().filter(|nanos| *nanos < 1_000_000_000)?;
            Some(MonotonicInstant::from_millis(0).saturating_add(Duration::new(seconds, nanos)))
        });
        if let Some(sample) = sample {
            if !self.failed.load(Ordering::SeqCst) {
                return sample;
            }
        } else {
            self.failed.store(true, Ordering::SeqCst);
        }
        expired
    }

    #[cfg(not(target_os = "linux"))]
    fn now(&self) -> MonotonicInstant {
        MonotonicInstant::from_millis(0).saturating_add(self.clock.read().unwrap_or(Duration::MAX))
    }

    fn wall_now(&self) -> SystemTime {
        SystemTime::now()
    }
}

/// The desktop implementation of the UI account seam.
///
/// `sign_in` starts one explicit, cancellable worker; every network and credential step happens
/// off the window thread, and the snapshot methods only read cached worker state. Sign-out and
/// account switch cancel the worker and revoke the session before the durable cleanup starts.
/// The view is cached; the render path never calls the port.
#[derive(Default)]
struct CleanupStatus {
    /// The latest revocation generation whose durable cleanup has not finished.
    pending: Option<u64>,
    /// The owning generation's cleanup finished successfully and has not been adopted by `poll`.
    completed: bool,
    /// The latest generation's cleanup error; the session stays fail-closed until a reviewed
    /// sign-in path can repair it.
    error: Option<Refusal>,
}

struct DesktopAccountPort {
    runtime: AccountRuntime,
    view: AccountView,
    /// The last accepted `/v1/status` snapshot for [`Self::active_login`].
    credits: Option<CreditSnapshot>,
    /// The last fetch failed; the retained snapshot is shown as not updated.
    credits_stale: bool,
    credit_schedule: CreditSchedule,
    /// The one fetch worker in flight. Its result is published only for the login that started it.
    credit_job: Option<CreditJob>,
    activation_after_settlement: bool,
    active_login: Option<ActiveLogin>,
    lifecycle: Option<LifecycleEvent>,
    restored: Option<AuthenticatedHostScope>,
    /// `true` until a reviewed sign-in path or confirmed cleanup has cleared a durable logout
    /// marker. It keeps the failed-cleanup identity fail-closed across this process too.
    logout: StartupLogout,
    secure_store: bool,
    generation: u64,
    cleanup: Arc<Mutex<CleanupStatus>>,
    /// The bounded restart check, if a complete persisted pair was captured at startup. A
    /// verified result installs the account service for that exact scope; any explicit sign-in,
    /// sign-out, switch or shutdown retires it.
    restart: Option<RestartJob>,
    restore: Option<RestoreWindow>,
    /// Automatic checks since the last answer that could not tell whether the signed-in view's
    /// login is still current. The view survives them up to the restore budgets.
    unsettled: Option<UnsettledChecks>,
    /// The stable binding to maintain after restart or explicit login.
    identity_binding: Option<RestartBinding>,
    next_identity_poll: Instant,
    authority_handed_off: Option<(AuthenticatedHostScope, u64)>,
    identity_expired: bool,
    // Unlike credential cleanup, a retired network check must not hold up exit.
    restart_workers: Vec<std::thread::JoinHandle<()>>,
    #[cfg(test)]
    on_restart_wait: Option<mpsc::Sender<()>>,
    workers: Vec<std::thread::JoinHandle<()>>,
    login_attempt: u64,
    login_status: Arc<Mutex<LoginStatus>>,
    /// One trusted press asked to open the verified page of this exact attempt when the code
    /// arrives. Consumed by that open, a cancel, a failure, expiry, sign-out or a newer attempt.
    open_when_ready: Option<(u64, Instant)>,
    /// The revoked Server account id of a switch attempt that has not finished yet.
    switch_from: Option<(u64, String)>,
    /// A switch attempt ended failed or expired. Keep its revoked Server account id so a retry
    /// still shows the switch hint and reports the same account, until that retry finishes, is
    /// canceled, signs out, or a new switch starts.
    switch_retry: Option<String>,
    /// A switch revoked successfully and starts its sign-in once the cleanup confirms.
    switch_pending: Option<SwitchPending>,
    /// Held by the worker for staging, promotion and the final commit marker. Cancel and sign-out
    /// try-lock it: a cancel during promotion is refused without waiting on keyring IO.
    persist_gate: Arc<Mutex<()>>,
    login_workers: Vec<std::thread::JoinHandle<()>>,
    browser: Arc<dyn BrowserLauncher>,
    runner: LoginRunner,
}

/// One bounded credit fetch, tagged with the exact login it was started for.
struct CreditJob {
    login: LoginKey,
    // The receiver is only polled via exclusive access; the mutex supplies Sync to the port.
    result: Mutex<Receiver<Option<CreditSnapshot>>>,
}

#[derive(Clone, PartialEq, Eq)]
struct LoginKey {
    scope: AuthenticatedHostScope,
    authority_generation: u64,
    login_generation: u64,
}

struct ActiveLogin {
    key: LoginKey,
    email: Option<String>,
}

/// A **Switch account** press that revoked the old session and must start one new sign-in after
/// the durable cleanup confirms. `account` is the revoked Server account id, never the email.
/// `at` is the trusted press time that owns the one browser intent, or `None` for a plain press.
struct SwitchPending {
    account: Option<String>,
    at: Option<Instant>,
}

impl DesktopAccountPort {
    fn retire_control_renewal(&self) {
        if let Some(job) = &self.runtime.control_renewal {
            job.cancel();
        }
    }

    fn new(runtime: AccountRuntime, startup: &AccountStartup) -> Self {
        let view = current_view(startup);
        let mut port = Self {
            runtime,
            view,
            credits: None,
            credits_stale: false,
            credit_schedule: CreditSchedule::new(),
            credit_job: None,
            activation_after_settlement: false,
            active_login: None,
            lifecycle: None,
            restored: startup.restored.clone(),
            logout: startup.logout,
            secure_store: startup.secure_store,
            generation: 0,
            cleanup: Arc::new(Mutex::new(CleanupStatus::default())),
            restart: None,
            restore: None,
            unsettled: None,
            identity_binding: startup.restart.clone(),
            next_identity_poll: Instant::now(),
            authority_handed_off: None,
            identity_expired: false,
            restart_workers: Vec::new(),
            #[cfg(test)]
            on_restart_wait: None,
            workers: Vec::new(),
            login_attempt: 0,
            login_status: Arc::new(Mutex::new(LoginStatus::default())),
            open_when_ready: None,
            switch_from: None,
            switch_retry: None,
            switch_pending: None,
            persist_gate: Arc::new(Mutex::new(())),
            login_workers: Vec::new(),
            browser: Arc::new(SystemBrowserLauncher),
            runner: production_login_runner(),
        };
        #[cfg(test)]
        if let Some((browser, runner)) = port.runtime.login_seams.take() {
            port.browser = browser;
            port.runner = runner;
        }
        if let Some(binding) = startup.restart.clone() {
            port.view = recovering_view(Some(binding.scope.account().as_str().to_owned()), false);
            port.start_identity_check(binding, IdentityTrigger::Resume, false);
        }
        port
    }

    /// Start the one bounded restart check on its own native worker and return at once. The
    /// window's thread never performs this HTTP read.
    fn start_identity_check(&mut self, binding: RestartBinding, trigger: IdentityTrigger, recheck: bool) {
        if trigger == IdentityTrigger::Resume {
            self.restore = Some(RestoreWindow { started: Instant::now(), failures: 0, manual: false });
        }
        let Some(verifier) = self.runtime.restart_verifier() else {
            solidcraft_engine::note!("account: a restart candidate has no complete service configuration; signed-in view stays closed");
            self.identity_check_unavailable();
            return;
        };
        self.reap_workers();
        if self.restart_workers.len() >= MAX_RESTART_WORKERS {
            solidcraft_engine::note!("account: previous sign-in checks are still finishing");
            self.identity_check_unavailable();
            return;
        }
        let shared = Arc::new(Mutex::new(RestartShared::default()));
        let cancel = RestartCancellation::default();
        let worker_shared = Arc::clone(&shared);
        let worker_cancel = cancel.clone();
        let worker = std::thread::Builder::new().name("intcad-account-restart".into()).spawn(move || {
            verifier.prune_pass();
            let verified = verifier.verify(&binding, &worker_cancel, trigger, recheck);
            #[cfg(test)]
            if let Some(hook) = &verifier.after_verify {
                hook();
            }
            let read = match &verified {
                Err(IdentityError::SignedOut) => IdentityStatus::SignedOut,
                _ => verifier.identity.status(),
            };
            // Only the automatic check may leave its question open; a check the person asked for
            // shows what it found.
            // A sign-out publishes its marker before it deletes anything and may then hold the
            // identity barrier for the whole delete, which reads here as a busy lifecycle. The
            // marker is the answer. A marker that cannot be read leaves the question open: the
            // same unreadable store is what the open result is for, and it is still bounded.
            let unsettled = trigger == IdentityTrigger::Background
                && !recheck
                && check_unsettled(binding.scope.account().as_str(), &verified, &read)
                && !matches!(verifier.credentials.logout_pending(), Ok(true))
                // A store that refused a write has closed the credentials for this run; no
                // later check of this process can find them open again.
                && !verifier.credentials.storage_failed();
            let status = match (&verified, read) {
                (Err(error), IdentityStatus::Active { .. } | IdentityStatus::SignedOut) if *error != IdentityError::SignedOut => {
                    IdentityStatus::Recovering
                }
                (_, read) => read,
            };
            let version_unsupported = matches!(&verified, Err(IdentityError::VersionUnsupported));
            let retry_at = match &verified {
                Err(IdentityError::Throttled(delay)) => Some(Instant::now() + (*delay).min(RESTORE_BUDGET)),
                _ => None,
            };
            // A retired job no longer has a reader.
            if worker_cancel.is_cancelled() {
                return;
            }
            let scope = match verified {
                Ok((scope, generation)) if matches!(&status, IdentityStatus::Active { account_id, login_generation, .. }
                    if *login_generation == generation && account_id == scope.account().as_str()) => Some(scope),
                Ok(_) => {
                    solidcraft_engine::note!("account: saved sign-in no longer active after verification");
                    None
                }
                Err(IdentityError::Throttled(_)) => None,
                Err(error) => {
                    solidcraft_engine::note!("account: saved sign-in check failed ({error})");
                    None
                }
            };
            let Ok(mut shared) = worker_shared.lock() else { return };
            if worker_cancel.is_cancelled() {
                return;
            }
            // Publish verification independently of ledger I/O. Keep the worker
            // occupied until replay finishes so no second pass races settlement.
            let settle = scope.is_some() && trigger == IdentityTrigger::Resume && verifier.ledger_root.is_some();
            shared.done = !settle;
            shared.version_unsupported = version_unsupported;
            shared.retry_at = retry_at;
            shared.unsettled = unsettled;
            shared.scope = scope;
            shared.status = Some(status);
            drop(shared);
            if settle {
                verifier.recover_settlement(&binding, &worker_cancel);
                if let Ok(mut shared) = worker_shared.lock() {
                    shared.done = true;
                }
            }
        });
        match worker {
            Ok(handle) => {
                let worker_id = handle.thread().id();
                self.restart_workers.push(handle);
                self.restart = Some(RestartJob { worker_id, cancel, shared });
            }
            Err(_) => {
                solidcraft_engine::note!("account: the bounded restart check could not start; signed-in view stays closed");
                self.identity_check_unavailable();
            }
        }
    }

    /// Retire the restart check without waiting on its network request or shared result.
    fn cancel_restart(&mut self) {
        self.restore = None;
        if let Some(job) = self.restart.take() {
            job.cancel.cancel();
        }
    }

    fn shutdown_restart(&mut self) {
        let current = self.restart.as_ref().map(|job| job.worker_id);
        self.cancel_restart();
        // Cancellation closes publication, but a refresh already sent may have
        // consumed the saved token. Let that worker persist its replacement.
        // A previously retired worker must never consume the shutdown budget.
        let deadline = Instant::now() + RESTART_SHUTDOWN_TIMEOUT;
        for worker in self.restart_workers.drain(..) {
            if Some(worker.thread().id()) != current {
                continue;
            }
            while !worker.is_finished() {
                #[cfg(test)]
                if let Some(waiting) = self.on_restart_wait.take() {
                    let _ = waiting.send(());
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    solidcraft_engine::note!("account: current sign-in check exceeded the shutdown deadline");
                    return;
                }
                std::thread::sleep(remaining.min(Duration::from_millis(10)));
            }
            let _ = worker.join();
        }
    }

    fn identity_check_unavailable(&mut self) {
        if self.restore.is_some() {
            self.fail_restore();
        } else {
            self.runtime.identity_ready.store(false, Ordering::Release);
            self.view = recovering_view(self.view.account_label.clone(), false);
        }
    }

    fn fail_restore(&mut self) {
        self.cancel_restart();
        self.runtime.identity_ready.store(false, Ordering::Release);
        self.view = AccountView {
            sign_in_state: SignInState::RecoveryFailed,
            account_label: self.view.account_label.clone(),
            // Every route here carries the reason: a store that refused a request stays
            // closed until Intcad restarts, whether the check was automatic, at startup or
            // asked for with Retry.
            storage_refused: self.runtime.credentials.storage_failed(),
            ..AccountView::unavailable()
        };
        solidcraft_engine::note!("account: saved sign-in could not be confirmed; automatic checks stopped");
    }

    #[cfg(test)]
    fn verified_restart_account(&self) -> Option<String> {
        let shared = self.restart.as_ref()?.shared.try_lock().ok()?;
        Some(shared.scope.as_ref()?.account().as_str().to_owned())
    }

    /// Sign-out, an account switch and an identity sign-out all end the credit history: the
    /// snapshot, the running fetch's result and the schedule belong to the login being retired.
    fn clear_credits(&mut self) {
        self.credits = None;
        self.credits_stale = false;
        self.credit_job = None;
        self.activation_after_settlement = false;
        self.credit_schedule.reset();
        self.active_login = None;
    }

    fn login_is_current(&self, key: &LoginKey) -> bool {
        !self.runtime.credentials.is_revoked() && self.runtime.credentials.authority_generation() == key.authority_generation
    }

    /// Decorate the adopted view with display data from its own verified login only.
    fn decorated(&self, mut view: AccountView) -> AccountView {
        if let Some(login) = self.active_login.as_ref().filter(|login| {
            view.signed_in && view.account_label.as_deref() == Some(login.key.scope.account().as_str()) && self.login_is_current(&login.key)
        }) {
            view.account_email = login.email.clone();
            let snapshot = self.credits.as_ref().filter(|snapshot| {
                view.account_label.as_deref() == Some(snapshot.account.as_str()) && snapshot.login_generation == login.key.login_generation
            });
            view = apply_credits(view, snapshot, self.credits_stale, self.activation_after_settlement || self.credit_schedule.pending());
        }
        self.with_version_notice(view)
    }

    /// A verified login became the active one. Credits belong to one login: drop the previous
    /// snapshot and fetch once for this login. A background check of the unchanged login reports
    /// the same pair, so it never refetches.
    fn observe_active_login(&mut self, key: LoginKey, email: Option<String>) {
        let changed = self.active_login.as_ref().is_none_or(|login| login.key != key);
        if changed {
            self.clear_credits();
        }
        self.active_login = Some(ActiveLogin { key, email });
        let now = Instant::now();
        if changed && self.credit_schedule.on_activation(now) {
            // Read the resulting balance after any startup receipts, not before.
            self.activation_after_settlement = self.restart_waiting();
            if !self.activation_after_settlement {
                self.start_credit_fetch(now);
            }
        }
    }

    /// Start the one bounded `/v1/status` read on its own worker. The window thread only spawns
    /// and later reads the result; it never performs the request.
    fn start_credit_fetch(&mut self, now: Instant) {
        if self.activation_after_settlement {
            return;
        }
        let Some(login) = self.active_login.as_ref().map(|login| login.key.clone()) else { return };
        if !self.view.signed_in || !self.login_is_current(&login) || !self.runtime.identity_ready.load(Ordering::Acquire) {
            return;
        }
        self.credit_schedule.started(now);
        let Some((config, clock)) = self.runtime.config.as_ref().zip(self.runtime.clock.as_ref()) else {
            self.finish_credit_fetch(None, now);
            return;
        };
        let connection = config.product.clone();
        let clock = SharedClock(Arc::clone(clock));
        let transport = self.runtime.restart_transport.clone();
        let credentials = self.runtime.credentials.clone();
        let worker_login = login.clone();
        let (published, result) = mpsc::channel();
        self.reap_workers();
        let worker = std::thread::Builder::new().name("intcad-account-credits".into()).spawn(move || {
            let snapshot = (|| {
                let bearer = credentials.bound_product_session(&worker_login.scope, worker_login.authority_generation)?;
                let transport = match transport {
                    Some(factory) => factory(),
                    None => Box::new(UreqTransport::with_limits(PRODUCT_REQUEST_TIMEOUT, RESTART_STATUS_CONNECT_TIMEOUT)),
                };
                let service = HttpAccountService::with_transport(
                    transport,
                    connection,
                    Box::new(FixedCredentials::none().with_product_session(bearer.expose_secret())),
                    Box::new(credentials),
                    Box::new(clock.clone()),
                );
                let (account, availability) = service.status_snapshot().ok()?;
                let at = Timestamp(clock.wall_now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs()));
                (account == worker_login.scope.account().as_str()).then_some(CreditSnapshot {
                    account,
                    login_generation: worker_login.login_generation,
                    availability,
                    at,
                })
            })();
            let _ = published.send(snapshot);
        });
        match worker {
            Ok(handle) => {
                self.workers.push(handle);
                self.credit_job = Some(CreditJob { login, result: Mutex::new(result) });
            }
            Err(_) => {
                solidcraft_engine::note!("account: the credit fetch could not start");
                self.finish_credit_fetch(None, now);
            }
        }
    }

    fn finish_credit_fetch(&mut self, snapshot: Option<CreditSnapshot>, now: Instant) {
        self.credit_schedule.finished(snapshot.is_some(), now);
        self.credits_stale = snapshot.is_none();
        if snapshot.is_some() {
            self.credits = snapshot;
        }
    }

    /// Adopt a finished fetch, notice new settlement answers, and start a due fetch. Returns true
    /// when the credit state changed, so the cached view is refreshed even without an identity
    /// event. A result is published only for the login that started it.
    fn poll_credits(&mut self) -> bool {
        self.poll_credits_at(Instant::now())
    }

    fn poll_credits_at(&mut self, now: Instant) -> bool {
        let Some(active) = self.active_login.as_ref() else { return false };
        let mut changed = false;
        if let Ok(receipts) = self.runtime.settlement_receipts.get_mut() {
            for receipt in receipts.try_iter() {
                if receipt.authority_generation == active.key.authority_generation && receipt.scope == active.key.scope {
                    self.credit_schedule.on_settlement(receipt.at);
                    changed = true;
                }
            }
        }
        let finished = self.credit_job.as_mut().and_then(|job| match job.result.get_mut().map(|receiver| receiver.try_recv()) {
            Ok(Ok(snapshot)) => Some(snapshot),
            Ok(Err(TryRecvError::Empty)) => None,
            Ok(Err(TryRecvError::Disconnected)) | Err(_) => Some(None),
        });
        if let Some(snapshot) = finished && let Some(job) = self.credit_job.take() {
            let snapshot = snapshot.filter(|_| active.key == job.login && self.login_is_current(&job.login));
            self.finish_credit_fetch(snapshot, now);
            changed = true;
        }
        if self.activation_after_settlement && !self.restart_waiting() {
            self.activation_after_settlement = false;
            self.start_credit_fetch(now);
            changed = true;
        } else if self.view.signed_in && self.runtime.identity_ready.load(Ordering::Acquire) && self.credit_schedule.due(now) {
            self.start_credit_fetch(now);
            changed = true;
        }
        changed
    }

    fn with_version_notice(&self, mut view: AccountView) -> AccountView {
        if self.runtime.service_version_unsupported.as_ref().is_some_and(|unsupported| unsupported.load(Ordering::Relaxed))
            || self.restart.as_ref().is_some_and(|job| job.shared.try_lock().is_ok_and(|shared| shared.version_unsupported))
        {
            view.tool_blocked = Some(RefusalCode::VersionUnsupported);
        }
        view
    }

    fn restart_waiting(&self) -> bool {
        self.restart.as_ref().is_some_and(|job| match job.shared.try_lock() {
            Ok(shared) => !shared.done,
            Err(TryLockError::WouldBlock) => true,
            Err(TryLockError::Poisoned(_)) => false,
        })
    }

    #[cfg(test)]
    fn with_seams(mut self, browser: Arc<dyn BrowserLauncher>, runner: LoginRunner) -> Self {
        self.browser = browser;
        self.runner = runner;
        self
    }

    fn login_pending(&self) -> bool {
        self.view.sign_in_state.pending()
    }

    /// Rerun finished handles only. A live canceled worker stays in the bounded list; no UI path
    /// joins it.
    fn reap_login_workers(&mut self) {
        let mut live = Vec::with_capacity(self.login_workers.len());
        for worker in std::mem::take(&mut self.login_workers) {
            if worker.is_finished() {
                let _ = worker.join();
            } else {
                live.push(worker);
            }
        }
        self.login_workers = live;
    }

    fn retired_login_workers(&mut self) -> usize {
        self.reap_login_workers();
        self.login_workers.len()
    }

    /// Advance the generation without taking the persistence gate, so cancel and retry never wait
    /// on a keyring write. A worker that already entered its final write observes the changed
    /// generation and removes its own attempt write off the window thread.
    fn invalidate_login(&mut self, status: Option<&mut LoginStatus>) {
        self.login_attempt = self.login_attempt.wrapping_add(1);
        if let Some(status) = status {
            *status = LoginStatus::default();
            status.attempt = self.login_attempt;
        }
        self.open_when_ready = None;
        self.switch_from = None;
        self.switch_retry = None;
        self.switch_pending = None;
        self.view.sign_in_state = SignInState::Idle;
        self.view.sign_in_prompt = None;
        self.view.sign_in_challenge_received = false;
        self.view.sign_in_browser_opened = false;
        self.view.switch_account_pending = false;
        self.view.same_account_returned = false;
        self.view.sign_in_error = None;
    }

    fn poll_login(&mut self) -> Option<AccountView> {
        self.reap_login_workers();
        let status_slot = Arc::clone(&self.login_status);
        let mut status = status_slot.try_lock().ok()?;
        if status.attempt != self.login_attempt {
            return None;
        }
        let mut verified = None;
        let mut cleared = false;
        let terminal = match status.phase {
            LoginPhase::Idle => return None,
            LoginPhase::Starting => {
                self.view.sign_in_state = SignInState::Starting;
                self.view.sign_in_prompt = None;
                self.view.sign_in_error = None;
                self.view.switch_account_pending = self.switch_from.as_ref().is_some_and(|(attempt, _)| *attempt == status.attempt);
                None
            }
            LoginPhase::Waiting => {
                self.view.sign_in_state = SignInState::Waiting;
                self.view.sign_in_prompt = status.challenge.as_ref().map(|challenge| challenge.prompt.clone());
                self.view.sign_in_challenge_received = status.challenge_received;
                self.view.sign_in_error = None;
                self.view.switch_account_pending = self.switch_from.as_ref().is_some_and(|(attempt, _)| *attempt == status.attempt);
                None
            }
            LoginPhase::Done => {
                let account = status.account.clone()?;
                self.logout = StartupLogout::Clear;
                self.clear_credits();
                verified = Some(status.binding.take());
                let same_account =
                    self.switch_from.take().is_some_and(|(attempt, revoked)| attempt == status.attempt && account == revoked);
                self.open_when_ready = None;
                self.switch_retry = None;
                self.view = signed_in_view(account, None);
                self.view.same_account_returned = same_account;
                Some(())
            }
            LoginPhase::Expired => {
                cleared = true;
                self.open_when_ready = None;
                self.switch_retry =
                    self.switch_from.take().filter(|(attempt, _)| *attempt == status.attempt).map(|(_, account)| account);
                self.view = AccountView {
                    sign_in_state: SignInState::Expired,
                    sign_in_challenge_received: status.challenge_received,
                    ..AccountView::signed_out()
                };
                Some(())
            }
            LoginPhase::Failed(code) => {
                cleared = true;
                self.open_when_ready = None;
                self.switch_retry =
                    self.switch_from.take().filter(|(attempt, _)| *attempt == status.attempt).map(|(_, account)| account);
                self.view = if self.runtime.credentials.is_revoked() {
                    AccountView { sign_out_error: Some(code), ..AccountView::unavailable() }
                } else {
                    AccountView {
                        sign_in_state: SignInState::Failed,
                        sign_in_error: Some(code),
                        sign_in_challenge_received: status.challenge_received,
                        ..AccountView::signed_out()
                    }
                };
                Some(())
            }
        };
        if terminal.is_some() {
            // A terminal snapshot is adopted once. A later sign-out must not be resurrected by a
            // stale worker result.
            status.phase = LoginPhase::Idle;
            status.challenge = None;
            status.account = None;
        }
        // Service installation uses the binding captured by the sign-in worker.
        drop(status);
        if let Some(binding) = verified {
            self.identity_binding = binding;
            self.unsettled = None;
            let admitted = self
                .identity_binding
                .as_ref()
                .is_some_and(|binding| self.runtime.install_proved_service(&binding.scope, binding.generation));
            self.runtime.identity_ready.store(admitted, Ordering::Release);
            if !admitted {
                solidcraft_engine::note!("account: the verified sign-in produced no provable scope; commit authority stays closed");
            }
            if let Some(binding) = self.identity_binding.clone() {
                self.start_identity_check(binding, IdentityTrigger::Background, false);
                self.next_identity_poll = Instant::now() + IDENTITY_POLL_INTERVAL;
            }
        } else if cleared {
            self.refuse_sign_in();
        }
        Some(self.view.clone())
    }

    fn poll_cleanup(&mut self) -> Option<AccountView> {
        let (pending, error, completed) = {
            let mut status = self.cleanup.try_lock().ok()?;
            let completed = if status.pending.is_some() || status.error.is_some() {
                false
            } else if status.completed {
                status.completed = false;
                true
            } else {
                // A startup recovery view or a pending action is not changed until its own worker
                // reports. An unreadable startup state has no cleanup to adopt.
                return None;
            };
            (status.pending.is_some(), status.error.as_ref().map(|refusal| refusal.code), completed)
        };
        if error.is_some() {
            // A failed revocation starts nothing. In particular it must not leave a deferred
            // switch intent that a later Retry sign out would start with its old press time.
            self.switch_pending = None;
            self.switch_retry = None;
        }
        if completed && self.secure_store {
            // The worker deleted the marker only after the old authority was gone. This is the one
            // place a readable startup tombstone becomes ordinary signed-out state.
            self.logout = StartupLogout::Clear;
        }
        self.view = if self.secure_store && !pending && error.is_none() && completed {
            if self.runtime.identity.is_some() {
                AccountView {
                    sign_in_state: if self.identity_expired { SignInState::IdentityExpired } else { SignInState::Idle },
                    ..AccountView::signed_out()
                }
            } else {
                AccountView::unavailable()
            }
        } else {
            AccountView { sign_out_pending: pending, sign_out_error: error, ..AccountView::unavailable() }
        };
        if completed {
            self.start_switch_sign_in();
        }
        Some(self.view.clone())
    }

    /// Refuse account work while a durable sign-out is unconfirmed, a cleanup is running or its
    /// latest generation failed. An unreadable status is itself a refusal.
    fn cleanup_confirmed(&self) -> Result<(), Refusal> {
        if self.logout != StartupLogout::Clear {
            return Err(account_unavailable("a previous sign-out is not yet confirmed"));
        }
        let status = self.cleanup.try_lock().map_err(|_| account_unavailable("the account cleanup state is unavailable"))?;
        if status.pending.is_some() {
            return Err(account_unavailable("the sign-out cleanup is still running"));
        }
        if let Some(error) = &status.error {
            return Err(error.clone());
        }
        if self.runtime.credentials.is_revoked() {
            return Err(account_unavailable("the account authority is revoked"));
        }
        Ok(())
    }

    /// Revoke authority in this process immediately and run the durable tombstone + delete on a
    /// worker. The worker's result is applied only for its own generation, so a late result from
    /// an older switch can never clear a newer cleanup state.
    fn revoke(&mut self, event: LifecycleEvent) -> Result<(), Refusal> {
        if !self.secure_store || (self.runtime.config.is_some() && self.runtime.identity.is_none()) {
            return Err(account_unavailable("no secure credential store is available"));
        }
        if self.logout == StartupLogout::Unreadable {
            return Err(account_unavailable("the account storage state cannot be read"));
        }
        let gate_holder = Arc::clone(&self.persist_gate);
        let gate = match gate_holder.try_lock() {
            Ok(gate) => gate,
            Err(_) => {
                return Err(account_unavailable("the sign-in is completing; sign out again after it finishes"));
            }
        };
        // Publish the new generation and set the barrier in the same short lock. A finishing
        // older worker takes that lock before clearing anything, so it can never clear a newer
        // barrier between generation publication and its own stale-result check. No keyring IO
        // happens while this lock is held.
        let cleanup = Arc::clone(&self.cleanup);
        let mut status = match cleanup.try_lock() {
            Ok(status) => status,
            Err(TryLockError::WouldBlock) => return Err(account_unavailable("the account cleanup state is busy")),
            Err(TryLockError::Poisoned(_)) => {
                self.identity_expired = false;
                self.clear_credits();
                self.runtime.credentials.revoke_in_process();
                self.runtime.clear_account_service();
                self.cancel_restart();
                self.retire_control_renewal();
                self.invalidate_login(None);
                self.lifecycle = Some(event);
                let error = account_unavailable("the account cleanup state is unavailable");
                self.view = AccountView { sign_out_error: Some(error.code), ..AccountView::unavailable() };
                return Err(error);
            }
        };
        if status.pending.is_some() {
            return Err(account_unavailable("a sign-out is already pending; wait for it to finish or try again"));
        }
        let login_status = Arc::clone(&self.login_status);
        let mut login = match login_status.try_lock() {
            Ok(login) => Some(login),
            Err(TryLockError::WouldBlock) => return Err(account_unavailable("the sign-in state is busy")),
            Err(TryLockError::Poisoned(_)) => None,
        };
        // Authority is revoked in this process now. The durable tombstone and delete run on one
        // worker; this action does not claim durable completion until that worker confirms its
        // own generation. No keyring write or delete happens on the window thread.
        self.identity_expired = false;
        self.clear_credits();
        self.runtime.credentials.revoke_in_process();
        self.runtime.clear_account_service();
        self.authority_handed_off = None;
        self.cancel_restart();
        self.identity_binding = None;
        self.unsettled = None;
        self.retire_control_renewal();
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        status.pending = Some(generation);
        status.completed = false;
        status.error = None;
        self.invalidate_login(login.as_deref_mut());
        drop(login);
        drop(gate);
        self.lifecycle = Some(event);
        self.view = AccountView { sign_out_pending: true, ..AccountView::unavailable() };

        let credentials = self.runtime.credentials.clone();
        let identity = self.runtime.identity.clone();
        let cleanup = Arc::clone(&cleanup);
        let ledger_root = self.runtime.ledger_root.clone();
        let worker = std::thread::Builder::new().name("intcad-account-cleanup".into()).spawn(move || {
            // Publish both barriers before deleting the product credentials. If the identity
            // barrier fails, leave the original credentials intact for a cleanup retry.
            let attempt = || match &identity {
                Some(identity) => identity
                    .mark_logout_pending_with_credentials(&credentials)
                    .and_then(|(identity_fence, product_fence)| {
                        identity.sign_out_fenced_with_credentials(identity_fence, &credentials, product_fence)
                    })
                    .is_ok(),
                None => credentials.sign_out_keeping_revocation().is_ok(),
            };
            // The marker is a new entry, and a store at capacity accepts none. Only after such
            // a refusal, and only while no marker is stored: free the few entries it needs from
            // what carries no authority, and try once more.
            let result = attempt()
                || (matches!(credentials.logout_pending(), Ok(false))
                    && ledger_root.and_then(|root| FileOperationStore::open(root).ok()).is_some_and(|ledger| make_room_for_sign_out_marker(&credentials, &ledger) > 0)
                    && attempt());
            if let Ok(mut status) = cleanup.lock()
                && status.pending == Some(generation)
            {
                status.pending = None;
                if result {
                    // Only the owning generation may lift the barrier.
                    credentials.end_revocation();
                    status.error = None;
                    status.completed = true;
                } else {
                    status.error = Some(account_unavailable("the account session cleanup did not complete"));
                }
            }
        });
        match worker {
            Ok(handle) => {
                self.workers.push(handle);
                Ok(())
            }
            // In-process authority and the event are already applied. The durable marker was
            // never written, so the status says cleanup never started (not that it is pending),
            // and this process stays fail-closed; cross-process suppression cannot be claimed.
            Err(_) => {
                let error = account_unavailable("the sign-out cleanup could not start");
                self.view.sign_out_pending = false;
                self.view.sign_out_error = Some(error.code);
                status.pending = None;
                status.completed = false;
                status.error = Some(error.clone());
                Err(error)
            }
        }
    }

    fn join_workers(&mut self) {
        // Exit-only serialization: wait for an in-progress promotion to become the documented
        // winner before invalidating the generation. Never invalidate first and then accept a
        // commit that was already inside the gate.
        let gate_holder = Arc::clone(&self.persist_gate);
        let gate = gate_holder.lock();
        let status = Arc::clone(&self.login_status);
        self.invalidate_login(status.lock().ok().as_deref_mut());
        drop(gate);
        let login_workers = std::mem::take(&mut self.login_workers);
        for worker in login_workers {
            let _ = worker.join();
        }
        for worker in self.workers.drain(..).chain(self.restart_workers.drain(..)) {
            let _ = worker.join();
        }
    }

    fn reap_workers(&mut self) {
        self.restart_workers.retain(|worker| !worker.is_finished());
        let mut index = 0;
        while index < self.workers.len() {
            if self.workers[index].is_finished() {
                let _ = self.workers.swap_remove(index).join();
            } else {
                index += 1;
            }
        }
    }

    fn poll_identity(&mut self) -> Option<AccountView> {
        let result = self.restart.as_ref().and_then(|job| {
            let mut shared = job.shared.try_lock().ok()?;
            Some((shared.status.take()?, shared.scope.take(), shared.version_unsupported, shared.retry_at, std::mem::take(&mut shared.unsettled)))
        });
        if let Some((status, scope, version_unsupported, retry_at, unsettled)) = result {
            self.next_identity_poll = retry_at.unwrap_or_else(|| Instant::now() + IDENTITY_POLL_INTERVAL);
            if unsettled && self.keeps_signed_in_view(retry_at.is_some()) {
                // Not an answer: the view, the installed service and the display data stay as
                // the last answer left them, and the next check asks again.
                let window = self.unsettled.get_or_insert(UnsettledChecks { started: Instant::now(), failures: 0 });
                window.failures += u8::from(retry_at.is_none());
                solidcraft_engine::note!(
                    "account: saved sign-in check could not tell; the signed-in view is kept ({} of {RESTORE_MAX_FAILURES}, {}s of {}s)",
                    window.failures,
                    window.started.elapsed().as_secs(),
                    RESTORE_BUDGET.as_secs()
                );
                return None;
            }
            if unsettled && self.view.signed_in {
                solidcraft_engine::note!("account: saved sign-in could not be confirmed within its budget; the view shows recovering");
            }
            self.unsettled = None;
            if let Some(login) = &mut self.active_login {
                login.email = None;
            }
            match (status, scope) {
                (IdentityStatus::Active { account_id, login_generation, email, .. }, Some(scope)) => {
                    let key = self.identity_binding.as_ref()
                        .filter(|binding| binding.scope == scope && scope.account().as_str() == account_id)
                        .map(|binding| LoginKey { scope, authority_generation: binding.generation, login_generation });
                    let proved = key.filter(|key| {
                        let handed_off = self.authority_handed_off.as_ref()
                            .is_some_and(|(scope, generation)| scope == &key.scope && *generation == key.authority_generation);
                        self.login_is_current(key) && (handed_off || self.runtime.install_proved_service(&key.scope, key.authority_generation))
                    });
                    self.runtime.identity_ready.store(proved.is_some(), Ordering::Release);
                    if let Some(key) = proved {
                        self.restore = None;
                        let same_account = self.view.same_account_returned;
                        self.view = signed_in_view(account_id, None);
                        self.view.same_account_returned = same_account;
                        self.observe_active_login(key, email);
                    } else {
                        solidcraft_engine::note!("account: saved sign-in proof no longer matches the current login");
                        self.view = recovering_view(Some(account_id), false);
                    }
                }
                (IdentityStatus::SignedOut, _) => {
                    if let Err(error) = self.revoke(LifecycleEvent::SignedOut) {
                        self.runtime.credentials.revoke_in_process();
                        self.runtime.clear_account_service();
                        self.retire_control_renewal();
                        self.identity_binding = None;
                        self.lifecycle = Some(LifecycleEvent::SignedOut);
                        self.view = AccountView { sign_out_error: Some(error.code), ..AccountView::unavailable() };
                    } else {
                        self.identity_expired = true;
                    }
                }
                (IdentityStatus::PendingVerification { account_id }, _) => {
                    self.runtime.identity_ready.store(false, Ordering::Release);
                    self.view = recovering_view(Some(account_id), true);
                }
                _ => {
                    self.runtime.identity_ready.store(false, Ordering::Release);
                    self.view = recovering_view(self.view.account_label.clone(), false);
                }
            }
            if version_unsupported {
                self.restore = None;
                self.view.sign_in_state = SignInState::Idle;
                self.view.tool_blocked = Some(RefusalCode::VersionUnsupported);
            } else if self.view.sign_in_state.recovering() && let Some(window) = &mut self.restore {
                if retry_at.is_none() {
                    window.failures += 1;
                }
                if window.manual || window.failures >= RESTORE_MAX_FAILURES || window.started.elapsed() >= RESTORE_BUDGET {
                    self.fail_restore();
                }
            } else if self.view.sign_in_state.recovering() && self.runtime.credentials.storage_failed() {
                // Recovering would never end: every check of this run meets the same closed
                // credentials. Stop in the state that offers Retry and Sign out.
                solidcraft_engine::note!("account: the credential store refused a request earlier; the saved sign-in cannot be confirmed until Intcad restarts");
                self.fail_restore();
            }
            return Some(self.view.clone());
        }
        if self.view.sign_in_state == SignInState::RecoveryFailed || self.view.tool_blocked == Some(RefusalCode::VersionUnsupported) {
            return None;
        }
        if self.restore.as_ref().is_some_and(|window| window.started.elapsed() >= RESTORE_BUDGET) {
            self.fail_restore();
            return Some(self.view.clone());
        }
        // A deferred check can be the whole budget away; the kept view does not wait for it.
        if self.view.signed_in && self.unsettled.as_ref().is_some_and(|window| window.started.elapsed() >= RESTORE_BUDGET) {
            solidcraft_engine::note!("account: saved sign-in could not be confirmed within its budget; the view shows recovering");
            self.unsettled = None;
            self.runtime.identity_ready.store(false, Ordering::Release);
            self.view = recovering_view(self.view.account_label.clone(), false);
            return Some(self.view.clone());
        }
        if !self.startup_waiting()
            && Instant::now() >= self.next_identity_poll
            && let Some(binding) = self.identity_binding.clone()
        {
            self.start_identity_check(binding, IdentityTrigger::Background, false);
            self.next_identity_poll = Instant::now() + IDENTITY_POLL_INTERVAL;
        }
        None
    }

    /// Whether one more unsettled automatic check leaves the signed-in view standing. The
    /// budgets are the ones a restored sign-in gets before its recovery stops
    /// ([`RESTORE_MAX_FAILURES`] checks that ran, [`RESTORE_BUDGET`] since the first of them); a
    /// deferred check spends time only. There is nothing to keep unless the view is signed in.
    fn keeps_signed_in_view(&self, deferred: bool) -> bool {
        if !self.view.signed_in || self.restore.is_some() {
            return false;
        }
        match &self.unsettled {
            Some(window) => window.failures + u8::from(!deferred) < RESTORE_MAX_FAILURES && window.started.elapsed() < RESTORE_BUDGET,
            None => true,
        }
    }

    fn refuse_sign_in(&mut self) {
        // A duplicate explicit sign-in gesture must not end a verified session or an
        // identity recovery that is still checking the same login.
        if self.identity_binding.is_some() {
            return;
        }
        self.runtime.clear_account_service();
        self.retire_control_renewal();
        self.lifecycle.get_or_insert(LifecycleEvent::SignInRefused);
    }
}

fn recovering_view(account_label: Option<String>, pending: bool) -> AccountView {
    AccountView {
        sign_in_state: if pending { SignInState::PendingVerification } else { SignInState::Recovering },
        account_label,
        ..AccountView::unavailable()
    }
}

fn signed_in_view(account: String, email: Option<String>) -> AccountView {
    AccountView {
        signed_in: true,
        sign_in_visible: false,
        sign_in_state: SignInState::Idle,
        sign_in_prompt: None,
        sign_in_challenge_received: false,
        sign_in_browser_opened: false,
        switch_account_pending: false,
        same_account_returned: false,
        sign_in_error: None,
        sign_out_pending: false,
        sign_out_recovery: false,
        sign_out_error: None,
        account_label: Some(account),
        account_email: email,
        available: None,
        held: 0,
        settling: false,
        credits_at: None,
        credits_stale: false,
        credits_refreshing: false,
        // An authenticated account still needs an online status and a model to say chat is
        // available; the commit-gate account service proves neither by itself. Unknown credits are
        // neutral: no blocked tone until a snapshot names a refusal.
        chat_available: false,
        tool_blocked: None,
        own_model_label: None,
        storage_refused: false,
    }
}

fn current_view(startup: &AccountStartup) -> AccountView {
    let store_unreadable = !startup.secure_store || startup.logout == StartupLogout::Unreadable;
    if startup.identity_setup_error == Some(IdentityError::Storage) || (startup.identity_initialized && store_unreadable) {
        return AccountView { sign_in_state: SignInState::StorageUnavailable, ..AccountView::unavailable() };
    }
    if startup.identity_setup_error.is_some() || store_unreadable {
        return AccountView::unavailable();
    }
    if startup.logout == StartupLogout::ReadableTombstone {
        // A readable marker is recoverable, but the previous identity and authority stay gone.
        return AccountView { sign_out_recovery: true, ..AccountView::unavailable() };
    }
    if let Some(scope) = startup.restored.as_ref() {
        return signed_in_view(scope.account().as_str().to_owned(), None);
    }
    if startup.identity_initialized { AccountView::signed_out() } else { AccountView::unavailable() }
}

/// While a provider attempt or a durable sign-out cleanup is pending, an idle window cannot rely
/// on unrelated input to poll the worker. Ask the host to repaint after a bounded interval so a
/// prompt, expiry, completion or confirmation reaches the screen; return `None` once idle.
pub fn poll_repaint_after(view: &AccountView) -> Option<Duration> {
    if view.credits_refreshing || view.sign_in_state.pending() || view.sign_in_state.recovering() || view.sign_out_pending {
        Some(Duration::from_secs(1))
    } else {
        view.signed_in.then_some(IDENTITY_POLL_INTERVAL)
    }
}

/// The time left for the device code as `m:ss`, clamped to `"0:00"` at or after expiry. The
/// waiting panel paints it in the theme's monospace family while the bounded poll ticks.
#[cfg(test)]
pub(crate) fn countdown(expires_at: Timestamp, now_unix: u64) -> String {
    solidcraft_ui_egui::account::countdown(expires_at, now_unix)
}

/// Take the completed explicit sign-in once, so the host can request window attention.
pub fn take_signed_in_event(app: &mut SolveApp) -> bool {
    app.account.take_signed_in_event()
}

impl AccountPort for DesktopAccountPort {
    fn take_commit_authority(&mut self) -> Option<CommitAuthority> {
        if !self.runtime.identity_ready.load(Ordering::Acquire) {
            return None;
        }
        let authority = self.runtime.take_commit_authority(self.restored.as_ref())?;
        self.authority_handed_off = Some((authority.0.clone(), self.runtime.credentials.authority_generation()));
        Some(authority)
    }

    fn control_admitted(
        &mut self,
        scope: &AuthenticatedHostScope,
        operation: &intcad_entitlement::OperationId,
        grant: &intcad_entitlement::Grant,
    ) {
        // One slot, including a retired worker whose bounded request is still returning.
        if self
            .runtime
            .control_renewal
            .as_ref()
            .is_some_and(|job| !job.cancelled.load(Ordering::SeqCst) || job.worker.as_ref().is_some_and(|worker| !worker.is_finished()))
        {
            return;
        }
        if let Some(source) = &self.runtime.control_renewal_source {
            if grant.renewal_schedule(scope, operation).is_none() {
                return;
            }
            let connection = source.connection.clone();
            let transport = source.transport.clone();
            let clock = source.clock.clone();
            let wait = source.wait.clone();
            self.runtime.control_renewal = ControlRenewalJob::spawn(
                self.runtime.credentials.clone(),
                scope.clone(),
                operation.clone(),
                grant.clone(),
                None,
                self.runtime.identity.clone().map(|identity| (identity, Arc::clone(&self.runtime.identity_ready))),
                move || (transport(), connection, clock()),
                move |interval, cancelled| wait(interval, cancelled),
            )
            .ok();
        } else if let Some(factory) = self.runtime.control_renewal_factory.as_mut() {
            self.runtime.control_renewal = factory(self.runtime.credentials.clone(), scope.clone(), operation.clone(), grant.clone()).ok();
        }
    }

    fn control_finished(&mut self, operation: &intcad_entitlement::OperationId) {
        if self.runtime.control_renewal.as_ref().is_some_and(|job| &job.operation == operation) {
            self.retire_control_renewal();
        }
    }

    fn renewed_control_cutoff(
        &self,
        scope: &AuthenticatedHostScope,
        operation: &intcad_entitlement::OperationId,
        grant: &intcad_entitlement::Grant,
    ) -> Option<MonotonicInstant> {
        let job = self.runtime.control_renewal.as_ref()?;
        let credentials = &self.runtime.credentials;
        if &job.scope != scope || &job.operation != operation || &job.grant != grant || credentials.is_revoked() {
            return None;
        }
        let cutoff = *job.cutoff.lock().ok()?;
        (credentials.authority_generation() == job.generation && !job.cancelled.load(Ordering::SeqCst)).then_some(cutoff).flatten()
    }

    fn renewal_refusal(&self, scope: &AuthenticatedHostScope, operation: &intcad_entitlement::OperationId) -> Option<RefusalCode> {
        self.runtime.credentials.renewal_refusal(scope, operation)
    }

    fn view(&self) -> AccountView {
        let pending = self.restart.as_ref().and_then(|job| {
            let shared = job.shared.try_lock().ok()?;
            match (shared.status.as_ref()?, &shared.scope) {
                (IdentityStatus::Active { account_id, login_generation, .. }, Some(scope)) => {
                    self.active_login.as_ref().is_none_or(|login| login.key.scope != *scope || login.key.login_generation != *login_generation)
                        .then(|| signed_in_view(account_id.clone(), None))
                }
                // The poll that adopts this result will keep the view; show the same now.
                _ if shared.unsettled && self.keeps_signed_in_view(shared.retry_at.is_some()) => None,
                _ => Some(recovering_view(self.view.account_label.clone(), false)),
            }
        });
        match pending {
            Some(view) => self.with_version_notice(view),
            None => self.decorated(self.view.clone()),
        }
    }

    fn refresh_status(&mut self) -> Result<AccountView, Refusal> {
        self.cleanup_confirmed()?;
        if !self.startup_waiting()
            && let Some(binding) = self.identity_binding.clone()
        {
            if !self.view.signed_in {
                self.restore = Some(RestoreWindow { started: Instant::now(), failures: 0, manual: true });
                self.view = recovering_view(self.view.account_label.clone(), false);
            }
            self.start_identity_check(binding, IdentityTrigger::Background, true);
        }
        Ok(self.view())
    }

    fn panel_opened(&mut self) {
        let now = Instant::now();
        let _ = self.poll_credits();
        if self.credit_schedule.on_panel_open(now) {
            self.start_credit_fetch(now);
        }
    }

    fn refresh_credits(&mut self) {
        let now = Instant::now();
        let _ = self.poll_credits();
        if self.credit_schedule.on_refresh(now) {
            self.start_credit_fetch(now);
        }
    }

    fn sign_in(&mut self) -> Result<(), Refusal> {
        self.begin_sign_in(false)
    }

    fn sign_in_with_browser(&mut self, pressed_at: Instant) -> Result<(), Refusal> {
        self.begin_sign_in(false)?;
        // `begin_sign_in` advances the attempt fence before this press installs its intent.
        self.open_when_ready = Some((self.login_attempt, pressed_at));
        Ok(())
    }

    fn retry_sign_in(&mut self, pressed_at: Option<Instant>) -> Result<(), Refusal> {
        // Only the panel's Try again reaches this call, so only it may carry a switch attempt's
        // revoked account context. The intent still follows the trusted press.
        self.begin_sign_in(true)?;
        if let Some(pressed_at) = pressed_at {
            self.open_when_ready = Some((self.login_attempt, pressed_at));
        }
        Ok(())
    }

    fn open_sign_in_browser(&mut self) -> Result<(), Refusal> {
        // Any manual launch attempt spends the attempt's one-time intent, even if it then fails.
        self.open_when_ready = None;
        let status = self.login_status.try_lock().map_err(|_| account_unavailable("the sign-in state is unavailable"))?;
        self.launch_sign_in_page(status.waiting_challenge(self.login_attempt)?)?;
        self.view.sign_in_browser_opened = true;
        Ok(())
    }

    fn cancel_sign_in(&mut self) -> Result<(), Refusal> {
        // A cancel press withdraws permission to open the browser even if promotion refuses it.
        self.open_when_ready = None;
        if !self.secure_store || self.runtime.identity.is_none() {
            return Err(account_unavailable("no secure credential store is available"));
        }
        if self.logout != StartupLogout::Clear || self.view.sign_out_pending || self.view.sign_out_error.is_some() {
            return Err(account_unavailable("sign-out cleanup has not been confirmed"));
        }
        let gate_holder = Arc::clone(&self.persist_gate);
        let gate = match gate_holder.try_lock() {
            Ok(gate) => gate,
            Err(_) => {
                // Promotion owns the gate from its first staged write through the commit marker.
                // Cancelling now is refused, not reported as success and not waited for.
                return Err(account_unavailable("the sign-in is completing; it can no longer be canceled"));
            }
        };
        let status_slot = Arc::clone(&self.login_status);
        let mut status = status_slot.try_lock().map_err(|_| account_unavailable("the sign-in state is unavailable"))?;
        let completed = self.view.signed_in || status.phase == LoginPhase::Done;
        if completed {
            return Err(account_unavailable("the sign-in has completed; sign out instead"));
        }
        self.invalidate_login(Some(&mut status));
        self.view = AccountView::signed_out();
        drop(gate);
        Ok(())
    }

    fn poll(&mut self) -> Option<AccountView> {
        if let Some(view) = self.poll_login() {
            return Some(self.decorated(view));
        }
        if self.cleanup_confirmed().is_err() {
            return self.poll_cleanup().map(|view| self.decorated(view));
        }
        let view = self.poll_cleanup().or_else(|| self.poll_identity());
        let credits_changed = self.poll_credits();
        match view {
            Some(view) => Some(self.decorated(view)),
            None if credits_changed => Some(self.decorated(self.view.clone())),
            None => None,
        }
    }

    fn finish_actions(&mut self) -> Option<AccountView> {
        self.open_due_sign_in_page().then(|| self.view())
    }

    fn sign_out(&mut self) -> Result<(), Refusal> {
        self.revoke(LifecycleEvent::SignedOut)
    }

    fn switch_account(&mut self) -> Result<(), Refusal> {
        self.start_switch_account(None)
    }

    fn switch_account_with_browser(&mut self, pressed_at: Instant) -> Result<(), Refusal> {
        self.start_switch_account(Some(pressed_at))
    }

    fn delete_account_guide(&self) -> DeleteAccountGuide {
        DeleteAccountGuide { help_url: "", steps: &["account.delete_request", "account.delete_request_safety"] }
    }

    fn begin_device_code(&self) -> Result<DeviceCode, Refusal> {
        let status = self.login_status.try_lock().map_err(|_| account_unavailable("the sign-in state is unavailable"))?;
        Ok(status.waiting_challenge(self.login_attempt)?.prompt.clone())
    }

    fn own_model_view(&self) -> Option<OwnModelView> {
        None
    }

    fn take_lifecycle_event(&mut self) -> Option<LifecycleEvent> {
        self.lifecycle.take()
    }

    fn startup_waiting(&self) -> bool {
        self.restart.as_ref().is_some_and(|job| match job.shared.try_lock() {
            Ok(shared) => !shared.done || shared.status.is_some(),
            Err(TryLockError::WouldBlock) => true,
            Err(TryLockError::Poisoned(_)) => false,
        })
    }

    fn shutdown(&mut self) {
        self.runtime.clear_account_service();
        self.shutdown_restart();
        if let Some(mut job) = self.runtime.control_renewal.take() {
            job.cancel();
            if let Some(worker) = job.worker.take() {
                let _ = worker.join();
            }
        }
        self.join_workers();
    }
}

impl DesktopAccountPort {
    /// Launch the current provider-issued page through the same origin and expiry checks whether
    /// a trusted press asked for it or the one-time intent opens it.
    fn launch_sign_in_page(&self, challenge: &LoginChallenge) -> Result<(), Refusal> {
        let config = self.runtime.config.as_ref().ok_or_else(|| account_unavailable("no configured sign-in verification origin"))?;
        if Instant::now() >= challenge.deadline || challenge.prompt.expires_at.0 <= unix_seconds() {
            return Err(Refusal::new(RefusalCode::AuthRequired, "the sign-in code expired"));
        }
        let url = challenge.prompt.verification_uri_complete.as_deref().unwrap_or(&challenge.prompt.verification_uri);
        // Re-check the exact configured origin at the launch boundary, not only when the prompt
        // was published.
        if !trusted_browser_url(url, &config.verification_origin) {
            return Err(Refusal::new(RefusalCode::AuthUnavailable, "the sign-in page is not the configured verification origin"));
        }
        self.browser.open(url, &config.verification_origin)
    }

    /// Consume the attempt's one-time intent and open its verified page. The intent is spent even
    /// if the launch fails, so a later tick or a failed press can never open it a second time.
    fn open_due_sign_in_page(&mut self) -> bool {
        let Some((attempt, pressed_at)) = self.open_when_ready else { return false };
        if attempt != self.login_attempt || self.view.sign_in_state != SignInState::Waiting || self.view.sign_in_browser_opened {
            return false;
        }
        let Ok(status) = self.login_status.try_lock() else { return false };
        let Ok(challenge) = status.waiting_challenge(attempt) else { return false };
        if self.view.sign_in_prompt.as_ref() != Some(&challenge.prompt) {
            return false;
        }
        // Hold the attempt fence across the launch so a terminal worker result cannot replace
        // this challenge between the last check and the browser call.
        self.open_when_ready = None;
        if !auto_open_due(pressed_at, challenge.received_at) {
            return false;
        }
        if self.launch_sign_in_page(challenge).is_ok() {
            self.view.sign_in_browser_opened = true;
            return true;
        }
        false
    }

    /// Revoke the signed-in account and remember the one switch attempt that must follow it.
    /// `at` is `Some` only for a trusted platform activation that may open the browser.
    fn start_switch_account(&mut self, at: Option<Instant>) -> Result<(), Refusal> {
        let account = self.view.account_label.clone().filter(|label| !label.is_empty());
        self.revoke(LifecycleEvent::AccountSwitched)?;
        // The revocation is asynchronous. Keep the revoked Server account id and the press time
        // so the same press starts one sign-in as soon as cleanup confirms, under the same
        // fifteen-second browser-intent rule.
        self.switch_pending = Some(SwitchPending { account, at });
        Ok(())
    }

    /// Start the sign-in behind a **Switch account** press when adopting successful cleanup.
    fn start_switch_sign_in(&mut self) {
        let Some(pending) = self.switch_pending.take() else { return };
        // A fresh switch carries its own revoked id and never adopts a retained retry context.
        match self.start_sign_in(false) {
            Ok(()) => {
                if let Some(at) = pending.at {
                    self.open_when_ready = Some((self.login_attempt, at));
                }
                if let Some(account) = pending.account {
                    self.switch_from = Some((self.login_attempt, account));
                }
            }
            Err(_) => {
                solidcraft_engine::note!("account: the sign-in after an account switch did not start");
            }
        }
    }

    /// Map a start refusal the same way for a fresh press, a trusted press and the panel retry.
    fn begin_sign_in(&mut self, retry: bool) -> Result<(), Refusal> {
        match self.start_sign_in(retry) {
            Ok(()) => Ok(()),
            Err(LoginStartError::Busy(refusal)) => Err(refusal),
            Err(LoginStartError::Refused(refusal)) => {
                self.refuse_sign_in();
                Err(refusal)
            }
        }
    }

    fn start_sign_in(&mut self, retry: bool) -> Result<(), LoginStartError> {
        if self.logout != StartupLogout::Clear {
            return Err(account_unavailable("previous sign-out must be confirmed before signing in").into());
        }
        if self.restart_waiting() {
            return Err(account_unavailable("the previous session is still being checked or settled").into());
        }
        if self.login_pending() {
            return Err(account_unavailable("a sign-in is already in progress").into());
        }
        if self.view().signed_in {
            // Lifecycle rule: a new provider login never replaces an active account implicitly.
            return Err(account_unavailable("sign out or switch account before signing in again").into());
        }
        if !self.secure_store {
            return Err(account_unavailable("no secure credential store is available").into());
        }
        let cleanup = Arc::clone(&self.cleanup);
        let mut cleanup = cleanup.try_lock().map_err(|error| {
            let refusal = account_unavailable("the account cleanup state is unavailable");
            match error {
                TryLockError::WouldBlock => LoginStartError::Busy(refusal),
                TryLockError::Poisoned(_) => LoginStartError::Refused(refusal),
            }
        })?;
        if cleanup.pending.is_some() {
            return Err(account_unavailable("the sign-out cleanup is still running").into());
        }
        if let Some(error) = &cleanup.error {
            return Err(error.clone().into());
        }
        if self.runtime.credentials.is_revoked() {
            return Err(account_unavailable("the account authority is revoked").into());
        }
        let config = self.runtime.config.clone().ok_or_else(|| account_unavailable("no configured product-session verification origin"))?;
        let identity = self.runtime.identity.clone().ok_or_else(|| account_unavailable("no durable identity lifecycle is configured"))?;
        let login = Arc::clone(&self.login_status);
        let mut login = login.try_lock().map_err(|error| {
            let refusal = account_unavailable("the sign-in state is unavailable");
            match error {
                TryLockError::WouldBlock => LoginStartError::Busy(refusal),
                TryLockError::Poisoned(_) => LoginStartError::Refused(refusal),
            }
        })?;
        if self.retired_login_workers() >= MAX_LOGIN_WORKERS {
            return Err(account_unavailable("previous sign-in workers are still finishing").into());
        }

        // A new attempt supersedes an unadopted cleanup confirmation and any restart check.
        // Commit those changes only after both status guards have been acquired.
        cleanup.completed = false;
        self.cancel_restart();
        self.identity_binding = None;
        self.login_attempt = self.login_attempt.wrapping_add(1);
        let attempt = self.login_attempt;
        // A newer attempt ends the old attempt's browser intent and any unstarted switch press.
        // Only the panel's retry may adopt a failed or expired switch attempt's revoked Server
        // account id; every other start clears it.
        let switch_account = if retry {
            self.switch_retry.take()
        } else {
            self.switch_retry = None;
            None
        };
        self.open_when_ready = None;
        self.switch_pending = None;
        self.switch_from = switch_account.clone().map(|account| (attempt, account));
        *login = LoginStatus { attempt, phase: LoginPhase::Starting, ..LoginStatus::default() };
        self.view = AccountView { sign_in_state: SignInState::Starting, ..AccountView::signed_out() };
        drop(login);
        drop(cleanup);

        let task = LoginTask {
            attempt,
            client: config.client,
            connection: config.product,
            verification_origin: config.verification_origin,
            credentials: self.runtime.credentials.clone(),
            identity,
            status: Arc::clone(&self.login_status),
            persist_gate: Arc::clone(&self.persist_gate),
            bootstrap_transport: None,
        };
        match (self.runner)(task) {
            Ok(worker) => {
                self.login_workers.push(worker);
                Ok(())
            }
            Err(error) => {
                // A failed spawn is not a pending login and must not leave the menu in Starting.
                self.invalidate_login(None);
                // A retry that never started did not consume the switch context: the next Try
                // again still has it, and this failed start set no browser intent. Keep a
                // retryable state so that button is actually offered.
                self.view = if let Some(account) = switch_account {
                    self.switch_retry = Some(account);
                    AccountView { sign_in_state: SignInState::Failed, sign_in_error: Some(error.code), ..AccountView::signed_out() }
                } else {
                    AccountView::signed_out()
                };
                Err(error.into())
            }
        }
    }
}

/// Install the desktop account runtime into the app.
///
/// The UI port is always installed so the start page and title bar have one host-owned seam. The
/// durable ledgers are installed when they opened. Commit authority is handed over by the port
/// on the logic tick only after a bounded restart check or sign-in verifies the session.
pub fn install(app: &mut SolveApp, runtime: AccountRuntime, startup: AccountStartup) {
    if startup.logout == StartupLogout::ReadableTombstone {
        solidcraft_engine::note!(
            "account: a readable sign-out marker is present; recovery is offered and no prior identity or authority is restored"
        );
    } else if startup.logout == StartupLogout::Unreadable {
        solidcraft_engine::note!("account: the sign-out state could not be read; account restore and actions stay closed");
    } else if startup.candidate.is_some() {
        solidcraft_engine::note!("account: local restart candidate stays signed out until its bounded online check finishes");
    } else {
        solidcraft_engine::note!("account: no account session restored; CAD stays anonymous and offline");
    }
    app.install_budget(runtime.budget().clone());
    // Start the port while the runtime can still supply the ledger path. Recovery opens its own
    // handle on the worker; the window gets the existing handle for normal Review queries.
    let mut port = DesktopAccountPort::new(runtime, &startup);
    if let Some(ledger) = port.runtime.ledger.take() {
        app.install_review_store(Box::new(PrunedOperationStore::new(ledger, port.runtime.credentials.clone())));
    }
    app.account = State::with_port(Box::new(port));
}

/// Adopt worker results, retire any old authority, then install authority for a proved session.
/// Runs before controlled dispatch, never in the paint pass.
pub fn poll(app: &mut SolveApp) -> bool {
    app.account.process_actions();
    app.drain_account_lifecycle();
    let Some((scope, service, clock)) = app.account.take_commit_authority() else { return false };
    app.install_commit_authority(scope, service, clock);
    solidcraft_engine::note!("account: authenticated commit authority installed for the verified session");
    true
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_account_clock_reads_the_suspend_inclusive_boot_epoch() {
        let uptime = std::fs::read_to_string("/proc/uptime").unwrap();
        let boot_seconds: f64 = uptime.split_whitespace().next().unwrap().parse().unwrap();
        let first = SystemMonotonicClock::new().now();
        let second = SystemMonotonicClock::new().now();
        assert!(first.as_duration().as_secs_f64() >= boot_seconds, "{first:?} must use the OS boot epoch ({boot_seconds}s)");
        assert!(second >= first, "independent runtime clocks must share a monotonic epoch");
    }

    #[test]
    fn unavailable_system_clock_leaves_no_live_deadline() {
        use intcad_entitlement::ConservativeDeadline;

        #[cfg(target_os = "linux")]
        let clock = SystemMonotonicClock { failed: AtomicBool::new(true) };
        #[cfg(not(target_os = "linux"))]
        let clock = SystemMonotonicClock { clock: solidcraft_suspend_clock::SuspendClock::new(|| None) };

        let now = clock.now();
        assert_eq!(now.as_duration(), Duration::MAX);
        assert!(ConservativeDeadline::new(MonotonicInstant::from_millis(0), Duration::MAX).remaining(now).is_none());
        assert!(ConservativeDeadline::new(now, Duration::from_secs(30)).remaining(now).is_none());
    }

    use std::collections::{BTreeMap, VecDeque};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc::{Receiver, channel};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};
    use solidcraft_account_native::{
        CredentialHandoff, CredentialSession, DeviceCodePrompt, DeviceCodeTransport, MemorySession, NoPersistentStore, ProductExchangeError,
        ProductLogin, ProductSession, ProductSessionExchange, ProviderSession, Secret, Transport, TransportFailure, WireCredentials, WireRequest,
        WireResponse,
    };
    use intcad_entitlement::{
        AccountId, AccountService, Admission, Availability, BillingResult, Capability, CredentialError, CredentialErrorCode, CredentialStore,
        EntryCategory, Grant, HostSessionBinding, InstallationId, OperationId, OperationStatus, Refusal, RefusalCode,
    };
    use solidcraft_ui_egui::account::{AccountPort, Action};
    use solidcraft_ui_egui::control;

    use super::legacy_device_tests::*;
    use super::*;

    pub(super) struct IdentityScratch(std::path::PathBuf);

    impl IdentityScratch {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!("intcad-identity-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            std::fs::create_dir(&root).unwrap();
            Self(root)
        }
    }

    impl Drop for IdentityScratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct FixtureRefresh;

    impl solidcraft_account_native::IdentityTransport for FixtureRefresh {
        fn refresh(
            &self,
            _: &str,
            _: &Secret,
        ) -> Result<solidcraft_account_native::RefreshResponse, solidcraft_account_native::RefreshTransportError> {
            panic!("unexpected refresh in a status-only fixture")
        }
    }

    struct GatedRefresh {
        entered: std::sync::mpsc::Sender<()>,
        release: Mutex<Receiver<()>>,
    }

    impl solidcraft_account_native::IdentityTransport for GatedRefresh {
        fn refresh(
            &self,
            client: &str,
            token: &Secret,
        ) -> Result<solidcraft_account_native::RefreshResponse, solidcraft_account_native::RefreshTransportError> {
            assert_eq!(client, "client_test");
            assert_eq!(token.expose_secret(), "fixture_refresh");
            self.entered.send(()).unwrap();
            self.release.lock().unwrap().recv_timeout(Duration::from_secs(5)).unwrap();
            Ok(solidcraft_account_native::RefreshResponse {
                access_token: Secret::new("rotated_bearer"),
                refresh_token: Secret::new("rotated_refresh"),
                provider_account_id: "provider_account".to_owned(),
                expires_in: Some(Duration::from_secs(600)),
                email: None,
            })
        }
    }

    fn identity_fixture(config: &DesktopAccountConfig, store: &TestStore, root: &Path, product: ScriptedProduct) -> IdentityLifecycle {
        identity_fixture_with(config, store, root, product, Box::new(FixtureRefresh))
    }

    fn fixture_domain(config: &DesktopAccountConfig) -> IdentityDomain {
        IdentityDomain::new("desktop", config.client.client_id(), config.product.base_url()).unwrap()
    }

    fn identity_refresh_key(config: &DesktopAccountConfig) -> String {
        format!("identity/{}/session/1/refresh", fixture_domain(config).storage_key())
    }

    fn identity_fixture_with(
        config: &DesktopAccountConfig,
        store: &TestStore,
        root: &Path,
        product: ScriptedProduct,
        transport: Box<dyn solidcraft_account_native::IdentityTransport>,
    ) -> IdentityLifecycle {
        identity_fixture_with_clock(config, store, root, product, transport, Box::new(SystemIdentityClock::new()))
    }

    fn identity_fixture_with_clock(
        config: &DesktopAccountConfig,
        store: &TestStore,
        root: &Path,
        product: ScriptedProduct,
        transport: Box<dyn solidcraft_account_native::IdentityTransport>,
        clock: Box<dyn solidcraft_account_native::IdentityClock>,
    ) -> IdentityLifecycle {
        let domain = fixture_domain(config);
        let mut lifecycle = IdentityLifecycle::new_with_transport(
            domain,
            Box::new(store.clone()),
            config.product.clone(),
            transport,
            Box::new(StatusSessionVerifier::new(product, config.product.clone())),
            clock,
            root.to_owned(),
        )
        .unwrap();
        lifecycle.set_refresh_preserves_binding(true);
        lifecycle
    }

    fn seed_identity(identity: &IdentityLifecycle, scope: &AuthenticatedHostScope, bearer: Secret) {
        seed_identity_with_email(identity, scope, bearer, None);
    }

    fn seed_identity_with_email(identity: &IdentityLifecycle, scope: &AuthenticatedHostScope, bearer: Secret, email: Option<&str>) {
        let now = unix_seconds();
        identity
            .adopt_verified_login(
                "provider_account",
                scope.account().as_str(),
                bearer,
                Secret::new("fixture_refresh"),
                now,
                now + 600,
                scope.session_binding().as_str(),
                email,
            )
            .unwrap();
    }

    fn fixture_runtime(session: CredentialSession, config: DesktopAccountConfig, store: &TestStore, product: ScriptedProduct) -> AccountRuntime {
        let scratch = IdentityScratch::new();
        let identity = identity_fixture(&config, store, &scratch.0, product);
        let mut runtime = AccountRuntime::new(session, None, Some(config));
        runtime.identity_root = Some(scratch.0.clone());
        runtime.identity = Some(identity);
        runtime._identity_scratch = Some(scratch);
        runtime
    }

    fn store_error() -> CredentialError {
        CredentialError { code: CredentialErrorCode::Unavailable, message: "inert test store failure".into() }
    }

    #[derive(Clone)]
    struct TestStore {
        entries: Arc<Mutex<BTreeMap<String, String>>>,
        fail_delete: Arc<AtomicBool>,
        fail_product_delete: Arc<AtomicBool>,
        fail_get: Arc<AtomicBool>,
        /// A store at capacity: once it holds this many entries a key it does not hold is
        /// refused, while a key it holds is still rewritten.
        max_entries: Arc<Mutex<Option<usize>>>,
        /// A store at capacity by size: a write that would take the stored values past this
        /// many bytes in total is refused, whether or not its entry exists.
        max_bytes: Arc<Mutex<Option<usize>>>,
        fail_logout_metadata_read: Arc<AtomicBool>,
        block_delete: Arc<Mutex<VecDeque<Receiver<()>>>>,
        block_get: Arc<Mutex<Option<Receiver<()>>>>,
        block_set: Arc<Mutex<Option<(String, Receiver<()>)>>>,
        fail_set: Arc<Mutex<Option<String>>>,
        fail_value: Arc<Mutex<Option<(String, String)>>>,
        persistent: Arc<AtomicBool>,
        get_calls: Arc<AtomicUsize>,
        forbidden_get_thread: Arc<Mutex<Option<std::thread::ThreadId>>>,
        forbidden_gets: Arc<AtomicUsize>,
        set_calls: Arc<AtomicUsize>,
        delete_calls: Arc<AtomicUsize>,
        delete_waiting: Arc<AtomicUsize>,
        get_waiting: Arc<AtomicUsize>,
        set_waiting: Arc<AtomicUsize>,
    }

    impl Default for TestStore {
        fn default() -> Self {
            Self {
                entries: Arc::new(Mutex::new(BTreeMap::new())),
                fail_delete: Arc::new(AtomicBool::new(false)),
                fail_product_delete: Arc::new(AtomicBool::new(false)),
                fail_get: Arc::new(AtomicBool::new(false)),
                max_entries: Arc::default(),
                max_bytes: Arc::default(),
                fail_logout_metadata_read: Arc::new(AtomicBool::new(false)),
                block_delete: Arc::new(Mutex::new(VecDeque::new())),
                block_get: Arc::new(Mutex::new(None)),
                block_set: Arc::new(Mutex::new(None)),
                fail_set: Arc::new(Mutex::new(None)),
                fail_value: Arc::new(Mutex::new(None)),
                persistent: Arc::new(AtomicBool::new(true)),
                get_calls: Arc::new(AtomicUsize::new(0)),
                forbidden_get_thread: Arc::default(),
                forbidden_gets: Arc::default(),
                set_calls: Arc::new(AtomicUsize::new(0)),
                delete_calls: Arc::new(AtomicUsize::new(0)),
                delete_waiting: Arc::new(AtomicUsize::new(0)),
                get_waiting: Arc::new(AtomicUsize::new(0)),
                set_waiting: Arc::new(AtomicUsize::new(0)),
            }
        }
    }

    impl TestStore {
        /// Make the next delete wait until the test releases it, so overlapping workers are
        /// observable.
        fn block_next_delete(&self, gate: Receiver<()>) {
            self.block_delete.lock().unwrap().push_back(gate);
        }

        /// Make the next read wait while this store's session lock is held.
        fn block_next_get(&self, gate: Receiver<()>) {
            *self.block_get.lock().unwrap() = Some(gate);
        }

        /// Make the next write of `key` wait until the test releases it.
        fn block_next_set(&self, key: &str, gate: Receiver<()>) {
            *self.block_set.lock().unwrap() = Some((key.to_owned(), gate));
        }

        /// Fail writes of `key` while set; clear with `None` to allow a retry.
        fn set_fail_key(&self, key: Option<&str>) {
            *self.fail_set.lock().unwrap() = key.map(str::to_owned);
        }

        fn fail_next_value(&self, key: &str, value: &str) {
            *self.fail_value.lock().unwrap() = Some((key.to_owned(), value.to_owned()));
        }

        /// Model a failed secure-store probe without changing what is readable.
        fn set_persistent(&self, persistent: bool) {
            self.persistent.store(persistent, Ordering::SeqCst);
        }

        fn mutation_count(&self) -> usize {
            self.set_calls.load(Ordering::SeqCst) + self.delete_calls.load(Ordering::SeqCst)
        }

        fn wait_until_set_blocked(&self) {
            let deadline = Instant::now() + Duration::from_secs(5);
            while self.set_waiting.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(self.set_waiting.load(Ordering::SeqCst) > 0, "the staged/commit write was never reached");
        }
    }

    impl CredentialStore for TestStore {
        fn get(&self, key: &str) -> Result<Option<String>, CredentialError> {
            if *self.forbidden_get_thread.lock().unwrap() == Some(std::thread::current().id()) {
                self.forbidden_gets.fetch_add(1, Ordering::SeqCst);
            }
            self.get_calls.fetch_add(1, Ordering::SeqCst);
            let gate = self.block_get.lock().unwrap().take();
            if let Some(gate) = gate {
                self.get_waiting.fetch_add(1, Ordering::SeqCst);
                let _ = gate.recv();
            }
            if self.fail_get.load(Ordering::SeqCst) || (key == "auth/session_binding" && self.fail_logout_metadata_read.load(Ordering::SeqCst)) {
                return Err(store_error());
            }
            Ok(self.entries.lock().unwrap().get(key).cloned())
        }

        fn set(&mut self, key: &str, secret: &str) -> Result<(), CredentialError> {
            self.set_calls.fetch_add(1, Ordering::SeqCst);
            let mut fail_value = self.fail_value.lock().unwrap();
            if fail_value.as_ref().is_some_and(|(k, value)| k == key && value == secret) {
                *fail_value = None;
                return Err(store_error());
            }
            drop(fail_value);
            if self.fail_set.lock().unwrap().as_deref() == Some(key) {
                return Err(store_error());
            }
            let gate = {
                let mut blocked = self.block_set.lock().unwrap();
                match blocked.as_ref() {
                    Some((expected, _)) if expected == key => blocked.take().map(|(_, gate)| gate),
                    _ => None,
                }
            };
            if let Some(gate) = gate {
                self.set_waiting.fetch_add(1, Ordering::SeqCst);
                let _ = gate.recv();
                self.set_waiting.fetch_sub(1, Ordering::SeqCst);
            }
            let mut entries = self.entries.lock().unwrap();
            if !entries.contains_key(key) && self.max_entries.lock().unwrap().is_some_and(|max| entries.len() >= max) {
                return Err(store_error());
            }
            let held: usize = entries.values().map(String::len).sum();
            let after = held - entries.get(key).map_or(0, String::len) + secret.len();
            if self.max_bytes.lock().unwrap().is_some_and(|max| after > max) {
                return Err(store_error());
            }
            entries.insert(key.to_owned(), secret.to_owned());
            Ok(())
        }

        fn delete(&mut self, key: &str) -> Result<(), CredentialError> {
            self.delete_calls.fetch_add(1, Ordering::SeqCst);
            let gate = self.block_delete.lock().unwrap().pop_front();
            if let Some(gate) = gate {
                self.delete_waiting.fetch_add(1, Ordering::SeqCst);
                let _ = gate.recv();
            }
            if self.fail_delete.load(Ordering::SeqCst) || (key == "auth/product_session" && self.fail_product_delete.load(Ordering::SeqCst)) {
                return Err(store_error());
            }
            self.entries.lock().unwrap().remove(key);
            Ok(())
        }

        fn persistent(&self) -> bool {
            self.persistent.load(Ordering::SeqCst)
        }
    }

    struct TestExchange;

    impl ProductSessionExchange for TestExchange {
        fn exchange(&self, _provider: &ProviderSession) -> Result<ProductSession, ProductExchangeError> {
            Ok(ProductSession::from_trusted_exchange("acct_desktop_0001", Secret::new("product_session_test_0000000000"), None))
        }
    }

    fn activate_session(store: &TestStore) -> CredentialSession {
        let mut session = CredentialSession::new(Box::new(store.clone()));
        session.complete_provider_login("provider_account", "provider_token").unwrap();
        session.activate_product_session(&TestExchange).unwrap();
        CredentialHandoff::installation_credential(&mut session, "installation_desktop", Secret::new("installation_credential")).unwrap();
        session
    }

    fn wait_for_cleanup(port: &DesktopAccountPort) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if port.cleanup.lock().unwrap().pending.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(port.cleanup.lock().unwrap().pending.is_none(), "cleanup worker did not finish");
    }

    fn wait_for_counter(counter: &AtomicUsize, target: usize) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if counter.load(Ordering::SeqCst) >= target {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(counter.load(Ordering::SeqCst) >= target, "expected {target} waiting operation(s)");
    }

    fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if condition() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(condition(), "timed out waiting for {what}");
    }

    fn wait_for_restart(port: &DesktopAccountPort) {
        wait_until("the bounded restart check", || !port.restart_waiting());
    }

    // Shutdown deliberately detaches retired checks. Tests that inspect the late
    // transport result must instead release the gate and observe actual completion.
    fn wait_for_restart_workers(port: &mut DesktopAccountPort) {
        wait_until("restart workers to drain", || {
            port.reap_workers();
            port.restart_workers.is_empty()
        });
    }

    fn account_config() -> SignInConfig {
        SignInConfig::new("client_test", "https://auth.example", "https://api.example", "1.0.0").unwrap()
    }

    fn device_body() -> serde_json::Value {
        json!({
            "device_code": "device_code_SECRET_000000000000000000000000",
            "user_code": "BCDF-GHJK",
            "verification_uri": "https://auth.example/device",
            "verification_uri_complete": "https://auth.example/device?user_code=BCDF-GHJK",
            "expires_in": 300,
            "interval": 5
        })
    }

    fn device_body_until(expires_in: u64) -> serde_json::Value {
        let mut body = device_body();
        body["expires_in"] = json!(expires_in);
        body
    }

    fn token_body() -> serde_json::Value {
        json!({
            "user": {"object": "user", "id": "user_01E4ZCR3C56J083X43JQXF3JK5", "email_verified": true},
            "organization_id": "org_01H945H0YD4F97JN9MATX7BYAG",
            "access_token": "access_token_SECRET_000000000000000000000000",
            "refresh_token": "refresh_token_test",
            "expires_in": 600,
            "authentication_method": "Password"
        })
    }

    fn token_body_with_email(email: &str) -> serde_json::Value {
        let mut body = token_body();
        body["user"]["email"] = json!(email);
        body
    }

    fn status_body_for(account: &str) -> serde_json::Value {
        json!({
            "account": {"id": account, "email_verified": true, "status": "active"},
            "client": {"version": "1.0.0", "supported": true},
            "protocol": {"version": "intcad-auth/1.0", "supported": true},
            "eligible": true,
            "reasons": [],
            "capabilities": {"chat": true},
            "balance": 10,
            "held": 0,
            "available": 10
        })
    }

    fn status_body() -> serde_json::Value {
        status_body_for("acct_product_0001")
    }

    #[derive(Default)]
    struct DeviceScript {
        responses: VecDeque<Result<(u16, Vec<u8>), CredentialError>>,
        requests: Vec<String>,
        token_gate: Option<Receiver<()>>,
        cancel_on_authorized: Option<SignInCancellation>,
    }

    #[derive(Clone, Default)]
    struct ScriptedDevice {
        state: Arc<Mutex<DeviceScript>>,
        authorized_waiting: Arc<AtomicUsize>,
    }

    impl ScriptedDevice {
        fn scripted(responses: Vec<(u16, serde_json::Value)>) -> Self {
            let device = Self::default();
            {
                let mut state = device.state.lock().unwrap();
                for (status, body) in responses {
                    state.responses.push_back(Ok((status, body.to_string().into_bytes())));
                }
            }
            device
        }

        fn hold_token_success(&self, gate: Receiver<()>) {
            self.state.lock().unwrap().token_gate = Some(gate);
        }

        fn cancel_on_authorized(&self, cancel: SignInCancellation) {
            self.state.lock().unwrap().cancel_on_authorized = Some(cancel);
        }

        fn requests(&self) -> Vec<String> {
            self.state.lock().unwrap().requests.clone()
        }
    }

    impl DeviceCodeTransport for ScriptedDevice {
        fn post(&self, url: &str, _content_type: &str, _body: &[u8]) -> Result<(u16, Vec<u8>), CredentialError> {
            let mut state = self.state.lock().unwrap();
            state.requests.push(url.to_owned());
            let response = state.responses.pop_front().unwrap_or_else(|| {
                Err(CredentialError { code: CredentialErrorCode::Unavailable, message: "inert scripted device transport".into() })
            });
            let authorized = match &response {
                Ok((status, body)) => {
                    *status == 200 && serde_json::from_slice::<serde_json::Value>(body).is_ok_and(|value| value.get("access_token").is_some())
                }
                Err(_) => false,
            };
            let gate = if authorized {
                if let Some(cancel) = state.cancel_on_authorized.clone() {
                    cancel.cancel();
                }
                state.token_gate.take()
            } else {
                None
            };
            drop(state);
            if let Some(gate) = gate {
                self.authorized_waiting.fetch_add(1, Ordering::SeqCst);
                let _ = gate.recv();
            }
            response
        }
    }

    fn installation_body() -> serde_json::Value {
        json!({
            "installation_id": "inst_product_0001",
            "installation_credential": "installation_credential_product_0000000000000000",
            "created_at": "2026-01-01T00:00:00.000Z"
        })
    }

    #[derive(Default)]
    struct ProductScript {
        responses: VecDeque<Result<WireResponse, TransportFailure>>,
        requests: Vec<WireRequest>,
    }

    #[derive(Clone, Default)]
    struct ScriptedProduct {
        state: Arc<Mutex<ProductScript>>,
        on_send: Option<Arc<dyn Fn() + Send + Sync>>,
    }

    impl ScriptedProduct {
        fn scripted(responses: Vec<Result<WireResponse, TransportFailure>>) -> Self {
            let product = Self::default();
            product.state.lock().unwrap().responses = responses.into();
            product
        }

        fn ok() -> Self {
            Self::scripted(vec![
                Ok(WireResponse::new(200, status_body().to_string().into_bytes())),
                Ok(WireResponse::new(201, installation_body().to_string().into_bytes())),
            ])
        }

        /// Run one inert fixture action while the request is in flight, so a test can retire the
        /// session before the response is applied.
        fn on_send(&mut self, action: impl Fn() + Send + Sync + 'static) {
            self.on_send = Some(Arc::new(action));
        }

        fn requests(&self) -> Vec<WireRequest> {
            self.state.lock().unwrap().requests.clone()
        }
    }

    impl Transport for ScriptedProduct {
        fn send(&self, request: &WireRequest) -> Result<WireResponse, TransportFailure> {
            if let Some(action) = self.on_send.as_ref() {
                action();
            }
            let mut state = self.state.lock().unwrap();
            state.requests.push(request.clone());
            state.responses.pop_front().unwrap_or(Err(TransportFailure::Network))
        }
    }

    #[derive(Default)]
    struct VirtualTiming {
        millis: Mutex<u64>,
        waits: Mutex<Vec<Duration>>,
    }

    impl VirtualTiming {
        fn waits(&self) -> Vec<Duration> {
            self.waits.lock().unwrap().clone()
        }
    }

    impl SignInTiming for VirtualTiming {
        fn now(&self) -> Duration {
            Duration::from_millis(*self.millis.lock().unwrap())
        }

        fn wait(&self, interval: Duration, cancel: &SignInCancellation) -> bool {
            self.waits.lock().unwrap().push(interval);
            let mut millis = self.millis.lock().unwrap();
            *millis = millis.saturating_add(u64::try_from(interval.as_millis()).unwrap_or(0));
            !cancel.is_cancelled()
        }
    }

    #[derive(Clone, Default)]
    struct RecordingOpener {
        urls: Arc<Mutex<Vec<String>>>,
    }

    impl RecordingOpener {
        fn opener(&self) -> BrowserOpener {
            let urls = Arc::clone(&self.urls);
            Arc::new(move |url: &str| {
                if let Ok(mut urls) = urls.lock() {
                    urls.push(url.to_owned());
                }
                Ok(())
            })
        }

        fn urls(&self) -> Vec<String> {
            self.urls.lock().unwrap().clone()
        }
    }

    fn harness_runtime(
        session: CredentialSession,
        device: ScriptedDevice,
        product: ScriptedProduct,
        timing: Arc<VirtualTiming>,
        opener: &RecordingOpener,
    ) -> AccountRuntime {
        let device_factory: DeviceTransportFactory = {
            let device = device.clone();
            Arc::new(move || Box::new(Arc::new(device.clone())))
        };
        let product_factory: ProductTransportFactory = {
            let product = product.clone();
            Arc::new(move || Box::new(Arc::new(product.clone())))
        };
        let config = account_config();
        let desktop = DesktopAccountConfig {
            client: config.client.clone(),
            product: config.product.clone(),
            verification_origin: config.authkit.origin.clone(),
        };
        fixture_runtime(session, desktop, &TestStore::default(), product).with_sign_in_harness(
            config,
            device_factory,
            product_factory,
            timing,
            opener.opener(),
        )
    }

    /// A restart runtime with a configured scripted product service and an inert opener. Startup
    /// consumes exactly the scripted `/v1/status` response.
    fn restart_runtime(session: CredentialSession, product: ScriptedProduct, opener: &RecordingOpener) -> AccountRuntime {
        let runtime = harness_runtime(session, ScriptedDevice::default(), product, Arc::new(VirtualTiming::default()), opener);
        if let Some((scope, bearer)) = runtime.authenticated_scope().zip(WireCredentials::product_session(&runtime.credentials)) {
            seed_identity(runtime.identity.as_ref().unwrap(), &scope, bearer);
        }
        runtime
    }

    fn verified_restart_runtime(session: CredentialSession) -> AccountRuntime {
        let opener = RecordingOpener::default();
        restart_runtime(
            session,
            ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, status_body_for("acct_desktop_0001").to_string().into_bytes()))]),
            &opener,
        )
    }

    /// A verified restart runtime whose stored identity carries a display email.
    fn verified_restart_runtime_with_email(session: CredentialSession, email: &str) -> AccountRuntime {
        let opener = RecordingOpener::default();
        let runtime = harness_runtime(
            session,
            ScriptedDevice::default(),
            ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, status_body_for("acct_desktop_0001").to_string().into_bytes()))]),
            Arc::new(VirtualTiming::default()),
            &opener,
        );
        if let Some((scope, bearer)) = runtime.authenticated_scope().zip(WireCredentials::product_session(&runtime.credentials)) {
            seed_identity_with_email(runtime.identity.as_ref().unwrap(), &scope, bearer, Some(email));
        }
        runtime
    }

    fn run_drive(
        device: ScriptedDevice,
        product: ScriptedProduct,
        timing: Arc<VirtualTiming>,
        cancel: SignInCancellation,
    ) -> (Result<ProductLogin, Refusal>, CredentialSession, Vec<String>, Vec<DeviceCodePrompt>) {
        let config = account_config();
        let session = CredentialSession::new(Box::new(MemorySession::default()));
        let mut flow = DeviceCodeFlow::new(config.client.clone(), device.clone(), session.clone(), DeviceCodeMode::Explicit);
        let mut prompts = Vec::new();
        let mut publish = |prompt: &DeviceCodePrompt| prompts.push(prompt.clone());
        let result = drive_device_sign_in(&mut flow, &config.authkit, &config.product, product.clone(), &*timing, &cancel, &mut publish);
        (result, session, device.requests(), prompts)
    }

    fn active_session() -> CredentialSession {
        activate_session(&TestStore::default())
    }

    fn installed_session() -> CredentialSession {
        CredentialSession::new(Box::new(TestStore::default()))
    }

    #[test]
    fn desktop_deletion_guide_has_localized_steps_without_a_url() {
        let runtime = AccountRuntime::with_store(NoPersistentStore);
        let startup = runtime.startup();
        let port = DesktopAccountPort::new(runtime, &startup);
        let guide = port.delete_account_guide();
        assert!(guide.help_url.is_empty());
        assert_eq!(guide.steps, &["account.delete_request", "account.delete_request_safety"]);
    }

    #[test]
    fn startup_without_secure_store_does_not_restore_session() {
        let runtime = AccountRuntime::with_store(NoPersistentStore);
        let startup = runtime.startup();
        assert!(!startup.secure_store);
        assert!(startup.candidate.is_none());
        assert!(startup.restored.is_none());
    }

    #[test]
    fn desktop_identity_requires_explicit_login_for_access_only_credentials() {
        let runtime = harness_runtime(
            active_session(),
            ScriptedDevice::default(),
            ScriptedProduct::default(),
            Arc::new(VirtualTiming::default()),
            &RecordingOpener::default(),
        );
        let startup = runtime.startup();
        assert!(startup.candidate.is_none(), "a bearer and installation alone cannot be resumed");
        assert!(DesktopAccountPort::new(runtime, &startup).view().sign_in_visible);
    }

    #[test]
    fn desktop_identity_legacy_binding_cannot_resume_even_with_refresh_material() {
        let store = TestStore::default();
        let session = activate_session(&store);
        let product = ScriptedProduct::default();
        let runtime = restart_runtime(session, product.clone(), &RecordingOpener::default());
        store.entries.lock().unwrap().remove("auth/session_binding");
        let startup = runtime.startup();
        assert!(startup.candidate.is_none());
        let mut port = DesktopAccountPort::new(runtime, &startup);
        assert!(port.view().sign_in_visible);
        assert!(port.take_commit_authority().is_none());
        assert!(product.requests().is_empty());
    }

    #[test]
    fn desktop_identity_restart_binding_survives_bearer_rotation() {
        let runtime = verified_restart_runtime(active_session());
        let binding = runtime.restart_binding(true).unwrap();
        runtime.credentials.update_product_session(&binding.scope, &Secret::new("rotated_bearer")).unwrap();
        assert_eq!(restart_binding_unchanged(&runtime.credentials, &binding), Some(binding.scope));
    }

    #[test]
    fn active_status_carries_the_stored_email() {
        let store = TestStore::default();
        let session = activate_session(&store);
        let scope = session.authenticated_scope().unwrap();
        let scratch = IdentityScratch::new();
        let identity = identity_fixture(&test_config(), &store, &scratch.0, ScriptedProduct::default());
        seed_identity_with_email(&identity, &scope, Secret::new("fixture_bearer"), Some("name@example.com"));
        let status = identity.status();
        assert!(
            matches!(&status, IdentityStatus::Active { email: Some(email), .. } if email == "name@example.com"),
            "{status:?}"
        );
    }

    #[test]
    fn signed_in_view_carries_the_email() {
        let view = signed_in_view("acct_desktop_0001".into(), Some("name@example.com".into()));
        assert!(view.signed_in);
        assert_eq!(view.account_label.as_deref(), Some("acct_desktop_0001"), "the label stays the Server account ID");
        assert_eq!(view.account_email, Some("name@example.com".to_owned()));
        assert_eq!(view.credits_at, None);
        assert!(!view.credits_stale);
        assert!(!view.credits_refreshing);
        assert_eq!(view.tool_blocked, None, "unknown credits are neutral");
        assert!(!view.chat_available);
        assert_eq!(signed_in_view("acct_desktop_0001".into(), None).account_email, None);
    }

    #[test]
    fn the_account_view_debug_never_prints_the_email() {
        let debug = format!("{:?}", signed_in_view("acct_desktop_0001".into(), Some("name@example.com".into())));
        assert!(!debug.contains("name@example.com"), "the email must never appear in Debug output");
        assert!(debug.contains("account_email: Some(\"<redacted>\")"), "{debug}");
    }

    #[test]
    fn poll_identity_publishes_the_email() {
        let runtime = verified_restart_runtime_with_email(active_session(), "name@example.com");
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_for_restart(&port);
        assert!(port.view().account_email.is_none(), "the email waits for adoption of its login");
        let view = port.poll().expect("the verified restart is adopted once");
        assert!(view.signed_in);
        assert_eq!(view.account_email, Some("name@example.com".to_owned()));
        assert_eq!(port.view().account_email, Some("name@example.com".to_owned()), "the cached view keeps the email");
        port.shutdown();
    }

    #[test]
    fn sign_out_clears_the_email() {
        let runtime = verified_restart_runtime_with_email(active_session(), "name@example.com");
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_for_restart(&port);
        assert!(port.poll().expect("the verified restart is adopted once").signed_in);
        assert_eq!(port.view().account_email, Some("name@example.com".to_owned()));

        port.sign_out().unwrap();
        assert_eq!(port.view().account_email, None, "a sign-out clears the display email at once");
        wait_for_cleanup(&port);
        assert_eq!(port.view().account_email, None);
        port.shutdown();
    }

    #[test]
    fn desktop_identity_refresh_status_runs_one_bounded_read_and_keeps_label_while_recovering() {
        let product = ScriptedProduct::scripted(vec![
            Ok(WireResponse::new(200, status_body_for("acct_desktop_0001").to_string().into_bytes())),
            Err(TransportFailure::Timeout),
        ]);
        let runtime = restart_runtime(active_session(), product.clone(), &RecordingOpener::default());
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_for_restart(&port);
        assert!(port.poll().unwrap().signed_in);
        // The verified restart starts the activation credit fetch (the second scripted reply).
        // Wait for its request so the explicit status read below is deterministically the third.
        wait_until("the activation credit fetch", || {
            let _ = port.poll();
            status_reads(&product) >= 2
        });
        let (_, service, _) = port.take_commit_authority().unwrap();
        let scope = port.runtime.authenticated_scope().unwrap();
        port.refresh_status().unwrap();
        wait_for_restart(&port);
        let view = port.poll().unwrap();
        assert_eq!(view.sign_in_state, SignInState::Recovering);
        assert_eq!(view.account_label.as_deref(), Some("acct_desktop_0001"));
        assert!(!view.sign_in_visible);
        let mut service = service;
        assert_eq!(service.authorize(&scope, Capability::Control).unwrap_err().code, RefusalCode::AuthUnavailable);
        let requests = product.requests();
        assert_eq!(requests.len(), 3, "one Resume, one activation credit read, and one explicit status read");
        assert_eq!(requests[1].url(), "https://api.example/v1/status");
        assert!(poll_repaint_after(&view).is_some());
        port.shutdown();
    }

    #[test]
    fn desktop_identity_sign_out_discards_a_late_refresh_and_clears_both_domains() {
        let store = TestStore::default();
        let session = activate_session(&store);
        let scope = session.authenticated_scope().unwrap();
        let product = ScriptedProduct::default();
        let (entered, refresh_entered) = channel();
        let (release_refresh, release) = channel();
        let mut runtime = restart_runtime(session, product.clone(), &RecordingOpener::default());
        let identity = identity_fixture_with(
            runtime.config.as_ref().unwrap(),
            &store,
            runtime.identity_root.as_ref().unwrap(),
            product.clone(),
            Box::new(GatedRefresh { entered, release: Mutex::new(release) }),
        );
        let now = unix_seconds();
        identity
            .adopt_verified_login(
                "provider_account",
                scope.account().as_str(),
                Secret::new("old_bearer"),
                Secret::new("fixture_refresh"),
                now - 600,
                now - 1,
                scope.session_binding().as_str(),
                None,
            )
            .unwrap();
        runtime.identity = Some(identity);
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        refresh_entered.recv_timeout(Duration::from_secs(5)).unwrap();
        port.sign_out().unwrap();
        wait_for_cleanup(&port);
        assert!(port.poll().unwrap().sign_in_visible);
        let writes = store.mutation_count();
        release_refresh.send(()).unwrap();
        port.join_workers();
        assert_eq!(store.mutation_count(), writes, "a late refresh must not write either credential domain");
        assert!(store.entries.lock().unwrap().keys().all(|key| key == "login/commit"), "only the revoked commit marker may remain");
        assert!(product.requests().is_empty(), "a retired refresh does not start product verification");
    }

    #[test]
    fn desktop_identity_revocation_barrier_failure_keeps_both_credential_domains() {
        let store = TestStore::default();
        let session = activate_session(&store);
        let scope = session.authenticated_scope().unwrap();
        let runtime = fixture_runtime(session, test_config(), &store, ScriptedProduct::default());
        let identity = runtime.identity.as_ref().unwrap();
        seed_identity(identity, &scope, Secret::new("old_bearer"));
        let journal = runtime.identity_root.as_ref().unwrap().join("identity");
        // Construct the port without a competing startup read, then block publication.
        let mut startup = runtime.startup();
        startup.restart = None;
        std::fs::rename(&journal, journal.with_extension("saved")).unwrap();
        std::fs::write(journal, []).unwrap();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        port.sign_out().unwrap();
        wait_for_cleanup(&port);
        assert_eq!(port.poll().unwrap().sign_out_error, Some(RefusalCode::AuthUnavailable));
        assert!(port.runtime.credentials.is_revoked());
        assert_eq!(store.get(&identity_refresh_key(&test_config())).unwrap().as_deref(), Some("fixture_refresh"));
        assert!(store.get("auth/product_session").unwrap().is_some());
        assert!(port.runtime.credentials.logout_pending().unwrap());
    }

    #[test]
    fn desktop_identity_logout_write_failure_still_revokes_identity() {
        let store = TestStore::default();
        let session = activate_session(&store);
        let scope = session.authenticated_scope().unwrap();
        let runtime = fixture_runtime(session, test_config(), &store, ScriptedProduct::default());
        let identity = runtime.identity.clone().unwrap();
        seed_identity(&identity, &scope, Secret::new("old_bearer"));
        let mut startup = runtime.startup();
        startup.restart = None;
        let mut port = DesktopAccountPort::new(runtime, &startup);
        store.set_fail_key(Some("auth/logout_pending"));
        port.sign_out().unwrap();
        wait_for_cleanup(&port);
        assert_eq!(port.poll().unwrap().sign_out_error, Some(RefusalCode::AuthUnavailable));
        assert!(port.runtime.credentials.is_revoked());
        assert_eq!(identity.status(), IdentityStatus::SignedOut);
        assert!(store.get(&identity_refresh_key(&test_config())).unwrap().is_some());
        assert!(store.get("auth/product_session").unwrap().is_some());
        let peer = identity_fixture(&test_config(), &store, port.runtime.identity_root.as_ref().unwrap(), ScriptedProduct::default());
        assert_eq!(peer.status(), IdentityStatus::SignedOut, "the identity barrier survives reopening");
        store.set_fail_key(None);
        port.sign_out().unwrap();
        wait_for_cleanup(&port);
        assert!(port.poll().unwrap().sign_in_visible);
        assert!(store.get(&identity_refresh_key(&test_config())).unwrap().is_none());
        assert!(store.get("auth/product_session").unwrap().is_none());
    }

    #[test]
    fn desktop_identity_logout_both_barriers_survive_a_crash_before_delete() {
        let store = TestStore::default();
        let session = activate_session(&store);
        let scope = session.authenticated_scope().unwrap();
        let scratch = IdentityScratch::new();
        let config = test_config();
        let identity = identity_fixture(&config, &store, &scratch.0, ScriptedProduct::default());
        seed_identity(&identity, &scope, Secret::new("old_bearer"));
        identity.mark_logout_pending().unwrap();
        session.mark_logout_pending().unwrap();
        drop((identity, session));
        let identity = identity_fixture(&config, &store, &scratch.0, ScriptedProduct::default());
        let session = CredentialSession::new(Box::new(store.clone()));
        assert_eq!(identity.ensure(IdentityTrigger::Background, RESTART_STATUS_TIMEOUT).unwrap_err(), IdentityError::SignedOut);
        assert!(session.logout_pending().unwrap());
        assert!(session.authenticated_scope().is_none());
        assert!(store.get(&identity_refresh_key(&config)).unwrap().is_some());
        assert!(store.get("auth/product_session").unwrap().is_some());
    }

    #[test]
    fn desktop_identity_logout_metadata_read_failure_keeps_durable_marker_and_credentials() {
        let store = TestStore::default();
        let session = activate_session(&store);
        let scope = session.authenticated_scope().unwrap();
        let config = test_config();
        let runtime = fixture_runtime(session, config.clone(), &store, ScriptedProduct::default());
        seed_identity(runtime.identity.as_ref().unwrap(), &scope, Secret::new("old_bearer"));
        let mut startup = runtime.startup();
        startup.restart = None;
        let mut port = DesktopAccountPort::new(runtime, &startup);
        let deletes = store.delete_calls.load(Ordering::SeqCst);
        store.fail_logout_metadata_read.store(true, Ordering::SeqCst);
        port.sign_out().unwrap();
        wait_for_cleanup(&port);
        assert_eq!(port.poll().unwrap().sign_out_error, Some(RefusalCode::AuthUnavailable));
        assert!(port.runtime.credentials.is_revoked());
        let peer = CredentialSession::new(Box::new(store.clone()));
        assert!(peer.logout_pending().unwrap(), "metadata read failure must not skip writing the durable marker");
        assert_eq!(store.delete_calls.load(Ordering::SeqCst), deletes);
        assert!(store.get("auth/product_session").unwrap().is_some());
        assert!(store.get(&identity_refresh_key(&config)).unwrap().is_some());

        store.fail_logout_metadata_read.store(false, Ordering::SeqCst);
        assert!(peer.authenticated_scope().is_none(), "the durable marker blocks other readers even after reads recover");
        port.sign_out().unwrap();
        wait_for_cleanup(&port);
        assert!(port.poll().unwrap().sign_in_visible);
        assert!(!peer.logout_pending().unwrap());
        assert!(store.get("auth/product_session").unwrap().is_none());
        assert!(store.get(&identity_refresh_key(&config)).unwrap().is_none());
    }

    #[test]
    fn desktop_identity_logout_failed_delete_can_retry_after_both_barriers() {
        let store = TestStore::default();
        let session = activate_session(&store);
        let scope = session.authenticated_scope().unwrap();
        let runtime = fixture_runtime(session, test_config(), &store, ScriptedProduct::default());
        let identity = runtime.identity.clone().unwrap();
        seed_identity(&identity, &scope, Secret::new("old_bearer"));
        let mut startup = runtime.startup();
        startup.restart = None;
        let mut port = DesktopAccountPort::new(runtime, &startup);
        store.fail_product_delete.store(true, Ordering::SeqCst);
        port.sign_out().unwrap();
        wait_for_cleanup(&port);
        assert_eq!(port.poll().unwrap().sign_out_error, Some(RefusalCode::AuthUnavailable));
        assert!(port.runtime.credentials.is_revoked());
        assert!(port.runtime.credentials.logout_pending().unwrap());
        assert_eq!(identity.status(), IdentityStatus::SignedOut);
        assert!(store.get(&identity_refresh_key(&test_config())).unwrap().is_some(), "failed product deletion must retain the fenced identity");
        store.fail_product_delete.store(false, Ordering::SeqCst);
        port.sign_out().unwrap();
        wait_for_cleanup(&port);
        assert!(port.poll().unwrap().sign_in_visible);
        assert!(store.get(&identity_refresh_key(&test_config())).unwrap().is_none());
        assert!(store.get("auth/product_session").unwrap().is_none());
    }

    #[test]
    fn desktop_identity_old_logout_fences_cannot_clean_a_newer_login() {
        let store = TestStore::default();
        let config = test_config();
        let scratch = IdentityScratch::new();
        let old = activate_session(&store);
        let old_identity = identity_fixture(&config, &store, &scratch.0, ScriptedProduct::default());
        seed_identity(&old_identity, &old.authenticated_scope().unwrap(), Secret::new("old_bearer"));
        old.revoke_in_process();
        let (old_fence, old_product) = old_identity.mark_logout_pending_with_credentials(&old).unwrap();
        let standalone_fence = old_identity.mark_logout_pending().unwrap();
        // Re-fence both so the combined cleanup also starts with a matched pair.
        let (old_fence, old_product) = {
            drop((old_fence, old_product));
            old_identity.mark_logout_pending_with_credentials(&old).unwrap()
        };
        let new = activate_session(&store);
        let new_identity = identity_fixture(&config, &store, &scratch.0, ScriptedProduct::default());
        let new_scope = new.authenticated_scope().unwrap();
        seed_identity(&new_identity, &new_scope, Secret::new("new_bearer"));
        assert!(matches!(old_identity.sign_out_fenced(standalone_fence), Err(IdentityError::SessionChanged)));
        assert!(matches!(old_identity.sign_out_fenced_with_credentials(old_fence, &old, old_product), Err(IdentityError::SessionChanged)));
        assert!(old.is_revoked());
        assert!(!new.logout_pending().unwrap());
        assert_eq!(new.authenticated_scope(), Some(new_scope));
        assert_eq!(new_identity.ensure(IdentityTrigger::Background, RESTART_STATUS_TIMEOUT).unwrap().access_token().expose_secret(), "new_bearer");
        new.revoke_in_process();
        let (new_fence, new_product) = new_identity.mark_logout_pending_with_credentials(&new).unwrap();
        new_identity.sign_out_fenced_with_credentials(new_fence, &new, new_product).unwrap();
        assert!(store.get(&identity_refresh_key(&config)).unwrap().is_none());
        assert!(store.get("auth/product_session").unwrap().is_none());
    }

    #[test]
    fn desktop_identity_domains_share_a_root_and_store_without_sharing_authority() {
        let scratch = IdentityScratch::new();
        let store = TestStore::default();
        let mut lifecycles = Vec::new();
        for origin in ["https://first.example", "https://second.example"] {
            let config = DesktopAccountConfig::new("client_test", origin, "https://auth.example").unwrap();
            let (entered, sends) = channel();
            let (release, released) = channel();
            release.send(()).unwrap();
            let product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, status_body_for("acct_desktop_0001").to_string().into_bytes()))]);
            let identity =
                identity_fixture_with(&config, &store, &scratch.0, product, Box::new(GatedRefresh { entered, release: Mutex::new(released) }));
            assert_eq!(identity.status(), IdentityStatus::SignedOut);
            let now = unix_seconds();
            identity
                .adopt_verified_login(
                    "provider_account",
                    "acct_desktop_0001",
                    Secret::new("old"),
                    Secret::new("fixture_refresh"),
                    now - 600,
                    now - 1,
                    "binding",
                    None,
                )
                .unwrap();
            let lease = identity.ensure(IdentityTrigger::Background, RESTART_STATUS_TIMEOUT).unwrap();
            sends.try_recv().unwrap();
            assert_eq!(lease.token_generation(), 2);
            lifecycles.push(identity);
        }
        assert!(lifecycles[0].sign_out().unwrap().credentials_cleared);
        assert_eq!(lifecycles[0].status(), IdentityStatus::SignedOut);
        assert_eq!(lifecycles[1].ensure(IdentityTrigger::Background, RESTART_STATUS_TIMEOUT).unwrap().token_generation(), 2);
        assert!(lifecycles[1].sign_out().unwrap().credentials_cleared);
        assert!(store.entries.lock().unwrap().is_empty());
    }

    #[test]
    fn desktop_identity_login_is_not_committed_while_adoption_is_blocked() {
        let store = TestStore::default();
        let session = CredentialSession::new(Box::new(store.clone()));
        let mut port =
            login_port(RecordingBrowser::default(), test_runner(ScriptedDeviceTransport::default(), ScriptedExchange::accepting()).0, &store);
        let root = port.runtime.identity_root.as_ref().unwrap();
        let identity = identity_fixture(port.runtime.config.as_ref().unwrap(), &store, root, ScriptedProduct::default());
        port.runtime.identity = Some(identity);
        let (release, gate) = channel();
        store.block_next_set(&identity_refresh_key(port.runtime.config.as_ref().unwrap()), gate);
        port.sign_in().unwrap();
        store.wait_until_set_blocked();
        let active = session.authenticated_scope().is_some();
        release.send(()).unwrap();
        wait_for_login(&mut port, true);
        assert!(!active, "an independently opened reader must not see a committed bearer during adoption");
    }

    #[test]
    fn desktop_identity_login_faults_leave_neither_half_usable_after_cleanup() {
        for fail_identity in [true, false] {
            let store = TestStore::default();
            let scratch = IdentityScratch::new();
            let config = test_config();
            let task = direct_task(&config, &store, &scratch.0, 1);
            let status = task.status.clone();
            let refresh_key = identity_refresh_key(&config);
            if fail_identity {
                store.set_fail_key(Some(&refresh_key));
            } else {
                // Fail the final commit, not the revocation marker written by staging.
                store.fail_next_value("login/commit", "intcad-login/1/1/acct_desktop0001");
            }
            run_login(task, ScriptedDeviceTransport::default(), &ScriptedExchange::accepting(), &no_wait);
            assert_eq!(status.lock().unwrap().phase, LoginPhase::Failed(RefusalCode::AuthUnavailable));
            assert!(store.get(&refresh_key).unwrap().is_none());
            assert!(!CredentialSession::new(Box::new(store.clone())).product_session_active());
        }
    }

    #[test]
    fn desktop_identity_superseded_attempt_cannot_adopt_or_retire_the_new_login() {
        let store = TestStore::default();
        let config = test_config();
        let scratch = IdentityScratch::new();
        let a = CredentialSession::new(Box::new(store.clone()));
        let b = CredentialSession::new(Box::new(store.clone()));
        let identity_a = identity_fixture(&config, &store, &scratch.0, ScriptedProduct::default());
        let identity_b = identity_fixture(&config, &store, &scratch.0, ScriptedProduct::default());
        let stage = |session: &CredentialSession, generation, token| {
            let mut flow = DeviceCodeFlow::new(config.client.clone(), ScriptedDeviceTransport::default(), session.clone(), DeviceCodeMode::Explicit);
            flow.start().unwrap();
            assert!(matches!(flow.poll().unwrap(), DeviceCodePoll::Authorized));
            let provider = flow.authorized_provider().unwrap();
            let product = ProductSession::from_trusted_exchange("acct_desktop0001", Secret::new(token), None);
            session.stage_verified_login_with_installation(&provider, &product, None, generation, &|| true).unwrap()
        };
        let adopt = |identity: &IdentityLifecycle, staged: &solidcraft_account_native::StagedLogin, token, current: &dyn Fn() -> bool| {
            let now = unix_seconds();
            identity.adopt_verified_login_if_current(
                "provider",
                staged.account_id(),
                Secret::new(token),
                Secret::new("refresh_test"),
                now,
                now + 600,
                staged.session_binding(),
                None,
                current,
            )
        };
        let stage_a = stage(&a, 1, "bearer_a");
        assert_eq!(adopt(&identity_a, &stage_a, "bearer_a", &|| false), Err(IdentityError::SessionChanged));
        assert!(store.get(&identity_refresh_key(&config)).unwrap().is_none(), "cancelled adoption makes no write");
        adopt(&identity_a, &stage_a, "bearer_a", &|| a.staged_login_is_current(&stage_a)).unwrap();
        let stage_b = stage(&b, 1, "bearer_b");
        assert!(!a.staged_login_is_current(&stage_a), "independent sessions may have the same attempt counter");
        adopt(&identity_b, &stage_b, "bearer_b", &|| b.staged_login_is_current(&stage_b)).unwrap();
        b.commit_staged_login(&stage_b, &|| true).unwrap();
        assert!(a.commit_staged_login(&stage_a, &|| true).is_err());
        assert_eq!(adopt(&identity_a, &stage_a, "bearer_a", &|| a.staged_login_is_current(&stage_a)), Err(IdentityError::SessionChanged));
        assert!(identity_a.abort_staged_login(&a, stage_a).is_err());
        assert!(!b.logout_pending().unwrap());
        assert_eq!(WireCredentials::product_session(&b).unwrap().expose_secret(), "bearer_b");
        let lease = identity_b.ensure(IdentityTrigger::Background, RESTART_STATUS_TIMEOUT).unwrap();
        assert!(lease.matches_binding(stage_b.account_id(), stage_b.session_binding()));
        assert_eq!(lease.access_token().expose_secret(), "bearer_b");
    }

    #[test]
    fn desktop_identity_crash_after_adoption_requires_cleanup_but_after_commit_preserves_login() {
        for committed in [false, true] {
            let store = TestStore::default();
            let config = test_config();
            let scratch = IdentityScratch::new();
            let identity = identity_fixture(&config, &store, &scratch.0, ScriptedProduct::default());
            let session = CredentialSession::new(Box::new(store.clone()));
            let provider = {
                let mut flow =
                    DeviceCodeFlow::new(config.client.clone(), ScriptedDeviceTransport::default(), session.clone(), DeviceCodeMode::Explicit);
                flow.start().unwrap();
                assert!(matches!(flow.poll().unwrap(), DeviceCodePoll::Authorized));
                flow.authorized_provider().unwrap()
            };
            let product = ScriptedExchange::accepting().exchange(&provider).unwrap();
            let client = HttpAccountService::with_transport(
                fixture_bootstrap(),
                config.product.clone(),
                Box::new(FixedCredentials::none()),
                Box::new(session.clone()),
                Box::new(SystemMonotonicClock::new()),
            );
            let installation = client.request_first_installation(product.product_session(), BootstrapPlatform::Linux, None).unwrap();
            let staged = session.stage_verified_login_with_installation(&provider, &product, Some(installation), 1, &|| true).unwrap();
            let refresh = provider.refresh().unwrap();
            identity
                .adopt_verified_login(
                    provider.account_id(),
                    staged.account_id(),
                    provider.access_token().clone(),
                    refresh.refresh_token().clone(),
                    unix_seconds(),
                    refresh.expires_at_unix_seconds(),
                    staged.session_binding(),
                    None,
                )
                .unwrap();
            if committed {
                // Model a crash just after the final marker, retaining a stage key.
                session.commit_staged_login(&staged, &|| true).unwrap();
                store.clone().set("login/stage/binding", staged.session_binding()).unwrap();
            }
            drop(session);
            let mut runtime = AccountRuntime::new(CredentialSession::new(Box::new(store.clone())), None, Some(config.clone()));
            runtime.identity_root = Some(scratch.0.clone());
            runtime.identity = Some(identity);
            let startup = runtime.startup();
            assert_eq!(runtime.credentials.authenticated_scope().is_some(), committed);
            assert_eq!(startup.logout_pending(), !committed);
            if !committed {
                let mut port = DesktopAccountPort::new(runtime, &startup);
                port.sign_out().unwrap();
                wait_for_cleanup(&port);
                assert!(store.get(&identity_refresh_key(&config)).unwrap().is_none());
            } else {
                assert!(store.get(&identity_refresh_key(&config)).unwrap().is_some());
            }
        }
    }

    #[test]
    fn a_persisted_session_is_not_signed_in_until_online_status_verifies_it() {
        // Restart fixture: a complete durable session exists, but no configured transport has
        // confirmed it with the product service in this process.
        let runtime = AccountRuntime::with_session(active_session());
        let startup = runtime.startup();
        assert!(startup.candidate.is_none(), "there is no identity lifecycle");
        assert!(startup.restored.is_none(), "no online read accepted it");
        let port = DesktopAccountPort::new(runtime, &startup);
        assert!(!port.view().signed_in, "local credentials alone must not present a signed-in account");
        assert!(!port.view().sign_in_visible, "sign-in is unavailable without a configured identity lifecycle");
    }

    #[test]
    fn a_restart_candidate_requires_an_active_product_session_and_a_complete_pair() {
        let no_product = AccountRuntime::with_session(installed_session());
        let startup = no_product.startup();
        assert!(startup.candidate.is_none(), "a provider-only or empty session is never a candidate");

        let active = verified_restart_runtime(active_session());
        assert!(active.authenticated_scope().is_some_and(|scope| scope.is_provable()));
        assert!(active.startup().candidate.is_some(), "the persisted product session and installation pair is complete");

        // A derived scope alone is not enough: the installation credential must be readable.
        let store = TestStore::default();
        let session = CredentialSession::new(Box::new(store.clone()));
        session.complete_provider_login("provider_account", "provider_token").unwrap();
        session.activate_product_session(&TestExchange).unwrap();
        let scope = AuthenticatedHostScope::new(
            AccountId::new("acct_desktop_0001"),
            InstallationId::new("installation_desktop"),
            HostSessionBinding::new(store.get("auth/session_binding").unwrap().unwrap()),
        );
        session.bind_scope(&scope).unwrap();
        assert!(session.authenticated_scope().is_some(), "the generic scope can be derived without a credential");
        assert!(WireCredentials::installation_credential(&session).is_none());
        let product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, status_body_for("acct_desktop_0001").to_string().into_bytes()))]);
        let opener = RecordingOpener::default();
        let runtime = restart_runtime(session, product.clone(), &opener);
        let startup = runtime.startup();
        assert!(startup.candidate.is_none(), "a missing installation credential is not a complete pair");
        assert!(startup.restored.is_none());
        assert!(product.requests().is_empty(), "an incomplete pair sends no restart status request");
        assert!(opener.urls().is_empty());
    }

    #[test]
    fn a_fresh_process_restores_the_persisted_scope_after_one_exact_online_status_read() {
        let store = TestStore::default();
        let previous = activate_session(&store);
        let previous_scope = previous.authenticated_scope().unwrap();
        let previous_binding = previous_scope.session_binding().clone();
        let product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, status_body_for("acct_desktop_0001").to_string().into_bytes()))]);
        let opener = RecordingOpener::default();

        // A new process has empty in-memory labels. Only the secure store proves the account,
        // installation and the exact product session; the binding must match the old one. Startup
        // returns before the network read; the port's bounded worker verifies the pair.
        let mut restarted = restart_runtime(CredentialSession::new(Box::new(store.clone())), product.clone(), &opener);
        let root = restarted.identity_root.as_ref().unwrap();
        let config = restarted.config.as_ref().unwrap();
        let identity = identity_fixture(config, &store, root, product.clone());
        seed_identity(&identity, &previous_scope, Secret::new("resumed_bearer"));
        restarted.identity = Some(identity_fixture(config, &store, root, product.clone()));
        let startup = restarted.startup();
        assert!(startup.candidate.is_some(), "the complete pair was captured before the window");
        assert!(startup.restored.is_none(), "startup performs no synchronous online read");
        let mut port = DesktopAccountPort::new(restarted, &startup);
        wait_for_restart(&port);
        assert!(port.view().signed_in, "the bounded online check presents the exact persisted session");
        let scope = port.runtime.authenticated_scope().expect("the unchanged pair is the current session");
        assert_eq!(scope.account().as_str(), "acct_desktop_0001");
        assert_eq!(scope.installation().as_str(), "installation_desktop");
        assert_eq!(scope.session_binding(), &previous_binding);
        let requests = product.requests();
        assert_eq!(requests.len(), 1, "restart performs one status read and no bootstrap or replay");
        assert_eq!(requests[0].method(), "GET");
        assert_eq!(requests[0].url(), "https://api.example/v1/status");
        assert_eq!(requests[0].header("Authorization"), Some("Bearer resumed_bearer"));
        assert_eq!(WireCredentials::product_session(&port.runtime.credentials).unwrap().expose_secret(), "resumed_bearer");
        assert!(requests[0].body().is_none());
        assert!(opener.urls().is_empty(), "restart never opens a browser");
        port.shutdown();
    }

    #[test]
    fn desktop_does_not_open_the_keyring_without_a_reviewed_origin_or_the_lock() {
        let open_store = |_: &str| -> Box<dyn CredentialStore + Send> { panic!("the OS keyring must not open") };
        let lock_dir = std::env::temp_dir().join(format!("intcad-no-origin-{}", std::process::id()));
        let no_origin = AccountRuntime::desktop_with_store(None, Some(&lock_dir), open_store);
        assert!(!no_origin.startup().secure_store);
        assert_eq!(current_view(&no_origin.startup()), AccountView::unavailable());
        assert!(!lock_dir.exists(), "no reviewed origin need not reserve the keyring");
        let config = DesktopAccountConfig::new("client_test", "https://api.example", "https://auth.example").unwrap();
        let no_lock = AccountRuntime::desktop_with_store(Some(config), None, open_store);
        assert!(!no_lock.startup().secure_store);
        assert_storage_closed(no_lock);
    }

    fn assert_storage_closed(runtime: AccountRuntime) {
        let startup = runtime.startup();
        assert_eq!(current_view(&startup).sign_in_state, SignInState::StorageUnavailable);
        assert_account_closed(runtime, startup);
    }

    fn assert_account_closed(runtime: AccountRuntime, startup: AccountStartup) {
        assert!(startup.candidate.is_none() && startup.restored.is_none());
        let view = current_view(&startup);
        assert_eq!(poll_repaint_after(&view), None);
        assert!(!view.signed_in && !view.sign_in_visible && !view.product_sign_in_required());
        assert!(!view.sign_out_pending && !view.sign_out_recovery && view.sign_out_error.is_none());
        assert!(!view.chat_available && view.available.is_none());
        assert_eq!(view.tool_blocked, Some(RefusalCode::AuthUnavailable));
        let mut port = DesktopAccountPort::new(runtime, &startup);
        assert!(port.sign_in().is_err());
        assert!(port.sign_in_with_browser(Instant::now()).is_err());
        assert!(port.retry_sign_in(None).is_err());
        assert!(port.open_sign_in_browser().is_err());
        assert!(port.cancel_sign_in().is_err());
        assert!(port.switch_account().is_err());
        assert!(port.sign_out().is_err());
        assert!(!port.startup_waiting());
        assert!(port.take_commit_authority().is_none());
        assert_eq!(port.view(), view);
    }

    #[test]
    fn rejected_identity_domain_does_not_suggest_unlocking_a_readable_store() {
        let root = IdentityScratch::new();
        let config = DesktopAccountConfig::new("client\u{a0}test", "https://api.example", "https://auth.example").unwrap();
        let runtime = AccountRuntime::desktop_with_store(Some(config), Some(&root.0), |_| Box::new(TestStore::default()));
        let startup = runtime.startup();
        assert!(startup.secure_store);
        assert_eq!(startup.logout, StartupLogout::Clear);
        assert!(runtime.identity.is_none());
        assert_eq!(current_view(&startup), AccountView::unavailable(), "a rejected domain has no account entry or storage advice");
        assert_account_closed(runtime, startup);
    }

    #[test]
    fn configured_desktop_distinguishes_unreadable_storage_from_cleanup() {
        let root = IdentityScratch::new();
        let store = TestStore::default();
        let session = activate_session(&store);
        store.fail_delete.store(true, Ordering::SeqCst);
        assert!(session.sign_out().is_err());
        let runtime = AccountRuntime::desktop_with_store(Some(test_config()), Some(&root.0), |_| Box::new(store.clone()));
        let cleanup = runtime.startup();
        assert_eq!(cleanup.logout, StartupLogout::ReadableTombstone);
        assert_eq!(current_view(&cleanup), AccountView { sign_out_recovery: true, ..AccountView::unavailable() });
        assert!(cleanup.candidate.is_none() && cleanup.restored.is_none());
        store.fail_get.store(true, Ordering::SeqCst);
        assert_eq!(runtime.startup().logout, StartupLogout::Unreadable);
        assert_storage_closed(runtime);
    }

    #[test]
    fn configured_desktop_explains_account_lock_contention_without_opening_the_store() {
        let root = IdentityScratch::new();
        let _owner = crate::keyring_store::try_lock_account_namespace(&root.0).unwrap().unwrap();
        let runtime = AccountRuntime::desktop_with_store(Some(test_config()), Some(&root.0), |_| panic!("must respect the lock"));
        assert!(!runtime.startup().secure_store);
        assert_storage_closed(runtime);
    }

    #[test]
    fn configured_desktop_explains_an_inaccessible_identity_directory() {
        let root = IdentityScratch::new();
        std::fs::write(root.0.join("identity"), b"not a directory").unwrap();
        let runtime = AccountRuntime::desktop_with_store(Some(test_config()), Some(&root.0), |_| Box::new(TestStore::default()));
        assert!(runtime.startup().secure_store);
        assert!(runtime.identity.is_none());
        assert_storage_closed(runtime);
    }

    #[test]
    fn cli_borrows_the_desktop_ledger_and_respects_its_lock() {
        use solidcraft_account_native::AccountPaths;

        let root = std::env::temp_dir().join(format!("intcad-desktop-cli-lock-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let config = DesktopAccountConfig::new("client_test", "https://api.example", "https://auth.example").unwrap();
        let desktop = AccountRuntime::desktop_with_store(Some(config), Some(&root), |_| Box::new(TestStore::default()));
        let ledger = desktop.ledger.as_ref().unwrap().root().canonicalize().unwrap();
        assert!(AccountPaths::lock_existing(&root).is_none());
        drop(desktop);
        let (cli_ledger, lock) = AccountPaths::lock_existing(&root).unwrap();
        assert_eq!(cli_ledger, ledger);
        drop(lock);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn desktop_restart_never_reads_or_sends_another_origins_credentials() {
        use intcad_entitlement::{OperationStore, TransportCorrelation};

        let path = std::env::temp_dir().join(format!("intcad-origin-binding-{}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let scratch = Scratch(path);
        let stores = std::cell::RefCell::new(BTreeMap::<String, TestStore>::new());
        let store_for = |service: &str| stores.borrow_mut().entry(service.to_owned()).or_default().clone();
        let open = |origin, product: ScriptedProduct| {
            let config = DesktopAccountConfig::new("client_test", origin, "https://auth.example").unwrap();
            let mut runtime = AccountRuntime::desktop_with_store(Some(config), Some(&scratch.0), |service| Box::new(store_for(service)));
            let config = runtime.config.as_ref().unwrap();
            let store = store_for(&crate::keyring_store::account_keyring_service(&config.product));
            runtime.identity = Some(identity_fixture(config, &store, &scratch.0, product.clone()));
            runtime.restart_transport = Some(Arc::new(move || Box::new(product.clone())));
            runtime
        };
        let original = open("https://api.example", ScriptedProduct::default());
        let mut session = original.credentials.clone();
        session.complete_provider_login("provider_account", "provider_token").unwrap();
        session.activate_product_session(&TestExchange).unwrap();
        CredentialHandoff::installation_credential(&mut session, "installation_desktop", Secret::new("installation_credential")).unwrap();
        let scope = session.authenticated_scope().unwrap();
        seed_identity(original.identity.as_ref().unwrap(), &scope, WireCredentials::product_session(&session).unwrap());
        let mut ledger = FileOperationStore::open(scratch.0.join("account")).unwrap();
        let row =
            ledger.persist_intent(&scope, &TransportCorrelation::new("origin_binding"), Capability::Review, EntryCategory::ReviewPanel).unwrap();
        ledger.record_settlement_intent(&row.operation, SettlementIntent::Commit(BillingResult::Succeeded)).unwrap();
        CredentialHandoff::settlement_credential(&mut session, &row.operation, Secret::new("fixture_settlement")).unwrap();
        drop(session);
        drop(original);

        let original_store = stores.borrow().values().next().unwrap().clone();
        let legacy = store_for(solidcraft_account_native::ACCOUNT_KEYRING_SERVICE);
        let unscoped_entries = original_store.entries.lock().unwrap().clone();
        *legacy.entries.lock().unwrap() = unscoped_entries;
        let original_reads = original_store.get_calls.load(Ordering::SeqCst);
        let recovery_script = || {
            ScriptedProduct::scripted(vec![
                Ok(WireResponse::new(200, status_body_for(scope.account().as_str()).to_string().into_bytes())),
                Ok(WireResponse::new(
                    200,
                    json!({
                        "operation_id": row.operation.as_str(), "state":"CHARGED", "result":"SUCCEEDED", "terminal":true,
                        "finalized_at":"2026-01-01T00:00:30Z", "settlement_deadline":"2026-01-01T00:11:00Z"
                    })
                    .to_string()
                    .into_bytes(),
                )),
            ])
        };

        // A shared ledger and old unscoped entries are not evidence that the new origin owns
        // the previous server's bearer or settlement credential, even if it would accept them.
        for origin in ["https://other.example", "https://api.example:8443"] {
            let product = recovery_script();
            let runtime = open(origin, product.clone());
            let startup = runtime.startup();
            assert!(startup.secure_store);
            let mut port = DesktopAccountPort::new(runtime, &startup);
            for worker in std::mem::take(&mut port.restart_workers) {
                worker.join().unwrap();
            }
            assert!(product.requests().is_empty(), "a different origin must send neither status nor finalize");
            assert!(startup.candidate.is_none());
            assert!(!port.view().signed_in);
            port.shutdown();
            assert_eq!(original_store.get_calls.load(Ordering::SeqCst), original_reads);
            assert_eq!(legacy.get_calls.load(Ordering::SeqCst), 0);
            assert_eq!(ledger.load(&row.operation).unwrap().unwrap().status, OperationStatus::Held);
        }

        let product = recovery_script();
        let same = open("https://API.Example:443/", product.clone());
        let startup = same.startup();
        assert_eq!(startup.candidate.as_ref(), Some(&scope));
        let mut port = DesktopAccountPort::new(same, &startup);
        for worker in std::mem::take(&mut port.restart_workers) {
            worker.join().unwrap();
        }
        assert!(port.view().signed_in);
        port.shutdown();
        let requests = product.requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].url(), "https://api.example/v1/status");
        assert_eq!(requests[0].header("Authorization"), Some("Bearer product_session_test_0000000000"));
        assert_eq!(requests[1].url(), format!("https://api.example/v1/operations/{}/finalize", row.operation.as_str()));
        assert_eq!(requests[1].header("X-Settlement-Credential"), Some("fixture_settlement"));
        assert_eq!(ledger.load(&row.operation).unwrap().unwrap().status, OperationStatus::Charged);
        assert_eq!(legacy.get_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn desktop_restart_replays_only_the_original_bridge_settlement_intent() {
        use intcad_entitlement::{OperationStore, SettlementIntent, TransportCorrelation};

        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("intcad-restart-settlement-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&path).unwrap();
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let scratch = Scratch(path);
        let store = TestStore::default();
        let mut session = activate_session(&store);
        let scope = session.authenticated_scope().unwrap();
        let foreign = AuthenticatedHostScope::new(scope.account().clone(), scope.installation().clone(), HostSessionBinding::new("foreign_session"));
        let mut ledger = FileOperationStore::open(&scratch.0).unwrap();
        let mut add = |owner, correlation, has_intent| {
            let row = ledger.persist_intent(owner, &TransportCorrelation::new(correlation), Capability::Mcp, EntryCategory::GuiBridgeMcp).unwrap();
            if has_intent {
                ledger.record_settlement_intent(&row.operation, SettlementIntent::Commit(BillingResult::Succeeded)).unwrap();
            }
            CredentialHandoff::settlement_credential(&mut session, &row.operation, Secret::new("fixture_settlement")).unwrap();
            row.operation
        };
        let original = add(&scope, "original_settlement", true);
        let foreign = add(&foreign, "foreign_settlement", true);
        let no_intent = add(&scope, "missing_settlement", false);
        ledger.mark_started(&original, 1).unwrap();
        drop(ledger);
        drop(session);

        for (reply, expected, local_state) in [
            (Some(Err(TransportFailure::Timeout)), 3, OperationStatus::Pending),
            (
                Some(Ok(WireResponse::new(
                    200,
                    json!({
                        "operation_id": original.as_str(), "state":"CHARGED", "result":"SUCCEEDED", "terminal":true,
                        "finalized_at":"2026-01-01T00:00:30Z", "settlement_deadline":"2026-01-01T00:11:00Z"
                    })
                    .to_string()
                    .into_bytes(),
                ))),
                3,
                OperationStatus::Charged,
            ),
            (None, 2, OperationStatus::Charged),
        ] {
            let mut responses = vec![Ok(WireResponse::new(200, status_body_for(scope.account().as_str()).to_string().into_bytes()))];
            responses.extend(reply);
            // The activation credit fetch reads one more status after the restart worker finishes.
            responses.push(Ok(WireResponse::new(200, status_body_for(scope.account().as_str()).to_string().into_bytes())));
            let product = ScriptedProduct::scripted(responses);
            let opener = RecordingOpener::default();
            let mut runtime = restart_runtime(CredentialSession::new(Box::new(store.clone())), product.clone(), &opener);
            runtime.ledger = Some(FileOperationStore::open(&scratch.0).unwrap());
            let startup = runtime.startup();
            assert!(startup.restored.is_none());
            let mut app = SolveApp::new(solidcraft_engine::Session::default(), Default::default());
            install(&mut app, runtime, startup);
            wait_until("verified startup", || poll(&mut app));
            wait_until("the activation credit snapshot", || {
                app.account.process_actions();
                app.account.view().available == Some(10)
            });
            let requests = product.requests();
            assert_eq!(requests.len(), expected);
            assert_eq!(requests[0].method(), "GET");
            assert_eq!(requests[0].url(), "https://api.example/v1/status");
            if let Some(request) = requests.iter().find(|request| request.method() == "POST") {
                assert_eq!(request.url(), format!("https://api.example/v1/operations/{}/finalize", original.as_str()));
                assert_eq!(request.header("X-Settlement-Credential"), Some("fixture_settlement"));
                assert_eq!(request.header("Authorization"), None);
                assert_eq!(request.header("X-Execution-Session-Proof"), None);
                assert_eq!(serde_json::from_slice::<serde_json::Value>(request.body().unwrap()).unwrap(), json!({"result":"SUCCEEDED"}));
            } else {
                assert_eq!(expected, 2, "only the no-recovery case has no finalize");
            }
            let ledger = FileOperationStore::open(&scratch.0).unwrap();
            assert_eq!(ledger.load(&original).unwrap().unwrap().status, local_state);
            for skipped in [&foreign, &no_intent] {
                assert_eq!(ledger.load(skipped).unwrap().unwrap().status, OperationStatus::Held);
            }
            assert!(!app.dfm_review.running);
            assert!(opener.urls().is_empty());
            app.account.shutdown();
        }
    }

    /// One `FinalizeReceipt` accepted by the HTTP adapter: a charged terminal settlement.
    fn finalize_receipt_body(operation: &OperationId) -> Vec<u8> {
        json!({
            "operation_id": operation.as_str(), "state":"CHARGED", "result":"SUCCEEDED", "terminal":true,
            "finalized_at":"2026-01-01T00:00:30Z", "settlement_deadline":"2026-01-01T00:11:00Z"
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn finalize_answer_bumps_the_counter() {
        let operation = OperationId::parse("op_credit_counter_0001").unwrap();
        let mut session = active_session();
        CredentialHandoff::settlement_credential(&mut session, &operation, Secret::new("fixture_settlement")).unwrap();
        let product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, finalize_receipt_body(&operation)))]);
        let opener = RecordingOpener::default();
        let mut runtime = restart_runtime(session, product, &opener);
        let scope = runtime.authenticated_scope().unwrap();
        assert!(runtime.install_verified_service_for(&scope), "the proved scope installs the service");
        assert!(runtime.settlement_receipts.get_mut().unwrap().try_recv().is_err(), "nothing has settled before the first answer");
        let status = runtime.service.as_mut().unwrap().finalize(&scope, &operation, BillingResult::Succeeded).unwrap();
        assert_eq!(status, OperationStatus::Charged);
        let receipt = runtime.settlement_receipts.get_mut().unwrap().try_recv().unwrap();
        assert_eq!(receipt.scope, scope);
        assert_eq!(receipt.authority_generation, runtime.credentials.authority_generation());
        assert!(runtime.settlement_receipts.get_mut().unwrap().try_recv().is_err(), "the response produces exactly one receipt");
    }

    #[test]
    fn refused_finalize_does_not_bump() {
        let operation = OperationId::parse("op_credit_counter_0002").unwrap();
        let mut session = active_session();
        CredentialHandoff::settlement_credential(&mut session, &operation, Secret::new("fixture_settlement")).unwrap();
        // The Server contract's frozen ErrorResponse body on a non-2xx finalize.
        let body = br#"{"error":{"code":"OPERATION_FINALIZED","message":"the operation already has a different terminal result","retryable":false,"request_id":"req_example_0002"}}"#;
        let product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(409, body.to_vec()))]);
        let opener = RecordingOpener::default();
        let mut runtime = restart_runtime(session, product, &opener);
        let scope = runtime.authenticated_scope().unwrap();
        assert!(runtime.install_verified_service_for(&scope), "the proved scope installs the service");
        assert!(runtime.settlement_receipts.get_mut().unwrap().try_recv().is_err());
        let refusal = runtime.service.as_mut().unwrap().finalize(&scope, &operation, BillingResult::Succeeded).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::OperationFinalized);
        assert!(runtime.settlement_receipts.get_mut().unwrap().try_recv().is_err(), "a refused finalize is not a settlement answer");
    }

    const FRESH_ACCOUNT: &str = "acct_desktop0001";

    fn ok_status(account: &str) -> Result<WireResponse, TransportFailure> {
        Ok(WireResponse::new(200, status_body_for(account).to_string().into_bytes()))
    }

    fn ok_status_with_balance(account: &str, balance: u64) -> Result<WireResponse, TransportFailure> {
        let mut body = status_body_for(account);
        body["balance"] = json!(balance);
        body["available"] = json!(balance);
        Ok(WireResponse::new(200, body.to_string().into_bytes()))
    }

    fn status_reads(product: &ScriptedProduct) -> usize {
        product.requests().iter().filter(|request| request.method() == "GET" && request.url().ends_with("/v1/status")).count()
    }

    fn login_port_with_product(browser: RecordingBrowser, runner: LoginRunner, store: &TestStore, product: ScriptedProduct) -> DesktopAccountPort {
        let transport_product = product.clone();
        let mut runtime = fixture_runtime(CredentialSession::new(Box::new(store.clone())), test_config(), &TestStore::default(), product);
        // The same scripted service answers identity verification and the credit fetch.
        runtime.restart_transport = Some(Arc::new(move || Box::new(transport_product.clone())));
        let startup = runtime.startup();
        DesktopAccountPort::new(runtime, &startup).with_seams(Arc::new(browser), runner)
    }

    /// A fresh explicit sign-in over a scripted product service. The login exchange itself uses the
    /// in-process scripted exchange, so every product request belongs to identity verification or
    /// the credit fetch.
    fn fresh_login_port(product: ScriptedProduct) -> DesktopAccountPort {
        let store = TestStore::default();
        let (runner, _) = sequence_runner(
            vec![ScriptedDeviceTransport::default(), ScriptedDeviceTransport::default()],
            ScriptedExchange::accepting(),
        );
        login_port_with_product(RecordingBrowser::default(), runner, &store, product)
    }

    fn sign_in_and_fetch_credits(port: &mut DesktopAccountPort, product: &ScriptedProduct) {
        port.sign_in().unwrap();
        wait_for_login(port, true);
        wait_until("the activation credit snapshot", || {
            let _ = port.poll();
            port.view().available == Some(10)
        });
        assert_eq!(status_reads(product), 1, "exactly one credit fetch after the verified sign-in");
    }

    #[test]
    fn activation_fetches_credits_once() {
        let product = ScriptedProduct::scripted(vec![ok_status(FRESH_ACCOUNT), ok_status(FRESH_ACCOUNT)]);
        let mut port = fresh_login_port(product.clone());
        port.sign_in().unwrap();
        wait_for_login(&mut port, true);
        assert_eq!(port.view().tool_blocked, None, "unknown credits are neutral, never a blocked tone");
        assert!(!port.view().chat_available, "a verified account alone never authorizes chat");
        assert_eq!(port.view().available, None);
        wait_until("the activation credit snapshot", || {
            let _ = port.poll();
            port.view().available == Some(10)
        });
        assert!(port.view().credits_at.is_some(), "the snapshot carries its observation time");
        assert!(!port.view().credits_stale);
        assert_eq!(status_reads(&product), 1, "exactly one credit fetch beyond the activation requests");
        // A later logic tick with no trigger does not fetch again.
        let _ = port.poll();
        assert_eq!(status_reads(&product), 1);
        port.shutdown();
    }

    #[test]
    fn review_fresh_sign_in_keeps_the_host_wake_pending() {
        let mut product = ScriptedProduct::scripted(vec![ok_status(FRESH_ACCOUNT)]);
        let (release, gate) = channel::<()>();
        let gate = Mutex::new(gate);
        product.on_send(move || {
            let _ = gate.lock().unwrap().recv();
        });
        let mut port = fresh_login_port(product);
        port.sign_in().unwrap();
        let mut state = State::with_port(Box::new(port));
        wait_until("the sign-in adoption tick", || {
            state.process_actions();
            state.view().signed_in
        });
        let pending = state.startup_waiting();
        drop(release);
        state.shutdown();
        assert!(pending, "the host must use its pending-work wake on the sign-in adoption tick");
    }

    #[test]
    fn review_wrong_account_credit_response_is_discarded() {
        let product = ScriptedProduct::scripted(vec![ok_status_with_balance("acct_other0001", 900)]);
        let mut port = fresh_login_port(product.clone());
        port.sign_in().unwrap();
        wait_until("the wrong-account credit request", || {
            let _ = port.poll();
            status_reads(&product) == 1 && !port.view().credits_refreshing
        });
        assert!(port.view().signed_in);
        assert_eq!(port.view().available, None);
        assert_eq!(port.view().tool_blocked, None);
    }

    #[test]
    fn review_credit_fetch_does_not_read_the_store_on_the_window_thread() {
        let store = TestStore::default();
        let (runner, _) = test_runner(ScriptedDeviceTransport::default(), ScriptedExchange::accepting());
        let product = ScriptedProduct::scripted(vec![ok_status(FRESH_ACCOUNT), ok_status_with_balance(FRESH_ACCOUNT, 20)]);
        let mut port = login_port_with_product(RecordingBrowser::default(), runner, &store, product.clone());
        *store.forbidden_get_thread.lock().unwrap() = Some(std::thread::current().id());
        sign_in_and_fetch_credits(&mut port, &product);
        port.credit_schedule.reset();
        port.refresh_credits();
        wait_until("the refreshed balance", || {
            let _ = port.poll();
            port.view().available == Some(20)
        });
        assert_eq!(store.forbidden_gets.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn review_disconnected_credit_worker_leaves_the_previous_value_stale() {
        let mut product = ScriptedProduct::scripted(vec![ok_status(FRESH_ACCOUNT), ok_status_with_balance(FRESH_ACCOUNT, 20)]);
        let calls = AtomicUsize::new(0);
        product.on_send(move || assert_ne!(calls.fetch_add(1, Ordering::SeqCst), 1, "injected worker failure"));
        let mut port = fresh_login_port(product.clone());
        sign_in_and_fetch_credits(&mut port, &product);
        port.credit_schedule.reset();
        port.refresh_credits();
        port.join_workers();
        let _ = port.poll();
        assert!(!port.view().credits_refreshing);
        assert!(port.view().credits_stale);
        assert_eq!(port.view().available, Some(10));
        port.panel_opened();
        wait_until("the next panel-triggered fetch", || {
            let _ = port.poll();
            port.view().available == Some(20)
        });
    }

    #[test]
    fn review_snapshot_time_is_the_workers_observation_time() {
        use std::sync::atomic::AtomicU64;

        struct Clock(Arc<AtomicU64>);
        impl MonotonicClock for Clock {
            fn now(&self) -> MonotonicInstant {
                MonotonicInstant::from_millis(0)
            }

            fn wall_now(&self) -> SystemTime {
                UNIX_EPOCH + Duration::from_secs(self.0.load(Ordering::SeqCst))
            }
        }

        let wall = Arc::new(AtomicU64::new(100));
        let product = ScriptedProduct::scripted(vec![ok_status(FRESH_ACCOUNT)]);
        let mut port = fresh_login_port(product);
        port.runtime.clock = Some(Arc::new(Clock(Arc::clone(&wall))));
        port.sign_in().unwrap();
        wait_until("the initial identity check starts the credit fetch", || {
            let _ = port.poll_login().or_else(|| port.poll_identity());
            port.credit_job.is_some()
        });
        wait_until("the credit worker has published without a window poll", || port.workers.iter().all(|worker| worker.is_finished()));
        wall.store(500, Ordering::SeqCst);
        let _ = port.poll();
        assert_eq!(port.view().credits_at, Some(Timestamp(100)));
    }

    #[test]
    fn review_switch_account_clears_email_and_credits_immediately() {
        let mut runtime = verified_restart_runtime_with_email(active_session(), "first@example.com");
        let product = ScriptedProduct::scripted(vec![ok_status("acct_desktop_0001"), ok_status("acct_desktop_0001")]);
        runtime.restart_transport = Some(Arc::new(move || Box::new(product.clone())));
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_until("the first login's balance", || {
            let _ = port.poll();
            port.view().available == Some(10)
        });
        assert!(port.view().account_email.is_some());

        let scope = AuthenticatedHostScope::new(
            AccountId::new("acct_other0001"), InstallationId::new("inst_other"), HostSessionBinding::new("binding_other"),
        );
        let job = port.restart.as_ref().unwrap();
        {
            let mut shared = job.shared.lock().unwrap();
            shared.scope = Some(scope);
            shared.status = Some(IdentityStatus::Active {
                account_id: "acct_other0001".into(),
                login_generation: 99,
                email: None,
                token_generation: 1,
                expires_at_unix: u64::MAX,
            });
        }
        let view = port.view();
        assert_eq!(view.account_label.as_deref(), Some("acct_other0001"));
        assert!(view.account_email.is_none());
        assert_eq!(view.available, None);
        {
            let mut shared = job.shared.lock().unwrap();
            shared.scope = None;
            shared.status = None;
        }
        assert!(port.view().account_email.is_some());
        assert_eq!(port.view().available, Some(10));

        port.switch_account().unwrap();
        assert!(port.view().account_email.is_none());
        assert_eq!(port.view().available, None);
        port.shutdown();
    }

    #[test]
    fn review_busy_sign_out_preserves_the_session_until_retry() {
        assert_busy_revoke_preserves_session(DesktopAccountPort::sign_out, LifecycleEvent::SignedOut);
    }

    #[test]
    fn review_busy_switch_account_preserves_the_session_until_retry() {
        assert_busy_revoke_preserves_session(DesktopAccountPort::switch_account, LifecycleEvent::AccountSwitched);
    }

    fn assert_busy_revoke_preserves_session(action: fn(&mut DesktopAccountPort) -> Result<(), Refusal>, event: LifecycleEvent) {
        let mut runtime = verified_restart_runtime_with_email(active_session(), "first@example.com");
        let product = ScriptedProduct::scripted(vec![ok_status("acct_desktop_0001")]);
        runtime.restart_transport = Some(Arc::new(move || Box::new(product.clone())));
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_until("the first login's balance", || {
            let _ = port.poll();
            port.view().available == Some(10)
        });

        let before = port.view();
        assert!(before.account_email.is_some());
        let generation = port.runtime.credentials.authority_generation();
        let cleanup = Arc::clone(&port.cleanup);
        let login = Arc::clone(&port.login_status);
        let persist_gate = Arc::clone(&port.persist_gate);
        {
            let _held = cleanup.lock().unwrap();
            assert_eq!(action(&mut port).unwrap_err().code, RefusalCode::AuthUnavailable);
            assert_eq!(port.view(), before, "cleanup contention must leave the signed-in view intact");
        }
        {
            let _held = login.lock().unwrap();
            assert_eq!(action(&mut port).unwrap_err().code, RefusalCode::AuthUnavailable);
            assert_eq!(port.view(), before, "login-status contention must leave the signed-in view intact");
        }
        {
            let _held = persist_gate.lock().unwrap();
            assert_eq!(action(&mut port).unwrap_err().code, RefusalCode::AuthUnavailable);
            assert_eq!(port.view(), before, "promotion contention must leave the signed-in view intact");
        }
        assert_eq!(port.runtime.credentials.authority_generation(), generation);
        assert!(port.take_lifecycle_event().is_none());
        assert!(port.take_commit_authority().is_some());

        action(&mut port).unwrap();
        assert_eq!(port.take_lifecycle_event(), Some(event));
        assert_ne!(port.runtime.credentials.authority_generation(), generation);
        assert!(port.view().account_email.is_none());
        assert_eq!(port.view().available, None);
        port.shutdown();
    }

    #[test]
    fn review_busy_sign_in_preserves_the_recovery_binding_for_retry() {
        let product = ScriptedProduct::scripted(vec![ok_status("acct_desktop_0001"), ok_status("acct_desktop_0001")]);
        let mut runtime = restart_runtime(active_session(), product.clone(), &RecordingOpener::default());
        // Make adoption fail locally without putting Server status reads in a retry cooldown.
        let clock = runtime.clock.take();
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_for_restart(&port);
        assert!(port.poll().unwrap().sign_in_state.recovering());
        port.runtime.clock = clock;
        let before = port.view();
        let attempt = port.login_attempt;

        let login = Arc::clone(&port.login_status);
        {
            let _held = login.lock().unwrap();
            assert_eq!(port.sign_in().unwrap_err().code, RefusalCode::AuthUnavailable);
            assert_eq!(port.view(), before);
        }
        assert_eq!(port.login_attempt, attempt);
        assert!(port.take_lifecycle_event().is_none(), "a busy sign-in must not retire the session");

        port.refresh_status().unwrap();
        wait_for_restart(&port);
        assert_eq!(status_reads(&product), 2, "the original binding can still be checked");
        assert!(port.poll().unwrap().signed_in);
        port.shutdown();
    }

    #[test]
    fn refresh_press_is_rate_limited() {
        let product = ScriptedProduct::scripted(vec![
            ok_status(FRESH_ACCOUNT),
            ok_status_with_balance(FRESH_ACCOUNT, 20),
            ok_status_with_balance(FRESH_ACCOUNT, 30),
        ]);
        let mut port = fresh_login_port(product.clone());
        sign_in_and_fetch_credits(&mut port, &product);
        let baseline = status_reads(&product);
        // The schedule's own unit test covers the wall-clock gap; this host test starts from a
        // schedule with no recent start so both presses are judged on their own.
        port.credit_schedule.reset();
        port.refresh_credits();
        port.refresh_credits();
        wait_until("the refreshed credit snapshot", || {
            let _ = port.poll();
            port.view().available == Some(20)
        });
        assert_eq!(status_reads(&product), baseline + 1, "two presses start only one fetch");
        port.refresh_credits();
        let _ = port.poll();
        assert_eq!(status_reads(&product), baseline + 1, "the refresh gap blocks a third press");
        port.shutdown();
    }

    #[test]
    fn failed_fetch_keeps_the_last_value_stale() {
        let product =
            ScriptedProduct::scripted(vec![ok_status(FRESH_ACCOUNT), Ok(WireResponse::new(503, b"{}".to_vec()))]);
        let mut port = fresh_login_port(product.clone());
        sign_in_and_fetch_credits(&mut port, &product);
        let baseline = status_reads(&product);
        port.credit_schedule.reset();
        port.refresh_credits();
        wait_until("the failed refresh", || {
            let _ = port.poll();
            port.view().credits_stale
        });
        assert_eq!(port.view().available, Some(10), "a failed fetch keeps the last snapshot");
        assert_eq!(status_reads(&product), baseline + 1);
        port.shutdown();
    }

    #[test]
    fn snapshot_for_a_previous_login_of_the_same_account_is_dropped() {
        let mut product = ScriptedProduct::scripted(vec![ok_status_with_balance(FRESH_ACCOUNT, 20), ok_status_with_balance(FRESH_ACCOUNT, 90)]);
        let (entered_tx, entered_rx) = channel();
        let (release_tx, release_rx) = channel();
        let release = Mutex::new(release_rx);
        let sends = AtomicUsize::new(0);
        product.on_send(move || {
            // The credit fetch is this service's only request after sign-in; hold it until the
            // test signs out.
            if sends.fetch_add(1, Ordering::SeqCst) == 0 {
                entered_tx.send(()).unwrap();
                let _ = release.lock().unwrap().recv_timeout(Duration::from_secs(5));
            }
        });
        let mut port = fresh_login_port(product);
        port.sign_in().unwrap();
        wait_for_login(&mut port, true);
        let mut entered = false;
        wait_until("the in-flight credit fetch", || {
            let _ = port.poll();
            entered = entered || entered_rx.try_recv().is_ok();
            entered
        });
        let first = port.active_login.as_ref().unwrap().key.clone();
        port.sign_out().unwrap();
        wait_for_cleanup(&port);
        let _ = port.poll();
        port.sign_in().unwrap();
        wait_until("the new login's credit snapshot", || {
            let _ = port.poll();
            port.view().available == Some(20)
        });
        let second = &port.active_login.as_ref().unwrap().key;
        assert_eq!(first.scope.account(), second.scope.account());
        assert_ne!(first.login_generation, second.login_generation);

        release_tx.send(()).unwrap();
        port.join_workers();
        let _ = port.poll();
        assert!(port.view().signed_in);
        assert_eq!(port.view().available, Some(20), "the retired response cannot replace the new login's snapshot");
        assert!(port.credit_job.is_none());
        port.shutdown();
    }

    #[test]
    fn review_settlement_triggers_one_fetch_from_receipt_time() {
        let operation = OperationId::parse("op_credit_receipt_0001").unwrap();
        let product = ScriptedProduct::scripted(vec![
            ok_status(FRESH_ACCOUNT),
            Ok(WireResponse::new(200, finalize_receipt_body(&operation))),
            ok_status_with_balance(FRESH_ACCOUNT, 20),
        ]);
        let wakes = Arc::new(AtomicUsize::new(0));
        let wake_counter = Arc::clone(&wakes);
        let mut port = fresh_login_port(product.clone());
        port.runtime = port.runtime.with_settlement_wake(move || {
            wake_counter.fetch_add(1, Ordering::SeqCst);
        });
        sign_in_and_fetch_credits(&mut port, &product);
        CredentialHandoff::settlement_credential(&mut port.runtime.credentials, &operation, Secret::new("fixture_settlement")).unwrap();
        let scope = port.active_login.as_ref().unwrap().key.scope.clone();
        let before = Instant::now();
        let status = port.runtime.service.as_mut().unwrap().finalize(&scope, &operation, BillingResult::Succeeded).unwrap();
        let after = Instant::now();
        assert_eq!(status, OperationStatus::Charged);
        assert_eq!(wakes.load(Ordering::SeqCst), 1, "the receipt wakes the host even when it is idle");

        port.poll_credits_at(before + Duration::from_millis(1_900));
        assert!(port.credit_job.is_none(), "the quiet period has not passed");
        assert!(port.view().credits_refreshing);
        let due = after + crate::account_credits::SETTLE_DEBOUNCE;
        port.poll_credits_at(due);
        assert!(port.credit_job.is_some(), "the deadline is measured from the response, not the first poll");
        wait_until("the settled credit snapshot", || {
            port.poll_credits_at(due);
            port.view().available == Some(20)
        });
        port.poll_credits_at(due + Duration::from_secs(5));
        assert!(port.credit_job.is_none());
        assert_eq!(status_reads(&product), 2, "one settlement answer schedules one fetch");
        port.shutdown();
    }

    #[test]
    fn review_late_receipt_from_a_retired_login_does_not_refresh_the_new_login() {
        let operation = OperationId::parse("op_retired_receipt_0001").unwrap();
        let product = ScriptedProduct::scripted(vec![ok_status(FRESH_ACCOUNT), ok_status_with_balance(FRESH_ACCOUNT, 20)]);
        let mut port = fresh_login_port(product.clone());
        sign_in_and_fetch_credits(&mut port, &product);
        CredentialHandoff::settlement_credential(&mut port.runtime.credentials, &operation, Secret::new("fixture_settlement")).unwrap();
        let scope = port.active_login.as_ref().unwrap().key.scope.clone();

        let (entered, in_flight) = channel();
        let (release, gate) = channel::<()>();
        let gate = Mutex::new(gate);
        let mut finalize = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, finalize_receipt_body(&operation)))]);
        finalize.on_send(move || {
            entered.send(()).unwrap();
            let _ = gate.lock().unwrap().recv();
        });
        port.runtime.service.take();
        let original_transport = port.runtime.restart_transport.replace(Arc::new(move || Box::new(finalize.clone())));
        assert!(port.runtime.install_verified_service_for(&scope));
        port.runtime.restart_transport = original_transport;
        let mut service = port.runtime.service.take().unwrap();
        let worker = std::thread::spawn(move || service.finalize(&scope, &operation, BillingResult::Succeeded));
        in_flight.recv_timeout(Duration::from_secs(5)).unwrap();

        port.switch_account().unwrap();
        wait_for_cleanup(&port);
        wait_until("the new login's balance", || {
            let _ = port.poll();
            port.view().available == Some(20)
        });
        release.send(()).unwrap();
        assert_eq!(worker.join().unwrap().unwrap(), OperationStatus::Charged);
        let now = Instant::now();
        port.poll_credits_at(now);
        assert!(!port.view().credits_refreshing);
        port.poll_credits_at(now + Duration::from_secs(5));
        assert!(!port.view().credits_refreshing);
        assert_eq!(status_reads(&product), 2);
    }

    #[test]
    fn panel_open_fetches_only_when_stale() {
        use crate::account_credits::PANEL_STALE_AFTER;

        let product = ScriptedProduct::scripted(vec![ok_status(FRESH_ACCOUNT), ok_status_with_balance(FRESH_ACCOUNT, 20)]);
        let mut port = fresh_login_port(product.clone());
        sign_in_and_fetch_credits(&mut port, &product);
        let baseline = status_reads(&product);
        port.panel_opened();
        let _ = port.poll();
        assert_eq!(status_reads(&product), baseline, "a fresh snapshot is not refetched");
        port.credit_schedule.age_last_success(PANEL_STALE_AFTER + Duration::from_secs(1));
        port.panel_opened();
        wait_until("the stale panel fetch", || {
            let _ = port.poll();
            port.view().available == Some(20)
        });
        assert_eq!(status_reads(&product), baseline + 1);
        port.shutdown();
    }

    #[test]
    fn stalled_settlement_cannot_time_out_a_verified_restore() {
        use intcad_entitlement::{OperationStore, SettlementIntent, TransportCorrelation};

        let mut session = active_session();
        let scope = session.authenticated_scope().unwrap();
        let mut product = ScriptedProduct::scripted(vec![ok_status(scope.account().as_str()), Err(TransportFailure::Timeout)]);
        let (entered, started) = channel();
        let (finish, release) = channel();
        let release = Mutex::new(release);
        let calls = AtomicUsize::new(0);
        product.on_send(move || {
            if calls.fetch_add(1, Ordering::SeqCst) == 1 {
                entered.send(()).unwrap();
                let _ = release.lock().unwrap().recv_timeout(Duration::from_secs(5));
            }
        });
        let mut runtime = restart_runtime(session.clone(), product.clone(), &RecordingOpener::default());
        let mut ledger = FileOperationStore::open(runtime.identity_root.as_ref().unwrap()).unwrap();
        let row = ledger.persist_intent(&scope, &TransportCorrelation::new("slow_finalize"), Capability::Review, EntryCategory::ReviewPanel).unwrap();
        ledger.record_settlement_intent(&row.operation, SettlementIntent::Commit(BillingResult::Succeeded)).unwrap();
        CredentialHandoff::settlement_credential(&mut session, &row.operation, Secret::new("fixture_settlement")).unwrap();
        runtime.ledger = Some(ledger);
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        port.restore.as_mut().unwrap().started = Instant::now() - RESTORE_BUDGET;
        assert!(port.poll().unwrap().signed_in, "verification must be available while settlement is blocked");
        assert!(port.take_commit_authority().is_some());
        finish.send(()).unwrap();
        wait_for_restart(&port);
        assert_eq!(product.requests()[1].method(), "POST");
        let _ = port.poll();
        assert!(port.view().signed_in);
        assert!(port.take_commit_authority().is_none());
        port.shutdown();
    }

    #[test]
    fn startup_recovery_bumps_after_a_receipt() {
        use intcad_entitlement::{OperationStore, SettlementIntent, TransportCorrelation};

        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("intcad-recovery-counter-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&path).unwrap();
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let scratch = Scratch(path);

        let store = TestStore::default();
        let mut session = activate_session(&store);
        let scope = session.authenticated_scope().unwrap();
        let mut ledger = FileOperationStore::open(&scratch.0).unwrap();
        let row = ledger
            .persist_intent(&scope, &TransportCorrelation::new("settlement_counter"), Capability::Review, EntryCategory::ReviewPanel)
            .unwrap();
        ledger.record_settlement_intent(&row.operation, SettlementIntent::Commit(BillingResult::Succeeded)).unwrap();
        CredentialHandoff::settlement_credential(&mut session, &row.operation, Secret::new("fixture_settlement")).unwrap();
        drop(ledger);
        drop(session);

        let product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, finalize_receipt_body(&row.operation)))]);
        let opener = RecordingOpener::default();
        let mut runtime = restart_runtime(CredentialSession::new(Box::new(store)), product, &opener);
        runtime.ledger = Some(FileOperationStore::open(&scratch.0).unwrap());
        let binding = runtime.startup().restart.expect("the persisted pair is a restart candidate");
        let verifier = runtime.restart_verifier().expect("the configured runtime supplies a verifier");
        verifier.recover_settlement(&binding, &RestartCancellation::default());
        let receipt = runtime.settlement_receipts.get_mut().unwrap().try_recv().unwrap();
        assert_eq!(receipt.scope, binding.scope);
        assert_eq!(receipt.authority_generation, binding.generation);
    }

    #[test]
    fn startup_settlement_rotates_past_repeated_failures_without_exceeding_four_attempts() {
        use intcad_entitlement::TransportCorrelation;

        let path = std::env::temp_dir().join(format!("intcad-settlement-backlog-{}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let scratch = Scratch(path);
        let store = TestStore::default();
        let mut session = activate_session(&store);
        let scope = session.authenticated_scope().unwrap();
        let mut ledger = FileOperationStore::open(&scratch.0).unwrap();
        let intent = SettlementIntent::Commit(BillingResult::Succeeded);
        let mut operations = std::array::from_fn::<_, 5, _>(|i| {
            let row = ledger
                .persist_intent(&scope, &TransportCorrelation::new(format!("backlog_{i}")), Capability::Review, EntryCategory::ReviewPanel)
                .unwrap();
            ledger.record_settlement_intent(&row.operation, intent).unwrap();
            CredentialHandoff::settlement_credential(&mut session, &row.operation, Secret::new("fixture_settlement")).unwrap();
            row.operation
        });
        operations.sort();
        drop(ledger);
        drop(session);

        // All finalize calls fail, so no row disappears and each restart must
        // make progress through the unchanged backlog on its own.
        for (launch, expected) in [[0, 1, 2, 3], [4, 0, 1, 2], [3, 4, 0, 1]].into_iter().enumerate() {
            let mut responses = vec![Ok(WireResponse::new(200, status_body_for(scope.account().as_str()).to_string().into_bytes()))];
            responses.extend((0..5).map(|_| Err(TransportFailure::Timeout)));
            let mut product = ScriptedProduct::scripted(responses);
            let (entered_tx, entered_rx) = channel();
            let (release_tx, release_rx) = channel();
            if launch == 0 {
                let release_rx = Mutex::new(release_rx);
                let sends = AtomicUsize::new(0);
                product.on_send(move || {
                    if sends.fetch_add(1, Ordering::SeqCst) == 1 {
                        entered_tx.send(()).unwrap();
                        let _ = release_rx.lock().unwrap().recv_timeout(Duration::from_secs(10));
                    }
                });
            }
            let opener = RecordingOpener::default();
            let mut runtime = restart_runtime(CredentialSession::new(Box::new(store.clone())), product.clone(), &opener);
            runtime.ledger = Some(FileOperationStore::open(&scratch.0).unwrap());
            let startup = runtime.startup();
            let mut app = SolveApp::new(solidcraft_engine::Session::default(), Default::default());
            install(&mut app, runtime, startup);
            if launch == 0 {
                entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                let competing = ScriptedProduct::scripted(vec![
                    Ok(WireResponse::new(200, status_body_for(scope.account().as_str()).to_string().into_bytes())),
                    Err(TransportFailure::Timeout),
                ]);
                let mut runtime = restart_runtime(CredentialSession::new(Box::new(store.clone())), competing.clone(), &opener);
                let shared_ledger = FileOperationStore::open(&scratch.0).unwrap();
                runtime.ledger = Some(FileOperationStore::open(&scratch.0).unwrap());
                let cursor_before = shared_ledger.settlement_cursor(&scope);
                let startup = runtime.startup();
                let mut port = DesktopAccountPort::new(runtime, &startup);
                wait_for_restart(&port);
                assert!(port.view().signed_in);
                let requests = competing.requests();
                let cursor_after = shared_ledger.settlement_cursor(&scope);
                release_tx.send(()).unwrap();
                port.shutdown();
                assert_eq!(requests.len(), 1, "overlapping startup must not send finalize");
                assert_eq!(requests[0].url(), "https://api.example/v1/status");
                assert_eq!(cursor_after, cursor_before, "overlapping startup must not move the cursor");
            }
            wait_until("verified startup", || poll(&mut app));
            wait_until("the activation credit read", || {
                app.account.process_actions();
                !app.account.view().credits_refreshing
            });
            assert!(app.account.view().signed_in);
            app.account.shutdown();
            let requests = product.requests();
            assert_eq!(requests.len(), 6, "one status read, four finalize attempts, and the activation credit read");
            assert_eq!(requests[0].url(), "https://api.example/v1/status");
            assert_eq!(requests[5].url(), "https://api.example/v1/status");
            for (request, index) in requests[1..5].iter().zip(expected) {
                assert_eq!(request.method(), "POST");
                assert_eq!(
                    request.url(),
                    format!("https://api.example/v1/operations/{}/finalize", operations[index].as_str()),
                    "startup {} must resume the bounded scan",
                    launch + 1
                );
            }
        }
        let ledger = FileOperationStore::open(&scratch.0).unwrap();
        for operation in &operations {
            assert_eq!(ledger.load(operation).unwrap().unwrap().status, OperationStatus::Held);
            assert_eq!(ledger.settlement_intent(operation).unwrap(), Some(intent));
        }
    }

    #[test]
    fn startup_settlement_lock_survives_process_contention_and_releases_on_exit() {
        use intcad_entitlement::{TransportCorrelation, UnsettledOperation};
        use std::process::{Child, Command, Stdio};

        const ROOT: &str = "INTCAD_TEST_SETTLEMENT_PROCESS_ROOT";
        const ROLE: &str = "INTCAD_TEST_SETTLEMENT_PROCESS_ROLE";
        const BINDING: &str = "INTCAD_TEST_SETTLEMENT_PROCESS_BINDING";
        let store = TestStore::default();
        let mut session = activate_session(&store);
        if let Some(root) = std::env::var_os(ROOT) {
            // Fake a child reopening the same keyring; activation mints a random binding.
            store.clone().set("auth/session_binding", &std::env::var(BINDING).unwrap()).unwrap();
            let scope = session.authenticated_scope().unwrap();
            let role = std::env::var(ROLE).unwrap();
            let ledger = FileOperationStore::open(root).unwrap();
            let rows = ledger.unsettled_operations(Some(&scope)).unwrap();
            assert_eq!(rows.len(), 5);
            for row in &rows {
                let UnsettledOperation::Owned(record) = row else { panic!("expected an owned fixture row") };
                CredentialHandoff::settlement_credential(&mut session, &record.operation, Secret::new("fixture_settlement")).unwrap();
            }
            let mut responses = vec![Ok(WireResponse::new(200, status_body_for(scope.account().as_str()).to_string().into_bytes()))];
            responses.extend((0..5).map(|_| Err(TransportFailure::Timeout)));
            let mut product = ScriptedProduct::scripted(responses);
            if role == "holder" {
                let ready = ledger.root().join("holder-ready");
                let calls = AtomicUsize::new(0);
                product.on_send(move || {
                    if calls.fetch_add(1, Ordering::SeqCst) == 4 {
                        // The fourth finalize has reached the transport, after the cursor write.
                        std::fs::write(&ready, []).unwrap();
                        let _ = std::io::Read::read(&mut std::io::stdin(), &mut [0u8]);
                    }
                });
            }
            let opener = RecordingOpener::default();
            let mut runtime = restart_runtime(session, product.clone(), &opener);
            runtime.ledger = Some(ledger);
            let startup = runtime.startup();
            let mut port = DesktopAccountPort::new(runtime, &startup);
            if role == "holder" {
                port.join_workers();
                panic!("holder must be terminated while its fourth finalize is in flight");
            }
            wait_for_restart(&port);
            assert!(port.view().signed_in);
            port.shutdown();
            let requests = product.requests();
            assert_eq!(requests[0].url(), "https://api.example/v1/status");
            let expected: &[usize] = match role.as_str() {
                "contender" => &[],
                "successor" => &[4, 0, 1, 2],
                _ => panic!("unexpected process completion for role {role}"),
            };
            assert_eq!(requests.len(), 1 + expected.len(), "{role}: unexpected finalize count");
            for (request, index) in requests[1..].iter().zip(expected) {
                assert_eq!(request.method(), "POST");
                assert_eq!(request.url(), format!("https://api.example/v1/operations/{}/finalize", rows[*index].record().operation.as_str()));
            }
            return;
        }

        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        struct Holder(Child);
        impl Drop for Holder {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let path = std::env::temp_dir().join(format!("intcad-settlement-process-{}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        let scratch = Scratch(path);
        let scope = session.authenticated_scope().unwrap();
        let mut ledger = FileOperationStore::open(&scratch.0).unwrap();
        let intent = SettlementIntent::Commit(BillingResult::Succeeded);
        let mut operations = std::array::from_fn::<_, 5, _>(|i| {
            let row = ledger
                .persist_intent(&scope, &TransportCorrelation::new(format!("process_backlog_{i}")), Capability::Review, EntryCategory::ReviewPanel)
                .unwrap();
            ledger.record_settlement_intent(&row.operation, intent).unwrap();
            row.operation
        });
        operations.sort();

        let child = |role: &str| {
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            cmd.args(["--exact", "account::tests::startup_settlement_lock_survives_process_contention_and_releases_on_exit"]);
            cmd.env(ROOT, &scratch.0).env(ROLE, role).env(BINDING, scope.session_binding().as_str());
            cmd
        };
        let verify_child = |role: &str| {
            let output = child(role).output().unwrap();
            assert!(output.status.success(), "{role}: {}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
            assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"), "{role}: child test did not run");
        };
        let mut holder = Holder(child("holder").stdin(Stdio::piped()).spawn().unwrap());
        wait_until("holder process enters its fourth finalize", || scratch.0.join("holder-ready").is_file());
        assert_eq!(ledger.settlement_cursor(&scope).as_ref(), Some(&operations[3]));
        verify_child("contender");
        assert_eq!(ledger.settlement_cursor(&scope).as_ref(), Some(&operations[3]), "contender must not modify the persisted cursor");

        // Exit without unwinding: the kernel must release the lock, not a Rust cleanup hook.
        holder.0.kill().unwrap();
        assert!(!holder.0.wait().unwrap().success());
        verify_child("successor");
        assert_eq!(ledger.settlement_cursor(&scope).as_ref(), Some(&operations[2]));
        for operation in &operations {
            assert_eq!(ledger.load(operation).unwrap().unwrap().status, OperationStatus::Held);
            assert_eq!(ledger.settlement_intent(operation).unwrap(), Some(intent));
        }
    }

    #[test]
    fn switching_accounts_during_startup_finalize_discards_the_receipt_and_stops_recovery() {
        use intcad_entitlement::TransportCorrelation;

        let path = std::env::temp_dir().join(format!("intcad-startup-finalize-switch-{}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let scratch = Scratch(path);
        let store = TestStore::default();
        let mut session = activate_session(&store);
        let scope = session.authenticated_scope().unwrap();
        let mut ledger = FileOperationStore::open(&scratch.0).unwrap();
        let intent = SettlementIntent::Commit(BillingResult::Succeeded);
        let mut operations = ["settlement_switch_a", "settlement_switch_b"].map(|correlation| {
            let row = ledger.persist_intent(&scope, &TransportCorrelation::new(correlation), Capability::Review, EntryCategory::ReviewPanel).unwrap();
            ledger.record_settlement_intent(&row.operation, intent).unwrap();
            CredentialHandoff::settlement_credential(&mut session, &row.operation, Secret::new("fixture_settlement")).unwrap();
            row.operation
        });
        // Startup inventories rows in operation-ID order.
        operations.sort();
        let [first, second] = &operations;
        drop(ledger);
        drop(session);

        let receipt = |operation: &OperationId| {
            Ok(WireResponse::new(
                200,
                json!({
                    "operation_id": operation.as_str(), "state":"CHARGED", "result":"SUCCEEDED", "terminal":true,
                    "finalized_at":"2026-01-01T00:00:30Z", "settlement_deadline":"2026-01-01T00:11:00Z"
                })
                .to_string()
                .into_bytes(),
            ))
        };
        let mut product = ScriptedProduct::scripted(vec![
            Ok(WireResponse::new(200, status_body_for(scope.account().as_str()).to_string().into_bytes())),
            receipt(first),
            receipt(second),
        ]);
        let (entered_tx, entered_rx) = channel();
        let (release_tx, release_rx) = channel();
        let release_rx = Mutex::new(release_rx);
        let sends = AtomicUsize::new(0);
        product.on_send(move || {
            if sends.fetch_add(1, Ordering::SeqCst) == 1 {
                entered_tx.send(()).unwrap();
                release_rx.lock().unwrap().recv_timeout(Duration::from_secs(5)).unwrap();
            }
        });
        let opener = RecordingOpener::default();
        let mut runtime = restart_runtime(CredentialSession::new(Box::new(store)), product.clone(), &opener);
        runtime.ledger = Some(FileOperationStore::open(&scratch.0).unwrap());
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        port.switch_account().unwrap();
        assert_eq!(port.take_lifecycle_event(), Some(LifecycleEvent::AccountSwitched));
        release_tx.send(()).unwrap();
        // Join without invoking a second cancellation via shutdown.
        port.join_workers();

        let ledger = FileOperationStore::open(&scratch.0).unwrap();
        for operation in &operations {
            assert_eq!(ledger.load(operation).unwrap().unwrap().status, OperationStatus::Held);
            assert_eq!(ledger.settlement_intent(operation).unwrap(), Some(intent));
        }
        let requests = product.requests();
        assert_eq!(requests.len(), 2, "status and the in-flight finalize only");
        assert_eq!(requests[0].url(), "https://api.example/v1/status");
        assert_eq!(requests[1].method(), "POST");
        assert_eq!(requests[1].url(), format!("https://api.example/v1/operations/{}/finalize", first.as_str()));
        assert!(!port.view().signed_in);
        assert!(opener.urls().is_empty());
    }

    #[test]
    fn a_restart_status_reply_for_another_account_is_refused_without_replay() {
        let product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, status_body_for("acct_other_0001").to_string().into_bytes()))]);
        let opener = RecordingOpener::default();
        let runtime = restart_runtime(active_session(), product.clone(), &opener);
        let startup = runtime.startup();
        assert!(startup.candidate.is_some());
        assert!(startup.restored.is_none(), "startup performs no synchronous online read");
        let port = DesktopAccountPort::new(runtime, &startup);
        wait_for_restart(&port);
        assert!(!port.view().signed_in, "a reply for another account never becomes this session");
        let requests = product.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].url(), "https://api.example/v1/status");
        assert_eq!(requests[0].method(), "GET");
        assert!(opener.urls().is_empty());
    }

    #[test]
    fn restart_status_matches_fresh_login_activation_conditions() {
        let mut unverified_email = status_body_for("acct_desktop_0001");
        unverified_email["account"]["email_verified"] = json!(false);
        unverified_email["eligible"] = json!(false);
        unverified_email["reasons"] = json!(["EMAIL_UNVERIFIED"]);

        let mut ineligible_client = status_body_for("acct_desktop_0001");
        ineligible_client["client"]["supported"] = json!(false);
        ineligible_client["eligible"] = json!(false);
        ineligible_client["reasons"] = json!(["VERSION_UNSUPPORTED"]);

        let mut wrong_protocol_version = status_body_for("acct_desktop_0001");
        wrong_protocol_version["protocol"]["version"] = json!("intcad-auth/2.0");

        let mut unsupported_protocol = status_body_for("acct_desktop_0001");
        unsupported_protocol["protocol"]["supported"] = json!(false);
        unsupported_protocol["eligible"] = json!(false);
        unsupported_protocol["reasons"] = json!(["PROTOCOL_UNSUPPORTED"]);

        for (case, body) in [
            ("unverified email", unverified_email),
            ("ineligible client", ineligible_client),
            ("wrong protocol version", wrong_protocol_version),
            ("unsupported protocol", unsupported_protocol),
        ] {
            let product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, body.to_string().into_bytes()))]);
            let opener = RecordingOpener::default();
            let runtime = restart_runtime(active_session(), product.clone(), &opener);
            let startup = runtime.startup();
            assert!(startup.candidate.is_some(), "{case}: the local pair is still a candidate");
            assert!(startup.restored.is_none(), "{case}: startup performs no synchronous online read");
            let port = DesktopAccountPort::new(runtime, &startup);
            wait_for_restart(&port);
            assert!(!port.view().signed_in, "{case}: an ineligible restart is not presented as signed in");
            if case == "ineligible client" {
                assert_eq!(
                    port.view().tool_blocked,
                    Some(RefusalCode::VersionUnsupported),
                    "{case}: a minimum-version denial becomes an upgrade prompt"
                );
            }
            assert_eq!(product.requests().len(), 1, "{case}: still one bounded status read");
            assert!(opener.urls().is_empty(), "{case}: restart opens no browser");
        }
    }

    struct RestartRefresh {
        calls: Arc<AtomicUsize>,
        invalid_grant: bool,
    }

    impl solidcraft_account_native::IdentityTransport for RestartRefresh {
        fn refresh(
            &self,
            client: &str,
            token: &Secret,
        ) -> Result<solidcraft_account_native::RefreshResponse, solidcraft_account_native::RefreshTransportError> {
            assert_eq!(client, "client_test");
            assert_eq!(token.expose_secret(), "fixture_refresh");
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self.invalid_grant {
                return Err(solidcraft_account_native::RefreshTransportError::Terminal);
            }
            Ok(solidcraft_account_native::RefreshResponse {
                access_token: Secret::new("rotated_bearer"),
                refresh_token: Secret::new("rotated_refresh"),
                provider_account_id: "provider_account".to_owned(),
                expires_in: Some(Duration::from_secs(300)),
                email: None,
            })
        }
    }

    fn restart_with_refresh(product: ScriptedProduct, invalid_grant: bool) -> (DesktopAccountPort, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let mut runtime = restart_runtime(active_session(), product.clone(), &RecordingOpener::default());
        let identity = identity_fixture_with(
            runtime.config.as_ref().unwrap(),
            &TestStore::default(),
            runtime.identity_root.as_ref().unwrap(),
            product,
            Box::new(RestartRefresh { calls: calls.clone(), invalid_grant }),
        );
        seed_identity(&identity, &runtime.authenticated_scope().unwrap(), WireCredentials::product_session(&runtime.credentials).unwrap());
        runtime.identity = Some(identity);
        runtime.restart_transport = Some(Arc::new(|| Box::new(ScriptedProduct::default())));
        let startup = runtime.startup();
        (DesktopAccountPort::new(runtime, &startup), calls)
    }

    #[test]
    fn restart_rejected_token_refreshes_once_and_verifies_before_authority() {
        let product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(401, Vec::new())), ok_status("acct_desktop_0001")]);
        let (mut port, calls) = restart_with_refresh(product.clone(), false);
        wait_for_restart(&port);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(RESTART_STATUS_TIMEOUT > PRODUCT_REQUEST_TIMEOUT * 3);
        assert!(port.take_commit_authority().is_none());
        assert!(port.poll().unwrap().signed_in);
        assert_eq!(product.requests().len(), 2);
        assert_eq!(product.requests()[1].header("Authorization"), Some("Bearer rotated_bearer"));
        assert!(port.take_commit_authority().is_some());
        assert!(port.take_commit_authority().is_none());
        port.shutdown();
    }

    #[test]
    fn restart_rejected_replacement_does_not_refresh_again() {
        let product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(401, "")), Ok(WireResponse::new(401, ""))]);
        let (mut port, calls) = restart_with_refresh(product.clone(), false);
        wait_for_restart(&port);
        assert!(!port.poll().unwrap().signed_in);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(product.requests().len(), 2);
        assert!(port.take_commit_authority().is_none());
        port.shutdown();
    }

    #[test]
    fn manual_restore_verifies_a_rotated_bearer_in_one_press() {
        let product = ScriptedProduct::scripted(vec![Err(TransportFailure::Timeout), Ok(WireResponse::new(401, "")), ok_status("acct_desktop_0001")]);
        let (mut port, calls) = restart_with_refresh(product.clone(), false);
        wait_for_restart(&port);
        assert!(port.poll().unwrap().sign_in_state.recovering());
        port.refresh_status().unwrap();
        wait_for_restart(&port);
        assert!(port.take_commit_authority().is_none());
        assert!(port.poll().unwrap().signed_in);
        assert_eq!(product.requests().len(), 3);
        assert_eq!(product.requests()[2].header("Authorization"), Some("Bearer rotated_bearer"));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(port.take_commit_authority().is_some());
        assert!(port.take_commit_authority().is_none());
        port.shutdown();
    }

    #[test]
    fn restart_rejected_token_with_invalid_grant_expires_identity() {
        let product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(401, r#"{"error":{"code":"AUTH_REQUIRED"}}"#))]);
        let (mut port, calls) = restart_with_refresh(product.clone(), true);
        wait_for_restart(&port);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(port.poll().unwrap().sign_out_pending);
        wait_for_cleanup(&port);
        assert_eq!(port.poll().unwrap().sign_in_state, SignInState::IdentityExpired);
        assert!(port.take_commit_authority().is_none());
        assert_eq!(product.requests().len(), 1);
        port.shutdown();
    }

    #[derive(Clone)]
    struct RestoreClock(Arc<std::sync::atomic::AtomicU64>);

    impl solidcraft_account_native::IdentityClock for RestoreClock {
        fn now_unix_seconds(&self) -> u64 {
            self.0.load(Ordering::SeqCst)
        }
        fn monotonic_now(&self) -> Duration {
            Duration::from_secs(self.now_unix_seconds())
        }
    }

    fn clocked_runtime(
        product: ScriptedProduct,
        transport: Box<dyn solidcraft_account_native::IdentityTransport>,
        clock: RestoreClock,
        ttl: u64,
    ) -> AccountRuntime {
        let mut runtime = restart_runtime(active_session(), product.clone(), &RecordingOpener::default());
        let identity = identity_fixture_with_clock(
            runtime.config.as_ref().unwrap(), &TestStore::default(), runtime.identity_root.as_ref().unwrap(), product, transport, Box::new(clock),
        );
        let scope = runtime.authenticated_scope().unwrap();
        identity.adopt_verified_login(
            "provider_account", scope.account().as_str(), WireCredentials::product_session(&runtime.credentials).unwrap(),
            Secret::new("fixture_refresh"), 1000, 1000 + ttl, scope.session_binding().as_str(), None,
        ).unwrap();
        runtime.identity = Some(identity);
        runtime.restart_transport = Some(Arc::new(|| Box::new(ScriptedProduct::default())));
        runtime
    }

    #[test]
    fn refresh_lifetime_includes_time_in_transit() {
        let now = Arc::new(std::sync::atomic::AtomicU64::new(1100));
        let (entered, started) = channel();
        let (finish, release) = channel();
        let runtime = clocked_runtime(
            ScriptedProduct::scripted(vec![ok_status("acct_desktop_0001")]),
            Box::new(GatedRefresh { entered, release: Mutex::new(release) }), RestoreClock(now.clone()), 60,
        );
        let identity = runtime.identity.clone().unwrap();
        let worker = std::thread::spawn(move || identity.ensure(IdentityTrigger::Background, RESTART_STATUS_TIMEOUT));
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        now.fetch_add(4, Ordering::SeqCst);
        finish.send(()).unwrap();
        assert_eq!(worker.join().unwrap().unwrap().expires_at_unix_seconds(), 1100 + 600);
    }

    #[test]
    fn legacy_expiry_is_capped_in_leases_and_active_status() {
        let clock = RestoreClock(Arc::new(std::sync::atomic::AtomicU64::new(1100)));
        let runtime = clocked_runtime(ScriptedProduct::default(), Box::new(FixtureRefresh), clock, 21900);
        let identity = runtime.identity.as_ref().unwrap();
        let lease = identity.ensure(IdentityTrigger::Background, RESTART_STATUS_TIMEOUT).unwrap();
        let IdentityStatus::Active { expires_at_unix, .. } = identity.status() else { panic!("expected active status") };
        assert_eq!((lease.expires_at_unix_seconds(), expires_at_unix), (4600, 4600));
    }

    #[test]
    fn startup_cooldown_waits_for_the_journal_without_spending_restore_failures() {
        let mut replies = vec![Err(TransportFailure::Timeout); 12];
        replies.push(ok_status("acct_desktop_0001"));
        let product = ScriptedProduct::scripted(replies);
        let now = Arc::new(std::sync::atomic::AtomicU64::new(1000));
        let runtime = clocked_runtime(product.clone(), Box::new(FixtureRefresh), RestoreClock(now.clone()), 600);
        // Seed the real journal through four failed batches, ending at cooldown step 3.
        for cooldown in [5, 10, 20, 60] {
            for gap in [5, 5, cooldown] {
                assert!(runtime.identity.as_ref().unwrap().ensure(IdentityTrigger::Resume, RESTART_STATUS_TIMEOUT).is_err());
                now.fetch_add(gap, Ordering::SeqCst);
            }
        }
        now.fetch_sub(17, Ordering::SeqCst);
        assert_eq!(product.requests().len(), 12);
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        for remaining in [17, 12, 7] {
            wait_for_restart(&port);
            let before = Instant::now();
            assert!(port.poll().unwrap().sign_in_state.recovering());
            assert_eq!(product.requests().len(), 12);
            assert_eq!(port.restore.as_ref().unwrap().failures, 0);
            assert!(port.next_identity_poll >= before + Duration::from_secs(remaining - 1));
            assert!(port.next_identity_poll <= Instant::now() + Duration::from_secs(remaining));
            // Simulate an early wake, then the scheduled deadline.
            now.fetch_add(if remaining == 7 { 7 } else { 5 }, Ordering::SeqCst);
            port.next_identity_poll = Instant::now();
            let _ = port.poll();
        }
        wait_for_restart(&port);
        assert!(port.poll().unwrap().signed_in);
        assert_eq!(product.requests().len(), 13);
        assert!(port.take_commit_authority().is_some());
        port.shutdown();
    }

    #[test]
    fn verified_session_retries_automatically_after_three_network_failures() {
        let product = ScriptedProduct::scripted(vec![
            ok_status("acct_desktop_0001"), Err(TransportFailure::Timeout), Err(TransportFailure::Timeout),
            Err(TransportFailure::Timeout), Err(TransportFailure::Timeout), ok_status("acct_desktop_0001"),
        ]);
        let now = Arc::new(std::sync::atomic::AtomicU64::new(1000));
        let runtime = clocked_runtime(product.clone(), Box::new(FixtureRefresh), RestoreClock(now.clone()), 600);
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_for_restart(&port);
        assert!(port.poll().unwrap().signed_in);
        assert!(port.take_commit_authority().is_some());
        // A background reader invalidates the cached lease. Only the host's regular
        // polling loop retries after this; there are no user gestures.
        assert!(port.runtime.identity.as_ref().unwrap().ensure(IdentityTrigger::Resume, RESTART_STATUS_TIMEOUT).is_err());
        for count in 3..=6 {
            now.fetch_add(60, Ordering::SeqCst);
            port.next_identity_poll = Instant::now();
            let _ = port.poll();
            wait_for_restart(&port);
            let view = port.poll().unwrap();
            assert_eq!(product.requests().len(), count);
            assert_eq!(view.signed_in, count == 6);
            assert_eq!(view.sign_in_state.recovering(), count < 6);
            assert!(port.take_commit_authority().is_none());
        }
        port.shutdown();
    }

    #[test]
    fn version_denial_leaves_startup_for_upgrade_and_sign_out() {
        let product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(426, r#"{"error":{"code":"VERSION_UNSUPPORTED"}}"#))]);
        let runtime = restart_runtime(active_session(), product.clone(), &RecordingOpener::default());
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_for_restart(&port);
        let view = port.poll().unwrap();
        assert_eq!(view.tool_blocked, Some(RefusalCode::VersionUnsupported));
        assert!(!view.signed_in && !view.sign_in_state.recovering());
        assert_ne!(view.sign_in_state, SignInState::RecoveryFailed);
        assert!(port.restore.is_none());
        assert!(port.take_commit_authority().is_none());
        port.next_identity_poll = Instant::now();
        let _ = port.poll();
        assert!(!port.startup_waiting());
        port.sign_out().unwrap();
        wait_for_cleanup(&port);
        assert_eq!(product.requests().len(), 1);
        port.shutdown();
    }

    #[test]
    fn manual_restore_rate_limits_consecutive_presses_across_clones() {
        let product = ScriptedProduct::scripted(vec![Err(TransportFailure::Timeout), ok_status("acct_desktop_0001")]);
        let now = Arc::new(std::sync::atomic::AtomicU64::new(1000));
        let runtime = clocked_runtime(product.clone(), Box::new(FixtureRefresh), RestoreClock(now.clone()), 600);
        let identity = runtime.identity.as_ref().unwrap();
        assert!(identity.recheck_status(RESTART_STATUS_TIMEOUT).is_err());
        now.fetch_add(1, Ordering::SeqCst);
        assert_eq!(identity.clone().recheck_status(RESTART_STATUS_TIMEOUT).unwrap_err(), IdentityError::Throttled(Duration::from_secs(1)));
        assert_eq!(product.requests().len(), 1);
        now.fetch_add(1, Ordering::SeqCst);
        assert!(identity.recheck_status(RESTART_STATUS_TIMEOUT).is_ok());
        assert_eq!(product.requests().len(), 2);
    }

    #[test]
    fn repeated_restore_failures_stop_and_manual_retry_gets_one_status_during_cooldown() {
        for timeout in [true, false] {
            let failure = || if timeout { Err(TransportFailure::Timeout) } else { Ok(WireResponse::new(503, "")) };
            let product = ScriptedProduct::scripted(vec![failure(), failure(), failure(), failure(), ok_status("acct_desktop_0001")]);
            let store = TestStore::default();
            let mut runtime = restart_runtime(active_session(), product.clone(), &RecordingOpener::default());
            let config = runtime.config.as_ref().unwrap();
            let root = runtime.identity_root.as_ref().unwrap();
            let now = Arc::new(std::sync::atomic::AtomicU64::new(unix_seconds() + 1));
            let identity = identity_fixture_with_clock(
                config, &store, root, product.clone(), Box::new(FixtureRefresh), Box::new(RestoreClock(now.clone())),
            );
            seed_identity(&identity, &runtime.authenticated_scope().unwrap(), WireCredentials::product_session(&runtime.credentials).unwrap());
            runtime.identity = Some(identity);
            runtime.restart_transport = Some(Arc::new(|| Box::new(ScriptedProduct::default())));
            let startup = runtime.startup();
            let mut port = DesktopAccountPort::new(runtime, &startup);
            for count in 1..=3 {
                if count > 1 {
                    now.fetch_add(5, Ordering::SeqCst);
                    port.next_identity_poll = Instant::now();
                    let _ = port.poll();
                }
                wait_for_restart(&port);
                let view = port.poll().unwrap();
                assert_eq!(product.requests().len(), count);
                assert_eq!(view.sign_in_state.recovering(), count < 3, "restore must stop after a failed status batch");
                if count == 3 {
                    assert_eq!(view.sign_in_state, SignInState::RecoveryFailed);
                }
                assert!(!view.signed_in && !view.sign_in_visible);
                assert!(port.take_commit_authority().is_none());
            }
            assert!(!port.runtime.identity_ready.load(Ordering::Acquire));
            assert!(port.identity_binding.is_some());
            assert!(port.runtime.startup().candidate.is_some(), "the saved login must survive");
            assert!(store.get(&identity_refresh_key(port.runtime.config.as_ref().unwrap())).unwrap().is_some());
            assert_eq!(poll_repaint_after(&port.view()), None);
            port.next_identity_poll = Instant::now();
            let _ = port.poll();
            assert!(!port.startup_waiting());
            assert_eq!(product.requests().len(), 3);

            // No clock advance: the last automatic request exhausted the batch.
            assert!(port.refresh_status().unwrap().sign_in_state.recovering());
            wait_for_restart(&port);
            assert_eq!(port.poll().unwrap().sign_in_state, SignInState::RecoveryFailed);
            assert_eq!(product.requests().len(), 4);
            assert!(port.take_commit_authority().is_none());
            port.next_identity_poll = Instant::now();
            let _ = port.poll();
            assert!(!port.startup_waiting());
            now.fetch_add(2, Ordering::SeqCst);
            port.refresh_status().unwrap();
            wait_for_restart(&port);
            assert!(port.poll().unwrap().signed_in);
            assert_eq!(product.requests().len(), 5);
            assert!(port.take_commit_authority().is_some());
            port.shutdown();
        }
    }

    #[test]
    fn restart_status_timeout_and_refusal_leave_the_candidate_closed() {
        for response in [
            Err(TransportFailure::Timeout),
            Err(TransportFailure::Network),
            Ok(WireResponse::new(403, r#"{"error":{"code":"ACCOUNT_DISABLED"}}"#)),
            Ok(WireResponse::new(503, Vec::new())),
        ] {
            let product = ScriptedProduct::scripted(vec![response]);
            let opener = RecordingOpener::default();
            let runtime = restart_runtime(active_session(), product.clone(), &opener);
            let startup = runtime.startup();
            assert!(startup.candidate.is_some());
            assert!(startup.restored.is_none(), "startup performs no synchronous online read");
            let mut port = DesktopAccountPort::new(runtime, &startup);
            wait_for_restart(&port);
            assert!(port.poll().unwrap().sign_in_state.recovering());
            assert!(!port.view().signed_in, "an unavailable or refused status never promotes presentation");
            assert!(port.take_commit_authority().is_none(), "failed Resume must not install authority");
            assert_eq!(product.requests().len(), 1, "one bounded attempt, no retry or replay");
            assert!(opener.urls().is_empty());
        }
    }

    #[test]
    fn a_status_reply_that_arrives_after_revocation_is_stale_and_never_restores() {
        let session = active_session();
        let stale = session.clone();
        let mut product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, status_body_for("acct_desktop_0001").to_string().into_bytes()))]);
        product.on_send(move || {
            stale.switch_account("account_other").unwrap();
        });
        let opener = RecordingOpener::default();
        let runtime = restart_runtime(session, product.clone(), &opener);
        let startup = runtime.startup();
        assert!(startup.candidate.is_some(), "the old pair was captured before the request");
        assert!(startup.restored.is_none(), "startup performs no synchronous online read");
        let port = DesktopAccountPort::new(runtime, &startup);
        wait_for_restart(&port);
        assert!(!port.view().signed_in, "a stale status result never promotes a signed-in view");
        assert_eq!(product.requests().len(), 1);
        assert!(opener.urls().is_empty());
    }

    #[test]
    fn a_gated_restart_check_returns_from_startup_and_a_logic_tick_before_http() {
        let (gate_tx, gate_rx) = channel();
        let gate = Arc::new(Mutex::new(gate_rx));
        let entered = Arc::new(AtomicUsize::new(0));
        let mut product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, status_body_for("acct_desktop_0001").to_string().into_bytes()))]);
        let worker_entered = Arc::clone(&entered);
        let worker_gate = Arc::clone(&gate);
        let sends = AtomicUsize::new(0);
        product.on_send(move || {
            worker_entered.fetch_add(1, Ordering::SeqCst);
            // Hold only the restart check; the activation credit read is allowed to finish.
            if sends.fetch_add(1, Ordering::SeqCst) == 0 {
                let _ = worker_gate.lock().unwrap().recv();
            }
        });
        let opener = RecordingOpener::default();
        let runtime = restart_runtime(active_session(), product.clone(), &opener);

        // Startup reads only local facts, so it must complete with no request sent.
        let startup = runtime.startup();
        assert!(startup.candidate.is_some());
        assert!(startup.restored.is_none());
        assert!(product.requests().is_empty(), "startup sent a request before the window existed");

        let mut app = solidcraft_ui_egui::SolveApp::new(solidcraft_engine::Session::default(), solidcraft_ui_egui::Services::default());
        install(&mut app, runtime, startup);
        wait_for_counter(&entered, 1);
        // The transport is still blocked. Both installation and this logic tick already returned.
        assert!(!poll(&mut app), "the app has no authority while the check is pending");
        assert!(!app.account.view().signed_in, "a pending check is never presented as signed in");
        assert!(app.account.startup_waiting(), "the host should wake while the bounded check runs");

        gate_tx.send(()).unwrap();
        wait_until("the gated restart authority", || poll(&mut app));
        assert_eq!(app.account.view().account_label.as_deref(), Some("acct_desktop_0001"));
        assert!(!app.account.startup_waiting(), "a finished check stops the bounded wake");
        wait_until("the activation credit read", || {
            app.account.process_actions();
            product.requests().len() == 2
        });
        app.end_controlled_session();
        app.account.shutdown();
        let requests = product.requests();
        assert_eq!(requests.len(), 2, "one restart status read plus the activation credit fetch");
        assert_eq!(requests[0].method(), "GET");
        assert_eq!(requests[0].url(), "https://api.example/v1/status");
        assert_eq!(requests[1].method(), "GET");
        assert_eq!(requests[1].url(), "https://api.example/v1/status");
        assert!(opener.urls().is_empty(), "the restart check never opens a browser");
    }

    #[test]
    fn a_retired_restart_reply_after_sign_out_is_discarded_without_replay() {
        let (gate_tx, gate_rx) = channel();
        let gate = Arc::new(Mutex::new(gate_rx));
        let entered = Arc::new(AtomicUsize::new(0));
        let mut product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, status_body_for("acct_desktop_0001").to_string().into_bytes()))]);
        let worker_entered = Arc::clone(&entered);
        let worker_gate = Arc::clone(&gate);
        product.on_send(move || {
            worker_entered.fetch_add(1, Ordering::SeqCst);
            let _ = worker_gate.lock().unwrap().recv();
        });
        let opener = RecordingOpener::default();
        let store = TestStore::default();
        let runtime = restart_runtime(activate_session(&store), product.clone(), &opener);
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);

        wait_for_counter(&entered, 1);
        assert!(!port.view().signed_in, "a pending check is never presented as signed in");
        port.sign_out().unwrap();
        wait_for_cleanup(&port);
        gate_tx.send(()).unwrap();
        wait_for_restart_workers(&mut port);
        port.shutdown();
        assert!(!port.view().signed_in, "a reply for the retired pair is discarded");
        assert!(port.runtime.credentials.authenticated_scope().is_none(), "the sign-out pair stays gone");
        assert_eq!(product.requests().len(), 1, "the in-flight request is never replayed");
        assert_eq!(product.requests()[0].method(), "GET");
        assert!(opener.urls().is_empty());
    }

    #[test]
    fn explicit_sign_in_cannot_replace_credentials_during_restart_check() {
        let (gate_tx, gate_rx) = channel();
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        let mut product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, status_body_for("acct_desktop_0001").to_string().into_bytes()))]);
        let entered = Arc::new(AtomicUsize::new(0));
        let observed = entered.clone();
        let gate_rx = Mutex::new(gate_rx);
        product.on_send(move || {
            observed.fetch_add(1, Ordering::SeqCst);
            gate_rx.lock().unwrap().recv_timeout(Duration::from_secs(5)).unwrap();
        });
        let opener = RecordingOpener::default();
        let runtime = harness_runtime(active_session(), device.clone(), product.clone(), Arc::new(VirtualTiming::default()), &opener);
        seed_identity(runtime.identity.as_ref().unwrap(), &runtime.authenticated_scope().unwrap(), Secret::new("fixture_bearer"));
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);

        wait_for_counter(&entered, 1);
        assert_eq!(port.sign_in().unwrap_err().code, RefusalCode::AuthUnavailable);
        assert!(port.startup_waiting(), "sign-in must not retire the old check");
        assert!(device.requests().is_empty());

        gate_tx.send(()).unwrap();
        wait_for_restart(&port);
        assert_eq!(port.view().account_label.as_deref(), Some("acct_desktop_0001"));
        port.shutdown();
        assert_eq!(product.requests().len(), 1, "only the original status read is allowed");
        assert!(opener.urls().is_empty());
    }

    #[test]
    fn a_retired_restart_reply_after_switch_is_discarded_without_replay() {
        assert_late_restore_is_discarded(false);
    }

    #[test]
    fn a_stalled_restore_times_out_without_erasing_identity_or_replacing_an_explicit_login() {
        assert_late_restore_is_discarded(true);
    }

    fn assert_late_restore_is_discarded(time_out: bool) {
        let (gate_tx, gate_rx) = channel();
        let gate = Arc::new(Mutex::new(gate_rx));
        let entered = Arc::new(AtomicUsize::new(0));
        let mut product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, status_body_for("acct_desktop_0001").to_string().into_bytes()))]);
        let worker_entered = Arc::clone(&entered);
        let worker_gate = Arc::clone(&gate);
        product.on_send(move || {
            worker_entered.fetch_add(1, Ordering::SeqCst);
            let _ = worker_gate.lock().unwrap().recv();
        });
        let opener = RecordingOpener::default();
        let store = TestStore::default();
        let mut runtime = restart_runtime(activate_session(&store), product.clone(), &opener);
        // Keep the new login's credit fetch separate from the gated restart request.
        runtime.restart_transport = Some(Arc::new(|| Box::new(ScriptedProduct::default())));
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        (port.runner, _) = test_runner(ScriptedDeviceTransport::default(), ScriptedExchange::accepting());

        wait_for_counter(&entered, 1);
        assert!(!port.view().signed_in);
        if time_out {
            port.restore.as_mut().unwrap().started = Instant::now() - Duration::from_secs(30);
            assert_eq!(port.poll().unwrap().sign_in_state, SignInState::RecoveryFailed);
            assert!(!port.startup_waiting());
            assert!(port.take_commit_authority().is_none());
            assert_eq!(port.runtime.authenticated_scope(), startup.candidate);
            port.sign_in().unwrap();
        } else {
            port.switch_account().unwrap();
            wait_for_cleanup(&port);
        }
        wait_for_login(&mut port, true);
        let next = port.runtime.authenticated_scope().unwrap();
        assert_ne!(Some(&next), startup.candidate.as_ref());
        gate_tx.send(()).unwrap();
        wait_for_restart_workers(&mut port);
        let _ = port.poll();
        assert_eq!(port.view().account_label.as_deref(), Some(next.account().as_str()));
        assert_eq!(port.runtime.authenticated_scope().as_ref(), Some(&next));
        assert_eq!(port.take_commit_authority().map(|authority| authority.0), Some(next));
        assert!(port.verified_restart_account().is_none(), "a reply for the switched-away pair is discarded");
        assert_eq!(product.requests().len(), 1, "the in-flight request is never replayed");
        assert!(opener.urls().is_empty());
        port.shutdown();
    }

    #[test]
    fn retired_restart_workers_are_capped_even_when_a_transport_stalls() {
        let (entered, started) = channel();
        let (finish, release) = channel::<()>();
        let release = Mutex::new(release);
        let mut product = ScriptedProduct::scripted(vec![Err(TransportFailure::Timeout)]);
        product.on_send(move || {
            let _ = entered.send(());
            let _ = release.lock().unwrap().recv_timeout(Duration::from_secs(5));
        });
        let runtime = restart_runtime(active_session(), product.clone(), &RecordingOpener::default());
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        // Use independent lifecycle locks so each worker is inside the transport
        // before retirement, rather than racing cancellation at thread startup.
        let mut journals = Vec::new();
        for count in 1..=4 {
            port.restore.as_mut().unwrap().started = Instant::now() - RESTORE_BUDGET;
            assert_eq!(port.poll().unwrap().sign_in_state, SignInState::RecoveryFailed);
            let next = restart_runtime(port.runtime.credentials.clone(), product.clone(), &RecordingOpener::default());
            journals.push(next._identity_scratch);
            port.runtime.identity = next.identity;
            port.refresh_status().unwrap();
            assert_eq!(port.startup_waiting(), count < 4, "a fifth blocked worker must not start");
            if count < 4 {
                started.recv_timeout(Duration::from_secs(5)).unwrap();
            }
        }
        assert_eq!(port.view().sign_in_state, SignInState::RecoveryFailed);
        assert!(port.take_commit_authority().is_none());
        drop(finish);
        wait_for_restart_workers(&mut port);
        port.refresh_status().unwrap();
        wait_for_restart(&port);
        assert_eq!(product.requests().len(), 5, "once a slot is free the user can retry");
        port.shutdown();
    }

    fn assert_saved_startup(store: TestStore, root: &IdentityScratch, expected_authorization: &str) {
        // No cached lease or seeded login. FixtureRefresh panics on any refresh.
        let config = test_config();
        let product = ScriptedProduct::scripted(vec![ok_status("acct_desktop_0001")]);
        let identity = identity_fixture(&config, &store, &root.0, product.clone());
        let mut runtime = AccountRuntime::new(CredentialSession::new(Box::new(store)), None, Some(config));
        runtime.identity_root = Some(root.0.clone());
        runtime.identity = Some(identity);
        runtime.restart_transport = Some(Arc::new(|| Box::new(ScriptedProduct::default())));
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_for_restart(&port);
        assert!(port.poll().unwrap().signed_in);
        assert_eq!(product.requests().len(), 1);
        assert_eq!(product.requests()[0].header("Authorization"), Some(expected_authorization));
        assert!(port.take_commit_authority().is_some());
        port.shutdown();
    }

    #[test]
    fn cancelled_restart_does_not_start_status_after_a_blocked_keychain_read() {
        let store = TestStore::default();
        let product = ScriptedProduct::scripted(vec![ok_status("acct_desktop_0001")]);
        let runtime = fixture_runtime(activate_session(&store), test_config(), &store, product.clone());
        seed_identity(runtime.identity.as_ref().unwrap(), &runtime.authenticated_scope().unwrap(), Secret::new("fixture_bearer"));
        let startup = runtime.startup();
        let (finish, release) = channel();
        store.block_next_get(release);
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_for_counter(&store.get_waiting, 1);
        port.cancel_restart();
        finish.send(()).unwrap();
        wait_for_restart_workers(&mut port);
        assert!(product.requests().is_empty(), "a cancelled check sent its initial status");
    }

    #[test]
    fn shutdown_during_status_rejection_keeps_the_original_pair_without_refreshing() {
        let store = TestStore::default();
        let root = IdentityScratch::new();
        let config = test_config();
        let session = activate_session(&store);
        let calls = Arc::new(AtomicUsize::new(0));
        let (entered, started) = channel();
        let (finish, release) = channel();
        let gate = Mutex::new(Some(release));
        let mut product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(401, "")), ok_status("acct_desktop_0001")]);
        product.on_send(move || {
            if let Some(release) = gate.lock().unwrap().take() {
                entered.send(()).unwrap();
                release.recv_timeout(Duration::from_secs(5)).unwrap();
            }
        });
        let identity = identity_fixture_with(
            &config, &store, &root.0, product.clone(), Box::new(RestartRefresh { calls: calls.clone(), invalid_grant: false }),
        );
        seed_identity(&identity, &session.authenticated_scope().unwrap(), WireCredentials::product_session(&session).unwrap());
        let mut runtime = AccountRuntime::new(session, None, Some(config.clone()));
        runtime.identity_root = Some(root.0.clone());
        runtime.identity = Some(identity);
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        port.on_restart_wait = Some(finish);
        port.shutdown();
        assert_eq!(calls.load(Ordering::SeqCst), 0, "a late 401 started a new refresh");
        assert_eq!(product.requests().len(), 1);
        assert!(port.take_commit_authority().is_none());
        drop(port);
        assert_eq!(store.get(&identity_refresh_key(&config)).unwrap().as_deref(), Some("fixture_refresh"));
        assert_saved_startup(store, &root, "Bearer product_session_test_0000000000");
    }

    #[test]
    fn shutdown_preserves_an_in_flight_rotation_for_the_next_startup() {
        let store = TestStore::default();
        let root = IdentityScratch::new();
        let config = test_config();
        let session = activate_session(&store);
        let product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(401, "")), ok_status("acct_desktop_0001")]);
        let (entered, started) = channel();
        let (finish, release) = channel();
        let identity = identity_fixture_with(
            &config, &store, &root.0, product.clone(), Box::new(GatedRefresh { entered, release: Mutex::new(release) }),
        );
        seed_identity(&identity, &session.authenticated_scope().unwrap(), WireCredentials::product_session(&session).unwrap());
        let mut runtime = AccountRuntime::new(session, None, Some(config.clone()));
        runtime.identity_root = Some(root.0.clone());
        runtime.identity = Some(identity);
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        // Only the shutdown wait loop can release the in-flight response.
        port.on_restart_wait = Some(finish);
        port.shutdown();
        let key = format!("identity/{}/session/2/refresh", fixture_domain(&config).storage_key());
        assert_eq!(store.get(&key).unwrap().as_deref(), Some("rotated_refresh"));
        assert_eq!(product.requests().len(), 1, "shutdown must defer replacement verification");
        assert!(port.take_commit_authority().is_none());
        drop(port);
        assert_saved_startup(store, &root, "Bearer rotated_bearer");
    }

    #[test]
    fn shutdown_bounds_the_wait_for_a_current_restart_stalled_in_the_keychain() {
        let store = TestStore::default();
        let session = activate_session(&store);
        let runtime = fixture_runtime(session, test_config(), &store, ScriptedProduct::default());
        seed_identity(runtime.identity.as_ref().unwrap(), &runtime.authenticated_scope().unwrap(), Secret::new("fixture_bearer"));
        let startup = runtime.startup();
        let (finish, release) = channel();
        store.block_next_get(release);
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_for_counter(&store.get_waiting, 1);
        let (done, returned) = channel();
        std::thread::scope(|scope| {
            let before = Instant::now();
            scope.spawn(|| {
                port.shutdown();
                let _ = done.send(());
            });
            let result = returned.recv_timeout(Duration::from_secs(12));
            let elapsed = before.elapsed();
            finish.send(()).unwrap();
            assert!(result.is_ok(), "a stalled keychain held up exit");
            assert!(elapsed >= Duration::from_secs(5), "the current worker was detached immediately");
        });
        assert!(port.take_commit_authority().is_none());
    }

    #[test]
    fn shutdown_does_not_join_a_retired_stalled_restart() {
        let (entered, started) = channel();
        let (finish, release) = channel();
        let release = Mutex::new(release);
        let mut product = ScriptedProduct::scripted(vec![ok_status("acct_desktop_0001")]);
        product.on_send(move || {
            entered.send(()).unwrap();
            let _ = release.lock().unwrap().recv_timeout(Duration::from_secs(2));
        });
        let runtime = restart_runtime(active_session(), product, &RecordingOpener::default());
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        port.restore.as_mut().unwrap().started = Instant::now() - RESTORE_BUDGET;
        assert_eq!(port.poll().unwrap().sign_in_state, SignInState::RecoveryFailed);
        // A subsequent check can finish and be reaped while the older one is
        // still stalled. The last remaining handle is not necessarily current.
        let current = verified_restart_runtime(port.runtime.credentials.clone());
        port.runtime.identity = current.identity.clone();
        port.refresh_status().unwrap();
        wait_for_restart(&port);
        wait_until("only the retired worker remains", || {
            port.reap_workers();
            port.restart_workers.len() == 1
        });
        let before = Instant::now();
        port.shutdown();
        assert!(before.elapsed() < Duration::from_secs(1), "shutdown waited for a retired transport");
        finish.send(()).unwrap();
        assert!(port.take_commit_authority().is_none());
    }

    #[test]
    fn retiring_a_restart_check_marks_done_immediately_and_drops_the_late_reply() {
        let (gate_tx, gate_rx) = channel();
        let gate = Arc::new(Mutex::new(gate_rx));
        let entered = Arc::new(AtomicUsize::new(0));
        let mut product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, status_body_for("acct_desktop_0001").to_string().into_bytes()))]);
        let worker_entered = Arc::clone(&entered);
        let worker_gate = Arc::clone(&gate);
        product.on_send(move || {
            worker_entered.fetch_add(1, Ordering::SeqCst);
            let _ = worker_gate.lock().unwrap().recv();
        });
        let opener = RecordingOpener::default();
        let runtime = restart_runtime(active_session(), product.clone(), &opener);
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);

        wait_for_counter(&entered, 1);
        assert!(port.startup_waiting());
        // Retirement closes the result reader without waiting for the worker.
        port.cancel_restart();
        assert!(!port.startup_waiting(), "retirement marks shared done immediately");
        gate_tx.send(()).unwrap();
        wait_for_restart_workers(&mut port);
        port.shutdown();
        assert!(port.verified_restart_account().is_none(), "the late reply is dropped");
        assert!(!port.view().signed_in);
        assert_eq!(product.requests().len(), 1);
        assert!(opener.urls().is_empty());
    }

    #[test]
    fn an_active_memory_session_is_never_restored_across_processes() {
        let memory = MemorySession::default();
        let mut session = CredentialSession::new(Box::new(memory.clone()));
        session.complete_provider_login("provider_account", "provider_token").unwrap();
        session.activate_product_session(&TestExchange).unwrap();
        CredentialHandoff::installation_credential(&mut session, "installation_memory", Secret::new("installation_credential")).unwrap();
        assert!(session.authenticated_scope().is_some(), "the in-memory session is usable now");

        let restarted = AccountRuntime::with_session(CredentialSession::new(Box::new(memory)));
        let startup = restarted.startup();
        assert!(!startup.secure_store, "memory is not a secure store");
        assert!(startup.candidate.is_none());
        assert!(startup.restored.is_none(), "an in-memory session must not survive a restart");
    }

    #[test]
    fn failed_delete_keeps_a_durable_tombstone_and_restart_fails_closed() {
        let store = TestStore::default();
        let session = activate_session(&store);
        assert!(session.authenticated_scope().is_some());
        store.fail_delete.store(true, Ordering::SeqCst);
        assert_eq!(session.sign_out().unwrap_err().code, CredentialErrorCode::Unavailable);
        assert!(session.logout_pending().unwrap(), "the tombstone was written before the failed delete");

        let restarted = AccountRuntime::with_session(CredentialSession::new(Box::new(store.clone())));
        let startup = restarted.startup();
        assert!(startup.logout_pending(), "startup sees the unconfirmed sign-out");
        assert_eq!(startup.logout, StartupLogout::ReadableTombstone);
        assert!(startup.candidate.is_none());
        assert!(startup.restored.is_none());

        // Once the inert store is healthy, the marker still suppresses restore until a reviewed
        // sign-in path clears it.
        store.fail_delete.store(false, Ordering::SeqCst);
        let startup = AccountRuntime::with_session(CredentialSession::new(Box::new(store))).startup();
        assert!(startup.logout_pending());
        assert!(startup.candidate.is_none());
        assert!(startup.restored.is_none());
    }

    #[test]
    fn an_unreadable_sign_out_marker_fails_startup_closed() {
        let store = TestStore::default();
        let session = activate_session(&store);
        assert!(session.authenticated_scope().is_some());
        store.fail_get.store(true, Ordering::SeqCst);
        let runtime = AccountRuntime::with_session(CredentialSession::new(Box::new(store)));
        let startup = runtime.startup();
        assert!(startup.logout_pending(), "an unreadable safety marker is treated as unsafe");
        assert_eq!(startup.logout, StartupLogout::Unreadable);
        assert!(startup.restored.is_none());
        let mut port = DesktopAccountPort::new(runtime, &startup);
        let view = port.view();
        assert!(!view.sign_out_recovery, "unreadable storage must not expose recovery");
        assert!(!view.sign_in_visible, "unreadable storage must stay closed");
        assert!(port.sign_out().is_err(), "no write may be attempted when storage is unreadable");
        assert!(port.cancel_sign_in().is_err(), "a stray cancellation must not reveal sign-in");
        assert_eq!(port.view(), view);
    }

    #[test]
    fn a_failed_store_probe_refuses_sign_out_and_switch_without_mutating_storage() {
        let store = TestStore::default();
        let session = activate_session(&store);
        store.fail_delete.store(true, Ordering::SeqCst);
        assert_eq!(session.sign_out().unwrap_err().code, CredentialErrorCode::Unavailable);
        assert!(session.logout_pending().unwrap(), "a readable marker remains");
        store.fail_delete.store(false, Ordering::SeqCst);
        // The probe failed: storage is usable for reads, but this process may not write or spawn.
        store.set_persistent(false);

        let entries = store.entries.lock().unwrap().clone();
        let mutations = store.mutation_count();
        for (action, revoke) in [
            (LifecycleEvent::SignedOut, DesktopAccountPort::sign_out as fn(&mut DesktopAccountPort) -> Result<(), Refusal>),
            (LifecycleEvent::AccountSwitched, DesktopAccountPort::switch_account),
        ] {
            let runtime = AccountRuntime::with_session(CredentialSession::new(Box::new(store.clone())));
            let startup = runtime.startup();
            assert!(!startup.secure_store, "the failed probe is visible at startup");
            assert_eq!(startup.logout, StartupLogout::ReadableTombstone, "the marker is still readable");
            let mut port = DesktopAccountPort::new(runtime, &startup);
            assert!(!port.view().sign_out_recovery, "a failed probe must not offer recovery");
            assert!(!port.view().sign_in_visible, "a failed probe must not offer sign-in");
            let before = port.view().clone();
            let refused = revoke(&mut port);
            assert!(refused.is_err(), "{action:?} must fail closed without a secure store");
            assert_eq!(port.view(), before, "{action:?} changed the view");
            assert!(port.lifecycle.is_none(), "{action:?} raised a lifecycle event");
            assert!(port.workers.is_empty(), "{action:?} spawned cleanup");
            assert!(!port.runtime.credentials.is_revoked(), "{action:?} revoked authority");
            assert!(port.cleanup.lock().unwrap().pending.is_none(), "{action:?} started cleanup");
            assert_eq!(store.mutation_count(), mutations, "{action:?} wrote or deleted storage");
            assert_eq!(*store.entries.lock().unwrap(), entries, "{action:?} changed stored entries");
        }
    }

    #[test]
    fn a_readable_startup_tombstone_offers_recovery_and_clears_only_after_confirmed_cleanup() {
        let store = TestStore::default();
        let session = activate_session(&store);
        store.fail_delete.store(true, Ordering::SeqCst);
        assert_eq!(session.sign_out().unwrap_err().code, CredentialErrorCode::Unavailable);

        let runtime =
            fixture_runtime(CredentialSession::new(Box::new(store.clone())), test_config(), &TestStore::default(), ScriptedProduct::default());
        let startup = runtime.startup();
        assert_eq!(startup.logout, StartupLogout::ReadableTombstone);
        assert!(startup.restored.is_none(), "the marker suppressed identity restore");
        let mut port = DesktopAccountPort::new(runtime, &startup);
        assert!(port.view().sign_out_recovery, "a readable tombstone must offer recovery");
        assert!(!port.view().sign_in_visible, "no sign-in before the marker is cleared");
        assert!(!port.view().signed_in, "no prior identity is restored");
        assert!(port.runtime.authenticated_scope().is_none(), "no prior authority is restored");

        store.fail_delete.store(false, Ordering::SeqCst);
        port.sign_out().unwrap();
        assert!(port.view().sign_out_pending, "the recovery action starts one cleanup");
        wait_for_cleanup(&port);
        let view = port.poll().expect("the recovery cleanup is adopted once");
        assert!(!view.sign_out_recovery);
        assert!(!view.sign_out_pending);
        assert!(view.sign_in_visible, "confirmed cleanup returns to ordinary signed-out state");
        assert_eq!(port.logout, StartupLogout::Clear);
        assert!(!port.runtime.credentials.logout_pending().unwrap(), "the durable marker is gone");
        assert!(port.runtime.authenticated_scope().is_none(), "recovery never revives authority");
        port.shutdown();
    }

    #[test]
    fn poll_repaint_is_bounded_to_pending_worker_states() {
        assert_eq!(poll_repaint_after(&AccountView::signed_out()), None, "an idle window must not schedule frames");
        assert_eq!(poll_repaint_after(&signed_in_view("alice".into(), None)), Some(IDENTITY_POLL_INTERVAL));
        assert_eq!(poll_repaint_after(&AccountView { sign_in_state: SignInState::Expired, ..AccountView::signed_out() }), None);
        assert_eq!(poll_repaint_after(&AccountView { sign_in_state: SignInState::Failed, ..AccountView::signed_out() }), None);
        for state in [SignInState::Starting, SignInState::Waiting] {
            let view = AccountView { sign_in_state: state, ..AccountView::signed_out() };
            assert_eq!(poll_repaint_after(&view), Some(Duration::from_secs(1)), "{state:?} needs a bounded poll");
        }
        let pending = AccountView { sign_out_pending: true, ..AccountView::unavailable() };
        assert_eq!(poll_repaint_after(&pending), Some(Duration::from_secs(1)), "sign-out completion needs a bounded poll");
        let recovery = AccountView { sign_out_recovery: true, ..AccountView::unavailable() };
        assert_eq!(poll_repaint_after(&recovery), None, "recovery waits for a person, not a worker");
        let refreshing = AccountView { credits_refreshing: true, ..signed_in_view("alice".into(), None) };
        assert_eq!(poll_repaint_after(&refreshing), Some(Duration::from_secs(1)), "a credit refresh needs a bounded poll");
    }

    #[test]
    fn countdown_formats_minutes_and_seconds() {
        assert_eq!(countdown(Timestamp(272), 0), "4:32");
        assert_eq!(countdown(Timestamp(271), 0), "4:31");
        assert_eq!(countdown(Timestamp(3_600), 0), "60:00");
        assert_eq!(countdown(Timestamp(9), 9), "0:00", "the countdown stops at zero at expiry");
        assert_eq!(countdown(Timestamp(9), 10), "0:00", "a late tick never counts below zero");
    }

    /// A port whose view the test moves; every poll republishes the current state.
    struct MovablePort {
        view: Arc<Mutex<AccountView>>,
    }

    impl AccountPort for MovablePort {
        fn view(&self) -> AccountView {
            self.view.lock().unwrap().clone()
        }

        fn poll(&mut self) -> Option<AccountView> {
            Some(self.view())
        }

        fn refresh_status(&mut self) -> Result<AccountView, Refusal> {
            Ok(self.view())
        }

        fn sign_in(&mut self) -> Result<(), Refusal> {
            Ok(())
        }

        fn sign_out(&mut self) -> Result<(), Refusal> {
            Ok(())
        }

        fn switch_account(&mut self) -> Result<(), Refusal> {
            Ok(())
        }

        fn delete_account_guide(&self) -> DeleteAccountGuide {
            DeleteAccountGuide { help_url: "", steps: &[] }
        }

        fn begin_device_code(&self) -> Result<DeviceCode, Refusal> {
            Err(account_unavailable("no device code in this test"))
        }

        fn own_model_view(&self) -> Option<OwnModelView> {
            None
        }
    }

    fn movable_account_app() -> (SolveApp, Arc<Mutex<AccountView>>) {
        let view = Arc::new(Mutex::new(AccountView::signed_out()));
        let mut app = SolveApp::new(solidcraft_engine::Session::default(), solidcraft_ui_egui::Services::default());
        app.account = State::with_port(Box::new(MovablePort { view: view.clone() }));
        (app, view)
    }

    fn complete_sign_in(view: &mut AccountView) {
        view.signed_in = true;
        view.sign_in_visible = false;
        view.account_email = Some("name@example.com".into());
        view.available = Some(128);
        view.tool_blocked = None;
    }

    #[test]
    fn signed_in_event_fires_once() {
        let (mut app, view) = movable_account_app();
        app.account.process_actions();
        assert!(!take_signed_in_event(&mut app), "a signed-out start reports no event");
        complete_sign_in(&mut view.lock().unwrap());
        app.account.process_actions();
        assert!(app.account.view().signed_in, "the completed view is adopted");
        assert!(take_signed_in_event(&mut app), "a completed sign-in reports one event");
        assert!(!take_signed_in_event(&mut app), "the completed sign-in is reported only once");
    }

    #[test]
    fn a_persisted_provider_login_alone_never_restores_a_scope() {
        let store = TestStore::default();
        let session = CredentialSession::new(Box::new(store.clone()));
        session.complete_provider_login("provider_account", "provider_token").unwrap();
        let runtime = AccountRuntime::with_session(CredentialSession::new(Box::new(store)));
        let startup = runtime.startup();
        assert!(startup.candidate.is_none(), "a provider login alone is never a restart candidate");
        assert!(startup.restored.is_none());
    }

    #[test]
    fn sign_out_and_switch_clear_credentials_and_raise_one_lifecycle_event() {
        for (action, expected) in [(Action::SignOut, LifecycleEvent::SignedOut), (Action::SwitchAccount, LifecycleEvent::AccountSwitched)] {
            let runtime = verified_restart_runtime(active_session());
            let startup = runtime.startup();
            let mut port = DesktopAccountPort::new(runtime, &startup);
            wait_for_restart(&port);
            assert!(port.view().signed_in, "the online-verified restart is presented");
            if action == Action::SignOut {
                port.sign_out().unwrap();
            } else {
                port.switch_account().unwrap();
            }
            let first = port.view();
            assert!(first.sign_out_pending, "{action:?} must show pending before the first poll");
            assert!(!first.signed_in);
            assert!(!first.sign_in_visible);
            assert_eq!(first.account_label, None);
            assert_eq!(first.sign_out_error, None);
            wait_for_cleanup(&port);
            let confirmed = port.poll().expect("confirmed cleanup updates the pending view");
            assert!(!confirmed.sign_out_pending);
            assert!(confirmed.sign_in_visible);
            assert!(port.runtime.authenticated_scope().is_none(), "the old session binding is gone");
            assert!(!port.view().signed_in);
            assert_eq!(port.take_lifecycle_event(), Some(expected));
            assert_eq!(port.take_lifecycle_event(), None, "one sign-out raises one event");
        }
    }

    #[test]
    fn sign_out_revokes_authority_immediately_and_cleanup_runs_off_thread() {
        let store = TestStore::default();
        let (gate_tx, gate_rx) = channel();
        let runtime = AccountRuntime::with_session(activate_session(&store));
        store.block_next_delete(gate_rx);
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);

        port.sign_out().unwrap();
        assert_eq!(port.take_lifecycle_event(), Some(LifecycleEvent::SignedOut));
        assert!(!port.view().signed_in, "authority is revoked before the worker finishes");
        assert!(port.cleanup.lock().unwrap().pending.is_some(), "the worker is waiting on the inert delete");
        // The lock-free barrier is already set, so no reader can recover the old bearer or derive
        // its scope even though the worker is blocked before its first delete.
        assert!(port.runtime.credentials.is_revoked());
        assert!(WireCredentials::product_session(&port.runtime.credentials).is_none());
        assert!(WireCredentials::installation_credential(&port.runtime.credentials).is_none());
        assert!(port.runtime.authenticated_scope().is_none());

        gate_tx.send(()).unwrap();
        wait_for_cleanup(&port);
        assert!(port.cleanup.lock().unwrap().error.is_none(), "cleanup completed");
        assert!(!port.runtime.credentials.is_revoked(), "the owning generation lifted the barrier");
        port.shutdown();
        assert_eq!(port.logout, StartupLogout::Clear, "the startup gate was already clear");
    }

    #[test]
    fn a_repeated_sign_out_while_pending_is_refused_without_a_second_worker() {
        let store = TestStore::default();
        let (gate_tx, gate_rx) = channel();
        let runtime = AccountRuntime::with_session(activate_session(&store));
        store.block_next_delete(gate_rx);
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);

        port.sign_out().unwrap();
        wait_for_counter(&store.delete_waiting, 1);
        assert_eq!(port.cleanup.lock().unwrap().pending, Some(1));
        assert!(port.runtime.credentials.is_revoked());
        let attempt = port.login_attempt;
        let started = Instant::now();
        let error = port.sign_out().unwrap_err();
        assert_eq!(error.code, RefusalCode::AuthUnavailable);
        assert!(started.elapsed() < Duration::from_millis(100), "a repeated sign-out blocked on keyring IO");
        assert_eq!(port.cleanup.lock().unwrap().pending, Some(1), "a repeated sign-out started a second worker");
        assert_eq!(port.login_attempt, attempt, "refusing an action must not advance the login fence");
        assert_eq!(port.take_lifecycle_event(), Some(LifecycleEvent::SignedOut), "one sign-out raises one event");
        assert_eq!(port.take_lifecycle_event(), None);

        gate_tx.send(()).unwrap();
        wait_for_cleanup(&port);
        assert!(port.cleanup.lock().unwrap().error.is_none());
        assert!(!port.runtime.credentials.is_revoked(), "the owning generation lifts the barrier");
        port.shutdown();
    }

    #[test]
    fn shutdown_waits_for_a_blocked_promotion_and_accepts_the_serialized_commit() {
        let store = TestStore::default();
        let browser = RecordingBrowser::default();
        let exchange = ScriptedExchange::accepting();
        let (runner, _) = test_runner(ScriptedDeviceTransport::default(), exchange);
        let (gate_tx, gate_rx) = channel();
        store.block_next_set("login/commit", gate_rx);
        let mut port = login_port(browser, runner, &store);
        port.sign_in().unwrap();
        store.wait_until_set_blocked();
        std::thread::scope(|scope| {
            let shutdown = scope.spawn(|| port.shutdown());
            std::thread::sleep(Duration::from_millis(50));
            assert!(!shutdown.is_finished(), "shutdown invalidated the generation before the promotion finished");
            gate_tx.send(()).unwrap();
            shutdown.join().unwrap();
        });
        assert!(port.runtime.credentials.product_session_active(), "the promotion that won the gate was not a valid commit");
    }

    #[test]
    fn a_failed_sign_out_marker_is_surfaced_and_retryable() {
        let store = TestStore::default();
        let runtime = AccountRuntime::with_session(activate_session(&store));
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        store.set_fail_key(Some("auth/logout_pending"));
        port.sign_out().unwrap();
        wait_for_cleanup(&port);
        let error = port.cleanup.lock().unwrap().error.clone().expect("the failed durable marker is surfaced");
        assert_eq!(error.code, RefusalCode::AuthUnavailable);
        let _ = AccountPort::poll(&mut port);
        assert_eq!(port.view().sign_out_error, Some(RefusalCode::AuthUnavailable));
        assert!(!port.view().sign_in_visible);
        assert!(port.cancel_sign_in().is_err(), "cancel cannot replace the cleanup error view");
        assert_eq!(port.view().sign_out_error, Some(RefusalCode::AuthUnavailable));
        assert!(port.runtime.credentials.is_revoked(), "the in-process authority stays revoked");
        assert!(!port.runtime.credentials.logout_pending().unwrap_or(false), "no durable tombstone is claimed");

        store.set_fail_key(None);
        port.sign_out().unwrap();
        wait_for_cleanup(&port);
        assert!(port.cleanup.lock().unwrap().error.is_none());
        assert!(!port.runtime.credentials.logout_pending().unwrap_or(true), "the retry wrote and cleared the marker");
        assert!(!port.runtime.credentials.product_session_active());
        port.shutdown();
    }

    #[test]
    fn a_reader_that_passed_the_pre_lock_check_cannot_return_authority_after_revocation() {
        let store = TestStore::default();
        let session = activate_session(&store);
        let (gate_tx, gate_rx) = channel();
        store.block_next_get(gate_rx);
        let reader_session = session.clone();
        let reader = std::thread::spawn(move || reader_session.authenticated_scope());

        wait_for_counter(&store.get_waiting, 1);
        // The reader passed the lock-free pre-check, holds the session lock and is blocked in
        // store IO. Revoke and then clear the boolean as a completed cleanup would.
        session.revoke_in_process();
        assert!(session.is_revoked());
        session.end_revocation();
        assert!(!session.is_revoked());
        gate_tx.send(()).unwrap();
        assert!(reader.join().unwrap().is_none(), "the epoch change must still invalidate the waiting reader");
    }

    #[test]
    fn sign_in_never_turns_a_provider_login_into_a_product_session() {
        let runtime = AccountRuntime::with_session(installed_session());
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        assert_eq!(port.sign_in().unwrap_err().code, RefusalCode::AuthUnavailable);
        assert!(!port.runtime.credentials.product_session_active());
        assert!(!port.view().signed_in);
        assert_eq!(port.begin_device_code().unwrap_err().code, RefusalCode::AuthRequired);
    }

    #[test]
    fn a_wire_401_stops_the_original_control_operation_before_lease_expiry() {
        use solidcraft_account_native::OperationRenewal;
        use intcad_entitlement::{ConservativeDeadline, GrantId};
        use std::sync::atomic::AtomicU64;

        struct FixtureBilling;
        impl intcad_entitlement::BillingPort for FixtureBilling {
            fn admit(&mut self, _: &OperationId, capability: Capability, _: EntryCategory) -> Result<Grant, Refusal> {
                Ok(Grant::from_server(GrantId::new("grant_desktop_test"), capability, MonotonicInstant::from_millis(60_000)))
            }
            fn commit(&mut self, _: &OperationId, result: BillingResult) -> Result<BillingResult, Refusal> {
                Ok(result)
            }
            fn release(&mut self, _: &OperationId, _: RefusalCode) -> Result<(), Refusal> {
                Ok(())
            }
        }
        struct Clock;
        impl MonotonicClock for Clock {
            fn now(&self) -> MonotonicInstant {
                MonotonicInstant::from_millis(20_000)
            }
            fn wall_now(&self) -> SystemTime {
                UNIX_EPOCH
            }
        }
        let mut session = active_session();
        let scope = session.authenticated_scope().unwrap();
        let (mut req, _) = solidcraft_ui_egui::ControlRequest::trusted_control("engine.execute", json!({"command":"document.inspect"}));
        let operation = req.operation().unwrap().clone();
        CredentialHandoff::execution_session_proof(&mut session, Capability::Control, &operation, Secret::new("test_proof")).unwrap();
        fn tick_unauthorized(session: CredentialSession, scope: AuthenticatedHostScope, operation: OperationId) {
            struct DriverClock(Arc<AtomicU64>);
            impl MonotonicClock for DriverClock {
                fn now(&self) -> MonotonicInstant {
                    MonotonicInstant::from_millis(self.0.load(Ordering::Relaxed))
                }
                fn wall_now(&self) -> SystemTime {
                    UNIX_EPOCH
                }
            }
            let time = Arc::new(AtomicU64::new(0));
            let grant = Grant::from_server(GrantId::new("grant_desktop_test"), Capability::Control, MonotonicInstant::from_millis(60_000));
            let mut renewal = OperationRenewal::new(
                ScriptedProduct::scripted(vec![Ok(WireResponse::new(401, br#"{"error":{"code":"AUTH_REQUIRED"}}"#.to_vec()))]),
                WireConnection::new("https://product.invalid", "1.0.0").unwrap(),
                session,
                Box::new(DriverClock(Arc::clone(&time))),
                scope,
                operation,
                grant,
                ConservativeDeadline::new(MonotonicInstant::from_millis(0), Duration::from_secs(60)),
                Duration::from_secs(20),
            )
            .unwrap();
            time.store(20_000, Ordering::Relaxed);
            assert_eq!(renewal.tick().unwrap_err().code, RefusalCode::AuthRequired);
            assert_eq!(renewal.deadline().expires_at(), MonotonicInstant::from_millis(60_000));
        }
        let runtime = AccountRuntime::with_session(session.clone());
        let mut app = SolveApp::new(solidcraft_engine::Session::default(), Default::default());
        let startup = runtime.startup();
        install(&mut app, runtime, startup);
        let mut budget = BudgetTable::unverified_default();
        budget.set_verified(Capability::Control, EntryCategory::DirectControl, Duration::from_secs(1));
        app.install_billing(Box::new(FixtureBilling), budget);
        app.install_commit_authority(scope.clone(), Box::new(InertService), Box::new(Clock));

        tick_unauthorized(session.clone(), scope.clone(), operation);
        let control::Outcome::Done(reply) = control::handle(&mut app, &egui::Context::default(), &mut req) else {
            panic!("a rejected operation must return an immediate refusal");
        };
        assert_eq!(reply["errorDetails"]["code"], "AuthRequired", "{reply}");

        let new_request = || solidcraft_ui_egui::ControlRequest::trusted_control("document.inspect", json!({})).0;
        let mut finishing = new_request();
        let finishing_id = finishing.operation().unwrap().clone();
        CredentialHandoff::execution_session_proof(&mut session, Capability::Control, &finishing_id, Secret::new("test_proof")).unwrap();
        let worker_session = session.clone();
        let worker_scope = scope.clone();
        let callback = move || tick_unauthorized(worker_session.clone(), worker_scope.clone(), finishing_id.clone());
        app.install_commit_authority(
            scope.clone(),
            Box::new(RenewalTestAuthority { on_third_lookup: Box::new(callback), lookups: AtomicUsize::new(0) }),
            Box::new(Clock),
        );
        let control::Outcome::Done(reply) = control::handle(&mut app, &egui::Context::default(), &mut finishing) else {
            panic!("a rejected result must return an immediate refusal");
        };
        assert_eq!(reply["errorDetails"]["code"], "AuthRequired", "{reply}");
        assert!(reply["error"].as_str().unwrap().starts_with("refused before writing the result"), "{reply}");

        let control::Outcome::Done(reply) = control::handle(&mut app, &egui::Context::default(), &mut new_request()) else {
            panic!("an unrelated inspection must return its result");
        };
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(session.authenticated_scope(), Some(scope), "401 on one operation does not sign out the session");
    }

    #[test]
    fn direct_control_admission_calls_the_optional_renewal_factory() {
        let session = active_session();
        let scope = session.authenticated_scope().unwrap();
        let (mut request, _) = solidcraft_ui_egui::ControlRequest::trusted_control("document.inspect", json!({}));
        let operation = request.operation().unwrap().clone();
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = calls.clone();
        let mut runtime = AccountRuntime::with_session(session);
        runtime.control_renewal_factory = Some(Box::new(move |session, scope, admitted, grant| {
            assert_eq!(admitted, operation);
            assert_eq!(session.authenticated_scope(), Some(scope));
            assert_eq!(grant.capability(), Capability::Control);
            observed.fetch_add(1, Ordering::SeqCst);
            Err(std::io::Error::other("fixture: no renewal worker"))
        }));
        let startup = runtime.startup();
        let mut app = SolveApp::new(solidcraft_engine::Session::default(), Default::default());
        install(&mut app, runtime, startup);
        let mut budget = BudgetTable::unverified_default();
        budget.set_verified(Capability::Control, EntryCategory::DirectControl, Duration::from_secs(1));
        struct Billing(MonotonicInstant);
        impl intcad_entitlement::BillingPort for Billing {
            fn admit(&mut self, _: &OperationId, capability: Capability, _: EntryCategory) -> Result<Grant, Refusal> {
                Ok(Grant::from_server(intcad_entitlement::GrantId::new("grant_registration_fixture"), capability, self.0))
            }
            fn commit(&mut self, _: &OperationId, result: BillingResult) -> Result<BillingResult, Refusal> {
                Ok(result)
            }
            fn release(&mut self, _: &OperationId, _: RefusalCode) -> Result<(), Refusal> {
                Ok(())
            }
        }
        let clock = SystemMonotonicClock::new();
        app.install_billing(Box::new(Billing(clock.now().saturating_add(Duration::from_secs(60)))), budget);
        app.install_commit_authority(
            scope,
            Box::new(RenewalTestAuthority { on_third_lookup: Box::new(|| {}), lookups: AtomicUsize::new(0) }),
            Box::new(clock),
        );
        let control::Outcome::Done(reply) = control::handle(&mut app, &egui::Context::default(), &mut request) else {
            panic!("expected a synchronous inspection");
        };
        assert_eq!(reply["ok"], true, "a failed worker start does not extend or void the original lease: {reply}");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn direct_control_admission_starts_a_worker_that_rejects_a_reply_after_suspend() {
        use std::sync::atomic::AtomicU64;

        struct ObservedTransport(ScriptedProduct, std::sync::mpsc::Sender<()>);
        impl Transport for ObservedTransport {
            fn send(&self, request: &WireRequest) -> Result<WireResponse, TransportFailure> {
                self.0.send(request)
            }
        }
        impl Drop for ObservedTransport {
            fn drop(&mut self) {
                let _ = self.1.send(());
            }
        }

        #[derive(Clone)]
        struct Clock(Arc<AtomicU64>);
        impl MonotonicClock for Clock {
            fn now(&self) -> MonotonicInstant {
                MonotonicInstant::from_millis(self.0.load(Ordering::SeqCst))
            }
            fn wall_now(&self) -> SystemTime {
                UNIX_EPOCH + Duration::from_secs(1_767_225_600)
            }
        }
        struct Billing(Grant, Arc<AtomicUsize>);
        impl intcad_entitlement::BillingPort for Billing {
            fn admit(&mut self, _: &OperationId, _: Capability, _: EntryCategory) -> Result<Grant, Refusal> {
                Ok(self.0.clone())
            }
            fn commit(&mut self, _: &OperationId, result: BillingResult) -> Result<BillingResult, Refusal> {
                self.1.fetch_add(1, Ordering::SeqCst);
                Ok(result)
            }
            fn release(&mut self, _: &OperationId, _: RefusalCode) -> Result<(), Refusal> {
                Ok(())
            }
        }
        for (received_at, accepted) in [(21_000, true), (60_001, false)] {
            let time = Arc::new(AtomicU64::new(0));
            let clock = Clock(time.clone());
            let session = active_session();
            let scope = session.authenticated_scope().unwrap();
            let (mut request, _) = solidcraft_ui_egui::ControlRequest::trusted_control("document.inspect", json!({}));
            let operation = request.operation().unwrap().clone();
            let connection = WireConnection::new("https://product.invalid", "1.0.0").unwrap();
            let admission_body = json!({
                "outcome":"NEWLY_ADMITTED","operation_id":operation.as_str(),"installation_id":scope.installation().as_str(),
                "state":"HELD","settlement_deadline":null,"authorization_expires_at":"2026-01-01T00:01:00.000Z",
                "execution_grant":{"grant_id":"grant_admitted_fixture","capability":"control","expires_at":"2026-01-01T00:01:00.000Z",
                    "renew_after_seconds":17,"session_proof":"admitted_proof"},
                "settlement_credential":"fixture_settlement"
            });
            let mut admission_service = HttpAccountService::with_transport(
                ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, admission_body.to_string().into_bytes()))]),
                connection.clone(),
                Box::new(session.clone()),
                Box::new(session.clone()),
                Box::new(clock.clone()),
            );
            let Admission::NewlyAdmitted { grant, .. } =
                admission_service.begin(&scope, &operation, Capability::Control, EntryCategory::DirectControl).unwrap()
            else {
                panic!("expected scripted admission")
            };
            let body = json!({
                "authorization_id":grant.id().as_str(), "operation_id":operation.as_str(),
                "capability":"control", "renewed":true, "remaining_seconds":60, "renew_after_seconds":20,
                "execution_session_proof":null, "expires_at":"2026-01-01T00:01:20.000Z"
            });
            let mut wire = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, body.to_string().into_bytes()))]);
            let reply_time = time.clone();
            wire.on_send(move || reply_time.store(received_at, Ordering::SeqCst));
            let (finished_tx, finished_rx) = channel();
            let finished_rx = Mutex::new(finished_rx);
            let worker_wire = wire.clone();
            let worker_clock = clock.clone();
            let sent_time = time.clone();
            let mut runtime = AccountRuntime::with_session(session);
            runtime.control_renewal_source = Some(ControlRenewalSource {
                connection,
                transport: Arc::new(move || Box::new(ObservedTransport(worker_wire.clone(), finished_tx.clone()))),
                clock: Arc::new(move || Box::new(worker_clock.clone())),
                wait: Arc::new(move |wait, _| {
                    if sent_time.load(Ordering::SeqCst) != 0 {
                        return false;
                    }
                    assert_eq!(wait, Duration::from_secs(17));
                    sent_time.store(17_000, Ordering::SeqCst);
                    true
                }),
            });
            let startup = runtime.startup();
            let mut app = SolveApp::new(solidcraft_engine::Session::default(), Default::default());
            install(&mut app, runtime, startup);
            let mut budget = BudgetTable::unverified_default();
            budget.set_verified(Capability::Control, EntryCategory::DirectControl, Duration::from_secs(1));
            let commits = Arc::new(AtomicUsize::new(0));
            app.install_billing(Box::new(Billing(grant, commits.clone())), budget);
            app.install_commit_authority(
                scope,
                Box::new(RenewalTestAuthority {
                    on_third_lookup: Box::new(move || {
                        finished_rx.lock().unwrap().recv_timeout(Duration::from_secs(5)).unwrap();
                        time.store(65_000, Ordering::SeqCst);
                    }),
                    lookups: AtomicUsize::new(0),
                }),
                Box::new(clock),
            );
            let control::Outcome::Done(reply) = control::handle(&mut app, &egui::Context::default(), &mut request) else {
                panic!("expected a synchronous inspection");
            };
            assert_eq!(reply["ok"], accepted, "{reply}");
            assert_eq!(commits.load(Ordering::SeqCst), usize::from(accepted));
            let requests = wire.requests();
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].header("X-Execution-Session-Proof"), Some("admitted_proof"));
            assert_eq!(requests[0].header("X-Settlement-Credential"), None);
        }
    }

    #[test]
    fn native_control_renewal_wait_stops_without_sending_after_finish_or_switch() {
        use intcad_entitlement::{ConservativeDeadline, GrantId};

        for switch in [false, true] {
            let mut session = active_session();
            let scope = session.authenticated_scope().unwrap();
            let operation = OperationId::parse("op_cancel_wait_fixture").unwrap();
            CredentialHandoff::execution_session_proof(&mut session, Capability::Control, &operation, Secret::new("fixture_proof")).unwrap();
            let clock = SystemMonotonicClock::new();
            let initial = ConservativeDeadline::new(clock.now(), Duration::from_secs(60));
            let grant = Grant::from_server(GrantId::new("grant_cancel_fixture"), Capability::Control, initial.expires_at());
            let wire = ScriptedProduct::default();
            let worker_wire = wire.clone();
            let (waiting_tx, waiting_rx) = channel();
            let (returned_tx, returned_rx) = channel();
            let job = ControlRenewalJob::spawn(
                session.clone(),
                scope,
                operation.clone(),
                grant,
                Some((initial, Duration::from_secs(30))),
                None,
                move || (worker_wire, WireConnection::new("https://product.invalid", "1.0.0").unwrap(), Box::new(clock)),
                move |wait, cancelled| {
                    waiting_tx.send(()).unwrap();
                    let elapsed = native_renewal_wait(wait, cancelled);
                    returned_tx.send(elapsed).unwrap();
                    elapsed
                },
            )
            .unwrap();
            let mut runtime = AccountRuntime::with_session(session);
            runtime.control_renewal = Some(job);
            let startup = runtime.startup();
            let mut port = DesktopAccountPort::new(runtime, &startup);
            waiting_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            if switch {
                port.switch_account().unwrap();
            } else {
                port.control_finished(&operation);
            }
            assert!(!returned_rx.recv_timeout(Duration::from_secs(5)).unwrap());
            let job = port.runtime.control_renewal.as_mut().unwrap();
            job.wait_for_fixture();
            assert!(wire.requests().is_empty());
            assert_eq!(*job.cutoff.lock().unwrap(), None);
            port.shutdown();
        }
    }

    #[test]
    fn background_control_renewal_only_publishes_a_matching_timely_reply() {
        use intcad_entitlement::{ConservativeDeadline, GrantId};
        use std::sync::atomic::AtomicU64;

        #[derive(Clone)]
        struct Clock(Arc<AtomicU64>);
        impl MonotonicClock for Clock {
            fn now(&self) -> MonotonicInstant {
                MonotonicInstant::from_millis(self.0.load(Ordering::SeqCst))
            }
            fn wall_now(&self) -> SystemTime {
                UNIX_EPOCH
            }
        }
        struct Billing(Grant);
        impl intcad_entitlement::BillingPort for Billing {
            fn admit(&mut self, _: &OperationId, _: Capability, _: EntryCategory) -> Result<Grant, Refusal> {
                Ok(self.0.clone())
            }
            fn commit(&mut self, _: &OperationId, result: BillingResult) -> Result<BillingResult, Refusal> {
                Ok(result)
            }
            fn release(&mut self, _: &OperationId, _: RefusalCode) -> Result<(), Refusal> {
                Ok(())
            }
        }
        #[derive(Clone, Copy)]
        enum Retirement {
            Finish,
            SignOut,
            Switch,
        }
        for (status, received, matching, second_reply, dispatch_at, expected, responses, retire) in [
            (200, 21_000, true, 41_000, 85_000, None, 2, None),
            (200, 21_000, true, 80_000, 85_000, Some("UnsafeToStart"), 2, None),
            (200, 60_000, true, 41_000, 65_000, Some("UnsafeToStart"), 1, None),
            (200, 21_000, false, 41_000, 65_000, Some("UnsafeToStart"), 1, None),
            (401, 21_000, true, 41_000, 21_000, Some("AuthRequired"), 1, None),
            (200, 21_000, true, 41_000, 65_000, None, 1, Some(Retirement::Finish)),
            (200, 21_000, true, 41_000, 65_000, None, 1, Some(Retirement::SignOut)),
            (200, 21_000, true, 41_000, 65_000, None, 1, Some(Retirement::Switch)),
        ] {
            let time = Arc::new(AtomicU64::new(0));
            let clock = Clock(time.clone());
            let mut session = active_session();
            let scope = session.authenticated_scope().unwrap();
            let (mut request, _) = solidcraft_ui_egui::ControlRequest::trusted_control("document.inspect", json!({}));
            let operation = request.operation().unwrap().clone();
            CredentialHandoff::execution_session_proof(&mut session, Capability::Control, &operation, Secret::new("fixture_control_proof")).unwrap();
            let grant = Grant::from_server(GrantId::new("grant_control_fixture"), Capability::Control, MonotonicInstant::from_millis(60_000));
            let body = json!({
                "authorization_id":"grant_control_fixture", "operation_id": if matching { operation.as_str() } else { "op_foreign_fixture" },
                "capability":"control","renewed":true,"remaining_seconds":60,"renew_after_seconds":20,
                "execution_session_proof":null,"expires_at":"2026-01-01T00:01:20.000Z"
            });
            let body = if status == 401 { json!({"error":{"code":"AUTH_REQUIRED"}}) } else { body };
            let mut wire = ScriptedProduct::scripted((0..responses).map(|_| Ok(WireResponse::new(status, body.to_string().into_bytes()))).collect());
            let response_time = time.clone();
            let (entered_tx, entered_rx) = channel();
            let (release_tx, release_rx) = channel();
            let release_rx = Mutex::new(release_rx);
            wire.on_send(move || {
                if retire.is_some() {
                    entered_tx.send(()).unwrap();
                    release_rx.lock().unwrap().recv_timeout(Duration::from_secs(5)).unwrap();
                }
                let at = response_time.load(Ordering::SeqCst);
                response_time.store(if at == 20_000 { received } else { second_reply }, Ordering::SeqCst);
            });
            let worker_clock = clock.clone();
            let worker_wire = wire.clone();
            let send_time = time.clone();
            let mut job = ControlRenewalJob::spawn(
                session.clone(),
                scope.clone(),
                operation.clone(),
                grant.clone(),
                Some((ConservativeDeadline::new(MonotonicInstant::from_millis(0), Duration::from_secs(60)), Duration::from_secs(20))),
                None,
                move || (worker_wire, WireConnection::new("https://product.invalid", "1.0.0").unwrap(), Box::new(worker_clock)),
                {
                    let mut attempts = 0;
                    let rotating_session = session.clone();
                    let rotating_scope = scope.clone();
                    move |interval, _| {
                        if attempts == responses {
                            return false;
                        }
                        attempts += 1;
                        if attempts == 2 {
                            rotating_session.update_product_session(&rotating_scope, &Secret::new("rotated_control_bearer")).unwrap();
                        }
                        send_time.fetch_add(u64::try_from(interval.as_millis()).unwrap(), Ordering::SeqCst);
                        true
                    }
                },
            )
            .unwrap();
            if let Some(action) = retire {
                let cache = job.cutoff.clone();
                let mut runtime = AccountRuntime::with_session(session);
                runtime.control_renewal = Some(job);
                let startup = runtime.startup();
                let mut port = DesktopAccountPort::new(runtime, &startup);
                entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                match action {
                    Retirement::Finish => port.control_finished(&operation),
                    Retirement::SignOut => port.sign_out().unwrap(),
                    Retirement::Switch => port.switch_account().unwrap(),
                }
                release_tx.send(()).unwrap();
                port.runtime.control_renewal.as_mut().unwrap().wait_for_fixture();
                assert_eq!(*cache.lock().unwrap(), None, "a retired worker did not publish its late reply");
                assert_eq!(wire.requests().len(), 1, "retirement prevents a second exchange");
                port.shutdown();
                continue;
            }
            job.wait_for_fixture();
            assert_eq!(wire.requests().len(), responses);
            assert_eq!(wire.requests()[0].header("X-Execution-Session-Proof"), Some("fixture_control_proof"));
            if responses == 2 {
                assert_eq!(session.authenticated_scope(), Some(scope.clone()));
                assert_eq!(wire.requests()[1].header("Authorization"), Some("Bearer rotated_control_bearer"));
                assert_eq!(wire.requests()[1].header("X-Execution-Session-Proof"), Some("fixture_control_proof"));
            }
            time.store(dispatch_at, Ordering::SeqCst);
            let mut runtime = AccountRuntime::with_session(session);
            runtime.control_renewal = Some(job);
            let cancelled = runtime.control_renewal.as_ref().unwrap().cancelled.clone();
            let startup = runtime.startup();
            let mut app = SolveApp::new(solidcraft_engine::Session::default(), Default::default());
            install(&mut app, runtime, startup);
            let mut budget = BudgetTable::unverified_default();
            budget.set_verified(Capability::Control, EntryCategory::DirectControl, Duration::from_secs(1));
            app.install_billing(Box::new(Billing(grant)), budget);
            app.install_commit_authority(
                scope,
                Box::new(RenewalTestAuthority { on_third_lookup: Box::new(|| {}), lookups: AtomicUsize::new(0) }),
                Box::new(clock),
            );
            let control::Outcome::Done(reply) = control::handle(&mut app, &egui::Context::default(), &mut request) else {
                panic!("expected a synchronous inspection");
            };
            assert_eq!(reply["ok"], expected.is_none(), "{reply}");
            if let Some(code) = expected {
                assert_eq!(reply["errorDetails"]["code"], code, "{reply}");
            }
            assert!(cancelled.load(Ordering::SeqCst), "both completion and pre-dispatch refusal retire the operation");
        }
    }

    struct RenewalTestAuthority {
        on_third_lookup: Box<dyn Fn() + Send + Sync>,
        lookups: AtomicUsize,
    }

    impl AccountService for RenewalTestAuthority {
        fn status(&self) -> Result<Availability, Refusal> {
            Ok(Availability { online: true, version_supported: true, model_available: true, balance: 10, held: 0, reasons: vec![] })
        }

        fn authorize(&mut self, scope: &AuthenticatedHostScope, capability: Capability) -> Result<Grant, Refusal> {
            InertService.authorize(scope, capability)
        }

        fn begin(
            &mut self,
            scope: &AuthenticatedHostScope,
            operation: &OperationId,
            capability: Capability,
            entry: EntryCategory,
        ) -> Result<Admission, Refusal> {
            InertService.begin(scope, operation, capability, entry)
        }

        fn finalize(&mut self, scope: &AuthenticatedHostScope, operation: &OperationId, result: BillingResult) -> Result<OperationStatus, Refusal> {
            InertService.finalize(scope, operation, result)
        }

        fn operation(&self, _scope: &AuthenticatedHostScope, _operation: &OperationId) -> Result<OperationStatus, Refusal> {
            if self.lookups.fetch_add(1, Ordering::SeqCst) == 2 {
                (self.on_third_lookup)();
            }
            Ok(OperationStatus::Held)
        }
    }

    #[test]
    fn review_wire_401_blocks_dispatch_and_late_report_before_expiry() {
        use intcad_client_dfm::dfm::findings::{RunFindings, SCHEMA_VERSION, SourceRef};
        use intcad_client_dfm::dfm::run::{RunFiles, RunMeta, RunOutcome, RunStore};
        use intcad_entitlement::{GrantId, OperationRecord, OperationStore, RunId};
        use solidcraft_engine::validation::{self, ValidationReport, ValidationState};
        use std::sync::atomic::AtomicUsize;

        struct Clock;
        impl MonotonicClock for Clock {
            fn now(&self) -> MonotonicInstant {
                MonotonicInstant::from_millis(20_000)
            }
            fn wall_now(&self) -> SystemTime {
                UNIX_EPOCH
            }
        }

        struct Billing {
            on_admit: Box<dyn Fn(&OperationId) + Send>,
            calls: Arc<Mutex<Vec<&'static str>>>,
        }
        impl intcad_entitlement::BillingPort for Billing {
            fn admit(&mut self, operation: &OperationId, capability: Capability, _: EntryCategory) -> Result<Grant, Refusal> {
                self.calls.lock().unwrap().push("admit");
                (self.on_admit)(operation);
                Ok(Grant::from_server(GrantId::new("grant_review_fixture"), capability, MonotonicInstant::from_millis(60_000)))
            }
            fn commit(&mut self, _: &OperationId, result: BillingResult) -> Result<BillingResult, Refusal> {
                self.calls.lock().unwrap().push("commit");
                Ok(result)
            }
            fn release(&mut self, _: &OperationId, _: RefusalCode) -> Result<(), Refusal> {
                self.calls.lock().unwrap().push("release");
                Ok(())
            }
        }

        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("intcad-review-wire-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&path).unwrap();
        let scratch = Scratch(path);
        let project = intcad_project::project::create(&scratch.0, "review-project", "part").unwrap();
        let journal = scratch.0.join("journal");
        let mut ledger = FileOperationStore::open(&journal).unwrap();
        let mut session = active_session();
        let scope = session.authenticated_scope().unwrap();
        let operation = OperationId::parse("op_review_wire_fixture").unwrap();
        ledger
            .save_new(&OperationRecord::held(operation.clone(), scope.account().clone(), Capability::Review, EntryCategory::ReviewPanel, 0))
            .unwrap();
        CredentialHandoff::execution_session_proof(&mut session, Capability::Review, &operation, Secret::new("fixture_review_proof")).unwrap();

        let scripted = ScriptedProduct::scripted(vec![Ok(WireResponse::new(
            401,
            br#"{"error":{"code":"AUTH_REQUIRED","message":"Authentication or credential is not valid.","retryable":false,"request_id":"req_example_0001"}}"#
                .to_vec(),
        ))]);
        let runtime = AccountRuntime::new(session.clone(), Some(ledger), None);
        let startup = runtime.startup();
        let mut app = SolveApp::new(solidcraft_engine::Session::default(), Default::default());
        app.session.path = Some(project.design.to_string_lossy().into_owned());
        install(&mut app, runtime, startup);
        app.install_commit_authority(scope.clone(), Box::new(InertService), Box::new(Clock));
        let mut budget = BudgetTable::unverified_default();
        budget.set_verified(Capability::Review, EntryCategory::ReviewPanel, Duration::from_secs(1));
        let calls = Arc::new(Mutex::new(Vec::new()));
        let renew_session = session.clone();
        let renew_scope = scope.clone();
        let transport = scripted.clone();
        app.install_billing(
            Box::new(Billing {
                calls: Arc::clone(&calls),
                on_admit: Box::new(move |operation| {
                    let mut service = HttpAccountService::with_transport(
                        transport.clone(),
                        WireConnection::new("https://product.invalid", "1.0.0").unwrap(),
                        Box::new(renew_session.clone()),
                        Box::new(renew_session.clone()),
                        Box::new(Clock),
                    );
                    assert_eq!(
                        service.renew(&renew_scope, operation, &GrantId::new("grant_review_fixture"), Capability::Review).unwrap_err().code,
                        RefusalCode::AuthRequired
                    );
                }),
            }),
            budget,
        );
        let error = solidcraft_ui_egui::dfm_review::start_with_operation(&mut app, operation.clone()).unwrap_err();
        assert!(error.starts_with("AUTH_REQUIRED:"), "{error}");
        assert!(!app.dfm_review.running);
        assert_eq!(*calls.lock().unwrap(), ["admit"]);
        let requests = scripted.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].header("X-Execution-Session-Proof"), Some("fixture_review_proof"));
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(requests[0].body().unwrap()).unwrap(),
            json!({"capability":"review","operation_id":operation.as_str(),"renewal":{"authorization_id":"grant_review_fixture"}}),
        );

        let journal = FileOperationStore::open(journal).unwrap();
        let run = journal.load(&operation).unwrap().unwrap().review_run_id.unwrap();
        let store = RunStore::new(project.project.root());
        let meta = RunMeta::new(
            run.as_str(),
            &project.project.manifest().id,
            "sha256:candidate",
            "sha256:config",
            "model",
            "2026-11-21T00:00:00.000Z",
            "2026-11-21T00:00:01.000Z",
            RunOutcome::Superseded,
            None,
        );
        let profile = validation::native_basic_profile();
        let report = ValidationReport {
            schema_version: "1.0".into(),
            run_id: meta.run_id.clone(),
            candidate_id: "late-candidate".into(),
            candidate_digest: meta.candidate_digest.clone(),
            manifest_digest: "sha256:manifest".into(),
            profile: validation::profile_ref(&profile).unwrap(),
            runner: validation::local_runner_identity(),
            state: ValidationState::Passed,
            started_at: Some(meta.started_at.clone()),
            finished_at: meta.ended_at.clone(),
            checks: Vec::new(),
            error: None,
        };
        let findings = RunFindings {
            schema_version: SCHEMA_VERSION,
            run_id: meta.run_id.clone(),
            candidate_digest: meta.candidate_digest.clone(),
            profile_digest: report.profile.digest.clone(),
            config_digest: meta.config_digest.clone(),
            model_version: meta.model_version.clone(),
            project_id: meta.project_id.clone(),
            source: SourceRef::Native,
            findings: Vec::new(),
            rules: Vec::new(),
            not_checked: "Synthetic late report".into(),
        };
        // With no submission marker this complete run is superseded, not latest.
        assert_eq!(
            store.write_complete(&meta, &RunFiles { profile, report, findings, sheets: Vec::new() }).unwrap(),
            RunOutcome::Superseded
        );
        // Mark the mapped run as awaiting completion to exercise the live poll without
        // spawning a worker. The scripted result arrives while the clock is still at 20 s.
        app.dfm_review.running = true;
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput { time: Some(1.0), ..Default::default() }, |ui| {
            solidcraft_ui_egui::dfm_review::poll(&mut app, ui.ctx());
        })
        .textures_delta
        .clear();
        assert!(!app.dfm_review.running, "the late report reached the completion branch");
        assert!(app.dfm_review.error.as_deref().unwrap().starts_with("AUTH_REQUIRED:"));
        assert!(app.dfm_review.card.is_none());
        assert_eq!(*calls.lock().unwrap(), ["admit"]);
        assert_eq!(journal.review_operation(&RunId::new(run.as_str())).unwrap(), Some(operation.clone()));
        assert_eq!(journal.settlement_intent(&operation).unwrap(), None);
        assert_eq!(journal.load(&operation).unwrap().unwrap().status, OperationStatus::Held);
        assert_eq!(session.authenticated_scope(), Some(scope));
    }

    struct InertService;

    impl AccountService for InertService {
        fn status(&self) -> Result<Availability, Refusal> {
            Err(account_unavailable("inert test service"))
        }

        fn authorize(&mut self, _scope: &AuthenticatedHostScope, _capability: Capability) -> Result<Grant, Refusal> {
            Err(account_unavailable("inert test service"))
        }

        fn begin(
            &mut self,
            _scope: &AuthenticatedHostScope,
            _operation: &OperationId,
            _capability: Capability,
            _entry: EntryCategory,
        ) -> Result<Admission, Refusal> {
            Err(account_unavailable("inert test service"))
        }

        fn finalize(
            &mut self,
            _scope: &AuthenticatedHostScope,
            _operation: &OperationId,
            _result: BillingResult,
        ) -> Result<OperationStatus, Refusal> {
            Err(account_unavailable("inert test service"))
        }

        fn operation(&self, _scope: &AuthenticatedHostScope, _operation: &OperationId) -> Result<OperationStatus, Refusal> {
            Err(account_unavailable("inert test service"))
        }
    }

    #[test]
    fn local_restart_candidate_alone_never_installs_commit_authority() {
        let mut unverified = restart_runtime(active_session(), ScriptedProduct::default(), &RecordingOpener::default());
        unverified.service = Some(Box::new(InertService));
        let startup = unverified.startup();
        assert!(startup.candidate.is_some());
        assert!(startup.restored.is_none(), "startup carries no synchronously verified scope");
        let mut port = DesktopAccountPort::new(unverified, &startup);
        assert!(port.take_commit_authority().is_none(), "a local candidate alone installs no authority");
        let mut app = SolveApp::new(solidcraft_engine::Session::default(), Default::default());
        app.account = State::with_port(Box::new(port));
        assert!(!poll(&mut app), "there is no authority to install before verification");
    }

    /// A complete sign-in through the real worker and a scripted product service, including the
    /// installation bootstrap, so the persisted session has a provable scope.
    fn verified_sign_in_port() -> DesktopAccountPort {
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        let product = ScriptedProduct::scripted(vec![
            Ok(WireResponse::new(200, status_body().to_string().into_bytes())),
            Ok(WireResponse::new(201, installation_body().to_string().into_bytes())),
        ]);
        let runtime = harness_runtime(installed_session(), device, product, Arc::new(VirtualTiming::default()), &RecordingOpener::default());
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        port.sign_in().unwrap();
        wait_for_login(&mut port, true);
        assert!(port.runtime.service.is_some(), "the completed sign-in installed the account service");
        port
    }

    #[test]
    fn sign_in_stores_the_provider_email() {
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body_with_email("name@example.com"))]);
        let runtime =
            harness_runtime(installed_session(), device, ScriptedProduct::ok(), Arc::new(VirtualTiming::default()), &RecordingOpener::default());
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        port.sign_in().unwrap();
        wait_for_login(&mut port, true);

        let IdentityStatus::Active { email, .. } = port.runtime.identity.as_ref().unwrap().status() else {
            panic!("the completed sign-in must leave an active identity");
        };
        assert_eq!(email, Some("name@example.com".to_owned()));
    }

    #[test]
    fn sign_in_without_an_email_stores_none() {
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        let runtime =
            harness_runtime(installed_session(), device, ScriptedProduct::ok(), Arc::new(VirtualTiming::default()), &RecordingOpener::default());
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        port.sign_in().unwrap();
        wait_for_login(&mut port, true);

        let IdentityStatus::Active { email, .. } = port.runtime.identity.as_ref().unwrap().status() else {
            panic!("the completed sign-in must leave an active identity");
        };
        assert_eq!(email, None);
    }

    #[test]
    fn a_verified_sign_in_installs_the_commit_authority() {
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        let product = ScriptedProduct::scripted(vec![
            Ok(WireResponse::new(200, status_body().to_string().into_bytes())),
            Ok(WireResponse::new(201, installation_body().to_string().into_bytes())),
            Ok(WireResponse::new(200, status_body().to_string().into_bytes())),
        ]);
        let runtime = harness_runtime(installed_session(), device, product, Arc::new(VirtualTiming::default()), &RecordingOpener::default());
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        port.sign_in().unwrap();
        wait_for_login(&mut port, true);

        let scope = port.runtime.authenticated_scope().expect("the installed pair gives a provable scope");
        assert!(scope.is_provable());
        assert!(port.runtime.service.is_some(), "the verified sign-in installs the account service");
        let runtime_clock = port.runtime.clock.clone().unwrap();
        let before = runtime_clock.now();
        let (installed, service, clock) = port.take_commit_authority().expect("the verified sign-in gives commit authority");
        let drained = clock.now();
        let after = runtime_clock.now();
        assert!((before..=after).contains(&drained), "the handover did not keep the runtime clock's epoch");
        assert_eq!(installed, scope);
        let availability = service.status().expect("the installed service talks to the same product origin");
        assert!(availability.online, "the served status is parsed as the online snapshot");
        assert!(port.take_commit_authority().is_none(), "the same sign-in can hand over authority only once");
        port.shutdown();
    }

    #[test]
    fn bridge_binding_rechecks_live_session_even_before_lifecycle_events_are_drained() {
        let port = verified_sign_in_port();
        let credentials = port.runtime.credentials.clone();
        let mut port = port;
        let (scope, service, _) = port.take_commit_authority().unwrap();
        let bind = service.bridge_scope_check(&scope).expect("the desktop supplies a bridge recheck");
        assert_eq!(bind(), Some(scope.clone()), "an untouched verified session binds");

        credentials.revoke_in_process();
        assert_eq!(bind(), None, "the barrier closes even while the installed authority is still present");
        credentials.end_revocation();
        assert_eq!(credentials.authenticated_scope(), Some(scope.clone()), "the labels alone still match");
        assert_eq!(bind(), None, "a moved generation cannot reuse the verified binding");
    }

    #[test]
    fn bridge_binding_does_not_trust_the_undrained_scope_after_store_or_session_changes() {
        for missing in ["store", "product", "logout"] {
            let store = TestStore::default();
            let session = activate_session(&store);
            let mut runtime = verified_restart_runtime(session.clone());
            assert!(runtime.install_verified_service());
            let (scope, service, _) = runtime.take_commit_authority(None).unwrap();
            let bind = service.bridge_scope_check(&scope).unwrap();
            assert_eq!(bind(), Some(scope.clone()));
            match missing {
                "store" => store.persistent.store(false, Ordering::SeqCst),
                "product" => {
                    store.entries.lock().unwrap().remove("auth/product_session");
                }
                "logout" => {
                    store.entries.lock().unwrap().insert("auth/logout_pending".into(), "sign_out".into());
                }
                // `missing` only ever takes the three names above; an empty arm keeps the
                // crate-wide `clippy::unreachable` deny intact.
                _ => {}
            }
            assert_eq!(bind(), None, "stale stored authority must not bind after loss of {missing}");
        }
    }

    #[test]
    fn bridge_bound_above_the_native_grant_cap_refuses_without_a_hold_request() {
        let product = ScriptedProduct::default();
        let session = active_session();
        let mut runtime = restart_runtime(session, product.clone(), &RecordingOpener::default());
        assert!(runtime.install_verified_service());
        runtime.identity_ready.store(true, Ordering::Release);
        let (scope, mut service, _) = runtime.take_commit_authority(None).unwrap();
        let operation = OperationId::mint_from_entropy(&[1; 16]).unwrap();
        let refusal = service.begin_covered_bridge(&scope, &operation, Duration::MAX, None).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::UnsafeToStart);
        assert!(product.requests().is_empty(), "the transport was not asked for a hold");
    }

    #[test]
    fn a_short_live_bridge_lease_never_requests_an_operation_hold() {
        let product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(
            200,
            json!({
                "capability":"mcp", "renewed":false, "operation_id":null, "remaining_seconds":29,
                "authorization_id":"grant_short_bridge", "execution_session_proof":"test_short_proof"
            })
            .to_string()
            .into_bytes(),
        ))]);
        let mut runtime = restart_runtime(active_session(), product.clone(), &RecordingOpener::default());
        assert!(runtime.install_verified_service());
        runtime.identity_ready.store(true, Ordering::Release);
        let (scope, mut service, _) = runtime.take_commit_authority(None).unwrap();
        let operation = OperationId::mint_from_entropy(&[2; 16]).unwrap();
        let refusal = service.begin_covered_bridge(&scope, &operation, Duration::from_secs(30), None).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::UnsafeToStart);
        let requests = product.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].url(), "https://api.example/v1/authorizations");
    }

    fn bridge_authorization_body() -> Value {
        json!({
            "capability":"mcp", "renewed":false, "operation_id":null, "remaining_seconds":300,
            "authorization_id":"grant_bridge_wait", "execution_session_proof":"test_wait_proof"
        })
    }

    fn bridge_admission_body(operation: &OperationId, scope: &AuthenticatedHostScope) -> Value {
        let expires = "2099-01-01T00:05:00.000Z";
        json!({
            "outcome":"NEWLY_ADMITTED",
            "operation_id": operation.as_str(),
            "installation_id": scope.installation().as_str(),
            "state":"HELD",
            "settlement_deadline": null,
            "authorization_expires_at": expires,
            "execution_grant": {
                "grant_id":"grant_bridge_wait_hold", "capability":"mcp", "expires_at": expires,
                "session_proof":"test_wait_session_proof"
            },
            "settlement_credential":"test_wait_settlement"
        })
    }

    /// A bridge action that arrives while the background sign-in check briefly pauses admissions
    /// waits for the same verified login, then takes its one authorization and one hold. Nothing
    /// is sent while the pause lasts, and nothing is admitted twice.
    #[test]
    fn a_bridge_action_waits_out_a_transient_identity_pause_and_admits_once() {
        let product = ScriptedProduct::default();
        let mut runtime = restart_runtime(active_session(), product.clone(), &RecordingOpener::default());
        assert!(runtime.install_verified_service());
        runtime.identity_ready.store(true, Ordering::Release);
        let (scope, mut service, _) = runtime.take_commit_authority(None).unwrap();
        let operation = OperationId::mint_from_entropy(&[3; 16]).unwrap();
        product.state.lock().unwrap().responses = vec![
            Ok(WireResponse::new(200, bridge_authorization_body().to_string().into_bytes())),
            Ok(WireResponse::new(200, bridge_admission_body(&operation, &scope).to_string().into_bytes())),
        ]
        .into();
        runtime.identity_ready.store(false, Ordering::Release);
        let ready = Arc::clone(&runtime.identity_ready);
        let (started_tx, started_rx) = channel();
        let scope_for_worker = scope.clone();
        let operation_for_worker = operation.clone();
        let worker = std::thread::spawn(move || {
            started_tx.send(()).unwrap();
            service.begin_covered_bridge_waiting(&scope_for_worker, &operation_for_worker, Duration::from_secs(30), None)
        });
        started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        std::thread::sleep(Duration::from_millis(80));
        assert!(product.requests().is_empty(), "a grant or hold was requested while the identity check paused admissions");
        ready.store(true, Ordering::Release);
        let admission = worker.join().unwrap().expect("the bridge action recovered once the check finished");
        assert!(matches!(admission, Admission::NewlyAdmitted { operation: begun, .. } if begun == operation));
        let requests = product.requests();
        assert_eq!(requests.len(), 2, "the authorization and the hold were each requested once");
        assert_eq!(requests[0].url(), "https://api.example/v1/authorizations");
        assert_eq!(requests[1].url(), "https://api.example/v1/operations");
    }

    /// A revoked session or a moved generation is an answer, not a transient pause: the bridge
    /// refuses at once with `AuthRequired`, never waits, and requests no grant or hold.
    #[test]
    fn a_revoked_or_replaced_bridge_session_is_refused_at_once_without_a_request() {
        for case in ["revoked", "generation changed"] {
            let product = ScriptedProduct::default();
            let mut runtime = restart_runtime(active_session(), product.clone(), &RecordingOpener::default());
            assert!(runtime.install_verified_service());
            runtime.identity_ready.store(true, Ordering::Release);
            let (scope, mut service, _) = runtime.take_commit_authority(None).unwrap();
            runtime.identity_ready.store(false, Ordering::Release);
            runtime.credentials.revoke_in_process();
            if case == "generation changed" {
                runtime.credentials.end_revocation();
            }
            let operation = OperationId::mint_from_entropy(&[4; 16]).unwrap();
            let started = Instant::now();
            assert_eq!(
                service.begin_covered_bridge_waiting(&scope, &operation, Duration::from_secs(30), None).unwrap_err().code,
                RefusalCode::AuthRequired,
                "{case}"
            );
            assert!(started.elapsed() < Duration::from_millis(500), "{case}: the refusal waited on a revoked identity");
            assert!(product.requests().is_empty(), "{case}: the transport was asked for a grant or hold");
            assert_eq!(service.status().unwrap_err().code, RefusalCode::AuthRequired, "{case}: status");
            assert!(product.requests().is_empty(), "{case}: a status read was sent for a revoked identity");
        }
    }

    /// The wait is bounded: a pause that never ends still fails closed, sends no authorization or
    /// hold, and does not keep the action waiting indefinitely.
    #[test]
    fn a_paused_bridge_admission_that_never_resumes_is_refused_bounded() {
        let product = ScriptedProduct::default();
        let mut runtime = restart_runtime(active_session(), product.clone(), &RecordingOpener::default());
        assert!(runtime.install_verified_service());
        runtime.identity_ready.store(true, Ordering::Release);
        let (scope, mut service, _) = runtime.take_commit_authority(None).unwrap();
        runtime.identity_ready.store(false, Ordering::Release);
        let operation = OperationId::mint_from_entropy(&[5; 16]).unwrap();
        let started = Instant::now();
        let refusal = service.begin_covered_bridge_waiting(&scope, &operation, Duration::from_secs(30), None).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::AuthUnavailable);
        assert_eq!(refusal.message, "account identity is not currently verified");
        let elapsed = started.elapsed();
        assert!(elapsed >= Duration::from_secs(2), "the paused admission did not wait: {elapsed:?}");
        assert!(elapsed < Duration::from_secs(6), "the paused admission was not bounded: {elapsed:?}");
        assert!(product.requests().is_empty(), "a refused paused admission sent a grant or hold");
    }

    /// Every UI-thread admission check is a single non-blocking read. A status port that keeps
    /// returning AuthUnavailable must return the refusal in well under the worker wait, both for
    /// the pre-admission snapshot and for the post-admission/commit check that already holds a
    /// grant; only the bridge-account worker may wait.
    #[test]
    fn ui_account_checks_never_wait_for_a_transient_status() {
        struct ToggleStatusAuthority {
            unavailable: Arc<AtomicBool>,
        }

        impl AccountService for ToggleStatusAuthority {
            fn status(&self) -> Result<Availability, Refusal> {
                if self.unavailable.load(Ordering::SeqCst) {
                    Err(Refusal::new(RefusalCode::AuthUnavailable, "the account is briefly unavailable"))
                } else {
                    Ok(Availability {
                        online: true,
                        version_supported: true,
                        model_available: true,
                        balance: 10,
                        held: 0,
                        reasons: Vec::new(),
                    })
                }
            }
            fn authorize(&mut self, _: &AuthenticatedHostScope, _: Capability) -> Result<Grant, Refusal> {
                Err(Refusal::new(RefusalCode::AuthUnavailable, "unused in the status fixture"))
            }
            fn begin(
                &mut self,
                _: &AuthenticatedHostScope,
                operation: &OperationId,
                capability: Capability,
                _: EntryCategory,
            ) -> Result<Admission, Refusal> {
                Ok(Admission::NewlyAdmitted {
                    operation: operation.clone(),
                    grant: Grant::from_server(
                        intcad_entitlement::GrantId::new("grant_ui_status_fixture"),
                        capability,
                        MonotonicInstant::from_millis(60_000),
                    ),
                })
            }
            fn finalize(&mut self, _: &AuthenticatedHostScope, _: &OperationId, result: BillingResult) -> Result<OperationStatus, Refusal> {
                Ok(match result {
                    BillingResult::FailedNoEffect => OperationStatus::Released,
                    _ => OperationStatus::Charged,
                })
            }
            fn operation(&self, _: &AuthenticatedHostScope, _: &OperationId) -> Result<OperationStatus, Refusal> {
                Ok(OperationStatus::Held)
            }
        }

        struct FixedClock;
        impl MonotonicClock for FixedClock {
            fn now(&self) -> MonotonicInstant {
                MonotonicInstant::from_millis(0)
            }
            fn wall_now(&self) -> SystemTime {
                UNIX_EPOCH
            }
        }

        use solidcraft_ui_egui::control::disposal_test;

        let unavailable = Arc::new(AtomicBool::new(false));
        let scope = active_session().authenticated_scope().unwrap();
        let mut app = SolveApp::new(solidcraft_engine::Session::default(), Default::default());
        let mut budget = BudgetTable::unverified_default();
        budget.set_verified(Capability::Control, EntryCategory::DirectControl, Duration::from_secs(30));
        budget.set_verified(Capability::Mcp, EntryCategory::GuiBridgeMcp, Duration::from_secs(30));
        app.install_budget(budget);
        app.install_commit_authority(
            scope,
            Box::new(ToggleStatusAuthority { unavailable: Arc::clone(&unavailable) }),
            Box::new(FixedClock),
        );

        let (mut admitted, _) =
            solidcraft_ui_egui::ControlRequest::trusted_control("engine.execute", json!({"command":"document.inspect"}));
        disposal_test::admit(&mut app, &mut admitted).expect("the status is available for the baseline admission");
        unavailable.store(true, Ordering::SeqCst);

        // Post-admission UI check (authority_refusal_with, reached through admit_once and
        // commit_decision): a single read, no wait, under 250 ms even if the port stays unavailable.
        let started = Instant::now();
        let refusal = disposal_test::admit(&mut app, &mut admitted).expect_err("a transient status refuses the post-admission check");
        let post = started.elapsed();
        assert_eq!(refusal.code, RefusalCode::AuthUnavailable, "{refusal:?}");
        assert!(post < Duration::from_millis(250), "the post-admission UI check waited {post:?}");

        // Fresh UI pre-check (authority_snapshot_refusal): a single read, no wait.
        let (mut fresh, _) =
            solidcraft_ui_egui::ControlRequest::trusted_control("engine.execute", json!({"command":"document.inspect"}));
        let started = Instant::now();
        let refusal = disposal_test::admit(&mut app, &mut fresh).expect_err("a transient status refuses the Direct Control pre-check");
        let pre = started.elapsed();
        assert_eq!(refusal.code, RefusalCode::AuthUnavailable, "{refusal:?}");
        assert!(pre < Duration::from_millis(250), "the pre-admission UI check waited {pre:?}");

        // The Assistant bridge lane may continue past a transient UI pre-check to its worker's
        // waiting check; with no worker admission supplied, this path still refuses at once and
        // admits nothing.
        let (mut bridge, _) =
            solidcraft_ui_egui::ControlRequest::trusted_bridge("engine.execute", json!({"command":"document.inspect"}));
        let started = Instant::now();
        let refusal = disposal_test::admit(&mut app, &mut bridge).expect_err("no bridge worker supplied an admission");
        let bridged = started.elapsed();
        assert_eq!(refusal.code, RefusalCode::AuthUnavailable, "{refusal:?}");
        assert!(bridged < Duration::from_millis(250), "the bridge pre-check waited {bridged:?}");
        assert!(!disposal_test::has_admission(&bridge), "nothing may be admitted on the UI thread after a transient status");
    }

    #[test]
    fn a_live_minimum_version_refusal_is_visible_until_status_recovers() {
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        let mut old_status = status_body();
        old_status["client"]["supported"] = json!(false);
        old_status["eligible"] = json!(false);
        old_status["reasons"] = json!(["VERSION_UNSUPPORTED"]);
        let product = ScriptedProduct::scripted(vec![
            Ok(WireResponse::new(200, status_body().to_string().into_bytes())),
            Ok(WireResponse::new(201, installation_body().to_string().into_bytes())),
            Ok(WireResponse::new(200, old_status.to_string().into_bytes())),
            Ok(WireResponse::new(200, status_body().to_string().into_bytes())),
        ]);
        let opener = RecordingOpener::default();
        let runtime = harness_runtime(installed_session(), device, product.clone(), Arc::new(VirtualTiming::default()), &opener);
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        port.sign_in().unwrap();
        wait_for_login(&mut port, true);

        let (_, service, _) = port.take_commit_authority().unwrap();
        assert!(!service.status().unwrap().version_supported);
        assert_eq!(port.view().tool_blocked, Some(RefusalCode::VersionUnsupported));
        assert!(service.status().unwrap().version_supported);
        assert_ne!(port.view().tool_blocked, Some(RefusalCode::VersionUnsupported));
        assert_eq!(product.requests().len(), 4, "reading the view adds no network work");
        assert!(opener.urls().is_empty());
    }

    #[test]
    fn sign_in_reports_a_minimum_version_refusal_without_installing_authority() {
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        let mut old_status = status_body();
        old_status["client"]["supported"] = json!(false);
        old_status["eligible"] = json!(false);
        old_status["reasons"] = json!(["VERSION_UNSUPPORTED"]);
        let product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, old_status.to_string().into_bytes()))]);
        let opener = RecordingOpener::default();
        let runtime = harness_runtime(installed_session(), device, product.clone(), Arc::new(VirtualTiming::default()), &opener);
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        port.sign_in().unwrap();
        wait_for_login(&mut port, false);

        assert_eq!(port.view().sign_in_error, Some(RefusalCode::VersionUnsupported));
        assert!(port.take_commit_authority().is_none());
        assert_eq!(product.requests().len(), 1, "no installation bootstrap after version refusal");
        assert!(opener.urls().is_empty());
    }

    #[test]
    fn session_end_clears_the_apps_commit_authority() {
        for action in [Some(Action::SignOut), Some(Action::SwitchAccount), None] {
            let mut port = verified_sign_in_port();
            wait_until("the activation fetch has released its clock", || {
                let _ = port.poll();
                port.active_login.is_some() && port.credit_job.is_none() && port.workers.iter().all(|worker| worker.is_finished())
            });
            // The runtime and installed service share this clock. The handover gives the app
            // a separate handle to the same clock, and teardown drops the service and that handle.
            let runtime_clock = port.runtime.clock.clone().unwrap();
            let prepared = Arc::strong_count(&runtime_clock);
            let mut app = SolveApp::new(solidcraft_engine::Session::default(), Default::default());
            app.account = State::with_port(Box::new(port));
            assert!(poll(&mut app), "the completed sign-in hands authority to the app");
            assert_eq!(Arc::strong_count(&runtime_clock), prepared + 1, "the app holds the service and its clock");
            assert!(!poll(&mut app), "the next frame must not reinstall authority");
            if let Some(action) = action {
                app.account.request(action);
                assert!(!poll(&mut app), "{action:?} must not reinstall authority");
            } else {
                app.end_controlled_session(); // The desktop exit hook closes authority first.
            }
            assert_eq!(Arc::strong_count(&runtime_clock), prepared - 1, "{action:?} must drop both app handles");
            assert!(app.account.take_commit_authority().is_none(), "{action:?} must leave nothing to hand over");
            app.account.shutdown();
        }
    }

    #[test]
    fn a_pending_restart_check_installs_no_commit_authority() {
        let (gate_tx, gate_rx) = channel();
        let mut product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, status_body_for("acct_desktop_0001").to_string().into_bytes()))]);
        let entered = Arc::new(AtomicUsize::new(0));
        let observed = entered.clone();
        let gate_rx = Mutex::new(gate_rx);
        product.on_send(move || {
            observed.fetch_add(1, Ordering::SeqCst);
            gate_rx.lock().unwrap().recv_timeout(Duration::from_secs(5)).unwrap();
        });
        let runtime = restart_runtime(active_session(), product, &RecordingOpener::default());
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);

        wait_for_counter(&entered, 1);
        let _ = port.poll();
        assert!(port.runtime.service.is_none(), "an unfinished online check installs no account service");
        assert!(port.take_commit_authority().is_none(), "a pending check yields no authority");

        gate_tx.send(()).unwrap();
        wait_for_restart(&port);
        let _ = port.poll();
        assert!(port.runtime.service.is_some(), "the completed check installs the account service");
        assert!(port.take_commit_authority().is_some(), "the verified restart yields authority");
        let _ = port.poll();
        assert!(port.take_commit_authority().is_none(), "polling must not replay the same restart proof");
        port.shutdown();
    }

    #[test]
    fn an_unproven_or_mismatched_scope_never_installs_commit_authority() {
        let mut port = verified_sign_in_port();
        let other =
            AuthenticatedHostScope::new(AccountId::new("acct_other"), InstallationId::new("inst_other"), HostSessionBinding::new("binding_other"));
        let unprovable = AuthenticatedHostScope::new(AccountId::new(""), InstallationId::new(""), HostSessionBinding::new(""));
        assert!(!unprovable.is_provable());
        assert!(!port.runtime.install_verified_service_for(&other), "a mismatched scope installs nothing");
        assert!(!port.runtime.install_verified_service_for(&unprovable), "an unprovable scope installs nothing");
        assert!(port.runtime.service.is_some(), "a refused scope does not disturb the proved service");

        port.restored = Some(other);
        assert!(port.take_commit_authority().is_none(), "a conflicting restored scope yields no authority");
        port.restored = None;
        assert!(port.take_commit_authority().is_some(), "the scope the runtime proved still yields authority");
        port.shutdown();
    }

    #[test]
    fn desktop_budget_verifies_only_the_recorded_pairs() {
        use intcad_entitlement::UpperBound;

        let runtime = AccountRuntime::with_session(CredentialSession::without_persistence());
        for capability in Capability::ALL {
            for entry in EntryCategory::CONTROLLED {
                let expected = match (capability, entry) {
                    (Capability::Review, EntryCategory::ReviewPanel) => UpperBound::Verified(Duration::from_secs(600)),
                    (Capability::Control, EntryCategory::DirectControl)
                    | (Capability::Mcp, EntryCategory::HeadlessMcp | EntryCategory::GuiBridgeMcp)
                    | (Capability::Dfm, EntryCategory::CliDfm)
                    | (Capability::Harness, EntryCategory::Mastra) => UpperBound::Verified(Duration::from_secs(280)),
                    _ => UpperBound::Unverified,
                };
                assert_eq!(runtime.budget().bound(capability, entry), expected, "{capability:?}/{entry:?}");
            }
        }
    }

    #[test]
    fn proved_restart_passes_both_review_and_control_bound_gates() {
        let status = status_body_for("acct_desktop_0001").to_string().into_bytes();
        let product = ScriptedProduct::scripted(vec![
            Ok(WireResponse::new(200, status.clone())),
            Ok(WireResponse::new(200, status.clone())),
            Ok(WireResponse::new(200, status)),
        ]);
        let runtime = restart_runtime(active_session(), product, &RecordingOpener::default());
        let startup = runtime.startup();
        let mut app = solidcraft_ui_egui::SolveApp::new(solidcraft_engine::Session::default(), solidcraft_ui_egui::Services::default());
        install(&mut app, runtime, startup);
        assert!(app.account.is_installed(), "the desktop port is installed");
        wait_until("the background restart authority", || poll(&mut app));
        assert!(app.account.view().signed_in, "the online-verified restart is shown");
        assert!(!poll(&mut app), "the next frame cannot reinstall the same authority");

        let operation = OperationId::parse("op_bound_fixture").unwrap();
        let review = solidcraft_ui_egui::dfm_review::start_with_operation(&mut app, operation).unwrap_err();
        // Reaching the journal gate proves both the bound and the verified authority were installed.
        assert_eq!(review, "AUTH_UNAVAILABLE: no durable Review journal is installed; the run cannot be bound before dispatch");
        let (mut control, _) = solidcraft_ui_egui::ControlRequest::trusted_control("engine.execute", json!({"command": "document.inspect"}));
        let control::Outcome::Done(reply) = control::handle(&mut app, &egui::Context::default(), &mut control) else {
            panic!("expected an immediate refusal");
        };
        // Without a journal proving freshness, Control must still establish the original
        // server operation state. This fixture has no settlement credential for it.
        assert_eq!(reply["errorDetails"]["code"], "AuthUnavailable", "{reply}");
        assert_eq!(reply["error"], "the durable operation state is unavailable");

        app.end_controlled_session();
        app.account.shutdown();
    }

    struct NoBilling;

    impl intcad_entitlement::BillingPort for NoBilling {
        fn admit(&mut self, _operation: &OperationId, _capability: Capability, _entry: EntryCategory) -> Result<Grant, Refusal> {
            Err(Refusal::new(RefusalCode::AuthUnavailable, "no billing authority"))
        }

        fn commit(&mut self, _operation: &OperationId, _result: BillingResult) -> Result<BillingResult, Refusal> {
            Err(Refusal::new(RefusalCode::AuthUnavailable, "no billing authority"))
        }

        fn release(&mut self, _operation: &OperationId, _reason: RefusalCode) -> Result<(), Refusal> {
            Ok(())
        }
    }

    #[test]
    fn app_starts_without_account_and_cad_still_works() {
        let app = solidcraft_ui_egui::SolveApp::new(solidcraft_engine::Session::default(), solidcraft_ui_egui::Services::default());
        assert!(!app.account.is_installed());
        assert!(!app.account.view().sign_in_visible);
        let runtime = AccountRuntime::with_session(CredentialSession::without_persistence());
        let (gui, _) = solidcraft_ui_egui::ControlRequest::trusted_gui("engine.execute", json!({"command": "document.inspect"}));
        assert_eq!(gui.entry_category(), EntryCategory::HumanGuiFree);
        assert!(matches!(control::admit_control_request(&gui, runtime.budget(), &mut NoBilling), Admission::Allowed));
    }

    #[test]
    fn desktop_control_is_direct_and_requires_the_unverified_bound() {
        let (request, _) = solidcraft_ui_egui::ControlRequest::trusted_control("engine.execute", json!({"command": "document.inspect"}));
        assert_eq!(request.entry_category(), EntryCategory::DirectControl);
        assert!(matches!(
            control::admit_control_request(&request, &BudgetTable::unverified_default(), &mut NoBilling),
            Admission::Refused(Refusal { code: RefusalCode::UnsafeToStart, .. })
        ));
    }

    #[derive(Default)]
    struct GateState {
        started: bool,
        gate: Option<Receiver<()>>,
    }

    #[derive(Clone, Default)]
    struct ScriptedDeviceTransport {
        state: Arc<Mutex<GateState>>,
        blocked: bool,
        token_error: Option<&'static str>,
    }

    impl ScriptedDeviceTransport {
        fn blocked(gate: Receiver<()>) -> Self {
            Self { state: Arc::new(Mutex::new(GateState { gate: Some(gate), ..GateState::default() })), blocked: true, token_error: None }
        }

        fn expired() -> Self {
            Self { token_error: Some("expired_token"), ..Self::default() }
        }
    }

    impl DeviceCodeTransport for ScriptedDeviceTransport {
        fn post(&self, _url: &str, _content_type: &str, _body: &[u8]) -> Result<(u16, Vec<u8>), CredentialError> {
            let mut state = self.state.lock().map_err(|_| store_error())?;
            if !state.started {
                state.started = true;
                return Ok((
                    200,
                    json!({
                        "device_code": "device_code_SECRET_000000000000000000000000",
                        "user_code": "BCDF-GHJK",
                        "verification_uri": "https://auth.example/device",
                        "verification_uri_complete": "https://auth.example/device?user_code=BCDF-GHJK",
                        "expires_in": 300,
                        "interval": 1
                    })
                    .to_string()
                    .into_bytes(),
                ));
            }
            if self.blocked {
                let gate = state.gate.take();
                drop(state);
                if let Some(gate) = gate {
                    let _ = gate.recv();
                }
            }
            if let Some(error) = self.token_error {
                return Ok((400, json!({"error": error}).to_string().into_bytes()));
            }
            Ok((
                200,
                json!({
                    "user": {"id": "user_0001"},
                    "access_token": "access_token_SECRET_000000000000000000000000",
                    "refresh_token": "refresh_token_test",
                    "expires_in": 600
                })
                .to_string()
                .into_bytes(),
            ))
        }
    }

    #[derive(Clone, Default)]
    struct SequenceDeviceTransport {
        responses: Arc<Mutex<VecDeque<Result<(u16, Vec<u8>), CredentialError>>>>,
    }

    impl SequenceDeviceTransport {
        fn with_responses(polls: Vec<(u16, Value)>) -> Self {
            let mut responses = VecDeque::new();
            responses.push_back(Ok((
                200,
                json!({
                    "device_code": "device_code_SECRET_000000000000000000000000",
                    "user_code": "BCDF-GHJK",
                    "verification_uri": "https://auth.example/device",
                    "expires_in": 300,
                    "interval": 1
                })
                .to_string()
                .into_bytes(),
            )));
            for (status, poll) in polls {
                responses.push_back(Ok((status, poll.to_string().into_bytes())));
            }
            Self { responses: Arc::new(Mutex::new(responses)) }
        }
    }

    impl DeviceCodeTransport for SequenceDeviceTransport {
        fn post(&self, _url: &str, _content_type: &str, _body: &[u8]) -> Result<(u16, Vec<u8>), CredentialError> {
            self.responses.lock().map_err(|_| store_error())?.pop_front().unwrap_or_else(|| Err(store_error()))
        }
    }

    #[derive(Clone, Default)]
    struct ScriptedExchange {
        calls: Arc<AtomicUsize>,
        reject_first: bool,
    }

    impl ScriptedExchange {
        fn accepting() -> Self {
            Self { calls: Arc::new(AtomicUsize::new(0)), reject_first: false }
        }

        fn rejecting_once() -> Self {
            Self { calls: Arc::new(AtomicUsize::new(0)), reject_first: true }
        }
    }

    impl ProductSessionExchange for ScriptedExchange {
        fn exchange(&self, _provider: &ProviderSession) -> Result<ProductSession, ProductExchangeError> {
            let call = self.calls.fetch_add(1, Ordering::SeqCst);
            if self.reject_first && call == 0 {
                return Err(ProductExchangeError::Rejected);
            }
            Ok(ProductSession::from_trusted_exchange("acct_desktop0001", Secret::new("product_session_test_0000000000"), None))
        }
    }

    #[derive(Clone, Default)]
    struct RecordingBrowser {
        opened: Arc<Mutex<Vec<String>>>,
    }

    impl BrowserLauncher for RecordingBrowser {
        fn open(&self, url: &str, allowed_origin: &str) -> Result<(), Refusal> {
            if !trusted_browser_url(url, allowed_origin) {
                return Err(account_unavailable("the test browser refused a foreign origin"));
            }
            self.opened.lock().map_err(|_| account_unavailable("browser test lock"))?.push(url.to_owned());
            Ok(())
        }
    }

    fn test_config() -> DesktopAccountConfig {
        DesktopAccountConfig::new("client_test", "https://product.example", "https://auth.example").expect("test configuration")
    }

    fn foreign_config() -> DesktopAccountConfig {
        DesktopAccountConfig::new("client_test", "https://product.example", "https://auth.allowed.example").expect("test configuration")
    }

    fn config_port(config: DesktopAccountConfig, browser: RecordingBrowser, runner: LoginRunner, store: &TestStore) -> DesktopAccountPort {
        let runtime = fixture_runtime(CredentialSession::new(Box::new(store.clone())), config, &TestStore::default(), ScriptedProduct::default());
        let startup = runtime.startup();
        DesktopAccountPort::new(runtime, &startup).with_seams(Arc::new(browser), runner)
    }

    fn fixture_bootstrap() -> ScriptedProduct {
        ScriptedProduct::scripted(vec![Ok(WireResponse::new(201, installation_body().to_string().into_bytes()))])
    }

    fn test_runner(transport: ScriptedDeviceTransport, exchange: ScriptedExchange) -> (LoginRunner, Arc<AtomicUsize>) {
        let attempts = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&attempts);
        let runner: LoginRunner = Arc::new(move |mut task| {
            task.bootstrap_transport = Some(Box::new(fixture_bootstrap()));
            counter.fetch_add(1, Ordering::SeqCst);
            let transport = transport.clone();
            let exchange = exchange.clone();
            std::thread::Builder::new()
                .name("intcad-account-login-test".into())
                .spawn(move || {
                    run_login(task, transport, &exchange, &no_wait);
                })
                .map_err(|_| account_unavailable("the test sign-in worker could not start"))
        });
        (runner, attempts)
    }

    fn no_wait(_duration: Duration, _deadline: Instant, _canceled: &dyn Fn() -> bool) -> bool {
        true
    }

    fn sequence_runner(transports: Vec<ScriptedDeviceTransport>, exchange: ScriptedExchange) -> (LoginRunner, Arc<AtomicUsize>) {
        let attempts = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&attempts);
        let transports = Arc::new(Mutex::new(transports));
        let runner: LoginRunner = Arc::new(move |mut task| {
            task.bootstrap_transport = Some(Box::new(fixture_bootstrap()));
            let transport = transports.lock().map_err(|_| account_unavailable("test transport lock"))?.remove(0);
            counter.fetch_add(1, Ordering::SeqCst);
            let exchange = exchange.clone();
            std::thread::Builder::new()
                .name("intcad-account-login-test".into())
                .spawn(move || {
                    run_login(task, transport, &exchange, &no_wait);
                })
                .map_err(|_| account_unavailable("the test sign-in worker could not start"))
        });
        (runner, attempts)
    }

    fn wait_for_login(port: &mut DesktopAccountPort, signed_in: bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            let _ = AccountPort::poll(port);
            if port.view().signed_in == signed_in && !port.view().sign_in_state.pending() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the sign-in worker did not reach signed_in={signed_in}");
    }

    fn login_port(browser: RecordingBrowser, runner: LoginRunner, store: &TestStore) -> DesktopAccountPort {
        let runtime =
            fixture_runtime(CredentialSession::new(Box::new(store.clone())), test_config(), &TestStore::default(), ScriptedProduct::default());
        let startup = runtime.startup();
        DesktopAccountPort::new(runtime, &startup).with_seams(Arc::new(browser), runner)
    }

    #[test]
    fn explicit_sign_in_verifies_the_product_before_persisting_and_never_launches_a_browser() {
        let store = TestStore::default();
        let browser = RecordingBrowser::default();
        let exchange = ScriptedExchange::accepting();
        let (runner, attempts) = test_runner(ScriptedDeviceTransport::default(), exchange.clone());
        let mut port = login_port(browser.clone(), runner, &store);

        port.sign_in().unwrap();
        wait_for_login(&mut port, true);
        assert_eq!(attempts.load(Ordering::SeqCst), 1, "one explicit action starts one attempt");
        assert_eq!(exchange.calls.load(Ordering::SeqCst), 1, "the provider was verified once");
        assert!(browser.opened.lock().unwrap().is_empty(), "sign-in launched a browser without a click");
        assert!(port.runtime.credentials.product_session_active(), "the verified session was persisted");
        assert!(port.runtime.credentials.authenticated_scope().is_some(), "bootstrap persisted the installation binding");
        assert_eq!(port.view().account_label.as_deref(), Some("acct_desktop0001"));
        assert!(!port.view().chat_available, "verification alone does not grant chat or execution authority");
    }

    #[test]
    fn expired_sign_in_is_explicitly_retryable() {
        let store = TestStore::default();
        let browser = RecordingBrowser::default();
        let exchange = ScriptedExchange::accepting();
        let (runner, attempts) = sequence_runner(vec![ScriptedDeviceTransport::expired(), ScriptedDeviceTransport::default()], exchange);
        let mut port = login_port(browser, runner, &store);

        port.sign_in().unwrap();
        wait_for_login(&mut port, false);
        assert_eq!(port.view().sign_in_state, SignInState::Expired);
        assert!(port.view().sign_in_challenge_received);
        assert!(port.view().sign_in_prompt.is_none());

        // A second explicit click starts a fresh attempt instead of replaying the old one.
        port.sign_in().unwrap();
        wait_for_login(&mut port, true);
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn canceling_a_waiting_attempt_prevents_late_persistence() {
        let store = TestStore::default();
        let browser = RecordingBrowser::default();
        let exchange = ScriptedExchange::accepting();
        let (gate_tx, gate_rx) = channel();
        let (runner, _) = test_runner(ScriptedDeviceTransport::blocked(gate_rx), exchange.clone());
        let mut port = login_port(browser, runner, &store);

        port.sign_in().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while port.view().sign_in_prompt.is_none() && Instant::now() < deadline {
            let _ = AccountPort::poll(&mut port);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(port.view().sign_in_prompt.is_some(), "the provider prompt arrived");
        port.open_sign_in_browser().unwrap();
        AccountPort::cancel_sign_in(&mut port).unwrap();
        gate_tx.send(()).unwrap();
        port.shutdown();

        assert_eq!(exchange.calls.load(Ordering::SeqCst), 0, "a canceled attempt never reached verification");
        assert!(!port.runtime.credentials.product_session_active());
        assert_eq!(port.runtime.credentials.provider_account(), None);
        assert!(!port.view().signed_in);
    }

    #[test]
    fn auto_open_expires_after_15_s() {
        let intent_at = Instant::now();
        assert!(auto_open_due(intent_at, intent_at), "an intent is due at the trusted press");
        assert!(auto_open_due(intent_at, intent_at + Duration::from_secs(15)), "the window includes 15 seconds");
        assert!(!auto_open_due(intent_at, intent_at + Duration::from_millis(15_001)), "the window closes after 15 seconds");
        assert!(!auto_open_due(intent_at, intent_at + Duration::from_secs(60)));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn account_browser_launcher_suppresses_child_diagnostics() {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        use std::process::Command;

        const CHILD: &str = "INTCAD_TEST_BROWSER_LAUNCH_CHILD";
        if std::env::var_os(CHILD).is_some() {
            SystemBrowserLauncher.open("https://auth.example/device?user_code=TEST-CODE", "https://auth.example").unwrap();
            return;
        }

        let scratch = IdentityScratch::new();
        let opener = scratch.0.join("xdg-open");
        fs::write(
            &opener,
            "#!/bin/sh\n\
             printf '%s\\n' \"$1\"\n\
             printf '%s\\n' \"$1\" >&2\n\
             if [ /proc/self/fd/0 -ef /dev/null ]; then : > stdin-null; fi\n\
             : > launched\n",
        )
        .unwrap();
        fs::set_permissions(&opener, fs::Permissions::from_mode(0o700)).unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "account::tests::account_browser_launcher_suppresses_child_diagnostics", "--nocapture"])
            .current_dir(&scratch.0)
            .env("PATH", &scratch.0)
            .env(CHILD, "1")
            .stdin(std::process::Stdio::piped())
            .output()
            .unwrap();
        assert!(output.status.success());
        wait_until("the launcher fixture ran", || scratch.0.join("launched").is_file());
        assert!(!String::from_utf8_lossy(&output.stdout).contains("TEST-CODE"), "launcher stdout must not carry the code");
        assert!(!String::from_utf8_lossy(&output.stderr).contains("TEST-CODE"), "launcher stderr must not carry the code");
        assert!(scratch.0.join("stdin-null").is_file(), "the launcher cannot read the app's stdin");
    }

    #[test]
    fn account_browser_window_uses_code_arrival_even_when_polling_is_late() {
        let store = TestStore::default();
        let browser = RecordingBrowser::default();
        let (release, gate) = channel();
        let (runner, _) = test_runner(ScriptedDeviceTransport::blocked(gate), ScriptedExchange::accepting());
        let mut port = login_port(browser.clone(), runner, &store);
        let pressed_at = Instant::now() - Duration::from_millis(15_400);
        port.sign_in_with_browser(pressed_at).unwrap();
        wait_until("worker published the challenge", || port.login_status.lock().unwrap().phase == LoginPhase::Waiting);
        port.login_status.lock().unwrap().challenge.as_mut().unwrap().received_at = pressed_at + Duration::from_millis(14_500);
        port.poll();
        port.finish_actions();
        port.finish_actions();
        let opened = browser.opened.lock().unwrap().len();
        drop(release);
        port.shutdown();
        assert_eq!(opened, 1, "a challenge received within the press window can open after the observation deadline");
    }

    #[test]
    fn account_browser_rejects_a_waiting_challenge_past_the_worker_deadline() {
        let opener = RecordingOpener::default();
        let device = ScriptedDevice::scripted(vec![(200, device_body_until(2)), (200, token_body())]);
        let (release, gate) = channel();
        device.hold_token_success(gate);
        let runtime = harness_runtime(installed_session(), device.clone(), ScriptedProduct::ok(), Arc::new(VirtualTiming::default()), &opener);
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        port.sign_in_with_browser(Instant::now()).unwrap();
        wait_for_counter(&device.authorized_waiting, 1);
        // Model a wall clock that still reports the challenge as valid while the worker is
        // blocked in a provider poll. Wait past the lifetime without retiring the challenge.
        let deadline = {
            let mut status = port.login_status.lock().unwrap();
            let challenge = status.challenge.as_mut().unwrap();
            challenge.prompt.expires_at = Timestamp(unix_seconds() + 300);
            challenge.deadline
        };
        wait_until("the worker deadline elapsed", || Instant::now() >= deadline);
        port.poll();
        assert_eq!(port.view().sign_in_state, SignInState::Waiting);
        port.finish_actions();
        assert_eq!(port.open_sign_in_browser().unwrap_err().code, RefusalCode::AuthRequired);
        let opened = opener.urls().len();
        port.cancel_sign_in().unwrap();
        drop(release);
        port.shutdown();
        assert_eq!(opened, 0, "the monotonic expiry wins even when the wall-clock timestamp is still in the future");
    }

    #[test]
    fn account_browser_window_starts_at_press_even_if_dispatch_is_delayed() {
        use solidcraft_ui_egui::account::{Action, State};

        let store = TestStore::default();
        let browser = RecordingBrowser::default();
        let (release, gate) = channel();
        let (runner, _) = test_runner(ScriptedDeviceTransport::blocked(gate), ScriptedExchange::accepting());
        let port = login_port(browser.clone(), runner, &store);
        let worker_status = Arc::clone(&port.login_status);
        let mut state = State::with_port(Box::new(port));
        let pressed_at = Instant::now() - Duration::from_secs(16);
        state.request(Action::SignInWithBrowser { pressed_at });
        state.process_actions();
        wait_until("worker published the challenge", || worker_status.lock().unwrap().phase == LoginPhase::Waiting);
        state.process_actions();
        assert_eq!(state.view().sign_in_state, SignInState::Waiting, "the delayed dispatch still starts sign-in");
        let opened = browser.opened.lock().unwrap().len();
        drop(release);
        state.shutdown();
        assert_eq!(opened, 0, "the provider responded after the press window had closed");
    }

    #[test]
    fn account_cancel_queued_as_the_code_arrives_prevents_auto_open() {
        use solidcraft_ui_egui::account::{Action, State};

        let store = TestStore::default();
        let browser = RecordingBrowser::default();
        let (release, gate) = channel();
        let (runner, _) = test_runner(ScriptedDeviceTransport::blocked(gate), ScriptedExchange::accepting());
        let mut port = login_port(browser.clone(), runner, &store);
        port.sign_in_with_browser(Instant::now()).unwrap();
        wait_until("worker published the challenge", || port.login_status.lock().unwrap().phase == LoginPhase::Waiting);
        let mut state = State::with_port(Box::new(port));
        state.request(Action::CancelSignIn);
        state.process_actions();
        let opened = browser.opened.lock().unwrap().len();
        drop(release);
        state.shutdown();
        assert_eq!(opened, 0, "the queued cancel spends the attempt before it can launch");
        assert_eq!(state.view().sign_in_state, SignInState::Idle);
    }

    #[test]
    fn account_switch_starts_when_cleanup_completes_after_pending_check() {
        let store = TestStore::default();
        let opener = RecordingOpener::default();
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        let (release, gate) = channel();
        device.hold_token_success(gate);
        let product = ScriptedProduct::scripted(vec![ok_status("acct_desktop_0001")]);
        let mut port = signed_in_switch_port(&store, device, product, &opener);
        wait_until("the restored account", || {
            port.poll();
            port.view().signed_in
        });
        port.switch_account().unwrap();
        wait_for_cleanup(&port);
        // Reproduce the early-return path in poll: it already saw cleanup as pending when the
        // completion arrived, so its only action this tick is to adopt that cleanup.
        let view = port.poll_cleanup().unwrap();
        drop(release);
        port.shutdown();
        assert_eq!(view.sign_in_state, SignInState::Starting);
    }

    #[test]
    fn trusted_sign_in_opens_the_browser_once_when_the_code_arrives() {
        let opener = RecordingOpener::default();
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        let (release, gate) = channel::<()>();
        device.hold_token_success(gate);
        let runtime = harness_runtime(installed_session(), device, ScriptedProduct::ok(), Arc::new(VirtualTiming::default()), &opener);
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);

        port.sign_in_with_browser(Instant::now()).unwrap();
        wait_until("the provider code", || {
            let _ = AccountPort::poll(&mut port);
            let _ = port.finish_actions();
            port.view().sign_in_browser_opened
        });
        let urls = opener.urls();
        assert_eq!(urls.len(), 1, "one trusted press opens the browser once");
        assert_eq!(urls[0], "https://auth.example/device?user_code=BCDF-GHJK", "the opened page carries the code");
        assert!(port.view().sign_in_browser_opened, "the waiting panel can say Open page again");
        let _ = AccountPort::poll(&mut port);
        let _ = port.finish_actions();
        assert_eq!(opener.urls().len(), 1, "later ticks do not open the page again");

        release.send(()).unwrap();
        wait_for_login(&mut port, true);
        port.shutdown();
    }

    #[test]
    fn plain_sign_in_never_opens_the_browser() {
        let opener = RecordingOpener::default();
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        let (release, gate) = channel::<()>();
        device.hold_token_success(gate);
        let runtime = harness_runtime(installed_session(), device, ScriptedProduct::ok(), Arc::new(VirtualTiming::default()), &opener);
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);

        port.sign_in().unwrap();
        wait_until("the provider code", || {
            let _ = AccountPort::poll(&mut port);
            port.view().sign_in_prompt.is_some()
        });
        let _ = AccountPort::poll(&mut port);
        assert!(opener.urls().is_empty(), "a plain sign-in carries no browser intent");
        assert!(!port.view().sign_in_browser_opened);

        release.send(()).unwrap();
        wait_for_login(&mut port, true);
        port.shutdown();
    }

    #[test]
    fn cancelled_attempt_does_not_open() {
        let opener = RecordingOpener::default();
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        let (release, gate) = channel::<()>();
        device.hold_token_success(gate);
        let runtime = harness_runtime(installed_session(), device, ScriptedProduct::ok(), Arc::new(VirtualTiming::default()), &opener);
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);

        port.sign_in_with_browser(Instant::now()).unwrap();
        wait_until("the provider code", || matches!(port.login_status.lock().unwrap().phase, LoginPhase::Waiting));
        AccountPort::cancel_sign_in(&mut port).unwrap();
        let _ = AccountPort::poll(&mut port);
        assert!(opener.urls().is_empty(), "a cancelled attempt has no browser intent");
        assert!(!port.view().sign_in_browser_opened);

        drop(release);
        port.shutdown();
    }

    #[test]
    fn switch_account_revokes_and_starts_sign_in() {
        let opener = RecordingOpener::default();
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        let (release, gate) = channel::<()>();
        device.hold_token_success(gate);
        let product = ScriptedProduct::scripted(vec![
            ok_status("acct_desktop_0001"),
            ok_status("acct_desktop_0001"),
            Ok(WireResponse::new(201, installation_body().to_string().into_bytes())),
            ok_status("acct_desktop_0001"),
        ]);
        let runtime = harness_runtime(active_session(), device, product, Arc::new(VirtualTiming::default()), &opener);
        if let Some((scope, bearer)) = runtime.authenticated_scope().zip(WireCredentials::product_session(&runtime.credentials)) {
            seed_identity(runtime.identity.as_ref().unwrap(), &scope, bearer);
        }
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_until("the restored account", || {
            let _ = port.poll();
            port.view().signed_in
        });
        assert_eq!(port.login_attempt, 0, "a restored session has no explicit sign-in attempt");
        let revoked = port.view().account_label.clone();

        port.switch_account_with_browser(Instant::now()).unwrap();
        assert_eq!(port.take_lifecycle_event(), Some(LifecycleEvent::AccountSwitched));
        wait_for_cleanup(&port);
        wait_until("the switch sign-in attempt", || {
            let _ = port.poll();
            port.login_attempt > 0
        });
        wait_until("the switch sign-in code", || {
            let _ = port.poll();
            let _ = port.finish_actions();
            port.view().sign_in_browser_opened
        });
        assert!(port.view().switch_account_pending, "the waiting panel shows the switch hint");
        assert!(port.view().sign_in_browser_opened, "the switch press carries the same browser intent");
        let urls = opener.urls();
        assert_eq!(urls.len(), 1, "the switch opens the verified page once");
        assert_eq!(urls[0], "https://auth.example/device?user_code=BCDF-GHJK", "the switched page carries the code");

        release.send(()).unwrap();
        wait_for_login(&mut port, true);
        assert_eq!(port.view().account_label, revoked, "the scripted provider returned the revoked account");
        assert!(port.view().same_account_returned, "the panel can later say Still signed in as …");
        port.shutdown();
    }

    #[test]
    fn plain_switch_account_opens_no_browser() {
        let opener = RecordingOpener::default();
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        let (release, gate) = channel::<()>();
        device.hold_token_success(gate);
        let product = ScriptedProduct::scripted(vec![ok_status("acct_desktop_0001")]);
        let runtime = harness_runtime(active_session(), device, product, Arc::new(VirtualTiming::default()), &opener);
        if let Some((scope, bearer)) = runtime.authenticated_scope().zip(WireCredentials::product_session(&runtime.credentials)) {
            seed_identity(runtime.identity.as_ref().unwrap(), &scope, bearer);
        }
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_until("the restored account", || {
            let _ = port.poll();
            port.view().signed_in
        });

        port.switch_account().unwrap();
        wait_for_cleanup(&port);
        wait_until("the plain switch sign-in", || {
            let _ = port.poll();
            port.view().sign_in_prompt.is_some()
        });
        assert!(opener.urls().is_empty(), "a plain switch press starts no browser intent");
        assert!(!port.view().sign_in_browser_opened);
        AccountPort::cancel_sign_in(&mut port).unwrap();
        drop(release);
        port.shutdown();
    }

    #[test]
    fn sign_out_during_a_pending_switch_drops_it() {
        let store = TestStore::default();
        let opener = RecordingOpener::default();
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        let product = ScriptedProduct::scripted(vec![ok_status("acct_desktop_0001")]);
        let mut port = signed_in_switch_port(&store, device, product, &opener);
        wait_until("the restored account", || {
            let _ = port.poll();
            port.view().signed_in
        });

        port.switch_account_with_browser(Instant::now()).unwrap();
        wait_for_cleanup(&port);
        assert!(port.view().sign_out_pending, "the switch cleanup still owns the view");
        // `sign_out` is the same port path the panel's Retry sign out uses.
        port.sign_out().unwrap();
        let before = port.login_attempt;
        wait_for_cleanup(&port);
        for _ in 0..3 {
            let _ = port.poll();
        }
        assert_eq!(port.login_attempt, before, "a sign-out retires the pending switch");
        assert!(opener.urls().is_empty(), "the retired switch opens no page");
        port.shutdown();
    }

    #[test]
    fn a_failed_switch_cleanup_starts_nothing_after_retry_sign_out() {
        let store = TestStore::default();
        let opener = RecordingOpener::default();
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        let product = ScriptedProduct::scripted(vec![ok_status("acct_desktop_0001")]);
        let mut port = signed_in_switch_port(&store, device, product, &opener);
        wait_until("the restored account", || {
            let _ = port.poll();
            port.view().signed_in
        });

        store.fail_delete.store(true, Ordering::SeqCst);
        port.switch_account_with_browser(Instant::now()).unwrap();
        wait_until("the failed cleanup", || {
            let _ = port.poll();
            port.cleanup.lock().unwrap().error.is_some()
        });
        assert!(port.view().sign_out_error.is_some(), "the panel offers Retry sign out");
        assert!(opener.urls().is_empty(), "the failed revocation opened no page");

        store.fail_delete.store(false, Ordering::SeqCst);
        port.sign_out().unwrap();
        let before = port.login_attempt;
        wait_for_cleanup(&port);
        for _ in 0..3 {
            let _ = port.poll();
        }
        assert_eq!(port.login_attempt, before, "Retry sign out starts no sign-in");
        assert!(opener.urls().is_empty(), "a stale switch intent never opens the browser");
        port.shutdown();
    }

    #[test]
    fn a_switch_retry_keeps_the_same_account_context() {
        let store = TestStore::default();
        let opener = RecordingOpener::default();
        let device = ScriptedDevice::scripted(vec![
            (200, device_body()),
            (400, json!({"error": "expired_token"})),
            (200, device_body()),
            (200, token_body()),
        ]);
        let (release, gate) = channel::<()>();
        device.hold_token_success(gate);
        let product = ScriptedProduct::scripted(vec![
            ok_status("acct_desktop_0001"),
            ok_status("acct_desktop_0001"),
            Ok(WireResponse::new(201, installation_body().to_string().into_bytes())),
            ok_status("acct_desktop_0001"),
        ]);
        let mut port = signed_in_switch_port(&store, device, product, &opener);
        wait_until("the restored account", || {
            let _ = port.poll();
            port.view().signed_in
        });
        let revoked = port.view().account_label.clone();

        port.switch_account_with_browser(Instant::now()).unwrap();
        wait_for_cleanup(&port);
        wait_until("the expired switch attempt", || {
            let _ = port.poll();
            port.login_attempt > 0 && port.view().sign_in_state == SignInState::Expired
        });
        let opened_before = opener.urls().len();

        // The panel's Try again is the explicit retry path.
        port.retry_sign_in(Some(Instant::now())).unwrap();
        wait_until("the retried switch prompt", || {
            let _ = port.poll();
            let _ = port.finish_actions();
            port.view().sign_in_browser_opened
        });
        assert!(port.view().switch_account_pending, "the retry keeps the switch hint");
        release.send(()).unwrap();
        wait_for_login(&mut port, true);
        assert_eq!(port.view().account_label, revoked, "the provider returned the revoked account");
        assert!(port.view().same_account_returned, "the retry still exposes the same-account flag");
        assert!(opener.urls().len() > opened_before, "the retry press opens the page");
        port.shutdown();
    }

    #[test]
    fn a_prompt_sign_in_after_a_failed_switch_does_not_adopt_the_context() {
        for with_browser in [false, true] {
            let store = TestStore::default();
            let opener = RecordingOpener::default();
            let device = ScriptedDevice::scripted(vec![
                (200, device_body()),
                (400, json!({"error": "expired_token"})),
                (200, device_body()),
                (200, token_body()),
            ]);
            let (release, gate) = channel::<()>();
            device.hold_token_success(gate);
            let product = ScriptedProduct::scripted(vec![
                ok_status("acct_desktop_0001"),
                ok_status("acct_desktop_0001"),
                Ok(WireResponse::new(201, installation_body().to_string().into_bytes())),
                ok_status("acct_desktop_0001"),
            ]);
            let mut port = signed_in_switch_port(&store, device, product, &opener);
            wait_until("the restored account", || {
                let _ = port.poll();
                port.view().signed_in
            });
            let revoked = port.view().account_label.clone();

            port.switch_account_with_browser(Instant::now()).unwrap();
            wait_for_cleanup(&port);
            wait_until("the expired switch attempt", || {
                let _ = port.poll();
                port.login_attempt > 0 && port.view().sign_in_state == SignInState::Expired
            });
            let opened_before = opener.urls().len();

            // A Chat/Review prompt press is a fresh start, not the panel's Try again.
            if with_browser {
                port.sign_in_with_browser(Instant::now()).unwrap();
            } else {
                port.sign_in().unwrap();
            }
            wait_until("the prompt-style sign-in code", || {
                let _ = port.poll();
                let _ = port.finish_actions();
                let view = port.view();
                view.sign_in_prompt.is_some() && (!with_browser || view.sign_in_browser_opened)
            });
            assert!(
                !port.view().switch_account_pending,
                "a prompt-style start shows no switch hint (browser={with_browser})"
            );
            assert!(
                port.switch_retry.is_none() && port.switch_from.is_none(),
                "a prompt-style start consumes or drops the switch context"
            );

            release.send(()).unwrap();
            wait_for_login(&mut port, true);
            assert_eq!(port.view().account_label, revoked);
            assert!(
                !port.view().same_account_returned,
                "a prompt-style start does not claim the switch confirmation (browser={with_browser})"
            );
            if with_browser {
                assert!(opener.urls().len() > opened_before, "the trusted prompt press opens the page");
            } else {
                assert_eq!(opener.urls().len(), opened_before, "a plain prompt press opens nothing");
            }
            port.shutdown();
        }
    }

    #[test]
    fn a_failed_retry_spawn_keeps_the_switch_context() {
        let store = TestStore::default();
        let opener = RecordingOpener::default();
        let device = ScriptedDevice::scripted(vec![
            (200, device_body()),
            (400, json!({"error": "expired_token"})),
            (200, device_body()),
            (200, token_body()),
        ]);
        let (release, gate) = channel::<()>();
        device.hold_token_success(gate);
        let product = ScriptedProduct::scripted(vec![
            ok_status("acct_desktop_0001"),
            ok_status("acct_desktop_0001"),
            Ok(WireResponse::new(201, installation_body().to_string().into_bytes())),
            ok_status("acct_desktop_0001"),
        ]);
        let mut port = signed_in_switch_port(&store, device, product, &opener);
        wait_until("the restored account", || {
            let _ = port.poll();
            port.view().signed_in
        });
        let revoked = port.view().account_label.clone();

        port.switch_account_with_browser(Instant::now()).unwrap();
        wait_for_cleanup(&port);
        wait_until("the expired switch attempt", || {
            let _ = port.poll();
            port.login_attempt > 0 && port.view().sign_in_state == SignInState::Expired
        });

        // The first retry's worker cannot start; the context must survive for the next Try again.
        let working = Arc::clone(&port.runner);
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        port.runner = Arc::new(move |task| {
            if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                Err(account_unavailable("the test sign-in worker could not start"))
            } else {
                working(task)
            }
        });
        let error = port.retry_sign_in(Some(Instant::now())).unwrap_err();
        assert_eq!(error.code, RefusalCode::AuthUnavailable);
        assert!(port.view().sign_in_state == SignInState::Failed, "the panel still offers Try again");
        assert_eq!(port.switch_retry, revoked, "the failed retry keeps the revoked account id");
        assert!(port.open_when_ready.is_none(), "a failed retry leaves no browser intent");

        port.retry_sign_in(Some(Instant::now())).unwrap();
        wait_until("the retried switch prompt", || {
            let _ = port.poll();
            port.view().sign_in_prompt.is_some()
        });
        assert!(port.view().switch_account_pending, "the next Try again keeps the switch hint");
        release.send(()).unwrap();
        wait_for_login(&mut port, true);
        assert!(port.view().same_account_returned, "the completed retry reports the same account");
        port.shutdown();
    }

    fn signed_in_switch_port(
        store: &TestStore,
        device: ScriptedDevice,
        product: ScriptedProduct,
        opener: &RecordingOpener,
    ) -> DesktopAccountPort {
        let runtime = harness_runtime(activate_session(store), device, product, Arc::new(VirtualTiming::default()), opener);
        if let Some((scope, bearer)) = runtime.authenticated_scope().zip(WireCredentials::product_session(&runtime.credentials)) {
            seed_identity(runtime.identity.as_ref().unwrap(), &scope, bearer);
        }
        let startup = runtime.startup();
        DesktopAccountPort::new(runtime, &startup)
    }

    #[test]
    fn failed_switch_revocation_opens_nothing() {
        let opener = RecordingOpener::default();
        let product = ScriptedProduct::scripted(vec![ok_status("acct_desktop_0001")]);
        let runtime = harness_runtime(active_session(), ScriptedDevice::default(), product, Arc::new(VirtualTiming::default()), &opener);
        if let Some((scope, bearer)) = runtime.authenticated_scope().zip(WireCredentials::product_session(&runtime.credentials)) {
            seed_identity(runtime.identity.as_ref().unwrap(), &scope, bearer);
        }
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_until("the restored account", || {
            let _ = port.poll();
            port.view().signed_in
        });

        let cleanup = Arc::clone(&port.cleanup);
        {
            let _held = cleanup.lock().unwrap();
            let error = port.switch_account().unwrap_err();
            assert_eq!(error.code, RefusalCode::AuthUnavailable);
        }
        let _ = port.poll();
        assert_eq!(port.login_attempt, 0, "a failed revocation starts no sign-in");
        assert!(opener.urls().is_empty(), "a failed revocation starts nothing that could open a browser");
        assert!(port.view().signed_in, "the existing failed-switch flow keeps the session");
        port.shutdown();
    }

    #[test]
    fn cancel_after_commit_is_refused_and_sign_out_remains_the_lifecycle_transition() {
        let store = TestStore::default();
        let browser = RecordingBrowser::default();
        let exchange = ScriptedExchange::accepting();
        let (runner, _) = test_runner(ScriptedDeviceTransport::default(), exchange);
        let mut port = login_port(browser, runner, &store);
        port.sign_in().unwrap();
        wait_for_login(&mut port, true);
        let error = AccountPort::cancel_sign_in(&mut port).unwrap_err();
        assert_eq!(error.code, RefusalCode::AuthUnavailable, "a completed sign-in was reported as canceled");
        assert!(port.runtime.credentials.product_session_active(), "the committed session is not deleted");
        port.sign_out().unwrap();
        wait_for_cleanup(&port);
        assert!(!port.runtime.credentials.product_session_active());
        assert!(!port.view().signed_in);
    }

    fn authorized_token() -> Value {
        json!({"user": {"id": "user_0001"}, "access_token": "access_token_SECRET_000000000000000000000000", "refresh_token": "refresh_token_test", "expires_in": 600})
    }

    fn direct_task(config: &DesktopAccountConfig, store: &TestStore, root: &Path, attempt: u64) -> LoginTask {
        LoginTask {
            attempt,
            client: config.client.clone(),
            connection: config.product.clone(),
            verification_origin: config.verification_origin.clone(),
            credentials: CredentialSession::new(Box::new(store.clone())),
            identity: identity_fixture(config, store, root, ScriptedProduct::default()),
            status: Arc::new(Mutex::new(LoginStatus { attempt, phase: LoginPhase::Starting, ..LoginStatus::default() })),
            persist_gate: Arc::new(Mutex::new(())),
            bootstrap_transport: Some(Box::new(fixture_bootstrap())),
        }
    }

    #[test]
    fn provider_slow_down_interval_is_honoured_and_cancellation_is_interruptible() {
        let store = TestStore::default();
        let config = test_config();
        let scratch = IdentityScratch::new();
        let task = direct_task(&config, &store, &scratch.0, 1);
        let status = Arc::clone(&task.status);
        let exchange = ScriptedExchange::accepting();
        let waits = Arc::new(Mutex::new(Vec::<Duration>::new()));
        let logged = Arc::clone(&waits);
        let transport = SequenceDeviceTransport::with_responses(vec![
            (400, json!({"error": "authorization_pending"})),
            (400, json!({"error": "slow_down"})),
            (200, authorized_token()),
        ]);
        run_login(task, transport, &exchange, &move |duration, _deadline, _canceled| {
            logged.lock().unwrap().push(duration);
            true
        });
        let waits = waits.lock().unwrap().clone();
        assert!(waits.iter().all(|duration| *duration >= Duration::from_secs(1)), "polled earlier than the provider interval: {waits:?}");
        assert!(waits.iter().any(|duration| *duration >= Duration::from_secs(6)), "slow_down was not honoured: {waits:?}");
        assert!(status.lock().unwrap().phase == LoginPhase::Done);
        assert!(store.entries.lock().unwrap().contains_key("auth/product_session"));
        assert_eq!(store.get(&identity_refresh_key(&config)).unwrap().as_deref(), Some("refresh_token_test"));
        let scope = CredentialSession::new(Box::new(store.clone())).authenticated_scope().unwrap();
        let identity = identity_fixture(
            &config,
            &store,
            &scratch.0,
            ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, status_body_for(scope.account().as_str()).to_string().into_bytes()))]),
        );
        let lease = identity.ensure(IdentityTrigger::Resume, RESTART_STATUS_TIMEOUT).unwrap();
        assert!(lease.matches_binding(scope.account().as_str(), scope.session_binding().as_str()));
    }

    #[test]
    fn foreign_verification_origin_is_never_published_or_launched() {
        let store = TestStore::default();
        let browser = RecordingBrowser::default();
        let exchange = ScriptedExchange::accepting();
        let (runner, _) = test_runner(ScriptedDeviceTransport::default(), exchange);
        let mut port = config_port(foreign_config(), browser.clone(), runner, &store);
        port.sign_in().unwrap();
        wait_for_login(&mut port, false);
        assert_eq!(port.view().sign_in_state, SignInState::Failed);
        assert!(port.view().sign_in_prompt.is_none(), "a foreign provider origin reached the UI");
        assert!(!port.view().sign_in_challenge_received);
        assert!(browser.opened.lock().unwrap().is_empty());
        assert_eq!(port.open_sign_in_browser().unwrap_err().code, RefusalCode::AuthRequired);
    }

    #[test]
    fn rejected_product_verification_can_be_retried_explicitly() {
        let store = TestStore::default();
        let browser = RecordingBrowser::default();
        let exchange = ScriptedExchange::rejecting_once();
        let (runner, attempts) = sequence_runner(vec![ScriptedDeviceTransport::default(), ScriptedDeviceTransport::default()], exchange.clone());
        let mut port = login_port(browser, runner, &store);
        port.sign_in().unwrap();
        wait_for_login(&mut port, false);
        assert_eq!(port.view().sign_in_state, SignInState::Failed);
        assert!(!port.runtime.credentials.product_session_active());

        port.sign_in().unwrap();
        wait_for_login(&mut port, true);
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        assert_eq!(exchange.calls.load(Ordering::SeqCst), 2);
        assert!(port.runtime.credentials.product_session_active());
    }

    macro_rules! joining_runner {
        ($attempts:expr, $sleep:expr) => {{
            let counter = Arc::clone($attempts);
            let runner: LoginRunner = Arc::new(move |task| {
                counter.fetch_add(1, Ordering::SeqCst);
                std::thread::Builder::new()
                    .name("intcad-account-login-joining-test".into())
                    .spawn(move || {
                        let _task = task;
                        std::thread::sleep($sleep);
                    })
                    .map_err(|_| account_unavailable("the test sign-in worker could not start"))
            });
            runner
        }};
    }

    #[test]
    fn spawn_failure_resets_starting_and_refuses() {
        let store = TestStore::default();
        let browser = RecordingBrowser::default();
        let runner: LoginRunner = Arc::new(|_| Err(account_unavailable("spawn refused")));
        let mut port = config_port(test_config(), browser, runner, &store);
        assert!(port.sign_in().is_err());
        assert_eq!(port.view().sign_in_state, SignInState::Idle);
        assert!(!port.view().signed_in);
    }

    #[test]
    fn cancel_and_retry_do_not_join_a_live_worker_or_wait_for_persistence() {
        let store = TestStore::default();
        let browser = RecordingBrowser::default();
        let attempts = Arc::new(AtomicUsize::new(0));
        let runner = joining_runner!(&attempts, Duration::from_millis(300));
        let mut port = config_port(test_config(), browser, runner, &store);
        port.sign_in().unwrap();
        let started = Instant::now();
        AccountPort::cancel_sign_in(&mut port).unwrap();
        assert!(started.elapsed() < Duration::from_millis(100), "cancel blocked on a live worker");
        let started = Instant::now();
        port.sign_in().unwrap();
        assert!(started.elapsed() < Duration::from_millis(100), "retry joined a live worker");
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        port.shutdown();
    }

    #[test]
    fn a_terminal_snapshot_is_consumed_once_and_does_not_resurrect_a_later_view() {
        let store = TestStore::default();
        let browser = RecordingBrowser::default();
        let exchange = ScriptedExchange::accepting();
        let (runner, _) = test_runner(ScriptedDeviceTransport::default(), exchange);
        let mut port = login_port(browser, runner, &store);
        port.sign_in().unwrap();
        wait_for_login(&mut port, true);
        assert!(AccountPort::poll(&mut port).is_none(), "the success snapshot was returned twice");
        port.sign_out().unwrap();
        wait_for_cleanup(&port);
        let confirmed = port.poll().expect("cleanup confirmation is a separate terminal update");
        assert!(!confirmed.sign_out_pending);
        assert!(!confirmed.signed_in, "a stale success resurrected the signed-out view");
        assert!(port.poll().is_none(), "terminal snapshots are not replayed");
    }

    #[test]
    fn readable_tombstone_requires_cleanup_before_sign_in() {
        let store = TestStore::default();
        store.entries.lock().unwrap().insert("auth/logout_pending".into(), "sign_out".into());
        let browser = RecordingBrowser::default();
        let exchange = ScriptedExchange::accepting();
        let (runner, _) = test_runner(ScriptedDeviceTransport::default(), exchange);
        let mut port = login_port(browser, runner, &store);
        assert_eq!(port.logout, StartupLogout::ReadableTombstone, "the startup marker is present");
        assert!(port.sign_in().is_err(), "sign-in cannot replace unconfirmed cleanup");
        port.sign_out().unwrap();
        wait_for_cleanup(&port);
        port.poll().unwrap();
        port.sign_in().unwrap();
        wait_for_login(&mut port, true);
        assert_eq!(port.logout, StartupLogout::Clear, "a verified identity clears the tombstone");
        assert!(port.runtime.credentials.product_session_active());
        assert!(port.runtime.credentials.authenticated_scope().is_some());
        let restarted = AccountRuntime::with_session(CredentialSession::new(Box::new(store)));
        let startup = restarted.startup();
        assert!(!startup.logout_pending());
        assert!(startup.restored.is_none(), "restart does not restore controlled authority without Resume");
        assert!(startup.candidate.is_none(), "product credentials alone are not a restart candidate");
        assert!(!current_view(&startup).signed_in);
    }

    #[test]
    fn trusted_configuration_is_build_time_and_fails_closed() {
        assert!(config_from_build_values(None, Some("https://auth.example"), Some("https://product.example")).is_none());
        assert!(config_from_build_values(Some("client_test"), None, Some("https://product.example")).is_none());
        assert!(config_from_build_values(Some("client_test"), Some("https://auth.example"), None).is_none());
        let valid = config_from_build_values(Some("client_test"), Some("https://auth.example"), Some("https://product.example"));
        assert!(valid.is_some(), "explicit complete build values load");
        assert!(DesktopAccountConfig::new("", "https://product.example", "https://auth.example").is_none());
        assert!(DesktopAccountConfig::new("client_test", "http://product.example", "https://auth.example").is_none());
        let wrong_product_path = DesktopAccountConfig::new("client_test", "https://product.example/v1", "https://auth.example");
        assert!(wrong_product_path.is_none(), "a product origin must be bare");
        let wrong_auth = DesktopAccountConfig::new("client_test", "https://product.example", "https://auth.example/path");
        assert!(wrong_auth.is_none(), "an AuthKit origin must be bare");
        assert!(!trusted_browser_url("http://auth.example/device", "https://auth.example"));
        assert!(!trusted_browser_url("https://other.example/device", "https://auth.example"));
        assert!(!trusted_browser_url("https://user@auth.example/device", "https://auth.example"));
    }

    #[test]
    fn cancel_during_blocked_persistence_is_refused_without_waiting_or_claiming_success() {
        let store = TestStore::default();
        let browser = RecordingBrowser::default();
        let exchange = ScriptedExchange::accepting();
        let (runner, _) = test_runner(ScriptedDeviceTransport::default(), exchange);
        let (gate_tx, gate_rx) = channel();
        store.block_next_set("login/commit", gate_rx);
        let mut port = login_port(browser, runner, &store);
        port.sign_in().unwrap();
        store.wait_until_set_blocked();
        let started = Instant::now();
        let error = AccountPort::cancel_sign_in(&mut port).unwrap_err();
        assert_eq!(error.code, RefusalCode::AuthUnavailable);
        assert!(started.elapsed() < Duration::from_millis(100), "cancel waited on blocked persistence");
        gate_tx.send(()).unwrap();
        wait_for_login(&mut port, true);
        assert!(port.runtime.credentials.product_session_active(), "the refused cancel did not claim cancellation");
        port.sign_out().unwrap();
        wait_for_cleanup(&port);
        assert!(!port.runtime.credentials.product_session_active());
    }

    #[test]
    fn sign_out_during_blocked_persistence_is_refused_then_works_after_commit() {
        let store = TestStore::default();
        let browser = RecordingBrowser::default();
        let exchange = ScriptedExchange::accepting();
        let (runner, _) = test_runner(ScriptedDeviceTransport::default(), exchange);
        let (gate_tx, gate_rx) = channel();
        store.block_next_set("login/commit", gate_rx);
        let mut port = login_port(browser, runner, &store);
        port.sign_in().unwrap();
        store.wait_until_set_blocked();
        let started = Instant::now();
        let error = port.sign_out().unwrap_err();
        assert_eq!(error.code, RefusalCode::AuthUnavailable);
        assert!(started.elapsed() < Duration::from_millis(100), "sign-out waited on blocked persistence");
        gate_tx.send(()).unwrap();
        wait_for_login(&mut port, true);
        port.sign_out().unwrap();
        wait_for_cleanup(&port);
        assert!(!port.runtime.credentials.product_session_active(), "the accepted sign-out did not remove the commit");
        assert!(!port.view().signed_in);
    }

    #[test]
    fn signing_out_obsoletes_a_waiting_attempt() {
        let store = TestStore::default();
        let browser = RecordingBrowser::default();
        let exchange = ScriptedExchange::accepting();
        let (gate_tx, gate_rx) = channel();
        let (runner, _) = test_runner(ScriptedDeviceTransport::blocked(gate_rx), exchange.clone());
        let mut port = login_port(browser, runner, &store);
        port.sign_in().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while port.view().sign_in_prompt.is_none() && Instant::now() < deadline {
            let _ = AccountPort::poll(&mut port);
            std::thread::sleep(Duration::from_millis(5));
        }
        port.sign_out().unwrap();
        gate_tx.send(()).unwrap();
        wait_for_cleanup(&port);
        port.shutdown();
        assert_eq!(exchange.calls.load(Ordering::SeqCst), 0);
        assert!(!port.runtime.credentials.product_session_active());
    }

    #[test]
    fn sign_in_configuration_requires_https_origins_and_clean_values() {
        assert_eq!(SignInConfig::new("", "https://auth.example", "https://api.example", "1.0.0").unwrap_err().code, RefusalCode::AuthUnavailable);
        assert_eq!(
            SignInConfig::new("client", "http://auth.example", "https://api.example", "1.0.0").unwrap_err().code,
            RefusalCode::AuthUnavailable
        );
        assert_eq!(
            SignInConfig::new("client", "https://auth.example/path", "https://api.example", "1.0.0").unwrap_err().code,
            RefusalCode::AuthUnavailable,
            "the configured AuthKit value is an origin, not a page"
        );
        assert_eq!(
            SignInConfig::new("client", "https://auth.example", "https://api.example/v1", "1.0.0").unwrap_err().code,
            RefusalCode::AuthUnavailable,
            "the product value is a clean HTTPS base, never a path prefix"
        );
        let config = SignInConfig::new("client", "https://auth.example:443/", "https://api.example", "1.0.0").unwrap();
        assert!(config.authkit.matches("https://auth.example/device?user_code=BCDF-GHJK"));
        assert!(!config.authkit.matches("https://auth.example.evil.example/device"));
        assert!(!config.authkit.matches("http://auth.example/device"));
    }

    #[test]
    fn a_failed_sign_in_can_be_retried_without_replaying_the_old_flow() {
        let mut untrusted = device_body();
        untrusted["verification_uri"] = json!("https://untrusted.example/device");
        untrusted["verification_uri_complete"] = json!(null);
        let device = ScriptedDevice::scripted(vec![(200, untrusted), (200, device_body()), (200, token_body())]);
        let product = ScriptedProduct::ok();
        let timing = Arc::new(VirtualTiming::default());
        let opener = RecordingOpener::default();
        let runtime = harness_runtime(installed_session(), device.clone(), product.clone(), timing, &opener);
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);

        port.sign_in().unwrap();
        wait_until("the refused origin", || matches!(port.login_status.lock().unwrap().phase, LoginPhase::Failed(_)));
        assert!(!port.view().signed_in);

        port.poll();
        port.sign_in().unwrap();
        wait_until("the retried verified sign-in", || port.login_status.lock().unwrap().phase == LoginPhase::Done);
        port.poll();
        assert_eq!(device.requests().len(), 3, "the retry starts a new authorization; the old flow is not replayed");
        assert_eq!(product.requests().len(), 2, "the retried verified sign-in also binds one installation");
        assert!(opener.urls().is_empty());
        port.shutdown();
    }

    #[test]
    fn a_window_port_refresh_is_local_and_never_claims_a_quota() {
        let runtime = AccountRuntime::with_session(active_session());
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        assert_eq!(port.view().available, None);
        assert!(!port.refresh_status().unwrap().signed_in, "no service may invent an online snapshot");
        assert_eq!(port.view().available, None);
    }

    #[test]
    fn bootstrap_refusal_does_not_publish_the_verified_login() {
        let store = TestStore::default();
        let session = CredentialSession::new(Box::new(store.clone()));
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        let product = ScriptedProduct::scripted(vec![
            Ok(WireResponse::new(200, status_body().to_string().into_bytes())),
            Ok(WireResponse::new(503, b"{}".to_vec())),
        ]);
        let runtime = harness_runtime(session, device, product.clone(), Arc::new(VirtualTiming::default()), &RecordingOpener::default());
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        port.sign_in().unwrap();
        wait_until("installation refusal", || matches!(port.login_status.lock().unwrap().phase, LoginPhase::Failed(_)));
        port.poll();
        assert_eq!(product.requests().len(), 2);
        assert_eq!(port.view().sign_in_state, SignInState::Failed);
        port.shutdown();
        let reopened = CredentialSession::new(Box::new(store));
        assert!(!reopened.product_session_active());
        assert!(reopened.authenticated_scope().is_none());
    }

    #[test]
    fn desktop_sign_in_without_configuration_is_refused_before_any_request() {
        let runtime = AccountRuntime::with_session(CredentialSession::new(Box::new(TestStore::default())));
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        assert_eq!(port.sign_in().unwrap_err().code, RefusalCode::AuthUnavailable);
        assert!(!port.login_pending(), "no worker starts without all three trusted values");
        assert_eq!(port.begin_device_code().unwrap_err().code, RefusalCode::AuthRequired);
    }

    #[test]
    fn explicit_sign_in_shows_the_prompt_and_opens_the_browser_only_on_an_explicit_action() {
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        let (gate_tx, gate_rx) = channel();
        device.hold_token_success(gate_rx);
        let product = ScriptedProduct::ok();
        let timing = Arc::new(VirtualTiming::default());
        let opener = RecordingOpener::default();
        let runtime = harness_runtime(installed_session(), device.clone(), product.clone(), timing, &opener);
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);

        port.sign_in().unwrap();
        wait_until("the device prompt", || port.begin_device_code().is_ok());
        let prompt = port.begin_device_code().unwrap();
        assert_eq!(prompt.user_code, "BCDF-GHJK");
        assert!(prompt.verification_uri.starts_with("https://auth.example/"));
        assert!(opener.urls().is_empty(), "showing a code never opens a browser");

        port.open_sign_in_browser().unwrap();
        assert_eq!(
            opener.urls(),
            vec!["https://auth.example/device?user_code=BCDF-GHJK".to_owned()],
            "one explicit action opens exactly the trusted verification page"
        );

        gate_tx.send(()).unwrap();
        wait_until("the verified sign-in", || port.login_status.lock().unwrap().phase == LoginPhase::Done);
        port.poll();
        assert_eq!(port.view().account_label.as_deref(), Some("acct_product_0001"));
        assert!(port.view().sign_in_error.is_none());
        assert!(port.runtime.credentials.product_session_active(), "a verified product session is recognized");
        let scope = port.runtime.credentials.authenticated_scope().expect("the verified sign-in bound one installation");
        assert_eq!(scope.account().as_str(), "acct_product_0001");
        assert_eq!(scope.installation().as_str(), "inst_product_0001");
        assert_eq!(port.view().tool_blocked, None, "unknown credits are neutral, not a blocked tone");
        assert_eq!(product.requests().len(), 2, "the product service verifies the token and then issues one installation");
        assert_eq!(port.begin_device_code().unwrap_err().code, RefusalCode::AuthRequired, "a completed flow retires its prompt");
        assert!(opener.urls().len() == 1, "only the explicit action opened the browser");

        // Recognizing the completed flow is cached: refreshing never replays the exchange.
        let view = port.refresh_status().unwrap();
        assert!(view.signed_in);
        assert_eq!(product.requests().len(), 2, "a refresh must not replay product verification or installation bootstrap");
        port.shutdown();
    }

    #[test]
    fn device_code_keeps_the_provider_base_address_even_with_a_complete_address() {
        let base = "https://auth.example/other-device?screen=manual#start";
        for complete in [Some("https://auth.example/device?user_code=BCDF-GHJK"), Some("https://auth.example/verify/BCDF-GHJK"), None] {
            let mut body = device_body();
            body["verification_uri"] = json!(base);
            body["verification_uri_complete"] = complete.map_or(json!(null), |url| json!(url));
            let device = ScriptedDevice::scripted(vec![(200, body), (200, token_body())]);
            let (gate_tx, gate_rx) = channel();
            device.hold_token_success(gate_rx);
            let product = ScriptedProduct::ok();
            let timing = Arc::new(VirtualTiming::default());
            let opener = RecordingOpener::default();
            let runtime = harness_runtime(installed_session(), device.clone(), product.clone(), timing, &opener);
            let startup = runtime.startup();
            let mut port = DesktopAccountPort::new(runtime, &startup);

            port.sign_in().unwrap();
            wait_until("the device prompt", || port.begin_device_code().is_ok());
            let prompt = port.begin_device_code().unwrap();
            assert_eq!(prompt.verification_uri, base, "the prompt retains the provider's base verification address");
            port.open_sign_in_browser().unwrap();
            assert_eq!(opener.urls(), [complete.unwrap_or(base)], "only launch prefers the complete address");
            assert!(!format!("{prompt:?}").contains("BCDF-GHJK"), "the sign-in code never appears in Debug output: {prompt:?}");
            assert!(!format!("{prompt:?}").contains("https://"), "verification addresses never appear in Debug output");
            gate_tx.send(()).unwrap();
            wait_for_login(&mut port, true);
            port.shutdown();
        }
    }

    #[test]
    fn an_untrusted_verification_origin_reports_an_in_place_refusal_and_never_opens_a_browser() {
        for foreign in ["verification_uri", "verification_uri_complete"] {
            let mut body = device_body();
            body[foreign] = json!("https://untrusted.example/device");
            let device = ScriptedDevice::scripted(vec![(200, body)]);
            let opener = RecordingOpener::default();
            let runtime = harness_runtime(
                installed_session(),
                device.clone(),
                ScriptedProduct::ok(),
                Arc::new(VirtualTiming::default()),
                &opener,
            );
            let startup = runtime.startup();
            let mut port = DesktopAccountPort::new(runtime, &startup);

            port.sign_in_with_browser(Instant::now()).unwrap();
            wait_until("the origin refusal", || {
                port.poll();
                port.finish_actions();
                port.view().sign_in_state == SignInState::Failed
            });
            assert!(!port.view().signed_in);
            assert!(!port.view().sign_in_challenge_received);
            assert_eq!(port.begin_device_code().unwrap_err().code, RefusalCode::AuthRequired, "a refused flow keeps no prompt");
            assert_eq!(port.open_sign_in_browser().unwrap_err().code, RefusalCode::AuthRequired, "a refused flow opens no browser");
            assert!(opener.urls().is_empty(), "neither verification address may have a foreign origin");
            assert_eq!(device.requests(), [solidcraft_account_native::WORKOS_DEVICE_AUTHORIZATION_URL]);
            port.shutdown();
        }
    }

    #[test]
    fn switching_account_cancels_the_worker_and_a_late_approval_writes_nothing() {
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        let (gate_tx, gate_rx) = channel();
        device.hold_token_success(gate_rx);
        let product = ScriptedProduct::ok();
        let timing = Arc::new(VirtualTiming::default());
        let opener = RecordingOpener::default();
        let runtime = harness_runtime(installed_session(), device.clone(), product.clone(), timing, &opener);
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);

        port.sign_in().unwrap();
        wait_until("the polled token request", || device.authorized_waiting.load(Ordering::SeqCst) >= 1);
        port.switch_account().unwrap();
        wait_for_cleanup(&port);
        gate_tx.send(()).unwrap();
        port.shutdown();

        assert!(!port.login_pending(), "the retired job is gone");
        assert!(port.runtime.credentials.provider_account().is_none(), "a late approval must not store provider credentials");
        assert!(!port.runtime.credentials.product_session_active(), "a late approval must not activate a product session");
        assert!(!port.view().signed_in);
        assert!(opener.urls().is_empty());
    }

    #[test]
    fn device_sign_in_rejects_a_prompt_outside_the_configured_authkit_origin() {
        let mut body = device_body();
        body["verification_uri"] = json!("https://untrusted.example/device");
        body["verification_uri_complete"] = json!(null);
        let device = ScriptedDevice::scripted(vec![(200, body)]);
        let timing = Arc::new(VirtualTiming::default());
        let (result, session, requests, prompts) = run_drive(device, ScriptedProduct::ok(), timing, SignInCancellation::default());

        assert_eq!(result.unwrap_err().code, RefusalCode::AuthUnavailable);
        assert!(prompts.is_empty(), "a rejected address is never shown for a browser action");
        assert_eq!(requests.len(), 1, "nothing is polled after an untrusted prompt");
        assert!(session.provider_account().is_none());
        assert!(!session.product_session_active());
    }

    #[test]
    fn device_sign_in_waits_the_server_interval_and_slow_down_backoff() {
        let device = ScriptedDevice::scripted(vec![
            (200, device_body()),
            (400, json!({"error": "authorization_pending"})),
            (400, json!({"error": "slow_down"})),
            (200, token_body()),
        ]);
        let timing = Arc::new(VirtualTiming::default());
        let (result, session, requests, prompts) = run_drive(device, ScriptedProduct::ok(), timing.clone(), SignInCancellation::default());

        assert_eq!(result.unwrap().account_id, "acct_product_0001");
        assert_eq!(
            timing.waits(),
            vec![Duration::from_secs(5), Duration::from_secs(5), Duration::from_secs(10)],
            "slow_down increases each later interval"
        );
        assert_eq!(requests.len(), 4);
        assert_eq!(prompts.len(), 1, "one prompt is shown for one explicit sign-in");
        assert_eq!(session.provider_account().as_deref(), Some("user_01E4ZCR3C56J083X43JQXF3JK5"));
        assert!(session.product_session_active());
    }

    #[test]
    fn device_sign_in_stops_at_the_code_deadline_without_an_extra_poll() {
        let device = ScriptedDevice::scripted(vec![
            (200, device_body_until(12)),
            (400, json!({"error": "authorization_pending"})),
            (400, json!({"error": "authorization_pending"})),
        ]);
        let timing = Arc::new(VirtualTiming::default());
        let (result, session, requests, _prompts) = run_drive(device, ScriptedProduct::ok(), timing.clone(), SignInCancellation::default());

        assert_eq!(result.unwrap_err().code, RefusalCode::AuthRequired);
        assert_eq!(timing.waits().len(), 3);
        assert_eq!(requests.len(), 3, "the authorization request and two polls, then no request past the deadline");
        assert!(session.provider_account().is_none());
        assert!(!session.product_session_active());
    }

    #[test]
    fn device_sign_in_cancelled_after_authorization_writes_no_credential() {
        let cancel = SignInCancellation::default();
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        device.cancel_on_authorized(cancel.clone());
        let timing = Arc::new(VirtualTiming::default());
        let (result, session, _requests, _prompts) = run_drive(device, ScriptedProduct::ok(), timing, cancel);

        assert_eq!(result.unwrap_err().code, RefusalCode::AuthRequired);
        assert!(session.provider_account().is_none(), "the provider login is not written after cancellation");
        assert!(!session.product_session_active());
    }

    #[test]
    fn provider_success_requires_product_service_verification_before_activation() {
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        let product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(
            403,
            json!({"error": {"code": "AUTH_REQUIRED", "message": "refused", "retryable": false, "request_id": "req_test"}}).to_string().into_bytes(),
        ))]);
        let timing = Arc::new(VirtualTiming::default());
        let (result, session, _requests, _prompts) = run_drive(device, product.clone(), timing, SignInCancellation::default());

        assert_eq!(result.unwrap_err().code, RefusalCode::AuthUnavailable);
        assert_eq!(session.provider_account().as_deref(), Some("user_01E4ZCR3C56J083X43JQXF3JK5"));
        assert!(!session.product_session_active(), "provider success alone never activates a product session");
        let requests = product.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].url(), "https://api.example/v1/status");
    }

    #[test]
    fn verified_sign_in_requests_each_step_once_and_stores_the_product_session() {
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (400, json!({"error": "authorization_pending"})), (200, token_body())]);
        let product = ScriptedProduct::ok();
        let timing = Arc::new(VirtualTiming::default());
        let (result, session, requests, prompts) = run_drive(device, product.clone(), timing, SignInCancellation::default());

        assert_eq!(result.unwrap().account_id, "acct_product_0001");
        assert_eq!(requests.len(), 3, "one authorization request and two polls; no step repeats");
        assert_eq!(prompts.len(), 1);
        let product_requests = product.requests();
        assert_eq!(product_requests.len(), 2, "verification then one installation bootstrap; no step repeats");
        assert_eq!(product_requests[0].url(), "https://api.example/v1/status");
        assert_eq!(product_requests[1].url(), "https://api.example/v1/installations");
        assert_eq!(
            product_requests[1].header("Authorization"),
            Some("Bearer access_token_SECRET_000000000000000000000000"),
            "the installation request uses the verified product session"
        );
        assert!(product_requests[1].header("X-Installation-Credential").is_none());
        let installation: serde_json::Value = serde_json::from_slice(product_requests[1].body().unwrap()).unwrap();
        assert!(installation.get("label").is_none(), "the desktop sends no hostname, username or path");
        assert_eq!(WireCredentials::product_session(&session).unwrap().expose_secret(), "access_token_SECRET_000000000000000000000000");
        let bound = session.authenticated_scope().expect("the installation pair is durable and readable");
        assert_eq!(bound.installation().as_str(), "inst_product_0001");
        assert_eq!(WireCredentials::installation_credential(&session).unwrap().expose_secret(), "installation_credential_product_0000000000000000");
    }

    #[test]
    fn a_refused_installation_bootstrap_leaves_the_sign_in_unverified_and_scope_closed() {
        let device = ScriptedDevice::scripted(vec![(200, device_body()), (200, token_body())]);
        let product = ScriptedProduct::scripted(vec![
            Ok(WireResponse::new(200, status_body().to_string().into_bytes())),
            Ok(WireResponse::new(
                503,
                json!({"error": {"code": "AUTH_UNAVAILABLE", "message": "unavailable", "retryable": true, "request_id": "req_test"}})
                    .to_string()
                    .into_bytes(),
            )),
        ]);
        let timing = Arc::new(VirtualTiming::default());
        let (result, session, _requests, _prompts) = run_drive(device, product.clone(), timing, SignInCancellation::default());

        assert_eq!(result.unwrap_err().code, RefusalCode::AuthUnavailable, "the sign-in is refused after the failed bootstrap");
        assert!(session.product_session_active(), "the verified product session is recognized");
        assert!(!WireCredentials::installation_bound(&session), "no invented installation id or scope");
        assert!(session.authenticated_scope().is_none(), "controlled authority stays closed");
        assert!(WireCredentials::installation_credential(&session).is_none());
        let requests = product.requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[1].url(), "https://api.example/v1/installations");
    }

    /// A signed-in desktop port over the real identity lifecycle, with handles a test uses to
    /// make one background sign-in check meet a named condition. Nothing here scripts the port's
    /// decision: each check runs on its own worker through the production path.
    pub(crate) mod live {
        use super::*;

        pub(crate) const ACCOUNT: &str = "acct_desktop_0001";

        /// What one background check meets.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum Check {
            /// Nothing in its way.
            Clean,
            /// Another caller (a billed operation publishing its bearer) holds the identity
            /// barrier while the check re-reads the status it has just verified.
            StatusReadRaced,
            /// The identity store cannot be read for the length of the check.
            IdentityStoreUnreadable,
            /// The product credential store cannot be read for the length of the check.
            ProductStoreUnreadable,
            /// The saved identity was signed out, as another process of this user would do.
            SignedOut,
            /// The saved identity now belongs to a different sign-in.
            DifferentLogin,
            /// Another process published its sign-out marker and holds the identity barrier
            /// while it deletes credentials, so this process can read neither.
            SignOutInProgressElsewhere,
        }

        #[derive(Clone)]
        pub(crate) struct LiveAccount {
            pub(super) port: Arc<Mutex<DesktopAccountPort>>,
            identity_store: TestStore,
            pub(super) product_store: TestStore,
            /// Set while the next check's status read is to be raced; released after the check.
            race: Arc<Mutex<Option<Receiver<()>>>>,
        }

        struct Shared(Arc<Mutex<DesktopAccountPort>>);

        impl AccountPort for Shared {
            fn view(&self) -> AccountView { self.0.lock().unwrap().view() }
            fn refresh_status(&mut self) -> Result<AccountView, Refusal> { self.0.lock().unwrap().refresh_status() }
            fn sign_in(&mut self) -> Result<(), Refusal> { self.0.lock().unwrap().sign_in() }
            fn poll(&mut self) -> Option<AccountView> { self.0.lock().unwrap().poll() }
            fn sign_out(&mut self) -> Result<(), Refusal> { self.0.lock().unwrap().sign_out() }
            fn switch_account(&mut self) -> Result<(), Refusal> { self.0.lock().unwrap().switch_account() }
            fn delete_account_guide(&self) -> DeleteAccountGuide { self.0.lock().unwrap().delete_account_guide() }
            fn begin_device_code(&self) -> Result<DeviceCode, Refusal> { self.0.lock().unwrap().begin_device_code() }
            fn own_model_view(&self) -> Option<OwnModelView> { None }
            fn take_lifecycle_event(&mut self) -> Option<LifecycleEvent> { self.0.lock().unwrap().take_lifecycle_event() }
        }

        impl LiveAccount {
            /// A port whose saved sign-in for [`ACCOUNT`] was verified online and adopted.
            pub(crate) fn signed_in() -> Self {
                let (identity_store, product_store) = (TestStore::default(), TestStore::default());
                let session = activate_session(&product_store);
                let product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, status_body_for(ACCOUNT).to_string().into_bytes()))]);
                let config = account_config();
                let desktop = DesktopAccountConfig {
                    client: config.client.clone(),
                    product: config.product.clone(),
                    verification_origin: config.authkit.origin.clone(),
                };
                let (device, served) = (ScriptedDevice::default(), product.clone());
                let mut runtime = fixture_runtime(session, desktop, &identity_store, product).with_sign_in_harness(
                    config,
                    Arc::new(move || Box::new(Arc::new(device.clone()))),
                    Arc::new(move || Box::new(Arc::new(served.clone()))),
                    Arc::new(VirtualTiming::default()),
                    RecordingOpener::default().opener(),
                );
                let scope = runtime.authenticated_scope().unwrap();
                let bearer = WireCredentials::product_session(&runtime.credentials).unwrap();
                seed_identity(runtime.identity.as_ref().unwrap(), &scope, bearer);
                // While armed, the check's worker finds the identity barrier held by a publishing
                // caller for exactly its follow-up status read.
                let race: Arc<Mutex<Option<Receiver<()>>>> = Arc::default();
                let (armed, identity) = (Arc::clone(&race), runtime.identity.clone().unwrap());
                runtime.after_verify = Some(Arc::new(move || {
                    let Some(release) = armed.lock().unwrap().take() else { return };
                    let (held, holding) = channel();
                    let publisher = identity.clone();
                    std::thread::spawn(move || {
                        let lease = publisher.ensure(IdentityTrigger::Background, RESTART_STATUS_TIMEOUT).unwrap();
                        publisher
                            .with_current_lease(&lease, RESTART_STATUS_TIMEOUT, || {
                                held.send(()).unwrap();
                                // Publishing until the check has finished its status read.
                                let _ = release.recv();
                            })
                            .unwrap();
                    });
                    holding.recv().unwrap();
                }));
                let startup = runtime.startup();
                let mut port = DesktopAccountPort::new(runtime, &startup);
                wait_for_restart(&port);
                assert!(port.poll().expect("the verified restart is adopted").signed_in);
                Self { port: Arc::new(Mutex::new(port)), identity_store, product_store, race }
            }

            /// The port for a window; this handle keeps driving its checks.
            pub(crate) fn port(&self) -> Box<dyn AccountPort> {
                Box::new(Shared(Arc::clone(&self.port)))
            }

            /// The `scope/<digest>` segment this sign-in's per-operation keys are stored under.
            pub(super) fn scope_digest(&self, port: &mut DesktopAccountPort) -> String {
                let probe = OperationId::parse("op_digest_probe").unwrap();
                CredentialHandoff::settlement_credential(&mut port.runtime.credentials, &probe, Secret::new("probe")).unwrap();
                let mut entries = self.product_store.entries.lock().unwrap();
                let key = entries.keys().find(|key| key.contains("/operation/op_digest_probe/")).cloned().unwrap();
                entries.remove(&key);
                key.split('/').nth(1).unwrap().to_owned()
            }

            fn barriers(&self, port: &DesktopAccountPort) -> Vec<std::path::PathBuf> {
                let domains = port.runtime.identity_root.as_ref().unwrap().join("identity");
                std::fs::read_dir(domains).unwrap().map(|domain| domain.unwrap().path().join("barrier.lock")).filter(|path| path.exists()).collect()
            }

            /// After a clean check has finished and before the window adopts it: the port's own
            /// binding moves, so the verified result no longer proves the current login.
            pub(crate) fn move_the_proof(&self) {
                self.port.lock().unwrap().identity_binding.as_mut().unwrap().generation += 1;
            }

            /// Run one due background check to completion under `check`. Its result waits for
            /// the window's next poll, exactly as a finished worker's does.
            pub(crate) fn background_check(&self, check: Check) {
                let mut port = self.port.lock().unwrap();
                wait_for_restart(&port);
                let identity = port.runtime.identity.clone().unwrap();
                let mut publishing = None;
                match check {
                    Check::Clean => {}
                    Check::StatusReadRaced => {
                        let (release, released) = channel();
                        *self.race.lock().unwrap() = Some(released);
                        publishing = Some(release);
                    }
                    Check::IdentityStoreUnreadable => self.identity_store.fail_get.store(true, Ordering::SeqCst),
                    Check::ProductStoreUnreadable => self.product_store.fail_get.store(true, Ordering::SeqCst),
                    Check::SignedOut => {
                        identity.sign_out().unwrap();
                    }
                    Check::SignOutInProgressElsewhere => {
                        self.product_store.entries.lock().unwrap().insert("auth/logout_pending".into(), "sign_out".into());
                        // An unopenable barrier answers Busy at once, as a held one does after its wait.
                        for barrier in self.barriers(&port) {
                            std::fs::remove_file(&barrier).unwrap();
                            std::fs::create_dir(&barrier).unwrap();
                        }
                    }
                    Check::DifferentLogin => {
                        let now = unix_seconds();
                        identity
                            .adopt_verified_login("provider_other", "acct_other_0002", Secret::new("other_bearer"), Secret::new("other_refresh"),
                                now, now + 600, "other_binding", None)
                            .unwrap();
                    }
                }
                port.next_identity_poll = Instant::now();
                assert!(port.poll_identity().is_none(), "a due check starts on its worker and publishes nothing yet");
                wait_for_restart(&port);
                drop(publishing);
                if check == Check::SignOutInProgressElsewhere {
                    for barrier in self.barriers(&port) {
                        std::fs::remove_dir(&barrier).unwrap();
                    }
                }
                self.identity_store.fail_get.store(false, Ordering::SeqCst);
                self.product_store.fail_get.store(false, Ordering::SeqCst);
            }
        }
    }

    use live::{Check, LiveAccount};

    /// What the window would adopt on its next logic tick: the port's poll, else its view.
    fn adopt(account: &LiveAccount) -> AccountView {
        let mut port = account.port.lock().unwrap();
        port.poll().unwrap_or_else(|| port.view())
    }

    fn signed_in_as_before(view: &AccountView) -> bool {
        view.signed_in && view.account_label.as_deref() == Some(live::ACCOUNT) && view.sign_in_state == SignInState::Idle
    }

    #[test]
    fn a_background_check_that_verifies_the_sign_in_keeps_it() {
        let account = LiveAccount::signed_in();
        account.background_check(Check::Clean);
        assert!(signed_in_as_before(&adopt(&account)));
        account.port.lock().unwrap().shutdown();
    }

    /// The run's first line: `saved sign-in no longer active after verification`, logged in the
    /// middle of a billed operation. The check verified the sign-in; only its follow-up status
    /// read lost the identity barrier to the operation publishing its bearer.
    #[test]
    fn a_status_read_raced_by_a_billed_operation_does_not_end_the_signed_in_view() {
        let account = LiveAccount::signed_in();
        account.background_check(Check::StatusReadRaced);
        assert!(signed_in_as_before(&account.port.lock().unwrap().view()), "the pending result does not show through the view");
        let view = adopt(&account);
        assert!(signed_in_as_before(&view), "one check that could not re-read its own verified sign-in changed the view: {view:?}");
        let mut port = account.port.lock().unwrap();
        assert!(port.take_lifecycle_event().is_none());
        assert!(port.identity_binding.is_some());
        port.shutdown();
    }

    /// The run's second line: `saved sign-in check failed (identity storage could not be used)`.
    #[test]
    fn an_unreadable_identity_store_does_not_end_the_signed_in_view_at_once() {
        let account = LiveAccount::signed_in();
        account.background_check(Check::IdentityStoreUnreadable);
        assert!(signed_in_as_before(&account.port.lock().unwrap().view()), "the pending result does not show through the view");
        let view = adopt(&account);
        assert!(signed_in_as_before(&view), "one check that could not read the store changed the view: {view:?}");
        // The next check reads the store again and settles the question.
        account.background_check(Check::Clean);
        assert!(signed_in_as_before(&adopt(&account)));
        assert!(account.port.lock().unwrap().unsettled.is_none(), "a settled check clears the count");
        account.port.lock().unwrap().shutdown();
    }

    /// The product credential store answering nothing is not a different sign-in: the identity
    /// lifecycle has just confirmed the same login and nothing was revoked in this process.
    #[test]
    fn an_unreadable_product_store_is_not_reported_as_a_changed_session() {
        let account = LiveAccount::signed_in();
        account.background_check(Check::ProductStoreUnreadable);
        let view = adopt(&account);
        assert!(signed_in_as_before(&view), "{view:?}");
        account.port.lock().unwrap().shutdown();
    }

    #[test]
    fn consecutive_unsettled_checks_keep_the_view_up_to_the_restore_budget_and_no_further() {
        let account = LiveAccount::signed_in();
        for attempt in 1..RESTORE_MAX_FAILURES {
            account.background_check(Check::IdentityStoreUnreadable);
            let view = adopt(&account);
            assert!(signed_in_as_before(&view), "unsettled check {attempt} of {RESTORE_MAX_FAILURES}: {view:?}");
        }
        account.background_check(Check::IdentityStoreUnreadable);
        assert_eq!(account.port.lock().unwrap().view().sign_in_state, SignInState::Recovering, "the last one shows through the view");
        let view = adopt(&account);
        assert!(!view.signed_in, "the sign-in could not be confirmed {RESTORE_MAX_FAILURES} times in a row: {view:?}");
        assert_eq!(view.sign_in_state, SignInState::Recovering);
        assert_eq!(view.account_label.as_deref(), Some(live::ACCOUNT), "the label stays while recovering");
        {
            let mut port = account.port.lock().unwrap();
            assert!(port.take_lifecycle_event().is_none(), "an unconfirmed sign-in is not a sign-out");
            assert!(port.identity_binding.is_some(), "the same login is still checked");
        }
        // The same login confirms on a later check and the view returns by itself.
        account.background_check(Check::Clean);
        assert!(signed_in_as_before(&adopt(&account)));
        account.port.lock().unwrap().shutdown();
    }

    #[test]
    fn an_unsettled_check_past_the_restore_time_budget_shows_recovering() {
        let account = LiveAccount::signed_in();
        account.background_check(Check::IdentityStoreUnreadable);
        assert!(signed_in_as_before(&adopt(&account)));
        let earlier = Instant::now().checked_sub(RESTORE_BUDGET).expect("the monotonic clock is older than the budget");
        account.port.lock().unwrap().unsettled.as_mut().expect("one unsettled check is counted").started = earlier;
        // No further result is needed: the budget is read on every poll.
        let view = adopt(&account);
        assert_eq!(view.sign_in_state, SignInState::Recovering, "{view:?}");
        account.port.lock().unwrap().shutdown();
    }

    #[test]
    fn a_signed_out_identity_revokes_at_once_whatever_came_before() {
        let account = LiveAccount::signed_in();
        account.background_check(Check::IdentityStoreUnreadable);
        assert!(signed_in_as_before(&adopt(&account)));
        account.background_check(Check::SignedOut);
        let view = adopt(&account);
        assert!(!view.signed_in && view.account_label.is_none(), "{view:?}");
        let mut port = account.port.lock().unwrap();
        assert_eq!(port.take_lifecycle_event(), Some(LifecycleEvent::SignedOut));
        assert!(port.identity_binding.is_none());
        assert!(port.runtime.credentials.is_revoked() || port.runtime.credentials.authenticated_scope().is_none());
        port.shutdown();
    }

    #[test]
    fn a_different_saved_login_ends_the_signed_in_view_at_once() {
        let account = LiveAccount::signed_in();
        account.background_check(Check::DifferentLogin);
        let view = adopt(&account);
        assert!(!view.signed_in, "{view:?}");
        assert_eq!(view.sign_in_state, SignInState::Recovering);
        assert!(!account.port.lock().unwrap().runtime.identity_ready.load(Ordering::Acquire));
        account.port.lock().unwrap().shutdown();
    }

    #[test]
    fn a_verified_check_whose_proof_no_longer_matches_ends_the_signed_in_view_at_once() {
        let account = LiveAccount::signed_in();
        account.background_check(Check::Clean);
        // The check verified the login it was started for; the port's own binding moved since.
        account.port.lock().unwrap().identity_binding.as_mut().unwrap().generation += 1;
        let view = adopt(&account);
        assert!(!view.signed_in, "{view:?}");
        assert_eq!(view.sign_in_state, SignInState::Recovering);
        account.port.lock().unwrap().shutdown();
    }

    /// Which results of one check leave the question open. Everything else is an answer and is
    /// acted on at once, as before.
    #[test]
    fn only_a_check_that_could_not_tell_is_unsettled() {
        let session = active_session();
        let scope = session.authenticated_scope().unwrap();
        let account = scope.account().as_str().to_owned();
        let active = |account: &str, login_generation| IdentityStatus::Active {
            account_id: account.to_owned(), login_generation, token_generation: 1, expires_at_unix: 0, email: None,
        };
        let pending = |account: &str| IdentityStatus::PendingVerification { account_id: account.to_owned() };
        let verified = || Ok((scope.clone(), 7));
        for (case, result, status, unsettled) in [
            ("verified and active", verified(), active(&account, 7), false),
            ("verified, status read lost the barrier", verified(), IdentityStatus::Recovering, true),
            ("verified, a renewal by another caller is pending", verified(), pending(&account), true),
            ("verified, then a newer login", verified(), active(&account, 8), false),
            ("verified, then another account", verified(), active("acct_other", 7), false),
            ("verified, then another account pending", verified(), pending("acct_other"), false),
            ("verified, then signed out", verified(), IdentityStatus::SignedOut, false),
            ("storage unreadable", Err(IdentityError::Storage), IdentityStatus::Recovering, true),
            ("lifecycle busy", Err(IdentityError::Busy), active(&account, 7), true),
            ("service unavailable", Err(IdentityError::Transient), active(&account, 7), true),
            ("deferred by cooldown", Err(IdentityError::Throttled(Duration::from_secs(5))), active(&account, 7), true),
            ("service unavailable and no verified login left", Err(IdentityError::Transient), IdentityStatus::Recovering, false),
            ("deferred with no verified login left", Err(IdentityError::Throttled(Duration::from_secs(5))), IdentityStatus::Recovering, false),
            ("a replaced credential waits for its verification", Err(IdentityError::VerificationPending), pending(&account), false),
            ("service unavailable while a renewal is pending", Err(IdentityError::Transient), pending(&account), false),
            ("unreadable, and the store now holds another account", Err(IdentityError::Storage), active("acct_other", 9), false),
            ("busy while a sign-out lands", Err(IdentityError::Busy), IdentityStatus::SignedOut, false),
            ("signed out", Err(IdentityError::SignedOut), IdentityStatus::SignedOut, false),
            ("session changed", Err(IdentityError::SessionChanged), active(&account, 7), false),
            ("rejected by the server", Err(IdentityError::Rejected), active(&account, 7), false),
            ("invalid response", Err(IdentityError::Protocol), active(&account, 7), false),
            ("client too old", Err(IdentityError::VersionUnsupported), active(&account, 7), false),
            ("not configured", Err(IdentityError::NotConfigured), IdentityStatus::Recovering, false),
        ] {
            assert_eq!(check_unsettled(&account, &result, &status), unsettled, "{case}");
        }
    }

    /// A sign-out by another process is an answer even while that process holds the identity
    /// barrier: its marker is already in the product credential store.
    #[test]
    fn a_sign_out_in_progress_in_another_process_ends_the_signed_in_view_at_once() {
        let account = LiveAccount::signed_in();
        account.background_check(Check::SignOutInProgressElsewhere);
        assert_eq!(account.port.lock().unwrap().view().sign_in_state, SignInState::Recovering, "the pending result shows through the view");
        let view = adopt(&account);
        assert!(!view.signed_in, "a busy lifecycle hid another process's sign-out: {view:?}");
        assert_eq!(view.sign_in_state, SignInState::Recovering);
        assert!(account.port.lock().unwrap().unsettled.is_none());
        account.port.lock().unwrap().shutdown();
    }

    /// The finished check of a port, replaced by a deferred one that could not tell.
    fn deferred_unsettled_result(account: &LiveAccount) {
        let port = account.port.lock().unwrap();
        let mut shared = port.restart.as_ref().expect("the last check's job").shared.lock().unwrap();
        shared.status = Some(IdentityStatus::Recovering);
        shared.scope = None;
        shared.retry_at = Some(Instant::now() + RESTORE_BUDGET);
        shared.unsettled = true;
        shared.done = true;
    }

    /// A deferred check spends time only, and the time budget ends without waiting for it.
    #[test]
    fn deferred_unsettled_checks_spend_only_time_and_the_time_budget_ends_between_checks() {
        let account = LiveAccount::signed_in();
        account.background_check(Check::Clean);
        assert!(signed_in_as_before(&adopt(&account)));
        for _ in 0..=RESTORE_MAX_FAILURES {
            deferred_unsettled_result(&account);
            assert!(signed_in_as_before(&adopt(&account)), "a deferred check is not counted as one that ran");
        }
        assert_eq!(account.port.lock().unwrap().unsettled.as_ref().map(|window| window.failures), Some(0));
        // The next check is up to the whole budget away; the view does not wait for it.
        let earlier = Instant::now().checked_sub(RESTORE_BUDGET).expect("the monotonic clock is older than the budget");
        account.port.lock().unwrap().unsettled.as_mut().unwrap().started = earlier;
        let view = adopt(&account);
        assert_eq!(view.sign_in_state, SignInState::Recovering, "{view:?}");
        assert!(!view.signed_in);
        assert_eq!(view.account_label.as_deref(), Some(live::ACCOUNT));
        let mut port = account.port.lock().unwrap();
        assert!(port.unsettled.is_none() && port.take_lifecycle_event().is_none() && port.identity_binding.is_some());
        port.shutdown();
    }

    fn finished_operation(index: usize) -> OperationId {
        OperationId::parse(&format!("op_finished_{index:04}")).unwrap()
    }

    /// Store the credentials an admission hands over, as the product service's reply does.
    fn admit_for_test(port: &mut DesktopAccountPort, operation: &OperationId) -> Result<(), Refusal> {
        let credentials = &mut port.runtime.credentials;
        CredentialHandoff::execution_session_proof(credentials, Capability::Mcp, operation, Secret::new("fixture_proof"))?;
        CredentialHandoff::settlement_credential(credentials, operation, Secret::new("fixture_settlement"))
    }

    /// A store that filled up before credentials were pruned: the check's worker removes what
    /// belongs to finished operations and leaves an operation that can still be settled alone.
    #[test]
    fn a_background_check_sweeps_the_stored_credentials_of_finished_operations() {
        let account = LiveAccount::signed_in();
        let (finished, held) = (finished_operation(0), finished_operation(1));
        {
            let mut port = account.port.lock().unwrap();
            let root = port.runtime.identity_root.clone().unwrap().join("ledger");
            let mut ledger = FileOperationStore::open(&root).unwrap();
            for operation in [&finished, &held] {
                admit_for_test(&mut port, operation).unwrap();
                let row = intcad_entitlement::OperationRecord::held(operation.clone(), AccountId::new(live::ACCOUNT), Capability::Mcp, EntryCategory::GuiBridgeMcp, 1);
                assert_eq!(ledger.save_new(&row).unwrap(), intcad_entitlement::SaveOutcome::Saved);
            }
            ledger.mark_terminal(&finished, OperationStatus::Charged).unwrap();
            port.runtime.ledger_root = Some(root);
            assert!(WireCredentials::settlement_credential(&port.runtime.credentials, &finished).is_some());
        }
        account.background_check(Check::Clean);
        assert!(signed_in_as_before(&adopt(&account)));
        let mut port = account.port.lock().unwrap();
        let credentials = &port.runtime.credentials;
        assert!(WireCredentials::settlement_credential(credentials, &finished).is_none(), "the finished operation's credential stayed");
        assert!(WireCredentials::execution_session_proof(credentials, &finished).is_none());
        assert!(WireCredentials::settlement_credential(credentials, &held).is_some(), "an operation that can still settle lost its credential");
        assert!(WireCredentials::execution_session_proof(credentials, &held).is_some());
        assert!(!port.runtime.prune_pending.load(Ordering::Acquire), "a pass that found nothing more ends the sweep");
        port.shutdown();
    }

    /// The Windows symptom: a refused write closed the credentials for the run and the account
    /// button said "Checking..." for ever. It now ends in the state that offers Retry and Sign out.
    #[test]
    fn a_credential_store_that_refused_a_write_ends_in_recovery_failed_not_endless_checking() {
        let account = LiveAccount::signed_in();
        {
            let mut port = account.port.lock().unwrap();
            assert!(!port.runtime.credentials.storage_failed());
            let operation = finished_operation(2);
            let key = account.product_store.entries.lock().unwrap().keys().find(|key| key.starts_with("install/")).cloned();
            assert!(key.is_some(), "the fixture's sign-in is stored");
            let digest = account.scope_digest(&mut port);
            account.product_store.fail_next_value(&format!("scope/{digest}/operation/{}/proof", operation.as_str()), "fixture_proof");
            assert!(admit_for_test(&mut port, &operation).is_err());
            assert!(port.runtime.credentials.storage_failed(), "the refused write closed the credentials");
        }
        account.background_check(Check::Clean);
        let view = adopt(&account);
        assert_eq!(view.sign_in_state, SignInState::RecoveryFailed, "{view:?}");
        assert!(view.storage_refused, "the view says why retrying cannot help: {view:?}");
        assert!(!view.signed_in && !view.sign_in_state.recovering());
        assert_eq!(view.account_label.as_deref(), Some(live::ACCOUNT));
        assert!(poll_repaint_after(&view).is_none(), "nothing keeps polling");
        let mut port = account.port.lock().unwrap();
        assert!(port.take_lifecycle_event().is_none(), "a closed store is not a sign-out");
        // Retry cannot help in this run, and the panel must keep saying so after it is pressed.
        let retrying = port.refresh_status().unwrap();
        assert!(retrying.sign_in_state.recovering(), "{retrying:?}");
        wait_for_restart(&port);
        let view = port.poll().expect("the retry's result is adopted");
        assert_eq!(view.sign_in_state, SignInState::RecoveryFailed, "{view:?}");
        assert!(view.storage_refused, "the restart guidance was dropped by Retry: {view:?}");
        port.sign_out().unwrap();
        port.shutdown();
    }

    /// The stuck-machine case: the store refuses a write while the saved sign-in is being
    /// checked at startup. That check ends in the same state and must give the same guidance.
    #[test]
    fn a_store_that_refuses_a_write_during_the_startup_check_shows_the_restart_guidance() {
        let store = TestStore::default();
        let runtime = restart_runtime(
            activate_session(&store),
            ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, status_body_for("acct_desktop_0001").to_string().into_bytes()))]),
            &RecordingOpener::default(),
        );
        let startup = runtime.startup();
        assert!(startup.restart.is_some(), "the saved sign-in is a candidate");
        // The store is at capacity: the next tracked write is refused and closes the credentials.
        let full = store.entries.lock().unwrap().len();
        *store.max_entries.lock().unwrap() = Some(full);
        let mut refused = runtime.credentials.clone();
        assert!(CredentialHandoff::settlement_credential(&mut refused, &finished_operation(30), Secret::new("fixture_settlement")).is_err());
        assert!(runtime.credentials.storage_failed());
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_until("the startup check to give up", || {
            wait_for_restart(&port);
            port.next_identity_poll = Instant::now();
            let _ = port.poll();
            port.view().sign_in_state == SignInState::RecoveryFailed
        });
        let view = port.view();
        assert!(view.storage_refused, "the startup route to recovery-failed lost the restart guidance: {view:?}");
        port.shutdown();
    }

    /// Sign-out on a store that accepts no new entry: the marker is one, so what finished
    /// operations left behind goes first, and then everything goes.
    #[test]
    fn sign_out_succeeds_on_a_store_that_accepts_no_new_entry() {
        let account = LiveAccount::signed_in();
        {
            let mut port = account.port.lock().unwrap();
            let root = port.runtime.identity_root.clone().unwrap().join("ledger");
            let mut ledger = FileOperationStore::open(&root).unwrap();
            for index in 0..3 {
                let operation = finished_operation(index);
                admit_for_test(&mut port, &operation).unwrap();
                let row = intcad_entitlement::OperationRecord::held(operation.clone(), AccountId::new(live::ACCOUNT), Capability::Mcp, EntryCategory::GuiBridgeMcp, 1);
                ledger.save_new(&row).unwrap();
                ledger.mark_terminal(&operation, OperationStatus::Charged).unwrap();
            }
            port.runtime.ledger_root = Some(root);
            let full = account.product_store.entries.lock().unwrap().len();
            *account.product_store.max_entries.lock().unwrap() = Some(full);
            port.sign_out().unwrap();
            wait_for_cleanup(&port);
            assert!(port.cleanup.lock().unwrap().error.is_none(), "the sign-out could not publish its marker on a full store");
        }
        let left: Vec<String> = account.product_store.entries.lock().unwrap().keys().cloned().collect();
        assert!(left.iter().all(|key| key == "login/commit"), "only the revoked commit marker may remain: {left:?}");
        account.port.lock().unwrap().shutdown();
    }

    struct CountingRefresh(Arc<AtomicUsize>);

    /// Answers with tokens of the largest size the identity store accepts.
    struct LargestRefresh(Arc<AtomicUsize>);

    impl solidcraft_account_native::IdentityTransport for LargestRefresh {
        fn refresh(
            &self,
            _: &str,
            _: &Secret,
        ) -> Result<solidcraft_account_native::RefreshResponse, solidcraft_account_native::RefreshTransportError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(solidcraft_account_native::RefreshResponse {
                access_token: Secret::new("a".repeat(2400)),
                refresh_token: Secret::new("r".repeat(2400)),
                provider_account_id: "provider_account".to_owned(),
                expires_in: Some(Duration::from_secs(600)),
                email: None,
            })
        }
    }

    fn stored_bytes(store: &TestStore) -> usize {
        store.entries.lock().unwrap().values().map(String::len).sum()
    }

    /// A store that is full by size, not by count: the reservation has to prove room for the
    /// largest pair the provider may return, or the answer could be refused after the refresh
    /// token is spent.
    #[test]
    fn a_renewal_at_byte_capacity_is_sent_only_when_the_largest_answer_fits() {
        let store = TestStore::default();
        let session = activate_session(&store);
        let scope = session.authenticated_scope().unwrap();
        let product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, status_body_for("acct_desktop_0001").to_string().into_bytes()))]);
        let scratch = IdentityScratch::new();
        let sent = Arc::new(AtomicUsize::new(0));
        let identity = identity_fixture_with(&test_config(), &store, &scratch.0, product, Box::new(LargestRefresh(Arc::clone(&sent))));
        let now = unix_seconds();
        identity
            .adopt_verified_login("provider_account", scope.account().as_str(), Secret::new("old_bearer"), Secret::new("fixture_refresh"),
                now - 600, now - 1, scope.session_binding().as_str(), None)
            .unwrap();
        let before = store.entries.lock().unwrap().clone();
        let held = stored_bytes(&store);

        // Room for a small pair, not for the largest.
        *store.max_bytes.lock().unwrap() = Some(held + 3000);
        assert_eq!(identity.ensure(IdentityTrigger::Background, RESTART_STATUS_TIMEOUT).unwrap_err(), IdentityError::Storage);
        assert_eq!(sent.load(Ordering::SeqCst), 0, "the refresh token was spent although the largest answer would not fit");
        assert_eq!(*store.entries.lock().unwrap(), before, "a refused reservation leaves the login as it was");
        assert!(matches!(identity.status(), IdentityStatus::Recovering | IdentityStatus::Active { .. }), "the login is not signed out");

        // Room for the reservation: whatever the provider answers then fits.
        *store.max_bytes.lock().unwrap() = Some(held + 3 * 2400 + 64);
        let lease = identity.ensure(IdentityTrigger::Background, RESTART_STATUS_TIMEOUT).unwrap();
        assert_eq!(lease.access_token().expose_secret().len(), 2400);
        assert_eq!(sent.load(Ordering::SeqCst), 1);
        assert!(stored_bytes(&store) <= held + 3 * 2400 + 64);
    }

    impl solidcraft_account_native::IdentityTransport for CountingRefresh {
        fn refresh(
            &self,
            _: &str,
            _: &Secret,
        ) -> Result<solidcraft_account_native::RefreshResponse, solidcraft_account_native::RefreshTransportError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(solidcraft_account_native::RefreshResponse {
                access_token: Secret::new("rotated_bearer"),
                refresh_token: Secret::new("rotated_refresh"),
                provider_account_id: "provider_account".to_owned(),
                expires_in: Some(Duration::from_secs(600)),
                email: None,
            })
        }
    }

    /// The provider rotates the refresh token when it answers. A renewal that is sent before
    /// the replacement can be stored loses the sign-in on a store that accepts no new entry:
    /// the old refresh token is spent and the new one was never kept.
    #[test]
    fn a_renewal_is_not_sent_until_its_replacement_can_be_stored() {
        let store = TestStore::default();
        let session = activate_session(&store);
        let scope = session.authenticated_scope().unwrap();
        let product = ScriptedProduct::scripted(vec![Ok(WireResponse::new(200, status_body_for("acct_desktop_0001").to_string().into_bytes()))]);
        let scratch = IdentityScratch::new();
        let sent = Arc::new(AtomicUsize::new(0));
        let identity = identity_fixture_with(&test_config(), &store, &scratch.0, product, Box::new(CountingRefresh(Arc::clone(&sent))));
        let now = unix_seconds();
        identity
            .adopt_verified_login("provider_account", scope.account().as_str(), Secret::new("old_bearer"), Secret::new("fixture_refresh"),
                now - 600, now - 1, scope.session_binding().as_str(), None)
            .unwrap();
        let full = store.entries.lock().unwrap().len();
        *store.max_entries.lock().unwrap() = Some(full);

        assert_eq!(identity.ensure(IdentityTrigger::Background, RESTART_STATUS_TIMEOUT).unwrap_err(), IdentityError::Storage);
        assert_eq!(sent.load(Ordering::SeqCst), 0, "the refresh token was spent although its replacement could not be stored");
        assert_eq!(store.entries.lock().unwrap().len(), full, "a refused reservation leaves nothing behind");

        // With room, the same login renews once and keeps the replacement.
        *store.max_entries.lock().unwrap() = None;
        let lease = identity.ensure(IdentityTrigger::Background, RESTART_STATUS_TIMEOUT).unwrap();
        assert_eq!(lease.access_token().expose_secret(), "rotated_bearer");
        assert_eq!(sent.load(Ordering::SeqCst), 1);
    }

    /// A replayed Direct Control id whose journal row is terminal is finalized, whatever the
    /// server lookup would say: after the prune the lookup has no credential to send.
    #[test]
    fn a_replayed_direct_control_id_with_a_terminal_row_is_finalized_without_a_server_lookup() {
        struct Billing;
        impl intcad_entitlement::BillingPort for Billing {
            fn admit(&mut self, _: &OperationId, _: Capability, _: EntryCategory) -> Result<Grant, Refusal> {
                panic!("a finalized operation is not admitted")
            }
            fn commit(&mut self, _: &OperationId, result: BillingResult) -> Result<BillingResult, Refusal> {
                Ok(result)
            }
            fn release(&mut self, _: &OperationId, _: RefusalCode) -> Result<(), Refusal> {
                Ok(())
            }
        }
        struct Clock;
        impl MonotonicClock for Clock {
            fn now(&self) -> MonotonicInstant {
                MonotonicInstant::from_millis(20_000)
            }
            fn wall_now(&self) -> SystemTime {
                UNIX_EPOCH
            }
        }
        /// Available, but its operation lookup refuses, as the product client does once the
        /// operation's stored credential is gone.
        struct NoLookup;
        impl AccountService for NoLookup {
            fn status(&self) -> Result<Availability, Refusal> {
                Ok(Availability { online: true, version_supported: true, model_available: true, balance: 10, held: 0, reasons: Vec::new() })
            }
            fn authorize(&mut self, _: &AuthenticatedHostScope, _: Capability) -> Result<Grant, Refusal> {
                Err(account_unavailable("not reached"))
            }
            fn begin(&mut self, _: &AuthenticatedHostScope, _: &OperationId, _: Capability, _: EntryCategory) -> Result<Admission, Refusal> {
                Err(account_unavailable("not reached"))
            }
            fn finalize(&mut self, _: &AuthenticatedHostScope, _: &OperationId, _: BillingResult) -> Result<OperationStatus, Refusal> {
                Err(account_unavailable("not reached"))
            }
            fn operation(&self, _: &AuthenticatedHostScope, _: &OperationId) -> Result<OperationStatus, Refusal> {
                Err(account_unavailable("no stored credential for this operation"))
            }
        }
        let scratch = IdentityScratch::new();
        let session = active_session();
        let scope = session.authenticated_scope().unwrap();
        let (mut request, _) = solidcraft_ui_egui::ControlRequest::trusted_control("document.inspect", json!({}));
        let operation = request.operation().unwrap().clone();
        let mut ledger = FileOperationStore::open(&scratch.0).unwrap();
        let row = intcad_entitlement::OperationRecord::held(operation.clone(), scope.account().clone(), Capability::Control, EntryCategory::DirectControl, 1);
        ledger.save_new(&row).unwrap();
        ledger.mark_terminal(&operation, OperationStatus::Charged).unwrap();

        let mut app = SolveApp::new(solidcraft_engine::Session::default(), Default::default());
        let mut budget = BudgetTable::unverified_default();
        budget.set_verified(Capability::Control, EntryCategory::DirectControl, Duration::from_secs(1));
        app.install_billing(Box::new(Billing), budget);
        app.install_commit_authority(scope, Box::new(NoLookup), Box::new(Clock));
        app.install_review_store(Box::new(PrunedOperationStore::new(ledger, session)));
        let control::Outcome::Done(reply) = control::handle(&mut app, &egui::Context::default(), &mut request) else {
            panic!("a replayed id is answered at once");
        };
        assert_eq!(reply["errorDetails"]["code"], "OperationFinalized", "{reply}");
    }

    /// The time between the in-process revoke and the durable marker is the window in which a
    /// close or crash loses the sign-out. Nothing is deleted in it: the marker is tried first.
    #[test]
    fn a_sign_out_tries_its_marker_before_it_deletes_anything() {
        for full in [false, true] {
            let account = LiveAccount::signed_in();
            let mut port = account.port.lock().unwrap();
            let root = port.runtime.identity_root.clone().unwrap().join("ledger");
            let mut ledger = FileOperationStore::open(&root).unwrap();
            for index in 0..40 {
                let operation = finished_operation(index);
                admit_for_test(&mut port, &operation).unwrap();
                let row = intcad_entitlement::OperationRecord::held(operation.clone(), AccountId::new(live::ACCOUNT), Capability::Mcp, EntryCategory::GuiBridgeMcp, 1);
                ledger.save_new(&row).unwrap();
                ledger.mark_terminal(&operation, OperationStatus::Charged).unwrap();
            }
            port.runtime.ledger_root = Some(root);
            let store = &account.product_store;
            let held = store.entries.lock().unwrap().len();
            if full {
                *store.max_entries.lock().unwrap() = Some(held);
            }
            let (release, gate) = channel();
            store.block_next_set("auth/logout_pending", gate);
            let deletes = store.delete_calls.load(Ordering::SeqCst);
            port.sign_out().unwrap();
            store.wait_until_set_blocked();
            assert_eq!(store.delete_calls.load(Ordering::SeqCst), deletes, "full={full}: something was deleted before the marker was tried");
            assert_eq!(store.entries.lock().unwrap().len(), held);
            release.send(()).unwrap();
            wait_for_cleanup(&port);
            assert!(port.cleanup.lock().unwrap().error.is_none(), "full={full}: the sign-out did not complete");
            let left: Vec<String> = store.entries.lock().unwrap().keys().cloned().collect();
            assert!(left.iter().all(|key| key == "login/commit"), "full={full}: {left:?}");
            port.shutdown();
        }
    }

    /// The journal the bridge worker opens in production forgets an operation's stored
    /// credentials at its terminal row.
    #[test]
    fn the_production_bridge_journal_prunes_at_the_terminal_row() {
        let scratch = IdentityScratch::new();
        let mut runtime = verified_restart_runtime(active_session());
        runtime.ledger_root = Some(scratch.0.join("ledger"));
        let scope = runtime.authenticated_scope().unwrap();
        let generation = runtime.credentials.authority_generation();
        assert!(runtime.install_proved_service(&scope, generation), "the fixture installs the production service");
        let journal = runtime.service.as_ref().unwrap().bridge_journal().expect("the production service has a bridge journal");
        let mut store = journal().expect("the journal opens");
        let operation = finished_operation(9);
        let mut credentials = runtime.credentials.clone();
        CredentialHandoff::execution_session_proof(&mut credentials, Capability::Mcp, &operation, Secret::new("fixture_proof")).unwrap();
        CredentialHandoff::settlement_credential(&mut credentials, &operation, Secret::new("fixture_settlement")).unwrap();
        let row = intcad_entitlement::OperationRecord::held(operation.clone(), scope.account().clone(), Capability::Mcp, EntryCategory::GuiBridgeMcp, 1);
        store.save_new(&row).unwrap();
        store.record_settlement_intent(&operation, SettlementIntent::Commit(BillingResult::Unknown)).unwrap();
        assert!(WireCredentials::settlement_credential(&credentials, &operation).is_some(), "an unsettled operation keeps its credential");
        store.mark_terminal(&operation, OperationStatus::Charged).unwrap();
        assert!(WireCredentials::settlement_credential(&credentials, &operation).is_none());
        assert!(WireCredentials::execution_session_proof(&credentials, &operation).is_none());
    }

    /// Direct Control keeps no ledger row, so no terminal row ever takes its two stored
    /// credentials. The settlement that ends it does: once the server's answer is terminal and
    /// no row exists, nothing can settle or look the operation up again. An operation with a
    /// row is left to its row, and an answer that is not terminal keeps what a retry needs.
    #[test]
    fn a_terminal_settlement_of_an_operation_without_a_ledger_row_takes_its_credentials() {
        let reply = |operation: &OperationId, state: &str, terminal: bool, result: &str| {
            Ok(WireResponse::new(200, json!({
                "operation_id": operation.as_str(), "state": state, "terminal": terminal, "result": result,
                "finalized_at": if terminal { json!("2026-01-01T00:00:00.000Z") } else { Value::Null },
                "settlement_deadline": "2026-01-01T00:10:00.000Z"
            }).to_string().into_bytes()))
        };
        let (direct, journaled, unknown, released) = (finished_operation(20), finished_operation(21), finished_operation(22), finished_operation(23));
        let product = ScriptedProduct::scripted(vec![
            reply(&direct, "CHARGED", true, "SUCCEEDED"),
            reply(&journaled, "CHARGED", true, "SUCCEEDED"),
            reply(&unknown, "PENDING", false, "UNKNOWN"),
            reply(&released, "RELEASED", true, "FAILED_NO_EFFECT"),
        ]);
        let scratch = IdentityScratch::new();
        let mut runtime = restart_runtime(active_session(), product, &RecordingOpener::default());
        let root = scratch.0.join("ledger");
        let mut ledger = FileOperationStore::open(&root).unwrap();
        runtime.ledger_root = Some(root);
        let scope = runtime.authenticated_scope().unwrap();
        let generation = runtime.credentials.authority_generation();
        assert!(runtime.install_proved_service(&scope, generation));
        let mut credentials = runtime.credentials.clone();
        for operation in [&direct, &journaled, &unknown, &released] {
            CredentialHandoff::execution_session_proof(&mut credentials, Capability::Control, operation, Secret::new("fixture_proof")).unwrap();
            CredentialHandoff::settlement_credential(&mut credentials, operation, Secret::new("fixture_settlement")).unwrap();
        }
        let row = intcad_entitlement::OperationRecord::held(journaled.clone(), scope.account().clone(), Capability::Mcp, EntryCategory::GuiBridgeMcp, 1);
        ledger.save_new(&row).unwrap();
        let stored = |operation: &OperationId| {
            (WireCredentials::execution_session_proof(&credentials, operation).is_some(), WireCredentials::settlement_credential(&credentials, operation).is_some())
        };
        let service = runtime.service.as_mut().unwrap();

        assert_eq!(service.finalize(&scope, &direct, BillingResult::Succeeded).unwrap(), OperationStatus::Charged);
        assert_eq!(stored(&direct), (false, false), "a settled operation with no row kept its credentials");
        assert_eq!(service.finalize(&scope, &journaled, BillingResult::Succeeded).unwrap(), OperationStatus::Charged);
        assert_eq!(stored(&journaled), (true, true), "a journaled operation keeps them until its row is terminal");
        assert_eq!(service.finalize(&scope, &unknown, BillingResult::Unknown).unwrap(), OperationStatus::Pending);
        assert_eq!(stored(&unknown), (true, true), "a pending settlement keeps what its retry sends");
        assert_eq!(service.finalize(&scope, &released, BillingResult::FailedNoEffect).unwrap(), OperationStatus::Released);
        assert_eq!(stored(&released), (false, false));
    }

    /// A sweep pass whose delete the store refused stays scheduled: the next background check
    /// tries again, and once the store recovers that check removes the credential and the sweep
    /// stops.
    #[test]
    fn a_sweep_whose_delete_failed_is_retried_by_the_next_check_and_then_stops() {
        let account = LiveAccount::signed_in();
        let finished = finished_operation(40);
        {
            let mut port = account.port.lock().unwrap();
            let root = port.runtime.identity_root.clone().unwrap().join("ledger");
            let mut ledger = FileOperationStore::open(&root).unwrap();
            admit_for_test(&mut port, &finished).unwrap();
            let row = intcad_entitlement::OperationRecord::held(finished.clone(), AccountId::new(live::ACCOUNT), Capability::Mcp, EntryCategory::GuiBridgeMcp, 1);
            ledger.save_new(&row).unwrap();
            ledger.mark_terminal(&finished, OperationStatus::Charged).unwrap();
            port.runtime.ledger_root = Some(root);
        }
        let stored = || {
            let port = account.port.lock().unwrap();
            WireCredentials::settlement_credential(&port.runtime.credentials, &finished).is_some()
        };
        let pending = || account.port.lock().unwrap().runtime.prune_pending.load(Ordering::Acquire);

        account.product_store.fail_delete.store(true, Ordering::SeqCst);
        account.background_check(Check::Clean);
        assert!(signed_in_as_before(&adopt(&account)), "a failed delete is not a sign-in problem");
        assert!(stored(), "the store refused the delete");
        assert!(pending(), "the sweep stopped although an eligible credential was left");

        account.product_store.fail_delete.store(false, Ordering::SeqCst);
        account.background_check(Check::Clean);
        assert!(signed_in_as_before(&adopt(&account)));
        assert!(!stored(), "the next check did not retry the delete");
        assert!(!pending(), "a pass that left nothing ends the sweep");
        account.port.lock().unwrap().shutdown();
    }
}
