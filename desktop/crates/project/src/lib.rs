//! Private Intcad project model and project commands.
#![forbid(unsafe_code)]

pub mod command;
pub mod factory_data;
pub mod path;
pub mod project;

pub mod schema {
    pub use solidcraft_engine::schema::{TypedContract, output_schema_for};
    pub mod project;
}

#[cfg(test)]
pub(crate) mod test_temp {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    /// A fresh scratch directory removed when the guard drops.
    pub struct Temp(PathBuf);

    impl Temp {
        pub fn new(label: &str) -> Self {
            let unique = format!(
                "intcad-project-{label}-{}-{}-{}",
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

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
