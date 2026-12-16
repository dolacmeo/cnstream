//! Streaming proxy: fetches the upstream with limits, rewrites HLS, passes everything else through with Range support.

pub use crate::forward::hls::Signer;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::config::rules::HeaderProfile;

#[derive(Clone)]
pub struct Proxy {
    client: reqwest::Client,
    semaphore: std::sync::Arc<tokio::sync::Semaphore>,
    pub policy: crate::forward::Policy<'static>,
    /// Per-domain request headers (docs/compliance.md §2 口径 A). Empty by default.
    profiles: Vec<HeaderProfile>,
    /// Requests per second per upstream domain; <= 0 disables the limiter.
    per_domain_rps: f64,
    /// Last request start per domain, used by the limiter.
    last_by_domain: std::sync::Arc<std::sync::Mutex<HashMap<String, Instant>>>,
}

/// What to do with the upstream response.
pub enum Upstream {
    /// A rewritten playlist (small text body).
    Playlist(String),
    /// The upstream could not be read.
    Failed(String),
    /// A byte stream passed through unchanged.
    Stream { status: u16, headers: Vec<(String, String)>, body: reqwest::Response },
}

impl Proxy {
    /// Build with a cloned rule so the policy owns its copy.
    pub fn new(rule: crate::config::rules::ForwardRule, user_agent: String) -> Result<Self, String> {
        Self::build(rule, user_agent, false)
    }

    /// Build a proxy for the reachability probe: same client, limits and SSRF guard, but the
    /// `forward.probe_ports` list (falls back to `ports` when that is empty).
    pub fn new_for_probe(rule: crate::config::rules::ForwardRule, user_agent: String) -> Result<Self, String> {
        Self::build(rule, user_agent, true)
    }

    fn build(rule: crate::config::rules::ForwardRule, user_agent: String, probe: bool) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .user_agent(user_agent)
            .timeout(Duration::from_secs(rule.limits.upstream_timeout_secs.max(1)))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .map_err(|e| e.to_string())?;
        let semaphore = std::sync::Arc::new(tokio::sync::Semaphore::new(rule.limits.max_concurrency.max(1)));
        let profiles = rule.header_profiles.clone();
        let per_domain_rps = rule.limits.per_domain_rps;
        let rule: &'static crate::config::rules::ForwardRule = Box::leak(Box::new(rule));
        let policy = if probe { crate::forward::Policy::for_probe(rule) } else { crate::forward::Policy::new(rule) };
        Ok(Self { client, semaphore, policy, profiles, per_domain_rps, last_by_domain: std::sync::Arc::new(std::sync::Mutex::new(HashMap::new())) })
    }

    /// Fetch the target, following at most three redirects and re-checking each hop.
    pub async fn fetch(&self, target: &url::Url, range: Option<&str>, want_headers: &[&str]) -> Result<Upstream, crate::forward::Refusal> {
        let _permit = self.semaphore.acquire().await.expect("semaphore");
        let mut current = target.clone();
        let mut hops = 0u32;
        loop {
            self.policy.check_static(&current)?;
            crate::forward::policy::resolve_checked(&self.policy, &current).await?;
            let host = current.host_str().unwrap_or_default().to_string();
            self.throttle(&host).await;
            let mut req = self.client.get(current.clone());
            if let Some(r) = range { req = req.header(reqwest::header::RANGE, r); }
            req = self.apply_headers(req, &host);
            let response = req.send().await.map_err(|_| crate::forward::Refusal::DnsFailed)?;
            if response.status().is_redirection() {
                let location = response.headers().get(reqwest::header::LOCATION).and_then(|v| v.to_str().ok()).map(|s| s.to_string());
                hops += 1;
                if hops > 3 { return Err(crate::forward::Refusal::HostNotAllowed); }
                let next = match location.and_then(|l| current.join(&l).ok()) { Some(u) => u, None => return Err(crate::forward::Refusal::HostNotAllowed) };
                current = next;
                continue;
            }
            return Ok(self.classify(response, want_headers).await);
        }
    }

    /// Add the per-domain headers declared by the configuration (no-op when no profile matches).
    fn apply_headers(&self, mut req: reqwest::RequestBuilder, host: &str) -> reqwest::RequestBuilder {
        for profile in &self.profiles {
            if !profile.applies_to(host) { continue; }
            if let Some(v) = &profile.referer { req = req.header(reqwest::header::REFERER, v); }
            if let Some(v) = &profile.origin { req = req.header(reqwest::header::ORIGIN, v); }
            if let Some(v) = &profile.user_agent { req = req.header(reqwest::header::USER_AGENT, v); }
            if let Some(headers) = &profile.headers {
                for (k, v) in headers { req = req.header(k.as_str(), v.as_str()); }
            }
        }
        req
    }

    /// Enforce `limits.per_domain_rps` per upstream domain (0 disables it).
    async fn throttle(&self, host: &str) {
        if self.per_domain_rps <= 0.0 { return; }
        let interval = Duration::from_secs_f64(1.0 / self.per_domain_rps);
        let wait = {
            let mut map = self.last_by_domain.lock().expect("rate limiter mutex");
            let now = Instant::now();
            let wait = map.get(host).map(|last| interval.saturating_sub(now.duration_since(*last))).unwrap_or_default();
            map.insert(host.to_string(), now + wait);
            wait
        };
        if !wait.is_zero() { tokio::time::sleep(wait).await; }
    }

    async fn classify(&self, response: reqwest::Response, want_headers: &[&str]) -> Upstream {
        let status = response.status().as_u16();
        let content_type = response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default().to_ascii_lowercase();
        let looks_like_playlist = content_type.contains("mpegurl") || response.url().path().to_ascii_lowercase().ends_with(".m3u8");
        if looks_like_playlist && status == 200 {
            return match response.bytes().await {
                Ok(bytes) => Upstream::Playlist(String::from_utf8_lossy(&bytes).into_owned()),
                Err(e) => Upstream::Failed(e.to_string()),
            };
        }
        let headers: Vec<(String, String)> = response.headers().iter().filter(|(k, _)| want_headers.contains(&k.as_str())).filter_map(|(k, v)| v.to_str().ok().map(|s| (k.as_str().to_string(), s.to_string()))).collect();
        Upstream::Stream { status, headers, body: response }
    }
}