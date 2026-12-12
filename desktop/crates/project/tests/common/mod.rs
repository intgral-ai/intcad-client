//! Directory ownership shared by the Work Items unit and integration tests.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// Own only the directory we created. A borrowed path never takes over cleanup.
pub struct Temp(PathBuf);

impl Temp {
    pub fn new(label: &str) -> Self {
        let unique = format!(
            "intcad-work-items-{label}-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(unique);
        std::fs::create_dir(&path).expect("create a fresh scratch directory");
        Self(path)
    }

    /// Keep the directory for inspection and return its path.
    ///
    /// Temporary compatibility shim for sites the conversion commits have not reached yet;
    /// the last conversion removes this method.
    #[allow(dead_code)]
    pub fn keep(mut self) -> PathBuf {
        let path = std::mem::take(&mut self.0);
        std::mem::forget(self);
        path
    }
}

impl std::ops::Deref for Temp {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for Temp {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<OsStr> for Temp {
    fn as_ref(&self) -> &OsStr {
        self.0.as_os_str()
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        // A path that is already gone has been cleaned up. The conversion commits remove the
        // remaining hand-written removals, so this only tolerates a transition state.
        let result = std::fs::remove_dir_all(&self.0);
        if let Err(error) = result
            && error.kind() != std::io::ErrorKind::NotFound
            && !std::thread::panicking()
        {
            panic!("failed to remove {}: {error}", self.0.display());
        }
    }
}
