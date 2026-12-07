//! Runtime settings (config/settings.yaml): fetch limits and domain thresholds.

use serde::Deserialize;

/// Whole settings document.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Settings {
    /// Fetch limits.
    #[serde(default)]
    pub fetch: FetchSettings,
    /// Reachability probe switch (config/settings.yaml `probe:`).
    #[serde(default)]
    pub probe: ProbeSettings,
    /// VOD search filters (config/settings.yaml `vod:`).
    #[serde(default)]
    pub vod: VodSettings,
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

/// VOD search filters (docs/compliance.md §5).
#[derive(Debug, Clone, Deserialize)]
pub struct VodSettings {
    /// maccms category / type names that are excluded from search results by default.
    #[serde(default = "default_adult_tokens")]
    pub exclude_categories: Vec<String>,
}

impl Default for VodSettings {
    fn default() -> Self { Self { exclude_categories: default_adult_tokens() } }
}

impl VodSettings {
    /// True when a maccms `type_name` falls under an excluded category.
    pub fn is_excluded(&self, kind: &str) -> bool {
        let kind = kind.to_lowercase();
        if kind.is_empty() { return false; }
        self.exclude_categories.iter().any(|t| {
            let t = t.to_lowercase();
            !t.is_empty() && kind.contains(&t)
        })
    }
}

fn default_adult_tokens() -> Vec<String> {
    [
        "伦理",
        "情色",
        "成人",
        "自拍",
        "偷拍",
        "福利",
        "午夜",
        "里番",
        "三级",
        "色情",
        "荤",
        "av",
        "有码",
        "无码",
        "人妻",
        "熟女",
        "女优",
        "女星",
        "网曝",
        "门事件",
        "激情",
        "口交",
        "巨乳",
        "多人",
        "群p",
        "群交",
        "调教",
        "迷奸",
        "偷情",
        "炮友",
        "约炮",
        "裸",
        "裸聊",
        "麻豆",
        "天美",
        "果冻",
        "精东",
        "蜜桃",
        "传媒",
        "素人",
        "自慰",
        "口爆",
        "中出",
        "乱伦",
        "sm",
        "爆乳",
        "美乳",
        "巨臀",
        "少妇",
        "御姐",
        "尤物",
        "换脸",
        "艳照",
        "性爱",
        "极品",
        "流出",
        "中文字幕",
    ]
    .iter().map(|s| s.to_string()).collect()
}

/// Reachability probe settings (docs/probing.md).
#[derive(Debug, Clone, Deserialize)]
pub struct ProbeSettings {
    /// Run the periodic probe at server start. Off by default; the admin endpoint still works when off.
    #[serde(default)]
    pub enabled: bool,
    /// Probe levels to run (currently only `p0` is implemented; kept for forward compatibility).
    #[serde(default = "default_levels")]
    pub levels: Vec<String>,
}

impl Default for ProbeSettings {
    fn default() -> Self { Self { enabled: false, levels: default_levels() } }
}

fn default_levels() -> Vec<String> { vec!["p0".into()] }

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
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_adult_categories_by_default() {
        let vod = VodSettings::default();
        assert!(vod.is_excluded("伦理片"));
        assert!(vod.is_excluded("国产自拍"));
        assert!(!vod.is_excluded("科幻"));
        assert!(!vod.is_excluded(""));
    }
}