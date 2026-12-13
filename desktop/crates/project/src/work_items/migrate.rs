//! Import of the legacy Part Tickets store into versioned Work Items.
//!
//! The import keeps the original bytes in the definition's `legacy` member, maps legacy ids to
//! canonical ids, builds every item commit from the same baseline, and publishes the refs with
//! the receipt in one ref transaction. A rerun with unchanged inputs is a no-op; changed or
//! colliding history is reported, never rewritten.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use super::action::{ActionError, read_contained_worktree_file, safe_path};
use super::actor::Actor;
use super::format::{self, Event, Item, Link};
use super::git::{Git, GitError, RefUpdate};
use super::lock::{Lock, LockError};
use super::policy::{self, Change};

/// The legacy ticket folder inside `.intcad`.
pub const LEGACY_DIR: &str = ".intcad/tickets";
/// The legacy event log's file name.
pub const LEGACY_EVENTS: &str = "events.jsonl";
/// Where the import receipt lives in the project.
pub const RECEIPT_DIR: &str = ".intcad/work-items/import";
/// Versioned cutover marker carried on the base and imported task branches.
pub(crate) const LEGACY_READ_ONLY: &str = ".intcad/work-items/legacy-read-only";

/// Has this local repository already published an import? The old writer must
/// stay disabled on pre-marker task branches and after reverting a receipt.
pub(crate) fn legacy_cutover(git: &Git) -> Result<bool, GitError> {
    let has_head = git.has_head()?;
    if has_head {
        let head = git.resolve("HEAD")?;
        if git.tree_entry(&head, LEGACY_READ_ONLY)?.is_some() || git.tree_entry(&head, RECEIPT_DIR)?.is_some() {
            return Ok(true);
        }
    }
    // Only additions/modifications count, not deletions. History stays untouched;
    // a separate repository with only the original baseline remains writable.
    let receipt = format!(":(glob){RECEIPT_DIR}/*.json");
    let mut args = vec!["log", "--branches", "--full-history", "--no-show-signature", "--no-ext-diff",
        "--no-textconv", "--no-renames", "--format=%H", "--diff-filter=AM", "-1"];
    if has_head {
        args.push("HEAD");
    }
    args.extend(["--", &receipt]);
    Ok(!git.text(&args)?.is_empty())
}

/// Why an import could not finish.
#[derive(Debug)]
pub enum ImportError {
    Git(GitError),
    Lock(LockError),
    /// A legacy file is malformed or has an unusable identity.
    Invalid(String),
    /// A ref already exists with different history.
    Collision(String),
    /// The receipt already exists with different inputs.
    Changed(String),
    Io(String),
    Action(ActionError),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Git(error) => write!(f, "{error}"),
            Self::Lock(error) => write!(f, "{error}"),
            Self::Invalid(message) | Self::Collision(message) | Self::Changed(message) => {
                write!(f, "{message}")
            }
            Self::Io(message) => write!(f, "{message}"),
            Self::Action(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ImportError {}

impl From<GitError> for ImportError {
    fn from(error: GitError) -> Self {
        Self::Git(error)
    }
}
impl From<LockError> for ImportError {
    fn from(error: LockError) -> Self {
        Self::Lock(error)
    }
}
impl From<ActionError> for ImportError {
    fn from(error: ActionError) -> Self {
        match error {
            ActionError::Git(error) => Self::Git(error),
            ActionError::Lock(error) => Self::Lock(error),
            other => Self::Io(other.to_string()),
        }
    }
}

/// The receipt written to the base branch.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Receipt {
    pub v: u32,
    pub import: String,
    pub inputs_sha256: String,
    pub source_files: Vec<SourceFile>,
    pub ids: BTreeMap<String, String>,
    pub items: Vec<String>,
    #[serde(default)]
    pub commits: BTreeMap<String, String>,
    pub events: usize,
    pub requirements: usize,
    pub unresolved: Vec<String>,
    pub missing_attachments: Vec<String>,
}

/// One legacy file and its content id.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SourceFile {
    pub path: String,
    pub sha256: String,
    pub blob: String,
}

/// What the import did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportReport {
    pub import: String,
    pub receipt: String,
    pub receipt_commit: Option<String>,
    pub items: usize,
    pub events: usize,
    pub requirements: usize,
    pub refs: Vec<(String, String)>,
    pub unresolved: Vec<String>,
    pub missing_attachments: Vec<String>,
    pub rerun: bool,
}

/// Proposed inputs and a logical byte estimate, not a free disk space requirement.
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    baseline: String,
    target_ref: String,
    confirmation: String,
    schema_versions: BTreeMap<String, usize>,
    tickets: usize,
    goals: usize,
    requirements: usize,
    events: usize,
    refs: Vec<String>,
    unresolved: Vec<String>,
    missing_attachments: Vec<String>,
    estimated_bytes: u64,
}

#[derive(Clone, Copy)]
enum Mode<'a> {
    Preview,
    Apply(Option<&'a str>),
}

enum Outcome {
    Preview(Preview),
    Applied(ImportReport),
}

/// Import one project. Running it again with unchanged inputs records nothing.
pub fn import(root: &Path, actor: &Actor) -> Result<ImportReport, ImportError> {
    apply(root, None, actor)
}

/// Apply a confirmed preview, refusing to import different inputs.
pub fn import_reviewed(
    root: &Path,
    confirmation: &str,
    actor: &Actor,
) -> Result<ImportReport, ImportError> {
    apply(root, Some(confirmation), actor)
}

fn apply(
    root: &Path,
    confirmation: Option<&str>,
    actor: &Actor,
) -> Result<ImportReport, ImportError> {
    policy::authorize(actor, &Change::Migrate)
        .map_err(|refusal| ImportError::Invalid(refusal.to_string()))?;
    match run(root, Mode::Apply(confirmation), Some(actor))? {
        Outcome::Applied(report) => Ok(report),
        Outcome::Preview(_) => unreachable!("apply mode"),
    }
}

fn run(
    root: &Path,
    mode: Mode<'_>,
    actor: Option<&Actor>,
) -> Result<Outcome, ImportError> {
    let git = Git::open(root)?.exact_local_objects();
    // Compare work-tree reads with the canonical repository root; a project opened through a
    // symlinked path must not look like an escape.
    let root = git.root().to_path_buf();
    let _lock = if matches!(mode, Mode::Apply(_)) {
        let lock = Lock::acquire(&git)?;
        super::action::require_checkout_idle(&git, super::action::CheckoutAdmission::HoldingLock)?;
        let unsafe_configuration = git.unsafe_configuration()?;
        if !unsafe_configuration.is_empty() {
            return Err(ImportError::Invalid(format!(
                "the repository configures {}; import is disabled until it is trusted",
                unsafe_configuration.join("; ")
            )));
        }
        git.identity()?;
        Some(lock)
    } else {
        None
    };
    let legacy = root.join(LEGACY_DIR);
    if !legacy.is_dir() {
        if matches!(mode, Mode::Apply(Some(_))) {
            return Err(ImportError::Changed("the migration preview no longer matches: the legacy source directory is missing".into()));
        }
        if git.has_head()? && !receipt_paths(&git, &git.resolve("HEAD")?)?.is_empty() {
            return Err(ImportError::Changed("the import receipt exists but the legacy source directory is missing".into()));
        }
        return Ok(match mode {
            Mode::Preview => Outcome::Preview(Preview::default()),
            Mode::Apply(_) => Outcome::Applied(ImportReport::default()),
        });
    }
    let (branch, base) = git.branch_tip()?;
    let target_ref = format!("refs/heads/{branch}");

    let files = read_legacy(&root, &legacy)?;
    let mut source_files = Vec::new();
    let mut input_hashes = String::new();
    let mut estimated_bytes = 0;
    for (path, bytes) in &files {
        let sha = sha256(bytes);
        let blob = git.hash_blob(bytes)?;
        estimated_bytes += bytes.len() as u64;
        source_files.push(SourceFile {
            path: path.clone(),
            sha256: sha.clone(),
            blob,
        });
        input_hashes.push_str(&sha);
    }
    let events_file = legacy.join(LEGACY_EVENTS);
    let mut legacy_events = Vec::new();
    if events_file.is_file() {
        let bytes = read_legacy_bytes(&root, &events_file, MAX_LEGACY_BYTES)?;
        estimated_bytes += bytes.len() as u64;
        source_files.push(SourceFile {
            path: format!("{LEGACY_DIR}/{LEGACY_EVENTS}"),
            sha256: sha256(&bytes),
            blob: git.hash_blob(&bytes)?,
        });
        input_hashes.push_str(&sha256(&bytes));
        for line in String::from_utf8_lossy(&bytes)
            .lines()
            .filter(|line| !line.trim().is_empty())
        {
            legacy_events.push(
                serde_json::from_str::<Value>(line)
                    .map_err(|error| ImportError::Invalid(format!("`events.jsonl`: {error}")))?,
            );
        }
    }

    let mut records: Vec<LegacyRecord> = Vec::new();
    let mut unresolved = Vec::new();
    let mut evidence_paths = BTreeSet::new();
    for (path, bytes) in &files {
        let value: Value = serde_json::from_slice(bytes.as_slice())
            .map_err(|error| ImportError::Invalid(format!("`{path}`: {error}")))?;
        let Some(object) = value.as_object() else {
            return Err(ImportError::Invalid(format!("`{path}` is not an object")));
        };
        let name = path
            .rsplit('/')
            .next()
            .unwrap_or(path)
            .trim_end_matches(".json");
        let id = object
            .get("uid")
            .and_then(Value::as_str)
            .filter(|uid| !uid.trim().is_empty())
            .unwrap_or(name);
        format::safe_id(id).map_err(|error| ImportError::Invalid(format!("`{path}`: {error}")))?;
        let kind = if object.contains_key("rounds")
            || object
                .get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| id.starts_with("G-"))
        {
            "goal"
        } else {
            "ticket"
        };
        let title = object
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(id)
            .to_string();
        let description = object
            .get("text")
            .and_then(Value::as_str)
            .or_else(|| object.get("request").and_then(Value::as_str))
            .unwrap_or("")
            .to_string();
        collect_attachments(&value, &mut evidence_paths);
        for round in value.get("rounds").and_then(Value::as_array).into_iter().flatten() {
            for key in ["picture", "design"] {
                if let Some(path) = round.get(key).and_then(Value::as_str) {
                    evidence_paths.insert(path.to_string());
                }
            }
        }
        records.push(LegacyRecord {
            id: id.to_string(),
            kind: kind.into(),
            title,
            description,
            value,
            path: path.clone(),
        });
    }
    for event in &legacy_events {
        collect_attachments(event, &mut evidence_paths);
    }
    let mut missing_attachments = Vec::new();
    for path in evidence_paths {
        let Some((file, size)) = read_baseline_evidence(&git, &root, &base, &path)? else {
            missing_attachments.push(path);
            continue;
        };
        estimated_bytes += size;
        input_hashes.push_str(&file.sha256);
        source_files.push(file);
    }
    let ids: BTreeMap<String, String> = records
        .iter()
        .map(|record| (record.id.clone(), record.id.clone()))
        .collect();
    let legacy_ids: BTreeMap<String, String> = records
        .iter()
        .filter_map(|record| {
            record
                .value
                .get("id")
                .and_then(Value::as_str)
                .map(|legacy| (legacy.to_string(), record.id.clone()))
        })
        .collect();
    // Schema 3 writes UIDs; older files may hold the human-facing ticket or goal key.
    let resolve_link = |value: &str| ids.get(value).or_else(|| legacy_ids.get(value));

    let import = stable_id(&format!("import:{input_hashes}"));
    let receipt_path = format!("{RECEIPT_DIR}/{import}.json");
    let inputs = sha256(input_hashes.as_bytes());
    let confirmation_data = serde_json::to_vec(&(git.root(), &target_ref, &base, &source_files, &missing_attachments))
        .map_err(|error| ImportError::Io(error.to_string()))?;
    let confirmation = sha256(&confirmation_data);
    if let Mode::Apply(Some(confirmed)) = mode
        && confirmed != confirmation
    {
        return Err(ImportError::Changed("the migration preview no longer matches; review a new preview".into()));
    }
    // Any receipt already on the base branch either proves a rerun with the same inputs or
    // reports a changed source; it is never overwritten.
    let paths = receipt_paths(&git, &base)?;
    if matches!(mode, Mode::Apply(_)) && let Some(path) = paths.first() {
        if paths.len() != 1 {
            return Err(ImportError::Changed("multiple import receipts; repair before rerunning import".into()));
        }
        let unreadable = || ImportError::Changed(format!("cannot verify import receipt `{path}`; repair before rerunning import"));
        let bytes = git.blob(&base, path)?.ok_or_else(unreadable)?;
        let receipt: Receipt = serde_json::from_slice(&bytes).map_err(|_| unreadable())?;
        if receipt.inputs_sha256 == inputs && receipt.source_files == source_files
            && receipt.missing_attachments == missing_attachments
        {
            let expected: BTreeSet<_> = records.iter().flat_map(|record| {
                std::iter::once(record.id.clone()).chain(record.requirements().map(|(id, _)| id))
            }).collect();
            if receipt.v != 2 || *path != receipt_path || receipt.import != import
                || receipt.ids != ids || receipt.items.len() != expected.len()
                || receipt.items.iter().collect::<BTreeSet<_>>() != expected.iter().collect()
                || !receipt.commits.keys().eq(expected.iter())
            {
                return Err(unreadable());
            }
            for (id, commit) in &receipt.commits {
                format::safe_id(id).map_err(|_| unreadable())?;
                if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                    return Err(unreadable());
                }
                let reference = format!("refs/heads/task/{id}");
                let lost = || ImportError::Changed(format!("`{reference}` no longer reaches its imported commit; repair before rerunning import"));
                let tip = git.ref_target(&reference)?.ok_or_else(lost)?;
                if git.object_kind(commit)?.as_deref() != Some("commit")
                    || !git.output(&["merge-base", "--is-ancestor", commit, &tip])?.status.success()
                {
                    return Err(lost());
                }
            }
            return Ok(Outcome::Applied(ImportReport {
                import: receipt.import.clone(),
                receipt: path.clone(),
                receipt_commit: None,
                items: receipt.items.len(),
                events: receipt.events,
                requirements: receipt.requirements,
                refs: Vec::new(),
                unresolved: receipt.unresolved,
                missing_attachments: receipt.missing_attachments,
                rerun: true,
            }));
        }
        return Err(ImportError::Changed(format!(
            "the import receipt `{path}` was made from different inputs; keep it and inspect the change"
        )));
    }

    let mut plans: Vec<Plan> = Vec::new();
    let mut requirement_count = 0;
    for record in &records {
        let mut item = Item::new(record.id.clone(), &record.kind, record.title.clone());
        item.description = record.description.clone();
        item.key = record
            .value
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string);
        let mut extra = Map::new();
        extra.insert("legacy".into(), record.value.clone());
        extra.insert("legacy_file".into(), Value::String(record.path.clone()));
        if let Some(legacy) = record.value.get("id").and_then(Value::as_str) {
            extra.insert("legacy_id".into(), Value::String(legacy.into()));
        }
        item.extra = extra;
        if let Some(parent) = record.value.get("parent").and_then(Value::as_str) {
            match resolve_link(parent) {
                Some(target) => item.links.push(Link {
                    rel: "parent".into(),
                    id: target.clone(),
                    extra: Map::new(),
                }),
                None => unresolved.push(format!("{} parent {parent}", record.id)),
            }
        }
        if let Some(goal) = record.value.get("goal").and_then(Value::as_str) {
            match resolve_link(goal) {
                Some(target) => item.links.push(Link {
                    rel: "parent".into(),
                    id: target.clone(),
                    extra: Map::new(),
                }),
                None => unresolved.push(format!("{} goal {goal}", record.id)),
            }
        }
        for wait in record
            .value
            .get("waits")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            match resolve_link(wait) {
                Some(target) => item.links.push(Link {
                    rel: "requires".into(),
                    id: target.clone(),
                    extra: Map::new(),
                }),
                None => unresolved.push(format!("{} wait {wait}", record.id)),
            }
        }
        for (index, (requirement_id, line)) in record.requirements().enumerate() {
            let mut requirement =
                Item::new(requirement_id.clone(), "requirement", first_line(line));
            requirement.description = line.to_string();
            let mut requirement_extra = Map::new();
            requirement_extra.insert(
                "legacy_source".into(),
                Value::String(format!("{}:requirements[{index}]", record.path)),
            );
            requirement_extra.insert("legacy_text".into(), Value::String(line.into()));
            requirement.extra = requirement_extra;
            item.links.push(Link {
                rel: "requires".into(),
                id: requirement_id.clone(),
                extra: Map::new(),
            });
            let bytes = format::item_bytes(&requirement)
                .map_err(|error| ImportError::Invalid(error.to_string()))?;
            let path = Item::path(&requirement_id);
            plans.push(Plan {
                id: requirement_id,
                changes: vec![(path, Some(bytes))],
            });
            requirement_count += 1;
        }
        let bytes =
            format::item_bytes(&item).map_err(|error| ImportError::Invalid(error.to_string()))?;
        plans.push(Plan {
            id: record.id.clone(),
            changes: vec![(Item::path(&record.id), Some(bytes))],
        });
    }

    let mut event_count = 0;
    let mut attached = Vec::<(String, Vec<(String, Option<Vec<u8>>)>)>::new();
    for (index, value) in legacy_events.iter().enumerate() {
        let Some(object) = value.as_object() else {
            continue;
        };
        let item_id = object
            .get("uid")
            .and_then(Value::as_str)
            .filter(|uid| ids.contains_key(*uid))
            .map(str::to_string)
            .or_else(|| {
                object
                    .get("ticket")
                    .and_then(Value::as_str)
                    .and_then(|ticket| legacy_ids.get(ticket))
                    .cloned()
            });
        let Some(item_id) = item_id else { continue };
        let action = object
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("legacy");
        let note = object
            .get("note")
            .and_then(Value::as_str)
            .map(str::to_string);
        let actor = object
            .get("by")
            .and_then(|by| by.get("name"))
            .and_then(Value::as_str)
            .or_else(|| object.get("actor").and_then(Value::as_str))
            .unwrap_or("legacy")
            .to_string();
        let mut event = Event::new(action, actor, note);
        let mut extra = Map::new();
        extra.insert("legacy".into(), value.clone());
        event.extra = extra;
        let event_id = stable_id(&format!(
            "event:{index}:{}",
            sha256(serde_json::to_string(value).unwrap_or_default().as_bytes())
        ));
        let path = Item::event_path(&item_id, &event_id);
        let bytes =
            format::event_bytes(&event).map_err(|error| ImportError::Invalid(error.to_string()))?;
        if let Some(plan) = plans.iter_mut().find(|plan| plan.id == item_id) {
            plan.changes.push((path, Some(bytes)));
            event_count += 1;
        } else {
            attached.push((item_id, vec![(path, Some(bytes))]));
            event_count += 1;
        }
    }
    for (id, changes) in attached {
        if let Some(plan) = plans.iter_mut().find(|plan| plan.id == id) {
            plan.changes.extend(changes);
        }
    }

    if matches!(mode, Mode::Preview) {
        let mut schema_versions = BTreeMap::new();
        let mut goals = 0;
        for record in &records {
            let version = record.value.get("schemaVersion").and_then(Value::as_u64)
                .map(|version| version.to_string()).unwrap_or_else(|| "unknown".into());
            *schema_versions.entry(version).or_default() += 1;
            goals += usize::from(record.kind == "goal");
        }
        let refs = plans.iter().map(|plan| format!("refs/heads/task/{}", plan.id)).collect();
        estimated_bytes += plans.iter().flat_map(|plan| &plan.changes)
            .filter_map(|(_, bytes)| bytes.as_ref()).map(|bytes| bytes.len() as u64).sum::<u64>();
        return Ok(Outcome::Preview(Preview {
            baseline: base, target_ref, confirmation, schema_versions, tickets: records.len() - goals, goals,
            requirements: requirement_count, events: event_count, refs, unresolved, missing_attachments,
            estimated_bytes,
        }));
    }

    let actor = actor.ok_or_else(|| {
        ImportError::Invalid("an import needs a signed-in actor".into())
    })?;
    require_clean_import_base(&git, &base)?;
    for file in &source_files {
        if !git.tree_entry(&base, &file.path)?.is_some_and(|(mode, id)| {
            matches!(mode.as_str(), "100644" | "100755") && id == file.blob
        }) {
            return Err(ImportError::Changed(format!("save `{}` in the import baseline before importing", file.path)));
        }
    }
    let marker = (LEGACY_READ_ONLY.to_string(), Some(import.as_bytes().to_vec()));
    // Build one commit per item from the same baseline. Existing refs are never rewritten.
    let mut updates = Vec::new();
    let mut published = Vec::new();
    let mut commits = BTreeMap::new();
    let item_ids: Vec<_> = plans.iter().map(|plan| plan.id.clone()).collect();
    for mut plan in plans {
        let ref_name = format!("refs/heads/task/{}", plan.id);
        if git.ref_target(&ref_name)?.is_some() || commits.contains_key(&plan.id) {
            return Err(ImportError::Collision(format!(
                "`{ref_name}` is already claimed; import will not adopt it without a matching receipt"
            )));
        }
        plan.changes.push(marker.clone());
        let tree = git.tree_from(Some(&base), &plan.changes)?;
        let subject = format!(
            "Work Items: import {} from the legacy ticket store",
            plan.id
        );
        let message = super::actor::attributed_message(&subject, actor)
            .map_err(|error| ImportError::Invalid(error.into()))?;
        let commit = git.commit_object(&tree, std::slice::from_ref(&base), &message)?;
        commits.insert(plan.id.clone(), commit.clone());
        updates.push(RefUpdate {
            name: ref_name.clone(),
            new: commit.clone(),
            old: "0".repeat(40),
        });
        published.push((ref_name, commit));
    }

    let receipt = Receipt {
        v: 2,
        import: import.clone(),
        inputs_sha256: sha256(input_hashes.as_bytes()),
        source_files,
        ids,
        items: item_ids,
        commits,
        events: event_count,
        requirements: requirement_count,
        unresolved: unresolved.clone(),
        missing_attachments: missing_attachments.clone(),
    };
    let receipt_bytes =
        serde_json::to_vec_pretty(&receipt).map_err(|error| ImportError::Io(error.to_string()))?;
    let receipt_tree = git.tree_from(Some(&base), &[(receipt_path.clone(), Some(receipt_bytes.clone())), marker])?;
    let receipt_commit = git.commit_object(
        &receipt_tree,
        std::slice::from_ref(&base),
        &super::actor::attributed_message("Work Items: record the legacy import", actor)
            .map_err(|error| ImportError::Invalid(error.into()))?,
    )?;
    require_clean_import_base(&git, &base)?;
    if git.branch()? != branch {
        return Err(ImportError::Changed("the checked-out import branch changed; review a new preview".into()));
    }
    super::action::publish_import(&git, &RefUpdate {
        name: target_ref,
        new: receipt_commit.clone(),
        old: base,
    }, &updates)?;

    Ok(Outcome::Applied(ImportReport {
        import,
        receipt: receipt_path,
        receipt_commit: Some(receipt_commit),
        items: receipt.items.len(),
        events: event_count,
        requirements: requirement_count,
        refs: published,
        unresolved,
        missing_attachments,
        rerun: false,
    }))
}

fn require_clean_import_base(git: &Git, base: &str) -> Result<(), ImportError> {
    if git.resolve("HEAD")? != base || !git.blocking_status()?.is_empty() {
        return Err(ImportError::Changed("the project is not clean at the import baseline; save or set aside changes before importing".into()));
    }
    Ok(())
}

fn receipt_paths(git: &Git, base: &str) -> Result<Vec<String>, ImportError> {
    let paths = git.text(&["ls-tree", "-r", "-z", "--name-only", base, "--", RECEIPT_DIR])?;
    Ok(paths.split_terminator('\0').filter(|path| path.ends_with(".json")).map(str::to_string).collect())
}

fn collect_attachments(record: &Value, paths: &mut BTreeSet<String>) {
    paths.extend(record.get("attachments").and_then(Value::as_array).into_iter().flatten()
        .filter_map(Value::as_str).map(str::to_string));
}

fn read_baseline_evidence(git: &Git, root: &Path, base: &str, path: &str) -> Result<Option<(SourceFile, u64)>, ImportError> {
    if safe_path(path).is_err() || path.contains(':')
        || path.split('/').any(|name| matches!(name, "" | "." | "..") || name.eq_ignore_ascii_case(".git"))
        || (path.to_ascii_lowercase().starts_with(".intcad/") && !path.starts_with(".intcad/rounds/"))
    {
        return Ok(None);
    }
    let mut candidate = root.to_path_buf();
    let mut components = path.split('/').peekable();
    while let Some(component) = components.next() {
        candidate.push(component);
        match std::fs::symlink_metadata(&candidate) {
            Ok(meta) if (components.peek().is_some() && !meta.is_dir())
                || (components.peek().is_none() && !meta.is_file()) => return Ok(None),
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(ImportError::Io(format!("could not inspect `{path}`: {error}"))),
        }
    }
    let Some(file) = crate::project::tickets::served_file(root, path) else { return Ok(None) };
    let not_saved = || ImportError::Changed(format!("legacy evidence `{path}` differs from the saved baseline; inspect it before importing"));
    let Some((mode, blob)) = git.tree_entry(base, path)? else { return Err(not_saved()) };
    if !matches!(mode.as_str(), "100644" | "100755") {
        return Ok(None);
    }
    let saved = git.blob(base, path)?.ok_or_else(not_saved)?;
    let cap = if solidcraft_io::is_design_path(path) {
        solidcraft_io::limits::Kind::Design.limit()
    } else {
        MAX_LEGACY_BYTES
    };
    let current = read_legacy_bytes(root, &file, cap)?;
    if saved != current {
        if current.windows(2).any(|pair| pair == b"\r\n")
            && current.iter().enumerate()
                .filter(|(index, byte)| **byte != b'\r' || current.get(index + 1) != Some(&b'\n'))
                .map(|(_, byte)| byte).eq(saved.iter())
        {
            return Err(ImportError::Changed(format!(
                "legacy evidence `{path}` differs only in line endings; check it out without conversion to verify the exact saved bytes"
            )));
        }
        return Err(not_saved());
    }
    Ok(Some((SourceFile { path: path.into(), sha256: sha256(&saved), blob }, saved.len() as u64)))
}

struct Plan {
    id: String,
    changes: Vec<(String, Option<Vec<u8>>)>,
}

#[derive(Clone, Debug)]
struct LegacyRecord {
    id: String,
    kind: String,
    title: String,
    description: String,
    value: Value,
    path: String,
}

impl LegacyRecord {
    fn requirements(&self) -> impl Iterator<Item = (String, &str)> {
        self.value.get("requirements").and_then(Value::as_array).into_iter().flatten()
            .filter_map(Value::as_str).enumerate()
            .map(|(index, line)| (stable_id(&format!("requirement:{}:{index}", self.id)), line))
    }
}

const MAX_LEGACY_BYTES: u64 = 64 * 1024 * 1024;

fn read_legacy_bytes(root: &Path, path: &Path, cap: u64) -> Result<Vec<u8>, ImportError> {
    read_contained_worktree_file(root, path, Some(cap)).map_err(|error| {
        let text = error.to_string();
        if text.contains("larger than") {
            ImportError::Io(format!(
                "`{}` is larger than the {} MiB legacy Work Items limit",
                path.display(),
                cap / (1024 * 1024)
            ))
        } else {
            ImportError::Io(text)
        }
    })
}

fn read_legacy(root: &Path, folder: &Path) -> Result<Vec<(String, Vec<u8>)>, ImportError> {
    let mut files = Vec::new();
    let entries = std::fs::read_dir(folder).map_err(|error| ImportError::Io(error.to_string()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        let stem = name.trim_end_matches(".json");
        if stem.is_empty() || stem == "index" {
            continue;
        }
        let bytes = read_legacy_bytes(root, &path, MAX_LEGACY_BYTES)?;
        let relative = format!("{LEGACY_DIR}/{name}");
        safe_path(&relative)?;
        files.push((relative, bytes));
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(files)
}

fn first_line(text: &str) -> String {
    let line = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("Requirement")
        .trim();
    line.chars().take(72).collect()
}

fn sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A deterministic lowercase UUID-shaped id from a seed, so a rerun maps the same concept to the
/// same id without counting branches.
fn stable_id(seed: &str) -> String {
    let digest = Sha256::digest(seed.as_bytes());
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// Preview with the same parser and plan builder as import, without writing or locking.
pub fn preview(root: &Path) -> Result<Preview, ImportError> {
    match run(root, Mode::Preview, None)? {
        Outcome::Preview(preview) => Ok(preview),
        Outcome::Applied(_) => unreachable!("preview mode"),
    }
}
