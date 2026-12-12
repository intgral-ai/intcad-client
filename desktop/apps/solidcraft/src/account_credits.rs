//! Account credits: mapping one status snapshot into the view, and the fetch schedule.
//!
//! The host fetches `/v1/status` on a worker and publishes [`CreditSnapshot`]s; this module is
//! pure policy. [`apply_credits`] maps a snapshot into an [`AccountView`], and [`CreditSchedule`]
//! decides when a fetch may start. Every schedule method takes the caller's clock; this module
//! reads no clock, starts no thread and performs no I/O.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use intcad_entitlement::{AuthenticatedHostScope, Availability, RefusalCode};
use solidcraft_ui_egui::account::{AccountView, Timestamp};

/// A Server finalize receipt bound to the authority that sent the request.
pub(crate) struct SettlementReceipt {
    pub(crate) scope: AuthenticatedHostScope,
    pub(crate) authority_generation: u64,
    pub(crate) at: Instant,
}

#[derive(Clone)]
pub(crate) struct SettlementReporter {
    sender: Sender<SettlementReceipt>,
    pub(crate) wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl SettlementReporter {
    pub(crate) fn channel() -> (Self, Receiver<SettlementReceipt>) {
        let (sender, receiver) = mpsc::channel();
        (Self { sender, wake: None }, receiver)
    }

    pub(crate) fn received(&self, scope: &AuthenticatedHostScope, authority_generation: u64, at: Instant) {
        if self.sender.send(SettlementReceipt { scope: scope.clone(), authority_generation, at }).is_ok()
            && let Some(wake) = &self.wake
        {
            wake();
        }
    }
}

/// The panel opens a fetch when the last snapshot is older than this.
pub(crate) const PANEL_STALE_AFTER: Duration = Duration::from_secs(60);
/// The least time between two fetches started by the person pressing Refresh.
pub(crate) const REFRESH_MIN_GAP: Duration = Duration::from_secs(5);
/// A settlement fetch waits this long after the last settlement answer for quiet.
pub(crate) const SETTLE_DEBOUNCE: Duration = Duration::from_secs(2);

/// One validated `/v1/status` snapshot, tagged with the login it was fetched for.
///
/// The host publishes a snapshot only while its account and login generation still match the
/// active login.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CreditSnapshot {
    pub account: String,
    pub login_generation: u64,
    pub availability: Availability,
    pub at: Timestamp,
}

/// Map one snapshot into a signed-in view.
///
/// Only a signed-in view changes; a signed-out or unavailable view is returned untouched. With no
/// snapshot the credits stay unknown (and never stale, because nothing was fetched for them yet);
/// `refreshing` is still shown so the view can say an update is coming.
pub(crate) fn apply_credits(view: AccountView, snapshot: Option<&CreditSnapshot>, stale: bool, refreshing: bool) -> AccountView {
    if !view.signed_in {
        return view;
    }
    let mut view = view;
    view.credits_refreshing = refreshing;
    let Some(snapshot) = snapshot else {
        view.available = None;
        view.held = 0;
        view.settling = false;
        view.credits_at = None;
        view.credits_stale = false;
        return view;
    };
    let availability = &snapshot.availability;
    let available = availability.available();
    view.available = Some(available);
    view.held = availability.held;
    view.settling = availability.held > 0;
    view.credits_at = Some(snapshot.at);
    view.credits_stale = stale;
    view.chat_available = availability.version_supported && availability.model_available && availability.reasons.is_empty();
    // Reasons come from the Server and win; a zero balance is held only while held credits settle.
    view.tool_blocked = match availability.reasons.first() {
        Some(reason) => Some(*reason),
        None if available == 0 && availability.held > 0 => Some(RefusalCode::CreditsHeld),
        None if available == 0 => Some(RefusalCode::CreditsExhausted),
        None => None,
    };
    view
}

/// When a credit snapshot fetch may start.
///
/// Pure policy: no clock read, no thread and no I/O. `started` and `finished` bracket one running
/// fetch; while it runs every trigger answers false, so the host never starts a second one. A
/// trigger only reports; the host calls `started` when it actually starts a fetch.
#[derive(Clone, Debug, Default)]
pub(crate) struct CreditSchedule {
    /// One fetch is running; `started`/`finished` bracket it.
    running: bool,
    /// When the last fetch started, for the Refresh rate limit.
    last_started: Option<Instant>,
    /// When the last fetch succeeded, for the panel staleness check.
    last_success: Option<Instant>,
    /// The last fetch failed, so the panel retries at once.
    last_failed: bool,
    /// Receipt time of the most recent settlement that still needs an update.
    settlement: Option<Instant>,
}

impl CreditSchedule {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// A product session became active (a new sign-in or a restart verification): fetch once.
    pub(crate) fn on_activation(&mut self, _now: Instant) -> bool {
        !self.running
    }

    /// The panel opened: fetch when no snapshot is known, the last fetch failed, or the last
    /// snapshot is older than [`PANEL_STALE_AFTER`].
    pub(crate) fn on_panel_open(&mut self, now: Instant) -> bool {
        !self.running
            && match self.last_success {
                Some(success) => self.last_failed || now.saturating_duration_since(success) >= PANEL_STALE_AFTER,
                None => true,
            }
    }

    /// The person pressed Refresh, at most once per [`REFRESH_MIN_GAP`].
    pub(crate) fn on_refresh(&mut self, now: Instant) -> bool {
        !self.running && self.last_started.is_none_or(|started| now.saturating_duration_since(started) >= REFRESH_MIN_GAP)
    }

    /// The Server answered a settlement: fetch [`SETTLE_DEBOUNCE`] after the last change.
    pub(crate) fn on_settlement(&mut self, at: Instant) {
        self.settlement = Some(self.settlement.map_or(at, |last| last.max(at)));
    }

    /// A settled fetch is due now. Reporting it does not mark it started.
    pub(crate) fn due(&mut self, now: Instant) -> bool {
        !self.running && self.settlement.is_some_and(|at| now >= at + SETTLE_DEBOUNCE)
    }

    /// A fetch started now: it blocks every other trigger while running.
    pub(crate) fn started(&mut self, now: Instant) {
        self.running = true;
        self.last_started = Some(now);
    }

    /// The running fetch finished; `ok` keeps or clears the failure state used by the panel.
    pub(crate) fn finished(&mut self, ok: bool, now: Instant) {
        self.running = false;
        self.last_failed = !ok;
        if ok {
            self.last_success = Some(now);
        }
        if self.settlement.is_some_and(|at| {
            self.last_started.is_some_and(|started| started >= if ok { at } else { at + SETTLE_DEBOUNCE })
        }) {
            // A successful request started after the receipt covers it. A failed *due*
            // attempt consumes that trigger too; otherwise every wake would retry it.
            self.settlement = None;
        }
    }

    /// Sign-out, an account switch or an identity refusal ends the schedule's history.
    pub(crate) fn reset(&mut self) {
        *self = Self::new();
    }

    /// A settlement deadline or a running fetch will update the view within a bounded time.
    pub(crate) fn pending(&self) -> bool {
        self.running || self.settlement.is_some()
    }

    /// Test-only: move the last successful fetch into the past so a host test can observe the
    /// panel staleness boundary without waiting [`PANEL_STALE_AFTER`] of wall time.
    #[cfg(test)]
    pub(crate) fn age_last_success(&mut self, by: Duration) {
        self.last_success = self.last_success.and_then(|at| at.checked_sub(by));
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use intcad_entitlement::{Availability, RefusalCode};
    use solidcraft_ui_egui::account::{AccountView, Timestamp};

    use super::*;

    fn availability(balance: u64, held: u64, reasons: Vec<RefusalCode>) -> Availability {
        Availability { online: true, version_supported: true, model_available: true, balance, held, reasons }
    }

    fn snapshot(availability: Availability) -> CreditSnapshot {
        CreditSnapshot {
            account: "acct-1".to_owned(),
            login_generation: 1,
            availability,
            at: Timestamp(1_700_000_000),
        }
    }

    fn signed_in_view() -> AccountView {
        AccountView {
            signed_in: true,
            sign_in_visible: false,
            account_label: Some("acct-1".to_owned()),
            account_email: Some("person@example.com".to_owned()),
            ..AccountView::signed_out()
        }
    }

    fn seconds(value: u64) -> Duration {
        Duration::from_secs(value)
    }

    #[test]
    fn maps_a_usable_balance() {
        let view = apply_credits(signed_in_view(), Some(&snapshot(availability(130, 2, vec![]))), false, false);
        assert_eq!(view.available, Some(128));
        assert_eq!(view.held, 2);
        assert!(view.settling);
        assert_eq!(view.credits_at, Some(Timestamp(1_700_000_000)));
        assert!(!view.credits_stale);
        assert!(view.chat_available);
        assert_eq!(view.tool_blocked, None);
        assert_eq!(view.account_label, Some("acct-1".to_owned()));
        assert_eq!(view.account_email, Some("person@example.com".to_owned()));
    }

    #[test]
    fn zero_with_held_is_credits_held() {
        let view = apply_credits(signed_in_view(), Some(&snapshot(availability(2, 2, vec![]))), false, false);
        assert_eq!(view.available, Some(0));
        assert_eq!(view.held, 2);
        assert_eq!(view.tool_blocked, Some(RefusalCode::CreditsHeld));
        assert!(view.chat_available);
    }

    #[test]
    fn zero_without_held_is_exhausted() {
        let view = apply_credits(signed_in_view(), Some(&snapshot(availability(0, 0, vec![]))), false, false);
        assert_eq!(view.available, Some(0));
        assert_eq!(view.held, 0);
        assert!(!view.settling);
        assert_eq!(view.tool_blocked, Some(RefusalCode::CreditsExhausted));
        assert!(view.chat_available);
    }

    #[test]
    fn a_reason_blocks_tools_and_chat() {
        let view = apply_credits(
            signed_in_view(),
            Some(&snapshot(availability(130, 0, vec![RefusalCode::EmailUnverified]))),
            false,
            false,
        );
        assert_eq!(view.available, Some(130));
        assert_eq!(view.tool_blocked, Some(RefusalCode::EmailUnverified));
        assert!(!view.chat_available);
    }

    #[test]
    fn unsupported_version_blocks_chat() {
        let mut unsupported = availability(130, 0, vec![]);
        unsupported.version_supported = false;
        let view = apply_credits(signed_in_view(), Some(&snapshot(unsupported)), false, false);
        assert_eq!(view.available, Some(130));
        assert!(!view.chat_available);
        assert_eq!(view.tool_blocked, None);
    }

    #[test]
    fn no_snapshot_leaves_credits_unknown() {
        let view = apply_credits(signed_in_view(), None, true, true);
        assert_eq!(view.available, None);
        assert_eq!(view.held, 0);
        assert!(!view.settling);
        assert_eq!(view.credits_at, None);
        assert!(!view.credits_stale);
        assert!(view.credits_refreshing);
        assert_eq!(view.account_email, Some("person@example.com".to_owned()));
    }

    #[test]
    fn signed_out_view_is_unchanged() {
        let original = AccountView::signed_out();
        let applied = apply_credits(original.clone(), Some(&snapshot(availability(130, 0, vec![]))), true, true);
        assert_eq!(applied, original);
    }

    #[test]
    fn activation_fetches() {
        let mut schedule = CreditSchedule::new();
        assert!(schedule.on_activation(Instant::now()));
    }

    #[test]
    fn panel_open_fetches_only_when_stale_or_failed() {
        let mut schedule = CreditSchedule::new();
        let t = Instant::now();
        assert!(schedule.on_panel_open(t), "the first open has no snapshot");
        schedule.started(t);
        schedule.finished(true, t);
        assert!(!schedule.on_panel_open(t + seconds(59)));
        assert!(schedule.on_panel_open(t + seconds(61)), "a snapshot older than 60 s is stale");

        let ok = t + seconds(100);
        schedule.started(ok);
        schedule.finished(true, ok);
        assert!(!schedule.on_panel_open(ok + seconds(10)));
        let failed = ok + seconds(10);
        schedule.started(failed);
        schedule.finished(false, failed);
        assert!(schedule.on_panel_open(failed + seconds(1)), "a failed fetch is retried at once");
    }

    #[test]
    fn refresh_is_rate_limited() {
        let mut schedule = CreditSchedule::new();
        let t = Instant::now();
        assert!(schedule.on_refresh(t));
        schedule.started(t);
        schedule.finished(true, t);
        assert!(!schedule.on_refresh(t + seconds(4)));
        assert!(schedule.on_refresh(t + seconds(5)));
    }

    #[test]
    fn settlement_waits_for_quiet() {
        let mut schedule = CreditSchedule::new();
        let t = Instant::now();
        assert!(!schedule.due(t + seconds(10)), "no receipt means no settlement fetch");

        schedule.on_settlement(t);
        assert!(!schedule.due(t + Duration::from_millis(1_900)));
        assert!(schedule.due(t + seconds(2)));

        schedule.on_settlement(t + seconds(1));
        assert!(!schedule.due(t + Duration::from_millis(2_900)));
        assert!(schedule.due(t + seconds(3)), "a second change moves the deadline");
    }

    #[test]
    fn review_failed_manual_fetch_keeps_the_settlement_deadline() {
        let mut schedule = CreditSchedule::new();
        let receipt = Instant::now();
        schedule.on_settlement(receipt);
        schedule.started(receipt + seconds(1));
        schedule.finished(false, receipt + seconds(1));
        assert!(schedule.due(receipt + seconds(2)));
    }

    #[test]
    fn no_second_fetch_while_one_runs() {
        let mut schedule = CreditSchedule::new();
        let t = Instant::now();
        assert!(schedule.on_activation(t));
        schedule.started(t);
        schedule.on_settlement(t + seconds(1));
        assert!(!schedule.on_activation(t + seconds(1)));
        assert!(!schedule.on_panel_open(t + seconds(61)));
        assert!(!schedule.on_refresh(t + seconds(6)));
        assert!(!schedule.due(t + seconds(3)));
        schedule.finished(true, t + seconds(2));
        assert!(schedule.due(t + seconds(3)), "the settlement is still due after the fetch finishes");
    }

    #[test]
    fn reset_clears_the_schedule() {
        let mut schedule = CreditSchedule::new();
        let t = Instant::now();
        schedule.on_settlement(t);
        schedule.started(t);
        schedule.finished(false, t);
        schedule.reset();
        assert!(!schedule.due(t + seconds(10)));
        assert!(schedule.on_activation(t));
        assert!(schedule.on_panel_open(t));
        assert!(schedule.on_refresh(t));
    }

    #[test]
    fn pending_tracks_a_running_fetch_or_settlement_deadline() {
        let mut schedule = CreditSchedule::new();
        let t = Instant::now();
        assert!(!schedule.pending(), "an idle schedule needs no bounded repaint");
        schedule.on_settlement(t);
        assert!(schedule.pending(), "the settlement debounce is pending");
        schedule.started(t);
        assert!(schedule.pending(), "the running fetch is pending");
        schedule.finished(true, t);
        assert!(!schedule.pending(), "an idle schedule after a finished fetch is quiet");
    }
}
