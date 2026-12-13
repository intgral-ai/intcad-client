//! Directory ownership shared by the Work Items unit, integration and Assistant host tests.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// Own only the directory we created. A borrowed path never takes over cleanup.
pub struct Temp(PathBuf);

impl Temp {
    /// Create a fresh directory and return the guard that removes it. Bind the guard for as
    /// long as its path is used: `Temp::new(..).join(..)` drops it at the end of that statement.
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
        // Never mask the panic already unwinding the test.
        if std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.0);
            return;
        }
        // An open handle or an antivirus scan can hold a delete for a moment on Windows.
        // Retry briefly before reporting the leftover.
        let mut delay = Duration::from_millis(25);
        for attempt in 0..5 {
            match std::fs::remove_dir_all(&self.0) {
                Ok(()) => return,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
                Err(_) if attempt < 4 => {
                    std::thread::sleep(delay);
                    delay *= 2;
                }
                Err(error) => {
                    eprintln!("failed to remove {}: {error}", self.0.display());
                    // A delete that still fails on Windows is a transient lock, not a test bug.
                    if !cfg!(windows) {
                        panic!("failed to remove {}: {error}", self.0.display());
                    }
                    return;
                }
            }
        }
    }
}
