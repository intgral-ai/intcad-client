//! Explicit save/reopen self-test run by the diagnostic binary.
//!
//! One save/reopen behaviour, ported from the durable Platform test
//! (`ci/d2/tests/save_reopen.rs::design_save_formats_reopen_and_preserve_atomic_backups`)
//! and expressed through the public [`Session`] command surface and
//! `solidcraft_engine::io` helpers only. The assertions are ordinary `assert!`/`assert_eq!`
//! checks, so they stay active in the release profile the package ships.
//!
//! The scratch directory is a fresh private directory per run. A caller may point
//! `INTCAD_CLIENT_DIAGNOSTIC_SCRATCH_DIR` at a not-yet-existing path to force an
//! unusable destination; an existing file or directory makes the run fail before it
//! can fall back to a shared location, and no pre-existing directory is ever deleted.

use serde_json::json;
use solidcraft_engine::Session;
use std::env;
use std::error::Error;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The exact record the CLI prints only after every behavioural assertion passed.
pub const SUCCESS_RECORD: &str = "PASS design_save_formats_reopen_and_preserve_atomic_backups";

/// Optional override used by the CLI test to supply an unusable scratch destination.
pub const SCRATCH_DIR_ENV: &str = "INTCAD_CLIENT_DIAGNOSTIC_SCRATCH_DIR";

pub fn run() -> Result<(), Box<dyn Error>> {
    let scratch = ScratchDir::create()?;
    let dir = &scratch.path;
    let packaged = dir.join("design.solidcraft");
    let plain = dir.join("design.json");
    let export = dir.join("export.json");

    let mut session = Session::default();
    session.execute("solid.box", &json!({"length": 10, "width": 20, "height": 30}))?;

    session.execute("file.save_as", &json!({"path": &packaged}))?;
    let original = fs::read(&packaged)?;
    assert!(solidcraft_engine::io::is_design_container(&original), "{} is not a design container", packaged.display());

    session.execute("file.save_as", &json!({"path": &plain}))?;
    let plain_text = fs::read_to_string(&plain)?;
    assert!(plain_text.contains("solidcraft/"), "{} is not plain design JSON", plain.display());

    let path = session.path.clone();
    session.execute("file.export", &json!({"path": &export, "format": "json"}))?;
    assert_eq!(session.path, path, "file.export changed the design's path");

    for file in [&packaged, &plain, &export] {
        let mut reopened = Session::default();
        reopened.execute("doc.open", &json!({"path": file}))?;
        assert_eq!(reopened.doc, session.doc, "{} reopened a different document", file.display());
        let measure = reopened.execute("inspect.measure", &json!({}))?;
        assert_eq!(measure["body_count"], 1, "{} reopened a different body count", file.display());
        let volume = measure["bodies"][0]["volume_mm3"].as_f64().unwrap_or_else(|| panic!("{} reported no numeric body volume", file.display()));
        assert!((volume - 6000.0).abs() < 1e-6, "{} reopened body volume {volume}, expected 6000", file.display());
    }

    session.execute("file.save", &json!({"path": &packaged}))?;
    assert_eq!(fs::read(solidcraft_engine::io::backup_path(&packaged))?, original, "the atomic backup is not the exact previous file");

    let before = fs::read(&packaged)?;
    assert!(session.execute("file.save", &json!({"path": &packaged, "format": "invalid"})).is_err(), "an invalid save format was accepted");
    assert_eq!(fs::read(&packaged)?, before, "an invalid save changed the file");

    session.execute("file.save", &json!({"path": &packaged, "format": "json"}))?;
    let overridden = fs::read_to_string(&packaged)?;
    assert!(overridden.contains("solidcraft/"), "an explicit json save did not write plain design JSON");

    Ok(())
}

/// A fresh directory, private to this process, removed however `run` ends.
struct ScratchDir {
    path: PathBuf,
}

impl ScratchDir {
    fn create() -> Result<Self, Box<dyn Error>> {
        // Both branches create a new directory and therefore own it: never delete a
        // caller's pre-existing directory.
        let path = match env::var_os(SCRATCH_DIR_ENV) {
            Some(dir) if !dir.is_empty() => {
                let path = PathBuf::from(dir);
                fs::create_dir(&path).map_err(|e| format!("scratch directory {}: {e}", path.display()))?;
                path
            }
            _ => unique_directory()?,
        };
        if let Err(e) = make_private(&path) {
            let _ = fs::remove_dir_all(&path);
            return Err(format!("scratch directory {}: {e}", path.display()).into());
        }
        Ok(Self { path })
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn unique_directory() -> io::Result<PathBuf> {
    let base = env::temp_dir();
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    for attempt in 0..100 {
        let path = base.join(format!("intcad-client-save-reopen-{}-{nanos}-{attempt}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("could not create a unique scratch directory"))
}

#[cfg(unix)]
fn make_private(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn make_private(_path: &Path) -> io::Result<()> {
    Ok(())
}
