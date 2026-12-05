//! Reachability probe (P0): fetch the first bytes of a stream through the forwarding policy and record the outcome.

use crate::forward::proxy::{Proxy, Upstream};

/// Outcome for one stream.
#[derive(Debug, Clone)]
pub struct ProbeResult {
    /// Dedup key of the stream.
    pub stream_key: String,
    /// True when bytes came back with 200/206.
    pub ok: bool,
    /// HTTP status when a response arrived.
    pub http_status: Option<u16>,
    /// Wall time of the probe.
    pub ttfb_ms: u64,
    /// Best vertical resolution seen in a master playlist (0 when unknown).
    pub quality: u32,
    /// Error class for failures.
    pub error_class: Option<String>,
}

/// Probe one URL: a short Range request; playlists count as reachable when the body starts with #EXTM3U.
pub async fn probe(proxy: &Proxy, stream_key: &str, url: &url::Url) -> ProbeResult {
    let started = std::time::Instant::now();
    let mut result = ProbeResult { stream_key: stream_key.to_string(), ok: false, http_status: None, ttfb_ms: 0, error_class: None, quality: 0 };
    match proxy.fetch(url, Some("bytes=0-4095"), &[]).await {
        Err(refusal) => result.error_class = Some(refusal.code().to_string()),
        Ok(Upstream::Playlist(text)) => { result.quality = master_height(&text); result.ok = text.starts_with("#EXTM3U"); result.http_status = Some(200); if result.ok { result.ok = first_segment_ok(proxy, url, &text).await; if !result.ok { result.error_class = Some("segment_failed".into()); } } }
        Ok(Upstream::Failed(e)) => result.error_class = Some(e.chars().take(80).collect()),
        Ok(Upstream::Stream { status, body, .. }) => {
            result.http_status = Some(status);
            let readable = matches!(status, 200 | 206);
            match body.bytes().await {
                Ok(bytes) if readable => result.ok = !bytes.is_empty(),
                Ok(_) => result.error_class = Some(format!("http_{status}")),
                Err(e) => result.error_class = Some(e.to_string().chars().take(80).collect()),
            }
        }
    }
    result.ttfb_ms = started.elapsed().as_millis() as u64;
    result
}

/// Fetch the first segment / child playlist of a rewritten-source playlist; true when data comes back.
async fn first_segment_ok(proxy: &Proxy, base: &url::Url, playlist: &str) -> bool {
    let Some(line) = playlist.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')) else { return false };
    let Ok(child) = base.join(line) else { return false };
    match proxy.fetch(&child, Some("bytes=0-65535"), &[]).await {
        Ok(Upstream::Playlist(_)) => true,
        Ok(Upstream::Stream { status, body, .. }) => match body.bytes().await { Ok(b) => matches!(status, 200 | 206) && !b.is_empty(), Err(_) => false },
        _ => false,
    }
}

/// Largest RESOLUTION height in an HLS master playlist; 0 when absent.
pub fn master_height(playlist: &str) -> u32 {
    playlist.lines().filter(|l| l.starts_with("#EXT-X-STREAM-INF")).filter_map(|l| l.split(',').find_map(|a| a.trim().strip_prefix("RESOLUTION=")).and_then(|r| r.split('x').nth(1)).and_then(|h| h.trim().parse::<u32>().ok())).max().unwrap_or(0)
}

