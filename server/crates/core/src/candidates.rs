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
    /// Entries dropped by the noise gate before mapping.
    pub noise: usize,
    /// Entries whose own match was rejected because the group-title names another province.
    pub group_conflict: usize,
    /// Entries whose tvg-id / tvg-name was ignored as bulk-copied within its source.
    pub tvg_bulk: usize,
    /// Entries whose own match lost the stream-level adjudication.
    pub stream_conflict_entries: usize,
    /// Streams left unmapped because no channel reached the two-thirds threshold.
    pub unresolved_streams: usize,
    /// Entries that took the channel of the other entries on the same stream (unanimous only).
    pub inherited: usize,
    /// Entries whose channel came from a reviewed URL token instead of the list's label.
    pub url_evidence: usize,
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
        MatchKind::Url => "url",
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
        // The URL naming the channel (reviewed token) outranks the list's own label.
        MatchKind::Url => 0.99,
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

/// True when `/p/` may forward to the stream's URL: its port (explicit or the scheme default) is listed.
pub fn port_allowed(url_norm: &str, ports: &[u16]) -> bool {
    match url::Url::parse(url_norm) {
        Ok(u) => u.port_or_known_default().map(|p| ports.contains(&p)).unwrap_or(false),
        Err(_) => false,
    }
}

/// Channel number -> candidates (with probe status) for every distinct stream in the latest run.
pub fn grouped_candidates(conn: &rusqlite::Connection, anchor: &AnchorIndex, media: &str) -> BTreeMap<String, Vec<Cand>> {
    grouped_candidates_with(conn, anchor, media, None)
}

/// Like [grouped_candidates], optionally hiding streams `/p/` may not forward to.
///
/// The reachability probe may reach ports the forwarder refuses (`forward.probe_ports`), so a
/// probed-ok stream on such a port must not be offered to a player: playback would answer 403.
pub fn grouped_candidates_with(conn: &rusqlite::Connection, anchor: &AnchorIndex, media: &str, forward_ports: Option<&[u16]>) -> BTreeMap<String, Vec<Cand>> {
    let mut groups: BTreeMap<String, Vec<Cand>> = BTreeMap::new();
    // Entries go through resolve_run, so the playlist shows exactly what map_run would write:
    // the same gates and the same stream-level adjudication (audit 2026-12-16).
    let Ok(run_id) = latest_run(conn, media) else { return groups };
    let Ok(resolved) = resolve_run(conn, anchor, &run_id) else { return groups };
    let matches = resolved.entries;
    // stream-level facts: normalised URL, official domain, probe result, resolution
    let mut meta: HashMap<String, (String, bool, Option<bool>, u32)> = HashMap::new();
    if let Ok(mut stmt) = conn.prepare("SELECT st.stream_key, st.url_norm, COALESCE(d.official,0), p.ok, COALESCE(p.quality,0) FROM stream st LEFT JOIN domain d ON d.domain=st.domain LEFT JOIN probe p ON p.stream_key=st.stream_key") {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, Option<i64>>(3)?, r.get::<_, i64>(4)?))) {
            for r in rows.flatten() { meta.insert(r.0, (r.1, r.2 != 0, r.3.map(|v| v == 1), r.4.max(0) as u32)); }
        }
    }
    let mut sources_of: HashMap<String, usize> = HashMap::new();
    if let Ok(mut stmt) = conn.prepare("SELECT stream_key, COUNT(*) FROM stream_source GROUP BY stream_key") {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))) {
            for r in rows.flatten() { sources_of.insert(r.0, r.1.max(1) as usize); }
        }
    }
    // one candidate per stream: the best-scoring entry decides the group
    let mut best: HashMap<String, (f64, String, Cand)> = HashMap::new();
    for m in matches {
        if m.skip.is_some() || m.media != media { continue; }
        let group = match (&m.channel_id, &m.channel_number) {
            (Some(_), Some(n)) => n.clone(),
            _ => format!("z{}", name_key(&m.name)),
        };
        // F7: playlist and /play must only offer channels whose stream row exists. resolve_run reads
        // entries directly, so an orphan entry (no stream row) must not become a listed candidate.
        let Some((url_norm, official, probe_ok, quality)) = meta.get(&m.stream_key).cloned() else { continue };
        if let Some(ports) = forward_ports { if !port_allowed(&url_norm, ports) { continue; } }
        let ip_host = url::Url::parse(&url_norm).ok().and_then(|u| u.host_str().map(|h| h.trim_matches('[').trim_matches(']').parse::<std::net::IpAddr>().is_ok())).unwrap_or(false);
        let cand = Cand { key: m.stream_key.clone(), url_norm, priority: m.priority, official, ip_host, probe_ok, quality, name: m.name, tvg_match: m.evidence == Some("id-equal"), sources: sources_of.get(&m.stream_key).copied().unwrap_or(1) };
        let better = match best.get(&m.stream_key) {
            None => true,
            Some((score, old_group, _)) => m.score > *score || (m.score == *score && group < *old_group),
        };
        if better { best.insert(m.stream_key.clone(), (m.score, group, cand)); }
    }
    for (_, (_, group, cand)) in best { groups.entry(group).or_default().push(cand); }
    groups
}

/// Sources of one channel, best first (the ordering documented in docs/mapping.md §4).
pub fn channel_candidates(conn: &rusqlite::Connection, anchor: &AnchorIndex, media: &str, number: &str) -> Vec<Cand> {
    channel_candidates_with(conn, anchor, media, number, None)
}

/// Like [channel_candidates], optionally hiding streams `/p/` may not forward to.
pub fn channel_candidates_with(conn: &rusqlite::Connection, anchor: &AnchorIndex, media: &str, number: &str, forward_ports: Option<&[u16]>) -> Vec<Cand> {
    let mut items = grouped_candidates_with(conn, anchor, media, forward_ports).into_iter().find(|(g, _)| g == number).map(|(_, v)| v).unwrap_or_default();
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

static TIMESTAMP: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| regex::Regex::new(r"\d{4}-\d{2}-\d{2}|\d{1,2}:\d{2}:\d{2}").unwrap());

/// First path segments of live-room proxy playlists (Douyu / Huya / YY rooms are not TV channels).
const ROOM_PROXY_SEGMENTS: [&str; 7] = ["douyu", "huya", "yy", "douyin", "bilibili", "twitch", "soop"];

/// Why an entry never reaches mapping (audit 2026-12-16): timestamps and test lines, live-room proxies,
/// YouTube converters, short videos and TV audio feeds are not TV / radio channels.
pub fn noise_reason(name: &str, group: Option<&str>, url_raw: &str) -> Option<&'static str> {
    if TIMESTAMP.is_match(name) || name.contains("更新时间") || name.contains("列表更新") { return Some("timestamp"); }
    if name.contains("测试") { return Some("test"); }
    let group = group.unwrap_or_default();
    if group.contains("伴音") || name.contains("伴音") { return Some("tv-audio"); }
    if let Ok(u) = url::Url::parse(url_raw.trim()) {
        let host = u.host_str().unwrap_or_default().to_ascii_lowercase();
        let path = u.path().to_ascii_lowercase();
        if host.starts_with("ytm2.") || host.ends_with("yuanhsing.cf") { return Some("youtube-proxy"); }
        let first = path.trim_start_matches('/').split('/').next().unwrap_or_default();
        if ROOM_PROXY_SEGMENTS.contains(&first) { return Some("live-room-proxy"); }
        if path.ends_with(".mp4") { return Some("mp4"); }
    }
    None
}

/// True when the list's group-title names exactly one province and the channel belongs to another.
/// A group that names several provinces at once (`港澳台`, `香港澳门`) is a category, not a claim.
/// `provinces` is every non-central province in the anchor (docs/channel-alignment.md §2.3).
fn group_contradicts(provinces: &[String], group: Option<&str>, channel: &crate::anchor::Channel) -> bool {
    let Some(group) = group.filter(|g| !g.is_empty()) else { return false };
    if channel.level == "central" || channel.region.province.is_empty() { return false; }
    let named: Vec<&String> = provinces.iter().filter(|p| group.contains(p.as_str())).collect();
    named.len() == 1 && *named[0] != channel.region.province
}

/// Group veto for an entry's own match: only a weak match (prefix strip / place + genre) is overruled;
/// an exact name, alias or tvg-id hit is stronger than a group-title the list itself may have got wrong
/// (`重庆新闻` filed under `四川`, URL on the Chongqing broadcaster's own domain).
fn group_conflicts(provinces: &[String], group: Option<&str>, channel: &crate::anchor::Channel, kind: MatchKind) -> bool {
    matches!(kind, MatchKind::NameNorm | MatchKind::PlaceGenre) && group_contradicts(provinces, group, channel)
}

/// Weight of one entry's vote: a better source and stronger evidence count for more.
fn vote_weight(priority: &str, kind: MatchKind) -> f64 {
    let source = match priority { "p1" => 4.0, "p2" => 3.0, "p3" => 2.0, _ => 1.0 };
    let evidence = match kind { MatchKind::IdEqual => 1.2, MatchKind::Name => 1.0, MatchKind::Alias => 0.9, MatchKind::NameNorm => 0.7, MatchKind::PlaceGenre => 0.6, MatchKind::Url => 3.0 };
    source * evidence
}

/// The channel a stream URL names, through the reviewed tokens in `url_token`.
///
/// Host and path are split on non-alphanumerics and compared as whole tokens, so `cctv4k` matches
/// `/live/cctv4k.m3u8` but not `/live/cctv4k2.m3u8`. The longest matching token wins.
fn url_channel(table: &HashMap<String, String>, anchor: &AnchorIndex, url_raw: &str) -> Option<(String, String, String)> {
    if table.is_empty() { return None; }
    let parsed = url::Url::parse(url_raw.trim()).ok()?;
    let mut best: Option<(usize, String)> = None;
    for part in [parsed.host_str().unwrap_or_default().to_string(), parsed.path().to_string()] {
        for token in part.to_ascii_lowercase().split(|c: char| !c.is_ascii_alphanumeric()) {
            if token.len() < 4 { continue; }
            if let Some(id) = table.get(token) {
                if best.as_ref().map(|(len, _)| token.len() > *len).unwrap_or(true) { best = Some((token.len(), id.clone())); }
            }
        }
    }
    let (_, id) = best?;
    let ch = anchor.by_id(&id)?;
    Some((ch.id.clone(), ch.number.clone(), ch.media_type.clone()))
}

/// Adjudicate one stream from the channels its own-matching entries point at.
///
/// Returns the channel and whether every voter agreed. Unanimous streams may be inherited by entries
/// that did not match on their own; a contested stream needs a two-thirds weight share, and without it
/// the stream stays unmapped (a wrong mapping is worse than none).
pub fn adjudicate(votes: &[(String, f64)]) -> Option<(String, bool)> {
    let (first, _) = votes.first()?;
    if votes.iter().all(|(c, _)| c == first) { return Some((first.clone(), true)); }
    let mut totals: HashMap<&str, f64> = HashMap::new();
    let mut sum = 0.0;
    for (c, w) in votes {
        *totals.entry(c.as_str()).or_insert(0.0) += w;
        sum += w;
    }
    let (top, top_weight) = totals.into_iter().max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))?;
    if sum > 0.0 && top_weight / sum >= 2.0 / 3.0 { Some((top.to_string(), false)) } else { None }
}

/// One entry of a run after the gates and the stream-level adjudication.
#[derive(Debug, Clone)]
pub struct EntryMatch {
    pub source_id: String,
    pub name: String,
    pub tvg_id: Option<String>,
    pub tvg_name: Option<String>,
    pub group: Option<String>,
    pub stream_key: String,
    pub url_norm: String,
    pub priority: String,
    /// tv / radio, from the source type.
    pub media: String,
    pub channel_id: Option<String>,
    pub channel_number: Option<String>,
    pub evidence: Option<&'static str>,
    pub score: f64,
    /// Set when the noise gate dropped the entry.
    pub skip: Option<&'static str>,
}

/// Counters of one resolve pass.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct ResolveStats {
    pub entries: usize,
    pub noise: usize,
    pub group_conflict: usize,
    pub tvg_bulk: usize,
    pub stream_conflict_entries: usize,
    pub unresolved_streams: usize,
    pub inherited: usize,
    pub own: usize,
    pub url_evidence: usize,
}

struct RawEntry {
    run_id: String,
    source_id: String,
    name: String,
    tvg_id: Option<String>,
    group: Option<String>,
    url_raw: String,
    extinf: Option<String>,
    stream_key: Option<String>,
    source_type: String,
    priority: String,
}

struct Own {
    channel_id: String,
    number: String,
    media: String,
    kind: MatchKind,
}

/// The entry's own match, or `None` when it does not match or its group contradicts the channel.
fn own_match(anchor: &AnchorIndex, provinces: &[String], e: &RawEntry, tvg_id: Option<&str>, tvg_name: Option<&str>) -> (Option<Own>, bool) {
    let media = media_of_source_type(&e.source_type);
    match anchor.match_entry(tvg_id, tvg_name, &e.name, media) {
        Some((ch, kind)) => {
            if group_conflicts(provinces, e.group.as_deref(), ch, kind) { return (None, true); }
            (Some(Own { channel_id: ch.id.clone(), number: ch.number.clone(), media: ch.media_type.clone(), kind }), false)
        }
        None => (None, false),
    }
}

/// Resolve every entry of one run to a channel: noise gate, tvg bulk filter, group veto, own match,
/// then stream-level adjudication over all entries that ever carried the same stream address.
///
/// `map_run` and `grouped_candidates` both go through here, so the playlist and `stream_channel`
/// cannot disagree (audit 2026-12-16: 71% of the wrong mappings were entries inheriting a mapping
/// from another entry on the same stream).
pub fn resolve_run(conn: &rusqlite::Connection, anchor: &AnchorIndex, run_id: &str) -> Result<Resolved, String> {
    let mut stmt = conn.prepare("SELECT e.run_id, e.source_id, e.name, e.tvg_id, e.group_declared, e.url_raw, e.extinf, e.stream_key, s.type, COALESCE(s.priority,'p4') FROM entry e JOIN source s ON s.source_id=e.source_id WHERE e.stream_key IS NOT NULL AND s.type IN ('iptv','radio')").map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| Ok(RawEntry {
        run_id: r.get(0)?, source_id: r.get(1)?, name: r.get(2)?, tvg_id: r.get(3)?, group: r.get(4)?,
        url_raw: r.get(5)?, extinf: r.get(6)?, stream_key: r.get(7)?, source_type: r.get(8)?, priority: r.get(9)?,
    })).map_err(|e| e.to_string())?;
    let all: Vec<RawEntry> = rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    drop(stmt);

    // A tvg value copied onto many differently named entries of one source carries no information
    // (38 `咪咕直播 N` entries all carrying `咪咕体育`). Quality variants of one channel
    // (`江苏卫视` / `江苏卫视 50 FPS` / `江苏卫视 4K`) share a tvg value legitimately, so a value only
    // counts as bulk-copied when fewer than half of its entries look like the channel it names.
    let mut tvg_use: HashMap<(String, String, bool), (usize, HashSet<String>, usize)> = HashMap::new();
    for e in &all {
        let tn = e.extinf.as_deref().and_then(crate::parse::m3u::tvg_name);
        let media = media_of_source_type(&e.source_type);
        for (value, is_id) in [(e.tvg_id.as_deref(), true), (tn.as_deref(), false)] {
            if let Some(v) = value {
                let slot = tvg_use.entry((e.source_id.clone(), v.to_string(), is_id)).or_default();
                slot.0 += 1;
                if slot.1.insert(e.name.clone()) {
                    // the channel the tvg value names, by id or by name, and the keys it answers to
                    let value_channel = if is_id {
                        anchor.by_id(&crate::anchor::normalize_id(v)).or_else(|| anchor.find(None, v, media)).map(|ch| ch.id.clone())
                    } else {
                        anchor.find(None, v, media).map(|ch| ch.id.clone())
                    };
                    let value_keys = value_channel.map(|id| anchor.keys_of(&id)).unwrap_or_default();
                    let name_key = crate::anchor::normalize_name(&e.name);
                    // a variant starts with (or is a prefix of) one of the channel's own keys; a name of at
                    // least 3 characters may also merely contain one (`纪实科教` in `北京纪实科教`), but
                    // short ones must not (`5` in `cctv5体育` is another channel's key)
                    let looks_like = value_keys.iter().any(|vk| {
                        name_key.starts_with(vk.as_str()) || vk.starts_with(name_key.as_str())
                            || (name_key.chars().count().min(vk.chars().count()) >= 3 && (name_key.contains(vk.as_str()) || vk.contains(name_key.as_str())))
                    });
                    if !name_key.is_empty() && looks_like { slot.2 += 1; }
                }
            }
        }
    }
    let is_bulk = |source: &str, value: Option<&str>, is_id: bool| -> bool {
        value.is_some_and(|v| tvg_use.get(&(source.to_string(), v.to_string(), is_id)).is_some_and(|(n, names, consistent)| *n >= 3 && names.len() >= 2 && *consistent * 2 < *n))
    };

    let mut province_set: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for media in ["tv", "radio"] {
        for (_, ch) in anchor.channels_of(media) {
            if !ch.region.province.is_empty() && ch.region.province != "中央" { province_set.insert(ch.region.province.clone()); }
        }
    }
    let provinces: Vec<String> = province_set.into_iter().collect();

    // Reviewed URL evidence tokens (scripts/apply_url_tokens.py): token -> channel id.
    let mut url_tokens: HashMap<String, String> = HashMap::new();
    if let Ok(mut stmt) = conn.prepare("SELECT token, channel_id FROM url_token") {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
            for r in rows.flatten() { url_tokens.insert(r.0, r.1); }
        }
    }

    // stream -> (source, channel) -> that source's best vote for that channel: one source, one vote
    let mut votes: HashMap<String, HashMap<(String, String), (f64, MatchKind)>> = HashMap::new();
    // stream -> every entry's vote, used when the source-level vote does not settle the stream
    let mut entry_votes: HashMap<String, Vec<(String, f64, MatchKind)>> = HashMap::new();
    let mut own_of: Vec<Option<Own>> = Vec::with_capacity(all.len());
    let mut conflict_of: Vec<bool> = Vec::with_capacity(all.len());
    let mut skip_of: Vec<Option<&'static str>> = Vec::with_capacity(all.len());
    let mut bulk_of: Vec<bool> = Vec::with_capacity(all.len());
    for e in &all {
        let skip = noise_reason(&e.name, e.group.as_deref(), &e.url_raw);
        let tn = e.extinf.as_deref().and_then(crate::parse::m3u::tvg_name);
        let tvg_id = e.tvg_id.as_deref().filter(|v| !is_bulk(&e.source_id, Some(v), true));
        let tvg_name = tn.as_deref().filter(|v| !is_bulk(&e.source_id, Some(v), false));
        let bulk = (e.tvg_id.is_some() && tvg_id.is_none()) || (tn.is_some() && tvg_name.is_none());
        let (mut own, conflict) = if skip.is_some() { (None, false) } else { own_match(anchor, &provinces, e, tvg_id, tvg_name) };
        // A reviewed URL token outranks the list's own label: `CCTV-4` on a `cctv4k` stream is CCTV-4K.
        // When the label already agrees the name evidence is kept, so `evidence` still says how the
        // entry was recognised.
        if skip.is_none() {
            if let Some((id, number, media)) = url_channel(&url_tokens, anchor, &e.url_raw) {
                // only within the entry's own media type: a radio list's `CNR-1` on a CCTV-2 audio
                // stream is not a TV channel for the radio playlist
                if media == media_of_source_type(&e.source_type) && !own.as_ref().is_some_and(|o| o.channel_id == id) {
                    own = Some(Own { channel_id: id, number, media, kind: MatchKind::Url });
                }
            }
        }
        if let (Some(o), Some(sk)) = (&own, e.stream_key.as_deref()) {
            // one source, one vote per channel: a list that repeats the same stream under the same
            // channel does not get more say than a list that lists it once
            let w = vote_weight(&e.priority, o.kind);
            let slot = votes.entry(sk.to_string()).or_default().entry((e.source_id.clone(), o.channel_id.clone())).or_insert((0.0, o.kind));
            if w > slot.0 { *slot = (w, o.kind); }
            entry_votes.entry(sk.to_string()).or_default().push((o.channel_id.clone(), w, o.kind));
        }
        own_of.push(own);
        conflict_of.push(conflict);
        skip_of.push(skip);
        bulk_of.push(bulk);
    }

    let mut stats = ResolveStats::default();
    let mut out: Vec<EntryMatch> = Vec::new();

    // Streams this run touches: the verdict is decided by every entry that ever carried the address,
    // so the row written for a stream does not depend on which run happened to list it.
    let mut touched: Vec<String> = Vec::new();
    let mut seen_touched: HashSet<String> = HashSet::new();
    for e in &all {
        if e.run_id == run_id {
            if let Some(sk) = e.stream_key.as_deref() {
                if seen_touched.insert(sk.to_string()) { touched.push(sk.to_string()); }
            }
        }
    }
    let mut verdict_of: HashMap<String, Option<(String, bool)>> = HashMap::new();
    let mut streams: Vec<MappingRow> = Vec::new();
    for sk in &touched {
        let empty = HashMap::new();
        let v = votes.get(sk).unwrap_or(&empty);
        let flat: Vec<(String, f64)> = v.iter().map(|((_, c), (w, _))| (c.clone(), *w)).collect();
        let entries = entry_votes.get(sk).map(|v| v.as_slice()).unwrap_or(&[]);
        // one source, one vote decides; when that does not settle the stream (two sources tie), the
        // entries themselves vote, where a label a list repeats still counts
        let verdict = adjudicate(&flat).or_else(|| {
            let by_entry: Vec<(String, f64)> = entries.iter().map(|(c, w, _)| (c.clone(), *w)).collect();
            adjudicate(&by_entry)
        });
        if let Some((c, _)) = &verdict {
            let best = entries.iter().filter(|(ch, _, _)| ch == c).max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
            if let Some((_, _, kind)) = best {
                let media_type = anchor.by_id(c).map(|ch| ch.media_type.clone()).unwrap_or_default();
                streams.push(MappingRow { stream_key: sk.clone(), channel_id: c.clone(), media_type, evidence: evidence_label(*kind).to_string(), score: evidence_score(*kind) });
            }
        }
        verdict_of.insert(sk.clone(), verdict);
    }

    let mut unresolved: HashSet<String> = HashSet::new();
    for (i, e) in all.iter().enumerate() {
        if e.run_id != run_id { continue; }
        let Some(sk) = e.stream_key.as_deref() else { continue };
        let Ok(norm) = crate::urlnorm::norm_url(&e.url_raw) else { continue };
        if norm.key != sk { continue; }
        stats.entries += 1;
        let media = media_of_source_type(&e.source_type).to_string();
        let tvg_name = e.extinf.as_deref().and_then(crate::parse::m3u::tvg_name);
        let mut item = EntryMatch {
            source_id: e.source_id.clone(), name: e.name.trim().to_string(), tvg_id: e.tvg_id.clone(), tvg_name,
            group: e.group.clone(), stream_key: sk.to_string(), url_norm: norm.url_norm, priority: e.priority.clone(),
            media, channel_id: None, channel_number: None, evidence: None, score: 0.0, skip: skip_of[i],
        };
        if item.skip.is_some() {
            stats.noise += 1;
            out.push(item);
            continue;
        }
        if bulk_of[i] { stats.tvg_bulk += 1; }
        if conflict_of[i] { stats.group_conflict += 1; }
        if own_of[i].as_ref().is_some_and(|o| matches!(o.kind, MatchKind::Url)) { stats.url_evidence += 1; }
        let verdict = verdict_of.get(sk).and_then(|v| v.as_ref());
        match (&own_of[i], verdict) {
            (Some(o), Some((c, _))) if o.channel_id == *c => {
                stats.own += 1;
                item.channel_id = Some(o.channel_id.clone());
                item.channel_number = Some(o.number.clone());
                item.evidence = Some(evidence_label(o.kind));
                item.score = evidence_score(o.kind);
            }
            (None, Some((c, true))) => {
                // unanimous stream: an entry that did not match on its own may take the channel,
                // but only when (P1, 2026-12-16)
                // - the channel is of the entry's own media type,
                // - the entry's own group-title does not name another province (`新昌生活` filed under 浙江
                //   must not inherit 延边卫视).
                //
                // A first version also required a strong vote (tvg-id / exact name / alias) on the stream.
                // An independent read of the 71 entries that rule unmapped split 35 right / 33 wrong, and
                // the wrong half were weak-vote cases whose province agreed (`镇江二套社会民生` →
                // `镇江教育·民生`), so that condition was dropped.
                let same_media = anchor.by_id(c).is_some_and(|ch| ch.media_type == item.media);
                let group_ok = anchor.by_id(c).map(|ch| !group_contradicts(&provinces, e.group.as_deref(), ch)).unwrap_or(false);
                if same_media && group_ok {
                    stats.inherited += 1;
                    item.channel_id = Some(c.clone());
                    item.channel_number = anchor.by_id(c).map(|ch| ch.number.clone());
                    item.evidence = Some("stream-inherit");
                    item.score = 0.8;
                }
            }
            (Some(_), Some(_)) => stats.stream_conflict_entries += 1,
            (Some(_), None) => {
                if unresolved.insert(sk.to_string()) { stats.unresolved_streams += 1; }
            }
            (None, _) => {}
        }
        out.push(item);
    }
    Ok(Resolved { entries: out, streams, stats })
}

/// What one resolve pass produced: the per-entry results, one mapping row per touched stream that
/// resolved, and the counters.
#[derive(Debug, Clone, Default)]
pub struct Resolved {
    pub entries: Vec<EntryMatch>,
    pub streams: Vec<MappingRow>,
    pub stats: ResolveStats,
}

/// Map one run's entries to anchor channels (docs/mapping.md §4 plus the 2026-12-16 gates).
///
/// Every entry goes through `resolve_run`; what is left unmapped is aggregated into `UnmatchedRow`
/// for manual review — a wrong mapping is worse than none. The mapping rows are per stream, so the
/// caller must replace (not merge) the rows of the streams this run touches.
pub fn map_run(conn: &rusqlite::Connection, anchor: &AnchorIndex, run_id: &str) -> Result<(Vec<MappingRow>, HashMap<(String, String), UnmatchedRow>, MapStats), String> {
    let resolved = resolve_run(conn, anchor, run_id)?;
    let rs = resolved.stats;
    let mut stats = MapStats {
        entries: rs.entries, noise: rs.noise, group_conflict: rs.group_conflict, tvg_bulk: rs.tvg_bulk,
        stream_conflict_entries: rs.stream_conflict_entries, unresolved_streams: rs.unresolved_streams,
        inherited: rs.inherited, url_evidence: rs.url_evidence, ..MapStats::default()
    };
    let mut unmatched: HashMap<(String, String), UnmatchedRow> = HashMap::new();
    for m in &resolved.entries {
        if m.skip.is_some() { continue; }
        if m.channel_id.is_none() { stats.unmatched_from(&mut unmatched, &m.source_id, &m.name, m.group.as_deref()); }
    }
    let mappings = resolved.streams;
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

    #[test]
    fn forwardable_ports_are_checked_against_the_url() {
        let ports = [80u16, 443, 8080];
        assert!(port_allowed("http://a.invalid/live.m3u8", &ports));
        assert!(port_allowed("https://a.invalid/live.m3u8", &ports));
        assert!(port_allowed("http://a.invalid:8080/live.m3u8", &ports));
        assert!(!port_allowed("http://a.invalid:6610/live.m3u8", &ports), "IPTV set-top port is not forwardable");
        assert!(!port_allowed("rtmp://a.invalid/live", &ports));
        assert!(!port_allowed("not a url", &ports));
    }

    #[test]
    fn noise_gate_drops_non_channels() {
        assert_eq!(noise_reason("2026-12-05 09:52:59", Some("🕘️更新时间"), "http://a/b.m3u8"), Some("timestamp"));
        assert_eq!(noise_reason("4K60PSDR-H264-AAC测试", None, "http://a/b.m3u8"), Some("test"));
        assert_eq!(noise_reason("白鲨AyoM", Some("一起看"), "https://mursor.ottiptv.cc/douyu/12821"), Some("live-room-proxy"));
        // the same proxy host also carries 咪咕 streams: only the room paths are noise
        assert_eq!(noise_reason("江苏教育", Some("全国卫视"), "https://mursor.ottiptv.cc/migu/628008321.m3u8"), None);
        assert_eq!(noise_reason("某主播", None, "https://live.yang-1989.eu.org/douyin/123"), Some("live-room-proxy"));
        assert_eq!(noise_reason("Peppa Pig", None, "https://ytm2.yuanhsing.cf/PeppaPig.m3u8"), Some("youtube-proxy"));
        assert_eq!(noise_reason("某短视频", None, "https://vd2.bdstatic.com/mp4/x.mp4"), Some("mp4"));
        assert_eq!(noise_reason("CCTV-1 伴音", Some("电视伴音"), "http://a/cctv1_2.m3u8"), Some("tv-audio"));
        assert_eq!(noise_reason("CCTV-1", Some("央视"), "http://a/cctv1.m3u8"), None);
    }

    #[test]
    fn adjudication_needs_agreement_or_a_two_thirds_share() {
        let v = |c: &str, w: f64| (c.to_string(), w);
        assert_eq!(adjudicate(&[]), None);
        assert_eq!(adjudicate(&[v("a", 1.0), v("a", 2.0)]), Some(("a".into(), true)));
        // 3 vs 1 and 2 vs 1 reach two thirds: contested, so nothing may be inherited
        assert_eq!(adjudicate(&[v("a", 3.0), v("b", 1.0)]), Some(("a".into(), false)));
        assert_eq!(adjudicate(&[v("a", 2.0), v("b", 1.0)]), Some(("a".into(), false)));
        // 1 vs 1 and 3 vs 2 stay unmapped
        assert_eq!(adjudicate(&[v("a", 1.0), v("b", 1.0)]), None);
        assert_eq!(adjudicate(&[v("a", 3.0), v("b", 2.0)]), None);
    }

    #[test]
    fn group_province_must_agree_with_the_channel() {
        let provinces = vec!["浙江".to_string(), "福建".to_string(), "安徽".to_string()];
        let ch = crate::anchor::Channel {
            id: "fuzhou.cn".into(), number: "3501000001".into(), name: "福州新闻综合频道".into(), aliases: vec![],
            media_type: "tv".into(), level: "city".into(), region: crate::anchor::Region { province: "福建".into() }, frequencies: vec![],
        };
        assert!(group_conflicts(&provinces, Some("☘️浙江频道"), &ch, MatchKind::PlaceGenre));
        assert!(group_contradicts(&provinces, Some("☘️浙江频道"), &ch));
        assert!(!group_contradicts(&provinces, Some("福建"), &ch));
        assert!(!group_conflicts(&provinces, Some("☘️浙江频道"), &ch, MatchKind::Name), "an exact name outranks the group-title");
        assert!(!group_conflicts(&provinces, Some("福建"), &ch, MatchKind::PlaceGenre));
        assert!(!group_conflicts(&provinces, None, &ch, MatchKind::PlaceGenre));
        let hk = crate::anchor::Channel { id: "jade.cn".into(), number: "8100000001".into(), name: "翡翠台".into(), aliases: vec![], media_type: "tv".into(), level: "province".into(), region: crate::anchor::Region { province: "香港".into() }, frequencies: vec![] };
        let hk_provinces = vec!["香港".to_string(), "澳门".to_string(), "台湾".to_string()];
        assert!(!group_conflicts(&hk_provinces, Some("香港澳门"), &hk, MatchKind::PlaceGenre), "a multi-province group is a category");
        assert!(!group_contradicts(&hk_provinces, Some("香港澳门"), &hk));
        let central = crate::anchor::Channel { level: "central".into(), region: crate::anchor::Region { province: "北京".into() }, ..ch.clone() };
        assert!(!group_conflicts(&provinces, Some("浙江"), &central, MatchKind::PlaceGenre));
    }
}
