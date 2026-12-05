//! GET /api/v1/playlist/{tv|radio}.{m3u|txt}: one entry per anchor channel, ordered by channel number, pointing at /api/v1/play/{id}.
//! The server picks the source per request (best quality first, failing over in order), so playlists never depend on one source.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use rusqlite::params;
use serde::Deserialize;

use crate::forward::public_base;
use crate::http::Problem;
use crate::AppState;

#[derive(Deserialize, Debug, Default)]
pub struct PlaylistQuery {
    /// Keep only groups or names containing this text.
    pub group: Option<String>,
    /// m3u (default) or txt.
    pub format: Option<String>,
    /// List every channel that has a collected source (default).
    pub all: Option<String>,
    /// Only channels with at least one source known to work.
    pub ok: Option<String>,
}

/// group -> candidates of one channel.
type CandidateMap = std::collections::BTreeMap<String, Vec<Cand>>;

/// One source of a channel.
#[derive(Clone)]
pub struct Cand { pub key: String, pub url_norm: String, pub priority: String, pub official: bool, pub ip_host: bool, pub probe_ok: Option<bool>, pub quality: u32, pub name: String, pub tvg_match: bool, pub sources: usize }

/// Sources of one channel, best first: resolution, then probe result, then priority; raw IPs last within the same tier.
pub fn channel_candidates(state: &AppState, media: &str, number: &str) -> Vec<Cand> {
    let mut items: Vec<Cand> = grouped_candidates(state, media).into_iter().find(|(g, _)| g == number).map(|(_, v)| v).unwrap_or_default();
    items.sort_by(|a, b| {
        let tier = |ok: Option<bool>| match ok { Some(true) => 2, None => 1, Some(false) => 0 };
        // Trust first: an entry whose tvg-id names this channel, then the same URL seen in two or more independent lists; then probe result and resolution.
        b.tvg_match.cmp(&a.tvg_match).then(b.sources.cmp(&a.sources)).then(tier(b.probe_ok).cmp(&tier(a.probe_ok))).then(b.quality.cmp(&a.quality)).then(b.official.cmp(&a.official)).then(a.ip_host.cmp(&b.ip_host)).then(a.priority.cmp(&b.priority))
    });
    items
}

/// Channel numbers (anchor) that have at least one probed-ok source.
fn channels_with_ok(state: &AppState, media: &str) -> (std::collections::HashSet<String>, usize) {
    let mut with_ok = std::collections::HashSet::new();
    let mut probed_total = 0usize;
    let groups = grouped_candidates(state, media);
    {
        for (g, items) in groups {
            if items.iter().any(|c| c.probe_ok.is_some()) { probed_total += 1; }
            if items.iter().any(|c| c.probe_ok == Some(true)) { with_ok.insert(g); }
        }
    }
    (with_ok, probed_total)
}

/// GET /api/v1/playlist/{kind}.{ext}
pub async fn handle(State(state): State<Arc<AppState>>, Path(kind_ext): Path<String>, Query(q): Query<PlaylistQuery>, headers: axum::http::HeaderMap) -> Response {
    let (kind, ext) = match kind_ext.rsplit_once('.') { Some((k, e)) => (k.to_string(), e.to_string()), None => (kind_ext.clone(), String::new()) };
    let (source_type, media) = match kind.as_str() { "tv" | "iptv" => ("iptv", "tv"), "radio" => ("radio", "radio"), other => return Problem::new(StatusCode::NOT_FOUND, "playlist_unknown_kind", format!("unknown playlist kind {other}")).into_response() };
    let format = if ext.is_empty() { q.format.clone().unwrap_or_else(|| "m3u".into()) } else { ext.trim_start_matches('.').to_ascii_lowercase() };
    let Ok(conn) = rusqlite::Connection::open_with_flags(state.db_path.clone(), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return Problem::new(StatusCode::SERVICE_UNAVAILABLE, "playlist_db_unavailable", "state.db is not readable").into_response();
    };
    let items = match load_items(&conn, source_type) { Ok(v) => v, Err(e) => return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "playlist_query_failed", e).into_response() };
    let group_filter = q.group.as_deref().map(|g| g.to_lowercase());
    let base = public_base(&headers);
    let anchor = state.anchor.load_full();
    let (with_ok, probed) = channels_with_ok(&state, media);
    // Default: every channel with a collected source; ok=1 restricts to channels with a probed-working source.
    let _ = probed;
    let ok_only = q.ok.as_deref().is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let secret = state.secret.clone();
    let exp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) + state.config.get().rules.forward.signature_ttl_secs;
    let mut unmatched: std::collections::BTreeMap<String, Vec<Item>> = std::collections::BTreeMap::new();
    let mut listed_channels: std::collections::HashSet<String> = std::collections::HashSet::new();
    for it in items {
        if let Some(g) = &group_filter { let hay = format!("{} {}", it.name, it.group.clone().unwrap_or_default()).to_lowercase(); if !hay.contains(g) { continue; } }
        match anchor.find(it.tvg_id.as_deref(), &it.name, media) {
            Some(ch) => { listed_channels.insert(ch.number.clone()); }
            None => { if media == "radio" { unmatched.entry(name_key(&it.name)).or_default().push(it); } }
        }
    }
    let mut rows: Vec<(String, String, Option<String>, String)> = Vec::new();
    for (number, ch) in anchor.channels_of(media) {
        if !listed_channels.contains(number) || (ok_only && !with_ok.contains(number)) { continue; }
        let mut name = ch.name.clone();
        if media == "radio" && !ch.frequencies.is_empty() {
            let mut labels: Vec<String> = Vec::new();
            let ordered: Vec<&cnstream_core::anchor::Frequency> = ch.frequencies.iter().filter(|f| f.band.eq_ignore_ascii_case("FM")).chain(ch.frequencies.iter().filter(|f| !f.band.eq_ignore_ascii_case("FM"))).collect();
            for f in ordered {
                let l = f.label();
                if !labels.contains(&l) { labels.push(l); }
                if labels.len() >= 3 { break; }
            }
            let more = ch.frequencies.len() > labels.len();
            name.push_str(&format!(" · {}{}", labels.join(" / "), if more { " …" } else { "" }));
        }
        let group = if ch.level == "central" { "中央".to_string() } else if ch.region.province.is_empty() { "其他".to_string() } else { ch.region.province.clone() };
        rows.push((name, group, Some(ch.id.clone()), format!("{base}/api/v1/play/{}", ch.id)));
    }
    // Radio entries that match no anchor channel: one entry per name, best source directly.
    for items in unmatched.values_mut() {
        let group = items.first().and_then(|i| i.group.clone()).unwrap_or_else(|| "其他".into());
        let name = items.first().map(|i| i.name.clone()).unwrap_or_default();
        if let Some(best) = items.iter().max_by(|a, b| probe_rank(a.probe_ok).cmp(&probe_rank(b.probe_ok)).then(a.ip_host.cmp(&b.ip_host)).then(a.priority.cmp(&b.priority))) {
            rows.push((name, group, None, format!("{base}/p/{}", cnstream_core::forward::proxy_path(&secret, exp, &best.url).trim_start_matches("/p/"))));
        }
    }
    let mut body = String::new();
    if format == "txt" {
        let mut last_group = String::new();
        for (name, group, _, url) in &rows { if *group != last_group { body.push_str(&format!("{},#genre#\n", clean(group))); last_group = group.clone(); } body.push_str(&format!("{},{url}\n", clean(name))); }
    } else {
        body.push_str("#EXTM3U\n");
        for (name, group, tvg, url) in &rows {
            let tvg_attr = match tvg { Some(id) => format!(" tvg-id=\"{}\" tvg-name=\"{}\"", clean(id), clean(name.split(" · ").next().unwrap_or(name))), None => String::new() };
            body.push_str(&format!("#EXTINF:-1{tvg_attr} group-title=\"{}\",{}\n{url}\n", clean(group), clean(name)));
        }
    }
    let content_type = if format == "txt" { "text/plain; charset=utf-8" } else { "application/vnd.apple.mpegurl; charset=utf-8" };
    ([(header::CONTENT_TYPE, content_type), (header::CACHE_CONTROL, "no-store")], body).into_response()
}

/// Distinct (stream_key, url_norm) candidates per channel for probing.
pub fn probe_candidates(state: &AppState, media: &str, per_channel: usize) -> Result<Vec<(String, String)>, String> { probe_candidates_for(state, media, per_channel, None) }

/// Like probe_candidates, optionally restricted to the given channel groups.
pub fn probe_candidates_for(state: &AppState, media: &str, per_channel: usize, only: Option<&std::collections::HashSet<String>>) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for (group, items) in grouped_candidates(state, media) {
        if let Some(set) = only { if !set.contains(&group) { continue; } }
        let mut items = items;
        items.sort_by(|a, b| b.tvg_match.cmp(&a.tvg_match).then(b.sources.cmp(&a.sources)).then(a.priority.cmp(&b.priority)).then(b.official.cmp(&a.official)));
        out.extend(items.into_iter().take(per_channel).map(|c| (c.key, c.url_norm)));
    }
    Ok(out)
}

/// Channel groups whose first 12 candidates (by priority) contain no probed-ok stream.
pub fn groups_without_ok(state: &AppState, media: &str) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    let groups = grouped_candidates(state, media);
    {
        for (group, mut items) in groups {
        items.sort_by(|a, b| b.tvg_match.cmp(&a.tvg_match).then(b.sources.cmp(&a.sources)).then(a.priority.cmp(&b.priority)).then(b.official.cmp(&a.official)));
            if !items.iter().take(12).any(|c| c.probe_ok == Some(true)) { out.insert(group); }
        }
    }
    out
}

/// group -> candidates (with probe status) for every distinct stream in the latest run.
fn grouped_candidates(state: &AppState, media: &str) -> CandidateMap {
    let source_type = if media == "tv" { "iptv" } else { "radio" };
    let Ok(conn) = rusqlite::Connection::open_with_flags(state.db_path.clone(), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY) else { return Default::default(); };
    let sql = "SELECT e.name, e.tvg_id, st.stream_key, st.url_norm, COALESCE(s.priority,'p4'), COALESCE(d.official,0), p.ok, COALESCE(p.quality,0), e.source_id FROM entry e JOIN source s ON s.source_id=e.source_id JOIN stream st ON st.url_example=e.url_raw LEFT JOIN domain d ON d.domain=st.domain LEFT JOIN probe p ON p.stream_key=st.stream_key WHERE e.run_id=(SELECT run_id FROM entry WHERE source_id IN (SELECT source_id FROM source WHERE type=?) ORDER BY rowid DESC LIMIT 1) AND s.type=?";
    let without_probe = sql.replace(", p.ok, COALESCE(p.quality,0),", ", NULL, 0,").replace(" LEFT JOIN probe p ON p.stream_key=st.stream_key WHERE", " WHERE");
    let mut stmt = match conn.prepare(sql) { Ok(s) => s, Err(_) => match conn.prepare(&without_probe) { Ok(s) => s, Err(_) => return Default::default() } };
    let rows = match stmt.query_map(params![source_type, source_type], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, i64>(5)?, r.get::<_, Option<i64>>(6)?, r.get::<_, i64>(7)?, r.get::<_, String>(8)?))) { Ok(r) => r, Err(_) => return Default::default() };
    let anchor = state.anchor.load_full();
    let mut groups: CandidateMap = Default::default();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut sources_of: std::collections::HashMap<String, std::collections::HashSet<String>> = std::collections::HashMap::new();
    let mut tvg_match_of: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut first_group: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut meta: std::collections::HashMap<String, Cand> = std::collections::HashMap::new();
    for r in rows.flatten() {
        let (name, tvg_id, key, url_norm, priority, official, ok, quality, source_id) = r;
        let channel = anchor.find(tvg_id.as_deref(), &name, media);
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

/// Replace quotes and control characters that would break M3U parsers.
fn clean(s: &str) -> String { s.chars().filter(|c| !c.is_control()).map(|c| if c == '\"' { '\'' } else { c }).collect() }

fn probe_rank(ok: Option<bool>) -> u8 { match ok { Some(true) => 2, None => 1, Some(false) => 0 } }

fn name_key(name: &str) -> String {
    let mut n = name.trim().to_lowercase();
    for noise in ["高清", "超清", "蓝光", "标清", "纯净", "hd", "fhd", "4k", "8k", "直播", "频道"] { n = n.replace(noise, ""); }
    n.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Entries of the latest run for one source type (name, url, group, tvg-id, priority, official, probe ok).
#[derive(Clone)]
struct Item { probe_ok: Option<bool>, ip_host: bool, name: String, group: Option<String>, tvg_id: Option<String>, priority: String, url: String }

fn load_items(conn: &rusqlite::Connection, source_type: &str) -> Result<Vec<Item>, String> {
    let run_id: String = conn.query_row("SELECT run_id FROM entry WHERE source_id IN (SELECT source_id FROM source WHERE type=?) ORDER BY rowid DESC LIMIT 1", [source_type], |r| r.get(0)).map_err(|e| e.to_string())?;
    let with_probe = "SELECT e.name, e.url_raw, e.group_declared, e.tvg_id, COALESCE(s.priority,'p4'), COALESCE(d.official,0), p.ok FROM entry e JOIN source s ON s.source_id=e.source_id LEFT JOIN stream st ON st.url_example=e.url_raw LEFT JOIN domain d ON d.domain=st.domain LEFT JOIN probe p ON p.stream_key=st.stream_key WHERE e.run_id=? AND s.type=?";
    let without_probe = with_probe.replace(", p.ok FROM", ", NULL FROM").replace(" LEFT JOIN probe p ON p.stream_key=st.stream_key WHERE", " WHERE");
    let mut stmt = match conn.prepare(with_probe) { Ok(s) => s, Err(_) => conn.prepare(&without_probe).map_err(|e| e.to_string())? };
    let rows = stmt.query_map(params![run_id, source_type], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, String>(4)?, r.get::<_, i64>(5)?, r.get::<_, Option<i64>>(6)?))).map_err(|e| e.to_string())?;
    let mut items = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for r in rows {
        let (name, url_raw, group, tvg_id, priority, _official, probe_ok) = r.map_err(|e| e.to_string())?;
        let Ok(n) = cnstream_core::urlnorm::norm_url(&url_raw) else { continue };
        if !seen.insert(n.key.clone()) { continue; }
        items.push(Item { probe_ok: probe_ok.map(|v| v == 1), ip_host: n.domain.parse::<std::net::IpAddr>().is_ok(), name: name.trim().to_string(), group, tvg_id, priority, url: n.url_raw.clone() });
    }
    Ok(items)
}
