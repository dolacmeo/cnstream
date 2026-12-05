//! Atomic configuration holder: validate first, swap only on success, keep the old snapshot otherwise.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;

use super::snapshot::{load_snapshot, ConfigDirs, ConfigSnapshot, Manifest};
use super::ConfigError;

/// Compiles one script file; returns a message on failure.
pub type ScriptValidator = Arc<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;

/// A validator that accepts every script.
pub fn no_script_validator() -> ScriptValidator {
    Arc::new(|_p: &Path| Ok(()))
}

/// A failed reload attempt, exposed through /api/v1/status.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LoadFailure {
    /// When the attempt happened (RFC 3339).
    pub at: String,
    /// Human-readable error.
    pub error: String,
}

/// Shared, reloadable configuration.
pub struct ConfigHolder {
    dirs: ConfigDirs,
    current: ArcSwap<ConfigSnapshot>,
    last_error: Mutex<Option<LoadFailure>>,
    validator: ScriptValidator,
}

impl ConfigHolder {
    /// Load the initial snapshot; a broken initial configuration is fatal.
    pub fn load_initial(dirs: ConfigDirs, validator: ScriptValidator) -> Result<Arc<Self>, ConfigError> {
        let snapshot = load_snapshot(&dirs, validator.as_ref())?;
        Ok(Arc::new(Self { dirs, current: ArcSwap::from_pointee(snapshot), last_error: Mutex::new(None), validator }))
    }

    /// The current snapshot.
    pub fn get(&self) -> Arc<ConfigSnapshot> {
        self.current.load_full()
    }

    /// Re-read everything. On failure the old snapshot stays live and the error is recorded.
    pub fn reload(&self) -> Result<Arc<ConfigSnapshot>, ConfigError> {
        match load_snapshot(&self.dirs, self.validator.as_ref()) {
            Ok(snapshot) => {
                *self.last_error.lock().unwrap() = None;
                self.current.store(Arc::new(snapshot));
                Ok(self.get())
            }
            Err(err) => {
                *self.last_error.lock().unwrap() = Some(LoadFailure { at: chrono::Utc::now().to_rfc3339(), error: err.to_string() });
                Err(err)
            }
        }
    }

    /// The most recent failed reload, if any.
    pub fn last_error(&self) -> Option<LoadFailure> {
        self.last_error.lock().unwrap().clone()
    }

    /// The manifest for the live snapshot.
    pub fn manifest(&self) -> Manifest {
        self.get().manifest()
    }

    /// Write manifest.json (generated file, never edited by hand).
    pub fn write_manifest(&self, path: &Path) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(&self.manifest()).map_err(std::io::Error::other)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, text)
    }

    /// Unused PathBuf helper kept for API symmetry.
    pub fn _root(&self) -> PathBuf {
        self.dirs.root.clone()
    }
}
