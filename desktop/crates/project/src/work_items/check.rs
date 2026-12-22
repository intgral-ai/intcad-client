//! Checks: pinned inputs, measured values, uncovered conditions, and mass limits.
//!
//! A check applies only to the exact dependency blobs, requirement revisions, selection and
//! method it recorded. A comment does not invalidate it; changing any input does. An imported or
//! assistant-asserted number is not a measurement, and an unknown mass is never a pass.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::action::{self, ActionError};
use super::format::{self, Event};
use super::git::{Git, GitError};
use super::kinds;

/// One pinned model, assembly, material or resource path.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Pin {
    pub path: String,
    pub blob: String,
}

/// One requirement definition at the revision the check used.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RequirementPin {
    pub id: String,
    pub blob: String,
}

/// Everything that decides whether a check applies.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Inputs {
    #[serde(default)]
    pub paths: Vec<Pin>,
    #[serde(default)]
    pub requirements: Vec<RequirementPin>,
    #[serde(default)]
    pub selection: Value,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub units: String,
}

/// What a check concluded, kept separate from the person who reviewed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckResult {
    /// The measured value meets the limit.
    Pass,
    /// The measured value misses the limit.
    Miss,
    /// An input is missing or the condition is unsupported; there is no number.
    NotChecked,
    /// A person, or a named check, must decide; the app has no passing number.
    Manual,
}

/// One recorded check.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Check {
    pub inputs: Inputs,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured: Option<f64>,
    /// A measured outer envelope, per design axis, in millimetres. Absent on volume checks
    /// and on records written before envelope measurement existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extents_mm: Option<[f64; 3]>,
    #[serde(default)]
    pub uncovered: Vec<String>,
    pub result: CheckResult,
}

pub(super) const VOLUME_METHOD: &str = "intcad.engine.single_box_volume";
const VOLUME_ENGINE: &str = "a8afbe1e4edaeecb3e6331c102b0e58996a3737a";
/// The outer-envelope check method: one self-contained box's axis-aligned bounding box.
pub const ENVELOPE_METHOD: &str = "intcad.engine.single_box_envelope";
/// A manual requirement has no measurable method; this names only that fact.
pub const MANUAL_METHOD: &str = "intcad.manual";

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

/// A fresh local Engine result. The associated Git event alone is not proof of provenance
/// when read later or imported: verify evidence by running the measurement again.
#[derive(Debug)]
pub struct VolumeRun {
    pub check: Check,
    pub evidence_commit: String,
    pub event_path: String,
}

/// Why a check could not be recorded.
#[derive(Debug)]
pub enum CheckError {
    Git(GitError),
    Action(ActionError),
    Format(String),
    /// The item does not have a local task branch.
    Missing(String),
}

impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Git(error) => write!(f, "{error}"),
            Self::Action(error) => write!(f, "{error}"),
            Self::Format(message) | Self::Missing(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for CheckError {}

impl CheckError {
    /// Whether the refusal is Git having no author identity, through any wrapping layer.
    pub fn is_identity(&self) -> bool {
        match self {
            Self::Git(error) => error.is_identity(),
            Self::Action(error) => error.is_identity(),
            Self::Format(_) | Self::Missing(_) => false,
        }
    }
}

impl From<GitError> for CheckError {
    fn from(error: GitError) -> Self {
        Self::Git(error)
    }
}
impl From<ActionError> for CheckError {
    fn from(error: ActionError) -> Self {
        Self::Action(error)
    }
}

/// Record a caller's report separately from measured or verified evidence.
/// Neither matching pins nor the reported actor establish who ran a check.
pub fn record_report(
    root: &Path,
    item: &str,
    actor: &super::actor::Actor,
    check: &Check,
    action: Option<&str>,
) -> Result<super::store::Commit, CheckError> {
    format::safe_id(item).map_err(|error| CheckError::Format(error.to_string()))?;
    let git = Git::open(root)?;
    let ref_name = format!("refs/heads/task/{item}");
    let Some(tip) = git.ref_target(&ref_name)? else {
        return Err(CheckError::Missing(format!("`{ref_name}` does not exist")));
    };
    let id = match action {
        Some(action) => {
            format::safe_id(action).map_err(|error| CheckError::Format(error.to_string()))?;
            action.to_string()
        }
        None => format::new_id(),
    };
    let path = format::Item::event_path(item, &id);
    if action.is_some() && git.blob(&tip, &path)?.is_some() {
        return Ok(super::store::Commit {
            ref_name,
            commit: tip.clone(),
            tree: git.commit_tree(&tip)?,
            recorded: false,
        });
    }
    let mut event = Event::new("check_report", actor.label(), None);
    let mut extra = Map::new();
    extra.insert(
        "check".into(),
        serde_json::to_value(check).map_err(|error| CheckError::Format(error.to_string()))?,
    );
    event.extra = extra;
    let bytes =
        format::event_bytes(&event).map_err(|error| CheckError::Format(error.to_string()))?;
    let subject = format!("Work Items: record a check report on {item}");
    let message = super::actor::attributed_message(&subject, actor)
        .map_err(|error| CheckError::Format(error.to_string()))?;
    let committed = action::commit_on_ref(
        &git,
        &ref_name,
        None,
        &[(path, Some(bytes))],
        &message,
        false,
    )?;
    Ok(super::store::Commit {
        ref_name,
        commit: committed.commit,
        tree: committed.tree,
        recorded: committed.recorded,
    })
}

/// Pin the named paths as they are at `revision` (normally the reviewed commit). A missing file
/// is an error, not an empty pin: an absent input cannot silently pass.
pub fn pin_paths(root: &Path, revision: &str, paths: &[String]) -> Result<Vec<Pin>, CheckError> {
    Ok(pin_inputs(root, revision, paths, &[])?.0)
}

/// Pin regular dependency files and requirement definitions from one immutable commit.
pub fn pin_inputs(
    root: &Path,
    revision: &str,
    paths: &[String],
    requirements: &[String],
) -> Result<(Vec<Pin>, Vec<RequirementPin>), CheckError> {
    pin_inputs_after_resolve(root, revision, paths, requirements, || Ok(()))
}

fn pin_inputs_after_resolve(
    root: &Path,
    revision: &str,
    paths: &[String],
    requirements: &[String],
    after_resolve: impl FnOnce() -> Result<(), CheckError>,
) -> Result<(Vec<Pin>, Vec<RequirementPin>), CheckError> {
    if revision.is_empty() || revision.starts_with('-') {
        return Err(CheckError::Format("expected a check revision, not a Git option".into()));
    }
    let git = open_local_evidence(root)?;
    let tip = git.resolve(&format!("{revision}^{{commit}}"))?;
    after_resolve()?;
    pin_inputs_at(&git, &tip, paths, requirements)
}

pub(super) fn pin_inputs_at(
    git: &Git, tip: &str, paths: &[String], requirements: &[String],
) -> Result<(Vec<Pin>, Vec<RequirementPin>), CheckError> {
    let regular_blob = |path: &str| -> Result<String, CheckError> {
        action::safe_path(path)?;
        if path.contains(':') || path.split('/').any(|component| matches!(component, "" | "." | "..")) {
            return Err(CheckError::Format(format!("`{path}` is not a canonical project path")));
        }
        let Some((mode, blob)) = git.tree_entry(tip, path)? else {
            return Err(CheckError::Missing(format!("`{path}` does not exist at `{tip}`")));
        };
        if !matches!(mode.as_str(), "100644" | "100755") {
            return Err(CheckError::Format(format!("`{path}` is not a regular file at `{tip}`")));
        }
        Ok(blob)
    };
    let mut pins = paths.iter().map(|path| Ok(Pin { path: path.clone(), blob: regular_blob(path)? }))
        .collect::<Result<Vec<_>, CheckError>>()?;
    pins.sort_unstable();
    pins.dedup();
    let mut requirement_pins = Vec::with_capacity(requirements.len());
    for id in requirements {
        format::safe_id(id).map_err(|error| CheckError::Format(error.to_string()))?;
        let path = format::Item::path(id);
        let blob = regular_blob(&path)?;
        let definition = format::parse_item(&read_object(git, &blob)?).map_err(|error| CheckError::Format(error.to_string()))?;
        if definition.kind != "requirement" || definition.id != *id {
            return Err(CheckError::Format(format!("`{id}` is not the matching requirement at `{tip}`")));
        }
        requirement_pins.push(RequirementPin { id: id.clone(), blob });
    }
    requirement_pins.sort_unstable();
    requirement_pins.dedup();
    Ok((pins, requirement_pins))
}

/// Measure a single self-contained box from a pinned commit. The task and typed limit must
/// both be present there. Neither caller measurements nor the current workspace are inputs.
pub fn measure_volume(
    root: &Path,
    actor: &super::actor::Actor,
    candidate: &str,
    item: &str,
    requirement: &str,
) -> Result<VolumeRun, CheckError> {
    let git = open_local_evidence(root)?;
    let candidate = exact_commit(&git, candidate)?;
    require_complete_local_inputs(&git, &candidate, requirement)?;
    let (check, limit) = recompute_volume(&git, &candidate, item, requirement)?;
    let id = format::new_id();
    let event_path = format::Item::event_path(item, &id);
    let mut event = Event::new("check_measurement", "intcad.engine".into(), None);
    event.extra.insert("candidate".into(), Value::String(candidate.clone()));
    event.extra.insert("max_mm3".into(), Value::from(limit));
    event.extra.insert("check".into(), serde_json::to_value(&check).map_err(|error| CheckError::Format(error.to_string()))?);
    let bytes = format::event_bytes(&event).map_err(|error| CheckError::Format(error.to_string()))?;
    let message = super::actor::attributed_message(
        "Work Items: record local Engine volume evidence",
        actor,
    )
    .map_err(|error| CheckError::Format(error.to_string()))?;
    let recorded = action::commit_on_ref(
        &git, &format!("refs/intcad/checks/{id}"), Some(&candidate), &[(event_path.clone(), Some(bytes))],
        &message, true,
    )?;
    Ok(VolumeRun { check, evidence_commit: recorded.commit, event_path })
}

/// A named requirement must be measured from the exact definition on its own local task branch.
/// A legacy embedded requirement has no task branch and stays measurable, but the gate still
/// reports it as MissingTaskBranch and never lets it authorize closure. A caller cannot measure
/// a forged or stale copy and have the app record it as local evidence.
fn require_complete_local_inputs(
    git: &Git,
    candidate: &str,
    requirement: &str,
) -> Result<(), CheckError> {
    let reference = format!("refs/heads/task/{requirement}");
    let Some(tip) = git.ref_target(&reference)? else {
        return Ok(());
    };
    let path = format::Item::path(requirement);
    let Some((tip_mode, tip_blob)) = git.tree_entry(&tip, &path)? else {
        return Err(CheckError::Missing(format!(
            "`{path}` is missing at the task branch tip; the local measurement inputs are incomplete"
        )));
    };
    let Some((mode, blob)) = git.tree_entry(candidate, &path)? else {
        return Err(CheckError::Missing(format!(
            "`{path}` is missing from the candidate; the local measurement inputs are incomplete"
        )));
    };
    if !matches!(mode.as_str(), "100644" | "100755")
        || !matches!(tip_mode.as_str(), "100644" | "100755")
    {
        return Err(CheckError::Format(format!(
            "`{path}` is not a regular file; the local measurement inputs are incomplete"
        )));
    }
    if blob != tip_blob {
        return Err(CheckError::Format(format!(
            "the candidate carries an incomplete local measurement input; `{requirement}` is not the definition on `{reference}`"
        )));
    }
    Ok(())
}

pub(super) fn exact_commit(git: &Git, candidate: &str) -> Result<String, CheckError> {
    exact_commit_at(git, candidate, false)
}

pub(super) fn exact_commit_at(git: &Git, candidate: &str, inbox: bool) -> Result<String, CheckError> {
    let invalid = |message: &str| CheckError::Format(message.to_string());
    if !matches!(candidate.len(), 40 | 64) || !candidate.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(invalid("`candidate` must be an exact commit object ID"));
    }
    // hash-object without -w reports the repository's native hash size, including
    // on Git versions predating rev-parse --show-object-format.
    let format_probe = git.output_stdin(&["hash-object", "--stdin"], b"")?;
    if !format_probe.status.success()
        || String::from_utf8_lossy(&format_probe.stdout).trim_end().len() != candidate.len()
    {
        return Err(invalid("`candidate` must be an exact commit object ID in the repository's object format"));
    }
    let resolved = git.resolve(&format!("{candidate}^{{commit}}")).map_err(|error| {
        if inbox { CheckError::Git(error) } else { invalid("the candidate is not a commit in this project") }
    })?;
    if !resolved.eq_ignore_ascii_case(candidate) {
        return Err(invalid("`candidate` must be an exact commit object ID, not a ref or tag"));
    }
    Ok(resolved)
}

pub(super) fn open_local_evidence(root: &Path) -> Result<Git, CheckError> {
    let git = Git::open(root)?.exact_local_objects();
    require_local_evidence(&git)?;
    Ok(git)
}

pub(super) fn require_local_evidence(git: &Git) -> Result<(), CheckError> {
    git.require_complete_local_objects().map_err(|error| match error {
        GitError::ReadLimited => CheckError::Git(error),
        other => CheckError::Format(other.to_string()),
    })
}

pub(super) fn raw_commit_parents(git: &Git, commit: &str) -> Result<Vec<String>, CheckError> {
    let output = git.output(&["cat-file", "commit", commit])?;
    if !output.status.success() {
        return Err(CheckError::Missing(format!("could not read evidence commit `{commit}`")));
    }
    output.stdout.split(|&byte| byte == b'\n').take_while(|line| !line.is_empty())
        .filter_map(|line| line.strip_prefix(b"parent "))
        .map(|parent| {
            if parent.len() != commit.len() || !parent.iter().all(u8::is_ascii_hexdigit) {
                return Err(CheckError::Format("invalid parent ID in the evidence commit".into()));
            }
            String::from_utf8(parent.to_vec()).map_err(|error| CheckError::Format(error.to_string()))
        }).collect()
}

pub(super) fn read_object(git: &Git, blob: &str) -> Result<Vec<u8>, CheckError> {
    if git.has_history_budget() {
        return Ok(git.history_blob(blob)?);
    }
    let output = git.output(&["cat-file", "blob", blob])?;
    if !output.status.success() {
        return Err(CheckError::Missing(format!("candidate blob `{blob}` is unavailable")));
    }
    Ok(output.stdout)
}

pub(super) fn recompute_goal_volume(git: &Git, candidate: &str, item: &str, requirement: &str) -> Result<(Check, f64), CheckError> {
    compute_volume(git, candidate, item, requirement, |bytes| Ok(goal_box_volume(bytes)))
}

fn recompute_volume(git: &Git, candidate: &str, item: &str, requirement: &str) -> Result<(Check, f64), CheckError> {
    compute_volume(git, candidate, item, requirement, |bytes| single_box_volume(bytes, false))
}

pub(super) fn read_definition_at(
    git: &Git, candidate: &str, id: &str,
) -> Result<(format::Item, Vec<u8>), CheckError> {
    let invalid = |message: &str| CheckError::Format(message.to_string());
    let file = format::Item::path(id);
    let Some((mode, blob)) = git.tree_entry(candidate, &file)? else {
        return Err(CheckError::Missing(format!("`{id}` is missing from the candidate")));
    };
    if !matches!(mode.as_str(), "100644" | "100755") {
        return Err(invalid("the candidate definition must be a regular file"));
    }
    let bytes = read_object(git, &blob)?;
    let definition = format::parse_item(&bytes)
        .map_err(|error| CheckError::Format(error.to_string()))?;
    if definition.id != id {
        return Err(invalid("the candidate definition has a different item ID"));
    }
    Ok((definition, bytes))
}

fn compute_volume(
    git: &Git, candidate: &str, item: &str, requirement: &str,
    measure: impl FnOnce(&[u8]) -> Result<Result<f64, String>, CheckError>,
) -> Result<(Check, f64), CheckError> {
    let invalid = |message: &str| CheckError::Format(message.to_string());
    for id in [item, requirement] {
        format::safe_id(id).map_err(|error| CheckError::Format(error.to_string()))?;
    }
    let read_definition = |id: &str| read_definition_at(git, candidate, id);
    let (task, _) = read_definition(item)?;
    if !task.links.iter().any(|link| link.rel == "requires" && link.id == requirement) {
        return Err(CheckError::Missing("the named requirement is not linked to this work item".into()));
    }
    let (rule, rule_bytes) = read_definition(requirement)?;
    if rule.kind != "requirement" {
        return Err(invalid("the named limit is not a requirement"));
    }
    // Decode the typed field from the original bytes. A generic JSON map has
    // already collapsed duplicates and cannot prove which limit was specified.
    let TypedVolumeRequirement { volume_limit: limit } = serde_json::from_slice(&rule_bytes)
        .map_err(|error| CheckError::Format(format!("invalid pinned `volume_limit`: {error}")))?;
    if !limit.max_mm3.is_finite() || limit.max_mm3 < 0.0 {
        return Err(invalid("the pinned volume limit must be nonnegative and finite"));
    }
    let (paths, requirements) = pin_inputs_at(git, candidate, &[limit.path], &[requirement.into()])?;
    let inputs = Inputs {
        paths, requirements, selection: Value::String("whole_design".into()), method: VOLUME_METHOD.into(),
        version: VOLUME_ENGINE.into(), units: "mm3".into(),
    };
    let measurement = measure(&read_object(git, &inputs.paths[0].blob)?)?;
    let (measured, result, uncovered) = match measurement {
        Ok(volume) => (Some(volume), if volume <= limit.max_mm3 { CheckResult::Pass } else { CheckResult::Miss }, Vec::new()),
        Err(reason) => (None, CheckResult::NotChecked, vec![reason]),
    };
    Ok((Check { inputs, measured, extents_mm: None, uncovered, result }, limit.max_mm3))
}

/// Measure the typed constraint a goal links to, at one exact candidate commit.
///
/// The app measures the pinned bytes here; a caller's reported value is never an input.
/// `VolumeLimit` returns the existing volume computation unchanged, `Envelope` compares one
/// box's axis-aligned extents on the design axes X, Y and Z, and `Manual` is uncovered.
/// This function writes nothing.
pub fn measure_constraint(
    git: &Git, candidate: &str, goal: &str, requirement: &str,
) -> Result<Check, CheckError> {
    measure_constraint_at(git, candidate, goal, requirement, false)
}

pub(super) fn measure_constraint_at(
    git: &Git, candidate: &str, goal: &str, requirement: &str, inbox: bool,
) -> Result<Check, CheckError> {
    let invalid = |message: &str| CheckError::Format(message.to_string());
    let candidate = exact_commit_at(git, candidate, inbox)?;
    for id in [goal, requirement] {
        format::safe_id(id).map_err(|error| CheckError::Format(error.to_string()))?;
    }
    let (goal_definition, _) = read_definition_at(git, &candidate, goal)?;
    if !goal_definition.links.iter().any(|link| link.rel == "requires" && link.id == requirement) {
        return Err(CheckError::Missing("the named requirement is not linked to this work item".into()));
    }
    let (rule, rule_bytes) = read_definition_at(git, &candidate, requirement)?;
    if rule.kind != "requirement" {
        return Err(invalid("the named limit is not a requirement"));
    }
    // Decode the typed members from the original bytes after `parse_item` has vetted the
    // definition. A generic JSON map may already have collapsed duplicate keys.
    let spec = kinds::requirement(&rule_bytes)
        .map_err(|error| CheckError::Format(error.to_string()))?;
    match spec.constraint {
        kinds::Constraint::VolumeLimit { .. } => {
            let (check, _) = compute_volume(git, &candidate, goal, requirement, |bytes| single_box_volume(bytes, inbox))?;
            Ok(check)
        }
        kinds::Constraint::Envelope { path, max_mm } => {
            measure_envelope(git, &candidate, requirement, &path, max_mm, inbox)
        }
        kinds::Constraint::Manual => {
            let (_, requirements) = pin_inputs_at(git, &candidate, &[], &[requirement.into()])?;
            Ok(Check {
                inputs: Inputs {
                    paths: Vec::new(),
                    requirements,
                    selection: Value::String("whole_design".into()),
                    method: MANUAL_METHOD.into(),
                    version: VOLUME_ENGINE.into(),
                    units: String::new(),
                },
                measured: None,
                extents_mm: None,
                uncovered: vec!["no measurable constraint".into()],
                result: CheckResult::Manual,
            })
        }
    }
}

fn measure_envelope(
    git: &Git, candidate: &str, requirement: &str, path: &str, max_mm: [f64; 3], inbox: bool,
) -> Result<Check, CheckError> {
    let (paths, requirements) =
        pin_inputs_at(git, candidate, &[path.to_string()], &[requirement.into()])?;
    let inputs = Inputs {
        paths,
        requirements,
        selection: Value::String("whole_design".into()),
        method: ENVELOPE_METHOD.into(),
        version: VOLUME_ENGINE.into(),
        units: "mm".into(),
    };
    // The bounding box comes from the same `inspect.measure` reply as the volume.
    let (extents_mm, result, uncovered) = match single_box_envelope(&read_object(git, &inputs.paths[0].blob)?, inbox)? {
        Ok(extents) => {
            let pass = extents.iter().zip(&max_mm).all(|(extent, limit)| *extent <= *limit + 1e-6);
            (Some(extents), if pass { CheckResult::Pass } else { CheckResult::Miss }, Vec::new())
        }
        Err(reason) => (None, CheckResult::NotChecked, vec![reason]),
    };
    Ok(Check { inputs, measured: None, extents_mm, uncovered, result })
}

/// Read-only outcome. Only the matching recomputed variant returns a measurement.
#[allow(clippy::large_enum_variant)] // `Check` is the public evidence record; indirection would change its API
#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum VolumeVerification {
    LocallyRecomputed { check: Check },
    Stale { reasons: Vec<String> },
    ReportedUnverified { reasons: Vec<String> },
}

/// Recompute against a pinned current commit. A stored event is only a claim, even if its
/// recorded actor and input pins match. This operation neither writes refs nor reuses values.
pub fn verify_volume(
    root: &Path, current: &str, evidence: &str, item: &str, event_id: &str, requirement: &str,
) -> Result<VolumeVerification, CheckError> {
    for id in [item, event_id, requirement] {
        format::safe_id(id).map_err(|error| CheckError::Format(error.to_string()))?;
    }
    let git = open_local_evidence(root)?;
    verify_volume_at(&git, current, evidence, item, event_id, requirement)
}

/// The shared read-only verification behind `verify_volume`, for a caller that
/// already holds an exact-local, bounded Git handle. It never writes.
///
/// `item`, `event_id` and `requirement` must already be safe path IDs. The
/// public `verify_volume` validates them; the result reader validates the
/// activity path and the recorded requirement before calling this helper.
pub(super) fn verify_volume_at(
    git: &Git, current: &str, evidence: &str, item: &str, event_id: &str, requirement: &str,
) -> Result<VolumeVerification, CheckError> {
    debug_assert!(format::safe_id(item).is_ok());
    debug_assert!(format::safe_id(event_id).is_ok());
    debug_assert!(format::safe_id(requirement).is_ok());
    let current = exact_commit(git, current)?;
    let evidence = exact_commit(git, evidence)?;
    let path = format::Item::event_path(item, event_id);
    let bytes = git.blob(&evidence, &path)?
        .ok_or_else(|| CheckError::Missing("the named measurement event is not in the evidence commit".into()))?;
    let stored = format::parse_event(&bytes).map_err(|error| CheckError::Format(error.to_string()))?;
    let unverified = |message: &str| VolumeVerification::ReportedUnverified { reasons: vec![message.into()] };
    let parents = raw_commit_parents(git, &evidence)?;
    if stored.kind != "check_measurement" || !matches!(parents.as_slice(), [parent]
        if stored.extra.get("candidate").and_then(Value::as_str) == Some(parent.as_str())) {
        return Ok(unverified("the stored event does not identify its measured candidate"));
    }
    let Some(recorded) = stored.extra.get("check").cloned().and_then(|check| serde_json::from_value::<Check>(check).ok()) else {
        return Ok(unverified("the stored event does not contain a typed measurement claim"));
    };
    let (fresh, limit) = match recompute_volume(git, &current, item, requirement) {
        Ok(fresh) => fresh,
        Err(CheckError::Missing(reason)) => return Ok(VolumeVerification::Stale { reasons: vec![reason] }),
        Err(error) => return Err(error),
    };
    let reasons = stale_reasons(&recorded.inputs, &fresh.inputs);
    if !reasons.is_empty() {
        return Ok(VolumeVerification::Stale { reasons });
    }
    if recorded.result != fresh.result || recorded.measured != fresh.measured || recorded.uncovered != fresh.uncovered
        || recorded.extents_mm != fresh.extents_mm
        || stored.extra.get("max_mm3").and_then(Value::as_f64) != Some(limit)
    {
        return Ok(unverified("the stored result does not match the local Engine recomputation"));
    }
    Ok(VolumeVerification::LocallyRecomputed { check: fresh })
}

/// A Git record may preserve a claim but cannot attest that this application ran it.
pub(crate) fn label_git_check(event: &mut Event) {
    if event.kind == "check" || event.kind.starts_with("check_") || event.extra.contains_key("check") {
        event.extra.insert("provenance".into(), Value::String("reported_unverified".into()));
    }
}

fn measure_native_design<T>(
    bytes: &[u8], inbox: bool,
    measure: impl FnOnce(solidcraft_engine::doc::Document) -> Result<T, String>,
) -> Result<Result<T, String>, CheckError> {
    const UNREADABLE: &str = "the pinned blob is not a readable native design";
    match solidcraft_io::read_design(bytes) {
        Ok(doc) => Ok(measure(doc)),
        Err(_) if inbox => Err(CheckError::Format(UNREADABLE.into())),
        Err(_) => Ok(Err(UNREADABLE.into())),
    }
}

fn single_box_volume(bytes: &[u8], inbox: bool) -> Result<Result<f64, String>, CheckError> {
    measure_native_design(bytes, inbox, |doc| {
        require_single_box(&doc)?;
        measure_box(doc)
    })
}

fn goal_box_volume(bytes: &[u8]) -> Result<f64, String> {
    let require_self_contained = |doc: &solidcraft_engine::doc::Document| -> Result<(), String> {
        require_single_box(doc)?;
        if !doc.assembly.is_empty() || !doc.canvases.is_empty() || !doc.point_clouds.is_empty()
            || !doc.render.resources.is_empty() || !doc.body_components.is_empty() || !doc.body_offsets.is_empty()
        {
            return Err("the goal check does not cover assembly state or additional design resources".into());
        }
        Ok(())
    };
    let scope = solidcraft_io::vfs::PathScope::new(std::iter::empty::<std::path::PathBuf>());
    solidcraft_io::vfs::scoped(Some(scope), || {
        // Bound the archive and gate its metadata before native reopening can
        // hydrate any package resources. Never read external paths or caches.
        let metadata = super::panel_preview::read_metadata(bytes, true)?;
        require_self_contained(&metadata)?;
        let doc = if solidcraft_io::is_design_container(bytes) {
            solidcraft_io::read_design(bytes).map_err(|_| "the pinned native design package is unreadable".to_string())?
        } else {
            metadata
        };
        require_self_contained(&doc)?;
        measure_box(doc)
    })
}

fn require_single_box(doc: &solidcraft_engine::doc::Document) -> Result<(), String> {
    if single_box_shape(doc) {
        Ok(())
    } else {
        Err("the local volume method only covers a self-contained single box".into())
    }
}

fn require_envelope_single_box(doc: &solidcraft_engine::doc::Document) -> Result<(), String> {
    if single_box_shape(doc) {
        Ok(())
    } else {
        Err("the local envelope method only covers a design with one box feature".into())
    }
}

fn single_box_shape(doc: &solidcraft_engine::doc::Document) -> bool {
    use solidcraft_engine::doc::FeatureKind;
    doc.links.is_empty() && doc.parts.is_empty() && doc.components.is_empty()
        && doc.occurrences.is_empty() && doc.configs.is_empty() && doc.marker.is_none()
        && matches!(doc.features.as_slice(), [feature] if !feature.suppressed && matches!(feature.kind, FeatureKind::Box { .. }))
}

fn measure_box(doc: solidcraft_engine::doc::Document) -> Result<f64, String> {
    measure_box_reply(doc).map(|(volume, _)| volume)
}

fn single_box_envelope(bytes: &[u8], inbox: bool) -> Result<Result<[f64; 3], String>, CheckError> {
    measure_native_design(bytes, inbox, |doc| {
        require_envelope_single_box(&doc)?;
        measure_box_extents(doc)
    })
}

fn measure_box_extents(doc: solidcraft_engine::doc::Document) -> Result<[f64; 3], String> {
    let (_, bbox) = measure_box_reply(doc)?;
    extents_from_bbox(bbox.as_ref()).ok_or_else(|| "bounding box unavailable".to_string())
}

/// The `bbox` member of one `inspect.measure` body as three positive finite extents.
fn extents_from_bbox(bbox: Option<&Value>) -> Option<[f64; 3]> {
    let bbox = bbox?;
    let point = |key: &str| -> Option<[f64; 3]> {
        let values = bbox.get(key)?.as_array()?;
        if values.len() != 3 {
            return None;
        }
        let axis = |index: usize| values.get(index)?.as_f64();
        Some([axis(0)?, axis(1)?, axis(2)?])
    };
    let min = point("min")?;
    let max = point("max")?;
    let mut extents = [0.0; 3];
    for (index, extent) in extents.iter_mut().enumerate() {
        *extent = max[index] - min[index];
        if !extent.is_finite() || *extent <= 0.0 {
            return None;
        }
    }
    Some(extents)
}

/// One `inspect.measure` reply: the pinned volume and the body's raw bounding box.
fn measure_box_reply(doc: solidcraft_engine::doc::Document) -> Result<(f64, Option<Value>), String> {
    let mut session = solidcraft_engine::Session::opened(doc, None);
    if !session.model.param_errors.is_empty()
        || session.model.results.iter().any(|feature| feature.error.is_some() || feature.warning.is_some() || feature.stale || feature.skipped)
    {
        return Err("the pinned design did not evaluate cleanly".into());
    }
    let result = session.execute("inspect.measure", &serde_json::json!({}))
        .map_err(|_| "the Engine could not measure the pinned design".to_string())?;
    let Some([body]) = result["bodies"].as_array().map(Vec::as_slice) else {
        return Err("the Engine did not produce exactly one measurable body".into());
    };
    if body["closed"].as_bool() != Some(true) {
        return Err("the Engine body is not closed".into());
    }
    let volume = body["volume_mm3"].as_f64().filter(|volume| volume.is_finite() && *volume > 0.0)
        .ok_or_else(|| "the Engine did not return a positive finite volume".to_string())?;
    Ok((volume, body.get("bbox").cloned()))
}

/// Whether a recorded check still applies to the current inputs. Matching inputs establish
/// applicability; they do not establish that the value came from a trusted executor.
pub fn applies(recorded: &Inputs, current: &Inputs) -> bool {
    stale_reasons(recorded, current).is_empty()
}

fn same_pins<T: Ord>(left: &[T], right: &[T]) -> bool {
    let mut left: Vec<_> = left.iter().collect();
    let mut right: Vec<_> = right.iter().collect();
    left.sort_unstable();
    right.sort_unstable();
    left == right
}

/// The parts of current inputs that a recorded check no longer covers.
pub fn stale_reasons(recorded: &Inputs, current: &Inputs) -> Vec<String> {
    let mut reasons = Vec::new();
    if !same_pins(&recorded.paths, &current.paths) {
        reasons.push("model or dependency blobs changed".into());
    }
    if !same_pins(&recorded.requirements, &current.requirements) {
        reasons.push("requirement revisions changed".into());
    }
    if recorded.selection != current.selection {
        reasons.push("the selected faces, instances or configuration changed".into());
    }
    if recorded.method != current.method || recorded.version != current.version {
        reasons.push("the check method or version changed".into());
    }
    if recorded.units != current.units {
        reasons.push("the units changed".into());
    }
    reasons
}

/// How a mass limit may be judged.
#[derive(Clone, Debug, PartialEq)]
pub enum Mass {
    /// No material or density result: there is no number.
    Unknown,
    /// A legacy assumed density: not a measured pass or miss.
    Assumed(f64),
    /// A value the app measured on the pinned design.
    Measured(f64),
    /// A bought part's declared unit mass; it counts as measured only after a person confirms it.
    Declared { mass: f64, confirmed: bool },
}

/// The outcome of comparing a mass to a limit.
#[derive(Clone, Debug, PartialEq)]
pub enum MassOutcome {
    /// An input is missing or unsupported; do not record a pass or a miss.
    NotChecked(String),
    /// A measured value that passes or misses.
    Measured { pass: bool, mass: f64 },
    /// A confirmed declaration; the comparison says that it includes declared mass.
    IncludesDeclared { pass: bool, mass: f64 },
    /// The declaration needs a person's confirmation before it can count.
    NeedsConfirmation { mass: f64 },
}

/// Compare a mass limit with the available status. Missing inputs take precedence over a
/// declaration, and an assumed density never produces a pass or a miss.
pub fn mass_outcome(limit: f64, mass: &Mass) -> MassOutcome {
    let valid = |number: f64| number.is_finite() && number >= 0.0;
    if !valid(limit) {
        return MassOutcome::NotChecked("invalid mass limit".into());
    }
    if matches!(mass, Mass::Measured(mass) | Mass::Declared { mass, .. } if !valid(*mass)) {
        return MassOutcome::NotChecked("invalid mass value".into());
    }
    match mass {
        Mass::Unknown => MassOutcome::NotChecked("material or mass missing".into()),
        Mass::Assumed(value) => MassOutcome::NotChecked(format!(
            "legacy assumed density {value}; not a measured value"
        )),
        Mass::Measured(value) => MassOutcome::Measured {
            pass: *value <= limit,
            mass: *value,
        },
        Mass::Declared {
            mass,
            confirmed: false,
        } => MassOutcome::NeedsConfirmation { mass: *mass },
        Mass::Declared {
            mass,
            confirmed: true,
        } => MassOutcome::IncludesDeclared {
            pass: *mass <= limit,
            mass: *mass,
        },
    }
}

/// The whole-design or subassembly outcome: any missing required input wins over a declaration.
pub fn mass_outcome_with_inputs(limit: f64, mass: &Mass, missing_inputs: &[String]) -> MassOutcome {
    if !missing_inputs.is_empty() {
        return MassOutcome::NotChecked(format!("missing inputs: {}", missing_inputs.join(", ")));
    }
    mass_outcome(limit, mass)
}

/// A recorded receipt for a human review of the exact check.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Review {
    pub check: String,
    pub decision: String,
    #[serde(default)]
    pub inputs: Value,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_volume_method_names_the_engine_revision_in_the_build() {
        let dependency = include_str!("../../../../Cargo.toml").lines()
            .find(|line| line.starts_with("solidcraft-engine = {")).unwrap();
        assert!(dependency.contains(&format!("rev = \"{VOLUME_ENGINE}\"")));
    }

    #[test]
    fn sha256_check_rejects_a_resolvable_forty_digit_abbreviation() {
        if super::super::git::version().unwrap() < super::super::git::Version(2, 29, 0) {
            return; // SHA-256 repository creation is newer than the Work Items Git floor.
        }
        let root = crate::work_items::test_support::scratch_repo();
        let repo = root.join("sha256");
        let init = std::process::Command::new("git").args(["init", "--quiet", "--object-format=sha256"])
            .arg(&repo).output().unwrap();
        assert!(init.status.success(), "{}", String::from_utf8_lossy(&init.stderr));
        let git = Git::open(&repo).unwrap();
        git.text(&["config", "gc.auto", "0"]).unwrap();
        git.text(&["config", "maintenance.auto", "false"]).unwrap();
        git.text(&["-c", "user.name=Check Test", "-c", "user.email=check@example.invalid",
            "commit", "--allow-empty", "-qm", "sha256 candidate"]).unwrap();
        let full = git.resolve("HEAD").unwrap();
        assert_eq!(full.len(), 64);
        assert_eq!(git.resolve(&full[..40]).unwrap(), full);
        let error = measure_volume(&repo, &crate::work_items::Actor::human("alice").unwrap(), &full[..40], "ticket", "requirement").unwrap_err();
        assert!(error.to_string().contains("exact commit object ID"), "{error}");
    }

    fn pin(path: &str, blob: &str) -> Pin {
        Pin {
            path: path.into(),
            blob: blob.into(),
        }
    }

    #[test]
    fn a_comment_keeps_applicability_and_a_model_change_removes_it() {
        let recorded = Inputs {
            paths: vec![pin("bracket.sc", "b1")],
            requirements: vec![],
            selection: Value::Null,
            method: "measure".into(),
            version: "1".into(),
            units: "mm".into(),
        };
        let same = recorded.clone();
        assert!(applies(&recorded, &same));
        let changed = Inputs {
            paths: vec![pin("bracket.sc", "b2")],
            ..same.clone()
        };
        assert!(!applies(&recorded, &changed));
        assert!(
            stale_reasons(&recorded, &changed)
                .iter()
                .any(|reason| reason.contains("blobs"))
        );
    }

    #[test]
    fn sorted_paths_and_requirements_are_the_same_inputs() {
        let a = Inputs {
            paths: vec![pin("a.sc", "1"), pin("b.sc", "2")],
            requirements: vec![
                RequirementPin {
                    id: "r1".into(),
                    blob: "x".into(),
                },
                RequirementPin {
                    id: "r2".into(),
                    blob: "y".into(),
                },
            ],
            selection: Value::Null,
            method: "measure".into(),
            version: "1".into(),
            units: "mm".into(),
        };
        let mut b = a.clone();
        b.paths.reverse();
        b.requirements.reverse();
        assert!(applies(&a, &b));
        assert!(stale_reasons(&a, &b).is_empty(), "applicability and the explanation must agree");
    }

    #[test]
    fn an_unknown_or_assumed_mass_is_never_a_pass() {
        assert!(matches!(
            mass_outcome(50.0, &Mass::Unknown),
            MassOutcome::NotChecked(_)
        ));
        assert!(matches!(
            mass_outcome(50.0, &Mass::Assumed(10.0)),
            MassOutcome::NotChecked(_)
        ));
    }

    #[test]
    fn a_declared_mass_needs_confirmation_and_says_so() {
        assert_eq!(
            mass_outcome(
                50.0,
                &Mass::Declared {
                    mass: 10.0,
                    confirmed: false
                }
            ),
            MassOutcome::NeedsConfirmation { mass: 10.0 }
        );
        assert_eq!(
            mass_outcome(
                50.0,
                &Mass::Declared {
                    mass: 10.0,
                    confirmed: true
                }
            ),
            MassOutcome::IncludesDeclared {
                pass: true,
                mass: 10.0
            }
        );
    }

    #[test]
    fn a_missing_input_wins_over_a_declaration() {
        let outcome = mass_outcome_with_inputs(
            50.0,
            &Mass::Declared {
                mass: 1.0,
                confirmed: true,
            },
            &["material".into()],
        );
        assert!(
            matches!(outcome, MassOutcome::NotChecked(message) if message.contains("material"))
        );
    }

    #[test]
    fn pinned_paths_are_the_blobs_at_the_named_revision() {
        let temp = crate::work_items::test_support::Temp::new("check-pin");
        let run = |args: &[&str]| {
            let output = std::process::Command::new("git").current_dir(&temp).args(args).env("LC_ALL", "C").output().unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        };
        run(&["init", "-q", "-b", "main", "."]); run(&["config", "user.name", "T"]); run(&["config", "user.email", "t@e"]);
        run(&["config", "gc.auto", "0"]); run(&["config", "maintenance.auto", "false"]);
        std::fs::write(temp.join("a.sc"), b"v1").unwrap(); run(&["add", "a.sc"]); run(&["commit", "-q", "-m", "one"]);
        let first = super::super::git::Git::open(&temp).unwrap().resolve("HEAD").unwrap();
        std::fs::write(temp.join("a.sc"), b"v2").unwrap(); run(&["add", "a.sc"]); run(&["commit", "-q", "-m", "two"]);
        let pins = pin_paths(&temp, &first, &["a.sc".into()]).unwrap();
        let pins2 = pin_paths(&temp, "HEAD", &["a.sc".into()]).unwrap();
        assert_ne!(pins[0].blob, pins2[0].blob, "the revision decides the pin");
        assert!(pin_paths(&temp, &first, &["missing.sc".into()]).is_err());
        let git = Git::open(&temp).unwrap();
        let latest = git.resolve("HEAD").unwrap();
        git.text(&["update-ref", "refs/heads/check-inputs", &first]).unwrap();
        let (moved, _) = pin_inputs_after_resolve(&temp, "refs/heads/check-inputs", &["a.sc".into()], &[], || {
            git.text(&["update-ref", "refs/heads/check-inputs", &latest, &first])?;
            Ok(())
        }).unwrap();
        assert_eq!(moved, pins, "lookup must not resolve the now-moved ref again");
        assert_eq!(git.resolve("refs/heads/check-inputs").unwrap(), latest);
    }

    #[test]
    fn a_measured_miss_stays_a_miss() {
        assert_eq!(
            mass_outcome(5.0, &Mass::Measured(7.5)),
            MassOutcome::Measured {
                pass: false,
                mass: 7.5
            }
        );
    }

    #[test]
    fn invalid_mass_or_limit_is_never_a_pass_or_miss() {
        for mass in [-1.0, f64::NAN, f64::INFINITY] {
            assert!(matches!(mass_outcome(50.0, &Mass::Measured(mass)), MassOutcome::NotChecked(_)));
            assert!(matches!(mass_outcome(50.0, &Mass::Declared { mass, confirmed: true }), MassOutcome::NotChecked(_)));
        }
        for limit in [-1.0, f64::NAN, f64::INFINITY] {
            assert!(matches!(mass_outcome(limit, &Mass::Measured(10.0)), MassOutcome::NotChecked(_)));
        }
    }

    const ENVELOPE_GOAL: &str = "goal";
    const ENVELOPE_REQUIREMENT: &str = "requirement";

    fn box_design(length: u32, width: u32, height: u32) -> Vec<u8> {
        let mut design = solidcraft_engine::Session::default();
        design
            .execute("solid.box", &serde_json::json!({"length": length, "width": width, "height": height}))
            .unwrap();
        solidcraft_io::write_design(&design.doc)
    }

    fn sketch_design() -> Vec<u8> {
        let mut design = solidcraft_engine::Session::default();
        design.execute("sketch.create", &serde_json::json!({"plane": "XY"})).unwrap();
        design
            .execute("sketch.rectangle.two_point", &serde_json::json!({"p0": [0, 0], "p1": [20, 30]}))
            .unwrap();
        solidcraft_io::write_design(&design.doc)
    }

    fn envelope_requirement(max_mm: [f64; 3]) -> crate::work_items::Item {
        let mut rule = crate::work_items::Item::new(
            ENVELOPE_REQUIREMENT.into(),
            "requirement",
            "Envelope limit".into(),
        );
        rule.extra.insert("envelope".into(), serde_json::json!({"path": "Bracket.sc", "max_mm": max_mm}));
        rule
    }

    fn volume_requirement(max_mm3: f64) -> crate::work_items::Item {
        let mut rule = crate::work_items::Item::new(
            ENVELOPE_REQUIREMENT.into(),
            "requirement",
            "Volume limit".into(),
        );
        rule.extra.insert("volume_limit".into(), serde_json::json!({"path": "Bracket.sc", "max_mm3": max_mm3}));
        rule
    }

    /// A project with one box design and a goal that links (or does not link) its requirement.
    fn envelope_project(
        design: &[u8],
        requirement: crate::work_items::Item,
        linked: bool,
    ) -> (crate::work_items::test_support::Temp, Git, String) {
        use crate::work_items::{Item, Link};
        let root = crate::work_items::test_support::scratch_repo();
        std::fs::write(root.join("Bracket.sc"), design).unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "-A"]).unwrap();
        git.text(&["commit", "-qm", "envelope fixture"]).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let mut goal = Item::new(ENVELOPE_GOAL.into(), "goal", "Envelope goal".into());
        if linked {
            goal.links.push(Link {
                rel: "requires".into(),
                id: ENVELOPE_REQUIREMENT.into(),
                extra: Default::default(),
            });
        }
        let tree = git
            .tree_from(
                Some(&head),
                &[
                    (Item::path(ENVELOPE_GOAL), Some(format::item_bytes(&goal).unwrap())),
                    (Item::path(ENVELOPE_REQUIREMENT), Some(format::item_bytes(&requirement).unwrap())),
                ],
            )
            .unwrap();
        let tip = git.commit_object(&tree, std::slice::from_ref(&head), "envelope candidate").unwrap();
        (root, git, tip)
    }

    fn assert_extents(actual: [f64; 3], expected: [f64; 3]) {
        for (actual, expected) in actual.into_iter().zip(expected) {
            assert!((actual - expected).abs() < 1e-6, "{actual} != {expected}");
        }
    }

    #[test]
    fn an_envelope_that_fits_passes() {
        let (root, git, tip) =
            envelope_project(&box_design(20, 30, 40), envelope_requirement([20.0, 30.0, 40.0]), true);
        let check = measure_constraint(&git, &tip, ENVELOPE_GOAL, ENVELOPE_REQUIREMENT).unwrap();
        assert_eq!(check.result, CheckResult::Pass);
        assert_eq!(check.measured, None);
        assert_extents(check.extents_mm.unwrap(), [20.0, 30.0, 40.0]);
        assert!(check.uncovered.is_empty());
        assert_eq!(check.inputs.method, ENVELOPE_METHOD);
        assert_eq!(check.inputs.units, "mm");
        assert_eq!(check.inputs.version, VOLUME_ENGINE);
        assert_eq!(check.inputs.selection, Value::String("whole_design".into()));
        assert_eq!(check.inputs.paths.len(), 1);
        assert_eq!(check.inputs.paths[0].path, "Bracket.sc");
        assert_eq!(check.inputs.paths[0].blob, git.resolve(&format!("{tip}:Bracket.sc")).unwrap());
        assert_eq!(
            check.inputs.requirements,
            [RequirementPin {
                id: ENVELOPE_REQUIREMENT.into(),
                blob: git.resolve(&format!("{tip}:{}", format::Item::path(ENVELOPE_REQUIREMENT))).unwrap(),
            }]
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_envelope_miss_on_one_axis_misses() {
        let (root, git, tip) =
            envelope_project(&box_design(20, 30, 40), envelope_requirement([20.0, 29.0, 40.0]), true);
        let check = measure_constraint(&git, &tip, ENVELOPE_GOAL, ENVELOPE_REQUIREMENT).unwrap();
        assert_eq!(check.result, CheckResult::Miss);
        assert_eq!(check.measured, None);
        assert_extents(check.extents_mm.unwrap(), [20.0, 30.0, 40.0]);
        assert!(check.uncovered.is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn axes_are_not_reordered() {
        let (root, git, tip) =
            envelope_project(&box_design(20, 30, 40), envelope_requirement([40.0, 30.0, 20.0]), true);
        let check = measure_constraint(&git, &tip, ENVELOPE_GOAL, ENVELOPE_REQUIREMENT).unwrap();
        assert_eq!(check.result, CheckResult::Miss, "sorting limits would let the 40 mm Z extent pass");
        assert_extents(check.extents_mm.unwrap(), [20.0, 30.0, 40.0]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_limit_exactly_equal_to_the_extent_passes() {
        let (root, git, tip) =
            envelope_project(&box_design(20, 30, 40), envelope_requirement([20.0, 35.0, 45.0]), true);
        let check = measure_constraint(&git, &tip, ENVELOPE_GOAL, ENVELOPE_REQUIREMENT).unwrap();
        assert_eq!(check.result, CheckResult::Pass, "the X limit equals the X extent exactly");
        assert_extents(check.extents_mm.unwrap(), [20.0, 30.0, 40.0]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_manual_requirement_is_uncovered() {
        let manual = crate::work_items::Item::new(
            ENVELOPE_REQUIREMENT.into(),
            "requirement",
            "Manual requirement".into(),
        );
        let (root, git, tip) = envelope_project(&box_design(20, 30, 40), manual, true);
        let check = measure_constraint(&git, &tip, ENVELOPE_GOAL, ENVELOPE_REQUIREMENT).unwrap();
        assert_eq!(check.result, CheckResult::Manual);
        assert_eq!(check.measured, None);
        assert_eq!(check.extents_mm, None);
        assert_eq!(check.uncovered, vec!["no measurable constraint".to_string()]);
        assert!(check.inputs.paths.is_empty());
        assert_eq!(check.inputs.method, "intcad.manual", "a manual check has its own neutral method");
        assert!(check.inputs.units.is_empty(), "a manual check measures no unit");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_sketch_design_is_not_checked() {
        let sketch = sketch_design();
        let (root, git, tip) =
            envelope_project(&sketch, envelope_requirement([20.0, 30.0, 40.0]), true);
        let check = measure_constraint(&git, &tip, ENVELOPE_GOAL, ENVELOPE_REQUIREMENT).unwrap();
        assert_eq!(check.result, CheckResult::NotChecked);
        assert_eq!(check.measured, None);
        assert_eq!(check.extents_mm, None);
        assert_eq!(
            check.uncovered,
            vec!["the local envelope method only covers a design with one box feature".to_string()],
            "the envelope path must name its own design limit"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_goal_that_does_not_require_it_is_refused() {
        let (root, git, tip) =
            envelope_project(&box_design(20, 30, 40), envelope_requirement([20.0, 30.0, 40.0]), false);
        let error = measure_constraint(&git, &tip, ENVELOPE_GOAL, ENVELOPE_REQUIREMENT).unwrap_err();
        assert!(matches!(error, CheckError::Missing(_)), "{error:?}");
        assert!(error.to_string().contains("not linked"), "{error}");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_volume_path_is_unchanged_through_measure_constraint() {
        let (root, git, tip) =
            envelope_project(&box_design(20, 30, 40), volume_requirement(24_000.0), true);
        let (direct, _) = recompute_volume(&git, &tip, ENVELOPE_GOAL, ENVELOPE_REQUIREMENT).unwrap();
        let dispatched = measure_constraint(&git, &tip, ENVELOPE_GOAL, ENVELOPE_REQUIREMENT).unwrap();
        assert_eq!(dispatched, direct);
        assert_eq!(dispatched.inputs.method, VOLUME_METHOD);
        assert_eq!(dispatched.inputs.units, "mm3");
        assert_eq!(dispatched.extents_mm, None);
        assert!((dispatched.measured.unwrap() - 24_000.0).abs() < 1e-6);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_missing_or_invalid_bounding_box_has_no_extents() {
        assert_eq!(extents_from_bbox(None), None);
        let bbox = serde_json::json!({"min": [0.0, 0.0, 0.0], "max": [20.0, 30.0, 40.0]});
        assert_eq!(extents_from_bbox(Some(&bbox)), Some([20.0, 30.0, 40.0]));
        for bbox in [
            serde_json::json!({"min": [0.0, 0.0, 0.0]}),
            serde_json::json!({"max": [20.0, 30.0, 40.0]}),
            serde_json::json!({"min": [0.0, 0.0, 0.0], "max": [20.0, 0.0, 40.0]}),
            serde_json::json!({"min": [0.0, 0.0, 0.0], "max": [20.0, 30.0]}),
            serde_json::json!({"min": [0.0, 0.0, 0.0], "max": [20.0, 30.0, "40"]}),
            serde_json::json!({"min": [0.0, 0.0, 0.0, 0.0], "max": [20.0, 30.0, 40.0, 0.0]}),
            serde_json::json!({"min": [-1.0e308, 0.0, 0.0], "max": [1.0e308, 30.0, 40.0]}),
        ] {
            assert_eq!(extents_from_bbox(Some(&bbox)), None, "{bbox}");
        }
    }

    #[test]
    fn a_check_without_extents_serializes_as_before() {
        let legacy = r#"{"inputs":{"paths":[],"requirements":[],"selection":null,"method":"m","version":"1","units":"mm3"},"measured":1.0,"uncovered":["stress not measured"],"result":"pass"}"#;
        let check: Check = serde_json::from_str(legacy).unwrap();
        assert_eq!(check.extents_mm, None);
        assert_eq!(serde_json::to_string(&check).unwrap(), legacy, "a legacy check must round-trip byte for byte");
        assert!(serde_json::to_value(&check).unwrap().get("extents_mm").is_none());

        let mut with = check;
        with.extents_mm = Some([20.0, 30.0, 40.0]);
        let encoded = serde_json::to_string(&with).unwrap();
        assert!(encoded.contains(r#""extents_mm":[20.0,30.0,40.0]"#), "{encoded}");
        assert_eq!(serde_json::from_str::<Check>(&encoded).unwrap(), with);
    }
}
