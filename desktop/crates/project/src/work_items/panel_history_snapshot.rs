//! Immutable delivery snapshots. Jobs have no live document or publication authority.

use std::{collections::BTreeSet, path::Path, sync::{Arc, Weak}};

use serde::Serialize;
use solidcraft_engine::render::{Camera, Scene};

use super::{Event, Git, GitError, Item, format, panel_preview};

const MAX_ENTRIES: usize = 4096;
const MAX_MODELS: usize = 64;
const MAX_NOTICES: usize = 64;
const MAX_ACTIVITY: usize = 128;
const MAX_RECORD_BYTES: u64 = 128 * 1024;
const MAX_RECORD_TOTAL: usize = 1024 * 1024;
// The existing bounded exact-object reader has a 1 MiB per-command output cap.
const MAX_MODEL_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DeliverySnapshotError {
    Stale,
    Busy,
    Limited { error: String },
    Incomplete { error: String },
    Unsupported { error: String },
    Refused { error: String },
}

impl DeliverySnapshotError {
    fn limited(error: impl Into<String>) -> Self { Self::Limited { error: error.into() } }
    pub(super) fn incomplete(error: impl Into<String>) -> Self { Self::Incomplete { error: error.into() } }
    fn unsupported(error: impl Into<String>) -> Self { Self::Unsupported { error: error.into() } }
    pub(super) fn refused(error: impl Into<String>) -> Self { Self::Refused { error: error.into() } }
}

impl From<GitError> for DeliverySnapshotError {
    fn from(error: GitError) -> Self {
        match error {
            GitError::ReadLimited => Self::limited("the local delivery snapshot exceeded its Git read budget"),
            _ => Self::incomplete(error.to_string()),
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

fn local_read(git: &Git) -> Result<Git> {
    let git = git.bounded_history(false);
    if git.is_partial_clone()? {
        return Err(DeliverySnapshotError::incomplete("the delivery snapshot requires a complete local object store; no fetch was attempted"));
    }
    Ok(git)
}

fn inventory(git: &Git, request: &DeliverySnapshotRequest) -> Result<DeliverySnapshotView> {
    let incomplete = || DeliverySnapshotError::incomplete("could not read the pinned delivery tree");
    let output = git.output(&["ls-tree", "-r", "-t", "-z", "--full-tree", &request.commit])?;
    if !output.status.success() || !output.stderr.is_empty() {
        return Err(incomplete());
    }
    let tree = std::str::from_utf8(&output.stdout).map_err(|_| incomplete())?;
    if !tree.is_empty() && !tree.ends_with('\0') { return Err(incomplete()); }
    let definition_path = Item::path(&request.item);
    let event_dir = Item::event_dir(&request.item);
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
        if path.is_empty() || !seen.insert(path) || object.len() != request.commit.len()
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
                if item.id != request.item { return Err(DeliverySnapshotError::incomplete("the pinned Work Item definition has a different identity")); }
                if item.v != format::SCHEMA_VERSION || !format::KINDS.contains(&item.kind.as_str()) {
                    return Err(DeliverySnapshotError::unsupported("the pinned Work Item definition uses an unsupported schema or kind"));
                }
                definition = Some(item);
            } else {
                let event_id = format::event_id(path, &request.item).ok_or_else(|| DeliverySnapshotError::incomplete("invalid pinned activity path"))?;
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
    let definition = definition.ok_or_else(|| DeliverySnapshotError::incomplete("the selected Work Item has no definition in the pinned delivery"))?;
    if !activity.iter().any(|row| row.path == request.receipt_path && row.event.kind == "delivery") {
        return Err(DeliverySnapshotError::incomplete("the selected receipt is missing from the pinned activity"));
    }
    Ok(DeliverySnapshotView { request: request.clone(), definition, activity, models, notices, notices_overflow })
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
    let model = &request.model;
    if !panel_preview::is_preview_file(&model.path, &model.mode) {
        return Err(DeliverySnapshotError::unsupported("only regular self-contained native CAD designs can be previewed"));
    }
    if !panel_preview::matches_tree_entry(git, &request.snapshot.commit, &model.path, &model.mode, &model.object)? {
        return Err(DeliverySnapshotError::incomplete("the selected model does not match its pinned tree entry"));
    }
    let bytes = read_blob(git, &model.object, MAX_MODEL_BYTES)?;
    let (camera, scene) = panel_preview::historical_geometry(&bytes).map_err(|error| match error {
        panel_preview::PreviewError::Limited(error) => DeliverySnapshotError::limited(error),
        panel_preview::PreviewError::Unsupported(error) => DeliverySnapshotError::unsupported(error),
    })?;
    Ok(DeliverySnapshotGeometry { request: request.clone(), camera, scene })
}
