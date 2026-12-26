//! Desktop identity-only account composition root.
//!
//! The runtime owns the one credential session and identity lifecycle and installs the UI
//! account port. Login, refresh, restore, sign-out and account switch are kept; there is no
//! credit, balance, billing, ledger, installation or operation state. Local CAD never requires
//! a signed-in account and an account failure leaves local work available.

use std::collections::HashSet;
use std::process::Stdio;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use solidcraft_account_native::{
    CredentialSession, DeviceCodeFlow, DeviceCodeMode, DeviceCodePoll, DeviceCodeTransport, IdentityDomain, IdentityError, IdentityLifecycle,
    IdentityStatus, KeyringStore, ProductExchangeError, ProductSessionExchange, ServerVerifiedProductSession, StatusSessionVerifier,
    SystemIdentityClock, UreqDeviceCodeTransport, UreqTransport, WireConnection, WorkOsPublicClient,
};
use intcad_entitlement::{BudgetTable, Capability, CredentialErrorCode, EntryCategory, Refusal, RefusalCode};
use solidcraft_ui_egui::SolveApp;
use solidcraft_ui_egui::account::{
    AccountPort, AccountView, DeleteAccountGuide, DeviceCode, LifecycleEvent, OwnModelView, SignInState, State, Timestamp,
};

const PRODUCT_REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const RESTART_STATUS_CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
// Three five-second status requests and two five-second polling gaps, plus five
// seconds for local work, matching the pre-billing identity check budget. The
// monotonic deadline also covers a stalled worker.
const RESTORE_BUDGET: Duration = Duration::from_secs(30);
const RESTORE_MAX_FAILURES: u8 = 3;
const IDENTITY_POLL_INTERVAL: Duration = Duration::from_secs(5);
// Pre-billing application shutdown budget: one bounded request plus one second to persist a
// replacement already returned by an in-flight rotation. Distinct from the 30s restore budget.
const SHUTDOWN_TIMEOUT: Duration = PRODUCT_REQUEST_TIMEOUT.saturating_add(Duration::from_secs(1));
const MAX_LOGIN_WORKERS: usize = 4;

/// The durable sign-out state read once before the window exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StartupLogout {
    Clear,
    ReadableTombstone,
    Unreadable,
}

/// Account facts read once before the window exists.
#[derive(Clone, Debug)]
pub struct AccountStartup {
    identity_setup_error: Option<IdentityError>,
    identity_initialized: bool,
    secure_store: bool,
    logout: StartupLogout,
    status: Option<IdentityStatus>,
    pending_restore: bool,
}

impl AccountStartup {
    fn account_label(&self) -> Option<String> {
        match self.status.as_ref()? {
            IdentityStatus::Active { account_id, .. } | IdentityStatus::PendingVerification { account_id } => Some(account_id.clone()),
            _ => None,
        }
    }
}

/// The reviewed values a desktop provider sign-in needs. They come only from explicit build
/// configuration, never from preferences, environment heuristics or server responses.
#[derive(Clone)]
pub struct DesktopAccountConfig {
    client: WorkOsPublicClient,
    product: WireConnection,
    verification_origin: String,
}

impl DesktopAccountConfig {
    pub fn new(workos_public_client_id: &str, product_https_origin: &str, authkit_verification_origin: &str) -> Option<Self> {
        let client = WorkOsPublicClient::new(workos_public_client_id)?;
        let product = crate::keyring_store::product_connection(product_https_origin, env!("CARGO_PKG_VERSION"))?;
        let verification = WireConnection::new(authkit_verification_origin, env!("CARGO_PKG_VERSION")).ok()?;
        Some(Self { client, product, verification_origin: verification.base_url().to_owned() })
    }
}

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
    let record = std::hint::black_box(include_str!(concat!(env!("OUT_DIR"), "/macos-account-v1")));
    let (_, fields) = record.split_once('\0')?;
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

fn desktop_budget() -> BudgetTable {
    let mut budget = BudgetTable::unverified_default();
    budget.set_verified(Capability::Review, EntryCategory::ReviewPanel, Duration::from_secs(600));
    let bound = Duration::from_secs(280);
    budget.set_verified(Capability::Control, EntryCategory::DirectControl, bound);
    budget.set_verified(Capability::Mcp, EntryCategory::HeadlessMcp, bound);
    budget.set_verified(Capability::Mcp, EntryCategory::GuiBridgeMcp, bound);
    budget.set_verified(Capability::Dfm, EntryCategory::CliDfm, bound);
    budget.set_verified(Capability::Harness, EntryCategory::Mastra, bound);
    budget
}

pub struct AccountRuntime {
    credentials: CredentialSession,
    identity: Option<IdentityLifecycle>,
    identity_setup_error: Option<IdentityError>,
    secure_store: bool,
    config: Option<DesktopAccountConfig>,
    budget: BudgetTable,
    _keyring_lock: Option<std::fs::File>,
}

impl AccountRuntime {
    pub fn desktop() -> Self {
        Self::desktop_with_config(trusted_desktop_config())
    }

    fn desktop_with_config(config: Option<DesktopAccountConfig>) -> Self {
        let paths = solidcraft_account_native::AccountPaths::for_current_user();
        let directory = paths.as_ref().map(solidcraft_account_native::AccountPaths::root);
        let keyring_lock =
            config.as_ref().and(directory).and_then(|directory| crate::keyring_store::try_lock_account_namespace(directory).ok().flatten());
        let credentials = match (&config, &keyring_lock) {
            (Some(config), Some(_)) => CredentialSession::new(Box::new(KeyringStore::new(crate::keyring_store::account_keyring_service(&config.product)))),
            (config, _) => {
                if config.is_some() {
                    solidcraft_engine::note!("account: another desktop holds the secure store, or its lock is unavailable");
                }
                CredentialSession::without_persistence()
            }
        };
        let secure_store = credentials.is_persistent();
        let mut identity = None;
        let mut identity_setup_error = None;
        if let Some(config) = &config {
            let domain = IdentityDomain::new("desktop", config.client.client_id(), config.product.base_url());
            let built = domain.ok_or(IdentityError::NotConfigured).and_then(|domain| {
                let directory = keyring_lock.as_ref().and(directory).ok_or(IdentityError::Storage)?;
                IdentityLifecycle::new(
                    domain,
                    Box::new(KeyringStore::new(crate::keyring_store::account_keyring_service(&config.product))),
                    config.product.clone(),
                    Box::new(StatusSessionVerifier::new(
                        UreqTransport::with_limits(PRODUCT_REQUEST_TIMEOUT, RESTART_STATUS_CONNECT_TIMEOUT),
                        config.product.clone(),
                    )),
                    Box::new(SystemIdentityClock::new()),
                    directory.to_owned(),
                )
            });
            match built {
                Ok(mut lifecycle) => {
                    lifecycle.set_refresh_preserves_binding(true);
                    identity = Some(lifecycle);
                }
                Err(error) => {
                    identity_setup_error = Some(error);
                    solidcraft_engine::note!("account: the identity lifecycle could not be opened; sign-in stays unavailable");
                }
            }
        }
        if config.is_none() {
            solidcraft_engine::note!("account: no complete WorkOS/AuthKit/product origin configuration; sign-in stays unavailable");
        }
        Self { credentials, identity, identity_setup_error, secure_store, config, budget: desktop_budget(), _keyring_lock: keyring_lock }
    }

    #[cfg(test)]
    pub fn with_session(credentials: CredentialSession) -> Self {
        let secure_store = credentials.is_persistent();
        Self {
            credentials,
            identity: None,
            identity_setup_error: None,
            secure_store,
            config: None,
            budget: desktop_budget(),
            _keyring_lock: None,
        }
    }

    pub fn startup(&self) -> AccountStartup {
        let logout = match self.credentials.logout_pending().and_then(|pending| if pending { Ok(true) } else { self.credentials.interrupted_login() }) {
            Ok(true) => StartupLogout::ReadableTombstone,
            Ok(false) => StartupLogout::Clear,
            Err(_) => StartupLogout::Unreadable,
        };
        let status = self.identity.as_ref().map(IdentityLifecycle::status);
        let pending_restore = logout == StartupLogout::Clear
            && status.as_ref().is_some_and(|status| !matches!(status, IdentityStatus::SignedOut));
        AccountStartup {
            identity_setup_error: self.identity_setup_error,
            identity_initialized: self.identity.is_some(),
            secure_store: self.secure_store,
            logout,
            status,
            pending_restore,
        }
    }

    pub fn budget(&self) -> &BudgetTable {
        &self.budget
    }
}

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
}

struct LoginChallenge {
    prompt: DeviceCode,
    received_at: Instant,
    deadline: Instant,
}

impl Default for LoginStatus {
    fn default() -> Self {
        Self { attempt: 0, phase: LoginPhase::Idle, challenge: None, challenge_received: false, account: None }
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
}

type LoginWait = dyn Fn(Duration, Instant, &dyn Fn() -> bool) -> bool + Sync;

/// Canceled attempts may still be inside one bounded provider request. Keep a small fixed number
/// of their handles so retry never joins a live worker on the window thread.

type LoginRunner = Arc<dyn Fn(LoginTask) -> Result<std::thread::JoinHandle<()>, Refusal> + Send + Sync>;

fn production_login_runner() -> LoginRunner {
    Arc::new(|task| {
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
    let LoginTask { attempt, client, connection: _, verification_origin, credentials, identity, status, persist_gate } = task;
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
        Err(ProductExchangeError::EmailUnverified) => {
            finish(&status, attempt, LoginPhase::Failed(RefusalCode::EmailUnverified), None);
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
    match credentials.stage_verified_login(&provider, &product, attempt, &generation_current) {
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
                if let Ok(mut status) = status.lock()
                    && status.attempt == attempt
                {
                    status.phase = LoginPhase::Done;
                    status.challenge = None;
                    status.account = Some(login.account_id);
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

#[derive(Default)]
struct CleanupStatus {
    pending: Option<u64>,
    completed: bool,
    error: Option<Refusal>,
}

struct CheckResult {
    seq: u64,
    binding: Option<(String, String)>,
    journal_binding: Option<String>,
    result: Result<IdentityStatus, IdentityError>,
}

struct SwitchPending {
    account: Option<String>,
    at: Option<Instant>,
}

struct DesktopAccountPort {
    runtime: AccountRuntime,
    view: AccountView,
    logout: StartupLogout,
    secure_store: bool,
    generation: u64,
    cleanup: Arc<Mutex<CleanupStatus>>,
    check_seq: u64,
    check_in_flight: bool,
    check_rx: Mutex<Option<Receiver<CheckResult>>>,
    next_check: Instant,
    check_started: Option<Instant>,
    check_failures: u8,
    /// A signed-in view is in an unconfirmed periodic check window. Once the count or time
    /// budget is spent the view falls back to recovering, while later checks may restore it.
    signed_in_recovery: bool,
    active_account: Option<String>,
    lifecycle: Option<LifecycleEvent>,
    identity_expired: bool,
    workers: Vec<std::thread::JoinHandle<()>>,
    check_worker_id: Option<std::thread::ThreadId>,
    check_worker_ids: HashSet<std::thread::ThreadId>,
    check_cancel: Arc<AtomicBool>,
    login_attempt: u64,
    login_status: Arc<Mutex<LoginStatus>>,
    open_when_ready: Option<(u64, Instant)>,
    switch_from: Option<(u64, String)>,
    switch_retry: Option<String>,
    switch_pending: Option<SwitchPending>,
    persist_gate: Arc<Mutex<()>>,
    login_workers: Vec<std::thread::JoinHandle<()>>,
    browser: Arc<dyn BrowserLauncher>,
    runner: LoginRunner,
}

fn identity_refusal(error: IdentityError) -> Option<RefusalCode> {
    match error {
        IdentityError::EmailUnverified => Some(RefusalCode::EmailUnverified),
        IdentityError::VersionUnsupported => Some(RefusalCode::VersionUnsupported),
        IdentityError::Rejected | IdentityError::NotConfigured | IdentityError::SessionChanged => {
            Some(RefusalCode::AuthRequired)
        }
        IdentityError::SignedOut => Some(RefusalCode::AuthRequired),
        IdentityError::Transient
        | IdentityError::Throttled(_)
        | IdentityError::VerificationPending
        | IdentityError::Protocol
        | IdentityError::Storage
        | IdentityError::Busy => None,
    }
}

impl DesktopAccountPort {
    fn new(runtime: AccountRuntime, startup: &AccountStartup) -> Self {
        let view = current_view(startup);
        let mut port = Self {
            runtime,
            view,
            logout: startup.logout,
            secure_store: startup.secure_store,
            generation: 0,
            cleanup: Arc::new(Mutex::new(CleanupStatus::default())),
            check_seq: 0,
            check_in_flight: false,
            check_rx: Mutex::new(None),
            next_check: Instant::now(),
            check_started: None,
            check_failures: 0,
            signed_in_recovery: false,
            active_account: startup.account_label(),
            lifecycle: None,
            identity_expired: false,
            workers: Vec::new(),
            check_worker_id: None,
            check_worker_ids: HashSet::new(),
            check_cancel: Arc::new(AtomicBool::new(false)),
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
        if startup.pending_restore {
            port.view = recovering_view(startup.account_label(), false);
            port.start_identity_check();
        }
        port
    }

    fn decorated(&self, mut view: AccountView) -> AccountView {
        if view.signed_in && view.account_label == self.active_account {
            view.account_label = self.active_account.clone();
        }
        view
    }

    fn start_identity_check(&mut self) {
        if self.check_in_flight {
            return;
        }
        let Some(identity) = self.runtime.identity.clone() else {
            self.view = current_unavailable_view(&self.runtime, self.logout, self.secure_store);
            return;
        };
        if self.view.signed_in {
            self.signed_in_recovery = true;
        } else {
            self.view = recovering_view(self.active_account.clone().or_else(|| self.view.account_label.clone()), false);
        }
        if self.check_started.is_none() {
            self.check_started = Some(Instant::now());
        }
        self.check_seq = self.check_seq.wrapping_add(1);
        let seq = self.check_seq;
        let (tx, rx) = mpsc::channel();
        if let Ok(mut slot) = self.check_rx.lock() {
            *slot = Some(rx);
        }
        self.check_in_flight = true;
        self.next_check = Instant::now() + IDENTITY_POLL_INTERVAL;
        let cancel = Arc::new(AtomicBool::new(false));
        self.check_cancel = Arc::clone(&cancel);
        let credentials = self.runtime.credentials.clone();
        let worker = std::thread::Builder::new().name("intcad-account-check".into()).spawn(move || {
            let before = credentials.bound_identity();
            let journal_before = identity.current_login_binding();
            let result = match identity.recheck_status_cancellable(RESTORE_BUDGET, cancel.as_ref()) {
                Ok(_) => Ok(identity.status()),
                Err(IdentityError::SignedOut) => Ok(IdentityStatus::SignedOut),
                Err(error) => Err(error),
            };
            let after = credentials.bound_identity();
            let journal_after = identity.current_login_binding();
            let (binding, result) = if before != after || journal_before != journal_after {
                (before, Err(IdentityError::SessionChanged))
            } else {
                (before, result)
            };
            let stale_active = match &result {
                Ok(IdentityStatus::Active { account_id, login_generation, token_generation, .. }) => match &binding {
                    Some((account, binding)) => {
                        account != account_id
                            || identity.verified_generation_for(account, binding) != Some((*login_generation, *token_generation))
                    }
                    None => false,
                },
                _ => false,
            };
            let result = if stale_active { Err(IdentityError::SessionChanged) } else { result };
            let _ = tx.send(CheckResult { seq, binding, journal_binding: journal_before, result });
        });
        match worker {
            Ok(handle) => {
                let id = handle.thread().id();
                self.check_worker_id = Some(id);
                self.check_worker_ids.insert(id);
                self.workers.push(handle);
            }
            Err(_) => {
                self.check_in_flight = false;
                if let Ok(mut slot) = self.check_rx.lock() {
                    *slot = None;
                }
                self.fail_restore(None);
            }
        }
    }

    fn cancel_check(&mut self) {
        self.check_seq = self.check_seq.wrapping_add(1);
        self.check_in_flight = false;
        self.check_worker_id = None;
        self.check_cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        self.signed_in_recovery = false;
        self.check_failures = 0;
        if let Ok(mut slot) = self.check_rx.lock() {
            *slot = None;
        }
        self.check_started = None;
    }

    fn check_timed_out(&self, now: Instant) -> bool {
        self.check_started
            .and_then(|start| now.checked_duration_since(start))
            .is_some_and(|elapsed| elapsed >= RESTORE_BUDGET)
    }

    fn check_exhausted(&self, now: Instant) -> bool {
        self.check_failures >= RESTORE_MAX_FAILURES || self.check_timed_out(now)
    }

    /// Hold an already verified view through bounded unconfirmed checks. Once the consecutive
    /// failure count or elapsed window is spent, present the kept identity as recovering without
    /// revoking it; a later confirmed check returns to the signed-in view and resets the budget.
    fn settle_unconfirmed_signed_in(&mut self, now: Instant) -> bool {
        if !(self.view.signed_in || self.signed_in_recovery) {
            return false;
        }
        self.signed_in_recovery = true;
        if self.view.signed_in && !self.check_exhausted(now) {
            self.next_check = now + IDENTITY_POLL_INTERVAL;
        } else {
            self.view = recovering_view(self.active_account.clone(), false);
            self.next_check = now + IDENTITY_POLL_INTERVAL;
        }
        true
    }

    /// The elapsed recovery budget ends a signed-in or startup-restore view even when the next
    /// check has not returned yet. A signed-in view stays recoverable; a startup restore stops
    /// its automatic checks and offers the existing manual retry.
    fn expire_signed_in_check(&mut self, now: Instant) -> Option<AccountView> {
        if !self.check_timed_out(now) {
            return None;
        }
        if self.view.signed_in && self.signed_in_recovery {
            self.view = recovering_view(self.active_account.clone(), false);
            Some(self.view.clone())
        } else if self.view.sign_in_state == SignInState::Recovering && !self.signed_in_recovery {
            self.fail_restore(None);
            Some(self.view.clone())
        } else {
            None
        }
    }

    fn fail_restore(&mut self, sign_in_error: Option<RefusalCode>) {
        self.cancel_check();
        self.check_failures = 0;
        self.view = AccountView {
            sign_in_state: SignInState::RecoveryFailed,
            sign_in_error,
            account_label: self.active_account.clone().or_else(|| self.view.account_label.clone()),
            storage_refused: self.runtime.credentials.storage_failed(),
            ..AccountView::unavailable()
        };
        solidcraft_engine::note!("account: saved sign-in could not be confirmed; automatic checks stopped");
    }

    fn signed_out_failed(&mut self, code: RefusalCode) {
        self.cancel_check();
        self.view = AccountView {
            sign_in_state: SignInState::Failed,
            sign_in_error: Some(code),
            ..AccountView::signed_out()
        };
    }

    fn poll_check(&mut self) -> Option<AccountView> {
        let received = self.check_rx.lock().ok().and_then(|slot| {
            slot.as_ref().and_then(|rx| match rx.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(CheckResult {
                    seq: self.check_seq,
                    binding: None,
                    journal_binding: None,
                    result: Err(IdentityError::Protocol),
                }),
            })
        });
        let Some(mut check) = received else { return None };
        if let Ok(mut slot) = self.check_rx.lock() {
            *slot = None;
        }
        if !self.check_in_flight || check.seq != self.check_seq {
            return None;
        }
        self.check_in_flight = false;
        let now = Instant::now();
        let mut changed = false;
        let checked_binding = check.binding.clone();
        let current_journal = self.runtime.identity.as_ref().and_then(IdentityLifecycle::current_login_binding);
        if check.journal_binding != current_journal {
            check.result = Err(IdentityError::SessionChanged);
        }
        match check.result {
            Ok(IdentityStatus::Active { account_id, email, .. }) => {
                let same_account = self.view.same_account_returned;
                self.active_account = Some(account_id.clone());
                self.view = signed_in_view(account_id, email);
                self.view.same_account_returned = same_account;
                self.identity_expired = false;
                self.check_failures = 0;
                self.check_started = None;
                self.signed_in_recovery = false;
                self.next_check = now + IDENTITY_POLL_INTERVAL;
                changed = true;
            }
            Ok(IdentityStatus::SignedOut) => {
                self.check_started = None;
                self.check_failures = 0;
                self.signed_in_recovery = false;
                let was_recovering = self.view.sign_in_state.recovering();
                if self.view.signed_in || was_recovering {
                    // A failed signed-in identity or restore candidate the service permanently
                    // invalidated (for example invalid_grant during refresh) retires its stored
                    // credentials through the existing fenced sign-out; the expired state is
                    // shown once cleanup is confirmed.
                    match self.revoke(LifecycleEvent::SignedOut, checked_binding.clone()) {
                        Ok(()) => self.identity_expired = true,
                        Err(error) => {
                            self.runtime.credentials.revoke_in_process();
                            self.lifecycle = Some(LifecycleEvent::SignedOut);
                            self.view = AccountView { sign_out_error: Some(error.code), ..AccountView::unavailable() };
                        }
                    }
                } else {
                    self.view = if self.identity_expired {
                        AccountView { sign_in_state: SignInState::IdentityExpired, ..AccountView::signed_out() }
                    } else {
                        AccountView::signed_out()
                    };
                }
                changed = true;
            }
            Ok(IdentityStatus::PendingVerification { account_id }) => {
                self.active_account = Some(account_id.clone());
                self.view = recovering_view(Some(account_id), true);
                self.next_check = now + Duration::from_secs(1);
                changed = true;
            }
            Ok(IdentityStatus::Recovering) => {
                self.check_failures = self.check_failures.saturating_add(1);
                if !self.settle_unconfirmed_signed_in(now) {
                    self.view = recovering_view(self.active_account.clone(), false);
                    if self.check_exhausted(now) {
                        self.fail_restore(None);
                    } else {
                        self.next_check = now + Duration::from_secs(1);
                    }
                }
                changed = true;
            }
            Err(IdentityError::Throttled(delay)) => {
                self.next_check = now + delay.min(IDENTITY_POLL_INTERVAL);
                if self.check_timed_out(now) {
                    if self.view.signed_in || self.signed_in_recovery {
                        self.signed_in_recovery = true;
                        if self.view.signed_in {
                            self.view = recovering_view(self.active_account.clone(), false);
                            changed = true;
                        }
                    } else {
                        self.fail_restore(None);
                        changed = true;
                    }
                }
            }
            Err(error) => {
                match identity_refusal(error) {
                    Some(code) => {
                        self.active_account = None;
                        self.signed_out_failed(code);
                    }
                    None => {
                        self.check_failures = self.check_failures.saturating_add(1);
                        if !self.settle_unconfirmed_signed_in(now) {
                            if matches!(error, IdentityError::Storage | IdentityError::NotConfigured) || self.check_exhausted(now) {
                                self.fail_restore(None);
                            } else {
                                self.view = recovering_view(self.active_account.clone(), false);
                                self.next_check = now + Duration::from_secs(1);
                            }
                        }
                    }
                }
                changed = true;
            }
        }
        changed.then(|| self.view.clone())
    }

    fn login_pending(&self) -> bool {
        self.view.sign_in_state.pending()
    }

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

    fn launch_sign_in_page(&self, challenge: &LoginChallenge) -> Result<(), Refusal> {
        let config = self.runtime.config.as_ref().ok_or_else(|| account_unavailable("no configured sign-in verification origin"))?;
        if Instant::now() >= challenge.deadline || challenge.prompt.expires_at.0 <= unix_seconds() {
            return Err(Refusal::new(RefusalCode::AuthRequired, "the sign-in code expired"));
        }
        let url = challenge.prompt.verification_uri_complete.as_deref().unwrap_or(&challenge.prompt.verification_uri);
        if !trusted_browser_url(url, &config.verification_origin) {
            return Err(Refusal::new(RefusalCode::AuthUnavailable, "the sign-in page is not the configured verification origin"));
        }
        self.browser.open(url, &config.verification_origin)
    }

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

    fn start_switch_account(&mut self, at: Option<Instant>) -> Result<(), Refusal> {
        let account = self.view.account_label.clone().filter(|label| !label.is_empty());
        self.revoke(LifecycleEvent::AccountSwitched, None)?;
        self.switch_pending = Some(SwitchPending { account, at });
        Ok(())
    }

    fn start_switch_sign_in(&mut self) {
        let Some(pending) = self.switch_pending.take() else { return };
        match self.start_sign_in(false) {
            Ok(()) => {
                if let Some(at) = pending.at {
                    self.open_when_ready = Some((self.login_attempt, at));
                }
                if let Some(account) = pending.account {
                    self.switch_from = Some((self.login_attempt, account));
                }
            }
            Err(_) => solidcraft_engine::note!("account: the sign-in after an account switch did not start"),
        }
    }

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
        if self.login_pending() {
            return Err(account_unavailable("a sign-in is already in progress").into());
        }
        if self.view.signed_in {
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
        cleanup.completed = false;
        self.cancel_check();
        self.login_attempt = self.login_attempt.wrapping_add(1);
        let attempt = self.login_attempt;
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
        };
        match (self.runner)(task) {
            Ok(worker) => {
                self.login_workers.push(worker);
                Ok(())
            }
            Err(error) => {
                self.invalidate_login(None);
                self.view = if let Some(account) = switch_account {
                    self.switch_retry = Some(account);
                    AccountView { sign_in_state: SignInState::Failed, sign_in_error: Some(error.code), ..AccountView::signed_out() }
                } else {
                    AccountView { sign_in_state: SignInState::Failed, sign_in_error: Some(error.code), ..AccountView::signed_out() }
                };
                Err(error.into())
            }
        }
    }

    fn poll_login(&mut self) -> Option<AccountView> {
        self.reap_login_workers();
        let status_slot = Arc::clone(&self.login_status);
        let mut status = status_slot.try_lock().ok()?;
        if status.attempt != self.login_attempt {
            return None;
        }
        let terminal = match status.phase {
            LoginPhase::Idle => return None,
            LoginPhase::Starting => {
                self.view.sign_in_state = SignInState::Starting;
                self.view.sign_in_prompt = None;
                self.view.sign_in_error = None;
                self.view.switch_account_pending = self.switch_from.as_ref().is_some_and(|(attempt, _)| *attempt == status.attempt);
                false
            }
            LoginPhase::Waiting => {
                self.view.sign_in_state = SignInState::Waiting;
                self.view.sign_in_prompt = status.challenge.as_ref().map(|challenge| challenge.prompt.clone());
                self.view.sign_in_challenge_received = status.challenge_received;
                self.view.sign_in_error = None;
                self.view.switch_account_pending = self.switch_from.as_ref().is_some_and(|(attempt, _)| *attempt == status.attempt);
                false
            }
            LoginPhase::Done => {
                let account = status.account.clone()?;
                self.logout = StartupLogout::Clear;
                let same_account =
                    self.switch_from.take().is_some_and(|(attempt, revoked)| attempt == status.attempt && account == revoked);
                self.open_when_ready = None;
                self.switch_retry = None;
                self.active_account = Some(account.clone());
                self.identity_expired = false;
                self.view = signed_in_view(account, None);
                self.view.same_account_returned = same_account;
                self.cancel_check();
                self.next_check = Instant::now();
                true
            }
            LoginPhase::Expired => {
                self.open_when_ready = None;
                self.switch_retry = self.switch_from.take().filter(|(attempt, _)| *attempt == status.attempt).map(|(_, account)| account);
                self.view = AccountView {
                    sign_in_state: SignInState::Expired,
                    sign_in_challenge_received: status.challenge_received,
                    ..AccountView::signed_out()
                };
                true
            }
            LoginPhase::Failed(code) => {
                self.open_when_ready = None;
                self.switch_retry = self.switch_from.take().filter(|(attempt, _)| *attempt == status.attempt).map(|(_, account)| account);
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
                true
            }
        };
        if terminal {
            status.phase = LoginPhase::Idle;
            status.challenge = None;
            status.account = None;
        }
        drop(status);
        if self.view.sign_in_state == SignInState::Starting || self.view.sign_in_state == SignInState::Waiting {
            return None;
        }
        if self.view.signed_in {
            self.start_identity_check();
        } else if self.view.sign_in_state == SignInState::Failed
            || self.view.sign_in_state == SignInState::Expired
        {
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
                return None;
            };
            (status.pending.is_some(), status.error.as_ref().map(|refusal| refusal.code), completed)
        };
        if error.is_some() {
            self.switch_pending = None;
            self.switch_retry = None;
        }
        if completed && self.secure_store {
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

    fn revoke(&mut self, event: LifecycleEvent, expected_binding: Option<(String, String)>) -> Result<(), Refusal> {
        if !self.secure_store || (self.runtime.config.is_some() && self.runtime.identity.is_none()) {
            return Err(account_unavailable("no secure credential store is available"));
        }
        if self.logout == StartupLogout::Unreadable {
            return Err(account_unavailable("the account storage state cannot be read"));
        }
        let gate_holder = Arc::clone(&self.persist_gate);
        let gate = match gate_holder.try_lock() {
            Ok(gate) => gate,
            Err(_) => return Err(account_unavailable("the sign-in is completing; sign out again after it finishes")),
        };
        let cleanup = Arc::clone(&self.cleanup);
        let mut status = match cleanup.try_lock() {
            Ok(status) => status,
            Err(TryLockError::WouldBlock) => return Err(account_unavailable("the account cleanup state is busy")),
            Err(TryLockError::Poisoned(_)) => {
                self.identity_expired = false;
                self.cancel_check();
                self.runtime.credentials.revoke_in_process();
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
        self.identity_expired = false;
        self.cancel_check();
        self.runtime.credentials.revoke_in_process();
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
        let worker = std::thread::Builder::new().name("intcad-account-cleanup".into()).spawn(move || {
            let result = match &identity {
                Some(identity) => identity
                    .mark_logout_pending_with_credentials(&credentials, expected_binding.as_ref())
                    .and_then(|(identity_fence, product_fence)| identity.sign_out_fenced_with_credentials(identity_fence, &credentials, product_fence))
                    .is_ok(),
                None => credentials.sign_out_keeping_revocation().is_ok(),
            };
            if let Ok(mut status) = cleanup.lock()
                && status.pending == Some(generation)
            {
                status.pending = None;
                if result {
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

    fn refuse_sign_in(&mut self) {
        if self.view.signed_in {
            return;
        }
        self.lifecycle.get_or_insert(LifecycleEvent::SignInRefused);
    }

    /// Wait for the current identity check only up to the application shutdown deadline. A
    /// retired check is never joined on exit; cancellation already fenced its late publication,
    /// while an in-flight refresh is allowed its bounded time to persist a replacement.
    fn shutdown_check_workers(&mut self, current: Option<std::thread::ThreadId>, deadline: Instant) {
        let workers = std::mem::take(&mut self.workers);
        let mut cleanup = Vec::new();
        let mut timed_out = false;
        for worker in workers {
            let id = worker.thread().id();
            if self.check_worker_ids.remove(&id) {
                if Some(id) != current || timed_out {
                    continue;
                }
                while !worker.is_finished() {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        solidcraft_engine::note!("account: current sign-in check exceeded the shutdown deadline");
                        timed_out = true;
                        break;
                    }
                    std::thread::sleep(remaining.min(Duration::from_millis(10)));
                }
                if !timed_out {
                    let _ = worker.join();
                }
            } else {
                cleanup.push(worker);
            }
        }
        self.workers = cleanup;
    }

    fn join_workers(&mut self, deadline: Instant) {
        let gate_holder = Arc::clone(&self.persist_gate);
        let gate = gate_holder.lock();
        let status = Arc::clone(&self.login_status);
        self.invalidate_login(status.lock().ok().as_deref_mut());
        drop(gate);
        let mut timed_out = false;
        for worker in std::mem::take(&mut self.login_workers) {
            if timed_out {
                continue;
            }
            while !worker.is_finished() {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    solidcraft_engine::note!("account: sign-in worker exceeded the shutdown deadline");
                    timed_out = true;
                    break;
                }
                std::thread::sleep(remaining.min(Duration::from_millis(10)));
            }
            if !timed_out {
                let _ = worker.join();
            }
        }
        // Sign-out cleanup is a durable write barrier; exit waits for it to finish rather than
        // detaching a worker that could still touch stored credentials.
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

impl AccountPort for DesktopAccountPort {
    fn view(&self) -> AccountView {
        self.decorated(self.view.clone())
    }

    fn refresh_status(&mut self) -> Result<AccountView, Refusal> {
        self.cleanup_confirmed()?;
        self.start_identity_check();
        Ok(self.view())
    }

    fn sign_in(&mut self) -> Result<(), Refusal> {
        self.begin_sign_in(false)
    }

    fn sign_in_with_browser(&mut self, pressed_at: Instant) -> Result<(), Refusal> {
        self.begin_sign_in(false)?;
        self.open_when_ready = Some((self.login_attempt, pressed_at));
        Ok(())
    }

    fn retry_sign_in(&mut self, pressed_at: Option<Instant>) -> Result<(), Refusal> {
        self.begin_sign_in(true)?;
        if let Some(pressed_at) = pressed_at {
            self.open_when_ready = Some((self.login_attempt, pressed_at));
        }
        Ok(())
    }

    fn open_sign_in_browser(&mut self) -> Result<(), Refusal> {
        self.open_when_ready = None;
        let status = self.login_status.try_lock().map_err(|_| account_unavailable("the sign-in state is unavailable"))?;
        self.launch_sign_in_page(status.waiting_challenge(self.login_attempt)?)?;
        self.view.sign_in_browser_opened = true;
        Ok(())
    }

    fn cancel_sign_in(&mut self) -> Result<(), Refusal> {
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
            Err(_) => return Err(account_unavailable("the sign-in is completing; it can no longer be canceled")),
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
        if let Some(view) = self.poll_cleanup() {
            return Some(self.decorated(view));
        }
        if let Some(view) = self.poll_check() {
            return Some(self.decorated(view));
        }
        if let Some(view) = self.expire_signed_in_check(Instant::now()) {
            return Some(self.decorated(view));
        }
        if !self.check_in_flight
            && (self.view.signed_in || self.signed_in_recovery || self.view.sign_in_state == SignInState::Recovering)
            && Instant::now() >= self.next_check
            && self.runtime.identity.is_some()
        {
            self.start_identity_check();
        }
        None
    }

    fn finish_actions(&mut self) -> Option<AccountView> {
        self.open_due_sign_in_page().then(|| self.view())
    }

    fn sign_out(&mut self) -> Result<(), Refusal> {
        self.revoke(LifecycleEvent::SignedOut, None)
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
        self.check_in_flight
    }

    fn shutdown(&mut self) {
        let deadline = Instant::now() + SHUTDOWN_TIMEOUT;
        let current_check = self.check_worker_id.take();
        self.cancel_check();
        self.shutdown_check_workers(current_check, deadline);
        self.join_workers(deadline);
    }
}

fn current_unavailable_view(runtime: &AccountRuntime, logout: StartupLogout, secure_store: bool) -> AccountView {
    let store_unreadable = !secure_store || logout == StartupLogout::Unreadable;
    if runtime.identity_setup_error == Some(IdentityError::Storage) || (runtime.identity.is_some() && store_unreadable) {
        return AccountView { sign_in_state: SignInState::StorageUnavailable, ..AccountView::unavailable() };
    }
    if runtime.identity_setup_error.is_some() || store_unreadable {
        return AccountView::unavailable();
    }
    if logout == StartupLogout::ReadableTombstone {
        return AccountView { sign_out_recovery: true, ..AccountView::unavailable() };
    }
    if runtime.identity.is_some() {
        AccountView::signed_out()
    } else {
        AccountView::unavailable()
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
        return AccountView { sign_out_recovery: true, ..AccountView::unavailable() };
    }
    if let Some(IdentityStatus::Active { account_id, email, .. }) = &startup.status
        && !startup.pending_restore
    {
        return signed_in_view(account_id.clone(), email.clone());
    }
    if startup.pending_restore {
        return recovering_view(startup.account_label(), false);
    }
    if startup.identity_initialized {
        AccountView::signed_out()
    } else {
        AccountView::unavailable()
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
        account_label: Some(account),
        account_email: email,
        ..AccountView::signed_out()
    }
}

fn account_unavailable(message: &'static str) -> Refusal {
    Refusal::new(RefusalCode::AuthUnavailable, message)
}

pub fn poll_repaint_after(view: &AccountView) -> Option<Duration> {
    if view.sign_in_state.pending() || view.sign_in_state.recovering() || view.sign_out_pending {
        Some(Duration::from_secs(1))
    } else {
        view.signed_in.then_some(IDENTITY_POLL_INTERVAL)
    }
}

pub fn take_signed_in_event(app: &mut SolveApp) -> bool {
    app.account.take_signed_in_event()
}

pub fn install(app: &mut SolveApp, runtime: AccountRuntime, startup: AccountStartup) {
    if startup.logout == StartupLogout::ReadableTombstone {
        solidcraft_engine::note!("account: a readable sign-out marker is present; recovery is offered and no prior identity is restored");
    } else if startup.logout == StartupLogout::Unreadable {
        solidcraft_engine::note!("account: the sign-out state could not be read; account restore and actions stay closed");
    } else if startup.pending_restore {
        solidcraft_engine::note!("account: saved identity is verified in the background");
    } else {
        solidcraft_engine::note!("account: no account session restored; CAD stays anonymous and offline");
    }
    app.install_budget(runtime.budget().clone());
    app.account = State::with_port(Box::new(DesktopAccountPort::new(runtime, &startup)));
}

pub fn poll(app: &mut SolveApp) -> bool {
    app.account.process_actions();
    app.drain_account_lifecycle();
    false
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::collections::{BTreeMap, VecDeque};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use intcad_entitlement::{CredentialError, CredentialStore};
    use serde_json::json;
    use solidcraft_account_native::{
        IdentityTransport, ProductSession, ProviderSession, RefreshResponse, RefreshTransportError, Secret, Transport,
        TransportFailure, WireRequest, WireResponse,
    };
    use solidcraft_ui_egui::scenario::Harness;

    use super::*;

    const ACCOUNT: &str = "acct_shared_account_0001";
    const OTHER_ACCOUNT: &str = "acct_other_account_0002";
    const EMAIL: &str = "person@example.com";
    const ACTIVE_BODY: &str = r#"{"account":{"id":"acct_shared_account_0001","email_verified":true,"status":"active"},"client":{"version":"1.0.4","supported":true,"min_supported_version":"0.1.3"},"protocol":{"version":"intcad-auth/1.0","supported":true,"min_supported_version":"intcad-auth/1.0"},"eligible":true,"reasons":[]}"#;
    const EMAIL_BODY: &str = r#"{"error":{"code":"EMAIL_UNVERIFIED","message":"Email verification is required.","retryable":false,"request_id":null}}"#;
    const VERSION_BODY: &str = r#"{"account":{"id":"acct_shared_account_0001","email_verified":true,"status":"active"},"client":{"version":"0.1.2","supported":false,"min_supported_version":"0.1.3"},"protocol":{"version":"intcad-auth/1.0","supported":true,"min_supported_version":"intcad-auth/1.0"},"eligible":false,"reasons":["VERSION_UNSUPPORTED"]}"#;
    const AUTH_REQUIRED_BODY: &str = r#"{"error":{"code":"AUTH_REQUIRED","message":"Authentication or credential is not valid.","retryable":false,"request_id":null}}"#;

    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!("intcad-account-identity-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            std::fs::create_dir_all(&root).unwrap();
            Self(root)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct BlockedGet {
        key: String,
        entered: mpsc::Sender<()>,
        release: mpsc::Receiver<()>,
    }

    #[derive(Clone, Default)]
    struct MemStore {
        entries: Arc<Mutex<BTreeMap<String, String>>>,
        fail_set_key: Arc<Mutex<Option<String>>>,
        fail_get_key: Arc<Mutex<Option<String>>>,
        fail_value: Arc<Mutex<Option<(String, String)>>>,
        fail_delete: Arc<std::sync::atomic::AtomicBool>,
        blocked_get: Arc<Mutex<Option<BlockedGet>>>,
    }

    impl MemStore {
        fn fail_set(&self, key: Option<&str>) {
            *self.fail_set_key.lock().unwrap() = key.map(str::to_owned);
        }
        fn fail_get(&self, key: Option<&str>) {
            *self.fail_get_key.lock().unwrap() = key.map(str::to_owned);
        }
        fn fail_next_value(&self, key: &str, value: &str) {
            *self.fail_value.lock().unwrap() = Some((key.to_owned(), value.to_owned()));
        }
        fn fail_delete(&self, fail: bool) {
            self.fail_delete.store(fail, Ordering::SeqCst);
        }
        fn values(&self) -> Vec<String> {
            self.entries.lock().unwrap().values().cloned().collect()
        }
        fn block_get(&self, key: &str) -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
            let (entered_tx, entered_rx) = mpsc::channel();
            let (release_tx, release_rx) = mpsc::channel();
            *self.blocked_get.lock().unwrap() = Some(BlockedGet { key: key.to_owned(), entered: entered_tx, release: release_rx });
            (entered_rx, release_tx)
        }
        fn clear_blocked_get(&self) {
            self.blocked_get.lock().unwrap().take();
        }
    }

    impl CredentialStore for MemStore {
        fn get(&self, key: &str) -> Result<Option<String>, CredentialError> {
            if self.fail_get_key.lock().unwrap().as_deref() == Some(key) {
                return Err(CredentialError { code: CredentialErrorCode::Unavailable, message: "inert test store read failure".into() });
            }
            let blocked = {
                let mut slot = self.blocked_get.lock().unwrap();
                if slot.as_ref().is_some_and(|blocked| blocked.key == key) { slot.take() } else { None }
            };
            if let Some(blocked) = blocked {
                let _ = blocked.entered.send(());
                let _ = blocked.release.recv_timeout(Duration::from_secs(5));
            }
            Ok(self.entries.lock().unwrap().get(key).cloned())
        }
        fn set(&mut self, key: &str, secret: &str) -> Result<(), CredentialError> {
            let mut fail_value = self.fail_value.lock().unwrap();
            if fail_value.as_ref().is_some_and(|(k, value)| k == key && value == secret) {
                *fail_value = None;
                return Err(CredentialError { code: CredentialErrorCode::Unavailable, message: "inert test store failure".into() });
            }
            drop(fail_value);
            if self.fail_set_key.lock().unwrap().as_deref() == Some(key) {
                return Err(CredentialError { code: CredentialErrorCode::Unavailable, message: "inert test store failure".into() });
            }
            self.entries.lock().unwrap().insert(key.to_owned(), secret.to_owned());
            Ok(())
        }
        fn delete(&mut self, key: &str) -> Result<(), CredentialError> {
            if self.fail_delete.load(Ordering::SeqCst) {
                return Err(CredentialError { code: CredentialErrorCode::Unavailable, message: "inert test store failure".into() });
            }
            self.entries.lock().unwrap().remove(key);
            Ok(())
        }
        fn persistent(&self) -> bool {
            true
        }
    }

    #[derive(Clone, Copy)]
    enum ProductReply {
        Active,
        AuthRequired,
        EmailUnverified,
        VersionUnsupported,
        Unavailable,
    }

    #[derive(Clone)]
    struct ScriptedProduct {
        default: ProductReply,
        replies: Arc<Mutex<VecDeque<ProductReply>>>,
        requests: Arc<Mutex<Vec<WireRequest>>>,
        gate: Arc<Mutex<Option<(usize, mpsc::Receiver<()>, mpsc::Sender<()>)>>>,
    }

    impl ScriptedProduct {
        fn new(reply: ProductReply) -> Self {
            Self { default: reply, replies: Arc::default(), requests: Arc::default(), gate: Arc::default() }
        }
        fn scripted(replies: Vec<ProductReply>) -> Self {
            let default = replies.last().copied().unwrap_or(ProductReply::Active);
            Self { default, replies: Arc::new(Mutex::new(replies.into())), requests: Arc::default(), gate: Arc::default() }
        }
        fn gate_on_request(&self, index: usize) -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
            let (entered_tx, entered_rx) = mpsc::channel();
            let (release_tx, release_rx) = mpsc::channel();
            *self.gate.lock().unwrap() = Some((index, release_rx, entered_tx));
            (entered_rx, release_tx)
        }
        fn requests(&self) -> Vec<WireRequest> {
            self.requests.lock().unwrap().clone()
        }
    }

    impl Transport for ScriptedProduct {
        fn send(&self, request: &WireRequest) -> Result<WireResponse, TransportFailure> {
            self.requests.lock().unwrap().push(request.clone());
            let call = self.requests.lock().unwrap().len().saturating_sub(1);
            let gate = {
                let mut slot = self.gate.lock().unwrap();
                if slot.as_ref().is_some_and(|(index, _, _)| *index == call) { slot.take() } else { None }
            };
            if let Some((_, release, entered)) = gate {
                let _ = entered.send(());
                let _ = release.recv_timeout(Duration::from_secs(30));
            }
            let reply = self.replies.lock().unwrap().pop_front().unwrap_or(self.default);
            let (status, body) = match reply {
                ProductReply::Active => (200, ACTIVE_BODY),
                ProductReply::AuthRequired => (401, AUTH_REQUIRED_BODY),
                ProductReply::EmailUnverified => (403, EMAIL_BODY),
                ProductReply::VersionUnsupported => (200, VERSION_BODY),
                ProductReply::Unavailable => (503, ""),
            };
            Ok(WireResponse::new(status, body.as_bytes().to_vec()))
        }
    }

    struct NoRefresh;

    impl IdentityTransport for NoRefresh {
        fn refresh(&self, _client: &str, _token: &Secret) -> Result<RefreshResponse, RefreshTransportError> {
            Err(RefreshTransportError::Protocol)
        }
    }

    #[derive(Clone)]
    struct ScriptedRefresh {
        replies: Arc<Mutex<VecDeque<Result<(String, String), RefreshTransportError>>>>,
        calls: Arc<AtomicUsize>,
    }

    impl ScriptedRefresh {
        fn rotating() -> Self {
            Self {
                replies: Arc::new(Mutex::new(VecDeque::from([Ok(("rotated_access_token".to_owned(), "rotated_refresh_token".to_owned()))]))),
                calls: Arc::default(),
            }
        }
        fn transient() -> Self {
            Self {
                replies: Arc::new(Mutex::new(VecDeque::from([Err(RefreshTransportError::Transient { retry_after: None })]))),
                calls: Arc::default(),
            }
        }
    }

    impl IdentityTransport for ScriptedRefresh {
        fn refresh(&self, _client: &str, _token: &Secret) -> Result<RefreshResponse, RefreshTransportError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let next = self.replies.lock().unwrap().pop_front().unwrap_or(Err(RefreshTransportError::Protocol));
            next.map(|(access, refresh)| RefreshResponse {
                access_token: Secret::new(access),
                refresh_token: Secret::new(refresh),
                provider_account_id: "provider_account".to_owned(),
                expires_in: Some(Duration::from_secs(600)),
                email: None,
            })
        }
    }

    #[derive(Clone, Default)]
    struct TerminalRefresh {
        calls: Arc<AtomicUsize>,
    }

    impl IdentityTransport for TerminalRefresh {
        fn refresh(&self, _client: &str, _token: &Secret) -> Result<RefreshResponse, RefreshTransportError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Err(RefreshTransportError::Terminal)
        }
    }

    #[derive(Clone)]
    struct GatedRefresh {
        entered: mpsc::Sender<()>,
        release: Arc<Mutex<mpsc::Receiver<()>>>,
        calls: Arc<AtomicUsize>,
    }

    impl GatedRefresh {
        fn new() -> (Self, mpsc::Receiver<()>, mpsc::Sender<()>) {
            let (entered_tx, entered_rx) = mpsc::channel();
            let (release_tx, release_rx) = mpsc::channel();
            (
                Self { entered: entered_tx, release: Arc::new(Mutex::new(release_rx)), calls: Arc::default() },
                entered_rx,
                release_tx,
            )
        }
    }

    impl IdentityTransport for GatedRefresh {
        fn refresh(&self, _client: &str, _token: &Secret) -> Result<RefreshResponse, RefreshTransportError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let _ = self.entered.send(());
            let _ = self.release.lock().unwrap().recv_timeout(Duration::from_secs(5));
            Ok(RefreshResponse {
                access_token: Secret::new("late_access_token"),
                refresh_token: Secret::new("late_refresh_token"),
                provider_account_id: "provider_account".to_owned(),
                expires_in: Some(Duration::from_secs(600)),
                email: None,
            })
        }
    }

    #[derive(Default)]
    struct FakeDevice {
        calls: AtomicUsize,
    }

    impl DeviceCodeTransport for FakeDevice {
        fn post(&self, _url: &str, _content_type: &str, _body: &[u8]) -> Result<(u16, Vec<u8>), CredentialError> {
            let call = self.calls.fetch_add(1, Ordering::SeqCst);
            let body = if call == 0 {
                json!({
                    "device_code": "device_code_SECRET_000000000000000000000000",
                    "user_code": "BCDF-GHJK",
                    "verification_uri": "https://auth.example/device",
                    "verification_uri_complete": "https://auth.example/device?user_code=BCDF-GHJK",
                    "expires_in": 300,
                    "interval": 1
                })
            } else {
                json!({
                    "user": {"id": "user_01E4ZCR3C56J083X43JQXF3JK5", "email": EMAIL, "email_verified": true},
                    "access_token": "access_token_SECRET_000000000000000000000000",
                    "refresh_token": "refresh_token_test",
                    "expires_in": 600
                })
            };
            Ok((200, body.to_string().into_bytes()))
        }
    }

    #[derive(Clone, Copy)]
    enum ExchangeReply {
        Accept,
        EmailUnverified,
    }

    #[derive(Clone, Copy)]
    struct FakeExchange(ExchangeReply);

    impl ProductSessionExchange for FakeExchange {
        fn exchange(&self, _provider: &ProviderSession) -> Result<ProductSession, ProductExchangeError> {
            match self.0 {
                ExchangeReply::Accept => Ok(ProductSession::from_trusted_exchange(ACCOUNT, Secret::new("product_session_test_0000000000"), None)),
                ExchangeReply::EmailUnverified => Err(ProductExchangeError::EmailUnverified),
            }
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
            self.opened.lock().unwrap().push(url.to_owned());
            Ok(())
        }
    }

    fn config() -> DesktopAccountConfig {
        DesktopAccountConfig::new("client_test", "https://product.example", "https://auth.example").unwrap()
    }

    #[derive(Clone, Default)]
    struct TestIdentityClock {
        monotonic: Arc<Mutex<Duration>>,
    }

    impl TestIdentityClock {
        fn advance(&self, by: Duration) {
            let mut now = self.monotonic.lock().unwrap();
            *now = now.saturating_add(by);
        }
    }

    impl solidcraft_account_native::IdentityClock for TestIdentityClock {
        fn now_unix_seconds(&self) -> u64 {
            unix_seconds()
        }

        fn monotonic_now(&self) -> Duration {
            *self.monotonic.lock().unwrap()
        }
    }

    fn lifecycle_with_refresh_and_clock(
        config: &DesktopAccountConfig,
        store: &MemStore,
        root: &std::path::Path,
        product: ScriptedProduct,
        refresh: Box<dyn IdentityTransport>,
        clock: Box<dyn solidcraft_account_native::IdentityClock>,
    ) -> IdentityLifecycle {
        let domain = IdentityDomain::new("desktop", config.client.client_id(), config.product.base_url()).unwrap();
        let mut identity = IdentityLifecycle::new_with_transport(
            domain,
            Box::new(store.clone()),
            config.product.clone(),
            refresh,
            Box::new(StatusSessionVerifier::new(product, config.product.clone())),
            clock,
            root.to_owned(),
        )
        .unwrap();
        identity.set_refresh_preserves_binding(true);
        identity
    }

    fn lifecycle_with_refresh(
        config: &DesktopAccountConfig, store: &MemStore, root: &std::path::Path, product: ScriptedProduct, refresh: Box<dyn IdentityTransport>,
    ) -> IdentityLifecycle {
        lifecycle_with_refresh_and_clock(config, store, root, product, refresh, Box::new(SystemIdentityClock::new()))
    }

    fn lifecycle(config: &DesktopAccountConfig, store: &MemStore, root: &std::path::Path, product: ScriptedProduct) -> IdentityLifecycle {
        lifecycle_with_refresh(config, store, root, product, Box::new(NoRefresh))
    }

    fn runtime_with_refresh(
        store: &MemStore, scratch: &Scratch, product: ScriptedProduct, refresh: Box<dyn IdentityTransport>,
    ) -> AccountRuntime {
        runtime_with_clock(store, scratch, product, refresh, Box::new(SystemIdentityClock::new()))
    }

    fn runtime_with_clock(
        store: &MemStore,
        scratch: &Scratch,
        product: ScriptedProduct,
        refresh: Box<dyn IdentityTransport>,
        clock: Box<dyn solidcraft_account_native::IdentityClock>,
    ) -> AccountRuntime {
        let config = config();
        let identity = lifecycle_with_refresh_and_clock(&config, store, &scratch.0, product, refresh, clock);
        AccountRuntime {
            credentials: CredentialSession::new(Box::new(store.clone())),
            identity: Some(identity),
            identity_setup_error: None,
            secure_store: true,
            config: Some(config),
            budget: desktop_budget(),
            _keyring_lock: None,
        }
    }

    fn make_runtime(store: &MemStore, scratch: &Scratch, product: ScriptedProduct) -> AccountRuntime {
        runtime_with_refresh(store, scratch, product, Box::new(NoRefresh))
    }

    fn identity_refresh_key() -> String {
        let domain = IdentityDomain::new("desktop", "client_test", "https://product.example").unwrap();
        format!("identity/{}/session/1/refresh", domain.storage_key())
    }

    fn identity_commit_key() -> String {
        let domain = IdentityDomain::new("desktop", "client_test", "https://product.example").unwrap();
        format!("identity/{}/session/commit", domain.storage_key())
    }

    fn seed_identity(store: &MemStore, scratch: &Scratch, email: Option<&str>) {
        let config = config();
        let identity = lifecycle(&config, store, &scratch.0, ScriptedProduct::new(ProductReply::Active));
        let now = unix_seconds();
        identity
            .adopt_verified_login(
                "provider_account",
                ACCOUNT,
                Secret::new("access_token_SECRET_000000000000000000000000"),
                Secret::new("refresh_token_test"),
                now,
                now + 600,
                "binding_0001",
                email,
            )
            .unwrap();
    }

    fn seed_product_session(store: &MemStore) {
        let credentials = CredentialSession::new(Box::new(store.clone()));
        credentials
            .complete_provider_login("provider_account", "access_token_SECRET_000000000000000000000000")
            .unwrap();
        credentials.activate_product_session(&FakeExchange(ExchangeReply::Accept)).unwrap();
        assert!(credentials.product_session_active());
    }

    /// Complete a production-shaped login on another process' sessions. The identity record and
    /// the credential commit share the binding minted by `stage_verified_login`.
    fn login_in_another_process(
        store: &MemStore, scratch: &Scratch, account: &str, product_session: &str, refresh_token: &str, email: Option<&str>,
    ) -> (String, u64) {
        let config = config();
        let credentials = CredentialSession::new(Box::new(store.clone()));
        let mut flow = DeviceCodeFlow::new(config.client.clone(), FakeDevice::default(), credentials.clone(), DeviceCodeMode::Explicit);
        flow.start().unwrap();
        assert!(matches!(flow.poll().unwrap(), DeviceCodePoll::Authorized));
        let provider = flow.authorized_provider().unwrap();
        let product = ProductSession::from_trusted_exchange(account, Secret::new(product_session), None);
        let staged = credentials.stage_verified_login(&provider, &product, 1, &|| true).unwrap();
        let binding = staged.session_binding().to_owned();
        let identity = lifecycle(&config, store, &scratch.0, ScriptedProduct::new(ProductReply::Active));
        let now = unix_seconds();
        identity
            .adopt_verified_login_if_current(
                "provider_account",
                staged.account_id(),
                provider.access_token().clone(),
                Secret::new(refresh_token),
                now,
                now + 600,
                &binding,
                email,
                || credentials.staged_login_is_current(&staged),
            )
            .unwrap();
        credentials.commit_staged_login(&staged, &|| true).unwrap();
        let status = identity.status();
        let IdentityStatus::Active { login_generation, .. } = status else { panic!("expected active login, got {status:?}") };
        (binding, login_generation)
    }

    fn old_signed_in_port(store: &MemStore, scratch: &Scratch, product: ScriptedProduct, refresh: Box<dyn IdentityTransport>) -> DesktopAccountPort {
        let runtime = runtime_with_refresh(store, scratch, product, refresh);
        signed_in_port(runtime)
    }

    fn clocked_signed_in_port(
        store: &MemStore,
        scratch: &Scratch,
        product: ScriptedProduct,
        refresh: Box<dyn IdentityTransport>,
        clock: &TestIdentityClock,
    ) -> DesktopAccountPort {
        let runtime = runtime_with_clock(store, scratch, product, refresh, Box::new(clock.clone()));
        signed_in_port(runtime)
    }

    fn signed_in_port(runtime: AccountRuntime) -> DesktopAccountPort {
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_until(&mut port, "old window signed in", |port| {
            port.view().signed_in && port.view().account_label.as_deref() == Some(ACCOUNT) && port.view().account_email.as_deref() == Some(EMAIL)
        });
        assert!(!port.check_in_flight, "the restore check finished before the next check starts");
        port
    }

    /// Start one check and wait only for its worker to publish into the channel, without polling
    /// the window. Another process can then change the shared credential state before the window
    /// consumes that already computed result.
    fn start_check_and_wait_for_worker(port: &mut DesktopAccountPort) {
        assert!(!port.check_in_flight);
        let before = port.workers.len();
        port.refresh_status().unwrap();
        assert!(port.check_in_flight, "refresh_status starts one identity check");
        assert_eq!(port.workers.len(), before + 1);
        let deadline = Instant::now() + Duration::from_secs(15);
        while !port.workers[before].is_finished() {
            assert!(Instant::now() < deadline, "identity check worker did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn assert_current_login(store: &MemStore, account: &str, binding: &str, generation: u64, email: Option<&str>, product_session: &str) {
        let credentials = CredentialSession::new(Box::new(store.clone()));
        assert_eq!(credentials.bound_identity(), Some((account.to_owned(), binding.to_owned())));
        assert_eq!(store.entries.lock().unwrap().get("auth/product_session").map(String::as_str), Some(product_session));
        let entries = store.entries.lock().unwrap();
        let metas: Vec<serde_json::Value> = entries
            .iter()
            .filter(|(key, _)| key.ends_with("/meta"))
            .filter_map(|(_, value)| serde_json::from_str(value).ok())
            .collect();
        let current = metas.iter().find(|meta| {
            meta["login_generation"].as_u64() == Some(generation)
                && meta["verified_account_id"].as_str() == Some(account)
                && meta["session_binding"].as_str() == Some(binding)
        });
        let Some(current) = current else { panic!("new login meta is missing: {metas:?}") };
        assert_eq!(current["token_generation"].as_u64(), Some(1), "new login starts a fresh token generation");
        assert_eq!(current["email"].as_str(), email);
        assert_eq!(current["pending"].as_bool(), Some(false), "new login is committed and active");
    }

    fn use_local_cad(port: DesktopAccountPort) {
        let mut h = Harness::new();
        h.app.install_budget(desktop_budget());
        h.app.account = State::with_port(Box::new(port));
        local_box_succeeds(&mut h.app);
    }

    /// Drive one periodic identity check on a port through the real worker and consume its
    /// result on the window thread. The controllable clock moves one poll interval first, just
    /// as the production periodic check does; no real sleep is needed for the interval.
    fn run_identity_check(port: &mut DesktopAccountPort, clock: &TestIdentityClock) {
        clock.advance(IDENTITY_POLL_INTERVAL);
        assert!(!port.check_in_flight, "previous check finished before the next one starts");
        port.refresh_status().unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        while port.check_in_flight {
            assert!(Instant::now() < deadline, "identity check did not finish; view={:?}", port.view());
            let _ = port.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn runner(exchange: ExchangeReply) -> (LoginRunner, Arc<AtomicUsize>) {
        let attempts = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&attempts);
        let runner: LoginRunner = Arc::new(move |task| {
            counter.fetch_add(1, Ordering::SeqCst);
            std::thread::Builder::new()
                .name("intcad-account-login-test".into())
                .spawn(move || run_login(task, FakeDevice::default(), &FakeExchange(exchange), &|_, _, _| true))
                .map_err(|_| account_unavailable("the test sign-in worker could not start"))
        });
        (runner, attempts)
    }

    fn port_with(runtime: AccountRuntime, exchange: ExchangeReply) -> (DesktopAccountPort, Arc<AtomicUsize>, RecordingBrowser) {
        let startup = runtime.startup();
        let browser = RecordingBrowser::default();
        let (runner, attempts) = runner(exchange);
        let mut port = DesktopAccountPort::new(runtime, &startup);
        port.browser = Arc::new(browser.clone());
        port.runner = runner;
        (port, attempts, browser)
    }

    fn token_reply() -> serde_json::Value {
        json!({
            "user": {"id": "user_01E4ZCR3C56J083X43JQXF3JK5", "email": EMAIL, "email_verified": true},
            "access_token": "access_token_SECRET_000000000000000000000000",
            "refresh_token": "refresh_token_test",
            "expires_in": 600
        })
    }

    #[derive(Clone)]
    struct ScriptedDevice {
        replies: Arc<Mutex<VecDeque<(u16, String)>>>,
        gate: Arc<Mutex<Option<mpsc::Receiver<()>>>>,
        calls: Arc<AtomicUsize>,
        times: Arc<Mutex<Vec<Instant>>>,
    }

    impl ScriptedDevice {
        fn new(replies: Vec<(u16, serde_json::Value)>) -> Self {
            Self {
                replies: Arc::new(Mutex::new(replies.into_iter().map(|(status, body)| (status, body.to_string())).collect())),
                gate: Arc::new(Mutex::new(None)),
                calls: Arc::default(),
                times: Arc::default(),
            }
        }

        fn success() -> Self {
            Self::new(vec![(200, token_reply())])
        }

        fn expired() -> Self {
            Self::new(vec![(400, json!({"error": "expired_token"}))])
        }

        fn pending_slow_down_success() -> Self {
            Self::new(vec![
                (400, json!({"error": "authorization_pending"})),
                (400, json!({"error": "slow_down"})),
                (200, token_reply()),
            ])
        }

        fn blocked_success() -> (Self, mpsc::Sender<()>) {
            let (release, gate) = mpsc::channel();
            let mut device = Self::success();
            *device.gate.lock().unwrap() = Some(gate);
            (device, release)
        }

        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }

        fn call_times(&self) -> Vec<Instant> {
            self.times.lock().unwrap().clone()
        }
    }

    impl DeviceCodeTransport for ScriptedDevice {
        fn post(&self, _url: &str, _content_type: &str, _body: &[u8]) -> Result<(u16, Vec<u8>), CredentialError> {
            let call = self.calls.fetch_add(1, Ordering::SeqCst);
            self.times.lock().unwrap().push(Instant::now());
            if call == 0 {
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
            let gate = self.gate.lock().unwrap().take();
            if let Some(gate) = gate {
                let _ = gate.recv();
            }
            let (status, body) = self
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| (400, json!({"error": "access_denied"}).to_string()));
            Ok((status, body.into_bytes()))
        }
    }

    fn no_wait(_duration: Duration, _deadline: Instant, _canceled: &dyn Fn() -> bool) -> bool {
        true
    }

    fn device_runner_with_wait(devices: Vec<ScriptedDevice>, exchange: ExchangeReply, wait: &'static LoginWait) -> (LoginRunner, Arc<AtomicUsize>) {
        let attempts = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&attempts);
        let devices = Arc::new(Mutex::new(VecDeque::from(devices)));
        let runner: LoginRunner = Arc::new(move |task| {
            counter.fetch_add(1, Ordering::SeqCst);
            let device = devices.lock().map_err(|_| account_unavailable("test device lock"))?.pop_front().ok_or_else(|| account_unavailable("no test device for this attempt"))?;
            let exchange = FakeExchange(exchange);
            std::thread::Builder::new()
                .name("intcad-account-login-test".into())
                .spawn(move || run_login(task, device, &exchange, wait))
                .map_err(|_| account_unavailable("the test sign-in worker could not start"))
        });
        (runner, attempts)
    }

    fn device_runner(devices: Vec<ScriptedDevice>, exchange: ExchangeReply) -> (LoginRunner, Arc<AtomicUsize>) {
        device_runner_with_wait(devices, exchange, &no_wait)
    }

    fn desktop_port(runner: LoginRunner) -> (DesktopAccountPort, RecordingBrowser, Scratch) {
        let store = MemStore::default();
        let scratch = Scratch::new();
        let runtime = make_runtime(&store, &scratch, ScriptedProduct::new(ProductReply::Active));
        let startup = runtime.startup();
        let browser = RecordingBrowser::default();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        port.browser = Arc::new(browser.clone());
        port.runner = runner;
        (port, browser, scratch)
    }

    fn wait_until(port: &mut DesktopAccountPort, what: &str, mut done: impl FnMut(&DesktopAccountPort) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline {
            let _ = port.poll();
            if done(port) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("timed out waiting for {what}; view={:?}", port.view());
    }

    fn wait_for_cleanup(port: &mut DesktopAccountPort) {
        wait_until(port, "sign-out cleanup", |port| {
            !port.view().sign_out_pending && port.cleanup.try_lock().ok().is_some_and(|state| state.pending.is_none())
        });
    }

    fn local_box_succeeds(app: &mut SolveApp) {
        app.run("solid.box", json!({"length": 2, "width": 3, "height": 4})).unwrap();
    }

    #[test]
    fn app_without_account_or_secure_store_keeps_local_cad_working() {
        let mut h = Harness::new();
        assert!(!h.app.account.is_installed());
        local_box_succeeds(&mut h.app);

        let runtime = AccountRuntime::with_session(CredentialSession::without_persistence());
        let startup = runtime.startup();
        install(&mut h.app, runtime, startup);
        assert!(!h.app.account.view().signed_in);
        assert!(!h.app.account.view().sign_in_visible, "an offline runtime with no secure store offers no sign-in");
        local_box_succeeds(&mut h.app);
    }

    #[test]
    fn explicit_login_persists_then_sign_out_clears_once() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        let product = ScriptedProduct::new(ProductReply::Active);
        let runtime = make_runtime(&store, &scratch, product.clone());
        let (mut port, _attempts, browser) = port_with(runtime, ExchangeReply::Accept);
        assert!(!port.view().signed_in);
        port.sign_in().unwrap();
        wait_until(&mut port, "signed in", |port| port.view().signed_in && port.view().account_email.as_deref() == Some(EMAIL));
        assert_eq!(port.view().account_label.as_deref(), Some(ACCOUNT));
        assert_eq!(port.runtime.credentials.bound_account().as_deref(), Some(ACCOUNT));
        assert!(port.runtime.credentials.product_session_active());
        assert!(browser.opened.lock().unwrap().is_empty(), "a plain sign-in never opens the browser");

        port.sign_out().unwrap();
        assert!(port.view().sign_out_pending);
        assert!(!port.view().signed_in);
        assert_eq!(port.take_lifecycle_event(), Some(LifecycleEvent::SignedOut));
        wait_for_cleanup(&mut port);
        wait_until(&mut port, "signed-out view", |port| port.view().sign_in_visible && !port.view().sign_out_pending);
        assert_eq!(port.take_lifecycle_event(), None, "one sign-out raises one event");
        assert!(!port.view().signed_in);
        assert!(port.runtime.credentials.bound_account().is_none());
        assert!(!port.runtime.credentials.is_revoked());
        port.shutdown();
    }

    #[test]
    fn switch_account_cleans_up_then_starts_one_new_sign_in() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        let product = ScriptedProduct::new(ProductReply::Active);
        let runtime = make_runtime(&store, &scratch, product);
        let (mut port, attempts, browser) = port_with(runtime, ExchangeReply::Accept);
        port.sign_in().unwrap();
        wait_until(&mut port, "first sign in", |port| port.view().signed_in);

        port.switch_account().unwrap();
        assert_eq!(port.take_lifecycle_event(), Some(LifecycleEvent::AccountSwitched));
        assert!(!port.view().signed_in);
        wait_for_cleanup(&mut port);
        wait_until(&mut port, "switch sign in", |port| {
            port.view().signed_in && port.view().account_label.as_deref() == Some(ACCOUNT)
        });
        assert_eq!(attempts.load(Ordering::SeqCst), 2, "the switch starts exactly one new sign-in");
        assert!(browser.opened.lock().unwrap().is_empty(), "a plain switch opens no browser");
        assert_eq!(port.take_lifecycle_event(), None);
        port.shutdown();
    }

    #[test]
    fn persisted_identity_restores_only_after_one_online_identity_check() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        seed_identity(&store, &scratch, Some(EMAIL));
        let product = ScriptedProduct::new(ProductReply::Active);
        let runtime = make_runtime(&store, &scratch, product.clone());
        let startup = runtime.startup();
        assert!(startup.pending_restore, "a durable identity is a restore candidate");
        let browser = RecordingBrowser::default();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        port.browser = Arc::new(browser.clone());
        assert!(!port.view().signed_in, "local credentials alone do not present a signed-in account");
        wait_until(&mut port, "verified restore", |port| port.view().signed_in && port.view().account_email.as_deref() == Some(EMAIL));
        assert_eq!(port.view().account_label.as_deref(), Some(ACCOUNT));
        let requests = product.requests();
        assert_eq!(requests.len(), 1, "restore performs one identity check and no fallback");
        assert_eq!(requests[0].method(), "GET");
        assert_eq!(requests[0].url(), "https://product.example/identity/session");
        assert_eq!(requests[0].header("Authorization"), Some("Bearer access_token_SECRET_000000000000000000000000"));
        assert!(requests[0].body().is_none());
        assert!(browser.opened.lock().unwrap().is_empty(), "restore never opens a browser");
        port.shutdown();
    }

    #[test]
    fn restore_failures_are_reported_and_do_not_block_local_cad() {
        for (reply, expected) in [
            (ProductReply::EmailUnverified, RefusalCode::EmailUnverified),
            (ProductReply::VersionUnsupported, RefusalCode::VersionUnsupported),
        ] {
            let store = MemStore::default();
            let scratch = Scratch::new();
            seed_identity(&store, &scratch, Some(EMAIL));
            let product = ScriptedProduct::new(reply);
            let runtime = make_runtime(&store, &scratch, product);
            let startup = runtime.startup();
            let mut port = DesktopAccountPort::new(runtime, &startup);
            wait_until(&mut port, "restore refusal", |port| {
                port.view().sign_in_state == SignInState::Failed && port.view().sign_in_error == Some(expected)
            });
            assert!(!port.view().signed_in);
            let mut h = Harness::new();
            h.app.install_budget(desktop_budget());
            h.app.account = State::with_port(Box::new(port));
            local_box_succeeds(&mut h.app);
        }
    }

    #[test]
    fn email_unverified_login_failure_keeps_local_cad_available() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        let product = ScriptedProduct::new(ProductReply::Active);
        let runtime = make_runtime(&store, &scratch, product);
        let (mut port, _attempts, _browser) = port_with(runtime, ExchangeReply::EmailUnverified);
        port.sign_in().unwrap();
        wait_until(&mut port, "email refusal", |port| {
            port.view().sign_in_state == SignInState::Failed && port.view().sign_in_error == Some(RefusalCode::EmailUnverified)
        });
        assert!(!port.view().signed_in);
        let mut h = Harness::new();
        h.app.install_budget(desktop_budget());
        h.app.account = State::with_port(Box::new(port));
        local_box_succeeds(&mut h.app);
    }

    #[test]
    fn refresh_success_rotates_and_persists_the_new_bearer_before_signing_in() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        seed_identity(&store, &scratch, Some(EMAIL));
        assert_eq!(store.entries.lock().unwrap().get(&identity_refresh_key()).map(String::as_str), Some("refresh_token_test"));
        let product = ScriptedProduct::scripted(vec![ProductReply::AuthRequired, ProductReply::Active]);
        let refresh = ScriptedRefresh::rotating();
        let runtime = runtime_with_refresh(&store, &scratch, product.clone(), Box::new(refresh.clone()));
        let startup = runtime.startup();
        assert!(startup.pending_restore);
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_until(&mut port, "refreshed restore", |port| {
            port.view().signed_in && port.view().account_email.as_deref() == Some(EMAIL)
        });
        assert_eq!(refresh.calls.load(Ordering::SeqCst), 1);
        let requests = product.requests();
        assert_eq!(requests.len(), 2, "one rejected old bearer and one verified rotated bearer");
        assert_eq!(requests[0].url(), "https://product.example/identity/session");
        assert_eq!(requests[0].header("Authorization"), Some("Bearer access_token_SECRET_000000000000000000000000"));
        assert_eq!(requests[1].url(), "https://product.example/identity/session");
        assert_eq!(requests[1].header("Authorization"), Some("Bearer rotated_access_token"));
        let values = store.values();
        assert!(
            values.iter().any(|value| value == "rotated_refresh_token"),
            "the rotated refresh token is persisted: {values:?}"
        );
        assert!(
            values.iter().all(|value| value != "refresh_token_test"),
            "the spent refresh token is no longer stored: {values:?}"
        );
        let status = port.runtime.identity.as_ref().unwrap().status();
        assert!(
            matches!(&status, IdentityStatus::Active { account_id, email, token_generation, .. } if account_id == ACCOUNT && email.as_deref() == Some(EMAIL) && *token_generation == 2),
            "{status:?}"
        );
        port.shutdown();
    }

    #[test]
    fn temporary_refresh_failure_keeps_the_identity_and_local_cad_available() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        seed_identity(&store, &scratch, Some(EMAIL));
        seed_product_session(&store);
        let product = ScriptedProduct::new(ProductReply::AuthRequired);
        let refresh = ScriptedRefresh::transient();
        let runtime = runtime_with_refresh(&store, &scratch, product.clone(), Box::new(refresh.clone()));
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_until(&mut port, "temporary refresh failure", |port| {
            port.check_failures >= 1 && !port.check_in_flight && !port.view().signed_in
        });
        assert_eq!(refresh.calls.load(Ordering::SeqCst), 1);
        assert!(port.view().sign_in_state.recovering(), "a transient refresh keeps recovery open");
        assert_eq!(
            store.entries.lock().unwrap().get(&identity_refresh_key()).map(String::as_str),
            Some("refresh_token_test"),
            "a temporary failure keeps the stored refresh token for retry"
        );
        assert_eq!(
            store.entries.lock().unwrap().get("auth/product_session").map(String::as_str),
            Some("product_session_test_0000000000"),
            "a temporary failure keeps the stored product session for retry"
        );
        assert!(port.runtime.credentials.product_session_active(), "a temporary failure keeps the identity usable for retry");
        assert!(port.runtime.credentials.bound_account().is_some());
        assert!(!port.runtime.credentials.is_revoked());
        let mut h = Harness::new();
        h.app.install_budget(desktop_budget());
        h.app.account = State::with_port(Box::new(port));
        local_box_succeeds(&mut h.app);
    }

    #[test]
    fn startup_restore_retries_transient_failure_and_signs_in() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        seed_identity(&store, &scratch, Some(EMAIL));
        let product = ScriptedProduct::scripted(vec![ProductReply::Unavailable, ProductReply::Active]);
        let runtime = make_runtime(&store, &scratch, product.clone());
        let startup = runtime.startup();
        assert!(startup.pending_restore, "a saved login starts in recovery");
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_until(&mut port, "first startup check failure", |port| {
            !port.check_in_flight && port.check_failures == 1 && !port.view().signed_in
        });
        assert_eq!(port.view().sign_in_state, SignInState::Recovering);
        assert_eq!(product.requests().len(), 1, "the first startup check ran once");
        assert_eq!(
            poll_repaint_after(&port.view()),
            Some(Duration::from_secs(1)),
            "a recovering view keeps the window waking for the retry"
        );
        port.next_check = Instant::now();
        let _ = port.poll();
        assert!(port.check_in_flight, "startup recovery starts another check at next_check");
        wait_until(&mut port, "automatic startup restore", |port| {
            port.view().signed_in && port.view().account_email.as_deref() == Some(EMAIL)
        });
        assert_eq!(port.view().account_label.as_deref(), Some(ACCOUNT));
        assert_eq!(product.requests().len(), 2, "the automatic retry verified the saved identity");
        assert_eq!(port.check_failures, 0, "a restored identity resets the failure budget");
        use_local_cad(port);
    }

    #[test]
    fn startup_restore_failure_limit_keeps_saved_login_for_manual_retry() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        let (binding, _) =
            login_in_another_process(&store, &scratch, ACCOUNT, "product_session_old_0000000000", "refresh_old_0001", Some(EMAIL));
        let product = ScriptedProduct::scripted(vec![
            ProductReply::Unavailable,
            ProductReply::Unavailable,
            ProductReply::Unavailable,
            ProductReply::Active,
        ]);
        let runtime = make_runtime(&store, &scratch, product.clone());
        let startup = runtime.startup();
        assert!(startup.pending_restore, "a saved login starts in recovery");
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_until(&mut port, "first startup check failure", |port| {
            !port.check_in_flight && port.check_failures == 1 && port.view().sign_in_state == SignInState::Recovering
        });
        for attempt in 2..RESTORE_MAX_FAILURES {
            port.next_check = Instant::now();
            let _ = port.poll();
            assert!(port.check_in_flight, "startup recovery starts attempt {attempt}");
            wait_until(&mut port, "startup retry failure", |port| {
                !port.check_in_flight && port.check_failures == attempt && port.view().sign_in_state == SignInState::Recovering
            });
        }
        port.next_check = Instant::now();
        let _ = port.poll();
        assert!(port.check_in_flight, "the last automatic startup attempt starts");
        wait_until(&mut port, "startup recovery failure limit", |port| {
            !port.check_in_flight && port.view().sign_in_state == SignInState::RecoveryFailed
        });
        assert!(!port.view().signed_in, "the failure limit leaves the saved login unverified");
        assert_eq!(port.check_failures, 0);
        assert!(port.check_started.is_none());
        assert_eq!(product.requests().len(), usize::from(RESTORE_MAX_FAILURES), "startup recovery stops at the failure limit");
        assert_eq!(port.runtime.credentials.bound_identity(), Some((ACCOUNT.to_owned(), binding.clone())));
        assert!(port.runtime.credentials.product_session_active(), "the saved login is not cleared by automatic retries");
        assert!(!port.runtime.credentials.is_revoked());
        assert_eq!(
            store.entries.lock().unwrap().get(&identity_refresh_key()).map(String::as_str),
            Some("refresh_old_0001"),
            "the saved refresh token remains for manual retry"
        );
        assert_eq!(poll_repaint_after(&port.view()), None, "the manual retry state does not keep auto-polling");
        port.next_check = Instant::now();
        let _ = port.poll();
        assert!(!port.check_in_flight, "an exhausted startup recovery does not retry again");
        assert_eq!(product.requests().len(), usize::from(RESTORE_MAX_FAILURES));

        port.refresh_status().unwrap();
        assert!(port.check_in_flight, "an explicit retry starts a fresh identity check");
        wait_until(&mut port, "manual startup retry", |port| port.view().signed_in);
        assert_eq!(product.requests().len(), usize::from(RESTORE_MAX_FAILURES) + 1);
        assert_eq!(port.runtime.credentials.bound_identity(), Some((ACCOUNT.to_owned(), binding)));
        use_local_cad(port);
    }

    #[test]
    fn startup_restore_time_budget_ends_automatic_checks_and_keeps_login() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        let (binding, _) =
            login_in_another_process(&store, &scratch, ACCOUNT, "product_session_old_0000000000", "refresh_old_0001", Some(EMAIL));
        let product = ScriptedProduct::new(ProductReply::Unavailable);
        let runtime = make_runtime(&store, &scratch, product.clone());
        let startup = runtime.startup();
        assert!(startup.pending_restore, "a saved login starts in recovery");
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_until(&mut port, "first startup check failure", |port| {
            !port.check_in_flight && port.check_failures == 1 && port.view().sign_in_state == SignInState::Recovering
        });
        let aged = Instant::now()
            .checked_sub(RESTORE_BUDGET + Duration::from_millis(1))
            .expect("the test process is older than the restore budget");
        port.check_started = Some(aged);
        port.next_check = Instant::now();
        let _ = port.poll();
        assert_eq!(
            port.view().sign_in_state,
            SignInState::RecoveryFailed,
            "the 30 s startup restore budget ends automatic checks without another reply"
        );
        assert!(!port.check_in_flight, "no check starts after the startup restore budget elapsed");
        assert_eq!(product.requests().len(), 1, "the timed-out startup restore sends no further request");
        assert_eq!(port.check_failures, 0);
        assert!(port.check_started.is_none());
        assert_eq!(port.runtime.credentials.bound_identity(), Some((ACCOUNT.to_owned(), binding)));
        assert!(port.runtime.credentials.product_session_active(), "the time limit keeps the saved login for manual retry");
        assert!(!port.runtime.credentials.is_revoked(), "an exhausted startup restore is not a sign-out");
    }

    #[test]
    fn start_identity_check_returns_while_credential_read_is_blocked() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        login_in_another_process(&store, &scratch, ACCOUNT, "product_session_old_0000000000", "refresh_old_0001", Some(EMAIL));
        let mut port = old_signed_in_port(&store, &scratch, ScriptedProduct::new(ProductReply::Active), Box::new(NoRefresh));
        let (read_started, release) = store.block_get("auth/session_binding");
        let returned = std::thread::scope(|scope| {
            let (done_tx, done_rx) = mpsc::channel();
            let port_ref = &mut port;
            scope.spawn(move || {
                let _ = done_tx.send(port_ref.refresh_status().is_ok());
            });
            read_started.recv_timeout(Duration::from_secs(5)).expect("credential binding read was attempted");
            let first = done_rx.recv_timeout(Duration::from_millis(250));
            let _ = release.send(());
            if first.is_err() {
                let _ = done_rx.recv_timeout(Duration::from_secs(5));
            }
            first.is_ok()
        });
        store.clear_blocked_get();
        wait_until(&mut port, "identity check finishes after the credential read is released", |port| !port.check_in_flight);
        port.shutdown();
        assert!(returned, "start_identity_check must return while the credential store read is blocked");
    }

    #[test]
    fn poll_check_returns_while_credential_read_is_blocked() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        login_in_another_process(&store, &scratch, ACCOUNT, "product_session_old_0000000000", "refresh_old_0001", Some(EMAIL));
        let mut port = old_signed_in_port(&store, &scratch, ScriptedProduct::new(ProductReply::Active), Box::new(NoRefresh));
        start_check_and_wait_for_worker(&mut port);
        let (_read_started, release) = store.block_get("auth/session_binding");
        let returned = std::thread::scope(|scope| {
            let (done_tx, done_rx) = mpsc::channel();
            let port_ref = &mut port;
            scope.spawn(move || {
                let _ = port_ref.poll();
                let _ = done_tx.send(());
            });
            let first = done_rx.recv_timeout(Duration::from_millis(250));
            let _ = release.send(());
            if first.is_err() {
                let _ = done_rx.recv_timeout(Duration::from_secs(5));
            }
            first.is_ok()
        });
        store.clear_blocked_get();
        port.shutdown();
        assert!(returned, "poll_check must return while the credential store read is blocked");
    }

    #[test]
    fn startup_restore_blocked_credential_read_times_out_to_manual_retry() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        login_in_another_process(&store, &scratch, ACCOUNT, "product_session_old_0000000000", "refresh_old_0001", Some(EMAIL));
        let runtime = make_runtime(&store, &scratch, ScriptedProduct::new(ProductReply::Active));
        let startup = runtime.startup();
        assert!(startup.pending_restore);
        let (read_started, release) = store.block_get("auth/session_binding");
        let mut port = DesktopAccountPort::new(runtime, &startup);
        read_started.recv_timeout(Duration::from_secs(5)).expect("startup check reached the blocked credential read");
        assert!(port.check_in_flight);
        let aged = Instant::now()
            .checked_sub(RESTORE_BUDGET + Duration::from_millis(1))
            .expect("the test process is older than the restore budget");
        port.check_started = Some(aged);
        port.next_check = Instant::now();
        assert!(port.poll().is_some(), "the timeout returns an updated view");
        assert_eq!(port.view().sign_in_state, SignInState::RecoveryFailed);
        assert!(!port.check_in_flight, "the timed-out startup check is retryable again");
        assert!(port.runtime.credentials.bound_identity().is_none() || !port.runtime.credentials.is_revoked());
        let _ = release.send(());
        store.clear_blocked_get();
        port.shutdown();
    }

    #[test]
    fn late_refresh_after_sign_out_cannot_restore_the_old_identity() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        seed_identity(&store, &scratch, Some(EMAIL));
        let product = ScriptedProduct::new(ProductReply::AuthRequired);
        let (refresh, entered, release) = GatedRefresh::new();
        let runtime = runtime_with_refresh(&store, &scratch, product.clone(), Box::new(refresh.clone()));
        let startup = runtime.startup();
        let mut port = DesktopAccountPort::new(runtime, &startup);
        entered.recv_timeout(Duration::from_secs(5)).unwrap();
        port.sign_out().unwrap();
        wait_for_cleanup(&mut port);
        wait_until(&mut port, "signed out", |port| port.view().sign_in_visible && !port.view().sign_out_pending);
        let requests_before = product.requests().len();
        release.send(()).unwrap();
        port.shutdown();
        assert_eq!(refresh.calls.load(Ordering::SeqCst), 1);
        assert_eq!(product.requests().len(), requests_before, "a retired refresh starts no product verification");
        assert!(!port.view().signed_in);
        let values = store.values();
        assert!(
            values.iter().all(|value| !matches!(
                value.as_str(),
                "late_access_token" | "late_refresh_token" | "refresh_token_test" | "access_token_SECRET_000000000000000000000000" | "product_session_test_0000000000"
            )),
            "late refresh or old credentials remain: {values:?}"
        );

        let restarted = make_runtime(&store, &scratch, ScriptedProduct::new(ProductReply::Active));
        let startup = restarted.startup();
        assert!(!startup.pending_restore, "a signed-out identity is not a restore candidate");
        let mut restarted_port = DesktopAccountPort::new(restarted, &startup);
        let _ = restarted_port.poll();
        assert!(!restarted_port.view().signed_in);
        let mut h = Harness::new();
        h.app.install_budget(desktop_budget());
        h.app.account = State::with_port(Box::new(restarted_port));
        local_box_succeeds(&mut h.app);
    }

    #[test]
    fn late_refresh_after_switch_cannot_overwrite_the_new_login() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        seed_identity(&store, &scratch, Some(EMAIL));
        let product = ScriptedProduct::scripted(vec![ProductReply::AuthRequired, ProductReply::Active]);
        let (refresh, entered, release) = GatedRefresh::new();
        let runtime = runtime_with_refresh(&store, &scratch, product.clone(), Box::new(refresh.clone()));
        let startup = runtime.startup();
        let browser = RecordingBrowser::default();
        let (runner, attempts) = runner(ExchangeReply::Accept);
        let mut port = DesktopAccountPort::new(runtime, &startup);
        port.browser = Arc::new(browser.clone());
        port.runner = runner;
        entered.recv_timeout(Duration::from_secs(5)).unwrap();
        port.switch_account().unwrap();
        assert_eq!(port.take_lifecycle_event(), Some(LifecycleEvent::AccountSwitched));
        wait_for_cleanup(&mut port);
        wait_until(&mut port, "new sign-in after switch", |port| port.view().signed_in);
        assert_eq!(attempts.load(Ordering::SeqCst), 1);
        release.send(()).unwrap();
        port.shutdown();
        assert_eq!(refresh.calls.load(Ordering::SeqCst), 1);
        assert!(port.view().signed_in, "the new login remains the active identity");
        let values = store.values();
        assert!(
            values.iter().all(|value| value != "late_access_token" && value != "late_refresh_token"),
            "the late refresh wrote over the new login: {values:?}"
        );
        assert!(
            values.iter().any(|value| value == "access_token_SECRET_000000000000000000000000"),
            "the new login credentials remain: {values:?}"
        );
    }

    #[test]
    fn cleanup_failure_leaves_a_tombstone_and_restart_never_restores_or_blocks_local_cad() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        let product = ScriptedProduct::new(ProductReply::Active);
        let runtime = make_runtime(&store, &scratch, product.clone());
        let (mut port, _attempts, _browser) = port_with(runtime, ExchangeReply::Accept);
        port.sign_in().unwrap();
        wait_until(&mut port, "first sign in", |port| port.view().signed_in);
        store.fail_delete(true);
        port.sign_out().unwrap();
        wait_for_cleanup(&mut port);
        wait_until(&mut port, "failed cleanup", |port| !port.view().sign_out_pending && port.view().sign_out_error.is_some());
        assert_eq!(port.view().sign_out_error, Some(RefusalCode::AuthUnavailable));
        assert!(!port.view().signed_in);
        port.shutdown();

        let restarted = make_runtime(&store, &scratch, product.clone());
        let startup = restarted.startup();
        assert_eq!(startup.logout, StartupLogout::ReadableTombstone);
        assert!(!startup.pending_restore, "a failed cleanup is never silently restored");
        let restarted_port = DesktopAccountPort::new(restarted, &startup);
        assert!(restarted_port.view().sign_out_recovery);
        assert!(!restarted_port.view().signed_in);
        assert!(!matches!(restarted_port.runtime.identity.as_ref().unwrap().status(), IdentityStatus::Active { .. }));
        let mut h = Harness::new();
        h.app.install_budget(desktop_budget());
        h.app.account = State::with_port(Box::new(restarted_port));
        local_box_succeeds(&mut h.app);

        store.fail_delete(false);
        let recovered = make_runtime(&store, &scratch, product);
        let startup = recovered.startup();
        assert_eq!(startup.logout, StartupLogout::ReadableTombstone);
        let mut recovered_port = DesktopAccountPort::new(recovered, &startup);
        recovered_port.sign_out().unwrap();
        wait_for_cleanup(&mut recovered_port);
        wait_until(&mut recovered_port, "recovered cleanup", |port| {
            !port.view().sign_out_pending && port.view().sign_in_visible && !port.view().signed_in
        });
        assert!(!recovered_port.runtime.credentials.logout_pending().unwrap());
        recovered_port.shutdown();
    }

    #[test]
    fn persistence_commit_failure_leaves_no_half_login_and_restart_is_signed_out() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        let product = ScriptedProduct::new(ProductReply::Active);
        let runtime = make_runtime(&store, &scratch, product.clone());
        let (mut port, _attempts, _browser) = port_with(runtime, ExchangeReply::Accept);
        store.fail_next_value("login/commit", &format!("intcad-login/1/1/{ACCOUNT}"));
        port.sign_in().unwrap();
        wait_until(&mut port, "commit failure", |port| {
            port.view().sign_in_state == SignInState::Failed && port.view().sign_in_error == Some(RefusalCode::AuthUnavailable)
        });
        assert!(!port.view().signed_in);
        assert!(!port.runtime.credentials.product_session_active());
        assert!(store.entries.lock().unwrap().get("auth/product_session").is_none(), "no committed product session remains");
        assert!(!matches!(port.runtime.identity.as_ref().unwrap().status(), IdentityStatus::Active { .. }));

        let restarted = make_runtime(&store, &scratch, product);
        let startup = restarted.startup();
        assert!(!startup.pending_restore, "a failed commit is not a restore candidate");
        let mut restarted_port = DesktopAccountPort::new(restarted, &startup);
        let _ = restarted_port.poll();
        assert!(!restarted_port.view().signed_in);
        let mut h = Harness::new();
        h.app.install_budget(desktop_budget());
        h.app.account = State::with_port(Box::new(restarted_port));
        local_box_succeeds(&mut h.app);
    }

    #[test]
    fn canceling_a_waiting_attempt_prevents_late_success_from_persisting() {
        let (device, release) = ScriptedDevice::blocked_success();
        let probe = device.clone();
        let (runner, attempts) = device_runner(vec![device], ExchangeReply::Accept);
        let (mut port, _browser, _scratch) = desktop_port(runner);
        port.sign_in().unwrap();
        wait_until(&mut port, "challenge before cancel", |port| {
            port.view().sign_in_state == SignInState::Waiting && port.view().sign_in_prompt.is_some()
        });
        port.cancel_sign_in().unwrap();
        release.send(()).unwrap();
        port.shutdown();
        assert_eq!(attempts.load(Ordering::SeqCst), 1);
        assert_eq!(probe.calls(), 2, "the blocked provider poll was the canceled attempt's last request");
        assert!(!port.runtime.credentials.product_session_active(), "a late success after cancel cannot persist the product session");
        assert!(port.runtime.credentials.provider_account().is_none(), "a late success after cancel cannot store provider credentials");
        assert!(port.runtime.credentials.bound_account().is_none());
        assert!(!port.view().signed_in);
    }

    #[test]
    fn expired_sign_in_is_explicitly_retryable() {
        let (runner, attempts) = device_runner(vec![ScriptedDevice::expired(), ScriptedDevice::success()], ExchangeReply::Accept);
        let (mut port, _browser, _scratch) = desktop_port(runner);
        port.sign_in().unwrap();
        wait_until(&mut port, "expired sign-in", |port| port.view().sign_in_state == SignInState::Expired);
        assert!(port.view().sign_in_challenge_received, "the expired attempt had received its challenge");
        assert!(port.view().sign_in_prompt.is_none());
        assert!(!port.view().signed_in);
        assert!(!port.runtime.credentials.product_session_active());

        port.sign_in().unwrap();
        wait_until(&mut port, "retried sign-in", |port| port.view().signed_in);
        assert_eq!(attempts.load(Ordering::SeqCst), 2, "one explicit retry starts one fresh attempt");
        assert_eq!(port.view().account_label.as_deref(), Some(ACCOUNT));
        assert!(port.runtime.credentials.product_session_active());
        port.shutdown();
    }

    #[test]
    fn provider_slow_down_interval_is_honoured() {
        let waits = Arc::new(Mutex::new(Vec::<Duration>::new()));
        let recorded = Arc::clone(&waits);
        let device = ScriptedDevice::pending_slow_down_success();
        let runner: LoginRunner = Arc::new(move |task| {
            let device = device.clone();
            let recorded = Arc::clone(&recorded);
            std::thread::Builder::new()
                .name("intcad-account-login-test".into())
                .spawn(move || {
                    let wait = move |duration: Duration, _deadline: Instant, _canceled: &dyn Fn() -> bool| {
                        recorded.lock().unwrap().push(duration);
                        true
                    };
                    run_login(task, device, &FakeExchange(ExchangeReply::Accept), &wait);
                })
                .map_err(|_| account_unavailable("the test sign-in worker could not start"))
        });
        let (mut port, _browser, _scratch) = desktop_port(runner);
        port.sign_in().unwrap();
        wait_until(&mut port, "slow_down login", |port| port.view().signed_in);
        port.shutdown();
        let waits = waits.lock().unwrap().clone();
        assert!(waits.iter().all(|duration| *duration >= Duration::from_secs(1)), "polled earlier than the provider interval: {waits:?}");
        assert!(waits.iter().any(|duration| *duration >= Duration::from_secs(6)), "slow_down was not honoured: {waits:?}");
        assert!(port.runtime.credentials.product_session_active());
    }

    #[test]
    fn slow_down_wait_is_cancelled_before_the_next_poll() {
        let device = ScriptedDevice::pending_slow_down_success();
        let probe = device.clone();
        let (runner, _attempts) = device_runner_with_wait(vec![device], ExchangeReply::Accept, &interruptible_wait);
        let (mut port, _browser, _scratch) = desktop_port(runner);
        port.sign_in().unwrap();
        wait_until(&mut port, "slow_down response", |_| probe.calls() >= 3);
        assert_eq!(probe.calls(), 3, "initial prompt and two poll responses only");
        let times = probe.call_times();
        assert_eq!(times.len(), 3);
        assert!(times[1].duration_since(times[0]) >= Duration::from_millis(800), "the first provider interval was skipped");
        assert!(times[2].duration_since(times[1]) >= Duration::from_millis(800), "the pending interval was skipped");

        let cancel_started = Instant::now();
        port.cancel_sign_in().unwrap();
        assert!(cancel_started.elapsed() < Duration::from_millis(500), "cancel must not wait for the slow_down delay");
        let shutdown_started = Instant::now();
        port.shutdown();
        assert!(shutdown_started.elapsed() < Duration::from_secs(1), "shutdown must interrupt the slow_down wait");
        assert_eq!(probe.calls(), 3, "a cancelled slow_down attempt must not poll again");
        assert!(!port.runtime.credentials.product_session_active());
        assert!(port.runtime.credentials.provider_account().is_none());
        assert!(!port.view().signed_in);
    }

    #[test]
    fn spawn_failure_resets_starting_and_refuses() {
        let runner: LoginRunner = Arc::new(|_| Err(account_unavailable("the test sign-in worker could not start")));
        let (mut port, browser, _scratch) = desktop_port(runner);
        let error = port.sign_in().unwrap_err();
        assert_eq!(error.code, RefusalCode::AuthUnavailable);
        assert_eq!(port.view().sign_in_state, SignInState::Failed);
        assert_eq!(port.view().sign_in_error, Some(RefusalCode::AuthUnavailable));
        assert!(!port.view().signed_in);
        assert!(!port.login_pending(), "no worker remains pending after a spawn refusal");
        assert!(!port.runtime.credentials.product_session_active());
        assert!(browser.opened.lock().unwrap().is_empty());

        let (runner, _attempts) = device_runner(vec![ScriptedDevice::success()], ExchangeReply::Accept);
        port.runner = runner;
        port.sign_in().unwrap();
        wait_until(&mut port, "retry after spawn failure", |port| port.view().signed_in);
        port.shutdown();
    }

    #[test]
    fn open_sign_in_link_intent_expires_after_15_s() {
        let now = Instant::now();
        assert!(auto_open_due(now, now));
        assert!(auto_open_due(now, now + Duration::from_secs(15)));
        assert!(!auto_open_due(now, now + Duration::from_secs(15) + Duration::from_millis(1)));
        assert!(!auto_open_due(now, now + Duration::from_secs(60)));

        let (device, release) = ScriptedDevice::blocked_success();
        let (runner, _attempts) = device_runner(vec![device], ExchangeReply::Accept);
        let (mut port, browser, _scratch) = desktop_port(runner);
        port.sign_in_with_browser(Instant::now() - Duration::from_secs(16)).unwrap();
        wait_until(&mut port, "challenge for expired press", |port| {
            port.view().sign_in_state == SignInState::Waiting && port.view().sign_in_prompt.is_some()
        });
        port.finish_actions();
        assert!(browser.opened.lock().unwrap().is_empty(), "an expired press intent must not open the browser");
        assert!(!port.view().sign_in_browser_opened);
        port.cancel_sign_in().unwrap();
        release.send(()).ok();
        port.shutdown();
    }

    #[test]
    fn expired_sign_in_link_is_refused_before_open() {
        let (device, release) = ScriptedDevice::blocked_success();
        let (runner, _attempts) = device_runner(vec![device], ExchangeReply::Accept);
        let (mut port, browser, _scratch) = desktop_port(runner);
        port.sign_in_with_browser(Instant::now()).unwrap();
        wait_until(&mut port, "challenge before deadline", |port| {
            port.view().sign_in_state == SignInState::Waiting && port.view().sign_in_prompt.is_some()
        });
        {
            let mut status = port.login_status.lock().unwrap();
            let challenge = status.challenge.as_mut().expect("the waiting challenge");
            challenge.deadline = Instant::now() - Duration::from_millis(1);
        }
        let error = port.open_sign_in_browser().unwrap_err();
        assert_eq!(error.code, RefusalCode::AuthRequired);
        assert!(browser.opened.lock().unwrap().is_empty(), "an expired verification link must not open");
        assert!(!port.view().sign_in_browser_opened);
        port.cancel_sign_in().unwrap();
        release.send(()).ok();
        port.shutdown();
    }

    #[test]
    fn invalid_grant_refresh_permanently_expires_identity_and_keeps_local_cad_usable() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        seed_identity(&store, &scratch, Some(EMAIL));
        seed_product_session(&store);
        let product = ScriptedProduct::scripted(vec![ProductReply::AuthRequired]);
        let refresh = TerminalRefresh::default();
        let runtime = runtime_with_refresh(&store, &scratch, product.clone(), Box::new(refresh.clone()));
        let startup = runtime.startup();
        assert!(startup.pending_restore);
        assert!(runtime.credentials.product_session_active(), "the saved product session is restorable before the check");
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_until(&mut port, "invalid_grant expiry", |port| {
            refresh.calls.load(Ordering::SeqCst) == 1
                && !port.check_in_flight
                && !port.view().signed_in
                && !port.view().sign_out_pending
                && (port.view().sign_in_state == SignInState::IdentityExpired || port.view().sign_out_error.is_some())
        });
        assert_eq!(refresh.calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            port.view().sign_in_state,
            SignInState::IdentityExpired,
            "invalid_grant is a permanent invalidation and must be visibly expired, not plain signed out"
        );
        assert_eq!(port.view().sign_out_error, None, "the saved credentials are cleaned without a failure message");
        assert!(!port.view().signed_in);
        assert!(port.view().sign_in_visible, "the expired state offers an explicit new sign-in");
        assert_eq!(product.requests().len(), 1, "no fallback request follows invalid_grant");
        assert!(matches!(port.runtime.identity.as_ref().unwrap().status(), IdentityStatus::SignedOut));
        assert!(!port.runtime.credentials.product_session_active(), "invalid_grant retires the saved product session");
        assert!(port.runtime.credentials.product_session().is_none());
        assert!(port.runtime.credentials.bound_account().is_none());
        assert!(port.runtime.credentials.provider_account().is_none());
        assert!(!port.runtime.credentials.is_revoked(), "confirmed cleanup clears the in-process revocation");
        assert!(!port.runtime.credentials.logout_pending().unwrap(), "confirmed cleanup removes the sign-out marker");
        assert!(store.entries.lock().unwrap().get(&identity_refresh_key()).is_none(), "the old identity record is cleared");
        assert!(store.entries.lock().unwrap().get("auth/product_session").is_none(), "the old product session is cleared");
        port.next_check = Instant::now();
        let _ = port.poll();
        assert!(!port.check_in_flight, "a permanently invalidated identity does not start automatic restore retries");
        assert_eq!(product.requests().len(), 1, "no further restore request follows invalid_grant");
        let values = store.values();
        assert!(
            values.iter().all(|value| !matches!(
                value.as_str(),
                "refresh_token_test" | "access_token_SECRET_000000000000000000000000" | "product_session_test_0000000000"
            )),
            "old identity or product credentials remain: {values:?}"
        );
        let mut h = Harness::new();
        h.app.install_budget(desktop_budget());
        h.app.account = State::with_port(Box::new(port));
        local_box_succeeds(&mut h.app);

        let restarted = make_runtime(&store, &scratch, ScriptedProduct::new(ProductReply::Active));
        let startup = restarted.startup();
        assert!(!startup.pending_restore, "a permanently invalidated identity must not be restored");
        assert!(!restarted.credentials.product_session_active(), "the cleared product session cannot restore on restart");
        let mut restarted_port = DesktopAccountPort::new(restarted, &startup);
        let _ = restarted_port.poll();
        assert!(!restarted_port.view().signed_in);
        assert!(!restarted_port.runtime.credentials.product_session_active());
        assert!(!matches!(restarted_port.runtime.identity.as_ref().unwrap().status(), IdentityStatus::Active { .. }));
        let mut h = Harness::new();
        h.app.install_budget(desktop_budget());
        h.app.account = State::with_port(Box::new(restarted_port));
        local_box_succeeds(&mut h.app);
    }

    #[test]
    fn invalid_grant_cleanup_failure_keeps_the_marker_failure_and_local_cad_usable() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        seed_identity(&store, &scratch, Some(EMAIL));
        seed_product_session(&store);
        let product = ScriptedProduct::scripted(vec![ProductReply::AuthRequired]);
        let refresh = TerminalRefresh::default();
        let runtime = runtime_with_refresh(&store, &scratch, product, Box::new(refresh.clone()));
        let startup = runtime.startup();
        assert!(startup.pending_restore);
        store.fail_delete(true);
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_until(&mut port, "invalid_grant cleanup failure", |port| {
            refresh.calls.load(Ordering::SeqCst) == 1
                && !port.check_in_flight
                && !port.view().signed_in
                && !port.view().sign_out_pending
                && (port.view().sign_out_error.is_some() || port.view().sign_in_state == SignInState::IdentityExpired)
        });
        assert_eq!(port.view().sign_out_error, Some(RefusalCode::AuthUnavailable), "failed cleanup reports why");
        assert!(!port.view().sign_in_visible, "failed cleanup stays fail-closed");
        assert!(port.runtime.credentials.logout_pending().unwrap(), "the durable sign-out marker is kept for retry");
        assert!(port.runtime.credentials.is_revoked(), "failed cleanup keeps the in-process barrier");
        assert!(!port.runtime.credentials.product_session_active(), "the retired session is not active");
        assert!(store.entries.lock().unwrap().get("auth/product_session").is_some(), "failed delete leaves the credentials for the next cleanup try");
        let mut h = Harness::new();
        h.app.install_budget(desktop_budget());
        h.app.account = State::with_port(Box::new(port));
        local_box_succeeds(&mut h.app);

        store.fail_delete(false);
        let restarted = make_runtime(&store, &scratch, ScriptedProduct::new(ProductReply::Active));
        let startup = restarted.startup();
        assert!(!startup.pending_restore, "the sign-out marker prevents restoring the invalidated identity");
        assert!(!restarted.credentials.product_session_active(), "the revoked commit blocks the remaining stored session");
        let mut restarted_port = DesktopAccountPort::new(restarted, &startup);
        let _ = restarted_port.poll();
        assert!(!restarted_port.view().signed_in);
        assert!(restarted_port.view().sign_out_recovery, "the kept marker offers cleanup recovery");
        let mut h = Harness::new();
        h.app.install_budget(desktop_budget());
        h.app.account = State::with_port(Box::new(restarted_port));
        local_box_succeeds(&mut h.app);
    }

    #[test]
    fn late_active_check_from_before_another_process_switches_account_is_not_adopted() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        let (old_binding, _old_generation) =
            login_in_another_process(&store, &scratch, ACCOUNT, "product_session_old_0000000000", "refresh_old_0001", Some(EMAIL));
        let mut port = old_signed_in_port(&store, &scratch, ScriptedProduct::new(ProductReply::Active), Box::new(NoRefresh));
        start_check_and_wait_for_worker(&mut port);
        let (new_binding, new_generation) =
            login_in_another_process(&store, &scratch, OTHER_ACCOUNT, "product_session_new_0000000000", "refresh_new_0001", Some("other@example.com"));
        assert_ne!(new_binding, old_binding);
        let _ = port.poll();
        assert!(!port.view().signed_in, "a late reply for the old account cannot present a signed-in identity: {:?}", port.view());
        assert!(port.view().account_label.is_none(), "old window presents no stale or foreign identity: {:?}", port.view());
        assert_eq!(port.runtime.credentials.bound_identity(), Some((OTHER_ACCOUNT.to_owned(), new_binding.clone())));
        assert_current_login(&store, OTHER_ACCOUNT, &new_binding, new_generation, Some("other@example.com"), "product_session_new_0000000000");
        use_local_cad(port);
    }

    #[test]
    fn late_active_check_from_the_old_same_account_generation_is_not_adopted() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        let (old_binding, old_generation) =
            login_in_another_process(&store, &scratch, ACCOUNT, "product_session_old_0000000000", "refresh_old_0001", Some(EMAIL));
        let mut port = old_signed_in_port(&store, &scratch, ScriptedProduct::new(ProductReply::Active), Box::new(NoRefresh));
        start_check_and_wait_for_worker(&mut port);
        let (new_binding, new_generation) =
            login_in_another_process(&store, &scratch, ACCOUNT, "product_session_new_0000000000", "refresh_new_0001", Some("new@example.com"));
        assert_ne!(new_binding, old_binding);
        assert!(new_generation > old_generation, "a new login advances the same account's generation");
        let _ = port.poll();
        assert!(!port.view().signed_in, "a reply from the superseded generation cannot sign this window in: {:?}", port.view());
        assert!(port.view().account_email.is_none(), "the old generation's display data is not shown: {:?}", port.view());
        assert_eq!(port.runtime.credentials.bound_identity(), Some((ACCOUNT.to_owned(), new_binding.clone())));
        assert_current_login(&store, ACCOUNT, &new_binding, new_generation, Some("new@example.com"), "product_session_new_0000000000");
        use_local_cad(port);
    }

    #[test]
    fn late_signed_out_check_from_before_another_process_login_does_not_clear_the_new_session() {
        for (label, account, email) in [("another account", OTHER_ACCOUNT, "other@example.com"), ("same account", ACCOUNT, "new@example.com")] {
            let store = MemStore::default();
            let scratch = Scratch::new();
            let (old_binding, old_generation) =
                login_in_another_process(&store, &scratch, ACCOUNT, "product_session_old_0000000000", "refresh_old_0001", Some(EMAIL));
            let mut port = old_signed_in_port(&store, &scratch, ScriptedProduct::new(ProductReply::Active), Box::new(NoRefresh));
            let peer_identity = lifecycle(&config(), &store, &scratch.0, ScriptedProduct::new(ProductReply::Active));
            peer_identity.sign_out().unwrap();
            start_check_and_wait_for_worker(&mut port);
            let (new_binding, new_generation) =
                login_in_another_process(&store, &scratch, account, "product_session_new_0000000000", "refresh_new_0001", Some(email));
            assert_ne!(new_binding, old_binding);
            if account == ACCOUNT {
                assert!(new_generation > old_generation, "{label}: a new login advances the same account's generation");
            }
            let _ = port.poll();
            wait_for_cleanup(&mut port);
            assert!(!port.view().signed_in, "{label}: a stale signed-out result cannot sign the old window out into a new session: {:?}", port.view());
            assert!(port.view().account_label.is_none(), "{label}: old window presents no stale or foreign identity: {:?}", port.view());
            assert_current_login(&store, account, &new_binding, new_generation, Some(email), "product_session_new_0000000000");
            use_local_cad(port);
        }
    }

    #[test]
    fn normal_refresh_still_signs_in_with_a_consistent_local_credential_binding() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        let (binding, generation) =
            login_in_another_process(&store, &scratch, ACCOUNT, "product_session_old_0000000000", "refresh_old_0001", Some(EMAIL));
        let product = ScriptedProduct::scripted(vec![ProductReply::AuthRequired, ProductReply::Active]);
        let refresh = ScriptedRefresh::rotating();
        let runtime = runtime_with_refresh(&store, &scratch, product.clone(), Box::new(refresh.clone()));
        let startup = runtime.startup();
        assert!(startup.pending_restore);
        let mut port = DesktopAccountPort::new(runtime, &startup);
        wait_until(&mut port, "refreshed restore", |port| port.view().signed_in && port.view().account_email.as_deref() == Some(EMAIL));
        assert_eq!(refresh.calls.load(Ordering::SeqCst), 1);
        assert_eq!(product.requests().len(), 2, "one rejected old bearer and one verified rotated bearer");
        let status = port.runtime.identity.as_ref().unwrap().status();
        assert!(
            matches!(&status, IdentityStatus::Active { account_id, login_generation, token_generation, email, .. }
                if account_id == ACCOUNT && *login_generation == generation && *token_generation == 2 && email.as_deref() == Some(EMAIL)),
            "{status:?}"
        );
        assert_eq!(port.runtime.credentials.bound_identity(), Some((ACCOUNT.to_owned(), binding)));
        let values = store.values();
        assert!(values.iter().any(|value| value == "rotated_refresh_token"), "the rotated refresh token is persisted: {values:?}");
        assert!(values.iter().all(|value| value != "refresh_old_0001"), "the spent refresh token is gone: {values:?}");
        use_local_cad(port);
    }

    #[test]
    fn shutdown_bounds_a_slow_verification_and_cancels_a_late_refresh() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        let product = ScriptedProduct::scripted(vec![ProductReply::Active, ProductReply::AuthRequired]);
        let (entered, release) = product.gate_on_request(1);
        let refresh = ScriptedRefresh::rotating();
        let (binding, _) =
            login_in_another_process(&store, &scratch, ACCOUNT, "product_session_old_0000000000", "refresh_old_0001", Some(EMAIL));
        let clock = TestIdentityClock::default();
        let mut port = clocked_signed_in_port(&store, &scratch, product.clone(), Box::new(refresh.clone()), &clock);
        clock.advance(IDENTITY_POLL_INTERVAL);
        port.refresh_status().unwrap();
        entered.recv_timeout(Duration::from_secs(5)).expect("slow verification request reached the transport");
        let started = Instant::now();
        let (done_tx, done_rx) = mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                port.shutdown();
                let _ = done_tx.send(());
            });
            let received = done_rx.recv_timeout(Duration::from_secs(8));
            let elapsed = started.elapsed();
            let _ = release.send(());
            assert!(received.is_ok(), "slow identity verification held shutdown beyond the exit budget: {elapsed:?}");
            assert!(elapsed >= Duration::from_secs(5), "shutdown did not wait its bounded budget for the current verification: {elapsed:?}");
            assert!(elapsed < Duration::from_secs(8), "shutdown exceeded its bounded exit deadline: {elapsed:?}");
        });
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(refresh.calls.load(Ordering::SeqCst), 0, "a late rejected verification cannot start a refresh after shutdown");
        assert_eq!(product.requests().len(), 2, "the canceled check performed no later identity request");
        assert_eq!(port.runtime.credentials.bound_identity(), Some((ACCOUNT.to_owned(), binding)), "the old session binding remains");
        assert_eq!(
            store.entries.lock().unwrap().get(&identity_refresh_key()).map(String::as_str),
            Some("refresh_old_0001"),
            "no late refresh token was written after exit"
        );
    }

    #[test]
    fn shutdown_bounds_a_slow_login_transport_and_a_late_success_cannot_persist() {
        let (device, release) = ScriptedDevice::blocked_success();
        let probe = device.clone();
        let (runner, _attempts) = device_runner(vec![device], ExchangeReply::Accept);
        let (mut port, _browser, _scratch) = desktop_port(runner);
        port.sign_in().unwrap();
        wait_until(&mut port, "blocked provider poll", |_| probe.calls() >= 2);
        let started = Instant::now();
        let (done_tx, done_rx) = mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                port.shutdown();
                let _ = done_tx.send(());
            });
            let received = done_rx.recv_timeout(Duration::from_secs(8));
            let elapsed = started.elapsed();
            let _ = release.send(());
            assert!(received.is_ok(), "slow sign-in transport held shutdown beyond the exit budget: {elapsed:?}");
            assert!(elapsed >= Duration::from_secs(5), "shutdown did not bound its wait for the slow sign-in worker: {elapsed:?}");
            assert!(elapsed < Duration::from_secs(8), "shutdown exceeded its bounded exit deadline: {elapsed:?}");
        });
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(probe.calls(), 2, "the canceled sign-in sent no further provider request");
        assert!(!port.runtime.credentials.product_session_active(), "a late sign-in success cannot persist after shutdown");
        assert!(port.runtime.credentials.provider_account().is_none());
        assert!(port.runtime.credentials.bound_account().is_none());
        assert!(!port.view().signed_in);
    }

    #[test]
    fn shutdown_waits_for_an_in_flight_rotation_and_defers_replacement_verification() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        let product = ScriptedProduct::scripted(vec![ProductReply::Active, ProductReply::AuthRequired, ProductReply::Active]);
        let (refresh, entered, release) = GatedRefresh::new();
        let (binding, _) =
            login_in_another_process(&store, &scratch, ACCOUNT, "product_session_old_0000000000", "refresh_old_0001", Some(EMAIL));
        let clock = TestIdentityClock::default();
        let mut port = clocked_signed_in_port(&store, &scratch, product.clone(), Box::new(refresh.clone()), &clock);
        clock.advance(IDENTITY_POLL_INTERVAL);
        port.refresh_status().unwrap();
        entered.recv_timeout(Duration::from_secs(5)).expect("in-flight refresh reached the transport");
        let (done_tx, done_rx) = mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                port.shutdown();
                let _ = done_tx.send(());
            });
            std::thread::sleep(Duration::from_millis(50));
            assert!(done_rx.try_recv().is_err(), "shutdown returned before the in-flight refresh settled");
            let _ = release.send(());
            done_rx
                .recv_timeout(Duration::from_secs(5))
                .expect("shutdown returned only after the in-flight rotation persisted");
        });
        assert_eq!(refresh.calls.load(Ordering::SeqCst), 1);
        assert_eq!(product.requests().len(), 2, "shutdown must defer replacement verification");
        let values = store.values();
        assert!(
            values.iter().any(|value| value == "late_refresh_token"),
            "the in-flight rotated refresh token was persisted: {values:?}"
        );
        assert_eq!(port.runtime.credentials.bound_identity(), Some((ACCOUNT.to_owned(), binding)));
    }

    #[test]
    fn shutdown_waits_for_a_blocked_login_promotion_and_accepts_its_commit() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        let runtime = make_runtime(&store, &scratch, ScriptedProduct::new(ProductReply::Active));
        let (mut port, _attempts, _browser) = port_with(runtime, ExchangeReply::Accept);
        let mut entries = Some(store.entries.lock().unwrap());
        port.sign_in().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while port.persist_gate.try_lock().is_ok() {
            assert!(Instant::now() < deadline, "sign-in did not reach the promotion gate");
            std::thread::sleep(Duration::from_millis(5));
        }
        let (done_tx, done_rx) = mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                port.shutdown();
                let _ = done_tx.send(());
            });
            std::thread::sleep(Duration::from_millis(50));
            assert!(done_rx.try_recv().is_err(), "shutdown invalidated the attempt before the active promotion finished");
            drop(entries.take());
            done_rx
                .recv_timeout(Duration::from_secs(5))
                .expect("shutdown returned after the serialized promotion committed");
        });
        assert!(port.runtime.credentials.product_session_active(), "the promotion that won the gate committed");
        assert_eq!(port.runtime.credentials.bound_account().as_deref(), Some(ACCOUNT));
    }

    #[test]
    fn shutdown_waits_for_sign_out_cleanup_and_leaves_no_active_barrier() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        let (binding, _) =
            login_in_another_process(&store, &scratch, ACCOUNT, "product_session_old_0000000000", "refresh_old_0001", Some(EMAIL));
        let mut port = old_signed_in_port(&store, &scratch, ScriptedProduct::new(ProductReply::Active), Box::new(NoRefresh));
        assert_eq!(port.runtime.credentials.bound_identity(), Some((ACCOUNT.to_owned(), binding)));
        let mut entries = Some(store.entries.lock().unwrap());
        port.sign_out().unwrap();
        let (done_tx, done_rx) = mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                port.shutdown();
                let _ = done_tx.send(());
            });
            std::thread::sleep(Duration::from_millis(50));
            assert!(done_rx.try_recv().is_err(), "shutdown returned before the sign-out cleanup finished");
            drop(entries.take());
            done_rx
                .recv_timeout(Duration::from_secs(5))
                .expect("shutdown returned after cleanup completed");
        });
        assert!(port.cleanup.lock().unwrap().pending.is_none());
        assert!(port.cleanup.lock().unwrap().error.is_none());
        assert!(!port.runtime.credentials.is_revoked(), "completed cleanup lifted the in-process barrier");
        assert!(port.runtime.credentials.bound_identity().is_none());
        assert_eq!(port.take_lifecycle_event(), Some(LifecycleEvent::SignedOut));
    }

    #[test]
    fn persistent_storage_failures_exit_the_verified_view_at_the_failure_limit_and_recovery_resets_it() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        let (binding, _) =
            login_in_another_process(&store, &scratch, ACCOUNT, "product_session_old_0000000000", "refresh_old_0001", Some(EMAIL));
        let clock = TestIdentityClock::default();
        let mut port = clocked_signed_in_port(&store, &scratch, ScriptedProduct::new(ProductReply::Active), Box::new(NoRefresh), &clock);
        store.fail_get(Some(&identity_commit_key()));
        for attempt in 1..RESTORE_MAX_FAILURES {
            run_identity_check(&mut port, &clock);
            assert!(port.view().signed_in, "storage failure {attempt} of {RESTORE_MAX_FAILURES} keeps the verified view: {:?}", port.view());
            assert_eq!(port.check_failures, attempt);
            assert!(port.check_started.is_some(), "one continuous failure window is tracked");
            assert_eq!(port.runtime.credentials.bound_identity(), Some((ACCOUNT.to_owned(), binding.clone())));
            assert!(port.take_lifecycle_event().is_none());
        }
        run_identity_check(&mut port, &clock);
        assert!(!port.view().signed_in, "continuous storage failures must exit the verified view at the limit: {:?}", port.view());
        assert_eq!(port.view().sign_in_state, SignInState::Recovering);
        assert_eq!(port.view().account_label.as_deref(), Some(ACCOUNT), "the recoverable account label stays");
        assert_eq!(port.runtime.credentials.bound_identity(), Some((ACCOUNT.to_owned(), binding.clone())), "the identity stays recoverable");
        assert!(port.runtime.credentials.product_session_active());
        assert!(!port.runtime.credentials.is_revoked(), "an unconfirmed sign-in is not revoked");
        assert!(port.take_lifecycle_event().is_none(), "an unconfirmed sign-in is not a sign-out");
        assert_eq!(store.entries.lock().unwrap().get("auth/product_session").map(String::as_str), Some("product_session_old_0000000000"));

        store.fail_get(None);
        run_identity_check(&mut port, &clock);
        assert!(port.view().signed_in, "the kept identity confirms again when storage recovers: {:?}", port.view());
        assert_eq!(port.check_failures, 0, "a confirmed check resets the consecutive failure count");
        assert!(port.check_started.is_none(), "a confirmed check resets the failure window");

        store.fail_get(Some(&identity_commit_key()));
        for attempt in 1..RESTORE_MAX_FAILURES {
            run_identity_check(&mut port, &clock);
            assert!(port.view().signed_in, "after recovery, failure {attempt} within the fresh window keeps the view: {:?}", port.view());
        }
        store.fail_get(None);
        run_identity_check(&mut port, &clock);
        assert!(port.view().signed_in);
        use_local_cad(port);
    }

    #[test]
    fn persistent_unavailability_past_the_time_budget_exits_the_verified_view_without_waiting_for_another_reply() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        let (binding, _) =
            login_in_another_process(&store, &scratch, ACCOUNT, "product_session_old_0000000000", "refresh_old_0001", Some(EMAIL));
        let product = ScriptedProduct::scripted(vec![ProductReply::Active, ProductReply::Unavailable, ProductReply::Active]);
        let clock = TestIdentityClock::default();
        let mut port = clocked_signed_in_port(&store, &scratch, product, Box::new(NoRefresh), &clock);
        run_identity_check(&mut port, &clock);
        assert!(port.view().signed_in, "a single transient unavailability keeps the verified view: {:?}", port.view());
        assert_eq!(port.check_failures, 1);
        assert!(port.check_started.is_some());

        // A controlled monotonic instant ages the failure window past its deadline; no second
        // worker reply is needed for the window thread to stop presenting a verified view.
        let aged = Instant::now()
            .checked_sub(RESTORE_BUDGET + Duration::from_millis(1))
            .expect("the test process is older than the budget");
        port.check_started = Some(aged);
        port.next_check = Instant::now() + IDENTITY_POLL_INTERVAL;
        let _ = port.poll();
        assert!(!port.view().signed_in, "the time budget exits the verified view without another reply: {:?}", port.view());
        assert_eq!(port.view().sign_in_state, SignInState::Recovering);
        assert_eq!(port.view().account_label.as_deref(), Some(ACCOUNT), "the recoverable account label stays");
        assert_eq!(port.runtime.credentials.bound_identity(), Some((ACCOUNT.to_owned(), binding.clone())), "the identity stays recoverable");
        assert!(port.runtime.credentials.product_session_active());
        assert!(!port.runtime.credentials.is_revoked());
        assert!(port.take_lifecycle_event().is_none(), "an unconfirmed sign-in is not a sign-out");

        run_identity_check(&mut port, &clock);
        assert!(port.view().signed_in, "the same identity confirms again after the budget exits the view: {:?}", port.view());
        assert_eq!(port.check_failures, 0);
        assert!(port.check_started.is_none());
        use_local_cad(port);
    }

    #[test]
    fn transient_unavailability_recovers_and_resets_the_consecutive_failure_count() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        let (binding, _) =
            login_in_another_process(&store, &scratch, ACCOUNT, "product_session_old_0000000000", "refresh_old_0001", Some(EMAIL));
        let product = ScriptedProduct::scripted(vec![
            ProductReply::Active,
            ProductReply::Unavailable,
            ProductReply::Active,
            ProductReply::Unavailable,
            ProductReply::Unavailable,
            ProductReply::Active,
        ]);
        let clock = TestIdentityClock::default();
        let mut port = clocked_signed_in_port(&store, &scratch, product, Box::new(NoRefresh), &clock);
        run_identity_check(&mut port, &clock);
        assert!(port.view().signed_in);
        assert_eq!(port.check_failures, 1);
        run_identity_check(&mut port, &clock);
        assert!(port.view().signed_in, "a short transient failure recovers on the next check: {:?}", port.view());
        assert_eq!(port.check_failures, 0, "recovery resets the failure count");
        assert!(port.check_started.is_none(), "recovery resets the failure window");
        run_identity_check(&mut port, &clock);
        assert!(port.view().signed_in);
        assert_eq!(port.check_failures, 1);
        run_identity_check(&mut port, &clock);
        assert!(port.view().signed_in);
        assert_eq!(port.check_failures, 2);
        run_identity_check(&mut port, &clock);
        assert!(port.view().signed_in, "a second recovery resets the consecutive count: {:?}", port.view());
        assert_eq!(port.check_failures, 0);
        assert!(port.check_started.is_none());
        assert_eq!(port.runtime.credentials.bound_identity(), Some((ACCOUNT.to_owned(), binding)));
        use_local_cad(port);
    }

    #[test]
    fn logout_marker_write_failure_is_visible_and_restart_does_not_restore_identity() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        let product = ScriptedProduct::new(ProductReply::Active);
        let runtime = make_runtime(&store, &scratch, product.clone());
        let (mut port, _attempts, _browser) = port_with(runtime, ExchangeReply::Accept);
        port.sign_in().unwrap();
        wait_until(&mut port, "first sign in", |port| port.view().signed_in);
        store.fail_set(Some("auth/logout_pending"));
        port.sign_out().unwrap();
        wait_for_cleanup(&mut port);
        wait_until(&mut port, "failed marker write", |port| !port.view().sign_out_pending && port.view().sign_out_error.is_some());
        assert_eq!(port.view().sign_out_error, Some(RefusalCode::AuthUnavailable));
        assert!(!port.view().signed_in);
        assert!(!port.view().sign_in_visible, "failed cleanup stays fail-closed");
        assert!(port.runtime.credentials.is_revoked());
        assert!(store.entries.lock().unwrap().get("auth/product_session").is_some(), "the failed cleanup did not delete stored credentials");
        assert!(store.entries.lock().unwrap().get("auth/logout_pending").is_none(), "the marker write failed as configured");
        assert_eq!(port.runtime.identity.as_ref().unwrap().status(), IdentityStatus::SignedOut);
        let mut h = Harness::new();
        h.app.install_budget(desktop_budget());
        h.app.account = State::with_port(Box::new(port));
        local_box_succeeds(&mut h.app);

        let restarted = make_runtime(&store, &scratch, product);
        let startup = restarted.startup();
        assert!(!startup.pending_restore, "the identity barrier prevents restore even when the product marker write failed");
        assert!(!matches!(startup.status, Some(IdentityStatus::Active { .. })));
        let mut restarted_port = DesktopAccountPort::new(restarted, &startup);
        let _ = restarted_port.poll();
        assert!(!restarted_port.view().signed_in);
        let mut h = Harness::new();
        h.app.install_budget(desktop_budget());
        h.app.account = State::with_port(Box::new(restarted_port));
        local_box_succeeds(&mut h.app);
    }

    #[test]
    fn unreadable_sign_out_marker_stays_closed_and_keeps_local_cad_usable() {
        let store = MemStore::default();
        let scratch = Scratch::new();
        seed_identity(&store, &scratch, Some(EMAIL));
        store.fail_get(Some("auth/logout_pending"));
        let product = ScriptedProduct::new(ProductReply::Active);
        let runtime = make_runtime(&store, &scratch, product);
        let startup = runtime.startup();
        assert_eq!(startup.logout, StartupLogout::Unreadable);
        assert!(!startup.pending_restore, "an unreadable sign-out marker never offers a restore");
        let mut port = DesktopAccountPort::new(runtime, &startup);
        assert_eq!(port.view().sign_in_state, SignInState::StorageUnavailable, "unreadable storage is visibly unavailable");
        assert!(!port.view().signed_in);
        assert!(!port.view().sign_in_visible);
        assert!(!port.view().sign_out_recovery);
        let before = store.values();
        assert_eq!(port.sign_out().unwrap_err().code, RefusalCode::AuthUnavailable);
        assert!(port.sign_in().is_err(), "unreadable storage refuses sign-in without a write");
        assert!(!port.runtime.credentials.is_revoked());
        assert_eq!(store.values(), before, "a refused sign-in or sign-out must not mutate storage");
        let mut h = Harness::new();
        h.app.install_budget(desktop_budget());
        h.app.account = State::with_port(Box::new(port));
        local_box_succeeds(&mut h.app);
    }

}
