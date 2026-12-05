//! M3U parser (EXTINF attributes + following URL line).

use super::RawEntry;

fn attrs(line: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 61 && i + 1 < bytes.len() && bytes[i + 1] == 34 {
            let key_start = line[..i].rfind(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_')).map(|p| p + 1).unwrap_or(0);
            let key = line[key_start..i].to_string();
            let rest = &line[i + 2..];
            if let Some(end) = rest.find('"') {
                out.push((key, rest[..end].to_string()));
                i += 2 + rest[..end].len() + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Parse an M3U/M3U8 playlist.
pub fn parse(text: &str) -> Vec<RawEntry> {
    let mut out: Vec<RawEntry> = Vec::new();
    let mut pending: Option<(String, Option<String>, Option<String>, String)> = None;
    for line in text.lines() {
        let s = line.trim();
        if s.is_empty() {
            continue;
        }
        if s.starts_with("#EXTINF") {
            let a = attrs(s);
            let get = |k: &str| a.iter().find(|(key, _)| key.eq_ignore_ascii_case(k)).map(|(_, v)| v.clone());
            let name = s.split_once(',').map(|(_, n)| n.trim().to_string()).unwrap_or_default();
            pending = Some((name, get("group-title"), get("tvg-id"), s.to_string()));
        } else if s.starts_with('#') {
            continue;
        } else if let Some((name, group, tvg_id, extinf)) = pending.take() {
            out.push(RawEntry { name, url: s.to_string(), group, tvg_id, extinf: Some(extinf) });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_extinf_and_attributes() {
        let text = "#EXTM3U\n#EXTINF:-1 tvg-id=\"cctv1\" group-title=\"央视\",CCTV-1\nhttp://a/1.m3u8\n#EXTINF:-1 tvg-id=\"x\" group-title=\"央视\",CCTV-2\nhttp://a/2.m3u8\n";
        let v = parse(text);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].name, "CCTV-1");
        assert_eq!(v[0].tvg_id.as_deref(), Some("cctv1"));
        assert_eq!(v[0].group.as_deref(), Some("央视"));
    }
}
