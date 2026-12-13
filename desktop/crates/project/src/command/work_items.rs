//! Work Items commands: project folders, task branches, events, integration, delivery and undo.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::CommandSpec;
use crate::project::Project;
use crate::project::tickets::Host;
use crate::work_items::{self, CreateDraft, GitError, Link, StoreError, WorkItems};
use solidcraft_engine::params::{bad, str_};
use solidcraft_engine::{EngineError, Result, Session};

pub static COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("work_item.list", "Work Items", |s, host, p| list(s, host, p))
        .doc_only()
        .params("path?: a design or folder inside the project → items {id, kind, key, title, tips, divergent, errors}; no write"),
    CommandSpec::new("work_item.inspect", "Inspect a Work Item", |s, host, p| inspect(s, host, p))
        .doc_only()
        .params("id: the item's id; path?: a design or folder → item, events and every tip that claims the id; no write"),
    CommandSpec::new("work_item.create", "Create a Work Item", |s, host, p| create(s, host, p))
        .doc_only()
        .params("kind: goal | ticket | requirement | decision; title; key?; description?; links? [{rel,id}]; path? → item, branch, commit"),
    CommandSpec::new("work_item.comment", "Comment on a Work Item", |s, host, p| comment(s, host, p))
        .doc_only()
        .params("id; actor; text; action?: a stable callback id; path? → commit, recorded"),
    CommandSpec::new("work_item.edit", "Edit a Work Item", |s, host, p| edit(s, host, p))
        .doc_only()
        .params("id; title; description?; seen?: the tip the reviewer saw; why?; path? → commit, recorded"),
    CommandSpec::new("work_item.check", "Record a Check Report", |s, host, p| check(s, host, p))
        .doc_only()
        .params("item; actor; inputs, or paths with revision? and requirements?; result: pass | miss | not_checked | manual; measured?; uncovered?; action?; path? → commit, recorded, status: reported_unverified, reportedResult"),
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
        .params("confirmation from work_item.migrate_preview; path? → import, receipt, items, events, requirements, refs, unresolved, missingAttachments, rerun"),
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
        .params("review; item; source; target; expectedTarget; candidate; actor; decision: approved; path? → commit, receipt, candidate"),
    CommandSpec::new("work_item.history", "Delivery History", |s, host, p| history(s, host, p))
        .doc_only()
        .params("item; ref? (default: the current branch); path? → receipts"),
    CommandSpec::new("work_item.revert", "Undo a Delivery or Merge", |s, host, p| revert(s, host, p))
        .doc_only()
        .params("ref; commit; mainline?: the parent to keep for a merge; path? → commit"),
    CommandSpec::new("work_item.restore", "Restore Selected Paths", |s, host, p| restore(s, host, p))
        .doc_only()
        .params("ref; revision; paths; message; path? → commit, recorded"),
    CommandSpec::new("work_item.fetch", "Fetch Named Branches", |s, host, p| fetch(s, host, p))
        .doc_only()
        .params("remote; path? → lines from git fetch of task/* and work/*"),
    CommandSpec::new("work_item.publish", "Publish Named Branches", |s, host, p| publish(s, host, p))
        .doc_only()
        .params("remote; refspecs: explicit source:destination pairs; dryRun?: preview only; path? → pushed, rejected, messages"),
    CommandSpec::new("work_item.commit", "Record a Project Action", |s, host, p| commit(s, host, p))
        .doc_only()
        .params("message; changes: [{path, text?} | {path, delete:true}]; path? → commit, tree, paths, recorded. One writer, one verified commit; an unchanged tree records nothing"),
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
        WorkItems::open(&root).map_err(|error| bad("work_item.inspect", error.to_string()))?;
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
    reply(
        json!({"item": found.item, "events": events, "tips": tips}),
        "work_item.inspect",
    )
}

fn create(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    let root = root(s, host, p, "work_item.create")?;
    let store =
        WorkItems::open(&root).map_err(|error| bad("work_item.create", error.to_string()))?;
    let draft = CreateDraft {
        kind: str_(p, "kind")
            .ok_or_else(|| bad("work_item.create", "missing `kind`"))?
            .to_string(),
        title: str_(p, "title")
            .ok_or_else(|| bad("work_item.create", "missing `title`"))?
            .to_string(),
        key: str_(p, "key").map(str::to_string),
        description: str_(p, "description").unwrap_or_default().to_string(),
        links: parse_links(p)?,
        extra: p.get("extra").and_then(Value::as_object).cloned().unwrap_or_default(),
    };
    let created = store
        .create(draft)
        .map_err(|error| bad("work_item.create", error.to_string()))?;
    reply(
        json!({"item": created.item, "branch": created.branch, "commit": created.commit, "tree": created.tree}),
        "work_item.create",
    )
}

fn parse_links(p: &Value) -> Result<Vec<Link>> { parse_links_for(p, "work_item.create") }

fn parse_links_for(p: &Value, command: &str) -> Result<Vec<Link>> {
    let mut links = Vec::new();
    if let Some(entries) = p.get("links").and_then(Value::as_array) {
        for entry in entries {
            let rel = entry
                .get("rel")
                .and_then(Value::as_str)
                .ok_or_else(|| bad(command, "each link needs `rel`"))?;
            let id = entry
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| bad(command, "each link needs `id`"))?;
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
    let root = root(s, host, p, "work_item.comment")?;
    let id = str_(p, "id").ok_or_else(|| bad("work_item.comment", "missing `id`"))?;
    let actor = str_(p, "actor").ok_or_else(|| bad("work_item.comment", "missing `actor`"))?;
    let text = str_(p, "text").ok_or_else(|| bad("work_item.comment", "missing `text`"))?;
    let action = str_(p, "action");
    let store =
        WorkItems::open(&root).map_err(|error| bad("work_item.comment", error.to_string()))?;
    let commit = store
        .comment(id, actor, text, action)
        .map_err(|error| bad("work_item.comment", error.to_string()))?;
    reply(
        json!({"ref": commit.ref_name, "commit": commit.commit, "tree": commit.tree, "recorded": commit.recorded}),
        "work_item.comment",
    )
}

fn edit(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    let root = root(s, host, p, "work_item.edit")?;
    let id = str_(p, "id").ok_or_else(|| bad("work_item.edit", "missing `id`"))?;
    let store = WorkItems::open(&root).map_err(|error| bad("work_item.edit", error.to_string()))?;
    let mut item = store
        .load(id)
        .map_err(|error| bad("work_item.edit", error.to_string()))?
        .item
        .ok_or_else(|| bad("work_item.edit", "the definition could not be read"))?;
    if let Some(title) = str_(p, "title") {
        item.title = title.to_string();
    }
    if let Some(description) = str_(p, "description") {
        item.description = description.to_string();
    }
    if p.get("links").is_some() {
        item.links = parse_links_for(p, "work_item.edit")?;
    }
    let seen = str_(p, "seen");
    let why = str_(p, "why");
    let commit = store
        .edit(&item, seen, why)
        .map_err(|error| bad("work_item.edit", error.to_string()))?;
    reply(
        json!({"item": item, "ref": commit.ref_name, "commit": commit.commit, "recorded": commit.recorded}),
        "work_item.edit",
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
    let text = |name| str_(p, name).ok_or_else(|| bad(ID, format!("`{name}` is required and must be text")));
    let run = work_items::check::measure_volume(&root, text("candidate")?, text("item")?, text("requirement")?)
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
    const ID: &str = "work_item.check";
    let root = root(s, host, p, ID)?;
    let item = str_(p, "item").ok_or_else(|| bad("work_item.check", "missing `item`"))?;
    let actor = str_(p, "actor").ok_or_else(|| bad("work_item.check", "missing `actor`"))?;
    let inputs = match (p.get("inputs"), p.get("paths")) {
        (Some(inputs), None) if p.get("requirements").is_none() =>
            serde_json::from_value::<work_items::Inputs>(inputs.clone())
                .map_err(|error| bad(ID, error.to_string()))?,
        (Some(_), _) => return Err(bad(ID, "supply either reported `inputs` or repository `paths` and `requirements`, not both")),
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
                return Err(bad("work_item.check", "`paths` names no file to pin"));
            }
            let requirements = p.get("requirements").map(|value| strings("requirements", value))
                .transpose()?.unwrap_or_default();
            let (pins, requirements) = work_items::check::pin_inputs(&root, revision, &paths, &requirements)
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
        (None, None) => return Err(bad("work_item.check", "missing `inputs` or `paths`")),
    };
    let check = work_items::Check {
        inputs,
        measured: p.get("measured").and_then(Value::as_f64),
        uncovered: p
            .get("uncovered")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        result: serde_json::from_value(p.get("result").cloned().unwrap_or(Value::Null))
            .map_err(|error| bad("work_item.check", error.to_string()))?,
    };
    let action = str_(p, "action");
    let commit = work_items::check::record_report(&root, item, actor, &check, action)
        .map_err(|error| bad("work_item.check", error.to_string()))?;
    reply(
        json!({"ref": commit.ref_name, "commit": commit.commit, "tree": commit.tree, "recorded": commit.recorded,
            "status": "reported_unverified", "reportedResult": check.result}),
        "work_item.check",
    )
}

fn migrate_preview(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.migrate_preview";
    let root = root(s, host, p, ID)?;
    let preview = work_items::migrate::preview(&root).map_err(|error| bad(ID, error.to_string()))?;
    reply(serde_json::to_value(preview).map_err(|error| bad(ID, error.to_string()))?, ID)
}

fn migrate(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    let root = root(s, host, p, "work_item.migrate")?;
    let confirmation = str_(p, "confirmation")
        .ok_or_else(|| bad("work_item.migrate", "review work_item.migrate_preview first and supply its confirmation"))?;
    let report = work_items::migrate::import_reviewed(&root, confirmation)
        .map_err(|error| bad("work_item.migrate", error.to_string()))?;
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
    const ID: &str = "work_item.integrate";
    let root = root(s, host, p, ID)?;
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
        .finish_review(None, &format!("Work Items: integrate {} into {}\n", integration.source_tip(), integration.target()))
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
    const ID: &str = "work_item.integrate_cancel";
    let root = root(s, host, p, ID)?;
    let id = str_(p, "integrationId").ok_or_else(|| bad(ID, "missing `integrationId`"))?;
    work_items::integrate::Integration::resume(&root, id)
        .and_then(|mut integration| integration.cancel()).map_err(|error| bad(ID, error.to_string()))?;
    reply(json!({"integrationId": id, "cancelled": true}), ID)
}

fn integrate_publish(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    const ID: &str = "work_item.integrate_publish";
    let root = root(s, host, p, ID)?;
    let required = |name| str_(p, name).ok_or_else(|| bad(ID, format!("missing `{name}`")));
    let result = work_items::integrate::publish_task(
        &root, required("item")?, required("review")?, required("expectedTarget")?,
    ).map_err(|error| bad(ID, error.to_string()))?;
    reply(json!({
        "ref": result.reference, "previous": result.previous, "commit": result.commit, "tree": result.tree, "recorded": true
    }), ID)
}

fn deliver(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    let root = root(s, host, p, "work_item.deliver")?;
    let confirm = work_items::Confirm {
        review: str_(p, "review")
            .ok_or_else(|| bad("work_item.deliver", "missing the frozen `review` from work_item.integrate"))?
            .to_string(),
        item: str_(p, "item")
            .ok_or_else(|| bad("work_item.deliver", "missing `item`"))?
            .to_string(),
        source: str_(p, "source")
            .ok_or_else(|| bad("work_item.deliver", "missing `source`"))?
            .to_string(),
        target_ref: str_(p, "target")
            .ok_or_else(|| bad("work_item.deliver", "missing `target`"))?
            .to_string(),
        target: str_(p, "expectedTarget")
            .ok_or_else(|| bad("work_item.deliver", "missing `expectedTarget`"))?
            .to_string(),
        candidate: str_(p, "candidate")
            .ok_or_else(|| bad("work_item.deliver", "missing `candidate`"))?
            .to_string(),
    };
    let actor = str_(p, "actor").ok_or_else(|| bad("work_item.deliver", "missing `actor`"))?;
    let decision =
        str_(p, "decision").ok_or_else(|| bad("work_item.deliver", "missing `decision`"))?;
    let delivery = work_items::deliver::deliver(&root, &confirm, actor, decision)
        .map_err(|error| bad("work_item.deliver", error.to_string()))?;
    reply(
        json!({"commit": delivery.commit, "tree": delivery.tree, "receipt": delivery.receipt, "candidate": delivery.candidate}),
        "work_item.deliver",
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
    let root = root(s, host, p, "work_item.revert")?;
    let reference = str_(p, "ref").ok_or_else(|| bad("work_item.revert", "missing `ref`"))?;
    let commit = str_(p, "commit").ok_or_else(|| bad("work_item.revert", "missing `commit`"))?;
    let mainline = p
        .get("mainline")
        .and_then(Value::as_u64)
        .map(|value| value as u32);
    let new_commit = work_items::deliver::revert(&root, reference, commit, mainline)
        .map_err(|error| bad("work_item.revert", error.to_string()))?;
    reply(json!({"commit": new_commit}), "work_item.revert")
}

fn restore(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    let root = root(s, host, p, "work_item.restore")?;
    let reference = str_(p, "ref").ok_or_else(|| bad("work_item.restore", "missing `ref`"))?;
    let revision =
        str_(p, "revision").ok_or_else(|| bad("work_item.restore", "missing `revision`"))?;
    let paths: Vec<String> = p
        .get("paths")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    if paths.is_empty() {
        return Err(bad("work_item.restore", "missing `paths`"));
    }
    let message = str_(p, "message").unwrap_or("Work Items: restore selected paths");
    let result = work_items::deliver::restore(&root, reference, revision, &paths, message)
        .map_err(|error| bad("work_item.restore", error.to_string()))?;
    reply(
        json!({"commit": result.commit, "tree": result.tree, "recorded": result.recorded}),
        "work_item.restore",
    )
}

fn commit(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    let root = root(s, host, p, "work_item.commit")?;
    let message = str_(p, "message").ok_or_else(|| bad("work_item.commit", "missing `message`"))?;
    let entries = p.get("changes").and_then(Value::as_array).ok_or_else(|| bad("work_item.commit", "missing `changes`"))?;
    if entries.is_empty() { return Err(bad("work_item.commit", "`changes` is empty")); }
    let mut changes = Vec::with_capacity(entries.len());
    for entry in entries {
        let path = entry.get("path").and_then(Value::as_str).ok_or_else(|| bad("work_item.commit", "each change needs `path`"))?;
        if entry.get("delete").and_then(Value::as_bool) == Some(true) {
            changes.push((path.to_string(), None));
        } else {
            let text = entry.get("text").and_then(Value::as_str).ok_or_else(|| bad("work_item.commit", "each written change needs `text`, or `delete: true`"))?;
            changes.push((path.to_string(), Some(text.as_bytes().to_vec())));
        }
    }
    let git = work_items::Git::open(&root).map_err(|error| bad("work_item.commit", error.to_string()))?;
    let mut writer = work_items::action::Writer::begin(&git).map_err(|error| bad("work_item.commit", error.to_string()))?;
    let result = writer.commit(message, &changes).map_err(|error| bad("work_item.commit", error.to_string()))?;
    reply(json!({"commit": result.commit, "tree": result.tree, "paths": result.paths, "recorded": result.recorded}), "work_item.commit")
}

fn fetch(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    let root = root(s, host, p, "work_item.fetch")?;
    let remote = str_(p, "remote").ok_or_else(|| bad("work_item.fetch", "missing `remote`"))?;
    let lines = work_items::transport::fetch(&root, remote).map_err(|error| bad("work_item.fetch", error.to_string()))?;
    reply(json!({"lines": lines}), "work_item.fetch")
}

fn publish(s: &Session, host: &Host, p: &Value) -> Result<Value> {
    let root = root(s, host, p, "work_item.publish")?;
    let remote = str_(p, "remote").ok_or_else(|| bad("work_item.publish", "missing `remote`"))?;
    let refspecs: Vec<String> = p.get("refspecs").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
    let dry_run = p.get("dryRun").and_then(Value::as_bool).unwrap_or(false);
    let report = work_items::transport::publish(&root, &work_items::Publish { remote: remote.into(), refspecs, dry_run }).map_err(|error| bad("work_item.publish", error.to_string()))?;
    reply(json!({"pushed": report.pushed, "rejected": report.rejected, "messages": report.messages, "dryRun": report.dry_run, "localCommitsRemain": report.local_commits_remain}), "work_item.publish")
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
        work_items::action::Recovery::OriginalIntact(action) => json!({"action": action, "outcome": "original_intact"}),
        work_items::action::Recovery::PublicationCompleted { action, paths } => json!({"action": action, "outcome": "publication_completed", "paths": paths}),
        work_items::action::Recovery::PublicationRestored { action, paths } => json!({"action": action, "outcome": "publication_restored", "paths": paths}),
        work_items::action::Recovery::SavedNotRecorded { action, paths } => json!({"action": action, "outcome": "saved_not_recorded", "paths": paths}),
        work_items::action::Recovery::Manual { action, directory } => json!({"action": action, "outcome": "manual", "directory": directory.display().to_string()}),
    }).collect();
    reply(json!({"recovered": listed}), "work_item.recover")
}
