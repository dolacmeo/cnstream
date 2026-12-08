//! Channel → candidate streams and channel mapping.
//!
//! Moved out of the server crate so an embedder linking `cnstream-core` can answer
//! "which sources does channel X have?" without starting cnstream-server (fixlist §S-15).
//!
//! Ordering is part of the contract (docs/mapping.md §4 / docs/api.md §4):
//! tvg-id equality, then independent-source count, then probe result, then resolution,
//! then official domain, then bare IP last, then source priority.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::params;

use crate::anchor::{AnchorIndex, MatchKind};

/// One collected source of a channel.
#[derive(Debug, Clone)]
pub struct Cand {
    /// stream_key
    pub key: String,
    /// Normalised URL.
    pub url_norm: String,
    /// Source priority (p1..p4).
    pub priority: String,
    /// True when the stream is on an official domain.
    pub official: bool,
    /// True when the host is a bare IP address.
    pub ip_host: bool,
    /// Probe result: Some(true) works, Some(false) failed, None never probed.
    pub probe_ok: Option<bool>,
    /// Resolution height from the probe master playlist (0 = unknown).
    pub quality: u32,
    /// Name as written in the source list.
    pub name: String,
    /// True when the entry's tvg-id names this exact channel.
    pub tvg_match: bool,
    /// How many independent lists carried this URL.
    pub sources: usize,
}

/// One entry of the latest run for a media type.
#[derive(Debug, Clone)]
pub struct Item {
    pub probe_ok: Option<bool>,
    pub ip_host: bool,
    pub name: String,
    pub group: Option<String>,
    pub tvg_id: Option<String>,
    /// `tvg-name` from the EXTINF line: the list author's own spelling of the channel name.
    pub tvg_name: Option<String>,
    pub priority: String,
    pub url: String,
}

/// Result of mapping one run.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct MapStats {
    /// Entries examined.
    pub entries: usize,
    /// Rows written to stream_channel.
    pub mapped: usize,
    /// Distinct unmatched names recorded.
    pub unmatched: usize,
}

/// One stream → channel mapping row.
#[derive(Debug, Clone)]
pub struct MappingRow {
    pub stream_key: String,
    pub channel_id: String,
    pub media_type: String,
    pub evidence: String,
    pub score: f64,
}

/// One aggregated unmatched name.
#[derive(Debug, Clone)]
pub struct UnmatchedRow {
    pub source_id: String,
    pub name_norm: String,
    pub media_hint: Option<String>,
    pub count: usize,
}

/// Stable label and confidence of a match kind (docs/mapping.md §4 step 1-3 are automatic).
pub fn evidence_label(kind: MatchKind) -> &'static str {
    match kind {
        MatchKind::IdEqual => "id-equal",
        MatchKind::Name => "name",
        MatchKind::Alias => "alias",
        MatchKind::NameNorm => "name-norm",
        MatchKind::PlaceGenre => "place-genre",
    }
}

/// Confidence stored in stream_channel.score for a match kind.
pub fn evidence_score(kind: MatchKind) -> f64 {
    match kind {
        MatchKind::IdEqual => 1.0,
        MatchKind::Name => 1.0,
        MatchKind::Alias => 0.98,
        // Guarded prefix strip: deterministic, but one qualifier was dropped, so below an exact hit.
        MatchKind::NameNorm => 0.95,
        // Place + one shared genre word is weaker evidence than the channel's own name.
        MatchKind::PlaceGenre => 0.85,
    }
}

/// Source type column value for a media type (tv -> iptv, radio -> radio).
pub fn media_source_type(media: &str) -> &'static str {
    if media == "tv" { "iptv" } else { "radio" }
}

/// Media type of a source type column value.
pub fn media_of_source_type(source_type: &str) -> &'static str {
    if source_type == "iptv" { "tv" } else { "radio" }
}

/// Run id of the newest run that produced entries for a media type.
pub fn latest_run(conn: &rusqlite::Connection, media: &str) -> Result<String, String> {
    conn.query_row("SELECT run_id FROM entry WHERE source_id IN (SELECT source_id FROM source WHERE type=?) ORDER BY rowid DESC LIMIT 1", [media_source_type(media)], |r| r.get(0)).map_err(|e| e.to_string())
}

/// Entries of the latest run for one source type, deduplicated by stream_key.
pub fn load_items(conn: &rusqlite::Connection, source_type: &str) -> Result<Vec<Item>, String> {
    let run_id: String = conn.query_row("SELECT run_id FROM entry WHERE source_id IN (SELECT source_id FROM source WHERE type=?) ORDER BY rowid DESC LIMIT 1", [source_type], |r| r.get(0)).map_err(|e| e.to_string())?;
    // Join on the normalised stream_key, not on url_example: several entries can share one
    // stream_key while carrying different raw text (a rotating txSecret, a trailing '?'), and a
    // raw-text join silently drops every variant except the one stored as the example.
    let with_probe = "SELECT e.name, e.url_raw, e.group_declared, e.tvg_id, COALESCE(s.priority,'p4'), COALESCE(d.official,0), p.ok, e.extinf FROM entry e JOIN source s ON s.source_id=e.source_id LEFT JOIN stream st ON st.stream_key=e.stream_key LEFT JOIN domain d ON d.domain=st.domain LEFT JOIN probe p ON p.stream_key=st.stream_key WHERE e.run_id=? AND s.type=?";
    let without_probe = with_probe.replace(", p.ok FROM", ", NULL FROM").replace(" LEFT JOIN probe p ON p.stream_key=st.stream_key WHERE", " WHERE");
    let mut stmt = match conn.prepare(with_probe) { Ok(s) => s, Err(_) => conn.prepare(&without_probe).map_err(|e| e.to_string())? };
    let rows = stmt.query_map(params![run_id, source_type], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, String>(4)?, r.get::<_, i64>(5)?, r.get::<_, Option<i64>>(6)?, r.get::<_, Option<String>>(7)?))).map_err(|e| e.to_string())?;
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    for r in rows {
        let (name, url_raw, group, tvg_id, priority, _official, probe_ok, extinf) = r.map_err(|e| e.to_string())?;
        let Ok(n) = crate::urlnorm::norm_url(&url_raw) else { continue };
        if !seen.insert(n.key.clone()) { continue; }
        let tvg_name = extinf.as_deref().and_then(crate::parse::m3u::tvg_name);
        items.push(Item { probe_ok: probe_ok.map(|v| v == 1), ip_host: n.domain.parse::<std::net::IpAddr>().is_ok(), name: name.trim().to_string(), group, tvg_id, tvg_name, priority, url: n.url_raw.clone() });
    }
    Ok(items)
}

/// Channel number -> candidates (with probe status) for every distinct stream in the latest run.
pub fn grouped_candidates(conn: &rusqlite::Connection, anchor: &AnchorIndex, media: &str) -> BTreeMap<String, Vec<Cand>> {
    let source_type = media_source_type(media);
    // Join on entry.stream_key (the normalised key) rather than the raw URL text: several entries
    // can carry the same normalised stream with different raw text, and a raw-text join drops all
    // of them except the one stored as stream.url_example.
    let sql = "SELECT e.name, e.tvg_id, st.stream_key, st.url_norm, COALESCE(s.priority,'p4'), COALESCE(d.official,0), p.ok, COALESCE(p.quality,0), e.source_id, e.extinf FROM entry e JOIN source s ON s.source_id=e.source_id JOIN stream st ON st.stream_key=e.stream_key LEFT JOIN domain d ON d.domain=st.domain LEFT JOIN probe p ON p.stream_key=st.stream_key WHERE e.run_id=(SELECT run_id FROM entry WHERE source_id IN (SELECT source_id FROM source WHERE type=?) ORDER BY rowid DESC LIMIT 1) AND s.type=?";
    let without_probe = sql.replace(", p.ok, COALESCE(p.quality,0),", ", NULL, 0,").replace(" LEFT JOIN probe p ON p.stream_key=st.stream_key WHERE", " WHERE");
    // extinf is optional: a database written before the column existed still has the row shape.
    let mut stmt = match conn.prepare(sql) { Ok(s) => s, Err(_) => match conn.prepare(&without_probe) { Ok(s) => s, Err(_) => return BTreeMap::new() } };
    let rows = match stmt.query_map(params![source_type, source_type], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, i64>(5)?, r.get::<_, Option<i64>>(6)?, r.get::<_, i64>(7)?, r.get::<_, String>(8)?, r.get::<_, Option<String>>(9)?))) { Ok(r) => r, Err(_) => return BTreeMap::new() };
    let mut groups: BTreeMap<String, Vec<Cand>> = BTreeMap::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut sources_of: HashMap<String, HashSet<String>> = HashMap::new();
    let mut tvg_match_of: HashSet<String> = HashSet::new();
    let mut first_group: HashMap<String, String> = HashMap::new();
    let mut meta: HashMap<String, Cand> = HashMap::new();
    for r in rows.flatten() {
        let (name, tvg_id, key, url_norm, priority, official, ok, quality, source_id, extinf) = r;
        let tvg_name = extinf.as_deref().and_then(crate::parse::m3u::tvg_name);
        let channel = anchor.match_entry(tvg_id.as_deref(), tvg_name.as_deref(), &name, media).map(|(ch, _)| ch);
        let group = channel.map(|c| c.number.clone()).unwrap_or_else(|| format!("z{}", name_key(&name)));
        sources_of.entry(key.clone()).or_default().insert(source_id);
        if channel.is_some_and(|c| Some(c.id.as_str()) == tvg_id.as_deref()) { tvg_match_of.insert(key.clone()); }
        first_group.entry(key.clone()).or_insert(group);
        if !seen.insert(key.clone()) { continue; }
        let ip_host = url::Url::parse(&url_norm).ok().and_then(|u| u.host_str().map(|h| h.trim_matches('[').trim_matches(']').parse::<std::net::IpAddr>().is_ok())).unwrap_or(false);
        meta.insert(key.clone(), Cand { key, url_norm, priority, official: official != 0, ip_host, probe_ok: ok.map(|v| v == 1), quality: quality.max(0) as u32, name: name.trim().to_string(), tvg_match: false, sources: 1 });
    }
    for (key, mut cand) in meta {
        cand.sources = sources_of.get(&key).map(|s| s.len()).unwrap_or(1);
        cand.tvg_match = tvg_match_of.contains(&key);
        if let Some(g) = first_group.get(&key) { groups.entry(g.clone()).or_default().push(cand); }
    }
    groups
}

/// Sources of one channel, best first (the ordering documented in docs/mapping.md §4).
pub fn channel_candidates(conn: &rusqlite::Connection, anchor: &AnchorIndex, media: &str, number: &str) -> Vec<Cand> {
    let mut items = grouped_candidates(conn, anchor, media).into_iter().find(|(g, _)| g == number).map(|(_, v)| v).unwrap_or_default();
    rank(&mut items);
    items
}

/// Sort candidates by the documented order (shared by play, probe and embedders).
pub fn rank(items: &mut [Cand]) {
    items.sort_by(|a, b| {
        b.tvg_match.cmp(&a.tvg_match)
            .then(b.sources.cmp(&a.sources))
            .then(probe_tier(b.probe_ok).cmp(&probe_tier(a.probe_ok)))
            .then(b.quality.cmp(&a.quality))
            .then(b.official.cmp(&a.official))
            .then(a.ip_host.cmp(&b.ip_host))
            .then(a.priority.cmp(&b.priority))
    });
}

fn probe_tier(ok: Option<bool>) -> u8 { match ok { Some(true) => 2, None => 1, Some(false) => 0 } }

/// Distinct (stream_key, url_norm) candidates per channel for probing.
pub fn probe_candidates(conn: &rusqlite::Connection, anchor: &AnchorIndex, media: &str, per_channel: usize) -> Vec<(String, String)> {
    probe_candidates_for(conn, anchor, media, per_channel, None)
}

/// Like [probe_candidates], optionally restricted to the given channel numbers.
pub fn probe_candidates_for(conn: &rusqlite::Connection, anchor: &AnchorIndex, media: &str, per_channel: usize, only: Option<&HashSet<String>>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (group, mut items) in grouped_candidates(conn, anchor, media) {
        if let Some(set) = only { if !set.contains(&group) { continue; } }
        items.sort_by(|a, b| b.tvg_match.cmp(&a.tvg_match).then(b.sources.cmp(&a.sources)).then(a.priority.cmp(&b.priority)).then(b.official.cmp(&a.official)));
        out.extend(items.into_iter().take(per_channel).map(|c| (c.key, c.url_norm)));
    }
    out
}

/// Channel numbers whose first 12 candidates contain no probed-ok stream.
pub fn groups_without_ok(conn: &rusqlite::Connection, anchor: &AnchorIndex, media: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for (group, mut items) in grouped_candidates(conn, anchor, media) {
        items.sort_by(|a, b| b.tvg_match.cmp(&a.tvg_match).then(b.sources.cmp(&a.sources)).then(a.priority.cmp(&b.priority)).then(b.official.cmp(&a.official)));
        if !items.iter().take(12).any(|c| c.probe_ok == Some(true)) { out.insert(group); }
    }
    out
}

/// Grouping key for entries that do not match an anchor channel (mirrors the server playlist grouping).
pub fn name_key(name: &str) -> String {
    let mut n = name.trim().to_lowercase();
    for noise in ["高清", "超清", "蓝光", "标清", "纯净", "hd", "fhd", "4k", "8k", "直播", "频道"] { n = n.replace(noise, ""); }
    n.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Map one run's entries to anchor channels.
///
/// Only steps 1-3 of docs/mapping.md §4 are automatic (tvg-id equality, name, alias);
/// everything else is aggregated into `UnmatchedRow` for manual review — a wrong mapping is worse than none.
pub fn map_run(conn: &rusqlite::Connection, anchor: &AnchorIndex, run_id: &str) -> Result<(Vec<MappingRow>, HashMap<(String, String), UnmatchedRow>, MapStats), String> {
    let mut stmt = conn.prepare("SELECT e.source_id, e.name, e.tvg_id, e.group_declared, e.url_raw, s.type, e.extinf FROM entry e JOIN source s ON s.source_id=e.source_id WHERE e.run_id=? AND s.type IN ('iptv','radio')").map_err(|e| e.to_string())?;
    let rows = stmt.query_map([run_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, Option<String>>(6)?))).map_err(|e| e.to_string())?;
    let mut stats = MapStats::default();
    let mut mappings: Vec<MappingRow> = Vec::new();
    let mut unmatched: HashMap<(String, String), UnmatchedRow> = HashMap::new();
    for row in rows.flatten() {
        let (source_id, name, tvg_id, group, url_raw, source_type, extinf) = row;
        stats.entries += 1;
        let Ok(norm) = crate::urlnorm::norm_url(&url_raw) else { continue };
        let media = media_of_source_type(&source_type);
        let tvg_name = extinf.as_deref().and_then(crate::parse::m3u::tvg_name);
        match anchor.match_entry(tvg_id.as_deref(), tvg_name.as_deref(), &name, media) {
            Some((channel, kind)) => {
                mappings.push(MappingRow { stream_key: norm.key.clone(), channel_id: channel.id.clone(), media_type: media.to_string(), evidence: evidence_label(kind).to_string(), score: evidence_score(kind) });
            }
            None => stats.unmatched_from(&mut unmatched, &source_id, &name, group.as_deref()),
        }
    }
    stats.mapped = mappings.len();
    stats.unmatched = unmatched.len();
    Ok((mappings, unmatched, stats))
}

impl MapStats {
    fn unmatched_from(&self, acc: &mut HashMap<(String, String), UnmatchedRow>, source_id: &str, name: &str, group: Option<&str>) {
        let norm = crate::anchor::normalize_name(name);
        if norm.is_empty() { return; }
        let entry = acc.entry((source_id.to_string(), norm.clone())).or_insert_with(|| UnmatchedRow { source_id: source_id.to_string(), name_norm: norm.clone(), media_hint: media_hint(name, group), count: 0 });
        entry.count += 1;
    }
}

fn media_hint(name: &str, group: Option<&str>) -> Option<String> {
    let hay = format!("{} {}", name, group.unwrap_or_default()).to_lowercase();
    if hay.contains("广播") || hay.contains("radio") || hay.contains("fm") { Some("radio".into()) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_key_strips_quality_noise() {
        assert_eq!(name_key("CCTV-1 综合高清"), "cctv-1综合");
    }

    #[test]
    fn rank_prefers_tvg_then_sources_then_probe() {
        let cand = |key: &str, tvg: bool, sources: usize, ok: Option<bool>, quality: u32, ip: bool| Cand {
            key: key.into(), url_norm: format!("http://{key}.invalid/a.m3u8"), priority: "p4".into(), official: false,
            ip_host: ip, probe_ok: ok, quality, name: key.into(), tvg_match: tvg, sources,
        };
        let mut items = vec![
            cand("b", false, 1, Some(true), 1080, false),
            cand("a", true, 1, None, 0, false),
            cand("c", false, 3, Some(false), 0, true),
        ];
        rank(&mut items);
        assert_eq!(items[0].key, "a", "tvg-id match wins");
        assert_eq!(items[1].key, "c", "more independent sources win over probe");
        assert_eq!(items[2].key, "b");
    }
}