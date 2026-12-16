//! GET /api/v1/playlist/{tv|radio}.{m3u|txt}: one entry per anchor channel, ordered by channel number, pointing at /api/v1/play/{id}.
//! The server picks the source per request (best quality first, failing over in order), so playlists never depend on one source.
//!
//! The candidate query itself lives in cnstream-core (`cnstream_core::candidates`) so an embedder can reuse it
//! without this crate (fixlist §S-15); the helpers below are thin wrappers over the live AppState.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use cnstream_core::candidates::{self, Item};

use crate::forward::public_base;
use crate::http::Problem;
use crate::AppState;

/// One collected source of a channel (re-exported for play/probe).
pub use cnstream_core::candidates::Cand;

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
    /// `1` also lists radio entries that match no anchor channel (off by default: the playlist is an
    /// anchor-indexed list, and those entries are overseas / internet-only stations we do not carry).
    pub unmatched: Option<String>,
}

/// Read-only connection to the live database, or None when it does not exist yet.
fn db(state: &AppState) -> Option<rusqlite::Connection> {
    cnstream_core::store::open_read_only(&state.db_path).ok()
}

/// Sources of one channel, best first (see cnstream_core::candidates::rank).
pub fn channel_candidates(state: &AppState, media: &str, number: &str) -> Vec<Cand> {
    let Some(conn) = db(state) else { return Vec::new() };
    let anchor = state.anchor.load_full();
    let ports = state.config.get().rules.forward.ports.clone();
    candidates::channel_candidates_with(&conn, &anchor, media, number, Some(&ports))
}

/// Channel numbers (anchor) that have at least one probed-ok source.
fn channels_with_ok(state: &AppState, media: &str) -> (std::collections::HashSet<String>, usize) {
    let mut with_ok = std::collections::HashSet::new();
    let mut probed_total = 0usize;
    let Some(conn) = db(state) else { return (with_ok, probed_total) };
    let anchor = state.anchor.load_full();
    let ports = state.config.get().rules.forward.ports.clone();
    let groups = candidates::grouped_candidates_with(&conn, &anchor, media, Some(&ports));
    for (g, items) in groups {
        if items.iter().any(|c| c.probe_ok.is_some()) { probed_total += 1; }
        if items.iter().any(|c| c.probe_ok == Some(true)) { with_ok.insert(g); }
    }
    (with_ok, probed_total)
}

/// GET /api/v1/playlist/{kind}.{ext}
#[utoipa::path(get, path = "/api/v1/playlist/{kind}", responses((status = 200, description = "ok")))]
pub async fn handle(State(state): State<Arc<AppState>>, Path(kind_ext): Path<String>, Query(q): Query<PlaylistQuery>, headers: axum::http::HeaderMap) -> Response {
    let (kind, ext) = match kind_ext.rsplit_once('.') { Some((k, e)) => (k.to_string(), e.to_string()), None => (kind_ext.clone(), String::new()) };
    let (source_type, media) = match kind.as_str() { "tv" | "iptv" => ("iptv", "tv"), "radio" => ("radio", "radio"), other => return Problem::new(StatusCode::NOT_FOUND, "playlist_unknown_kind", format!("unknown playlist kind {other}")).into_response() };
    let format = if ext.is_empty() { q.format.clone().unwrap_or_else(|| "m3u".into()) } else { ext.trim_start_matches('.').to_ascii_lowercase() };
    let Some(conn) = db(&state) else {
        return Problem::new(StatusCode::SERVICE_UNAVAILABLE, "playlist_db_unavailable", "state.db is not readable").into_response();
    };
    let items = match candidates::load_items(&conn, source_type) { Ok(v) => v, Err(e) => return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "playlist_query_failed", e).into_response() };
    let group_filter = q.group.as_deref().map(|g| g.to_lowercase());
    let base = public_base(&headers);
    let anchor = state.anchor.load_full();
    let (with_ok, probed) = channels_with_ok(&state, media);
    // Default: every channel with a collected source; ok=1 restricts to channels with a probed-working source.
    let _ = probed;
    let ok_only = q.ok.as_deref().is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let secret = state.secret.clone();
    let logo_rule = state.config.get().rules.playlist.clone();
    let with_logo = state.logos.load_full();
    let exp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) + state.config.get().rules.forward.signature_ttl_secs;
    // The set of channels that actually have a playable candidate. `/api/v1/play/{id}` answers from
    // exactly this grouping, so a channel absent here would be listed and then 404 — the playlist and
    // the player must not use different matchers.
    let fetchable: std::collections::HashSet<String> = match db(&state) {
        Some(conn) => { let ports = state.config.get().rules.forward.ports.clone(); candidates::grouped_candidates_with(&conn, &anchor, media, Some(&ports)).keys().cloned().collect() },
        None => Default::default(),
    };
    // The playlist is anchor-indexed: its job is the cnrtinfos channel list, not a dump of every
    // URL we collected. Entries that match no anchor channel are overseas or internet-only stations,
    // which this project does not carry; `?unmatched=1` brings them back for debugging.
    let include_unmatched = q.unmatched.as_deref().is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let mut unmatched: std::collections::BTreeMap<String, Vec<Item>> = std::collections::BTreeMap::new();
    let mut listed_channels: std::collections::HashSet<String> = std::collections::HashSet::new();
    for it in items {
        if let Some(g) = &group_filter { let hay = format!("{} {}", it.name, it.group.clone().unwrap_or_default()).to_lowercase(); if !hay.contains(g) { continue; } }
        match anchor.match_entry(it.tvg_id.as_deref(), it.tvg_name.as_deref(), &it.name, media) {
            Some((ch, _)) => { if fetchable.contains(&ch.number) { listed_channels.insert(ch.number.clone()); } }
            None => { if media == "radio" && include_unmatched { unmatched.entry(name_key(&it.name)).or_default().push(it); } }
        }
    }
    // name / group / anchor id / url / channel number (None for anchor-less radio entries)
    let mut rows: Vec<(String, String, Option<String>, String, Option<String>)> = Vec::new();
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
        rows.push((name, group, Some(ch.id.clone()), format!("{base}/api/v1/play/{}", ch.id), Some(ch.number.clone())));
    }
    // Radio entries that match no anchor channel: one entry per name, best source directly.
    for items in unmatched.values_mut() {
        let group = items.first().and_then(|i| i.group.clone()).unwrap_or_else(|| "其他".into());
        let name = items.first().map(|i| i.name.clone()).unwrap_or_default();
        if let Some(best) = items.iter().max_by(|a, b| probe_rank(a.probe_ok).cmp(&probe_rank(b.probe_ok)).then(a.ip_host.cmp(&b.ip_host)).then(a.priority.cmp(&b.priority))) {
            rows.push((name, group, None, format!("{base}/p/{}", cnstream_core::forward::proxy_path(&secret, exp, &best.url).trim_start_matches("/p/")), None));
        }
    }
    let mut body = String::new();
    if format == "txt" {
        let mut last_group = String::new();
        for (name, group, _, url, _) in &rows { if *group != last_group { body.push_str(&format!("{},#genre#\n", clean(group))); last_group = group.clone(); } body.push_str(&format!("{},{url}\n", clean(name))); }
    } else {
        body.push_str("#EXTM3U\n");
        for (name, group, tvg, url, number) in &rows {
            let mut tvg_attr = match tvg { Some(id) => format!(" tvg-id=\"{}\" tvg-name=\"{}\"", clean(id), clean(name.split(" · ").next().unwrap_or(name))), None => String::new() };
            if let Some(logo) = logo_attr(number.as_deref(), &base, &logo_rule, &with_logo) { tvg_attr.push_str(&logo); }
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
    let Some(conn) = db(state) else { return Err("state.db is not readable".into()) };
    let anchor = state.anchor.load_full();
    Ok(candidates::probe_candidates_for(&conn, &anchor, media, per_channel, only))
}

/// Channel groups whose first 12 candidates (by priority) contain no probed-ok stream.
pub fn groups_without_ok(state: &AppState, media: &str) -> std::collections::HashSet<String> {
    let Some(conn) = db(state) else { return Default::default() };
    let anchor = state.anchor.load_full();
    candidates::groups_without_ok(&conn, &anchor, media)
}

/// Replace quotes and control characters that would break M3U parsers.
/// ` tvg-logo="..."` for a channel number that has a logo on disk; empty otherwise.
///
/// A missing file would leave the player with a broken image, so the attribute is only written
/// when the logo actually exists under `<data>/logos`.
fn logo_attr(number: Option<&str>, base: &str, rule: &cnstream_core::config::rules::PlaylistRule, with_logo: &std::collections::HashSet<String>) -> Option<String> {
    if !rule.tvg_logo || rule.logo_path.is_empty() { return None; }
    let number = number?;
    if !with_logo.contains(number) { return None; }
    Some(format!(" tvg-logo=\"{}{}\"", base, rule.logo_path.replace("{number}", number)))
}

fn clean(s: &str) -> String { s.chars().filter(|c| !c.is_control()).map(|c| if c == '"' { '\'' } else { c }).collect() }

fn probe_rank(ok: Option<bool>) -> u8 { match ok { Some(true) => 2, None => 1, Some(false) => 0 } }

fn name_key(name: &str) -> String { candidates::name_key(name) }
