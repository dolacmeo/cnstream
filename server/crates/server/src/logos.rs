//! Channel logos served from the data directory: GET /logos/{*rest} -> <data>/logos/<rest>.
//!
//! The files come from the cnrtinfos Release package (`images/channels/x256/<台号>.png`),
//! imported by `scripts/import_cnrtinfos.py`. Nothing is fetched at runtime and no CDN is used:
//! the playlist points `tvg-logo` at this server so players stay on the local network.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::extract::{Path as UrlPath, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};

use crate::http::Problem;
use crate::AppState;

/// File stems of the PNGs under `<dir>/x256` — the channel numbers that actually have a logo.
///
/// Read once per reload: emitting `tvg-logo` for a missing file would leave players with a
/// broken image instead of the placeholder they show for an absent attribute.
pub fn scan(dir: &Path) -> HashSet<String> {
    let mut out = HashSet::new();
    let Ok(entries) = std::fs::read_dir(dir.join("x256")) else { return out };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() { continue; }
        if path.extension().and_then(|e| e.to_str()).is_none_or(|e| !e.eq_ignore_ascii_case("png")) { continue; }
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) { out.insert(stem.to_string()); }
    }
    out
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("svg") => "image/svg+xml",
        Some("ico") => "image/x-icon",
        _ => "application/octet-stream",
    }
}

/// Resolve a URL tail to a file below `root`, refusing anything that could escape it.
///
/// Rejects empty, `.`, `..`, backslashes, drive letters and percent-encoded separators — the
/// only accepted shape is `x256/0000000001.png` and friends.
fn resolve(root: &Path, rest: &str) -> Option<PathBuf> {
    let mut out = root.to_path_buf();
    let mut any = false;
    for part in rest.split('/') {
        if part.is_empty() || part == "." || part == ".." { return None; }
        if part.contains('\\') || part.contains(':') || part.contains('%') || part.contains('\0') { return None; }
        out.push(part);
        any = true;
    }
    if !any { None } else { Some(out) }
}

/// GET /logos/{*rest}
#[utoipa::path(get, path = "/logos/{*number}", responses((status = 200, description = "ok")))]
pub async fn handle(State(state): State<Arc<AppState>>, UrlPath(rest): UrlPath<String>) -> Response {
    let not_found = || Problem::new(StatusCode::NOT_FOUND, "logo_not_found", format!("no logo at /logos/{rest}")).into_response();
    let Some(path) = resolve(&state.logos_dir, &rest) else { return not_found() };
    let Ok(bytes) = tokio::fs::read(&path).await else { return not_found() };
    (
        [
            (header::CONTENT_TYPE, content_type(&path)),
            (header::CACHE_CONTROL, "public, max-age=604800"),
        ],
        bytes,
    )
        .into_response()
}
