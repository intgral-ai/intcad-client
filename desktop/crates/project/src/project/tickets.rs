//! Part tickets: the pieces of work a project's design has to go through, and the goals they
//! serve, kept by the app in `.intcad/tickets/` (the folder holds only what the app generates).
//!
//! A ticket is a piece of work. It may bear on no part, one or several; it may be a sub-ticket of
//! another, one level deep; it may wait for other tickets; it may belong to a goal. A goal holds a
//! person's request word for word and the numbers to check at the end, and is worked in rounds: a
//! round closes when every ticket of the goal is done and every check has a measured value that
//! passes; a new round opens the closed goal again.
//!
//! Each ticket and goal is one JSON file named by its own id, `<uid>.json`, which no copy of the
//! folder on another computer gives again; the number people see (`T-3`, `G-1`) is inside the
//! file. A ticket an earlier build wrote as `T-<n>.json` keeps that name, and its number is its
//! id. A file names the tickets and goals it refers to (`parent`, `waits`, `goal`) by their ids;
//! what the store hands out names them by number. Every step that changes a ticket or a goal also
//! appends one line to `events.jsonl`, which is never rewritten, so the record says who changed
//! what and when: a person, a person's Assistant, or the app, with the login account the host
//! passed in. Nothing in the folder names a path of this computer, so a copy of the project
//! folder opens elsewhere with everything in it.
//!
//! Who may do what is decided here, not by the caller. A person and the Assistant both make,
//! accept, start, finish, edit, void and restore tickets, and move them to any state; Done keeps
//! one gate for both, the ticket's sub-tickets ([`why_not_done`]). Only a person deletes a
//! ticket, only a person restores a deleted one, and only a person deletes one for good
//! ([`purge`]). The Assistant takes up only tickets
//! assigned to its own person or to nobody, one at a time per Assistant, never one that waits for
//! a ticket not done. A person's step names the revision the person saw, and is refused when the
//! ticket has changed since. Making a ticket needs a login account, and on the free plan one
//! account keeps at most [`FREE_TICKETS`] tickets across its projects ([`count_own`]).
//!
//! Attachments are ordinary files of the project, outside `.intcad/`: a ticket keeps their paths.
//! [`take_in`] copies a file from outside under the project's `attachments/`.
//!
//! Experiment (branch `experiment/part-tickets`, 2026-11-26): the demo of the part-ticket loop.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use solidcraft_io::vfs::{self, PathScope};

/// The folder inside `.intcad/`.
pub const DIR: &str = "tickets";
/// The append-only record of every step.
pub const EVENTS: &str = "events.jsonl";
/// The project's folder for files brought in from outside it (an ordinary folder of the project).
pub const ATTACHMENTS: &str = "attachments";
/// The layout this build writes. It reads 1 and 2 as well: one `part` in 1 is a list of parts here.
pub const SCHEMA_VERSION: u32 = 3;
/// Limits on what a caller, or a folder copied from elsewhere, may hold: both are hostile.
pub const MAX_TICKETS: usize = 10_000;
pub const MAX_TITLE: usize = 200;
pub const MAX_TEXT: usize = 8000;
pub const MAX_LINES: usize = 40;
pub const MAX_LINE: usize = 400;
pub const MAX_REASON: usize = 1000;
/// A comment's text, and what the agent writes when it says it has finished or is blocked.
pub const MAX_COMMENT: usize = 4000;
pub const MAX_COMMENT_FILES: usize = 5;
pub const MAX_PARTS: usize = 50;
pub const MAX_ATTACHMENTS: usize = 20;
pub const MAX_WAITS: usize = 20;
pub const MAX_PATH: usize = 400;
/// An account's id or name as a record keeps it.
pub const MAX_NAME: usize = 128;
pub const MAX_ROUNDS: usize = 100;
/// The largest ticket or goal file read.
pub const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// The largest file [`take_in`] copies into the project.
pub const MAX_ATTACHMENT_BYTES: u64 = 100 * 1024 * 1024;
/// The most record lines one read returns, newest last.
pub const MAX_EVENTS: usize = 2000;
/// The most tickets one account keeps across its projects on the free plan.
pub const FREE_TICKETS: usize = 50;
/// The environment variable that turns part tickets on for a program with no preferences
/// (`intcad-cli mcp`): `1`, `true` or `on`.
pub const SWITCH_ENV: &str = "SOLIDCRAFT_PART_TICKETS";

/// Bumped on every write, so a panel knows when to read the folder again.
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// How many times any ticket store in this process was written.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// Whether the app in this process has part tickets on, as it last said ([`note_switch`]).
static SWITCH: AtomicBool = AtomicBool::new(false);

/// The app says, each frame, whether part tickets are on (its preference): its control channel
/// tells outside MCP clients ([`switch_noted`]), which list the ticket tools only then.
pub fn note_switch(on: bool) {
    SWITCH.store(on, Ordering::Relaxed);
}

/// Whether the app in this process last said part tickets are on.
pub fn switch_noted() -> bool {
    SWITCH.load(Ordering::Relaxed)
}

/// Where a ticket stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Written as a draft; nobody works on it before it is accepted.
    Draft,
    /// Accepted (or written so); it can be handed to the Assistant or worked.
    Confirmed,
    /// Somebody works it: the Assistant or a person (`worker`).
    InProgress,
    /// It waits for a person to confirm it.
    Waiting,
    Done,
    /// Stopped, with the reason (`blocked`).
    Blocked,
    /// Set aside as no longer needed, with the reason (`void`); it can be restored.
    Void,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Draft => "draft",
            State::Confirmed => "confirmed",
            State::InProgress => "in_progress",
            State::Waiting => "waiting",
            State::Done => "done",
            State::Blocked => "blocked",
            State::Void => "void",
        }
    }
}

/// Where a goal stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GoalState {
    /// Its round is being worked.
    Open,
    /// Stopped, with the reason (`blocked`): a check that failed, or what is needed.
    Blocked,
    /// Its last round closed with every check measured and passing.
    Closed,
    /// Set aside, with the reason (`void`); it can be restored.
    Void,
}

impl GoalState {
    pub fn as_str(self) -> &'static str {
        match self {
            GoalState::Open => "open",
            GoalState::Blocked => "blocked",
            GoalState::Closed => "closed",
            GoalState::Void => "void",
        }
    }
}

/// What made a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Actor {
    Person,
    Agent,
    App,
}

/// Who works a ticket once it is started.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Worker {
    Assistant,
    Person,
}

/// A login account as the host passes it in: its id and the person's name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Person {
    pub account: String,
    pub name: String,
}

/// Who made a step or a ticket: a person, the Assistant of a person, or the app. For the
/// Assistant, `account` and `name` are the person's whose Assistant it is. Empty when the host
/// passed no account (and always for the app).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Who {
    pub kind: Actor,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub account: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
}

impl Who {
    /// The app itself.
    pub fn app() -> Self {
        Who { kind: Actor::App, account: String::new(), name: String::new() }
    }

    /// A person (`Actor::Person`) or a person's Assistant (`Actor::Agent`), by the account the
    /// host passed in; none: nobody is signed in.
    pub fn of(kind: Actor, person: Option<&Person>) -> Self {
        let (account, name) = person.map(|p| (capped(&p.account), capped(&p.name))).unwrap_or_default();
        Who { kind, account, name }
    }

    /// The person behind it: the person, or the person whose Assistant it is.
    pub fn person(&self) -> Option<Person> {
        (self.kind != Actor::App && !self.account.is_empty()).then(|| Person { account: self.account.clone(), name: self.name.clone() })
    }

    /// The name to show people ([`shown_name`]).
    pub fn shown(&self) -> Option<&str> {
        shown_name(&self.account, &self.name)
    }
}

impl Person {
    /// The name to show people ([`shown_name`]).
    pub fn shown(&self) -> Option<&str> {
        shown_name(&self.account, &self.name)
    }
}

/// A record's name as people see it: none when it is empty or only repeats the account id, which
/// earlier builds wrote as the name since login gives no other. The id itself is never shown.
fn shown_name<'a>(account: &str, name: &'a str) -> Option<&'a str> {
    let name = name.trim();
    (!name.is_empty() && name != account.trim()).then_some(name)
}

/// An account's id or name as a record keeps it: trimmed, no control characters, capped.
fn capped(text: &str) -> String {
    text.trim().chars().filter(|c| !c.is_control()).take(MAX_NAME).collect()
}

/// The plan of the signed-in account, as the host reads it from login.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Plan {
    /// At most [`FREE_TICKETS`] of one's own tickets across one's projects.
    #[default]
    Free,
    /// No limit.
    Pro,
}

/// What the free plan's limit is counted over: the plan, and the project folders whose tickets
/// count with the one being written (the project itself always counts).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Limit {
    pub plan: Plan,
    pub projects: Vec<PathBuf>,
}

/// What the host tells the ticket commands: whether part tickets are on, the signed-in account
/// (the Assistant works for that person), and the limit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Host {
    pub enabled: bool,
    pub account: Option<Person>,
    pub limit: Limit,
}

impl Host {
    /// The signed-in person.
    pub fn person(&self) -> Who {
        Who::of(Actor::Person, self.account.as_ref())
    }

    /// The signed-in person's Assistant.
    pub fn assistant(&self) -> Who {
        Who::of(Actor::Agent, self.account.as_ref())
    }
}

/// Whether [`SWITCH_ENV`] turns part tickets on.
pub fn switched_on_by_env() -> bool {
    switch_on(std::env::var(SWITCH_ENV).ok().as_deref())
}

/// Whether a value of [`SWITCH_ENV`] turns part tickets on.
fn switch_on(value: Option<&str>) -> bool {
    value.is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on"))
}

/// A part a ticket bears on: a component of the design, or a body in a design of one part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Part {
    /// `component` or `body`.
    pub kind: String,
    /// The component's or body's id (or name) in the design.
    pub id: String,
}

/// One ticket, as the store hands it out: the tickets and goal it refers to by number.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Ticket {
    pub schema_version: u32,
    /// Its own id, which names its file; never given again, on any computer.
    #[serde(default)]
    pub uid: String,
    /// The number people see, `T-<n>`.
    pub id: String,
    /// The ticket it is a sub-ticket of, one level deep; none for a ticket of its own.
    #[serde(default)]
    pub parent: Option<String>,
    /// The goal it serves, `G-<n>`; none: a ticket on its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<String>,
    /// The goal's round it was made in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round: Option<u32>,
    pub title: String,
    #[serde(default)]
    pub text: String,
    /// The requirement lines it carries, each one citable on its own; may be empty.
    #[serde(default)]
    pub requirements: Vec<String>,
    /// The design file it is about: a path relative to the project folder, `/` between names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design: Option<String>,
    /// The parts it bears on: none, one or several.
    #[serde(default)]
    pub parts: Vec<Part>,
    /// Files of the project it points to: paths relative to the project folder, `/` between
    /// names, never inside `.intcad/`.
    #[serde(default)]
    pub attachments: Vec<String>,
    /// Those of `attachments` not in the project folder now (renamed, deleted, not copied): found
    /// on reading, never written.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    /// The tickets it waits for: the Assistant does not take it before they are done; a person
    /// is only reminded.
    #[serde(default)]
    pub waits: Vec<String>,
    /// Who works it: the Assistant, a person, or nobody (none).
    #[serde(default)]
    pub worker: Option<Worker>,
    /// Whose Assistant, or which person, works it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worked_by: Option<Who>,
    /// Who made it; none for a ticket an earlier build made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator: Option<Who>,
    /// The person it is assigned to: its creator's person when it was made; none: nobody.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<Person>,
    /// Deleted or declined by a person: kept with its record, restorable by a person.
    #[serde(default)]
    pub deleted: bool,
    /// The parent it was deleted together with: restoring that parent brings it back too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted_with: Option<String>,
    /// The agent asked, drafting it, for a picture of the 3D view; the app has not attached it yet.
    #[serde(default)]
    pub wants_view: bool,
    pub state: State,
    /// Why it was stopped, while it is blocked.
    #[serde(default)]
    pub blocked: Option<String>,
    /// Why it was set aside, while it is void.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub void: Option<String>,
    /// The state restoring a void ticket brings back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voided_from: Option<State>,
    /// One more on every step.
    pub revision: u64,
    pub created: String,
    pub updated: String,
}

/// A check of a goal measured at a round's close.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Measured {
    /// The check line, as the goal holds it.
    pub check: String,
    /// The value measured on the whole design, with its unit.
    pub measured: String,
    pub pass: bool,
}

/// One round of a goal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Round {
    /// From 1.
    pub number: u32,
    /// The person's words that opened it; none for the first round, which the request opened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<String>,
    pub opened: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed: Option<String>,
    /// Each check's measured value at its close.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<Measured>,
    /// A picture of the whole design at its close: a file of the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// The copy of the design file made at its close, under the project's `attachments/`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design: Option<String>,
}

/// One goal, as the store hands it out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Goal {
    pub schema_version: u32,
    #[serde(default)]
    pub uid: String,
    /// The number people see, `G-<n>`.
    pub id: String,
    pub title: String,
    /// The person's request, word for word.
    pub request: String,
    /// The numbers to check at the end, one line each with its unit.
    #[serde(default)]
    pub checks: Vec<String>,
    /// Files of the project it points to (the Spec files, drawings, pictures), as a ticket's.
    #[serde(default)]
    pub attachments: Vec<String>,
    /// Those of `attachments` not in the project folder now: found on reading, never written.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    pub state: GoalState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub void: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voided_from: Option<GoalState>,
    /// Its rounds, the first one opened with it.
    #[serde(default)]
    pub rounds: Vec<Round>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator: Option<Who>,
    pub revision: u64,
    pub created: String,
    pub updated: String,
}

/// How far a goal is: its done tickets of all its tickets, void and deleted ones left out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

/// One line of the record.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Event {
    pub at: String,
    /// What made the step; `by` says who.
    pub actor: Actor,
    /// The kind, the login account and the name of who made it; none on an earlier build's line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<Who>,
    /// The number of the ticket or goal, as it was then.
    pub ticket: String,
    /// The ticket's or goal's own id; none on an earlier build's line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uid: Option<String>,
    /// `drafted`, `created`, `edited`, `confirmed`, `declined`, `deleted`, `restored`, `started`,
    /// `taken`, `moved`, `done`, `finished`, `blocked`, `unblocked`, `voided`, `closed`, `round`,
    /// `view_attached`, `comment` (its text is `note`), `comment_view` (the picture a line asked
    /// for; `note` is that line's `at`), `purged` (deleted for good).
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<State>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<State>,
    /// A goal's state before and after the step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_from: Option<GoalState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_to: Option<GoalState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Files in the project that a comment, or the agent's finished line, carries.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<String>,
    /// The agent asked for a picture of the 3D view with this line; the app adds it as a
    /// `comment_view` line ([`comment_view`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub view: bool,
    pub revision: u64,
}

/// What a new ticket is made of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub title: String,
    pub text: String,
    pub requirements: Vec<String>,
    /// The ticket it is a sub-ticket of; none: a ticket of its own.
    pub parent: Option<String>,
    /// The goal it serves; none: a ticket on its own.
    pub goal: Option<String>,
    /// The design file it is about, relative to the project folder.
    pub design: Option<String>,
    pub parts: Vec<Part>,
    /// Paths of files already in the project ([`take_in`] brings one in from outside).
    pub attachments: Vec<String>,
    pub waits: Vec<String>,
    /// Ask the app for a picture of the 3D view as it is now ([`attach_view`]).
    pub view: bool,
}

/// What one save changes; none: left as it is. `parent` and `goal`: `Some(None)` takes the ticket
/// out from under its parent or goal.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edit {
    pub title: Option<String>,
    pub text: Option<String>,
    pub requirements: Option<Vec<String>>,
    pub parent: Option<Option<String>>,
    pub goal: Option<Option<String>>,
    pub parts: Option<Vec<Part>>,
    pub attachments: Option<Vec<String>>,
    pub waits: Option<Vec<String>>,
}

/// What a new goal is made of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NewGoal {
    pub title: String,
    /// The person's request, word for word.
    pub request: String,
    /// The numbers to check at the end, one line each with its unit.
    pub checks: Vec<String>,
    /// Files of the project it points to, besides the Spec files it links by itself.
    pub attachments: Vec<String>,
}

/// What a save of a goal changes; none: left as it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GoalEdit {
    pub title: Option<String>,
    pub request: Option<String>,
    pub checks: Option<Vec<String>>,
    pub attachments: Option<Vec<String>>,
}

/// A round's close: each check's measured value, and what is kept with it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Close {
    pub results: Vec<Measured>,
    /// A picture of the whole design: a file of the project.
    pub picture: Option<String>,
    /// The design file to copy, relative to the project folder.
    pub design: Option<String>,
    /// The design as it is now, written in place of the file's bytes: the round keeps what it
    /// closed on, saved or not.
    pub design_bytes: Option<Vec<u8>>,
    /// What the closing line says.
    pub text: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum TicketError {
    #[error("there is no ticket {0}")]
    NoSuchTicket(String),
    #[error("there is no goal {0}")]
    NoSuchGoal(String),
    #[error("{0}")]
    Refused(String),
    /// A person's step on a ticket that has changed since they saw it.
    #[error("{id} has changed since you saw it (revision {seen}, now {now}): look at it again")]
    Stale { id: String, seen: u64, now: u64 },
    /// Done before its gate opened ([`why_not_done`]); `message` says it in the store's words.
    #[error("{message}")]
    NotDone { why: NotDone, message: String },
    /// Handed to the Assistant while it waits for tickets not done yet.
    #[error("{id} waits for {}: the Assistant takes it once those are done", .open.join(", "))]
    Waits { id: String, open: Vec<String> },
    #[error("{0}")]
    Invalid(String),
    #[error("{file}: {message}")]
    Damaged { file: String, message: String },
    #[error("{path}: {message}")]
    Io { path: String, message: String },
}

fn io(path: &Path, error: &std::io::Error) -> TicketError {
    TicketError::Io { path: path.display().to_string(), message: error.to_string() }
}

fn check_store_path(root: &Path, path: &Path, regular_file: bool) -> Result<(), TicketError> {
    let Some(scope) = vfs::current_scope() else { return Ok(()) };
    let denied = || TicketError::Refused("the request's file scope does not permit the ticket store".into());
    let base = if root.as_os_str().is_empty() { Path::new(".") } else { root };
    let own = PathScope::new([base.to_path_buf()]);
    let text = path.to_str().ok_or_else(denied)?;
    scope.check(text).and_then(|_| own.check(text)).map_err(|_| denied())?;
    if regular_file {
        match fs::symlink_metadata(path) {
            Ok(meta) => {
                if !meta.is_file() {
                    return Err(denied());
                }
                #[cfg(unix)]
                if std::os::unix::fs::MetadataExt::nlink(&meta) != 1 {
                    return Err(denied());
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(io(path, &error)),
        }
    }
    Ok(())
}

/// `<project>/.intcad/tickets`.
pub fn folder(root: &Path) -> PathBuf {
    root.join(super::FOLDER).join(DIR)
}

/// `T-` and a number from 1: a ticket's number.
pub fn number(id: &str) -> Option<u32> {
    numbered(id, "T-")
}

/// `G-` and a number from 1: a goal's number.
pub fn goal_number(id: &str) -> Option<u32> {
    numbered(id, "G-")
}

fn numbered(id: &str, prefix: &str) -> Option<u32> {
    let digits = id.strip_prefix(prefix)?;
    if digits.is_empty() || digits.len() > 6 || !digits.bytes().all(|b| b.is_ascii_digit()) || digits.starts_with('0') {
        return None;
    }
    digits.parse().ok()
}

/// The names a ticket or goal file may have, so an id is never a path: a new id (36 lowercase hex
/// digits and dashes, as [`new_uid`] makes them), or an earlier build's ticket number.
fn uid_ok(uid: &str) -> bool {
    number(uid).is_some()
        || (uid.len() == 36
            && uid
                .char_indices()
                .all(|(at, c)| if matches!(at, 8 | 13 | 18 | 23) { c == '-' } else { c.is_ascii_digit() || ('a'..='f').contains(&c) }))
}

/// A new id for a ticket or goal file, one no file in the folder has.
fn new_uid(root: &Path) -> Result<String, TicketError> {
    for _ in 0..8 {
        let uid = super::new_project_id();
        if !folder(root).join(format!("{uid}.json")).exists() {
            return Ok(uid);
        }
    }
    Err(TicketError::Refused("no free id for a new ticket file".into()))
}

#[cfg(not(target_arch = "wasm32"))]
fn now() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0);
    solidcraft_engine::validation::timestamp(ms)
}

/// The browser build keeps no project folder, so no ticket is ever written there.
#[cfg(target_arch = "wasm32")]
fn now() -> String {
    String::new()
}

/// Every ticket and goal file of the folder, as JSON, with the id that names it.
fn files(root: &Path) -> Result<Vec<(String, PathBuf, Value)>, TicketError> {
    let dir = folder(root);
    check_store_path(root, &dir, false)?;
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(io(&dir, &error)),
    };
    let mut found = Vec::new();
    let scoped = vfs::current_scope().is_some();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) if scoped => return Err(io(&dir, &error)),
            Err(_) => continue,
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(uid) = name.strip_suffix(".json").filter(|uid| uid_ok(uid)) else { continue };
        if found.len() >= MAX_TICKETS {
            if scoped {
                return Err(TicketError::Refused("the ticket store contains more records than can be verified".into()));
            }
            break;
        }
        let path = entry.path();
        check_store_path(root, &path, true)?;
        let damaged = |message: String| TicketError::Damaged { file: path.display().to_string(), message };
        let meta = fs::metadata(&path).map_err(|error| io(&path, &error))?;
        if meta.len() > MAX_FILE_BYTES {
            return Err(damaged(format!("larger than {MAX_FILE_BYTES} bytes")));
        }
        let bytes = fs::read(&path).map_err(|error| io(&path, &error))?;
        let value: Value = serde_json::from_slice(&bytes).map_err(|error| damaged(error.to_string()))?;
        if let Some(held) = value.get("uid").and_then(Value::as_str).filter(|held| *held != uid) {
            return Err(damaged(format!("the file holds {}", held.chars().take(40).collect::<String>())));
        }
        found.push((uid.to_string(), path, value));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(found)
}

/// Each file's id and the number inside it.
fn index(files: &[(String, PathBuf, Value)]) -> Vec<(String, String)> {
    files.iter().filter_map(|(uid, _, value)| Some((uid.clone(), value.get("id")?.as_str()?.to_string()))).collect()
}

/// Rewrite the references a file holds (`parent`, `goal`, `waits`) by `map`; one it does not know
/// is left as it is.
fn translate(value: &mut Value, map: &dyn Fn(&str) -> Option<String>) {
    let Some(fields) = value.as_object_mut() else { return };
    for key in ["parent", "goal"] {
        if let Some(Value::String(reference)) = fields.get_mut(key)
            && let Some(other) = map(reference)
        {
            *reference = other;
        }
    }
    if let Some(Value::Array(waits)) = fields.get_mut("waits") {
        for wait in waits {
            if let Value::String(reference) = wait
                && let Some(other) = map(reference)
            {
                *reference = other;
            }
        }
    }
}

/// What the folder holds: its tickets and its goals, each by number, references by number.
struct Folder {
    tickets: Vec<Ticket>,
    goals: Vec<Goal>,
}

fn read_all(root: &Path) -> Result<Folder, TicketError> {
    read_folder(root, true)
}

fn read_folder(root: &Path, resolve_attachments: bool) -> Result<Folder, TicketError> {
    let files = files(root)?;
    let index = index(&files);
    let shown = |reference: &str| index.iter().find(|(uid, _)| uid == reference).map(|(_, id)| id.clone());
    let mut tickets = Vec::new();
    let mut goals = Vec::new();
    for (uid, path, mut value) in files {
        translate(&mut value, &shown);
        let damaged = |message: String| TicketError::Damaged { file: path.display().to_string(), message };
        let version = value.get("schemaVersion").and_then(Value::as_u64).unwrap_or(0);
        if version > u64::from(SCHEMA_VERSION) {
            return Err(damaged(format!("schema version {version} is newer than this build's {SCHEMA_VERSION}")));
        }
        if value.get("id").and_then(Value::as_str).is_some_and(|id| goal_number(id).is_some()) {
            let mut goal: Goal = serde_json::from_value(value).map_err(|error| damaged(error.to_string()))?;
            if resolve_attachments {
                goal.missing = missing(root, &goal.attachments);
            }
            goal.uid = uid;
            goal.schema_version = SCHEMA_VERSION;
            goals.push(goal);
            continue;
        }
        if version < 2
            && let Some(fields) = value.as_object_mut()
            && let Some(part) = fields.remove("part")
            && !part.is_null()
        {
            fields.insert("parts".into(), Value::Array(vec![part]));
        }
        let mut ticket: Ticket = serde_json::from_value(value).map_err(|error| damaged(error.to_string()))?;
        if number(&ticket.id).is_none() || (number(&uid).is_some() && ticket.id != uid) {
            return Err(damaged(format!("the file holds ticket {}", ticket.id.chars().take(40).collect::<String>())));
        }
        if version < 2 {
            // Layout 1 made its first ticket the top ticket by rule; nobody chose those parents.
            ticket.parent = None;
            if matches!(ticket.state, State::InProgress | State::Blocked | State::Waiting | State::Done) {
                ticket.worker = Some(Worker::Assistant);
            }
        }
        if resolve_attachments {
            ticket.missing = missing(root, &ticket.attachments);
        }
        ticket.uid = uid;
        ticket.schema_version = SCHEMA_VERSION;
        tickets.push(ticket);
    }
    tickets.sort_by_key(|ticket| number(&ticket.id));
    goals.sort_by_key(|goal| goal_number(&goal.id));
    Ok(Folder { tickets, goals })
}

/// Those of `paths` (files of the project) that are not files in the project folder now: gone,
/// renamed, or a path a ticket may not keep (a `..`, an absolute path, `.intcad/`, a link out of
/// the folder) written by another build or by hand. A link that is gone never stops a ticket or a
/// goal from reading, and it is never read either.
fn missing(root: &Path, paths: &[String]) -> Vec<String> {
    paths.iter().filter(|path| in_project(root, path).is_none()).cloned().collect()
}

/// The full path of `path`, a file a ticket or goal keeps as saved, when it is a file in the
/// project folder now. The same rules [`project_file`] checks when a path is written are applied
/// again here, because a saved file may have been written by another build, copied from another
/// project or edited by hand: a `..`, an absolute path, `.intcad/` and a link whose target lies
/// outside the folder are not files of the project. `None` also for one that is gone, which a
/// reader marks missing.
pub fn in_project(root: &Path, path: &str) -> Option<PathBuf> {
    project_rule(root, path, false).ok()
}

/// The full path of a saved file the page may be served, when it lies inside the project folder
/// now: `..`, an absolute path and a link whose target lies outside the folder are not, but the
/// app's own folder is allowed, because a goal keeps its rounds' pictures and design copies under
/// `.intcad/rounds/`([`rounds_folder`]) and a person's paths never go there (creation refuses them).
pub fn served_file(root: &Path, path: &str) -> Option<PathBuf> {
    project_rule(root, path, true).ok()
}

/// Every ticket of the project by number, deleted and void ones included (marked). A project with
/// no tickets has an empty list. A file of layout 1 is read as this layout: its one `part` becomes
/// the list of parts, its parent link goes, and a ticket somebody worked was worked by the
/// Assistant (the only worker then).
pub fn list(root: &Path) -> Result<Vec<Ticket>, TicketError> {
    Ok(read_all(root)?.tickets)
}

/// Every goal of the project by number.
pub fn goals(root: &Path) -> Result<Vec<Goal>, TicketError> {
    Ok(read_all(root)?.goals)
}

/// One ticket, by number.
pub fn load(root: &Path, id: &str) -> Result<Ticket, TicketError> {
    number(id).ok_or_else(|| TicketError::Invalid(format!("`{}` is not a ticket id; ids look like T-1", id.chars().take(40).collect::<String>())))?;
    list(root)?.into_iter().find(|ticket| ticket.id == id).ok_or_else(|| TicketError::NoSuchTicket(id.to_string()))
}

/// One goal, by number.
pub fn load_goal(root: &Path, id: &str) -> Result<Goal, TicketError> {
    goal_number(id)
        .ok_or_else(|| TicketError::Invalid(format!("`{}` is not a goal id; ids look like G-1", id.chars().take(40).collect::<String>())))?;
    goals(root)?.into_iter().find(|goal| goal.id == id).ok_or_else(|| TicketError::NoSuchGoal(id.to_string()))
}

/// The design file at `path`, relative to the project folder `root` with `/` between names, when
/// it is a file inside that folder.
pub fn relative_design(root: &Path, path: &Path) -> Option<String> {
    let root = crate::path::plain_path(root).ok()?;
    let path = crate::path::plain_path(path).ok()?;
    if !path.is_file() {
        return None;
    }
    #[cfg(windows)]
    {
        // Windows compares folder and file names case-insensitively, like `same_path` and
        // `path_within`; the candidate keeps the spelling the person opened.
        windows_relative_design(&root.to_string_lossy(), &path.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        let inside = path.strip_prefix(&root).ok()?;
        Some(inside.components().map(|name| name.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"))
    }
}

/// The Windows relative rule used by [`relative_design`], split out so it is testable on every
/// platform.
#[cfg(any(windows, test))]
fn windows_relative_design(root: &str, path: &str) -> Option<String> {
    crate::path::windows_relative_text(path, root)
}

/// How far `goal` is among `tickets`.
pub fn progress(goal: &str, tickets: &[Ticket]) -> Progress {
    let counted: Vec<&Ticket> = tickets.iter().filter(|t| t.goal.as_deref() == Some(goal) && !t.deleted && t.state != State::Void).collect();
    Progress { done: counted.iter().filter(|t| t.state == State::Done).count(), total: counted.len() }
}

/// The tickets `account` made, in person or by its Assistant, across the project folders `roots`
/// (each counted once; one that cannot be read counts none), void and deleted ones left out. The
/// free plan's limit counts these.
pub fn count_own(account: &str, roots: &[PathBuf]) -> usize {
    if account.is_empty() {
        return 0;
    }
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut count = 0;
    for root in roots {
        let real = fs::canonicalize(root).unwrap_or_else(|_| root.clone());
        let real = crate::path::plain_path_or_self(&real);
        if seen.contains(&real) {
            continue;
        }
        seen.push(real);
        count += list(root)
            .map(|tickets| {
                tickets.iter().filter(|t| !t.deleted && t.state != State::Void && t.creator.as_ref().is_some_and(|c| c.account == account)).count()
            })
            .unwrap_or(0);
    }
    count
}

/// The record, oldest first: of one ticket or goal, or of all. A damaged line is skipped, never
/// repaired.
pub fn events(root: &Path, ticket: Option<&str>) -> Result<Vec<Event>, TicketError> {
    let dir = folder(root);
    check_store_path(root, &dir, false)?;
    if dir.is_dir() {
        check_store_path(root, &dir.join(EVENTS), true)?;
    }
    let path = dir.join(EVENTS);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(io(&path, &error)),
    };
    let mut out: Vec<Event> =
        text.lines().filter_map(|line| serde_json::from_str::<Event>(line).ok()).filter(|event| ticket.is_none_or(|id| event.ticket == id)).collect();
    if out.len() > MAX_EVENTS {
        out.drain(..out.len() - MAX_EVENTS);
    }
    Ok(out)
}

/// Write a ticket or goal to its file, the references it holds by id.
fn write(root: &Path, uid: &str, record: &impl Serialize) -> Result<(), TicketError> {
    if !uid_ok(uid) {
        return Err(TicketError::Invalid(format!("`{}` is not a ticket file's id", uid.chars().take(40).collect::<String>())));
    }
    let index = index(&files(root)?);
    let own = |reference: &str| index.iter().find(|(_, id)| id == reference).map(|(uid, _)| uid.clone());
    let mut value = serde_json::to_value(record).map_err(|error| TicketError::Invalid(error.to_string()))?;
    translate(&mut value, &own);
    if let Some(fields) = value.as_object_mut() {
        fields.remove("missing");
    }
    let dir = folder(root);
    check_store_path(root, &dir, false)?;
    fs::create_dir_all(&dir).map_err(|error| io(&dir, &error))?;
    let path = dir.join(format!("{uid}.json"));
    check_store_path(root, &path, true)?;
    let bytes = serde_json::to_vec_pretty(&value).map_err(|error| TicketError::Invalid(error.to_string()))?;
    let result = if vfs::current_scope().is_some() {
        solidcraft_io::safe_write::write_atomic_no_follow(&path, &bytes)
    } else {
        solidcraft_io::safe_write::write_atomic(&path, &bytes, false)
    };
    result.map_err(|error| io(&path, &error))
}

fn append(root: &Path, event: &Event) -> Result<(), TicketError> {
    let dir = folder(root);
    check_store_path(root, &dir, false)?;
    fs::create_dir_all(&dir).map_err(|error| io(&dir, &error))?;
    let path = dir.join(EVENTS);
    check_store_path(root, &path, true)?;
    let mut line = serde_json::to_string(event).map_err(|error| TicketError::Invalid(error.to_string()))?;
    line.push('\n');
    let mut file = fs::OpenOptions::new().create(true).append(true).open(&path).map_err(|error| io(&path, &error))?;
    file.write_all(line.as_bytes()).map_err(|error| io(&path, &error))?;
    file.sync_data().map_err(|error| io(&path, &error))
}

/// What a step's record line says besides the ticket and its states.
struct Line {
    by: Who,
    action: &'static str,
    note: Option<String>,
    attachments: Vec<String>,
    view: bool,
}

impl Line {
    fn new(by: &Who, action: &'static str) -> Self {
        Self { by: by.clone(), action, note: None, attachments: Vec::new(), view: false }
    }

    fn note(mut self, note: Option<String>) -> Self {
        self.note = note;
        self
    }

    /// The record line for `id` (`uid`) at `revision`, written at `at`.
    fn event(self, at: &str, id: &str, uid: &str, revision: u64) -> Event {
        Event {
            at: at.to_string(),
            actor: self.by.kind,
            by: Some(self.by),
            ticket: id.to_string(),
            uid: Some(uid.to_string()),
            action: self.action.to_string(),
            from: None,
            to: None,
            goal_from: None,
            goal_to: None,
            note: self.note,
            attachments: self.attachments,
            view: self.view,
            revision,
        }
    }
}

/// Write the ticket, then its record line. The line names the revision the ticket now has.
fn begin_legacy_write(root: &Path) -> Result<Option<crate::work_items::lock::Lock>, TicketError> {
    use crate::work_items::{Git, lock::Lock, migrate};
    let refused = |error: &dyn std::fmt::Display| TicketError::Refused(format!("could not check the legacy Tickets writer: {error}"));
    // A non-Git project still uses the original store. A project with a Git marker
    // must never fall back to legacy writes after an error opening that repository.
    match fs::symlink_metadata(root.join(".git")) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(refused(&error)),
    }
    let git = Git::open(root).map_err(|error| refused(&error))?.exact_local_objects();
    if vfs::current_scope().is_some() {
        check_store_path(root, git.git_dir(), false)?;
        // Before creating anything, check each existing ancestor and the first
        // missing child. The scope API requires that a new path's parent exists.
        let state = git.private_read_path("");
        let dir = git.private_read_path("lock");
        check_store_path(root, &state, false)?;
        if state.is_dir() {
            check_store_path(root, &dir, false)?;
            if dir.is_dir() {
                for name in ["writer.guard", "writer.lock"] {
                    check_store_path(root, &dir.join(name), true)?;
                }
            }
        }
    }
    let lock = Lock::acquire(&git).map_err(|error| refused(&error))?;
    if migrate::legacy_cutover(&git).map_err(|error| refused(&error))? {
        return Err(TicketError::Refused("legacy Tickets are read-only after Work Items migration; use the versioned task instead".into()));
    }
    Ok(Some(lock))
}

fn commit(root: &Path, ticket: &Ticket, from: Option<State>, line: Line) -> Result<(), TicketError> {
    let _writer = begin_legacy_write(root)?;
    commit_locked(root, ticket, from, line)
}

fn commit_locked(root: &Path, ticket: &Ticket, from: Option<State>, line: Line) -> Result<(), TicketError> {
    check_event_destination(root)?;
    write(root, &ticket.uid, ticket)?;
    let mut event = line.event(&ticket.updated, &ticket.id, &ticket.uid, ticket.revision);
    event.from = from;
    event.to = Some(ticket.state).filter(|to| Some(*to) != from);
    let appended = append(root, &event);
    GENERATION.fetch_add(1, Ordering::Relaxed);
    appended
}

/// Write the goal, then its record line.
fn commit_goal(root: &Path, goal: &Goal, from: Option<GoalState>, line: Line) -> Result<(), TicketError> {
    let _writer = begin_legacy_write(root)?;
    commit_goal_locked(root, goal, from, line)
}

fn commit_goal_locked(root: &Path, goal: &Goal, from: Option<GoalState>, line: Line) -> Result<(), TicketError> {
    check_event_destination(root)?;
    write(root, &goal.uid, goal)?;
    let mut event = line.event(&goal.updated, &goal.id, &goal.uid, goal.revision);
    event.goal_from = from;
    event.goal_to = Some(goal.state).filter(|to| Some(*to) != from);
    let appended = append(root, &event);
    GENERATION.fetch_add(1, Ordering::Relaxed);
    appended
}

fn check_event_destination(root: &Path) -> Result<(), TicketError> {
    let dir = folder(root);
    check_store_path(root, &dir, false)?;
    if dir.is_dir() {
        check_store_path(root, &dir.join(EVENTS), true)?;
    }
    Ok(())
}

fn clean(text: &str, max: usize, what: &str) -> Result<String, TicketError> {
    let text = text.trim();
    if text.chars().count() > max {
        return Err(TicketError::Invalid(format!("the {what} is longer than {max} characters")));
    }
    Ok(text.to_string())
}

fn note(note: Option<String>) -> Result<Option<String>, TicketError> {
    Ok(note.map(|note| clean(&note, MAX_REASON, "note")).transpose()?.filter(|note| !note.is_empty()))
}

fn title(title: &str) -> Result<String, TicketError> {
    let title = clean(title, MAX_TITLE, "title")?;
    if title.is_empty() {
        return Err(TicketError::Invalid("a ticket needs a title: what is to be done, in a few words".into()));
    }
    Ok(title)
}

/// Requirement or check lines, checked and trimmed, empty ones dropped.
fn lines(requirements: &[String]) -> Result<Vec<String>, TicketError> {
    if requirements.len() > MAX_LINES {
        return Err(TicketError::Invalid(format!("a ticket carries at most {MAX_LINES} requirement lines")));
    }
    requirements.iter().map(|line| clean(line, MAX_LINE, "requirement line")).filter(|line| !matches!(line, Ok(l) if l.is_empty())).collect()
}

/// The parts a ticket bears on, checked, each once.
fn parts(parts: &[Part]) -> Result<Vec<Part>, TicketError> {
    if parts.len() > MAX_PARTS {
        return Err(TicketError::Invalid(format!("a ticket bears on at most {MAX_PARTS} parts")));
    }
    let mut out: Vec<Part> = Vec::new();
    for part in parts {
        if !matches!(part.kind.as_str(), "component" | "body") {
            return Err(TicketError::Invalid(format!(
                "`{}` is not a part kind; use component or body",
                part.kind.chars().take(40).collect::<String>()
            )));
        }
        let id = part.id.trim();
        if id.is_empty() || id.chars().count() > 128 {
            return Err(TicketError::Invalid("a part needs the id or name of its component or body".into()));
        }
        let part = Part { kind: part.kind.clone(), id: id.to_string() };
        if !out.contains(&part) {
            out.push(part);
        }
    }
    Ok(out)
}

/// Whether `name`, the first name of a path in the project, is the app's own folder.
fn apps_folder(name: &str) -> bool {
    name.eq_ignore_ascii_case(super::FOLDER)
}

/// Why a path a ticket keeps is not a file of the project: its shape, the app's own folder, no
/// such file, a file that cannot be read, or a link whose target lies outside the folder.
enum Rule {
    Shape,
    Relative,
    Apps,
    Absent,
    Unreadable,
    Outside,
}

/// A path of a file in the project as a ticket keeps it (`what`: an attachment, a design, a
/// picture): relative to the project folder, `/` between names, the file there and inside the
/// folder (no `..`, no link out of it), outside `.intcad/`, which holds only what the app generates.
fn project_file(root: &Path, path: &str, what: &str) -> Result<String, TicketError> {
    let path = path.trim();
    let shown: String = path.chars().take(80).collect();
    project_rule(root, path, false).map_err(|rule| {
        let why = match rule {
            Rule::Shape => format!("give the path of a file in the project, at most {MAX_PATH} characters"),
            Rule::Relative => "give a path relative to the project folder, without `..`".to_string(),
            Rule::Apps => ".intcad holds only what the app generates; name a file of the project".to_string(),
            Rule::Absent => "there is no such file in the project".to_string(),
            Rule::Unreadable => "the file cannot be read".to_string(),
            Rule::Outside => "the file lies outside the project folder".to_string(),
        };
        TicketError::Invalid(format!("{what} `{shown}`: {why}"))
    })?;
    Ok(path.split(['/', '\\']).collect::<Vec<&str>>().join("/"))
}

/// [`project_file`]'s rules as one check, shared with [`in_project`] and [`served_file`]: the
/// file's full path in the project folder, or why it may not be kept. `allow_apps`: accept the
/// app's own folder (its rounds' copies and pictures), as the page does when it serves one.
fn project_rule(root: &Path, path: &str, allow_apps: bool) -> Result<PathBuf, Rule> {
    let path = path.trim();
    if path.is_empty() || path.chars().count() > MAX_PATH {
        return Err(Rule::Shape);
    }
    let names: Vec<&str> = path.split(['/', '\\']).collect();
    if names.iter().any(|name| name.is_empty() || *name == "." || *name == "..") || names.first().is_some_and(|name| name.ends_with(':')) {
        return Err(Rule::Relative);
    }
    if !allow_apps && names.first().is_some_and(|name| apps_folder(name)) {
        return Err(Rule::Apps);
    }
    let full = names.iter().fold(root.to_path_buf(), |path, name| path.join(name));
    if check_store_path(root, &full, false).is_err() {
        return Err(Rule::Outside);
    }
    if !full.is_file() {
        return Err(Rule::Absent);
    }
    let (Ok(real), Ok(base)) = (fs::canonicalize(&full), fs::canonicalize(root)) else {
        return Err(Rule::Unreadable);
    };
    let (Ok(real), Ok(base)) = (
        crate::path::plain_path(&real).map_err(|_| Rule::Unreadable),
        crate::path::plain_path(&base).map_err(|_| Rule::Unreadable),
    ) else {
        return Err(Rule::Unreadable);
    };
    if !real.starts_with(&base) || (!allow_apps && real.starts_with(base.join(super::FOLDER))) {
        return Err(Rule::Outside);
    }
    Ok(full)
}

fn attachments(root: &Path, paths: &[String]) -> Result<Vec<String>, TicketError> {
    if paths.len() > MAX_ATTACHMENTS {
        return Err(TicketError::Invalid(format!("a ticket carries at most {MAX_ATTACHMENTS} attachments")));
    }
    let mut out: Vec<String> = Vec::new();
    for path in paths {
        let path = project_file(root, path, "attachment")?;
        if !out.contains(&path) {
            out.push(path);
        }
    }
    Ok(out)
}

/// A file name for the project's `attachments/`: no separators or control characters, not hidden,
/// at most about 120 characters with its extension kept.
fn file_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let clean = clean.trim().trim_start_matches('.').trim_end_matches(['.', ' ']);
    let (stem, extension) = match clean.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{}", extension.chars().take(16).collect::<String>())),
        _ => (clean, String::new()),
    };
    let stem: String = stem.chars().take(100).collect();
    format!("{}{extension}", if stem.trim().is_empty() { "attachment" } else { stem.trim() })
}

/// Write bytes to a new project file, adding a numeric suffix if the name is already taken.
fn store_in_locked(root: &Path, folder: &str, name: &str, bytes: &[u8]) -> Result<String, TicketError> {
    let name = file_name(name);
    let base = fs::canonicalize(root).map_err(|error| io(root, &error))?;
    let base = crate::path::plain_path(&base)
        .map_err(|error| TicketError::Refused(error.to_string()))?;
    let mut dir = base.clone();
    // Check each parent before creating the next directory. A symlink or junction
    // may resolve outside the project even when the final file does not exist yet.
    for part in folder.split('/') {
        let child = dir.join(part);
        check_store_path(root, &child, false)?;
        match fs::symlink_metadata(&child) {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&child).map_err(|error| io(&child, &error))?;
            }
            Err(error) => return Err(io(&child, &error)),
        }
        dir = fs::canonicalize(&child).map_err(|error| io(&child, &error))?;
        dir = crate::path::plain_path(&dir)
            .map_err(|error| TicketError::Refused(error.to_string()))?;
        if !dir.starts_with(&base) || (folder == ATTACHMENTS && dir.starts_with(base.join(super::FOLDER))) {
            return Err(TicketError::Refused(format!("{folder}/ resolves outside the project's allowed attachment folders")));
        }
        if !dir.is_dir() {
            return Err(TicketError::Refused(format!("{folder}/ is not a directory")));
        }
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem.to_string(), format!(".{extension}")),
        _ => (name.clone(), String::new()),
    };
    for n in 1..=1000 {
        let candidate = if n == 1 { name.clone() } else { format!("{stem}-{n}{extension}") };
        let path = dir.join(&candidate);
        check_store_path(root, &path, false)?;
        if fs::symlink_metadata(&path).is_ok() {
            continue;
        }
        solidcraft_io::safe_write::write_atomic(&path, bytes, false).map_err(|error| io(&path, &error))?;
        return Ok(format!("{folder}/{candidate}"));
    }
    Err(TicketError::Refused(format!("{folder}/ has too many files called {name}")))
}

/// Where a goal's rounds keep the copies of the design and the pictures the app makes at a round's
/// close: `.intcad/rounds/`, the app's own (the Files panel does not show `.intcad/`). Copies an
/// earlier build made under `attachments/` keep their paths and still read.
pub fn rounds_folder() -> String {
    format!("{}/{ROUNDS}", super::FOLDER)
}

/// The folder inside `.intcad/` for the rounds' copies and pictures.
pub const ROUNDS: &str = "rounds";

/// Bring a file in for a ticket: a file already in the project (outside `.intcad/`) stays where it
/// is; any other is copied under the project's `attachments/` with a name of its own, never into
/// `.intcad/`. The path a ticket keeps for it, to pass to [`create`] or [`edit`].
pub fn take_in(root: &Path, source: &Path) -> Result<String, TicketError> {
    take_in_with(root, source, |name, bytes| {
        let _writer = begin_legacy_write(root)?;
        store_in_locked(root, ATTACHMENTS, name, bytes)
    })
}

fn take_in_with(
    root: &Path,
    source: &Path,
    copy: impl FnOnce(&str, &[u8]) -> Result<String, TicketError>,
) -> Result<String, TicketError> {
    let meta = fs::metadata(source).map_err(|error| io(source, &error))?;
    if !meta.is_file() {
        return Err(TicketError::Invalid(format!("{}: only a file can be attached", source.display())));
    }
    let base = fs::canonicalize(root).map_err(|error| io(root, &error))?;
    let base = crate::path::plain_path(&base)
        .map_err(|error| TicketError::Refused(error.to_string()))?;
    let real = fs::canonicalize(source).map_err(|error| io(source, &error))?;
    let real = crate::path::plain_path(&real)
        .map_err(|error| TicketError::Refused(error.to_string()))?;
    if let Ok(inside) = real.strip_prefix(&base) {
        let names: Vec<String> = inside.components().map(|name| name.as_os_str().to_string_lossy().into_owned()).collect();
        if !names.first().is_some_and(|name| apps_folder(name)) {
            return project_file(root, &names.join("/"), "attachment");
        }
    }
    if meta.len() > MAX_ATTACHMENT_BYTES {
        return Err(TicketError::Refused(format!("{}: a file brought in is at most {} MB", source.display(), MAX_ATTACHMENT_BYTES / (1024 * 1024))));
    }
    let bytes = fs::read(&real).map_err(|error| io(&real, &error))?;
    let name = real.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    copy(&name, &bytes)
}

/// The tickets `id` waits for, checked: each exists, is not deleted, is not `id`, is named once,
/// and none of them waits for `id` already, directly or through others. A parent counts as
/// waiting for each of its sub-tickets (it is done only after them), so a sub-ticket cannot wait
/// for its parent. `parent`: the parent `id` has, or is about to have.
fn waits(id: &str, parent: Option<&str>, wanted: &[String], all: &[Ticket]) -> Result<Vec<String>, TicketError> {
    if wanted.len() > MAX_WAITS {
        return Err(TicketError::Invalid(format!("a ticket waits for at most {MAX_WAITS} tickets")));
    }
    let mut out: Vec<String> = Vec::new();
    for other in wanted {
        let other = other.trim();
        number(other)
            .ok_or_else(|| TicketError::Invalid(format!("`{}` is not a ticket id; ids look like T-1", other.chars().take(40).collect::<String>())))?;
        if other == id {
            return Err(TicketError::Invalid(format!("{id} cannot wait for itself")));
        }
        let ticket = all.iter().find(|ticket| ticket.id == other).ok_or_else(|| TicketError::NoSuchTicket(other.to_string()))?;
        if ticket.deleted {
            return Err(TicketError::Refused(format!("{other} is deleted: restore it first, or wait for another ticket")));
        }
        if !out.iter().any(|known| known == other) {
            out.push(other.to_string());
        }
    }
    let edges = |at: &str| -> Vec<String> {
        let mut next: Vec<String> = all.iter().find(|ticket| ticket.id == at).map(|ticket| ticket.waits.clone()).unwrap_or_default();
        next.extend(all.iter().filter(|ticket| ticket.id != id && ticket.parent.as_deref() == Some(at)).map(|ticket| ticket.id.clone()));
        if parent == Some(at) {
            next.push(id.to_string());
        }
        next
    };
    for start in &out {
        let mut stack = vec![start.clone()];
        let mut seen: Vec<String> = Vec::new();
        while let Some(at) = stack.pop() {
            if at == id {
                return Err(TicketError::Refused(format!("{id} cannot wait for {start}: {start} already waits for {id}, or is its parent")));
            }
            if seen.contains(&at) || seen.len() > MAX_TICKETS {
                continue;
            }
            stack.extend(edges(&at));
            seen.push(at);
        }
    }
    Ok(out)
}

/// The tickets `ticket` waits for that are not done yet (deleted and void ones included: they will
/// not be). A ticket waiting for a person's confirmation counts as done here: under "wait for a
/// person" the Assistant goes on with the next ticket instead of stopping at it.
pub fn open_waits(ticket: &Ticket, all: &[Ticket]) -> Vec<String> {
    let satisfied = |t: &Ticket| matches!(t.state, State::Done | State::Waiting);
    ticket.waits.iter().filter(|other| !all.iter().find(|t| &t.id == *other).is_some_and(satisfied)).cloned().collect()
}

/// One more than the highest number of `prefix` (`T-` or `G-`) the project has ever given, in its
/// files or its record.
fn next_number(root: &Path, filed: Option<u32>, prefix: &str) -> Result<u32, TicketError> {
    check_event_destination(root)?;
    let path = folder(root).join(EVENTS);
    let recorded = match fs::read_to_string(&path) {
        Ok(text) => {
            text.lines().filter_map(|line| serde_json::from_str::<Event>(line).ok()).filter_map(|event| numbered(&event.ticket, prefix)).max()
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(io(&path, &error)),
    };
    Ok(filed.max(recorded).unwrap_or(0).saturating_add(1))
}

/// What a person sees when making a ticket with nobody signed in.
pub const SIGN_IN: &str = "sign in to make tickets: every ticket keeps who made it (tickets can be read without signing in)";

/// Person-authored changes need an account. App-owned bookkeeping and the explicit
/// CLI Assistant paths retain their own authority and rules.
fn signed_in_person(by: &Who) -> Result<(), TicketError> {
    if by.kind == Actor::Person && by.account.trim().is_empty() {
        return Err(TicketError::Refused("sign in to make changes to tickets and goals".into()));
    }
    Ok(())
}

/// Refused unless `by` is a signed-in person or a signed-in person's Assistant.
fn may_make(by: &Who) -> Result<(), TicketError> {
    if by.kind == Actor::App {
        return Err(TicketError::Refused("tickets and goals are made by a person or the Assistant".into()));
    }
    if by.account.trim().is_empty() {
        return Err(TicketError::Refused(SIGN_IN.into()));
    }
    Ok(())
}

/// The refusal when the free plan is full.
fn full() -> TicketError {
    TicketError::Refused(format!(
        "you have {FREE_TICKETS} tickets, the most the free plan keeps across your projects (void and deleted ones are not counted): \
         delete some, or move to Pro for no limit"
    ))
}

/// Refused when `adding` more tickets of `account` in `root` would pass the free plan's limit.
fn room(root: &Path, account: &str, limit: &Limit, adding: usize) -> Result<(), TicketError> {
    if limit.plan == Plan::Pro || account.is_empty() {
        return Ok(());
    }
    let mut roots = limit.projects.clone();
    roots.push(root.to_path_buf());
    let used = if vfs::current_scope().is_some() {
        count_for_scoped_quota(account, &roots)
            .map_err(|_| TicketError::Refused("the host could not verify the ticket quota".into()))?
    } else {
        count_own(account, &roots)
    };
    if used.saturating_add(adding) > FREE_TICKETS {
        return Err(full());
    }
    Ok(())
}

/// Only the host supplies `roots`. No attachment reads or record content leave
/// this accounting path. The caller's file scope is restored before returning.
fn count_for_scoped_quota(account: &str, roots: &[PathBuf]) -> Result<usize, TicketError> {
    let mut seen = Vec::new();
    let mut count = 0usize;
    for root in roots {
        let base = if root.as_os_str().is_empty() { Path::new(".") } else { root };
        let base = base.canonicalize().map_err(|error| io(base, &error))?;
        let base = crate::path::plain_path(&base)
            .map_err(|error| TicketError::Refused(error.to_string()))?;
        if seen.contains(&base) {
            continue;
        }
        let scope = PathScope::new([base.clone()]);
        let records = vfs::scoped(Some(scope), || read_folder(&base, false))?;
        count = count.saturating_add(records.tickets.iter().filter(|ticket| {
            !ticket.deleted && ticket.state != State::Void && ticket.creator.as_ref().is_some_and(|creator| creator.account == account)
        }).count());
        seen.push(base);
    }
    Ok(count)
}

/// The parent a ticket `id` may have (`id` empty: a ticket being made): it exists, is not deleted,
/// is not a sub-ticket, is not `id`, and `id` has no sub-tickets of its own. Empty: none.
fn parent_of(id: &str, wanted: Option<&str>, all: &[Ticket]) -> Result<Option<String>, TicketError> {
    let Some(parent) = wanted.map(str::trim).filter(|parent| !parent.is_empty()) else { return Ok(None) };
    if parent == id {
        return Err(TicketError::Invalid(format!("{id} cannot be its own parent")));
    }
    let ticket = all.iter().find(|ticket| ticket.id == parent).ok_or_else(|| TicketError::NoSuchTicket(parent.to_string()))?;
    if ticket.deleted {
        return Err(TicketError::Refused(format!("{parent} is deleted: restore it before adding sub-tickets")));
    }
    if ticket.parent.is_some() {
        return Err(TicketError::Refused(format!("{parent} is a sub-ticket; sub-tickets go one level deep")));
    }
    if !id.is_empty() && all.iter().any(|t| t.parent.as_deref() == Some(id) && !t.deleted) {
        return Err(TicketError::Refused(format!("{id} has sub-tickets of its own; sub-tickets go one level deep")));
    }
    Ok(Some(parent.to_string()))
}

/// The goal a ticket may be put under, and that goal's round now: it exists and is open or
/// blocked. Empty: none.
fn goal_of(wanted: Option<&str>, goals: &[Goal]) -> Result<(Option<String>, Option<u32>), TicketError> {
    let Some(id) = wanted.map(str::trim).filter(|id| !id.is_empty()) else { return Ok((None, None)) };
    goal_number(id)
        .ok_or_else(|| TicketError::Invalid(format!("`{}` is not a goal id; ids look like G-1", id.chars().take(40).collect::<String>())))?;
    let goal = goals.iter().find(|goal| goal.id == id).ok_or_else(|| TicketError::NoSuchGoal(id.to_string()))?;
    match goal.state {
        GoalState::Void => Err(TicketError::Refused(format!("{id} is void: restore it before adding tickets"))),
        GoalState::Closed => Err(TicketError::Refused(format!("{id} is closed: start a new round of it before adding tickets"))),
        GoalState::Open | GoalState::Blocked => Ok((Some(id.to_string()), goal.rounds.last().map(|round| round.number))),
    }
}

/// Write a new draft, by a person or the Assistant: nobody works it before it is accepted.
pub fn draft(root: &Path, draft: Draft, by: &Who, limit: &Limit) -> Result<Ticket, TicketError> {
    new_ticket(root, draft, by, limit, State::Draft, "drafted")
}

/// Write a new ticket, by a person or the Assistant: it starts confirmed, ready to be worked.
pub fn create(root: &Path, draft: Draft, by: &Who, limit: &Limit) -> Result<Ticket, TicketError> {
    new_ticket(root, draft, by, limit, State::Confirmed, "created")
}

fn new_ticket(root: &Path, draft: Draft, by: &Who, limit: &Limit, state: State, action: &'static str) -> Result<Ticket, TicketError> {
    may_make(by)?;
    let title = title(&draft.title)?;
    let text = clean(&draft.text, MAX_TEXT, "text")?;
    let requirements = lines(&draft.requirements)?;
    let parts = parts(&draft.parts)?;
    let attachments = attachments(root, &draft.attachments)?;
    let design = draft.design.as_deref().map(|design| project_file(root, design, "design")).transpose()?;
    let existing = read_all(root)?;
    if existing.tickets.len() + existing.goals.len() >= MAX_TICKETS {
        return Err(TicketError::Refused(format!("a project holds at most {MAX_TICKETS} tickets and goals")));
    }
    room(root, &by.account, limit, 1)?;
    let parent = parent_of("", draft.parent.as_deref(), &existing.tickets)?;
    let (goal, round) = goal_of(draft.goal.as_deref(), &existing.goals)?;
    let id = format!("T-{}", next_number(root, existing.tickets.iter().filter_map(|t| number(&t.id)).max(), "T-")?);
    let waits = waits(&id, parent.as_deref(), &draft.waits, &existing.tickets)?;
    let at = now();
    let ticket = Ticket {
        schema_version: SCHEMA_VERSION,
        uid: new_uid(root)?,
        id,
        parent,
        goal,
        round,
        title,
        text,
        requirements,
        design,
        parts,
        attachments,
        missing: Vec::new(),
        waits,
        worker: None,
        worked_by: None,
        creator: Some(by.clone()),
        assignee: by.person(),
        deleted: false,
        deleted_with: None,
        wants_view: draft.view,
        state,
        blocked: None,
        void: None,
        voided_from: None,
        revision: 1,
        created: at.clone(),
        updated: at,
    };
    commit(root, &ticket, None, Line::new(by, action))?;
    Ok(ticket)
}

/// Load, check the move, change, write and record, in one step. `seen`: the revision a person saw
/// when they pressed; a ticket that has changed since is refused, so nobody acts on what they did
/// not read. A deleted ticket takes no step but its restoring.
fn step(
    root: &Path,
    id: &str,
    line: Line,
    seen: Option<u64>,
    change: impl FnOnce(&mut Ticket, &mut Line) -> Result<(), TicketError>,
) -> Result<Ticket, TicketError> {
    signed_in_person(&line.by)?;
    let _writer = begin_legacy_write(root)?;
    step_locked(root, load(root, id)?, line, seen, change)
}

fn step_locked(
    root: &Path,
    mut ticket: Ticket,
    mut line: Line,
    seen: Option<u64>,
    change: impl FnOnce(&mut Ticket, &mut Line) -> Result<(), TicketError>,
) -> Result<Ticket, TicketError> {
    if let Some(seen) = seen {
        unchanged(&ticket, seen)?;
    }
    if ticket.deleted && line.action != "restored" {
        return Err(TicketError::Refused(format!("{} is deleted: restore it first", ticket.id)));
    }
    let from = ticket.state;
    change(&mut ticket, &mut line)?;
    ticket.missing = missing(root, &ticket.attachments);
    ticket.revision = ticket.revision.saturating_add(1);
    ticket.updated = now();
    commit_locked(root, &ticket, Some(from), line)?;
    Ok(ticket)
}

/// Refused when the ticket is not at the revision a person saw.
fn unchanged(ticket: &Ticket, seen: u64) -> Result<(), TicketError> {
    if ticket.revision == seen {
        return Ok(());
    }
    Err(TicketError::Stale { id: ticket.id.clone(), seen, now: ticket.revision })
}

fn refused(ticket: &Ticket, what: &str) -> TicketError {
    TicketError::Refused(format!("{} is {}: {what}", ticket.id, ticket.state.as_str().replace('_', " ")))
}

/// Refused for the app: only a person or the Assistant changes a ticket.
fn not_app(by: &Who) -> Result<(), TicketError> {
    if by.kind == Actor::App {
        return Err(TicketError::Refused("a ticket is changed by a person or the Assistant".into()));
    }
    signed_in_person(by)
}

/// Who may move a ticket from one state to another. This is the one place the rule lives: every
/// step that changes a state asks it ([`move_to`]).
///
/// - A person and the agent: any move, back as well as forward, a draft's acceptance and a void
///   ticket's restoring included. Done keeps its gate for both ([`why_not_done`]); open waits and
///   the assignee keep a ticket from the Assistant ([`agent_set_state`]).
/// - The app: no move.
///
/// Deleting and restoring a deleted ticket are not moves: only a person does those.
pub fn may_move(actor: Actor, _from: State, _to: State) -> bool {
    match actor {
        Actor::Person | Actor::Agent => true,
        Actor::App => false,
    }
}

/// Move `ticket` to `to` as `actor`, or say why not. With the move: nobody works a draft, a
/// confirmed or a void ticket, a block's reason goes when the block ends, and a void ticket's
/// reason when it is restored.
fn move_to(ticket: &mut Ticket, actor: Actor, to: State) -> Result<(), TicketError> {
    let from = ticket.state;
    if from == to {
        return Ok(());
    }
    if !may_move(actor, from, to) {
        return Err(TicketError::Refused(format!(
            "{} is {}: the app cannot move it to {}",
            ticket.id,
            from.as_str().replace('_', " "),
            to.as_str().replace('_', " ")
        )));
    }
    ticket.state = to;
    if from == State::Blocked {
        ticket.blocked = None;
    }
    if from == State::Void {
        ticket.void = None;
        ticket.voided_from = None;
    }
    if matches!(to, State::Draft | State::Confirmed | State::Void) {
        ticket.worker = None;
        ticket.worked_by = None;
    }
    Ok(())
}

/// Why a ticket cannot be finished now.
#[derive(Clone, Debug, PartialEq)]
pub enum NotDone {
    /// Its sub-tickets that are not deleted, not void and not done.
    Subs(Vec<String>),
}

impl NotDone {
    /// The reason in the store's own words, naming the ticket.
    pub fn say(&self, id: &str) -> String {
        match self {
            NotDone::Subs(open) => format!("{id} has sub-tickets not done yet ({})", open.join(", ")),
        }
    }
}

/// Why `ticket` cannot be finished now, by a person or the agent, or none: every sub-ticket of it
/// that is neither deleted nor void is done. Nothing else keeps a ticket from done.
pub fn why_not_done(ticket: &Ticket, all: &[Ticket]) -> Option<NotDone> {
    let open: Vec<String> = all
        .iter()
        .filter(|t| t.parent.as_deref() == Some(ticket.id.as_str()) && !t.deleted && !matches!(t.state, State::Done | State::Void))
        .map(|t| t.id.clone())
        .collect();
    (!open.is_empty()).then_some(NotDone::Subs(open))
}

/// A person accepts a draft they saw at revision `seen`; `with_subs`: its sub-tickets that are
/// still drafts with it, each with its own record line. Only the tickets view's 接受 calls this
/// (the agent accepts a draft by [`agent_set_state`]).
pub fn confirm(root: &Path, id: &str, seen: u64, with_subs: bool, by: &Who) -> Result<Ticket, TicketError> {
    let ticket = step(root, id, Line::new(by, "confirmed"), Some(seen), |ticket, _| {
        if ticket.state != State::Draft {
            return Err(refused(ticket, "only a draft is accepted"));
        }
        move_to(ticket, by.kind, State::Confirmed)
    })?;
    if with_subs {
        let subs = list(root)?.into_iter().filter(|sub| sub.parent.as_deref() == Some(id) && sub.state == State::Draft && !sub.deleted);
        for sub in subs {
            let line = Line::new(by, "confirmed").note(Some(format!("with {id}")));
            step(root, &sub.id, line, None, |sub, _| move_to(sub, by.kind, State::Confirmed))?;
        }
    }
    Ok(ticket)
}

/// Only a person deletes a ticket.
fn person_only(by: &Who, what: &str) -> Result<(), TicketError> {
    if by.kind != Actor::Person {
        return Err(TicketError::Refused(format!("only a person {what}; the Assistant voids a ticket instead, with the reason")));
    }
    signed_in_person(by)
}

/// The sub-tickets of `id` that are not deleted: they go to 已删除 with it.
fn live_subs(root: &Path, id: &str) -> Result<Vec<String>, TicketError> {
    Ok(list(root)?.into_iter().filter(|other| other.parent.as_deref() == Some(id) && !other.deleted).map(|other| other.id).collect())
}

/// Delete `id`'s live sub-tickets with it, each with its own line, marked as gone with it.
fn delete_subs(root: &Path, id: &str, subs: &[String], by: &Who) -> Result<(), TicketError> {
    for sub in subs {
        let line = Line::new(by, "deleted").note(Some(format!("with {id}")));
        step(root, sub, line, None, |sub, _| {
            sub.deleted = true;
            sub.deleted_with = Some(id.to_string());
            Ok(())
        })?;
    }
    Ok(())
}

/// A person declines a draft (不要) they saw at revision `seen`: it is deleted, its record kept,
/// and a person can restore it as a draft; its sub-tickets go with it (the page asks first).
pub fn decline(root: &Path, id: &str, seen: u64, by: &Who) -> Result<Ticket, TicketError> {
    person_only(by, "declines a draft")?;
    let subs = live_subs(root, id)?;
    let ticket = step(root, id, Line::new(by, "declined"), Some(seen), |ticket, _| {
        if ticket.state != State::Draft {
            return Err(refused(ticket, "only a draft is declined; delete it instead"));
        }
        ticket.deleted = true;
        Ok(())
    })?;
    delete_subs(root, id, &subs, by)?;
    Ok(ticket)
}

/// A person deletes a ticket in any state, seen at revision `seen`: it is marked deleted, its file
/// and record kept, and a person can restore it; its sub-tickets go with it (the page asks first).
pub fn delete(root: &Path, id: &str, seen: u64, by: &Who) -> Result<Ticket, TicketError> {
    person_only(by, "deletes a ticket")?;
    let subs = live_subs(root, id)?;
    let ticket = step(root, id, Line::new(by, "deleted"), Some(seen), |ticket, _| {
        ticket.deleted = true;
        Ok(())
    })?;
    delete_subs(root, id, &subs, by)?;
    Ok(ticket)
}

/// A person deletes a ticket for good (永久删除), seen at revision `seen`, live or deleted: its
/// file and its sub-tickets' files are removed, nothing restores them, and the tickets that waited
/// for one of them wait for it no more. The record keeps a `purged` line for each; the numbers are
/// never given again. Returns the numbers removed, the ticket's first.
pub fn purge(root: &Path, id: &str, seen: u64, by: &Who) -> Result<Vec<String>, TicketError> {
    person_only(by, "deletes a ticket for good")?;
    let all = list(root)?;
    let ticket = all.iter().find(|t| t.id == id).ok_or_else(|| TicketError::NoSuchTicket(id.to_string()))?;
    unchanged(ticket, seen)?;
    let gone: Vec<&Ticket> = std::iter::once(ticket).chain(all.iter().filter(|t| t.parent.as_deref() == Some(id))).collect();
    let ids: Vec<String> = gone.iter().map(|t| t.id.clone()).collect();
    for waiting in all.iter().filter(|t| !ids.contains(&t.id) && !t.deleted && t.waits.iter().any(|w| ids.contains(w))) {
        let note = format!(
            "waits no more for {}, deleted for good",
            waiting.waits.iter().filter(|w| ids.contains(w)).cloned().collect::<Vec<_>>().join(", ")
        );
        step(root, &waiting.id, Line::new(by, "edited").note(Some(note)), None, |t, _| {
            t.waits.retain(|w| !ids.contains(w));
            Ok(())
        })?;
    }
    let _writer = begin_legacy_write(root)?;
    for gone in &gone {
        let path = folder(root).join(format!("{}.json", gone.uid));
        if !uid_ok(&gone.uid) {
            return Err(TicketError::Invalid(format!("`{}` is not a ticket file's id", gone.uid.chars().take(40).collect::<String>())));
        }
        fs::remove_file(&path).map_err(|error| io(&path, &error))?;
        let with = (gone.id != id).then(|| format!("with {id}"));
        append(root, &Line::new(by, "purged").note(with).event(&now(), &gone.id, &gone.uid, gone.revision))?;
    }
    GENERATION.fetch_add(1, Ordering::Relaxed);
    Ok(ids)
}

/// Restore a ticket: a void one, by a person or the Assistant, to the state it had; a deleted or
/// declined one, by a person only, in the state it had, with the sub-tickets deleted together with
/// it. On the free plan, a restore that would pass its limit is refused like a new ticket.
pub fn restore(root: &Path, id: &str, by: &Who, limit: &Limit) -> Result<Ticket, TicketError> {
    not_app(by)?;
    let all = list(root)?;
    let current = all.iter().find(|t| t.id == id).cloned().ok_or_else(|| TicketError::NoSuchTicket(id.to_string()))?;
    let mine = |t: &Ticket| t.creator.as_ref().is_some_and(|creator| creator.account == by.account);
    let coming = if current.deleted {
        let with = all.iter().filter(|t| t.deleted && t.deleted_with.as_deref() == Some(id) && mine(t) && t.state != State::Void).count();
        with + usize::from(mine(&current) && current.state != State::Void)
    } else {
        usize::from(mine(&current) && current.state == State::Void)
    };
    room(root, &by.account, limit, coming)?;
    if current.deleted {
        person_only(by, "restores a deleted ticket")?;
        let ticket = step(root, id, Line::new(by, "restored"), None, |ticket, _| {
            ticket.deleted = false;
            ticket.deleted_with = None;
            Ok(())
        })?;
        let with: Vec<String> =
            list(root)?.into_iter().filter(|sub| sub.deleted && sub.deleted_with.as_deref() == Some(id)).map(|sub| sub.id).collect();
        for sub in with {
            let line = Line::new(by, "restored").note(Some(format!("with {id}")));
            step(root, &sub, line, None, |sub, _| {
                sub.deleted = false;
                sub.deleted_with = None;
                Ok(())
            })?;
        }
        return Ok(ticket);
    }
    step(root, id, Line::new(by, "restored"), None, |ticket, _| {
        if ticket.state != State::Void {
            return Err(TicketError::Refused(format!("{} is neither void nor deleted", ticket.id)));
        }
        let back = ticket.voided_from.unwrap_or(State::Confirmed);
        move_to(ticket, by.kind, back)
    })
}

/// Set a ticket aside as no longer needed, by a person or the Assistant, with the reason
/// (required); it can be restored. Its worker lets it go; restoring brings back the state it had
/// (a ticket somebody worked comes back confirmed).
pub fn void(root: &Path, id: &str, reason: Option<&str>, by: &Who) -> Result<Ticket, TicketError> {
    void_seen(root, id, None, reason, by)
}

fn void_seen(root: &Path, id: &str, seen: Option<u64>, reason: Option<&str>, by: &Who) -> Result<Ticket, TicketError> {
    not_app(by)?;
    let reason = said(reason, "void", SAY_VOID)?;
    step(root, id, Line::new(by, "voided").note(Some(reason.clone())), seen, |ticket, _| {
        if ticket.state == State::Void {
            return Err(refused(ticket, "it is void already"));
        }
        let back = if ticket.state == State::InProgress { State::Confirmed } else { ticket.state };
        move_to(ticket, by.kind, State::Void)?;
        ticket.blocked = None;
        ticket.void = Some(reason);
        ticket.voided_from = Some(back);
        Ok(())
    })
}

/// A person hands a confirmed or blocked ticket, seen at revision `seen`, to their Assistant
/// (交给助手). Refused while it waits for tickets not done yet. Only the tickets view calls this;
/// the host then sends the Assistant its message.
pub fn start(root: &Path, id: &str, seen: u64, by: &Who) -> Result<Ticket, TicketError> {
    let all = list(root)?;
    step(root, id, Line::new(by, "started"), Some(seen), |ticket, _| {
        if !matches!(ticket.state, State::Confirmed | State::Blocked) {
            return Err(refused(ticket, "only a confirmed or blocked ticket is handed to the Assistant"));
        }
        let open = open_waits(ticket, &all);
        if !open.is_empty() {
            return Err(TicketError::Waits { id: ticket.id.clone(), open });
        }
        move_to(ticket, by.kind, State::InProgress)?;
        ticket.worker = Some(Worker::Assistant);
        ticket.worked_by = Some(Who { kind: Actor::Agent, ..by.clone() });
        Ok(())
    })
}

/// A person takes a confirmed or blocked ticket, seen at revision `seen`, to work it themself
/// (我自己做). Tickets it waits for do not stop a person (the page reminds them).
pub fn work_myself(root: &Path, id: &str, seen: u64, by: &Who) -> Result<Ticket, TicketError> {
    step(root, id, Line::new(by, "taken"), Some(seen), |ticket, _| {
        if !matches!(ticket.state, State::Confirmed | State::Blocked) {
            return Err(refused(ticket, "only a confirmed or blocked ticket is taken up"));
        }
        move_to(ticket, by.kind, State::InProgress)?;
        ticket.worker = Some(Worker::Person);
        ticket.worked_by = Some(by.clone());
        Ok(())
    })
}

/// A person sets a ticket they saw at revision `seen` to any state (the state menu): Done only
/// past its gate ([`why_not_done`]), void only with a reason. Setting the state it already has
/// changes nothing. Tickets it waits for do not stop a person.
/// `reason`: why, when a person moves it back (optional), kept on the move's line.
pub fn set_state(root: &Path, id: &str, seen: u64, to: State, reason: Option<String>, by: &Who, limit: &Limit) -> Result<Ticket, TicketError> {
    let reason = reason.map(|reason| clean(&reason, MAX_REASON, "reason")).transpose()?.filter(|reason| !reason.is_empty());
    move_state(root, id, Some(seen), to, by, reason, limit)
}

/// The agent sets a ticket to any state (`ticket.update`, action `state`), under the conditions a
/// person meets: Done only past its gate. Moving a ticket in progress makes it this Assistant's,
/// and is refused while it waits for tickets not done yet, while it is assigned to another person,
/// or while this Assistant works another ticket (one at a time). Accepting a draft is a move from
/// draft to confirmed; a move out of void restores the ticket. A move to waiting, blocked, done or
/// void needs `text`: what it did and why it moves the ticket, kept on the move's line. Done on
/// the ticket this Assistant works is its finishing ([`finished`]): the project's setting decides
/// whether it is done at once or waits for a person, so there is one way to close a ticket.
pub fn agent_set_state(root: &Path, id: &str, to: State, text: Option<&str>, by: &Who, limit: &Limit) -> Result<Ticket, TicketError> {
    let text = match to {
        State::Waiting | State::Blocked | State::Done | State::Void => Some(said(text, "moved", SAY_MOVED)?),
        _ => note(text.map(str::to_string))?,
    };
    if to == State::Done && by.kind == Actor::Agent {
        let current = load(root, id)?;
        if current.state == State::InProgress && !current.deleted && works(&current, by) {
            return finished(root, id, text.as_deref(), &[], false, by);
        }
    }
    move_state(root, id, None, to, by, text, limit)
}

/// The ticket the Assistant of `by` takes next: confirmed, not deleted, waiting for no ticket that
/// is not done, assigned to its person or to nobody, and with no sub-ticket still to do; one of
/// `goal` first, then by number.
pub fn next_ready<'a>(all: &'a [Ticket], by: &Who, goal: Option<&str>) -> Option<&'a Ticket> {
    let open_subs = |id: &str| all.iter().any(|t| t.parent.as_deref() == Some(id) && !t.deleted && !matches!(t.state, State::Done | State::Void));
    all.iter()
        .filter(|t| !t.deleted && t.state == State::Confirmed && open_waits(t, all).is_empty() && !open_subs(&t.id))
        .filter(|t| t.assignee.as_ref().is_none_or(|assignee| assignee.account == by.account))
        .min_by_key(|t| (goal.is_some() && t.goal.as_deref() != goal, number(&t.id).unwrap_or(u32::MAX)))
}

fn move_state(root: &Path, id: &str, seen: Option<u64>, to: State, by: &Who, reason: Option<String>, limit: &Limit) -> Result<Ticket, TicketError> {
    not_app(by)?;
    if to == State::Void {
        return void_seen(root, id, seen, reason.as_deref(), by);
    }
    let current = load(root, id)?;
    if let Some(seen) = seen {
        unchanged(&current, seen)?;
    }
    if current.state == to && !current.deleted {
        return Ok(current);
    }
    if current.state == State::Void && current.creator.as_ref().is_some_and(|creator| creator.account == by.account) {
        room(root, &by.account, limit, 1)?;
    }
    let all = list(root)?;
    if by.kind == Actor::Agent && to == State::InProgress {
        if let Some(assignee) = current.assignee.as_ref().filter(|assignee| assignee.account != by.account) {
            return Err(TicketError::Refused(format!(
                "{id} is assigned to {}: the Assistant takes only its own person's tickets and unassigned ones",
                assignee.shown().unwrap_or("another person")
            )));
        }
        let open = open_waits(&current, &all);
        if !open.is_empty() {
            return Err(TicketError::Waits { id: id.to_string(), open });
        }
        if let Some(other) = all.iter().find(|t| t.id != id && !t.deleted && t.state == State::InProgress && works(t, by)) {
            return Err(TicketError::Refused(format!("the Assistant works {} now: one ticket at a time", other.id)));
        }
    }
    let blocked = (to == State::Blocked).then(|| reason.clone()).flatten();
    step(root, id, Line::new(by, "moved").note(reason), seen, |ticket, line| {
        if to == State::Done {
            if let Some(why) = why_not_done(ticket, &all) {
                let message = why.say(&ticket.id);
                return Err(TicketError::NotDone { why, message });
            }
            line.action = "done";
        } else if ticket.state == State::Draft && to == State::Confirmed {
            line.action = "confirmed";
        } else if ticket.state == State::Void {
            line.action = "restored";
        }
        move_to(ticket, by.kind, to)?;
        if by.kind == Actor::Agent && blocked.is_some() {
            ticket.blocked = blocked;
        }
        if to == State::InProgress {
            match by.kind {
                Actor::Agent => {
                    ticket.worker = Some(Worker::Assistant);
                    ticket.worked_by = Some(by.clone());
                }
                _ if ticket.worker.is_none() => {
                    ticket.worker = Some(Worker::Person);
                    ticket.worked_by = Some(by.clone());
                }
                _ => {}
            }
        }
        Ok(())
    })
}

/// Whether `ticket` is worked by the Assistant `by` (the Assistant of `by`'s account). A ticket an
/// earlier build handed to the Assistant names no account, and holds no Assistant back.
fn works(ticket: &Ticket, by: &Who) -> bool {
    ticket.worker == Some(Worker::Assistant) && ticket.worked_by.as_ref().is_some_and(|worker| worker.account == by.account)
}

/// A person marks a ticket done (完成): [`set_state`] to Done.
pub fn done(root: &Path, id: &str, seen: u64, by: &Who, limit: &Limit) -> Result<Ticket, TicketError> {
    set_state(root, id, seen, State::Done, None, by, limit)
}

/// What the agent is told to write when it says why it changes a ticket.
pub const SAY_EDITED: &str = "say why you change it; it is kept on its record";

/// Change, in one save, any of a ticket's title, text, requirement lines, parent, goal, waits,
/// parts, and (a person only) attachments, in any state; `seen`: the revision a person saw. The
/// Assistant gives `why` (required); a person may. One record line (`edited`); a draft stays a
/// draft; a save that changes nothing writes nothing.
pub fn edit(root: &Path, id: &str, seen: Option<u64>, edit: Edit, by: &Who, why: Option<&str>) -> Result<Ticket, TicketError> {
    not_app(by)?;
    let why = match by.kind {
        Actor::Agent => Some(said(why, "why", SAY_EDITED)?),
        _ => note(why.map(str::to_string))?,
    };
    if by.kind == Actor::Agent && edit.attachments.is_some() {
        return Err(TicketError::Refused("the Assistant does not change a ticket's attachments".into()));
    }
    let current = load(root, id)?;
    if let Some(seen) = seen {
        unchanged(&current, seen)?;
    }
    if current.deleted {
        return Err(TicketError::Refused(format!("{id} is deleted: restore it first")));
    }
    let folder = read_all(root)?;
    let mut next = current.clone();
    if let Some(words) = &edit.title {
        next.title = title(words)?;
    }
    if let Some(words) = &edit.text {
        next.text = clean(words, MAX_TEXT, "text")?;
    }
    if let Some(requirements) = &edit.requirements {
        next.requirements = lines(requirements)?;
    }
    if let Some(parent) = &edit.parent {
        next.parent = parent_of(id, parent.as_deref(), &folder.tickets)?;
    }
    if let Some(goal) = &edit.goal
        && goal.as_deref().map(str::trim) != current.goal.as_deref()
    {
        (next.goal, next.round) = goal_of(goal.as_deref(), &folder.goals)?;
    }
    if let Some(wanted) = &edit.parts {
        next.parts = parts(wanted)?;
    }
    if let Some(paths) = &edit.attachments {
        next.attachments = attachments(root, paths)?;
    }
    if edit.waits.is_some() || next.parent != current.parent {
        next.waits = waits(id, next.parent.as_deref(), edit.waits.as_ref().unwrap_or(&current.waits), &folder.tickets)?;
    }
    if next == current {
        return Ok(current);
    }
    step(root, id, Line::new(by, "edited").note(why), seen, move |ticket, _| {
        ticket.title = next.title;
        ticket.text = next.text;
        ticket.requirements = next.requirements;
        ticket.parent = next.parent;
        ticket.goal = next.goal;
        ticket.round = next.round;
        ticket.parts = next.parts;
        ticket.attachments = next.attachments;
        ticket.waits = next.waits;
        Ok(())
    })
}

/// The app records on a ticket the Assistant finished the parts its turn changed (`parts`, added to
/// those the ticket names) and the design file they are in (`design`, a file of the project): one
/// record line by the app (`parts`). A record that adds nothing writes nothing.
pub fn record_parts(root: &Path, id: &str, changed: &[Part], design: Option<&str>) -> Result<Ticket, TicketError> {
    let current = load(root, id)?;
    let mut wanted = current.parts.clone();
    wanted.extend(changed.iter().cloned());
    let wanted = parts(&wanted.into_iter().take(MAX_PARTS).collect::<Vec<_>>())?;
    let design = match design {
        Some(design) => Some(project_file(root, design, "design")?),
        None => current.design.clone(),
    };
    if wanted == current.parts && design == current.design {
        return Ok(current);
    }
    let named: Vec<String> = wanted.iter().filter(|part| !current.parts.contains(part)).map(|part| format!("{} {}", part.kind, part.id)).collect();
    let line = Line::new(&Who::app(), "parts").note(Some(named.join(", ")).filter(|text| !text.is_empty()));
    step(root, id, line, None, move |ticket, _| {
        ticket.parts = wanted;
        ticket.design = design;
        Ok(())
    })
}

/// Refused unless `ticket` is in `state` and worked by the Assistant `by`: the agent acts only on
/// the ticket handed to it.
fn agents_ticket(ticket: &Ticket, state: State, what: &str, by: &Who) -> Result<(), TicketError> {
    if ticket.state != state {
        return Err(refused(ticket, what));
    }
    if ticket.worker != Some(Worker::Assistant) {
        return Err(TicketError::Refused(format!("{} is not handed to the Assistant: the agent acts only on the ticket it works", ticket.id)));
    }
    if let Some(worker) = ticket.worked_by.as_ref().filter(|worker| worker.account != by.account) {
        return Err(TicketError::Refused(format!("{} is worked by {}'s Assistant", ticket.id, worker.shown().unwrap_or("another person"))));
    }
    Ok(())
}

/// What the agent is told to write when it says it has finished.
pub const SAY_FINISHED: &str = "say what you did, as text: what you changed, on which parts, and what you did not do";
/// What the agent is told to write when it says it is blocked.
pub const SAY_BLOCKED: &str = "say why, as text: what you changed so far, on which parts, and what stops you";
/// What the agent is told to write when it moves a ticket to waiting, blocked, done or void.
pub const SAY_MOVED: &str = "say why, as text: what you did, on which parts, and why you move the ticket";
/// What is to be written when a ticket or goal is voided.
pub const SAY_VOID: &str = "say why, as text: why it is no longer needed";
/// What is to be written when a goal is blocked.
pub const SAY_GOAL_BLOCKED: &str = "say why, as text: which check failed, or what you need from the person";

/// The text a line needs: required, at most [`MAX_COMMENT`] characters; refused as `what: say`.
fn said(text: Option<&str>, what: &str, say: &str) -> Result<String, TicketError> {
    let text = clean(text.unwrap_or_default(), MAX_COMMENT, "text")?;
    if text.is_empty() {
        return Err(TicketError::Invalid(format!("{what}: {say}")));
    }
    Ok(text)
}

/// The agent says it has finished the ticket it works (做完了), with what it did (`text`,
/// required: what it changed, on which parts, what it did not do), files of the project to show
/// with it, and whether the app adds a picture of the 3D view (`view`). The project's setting
/// decides what follows ([`super::AfterFinished`]): done at once (the default), past Done's gate,
/// or waiting for a person's confirmation.
pub fn finished(root: &Path, id: &str, text: Option<&str>, files: &[String], view: bool, by: &Who) -> Result<Ticket, TicketError> {
    let text = said(text, "finished", SAY_FINISHED)?;
    let files = comment_files(root, files)?;
    let wait = super::ticket_settings(root)
        .map_err(|error| TicketError::Damaged { file: super::TICKETS.into(), message: error.to_string() })?
        .after_finished
        == super::AfterFinished::Wait;
    let all = list(root)?;
    let mut line = Line::new(by, "finished").note(Some(text));
    line.attachments = files;
    line.view = view;
    step(root, id, line, None, |ticket, _| {
        agents_ticket(ticket, State::InProgress, "only the ticket in progress is finished", by)?;
        if wait {
            return move_to(ticket, by.kind, State::Waiting);
        }
        if let Some(why) = why_not_done(ticket, &all) {
            let message = why.say(&ticket.id);
            return Err(TicketError::NotDone { why, message });
        }
        move_to(ticket, by.kind, State::Done)
    })
}

/// The agent stops on the ticket it works and says why.
pub fn block(root: &Path, id: &str, reason: &str, by: &Who) -> Result<Ticket, TicketError> {
    let reason = said(Some(reason), "blocked", SAY_BLOCKED)?;
    step(root, id, Line::new(by, "blocked").note(Some(reason.clone())), None, |ticket, _| {
        agents_ticket(ticket, State::InProgress, "only the ticket in progress can be blocked", by)?;
        move_to(ticket, by.kind, State::Blocked)?;
        ticket.blocked = Some(reason);
        Ok(())
    })
}

/// The agent takes the blocked ticket it works up again.
pub fn unblock(root: &Path, id: &str, note_text: Option<String>, by: &Who) -> Result<Ticket, TicketError> {
    let note_text = note(note_text)?;
    step(root, id, Line::new(by, "unblocked").note(note_text), None, |ticket, _| {
        agents_ticket(ticket, State::Blocked, "only a blocked ticket is unblocked", by)?;
        move_to(ticket, by.kind, State::InProgress)
    })
}

/// A comment's files, checked as a ticket's are: files of the project, at most [`MAX_COMMENT_FILES`].
fn comment_files(root: &Path, paths: &[String]) -> Result<Vec<String>, TicketError> {
    if paths.len() > MAX_COMMENT_FILES {
        return Err(TicketError::Invalid(format!("a comment carries at most {MAX_COMMENT_FILES} files")));
    }
    attachments(root, paths)
}

/// A comment by a person or the agent on a ticket that is not deleted, in any state, or on a goal:
/// its text and files of the project (bring one from outside in with [`take_in`]), one record line
/// of its own, never changed afterwards. It writes no ticket and leaves its revision as it is, so
/// a person's save made on that revision is still taken. `view`: the agent asks the app to add a
/// picture of the 3D view to it ([`comment_view`]).
pub fn comment(root: &Path, id: &str, by: &Who, text: &str, files: &[String], view: bool) -> Result<Event, TicketError> {
    signed_in_person(by)?;
    let _writer = begin_legacy_write(root)?;
    if by.kind == Actor::App {
        return Err(TicketError::Refused("a comment is written by a person or the Assistant".into()));
    }
    let (id, uid, revision) = if goal_number(id).is_some() {
        let goal = load_goal(root, id)?;
        (goal.id, goal.uid, goal.revision)
    } else {
        let ticket = load(root, id)?;
        if ticket.deleted {
            return Err(TicketError::Refused(format!("{id} is deleted: restore it first")));
        }
        (ticket.id, ticket.uid, ticket.revision)
    };
    let text = clean(text, MAX_COMMENT, "comment")?;
    let files = comment_files(root, files)?;
    if text.is_empty() && files.is_empty() && !view {
        return Err(TicketError::Invalid("a comment needs text or a file".into()));
    }
    let mut line = Line::new(by, "comment").note(Some(text).filter(|text| !text.is_empty()));
    line.attachments = files;
    line.view = view && by.kind == Actor::Agent;
    let event = line.event(&now(), &id, &uid, revision);
    let appended = append(root, &event);
    GENERATION.fetch_add(1, Ordering::Relaxed);
    appended.map(|()| event)
}

/// Save a picture of the 3D view (`png`, as the host rendered it) under `attachments/` as
/// `<id>-view.png` (or the next free name), for a comment being written; its path in the project.
pub fn store_view(root: &Path, id: &str, png: &[u8]) -> Result<String, TicketError> {
    let _writer = begin_legacy_write(root)?;
    store_view_locked(root, id, png)
}

fn store_view_locked(root: &Path, id: &str, png: &[u8]) -> Result<String, TicketError> {
    if png.len() as u64 > MAX_ATTACHMENT_BYTES || png.is_empty() {
        return Err(TicketError::Invalid("the picture is empty or too large".into()));
    }
    let ticket = load(root, id)?;
    store_in_locked(root, ATTACHMENTS, &format!("{}-view.png", ticket.id), png)
}

/// The lines whose picture of the 3D view the agent asked for and the app has not added yet, as
/// (ticket, the line's `at`): of one ticket, or of all.
pub fn views_wanted(root: &Path, ticket: Option<&str>) -> Result<Vec<(String, String)>, TicketError> {
    let record = events(root, ticket)?;
    let added: Vec<(&str, &str)> = record
        .iter()
        .filter(|event| event.action == "comment_view")
        .filter_map(|event| Some((event.ticket.as_str(), event.note.as_deref()?)))
        .collect();
    Ok(record
        .iter()
        .filter(|event| event.view && !added.contains(&(event.ticket.as_str(), event.at.as_str())))
        .map(|event| (event.ticket.clone(), event.at.clone()))
        .collect())
}

/// The app adds the picture of the 3D view that the line at `at` asked for: saved under
/// `attachments/`, recorded as a `comment_view` line that names that line, which a reader shows
/// with it. Like a comment, it leaves the ticket's revision as it is.
pub fn comment_view(root: &Path, id: &str, at: &str, png: &[u8]) -> Result<Event, TicketError> {
    let _writer = begin_legacy_write(root)?;
    let ticket = load(root, id)?;
    if !views_wanted(root, Some(id))?.iter().any(|(_, wanted)| wanted == at) {
        return Err(TicketError::Refused(format!("no line of {id} at {at} waits for a picture")));
    }
    check_event_destination(root)?;
    let path = store_view_locked(root, id, png)?;
    #[cfg(test)]
    compound_write_tests::probe(root);
    let mut line = Line::new(&Who::app(), "comment_view").note(Some(at.to_string()));
    line.attachments = vec![path];
    let event = line.event(&now(), &ticket.id, &ticket.uid, ticket.revision);
    let appended = append(root, &event);
    GENERATION.fetch_add(1, Ordering::Relaxed);
    appended.map(|()| event)
}

/// The actions this build writes on a record line.
const ACTIONS: &[&str] = &[
    "drafted",
    "created",
    "edited",
    "confirmed",
    "declined",
    "deleted",
    "restored",
    "started",
    "taken",
    "moved",
    "done",
    "finished",
    "blocked",
    "unblocked",
    "voided",
    "closed",
    "round",
    "view_attached",
    "parts",
    "round_picture",
    "comment",
    "comment_view",
    "purged",
];

/// A ticket's or goal's record as a reader shows it: each `comment_view` picture joined to the line
/// that asked for it, and a line of any action this build does not write (an earlier build's) left
/// out.
pub fn record(root: &Path, id: &str) -> Result<Vec<Event>, TicketError> {
    let mut out: Vec<Event> = Vec::new();
    for event in events(root, Some(id))?.into_iter().filter(|event| ACTIONS.contains(&event.action.as_str())) {
        if event.action == "comment_view"
            && let Some(asked) = out.iter_mut().rev().find(|line| line.view && Some(&line.at) == event.note.as_ref())
        {
            asked.attachments.extend(event.attachments);
            asked.view = false;
            continue;
        }
        out.push(event);
    }
    Ok(out)
}

/// The app attaches the picture of the 3D view the agent asked for when it drafted (`png`, as the
/// host rendered the view): saved under `attachments/` as `<id>-view.png`, added to the ticket, the
/// ask cleared. The seam for the host, which takes the picture; the engine has no view.
pub fn attach_view(root: &Path, id: &str, png: &[u8]) -> Result<Ticket, TicketError> {
    if png.len() as u64 > MAX_ATTACHMENT_BYTES || png.is_empty() {
        return Err(TicketError::Invalid("the picture is empty or too large".into()));
    }
    let _writer = begin_legacy_write(root)?;
    let ticket = load(root, id)?;
    if ticket.deleted {
        return Err(TicketError::Refused(format!("{id} is deleted: restore it first")));
    }
    if ticket.attachments.len() >= MAX_ATTACHMENTS {
        return Err(TicketError::Refused(format!("{id} carries {MAX_ATTACHMENTS} attachments already")));
    }
    check_event_destination(root)?;
    let path = store_in_locked(root, ATTACHMENTS, &format!("{id}-view.png"), png)?;
    #[cfg(test)]
    compound_write_tests::probe(root);
    step_locked(root, ticket, Line::new(&Who::app(), "view_attached").note(Some(path.clone())), None, |ticket, _| {
        if !ticket.attachments.contains(&path) {
            ticket.attachments.push(path);
        }
        ticket.wants_view = false;
        Ok(())
    })
}

/// Attach a picked file to an existing ticket as one legacy write, including any copy.
pub fn attach_file(root: &Path, id: &str, source: &Path, by: &Who) -> Result<Ticket, TicketError> {
    if by.kind != Actor::Person {
        return Err(TicketError::Refused("only a person changes a ticket's attachments".into()));
    }
    signed_in_person(by)?;
    let _writer = begin_legacy_write(root)?;
    let ticket = load(root, id)?;
    if ticket.deleted {
        return Err(TicketError::Refused(format!("{id} is deleted: restore it first")));
    }
    let check_capacity = || {
        if ticket.attachments.len() >= MAX_ATTACHMENTS {
            return Err(TicketError::Refused(format!("{id} carries {MAX_ATTACHMENTS} attachments already")));
        }
        check_event_destination(root)
    };
    let path = take_in_with(root, source, |name, bytes| {
        check_capacity()?;
        let path = store_in_locked(root, ATTACHMENTS, name, bytes)?;
        #[cfg(test)]
        compound_write_tests::probe(root);
        Ok(path)
    })?;
    let path = project_file(root, &path, "attachment")?;
    if ticket.attachments.contains(&path) {
        return Ok(ticket);
    }
    check_capacity()?;
    step_locked(root, ticket, Line::new(by, "edited"), None, |ticket, _| {
        ticket.attachments.push(path);
        Ok(())
    })
}

/// The project's Spec files a new goal links when they are there.
const SPEC_FILES: [&str; 2] = ["requirements.md", "design-intent.md"];

/// Write a new goal, by a signed-in person or their Assistant: open, in its first round, linking
/// the project's Spec files that are there and the files of the project given. Goals are not
/// counted in the free plan's limit.
pub fn create_goal(root: &Path, goal: NewGoal, by: &Who) -> Result<Goal, TicketError> {
    may_make(by)?;
    let title = title(&goal.title)?;
    let request = clean(&goal.request, MAX_TEXT, "request")?;
    if request.is_empty() {
        return Err(TicketError::Invalid("a goal needs the person's request, word for word".into()));
    }
    let checks = lines(&goal.checks)?;
    let specs = SPEC_FILES.iter().filter(|name| root.join(name).is_file()).map(|name| name.to_string());
    let mut wanted: Vec<String> = specs.collect();
    wanted.extend(goal.attachments);
    let attachments = attachments(root, &wanted)?;
    let existing = read_all(root)?;
    if existing.tickets.len() + existing.goals.len() >= MAX_TICKETS {
        return Err(TicketError::Refused(format!("a project holds at most {MAX_TICKETS} tickets and goals")));
    }
    let id = format!("G-{}", next_number(root, existing.goals.iter().filter_map(|g| goal_number(&g.id)).max(), "G-")?);
    let at = now();
    let goal = Goal {
        schema_version: SCHEMA_VERSION,
        uid: new_uid(root)?,
        id,
        title,
        request,
        checks,
        attachments,
        missing: Vec::new(),
        state: GoalState::Open,
        blocked: None,
        void: None,
        voided_from: None,
        rounds: vec![Round { number: 1, request: None, opened: at.clone(), closed: None, results: Vec::new(), picture: None, design: None }],
        creator: Some(by.clone()),
        revision: 1,
        created: at.clone(),
        updated: at,
    };
    commit_goal(root, &goal, None, Line::new(by, "created"))?;
    Ok(goal)
}

/// Load a goal, change it, write it and record the step, as [`step`] does for a ticket.
fn goal_step(root: &Path, id: &str, line: Line, change: impl FnOnce(&mut Goal) -> Result<(), TicketError>) -> Result<Goal, TicketError> {
    signed_in_person(&line.by)?;
    not_app(&line.by)?;
    let _writer = begin_legacy_write(root)?;
    goal_step_locked(root, load_goal(root, id)?, line, change)
}

fn goal_step_locked(root: &Path, mut goal: Goal, line: Line, change: impl FnOnce(&mut Goal) -> Result<(), TicketError>) -> Result<Goal, TicketError> {
    let from = goal.state;
    change(&mut goal)?;
    goal.missing = missing(root, &goal.attachments);
    goal.revision = goal.revision.saturating_add(1);
    goal.updated = now();
    commit_goal_locked(root, &goal, Some(from), line)?;
    Ok(goal)
}

fn goal_refused(goal: &Goal, what: &str) -> TicketError {
    TicketError::Refused(format!("{} is {}: {what}", goal.id, goal.state.as_str()))
}

/// Move a goal to open, blocked (with the reason) or void (with the reason), by a person or the
/// Assistant. A closed goal opens again only by a new round ([`new_round`]); a goal closes only by
/// [`close_goal`]; a move out of void restores it.
pub fn goal_state(root: &Path, id: &str, to: GoalState, text: Option<&str>, by: &Who) -> Result<Goal, TicketError> {
    signed_in_person(by)?;
    let text = match to {
        GoalState::Closed => {
            return Err(TicketError::Invalid(format!("{id} closes with action close and a measured value for each of its checks")));
        }
        GoalState::Blocked => Some(said(text, "blocked", SAY_GOAL_BLOCKED)?),
        GoalState::Void => Some(said(text, "void", SAY_VOID)?),
        GoalState::Open => note(text.map(str::to_string))?,
    };
    let current = load_goal(root, id)?;
    if current.state == to {
        return Ok(current);
    }
    let action = match (current.state, to) {
        (_, GoalState::Void) => "voided",
        (GoalState::Void, _) => "restored",
        _ => "moved",
    };
    goal_step(root, id, Line::new(by, action).note(text.clone()), |goal| {
        if goal.state == GoalState::Closed && to != GoalState::Void {
            return Err(goal_refused(goal, "start a new round of it to work on it again"));
        }
        if to == GoalState::Void {
            goal.voided_from = Some(goal.state);
            goal.void = text.clone();
        } else {
            goal.void = None;
            goal.voided_from = None;
        }
        goal.blocked = (to == GoalState::Blocked).then_some(text).flatten();
        goal.state = to;
        Ok(())
    })
}

/// Restore a void goal to the state it had.
pub fn restore_goal(root: &Path, id: &str, by: &Who) -> Result<Goal, TicketError> {
    goal_step(root, id, Line::new(by, "restored"), |goal| {
        if goal.state != GoalState::Void {
            return Err(goal_refused(goal, "only a void goal is restored"));
        }
        goal.state = goal.voided_from.take().unwrap_or(GoalState::Open);
        goal.void = None;
        Ok(())
    })
}

/// Change a goal's title, request, checks or linked files, by a person or the Assistant; the
/// Assistant gives `why` (required). A save that changes nothing writes nothing.
pub fn edit_goal(root: &Path, id: &str, edit: GoalEdit, why: Option<&str>, by: &Who) -> Result<Goal, TicketError> {
    signed_in_person(by)?;
    let why = match by.kind {
        Actor::Agent => Some(said(why, "text", SAY_EDITED)?),
        _ => note(why.map(str::to_string))?,
    };
    let current = load_goal(root, id)?;
    let mut next = current.clone();
    if let Some(words) = &edit.title {
        next.title = title(words)?;
    }
    if let Some(words) = &edit.request {
        next.request = clean(words, MAX_TEXT, "request")?;
        if next.request.is_empty() {
            return Err(TicketError::Invalid("a goal needs the person's request, word for word".into()));
        }
    }
    if let Some(checks) = &edit.checks {
        next.checks = lines(checks)?;
    }
    if let Some(paths) = &edit.attachments {
        next.attachments = attachments(root, paths)?;
    }
    if next == current {
        return Ok(current);
    }
    goal_step(root, id, Line::new(by, "edited").note(why), move |goal| {
        goal.title = next.title;
        goal.request = next.request;
        goal.checks = next.checks;
        goal.attachments = next.attachments;
        Ok(())
    })
}

/// Close a goal's round, by a person or the Assistant: every ticket of the goal that is neither
/// void nor deleted is done, and every check has one measured value, each passing. A value that
/// fails cannot close the goal (move it to blocked with the reason instead). The round keeps the
/// values, the picture (a file of the project, or the app's own picture of the whole design added
/// afterwards, [`attach_round_picture`]) and a copy of the design file, made now under
/// `.intcad/rounds/` ([`rounds_folder`]).
pub fn close_goal(root: &Path, id: &str, close: Close, by: &Who) -> Result<Goal, TicketError> {
    not_app(by)?;
    let _writer = begin_legacy_write(root)?;
    let goal = load_goal(root, id)?;
    if !matches!(goal.state, GoalState::Open | GoalState::Blocked) {
        return Err(goal_refused(&goal, "only an open or blocked goal closes"));
    }
    let open: Vec<String> = list(root)?
        .into_iter()
        .filter(|t| t.goal.as_deref() == Some(id) && !t.deleted && !matches!(t.state, State::Done | State::Void))
        .map(|t| t.id)
        .collect();
    if !open.is_empty() {
        return Err(TicketError::Refused(format!("{id} has tickets not done yet ({}): finish or void them first", open.join(", "))));
    }
    if close.results.len() > MAX_LINES {
        return Err(TicketError::Invalid(format!("results: a goal has at most {MAX_LINES} checks")));
    }
    let mut results: Vec<Measured> = Vec::new();
    for result in &close.results {
        let check = result.check.trim();
        if !goal.checks.iter().any(|line| line == check) {
            return Err(TicketError::Invalid(format!(
                "results: `{}` is not a check of {id}; its checks are: {}",
                check.chars().take(80).collect::<String>(),
                goal.checks.join("; ")
            )));
        }
        if results.iter().any(|known| known.check == check) {
            return Err(TicketError::Invalid(format!("results: `{check}` is measured twice")));
        }
        let measured = clean(&result.measured, MAX_LINE, "measured value")?;
        if measured.is_empty() {
            return Err(TicketError::Invalid(format!("results: give the measured value of `{check}`, with its unit")));
        }
        results.push(Measured { check: check.to_string(), measured, pass: result.pass });
    }
    let missing: Vec<&str> = goal.checks.iter().filter(|line| !results.iter().any(|r| &r.check == *line)).map(String::as_str).collect();
    if !missing.is_empty() {
        return Err(TicketError::Refused(format!("results: no measured value for: {}", missing.join("; "))));
    }
    if let Some(failed) = results.iter().find(|result| !result.pass) {
        return Err(TicketError::Refused(format!(
            "{id} cannot close: `{}` measured {} and did not pass. Move the goal to blocked with the reason, or make tickets that fix it \
             and close it when every check passes",
            failed.check, failed.measured
        )));
    }
    let picture = close.picture.as_deref().map(|picture| project_file(root, picture, "picture")).transpose()?;
    let text = note(close.text)?;
    let number = goal.rounds.last().map(|round| round.number).unwrap_or(1);
    check_event_destination(root)?;
    let design = match close.design.as_deref() {
        Some(design) => {
            let design = project_file(root, design, "design")?;
            let source = design.split('/').fold(root.to_path_buf(), |path, name| path.join(name));
            let size = match &close.design_bytes {
                Some(bytes) => bytes.len() as u64,
                None => fs::metadata(&source).map_err(|error| io(&source, &error))?.len(),
            };
            if size > MAX_ATTACHMENT_BYTES {
                return Err(TicketError::Refused(format!("design `{design}`: a copy is at most {} MB", MAX_ATTACHMENT_BYTES / (1024 * 1024))));
            }
            let bytes = match close.design_bytes {
                Some(bytes) => bytes,
                None => fs::read(&source).map_err(|error| io(&source, &error))?,
            };
            let name = design.rsplit('/').next().unwrap_or("design");
            Some(store_in_locked(root, &rounds_folder(), &format!("{id}-round-{number}-{name}"), &bytes)?)
        }
        None => None,
    };
    #[cfg(test)]
    if design.is_some() {
        compound_write_tests::probe(root);
    }
    let at = now();
    goal_step_locked(root, goal, Line::new(by, "closed").note(text), move |goal| {
        if goal.rounds.is_empty() {
            goal.rounds.push(Round { number, request: None, opened: at.clone(), closed: None, results: Vec::new(), picture: None, design: None });
        }
        if let Some(round) = goal.rounds.last_mut() {
            round.closed = Some(at);
            round.results = results;
            round.picture = picture;
            round.design = design;
        }
        goal.blocked = None;
        goal.state = GoalState::Closed;
        Ok(())
    })
}

/// Open the next round of a closed goal, with the person's words for it (required): the goal is
/// open again, and tickets made under it now belong to the new round.
pub fn new_round(root: &Path, id: &str, request: &str, by: &Who) -> Result<Goal, TicketError> {
    let request = clean(request, MAX_TEXT, "request")?;
    if request.is_empty() {
        return Err(TicketError::Invalid("round: give the person's words for the new round in request".into()));
    }
    goal_step(root, id, Line::new(by, "round").note(Some(request.chars().take(MAX_REASON).collect())), |goal| {
        if goal.state != GoalState::Closed {
            return Err(goal_refused(
                goal,
                "a new round starts only after the goal is closed; while it is open, make the change as change tickets under it in the \
                 current round",
            ));
        }
        if goal.rounds.len() >= MAX_ROUNDS {
            return Err(goal_refused(goal, &format!("a goal has at most {MAX_ROUNDS} rounds")));
        }
        let number = goal.rounds.last().map(|round| round.number).unwrap_or(0).saturating_add(1);
        goal.rounds.push(Round { number, request: Some(request), opened: now(), closed: None, results: Vec::new(), picture: None, design: None });
        goal.state = GoalState::Open;
        Ok(())
    })
}

/// The goals whose last round closed with no picture: the app takes one of the whole design.
pub fn round_pictures_wanted(root: &Path) -> Result<Vec<String>, TicketError> {
    Ok(goals(root)?
        .into_iter()
        .filter(|goal| goal.state == GoalState::Closed && goal.rounds.last().is_some_and(|round| round.closed.is_some() && round.picture.is_none()))
        .map(|goal| goal.id)
        .collect())
}

/// The app adds its picture of the whole design (`png`, as the host rendered it) to the goal's last
/// closed round: saved as `.intcad/rounds/G-n-round-k.png`, one record line by the app.
pub fn attach_round_picture(root: &Path, id: &str, png: &[u8]) -> Result<Goal, TicketError> {
    if png.len() as u64 > MAX_ATTACHMENT_BYTES || png.is_empty() {
        return Err(TicketError::Invalid("the picture is empty or too large".into()));
    }
    let _writer = begin_legacy_write(root)?;
    let goal = load_goal(root, id)?;
    let Some(round) = goal.rounds.last().filter(|round| round.closed.is_some() && round.picture.is_none()) else {
        return Err(goal_refused(&goal, "no closed round waits for a picture"));
    };
    check_event_destination(root)?;
    let path = store_in_locked(root, &rounds_folder(), &format!("{id}-round-{}.png", round.number), png)?;
    #[cfg(test)]
    compound_write_tests::probe(root);
    let mut goal = goal;
    if let Some(round) = goal.rounds.last_mut() {
        round.picture = Some(path.clone());
    }
    goal.revision = goal.revision.saturating_add(1);
    goal.updated = now();
    let from = goal.state;
    commit_goal_locked(root, &goal, Some(from), Line::new(&Who::app(), "round_picture").note(Some(path)))?;
    Ok(goal)
}

#[cfg(test)]
mod compound_write_tests {
    use super::*;
    use crate::work_items::{Git, lock::{Lock, LockError}, test_support::scratch_repo};

    thread_local! { static PROBE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

    #[test]
    fn relative_design_uses_the_shared_case_insensitive_windows_rule() {
        assert_eq!(windows_relative_design(r"C:\Repo", r"c:\repo\Part.sc").as_deref(), Some("Part.sc"));
        assert_eq!(windows_relative_design(r"\\?\C:\Repo", r"C:\Repo\Nested\Part.sc").as_deref(), Some("Nested/Part.sc"));
        assert_eq!(windows_relative_design(r"\\server\share", r"\\SERVER\Share\Part.sc").as_deref(), Some("Part.sc"));
        assert_eq!(windows_relative_design(r"C:\Repo", r"C:\Repository\Part.sc"), None);
    }

    pub(super) fn probe(root: &Path) {
        PROBE.with(|remaining| {
            if remaining.get() > 0 {
                assert!(matches!(Lock::acquire(&Git::open(root).unwrap()), Err(LockError::Busy { .. })),
                    "a second writer must not enter between the attachment and the record");
                remaining.set(remaining.get() - 1);
            }
        });
    }

    #[test]
    #[cfg(unix)]
    fn picked_file_refuses_an_external_attachment_directory_before_copying() {
        let root = scratch_repo();
        let external = scratch_repo();
        let outside = external.join("outside");
        fs::create_dir(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, root.join(ATTACHMENTS)).unwrap();
        let source = external.join("picked.txt");
        fs::write(&source, b"picked file").unwrap();
        let person = Person { account: "fixture".into(), name: "Pat".into() };
        let human = Who::of(Actor::Person, Some(&person));
        let ticket = create(&root, Draft { title: "Bracket".into(), ..Default::default() },
            &human, &Limit::default()).unwrap();
        let history = fs::read(folder(&root).join(EVENTS)).unwrap();
        let error = attach_file(&root, &ticket.id, &source, &human).unwrap_err();
        assert!(error.to_string().contains("outside the project"), "{error}");
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
        assert_eq!(load(&root, &ticket.id).unwrap().revision, ticket.revision);
        assert_eq!(fs::read(folder(&root).join(EVENTS)).unwrap(), history);
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(external).unwrap();
    }

    #[test]
    fn compound_legacy_writes_hold_one_guard_across_attachment_and_record() {
        let root = scratch_repo();
        let person = Person { account: "fixture".into(), name: "Pat".into() };
        let human = Who::of(Actor::Person, Some(&person));
        let agent = Who::of(Actor::Agent, Some(&person));
        let ticket = draft(&root, Draft { title: "Bracket".into(), view: true, ..Default::default() },
            &agent, &Limit::default()).unwrap();
        assert!(ticket.wants_view);
        let request = comment(&root, &ticket.id, &agent, "Show the part", &[], true).unwrap();
        let goal = create_goal(&root, NewGoal { title: "Release".into(), request: "Review the part".into(),
            ..Default::default() }, &human).unwrap();
        fs::write(root.join("model.sc"), b"fixture design").unwrap();
        let external = scratch_repo();
        let picked = external.join("picked.txt");
        fs::write(&picked, b"picked file").unwrap();
        PROBE.with(|remaining| remaining.set(5));
        let picture = comment_view(&root, &ticket.id, &request.at, b"comment picture").unwrap();
        let closed = close_goal(&root, &goal.id, Close { design: Some("model.sc".into()), ..Default::default() }, &human).unwrap();
        let pictured = attach_round_picture(&root, &goal.id, b"round picture").unwrap();
        let drafted = attach_view(&root, &ticket.id, b"draft picture").unwrap();
        assert!(!drafted.wants_view);
        assert!(!load(&root, &ticket.id).unwrap().wants_view);
        let attached = attach_file(&root, &ticket.id, &picked, &human).unwrap();
        PROBE.with(|remaining| assert_eq!(remaining.get(), 0));
        assert_eq!(load(&root, &ticket.id).unwrap().attachments, attached.attachments);
        let history = events(&root, Some(&ticket.id)).unwrap();
        assert_eq!(history.last().unwrap().action, "edited");
        assert_eq!(history.last().unwrap().revision, attached.revision);
        assert!(history.iter().any(|event| event.action == "view_attached"));
        for (path, bytes) in [
            (&picture.attachments[0], b"comment picture".as_slice()),
            (closed.rounds[0].design.as_ref().unwrap(), b"fixture design".as_slice()),
            (pictured.rounds[0].picture.as_ref().unwrap(), b"round picture".as_slice()),
            (&drafted.attachments[0], b"draft picture".as_slice()),
            (&attached.attachments[1], b"picked file".as_slice()),
        ] {
            assert_eq!(fs::read(root.join(path)).unwrap(), bytes);
        }
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(external).unwrap();
    }
}
