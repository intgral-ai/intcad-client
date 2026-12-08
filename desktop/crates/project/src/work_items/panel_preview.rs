//! Build a disposable picture from an immutable local comparison blob.

use serde::Serialize;
use solidcraft_engine::{Session, capture, doc::{FeatureKind, canvas}, render::{Camera, Scene, StandardView}, view};

use super::Git;

const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;
const MAX_BLOB_BYTES: u64 = 2 * 1024 * 1024;

/// Geometry computed by Engine without opening or retargeting the live session.
pub struct ComparisonGeometry {
    pub revision: String,
    pub object: String,
    pub camera: Camera,
    pub scene: Scene,
}

#[derive(Serialize)]
pub(super) struct Picture {
    path: String,
    stage: u8,
    revision: String,
    object: String,
    png: String,
}

impl ComparisonGeometry {
    pub(super) fn picture(self, path: &str, stage: u8) -> Result<Picture, String> {
        let png = capture::png(&self.scene, &self.camera, WIDTH, HEIGHT)?.bytes;
        Ok(Picture { path: path.into(), stage, revision: self.revision, object: self.object, png: canvas::base64_encode(&png) })
    }
}

pub(super) fn geometry(git: &Git, revision: &str, path: &str, mode: &str, object: &str) -> Result<ComparisonGeometry, String> {
    if !matches!(mode, "100644" | "100755") || !solidcraft_io::is_design_path(path)
        || path.starts_with(".intcad/")
    {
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
    let bytes = git.object_bytes(object).map_err(|error| error.to_string())?
        .ok_or("the pinned CAD blob is unavailable")?;
    let scope = solidcraft_io::vfs::PathScope::new(std::iter::empty::<std::path::PathBuf>());
    solidcraft_io::vfs::scoped(Some(scope), || {
        let doc = solidcraft_io::read_design(&bytes).map_err(|_| "the pinned blob is not a readable native design")?;
        if !doc.links.is_empty() || !doc.parts.is_empty() || !doc.components.is_empty()
            || !doc.occurrences.is_empty() || !doc.configs.is_empty() || doc.marker.is_some()
            || !doc.canvases.is_empty() || !doc.point_clouds.is_empty()
            || doc.features.len() > 32
            || doc.features.iter().any(|feature| !matches!(feature.kind,
                FeatureKind::Box { .. } | FeatureKind::Cylinder { .. } | FeatureKind::Sphere { .. }
                | FeatureKind::Torus { .. } | FeatureKind::Cone { .. }))
        {
            return Err("this preview supports only self-contained primitive designs".into());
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
        let mut camera = Camera::default();
        camera.set_view(StandardView::Iso);
        camera.fit_aspect(&bounds, f64::from(WIDTH) / f64::from(HEIGHT));
        let scene = view::scene(&session, &camera).map_err(|error| error.to_string())?;
        Ok(ComparisonGeometry { revision: revision.into(), object: object.into(), camera, scene })
    })
}
