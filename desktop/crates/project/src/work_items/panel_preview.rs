//! Build a disposable picture from an immutable local comparison blob.

use std::io::{Cursor, Read};

use serde::Serialize;
use solidcraft_engine::{Session, capture, doc::{Document, FeatureKind, Operation, canvas}, render::{Camera, Scene, StandardView}, view};

use super::{Git, GitError};

const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;
pub(super) const MAX_BLOB_BYTES: u64 = 2 * 1024 * 1024;
const MAX_METADATA_BYTES: u64 = 2 * 1024 * 1024;
const MAX_EDITOR_EXPANDED_BYTES: u64 = 8 * 1024 * 1024;
const MAX_HISTORICAL_PACKAGE_ENTRIES: u16 = 256;

/// Geometry computed by Engine without opening or retargeting the live session.
pub struct ComparisonGeometry {
    pub revision: String,
    pub object: String,
    pub camera: Camera,
    pub scene: Scene,
}

#[derive(Serialize)]
pub struct ComparisonPicture {
    path: String,
    stage: u8,
    revision: String,
    object: String,
    png: String,
}

/// Immutable inputs for a preview worker, with no reference to the live panel.
pub struct ComparisonPreviewJob {
    pub(super) git: Git,
    pub(super) revision: String,
    pub(super) path: String,
    pub(super) stage: u8,
    pub(super) mode: String,
    pub(super) object: String,
}

impl ComparisonPreviewJob {
    pub(super) fn geometry(&self) -> Result<ComparisonGeometry, String> {
        let bytes = self.checked_blob()?;
        let session = reopen_model(&bytes)?;
        let (camera, scene) = detached_scene(&session)?;
        Ok(ComparisonGeometry { revision: self.revision.clone(), object: self.object.clone(), camera, scene })
    }

    pub(super) fn checked_blob(&self) -> Result<Vec<u8>, String> {
        checked_blob(&self.git, &self.revision, &self.path, &self.mode, &self.object)
    }

    /// Compute geometry and capture a raster on the desktop's installed renderer.
    pub fn render(self) -> Result<ComparisonPicture, String> {
        self.geometry()?.picture(&self.path, self.stage)
    }
}

impl ComparisonGeometry {
    fn picture(self, path: &str, stage: u8) -> Result<ComparisonPicture, String> {
        let png = capture_picture(&self.scene, &self.camera)?;
        Ok(ComparisonPicture { path: path.into(), stage, revision: self.revision, object: self.object, png })
    }
}

fn detached_scene(session: &Session) -> Result<(Camera, Scene), String> {
    let bounds = view::bounds(session).map_err(|error| error.to_string())?;
    let mut camera = Camera::default();
    camera.set_view(StandardView::Iso);
    camera.fit_aspect(&bounds, f64::from(WIDTH) / f64::from(HEIGHT));
    let scene = view::scene(session, &camera).map_err(|error| error.to_string())?;
    Ok((camera, scene))
}

pub(super) fn capture_picture(scene: &Scene, camera: &Camera) -> Result<String, String> {
    let png = capture::png(scene, camera, WIDTH, HEIGHT)?.bytes;
    Ok(canvas::base64_encode(&png))
}

pub(super) fn regular_mode(mode: &str) -> bool {
    matches!(mode, "100644" | "100755")
}

pub(super) fn is_preview_file(path: &str, mode: &str) -> bool {
    regular_mode(mode) && solidcraft_io::is_design_path(path) && !path.starts_with(".intcad/")
}

pub(super) fn matches_tree_entry(git: &Git, revision: &str, path: &str, mode: &str, object: &str) -> Result<bool, GitError> {
    Ok(regular_mode(mode) && git.tree_entry(revision, path)?
        .is_some_and(|(found_mode, found_object)| found_mode == mode && found_object == object))
}

fn checked_blob(git: &Git, revision: &str, path: &str, mode: &str, object: &str) -> Result<Vec<u8>, String> {
    if !is_preview_file(path, mode) {
        return Err("geometry preview needs a regular native CAD design".into());
    }
    let git = git.clone().exact_local_objects();
    if git.is_partial_clone().map_err(|error| error.to_string())? {
        return Err("geometry preview needs a complete local repository".into());
    }
    if !matches_tree_entry(&git, revision, path, mode, object).map_err(|error| error.to_string())? {
        return Err("the merge stage does not match the file in this pinned commit".into());
    }
    let size = git.text(&["cat-file", "-s", object]).map_err(|error| error.to_string())?;
    if !size.trim().parse::<u64>().is_ok_and(|size| size <= MAX_BLOB_BYTES) {
        return Err("the pinned CAD file exceeds the preview size limit".into());
    }
    git.object_bytes(object).map_err(|error| error.to_string())?
        .ok_or_else(|| "the pinned CAD blob is unavailable".into())
}

pub(super) fn reopen_model(bytes: &[u8]) -> Result<Session, String> {
    reopen(bytes, false)
}

/// Check the desktop reader's actual package contract before evaluating a
/// third-result seed or save. The metadata gate rules out hydration first.
pub(super) fn reopen_editor_model(bytes: &[u8]) -> Result<Session, String> {
    reopen(bytes, true)
}

fn admit_model(doc: &Document) -> Result<(), String> {
    if !doc.links.is_empty() || !doc.parts.is_empty() || !doc.components.is_empty()
        || !doc.occurrences.is_empty() || !doc.configs.is_empty() || doc.marker.is_some()
        || !doc.canvases.is_empty() || !doc.point_clouds.is_empty() || !doc.render.resources.is_empty()
        || doc.features.len() > 32
        || doc.features.iter().any(|feature| !matches!(feature.kind,
            FeatureKind::Box { .. } | FeatureKind::Cylinder { .. } | FeatureKind::Sphere { .. }
            | FeatureKind::Torus { .. } | FeatureKind::Cone { .. }))
    {
        return Err("only self-contained primitive designs are supported".into());
    }
    Ok(())
}

fn reopen(bytes: &[u8], native_package: bool) -> Result<Session, String> {
    let scope = solidcraft_io::vfs::PathScope::new(std::iter::empty::<std::path::PathBuf>());
    solidcraft_io::vfs::scoped(Some(scope), || {
        let mut doc = read_metadata(bytes, native_package)?;
        admit_model(&doc)?;
        if native_package && solidcraft_io::is_design_container(bytes) {
            doc = solidcraft_io::read_design(bytes)
                .map_err(|error| format!("native reopen refused the pinned CAD container: {error}"))?;
            admit_model(&doc)?;
        }
        evaluate(doc)
    })
}

fn evaluate(doc: Document) -> Result<Session, String> {
    let session = Session::opened(doc, None);
    if !session.model.param_errors.is_empty() || session.model.results.iter().any(|feature|
        feature.error.is_some() || feature.warning.is_some() || feature.skipped || feature.stale)
    {
        return Err("the pinned CAD design did not evaluate cleanly".into());
    }
    let bounds = view::bounds(&session).map_err(|error| error.to_string())?;
    if bounds.is_empty() || !bounds.diagonal().is_finite() {
        return Err("the pinned CAD design has no visible geometry".into());
    }
    Ok(session)
}

pub(super) enum PreviewError {
    Limited(String),
    Unsupported(String),
}

impl PreviewError {
    fn unsupported(message: &str) -> Self { Self::Unsupported(message.into()) }
    fn limited(message: &str) -> Self { Self::Limited(message.into()) }

    fn message(self) -> String {
        match self { Self::Limited(message) | Self::Unsupported(message) => message }
    }
}

pub(super) enum HistoricalJson {
    Ordinary,
    Native,
    Limited,
    Unclassified,
}

/// Recognize a native format without treating either ordinary JSON or a
/// classification failure as a model. Geometry admission remains separate.
pub(super) fn classify_historical_json(bytes: &[u8]) -> HistoricalJson {
    use HistoricalJson::{Limited, Native, Ordinary, Unclassified};
    fn tag(value: &serde_json::Value) -> Option<&str> { value.get("format")?.as_str() }
    fn unreadable(error: PreviewError) -> HistoricalJson {
        match error {
            PreviewError::Limited(_) => Limited,
            PreviewError::Unsupported(_) => Unclassified,
        }
    }
    if solidcraft_io::is_design_container(bytes) {
        let mut zip = match historical_zip(bytes) {
            Ok(zip) => zip,
            Err(error) => return unreadable(error),
        };
        if zip.index_for_name("container.json").is_none() { return Ordinary; }
        let descriptor = match bounded_part(&mut zip, "container.json", 4096) {
            Ok(bytes) => bytes,
            Err(error) => return unreadable(error),
        };
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(&descriptor) else { return Unclassified };
        return if tag(&value).is_some_and(|tag| tag.starts_with("solidcraft-container/") || tag.starts_with("solvecraft-container/")) {
            Native
        } else {
            Ordinary
        };
    }
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else { return Unclassified };
    if tag(&value).is_some_and(|tag| tag.starts_with("solidcraft/") || tag.starts_with(solidcraft_doc::format::LEGACY_FORMAT_PREFIX)
        || tag.starts_with("solidcraft-drawing/")) {
        return Native;
    }
    if value.get("format").is_none() && value["name"].is_string() && value["params"].is_array()
        && value["features"].as_array().is_some_and(|features| !features.is_empty())
    {
        return match without_files(|| metadata(bytes, false, true)) {
            Ok(_) => Native,
            Err(PreviewError::Limited(_)) => Limited,
            // Within the parser budget, but not a valid untagged native document.
            Err(PreviewError::Unsupported(_)) => Ordinary,
        };
    }
    Ordinary
}

fn historical_zip(bytes: &[u8]) -> Result<zip::ZipArchive<Cursor<&[u8]>>, PreviewError> {
    // Native packages are single-disk ZIP files with no prefix. Check their
    // directory bounds before giving a count/offset to the ZIP parser.
    let invalid = || PreviewError::unsupported("the pinned CAD package has an invalid ZIP directory");
    let tail = &bytes[bytes.len().saturating_sub(22 + usize::from(u16::MAX))..];
    let end = tail.windows(4).rposition(|value| value == b"PK\x05\x06").ok_or_else(invalid)?;
    let directory = tail.get(end..).filter(|end| end.len() >= 22).ok_or_else(invalid)?;
    let field = |offset| u16::from_le_bytes([directory[offset], directory[offset + 1]]);
    let size = u32::from_le_bytes(directory[12..16].try_into().map_err(|_| invalid())?);
    let start = u32::from_le_bytes(directory[16..20].try_into().map_err(|_| invalid())?);
    let count = field(10);
    if count > MAX_HISTORICAL_PACKAGE_ENTRIES {
        return Err(PreviewError::limited("the pinned CAD container has too many entries"));
    }
    if field(4) != 0 || field(6) != 0 || field(8) != count || directory.len() != 22 + usize::from(field(20))
        || u64::from(start) + u64::from(size) != (bytes.len() - directory.len()) as u64
    {
        return Err(invalid());
    }
    let config = zip::read::Config { archive_offset: zip::read::ArchiveOffset::Known(0) };
    let zip = zip::ZipArchive::with_config(config, Cursor::new(bytes)).map_err(|_| invalid())?;
    if zip.len() != usize::from(count) { return Err(invalid()); }
    Ok(zip)
}

/// Historical evaluation is intentionally smaller than editing: no booleans,
/// external references, saved model caches or model sessions escape this scope.
pub(super) fn historical_geometry(bytes: &[u8]) -> Result<(Camera, Scene), PreviewError> {
    without_files(|| {
        let doc = metadata(bytes, true, true)?;
        admit_model(&doc).map_err(PreviewError::Unsupported)?;
        if !doc.assembly.is_empty() || doc.features.iter().any(|feature| {
            feature.component != 0 || feature.inserted || !feature.link_faces.is_empty()
                || match &feature.kind {
                    FeatureKind::Box { operation, .. } | FeatureKind::Sphere { operation, .. }
                    | FeatureKind::Torus { operation, .. } | FeatureKind::Cone { operation, .. } => *operation != Operation::NewBody,
                    FeatureKind::Cylinder { operation, references, .. } => *operation != Operation::NewBody || !references.is_empty(),
                    _ => true,
                }
        }) {
            return Err(PreviewError::unsupported("only independent self-contained primitives are supported"));
        }
        // Check the native package contract after rejecting the document kinds
        // that could hydrate any parts. Evaluate from metadata, never a saved mesh.
        if solidcraft_io::is_design_container(bytes) {
            let native = solidcraft_io::read_design(bytes)
                .map_err(|error| PreviewError::Unsupported(format!("the pinned CAD package was refused: {error}")))?;
            if native != doc {
                return Err(PreviewError::unsupported("the pinned CAD package requires hydrated content"));
            }
        }
        let session = evaluate(doc).map_err(PreviewError::Unsupported)?;
        let (camera, scene) = detached_scene(&session).map_err(PreviewError::Unsupported)?;
        if scene.meshes.is_empty() {
            return Err(PreviewError::unsupported("the pinned CAD design has no visible geometry"));
        }
        Ok((camera, scene))
    })
}

fn without_files<T>(read: impl FnOnce() -> T) -> T {
    let scope = solidcraft_io::vfs::PathScope::new(std::iter::empty::<std::path::PathBuf>());
    solidcraft_io::vfs::scoped(Some(scope), read)
}

/// A preview never hydrates embedded resources or reads caches. Decode only
/// the document and its tiny container descriptor, with actual read limits.
pub(super) fn read_metadata(bytes: &[u8], native_package: bool) -> Result<Document, String> {
    metadata(bytes, native_package, false).map_err(PreviewError::message)
}

fn metadata(bytes: &[u8], native_package: bool, historical: bool) -> Result<Document, PreviewError> {
    fn decode(bytes: &[u8], historical: bool) -> Result<Document, PreviewError> {
        let text = std::str::from_utf8(bytes).map_err(|_| PreviewError::unsupported("the pinned CAD metadata is not UTF-8"))?;
        if historical {
            // Engine parses expression strings separately from JSON. Bound the
            // structural complexity and inputs before native migrations and evaluation.
            let value: serde_json::Value = serde_json::from_str(text)
                .map_err(|_| PreviewError::unsupported("the pinned blob is not a readable native design"))?;
            fn within_budget(value: &serde_json::Value, depth: usize, nodes: &mut usize) -> bool {
                if depth > 32 || *nodes == 0 { return false; }
                *nodes -= 1;
                match value {
                    serde_json::Value::Array(items) => items.len() <= 256
                        && items.iter().all(|child| within_budget(child, depth + 1, nodes)),
                    serde_json::Value::Object(items) => items.len() <= 256
                        && items.values().all(|child| within_budget(child, depth + 1, nodes)),
                    _ => true,
                }
            }
            if !within_budget(&value, 0, &mut 4096) {
                return Err(PreviewError::limited("the pinned CAD design exceeds the historical metadata structure limit"));
            }
            fn long_input(value: &serde_json::Value) -> bool {
                match value {
                    serde_json::Value::String(s) => s.len() > 512,
                    serde_json::Value::Array(items) => items.iter().any(long_input),
                    serde_json::Value::Object(items) => items.iter().any(|(key, val)| key.len() > 512 || long_input(val)),
                    _ => false,
                }
            }
            for (key, max) in [("features", 32), ("params", 256)] {
                let inputs = &value[key];
                if inputs.as_array().is_some_and(|input| input.len() > max) || long_input(inputs) {
                    return Err(PreviewError::limited("the pinned CAD design exceeds the historical primitive input limit"));
                }
            }
        }
        Document::from_json(text).map_err(|_| PreviewError::unsupported("the pinned blob is not a readable native design"))
    }

    if !solidcraft_io::is_design_container(bytes) {
        return decode(bytes, historical);
    }
    let unreadable = || PreviewError::unsupported("the pinned CAD container is unreadable");
    let mut zip = if historical { historical_zip(bytes)? }
        else { zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| unreadable())? };
    if native_package {
        let mut total = 0_u64;
        for i in 0..zip.len() {
            let file = zip.by_index_raw(i).map_err(|_| unreadable())?;
            total = total.saturating_add(file.size());
            if total > MAX_EDITOR_EXPANDED_BYTES {
                return Err(PreviewError::limited("the pinned CAD container exceeds the expanded size limit"));
            }
        }
    }
    let descriptor: serde_json::Value = serde_json::from_slice(&bounded_part(&mut zip, "container.json", 4096)?)
        .map_err(|_| PreviewError::unsupported("the pinned CAD container descriptor is unreadable"))?;
    let supported = descriptor["format"].as_str() == Some("solidcraft-container/1")
        || (historical && descriptor["format"].as_str() == Some("solvecraft-container/1"));
    if !supported || descriptor.get("content").is_some() {
        return Err(PreviewError::unsupported("geometry preview does not support this CAD container type or version"));
    }
    decode(&bounded_part(&mut zip, "document.json", MAX_METADATA_BYTES)?, historical)
}

fn bounded_part(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str, max: u64) -> Result<Vec<u8>, PreviewError> {
    let file = zip.by_name(name).map_err(|_| PreviewError::unsupported("the pinned CAD container is missing metadata"))?;
    let size = file.size();
    if size > max {
        return Err(PreviewError::limited("the pinned CAD container exceeds the expanded metadata limit"));
    }
    let mut bytes = Vec::new();
    file.take(max + 1).read_to_end(&mut bytes).map_err(|_| PreviewError::unsupported("could not decode pinned CAD metadata"))?;
    if bytes.len() as u64 > max || bytes.len() as u64 != size {
        return Err(PreviewError::limited("the pinned CAD container exceeds the expanded metadata limit or declares a wrong size"));
    }
    Ok(bytes)
}
