//! Fetching source lists: per-host rate limit, retries, raw cache with conditional GET.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::{Mutex, Semaphore};

use crate::config::Source;

/// HTTP fetcher with rate limiting and a raw-response cache.
#[derive(Clone)]
pub struct Fetcher {
    client: reqwest::Client,
    cache_root: PathBuf,
    pub settings: crate::settings::FetchSettings,
    last_request: Arc<Mutex<HashMap<String, Instant>>>,
    global: Arc<Semaphore>,
}

/// Fetch outcome status (matches the fetch.status CHECK constraint).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status { Ok, HttpError, Timeout, Error }

impl Status {
    /// Name as stored in the database.
    pub fn as_str(&self) -> &'static str {
        match self { Status::Ok => "ok", Status::HttpError => "http_error", Status::Timeout => "timeout", Status::Error => "skipped" }
    }
}

/// Everything the pipeline needs to know about one fetch.
#[derive(Debug, Clone)]
pub struct Outcome {
    /// Status.
    pub status: Status,
    /// HTTP status when a response arrived.
    pub http_status: Option<u16>,
    /// Body bytes (text).
    pub body: Vec<u8>,
    /// Wall time of the fetch.
    pub ttfb_ms: u64,
    /// Error class for failures.
    pub error: Option<String>,
    /// True when the body came from the raw cache.
    pub from_cache: bool,
    /// Path of the cached body.
    pub raw_path: Option<PathBuf>,
    /// SHA-256 of the body.
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct Meta {
    #[serde(default)]
    etag: Option<String>,
    #[serde(default)]
    last_modified: Option<String>,
    #[serde(default)]
    fetched_at: Option<DateTime<Utc>>,
    #[serde(default)]
    body_path: Option<PathBuf>,
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    http_status: Option<u16>,
}

impl Fetcher {
    /// Build a fetcher. Proxy is opt-in; environment proxies are ignored.
    pub fn new(settings: crate::settings::FetchSettings, cache_root: PathBuf, proxy: Option<String>) -> Result<Self, String> {
        let mut builder = reqwest::Client::builder()
            .user_agent(settings.user_agent.clone())
            .timeout(Duration::from_secs(settings.timeout_s.max(1)))
            .redirect(reqwest::redirect::Policy::limited(settings.follow_redirects))
            .gzip(true)
            .no_proxy();
        if let Some(p) = &proxy {
            let proxy = reqwest::Proxy::all(p).map_err(|e| format!("proxy {p}: {e}"))?;
            builder = builder.proxy(proxy);
        }
        let global_permits = settings.global_concurrency.max(1) as usize;
        let client = builder.build().map_err(|e| e.to_string())?;
        Ok(Self { client, cache_root, settings, last_request: Arc::new(Mutex::new(HashMap::new())), global: Arc::new(Semaphore::new(global_permits)) })
    }

    /// The HTTP client (also used by the egress check).
    pub fn client(&self) -> &reqwest::Client { &self.client }

    fn cache_dir(&self, source_id: &str) -> PathBuf { self.cache_root.join(source_id) }

    async fn throttle(&self, host: &str) {
        let interval = Duration::from_secs_f64(1.0 / self.settings.per_host_rps.max(0.1));
        loop {
            let mut map = self.last_request.lock().await;
            let now = Instant::now();
            let next = map.get(host).copied().map(|t| t + interval).unwrap_or(now);
            if next <= now {
                map.insert(host.to_string(), now);
                return;
            }
            drop(map);
            tokio::time::sleep(next - now).await;
        }
    }

    /// Fetch one source. Without refresh, a fresh cached copy is reused; with refresh, a conditional GET is sent.
    pub async fn fetch(&self, source: &Source, refresh: bool, now: DateTime<Utc>) -> Outcome {
        let dir = self.cache_dir(&source.source_id);
        let meta_path = dir.join("meta.json");
        let meta: Option<Meta> = std::fs::read(&meta_path).ok().and_then(|b| serde_json::from_slice(&b).ok());
        let cache_fresh = meta.as_ref().and_then(|m| m.fetched_at).map(|t| now - t < chrono::Duration::days(self.settings.cache_days as i64)).unwrap_or(false);
        if !refresh && cache_fresh {
            if let Some(body) = meta.as_ref().and_then(|m| m.body_path.as_ref()).and_then(|p| std::fs::read(p).ok()) {
                let sha = hex::encode(Sha256::digest(&body));
                return Outcome { status: Status::Ok, http_status: meta.as_ref().and_then(|m| m.http_status), body, ttfb_ms: 0, error: None, from_cache: true, raw_path: meta.as_ref().and_then(|m| m.body_path.clone()), sha256: sha };
            }
        }
        let host = reqwest::Url::parse(&source.url).ok().and_then(|u| u.host_str().map(|h| h.to_string())).unwrap_or_default();
        let attempts = self.settings.retries.max(1);
        let started = Instant::now();
        let mut last_error = String::from("timeout");
        for attempt in 0..attempts {
            if attempt > 0 {
                let backoff = self.settings.backoff_s.get(attempt as usize - 1).copied().unwrap_or(5);
                tokio::time::sleep(Duration::from_secs(backoff)).await;
            }
            let _permit = self.global.acquire().await.expect("semaphore");
            self.throttle(&host).await;
            let mut req = self.client.get(&source.url);
            for (k, v) in source.headers.iter().flatten() {
                if !k.eq_ignore_ascii_case("referer") && !k.eq_ignore_ascii_case("cookie") {
                    req = req.header(k.as_str(), v.as_str());
                }
            }
            if let Some(m) = &meta {
                if let Some(e) = &m.etag { req = req.header(reqwest::header::IF_NONE_MATCH, e); }
                if let Some(l) = &m.last_modified { req = req.header(reqwest::header::IF_MODIFIED_SINCE, l); }
            }
            match req.send().await {
                Err(e) => {
                    last_error = if e.is_timeout() { "timeout".into() } else { e.to_string() };
                    continue;
                }
                Ok(resp) => {
                    let status = resp.status();
                    let etag = resp.headers().get(reqwest::header::ETAG).and_then(|v| v.to_str().ok()).map(|s| s.to_string());
                    let last_modified = resp.headers().get(reqwest::header::LAST_MODIFIED).and_then(|v| v.to_str().ok()).map(|s| s.to_string());
                    if status == reqwest::StatusCode::NOT_MODIFIED {
                        if let Some(body) = meta.as_ref().and_then(|m| m.body_path.as_ref()).and_then(|p| std::fs::read(p).ok()) {
                            return Outcome { status: Status::Ok, http_status: meta.as_ref().and_then(|m| m.http_status), body, ttfb_ms: started.elapsed().as_millis() as u64, error: None, from_cache: true, raw_path: meta.as_ref().and_then(|m| m.body_path.clone()), sha256: meta.as_ref().and_then(|m| m.sha256.clone()).unwrap_or_default() };
                        }
                        last_error = "304 without cached body".into();
                        continue;
                    }
                    let body = match resp.bytes().await { Ok(b) => b.to_vec(), Err(e) => { last_error = e.to_string(); continue; } };
                    let sha = hex::encode(Sha256::digest(&body));
                    if status != reqwest::StatusCode::OK {
                        return Outcome { status: Status::HttpError, http_status: Some(status.as_u16()), body, ttfb_ms: started.elapsed().as_millis() as u64, error: None, from_cache: false, raw_path: None, sha256: sha };
                    }
                    let date_dir = dir.join(now.format("%Y%m%d").to_string());
                    let body_path = date_dir.join("raw.txt");
                    if std::fs::create_dir_all(&date_dir).is_ok() && std::fs::write(&body_path, &body).is_ok() {
                        let new_meta = Meta { etag, last_modified, fetched_at: Some(now), body_path: Some(body_path.clone()), sha256: Some(sha.clone()), http_status: Some(status.as_u16()) };
                        let _ = std::fs::write(&meta_path, serde_json::to_vec(&new_meta).unwrap_or_default());
                    }
                    return Outcome { status: Status::Ok, http_status: Some(status.as_u16()), body, ttfb_ms: started.elapsed().as_millis() as u64, error: None, from_cache: false, raw_path: Some(body_path), sha256: sha };
                }
            }
        }
        let status = if last_error == "timeout" { Status::Timeout } else { Status::Error };
        Outcome { status, http_status: None, body: Vec::new(), ttfb_ms: started.elapsed().as_millis() as u64, error: Some(last_error), from_cache: false, raw_path: None, sha256: hex::encode(Sha256::digest([])) }
    }
}
