//! TXT channel list (#genre# groups, name,url lines).

use super::RawEntry;

/// Parse a TXT list.
pub fn parse(text: &str) -> Vec<RawEntry> {
    let mut out = Vec::new();
    let mut group: Option<String> = None;
    for line in text.lines() {
        let s = line.trim();
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        if let Some(pos) = s.find(",#genre#") {
            group = Some(s[..pos].trim_end_matches(',').trim().to_string());
            continue;
        }
        let (name, url) = match s.split_once(',') {
            Some((n, u)) => (n.trim().to_string(), u.trim().to_string()),
            None => (String::new(), s.to_string()),
        };
        let lower = url.to_ascii_lowercase();
        if ["http://", "https://", "rtmp://", "rtsp://", "rtp://", "udp://"].iter().any(|p| lower.starts_with(p)) {
            out.push(RawEntry { name, url, group: group.clone(), tvg_id: None, extinf: None });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_genre_groups() {
        let v = parse("央视,#genre#\nCCTV-1,http://a/1\nCCTV-2,http://a/2\n");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].group.as_deref(), Some("央视"));
    }
}
