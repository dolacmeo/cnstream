//! Script runtime errors.

use std::time::Duration;

/// Everything that can go wrong while compiling or running a script.
#[derive(Debug, thiserror::Error)]
pub enum ScriptError {
    /// The script source could not be read.
    #[error("script io: {0}")]
    Io(String),
    /// Syntax error or bad export shape.
    #[error("script compile: {0}")]
    Compile(String),
    /// The script threw.
    #[error("script runtime: {0}")]
    Runtime(String),
    /// Execution exceeded the time limit.
    #[error("script timeout after {0:?}")]
    Timeout(Duration),
    /// The host could not run the script.
    #[error("script host: {0}")]
    Host(String),
}
