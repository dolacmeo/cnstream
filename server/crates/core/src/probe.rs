//! Reachability probe (P0): fetch the first bytes of a stream through the forwarding policy and record the outcome.
//!
//! Besides reachability the probe records what a player would need to know: protocol, codec and resolution
//! (from the HLS master playlist) and whether a browser can play the stream without an extra plugin (docs/source-types.md §2).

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
    /// hls / http-flv / mpegts / dash / mp3 / aac / ogg / unknown.
    pub protocol: Option<String>,
    /// h264 / h265 / avs3 / aac / mp3 / ac3 / eac3 / opus (unknown when the stream does not declare it).
    pub codec: Option<String>,
    /// WIDTHxHEIGHT as declared by the master playlist.
    pub resolution: Option<String>,
    /// Whether a browser can play this stream without an extra plugin / MSE shim.
    pub browser_playable: Option<bool>,
}

impl ProbeResult {
    fn new(stream_key: &str, protocol: Option<&'static str>) -> Self {
        Self {
            stream_key: stream_key.to_string(),
            ok: false,
            http_status: None,
            ttfb_ms: 0,
            error_class: None,
            quality: 0,
            protocol: protocol.map(str::to_string),
            codec: None,
            resolution: None,
            browser_playable: None,
        }
    }

    fn finish_browser_flag(&mut self) {
        self.browser_playable = self.protocol.as_deref().map(|p| browser_playable(p, self.codec.as_deref()));
    }
}

/// Probe one URL: a short Range request; playlists count as reachable when the body starts with #EXTM3U.
pub async fn probe(proxy: &Proxy, stream_key: &str, url: &url::Url) -> ProbeResult {
    let started = std::time::Instant::now();
    let mut result = ProbeResult::new(stream_key, protocol_from_url(url));
    match proxy.fetch(url, Some("bytes=0-4095"), &[]).await {
        Err(refusal) => result.error_class = Some(refusal.code().to_string()),
        Ok(Upstream::Playlist(text)) => {
            result.protocol = Some("hls".into());
            result.quality = master_height(&text);
            result.resolution = master_resolution(&text);
            result.codec = master_codec(&text);
            result.ok = text.starts_with("#EXTM3U");
            result.http_status = Some(200);
            if result.ok {
                result.ok = first_segment_ok(proxy, url, &text).await;
                if !result.ok { result.error_class = Some("segment_failed".into()); }
            }
        }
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
    result.finish_browser_flag();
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

/// Largest RESOLUTION attribute in an HLS master playlist ("1920x1080"), None when absent.
pub fn master_resolution(playlist: &str) -> Option<String> {
    let mut best: Option<(u32, u32)> = None;
    for line in playlist.lines().filter(|l| l.starts_with("#EXT-X-STREAM-INF")) {
        let Some(res) = line.split(',').find_map(|a| a.trim().strip_prefix("RESOLUTION=")) else { continue };
        let Some((w, h)) = res.trim().split_once('x') else { continue };
        let (Ok(w), Ok(h)) = (w.trim().parse::<u32>(), h.trim().parse::<u32>()) else { continue };
        if best.map_or(true, |(_, bh)| h > bh) { best = Some((w, h)); }
    }
    best.map(|(w, h)| format!("{w}x{h}"))
}

/// First recognised CODECS value in an HLS master playlist, mapped to the stream.codec vocabulary.
pub fn master_codec(playlist: &str) -> Option<String> {
    for line in playlist.lines().filter(|l| l.starts_with("#EXT-X-STREAM-INF")) {
        let Some(list) = line.split(',').find_map(|a| a.trim().strip_prefix("CODECS=")) else { continue };
        for raw in list.trim().trim_matches('"').split(',') {
            if let Some(codec) = map_codec(raw) { return Some(codec.to_string()); }
        }
    }
    None
}

/// Map an HLS / RFC 6381 codec token to the vocabulary used by data/schema.sql (stream.codec).
pub fn map_codec(raw: &str) -> Option<&'static str> {
    let c = raw.trim().trim_matches('"').to_ascii_lowercase();
    if c.starts_with("avc1") || c.starts_with("avc3") { Some("h264") }
    else if c.starts_with("hvc1") || c.starts_with("hev1") { Some("h265") }
    else if c.starts_with("avs3") || c.starts_with("avs2") { Some("avs3") }
    else if c.starts_with("mp4a.40") { Some("aac") }
    else if c.starts_with("ac-3") { Some("ac3") }
    else if c.starts_with("ec-3") { Some("eac3") }
    else if c.starts_with("opus") { Some("opus") }
    else if c.starts_with("mp3") || c.starts_with("mp4a.69") || c.starts_with("mp4a.6b") { Some("mp3") }
    else { None }
}

/// Protocol guessed from the URL path when the response does not say more.
pub fn protocol_from_url(url: &url::Url) -> Option<&'static str> {
    let path = url.path().to_ascii_lowercase();
    let known = [
        (".m3u8", "hls"),
        (".flv", "http-flv"),
        (".mpd", "dash"),
        (".ts", "mpegts"),
        (".mp3", "mp3"),
        (".m4a", "aac"),
        (".aac", "aac"),
        (".ogg", "ogg"),
        (".opus", "ogg"),
    ];
    known.iter().find(|(ext, _)| path.ends_with(ext)).map(|(_, p)| *p)
}

/// True when a browser can play the protocol/codec combination without an extra plugin.
///
/// HLS is playable through hls.js; FLV and raw MPEG-TS are not native in browsers, and HEVC/AVS3 decoders
/// are not available on most desktop browsers (docs/source-types.md §2 asks for this flag).
pub fn browser_playable(protocol: &str, codec: Option<&str>) -> bool {
    let codec_ok = !matches!(codec, Some("h265") | Some("avs3"));
    match protocol {
        "hls" => codec_ok,
        "mp3" | "aac" | "ogg" => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_resolution_and_codecs() {
        let pl = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360,CODECS=\"avc1.4d401e,mp4a.40.2\"\na.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=3000000,RESOLUTION=1920x1080,CODECS=\"avc1.64001f,mp4a.40.2\"\nb.m3u8\n";
        assert_eq!(master_height(pl), 1080);
        assert_eq!(master_resolution(pl).as_deref(), Some("1920x1080"));
        assert_eq!(master_codec(pl).as_deref(), Some("h264"));
    }

    #[test]
    fn maps_codecs_and_flags_browser_support() {
        assert_eq!(map_codec("hvc1.2.4.L153.B0"), Some("h265"));
        assert_eq!(map_codec("mp4a.40.5"), Some("aac"));
        assert_eq!(map_codec("ec-3"), Some("eac3"));
        assert_eq!(map_codec("nonsense"), None);
        assert!(browser_playable("hls", Some("h264")));
        assert!(!browser_playable("hls", Some("h265")));
        assert!(!browser_playable("http-flv", Some("h264")));
        assert!(browser_playable("mp3", None));
    }

    #[test]
    fn guesses_protocol_from_path() {
        let u = url::Url::parse("https://example.invalid/live/a.m3u8?x=1").unwrap();
        assert_eq!(protocol_from_url(&u), Some("hls"));
        let u = url::Url::parse("https://example.invalid/a.flv").unwrap();
        assert_eq!(protocol_from_url(&u), Some("http-flv"));
        let u = url::Url::parse("https://example.invalid/a.bin").unwrap();
        assert_eq!(protocol_from_url(&u), None);
    }
}