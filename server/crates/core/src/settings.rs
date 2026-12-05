//! Runtime settings (config/settings.yaml): fetch limits and domain thresholds.

use serde::Deserialize;

/// Whole settings document.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Settings {
    /// Fetch limits.
    #[serde(default)]
    pub fetch: FetchSettings,
}

impl Settings {
    /// Load settings.yaml; a missing file yields defaults.
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_yaml::from_str(&text).map_err(|e| e.to_string()),
            Err(_) => Ok(Self::default()),
        }
    }
}

/// Fetch limits, mirroring config/settings.yaml.
#[derive(Debug, Clone, Deserialize)]
pub struct FetchSettings {
    /// User-Agent sent to every source.
    #[serde(default = "default_ua")]
    pub user_agent: String,
    /// Per-request timeout in seconds.
    #[serde(default = "default_timeout")]
    pub timeout_s: u64,
    /// Attempts per source.
    #[serde(default = "default_retries")]
    pub retries: u32,
    /// Backoff before retry n (seconds).
    #[serde(default = "default_backoff")]
    pub backoff_s: Vec<u64>,
    /// Concurrent requests per host.
    #[serde(default = "default_host_conc")]
    pub per_host_concurrency: u32,
    /// Requests per second per host.
    #[serde(default = "default_rps")]
    pub per_host_rps: f64,
    /// Global concurrent requests.
    #[serde(default = "default_global")]
    pub global_concurrency: u32,
    /// Days a cached response may be reused.
    #[serde(default = "default_cache_days")]
    pub cache_days: u32,
    /// Follow at most this many redirects.
    #[serde(default = "default_redirects")]
    pub follow_redirects: usize,
}

impl Default for FetchSettings {
    fn default() -> Self {
        Self { user_agent: default_ua(), timeout_s: default_timeout(), retries: default_retries(), backoff_s: default_backoff(), per_host_concurrency: default_host_conc(), per_host_rps: default_rps(), global_concurrency: default_global(), cache_days: default_cache_days(), follow_redirects: default_redirects() }
    }
}

fn default_ua() -> String { format!("cnstream/{} (+https://github.com/dolacmeo/cnstream)", crate::VERSION) }
fn default_timeout() -> u64 { 20 }
fn default_retries() -> u32 { 3 }
fn default_backoff() -> Vec<u64> { vec![2, 8, 30] }
fn default_host_conc() -> u32 { 2 }
fn default_rps() -> f64 { 5.0 }
fn default_global() -> u32 { 50 }
fn default_cache_days() -> u32 { 7 }
fn default_redirects() -> usize { 3 }
