//! GET /api/v1/play/{channel_id}: one stable URL per channel. The server picks the best source (resolution, probe result, priority),
//! tries it, and falls through to the next one; HLS is rewritten to proxied URLs, plain streams are redirected to a signed /p/ URL.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};

use crate::http::Problem;
use crate::AppState;

/// GET /api/v1/play/{id}
#[utoipa::path(get, path = "/api/v1/play/{id}", responses((status = 200, description = "ok")))]
pub async fn handle(State(state): State<Arc<AppState>>, Path(id): Path<String>, headers: axum::http::HeaderMap) -> Response {
    let anchor = state.anchor.load_full();
    let Some(ch) = anchor.by_id(&id) else { return Problem::new(StatusCode::NOT_FOUND, "play_unknown_channel", format!("no channel with id {id}")).into_response() };
    let media = if ch.media_type == "tv" { "tv" } else { "radio" };
    let cands = crate::playlist::channel_candidates(&state, media, &ch.number);
    if cands.is_empty() { return Problem::new(StatusCode::NOT_FOUND, "play_no_source", format!("channel {} has no collected source", ch.name)).into_response(); }
    let proxy = state.proxy.load_full();
    let base = crate::forward::public_base(&headers);
    let secret = state.secret.clone();
    let exp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) + state.config.get().rules.forward.signature_ttl_secs;
    let signer: cnstream_core::forward::hls::Signer = Arc::new({
        let base = base.clone();
        let secret = secret.clone();
        move |u: &url::Url| format!("{base}{}", cnstream_core::forward::proxy_path(&secret, exp, u.as_str()))
    });
    // Sources already probed as failed are skipped: retrying them only adds timeout after timeout.
    for c in cands.iter().filter(|c| c.probe_ok != Some(false)).take(8) {
        let Ok(url) = url::Url::parse(&c.url_norm) else { continue };
        match proxy.fetch(&url, None, &[]).await {
            Ok(cnstream_core::forward::proxy::Upstream::Playlist(text)) if text.starts_with("#EXTM3U") => {
                let rewritten = cnstream_core::forward::hls::rewrite_playlist(&url, &text, &signer);
                return ([(header::CONTENT_TYPE, "application/vnd.apple.mpegurl; charset=utf-8"), (header::CACHE_CONTROL, "no-store")], rewritten).into_response();
            }
            Ok(cnstream_core::forward::proxy::Upstream::Stream { status, .. }) if status == 200 || status == 206 => {
                return (StatusCode::FOUND, [(header::LOCATION, format!("{base}{}", cnstream_core::forward::proxy_path(&secret, exp, c.url_norm.as_str()))), (header::CACHE_CONTROL, "no-store".to_string())]).into_response();
            }
            _ => continue,
        }
    }
    Problem::new(StatusCode::SERVICE_UNAVAILABLE, "play_no_working_source", format!("none of {} candidate sources of {} answered", cands.iter().filter(|c| c.probe_ok != Some(false)).count(), ch.name)).into_response()
}
