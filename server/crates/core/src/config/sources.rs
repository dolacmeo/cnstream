//! Source registry entries (config/sources.d/*.yaml), mirroring schemas/sources.schema.json.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::error::ConfigError;

/// A sources.d file: a list of sources plus a schema tag.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SourcesFile {
    /// Must be "cnstream/sources/v1".
    pub schema: String,
    /// Last update date of the file (informational).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated: Option<String>,
    /// Sources in this file.
    #[serde(default)]
    pub sources: Vec<Source>,
}

/// Content type of a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SourceType {
    /// TV live channels.
    Iptv,
    /// Radio live streams.
    Radio,
    /// Video-on-demand API sites.
    Vod,
    /// Network live platforms.
    Live,
    /// Music platforms.
    Music,
}

impl SourceType {
    /// Lowercase name as used in YAML.
    pub fn as_str(&self) -> &'static str {
        match self {
            SourceType::Iptv => "iptv",
            SourceType::Radio => "radio",
            SourceType::Vod => "vod",
            SourceType::Live => "live",
            SourceType::Music => "music",
        }
    }
}

/// Parser kind for a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum SourceKind {
    /// M3U playlist.
    #[serde(rename = "m3u")]
    M3u,
    /// Plain text channel list.
    #[serde(rename = "txt")]
    Txt,
    /// PLS playlist.
    #[serde(rename = "pls")]
    Pls,
    /// TVBox JSON config (lives only).
    #[serde(rename = "tvbox")]
    Tvbox,
    /// maccms (Apple CMS) JSON API.
    #[serde(rename = "maccms")]
    Maccms,
    /// HTML page (whitelisted sites only).
    #[serde(rename = "html")]
    Html,
    /// Generic JSON.
    #[serde(rename = "json")]
    Json,
}

/// Where the list comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// Official site / official CDN.
    Official,
    /// Commercial provider.
    Commercial,
    /// Community list.
    Community,
    /// Personal list.
    Personal,
}

/// Priority tier (p1 highest).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    /// Highest priority.
    P1,
    /// Second priority.
    P2,
    /// Third priority.
    P3,
    /// Lowest priority.
    P4,
}

/// Robots policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Robots {
    /// Respect robots.txt (default).
    Respect,
    /// Ignore robots.txt; must be justified in note.
    Ignore,
}

/// Per-source rate limit override.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RateLimit {
    /// Concurrent requests per host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per_host: Option<u32>,
    /// Requests per second per host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per_sec: Option<f64>,
}

/// One list or API endpoint (not a single stream).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Source {
    /// Stable short id; logs and cache directories use it.
    pub source_id: String,
    /// Human-readable name.
    pub name: String,
    /// List or API URL (not a single stream).
    pub url: String,
    /// Content type.
    #[serde(rename = "type")]
    pub source_type: SourceType,
    /// Parser kind.
    pub kind: SourceKind,
    /// Origin class.
    pub origin: Origin,
    /// Priority tier.
    pub priority: Priority,
    /// License of the list (CC0, MIT, unknown, ...).
    pub license: String,
    /// Robots policy.
    pub robots: Robots,
    /// Enabled sources are fetched; default false (opt-in per source).
    #[serde(default)]
    pub enabled: bool,
    /// Rate limit override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_limit: Option<RateLimit>,
    /// Headers the source explicitly requires; never used to bypass hotlink protection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<BTreeMap<String, String>>,
    /// Expected response format hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect_format: Option<String>,
    /// Geographic scope hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_hint: Option<String>,
    /// Free-form note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// When the source was registered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_at: Option<String>,
}

impl Source {
    /// Validate the entry; path is only used for error reporting.
    pub fn validate(&self, path: &str) -> Result<(), ConfigError> {
        let bad = |msg: String| ConfigError::Validate { path: path.to_string(), message: msg };
        let id = &self.source_id;
        let ok_id = (4..=64).contains(&id.len())
            && id.chars().next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !ok_id {
            return Err(bad(format!("source_id '{id}' must match ^[a-z0-9][a-z0-9-]{{2,63}}$")));
        }
        if self.name.trim().is_empty() {
            return Err(bad(format!("source '{id}': name must not be empty")));
        }
        if !(self.url.starts_with("http://") || self.url.starts_with("https://")) {
            return Err(bad(format!("source '{id}': url must start with http:// or https://")));
        }
        let kind_ok = match self.source_type {
            SourceType::Iptv => matches!(self.kind, SourceKind::M3u | SourceKind::Txt | SourceKind::Tvbox | SourceKind::Json | SourceKind::Html),
            SourceType::Radio => matches!(self.kind, SourceKind::M3u | SourceKind::Txt | SourceKind::Pls | SourceKind::Json | SourceKind::Html),
            SourceType::Vod => matches!(self.kind, SourceKind::Maccms | SourceKind::Json | SourceKind::Tvbox | SourceKind::Html),
            SourceType::Live => matches!(self.kind, SourceKind::Json | SourceKind::Html),
            SourceType::Music => matches!(self.kind, SourceKind::Json),
        };
        if !kind_ok {
            return Err(bad(format!("source '{id}': kind is not valid for type {}", self.source_type.as_str())));
        }
        if self.robots == Robots::Ignore && self.note.as_deref().unwrap_or("").trim().is_empty() {
            return Err(bad(format!("source '{id}': robots: ignore requires a note explaining why")));
        }
        Ok(())
    }
}
