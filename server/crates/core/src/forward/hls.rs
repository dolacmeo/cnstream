//! HLS playlist rewriting: every URI becomes an absolute, signed proxy URL.

use std::sync::Arc;

pub type Signer = Arc<dyn Fn(&url::Url) -> String + Send + Sync>;

fn rewrite_uri_attribute(line: &str, base: &url::Url, signer: &Signer) -> String {
    let mut out = String::with_capacity(line.len() + 64);
    let mut rest = line;
    while let Some(start) = rest.find("URI=\"") {
        let after = &rest[start + 5..];
        let end = match after.find('\"') { Some(e) => e, None => break };
        let raw = &after[..end];
        out.push_str(&rest[..start + 5]);
        match base.join(raw) {
            Ok(abs) => out.push_str(&signer(&abs)),
            Err(_) => out.push_str(raw),
        }
        out.push('\"');
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Rewrite a playlist. Lines starting with # keep their tags; every URI (segment or attribute) is replaced.
pub fn rewrite_playlist(base: &url::Url, text: &str, signer: &Signer) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 2);
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if line.is_empty() { out.push('\n'); continue; }
        if line.starts_with('#') {
            out.push_str(&rewrite_uri_attribute(line, base, signer));
        } else if let Ok(abs) = base.join(line) {
            out.push_str(&signer(&abs));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_segments_keys_maps_and_renditions() {
        let base = url::Url::parse("https://cdn.example.com/live/master.m3u8").unwrap();
        let signer: Signer = Arc::new(|u: &url::Url| format!("/p/1/x/{}", u.as_str()));
        let text = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"中文\",URI=\"audio/a.m3u8\"\n#EXT-X-STREAM-INF:BANDWIDTH=1000,URI=\"720/index.m3u8\"\n720/index.m3u8\n#EXT-X-KEY:METHOD=AES-128,URI=\"https://key.example.com/k\"\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:6,\nseg-1.ts\nhttps://other.example.com/x.m4s\n";
        let out = rewrite_playlist(&base, text, &signer);
        assert!(out.contains("URI=\"/p/1/x/https://cdn.example.com/live/audio/a.m3u8\""), "{out}");
        assert!(out.contains("URI=\"/p/1/x/https://cdn.example.com/live/720/index.m3u8\""), "{out}");
        assert!(out.contains("URI=\"/p/1/x/https://key.example.com/k\""), "{out}");
        assert!(out.contains("URI=\"/p/1/x/https://cdn.example.com/live/init.mp4\""), "{out}");
        assert!(out.ends_with("/p/1/x/https://cdn.example.com/live/seg-1.ts\n/p/1/x/https://other.example.com/x.m4s\n"), "{out}");
    }
}
