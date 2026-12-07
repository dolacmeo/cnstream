//! Channel anchor index (cnrtinfos): maps list names / tvg-ids to channel ids, numbers and frequencies.

use std::collections::HashMap;

use serde::Deserialize;
use unicode_normalization::UnicodeNormalization;

/// One broadcast frequency of a channel.
#[derive(Debug, Clone, Deserialize)]
pub struct Frequency {
    /// FM / AM / DAB.
    #[serde(default)]
    pub band: String,
    /// Numeric value.
    #[serde(default)]
    pub value: f64,
    /// MHz or kHz.
    #[serde(default)]
    pub unit: String,
}

impl Frequency {
    /// Short label such as FM106.1 or AM639.
    pub fn label(&self) -> String {
        let v = if self.value.fract() == 0.0 { format!("{}", self.value as i64) } else { format!("{:.1}", self.value) };
        format!("{}{}", self.band.to_ascii_uppercase(), v)
    }
}

/// Administrative region of a channel.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Region {
    /// Province (or 中央) as written in the anchor.
    #[serde(default)]
    pub province: String,
}

/// One anchor channel.
#[derive(Debug, Clone, Deserialize)]
pub struct Channel {
    /// Stable id (e.g. zgzs.cn).
    pub id: String,
    /// Ordering number (e.g. 0000001001).
    pub number: String,
    /// Canonical name.
    pub name: String,
    /// Alternative names.
    #[serde(default)]
    pub aliases: Vec<String>,
    /// tv or radio.
    #[serde(rename = "mediaType")]
    pub media_type: String,
    /// central / province / city / county.
    #[serde(default)]
    pub level: String,
    /// Region.
    #[serde(default)]
    pub region: Region,
    /// Known frequencies.
    #[serde(default)]
    pub frequencies: Vec<Frequency>,
}

#[derive(Deserialize)]
struct Doc {
    #[serde(default)]
    channels: Vec<Channel>,
}

/// Lookup index over all anchor channels.
pub struct AnchorIndex {
    channels: Vec<Channel>,
    by_key: HashMap<(String, String), usize>,
    by_id: HashMap<String, usize>,
    /// Keys that come from the channel's primary name (used to tell `name` from `alias` evidence).
    primary_keys: std::collections::HashSet<(String, String)>,
}

/// How a tvg-id / name matched an anchor channel (docs/mapping.md §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchKind {
    /// The tvg-id equals the anchor id.
    IdEqual,
    /// The normalised name equals the anchor name.
    Name,
    /// The normalised name equals one of the anchor aliases.
    Alias,
}

const NOISE: [&str; 22] = ["超高清", "uhd", "高清", "hd", "频道", "综合", "电视台", "高码", "标清", "普清", "超清", "ipv6", "itv", "pdtv", "咪咕", "北联", "东联", "斯特", "电信", "联通", "移动", "直播"];

/// Normalise a display name for matching: NFKC, lowercase, drop bracketed text, dots and separators, drop quality / carrier noise, fold CCTV numbering.
pub fn normalize_name(input: &str) -> String {
    let mut s: String = input.nfkc().flat_map(char::to_lowercase).collect();
    // drop bracketed content
    let mut out = String::with_capacity(s.len());
    let mut depth = 0usize;
    for c in s.chars() {
        match c {
            '(' | '[' | '{' | '【' | '「' | '（' => depth += 1,
            ')' | ']' | '}' | '】' | '」' | '）' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    s = out;
    for c in [' ', '\t', '-', '—', '–', '_', '·', '•', '.'] { s = s.replace(c, ""); }
    s = s.replace("中央电视台", "cctv1").replace("plus", "+");
    let bytes = s.as_bytes();
    let mut folded = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"cctv") || bytes[i..].starts_with(b"cetv") {
            let word = if bytes[i..].starts_with(b"cctv") { "cctv" } else { "cetv" };
            let mut j = i + word.len();
            while j < bytes.len() && (bytes[j] == b'-' || bytes[j] == b' ' || bytes[j] == b'_') { j += 1; }
            let mut k = j;
            while k < bytes.len() && bytes[k] == b'0' { k += 1; }
            if k > j && k < bytes.len() && bytes[k].is_ascii_digit() {
                folded.push_str(word);
                folded.push_str(&s[k..k + 1]);
                i = k + 1;
                continue;
            }
        }
        let ch = s[i..].chars().next().unwrap();
        folded.push(ch);
        i += ch.len_utf8();
    }
    let mut s = folded;
    // frequency tokens carried in display names: FM99.9, AM639, 106.1MHz, 639kHz, bare FM / AM
    static FREQ: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| regex::Regex::new(r"(?i)(fm|am)\s*\d+(\.\d+)?|\d+(\.\d+)?\s*(mhz|khz)|(fm|am)$").unwrap());
    s = FREQ.replace_all(&s, "").into_owned();
    for n in NOISE { s = s.replace(n, ""); }
    s
}

impl AnchorIndex {
    /// Load cnrtinfos.json; a missing file yields an empty index.
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let doc: Doc = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Self::build(doc.channels))
    }

    /// An index without channels.
    pub fn empty() -> Self { Self::build(Vec::new()) }

    fn build(channels: Vec<Channel>) -> Self {
        let mut by_key = HashMap::new();
        let mut by_id = HashMap::new();
        let mut primary_keys = std::collections::HashSet::new();
        for (i, ch) in channels.iter().enumerate() {
            by_id.insert(ch.id.clone(), i);
            for (pos, key) in std::iter::once(ch.name.clone()).chain(ch.aliases.iter().cloned()).enumerate() {
                let k = normalize_name(&key);
                if k.is_empty() { continue; }
                let bucket = (ch.media_type.clone(), k.clone());
                if pos == 0 { primary_keys.insert(bucket.clone()); }
                by_key.entry(bucket).or_insert(i);
            }
        }
        Self { channels, by_key, by_id, primary_keys }
    }

    /// Number of channels.
    pub fn len(&self) -> usize { self.channels.len() }

    /// Whether the index is empty.
    pub fn is_empty(&self) -> bool { self.channels.is_empty() }

    /// Look up a channel by its ordering number.
    /// All channels of a media type in number order.
    pub fn channels_of(&self, media: &str) -> Vec<(&str, &Channel)> { self.channels.iter().filter(|c| c.media_type == media).map(|c| (c.number.as_str(), c)).collect() }

    /// Look up a channel by its stable id.
    pub fn by_id(&self, id: &str) -> Option<&Channel> { self.by_id.get(id).map(|&i| &self.channels[i]) }

    pub fn by_number(&self, number: &str) -> Option<&Channel> { self.channels.iter().find(|c| c.number == number) }

    /// Look up by tvg-id (anchor id) first, then by normalised name; only channels of the given media type (tv / radio) match.
    pub fn find(&self, tvg_id: Option<&str>, name: &str, media: &str) -> Option<&Channel> {
        self.match_with_evidence(tvg_id, name, media).map(|(ch, _)| ch)
    }

    /// Like [Self::find], also reporting how the entry matched (used for stream_channel.evidence).
    pub fn match_with_evidence(&self, tvg_id: Option<&str>, name: &str, media: &str) -> Option<(&Channel, MatchKind)> {
        if let Some(id) = tvg_id { if let Some(&i) = self.by_id.get(id) { if self.channels[i].media_type == media { return Some((&self.channels[i], MatchKind::IdEqual)); } } }
        let key = normalize_name(name);
        if key.is_empty() { return None; }
        let bucket = (media.to_string(), key);
        let &i = self.by_key.get(&bucket)?;
        let kind = if self.primary_keys.contains(&bucket) { MatchKind::Name } else { MatchKind::Alias };
        Some((&self.channels[i], kind))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_common_variants() {
        assert_eq!(normalize_name("CCTV-1 综合 HD"), "cctv1");
        assert_eq!(normalize_name("CCTV01高清"), "cctv1");
        assert_eq!(normalize_name("中国之声[FM106.1]"), "中国之声");
        assert_eq!(normalize_name("浙江卫视"), "浙江卫视");
    }

    #[test]
    fn finds_by_id_then_name() {
        let json = r#"{"channels":[{"id":"zgzs.cn","number":"0000001001","name":"中国之声","aliases":["CNR1"],"mediaType":"radio","frequencies":[{"band":"AM","value":639.0,"unit":"kHz"},{"band":"FM","value":106.1,"unit":"MHz"}]}]}"#;
        let doc: Doc = serde_json::from_str(json).unwrap();
        let idx = AnchorIndex::build(doc.channels);
        assert_eq!(idx.find(Some("zgzs.cn"), "", "radio").unwrap().name, "中国之声");
        assert_eq!(idx.find(None, "CNR1", "radio").unwrap().number, "0000001001");
        assert_eq!(idx.find(None, "中国之声（FM106.1）", "radio").unwrap().frequencies[1].label(), "FM106.1");
        assert!(idx.find(None, "不存在的台", "radio").is_none());
    }
}
