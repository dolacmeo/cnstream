//! REST handlers for network live rooms, VOD sites and music.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

use cnstream_core::resolve::live::{ListOptions, Platform};

use crate::forward::public_base;
use crate::http::Problem;
use crate::AppState;

fn ctx(state: &AppState, headers: &axum::http::HeaderMap) -> (String, Vec<u8>, u64) {
    let cfg = state.config.get();
    (public_base(headers), state.secret.clone(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) + cfg.rules.forward.signature_ttl_secs)
}

fn proxy_url(base: &str, secret: &[u8], exp: u64, target: &str, extra_query: &str) -> String {
    let path = cnstream_core::forward::proxy_path(secret, exp, target);
    format!("{base}{path}{extra_query}")
}

async fn resolver() -> Result<reqwest::Client, Response> { cnstream_core::resolve::shared::client().map_err(|e| Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", e).into_response()) }

/// Registry row of one source, as far as the REST layer needs it (fixlist §S-1).
#[derive(Debug, Clone)]
struct SourceMeta { enabled: bool, tier: String, license: String, last_ok_at: Option<String>, last_status: Option<String> }

impl SourceMeta {
    /// True when the source is enabled. Tier/licence are reported next to it so callers can apply their own policy.
    fn compliant(&self) -> bool { self.enabled }
}

/// Read registry rows for a set of source ids. Missing ids map to `None` (the source is not registered).
fn source_meta(state: &AppState, ids: &[String]) -> HashMap<String, SourceMeta> {
    let mut out = HashMap::new();
    if ids.is_empty() { return out; }
    let Ok(conn) = cnstream_core::store::open_read_only(&state.db_path) else { return out };
    let placeholders = std::iter::repeat("?").take(ids.len()).collect::<Vec<_>>().join(",");
    let sql = format!("SELECT source_id, enabled, COALESCE(tier,''), license, last_ok_at, last_status FROM source WHERE source_id IN ({placeholders})");
    let Ok(mut stmt) = conn.prepare(&sql) else { return out };
    let params: Vec<&dyn rusqlite::ToSql> = ids.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
    if let Ok(rows) = stmt.query_map(params.as_slice(), |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? == 1, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, Option<String>>(4)?, r.get::<_, Option<String>>(5)?))) {
        for row in rows.flatten() {
            let (id, enabled, tier, license, last_ok_at, last_status) = row;
            out.insert(id, SourceMeta { enabled, tier, license, last_ok_at, last_status });
        }
    }
    out
}

fn enabled_only(q: &HashMap<String, String>) -> bool {
    q.get("enabled_only").is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

/// VOD category filter from config/settings.yaml (`vod.exclude_categories`); `include_adult=1` bypasses it.
fn vod_filter(state: &AppState, q: &HashMap<String, String>) -> cnstream_core::settings::VodSettings {
    if q.get("include_adult").is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true")) {
        return cnstream_core::settings::VodSettings { exclude_categories: Vec::new() };
    }
    cnstream_core::settings::Settings::load(&state.config_dir.join("settings.yaml")).map(|s| s.vod).unwrap_or_default()
}

/// Live room JSON (shared by the list, featured and resolve handlers).
fn room_json(r: &cnstream_core::resolve::live::Room, platform: Option<&str>) -> serde_json::Value {
    let mut v = serde_json::json!({
        "id": r.id, "title": r.title, "anchor": r.anchor, "cover": r.cover,
        "viewers": r.viewers, "category_id": r.category_id, "category_name": r.category_name,
        "is_live": r.is_live,
    });
    if let Some(p) = platform { v["platform"] = serde_json::json!(p); }
    v
}

/// Capabilities shared by the platform payload.
fn platform_json(p: &Platform) -> serde_json::Value {
    serde_json::json!({
        "id": p.id, "name": p.name, "note": p.note,
        "supported": p.supported,
        "paginatable": p.paginatable,
        "has_categories": p.has_categories,
        "has_cover": p.has_cover,
        "verify_method": p.verify_method,
        "auth_required": p.auth_required,
    })
}

/// GET /api/v1/live/platforms[?enabled_only=1]
#[utoipa::path(get, path = "/api/v1/live/platforms", responses((status = 200, description = "ok")))]
pub async fn live_platforms(State(state): State<Arc<AppState>>, Query(q): Query<HashMap<String, String>>) -> Response {
    let show_enabled = enabled_only(&q);
    let ids: Vec<String> = cnstream_core::resolve::live::PLATFORMS.iter().map(|p| format!("live-{}", p.id)).collect();
    let meta = source_meta(&state, &ids);
    let mut out = Vec::new();
    for p in cnstream_core::resolve::live::PLATFORMS {
        let m = meta.get(&format!("live-{}", p.id));
        if show_enabled && !m.is_some_and(SourceMeta::compliant) { continue; }
        let mut item = platform_json(p);
        if let Some(obj) = item.as_object_mut() {
            // Registry fields are always present; an unregistered or missing database means "disabled / unclassified".
            obj.insert("enabled".into(), serde_json::json!(m.is_some_and(|x| x.enabled)));
            obj.insert("tier".into(), serde_json::json!(m.map(|x| x.tier.clone()).unwrap_or_default()));
            obj.insert("license".into(), serde_json::json!(m.map(|x| x.license.clone()).unwrap_or_default()));
            obj.insert("last_ok_at".into(), serde_json::json!(m.and_then(|x| x.last_ok_at.clone())));
            obj.insert("last_status".into(), serde_json::json!(m.and_then(|x| x.last_status.clone())));
        }
        out.push(item);
    }
    Json(serde_json::json!({ "platforms": out })).into_response()
}

fn list_options(q: &HashMap<String, String>) -> ListOptions {
    ListOptions {
        category: q.get("category").cloned(),
        page: q.get("page").and_then(|v| v.parse().ok()).unwrap_or(1),
        page_size: q.get("pageSize").or_else(|| q.get("page_size")).and_then(|v| v.parse().ok()).unwrap_or(30),
        sort: q.get("sort").cloned(),
    }
}

/// GET /api/v1/live/rooms?platform=&category=&page=&pageSize=&sort=&enabled_only=1
#[utoipa::path(get, path = "/api/v1/live/rooms", responses((status = 200, description = "ok")))]
pub async fn live_rooms(State(state): State<Arc<AppState>>, Query(q): Query<HashMap<String, String>>) -> Response {
    let Some(platform) = q.get("platform") else { return Problem::new(StatusCode::BAD_REQUEST, "missing_platform", "query parameter platform is required").into_response() };
    match cnstream_core::resolve::live::platform(platform) {
        Some(p) if p.supported => {}
        Some(_) => return Problem::new(StatusCode::NOT_IMPLEMENTED, "live_platform_not_implemented", format!("{platform} is registered but not implemented")).into_response(),
        None => return Problem::new(StatusCode::NOT_FOUND, "live_unknown_platform", format!("unknown platform {platform}")).into_response(),
    }
    if enabled_only(&q) {
        let meta = source_meta(&state, &[format!("live-{platform}")]);
        if !meta.get(&format!("live-{platform}")).is_some_and(SourceMeta::compliant) {
            return Problem::new(StatusCode::FORBIDDEN, "source_not_enabled", format!("source live-{platform} is disabled")).into_response();
        }
    }
    let Some(c) = resolver().await.ok() else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    let options = list_options(&q);
    match cnstream_core::resolve::live::list_page(&c, platform, &options).await {
        Ok(rooms) => Json(serde_json::json!({
            "platform": platform,
            "page": options.page.max(1),
            "page_size": if options.page_size == 0 { 30 } else { options.page_size },
            "rooms": rooms.iter().map(|r| room_json(r, None)).collect::<Vec<_>>(),
        })).into_response(),
        Err(e) => Problem::new(StatusCode::BAD_GATEWAY, "live_list_failed", e).into_response(),
    }
}

/// GET /api/v1/live/categories?platform=
#[utoipa::path(get, path = "/api/v1/live/categories", responses((status = 200, description = "ok")))]
pub async fn live_categories(Query(q): Query<HashMap<String, String>>) -> Response {
    let Some(platform) = q.get("platform") else { return Problem::new(StatusCode::BAD_REQUEST, "missing_platform", "query parameter platform is required").into_response() };
    let Some(p) = cnstream_core::resolve::live::platform(platform) else { return Problem::new(StatusCode::NOT_FOUND, "live_unknown_platform", format!("unknown platform {platform}")).into_response() };
    if !p.has_categories { return Problem::new(StatusCode::NOT_IMPLEMENTED, "live_categories_unsupported", format!("{platform} does not expose a category list")).into_response(); }
    let Some(c) = resolver().await.ok() else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    match cnstream_core::resolve::live::categories(&c, platform).await {
        Ok(list) => Json(serde_json::json!({ "platform": platform, "categories": list })).into_response(),
        Err(e) => Problem::new(StatusCode::BAD_GATEWAY, "live_categories_failed", e).into_response(),
    }
}

/// GET /api/v1/live/featured?limit=&enabled_only=1 : cross-platform hot rooms, best first.
#[utoipa::path(get, path = "/api/v1/live/featured", responses((status = 200, description = "ok")))]
pub async fn live_featured(State(state): State<Arc<AppState>>, Query(q): Query<HashMap<String, String>>) -> Response {
    let limit: usize = q.get("limit").and_then(|v| v.parse().ok()).unwrap_or(12).clamp(1, 50);
    let Some(c) = resolver().await.ok() else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    let ids: Vec<String> = cnstream_core::resolve::live::PLATFORMS.iter().filter(|p| p.supported).map(|p| format!("live-{}", p.id)).collect();
    let meta = source_meta(&state, &ids);
    let gate = enabled_only(&q);
    let mut rooms: Vec<serde_json::Value> = Vec::new();
    for p in cnstream_core::resolve::live::PLATFORMS.iter().filter(|p| p.supported) {
        if gate && !meta.get(&format!("live-{}", p.id)).is_some_and(SourceMeta::compliant) { continue; }
        if p.id == "douyin" { continue; } // HTML page only; no reliable viewers/metadata
        let Ok(list) = cnstream_core::resolve::live::list_page(&c, p.id, &ListOptions { page: 1, page_size: 12, ..Default::default() }).await else { continue };
        rooms.extend(list.iter().map(|r| room_json(r, Some(p.id))));
    }
    rooms.sort_by(|a, b| b["viewers"].as_u64().unwrap_or(0).cmp(&a["viewers"].as_u64().unwrap_or(0)));
    rooms.truncate(limit);
    Json(serde_json::json!({ "rooms": rooms })).into_response()
}

/// Cached resolved stream (fixlist §S-10: resolve results are cached for at most 5 minutes).
#[derive(Clone)]
struct CachedStream { stream: cnstream_core::resolve::live::Stream, expires: Instant }

fn stream_cache() -> &'static Mutex<HashMap<(String, String), CachedStream>> {
    static CACHE: OnceLock<Mutex<HashMap<(String, String), CachedStream>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

const STREAM_TTL: Duration = Duration::from_secs(300);

/// GET /api/v1/live/rooms/{platform}/{room}[?enabled_only=1]
#[utoipa::path(get, path = "/api/v1/live/rooms/{platform}/{room}", responses((status = 200, description = "ok")))]
pub async fn live_resolve(State(state): State<Arc<AppState>>, Path((platform, room)): Path<(String, String)>, Query(q): Query<HashMap<String, String>>, headers: axum::http::HeaderMap) -> Response {
    if enabled_only(&q) {
        let meta = source_meta(&state, &[format!("live-{platform}")]);
        if !meta.get(&format!("live-{platform}")).is_some_and(SourceMeta::compliant) {
            return Problem::new(StatusCode::FORBIDDEN, "source_not_enabled", format!("source live-{platform} is disabled")).into_response();
        }
    }
    match cnstream_core::resolve::live::platform(&platform) {
        Some(p) if p.supported => {}
        Some(_) => return Problem::new(StatusCode::NOT_IMPLEMENTED, "live_platform_not_implemented", format!("{platform} is registered but not implemented")).into_response(),
        None => return Problem::new(StatusCode::NOT_FOUND, "live_unknown_platform", format!("unknown platform {platform}")).into_response(),
    }
    let key = (platform.clone(), room.clone());
    let cached = { stream_cache().lock().ok().and_then(|m| m.get(&key).cloned()) }.filter(|c| c.expires > Instant::now());
    let stream = match cached {
        Some(c) => c.stream,
        None => {
            let Some(c) = resolver().await.ok() else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
            match cnstream_core::resolve::live::resolve(&c, &platform, &room).await {
                Ok(s) => {
                    if let Ok(mut map) = stream_cache().lock() { map.insert(key, CachedStream { stream: s.clone(), expires: Instant::now() + STREAM_TTL }); }
                    s
                }
                Err(e) => return Problem::new(StatusCode::BAD_GATEWAY, "live_resolve_failed", e).into_response(),
            }
        }
    };
    let (base, secret, exp) = ctx(&state, &headers);
    Json(serde_json::json!({ "platform": platform, "room": room, "title": stream.title, "anchor": stream.anchor, "protocol": stream.protocol, "url": stream.url, "cached": false, "proxy_url": proxy_url(&base, &secret, exp, &stream.url, "") })).into_response()
}

/// VOD sites come from the collected source table (type = vod, maccms API).
fn vod_sites(state: &AppState) -> Result<Vec<(String, String, String, bool, String, String, Option<String>, Option<String>, Option<i64>)>, String> {
    let conn = cnstream_core::store::open_read_only(&state.db_path).map_err(|e| e.to_string())?;
    let mut stmt = conn.prepare("SELECT s.source_id, s.name, s.url, s.enabled, COALESCE(s.tier,''), s.license, d.status, d.last_ok_at, d.total FROM source s LEFT JOIN vod_site d ON d.source_id=s.source_id WHERE s.type='vod' AND s.kind='maccms' ORDER BY s.source_id").map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)? == 1, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, Option<String>>(6)?, r.get::<_, Option<String>>(7)?, r.get::<_, Option<i64>>(8)?))).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

/// GET /api/v1/vod/sites[?enabled_only=1]
/// GET /api/v1/live/rooms/{platform}/{room}/info : metadata only (works when the stream cannot be resolved).
#[utoipa::path(get, path = "/api/v1/live/rooms/{platform}/{room}/info", responses((status = 200, description = "ok")))]
pub async fn live_room_info(Path((platform, room)): Path<(String, String)>) -> Response {
    match cnstream_core::resolve::live::platform(&platform) {
        Some(p) if p.supported => {}
        Some(_) => return Problem::new(StatusCode::NOT_IMPLEMENTED, "live_platform_not_implemented", format!("{platform} is registered but not implemented")).into_response(),
        None => return Problem::new(StatusCode::NOT_FOUND, "live_unknown_platform", format!("unknown platform {platform}")).into_response(),
    }
    let Some(c) = resolver().await.ok() else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    match cnstream_core::resolve::live::room_detail(&c, &platform, &room).await {
        Ok(detail) => Json(serde_json::json!({ "platform": platform, "room": room, "title": detail.title, "anchor": detail.anchor, "cover": detail.cover, "viewers": detail.viewers, "category_id": detail.category_id, "category_name": detail.category_name, "is_live": detail.is_live })).into_response(),
        Err(e) => Problem::new(StatusCode::NOT_FOUND, "live_room_metadata_unavailable", e).into_response(),
    }
}

#[utoipa::path(get, path = "/api/v1/vod/sites", responses((status = 200, description = "ok")))]
pub async fn vod_sites_h(State(state): State<Arc<AppState>>, Query(q): Query<HashMap<String, String>>) -> Response {
    let gate = enabled_only(&q);
    match vod_sites(&state) {
        Ok(s) => Json(serde_json::json!({ "sites": s.iter().filter(|(_, _, _, enabled, _, _, _, _, _)| !gate || *enabled).map(|(id, name, url, enabled, tier, license, health, last_ok_at, total)| serde_json::json!({
            "id": id, "name": name,
            "host": url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default(),
            "enabled": enabled, "tier": tier, "license": license, "health": health, "last_ok_at": last_ok_at, "total": total,
        })).collect::<Vec<_>>() })).into_response(),
        Err(e) => Problem::new(StatusCode::SERVICE_UNAVAILABLE, "playlist_db_unavailable", e).into_response(),
    }
}

fn vod_api(state: &AppState, site: &str) -> Result<String, Response> {
    vod_sites(state).map_err(|e| Problem::new(StatusCode::SERVICE_UNAVAILABLE, "playlist_db_unavailable", e).into_response())?.into_iter().find(|(id, _, _, _, _, _, _, _, _)| id == site).map(|(_, _, url, _, _, _, _, _, _)| url).ok_or_else(|| Problem::new(StatusCode::NOT_FOUND, "vod_unknown_site", format!("site {site} is not a collected maccms site")).into_response())
}

/// `enabled_only=1` gate for one site id; returns a 403 problem when the site is disabled.
fn require_enabled_site(state: &AppState, q: &HashMap<String, String>, site: &str) -> Option<Response> {
    if !enabled_only(q) { return None; }
    let ok = searchable_sites(state).map(|s| s.iter().any(|(id, _, _)| id == site)).unwrap_or(false);
    if ok { None } else { Some(Problem::new(StatusCode::FORBIDDEN, "source_not_enabled", format!("site {site} is disabled")).into_response()) }
}

/// `enabled_only=1` gate for one music provider (source id `music-<platform>`).
fn require_enabled_platform(state: &AppState, q: &HashMap<String, String>, platform: &str) -> Option<Response> {
    if !enabled_only(q) { return None; }
    let meta = source_meta(state, &[format!("music-{platform}")]);
    if meta.get(&format!("music-{platform}")).is_some_and(SourceMeta::compliant) { None } else { Some(Problem::new(StatusCode::FORBIDDEN, "source_not_enabled", format!("source music-{platform} is disabled")).into_response()) }
}

/// Sites that may take part in a search: enabled sources (the maintainer's explicit opt-in).
fn searchable_sites(state: &AppState) -> Result<Vec<(String, String, String)>, String> {
    Ok(vod_sites(state)?.into_iter().filter(|(_, _, _, enabled, _, _, _, _, _)| *enabled).map(|(id, name, url, _, _, _, _, _, _)| (id, name, url)).collect())
}

/// Normalised key used to merge the same title across sites (name + year, no persistence).
fn title_key(name: &str, year: &str) -> String {
    let n = cnstream_core::anchor::normalize_name(name);
    format!("{n}|{year}")
}

/// GET /api/v1/vod/search?site=&q=&page=  (single site)  or  ?q=&sites=all  (in-memory cross-site, docs/compliance.md §5)
#[utoipa::path(get, path = "/api/v1/vod/search", responses((status = 200, description = "ok")))]
pub async fn vod_search(State(state): State<Arc<AppState>>, Query(q): Query<HashMap<String, String>>) -> Response {
    let Some(kw) = q.get("q") else { return Problem::new(StatusCode::BAD_REQUEST, "missing_params", "q is required").into_response() };
    let cross = q.get("sites").is_some_and(|s| s == "all");
    let filter = vod_filter(&state, &q);
    let Some(c) = resolver().await.ok() else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    if cross {
        use futures::stream::StreamExt;
        let sites = match searchable_sites(&state) { Ok(s) => s, Err(e) => return Problem::new(StatusCode::SERVICE_UNAVAILABLE, "playlist_db_unavailable", e).into_response() };
        // Bounded fan-out: at most 12 in flight, 4 s per site, 10 s overall. Only metadata leaves the request.
        let deadline = Instant::now() + Duration::from_secs(10);
        let results: Vec<(String, String, Option<Vec<cnstream_core::resolve::vod::Item>>)> = futures::stream::iter(sites.into_iter().map(|(id, name, api)| {
            let c = c.clone();
            let kw = kw.to_string();
            async move {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() { return (id, name, None); }
                let budget = remaining.min(Duration::from_secs(4));
                match tokio::time::timeout(budget, cnstream_core::resolve::vod::search(&c, &api, &kw, 1)).await {
                    Ok(Ok((items, _, _))) => (id, name, Some(items)),
                    _ => (id, name, None),
                }
            }
        })).buffer_unordered(12).collect().await;
        let mut merged: BTreeMap<String, serde_json::Value> = BTreeMap::new();
        let mut queried = 0usize;
        let mut failed = 0usize;
        for (id, name, items) in results {
            match items {
                Some(items) => {
                    queried += 1;
                    for it in items {
                        if filter.is_excluded(&it.kind) { continue; }
                        let key = title_key(&it.name, &it.year);
                        let entry = merged.entry(key).or_insert_with(|| serde_json::json!({
                            "title": it.name, "year": it.year, "kind": it.kind, "poster": it.pic, "sites": [],
                        }));
                        if let Some(list) = entry["sites"].as_array_mut() {
                            list.push(serde_json::json!({ "site_id": id, "site_name": name, "id": it.id, "remark": it.remark }));
                        }
                    }
                }
                None => failed += 1,
            }
        }
        let items: Vec<serde_json::Value> = merged.into_values().collect();
        return Json(serde_json::json!({ "q": kw, "mode": "cross-site", "sites_queried": queried, "sites_failed": failed, "items": items })).into_response();
    }
    let Some(site) = q.get("site") else { return Problem::new(StatusCode::BAD_REQUEST, "missing_params", "site (or sites=all) is required").into_response() };
    if q.get("enabled_only").is_some_and(|v| v == "1") {
        let ok = searchable_sites(&state).map(|s| s.iter().any(|(id, _, _)| id == site)).unwrap_or(false);
        if !ok { return Problem::new(StatusCode::FORBIDDEN, "source_not_enabled", format!("site {site} is disabled")).into_response(); }
    }
    let Ok(api) = vod_api(&state, site) else { return vod_api(&state, site).unwrap_err() };
    match cnstream_core::resolve::vod::search(&c, &api, kw, q.get("page").and_then(|p| p.parse().ok()).unwrap_or(1)).await {
        Ok((items, page, pages)) => { let items: Vec<_> = items.into_iter().filter(|it| !filter.is_excluded(&it.kind)).collect(); Json(serde_json::json!({ "site": site, "q": kw, "mode": "single-site", "page": page, "pages": pages, "items": items })).into_response() }
        Err(e) => Problem::new(StatusCode::BAD_GATEWAY, "vod_search_failed", e).into_response(),
    }
}

/// GET /api/v1/vod/match?title=&year= : answers "is there any source" within the 3 s budget.
#[utoipa::path(get, path = "/api/v1/vod/match", responses((status = 200, description = "ok")))]
pub async fn vod_match(State(state): State<Arc<AppState>>, Query(q): Query<HashMap<String, String>>) -> Response {
    let Some(title) = q.get("title") else { return Problem::new(StatusCode::BAD_REQUEST, "missing_params", "title is required").into_response() };
    let year = q.get("year").cloned().unwrap_or_default();
    let filter = vod_filter(&state, &q);
    let sites = match searchable_sites(&state) { Ok(s) => s, Err(e) => return Problem::new(StatusCode::SERVICE_UNAVAILABLE, "playlist_db_unavailable", e).into_response() };
    let Some(c) = resolver().await.ok() else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    use futures::stream::StreamExt;
    let deadline = Instant::now() + Duration::from_secs(3);
    let results: Vec<(String, String, Option<cnstream_core::resolve::vod::Item>)> = futures::stream::iter(sites.into_iter().map(|(id, name, api)| {
        let c = c.clone();
        let title = title.clone();
        let year = year.clone();
        let filter = filter.clone();
        async move {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() { return (id, name, None); }
            match tokio::time::timeout(remaining.min(Duration::from_secs(3)), cnstream_core::resolve::vod::search(&c, &api, &title, 1)).await {
                Ok(Ok((items, _, _))) => {
                    let hit = items.into_iter().find(|it| !filter.is_excluded(&it.kind) && (title_key(&it.name, &it.year) == title_key(&title, &year) || it.name.contains(title.as_str())));
                    (id, name, hit)
                }
                _ => (id, name, None),
            }
        }
    })).buffer_unordered(12).collect().await;
    let mut found = Vec::new();
    for (id, name, hit) in results {
        if let Some(it) = hit { found.push(serde_json::json!({ "site_id": id, "site_name": name, "id": it.id, "title": it.name, "year": it.year })); }
    }
    Json(serde_json::json!({ "title": title, "year": year, "found": !found.is_empty(), "sites": found })).into_response()
}

/// GET /api/v1/vod/detail?site=&id=  (metadata and episode names; play URLs are not included)
#[utoipa::path(get, path = "/api/v1/vod/detail", responses((status = 200, description = "ok")))]
pub async fn vod_detail(State(state): State<Arc<AppState>>, Query(q): Query<HashMap<String, String>>) -> Response {
    let (Some(site), Some(id)) = (q.get("site"), q.get("id")) else { return Problem::new(StatusCode::BAD_REQUEST, "missing_params", "site and id are required").into_response() };
    if let Some(resp) = require_enabled_site(&state, &q, site) { return resp; }
    let Ok(api) = vod_api(&state, site) else { return vod_api(&state, site).unwrap_err() };
    let Ok(c) = resolver().await else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    match cnstream_core::resolve::vod::detail(&c, &api, id).await { Ok(d) => Json(d).into_response(), Err(e) => Problem::new(StatusCode::BAD_GATEWAY, "vod_detail_failed", e).into_response() }
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
pub struct VodResolve { pub site: String, pub id: String, #[serde(default)] pub play_from: Option<String>, #[serde(default)] pub episode: usize, #[serde(default)] pub enabled_only: Option<bool> }

/// POST /api/v1/vod/resolve  { site, id, play_from?, episode? }  -> the play URL of one episode (resolved on demand, never cached)
#[utoipa::path(post, path = "/api/v1/vod/resolve", responses((status = 200, description = "ok")))]
pub async fn vod_resolve(State(state): State<Arc<AppState>>, headers: axum::http::HeaderMap, Json(body): Json<VodResolve>) -> Response {
    if body.enabled_only.unwrap_or(false) {
        let q = HashMap::from([("enabled_only".to_string(), "1".to_string())]);
        if let Some(resp) = require_enabled_site(&state, &q, &body.site) { return resp; }
    }
    let Ok(api) = vod_api(&state, &body.site) else { return vod_api(&state, &body.site).unwrap_err() };
    let Ok(c) = resolver().await else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    match cnstream_core::resolve::vod::resolve(&c, &api, &body.id, body.play_from.as_deref(), body.episode).await {
        Ok((url, name)) => { let (base, secret, exp) = ctx(&state, &headers); Json(serde_json::json!({ "site": body.site, "id": body.id, "episode": body.episode, "name": name, "url": url, "proxy_url": proxy_url(&base, &secret, exp, &url, "") })).into_response() }
        Err(e) => Problem::new(StatusCode::BAD_GATEWAY, "vod_resolve_failed", e).into_response(),
    }
}

/// GET /api/v1/music/platforms : provider capabilities and auth requirements (fixlist §S-6).
#[utoipa::path(get, path = "/api/v1/music/platforms", responses((status = 200, description = "ok")))]
pub async fn music_platforms() -> impl IntoResponse {
    Json(serde_json::json!({ "platforms": cnstream_core::resolve::music::PLATFORMS.iter().map(|p| serde_json::json!({
        "id": p.id, "name": p.name, "note": p.note,
        "capabilities": p.capabilities,
        "auth": { "search": p.auth_search, "playlist": p.auth_playlist, "resolve": p.auth_resolve },
    })).collect::<Vec<_>>() }))
}

/// GET /api/v1/music/search?platform=&q=
#[utoipa::path(get, path = "/api/v1/music/search", responses((status = 200, description = "ok")))]
pub async fn music_search(State(state): State<Arc<AppState>>, Query(q): Query<HashMap<String, String>>) -> Response {
    let (Some(platform), Some(kw)) = (q.get("platform"), q.get("q")) else { return Problem::new(StatusCode::BAD_REQUEST, "missing_params", "platform and q are required").into_response() };
    if let Some(resp) = require_enabled_platform(&state, &q, platform) { return resp; }
    let Ok(c) = resolver().await else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    match cnstream_core::resolve::music::search(&c, platform, kw, q.get("limit").and_then(|l| l.parse().ok()).unwrap_or(10)).await { Ok(s) => Json(serde_json::json!({ "platform": platform, "q": kw, "songs": s })).into_response(), Err(e) => Problem::new(StatusCode::BAD_GATEWAY, "music_search_failed", e).into_response() }
}

/// GET /api/v1/music/playlist?platform=&id=
#[utoipa::path(get, path = "/api/v1/music/playlist", responses((status = 200, description = "ok")))]
pub async fn music_playlist(State(state): State<Arc<AppState>>, Query(q): Query<HashMap<String, String>>) -> Response {
    let (Some(platform), Some(id)) = (q.get("platform"), q.get("id")) else { return Problem::new(StatusCode::BAD_REQUEST, "missing_params", "platform and id are required").into_response() };
    if let Some(resp) = require_enabled_platform(&state, &q, platform) { return resp; }
    let Ok(c) = resolver().await else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    match cnstream_core::resolve::music::playlist(&c, platform, id).await { Ok(v) => Json(v).into_response(), Err(e) => Problem::new(StatusCode::BAD_GATEWAY, "music_playlist_failed", e).into_response() }
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
pub struct MusicResolve { pub platform: String, pub id: String, #[serde(default)] pub name: Option<String>, #[serde(default)] pub enabled_only: Option<bool> }

/// POST /api/v1/music/resolve { platform, id, name? } -> structured resolution (url, protocol, headers, expiry, quality).
#[utoipa::path(post, path = "/api/v1/music/resolve", responses((status = 200, description = "ok")))]
pub async fn music_resolve(State(state): State<Arc<AppState>>, headers: axum::http::HeaderMap, Json(body): Json<MusicResolve>) -> Response {
    if body.enabled_only.unwrap_or(false) {
        let q = HashMap::from([("enabled_only".to_string(), "1".to_string())]);
        if let Some(resp) = require_enabled_platform(&state, &q, &body.platform) { return resp; }
    }
    let Ok(c) = resolver().await else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    match cnstream_core::resolve::music::resolve_detail(&c, &body.platform, &body.id).await {
        Ok(detail) => {
            let (base, secret, exp) = ctx(&state, &headers);
            let file = format!("{}.mp3", body.name.clone().unwrap_or_else(|| format!("{}_{}", body.platform, body.id)).chars().filter(|c| !c.is_control() && *c != '\"').collect::<String>());
            let dl = format!("?download=1&name={}", percent_encoding::utf8_percent_encode(&file, percent_encoding::NON_ALPHANUMERIC));
            let mut payload = serde_json::json!({ "platform": body.platform, "id": body.id, "file": file, "url": detail.url, "protocol": detail.protocol, "headers": detail.headers, "expires_at": detail.expires_at, "quality": detail.quality, "bitrate": detail.bitrate, "download_allowed": detail.download_allowed, "proxy_url": proxy_url(&base, &secret, exp, &detail.url, "") });
            // Preview-only sources (iTunes 30 s clips) must not offer a download link.
            if detail.download_allowed { payload["download_url"] = serde_json::json!(proxy_url(&base, &secret, exp, &detail.url, &dl)); }
            Json(payload).into_response()
        }
        Err(err) => {
            let reason = err.reason();
            let code = if reason == cnstream_core::resolve::music::REASON_UPSTREAM { "music_resolve_failed" } else { "music_resolve_unavailable" };
            // 409 marks "capability exists but compliance does not provide it" so clients do not render it as a network error.
            let status = if code == "music_resolve_unavailable" { StatusCode::CONFLICT } else { StatusCode::BAD_GATEWAY };
            Problem::new(status, code, err.message()).with_reason(reason).into_response()
        }
    }
}

/// GET /api/v1/music/lyrics?platform=&id=&name=&artists= : open lyrics lookup (LRCLIB, no auth).
#[utoipa::path(get, path = "/api/v1/music/lyrics", responses((status = 200, description = "ok")))]
pub async fn music_lyrics(State(state): State<Arc<AppState>>, Query(q): Query<HashMap<String, String>>) -> Response {
    let artists = q.get("artists").cloned().unwrap_or_default();
    if let (Some(platform), true) = (q.get("platform"), enabled_only(&q)) {
        if let Some(resp) = require_enabled_platform(&state, &q, platform) { return resp; }
    }
    let Ok(c) = resolver().await else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    // Platform-specific lyrics first (Kuwo verifies its own endpoint), then the open LRCLIB lookup.
    if let (Some(platform), Some(id)) = (q.get("platform"), q.get("id")) {
        if platform == "kuwo" {
            match cnstream_core::resolve::music::lyrics_kuwo(&c, id).await {
                Ok(Some(doc)) => return Json(serde_json::json!({ "found": true, "lyrics": doc })).into_response(),
                Ok(None) => return Json(serde_json::json!({ "found": false })).into_response(),
                Err(e) => return Problem::new(StatusCode::BAD_GATEWAY, "music_lyrics_failed", e).into_response(),
            }
        }
    }
    let Some(name) = q.get("name") else { return Problem::new(StatusCode::BAD_REQUEST, "missing_params", "name (or platform+id) is required").into_response() };
    match cnstream_core::resolve::music::lyrics(&c, name, &artists, q.get("duration_s").and_then(|v| v.parse().ok())).await {
        Ok(Some(doc)) => Json(serde_json::json!({ "found": true, "lyrics": doc })).into_response(),
        Ok(None) => Json(serde_json::json!({ "found": false })).into_response(),
        Err(e) => Problem::new(StatusCode::BAD_GATEWAY, "music_lyrics_failed", e).into_response(),
    }
}

/// GET /api/v1/music/cover?artist=&album= : cover art via MusicBrainz + Cover Art Archive (public, no auth).
#[utoipa::path(get, path = "/api/v1/music/cover", responses((status = 200, description = "ok")))]
pub async fn music_cover(Query(q): Query<HashMap<String, String>>) -> Response {
    let Some(album) = q.get("album") else { return Problem::new(StatusCode::BAD_REQUEST, "missing_params", "album is required").into_response() };
    let artist = q.get("artist").cloned().unwrap_or_default();
    let Ok(c) = resolver().await else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    match cnstream_core::resolve::music::cover(&c, &artist, album).await {
        Ok(Some(doc)) => Json(serde_json::json!({ "found": true, "cover": doc })).into_response(),
        Ok(None) => Json(serde_json::json!({ "found": false })).into_response(),
        Err(e) => Problem::new(StatusCode::BAD_GATEWAY, "music_cover_failed", e).into_response(),
    }
}