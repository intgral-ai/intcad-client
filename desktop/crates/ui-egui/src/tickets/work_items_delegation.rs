//! Record the form through the definition receipt. Opening the Assistant is an
//! independent operation on the current goal, with no completed handoff state.

use std::{path::PathBuf, sync::mpsc, time::Duration};

use intcad_project::work_items::{Actor, WorkItems, format, kinds, panel::DefinitionResult, store::GoalDelegation};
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
    requirements: Vec<String>,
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
    stage: OpenStage,
}

#[derive(Default)]
pub(super) struct State {
    writing: Option<Writing>,
    requirement: Option<(Owner, RequirementReceipt)>,
    opening: Option<Opening>,
    pending: Vec<PendingDefinition>,
    absent: Vec<(WorkItemsRootKey, String)>,
    notice: Option<(WorkItemsRootKey, &'static str)>,
}

impl State {
    pub(super) fn checkout(&self) -> Option<&WorkItemsRootKey> {
        self.writing.as_ref().map(|writing| &writing.owner.checkout)
    }

    pub(super) fn requirement(&self, app: &SolveApp) -> Option<&RequirementReceipt> {
        let (owner, receipt) = self.requirement.as_ref()?;
        owner.current(app).then_some(receipt)
    }

    /// A delegated goal definition is recording (the page opens the Assistant once it saves),
    /// or an open is in one of its stages.
    pub(super) fn under_way(&self) -> bool {
        self.opening.is_some()
            || self.writing.as_ref().is_some_and(|writing| writing.definition.is_some())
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

    pub(super) fn notice(&self, app: &SolveApp) -> Option<&'static str> {
        let (checkout, key) = self.notice.as_ref()?;
        (work_items_record::readable_checkout(app) == Some(checkout)).then(|| crate::i18n::tr_reading(key))
    }
}

fn unavailable() -> String {
    crate::i18n::tr_reading("ui.work_items_handoff_unverified").to_owned()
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
            owner, request: request.into(), definition: Some(draft), checking: true, reply,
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
        let draft: GoalDelegation = serde_json::from_value(action["draft"].clone()).map_err(|_| unavailable())?;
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
    let pipeline = &mut app.tickets.work_items_delegation;
    if definition.is_none() { pipeline.requirement = None; }
    pipeline.writing = Some(Writing { owner, request, definition, checking: false, reply });
    // The page opens the Assistant when this goal is saved: hold the composer from the press
    // until that hand-off's first turn starts or ends.
    if definition_write {
        crate::agent_chat::begin_handoff_hold(app);
    }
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
                Ok(Recorded::Definition(DefinitionResult::Recorded { item, reference, commit }))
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
    // The person pressed Open Assistant, or the page posted the auto-open a recorded goal leads
    // to: the one hold covers the open's stages and the first-turn wait from here.
    crate::agent_chat::begin_handoff_hold(app);
    crate::agent_chat::handoff_open_requested(app);
    if app.work_items_session.session_active() {
        handoff_notice(app, &owner, "ui.work_items_handoff_conversation");
        crate::agent_chat::end_handoff_hold(app);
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
    app.tickets.work_items_delegation.opening = Some(Opening { owner, goal, stage: OpenStage::Verify(reply) });
    ctx.request_repaint();
    Ok(())
}

pub(super) fn poll(app: &mut SolveApp, ctx: &egui::Context) {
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
            // A recorded goal keeps the hold while the page sees the refreshed inbox and posts
            // its auto-open; any other outcome ends the hand-off now.
            if recorded {
                crate::agent_chat::handoff_recorded(app);
            } else {
                crate::agent_chat::end_handoff_hold(app);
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
    if let Some(mut opening) = app.tickets.work_items_delegation.opening.take()
        && opening.owner.current(app) && advance_opening(app, ctx, &mut opening)
    {
        app.tickets.work_items_delegation.opening = Some(opening);
        ctx.request_repaint_after(Duration::from_millis(50));
    }
}

fn handoff_notice(app: &mut SolveApp, owner: &Owner, message: &'static str) {
    app.tickets.work_items_delegation.notice = Some((owner.checkout.clone(), message));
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
            if !agent_chat::can_start_goal_handoff(app) {
                handoff_notice(app, &opening.owner, "ui.work_items_handoff_conversation");
                return false;
            }
            match app.agent_chat.state() {
                agent_chat::State::Ready => {
                    let _ = agent_chat::start_goal_handoff(app, ctx, &opening.goal, *extract);
                    false
                }
                agent_chat::State::Starting => true,
                // A sign-in the Assistant asks for, or a session that cannot take the hand-off,
                // ends it here instead of leaving the composer held until the hard bound.
                agent_chat::State::NeedsAuth | agent_chat::State::Off | agent_chat::State::Busy
                | agent_chat::State::Failed | agent_chat::State::Exited => {
                    crate::agent_chat::end_handoff_hold(app);
                    handoff_notice(app, &opening.owner, "ui.work_items_handoff_not_ready");
                    false
                }
            }
        }
    }
}

fn begin_connection(app: &mut SolveApp, ctx: &egui::Context, opening: &mut Opening) -> bool {
    if !agent_chat::can_start_goal_handoff(app) {
        handoff_notice(app, &opening.owner, "ui.work_items_handoff_conversation");
        return false;
    }
    app.agent_chat.open = true;
    if matches!(app.agent_chat.state(), agent_chat::State::Off | agent_chat::State::Failed | agent_chat::State::Exited) {
        agent_chat::connect(app, ctx);
    }
    advance_opening(app, ctx, opening)
}
