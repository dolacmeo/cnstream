//! Declarative rules (config/rules.d/*.yaml). One file = one rule document, tagged by "kind".
//! The engine executes these; nothing here is code.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::error::ConfigError;

/// Every rule document. The "kind" tag selects the variant.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Rule {
    /// Drop entries that must never enter the database.
    Filter(FilterRule),
    /// Name normalisation applied before matching.
    Normalize(NormalizeRule),
    /// Channel matching thresholds.
    Mapping(MappingRule),
    /// Deduplication, ordering and TopN.
    Merge(MergeRule),
    /// Playlist rendering.
    Playlist(PlaylistRule),
    /// Media forwarding policy for /p/.
    Forward(ForwardRule),
    /// How often each job runs.
    Schedule(ScheduleRule),
}

impl Rule {
    /// The kind tag as written in YAML.
    pub fn kind(&self) -> &'static str {
        match self {
            Rule::Filter(_) => "filter",
            Rule::Normalize(_) => "normalize",
            Rule::Mapping(_) => "mapping",
            Rule::Merge(_) => "merge",
            Rule::Playlist(_) => "playlist",
            Rule::Forward(_) => "forward",
            Rule::Schedule(_) => "schedule",
        }
    }
}

/// Entries that never reach the database (red lines from docs/source-types.md).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FilterRule {
    /// Drop loopback / private addresses.
    #[serde(default = "default_true")]
    pub drop_private_ip: bool,
    /// Drop multicast (239.x etc.).
    #[serde(default = "default_true")]
    pub drop_multicast: bool,
    /// Drop overseas-only sources.
    #[serde(default = "default_true")]
    pub drop_foreign: bool,
    /// Hosts to drop outright.
    #[serde(default)]
    pub drop_hosts: Vec<String>,
    /// Name substrings that mark an entry as unwanted.
    #[serde(default)]
    pub name_deny: Vec<String>,
}

/// Name normalisation.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NormalizeRule {
    /// Convert traditional to simplified Chinese before matching.
    #[serde(default = "default_true")]
    pub to_simplified: bool,
    /// Substrings removed from names before matching (quality words, noise).
    #[serde(default = "default_strip_noise")]
    pub strip_noise: Vec<String>,
}

/// Matching thresholds.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MappingRule {
    /// Minimum 2-gram similarity to accept a fuzzy match.
    #[serde(default = "default_fuzzy")]
    pub min_fuzzy_score: f64,
    /// Use frequency strings (FM88.4) to disambiguate radio matches.
    #[serde(default = "default_true")]
    pub frequency_disambiguation: bool,
}

/// Scoring weights (see docs/pipeline.md 3.5).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScoreWeights {
    /// 7-day success rate.
    pub success_rate: f64,
    /// Consecutive stable days (normalised).
    pub stability_days: f64,
    /// Browser-playable codec bonus.
    pub codec_bonus: f64,
    /// Bitrate (log normalised).
    pub bitrate_norm: f64,
    /// First-byte latency.
    pub latency_norm: f64,
    /// Same province / network as the prober.
    pub geo_bonus: f64,
}

/// Deduplication and ordering.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MergeRule {
    /// Max sources kept per channel.
    #[serde(default = "default_top_n")]
    pub channel_top_n: usize,
    /// Score weights.
    #[serde(default = "default_weights")]
    pub weights: ScoreWeights,
}

/// Playlist rendering options.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaylistRule {
    /// Sources per channel written into playlists.
    #[serde(default = "default_top_n")]
    pub top_per_channel: usize,
    /// Keep only these groups (empty = all).
    #[serde(default)]
    pub include_groups: Vec<String>,
    /// Emit tvg-logo attributes for channels that have a logo on disk.
    #[serde(default = "default_true")]
    pub tvg_logo: bool,
    /// Path of the logo endpoint, relative to the request host; `{number}` is replaced by the
    /// channel number (台号). Empty disables the attribute.
    #[serde(default = "default_logo_path")]
    pub logo_path: String,
}

/// Forwarding limits.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ForwardLimits {
    /// Max concurrent upstream requests.
    #[serde(default = "default_concurrency")]
    pub max_concurrency: usize,
    /// Requests per second per upstream domain.
    #[serde(default = "default_rps")]
    pub per_domain_rps: f64,
    /// Upstream timeout in seconds.
    #[serde(default = "default_upstream_timeout")]
    pub upstream_timeout_secs: u64,
}

/// Headers a forwarding target declares (doplayer fixlist §S-2, 口径 A).
///
/// Only headers a browser visiting the platform's public page would send on its own
/// (Referer / Origin / User-Agent / plain extra headers). Cookies, tickets and逆向签名 stay forbidden.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HeaderProfile {
    /// Hosts this profile applies to (exact host or a parent-domain suffix). Empty = every host.
    #[serde(default)]
    pub domains: Vec<String>,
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
    pub headers: Option<std::collections::BTreeMap<String, String>>,
}

impl HeaderProfile {
    /// True when the profile applies to a host (exact match or a parent-domain suffix).
    pub fn applies_to(&self, host: &str) -> bool {
        if self.domains.is_empty() { return true; }
        let host = host.trim_matches('[').trim_matches(']').to_ascii_lowercase();
        self.domains.iter().any(|d| {
            let d = d.to_ascii_lowercase();
            host == d || host.ends_with(&format!(".{d}"))
        })
    }
}

/// Media forwarding policy.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ForwardRule {
    /// Signed /p/ URL lifetime in seconds.
    #[serde(default = "default_ttl")]
    pub signature_ttl_secs: u64,
    /// Upstream hosts allowed through /p/ (["*"] = any public host).
    #[serde(default = "default_allow_domains")]
    pub allow_domains: Vec<String>,
    /// Upstream ports allowed through /p/.
    #[serde(default = "default_ports")]
    pub ports: Vec<u16>,
    /// Ports the reachability probe may connect to. Empty = same as `ports`.
    ///
    /// The probe never forwards media, so it may reach ports /p/ deliberately keeps closed
    /// (operator IPTV set-top ports such as 6610 / 6060). A stream on such a port is probed and
    /// ranked, but playback still goes through /p/ and is refused there; the playlist therefore
    /// hides it (`candidates::port_allowed`).
    #[serde(default)]
    pub probe_ports: Vec<u16>,
    /// Hosts whose private / loopback addresses are allowed anyway (tests and LAN-only sources). Empty by default.
    #[serde(default)]
    pub allow_private_hosts: Vec<String>,
    /// Deprecated: superseded by header_profiles. Kept for config compatibility; must stay false.
    #[serde(default)]
    pub inject_referer: bool,
    /// Per-domain request headers (empty = inject nothing, the default behaviour).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub header_profiles: Vec<HeaderProfile>,
    /// Derive the /p/ domain allowlist from the source registry instead of ["*"] (default false: unchanged).
    #[serde(default)]
    pub derive_allow_domains_from_sources: bool,
    /// User-Agent sent upstream; <version> is replaced at use time.
    #[serde(default = "default_user_agent")]
    pub user_agent: String,
    /// Limits.
    #[serde(default)]
    pub limits: ForwardLimits,
}

/// Fetch intervals as strings such as "6h".
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FetchSchedule {
    /// IPTV lists.
    #[serde(default = "default_6h")]
    pub iptv: String,
    /// Radio lists.
    #[serde(default = "default_24h")]
    pub radio: String,
    /// VOD site metadata.
    #[serde(default = "default_24h")]
    pub vod: String,
}

/// Probe intervals.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProbeSchedule {
    /// Radio streams.
    #[serde(default = "default_24h")]
    pub radio: String,
    /// TV streams.
    #[serde(default = "default_6h")]
    pub iptv: String,
}

/// Domain lifecycle.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DomainSchedule {
    /// Check interval.
    #[serde(default = "default_24h")]
    pub check: String,
    /// Days unreachable before suspect.
    #[serde(default = "default_7")]
    pub suspect_after_days: u32,
    /// Days unreachable before dead.
    #[serde(default = "default_14")]
    pub dead_after_days: u32,
}

/// Scheduling.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduleRule {
    /// Fetch intervals.
    #[serde(default)]
    pub fetch: FetchSchedule,
    /// Probe intervals.
    #[serde(default)]
    pub probe: ProbeSchedule,
    /// Domain lifecycle.
    #[serde(default)]
    pub domain: DomainSchedule,
    /// Egress self-check interval.
    #[serde(default = "default_6h")]
    pub egress: String,
}

impl Default for ForwardLimits {
    fn default() -> Self {
        Self { max_concurrency: default_concurrency(), per_domain_rps: default_rps(), upstream_timeout_secs: default_upstream_timeout() }
    }
}

impl Default for FetchSchedule {
    fn default() -> Self {
        Self { iptv: default_6h(), radio: default_24h(), vod: default_24h() }
    }
}

impl Default for ProbeSchedule {
    fn default() -> Self {
        Self { radio: default_24h(), iptv: default_6h() }
    }
}

impl Default for DomainSchedule {
    fn default() -> Self {
        Self { check: default_24h(), suspect_after_days: default_7(), dead_after_days: default_14() }
    }
}

impl Default for FilterRule {
    fn default() -> Self {
        Self { drop_private_ip: true, drop_multicast: true, drop_foreign: true, drop_hosts: Vec::new(), name_deny: Vec::new() }
    }
}

impl Default for NormalizeRule {
    fn default() -> Self {
        Self { to_simplified: true, strip_noise: default_strip_noise() }
    }
}

impl Default for MappingRule {
    fn default() -> Self {
        Self { min_fuzzy_score: default_fuzzy(), frequency_disambiguation: true }
    }
}

impl Default for MergeRule {
    fn default() -> Self {
        Self { channel_top_n: default_top_n(), weights: default_weights() }
    }
}

impl Default for PlaylistRule {
    fn default() -> Self {
        Self { top_per_channel: default_top_n(), include_groups: Vec::new(), tvg_logo: true, logo_path: default_logo_path() }
    }
}

impl Default for ForwardRule {
    fn default() -> Self {
        Self { signature_ttl_secs: default_ttl(), allow_domains: default_allow_domains(), ports: default_ports(), probe_ports: Vec::new(), allow_private_hosts: Vec::new(), inject_referer: false, header_profiles: Vec::new(), derive_allow_domains_from_sources: false, user_agent: default_user_agent(), limits: ForwardLimits::default() }
    }
}

impl Default for ScheduleRule {
    fn default() -> Self {
        Self { fetch: FetchSchedule::default(), probe: ProbeSchedule::default(), domain: DomainSchedule::default(), egress: default_6h() }
    }
}

/// All rule kinds, merged.
#[derive(Debug, Clone, Default)]
pub struct Rules {
    /// Filter rule.
    pub filter: FilterRule,
    /// Normalize rule.
    pub normalize: NormalizeRule,
    /// Mapping rule.
    pub mapping: MappingRule,
    /// Merge rule.
    pub merge: MergeRule,
    /// Playlist rule.
    pub playlist: PlaylistRule,
    /// Forward rule.
    pub forward: ForwardRule,
    /// Schedule rule.
    pub schedule: ScheduleRule,
}

/// Validate semantic constraints that serde cannot express.
pub fn validate_rule(rule: &Rule, path: &str) -> Result<(), ConfigError> {
    let bad = |msg: String| ConfigError::Validate { path: path.to_string(), message: msg };
    match rule {
        Rule::Forward(f) => {
            if f.inject_referer {
                return Err(bad("forward.inject_referer must be false (red line: never spoof Referer)".into()));
            }
            if f.signature_ttl_secs == 0 || f.signature_ttl_secs > 30 * 86400 {
                return Err(bad("forward.signature_ttl_secs must be between 1 and 30 days".into()));
            }
            if f.ports.is_empty() {
                return Err(bad("forward.ports must not be empty".into()));
            }
            if f.probe_ports.iter().any(|p| *p == 0) {
                return Err(bad("forward.probe_ports must not contain 0".into()));
            }
        }
        Rule::Mapping(m) => {
            if !(0.0..=1.0).contains(&m.min_fuzzy_score) {
                return Err(bad("mapping.min_fuzzy_score must be within [0, 1]".into()));
            }
        }
        Rule::Merge(m) => {
            if m.channel_top_n == 0 {
                return Err(bad("merge.channel_top_n must be >= 1".into()));
            }
            let w = &m.weights;
            let sum = w.success_rate + w.stability_days + w.codec_bonus + w.bitrate_norm + w.latency_norm + w.geo_bonus;
            if (sum - 1.0).abs() > 1e-6 {
                return Err(bad(format!("merge.weights must sum to 1.0 (got {sum})")));
            }
        }
        Rule::Schedule(s) => {
            let items = [
                ("fetch.iptv", &s.fetch.iptv), ("fetch.radio", &s.fetch.radio), ("fetch.vod", &s.fetch.vod),
                ("probe.radio", &s.probe.radio), ("probe.iptv", &s.probe.iptv), ("domain.check", &s.domain.check), ("egress", &s.egress),
            ];
            for (name, v) in items {
                if parse_interval(v).is_none() {
                    return Err(bad(format!("{name}: invalid interval '{v}' (expected like 15m, 6h, 1d)")));
                }
            }
            if s.domain.suspect_after_days >= s.domain.dead_after_days {
                return Err(bad("domain.suspect_after_days must be smaller than dead_after_days".into()));
            }
        }
        _ => {}
    }
    Ok(())
}

/// Parse "15m" / "6h" / "1d" into seconds.
pub fn parse_interval(s: &str) -> Option<u64> {
    let s = s.trim();
    let split = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let (num, unit) = s.split_at(split);
    let n: u64 = num.parse().ok()?;
    let mult = match unit.trim() {
        "s" | "sec" | "secs" => 1,
        "m" | "min" | "mins" => 60,
        "h" | "hr" | "hrs" => 3600,
        "d" | "day" | "days" => 86400,
        _ => return None,
    };
    Some(n * mult)
}

fn default_true() -> bool { true }
/// Local logo endpoint: served by the server itself from <data>/logos, never a CDN.
fn default_logo_path() -> String { "/logos/x256/{number}.png".to_string() }
fn default_top_n() -> usize { 5 }
fn default_fuzzy() -> f64 { 0.86 }
fn default_concurrency() -> usize { 64 }
fn default_rps() -> f64 { 5.0 }
fn default_upstream_timeout() -> u64 { 15 }
fn default_ttl() -> u64 { 24 * 3600 }
fn default_allow_domains() -> Vec<String> { vec!["*".into()] }
fn default_ports() -> Vec<u16> { vec![80, 443, 8080] }
fn default_user_agent() -> String { "cnstream/<version> (+https://github.com/dolacmeo/cnstream)".into() }
fn default_6h() -> String { "6h".into() }
fn default_24h() -> String { "24h".into() }
fn default_7() -> u32 { 7 }
fn default_14() -> u32 { 14 }
fn default_strip_noise() -> Vec<String> {
    ["高清", "超清", "蓝光", "标清", "纯净", "HD", "FHD", "4K", "8K", "直播", "频道"].iter().map(|s| s.to_string()).collect()
}
fn default_weights() -> ScoreWeights {
    ScoreWeights { success_rate: 0.35, stability_days: 0.20, codec_bonus: 0.15, bitrate_norm: 0.15, latency_norm: 0.10, geo_bonus: 0.05 }
}
