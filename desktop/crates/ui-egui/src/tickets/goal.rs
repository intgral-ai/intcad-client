//! Tickets-only review workers. Goal and delivery changes share one owner,
//! request scope, and post-layout publication gate.
use std::{collections::{BTreeMap, BTreeSet}, sync::mpsc, thread, time::Duration};
#[cfg(feature = "test-support")]
use std::path::PathBuf;

use intcad_project::work_items::panel::{
    AcceptanceReview,
    DeliveryChange, DeliveryChangeConfirmCompletion, DeliveryChangeOutcome, DeliveryChangePreview, DeliveryChangePreviewCompletion,
    DeliveryChangePublicationCompletion, DeliveryChangePublicationJob, DeliveryChangeWrite, GoalClosure, GoalConfirmCompletion, GoalPublication, GoalPublicationCompletion,
    GoalPublicationJob, GoalReceipt, GoalReviewCompletion, GoalReviewView, read_goal_history,
};
use intcad_project::work_items::{PageError, RefusalReason};
use intcad_project::work_items::action::ActionError;
use serde::Serialize;
use serde_json::Value;

use super::{SolveApp, pass_host, root, snapshot, tickets};
use super::work_items_record::{AccountEpoch, CompletionStamp, RootKey, WriteReport, apply_write_report, capture_completion};

// An accepted ID may be replayed after its reply is gone. Never evict a live
// generation's IDs; a new page generation revokes their entire IPC scope.
const MAX_REQUESTS_PER_GENERATION: usize = 512;

/// Host tests: make the next admitted publication worker for this checkout stop without a result.
#[cfg(feature = "test-support")]
static TEST_PANIC_NEXT_PUBLICATION: std::sync::Mutex<std::collections::BTreeSet<PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

#[cfg(feature = "test-support")]
pub(super) fn test_panic_next_publication(root: &PathBuf) {
    TEST_PANIC_NEXT_PUBLICATION.lock().expect("test panic publication roots").insert(root.clone());
}

#[cfg(feature = "test-support")]
fn take_test_panic_publication(root: &PathBuf) -> bool {
    TEST_PANIC_NEXT_PUBLICATION.lock().expect("test panic publication roots").remove(root)
}

/// Host tests: let the next admitted publication write, then lose its answer.
#[cfg(feature = "test-support")]
static TEST_LOSE_PUBLICATION_COMPLETION: std::sync::Mutex<std::collections::BTreeSet<PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

#[cfg(feature = "test-support")]
pub(super) fn test_lose_next_publication_completion(root: &PathBuf) {
    TEST_LOSE_PUBLICATION_COMPLETION.lock().expect("test lost publication completions").insert(root.clone());
}

#[cfg(feature = "test-support")]
fn take_test_lose_publication_completion(root: &PathBuf) -> bool {
    TEST_LOSE_PUBLICATION_COMPLETION.lock().expect("test lost publication completions").remove(root)
}

#[cfg(feature = "test-support")]
static TEST_FAIL_PUBLICATION_SPAWN: std::sync::Mutex<std::collections::BTreeSet<PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

#[cfg(feature = "test-support")]
pub(super) fn test_fail_next_publication_spawn(root: &PathBuf) {
    TEST_FAIL_PUBLICATION_SPAWN.lock().expect("test publication spawn roots").insert(root.clone());
}

#[cfg(feature = "test-support")]
fn take_test_fail_publication_spawn(root: &PathBuf) -> bool {
    TEST_FAIL_PUBLICATION_SPAWN.lock().expect("test publication spawn roots").remove(root)
}

#[cfg(feature = "test-support")]
pub(super) fn test_gate(state: &mut State) -> mpsc::Sender<()> {
    assert!(state.test_worker_gate.is_none(), "a worker stall is already armed for this fixture");
    let (send, receive) = mpsc::channel();
    state.test_worker_gate = Some(receive);
    send
}

#[derive(Default)]
pub(super) struct State {
    /// Only the next worker of this fixture can take its stall.
    #[cfg(feature = "test-support")]
    test_worker_gate: Option<mpsc::Receiver<()>>,
    #[cfg(feature = "test-support")]
    pub(super) test_after_writer_check: Option<Box<dyn FnOnce() + Send>>,
    epoch: u64,
    /// The loaded page this window's Work Items admission belongs to. It turns over with
    /// `epoch` whenever the page, the account or what the window shows is replaced, but not
    /// when the person only opens or closes an item in the same loaded page ([`viewed`]).
    instance: u64,
    ready: bool,
    visible: bool,
    live: Option<Live>,
    checkout: Option<RootKey>,
    worker: Option<Worker>,
    deferred_publications: Vec<CompletedPublication>,
    accepted: BTreeSet<String>,
    reply: Option<Reply>,
    // Keep a hold even if the person leaves this checkout and returns in the
    // same desktop session. History is read-only and never lifts the hold.
    uncertain: BTreeMap<(RootKey, String), Uncertain>,
    delivery_holds: BTreeMap<(RootKey, String), DeliveryChangeOutcome>,
    design_notices: BTreeMap<(RootKey, String, String), DesignNotice>,
}

#[derive(Clone, Copy)]
pub(crate) enum DesignNotice {
    PanelConfirmation { switched_design: bool },
    ContributionCreated,
    UnapprovedRequest,
    SaveStatus(&'static str),
}

impl DesignNotice {
    fn message(self) -> &'static str {
        match self {
            Self::PanelConfirmation { switched_design: true } => "ui.work_items_confirmed_change_tab_switched",
            Self::PanelConfirmation { switched_design: false } => "ui.work_items_confirmed_change_review_closed",
            Self::ContributionCreated => "ui.window_work_contribution_created_not_opened",
            Self::UnapprovedRequest => "ui.window_work_action_unapproved_tab_switched",
            Self::SaveStatus(key) => key,
        }
    }

    fn is_panel_confirmation(self) -> bool {
        matches!(self, Self::PanelConfirmation { .. })
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Live {
    context: String,
    design: Option<String>,
    actor: Option<String>,
}

#[derive(Serialize)]
pub(super) struct Uncertain {
    receipt: GoalReceipt,
    error: PageError,
}

impl State {
    pub(super) fn page(&self) -> Option<String> {
        self.ready.then(|| self.epoch.to_string())
    }

    /// The loaded page instance an admission is earned under, while its controls are ready.
    pub(super) fn instance(&self) -> Option<u64> {
        self.ready.then_some(self.instance)
    }

    /// Retire every review, reply and accepted request of the page generation shown so far.
    fn retire_generation(&mut self) {
        self.epoch = self.epoch.checked_add(1).expect("Tickets page generations exhausted");
        self.accepted.clear();
    }

    /// The same, and the loaded page itself is no longer the one an admission was earned under.
    fn retire_instance(&mut self) {
        self.retire_generation();
        self.instance = self.instance.checked_add(1).expect("Tickets page instances exhausted");
    }

    pub(super) fn busy(&self) -> bool {
        self.worker.is_some()
    }

    pub(super) fn completion_ready(&self) -> bool {
        self.worker.as_ref().is_some_and(|worker| worker.thread.is_finished())
    }

    /// A publication owns its checkout from admission through settlement.
    pub(super) fn unsettled_checkouts(&self) -> impl Iterator<Item = (&RootKey, super::work_items_record::OwnerOperation)> {
        self.worker.as_ref().filter(|worker| worker.phase == WorkerPhase::Publication)
            .and_then(|worker| worker.root.as_ref().map(|root| (root, worker.request.owner_operation())))
            .into_iter()
            .chain(self.deferred_publications.iter().map(|result| (&result.checkout, result.request.owner_operation())))
    }

    pub(super) fn uncertain(&self, snapshot: &Value) -> Option<&Uncertain> {
        let item = snapshot.get("detail")?.get("id")?.as_str()?;
        self.hold(item)
    }

    pub(super) fn reply(&self, delivery: bool) -> Option<&Reply> {
        self.reply.as_ref().filter(|reply| reply.request.delivery() == delivery)
    }

    pub(super) fn acceptance_open(&self) -> bool {
        self.reply.as_ref().is_some_and(|reply| reply.request.operation.acceptance())
    }

    pub(super) fn dismiss_acceptance(&mut self, action: &Value) -> bool {
        let matches = self.reply.as_ref().is_some_and(|reply| {
            reply.request.operation.acceptance()
                && action["page"].as_str() == self.page().as_deref()
                && [
                    ("context", &reply.request.context), ("item", &reply.request.item),
                    ("request", &reply.request.request), ("tip", &reply.request.tip),
                ].into_iter().all(|(key, expected)| action[key].as_str() == Some(expected))
        });
        if matches {
            self.reply = None;
        }
        matches
    }

    /// A review that still owns the page: a worker is preparing, or an
    /// actionable review is shown. Terminal history, publication and delivery
    /// outcomes keep their text but do not block the read-only result view.
    pub(super) fn blocking_review(&self) -> bool {
        self.busy()
            || matches!(self.reply(false).map(|reply| &reply.outcome), Some(Outcome::Pending | Outcome::Ready { .. } | Outcome::AcceptanceReady { .. }))
            || matches!(self.reply(true).map(|reply| &reply.outcome), Some(Outcome::Pending | Outcome::DeliveryReady { .. }))
    }

    pub(super) fn delivery_hold(&self, snapshot: &Value) -> Option<&DeliveryChangeOutcome> {
        let target = snapshot["history"]["target"].as_str()?;
        self.delivery_holds.get(&(self.checkout.as_ref()?.clone(), target.to_owned()))
    }

    pub(super) fn holds_delivery(&self, target: &str) -> bool {
        self.checkout.as_ref().is_some_and(|checkout| self.delivery_holds.contains_key(&(checkout.clone(), target.to_owned())))
    }

    pub(super) fn clear_delivery_holds(&mut self, checkout: &RootKey) {
        self.delivery_holds.retain(|(held, _), _| held != checkout);
    }

    pub(super) fn clear_delivery_hold(&mut self, checkout: &RootKey, target: &str) {
        self.delivery_holds.remove(&(checkout.clone(), target.to_owned()));
    }

    pub(super) fn clear_checkout_holds(&mut self, checkout: &RootKey) {
        self.clear_delivery_holds(checkout);
        self.design_notices.retain(|(key, _, _), _| key != checkout);
        self.uncertain.retain(|(held, _), _| held != checkout);
        self.deferred_publications.retain(|result| &result.checkout != checkout);
    }

    /// A live confirmation owns its checkout during preparation. Once admitted, a publication
    /// keeps that checkout until reaped even if the original page goes away.
    pub(super) fn confirmed_change_checkout(&self) -> Option<&RootKey> {
        let worker = self.worker.as_ref()?;
        match worker.phase {
            WorkerPhase::Publication => worker.root.as_ref(),
            WorkerPhase::Confirmation if worker.epoch == self.epoch
                && self.reply.as_ref().is_some_and(|reply|
                    reply.request == worker.request && matches!(reply.outcome, Outcome::Pending)) =>
            {
                worker.root.as_ref()
            }
            _ => None,
        }
    }

    pub(super) fn deferred_checkouts(&self) -> impl Iterator<Item = &RootKey> {
        self.deferred_publications.iter().map(|result| &result.checkout)
    }

    fn hold(&self, item: &str) -> Option<&Uncertain> {
        self.uncertain.get(&(self.checkout.as_ref()?.clone(), item.to_owned()))
    }
}

#[derive(Clone, PartialEq, Eq, Serialize)]
struct Request {
    context: String,
    item: String,
    tip: String,
    request: String,
    operation: Operation,
}

impl Request {
    fn delivery(&self) -> bool {
        matches!(self.operation, Operation::DeliveryPreview | Operation::DeliveryConfirm | Operation::DeliveryClose)
    }

    fn owner_operation(&self) -> super::work_items_record::OwnerOperation {
        use super::work_items_record::OwnerOperation;
        if self.delivery() || self.operation == Operation::AcceptDeliver { OwnerOperation::Delivery } else { OwnerOperation::Record }
    }
}

#[derive(Serialize)]
pub(super) struct Reply {
    #[serde(flatten)]
    request: Request,
    #[serde(flatten)]
    outcome: Outcome,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Outcome {
    Pending,
    Ready { review: GoalReviewView, stale: bool },
    History { closures: Vec<GoalClosure> },
    Publication { publication: GoalPublication },
    DeliveryReady { review: DeliveryChangePreview },
    DeliveryResult { result: DeliveryChangeOutcome },
    AcceptanceReady { review: Box<AcceptanceReview> },
    AcceptanceResult { result: DeliveryChangeOutcome, handed_back: bool },
    Stale,
    Failed { error: PageError },
}

enum Completion {
    Review(GoalReviewCompletion),
    Confirm(GoalConfirmCompletion),
    Publish(GoalPublicationCompletion),
    History(Result<Vec<GoalClosure>, PageError>),
    DeliveryPreview(DeliveryChangePreviewCompletion),
    DeliveryConfirm(DeliveryChangeConfirmCompletion),
    DeliveryPublish(DeliveryChangePublicationCompletion),
    AcceptanceReview(Result<Box<AcceptanceReview>, PageError>),
    AcceptancePublish(DeliveryChangeOutcome, String, Option<(u64, String)>),
    PublicationRefused(PageError),
}

struct CompletedPublication {
    checkout: RootKey,
    account: AccountEpoch,
    request: Request,
    completion: Completion,
    notice: Option<PublicationNotice>,
    stamp: CompletionStamp,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WorkerPhase {
    Read,
    Confirmation,
    Publication,
}

struct Worker {
    thread: thread::JoinHandle<()>,
    result: mpsc::Receiver<Completion>,
    epoch: u64,
    /// The account generation that admitted this worker.
    account: super::work_items_record::AccountEpoch,
    request: Request,
    /// An admitted publication runs to completion and is reconciled even if the view is gone.
    phase: WorkerPhase,
    /// The checkout admitted with a protected publication; later observation cannot change it.
    root: Option<RootKey>,
    unavailable: Option<Completion>,
    notice: Option<PublicationNotice>,
}

struct PublicationNotice {
    subject: super::work_items_record::NoticeSubject,
    receipt_path: String,
    reviewed_design: Option<String>,
}

fn dismiss(state: &mut super::State) {
    let context = state.work_items.context();
    state.work_items.cancel_goal_review(&context);
    state.work_items.cancel_delivery_change(&context);
    state.work_items_goal.reply = None;
}

pub(super) fn invalidate(state: &mut super::State) {
    invalidate_from_design(state, None);
}

/// The person opened or closed an item in the loaded page. Every review and confirmation the
/// page showed is revoked exactly as [`invalidate`] revokes it, and its page generation is
/// retired, so nothing the person was shown before can be confirmed afterwards. The loaded page,
/// the account and the project are the ones they were, so the page instance stays: looking
/// around the panel does not end a running turn's Work Items admission.
pub(super) fn viewed(state: &mut super::State) {
    revoke_reviews(state, None);
    state.work_items_goal.retire_generation();
}

fn hidden(state: &mut super::State, current: Option<&str>) {
    revoke_reviews(state, current);
    state.work_items_goal.retire_generation();
}

fn invalidate_from_design(state: &mut super::State, current: Option<&str>) {
    revoke_reviews(state, current);
    state.work_items_goal.retire_instance();
}

fn revoke_reviews(state: &mut super::State, current: Option<&str>) {
    let goal = &mut state.work_items_goal;
    // The page may go away between confirmation and admission. Revoke the
    // decision as before, but keep the result with the design that was shown.
    if let Some(root) = goal.confirmed_change_checkout().cloned()
        && goal.worker.as_ref().is_some_and(|worker| worker.phase == WorkerPhase::Confirmation)
        && let Some(live) = goal.live.as_ref()
        && let (Some(design), Some(account)) = (live.design.clone(), live.actor.clone())
    {
        let switched_design = current.is_some_and(|path| path != design);
        goal.design_notices.insert((root, design, account), DesignNotice::PanelConfirmation { switched_design });
    }
    dismiss(state);
    snapshot::invalidate(state);
}

pub(crate) fn design_notice_message(app: &mut SolveApp) -> Option<&'static str> {
    let account = app.account.record_writer_account();
    let notices = &mut app.tickets.work_items_goal.design_notices;
    notices.retain(|(_, _, owner), notice| matches!(notice, DesignNotice::ContributionCreated | DesignNotice::SaveStatus(_)) || Some(owner.as_str()) == account);
    let account = account?;
    let design = app.session.path.as_deref()?;
    if app.home.open || !notices.keys().any(|(_, path, owner)| path == design && owner == account)
    {
        return None;
    }
    let (design, account) = (design.to_owned(), account.to_owned());
    root(app);
    let checkout = super::work_items_record::readable_checkout(app)?.clone();
    app.tickets.work_items_goal.design_notices.get(&(checkout, design, account))
        .map(|notice| notice.message())
}

pub(crate) fn record_design_notice(
    app: &mut SolveApp, checkout: RootKey, design: String, account: String, notice: DesignNotice,
) {
    app.tickets.work_items_goal.design_notices.insert((checkout, design, account), notice);
}

pub(crate) fn clear_unapproved_notice(app: &mut SolveApp, checkout: RootKey, design: String, account: String) {
    use std::collections::btree_map::Entry;
    if let Entry::Occupied(entry) = app.tickets.work_items_goal.design_notices.entry((checkout, design, account))
        && matches!(entry.get(), DesignNotice::UnapprovedRequest)
    {
        entry.remove();
    }
}

pub(crate) fn dismiss_design_notice(app: &mut SolveApp) {
    if let (Some(checkout), Some(design), Some(account)) = (
        super::work_items_record::readable_checkout(app).cloned(),
        app.session.path.clone(),
        app.account.record_writer_account(),
    ) {
        app.tickets.work_items_goal.design_notices.remove(&(checkout, design, account.to_owned()));
    }
}

pub(super) fn reset(state: &mut super::State, ready: bool) {
    invalidate(state);
    state.work_items_goal.ready = ready;
}

/// An account transition keeps only a finished, read-only delivery outcome and
/// any open result inspection. Every actionable review, confirmation, pending
/// worker reply and snapshot receipt view is revoked exactly as before.
fn account_transition(state: &mut super::State) {
    state.work_items_goal.design_notices.retain(|_, notice| matches!(notice, DesignNotice::ContributionCreated | DesignNotice::SaveStatus(_)));
    let context = state.work_items.context();
    state.work_items.cancel_goal_review(&context);
    state.work_items.cancel_delivery_change(&context);
    let keep_delivery = state.work_items_goal.reply.as_ref().is_some_and(|reply| {
        reply.request.delivery()
            && matches!(&reply.outcome, Outcome::DeliveryResult { result: DeliveryChangeOutcome::Recorded { .. } })
    });
    if !keep_delivery {
        state.work_items_goal.reply = None;
    }
    if !state.work_items_snapshot.result_open() {
        snapshot::invalidate(state);
    }
    // The page generation is kept only while a terminal Recorded outcome or an
    // open result inspection needs it; accepted IDs stay retired either way.
    if !keep_delivery && !state.work_items_snapshot.result_open() {
        state.work_items_goal.retire_instance();
    }
}

/// An explicit sign-out or account switch drained from the account port. The
/// same transition as `observe` sees, even when the account label is unchanged.
pub(super) fn account_changed(state: &mut super::State) {
    account_transition(state);
}

/// Refresh is allowed with a displayed review. Keep its old evidence but
/// permanently revoke confirmation when Refresh observes a different pin.
pub(super) fn after_refresh(state: &mut super::State) {
    let Some(reply) = &state.work_items_goal.reply else { return };
    if reply.request.delivery() {
        invalidate(state);
        return;
    }
    if matches!(reply.outcome, Outcome::Publication { .. } | Outcome::Stale | Outcome::Failed { .. })
        || pin_is_selected(state, &reply.request)
    {
        return;
    }
    state.work_items.cancel_goal_review(&reply.request.context);
    let reply = state.work_items_goal.reply.as_mut().expect("observed goal reply");
    match &mut reply.outcome {
        Outcome::Ready { stale, .. } => *stale = true,
        _ => reply.outcome = Outcome::Stale,
    }
}

pub(super) fn visible(app: &SolveApp) -> bool {
    app.tickets.work_items_goal.visible
        && app.tickets.web_host == Some(true)
        && crate::right_rail::open(app) == Some(crate::right_rail::Item::Tickets)
}

pub(super) fn closing(app: &SolveApp, ctx: &egui::Context) -> bool {
    app.quit_requested || app.docs.quitting.is_some() || ctx.input(|input| input.viewport().close_requested())
}

pub(super) fn observe(app: &mut SolveApp) {
    let checkout = root(app);
    app.tickets.work_items.observe(checkout.as_deref());
    let actor = if app.account.is_installed() {
        pass_host(app);
        app.tickets.host.account.as_ref().filter(|_| app.tickets.host.enabled).map(|person| person.account.clone())
    } else {
        None
    };
    let live = Live { context: app.tickets.work_items.context(), design: app.session.path.clone(), actor };
    let previous = app.tickets.work_items_goal.live.clone();
    if previous.as_ref() != Some(&live) {
        let account_only = previous.as_ref().is_some_and(|old| {
            old.context == live.context && old.design == live.design && old.actor != live.actor
        });
        if account_only {
            account_transition(&mut app.tickets);
        } else {
            invalidate_from_design(&mut app.tickets, live.design.as_deref());
        }
        app.tickets.work_items_goal.live = Some(live);
        app.tickets.work_items_goal.checkout = super::work_items_record::readable_checkout(app).cloned();
    }
}

fn live_host(state: &super::State) -> tickets::Host {
    if state.work_items_goal.live.as_ref().is_some_and(|live| live.actor.is_some()) {
        state.host.clone()
    } else {
        tickets::Host::default()
    }
}

// The project Panel exposes its authoritative selected location through its
// snapshot. Validate the exact local canonical ref and tip, not an arbitrary
// browser-provided revision expression, before starting historical reads.
fn pin_is_selected(state: &super::State, request: &Request) -> bool {
    let Some(snapshot) = state.work_items.snapshot().and_then(|snapshot| serde_json::to_value(snapshot).ok()) else {
        return false;
    };
    let detail = &snapshot["detail"];
    let reference = format!("refs/heads/task/{}", request.item);
    snapshot["context"].as_str() == Some(request.context.as_str())
        && snapshot["comparison"].is_null()
        && detail["id"].as_str() == Some(request.item.as_str())
        && detail["definition"]["kind"].as_str() == Some("goal")
        && detail["error"].is_null()
        && detail["locations"].as_array().is_some_and(|locations| locations.iter().any(|entry| {
            entry["reference"].as_str() == Some(reference.as_str()) && entry["tip"].as_str() == Some(request.tip.as_str())
                && entry["error"].is_null()
        }))
}

pub(super) fn visibility(app: &mut SolveApp, shown: bool) {
    // Hiding the page (another rail item or the Assistant) is not revocation: the controller
    // keeps a loaded, activated Tickets page usable while a goal is bound. Only an explicit
    // close (`tickets::page_closed`) or an unload (`goal_page_reset(false)`) revokes it.
    app.tickets.work_items_goal.visible = shown;
}

fn finishing_confirmed_change_on_quit(app: &SolveApp) -> bool {
    app.docs.quitting.is_some() && !app.quit_requested
        && app.tickets.work_items_goal.confirmed_change_checkout().is_some()
}

/// Reap exactly one finished, owner-admitted publication on the always-run path. Unadmitted
/// preparations are never completed here: they belong to the visible page's own frame.
pub(super) fn poll_protected(app: &mut SolveApp, ctx: &egui::Context) {
    use super::work_items_record::{Identity, recheck_deferred, verify_checkout};
    for result in std::mem::take(&mut app.tickets.work_items_goal.deferred_publications) {
        match recheck_deferred(app, &result.checkout) {
            Identity::Unknown => app.tickets.work_items_goal.deferred_publications.push(result),
            Identity::Current => apply_publication(app, ctx, result),
            Identity::Different(_) => {}
        }
    }
    let Some(worker) = app.tickets.work_items_goal.worker.as_ref().filter(|worker| worker.phase == WorkerPhase::Publication) else {
        return;
    };
    if !worker.thread.is_finished() {
        ctx.request_repaint_after(Duration::from_millis(50));
        return;
    }
    let mut worker = app.tickets.work_items_goal.worker.take().expect("observed protected goal worker");
    let completion = worker.result.try_recv().unwrap_or_else(|_| {
        worker.unavailable.take().expect("an admitted publication has an unavailable result")
    });
    let result = CompletedPublication {
        checkout: worker.root.expect("an admitted publication has a checkout"),
        account: worker.account, request: worker.request, completion,
        notice: worker.notice, stamp: capture_completion(app),
    };
    let refused = matches!(result.completion, Completion::PublicationRefused(_));
    match verify_checkout(app, &result.checkout) {
        Identity::Current => apply_publication(app, ctx, result),
        Identity::Unknown if !refused => app.tickets.work_items_goal.deferred_publications.push(result),
        Identity::Unknown => apply_publication(app, ctx, result),
        Identity::Different(_) => {}
    }
    ctx.request_repaint();
}

pub(super) fn poll(app: &mut SolveApp, ctx: &egui::Context, frame_settled: bool) {
    let shown = visible(app) && !closing(app, ctx);
    if !shown && !finishing_confirmed_change_on_quit(app) && app.tickets.work_items_goal.reply.is_some() {
        if closing(app, ctx) || app.tickets.web_host != Some(true) {
            invalidate_from_design(&mut app.tickets, app.session.path.as_deref());
        } else {
            // The loaded page is only out of sight: covered by a dialog, or behind another rail
            // panel. What it showed the person is withdrawn as before and cannot be confirmed
            // afterwards, but the page instance is the same one, so a running turn keeps its
            // admission. Closing the panel or showing Tickets again from another panel go
            // through `tickets::page_closed` / `page_reopened`, which replace it themselves.
            hidden(&mut app.tickets, app.session.path.as_deref());
        }
    }
    if shown || app.tickets.work_items_goal.busy() || app.tickets.work_items_snapshot.busy() {
        observe(app);
    }
    snapshot::poll(app, ctx, shown, frame_settled);
    let finishing_on_quit = finishing_confirmed_change_on_quit(app);
    let goal = &mut app.tickets.work_items_goal;
    if !goal.busy() {
        return;
    }
    if !goal.completion_ready() {
        ctx.request_repaint_after(Duration::from_millis(50));
        return;
    }
    if goal.worker.as_ref().is_some_and(|worker| worker.phase == WorkerPhase::Publication) {
        // Once admitted, the publication cannot be cancelled by navigation, a page generation
        // or an account change. The owner takes its result now and reconciles it even hidden.
        poll_protected(app, ctx);
        return;
    }
    if !shown && !finishing_on_quit {
        // An unadmitted preparation belongs to the revoked view; dropping it publishes nothing.
        goal.worker.take();
        ctx.request_repaint();
        return;
    }
    // Keep a ready worker until layout settles, unless Quit already owns the window and is
    // waiting for this confirmation. Then logic can finish it even without a painted frame.
    if !frame_settled && !finishing_on_quit {
        ctx.request_repaint();
        return;
    }
    let worker = goal.worker.take().expect("observed goal worker");
    complete(app, worker, ctx);
    ctx.request_repaint();
}

fn complete(app: &mut SolveApp, worker: Worker, ctx: &egui::Context) {
    let completion = worker.result.try_recv();
    if let Ok(Completion::PublicationRefused(error)) = completion {
        show_write_refusal(app, worker.root.as_ref(), worker.request, error);
        return;
    }
    {
        let goal = &app.tickets.work_items_goal;
        if !goal.ready || goal.epoch != worker.epoch
            || !goal.reply.as_ref().is_some_and(|reply| reply.request == worker.request && matches!(reply.outcome, Outcome::Pending))
        {
            return;
        }
    }
    let Ok(completion) = completion else {
        dismiss(&mut app.tickets);
        app.tickets.work_items_goal.reply = Some(Reply { request: worker.request, outcome: Outcome::Failed {
            error: PageError::incomplete("the Tickets worker stopped"),
        } });
        return;
    };
    if matches!(&completion, Completion::Confirm(_) | Completion::DeliveryConfirm(_))
        && !super::work_items_record::verify_shown_checkout(app)
    {
        app.tickets.work_items_goal.reply = Some(Reply { request: worker.request, outcome: Outcome::Failed {
            error: PageError::refused(RefusalReason::CheckoutChanged, "the project checkout could not be verified"),
        } });
        return;
    }
    // A save, load or dirty edit may have started after the request was admitted; check the
    // owner's live window again right before this deferred publication admission.
    if matches!(&completion, Completion::DeliveryConfirm(_))
        && let Some(error) = super::work_items_record::owner_wait(app)
    {
        app.tickets.work_items_goal.reply = Some(Reply { request: worker.request, outcome: Outcome::Failed {
            error,
        } });
        return;
    }
    if let Completion::DeliveryConfirm(completion) = &completion
        && let Some(root) = app.tickets.work_items_goal.checkout.clone()
        && let Some(blocker) = super::session_update_blocker_error(app, &root, completion.target())
    {
        app.tickets.work_items_goal.reply = Some(Reply { request: worker.request, outcome: Outcome::Failed {
            error: blocker,
        } });
        return;
    }
    // A goal confirmation admitted earlier must also wait for a save that started meanwhile,
    // and for any publication or recovery worker that now owns the checkout.
    if matches!(&completion, Completion::Confirm(_))
        && let Some(blocker) = super::work_items_record::owner_wait(app)
            .or_else(|| app.tickets.work_items_goal.checkout.clone()
                .and_then(|root| super::work_items_record::save_or_edit_busy(app, &root)))
    {
        app.tickets.work_items_goal.reply = Some(Reply { request: worker.request, outcome: Outcome::Failed {
            error: blocker,
        } });
        return;
    }
    enum Admitted {
        Reply(Outcome),
        Goal(GoalPublicationJob),
        Delivery(DeliveryChangePublicationJob),
    }
    let admitted = {
        let state = &mut app.tickets;
        // Only here, on the native owner after observe() has checked the live
        // checkout and account, may the consumed human decision be admitted.
        let host = live_host(state);
        match completion {
            Completion::AcceptanceReview(result) => Admitted::Reply(match result {
                Ok(review) if pin_is_selected(state, &worker.request) => Outcome::AcceptanceReady { review },
                Ok(_) => Outcome::Stale,
                Err(error) => Outcome::Failed { error },
            }),
            Completion::Review(result) => Admitted::Reply(match state.work_items.complete_goal_review(&host, result) {
                Ok(review) => Outcome::Ready { review, stale: false },
                Err(error) => Outcome::Failed { error },
            }),
            Completion::Confirm(result) => match state.work_items.begin_goal_publication(&host, result) {
                Ok(job) => Admitted::Goal(job),
                Err(publication) => {
                    if let Some(root) = state.work_items_goal.checkout.clone() {
                        record_goal_publication(state, &worker.request.item, &publication, &root);
                    }
                    // Refresh is a separate Tickets action. It must never turn
                    // history, reachability, or an uncertain write into a receipt.
                    Admitted::Reply(Outcome::Publication { publication })
                }
            },
            Completion::History(_) if !pin_is_selected(state, &worker.request) => Admitted::Reply(Outcome::Stale),
            Completion::History(result) => Admitted::Reply(match result {
                Ok(closures) => Outcome::History { closures },
                Err(error) => Outcome::Failed { error },
            }),
            Completion::DeliveryPreview(result) => Admitted::Reply(match state.work_items.complete_delivery_change_preview(&host, result) {
                Ok(review) => Outcome::DeliveryReady { review },
                Err(result) => Outcome::DeliveryResult { result },
            }),
            Completion::DeliveryConfirm(completion) => match state.work_items.begin_delivery_change_publication(&host, completion) {
                Ok(job) => Admitted::Delivery(job),
                Err(result) => {
                    // The publication job was never started by this branch. A refused
                    // confirmation is a read; only the later `DeliveryPublish` result admits
                    // recovery for its root.
                    if let Some(root) = state.work_items_goal.checkout.clone() {
                        record_delivery_publication(state, &result, &root);
                    }
                    Admitted::Reply(Outcome::DeliveryResult { result })
                }
            },
            Completion::Publish(_) | Completion::DeliveryPublish(_) | Completion::AcceptancePublish(..) | Completion::PublicationRefused(_) => return,
        }
    };
    match admitted {
        Admitted::Reply(outcome) => {
            app.tickets.work_items_goal.reply = Some(Reply { request: worker.request, outcome });
            super::work_items_record::read_again(app);
        }
        Admitted::Goal(job) => {
            let Some(root) = super::work_items_record::readable_checkout(app).cloned() else {
                publication_did_not_start(app, worker.request);
                return;
            };
            let unavailable = Completion::Publish(job.unavailable());
            spawn_publication(app, ctx, worker.request, root, move |check| Completion::Publish(job.run_checked(check)), unavailable, None);
        }
        Admitted::Delivery(job) => {
            let Some(root) = super::work_items_record::readable_checkout(app).cloned() else {
                publication_did_not_start(app, worker.request);
                return;
            };
            let unavailable = Completion::DeliveryPublish(job.unavailable());
            let notice = publication_notice(&app.tickets, job.write());
            spawn_publication(app, ctx, worker.request, root, move |check| Completion::DeliveryPublish(job.run_checked(check)), unavailable, Some(notice));
        }
    }
}

/// The owner takes one admitted publication result. `request` is the page's corroborating
/// request; reconciliation does not depend on the view still showing it.
fn apply_publication(app: &mut SolveApp, ctx: &egui::Context, result: CompletedPublication) {
    let CompletedPublication { checkout: root, request, completion, notice: publication_notice, account, stamp } = result;
    if let Completion::PublicationRefused(error) = completion {
        show_write_refusal(app, Some(&root), request, error);
        return;
    }
    pass_host(app);
    let handed_back = if let Completion::AcceptancePublish(DeliveryChangeOutcome::Recorded { .. }, _, Some((session, reason))) = &completion
        && super::work_items_record::account_epoch(app) == account
        && bound_goal_session(app, &request.item) == Some(*session)
    {
        crate::agent_chat::send_with(app, ctx, reason.clone(), Some(Default::default())).is_ok()
    } else {
        false
    };
    let state = &mut app.tickets;
    let mut reload = None;
    let (outcome, report) = match completion {
        Completion::PublicationRefused(_) => unreachable!("pre-write refusal already handled"),
        Completion::Publish(result) => {
            let publication = state.work_items.complete_goal_publication(result);
            record_goal_publication(state, &request.item, &publication, &root);
            let report = WriteReport::goal(root.clone(), &publication, account);
            (Outcome::Publication { publication }, report)
        }
        Completion::DeliveryPublish(result) => {
            let result = state.work_items.complete_delivery_change_publication(result);
            let notice = publication_notice.and_then(|notice| delivery_change_notice(notice, &result));
            if let DeliveryChangeOutcome::Recorded { paths, .. } = &result
                && !paths.is_empty()
            {
                reload = Some((root.clone(), paths.clone()));
            }
            record_delivery_publication(state, &result, &root);
            let report = WriteReport::delivery(root.clone(), &result, account, notice);
            (Outcome::DeliveryResult { result }, report)
        }
        Completion::AcceptancePublish(result, receipt_path, _) => {
            let notice = publication_notice.and_then(|mut notice| {
                notice.receipt_path = receipt_path;
                delivery_change_notice(notice, &result)
            });
            if let DeliveryChangeOutcome::Recorded { paths, .. } = &result
                && !paths.is_empty()
            {
                reload = Some((root.clone(), paths.clone()));
            }
            record_delivery_publication(state, &result, &root);
            if let DeliveryChangeOutcome::Uncertain { target, .. } | DeliveryChangeOutcome::RecordedNeedsRecovery { target, .. } = &result {
                state.work_items.hold_delivery_target(root.as_path().to_owned(), target.clone());
            }
            let report = if request.operation == Operation::AcceptDeliver {
                WriteReport::delivery(root.clone(), &result, account, notice)
            } else {
                WriteReport::window_action(root.clone(), account,
                    matches!(result, DeliveryChangeOutcome::Recorded { .. } | DeliveryChangeOutcome::Uncertain { .. }))
            };
            (Outcome::AcceptanceResult { result, handed_back }, report)
        }
        Completion::Review(_) | Completion::Confirm(_) | Completion::History(_)
        | Completion::DeliveryPreview(_) | Completion::DeliveryConfirm(_) | Completion::AcceptanceReview(_) => return,
    };
    if state.work_items_goal.reply.as_ref().is_some_and(|reply| reply.request == request) {
        state.work_items_goal.reply = Some(Reply { request, outcome });
    }
    if let Some((root, paths)) = reload {
        crate::tickets::queue_reload_paths(app, &root, paths);
    }
    // A revoked page reply loses only its text; the hold and reload above remain recorded.
    apply_write_report(app, report, stamp);
}

fn show_write_refusal(app: &mut SolveApp, root: Option<&RootKey>, request: Request, error: PageError) {
    let writer_refused = error.refusal() == Some(RefusalReason::SignIn);
    if writer_refused {
        observe(app);
    }
    let same_checkout = root.is_some_and(|checkout| super::work_items_record::readable_checkout(app) == Some(checkout));
    let state = &mut app.tickets;
    let goal = &mut state.work_items_goal;
    let signed_out_here = writer_refused && app.account.record_writer_account().is_none()
        && goal.visible && goal.ready && same_checkout
        && state.work_items.context() == request.context && goal.reply.is_none();
    if signed_out_here || goal.reply.as_ref().is_some_and(|reply| reply.request == request) {
        goal.reply = Some(Reply { request, outcome: Outcome::Failed { error } });
    }
}

type WriterCheck<'a> = &'a mut dyn FnMut() -> Result<(), ActionError>;

fn checked_write(
    writer: Option<crate::account::RecordWriter>,
    after_check: impl FnOnce(),
    run: impl FnOnce(WriterCheck<'_>) -> Completion,
) -> Completion {
    let mut refused = None;
    let mut after_check = Some(after_check);
    let completion = run(&mut || {
        if !writer.as_ref().is_some_and(|writer| writer.may_start()) {
            let message = "sign in to publish Work Items changes";
            refused = Some(PageError::refused(RefusalReason::SignIn, message));
            return Err(ActionError::Refused { reason: RefusalReason::SignIn, message: message.into() });
        }
        after_check.take().expect("each project job checks its writer once")();
        Ok(())
    });
    refused.map_or(completion, Completion::PublicationRefused)
}

fn publication_did_not_start(app: &mut SolveApp, request: Request) {
    let error = PageError::refused(RefusalReason::TryAgain, "the publication worker could not start; nothing was changed");
    let outcome = if matches!(request.operation, Operation::AcceptDeliver | Operation::AcceptLater | Operation::AcceptDecline) {
        Outcome::AcceptanceResult { result: DeliveryChangeOutcome::Refused { error, identity: false }, handed_back: false }
    } else if request.delivery() {
        Outcome::DeliveryResult { result: DeliveryChangeOutcome::Refused { error, identity: false } }
    } else {
        Outcome::Publication { publication: GoalPublication::Refused { error, identity: false } }
    };
    app.tickets.work_items_goal.reply = Some(Reply { request, outcome });
    super::work_items_record::read_again(app);
}

fn publication_notice(state: &super::State, write: DeliveryChangeWrite) -> PublicationNotice {
    use super::work_items_record::{NoticeOperation, NoticeSubject};
    let (operation, file) = match write.operation {
        DeliveryChange::Undo => (NoticeOperation::DeliveryUndone, None),
        DeliveryChange::Restore { path, .. } => (NoticeOperation::FileRestored, Some(path)),
    };
    PublicationNotice {
        subject: NoticeSubject::capture(state, operation, write.item, file),
        receipt_path: write.receipt_path,
        reviewed_design: None,
    }
}

/// The terminal notice an admitted delivery-change publication leaves. A Recorded outcome names
/// the new change commit and the installed files; an Uncertain or NeedsRecovery outcome keeps the
/// same subject and its typed warning, never as success.
fn delivery_change_notice(
    notice: PublicationNotice, outcome: &DeliveryChangeOutcome,
) -> Option<super::work_items_record::WriteNotice> {
    use super::work_items_record::NoticeOutcome;
    let (notice_outcome, target, commit, error, mut paths) = match outcome {
        DeliveryChangeOutcome::Recorded { target, commit, paths } => (
            NoticeOutcome::Recorded, target.clone(), commit.clone(), None,
            paths.iter()
                .filter(|path| !path.starts_with(".intcad/") && solidcraft_engine::io::is_design_path(path))
                .cloned().collect(),
        ),
        DeliveryChangeOutcome::Uncertain { target, commit, error } => {
            (NoticeOutcome::Uncertain, target.clone(), commit.clone(), Some(error.clone()), Vec::new())
        }
        DeliveryChangeOutcome::RecordedNeedsRecovery { target, commit, error } => {
            (NoticeOutcome::NeedsRecovery, target.clone(), commit.clone(), Some(error.clone()), Vec::new())
        }
        _ => return None,
    };
    if matches!(notice_outcome, NoticeOutcome::Recorded) && paths.is_empty() {
        paths.extend(notice.reviewed_design);
    }
    Some(notice.subject.finish(notice_outcome, target, commit, notice.receipt_path, paths, error))
}

fn record_goal_publication(state: &mut super::State, item: &str, publication: &GoalPublication, root: &RootKey) {
    if let GoalPublication::Uncertain { receipt, error } = publication {
        state.work_items_goal.uncertain.insert((root.clone(), item.to_owned()), Uncertain {
            receipt: receipt.clone(), error: error.clone(),
        });
    }
}

fn record_delivery_publication(state: &mut super::State, result: &DeliveryChangeOutcome, root: &RootKey) {
    match result {
        DeliveryChangeOutcome::Recorded { .. } => {}
        DeliveryChangeOutcome::Uncertain { target, .. }
        | DeliveryChangeOutcome::RecordedNeedsRecovery { target, .. } => {
            state.work_items_goal.delivery_holds.insert((root.clone(), target.clone()), result.clone());
        }
        _ => {}
    }
}

fn spawn(
    state: &mut super::State, request: Request, phase: WorkerPhase, ctx: &egui::Context,
    run: impl FnOnce() -> Completion + Send + 'static,
) {
    let (send, result) = mpsc::channel();
    let repaint = ctx.clone();
    #[cfg(feature = "test-support")]
    let gate = state.work_items_goal.test_worker_gate.take();
    let thread = thread::Builder::new().name("work-item-review".into()).spawn(move || {
        #[cfg(feature = "test-support")]
        if let Some(gate) = gate { let _ = gate.recv(); }
        let _ = send.send(run());
        repaint.request_repaint();
    });
    let goal = &mut state.work_items_goal;
    if thread.is_ok() && phase == WorkerPhase::Confirmation
        && let (Some(checkout), Some(live)) = (goal.checkout.clone(), goal.live.as_ref())
        && let (Some(design), Some(account)) = (live.design.clone(), live.actor.clone())
        && let std::collections::btree_map::Entry::Occupied(notice) =
            goal.design_notices.entry((checkout, design, account))
        && notice.get().is_panel_confirmation()
    {
        notice.remove();
    }
    let epoch = goal.epoch;
    goal.reply = Some(Reply { request: request.clone(), outcome: Outcome::Pending });
    match thread {
        Ok(thread) => goal.worker = Some(Worker {
            thread, result, epoch, account: super::work_items_record::AccountEpoch::default(), request, phase,
            root: goal.checkout.clone(), unavailable: None, notice: None,
        }),
        Err(_) => {
            dismiss(state);
            state.work_items_goal.reply = Some(Reply { request, outcome: Outcome::Failed {
                error: PageError::unknown("the Tickets worker could not start"),
            } });
        }
    }
}

/// Start the owner-admitted publication. Its result is reconciled on a later frame even when the
/// page is hidden; a thread that cannot start is reported through the same reconciliation.
fn spawn_publication(
    app: &mut SolveApp, ctx: &egui::Context, request: Request, root: RootKey,
    run: impl FnOnce(WriterCheck<'_>) -> Completion + Send + 'static, unavailable: Completion,
    notice: Option<PublicationNotice>,
) {
    #[cfg(feature = "test-support")]
    if take_test_fail_publication_spawn(&root.as_path().to_owned()) {
        // The worker never started: no write may be admitted.
        publication_did_not_start(app, request);
        return;
    }
    let (send, result) = mpsc::channel();
    let repaint = ctx.clone();
    #[cfg(feature = "test-support")]
    let gate = app.tickets.work_items_goal.test_worker_gate.take();
    #[cfg(feature = "test-support")]
    let panic_root = root.as_path().to_owned();
    #[cfg(feature = "test-support")]
    let after_writer_check = app.tickets.work_items_goal.test_after_writer_check.take();
    let checkout = root.clone();
    let writer = app.account.record_writer();
    let thread = thread::Builder::new().name("work-item-publication".into()).spawn(move || {
        #[cfg(feature = "test-support")]
        if let Some(gate) = gate { let _ = gate.recv(); }
        #[cfg(feature = "test-support")]
        if take_test_panic_publication(&panic_root) {
            repaint.request_repaint();
            panic!("test publication worker stopped without a result");
        }
        let completion = if !checkout.verifies_opened(checkout.as_path()) {
            Completion::PublicationRefused(super::work_items_record::changed_checkout())
        } else {
            checked_write(writer, || {
                #[cfg(feature = "test-support")]
                if let Some(after_writer_check) = after_writer_check { after_writer_check(); }
            }, run)
        };
        #[cfg(feature = "test-support")]
        if take_test_lose_publication_completion(&panic_root) {
            // The write happened; only its acknowledgement is lost. The owner reconciles.
            repaint.request_repaint();
            return;
        }
        let _ = send.send(completion);
        repaint.request_repaint();
    });
    let epoch = app.tickets.work_items_goal.epoch;
    app.tickets.work_items_goal.reply = Some(Reply { request: request.clone(), outcome: Outcome::Pending });
    let account = super::work_items_record::account_epoch(app);
    match thread {
        Ok(thread) => app.tickets.work_items_goal.worker = Some(Worker {
            thread, result, epoch, account, request, phase: WorkerPhase::Publication, root: Some(root), unavailable: Some(unavailable), notice,
        }),
        Err(_) => publication_did_not_start(app, request),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Operation {
    Review, Confirm, History, Close, DeliveryPreview, DeliveryConfirm, DeliveryClose,
    AcceptReview, AcceptDeliver, AcceptLater, AcceptDecline,
}

impl Operation {
    fn acceptance(self) -> bool {
        matches!(self, Self::AcceptReview | Self::AcceptDeliver | Self::AcceptLater | Self::AcceptDecline)
    }

    pub(super) fn from_wire(kind: &str) -> Option<Self> {
        Some(match kind {
            "ticket_work_items_goal_review" => Self::Review,
            "ticket_work_items_goal_confirm" => Self::Confirm,
            "ticket_work_items_goal_history" => Self::History,
            "ticket_work_items_goal_close" => Self::Close,
            "ticket_work_items_goal_accept_review" => Self::AcceptReview,
            "ticket_work_items_accept_deliver" => Self::AcceptDeliver,
            "ticket_work_items_accept_later" => Self::AcceptLater,
            "ticket_work_items_accept_decline" => Self::AcceptDecline,
            "ticket_work_items_delivery_change_preview" => Self::DeliveryPreview,
            "ticket_work_items_delivery_change_confirm" => Self::DeliveryConfirm,
            "ticket_work_items_delivery_change_close" => Self::DeliveryClose,
            _ => return None,
        })
    }
}

pub(super) fn receive(app: &mut SolveApp, ctx: &egui::Context, operation: Operation, action: &Value) -> Result<(), String> {
    use Operation::*;
    observe(app);
    let field = |key| action.get(key).and_then(Value::as_str).unwrap_or_default();
    let page = app.tickets.work_items_goal.page();
    if !visible(app) || closing(app, ctx) || page.as_deref() != Some(field("page")) || app.tickets.work_items.context() != field("context") {
        return Ok(()); // The view is no longer authoritative.
    }
    let blocked = if matches!(operation, Confirm | DeliveryConfirm)
        && let Some(error) = super::work_items_record::owner_wait(app)
    {
        Some(error)
    } else if matches!(operation, DeliveryPreview | DeliveryConfirm) {
        let target = if operation == DeliveryConfirm {
            app.tickets.work_items.delivery_change_target(field("context"), field("generation"))
                .unwrap_or_else(|| field("target").to_string())
        } else {
            field("target").to_string()
        };
        super::root(app).and_then(|root| super::session_update_blocker_error(app, &root, &target))
    } else if operation == Confirm {
        // A confirmation may not be admitted while a save or queued edit still writes that design.
        super::root(app).and_then(|root| super::work_items_record::save_or_edit_busy(app, &root))
    } else {
        None
    };
    let writer = if matches!(operation, Confirm | DeliveryConfirm | AcceptReview) { app.account.record_writer() } else { None };
    let state = &mut app.tickets;
    let request = Request {
        context: field("context").into(), item: field("item").into(), tip: field("tip").into(), request: field("request").into(), operation,
    };
    if request.request.is_empty() || request.request.len() > 128 {
        return Err("invalid Tickets request ID".into());
    }
    if matches!(operation, Close | DeliveryClose) {
        if state.work_items_goal.reply.as_ref().is_some_and(|reply| {
            reply.request.request == request.request && reply.request.context == request.context
                && reply.request.item == request.item && reply.request.tip == request.tip
                && reply.request.delivery() == request.delivery()
        }) {
            dismiss(state);
        }
        return Ok(());
    }
    if let Some(blocker) = blocked {
        let message = blocker.details().to_string();
        state.work_items_goal.reply = Some(Reply { request, outcome: Outcome::Failed { error: blocker } });
        return Err(message);
    }
    let accepted = &mut state.work_items_goal.accepted;
    if accepted.contains(&request.request) {
        return Ok(());
    }
    if accepted.len() == MAX_REQUESTS_PER_GENERATION {
        return Err("Tickets review request limit reached; close and reopen Tickets".into());
    }
    accepted.insert(request.request.clone());
    if state.work_items_snapshot.busy() || state.work_items_snapshot.open() {
        // Retire this ID, but don't install a review reply: the snapshot
        // owns the view, and its next model selection must remain admissible.
        return Err("a delivery snapshot is open or still being read".into());
    }
    if state.work_items_goal.busy() || state.work_items_history.is_some()
        || state.third_editor.is_some() || state.work_items.has_open_comparison()
    {
        if !state.work_items_goal.reply.as_ref().is_some_and(|reply| matches!(reply.outcome, Outcome::Pending)) {
            state.work_items_goal.reply = Some(Reply { request, outcome: Outcome::Failed {
                error: PageError::refused(RefusalReason::WaitForOperation, "another Tickets operation is already running"),
            } });
        }
        return Ok(());
    }
    if matches!(operation, AcceptDeliver | AcceptLater | AcceptDecline) && state.work_items_goal.hold(&request.item).is_none() {
        return publish_acceptance(app, ctx, request, action);
    }
    let state = &mut app.tickets;
    let host = live_host(state);
    let held = state.work_items_goal.hold(&request.item).is_some();
    let outcome = match operation {
        AcceptReview if !held && pin_is_selected(state, &request) => {
            let account = host.account.as_ref().filter(|_| host.enabled).ok_or("sign in to review delivery")?;
            let actor = intcad_project::work_items::Actor::human(&account.account)?;
            let root = state.root.clone().ok_or("the local project is unavailable")?;
            let (item, tip) = (request.item.clone(), request.tip.clone());
            dismiss(state);
            spawn(state, request, WorkerPhase::Read, ctx, move || {
                Completion::AcceptanceReview(AcceptanceReview::open(&root, actor, &item, &tip,
                    || writer.as_ref().is_some_and(crate::account::RecordWriter::may_start)).map(Box::new))
            });
            return Ok(());
        }
        DeliveryPreview => {
            let change: DeliveryChange = serde_json::from_value(action["change"].clone())
                .map_err(|_| "invalid delivery change")?;
            let selected = state.work_items.snapshot().and_then(|view| serde_json::to_value(view).ok()).is_some_and(|view| {
                let history = &view["history"];
                [("item", request.item.as_str()), ("context", request.context.as_str()), ("tip", request.tip.as_str()),
                    ("target", field("target")), ("generation", field("generation"))]
                    .into_iter().all(|(key, value)| history[key].as_str() == Some(value))
            });
            if !selected {
                return Ok(()); // An obsolete selection may not displace a live review.
            }
            dismiss(state);
            match state.work_items.begin_delivery_change_preview(
                &host, &request.context, field("generation"), field("commit"), field("receiptPath"), change,
            ) {
                Ok(job) => {
                    spawn(state, request, WorkerPhase::Read, ctx, || Completion::DeliveryPreview(job.run()));
                    return Ok(());
                }
                Err(result) => Outcome::DeliveryResult { result },
            }
        }
        DeliveryConfirm => {
            if !state.work_items_goal.reply(true).is_some_and(|reply| {
                reply.request.context == request.context && reply.request.item == request.item && reply.request.tip == request.tip
                    && matches!(&reply.outcome, Outcome::DeliveryReady { review } if review.id == field("review"))
            }) {
                return Ok(()); // No exact live review; do not consume another review.
            }
            let mainline = match &action["mainline"] {
                Value::Null => None,
                Value::Number(value) if value.as_u64() == Some(1) => Some(1),
                _ => return Err("invalid delivery mainline".into()),
            };
            match state.work_items.begin_delivery_change_confirmation(
                &host, &request.context, field("review"), mainline, action["exclusive"].as_bool() == Some(true),
            ) {
                Ok(job) => {
                    spawn(state, request, WorkerPhase::Confirmation, ctx, || checked_write(writer, || {}, |check| Completion::DeliveryConfirm(job.run_checked(check))));
                    return Ok(());
                }
                Err(result) => {
                    dismiss(state);
                    Outcome::DeliveryResult { result }
                }
            }
        }
        Review if !held => {
            dismiss(state);
            match state.work_items.begin_goal_review(&host, &request.context, &request.item, &request.tip) {
                Ok(job) => {
                    spawn(state, request, WorkerPhase::Read, ctx, || Completion::Review(job.run()));
                    return Ok(());
                }
                Err(error) => Outcome::Failed { error },
            }
        }
        Confirm if !held => {
            let stale = state.work_items_goal.reply.as_ref().and_then(|reply| match &reply.outcome {
                Outcome::Ready { review, stale } if review.id == field("review") && review.context == request.context
                    && review.item == request.item && review.tip == request.tip && review.tree == field("tree")
                    && review.can_confirm => Some(*stale),
                _ => None,
            });
            let Some(stale) = stale else {
                // An uncorrelated request must not consume the actual open review.
                return Err("no matching confirmable goal review is open".into());
            };
            if stale || !pin_is_selected(state, &request) {
                dismiss(state);
                Outcome::Publication { publication: GoalPublication::Stale }
            } else {
                match state.work_items.begin_goal_confirmation(&host, &request.context, field("review"), &request.item, &request.tip, field("tree")) {
                    Ok(job) => {
                        spawn(state, request, WorkerPhase::Confirmation, ctx, || checked_write(writer, || {}, |check| Completion::Confirm(job.run_checked(check))));
                        return Ok(());
                    }
                    Err(publication) => Outcome::Publication { publication },
                }
            }
        }
        History if pin_is_selected(state, &request) => {
            let root = state.root.clone().ok_or("the local project is unavailable")?;
            dismiss(state);
            let (item, tip) = (request.item.clone(), request.tip.clone());
            spawn(state, request, WorkerPhase::Read, ctx, move || Completion::History(read_goal_history(&root, &item, &tip)));
            return Ok(());
        }
        History => Outcome::Stale,
        _ if held => Outcome::Failed {
            error: PageError::interrupted("a goal confirmation may have been recorded; do not submit it again"),
        },
        _ => Outcome::Failed { error: PageError::refused(RefusalReason::ItemNoLongerListed, "this goal action is not available") },
    };
    state.work_items_goal.reply = Some(Reply { request, outcome });
    Ok(())
}

pub(super) fn acceptance_camera(app: &mut SolveApp, ctx: &egui::Context, action: &Value) -> Result<(), String> {
    observe(app);
    if !visible(app) || closing(app, ctx) { return Ok(()); }
    let state = &mut app.tickets.work_items_goal;
    if state.page().as_deref() != action["page"].as_str() { return Ok(()); }
    let Some(Reply { request, outcome: Outcome::AcceptanceReady { review } }) = &mut state.reply else { return Ok(()) };
    if action["context"].as_str() != Some(&request.context) || action["review"].as_str() != Some(&review.id)
        || action["request"].as_str() != Some(&request.request)
    {
        return Ok(());
    }
    let motion: super::decision::CameraInput = serde_json::from_value(action["motion"].clone())
        .map_err(|_| "invalid acceptance camera action")?;
    review.update_preview(|camera, initial| super::decision::CameraMotion::from(motion).apply(camera, initial));
    ctx.request_repaint();
    Ok(())
}

fn publish_acceptance(app: &mut SolveApp, ctx: &egui::Context, request: Request, action: &Value) -> Result<(), String> {
    if !super::work_items_record::verify_shown_checkout(app) {
        return Err("the project checkout could not be verified".into());
    }
    let Some(Reply { request: previous, outcome: Outcome::AcceptanceReady { review, .. } }) =
        &app.tickets.work_items_goal.reply else { return Err("open the exact review before responding".into()) };
    if previous.context != request.context || previous.item != request.item || previous.tip != request.tip
        || action["review"].as_str() != Some(&review.id)
        || !pin_is_selected(&app.tickets, &request)
        || !app.account.record_writer_account().is_some_and(|account| account == review.actor().account)
    {
        return Err("open the exact review before responding".into());
    }
    let target = review.target_ref().to_owned();
    let Some(root) = super::work_items_record::readable_checkout(app).cloned() else {
        return Err("the project checkout could not be verified".into());
    };
    let blocker = super::work_items_record::owner_wait(app)
        .or_else(|| app.tickets.work_items.require_delivery_target_unheld(&target).err())
        .or_else(|| app.tickets.work_items_goal.delivery_holds.contains_key(&(root.clone(), target.clone()))
            .then(|| PageError::interrupted("the destination already has an unverified delivery")))
        .or_else(|| if matches!(request.operation, Operation::AcceptDeliver | Operation::AcceptLater) {
            super::session_update_blocker_error(app, root.as_path(), &target)
        } else {
            super::work_items_record::save_or_edit_busy(app, root.as_path())
        });
    if let Some(error) = blocker {
        app.tickets.work_items_goal.reply = Some(Reply { request, outcome: Outcome::Failed { error } });
        return Ok(());
    }
    let operation = request.operation;
    let reason = if operation == Operation::AcceptDecline {
        Some(action["reason"].as_str().map(str::trim).filter(|reason| !reason.is_empty() && reason.len() <= 4096)
            .ok_or("give a reason for returning this review")?.to_owned())
    } else {
        if !review.can_accept { return Err("the goal is not ready for acceptance".into()); }
        None
    };
    let checked: Vec<String> = if reason.is_some() { Vec::new() } else {
        serde_json::from_value(action["checked"].clone()).map_err(|_| "confirm the manual requirements in this review")?
    };
    let Some(Reply { outcome: Outcome::AcceptanceReady { review, .. }, .. }) = app.tickets.work_items_goal.reply.take()
        else { unreachable!("the owner validated a current acceptance review") };
    let path = root.as_path().to_owned();
    let hand_back = reason.as_ref().and_then(|reason| bound_goal_session(app, &request.item).map(|session| (session, reason.clone())));
    let unavailable = Completion::AcceptancePublish(DeliveryChangeOutcome::Uncertain {
        target: target.clone(), commit: String::new(), error: PageError::interrupted("the acceptance worker stopped before returning its result"),
    }, String::new(), None);
    let notice = (operation == Operation::AcceptDeliver).then(|| PublicationNotice {
        subject: super::work_items_record::NoticeSubject::capture(&app.tickets,
            super::work_items_record::NoticeOperation::Delivered, request.item.clone(), None),
        receipt_path: String::new(),
        reviewed_design: review.design_name.clone(),
    });
    spawn_publication(app, ctx, request, root, move |check| {
        if operation == Operation::AcceptDeliver {
            let (outcome, receipt) = review.publish(&path, &checked, check);
            return Completion::AcceptancePublish(outcome, receipt, None);
        }
        let outcome = if let Some(reason) = reason {
            review.decline(&path, &reason, check)
        } else {
            review.accept_later(&path, &checked, check)
        };
        Completion::AcceptancePublish(outcome, String::new(), hand_back)
    }, unavailable, notice);
    Ok(())
}

fn bound_goal_session(app: &mut SolveApp, item: &str) -> Option<u64> {
    if !crate::work_items_session::dispatch::ready(app) { return None; }
    let live = crate::work_items_session::context(app);
    app.work_items_session.inbox_session(&live, &app.agent_chat.conversation)
        .filter(|(goal, _)| goal == item).map(|(_, session)| session)
}
