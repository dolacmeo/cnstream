//! Configuration errors. Every variant names the file it came from so that
//! /api/v1/status.lastError points at the exact piece of configuration to fix.

/// Errors raised while loading or validating configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// Could not read a file or directory.
    #[error("read {path}: {source}")]
    Io {
        /// Path relative to the config root.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// YAML/JSON could not be parsed.
    #[error("parse {path}: {message}")]
    Parse {
        /// Path relative to the config root.
        path: String,
        /// Parser message.
        message: String,
    },
    /// The document parsed but breaks a rule.
    #[error("validate {path}: {message}")]
    Validate {
        /// Path relative to the config root.
        path: String,
        /// What is wrong.
        message: String,
    },
    /// The same rule kind is defined in two files.
    #[error("rule kind '{kind}' is defined twice: {path} and {first}")]
    DuplicateRule {
        /// The duplicated rule kind.
        kind: String,
        /// Second file.
        path: String,
        /// First file that defined it.
        first: String,
    },
    /// The same source_id is registered in two files.
    #[error("source_id '{id}' is registered twice: {path} and {first}")]
    DuplicateSource {
        /// The duplicated id.
        id: String,
        /// Second file.
        path: String,
        /// First file that defined it.
        first: String,
    },
    /// A script failed to compile or export the expected shape.
    #[error("script {path}: {message}")]
    Script {
        /// Path relative to the config root.
        path: String,
        /// Validator message.
        message: String,
    },
}
