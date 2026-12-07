//! CNStream engine core.
//!
//! R0: configuration loading (sources.d / rules.d / scripts / anchor), the immutable
//! [config::ConfigSnapshot] with per-file hashes, atomic reload via [config::ConfigHolder].
//! R1: URL normalisation, taxonomy classification, list parsers, fetching with raw cache,
//! SQLite persistence (schema v1) and the collect pipeline.

pub mod forward;
pub mod collect;
pub mod store;
pub mod egress;
pub mod fetch;
pub mod settings;
pub mod anchor;
pub mod candidates;
pub mod classify;
pub mod config;
pub mod probe;
pub mod resolve;
pub mod parse;
pub mod taxonomy;
pub mod urlnorm;

/// Crate version (from Cargo.toml).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
