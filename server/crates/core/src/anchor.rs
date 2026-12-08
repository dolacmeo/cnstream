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
    /// How many distinct tv channel names end with each suffix (a suffix shared by 2+ channels is a genre word).
    suffix_fanout: HashMap<String, usize>,
    /// Recognised leading qualifiers: provinces, cities and carriers/brands (all normalised).
    prefixes: Vec<String>,
    /// City / county name -> the province it belongs to, derived from city-level anchor channels.
    city_province: HashMap<String, Vec<String>>,
    /// (media, place) -> every channel of that place plus its genre words.
    by_place: HashMap<(String, String), Vec<(usize, std::collections::BTreeSet<String>)>>,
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
    /// The normalised name matched after dropping a recognised leading qualifier (docs/mapping.md §4 step 4).
    NameNorm,
    /// Same place and at least one shared genre word, with exactly one channel fitting both
    /// (docs/mapping.md §4 step 5): `三明新闻综合` -> `三明综合频道`.
    PlaceGenre,
}

const NOISE: [&str; 22] = ["超高清", "uhd", "高清", "hd", "频道", "综合", "电视台", "高码", "标清", "普清", "超清", "ipv6", "itv", "pdtv", "咪咕", "北联", "东联", "斯特", "电信", "联通", "移动", "直播"];

/// Trailing carrier bitrate marker: `4M1080`, `8M`, `3.5M720`, `55M1080HEVC`.
/// Anchored at the end, and the letter after the number must be M or K so `CCTV5` is untouched.
/// The letter after the number must be M or K, and not be the start of a `4K` / `8K` channel name
/// (`CCTV-4K` must not become `CCTV`, while `55M1080` must become nothing).
static BITRATE_SUFFIX: once_cell::sync::Lazy<regex::Regex> =
    once_cell::sync::Lazy::new(|| regex::Regex::new(r"(?i)\d+(\.\d+)?\s*([mk])(\d{3,4})?(hevc|h265|h264|avc)?$").unwrap());
/// Trailing resolution: `1080P`, `720I`, `576P`.
static RESOLUTION_SUFFIX: once_cell::sync::Lazy<regex::Regex> =
    once_cell::sync::Lazy::new(|| regex::Regex::new(r"(?i)\d{3,4}[pi]$").unwrap());
/// Trailing codec tag: `hevc`, `h265`, `h264`, `avc`.
static CODEC_SUFFIX: once_cell::sync::Lazy<regex::Regex> =
    once_cell::sync::Lazy::new(|| regex::Regex::new(r"(?i)(hevc|h265|h264|avc)$").unwrap());

/// Genre words that identify a channel's programming, used by the place+genre step.
/// `频道` / `电视台` / `台` are deliberately absent: they are structure, not genre, and counting
/// them made `三明公共频道` match `三明综合频道` through the shared word `频道`.
const GENRE_WORDS: [&str; 37] = [
    "新闻", "综合", "公共", "影视", "生活", "都市", "经济", "科教", "教育", "文艺", "民生", "文旅",
    "体育", "少儿", "购物", "纪录", "纪实", "文化", "旅游", "交通", "音乐", "戏曲", "法制", "法治",
    "农业", "农村", "党建", "政务", "健康", "时尚", "财经", "综艺", "剧场", "电影", "动漫", "游戏", "资讯",
];

/// Structural words that may end a channel name but say nothing about its genre.
const STRUCT_WORDS: [&str; 3] = ["电视台", "频道", "台"];

/// Lowercase, NFKC and separator removal *without* dropping noise words — the form the
/// place+genre split needs, because it matches on words that `normalize_name` intentionally drops.
fn split_form(name: &str) -> String {
    let mut s: String = name.nfkc().flat_map(char::to_lowercase).collect();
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
    for c in [' ', '\t', '-', '—', '–', '_', '·', '•', '.', '|', '｜'] { s = s.replace(c, ""); }
    s
}

/// Split a channel name into its place and its genre words (`三明新闻综合` -> `三明` + {新闻, 综合}).
fn split_place_genre(name: &str) -> (String, std::collections::BTreeSet<String>) {
    // Must run on a form that still CONTAINS the genre words: `normalize_name` drops 综合 as noise,
    // which would erase exactly the token this step matches on.
    let mut place = split_form(name);
    let mut genres = std::collections::BTreeSet::new();
    let mut changed = true;
    while changed {
        changed = false;
        for word in STRUCT_WORDS.iter() {
            if place.ends_with(word) && place.chars().count() > word.chars().count() {
                place.truncate(place.len() - word.len());
                changed = true;
            }
        }
        for word in GENRE_WORDS.iter() {
            if place.ends_with(word) && place.chars().count() > word.chars().count() {
                place.truncate(place.len() - word.len());
                genres.insert(word.to_string());
                changed = true;
            }
        }
    }
    (place, genres)
}

/// Genre words that end a city-level channel name (`石家庄新闻综合频道` -> city `石家庄`).
const GENRE_TAILS: [&str; 33] = [
    "新闻综合频道", "综合频道", "新闻频道", "公共频道", "影视频道", "生活频道", "都市频道", "经济频道", "科教频道", "教育频道", "文艺频道", "民生频道",
    "新闻综合", "综合", "公共", "影视", "生活", "都市", "经济", "科教", "教育", "文艺", "民生", "新闻",
    "频道", "电视台", "广播电视台", "人民广播电台", "综合广播", "新闻广播", "交通广播", "音乐广播", "广播",
];

/// Carrier and platform brands that lists put in front of a channel name (`CHC家庭影院`, `华数动作影院`).
const CARRIER_BRANDS: [&str; 19] = [
    "chc", "cctv", "cetv", "sitv", "newtv", "tvb", "华数", "iptv", "ott", "咪咕", "睛彩",
    "歌华", "百视通", "鼎视", "天华", "中数", "央广", "北广", "东方明珠",
];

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
    // Carrier bitrate / resolution / codec suffixes on the *raw* string (`CCTV1 8M1080HEVC`,
    // `江苏卫视 4M1080`). Stripped here, before separators go, so `8m1080hevc` is still one token.
    // An explicit `4K` / `8K` is left alone: after CCTV it names a channel (CCTV-4K, CCTV-8K,
    // CCTV-16奥林匹克4K), and dropping it would collapse those into CCTV-4 / CCTV-16.
    s = strip_bitrate(&s);
    s = RESOLUTION_SUFFIX.replace_all(&s, "").into_owned();
    s = CODEC_SUFFIX.replace_all(&s, "").into_owned();
    // '|' / '｜' are separators in Chinese IPTV lists (`广东｜卫视`, `湖南金鹰955|Hunan`);
    // without this a whole block of provincial channels normalises to a key the anchor never has.
    for c in [' ', '\t', '-', '—', '–', '_', '·', '•', '.', '|', '｜'] { s = s.replace(c, ""); }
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

/// Remove a trailing carrier bitrate marker, but keep `4K` / `8K` channel names intact.
///
/// `CCTV1 8M1080HEVC` -> `CCTV1`; `深圳卫视55M1080` -> `深圳卫视`; `CCTV-4K` -> unchanged.
fn strip_bitrate(s: &str) -> String {
    let Some(caps) = BITRATE_SUFFIX.captures(s) else { return s.to_string() };
    // A single `K` immediately followed by a digit (`4K` + `1080`) is a resolution, not a bitrate.
    let letter = caps.get(2).map(|m| m.as_str()).unwrap_or("");
    let digits = caps.get(3).map(|m| m.as_str()).unwrap_or("");
    let codec = caps.get(4).map(|m| m.as_str()).unwrap_or("");
    if letter.eq_ignore_ascii_case("k") && digits.is_empty() && codec.is_empty() { return s.to_string(); }
    s[..caps.get(0).map(|m| m.start()).unwrap_or(s.len())].to_string()
}

/// Normalise a source-supplied `tvg-id` before comparing it with an anchor id.
///
/// Anchor ids are lowercase domain strings (`cctv1.cn`), but the lists in the wild write
/// `CCTV1.cn@SD`, `BeijingSatelliteTV.cn@HD` or plain `CCTV-1`. Comparing the raw value made
/// step 1 of docs/mapping.md §4 a no-op: no entry ever reached `id-equal`.
pub fn normalize_id(input: &str) -> String {
    let base = input.split('@').next().unwrap_or("").trim();
    base.to_lowercase()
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
        // Suffix fan-out over distinct tv names: `风云足球` is a channel, `体育` is a genre word.
        let mut suffix_fanout: HashMap<String, usize> = HashMap::new();
        let mut tv_names: Vec<String> = Vec::new();
        for ch in channels.iter().filter(|c| c.media_type == "tv") {
            let k = normalize_name(&ch.name);
            if k.is_empty() || tv_names.contains(&k) { continue; }
            tv_names.push(k);
        }
        for name in &tv_names {
            for i in 0..name.chars().count() {
                let suffix: String = name.chars().skip(i).collect();
                *suffix_fanout.entry(suffix).or_insert(0) += 1;
            }
        }
        // Cities -> province, from city-level channels whose name is `<city><genre>`.
        let mut city_province: HashMap<String, Vec<String>> = HashMap::new();
        let mut prefixes: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for ch in &channels {
            if ch.region.province.is_empty() { continue; }
            let prov = normalize_name(&ch.region.province);
            if prov.is_empty() { continue; }
            prefixes.insert(prov);
            if ch.level != "city" { continue; }
            let name = normalize_name(&ch.name);
            for tail in GENRE_TAILS {
                let tail = normalize_name(tail);
                if tail.is_empty() || name == tail { continue; }
                if let Some(city) = name.strip_suffix(&tail) {
                    if city.chars().count() >= 2 {
                        let entry = city_province.entry(city.to_string()).or_default();
                        if !entry.contains(&ch.region.province) { entry.push(ch.region.province.clone()); }
                    }
                }
            }
        }
        // Carrier short names / full names, plus the brand words that appear as list prefixes.
        for brand in CARRIER_BRANDS { prefixes.insert(brand.to_string()); }
        // Longest first so `河北` does not win over `河北石家庄`.
        let mut prefixes: Vec<String> = prefixes.into_iter().filter(|p| p.chars().count() >= 2).collect();
        prefixes.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()));
        // Place index for the place+genre step: `三明新闻综合` can only reach `三明综合频道`
        // through the shared place `三明` and the shared genre word `综合`.
        let mut by_place: HashMap<(String, String), Vec<(usize, std::collections::BTreeSet<String>)>> = HashMap::new();
        for (i, ch) in channels.iter().enumerate() {
            let (place, genres) = split_place_genre(&ch.name);
            if place.is_empty() { continue; }
            by_place.entry((ch.media_type.clone(), place)).or_default().push((i, genres));
        }
        Self { channels, by_key, by_id, primary_keys, suffix_fanout, prefixes, city_province, by_place }
    }

    /// Number of channels.
    pub fn len(&self) -> usize { self.channels.len() }

    /// Whether the index is empty.
    pub fn is_empty(&self) -> bool { self.channels.is_empty() }

    /// All channels of a media type, ordered by channel number.
    ///
    /// The anchor file is *mostly* in number order but not strictly (a few HMT / 兵团 blocks sit out of
    /// place), so sorting here is what actually guarantees the playlist order docs/api.md promises.
    pub fn channels_of(&self, media: &str) -> Vec<(&str, &Channel)> {
        let mut out: Vec<(&str, &Channel)> = self.channels.iter().filter(|c| c.media_type == media).map(|c| (c.number.as_str(), c)).collect();
        out.sort_by(|a, b| a.0.cmp(b.0));
        out
    }

    /// Look up a channel by its stable id.
    pub fn by_id(&self, id: &str) -> Option<&Channel> { self.by_id.get(id).map(|&i| &self.channels[i]) }

    pub fn by_number(&self, number: &str) -> Option<&Channel> { self.channels.iter().find(|c| c.number == number) }

    /// Look up by tvg-id (anchor id) first, then by normalised name; only channels of the given media type (tv / radio) match.
    pub fn find(&self, tvg_id: Option<&str>, name: &str, media: &str) -> Option<&Channel> {
        self.match_with_evidence(tvg_id, name, media).map(|(ch, _)| ch)
    }

    /// Like [Self::find], also reporting how the entry matched (used for stream_channel.evidence).
    ///
    /// Steps 1-3 of docs/mapping.md §4: the tvg-id, then the normalised name, then the alias table.
    pub fn match_with_evidence(&self, tvg_id: Option<&str>, name: &str, media: &str) -> Option<(&Channel, MatchKind)> {
        if let Some(id) = tvg_id {
            let norm = normalize_id(id);
            if let Some(&i) = self.by_id.get(&norm) {
                if self.channels[i].media_type == media { return Some((&self.channels[i], MatchKind::IdEqual)); }
            }
        }
        let key = normalize_name(name);
        if key.is_empty() { return None; }
        let bucket = (media.to_string(), key.clone());
        if let Some(&i) = self.by_key.get(&bucket) {
            let kind = if self.primary_keys.contains(&bucket) { MatchKind::Name } else { MatchKind::Alias };
            return Some((&self.channels[i], kind));
        }
        // Step 4: drop a recognised leading qualifier (`上海动漫秀场` -> `动漫秀场`).
        if let Some(i) = self.strip_prefix_match(&key, media) { return Some((&self.channels[i], MatchKind::NameNorm)); }
        // Step 5: same place + a shared genre word, exactly one channel fitting (`三明新闻综合`).
        let i = self.place_genre_match(name, media)?;
        Some((&self.channels[i], MatchKind::PlaceGenre))
    }

    /// Match on `(place, genre words)` when exactly one channel of that place shares a genre word.
    ///
    /// The anchor holds canonical names (`三明综合频道`); lists write `三明新闻综合` or `三明综合`.
    /// Comparing the whole string can never join those, but the place plus one shared programming
    /// word can — provided the answer stays unique. A place with several channels (`临沂` has
    /// `临沂综合频道` and `临沂经济生活频道`) is ambiguous and stays unmatched, and `三明公共频道`
    /// does not reach `三明综合频道` because they share no genre word at all.
    fn place_genre_match(&self, name: &str, media: &str) -> Option<usize> {
        let (place, genres) = split_place_genre(name);
        if place.is_empty() { return None; }
        let candidates = self.by_place.get(&(media.to_string(), place))?;
        if genres.is_empty() {
            return if candidates.len() == 1 { Some(candidates[0].0) } else { None };
        }
        let mut hit: Option<usize> = None;
        for (idx, candidate_genres) in candidates {
            if genres.intersection(candidate_genres).next().is_none() { continue; }
            if hit.is_some() { return None; }  // more than one fits: do not guess
            hit = Some(*idx);
        }
        hit
    }

    /// Full match chain for one list entry: anchor id, display name, then `tvg-name`.
    ///
    /// `tvg-name` is the field a list author fills with the channel's real name when the display
    /// text is an abbreviation (`龙江卫视` + `tvg-name="黑龙江卫视"`, `内蒙新闻` + `tvg-name="内蒙古综合"`).
    /// Trying it after the display name recovers those without weakening any rule.
    pub fn match_entry(&self, tvg_id: Option<&str>, tvg_name: Option<&str>, name: &str, media: &str) -> Option<(&Channel, MatchKind)> {
        if let Some(hit) = self.match_with_evidence(tvg_id, name, media) { return Some(hit); }
        let tvg_name = tvg_name?.trim();
        if tvg_name.is_empty() || tvg_name == name.trim() { return None; }
        self.match_with_evidence(tvg_id, tvg_name, media)
    }

    /// Match `key` after removing one recognised leading qualifier, or `None`.
    ///
    /// Lists routinely qualify a channel with where it is carried or who operates it
    /// (`上海动漫秀场`, `CHC家庭影院`, `河南梨园频道`). Only a *known* qualifier may be
    /// stripped — an arbitrary prefix would turn `NewTV超级电视剧` into `电视剧` (CCTV-8).
    /// Two further guards keep the automatic path from guessing:
    ///
    /// - the remainder must be a distinctive name (not a genre word several channels share);
    /// - a qualifier naming a province/city must agree with the target channel's province.
    fn strip_prefix_match(&self, key: &str, media: &str) -> Option<usize> {
        for prefix in &self.prefixes {
            let Some(rest) = key.strip_prefix(prefix.as_str()) else { continue };
            if rest.is_empty() { continue; }
            let Some(&i) = self.by_key.get(&(media.to_string(), rest.to_string())) else { continue };
            if media == "tv" && self.suffix_fanout.get(rest).copied().unwrap_or(0) > 1 { continue; }
            if !self.province_agrees(prefix, &self.channels[i]) { continue; }
            return Some(i);
        }
        None
    }

    /// True when the qualifier asserts no province, or asserts the channel's own province.
    fn province_agrees(&self, qualifier: &str, channel: &Channel) -> bool {
        let mut asserted: Vec<&str> = Vec::new();
        for (city, provinces) in &self.city_province {
            if qualifier == city || qualifier.ends_with(city.as_str()) { asserted.extend(provinces.iter().map(String::as_str)); }
        }
        for province in self.channels.iter().map(|c| c.region.province.as_str()).filter(|p| !p.is_empty()) {
            let p = normalize_name(province);
            if !p.is_empty() && qualifier.starts_with(&p) { asserted.push(province); }
        }
        if asserted.is_empty() { return true; }
        if channel.level == "central" || channel.region.province.is_empty() { return true; }
        asserted.iter().any(|p| *p == channel.region.province)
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
    fn channels_of_sorts_by_number() {
        let json = r#"{"channels":[
          {"id":"b.cn","number":"0000000002","name":"乙","mediaType":"tv","level":"central","region":{"province":"北京"}},
          {"id":"a.cn","number":"0000000001","name":"甲","mediaType":"tv","level":"central","region":{"province":"北京"}},
          {"id":"r.cn","number":"0000001001","name":"台","mediaType":"radio","level":"central","region":{"province":"北京"}}
        ]}"#;
        let doc: Doc = serde_json::from_str(json).unwrap();
        let idx = AnchorIndex::build(doc.channels);
        let numbers: Vec<&str> = idx.channels_of("tv").into_iter().map(|(n, _)| n).collect();
        assert_eq!(numbers, vec!["0000000001", "0000000002"], "the anchor file order is not guaranteed");
        assert_eq!(idx.channels_of("radio").len(), 1);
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

    /// Fixture shaped like the real anchor: central channels, provinces, a city and a brand alias.
    fn fixture() -> AnchorIndex {
        let json = r#"{"channels":[
          {"id":"cctv1.cn","number":"0000000001","name":"CCTV-1 综合","aliases":["CCTV1","CCTV-1"],"mediaType":"tv","level":"central","region":{"province":"北京"}},
          {"id":"cctv4.cn","number":"0000000004","name":"CCTV-4 中文国际（亚洲）","aliases":["CCTV4"],"mediaType":"tv","level":"central","region":{"province":"北京"}},
          {"id":"cctv8.cn","number":"0000000008","name":"CCTV-8 电视剧","aliases":["CCTV8"],"mediaType":"tv","level":"central","region":{"province":"北京"}},
          {"id":"cctvstormfootball.cn","number":"0000000801","name":"风云足球","mediaType":"tv","level":"central","region":{"province":"北京"}},
          {"id":"chchometheater.cn","number":"0000000900","name":"家庭影院","mediaType":"tv","level":"central","region":{"province":"北京"}},
          {"id":"animationshowchannel.cn","number":"0000000921","name":"动漫秀场","mediaType":"tv","level":"central","region":{"province":"北京"}},
          {"id":"gdws.cn","number":"4400000001","name":"广东卫视","mediaType":"tv","level":"province","region":{"province":"广东"}},
          {"id":"shxwzhpd-310000.cn","number":"3100000001","name":"上海新闻综合频道","mediaType":"tv","level":"city","region":{"province":"上海"}},
          {"id":"hnjspd.cn","number":"4300000002","name":"湖南经视频道","mediaType":"tv","level":"province","region":{"province":"湖南"}},
          {"id":"jingmencomprehensivenewschannel.cn","number":"4208000001","name":"荆门新闻综合频道","mediaType":"tv","level":"city","region":{"province":"湖北"}},
          {"id":"zgzs.cn","number":"0000001001","name":"中国之声","aliases":["CNR1"],"mediaType":"radio","level":"central","region":{"province":"北京"}}
        ]}"#;
        let doc: Doc = serde_json::from_str(json).unwrap();
        AnchorIndex::build(doc.channels)
    }

    #[test]
    fn strips_carrier_quality_suffixes() {
        // bitrate / resolution / codec tags that carriers append
        assert_eq!(normalize_name("CCTV1 8M1080HEVC"), "cctv1");
        assert_eq!(normalize_name("江苏卫视 4M1080"), "江苏卫视");
        assert_eq!(normalize_name("CCTV3 3.5M1080"), "cctv3");
        assert_eq!(normalize_name("深圳卫视55M1080HEVC"), "深圳卫视");
        assert_eq!(normalize_name("CCTV5+ 7.5M1080HEVC"), "cctv5+");
        // a bare number after CCTV is the channel number, not a bitrate
        assert_eq!(normalize_name("CCTV5"), "cctv5");
        assert_eq!(normalize_name("CCTV5 体育"), "cctv5体育");
        assert_eq!(normalize_name("CCTV-5 体育 4M1080"), "cctv5体育");
        // an explicit 4K / 8K names a different channel and must survive
        assert_eq!(normalize_name("CCTV-4K"), "cctv4k");
        assert_eq!(normalize_name("CCTV-8K"), "cctv8k");
        assert_eq!(normalize_name("CCTV-16奥林匹克4K"), "cctv16奥林匹克4k");
    }

    #[test]
    fn normalizes_pipe_separators() {
        // F2: lists write `广东｜卫视`; without this the whole provincial block never matches.
        assert_eq!(normalize_name("广东｜卫视"), "广东卫视");
        assert_eq!(normalize_name("广东|卫视"), "广东卫视");
        assert_eq!(normalize_name("湖南金鹰955|Hunan"), "湖南金鹰955hunan");
    }

    #[test]
    fn normalizes_tvg_ids_before_comparing() {
        // F1: anchor ids are `cctv1.cn`; lists write `CCTV1.cn@SD`.
        assert_eq!(normalize_id("CCTV1.cn@SD"), "cctv1.cn");
        assert_eq!(normalize_id("  BeijingSatelliteTV.cn@HD "), "beijingsatellitetv.cn");
        assert_eq!(normalize_id("cctv1.cn"), "cctv1.cn");
        assert_eq!(normalize_id(""), "");

        let idx = fixture();
        // step 1 now actually fires
        let (ch, kind) = idx.match_with_evidence(Some("CCTV1.cn@SD"), "whatever", "tv").unwrap();
        assert_eq!((ch.id.as_str(), kind), ("cctv1.cn", MatchKind::IdEqual));
        let (ch, kind) = idx.match_with_evidence(Some("CCTV4.cn@HD"), "CCTV-4", "tv").unwrap();
        assert_eq!((ch.id.as_str(), kind), ("cctv4.cn", MatchKind::IdEqual));
    }

    #[test]
    fn strips_known_prefixes_only() {
        let idx = fixture();
        // brand / place qualifiers are recognised
        assert_eq!(idx.find(None, "CHC家庭影院", "tv").unwrap().id, "chchometheater.cn");
        assert_eq!(idx.find(None, "CCTV风云足球", "tv").unwrap().id, "cctvstormfootball.cn");
        assert_eq!(idx.find(None, "上海动漫秀场", "tv").unwrap().id, "animationshowchannel.cn");
        assert_eq!(idx.find(None, "上海｜动漫秀场", "tv").unwrap().id, "animationshowchannel.cn");
        // an arbitrary prefix must NOT be stripped: NewTV超级电视剧 is not CCTV-8
        assert!(idx.find(None, "NewTV超级电视剧", "tv").is_none());
        // a genre word shared by several channels is not a safe remainder
        assert!(idx.find(None, "福建电视剧", "tv").is_none());
    }

    #[test]
    fn matches_place_plus_shared_genre_word() {
        let json = r#"{"channels":[
          {"id":"smzhpd.cn","number":"3504000001","name":"三明综合频道","mediaType":"tv","level":"city","region":{"province":"福建"}},
          {"id":"lyzhpd.cn","number":"3713000001","name":"临沂综合频道","mediaType":"tv","level":"city","region":{"province":"山东"}},
          {"id":"lyjjsh.cn","number":"3713000002","name":"临沂经济生活频道","mediaType":"tv","level":"city","region":{"province":"山东"}},
          {"id":"yzdy.cn","number":"0000000912","name":"亚洲电影","mediaType":"tv","level":"central","region":{"province":"北京"}}
        ]}"#;
        let doc: Doc = serde_json::from_str(json).unwrap();
        let idx = AnchorIndex::build(doc.channels);
        // 新闻综合 shares 综合 with the anchor's 综合频道
        assert_eq!(idx.find(None, "三明新闻综合", "tv").unwrap().id, "smzhpd.cn");
        assert_eq!(idx.find(None, "三明综合", "tv").unwrap().id, "smzhpd.cn");
        // 公共 shares no genre word with 综合 -> must not guess
        assert!(idx.find(None, "三明公共频道", "tv").is_none());
        // a place with two channels and a genre that matches only one is still resolvable
        assert_eq!(idx.find(None, "临沂新闻综合频道", "tv").unwrap().id, "lyzhpd.cn");
        // ...but 公共 fits neither
        assert!(idx.find(None, "临沂公共频道", "tv").is_none());
        // 亚洲新闻 must not land on 亚洲电影
        assert!(idx.find(None, "亚洲新闻", "tv").is_none());
    }

    #[test]
    fn place_genre_never_uses_structural_words() {
        // 频道/台 are structure, not genre: they must not create an overlap on their own.
        let json = r#"{"channels":[
          {"id":"a.cn","number":"0000000001","name":"某某综合频道","mediaType":"tv","level":"city","region":{"province":"甲"}},
          {"id":"b.cn","number":"0000000002","name":"某某公共频道","mediaType":"tv","level":"city","region":{"province":"甲"}}
        ]}"#;
        let doc: Doc = serde_json::from_str(json).unwrap();
        let idx = AnchorIndex::build(doc.channels);
        assert!(idx.find(None, "某某科教频道", "tv").is_none(), "科教 is in neither");
        assert_eq!(idx.find(None, "某某综合", "tv").unwrap().id, "a.cn");
        assert_eq!(idx.find(None, "某某公共", "tv").unwrap().id, "b.cn");
    }

    #[test]
    fn prefix_must_not_contradict_the_province() {
        let idx = fixture();
        // 湖北经视 must not become 湖南经视频道
        assert!(idx.find(None, "湖北经视", "tv").is_none());
        // 河北荆门新闻 must not become 荆门新闻综合频道 (荆门 is in 湖北)
        assert!(idx.find(None, "河北荆门新闻", "tv").is_none());
        // the matching province still works
        assert_eq!(idx.find(None, "广东卫视", "tv").unwrap().id, "gdws.cn");
    }
}
