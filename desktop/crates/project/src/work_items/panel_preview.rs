//! Build a disposable picture from an immutable local comparison blob.

use std::io::{Cursor, Read};

use serde::Serialize;
use solidcraft_engine::{Session, capture, doc::{Document, FeatureKind, canvas}, render::{Camera, Scene, StandardView}, view};

use super::Git;

const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;
pub(super) const MAX_BLOB_BYTES: u64 = 2 * 1024 * 1024;
const MAX_METADATA_BYTES: u64 = 2 * 1024 * 1024;
const MAX_EDITOR_EXPANDED_BYTES: u64 = 8 * 1024 * 1024;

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
        let bounds = view::bounds(&session).map_err(|error| error.to_string())?;
        let mut camera = Camera::default();
        camera.set_view(StandardView::Iso);
        camera.fit_aspect(&bounds, f64::from(WIDTH) / f64::from(HEIGHT));
        let scene = view::scene(&session, &camera).map_err(|error| error.to_string())?;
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
        let png = capture::png(&self.scene, &self.camera, WIDTH, HEIGHT)?.bytes;
        Ok(ComparisonPicture { path: path.into(), stage, revision: self.revision, object: self.object, png: canvas::base64_encode(&png) })
    }
}

pub(super) fn is_preview_file(path: &str, mode: &str) -> bool {
    matches!(mode, "100644" | "100755") && solidcraft_io::is_design_path(path) && !path.starts_with(".intcad/")
}

fn checked_blob(git: &Git, revision: &str, path: &str, mode: &str, object: &str) -> Result<Vec<u8>, String> {
    if !is_preview_file(path, mode) {
        return Err("geometry preview needs a regular native CAD design".into());
    }
    let git = git.clone().exact_local_objects();
    if git.is_partial_clone().map_err(|error| error.to_string())? {
        return Err("geometry preview needs a complete local repository".into());
    }
    let entry = git.tree_entry(revision, path).map_err(|error| error.to_string())?;
    if !matches!(entry, Some((ref found_mode, ref found_object)) if found_mode == mode && found_object == object) {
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
    })
}

/// A preview never hydrates embedded resources or reads caches. Decode only
/// the document and its tiny container descriptor, with actual read limits.
pub(super) fn read_metadata(bytes: &[u8], native_package: bool) -> Result<Document, String> {
    fn decode(bytes: &[u8]) -> Result<Document, String> {
        let text = std::str::from_utf8(bytes).map_err(|_| "the pinned CAD metadata is not UTF-8")?;
        Document::from_json(text).map_err(|_| "the pinned blob is not a readable native design".into())
    }

    if !solidcraft_io::is_design_container(bytes) {
        return decode(bytes);
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| "the pinned CAD container is unreadable")?;
    if native_package {
        let mut total = 0_u64;
        for i in 0..zip.len() {
            let file = zip.by_index_raw(i).map_err(|_| "the pinned CAD container is unreadable")?;
            total = total.saturating_add(file.size());
            if total > MAX_EDITOR_EXPANDED_BYTES {
                return Err("the pinned CAD container exceeds the third editor's expanded size limit".into());
            }
        }
    }
    let mut part = |name, max| -> Result<Vec<u8>, String> {
        let file = zip.by_name(name).map_err(|_| "the pinned CAD container is missing metadata")?;
        let size = file.size();
        if size > max {
            return Err("the pinned CAD container exceeds the expanded metadata limit".into());
        }
        let mut bytes = Vec::new();
        file.take(max + 1).read_to_end(&mut bytes).map_err(|_| "could not decode pinned CAD metadata")?;
        if bytes.len() as u64 > max || bytes.len() as u64 != size {
            return Err("the pinned CAD container exceeds the expanded metadata limit or declares a wrong size".into());
        }
        Ok(bytes)
    };
    let descriptor: serde_json::Value = serde_json::from_slice(&part("container.json", 4096)?)
        .map_err(|_| "the pinned CAD container descriptor is unreadable")?;
    if descriptor["format"].as_str() != Some("solidcraft-container/1") || descriptor.get("content").is_some() {
        return Err("geometry preview does not support this CAD container type or version".into());
    }
    decode(&part("document.json", MAX_METADATA_BYTES)?)
}
