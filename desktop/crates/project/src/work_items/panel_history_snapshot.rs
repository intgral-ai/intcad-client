//! Immutable delivery snapshots. Jobs have no live document or publication authority.

use std::{collections::BTreeSet, path::Path, sync::{Arc, Weak}, time::{Duration, Instant}};

use serde::Serialize;
use solidcraft_engine::render::{Camera, Scene};

use super::{Event, Git, GitError, Item, check, format, panel_goal, panel_preview};
use super::panel_history_change::DeliveryChange;

const MAX_ENTRIES: usize = 4096;
const MAX_MODELS: usize = 64;
const MAX_NOTICES: usize = 64;
const MAX_ACTIVITY: usize = 128;
const MAX_RESULT_EVIDENCE: usize = 32;
// Each evidence row gets its own fresh read budget so the declared evidence
// bound is reachable. Exhausting that row budget is reported for that row, not
// for the whole result view.
const EVIDENCE_ROW_COMMANDS: usize = 2048;
const EVIDENCE_WORK_ROWS: usize = 48;
const EVIDENCE_TOTAL_SECONDS: u64 = 60;

#[derive(Clone, Copy)]
struct EvidenceLimits {
    max_rows: usize,
    until: Instant,
}

impl Default for EvidenceLimits {
    fn default() -> Self {
        Self {
            max_rows: EVIDENCE_WORK_ROWS,
            until: Instant::now() + Duration::from_secs(EVIDENCE_TOTAL_SECONDS),
        }
    }
}
const MAX_RECORD_BYTES: u64 = 128 * 1024;
const MAX_RECORD_TOTAL: usize = 1024 * 1024;
// The existing bounded exact-object reader has a 1 MiB per-command output cap.
const MAX_MODEL_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DeliverySnapshotError {
    Stale,
    Busy,
    Limited { error: super::PageError },
    Incomplete { error: super::PageError },
    Unsupported { error: super::PageError },
    Refused { error: super::PageError },
}

impl DeliverySnapshotError {
    fn limited(error: impl Into<String>) -> Self {
        Self::Limited { error: super::PageError::new(super::Situation::Slow, error) }
    }
    pub(super) fn incomplete(error: impl Into<String>) -> Self {
        Self::Incomplete { error: super::PageError::new(super::Situation::Slow, error) }
    }
    fn unsupported(error: impl Into<String>) -> Self {
        Self::Unsupported { error: super::PageError::new(super::Situation::ProjectUnusable, error) }
    }
    pub(super) fn refused(reason: super::RefusalReason, error: impl Into<String>) -> Self {
        Self::Refused { error: super::PageError::refused(reason, error) }
    }
}

impl From<GitError> for DeliverySnapshotError {
    fn from(error: GitError) -> Self {
        match error {
            GitError::ReadLimited => Self::limited("the local delivery snapshot exceeded its Git read budget"),
            _ => Self::Incomplete { error: super::PageError::of_git_read(&error) },
        }
    }
}

type Result<T> = std::result::Result<T, DeliverySnapshotError>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliverySnapshotRequest {
    pub id: String,
    pub context: String,
    pub generation: String,
    pub item: String,
    pub commit: String,
    pub receipt_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliverySnapshotModel {
    pub path: String,
    pub mode: String,
    pub object: String,
}

#[derive(Serialize)]
pub struct DeliverySnapshotActivity {
    pub path: String,
    pub event: Event,
}

/// Findings for model-like paths whose type could not be certified. No notice
/// ever becomes a selectable model pin.
#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DeliverySnapshotNotice {
    Limited { path: String, reason: DeliverySnapshotNoticeReason },
    Unclassified { path: String, reason: DeliverySnapshotNoticeReason },
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliverySnapshotNoticeReason {
    JsonBlobSize,
    JsonParserLimit,
    JsonUnreadable,
}

#[derive(Serialize)]
pub struct DeliverySnapshotView {
    pub request: DeliverySnapshotRequest,
    pub definition: Item,
    pub activity: Vec<DeliverySnapshotActivity>,
    pub models: Vec<DeliverySnapshotModel>,
    pub notices: Vec<DeliverySnapshotNotice>,
    /// Additional notices were omitted; the model inventory was not truncated.
    #[serde(rename = "noticesOverflow")]
    pub notices_overflow: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryResultRequest {
    pub id: String,
    pub context: String,
    pub generation: String,
    pub item: String,
    pub target: String,
    pub receipt_path: String,
    #[serde(flatten)]
    pub operation: DeliveryChange,
    /// The reviewed tip this result was prepared against.
    pub parent: String,
    /// The exact recorded result commit; never a ref, tag or live tip.
    pub commit: String,
}

/// The reviewed change, not the current tree. A one-file restore is labelled
/// partial so the view cannot present it as a whole undo.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryResultHeader {
    #[serde(flatten)]
    pub operation: DeliveryChange,
    pub partial: bool,
    pub parent: String,
    pub commit: String,
    pub paths: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryResultEvidence {
    pub path: String,
    pub kind: String,
    pub actor: String,
    pub actor_provenance: &'static str,
    pub candidate: Option<String>,
    pub requirement: Option<String>,
    pub applicability: check::VolumeVerification,
}

#[derive(Serialize)]
pub struct DeliveryResultView {
    pub request: DeliveryResultRequest,
    pub header: DeliveryResultHeader,
    /// Absent when an undo restored a tree from before the item existed.
    pub definition: Option<Item>,
    pub activity: Vec<DeliverySnapshotActivity>,
    pub models: Vec<DeliverySnapshotModel>,
    pub notices: Vec<DeliverySnapshotNotice>,
    /// Additional notices were omitted; the model inventory was not truncated.
    #[serde(rename = "noticesOverflow")]
    pub notices_overflow: bool,
    /// Only recorded portable volume checks and goal closures are interpreted.
    pub evidence: Vec<DeliveryResultEvidence>,
    /// Additional evidence rows were omitted; the shown rows are the most
    /// applicable within the bound. The model list is unaffected.
    #[serde(rename = "evidenceOverflow")]
    pub evidence_overflow: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryResultModelRequest {
    pub id: String,
    pub result: DeliveryResultRequest,
    pub model: DeliverySnapshotModel,
}

/// A view-owned camera and scene; no writable Engine session or document path.
pub struct DeliveryResultGeometry {
    pub request: DeliveryResultModelRequest,
    pub camera: Camera,
    pub scene: Scene,
}

#[derive(Serialize)]
pub struct DeliveryResultPicture {
    pub request: DeliveryResultModelRequest,
    pub png: String,
}

impl DeliveryResultGeometry {
    /// Capture using the installed renderer. Call on the renderer's owning thread.
    pub fn picture(self) -> std::result::Result<DeliveryResultPicture, String> {
        let png = panel_preview::capture_picture(&self.scene, &self.camera)?;
        Ok(DeliveryResultPicture { request: self.request, png })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DeliverySnapshotModelRequest {
    pub id: String,
    pub snapshot: DeliverySnapshotRequest,
    pub model: DeliverySnapshotModel,
}

/// A view-owned camera and scene; no writable Engine session or document path.
pub struct DeliverySnapshotGeometry {
    pub request: DeliverySnapshotModelRequest,
    pub camera: Camera,
    pub scene: Scene,
}

#[derive(Serialize)]
pub struct DeliverySnapshotPicture {
    pub request: DeliverySnapshotModelRequest,
    pub png: String,
}

impl DeliverySnapshotGeometry {
    /// Capture using the installed renderer. Call on the renderer's owning thread.
    pub fn picture(self) -> std::result::Result<DeliverySnapshotPicture, String> {
        let png = panel_preview::capture_picture(&self.scene, &self.camera)?;
        Ok(DeliverySnapshotPicture { request: self.request, png })
    }
}

#[derive(Default)]
pub(super) struct SnapshotState {
    pub(super) flight: Weak<()>,
    pub(super) pending: Option<DeliverySnapshotRequest>,
    pub(super) inventory: Option<(DeliverySnapshotRequest, Vec<DeliverySnapshotModel>)>,
    pub(super) selected: Option<DeliverySnapshotModelRequest>,
}

impl SnapshotState {
    pub(super) fn clear(&mut self) -> bool {
        let open = self.pending.take().is_some() | self.inventory.take().is_some() | self.selected.take().is_some();
        // Closing the view revokes a completion, but does not free a still-running worker.
        open
    }
}

#[derive(Default)]
pub(super) struct ResultState {
    pub(super) flight: Weak<()>,
    pub(super) pending: Option<DeliveryResultRequest>,
    pub(super) inventory: Option<(DeliveryResultRequest, Vec<DeliverySnapshotModel>)>,
    pub(super) selected: Option<DeliveryResultModelRequest>,
}

impl ResultState {
    pub(super) fn clear(&mut self) -> bool {
        self.pending.take().is_some() | self.inventory.take().is_some() | self.selected.take().is_some()
    }
}

pub struct DeliverySnapshotJob {
    pub(super) git: Git,
    pub(super) request: DeliverySnapshotRequest,
    pub(super) _flight: Arc<()>,
}

pub struct DeliverySnapshotCompletion {
    pub(super) request: DeliverySnapshotRequest,
    pub(super) result: Result<DeliverySnapshotView>,
}

impl DeliverySnapshotRequest {
    pub fn unavailable(self) -> DeliverySnapshotCompletion {
        DeliverySnapshotCompletion { request: self, result: Err(DeliverySnapshotError::incomplete("the delivery snapshot worker is unavailable")) }
    }
}

impl DeliverySnapshotJob {
    pub fn request(&self) -> &DeliverySnapshotRequest { &self.request }

    pub fn run(self) -> DeliverySnapshotCompletion {
        let result = local_read(&self.git).and_then(|git| inventory(&git, &self.request));
        DeliverySnapshotCompletion { request: self.request, result }
    }
}

pub struct DeliverySnapshotModelJob {
    pub(super) git: Git,
    pub(super) request: DeliverySnapshotModelRequest,
    pub(super) _flight: Arc<()>,
}

pub struct DeliverySnapshotModelCompletion {
    pub(super) request: DeliverySnapshotModelRequest,
    pub(super) result: Result<DeliverySnapshotGeometry>,
}

impl DeliverySnapshotModelRequest {
    pub fn unavailable(self) -> DeliverySnapshotModelCompletion {
        DeliverySnapshotModelCompletion { request: self, result: Err(DeliverySnapshotError::incomplete("the delivery model worker is unavailable")) }
    }
}

impl DeliverySnapshotModelJob {
    pub fn request(&self) -> &DeliverySnapshotModelRequest { &self.request }

    pub fn run(self) -> DeliverySnapshotModelCompletion {
        let result = local_read(&self.git).and_then(|git| model_geometry(&git, &self.request));
        DeliverySnapshotModelCompletion { request: self.request, result }
    }
}

pub struct DeliveryResultJob {
    pub(super) git: Git,
    pub(super) request: DeliveryResultRequest,
    pub(super) _flight: Arc<()>,
}

pub struct DeliveryResultCompletion {
    pub(super) request: DeliveryResultRequest,
    pub(super) result: Result<DeliveryResultView>,
}

impl DeliveryResultRequest {
    pub fn unavailable(self) -> DeliveryResultCompletion {
        DeliveryResultCompletion { request: self, result: Err(DeliverySnapshotError::incomplete("the delivery result worker is unavailable")) }
    }
}

impl DeliveryResultJob {
    pub fn request(&self) -> &DeliveryResultRequest { &self.request }

    pub fn run(self) -> DeliveryResultCompletion {
        let result = local_read(&self.git).and_then(|git| result_inventory(&git, &self.request));
        DeliveryResultCompletion { request: self.request, result }
    }
}

pub struct DeliveryResultModelJob {
    pub(super) git: Git,
    pub(super) request: DeliveryResultModelRequest,
    pub(super) _flight: Arc<()>,
}

pub struct DeliveryResultModelCompletion {
    pub(super) request: DeliveryResultModelRequest,
    pub(super) result: Result<DeliveryResultGeometry>,
}

impl DeliveryResultModelRequest {
    pub fn unavailable(self) -> DeliveryResultModelCompletion {
        DeliveryResultModelCompletion { request: self, result: Err(DeliverySnapshotError::incomplete("the delivery result model worker is unavailable")) }
    }
}

impl DeliveryResultModelJob {
    pub fn request(&self) -> &DeliveryResultModelRequest { &self.request }

    pub fn run(self) -> DeliveryResultModelCompletion {
        let result = local_read(&self.git).and_then(|git| model_geometry_at(&git, &self.request.result.commit, &self.request.model)
            .map(|(camera, scene)| DeliveryResultGeometry { request: self.request.clone(), camera, scene }));
        DeliveryResultModelCompletion { request: self.request, result }
    }
}

fn local_read(git: &Git) -> Result<Git> {
    // The snapshot classifies every delivered file; its 60 s budget needs the wider command
    // room (the goal review's command cap is for a different job).
    let git = git.bounded_reads(Instant::now() + Duration::from_secs(60), 2048);
    if git.is_partial_clone()? {
        return Err(DeliverySnapshotError::incomplete("the delivery snapshot requires a complete local object store; no fetch was attempted"));
    }
    Ok(git)
}

struct SnapshotInventory {
    // A recorded undo can restore a tree before the item's definition existed.
    // The receipt view still requires it; the result view reports the absence.
    definition: Option<Item>,
    activity: Vec<DeliverySnapshotActivity>,
    models: Vec<DeliverySnapshotModel>,
    notices: Vec<DeliverySnapshotNotice>,
    notices_overflow: bool,
}

fn inventory(git: &Git, request: &DeliverySnapshotRequest) -> Result<DeliverySnapshotView> {
    let inventory = read_inventory(git, &request.item, &request.commit, Some(&request.receipt_path))?;
    let definition = inventory.definition
        .ok_or_else(|| DeliverySnapshotError::incomplete("the selected Work Item has no definition in the pinned delivery"))?;
    Ok(DeliverySnapshotView {
        request: request.clone(),
        definition,
        activity: inventory.activity,
        models: inventory.models,
        notices: inventory.notices,
        notices_overflow: inventory.notices_overflow,
    })
}

/// The one exact pinned tree reader for receipts and recorded results. Both
/// callers use the same entry, model, activity and byte bounds.
fn read_inventory(
    git: &Git, item_id: &str, commit: &str, receipt_path: Option<&str>,
) -> Result<SnapshotInventory> {
    let incomplete = || DeliverySnapshotError::incomplete("could not read the pinned delivery tree");
    let output = git.output(&["ls-tree", "-r", "-t", "-z", "--full-tree", commit])?;
    if !output.status.success() || !output.stderr.is_empty() {
        return Err(incomplete());
    }
    let tree = std::str::from_utf8(&output.stdout).map_err(|_| incomplete())?;
    if !tree.is_empty() && !tree.ends_with('\0') { return Err(incomplete()); }
    let definition_path = Item::path(item_id);
    let event_dir = Item::event_dir(item_id);
    let event_prefix = format!("{event_dir}/");
    let mut definition = None;
    let mut activity = Vec::new();
    let mut models = Vec::new();
    let mut notices = Vec::new();
    let mut notices_overflow = false;
    let mut seen = BTreeSet::new();
    let mut record_total = 0;
    for (i, entry) in tree.split_terminator('\0').enumerate() {
        if i == MAX_ENTRIES { return Err(DeliverySnapshotError::limited("too many entries in the pinned delivery tree")); }
        let (metadata, path) = entry.split_once('\t').ok_or_else(incomplete)?;
        let mut fields = metadata.split_whitespace();
        let (Some(mode), Some(kind), Some(object), None) = (fields.next(), fields.next(), fields.next(), fields.next())
            else { return Err(incomplete()); };
        if path.is_empty() || !seen.insert(path) || object.len() != commit.len()
            || !object.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(incomplete());
        }
        let regular = kind == "blob" && panel_preview::regular_mode(mode);
        if path == event_dir && kind != "tree" {
            return Err(DeliverySnapshotError::incomplete("the pinned activity directory is not a Git tree"));
        }
        if path == definition_path || path.starts_with(&event_prefix) {
            if !regular { return Err(DeliverySnapshotError::incomplete("a pinned Work Item record is not a regular file")); }
            if path != definition_path && activity.len() == MAX_ACTIVITY {
                return Err(DeliverySnapshotError::limited("too many activity records in the pinned delivery"));
            }
            let bytes = read_blob(git, object, MAX_RECORD_BYTES)?;
            record_total += bytes.len();
            if record_total > MAX_RECORD_TOTAL { return Err(DeliverySnapshotError::limited("the pinned Work Item records exceed the total byte limit")); }
            if path == definition_path {
                let item = format::parse_item(&bytes).map_err(record_error)?;
                if item.id != item_id { return Err(DeliverySnapshotError::incomplete("the pinned Work Item definition has a different identity")); }
                if item.v != format::SCHEMA_VERSION || !format::KINDS.contains(&item.kind.as_str()) {
                    return Err(DeliverySnapshotError::unsupported("the pinned Work Item definition uses an unsupported schema or kind"));
                }
                definition = Some(item);
            } else {
                let event_id = format::event_id(path, item_id).ok_or_else(|| DeliverySnapshotError::incomplete("invalid pinned activity path"))?;
                format::safe_id(&event_id).map_err(record_error)?;
                let event = format::parse_event(&bytes).map_err(record_error)?;
                if event.v != format::SCHEMA_VERSION { return Err(DeliverySnapshotError::unsupported("the pinned activity uses an unsupported schema")); }
                activity.push(DeliverySnapshotActivity { path: path.into(), event });
            }
            continue;
        }
        if path == ".intcad" || path.starts_with(".intcad/") || kind == "tree" { continue; }
        let explicit = solidcraft_io::is_design_container_path(Path::new(path)) || solidcraft_io::is_drawing_path(path);
        let row = if explicit {
            InventoryRow::Model
        } else {
            if !regular || !solidcraft_io::is_design_path(path) { continue; }
            classify_json(git, path, object)?
        };
        match row {
            InventoryRow::Ordinary => continue,
            InventoryRow::Notice(notice) => {
                if notices.len() == MAX_NOTICES {
                    notices_overflow = true;
                } else {
                    notices.push(notice);
                }
            }
            InventoryRow::Model => {
                if models.len() == MAX_MODELS {
                    return Err(DeliverySnapshotError::limited("too many model paths in the pinned delivery"));
                }
                models.push(DeliverySnapshotModel { path: path.into(), mode: mode.into(), object: object.into() });
            }
        }
    }
    if let Some(receipt_path) = receipt_path
        && !activity.iter().any(|row| row.path == receipt_path && row.event.kind == "delivery")
    {
        return Err(DeliverySnapshotError::incomplete("the selected receipt is missing from the pinned activity"));
    }
    Ok(SnapshotInventory { definition, activity, models, notices, notices_overflow })
}

fn result_inventory(git: &Git, request: &DeliveryResultRequest) -> Result<DeliveryResultView> {
    let commit = check::exact_commit(git, &request.commit).map_err(result_check_error)?;
    if git.parents(&commit)? != [request.parent.clone()] {
        return Err(DeliverySnapshotError::incomplete(
            "the recorded result is not a single-parent change from the reviewed tip",
        ));
    }
    let changes = super::panel_history_change::delta(git, &request.parent, &commit)
        .map_err(DeliverySnapshotError::from)?;
    match &request.operation {
        DeliveryChange::Undo if changes.is_empty() => {
            return Err(DeliverySnapshotError::incomplete("the recorded undo has no changed paths"));
        }
        DeliveryChange::Restore { path, .. }
            if changes.len() != 1 || &changes[0].path != path =>
        {
            return Err(DeliverySnapshotError::incomplete(
                "the recorded one-file restore did not change exactly the selected path",
            ));
        }
        DeliveryChange::Undo | DeliveryChange::Restore { .. } => {}
    }
    let inventory = read_inventory(git, &request.item, &commit, None)?;
    let (evidence, evidence_overflow) = result_evidence(git, request, &inventory.activity)?;
    Ok(DeliveryResultView {
        request: request.clone(),
        header: DeliveryResultHeader {
            operation: request.operation.clone(),
            partial: matches!(request.operation, DeliveryChange::Restore { .. }),
            parent: request.parent.clone(),
            commit,
            paths: changes.into_iter().map(|change| change.path).collect(),
        },
        definition: inventory.definition,
        activity: inventory.activity,
        models: inventory.models,
        notices: inventory.notices,
        notices_overflow: inventory.notices_overflow,
        evidence,
        evidence_overflow,
    })
}

fn result_check_error(error: check::CheckError) -> DeliverySnapshotError {
    match error {
        check::CheckError::Git(GitError::ReadLimited) => {
            DeliverySnapshotError::limited("the recorded result exceeded its Git read budget")
        }
        check::CheckError::Git(error) => error.into(),
        check::CheckError::Action(error) => DeliverySnapshotError::incomplete(error.to_string()),
        check::CheckError::Format(message) | check::CheckError::Missing(message) => {
            DeliverySnapshotError::incomplete(message)
        }
    }
}

fn unverified(reason: impl Into<String>) -> check::VolumeVerification {
    check::VolumeVerification::ReportedUnverified { reasons: vec![reason.into()] }
}

/// Each evidence row gets a fresh bounded read budget. A row that exhausts it
/// becomes reported_unverified for that row; the inventory and header keep
/// their strict whole-view limits.
fn evidence_row_git(git: &Git, limits: &EvidenceLimits) -> Git {
    // No nested per-command cap: a slow spawn must fail only at the whole view's 60 s deadline.
    git.bounded_reads(limits.until, EVIDENCE_ROW_COMMANDS)
}

fn evidence_slot(verified: &mut usize, limits: &EvidenceLimits) -> bool {
    if *verified >= limits.max_rows || Instant::now() >= limits.until {
        false
    } else {
        *verified += 1;
        true
    }
}

fn enforce_evidence_deadline(
    mut evidence: DeliveryResultEvidence, limits: &EvidenceLimits, overflow: &mut bool,
) -> DeliveryResultEvidence {
    if matches!(evidence.applicability, check::VolumeVerification::LocallyRecomputed { .. })
        && Instant::now() >= limits.until
    {
        evidence.applicability = unverified("evidence time budget exhausted");
        *overflow = true;
    }
    evidence
}

fn evidence_row(
    row: &DeliverySnapshotActivity, candidate: Option<String>, requirement: Option<String>,
    applicability: check::VolumeVerification,
) -> DeliveryResultEvidence {
    DeliveryResultEvidence {
        path: row.path.clone(), kind: row.event.kind.clone(), actor: row.event.actor.clone(),
        actor_provenance: "reported_unverified",
        candidate, requirement, applicability,
    }
}

fn claimed_check(event: &Event) -> Option<String> {
    let review: check::Review = serde_json::from_value(event.extra.get("review")?.clone()).ok()?;
    format::safe_id(&review.check).ok()?;
    Some(review.check)
}

/// Interpret only recorded portable volume checks and goal closures. Other
/// activity is displayed by the shared inventory and never scored here.
///
/// Work is bounded independently of `MAX_ACTIVITY`: at most
/// `EVIDENCE_WORK_ROWS` candidates are verified, all within
/// `EVIDENCE_TOTAL_SECONDS`, and each keeps its own per-row budget. Candidates
/// are deterministic: closures naming a check by path, then checks by path,
/// then other closures. Work or deadline truncation sets `evidenceOverflow`;
/// a row that finishes after the deadline is downgraded to
/// `reported_unverified`, never `locally_recomputed`. The returned list is at
/// most `MAX_RESULT_EVIDENCE` rows. Order is every locally recomputed row
/// first (closures, then checks), then stale closures, reported-unverified
/// closures, stale checks, and reported-unverified checks. A closure
/// suppresses its check only when the closure itself is locally recomputed.
fn result_evidence(
    git: &Git, request: &DeliveryResultRequest, activity: &[DeliverySnapshotActivity],
) -> Result<(Vec<DeliveryResultEvidence>, bool)> {
    result_evidence_with_limits(git, request, activity, EvidenceLimits::default())
}

fn result_evidence_with_limits(
    git: &Git, request: &DeliveryResultRequest, activity: &[DeliverySnapshotActivity],
    limits: EvidenceLimits,
) -> Result<(Vec<DeliveryResultEvidence>, bool)> {
    let mut closures: Vec<_> = activity.iter()
        .filter(|row| row.event.kind == "goal_closure").collect();
    closures.sort_by(|left, right| left.path.cmp(&right.path));
    let (referencing, other): (Vec<_>, Vec<_>) = closures.into_iter()
        .partition(|row| claimed_check(&row.event).is_some());
    let mut checks: Vec<_> = activity.iter()
        .filter(|row| row.event.kind == "check_measurement").collect();
    checks.sort_by(|left, right| left.path.cmp(&right.path));

    let mut rows = Vec::new();
    let mut claimed = BTreeSet::new();
    let mut verified = 0;
    let mut overflow = false;
    let mut stopped = false;
    for row in referencing {
        if !evidence_slot(&mut verified, &limits) {
            overflow = true;
            stopped = true;
            break;
        }
        let row_git = evidence_row_git(git, &limits);
        let evidence = goal_evidence(&row_git, request, row)?;
        let evidence = enforce_evidence_deadline(evidence, &limits, &mut overflow);
        if matches!(evidence.applicability, check::VolumeVerification::LocallyRecomputed { .. })
            && let Some(check_id) = claimed_check(&row.event)
        {
            claimed.insert(check_id);
        }
        rows.push((true, evidence));
    }
    if !stopped {
        for row in checks {
            let Some(event_id) = format::event_id(&row.path, &request.item) else { continue };
            if claimed.contains(&event_id) {
                continue;
            }
            if !evidence_slot(&mut verified, &limits) {
                overflow = true;
                stopped = true;
                break;
            }
            let row_git = evidence_row_git(git, &limits);
            let evidence = measurement_evidence(&row_git, request, row, &event_id)?;
            let evidence = enforce_evidence_deadline(evidence, &limits, &mut overflow);
            rows.push((false, evidence));
        }
    }
    if !stopped {
        for row in other {
            if !evidence_slot(&mut verified, &limits) {
                overflow = true;
                break;
            }
            let row_git = evidence_row_git(git, &limits);
            let evidence = goal_evidence(&row_git, request, row)?;
            let evidence = enforce_evidence_deadline(evidence, &limits, &mut overflow);
            rows.push((true, evidence));
        }
    }
    let (bounded, rows_overflow) = bounded_evidence(rows);
    Ok((bounded, overflow || rows_overflow))
}

fn evidence_group(closure: bool, applicability: &check::VolumeVerification) -> u8 {
    match (applicability, closure) {
        (check::VolumeVerification::LocallyRecomputed { .. }, true) => 0,
        (check::VolumeVerification::LocallyRecomputed { .. }, false) => 1,
        (check::VolumeVerification::Stale { .. }, true) => 2,
        (check::VolumeVerification::ReportedUnverified { .. }, true) => 3,
        (check::VolumeVerification::Stale { .. }, false) => 4,
        (check::VolumeVerification::ReportedUnverified { .. }, false) => 5,
    }
}

fn bounded_evidence(
    rows: Vec<(bool, DeliveryResultEvidence)>,
) -> (Vec<DeliveryResultEvidence>, bool) {
    let mut rows: Vec<(u8, DeliveryResultEvidence)> = rows.into_iter()
        .map(|(closure, evidence)| (evidence_group(closure, &evidence.applicability), evidence))
        .collect();
    rows.sort_by_key(|(group, _)| *group);
    let overflow = rows.len() > MAX_RESULT_EVIDENCE;
    let bounded = rows.into_iter().take(MAX_RESULT_EVIDENCE)
        .map(|(_, evidence)| evidence).collect();
    (bounded, overflow)
}

fn measurement_evidence(
    git: &Git, request: &DeliveryResultRequest, row: &DeliverySnapshotActivity, event_id: &str,
) -> Result<DeliveryResultEvidence> {
    let candidate = row.event.extra.get("candidate").and_then(|value| value.as_str()).map(str::to_owned);
    let check = row.event.extra.get("check").cloned()
        .and_then(|value| serde_json::from_value::<check::Check>(value).ok());
    let requirement = check.as_ref().and_then(|check| {
        let [pin] = check.inputs.requirements.as_slice() else { return None };
        format::safe_id(&pin.id).ok().map(|_| pin.id.clone())
    });
    let Some(requirement) = requirement else {
        return Ok(evidence_row(
            row, candidate, None,
            unverified("the recorded measurement does not identify exactly one volume requirement"),
        ));
    };
    let evidence = match git.ref_target(&format!("refs/intcad/checks/{event_id}")) {
        Ok(Some(evidence)) => evidence,
        Ok(None) => return Ok(evidence_row(
            row, candidate, Some(requirement),
            unverified("no local evidence commit is retained for this measurement"),
        )),
        Err(GitError::ReadLimited) => return Ok(evidence_row(
            row, candidate, Some(requirement),
            unverified("this measurement exceeded its row read budget"),
        )),
        Err(error) => return Err(error.into()),
    };
    let result_blob = match git.tree_entry(&request.commit, &row.path) {
        Ok(blob) => blob,
        Err(GitError::ReadLimited) => return Ok(evidence_row(
            row, candidate, Some(requirement),
            unverified("this measurement exceeded its row read budget"),
        )),
        Err(error) => return Err(error.into()),
    };
    let evidence_blob = match git.tree_entry(&evidence, &row.path) {
        Ok(blob) => blob,
        Err(GitError::ReadLimited) => return Ok(evidence_row(
            row, candidate, Some(requirement),
            unverified("this measurement exceeded its row read budget"),
        )),
        Err(error) => return Err(error.into()),
    };
    let applicability = if result_blob.is_none() || result_blob != evidence_blob {
        unverified("the activity record differs from its local measurement evidence")
    } else {
        match check::verify_volume_at(git, &request.commit, &evidence, &request.item, event_id, &requirement) {
            Ok(verification) => verification,
            Err(check::CheckError::Missing(reason) | check::CheckError::Format(reason)) => unverified(reason),
            Err(check::CheckError::Git(GitError::ReadLimited)) => {
                unverified("this measurement exceeded its row read budget")
            }
            Err(error) => return Err(result_check_error(error)),
        }
    };
    Ok(evidence_row(row, candidate, Some(requirement), applicability))
}

fn goal_evidence(
    git: &Git, request: &DeliveryResultRequest, row: &DeliverySnapshotActivity,
) -> Result<DeliveryResultEvidence> {
    let candidate = row.event.extra.get("candidate").and_then(|value| value.as_str()).map(str::to_owned);
    let requirement = row.event.extra.get("review").cloned()
        .and_then(|value| serde_json::from_value::<check::Review>(value).ok())
        .and_then(|review| serde_json::from_value::<check::Inputs>(review.inputs).ok())
        .and_then(|inputs| {
            let [pin] = inputs.requirements.as_slice() else { return None };
            Some(pin.id.clone())
        });
    let commit = match panel_goal::verified_closure_commit(
        git, &request.commit, &request.item, &row.path, &row.event,
    ) {
        Ok(commit) => commit,
        Err(check::CheckError::Git(GitError::ReadLimited)) => {
            return Ok(evidence_row(
                row, candidate, requirement,
                unverified("this goal closure exceeded its row read budget"),
            ));
        }
        Err(error) => return Err(result_check_error(error)),
    };
    let Some(commit) = commit else {
        return Ok(evidence_row(
            row, candidate, requirement,
            unverified("the goal closure does not have an exact verified addition commit"),
        ));
    };
    match panel_goal::verify_closure_claim_at(
        git, &request.commit, &request.item, &commit, &row.path, row.event.clone(),
    ) {
        Ok((_, applicability)) => Ok(evidence_row(row, candidate, requirement, applicability)),
        Err(check::CheckError::Missing(reason) | check::CheckError::Format(reason)) => {
            Ok(evidence_row(row, candidate, requirement, unverified(reason)))
        }
        Err(check::CheckError::Git(GitError::ReadLimited)) => Ok(evidence_row(
            row, candidate, requirement,
            unverified("this goal closure exceeded its row read budget"),
        )),
        Err(error) => Err(result_check_error(error)),
    }
}

enum InventoryRow {
    Ordinary,
    Model,
    Notice(DeliverySnapshotNotice),
}

fn classify_json(git: &Git, path: &str, object: &str) -> Result<InventoryRow> {
    use panel_preview::HistoricalJson;
    use DeliverySnapshotNoticeReason::{JsonBlobSize, JsonParserLimit, JsonUnreadable};
    let limited = |reason| InventoryRow::Notice(DeliverySnapshotNotice::Limited { path: path.into(), reason });
    let size = blob_size(git, object)?;
    if size > MAX_MODEL_BYTES {
        return Ok(limited(JsonBlobSize));
    }
    // Only a known per-file cap becomes a notice. A Git scan budget or
    // missing object must still fail the scan rather than imply completeness.
    Ok(match panel_preview::classify_historical_json(&read_sized_blob(git, object, size)?) {
        HistoricalJson::Ordinary => InventoryRow::Ordinary,
        HistoricalJson::Native => InventoryRow::Model,
        HistoricalJson::Limited => limited(JsonParserLimit),
        HistoricalJson::Unclassified => InventoryRow::Notice(DeliverySnapshotNotice::Unclassified { path: path.into(), reason: JsonUnreadable }),
    })
}

fn record_error(error: format::FormatError) -> DeliverySnapshotError {
    match error {
        format::FormatError::NewerVersion { .. } => DeliverySnapshotError::unsupported(error.to_string()),
        _ => DeliverySnapshotError::incomplete(error.to_string()),
    }
}

fn read_blob(git: &Git, object: &str, max: u64) -> Result<Vec<u8>> {
    let size = blob_size(git, object)?;
    if size > max { return Err(DeliverySnapshotError::limited("a pinned blob exceeds its byte limit")); }
    read_sized_blob(git, object, size)
}

fn blob_size(git: &Git, object: &str) -> Result<u64> {
    let output = git.output(&["cat-file", "-s", object])?;
    let size = std::str::from_utf8(&output.stdout).ok().and_then(|s| s.trim().parse::<u64>().ok());
    size.filter(|_| output.status.success() && output.stderr.is_empty())
        .ok_or_else(|| DeliverySnapshotError::incomplete("a pinned blob is unavailable locally"))
}

fn read_sized_blob(git: &Git, object: &str, size: u64) -> Result<Vec<u8>> {
    let output = git.output(&["cat-file", "blob", object])?;
    if !output.status.success() || !output.stderr.is_empty() || output.stdout.len() as u64 != size {
        return Err(DeliverySnapshotError::incomplete("could not read the exact pinned blob"));
    }
    Ok(output.stdout)
}

fn model_geometry(git: &Git, request: &DeliverySnapshotModelRequest) -> Result<DeliverySnapshotGeometry> {
    let (camera, scene) = model_geometry_at(git, &request.snapshot.commit, &request.model)?;
    Ok(DeliverySnapshotGeometry { request: request.clone(), camera, scene })
}

fn model_geometry_at(
    git: &Git, commit: &str, model: &DeliverySnapshotModel,
) -> Result<(Camera, Scene)> {
    if !panel_preview::is_preview_file(&model.path, &model.mode) {
        return Err(DeliverySnapshotError::unsupported("only regular self-contained native CAD designs can be previewed"));
    }
    if !panel_preview::matches_tree_entry(git, commit, &model.path, &model.mode, &model.object)? {
        return Err(DeliverySnapshotError::incomplete("the selected model does not match its pinned tree entry"));
    }
    let bytes = read_blob(git, &model.object, MAX_MODEL_BYTES)?;
    panel_preview::historical_geometry(&bytes).map_err(|error| match error {
        panel_preview::PreviewError::Limited(error) => DeliverySnapshotError::limited(error),
        panel_preview::PreviewError::Unsupported(error) => DeliverySnapshotError::unsupported(error),
    })
}

/// One exact frozen alternative, with its native checks and the same detached
/// scene used by historical snapshots. Neither carries a live document.
pub struct DecisionOptionEvidence {
    pub report: super::gate::GateReport,
    pub requirement_changed: bool,
    pub requirements_current: bool,
    pub waiver: Option<super::kinds::Waiver>,
    pub pins: Vec<(String, String)>,
    pub model: Option<DecisionOptionModel>,
}

pub struct DecisionOptionModel {
    pub camera: Camera,
    pub scene: Scene,
}

pub(super) fn candidate_model(git: &Git, commit: &str, path: &str) -> Option<DecisionOptionModel> {
    let (mode, object) = git.tree_entry(commit, path).ok().flatten()?;
    let (camera, scene) = model_geometry_at(git, commit, &DeliverySnapshotModel { path: path.into(), mode, object }).ok()?;
    Some(DecisionOptionModel { camera, scene })
}

impl DecisionOptionModel {
    pub fn picture(&self, camera: &Camera) -> std::result::Result<String, String> {
        panel_preview::capture_picture(&self.scene, camera)
    }
}

pub struct ReviewedDecisionOption {
    pub alternative: super::kinds::Alternative,
    pub evidence: Option<DecisionOptionEvidence>,
}

pub fn decision_option_evidence(
    root: &std::path::Path, goal: (&str, &str), decision: (&str, &str),
) -> std::result::Result<Vec<ReviewedDecisionOption>, String> {
    use super::{WorkItems, deliver, gate::{self, RequirementVerdict}, kinds};

    let store = WorkItems::open_evidence_read(root).map_err(|error| error.to_string())?;
    let git = store.git().clone().for_inbox_read();
    let patterns = ["refs/heads", "refs/intcad/candidates"];
    let refs = git.refs(&patterns).map_err(|error| error.to_string())?;
    let tip = |reference: &str| refs.iter().find(|(name, _)| name == reference).map(|(_, tip)| tip.as_str());
    if tip(&WorkItems::task_ref_for(goal.0)) != Some(goal.1)
        || tip(&WorkItems::task_ref_for(decision.0)) != Some(decision.1)
    {
        return Err("the goal or decision moved".into());
    }
    let bytes = git.blob(decision.1, &Item::path(decision.0)).map_err(|error| error.to_string())?
        .ok_or("the decision is unavailable")?;
    let item = super::format::parse_item(&bytes).map_err(|error| error.to_string())?;
    let spec = kinds::decision(&bytes).map_err(|error| error.to_string())?;
    if item.id != decision.0 || spec.choice.is_some() {
        return Err("the decision is no longer open".into());
    }
    let resolves = |id: &str| item.links.iter().any(|link| link.rel == "resolves" && link.id == id);
    let read = |alternative: &kinds::Alternative| -> Option<DecisionOptionEvidence> {
        let review_id = alternative.review.as_deref()?;
        let review = deliver::read_review_record(&git, review_id).ok()?;
        if alternative.candidate.as_deref() != Some(&review.commit)
            || !review.item.as_deref().is_some_and(resolves)
            || tip(&review.source_ref) != Some(review.source.as_str())
            || tip(&review.target_ref) != Some(review.target.as_str())
        {
            return None;
        }
        let report = gate::evaluate_at(&git, goal.0, &review.commit, Some(goal.1)).ok()?;
        if !report.current || !report.unreadable_items.is_empty() || report.candidate_tree != review.tree {
            return None;
        }
        let requirement_changed = report.requirements.iter().any(|(_, verdict, _)| {
            matches!(verdict, RequirementVerdict::NeedsCarry | RequirementVerdict::NotInCandidate)
        });
        let requirements_current = !requirement_changed && !report.requirements.iter().any(|(_, verdict, _)| {
            matches!(verdict, RequirementVerdict::MissingTaskBranch | RequirementVerdict::Malformed(_))
        });
        let requirements: Vec<_> = report.requirements.iter()
            .filter(|(id, verdict, _)| resolves(id) && matches!(verdict, RequirementVerdict::Miss | RequirementVerdict::Uncovered(_)))
            .map(|(id, _, _)| id.clone()).collect();
        let waiver = (requirements_current && !requirements.is_empty()).then_some(kinds::Waiver { candidate_tree: review.tree, requirements });
        let mut pins = vec![
            (review.source_ref, review.source), (review.target_ref, review.target),
            (format!("refs/intcad/candidates/{review_id}"), review.commit.clone()),
        ];
        pins.extend(report.requirements.iter().filter_map(|(id, _, _)| {
            let reference = WorkItems::task_ref_for(id);
            let seen = tip(&reference)?.to_owned();
            Some((reference, seen))
        }));
        let model = (|| {
            let definition = git.blob(&review.commit, &Item::path(goal.0)).ok().flatten()?;
            let path = kinds::goal(&definition).ok()?.design_path?;
            candidate_model(&git, &review.commit, &path)
        })();
        Some(DecisionOptionEvidence { report, requirement_changed, requirements_current, waiver, pins, model })
    };
    // One reviewed design, one option: alternatives that share a frozen review are not shown as
    // choosable, whatever wrote them. The store refuses such a choice too.
    let mut once = std::collections::BTreeSet::new();
    let shared: std::collections::BTreeSet<String> = spec.alternatives.iter()
        .filter_map(|alternative| alternative.review.clone())
        .filter(|review| !once.insert(review.clone()))
        .collect();
    let options = spec.alternatives.into_iter().map(|alternative| {
        let evidence = if alternative.review.as_ref().is_some_and(|review| shared.contains(review)) {
            None
        } else {
            read(&alternative)
        };
        ReviewedDecisionOption { alternative, evidence }
    }).collect();
    if git.final_probe().refs(&patterns).map_err(|error| error.to_string())? != refs {
        return Err("the reviewed inputs moved while checking".into());
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_delivery_result_fix_requires_the_reviewed_parent() {
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let parent = git.resolve("HEAD").unwrap();
        let tree = git.tree_from(Some(&parent), &[("x".into(), Some(b"x".to_vec()))]).unwrap();
        let child = git.commit_object(&tree, &[parent], "child").unwrap();
        let request = DeliveryResultRequest {
            id: "id".into(), context: "1".into(), generation: "1".into(), item: "item".into(),
            target: "refs/heads/main".into(), receipt_path: "r".into(), operation: DeliveryChange::Undo,
            parent: child.clone(), commit: child,
        };
        let error = match result_inventory(&git.bounded_history(false), &request) {
            Ok(_) => panic!("a result must have the reviewed tip as its parent"),
            Err(error) => error,
        };
        assert!(matches!(error, DeliverySnapshotError::Incomplete { error }
            if error.details().contains("single-parent")));
    }

    #[test]
    fn panel_delivery_result_bound_prefers_a_local_check_over_stale_closures() {
        let mut rows = Vec::new();
        for index in 0..32 {
            rows.push((true, DeliveryResultEvidence {
                path: format!("closure-{index}"), kind: "goal_closure".into(), actor: "alice".into(),
                actor_provenance: "reported_unverified", candidate: None, requirement: None,
                applicability: check::VolumeVerification::Stale { reasons: vec!["stale".into()] },
            }));
        }
        rows.push((false, DeliveryResultEvidence {
            path: "check".into(), kind: "check_measurement".into(), actor: "intcad.engine".into(),
            actor_provenance: "reported_unverified", candidate: None, requirement: None,
            applicability: check::VolumeVerification::LocallyRecomputed {
                check: check::Check {
                    inputs: check::Inputs {
                        paths: Vec::new(), requirements: Vec::new(),
                        selection: serde_json::Value::Null, method: "m".into(), version: "1".into(),
                        units: "mm3".into(),
                    },
                    measured: Some(1.0), extents_mm: None, uncovered: Vec::new(), result: check::CheckResult::Pass,
                },
            },
        }));
        let (bounded, overflow) = bounded_evidence(rows);
        assert!(overflow);
        assert_eq!(bounded.len(), 32);
        assert!(matches!(bounded[0].applicability, check::VolumeVerification::LocallyRecomputed { .. }));
        assert_eq!(bounded.iter().filter(|row| matches!(
            row.applicability, check::VolumeVerification::LocallyRecomputed { .. })).count(), 1);
    }

    #[test]
    fn panel_delivery_result_bound_stops_work_before_the_deadline() {
        use std::time::{Duration, Instant};
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let mut design = solidcraft_engine::Session::default();
        design.execute("solid.box", &serde_json::json!({"length":2,"width":3,"height":4})).unwrap();
        let mut item = Item::new("item".into(), "ticket", "Check".into());
        item.links.push(super::super::Link {
            rel: "requires".into(), id: "requirement".into(), extra: Default::default(),
        });
        let mut rule = Item::new("requirement".into(), "requirement", "Limit".into());
        rule.extra.insert("volume_limit".into(), serde_json::json!({"path":"Bracket.sc","max_mm3":20.0}));
        let tree = git.tree_from(Some(&head), &[
            (Item::path("item"), Some(format::item_bytes(&item).unwrap())),
            (Item::path("requirement"), Some(format::item_bytes(&rule).unwrap())),
            ("Bracket.sc".into(), Some(solidcraft_io::write_design(&design.doc))),
        ]).unwrap();
        let candidate = git.commit_object(&tree, &[head], "candidate").unwrap();
        let mut activity = Vec::new();
        let mut changes = Vec::new();
        for _ in 0..2 {
            let run = check::measure_volume(&root, &crate::work_items::Actor::human("alice").unwrap(), &candidate, "item", "requirement").unwrap();
            let bytes = git.blob(&run.evidence_commit, &run.event_path).unwrap().unwrap();
            activity.push(DeliverySnapshotActivity {
                path: run.event_path.clone(), event: format::parse_event(&bytes).unwrap(),
            });
            changes.push((run.event_path, Some(bytes)));
        }
        let tree = git.tree_from(Some(&candidate), &changes).unwrap();
        let result = git.commit_object(&tree, &[candidate.clone()], "result").unwrap();
        let request = DeliveryResultRequest {
            id: "id".into(), context: "1".into(), generation: "1".into(), item: "item".into(),
            target: "refs/heads/main".into(), receipt_path: "r".into(), operation: DeliveryChange::Undo,
            parent: candidate, commit: result,
        };
        let bounded = EvidenceLimits { max_rows: 1, until: Instant::now() + Duration::from_secs(5) };
        let (evidence, overflow) = result_evidence_with_limits(
            &git.bounded_history(false), &request, &activity, bounded,
        ).unwrap();
        assert_eq!(evidence.len(), 1);
        assert!(matches!(evidence[0].applicability, check::VolumeVerification::LocallyRecomputed { .. }));
        assert!(overflow);
        let expired = EvidenceLimits {
            max_rows: EVIDENCE_WORK_ROWS, until: Instant::now() - Duration::from_secs(1),
        };
        let (evidence, overflow) = result_evidence_with_limits(
            &git.bounded_history(false), &request, &activity, expired,
        ).unwrap();
        assert!(evidence.is_empty(), "no row may be verified past the evidence deadline");
        assert!(overflow);
    }

    #[test]
    fn panel_delivery_result_edge_row_read_limit_reports_unverified() {
        use std::time::{Duration, Instant};
        let root = super::super::test_support::scratch_repo();
        let git = Git::open(&root).unwrap()
            .bounded_reads(Instant::now() + Duration::from_secs(1), 0);
        let check = check::Check {
            inputs: check::Inputs {
                paths: Vec::new(),
                requirements: vec![check::RequirementPin {
                    id: "requirement".into(), blob: "a".repeat(40),
                }],
                selection: serde_json::Value::Null, method: "m".into(), version: "1".into(),
                units: "mm3".into(),
            },
            measured: Some(1.0), extents_mm: None, uncovered: Vec::new(), result: check::CheckResult::Miss,
        };
        let mut event = Event::new("check_measurement", "intcad.engine".into(), None);
        event.extra.insert("check".into(), serde_json::json!(check));
        let row = DeliverySnapshotActivity { path: Item::event_path("item", "check"), event };
        let request = DeliveryResultRequest {
            id: "id".into(), context: "1".into(), generation: "1".into(), item: "item".into(),
            target: "refs/heads/main".into(), receipt_path: "r".into(), operation: DeliveryChange::Undo,
            parent: "a".repeat(40), commit: "b".repeat(40),
        };
        let evidence = measurement_evidence(&git, &request, &row, "check").unwrap();
        assert!(matches!(evidence.applicability, check::VolumeVerification::ReportedUnverified { reasons }
            if reasons.iter().any(|reason| reason.contains("row read budget"))));
    }
}
