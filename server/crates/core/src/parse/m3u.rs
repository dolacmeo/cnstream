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

/// Display name of an `#EXTINF` line: everything after the last comma that is outside double quotes.
///
/// Attribute values may themselves contain commas (`tvg-logo="...resize,w_400,h_500..."`), so
/// splitting at the first comma stored the whole attribute tail as the channel name and the
/// real name was lost. Playlists that omit the space after `-1` (`#EXTINF:-1,tvg-id="x",名字`)
/// need the same treatment.
fn display_name(line: &str) -> String {
    let mut quoted = false;
    let mut last = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => last = Some(i),
            _ => {}
        }
    }
    match last {
        Some(i) => line[i + 1..].trim().to_string(),
        None => String::new(),
    }
}

/// `tvg-name` attribute of an `#EXTINF` line, when the list carries one.
///
/// Lists use it for the channel's real name while the display text is an abbreviation
/// (`龙江卫视` + `tvg-name="黑龙江卫视"`), so the matcher can use it as a second candidate.
pub fn tvg_name(line: &str) -> Option<String> {
    let rest = line.split_once("tvg-name=\"")?.1;
    let end = rest.find('"')?;
    let value = rest[..end].trim();
    if value.is_empty() { None } else { Some(value.to_string()) }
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
            let name = display_name(s);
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

    #[test]
    fn keeps_names_whose_attributes_contain_commas() {
        // F3: the tvg-logo URL carries commas, so the first comma is not the name separator.
        let text = "#EXTM3U\n#EXTINF:-1 tvg-logo=\"http://cdn/x.jpg?resize,w_400,h_500\" group-title=\"zonghe\",24h 我爱我家\nhttp://a/1.m3u8\n";
        let v = parse(text);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "24h 我爱我家");
    }

    #[test]
    fn keeps_names_when_attributes_follow_a_comma() {
        // `#EXTINF:-1,tvg-id="x",名字`: no space after the duration.
        let text = "#EXTM3U\n#EXTINF:-1,tvg-id=\"重温经典\" group-title=\"其他\",重温经典\nhttp://a/1.m3u8\n";
        let v = parse(text);
        assert_eq!(v[0].name, "重温经典");
        assert_eq!(v[0].tvg_id.as_deref(), Some("重温经典"));
    }

    #[test]
    fn reads_tvg_name_attribute() {
        // lists abbreviate the display text and put the real name in tvg-name
        let line = "#EXTINF:-1 tvg-id=\"x\" tvg-name=\"黑龙江卫视\",龙江卫视";
        assert_eq!(tvg_name(line).as_deref(), Some("黑龙江卫视"));
        assert_eq!(tvg_name("#EXTINF:-1 tvg-name=\"\",x"), None);
        assert_eq!(tvg_name("#EXTINF:-1,x"), None);
        // a comma inside a quoted value must not matter
        assert_eq!(tvg_name("#EXTINF:-1 tvg-logo=\"a,b\" tvg-name=\"CCTV-1 综合\",1").as_deref(), Some("CCTV-1 综合"));
    }

    #[test]
    fn handles_lines_without_a_name() {
        assert_eq!(display_name("#EXTINF:-1 tvg-id=\"a\""), "");
        assert_eq!(display_name("#EXTINF:-1"), "");
    }
}
