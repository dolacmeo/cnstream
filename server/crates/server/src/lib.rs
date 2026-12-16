//! cnstream-server library: HTTP API, OpenAPI, MCP and wiring. Kept as a lib so tests can drive the router.

pub mod extra;
pub mod forward;
pub mod playlist;
pub mod play;
pub mod admin;
pub mod cli;
pub mod http;
pub mod mcp;
pub mod logos;
pub mod renorm;

use std::sync::Arc;
use std::time::Instant;

/// Shared application state handed to every handler.
pub struct AppState {
    /// HMAC secret for /p/ signatures.
    pub secret: Vec<u8>,
    /// Media proxy built from the live forward rule (rebuilt on reload).
    pub proxy: arc_swap::ArcSwap<cnstream_core::forward::proxy::Proxy>,
    /// Path of state.db (playlists read it directly).
    pub db_path: std::path::PathBuf,
    /// Config directory (anchor lives there and is reloaded with the rules).
    pub config_dir: std::path::PathBuf,
    /// Channel anchor index (cnrtinfos), rebuilt on reload.
    pub anchor: arc_swap::ArcSwap<cnstream_core::anchor::AnchorIndex>,
    /// Directory holding the cnrtinfos logo images (`<data>/logos`), served at /logos/.
    pub logos_dir: std::path::PathBuf,
    /// Channel numbers with a logo on disk, rebuilt on reload.
    pub logos: arc_swap::ArcSwap<std::collections::HashSet<String>>,
    /// Progress of the background reachability probe.
    pub probe: Arc<tokio::sync::Mutex<crate::probe::Progress>>,
    /// Reloadable configuration.
    pub config: Arc<cnstream_core::config::ConfigHolder>,
    /// Token required by admin endpoints.
    pub admin_token: String,
    /// When the process started.
    pub started_at: Instant,
}
/// Build the media proxy from a forward rule plus the live source registry.
///
/// Two additive features come from the registry (fixlist §S-2), both off by default:
/// - every source's `request_profile` becomes a header profile for that source's own host;
/// - `derive_allow_domains_from_sources: true` narrows the /p/ allowlist to the registered hosts.
pub fn build_proxy(rule: &cnstream_core::config::rules::ForwardRule, sources: &[cnstream_core::config::Source]) -> Result<cnstream_core::forward::proxy::Proxy, String> {
    build_proxy_inner(rule, sources, false)
}

/// Build the proxy the reachability probe uses: same rules, `forward.probe_ports` for the port check.
pub fn build_probe_proxy(rule: &cnstream_core::config::rules::ForwardRule, sources: &[cnstream_core::config::Source]) -> Result<cnstream_core::forward::proxy::Proxy, String> {
    build_proxy_inner(rule, sources, true)
}

fn build_proxy_inner(rule: &cnstream_core::config::rules::ForwardRule, sources: &[cnstream_core::config::Source], probe: bool) -> Result<cnstream_core::forward::proxy::Proxy, String> {
    let mut rule = rule.clone();
    for s in sources {
        let Some(profile) = &s.request_profile else { continue };
        let Some(host) = url::Url::parse(&s.url).ok().and_then(|u| u.host_str().map(str::to_string)) else { continue };
        rule.header_profiles.push(cnstream_core::config::rules::HeaderProfile { domains: vec![host], referer: profile.referer.clone(), origin: profile.origin.clone(), user_agent: profile.user_agent.clone(), headers: profile.extra_headers.clone() });
    }
    if rule.derive_allow_domains_from_sources {
        let mut domains: Vec<String> = rule.allow_domains.iter().filter(|d| d.as_str() != "*").cloned().collect();
        for s in sources {
            if let Some(host) = url::Url::parse(&s.url).ok().and_then(|u| u.host_str().map(str::to_string)) {
                if !domains.contains(&host) { domains.push(host); }
            }
        }
        rule.allow_domains = domains;
    }
    let user_agent = rule.user_agent.replace("<version>", cnstream_core::VERSION);
    if probe { cnstream_core::forward::proxy::Proxy::new_for_probe(rule, user_agent) } else { cnstream_core::forward::proxy::Proxy::new(rule, user_agent) }
}


/// Run the server CLI until completion.
pub async fn run(cli: cli::Cli) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    cli::init_logging();
    cli::dispatch(cli).await
}
/// Load the channel anchor (config/anchor/cnrtinfos.json); a missing or broken file yields an empty index.
pub fn load_anchor(config_dir: &std::path::Path) -> cnstream_core::anchor::AnchorIndex {
    cnstream_core::anchor::AnchorIndex::load(&config_dir.join("anchor").join("cnrtinfos.json")).unwrap_or_else(|e| {
        tracing::warn!(error = %e, "anchor not loaded; playlists fall back to name grouping");
        cnstream_core::anchor::AnchorIndex::empty()
    })
}
/// Background reachability probe module.
pub mod probe;

