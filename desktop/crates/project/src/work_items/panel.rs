//! Local snapshots and native actions for the existing Tickets view.

use std::{collections::{BTreeMap, BTreeSet, VecDeque}, path::{Path, PathBuf}, sync::{Arc, Weak}};

use serde::Serialize;

use crate::project::tickets::{Host, MAX_COMMENT};

use super::{Discovery, Event, IntegrationError, Item, Lock, PageError, Situation, WorkItems, action, check, format, git::{Git, GitError, RefUpdate}};
use super::contribution::{
    self, ContributionCopy, ContributionError, ContributionPlan, ContributionPlanJob,
    ContributionPlanRequest, ContributionStartJob, ContributionStartRequest, ContributionStarted,
};
use super::panel_compare::{Branch, Comparison, Contribution, ContributionCache, DeliveryTarget, cached_contribution, contribution_uuid, contributions_bounded};
use super::panel_definition::{self, Request as DefinitionRequest};
use super::panel_goal;
use super::panel_history_change as delivery_change;
use super::panel_history_snapshot as delivery_snapshot;
use super::deliver::{PanelHistoryResult, Receipt, is_panel_destination, panel_history};
pub use super::panel_definition::{
    AddVolumeRequirement, CreateDefinition, DefinitionKind, DefinitionOperation, DefinitionPin,
    DefinitionReceipt, DefinitionResult, EditDefinition, RequirementReceipt, RequirementResult,
    VolumeRequirement,
};
pub use super::panel_preview::{ComparisonGeometry, ComparisonPicture, ComparisonPreviewJob};
pub use super::panel_editor::{ThirdEditorProcess, ThirdEditorStatus};
pub use super::panel_goal::{GoalClosed, GoalClosure, GoalConfirmCompletion, GoalConfirmJob, GoalPublication, GoalPublicationCompletion, GoalPublicationJob, GoalReceipt, GoalReviewCompletion, GoalReviewJob, GoalReviewView, ClosureEvidence, ClosureEvidenceStatus, ClosureVerdict, close_goal, read_closure_evidence, read_goal_history};
pub use super::panel_goal::read_goal_history_for_tip;
pub use super::panel_goal::inbox_goal_outcomes;
pub use super::panel_goal::{AcceptanceReview, DeliveryDestination, DeliveryEvidence, delivery_evidence};
pub use super::panel_history_change::{
    DeliveryChange, DeliveryChangeConfirmCompletion, DeliveryChangeConfirmJob, DeliveryChangeOutcome,
    DeliveryChangePreview, DeliveryChangePreviewCompletion, DeliveryChangePreviewJob, DeliveryChangePublicationCompletion, DeliveryChangePublicationJob, DeliveryChangeWrite, DeliveryFile,
    DeliveryParent, DeliveryPathChange, DeliveryVersion,
};
pub use super::panel_history_snapshot::{
    DecisionOptionEvidence, DecisionOptionModel, ReviewedDecisionOption, decision_option_evidence,
    DeliveryResultCompletion, DeliveryResultEvidence, DeliveryResultGeometry, DeliveryResultHeader,
    DeliveryResultJob, DeliveryResultModelCompletion, DeliveryResultModelJob, DeliveryResultModelRequest,
    DeliveryResultPicture, DeliveryResultRequest, DeliveryResultView, DeliverySnapshotActivity,
    DeliverySnapshotCompletion, DeliverySnapshotError, DeliverySnapshotGeometry, DeliverySnapshotJob,
    DeliverySnapshotModel, DeliverySnapshotModelCompletion, DeliverySnapshotModelJob, DeliverySnapshotModelRequest,
    DeliverySnapshotNotice, DeliverySnapshotNoticeReason, DeliverySnapshotPicture, DeliverySnapshotRequest,
    DeliverySnapshotView,
};

/// A comparison, publication or delivery refusal with its typed identity flag.
#[derive(Clone, Debug)]
pub struct ComparisonFailure {
    pub error: PageError,
    pub identity: bool,
    /// The candidate receipt of an attempted delivery. It is not a verified result.
    pub delivery_attempt: Option<Box<ComparisonDelivery>>,
}

/// The subject of a formal delivery from the native comparison.
#[derive(Clone, Debug)]
pub struct ComparisonDelivery {
    pub item: String,
    pub target: String,
    pub commit: String,
    pub receipt: String,
    pub paths: Vec<String>,
}

/// A delivery confirmation either recorded a new receipt or replayed a completed request.
pub enum ComparisonDeliveryOutcome {
    Recorded { root: PathBuf },
    Replayed,
}

/// A fresh write reconciled by its panel route, rather than a replay or a refusal.
pub struct CompletedPanelWrite(PathBuf);

impl CompletedPanelWrite {
    pub fn root(&self) -> &Path { &self.0 }
}

impl ComparisonFailure {
    pub fn from_page(error: PageError) -> Self {
        Self { error, identity: false, delivery_attempt: None }
    }

    /// The publication reached its journal/ref boundary before it failed.
    pub fn may_have_written(&self) -> bool {
        self.delivery_attempt.is_some()
    }

    pub fn message(reason: super::RefusalReason, error: impl Into<String>) -> Self {
        Self::from_page(PageError::refused(reason, error))
    }

    fn from_string(reason: super::RefusalReason, error: String) -> Self {
        Self::from_page(PageError::refused(reason, error))
    }

    pub fn from_integration(error: IntegrationError) -> Self {
        if let IntegrationError::Refused { reason, message } = error {
            return Self::message(reason, message);
        }
        Self { identity: error.is_identity(),
            ..Self::from_page(PageError::new(Situation::from(&error), error.to_string())) }
    }

    /// Opening, choosing or cancelling a comparison reads the project; a failed Git command
    /// there never claims a partial write.
    pub fn from_integration_read(error: IntegrationError) -> Self {
        Self { identity: error.is_identity(), ..Self::from_page(PageError::of_integration_read(&error)) }
    }

    pub fn from_delivery(error: super::deliver::DeliveryError) -> Self {
        use super::deliver::DeliveryError;
        let page = match &error {
            DeliveryError::ItemInGoal { title, .. } => super::PageError::refused_title(
                super::RefusalReason::ItemInGoal, title, error.to_string()),
            DeliveryError::GoalWorkNotAccepted { title } => super::PageError::refused_title(
                super::RefusalReason::GoalWork, title, error.to_string()),
            _ => PageError::new(Situation::from(&error), error.to_string()),
        };
        Self { identity: error.is_identity(), error: page, delivery_attempt: None }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    context: String,
    read_version: u64,
    items: Vec<Row>,
    detail: Option<Detail>,
    error: Option<PageError>,
    /// The repository exists but has no commit yet: its Work Items baseline is missing.
    baseline_missing: bool,
    create_base: Option<DefinitionPin>,
    #[serde(skip)]
    delegation_designs: Vec<String>,
    definition_admission_error: Option<PageError>,
    definition_receipt: Option<DefinitionReceipt>,
    requirement_receipt: Option<RequirementReceipt>,
    comment: Option<CommentReply>,
    comparison: Option<Comparison>,
    comparison_error: Option<PageError>,
    /// Typed companion of `comparison_error`; true only for Git's missing identity refusal.
    comparison_identity: bool,
    history: Option<HistoryView>,
    /// The copy this window has open, independent of the selected Work Item.
    checkout: Option<Checkout>,
    /// The header read is still on a worker. Known `checkout` data may stay, but it is not current.
    checkout_pending: bool,
    /// Why the header read failed or reached its budget. The page shows a read-only retry notice.
    checkout_error: Option<PageError>,
}

impl Snapshot {
    pub fn delegation_designs(&self) -> &[String] {
        &self.delegation_designs
    }

    pub fn main_delivery_target(&self) -> Option<&str> {
        self.detail.as_ref()?.delivery_targets.iter().find(|target| target.main)
            .map(|target| target.reference.as_str())
    }
}

/// The open copy's Git checkout, so the page can say which copy is being edited.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Checkout {
    root: String,
    branch: Option<String>,
    head: String,
    kind: &'static str,
    item: Option<String>,
    key: Option<String>,
    contribution: Option<String>,
    label: Option<String>,
}

/// The correlation tuple shared by a snapshot and its detached worker.
/// `generation` is a string so it round-trips through JavaScript exactly.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct HistoryRequest {
    context: String,
    generation: String,
    item: String,
    target: String,
    tip: String,
}

#[derive(Serialize)]
struct HistoryView {
    #[serde(flatten)]
    request: HistoryRequest,
    #[serde(flatten)]
    state: HistoryState,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum HistoryState {
    Pending,
    Stale,
    Limited,
    Incomplete,
    Empty,
    Receipts { receipts: Vec<HistoryReceipt> },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoryReceipt {
    commit: String,
    path: String,
    actor: String,
    recorded_at: Option<String>,
    actor_provenance: &'static str,
    target: String,
    source: String,
    candidate: String,
    decision: Option<String>,
    present: bool,
    undone: bool,
    /// Who undid this delivery and when, read from the recorded undo commit.
    undone_actor: Option<String>,
    undone_at: Option<String>,
}

impl HistoryReceipt {
    fn from_verified(git: &Git, receipt: Receipt) -> Option<Self> {
        let field = |name| receipt.event.extra.get(name)?.as_str().map(str::to_owned);
        let recorded_at = git.text(&["show", "-s", "--format=%cI", &receipt.commit]).ok();
        let undo = receipt.undone.then_some(receipt.undo_change.as_deref()).flatten();
        let undone_at = undo.and_then(|commit| git.text(&["show", "-s", "--format=%cI", commit]).ok());
        let undone_actor = undo.and_then(|commit| git.text(&["show", "-s", "--format=%B", commit]).ok())
            .and_then(|message| message.lines().find_map(|line| {
                line.strip_prefix("Work-Items-Actor: ").map(|actor| actor.trim().to_owned())
            }));
        Some(Self {
            commit: receipt.commit, path: receipt.path, actor: receipt.event.actor,
            recorded_at,
            actor_provenance: "reported_unverified",
            target: field("target")?, source: field("source")?, candidate: field("candidate")?,
            decision: field("decision"), present: receipt.present, undone: receipt.undone,
            undone_actor, undone_at,
        })
    }
}

/// Send this job to a bounded background worker. Never run it in snapshot/render
/// code. It owns Git and the pin, not the panel, document, session, or account.
pub struct HistoryJob {
    git: Git,
    request: HistoryRequest,
}

/// Pass the result back after observing the live checkout, not the job's root.
pub struct HistoryCompletion {
    request: HistoryRequest,
    state: HistoryState,
}

impl HistoryRequest {
    /// Preserve this correlation tuple for scheduler/worker failure.
    pub fn unavailable(self) -> HistoryCompletion {
        HistoryCompletion { request: self, state: HistoryState::Incomplete }
    }
}

impl HistoryJob {
    pub fn request(&self) -> &HistoryRequest {
        &self.request
    }

    pub fn run(self) -> HistoryCompletion {
        let request = self.request;
        let state = match panel_history(&self.git, &request.item, &request.target, &request.tip) {
            PanelHistoryResult::Stale => HistoryState::Stale,
            PanelHistoryResult::Limited => HistoryState::Limited,
            PanelHistoryResult::Incomplete => HistoryState::Incomplete,
            PanelHistoryResult::Verified(history) if history.receipts.is_empty() => HistoryState::Empty,
            PanelHistoryResult::Verified(history) => {
                let git = self.git.evidence_reads();
                match history.receipts.into_iter().map(|receipt| HistoryReceipt::from_verified(&git, receipt)).collect() {
                    Some(receipts) => HistoryState::Receipts { receipts },
                    None => HistoryState::Incomplete,
                }
            }
        };
        HistoryCompletion { request, state }
    }
}

#[cfg(feature = "test-support")]
type BeforeChangeHook = Box<dyn FnOnce() + Send>;

#[cfg(feature = "test-support")]
static TEST_BEFORE_CHANGE_LOCK: std::sync::Mutex<BTreeMap<(PathBuf, bool), BeforeChangeHook>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

#[cfg(feature = "test-support")]
pub fn test_before_change_lock(root: PathBuf, publishing: bool, callback: impl FnOnce() + Send + 'static) {
    assert!(TEST_BEFORE_CHANGE_LOCK.lock().unwrap().insert((root, publishing), Box::new(callback)).is_none());
}

#[cfg(feature = "test-support")]
pub(super) fn park_before_change_lock(git: &Git, publishing: bool) {
    let callback = TEST_BEFORE_CHANGE_LOCK.lock().unwrap().remove(&(git.root().to_owned(), publishing));
    if let Some(callback) = callback {
        callback();
    }
}

/// Host tests: report the next real goal publication as unverifiable, keeping its hold.
#[cfg(any(test, feature = "test-support"))]
pub fn test_force_next_goal_publication_uncertain(root: &std::path::Path) {
    super::panel_goal::test_force_next_uncertain(root);
}

/// Host tests: the next real delivery-change publication reports an unverifiable result.
#[cfg(any(test, feature = "test-support"))]
pub fn test_force_next_delivery_change_uncertain(root: &std::path::Path) {
    super::panel_history_change::test_force_next_outcome(root, super::panel_history_change::ForcedOutcome::Uncertain);
}

/// Host tests: the next real delivery-change publication reports a result that needs recovery.
#[cfg(any(test, feature = "test-support"))]
pub fn test_force_next_delivery_change_needs_recovery(root: &std::path::Path) {
    super::panel_history_change::test_force_next_outcome(root, super::panel_history_change::ForcedOutcome::NeedsRecovery);
}

#[cfg(any(test, feature = "test-support"))]
static TEST_READ_FAILURES: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// Host tests: make the next read of this checkout report a typed read limit.
#[cfg(any(test, feature = "test-support"))]
pub fn test_fail_next_contribution_read(root: &std::path::Path) {
    TEST_READ_FAILURES.lock().unwrap().push(root.to_path_buf());
}

fn take_test_read_failure(root: &Path) -> Option<PageError> {
    #[cfg(any(test, feature = "test-support"))]
    {
        let mut failures = TEST_READ_FAILURES.lock().unwrap();
        if let Some(index) = failures.iter().position(|failed| failed == root) {
            failures.remove(index);
            return Some(PageError::new(Situation::Slow, "the contribution read reached its test limit"));
        }
    }
    #[cfg(not(any(test, feature = "test-support")))]
    let _ = root;
    None
}

#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct HistoryTargetsRequest {
    context: String,
    generation: String,
    item: String,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum HistoryTargets {
    Idle,
    Pending { #[serde(flatten)] request: HistoryTargetsRequest },
    Ready { branches: Vec<Branch> },
    Empty,
    Limited,
    Unavailable,
}

/// Enumerates direct local history targets off the panel thread.
pub struct HistoryTargetsJob {
    git: Git,
    request: HistoryTargetsRequest,
}

pub struct HistoryTargetsCompletion {
    request: HistoryTargetsRequest,
    targets: HistoryTargets,
}

impl HistoryTargetsRequest {
    pub fn unavailable(self) -> HistoryTargetsCompletion {
        HistoryTargetsCompletion { request: self, targets: HistoryTargets::Unavailable }
    }
}

impl HistoryTargetsJob {
    pub fn request(&self) -> &HistoryTargetsRequest {
        &self.request
    }

    pub fn run(self) -> HistoryTargetsCompletion {
        let targets = match self.git.bounded_history(true).direct_history_branches("refs/heads") {
            Ok(branches) if branches.is_empty() => HistoryTargets::Empty,
            Ok(branches) => HistoryTargets::Ready {
                branches: branches.into_iter().map(|(reference, tip)| Branch { reference, tip }).collect(),
            },
            Err(GitError::ReadLimited) => HistoryTargets::Limited,
            Err(_) => HistoryTargets::Unavailable,
        };
        HistoryTargetsCompletion { request: self.request, targets }
    }
}

/// The exact selection and pins a contribution scan was started for. A completion is applied only
/// while this tuple still equals the panel's pending read.
#[derive(Clone, PartialEq, Eq)]
pub struct WorkItemsReadRequest {
    context: String,
    generation: u64,
    root: PathBuf,
    selection: Option<WorkItemsReadSelection>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct WorkItemsReadSelection {
    id: String,
    task: String,
    pins: Vec<(String, String)>,
}

impl WorkItemsReadRequest {
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn selection(&self) -> Option<&str> {
        self.selection.as_ref().map(|selection| selection.id.as_str())
    }

    /// Preserve this correlation tuple when the scheduler or worker cannot run.
    pub fn unavailable(self) -> WorkItemsReadCompletion {
        let error = PageError::new(Situation::Unknown, "the Work Items read worker is unavailable");
        WorkItemsReadCompletion {
            contributions: self.selection.as_ref().map(|_| Err(error.clone())),
            integrations: self.selection.as_ref().map(|_| Err(error.clone())),
            delivery_targets: Vec::new(),
            checkout: Err(error),
            request: self,
            cache: ContributionCache::default(),
        }
    }
}

/// A discovered item as the checkout read may name it. Only a discovered Work Item claims a
/// branch, and only its own definition at a valid tip makes it one.
#[derive(Clone)]
struct CheckoutClaim {
    id: String,
    key: Option<String>,
    valid: bool,
}

/// One off-thread scan for the open copy's header and the selected item's contribution rows.
/// It owns its Git handle, pins, cache and one 60 s/2048 command budget; the panel keeps only the
/// request until the completion is applied on the owner.
pub struct WorkItemsReadJob {
    git: Git,
    request: WorkItemsReadRequest,
    claims: Vec<CheckoutClaim>,
    selection: Option<WorkItemsReadSelection>,
    cache: ContributionCache,
    delivery_targets: Vec<DeliveryTarget>,
}

pub struct WorkItemsReadCompletion {
    request: WorkItemsReadRequest,
    checkout: Result<Option<Checkout>, PageError>,
    contributions: Option<Result<Vec<Contribution>, PageError>>,
    integrations: Option<Result<Vec<super::integrate::PendingIntegration>, PageError>>,
    delivery_targets: Vec<DeliveryTarget>,
    cache: ContributionCache,
}

impl WorkItemsReadJob {
    pub fn request(&self) -> &WorkItemsReadRequest {
        &self.request
    }

    pub fn run(self) -> WorkItemsReadCompletion {
        let WorkItemsReadJob { git, request, claims, selection, mut cache, mut delivery_targets } = self;
        if let Some(error) = take_test_read_failure(&request.root) {
            return WorkItemsReadCompletion {
                contributions: selection.as_ref().map(|_| Err(error.clone())),
                integrations: selection.as_ref().map(|_| Err(error.clone())),
                delivery_targets,
                checkout: Err(error),
                request,
                cache,
            };
        }
        // One scan budget covers the checkout header, the selected item's rows and their labels.
        let bounded = git.bounded_history(false);
        let checkout = checkout_with(&bounded, &claims, &mut cache).map_err(|error| PageError::of_git_read(&error));
        let contributions = selection.as_ref().map(|selection| {
            contributions_bounded(&bounded, &selection.id, &mut cache)
                .map_err(|error| PageError::of_integration_read(&error))
        });
        let integrations = selection.as_ref().map(|selection| {
            super::integrate::Integration::pending(&bounded, &selection.id)
                .map_err(|error| PageError::of_integration_read(&error))
        });
        for branch in &mut delivery_targets {
            branch.destination = Some(panel_goal::DeliveryDestination::read(&bounded, &branch.reference, &branch.tip,
                branch.main.then_some(branch.reference.as_str())));
        }
        WorkItemsReadCompletion { request, checkout, contributions, integrations, delivery_targets, cache }
    }
}

#[derive(Clone, Serialize)]
struct CommentReply {
    request: String,
    item: String,
    #[serde(flatten)]
    result: CommentResult,
}

#[derive(Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum CommentResult {
    Recorded { commit: String, needs_recovery: bool },
    Uncertain { error: PageError, #[serde(skip)] publication: CommentPublication },
    Stale,
    Refused {
        error: PageError,
        /// Set only for Git's missing-author-identity refusal; the page offers the one form.
        identity: bool,
    },
}

#[derive(Clone)]
struct CommentPublication {
    update: RefUpdate,
    path: String,
    blob: String,
}

enum BranchEvidence {
    Recorded,
    Absent { changed: bool },
    Unknown,
}

#[derive(Serialize)]
struct Row {
    id: String,
    key: Option<String>,
    title: Option<String>,
    kind: Option<String>,
    divergent: bool,
    locations: Vec<Location>,
}

#[derive(Serialize)]
struct Location {
    reference: String,
    tip: String,
    error: Option<PageError>,
}

#[derive(Serialize)]
struct Detail {
    id: String,
    definition: Option<Item>,
    #[serde(rename = "editTarget")]
    edit_target: Option<DefinitionPin>,
    #[serde(rename = "requirementModels")]
    requirement_models: Vec<String>,
    /// Why this goal cannot take a volume requirement in this release, when closure would not
    /// accept one. The page hides Add and says this instead of offering a refused step.
    #[serde(rename = "requirementError")]
    requirement_error: Option<PageError>,
    #[serde(rename = "volumeRequirement")]
    volume_requirement: Option<VolumeRequirement>,
    events: Vec<Event>,
    locations: Vec<Location>,
    contributions: Vec<Contribution>,
    integrations: Vec<super::integrate::PendingIntegration>,
    /// Why the saved-comparison scan failed, as a read-only retry notice.
    #[serde(rename = "integrationsError")]
    integrations_error: Option<PageError>,
    /// The contribution scan is still on a worker; known rows may stay but are not current.
    #[serde(rename = "contributionsPending")]
    contributions_pending: bool,
    /// Why the contribution scan failed or reached its budget, as a read-only retry notice.
    #[serde(rename = "contributionsError")]
    contributions_error: Option<PageError>,
    #[serde(rename = "deliveryTargets")]
    delivery_targets: Vec<DeliveryTarget>,
    #[serde(rename = "historyTargets")]
    history_targets: HistoryTargets,
    /// A failed optional probe. The definition and its own reads stay usable; only this notice
    /// is shown, so it must not be `error` (that means the definition could not be read).
    #[serde(rename = "probeError")]
    probe_error: Option<PageError>,
    error: Option<PageError>,
}

/// No request may change selection after its checkout has been replaced, even
/// when the new checkout contains the same stable item IDs.
#[derive(Default)]
pub struct Panel {
    root: Option<PathBuf>,
    context: u64,
    history_generation: u64,
    snapshot: Option<Snapshot>,
    discovered: Vec<Discovery>,
    store: Option<WorkItems>,
    comment_receipts: VecDeque<CommentReply>,
    /// Comment decisions keyed by the admitted checkout and item, so a failed or other-root
    /// recovery cannot release a hold for this checkout.
    uncertain_items: BTreeMap<(PathBuf, String), CommentReply>,
    definition_receipts: BTreeMap<String, ([u8; 32], DefinitionReceipt)>,
    requirement_receipts: BTreeMap<String, ([u8; 32], RequirementReceipt)>,
    pending_goal: Option<panel_goal::Request>,
    pending_goal_confirmation: Option<panel_goal::Request>,
    goal_review: Option<panel_goal::Review>,
    /// An owner-admitted publication holds this slot until its worker result is reconciled.
    goal_publication_flight: Weak<()>,
    /// Goal decisions keyed by the admitted checkout and item.
    uncertain_goals: BTreeSet<(PathBuf, String)>,
    delivery_change_flight: Weak<()>,
    pending_delivery_preview: Option<delivery_change::Request>,
    delivery_change_review: Option<delivery_change::Review>,
    pending_delivery_confirmation: Option<delivery_change::Request>,
    uncertain_delivery_targets: BTreeSet<(PathBuf, String)>,
    delivery_snapshot: delivery_snapshot::SnapshotState,
    delivery_results: VecDeque<RecordedDeliveryResult>,
    delivery_result: delivery_snapshot::ResultState,
    pending_contribution_plan: Option<ContributionPlanRequest>,
    pending_contribution_start: Option<ContributionStartRequest>,
    started_contribution: Option<StartedContribution>,
    /// Labels and authors by `(reference, tip)`, so rows and the open-copy header do not run Git
    /// again on every snapshot refresh.
    contribution_cache: ContributionCache,
    /// Bumped by every new read, navigation or refresh so an older completion cannot be applied.
    read_generation: u64,
    pending_read: Option<WorkItemsReadRequest>,
    /// The latest job for the UI to run; taking it does not clear `pending_read`.
    pending_read_job: Option<WorkItemsReadJob>,
}

/// A started copy this checkout may open in a new window.
#[derive(Clone)]
pub(crate) struct StartedContribution {
    context: String,
    item: String,
    request: String,
    started: ContributionStarted,
}

/// Why a contribution plan or start was not accepted.
#[derive(Debug)]
pub enum ContributionPlanOutcome {
    Ready(ContributionPlan),
    Stale,
    Refused { error: PageError, identity: bool },
}

#[derive(Debug)]
pub enum ContributionStartOutcome {
    Started { request: String, started: ContributionStarted },
    Stale,
    Refused { error: PageError, identity: bool },
}

// Do not evict a request that may be redelivered with the same checkout context.
const MAX_DEFINITION_REQUESTS: usize = 512;
// Bounded retained results. Only a native Recorded outcome can enter this list.
const MAX_DELIVERY_RESULTS: usize = 32;

#[derive(Clone)]
struct RecordedDeliveryResult {
    context: String,
    generation: String,
    item: String,
    target: String,
    receipt_path: String,
    operation: DeliveryChange,
    tip: String,
    commit: String,
}

impl RecordedDeliveryResult {
    fn matches(&self, request: &delivery_snapshot::DeliveryResultRequest) -> bool {
        self.context == request.context
            && self.generation == request.generation
            && self.item == request.item
            && self.target == request.target
            && self.receipt_path == request.receipt_path
            && self.operation == request.operation
            && self.tip == request.parent
            && self.commit == request.commit
    }
}

impl Panel {
    /// Accept an exact receipt from the displayed history, with no account or
    /// checked-out-branch precondition. The ref may move after history loads.
    pub fn begin_delivery_snapshot(
        &mut self, context: &str, generation: &str, commit: &str, receipt_path: &str,
    ) -> Result<DeliverySnapshotJob, DeliverySnapshotError> {
        let history = self.delivery_history(context, generation).ok_or(DeliverySnapshotError::Stale)?;
        let receipt = history_receipt(history, commit, receipt_path)
            .ok_or_else(|| DeliverySnapshotError::refused(super::RefusalReason::SelectItem, "choose a verified receipt in the displayed local history"))?;
        if self.delivery_inspection_busy() {
            return Err(DeliverySnapshotError::Busy);
        }
        let git = self.store.as_ref().ok_or_else(|| DeliverySnapshotError::incomplete("the local project is unavailable"))?.git().operation();
        let request = DeliverySnapshotRequest {
            id: format::new_id(), context: context.into(), generation: generation.into(),
            item: history.request.item.clone(), commit: receipt.commit.clone(), receipt_path: receipt.path.clone(),
        };
        self.delivery_snapshot.clear();
        self.delivery_result.clear();
        self.delivery_snapshot.pending = Some(request.clone());
        let flight = Arc::new(());
        self.delivery_snapshot.flight = Arc::downgrade(&flight);
        Ok(DeliverySnapshotJob { git, request, _flight: flight })
    }

    /// On the native owner, observe the live checkout before accepting either
    /// completion. A discarded worker must not replace the displayed view.
    pub fn complete_delivery_snapshot(
        &mut self, completion: DeliverySnapshotCompletion,
    ) -> Result<DeliverySnapshotView, DeliverySnapshotError> {
        let request = &completion.request;
        if self.delivery_snapshot.pending.as_ref() != Some(request) || !self.delivery_snapshot_live(request) {
            return Err(DeliverySnapshotError::Stale);
        }
        self.delivery_snapshot.pending = None;
        let view = completion.result?;
        self.delivery_snapshot.inventory = Some((view.request.clone(), view.models.clone()));
        Ok(view)
    }

    /// A model selection supplies a path, never the revision, mode or blob.
    pub fn begin_delivery_snapshot_model(
        &mut self, context: &str, snapshot_id: &str, path: &str,
    ) -> Result<DeliverySnapshotModelJob, DeliverySnapshotError> {
        let (snapshot, models) = self.delivery_snapshot.inventory.as_ref()
            .filter(|(pin, _)| pin.context == context && pin.id == snapshot_id && self.delivery_snapshot_live(pin))
            .ok_or(DeliverySnapshotError::Stale)?;
        let model = models.iter().find(|model| model.path == path)
            .ok_or_else(|| DeliverySnapshotError::refused(super::RefusalReason::SelectItem, "choose a model path from the pinned delivery inventory"))?;
        if self.delivery_inspection_busy() {
            return Err(DeliverySnapshotError::Busy);
        }
        let git = self.store.as_ref().ok_or_else(|| DeliverySnapshotError::incomplete("the local project is unavailable"))?.git().operation();
        let request = DeliverySnapshotModelRequest { id: format::new_id(), snapshot: snapshot.clone(), model: model.clone() };
        self.delivery_snapshot.selected = Some(request.clone());
        let flight = Arc::new(());
        self.delivery_snapshot.flight = Arc::downgrade(&flight);
        Ok(DeliverySnapshotModelJob { git, request, _flight: flight })
    }

    pub fn complete_delivery_snapshot_model(
        &mut self, completion: DeliverySnapshotModelCompletion,
    ) -> Result<DeliverySnapshotGeometry, DeliverySnapshotError> {
        let request = &completion.request;
        if self.delivery_snapshot.selected.as_ref() != Some(request) || !self.delivery_snapshot_live(&request.snapshot) {
            return Err(DeliverySnapshotError::Stale);
        }
        self.delivery_snapshot.selected = None;
        completion.result
    }

    pub fn close_delivery_snapshot(&mut self, context: &str) -> bool {
        self.snapshot.as_ref().is_some_and(|view| view.context == context) && self.delivery_snapshot.clear()
    }

    fn delivery_snapshot_live(&self, request: &DeliverySnapshotRequest) -> bool {
        self.delivery_history(&request.context, &request.generation).is_some_and(|history| {
            history.request.item == request.item && history_receipt(history, &request.commit, &request.receipt_path).is_some()
        })
    }

    /// Inspect the exact commit of a result this panel recorded from a native
    /// delivery change. The caller supplies only a commit; item, target,
    /// operation and reviewed parent come from the retained native outcome.
    pub fn begin_delivery_result(
        &mut self, context: &str, generation: &str, commit: &str,
    ) -> Result<DeliveryResultJob, DeliverySnapshotError> {
        let history = self.delivery_history(context, generation).ok_or(DeliverySnapshotError::Stale)?;
        let (item, target, tip) = (
            history.request.item.clone(), history.request.target.clone(), history.request.tip.clone(),
        );
        let pin = self.delivery_results.iter().rev().find(|pin| {
            pin.context == context && pin.generation == generation
                && pin.item == item && pin.target == target && pin.commit == commit && pin.tip == tip
        }).cloned().ok_or_else(|| {
            DeliverySnapshotError::refused(super::RefusalReason::SelectItem, "choose the recorded result of a delivery change confirmed in this displayed history")
        })?;
        if self.delivery_inspection_busy() {
            return Err(DeliverySnapshotError::Busy);
        }
        let git = self.store.as_ref()
            .ok_or_else(|| DeliverySnapshotError::incomplete("the local project is unavailable"))?.git().operation();
        let request = DeliveryResultRequest {
            id: format::new_id(), context: context.into(), generation: generation.into(),
            item: pin.item, target: pin.target, receipt_path: pin.receipt_path,
            operation: pin.operation, parent: pin.tip, commit: pin.commit,
        };
        self.delivery_snapshot.clear();
        self.delivery_result.clear();
        self.delivery_result.pending = Some(request.clone());
        let flight = Arc::new(());
        self.delivery_result.flight = Arc::downgrade(&flight);
        Ok(DeliveryResultJob { git, request, _flight: flight })
    }

    /// Observe the live checkout and displayed history before accepting the
    /// result. A discarded worker never replaces the displayed view.
    pub fn complete_delivery_result(
        &mut self, completion: DeliveryResultCompletion,
    ) -> Result<DeliveryResultView, DeliverySnapshotError> {
        let request = &completion.request;
        if self.delivery_result.pending.as_ref() != Some(request) || !self.delivery_result_live(request) {
            return Err(DeliverySnapshotError::Stale);
        }
        self.delivery_result.pending = None;
        let view = completion.result?;
        self.delivery_result.inventory = Some((view.request.clone(), view.models.clone()));
        Ok(view)
    }

    /// A model selection supplies a path; the exact result commit is retained
    /// by the panel, never accepted from the view.
    pub fn begin_delivery_result_model(
        &mut self, context: &str, result_id: &str, path: &str,
    ) -> Result<DeliveryResultModelJob, DeliverySnapshotError> {
        let (result, models) = self.delivery_result.inventory.as_ref()
            .filter(|(result, _)| result.context == context && result.id == result_id && self.delivery_result_live(result))
            .ok_or(DeliverySnapshotError::Stale)?;
        let model = models.iter().find(|model| model.path == path)
            .ok_or_else(|| DeliverySnapshotError::refused(super::RefusalReason::SelectItem, "choose a model path from the pinned result inventory"))?;
        if self.delivery_inspection_busy() {
            return Err(DeliverySnapshotError::Busy);
        }
        let git = self.store.as_ref()
            .ok_or_else(|| DeliverySnapshotError::incomplete("the local project is unavailable"))?.git().operation();
        let request = DeliveryResultModelRequest { id: format::new_id(), result: result.clone(), model: model.clone() };
        self.delivery_result.selected = Some(request.clone());
        let flight = Arc::new(());
        self.delivery_result.flight = Arc::downgrade(&flight);
        Ok(DeliveryResultModelJob { git, request, _flight: flight })
    }

    pub fn complete_delivery_result_model(
        &mut self, completion: DeliveryResultModelCompletion,
    ) -> Result<DeliveryResultGeometry, DeliverySnapshotError> {
        let request = &completion.request;
        if self.delivery_result.selected.as_ref() != Some(request) || !self.delivery_result_live(&request.result) {
            return Err(DeliverySnapshotError::Stale);
        }
        self.delivery_result.selected = None;
        completion.result
    }

    pub fn close_delivery_result(&mut self, context: &str) -> bool {
        self.snapshot.as_ref().is_some_and(|view| view.context == context) && self.delivery_result.clear()
    }

    fn delivery_inspection_busy(&self) -> bool {
        self.delivery_snapshot.flight.upgrade().is_some() || self.delivery_result.flight.upgrade().is_some()
    }

    fn delivery_result_live(&self, request: &DeliveryResultRequest) -> bool {
        self.delivery_history(&request.context, &request.generation).is_some_and(|history| {
            history.request.item == request.item && history.request.target == request.target
                && history.request.tip == request.parent
                && self.delivery_results.iter().any(|pin| pin.matches(request))
        })
    }

    /// A signed-in read-only review of an exact receipt in the displayed history.
    /// Target, tip and item are taken from that history, never from a free-form revision.
    pub fn begin_delivery_change_preview(
        &mut self, host: &Host, context: &str, generation: &str, commit: &str, receipt_path: &str,
        operation: DeliveryChange,
    ) -> Result<DeliveryChangePreviewJob, DeliveryChangeOutcome> {
        use delivery_change::refused;
        let actor = panel_definition::actor(host).map_err(|_| refused(super::RefusalReason::SignIn, "sign in to review or confirm a delivery change"))?;
        let work_actor = crate::work_items::actor::actor(host)
            .map_err(|_| refused(super::RefusalReason::SignIn, "sign in to review or confirm a delivery change"))?;
        let change = match &operation {
            DeliveryChange::Undo => super::policy::Change::UndoDelivery,
            DeliveryChange::Restore { .. } => super::policy::Change::RestoreFile,
        };
        super::policy::authorize(&work_actor, &change)
            .map_err(|refusal| refused(super::RefusalReason::PersonOnly, refusal.to_string()))?;
        let history = self.delivery_history(context, generation).ok_or(DeliveryChangeOutcome::Stale)?;
        let receipt = history_receipt(history, commit, receipt_path)
            .ok_or_else(|| refused(super::RefusalReason::SelectItem, "choose a verified receipt in the displayed local history"))?;
        let git = self.store.as_ref().ok_or_else(|| refused(super::RefusalReason::ProjectUnavailable, "the local project is unavailable"))?.git().operation();
        if self.uncertain_delivery_targets.contains(&(git.root().to_owned(), history.request.target.clone())) {
            return Err(refused(super::RefusalReason::CheckoutChanged, "a delivery change may have been recorded; inspect the local branch before trying again in a new session"));
        }
        if self.delivery_change_flight.upgrade().is_some() {
            return Err(refused(super::RefusalReason::WaitForOperation, "a delivery change preview or confirmation is already running"));
        }
        let request = delivery_change::Request {
            id: format::new_id(), context: context.into(), generation: generation.into(), actor: actor.into(),
            trailers: work_actor.trailers(),
            item: history.request.item.clone(), target: history.request.target.clone(), tip: history.request.tip.clone(),
            commit: receipt.commit.clone(), receipt_path: receipt.path.clone(),
            receipt_parent: receipt.target.clone(), receipt_undone: receipt.undone, operation,
        };
        let flight = Arc::new(());
        self.delivery_change_flight = Arc::downgrade(&flight);
        self.delivery_change_review = None;
        self.pending_delivery_preview = Some(request.clone());
        Ok(DeliveryChangePreviewJob { git, request, flight })
    }

    pub fn complete_delivery_change_preview(
        &mut self, host: &Host, completion: DeliveryChangePreviewCompletion,
    ) -> Result<DeliveryChangePreview, DeliveryChangeOutcome> {
        if self.pending_delivery_preview.as_ref() != Some(&completion.request) {
            return Err(DeliveryChangeOutcome::Stale);
        }
        self.pending_delivery_preview = None;
        self.delivery_change_live(host, &completion.request)?;
        let review = completion.result?;
        let view = review.view.clone();
        self.delivery_change_review = Some(review);
        Ok(view)
    }

    /// Explicit affirmative action. The single-use review is consumed before
    /// dispatch, and there is no path from the worker to a writeable ref.
    pub fn begin_delivery_change_confirmation(
        &mut self, host: &Host, context: &str, review_id: &str, mainline: Option<u32>, exclusive_access: bool,
    ) -> Result<DeliveryChangeConfirmJob, DeliveryChangeOutcome> {
        use delivery_change::refused;
        let review = self.delivery_change_review.as_ref().filter(|review| {
            review.view.id == review_id && review.view.request.context == context
        }).ok_or(DeliveryChangeOutcome::Stale)?;
        if let Err(error) = self.delivery_change_live(host, &review.view.request) {
            self.delivery_change_review = None;
            return Err(error);
        }
        if !exclusive_access {
            return Err(refused(super::RefusalReason::PersonOnly, "confirm exclusive editing access to the local repository"));
        }
        match (&review.view.request.operation, review.view.parents.len(), mainline) {
            (DeliveryChange::Undo, 2, Some(1)) | (DeliveryChange::Undo, 1, None) | (DeliveryChange::Restore { .. }, _, None) => {}
            (DeliveryChange::Undo, 2, _) => return Err(refused(super::RefusalReason::SelectItem, "explicitly choose parent 1, the delivery target parent")),
            _ => return Err(refused(super::RefusalReason::SelectMainline, "this operation does not accept a merge mainline")),
        }
        if self.delivery_change_flight.upgrade().is_some() {
            return Err(refused(super::RefusalReason::WaitForOperation, "a delivery change preview or confirmation is already running"));
        }
        let git = self.store.as_ref().ok_or_else(|| refused(super::RefusalReason::ProjectUnavailable, "the local project is unavailable"))?.git().operation();
        let review = self.delivery_change_review.take().expect("matched native delivery review");
        let flight = Arc::new(());
        self.delivery_change_flight = Arc::downgrade(&flight);
        self.pending_delivery_confirmation = Some(review.view.request.clone());
        Ok(DeliveryChangeConfirmJob { git, review, mainline, flight })
    }

    /// Call on the native owner after observing the live checkout and account.
    /// A confirmation is consumed whether publication succeeds, fails or is uncertain.
    pub fn complete_delivery_change_confirmation(
        &mut self, host: &Host, completion: DeliveryChangeConfirmCompletion,
    ) -> DeliveryChangeOutcome {
        match self.begin_delivery_change_publication(host, completion) {
            Ok(job) => self.complete_delivery_change_publication(job.run()),
            Err(outcome) => outcome,
        }
    }

    /// Admit the consumed delivery confirmation on the native owner, then publish on a worker.
    /// The job keeps the single delivery flight until its completion is reconciled.
    pub fn begin_delivery_change_publication(
        &mut self, host: &Host, completion: DeliveryChangeConfirmCompletion,
    ) -> Result<DeliveryChangePublicationJob, DeliveryChangeOutcome> {
        let request = completion.request;
        if self.pending_delivery_confirmation.as_ref() != Some(&request) {
            return Err(DeliveryChangeOutcome::Stale);
        }
        self.pending_delivery_confirmation = None;
        self.delivery_change_live(host, &request)?;
        let Some(store) = &self.store else {
            return Err(delivery_change::refused(super::RefusalReason::ProjectUnavailable, "the local project is unavailable"));
        };
        match completion.result {
            Ok(prepared) => Ok(DeliveryChangePublicationJob::new(
                store.git().operation(), request, prepared, completion._flight,
            )),
            Err(outcome) => Err(outcome),
        }
    }

    /// Record an admitted delivery result on the owner, even after the page left the view.
    pub fn complete_delivery_change_publication(
        &mut self, completion: DeliveryChangePublicationCompletion,
    ) -> DeliveryChangeOutcome {
        let result = completion.result;
        let request = completion.request;
        self.record_delivery_outcome(&request, &result);
        if matches!(
            result,
            DeliveryChangeOutcome::Uncertain { .. } | DeliveryChangeOutcome::RecordedNeedsRecovery { .. }
        ) {
            self.uncertain_delivery_targets.insert((completion.root, request.target));
        }
        result
    }

    /// Only a native Recorded outcome names an inspectable result commit. An
    /// Uncertain, Stale, NoChange, Limited, Conflict or Refused outcome never
    /// becomes a result view, even if it names a prepared commit.
    fn record_delivery_outcome(
        &mut self, request: &delivery_change::Request, outcome: &DeliveryChangeOutcome,
    ) {
        if let DeliveryChangeOutcome::Recorded { target, commit, .. } = outcome {
            self.retain_delivery_result(request, target, commit);
        }
    }

    fn retain_delivery_result(
        &mut self, request: &delivery_change::Request, target: &str, commit: &str,
    ) {
        let pin = RecordedDeliveryResult {
            context: request.context.clone(), generation: request.generation.clone(),
            item: request.item.clone(), target: target.into(), receipt_path: request.receipt_path.clone(),
            operation: request.operation.clone(), tip: request.tip.clone(), commit: commit.into(),
        };
        self.delivery_results.retain(|entry| {
            !(entry.context == pin.context && entry.generation == pin.generation
                && entry.item == pin.item && entry.target == pin.target)
        });
        if self.delivery_results.len() == MAX_DELIVERY_RESULTS {
            self.delivery_results.pop_front();
        }
        self.delivery_results.push_back(pin);
    }

    /// Revocation does not stop a worker already preparing unreachable objects.
    /// Its flight remains occupied until the worker and its completion are dropped.
    pub fn cancel_delivery_change(&mut self, context: &str) -> bool {
        self.snapshot.as_ref().is_some_and(|view| view.context == context) && self.clear_delivery_change()
    }

    fn clear_delivery_change(&mut self) -> bool {
        let preview = self.pending_delivery_preview.take().is_some();
        let review = self.delivery_change_review.take().is_some();
        let confirmation = self.pending_delivery_confirmation.take().is_some();
        preview || review || confirmation
    }

    /// The checked-out target of the displayed delivery history, for the owner's live guard at
    /// confirmation time (the page does not need to repeat it).
    pub fn delivery_change_target(&self, context: &str, generation: &str) -> Option<String> {
        self.delivery_history(context, generation).map(|history| history.request.target.clone())
    }

    /// A recovery finished for `root`: release only that checkout's holds, never another project's.
    pub fn clear_recovery_holds(&mut self, root: &std::path::Path) {
        self.uncertain_delivery_targets.retain(|(at, _)| at != root);
        self.uncertain_goals.retain(|(at, _)| at != root);
        self.uncertain_items.retain(|key, _| key.0.as_path() != root);
    }

    pub fn clear_delivery_recovery_hold(&mut self, root: &std::path::Path, target: &str) {
        self.uncertain_delivery_targets.remove(&(root.to_owned(), target.to_owned()));
    }

    /// Host tests: whether this checkout still holds an uncertain delivery change for `target`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn test_delivery_change_held(&self, root: &std::path::Path, target: &str) -> bool {
        self.uncertain_delivery_targets.contains(&(root.to_owned(), target.to_owned()))
    }

    /// A checkout's exact root, for keying a hold at admission time.
    fn checkout_root(&self) -> Option<PathBuf> {
        self.store.as_ref().map(|store| store.git().root().to_owned())
            .or_else(|| self.root.clone())
    }

    /// Host tests: record an uncertain goal decision for this checkout without a real Git write.
    #[cfg(any(test, feature = "test-support"))]
    pub fn test_mark_goal_uncertain(&mut self, item: &str) {
        if let Some(root) = self.checkout_root() {
            self.uncertain_goals.insert((root, item.to_owned()));
        }
    }

    /// Host tests: whether an uncertain goal decision still holds for this checkout.
    #[cfg(any(test, feature = "test-support"))]
    pub fn test_goal_held(&self, item: &str) -> bool {
        self.checkout_root().is_some_and(|root| self.uncertain_goals.contains(&(root, item.to_owned())))
    }

    /// Host tests: whether a checkout's uncertain goal decision still holds.
    #[cfg(any(test, feature = "test-support"))]
    pub fn test_goal_held_at(&self, root: &std::path::Path, item: &str) -> bool {
        self.uncertain_goals.contains(&(root.to_owned(), item.to_owned()))
    }

    fn delivery_history(&self, context: &str, generation: &str) -> Option<&HistoryView> {
        let view = self.snapshot.as_ref().filter(|view| view.context == context && view.comparison.is_none())?;
        let history = view.history.as_ref().filter(|history| history.request.generation == generation)?;
        view.detail.as_ref().filter(|detail| detail.id == history.request.item)?;
        Some(history)
    }

    fn delivery_change_live(&self, host: &Host, request: &delivery_change::Request) -> Result<(), DeliveryChangeOutcome> {
        if !panel_definition::actor(host).is_ok_and(|actor| actor == request.actor) {
            return Err(delivery_change::refused(super::RefusalReason::SignIn, "the signed-in account changed; start a new delivery review"));
        }
        let actor = crate::work_items::actor::actor(host)
            .map_err(|_| delivery_change::refused(super::RefusalReason::SignIn, "sign in to review or confirm a delivery change"))?;
        let change = match &request.operation {
            DeliveryChange::Undo => super::policy::Change::UndoDelivery,
            DeliveryChange::Restore { .. } => super::policy::Change::RestoreFile,
        };
        super::policy::authorize(&actor, &change)
            .map_err(|refusal| delivery_change::refused(super::RefusalReason::PersonOnly, refusal.to_string()))?;
        if !self.delivery_history(&request.context, &request.generation).is_some_and(|history| {
            history.request.item == request.item && history.request.target == request.target && history.request.tip == request.tip
                && history_receipt(history, &request.commit, &request.receipt_path).is_some_and(|receipt| {
                    receipt.target == request.receipt_parent && receipt.undone == request.receipt_undone
                })
        }) {
            return Err(DeliveryChangeOutcome::Stale);
        }
        Ok(())
    }

    /// Native signed-in Tickets only. Admit the selected goal's exact local tip
    /// from this checkout's snapshot. The detached job cannot publish.
    pub fn begin_goal_review(&mut self, host: &Host, context: &str, item: &str, tip: &str) -> Result<GoalReviewJob, PageError> {
        let actor = goal_actor(host).map_err(|message| PageError::refused(super::RefusalReason::SignIn, message))?;
        let detail = self.goal_detail(context, item).map_err(|message| PageError::refused(super::RefusalReason::ItemUnavailable, message))?;
        format::safe_id(item).map_err(|error| PageError::new(Situation::ProjectUnusable, error.to_string()))?;
        let reference = WorkItems::task_ref_for(item);
        if !detail.locations.iter().any(|entry| entry.reference == reference && entry.tip == tip && entry.error.is_none()) {
            return Err(PageError::refused(super::RefusalReason::CheckoutChanged, "choose the displayed canonical local goal revision"));
        }
        let root = self.checkout_root().ok_or_else(|| PageError::refused(super::RefusalReason::ProjectUnavailable, "the local project is unavailable"))?;
        if self.uncertain_goals.contains(&(root, item.to_owned())) {
            return Err(PageError::interrupted("a goal confirmation may have been recorded; inspect local history before starting a new review"));
        }
        if self.pending_goal.is_some() || self.pending_goal_confirmation.is_some()
            || self.goal_publication_flight.upgrade().is_some()
        {
            return Err(PageError::refused(super::RefusalReason::WaitForOperation, "a goal review or confirmation is already running"));
        }
        let git = self.store.as_ref().ok_or_else(|| PageError::refused(super::RefusalReason::ProjectUnavailable, "the local project is unavailable"))?.git();
        let request = panel_goal::Request {
            id: format::new_id(), context: context.into(), item: item.into(), tip: tip.into(),
            actor: actor.label(), trailers: actor.trailers(),
        };
        let job = GoalReviewJob::new(git, request.clone());
        self.goal_review = None;
        self.pending_goal = Some(request);
        Ok(job)
    }

    /// Observe the live checkout and account at completion, never the worker's
    /// captured account. Only a displayed native review can later be confirmed.
    pub fn complete_goal_review(&mut self, host: &Host, completion: GoalReviewCompletion) -> Result<GoalReviewView, PageError> {
        if self.pending_goal.as_ref() != Some(&completion.request) {
            return Err(PageError::refused(super::RefusalReason::CheckoutChanged, "the goal review is no longer pending"));
        }
        let request = self.pending_goal.take().expect("matched pending goal review");
        let detail = self.goal_detail(&request.context, &request.item).map_err(|message| PageError::refused(super::RefusalReason::ItemUnavailable, message))?;
        let reference = WorkItems::task_ref_for(&request.item);
        if goal_actor(host).map_err(|message| PageError::refused(super::RefusalReason::SignIn, message))?.label() != request.actor
            || !detail.locations.iter().any(|entry| entry.reference == reference && entry.tip == request.tip)
        {
            return Err(PageError::refused(super::RefusalReason::CheckoutChanged, "the signed-in account or displayed goal changed; start a new review"));
        }
        let review = completion.result?;
        let view = review.view.clone();
        self.goal_review = Some(review);
        Ok(view)
    }

    /// Start the explicit affirmative action and consume the shown review before
    /// dispatch. The worker prepares evidence but has no publication authority.
    #[allow(clippy::result_large_err)]
    pub fn begin_goal_confirmation(&mut self, host: &Host, context: &str, review_id: &str, item: &str, tip: &str, tree: &str) -> Result<GoalConfirmJob, GoalPublication> {
        use panel_goal::refused;
        if self.goal_publication_flight.upgrade().is_some() {
            return Err(refused(super::RefusalReason::WaitForOperation, "an admitted goal publication is still running"));
        }
        self.goal_detail(context, item).map_err(|message| refused(super::RefusalReason::ItemUnavailable, message))?;
        if !self.goal_review.as_ref().is_some_and(|review| {
            let shown = &review.view;
            shown.id == review_id && shown.context == context && shown.item == item
        }) {
            return Err(refused(super::RefusalReason::CheckoutChanged, "no matching native goal review is open"));
        }
        let review = self.goal_review.take().expect("matched goal review");
        if review.view.tip != tip || review.view.tree != tree {
            return Err(GoalPublication::Stale);
        }
        let actor = match goal_actor(host) {
            Ok(actor) if actor.label() == review.view.actor => actor,
            _ => return Err(refused(super::RefusalReason::SignIn, "the signed-in account changed; start a new goal review")),
        };
        if !review.view.can_confirm {
            return Err(refused(super::RefusalReason::NotReady, "the reviewed goal does not have a supported passing check"));
        }
        super::policy::authorize(&actor, &super::policy::Change::NativeGoalClosure)
            .map_err(|refusal| refused(super::RefusalReason::PersonOnly, refusal.to_string()))?;
        let store = self.store.as_ref().ok_or_else(|| refused(super::RefusalReason::ProjectUnavailable, "the local project is unavailable"))?;
        let request = panel_goal::Request {
            id: review.view.id.clone(), context: context.into(), item: item.into(),
            tip: tip.into(), actor: actor.label(),
            trailers: actor.trailers(),
        };
        let job = GoalConfirmJob::new(store.git(), request.clone(), review);
        self.pending_goal_confirmation = Some(request);
        Ok(job)
    }

    /// Call on the native owner after observing the live checkout and account.
    /// The matching completion can publish once. Refresh the view separately
    /// after a receipt; discovery is not part of the guarded publication phase.
    pub fn complete_goal_confirmation(&mut self, host: &Host, completion: GoalConfirmCompletion) -> GoalPublication {
        self.complete_goal_confirmation_with(host, completion, panel_goal::publish)
    }

    fn complete_goal_confirmation_with(
        &mut self, host: &Host, completion: GoalConfirmCompletion,
        publish: impl FnOnce(&Git, panel_goal::PreparedClosure) -> GoalPublication,
    ) -> GoalPublication {
        match self.take_goal_publication(host, completion) {
            Ok((request, prepared, git)) => {
                let result = publish(&git, prepared);
                if matches!(result, GoalPublication::Uncertain { .. }) {
                    self.uncertain_goals.insert((git.root().to_owned(), request.item));
                }
                result
            }
            Err(result) => result,
        }
    }

    /// Admit the consumed human decision on the native owner, then let a worker publish. The
    /// returned job holds the single publication slot until its completion is reconciled.
    #[allow(clippy::result_large_err)]
    pub fn begin_goal_publication(
        &mut self, host: &Host, completion: GoalConfirmCompletion,
    ) -> Result<GoalPublicationJob, GoalPublication> {
        let (request, prepared, git) = self.take_goal_publication(host, completion)?;
        let flight = Arc::new(());
        self.goal_publication_flight = Arc::downgrade(&flight);
        Ok(GoalPublicationJob::new(git, request, prepared, flight))
    }

    /// Record an admitted publication's result on the owner. It is reconciled even when the page
    /// has left the view; an uncertain result keeps its propose-and-recover hold.
    pub fn complete_goal_publication(&mut self, completion: GoalPublicationCompletion) -> GoalPublication {
        let result = completion.result;
        if matches!(result, GoalPublication::Uncertain { .. }) {
            self.uncertain_goals.insert((completion.root, completion.request.item));
        }
        result
    }

    /// The owner-side live checkout and account gate shared by the synchronous test path and the
    /// worker admission. It consumes the matching pending confirmation exactly once.
    #[allow(clippy::result_large_err)]
    fn take_goal_publication(
        &mut self, host: &Host, completion: GoalConfirmCompletion,
    ) -> Result<(panel_goal::Request, panel_goal::PreparedClosure, Git), GoalPublication> {
        use panel_goal::refused;
        if self.pending_goal_confirmation.as_ref() != Some(&completion.request) {
            return Err(refused(super::RefusalReason::CheckoutChanged, "the goal confirmation is no longer pending"));
        }
        let request = self.pending_goal_confirmation.take().expect("matched pending goal confirmation");
        let detail = match self.goal_detail(&request.context, &request.item) {
            Ok(detail) => detail,
            Err(error) => return Err(refused(super::RefusalReason::ItemUnavailable, error)),
        };
        let reference = WorkItems::task_ref_for(&request.item);
        if !detail.locations.iter().any(|location| location.reference == reference && location.tip == request.tip) {
            return Err(GoalPublication::Stale);
        }
        if !goal_actor(host).is_ok_and(|actor| request.actor == actor.label()) {
            return Err(refused(super::RefusalReason::SignIn, "the signed-in account changed; start a new goal review"));
        }
        let Some(store) = &self.store else { return Err(refused(super::RefusalReason::ProjectUnavailable, "the local project is unavailable")) };
        match completion.prepared {
            Ok(prepared) => Ok((request, prepared, store.git().operation())),
            Err(result) => Err(result),
        }
    }

    /// Revoke pending review or confirmation authority. A worker already
    /// preparing a confirmation may leave unreachable Git objects, never refs.
    pub fn cancel_goal_review(&mut self, context: &str) -> bool {
        if self.snapshot.as_ref().is_none_or(|view| view.context != context) { return false }
        self.clear_goal_review()
    }

    fn clear_goal_review(&mut self) -> bool {
        let review = self.goal_review.take().is_some();
        let confirmation = self.pending_goal_confirmation.take().is_some();
        self.pending_goal.take().is_some() || review || confirmation
    }

    pub fn shows_goal_version(&self, context: &str, item: &str, tip: &str) -> bool {
        self.goal_detail(context, item).is_ok_and(|detail| {
            detail.edit_target.as_ref().is_some_and(|pin| pin.tip == tip)
        })
    }

    fn goal_detail(&self, context: &str, item: &str) -> Result<&Detail, String> {
        self.snapshot.as_ref().filter(|view| view.context == context && view.comparison.is_none())
            .and_then(|view| view.detail.as_ref()).filter(|detail| detail.id == item)
            .filter(|detail| detail.error.is_none() && detail.definition.as_ref().is_some_and(|definition| definition.kind == "goal"))
            .ok_or_else(|| "open the local goal in this checkout without a comparison or competing definition".into())
    }

    /// Native signed-in Tickets only. Propose a contribution copy for the selected item. Nothing
    /// is written; the worker reads Git and the filesystem. `directory` is the folder the page
    /// typed (or empty/`None` for the proposed default), and the plan validates exactly that.
    pub fn begin_contribution_plan(
        &mut self,
        host: &Host,
        context: &str,
        item: &str,
        label: &str,
        directory: Option<&str>,
        request: &str,
    ) -> Result<ContributionPlanJob, PageError> {
        contribution_actor(host).map_err(|message| PageError::refused(super::RefusalReason::SignIn, message))?;
        contribution_request_id(request).map_err(|message| PageError::refused(super::RefusalReason::InvalidInput, message))?;
        format::safe_id(item).map_err(|error| PageError::refused(super::RefusalReason::ItemUnavailable, error.to_string()))?;
        let detail = self.contribution_detail(context, item).map_err(|message| PageError::refused(super::RefusalReason::ItemNoLongerListed, message))?;
        let reference = WorkItems::task_ref_for(item);
        if !detail.locations.iter().any(|location| {
            location.reference == reference && location.error.is_none()
        }) {
            return Err(PageError::refused(super::RefusalReason::ItemUnavailable, "choose an item with a readable local task branch"));
        }
        if self.pending_contribution_plan.is_some() || self.pending_contribution_start.is_some() {
            return Err(PageError::refused(super::RefusalReason::WaitForOperation, "a contribution is already being planned or started"));
        }
        let label = contribution_default_label(host, label).map_err(|message| PageError::refused(super::RefusalReason::SignIn, message))?;
        let directory = directory.map(str::trim).filter(|path| !path.is_empty()).map(PathBuf::from);
        let git = self.store.as_ref().ok_or_else(|| PageError::refused(super::RefusalReason::ProjectUnavailable, "the local project is unavailable"))?.git().operation().exact_local_objects();
        let request = ContributionPlanRequest {
            request: request.into(),
            context: context.into(),
            item: item.into(),
            label,
            directory,
        };
        self.pending_contribution_plan = Some(request.clone());
        Ok(ContributionPlanJob::new(git, request))
    }

    /// Accept a plan only while the same item and checkout are current.
    pub fn complete_contribution_plan(
        &mut self,
        completion: contribution::ContributionPlanCompletion,
    ) -> ContributionPlanOutcome {
        if self.pending_contribution_plan.as_ref() != Some(&completion.request) {
            return ContributionPlanOutcome::Stale;
        }
        self.pending_contribution_plan = None;
        if self.contribution_detail(&completion.request.context, &completion.request.item).is_err() {
            return ContributionPlanOutcome::Stale;
        }
        match completion.result {
            Ok(plan) => ContributionPlanOutcome::Ready(plan),
            Err(ContributionError::Stale(_)) => ContributionPlanOutcome::Stale,
            Err(error) => ContributionPlanOutcome::Refused {
                identity: error.is_identity(),
                error: PageError::of_contribution_read(&error),
            },
        }
    }

    /// Start a contribution from the copy the person saw. The worker writes the branch and the
    /// worktree; the native owner accepts the result only while the displayed task tip is current.
    #[allow(clippy::too_many_arguments)]
    pub fn begin_contribution_start(
        &mut self,
        host: &Host,
        context: &str,
        item: &str,
        label: &str,
        directory: &str,
        task_tip: &str,
        request: &str,
    ) -> Result<ContributionStartJob, PageError> {
        contribution_actor(host).map_err(|message| PageError::refused(super::RefusalReason::SignIn, message))?;
        let actor = crate::work_items::actor::actor(host)
            .map_err(|_| PageError::refused(super::RefusalReason::SignIn, "sign in to start a contribution"))?;
        contribution_request_id(request).map_err(|message| PageError::refused(super::RefusalReason::InvalidInput, message))?;
        format::safe_id(item).map_err(|error| PageError::refused(super::RefusalReason::ItemUnavailable, error.to_string()))?;
        let detail = self.contribution_detail(context, item).map_err(|message| PageError::refused(super::RefusalReason::ItemNoLongerListed, message))?;
        let reference = WorkItems::task_ref_for(item);
        if !detail.locations.iter().any(|location| {
            location.reference == reference
                && location.tip == task_tip
                && location.error.is_none()
        }) {
            return Err(PageError::refused(super::RefusalReason::CheckoutChanged, "the Work Item task branch changed; refresh Tickets before starting a contribution"));
        }
        if directory.is_empty() {
            return Err(PageError::refused(super::RefusalReason::Folder, "choose a folder for the contribution"));
        }
        if self.pending_contribution_plan.is_some() || self.pending_contribution_start.is_some() {
            return Err(PageError::refused(super::RefusalReason::WaitForOperation, "a contribution is already being planned or started"));
        }
        let label = contribution_default_label(host, label).map_err(|message| PageError::refused(super::RefusalReason::SignIn, message))?;
        super::policy::authorize(
            &actor,
            &super::policy::Change::StartContribution { label: &label },
        )
        .map_err(|refusal| PageError::refused(super::RefusalReason::ContributionLabel, refusal.to_string()))?;
        let git = self.store.as_ref().ok_or_else(|| PageError::refused(super::RefusalReason::ProjectUnavailable, "the local project is unavailable"))?.git().operation();
        let request = ContributionStartRequest {
            request: request.into(),
            context: context.into(),
            item: item.into(),
            label,
            directory: directory.into(),
            task_tip: task_tip.into(),
            actor,
        };
        self.pending_contribution_start = Some(request.clone());
        Ok(ContributionStartJob::new(git, request))
    }

    /// Observe the live checkout and account before accepting a start receipt.
    pub fn complete_contribution_start(
        &mut self,
        completion: contribution::ContributionStartCompletion,
    ) -> ContributionStartOutcome {
        if self.pending_contribution_start.as_ref() != Some(&completion.request) {
            return ContributionStartOutcome::Stale;
        }
        self.pending_contribution_start = None;
        let request = &completion.request;
        if self.contribution_detail(&request.context, &request.item).is_err() {
            return ContributionStartOutcome::Stale;
        }
        match completion.result {
            Ok(started) => {
                self.started_contribution = Some(StartedContribution {
                    context: request.context.clone(),
                    item: request.item.clone(),
                    request: request.request.clone(),
                    started: started.clone(),
                });
                ContributionStartOutcome::Started { request: request.request.clone(), started }
            }
            Err(ContributionError::Stale(_)) => ContributionStartOutcome::Stale,
            Err(error) => ContributionStartOutcome::Refused {
                identity: error.is_identity(),
                error: PageError::of_contribution(&error),
            },
        }
    }

    /// The exact design a just-started contribution may open. The page names a request, never a
    /// path.
    pub fn contribution_design(
        &self,
        context: &str,
        item: &str,
        request: &str,
    ) -> Result<ContributionStarted, String> {
        self.started_contribution.as_ref().filter(|started| {
            started.context == context && started.item == item && started.request == request
        }).map(|started| started.started.clone())
            .ok_or_else(|| "the contribution result is no longer current; start again".into())
    }

    /// The exact checkout a listed contribution row may open. The page names a branch, never a
    /// path: the branch must be a current row and Git must register a worktree for it whose
    /// folder and design are real.
    pub fn contribution_copy(
        &self,
        context: &str,
        item: &str,
        reference: &str,
    ) -> Result<ContributionCopy, String> {
        let detail = self.contribution_detail(context, item)?;
        if detail.contributions_pending {
            return Err("the contribution list is still being read; try again shortly".into());
        }
        if !detail.contributions.iter().any(|row| row.reference == reference) {
            return Err("choose a listed contribution to open".into());
        }
        let prefix = format!("refs/heads/work/{item}/");
        let Some(uuid) = reference.strip_prefix(&prefix) else {
            return Err("the contribution branch is not one Work Item contribution".into());
        };
        if !contribution_uuid(uuid) {
            return Err("the contribution branch is not one Work Item contribution".into());
        }
        let task = WorkItems::task_ref_for(item);
        let tip = detail.locations.iter()
            .find(|location| location.reference == task && location.error.is_none())
            .map(|location| location.tip.clone())
            .ok_or("the Work Item has no readable local task branch")?;
        let store = self.store.as_ref().ok_or("the local project is unavailable")?;
        contribution::registered_copy(store.git(), reference, &tip)
            .ok_or_else(|| "the contribution copy is not available on disk; refresh Tickets".into())
    }

    /// A refresh revokes a pending plan but keeps a started result: its exact branch and design
    /// stay openable until the checkout changes.
    pub fn cancel_contribution_plan(&mut self, context: &str) -> bool {
        if self.snapshot.as_ref().is_none_or(|view| view.context != context) {
            return false;
        }
        self.pending_contribution_plan = None;
        true
    }

    /// Drop a pending or displayed contribution result when its checkout or page is revoked.
    pub fn cancel_contribution(&mut self, context: &str) -> bool {
        if self.snapshot.as_ref().is_none_or(|view| view.context != context) {
            return false;
        }
        self.pending_contribution_plan = None;
        self.pending_contribution_start = None;
        self.started_contribution = None;
        true
    }

    fn contribution_detail(&self, context: &str, item: &str) -> Result<&Detail, String> {
        self.snapshot.as_ref().filter(|view| view.context == context && view.comparison.is_none())
            .and_then(|view| view.detail.as_ref())
            .filter(|detail| detail.id == item && detail.error.is_none() && detail.definition.is_some())
            .ok_or_else(|| "open a readable local Work Item before starting a contribution".into())
    }

    /// Begin the picker separately so the panel thread does not enumerate refs.
    pub fn begin_history_targets(&mut self, context: &str, item: &str) -> Result<HistoryTargetsJob, String> {
        let git = self.store.as_ref().ok_or("the local project is unavailable")?.git();
        let view = self.snapshot.as_mut().filter(|view| view.context == context).ok_or("the checkout changed")?;
        let detail = view.detail.as_mut().filter(|detail| detail.id == item).ok_or("the selected Work Item changed")?;
        self.history_generation = self.history_generation.checked_add(1).ok_or("history request generations exhausted")?;
        let request = HistoryTargetsRequest { context: context.into(), generation: self.history_generation.to_string(), item: item.into() };
        detail.history_targets = HistoryTargets::Pending { request: request.clone() };
        view.history = None;
        let job = HistoryTargetsJob { git: git.operation(), request };
        self.delivery_snapshot.clear();
        self.delivery_result.clear();
        self.clear_delivery_change();
        Ok(job)
    }

    /// Observe the live checkout before accepting picker or scan results.
    pub fn complete_history_targets(&mut self, completion: HistoryTargetsCompletion) -> bool {
        let Some(detail) = self.snapshot.as_mut().filter(|view| view.context == completion.request.context)
            .and_then(|view| view.detail.as_mut()).filter(|detail| detail.id == completion.request.item) else {
            return false;
        };
        if !matches!(&detail.history_targets, HistoryTargets::Pending { request } if *request == completion.request) {
            return false;
        }
        detail.history_targets = completion.targets;
        true
    }

    /// Admit only the exact selected item, direct ref and full tip shown in the
    /// snapshot. This performs no Git calls and needs no account or write access.
    pub fn begin_history(&mut self, context: &str, item: &str, target: &str, tip: &str) -> Result<HistoryJob, String> {
        let git = self.store.as_ref().ok_or("the local project is unavailable")?.git();
        let view = self.snapshot.as_mut().filter(|view| view.context == context).ok_or("the checkout changed")?;
        let detail = view.detail.as_ref().filter(|detail| detail.id == item).ok_or("the selected Work Item changed")?;
        let HistoryTargets::Ready { branches } = &detail.history_targets else {
            return Err("load the local history branch choices first".into());
        };
        let pin = branches.iter().find(|branch| branch.reference == target && branch.tip == tip)
            .ok_or("choose a listed local history branch and its displayed tip")?;
        self.history_generation = self.history_generation.checked_add(1).ok_or("history request generations exhausted")?;
        let request = HistoryRequest {
            context: context.into(), generation: self.history_generation.to_string(), item: item.into(),
            target: pin.reference.clone(), tip: pin.tip.clone(),
        };
        view.history = Some(HistoryView { request: request.clone(), state: HistoryState::Pending });
        let job = HistoryJob { git: git.operation(), request };
        self.delivery_snapshot.clear();
        self.delivery_result.clear();
        self.clear_delivery_change();
        Ok(job)
    }

    /// The caller observes the live checkout immediately before delivery. This
    /// gate performs no Git I/O and discards late or already-consumed results.
    pub fn complete_history(&mut self, completion: HistoryCompletion) -> bool {
        let Some(view) = self.snapshot.as_mut().filter(|view| view.context == completion.request.context
            && view.detail.as_ref().is_some_and(|detail| detail.id == completion.request.item)) else {
            return false;
        };
        let Some(history) = view.history.as_mut().filter(|history| history.request == completion.request
            && matches!(history.state, HistoryState::Pending)) else {
            return false;
        };
        history.state = completion.state;
        true
    }

    /// Close just the read-only history view. No comparison or editor is changed.
    pub fn close_history(&mut self, context: &str) -> bool {
        let Some(view) = self.snapshot.as_mut().filter(|view| view.context == context) else {
            return false;
        };
        let mut closed = view.history.take().is_some();
        if let Some(detail) = view.detail.as_mut() {
            closed |= !matches!(std::mem::replace(&mut detail.history_targets, HistoryTargets::Idle), HistoryTargets::Idle);
        }
        closed |= self.delivery_snapshot.clear();
        closed |= self.delivery_result.clear();
        self.clear_delivery_change() || closed
    }

    /// Create a private writable copy of one pinned stage for the native editor.
    pub fn begin_third_edit(&mut self, host: &Host, context: &str, id: &str, path: &str, stage: u8) -> Result<PathBuf, String> {
        let actor = comparison_account(host)?;
        let pin = self.comparison_preview_job(context, id, path, stage)?;
        let root = self.root.clone().ok_or("the project closed")?;
        self.active_comparison(context, id)?.begin_third_edit(&root, pin, actor)
    }

    /// Per-launch preferences and recovery, outside the single-file worktree.
    pub fn third_editor_storage(&mut self, context: &str, id: &str) -> Result<PathBuf, String> {
        let root = self.root.clone().ok_or("the project closed")?;
        self.active_comparison(context, id)?.third_editor_storage(&root)
    }

    /// Reopen the saved copy after the native editor process has stopped.
    pub fn accept_third_edit(&mut self, host: &Host, context: &str, id: &str) -> Result<(), String> {
        let actor = comparison_account(host)?;
        let root = self.root.clone().ok_or("the project closed")?;
        self.active_comparison(context, id)?.accept_third_edit(&root, actor)
    }

    /// Dispose of an owned scratch after the native editor process has stopped.
    pub fn cancel_third_edit(&mut self, context: &str, id: &str) -> Result<(), String> {
        let root = self.root.clone().ok_or("the project closed")?;
        self.active_comparison(context, id)?.cancel_third_edit(&root)
    }

    /// Read the exact comparison stage and compute a detached preview scene.
    pub fn comparison_geometry(&self, context: &str, id: &str, path: &str, stage: u8) -> Result<ComparisonGeometry, String> {
        self.comparison_preview_job(context, id, path, stage)?.geometry()
    }

    fn comparison_preview_job(&self, context: &str, id: &str, path: &str, stage: u8) -> Result<ComparisonPreviewJob, String> {
        let store = self.store.as_ref().ok_or("the local project is unavailable")?;
        let comparison = self.snapshot.as_ref().filter(|view| view.context == context)
            .and_then(|view| view.comparison.as_ref()).filter(|comparison| comparison.id == id)
            .ok_or("the comparison is no longer open in this checkout")?;
        comparison.preview_job(store, path, stage)
    }

    /// Bind one request to this comparison. Rendering runs outside the panel.
    pub fn begin_preview(&mut self, context: &str, id: &str, path: &str, stage: u8) -> Result<ComparisonPreviewJob, String> {
        if self.active_comparison(context, id)?.preview_pending {
            return Err("a geometry preview is already running".into());
        }
        let job = self.comparison_preview_job(context, id, path, stage)?;
        let comparison = self.active_comparison(context, id)?;
        comparison.preview = None;
        comparison.preview_error = None;
        comparison.preview_pending = true;
        Ok(job)
    }

    /// Ignore completions after cancel or a checkout switch.
    pub fn complete_preview(&mut self, context: &str, id: &str, result: Result<ComparisonPicture, String>) -> Result<(), String> {
        let comparison = self.active_comparison(context, id)?;
        if !comparison.preview_pending {
            return Err("there is no outstanding preview in this comparison".into());
        }
        comparison.preview_pending = false;
        match result {
            Ok(picture) => comparison.preview = Some(picture),
            Err(error) => comparison.preview_error = Some(PageError::new(Situation::Unknown, error)),
        }
        Ok(())
    }

    pub fn start_comparison(&mut self, host: &Host, context: &str, source: &str, tip: &str) -> Result<(), PageError> {
        comparison_authorized(host).map_err(|message| PageError::refused(super::RefusalReason::SignIn, message))?;
        let store = self.store.as_ref().ok_or_else(|| PageError::refused(super::RefusalReason::ProjectUnavailable, "the local project is unavailable"))?;
        let view = self.snapshot.as_mut().filter(|view| view.context == context).ok_or_else(|| PageError::refused(super::RefusalReason::CheckoutChanged, "the checkout changed"))?;
        if view.comparison.is_some() {
            return Err(PageError::refused(super::RefusalReason::CloseComparison, "close the open comparison first"));
        }
        let detail = view.detail.as_ref().filter(|detail| detail.definition.is_some()).ok_or_else(|| PageError::refused(super::RefusalReason::SelectItem, "open a local Work Item first"))?;
        if detail.contributions_pending {
            return Err(PageError::refused(
                super::RefusalReason::NotReady,
                "the contribution list is still being read; choose it after the refresh finishes",
            ));
        }
        let branch = detail.contributions.iter().find(|branch| branch.reference == source && branch.tip == tip)
            .ok_or_else(|| PageError::refused(super::RefusalReason::SelectItem, "choose a listed local contribution"))?;
        let branch = Branch { reference: branch.reference.clone(), tip: branch.tip.clone() };
        let task = format!("refs/heads/task/{}", detail.id);
        let target = detail.locations.iter().find(|loc| loc.reference == task).ok_or_else(|| PageError::refused(super::RefusalReason::ItemUnavailable, "the item has no local branch"))?;
        let comparison = Comparison::start(store, &detail.id, &branch, (&task, &target.tip), false)
            .map_err(|error| PageError::of_integration_read(&error))?;
        view.comparison_error = None;
        view.comparison_identity = false;
        view.comparison = Some(comparison);
        self.delivery_snapshot.clear();
        self.delivery_result.clear();
        self.clear_delivery_change();
        Ok(())
    }

    /// Reopen or abandon the exact private checkpoint listed for the selected item.
    /// A destination-bound checkpoint is inspection-only for a goal. An Abandon is pinned to
    /// the saved state this page listed, so a stale page cannot discard another window's edit.
    pub fn open_saved_comparison(&mut self, host: &Host, context: &str, id: &str, abandon: bool) -> Result<(), PageError> {
        comparison_authorized(host).map_err(|message| PageError::refused(super::RefusalReason::SignIn, message))?;
        let unavailable = || PageError::refused(super::RefusalReason::ItemUnavailable, "choose a saved comparison for the current item");
        let store = self.store.as_ref().ok_or_else(unavailable)?;
        let view = self.snapshot.as_mut().filter(|view| view.context == context && view.comparison.is_none()).ok_or_else(unavailable)?;
        let detail = view.detail.as_mut().filter(|detail| detail.definition.is_some() && !detail.contributions_pending)
            .ok_or_else(unavailable)?;
        let record = detail.integrations.iter().find(|record| record.id == id).ok_or_else(unavailable)?;
        if abandon {
            let stale = || PageError::refused(super::RefusalReason::CheckoutChanged,
                "this saved comparison changed in another window; refresh and choose it again");
            let current = super::integrate::Integration::pending(store.git(), &detail.id)
                .map_err(|error| PageError::of_integration_read(&error))?
                .into_iter().find(|current| current.id == id).ok_or_else(stale)?;
            if current.snapshot != record.snapshot {
                return Err(stale());
            }
            super::integrate::Integration::abandon(store.root(), &detail.id, record)
                .map_err(|error| PageError::of_integration_read(&error))?;
            detail.integrations.retain(|record| record.id != id);
        } else {
            let branch = Branch { reference: record.source.clone(), tip: record.source_tip.clone() };
            let formal = record.target != WorkItems::task_ref_for(&detail.id);
            let mut comparison = Comparison::open(store, &detail.id, &branch,
                (&record.target, &record.target_tip), formal, Some(id.into()))
                .map_err(|error| PageError::of_integration_read(&error))?;
            if formal && detail.definition.as_ref().is_some_and(|item| item.kind == "goal") {
                comparison.make_read_only();
            }
            view.comparison = Some(comparison);
        }
        view.comparison_error = None;
        view.comparison_identity = false;
        self.delivery_snapshot.clear();
        self.delivery_result.clear();
        self.clear_delivery_change();
        Ok(())
    }

    /// Pull the currently pinned destination into the goal's own task branch.
    pub fn start_goal_update(&mut self, host: &Host, context: &str, source: &str, tip: &str) -> Result<(), PageError> {
        comparison_authorized(host).map_err(|message| PageError::refused(super::RefusalReason::SignIn, message))?;
        let unavailable = || PageError::refused(super::RefusalReason::ItemUnavailable, "open a goal with a current destination");
        let store = self.store.as_ref().ok_or_else(unavailable)?;
        let detail = self.snapshot.as_ref().filter(|view| view.context == context && view.comparison.is_none())
            .and_then(|view| view.detail.as_ref()).ok_or_else(unavailable)?;
        let pin = detail.edit_target.as_ref().ok_or_else(unavailable)?;
        let definition = detail.definition.as_ref().filter(|item| item.kind == "goal").ok_or_else(unavailable)?;
        let bytes = store.git().blob(&pin.tip, &Item::path(&definition.id)).map_err(|error| PageError::of_git_read(&error))?
            .ok_or_else(unavailable)?;
        let spec = super::kinds::goal(&bytes).map_err(|_| unavailable())?;
        if !is_panel_destination(source) || spec.delivery_target.as_deref() != Some(source) {
            return Err(unavailable());
        }
        let branch = Branch { reference: source.into(), tip: tip.into() };
        let comparison = Comparison::start(store, &detail.id, &branch, (&pin.reference, &pin.tip), false)
            .map_err(|error| PageError::of_integration_read(&error))?;
        let view = self.snapshot.as_mut().expect("comparison page remains open");
        view.comparison = Some(comparison);
        view.comparison_error = None;
        view.comparison_identity = false;
        self.delivery_snapshot.clear();
        self.delivery_result.clear();
        self.clear_delivery_change();
        Ok(())
    }
    /// Start a distinct review from the owning task into a listed local destination.
    pub fn start_delivery(&mut self, host: &Host, context: &str, target: &str, expected: &str) -> Result<(), PageError> {
        comparison_authorized(host).map_err(|message| PageError::refused(super::RefusalReason::SignIn, message))?;
        let store = self.store.as_ref().ok_or_else(|| PageError::refused(super::RefusalReason::ProjectUnavailable, "the local project is unavailable"))?;
        let view = self.snapshot.as_ref().filter(|view| view.context == context).ok_or_else(|| PageError::refused(super::RefusalReason::CheckoutChanged, "the checkout changed"))?;
        if view.comparison.is_some() {
            return Err(PageError::refused(super::RefusalReason::CloseComparison, "close the open comparison first"));
        }
        let detail = view.detail.as_ref().filter(|detail| detail.definition.is_some()).ok_or_else(|| PageError::refused(super::RefusalReason::SelectItem, "open a local Work Item first"))?;
        let destination = detail.delivery_targets.iter().find(|branch| branch.reference == target && branch.tip == expected)
            .ok_or_else(|| PageError::refused(super::RefusalReason::SelectItem, "choose a listed local delivery branch"))?;
        self.require_delivery_target_unheld(target)?;
        action::require_no_publication_archive(store.git(), target).map_err(|error| PageError::of_action_read(&error))?;
        let task = format!("refs/heads/task/{}", detail.id);
        let source = detail.locations.iter().find(|location| location.reference == task)
            .ok_or_else(|| PageError::refused(super::RefusalReason::ItemUnavailable, "the item has no local task branch"))?;
        let branch = Branch { reference: task, tip: source.tip.clone() };
        let comparison = Comparison::start(store, &detail.id, &branch, (&destination.reference, &destination.tip), true)
            .map_err(|error| PageError::of_integration_read(&error))?;
        let view = self.snapshot.as_mut().expect("the delivery snapshot is still present");
        view.comparison_error = None;
        view.comparison_identity = false;
        view.comparison = Some(comparison);
        self.delivery_snapshot.clear();
        self.delivery_result.clear();
        self.clear_delivery_change();
        Ok(())
    }

    pub fn choose_comparison(&mut self, host: &Host, context: &str, id: &str, path: &str, choice: &str) -> Result<(), PageError> {
        comparison_authorized(host).map_err(|message| PageError::refused(super::RefusalReason::SignIn, message))?;
        let root = self.root.clone().ok_or_else(|| PageError::refused(super::RefusalReason::ProjectUnavailable, "the project closed"))?;
        self.active_comparison(context, id)
            .map_err(|message| PageError::refused(super::RefusalReason::ComparisonClosed, message))?
            .choose(&root, path, choice)
            .map_err(|error| PageError::of_integration_read(&error))
    }

    pub fn prepare_comparison(&mut self, host: &Host, context: &str, id: &str) -> Result<(), String> {
        self.prepare_comparison_failure(host, context, id).map_err(|failure| failure.error.details().to_string())
    }

    /// The typed form the native page uses: a missing identity is marked, never parsed from text.
    pub fn prepare_comparison_failure(&mut self, host: &Host, context: &str, id: &str) -> Result<(), ComparisonFailure> {
        let actor = comparison_actor(host).map_err(|message| ComparisonFailure::message(super::RefusalReason::SignIn, message))?;
        super::policy::authorize(&actor, &super::policy::Change::Integrate)
            .map_err(|refusal| ComparisonFailure::message(super::RefusalReason::PersonOnly, refusal.to_string()))?;
        let root = self.root.clone().ok_or_else(|| ComparisonFailure::message(super::RefusalReason::ProjectUnavailable, "the project closed"))?;
        self.active_comparison(context, id).map_err(|message| ComparisonFailure::from_string(super::RefusalReason::ComparisonClosed, message))?
            .prepare(&root, &actor).map_err(ComparisonFailure::from_integration_read)
    }

    /// Explicit approval from the signed-in native Tickets surface.
    pub fn confirm_delivery(&mut self, host: &Host, context: &str, id: &str, target_tip: &str, tree: &str) -> Result<(), String> {
        self.confirm_delivery_failure(host, context, id, target_tip, tree).map_err(|failure| failure.error.details().to_string())
    }

    pub fn confirm_delivery_failure(&mut self, host: &Host, context: &str, id: &str, target_tip: &str, tree: &str) -> Result<(), ComparisonFailure> {
        self.confirm_delivery_outcome(host, context, id, target_tip, tree).map(|_| ())
    }

    pub fn confirm_delivery_outcome(&mut self, host: &Host, context: &str, id: &str, target_tip: &str, tree: &str) -> Result<ComparisonDeliveryOutcome, ComparisonFailure> {
        let actor = comparison_actor(host).map_err(|message| ComparisonFailure::message(super::RefusalReason::SignIn, message))?;
        super::policy::authorize(&actor, &super::policy::Change::NativeDeliveryConfirm)
            .map_err(|refusal| ComparisonFailure::message(super::RefusalReason::PersonOnly, refusal.to_string()))?;
        let root = self.root.clone().ok_or_else(|| ComparisonFailure::message(super::RefusalReason::ProjectUnavailable, "the project closed"))?;
        if self.comparison_matches(context, Some(id))
            && let Some(comparison) = self.snapshot.as_ref().and_then(|view| view.comparison.as_ref())
        {
            self.require_delivery_target_unheld(comparison.target_ref()).map_err(ComparisonFailure::from_page)?;
        }
        self.active_comparison(context, id).map_err(|message| ComparisonFailure::from_string(super::RefusalReason::ComparisonClosed, message))?
            .confirm_delivery(&root, target_tip, tree, &actor)
    }

    pub fn require_delivery_target_unheld(&self, target: &str) -> Result<(), PageError> {
        if self.checkout_root().is_some_and(|root| self.uncertain_delivery_targets.contains(&(root, target.to_owned()))) {
            return Err(PageError::unverified_record("a delivery change may have been recorded; recover it before starting a new delivery"));
        }
        Ok(())
    }

    pub fn hold_delivery_target(&mut self, root: PathBuf, target: String) {
        self.uncertain_delivery_targets.insert((root, target));
    }

    /// The checkout owned by this panel's current comparison.
    pub fn comparison_root(&self, context: &str, id: &str) -> Option<&Path> {
        self.comparison_matches(context, Some(id)).then_some(self.root.as_deref()).flatten()
    }

    pub fn comparison_item(&self, context: &str, id: &str) -> Option<&str> {
        let view = self.snapshot.as_ref().filter(|view| view.context == context)?;
        view.comparison.as_ref().filter(|view| view.id == id).map(|comparison| comparison.item())
    }

    /// Explicit native Tickets action: advance only the unchecked-out local task.
    pub fn publish_comparison(&mut self, host: &Host, context: &str, id: &str, shown_commit: &str) -> Result<(), String> {
        self.publish_comparison_failure(host, context, id, shown_commit).map_err(|failure| failure.error.details().to_string())
    }

    pub fn publish_comparison_failure(&mut self, host: &Host, context: &str, id: &str, shown_commit: &str) -> Result<(), ComparisonFailure> {
        self.publish_comparison_outcome(host, context, id, shown_commit).map(|_| ())
    }

    pub fn publish_comparison_outcome(&mut self, host: &Host, context: &str, id: &str, shown_commit: &str) -> Result<Option<CompletedPanelWrite>, ComparisonFailure> {
        let actor = comparison_actor(host).map_err(|message| ComparisonFailure::message(super::RefusalReason::SignIn, message))?;
        super::policy::authorize(&actor, &super::policy::Change::PublishTask)
            .map_err(|refusal| ComparisonFailure::message(super::RefusalReason::PersonOnly, refusal.to_string()))?;
        let root = self.root.clone().ok_or_else(|| ComparisonFailure::message(super::RefusalReason::ProjectUnavailable, "the project closed"))?;
        self.active_comparison(context, id).map_err(|message| ComparisonFailure::from_string(super::RefusalReason::ComparisonClosed, message))?
            .publish(&root, shown_commit, &actor).map(|published| published.then_some(CompletedPanelWrite(root)))
            .map_err(ComparisonFailure::from_integration)
    }

    /// The page's "close" route. It never deletes the saved comparison.
    pub fn cancel_comparison(&mut self, context: &str, id: &str) -> Result<(), PageError> {
        self.close_comparison(context, id)
    }

    /// Close the comparison view. A saved comparison stays saved: only "Abandon" deletes it.
    pub fn close_comparison(&mut self, context: &str, id: &str) -> Result<(), PageError> {
        let comparison = self.active_comparison(context, id)
            .map_err(|message| PageError::refused(super::RefusalReason::ComparisonClosed, message))?;
        if comparison.has_third_editor() {
            return Err(PageError::refused(
                super::RefusalReason::WaitForOperation,
                "close or cancel the third-result editor before closing the comparison",
            ));
        }
        let refresh = comparison.was_published();
        // A stale or edited scratch is preserved for reopening or an explicit Abandon.
        // Closing the view never deletes the checkpoint and never moves a ref.
        if let Some(view) = self.snapshot.as_mut() {
            view.comparison = None;
        }
        if refresh {
            // This internal reread must not drop a terminal reply the page
            // could not display while the comparison was open.
            let refusal = self.snapshot.as_mut().and_then(|view| view.comment
                .take_if(|reply| matches!(reply.result, CommentResult::Refused { .. })));
            self.refresh(context);
            if let Some(view) = self.snapshot.as_mut().filter(|view| view.comment.is_none()) {
                view.comment = refusal;
            }
        }
        Ok(())
    }

    pub fn comparison_error(&mut self, context: &str, error: Option<PageError>) {
        if let Some(view) = self.snapshot.as_mut().filter(|view| view.context == context) {
            view.comparison_error = error;
            view.comparison_identity = false;
        }
    }

    /// The comparison's target ref when this window's project checkout has it checked out.
    pub fn comparison_target_checked_out(&self, context: &str, comparison: &str) -> Option<String> {
        let view = self.snapshot.as_ref().filter(|view| view.context == context)?;
        let comparison = view.comparison.as_ref().filter(|view| view.id == comparison)?;
        let store = self.store.as_ref()?;
        crate::work_items::action::current_ref(store.git(), comparison.target_ref())
            .then(|| comparison.target_ref().to_string())
    }

    /// Files a completed delivery installed in this window's checked-out target, if any.
    pub fn delivered_paths_in_window(&self, context: &str, comparison: &str) -> Option<Vec<String>> {
        let view = self.snapshot.as_ref().filter(|view| view.context == context)?;
        view.comparison.as_ref().filter(|view| view.id == comparison)?
            .delivered_paths().map(|paths| paths.to_vec())
    }

    /// The verified subject of a completed formal delivery, for the owner's write notice.
    pub fn comparison_delivery(&self, context: &str, comparison: &str) -> Option<ComparisonDelivery> {
        let view = self.snapshot.as_ref().filter(|view| view.context == context)?;
        let comparison = view.comparison.as_ref().filter(|view| view.id == comparison)?;
        let delivery = comparison.delivery()?;
        Some(ComparisonDelivery {
            item: comparison.item().to_owned(),
            target: comparison.target_ref().to_owned(),
            commit: delivery.commit.clone(),
            receipt: delivery.receipt.clone(),
            paths: delivery.paths.iter()
                .filter(|path| !path.starts_with(".intcad/") && solidcraft_io::is_design_path(path))
                .cloned().collect(),
        })
    }

    /// A Work Item's display key or title, when the read snapshot still knows it. The page uses
    /// this to say what changed without showing an id.
    pub fn item_name(&self, id: &str) -> Option<String> {
        let view = self.snapshot.as_ref()?;
        if let Some(definition) = view.detail.as_ref().filter(|detail| detail.id == id)
            .and_then(|detail| detail.definition.as_ref())
        {
            return definition.key.clone().or_else(|| Some(definition.title.clone()));
        }
        view.items.iter().find(|row| row.id == id)
            .and_then(|row| row.key.clone().or_else(|| row.title.clone()))
    }

    /// The repository identity was just saved, so a comparison refusal that asked for it no
    /// longer needs the identity action. Clear it only for the panel's own project and, when
    /// given, the context whose review is current: the baseline form is not modal and its
    /// stored root may no longer be the project the panel observes.
    pub fn clear_comparison_identity(&mut self, root: &Path, context: &str) {
        let Some(current_root) = self.root.as_deref() else { return };
        if !super::contribution::same_path(current_root, root) {
            return;
        }
        if let Some(view) = self.snapshot.as_mut().filter(|view| {
            view.comparison_identity && view.context == context
        }) {
            view.comparison_identity = false;
            view.comparison_error = None;
        }
    }

    /// Store a typed comparison refusal; the page reads the identity flag, never the message.
    pub fn comparison_refused(&mut self, context: &str, failure: Option<ComparisonFailure>) {
        if let Some(view) = self.snapshot.as_mut().filter(|view| view.context == context) {
            let (error, identity) = match failure {
                Some(failure) => (Some(failure.error), failure.identity),
                None => (None, false),
            };
            view.comparison_error = error;
            view.comparison_identity = identity;
        }
    }

    pub fn comparison_matches(&self, context: &str, id: Option<&str>) -> bool {
        self.snapshot.as_ref().is_some_and(|view| view.context == context
            && view.comparison.as_ref().map(|comparison| comparison.id.as_str()) == id)
    }

    fn active_comparison(&mut self, context: &str, id: &str) -> Result<&mut Comparison, String> {
        self.snapshot.as_mut().filter(|view| view.context == context)
            .and_then(|view| view.comparison.as_mut()).filter(|comparison| comparison.id == id)
            .ok_or_else(|| "the comparison is no longer open in this checkout".into())
    }

    /// Record a new definition from the named base shown in this checkout.
    /// Like task publication/delivery, this requires exclusive editing access:
    /// independent Git operations in other worktrees are not serialized here.
    pub fn submit_create(&mut self, host: &Host, context: &str, request: &str, draft: CreateDefinition) {
        self.submit_create_outcome(host, context, request, draft);
    }

    pub fn submit_create_outcome(&mut self, host: &Host, context: &str, request: &str, draft: CreateDefinition) -> Option<CompletedPanelWrite> {
        self.submit_definition(host, context, request, DefinitionRequest::Create(draft))
    }

    /// Feed the ordinary definition form the result of its multi-record create worker.
    pub fn finish_delegated_definition(&mut self, context: &str, request: String, result: DefinitionResult) {
        let recorded = matches!(result, DefinitionResult::Recorded { .. });
        if let Some(view) = self.snapshot.as_mut().filter(|view| view.context == context) {
            view.definition_receipt = Some(DefinitionReceipt { request, operation: DefinitionOperation::Create, result });
        }
        // The delegated record was written off this panel's thread, so the list still lacks the
        // new goal: Goal Home shows it from its own scan, but opening it would refuse. Reread the
        // list as an ordinary create does, keeping the person's selection, which may be none: the
        // worker finishing adds the goal without moving them to it. A selection the list no
        // longer has opens nothing. A pinned comparison keeps the list it was opened on.
        if recorded
            && let Some(view) = self.snapshot.as_ref().filter(|view| view.context == context && view.comparison.is_none())
        {
            let selected = view.detail.as_ref().map(|detail| detail.id.clone())
                .filter(|id| self.discovered.iter().any(|item| &item.id == id));
            self.read(selected.as_deref());
        }
    }

    /// Replace only the selected definition's title and description under the
    /// same exclusive-access requirement as creation.
    pub fn submit_edit(&mut self, host: &Host, context: &str, request: &str, draft: EditDefinition) {
        self.submit_edit_outcome(host, context, request, draft);
    }

    pub fn submit_edit_outcome(&mut self, host: &Host, context: &str, request: &str, draft: EditDefinition) -> Option<CompletedPanelWrite> {
        self.submit_definition(host, context, request, DefinitionRequest::Edit(draft))
    }

    fn submit_definition(&mut self, host: &Host, context: &str, request: &str, draft: DefinitionRequest) -> Option<CompletedPanelWrite> {
        let view = self.snapshot.as_ref().filter(|view| view.context == context)?;
        if request.len() > 128 || format::safe_id(request).is_err() {
            return None;
        }
        let mut wrote = None;
        let mut receipt = DefinitionReceipt {
            request: request.into(), operation: draft.operation(), result: DefinitionResult::Stale,
        };
        let identity = panel_definition::actor(host).map_err(str::to_owned)
            .and_then(|account| {
                let actor = crate::work_items::actor::actor(host).map_err(str::to_owned)?;
                draft.fingerprint(account).map(|digest| (actor, digest))
            });
        match identity {
            Err(error) => receipt.result = DefinitionResult::refused(super::RefusalReason::SignIn, error),
            Ok((actor, fingerprint)) => {
                if let Some((original, cached)) = self.definition_receipts.get(request) {
                    if original == &fingerprint {
                        receipt = cached.clone();
                    } else {
                        receipt.result = DefinitionResult::refused(super::RefusalReason::AlreadyDone, "this definition request ID is already in use");
                    }
                } else if self.definition_receipts.len() == MAX_DEFINITION_REQUESTS {
                    receipt.result = DefinitionResult::refused(super::RefusalReason::ProjectUnavailable, "reopen the project before recording more definitions");
                } else {
                    let displayed = match &draft {
                        DefinitionRequest::Create(_) => view.create_base.as_ref(),
                        DefinitionRequest::Edit(draft) => view.detail.as_ref().filter(|detail| detail.id == draft.item)
                            .and_then(|detail| detail.edit_target.as_ref()),
                    };
                    receipt.result = match (&self.store, displayed) {
                        _ if view.comparison.is_some() => DefinitionResult::refused(super::RefusalReason::CloseComparison, "close the open comparison before recording a definition"),
                        (Some(store), Some(pin)) if pin == draft.pin() => panel_definition::record(store, &actor, &draft)
                            .unwrap_or_else(|error| DefinitionResult::refused_error(&error)),
                        (Some(_), Some(_)) => DefinitionResult::Stale,
                        _ => DefinitionResult::refused(super::RefusalReason::SelectItem, "choose a writable local base or Work Item in this checkout"),
                    };
                    self.definition_receipts.insert(request.into(), (fingerprint, receipt.clone()));
                    if matches!(receipt.result, DefinitionResult::Recorded { .. } | DefinitionResult::Uncertain { .. }) {
                        wrote = self.checkout_root();
                    }
                    if let DefinitionResult::Recorded { item, .. } = &receipt.result {
                        self.read(Some(item));
                    }
                }
            }
        }
        if let Some(view) = self.snapshot.as_mut() {
            view.definition_receipt = Some(receipt);
        }
        wrote.map(CompletedPanelWrite)
    }

    /// The door can refuse a replay without rewriting a cached operation's outcome.
    pub fn has_form_receipt(&self, request: &str) -> bool {
        self.definition_receipts.contains_key(request) || self.requirement_receipts.contains_key(request)
            || self.comment_receipts.iter().any(|receipt| receipt.request == request)
            // A displayed refusal need not be in a replay cache.
            || self.snapshot.as_ref().is_some_and(|view| {
                view.comment.as_ref().is_some_and(|receipt| receipt.request == request)
                    || view.definition_receipt.as_ref().is_some_and(|receipt| receipt.request == request)
                    || view.requirement_receipt.as_ref().is_some_and(|receipt| receipt.request == request)
            })
            || self.uncertain_items.iter().any(|((root, _), receipt)| {
                self.root.as_ref() == Some(root) && receipt.request == request
            })
    }

    /// Add the one typed volume requirement and its goal link under the same
    /// exclusive-access requirement as create and edit.
    pub fn submit_requirement(&mut self, host: &Host, context: &str, request: &str, draft: AddVolumeRequirement) {
        self.submit_requirement_outcome(host, context, request, draft);
    }

    pub fn submit_requirement_outcome(&mut self, host: &Host, context: &str, request: &str, draft: AddVolumeRequirement) -> Option<CompletedPanelWrite> {
        let view = self.snapshot.as_ref().filter(|view| view.context == context)?;
        if request.len() > 128 || format::safe_id(request).is_err() {
            return None;
        }
        let mut wrote = None;
        let mut receipt = RequirementReceipt { request: request.into(), result: RequirementResult::Stale };
        let identity = panel_definition::actor(host).map_err(str::to_owned)
            .and_then(|account| {
                let actor = crate::work_items::actor::actor(host).map_err(str::to_owned)?;
                draft.fingerprint(account).map(|digest| (actor, digest))
            });
        match identity {
            Err(error) => receipt.result = RequirementResult::refused(super::RefusalReason::SignIn, error),
            Ok((actor, fingerprint)) => {
                if let Some((original, cached)) = self.requirement_receipts.get(request) {
                    if original == &fingerprint {
                        receipt = cached.clone();
                    } else {
                        receipt.result = RequirementResult::refused(super::RefusalReason::AlreadyDone, "this requirement request ID is already in use");
                    }
                } else if self.requirement_receipts.len() == MAX_DEFINITION_REQUESTS {
                    receipt.result = RequirementResult::refused(super::RefusalReason::ProjectUnavailable, "reopen the project before recording more requirements");
                } else {
                    let displayed = view.detail.as_ref().filter(|detail| detail.id == draft.item)
                        .and_then(|detail| detail.edit_target.as_ref());
                    receipt.result = match (&self.store, displayed) {
                        _ if view.comparison.is_some() => RequirementResult::refused(super::RefusalReason::CloseComparison, "close the open comparison before recording a requirement"),
                        (Some(store), Some(pin)) if pin == &draft.target => panel_definition::record_requirement(store, &actor, &draft)
                            .unwrap_or_else(|error| RequirementResult::refused_error(&error)),
                        (Some(_), Some(_)) => RequirementResult::Stale,
                        _ => RequirementResult::refused(super::RefusalReason::SelectItem, "choose a writable local goal in this checkout"),
                    };
                    self.requirement_receipts.insert(request.into(), (fingerprint, receipt.clone()));
                    if matches!(receipt.result, RequirementResult::Recorded { .. } | RequirementResult::Uncertain { .. }) {
                        wrote = self.checkout_root();
                    }
                    if let RequirementResult::Recorded { item, .. } = &receipt.result {
                        self.read(Some(item));
                    }
                }
            }
        }
        if let Some(view) = self.snapshot.as_mut() {
            view.requirement_receipt = Some(receipt);
        }
        wrote.map(CompletedPanelWrite)
    }

    /// This port is for the trusted native Tickets host only. The request
    /// cannot choose an actor, a repository, a branch, or an event path.
    pub fn submit_comment(&mut self, host: &Host, context: &str, id: &str, seen: &str, request: &str, text: &str) {
        self.submit_comment_outcome(host, context, id, seen, request, text);
    }

    pub fn submit_comment_outcome(&mut self, host: &Host, context: &str, id: &str, seen: &str, request: &str, text: &str) -> Option<CompletedPanelWrite> {
        let root = self.checkout_root();
        let view = self.snapshot.as_mut().filter(|view| view.context == context)?;
        if format::safe_id(request).is_err() || format::safe_id(id).is_err() {
            return None;
        }
        let comparing = view.comparison.is_some();
        if comparing && view.detail.as_ref().is_none_or(|detail| detail.id != id) {
            return None;
        }
        if let Some(receipt) = self.comment_receipts.iter().find(|receipt| receipt.request == request) {
            if view.comment.as_ref().is_none_or(|latest| latest.request == request) {
                view.comment = Some(receipt.clone());
            }
            return None;
        }
        let refuse = |reason, error: &str| CommentResult::Refused { error: PageError::refused(reason, error), identity: false };
        let held = root.as_ref().and_then(|root| self.uncertain_items.get(&(root.clone(), id.to_owned()))).cloned();
        let replayed = held.is_some();
        let result = if let Some(pending) = held {
            pending.result.clone()
        } else if host.account.as_ref().is_some_and(|person| host.enabled && !person.account.trim().is_empty()) {
            let reference = format!("refs/heads/task/{id}");
            let selected = view.detail.as_ref().filter(|detail| detail.id == id && detail.definition.is_some());
            let tip = selected.and_then(|detail| detail.locations.iter().find(|location| location.reference == reference));
            match (&self.store, tip) {
                // A comment queued behind a delayed comparison still needs a reply.
                _ if comparing => refuse(super::RefusalReason::CloseComparison, "close the open comparison before submitting a comment"),
                (Some(store), Some(tip)) if tip.tip == seen => {
                    match crate::work_items::actor::actor(host) {
                        Ok(actor) => record_comment(store, id, &reference, seen, &actor, text),
                        Err(error) => refuse(super::RefusalReason::SignIn, error),
                    }
                }
                (Some(_), Some(_)) => CommentResult::Stale,
                _ => refuse(super::RefusalReason::SelectItem, "select a local Work Item without conflicting versions before submitting"),
            }
        } else {
            refuse(super::RefusalReason::SignIn, "sign in to submit a Work Items comment")
        };
        let reply = CommentReply { request: request.into(), item: id.into(), result };
        let wrote = if !replayed && matches!(reply.result, CommentResult::Recorded { .. } | CommentResult::Uncertain { .. }) {
            root.clone()
        } else {
            None
        };
        if matches!(reply.result, CommentResult::Uncertain { .. })
            && let Some(root) = root
        {
            self.uncertain_items.entry((root, id.into())).or_insert_with(|| reply.clone());
        }
        if matches!(reply.result, CommentResult::Recorded { .. }) {
            self.read(Some(id));
        }
        if matches!(reply.result, CommentResult::Recorded { .. } | CommentResult::Uncertain { .. }) {
            if self.comment_receipts.len() == 32 {
                self.comment_receipts.pop_front();
            }
            self.comment_receipts.push_back(reply.clone());
        }
        if let Some(view) = self.snapshot.as_mut() {
            view.comment = Some(reply);
        }
        wrote.map(CompletedPanelWrite)
    }

    pub fn observe(&mut self, root: Option<&Path>) {
        if self.root.as_deref() == root {
            return;
        }
        self.discard_open_comparison();
        self.clear_goal_review();
        // Goal and comment holds are kept per admitted checkout: switching to another project
        // must neither release them nor let a same-id item there inherit them.
        self.delivery_results.clear();
        self.delivery_result.clear();
        self.pending_contribution_plan = None;
        self.pending_contribution_start = None;
        self.started_contribution = None;
        self.contribution_cache.clear();
        self.root = root.map(Path::to_path_buf);
        self.context = self.context.wrapping_add(1);
        self.snapshot = None;
        self.comment_receipts.clear();
        self.definition_receipts.clear();
        self.requirement_receipts.clear();
        self.read(None);
    }

    fn discard_open_comparison(&mut self) {
        // A saved comparison outlives this window: only the explicit Abandon deletes it.
        if let Some(view) = self.snapshot.as_mut() {
            view.comparison = None;
        }
    }

    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.snapshot.as_ref()
    }

    pub fn has_open_comparison(&self) -> bool {
        self.snapshot.as_ref().is_some_and(|view| view.comparison.is_some())
    }

    pub fn context(&self) -> String {
        self.context.to_string()
    }

    /// Run the pending read synchronously in project tests, so the real job code is exercised.
    #[cfg(any(test, feature = "test-support"))]
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn test_read_now(&mut self) {
        if let Some(job) = self.take_read_job() {
            let completion = job.run();
            assert!(self.complete_read(completion), "a test read completion did not match its request");
        }
    }

    /// The latest read for the UI to run. Taking it leaves the request pending, so a stale or
    /// unavailable completion is still recognised.
    pub fn take_read_job(&mut self) -> Option<WorkItemsReadJob> {
        self.pending_read_job.take()
    }

    /// The request a completion must still equal before the owner applies it.
    pub fn pending_read_request(&self) -> Option<&WorkItemsReadRequest> {
        self.pending_read.as_ref()
    }

    /// Start a new read generation. Its older worker results are dropped on arrival.
    fn next_read(&mut self) {
        self.read_generation = self.read_generation.wrapping_add(1);
        self.pending_read = None;
        self.pending_read_job = None;
    }

    /// Build one off-thread read for the current discovered items and selection.
    fn schedule_read(&mut self, git: Git, selection: Option<&str>, delivery_targets: &[DeliveryTarget]) -> bool {
        let context = self.context.to_string();
        let root = git.root().to_path_buf();
        let claims = self.discovered.iter().map(|discovery| CheckoutClaim {
            id: discovery.id.clone(),
            key: (!discovery.divergent() && discovery.errors().is_empty())
                .then(|| discovery.found.iter().find_map(|found| found.item.as_ref()))
                .flatten().and_then(|item| item.key.clone()),
            valid: !discovery.divergent() && discovery.errors().is_empty()
                && discovery.found.iter().any(|found| found.item.is_some()),
        }).collect();
        let selection = selection.and_then(|id| {
            let discovery = self.discovered.iter().find(|discovery| discovery.id == id)?;
            Some(WorkItemsReadSelection {
                id: id.to_string(),
                task: WorkItems::task_ref_for(id),
                pins: discovery.found.iter().map(|found| (found.ref_name.clone(), found.tip.clone())).collect(),
            })
        });
        let request = WorkItemsReadRequest {
            context,
            generation: self.read_generation,
            root,
            selection: selection.clone(),
        };
        self.pending_read_job = Some(WorkItemsReadJob {
            git,
            request: request.clone(),
            claims,
            selection,
            cache: self.contribution_cache.clone(),
            delivery_targets: delivery_targets.to_vec(),
        });
        self.pending_read = Some(request);
        true
    }

    /// Apply one completion only while its root, generation, selection and pins still match.
    pub fn complete_read(&mut self, completion: WorkItemsReadCompletion) -> bool {
        if self.pending_read.as_ref() != Some(&completion.request) {
            return false;
        }
        let Some(view) = self.snapshot.as_mut() else {
            self.pending_read = None;
            self.pending_read_job = None;
            return false;
        };
        if view.context != completion.request.context {
            self.pending_read = None;
            self.pending_read_job = None;
            return false;
        }
        self.pending_read = None;
        self.pending_read_job = None;
        match completion.checkout {
            Ok(checkout) => {
                view.checkout = checkout;
                view.checkout_pending = false;
                view.checkout_error = None;
            }
            Err(error) => {
                view.checkout = None;
                view.checkout_pending = false;
                view.checkout_error = Some(error);
            }
        }
        if let Some(result) = completion.contributions {
            let selected = completion.request.selection.as_ref().map(|selection| selection.id.as_str());
            if let Some(detail) = view.detail.as_mut().filter(|detail| Some(detail.id.as_str()) == selected) {
                match result {
                    Ok(rows) => {
                        detail.contributions = rows;
                        detail.contributions_error = None;
                    }
                    Err(error) => {
                        detail.contributions.clear();
                        detail.contributions_error = Some(error);
                    }
                }
                detail.contributions_pending = false;
                match completion.integrations {
                    Some(Ok(rows)) => {
                        detail.integrations = rows;
                        detail.integrations_error = None;
                    }
                    Some(Err(error)) => {
                        detail.integrations.clear();
                        detail.integrations_error = Some(error);
                    }
                    None => {}
                }
                if !completion.delivery_targets.is_empty() {
                    detail.delivery_targets = completion.delivery_targets;
                }
            }
        }
        self.contribution_cache = completion.cache;
        true
    }

    /// Verify the open copy's header again without refreshing the item list or closing the named
    /// comparison. The retry is one bounded read worker; the open review is left untouched.
    pub fn retry_read(&mut self, context: &str, comparison: &str) -> Result<(), PageError> {
        let Some(view) = self.snapshot.as_ref().filter(|view| view.context == context) else {
            return Err(PageError::refused(super::RefusalReason::CheckoutChanged, "the checkout changed"));
        };
        if !view.comparison.as_ref().is_some_and(|open| open.id == comparison) {
            return Err(PageError::refused(
                super::RefusalReason::ComparisonClosed,
                "that comparison is no longer open; refresh before retrying the open copy",
            ));
        }
        if view.checkout_pending || self.pending_read.is_some() || self.pending_read_job.is_some() {
            return Err(PageError::refused(
                super::RefusalReason::NotReady,
                "a Work Items read is still running; wait for it before retrying the open copy",
            ));
        }
        let git = self.store.as_ref()
            .ok_or_else(|| PageError::refused(super::RefusalReason::ProjectUnavailable, "the local project is unavailable"))?
            .git().operation();
        self.next_read();
        let scheduled = self.schedule_read(git, None, &[]);
        let view = self.snapshot.as_mut().expect("the checked snapshot remains present");
        view.checkout_pending = scheduled;
        if scheduled {
            view.checkout_error = None;
            Ok(())
        } else {
            view.checkout = None;
            let error = PageError::new(Situation::Unknown, "the open copy could not be read again");
            view.checkout_error = Some(error.clone());
            Err(error)
        }
    }

    pub fn can_open_item(&self, context: &str, id: &str) -> bool {
        self.snapshot.as_ref().is_some_and(|view| view.context == context && view.comparison.is_none())
            && self.store.is_some() && self.discovered.iter().any(|item| item.id == id)
    }

    /// Whether a branch that carries this item has moved since the item list was read. The list
    /// is read when the panel opens a project, after the person's own writes and on Refresh;
    /// the Assistant's writes and other windows move branches without it. One ref lookup for
    /// each branch that carries the item, usually one.
    pub fn item_moved(&self, context: &str, id: &str) -> bool {
        if !self.snapshot.as_ref().is_some_and(|view| view.context == context && view.comparison.is_none()) {
            return false;
        }
        let (Some(store), Some(item)) = (&self.store, self.discovered.iter().find(|item| item.id == id)) else {
            return false;
        };
        // A ref that cannot be read changes nothing here: the open that follows reports it.
        item.found.iter().any(|found| {
            store.git().ref_target(&found.ref_name).is_ok_and(|tip| tip.as_deref() != Some(found.tip.as_str()))
        })
    }

    pub fn open(&mut self, context: &str, id: &str) -> bool {
        let previous = match self.snapshot.as_ref().filter(|view| view.context == context && view.comparison.is_none()) {
            Some(view) => view.detail.as_ref().filter(|detail| detail.id == id)
                .map(|detail| detail.contributions.clone()).unwrap_or_default(),
            None => return false,
        };
        self.delivery_results.clear();
        let (Some(store), Some(item)) = (&self.store, self.discovered.iter().find(|item| item.id == id)) else {
            return false;
        };
        if self.started_contribution.as_ref().is_some_and(|started| started.item != id) {
            self.started_contribution = None;
        }
        let mut next = detail(store, item, panel_definition::available(store.git()).is_ok(), false);
        next.contributions = previous;
        next.contributions_pending = true;
        let git = store.git().operation();
        self.next_read();
        let scheduled = self.schedule_read(git, Some(id), &next.delivery_targets);
        if !scheduled {
            next.contributions_pending = false;
        }
        let view = self.snapshot.as_mut().expect("the checked snapshot remains present");
        view.detail = Some(next);
        view.history = None;
        view.checkout_pending = scheduled;
        view.checkout_error = None;
        self.clear_goal_review();
        self.delivery_snapshot.clear();
        self.delivery_result.clear();
        self.clear_delivery_change();
        true
    }

    pub fn refresh(&mut self, context: &str) -> bool {
        let Some(view) = self.snapshot.as_ref().filter(|view| view.context == context && view.comparison.is_none()) else {
            return false;
        };
        let selected = view.detail.as_ref().map(|detail| detail.id.clone());
        let active = view.comment.as_ref().filter(|reply| matches!(reply.result, CommentResult::Uncertain { .. })).cloned();
        let item_to_recheck = active.as_ref().map(|reply| reply.item.clone()).or_else(|| selected.clone());
        self.read(selected.as_deref());
        if let Some(store) = &self.store {
            for (_, receipt) in self.definition_receipts.values_mut() {
                receipt.result.reconcile(store.git());
            }
            for (_, receipt) in self.requirement_receipts.values_mut() {
                receipt.result.reconcile(store.git());
            }
            if let Some(reply) = self.snapshot.as_mut().and_then(|view| view.definition_receipt.as_mut())
                && matches!(reply.result, DefinitionResult::Uncertain { .. })
                && let Some((_, reconciled)) = self.definition_receipts.get(&reply.request)
            {
                *reply = reconciled.clone();
            }
            if let Some(reply) = self.snapshot.as_mut().and_then(|view| view.requirement_receipt.as_mut())
                && matches!(reply.result, RequirementResult::Uncertain { .. })
                && let Some((_, reconciled)) = self.requirement_receipts.get(&reply.request)
            {
                *reply = reconciled.clone();
            }
        }
        if let Some(id) = item_to_recheck
            && let Some(mut reply) = self.checkout_root()
                .and_then(|root| self.uncertain_items.get(&(root, id.clone())).cloned())
        {
            if let Some(active) = active {
                reply.request = active.request;
            }
            if let (Some(store), CommentResult::Uncertain { publication, .. }) = (&self.store, &reply.result) {
                let next = match publication.evidence(store.git()) {
                    BranchEvidence::Recorded => Some(CommentResult::Recorded { commit: publication.update.new.clone(), needs_recovery: true }),
                    BranchEvidence::Absent { .. } => Some(CommentResult::Refused {
                        error: PageError::refused(
                            super::RefusalReason::FileChanged,
                            "the comment was not found on the local branch; submit the retained draft if you still want to record it",
                        ),
                        identity: false,
                    }),
                    BranchEvidence::Unknown => None,
                };
                if let Some(next) = next {
                    if let Some(root) = self.checkout_root() {
                        self.uncertain_items.remove(&(root, id.clone()));
                    }
                    for cached in self.comment_receipts.iter_mut().filter(|cached| cached.item == id
                        && matches!(cached.result, CommentResult::Uncertain { .. }))
                    {
                        cached.result = next.clone();
                    }
                    reply.result = next;
                }
            }
            if let Some(view) = self.snapshot.as_mut() {
                view.comment = Some(reply);
            }
        }
        true
    }

    pub fn close(&mut self, context: &str) -> bool {
        let header_pending = match self.snapshot.as_ref().filter(|view| view.context == context && view.comparison.is_none()) {
            Some(view) => view.checkout_pending,
            None => return false,
        };
        if let Some(view) = self.snapshot.as_mut() {
            view.detail = None;
            view.history = None;
        }
        self.next_read();
        self.pending_contribution_plan = None;
        self.pending_contribution_start = None;
        self.started_contribution = None;
        // Leaving the item revokes its read. If that read was also refreshing the open copy's
        // header, the last header is not current: verify it with a fresh header-only read, or
        // show it as unavailable. An already verified header stays as it was.
        let git = self.store.as_ref().map(|store| store.git().operation());
        let scheduled = header_pending && git.is_some_and(|git| self.schedule_read(git, None, &[]));
        if let Some(view) = self.snapshot.as_mut() {
            view.checkout_pending = scheduled;
            if header_pending && !scheduled {
                view.checkout = None;
                view.checkout_error = Some(PageError::new(
                    Situation::Unknown,
                    "the open copy could not be verified after leaving the Work Item",
                ));
            }
        }
        self.clear_goal_review();
        self.delivery_snapshot.clear();
        self.delivery_result.clear();
        self.clear_delivery_change();
        self.delivery_results.clear();
        true
    }

    fn read(&mut self, id: Option<&str>) {
        self.next_read();
        self.delivery_snapshot.clear();
        self.delivery_result.clear();
        self.clear_delivery_change();
        self.delivery_results.clear();
        self.store = None;
        self.discovered.clear();
        let previous_checkout = self.snapshot.as_ref().and_then(|view| view.checkout.clone());
        let previous_rows = id.and_then(|_| self.snapshot.as_ref().and_then(|view| view.detail.as_ref()))
            .filter(|detail| Some(detail.id.as_str()) == id)
            .map(|detail| detail.contributions.clone());
        let Some(root) = self.root.as_deref().filter(|root| root.join(".git").exists()) else {
            self.snapshot = None;
            return;
        };
        let mut view = Snapshot {
            context: self.context.to_string(), items: Vec::new(), detail: None, error: None,
            read_version: self.snapshot.as_ref().map_or(0, |view| view.read_version),
            baseline_missing: false, comment: None,
            create_base: None, delegation_designs: Vec::new(), definition_admission_error: None,
            definition_receipt: self.snapshot.as_ref().and_then(|view| view.definition_receipt.clone()),
            requirement_receipt: self.snapshot.as_ref().and_then(|view| view.requirement_receipt.clone()),
            comparison: None, comparison_error: None, comparison_identity: false,
            history: None, checkout: previous_checkout, checkout_pending: false, checkout_error: None,
        };
        let keep_legacy = self.snapshot.is_none() && root.join(super::migrate::LEGACY_DIR).is_dir();
        let store = WorkItems::open(root).and_then(|store| {
            // Decide from ref names first; no object lookup or lazy fetch is
            // needed to keep the legacy-only view in a partial clone.
            if keep_legacy && !store.has_task_refs()? {
                return Ok(None);
            }
            store.exact_local_reads().map(Some)
        });
        match store {
            Ok(None) => return,
            Ok(Some(store)) => {
                view.baseline_missing = !store.git().has_head().unwrap_or(true);
                match store.discover() {
                    Ok(items) => {
                        view.definition_admission_error = panel_definition::available(store.git()).err().map(|error| PageError::of_work_items_read(&error));
                        let writable = view.definition_admission_error.is_none();
                        if writable {
                            view.create_base = panel_definition::create_base(store.git()).ok().flatten();
                            view.delegation_designs = store.panel_designs().unwrap_or_default();
                        }
                        view.items = items.iter().map(Row::from).collect();
                        if let Some(detail) = id.and_then(|id| items.iter().find(|item| item.id == id))
                            .map(|item| detail(&store, item, writable, true))
                        {
                            let mut detail = detail;
                            if let Some(rows) = &previous_rows {
                                detail.contributions = rows.clone();
                            }
                            view.detail = Some(detail);
                        }
                        let definitions_read = items.iter().flat_map(|item| &item.found)
                            .all(|found| found.error.is_none());
                        if definitions_read
                            && view.detail.as_ref().is_none_or(|detail| detail.error.is_none() && detail.probe_error.is_none())
                        {
                            view.read_version = view.read_version.checked_add(1).expect("Work Items read versions exhausted");
                        }
                        // Only a discovered Work Item may claim the header, and one off-thread
                        // scan reads its label and the selected item's rows under one budget.
                        let git = store.git().operation();
                        self.discovered = items;
                        let targets = view.detail.as_ref().map_or(&[][..], |detail| detail.delivery_targets.as_slice());
                        let scheduled = self.schedule_read(git, id, targets);
                        view.checkout_pending = scheduled;
                        if let Some(detail) = view.detail.as_mut() {
                            detail.contributions_pending = scheduled;
                        }
                    }
                    Err(error) => {
                        view.error = Some(PageError::of_store_read(&error));
                        // The item list failed, but the open copy's header is still readable.
                        self.discovered.clear();
                        let git = store.git().operation();
                        let scheduled = self.schedule_read(git, None, &[]);
                        view.checkout_pending = scheduled;
                    }
                }
                self.store = Some(store);
            }
            Err(error) => {
                view.error = Some(PageError::of_store_read(&error));
                // The store could not be read, so the previously verified header is not current.
                // Show the store failure rather than the last label as if it were still true.
                view.checkout = None;
                view.checkout_pending = false;
                view.checkout_error = None;
            }
        }
        self.snapshot = Some(view);
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.discard_open_comparison();
    }
}

fn history_receipt<'a>(history: &'a HistoryView, commit: &str, path: &str) -> Option<&'a HistoryReceipt> {
    let HistoryState::Receipts { receipts } = &history.state else { return None };
    receipts.iter().find(|receipt| receipt.commit == commit && receipt.path == path)
}

fn comparison_authorized(host: &Host) -> Result<(), String> {
    comparison_account(host).map(|_| ())
}

fn contribution_actor(host: &Host) -> Result<&str, String> {
    host.account.as_ref()
        .filter(|_| host.enabled)
        .map(|person| person.account.trim())
        .filter(|account| !account.is_empty() && account.len() <= 1024 && !account.chars().any(char::is_control))
        .ok_or_else(|| "sign in to start a contribution".into())
}

/// The label defaults to the signed-in person's name, but any valid label is theirs to choose.
fn contribution_default_label(host: &Host, raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    if !raw.is_empty() {
        return Ok(raw.to_string());
    }
    let person = host.account.as_ref().filter(|_| host.enabled)
        .ok_or("sign in to start a contribution")?;
    let name = person.name.trim();
    Ok(if name.is_empty() { person.account.trim().to_string() } else { name.to_string() })
}

fn contribution_request_id(request: &str) -> Result<(), String> {
    if request.is_empty() || request.len() > 128 || format::safe_id(request).is_err() {
        return Err("invalid contribution request ID".into());
    }
    Ok(())
}

fn goal_actor(host: &Host) -> Result<crate::work_items::Actor, String> {
    crate::work_items::actor::actor(host).map_err(|_| "sign in to review or confirm a goal".into())
}

fn comparison_account(host: &Host) -> Result<&str, String> {
    host.account.as_ref().filter(|person| host.enabled && !person.account.trim().is_empty())
        .map(|person| person.account.as_str()).ok_or_else(|| "sign in to prepare a local comparison".into())
}

fn comparison_actor(host: &Host) -> Result<crate::work_items::Actor, String> {
    comparison_account(host)?;
    crate::work_items::actor::actor(host)
        .map_err(|_| "sign in to prepare a local comparison".to_string())
}

fn record_comment(store: &WorkItems, id: &str, reference: &str, seen: &str, actor: &crate::work_items::Actor, text: &str) -> CommentResult {
    if let Err(refusal) = super::policy::authorize(actor, &super::policy::Change::Comment) {
        return CommentResult::Refused { error: PageError::refused(super::RefusalReason::PersonOnly, refusal.to_string()), identity: false };
    }
    let git = store.git();
    let write = || -> Result<CommentResult, super::ActionError> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > MAX_COMMENT || text.contains('\0') {
            return Err(super::ActionError::Verification(format!("a comment must contain 1–{MAX_COMMENT} characters")));
        }
        if git.is_partial_clone()? {
            return Err(super::ActionError::Verification("comments require a complete local repository".into()));
        }
        let _lock = Lock::acquire(git)?;
        if action::current_ref(git, reference) {
            action::require_checkout_idle(git, action::CheckoutAdmission::HoldingLock)?;
        } else {
            action::require_no_unfinished_action(git)?;
        }
        git.require_identity()?;
        if git.ref_target(reference)?.as_deref() != Some(seen) {
            return Ok(CommentResult::Stale);
        }
        let configuration = git.unsafe_configuration()?;
        if !configuration.is_empty() {
            return Err(super::ActionError::UnsafeConfiguration(configuration));
        }
        let path = Item::event_path(id, &format::new_id());
        let bytes = format::event_bytes(&Event::new("comment", actor.label(), Some(text.into())))?;
        let tree = git.tree_from(Some(seen), &[(path.clone(), Some(bytes.clone()))])?;
        let message = format!("Work Items: record a local comment\n\n{}", actor.trailers());
        let commit = git.commit_object(&tree, &[seen.into()], &message)?;
        if git.blob(&commit, &path)?.as_deref() != Some(bytes.as_slice()) {
            return Err(super::ActionError::Verification("the commit did not contain the comment".into()));
        }
        let update = RefUpdate { name: reference.into(), new: commit.clone(), old: seen.into() };
        // A checked-out task must be installed with its index and work tree;
        // another checkout owns its own branch publication.
        let publication = CommentPublication { update, path, blob: git.hash_blob(&bytes)? };
        Ok(finish_comment_publication(git, publication,
            |git, update| action::publish_target(git, update, &[])))
    };
    match write() {
        Ok(result) => result,
        Err(error) => {
            if matches!(&error, super::ActionError::Git(_))
                && git.ref_target(reference).is_ok_and(|tip| tip.as_deref().is_some_and(|tip| tip != seen))
            {
                CommentResult::Stale
            } else {
                CommentResult::Refused { error: PageError::of_action(&error), identity: error.is_identity() }
            }
        }
    }
}

fn finish_comment_publication(
    git: &super::Git,
    publication: CommentPublication,
    publish: impl FnOnce(&super::Git, RefUpdate) -> Result<(), super::ActionError>,
) -> CommentResult {
    let commit = publication.update.new.clone();
    if let Err(error) = publish(git, publication.update.clone()) {
        // Publishing a checked-out branch can fail *after* advancing its ref.
        // Check the exact event bytes at the current ref before offering retry.
        let original_error = PageError::of_action(&error);
        return match publication.evidence(git) {
            BranchEvidence::Recorded => CommentResult::Recorded { commit, needs_recovery: true },
            BranchEvidence::Absent { changed: true } => CommentResult::Stale,
            BranchEvidence::Absent { changed: false } => CommentResult::Refused { error: original_error, identity: false },
            BranchEvidence::Unknown if git.ref_published(&publication.update.name, &publication.update.new).unwrap_or(false) => {
                CommentResult::Recorded { commit, needs_recovery: true }
            }
            BranchEvidence::Unknown => CommentResult::Uncertain { error: PageError::interrupted(original_error.details().to_string()), publication },
        };
    }
    CommentResult::Recorded { commit, needs_recovery: false }
}

impl CommentPublication {
    fn evidence(&self, git: &super::Git) -> BranchEvidence {
        let Ok(Some(tip)) = git.ref_target(&self.update.name) else { return BranchEvidence::Unknown };
        if tip == self.update.new {
            return BranchEvidence::Recorded;
        }
        match git.tree_entry(&tip, &self.path) {
            Ok(Some((mode, blob))) if mode == "100644" && self.blob == blob => BranchEvidence::Recorded,
            Ok(None) => BranchEvidence::Absent { changed: tip != self.update.old },
            _ => BranchEvidence::Unknown,
        }
    }
}


/// Read the open checkout, not the page's selection. A read-only or unborn
/// checkout yields no header rather than failing the Work Items snapshot. Only an item the
/// snapshot discovered is named: `task/notes`, `work/t01`, `work/t01/x/y` and
/// `work/t01/feature` are someone else's branches, not Work Items.
fn checkout_with(
    git: &Git,
    items: &[CheckoutClaim],
    cache: &mut ContributionCache,
) -> Result<Option<Checkout>, GitError> {
    // An unborn repository has no open copy. Any other read failure is returned, not shown as
    // an empty header.
    if !git.has_head()? {
        return Ok(None);
    }
    let head = git.resolve("HEAD")?;
    let output = git.output(&["symbolic-ref", "--quiet", "HEAD"])?;
    let branch = output.status.success().then(|| {
        String::from_utf8_lossy(&output.stdout).trim_end().to_string()
    }).filter(|name| name.starts_with("refs/heads/"));
    let (mut kind, mut item, mut contribution) = branch.as_deref().map(branch_kind)
        .unwrap_or(("detached", None, None));
    // A branch name alone never claims a Work Item: the snapshot must have read its definition.
    let found = item.as_deref().and_then(|id| items.iter().find(|entry| entry.id == id && entry.valid));
    if found.is_none() {
        kind = if kind == "detached" { "detached" } else { "other" };
        item = None;
        contribution = None;
    }
    let key = found.and_then(|found| found.key.clone());
    let label = match (item.as_deref(), branch.as_deref(), kind) {
        (Some(id), Some(reference), "contribution") => {
            // The header's tip and label use the same one scan budget as the rows.
            let tip = git.resolve(reference)?;
            cached_contribution(git, cache, reference, &tip, &WorkItems::task_ref_for(id))?.0
        }
        _ => None,
    };
    Ok(Some(Checkout {
        root: git.root().to_string_lossy().into_owned(), branch, head, kind, item, key, contribution, label,
    }))
}

fn branch_kind(reference: &str) -> (&'static str, Option<String>, Option<String>) {
    if let Some(rest) = reference.strip_prefix("refs/heads/work/")
        && let Some((id, contribution)) = rest.split_once('/')
        && format::safe_id(id).is_ok()
        && contribution_uuid(contribution)
    {
        return ("contribution", Some(id.into()), Some(contribution.into()));
    }
    if let Some(id) = reference.strip_prefix("refs/heads/task/")
        && format::safe_id(id).is_ok()
    {
        return ("task", Some(id.into()), None);
    }
    ("other", None, None)
}

fn locations(discovery: &Discovery) -> Vec<Location> {
    discovery.found.iter().map(|found| Location {
        reference: found.ref_name.clone(), tip: found.tip.clone(),
        error: found.error.clone().map(|details| PageError::new(found.error_situation, details)),
    }).collect()
}

impl From<&Discovery> for Row {
    fn from(discovery: &Discovery) -> Self {
        let divergent = discovery.divergent();
        let item = (!divergent && discovery.errors().is_empty())
            .then(|| discovery.found.iter().find_map(|found| found.item.as_ref())).flatten();
        Self {
            id: discovery.id.clone(), key: item.and_then(|item| item.key.clone()),
            title: item.map(|item| item.title.clone()), kind: item.map(|item| item.kind.clone()),
            divergent, locations: locations(discovery),
        }
    }
}

fn detail(store: &WorkItems, discovery: &Discovery, writable: bool, check_delivery_membership: bool) -> Detail {
    let mut view = Detail {
        id: discovery.id.clone(), definition: None, edit_target: None,
        requirement_models: Vec::new(), requirement_error: None, volume_requirement: None,
        events: Vec::new(),
        locations: locations(discovery), contributions: Vec::new(), contributions_pending: false, integrations: Vec::new(),
        integrations_error: None,
        contributions_error: None, delivery_targets: Vec::new(), probe_error: None, error: None,
        history_targets: HistoryTargets::Idle,
    };
    if !discovery.divergent() && discovery.errors().is_empty()
        && let Some(found) = discovery.found.first()
    {
        match store.git().is_partial_clone() {
            Ok(false) => {}
            Ok(true) => {
                view.error = Some(PageError::new(
                    Situation::ProjectUnusable,
                    "reading activity requires a complete local repository, not a partial clone",
                ));
                return view;
            }
            Err(error) => {
                view.error = Some(PageError::of_git_read(&error));
                return view;
            }
        }
        view.definition = found.item.clone();
        let goal = view.definition.as_ref().is_some_and(|item| item.kind == "goal");
        if goal {
            match panel_definition::requirement_models(store.git(), &found.tip) {
                Ok(models) => view.requirement_models = models,
                Err(error) if view.requirement_error.is_none() => {
                    view.requirement_error = Some(PageError::of_git_read(&error));
                }
                Err(_) => {}
            }
            if view.requirement_error.is_none() {
                view.requirement_error = panel_definition::requirement_admission(store.git(), &found.tip, &discovery.id)
                    .err().map(|error| PageError::of_work_items_read(&error));
            }
            match panel_definition::volume_requirement(store.git(), &found.tip, &discovery.id) {
                Ok(requirement) => view.volume_requirement = requirement,
                Err(error) => {
                    view.probe_error.get_or_insert_with(|| PageError::of_work_items_read(&error));
                }
            }
        }
        if writable {
            match panel_definition::edit_target(store.git(), discovery) {
                Ok(target) => view.edit_target = target,
                // A checkout that cannot take the edit (for example the task branch is open in
                // another worktree) is a true absence, not a failed read.
                Err(super::WorkItemsError::Action(super::ActionError::Verification(_))) => {}
                Err(error) => {
                    view.probe_error.get_or_insert_with(|| PageError::of_work_items_read(&error));
                }
            }
        }
        // These remain owner probes: each is one command under its own 1 s/1 budget.
        let checked_out = store.git().final_probe().text(&["symbolic-ref", "--quiet", "HEAD"]).ok();
        let main = store.git().final_probe().main_worktree_ref().ok().flatten();
        let may_deliver = found.item.as_ref().is_some_and(|item| {
            !item.links.iter().any(|link| link.rel == "parent") || check_delivery_membership
                && matches!(super::deliver::delivery_goal_ancestor(&store.git().evidence_reads(), &found.tip, item), Ok(None))
        });
        if may_deliver {
            match store.git().final_probe().refs(&["refs/heads"]) {
                Ok(refs) => {
                    view.delivery_targets = refs.into_iter()
                        .filter(|(reference, _)| is_panel_destination(reference))
                        .map(|(reference, tip)| DeliveryTarget {
                            open: checked_out.as_deref() == Some(reference.as_str()),
                            main: main.as_deref() == Some(reference.as_str()),
                            destination: None,
                            reference,
                            tip,
                        }).collect();
                }
                Err(error) => {
                    view.probe_error.get_or_insert_with(|| PageError::of_git_read(&error));
                }
            }
        }
        let events = if goal { store.panel_events_at(&discovery.id, &found.tip) } else { store.events_at(&discovery.id, &found.tip) };
        match events {
            Ok(mut events) => {
                for event in &mut events {
                    check::label_git_check(event);
                    if event.kind == "goal_closure" {
                        event.extra.insert("actor_provenance".into(), "reported_unverified".into());
                    }
                }
                view.events = events;
            }
            Err(error) => {
                view.probe_error.get_or_insert_with(|| PageError::of_store_read(&error));
            }
        }
    }
    view
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::panel_compare::contributions;
    use crate::work_items::{Action, Event, Git, test_support::scratch_repo};
    use std::time::Duration;

    /// The keys the page declares for one interface (optionally one nested
    /// field object), parsed from the same host.ts the Tickets page ships.
    fn host_declared_keys(interface: &str, field: Option<&str>) -> Vec<String> {
        let host = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"), "/../../packages/assistant-web/src/host.ts"
        )).unwrap();
        let start = host.find(&format!("export interface {interface} {{")).unwrap();
        let mut open = host[start..].find('{').unwrap() + start;
        if let Some(field) = field {
            open = host[open..].find(&format!("{field}: {{")).unwrap() + open + field.len() + 2;
        }
        let bytes = host.as_bytes();
        let mut depth = 0usize;
        let mut keys = Vec::new();
        let mut index = open;
        while index < bytes.len() {
            match bytes[index] {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                b'\n' if depth == 1 => {
                    let line = host[index + 1..].lines().next().unwrap_or("");
                    if let Some((name, _)) = line.trim_start().split_once(':') {
                        let name = name.trim().trim_end_matches('?');
                        if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                            keys.push(name.to_string());
                        }
                    }
                }
                _ => {}
            }
            index += 1;
        }
        keys.sort();
        keys
    }

    #[test]
    fn identity_refusal_clears_only_for_the_same_root_and_context() {
        let root = crate::work_items::test_support::Temp::new("panel-identity-scope");
        let mut panel = Panel::default();
        panel.root = Some(root.to_path_buf());
        panel.snapshot = Some(Snapshot {
            context: "current".into(), read_version: 0, items: Vec::new(), detail: None, error: None,
            baseline_missing: false, create_base: None, delegation_designs: Vec::new(), definition_admission_error: None,
            definition_receipt: None, requirement_receipt: None, comment: None,
            comparison: None, comparison_error: Some(PageError::refused(crate::work_items::RefusalReason::SignIn, "identity")), comparison_identity: true,
            history: None, checkout: None, checkout_pending: false, checkout_error: None,
        });
        panel.clear_comparison_identity(&root.with_file_name("other-project"), "current");
        assert!(panel.snapshot.as_ref().unwrap().comparison_identity, "another root must not clear");
        panel.clear_comparison_identity(&root, "other-context");
        assert!(panel.snapshot.as_ref().unwrap().comparison_identity, "another context must not clear");
        panel.clear_comparison_identity(&root, "current");
        assert!(!panel.snapshot.as_ref().unwrap().comparison_identity);
        assert!(panel.snapshot.as_ref().unwrap().comparison_error.is_none());
    }

    #[test]
    fn goal_work_refusals_name_the_goal_in_plain_words() {
        use crate::work_items::deliver::DeliveryError;
        let child = ComparisonFailure::from_delivery(DeliveryError::ItemInGoal {
            title: "Ship the bracket".into(), kind: "ticket",
        });
        assert_eq!(child.error.localized(false), (
            "This Work Item is part of the goal \u{2068}Ship the bracket\u{2069}.".to_string(),
            "Add it to the goal, then accept the goal.".to_string(),
        ));
        assert_eq!(child.error.localized(true).0,
            "此工作项属于目标 \u{2068}Ship the bracket\u{2069}。");
        assert_eq!(child.error.situation(), Situation::Refused);
        assert_eq!(child.error.details(),
            "This ticket is part of the goal ‘Ship the bracket’. Merge it into the goal, then accept the goal.");
        let work = ComparisonFailure::from_delivery(DeliveryError::GoalWorkNotAccepted {
            title: "Ship the bracket".into(),
        });
        assert_eq!(work.error.localized(false).0,
            "This change includes work of the goal \u{2068}Ship the bracket\u{2069} that has not been accepted.");
        assert_eq!(work.error.localized(true), (
            "此更改包含目标 \u{2068}Ship the bracket\u{2069} 尚未验收的工作。".to_string(),
            "请将其添加到目标中，然后验收目标。".to_string(),
        ));
        assert_eq!(work.error.situation(), Situation::Refused);
    }

    #[test]
    fn identity_refusals_stay_typed_through_the_project_wrappers() {
        let identity = || GitError::Identity("configure user.name and user.email".into());
        assert!(identity().is_identity());
        assert!(crate::work_items::ActionError::Git(identity()).is_identity());
        assert!(crate::work_items::WorkItemsError::Action(
            crate::work_items::ActionError::Git(identity())).is_identity());
        assert!(crate::work_items::store::StoreError::Action(
            crate::work_items::ActionError::Git(identity())).is_identity());
        assert!(IntegrationError::Git(identity()).is_identity());
        assert!(crate::work_items::contribution::ContributionError::Git(identity()).is_identity());
        assert!(crate::work_items::deliver::DeliveryError::Git(identity()).is_identity());
        assert!(crate::work_items::WorkItemsError::Integration(IntegrationError::Git(identity())).is_identity(),
            "an integration's identity refusal is typed through the Work Items error too");
        assert!(ComparisonFailure::from_integration(IntegrationError::Git(identity())).identity);
        assert!(!ComparisonFailure::from_integration(IntegrationError::Invalid("not identity".into())).identity);
    }

    #[test]
    fn work_items_detail_serializes_exactly_the_keys_the_host_page_declares() {
        let branch = |reference: &str, tip: &str| Branch { reference: reference.into(), tip: tip.into() };
        let target = |reference: &str, tip: &str| DeliveryTarget { reference: reference.into(), tip: tip.into(), open: false, main: false, destination: None };
        let detail = Detail {
            id: "t01".into(),
            definition: Some(Item::new("t01".into(), "ticket", "Deliver the bracket".into())),
            edit_target: Some(DefinitionPin { reference: "refs/heads/task/t01".into(), tip: "a".repeat(40) }),
            requirement_models: vec!["Bracket.sc".into()],
            requirement_error: None,
            volume_requirement: Some(VolumeRequirement {
                id: "limit".into(), title: "Volume bound".into(), path: "Bracket.sc".into(), max_mm3: 25.0,
            }),
            events: vec![Event::new("comment", "alice".into(), Some("Ready".into()))],
            locations: vec![Location { reference: "refs/heads/task/t01".into(), tip: "a".repeat(40), error: None }],
            contributions_pending: false,
            integrations: Vec::new(), integrations_error: None,
            contributions_error: None,
            contributions: vec![Contribution {
                reference: "refs/heads/work/t01/one".into(), tip: "c".repeat(40),
                label: Some("Alice".into()), author: Some("Alice Chen".into()), open: false,
            }],
            delivery_targets: vec![target("refs/heads/release", &"b".repeat(40))],
            history_targets: HistoryTargets::Ready {
                branches: vec![branch("refs/heads/release", &"b".repeat(40))],
            },
            probe_error: None,
            error: None,
        };
        let value = serde_json::to_value(&detail).unwrap();
        let keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, host_declared_keys("WorkItemsSnapshot", Some("detail")));
        assert_eq!(value["deliveryTargets"], serde_json::json!([
            {"reference": "refs/heads/release", "tip": "b".repeat(40), "open": false, "destination": null},
        ]));
        let row_keys: Vec<_> = value["contributions"][0].as_object().unwrap().keys().cloned().collect();
        assert_eq!(row_keys, host_declared_keys("WorkItemsContribution", None));
        assert_eq!(value["contributions"][0], serde_json::json!({
            "reference": "refs/heads/work/t01/one", "tip": "c".repeat(40),
            "label": "Alice", "author": "Alice Chen", "open": false,
        }));
    }

    #[test]
    fn work_items_snapshot_serializes_exactly_the_keys_the_host_page_declares() {
        let snapshot = Snapshot {
            context: "1".into(), read_version: 0, items: Vec::new(), detail: None, error: None, baseline_missing: false, create_base: None, delegation_designs: Vec::new(),
            definition_admission_error: None, definition_receipt: None, requirement_receipt: None, comment: None,
            comparison: None, comparison_error: None, comparison_identity: false, history: None, checkout: None,
            checkout_pending: false, checkout_error: None,
        };
        let value = serde_json::to_value(&snapshot).unwrap();
        let keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, host_declared_keys("WorkItemsSnapshot", None));

        let checkout = Checkout {
            root: "/home/alice/project".into(), branch: Some("refs/heads/work/t01/one".into()),
            head: "c".repeat(40), kind: "contribution", item: Some("t01".into()), key: Some("T01".into()),
            contribution: Some("one".into()), label: Some("Alice".into()),
        };
        let value = serde_json::to_value(&checkout).unwrap();
        let keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, host_declared_keys("WorkItemsCheckout", None));
        assert_eq!(value, serde_json::json!({
            "root": "/home/alice/project", "branch": "refs/heads/work/t01/one", "head": "c".repeat(40),
            "kind": "contribution", "item": "t01", "key": "T01", "contribution": "one", "label": "Alice",
        }));
    }

    #[test]
    fn panel_delivery_result_edge_successful_open_clears_pins() {
        let root = scratch_repo();
        let design = root.join("Bracket.sc");
        std::fs::write(&design, b"").unwrap();
        crate::project::attach(&design).unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "-A"]).unwrap();
        git.text(&["commit", "-qm", "project fixture"]).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let item = Item::new("t01".into(), "ticket", "Same item".into());
        let tree = git.tree_from(Some(&head), &[
            (Item::path("t01"), Some(format::item_bytes(&item).unwrap())),
        ]).unwrap();
        let commit = git.commit_object(&tree, &[head], "task item").unwrap();
        git.text(&["update-ref", "refs/heads/task/t01", &commit]).unwrap();
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "t01"));
        let request = delivery_change::Request {
            id: "id".into(), context: context.clone(), generation: "1".into(), item: "t01".into(),
            target: "refs/heads/main".into(), tip: "tip".into(), commit: "receipt".into(),
            receipt_path: "path".into(), receipt_parent: "parent".into(), receipt_undone: false,
            actor: "actor".into(), trailers: String::new(), operation: DeliveryChange::Undo,
        };
        panel.record_delivery_outcome(&request, &DeliveryChangeOutcome::Recorded {
            target: "refs/heads/main".into(), commit: "c".into(), paths: vec![],
        });
        assert_eq!(panel.delivery_results.len(), 1);
        assert!(panel.open(&context, "t01"));
        assert!(panel.delivery_results.is_empty(), "a successful same-item open must drop retained pins");
    }

    #[test]
    fn panel_delivery_result_only_accepts_a_recorded_outcome() {
        let mut panel = Panel::default();
        let request = delivery_change::Request {
            id: "id".into(), context: "1".into(), generation: "1".into(), item: "item".into(),
            target: "refs/heads/main".into(), tip: "tip".into(), commit: "receipt".into(),
            receipt_path: "path".into(), receipt_parent: "parent".into(), receipt_undone: false,
            actor: "actor".into(), trailers: String::new(), operation: DeliveryChange::Undo,
        };
        for outcome in [
            DeliveryChangeOutcome::NoChange,
            DeliveryChangeOutcome::Stale,
            DeliveryChangeOutcome::Limited,
            DeliveryChangeOutcome::Conflict { paths: vec!["a".into()] },
            DeliveryChangeOutcome::Refused { error: PageError::refused(crate::work_items::RefusalReason::Unspecified, "no"), identity: false },
            DeliveryChangeOutcome::Uncertain {
                target: "refs/heads/main".into(), commit: "c".into(), error: PageError::interrupted("lost ack"),
            },
        ] {
            panel.record_delivery_outcome(&request, &outcome);
            assert!(panel.delivery_results.is_empty(), "{outcome:?} offered an inspection");
        }
        panel.record_delivery_outcome(&request, &DeliveryChangeOutcome::Recorded {
            target: "refs/heads/main".into(), commit: "c".into(), paths: vec![],
        });
        assert_eq!(panel.delivery_results.len(), 1);
        assert_eq!(panel.delivery_results[0].commit, "c");
    }

    #[test]
    fn panel_delivery_result_fix_clears_pins_on_read_and_close() {
        let mut panel = Panel::default();
        let request = delivery_change::Request {
            id: "id".into(), context: "1".into(), generation: "1".into(), item: "item".into(),
            target: "refs/heads/main".into(), tip: "tip".into(), commit: "receipt".into(),
            receipt_path: "path".into(), receipt_parent: "parent".into(), receipt_undone: false,
            actor: "actor".into(), trailers: String::new(), operation: DeliveryChange::Undo,
        };
        let recorded = DeliveryChangeOutcome::Recorded {
            target: "refs/heads/main".into(), commit: "c".into(), paths: vec![],
        };
        panel.record_delivery_outcome(&request, &recorded);
        assert_eq!(panel.delivery_results.len(), 1);
        panel.read(None);
        assert!(panel.delivery_results.is_empty(), "read/refresh must drop retained pins");
        panel.record_delivery_outcome(&request, &recorded);
        panel.snapshot = Some(Snapshot {
            context: "1".into(), read_version: 0, items: Vec::new(), detail: None, error: None, baseline_missing: false, create_base: None, delegation_designs: Vec::new(),
            definition_admission_error: None, definition_receipt: None, requirement_receipt: None, comment: None,
            comparison: None, comparison_error: None, comparison_identity: false, history: None, checkout: None,
            checkout_pending: false, checkout_error: None,
        });
        assert!(panel.close("1"));
        assert!(panel.delivery_results.is_empty(), "close must drop retained pins");
        panel.record_delivery_outcome(&request, &recorded);
        assert!(!panel.open("1", "missing"), "the fixture has no store for a successful open");
        assert!(panel.delivery_results.is_empty(), "open must drop retained pins");
        panel.record_delivery_outcome(&request, &recorded);
        assert!(panel.refresh("1"));
        assert!(panel.delivery_results.is_empty(), "refresh must drop retained pins");
    }

    #[test]
    fn panel_delivery_result_retention_is_bounded_and_keeps_the_last_per_key() {
        let mut panel = Panel::default();
        let request = |generation: &str| delivery_change::Request {
            id: "id".into(), context: "1".into(), generation: generation.into(), item: "item".into(),
            target: "refs/heads/main".into(), tip: "tip".into(), commit: "receipt".into(),
            receipt_path: "path".into(), receipt_parent: "parent".into(), receipt_undone: false,
            actor: "actor".into(), trailers: String::new(), operation: DeliveryChange::Undo,
        };
        for index in 0..MAX_DELIVERY_RESULTS + 4 {
            panel.retain_delivery_result(
                &request(&index.to_string()), "refs/heads/main", &format!("{index:040x}"),
            );
        }
        assert_eq!(panel.delivery_results.len(), MAX_DELIVERY_RESULTS);
        let last = MAX_DELIVERY_RESULTS + 3;
        assert_eq!(panel.delivery_results.back().unwrap().generation, last.to_string());
        let replacement = request("last");
        panel.retain_delivery_result(&replacement, "refs/heads/main", "a");
        let length = panel.delivery_results.len();
        panel.retain_delivery_result(&replacement, "refs/heads/main", "b");
        assert_eq!(panel.delivery_results.len(), length);
        assert_eq!(panel.delivery_results.back().unwrap().commit, "b");
        assert_eq!(panel.delivery_results.iter().filter(|pin| pin.generation == "last").count(), 1);
    }

    #[test]
    fn requirement_receipt_is_refused_when_signed_out_and_stale_on_another_pin() {
        let root = scratch_repo();
        let design_path = root.join("Bracket.sc");
        let mut engine = solidcraft_engine::Session::default();
        engine.execute("solid.box", &serde_json::json!({"length":2, "width":3, "height":4})).unwrap();
        std::fs::write(&design_path, solidcraft_io::write_design(&engine.doc)).unwrap();
        crate::project::attach(&design_path).unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "-A"]).unwrap();
        git.text(&["commit", "-qm", "goal fixture"]).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let goal = Item::new("goal".into(), "goal", "Close bracket work".into());
        let tree = git.tree_from(Some(&head), &[
            (Item::path("goal"), Some(format::item_bytes(&goal).unwrap())),
        ]).unwrap();
        let tip = git.commit_object(&tree, std::slice::from_ref(&head), "goal").unwrap();
        git.text(&["update-ref", "refs/heads/task/goal", &tip]).unwrap();
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "goal"));
        let detail = panel.snapshot().unwrap().detail.as_ref().unwrap();
        let target = detail.edit_target.clone().unwrap();
        assert!(detail.requirement_models.contains(&"Bracket.sc".to_string()));
        let draft = AddVolumeRequirement {
            item: "goal".into(), target: target.clone(), title: "Volume bound".into(),
            path: "Bracket.sc".into(), max_mm3: 25.0,
        };
        panel.submit_requirement(&Host::default(), &context, "signed-out", draft.clone());
        let receipt = |panel: &Panel| serde_json::to_value(panel.snapshot().unwrap()).unwrap()["requirementReceipt"].clone();
        assert_eq!(receipt(&panel)["status"], "refused");
        assert!(receipt(&panel)["error"]["details"].as_str().unwrap().contains("sign in"));
        let host = Host { enabled: true, account: Some(crate::project::tickets::Person {
            account: "native-account".into(), name: "Pat".into(),
        }), ..Default::default() };
        let mut moved = draft.clone();
        moved.target.tip = "f".repeat(40);
        panel.submit_requirement(&host, &context, "moved", moved);
        assert_eq!(receipt(&panel)["status"], "stale");
        git.text(&["config", "--unset", "user.name"]).unwrap();
        git.text(&["config", "--unset", "user.email"]).unwrap();
        panel.submit_requirement(&host, &context, "no-identity", draft);
        assert_eq!(receipt(&panel)["status"], "refused", "{}", receipt(&panel));
        assert_eq!(receipt(&panel)["identity"], true, "the page gets a typed identity refusal: {}", receipt(&panel));
    }

    #[test]
    fn goal_ack_loss_reports_recorded_when_the_exact_ref_can_be_read_back() {
        goal_ack_loss(false);
    }

    #[test]
    fn goal_ack_loss_reports_uncertain_when_the_exact_ref_cannot_be_read_back() {
        goal_ack_loss(true);
    }

    fn goal_ack_loss(move_ref: bool) {
        use super::super::git::DefinitionRefError;
        let root = scratch_repo();
        let design_path = root.join("Bracket.sc");
        let mut engine = solidcraft_engine::Session::default();
        engine.execute("solid.box", &serde_json::json!({"length":2, "width":3, "height":4})).unwrap();
        let design = solidcraft_io::write_design(&engine.doc);
        std::fs::write(&design_path, &design).unwrap();
        crate::project::attach(&design_path).unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "-A"]).unwrap();
        git.text(&["commit", "-qm", "clean project fixture"]).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let mut goal = Item::new("goal".into(), "goal", "Close bracket work".into());
        goal.links.push(super::super::Link { rel: "requires".into(), id: "limit".into(), extra: Default::default() });
        let mut limit = Item::new("limit".into(), "requirement", "Volume bound".into());
        limit.extra.insert("volume_limit".into(), serde_json::json!({"path":"Bracket.sc","max_mm3":24}));
        let tree = git.tree_from(Some(&head), &[
            (Item::path("goal"), Some(format::item_bytes(&goal).unwrap())),
            (Item::path("limit"), Some(format::item_bytes(&limit).unwrap())),
        ]).unwrap();
        let expected = git.commit_object(&tree, std::slice::from_ref(&head), "eligible goal").unwrap();
        let reference = "refs/heads/task/goal";
        git.text(&["update-ref", reference, &expected]).unwrap();
        let host = Host { enabled: true, account: Some(crate::project::tickets::Person {
            account: "native-account".into(), name: "Display Name".into(),
        }), ..Default::default() };
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "goal"));
        let job = panel.begin_goal_review(&host, &context, "goal", &expected).unwrap();
        let shown = panel.complete_goal_review(&host, job.run()).unwrap();
        let job = panel.begin_goal_confirmation(&host, &context, &shown.id, "goal", &shown.tip, &shown.tree).unwrap();
        let completion = job.run();
        assert_eq!(git.resolve(reference).unwrap(), expected);
        let still_pending = completion.request.clone();
        let result = panel.complete_goal_confirmation_with(&host, completion, |git, prepared| {
            panel_goal::publish_with_ack(git, prepared, |ack| {
                // Simulate loss only after the real prepared transaction ran.
                ack.unwrap();
                if move_ref {
                    git.text(&["update-ref", reference, &expected]).unwrap();
                }
                Err(DefinitionRefError::PossiblyCommitted(GitError::Repository("lost commit acknowledgement".into())))
            })
        });
        let receipt = match result {
            GoalPublication::Recorded { receipt } if !move_ref => receipt,
            GoalPublication::Uncertain { .. } if move_ref => {
                assert_eq!(git.resolve(reference).unwrap(), expected);
                assert!(panel.refresh(&context));
                assert!(panel.begin_goal_review(&host, &context, "goal", &expected).err().unwrap().details().contains("may have been recorded"));
                return;
            }
            other => panic!("unexpected result after acknowledgement loss: {other:?}"),
        };
        assert_eq!(git.resolve(reference).unwrap(), receipt.commit);
        assert_eq!(git.parents(&receipt.commit).unwrap(), [expected.as_str()]);
        assert!(panel.begin_goal_confirmation(&host, &context, &shown.id, "goal", &shown.tip, &shown.tree).is_err());
        let replay = GoalConfirmCompletion { request: still_pending, prepared: Err(GoalPublication::Stale) };
        assert!(matches!(panel.complete_goal_confirmation_with(&host, replay, |_, _| panic!("must not publish twice")), GoalPublication::Refused { .. }));
        assert!(panel.refresh(&context));
        let history = read_goal_history(&root, "goal", &receipt.commit).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].actor_provenance, "reported_unverified");
        assert_eq!(git.resolve(reference).unwrap(), receipt.commit);
        assert_eq!(git.resolve("HEAD").unwrap(), head);
    }

    #[test]
    fn definition_refresh_requires_the_exact_commit_after_ack_loss() {
        use super::panel_definition::{PublicationEvidence, finish_publication};
        use crate::work_items::{GitError, git::DefinitionRefError};
        let root = scratch_repo();
        let design = root.join("Bracket.sc");
        std::fs::write(&design, b"").unwrap();
        crate::project::attach(&design).unwrap();
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let reference = "refs/heads/task/t01";
        let path = Item::path("t01");
        let bytes = format::item_bytes(&Item::new("t01".into(), "ticket", "Bracket".into())).unwrap();
        let tree = git.tree_from(Some(&base), &[(path.clone(), Some(bytes.clone()))]).unwrap();
        let commit = git.commit_object(&tree, std::slice::from_ref(&base), "candidate\n").unwrap();
        let other = git.commit_object(&tree, std::slice::from_ref(&base), "different commit, same bytes\n").unwrap();
        git.text(&["update-ref", reference, &commit]).unwrap();
        git.text(&["update-ref", reference, &other, &commit]).unwrap();
        let evidence = PublicationEvidence {
            item: "t01".into(), reference: reference.into(), commit: commit.clone(),
            parent: base.clone(), blob: git.hash_blob(&bytes).unwrap(), actor: "alice".into(),
        };
        let result = finish_publication(&git, evidence,
            Err(DefinitionRefError::PossiblyCommitted(GitError::Repository("lost commit acknowledgement".into()))));
        assert!(matches!(result, DefinitionResult::Uncertain { .. }));
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        let draft = CreateDefinition {
            base: DefinitionPin { reference: "refs/heads/main".into(), tip: base },
            kind: DefinitionKind::Ticket, title: "Bracket".into(), description: "".into(),
        };
        let host = Host { enabled: true, account: Some(crate::project::tickets::Person {
            account: "native-account".into(), name: "Pat".into(),
        }), ..Default::default() };
        let fingerprint = DefinitionRequest::Create(draft.clone()).fingerprint("native-account").unwrap();
        let pending = DefinitionReceipt { request: "original".into(), operation: DefinitionOperation::Create, result };
        panel.definition_receipts.insert("original".into(), (fingerprint, pending.clone()));
        panel.snapshot.as_mut().unwrap().definition_receipt = Some(pending);
        panel.submit_create(&host, &context, "original", draft.clone());
        assert!(panel.refresh(&context));
        let receipt = |panel: &Panel| serde_json::to_value(panel.snapshot().unwrap()).unwrap()["definitionReceipt"].clone();
        assert_eq!(receipt(&panel)["status"], "uncertain");
        assert_eq!(receipt(&panel)["commit"], commit);
        assert_eq!(receipt(&panel)["reference"], reference);
        assert!(receipt(&panel).get("blob").is_none());
        assert_eq!(git.refs(&["refs/heads/task"]).unwrap(), [(reference.into(), other.clone())]);
        git.text(&["update-ref", "refs/heads/same-candidate", &commit]).unwrap();
        git.text(&["update-ref", "-d", reference, &other]).unwrap();
        git.text(&["symbolic-ref", reference, "refs/heads/same-candidate"]).unwrap();
        assert!(panel.refresh(&context));
        assert_eq!(receipt(&panel)["status"], "uncertain", "an alias resolving to the exact OID is not publication evidence");
        git.text(&["symbolic-ref", "--delete", reference]).unwrap();
        git.text(&["update-ref", reference, &commit]).unwrap();
        assert!(panel.refresh(&context));
        assert_eq!(receipt(&panel)["status"], "recorded");
        assert_eq!(receipt(&panel)["commit"], commit);
        panel.submit_create(&host, &context, "original", draft);
        assert_eq!(receipt(&panel)["status"], "recorded");
        assert_eq!(git.refs(&["refs/heads/task"]).unwrap(), [(reference.into(), commit)]);
    }

    #[test]
    fn comment_published_before_cleanup_failure_gets_a_recovery_receipt() {
        let root = scratch_repo();
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let path = Item::event_path("t01", "comment-fixture");
        let bytes = format::event_bytes(&Event::new("comment", "Pat".into(), Some("Saved".into()))).unwrap();
        let tree = git.tree_from(Some(&base), &[(path.clone(), Some(bytes.clone()))]).unwrap();
        let commit = git.commit_object(&tree, &[base.clone()], "comment\n").unwrap();
        let update = RefUpdate { name: "refs/heads/main".into(), old: base, new: commit.clone() };
        let publication = CommentPublication { update, path: path.clone(), blob: git.hash_blob(&bytes).unwrap() };
        let receipt = finish_comment_publication(&git, publication, |git, update| {
            git.update_ref(&update)?;
            Err(super::super::ActionError::Verification("cleanup interrupted".into()))
        });
        assert!(matches!(receipt, CommentResult::Recorded { ref commit, needs_recovery: true } if commit == &git.resolve("HEAD").unwrap()));
        assert_eq!(git.blob("HEAD", &path).unwrap().unwrap(), bytes);
    }

    #[test]
    fn refresh_reconciles_an_uncertain_comment_without_another_write() {
        let root = scratch_repo();
        let design = root.join("Bracket.sc");
        std::fs::write(&design, b"").unwrap();
        crate::project::attach(&design).unwrap();
        let git = Git::open(&root).unwrap();
        let baseline = git.resolve("HEAD").unwrap();
        let reference = "refs/heads/task/t01";
        let item = Item::new("t01".into(), "ticket", "Bracket".into());
        let tree = git.tree_from(Some(&baseline), &[(Item::path("t01"), Some(format::item_bytes(&item).unwrap()))]).unwrap();
        let parent = git.commit_object(&tree, &[baseline], "task\n").unwrap();
        git.text(&["update-ref", reference, &parent]).unwrap();
        let path = Item::event_path("t01", "comment-fixture");
        let bytes = format::event_bytes(&Event::new("comment", "Pat".into(), Some("Saved".into()))).unwrap();
        let tree = git.tree_from(Some(&parent), &[(path.clone(), Some(bytes.clone()))]).unwrap();
        let commit = git.commit_object(&tree, &[parent.clone()], "comment\n").unwrap();
        let publication = CommentPublication {
            update: RefUpdate { name: reference.into(), old: parent.clone(), new: commit.clone() },
            path, blob: git.hash_blob(&bytes).unwrap(),
        };
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "t01"));
        let result = finish_comment_publication(&git, publication, |git, update| {
            git.text(&["update-ref", "-d", &update.name, &update.old])?;
            Err(super::super::ActionError::Verification("could not read destination".into()))
        });
        assert!(matches!(result, CommentResult::Uncertain { .. }));
        let pending = CommentReply { item: "t01".into(), request: "original".into(), result };
        panel.uncertain_items.insert((root.to_path_buf(), pending.item.clone()), pending.clone());
        panel.comment_receipts.push_back(pending.clone());
        panel.snapshot.as_mut().unwrap().comment = Some(pending);
        assert!(panel.refresh(&context));
        assert!(matches!(panel.snapshot().unwrap().comment.as_ref().unwrap().result, CommentResult::Uncertain { .. }));
        git.text(&["update-ref", reference, &commit]).unwrap();
        assert!(panel.refresh(&context));
        assert!(matches!(&panel.snapshot().unwrap().comment.as_ref().unwrap().result,
            CommentResult::Recorded { commit: recorded, needs_recovery: true } if recorded == &commit));
        assert!(panel.uncertain_items.is_empty());
        assert!(matches!(&panel.comment_receipts[0].result, CommentResult::Recorded { .. }));
        assert_eq!(git.resolve(reference).unwrap(), commit);
    }

    fn work_items_repo() -> (crate::work_items::test_support::Temp, PathBuf, Git, String) {
        let owner = scratch_repo();
        let root = owner.to_path_buf();
        std::fs::write(root.join("Bracket.sc"), b"").unwrap();
        crate::project::attach(&root.join("Bracket.sc")).unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "-A"]).unwrap();
        git.text(&["commit", "-qm", "project fixture"]).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let mut item = Item::new("t01".into(), "ticket", "Deliver the bracket".into());
        item.key = Some("T01".into());
        let tree = git.tree_from(Some(&base), &[(Item::path("t01"), Some(format::item_bytes(&item).unwrap()))]).unwrap();
        let task = git.commit_object(&tree, &[base], "task item\n").unwrap();
        git.text(&["update-ref", "refs/heads/task/t01", &task]).unwrap();
        (owner, root, git, task)
    }

    fn contribution_branch(git: &Git, task: &str, uuid: &str, label: Option<&str>) -> (String, String) {
        let mut message = String::from("Work Items: start contribution\n");
        if let Some(label) = label {
            message.push_str(&format!("\nIntCAD-Contribution-Label: {label}\n"));
        }
        let tree = git.commit_tree(task).unwrap();
        let start = git.commit_object(&tree, &[task.into()], &message).unwrap();
        let reference = format!("refs/heads/work/t01/{uuid}");
        git.text(&["update-ref", &reference, &start]).unwrap();
        (reference, start)
    }

    #[test]
    fn panel_contribution_read_of_another_project_cannot_apply_here() {
        let (_owner, first_root, first_git, first_task) = work_items_repo();
        let (_owner, second_root, second_git, second_task) = work_items_repo();
        let _ = contribution_branch(&first_git, &first_task, &format::new_id(), Some("Alice"));
        let _ = contribution_branch(&second_git, &second_task, &format::new_id(), Some("Bob"));
        let mut panel = Panel::default();
        panel.observe(Some(&first_root));
        let first_job = panel.take_read_job().expect("the first project read");
        panel.observe(Some(&second_root));
        let context = panel.context();
        assert!(panel.open(&context, "t01"));
        let second_job = panel.take_read_job().expect("the second project read");
        assert!(!panel.complete_read(first_job.run()), "a same-id item in another project was aliased");
        assert!(panel.complete_read(second_job.run()));
        let snapshot = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        assert_eq!(snapshot["detail"]["contributions"][0]["label"], "Bob", "{snapshot}");
        assert_eq!(snapshot["checkout"]["root"].as_str().unwrap(),
            std::fs::canonicalize(&second_root).unwrap().to_string_lossy());
    }

    #[test]
    fn panel_contribution_reads_report_a_limit_as_a_typed_notice_and_recover() {
        let (_owner, root, git, task) = work_items_repo();
        let _ = contribution_branch(&git, &task, &format::new_id(), Some("Alice"));
        let mut panel = Panel::default();
        panel.root = Some(root.clone());
        panel.read(Some("t01"));
        let job = panel.take_read_job().expect("a read job was scheduled");
        crate::work_items::git::reset_test_budgeted_spawn_count();
        let completion = job.run();
        let spawns = crate::work_items::git::test_budgeted_spawn_count();
        assert!(spawns > 0, "the scan did not exercise its bounded Git reads");
        assert!(spawns <= 250, "a normal scan used {spawns} commands");
        assert!(panel.complete_read(completion));

        // A real bounded command budget: the first charged spawn already exceeds its deadline.
        crate::work_items::git::set_test_spawn_cost(Duration::from_secs(61));
        panel.read(Some("t01"));
        panel.test_read_now();
        crate::work_items::git::set_test_spawn_cost(Duration::ZERO);
        let snapshot = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        assert_eq!(snapshot["detail"]["contributionsPending"], false, "{snapshot}");
        assert_eq!(snapshot["detail"]["contributionsError"]["situation"], "slow", "{snapshot}");
        assert_eq!(snapshot["detail"]["contributionsError"]["action"], "retry_read", "{snapshot}");
        assert_eq!(snapshot["detail"]["contributions"].as_array().map(Vec::len), Some(0), "{snapshot}");
        assert_eq!(snapshot["checkoutPending"], false, "{snapshot}");
        assert_eq!(snapshot["checkoutError"]["situation"], "slow", "{snapshot}");
        assert_eq!(snapshot["checkout"], serde_json::Value::Null, "{snapshot}");

        // The same path recovers on a later read with its normal budget.
        panel.read(Some("t01"));
        panel.test_read_now();
        let snapshot = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        assert_eq!(snapshot["detail"]["contributionsPending"], false, "{snapshot}");
        assert_eq!(snapshot["detail"]["contributionsError"], serde_json::Value::Null, "{snapshot}");
        assert_eq!(snapshot["detail"]["contributions"].as_array().map(Vec::len), Some(1), "{snapshot}");
        assert_eq!(snapshot["detail"]["contributions"][0]["label"], "Alice", "{snapshot}");
        assert_eq!(snapshot["checkoutPending"], false, "{snapshot}");
        assert_eq!(snapshot["checkoutError"], serde_json::Value::Null, "{snapshot}");
        assert!(snapshot["checkout"].is_object(), "{snapshot}");
    }

    #[test]
    fn a_failed_definition_read_is_a_read_error_without_recovery() {
        let (_owner, root, git, _task) = work_items_repo();
        let head = git.resolve("HEAD").unwrap();
        let tracked = git.text(&["status", "--porcelain", "--untracked-files=no"]).unwrap();
        let design = std::fs::read(root.join("Bracket.sc")).unwrap();
        // A real project fixture whose definition read fails as a typed Git command failure.
        crate::work_items::git::set_test_fail_blobs(true);
        let mut panel = Panel::default();
        panel.root = Some(root.clone());
        panel.read(Some("t01"));
        crate::work_items::git::set_test_fail_blobs(false);
        let snapshot = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        let failed = snapshot["detail"]["locations"].as_array().unwrap().iter()
            .find(|location| location["error"].is_object()).expect("the failed read is shown");
        assert_eq!(failed["error"]["situation"], "unknown", "{snapshot}");
        assert_eq!(failed["error"]["action"], "retry_read", "{snapshot}");
        assert_eq!(failed["error"]["refusal"], serde_json::Value::Null, "{snapshot}");
        assert_eq!(git.resolve("HEAD").unwrap(), head, "the failed read changed the tip");
        assert_eq!(std::fs::read(root.join("Bracket.sc")).unwrap(), design, "the failed read changed the design");
        assert_eq!(git.text(&["status", "--porcelain", "--untracked-files=no"]).unwrap(), tracked);
    }

    #[test]
    fn a_failed_partial_clone_probe_is_a_read_error_without_recovery() {
        let (_owner, root, git, _task) = work_items_repo();
        let head = git.resolve("HEAD").unwrap();
        let design = std::fs::read(root.join("Bracket.sc")).unwrap();
        crate::work_items::git::set_test_facts_disabled(true);
        // The store admission and the writable probe pass; the detail's own probe fails.
        crate::work_items::git::set_test_fail_partial_clone_after(2);
        let mut panel = Panel::default();
        panel.root = Some(root.clone());
        panel.read(Some("t01"));
        crate::work_items::git::set_test_fail_partial_clone_after(usize::MAX);
        crate::work_items::git::set_test_facts_disabled(false);
        let snapshot = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        assert_eq!(snapshot["detail"]["error"]["situation"], "unknown", "{snapshot}");
        assert_eq!(snapshot["detail"]["error"]["action"], "retry_read", "{snapshot}");
        assert_eq!(git.resolve("HEAD").unwrap(), head, "the failed read changed the tip");
        assert_eq!(std::fs::read(root.join("Bracket.sc")).unwrap(), design, "the failed read changed the design");
    }

    #[test]
    fn a_failed_destination_probe_is_shown_instead_of_an_empty_list() {
        let (_owner, root, _git, _task) = work_items_repo();
        let store = WorkItems::open(&root).unwrap();
        let discovery = store.discover().unwrap().into_iter().find(|item| item.id == "t01").unwrap();
        crate::work_items::git::set_test_fail_command_after("for-each-ref", 0);
        let view = detail(&store, &discovery, true, true);
        assert!(view.error.is_none(), "an optional probe hid the definition");
        assert_eq!(view.probe_error.as_ref().map(PageError::situation), Some(Situation::Unknown));
        assert_eq!(view.probe_error.as_ref().map(PageError::action), Some(Action::RetryRead));
        assert!(view.delivery_targets.is_empty());
    }

    #[test]
    fn a_failed_requirement_model_probe_is_shown_instead_of_an_empty_picker() {
        let root = scratch_repo();
        let design_path = root.join("Bracket.sc");
        std::fs::write(&design_path, b"fixture design\n").unwrap();
        crate::project::attach(&design_path).unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "-A"]).unwrap();
        git.text(&["commit", "-qm", "goal fixture"]).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let goal = Item::new("goal".into(), "goal", "Close bracket work".into());
        let tree = git.tree_from(Some(&head), &[(Item::path("goal"), Some(format::item_bytes(&goal).unwrap()))]).unwrap();
        let tip = git.commit_object(&tree, std::slice::from_ref(&head), "goal").unwrap();
        git.text(&["update-ref", "refs/heads/task/goal", &tip]).unwrap();
        let store = WorkItems::open(&root).unwrap();
        let discovery = store.discover().unwrap().into_iter().find(|item| item.id == "goal").unwrap();
        crate::work_items::git::set_test_fail_command_after("ls-tree", 0);
        let view = detail(&store, &discovery, true, true);
        assert!(view.requirement_models.is_empty());
        assert_eq!(view.requirement_error.as_ref().map(PageError::situation), Some(Situation::Unknown));
        assert_eq!(view.requirement_error.as_ref().map(PageError::action), Some(Action::RetryRead));
    }

    #[test]
    fn a_failed_optional_probe_keeps_the_goal_view_and_is_separate() {
        let root = scratch_repo();
        let design_path = root.join("Bracket.sc");
        std::fs::write(&design_path, b"fixture design\n").unwrap();
        crate::project::attach(&design_path).unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "-A"]).unwrap();
        git.text(&["commit", "-qm", "goal fixture"]).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let goal = Item::new("goal".into(), "goal", "Close bracket work".into());
        let tree = git.tree_from(Some(&head), &[(Item::path("goal"), Some(format::item_bytes(&goal).unwrap()))]).unwrap();
        let tip = git.commit_object(&tree, std::slice::from_ref(&head), "goal").unwrap();
        git.text(&["update-ref", "refs/heads/task/goal", &tip]).unwrap();
        let store = WorkItems::open(&root).unwrap();
        let discovery = store.discover().unwrap().into_iter().find(|item| item.id == "goal").unwrap();
        crate::work_items::git::set_test_fail_command_after("for-each-ref", 0);
        let view = detail(&store, &discovery, true, true);
        assert!(view.error.is_none(), "an optional probe hides the goal view");
        assert_eq!(view.definition.as_ref().map(|item| item.id.as_str()), Some("goal"));
        assert!(view.edit_target.is_some(), "the goal pin was lost");
        assert!(!view.locations.is_empty());
        let probe = serde_json::to_value(&view).unwrap()["probeError"].clone();
        assert_eq!(probe["situation"], "unknown", "the optional probe error is separate: {probe}");
        assert_eq!(probe["action"], "retry_read", "{probe}");
    }

    #[test]
    fn a_failed_edit_target_probe_is_shown_instead_of_silent_absence() {
        let (_owner, root, _git, _task) = work_items_repo();
        let store = WorkItems::open(&root).unwrap();
        let discovery = store.discover().unwrap().into_iter().find(|item| item.id == "t01").unwrap();
        crate::work_items::git::set_test_fail_command_after("symbolic-ref", 0);
        let view = detail(&store, &discovery, true, true);
        assert!(view.edit_target.is_none());
        assert!(view.error.is_none(), "an optional probe hid the definition");
        assert_eq!(view.probe_error.as_ref().map(PageError::situation), Some(Situation::Unknown));
        assert_eq!(view.probe_error.as_ref().map(PageError::action), Some(Action::RetryRead));
    }

    fn linked_worktree(git: &Git, revision: &str, detached: bool, tag: &str) -> (crate::work_items::test_support::Temp, PathBuf) {
        let owner = crate::work_items::test_support::Temp::new(&format!("panel-worktree-{tag}"));
        let path = owner.join("checkout");
        let path = path.to_string_lossy().into_owned();
        let mut args = vec!["worktree", "add", "--quiet"];
        if detached {
            args.push("--detach");
        }
        args.push(&path);
        args.push(revision);
        git.text(&args).unwrap();
        (owner, PathBuf::from(path))
    }

    fn remove_worktree(git: &Git, path: &Path) {
        let _ = git.text(&["worktree", "remove", "--force", path.to_str().unwrap()]);
        let _ = std::fs::remove_dir_all(path);
        let _ = git.text(&["worktree", "prune"]);
    }

    fn checkout_of(panel: &mut Panel) -> serde_json::Value {
        panel.test_read_now();
        serde_json::to_value(panel.snapshot().unwrap()).unwrap()["checkout"].clone()
    }

    #[test]
    fn panel_refresh_store_failure_never_presents_the_last_header_as_current() {
        let (_owner, _root, git, task) = work_items_repo();
        let uuid = format::new_id();
        let (reference, _) = contribution_branch(&git, &task, &uuid, Some("Alice"));
        let (_owner_path, path) = linked_worktree(&git, reference.strip_prefix("refs/heads/").unwrap(), false, "store-error");
        let mut panel = Panel::default();
        panel.observe(Some(&path));
        panel.test_read_now();
        let context = panel.context();
        let before = checkout_of(&mut panel);
        assert_eq!(before["label"], "Alice", "{before}");
        // .git stays present; exact local setup refuses a partial-clone configuration.
        git.text(&["config", "extensions.partialClone", "origin"]).unwrap();
        assert!(panel.refresh(&context));
        let snapshot = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        assert!(snapshot["error"].is_object(), "the store failure must be shown: {snapshot}");
        assert_eq!(snapshot["checkout"], serde_json::Value::Null,
            "the last verified header was presented as current after a failed refresh: {snapshot}");
        git.text(&["config", "--unset", "extensions.partialClone"]).unwrap();
        assert!(panel.refresh(&context));
        panel.test_read_now();
        let snapshot = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        assert_eq!(snapshot["error"], serde_json::Value::Null, "{snapshot}");
        assert_eq!(snapshot["checkout"]["label"], "Alice", "a valid refresh restores the label: {snapshot}");
        drop(panel);
        remove_worktree(&git, &path);
    }

    #[test]
    fn panel_close_during_a_header_refresh_keeps_reading_instead_of_promoting_it() {
        let (_owner, _root, git, task) = work_items_repo();
        let uuid = format::new_id();
        let (reference, _) = contribution_branch(&git, &task, &uuid, Some("Alice"));
        let (_owner_path, path) = linked_worktree(&git, reference.strip_prefix("refs/heads/").unwrap(), false, "close-pending");
        let mut panel = Panel::default();
        panel.observe(Some(&path));
        panel.test_read_now();
        let context = panel.context();
        let verified = checkout_of(&mut panel);
        assert_eq!(verified["label"], "Alice");
        assert!(panel.refresh(&context));
        let stale_job = panel.take_read_job().expect("the refresh read");
        let pending = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        assert_eq!(pending["checkoutPending"], true, "{pending}");
        assert!(panel.close(&context));
        let closed = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        assert_eq!(closed["detail"], serde_json::Value::Null, "{closed}");
        assert_eq!(closed["checkoutPending"], true,
            "leaving detail promoted the last header while its refresh was outstanding: {closed}");
        let fresh_job = panel.take_read_job().expect("close starts a header-only verification");
        assert!(!panel.complete_read(stale_job.run()), "the pre-close completion was applied");
        assert!(panel.complete_read(fresh_job.run()));
        let done = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        assert_eq!(done["checkoutPending"], false, "{done}");
        assert_eq!(done["checkout"]["label"], "Alice", "{done}");
        drop(panel);
        remove_worktree(&git, &path);
    }

    #[test]
    fn panel_accept_delivery_lists_no_destination_for_a_child() {
        let (_owner, root, git, ticket_tip) = work_items_repo();
        let goal = Item::new("parent-goal".into(), "goal", "Parent goal".into());
        let mut ticket = format::parse_item(&git.blob(&ticket_tip, &Item::path("t01")).unwrap().unwrap()).unwrap();
        ticket.links.push(format::Link { rel: "parent".into(), id: goal.id.clone(), extra: Default::default() });
        let tree = git.tree_from(Some(&ticket_tip), &[
            (Item::path(&goal.id), Some(format::item_bytes(&goal).unwrap())),
            (Item::path(&ticket.id), Some(format::item_bytes(&ticket).unwrap())),
        ]).unwrap();
        let child = git.commit_object(&tree, &[ticket_tip], "Link ticket to goal").unwrap();
        git.text(&["update-ref", "refs/heads/task/t01", &child]).unwrap();
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "t01"));
        panel.test_read_now();
        let state = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        assert_eq!(state["detail"]["deliveryTargets"], serde_json::json!([]),
            "panel_accept_delivery: a child's detail must not offer a destination");
    }

    #[test]
    fn panel_manual_actions_remain_distinct_after_reopening_an_assistant_conflict() {
        let (_owner, root, git, task) = work_items_repo();
        let (reference, copy) = contribution_branch(&git, &task, &format::new_id(), Some("Alice"));
        let change = |base: &str, text: &[u8]| {
            let tree = git.tree_from(Some(base), &[("notes.txt".into(), Some(text.into()))]).unwrap();
            git.commit_object(&tree, &[base.into()], "Edit notes").unwrap()
        };
        let target = "refs/heads/task/t01";
        let task_tip = change(&task, b"task\n");
        let copy_tip = change(&copy, b"copy\n");
        git.text(&["update-ref", target, &task_tip, &task]).unwrap();
        git.text(&["update-ref", &reference, &copy_tip, &copy]).unwrap();
        // The assistant prepares a comparison and releases its per-turn handle.
        let mut integration = crate::work_items::Integration::start_pinned(
            &root, (&reference, &copy_tip), (target, &task_tip),
        ).unwrap();
        integration.bind_review_item(Some("t01")).unwrap();
        assert_eq!(integration.conflicts().unwrap().len(), 1);
        let checkpoint = integration.checkpoint().unwrap();
        let path = git.git_dir().join("intcad-work-items/worktrees").join(format!("{checkpoint}.json"));
        assert!(path.is_file());

        let (_copy_owner, linked) = linked_worktree(&git, reference.strip_prefix("refs/heads/").unwrap(), false, "resume-copy");
        let mut panel = Panel::default();
        panel.observe(Some(&linked));
        let context = panel.context();
        assert!(panel.open(&context, "t01"));
        panel.test_read_now();
        let host = Host { enabled: true, account: Some(crate::project::tickets::Person {
            account: "native-account".into(), name: "Pat".into(),
        }), ..Default::default() };
        assert_eq!(serde_json::to_value(panel.snapshot().unwrap()).unwrap()["detail"]["integrations"][0]["id"], checkpoint);
        panel.open_saved_comparison(&host, &context, &checkpoint, false).unwrap();
        drop(panel);
        assert!(path.is_file(), "closing the project keeps the resumed checkpoint");

        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "t01"));
        panel.test_read_now();
        panel.start_comparison(&host, &context, &reference, &copy_tip).unwrap();
        let snapshot = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        let id = snapshot["comparison"]["id"].as_str().unwrap();
        assert_eq!(snapshot["comparison"]["formalDelivery"], false);
        panel.cancel_comparison(&context, id).unwrap();
        assert!(path.is_file(), "closing a comparison keeps its saved checkpoint");
        panel.open_saved_comparison(&host, &context, &checkpoint, true).unwrap();
        assert!(!path.exists(), "panel_manual_actions_remain_distinct: only the explicit Abandon retires the assistant's exact checkpoint");
        assert_eq!(git.resolve(target).unwrap(), task_tip, "abandoning does not publish");
        remove_worktree(&git, &linked);
    }

    #[test]
    fn panel_abandons_a_saved_comparison_pinned_to_its_checkpoint() {
        let (_owner, root, git, task) = work_items_repo();
        let (reference, copy) = contribution_branch(&git, &task, &format::new_id(), Some("Alice"));
        let change = |base: &str, text: &[u8]| {
            let tree = git.tree_from(Some(base), &[("notes.txt".into(), Some(text.into()))]).unwrap();
            git.commit_object(&tree, &[base.into()], "Edit notes").unwrap()
        };
        let target = "refs/heads/task/t01";
        let task_tip = change(&task, b"task\n");
        let copy_tip = change(&copy, b"copy\n");
        git.text(&["update-ref", target, &task_tip, &task]).unwrap();
        git.text(&["update-ref", &reference, &copy_tip, &copy]).unwrap();
        let mut integration = crate::work_items::Integration::start_pinned(
            &root, (&reference, &copy_tip), (target, &task_tip),
        ).unwrap();
        integration.bind_review_item(Some("t01")).unwrap();
        let checkpoint = integration.checkpoint().unwrap();
        // The item's own copy is open in a second window, so this checkout has no edit pin.
        let (_copy_owner, linked) = linked_worktree(&git, "task/t01", false, "abandon-copy");
        let host = Host { enabled: true, account: Some(crate::project::tickets::Person {
            account: "native-account".into(), name: "Pat".into(),
        }), ..Default::default() };
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "t01"));
        panel.test_read_now();
        let state = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        assert!(state["detail"]["editTarget"].is_null(), "the item's copy is open elsewhere");
        assert_eq!(state["detail"]["integrations"][0]["id"], checkpoint);
        panel.open_saved_comparison(&host, &context, &checkpoint, true).unwrap();
        assert!(!git.git_dir().join(format!("intcad-work-items/worktrees/{checkpoint}.json")).exists(),
            "the Abandon is pinned to the exact checkpoint, not to a definition edit");
        remove_worktree(&git, &linked);
    }

    #[test]
    fn panel_refuses_a_stale_abandon_and_side_change_and_keeps_the_import() {
        let (_owner, root, git, task) = work_items_repo();
        let (reference, copy) = contribution_branch(&git, &task, &format::new_id(), Some("Alice"));
        let change = |base: &str, text: &[u8]| {
            let tree = git.tree_from(Some(base), &[("notes.txt".into(), Some(text.into()))]).unwrap();
            git.commit_object(&tree, &[base.into()], "Edit notes").unwrap()
        };
        let target = "refs/heads/task/t01";
        let task_tip = change(&task, b"task\n");
        let copy_tip = change(&copy, b"copy\n");
        git.text(&["update-ref", target, &task_tip, &task]).unwrap();
        git.text(&["update-ref", &reference, &copy_tip, &copy]).unwrap();
        let mut integration = crate::work_items::Integration::start_pinned(
            &root, (&reference, &copy_tip), (target, &task_tip),
        ).unwrap();
        integration.bind_review_item(Some("t01")).unwrap();
        let checkpoint = integration.checkpoint().unwrap();
        let host = Host { enabled: true, account: Some(crate::project::tickets::Person {
            account: "native-account".into(), name: "Pat".into(),
        }), ..Default::default() };
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "t01"));
        panel.test_read_now();
        panel.open_saved_comparison(&host, &context, &checkpoint, false).unwrap();
        let id = serde_json::to_value(panel.snapshot().unwrap()).unwrap()["comparison"]["id"]
            .as_str().unwrap().to_owned();

        // Another window imports an edit into the same saved comparison.
        let mut other = crate::work_items::Integration::resume(&root, &checkpoint).unwrap();
        let mode = other.conflicts().unwrap().into_iter().find(|conflict| conflict.path == "notes.txt")
            .unwrap().stages[0].mode.clone();
        other.stage_validated_model("notes.txt", &mode, b"imported in another window\n").unwrap();
        other.checkpoint().unwrap();

        // The page that saw the earlier state cannot discard the import.
        assert!(panel.open_saved_comparison(&host, &context, &checkpoint, true).is_err(),
            "a stale Abandon is refused");
        assert!(git.git_dir().join(format!("intcad-work-items/worktrees/{checkpoint}.json")).is_file(),
            "the refused Abandon deleted nothing");
        // Nor can it change that file's side.
        assert!(panel.choose_comparison(&host, &context, &id, "notes.txt", "current").is_err(),
            "a stale side change is refused");
        let after = crate::work_items::Integration::resume(&root, &checkpoint).unwrap();
        assert!(after.conflicts().unwrap().iter().all(|conflict| conflict.path != "notes.txt"),
            "the imported result is still saved");
    }

    #[test]
    fn panel_saved_comparison_scan_failure_is_a_typed_read_notice() {
        let (_owner, root, git, _task) = work_items_repo();
        std::fs::create_dir_all(git.git_dir().join("intcad-work-items")).unwrap();
        std::fs::write(git.git_dir().join("intcad-work-items/worktrees"), b"not a directory").unwrap();
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "t01"));
        panel.test_read_now();
        let state = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        assert_eq!(state["detail"]["integrationsError"]["action"], "retry_read", "{state}");
        assert!(state["detail"]["integrationsError"]["situation"].is_string(), "a failed scan is a typed read notice");
        assert_eq!(state["detail"]["integrations"].as_array().map(Vec::len), Some(0),
            "an unreadable saved list is not an empty saved list");
    }

    #[test]
    fn panel_history_names_who_undid_a_delivery_and_when() {
        let (_owner, _root, git, task) = work_items_repo();
        let message = "Work Items: undo delivery abc\n\nWork-Items-Reverts: abc\nWork-Items-Actor: bob\n";
        let tree = git.commit_tree(&task).unwrap();
        let undo = git.commit_object(&tree, std::slice::from_ref(&task), message).unwrap();
        let mut event = Event::new("delivery", "alice".into(), None);
        event.extra = serde_json::from_value(serde_json::json!({
            "target": task, "source": task, "candidate": tree,
        })).unwrap();
        let receipt = HistoryReceipt::from_verified(&git, crate::work_items::deliver::Receipt {
            event, path: ".intcad/work-items/t01/events/delivery.json".into(), commit: task.clone(),
            present: true, undone: true, undo_change: Some(undo.clone()),
        }).unwrap();
        let value = serde_json::to_value(receipt).unwrap();
        assert_eq!(value["actor"], "alice", "the delivery's own actor stays recorded");
        assert_eq!(value["undoneActor"], "bob", "{value}");
        assert!(value["undoneAt"].as_str().is_some_and(|at| !at.is_empty()), "{value}");
    }

    #[test]
    fn panel_manual_actions_remain_distinct_for_goal_destination_conflicts() {
        use super::super::{Actor, Integration, kinds};
        let (_owner, root, git, task) = work_items_repo();
        let goal_ref = "refs/heads/task/goal";
        let destination = "refs/heads/release";
        let mut goal = Item::new("goal".into(), "goal", "Goal".into());
        kinds::set_goal(&mut goal, &kinds::GoalSpec {
            delivery_target: Some(destination.into()), design_path: Some("Bracket.sc".into()),
            removed_requirements: Vec::new(),
        });
        let tree = git.tree_from(Some(&task), &[
            (Item::path("goal"), Some(format::item_bytes(&goal).unwrap())),
            ("notes.txt".into(), Some(b"goal\n".to_vec())),
        ]).unwrap();
        let goal_tip = git.commit_object(&tree, std::slice::from_ref(&task), "Goal revision").unwrap();
        git.text(&["update-ref", goal_ref, &goal_tip]).unwrap();
        let tree = git.tree_from(Some(&task), &[("notes.txt".into(), Some(b"main design\n".to_vec()))]).unwrap();
        let destination_tip = git.commit_object(&tree, std::slice::from_ref(&task), "Destination revision").unwrap();
        git.text(&["update-ref", destination, &destination_tip]).unwrap();
        let mut outgoing = Integration::start(&root, goal_ref, destination).unwrap();
        outgoing.bind_review_item(Some("goal")).unwrap();
        assert_eq!(outgoing.conflicts().unwrap().len(), 1);
        let saved = outgoing.checkpoint().unwrap();
        let actor = Actor::human("native-account").unwrap();
        let error = panel_goal::AcceptanceReview::open(&root, actor, "goal", &goal_tip, || true).err().unwrap();
        assert_eq!(error.refusal(), Some(super::super::RefusalReason::ChooseEachFile));

        let host = Host { enabled: true, account: Some(crate::project::tickets::Person {
            account: "native-account".into(), name: "Pat".into(),
        }), ..Default::default() };
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "goal"));
        panel.test_read_now();
        panel.open_saved_comparison(&host, &context, &saved, false).unwrap();
        let snapshot = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        assert_eq!(snapshot["comparison"]["formalDelivery"], true);
        assert_eq!(snapshot["comparison"]["targetTip"], destination_tip);
        let id = snapshot["comparison"]["id"].as_str().unwrap();
        assert!(panel.choose_comparison(&host, &context, id, "notes.txt", "current").is_err());
        panel.close_comparison(&context, id).unwrap();
        panel.test_read_now();
        panel.open_saved_comparison(&host, &context, &saved, true).unwrap();

        let child_ref = "refs/heads/task/t01";
        let tree = git.tree_from(Some(&task), &[("notes.txt".into(), Some(b"ticket\n".to_vec()))]).unwrap();
        let child_tip = git.commit_object(&tree, &[task], "Ticket revision").unwrap();
        git.text(&["update-ref", child_ref, &child_tip]).unwrap();
        let mut incoming = Integration::start(&root, child_ref, goal_ref).unwrap();
        incoming.bind_review_item(Some("goal")).unwrap();
        assert_eq!(incoming.conflicts().unwrap().len(), 1);
        let saved = incoming.checkpoint().unwrap();
        assert!(panel.open(&context, "t01"));
        panel.test_read_now();
        assert!(panel.open_saved_comparison(&host, &context, &saved, false).is_err());
        assert!(panel.open(&context, "goal"));
        panel.test_read_now();
        panel.open_saved_comparison(&host, &context, &saved, false).unwrap();
        let snapshot = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        assert_eq!(snapshot["comparison"]["formalDelivery"], false);
        assert_eq!(snapshot["comparison"]["targetRef"], goal_ref);
        panel.cancel_comparison(&context, snapshot["comparison"]["id"].as_str().unwrap()).unwrap();

        panel.start_goal_update(&host, &context, destination, &destination_tip).unwrap();
        let snapshot = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        let comparison = &snapshot["comparison"];
        assert_eq!(comparison["targetRef"], goal_ref);
        assert_eq!(comparison["formalDelivery"], false);
        let id = comparison["id"].as_str().unwrap();
        panel.choose_comparison(&host, &context, id, "notes.txt", "current").unwrap();
        panel.prepare_comparison(&host, &context, id).unwrap();
        let snapshot = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        let candidate = snapshot["comparison"]["candidate"]["commit"].as_str().unwrap();
        panel.publish_comparison_outcome(&host, &context, id, candidate).unwrap();
        assert_eq!(git.resolve(goal_ref).unwrap(), candidate);
        assert_eq!(git.resolve(destination).unwrap(), destination_tip);
        panel_goal::AcceptanceReview::open(&root, Actor::human("native-account").unwrap(), "goal", candidate, || true)
            .map_err(|error| error.to_string()).unwrap();
    }

    #[test]
    fn panel_retained_contribution_actions_refuse_while_the_list_is_pending() {
        let (_owner, root, git, task) = work_items_repo();
        let uuid = format::new_id();
        let (reference, _) = contribution_branch(&git, &task, &uuid, Some("Alice"));
        let (_owner_path, path) = linked_worktree(&git, reference.strip_prefix("refs/heads/").unwrap(), false, "pending-row");
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "t01"));
        panel.test_read_now();
        assert!(panel.refresh(&context));
        let pending = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        assert_eq!(pending["detail"]["contributionsPending"], true, "{pending}");
        assert!(panel.contribution_copy(&context, "t01", &reference).is_err(),
            "Open accepted a retained row while its list was pending");
        let host = Host { enabled: true, account: Some(crate::project::tickets::Person {
            account: "native-account".into(), name: "Pat".into(),
        }), ..Default::default() };
        let tip = git.resolve(&reference).unwrap();
        assert!(panel.start_comparison(&host, &context, &reference, &tip).is_err(),
            "Compare accepted a retained row while its list was pending");
        panel.test_read_now();
        assert!(panel.contribution_copy(&context, "t01", &reference).is_ok(),
            "Open stays available after the list completes");
        assert!(panel.start_comparison(&host, &context, &reference, &tip).is_ok(),
            "Compare stays available after the list completes");
        drop(panel);
        remove_worktree(&git, &path);
    }

    #[test]
    fn panel_retry_read_never_discards_a_pending_joint_read() {
        let (_owner, root, git, task) = work_items_repo();
        let _ = contribution_branch(&git, &task, &format::new_id(), Some("Alice"));
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "t01"));
        let joint = panel.take_read_job().expect("the joint read");
        assert!(panel.retry_read(&context, "no-comparison").is_err(),
            "a header retry discarded the pending contribution read");
        assert!(panel.complete_read(joint.run()));
        let snapshot = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        assert_eq!(snapshot["detail"]["contributionsPending"], false,
            "retained rows were left pending forever: {snapshot}");
        assert_eq!(snapshot["detail"]["contributions"][0]["label"], "Alice", "{snapshot}");
    }

    #[test]
    fn panel_retry_read_keeps_a_live_comparison_and_refuses_stale_or_overlapping_requests() {
        let (_owner, root, git, task) = work_items_repo();
        let uuid = format::new_id();
        let (reference, start) = contribution_branch(&git, &task, &uuid, Some("Alice"));
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "t01"));
        panel.test_read_now();
        let host = Host { enabled: true, account: Some(crate::project::tickets::Person {
            account: "native-account".into(), name: "Pat".into(),
        }), ..Default::default() };
        panel.start_comparison(&host, &context, &reference, &start).unwrap();
        let comparison = serde_json::to_value(panel.snapshot().unwrap()).unwrap()["comparison"]["id"]
            .as_str().unwrap().to_string();
        assert!(panel.retry_read(&context, &comparison).is_ok());
        let job = panel.take_read_job().expect("the comparison header retry");
        assert!(panel.complete_read(job.run()));
        let snapshot = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        assert!(snapshot["comparison"].is_object(), "a header retry dropped the live comparison: {snapshot}");
        // A duplicate while another header retry is pending must not replace its request.
        assert!(panel.retry_read(&context, &comparison).is_ok());
        assert!(panel.retry_read(&context, &comparison).is_err(),
            "an overlapping header retry replaced the pending request");
        panel.test_read_now();
        panel.cancel_comparison(&context, &comparison).unwrap();
        assert!(panel.retry_read(&context, &comparison).is_err(),
            "a retry from a closed comparison was accepted");
    }

    #[test]
    fn panel_checkout_names_the_open_copy_for_each_real_worktree_kind() {
        let (_owner, root, git, task) = work_items_repo();
        let uuid = format::new_id();
        let (reference, start) = contribution_branch(&git, &task, &uuid, Some("Alice"));
        let tree = git.commit_tree(&task).unwrap();
        let output = git.output_stdin(&[
            "-c", "user.name=Bob", "-c", "user.email=bob@example.invalid",
            "commit-tree", &tree, "-p", &start, "-F", "-",
        ], b"more contribution work\n").unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let tip = String::from_utf8_lossy(&output.stdout).trim().to_string();
        git.text(&["update-ref", &reference, &tip, &start]).unwrap();
        let (_owner_contribution_path, contribution_path) = linked_worktree(&git, &reference["refs/heads/".len()..], false, "contribution");
        let (_owner_task_path, task_path) = linked_worktree(&git, "task/t01", false, "task");
        let (_owner_detached_path, detached_path) = linked_worktree(&git, &task, true, "detached");

        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let main = checkout_of(&mut panel);
        assert_eq!(main["kind"], "other");
        assert_eq!(main["branch"], "refs/heads/main");
        assert_eq!(main["item"], serde_json::Value::Null);
        assert_eq!(main["key"], serde_json::Value::Null);
        assert_eq!(main["contribution"], serde_json::Value::Null);
        assert_eq!(main["label"], serde_json::Value::Null);
        assert_eq!(main["head"], git.resolve("HEAD").unwrap());

        panel.observe(Some(&contribution_path));
        let contribution = checkout_of(&mut panel);
        assert_eq!(contribution["kind"], "contribution");
        assert_eq!(contribution["branch"], reference);
        assert_eq!(contribution["head"], tip);
        assert_eq!(contribution["item"], "t01");
        assert_eq!(contribution["key"], "T01");
        assert_eq!(contribution["contribution"], uuid);
        assert_eq!(contribution["label"], "Alice");
        assert_eq!(contribution["root"].as_str().unwrap(), std::fs::canonicalize(&contribution_path).unwrap().to_string_lossy());

        let context = panel.context();
        assert!(panel.open(&context, "t01"));
        panel.test_read_now();
        let detail = serde_json::to_value(panel.snapshot().unwrap()).unwrap()["detail"].clone();
        let row = detail["contributions"].as_array().unwrap().iter()
            .find(|row| row["reference"] == reference).expect("the open contribution is listed");
        assert_eq!(row["label"], "Alice");
        assert_eq!(row["author"], "Bob");
        assert_eq!(row["tip"], tip);
        assert_eq!(row["open"], false, "this window's own copy is not opened again: {row}");
        assert!(panel.contribution_copy(&context, "t01", &reference).is_err(),
            "the native route refuses the copy this window already has open");

        // From the main worktree the same registered copy is another copy: it may be opened.
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "t01"));
        panel.test_read_now();
        let detail = serde_json::to_value(panel.snapshot().unwrap()).unwrap()["detail"].clone();
        let row = detail["contributions"].as_array().unwrap().iter()
            .find(|row| row["reference"] == reference).expect("the registered copy is listed");
        assert_eq!(row["open"], true, "a registered copy in another worktree can be opened: {row}");
        let copy = panel.contribution_copy(&context, "t01", &reference).unwrap();
        assert_eq!(std::fs::canonicalize(&copy.directory).unwrap(), std::fs::canonicalize(&contribution_path).unwrap());

        panel.observe(Some(&task_path));
        let task_view = checkout_of(&mut panel);
        assert_eq!(task_view["kind"], "task");
        assert_eq!(task_view["branch"], "refs/heads/task/t01");
        assert_eq!(task_view["item"], "t01");
        assert_eq!(task_view["key"], "T01");
        assert_eq!(task_view["contribution"], serde_json::Value::Null);
        assert_eq!(task_view["label"], serde_json::Value::Null);

        panel.observe(Some(&detached_path));
        let detached = checkout_of(&mut panel);
        assert_eq!(detached["kind"], "detached");
        assert_eq!(detached["branch"], serde_json::Value::Null);
        assert_eq!(detached["head"], task);
        assert_eq!(detached["item"], serde_json::Value::Null);

        drop(panel);
        remove_worktree(&git, &contribution_path);
        remove_worktree(&git, &task_path);
        remove_worktree(&git, &detached_path);
    }

    #[test]
    fn panel_contribution_labels_require_one_clean_trailer_line() {
            let (_owner, root, git, task) = work_items_repo();
        let long = "x".repeat(65);
        let limit = "y".repeat(64);
        let cases = [
            (Some("Alice"), Some("Alice")),
            (Some("  Alice  "), Some("Alice")),
            (Some(long.as_str()), None),
            (Some(limit.as_str()), Some(limit.as_str())),
            (Some("Ali\u{7}ce"), None),
            (Some("Ali\u{202e}ce"), None),
            (Some("Ali\u{2066}ce"), None),
            (Some("Ali\u{2028}ce"), None),
            (Some("Ali\u{200b}ce"), None),
            (Some("Ali\u{feff}ce"), None),
            (None, None),
        ];
        let uuids: Vec<String> = cases.iter().map(|_| format::new_id()).collect();
        for (uuid, (label, _)) in uuids.iter().zip(cases) {
            contribution_branch(&git, &task, uuid, label);
        }
        let store = WorkItems::open(&root).unwrap();
        let rows = serde_json::to_value(contributions(&store, "t01", &mut ContributionCache::default()).unwrap()).unwrap();
        for (uuid, (_, expected)) in uuids.iter().zip(cases) {
            let row = rows.as_array().unwrap().iter().find(|row| row["reference"] == format!("refs/heads/work/t01/{uuid}"))
                .unwrap_or_else(|| panic!("no contribution row for {uuid}"));
            assert_eq!(row["label"].as_str(), expected, "{uuid}");
        }
    }

    #[test]
    fn panel_contribution_author_text_rejects_format_characters_and_is_capped() {
            let (_owner, root, git, task) = work_items_repo();
        let long = "x".repeat(80);
        let capped = "x".repeat(64);
        let cases = [
            ("Alice Chen", Some("Alice Chen")),
            ("Ali\u{202e}ce", None),
            ("Ali\u{2066}ce", None),
            ("Ali\u{2028}ce", None),
            ("Ali\u{200b}ce", None),
            ("Ali\u{feff}ce", None),
            ("Ali\u{7}ce", None),
            (long.as_str(), Some(capped.as_str())),
        ];
        let mut expected = Vec::new();
        for (name, author) in cases {
            let uuid = format::new_id();
            let (reference, start) = contribution_branch(&git, &task, &uuid, Some("Alice"));
            let tree = git.commit_tree(&task).unwrap();
            let commit = git.text(&[
                "-c", &format!("user.name={name}"), "-c", "user.email=hostile@example.invalid",
                "commit-tree", &tree, "-p", &start, "-m", "contribution work\n",
            ]).unwrap();
            git.text(&["update-ref", &reference, &commit, &start]).unwrap();
            expected.push((reference, author.map(str::to_string)));
        }
        let store = WorkItems::open(&root).unwrap();
        let rows = serde_json::to_value(contributions(&store, "t01", &mut ContributionCache::default()).unwrap()).unwrap();
        for (reference, author) in expected {
            let row = rows.as_array().unwrap().iter().find(|row| row["reference"] == reference)
                .unwrap_or_else(|| panic!("no contribution row for {reference}"));
            assert_eq!(row["author"].as_str().map(str::to_string), author, "{reference}");
        }
    }

    #[test]
    fn recovery_holds_are_keyed_by_root_and_survive_a_project_switch() {
        let root_a = scratch_repo();
        let root_b = scratch_repo();
        let mut panel = Panel::default();
        panel.observe(Some(&root_a));
        panel.uncertain_goals.insert((root_a.to_path_buf(), "goal".into()));
        panel.uncertain_delivery_targets.insert((root_a.to_path_buf(), "refs/heads/main".into()));
        panel.observe(Some(&root_b));
        assert!(panel.uncertain_goals.contains(&(root_a.to_path_buf(), "goal".into())),
            "switching to another project dropped root A's uncertain goal hold");
        assert!(panel.uncertain_delivery_targets.contains(&(root_a.to_path_buf(), "refs/heads/main".into())));
        // A recovery of B may only clear B's holds.
        panel.clear_recovery_holds(&root_b);
        assert!(panel.uncertain_goals.contains(&(root_a.to_path_buf(), "goal".into())),
            "a recovery of another project cleared root A's uncertain goal hold");
        assert!(panel.uncertain_delivery_targets.contains(&(root_a.to_path_buf(), "refs/heads/main".into())));
        panel.clear_recovery_holds(&root_a);
        assert!(!panel.uncertain_goals.contains(&(root_a.to_path_buf(), "goal".into())));
        assert!(panel.uncertain_delivery_targets.is_empty());
    }

    #[test]
    fn a_goal_publication_hold_uses_the_admitted_root_not_the_current_project() {
        use std::sync::Arc;
        let root_a = scratch_repo();
        let root_b = scratch_repo();
        let mut panel = Panel::default();
        panel.observe(Some(&root_b));
        let request = super::panel_goal::Request {
            id: "id".into(), context: "context".into(), item: "goal".into(),
            tip: "tip".into(), actor: "actor".into(),
            trailers: super::super::Actor::human("actor").unwrap().trailers(),
        };
        let receipt = GoalReceipt {
            commit: "commit".into(), reference: "refs/heads/task/goal".into(),
            check_path: "check".into(), closure_path: "closure".into(),
        };
        let completion = GoalPublicationCompletion {
            request,
            result: GoalPublication::Uncertain {
                receipt,
                error: PageError::interrupted("unverifiable"),
            },
            root: root_a.to_path_buf(),
            _flight: Arc::new(()),
        };
        let result = panel.complete_goal_publication(completion);
        assert!(matches!(result, GoalPublication::Uncertain { .. }));
        assert!(panel.uncertain_goals.contains(&(root_a.to_path_buf(), "goal".into())),
            "the hold was not keyed by the admitted checkout");
        assert!(!panel.uncertain_goals.contains(&(root_b.to_path_buf(), "goal".into())),
            "the current project inherited a hold from another checkout");
        panel.clear_recovery_holds(&root_a);
        assert!(panel.uncertain_goals.is_empty());
    }

    #[test]
    fn an_admitted_goal_publication_owns_its_review_and_reconciles_after_its_worker() {
        let root = scratch_repo();
        let design_path = root.join("Bracket.sc");
        let mut engine = solidcraft_engine::Session::default();
        engine.execute("solid.box", &serde_json::json!({"length":2, "width":3, "height":4})).unwrap();
        let design = solidcraft_io::write_design(&engine.doc);
        std::fs::write(&design_path, &design).unwrap();
        crate::project::attach(&design_path).unwrap();
        let git = Git::open(&root).unwrap();
        git.text(&["add", "-A"]).unwrap();
        git.text(&["commit", "-qm", "clean project fixture"]).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let mut goal = Item::new("goal".into(), "goal", "Close bracket work".into());
        goal.links.push(super::super::Link { rel: "requires".into(), id: "limit".into(), extra: Default::default() });
        let mut limit = Item::new("limit".into(), "requirement", "Volume bound".into());
        limit.extra.insert("volume_limit".into(), serde_json::json!({"path":"Bracket.sc","max_mm3":24}));
        let tree = git.tree_from(Some(&head), &[
            (Item::path("goal"), Some(format::item_bytes(&goal).unwrap())),
            (Item::path("limit"), Some(format::item_bytes(&limit).unwrap())),
        ]).unwrap();
        let reference = "refs/heads/task/goal";
        let expected = git.commit_object(&tree, std::slice::from_ref(&head), "eligible goal").unwrap();
        git.text(&["update-ref", reference, &expected]).unwrap();
        let host = Host { enabled: true, account: Some(crate::project::tickets::Person {
            account: "native-account".into(), name: "Display Name".into(),
        }), ..Default::default() };
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "goal"));
        let job = panel.begin_goal_review(&host, &context, "goal", &expected).unwrap();
        let shown = panel.complete_goal_review(&host, job.run()).unwrap();
        let job = panel.begin_goal_confirmation(&host, &context, &shown.id, "goal", &shown.tip, &shown.tree).unwrap();
        let completion = job.run();
        assert_eq!(git.resolve(reference).unwrap(), expected, "preparation must not publish");
        let publication = panel.begin_goal_publication(&host, completion).unwrap();
        assert_eq!(git.resolve(reference).unwrap(), expected, "admission must not publish on the owner");
        assert!(panel.begin_goal_review(&host, &context, "goal", &expected).is_err(),
            "a second review must not compete with the admitted publication");
        let result = panel.complete_goal_publication(publication.run());
        assert!(matches!(result, GoalPublication::Recorded { .. }), "{result:?}");
        assert_ne!(git.resolve(reference).unwrap(), expected);
    }

    #[test]
    fn contribution_scan_reads_every_git_command_through_one_bounded_handle() {
        use super::super::git::{reset_test_budgeted_spawn_count, reset_test_spawn_count, test_budgeted_spawn_count, test_spawn_count};
            let (_owner, root, git, task) = work_items_repo();
        for _ in 0..3 {
            contribution_branch(&git, &task, &format::new_id(), Some("Alice"));
        }
        let store = WorkItems::open(&root).unwrap();
        reset_test_spawn_count();
        reset_test_budgeted_spawn_count();
        let rows = contributions(&store, "t01", &mut ContributionCache::default()).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(
            test_budgeted_spawn_count(),
            test_spawn_count(),
            "the owner-thread contribution scan ran a Git command without its bounded handle",
        );
        assert!(test_spawn_count() > 1, "the scan did not exercise its Git reads");
    }

    #[test]
    fn panel_contribution_label_survives_publish_close_and_refresh() {
        let (_owner, root, git, task) = work_items_repo();
        let uuid = format::new_id();
        let (reference, start) = contribution_branch(&git, &task, &uuid, Some("Alice"));
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "t01"));
        panel.test_read_now();
        let host = Host { enabled: true, account: Some(crate::project::tickets::Person {
            account: "native-account".into(), name: "Pat".into(),
        }), ..Default::default() };
        panel.start_comparison(&host, &context, &reference, &start).unwrap();
        let comparison = serde_json::to_value(panel.snapshot().unwrap()).unwrap()["comparison"].clone();
        let id = comparison["id"].as_str().unwrap().to_string();
        panel.prepare_comparison(&host, &context, &id).unwrap();
        let candidate = serde_json::to_value(panel.snapshot().unwrap()).unwrap()["comparison"]["candidate"]["commit"]
            .as_str().unwrap().to_string();
        panel.publish_comparison(&host, &context, &id, &candidate).unwrap();
        // Closing a published comparison rereads the snapshot.
        panel.cancel_comparison(&context, &id).unwrap();
        let task_tip = git.resolve("refs/heads/task/t01").unwrap();
        assert_ne!(task_tip, task, "publishing advanced the task branch");
        assert!(git.text(&["merge-base", "--is-ancestor", &start, &task_tip]).is_ok(), "the task contains the start commit");
        panel.test_read_now();
        let detail = serde_json::to_value(panel.snapshot().unwrap()).unwrap()["detail"].clone();
        let row = detail["contributions"].as_array().unwrap().iter()
            .find(|row| row["reference"] == reference).expect("the published contribution is still listed");
        assert_eq!(row["label"], "Alice", "the label is read from the start commit after publication: {detail}");
        assert_eq!(row["author"], "IntCAD Test");
        assert_eq!(row["open"], false, "an orphan contribution branch has no Open");
        assert!(detail["error"].is_null(), "an orphan ref is a normal row, not an error: {detail}");
    }

    #[test]
    fn panel_contribution_rows_open_only_a_registered_copy_with_its_design() {
        let (_owner, root, git, task) = work_items_repo();
        let uuid = format::new_id();
        let (reference, _) = contribution_branch(&git, &task, &uuid, Some("Alice"));
        let (_owner_path, path) = linked_worktree(&git, reference.strip_prefix("refs/heads/").unwrap(), false, "open-row");
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "t01"));
        panel.test_read_now();
        let detail = serde_json::to_value(panel.snapshot().unwrap()).unwrap()["detail"].clone();
        let row = detail["contributions"].as_array().unwrap().iter()
            .find(|row| row["reference"] == reference).expect("the registered copy is listed");
        assert_eq!(row["open"], true, "{detail}");
        let copy = panel.contribution_copy(&context, "t01", &reference).unwrap();
        assert_eq!(std::fs::canonicalize(&copy.directory).unwrap(), std::fs::canonicalize(&path).unwrap());
        assert_eq!(std::fs::canonicalize(&copy.design).unwrap(), std::fs::canonicalize(path.join("Bracket.sc")).unwrap());
        assert!(panel.contribution_copy(&context, "t01", "refs/heads/work/t01/not-a-uuid").is_err(),
            "a reference the page invented is refused");

        std::fs::remove_file(path.join("Bracket.sc")).unwrap();
        panel.refresh(&context);
        panel.test_read_now();
        let detail = serde_json::to_value(panel.snapshot().unwrap()).unwrap()["detail"].clone();
        let row = detail["contributions"].as_array().unwrap().iter()
            .find(|row| row["reference"] == reference).unwrap();
        assert_eq!(row["open"], false, "a copy without its design cannot be opened: {detail}");
        assert!(panel.contribution_copy(&context, "t01", &reference).is_err());

        drop(panel);
        remove_worktree(&git, &path);
    }

    #[test]
    fn panel_does_not_open_the_contribution_the_main_worktree_has_checked_out() {
        let (_owner, root, git, task) = work_items_repo();
        let uuid = format::new_id();
        let (reference, _) = contribution_branch(&git, &task, &uuid, Some("Alice"));
        git.text(&["checkout", "-q", reference.strip_prefix("refs/heads/").unwrap()]).unwrap();
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "t01"));
        panel.test_read_now();
        let detail = serde_json::to_value(panel.snapshot().unwrap()).unwrap()["detail"].clone();
        let row = detail["contributions"].as_array().unwrap().iter()
            .find(|row| row["reference"] == reference).expect("the checked-out contribution is listed");
        assert_eq!(row["open"], false, "the main worktree is this window's own copy: {row}");
        assert!(panel.contribution_copy(&context, "t01", &reference).is_err(),
            "the native route refuses this window's own checkout");

        drop(panel);
        git.text(&["checkout", "-q", "main"]).unwrap();
    }

    #[test]
    fn panel_checkout_does_not_claim_a_work_item_for_foreign_refs() {
        let (_owner, root, git, task) = work_items_repo();
        let check = |git: &Git, branch: &str| {
            git.text(&["checkout", "-q", branch]).unwrap();
            let mut panel = Panel::default();
            panel.observe(Some(&root));
            checkout_of(&mut panel)
        };
        for branch in ["task/notes", "work/t01", "work/t01/x/y"] {
            git.text(&["update-ref", &format!("refs/heads/{branch}"), &task]).unwrap();
            let checkout = check(&git, branch);
            assert_eq!(checkout["kind"], "other", "{branch}: {checkout}");
            assert_eq!(checkout["branch"], format!("refs/heads/{branch}"), "{branch}");
            assert_eq!(checkout["item"], serde_json::Value::Null, "{branch}: {checkout}");
            assert_eq!(checkout["key"], serde_json::Value::Null, "{branch}");
            assert_eq!(checkout["contribution"], serde_json::Value::Null, "{branch}");
            git.text(&["checkout", "-q", "main"]).unwrap();
            git.text(&["update-ref", "-d", &format!("refs/heads/{branch}")]).unwrap();
        }
        let uuid = format::new_id();
        let contribution = format!("refs/heads/work/t01/{uuid}");
        for reference in ["refs/heads/work/t01/feature", contribution.as_str()] {
            git.text(&["update-ref", reference, &task]).unwrap();
        }
        let foreign = check(&git, "work/t01/feature");
        assert_eq!(foreign["kind"], "other", "{foreign}");
        assert_eq!(foreign["item"], serde_json::Value::Null, "{foreign}");
        let own = check(&git, contribution.trim_start_matches("refs/heads/"));
        assert_eq!(own["kind"], "contribution", "{own}");
        assert_eq!(own["item"], "t01", "{own}");
        assert_eq!(own["contribution"], uuid, "{own}");
        git.text(&["checkout", "-q", "main"]).unwrap();
    }

    #[test]
    fn identity_refusals_are_typed_on_definition_and_comment_receipts() {
        let (_owner, root, git, task) = work_items_repo();
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        let host = Host { enabled: true, account: Some(crate::project::tickets::Person {
            account: "native-account".into(), name: "Pat".into(),
        }), ..Default::default() };
        let base = git.resolve("HEAD").unwrap();
        git.text(&["config", "--unset", "user.name"]).unwrap();
        git.text(&["config", "--unset", "user.email"]).unwrap();

        let draft = CreateDefinition {
            base: DefinitionPin { reference: "refs/heads/main".into(), tip: base },
            kind: DefinitionKind::Ticket, title: "Typed identity".into(), description: String::new(),
        };
        panel.submit_create(&host, &context, "identity-create", draft);
        let receipt = |panel: &Panel| serde_json::to_value(panel.snapshot().unwrap()).unwrap()["definitionReceipt"].clone();
        assert_eq!(receipt(&panel)["status"], "refused", "{}", receipt(&panel));
        assert_eq!(receipt(&panel)["identity"], true, "the page gets a typed identity refusal: {}", receipt(&panel));

        assert!(panel.open(&context, "t01"));
        panel.submit_comment(&host, &context, "t01", &task, "identity-comment", "a comment");
        let comment = serde_json::to_value(panel.snapshot().unwrap()).unwrap()["comment"].clone();
        assert_eq!(comment["status"], "refused", "{comment}");
        assert_eq!(comment["identity"], true, "the page gets a typed identity refusal: {comment}");
    }

    #[test]
    fn panel_checkout_is_the_checkout_not_the_open_history_or_comparison() {
        let (_owner, root, git, task) = work_items_repo();
        let uuid = format::new_id();
        let (reference, start) = contribution_branch(&git, &task, &uuid, Some("Alice"));
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "t01"));
        let before = checkout_of(&mut panel);
        assert_eq!(before["kind"], "other");

        let job = panel.begin_history_targets(&context, "t01").unwrap();
        assert!(panel.complete_history_targets(job.run()));
        assert_eq!(checkout_of(&mut panel), before);
        let job = panel.begin_history(&context, "t01", &WorkItems::task_ref_for("t01"), &task).unwrap();
        assert_eq!(checkout_of(&mut panel), before);
        super::super::git::reset_test_spawn_count();
        let completed = panel.complete_history(job.run());
        let history_spawns = super::super::git::test_spawn_count();
        assert!(completed);
        assert!(history_spawns > 0 && history_spawns <= 9,
            "the delivery-history fixture spawn count grew: {history_spawns}");
        assert_eq!(checkout_of(&mut panel), before);

        let host = Host { enabled: true, account: Some(crate::project::tickets::Person {
            account: "native-account".into(), name: "Pat".into(),
        }), ..Default::default() };
        panel.start_comparison(&host, &context, &reference, &start).unwrap();
        assert_eq!(checkout_of(&mut panel), before);

        drop(panel);
    }
}
