//! /p/{exp}/{sig}/{target}: signed media forwarding.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};

use crate::http::Problem;
use crate::AppState;

/// Headers copied from the upstream response to the player.
const PASS_HEADERS: [&str; 10] = ["content-type", "content-length", "content-range", "accept-ranges", "icy-name", "icy-metaint", "icy-genre", "icy-url", "icy-br", "cache-control"];

/// GET /p/{exp}/{sig}/{target}
#[utoipa::path(get, path = "/p/{exp}/{sig}/{target}", responses((status = 200, description = "ok")))]
pub async fn handle(State(state): State<Arc<AppState>>, req: axum::extract::Request) -> Response {
    let path = req.uri().path().to_string();
    let Some((exp, sig, target)) = cnstream_core::forward::parse_proxy_path(path.trim_start_matches("/p/")) else {
        return Problem::new(StatusCode::BAD_REQUEST, "forward_bad_path", "expected /p/{exp}/{sig}/{target}").into_response();
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if exp < now { return Problem::new(StatusCode::FORBIDDEN, "forward_expired", "signature expired").into_response(); }
    if !cnstream_core::forward::verify(&state.secret, exp, &target, &sig) { return Problem::new(StatusCode::FORBIDDEN, "forward_bad_signature", "signature does not match").into_response(); }
    let Ok(url) = url::Url::parse(&target) else { return Problem::new(StatusCode::BAD_REQUEST, "forward_bad_target", "target is not a valid URL").into_response(); };
    let proxy = state.proxy.load_full();
    let range = req.headers().get(header::RANGE).and_then(|v| v.to_str().ok()).map(|s| s.to_string());
    match proxy.fetch(&url, range.as_deref(), &PASS_HEADERS).await {
        Err(refusal @ cnstream_core::forward::Refusal::DnsFailed) => Problem::new(StatusCode::BAD_GATEWAY, refusal.code(), "upstream host could not be resolved").into_response(),
        Err(refusal) => Problem::new(StatusCode::FORBIDDEN, refusal.code(), format!("target refused: {:?}", refusal)).into_response(),
        Ok(cnstream_core::forward::proxy::Upstream::Failed(e)) => Problem::new(StatusCode::BAD_GATEWAY, "forward_upstream_failed", e).into_response(),
        Ok(cnstream_core::forward::proxy::Upstream::Playlist(text)) => {
            let base = public_base(req.headers());
            let secret = state.secret.clone();
            let ttl = state.config.get().rules.forward.signature_ttl_secs;
            let exp = now + ttl;
            let signer: cnstream_core::forward::hls::Signer = Arc::new(move |u: &url::Url| format!("{base}{}", cnstream_core::forward::proxy_path(&secret, exp, u.as_str())));
            let rewritten = cnstream_core::forward::hls::rewrite_playlist(&url, &text, &signer);
            ([(header::CONTENT_TYPE, "application/vnd.apple.mpegurl"), (header::CACHE_CONTROL, "no-store")], rewritten).into_response()
        }
        Ok(cnstream_core::forward::proxy::Upstream::Stream { status, headers, body }) if matches!(status, 401 | 403) => {
            Problem::new(StatusCode::FORBIDDEN, "forward_upstream_blocked", format!("upstream answered HTTP {status}; the source likely requires a Referer/Cookie the forwarder does not inject (docs/compliance.md §9)")).into_response()
        }
        Ok(cnstream_core::forward::proxy::Upstream::Stream { status, headers, body }) => {
            // ?download=1 turns the forwarded stream into an attachment (music download links).
            let download = req.uri().query().is_some_and(|q| q.split('&').any(|kv| kv == "download=1"));
            let file_name = req.uri().query().and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("name=")).map(percent_encoding::percent_decode_str).map(|d| d.decode_utf8().map(|s| s.into_owned()).unwrap_or_default())).filter(|s| !s.is_empty());
            let mut response = Response::new(Body::from_stream(body.bytes_stream()));
            *response.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
            let h = response.headers_mut();
            for (k, v) in headers { if let (Ok(name), Ok(value)) = (axum::http::HeaderName::from_bytes(k.as_bytes()), axum::http::HeaderValue::from_str(&v)) { h.insert(name, value); } }
            h.entry(header::CACHE_CONTROL).or_insert(axum::http::HeaderValue::from_static("no-store"));
            if download { if let Some(n) = &file_name { if let Ok(v) = format!("attachment; filename*=UTF-8''{}", percent_encoding::utf8_percent_encode(n, percent_encoding::NON_ALPHANUMERIC)).parse() { h.insert(header::CONTENT_DISPOSITION, v); } } }
            response
        }
    }
}

/// Public base URL as seen by the client, so playlist links work from LAN addresses and reverse proxies.
///
/// Honours `X-Forwarded-Proto` / `X-Forwarded-Host` (first value) when present, else `Host` over http.
pub fn public_base(headers: &HeaderMap) -> String {
    let first = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).map(|s| s.split(',').next().unwrap_or(s).trim().to_string()).filter(|s| !s.is_empty());
    let proto = first("x-forwarded-proto").filter(|p| p.eq_ignore_ascii_case("http") || p.eq_ignore_ascii_case("https")).unwrap_or_else(|| "http".into());
    match first("x-forwarded-host").or_else(|| headers.get(header::HOST).and_then(|v| v.to_str().ok()).map(str::to_string)) {
        Some(host) => format!("{proto}://{host}"),
        None => "http://127.0.0.1:8931".into(),
    }
}