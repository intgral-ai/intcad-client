//! Record the form through the definition receipt. Opening the Assistant is an
//! independent operation on the current goal, with no completed handoff state.

use std::{path::PathBuf, sync::mpsc, time::Duration};

use intcad_project::work_items::{Actor, WorkItems, format, kinds, panel::DefinitionResult, store::GoalDelegation};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{WorkItemsRootKey, work_items_inbox, work_items_record};
use crate::{SolveApp, account::RecordWriter, agent_chat, file_load};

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
    Carry { goal: String, seen: String, item: String },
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
    context: String,
    request: String,
    definition: bool,
    reply: mpsc::Receiver<Result<Recorded, String>>,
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
}

impl State {
    pub(super) fn checkout(&self) -> Option<&WorkItemsRootKey> {
        self.writing.as_ref().map(|writing| &writing.owner.checkout)
    }

    pub(super) fn requirement(&self, app: &SolveApp) -> Option<&RequirementReceipt> {
        let (owner, receipt) = self.requirement.as_ref()?;
        owner.current(app).then_some(receipt)
    }
}

fn unavailable() -> String {
    crate::i18n::tr_reading("ui.work_items_handoff_unverified").to_owned()
}

pub(super) fn receive(app: &mut SolveApp, ctx: &egui::Context, kind: &str, action: &Value) -> Result<(), String> {
    let context = action["context"].as_str().filter(|context| *context == app.tickets.work_items.context())
        .ok_or(super::STALE_PAGE)?;
    if !app.tickets.host.enabled || !work_items_record::verify_shown_checkout(app) {
        return Err(super::STALE_PAGE.into());
    }
    let owner = Owner {
        checkout: work_items_record::readable_checkout(app).ok_or_else(unavailable)?.clone(),
        writer: app.account.record_writer().ok_or_else(unavailable)?,
        account: app.account.record_writer_account().ok_or_else(unavailable)?.into(),
    };
    let pipeline = &app.tickets.work_items_delegation;
    if pipeline.writing.is_some()
        || super::work_items_checkout_owner_reason(app, &owner.checkout).is_some()
        || super::work_items_edit_blocked(app)
    {
        return Err(crate::i18n::tr_reading("ui.work_items_inbox_busy").into());
    }
    if kind == "ticket_work_items_resume_goal" {
        return open_goal(app, ctx, owner, action);
    }
    let request = action["request"].as_str().filter(|id| id.len() <= 128 && format::safe_id(id).is_ok())
        .ok_or_else(unavailable)?.to_owned();
    let definition = kind == "ticket_work_items_delegate_goal";
    let change = if definition {
        Change::Goal(serde_json::from_value(action["draft"].clone()).map_err(|_| unavailable())?)
    } else {
        Change::Requirement(serde_json::from_value(action["draft"].clone()).map_err(|_| unavailable())?)
    };
    let actor = Actor::human(app.account.record_writer_account().ok_or_else(unavailable)?)
        .map_err(|_| unavailable())?;
    let (send, reply) = mpsc::channel();
    let checkout = owner.checkout.clone();
    let writer = owner.writer.clone();
    let id = request.clone();
    std::thread::Builder::new().name("work-items-panel-record".into()).spawn(move || {
        let _ = send.send(record(&checkout, &writer, &actor, &id, change));
    }).map_err(|_| unavailable())?;
    let pipeline = &mut app.tickets.work_items_delegation;
    if !definition { pipeline.requirement = None; }
    pipeline.writing = Some(Writing { owner, context: context.into(), request, definition, reply });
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
        Change::Requirement(RequirementChange::Carry { goal, seen, item }) =>
            store.panel_goal(&goal).and_then(|_| store.carry_requirement(actor, &goal, &item, &seen))
                .map(|_| Recorded::Requirement(false)),
    };
    result.map_err(|error| error.to_string())
}

fn open_goal(app: &mut SolveApp, ctx: &egui::Context, owner: Owner, action: &Value) -> Result<(), String> {
    let generation = action["generation"].as_u64().ok_or_else(unavailable)?;
    let goal = action["goal"].as_str().ok_or_else(unavailable)?.to_owned();
    let seen = action["seen"].as_str().ok_or_else(unavailable)?.to_owned();
    work_items_inbox::handoff_pin(app, generation, &goal, &seen).map_err(|error| crate::i18n::tr_reading(error.message_key()).to_owned())?;
    if app.work_items_session.session_active() || app.tickets.work_items_delegation.opening.is_some() {
        return Err(crate::i18n::tr_reading("ui.work_items_handoff_recorded").into());
    }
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
        if write.owner.current(app) {
            match outcome {
                Ok(Recorded::Definition(result)) => app.tickets.work_items.finish_delegated_definition(&write.context, write.request, result),
                Err(details) if write.definition => app.tickets.work_items.finish_delegated_definition(&write.context, write.request,
                    DefinitionResult::Unverified { error: intcad_project::work_items::PageError::interrupted(details) }),
                outcome => {
                    let (status, details) = match outcome {
                        Ok(Recorded::Requirement(true)) => ("carryNeeded", None),
                        Ok(Recorded::Requirement(false)) => ("saved", None),
                        Err(details) => ("uncertain", Some(details)),
                        Ok(Recorded::Definition(_)) => unreachable!("handled above"),
                    };
                    app.tickets.work_items_delegation.requirement = Some((write.owner, RequirementReceipt { request: write.request, status, details }));
                }
            }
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
            if !app.agent_chat.open || !displays(app, path) || !agent_chat::can_start_goal_handoff(app) { return false }
            match app.agent_chat.state() {
                agent_chat::State::Ready => {
                    let _ = agent_chat::start_goal_handoff(app, ctx, &opening.goal, *extract);
                    false
                }
                agent_chat::State::Starting | agent_chat::State::NeedsAuth => true,
                _ => false,
            }
        }
    }
}

fn begin_connection(app: &mut SolveApp, ctx: &egui::Context, opening: &mut Opening) -> bool {
    if !agent_chat::can_start_goal_handoff(app) { return false }
    app.agent_chat.open = true;
    if matches!(app.agent_chat.state(), agent_chat::State::Off | agent_chat::State::Failed | agent_chat::State::Exited) {
        agent_chat::connect(app, ctx);
    }
    advance_opening(app, ctx, opening)
}
