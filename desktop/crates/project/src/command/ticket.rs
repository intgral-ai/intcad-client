//! `ticket.*` and `goal.*`: the agent's way to the project's part tickets and goals
//! (`crate::project::tickets`).
//!
//! Reading: `ticket.list` (tickets and goals) and `ticket.inspect` (a ticket or a goal with its
//! record). Tickets: `ticket.create` makes a confirmed ticket, `ticket.draft` a draft, `ticket.edit`
//! changes one with the reason, and `ticket.update` moves one to a state, comments, says the ticket
//! the Assistant works is finished, blocked or taken up again, voids or restores one. Goals:
//! `goal.create` and `goal.update` (a state, an edit, a round's close, a new round, a restore, a
//! comment). Every step is recorded as the Assistant of the signed-in person the host passed in;
//! making a ticket or a goal needs that person. Deleting is a person's, in the Tickets panel. With
//! part tickets switched off every one of them is refused.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::CommandSpec;
use solidcraft_engine::params::bad;
use crate::project::Project;
use crate::project::tickets::{self, Close, Draft, Edit, GoalEdit, GoalState, Host, NewGoal, TicketError};
use crate::schema::TypedContract;
use crate::schema::ticket::{
    GoalCreateParams, GoalReply, GoalUpdateParams, GoalView, InspectReply, NextTicket, TicketDraftParams, TicketEditParams, TicketInspectParams,
    TicketListParams, TicketReply, TicketUpdateParams, TicketsReply,
};
use solidcraft_engine::{Result, Session};

const LIST_CONTRACT: TypedContract<TicketListParams> = TypedContract::new();
const INSPECT_CONTRACT: TypedContract<TicketInspectParams> = TypedContract::new();
const DRAFT_CONTRACT: TypedContract<TicketDraftParams> = TypedContract::new();
const EDIT_CONTRACT: TypedContract<TicketEditParams> = TypedContract::new();
const UPDATE_CONTRACT: TypedContract<TicketUpdateParams> = TypedContract::new();
const GOAL_CREATE_CONTRACT: TypedContract<GoalCreateParams> = TypedContract::new();
const GOAL_UPDATE_CONTRACT: TypedContract<GoalUpdateParams> = TypedContract::new();

const NEW_TICKET: &str = "title; text?; requirements?: [one line each, with numbers and units]; goal?: a goal's id (G-1) it serves; \
     parent?: a ticket's id, to make a sub-ticket (one level deep); waits?: [ids of tickets it waits for]; parts?: [{kind: component | body, \
     id}]; attachments?: [paths of files in the project folder]; view?: true to attach a picture of the 3D view";

pub static COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("ticket.list", "List Part Tickets", list)
        .icon("settings")
        .doc_only()
        .contract(&LIST_CONTRACT)
        .output(crate::schema::output_schema_for::<TicketsReply>)
        .params(
            "→ tickets: every part ticket of the open project by number (id, goal, parent, title, text, requirements, design, parts, \
             attachments, waits, worker, creator, assignee, state, void, deleted); goals: every goal (id, title, request, checks, state, \
             rounds, progress: done and total tickets)",
        ),
    CommandSpec::new("ticket.inspect", "Inspect Part Ticket", inspect)
        .icon("settings")
        .doc_only()
        .contract(&INSPECT_CONTRACT)
        .output(crate::schema::output_schema_for::<InspectReply>)
        .params("id: T-2 or G-1 → ticket (or goal, with its progress), and events: its record, oldest first (who, when, what changed)"),
    CommandSpec::new("ticket.create", "Create Part Ticket", create)
        .icon("settings")
        .doc_only()
        .contract(&DRAFT_CONTRACT)
        .output(crate::schema::output_schema_for::<TicketReply>)
        .params("title; text?; requirements?; goal?; parent?; waits?; parts?; attachments?; view? → a confirmed ticket, ready to work, assigned to your person"),
    CommandSpec::new("ticket.draft", "Draft Part Ticket", draft)
        .icon("settings")
        .doc_only()
        .contract(&DRAFT_CONTRACT)
        .output(crate::schema::output_schema_for::<TicketReply>)
        .params(NEW_TICKET),
    CommandSpec::new("ticket.edit", "Edit Part Ticket", edit)
        .icon("settings")
        .doc_only()
        .contract(&EDIT_CONTRACT)
        .output(crate::schema::output_schema_for::<TicketReply>)
        .params(
            "id; why: why you change it (required, kept on its record); title?; text?; requirements?; goal?: G-1, or \"\" to take it out; \
             parent?: T-1, or \"\" for none; waits?: [ids]; parts?: [{kind: component | body, id}], the whole list, to correct the parts \
             the app recorded → the ticket. Attachments are not yours to change",
        ),
    CommandSpec::new("ticket.update", "Update Part Ticket", update)
        .icon("settings")
        .doc_only()
        .contract(&UPDATE_CONTRACT)
        .output(crate::schema::output_schema_for::<TicketReply>)
        .params(
            "id; action: state (to: draft | confirmed | in_progress | waiting | done | blocked | void; confirmed accepts a draft; done only \
             when its sub-tickets are done, and on the ticket you work it is your finishing, done or waiting as the project says; text \
             required for waiting, blocked, done and void) | comment (text) | finished (the ticket you \
             work; text required: what you changed, on which parts, the numbers you measured, your assumptions, what you did not do) | block \
             (text required: why) | unblock | void (text required: why it is no longer needed) | restore (a void ticket); attachments?: [paths \
             of files in the project, at most 5, for comment and finished]; view?: true to add a picture of the 3D view → the ticket. Only a \
             person deletes a ticket",
        ),
    CommandSpec::new("goal.create", "Create Goal", goal_create)
        .icon("settings")
        .doc_only()
        .contract(&GOAL_CREATE_CONTRACT)
        .output(crate::schema::output_schema_for::<GoalReply>)
        .params("title; request: the person's words, word for word; checks?: [the numbers to check at the end, one line each with its unit]; \
             attachments?: [paths of files in the project: drawings, pictures, PDFs] → the goal, open, round 1, linking requirements.md and \
             design-intent.md when the project has them"),
    CommandSpec::new("goal.update", "Update Goal", goal_update)
        .icon("settings")
        .doc_only()
        .contract(&GOAL_UPDATE_CONTRACT)
        .output(crate::schema::output_schema_for::<GoalReply>)
        .params(
            "id; action: state (to: open | blocked | void; text required for blocked and void) | edit (text: why, required; title?; request?; \
             checks?; attachments?: [paths of files in the project]) | close (results: [{check, measured, pass}], one for every check, all passing; picture?: a file of the project; text?) \
             | round (request: the person's words for the new round) | restore | comment (text) → the goal",
        ),
];

/// What a ticket command says with part tickets switched off.
pub const SWITCHED_OFF: &str =
    "Part tickets are switched off in this app (the part_tickets preference; for intcad-cli, set SOLIDCRAFT_PART_TICKETS=1)";

fn root(s: &Session, host: &Host, id: &str) -> Result<PathBuf> {
    if !host.enabled {
        return Err(bad(id, SWITCHED_OFF));
    }
    let path = s.path.as_deref().ok_or_else(|| bad(id, "the open design is not saved in a project; make or open a project first"))?;
    Project::locate(Path::new(path)).ok_or_else(|| bad(id, "the open design is not in a project; make or open a project first"))
}

/// The open design's file, relative to the project folder, when it is there.
fn design(s: &Session, root: &Path) -> Option<String> {
    tickets::relative_design(root, Path::new(s.path.as_deref()?))
}

fn refusal(id: &str, error: TicketError) -> solidcraft_engine::EngineError {
    bad(id, error.to_string())
}

fn parse<T: serde::de::DeserializeOwned>(id: &str, p: &Value) -> Result<T> {
    serde_json::from_value(p.clone()).map_err(|error| bad(id, error.to_string()))
}

/// The ticket the Assistant of `by` takes next, one of `goal` first.
fn next(id: &str, root: &Path, by: &tickets::Who, goal: Option<&str>) -> Result<Option<NextTicket>> {
    let all = tickets::list(root).map_err(|error| refusal(id, error))?;
    Ok(tickets::next_ready(&all, by, goal).map(|ticket| NextTicket { id: ticket.id.clone(), title: ticket.title.clone() }))
}

fn reply(id: &str, root: &Path, ticket: tickets::Ticket, by: &tickets::Who) -> Result<Value> {
    let events = tickets::record(root, &ticket.id).map_err(|error| refusal(id, error))?;
    let next = next(id, root, by, ticket.goal.as_deref())?;
    serde_json::to_value(TicketReply { ticket, events, next }).map_err(|error| bad(id, error.to_string()))
}

fn view(id: &str, root: &Path, goal: tickets::Goal) -> Result<GoalView> {
    let all = tickets::list(root).map_err(|error| refusal(id, error))?;
    let progress = tickets::progress(&goal.id, &all);
    Ok(GoalView { goal, progress })
}

fn goal_reply(id: &str, root: &Path, goal: tickets::Goal, by: &tickets::Who) -> Result<Value> {
    let events = tickets::record(root, &goal.id).map_err(|error| refusal(id, error))?;
    let next = next(id, root, by, Some(&goal.id))?;
    let goal = view(id, root, goal)?;
    serde_json::to_value(GoalReply { goal, events, next }).map_err(|error| bad(id, error.to_string()))
}

fn list(s: &mut Session, host: &Host, _p: &Value) -> Result<Value> {
    let root = root(s, host, "ticket.list")?;
    let tickets = tickets::list(&root).map_err(|error| refusal("ticket.list", error))?;
    let goals = tickets::goals(&root).map_err(|error| refusal("ticket.list", error))?;
    let goals = goals.into_iter().map(|goal| GoalView { progress: tickets::progress(&goal.id, &tickets), goal }).collect();
    serde_json::to_value(TicketsReply { tickets, goals }).map_err(|error| bad("ticket.list", error.to_string()))
}

fn inspect(s: &mut Session, host: &Host, p: &Value) -> Result<Value> {
    let params: TicketInspectParams = parse("ticket.inspect", p)?;
    let root = root(s, host, "ticket.inspect")?;
    let id = params.id.trim();
    let failed = |error| refusal("ticket.inspect", error);
    let events = |id: &str| tickets::record(&root, id).map_err(failed);
    let reply = if tickets::goal_number(id).is_some() {
        let goal = view("ticket.inspect", &root, tickets::load_goal(&root, id).map_err(failed)?)?;
        InspectReply { ticket: None, events: events(&goal.goal.id)?, goal: Some(goal) }
    } else {
        let ticket = tickets::load(&root, id).map_err(failed)?;
        InspectReply { events: events(&ticket.id)?, ticket: Some(ticket), goal: None }
    };
    serde_json::to_value(reply).map_err(|error| bad("ticket.inspect", error.to_string()))
}

fn new_ticket(s: &mut Session, host: &Host, p: &Value, id: &str, confirmed: bool) -> Result<Value> {
    let params: TicketDraftParams = parse(id, p)?;
    let root = root(s, host, id)?;
    let draft = Draft {
        title: params.title,
        text: params.text.unwrap_or_default(),
        requirements: params.requirements,
        parent: params.parent,
        goal: params.goal,
        design: design(s, &root),
        parts: params.parts,
        attachments: params.attachments,
        waits: params.waits,
        view: params.view,
    };
    let by = host.assistant();
    let made = if confirmed { tickets::create(&root, draft, &by, &host.limit) } else { tickets::draft(&root, draft, &by, &host.limit) };
    let ticket = made.map_err(|error| refusal(id, error))?;
    reply(id, &root, ticket, &by)
}

fn create(s: &mut Session, host: &Host, p: &Value) -> Result<Value> {
    new_ticket(s, host, p, "ticket.create", true)
}

fn draft(s: &mut Session, host: &Host, p: &Value) -> Result<Value> {
    new_ticket(s, host, p, "ticket.draft", false)
}

/// An optional reference as `ticket.edit` takes it: absent, left; empty, none.
fn reference(value: Option<String>) -> Option<Option<String>> {
    value.map(|value| Some(value).filter(|value| !value.trim().is_empty()))
}

fn edit(s: &mut Session, host: &Host, p: &Value) -> Result<Value> {
    let params: TicketEditParams = parse("ticket.edit", p)?;
    let root = root(s, host, "ticket.edit")?;
    let edit = Edit {
        title: params.title,
        text: params.text,
        requirements: params.requirements,
        parent: reference(params.parent),
        goal: reference(params.goal),
        parts: params.parts,
        attachments: None,
        waits: params.waits,
    };
    let by = host.assistant();
    let ticket = tickets::edit(&root, params.id.trim(), None, edit, &by, params.why.as_deref()).map_err(|error| refusal("ticket.edit", error))?;
    reply("ticket.edit", &root, ticket, &by)
}

fn update(s: &mut Session, host: &Host, p: &Value) -> Result<Value> {
    let params: TicketUpdateParams = parse("ticket.update", p)?;
    let root = root(s, host, "ticket.update")?;
    let id = params.id.trim();
    let text = params.text.as_deref().or(params.reason.as_deref());
    let by = host.assistant();
    let ticket = match params.action.trim() {
        "state" => {
            let to = params.to.as_deref().map(str::trim).unwrap_or_default();
            let to = serde_json::from_value(Value::from(to)).map_err(|_| {
                bad("ticket.update", format!("to: `{to}` is not a state; use draft, confirmed, in_progress, waiting, done, blocked or void"))
            })?;
            tickets::agent_set_state(&root, id, to, text, &by, &host.limit)
        }
        "comment" => {
            tickets::comment(&root, id, &by, text.unwrap_or_default(), &params.attachments, params.view).and_then(|_| tickets::load(&root, id))
        }
        "finished" => tickets::finished(&root, id, text, &params.attachments, params.view, &by),
        "block" => tickets::block(&root, id, text.unwrap_or_default(), &by),
        "unblock" => tickets::unblock(&root, id, text.map(str::to_string), &by),
        "void" => tickets::void(&root, id, text, &by),
        "restore" => tickets::restore(&root, id, &by, &host.limit),
        "decline" | "delete" => {
            return Err(bad(
                "ticket.update",
                "only a person deletes a ticket, in the Tickets panel; to set one aside, use action void with text: why",
            ));
        }
        "edit" => {
            return Err(bad("ticket.update", "to change a ticket's title, text, requirements, goal, parent or waits, use ticket.edit with why"));
        }
        other => {
            return Err(bad(
                "ticket.update",
                format!("action: `{other}` is not an action; use state (with to), comment, finished, block, unblock, void or restore"),
            ));
        }
    }
    .map_err(|error| refusal("ticket.update", error))?;
    reply("ticket.update", &root, ticket, &by)
}

fn goal_create(s: &mut Session, host: &Host, p: &Value) -> Result<Value> {
    let params: GoalCreateParams = parse("goal.create", p)?;
    let root = root(s, host, "goal.create")?;
    let goal = NewGoal { title: params.title, request: params.request, checks: params.checks, attachments: params.attachments };
    let by = host.assistant();
    let goal = tickets::create_goal(&root, goal, &by).map_err(|error| refusal("goal.create", error))?;
    goal_reply("goal.create", &root, goal, &by)
}

fn goal_update(s: &mut Session, host: &Host, p: &Value) -> Result<Value> {
    let params: GoalUpdateParams = parse("goal.update", p)?;
    let root = root(s, host, "goal.update")?;
    let id = params.id.trim();
    let by = host.assistant();
    let text = params.text.as_deref();
    let goal = match params.action.trim() {
        "state" => {
            let to = params.to.as_deref().map(str::trim).unwrap_or_default();
            let to: GoalState = serde_json::from_value(Value::from(to))
                .map_err(|_| bad("goal.update", format!("to: `{to}` is not a goal's state; use open, blocked or void")))?;
            tickets::goal_state(&root, id, to, text, &by)
        }
        "edit" => {
            let edit = GoalEdit { title: params.title, request: params.request, checks: params.checks, attachments: params.attachments };
            tickets::edit_goal(&root, id, edit, text, &by)
        }
        "close" => {
            // The round keeps the design as it is now, saved or not.
            let design = design(s, &root);
            let design_bytes = design.as_ref().and_then(|_| s.design_container(solidcraft_io::DesignCompression::Fast, false, false).ok());
            let close = Close { results: params.results, picture: params.picture, design, design_bytes, text: params.text };
            tickets::close_goal(&root, id, close, &by)
        }
        "round" => tickets::new_round(&root, id, params.request.as_deref().unwrap_or_default(), &by),
        "restore" => tickets::restore_goal(&root, id, &by),
        "comment" => tickets::comment(&root, id, &by, text.unwrap_or_default(), &[], false).and_then(|_| tickets::load_goal(&root, id)),
        other => {
            return Err(bad(
                "goal.update",
                format!("action: `{other}` is not an action; use state (with to), edit, close, round, restore or comment"),
            ));
        }
    }
    .map_err(|error| refusal("goal.update", error))?;
    goal_reply("goal.update", &root, goal, &by)
}
