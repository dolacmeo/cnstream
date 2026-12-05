//! REST handlers for network live rooms, VOD sites and music.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;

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

/// GET /api/v1/live/platforms
pub async fn live_platforms() -> impl IntoResponse {
    Json(serde_json::json!({ "platforms": cnstream_core::resolve::live::PLATFORMS.iter().map(|p| serde_json::json!({ "id": p.id, "name": p.name, "note": p.note, "supported": p.note.is_empty() || p.note.starts_with("访客") || p.note.starts_with("接口") })).collect::<Vec<_>>() }))
}

/// GET /api/v1/live/rooms?platform=bilibili
pub async fn live_rooms(State(_state): State<Arc<AppState>>, Query(q): Query<std::collections::HashMap<String, String>>) -> Response {
    let Some(platform) = q.get("platform") else { return Problem::new(StatusCode::BAD_REQUEST, "missing_platform", "query parameter platform is required").into_response() };
    let Ok(c) = resolver().await else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    match cnstream_core::resolve::live::list(&c, platform).await {
        Ok(rooms) => Json(serde_json::json!({ "platform": platform, "rooms": rooms.iter().map(|r| serde_json::json!({ "id": r.id, "title": r.title, "anchor": r.anchor, "viewers": r.extra.get("online").or(r.extra.get("totalCount")).and_then(serde_json::Value::as_u64) })).collect::<Vec<_>>() })).into_response(),
        Err(e) => Problem::new(StatusCode::BAD_GATEWAY, "live_list_failed", e).into_response(),
    }
}

/// GET /api/v1/live/rooms/{platform}/{room}
pub async fn live_resolve(State(state): State<Arc<AppState>>, Path((platform, room)): Path<(String, String)>, headers: axum::http::HeaderMap) -> Response {
    let Ok(c) = resolver().await else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    match cnstream_core::resolve::live::resolve(&c, &platform, &room).await {
        Ok(s) => { let (base, secret, exp) = ctx(&state, &headers); Json(serde_json::json!({ "platform": platform, "room": room, "title": s.title, "anchor": s.anchor, "protocol": s.protocol, "url": s.url, "proxy_url": proxy_url(&base, &secret, exp, &s.url, "") })).into_response() }
        Err(e) => Problem::new(StatusCode::BAD_GATEWAY, "live_resolve_failed", e).into_response(),
    }
}

/// VOD sites come from the collected source table (type = vod, maccms API).
fn vod_sites(state: &AppState) -> Result<Vec<(String, String, String)>, String> {
    let conn = rusqlite::Connection::open_with_flags(state.db_path.clone(), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| e.to_string())?;
    let mut stmt = conn.prepare("SELECT source_id, name, url FROM source WHERE type='vod' AND kind='maccms' ORDER BY source_id").map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

/// GET /api/v1/vod/sites
pub async fn vod_sites_h(State(state): State<Arc<AppState>>) -> Response {
    match vod_sites(&state) { Ok(s) => Json(serde_json::json!({ "sites": s.iter().map(|(id, name, url)| serde_json::json!({ "id": id, "name": name, "host": url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default() })).collect::<Vec<_>>() })).into_response(), Err(e) => Problem::new(StatusCode::SERVICE_UNAVAILABLE, "playlist_db_unavailable", e).into_response() }
}

fn vod_api(state: &AppState, site: &str) -> Result<String, Response> {
    vod_sites(state).map_err(|e| Problem::new(StatusCode::SERVICE_UNAVAILABLE, "playlist_db_unavailable", e).into_response())?.into_iter().find(|(id, _, _)| id == site).map(|(_, _, url)| url).ok_or_else(|| Problem::new(StatusCode::NOT_FOUND, "vod_unknown_site", format!("site {site} is not a collected maccms site")).into_response())
}

/// GET /api/v1/vod/search?site=&q=&page=
pub async fn vod_search(State(state): State<Arc<AppState>>, Query(q): Query<std::collections::HashMap<String, String>>) -> Response {
    let (Some(site), Some(kw)) = (q.get("site"), q.get("q")) else { return Problem::new(StatusCode::BAD_REQUEST, "missing_params", "site and q are required").into_response() };
    let Ok(api) = vod_api(&state, site) else { return vod_api(&state, site).unwrap_err() };
    let Ok(c) = resolver().await else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    match cnstream_core::resolve::vod::search(&c, &api, kw, q.get("page").and_then(|p| p.parse().ok()).unwrap_or(1)).await {
        Ok((items, page, pages)) => Json(serde_json::json!({ "site": site, "q": kw, "page": page, "pages": pages, "items": items })).into_response(),
        Err(e) => Problem::new(StatusCode::BAD_GATEWAY, "vod_search_failed", e).into_response(),
    }
}

/// GET /api/v1/vod/detail?site=&id=  (metadata and episode names; play URLs are not included)
pub async fn vod_detail(State(state): State<Arc<AppState>>, Query(q): Query<std::collections::HashMap<String, String>>) -> Response {
    let (Some(site), Some(id)) = (q.get("site"), q.get("id")) else { return Problem::new(StatusCode::BAD_REQUEST, "missing_params", "site and id are required").into_response() };
    let Ok(api) = vod_api(&state, site) else { return vod_api(&state, site).unwrap_err() };
    let Ok(c) = resolver().await else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    match cnstream_core::resolve::vod::detail(&c, &api, id).await { Ok(d) => Json(d).into_response(), Err(e) => Problem::new(StatusCode::BAD_GATEWAY, "vod_detail_failed", e).into_response() }
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct VodResolve { pub site: String, pub id: String, #[serde(default)] pub play_from: Option<String>, #[serde(default)] pub episode: usize }

/// POST /api/v1/vod/resolve  { site, id, play_from?, episode? }  -> the play URL of one episode (resolved on demand, never cached)
pub async fn vod_resolve(State(state): State<Arc<AppState>>, headers: axum::http::HeaderMap, Json(body): Json<VodResolve>) -> Response {
    let Ok(api) = vod_api(&state, &body.site) else { return vod_api(&state, &body.site).unwrap_err() };
    let Ok(c) = resolver().await else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    match cnstream_core::resolve::vod::resolve(&c, &api, &body.id, body.play_from.as_deref(), body.episode).await {
        Ok((url, name)) => { let (base, secret, exp) = ctx(&state, &headers); Json(serde_json::json!({ "site": body.site, "id": body.id, "episode": body.episode, "name": name, "url": url, "proxy_url": proxy_url(&base, &secret, exp, &url, "") })).into_response() }
        Err(e) => Problem::new(StatusCode::BAD_GATEWAY, "vod_resolve_failed", e).into_response(),
    }
}

/// GET /api/v1/music/platforms
pub async fn music_platforms() -> impl IntoResponse { Json(serde_json::json!({ "platforms": cnstream_core::resolve::music::PLATFORMS.iter().map(|(id, name, downloadable, note)| serde_json::json!({ "id": id, "name": name, "downloadable": downloadable, "note": note })).collect::<Vec<_>>() })) }

/// GET /api/v1/music/search?platform=&q=
pub async fn music_search(Query(q): Query<std::collections::HashMap<String, String>>) -> Response {
    let (Some(platform), Some(kw)) = (q.get("platform"), q.get("q")) else { return Problem::new(StatusCode::BAD_REQUEST, "missing_params", "platform and q are required").into_response() };
    let Ok(c) = resolver().await else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    match cnstream_core::resolve::music::search(&c, platform, kw, q.get("limit").and_then(|l| l.parse().ok()).unwrap_or(10)).await { Ok(s) => Json(serde_json::json!({ "platform": platform, "q": kw, "songs": s })).into_response(), Err(e) => Problem::new(StatusCode::BAD_GATEWAY, "music_search_failed", e).into_response() }
}

/// GET /api/v1/music/playlist?platform=&id=
pub async fn music_playlist(Query(q): Query<std::collections::HashMap<String, String>>) -> Response {
    let (Some(platform), Some(id)) = (q.get("platform"), q.get("id")) else { return Problem::new(StatusCode::BAD_REQUEST, "missing_params", "platform and id are required").into_response() };
    let Ok(c) = resolver().await else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    match cnstream_core::resolve::music::playlist(&c, platform, id).await { Ok(v) => Json(v).into_response(), Err(e) => Problem::new(StatusCode::BAD_GATEWAY, "music_playlist_failed", e).into_response() }
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct MusicResolve { pub platform: String, pub id: String, #[serde(default)] pub name: Option<String> }

/// POST /api/v1/music/resolve { platform, id, name? }  -> stream URL, proxied play URL and a direct download link (netease only)
pub async fn music_resolve(State(state): State<Arc<AppState>>, headers: axum::http::HeaderMap, Json(body): Json<MusicResolve>) -> Response {
    let Ok(c) = resolver().await else { return Problem::new(StatusCode::INTERNAL_SERVER_ERROR, "resolver_client", "client").into_response() };
    match cnstream_core::resolve::music::resolve(&c, &body.platform, &body.id).await {
        Ok(url) => {
            let (base, secret, exp) = ctx(&state, &headers);
            let file = format!("{}.mp3", body.name.clone().unwrap_or_else(|| format!("{}_{}", body.platform, body.id)).chars().filter(|c| !c.is_control() && *c != '\"').collect::<String>());
            let dl = format!("?download=1&name={}", percent_encoding::utf8_percent_encode(&file, percent_encoding::NON_ALPHANUMERIC));
            Json(serde_json::json!({ "platform": body.platform, "id": body.id, "file": file, "url": url, "proxy_url": proxy_url(&base, &secret, exp, &url, ""), "download_url": proxy_url(&base, &secret, exp, &url, &dl) })).into_response()
        }
        Err(e) => Problem::new(StatusCode::BAD_GATEWAY, "music_resolve_failed", e).into_response(),
    }
}
