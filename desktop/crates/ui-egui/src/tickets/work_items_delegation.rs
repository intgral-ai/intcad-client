//! Native goal handoff and standalone requirement editing. A receipt belongs to the
//! admitted checkout and account. The worker records; only the owner starts chat.

use std::{collections::BTreeMap, path::Path, sync::mpsc};

use intcad_project::work_items::{Actor, WorkItems, format, kinds, store::GoalDelegation};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{WorkItemsRootKey, work_items_record};
use crate::{SolveApp, account::RecordWriter, agent_chat, file_load};

const UNAVAILABLE: &str = "ui.work_items_handoff_unverified";

#[derive(Clone, PartialEq)]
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

#[derive(Clone, Deserialize, PartialEq)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum RequirementChange {
    Create { goal: String, seen: String, title: String, constraint: RequirementConstraint },
    Edit { item: String, seen: String, title: String, constraint: Option<RequirementConstraint> },
    Carry { goal: String, seen: String, item: String },
}

#[derive(Clone, Deserialize, PartialEq)]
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

#[derive(Clone, PartialEq)]
enum Change {
    Delegate(GoalDelegation),
    Requirement(RequirementChange),
}

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Status { Recording, Opening, Recorded, Started, Saved, CarryNeeded, Uncertain }

#[derive(Serialize)]
pub(super) struct Receipt {
    request: String,
    handoff: bool,
    status: Status,
    goal: Option<String>,
    details: Option<String>,
}

struct Entry {
    owner: Owner,
    change: Change,
    receipt: Receipt,
}

type Recorded = Result<(Option<String>, Status), String>;

struct Writing {
    request: String,
    checkout: WorkItemsRootKey,
    reply: mpsc::Receiver<Recorded>,
}

struct Opening {
    request: String,
    path: String,
    reply: mpsc::Receiver<crate::control::ControlResponse>,
}

#[derive(Default)]
pub(super) struct State {
    entries: BTreeMap<String, Entry>,
    shown: Option<String>,
    writing: Option<Writing>,
    opening: Option<Opening>,
}

impl State {
    pub(super) fn checkout(&self) -> Option<&WorkItemsRootKey> {
        self.writing.as_ref().map(|writing| &writing.checkout)
    }

    pub(super) fn page(&self, app: &SolveApp) -> Option<&Receipt> {
        let entry = self.entries.get(self.shown.as_ref()?)?;
        entry.owner.current(app).then_some(&entry.receipt)
    }
}

fn owner(app: &mut SolveApp) -> Option<Owner> {
    Some(Owner {
        checkout: work_items_record::readable_checkout(app)?.clone(),
        writer: app.account.record_writer()?,
        account: app.account.record_writer_account()?.to_owned(),
    })
}

fn unavailable() -> String {
    crate::i18n::tr_reading(UNAVAILABLE).to_owned()
}

pub(super) fn receive(app: &mut SolveApp, ctx: &egui::Context, kind: &str, action: &Value) -> Result<(), String> {
    if !app.tickets.host.enabled || action["context"].as_str() != Some(app.tickets.work_items.context().as_str())
        || !work_items_record::verify_shown_checkout(app)
    {
        return Err(super::STALE_PAGE.into());
    }
    let owner = owner(app).ok_or_else(unavailable)?;
    let request = action["request"].as_str().filter(|id| id.len() <= 128 && format::safe_id(id).is_ok())
        .ok_or_else(unavailable)?;
    let resume = kind == "ticket_work_items_resume_goal";
    let change = if resume {
        let entry = app.tickets.work_items_delegation.entries.get(request).ok_or_else(unavailable)?;
        if !matches!(entry.change, Change::Delegate(_)) || entry.receipt.goal.as_deref() != action["goal"].as_str()
        {
            return Err(unavailable());
        }
        entry.change.clone()
    } else if kind == "ticket_work_items_delegate_goal" {
        let draft: GoalDelegation = serde_json::from_value(serde_json::json!({
            "description": action["description"], "design": action["design"], "requirements": action["requirements"],
            "extract": action["extract"].as_bool().unwrap_or(false),
        })).map_err(|_| unavailable())?;
        if draft.description.trim().is_empty() || draft.description.len() > 8_000 || draft.requirements.len() > 64
            || draft.requirements.iter().any(|text| text.trim().is_empty() || text.len() > 800)
        {
            return Err(unavailable());
        }
        Change::Delegate(draft)
    } else {
        Change::Requirement(serde_json::from_value(action["draft"].clone()).map_err(|_| unavailable())?)
    };
    let pipeline = &app.tickets.work_items_delegation;
    let previous = pipeline.entries.get(request);
    if let Some(entry) = previous {
        if entry.owner != owner || entry.change != change {
            return Err(unavailable());
        }
        if !matches!(entry.receipt.status, Status::Uncertain | Status::Recorded) {
            app.tickets.work_items_delegation.shown = Some(request.into());
            return Ok(());
        }
    }
    if pipeline.writing.is_some() || pipeline.opening.is_some()
        || super::work_items_checkout_owner_reason(app, &owner.checkout).is_some()
        || super::work_items_edit_blocked(app)
    {
        return Err(crate::i18n::tr_reading("ui.work_items_inbox_busy").into());
    }
    if pipeline.entries.iter().any(|(id, entry)| id != request && entry.owner == owner
        && matches!(entry.change, Change::Delegate(_)) && entry.receipt.status == Status::Uncertain)
        && matches!(change, Change::Delegate(_))
    {
        return Err(unavailable());
    }
    let goal = previous.and_then(|entry| entry.receipt.goal.clone());
    let (send, reply) = mpsc::channel();
    let worker_owner = owner.clone();
    let worker_request = request.to_owned();
    let worker_change = change.clone();
    let verify_only = goal.is_some();
    std::thread::Builder::new().name("work-items-panel-record".into()).spawn(move || {
        let result = record(&worker_owner, &worker_request, &worker_change, verify_only);
        let _ = send.send(result);
    }).map_err(|_| unavailable())?;
    let pipeline = &mut app.tickets.work_items_delegation;
    pipeline.writing = Some(Writing { request: request.into(), checkout: owner.checkout.clone(), reply });
    pipeline.shown = Some(request.into());
    pipeline.entries.insert(request.into(), Entry {
        receipt: Receipt { request: request.into(), handoff: matches!(change, Change::Delegate(_)),
            status: Status::Recording, goal, details: None },
        change, owner,
    });
    ctx.request_repaint();
    Ok(())
}

fn record(owner: &Owner, request: &str, change: &Change, verify_only: bool) -> Recorded {
    let store = WorkItems::open_exact_writer(&owner.checkout).map_err(|error| error.to_string())?;
    if !owner.checkout.verifies_opened(store.git().root()) || !owner.writer.may_start() {
        return Err("the writing account or project checkout changed".into());
    }
    let actor = Actor::human(&owner.account).map_err(|error| error.to_string())?;
    let result = match change {
        Change::Delegate(draft) => store.record_delegated_goal(&actor, request, draft, verify_only)
            .map(|goal| (Some(goal), Status::Recorded)),
        Change::Requirement(RequirementChange::Create { goal, seen, title, constraint }) =>
            store.create_panel_requirement(&actor, request, goal, seen, title, constraint.clone().into())
                .map(|_| (None, Status::Saved)),
        Change::Requirement(RequirementChange::Edit { item, seen, title, constraint }) =>
            store.edit_panel_requirement(&actor, item, seen, title, constraint.clone().map(Into::into))
                .map(|edited| (None, if edited.skipped.is_empty() { Status::Saved } else { Status::CarryNeeded })),
        Change::Requirement(RequirementChange::Carry { goal, seen, item }) =>
            store.panel_goal(goal).and_then(|_| store.carry_requirement(&actor, goal, item, seen))
                .map(|_| (None, Status::Saved)),
    };
    result.map_err(|error| error.to_string())
}

pub(super) fn poll(app: &mut SolveApp, ctx: &egui::Context) {
    let pipeline = &mut app.tickets.work_items_delegation;
    if let Some(writing) = &pipeline.writing {
        let outcome = match writing.reply.try_recv() {
            Ok(outcome) => outcome,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => Err("the write did not return a receipt".into()),
        };
        let request = pipeline.writing.take().unwrap().request;
        let entry = pipeline.entries.get_mut(&request).unwrap();
        match outcome {
            Ok((goal, status)) => {
                entry.receipt.goal = goal;
                entry.receipt.status = status;
            }
            Err(details) => {
                entry.receipt.status = Status::Uncertain;
                entry.receipt.details = Some(details);
            }
        }
        let start_chat = entry.receipt.status == Status::Recorded;
        work_items_record::read_again(app);
        if start_chat {
            open_design(app, ctx, &request);
        }
        ctx.request_repaint();
    }
    let pipeline = &mut app.tickets.work_items_delegation;
    if let Some(opening) = &pipeline.opening {
        if matches!(opening.reply.try_recv(), Err(mpsc::TryRecvError::Empty)) {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            return;
        }
        let opening = pipeline.opening.take().unwrap();
        pipeline.entries.get_mut(&opening.request).unwrap().receipt.status = Status::Recorded;
        start_chat(app, ctx, &opening.request, &opening.path);
        ctx.request_repaint();
    }
}

fn open_design(app: &mut SolveApp, ctx: &egui::Context, request: &str) {
    let entry = &app.tickets.work_items_delegation.entries[request];
    let Change::Delegate(draft) = &entry.change else { return };
    if !entry.owner.current(app) || app.work_items_session.session_active() {
        return;
    }
    let root = &entry.owner.checkout;
    let path = root.join(&draft.design);
    if !path.is_file() || intcad_project::path::relative_within(&path, root).is_none() { return }
    let Some(path) = path.to_str() else { return };
    if displays(app, path) {
        start_chat(app, ctx, request, path);
        return;
    }
    if !app.file_load.idle() || app.saving.is_some() || super::work_items_edit_blocked_path(app, Path::new(path)) {
        return;
    }
    let path = path.to_owned();
    let (send, reply) = mpsc::channel();
    let mut open = file_load::Request::new(&path, file_load::Kind::Open);
    open.reply = Some(send);
    open.design = app.session.path.clone();
    if file_load::begin_request(app, open).is_ok() {
        let pipeline = &mut app.tickets.work_items_delegation;
        pipeline.entries.get_mut(request).unwrap().receipt.status = Status::Opening;
        pipeline.opening = Some(Opening { request: request.into(), path, reply });
    }
}

fn displays(app: &SolveApp, path: &str) -> bool {
    app.session.path.as_deref().is_some_and(|current| crate::documents::same_path(current, path))
}

fn start_chat(app: &mut SolveApp, ctx: &egui::Context, request: &str, path: &str) {
    let entry = &app.tickets.work_items_delegation.entries[request];
    let (Change::Delegate(draft), Some(goal)) = (&entry.change, &entry.receipt.goal) else { return };
    if !displays(app, path) || !entry.owner.current(app) || !agent_chat::can_start_goal_handoff(app) {
        return;
    }
    let goal = goal.clone();
    let extract = draft.extract;
    if agent_chat::start_goal_handoff(app, ctx, &goal, extract).is_ok() {
        app.tickets.work_items_delegation.entries.get_mut(request).unwrap().receipt.status = Status::Started;
    }
}
