//! The Intcad product account and available-credit UI.
//!
//! The UI reads an [`AccountView`] snapshot and calls an injected [`AccountPort`] only on an
//! explicit user action. It never opens a keyring, HTTP client or account service, and no port
//! is installed by default, so the home page and title bar stay unchanged until the desktop
//! composition root injects one (Task 11). The browser build stays anonymous and offline: it
//! either has no port or the [`UnavailableAccount`] fallback, which offers no login or credits.

mod panel;

#[cfg(test)]
pub(crate) mod tests;

use intcad_entitlement::{AccountService, AuthenticatedHostScope, MonotonicClock, Refusal, RefusalCode};
use web_time::Instant;

pub use panel::{PromptContext, show_product_prompt};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use panel::has_product_prompt;
pub(crate) use panel::{
    account_button, account_button_width, account_entry_shown, account_panel_open, close_account_panel,
    request_account_panel, take_prompt_focus_return,
};
// The Assistant page, on desktop only, says a refusal when it shows it (#122).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use panel::refusal_id;

/// A point in time for a device-code login, in seconds since the Unix epoch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(pub u64);

/// The time left for a device code as `m:ss`, clamped to `"0:00"` at or after expiry. The waiting
/// panel shows it beside the code so the person knows how long the comparison stays valid.
pub fn countdown(expires_at: Timestamp, now_unix: u64) -> String {
    let remaining = expires_at.0.saturating_sub(now_unix);
    format!("{}:{:02}", remaining / 60, remaining % 60)
}

/// An explicit account action. Rendering only enqueues it; [`State::process_actions`] calls the
/// port outside a frame. Task 11's runtime must keep networking asynchronous and call the processing
/// step from its own loop, never from a paint pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    RefreshStatus,
    SignIn,
    /// Start a sign-in and remember one browser intent for this attempt. Only a trusted platform
    /// activation may ask for this; a scenario or synthetic press starts a plain [`Action::SignIn`].
    SignInWithBrowser { pressed_at: Instant },
    /// Retry a failed or expired attempt. Only the account panel's **Try again** asks for this,
    /// so the host may carry a switch attempt's revoked account context into the retry. Only a
    /// trusted platform activation carries a press time.
    RetrySignIn { pressed_at: Option<Instant> },
    /// Open the system browser at the current verification address. A trusted press's one-time
    /// intent opens this page automatically when the code arrives; this action is the person's
    /// explicit **Open page again** / **Open sign-in page** press and keeps the trusted-click gate.
    OpenSignInBrowser,
    CancelSignIn,
    SignOut,
    /// Revoke the signed-in account and start a new sign-in in the same press, without carrying a
    /// browser intent. Used for a press that is not a trusted platform activation.
    SwitchAccount,
    /// Revoke the signed-in account and start a new sign-in that may open its verified page when
    /// the code arrives. Only a trusted platform activation may ask for this.
    SwitchAccountWithBrowser { pressed_at: Instant },
    /// The account panel became visible; the host may refresh a stale credit snapshot.
    PanelOpened,
    /// The person explicitly asked for fresh credits.
    RefreshCredits,
}

/// Where an explicit desktop sign-in stands. The host fills this from its own worker; rendering
/// only reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SignInState {
    #[default]
    Idle,
    Starting,
    Waiting,
    Expired,
    Failed,
    Recovering,
    PendingVerification,
    /// Automatic checks stopped. The saved identity is retained for an explicit retry.
    RecoveryFailed,
    IdentityExpired,
    /// Configured desktop account storage is inaccessible. Explain it without offering actions.
    StorageUnavailable,
}

impl SignInState {
    /// A worker is starting or polling: one gesture is still in progress.
    pub fn pending(self) -> bool {
        matches!(self, Self::Starting | Self::Waiting)
    }

    /// A persisted identity is being checked, not an explicit device-code attempt.
    pub fn recovering(self) -> bool {
        matches!(self, Self::Recovering | Self::PendingVerification)
    }
}

/// A host event that ends the authority of the account session that admitted controlled work.
///
/// The app clears commit authority and invalidates queued admissions before a new session can run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifecycleEvent {
    SignedOut,
    AccountSwitched,
    SignInRefused,
}

/// The host's one-time handover for a verified session.
pub type CommitAuthority = (AuthenticatedHostScope, Box<dyn AccountService + Send>, Box<dyn MonotonicClock + Send>);

/// Guidance for deleting an account by hand: where to ask and the steps to follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeleteAccountGuide {
    pub help_url: &'static str,
    pub steps: &'static [&'static str],
}

/// A started device-code login, shown by a terminal or the host.
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceCode {
    pub user_code: String,
    /// The provider's base HTTPS address, used for manual sign-in.
    pub verification_uri: String,
    /// The code-carrying address, preferred only when launching the browser.
    pub verification_uri_complete: Option<String>,
    pub expires_at: Timestamp,
}

impl std::fmt::Debug for DeviceCode {
    /// Print no user code or verification addresses.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DeviceCode")
            .field("user_code", &"<redacted>")
            .field("verification_uri", &"<redacted>")
            .field("code_in_page", &self.verification_uri_complete.is_some())
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// An own-model (bring-your-own-provider) sign-in, kept apart from the Intcad product account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnModelView {
    pub provider: String,
    pub signed_in: bool,
    pub label: Option<String>,
}

/// What the account UI shows. Only a host-composed [`AccountPort`] makes these values.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountView {
    pub signed_in: bool,
    /// Show the explicit sign-in action; false without account support or during unconfirmed cleanup.
    pub sign_in_visible: bool,
    /// Where an explicit desktop sign-in stands. It is idle unless the host started one.
    pub sign_in_state: SignInState,
    /// The provider's code and verification address while a login waits for the person.
    pub sign_in_prompt: Option<DeviceCode>,
    /// A challenge was received for this attempt, even if a terminal state retired it.
    pub sign_in_challenge_received: bool,
    /// The browser was opened for this attempt, automatically or by the person. The waiting
    /// panel then offers **Open page again** instead of **Open sign-in page**.
    pub sign_in_browser_opened: bool,
    /// This attempt started from **Switch account** and has not finished yet. The waiting panel
    /// then says to sign out on the page if it returns the same account.
    pub switch_account_pending: bool,
    /// The completed attempt returned the account that was just revoked. Task 14 renders
    /// **Still signed in as …** from this flag.
    pub same_account_returned: bool,
    /// The stable reason a sign-in failed, if it did.
    pub sign_in_error: Option<RefusalCode>,
    /// A sign-out's durable marker/delete is still running; authority is already gone in process.
    pub sign_out_pending: bool,
    /// A readable durable sign-out marker from a previous process remains. The UI offers a
    /// recovery action to finish the cleanup; no prior identity or authority is restored.
    pub sign_out_recovery: bool,
    /// The latest sign-out cleanup failed. The process stays fail-closed until a retry confirms it.
    pub sign_out_error: Option<RefusalCode>,
    pub account_label: Option<String>,
    /// The provider display email from the identity record; `None` when unknown. It is display
    /// data only: never log it, and [`AccountView`]'s `Debug` prints only whether one is known.
    pub account_email: Option<String>,
    /// Credits a new billed operation may use; `None` when not known.
    pub available: Option<u64>,
    /// Credits held for operations still settling.
    pub held: u64,
    /// Held credits are still settling; say so beside the available amount.
    pub settling: bool,
    /// When the last credit snapshot was taken, in seconds since the Unix epoch; `None` before
    /// the first snapshot.
    pub credits_at: Option<Timestamp>,
    /// The last credit snapshot could not be refreshed; show it as not updated.
    pub credits_stale: bool,
    /// A credit refresh is due or running, so a bounded repaint is scheduled.
    pub credits_refreshing: bool,
    /// Plain chat may run (an online, authorized session and an available model).
    pub chat_available: bool,
    /// Why billed tools are refused now, if they are.
    pub tool_blocked: Option<RefusalCode>,
    /// The own-model label, displayed separately from the product account.
    pub own_model_label: Option<String>,
    /// The secure store refused a request and account credentials are closed until Intcad is
    /// restarted. Retrying inside this run cannot help.
    pub storage_refused: bool,
}

impl std::fmt::Debug for AccountView {
    /// The display email is person data: print only whether one is known, never its value.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AccountView")
            .field("signed_in", &self.signed_in)
            .field("sign_in_visible", &self.sign_in_visible)
            .field("sign_in_state", &self.sign_in_state)
            .field("sign_in_prompt", &self.sign_in_prompt)
            .field("sign_in_challenge_received", &self.sign_in_challenge_received)
            .field("sign_in_browser_opened", &self.sign_in_browser_opened)
            .field("switch_account_pending", &self.switch_account_pending)
            .field("same_account_returned", &self.same_account_returned)
            .field("sign_in_error", &self.sign_in_error)
            .field("sign_out_pending", &self.sign_out_pending)
            .field("sign_out_recovery", &self.sign_out_recovery)
            .field("sign_out_error", &self.sign_out_error)
            .field("account_label", &self.account_label)
            .field("account_email", &self.account_email.as_ref().map(|_| "<redacted>"))
            .field("available", &self.available)
            .field("held", &self.held)
            .field("settling", &self.settling)
            .field("credits_at", &self.credits_at)
            .field("credits_stale", &self.credits_stale)
            .field("credits_refreshing", &self.credits_refreshing)
            .field("chat_available", &self.chat_available)
            .field("tool_blocked", &self.tool_blocked)
            .field("own_model_label", &self.own_model_label)
            .field("storage_refused", &self.storage_refused)
            .finish()
    }
}

impl AccountView {
    /// Signed out: offer the explicit sign-in action and show no quota.
    pub fn signed_out() -> Self {
        Self {
            signed_in: false,
            sign_in_visible: true,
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
            account_label: None,
            account_email: None,
            available: None,
            held: 0,
            settling: false,
            credits_at: None,
            credits_stale: false,
            credits_refreshing: false,
            chat_available: false,
            tool_blocked: Some(RefusalCode::AuthRequired),
            own_model_label: None,
            storage_refused: false,
        }
    }

    /// No account support in this build: no login, no credits.
    pub fn unavailable() -> Self {
        Self {
            signed_in: false,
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
            account_label: None,
            account_email: None,
            available: None,
            held: 0,
            settling: false,
            credits_at: None,
            credits_stale: false,
            credits_refreshing: false,
            chat_available: false,
            tool_blocked: Some(RefusalCode::AuthUnavailable),
            own_model_label: None,
            storage_refused: false,
        }
    }

    /// A new billed operation has no credits right now.
    pub fn no_credits(&self) -> bool {
        self.available == Some(0) || matches!(self.tool_blocked, Some(RefusalCode::CreditsExhausted))
    }

    /// This build offers a product sign-in and the person is not signed in yet. Contextual
    /// product prompts read this instead of matching refusal text from a paid action.
    pub fn product_sign_in_required(&self) -> bool {
        !self.signed_in && self.sign_in_visible && !self.sign_out_pending && !self.sign_out_recovery && self.sign_out_error.is_none()
    }
}

/// The only seam between the account UI and the host.
///
/// Task 11 implements it. Methods are snapshots or explicit actions and must not block the
/// window thread; network and keyring work belongs to the host, never to the render path. No
/// method accepts an account, origin or trust flag from the caller.
pub trait AccountPort: Send + Sync {
    fn control_admitted(
        &mut self,
        _scope: &intcad_entitlement::AuthenticatedHostScope,
        _operation: &intcad_entitlement::OperationId,
        _grant: &intcad_entitlement::Grant,
    ) {
    }

    fn control_finished(&mut self, _operation: &intcad_entitlement::OperationId) {}

    fn renewed_control_cutoff(
        &self,
        _scope: &intcad_entitlement::AuthenticatedHostScope,
        _operation: &intcad_entitlement::OperationId,
        _grant: &intcad_entitlement::Grant,
    ) -> Option<intcad_entitlement::MonotonicInstant> {
        None
    }

    fn renewal_refusal(
        &self,
        _scope: &intcad_entitlement::AuthenticatedHostScope,
        _operation: &intcad_entitlement::OperationId,
    ) -> Option<RefusalCode> {
        None
    }

    fn view(&self) -> AccountView;
    fn refresh_status(&mut self) -> Result<AccountView, Refusal>;
    fn sign_in(&mut self) -> Result<(), Refusal>;
    /// Start a sign-in and open its verified page once the provider code arrives. The caller has
    /// checked that the press was a trusted platform activation. Default: no browser of its own,
    /// so a port without one behaves like [`AccountPort::sign_in`].
    fn sign_in_with_browser(&mut self, _pressed_at: Instant) -> Result<(), Refusal> {
        self.sign_in()
    }
    /// Retry a failed or expired attempt from the account panel. Only this call may carry a
    /// switch attempt's revoked account context; only a trusted activation carries a press time.
    /// Default: the corresponding fresh start.
    fn retry_sign_in(&mut self, pressed_at: Option<Instant>) -> Result<(), Refusal> {
        match pressed_at {
            Some(pressed_at) => self.sign_in_with_browser(pressed_at),
            None => self.sign_in(),
        }
    }
    /// Open the browser at the current provider-issued verification address. Default: no browser.
    fn open_sign_in_browser(&mut self) -> Result<(), Refusal> {
        Err(Refusal::new(RefusalCode::AuthRequired, "no sign-in is waiting for a browser"))
    }
    /// Stop the current attempt. A refusal means the sign-in is already completing and could not
    /// be canceled; the caller must show that rather than imply cancellation succeeded.
    fn cancel_sign_in(&mut self) -> Result<(), Refusal> {
        Ok(())
    }
    /// Take a view the host worker produced, if it changed. Default: no worker.
    fn poll(&mut self) -> Option<AccountView> {
        None
    }
    /// After queued actions have run, spend any still-valid one-time browser intent.
    fn finish_actions(&mut self) -> Option<AccountView> {
        None
    }
    fn sign_out(&mut self) -> Result<(), Refusal>;
    fn switch_account(&mut self) -> Result<(), Refusal>;
    /// Revoke and start the switch sign-in with one browser intent. The caller has checked that
    /// the press was a trusted platform activation. Default: no browser intent.
    fn switch_account_with_browser(&mut self, _pressed_at: Instant) -> Result<(), Refusal> {
        self.switch_account()
    }
    fn delete_account_guide(&self) -> DeleteAccountGuide;
    fn begin_device_code(&self) -> Result<DeviceCode, Refusal>;
    fn own_model_view(&self) -> Option<OwnModelView>;

    /// The account panel became visible. The default has no credit surface.
    fn panel_opened(&mut self) {}

    /// The person explicitly asked for fresh credits. The default has no credit surface.
    fn refresh_credits(&mut self) {}

    /// Take the host event that ends the old session's authority, if one occurred.
    ///
    /// The default is no event, so a port that never signs out needs no extra method. The desktop
    /// composition root reports sign-out, account switch and sign-in refusal here; the app
    /// drains it before controlled dispatch, outside the paint pass.
    fn take_lifecycle_event(&mut self) -> Option<LifecycleEvent> {
        None
    }

    /// Move the verified session's authority to the app once, after polling and lifecycle
    /// handling. This only takes already-prepared state and must not perform I/O.
    fn take_commit_authority(&mut self) -> Option<CommitAuthority> {
        None
    }

    /// A bounded startup check is running or has a result awaiting adoption. The host should
    /// wake the window within a bounded interval and read again. The default has no startup work.
    fn startup_waiting(&self) -> bool {
        false
    }

    /// Wait for host cleanup that must not be lost on a normal exit. The default has no work.
    fn shutdown(&mut self) {}
}

/// Browser and other no-account fallback: no keyring, HTTP, login action or quota.
pub struct UnavailableAccount;

impl AccountPort for UnavailableAccount {
    fn view(&self) -> AccountView {
        AccountView::unavailable()
    }

    fn refresh_status(&mut self) -> Result<AccountView, Refusal> {
        Ok(AccountView::unavailable())
    }

    fn sign_in(&mut self) -> Result<(), Refusal> {
        Err(Refusal::new(RefusalCode::AuthUnavailable, "accounts are not available in this build"))
    }

    fn sign_out(&mut self) -> Result<(), Refusal> {
        Err(Refusal::new(RefusalCode::AuthUnavailable, "accounts are not available in this build"))
    }

    fn switch_account(&mut self) -> Result<(), Refusal> {
        Err(Refusal::new(RefusalCode::AuthUnavailable, "accounts are not available in this build"))
    }

    fn delete_account_guide(&self) -> DeleteAccountGuide {
        DeleteAccountGuide { help_url: "", steps: &[] }
    }

    fn begin_device_code(&self) -> Result<DeviceCode, Refusal> {
        Err(Refusal::new(RefusalCode::AuthUnavailable, "accounts are not available in this build"))
    }

    fn own_model_view(&self) -> Option<OwnModelView> {
        None
    }
}

/// The app's account UI state. No port is installed by default.
#[derive(Default)]
pub struct State {
    port: Option<Box<dyn AccountPort>>,
    view: AccountView,
    record_writer: RecordWriterAuthority,
    /// Cached at [`State::with_port`], so no frame asks the host for static guidance text.
    guide: Option<DeleteAccountGuide>,
    /// Explicit actions awaiting [`State::process_actions`] outside a frame.
    pending: Vec<Action>,
    /// A polled end-of-session event awaiting the window's lifecycle drain.
    lifecycle: Option<LifecycleEvent>,
    notice: Option<Refusal>,
    /// Sampled before the cached view is adopted on each logic tick, so a bounded startup check
    /// that finishes with the new view still requests one more wake.
    startup_waiting: bool,
    /// A completed explicit sign-in the window has not announced yet.
    signed_in_event: bool,
    /// The panel's **Signed in as …** confirmation; it lasts until the panel closes or a new
    /// attempt starts.
    confirmation: Confirmation,
    confirmation_frame: ConfirmationFrame,
}

/// The writer session that admitted a deferred ticket mutation. A successful `may_start`
/// is the start of the write transaction; revocation does not cancel a started transaction.
#[derive(Clone)]
pub(crate) struct RecordWriter(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl RecordWriter {
    pub(crate) fn may_start(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl PartialEq for RecordWriter {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Default)]
struct RecordWriterAuthority(Option<RecordWriter>);

impl RecordWriterAuthority {
    fn revoke(&mut self) {
        if let Some(writer) = self.0.take() {
            writer.0.store(false, std::sync::atomic::Ordering::SeqCst);
        }
    }
}

impl Drop for RecordWriterAuthority {
    fn drop(&mut self) {
        self.revoke();
    }
}

#[derive(Default, PartialEq, Eq)]
enum Confirmation {
    #[default]
    None,
    Pending,
    Presented,
}

#[derive(Default)]
enum ConfirmationFrame {
    #[default]
    NotShown,
    Sizing,
    Drawn,
}

impl Default for AccountView {
    /// A build with no installed port, including the browser, shows no login and no quota.
    fn default() -> Self {
        Self::unavailable()
    }
}

/// Adopt a view produced by the host. A sign-in that completes here is the one event the window
/// announces, and the panel keeps its confirmation until it closes or a new attempt starts. A
/// restored or re-verified saved sign-in, including a retry, shows no confirmation.
fn adopt_view(current: &mut AccountView, event: &mut bool, confirmation: &mut Confirmation, next: AccountView) {
    if next.signed_in && !current.signed_in && !current.sign_in_state.recovering() && current.sign_in_state != SignInState::RecoveryFailed {
        *event = true;
        *confirmation = Confirmation::Pending;
    }
    if !next.signed_in || next.sign_in_state.pending() {
        *confirmation = Confirmation::None;
    }
    *current = next;
}

/// Adopt a successful explicit action's fresh view and guidance, or keep its refusal.
fn apply(
    port: &dyn AccountPort,
    result: Result<(), Refusal>,
    view: &mut AccountView,
    guide: &mut Option<DeleteAccountGuide>,
    notice: &mut Option<Refusal>,
) {
    match result {
        Ok(()) => {
            *view = port.view();
            *guide = Some(port.delete_account_guide());
            *notice = None;
        }
        Err(refusal) => {
            // A refusal may still follow a partial host action: show the host's actual view, not
            // the stale one from before the click.
            *view = port.view();
            *guide = Some(port.delete_account_guide());
            *notice = Some(refusal);
        }
    }
}

impl State {
    /// Install the host's port; this is the composition root's only entry point.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_port(port: Box<dyn AccountPort>) -> Self {
        // Sample before the view snapshot. If the check finishes in between, the stale
        // signed-out view is still followed by a wake that adopts the completed one.
        let startup_waiting = port.startup_waiting();
        let view = port.view();
        let guide = port.delete_account_guide();
        Self {
            port: Some(port),
            view,
            record_writer: RecordWriterAuthority::default(),
            guide: Some(guide),
            pending: Vec::new(),
            lifecycle: None,
            notice: None,
            startup_waiting,
            signed_in_event: false,
            confirmation: Confirmation::None,
            confirmation_frame: ConfirmationFrame::NotShown,
        }
    }

    /// The browser stays anonymous and offline even if a desktop composition root is reused.
    #[cfg(target_arch = "wasm32")]
    pub fn with_port(port: Box<dyn AccountPort>) -> Self {
        drop(port);
        Self::default()
    }

    /// Replace the host's port, e.g. after a host restart.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_port(&mut self, port: Box<dyn AccountPort>) {
        self.record_writer.revoke();
        // Same order as `with_port`: the waiting sample belongs to the view it precedes.
        self.startup_waiting = port.startup_waiting();
        self.view = port.view();
        self.guide = Some(port.delete_account_guide());
        self.port = Some(port);
        self.pending.clear();
        self.lifecycle = None;
        self.notice = None;
        self.signed_in_event = false;
        self.confirmation = Confirmation::None;
        self.confirmation_frame = ConfirmationFrame::NotShown;
    }

    /// No web build may install an account port, even through a shared host entry point.
    #[cfg(target_arch = "wasm32")]
    pub fn set_port(&mut self, port: Box<dyn AccountPort>) {
        drop(port);
    }

    pub fn is_installed(&self) -> bool {
        self.port.is_some()
    }

    /// The cached snapshot the render path reads; it never calls the port.
    pub fn view(&self) -> &AccountView {
        &self.view
    }

    /// The cached label cannot authorize a record write while the old identity is being retired.
    pub(crate) fn record_writer_revoked(&self) -> bool {
        self.lifecycle.is_some()
            || self.view.sign_out_pending
            || self.view.sign_out_recovery
            || self.view.sign_out_error.is_some()
            || self.view.switch_account_pending
            || self.view.sign_in_state.pending()
            || self.view.sign_in_state.recovering()
            || self.pending.iter().any(|action| matches!(action, Action::SignOut | Action::SwitchAccount | Action::SwitchAccountWithBrowser { .. }))
    }

    pub(crate) fn record_writer_account(&self) -> Option<&str> {
        if !self.is_installed() || !self.view.signed_in || self.record_writer_revoked() {
            return None;
        }
        self.view.account_label.as_deref().map(str::trim).filter(|label| !label.is_empty())
    }

    pub(crate) fn record_writer(&mut self) -> Option<RecordWriter> {
        self.record_writer_account()?;
        Some(self.record_writer.0.get_or_insert_with(|| {
            RecordWriter(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)))
        }).clone())
    }

    pub fn notice(&self) -> Option<&Refusal> {
        self.notice.as_ref()
    }

    /// Enqueue an explicit action. Rendering calls this and nothing else; repeated clicks on a
    /// pending action are ignored so one gesture starts one request.
    pub fn request(&mut self, action: Action) {
        if self.port.is_none() || self.pending.iter().any(|queued| std::mem::discriminant(queued) == std::mem::discriminant(&action)) {
            return;
        }
        if matches!(action, Action::SignOut | Action::SwitchAccount | Action::SwitchAccountWithBrowser { .. }) {
            self.record_writer.revoke();
        }
        if matches!(
            action,
            Action::SignIn
                | Action::SignInWithBrowser { .. }
                | Action::RetrySignIn { .. }
                | Action::SwitchAccount
                | Action::SwitchAccountWithBrowser { .. }
        ) {
            // A new attempt replaces the confirmation of the sign-in it follows.
            self.confirmation = Confirmation::None;
        }
        self.pending.push(action);
    }

    /// The action shown as progress; the render path reads this cached value.
    pub fn pending_action(&self) -> Option<Action> {
        self.pending.first().copied()
    }

    /// Run every queued action on the port, outside a frame. Task 11 must make the network work
    /// asynchronous: this call may block the host loop, never the window thread's paint pass.
    ///
    /// The host calls this once per logic tick. It also adopts the port's cached view, so a
    /// completed, failed or retired worker becomes visible without any paint pass calling the
    /// port. A caller schedules a bounded wake while
    /// [`State::sign_in_waiting`] or [`State::startup_waiting`] says a worker is still running.
    pub fn process_actions(&mut self) {
        let writer = self.record_writer_account().map(str::to_owned);
        let actions = std::mem::take(&mut self.pending);
        let Some(port) = self.port.as_mut() else { return };
        // Poll before actions so an already-finished login cannot be opened or canceled from
        // the previous frame's prompt.
        adopt_view(
            &mut self.view,
            &mut self.signed_in_event,
            &mut self.confirmation,
            port.poll().unwrap_or_else(|| port.view()),
        );
        self.guide = Some(port.delete_account_guide());
        for action in actions {
            match action {
                Action::RefreshStatus => match port.refresh_status() {
                    Ok(view) => {
                        adopt_view(&mut self.view, &mut self.signed_in_event, &mut self.confirmation, view);
                        self.guide = Some(port.delete_account_guide());
                        self.notice = None;
                    }
                    Err(refusal) => self.notice = Some(refusal),
                },
                Action::SignIn => {
                    let result = port.sign_in();
                    apply(&**port, result, &mut self.view, &mut self.guide, &mut self.notice);
                }
                Action::SignInWithBrowser { pressed_at } => {
                    let result = port.sign_in_with_browser(pressed_at);
                    apply(&**port, result, &mut self.view, &mut self.guide, &mut self.notice);
                }
                Action::RetrySignIn { pressed_at } => {
                    let result = port.retry_sign_in(pressed_at);
                    apply(&**port, result, &mut self.view, &mut self.guide, &mut self.notice);
                }
                Action::OpenSignInBrowser => {
                    let result = port.open_sign_in_browser();
                    apply(&**port, result, &mut self.view, &mut self.guide, &mut self.notice);
                }
                Action::CancelSignIn => {
                    let result = port.cancel_sign_in();
                    apply(&**port, result, &mut self.view, &mut self.guide, &mut self.notice);
                }
                Action::SignOut => {
                    let result = port.sign_out();
                    apply(&**port, result, &mut self.view, &mut self.guide, &mut self.notice);
                }
                Action::SwitchAccount => {
                    let result = port.switch_account();
                    apply(&**port, result, &mut self.view, &mut self.guide, &mut self.notice);
                }
                Action::SwitchAccountWithBrowser { pressed_at } => {
                    let result = port.switch_account_with_browser(pressed_at);
                    apply(&**port, result, &mut self.view, &mut self.guide, &mut self.notice);
                }
                Action::PanelOpened => {
                    port.panel_opened();
                    adopt_view(
                        &mut self.view,
                        &mut self.signed_in_event,
                        &mut self.confirmation,
                        port.poll().unwrap_or_else(|| port.view()),
                    );
                    self.guide = Some(port.delete_account_guide());
                }
                Action::RefreshCredits => {
                    port.refresh_credits();
                    adopt_view(
                        &mut self.view,
                        &mut self.signed_in_event,
                        &mut self.confirmation,
                        port.poll().unwrap_or_else(|| port.view()),
                    );
                    self.guide = Some(port.delete_account_guide());
                }
            }
        }
        if let Some(view) = port.finish_actions() {
            adopt_view(&mut self.view, &mut self.signed_in_event, &mut self.confirmation, view);
        }
        if self.lifecycle.is_none() {
            self.lifecycle = port.take_lifecycle_event();
        }
        self.startup_waiting = port.startup_waiting();
        if self.record_writer_account() != writer.as_deref() {
            self.record_writer.revoke();
        }
    }

    /// A worker is still running, so the host should wake the window within a bounded interval
    /// and read its cached state again. False after success, refusal, cancellation or expiry.
    pub fn sign_in_waiting(&self) -> bool {
        self.view.sign_in_state.pending()
    }

    /// A bounded startup check (restart verification) needs another logic tick, so the host
    /// should wake the window and read again.
    pub fn startup_waiting(&self) -> bool {
        self.startup_waiting
    }

    /// Take the completed explicit sign-in once, so the host can request window attention.
    pub fn take_signed_in_event(&mut self) -> bool {
        std::mem::take(&mut self.signed_in_event)
    }

    /// Whether the signed-in panel shows its **Signed in as …** confirmation. It lasts until the
    /// panel closes or a new attempt starts.
    pub fn signed_in_confirmation(&self) -> bool {
        self.confirmation != Confirmation::None
    }

    /// Resolve the status fallback after the current UI pass knows what it presented.
    pub(crate) fn finish_confirmation_frame(&mut self) -> bool {
        match std::mem::take(&mut self.confirmation_frame) {
            ConfirmationFrame::Sizing => false,
            ConfirmationFrame::Drawn if self.signed_in_confirmation() => {
                self.confirmation = Confirmation::Presented;
                false
            }
            _ => std::mem::take(&mut self.confirmation) == Confirmation::Pending,
        }
    }

    /// Drain the host's end-of-session event after [`State::process_actions`], never from a
    /// frame. `None` means the current account session still owns any authority it admitted.
    ///
    /// The host reports the event before it finishes deleting stored credentials, so a failed
    /// delete still closes authority. Re-reading the port's view here keeps the panel truthful
    /// even when the action itself surfaced a storage refusal.
    pub fn take_lifecycle_event(&mut self) -> Option<LifecycleEvent> {
        let event = self.lifecycle.take().or_else(|| self.port.as_mut()?.take_lifecycle_event())?;
        self.record_writer.revoke();
        self.confirmation = Confirmation::None;
        if let Some(port) = self.port.as_ref() {
            self.view = port.view();
            self.guide = Some(port.delete_account_guide());
        }
        Some(event)
    }

    /// Drain the verified session's authority outside the paint pass.
    pub fn take_commit_authority(&mut self) -> Option<CommitAuthority> {
        self.port.as_mut()?.take_commit_authority()
    }

    /// Wait for the host's account cleanup on a normal exit. Called after authority is closed,
    /// never from a frame.
    pub fn shutdown(&mut self) {
        if let Some(port) = self.port.as_mut() {
            port.shutdown();
        }
    }

    pub(crate) fn renewal_refusal(
        &self,
        scope: &intcad_entitlement::AuthenticatedHostScope,
        operation: &intcad_entitlement::OperationId,
    ) -> Option<Refusal> {
        self.port.as_ref()?.renewal_refusal(scope, operation).map(|code| Refusal::new(code, "the operation's renewal was refused"))
    }

    pub(crate) fn renewed_control_cutoff(
        &self,
        scope: &intcad_entitlement::AuthenticatedHostScope,
        operation: &intcad_entitlement::OperationId,
        grant: &intcad_entitlement::Grant,
    ) -> Option<intcad_entitlement::MonotonicInstant> {
        self.port.as_ref()?.renewed_control_cutoff(scope, operation, grant)
    }

    pub(crate) fn control_admitted(
        &mut self,
        scope: &intcad_entitlement::AuthenticatedHostScope,
        operation: &intcad_entitlement::OperationId,
        grant: &intcad_entitlement::Grant,
    ) {
        if let Some(port) = self.port.as_mut() {
            port.control_admitted(scope, operation, grant);
        }
    }

    pub(crate) fn control_finished(&mut self, operation: &intcad_entitlement::OperationId) {
        if let Some(port) = self.port.as_mut() {
            port.control_finished(operation);
        }
    }

    pub fn delete_account_guide(&self) -> Option<DeleteAccountGuide> {
        self.guide
    }

    pub fn begin_device_code(&self) -> Result<DeviceCode, Refusal> {
        let Some(port) = self.port.as_ref() else {
            return Err(Refusal::new(RefusalCode::AuthUnavailable, "no account port is installed"));
        };
        port.begin_device_code()
    }

    pub fn own_model_view(&self) -> Option<OwnModelView> {
        self.port.as_ref().and_then(|port| port.own_model_view())
    }
}
