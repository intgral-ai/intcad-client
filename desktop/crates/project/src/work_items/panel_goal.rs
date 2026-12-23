//! Native Tickets goal review and explicit human closure. Git records are not credentials.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
    Actor, Event, Git, GitError, Item, Lock, WorkItems, WorkItemsError, action,
    check::{self, Check, CheckError, CheckResult},
    format,
    gate::{self, GateReport, RequirementVerdict},
    git::{DefinitionRefError, RefUpdate},
    kinds, panel_definition, policy,
    policy::Change,
    store::{self, StoreError, task_ref_parts},
};

const CLOSURE: &str = "goal_closure";
const MEASUREMENT: &str = "check_measurement";

/// An exact, native-issued acceptance review. The browser receives only its display data;
/// the writer receives the original frozen candidate and destination.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptanceReview {
    pub id: String,
    pub item: String,
    pub tip: String,
    pub title: String,
    pub design_name: Option<String>,
    pub destination: DeliveryDestination,
    pub destination_tip: String,
    pub can_accept: bool,
    pub picture: Option<String>,
    #[serde(skip)]
    preview: Option<(super::panel_history_snapshot::DecisionOptionModel, solidcraft_engine::render::Camera)>,
    pub rows: Vec<AcceptanceRow>,
    #[serde(skip)]
    frozen: super::integrate::FrozenReview,
    #[serde(skip)]
    actor: Actor,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptanceRow {
    id: String,
    title: String,
    description: String,
    source_quote: Option<String>,
    verdict: Value,
    manual: bool,
    measured: Option<f64>,
    extents: Option<[f64; 3]>,
    units: Option<String>,
}

/// Names and recorded version information for the destination, independent of the goal's model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryDestination {
    pub main: bool,
    pub design_name: Option<String>,
    pub updated_at: Option<String>,
    pub updated_by: Option<String>,
}

impl DeliveryDestination {
    pub fn read(git: &Git, reference: &str, tip: &str, main: Option<&str>) -> Self {
        let main = main == Some(reference);
        let design_name = super::contribution::primary_design(git, tip).ok().as_deref()
            .and_then(|path| Path::new(path).file_stem()).and_then(|name| name.to_str()).map(str::to_owned);
        let version = (!main).then(|| git.text(&["log", "-1", "--format=%cI%x09%an", tip]).ok()).flatten();
        let (updated_at, updated_by) = version.as_deref().and_then(|text| text.split_once('\t'))
            .map_or((None, None), |(time, author)| (Some(time.to_owned()), Some(author.to_owned())));
        Self { main, design_name, updated_at, updated_by }
    }
}

impl AcceptanceReview {
    pub fn open(
        root: &Path, actor: Actor, item: &str, tip: &str, authorized: impl Fn() -> bool,
    ) -> Result<Self, super::PageError> {
        use super::panel::ComparisonFailure;
        policy::authorize(&actor, &Change::LegacyDeliver)
            .map_err(|error| super::PageError::refused(super::RefusalReason::PersonOnly, error.to_string()))?;
        let check_error = |error: CheckError| super::PageError::of_check_read(&error);
        let git = Git::open(root).map_err(|error| check_error(error.into()))?
            .exact_local_objects().with_strict_refs();
        // The goal's pin and its destination are read under one bounded window …
        let pin = git.bounded_history(false);
        complete_local(&pin).map_err(|error| check_error(error.into()))?;
        let source = WorkItems::task_ref_for(item);
        if !exact_ref(&pin, &source, tip).map_err(|error| check_error(error.into()))? {
            return Err(super::PageError::refused(super::RefusalReason::CheckoutChanged, "the goal moved; open the review again"));
        }
        let (definition, bytes) = check::read_definition_at(&pin, tip, item).map_err(check_error)?;
        let spec = kinds::goal(&bytes).map_err(|error| check_error(CheckError::Format(error.to_string())))?;
        let target = spec.delivery_target.as_deref().filter(|reference| super::deliver::is_panel_destination(reference))
            .ok_or_else(|| super::PageError::refused(super::RefusalReason::SelectItem, "choose a delivery destination first"))?;
        let target_tip = pin.ref_target(target).map_err(|error| check_error(error.into()))?
            .ok_or_else(|| super::PageError::refused(super::RefusalReason::CheckoutChanged, "the delivery destination moved"))?;
        if !authorized() {
            return Err(super::PageError::refused(super::RefusalReason::SignIn, "sign in again before preparing this delivery review"));
        }
        let integration_error = |error| ComparisonFailure::from_integration_read(error).error;
        let mut integration = super::Integration::start_pinned(root, (&source, tip), (target, &target_tip))
            .map_err(integration_error)?;
        if !integration.conflicts().map_err(integration_error)?.is_empty() {
            return Err(super::PageError::refused(super::RefusalReason::ChooseEachFile,
                "bring the destination changes into the goal and review it again"));
        }
        let candidate = integration.finish_review_authorized(Some(item), &actor, "Work Items: review goal for acceptance", authorized)
            .map_err(integration_error)?;
        drop(integration);
        // … and the review is read under a fresh one. The merge above is a write, and on Windows
        // each of its `git.exe` starts costs 95–207 ms (#178); charging those starts to the read
        // window above made this page refuse with "reading the project history took too long"
        // once the merge was slow (#324). Only the reads are charged to a read window.
        let git = git.bounded_history(false);
        let frozen = super::deliver::read_frozen_review(&git, item, &candidate.review)
            .map_err(|error| ComparisonFailure::from_delivery(error).error)?;
        let report = gate::evaluate_review(&git, item, &candidate.review).map_err(check_error)?;
        let mut rows = Vec::with_capacity(report.requirements.len());
        let verdicts = gate_event(&report)["requirements"].take();
        for ((id, verdict, check), row) in report.requirements.iter().zip(verdicts.as_array().expect("gate records requirement rows")) {
            let bytes = git.blob(&frozen.commit, &Item::path(id)).map_err(|error| check_error(error.into()))?;
            let (title, description) = bytes.as_deref().and_then(|bytes| format::parse_item(bytes).ok())
                .map_or_else(|| (String::new(), String::new()), |item| (item.title, item.description));
            let source_quote = bytes.as_deref().and_then(|bytes| kinds::requirement(bytes).ok())
                .and_then(|spec| spec.source).and_then(|source| source.quote);
            rows.push(AcceptanceRow {
                id: id.clone(), title, description, source_quote, verdict: row["verdict"].clone(),
                manual: GateReport::requires_manual_confirmation(verdict, check.as_ref()),
                measured: check.as_ref().and_then(|check| check.measured),
                extents: check.as_ref().and_then(|check| check.extents_mm),
                units: check.as_ref().map(|check| check.inputs.units.clone()),
            });
        }
        let preview = spec.design_path.as_deref().and_then(|path| {
            let model = super::panel_history_snapshot::candidate_model(&git, &frozen.commit, path)?;
            let camera = model.camera;
            Some((model, camera))
        });
        let picture = preview.as_ref().and_then(|(model, camera)| model.picture(camera).ok());
        let design_name = spec.design_path.as_deref().and_then(|path| Path::new(path).file_stem())
            .and_then(|name| name.to_str()).map(str::to_owned);
        let main = git.main_worktree_ref().map_err(|error| check_error(error.into()))?;
        let destination = DeliveryDestination::read(&git, target, &frozen.target, main.as_deref());
        Ok(Self { id: candidate.review, item: item.into(), tip: tip.into(), title: definition.title,
            design_name, destination, destination_tip: frozen.target.clone(),
            can_accept: report.ready_for_human_acceptance(), picture, preview, rows, frozen, actor })
    }

    pub fn target_ref(&self) -> &str { &self.frozen.target_ref }

    pub fn actor(&self) -> &Actor { &self.actor }

    pub fn update_preview(&mut self, update: impl FnOnce(&mut solidcraft_engine::render::Camera, solidcraft_engine::render::Camera)) {
        if let Some((model, camera)) = &mut self.preview {
            update(camera, model.camera);
            if let Ok(picture) = model.picture(camera) {
                self.picture = Some(picture);
            }
        }
    }

    pub fn publish(
        &self, root: &Path, checked: &[String], admit: impl FnOnce() -> Result<(), action::ActionError>,
    ) -> (super::panel::DeliveryChangeOutcome, String) {
        let admit = std::cell::Cell::new(Some(admit));
        let admitted = std::cell::Cell::new(None);
        let authorized = || match admitted.get() {
            Some(value) => value,
            None => {
                // The acceptance writer runs the admission once; its write boundary and its
                // publication consult the same verdict.
                let value = admit.take().expect("acceptance authorizes its writer once")().is_ok();
                admitted.set(Some(value));
                value
            }
        };
        super::deliver::publish_acceptance(root, &self.actor, &self.item, &self.id, &self.frozen, checked,
            &authorized)
    }

    pub fn accept_later(
        &self, root: &Path, checked: &[String], admit: impl FnOnce() -> Result<(), action::ActionError>,
    ) -> super::panel::DeliveryChangeOutcome {
        let admit = std::cell::Cell::new(Some(admit));
        let mut proposed = None;
        let result = close_goal_locked(root, &self.actor, &self.item, &self.id,
            || admit.take().expect("acceptance authorizes its writer once")().is_ok(),
            Some((checked, &self.frozen)), |commit| proposed = Some(commit.to_owned())).map(|closed| closed.commit);
        self.secondary_outcome(result, proposed)
    }

    pub fn decline(
        &self, root: &Path, reason: &str, admit: impl FnOnce() -> Result<(), action::ActionError>,
    ) -> super::panel::DeliveryChangeOutcome {
        let mut proposed = None;
        let result = self.record_return(root, reason, admit, |commit| proposed = Some(commit.to_owned()));
        self.secondary_outcome(result, proposed)
    }

    fn record_return(
        &self, root: &Path, reason: &str, admit: impl FnOnce() -> Result<(), action::ActionError>,
        began: impl FnOnce(&str),
    ) -> Result<String, WorkItemsError> {
        let git = Git::open(root)?.exact_local_objects().with_strict_refs();
        let lock = Lock::acquire(&git)?;
        if super::deliver::read_frozen_review(&git, &self.item, &self.id)
            .map_err(work_item_delivery_error)? != self.frozen
            || git.ref_target(&self.frozen.source_ref)?.as_deref() != Some(&self.frozen.source)
            || git.ref_target(&self.frozen.target_ref)?.as_deref() != Some(&self.frozen.target)
        {
            return Err(work_item_refused("the reviewed design or destination changed"));
        }
        let mut event = Event::new("comment", self.actor.label(), Some(reason.into()));
        event.extra.insert("acceptance_review".into(), json!(self.id));
        let changes = [(Item::event_path(&self.item, &format::new_id()), Some(format::event_bytes(&event)?))];
        let message = super::actor::attributed_message("Work Items: return goal for changes", &self.actor)
            .map_err(work_item_refused)?;
        admit().map_err(|_| WorkItemsError::WriterRevoked)?;
        let candidate = format!("refs/intcad/candidates/{}", self.id);
        let pins = [(self.frozen.target_ref.as_str(), self.frozen.target.as_str()), (candidate.as_str(), self.frozen.commit.as_str())];
        let recorded = store::commit_reviewed_with_lock(&git, &lock, &self.frozen.source_ref, &self.frozen.source,
            &changes, &message, &pins, began)?;
        Ok(recorded.commit)
    }

    fn secondary_outcome(
        &self, result: Result<String, WorkItemsError>, proposed: Option<String>,
    ) -> super::panel::DeliveryChangeOutcome {
        use super::panel::DeliveryChangeOutcome;
        let target = self.frozen.target_ref.clone();
        match (result, proposed) {
            (Ok(commit), _) => DeliveryChangeOutcome::Recorded { target, commit, paths: Vec::new() },
            (Err(error), Some(commit)) => DeliveryChangeOutcome::Uncertain {
                target, commit, error: super::PageError::interrupted(error.to_string()),
            },
            (Err(error), None) => DeliveryChangeOutcome::Refused { error: super::PageError::of_work_items(&error), identity: false },
        }
    }
}
/// Historical check records included in the verified delivery receipt.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DeliveryEvidence {
    reviewer: String,
    rows: Vec<DeliveryEvidenceRow>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
struct DeliveryEvidenceRow {
    title: String,
    #[serde(flatten)]
    verdict: DeliveryEvidenceVerdict,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum DeliveryEvidenceVerdict {
    Measured { measured: Option<f64>, extents: Option<[f64; 3]> },
    Waived { actor: Option<String>, reason: Option<String>, measured: Option<f64>, extents: Option<[f64; 3]> },
    Accepted,
    Unchecked,
    Unavailable,
}

#[derive(Deserialize)]
struct RecordedAcceptance {
    reviewer: String,
    actor_provenance: String,
    review: String,
    candidate_tree: String,
    checked: Vec<String>,
    verdicts: Vec<RecordedAcceptanceRow>,
}

#[derive(Deserialize)]
struct RecordedAcceptanceRow {
    id: String,
    verdict: String,
    decision: Option<String>,
    check: Option<Check>,
}

/// Read the acceptance evidence from a verified receipt at its immutable version.
pub fn delivery_evidence(git: &Git, item: &str, receipt: &super::deliver::Receipt) -> Option<DeliveryEvidence> {
    let git = &git.evidence_reads();
    let Some(value) = receipt.event.extra.get("acceptance") else {
        return closed_delivery_evidence(git, item, receipt);
    };
    let acceptance: RecordedAcceptance = serde_json::from_value(value.clone()).ok()?;
    let commit = receipt.commit.as_str();
    let recorded_actor = super::actor::read_recorded_actor(&git.text(&["log", "-1", "--format=%B", commit]).ok()?).ok()??;
    if recorded_actor.is_agent() || recorded_actor.label() != acceptance.reviewer || acceptance.reviewer != receipt.event.actor
        || acceptance.actor_provenance != recorded_actor.provenance() || format::safe_id(&acceptance.review).is_err()
        || receipt.event.extra.get("candidate").and_then(Value::as_str) != Some(acceptance.candidate_tree.as_str())
    {
        return None;
    }
    let checked: BTreeSet<_> = acceptance.checked.iter().map(String::as_str).collect();
    let human_rows = acceptance.verdicts.iter().filter(|row| row.verdict == "human_checked")
        .map(|row| row.id.as_str()).collect::<BTreeSet<_>>();
    if checked.len() != acceptance.checked.len() || checked != human_rows {
        return None;
    }
    delivery_evidence_rows(git, item, receipt, acceptance.reviewer, acceptance.verdicts)
}

fn delivery_evidence_rows(
    git: &Git, item: &str, receipt: &super::deliver::Receipt, reviewer: String, verdicts: Vec<RecordedAcceptanceRow>,
) -> Option<DeliveryEvidence> {
    let (goal, _) = check::read_definition_at(git, &receipt.commit, item).ok()?;
    let requirements: BTreeSet<_> = goal.links.iter().filter(|link| link.rel == "requires").map(|link| link.id.as_str()).collect();
    let ids: BTreeSet<_> = verdicts.iter().map(|row| row.id.as_str()).collect();
    if goal.kind != "goal" || requirements != ids || ids.len() != verdicts.len() { return None; }
    let tree = receipt.event.extra.get("candidate")?.as_str()?;
    let rows = verdicts.iter().map(|row| {
        let (definition, bytes) = check::read_definition_at(git, &receipt.commit, &row.id).ok()?;
        let spec = kinds::requirement(&bytes).ok()?;
        let waiver_version = row.decision.as_ref().and_then(|decision| receipt.event.extra
            .get("waiver_versions")?.get(decision)?.as_str());
        let verdict = recorded_delivery_verdict(git, &receipt.commit, tree, row, &spec, waiver_version)
            .unwrap_or(DeliveryEvidenceVerdict::Unavailable);
        Some(DeliveryEvidenceRow { title: definition.title, verdict })
    }).collect::<Option<Vec<_>>>()?;
    Some(DeliveryEvidence { reviewer, rows })
}

fn closed_delivery_evidence(git: &Git, item: &str, receipt: &super::deliver::Receipt) -> Option<DeliveryEvidence> {
    let could_be_closure = receipt.event.extra.get("decision").and_then(Value::as_str)?;
    if !matches!(could_be_closure, "evidence" | "approved") { return None; }
    let source = receipt.event.extra.get("source")?.as_str()?;
    let tree = receipt.event.extra.get("candidate")?.as_str()?;
    let target = receipt.event.extra.get("target_ref")?.as_str()?;
    // A receipt that did not name the closure commit cannot prove which closure it used: the
    // current branch tip may have moved. Say the evidence is unavailable instead of guessing.
    let pinned = receipt.event.extra.get("closure_commit");
    let tip = pinned?.as_str()?.to_owned();
    let tip = check::exact_commit(git, &tip).ok()?;
    let recorded_parents = check::raw_commit_parents(git, &receipt.commit).ok()?;
    // Older receipts did not name the closure commit. Accept a unique historic
    // closure only when the same source, target, parents and candidate tree match.
    let mut matches = read_closure_evidence_at(git, item, &tip).ok()?.into_iter().filter(|closure| {
        closure.status == ClosureEvidenceStatus::Verified && closure.candidate_tree == tree
            && closure.commit == tip
            && super::deliver::read_review_record(git, &closure.review).is_ok_and(|review| {
                review.source == source && review.target_ref == target && review.parents == recorded_parents
            })
    });
    let closure = matches.next()?;
    if matches.next().is_some() { return None; }
    let time = |commit: &str| git.text(&["log", "-1", "--format=%ct", commit]).ok()?.parse::<i64>().ok();
    if time(&closure.commit)? > time(&receipt.commit)? { return None; }
    let verdicts = closure.verdicts.into_iter().map(|row| {
        let mut checks = closure.measurements.iter().filter(|check| check.inputs.requirements
            .iter().any(|pin| pin.id == row.requirement));
        let check = checks.next().cloned();
        let check = if checks.next().is_none() { check } else { None };
        RecordedAcceptanceRow { id: row.requirement, verdict: row.verdict, decision: row.decision, check }
    }).collect();
    delivery_evidence_rows(git, item, receipt, closure.actor, verdicts)
}

fn recorded_delivery_verdict(
    git: &Git, commit: &str, tree: &str, row: &RecordedAcceptanceRow, spec: &kinds::RequirementSpec,
    waiver_version: Option<&str>,
) -> Option<DeliveryEvidenceVerdict> {
    let check = row.check.as_ref();
    if let Some(check) = check {
        let (paths, method, units) = match &spec.constraint {
            kinds::Constraint::Manual => (Vec::new(), check::MANUAL_METHOD, ""),
            kinds::Constraint::VolumeLimit { path, .. } => (vec![path.clone()], check::VOLUME_METHOD, "mm3"),
            kinds::Constraint::Envelope { path, .. } => (vec![path.clone()], check::ENVELOPE_METHOD, "mm"),
        };
        let (path_pins, requirement_pins) = check::pin_inputs_at(git, commit, &paths, std::slice::from_ref(&row.id)).ok()?;
        if check.inputs.paths != path_pins || check.inputs.requirements != requirement_pins
            || check.inputs.selection != "whole_design" || check.inputs.version.is_empty()
            || check.inputs.method != method || check.inputs.units != units
        {
            return None;
        }
        let shape_matches = match (check.result, &spec.constraint, check.measured, check.extents_mm) {
            (CheckResult::Manual, kinds::Constraint::Manual, None, None) => true,
            (CheckResult::NotChecked, kinds::Constraint::VolumeLimit { .. } | kinds::Constraint::Envelope { .. }, None, None) => true,
            (result @ (CheckResult::Pass | CheckResult::Miss), kinds::Constraint::VolumeLimit { max_mm3, .. }, Some(value), None) =>
                value.is_finite() && value >= 0.0 && (value <= *max_mm3) == (result == CheckResult::Pass),
            (result @ (CheckResult::Pass | CheckResult::Miss), kinds::Constraint::Envelope { max_mm, .. }, None, Some(values)) =>
                values.iter().all(|value| value.is_finite() && *value >= 0.0)
                    && values.iter().zip(max_mm).all(|(value, limit)| *value <= *limit + 1e-6) == (result == CheckResult::Pass),
            _ => false,
        };
        if !shape_matches { return None; }
    }
    let measured = check.and_then(|check| check.measured);
    let extents = check.and_then(|check| check.extents_mm);
    match (row.verdict.as_str(), &row.decision, check.map(|check| check.result), spec.state) {
        ("pass", None, Some(CheckResult::Pass), kinds::RequirementState::Confirmed) =>
            Some(DeliveryEvidenceVerdict::Measured { measured, extents }),
        ("human_checked", None, Some(CheckResult::Manual), kinds::RequirementState::Confirmed) =>
            Some(DeliveryEvidenceVerdict::Accepted),
        ("pending", None, None, kinds::RequirementState::Pending) =>
            Some(DeliveryEvidenceVerdict::Unchecked),
        ("waived", Some(decision), None | Some(CheckResult::Miss | CheckResult::NotChecked | CheckResult::Manual), kinds::RequirementState::Confirmed) => {
            format::safe_id(decision).ok()?;
            let (actor, reason) = waiver_version.and_then(|version| recorded_delivery_waiver(git, version, tree, &row.id, decision))
                .map_or((None, None), |choice| (Some(choice.by), Some(choice.reason)));
            Some(DeliveryEvidenceVerdict::Waived { actor, reason, measured, extents })
        }
        _ => None,
    }
}

fn recorded_delivery_waiver(
    git: &Git, version: &str, tree: &str, requirement: &str, decision: &str,
) -> Option<kinds::Choice> {
    let commit = check::exact_commit(git, version).ok()?;
    let commit = commit.as_str();
    let (definition, bytes) = check::read_definition_at(git, commit, decision).ok()?;
    if !definition.links.iter().any(|link| link.rel == "resolves" && link.id == requirement) { return None; }
    let choice = kinds::decision(&bytes).ok()?.choice?;
    let waiver = choice.waiver.as_ref()?;
    if waiver.candidate_tree != tree || !waiver.requirements.iter().any(|id| id == requirement)
        || choice.by.trim().is_empty() || choice.reason.trim().is_empty()
        || !gate::choice_is_person_made(git, commit, &Item::path(decision), decision, &choice, gate::MAX_HISTORY, true).ok()?
    {
        return None;
    }
    Some(choice)
}

const UNVERIFIED: &str = "reported_unverified";

/// Display-only review. The confirmation authority remains in the native panel.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalReviewView {
    pub id: String,
    pub context: String,
    pub item: String,
    pub reference: String,
    pub tip: String,
    pub tree: String,
    pub actor: String,
    pub check: Option<Check>,
    pub max_mm3: Option<f64>,
    pub can_confirm: bool,
    pub reasons: Vec<String>,
}

/// A successful native write, not an assertion from the view or read from Git.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalReceipt {
    pub commit: String,
    pub reference: String,
    pub check_path: String,
    pub closure_path: String,
}

/// A gated closure record on the goal's task branch and the evidence it recorded.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalClosed {
    pub commit: String,
    pub report: GateReport,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum GoalPublication {
    Recorded {
        receipt: GoalReceipt,
    },
    Stale,
    Refused {
        error: super::PageError,
        /// Set only for Git's missing-author-identity refusal; the page offers the one form.
        identity: bool,
    },
    /// Do not retry this confirmation. Inspect the exact proposed commit in local history.
    Uncertain {
        receipt: GoalReceipt,
        error: super::PageError,
    },
}

/// A historical decision and its locally recomputed evidence; not verified actor identity
/// and not necessarily applicable to the currently selected version.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalClosure {
    pub commit: String,
    pub closure_path: String,
    pub check_path: String,
    pub candidate: String,
    pub tree: String,
    pub actor: String,
    pub actor_provenance: &'static str,
    pub check: Check,
    pub max_mm3: f64,
    pub present: bool,
    pub applicable: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Request {
    pub(super) id: String,
    pub(super) context: String,
    pub(super) item: String,
    pub(super) tip: String,
    pub(super) actor: String,
    pub(super) trailers: String,
}

/// Move to a single-flight background worker. Runs only exact local reads and Engine.
pub struct GoalReviewJob {
    git: Git,
    request: Request,
}

/// Return to the native panel after observing the live checkout and account.
pub struct GoalReviewCompletion {
    pub(super) request: Request,
    pub(super) result: Result<Review, super::PageError>,
}

/// One consumed affirmative decision. The worker may write candidate objects
/// but cannot publish, even if its panel context or account goes away.
pub struct GoalConfirmJob {
    git: Git,
    request: Request,
    review: Review,
}

/// Return to Tickets' native owner for the live account and publication gate.
pub struct GoalConfirmCompletion {
    pub(super) request: Request,
    pub(super) prepared: Result<PreparedClosure, GoalPublication>,
}

/// One owner-admitted publication. It owns the exact prepared closure and may publish once, on a
/// worker; the owner has already revalidated the live checkout and account.
pub struct GoalPublicationJob {
    git: Git,
    request: Request,
    prepared: Option<PreparedClosure>,
    flight: std::sync::Arc<()>,
    /// The checkout that admitted this publication, carried to completion so its hold is keyed
    /// by the admitted root even if the window switches projects meanwhile.
    root: PathBuf,
}

/// A finished admitted publication, for the native owner's reconciliation.
pub struct GoalPublicationCompletion {
    pub(super) request: Request,
    pub(super) result: GoalPublication,
    pub(super) root: PathBuf,
    pub(super) _flight: std::sync::Arc<()>,
}

pub(super) struct PreparedClosure {
    receipt: GoalReceipt,
    checkout: Checkout,
    tip: String,
    task_refs: Vec<TaskRef>,
}

impl GoalConfirmJob {
    pub(super) fn new(git: &Git, request: Request, review: Review) -> Self {
        Self {
            git: git.operation(),
            request,
            review,
        }
    }

    pub fn run(self) -> GoalConfirmCompletion {
        self.run_checked(|| Ok(()))
    }

    pub fn run_checked(self, admit: impl FnOnce() -> Result<(), action::ActionError>) -> GoalConfirmCompletion {
        GoalConfirmCompletion {
            request: self.request,
            prepared: prepare(&self.git, self.review, admit),
        }
    }

    pub fn unavailable(self) -> GoalConfirmCompletion {
        GoalConfirmCompletion {
            request: self.request,
            prepared: Err(GoalPublication::Refused {
                error: super::PageError::unknown("the goal confirmation worker is unavailable"),
                identity: false,
            }),
        }
    }
}

impl GoalPublicationJob {
    /// The checkout admitted with this publication.
    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    pub(super) fn new(git: Git, request: Request, prepared: PreparedClosure, flight: std::sync::Arc<()>) -> Self {
        let root = git.root().to_owned();
        Self { git, request, prepared: Some(prepared), flight, root }
    }

    pub fn run(self) -> GoalPublicationCompletion {
        self.run_checked(|| Ok(()))
    }

    pub fn run_checked(mut self, admit: impl FnOnce() -> Result<(), action::ActionError>) -> GoalPublicationCompletion {
        let prepared = self.prepared.take().expect("one admitted goal publication");
        GoalPublicationCompletion {
            request: self.request,
            result: publish_checked(&self.git, prepared, admit),
            root: self.root,
            _flight: self.flight,
        }
    }

    /// The worker stopped without a result after admission. Publication may have happened, so
    /// the owner must keep the propose-and-recover hold instead of showing a failure or success.
    pub fn unavailable(&self) -> GoalPublicationCompletion {
        let receipt = self.prepared.as_ref().expect("one admitted goal publication").receipt.clone();
        GoalPublicationCompletion {
            request: self.request.clone(),
            result: GoalPublication::Uncertain {
                receipt,
                error: super::PageError::incomplete("the goal publication worker stopped"),
            },
            root: self.root.clone(),
            _flight: self.flight.clone(),
        }
    }
}

impl GoalPublicationCompletion {
    /// The checkout that admitted this publication, for the owner's hold and reload.
    pub fn root(&self) -> &std::path::Path {
        &self.root
    }
}

pub(super) struct Review {
    pub(super) view: GoalReviewView,
    pub(super) trailers: String,
    checkout: Checkout,
}

#[derive(PartialEq)]
struct Checkout {
    root: PathBuf,
    git_dir: PathBuf,
    head: String,
    branch: Option<String>,
}

fn symbolic(git: &Git, name: &str) -> Result<Option<String>, GitError> {
    let output = git.output(&["symbolic-ref", "--quiet", "--no-recurse", name])?;
    match output.status.code() {
        Some(0) => String::from_utf8(output.stdout)
            .map(|value| Some(value.trim_end_matches(['\r', '\n']).into()))
            .map_err(|_| invalid("the symbolic Git reference is not UTF-8")),
        Some(1) => Ok(None),
        _ => Err(invalid("could not inspect a symbolic Git reference")),
    }
}

fn invalid(message: impl Into<String>) -> GitError {
    GitError::Repository(message.into())
}

impl Checkout {
    fn read(git: &Git) -> Result<Self, GitError> {
        Ok(Self {
            root: git.root().into(),
            git_dir: git.git_dir().into(),
            head: git.resolve("HEAD")?,
            branch: symbolic(git, "HEAD")?,
        })
    }
}

impl GoalReviewJob {
    pub(super) fn new(git: &Git, request: Request) -> Self {
        Self {
            git: git.operation(),
            request,
        }
    }

    pub fn run(self) -> GoalReviewCompletion {
        let result = review(&self.git.bounded_history(false), &self.request);
        GoalReviewCompletion {
            request: self.request,
            result,
        }
    }

    /// Use to release the pending review when a scheduler cannot run this job.
    pub fn unavailable(self) -> GoalReviewCompletion {
        GoalReviewCompletion {
            request: self.request,
            result: Err(super::PageError::new(super::Situation::Unknown, "the goal review worker is unavailable")),
        }
    }
}

/// Whether a ref points exactly at `tip`, checked directly with one `rev-parse --verify` probe
/// instead of listing every local branch. The caller's bounded handle supplies the command budget.
fn exact_ref(git: &Git, reference: &str, tip: &str) -> Result<bool, GitError> {
    let output = git.output(&["rev-parse", "--verify", "--quiet", reference])?;
    Ok(output.status.success()
        && String::from_utf8_lossy(&output.stdout).trim_end() == tip)
}

fn complete_local(git: &Git) -> Result<(), GitError> {
    git.require_complete_local_objects()?;
    Ok(())
}

fn review(git: &Git, request: &Request) -> Result<Review, super::PageError> {
    let inspect = || -> Result<Review, CheckError> {
        complete_local(git)?;
        let reference = WorkItems::task_ref_for(&request.item);
        let tip = check::exact_commit(git, &request.tip)?;
        if !exact_ref(git, &reference, &tip)? {
            return Err(invalid("the canonical direct goal ref changed; refresh before reviewing").into());
        }
        let checkout = Checkout::read(git)?;
        let tree = git.commit_tree(&tip)?;
        let mut view = GoalReviewView {
            id: request.id.clone(),
            context: request.context.clone(),
            item: request.item.clone(),
            reference,
            tip,
            tree,
            actor: request.actor.clone(),
            check: None,
            max_mm3: None,
            can_confirm: false,
            reasons: Vec::new(),
        };
        match measure(git, &view.tip, &view.item) {
            Ok((evidence, limit)) => {
                view.reasons.extend(evidence.uncovered.iter().cloned());
                view.check = Some(evidence);
                view.max_mm3 = Some(limit);
            }
            Err(CheckError::Format(reason) | CheckError::Missing(reason)) => view.reasons.push(reason),
            Err(error) => return Err(error),
        }
        if view.check.is_some() {
            let refs = task_refs(git)?;
            for reason in [
                incoming_on_refs(git, &view, &refs)?,
                blocking_activity(git, &view.tip, &view.item)?,
            ]
            .into_iter()
            .flatten()
            {
                view.reasons.push(reason);
            }
            if task_refs(git)? != refs {
                return Err(invalid("the Work Item refs changed during review").into());
            }
        }
        if let Err(error) = require_unchecked(git, &view.reference) {
            view.reasons.push(error.to_string());
        }
        if !exact_ref(git, &view.reference, &view.tip)? || Checkout::read(git)? != checkout {
            return Err(invalid("the goal or checkout changed during review").into());
        }
        view.can_confirm = view.reasons.is_empty()
            && view
                .check
                .as_ref()
                .is_some_and(|check| check.result == CheckResult::Pass);
        Ok(Review { view, trailers: request.trailers.clone(), checkout })
    };
    inspect().map_err(|error| super::PageError::of_check_read(&error))
}

fn require_unchecked(git: &Git, reference: &str) -> Result<(), GitError> {
    if action::current_ref(git, reference) {
        return Err(invalid("switch off the goal branch before confirming closure"));
    }
    action::ensure_target_checkout(git, reference).map_err(|error| invalid(error.to_string()))
}

fn definition(git: &Git, tip: &str, id: &str) -> Result<Item, CheckError> {
    let path = Item::path(id);
    let Some((mode, oid)) = git.tree_entry(tip, &path)? else {
        return Err(CheckError::Missing(format!(
            "`{id}` has no definition at the pinned revision"
        )));
    };
    parse_definition(git, id, &mode, &oid)
}

fn parse_definition(git: &Git, id: &str, mode: &str, oid: &str) -> Result<Item, CheckError> {
    if !matches!(mode, "100644" | "100755") {
        return Err(CheckError::Format(format!("`{id}` is not a regular definition file")));
    }
    let item = format::parse_item(&git.history_blob(oid)?).map_err(|error| CheckError::Format(error.to_string()))?;
    if item.id != id || !item.editable() {
        return Err(CheckError::Format(format!(
            "`{id}` has an unsupported or mismatched definition"
        )));
    }
    Ok(item)
}

fn tree_files(git: &Git, tip: &str, path: &str) -> Result<Vec<(String, String, String)>, GitError> {
    let output = git.output(&[
        "-c",
        "advice.graftFileDeprecated=false",
        "ls-tree",
        "-r",
        "-z",
        "--full-tree",
        tip,
        "--",
        path,
    ])?;
    if !output.status.success() || !output.stderr.is_empty() {
        return Err(invalid("could not inspect the Work Items tree"));
    }
    let text = std::str::from_utf8(&output.stdout).map_err(|_| invalid("the Work Items tree has non-UTF-8 paths"))?;
    text.split_terminator('\0')
        .map(|entry| {
            let (meta, path) = entry
                .split_once('\t')
                .ok_or_else(|| invalid("invalid Git tree entry"))?;
            let mut fields = meta.split(' ');
            let (Some(mode), Some(_), Some(oid), None) = (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                return Err(invalid("invalid Git tree metadata"));
            };
            Ok((path.into(), mode.into(), oid.into()))
        })
        .collect()
}

fn measure(git: &Git, tip: &str, id: &str) -> Result<(Check, f64), CheckError> {
    let unsupported = |reason: &str| CheckError::Format(reason.into());
    let goal = definition(git, tip, id)?;
    let [link] = goal.links.as_slice() else {
        return Err(unsupported("closure requires exactly one explicit requirement link"));
    };
    if goal.kind != "goal"
        || !goal.extra.is_empty()
        || !goal.description.trim().is_empty()
        || link.rel != "requires"
        || !link.extra.is_empty()
    {
        return Err(unsupported(
            "only a standalone goal with one supported requirement can be closed here",
        ));
    }
    let requirement = definition(git, tip, &link.id)?;
    if requirement.kind != "requirement"
        || !requirement.links.is_empty()
        || !requirement.description.trim().is_empty()
        || requirement.extra.len() != 1
        || !requirement.extra.contains_key("volume_limit")
    {
        return Err(unsupported(
            "the requirement must contain only the typed whole-design volume limit",
        ));
    }
    for (path, mode, oid) in tree_files(git, tip, ".intcad/work-items")? {
        let Some(other) = path
            .strip_prefix(".intcad/work-items/")
            .and_then(|path| path.strip_suffix("/item.json"))
            .filter(|other| *other != id && *other != link.id)
        else {
            continue;
        };
        let peer = parse_definition(git, other, &mode, &oid)?;
        if peer
            .links
            .iter()
            .any(|edge| edge.id == id || edge.id == link.id && edge.rel == "resolves")
        {
            return Err(unsupported(
                "the goal has linked work or a requirement decision outside this closure scope",
            ));
        }
    }
    if blocking_current_events(git, tip, &link.id, false)?.is_some() {
        return Err(unsupported(
            "the requirement has additional activity outside this closure scope",
        ));
    }
    check::recompute_goal_volume(git, tip, id, &link.id)
}

#[derive(Debug, PartialEq, Eq)]
struct TaskRef {
    reference: String,
    item: String,
    tip: String,
    symbolic: bool,
}

fn task_refs(git: &Git) -> Result<Vec<TaskRef>, GitError> {
    let refs = git.output(&[
        "for-each-ref",
        "--sort=refname",
        "--format=%(refname) %(objectname) %(symref)",
        "refs/heads/task",
        "refs/remotes",
    ])?;
    if !refs.status.success() || !refs.stderr.is_empty() {
        return Err(invalid("could not inspect all local and fetched Work Item refs"));
    }
    let refs = std::str::from_utf8(&refs.stdout).map_err(|_| invalid("invalid Work Item refs"))?;
    let mut tasks = Vec::new();
    for row in refs.lines() {
        let Some((reference, metadata)) = row.split_once(' ') else {
            return Err(invalid("invalid Work Item ref"));
        };
        let Some((_, item)) = task_ref_parts(reference) else {
            continue;
        };
        let (tip, symref) = metadata
            .split_once(' ')
            .ok_or_else(|| invalid("invalid Work Item ref metadata"))?;
        tasks.push(TaskRef {
            reference: reference.into(),
            item,
            tip: tip.into(),
            symbolic: !symref.is_empty(),
        });
    }
    Ok(tasks)
}

fn incoming_on_refs(git: &Git, view: &GoalReviewView, refs: &[TaskRef]) -> Result<Option<String>, CheckError> {
    let pinned = &view.check.as_ref().expect("measured goal").inputs.requirements[0];
    let requirement = &pinned.id;
    for TaskRef {
        item, tip, symbolic, ..
    } in refs
    {
        if *symbolic || format::safe_id(item).is_err() {
            return Ok(Some(
                "a symbolic or invalid Work Item ref prevents checking linked work".into(),
            ));
        }
        if item == &view.item {
            // Tracking refs behind the canonical goal are not extra work or inputs.
            // A competing tip, however, may contain unresolved obligations.
            let status = git.output(&["merge-base", "--is-ancestor", tip, &view.tip])?.status;
            if !status.success() {
                return Ok(Some("the goal has a competing local or fetched revision".into()));
            }
            continue;
        }
        if item == requirement {
            let matches = git
                .tree_entry(tip, &Item::path(requirement))?
                .is_some_and(|(mode, oid)| matches!(mode.as_str(), "100644" | "100755") && oid == pinned.blob);
            if !matches {
                return Ok(Some(
                    "the requirement has a different local or fetched definition; reconcile it before closing".into(),
                ));
            }
            if blocking_current_events(git, tip, requirement, false)?.is_some() {
                return Ok(Some("the local or fetched requirement has conflicting activity".into()));
            }
            continue;
        }
        let peer = definition(git, tip, item)?;
        if peer
            .links
            .iter()
            .any(|edge| edge.id == view.item || edge.id == *requirement && edge.rel == "resolves")
        {
            return Ok(Some(
                "another Work Item ref links work or a requirement decision to the goal".into(),
            ));
        }
    }
    Ok(None)
}

fn read_event(git: &Git, mode: &str, oid: &str) -> Result<Event, CheckError> {
    if mode != "100644" && mode != "100755" {
        return Err(CheckError::Format("the activity record is not a regular file".into()));
    }
    let event = format::parse_event(&git.history_blob(oid)?).map_err(|error| CheckError::Format(error.to_string()))?;
    if event.v != format::SCHEMA_VERSION {
        return Err(CheckError::Format(
            "the activity record uses an unsupported version".into(),
        ));
    }
    Ok(event)
}

fn blocking_current_events(git: &Git, tip: &str, id: &str, goal: bool) -> Result<Option<String>, CheckError> {
    for (path, mode, oid) in tree_files(git, tip, &Item::event_dir(id))? {
        if format::event_id(&path, id).is_none() {
            return Ok(Some("the item has unknown activity files".into()));
        }
        let event = read_event(git, &mode, &oid)?;
        if event.kind == CLOSURE && goal {
            return Ok(Some("the goal already has a closure claim; inspect its history".into()));
        }
        if !matches!(
            event.kind.as_str(),
            "comment" | "check" | "check_report" | MEASUREMENT | "delivery"
        ) {
            return Ok(Some("the item has activity outside this closure scope".into()));
        }
    }
    Ok(None)
}

fn history_commits(git: &Git, tip: &str, id: &str) -> Result<Vec<String>, GitError> {
    let dir = Item::event_dir(id);
    // Bound the unfiltered walk, not only commits that happen to contain activity.
    let count = git.text(&["rev-list", "--max-count=2049", "--count", tip])?;
    if count
        .parse::<usize>()
        .map_err(|_| invalid("could not count goal history"))?
        > 2048
    {
        return Err(GitError::ReadLimited);
    }
    let commits = git.text(&[
        "log",
        "--full-history",
        "--topo-order",
        "--reverse",
        "--format=%H",
        tip,
        "--",
        &dir,
    ])?;
    Ok(commits.lines().map(str::to_owned).collect())
}

// Cache decoding, not an apparent origin: a branch can contain a copied
// event before the genuine originating commit is visited on another branch.
fn closure_claims(
    git: &Git,
    tip: &str,
    id: &str,
    inbox: bool,
    mut visit: impl FnMut(&str, &str, Event) -> Result<bool, CheckError>,
) -> Result<(), CheckError> {
    let mut decoded = BTreeMap::new();
    for commit in history_commits(git, tip, id)? {
        for (path, mode, oid) in tree_files(git, &commit, &Item::event_dir(id))? {
            if format::event_id(&path, id).is_none() {
                continue;
            }
            if mode != "100644" {
                if inbox {
                    return Err(CheckError::Format("the goal activity is not a supported regular file".into()));
                }
                continue;
            }
            let entry = match decoded.entry(oid) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    let event = match read_event(git, &mode, entry.key()) {
                        Ok(event) if event.kind == CLOSURE || (inbox && is_review_return(&event)) => Some(event),
                        Ok(_) => None,
                        Err(CheckError::Format(_)) if !inbox => None,
                        Err(error) => return Err(error),
                    };
                    entry.insert(event)
                }
            };
            if let Some(event) = entry
                && visit(&commit, &path, event.clone())?
            {
                return Ok(());
            }
        }
    }
    Ok(())
}

fn blocking_activity(git: &Git, tip: &str, id: &str) -> Result<Option<String>, CheckError> {
    if let Some(reason) = blocking_current_events(git, tip, id, true)? {
        return Ok(Some(reason));
    }
    let mut prior = false;
    closure_claims(git, tip, id, false, |_, _, _| {
        prior = true;
        Ok(true)
    })?;
    Ok(prior.then(|| "the goal has a prior closure claim; inspect its history".into()))
}

pub(super) fn refused(reason: super::RefusalReason, error: impl Into<String>) -> GoalPublication {
    GoalPublication::Refused { error: super::PageError::refused(reason, error), identity: false }
}

fn refused_error(error: &CheckError, identity: bool) -> GoalPublication {
    GoalPublication::Refused { error: super::PageError::of_check(error), identity }
}

fn refused_git(error: &GitError, identity: bool) -> GoalPublication {
    GoalPublication::Refused { error: super::PageError::of_git(error), identity }
}

#[allow(clippy::result_large_err)]
fn prepare(git: &Git, review: Review, admit: impl FnOnce() -> Result<(), action::ActionError>) -> Result<PreparedClosure, GoalPublication> {
    prepare_inner(git, review, admit)
        .map_err(|error| refused_error(&error, error.is_identity()))?
        .ok_or(GoalPublication::Stale)
}

fn unchanged(git: &Git, checkout: &Checkout, reference: &str, tip: &str) -> Result<bool, GitError> {
    Ok(exact_ref(git, reference, tip)? && Checkout::read(git)? == *checkout)
}

fn prepare_inner(git: &Git, review: Review, admit: impl FnOnce() -> Result<(), action::ActionError>) -> Result<Option<PreparedClosure>, CheckError> {
    let git = git.clone().exact_local_objects();
    let read = git.bounded_history(false);
    let Review { view, trailers, .. } = review;
    let reference = &view.reference;
    let tip = &view.tip;
    if !unchanged(&read, &review.checkout, reference, tip)? {
        return Ok(None);
    }
    #[cfg(feature = "test-support")]
    super::panel::park_before_change_lock(&git, false);
    let _lock = Lock::acquire(&git).map_err(|error| invalid(error.to_string()))?;
    if !unchanged(&read, &review.checkout, reference, tip)? {
        return Ok(None);
    }
    complete_local(&read)?;
    write_admission(&read, reference)?;
    let refs = task_refs(&read)?;
    let (fresh, limit) = measure(&read, tip, &view.item)?;
    if fresh.result != CheckResult::Pass
        || !fresh.uncovered.is_empty()
        || view.check.as_ref() != Some(&fresh)
        || view.max_mm3 != Some(limit)
        || git.commit_tree(tip)? != view.tree
    {
        return Ok(None);
    }
    if let Some(reason) = incoming_on_refs(&read, &view, &refs)?.or(blocking_activity(&read, tip, &view.item)?) {
        return Err(invalid(reason).into());
    }
    if !unchanged(&read, &review.checkout, reference, tip)? || task_refs(&read)? != refs {
        return Ok(None);
    }
    git.require_identity()?;
    let check_id = format::new_id();
    let check_path = Item::event_path(&view.item, &check_id);
    let closure_path = Item::event_path(&view.item, &format::new_id());
    if check_path == closure_path
        || git.tree_entry(tip, &check_path)?.is_some()
        || git.tree_entry(tip, &closure_path)?.is_some()
    {
        return Err(invalid("a goal evidence path already exists").into());
    }
    let mut measurement = Event::new(MEASUREMENT, "intcad.engine".into(), None);
    measurement.extra.insert("candidate".into(), json!(tip));
    measurement.extra.insert("max_mm3".into(), json!(limit));
    measurement.extra.insert("check".into(), json!(fresh));
    let mut decision = Event::new(CLOSURE, view.actor.clone(), None);
    decision.extra.insert("actor_provenance".into(), json!(UNVERIFIED));
    decision.extra.insert("goal_ref".into(), json!(reference));
    decision.extra.insert("candidate".into(), json!(tip));
    decision.extra.insert("candidate_tree".into(), json!(view.tree));
    decision.extra.insert(
        "review".into(),
        json!(check::Review {
            check: check_id,
            decision: "closed".into(),
            inputs: json!(fresh.inputs),
        }),
    );
    let bytes = |event| format::event_bytes(event).map_err(|error| invalid(error.to_string()));
    let (check_bytes, closure_bytes) = (bytes(&measurement)?, bytes(&decision)?);
    admit()?;
    let tree = git.record_tree(tip, &[(&check_path, &check_bytes), (&closure_path, &closure_bytes)])?;
    let commit = git.definition_commit(
        &tree,
        tip,
        &format!("Work Items: record human goal closure\n\n{trailers}"),
    )?;
    if !exact_additions(&git, tip, &commit, [&check_path, &closure_path])?
        || !exact_file(&git, &commit, &check_path, &check_bytes)?
        || !exact_file(&git, &commit, &closure_path, &closure_bytes)?
    {
        return Err(invalid("the prepared goal closure did not contain exactly the reviewed records").into());
    }
    let receipt = GoalReceipt {
        commit,
        reference: reference.clone(),
        check_path,
        closure_path,
    };
    Ok(Some(PreparedClosure {
        receipt,
        checkout: review.checkout,
        tip: view.tip,
        task_refs: refs,
    }))
}

pub(super) fn publish(git: &Git, prepared: PreparedClosure) -> GoalPublication {
    publish_checked(git, prepared, || Ok(()))
}

fn publish_checked(git: &Git, prepared: PreparedClosure, admit: impl FnOnce() -> Result<(), action::ActionError>) -> GoalPublication {
    let result = publish_inner(git, prepared, |ack| ack, admit).unwrap_or_else(|error| refused_git(&error, error.is_identity()));
    #[cfg(any(test, feature = "test-support"))]
    let forced = {
        let mut slots = TEST_FORCE_UNCERTAIN.lock().expect("test force-uncertain roots");
        slots.remove(git.root())
    };
    #[cfg(any(test, feature = "test-support"))]
    if forced
        && let GoalPublication::Recorded { receipt } = &result
    {
        return GoalPublication::Uncertain {
            receipt: receipt.clone(),
            error: super::PageError::interrupted("the goal publication result could not be verified"),
        };
    }
    result
}

/// Host tests: the next real publication for this checkout records its commit but reports an
/// unverifiable result, so the owner must keep the propose-and-recover hold.
#[cfg(any(test, feature = "test-support"))]
static TEST_FORCE_UNCERTAIN: std::sync::Mutex<std::collections::BTreeSet<PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

#[cfg(any(test, feature = "test-support"))]
pub(super) fn test_force_next_uncertain(root: &Path) {
    TEST_FORCE_UNCERTAIN.lock().expect("test force-uncertain roots").insert(root.to_owned());
}

// This boundary also permits testing a lost acknowledgement after real Git has committed.
#[cfg(test)]
pub(super) fn publish_with_ack(
    git: &Git,
    prepared: PreparedClosure,
    receive: impl FnOnce(Result<(), DefinitionRefError>) -> Result<(), DefinitionRefError>,
) -> GoalPublication {
    publish_inner(git, prepared, receive, || Ok(())).unwrap_or_else(|error| refused_git(&error, error.is_identity()))
}

fn publish_inner(
    git: &Git,
    prepared: PreparedClosure,
    receive: impl FnOnce(Result<(), DefinitionRefError>) -> Result<(), DefinitionRefError>,
    admit: impl FnOnce() -> Result<(), action::ActionError>,
) -> Result<GoalPublication, GitError> {
    let PreparedClosure {
        receipt,
        checkout,
        tip,
        task_refs: inspected_refs,
    } = prepared;
    let reference = &receipt.reference;
    let until = Instant::now() + Duration::from_secs(60);
    let read = git.bounded_reads(until, 2048);
    let stale = || -> Result<bool, GitError> {
        Ok(!read.live_location_matches()?
            || !unchanged(&read, &checkout, reference, &tip)?
            || task_refs(&read)? != inspected_refs)
    };
    if stale()? {
        return Ok(GoalPublication::Stale);
    }
    #[cfg(feature = "test-support")]
    super::panel::park_before_change_lock(&read, true);
    let _lock = Lock::acquire(&read).map_err(|error| invalid(error.to_string()))?;
    complete_local(&read)?;
    // Check the Git transaction floor and hook configuration before prepare;
    // the full workspace check runs once, while the relevant refs are locked. An outside
    // merge/rebase is retyped here only when that check refuses, so a clean publication keeps
    // its Git spawn budget.
    if let Err(error) = panel_definition::available(&read) {
        if action::checkout_operation_active(&read).map_err(|error| GitError::CheckoutRead(error.to_string()))? {
            let dirty = read.blocking_status().map_err(|error| GitError::CheckoutRead(error.to_string()))?;
            return Err(GitError::UnfinishedChanges(format!(
                "the project folder is in an unfinished merge, rebase or conflict state ({}); finish or undo it outside IntCAD",
                action::status_list(&dirty)
            )));
        }
        return Err(invalid(error.to_string()));
    }
    let update = RefUpdate {
        name: reference.clone(),
        new: receipt.commit.clone(),
        old: tip.clone(),
    };
    if let Err(error) = admit() {
        return Ok(GoalPublication::Refused { error: super::PageError::of_action(&error), identity: false });
    }
    // Requires exclusive editing access, as definition publication does.
    // With HEAD and the goal ref locked, recheck ownership, workspace and the
    // compact ref inventory. Immutable Git objects need no second scan here.
    let outcome = receive(read.publish_definition_ref_bounded(&update, &checkout.head, until, || {
        write_admission(&read, reference)?;
        if stale()? {
            return Err(invalid(
                "the goal, checkout or inspected Work Item refs changed before publication",
            ));
        }
        Ok(())
    }));
    Ok(match outcome {
        Err(DefinitionRefError::BeforeCommit(_)) if stale().unwrap_or(false) => GoalPublication::Stale,
        Err(DefinitionRefError::BeforeCommit(error)) => GoalPublication::Refused {
            error: super::PageError::of_git(&error),
            identity: error.is_identity(),
        },
        // Commit may have landed even if Git could not acknowledge it. As with other ref-only
        // publications, read back the exact candidate on a fresh budget in both cases.
        Ok(()) | Err(DefinitionRefError::PossiblyCommitted(_))
            if git.ref_published(reference, &receipt.commit).unwrap_or(false) =>
        {
            GoalPublication::Recorded { receipt }
        }
        Err(DefinitionRefError::PossiblyCommitted(error)) => GoalPublication::Uncertain {
            receipt,
            error: super::PageError::interrupted(error.to_string()),
        },
        Ok(()) => GoalPublication::Uncertain {
            receipt,
            error: super::PageError::interrupted(
                "Git acknowledged publication but its exact goal ref could not be verified",
            ),
        },
    })
}

fn write_admission(git: &Git, reference: &str) -> Result<(), GitError> {
    // Classify the checkout before the other admission reads. A conflict is already visible in
    // the status entries, and this keeps the clean path's Git spawn count unchanged.
    let dirty = git.blocking_status().map_err(|error| GitError::CheckoutRead(error.to_string()))?;
    if !dirty.is_empty() {
        let details = format!(
            "save or recover checkout changes before confirming goal closure ({})",
            action::status_list(&dirty)
        );
        return Err(match action::classify_dirty(git, &dirty)? {
            action::DirtyKind::Recordable => GitError::UnrecordedChanges(details),
            action::DirtyKind::Other => GitError::OtherChanges(details),
            action::DirtyKind::Unfinished => GitError::UnfinishedChanges(details),
            action::DirtyKind::Interrupted => GitError::InterruptedAction(details),
        });
    }
    if let Err(error) = panel_definition::available(git) {
        if action::checkout_operation_active(git).map_err(|error| GitError::CheckoutRead(error.to_string()))? {
            return Err(GitError::UnfinishedChanges(
                "the project folder is in an unfinished state from outside IntCAD".into(),
            ));
        }
        return Err(invalid(error.to_string()));
    }
    action::require_no_unfinished_action(git).map_err(|error| match error {
        action::ActionError::Git(error) => error,
        other => GitError::CheckoutRead(other.to_string()),
    })?;
    require_unchecked(git, reference)?;
    Ok(())
}

fn exact_file(git: &Git, commit: &str, path: &str, bytes: &[u8]) -> Result<bool, GitError> {
    Ok(git.tree_entry(commit, path)?.is_some_and(|(mode, _)| mode == "100644")
        && git.blob(commit, path)?.as_deref() == Some(bytes))
}

fn exact_additions(git: &Git, parent: &str, commit: &str, mut paths: [&str; 2]) -> Result<bool, CheckError> {
    if check::raw_commit_parents(git, commit)? != [parent] {
        return Ok(false);
    }
    let diff = git.output(&[
        "diff-tree",
        "--no-commit-id",
        "-r",
        "-z",
        "--no-renames",
        "--name-status",
        parent,
        commit,
    ])?;
    if !diff.status.success() {
        return Err(invalid("could not read the exact goal closure tree delta").into());
    }
    paths.sort_unstable();
    Ok(diff.stdout == format!("A\0{}\0A\0{}\0", paths[0], paths[1]).as_bytes())
}

fn work_item_refused(message: impl Into<String>) -> WorkItemsError {
    WorkItemsError::Store(StoreError::Refused(message.into()))
}

fn work_item_check_error(error: CheckError) -> WorkItemsError {
    match error {
        CheckError::Git(error) => WorkItemsError::Git(error),
        CheckError::Action(error) => WorkItemsError::Action(error),
        CheckError::Format(message) | CheckError::Missing(message) => work_item_refused(message),
    }
}

fn work_item_delivery_error(error: super::deliver::DeliveryError) -> WorkItemsError {
    use super::deliver::DeliveryError;
    match error {
        DeliveryError::Git(error) => WorkItemsError::Git(error),
        DeliveryError::Lock(error) => WorkItemsError::Lock(error),
        other => work_item_refused(other.to_string()),
    }
}

/// One `goal_closure` event's gate: the string verdict for each requirement and, when waived,
/// the exact decision that waived it.
pub(super) fn gate_event(report: &GateReport) -> Value {
    let requirements: Vec<Value> = report
        .requirements
        .iter()
        .map(|(id, verdict, _)| {
            let (name, decision) = match verdict {
                RequirementVerdict::Pass => ("pass", None),
                RequirementVerdict::Waived { decision } => ("waived", Some(decision.clone())),
                RequirementVerdict::Miss => ("miss", None),
                RequirementVerdict::Uncovered(_) => ("uncovered", None),
                RequirementVerdict::Pending => ("pending", None),
                RequirementVerdict::NotInCandidate => ("not_in_candidate", None),
                RequirementVerdict::MissingTaskBranch => ("missing_task_branch", None),
                RequirementVerdict::Malformed(_) => ("malformed", None),
                RequirementVerdict::NeedsCarry => ("not_checked", None),
            };
            let mut object = json!({"id": id, "verdict": name});
            if let Some(decision) = decision {
                object["decision"] = json!(decision);
            }
            object
        })
        .collect();
    json!({
        "satisfied": report.satisfied,
        "current": report.current,
        "requirements": requirements,
        "blockers": report.blocking_reasons(),
        "notes": report.notes(),
        "reasons": report.blocking_reasons(),
        "unintegrated_tickets": &report.unintegrated_tickets,
        "open_decisions": &report.open_decisions,
        "unreadable_items": &report.unreadable_items,
    })
}

/// Whether the goal's event tree at `tip` holds a closure for this exact candidate tree.
pub(super) fn has_goal_closure(
    git: &Git,
    item: &str,
    tip: &str,
    candidate_tree: &str,
) -> Result<bool, CheckError> {
    let git = git.evidence_reads();
    let dir = Item::event_dir(item);
    let paths = git.text(&["ls-tree", "-r", "-z", "--name-only", tip, "--", &dir])?;
    let specs = paths.split_terminator('\0')
        .filter(|path| format::event_id(path, item).is_some())
        .map(|path| format!("{tip}:{path}")).collect::<Vec<_>>();
    for bytes in git.batch_blobs(&specs)?.into_iter().flatten() {
        let Ok(event) = format::parse_event(&bytes) else {
            continue;
        };
        if event.kind == CLOSURE
            && event.extra.get("candidate_tree").and_then(Value::as_str) == Some(candidate_tree)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether `tip` is exactly one event-only closure commit on top of `source` for this candidate.
///
/// A goal closure necessarily advances the goal branch after its review froze, so delivery may
/// accept that one commit as the source tip. Any other advance (a comment, an edit, another
/// candidate's closure) is a moved goal and invalidates the review.
pub(super) fn closure_advance(
    git: &Git,
    item: &str,
    source: &str,
    tip: &str,
    candidate_tree: &str,
) -> Result<bool, CheckError> {
    if tip == source {
        return Ok(false);
    }
    let parents = check::raw_commit_parents(git, tip)?;
    if parents.len() != 1 || parents[0] != source {
        return Ok(false);
    }
    let output = git.output(&[
        "diff-tree",
        "--no-commit-id",
        "-r",
        "-z",
        "--no-renames",
        "--name-status",
        source,
        tip,
    ])?;
    if !output.status.success() {
        return Ok(false);
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut fields = text.split_terminator('\0');
    let mut additions = 0usize;
    while let Some(status) = fields.next() {
        let Some(path) = fields.next() else {
            return Ok(false);
        };
        if status != "A" || format::event_id(path, item).is_none() {
            return Ok(false);
        }
        additions += 1;
    }
    if additions == 0 {
        return Ok(false);
    }
    has_goal_closure(git, item, tip, candidate_tree)
}

/// Close one goal on the evidence of its frozen delivery review.
///
/// The candidate is the review's merged tree; the gate is evaluated under the writer lock and
/// the closure records one `check_measurement` event per measured requirement plus one
/// `goal_closure` event naming the actor, the candidate, the review and every gate verdict.
/// A person may close an unsatisfied goal (today's explicit authority); an agent may only close
/// what the gate reports satisfied with at least one confirmed requirement.
pub fn close_goal(
    root: &Path,
    actor: &Actor,
    goal: &str,
    review: &str,
) -> Result<GoalClosed, WorkItemsError> {
    close_goal_checked(root, actor, goal, review, || true)
}

pub fn close_goal_checked(
    root: &Path, actor: &Actor, goal: &str, review: &str, authorized: impl Fn() -> bool,
) -> Result<GoalClosed, WorkItemsError> {
    close_goal_locked(root, actor, goal, review, authorized, None, |_| {})
}

fn close_goal_locked(
    root: &Path, actor: &Actor, goal: &str, review: &str, authorized: impl Fn() -> bool,
    acceptance: Option<(&[String], &super::integrate::FrozenReview)>,
    began: impl FnOnce(&str),
) -> Result<GoalClosed, WorkItemsError> {
    format::safe_id(goal)?;
    let git = Git::open(root)?.exact_local_objects().with_strict_refs();
    let reference = WorkItems::task_ref_for(goal);
    let lock = Lock::acquire(&git)?;
    let reads = git.bounded_history(false);
    complete_local(&reads)?;
    let task_refs_before = reads.refs(&["refs/heads/task"])?;
    let frozen = super::deliver::read_frozen_review(&reads, goal, review)
        .map_err(work_item_delivery_error)?;
    if frozen.source_ref != reference || acceptance.is_some_and(|(_, shown)| *shown != frozen) {
        return Err(work_item_refused("the review is not for this goal"));
    }
    let Some(goal_tip) = reads.ref_target(&reference)? else {
        return Err(work_item_refused("the goal has no task branch"));
    };
    // A second closure is refused before the source advance is called a moved goal.
    if has_goal_closure(&reads, goal, &goal_tip, &frozen.tree).map_err(work_item_check_error)? {
        return Err(work_item_refused(
            "this goal is already closed for this candidate",
        ));
    }
    let (item, bytes) = check::read_definition_at(&reads, &goal_tip, goal)
        .map_err(work_item_check_error)?;
    if item.kind != "goal" {
        return Err(work_item_refused("this Work Item is not a goal"));
    }
    let target = kinds::goal(&bytes)
        .map_err(|error| work_item_refused(error.to_string()))?
        .delivery_target
        .ok_or_else(|| work_item_refused("this goal has no delivery target; a person sets it"))?;
    if frozen.target_ref != target {
        return Err(work_item_refused("this review is for another target"));
    }
    if goal_tip != frozen.source {
        return Err(work_item_refused(
            "the goal or its target changed; review it again",
        ));
    }
    let Some(target_tip) = reads.ref_target(&frozen.target_ref)? else {
        return Err(work_item_refused(
            "the goal or its target changed; review it again",
        ));
    };
    if target_tip != frozen.target {
        return Err(work_item_refused(
            "the goal or its target changed; review it again",
        ));
    }
    if acceptance.is_some() {
        write_admission(&reads, &reference)?;
    }
    let report = gate::evaluate_at(&reads, goal, &frozen.commit, Some(&frozen.source))
        .map_err(work_item_check_error)?;
    let recorded_acceptance = acceptance.map(|(checked, _)| {
        super::deliver::acceptance_evidence(actor, review, checked, &report).map_err(work_item_delivery_error)
    }).transpose()?;
    if recorded_acceptance.is_none()
        && let Err(refusal) = policy::authorize(actor, &Change::CloseGoal { gate: &report.summary() })
    {
        return Err(WorkItemsError::GateBlocked(Box::new(report), refusal));
    }

    let mut changes = Vec::with_capacity(report.requirements.len() + 1);
    for (_, _, check) in &report.requirements {
        let Some(check) = check else {
            continue;
        };
        let mut event = Event::new(MEASUREMENT, "intcad.engine".into(), None);
        event.extra.insert("candidate".into(), json!(report.candidate));
        event.extra.insert("candidate_tree".into(), json!(report.candidate_tree));
        event
            .extra
            .insert("check".into(), serde_json::to_value(check).map_err(|error| {
                work_item_refused(error.to_string())
            })?);
        let path = Item::event_path(goal, &format::new_id());
        changes.push((
            path,
            Some(format::event_bytes(&event).map_err(WorkItemsError::Format)?),
        ));
    }
    let mut closure = Event::new(CLOSURE, actor.label(), None);
    closure
        .extra
        .insert("actor_provenance".into(), json!(actor.provenance()));
    closure.extra.insert("goal_ref".into(), json!(reference));
    closure.extra.insert("candidate".into(), json!(report.candidate));
    closure
        .extra
        .insert("candidate_tree".into(), json!(report.candidate_tree));
    closure.extra.insert("review".into(), json!(review));
    let mut gate = gate_event(&report);
    if let Some(acceptance) = recorded_acceptance {
        gate["satisfied"] = json!(true);
        gate["requirements"] = acceptance["verdicts"].clone();
        gate["blockers"] = json!([]);
        gate["reasons"] = json!([]);
        closure.extra.insert("acceptance".into(), acceptance);
    }
    closure.extra.insert("gate".into(), gate);
    changes.push((
        Item::event_path(goal, &format::new_id()),
        Some(format::event_bytes(&closure).map_err(WorkItemsError::Format)?),
    ));
    let message = format!("Work Items: close goal\n\n{}", actor.trailers());
    #[cfg(any(test, feature = "test-support"))]
    store::test_hooks::before_closure_commit();
    // The exact review, goal, target and local task refs that produced the report must still
    // hold under this same writer lock. A change after the gate ran would invalidate it, so
    // nothing is recorded and the caller reviews again.
    let frozen_now = super::deliver::read_frozen_review(&git, goal, review)
        .map_err(work_item_delivery_error)?;
    if frozen_now != frozen
        || git.ref_target(&reference)?.as_deref() != Some(goal_tip.as_str())
        || git.ref_target(&frozen.target_ref)?.as_deref() != Some(frozen.target.as_str())
        || git.refs(&["refs/heads/task"])? != task_refs_before
    {
        return Err(work_item_refused(
            "the Work Items evidence changed during closure; try again",
        ));
    }
    if !authorized() {
        return Err(WorkItemsError::WriterRevoked);
    }
    let candidate = format!("refs/intcad/candidates/{review}");
    // The destination and the exact evidence the precheck read stay pinned in the transaction.
    let mut pins: Vec<_> = task_refs_before.iter().filter(|(name, _)| name != &reference)
        .map(|(name, tip)| (name.as_str(), tip.as_str())).collect();
    pins.extend([(candidate.as_str(), frozen.commit.as_str()), (&frozen.target_ref, &frozen.target)]);
    let commit = match store::commit_reviewed_with_lock(&git, &lock, &reference, &goal_tip, &changes, &message, &pins, began) {
        Ok(commit) => commit,
        // The transaction pins refused: a checked ref moved after the precheck. Nothing landed.
        Err(store::StoreError::Conflict { .. }) => {
            return Err(work_item_refused("the Work Items evidence changed during closure; try again"));
        }
        Err(store::StoreError::Action(super::ActionError::Git(
            super::GitError::Failed { command, .. } | super::GitError::Busy { command, .. },
        ))) if command.contains("update-ref") => {
            return Err(work_item_refused("the Work Items evidence changed during closure; try again"));
        }
        Err(error) => return Err(error.into()),
    };
    Ok(GoalClosed {
        commit: commit.commit,
        report,
    })
}

/// Read goal history from an exact local commit, without changing anything.
/// Use off the render thread and correlate the result with the requested tip.
pub fn read_goal_history(root: &Path, item: &str, tip: &str) -> Result<Vec<GoalClosure>, super::PageError> {
    let git = Git::open(root).map_err(|error| super::PageError::of_check_read(&error.into()))?;
    read_goal_history_for_tip(&git, item, tip)
}

/// Read verified closure records within the caller's existing evidence budget.
pub fn read_goal_history_for_tip(git: &Git, item: &str, tip: &str) -> Result<Vec<GoalClosure>, super::PageError> {
    let read = || -> Result<Vec<GoalClosure>, CheckError> {
        format::safe_id(item).map_err(|error| invalid(error.to_string()))?;
        let git = git.evidence_reads();
        complete_local(&git)?;
        let tip = check::exact_commit(&git, tip)?;
        let mut receipts = Vec::new();
        closure_claims(&git, &tip, item, false, |commit, path, event| {
            if let Some(receipt) = read_closure(&git, &tip, item, commit, path, event, false)? {
                receipts.push(receipt);
            }
            Ok(false)
        })?;
        if !receipts.is_empty() {
            let current = match measure(&git, &tip, item) {
                Ok((check, _)) => Some(check),
                Err(CheckError::Format(_) | CheckError::Missing(_)) => None,
                Err(error) => return Err(error),
            };
            for receipt in &mut receipts {
                receipt.applicable = current
                    .as_ref()
                    .is_some_and(|current| check::applies(&receipt.check.inputs, &current.inputs));
            }
        }
        Ok(receipts)
    };
    read().map_err(|error| super::PageError::of_check_read(&error))
}

/// One requirement verdict in a gated closure record.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosureVerdict {
    pub requirement: String,
    pub verdict: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
}

/// Whether a gated closure record proved itself, went stale, or cannot be interpreted.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClosureEvidenceStatus {
    /// Every exact pin, the review, the gate and the measurements agree.
    Verified,
    /// The frozen review or candidate no longer matches its pins.
    Stale(String),
    /// The record itself is unreadable or has the wrong shape.
    Malformed(String),
}

/// The typed evidence a gated `goal_closure` event recorded.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosureEvidence {
    pub commit: String,
    pub closure_path: String,
    pub candidate: String,
    pub candidate_tree: String,
    pub review: String,
    pub actor: String,
    pub actor_provenance: String,
    pub verdicts: Vec<ClosureVerdict>,
    pub blockers: Vec<String>,
    /// Informational facts, such as a goal without a confirmed requirement.
    pub notes: Vec<String>,
    pub measurements: Vec<Check>,
    pub status: ClosureEvidenceStatus,
}

/// Read the gated closure records in an exact local goal history.
///
/// This reader preserves the legacy [`read_goal_history`] surface: events written by the old
/// panel closure (an object `review`) are skipped here. New records are verified against their
/// exact candidate commit and tree, the app-issued frozen review, the recorded gate verdicts and
/// the measurement events the same commit added. A stale review is reported as `Stale`; a record
/// with a missing or malformed field is `Malformed`; only a fully matching record is `Verified`.
pub fn read_closure_evidence(
    root: &Path,
    item: &str,
    tip: &str,
) -> Result<Vec<ClosureEvidence>, String> {
    let read = || -> Result<Vec<ClosureEvidence>, CheckError> {
        format::safe_id(item).map_err(|error| invalid(error.to_string()))?;
        let git = Git::open(root)?.bounded_history(false);
        complete_local(&git)?;
        let tip = check::exact_commit(&git, tip)?;
        read_closure_evidence_at(&git, item, &tip)
    };
    read().map_err(|error| error.to_string())
}

fn read_closure_evidence_at(git: &Git, item: &str, tip: &str) -> Result<Vec<ClosureEvidence>, CheckError> {
    let mut records = Vec::new();
    closure_claims(git, tip, item, false, |commit, path, event| {
        if let Some(record) = read_gated_closure(git, item, commit, path, event)? {
            records.push(record);
        }
        Ok(false)
    })?;
    Ok(records)
}

/// Recorded closures in the captured goal tip's history, in history order. Unlike the
/// applicability view, this also reports valid historical closures after a redirect.
pub fn inbox_goal_outcomes(git: &Git, item: &str, tip: &str) -> Result<Vec<(String, String, bool)>, CheckError> {
    let mut records = Vec::new();
    closure_claims(git, tip, item, true, |commit, path, event| {
        if is_review_return(&event) {
            // A new design revision supersedes the returned review. A merge that
            // only carried the comment did not make a new return.
            if let [parent] = check::raw_commit_parents(git, commit)?.as_slice()
                && git.tree_entry(parent, path)?.is_none()
            {
                let activity = format!("{}/", Item::event_dir(item));
                let changed = git.output(&["diff-tree", "-r", "-z", "--no-commit-id", "--name-only", commit, tip, "--"])?;
                if !changed.status.success() || !changed.stderr.is_empty() {
                    return Err(invalid("could not verify the returned version").into());
                }
                if changed.stdout.split(|byte| *byte == 0).all(|path| path.is_empty() || path.starts_with(activity.as_bytes())) {
                    records.push((commit.into(), event.actor, true));
                }
            }
        } else if event.extra.get("review").is_some_and(Value::is_object) {
            if let Some(closure) = read_closure(git, tip, item, commit, path, event, true)? {
                records.push((closure.commit, closure.actor, false));
            }
        } else if let Some(closure) = read_gated_closure(git, item, commit, path, event)? {
            match closure.status {
                ClosureEvidenceStatus::Verified => records.push((closure.commit, closure.actor, false)),
                ClosureEvidenceStatus::Malformed(reason) => return Err(CheckError::Format(reason)),
                ClosureEvidenceStatus::Stale(_) => {}
            }
        }
        Ok(false)
    })?;
    Ok(records)
}

fn is_review_return(event: &Event) -> bool {
    event.kind == "comment" && event.text.as_deref().is_some_and(|text| !text.trim().is_empty())
        && event.extra.get("acceptance_review").and_then(Value::as_str).is_some_and(|review| format::safe_id(review).is_ok())
}

fn read_gated_closure(
    git: &Git,
    item: &str,
    commit: &str,
    path: &str,
    event: Event,
) -> Result<Option<ClosureEvidence>, CheckError> {
    // Legacy panel closures carry an object `review`. They stay on the legacy reader.
    if matches!(event.extra.get("review"), Some(Value::Object(_))) {
        return Ok(None);
    }
    let field = |name: &str| event.extra.get(name).and_then(Value::as_str);
    let mut record = ClosureEvidence {
        commit: commit.into(),
        closure_path: path.into(),
        candidate: field("candidate").unwrap_or_default().into(),
        candidate_tree: field("candidate_tree").unwrap_or_default().into(),
        review: field("review").unwrap_or_default().into(),
        actor: event.actor.clone(),
        actor_provenance: field("actor_provenance").unwrap_or_default().into(),
        verdicts: Vec::new(),
        blockers: Vec::new(),
        notes: Vec::new(),
        measurements: Vec::new(),
        status: ClosureEvidenceStatus::Verified,
    };
    macro_rules! malformed {
        ($reason:expr) => {{
            record.status = ClosureEvidenceStatus::Malformed($reason.into());
            return Ok(Some(record));
        }};
    }
    macro_rules! stale {
        ($reason:expr) => {{
            record.status = ClosureEvidenceStatus::Stale($reason.into());
            return Ok(Some(record));
        }};
    }
    if record.actor.trim().is_empty() {
        malformed!("the closure names no actor");
    }
    if !matches!(
        record.actor_provenance.as_str(),
        "human_reported_unverified" | "agent_reported_unverified"
    ) {
        malformed!("the closure names no supported actor provenance");
    }
    if format::safe_id(&record.review).is_err() {
        malformed!("the closure names no safe frozen review");
    }
    if field("goal_ref") != Some(WorkItems::task_ref_for(item).as_str()) {
        malformed!("the closure is not for this goal branch");
    }
    let inbox = git.is_inbox_read();
    let parents = if inbox {
        let parents = check::raw_commit_parents(git, commit)?;
        // A merge that only carries an event adds no outcome to the inbox.
        for parent in &parents {
            if git.tree_entry(parent, path)?.is_some() {
                return Ok(None);
            }
        }
        Some(parents)
    } else {
        None
    };
    let candidate = match check::exact_commit_at(git, &record.candidate, inbox) {
        Ok(candidate) => candidate,
        Err(_) if !inbox => malformed!("the closure candidate is not an exact commit"),
        Err(CheckError::Format(reason)) => malformed!(reason),
        Err(error) => return Err(error),
    };
    record.candidate = candidate.clone();
    let parents = parents.map_or_else(|| check::raw_commit_parents(git, commit), Ok)?;
    let Some(parent) = parents.first() else {
        malformed!("the closure commit has no parent");
    };
    if parents.len() != 1 {
        malformed!("the closure commit is not a single-parent addition");
    }
    if !inbox && git.tree_entry(parent, path)?.is_some() {
        return Ok(None);
    }
    if git.commit_tree(&candidate)? != record.candidate_tree {
        malformed!("the closure candidate tree does not match");
    }
    let diff = git.output(&[
        "diff-tree",
        "--no-commit-id",
        "-r",
        "-z",
        "--no-renames",
        "--name-status",
        parent,
        commit,
    ])?;
    if !diff.status.success() {
        return Err(invalid("could not read the closure commit's exact additions").into());
    }
    let text = String::from_utf8_lossy(&diff.stdout);
    let mut fields = text.split_terminator('\0');
    let mut added = Vec::new();
    while let Some(status) = fields.next() {
        let Some(added_path) = fields.next() else {
            malformed!("the closure commit has an invalid tree delta");
        };
        if status != "A" {
            malformed!("the closure commit changes or deletes an existing path");
        }
        added.push(added_path.to_string());
    }
    if !added.iter().any(|added_path| added_path == path) {
        malformed!("the closure commit does not add its event");
    }
    let gate = match event.extra.get("gate").and_then(Value::as_object) {
        Some(gate) => gate,
        None => malformed!("the closure gate is missing"),
    };
    if gate.get("satisfied").and_then(Value::as_bool).is_none() {
        malformed!("the closure gate has no satisfied flag");
    }
    let Some(requirements) = gate.get("requirements").and_then(Value::as_array) else {
        malformed!("the closure gate has no requirement verdicts");
    };
    for requirement in requirements {
        let Some(requirement_id) = requirement.get("id").and_then(Value::as_str) else {
            malformed!("a gate verdict names no requirement");
        };
        let Some(verdict) = requirement.get("verdict").and_then(Value::as_str) else {
            malformed!("a gate verdict has no verdict");
        };
        let decision = requirement
            .get("decision")
            .and_then(Value::as_str)
            .map(str::to_string);
        record.verdicts.push(ClosureVerdict {
            requirement: requirement_id.into(),
            verdict: verdict.into(),
            decision,
        });
    }
    let blockers = gate
        .get("blockers")
        .or_else(|| gate.get("reasons"))
        .and_then(Value::as_array);
    let Some(blockers) = blockers else {
        malformed!("the closure gate has no blocker list");
    };
    for reason in blockers {
        let Some(reason) = reason.as_str() else {
            malformed!("a closure blocker is not text");
        };
        record.blockers.push(reason.into());
    }
    if let Some(notes) = gate.get("notes").and_then(Value::as_array) {
        for note in notes {
            let Some(note) = note.as_str() else {
                malformed!("a closure note is not text");
            };
            record.notes.push(note.into());
        }
    }
    for added_path in &added {
        if added_path == path {
            continue;
        }
        if format::event_id(added_path, item).is_none() {
            malformed!("the closure commit adds an unknown path");
        }
        let Some((mode, object)) = git.tree_entry(commit, added_path)? else {
            malformed!("the closure commit's added record is missing");
        };
        if !matches!(mode.as_str(), "100644" | "100755") {
            malformed!("the closure commit's added record is not a regular file");
        }
        let added_event = read_event(git, &mode, &object)?;
        if added_event.kind != MEASUREMENT
            || added_event.actor != "intcad.engine"
            || added_event.extra.get("candidate").and_then(Value::as_str) != Some(candidate.as_str())
        {
            malformed!("the closure commit adds a record that is not this candidate's measurement");
        }
        let Some(check) = added_event
            .extra
            .get("check")
            .cloned()
            .and_then(|value| serde_json::from_value::<Check>(value).ok())
        else {
            malformed!("the closure measurement has no readable check");
        };
        record.measurements.push(check);
    }
    match super::deliver::read_review_record(git, &record.review) {
        Ok(review) => {
            if review.commit != record.candidate
                || review.tree != record.candidate_tree
                || review.item.as_deref() != Some(item)
                || &review.source != parent
            {
                stale!("the frozen review no longer matches the closure candidate");
            }
        }
        Err(super::deliver::DeliveryError::Git(error)) => return Err(CheckError::Git(error)),
        Err(error) if !inbox => stale!(error.to_string()),
        Err(error @ (super::deliver::DeliveryError::Stale { .. } | super::deliver::DeliveryError::MissingCandidate(_))) => stale!(error.to_string()),
        Err(super::deliver::DeliveryError::Invalid(reason)) => malformed!(reason),
        Err(error) => return Err(CheckError::Format(error.to_string())),
    }
    Ok(Some(record))
}

fn read_closure(
    git: &Git,
    tip: &str,
    id: &str,
    commit: &str,
    path: &str,
    event: Event,
    inbox: bool,
) -> Result<Option<GoalClosure>, CheckError> {
    let Some(value) = event.extra.get("review").cloned() else { return Ok(None) };
    let review = match serde_json::from_value::<check::Review>(value) {
        Ok(review) => review,
        Err(error) if inbox => return Err(CheckError::Format(error.to_string())),
        Err(_) => return Ok(None),
    };
    if format::safe_id(&review.check).is_err()
        || review.decision != "closed"
        || event.actor.trim().is_empty()
        || event.extra.get("goal_ref").and_then(Value::as_str) != Some(WorkItems::task_ref_for(id).as_str())
    {
        return Ok(None);
    }
    let parents = check::raw_commit_parents(git, commit)?;
    let [parent] = parents.as_slice() else { return Ok(None) };
    if event.extra.get("candidate").and_then(Value::as_str) != Some(parent) {
        return Ok(None);
    }
    let tree = git.commit_tree(parent)?;
    let check_path = Item::event_path(id, &review.check);
    if event.extra.get("candidate_tree").and_then(Value::as_str) != Some(&tree)
        || path == check_path
        || !exact_additions(git, parent, commit, [path, &check_path])?
    {
        return Ok(None);
    }
    let Some((mode, object)) = git.tree_entry(commit, &check_path)? else {
        if inbox {
            return Err(CheckError::Missing("the recorded closure has no measurement file".into()));
        }
        return Ok(None);
    };
    if mode != "100644" {
        if inbox {
            return Err(CheckError::Format("the recorded closure measurement is not a supported regular file".into()));
        }
        return Ok(None);
    }
    let measurement = match read_event(git, &mode, &object) {
        Ok(event) if event.kind == MEASUREMENT && event.actor == "intcad.engine" => event,
        Ok(_) => return Ok(None),
        Err(CheckError::Format(_)) if !inbox => return Ok(None),
        Err(error) => return Err(error),
    };
    let (check, max_mm3) = match measure(git, parent, id) {
        Ok(measured) => measured,
        Err(CheckError::Format(_) | CheckError::Missing(_)) if !inbox => return Ok(None),
        Err(error) => return Err(error),
    };
    if inbox && check.result == CheckResult::NotChecked {
        return Err(CheckError::Format("the recorded closure measurement could not be reproduced".into()));
    }
    if check.result != CheckResult::Pass
        || measurement.extra.get("check") != Some(&json!(check))
        || review.inputs != json!(check.inputs)
        || measurement.extra.get("candidate").and_then(Value::as_str) != Some(parent)
        || measurement.extra.get("max_mm3").and_then(Value::as_f64) != Some(max_mm3)
    {
        return Ok(None);
    }
    let present = git.tree_entry(tip, &check_path)? == Some((mode, object))
        && git.tree_entry(tip, path)? == git.tree_entry(commit, path)?;
    Ok(Some(GoalClosure {
        commit: commit.into(),
        closure_path: path.into(),
        check_path,
        candidate: parent.clone(),
        tree,
        actor: event.actor,
        actor_provenance: UNVERIFIED,
        check,
        max_mm3,
        present,
        applicable: false,
    }))
}

/// Resolve the exact addition commit that proves a recorded goal closure and
/// whose bytes are still present at `result`. A closure can be deleted and
/// re-added by a revert of the undo, so inspect the bounded set of addition
/// commits newest first. Only a commit whose tree carries the result's exact
/// closure and check bytes and whose single parent lacks the closure path is
/// eligible; the closure must then verify at its recorded candidate.
pub(super) fn verified_closure_commit(
    git: &Git, result: &str, item: &str, path: &str, event: &Event,
) -> Result<Option<String>, CheckError> {
    let Some(result_entry) = git.tree_entry(result, path)? else { return Ok(None) };
    let output = git.output(&[
        "log", "--full-history", "--topo-order", "--diff-filter=A", "--max-count=8",
        "--format=%H", result, "--", path,
    ])?;
    if !output.status.success() || !output.stderr.is_empty() {
        return Err(invalid("could not read the exact goal closure history").into());
    }
    let text = std::str::from_utf8(&output.stdout)
        .map_err(|_| CheckError::Format("invalid goal closure history output".into()))?;
    let check_path = event.extra.get("review").cloned()
        .and_then(|value| serde_json::from_value::<check::Review>(value).ok())
        .filter(|review| format::safe_id(&review.check).is_ok())
        .map(|review| Item::event_path(item, &review.check));
    for commit in text.lines() {
        if commit.len() != result.len() || !commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            continue;
        }
        if git.tree_entry(commit, path)? != Some(result_entry.clone()) {
            continue;
        }
        let parents = git.parents(commit)?;
        let [parent] = parents.as_slice() else { continue };
        if git.tree_entry(parent, path)?.is_some() {
            continue;
        }
        if let Some(check_path) = &check_path
            && git.tree_entry(commit, check_path)? != git.tree_entry(result, check_path)?
        {
            continue;
        }
        match read_closure(git, result, item, commit, path, event.clone(), false) {
            Ok(Some(_)) => return Ok(Some(commit.to_owned())),
            Ok(None) => continue,
            Err(CheckError::Format(_) | CheckError::Missing(_)) => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}

/// Whether a recorded check's outcome is the same evidence as a fresh recomputation. Inputs are
/// compared separately by [`check::stale_reasons`]; the measured envelope is part of the result.
fn same_check(left: &Check, right: &Check) -> bool {
    left.result == right.result
        && left.measured == right.measured
        && left.extents_mm == right.extents_mm
        && left.uncovered == right.uncovered
}

/// Recompute a recorded goal closure against another exact local tree. The
/// bool says whether the closure proved itself at its recorded candidate; it is
/// true even when the result no longer satisfies the recorded inputs. Only a
/// verified closure may own its measurement event in the result evidence list.
pub(super) fn verify_closure_claim_at(
    git: &Git, current: &str, item: &str, commit: &str, path: &str, event: Event,
) -> Result<(bool, check::VolumeVerification), CheckError> {
    let Some(closure) = read_closure(git, current, item, commit, path, event, false)? else {
        return Ok((false, check::VolumeVerification::ReportedUnverified {
            reasons: vec!["the goal closure does not match its recorded candidate and measurement".into()],
        }));
    };
    let (fresh, _) = match measure(git, current, item) {
        Ok(fresh) => fresh,
        Err(CheckError::Format(reason) | CheckError::Missing(reason)) => {
            return Ok((true, check::VolumeVerification::Stale { reasons: vec![reason] }));
        }
        Err(error) => return Err(error),
    };
    let reasons = check::stale_reasons(&closure.check.inputs, &fresh.inputs);
    if !reasons.is_empty() {
        return Ok((true, check::VolumeVerification::Stale { reasons }));
    }
    if !same_check(&closure.check, &fresh) {
        return Ok((true, check::VolumeVerification::ReportedUnverified {
            reasons: vec!["the recorded closure result does not match the local Engine recomputation".into()],
        }));
    }
    Ok((true, check::VolumeVerification::LocallyRecomputed { check: fresh }))
}



#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A01's shape on disk: a confirmed volume and envelope requirement on their own branches,
    /// a goal that names its delivery destination, and a ticket whose copy resized the box to
    /// 20 × 30 × 33 mm, integrated into the goal by the Assistant.
    fn a01_integrated_goal() -> (super::super::test_support::Temp, PathBuf, Git, String) {
        let root = super::super::test_support::scratch_repo();
        let path = root.to_path_buf();
        let git = Git::open(&path).unwrap();
        let mut engine = solidcraft_engine::Session::default();
        engine.execute("solid.box", &json!({"length":40,"width":40,"height":40})).unwrap();
        std::fs::write(path.join("Box.sc"), solidcraft_io::write_design(&engine.doc)).unwrap();
        git.text(&["add", "-A"]).unwrap();
        git.text(&["commit", "-qm", "A01 box"]).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let requirement = |id: &str, title: &str, constraint: kinds::Constraint| {
            let mut item = Item::new(id.into(), "requirement", title.into());
            kinds::set_requirement(&mut item, &kinds::RequirementSpec {
                state: kinds::RequirementState::Confirmed,
                constraint,
                source: None,
                proposed_by: None,
                confirmed_by: None,
            });
            item
        };
        let volume = requirement("volume", "Maximum volume", kinds::Constraint::VolumeLimit {
            path: "Box.sc".into(), max_mm3: 20_000.0,
        });
        let envelope = requirement("envelope", "Maximum dimensions", kinds::Constraint::Envelope {
            path: "Box.sc".into(), max_mm: [20.0, 30.0, 35.0],
        });
        for item in [&volume, &envelope] {
            let tree = git.tree_from(Some(&base), &[
                (Item::path(&item.id), Some(format::item_bytes(item).unwrap())),
            ]).unwrap();
            let commit = git.commit_object(&tree, std::slice::from_ref(&base), "Work Items: confirm requirement").unwrap();
            git.text(&["update-ref", &WorkItems::task_ref_for(&item.id), &commit]).unwrap();
        }
        let mut goal = Item::new("goal".into(), "goal", "Close the A01 goal".into());
        for id in ["volume", "envelope"] {
            goal.links.push(super::super::Link { rel: "requires".into(), id: id.into(), extra: Default::default() });
        }
        kinds::set_goal(&mut goal, &kinds::GoalSpec {
            delivery_target: Some("refs/heads/main".into()),
            design_path: Some("Box.sc".into()),
            removed_requirements: Vec::new(),
        });
        let tree = git.tree_from(Some(&base), &[
            (Item::path("goal"), Some(format::item_bytes(&goal).unwrap())),
            (Item::path("volume"), Some(format::item_bytes(&volume).unwrap())),
            (Item::path("envelope"), Some(format::item_bytes(&envelope).unwrap())),
        ]).unwrap();
        let goal_tip = git.commit_object(&tree, std::slice::from_ref(&base), "Work Items: record goal").unwrap();
        git.text(&["update-ref", &WorkItems::task_ref_for("goal"), &goal_tip]).unwrap();
        let mut ticket = Item::new("ticket".into(), "ticket", "Resize the box".into());
        ticket.links.push(super::super::Link { rel: "parent".into(), id: "goal".into(), extra: Default::default() });
        let mut resized = solidcraft_engine::Session::default();
        resized.execute("solid.box", &json!({"length":20,"width":30,"height":33})).unwrap();
        let tree = git.tree_from(Some(&goal_tip), &[
            (Item::path("ticket"), Some(format::item_bytes(&ticket).unwrap())),
            ("Box.sc".into(), Some(solidcraft_io::write_design(&resized.doc))),
        ]).unwrap();
        let ticket_tip = git.commit_object(&tree, std::slice::from_ref(&goal_tip), "Work Items: resize the box").unwrap();
        git.text(&["update-ref", &WorkItems::task_ref_for("ticket"), &ticket_tip]).unwrap();
        let tree = git.tree_from(Some(&ticket_tip), &[]).unwrap();
        let integrated = git.commit_object(&tree, &[goal_tip, ticket_tip], "Work Items: integrate ticket").unwrap();
        git.text(&["update-ref", &WorkItems::task_ref_for("goal"), &integrated]).unwrap();
        (root, path, git, integrated)
    }

    #[test]
    fn goal_review_finishes_on_a_twelve_item_project_at_two_hundred_ms_per_spawn() {
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let mut engine = solidcraft_engine::Session::default();
        engine.execute("solid.box", &json!({"length":2,"width":2,"height":2})).unwrap();
        let mut requirement = Item::new("volume".into(), "requirement", "Volume limit".into());
        requirement.extra.insert("volume_limit".into(), json!({"path":"Bracket.sc","max_mm3":25}));
        let mut goal = Item::new("goal".into(), "goal", "Close bracket work".into());
        goal.links.push(super::super::Link {
            rel: "requires".into(), id: "volume".into(), extra: Default::default(),
        });
        let mut changes: Vec<(String, Option<Vec<u8>>)> = vec![
            ("Bracket.sc".into(), Some(solidcraft_io::write_design(&engine.doc))),
            (Item::path("goal"), Some(format::item_bytes(&goal).unwrap())),
            (Item::path("volume"), Some(format::item_bytes(&requirement).unwrap())),
        ];
        for index in 0..10 {
            let peer = Item::new(format!("peer{index}"), "ticket", format!("Peer {index}"));
            changes.push((Item::path(&peer.id), Some(format::item_bytes(&peer).unwrap())));
        }
        let mut tip = git.commit_object(&git.tree_from(Some(&head), &changes).unwrap(), &[head], "twelve items").unwrap();
        for index in 0..10 {
            let path = Item::event_path("goal", &format!("event{index}"));
            for round in 0..2 {
                let event = Event::new("comment", "alice".into(), Some(format!("round {round}")));
                let bytes = format::event_bytes(&event).unwrap();
                let tree = git.tree_from(Some(&tip), &[(path.clone(), Some(bytes))]).unwrap();
                tip = git.commit_object(&tree, &[tip], "event").unwrap();
            }
        }
        git.text(&["update-ref", "refs/heads/task/goal", &tip]).unwrap();
        let request = Request {
            id: "review".into(), context: "ctx".into(), item: "goal".into(),
            tip, actor: "alice".into(),
            trailers: Actor::human("alice").unwrap().trailers(),
        };
        super::super::git::set_test_spawn_cost(Duration::from_millis(200));
        super::super::git::reset_test_spawn_count();
        let result = review(&git.bounded_history(false), &request);
        let commands = super::super::git::test_spawn_count();
        super::super::git::set_test_spawn_cost(Duration::ZERO);
        eprintln!("twelve-item goal review spawns: {commands}");
        assert!(result.is_ok(), "at 200 ms per spawn: {:?}", result.err());
        assert!(commands * 200 < 60_000, "the review exceeded its 60 s budget: {commands} commands");
        assert!(commands <= 250, "the review's spawn count grew beyond 250: {commands}");
    }

    #[test]
    fn goal_review_budget_covers_windows_command_startup_and_reports_history() {
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let mut engine = solidcraft_engine::Session::default();
        engine.execute("solid.box", &json!({"length":2,"width":2,"height":2})).unwrap();
        let mut requirement = Item::new("volume".into(), "requirement", "Volume limit".into());
        requirement.extra.insert("volume_limit".into(), json!({"path":"Bracket.sc","max_mm3":25}));
        let mut goal = Item::new("goal".into(), "goal", "Close bracket work".into());
        goal.links.push(super::super::Link {
            rel: "requires".into(), id: "volume".into(), extra: Default::default(),
        });
        let tree = git.tree_from(Some(&head), &[
            ("Bracket.sc".into(), Some(solidcraft_io::write_design(&engine.doc))),
            (Item::path("goal"), Some(format::item_bytes(&goal).unwrap())),
            (Item::path("volume"), Some(format::item_bytes(&requirement).unwrap())),
        ]).unwrap();
        let tip = git.commit_object(&tree, &[head], "goal candidate").unwrap();
        git.text(&["update-ref", "refs/heads/task/goal", &tip]).unwrap();
        let request = Request {
            id: "review".into(), context: "ctx".into(), item: "goal".into(),
            tip, actor: "alice".into(),
            trailers: Actor::human("alice").unwrap().trailers(),
        };

        super::super::git::set_test_facts_disabled(true);
        super::super::git::set_test_spawn_cost(Duration::ZERO);
        super::super::git::reset_test_spawn_count();
        assert!(review(&git.bounded_history(false), &request).is_ok());
        let uncached = super::super::git::test_spawn_count();
        super::super::git::set_test_facts_disabled(false);
        super::super::git::reset_test_spawn_count();
        assert!(review(&git.bounded_history(false), &request).is_ok());
        let cached = super::super::git::test_spawn_count();
        eprintln!("goal review spawns: uncached={uncached} cached={cached}");
        assert!(cached > 0 && cached <= uncached, "caching must not add probes");
        assert!(cached * 5 <= uncached * 6, "the goal review must not grow by more than 20%");
        assert!(cached <= 52, "the goal review spawn count grew beyond its pinned budget: {cached}");

        super::super::git::set_test_spawn_cost(Duration::from_millis(200));
        assert!(review(&git.bounded_history(false), &request).is_ok(),
            "{cached} commands at 200 ms each exceed the goal review's budget");
        super::super::git::set_test_spawn_cost(Duration::from_secs(2));
        let error = review(&git.bounded_history(false), &request).err().unwrap();
        assert_eq!(error.situation(), crate::work_items::Situation::Slow);
        assert_eq!(error.details(), "reading the project history took too long; try again");
        super::super::git::set_test_spawn_cost(Duration::ZERO);
    }

    #[test]
    fn goal_closure_admission_ignores_the_desktop_editors_own_local_artifacts() {
        let root = super::super::test_support::scratch_repo();
        std::fs::write(root.join("Bracket.sc"), b"design bytes").unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "Bracket.sc"]).unwrap();
        git.text(&["commit", "-qm", "design"]).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let goal = "refs/heads/task/goal";
        git.text(&["update-ref", goal, &head]).unwrap();

        // The Engine writes `.~Box.sc.lock` beside an open design and `Box.sc.bak`
        // on a save. Both are local editor artifacts, not checkout changes.
        std::fs::write(root.join(".~Bracket.sc.lock"), b"desktop editor lock").unwrap();
        std::fs::write(root.join("Bracket.sc.bak"), b"desktop editor backup").unwrap();
        write_admission(&git, goal).unwrap();

        std::fs::write(root.join("notes.txt"), b"unrelated").unwrap();
        let refusal = write_admission(&git, goal).unwrap_err().to_string();
        assert!(refusal.contains("save or recover checkout changes"), "{refusal}");
        std::fs::remove_file(root.join("notes.txt")).unwrap();

        std::fs::write(root.join("Bracket.sc"), b"modified design").unwrap();
        assert!(write_admission(&git, goal).is_err(), "a tracked design change must still block");
        git.text(&["checkout", "--", "Bracket.sc"]).unwrap();

        std::fs::write(root.join(".~other.lock"), b"no sibling design").unwrap();
        assert!(write_admission(&git, goal).is_err(), "a lock without a sibling design must still block");
        std::fs::remove_file(root.join(".~other.lock")).unwrap();

        std::fs::write(root.join("missing.sc.bak"), b"no sibling design").unwrap();
        assert!(write_admission(&git, goal).is_err(), "a backup without a sibling design must still block");
    }

    #[test]
    fn goal_closure_admission_names_saved_changes_that_are_not_recorded() {
        let root = super::super::test_support::scratch_repo();
        std::fs::write(root.join("Bracket.sc"), b"design bytes").unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "Bracket.sc"]).unwrap();
        git.text(&["commit", "-qm", "design"]).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let goal = "refs/heads/task/goal";
        git.text(&["update-ref", goal, &head]).unwrap();
        std::fs::write(root.join("Bracket.sc"), b"saved design bytes").unwrap();

        let error = write_admission(&git, goal).unwrap_err();
        let page = super::super::PageError::of_git(&error);
        assert_eq!(page.situation().code(), "unrecorded_changes", "{page:?}");
        assert_eq!(page.action(), super::super::Action::RecordNow);
        let (summary, next) = page.localized(false);
        assert_eq!(summary, "The project has saved changes that are not recorded yet.");
        assert_eq!(next, "Use Record now to record the saved changes, then try again.");
        let (summary_zh, next_zh) = page.localized(true);
        assert_eq!(summary_zh, "项目中存在已保存但尚未记录的更改。");
        assert_eq!(next_zh, "请使用“立即记录”记录这些已保存的更改，然后重试。");
        assert!(page.details().contains("save or recover checkout changes"), "{page:?}");
        assert!(page.details().contains("Bracket.sc"), "{page:?}");
        assert_eq!(git.resolve("HEAD").unwrap(), head, "the refusal wrote nothing");
        let recorded = super::super::action::record_current(&git, &["Bracket.sc".to_string()]);
        assert!(
            matches!(recorded, super::super::action::RecordOutcome::Recorded { .. }),
            "Record now did not record the saved design: {recorded:?}"
        );
        write_admission(&git, goal).expect("the same write is admitted after Record now");
    }

    #[test]
    fn goal_closure_admission_does_not_offer_record_now_for_other_or_unfinished_changes() {
        // An untracked file is not a saved design; Record now cannot resolve it.
        let root = super::super::test_support::scratch_repo();
        std::fs::write(root.join("Bracket.sc"), b"design bytes").unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "Bracket.sc"]).unwrap();
        git.text(&["commit", "-qm", "design"]).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let goal = "refs/heads/task/goal";
        git.text(&["update-ref", goal, &head]).unwrap();
        std::fs::write(root.join("notes.txt"), b"not a design").unwrap();
        let page = super::super::PageError::of_git(&write_admission(&git, goal).unwrap_err());
        assert_eq!(page.situation().code(), "other_project_changes", "{page:?}");
        assert_eq!(page.action(), super::super::Action::None);
        let (summary, next) = page.localized(false);
        assert_eq!(summary, "The project folder has changes IntCAD did not make or cannot record from here.");
        assert_eq!(next, "Finish or put back those changes in the folder, then try again.");
        assert!(page.details().contains("notes.txt"), "{page:?}");

        // A conflicted merge is an unfinished state from outside IntCAD, not a saved change.
        let root = super::super::test_support::scratch_repo();
        std::fs::write(root.join("Bracket.sc"), b"design bytes").unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "Bracket.sc"]).unwrap();
        git.text(&["commit", "-qm", "design"]).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let main_tree = git.tree_from(Some(&base), &[("Bracket.sc".into(), Some(b"main design".to_vec()))]).unwrap();
        let main_commit = git.commit_object(&main_tree, &[base.clone()], "main change").unwrap();
        git.text(&["update-ref", "refs/heads/main", &main_commit]).unwrap();
        git.text(&["reset", "--hard", "refs/heads/main"]).unwrap();
        let side_tree = git.tree_from(Some(&base), &[("Bracket.sc".into(), Some(b"side design".to_vec()))]).unwrap();
        let side = git.commit_object(&side_tree, &[base], "side change").unwrap();
        git.text(&["update-ref", "refs/heads/side", &side]).unwrap();
        let merge = git.output(&["merge", "--no-edit", "side"]).unwrap();
        assert!(!merge.status.success(), "the sides did not conflict");
        let page = super::super::PageError::of_git(&write_admission(&git, goal).unwrap_err());
        assert_eq!(page.situation().code(), "unfinished_project", "{page:?}");
        assert_eq!(page.action(), super::super::Action::None);
        let (summary, next) = page.localized(false);
        assert_eq!(summary, "The project folder is in an unfinished state from outside IntCAD.");
        assert_eq!(next, "Ask whoever manages the folder to finish or undo that operation, then try again.");
        assert!(page.details().contains("UU Bracket.sc"), "{page:?}");
    }

    #[test]
    fn panel_delivery_result_goal_closure_recomputes_then_stales() {
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let mut engine = solidcraft_engine::Session::default();
        engine.execute("solid.box", &json!({"length":2,"width":2,"height":2})).unwrap();
        let mut requirement = Item::new("volume".into(), "requirement", "Volume limit".into());
        requirement.extra.insert("volume_limit".into(), json!({"path":"Bracket.sc","max_mm3":20.0}));
        let mut goal = Item::new("goal".into(), "goal", "Close bracket work".into());
        goal.links.push(super::super::Link {
            rel: "requires".into(), id: "volume".into(), extra: Default::default(),
        });
        let tree = git.tree_from(Some(&head), &[
            ("Bracket.sc".into(), Some(solidcraft_io::write_design(&engine.doc))),
            (Item::path("goal"), Some(format::item_bytes(&goal).unwrap())),
            (Item::path("volume"), Some(format::item_bytes(&requirement).unwrap())),
        ]).unwrap();
        let tip = git.commit_object(&tree, &[head], "goal candidate").unwrap();
        git.text(&["update-ref", "refs/heads/task/goal", &tip]).unwrap();
        let (check, limit) = check::recompute_goal_volume(&git, &tip, "goal", "volume").unwrap();
        assert_eq!(check.result, CheckResult::Pass);
        let check_id = format::new_id();
        let check_path = Item::event_path("goal", &check_id);
        let closure_path = Item::event_path("goal", &format::new_id());
        let mut measurement = Event::new(MEASUREMENT, "intcad.engine".into(), None);
        measurement.extra.insert("candidate".into(), json!(tip));
        measurement.extra.insert("max_mm3".into(), json!(limit));
        measurement.extra.insert("check".into(), json!(check));
        let mut decision = Event::new(CLOSURE, "alice".into(), None);
        decision.extra.insert("actor_provenance".into(), json!(UNVERIFIED));
        decision.extra.insert("goal_ref".into(), json!("refs/heads/task/goal"));
        decision.extra.insert("candidate".into(), json!(tip));
        decision.extra.insert("candidate_tree".into(), json!(git.commit_tree(&tip).unwrap()));
        decision.extra.insert("review".into(), json!(check::Review {
            check: check_id,
            decision: "closed".into(),
            inputs: json!(check.inputs),
        }));
        let tree = git.tree_from(Some(&tip), &[
            (check_path, Some(format::event_bytes(&measurement).unwrap())),
            (closure_path.clone(), Some(format::event_bytes(&decision).unwrap())),
        ]).unwrap();
        let closure = git.commit_object(&tree, &[tip.clone()], "closure").unwrap();
        assert!(read_closure(&git, &closure, "goal", &closure, &closure_path, decision.clone(), false)
            .unwrap().is_some());
        let current = verify_closure_claim_at(&git, &tip, "goal", &closure, &closure_path, decision.clone()).unwrap().1;
        assert!(matches!(current, check::VolumeVerification::LocallyRecomputed { check }
            if check.result == CheckResult::Pass && check.measured == Some(8.0)));
        let mut changed = solidcraft_engine::Session::default();
        changed.execute("solid.box", &json!({"length":4,"width":3,"height":4})).unwrap();
        let tree = git.tree_from(Some(&tip), &[
            ("Bracket.sc".into(), Some(solidcraft_io::write_design(&changed.doc))),
        ]).unwrap();
        let changed = git.commit_object(&tree, &[tip], "changed model").unwrap();
        let stale = verify_closure_claim_at(&git, &changed, "goal", &closure, &closure_path, decision).unwrap().1;
        assert!(matches!(stale, check::VolumeVerification::Stale { reasons }
            if reasons.iter().any(|reason| reason.contains("blobs"))));
    }

    /// The closure reader compares the recorded check with the local recomputation. Two
    /// checks that differ only in `extents_mm` are different evidence: an envelope result
    /// cannot be reused for a different measured box.
    #[test]
    fn read_closure_distinguishes_two_checks_that_differ_only_in_extents_mm() {
        let check = |extents: Option<[f64; 3]>| Check {
            inputs: check::Inputs {
                paths: Vec::new(),
                requirements: Vec::new(),
                selection: json!("whole_design"),
                method: "intcad.engine.single_box_envelope".into(),
                version: "1".into(),
                units: "mm".into(),
            },
            measured: None,
            extents_mm: extents,
            uncovered: Vec::new(),
            result: CheckResult::Pass,
        };
        let recorded = check(Some([20.0, 30.0, 40.0]));
        let mut other = recorded.clone();
        other.extents_mm = Some([20.0, 30.0, 41.0]);
        assert!(
            !same_check(&recorded, &other),
            "checks that differ only in extents_mm are not the same evidence"
        );
        let mut same = recorded.clone();
        same.extents_mm = Some([20.0, 30.0, 40.0]);
        assert!(same_check(&recorded, &same));
        assert!(!same_check(&recorded, &check(None)));
    }

    /// #324: the acceptance page merges the goal into the delivery destination before it reads
    /// the frozen review. On Windows a `git.exe` start costs 95–207 ms (#178), so that merge's
    /// own Git work can outlive the page's first read window; it is a write, and it must not be
    /// charged to the reads that follow it.
    #[test]
    fn acceptance_review_reads_afresh_after_a_slow_windows_integration() {
        let (_root, root, _git, tip) = a01_integrated_goal();
        // The integration is where a Windows page spends its time: report every read budget
        // already spent once the merge's tree is written.
        super::super::integrate::set_test_after_integrate_tree(Box::new(super::super::git::test_expire_history_budgets));
        super::super::git::reset_test_budgeted_spawn_count();
        let review = AcceptanceReview::open(&root, Actor::human("alice").unwrap(), "goal", &tip, || true)
            .map_err(|error| error.details().to_owned()).unwrap();
        let spawns = super::super::git::test_budgeted_spawn_count();
        assert_eq!(review.rows.len(), 2, "the review lists both requirements");
        assert!(review.can_accept, "the integrated A01 goal may be delivered");
        assert!(spawns <= 150, "the acceptance read grew beyond its pinned budget: {spawns} commands");

        // And at the measured Windows Git start, the whole review read stays inside its budget.
        super::super::git::set_test_spawn_cost(Duration::from_millis(200));
        let costed = AcceptanceReview::open(&root, Actor::human("alice").unwrap(), "goal", &tip, || true);
        super::super::git::set_test_spawn_cost(Duration::ZERO);
        costed.map_err(|error| error.details().to_owned()).unwrap();
    }
}
