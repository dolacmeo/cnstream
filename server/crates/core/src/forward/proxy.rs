//! Streaming proxy: fetches the upstream with limits, rewrites HLS, passes everything else through with Range support.

pub use crate::forward::hls::Signer;

#[derive(Clone)]
pub struct Proxy {
    client: reqwest::Client,
    semaphore: std::sync::Arc<tokio::sync::Semaphore>,
    pub policy: crate::forward::Policy<'static>,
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
    /// Build with a cloned rule so the policy can be owned.
    pub fn new(rule: crate::config::rules::ForwardRule, user_agent: String) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .user_agent(user_agent)
            .timeout(std::time::Duration::from_secs(rule.limits.upstream_timeout_secs.max(1)))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .map_err(|e| e.to_string())?;
        let semaphore = std::sync::Arc::new(tokio::sync::Semaphore::new(rule.limits.max_concurrency.max(1)));
        Ok(Self { client, semaphore, policy: crate::forward::Policy::new(Box::leak(Box::new(rule))) })
    }

    /// Fetch the target, following at most three redirects and re-checking each hop.
    pub async fn fetch(&self, target: &url::Url, range: Option<&str>, want_headers: &[&str]) -> Result<Upstream, crate::forward::Refusal> {
        let _permit = self.semaphore.acquire().await.expect("semaphore");
        let mut current = target.clone();
        let mut hops = 0u32;
        loop {
            self.policy.check_static(&current)?;
            crate::forward::policy::resolve_checked(&self.policy, &current).await?;
            let mut req = self.client.get(current.clone());
            if let Some(r) = range { req = req.header(reqwest::header::RANGE, r); }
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
