//! Record the form through the definition receipt. Opening the Assistant is an
//! independent operation on the current goal, with no completed handoff state.

use std::{path::PathBuf, sync::mpsc, time::{Duration, Instant}};

use intcad_project::work_items::{
    Actor, WorkItems, format, kinds, panel::DefinitionResult, store::{DelegatedRequirement, GoalDelegation},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{WorkItemsRootKey, work_items_inbox, work_items_record};
use crate::{SolveApp, account::RecordWriter, agent_chat, file_load};

#[derive(Clone)]
struct Owner {
    checkout: WorkItemsRootKey,
    writer: RecordWriter,
    account: String,
}

impl Owner {
    fn current(&self, app: &SolveApp) -> bool {
        self.writer.may_start() && work_items_record::readable_checkout(app) == Some(&self.checkout)
            && app.account.record_writer_account() == Some(self.account.as_str())
    }
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum RequirementChange {
    Create { goal: String, seen: String, title: String, constraint: RequirementConstraint },
    Edit { item: String, seen: String, title: String, constraint: Option<RequirementConstraint> },
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum RequirementConstraint {
    Manual,
    Volume { path: String, max_mm3: f64 },
}

impl From<RequirementConstraint> for kinds::Constraint {
    fn from(value: RequirementConstraint) -> Self {
        match value {
            RequirementConstraint::Manual => Self::Manual,
            RequirementConstraint::Volume { path, max_mm3 } => Self::VolumeLimit { path, max_mm3 },
        }
    }
}

enum Change { Goal(GoalDelegation), Requirement(RequirementChange) }
enum Recorded { Definition(DefinitionResult), Requirement(bool) }

#[derive(Serialize)]
pub(super) struct RequirementReceipt {
    request: String,
    status: &'static str,
    details: Option<String>,
}

struct Writing {
    owner: Owner,
    /// The hand-off attempt this write belongs to; none for a requirement write.
    attempt: Option<String>,
    request: String,
    definition: Option<GoalDelegation>,
    checking: bool,
    reply: mpsc::Receiver<Result<Recorded, String>>,
}

struct PendingDefinition {
    owner: Owner,
    request: String,
    draft: GoalDelegation,
    /// The last check found some of this request's records. The person can finish it.
    partial: bool,
}

/// The stopped handoff a person may finish, with the draft that would finish it.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PendingHandoff {
    request: String,
    partial: bool,
    description: String,
    design: String,
    /// Each requirement as the form sent it: plain text, or text with its limit.
    requirements: Vec<DelegatedRequirement>,
    extract: bool,
}

enum OpenStage {
    Verify(mpsc::Receiver<Result<(String, bool), String>>),
    Open { path: PathBuf, extract: bool, reply: mpsc::Receiver<Value> },
    Connect { path: PathBuf, extract: bool },
}

struct Opening {
    owner: Owner,
    goal: String,
    /// The hand-off attempt that asked for this open.
    attempt: String,
    stage: OpenStage,
}

/// One attempt to hand a goal to the Assistant, from the press to its first turn. The deadline is
/// set once, at the press, and never extended: a slow recording, open or connection ends it.
struct Attempt {
    id: String,
    deadline: Instant,
}

/// How long one attempt may run: the recording, the page's auto-open and the first-turn wait.
const ATTEMPT_BOUND: Duration = Duration::from_secs(120);

/// A hand-off notice and the one action the page may offer under it.
#[derive(Clone, Copy)]
struct HandoffNotice {
    message: &'static str,
    action: Option<&'static str>,
}

/// The action that opens the Assistant's Connections view from the no-model notice.
const OPEN_CONNECTIONS: &str = "open_connections";

#[derive(Default)]
pub(super) struct State {
    attempt: Option<Attempt>,
    writing: Option<Writing>,
    requirement: Option<(Owner, RequirementReceipt)>,
    opening: Option<Opening>,
    pending: Vec<PendingDefinition>,
    absent: Vec<(WorkItemsRootKey, String)>,
    notice: Option<(WorkItemsRootKey, HandoffNotice)>,
}

impl State {
    pub(super) fn checkout(&self) -> Option<&WorkItemsRootKey> {
        self.writing.as_ref().map(|writing| &writing.owner.checkout)
    }

    pub(super) fn requirement(&self, app: &SolveApp) -> Option<&RequirementReceipt> {
        let (owner, receipt) = self.requirement.as_ref()?;
        owner.current(app).then_some(receipt)
    }

    /// Start the one hand-off attempt for a press, with its fixed deadline.
    pub(super) fn begin_attempt(&mut self) -> String {
        let id = format::new_id();
        self.attempt = Some(Attempt { id: id.clone(), deadline: Instant::now() + ATTEMPT_BOUND });
        id
    }

    /// The live attempt's id, for the page to echo on the auto-open it posts.
    pub(super) fn attempt_id(&self) -> Option<&str> {
        self.attempt.as_ref().filter(|attempt| Instant::now() < attempt.deadline).map(|attempt| attempt.id.as_str())
    }

    /// Whether `id` is still the live attempt (an ended attempt's late results are ignored).
    pub(super) fn attempt_matches(&self, id: &str) -> bool {
        self.attempt.as_ref().is_some_and(|attempt| Instant::now() < attempt.deadline && attempt.id == id)
    }

    pub(super) fn attempt_alive(&self) -> bool {
        self.attempt.as_ref().is_some_and(|attempt| Instant::now() < attempt.deadline)
    }

    pub(super) fn attempt_deadline_passed(&self) -> bool {
        self.attempt.as_ref().is_some_and(|attempt| Instant::now() >= attempt.deadline)
    }

    /// End the attempt and drop its open so a late design load cannot act. A definition write
    /// keeps running: its receipt still updates Tickets, it just does not auto-open.
    /// Returns whether one was running.
    pub(super) fn end_attempt_work(&mut self) -> bool {
        let had = self.attempt.take().is_some();
        if had {
            self.opening = None;
        }
        had
    }

    #[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
    pub(super) fn test_expire_attempt(&mut self) {
        if let Some(attempt) = self.attempt.as_mut() {
            attempt.deadline = Instant::now() - Duration::from_secs(1);
        }
    }

    pub(super) fn pending_handoff(&self, app: &SolveApp) -> Option<PendingHandoff> {
        let checkout = work_items_record::readable_checkout(app)?;
        let pending = self.pending.iter().find(|pending| &pending.owner.checkout == checkout)?;
        Some(PendingHandoff {
            request: pending.request.clone(),
            partial: pending.partial,
            description: pending.draft.description.clone(),
            design: pending.draft.design.clone(),
            requirements: pending.draft.requirements.clone(),
            extract: pending.draft.extract,
        })
    }

    fn notice_entry(&self, app: &SolveApp) -> Option<(&'static str, Option<&'static str>)> {
        let (checkout, notice) = self.notice.as_ref()?;
        (work_items_record::readable_checkout(app) == Some(checkout)).then_some((notice.message, notice.action))
    }

    pub(super) fn notice(&self, app: &SolveApp) -> Option<&'static str> {
        self.notice_entry(app).map(|(message, _)| crate::i18n::tr_reading(message))
    }

    pub(super) fn notice_action(&self, app: &SolveApp) -> Option<&'static str> {
        self.notice_entry(app).and_then(|(_, action)| action)
    }
}

fn unavailable() -> String {
    crate::i18n::tr_reading("ui.work_items_handoff_unverified").to_owned()
}

/// Refuse a hand-off whose requirement carries a limit that cannot be used, before any writer
/// starts: say so in plain words, and tell the form nothing of this request exists so the
/// person can correct the limit and hand the goal over again.
fn refuse_limit(app: &mut SolveApp, checkout: &WorkItemsRootKey, request: &str) -> String {
    const WORDS: &str = "ui.work_items_handoff_limit_refused";
    app.tickets.work_items_delegation.notice = Some((checkout.clone(), HandoffNotice { message: WORDS, action: None }));
    let context = app.tickets.work_items.context();
    app.tickets.work_items.finish_delegated_definition(&context, request.to_owned(), DefinitionResult::Absent);
    crate::i18n::tr_reading(WORDS).to_owned()
}

pub(super) fn receive(app: &mut SolveApp, ctx: &egui::Context, kind: &str, action: &Value) -> Result<(), String> {
    action["context"].as_str().filter(|context| *context == app.tickets.work_items.context())
        .ok_or(super::STALE_PAGE)?;
    if !app.tickets.host.enabled || !work_items_record::verify_shown_checkout(app) {
        return Err(super::STALE_PAGE.into());
    }
    let checkout = work_items_record::readable_checkout(app).ok_or_else(unavailable)?.clone();
    let pipeline = &app.tickets.work_items_delegation;
    if pipeline.writing.is_some() {
        return Err(crate::i18n::tr_reading("ui.work_items_inbox_busy").into());
    }
    if kind == "ticket_work_items_delegate_goal_check" {
        let request = action["request"].as_str().ok_or_else(unavailable)?;
        let pending = pipeline.pending.iter().find(|pending| pending.owner.checkout == checkout && pending.request == request)
            .ok_or_else(unavailable)?;
        let owner = pending.owner.clone();
        let draft = pending.draft.clone();
        let id = request.to_owned();
        let check_draft = draft.clone();
        let account = owner.account.clone();
        let (send, reply) = mpsc::channel();
        std::thread::Builder::new().name("work-items-panel-check".into()).spawn(move || {
            let result = (|| {
                let store = WorkItems::open_exact_writer(&checkout).map_err(|error| error.to_string())?;
                if !checkout.verifies_opened(store.git().root()) { return Err("the project checkout changed".into()); }
                let actor = Actor::human(&account).map_err(|error| error.to_string())?;
                store.check_delegated_goal(&actor, &id, &check_draft).map(Recorded::Definition).map_err(|error| error.to_string())
            })();
            let _ = send.send(result);
        }).map_err(|_| unavailable())?;
        app.tickets.work_items_delegation.writing = Some(Writing {
            owner, attempt: None, request: request.into(), definition: Some(draft), checking: true, reply,
        });
        ctx.request_repaint();
        return Ok(());
    }
    let owner = Owner {
        checkout,
        writer: app.account.record_writer().ok_or_else(unavailable)?,
        account: app.account.record_writer_account().ok_or_else(unavailable)?.into(),
    };
    if super::work_items_checkout_owner_reason(app, &owner.checkout).is_some() || super::work_items_edit_blocked(app) {
        return Err(crate::i18n::tr_reading("ui.work_items_inbox_busy").into());
    }
    if kind == "ticket_work_items_resume_goal" {
        return open_goal(app, ctx, owner, action);
    }
    if kind == "ticket_work_items_continue_goal" {
        let goal = action["goal"].as_str().ok_or_else(unavailable)?;
        let bound = app.work_items_session.active_binding().is_some_and(|binding| binding.goal() == goal);
        if !bound {
            return Err(crate::i18n::tr_reading("ui.work_items_handoff_conversation").into());
        }
        // Say what actually happened: an acceptance conflict, the choice that was recorded, or
        // only a stop. The page marks a conflict; a recorded choice is the inbox's last reply.
        let prompt = if action["conflict"].as_bool() == Some(true) {
            crate::i18n::tr_reading("ui.work_items_continue_conflict").to_owned()
        } else if let Some(title) = app.tickets.work_items_inbox.last_chosen_title(goal) {
            crate::i18n::Locale::for_language(&app.preferences.language)
                .format("ui.work_items_decision_continue", &[("option", title.as_str())])
        } else if let Some(declined) = app.tickets.work_items_inbox.last_declined(goal) {
            super::work_items_inbox::declined_continuation(app, &declined)
        } else {
            crate::i18n::tr_reading("ui.work_items_continue_goal").to_owned()
        };
        // A refused queue leaves the goal stopped: say how to resume instead of reporting success.
        if !crate::agent_chat::queue_goal_continuation_with(app, prompt) {
            return Err(crate::i18n::tr_reading("ui.work_items_goal_continue_unavailable").into());
        }
        return Ok(());
    }
    let request = action["request"].as_str().filter(|id| id.len() <= 128 && format::safe_id(id).is_ok())
        .ok_or_else(unavailable)?.to_owned();
    let definition = kind == "ticket_work_items_delegate_goal";
    let (change, definition) = if definition {
        // A stopped request keeps its identity: the same person may finish it, but no other
        // request (nor another account) is taken while it waits.
        let waiting = pipeline.pending.iter().find(|pending| pending.owner.checkout == owner.checkout);
        if waiting.is_some_and(|pending| pending.request != request || pending.owner.account != owner.account)
            || pipeline.absent.iter().any(|(checkout, id)| checkout == &owner.checkout && id == &request)
        {
            return Err(unavailable());
        }
        // A requirement the form sent with a limit is checked here, from the message alone: a
        // limit that is not three positive extents or a positive volume the app can measure,
        // or that names another design than the goal's, records nothing.
        let typed = action["draft"]["requirements"].as_array().is_some_and(|rows| rows.iter().any(Value::is_object));
        let draft = match serde_json::from_value::<GoalDelegation>(action["draft"].clone()) {
            Ok(draft) if draft.limit_fault().is_none() => draft,
            Err(_) if !typed => return Err(unavailable()),
            _ => return Err(refuse_limit(app, &owner.checkout, &request)),
        };
        (Change::Goal(draft.clone()), Some(draft))
    } else {
        (Change::Requirement(serde_json::from_value(action["draft"].clone()).map_err(|_| unavailable())?), None)
    };
    let actor = Actor::human(app.account.record_writer_account().ok_or_else(unavailable)?)
        .map_err(|_| unavailable())?;
    let (send, reply) = mpsc::channel();
    let checkout = owner.checkout.clone();
    let writer = owner.writer.clone();
    let id = request.clone();
    std::thread::Builder::new().name("work-items-panel-record".into()).spawn(move || {
        let admit_writer = writer.clone();
        let admit: intcad_project::work_items::action::WriteAdmission =
            std::sync::Arc::new(move || admit_writer.may_start());
        let recorded = intcad_project::work_items::action::with_write_admission(&admit, || {
            record(&checkout, &writer, &actor, &id, change)
        });
        let _ = send.send(recorded);
    }).map_err(|_| unavailable())?;
    let definition_write = definition.is_some();
    // A goal the page will auto-open starts one attempt at the press; a requirement write does not.
    let attempt = definition_write.then(|| app.tickets.work_items_delegation.begin_attempt());
    let pipeline = &mut app.tickets.work_items_delegation;
    if definition.is_none() { pipeline.requirement = None; }
    // A new hand-off replaces what was said about the last one.
    if definition_write { pipeline.notice = None; }
    pipeline.writing = Some(Writing { owner, attempt, request, definition, checking: false, reply });
    ctx.request_repaint();
    Ok(())
}

fn record(checkout: &WorkItemsRootKey, writer: &RecordWriter, actor: &Actor, request: &str, change: Change) -> Result<Recorded, String> {
    let store = WorkItems::open_exact_writer(checkout).map_err(|error| error.to_string())?;
    if !checkout.verifies_opened(store.git().root()) || !writer.may_start() {
        return Err("the writing account or project checkout changed".into());
    }
    let result = match change {
        Change::Goal(draft) => store.record_delegated_goal(actor, request, &draft, false)
            .and_then(|item| {
                let reference = WorkItems::task_ref_for(&item);
                let commit = store.load(&item)?.tip;
                Ok(Recorded::Definition(DefinitionResult::Recorded { item, reference, commit, actor: actor.label() }))
            }),
        Change::Requirement(RequirementChange::Create { goal, seen, title, constraint }) =>
            store.create_panel_requirement(actor, request, &goal, &seen, &title, constraint.into()).map(|_| Recorded::Requirement(false)),
        Change::Requirement(RequirementChange::Edit { item, seen, title, constraint }) =>
            store.edit_panel_requirement(actor, &item, &seen, &title, constraint.map(Into::into))
                .map(|edited| Recorded::Requirement(!edited.skipped.is_empty())),
    };
    result.map_err(|error| error.to_string())
}

fn open_goal(app: &mut SolveApp, ctx: &egui::Context, owner: Owner, action: &Value) -> Result<(), String> {
    let generation = action["generation"].as_u64().ok_or_else(unavailable)?;
    let goal = action["goal"].as_str().ok_or_else(unavailable)?.to_owned();
    let seen = action["seen"].as_str().ok_or_else(unavailable)?.to_owned();
    let after_undo = action["afterUndo"].as_bool() == Some(true);
    work_items_inbox::handoff_pin(app, generation, &goal, &seen, after_undo)
        .map_err(|error| crate::i18n::tr_reading(error.message_key()).to_owned())?;
    if after_undo {
        let prompt = crate::i18n::tr_reading("ui.work_items_delivery_continue_prompt").to_owned();
        return crate::agent_chat::send_with(app, ctx, prompt, Some(Default::default())).map_err(|error| error.words());
    }
    // The page's auto-open names the attempt its recorded goal started. An attempt that has
    // already ended ignores it, so nothing auto-opens or starts after Stop, New chat or a bound.
    let asked_attempt = action["attempt"].as_str();
    let auto_open = action["autoOpen"].as_bool() == Some(true);
    let live = app.tickets.work_items_delegation.attempt_id().map(str::to_owned);
    let attempt = if auto_open {
        // Only the page's auto-open for its own recorded goal may take over an attempt, and
        // only while that attempt is live; no id, an ended id or another id is ignored.
        match (asked_attempt, live) {
            (Some(asked), Some(live)) if asked == live => asked.to_owned(),
            _ => return Ok(()),
        }
    } else {
        // A person's press during a recording, open or first-turn wait changes nothing: the
        // running one continues and the press gets the existing busy refusal.
        if app.tickets.work_items_delegation.attempt_alive() {
            return Err(crate::i18n::tr_reading("ui.work_items_inbox_busy").into());
        }
        app.tickets.work_items_delegation.begin_attempt()
    };
    if !crate::work_items_session::make_room_for_handoff(app) {
        handoff_notice(app, &owner, "ui.work_items_handoff_conversation");
        crate::tickets::cancel_handoff_attempt(app, None);
        return Err(crate::i18n::tr_reading("ui.work_items_handoff_conversation").into());
    }
    if app.tickets.work_items_delegation.opening.is_some() {
        return Err(crate::i18n::tr_reading("ui.work_items_inbox_busy").into());
    }
    app.tickets.work_items_delegation.notice = None;
    let checkout = owner.checkout.clone();
    let worker_goal = goal.clone();
    let (send, reply) = mpsc::channel();
    std::thread::Builder::new().name("work-items-open-assistant".into()).spawn(move || {
        let result = WorkItems::open_exact_writer(&checkout).and_then(|store| store.handoff_design(&worker_goal, &seen));
        let _ = send.send(result.map_err(|error| error.to_string()));
    }).map_err(|_| unavailable())?;
    app.tickets.work_items_delegation.opening = Some(Opening { owner, goal, attempt, stage: OpenStage::Verify(reply) });
    ctx.request_repaint();
    Ok(())
}

pub(super) fn poll(app: &mut SolveApp, ctx: &egui::Context) {
    // The bound was fixed at the press and is never extended: a slow recording or open ends here.
    if app.tickets.work_items_delegation.attempt_deadline_passed() {
        crate::tickets::cancel_handoff_attempt(app, Some("ui.work_items_handoff_not_ready"));
    }
    let pipeline = &mut app.tickets.work_items_delegation;
    if let Some(writing) = &pipeline.writing {
        let outcome = match writing.reply.try_recv() {
            Ok(outcome) => outcome,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(50));
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => Err("the write did not return a receipt".into()),
        };
        let write = pipeline.writing.take().unwrap();
        if let Some(draft) = write.definition {
            let current = write.owner.current(app);
            let result = match outcome {
                Ok(Recorded::Definition(result)) if write.checking || current => result,
                Err(details) => DefinitionResult::Unverified { error: intcad_project::work_items::PageError::interrupted(details) },
                _ => DefinitionResult::Unverified { error: intcad_project::work_items::PageError::interrupted("the original writer is no longer active") },
            };
            let pipeline = &mut app.tickets.work_items_delegation;
            let checkout = &write.owner.checkout;
            if matches!(result, DefinitionResult::Unverified { .. }) {
                if !write.checking {
                    pipeline.pending.retain(|pending| &pending.owner.checkout != checkout);
                    pipeline.pending.push(PendingDefinition { owner: write.owner.clone(), request: write.request.clone(), draft, partial: false });
                }
            } else if matches!(result, DefinitionResult::Partial { .. }) {
                // A stopped record keeps its request and draft: the person finishes this one.
                if let Some(pending) = pipeline.pending.iter_mut()
                    .find(|pending| &pending.owner.checkout == checkout && pending.request == write.request)
                {
                    pending.partial = true;
                } else {
                    pipeline.pending.retain(|pending| &pending.owner.checkout != checkout);
                    pipeline.pending.push(PendingDefinition { owner: write.owner.clone(), request: write.request.clone(), draft, partial: true });
                }
            } else {
                pipeline.pending.retain(|pending| &pending.owner.checkout != checkout);
                if matches!(result, DefinitionResult::Absent) {
                    pipeline.absent.push((checkout.clone(), write.request.clone()));
                }
            }
            let recorded = matches!(result, DefinitionResult::Recorded { .. });
            if work_items_record::readable_checkout(app) == Some(checkout) {
                let context = app.tickets.work_items.context();
                app.tickets.work_items.finish_delegated_definition(&context, write.request, result);
                app.tickets.work_items_inbox.records_changed();
            }
            // A recorded goal keeps the attempt alive while the page sees the refreshed inbox
            // and posts its auto-open; a failed record ends it with the plain notice.
            if write.attempt.is_some() && !recorded {
                crate::tickets::cancel_handoff_attempt(app, Some("ui.work_items_handoff_not_ready"));
            }
        } else if write.owner.current(app) {
            let (status, details) = match outcome {
                Ok(Recorded::Requirement(true)) => ("carryNeeded", None),
                Ok(Recorded::Requirement(false)) => ("saved", None),
                Err(details) => ("uncertain", Some(details)),
                Ok(Recorded::Definition(_)) => unreachable!("handled above"),
            };
            app.tickets.work_items_delegation.requirement = Some((write.owner, RequirementReceipt { request: write.request, status, details }));
            app.tickets.work_items_inbox.records_changed();
        }
        work_items_record::read_again(app);
        ctx.request_repaint();
    }
    if let Some(mut opening) = app.tickets.work_items_delegation.opening.take() {
        let live = app.tickets.work_items_delegation.attempt_matches(&opening.attempt);
        if !live || !opening.owner.current(app) {
            // The attempt ended or its account left while the open ran: nothing may start.
            crate::tickets::cancel_handoff_attempt(app, None);
        } else if advance_opening(app, ctx, &mut opening) {
            app.tickets.work_items_delegation.opening = Some(opening);
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if crate::agent_chat::pending_handoff_attempt(app).as_deref() != Some(opening.attempt.as_str()) {
            // A missing design, failed load or bind ends it with the same plain notice.
            crate::tickets::cancel_handoff_attempt(app, Some("ui.work_items_handoff_not_ready"));
        }
    }
}

fn handoff_notice(app: &mut SolveApp, owner: &Owner, message: &'static str) {
    app.tickets.work_items_delegation.notice = Some((owner.checkout.clone(), HandoffNotice { message, action: None }));
}

fn handoff_notice_with_action(app: &mut SolveApp, owner: &Owner, message: &'static str, action: &'static str) {
    app.tickets.work_items_delegation.notice = Some((owner.checkout.clone(), HandoffNotice { message, action: Some(action) }));
}

fn displays(app: &SolveApp, path: &std::path::Path) -> bool {
    path.to_str().zip(app.session.path.as_deref()).is_some_and(|(path, current)| crate::documents::same_path(current, path))
}

/// Returns true only while the actual file load or connection is still pending.
fn advance_opening(app: &mut SolveApp, ctx: &egui::Context, opening: &mut Opening) -> bool {
    match &opening.stage {
        OpenStage::Verify(reply) => match reply.try_recv() {
            Err(mpsc::TryRecvError::Empty) => true,
            Ok(Ok((design, extract))) => {
                let root = &opening.owner.checkout;
                let path = root.join(design);
                if !path.is_file() || intcad_project::path::relative_within(&path, root).is_none() { return false }
                if displays(app, &path) {
                    opening.stage = OpenStage::Connect { path, extract };
                    return begin_connection(app, ctx, opening);
                }
                if !app.file_load.idle() || app.saving.is_some() || super::work_items_edit_blocked_path(app, &path) { return false }
                let Some(text) = path.to_str() else { return false };
                let (send, reply) = mpsc::channel();
                let mut request = file_load::Request::new(text, file_load::Kind::Open);
                request.reply = Some(send);
                request.design = app.session.path.clone();
                // Its adoption is the hand-off's: an ended attempt must not open the design.
                request.handoff = Some(opening.attempt.clone());
                if file_load::begin_request(app, request).is_err() { return false }
                opening.stage = OpenStage::Open { path, extract, reply };
                true
            }
            _ => false,
        },
        OpenStage::Open { path, extract, reply } => {
            if matches!(reply.try_recv(), Err(mpsc::TryRecvError::Empty)) { return true }
            if !displays(app, path) { return false }
            opening.stage = OpenStage::Connect { path: path.clone(), extract: *extract };
            begin_connection(app, ctx, opening)
        }
        OpenStage::Connect { path, extract } => {
            if !app.agent_chat.open || !displays(app, path) { return false }
            if !crate::work_items_session::make_room_for_handoff(app) || !agent_chat::can_start_goal_handoff(app) {
                handoff_notice(app, &opening.owner, "ui.work_items_handoff_conversation");
                return false;
            }
            // Only the Assistant this package ships may take a goal: another chat says so plainly.
            if !agent_chat::agents::builtin_running(app) {
                handoff_notice(app, &opening.owner, "ui.work_items_handoff_not_ready");
                return false;
            }
            match app.agent_chat.state() {
                agent_chat::State::Ready => {
                    if agent_chat::start_goal_handoff(app, ctx, &opening.goal, *extract, &opening.attempt).is_err() {
                        handoff_notice(app, &opening.owner, "ui.work_items_handoff_not_ready");
                    }
                    false
                }
                agent_chat::State::Starting => true,
                // The built-in Assistant has no model connected: say where to connect one and
                // offer the one action that opens its Connections view.
                agent_chat::State::NeedsAuth if agent_chat::builtin_model_missing(app) => {
                    handoff_notice_with_action(
                        app, &opening.owner, "ui.work_items_handoff_no_model", OPEN_CONNECTIONS,
                    );
                    false
                }
                // A sign-in the Assistant asks for, or a session that cannot take the hand-off,
                // ends the attempt here instead of leaving every composer held until the bound.
                agent_chat::State::NeedsAuth | agent_chat::State::Off | agent_chat::State::Busy
                | agent_chat::State::Failed | agent_chat::State::Exited => {
                    handoff_notice(app, &opening.owner, "ui.work_items_handoff_not_ready");
                    false
                }
            }
        }
    }
}

fn begin_connection(app: &mut SolveApp, ctx: &egui::Context, opening: &mut Opening) -> bool {
    if !crate::work_items_session::make_room_for_handoff(app) || !agent_chat::can_start_goal_handoff(app) {
        handoff_notice(app, &opening.owner, "ui.work_items_handoff_conversation");
        return false;
    }
    app.agent_chat.open = true;
    if matches!(app.agent_chat.state(), agent_chat::State::Off | agent_chat::State::Failed | agent_chat::State::Exited) {
        agent_chat::connect(app, ctx);
    }
    advance_opening(app, ctx, opening)
}
