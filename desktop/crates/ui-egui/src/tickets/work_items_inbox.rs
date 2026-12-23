//! One window-owned projection and response contract shared by the native panels.

use std::{collections::{BTreeMap, BTreeSet}, path::Path, sync::{atomic::{AtomicU64, Ordering}, mpsc}, time::{Duration, Instant}};

use intcad_project::work_items::{Actor, Git, GitError, Item, StoreError, WorkItems, check::CheckError, deliver, format, gate, kinds, panel};
use serde::{Deserialize, Serialize};

use crate::{SolveApp, account::RecordWriter, work_items_session::{self, WindowContext}};

const RECHECK: Duration = Duration::from_secs(2);
const INCOMPLETE_RECHECK: Duration = Duration::from_secs(10);
/// How many scans in a row may be overtaken by a write and simply be made again. A write the
/// Assistant makes can land during a routine scan; its usual burst is four writes close
/// together (save, integrate, publish, integrate), each of which can overtake one scan. A
/// fifth overtaken scan in a row means the records are not holding still, and the read is
/// reported incomplete like any other read that could not finish. Scans made again start at
/// once and each takes a fraction of a second, so that point is reached in about a second.
const OVERTAKEN_RETRIES: u32 = 4;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxSnapshot {
    pub generation: u64,
    pub goals: Vec<GoalProgress>,
    pub requests: Vec<HumanRequest>,
    pub read_only: bool,
    pub human_controls_ready: bool,
    /// A recorded choice's continuation did not start; the bound goal offers to continue.
    pub continuation_stalled: bool,
    /// The Assistant's chat turn, the same state its header shows; a goal's `session` says
    /// whether it belongs to that goal.
    pub assistant_turn: AssistantTurn,
    pub loaded: bool,
    pub unknown: bool,
    pub refreshing: bool,
    pub read_limited: bool,
    pub read_notice: Option<String>,
    #[cfg(feature = "test-support")]
    pub test_spawn_count: usize,
    pub last_response: Option<ResponseOutcome>,
    pub words: BTreeMap<&'static str, String>,
    pub designs: Vec<DesignChoice>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AssistantTurn {
    /// No turn runs: the conversation is at rest until the person writes again.
    #[default]
    Idle,
    /// A turn runs, including a hand-off's wait for its first turn.
    Running,
    /// The agent asked the person to allow a step, so the turn waits for them.
    WaitingForPerson,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DesignChoice { path: String, name: String }

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalProgress {
    pub goal: String,
    pub seen: String,
    pub title: String,
    pub description: String,
    pub design_name: Option<String>,
    pub design_path: Option<String>,
    pub session: Option<u64>,
    pub assistant_available: bool,
    pub current_ticket: Option<String>,
    pub editing_here: bool,
    pub legacy: bool,
    pub read_only: bool,
    /// Layout only, while a routine scan is running. Never an available result.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_layout: Option<ScanLayout>,
    pub requirements: Vec<RequirementProgress>,
    pub tasks: Vec<TaskProgress>,
    pub open_tickets: Vec<String>,
    pub satisfied: bool,
    pub acceptance_ready: bool,
    pub assistant_closure_ready: bool,
    pub unknown: bool,
    pub candidate_tree: Option<String>,
    pub reviewed_waivers: Vec<gate::ReviewedWaiver>,
    pub target: Option<DeliveryTarget>,
    pub target_choices: Vec<DeliveryTarget>,
    pub outcome: Option<RecordedOutcome>,
    #[serde(skip)]
    incomplete: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanLayout {
    outcome: Option<OutcomeKind>,
    all_tasks_integrated: bool,
    passed: usize,
    waived: usize,
    integrated: usize,
    acceptance_ready: bool,
    assistant_closure_ready: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TaskProgress {
    pub item: String,
    pub title: String,
    pub integrated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DeliveryTarget {
    pub name: String,
    pub destination: panel::DeliveryDestination,
    #[serde(skip)]
    reference: String,
    tip: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RequirementProgress {
    pub item: String,
    pub seen: Option<String>,
    pub title: String,
    pub description: String,
    pub verdict: Verdict,
    pub measured: Option<f64>,
    /// The page reads the measured extents under this name.
    #[serde(rename = "extentsMm")]
    pub extents_mm: Option<[f64; 3]>,
    pub waiver: Option<String>,
    pub source: Option<kinds::Source>,
    pub confirmed: Option<bool>,
    pub constraint: Option<Constraint>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Constraint {
    Manual,
    Volume { design: String, max_mm3: f64 },
    Envelope { design: String, max_mm: [f64; 3] },
}

impl From<Constraint> for kinds::Constraint {
    fn from(value: Constraint) -> Self {
        match value {
            Constraint::Manual => Self::Manual,
            Constraint::Volume { design, max_mm3 } => Self::VolumeLimit { path: design, max_mm3 },
            Constraint::Envelope { design, max_mm } => Self::Envelope { path: design, max_mm },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Verdict { Pending, Pass, Miss, Waived, Uncovered, Unknown }

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RecordedOutcome {
    pub kind: OutcomeKind,
    pub actor: Option<String>,
    pub at: Option<String>,
    pub destination: Option<String>,
    pub delivery: Option<DeliveredVersion>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveredVersion {
    commit: String,
    path: String,
    target: String,
    tip: String,
    design_name: Option<String>,
    design_path: Option<String>,
    evidence: Option<panel::DeliveryEvidence>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OutcomeKind { Closed, Delivered, Undone, Returned }

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HumanRequest {
    pub item: String,
    pub seen: String,
    pub goal: String,
    pub title: String,
    pub description: String,
    pub kind: RequestKind,
    pub alternatives: Vec<kinds::Alternative>,
    pub answerable: bool,
    pub source: Option<kinds::Source>,
    pub constraint: Option<Constraint>,
    pub edited: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RequestKind { Confirm, Choose, SetTarget, Carry }

/// Constructed by native panels after their own admission checks.
pub struct HumanResponse {
    pub generation: u64,
    pub item: String,
    pub seen: String,
    pub goal: String,
    pub action: HumanAction,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum HumanAction {
    Confirm,
    Edit { title: String, constraint: Constraint },
    #[serde(rename_all = "camelCase")]
    Unlink { goal_seen: String },
    Carry,
    Choose { alternative: String, reason: String, waive: Option<kinds::Waiver> },
    /// The person takes none of the decision's options. Nothing is excused.
    Decline { reason: String },
    SetTarget { name: String },
    OpenItem,
}

impl HumanAction {
    fn operation(&self) -> &'static str {
        match self {
            Self::Confirm => "confirm",
            Self::Edit { .. } => "edit",
            Self::Unlink { .. } => "unlink",
            Self::Carry => "carry",
            Self::Choose { .. } => "choose",
            Self::Decline { .. } => "decline",
            Self::SetTarget { .. } => "setTarget",
            Self::OpenItem => "open",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ResponseError { SignIn, Changed, Busy, Unavailable, Refused, Uncertain }

impl ResponseError {
    pub fn message_key(self) -> &'static str {
        match self {
            Self::SignIn => "ui.tickets_sign_in_to_change",
            Self::Changed => "ui.work_items_inbox_changed",
            Self::Busy => "ui.work_items_inbox_busy",
            Self::Unavailable => "ui.work_items_inbox_unavailable",
            Self::Refused => "ui.work_items_inbox_refused",
            Self::Uncertain => "ui.work_items_decision_uncertain",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResponseOutcome {
    pub item: String,
    pub goal: String,
    pub operation: &'static str,
    pub submission: Option<String>,
    /// The chosen alternative's id, as the record names it.
    pub option: Option<String>,
    /// The chosen alternative's title, for the continuation turn's plain sentence.
    pub option_title: Option<String>,
    /// For a decline: the decision's title and the reason the person gave (which may be empty),
    /// so the continuation turn can say what was turned down and why. The page does not need it.
    #[serde(skip)]
    pub declined: Option<(String, String)>,
    pub error: Option<ResponseError>,
    pub skipped_goals: Vec<String>,
}

#[derive(Clone, PartialEq)]
struct Scope {
    live: WindowContext,
    session: Option<(String, u64)>,
    writer: Option<RecordWriter>,
    assistant_available: bool,
}

#[derive(Default)]
pub(super) struct State {
    requested: bool,
    scope: Option<Scope>,
    snapshot: InboxSnapshot,
    continuation_stalled: bool,
    refs: Option<Refs>,
    next: Option<Instant>,
    reading: Option<(u64, mpsc::Receiver<Result<Scan, StoreError>>)>,
    /// Scans in a row that ended as [`Scan::Overtaken`]; any other scan result clears it.
    overtaken: u32,
    #[cfg(feature = "test-support")]
    overtaken_total: u32,
    #[cfg(feature = "test-support")]
    hold_next_read: Option<ReadHold>,
    writing: Option<(Scope, super::WorkItemsRootKey, mpsc::Receiver<ResponseOutcome>)>,
    decision: Option<super::decision::Review>,
    retired_decision_read: Option<super::decision::ReviewRead>,
    /// Answers to decisions recorded while no Assistant conversation was open for their goal, by
    /// project and goal: what the Assistant is to be told. Each goal's next hand-off carries its
    /// own, once. The project is the main checkout, the same from a contribution copy, so a copy
    /// of the repository elsewhere with the same goal ids keeps nothing of this one's.
    unannounced: std::collections::BTreeMap<(std::path::PathBuf, String), String>,
    #[cfg(feature = "test-support")]
    fail_next_read_arg: Option<String>,
}

impl State {
    /// The title of the latest recorded choice for this goal, while its continuation is retried.
    pub(super) fn last_chosen_title(&self, goal: &str) -> Option<String> {
        self.snapshot.last_response.as_ref()
            .filter(|response| response.goal == goal && response.operation == "choose" && response.error.is_none())
            .and_then(|response| response.option_title.clone())
    }

    /// The decision title and reason of the latest recorded decline for this goal, while its
    /// continuation is retried.
    pub(super) fn last_declined(&self, goal: &str) -> Option<(String, String)> {
        self.snapshot.last_response.as_ref()
            .filter(|response| response.goal == goal && response.operation == "decline" && response.error.is_none())
            .and_then(|response| response.declined.clone())
    }

    /// Whether this window's human controls can answer a request right now.
    pub(super) fn human_controls_ready(&self) -> bool {
        self.scope.as_ref().is_some_and(|scope| scope.live.copy().is_some())
    }

    /// The one predicate behind both the human handler and Work Items readiness: the inbox is
    /// loaded, not mid-read or mid-write, writable, bound to this goal (and session when given),
    /// and the goal's row is complete and writable. An item the scan could not read makes the
    /// row incomplete, so neither this predicate nor the human handler answers for the goal.
    pub(super) fn goal_ready(&self, goal: &str, session: Option<u64>) -> bool {
        let Some(scope) = &self.scope else { return false };
        if scope.writer.is_none() || !self.snapshot.loaded {
            return false;
        }
        // Readiness pins the bound session; the human handler accepts a response for a goal the
        // panel serves even before a conversation is bound.
        if let Some(number) = session
            && scope.session.as_ref() != Some(&(goal.to_owned(), number))
        {
            return false;
        }
        self.snapshot.goals.iter().find(|row| row.goal == goal)
            .is_some_and(|row| !row.incomplete && !row.legacy && !row.read_only)
    }

    /// Whether the loaded, writable inbox of the current generation serves this exact bound
    /// session and holds the goal's complete, writable human controls.
    pub(super) fn goal_controls_ready(&self, goal: &str, session: u64) -> bool {
        self.goal_ready(goal, Some(session))
    }

    pub(super) fn decision_open(&self) -> bool {
        self.decision.as_ref().is_some_and(|review| review.visible)
    }

    pub(super) fn records_changed(&mut self) {
        self.snapshot.generation = generation();
        self.refs = None;
        self.next = None;
    }

    pub(super) fn writing_checkout(&self) -> Option<&super::WorkItemsRootKey> {
        self.writing.as_ref().map(|(_, checkout, _)| checkout)
    }

    pub(super) fn has_separate_main(&self) -> bool {
        self.scope.as_ref().and_then(|scope| scope.live.separate_main()).is_some()
    }
}

type Refs = Vec<(String, String)>;

/// Fail one matching Git call in the next inbox worker without changing any refs.
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub fn test_fail_next_inbox_git_read(app: &mut SolveApp, argument: &str) {
    app.tickets.work_items_inbox.fail_next_read_arg = Some(argument.to_owned());
}

/// Host tests: hold the inbox mid-read without any result, so readiness can be checked during a
/// routine probe.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_stalled_inbox_read(app: &mut SolveApp) {
    let state = &mut app.tickets.work_items_inbox;
    let (send, read) = mpsc::channel();
    std::mem::forget(send);
    state.reading = Some((state.snapshot.generation, read));
}

/// Host tests: a person's inbox response is in flight, so the snapshot is no longer loaded
/// while the frame's readiness atomics still name the generation it held (`apply_human`).
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub fn test_response_in_flight(app: &mut SolveApp) {
    app.tickets.work_items_inbox.snapshot.loaded = false;
}

/// Host tests: the worker's side of a read held before its final probe (reached, release).
#[cfg(feature = "test-support")]
type ReadHold = (mpsc::Sender<()>, mpsc::Receiver<()>);

/// Feed the owner a scan that was overtaken: the records changed while it was being read.
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub fn test_overtaken_inbox_read(app: &mut SolveApp, ctx: &egui::Context) {
    // The scope is settled first, as `poll` settles it, so the result is for this generation.
    observe(app);
    let state = &mut app.tickets.work_items_inbox;
    let (send, read) = mpsc::channel();
    send.send(Ok(Scan::Overtaken)).unwrap();
    state.reading = Some((state.snapshot.generation, read));
    poll(app, ctx);
}

/// Host tests: how many scans this window has seen overtaken.
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub fn test_overtaken_inbox_reads(app: &SolveApp) -> u32 {
    app.tickets.work_items_inbox.overtaken_total
}

/// Host tests: whether a scan is in flight right now.
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub fn test_inbox_read_in_flight(app: &SolveApp) -> bool {
    app.tickets.work_items_inbox.reading.is_some()
}

/// Host tests: start a full scan on the next poll and hold its worker after it has read the
/// records and before its final probe. `reached` fires when it is held; sending on the returned
/// sender lets it finish.
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub fn test_hold_next_inbox_read(app: &mut SolveApp) -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
    let (reached, reached_rx) = mpsc::channel();
    let (release, release_rx) = mpsc::channel();
    let state = &mut app.tickets.work_items_inbox;
    state.hold_next_read = Some((reached, release_rx));
    state.refs = None;
    state.next = None;
    (reached_rx, release)
}

/// Feed the owner the error returned by a timed-out final ref probe.
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub fn test_final_probe_timeout(app: &mut SolveApp, ctx: &egui::Context) {
    let state = &mut app.tickets.work_items_inbox;
    let (send, read) = mpsc::channel();
    send.send(Err(StoreError::Git(GitError::ReadLimited))).unwrap();
    state.reading = Some((state.snapshot.generation, read));
    poll(app, ctx);
}

/// How one inbox scan ended.
enum Scan {
    /// The records are the ones the last scan read.
    Unchanged,
    /// A complete reading of the records as they were throughout the scan.
    Read(Box<Projection>),
    /// The records changed while they were being read (a write landed during the scan), so
    /// what was read describes no single state of the project. Nothing is wrong with the
    /// project and nothing could not be read: the scan only has to be made again.
    Overtaken,
}

struct Projection {
    refs: Refs,
    goals: Vec<GoalProgress>,
    requests: Vec<HumanRequest>,
    unknown: bool,
    incomplete: bool,
    limited: bool,
    designs: Vec<DesignChoice>,
    #[cfg(feature = "test-support")]
    spawn_count: usize,
}

fn scope(app: &mut SolveApp) -> Scope {
    let live = work_items_session::context(app);
    let session = app.work_items_session.inbox_session(&live, &app.agent_chat.conversation);
    let writer = app.account.record_writer();
    Scope { live, session, writer, assistant_available: work_items_session::dispatch::panel_available(app) }
}

fn generation() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn observe(app: &mut SolveApp) {
    let live = scope(app);
    let state = &mut app.tickets.work_items_inbox;
    if state.scope.as_ref() != Some(&live) {
        if let Some(mut review) = state.decision.take() {
            state.retired_decision_read = review.release_read();
            if let Some(rail) = review.previous_rail { app.preferences.right_rail_open = rail; }
        }
        state.snapshot = InboxSnapshot { generation: generation(), read_only: live.writer.is_none(), ..Default::default() };
        state.continuation_stalled = false;
        state.refs = None;
        state.next = None;
        state.scope = Some(live);
    }
}

/// Whether the goal's work is done and the person can review it as it stands. Handing such a
/// goal to the Assistant gives it nothing to do: a new save would make a version the person has
/// not reviewed, and what they excused for the reviewed version would not cover it.
///
/// The work is done when every ticket under the goal is included, or when a person excused a
/// requirement for the version as it is (which needs no ticket). A requirement that merely
/// passes does not count on its own: a new goal whose untouched design already meets a limit
/// still asks for the change the person described.
pub fn goal_work_awaits_review(app: &SolveApp, goal: &str) -> bool {
    app.tickets.work_items_inbox.snapshot.goals.iter().find(|row| row.goal == goal).is_some_and(|row| {
        // A goal the Assistant closed is as finished as one it left open; one that was delivered,
        // undone or returned for changes is not waiting for this review.
        let closed = row.outcome.as_ref().is_some_and(|outcome| matches!(outcome.kind, OutcomeKind::Closed));
        let open = row.outcome.is_none() || closed;
        let waived = row.requirements.iter().any(|requirement| requirement.confirmed == Some(true) && requirement.verdict == Verdict::Waived);
        let included = !row.tasks.is_empty() && row.tasks.iter().all(|task| task.integrated);
        (row.acceptance_ready || closed) && open && !row.unknown && (waived || included)
    })
}

/// Take what the Assistant was not yet told about this goal: the answers a person recorded while
/// no conversation was open for it. The hand-off that takes them tells the Assistant.
pub fn take_unannounced_answers(app: &mut SolveApp, goal: &str) -> Option<String> {
    let key = unannounced_key(&app.tickets.work_items_inbox, goal)?;
    app.tickets.work_items_inbox.unannounced.remove(&key)
}

/// The answers kept for this goal's next hand-off, still kept.
pub fn unannounced_answers<'a>(app: &'a SolveApp, goal: &str) -> Option<&'a str> {
    let state = &app.tickets.work_items_inbox;
    state.unannounced.get(&unannounced_key(state, goal)?).map(String::as_str)
}

/// The goal in the project this window's inbox reads. No project, no key: nothing is kept.
fn unannounced_key(state: &State, goal: &str) -> Option<(std::path::PathBuf, String)> {
    let project = state.scope.as_ref()?.live.project()?.to_path_buf();
    Some((project, goal.to_owned()))
}

/// Keep an answer for its goal's next hand-off, after any the goal already holds. Each goal keeps
/// its own: answering another goal's decision meanwhile loses nothing.
fn keep_unannounced_answer(app: &mut SolveApp, goal: String, answer: String) {
    let state = &mut app.tickets.work_items_inbox;
    let Some(key) = unannounced_key(state, &goal) else { return };
    state.unannounced.entry(key)
        .and_modify(|text| { text.push('\n'); text.push_str(&answer); })
        .or_insert(answer);
}

/// Host tests: keep an answer exactly as one recorded without a conversation is kept.
#[cfg(feature = "test-support")]
pub fn test_keep_unannounced_answer(app: &mut SolveApp, goal: &str, answer: &str) {
    keep_unannounced_answer(app, goal.to_owned(), answer.to_owned());
}

/// Remember whether the last recorded choice's continuation started.
pub fn note_continuation_stalled(app: &mut SolveApp, stalled: bool) {
    app.tickets.work_items_inbox.continuation_stalled = stalled;
}

/// Ask for the shared projection and return only the last owner-reconciled snapshot.
pub(super) fn page(app: &mut SolveApp) -> InboxSnapshot {
    observe(app);
    app.tickets.work_items_inbox.requested = true;
    let state = &app.tickets.work_items_inbox;
    let mut snapshot = state.snapshot.clone();
    // The chat's own turn, as its header reads it: an approval prompt waits for the person even
    // while the agent's state is busy, and a hand-off's wait for its first turn is already running.
    snapshot.assistant_turn = if app.agent_chat.waiting() > 0 {
        AssistantTurn::WaitingForPerson
    } else if app.agent_chat.goal_handoff.is_some()
        || matches!(app.agent_chat.state(), crate::agent_chat::State::Busy | crate::agent_chat::State::Starting)
    {
        AssistantTurn::Running
    } else {
        AssistantTurn::Idle
    };
    snapshot.human_controls_ready = state.scope.as_ref().is_some_and(|scope| scope.live.copy().is_some());
    snapshot.continuation_stalled = state.continuation_stalled;
    snapshot.words = request_words();
    for goal in &mut snapshot.goals {
        if goal.outcome.as_ref().and_then(|outcome| outcome.delivery.as_ref())
            .is_some_and(|delivery| app.tickets.work_items_goal.holds_delivery(&delivery.target))
        {
            suppress_goal_success(goal);
        }
    }
    if state.reading.is_some() || state.writing.is_some() {
        snapshot.refreshing = true;
        snapshot.loaded = false;
        for goal in &mut snapshot.goals {
            if !goal.unknown {
                goal.scan_layout = Some(ScanLayout {
                    outcome: goal.outcome.as_ref().map(|outcome| outcome.kind),
                    all_tasks_integrated: goal.tasks.iter().all(|task| task.integrated),
                    passed: goal.requirements.iter().filter(|row| row.confirmed == Some(true) && row.verdict == Verdict::Pass).count(),
                    waived: goal.requirements.iter().filter(|row| row.confirmed == Some(true) && row.verdict == Verdict::Waived).count(),
                    integrated: goal.tasks.iter().filter(|task| task.integrated).count(),
                    acceptance_ready: goal.acceptance_ready,
                    assistant_closure_ready: goal.assistant_closure_ready,
                });
            }
        }
        suppress_success(&mut snapshot);
    }
    for request in &mut snapshot.requests {
        request.answerable &= snapshot.loaded && !snapshot.read_only;
    }
    snapshot
}

fn request_words() -> BTreeMap<&'static str, String> {
    [
        ("confirm", "ui.work_items_inbox_confirm"),
        ("edit", "ui.work_items_requirement_edit"),
        ("unlink", "ui.work_items_requirement_unlink"),
        ("unlinkConfirm", "ui.work_items_requirement_unlink_confirm"),
        ("carry", "ui.work_items_inbox_carry"),
        ("review", "ui.work_items_decision_review"),
        ("target", "ui.work_items_goal_choose_destination"),
        ("workItemsAcceptMain", "ui.work_items_accept_main"),
        ("workItemsAcceptRedirected", "ui.work_items_accept_redirected"),
        ("workItemsAcceptDestinationAmbiguous", "ui.work_items_accept_destination_ambiguous"),
        ("open", "ui.work_items_inbox_open"),
        ("edited", "ui.work_items_inbox_edited"),
        ("automatic", "ui.work_items_inbox_automatic"),
        ("manual", "ui.work_items_inbox_manual"),
        ("save", "ui.work_items_save"),
        ("cancel", "ui.work_items_requirement_cancel"),
        ("title", "ui.work_items_requirement_title"),
        ("description", "ui.work_items_description"),
        ("type", "ui.work_items_inbox_check_type"),
        ("design", "ui.work_items_handoff_design"),
        ("volume", "ui.work_items_inbox_volume"),
        ("envelope", "ui.work_items_inbox_envelope"),
        ("units", "ui.work_items_inbox_units"),
        ("axisX", "ui.work_items_inbox_axis_x"),
        ("axisY", "ui.work_items_inbox_axis_y"),
        ("axisZ", "ui.work_items_inbox_axis_z"),
        ("recorded", "ui.work_items_inbox_recorded"),
        ("partial", "ui.work_items_requirement_carry_needed"),
        ("changed", "ui.work_items_inbox_changed"),
        ("signIn", "ui.tickets_sign_in_to_change"),
        ("busy", "ui.work_items_inbox_busy"),
        ("unavailable", "ui.work_items_inbox_unavailable"),
        ("refused", "ui.work_items_inbox_refused"),
        ("uncertain", "ui.work_items_decision_uncertain"),
    ].into_iter().map(|(name, id)| (name, crate::i18n::tr_reading(id).to_owned())).collect()
}

fn suppress_success(snapshot: &mut InboxSnapshot) {
    snapshot.unknown = true;
    for goal in &mut snapshot.goals {
        suppress_goal_success(goal);
    }
}

fn suppress_goal_success(goal: &mut GoalProgress) {
    goal.unknown = true;
    goal.satisfied = false;
    goal.acceptance_ready = false;
    goal.assistant_closure_ready = false;
    goal.outcome = None;
    goal.candidate_tree = None;
    goal.reviewed_waivers.clear();
    for task in &mut goal.tasks {
        task.integrated = false;
    }
    // A routine scan keeps the last displayed measurements marked unverified.
    // A completed failed read has no scan layout and clears them.
    if goal.scan_layout.is_some() { return; }
    for requirement in &mut goal.requirements {
        if requirement.verdict != Verdict::Pending {
            requirement.verdict = Verdict::Unknown;
            requirement.waiver = None;
            requirement.measured = None;
            requirement.extents_mm = None;
        }
    }
}

fn read_failed(state: &mut State, limited: bool) {
    state.snapshot.generation = generation();
    state.snapshot.loaded = true;
    state.snapshot.read_limited = limited;
    state.snapshot.read_notice = Some(crate::i18n::tr_reading("ui.work_items_inbox_incomplete").into());
    suppress_success(&mut state.snapshot);
    for goal in &mut state.snapshot.goals {
        goal.incomplete = true;
        goal.read_only = true;
    }
    state.refs = None;
}

pub(super) fn poll(app: &mut SolveApp, ctx: &egui::Context) {
    if !app.tickets.work_items_inbox.requested {
        return;
    }
    observe(app);
    let state = &mut app.tickets.work_items_inbox;
    if let Some(review) = &mut state.decision { review.poll(ctx); }
    if let Some(read) = &state.retired_decision_read {
        if matches!(read.try_recv(), Err(mpsc::TryRecvError::Empty)) {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else {
            state.retired_decision_read = None;
        }
    }
    if let Some((owner, _, reader)) = &state.writing {
        match reader.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(50));
                return;
            }
            result => {
                let mut recorded_decision = false;
                let mut bound_decision = false;
                let mut dismissed_decision = false;
                if state.scope.as_ref() == Some(owner) {
                    let abandoned_review = state.decision.as_ref().filter(|review| review.choosing);
                    let response = result.unwrap_or_else(|_| ResponseOutcome {
                        item: abandoned_review.map_or_else(String::new, |review| review.request.item.clone()),
                        goal: abandoned_review.map_or_else(String::new, |review| review.goal.goal.clone()),
                        operation: abandoned_review.map_or("", |_| "choose"),
                        submission: abandoned_review.map(|review| review.id.clone()),
                        option: None,
                        option_title: None,
                        declined: None,
                        error: Some(if abandoned_review.is_some() { ResponseError::Uncertain } else { ResponseError::Unavailable }),
                        skipped_goals: Vec::new(),
                    });
                    if let Some(review) = &mut state.decision
                        && review.choosing && matches!(response.operation, "choose" | "decline")
                        && response.goal == review.goal.goal && response.item == review.request.item
                        && response.submission.as_deref() == Some(&review.id)
                    {
                        review.choosing = false;
                        dismissed_decision = !review.visible;
                        recorded_decision = response.error.is_none();
                        bound_decision = recorded_decision && owner.session.as_ref()
                            .is_some_and(|(goal, _)| goal == &response.goal);
                    }
                    state.snapshot.last_response = Some(response);
                }
                let chosen_title = state.snapshot.last_response.as_ref().and_then(|response| response.option_title.clone());
                let declined = state.snapshot.last_response.as_ref()
                    .filter(|response| response.operation == "decline" && response.error.is_none())
                    .and_then(|response| response.declined.clone());
                let answered_goal = state.snapshot.last_response.as_ref().map(|response| response.goal.clone());
                state.writing = None;
                state.refs = None;
                state.next = None;
                super::work_items_record::read_again(app);
                if recorded_decision || dismissed_decision {
                    close_decision(app);
                    // Name the choice by its title; the id is not a person's word.
                    let locale = crate::i18n::Locale::for_language(&app.preferences.language);
                    let chose = |words: &str| chosen_title.as_ref().map(|title| locale.format(words, &[("option", title.as_str())]));
                    if bound_decision {
                        let prompt = match &declined {
                            Some(declined) => declined_continuation(app, declined),
                            None => chose("ui.work_items_decision_continue")
                                .unwrap_or_else(|| crate::i18n::tr_reading("ui.work_items_continue_goal").to_owned()),
                        };
                        crate::agent_chat::queue_goal_continuation_with(app, prompt);
                    } else if recorded_decision {
                        // No conversation is open for this goal, so nothing continues by itself.
                        // The answer waits for the goal's next hand-off, which tells the Assistant:
                        // a choice as a fact (that hand-off says what to do), a decline as it is.
                        let answer = match &declined {
                            Some(declined) => Some(declined_continuation(app, declined)),
                            None => chose("ui.work_items_decision_chosen_earlier"),
                        };
                        if let (Some(goal), Some(answer)) = (answered_goal, answer) {
                            keep_unannounced_answer(app, goal, answer);
                        }
                        let words = if declined.is_some() { "ui.work_items_decision_declined" } else { "ui.work_items_decision_recorded" };
                        crate::agent_chat::notify(app, crate::i18n::Phrase::id(words), false);
                    }
                }
                ctx.request_repaint();
                return;
            }
        }
    }
    if let Some((requested, reader)) = &state.reading {
        let result = reader.try_recv();
        if matches!(result, Err(mpsc::TryRecvError::Empty)) {
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        }
        let mut again = false;
        if *requested == state.snapshot.generation {
            if !matches!(result, Ok(Ok(Scan::Overtaken))) {
                state.overtaken = 0;
            }
            match result {
                Ok(Ok(Scan::Read(data))) => {
                    let mut data = *data;
                    state.snapshot.generation = generation();
                    if data.incomplete {
                        for previous in &state.snapshot.goals {
                            if !data.goals.iter().any(|goal| goal.goal == previous.goal)
                                && data.refs.iter().any(|(name, _)| name == &WorkItems::task_ref_for(&previous.goal))
                            {
                                data.goals.push(GoalProgress { incomplete: true, read_only: true, ..previous.clone() });
                                data.requests.extend(state.snapshot.requests.iter().filter(|request| request.goal == previous.goal).cloned());
                            }
                        }
                    }
                    state.snapshot.goals = data.goals;
                    state.snapshot.requests = data.requests;
                    state.snapshot.designs = data.designs;
                    state.snapshot.unknown = data.unknown || data.incomplete;
                    state.snapshot.loaded = true;
                    state.snapshot.read_limited = data.limited;
                    state.snapshot.read_notice = data.incomplete.then(|| crate::i18n::tr_reading("ui.work_items_inbox_incomplete").into());
                    #[cfg(feature = "test-support")]
                    { state.snapshot.test_spawn_count = data.spawn_count; }
                    if data.incomplete {
                        for goal in state.snapshot.goals.iter_mut().filter(|goal| goal.unknown || goal.incomplete) {
                            suppress_goal_success(goal);
                        }
                    }
                    state.refs = (!data.incomplete).then_some(data.refs);
                }
                Ok(Ok(Scan::Unchanged)) => {}
                Ok(Ok(Scan::Overtaken)) => {
                    state.overtaken += 1;
                    #[cfg(feature = "test-support")]
                    { state.overtaken_total += 1; }
                    // A write landed while this scan was reading. That is no failure to read:
                    // the last complete reading stays exactly as it is, as it does between any
                    // write and the next scan, and the scan is made again at once. Every write
                    // checks the records themselves, never this reading. With no complete
                    // reading to keep, or when scan after scan is overtaken, it is an incomplete
                    // read as before.
                    let complete = state.snapshot.loaded && state.snapshot.read_notice.is_none();
                    if complete && state.overtaken <= OVERTAKEN_RETRIES {
                        again = true;
                    } else {
                        state.overtaken = 0;
                        read_failed(state, false);
                    }
                }
                result => read_failed(state, matches!(result, Ok(Err(StoreError::Git(GitError::ReadLimited))))),
            }
        }
        state.reading = None;
        let delay = if again {
            Duration::ZERO
        } else if state.snapshot.read_notice.is_some() {
            INCOMPLETE_RECHECK
        } else {
            RECHECK
        };
        state.next = Some(Instant::now() + delay);
    }
    let Some(scope) = state.scope.clone().filter(|scope| scope.live.copy().is_some()) else { return };
    let now = Instant::now();
    if state.next.is_none_or(|next| next <= now) {
        let (send, read) = mpsc::channel();
        let known = state.refs.clone();
        #[cfg(feature = "test-support")]
        let fail_next_read_arg = state.fail_next_read_arg.take();
        #[cfg(feature = "test-support")]
        let hold = state.hold_next_read.take();
        #[cfg(not(feature = "test-support"))]
        let hold = ();
        state.next = Some(now + RECHECK);
        if std::thread::Builder::new().name("work-items-inbox".into()).spawn(move || {
            #[cfg(feature = "test-support")]
            if let Some(argument) = fail_next_read_arg {
                intcad_project::work_items::git::set_test_fail_command_after(&argument, 0);
            }
            let _ = send.send(load(&scope, known.as_ref(), hold));
        }).is_ok() {
            state.reading = Some((state.snapshot.generation, read));
        } else {
            read_failed(state, false);
            state.next = Some(now + INCOMPLETE_RECHECK);
        }
    }
    let delay = if state.reading.is_some() {
        Duration::from_millis(50)
    } else {
        state.next.map_or(RECHECK, |next| next.saturating_duration_since(now))
    };
    ctx.request_repaint_after(delay);
}

#[cfg(feature = "test-support")]
type LoadHold = Option<ReadHold>;
#[cfg(not(feature = "test-support"))]
type LoadHold = ();

fn load(scope: &Scope, known: Option<&Refs>, hold: LoadHold) -> Result<Scan, StoreError> {
    #[cfg(feature = "test-support")]
    intcad_project::work_items::git::reset_test_spawn_count();
    let copy = scope.live.copy().expect("inbox read has a copy");
    let store = WorkItems::open_evidence_read(copy.root())?;
    let git = &store.git().clone().for_inbox_read();
    let patterns = ["refs/heads", "refs/intcad/candidates"];
    let refs = git.refs(&patterns)?;
    if known == Some(&refs) {
        return Ok(Scan::Unchanged);
    }
    let (tasks, inventory_limited) = gate::inbox_tasks(git, &refs).map_err(check_error)?;
    let (branches, destinations_limited) = match git.direct_history_branches("refs/heads") {
        Ok(branches) => (branches, false),
        Err(GitError::ReadLimited) => (Vec::new(), true),
        Err(error) => return Err(error.into()),
    };
    let mut limited = inventory_limited || destinations_limited;
    let main = git.main_worktree_ref()?;
    let branches: Vec<_> = branches.into_iter()
        .filter(|(reference, _)| kinds::valid_delivery_target(reference)).collect();
    let items: BTreeMap<_, _> = tasks.iter().map(|task| (task.id.as_str(), task)).collect();
    let mut history = BTreeMap::new();
    let mut incomplete_history = BTreeSet::new();
    for (_, tip) in &branches {
        if history.contains_key(tip) || incomplete_history.contains(tip) { continue; }
        match deliver::inbox_history_items(git, tip) {
            Ok(ids) => { history.insert(tip.clone(), ids); }
            Err(error) => {
                incomplete_history.insert(tip.clone());
                limited |= matches!(error, deliver::DeliveryError::Git(GitError::ReadLimited));
            }
        }
    }
    let targets: Vec<_> = branches.into_iter().map(|(reference, tip)| DeliveryTarget {
        destination: panel::DeliveryDestination::read(git, &reference, &tip, main.as_deref()),
        name: reference.trim_start_matches("refs/heads/").into(), reference, tip,
    }).collect();
    let mut waivers = Vec::new();
    let mut incomplete_waivers = BTreeSet::new();
    for (decision, result) in gate::waiver_reads(git, &tasks) {
        match result {
            Ok(waiver) => waivers.push(waiver),
            Err(error) => {
                limited |= matches!(error, CheckError::Git(GitError::ReadLimited));
                incomplete_waivers.extend(decision.links.iter().filter(|link| link.rel == "resolves").map(|link| &link.id));
            }
        }
    }
    let mut goals = Vec::new();
    let mut requests = Vec::new();
    let mut edited_pending = BTreeMap::new();
    let mut unknown = false;
    let mut incomplete = !incomplete_waivers.is_empty() || !incomplete_history.is_empty() || tasks.iter().any(|task| task.item.is_none());
    for found in tasks.iter().filter(|found| found.item.as_ref().is_some_and(|item| item.kind == "goal")) {
        let item = found.item.as_ref().expect("local goal");
        let first_request = requests.len();
        let goal_spec = found.bytes.as_deref().and_then(|bytes| kinds::goal(bytes).ok());
        let mut legacy = goal_spec.as_ref().is_some_and(|spec| spec.delivery_target.is_none());
        let mut read_only = goal_spec.is_none();
        let target = goal_spec.as_ref().and_then(|spec| spec.delivery_target.as_deref())
            .and_then(|reference| targets.iter().find(|target| target.reference == reference)).cloned();
        let gate = if inventory_limited { None } else {
            match gate::evaluate_inbox_tip(git, found, &tasks, &waivers) {
                Ok(report) => Some(report),
                Err(error) => {
                    limited |= matches!(error, CheckError::Git(GitError::ReadLimited));
                    None
                }
            }
        };
        let unreadable_items = gate.as_ref().is_some_and(|gate| !gate.unreadable_items.is_empty());
        let mut goal_unknown = !incomplete_history.is_empty() || unreadable_items;
        // Historical outcomes can be incomplete on another destination without making
        // this goal's exact request revision or its own destination unreadable.
        let mut goal_incomplete = destinations_limited || goal_spec.is_none()
            || gate.as_ref().is_none_or(|gate| !gate.current)
            || target.as_ref().is_some_and(|target| incomplete_history.contains(&target.tip));
        // A completed scan whose bounded inventory holds an item it cannot read cannot vouch
        // for this goal: the row is incomplete, not merely unknown, so no response answers it.
        goal_incomplete |= unreadable_items;
        let mut outstanding = false;
        let (linked, mut related) = gate::goal_scope(&tasks, item);
        if let Some(report) = &gate {
            related.extend(report.unintegrated_tickets.iter().cloned());
        }
        let mut requirements = Vec::new();
        for link in item.links.iter().filter(|link| link.rel == "requires") {
            let definition = items.get(link.id.as_str()).and_then(|found| {
                let item = found.item.as_ref()?;
                if item.kind != "requirement" { return None }
                let spec = kinds::requirement(found.bytes.as_deref()?).ok()?;
                Some((found, item, spec))
            });
            let evidence = gate.as_ref().and_then(|gate| gate.requirements.iter().find(|(id, _, _)| id == &link.id));
            // The format is a property of the definition and carried records, even
            // if a gate read failed. An unreadable link cannot authorize panel writes.
            let embedded = if definition.is_none() {
                match git.blob(&found.tip, &Item::path(&link.id)) {
                    Ok(Some(bytes)) => format::parse_item(&bytes).ok().zip(kinds::requirement(&bytes).ok())
                        .filter(|(item, _)| item.id == link.id && item.kind == "requirement"),
                    Err(GitError::ReadLimited) => {
                        limited = true;
                        None
                    }
                    _ => None,
                }
            } else { None };
            legacy |= embedded.is_some() && !items.contains_key(link.id.as_str());
            read_only |= definition.is_none();
            let (mut verdict, mut waiver) = match evidence.map(|(_, verdict, _)| verdict) {
                Some(gate::RequirementVerdict::Pass) => (Verdict::Pass, None),
                Some(gate::RequirementVerdict::Miss) => (Verdict::Miss, None),
                Some(gate::RequirementVerdict::Waived { decision }) => (Verdict::Waived, Some(decision.clone())),
                Some(gate::RequirementVerdict::Pending) => (Verdict::Pending, None),
                Some(gate::RequirementVerdict::Uncovered(_) | gate::RequirementVerdict::NotInCandidate | gate::RequirementVerdict::NeedsCarry) => (Verdict::Uncovered, None),
                Some(gate::RequirementVerdict::MissingTaskBranch) if embedded.is_some() => (Verdict::Uncovered, None),
                _ => (Verdict::Unknown, None),
            };
            if let Some((definition, req, spec)) = &definition {
                let action = if spec.state == kinds::RequirementState::Pending {
                    verdict = Verdict::Pending;
                    waiver = None;
                    Some(RequestKind::Confirm)
                } else if matches!(evidence.map(|(_, verdict, _)| verdict),
                    Some(gate::RequirementVerdict::NotInCandidate | gate::RequirementVerdict::NeedsCarry))
                {
                    Some(RequestKind::Carry)
                } else {
                    None
                };
                if let Some(kind) = action {
                    outstanding = true;
                    let mut row = request(item, definition, req, kind, Vec::new());
                    row.source = spec.source.clone();
                    row.constraint = Some(constraint_of(spec));
                    if kind == RequestKind::Confirm {
                        row.edited = *edited_pending.entry(&req.id).or_insert_with(|| {
                            git.text(&["log", "-1", "--no-show-signature", "--format=%s", &definition.tip, "--", &Item::path(&req.id)])
                                .is_ok_and(|subject| subject.starts_with("Work Items: edit "))
                        });
                    }
                    requests.push(row);
                }
            }
            goal_unknown |= verdict == Verdict::Unknown;
            goal_incomplete |= definition.is_none() && embedded.is_none();
            let measurement = evidence.and_then(|(_, _, check)| check.as_ref());
            let metadata = definition.as_ref().map(|(_, item, spec)| (*item, spec))
                .or_else(|| embedded.as_ref().map(|(item, spec)| (item, spec)));
            // A legacy definition can be read as content; its old format is not approval.
            let confirmed = definition.as_ref().map(|(_, _, spec)| spec.state == kinds::RequirementState::Confirmed);
            let constraint = metadata.map(|(_, spec)| constraint_of(spec));
            requirements.push(RequirementProgress {
                item: link.id.clone(), title: metadata.map_or_else(String::new, |(item, _)| item.title.clone()),
                seen: definition.as_ref().map(|(definition, _, _)| definition.tip.clone()),
                description: metadata.map_or_else(String::new, |(item, _)| item.description.clone()),
                verdict, waiver, measured: measurement.and_then(|check| check.measured),
                extents_mm: measurement.and_then(|check| check.extents_mm), source: metadata.and_then(|(_, spec)| spec.source.clone()),
                confirmed, constraint,
            });
        }
        let decisions = gate.as_ref().map_or_else(|| gate::open_decisions(&tasks, &related), |report| report.open_decisions.clone());
        for decision in decisions {
            outstanding = true;
            if let Some(decision) = items.get(decision.as_str())
                && let Some(decision_item) = &decision.item
                && let Some(spec) = decision.bytes.as_deref().and_then(|bytes| kinds::decision(bytes).ok())
            {
                requests.push(request(item, decision, decision_item, RequestKind::Choose, spec.alternatives));
            } else {
                goal_incomplete = true;
            }
        }
        goal_incomplete |= related.iter().any(|id| {
            incomplete_waivers.contains(id) || items.get(id.as_str()).is_some_and(|task| task.item.is_none())
        });
        if goal_spec.is_some() && target.is_none() && !destinations_limited {
            let mut missing = request(item, found, item, RequestKind::SetTarget, Vec::new());
            missing.answerable = !goal_incomplete && !targets.is_empty();
            requests.push(missing);
        }
        if legacy || read_only {
            requests.truncate(first_request);
        }
        let outcome = match recorded_outcome(git, &item.id, &found.tip, target.as_ref(), &targets, &history) {
            Ok(outcome) => outcome,
            Err(error) => {
                limited |= matches!(error, CheckError::Git(GitError::ReadLimited));
                goal_incomplete = true;
                None
            }
        };
        let session = scope.session.as_ref().filter(|(goal, _)| goal == &item.id).map(|(_, session)| *session);
        let copy_item = copy.branch()
            .and_then(|branch| branch.strip_prefix("work/").or_else(|| branch.strip_prefix("task/")))
            .and_then(|part| part.split('/').next());
        let current_ticket = copy_item.filter(|id| linked.iter().any(|ticket| ticket == id)).map(str::to_owned);
        let editing_here = copy_item == Some(item.id.as_str()) || current_ticket.is_some();
        goal_unknown |= goal_incomplete;
        if goal_incomplete {
            for request in &mut requests[first_request..] { request.answerable = false; }
        }
        let satisfied = !outstanding && !goal_unknown && target.is_some() && gate.as_ref().is_some_and(|gate| gate.satisfied);
        // The gate's own answer: a person may open acceptance even without child tasks, and a
        // manual requirement the gate has not measured still needs their confirmation.
        let acceptance_ready = !legacy && !goal_unknown && target.is_some()
            && gate.as_ref().is_some_and(|gate| gate.ready_for_human_acceptance());
        let assistant_closure_ready = !legacy && satisfied
            && gate.as_ref().is_some_and(|gate| gate.summary().assistant_can_close());
        let task_rows = linked.iter().filter_map(|id| {
            let task = items.get(id.as_str())?.item.as_ref()?;
            Some(TaskProgress {
                item: id.clone(),
                title: task.title.clone(),
                integrated: !goal_unknown && gate.as_ref().is_some_and(|report| !report.unintegrated_tickets.contains(id)),
            })
        }).collect();
        let candidate_tree = gate.as_ref().filter(|gate| gate.current).map(|gate| gate.candidate_tree.clone());
        let reviewed_waivers = waivers.iter().filter(|waiver| {
            requirements.iter().any(|requirement| waiver.requirements.contains(&requirement.item))
        }).cloned().collect();
        unknown |= goal_unknown;
        incomplete |= goal_incomplete || unreadable_items;
        goals.push(GoalProgress {
            goal: item.id.clone(), seen: found.tip.clone(), title: item.title.clone(), description: item.description.clone(),
            design_name: goal_spec.as_ref().and_then(|spec| spec.design_path.as_deref())
                .and_then(|path| Path::new(path).file_stem()).and_then(|name| name.to_str()).map(str::to_owned),
            design_path: goal_spec.as_ref().and_then(|spec| spec.design_path.clone()),
            assistant_available: scope.assistant_available,
            session, current_ticket, editing_here, legacy, read_only, scan_layout: None, requirements, tasks: task_rows,
            open_tickets: gate.map_or(linked, |gate| gate.unintegrated_tickets),
            satisfied, acceptance_ready, assistant_closure_ready, unknown: goal_unknown, candidate_tree, reviewed_waivers,
            target, target_choices: targets.clone(), outcome: outcome.filter(|_| !goal_unknown),
            incomplete: goal_incomplete,
        });
    }
    let designs = if tasks.iter().any(|task| task.item.as_ref().is_some_and(|item| item.kind == "requirement")) {
        store.panel_designs().unwrap_or_default().into_iter().map(|path| {
            let name = Path::new(&path).file_stem().and_then(|name| name.to_str()).unwrap_or_default().into();
            DesignChoice { path, name }
        }).collect()
    } else { Vec::new() };
    #[cfg(feature = "test-support")]
    if let Some((reached, release)) = hold {
        let _ = reached.send(());
        let _ = release.recv();
    }
    #[cfg(not(feature = "test-support"))]
    let () = hold;
    match git.final_probe().refs(&patterns) {
        Ok(current) if current == refs => {}
        Ok(_) => return Ok(Scan::Overtaken),
        Err(error) => return Err(error.into()),
    }
    Ok(Scan::Read(Box::new(Projection {
        refs, goals, requests, designs, unknown, incomplete: incomplete || limited, limited,
        #[cfg(feature = "test-support")]
        spawn_count: intcad_project::work_items::git::test_spawn_count(),
    })))
}

fn check_error(error: CheckError) -> StoreError {
    match error {
        CheckError::Git(error) => StoreError::Git(error),
        _ => StoreError::Refused(error.to_string()),
    }
}

fn request(goal: &Item, found: &gate::LocalTask, item: &Item, kind: RequestKind, alternatives: Vec<kinds::Alternative>) -> HumanRequest {
    HumanRequest {
        item: item.id.clone(), seen: found.tip.clone(), goal: goal.id.clone(), title: item.title.clone(),
        description: item.description.clone(), kind, alternatives, answerable: true, source: None, constraint: None, edited: false,
    }
}

fn constraint_of(spec: &kinds::RequirementSpec) -> Constraint {
    match &spec.constraint {
        kinds::Constraint::Manual => Constraint::Manual,
        kinds::Constraint::VolumeLimit { path, max_mm3 } => Constraint::Volume { design: path.clone(), max_mm3: *max_mm3 },
        kinds::Constraint::Envelope { path, max_mm } => Constraint::Envelope { design: path.clone(), max_mm: *max_mm },
    }
}

fn recorded_outcome(
    git: &Git, goal: &str, tip: &str, current: Option<&DeliveryTarget>,
    targets: &[DeliveryTarget], histories: &BTreeMap<String, BTreeSet<String>>,
) -> Result<Option<RecordedOutcome>, CheckError> {
    let mut records: Vec<_> = panel::inbox_goal_outcomes(git, goal, tip)?.into_iter().rev().take(1)
        .map(|(commit, actor, returned)| if returned {
            (commit, OutcomeKind::Returned, Some(actor), current.map(|destination| destination.name.clone()), None)
        } else {
            (commit, OutcomeKind::Closed, Some(actor), None, None)
        }).collect();
    for target in targets.iter().filter(|target| histories.get(&target.tip).is_some_and(|items| items.contains(goal))) {
        let receipt = deliver::latest_receipt_for_tip(git, goal, &target.reference, &target.tip).map_err(|error| match error {
            deliver::DeliveryError::Git(error) => CheckError::Git(error),
            _ => CheckError::Format(error.to_string()),
        })?;
        if let Some(receipt) = receipt {
            let change = receipt.undo_change.as_ref().unwrap_or(&receipt.commit).clone();
            if receipt.undone {
                let message = git.text(&["log", "-1", "--format=%B", &change])?;
                let actor = intcad_project::work_items::actor::read_recorded_actor(&message)
                    .map_err(|error| CheckError::Format(error.into()))?.map(|actor| actor.account);
                records.push((change, OutcomeKind::Undone, actor, Some(target.name.clone()), Some((target, receipt))));
            } else {
                records.push((change, OutcomeKind::Delivered, Some(receipt.event.actor.clone()),
                    Some(target.name.clone()), Some((target, receipt))));
            }
        }
    }
    // Each destination supplies its latest verified first-parent event. Between
    // destinations, prefer the current one only when the recorded seconds tie.
    let mut latest = None;
    for (commit, kind, actor, destination, receipt) in records {
        let timestamp = git.text(&["log", "-1", "--format=%ct %cI", &commit])?;
        let (epoch, at) = timestamp.split_once(' ').ok_or_else(|| CheckError::Format("invalid record time".into()))?;
        let epoch: i64 = epoch.parse().map_err(|_| CheckError::Format("invalid record time".into()))?;
        let is_current = current.is_some_and(|target| destination.as_deref() == Some(target.name.as_str()));
        let order = (epoch, is_current);
        if latest.as_ref().is_none_or(|(previous, _, _)| order >= *previous) {
            let at = if let Some((_, receipt)) = &receipt
                && kind == OutcomeKind::Delivered && receipt.commit != commit
            {
                git.text(&["log", "-1", "--format=%cI", &receipt.commit]).ok()
            } else {
                Some(at.into())
            };
            latest = Some((order, RecordedOutcome { kind, actor, at, destination, delivery: None }, receipt));
        }
    }
    Ok(latest.map(|(_, mut outcome, receipt)| {
        if let Some((target, receipt)) = receipt {
            let design_path = git.blob(&receipt.commit, &Item::path(goal)).ok().flatten()
                .and_then(|bytes| kinds::goal(&bytes).ok()).and_then(|spec| spec.design_path);
            let design_name = design_path.as_deref()
                .and_then(|path| std::path::Path::new(path).file_stem()?.to_str().map(str::to_owned));
            let evidence = panel::delivery_evidence(git, goal, &receipt);
            outcome.delivery = Some(DeliveredVersion { commit: receipt.commit, path: receipt.path,
                target: target.reference.clone(), tip: target.tip.clone(), design_name, design_path, evidence });
        }
        outcome
    }))
}

/// Accept a response from a trusted native panel. Success means the response was
/// queued; the owner publishes its recorded outcome only after the worker returns.
pub fn apply_human(app: &mut SolveApp, response: HumanResponse) -> Result<(), ResponseError> {
    apply_human_with_submission(app, response, None, Vec::new())
}

fn apply_human_with_submission(
    app: &mut SolveApp, response: HumanResponse, submission: Option<String>, reviewed_pins: Vec<(String, String)>,
) -> Result<(), ResponseError> {
    observe(app);
    let state = &mut app.tickets.work_items_inbox;
    let scope = state.scope.clone().ok_or(ResponseError::Unavailable)?;
    let open = matches!(response.action, HumanAction::OpenItem);
    if !open && scope.writer.is_none() { return Err(ResponseError::SignIn) }
    if state.writing.is_some() { return Err(ResponseError::Busy) }
    if state.snapshot.generation != response.generation { return Err(ResponseError::Changed) }
    let goal = state.snapshot.goals.iter().find(|goal| goal.goal == response.goal).ok_or(ResponseError::Changed)?.clone();
    if !open && state.reading.is_some() {
        return Err(ResponseError::Unavailable);
    }
    if !open && !state.goal_ready(&response.goal, None) {
        if goal.incomplete {
            return Err(ResponseError::Unavailable);
        }
        return Err(if goal.legacy || goal.read_only { ResponseError::Refused } else { ResponseError::Unavailable });
    }
    let request = state.snapshot.requests.iter().find(|request| {
        request.item == response.item && request.seen == response.seen && request.goal == response.goal
    }).cloned();
    if open {
        if request.is_none() && (response.item != goal.goal || response.seen != goal.seen) {
            return Err(ResponseError::Changed);
        }
        return super::open_inbox_item(app, &response.item);
    }
    let selected = match (&response.action, request.as_ref()) {
        (HumanAction::Confirm, Some(request)) if request.kind == RequestKind::Confirm => None,
        (HumanAction::Carry, Some(request)) if request.kind == RequestKind::Carry => None,
        (HumanAction::Unlink { goal_seen }, _) if goal_seen != &goal.seen => return Err(ResponseError::Changed),
        (HumanAction::Edit { .. } | HumanAction::Unlink { .. }, _) if goal.requirements.iter().any(|row|
            row.item == response.item && row.seen.as_deref() == Some(response.seen.as_str())) => None,
        (HumanAction::Choose { alternative, waive, .. }, Some(request)) if request.kind == RequestKind::Choose => {
            let choice = request.alternatives.iter().find(|choice| &choice.id == alternative).ok_or(ResponseError::Changed)?;
            if waive.is_some() && choice.review.is_none() { return Err(ResponseError::Refused) }
            goal.target.clone()
        }
        (HumanAction::Decline { .. }, Some(request)) if request.kind == RequestKind::Choose => goal.target.clone(),
        (HumanAction::SetTarget { name }, _) if response.item == goal.goal && response.seen == goal.seen =>
            Some(goal.target_choices.iter().find(|target| &target.name == name).ok_or(ResponseError::Changed)?.clone()),
        _ => return Err(ResponseError::Changed),
    };
    let root = scope.live.copy().ok_or(ResponseError::Unavailable)?.root().to_owned();
    let checkout = super::WorkItemsRootKey::new(&root);
    if super::work_items_checkout_owner_reason(app, &checkout).is_some() { return Err(ResponseError::Busy) }
    let writer = scope.writer.clone().ok_or(ResponseError::SignIn)?;
    let actor = Actor::human(scope.live.account().ok_or(ResponseError::SignIn)?).map_err(|_| ResponseError::SignIn)?;
    let (send, receive) = mpsc::channel();
    let worker_checkout = checkout.clone();
    let option = match &response.action {
        HumanAction::Choose { alternative, .. } => Some(alternative.clone()),
        _ => None,
    };
    // The choice's title travels with its id so a continuation names it, never the id.
    let option_title = match (&response.action, request.as_ref()) {
        (HumanAction::Choose { alternative, .. }, Some(request)) => request.alternatives.iter()
            .find(|choice| &choice.id == alternative).map(|choice| choice.title.clone()),
        _ => None,
    };
    let declined = match (&response.action, request.as_ref()) {
        (HumanAction::Decline { reason }, Some(request)) => Some((request.title.clone(), reason.trim().to_owned())),
        _ => None,
    };
    std::thread::Builder::new().name("work-items-human-response".into()).spawn(move || {
        let operation = response.action.operation();
        let admit_writer = writer.clone();
        let admit: intcad_project::work_items::action::WriteAdmission =
            std::sync::Arc::new(move || admit_writer.may_start());
        let result = intcad_project::work_items::action::with_write_admission(&admit, || {
            write(&root, &worker_checkout, &writer, &actor, &response, &goal, selected.as_ref(), &reviewed_pins)
        });
        let (error, skipped_goals) = match result { Ok(skipped) => (None, skipped), Err(error) => (Some(error), Vec::new()) };
        let _ = send.send(ResponseOutcome { item: response.item, goal: response.goal, operation, submission, option, option_title, declined, error, skipped_goals });
    }).map_err(|_| ResponseError::Unavailable)?;
    let state = &mut app.tickets.work_items_inbox;
    state.writing = Some((scope, checkout, receive));
    state.snapshot.generation = generation();
    state.snapshot.loaded = false;
    state.snapshot.last_response = None;
    Ok(())
}

/// Both web surfaces submit the same native request identity. The chat surface
/// may respond only for its bound goal; transcript messages are never decoded here.
pub(super) fn receive_panel(app: &mut SolveApp, action: &serde_json::Value, from_chat: bool, open: bool) -> Result<(), ResponseError> {
    let field = |name: &str| action[name].as_str().map(str::to_owned).ok_or(ResponseError::Changed);
    let generation = action["generation"].as_u64().ok_or(ResponseError::Changed)?;
    let goal = field("goal")?;
    let item = field("item")?;
    let seen = field("seen")?;
    let submission = action["submission"].as_str().filter(|value| value.len() <= 128).map(str::to_owned);
    let action = if open { HumanAction::OpenItem } else {
        let response = serde_json::from_value(action["response"].clone()).map_err(|_| ResponseError::Refused)?;
        // An answer to a decision, a choice or none of them, comes only from its review page.
        if matches!(response, HumanAction::OpenItem | HumanAction::Choose { .. } | HumanAction::Decline { .. }) { return Err(ResponseError::Refused) }
        response
    };
    if !super::work_items_record::verify_shown_checkout(app) { return Err(ResponseError::Unavailable) }
    observe(app);
    if from_chat && !app.tickets.work_items_inbox.scope.as_ref()
        .and_then(|scope| scope.session.as_ref()).is_some_and(|(bound, _)| bound == &goal)
    {
        return Err(ResponseError::Changed);
    }
    if open && open_decision(app, generation, &goal, &item, &seen, from_chat)? {
        super::show_page(app);
        return Ok(());
    }
    let operation = action.operation();
    let response = HumanResponse { generation, goal: goal.clone(), item: item.clone(), seen, action };
    if let Err(error) = apply_human_with_submission(app, response, submission.clone(), Vec::new()) {
        let state = &mut app.tickets.work_items_inbox;
        if submission.is_some() && state.writing.is_none() {
            state.snapshot.last_response = Some(ResponseOutcome {
                goal, item, operation, submission, option: None, option_title: None, declined: None, error: Some(error), skipped_goals: Vec::new(),
            });
        }
        return Err(error);
    }
    if open {
        super::show_page(app);
    }
    Ok(())
}

fn open_decision(
    app: &mut SolveApp, generation_seen: u64, goal: &str, item: &str, seen: &str, from_chat: bool,
) -> Result<bool, ResponseError> {
    let state = &mut app.tickets.work_items_inbox;
    let Some(request) = state.snapshot.requests.iter().find(|request| {
        request.goal == goal && request.item == item && request.seen == seen && request.kind == RequestKind::Choose
    }) else { return Ok(false) };
    if state.snapshot.generation != generation_seen { return Err(ResponseError::Changed); }
    if state.writing.is_some() || state.decision.is_some() || state.retired_decision_read.is_some()
        || app.tickets.work_items.has_open_comparison()
        || app.tickets.work_items_goal.blocking_review() || app.tickets.work_items_snapshot.open()
        || app.tickets.work_items_history.is_some() || app.tickets.third_editor.is_some()
    {
        return Err(ResponseError::Busy);
    }
    let goal = state.snapshot.goals.iter().find(|row| row.goal == goal).ok_or(ResponseError::Changed)?;
    if goal.legacy || goal.incomplete { return Err(ResponseError::Unavailable); }
    let root = state.scope.as_ref().and_then(|scope| scope.live.copy()).ok_or(ResponseError::Unavailable)?.root().to_owned();
    let review = super::decision::Review::begin(
        generation().to_string(), root, goal.clone(), request.clone(),
        from_chat.then(|| app.preferences.right_rail_open.clone()),
    )?;
    let context = app.tickets.work_items.context();
    app.tickets.work_items.open(&context, &review.goal.goal);
    state.decision = Some(review);
    Ok(true)
}

fn close_decision(app: &mut SolveApp) {
    let state = &mut app.tickets.work_items_inbox;
    let Some(review) = &mut state.decision else { return };
    review.visible = false;
    if let Some(rail) = review.previous_rail.take() { app.preferences.right_rail_open = rail; }
    if !review.choosing {
        state.retired_decision_read = review.release_read();
        state.decision = None;
    }
}

fn decision_current(snapshot: &InboxSnapshot, review: &super::decision::Review) -> bool {
    snapshot.goals.iter().any(|goal| {
        goal.goal == review.goal.goal && goal.seen == review.goal.seen && goal.target == review.goal.target
            && !goal.incomplete && goal.requirements.iter().map(|row| (&row.item, &row.seen))
                .eq(review.goal.requirements.iter().map(|row| (&row.item, &row.seen)))
    }) && snapshot.requests.iter().any(|row| {
        row.kind == RequestKind::Choose && row.goal == review.goal.goal
            && row.item == review.request.item && row.seen == review.request.seen
    })
}

pub(super) fn decision_page(app: &SolveApp) -> Option<serde_json::Value> {
    let state = &app.tickets.work_items_inbox;
    let review = state.decision.as_ref().filter(|review| review.visible)?;
    let error = state.snapshot.last_response.as_ref().filter(|reply| {
        matches!(reply.operation, "choose" | "decline") && reply.goal == review.goal.goal && reply.item == review.request.item
            && reply.submission.as_deref() == Some(&review.id)
    }).and_then(|reply| reply.error);
    Some(review.page(decision_current(&state.snapshot, review),
        state.snapshot.loaded && state.reading.is_none(), state.snapshot.read_only || review.goal.read_only, error))
}

pub(super) fn receive_preview(app: &mut SolveApp, kind: &str, action: &serde_json::Value) -> Result<(), ResponseError> {
    use super::decision::CameraMotion;
    if action["context"].as_str() != Some(app.tickets.work_items.context().as_str()) {
        return Err(ResponseError::Changed);
    }
    let review = app.tickets.work_items_inbox.decision.as_mut()
        .filter(|review| review.visible && action["review"].as_str() == Some(&review.id))
        .ok_or(ResponseError::Changed)?;
    if kind == "ticket_work_items_decision_close" {
        if review.choosing { return Err(ResponseError::Busy); }
        close_decision(app);
        return Ok(());
    }
    let option = action["option"].as_str().ok_or(ResponseError::Changed)?;
    let delta = |key| action[key].as_f64().ok_or(ResponseError::Changed);
    match kind {
        "ticket_work_items_preview_open" => review.preview(option),
        "ticket_work_items_preview_orbit" => review.move_camera(option, CameraMotion::Orbit(delta("dx")?, delta("dy")?)),
        "ticket_work_items_preview_pan" => review.move_camera(option, CameraMotion::Pan(delta("dx")?, delta("dy")?)),
        "ticket_work_items_preview_zoom" => review.move_camera(option, CameraMotion::Zoom(delta("dy")?)),
        "ticket_work_items_preview_reset" => review.move_camera(option, CameraMotion::Reset),
        "ticket_work_items_preview_close" => review.close_preview(option),
        _ => Err(ResponseError::Refused),
    }
}

pub(super) fn choose_decision(app: &mut SolveApp, action: &serde_json::Value) -> Result<(), ResponseError> {
    if action["context"].as_str() != Some(app.tickets.work_items.context().as_str())
        || !super::work_items_record::verify_shown_checkout(app)
    {
        return Err(ResponseError::Changed);
    }
    observe(app);
    let state = &app.tickets.work_items_inbox;
    let review = state.decision.as_ref().filter(|review| review.visible && action["review"].as_str() == Some(&review.id))
        .ok_or(ResponseError::Changed)?;
    if !decision_current(&state.snapshot, review) { return Err(ResponseError::Changed); }
    let option = action["option"].as_str().ok_or(ResponseError::Changed)?;
    let evidence = review.evidence(option)?;
    let pins = evidence.pins.clone();
    let id = review.id.clone();
    let reason = action["reason"].as_str().filter(|reason| !reason.trim().is_empty()).ok_or(ResponseError::Refused)?;
    let response = HumanResponse {
        generation: state.snapshot.generation, goal: review.goal.goal.clone(), item: review.request.item.clone(),
        seen: review.request.seen.clone(), action: HumanAction::Choose {
            alternative: option.into(), reason: reason.into(), waive: evidence.waiver.clone(),
        },
    };
    apply_human_with_submission(app, response, Some(id), pins)?;
    if let Some(review) = &mut app.tickets.work_items_inbox.decision { review.choosing = true; }
    Ok(())
}

/// The person takes none of the open decision's options: recorded like a choice, with no option
/// and nothing excused. It needs no verified option, so it also answers a decision whose options
/// can no longer be verified.
pub(super) fn decline_decision(app: &mut SolveApp, action: &serde_json::Value) -> Result<(), ResponseError> {
    if action["context"].as_str() != Some(app.tickets.work_items.context().as_str())
        || !super::work_items_record::verify_shown_checkout(app)
    {
        return Err(ResponseError::Changed);
    }
    observe(app);
    let state = &app.tickets.work_items_inbox;
    let review = state.decision.as_ref().filter(|review| review.visible && action["review"].as_str() == Some(&review.id))
        .ok_or(ResponseError::Changed)?;
    if !decision_current(&state.snapshot, review) { return Err(ResponseError::Changed); }
    if !review.idle() { return Err(ResponseError::Busy); }
    let id = review.id.clone();
    let reason = action["reason"].as_str().unwrap_or_default().trim().to_owned();
    let response = HumanResponse {
        generation: state.snapshot.generation, goal: review.goal.goal.clone(), item: review.request.item.clone(),
        seen: review.request.seen.clone(), action: HumanAction::Decline { reason },
    };
    apply_human_with_submission(app, response, Some(id), Vec::new())?;
    if let Some(review) = &mut app.tickets.work_items_inbox.decision { review.choosing = true; }
    Ok(())
}

/// What the Assistant is told after a decline: which decision, that nothing is excused, and the
/// person's reason when they gave one. It is one line, as a waiting continuation holds one line
/// for each answer; the record keeps the reason as the person wrote it.
pub(super) fn declined_continuation(app: &SolveApp, (decision, reason): &(String, String)) -> String {
    let one_line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let (decision, reason) = (one_line(decision), one_line(reason));
    let locale = crate::i18n::Locale::for_language(&app.preferences.language);
    if reason.is_empty() {
        locale.format("ui.work_items_decision_declined_continue", &[("decision", decision.as_str())])
    } else {
        locale.format("ui.work_items_decision_declined_continue_reason", &[("decision", decision.as_str()), ("reason", reason.as_str())])
    }
}

/// Set a destination through the human response writer, pinned to the current goal.
pub(super) fn set_destination(app: &mut SolveApp, action: &serde_json::Value) -> Result<(), ResponseError> {
    let generation = action["generation"].as_u64().ok_or(ResponseError::Changed)?;
    let item = action["goal"].as_str().ok_or(ResponseError::Changed)?;
    let seen = action["seen"].as_str().ok_or(ResponseError::Changed)?;
    let name = action["name"].as_str().ok_or(ResponseError::Changed)?;
    observe(app);
    let snapshot = &app.tickets.work_items_inbox.snapshot;
    let shown = if action["redirect"].as_bool() == Some(true) {
        app.tickets.work_items.shows_goal_version(action["context"].as_str().unwrap_or_default(), item, seen)
    } else {
        snapshot.requests.iter().any(|request| {
            request.kind == RequestKind::SetTarget && request.goal == item && request.item == item && request.seen == seen
        })
    };
    if snapshot.generation != generation || !shown {
        return Err(ResponseError::Changed);
    }
    apply_human(app, HumanResponse {
        generation, item: item.into(), goal: item.into(), seen: seen.into(),
        action: HumanAction::SetTarget { name: name.into() },
    })
}

pub(super) fn handoff_pin(app: &mut SolveApp, generation: u64, item: &str, seen: &str, after_undo: bool) -> Result<(), ResponseError> {
    observe(app);
    let state = &app.tickets.work_items_inbox;
    let snapshot = &state.snapshot;
    if snapshot.read_only { return Err(ResponseError::SignIn) }
    if snapshot.generation != generation { return Err(ResponseError::Changed) }
    let goal = snapshot.goals.iter().find(|goal| {
        goal.goal == item && goal.seen == seen && !goal.legacy && !goal.read_only && goal.design_path.is_some()
    }).ok_or(ResponseError::Changed)?;
    if after_undo {
        if !snapshot.loaded || state.reading.is_some() || state.writing.is_some() || goal.incomplete
            || goal.session.is_none() || !goal.assistant_available
        {
            return Err(ResponseError::Unavailable);
        }
        let delivery = goal.outcome.as_ref().filter(|outcome| outcome.kind == OutcomeKind::Undone)
            .and_then(|outcome| outcome.delivery.as_ref()).ok_or(ResponseError::Changed)?;
        if app.tickets.work_items_goal.holds_delivery(&delivery.target) { return Err(ResponseError::Unavailable); }
    }
    Ok(())
}

fn write(
    root: &Path, checkout: &super::WorkItemsRootKey, writer: &RecordWriter, actor: &Actor,
    response: &HumanResponse, goal: &GoalProgress, target: Option<&DeliveryTarget>, reviewed_pins: &[(String, String)],
) -> Result<Vec<String>, ResponseError> {
    let store = WorkItems::open_exact_writer(root).map_err(|_| ResponseError::Unavailable)?;
    if !checkout.verifies_opened(store.git().root()) { return Err(ResponseError::Changed) }
    if !writer.may_start() { return Err(ResponseError::SignIn) }
    let goal_ref = WorkItems::task_ref_for(&goal.goal);
    let mut pins = vec![(goal_ref.as_str(), goal.seen.as_str())];
    if let Some(target) = target { pins.push((&target.reference, &target.tip)); }
    pins.extend(reviewed_pins.iter().map(|(reference, tip)| (reference.as_str(), tip.as_str())));
    let result = match &response.action {
        HumanAction::Confirm => store.confirm_requirement_pinned(actor, &response.item, &response.seen, &pins)
            .map(|confirmed| confirmed.skipped.into_iter().map(|(goal, _)| goal).collect()),
        HumanAction::Unlink { goal_seen } => store.unlink_requirement_pinned(actor, &goal.goal, goal_seen, &response.item, &response.seen)
            .map(|_| Vec::new()),
        HumanAction::Carry => store.carry_requirement_pinned(actor, &goal.goal, &response.item, &goal.seen, Some(&response.seen))
            .map(|_| Vec::new()),
        HumanAction::Edit { title, constraint } => store.edit_panel_requirement_pinned(actor, &response.item, &response.seen, title, Some(constraint.clone().into()), &pins)
            .map(|edited| edited.skipped.into_iter().map(|(goal, _)| goal).collect()),
        HumanAction::Choose { alternative, reason, waive } =>
            store.choose_decision_pinned(actor, &response.item, &response.seen, alternative, reason, waive.clone(), Some(&pins)).map(|_| Vec::new()),
        HumanAction::Decline { reason } =>
            store.decline_decision_pinned(actor, &response.item, &response.seen, reason, Some(&pins)).map(|_| Vec::new()),
        HumanAction::SetTarget { .. } =>
            store.set_delivery_target_pinned(actor, &response.goal, &response.seen, &target.expect("target was selected").reference, &pins).map(|_| Vec::new()),
        HumanAction::OpenItem => unreachable!("read handled on the owner"),
    };
    result.map_err(|error| match error {
        StoreError::Conflict { .. } | StoreError::Missing(_) => ResponseError::Changed,
        StoreError::Git(_) | StoreError::Action(_) if matches!(response.action, HumanAction::Choose { .. } | HumanAction::Decline { .. }) => ResponseError::Uncertain,
        StoreError::Git(_) | StoreError::Action(_) => ResponseError::Unavailable,
        _ => ResponseError::Refused,
    })
}
