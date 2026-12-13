//! The part tickets' own tools: the agent lists, reads, saves, moves and comments on the project's
//! tickets and goals, closes a goal's round and opens the next one. Each tool is one engine
//! command (`ticket.*`, `goal.*`, `crates/engine/src/cmd/ticket.rs`) with fixed parameter names;
//! a wrong name is answered with the right one, and a write's reply holds only what the call
//! changed and the ticket ready next, not the whole ticket and its record.

use serde_json::{Map, Value, json};
use intcad_project::command::{RecordAccess, record_access};
use intcad_project::project::tickets::{goal_number, number};

use crate::backend::Backend;
use crate::tools::{Effect, obj, string, tool};

/// A ticket's states, as `ticket_move` takes them.
const STATES: &[&str] = &["draft", "confirmed", "in_progress", "waiting", "done", "blocked", "void"];

/// Every command each named tool can select, including its goal variants.
pub(crate) fn tool_access(name: &str) -> Option<RecordAccess> {
    let commands: &[_] = match name {
        "ticket_list" => &["ticket.list"],
        "ticket_get" => &["ticket.inspect"],
        "ticket_save" => &["ticket.create", "ticket.edit", "goal.create", "goal.update"],
        "ticket_move" | "ticket_comment" => &["ticket.update", "goal.update"],
        "goal_close" | "goal_round" => &["goal.update"],
        _ => return None,
    };
    Some(if commands.iter().all(|id| matches!(record_access(id), Some((_, RecordAccess::Read)))) {
        RecordAccess::Read
    } else {
        RecordAccess::Write
    })
}

/// Whether `name` is one of these tools.
pub(crate) fn is_ticket_tool(name: &str) -> bool {
    tool_access(name).is_some()
}

/// Whether this named tool can write a project record.
pub fn ticket_tool_writes(name: &str) -> bool {
    tool_access(name) == Some(RecordAccess::Write)
}

/// Record lines `ticket_get` shows, newest last.
const RECORD_LINES: usize = 5;
/// The longest text of a record line `ticket_get` shows.
const RECORD_NOTE: usize = 300;

/// The tools' definitions (INT-1514, the prompt study's tool text, in its words where the store does
/// what it says).
pub(crate) fn definitions() -> Vec<Value> {
    let lines = |what: &str| json!({"type": "array", "items": {"type": "string"}, "description": what});
    vec![
        tool(
            "ticket_list",
            "List tickets",
            "Goals and tickets, one line each: id, title, state, goal, waits, parts. `goal` keeps one goal and its tickets, `state` the \
             tickets in one state.",
            obj(
                json!({
                    "goal": string("A goal's id, such as G-1"),
                    "state": {"type": "string", "enum": STATES, "description": "Only tickets in this state"},
                }),
                &[],
            ),
            Effect::ReadOnly,
        ),
        tool(
            "ticket_get",
            "Read a ticket",
            "One ticket or goal in full, with its last five record lines.",
            obj(json!({"id": string("A ticket's id (T-2) or a goal's (G-1)")}), &["id"]),
            Effect::ReadOnly,
        ),
        tool(
            "ticket_save",
            "Save a ticket or goal",
            "No id: creates it, accepted and ready to work. With id: changes those fields; give `why`.\n\
             A ticket is one piece of work a person could check by itself. Requirement lines carry numbers and units. A goal \
             (kind goal) holds the person's request in their words, as `text`, and, as requirements, the numbers to check at the end. \
             Do not name parts: Intcad fills them from what you change; `parts` is only to correct them.\n\
             At the ticket limit the call is refused: tell the person; do not void tickets to make room.",
            obj(
                json!({
                    "id": string("Leave out to create. A ticket's id (T-2) or a goal's (G-1) to change it"),
                    "kind": {"type": "string", "enum": ["ticket", "goal"], "description": "What a new one is (default ticket)"},
                    "title": string("What is to be done, in one sentence that says the result"),
                    "text": string("A ticket: what it asks for in full. A goal: the person's request, word for word"),
                    "requirements": lines("One line each, with numbers and units. A goal: the numbers to check at the end"),
                    "goal": string("The goal a ticket serves, such as G-1; \"\" takes it out"),
                    "parent": string("The ticket it is a sub-ticket of (one level deep); \"\" for none"),
                    "waits": lines("The tickets it waits for, such as [\"T-1\"]"),
                    "why": string("Why you change it, kept on its record; required with id"),
                    "parts": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {"kind": {"type": "string", "enum": ["body", "component"]}, "id": {"type": "string"}},
                            "required": ["kind", "id"],
                        },
                        "description": "Only to correct the parts Intcad recorded: the whole list, [{kind: body | component, id}]",
                    },
                    "attachments": lines("Files of the project folder it links (relative paths: drawings, PDFs, pictures); a ticket's when it is made"),
                }),
                &[],
            ),
            Effect::Edits,
        ),
        tool(
            "ticket_move",
            "Move a ticket",
            "text is required for done, blocked and void. done: what you changed, the numbers you measured, every assumption you made, \
             what you left out. blocked: what stops you and what you need from the person. A tool call refused or failed for a reason \
             that is not about the requirements (refused for now, a time-out, \"not run\"): make the same call again, at most twice, \
             before you block, then quote its error. void: why it is no longer needed; moving it \
             to confirmed restores it, nothing is deleted. A ticket with sub-tickets (`parent`) is done only when they are.\n\
             One ticket in progress at a time. The reply names the next ticket that is ready.\n\
             A goal's id: blocked or void (with text), or confirmed to open it again; a goal closes with goal_close.",
            obj(
                json!({
                    "id": string("A ticket's id (T-2), or a goal's (G-1)"),
                    "to": {"type": "string", "enum": STATES, "description": "The state it moves to"},
                    "text": string("Required for done, blocked and void"),
                }),
                &["id", "to"],
            ),
            Effect::Edits,
        ),
        tool(
            "ticket_comment",
            "Comment on a ticket",
            "A note on the ticket; view adds a picture of the 3D view.",
            obj(
                json!({
                    "id": string("A ticket's id (T-2), or a goal's (G-1)"),
                    "text": string("The note"),
                    "view": {"type": "boolean", "description": "Add a picture of the 3D view as it is now (tickets only)"},
                }),
                &["id", "text"],
            ),
            Effect::Edits,
        ),
        tool(
            "goal_close",
            "Close a goal's round",
            "Measure every check of the goal on the whole design first. All pass: closes the goal with a picture. Something fails: do \
             not close; make the tickets that fix it and work them.",
            obj(
                json!({
                    "id": string("The goal's id, such as G-1"),
                    "results": {
                        "type": "array",
                        "description": "One for every check of the goal, the check's line as the goal has it",
                        "items": {
                            "type": "object",
                            "properties": {
                                "check": {"type": "string"},
                                "measured": {"type": "string", "description": "The value measured, with its unit"},
                                "pass": {"type": "boolean"},
                            },
                            "required": ["check", "measured", "pass"],
                        },
                    },
                    "text": string("What the round did, in a sentence or two"),
                }),
                &["id", "results"],
            ),
            Effect::Edits,
        ),
        tool(
            "goal_round",
            "Start a goal's next round",
            "Opens the next round of a closed goal; text: the person's words for it, word for word. Then make change tickets under the \
             goal and work them. While the goal is open, do not call this: the person's change becomes change tickets under the goal \
             in the current round.",
            obj(json!({"id": string("The goal's id, such as G-1"), "text": string("The person's words for the new round")}), &["id", "text"]),
            Effect::Edits,
        ),
    ]
}

/// The parameter an agent most likely means by `key` in ticket tool `tool`, when `tool` has it.
pub(crate) fn alias(tool: &str, key: &str) -> Option<&'static str> {
    let meant: &[&'static str] = match key.to_ascii_lowercase().as_str() {
        "ticket" | "ticket_id" | "ticketid" | "goal_id" | "goalid" | "number" => &["id"],
        "state" | "status" | "action" | "new_state" => &["to", "state"],
        "description" | "body" | "note" | "reason" | "comment" | "message" | "summary" | "request" | "content" | "details" => &["text"],
        "name" | "heading" => &["title"],
        "checks" | "requirement" | "acceptance" | "criteria" => &["requirements"],
        "measurements" | "measured" | "values" => &["results"],
        "depends_on" | "dependencies" | "wait" | "blocked_by" | "after" => &["waits"],
        "parent_id" | "parentid" => &["parent"],
        "picture" | "screenshot" | "image" => &["view"],
        "files" | "links" | "attachment" => &["attachments"],
        "type" => &["kind"],
        "part" => &["parts"],
        _ => &[],
    };
    let properties = crate::tools::tool_definitions().into_iter().find(|t| t["name"] == tool).map(|t| t["inputSchema"]["properties"].clone())?;
    meant.iter().copied().find(|name| properties.get(*name).is_some())
}

/// Run one of these tools: one engine command, its reply narrowed.
pub(crate) fn call(b: &mut dyn Backend, name: &str, a: &Map<String, Value>) -> Result<Value, String> {
    let (command, params) = command_for(name, a)?;
    let reply = crate::tools::exec(b, command, params)?;
    Ok(match name {
        "ticket_list" => Value::String(list_lines(&reply, a)),
        "ticket_get" => one(&reply),
        _ => changed(name, a, &reply),
    })
}

fn text<'a>(a: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    a.get(key).and_then(Value::as_str)
}

/// What a ticket's or goal's id names: a ticket, a goal, or nothing (with the refusal).
fn kind_of(tool: &str, id: &str) -> Result<bool, String> {
    let id = id.trim();
    if number(id).is_some() {
        return Ok(false);
    }
    if goal_number(id).is_some() {
        return Ok(true);
    }
    Err(format!("{tool}: `{}` is not an id; a ticket's looks like T-2, a goal's like G-1", id.chars().take(40).collect::<String>()))
}

/// Copy the keys of `a` named in `keys` into `out`, renamed by the pairs (`(tool's, command's)`).
fn carry(a: &Map<String, Value>, keys: &[(&str, &str)]) -> Value {
    Value::Object(keys.iter().filter_map(|(from, to)| a.get(*from).filter(|v| !v.is_null()).map(|v| (to.to_string(), v.clone()))).collect())
}

/// The engine command a call stands for, with its parameters.
fn command_for(name: &str, a: &Map<String, Value>) -> Result<(&'static str, Value), String> {
    let id = text(a, "id").map(str::trim).filter(|id| !id.is_empty());
    match name {
        "ticket_list" => Ok(("ticket.list", json!({}))),
        "ticket_get" => {
            let id = id.ok_or("ticket_get: give `id`")?;
            kind_of(name, id)?;
            Ok(("ticket.inspect", json!({"id": id})))
        }
        "ticket_save" => {
            let goal = match (id, text(a, "kind")) {
                (Some(id), kind) => {
                    let goal = kind_of(name, id)?;
                    if kind.is_some_and(|kind| (kind == "goal") != goal) {
                        return Err(format!("ticket_save: {id} is a {}; leave `kind` out to change it", if goal { "goal" } else { "ticket" }));
                    }
                    goal
                }
                (None, kind) => kind == Some("goal"),
            };
            match (id, goal) {
                (None, false) => {
                    text(a, "title").ok_or("ticket_save: give `title` to make a ticket (or `id` to change one)")?;
                    let keys = [
                        ("title", "title"),
                        ("text", "text"),
                        ("requirements", "requirements"),
                        ("goal", "goal"),
                        ("parent", "parent"),
                        ("waits", "waits"),
                        ("parts", "parts"),
                        ("attachments", "attachments"),
                    ];
                    Ok(("ticket.create", carry(a, &keys)))
                }
                (None, true) => {
                    text(a, "title").ok_or("ticket_save: give `title` to make a goal")?;
                    text(a, "text")
                        .filter(|t| !t.trim().is_empty())
                        .ok_or("ticket_save: a goal holds the person's request, word for word, as `text`")?;
                    no_keys(name, a, &["goal", "parent", "waits", "parts"], "a goal")?;
                    let keys = [("title", "title"), ("text", "request"), ("requirements", "checks"), ("attachments", "attachments")];
                    Ok(("goal.create", carry(a, &keys)))
                }
                (Some(id), false) => {
                    if a.contains_key("attachments") {
                        return Err(
                            "ticket_save: a ticket's files are linked when it is made; to show a file later, name it in ticket_comment".into()
                        );
                    }
                    let keys = [
                        ("why", "why"),
                        ("title", "title"),
                        ("text", "text"),
                        ("requirements", "requirements"),
                        ("goal", "goal"),
                        ("parent", "parent"),
                        ("waits", "waits"),
                        ("parts", "parts"),
                    ];
                    let mut params = carry(a, &keys);
                    params["id"] = json!(id);
                    Ok(("ticket.edit", params))
                }
                (Some(id), true) => {
                    no_keys(name, a, &["goal", "parent", "waits", "parts"], "a goal")?;
                    let keys = [("why", "text"), ("title", "title"), ("text", "request"), ("requirements", "checks"), ("attachments", "attachments")];
                    let mut params = carry(a, &keys);
                    params["id"] = json!(id);
                    params["action"] = json!("edit");
                    Ok(("goal.update", params))
                }
            }
        }
        "ticket_move" => {
            let id = id.ok_or("ticket_move: give `id`")?;
            let to = text(a, "to").ok_or("ticket_move: give `to`")?;
            let mut params = carry(a, &[("text", "text")]);
            params["id"] = json!(id);
            if !kind_of(name, id)? {
                params["action"] = json!("state");
                params["to"] = json!(to);
                return Ok(("ticket.update", params));
            }
            match to {
                "blocked" | "void" => {
                    params["action"] = json!("state");
                    params["to"] = json!(to);
                }
                "confirmed" | "in_progress" => {
                    params["action"] = json!("state");
                    params["to"] = json!("open");
                }
                "done" => return Err(format!("ticket_move: {id} is a goal; it closes with goal_close, with a measured value for each check")),
                other => return Err(format!("ticket_move: a goal moves to blocked, void or confirmed (open again), not {other}")),
            }
            Ok(("goal.update", params))
        }
        "ticket_comment" => {
            let id = id.ok_or("ticket_comment: give `id`")?;
            let mut params = carry(a, &[("text", "text")]);
            params["id"] = json!(id);
            params["action"] = json!("comment");
            if kind_of(name, id)? {
                if a.get("view").and_then(Value::as_bool) == Some(true) {
                    return Err("ticket_comment: a picture of the 3D view goes on a ticket; a goal's round gets its picture when it closes".into());
                }
                return Ok(("goal.update", params));
            }
            if let Some(view) = a.get("view").filter(|v| !v.is_null()) {
                params["view"] = view.clone();
            }
            Ok(("ticket.update", params))
        }
        "goal_close" | "goal_round" => {
            let id = id.ok_or(format!("{name}: give `id`"))?;
            if !kind_of(name, id)? {
                return Err(format!("{name}: {id} is a ticket; {name} takes a goal's id, such as G-1"));
            }
            let mut params =
                if name == "goal_close" { carry(a, &[("results", "results"), ("text", "text")]) } else { carry(a, &[("text", "request")]) };
            params["id"] = json!(id);
            params["action"] = json!(if name == "goal_close" { "close" } else { "round" });
            Ok(("goal.update", params))
        }
        other => Err(format!("unknown tool `{other}`")),
    }
}

/// Refused when the call gives a key `what` does not take.
fn no_keys(tool: &str, a: &Map<String, Value>, keys: &[&str], what: &str) -> Result<(), String> {
    match keys.iter().find(|key| a.get(**key).is_some_and(|v| !v.is_null())) {
        Some(key) => Err(format!("{tool}: {what} takes no `{key}`")),
        None => Ok(()),
    }
}

/// `"T-3 \"Hex heads\""`, or what says no ticket is ready.
fn next_line(reply: &Value) -> Value {
    match reply.get("next").filter(|next| next.is_object()) {
        Some(next) => json!(format!("{} \"{}\"", next["id"].as_str().unwrap_or_default(), next["title"].as_str().unwrap_or_default())),
        None => json!("none ready: the others are done, blocked, waiting, void or another person's"),
    }
}

/// A write's reply: the id, the fields the call changed as they are now, and the ticket ready next.
fn changed(name: &str, a: &Map<String, Value>, reply: &Value) -> Value {
    let goal = reply.get("goal").filter(|goal| goal.is_object());
    let record = goal.or_else(|| reply.get("ticket")).cloned().unwrap_or(Value::Null);
    let mut out = Map::new();
    out.insert("id".into(), record["id"].clone());
    let is_goal = goal.is_some();
    let shown = |field: &'static str| -> &'static str {
        match (field, is_goal) {
            ("text", true) => "request",
            ("requirements", true) => "checks",
            _ => field,
        }
    };
    match name {
        "ticket_save" => {
            if text(a, "id").is_none() {
                out.insert("kind".into(), json!(if goal.is_some() { "goal" } else { "ticket" }));
                out.insert("title".into(), record["title"].clone());
            }
            for field in ["title", "text", "requirements", "goal", "parent", "waits", "parts", "attachments"] {
                if a.get(field).is_some_and(|v| !v.is_null()) && !out.contains_key(shown(field)) {
                    out.insert(shown(field).into(), record[shown(field)].clone());
                }
            }
            if goal.is_some() && text(a, "id").is_none() {
                out.insert("attachments".into(), record["attachments"].clone());
            }
            out.insert("state".into(), record["state"].clone());
        }
        "ticket_move" => {
            out.insert("state".into(), record["state"].clone());
        }
        "ticket_comment" => {
            out.insert("comment".into(), json!("added"));
        }
        "goal_close" | "goal_round" => {
            out.insert("state".into(), record["state"].clone());
            out.insert("round".into(), record["rounds"].as_array().and_then(|r| r.last()).map(|r| r["number"].clone()).unwrap_or(Value::Null));
        }
        _ => {}
    }
    if let Some(missing) = record.get("missing").filter(|m| m.as_array().is_some_and(|m| !m.is_empty())) {
        out.insert("missing".into(), missing.clone());
    }
    out.insert("next".into(), next_line(reply));
    Value::Object(out)
}

fn joined(v: &Value) -> String {
    v.as_array().map(|items| items.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default()
}

fn parts_of(v: &Value) -> String {
    v.as_array()
        .map(|parts| {
            parts
                .iter()
                .map(|p| format!("{} {}", p["kind"].as_str().unwrap_or_default(), p["id"].as_str().unwrap_or_default()))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

/// `ticket_list`: a line per goal and per ticket (deleted ones left out), narrowed by `goal` and
/// `state`.
fn list_lines(reply: &Value, a: &Map<String, Value>) -> String {
    let goal = text(a, "goal").map(str::trim).filter(|g| !g.is_empty());
    let state = text(a, "state");
    let mut out: Vec<String> = Vec::new();
    for g in reply["goals"].as_array().into_iter().flatten().filter(|g| goal.is_none_or(|id| g["id"] == id)) {
        let round = g["rounds"].as_array().and_then(|r| r.last()).and_then(|r| r["number"].as_u64()).unwrap_or(1);
        out.push(format!(
            "{} \"{}\" goal, {}, round {round}, {} of {} tickets done",
            g["id"].as_str().unwrap_or_default(),
            g["title"].as_str().unwrap_or_default(),
            g["state"].as_str().unwrap_or_default(),
            g["progress"]["done"],
            g["progress"]["total"]
        ));
    }
    let tickets = reply["tickets"].as_array().into_iter().flatten().filter(|t| t["deleted"] != true);
    for t in tickets.filter(|t| goal.is_none_or(|id| t["goal"] == id) && state.is_none_or(|s| t["state"] == s)) {
        let mut line = format!(
            "{} \"{}\" {}",
            t["id"].as_str().unwrap_or_default(),
            t["title"].as_str().unwrap_or_default(),
            t["state"].as_str().unwrap_or_default()
        );
        if let Some(g) = t["goal"].as_str() {
            line += &format!(", goal {g}");
        }
        if let Some(p) = t["parent"].as_str() {
            line += &format!(", under {p}");
        }
        if !joined(&t["waits"]).is_empty() {
            line += &format!(", waits {}", joined(&t["waits"]));
        }
        if !parts_of(&t["parts"]).is_empty() {
            line += &format!(", parts: {}", parts_of(&t["parts"]));
        }
        out.push(line);
    }
    if out.is_empty() {
        return if goal.is_some() || state.is_some() { "No ticket matches.".into() } else { "This project has no tickets yet.".into() };
    }
    out.join("\n")
}

/// `ticket_get`: the ticket or goal (its internal fields left out) and its last record lines.
fn one(reply: &Value) -> Value {
    let record = reply.get("goal").filter(|g| g.is_object()).or_else(|| reply.get("ticket")).cloned().unwrap_or(Value::Null);
    let mut out = match record {
        Value::Object(fields) => fields,
        _ => Map::new(),
    };
    for internal in ["schemaVersion", "uid", "revision", "wantsView", "deletedWith", "voidedFrom", "created", "updated"] {
        out.remove(internal);
    }
    let lines: Vec<Value> =
        reply["events"].as_array().map(Vec::as_slice).unwrap_or_default().iter().rev().take(RECORD_LINES).rev().map(line).collect();
    out.insert("record".into(), Value::Array(lines));
    Value::Object(out)
}

/// A record line as `ticket_get` shows it: when, who, what, and its text (capped).
fn line(event: &Value) -> Value {
    // A name that only repeats the account id (earlier builds wrote it so) is no name.
    let name = event["by"]["name"].as_str().filter(|n| !n.trim().is_empty() && Some(*n) != event["by"]["account"].as_str());
    let who = match (event["by"]["kind"].as_str().or(event["actor"].as_str()), name) {
        (Some("agent"), Some(name)) => format!("{name}'s Assistant"),
        (Some("agent"), None) => "the Assistant".into(),
        (Some("app"), _) => "Intcad".into(),
        (_, Some(name)) => name.to_string(),
        _ => "a person".into(),
    };
    let mut what = event["action"].as_str().unwrap_or_default().to_string();
    if let Some(to) = event["to"].as_str().or(event["goalTo"].as_str()) {
        what += &format!(" → {to}");
    }
    let mut out = json!({"at": event["at"], "by": who, "what": what});
    if let Some(note) = event["note"].as_str() {
        out["text"] = json!(note.chars().take(RECORD_NOTE).collect::<String>());
    }
    if event["attachments"].as_array().is_some_and(|a| !a.is_empty()) {
        out["files"] = event["attachments"].clone();
    }
    out
}
