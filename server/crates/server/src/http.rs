//! Axum router and REST handlers.

use std::sync::Arc;

use axum::extract::{Query, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};

use crate::{admin, AppState};

/// Header carrying the configuration version on every response.
pub const CONFIG_VERSION_HEADER: &str = "x-cnstream-config";

/// OpenAPI document.
#[derive(OpenApi)]
#[openapi(
    info(title = "CNStream Server", version = "0.1.2", description = "Local media server: REST API, MCP at /mcp, media forwarding at /p/."),
    paths(
        health, status, admin_reload, admin_probe,
        crate::playlist::handle, crate::play::handle, crate::forward::handle, crate::logos::handle,
        crate::extra::live_platforms, crate::extra::live_rooms, crate::extra::live_categories,
        crate::extra::live_featured, crate::extra::live_resolve, crate::extra::live_room_info,
        crate::extra::vod_sites_h, crate::extra::vod_search, crate::extra::vod_match,
        crate::extra::vod_detail, crate::extra::vod_resolve,
        crate::extra::music_platforms, crate::extra::music_search, crate::extra::music_playlist,
        crate::extra::music_resolve, crate::extra::music_lyrics, crate::extra::music_cover,
    ),
    components(schemas(HealthResponse, StatusResponse, FileDto, ReloadResponse, Problem))
)]
pub struct ApiDoc;

/// Health payload.
#[derive(Debug, Serialize, ToSchema)]
pub struct HealthResponse {
    /// Always true on success.
    pub ok: bool,
    /// Server version.
    pub version: String,
    /// Configuration version (short hash of all config files).
    pub config_version: String,
}

/// One configuration file.
#[derive(Debug, Serialize, ToSchema)]
pub struct FileDto {
    /// Path relative to the config root.
    pub path: String,
    /// SHA-256.
    pub sha256: String,
    /// Size in bytes.
    pub bytes: u64,
}

/// Status payload.
#[derive(Debug, Serialize, ToSchema)]
pub struct StatusResponse {
    /// Always true on success.
    pub ok: bool,
    /// Server version.
    pub version: String,
    /// Configuration version.
    pub config_version: String,
    /// When the live configuration was loaded.
    pub config_loaded_at: String,
    /// Seconds since start.
    pub uptime_seconds: u64,
    /// Sources per type.
    pub sources_by_type: std::collections::BTreeMap<String, usize>,
    /// Script ids.
    pub scripts: Vec<String>,
    /// Files in the live snapshot.
    pub files: Vec<FileDto>,
    /// Most recent failed reload, if any.
pub last_error: Option<LoadFailureDto>,
    /// Reachability probe progress.
    pub probe: crate::probe::Progress,
}

/// Most recent failed reload.
/// 
#[derive(Debug, Serialize, ToSchema)]
pub struct LoadFailureDto {
    /// When the attempt happened.
    pub at: String,
    /// Human-readable error.
    pub error: String,
}

/// Reload result.
#[derive(Debug, Serialize, ToSchema)]
pub struct ReloadResponse {
    /// True when the new configuration is live.
    pub ok: bool,
    /// Configuration version now live.
    pub config_version: String,
    /// Number of files in the new snapshot.
    pub files: usize,
}

/// RFC 9457 problem details.
#[derive(Debug, Serialize, ToSchema)]
pub struct Problem {
    /// Error type URI.
    #[serde(rename = "type")]
    pub type_uri: String,
    /// Short title.
    pub title: String,
    /// HTTP status.
    pub status: u16,
    /// Explanation.
    pub detail: String,
    /// Stable error code.
    pub code: String,
    /// Optional machine-readable sub-reason (e.g. `platform_requires_login` for music).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Problem {
    /// Build a problem.
    pub fn new(status: StatusCode, code: &str, detail: impl Into<String>) -> Self {
        Self { type_uri: "https://github.com/dolacmeo/cnstream/blob/main/docs/api.md#errors".into(), title: status.canonical_reason().unwrap_or("error").to_string(), status: status.as_u16(), detail: detail.into(), code: code.into(), reason: None }
    }

    /// Attach a machine-readable reason so callers can tell a compliance refusal from a network error.
    pub fn with_reason(mut self, reason: impl Into<String>) -> Self {
        self.reason = Some(reason.into());
        self
    }
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        (status, [(header::CONTENT_TYPE, "application/problem+json")], Json(&self)).into_response()
    }
}

/// GET /api/v1/health
#[utoipa::path(get, path = "/api/v1/health", responses((status = 200, body = HealthResponse)))]
async fn health(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(HealthResponse { ok: true, version: cnstream_core::VERSION.into(), config_version: state.config.get().version.clone() })
}

/// GET /api/v1/status
#[utoipa::path(get, path = "/api/v1/status", responses((status = 200, body = StatusResponse)))]

async fn status(State(state): State<Arc<AppState>>) -> impl IntoResponse { status_inner(state).await }
pub async fn status_response(state: Arc<AppState>) -> axum::response::Response { status_inner(state).await.into_response() }

async fn status_inner(state: Arc<AppState>) -> Json<StatusResponse> {
    let snap = state.config.get();
    Json(StatusResponse {
        ok: true,
        version: cnstream_core::VERSION.into(),
        config_version: snap.version.clone(),
        config_loaded_at: snap.loaded_at.to_rfc3339(),
        uptime_seconds: state.started_at.elapsed().as_secs(),
        sources_by_type: snap.sources_by_type(),
        scripts: snap.scripts.iter().map(|s| s.id.clone()).collect(),
        files: snap.files.iter().map(|f| FileDto { path: f.path.clone(), sha256: f.sha256.clone(), bytes: f.bytes }).collect(),
last_error: state.config.last_error().map(|f| LoadFailureDto { at: f.at, error: f.error }),
        probe: state.probe.lock().await.clone(),
    })
}

/// Body of POST /api/v1/admin/reload.
#[derive(Debug, Deserialize, ToSchema)]
pub struct ReloadRequest {
    /// Admin token; may also be sent as the X-CNStream-Admin header.
    pub token: Option<String>,
}

/// POST /api/v1/admin/reload
#[utoipa::path(
    post,
    path = "/api/v1/admin/reload",
    request_body = ReloadRequest,
    responses((status = 200, body = ReloadResponse), (status = 401, body = Problem), (status = 422, body = Problem))
)]
async fn admin_reload(State(state): State<Arc<AppState>>, headers: HeaderMap, body: Option<Json<ReloadRequest>>) -> Response {
    let supplied = body.and_then(|Json(b)| b.token).or_else(|| headers.get(admin::HEADER).and_then(|v| v.to_str().ok()).map(|s| s.to_string()));
    if supplied.as_deref() != Some(state.admin_token.as_str()) {
        return Problem::new(StatusCode::UNAUTHORIZED, "admin_unauthorized", "missing or invalid admin token").into_response();
    }
    match state.config.reload() {
        Ok(snap) => { if let Ok(p) = crate::build_proxy(&snap.rules.forward, &snap.sources) { state.proxy.store(Arc::new(p)); } state.anchor.store(Arc::new(crate::load_anchor(&state.config_dir))); state.logos.store(Arc::new(crate::logos::scan(&state.logos_dir))); Json(ReloadResponse { ok: true, config_version: snap.version.clone(), files: snap.files.len() }).into_response() },
        Err(err) => Problem::new(StatusCode::UNPROCESSABLE_ENTITY, "config_rejected", err.to_string()).into_response(),
    }
}

/// POST /api/v1/admin/probe?types=tv,radio: start a background reachability probe (admin token).
#[utoipa::path(post, path = "/api/v1/admin/probe", responses((status = 200, description = "ok")))]
async fn admin_probe(State(state): State<Arc<AppState>>, Query(q): Query<std::collections::HashMap<String, String>>) -> Response {
    let running = state.probe.lock().await.running;
    if running { return Json(serde_json::json!({ "ok": false, "started": false, "reason": "already running" })).into_response(); }
    let types = q.get("types").cloned().unwrap_or_else(|| "tv,radio".into());
    let media: Vec<String> = types.split(',').map(|t| t.trim().to_string()).filter(|t| t == "tv" || t == "radio").collect();
    for media in media {
        let st = state.clone();
        tokio::spawn(async move { crate::probe::run(st, &media, 4).await; });
    }
    Json(serde_json::json!({ "ok": true, "started": true })).into_response()
}

/// Add the configuration version header to every response.
async fn config_version_header(State(state): State<Arc<AppState>>, req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    if let Ok(v) = state.config.get().version.parse() {
        res.headers_mut().insert(CONFIG_VERSION_HEADER, v);
    }
    res
}

/// Redoc bundle served locally so the docs page does not depend on cdn.redoc.ly (MIT, see assets/REDOC-LICENSE).
const REDOC_JS: &[u8] = include_bytes!("../../../assets/redoc.standalone.js");

/// GET /assets/redoc.standalone.js
async fn redoc_js() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "application/javascript; charset=utf-8"), (header::CACHE_CONTROL, "public, max-age=86400")], REDOC_JS)
}

/// GET /docs
async fn docs_page() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], "<!DOCTYPE html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><title>CNStream Server API</title><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>body{margin:0}</style></head><body><redoc spec-url=\"/openapi.json\"></redoc><script src=\"/assets/redoc.standalone.js\"></script></body></html>")
}

/// Build the router.
pub fn build_router(state: Arc<AppState>) -> Router {
    let header_state = state.clone();
    Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/status", get(status))
        .route("/api/v1/admin/reload", post(admin_reload))
        .route("/api/v1/admin/probe", post(admin_probe))
        .route("/api/v1/playlist/{kind}", get(crate::playlist::handle))
        .route("/api/v1/play/{id}", get(crate::play::handle))
        .route("/api/v1/live/platforms", get(crate::extra::live_platforms))
        .route("/api/v1/live/rooms", get(crate::extra::live_rooms))
        .route("/api/v1/live/rooms/{platform}/{room}", get(crate::extra::live_resolve))
        .route("/api/v1/live/rooms/{platform}/{room}/info", get(crate::extra::live_room_info))
        .route("/api/v1/live/categories", get(crate::extra::live_categories))
        .route("/api/v1/live/featured", get(crate::extra::live_featured))
        .route("/api/v1/vod/sites", get(crate::extra::vod_sites_h))
        .route("/api/v1/vod/search", get(crate::extra::vod_search))
        .route("/api/v1/vod/match", get(crate::extra::vod_match))
        .route("/api/v1/vod/detail", get(crate::extra::vod_detail))
        .route("/api/v1/vod/resolve", post(crate::extra::vod_resolve))
        .route("/api/v1/music/platforms", get(crate::extra::music_platforms))
        .route("/api/v1/music/search", get(crate::extra::music_search))
        .route("/api/v1/music/playlist", get(crate::extra::music_playlist))
        .route("/api/v1/music/resolve", post(crate::extra::music_resolve))
        .route("/api/v1/music/lyrics", get(crate::extra::music_lyrics))
        .route("/api/v1/music/cover", get(crate::extra::music_cover))
        .route("/logos/{*rest}", get(crate::logos::handle))
        .route("/p/{*rest}", get(crate::forward::handle))
        .route("/openapi.json", get(|| async move { Json(ApiDoc::openapi()) }))
        .with_state(state.clone())
        .route("/docs", get(docs_page))
        .route("/assets/redoc.standalone.js", get(redoc_js))
        .nest_service("/mcp", crate::mcp::service(state))
        .layer(middleware::from_fn_with_state(header_state, config_version_header))
}
