//! Definition writes dedicated to the native Tickets host.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, value::{RawValue, to_raw_value}};
use sha2::{Digest, Sha256};

use crate::project::tickets::{Host, MAX_TEXT, MAX_TITLE};

use super::{
    ActionError, Discovery, Git, GitError, Item, Lock, WorkItems, WorkItemsError,
    actor::Actor, action, format,
    git::{DefinitionRefError, RefUpdate, Version},
};

// We read each acknowledgement while stdin is still open. Git 2.34.0's
// release notes record the update-ref --stdin flush/deadlock fix. One-shot
// writers and readers don't need this feature-specific floor.
pub const MIN_TRANSACTION_GIT: Version = Version(2, 34, 0);

/// The largest whole-design volume a person may type, in mm³ (a cubic metre is
/// 1e9 mm³). The Engine measures millimetres; a larger bound is a typo, not a check.
pub const MAX_VOLUME_MM3: f64 = 1.0e12;

const REQUIREMENT_PATH: &str = "choose a design file named in the project manifest and present at the goal revision";

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DefinitionPin {
    pub reference: String,
    pub tip: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DefinitionKind {
    Goal,
    Ticket,
    Requirement,
    Decision,
}

impl DefinitionKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Goal => "goal",
            Self::Ticket => "ticket",
            Self::Requirement => "requirement",
            Self::Decision => "decision",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CreateDefinition {
    pub base: DefinitionPin,
    pub kind: DefinitionKind,
    pub title: String,
    pub description: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EditDefinition {
    pub item: String,
    pub target: DefinitionPin,
    pub title: String,
    pub description: String,
}

/// The single typed requirement Decision 6 allows: one whole-design volume bound
/// linked from a goal. Title, model path and maximum are the person's whole input.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AddVolumeRequirement {
    pub item: String,
    pub target: DefinitionPin,
    pub title: String,
    pub path: String,
    pub max_mm3: f64,
}

/// The goal's requirement, as the page displays it from the pinned tip.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VolumeRequirement {
    pub id: String,
    pub title: String,
    pub path: String,
    pub max_mm3: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct RequirementReceipt {
    pub request: String,
    #[serde(flatten)]
    pub result: RequirementResult,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RequirementResult {
    Recorded {
        item: String,
        requirement: String,
        reference: String,
        commit: String,
    },
    Stale,
    Refused {
        error: super::PageError,
        /// The typed identity refusal flag the page reads; never present on other refusals.
        identity: bool,
    },
    Uncertain {
        #[serde(flatten)]
        publication: RequirementEvidence,
        error: super::PageError,
    },
}

impl RequirementResult {
    pub(super) fn refused(reason: super::RefusalReason, message: impl Into<String>) -> Self {
        Self::Refused { error: super::PageError::refused(reason, message), identity: false }
    }

    pub(super) fn refused_error(error: &WorkItemsError) -> Self {
        Self::Refused { error: super::PageError::of_work_items(error), identity: error.is_identity() }
    }

    pub(super) fn reconcile(&mut self, git: &Git) {
        if let Self::Uncertain { publication, .. } = self
            && publication.is_exact_tip(git)
        {
            *self = publication.recorded();
        }
    }
}

/// A prepared requirement commit verified before Git was asked to publish it.
#[derive(Clone, Debug, Serialize)]
pub struct RequirementEvidence {
    pub(super) item: String,
    pub(super) requirement: String,
    pub(super) reference: String,
    pub(super) commit: String,
    #[serde(skip)]
    pub(super) parent: String,
    #[serde(skip)]
    pub(super) goal_blob: String,
    #[serde(skip)]
    pub(super) requirement_blob: String,
}

impl RequirementEvidence {
    fn is_exact_tip(&self, git: &Git) -> bool {
        let expected = format!("{}\0{}\0", self.reference, self.commit);
        git.text(&["for-each-ref", "--format=%(refname)%00%(objectname)%00%(symref)", &self.reference])
            .is_ok_and(|target| target == expected)
            && git.parents(&self.commit).is_ok_and(|parents| parents == [self.parent.as_str()])
            && git.tree_entry(&self.commit, &Item::path(&self.item))
                .is_ok_and(|entry| entry.is_some_and(|(mode, blob)| mode == "100644" && blob == self.goal_blob))
            && git.tree_entry(&self.commit, &Item::path(&self.requirement))
                .is_ok_and(|entry| entry.is_some_and(|(mode, blob)| mode == "100644" && blob == self.requirement_blob))
    }

    fn is_ref_published(&self, git: &Git) -> bool {
        git.ref_published(&self.reference, &self.commit).unwrap_or(false)
    }

    fn recorded(&self) -> RequirementResult {
        RequirementResult::Recorded {
            item: self.item.clone(),
            requirement: self.requirement.clone(),
            reference: self.reference.clone(),
            commit: self.commit.clone(),
        }
    }
}

#[derive(Clone, Serialize)]
pub struct DefinitionReceipt {
    pub request: String,
    pub operation: DefinitionOperation,
    #[serde(flatten)]
    pub result: DefinitionResult,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DefinitionOperation {
    Create,
    Edit,
}

#[derive(Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DefinitionResult {
    Recorded {
        item: String,
        reference: String,
        commit: String,
        /// The account id, or the agent acting for it, in the same form as the page's self actor.
        actor: String,
    },
    /// A multi-record create can be reconciled by reusing its reserved request IDs.
    Unverified { error: super::PageError },
    Absent,
    /// Some of the request's records exist without its goal. The person finishes this same
    /// request; `recorded` names what already exists, so nothing is recorded twice.
    Partial { recorded: Vec<String> },
    Stale,
    Refused {
        error: super::PageError,
        /// The typed identity refusal flag the page reads; never present on other refusals.
        identity: bool,
    },
    Uncertain {
        #[serde(flatten)]
        publication: PublicationEvidence,
        error: super::PageError,
    },
}

impl DefinitionResult {
    pub(super) fn refused(reason: super::RefusalReason, message: impl Into<String>) -> Self {
        Self::Refused { error: super::PageError::refused(reason, message), identity: false }
    }

    pub(super) fn refused_error(error: &WorkItemsError) -> Self {
        Self::Refused { error: super::PageError::of_work_items(error), identity: error.is_identity() }
    }

    pub(super) fn reconcile(&mut self, git: &Git) {
        if let Self::Uncertain { publication, .. } = self
            && publication.is_exact_tip(git)
        {
            *self = publication.recorded();
        }
    }
}

/// A candidate prepared and verified before Git was asked to publish it.
#[derive(Clone, Serialize)]
pub struct PublicationEvidence {
    pub(super) item: String,
    pub(super) reference: String,
    pub(super) commit: String,
    #[serde(skip)]
    pub(super) parent: String,
    #[serde(skip)]
    pub(super) blob: String,
    /// Who wrote the candidate; kept out of the uncertain receipt, whose shape stays unchanged.
    #[serde(skip)]
    pub(super) actor: String,
}

impl PublicationEvidence {
    fn is_exact_tip(&self, git: &Git) -> bool {
        // The candidate's sole change was verified before sending commit.
        // Verify the exact direct ref, not just an equivalent tree or blob
        // on another commit (nor an alias that now resolves to this commit).
        let expected = format!("{}\0{}\0", self.reference, self.commit);
        git.text(&["for-each-ref", "--format=%(refname)%00%(objectname)%00%(symref)", &self.reference])
            .is_ok_and(|target| target == expected)
            && git.parents(&self.commit).is_ok_and(|parents| parents == [self.parent.as_str()])
            && git.tree_entry(&self.commit, &Item::path(&self.item))
                .is_ok_and(|entry| entry.is_some_and(|(mode, blob)| mode == "100644" && blob == self.blob))
    }

    fn is_ref_published(&self, git: &Git) -> bool {
        git.ref_published(&self.reference, &self.commit).unwrap_or(false)
    }

    fn recorded(&self) -> DefinitionResult {
        DefinitionResult::Recorded {
            item: self.item.clone(), reference: self.reference.clone(),
            commit: self.commit.clone(), actor: self.actor.clone(),
        }
    }
}

pub(super) fn finish_publication(
    git: &Git, publication: PublicationEvidence, result: Result<(), DefinitionRefError>,
) -> DefinitionResult {
    let error = match result {
        Err(DefinitionRefError::BeforeCommit(error)) => {
            return DefinitionResult::Refused { error: super::PageError::of_git(&error), identity: error.is_identity() }
        }
        Err(DefinitionRefError::PossiblyCommitted(error)) => {
            if publication.is_ref_published(git) {
                return publication.recorded();
            }
            super::PageError::interrupted(format!("{error}; refresh to verify the local branch before retrying"))
        }
        Ok(()) if publication.is_exact_tip(git) || publication.is_ref_published(git) => return publication.recorded(),
        Ok(()) => super::PageError::interrupted(
            "Git acknowledged publication, but the exact local definition could not be verified; refresh before retrying",
        ),
    };
    DefinitionResult::Uncertain { publication, error }
}

#[derive(Serialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub(super) enum Request {
    Create(CreateDefinition),
    Edit(EditDefinition),
}

impl Request {
    pub(super) fn operation(&self) -> DefinitionOperation {
        match self {
            Self::Create(_) => DefinitionOperation::Create,
            Self::Edit(_) => DefinitionOperation::Edit,
        }
    }

    pub(super) fn pin(&self) -> &DefinitionPin {
        match self {
            Self::Create(draft) => &draft.base,
            Self::Edit(draft) => &draft.target,
        }
    }

    fn text(&self) -> (&str, &str) {
        match self {
            Self::Create(draft) => (&draft.title, &draft.description),
            Self::Edit(draft) => (&draft.title, &draft.description),
        }
    }

    pub(super) fn fingerprint(&self, actor: &str) -> Result<[u8; 32], String> {
        let (title, description) = self.text();
        validate_title(title)?;
        if description.len() > MAX_TEXT * 4 || description.chars().count() > MAX_TEXT
            || description.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return Err(format!("a description can contain up to {MAX_TEXT} characters and no control codes"));
        }
        let pin = self.pin();
        if pin.reference.len() > 1024 || !pin.reference.starts_with("refs/heads/")
            || !matches!(pin.tip.len(), 40 | 64) || !pin.tip.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err("a local branch and full commit ID are required".into());
        }
        if let Self::Edit(draft) = self
            && (draft.item.len() > 128 || format::safe_id(&draft.item).is_err())
        {
            return Err("a valid Work Item ID is required".into());
        }
        let bytes = serde_json::to_vec(&(actor, self)).map_err(|error| error.to_string())?;
        Ok(Sha256::digest(bytes).into())
    }
}

pub(super) fn actor(host: &Host) -> Result<&str, &'static str> {
    let actor = host.account.as_ref().filter(|_| host.enabled).map(|person| person.account.trim());
    actor.filter(|actor| !actor.is_empty() && actor.len() <= 1024 && !actor.chars().any(char::is_control))
        .ok_or("sign in to record a Work Item definition")
}

fn validate_title(title: &str) -> Result<(), String> {
    if title.len() > MAX_TITLE * 4 || title.chars().count() > MAX_TITLE
        || title.trim().is_empty() || title.chars().any(char::is_control)
    {
        return Err(format!("a title must be one nonempty line of up to {MAX_TITLE} characters"));
    }
    Ok(())
}

impl AddVolumeRequirement {
    pub(super) fn fingerprint(&self, actor: &str) -> Result<[u8; 32], String> {
        self.validate()?;
        let bytes = serde_json::to_vec(&(actor, self)).map_err(|error| error.to_string())?;
        Ok(Sha256::digest(bytes).into())
    }

    fn validate(&self) -> Result<(), String> {
        if self.item.len() > 128 || format::safe_id(&self.item).is_err() {
            return Err("a valid Work Item ID is required".into());
        }
        let target = &self.target;
        if target.reference.len() > 1024 || !target.reference.starts_with("refs/heads/")
            || !matches!(target.tip.len(), 40 | 64) || !target.tip.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err("a local branch and full commit ID are required".into());
        }
        validate_title(&self.title)?;
        if !canonical_project_path(&self.path) {
            return Err(REQUIREMENT_PATH.into());
        }
        if !self.max_mm3.is_finite() || self.max_mm3 <= 0.0 || self.max_mm3 > MAX_VOLUME_MM3 {
            return Err(format!(
                "a maximum volume must be greater than 0 and at most {} mm³",
                MAX_VOLUME_MM3
            ));
        }
        Ok(())
    }
}

fn refused(error: impl Into<String>) -> WorkItemsError {
    ActionError::refused(super::RefusalReason::InvalidInput, error).into()
}

fn symbolic_target(git: &Git, name: &str) -> Result<Option<String>, GitError> {
    let output = git.output(&["symbolic-ref", "--quiet", "--no-recurse", name])?;
    match output.status.code() {
        Some(0) => String::from_utf8(output.stdout).map(|value| Some(value.trim_end_matches(['\r', '\n']).into()))
            .map_err(|_| GitError::Repository("the symbolic Git reference is not UTF-8".into())),
        Some(1) => Ok(None),
        _ => Err(GitError::Repository(format!("could not inspect Git reference `{name}`"))),
    }
}

fn require_transaction_git(version: Version) -> Result<(), WorkItemsError> {
    if version < MIN_TRANSACTION_GIT {
        return Err(refused(format!("recording definitions requires Git {MIN_TRANSACTION_GIT} or newer")));
    }
    Ok(())
}

pub(super) fn available(git: &Git) -> Result<(), WorkItemsError> {
    require_transaction_git(git.version())?;
    if git.is_partial_clone()? {
        return Err(refused("recording definitions requires a complete local repository, not a partial clone"));
    }
    let unsafe_config = git.unsafe_configuration()?;
    if !unsafe_config.is_empty() {
        return Err(ActionError::UnsafeConfiguration(unsafe_config).into());
    }
    action::require_no_publication_hooks(git)?;
    if action::checkout_operation_active(git)? {
        return Err(refused("finish the in-progress Git operation before recording a definition"));
    }
    Ok(())
}

pub(super) fn create_base(git: &Git) -> Result<Option<DefinitionPin>, GitError> {
    let Some(reference) = symbolic_target(git, "HEAD")? else { return Ok(None) };
    if !reference.starts_with("refs/heads/") || symbolic_target(git, &reference)?.is_some() {
        return Ok(None);
    }
    let Some(tip) = git.ref_target(&reference)? else { return Ok(None) };
    if git.object_kind(&tip)?.as_deref() != Some("commit") {
        return Ok(None);
    }
    // A goal's own copy (its task branch, a contribution from it, a child's branch) carries
    // the goal's work; new work starts from the destination, not from someone's copy. The
    // branch says whose copy it is: a destination may hold a delivered goal and still take
    // new work.
    if checkout_goal(git, &reference, &tip)?.is_some() {
        return Ok(None);
    }
    Ok(Some(DefinitionPin { reference, tip }))
}

/// The id of the goal whose copy the checked-out branch is, or `None` for a destination.
pub fn goal_copy_id(git: &Git, reference: &str, tip: &str) -> Result<Option<String>, GitError> {
    let item = if let Some(id) = reference.strip_prefix("refs/heads/task/") {
        id
    } else if let Some(rest) = reference.strip_prefix("refs/heads/work/") {
        rest.split('/').next().unwrap_or_default()
    } else {
        return Ok(None);
    };
    if item.is_empty() {
        return Ok(None);
    }
    let mut pending = vec![item.to_owned()];
    let mut seen = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        let Some(found) = definition_at(git, tip, &id)? else { continue };
        if found.kind == "goal" {
            return Ok(Some(found.id));
        }
        pending.extend(found.links.into_iter().filter(|link| link.rel == "parent").map(|link| link.id));
    }
    Ok(None)
}

/// The goal whose copy the checked-out branch is, decided from the branch name and the
/// definition it names at the tip. A goal's own task branch, a child's branch whose parent
/// chain reaches a goal, and a contribution copy of either are goal copies; any other branch,
/// including a destination whose tree holds delivered goals, is not. Only tips are read.
fn checkout_goal(git: &Git, reference: &str, tip: &str) -> Result<Option<String>, GitError> {
    let item = if let Some(id) = reference.strip_prefix("refs/heads/task/") {
        id
    } else if let Some(rest) = reference.strip_prefix("refs/heads/work/") {
        rest.split('/').next().unwrap_or_default()
    } else {
        return Ok(None);
    };
    if item.is_empty() {
        return Ok(None);
    }
    let mut pending = vec![item.to_owned()];
    let mut seen = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        let Some(found) = definition_at(git, tip, &id)? else { continue };
        if found.kind == "goal" {
            return Ok(Some(found.title));
        }
        pending.extend(found.links.into_iter().filter(|link| link.rel == "parent").map(|link| link.id));
    }
    Ok(None)
}

/// One definition at one tip, when the tree holds a readable one.
fn definition_at(git: &Git, tip: &str, id: &str) -> Result<Option<Item>, GitError> {
    format::safe_id(id).map_err(|error| GitError::Repository(error.to_string()))?;
    let Some(bytes) = git.blob(tip, &Item::path(id))? else { return Ok(None) };
    Ok(format::parse_item(&bytes).ok())
}

pub(super) fn edit_target(git: &Git, discovery: &Discovery) -> Result<Option<DefinitionPin>, WorkItemsError> {
    let reference = WorkItems::task_ref_for(&discovery.id);
    let Some(local) = discovery.found.iter().find(|found| found.ref_name == reference
        && found.item.as_ref().is_some_and(Item::editable)) else { return Ok(None) };
    if discovery.divergent() || discovery.found.iter().any(|found| found.error.is_some()) {
        return Ok(None);
    }
    for found in &discovery.found {
        if symbolic_target(git, &found.ref_name)?.is_some() {
            return Ok(None);
        }
    }
    if git.object_kind(&local.tip)?.as_deref() != Some("commit")
        || !git.tree_entry(&local.tip, &Item::path(&discovery.id))?.is_some_and(|(mode, _)| mode == "100644")
        || action::current_ref(git, &reference)
    {
        return Ok(None);
    }
    action::ensure_target_checkout(git, &reference)?;
    Ok(Some(DefinitionPin { reference, tip: local.tip.clone() }))
}

fn verify_candidate(git: &Git, commit: &str, parent: &str, path: &str, bytes: &[u8]) -> Result<(), WorkItemsError> {
    let changed = git.output(&["diff-tree", "--no-commit-id", "--name-only", "--no-renames", "-r", "-z", parent, commit])?;
    if git.parents(commit)? != [parent]
        || !changed.status.success() || changed.stdout.strip_suffix(b"\0") != Some(path.as_bytes())
        || !git.tree_entry(commit, path)?.is_some_and(|(mode, _)| mode == "100644")
        || git.blob(commit, path)?.as_deref() != Some(bytes)
    {
        return Err(refused("the prepared commit did not contain exactly the requested definition change"));
    }
    Ok(())
}

fn edit_bytes(git: &Git, id: &str, parent: &str, path: &str, title: &str, description: &str) -> Result<Vec<u8>, WorkItemsError> {
    let original = git.blob(parent, path)?.ok_or_else(|| refused("no definition at the pinned revision"))?;
    let item = format::parse_item(&original)?;
    if item.id != id || !item.editable() {
        return Err(refused("the pinned definition is not editable"));
    }
    if item.title == title && item.description == description {
        return Err(refused("the title and description have not changed"));
    }
    // Patch the original document, not a reserialized Item: optional members
    // can be explicitly present, and unrelated members must stay intact.
    let mut document: BTreeMap<String, Box<RawValue>> =
        serde_json::from_slice(&original).map_err(format::FormatError::from)?;
    if item.title != title {
        document.insert("title".into(), to_raw_value(title).map_err(format::FormatError::from)?);
    }
    if item.description != description {
        document.insert("description".into(), to_raw_value(description).map_err(format::FormatError::from)?);
    }
    let mut bytes = serde_json::to_vec_pretty(&document).map_err(format::FormatError::from)?;
    bytes.push(b'\n');
    Ok(bytes)
}

#[derive(Deserialize)]
struct ManifestDesigns {
    #[serde(default)]
    designs: Vec<String>,
}

/// The most design files the requirement form offers. A manifest is untrusted text; beyond this
/// bound the list stops rather than building an unbounded page.
const MAX_REQUIREMENT_MODELS: usize = 256;

/// The canonical project-path rule the closure's `check::pin_inputs` applies to a model path:
/// a repository-relative sequence of ordinary components, at most 1,024 UTF-8 bytes, with no
/// colon at all (Windows normalizes it away elsewhere, and closure rejects it on every platform).
pub(super) fn canonical_project_path(path: &str) -> bool {
    path.len() <= 1024
        && !path.contains(':')
        && action::safe_path(path).is_ok()
        && path.split('/').all(|component| !matches!(component, "" | "." | ".."))
}

/// The project manifest's design files that are regular files at `tip`, in
/// manifest order. A select offers only these; free text is never accepted.
pub(super) fn requirement_models(git: &Git, tip: &str) -> Result<Vec<String>, GitError> {
    let manifest_path = format!("{}/{}", crate::project::FOLDER, crate::project::MANIFEST);
    let Some((mode, blob)) = git.tree_entry(tip, &manifest_path)? else { return Ok(Vec::new()) };
    if mode != "100644" {
        return Ok(Vec::new());
    }
    let bytes = git.history_blob(&blob)?;
    let Ok(text) = std::str::from_utf8(&bytes) else { return Ok(Vec::new()) };
    let Ok(manifest) = toml::from_str::<ManifestDesigns>(text) else { return Ok(Vec::new()) };
    let mut models = Vec::new();
    for design in manifest.designs {
        if models.len() == MAX_REQUIREMENT_MODELS {
            break;
        }
        if !canonical_project_path(&design)
            || design == manifest_path
            || design.starts_with(&format!("{}/", crate::project::FOLDER))
            || models.contains(&design)
        {
            continue;
        }
        if git.tree_entry(tip, &design)?.is_some_and(|(mode, _)| matches!(mode.as_str(), "100644" | "100755")) {
            models.push(design);
        }
    }
    Ok(models)
}

/// A goal closure can accept only a standalone goal (no description, no other links, no extra
/// fields) with exactly one volume requirement. The authoring form refuses the same goals with
/// the same reason, so it never offers an Add that the closure would reject.
pub(super) fn requirement_admission(git: &Git, tip: &str, id: &str) -> Result<(), WorkItemsError> {
    let path = Item::path(id);
    let bytes = git.blob(tip, &path)?.ok_or_else(|| refused("no goal definition at the pinned revision"))?;
    let goal = format::parse_item(&bytes)?;
    if goal.id != id || goal.kind != "goal" || !goal.editable() {
        return Err(refused("the pinned item is not an editable goal"));
    }
    if !goal.description.trim().is_empty() {
        return Err(refused(
            "closure accepts only a standalone goal; remove its description or close it outside this form",
        ));
    }
    if !goal.links.is_empty() {
        return Err(refused(
            "closure accepts exactly one volume requirement link; this goal already has links",
        ));
    }
    if !goal.extra.is_empty() {
        return Err(refused(
            "closure accepts only a standalone goal; this goal has additional fields",
        ));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VolumeLimit {
    path: String,
    max_mm3: f64,
}

#[derive(Deserialize)]
struct TypedVolumeRequirement {
    volume_limit: VolumeLimit,
}

/// The goal's single displayed volume requirement, read from the exact tip.
pub(super) fn volume_requirement(git: &Git, tip: &str, goal: &str) -> Result<Option<VolumeRequirement>, WorkItemsError> {
    let path = Item::path(goal);
    let Some(goal_bytes) = git.blob(tip, &path)? else { return Ok(None) };
    let goal = format::parse_item(&goal_bytes)?;
    if goal.kind != "goal" {
        return Ok(None);
    }
    let Some(link) = goal.links.iter().find(|link| link.rel == "requires") else { return Ok(None) };
    let requirement_path = Item::path(&link.id);
    let Some(requirement_bytes) = git.blob(tip, &requirement_path)? else { return Ok(None) };
    let requirement = format::parse_item(&requirement_bytes)?;
    if requirement.id != link.id || requirement.kind != "requirement" {
        return Ok(None);
    }
    let Ok(TypedVolumeRequirement { volume_limit: limit }) =
        serde_json::from_slice::<TypedVolumeRequirement>(&requirement_bytes)
    else {
        return Ok(None);
    };
    // Only closure's exact shape is shown as a requirement: no description, no other links and
    // no extra fields beyond the typed limit. Anything else is not what a review would accept.
    if !requirement.links.is_empty()
        || !requirement.description.trim().is_empty()
        || requirement.extra.len() != 1
        || !canonical_project_path(&limit.path)
    {
        return Ok(None);
    }
    if !limit.max_mm3.is_finite() || limit.max_mm3 < 0.0 {
        return Ok(None);
    }
    Ok(Some(VolumeRequirement {
        id: requirement.id,
        title: requirement.title,
        path: limit.path,
        max_mm3: limit.max_mm3,
    }))
}

/// Add the single `requires` edge to the goal document without reserializing
/// its other members; an absent `links` member is added, an existing array is
/// appended to and keeps every other link's raw bytes.
fn add_requires_bytes(original: &[u8], id: &str, requirement: &str) -> Result<Vec<u8>, WorkItemsError> {
    let item = format::parse_item(original)?;
    if item.id != id || item.kind != "goal" || !item.editable() {
        return Err(refused("the pinned item is not an editable goal"));
    }
    if item.links.iter().any(|link| link.rel == "requires") {
        return Err(refused("one requirement per goal in this release"));
    }
    let mut document: BTreeMap<String, Box<RawValue>> =
        serde_json::from_slice(original).map_err(format::FormatError::from)?;
    let mut links: Vec<Box<RawValue>> = match document.get("links") {
        Some(raw) if raw.get() == "null" => Vec::new(),
        Some(raw) => serde_json::from_str(raw.get()).map_err(format::FormatError::from)?,
        None => Vec::new(),
    };
    links.push(to_raw_value(&json!({"rel": "requires", "id": requirement})).map_err(format::FormatError::from)?);
    document.insert("links".into(), to_raw_value(&links).map_err(format::FormatError::from)?);
    let mut bytes = serde_json::to_vec_pretty(&document).map_err(format::FormatError::from)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn verify_requirement_candidate(
    git: &Git, commit: &str, parent: &str, goal_path: &str, goal_bytes: &[u8],
    requirement_path: &str, requirement_bytes: &[u8],
) -> Result<(), WorkItemsError> {
    let changed = git.output(&["diff-tree", "--no-commit-id", "--name-only", "--no-renames", "-r", "-z", parent, commit])?;
    let mut expected = [goal_path, requirement_path];
    expected.sort_unstable();
    if git.parents(commit)? != [parent]
        || !changed.status.success()
        || changed.stdout != format!("{}\0{}\0", expected[0], expected[1]).as_bytes()
        || git.blob(commit, goal_path)?.as_deref() != Some(goal_bytes)
        || git.blob(commit, requirement_path)?.as_deref() != Some(requirement_bytes)
        || !git.tree_entry(commit, goal_path)?.is_some_and(|(mode, _)| mode == "100644")
        || !git.tree_entry(commit, requirement_path)?.is_some_and(|(mode, _)| mode == "100644")
    {
        return Err(refused("the prepared commit did not contain exactly the requested requirement change"));
    }
    Ok(())
}

fn finish_requirement_publication(
    git: &Git, publication: RequirementEvidence, result: Result<(), DefinitionRefError>,
) -> RequirementResult {
    let error = match result {
        Err(DefinitionRefError::BeforeCommit(error)) => {
            return RequirementResult::Refused { error: super::PageError::of_git(&error), identity: error.is_identity() }
        }
        Err(DefinitionRefError::PossiblyCommitted(error)) => {
            if publication.is_ref_published(git) {
                return publication.recorded();
            }
            super::PageError::interrupted(format!("{error}; refresh to verify the local branch before retrying"))
        }
        Ok(()) if publication.is_exact_tip(git) || publication.is_ref_published(git) => return publication.recorded(),
        Ok(()) => super::PageError::interrupted(
            "Git acknowledged publication, but the exact local definition could not be verified; refresh before retrying",
        ),
    };
    RequirementResult::Uncertain { publication, error }
}

pub(super) fn record_requirement(
    store: &WorkItems, actor: &Actor, draft: &AddVolumeRequirement,
) -> Result<RequirementResult, WorkItemsError> {
    draft.validate().map_err(refused)?;
    let git = store.git().operation();
    let git = &git;
    let _lock = Lock::acquire(git)?;
    available(git)?;
    action::require_no_unfinished_action(git)?;
    let head = git.resolve("HEAD")?;
    let reference = WorkItems::task_ref_for(&draft.item);
    if draft.target.reference != reference || symbolic_target(git, &reference)?.is_some() {
        return Err(refused("only the canonical local task branch can take a requirement"));
    }
    match git.ref_target(&reference)?.as_deref() {
        Some(tip) if tip == draft.target.tip => {}
        Some(_) => return Ok(RequirementResult::Stale),
        None => return Err(refused("the local task branch does not exist")),
    }
    let parent = draft.target.tip.as_str();
    git.require_identity()?;
    let goal_path = Item::path(&draft.item);
    let goal_original = git.blob(parent, &goal_path)?
        .ok_or_else(|| refused("no goal definition at the pinned revision"))?;
    let goal = format::parse_item(&goal_original)?;
    if goal.id != draft.item || goal.kind != "goal" || !goal.editable() {
        return Err(refused("the pinned item is not an editable goal"));
    }
    if goal.links.iter().any(|link| link.rel == "requires") {
        return Err(refused("one requirement per goal in this release"));
    }
    // The same admission the form used: a described goal, another link or an extra field is
    // not a shape closure accepts, so no requirement is written for it.
    requirement_admission(git, parent, &draft.item)?;
    if !requirement_models(git, parent)?.iter().any(|model| model == &draft.path) {
        return Err(refused(REQUIREMENT_PATH));
    }
    let requirement = format::new_id();
    let requirement_path = Item::path(&requirement);
    if git.tree_entry(parent, &requirement_path)?.is_some() {
        return Err(refused("the new Work Item ID already exists"));
    }
    let goal_bytes = add_requires_bytes(&goal_original, &draft.item, &requirement)?;
    let mut rule = Item::new(requirement.clone(), "requirement", draft.title.trim().into());
    rule.extra.insert("volume_limit".into(), json!({"path": draft.path, "max_mm3": draft.max_mm3}));
    let requirement_bytes = format::item_bytes(&rule)?;
    super::policy::authorize(
        actor,
        &super::policy::Change::Create { kind: "requirement", after: &requirement_bytes },
    )
    .map_err(|refusal| refused(refusal.to_string()))?;
    let tree = git.record_tree(parent, &[(&goal_path, &goal_bytes), (&requirement_path, &requirement_bytes)])?;
    let message = format!("Work Items: add volume requirement\n\n{}", actor.trailers());
    let commit = git.definition_commit(&tree, parent, &message)?;
    verify_requirement_candidate(git, &commit, parent, &goal_path, &goal_bytes, &requirement_path, &requirement_bytes)?;
    let evidence = RequirementEvidence {
        item: draft.item.clone(),
        requirement,
        reference: reference.clone(),
        commit: commit.clone(),
        parent: parent.into(),
        goal_blob: git.hash_blob(&goal_bytes)?,
        requirement_blob: git.hash_blob(&requirement_bytes)?,
    };
    let update = RefUpdate { name: reference.clone(), new: commit, old: parent.into() };
    let publish = publish_prepared(git, &update, &head, None);
    if matches!(&publish, Err(DefinitionRefError::BeforeCommit(_)))
        && git.ref_target(&reference).is_ok_and(|tip| tip.as_deref().is_some_and(|tip| tip != parent))
    {
        return Ok(RequirementResult::Stale);
    }
    Ok(finish_requirement_publication(git, evidence, publish))
}

pub(super) fn record(store: &WorkItems, actor: &Actor, request: &Request) -> Result<DefinitionResult, WorkItemsError> {
    let git = store.git().operation();
    let git = &git;
    let _lock = Lock::acquire(git)?;
    available(git)?;
    action::require_no_unfinished_action(git)?;
    git.require_identity()?;
    let head = git.resolve("HEAD")?;
    let pin = request.pin();
    let parent = pin.tip.as_str();
    let (title, description) = request.text();
    let title = title.trim();
    let (id, bytes, creates, message) = match request {
        Request::Create(draft) => {
            if let Some(title) = checkout_goal(git, &pin.reference, parent)? {
                return Ok(DefinitionResult::refused(super::RefusalReason::NewWorkFromMain,
                    format!("the open copy belongs to the goal ‘{title}’; create new work from the destination")));
            }
            if head != parent || create_base(git)?.as_ref() != Some(pin) {
                return Ok(DefinitionResult::Stale);
            }
            let id = format::new_id();
            let discovered = store.discover()?;
            if discovered.iter().any(|entry| entry.id == id) || git.tree_entry(parent, &Item::path(&id))?.is_some() {
                return Err(refused("the new Work Item ID already exists"));
            }
            let keys = discovered.iter().flat_map(|entry| &entry.found)
                .filter_map(|found| found.item.as_ref()?.key.clone()).collect::<Vec<_>>();
            let kind = draft.kind.as_str();
            let mut item = Item::new(id.clone(), kind, title.into());
            item.key = Some(format::next_key(kind, &keys));
            item.description = description.into();
            let bytes = format::item_bytes(&item)?;
            super::policy::authorize(actor, &super::policy::Change::Create { kind, after: &bytes })
                .map_err(|refusal| refused(refusal.to_string()))?;
            (id, bytes, true, "create")
        }
        Request::Edit(draft) => {
            let canonical = WorkItems::task_ref_for(&draft.item);
            if canonical != pin.reference || symbolic_target(git, &canonical)?.is_some() {
                return Err(refused("only the canonical local task branch can be edited"));
            }
            match git.ref_target(&canonical)?.as_deref() {
                Some(tip) if tip == parent => {},
                Some(_) => return Ok(DefinitionResult::Stale),
                None => return Err(refused("the local task branch does not exist")),
            }
            let discoveries = store.discover()?;
            let target = discoveries.iter().find(|item| item.id == draft.item)
                .map(|discovery| edit_target(git, discovery)).transpose()?.flatten();
            if target.as_ref() != Some(pin) {
                return Err(refused("select an unchecked-out local Work Item without conflicting versions or aliases"));
            }
            let before = git
                .blob(parent, &Item::path(&draft.item))?
                .ok_or_else(|| refused("the definition could not be read"))?;
            let bytes = edit_bytes(git, &draft.item, parent, &Item::path(&draft.item), title, description)?;
            super::policy::authorize(
                actor,
                &super::policy::Change::Edit { before: &before, after: &bytes },
            )
            .map_err(|refusal| refused(refusal.to_string()))?;
            (draft.item.clone(), bytes, false, "edit")
        }
    };
    let path = Item::path(&id);
    let reference = WorkItems::task_ref_for(&id);
    let tree = git.definition_tree(parent, &path, &bytes)?;
    let message = format!("Work Items: {message} definition\n\n{}", actor.trailers());
    let commit = git.definition_commit(&tree, parent, &message)?;
    verify_candidate(git, &commit, parent, &path, &bytes)?;
    let blob = git.hash_blob(&bytes)?;
    let update = RefUpdate {
        name: reference.clone(), new: commit.clone(),
        old: if creates { "0".repeat(parent.len()) } else { parent.into() },
    };
    let publish = publish_prepared(git, &update, &head, creates.then_some(pin));
    if matches!(&publish, Err(DefinitionRefError::BeforeCommit(_)))
        && ((creates && create_base(git).is_ok_and(|base| base.as_ref() != Some(pin)))
            || (!creates && git.ref_target(&reference).is_ok_and(|tip| tip.as_deref().is_some_and(|tip| tip != parent))))
    {
        return Ok(DefinitionResult::Stale);
    }
    let evidence = PublicationEvidence { item: id, reference, commit, parent: parent.into(), blob, actor: actor.label() };
    Ok(finish_publication(git, evidence, publish))
}

fn publish_prepared(
    git: &Git, update: &RefUpdate, head: &str, create_base: Option<&DefinitionPin>,
) -> Result<(), DefinitionRefError> {
    let reference = &update.name;
    git.publish_definition_ref(update, head, || {
        let refuse = |message: &str| GitError::Repository(message.into());
        if symbolic_target(git, reference)?.is_some() {
            return Err(refuse("the task ref is a symbolic alias"));
        }
        if let Some(pin) = create_base
            && (symbolic_target(git, "HEAD")?.as_deref() != Some(&pin.reference)
                || symbolic_target(git, &pin.reference)?.is_some())
        {
            return Err(refuse("the named base checkout changed before publication"));
        }
        available(git).map_err(|error| GitError::Repository(error.to_string()))?;
        // As for task publish/deliver, require exclusive editing access:
        // recheck registered worktrees now, but other Git clients can create
        // or switch a linked checkout without taking our worktree's HEAD lock.
        action::ensure_target_checkout(git, reference).map_err(|error| GitError::Repository(error.to_string()))?;
        if action::current_ref(git, reference) {
            return Err(refuse("switch off the task branch before editing its definition"));
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work_items::{Actor, Link};
    use crate::work_items::panel_goal;

    fn actor() -> Actor {
        Actor::human("alice").unwrap()
    }

    fn requirement_project() -> (crate::work_items::test_support::Temp, std::path::PathBuf, Git, String) {
        let owner = crate::work_items::test_support::scratch_repo();
        let root = owner.to_path_buf();
        let design = root.join("Bracket.sc");
        let mut engine = solidcraft_engine::Session::default();
        engine.execute("solid.box", &serde_json::json!({"length":2,"width":3,"height":4})).unwrap();
        std::fs::write(&design, solidcraft_io::write_design(&engine.doc)).unwrap();
        crate::project::attach(&design).unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "-A"]).unwrap();
        git.text(&["commit", "-qm", "project fixture"]).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let goal = Item::new("goal".into(), "goal", "Close bracket work".into());
        let tree = git.tree_from(Some(&head), &[
            (Item::path("goal"), Some(format::item_bytes(&goal).unwrap())),
        ]).unwrap();
        let tip = git.commit_object(&tree, std::slice::from_ref(&head), "goal").unwrap();
        git.text(&["update-ref", "refs/heads/task/goal", &tip]).unwrap();
        (owner, root, git, tip)
    }

    fn draft(tip: &str, path: &str, max_mm3: f64) -> AddVolumeRequirement {
        AddVolumeRequirement {
            item: "goal".into(),
            target: DefinitionPin { reference: "refs/heads/task/goal".into(), tip: tip.into() },
            title: "Volume bound".into(),
            path: path.into(),
            max_mm3,
        }
    }

    #[test]
    fn requirement_models_refuses_a_noncanonical_design_path() {
        let (_owner, _root, git, tip) = requirement_project();
        let manifest_path = ".intcad/project.toml";
        let manifest = git.blob(&tip, manifest_path).unwrap().unwrap();
        let manifest = String::from_utf8(manifest).unwrap().replace(
            "designs = [\"Bracket.sc\"]",
            "designs = [\"Bracket.sc\", \"Bracket:1.sc\"]",
        );
        let tree = git.tree_from(Some(&tip), &[
            (manifest_path.into(), Some(manifest.into_bytes())),
            ("Bracket:1.sc".into(), Some(b"a regular file with a colon\n".to_vec())),
        ]).unwrap();
        let moved = git.commit_object(&tree, &[tip.clone()], "colon design\n").unwrap();
        let models = requirement_models(&git, &moved).unwrap();
        assert_eq!(models, vec!["Bracket.sc".to_string()], "closure rejects a colon path; the picker must not offer it");
    }

    #[test]
    fn requirement_add_refuses_a_goal_closure_cannot_accept() {
        for (label, edit) in [
            ("description", (|goal: &mut Item| goal.description = "explain it".into()) as fn(&mut Item)),
            ("other link", (|goal: &mut Item| goal.links.push(Link { rel: "parent".into(), id: "other".into(), extra: Default::default() })) as fn(&mut Item)),
            ("extra", (|goal: &mut Item| { goal.extra.insert("future".into(), serde_json::json!(true)); }) as fn(&mut Item)),
        ] {
            let (_owner, root, git, tip) = requirement_project();
            let mut goal = format::parse_item(&git.blob(&tip, &Item::path("goal")).unwrap().unwrap()).unwrap();
            edit(&mut goal);
            let tree = git.tree_from(Some(&tip), &[
                (Item::path("goal"), Some(format::item_bytes(&goal).unwrap())),
                (Item::path("other"), Some(format::item_bytes(&Item::new("other".into(), "ticket", "Other".into())).unwrap())),
            ]).unwrap();
            let moved = git.commit_object(&tree, &[tip.clone()], "goal shape\n").unwrap();
            git.text(&["update-ref", "refs/heads/task/goal", &moved, &tip]).unwrap();
            let store = WorkItems::open(&root).unwrap();
            let error = record_requirement(&store, &actor(), &draft(&moved, "Bracket.sc", 25.0)).unwrap_err().to_string();
            assert!(error.contains("standalone") || error.contains("description") || error.contains("link") || error.contains("field"),
                "{label}: {error}");
            assert_eq!(git.resolve("refs/heads/task/goal").unwrap(), moved, "{label}: nothing was written");
            }
    }

    #[test]
    fn volume_requirement_ignores_a_requirement_closure_cannot_accept() {
        let (_owner, _root, git, tip) = requirement_project();
        let mut goal = format::parse_item(&git.blob(&tip, &Item::path("goal")).unwrap().unwrap()).unwrap();
        goal.links.push(Link { rel: "requires".into(), id: "limit".into(), extra: Default::default() });
        let mut requirement = Item::new("limit".into(), "requirement", "Bound".into());
        requirement.description = "not the closure shape".into();
        requirement.extra.insert("volume_limit".into(), serde_json::json!({"path":"Bracket.sc","max_mm3":25.0}));
        let tree = git.tree_from(Some(&tip), &[
            (Item::path("goal"), Some(format::item_bytes(&goal).unwrap())),
            (Item::path("limit"), Some(format::item_bytes(&requirement).unwrap())),
        ]).unwrap();
        let commit = git.commit_object(&tree, &[tip], "shaped requirement\n").unwrap();
        assert!(volume_requirement(&git, &commit, "goal").unwrap().is_none(),
            "a requirement with extra fields or a description is not closure's shape");
    }

    #[test]
    fn requirement_add_commits_the_closure_shape_and_a_goal_review_confirms() {
        let (_owner, root, git, tip) = requirement_project();
        let store = WorkItems::open(&root).unwrap();
        let result = record_requirement(&store, &actor(), &draft(&tip, "Bracket.sc", 25.0)).unwrap();
        let RequirementResult::Recorded { item, requirement, reference, commit } = result else {
            panic!("the requirement was not recorded: {result:?}");
        };
        assert_eq!((item.as_str(), reference.as_str()), ("goal", "refs/heads/task/goal"));
        assert_eq!(git.resolve(&reference).unwrap(), commit);
        assert_eq!(git.parents(&commit).unwrap(), [tip.as_str()]);

        let changed = git.text(&["diff-tree", "--no-commit-id", "--name-only", "-r", &tip, &commit]).unwrap();
        let mut paths: Vec<_> = changed.lines().collect();
        paths.sort_unstable();
        let mut expected = vec![Item::path("goal"), Item::path(&requirement)];
        expected.sort_unstable();
        assert_eq!(paths, expected, "exactly the goal and its new requirement changed");

        let goal = format::parse_item(&git.blob(&commit, &Item::path("goal")).unwrap().unwrap()).unwrap();
        assert_eq!(goal.kind, "goal");
        assert_eq!(goal.links.len(), 1);
        assert_eq!(goal.links[0].rel, "requires");
        assert_eq!(goal.links[0].id, requirement);
        assert!(goal.links[0].extra.is_empty());
        assert!(goal.extra.is_empty());
        assert!(goal.description.is_empty());

        let rule = format::parse_item(&git.blob(&commit, &Item::path(&requirement)).unwrap().unwrap()).unwrap();
        assert_eq!(rule.kind, "requirement");
        assert_eq!(rule.title, "Volume bound");
        assert!(rule.links.is_empty());
        assert!(rule.description.is_empty());
        assert_eq!(rule.extra.len(), 1);
        assert_eq!(rule.extra["volume_limit"], serde_json::json!({"path": "Bracket.sc", "max_mm3": 25.0}));

        let request = || panel_goal::Request {
            id: "review".into(), context: "1".into(), item: "goal".into(),
            tip: commit.clone(), actor: "alice".into(),
            trailers: Actor::human("alice").unwrap().trailers(),
        };
        let review = panel_goal::GoalReviewJob::new(&git, request()).run().result.unwrap();
        assert!(review.view.can_confirm, "reasons: {:?}", review.view.reasons);
        assert_eq!(review.view.max_mm3, Some(25.0));
        assert_eq!(review.view.check.as_ref().unwrap().measured, Some(24.0));
        let prepared = panel_goal::GoalConfirmJob::new(&git, request(), review).run().prepared.unwrap();
        super::super::git::reset_test_spawn_count();
        let published = panel_goal::publish(&git, prepared);
        let publish_spawns = super::super::git::test_spawn_count();
        assert!(publish_spawns > 0 && publish_spawns <= 45,
            "the goal publish spawn count grew: {publish_spawns}");
        assert!(matches!(published, panel_goal::GoalPublication::Recorded { .. }), "{published:?}");
    }

    #[test]
    fn requirement_add_refuses_a_second_requirement_a_moved_pin_and_an_invalid_input() {
        let (_owner, root, git, tip) = requirement_project();
        let store = WorkItems::open(&root).unwrap();
        let RequirementResult::Recorded { commit, .. } =
            record_requirement(&store, &actor(), &draft(&tip, "Bracket.sc", 25.0)).unwrap() else {
                panic!("the first requirement was not recorded");
            };
        let error = record_requirement(&store, &actor(), &draft(&commit, "Bracket.sc", 30.0)).unwrap_err().to_string();
        assert!(error.contains("one requirement per goal in this release"), "{error}");
        assert_eq!(git.resolve("refs/heads/task/goal").unwrap(), commit, "a refused requirement writes nothing");
        assert!(matches!(record_requirement(&store, &actor(), &draft(&tip, "Bracket.sc", 25.0)).unwrap(), RequirementResult::Stale));
        for (path, max_mm3) in [
            ("Missing.sc", 25.0),
            ("../Bracket.sc", 25.0),
            (".intcad/project.toml", 25.0),
            ("Bracket.sc", 0.0),
            ("Bracket.sc", -1.0),
            ("Bracket.sc", f64::INFINITY),
            ("Bracket.sc", f64::NAN),
            ("Bracket.sc", MAX_VOLUME_MM3 + 1.0),
        ] {
            let refused = record_requirement(&store, &actor(), &draft(&commit, path, max_mm3)).unwrap_err().to_string();
            assert!(!refused.is_empty(), "{path} {max_mm3}");
            assert_eq!(git.resolve("refs/heads/task/goal").unwrap(), commit);
        }
    }

    #[test]
    fn requirement_add_preserves_a_standalone_goal_key_and_title() {
        let root = crate::work_items::test_support::scratch_repo();
        let design = root.join("Bracket.sc");
        let mut engine = solidcraft_engine::Session::default();
        engine.execute("solid.box", &serde_json::json!({"length":2,"width":3,"height":4})).unwrap();
        std::fs::write(&design, solidcraft_io::write_design(&engine.doc)).unwrap();
        crate::project::attach(&design).unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "-A"]).unwrap();
        git.text(&["commit", "-qm", "project fixture"]).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let mut goal = Item::new("goal".into(), "goal", "Close bracket work".into());
        goal.key = Some("G01".into());
        let original = format::item_bytes(&goal).unwrap();
        let tree = git.tree_from(Some(&head), &[
            (Item::path("goal"), Some(original.clone())),
            (Item::path("other"), Some(format::item_bytes(&Item::new("other".into(), "ticket", "Other".into())).unwrap())),
        ]).unwrap();
        let tip = git.commit_object(&tree, std::slice::from_ref(&head), "goal").unwrap();
        git.text(&["update-ref", "refs/heads/task/goal", &tip]).unwrap();
        let store = WorkItems::open(&root).unwrap();
        let RequirementResult::Recorded { commit, requirement, .. } =
            record_requirement(&store, &actor(), &draft(&tip, "Bracket.sc", 25.0)).unwrap() else {
                panic!("the requirement was not recorded");
            };
        let patched = format::parse_item(&git.blob(&commit, &Item::path("goal")).unwrap().unwrap()).unwrap();
        assert_eq!(patched.key.as_deref(), Some("G01"));
        assert_eq!(patched.title, "Close bracket work");
        assert!(patched.description.is_empty());
        assert!(patched.extra.is_empty());
        assert_eq!(patched.links.len(), 1);
        assert_eq!((patched.links[0].rel.as_str(), patched.links[0].id.as_str()), ("requires", requirement.as_str()));
    }

    #[test]
    fn new_work_never_starts_from_a_goal_copy() {
        let (_owner, root, git, head) = requirement_project();
        let store = crate::work_items::WorkItems::open(&root).unwrap();
        let goal = Item::new("goal-copy".into(), "goal", "Ship the bracket".into());
        let create = |parent: &str, changes: &[(String, Option<Vec<u8>>)]| {
            let tree = git.tree_from(Some(parent), changes).unwrap();
            git.commit_object(&tree, &[parent.into()], "copy").unwrap()
        };
        let delivered = create(&head, &[(Item::path("goal-copy"), Some(format::item_bytes(&goal).unwrap()))]);
        // The goal was delivered once, so the destination's own tree contains it too.
        git.text(&["update-ref", "refs/heads/main", &delivered]).unwrap();
        let child = { let mut child = Item::new("child-copy".into(), "ticket", "Rework".into());
            child.links.push(Link { rel: "parent".into(), id: "goal-copy".into(), extra: Default::default() });
            child };
        let child_tip = create(&delivered, &[(Item::path("child-copy"), Some(format::item_bytes(&child).unwrap()))]);
        let copy_tip = create(&delivered, &[("Bracket.sc".into(), Some(b"goal copy design".to_vec()))]);
        for (branch, tip) in [
            ("refs/heads/task/goal-copy", delivered.clone()),
            ("refs/heads/task/child-copy", child_tip.clone()),
            ("refs/heads/work/goal-copy/copy-1", copy_tip.clone()),
        ] {
            git.text(&["update-ref", branch, &tip]).unwrap();
        }

        // The destination takes new work even though its tree holds the delivered goal.
        git.text(&["checkout", "-q", "main"]).unwrap();
        let pin = create_base(&git).unwrap().expect("the destination is never a goal's copy");
        for (kind, title) in [(DefinitionKind::Goal, "Second goal"), (DefinitionKind::Ticket, "Standalone ticket")] {
            let draft = CreateDefinition { base: pin.clone(), kind, title: title.into(), description: String::new() };
            assert!(matches!(record(&store, &actor(), &Request::Create(draft)).unwrap(), DefinitionResult::Recorded { .. }),
                "{title}: the destination still takes new work");
        }

        // A goal's own copy never starts new work, whatever its tree holds.
        for (branch, tip) in [
            ("refs/heads/task/goal-copy", delivered.clone()),
            ("refs/heads/task/child-copy", child_tip),
            ("refs/heads/work/goal-copy/copy-1", copy_tip),
        ] {
            git.text(&["checkout", "-q", "main"]).unwrap();
            git.text(&["checkout", "-q", branch]).unwrap();
            assert!(create_base(&git).unwrap().is_none(), "{branch}: no create form on a goal copy");
            let before = git.text(&["for-each-ref"]).unwrap();
            let files = git.status().unwrap();
            let draft = CreateDefinition { base: DefinitionPin { reference: branch.into(), tip: tip.clone() },
                kind: DefinitionKind::Ticket, title: "New ticket".into(), description: String::new() };
            let result = record(&store, &actor(), &Request::Create(draft)).unwrap();
            assert!(matches!(result, DefinitionResult::Refused { .. }),
                "{branch}: new work never starts on a goal copy");
            assert_eq!(git.text(&["for-each-ref"]).unwrap(), before, "{branch}: the refusal wrote nothing");
            assert_eq!(git.status().unwrap(), files, "{branch}: the refusal changed no file");
        }

        // A goal child keeps its own goal-linked route.
        git.text(&["checkout", "-q", "main"]).unwrap();
        let child = crate::work_items::CreateDraft { kind: "ticket".into(), title: "Goal child".into(),
            links: vec![Link { rel: "parent".into(), id: "goal-copy".into(), extra: Default::default() }], ..Default::default() };
        assert!(store.create_as(&actor(), child).is_ok(), "a goal child keeps its existing route");
    }

    #[test]
    fn requirement_add_requires_a_configured_identity() {
        let (_owner, root, git, tip) = requirement_project();
        git.text(&["config", "user.name", ""]).unwrap();
        git.text(&["config", "user.email", ""]).unwrap();
        let store = WorkItems::open(&root).unwrap();
        let error = record_requirement(&store, &actor(), &draft(&tip, "Bracket.sc", 25.0)).unwrap_err().to_string();
        assert!(error.contains("Git has no author identity") && error.contains("user.name") && error.contains("user.email"), "{error}");
        assert_eq!(git.resolve("refs/heads/task/goal").unwrap(), tip);
    }

    #[test]
    fn definition_transaction_floor_is_independent_of_repository_read_support() {
        let error = require_transaction_git(Version(2, 33, 9)).unwrap_err();
        assert!(error.to_string().contains("requires Git 2.34.0 or newer"));
        assert!(require_transaction_git(Version(2, 34, 0)).is_ok());
    }

    #[test]
    fn requirement_add_refuses_bad_paths_on_a_fresh_goal_before_any_requirement() {
        let (_owner, root, git, tip) = requirement_project();
        let manifest_path = ".intcad/project.toml";
        let manifest = String::from_utf8(git.blob(&tip, manifest_path).unwrap().unwrap()).unwrap().replace(
            "designs = [\"Bracket.sc\"]",
            "designs = [\"Bracket.sc\", \"Bracket:1.sc\"]",
        );
        let tree = git.tree_from(Some(&tip), &[
            (manifest_path.into(), Some(manifest.into_bytes())),
            ("Bracket:1.sc".into(), Some(b"colon\n".to_vec())),
            ("Other.sc".into(), Some(b"not in the manifest\n".to_vec())),
        ]).unwrap();
        let moved = git.commit_object(&tree, &[tip.clone()], "model list\n").unwrap();
        git.text(&["update-ref", "refs/heads/task/goal", &moved, &tip]).unwrap();
        let store = WorkItems::open(&root).unwrap();
        for path in ["Missing.sc", "Other.sc", ".intcad/project.toml", "Bracket:1.sc"] {
            let error = record_requirement(&store, &actor(), &draft(&moved, path, 25.0)).unwrap_err().to_string();
            assert!(error.contains("design") || error.contains("path") || error.contains("manifest"), "{path}: {error}");
            assert_eq!(git.resolve("refs/heads/task/goal").unwrap(), moved, "{path}: a refusal writes nothing");
        }
    }

    #[test]
    fn requirement_add_refuses_a_non_goal_unfinished_action_and_bad_title() {
        // A task branch that holds a ticket, not a goal.
        let (_owner, root, git, tip) = requirement_project();
        let ticket = Item::new("goal".into(), "ticket", "Not a goal".into());
        let tree = git.tree_from(Some(&tip), &[(Item::path("goal"), Some(format::item_bytes(&ticket).unwrap()))]).unwrap();
        let moved = git.commit_object(&tree, &[tip.clone()], "ticket\n").unwrap();
        git.text(&["update-ref", "refs/heads/task/goal", &moved, &tip]).unwrap();
        let store = WorkItems::open(&root).unwrap();
        let error = record_requirement(&store, &actor(), &draft(&moved, "Bracket.sc", 25.0)).unwrap_err().to_string();
        assert!(error.contains("editable goal"), "{error}");

        // An unfinished action blocks a new requirement before anything is staged.
        let journal = git.private("journal").unwrap();
        std::fs::write(journal.join("action.json"), b"{}").unwrap();
        let error = record_requirement(&store, &actor(), &draft(&moved, "Bracket.sc", 25.0)).unwrap_err().to_string();
        assert!(error.contains("unfinished action"), "{error}");
        std::fs::remove_file(journal.join("action.json")).unwrap();

        // Title rules are the definition title rules.
        for title in ["", "line\nbreak", "control\u{7}title", &"x".repeat(201)] {
            let mut bad = draft(&moved, "Bracket.sc", 25.0);
            bad.title = title.into();
            assert!(record_requirement(&store, &actor(), &bad).is_err(), "{title:?} must be refused");
        }
        assert_eq!(git.resolve("refs/heads/task/goal").unwrap(), moved);
    }

    #[test]
    fn add_requires_bytes_handles_null_links_crlf_and_duplicate_keys() {
        let original = br#"{
  "v": 1,
  "id": "goal",
  "kind": "goal",
  "title": "Close it",
  "links": null
}
"#;
        let bytes = add_requires_bytes(original, "goal", "limit").unwrap();
        let item = format::parse_item(&bytes).unwrap();
        assert_eq!(item.links.len(), 1, "links:null reads as no links");
        assert_eq!((item.links[0].rel.as_str(), item.links[0].id.as_str()), ("requires", "limit"));

        let crlf = b"{\r\n  \"v\": 1,\r\n  \"id\": \"goal\",\r\n  \"kind\": \"goal\",\r\n  \"title\": \"Close it\"\r\n}\r\n";
        let bytes = add_requires_bytes(crlf, "goal", "limit").unwrap();
        let item = format::parse_item(&bytes).unwrap();
        assert_eq!(item.links.len(), 1);
        assert!(!bytes.windows(2).any(|pair| pair == b"\r\n"), "the stored document uses one newline style");

        // A duplicate key is refused by the item parser rather than silently collapsed.
        let duplicate = br#"{
  "v": 1,
  "id": "goal",
  "kind": "goal",
  "title": "Close it",
  "links": [{"rel": "parent", "id": "first"}],
  "links": [{"rel": "parent", "id": "second"}]
}
"#;
        assert!(add_requires_bytes(duplicate, "goal", "limit").is_err(), "duplicate members are refused");
    }

    #[test]
    fn requirement_uncertainty_reconciles_from_the_exact_branch_without_writing() {
        let (_owner, root, git, tip) = requirement_project();
        let store = WorkItems::open(&root).unwrap();
        let RequirementResult::Recorded { commit, requirement, .. } =
            record_requirement(&store, &actor(), &draft(&tip, "Bracket.sc", 25.0)).unwrap() else {
            panic!("the requirement was not recorded");
        };
        let goal = git.blob(&commit, &Item::path("goal")).unwrap().unwrap();
        let requirement_bytes = git.blob(&commit, &Item::path(&requirement)).unwrap().unwrap();
        let mut result = RequirementResult::Uncertain {
            publication: RequirementEvidence {
                item: "goal".into(),
                requirement: requirement.clone(),
                reference: "refs/heads/task/goal".into(),
                commit: commit.clone(),
                parent: tip.clone(),
                goal_blob: git.hash_blob(&goal).unwrap(),
                requirement_blob: git.hash_blob(&requirement_bytes).unwrap(),
            },
            error: crate::work_items::PageError::interrupted("the acknowledgement was lost"),
        };
        result.reconcile(&git);
        assert!(matches!(&result, RequirementResult::Recorded { commit: recorded, .. } if recorded == &commit),
            "an uncertain requirement reconciles to Recorded from the exact branch tip: {result:?}");
        assert_eq!(git.resolve("refs/heads/task/goal").unwrap(), commit, "reconciliation writes nothing");
    }

    #[test]
    fn requirement_volume_limit_has_one_definition_across_page_native_and_check() {
        assert_eq!(MAX_VOLUME_MM3, 1.0e12);
        let page = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"), "/../../packages/assistant-web/src/tickets/WorkItemRequirementForm.tsx"
        )).unwrap();
        assert!(page.contains("const MAX_VOLUME_MM3 = 1e12;"), "the page keeps the native limit");
        assert!(page.contains("max_mm3: max"), "the page writes the typed member the closure reads");
        // The closure's own shape is exercised end to end: the added requirement is measured and
        // confirmed by `requirement_add_commits_the_closure_shape_and_a_goal_review_confirms`.
    }

    #[test]
    fn prepared_definition_publication_rechecks_a_linked_owner_after_candidate_creation() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let name = "refs/heads/task/edit";
        git.text(&["branch", "task/edit"]).unwrap();
        action::ensure_target_checkout(&git, name).unwrap();
        let candidate = git.commit_object(&git.commit_tree(&head).unwrap(), std::slice::from_ref(&head), "candidate").unwrap();
        let update = RefUpdate { name: name.into(), new: candidate, old: head.clone() };
        let owner = crate::work_items::test_support::Temp::new("late-linked");
        let linked = owner.join("checkout");
        git.text(&["worktree", "add", linked.to_str().unwrap(), "task/edit"]).unwrap();
        let result = publish_prepared(&git, &update, &head, None);
        assert!(matches!(result, Err(DefinitionRefError::BeforeCommit(error)) if error.to_string().contains("checked out in another worktree")));
        assert_eq!(git.resolve(name).unwrap(), head);
        git.text(&["worktree", "remove", linked.to_str().unwrap()]).unwrap();
    }
}
