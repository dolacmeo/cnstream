//! Configuration: typed rules and sources, directory loading, manifest hashing, atomic reload.

pub mod error;
pub mod holder;
pub mod rules;
pub mod snapshot;
pub mod sources;

pub use error::ConfigError;
pub use holder::{ConfigHolder, LoadFailure, ScriptValidator};
pub use rules::{Rules, Rule};
pub use snapshot::{json_schemas, load_snapshot, ConfigDirs, ConfigSnapshot, FileEntry, Manifest, ScriptEntry};
pub use sources::{Source, SourceType};
