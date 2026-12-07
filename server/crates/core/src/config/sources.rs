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

/// Compliance tier (docs/compliance.md §3): A official / B open licence / C unlicensed aggregation / D login-gated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Tier {
    /// Official site or official CDN public address.
    A,
    /// Community list under an explicit open licence (CC0, MIT, ...).
    B,
    /// Aggregator / share repository without a licence; disabled by default.
    C,
    /// Needs a login, a crack or the site is gone; record the entry only.
    D,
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

/// Headers the source's own interface expects (doplayer fixlist §S-2, 口径 A).
///
/// Only headers a browser visiting the platform's public page would send on its own.
/// Cookies, tickets and逆向签名 must not appear here (docs/compliance.md §2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RequestProfile {
    /// Referer a browser would send from the platform page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub referer: Option<String>,
    /// Origin a browser would send from the platform page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// User-Agent override (desktop or mobile browser UA).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    /// Additional plain headers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_headers: Option<BTreeMap<String, String>>,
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
    /// Compliance tier; omitted entries are derived from origin + license by [Source::effective_tier].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<Tier>,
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
    /// Structured request policy shared by the resolvers and the /p/ forwarder (口径 A).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_profile: Option<RequestProfile>,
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
        // Login-state capability stays out of the registry on purpose (compliance §2 红线 4).
        let banned = ["cookie", "authorization", "set-cookie", "x-csrf-token", "x-auth-token"];
        let check = |headers: &BTreeMap<String, String>, where_: &str| -> Result<(), ConfigError> {
            for k in headers.keys() {
                let k = k.to_lowercase();
                if banned.iter().any(|b| k == *b || k.contains(b)) {
                    return Err(bad(format!("source '{id}': {where_} must not carry login-state header '{k}' (docs/compliance.md §2)")));
                }
            }
            Ok(())
        };
        if let Some(h) = &self.headers { check(h, "headers")?; }
        if let Some(p) = &self.request_profile { if let Some(h) = &p.extra_headers { check(h, "request_profile.extra_headers")?; } }
        Ok(())
    }

    /// Compliance tier actually stored in the database: the explicit value, else derived from origin and licence.
    ///
    /// Derivation follows docs/compliance.md §3 without changing any default: it only labels entries.
    pub fn effective_tier(&self) -> Tier {
        if let Some(t) = self.tier { return t; }
        // maccms (Apple CMS) VOD aggregation sites are the highest-risk category: without an explicit
        // open licence they are tier C even though they are registered as commercial entries.
        if self.source_type == SourceType::Vod && self.kind == SourceKind::Maccms && !is_open_license(&self.license) {
            return Tier::C;
        }
        derive_tier(self.origin, &self.license)
    }
}

/// Derive the compliance tier from origin + licence (see docs/compliance.md §3 and docs/data-model.md §7).
pub fn derive_tier(origin: Origin, license: &str) -> Tier {
    let open = is_open_license(license);
    match origin {
        // A: the source is the official site / official CDN, or the platform's own public interface.
        Origin::Official | Origin::Commercial => if open { Tier::B } else { Tier::A },
        // B: a community list with an explicit open licence; C otherwise.
        Origin::Community | Origin::Personal => if open { Tier::B } else { Tier::C },
    }
}

/// True when the licence string names an explicit open licence rather than "unknown" / "none" / proprietary.
pub fn is_open_license(license: &str) -> bool {
    let l = license.trim().to_ascii_lowercase();
    if l.is_empty() || l == "unknown" || l == "none" || l == "proprietary" || l == "unlicensed" || l == "no-license" { return false; }
    l.starts_with("cc0") || l.starts_with("cc-by") || l.contains("mit") || l.contains("apache") || l.contains("bsd") || l.contains("gpl") || l.contains("mpl") || l.contains("isc") || l.contains("unlicense") || l.contains("public-domain") || l.contains("cc-")
}