//! Work Items commands: project folders, task branches, events, integration, delivery and undo.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::CommandSpec;
use crate::project::Project;
use crate::project::tickets::Host;
use crate::work_items::kinds::{
    self, Constraint, DecisionSpec, GoalSpec, RequirementSpec, RequirementState,
};
use crate::work_items::gate::{GateReport, RequirementVerdict};
use crate::work_items::{self, Actor, CreateDraft, GitError, Item, Link, StoreError, WorkItems};
use solidcraft_engine::params::{bad, str_};
use solidcraft_engine::{EngineError, Result, Session};

pub static COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("work_item.list", "Work Items", |s, host, p| list(s, host, p))
        .doc_only()
        .params("path?: a design or folder inside the project → items {id, kind, key, title, tips, divergent, errors}; no write"),
    CommandSpec::new("work_item.inspect", "Inspect a Work Item", |s, host, p| inspect(s, host, p))
        .doc_only()
        .params("id: the item's id; path?: a design or folder → item, typed members (or the malformed reason), events and every tip that claims the id; no write"),
    CommandSpec::new("work_item.create", "Create a Work Item", |s, host, p| create(s, host, p))
        .doc_only()
        .params("kind: goal | ticket | requirement | decision; title; key?; description?; links? [{rel,id}]; requirement? {constraint?, source?}; decision? {alternatives[]}; goal? {deliveryTarget}; path? → item, branch, commit. Typed members come only from these named parameters."),
    CommandSpec::new("work_item.comment", "Comment on a Work Item", |s, host, p| comment(s, host, p))
        .doc_only()
        .params("id; actor?: accepted but ignored, the signed-in account or agent is recorded; text; action?: a stable callback id; path? → commit, recorded, actor"),
    CommandSpec::new("work_item.edit", "Edit a Work Item", |s, host, p| edit(s, host, p))
        .doc_only()
        .params("id; title?; description?; links?; requirement? {constraint?, source?}; decision? {alternatives[]}; seen?: the tip the reviewer saw (an agent must supply it); why?; path? → item, ref, commit, recorded, skipped. A goal's deliveryTarget changes only through work_item.set_delivery_target."),
    CommandSpec::new("work_item.check", "Record a Check Report", |s, host, p| check(s, host, p))
        .doc_only()
        .params("item; actor?: accepted but ignored, the signed-in account or agent is recorded; inputs, or paths with revision? and requirements?; result: pass | miss | not_checked | manual; measured?; uncovered?; action?; path? → commit, recorded, actor, status: reported_unverified, reportedResult"),
    CommandSpec::new("work_item.confirm_requirement", "Confirm a Requirement", |s, host, p| confirm_requirement(s, host, p))
        .doc_only()
        .params("id; seen: the requirement tip the person reviewed; path? → requirement, carried, skipped. Only a person confirms."),
    CommandSpec::new("work_item.link_requirement", "Link a Requirement to a Goal", |s, host, p| link_requirement(s, host, p))
        .doc_only()
        .params("goal; requirement; seen: the goal tip the reviewer saw; path? → commit, recorded. A confirmed requirement's definition is carried at once."),
    CommandSpec::new("work_item.carry_requirement", "Carry a Confirmed Requirement", |s, host, p| carry_requirement(s, host, p))
        .doc_only()
        .params("goal; requirement; seen: the goal tip the reviewer saw; path? → commit, recorded"),
    CommandSpec::new("work_item.open_decision", "Open a Decision", |s, host, p| open_decision(s, host, p))
        .doc_only()
        .params("title; description?; resolves[]: goal, ticket or requirement ids; alternatives[] [{id,title,candidate?,review?,note}]; path? → item, branch, commit"),
    CommandSpec::new("work_item.choose_decision", "Choose in a Decision", |s, host, p| choose_decision(s, host, p))
        .doc_only()
        .params("id; seen: the decision tip the person reviewed; alternative; reason; waive? {candidate_tree, requirements[]}; path? → commit. Only a person chooses."),
    CommandSpec::new("work_item.set_delivery_target", "Set a Goal's Delivery Target", |s, host, p| set_delivery_target(s, host, p))
        .doc_only()
        .params("goal; seen: the goal tip the person reviewed; target: a local refs/heads branch outside task/ and work/; path? → commit. Only a person sets it."),
    CommandSpec::new("work_item.gate", "Evaluate the Evidence Gate", |s, host, p| gate(s, host, p))
        .doc_only()
        .params("goal; review?: a frozen review; candidate?: an exact commit; with neither, the goal's task tip; path? → candidate, requirements [{id, verdict, decision?, reason?, check?}], notes, blockers, current, satisfied, unintegratedTickets, openDecisions, unreadableItems; no write"),
    CommandSpec::new("work_item.open_decisions", "List Open Decisions", |s, host, p| open_decisions(s, host, p))
        .doc_only()
        .params("ids[]: goal, ticket or requirement ids; path? → decisions [{id, ref, tip, item, error}]; no write"),
    CommandSpec::new("work_item.close_goal", "Close a Goal on Evidence", |s, host, p| close_goal(s, host, p))
        .doc_only()
        .params("goal; review: the frozen delivery review; path? → commit, report, reasons. An agent needs a satisfied gate and a confirmed requirement."),
    CommandSpec::new("work_item.deliver_goal", "Deliver a Goal on Evidence", |s, host, p| deliver_goal(s, host, p))
        .doc_only()
        .params("goal; review: the frozen delivery review; expectedTarget: the target tip the reviewer saw; path? → commit, tree, receipt, candidate, actor, decision"),
    CommandSpec::new("work_item.measure_volume", "Recompute a Candidate Volume Limit", |s, host, p| measure_volume(s, host, p))
        .doc_only()
        .params("item; candidate: exact commit id; requirement; path? → check, evidenceCommit, eventPath, provenance. Locally recomputes one self-contained box."),
    CommandSpec::new("work_item.verify_volume", "Recheck Stored Volume Evidence", |s, host, p| verify_volume(s, host, p))
        .doc_only()
        .params("item; current and evidence: exact commit IDs; event; requirement; path? → status, check or reasons. Read-only."),
    CommandSpec::new("work_item.init_preview", "Preview Work Items Initialization", |s, host, p| init_preview(s, host, p))
        .doc_only()
        .params("path?; additionalPaths? → createRepository, createBaseline, baselineFiles, pending, exclusions, confirmation; writes nothing"),
    CommandSpec::new("work_item.init", "Initialize Work Items", |s, host, p| init(s, host, p))
        .doc_only()
        .params("path?; additionalPaths?; confirmation from work_item.init_preview → commit; creates only the reviewed baseline"),
    CommandSpec::new("work_item.migrate_preview", "Preview the Legacy Ticket Import", |s, host, p| migrate_preview(s, host, p))
        .doc_only()
        .params("path? → targetRef, baseline, confirmation, schemaVersions, counts, refs, unresolved links, missing attachments, estimatedBytes; read-only"),
    CommandSpec::new("work_item.migrate", "Import the Legacy Ticket Store", |s, host, p| migrate(s, host, p))
        .doc_only()
        .params("confirmation from work_item.migrate_preview; path? → import, receipt, items, events, requirements, refs, unresolved, missingAttachments, rerun. Only a person imports."),
    CommandSpec::new("work_item.integrate", "Integrate a Contribution", |s, host, p| integrate(s, host, p))
        .doc_only()
        .params("source + target, or integrationId; item? (set at start for task publication or delivery); resolutions?: [{path, choice: current | incoming | third, text?}]; path? → candidate, review and expectedTarget, or conflicts and integrationId"),
    CommandSpec::new("work_item.integrate_cancel", "Cancel a Pending Integration", |s, host, p| integrate_cancel(s, host, p))
        .doc_only()
        .params("integrationId; path? → cancelled"),
    CommandSpec::new("work_item.integrate_publish", "Record a Contribution on Its Task", |s, host, p| integrate_publish(s, host, p))
        .doc_only()
        .params("item; review; expectedTarget; path? → ref, previous, commit, tree, recorded"),
    CommandSpec::new("work_item.deliver", "Deliver a Candidate", |s, host, p| deliver(s, host, p))
        .doc_only()
        .params("review; item; source; target; expectedTarget; candidate; actor?: accepted but ignored, the signed-in person is recorded; decision: approved; path? → commit, receipt, candidate, actor. Only a person uses the legacy delivery; an agent delivers a goal through deliver_goal."),
    CommandSpec::new("work_item.history", "Delivery History", |s, host, p| history(s, host, p))
        .doc_only()
        .params("item; ref? (default: the current branch); path? → receipts"),
    CommandSpec::new("work_item.revert", "Undo a Delivery or Merge", |s, host, p| revert(s, host, p))
        .doc_only()
        .params("ref; commit; mainline?: the parent to keep for a merge; path? → commit. Only a person undoes a delivery."),
    CommandSpec::new("work_item.restore", "Restore Selected Paths", |s, host, p| restore(s, host, p))
        .doc_only()
        .params("ref; revision; paths; message; path? → commit, recorded. Only a person restores paths."),
    CommandSpec::new("work_item.fetch", "Fetch Named Branches", |s, host, p| fetch(s, host, p))
        .doc_only()
        .params("remote; path? → lines from git fetch of task/* and work/*"),
    CommandSpec::new("work_item.publish", "Publish Named Branches", |s, host, p| publish(s, host, p))
        .doc_only()
        .params("remote; refspecs: explicit source:destination pairs; dryRun?: preview only; path? → pushed, rejected, messages. Only a person publishes."),
    CommandSpec::new("work_item.commit", "Record a Project Action", |s, host, p| commit(s, host, p))
        .doc_only()
        .params("message; changes: [{path, text?} | {path, delete:true}]; path? → commit, tree, paths, recorded. One writer, one verified commit; an unchanged tree records nothing. An agent cannot write any path under .intcad/."),
    CommandSpec::new("work_item.recover", "Recover an Unfinished Action", |s, host, p| recover(s, host, p))
        .doc_only()
        .params("path? → recovered [{action, outcome, directory?, paths?}]; saved_not_recorded lists paths, a manual recovery names its preserved directory, and ambiguous files are never overwritten"),
];

fn root(s: &Session, host: &Host, p: &Value, command: &str) -> Result<PathBuf> {
    if !host.enabled {
        return Err(bad(command, "Work Items are switched off in this app (the part_tickets preference; for intcad-cli, set SOLIDCRAFT_PART_TICKETS=1)"));
    }
    let start = str_(p, "path")
        .map(str::to_string)
        .or_else(|| s.path.clone());
    let start = start.ok_or_else(|| {
        bad(
            command,
            "the open design is not saved in a project; give `path` to a design or project folder",
        )
    })?;
    Project::locate(Path::new(&start))
        .ok_or_else(|| bad(command, format!("`{start}` is not inside a project")))
}

fn reply(value: Value, _command: &str) -> Result<Value> {
    Ok(value)
}

/// The actor this host records: an agent when `host.agent` names one, else the signed-in person.
fn actor_for(host: &Host, command: &str) -> Result<Actor> {
    work_items::actor::actor(host).map_err(|reason| bad(command, reason))
}

/// Refuse any parameter this command does not define, the same way `measure_volume` does.
fn only(p: &Value, command: &str, allowed: &[&str]) -> Result<()> {
    let values = p
        .as_object()
        .ok_or_else(|| bad(command, "expected an object"))?;
    if let Some(key) = values
        .keys()
        .find(|key| !allowed.contains(&key.as_str()))
    {
        return Err(bad(command, format!("`{key}` is not a {command} parameter")));
    }
    Ok(())
}

/// The named typed members `create` and `edit` accept for a requirement.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RequirementInput {
    #[serde(default)]
    constraint: Option<ConstraintInput>,
    #[serde(default)]
    source: Option<kinds::Source>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConstraintInput {
    #[serde(default)]
    volume_limit: Option<VolumeLimitInput>,
    #[serde(default)]
    envelope: Option<EnvelopeInput>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VolumeLimitInput {
    path: String,
    max_mm3: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EnvelopeInput {
    path: String,
    max_mm: [f64; 3],
}

impl ConstraintInput {
    fn read(self, command: &str) -> Result<Constraint> {
        match (self.volume_limit, self.envelope) {
            (Some(limit), None) => Ok(Constraint::VolumeLimit {
                path: limit.path,
                max_mm3: limit.max_mm3,
            }),
            (None, Some(envelope)) => Ok(Constraint::Envelope {
                path: envelope.path,
                max_mm: envelope.max_mm,
            }),
            (None, None) => Ok(Constraint::Manual),
            (Some(_), Some(_)) => Err(bad(
                command,
                "`requirement`: `constraint` names both `volume_limit` and `envelope`; use one",
            )),
        }
    }
}

/// The named typed members `create` and `edit` accept for a decision.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct DecisionInput {
    #[serde(default)]
    alternatives: Vec<kinds::Alternative>,
}

/// The named typed members `create` and `edit` accept for a goal.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct GoalInput {
    #[serde(default)]
    delivery_target: Option<String>,
    design_path: Option<String>,
}

fn optional<T: DeserializeOwned + Default>(p: &Value, name: &str, command: &str) -> Result<T> {
    match p.get(name) {
        None | Some(Value::Null) => Ok(T::default()),
        Some(value) => serde_json::from_value(value.clone())
            .map_err(|error| bad(command, format!("`{name}`: {error}"))),
    }
}

/// Build one kind's typed members, then read them back so an invalid value is refused before
/// the store sees it.
fn typed_extra(
    kind: &str,
    command: &str,
    build: impl FnOnce(&mut Item),
) -> Result<Map<String, Value>> {
    let mut item = Item::new(String::new(), kind, String::new());
    build(&mut item);
    validate_typed(&item, command)
        .map_err(|error| bad(command, format!("`{kind}`: {error}")))?;
    Ok(item.extra)
}

fn validate_typed(item: &Item, command: &str) -> Result<()> {
    let bytes = work_items::format::item_bytes(item)
        .map_err(|error| bad(command, error.to_string()))?;
    let checked = match item.kind.as_str() {
        "requirement" => kinds::requirement(&bytes).map(|_| ()),
        "decision" => kinds::decision(&bytes).map(|_| ()),
        "goal" => kinds::goal(&bytes).map(|_| ()),
        _ => return Ok(()),
    };
    checked.map_err(|error| bad(command, error.to_string()))?;
    Ok(())
}

/// The typed members a new item carries; only the item's own named parameter is read.
fn create_typed(p: &Value, kind: &str, actor: &Actor, command: &str) -> Result<Map<String, Value>> {
    for name in ["requirement", "decision", "goal"] {
        if kind != name && p.get(name).is_some() {
            return Err(bad(command, format!("`{name}` only applies to a `{name}` item")));
        }
    }
    match kind {
        "requirement" => {
            let input: RequirementInput = optional(p, "requirement", command)?;
            let spec = RequirementSpec {
                state: if actor.is_agent() {
                    RequirementState::Pending
                } else {
                    RequirementState::Confirmed
                },
                constraint: input
                    .constraint
                    .map(|constraint| constraint.read(command))
                    .transpose()?
                    .unwrap_or(Constraint::Manual),
                source: input.source,
                proposed_by: Some(actor.label()),
                confirmed_by: (!actor.is_agent()).then(|| actor.account.clone()),
            };
            typed_extra("requirement", command, |item| {
                kinds::set_requirement(item, &spec)
            })
        }
        "decision" => {
            let input: DecisionInput = optional(p, "decision", command)?;
            if input.alternatives.is_empty() {
                return Err(bad(command, "`decision`: a decision needs at least one alternative"));
            }
            let spec = DecisionSpec {
                alternatives: input.alternatives,
                choice: None,
            };
            typed_extra("decision", command, |item| kinds::set_decision(item, &spec))
        }
        "goal" => {
            let input: GoalInput = optional(p, "goal", command)?;
            let spec = GoalSpec {
                delivery_target: input.delivery_target,
                design_path: input.design_path,
                removed_requirements: Vec::new(),
            };
            typed_extra("goal", command, |item| kinds::set_goal(item, &spec))
        }
        _ => Ok(Map::new()),
    }
}

/// Replace an existing item's typed members from the same named parameters `create` accepts.
fn edit_typed(item: &mut Item, p: &Value, command: &str) -> Result<()> {
    match item.kind.as_str() {
        "requirement" if p.get("requirement").is_some() => {
            let input: RequirementInput = optional(p, "requirement", command)?;
            let bytes = work_items::format::item_bytes(item)
                .map_err(|error| bad(command, error.to_string()))?;
            let mut spec = kinds::requirement(&bytes)
                .map_err(|error| bad(command, error.to_string()))?;
            spec.constraint = input
                .constraint
                .map(|constraint| constraint.read(command))
                .transpose()?
                .unwrap_or(Constraint::Manual);
            spec.source = input.source;
            kinds::set_requirement(item, &spec);
        }
        "decision" if p.get("decision").is_some() => {
            let input: DecisionInput = optional(p, "decision", command)?;
            if input.alternatives.is_empty() {
                return Err(bad(command, "`decision`: a decision needs at least one alternative"));
            }
            let bytes = work_items::format::item_bytes(item)
                .map_err(|error| bad(command, error.to_string()))?;
            let mut spec =
                kinds::decision(&bytes).map_err(|error| bad(command, error.to_string()))?;
            spec.alternatives = input.alternatives;
            kinds::set_decision(item, &spec);
        }
        _ => {}
    }
    validate_typed(item, command)
}

fn commit_json(commit: &work_items::store::Commit) -> Value {
    json!({
        "ref": commit.ref_name,
        "commit": commit.commit,
        "tree": commit.tree,
        "recorded": commit.recorded,
    })
}

/// The actor already recorded on one event path. An action id that replays must keep the
/// original event's attribution; an unreadable record is an explicit refusal, never a fallback
/// to the caller.
fn recorded_event_actor(
    root: &Path,
    item: &str,
    event_id: &str,
    commit: &str,
) -> std::result::Result<String, String> {
    let git = work_items::Git::open(root).map_err(|error| error.to_string())?;
    let bytes = git
        .blob(commit, &Item::event_path(item, event_id))
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "the recorded action event is missing".to_string())?;
    let event = work_items::format::parse_event(&bytes)
        .map_err(|error| format!("the recorded action event cannot be read: {error}"))?;
    Ok(event.actor)
}

/// The typed view of one item, or the reason its typed members cannot be read.
/// The typed member view and, when it does not parse, the reason. Shared with the window's
/// inspect so both routes refuse the same malformed definition.
pub fn typed_view(item: &Item, bytes: &[u8]) -> (Value, Option<String>) {
    match item.kind.as_str() {
        "requirement" => match kinds::requirement(bytes) {
            Ok(spec) => {
                let constraint = match &spec.constraint {
                    Constraint::VolumeLimit { path, max_mm3 } => {
                        json!({"volumeLimit": {"path": path, "maxMm3": max_mm3}})
                    }
                    Constraint::Envelope { path, max_mm } => {
                        json!({"envelope": {"path": path, "maxMm": max_mm}})
                    }
                    Constraint::Manual => json!("manual"),
                };
                (
                    json!({
                        "kind": "requirement",
                        "state": spec.state,
                        "constraint": constraint,
                        "source": spec.source,
                        "proposedBy": spec.proposed_by,
                        "confirmedBy": spec.confirmed_by,
                    }),
                    None,
                )
            }
            Err(error) => (Value::Null, Some(error.to_string())),
        },
        "decision" => match kinds::decision(bytes) {
            Ok(spec) => (
                json!({
                    "kind": "decision",
                    "alternatives": spec.alternatives,
                    "choice": spec.choice.as_ref().map(choice_view),
                }),
                None,
            ),
            Err(error) => (Value::Null, Some(error.to_string())),
        },
        "goal" => match kinds::goal(bytes) {
            Ok(spec) => (
                json!({"kind": "goal", "deliveryTarget": spec.delivery_target}),
                None,
            ),
            Err(error) => (Value::Null, Some(error.to_string())),
        },
        _ => (Value::Null, None),
    }
}

fn choice_view(choice: &kinds::Choice) -> Value {
    json!({
        "alternative": choice.alternative,
        "by": choice.by,
        "reason": choice.reason,
        "waiver": choice.waiver.as_ref().map(|waiver| json!({
            "candidateTree": waiver.candidate_tree,
            "requirements": waiver.requirements,
        })),
    })
}

fn requirement_view(report: &GateReport) -> Vec<Value> {
    report
        .requirements
        .iter()
        .map(|(id, verdict, check)| {
            let (name, decision, reason) = match verdict {
                RequirementVerdict::Pass => ("pass", None, None),
                RequirementVerdict::Waived { decision } => {
                    ("waived", Some(decision.clone()), None)
                }
                RequirementVerdict::Miss => ("miss", None, None),
                RequirementVerdict::Uncovered(text) => ("uncovered", None, Some(text.clone())),
                RequirementVerdict::Pending => ("pending", None, None),
                RequirementVerdict::NotInCandidate => ("not_in_candidate", None, None),
                RequirementVerdict::MissingTaskBranch => ("missing_task_branch", None, None),
                RequirementVerdict::Malformed(text) => ("malformed", None, Some(text.clone())),
                RequirementVerdict::NeedsCarry => ("needsCarry", None, None),
            };
            let mut object = json!({"id": id, "verdict": name});
            if let Some(decision) = decision {
                object["decision"] = json!(decision);
            }
            if let Some(reason) = reason {
                object["reason"] = json!(reason);
            }
            if let Some(check) = check {
                object["check"] = serde_json::to_value(check).unwrap_or(Value::Null);
            }
            object
        })
        .collect()
}

/// The command-facing gate report. Named requirement fields, notes, blockers and currentness
/// are authoritative; `reasons` keeps the old flat blocker list for existing callers.
fn report_view(report: &GateReport) -> Value {
    json!({
        "candidate": report.candidate,
        "candidateTree": report.candidate_tree,
        "requirements": requirement_view(report),
        "unintegratedTickets": report.unintegrated_tickets,
        "openDecisions": report.open_decisions,
        "unreadableItems": report.unreadable_items,
        "confirmedRequirements": report.confirmed_requirements,
        "notes": report.notes(),
        "blockers": report.blocking_reasons(),
        "current": report.current,
        "satisfied": report.satisfied,
        "reasons": report.blocking_reasons(),
    })
}

fn list(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    let root = root(s, host, p, "work_item.list")?;
    let store = WorkItems::open(&root).map_err(|error| bad("work_item.list", error.to_string()))?;
    let items: Vec<Value> = store
        .discover()
        .map_err(|error| bad("work_item.list", error.to_string()))?
        .into_iter()
        .map(|discovery| {
            let definition = discovery.found.iter().find_map(|found| found.item.as_ref());
            json!({
                "id": discovery.id,
                "kind": definition.map(|item| item.kind.clone()),
                "key": definition.and_then(|item| item.key.clone()),
                "title": definition.map(|item| item.title.clone()),
                "tips": discovery.tips(),
                "divergent": discovery.divergent(),
                "errors": discovery.errors(),
                "locations": discovery.found.iter().map(|found| json!({"ref": found.ref_name, "tip": found.tip, "error": found.error})).collect::<Vec<_>>(),
            })
        })
        .collect();
    reply(
        json!({ "root": root.display().to_string(), "items": items, "git": store.git().version().to_string() }),
        "work_item.list",
    )
}

fn inspect(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    let root = root(s, host, p, "work_item.inspect")?;
    let id = str_(p, "id").ok_or_else(|| bad("work_item.inspect", "missing `id`"))?;
    let store =
        WorkItems::open_evidence_read(&root).map_err(|error| bad("work_item.inspect", error.to_string()))?;
    let found = store
        .load(id)
        .map_err(|error| bad("work_item.inspect", error.to_string()))?;
    let mut events = store
        .events_at(id, &found.tip)
        .map_err(|error| bad("work_item.inspect", error.to_string()))?;
    for event in &mut events {
        work_items::check::label_git_check(event);
    }
    let discoveries = store
        .discover()
        .map_err(|error| bad("work_item.inspect", error.to_string()))?;
    let tips: Vec<Value> = discoveries
        .into_iter()
        .find(|discovery| discovery.id == id)
        .map(|discovery| {
            discovery
                .found
                .iter()
                .map(|found| json!({"ref": found.ref_name, "tip": found.tip, "error": found.error}))
                .collect()
        })
        .unwrap_or_default();
    let bytes = store
        .git()
        .blob(&found.tip, &Item::path(id))
        .map_err(|error| bad("work_item.inspect", error.to_string()))?
        .ok_or_else(|| bad("work_item.inspect", "the definition could not be read"))?;
    let Some(item) = found.item else {
        return Err(bad("work_item.inspect", "the definition could not be read"));
    };
    let (typed, malformed) = typed_view(&item, &bytes);
    let mut value = json!({
        "item": item,
        "typed": typed,
        "events": events,
        "tips": tips,
    });
    if let Some(reason) = malformed {
        value["malformed"] = json!(reason);
    }
    reply(value, "work_item.inspect")
}

fn create(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    create_in_scope(s, host, p, None, None)
}

/// The field a parameter refusal names: the first backticked identifier in the project's own
/// message, falling back to `params` for a refusal that names no field.
fn parameter_field(error: &EngineError) -> String {
    let EngineError::BadParams { msg, .. } = error else {
        return "params".into();
    };
    let Some(start) = msg.find('`') else { return "params".into() };
    let rest = &msg[start + 1..];
    let Some(end) = rest.find('`') else { return "params".into() };
    let field = &rest[..end];
    if field.is_empty() { "params".into() } else { field.to_string() }
}

/// Why a create's own parameters cannot be used. Both are decided before the store is opened.
enum DraftRefusal {
    /// A `parent` link names something other than the goal the bound window supplies.
    ForeignParent,
    Invalid { field: String, error: EngineError },
}

impl From<EngineError> for DraftRefusal {
    fn from(error: EngineError) -> Self {
        let field = parameter_field(&error);
        Self::Invalid { field, error }
    }
}

const CREATE: &str = "work_item.create";

/// Everything `create` decides from its parameters alone: who acts and what would be recorded.
/// It reads no project and writes nothing, so a refusal here is a refusal before any write.
///
/// Under a bound window the enclosing goal is the window's to supply. A `parent` link that
/// names exactly that goal says nothing new and is folded into the one link the window adds;
/// a `parent` link that names anything else is refused.
fn create_draft(
    host: &Host, p: &Value, enclosing: Option<&str>,
) -> std::result::Result<(Actor, CreateDraft), DraftRefusal> {
    const ID: &str = CREATE;
    only(
        p,
        ID,
        &[
            "kind",
            "title",
            "key",
            "description",
            "links",
            "requirement",
            "decision",
            "goal",
            "path",
        ],
    )?;
    let kind = str_(p, "kind")
        .ok_or_else(|| bad(ID, "missing `kind`"))?
        .to_string();
    if !matches!(kind.as_str(), "goal" | "ticket" | "requirement" | "decision") {
        return Err(bad(
            ID,
            format!("`kind`: `{kind}` is not a Work Item kind; use goal, ticket, requirement or decision"),
        )
        .into());
    }
    let actor = actor_for(host, ID)?;
    let extra = create_typed(p, &kind, &actor, ID)?;
    let mut links = parse_links_for(p, ID)?;
    if let Some(enclosing) = enclosing.filter(|_| matches!(kind.as_str(), "ticket" | "goal")) {
        if links.iter().any(|link| link.rel == "parent" && link.id != enclosing) {
            return Err(DraftRefusal::ForeignParent);
        }
        links.retain(|link| link.rel != "parent");
        links.push(Link { rel: "parent".into(), id: enclosing.to_owned(), extra: Map::new() });
    }
    let draft = CreateDraft {
        kind,
        title: str_(p, "title")
            .ok_or_else(|| bad(ID, "missing `title`"))?
            .to_string(),
        key: str_(p, "key").map(str::to_string),
        description: str_(p, "description").unwrap_or_default().to_string(),
        links,
        extra,
    };
    Ok((actor, draft))
}

/// Whether a bound window's create would be refused for its own parameters, before the project
/// is opened and before any write could start. `None` when the parameters are usable, and also
/// when the refusal would not be about them (no signed-in actor): that stays with the command.
pub(super) fn window_create_refusal(host: &Host, p: &Value, enclosing: &str) -> Option<super::WindowCreateRefusal> {
    work_items::actor::actor(host).ok()?;
    match create_draft(host, p, Some(enclosing)) {
        Ok(_) => None,
        Err(DraftRefusal::ForeignParent) => Some(super::WindowCreateRefusal::ParentNotBoundGoal {
            field: "links".into(),
        }),
        Err(DraftRefusal::Invalid { field, .. }) => {
            Some(super::WindowCreateRefusal::Invalid { field })
        }
    }
}

pub(super) fn create_in_scope(
    s: &Session, host: &Host, p: &Value, enclosing: Option<&str>, destination: Option<&str>,
) -> Result<Value> {
    const ID: &str = CREATE;
    let root = root(s, host, p, ID)?;
    let (actor, draft) = create_draft(host, p, enclosing).map_err(|refusal| match refusal {
        DraftRefusal::ForeignParent => bad(
            ID,
            "the bound window supplies the enclosing goal; a `parent` link may name only that goal",
        ),
        DraftRefusal::Invalid { error, .. } => error,
    })?;
    let store = WorkItems::open(&root).map_err(|error| bad(ID, error.to_string()))?;
    #[cfg(any(test, feature = "test-support"))]
    work_items::store::test_hooks::before_create();
    let created = match enclosing.filter(|_| draft.kind == "goal") {
        Some(enclosing) => store.create_phase_goal(&actor, draft, enclosing,
            destination.ok_or_else(|| bad(ID, "review the enclosing goal's destination first"))?),
        None => store.create_as(&actor, draft),
    }.map_err(|error| match error {
        StoreError::Conflict { .. } if destination.is_some() => EngineError::Refused {
            cmd: ID.into(), reason: "the enclosing goal's destination changed".into(),
        },
        error => bad(ID, error.to_string()),
    })?;
    reply(
        json!({"item": created.item, "branch": created.branch, "commit": created.commit, "tree": created.tree, "actor": actor.label()}),
        ID,
    )
}

fn parse_links_for(p: &Value, command: &str) -> Result<Vec<Link>> {
    let mut links = Vec::new();
    if let Some(entries) = p.get("links").and_then(Value::as_array) {
        for entry in entries {
            if let Some(key) = entry
                .as_object()
                .and_then(|object| object.keys().find(|key| !matches!(key.as_str(), "rel" | "id")))
            {
                return Err(bad(command, format!("`links`: `{key}` is not a link field; use only `rel` and `id`")));
            }
            let rel = entry
                .get("rel")
                .and_then(Value::as_str)
                .ok_or_else(|| bad(command, "`links`: each link needs `rel`"))?;
            let id = entry
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| bad(command, "`links`: each link needs `id`"))?;
            links.push(Link {
                rel: rel.into(),
                id: id.into(),
                extra: serde_json::Map::new(),
            });
        }
    }
    Ok(links)
}

fn comment(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    comment_in_scope(s, host, p)
}

pub(super) fn comment_in_scope(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.comment";
    let root = root(s, host, p, ID)?;
    only(p, ID, &["id", "actor", "text", "action", "path"])?;
    let actor = actor_for(host, ID)?;
    let id = str_(p, "id").ok_or_else(|| bad(ID, "missing `id`"))?;
    let text = str_(p, "text").ok_or_else(|| bad(ID, "missing `text`"))?;
    let action = str_(p, "action");
    let store = WorkItems::open(&root).map_err(|error| bad(ID, error.to_string()))?;
    let commit = store
        .comment(id, &actor, text, action)
        .map_err(|error| bad(ID, error.to_string()))?;
    let label = if commit.recorded {
        actor.label()
    } else {
        let action = action.ok_or_else(|| {
            bad(ID, "the recorded action event has no action id")
        })?;
        recorded_event_actor(&root, id, action, &commit.commit)
            .map_err(|reason| bad(ID, reason))?
    };
    reply(
        json!({"ref": commit.ref_name, "commit": commit.commit, "tree": commit.tree, "recorded": commit.recorded, "actor": label}),
        ID,
    )
}

fn edit(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    edit_in_scope(s, host, p, false)
}

pub(super) fn edit_in_scope(s: &Session, host: &Host, p: &Value, protect: bool) -> Result<Value> {
    const ID: &str = "work_item.edit";
    let root = root(s, host, p, ID)?;
    only(
        p,
        ID,
        &[
            "id",
            "title",
            "description",
            "links",
            "requirement",
            "decision",
            "seen",
            "why",
            "path",
        ],
    )?;
    let id = str_(p, "id").ok_or_else(|| bad(ID, "missing `id`"))?;
    let actor = actor_for(host, ID)?;
    let store = WorkItems::open(&root).map_err(|error| bad(ID, error.to_string()))?;
    let found = store
        .load(id)
        .map_err(|error| bad(ID, error.to_string()))?;
    let loaded_tip = found.tip.clone();
    let mut item = found
        .item
        .ok_or_else(|| bad(ID, "the definition could not be read"))?;
    let person_required = || EngineError::Refused {
        cmd: ID.into(), reason: "a person must decide in the Tickets panel".into(),
    };
    if protect && actor.is_agent() && item.kind == "requirement" {
        let bytes = work_items::format::item_bytes(&item).map_err(|error| bad(ID, error.to_string()))?;
        let spec = kinds::requirement(&bytes).map_err(|error| bad(ID, error.to_string()))?;
        if spec.state == RequirementState::Confirmed {
            return Err(person_required());
        }
    }
    #[cfg(any(test, feature = "test-support"))]
    work_items::store::test_hooks::before_edit_load();
    for name in ["requirement", "decision"] {
        if item.kind != name && p.get(name).is_some() {
            return Err(bad(ID, format!("`{name}` only applies to a `{name}` item")));
        }
    }
    edit_typed(&mut item, p, ID)?;
    if let Some(title) = str_(p, "title") {
        item.title = title.to_string();
    }
    if let Some(description) = str_(p, "description") {
        item.description = description.to_string();
    }
    if p.get("links").is_some() {
        let links = parse_links_for(p, ID)?;
        if protect && actor.is_agent() {
            let resolves = |links: &[Link]| links.iter().filter(|link| link.rel == "resolves").cloned().collect::<Vec<_>>();
            let drops_constraint = item.links.iter().any(|link|
                matches!(link.rel.as_str(), "parent" | "requires") && !links.contains(link));
            if resolves(&item.links) != resolves(&links) || drops_constraint {
                return Err(person_required());
            }
        }
        item.links = links;
    }
    let seen = match str_(p, "seen") {
        Some(seen) => seen,
        None if actor.is_agent() => {
            return Err(bad(ID, "an agent edit needs the revision it read"));
        }
        None => &loaded_tip,
    };
    if protect && seen != loaded_tip {
        return Err(bad(ID, "the definition changed before this edit"));
    }
    let why = str_(p, "why");
    let edited = store
        .edit_as(&actor, &item, Some(seen), why)
        .map_err(|error| bad(ID, error.to_string()))?;
    let skipped: Vec<Value> = edited
        .skipped
        .iter()
        .map(|(id, reason)| json!({"id": id, "reason": reason}))
        .collect();
    reply(
        json!({"item": item, "ref": edited.ref_name, "commit": edited.commit.commit, "tree": edited.commit.tree, "recorded": edited.recorded, "skipped": skipped}),
        ID,
    )
}

fn init_preview(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    let root = root(s, host, p, "work_item.init_preview")?;
    let plan = WorkItems::plan_init_with_paths(&root, &init_paths(p, "work_item.init_preview")?)
        .map_err(|error| init_error("work_item.init_preview", error))?;
    let confirmation = plan.confirmation().map_err(|error| bad("work_item.init_preview", error.to_string()))?;
    reply(json!({
        "root": plan.root.display().to_string(), "createRepository": plan.create_repository,
        "createBaseline": plan.create_baseline, "trackedFiles": plan.tracked_files,
        "pending": plan.pending, "exclusions": plan.exclusions, "baselineFiles": plan.baseline_files,
        "targetRef": plan.target_ref, "confirmation": confirmation
    }), "work_item.init_preview")
}

fn init(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    let root = root(s, host, p, "work_item.init")?;
    let expected = str_(p, "confirmation").ok_or_else(|| bad("work_item.init", "review work_item.init_preview first and supply its confirmation"))?;
    let plan = WorkItems::plan_init_with_paths(&root, &init_paths(p, "work_item.init")?)
        .map_err(|error| init_error("work_item.init", error))?;
    let actual = plan.confirmation().map_err(|error| bad("work_item.init", error.to_string()))?;
    if expected != actual {
        return Err(bad("work_item.init", "the preview no longer matches; review a new initialization plan"));
    }
    let store = WorkItems::apply_init(&plan).map_err(|error| init_error("work_item.init", error))?;
    let commit = store.git().resolve("HEAD").map_err(|error| bad("work_item.init", error.to_string()))?;
    reply(json!({"root": root.display().to_string(), "createRepository": plan.create_repository, "commit": commit}), "work_item.init")
}

fn init_error(cmd: &str, error: StoreError) -> EngineError {
    if matches!(error, StoreError::Git(GitError::TooOld { .. })) {
        return EngineError::Refused {
            cmd: cmd.into(),
            reason: format!("{error}. Install a newer version of Git, then restart IntCAD."),
        };
    }
    bad(cmd, error.to_string())
}

fn init_paths(p: &Value, command: &str) -> Result<Vec<String>> {
    let Some(paths) = p.get("additionalPaths") else {
        return Ok(Vec::new());
    };
    paths.as_array().ok_or_else(|| bad(command, "additionalPaths must be an array"))?.iter()
        .map(|path| path.as_str().map(str::to_string).ok_or_else(|| bad(command, "each additional path must be text")))
        .collect()
}

fn measure_volume(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.measure_volume";
    let root = root(s, host, p, ID)?;
    let values = p.as_object().ok_or_else(|| bad(ID, "expected an object"))?;
    if let Some(key) = values.keys().find(|key| !matches!(key.as_str(), "item" | "candidate" | "requirement" | "path")) {
        return Err(bad(ID, format!("`{key}` is not a measurement input; the Engine computes the result")));
    }
    let actor = actor_for(host, ID)?;
    let text = |name| str_(p, name).ok_or_else(|| bad(ID, format!("`{name}` is required and must be text")));
    let run = work_items::check::measure_volume(&root, &actor, text("candidate")?, text("item")?, text("requirement")?)
        .map_err(|error| bad(ID, error.to_string()))?;
    reply(json!({
        "check": run.check, "evidenceCommit": run.evidence_commit,
        "eventPath": run.event_path, "provenance": "locally_recomputed",
    }), ID)
}

fn verify_volume(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.verify_volume";
    let root = root(s, host, p, ID)?;
    let text = |name| str_(p, name).ok_or_else(|| bad(ID, format!("`{name}` is required and must be text")));
    let result = work_items::check::verify_volume(
        &root, text("current")?, text("evidence")?, text("item")?, text("event")?, text("requirement")?,
    ).map_err(|error| bad(ID, error.to_string()))?;
    reply(serde_json::to_value(result).map_err(|error| bad(ID, error.to_string()))?, ID)
}

fn check(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    check_in_scope(s, host, p)
}

/// Where a check's inputs come from: reported by the caller, or pinned from the repository.
enum CheckSource {
    Reported(work_items::Inputs),
    Pinned { revision: String, paths: Vec<String>, requirements: Vec<String> },
}

/// Why a check's own parameters cannot be used. Both are decided before the store is opened.
enum CheckRefusal {
    /// Reported `inputs` together with repository `paths` or `requirements`.
    InputsAndFiles,
    Invalid { field: String, error: EngineError },
}

impl From<EngineError> for CheckRefusal {
    fn from(error: EngineError) -> Self {
        let field = parameter_field(&error);
        Self::Invalid { field, error }
    }
}

const CHECK: &str = "work_item.check";

/// Everything `check` decides from its parameters alone: the item, where its inputs come from
/// and the reported result. It reads no project and writes nothing, so a refusal here is a
/// refusal before any write.
fn check_draft(p: &Value) -> std::result::Result<(&str, CheckSource, work_items::CheckResult), CheckRefusal> {
    const ID: &str = CHECK;
    only(
        p,
        ID,
        &[
            "item",
            "actor",
            "inputs",
            "paths",
            "revision",
            "requirements",
            "selection",
            "method",
            "version",
            "units",
            "measured",
            "uncovered",
            "result",
            "action",
            "path",
        ],
    )?;
    let item = str_(p, "item").ok_or_else(|| bad(ID, "missing `item`"))?;
    let source = match (p.get("inputs"), p.get("paths")) {
        (Some(inputs), None) if p.get("requirements").is_none() => CheckSource::Reported(
            serde_json::from_value::<work_items::Inputs>(inputs.clone())
                .map_err(|error| bad(ID, format!("`inputs`: {error}")))?,
        ),
        (Some(_), _) => return Err(CheckRefusal::InputsAndFiles),
        (None, Some(paths)) => {
            let revision = match p.get("revision") {
                Some(value) => value.as_str().ok_or_else(|| bad(ID, "`revision` must be text"))?,
                None => "HEAD",
            };
            let strings = |name: &str, value: &Value| -> Result<Vec<String>> {
                value.as_array().ok_or_else(|| bad(ID, format!("`{name}` must be an array of text values")))?
                    .iter().map(|value| value.as_str().map(str::to_string)
                        .ok_or_else(|| bad(ID, format!("each entry in `{name}` must be text")))).collect()
            };
            let paths = strings("paths", paths)?;
            if paths.is_empty() {
                return Err(bad(ID, "`paths` names no file to pin").into());
            }
            let requirements = p.get("requirements").map(|value| strings("requirements", value))
                .transpose()?.unwrap_or_default();
            CheckSource::Pinned { revision: revision.to_string(), paths, requirements }
        }
        (None, None) => return Err(bad(ID, "missing `inputs` or `paths`").into()),
    };
    let result = serde_json::from_value(p.get("result").cloned().unwrap_or(Value::Null))
        .map_err(|error| bad(ID, format!("`result`: {error}")))?;
    Ok((item, source, result))
}

pub(super) fn check_in_scope(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = CHECK;
    let root = root(s, host, p, ID)?;
    let (item, source, result) = check_draft(p).map_err(|refusal| match refusal {
        CheckRefusal::InputsAndFiles => bad(
            ID,
            "supply either reported `inputs` or repository `paths` and `requirements`, not both",
        ),
        CheckRefusal::Invalid { error, .. } => error,
    })?;
    let actor = actor_for(host, ID)?;
    let inputs = match source {
        CheckSource::Reported(inputs) => inputs,
        CheckSource::Pinned { revision, paths, requirements } => {
            let (pins, requirements) = work_items::check::pin_inputs(&root, &revision, &paths, &requirements)
                .map_err(|error| bad(ID, error.to_string()))?;
            work_items::Inputs {
                paths: pins,
                requirements,
                selection: p.get("selection").cloned().unwrap_or(Value::Null),
                method: str_(p, "method").unwrap_or("measure").to_string(),
                version: str_(p, "version").unwrap_or("1").to_string(),
                units: str_(p, "units").unwrap_or_default().to_string(),
            }
        }
    };
    let check = work_items::Check {
        inputs,
        measured: p.get("measured").and_then(Value::as_f64),
        extents_mm: None,
        uncovered: p
            .get("uncovered")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        result,
    };
    let action = str_(p, "action");
    let commit = work_items::check::record_report(&root, item, &actor, &check, action)
        .map_err(|error| bad(ID, error.to_string()))?;
    let label = if commit.recorded {
        actor.label()
    } else {
        let action = action.ok_or_else(|| {
            bad(ID, "the recorded action event has no action id")
        })?;
        recorded_event_actor(&root, item, action, &commit.commit)
            .map_err(|reason| bad(ID, reason))?
    };
    reply(
        json!({"ref": commit.ref_name, "commit": commit.commit, "tree": commit.tree, "recorded": commit.recorded,
            "actor": label, "status": "reported_unverified", "reportedResult": check.result}),
        ID,
    )
}

fn confirm_requirement(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.confirm_requirement";
    let root = root(s, host, p, ID)?;
    only(p, ID, &["id", "seen", "path"])?;
    let actor = actor_for(host, ID)?;
    let required = |name: &str| {
        str_(p, name).ok_or_else(|| bad(ID, format!("missing `{name}`")))
    };
    let store = WorkItems::open(&root).map_err(|error| bad(ID, error.to_string()))?;
    let confirmed = store
        .confirm_requirement(&actor, required("id")?, required("seen")?)
        .map_err(|error| bad(ID, error.to_string()))?;
    let skipped: Vec<Value> = confirmed
        .skipped
        .iter()
        .map(|(id, reason)| json!({"id": id, "reason": reason}))
        .collect();
    reply(
        json!({
            "requirement": commit_json(&confirmed.requirement),
            "carried": confirmed.carried.iter().map(commit_json).collect::<Vec<_>>(),
            "skipped": skipped,
        }),
        ID,
    )
}

fn link_requirement(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    link_requirement_in_scope(s, host, p)
}

pub(super) fn link_requirement_in_scope(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.link_requirement";
    let root = root(s, host, p, ID)?;
    only(p, ID, &["goal", "requirement", "seen", "path"])?;
    let actor = actor_for(host, ID)?;
    let required = |name: &str| {
        str_(p, name).ok_or_else(|| bad(ID, format!("missing `{name}`")))
    };
    let store = WorkItems::open(&root).map_err(|error| bad(ID, error.to_string()))?;
    let commit = store
        .link_requirement(
            &actor,
            required("goal")?,
            required("requirement")?,
            required("seen")?,
        )
        // A rule refusal recorded nothing; keep the project's reason instead of reading it as a
        // parameter problem (INT-1680).
        .map_err(|error| match error {
            StoreError::Refused(reason) => EngineError::Refused { cmd: ID.into(), reason },
            error => bad(ID, error.to_string()),
        })?;
    reply(commit_json(&commit), ID)
}

fn carry_requirement(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.carry_requirement";
    let root = root(s, host, p, ID)?;
    only(p, ID, &["goal", "requirement", "seen", "path"])?;
    let actor = actor_for(host, ID)?;
    let required = |name: &str| {
        str_(p, name).ok_or_else(|| bad(ID, format!("missing `{name}`")))
    };
    let store = WorkItems::open(&root).map_err(|error| bad(ID, error.to_string()))?;
    let commit = store
        .carry_requirement(
            &actor,
            required("goal")?,
            required("requirement")?,
            required("seen")?,
        )
        .map_err(|error| bad(ID, error.to_string()))?;
    reply(commit_json(&commit), ID)
}

fn open_decision(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    open_decision_in_scope(s, host, p)
}

const OPEN_DECISION: &str = "work_item.open_decision";

/// Everything `open_decision` decides from its parameters alone: the title, the description,
/// what the decision resolves and the alternatives it offers. It reads no project and writes
/// nothing, so a refusal here is a refusal before any write.
fn open_decision_draft(p: &Value) -> Result<(&str, &str, Vec<String>, Vec<kinds::Alternative>)> {
    const ID: &str = OPEN_DECISION;
    only(
        p,
        ID,
        &["title", "description", "resolves", "alternatives", "path"],
    )?;
    let title = str_(p, "title").ok_or_else(|| bad(ID, "missing `title`"))?;
    let description = str_(p, "description").unwrap_or("");
    let resolves: Vec<String> = p
        .get("resolves")
        .and_then(Value::as_array)
        .ok_or_else(|| bad(ID, "missing `resolves` (item ids)"))?
        .iter()
        .map(|value| {
            value
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| bad(ID, "each entry in `resolves` must be an item id"))
        })
        .collect::<Result<_>>()?;
    if resolves.is_empty() {
        return Err(bad(ID, "`resolves`: a decision must name at least one item to resolve"));
    }
    let alternatives: Vec<kinds::Alternative> = serde_json::from_value(
        p.get("alternatives")
            .cloned()
            .ok_or_else(|| bad(ID, "missing `alternatives`"))?,
    )
    .map_err(|error| bad(ID, format!("`alternatives`: {error}")))?;
    if alternatives.is_empty() {
        return Err(bad(ID, "`alternatives`: a decision needs at least one alternative"));
    }
    if alternatives.len() > 16 {
        return Err(bad(ID, "`alternatives`: a decision offers at most 16 alternatives"));
    }
    Ok((title, description, resolves, alternatives))
}

/// Whether a bound window's write would be refused for its own parameters, before the project
/// is opened and before any write could start. Only the commands whose parameter checks are
/// separate from their store access are judged here; `None` for the others, for usable
/// parameters, and when the refusal would not be about them (no signed-in actor): that stays
/// with the command.
pub(super) fn window_write_refusal(host: &Host, command: &str, p: &Value) -> Option<super::WindowWriteRefusal> {
    work_items::actor::actor(host).ok()?;
    match command {
        CHECK => match check_draft(p) {
            Ok(_) => None,
            Err(CheckRefusal::InputsAndFiles) => {
                Some(super::WindowWriteRefusal::CheckInputsAndFiles { field: "inputs".into() })
            }
            Err(CheckRefusal::Invalid { field, .. }) => {
                Some(super::WindowWriteRefusal::Invalid { field })
            }
        },
        OPEN_DECISION => match open_decision_draft(p) {
            Ok((_, _, _, alternatives)) if alternatives.iter().any(|alternative| alternative.review.is_none()) => {
                Some(super::WindowWriteRefusal::DecisionOptionWithoutReview { field: "alternatives".into() })
            }
            Ok((_, _, _, alternatives)) if {
                let mut reviews = std::collections::BTreeSet::new();
                alternatives.iter().any(|alternative| alternative.review.as_deref().is_some_and(|review| !reviews.insert(review)))
            } => {
                Some(super::WindowWriteRefusal::DecisionOptionsShareReview { field: "alternatives".into() })
            }
            Ok(_) => None,
            Err(error) => Some(super::WindowWriteRefusal::Invalid {
                field: parameter_field(&error),
            }),
        },
        _ => None,
    }
}

pub(super) fn open_decision_in_scope(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = OPEN_DECISION;
    let root = root(s, host, p, ID)?;
    let (title, description, resolves, alternatives) = open_decision_draft(p)?;
    let actor = actor_for(host, ID)?;
    let store = WorkItems::open(&root).map_err(|error| bad(ID, error.to_string()))?;
    let created = store
        .open_decision(&actor, title, description, &resolves, alternatives)
        .map_err(|error| bad(ID, error.to_string()))?;
    reply(
        json!({"item": created.item, "branch": created.branch, "commit": created.commit, "tree": created.tree}),
        ID,
    )
}

fn choose_decision(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.choose_decision";
    let root = root(s, host, p, ID)?;
    only(
        p,
        ID,
        &["id", "seen", "alternative", "reason", "waive", "path"],
    )?;
    let actor = actor_for(host, ID)?;
    let required = |name: &str| {
        str_(p, name).ok_or_else(|| bad(ID, format!("missing `{name}`")))
    };
    let waive: Option<kinds::Waiver> = match p.get("waive") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            serde_json::from_value(value.clone())
                .map_err(|error| bad(ID, format!("`waive`: {error}")))?,
        ),
    };
    let store = WorkItems::open(&root).map_err(|error| bad(ID, error.to_string()))?;
    let commit = store
        .choose_decision(
            &actor,
            required("id")?,
            required("seen")?,
            required("alternative")?,
            required("reason")?,
            waive,
        )
        .map_err(|error| bad(ID, error.to_string()))?;
    reply(commit_json(&commit), ID)
}

fn set_delivery_target(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.set_delivery_target";
    let root = root(s, host, p, ID)?;
    only(p, ID, &["goal", "seen", "target", "path"])?;
    let actor = actor_for(host, ID)?;
    let required = |name: &str| {
        str_(p, name).ok_or_else(|| bad(ID, format!("missing `{name}`")))
    };
    let store = WorkItems::open(&root).map_err(|error| bad(ID, error.to_string()))?;
    let commit = store
        .set_delivery_target(&actor, required("goal")?, required("seen")?, required("target")?)
        .map_err(|error| bad(ID, error.to_string()))?;
    reply(commit_json(&commit), ID)
}

fn gate(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.gate";
    let root = root(s, host, p, ID)?;
    only(p, ID, &["goal", "review", "candidate", "path"])?;
    let goal = str_(p, "goal").ok_or_else(|| bad(ID, "missing `goal`"))?;
    let store = WorkItems::open_evidence_read(&root).map_err(|error| bad(ID, error.to_string()))?;
    let git = store.git();
    let report = match (str_(p, "review"), str_(p, "candidate")) {
        (Some(_), Some(_)) => {
            return Err(bad(ID, "supply `review` or `candidate`, not both"));
        }
        (Some(review), None) => work_items::gate::evaluate_review(git, goal, review),
        (None, Some(candidate)) => work_items::gate::evaluate(git, goal, candidate),
        (None, None) => {
            let tip = git
                .ref_target(&WorkItems::task_ref_for(goal))
                .map_err(|error| bad(ID, error.to_string()))?
                .ok_or_else(|| bad(ID, "the goal has no task branch"))?;
            work_items::gate::evaluate(git, goal, &tip)
        }
    }
    .map_err(|error| bad(ID, error.to_string()))?;
    reply(report_view(&report), ID)
}

fn open_decisions(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.open_decisions";
    let root = root(s, host, p, ID)?;
    only(p, ID, &["ids", "path"])?;
    let ids: Vec<String> = p
        .get("ids")
        .and_then(Value::as_array)
        .ok_or_else(|| bad(ID, "missing `ids`"))?
        .iter()
        .map(|value| {
            value
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| bad(ID, "each entry in `ids` must be an item id"))
        })
        .collect::<Result<_>>()?;
    let store = WorkItems::open_evidence_read(&root).map_err(|error| bad(ID, error.to_string()))?;
    let decisions: Vec<Value> = store
        .open_decisions_for(&ids)
        .map_err(|error| bad(ID, error.to_string()))?
        .into_iter()
        .map(|found| {
            let id = found.item.as_ref().map(|item| item.id.clone()).or_else(|| {
                found
                    .ref_name
                    .strip_prefix("refs/heads/task/")
                    .map(str::to_string)
            });
            json!({
                "id": id,
                "ref": found.ref_name,
                "tip": found.tip,
                "item": found.item,
                "error": found.error,
            })
        })
        .collect();
    reply(json!({"decisions": decisions}), ID)
}

fn close_goal(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.close_goal";
    let root = root(s, host, p, ID)?;
    only(p, ID, &["goal", "review", "path"])?;
    let actor = actor_for(host, ID)?;
    let goal = str_(p, "goal").ok_or_else(|| bad(ID, "missing `goal`"))?;
    let review = str_(p, "review").ok_or_else(|| bad(ID, "missing `review`"))?;
    let closed = work_items::close_goal(&root, &actor, goal, review)
        .map_err(|error| bad(ID, error.to_string()))?;
    reply(
        json!({"commit": closed.commit, "report": report_view(&closed.report)}),
        ID,
    )
}

fn deliver_goal(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    let (delivery, actor) = native_delivery(s, host, p)?;
    const ID: &str = "work_item.deliver_goal";
    let mut value =
        serde_json::to_value(&delivery).map_err(|error| bad(ID, error.to_string()))?;
    value["actor"] = json!(actor.label());
    value["decision"] = json!(if actor.is_agent() { "evidence" } else { "approved" });
    reply(value, ID)
}

/// The held command entry has no acceptance pins and no admitted Writer. A goal leaves only
/// through the acceptance page or the Assistant's admitted evidence writer, so this entry
/// refuses before it reads or writes.
pub(super) fn native_delivery(s: &Session, host: &Host, p: &Value) -> Result<(work_items::Delivery, Actor)> {
    const ID: &str = "work_item.deliver_goal";
    root(s, host, p, ID)?;
    only(p, ID, &["goal", "review", "expectedTarget", "path"])?;
    actor_for(host, ID)?;
    Err(bad(ID, "open the goal's acceptance review to deliver it"))
}

fn migrate_preview(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.migrate_preview";
    let root = root(s, host, p, ID)?;
    let preview = work_items::migrate::preview(&root).map_err(|error| bad(ID, error.to_string()))?;
    reply(serde_json::to_value(preview).map_err(|error| bad(ID, error.to_string()))?, ID)
}

fn migrate(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.migrate";
    let root = root(s, host, p, ID)?;
    only(p, ID, &["confirmation", "path"])?;
    let actor = actor_for(host, ID)?;
    let confirmation = str_(p, "confirmation")
        .ok_or_else(|| bad(ID, "review work_item.migrate_preview first and supply its confirmation"))?;
    let report = work_items::migrate::import_reviewed(&root, confirmation, &actor)
        .map_err(|error| bad(ID, error.to_string()))?;
    reply(
        json!({
            "import": report.import, "receipt": report.receipt, "receiptCommit": report.receipt_commit,
            "items": report.items, "events": report.events, "requirements": report.requirements,
            "refs": report.refs, "unresolved": report.unresolved, "missingAttachments": report.missing_attachments, "rerun": report.rerun
        }),
        "work_item.migrate",
    )
}

fn integrate(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    integrate_in_scope(s, host, p)
}

pub(super) fn integrate_in_scope(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.integrate";
    let root = root(s, host, p, ID)?;
    only(p, ID, &["source", "target", "integrationId", "item", "resolutions", "path"])?;
    let actor = actor_for(host, ID)?;
    let optional_text = |name: &str| p.get(name).map(|value| {
        value.as_str().ok_or_else(|| bad(ID, format!("`{name}` must be text")))
    }).transpose();
    let item = optional_text("item")?;
    let resolutions = p.get("resolutions").map(|value| value.as_array().map(Vec::as_slice)
        .ok_or_else(|| bad(ID, "`resolutions` must be an array"))).transpose()?.unwrap_or_default();
    let mut choices = std::collections::BTreeMap::new();
    for resolution in resolutions {
        let path = resolution
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| bad("work_item.integrate", "each resolution needs `path`"))?;
        let choice = match resolution.get("choice").and_then(Value::as_str) {
            Some("current") => work_items::Choice::Current,
            Some("incoming") => work_items::Choice::Incoming,
            Some("third") => {
                let text = resolution
                    .get("text")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        bad("work_item.integrate", "a `third` resolution needs `text`")
                    })?;
                work_items::Choice::Third(text.as_bytes().to_vec())
            }
            other => {
                return Err(bad(
                    "work_item.integrate",
                    format!(
                        "unknown choice `{}`; use current, incoming or third",
                        other.unwrap_or("(missing)")
                    ),
                ));
            }
        };
        if choices.insert(path, choice).is_some() {
            return Err(bad(ID, format!("duplicate resolution for `{path}`")));
        }
    }
    let mut integration = if let Some(id) = optional_text("integrationId")? {
        if p.get("source").is_some() || p.get("target").is_some() {
            return Err(bad(ID, "resume with `integrationId` instead of `source` and `target`"));
        }
        work_items::integrate::Integration::resume(&root, id)
    } else {
        let source = optional_text("source")?.ok_or_else(|| bad(ID, "missing `source`"))?;
        let target = optional_text("target")?.ok_or_else(|| bad(ID, "missing `target`"))?;
        work_items::integrate::Integration::start(&root, source, target)
    }.map_err(|error| bad(ID, error.to_string()))?;
    integration.bind_actor(&actor);
    integration.bind_review_item(item).map_err(|error| bad(ID, error.to_string()))?;
    let initial = integration.conflicts().map_err(|error| bad(ID, error.to_string()))?;
    for path in choices.keys() {
        work_items::action::safe_path(path).map_err(|error| bad(ID, error.to_string()))?;
        if !initial.iter().any(|conflict| conflict.path == *path) {
            return Err(bad(ID, format!("`{path}` is not a conflicted path")));
        }
    }
    for (path, choice) in choices {
        integration.resolve(path, choice).map_err(|error| bad(ID, error.to_string()))?;
    }
    let conflicts = integration
        .conflicts()
        .map_err(|error| bad("work_item.integrate", error.to_string()))?;
    if !conflicts.is_empty() {
        let listed: Vec<Value> = conflicts.iter().map(|conflict| json!({
            "path": conflict.path,
            "stages": conflict.stages.iter().map(|stage| json!({"stage": stage.stage, "mode": stage.mode, "object": stage.object, "bytes": stage.bytes})).collect::<Vec<_>>()
        })).collect();
        let id = integration.checkpoint().map_err(|error| bad(ID, error.to_string()))?;
        return reply(
            json!({"integrationId": id, "conflicts": listed, "candidate": Value::Null}),
            "work_item.integrate",
        );
    }
    let candidate = integration
        .finish_review(
            None,
            &actor,
            &format!("Work Items: integrate {} into {}\n", integration.source_tip(), integration.target()),
        )
        .map_err(|error| bad("work_item.integrate", error.to_string()))?;
    reply(
        json!({
        "candidate": candidate.tree, "review": candidate.review, "commit": candidate.commit, "parents": candidate.parents,
            "source": candidate.source, "target": candidate.target, "base": candidate.base,
            "expectedTarget": candidate.parents.first()
        }),
        "work_item.integrate",
    )
}

fn integrate_cancel(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    integrate_cancel_in_scope(s, host, p)
}

pub(super) fn integrate_cancel_in_scope(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.integrate_cancel";
    let root = root(s, host, p, ID)?;
    only(p, ID, &["integrationId", "path"])?;
    let _actor = actor_for(host, ID)?;
    let id = str_(p, "integrationId").ok_or_else(|| bad(ID, "missing `integrationId`"))?;
    work_items::integrate::Integration::resume(&root, id)
        .and_then(|mut integration| integration.cancel()).map_err(|error| bad(ID, error.to_string()))?;
    reply(json!({"integrationId": id, "cancelled": true}), ID)
}

fn integrate_publish(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.integrate_publish";
    let root = root(s, host, p, ID)?;
    only(p, ID, &["item", "review", "expectedTarget", "path"])?;
    let actor = actor_for(host, ID)?;
    let required = |name| str_(p, name).ok_or_else(|| bad(ID, format!("missing `{name}`")));
    let result = work_items::integrate::publish_task(
        &root, &actor, required("item")?, required("review")?, required("expectedTarget")?,
    ).map_err(|error| bad(ID, error.to_string()))?;
    reply(json!({
        "ref": result.reference, "previous": result.previous, "commit": result.commit, "tree": result.tree, "recorded": true
    }), ID)
}

fn deliver(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.deliver";
    let root = root(s, host, p, ID)?;
    only(
        p,
        ID,
        &[
            "review",
            "item",
            "source",
            "target",
            "expectedTarget",
            "candidate",
            "actor",
            "decision",
            "path",
        ],
    )?;
    let actor = actor_for(host, ID)?;
    let confirm = work_items::Confirm {
        review: str_(p, "review")
            .ok_or_else(|| bad(ID, "missing the frozen `review` from work_item.integrate"))?
            .to_string(),
        item: str_(p, "item")
            .ok_or_else(|| bad(ID, "missing `item`"))?
            .to_string(),
        source: str_(p, "source")
            .ok_or_else(|| bad(ID, "missing `source`"))?
            .to_string(),
        target_ref: str_(p, "target")
            .ok_or_else(|| bad(ID, "missing `target`"))?
            .to_string(),
        target: str_(p, "expectedTarget")
            .ok_or_else(|| bad(ID, "missing `expectedTarget`"))?
            .to_string(),
        candidate: str_(p, "candidate")
            .ok_or_else(|| bad(ID, "missing `candidate`"))?
            .to_string(),
    };
    let decision = str_(p, "decision").ok_or_else(|| bad(ID, "missing `decision`"))?;
    let label = actor.label();
    let delivery = work_items::deliver::deliver(&root, &confirm, &actor, decision)
        .map_err(|error| bad(ID, error.to_string()))?;
    reply(
        json!({"commit": delivery.commit, "tree": delivery.tree, "receipt": delivery.receipt, "candidate": delivery.candidate, "actor": label}),
        ID,
    )
}

fn history(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    let root = root(s, host, p, "work_item.history")?;
    let item = str_(p, "item").ok_or_else(|| bad("work_item.history", "missing `item`"))?;
    let git = work_items::Git::open(&root)
        .map_err(|error| bad("work_item.history", error.to_string()))?;
    let target = match str_(p, "ref") {
        Some(name) if name.starts_with("refs/heads/") => name.to_string(),
        Some(name) => format!("refs/heads/{name}"),
        None => git.text(&["symbolic-ref", "--quiet", "HEAD"])
            .map_err(|error| bad("work_item.history", error.to_string()))?,
    };
    let tip = git.ref_target(&target).map_err(|error| bad("work_item.history", error.to_string()))?
        .ok_or_else(|| bad("work_item.history", "the named target branch does not exist"))?;
    let history = work_items::deliver::history(&root, item, &target, &tip)
        .map_err(|error| bad("work_item.history", error.to_string()))?;
    reply(
        json!({"receipts": history.receipts.iter().map(|receipt| json!({
            "path": receipt.path, "event": receipt.event, "commit": receipt.commit,
            "present": receipt.present, "undone": receipt.undone, "actorVerified": false
        })).collect::<Vec<_>>()}),
        "work_item.history",
    )
}

fn revert(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.revert";
    let root = root(s, host, p, ID)?;
    only(p, ID, &["ref", "commit", "mainline", "path"])?;
    let actor = actor_for(host, ID)?;
    let reference = str_(p, "ref").ok_or_else(|| bad(ID, "missing `ref`"))?;
    let commit = str_(p, "commit").ok_or_else(|| bad(ID, "missing `commit`"))?;
    let mainline = p
        .get("mainline")
        .and_then(Value::as_u64)
        .map(|value| value as u32);
    let new_commit = work_items::deliver::revert(&root, &actor, reference, commit, mainline)
        .map_err(|error| bad(ID, error.to_string()))?;
    reply(json!({"commit": new_commit}), ID)
}

fn restore(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.restore";
    let root = root(s, host, p, ID)?;
    only(p, ID, &["ref", "revision", "paths", "message", "path"])?;
    let actor = actor_for(host, ID)?;
    let reference = str_(p, "ref").ok_or_else(|| bad(ID, "missing `ref`"))?;
    let revision =
        str_(p, "revision").ok_or_else(|| bad(ID, "missing `revision`"))?;
    let paths: Vec<String> = p
        .get("paths")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    if paths.is_empty() {
        return Err(bad(ID, "missing `paths`"));
    }
    let message = str_(p, "message").unwrap_or("Work Items: restore selected paths");
    let result = work_items::deliver::restore(&root, &actor, reference, revision, &paths, message)
        .map_err(|error| bad(ID, error.to_string()))?;
    reply(
        json!({"commit": result.commit, "tree": result.tree, "recorded": result.recorded}),
        ID,
    )
}

fn commit(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.commit";
    let root = root(s, host, p, ID)?;
    let actor = actor_for(host, ID)?;
    only(p, ID, &["message", "changes", "path"])?;
    let message = str_(p, "message").ok_or_else(|| bad(ID, "missing `message`"))?;
    let entries = p.get("changes").and_then(Value::as_array).ok_or_else(|| bad(ID, "missing `changes`"))?;
    if entries.is_empty() { return Err(bad(ID, "`changes` is empty")); }
    let mut changes = Vec::with_capacity(entries.len());
    for entry in entries {
        let path = entry.get("path").and_then(Value::as_str).ok_or_else(|| bad(ID, "each change needs `path`"))?;
        if entry.get("delete").and_then(Value::as_bool) == Some(true) {
            changes.push((path.to_string(), None));
        } else {
            let text = entry.get("text").and_then(Value::as_str).ok_or_else(|| bad(ID, "each written change needs `text`, or `delete: true`"))?;
            changes.push((path.to_string(), Some(text.as_bytes().to_vec())));
        }
    }
    let paths: Vec<String> = changes.iter().map(|(path, _)| path.clone()).collect();
    work_items::policy::authorize(&actor, &work_items::policy::Change::Commit { paths: &paths })
        .map_err(|refusal| bad(ID, refusal.to_string()))?;
    let message = work_items::attributed_message(message, &actor)
        .map_err(|reason| bad(ID, reason))?;
    let git = work_items::Git::open(&root).map_err(|error| bad(ID, error.to_string()))?;
    let mut writer = work_items::action::Writer::begin(&git).map_err(|error| bad(ID, error.to_string()))?;
    let result = writer.commit(&message, &changes).map_err(|error| bad(ID, error.to_string()))?;
    reply(json!({"commit": result.commit, "tree": result.tree, "paths": result.paths, "recorded": result.recorded}), ID)
}

fn fetch(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    let root = root(s, host, p, "work_item.fetch")?;
    let remote = str_(p, "remote").ok_or_else(|| bad("work_item.fetch", "missing `remote`"))?;
    let lines = work_items::transport::fetch(&root, remote).map_err(|error| bad("work_item.fetch", error.to_string()))?;
    reply(json!({"lines": lines}), "work_item.fetch")
}

fn publish(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.publish";
    let root = root(s, host, p, ID)?;
    only(p, ID, &["remote", "refspecs", "dryRun", "path"])?;
    let actor = actor_for(host, ID)?;
    let remote = str_(p, "remote").ok_or_else(|| bad(ID, "missing `remote`"))?;
    let refspecs: Vec<String> = p.get("refspecs").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
    let dry_run = p.get("dryRun").and_then(Value::as_bool).unwrap_or(false);
    let report = work_items::transport::publish(&root, &actor, &work_items::Publish { remote: remote.into(), refspecs, dry_run }).map_err(|error| bad(ID, error.to_string()))?;
    reply(json!({"pushed": report.pushed, "rejected": report.rejected, "messages": report.messages, "dryRun": report.dry_run, "localCommitsRemain": report.local_commits_remain}), ID)
}

fn recover(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    let root = root(s, host, p, "work_item.recover")?;
    let store =
        WorkItems::open(&root).map_err(|error| bad("work_item.recover", error.to_string()))?;
    let outcomes = store
        .recover()
        .map_err(|error| bad("work_item.recover", error.to_string()))?;
    let listed: Vec<Value> = outcomes.iter().map(|outcome| match outcome {
        work_items::action::Recovery::Cleaned(action)
        | work_items::action::Recovery::AdoptionRecorded { action, .. } => json!({"action": action, "outcome": "cleaned"}),
        work_items::action::Recovery::OriginalIntact { action, publication } => json!({"action": action, "outcome": "original_intact", "publication": publication}),
        work_items::action::Recovery::PublicationCompleted { action, paths } => json!({"action": action, "outcome": "publication_completed", "paths": paths}),
        work_items::action::Recovery::PublicationRestored { action, paths } => json!({"action": action, "outcome": "publication_restored", "paths": paths}),
        work_items::action::Recovery::SavedNotRecorded { action, paths } => json!({"action": action, "outcome": "saved_not_recorded", "paths": paths}),
        work_items::action::Recovery::Manual { action, directory } => json!({"action": action, "outcome": "manual", "directory": directory.display().to_string()}),
    }).collect();
    reply(json!({"recovered": listed}), "work_item.recover")
}
