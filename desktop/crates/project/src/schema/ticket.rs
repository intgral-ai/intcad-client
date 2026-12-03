//! Wire shapes for `ticket.list`, `ticket.inspect`, `ticket.create`, `ticket.draft`, `ticket.edit`,
//! `ticket.update`, `goal.create` and `goal.update`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::project::tickets::{Event, Goal, Measured, Part, Progress, Ticket};

/// List the project's part tickets (no parameters).
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct TicketListParams {}

/// One ticket or goal by its id.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct TicketInspectParams {
    /// The ticket's id, such as `T-2`, or a goal's, such as `G-1`.
    pub id: String,
}

/// Make one ticket, a piece of work: confirmed (`ticket.create`) or a draft (`ticket.draft`).
/// Unknown keys are refused, so a draft in the old one-`part` shape does not lose its part.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TicketDraftParams {
    /// What is to be done, in a few words.
    pub title: String,
    /// What the ticket asks for, in full.
    #[serde(default)]
    pub text: Option<String>,
    /// The requirement lines it carries, one each, with numbers and units; may be empty.
    #[serde(default)]
    pub requirements: Vec<String>,
    /// The ticket it is a sub-ticket of (one level deep). Left out: a ticket of its own.
    #[serde(default)]
    pub parent: Option<String>,
    /// The goal it serves, such as `G-1`. Left out: a ticket on its own.
    #[serde(default)]
    pub goal: Option<String>,
    /// The parts it bears on, none, one or several: `[{kind: component | body, id}]`.
    #[serde(default)]
    pub parts: Vec<Part>,
    /// Files already in the project folder it points to, as paths relative to that folder (never
    /// inside `.intcad/`).
    #[serde(default)]
    pub attachments: Vec<String>,
    /// The tickets it waits for, such as `["T-3"]`: the Assistant takes it once those are done.
    #[serde(default)]
    pub waits: Vec<String>,
    /// Ask the app to attach a picture of the 3D view as it is now.
    #[serde(default)]
    pub view: bool,
}

/// Change a ticket's title, text, requirements, goal, parent, waits or parts, saying why. Unknown
/// keys (attachments) are refused.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TicketEditParams {
    pub id: String,
    /// Why the ticket changes; kept on its record. Required.
    #[serde(default)]
    pub why: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub requirements: Option<Vec<String>>,
    /// A goal's id; `""` takes the ticket out of its goal.
    #[serde(default)]
    pub goal: Option<String>,
    /// A ticket's id; `""` makes it a ticket of its own.
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub waits: Option<Vec<String>>,
    /// The parts it bears on, as a whole list, to correct the ones the app recorded.
    #[serde(default)]
    pub parts: Option<Vec<Part>>,
}

/// Set a ticket's state, comment on a ticket, say the ticket the Assistant works is finished,
/// blocked or taken up again, void a ticket or restore a void one.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct TicketUpdateParams {
    pub id: String,
    /// `state` (with `to`), `comment` (with `text`), `finished` (with `text`: what was changed, on
    /// which parts, what was not done), `block` (with `text`: why), `unblock`, `void` (with `text`:
    /// why) or `restore`.
    pub action: String,
    /// For `state`: `draft`, `confirmed` (accepts a draft), `in_progress`, `waiting`, `done`,
    /// `blocked` or `void`.
    #[serde(default)]
    pub to: Option<String>,
    /// What the agent writes: the comment, what it did when finished, why it is blocked.
    #[serde(default)]
    pub text: Option<String>,
    /// The same as `text`, as earlier calls named it.
    #[serde(default)]
    pub reason: Option<String>,
    /// For `comment` and `finished`: paths of files in the project to show with it, at most 5.
    #[serde(default)]
    pub attachments: Vec<String>,
    /// For `comment` and `finished`: ask the app to add a picture of the 3D view as it is now.
    #[serde(default)]
    pub view: bool,
}

/// Make a goal: the person's request word for word, and the numbers to check at the end.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GoalCreateParams {
    pub title: String,
    /// The person's words, word for word.
    pub request: String,
    /// The numbers to check at the end, one line each with its unit.
    #[serde(default)]
    pub checks: Vec<String>,
    /// Files already in the project folder it points to, as paths relative to that folder; the
    /// Spec files are linked by themselves.
    #[serde(default)]
    pub attachments: Vec<String>,
}

/// Change a goal: its state, its fields, a round's close, a new round, a restore, a comment.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GoalUpdateParams {
    pub id: String,
    /// `state` (with `to`), `edit` (with `text`: why), `close` (with `results`), `round` (with
    /// `request`), `restore` or `comment` (with `text`).
    pub action: String,
    /// For `state`: `open`, `blocked` or `void`.
    #[serde(default)]
    pub to: Option<String>,
    /// Why (blocked, void, edit), what the closing line says, or the comment.
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    /// For `edit`: the goal's request; for `round`: the person's words for the new round.
    #[serde(default)]
    pub request: Option<String>,
    #[serde(default)]
    pub checks: Option<Vec<String>>,
    /// For `edit`: the files of the project it points to, as a whole list.
    #[serde(default)]
    pub attachments: Option<Vec<String>>,
    /// For `close`: one measured value for every check.
    #[serde(default)]
    pub results: Vec<Measured>,
    /// For `close`: a picture of the whole design, a file of the project.
    #[serde(default)]
    pub picture: Option<String>,
}

/// A goal with how far it is.
#[derive(Debug, Serialize, JsonSchema)]
pub struct GoalView {
    #[serde(flatten)]
    pub goal: Goal,
    pub progress: Progress,
}

/// Every ticket and goal of the project.
#[derive(Debug, Serialize, JsonSchema)]
pub struct TicketsReply {
    pub tickets: Vec<Ticket>,
    pub goals: Vec<GoalView>,
}

/// The ticket the Assistant takes next (`project::tickets::next_ready`).
#[derive(Debug, Serialize, JsonSchema)]
pub struct NextTicket {
    pub id: String,
    pub title: String,
}

/// One ticket and its record, and the ticket ready next (none: every ticket is done, blocked,
/// waits or is someone else's).
#[derive(Debug, Serialize, JsonSchema)]
pub struct TicketReply {
    pub ticket: Ticket,
    pub events: Vec<Event>,
    pub next: Option<NextTicket>,
}

/// One goal and its record, and the ticket ready next.
#[derive(Debug, Serialize, JsonSchema)]
pub struct GoalReply {
    pub goal: GoalView,
    pub events: Vec<Event>,
    pub next: Option<NextTicket>,
}

/// A ticket or a goal, and its record.
#[derive(Debug, Serialize, JsonSchema)]
pub struct InspectReply {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket: Option<Ticket>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<GoalView>,
    pub events: Vec<Event>,
}
