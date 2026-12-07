//! MCP server (Streamable HTTP) exposing cnstream_* tools.

use std::sync::Arc;
use std::time::Duration;

use axum::response::IntoResponse;
use axum::extract::{Path as AxumPath, Query as AxumQuery, State as AxumState};
use rmcp::{
    handler::server::wrapper::Parameters,
    model::{CallToolResult, ContentBlock},
    transport::streamable_http_server::{
        session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
    },
    tool, tool_handler, tool_router, ServerHandler,
};

use crate::AppState;

/// The MCP server implementation.
#[derive(Clone)]
pub struct CnstreamMcp {
    state: Arc<AppState>,
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
pub struct PlatformParam { pub platform: String }
#[derive(serde::Deserialize, schemars::JsonSchema)]
pub struct LiveResolve { pub platform: String, pub room: String }
#[derive(serde::Deserialize, schemars::JsonSchema)]
pub struct VodQuery { pub site: String, pub q: String }
#[derive(serde::Deserialize, schemars::JsonSchema)]
pub struct SiteId { pub site: String, pub id: String }
#[derive(serde::Deserialize, schemars::JsonSchema)]
pub struct MusicQuery { pub platform: String, pub q: String }

/// Wrap an axum response as a tool result: body text, prefixed with the HTTP status when it is not 200.
async fn tool_result(r: axum::response::Response) -> Result<CallToolResult, rmcp::ErrorData> {
    let status = r.status();
    let bytes = axum::body::to_bytes(r.into_body(), 4 << 20).await.map_err(|e| rmcp::ErrorData::internal_error(e.to_string(), None))?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let text = if status == axum::http::StatusCode::OK { text } else { format!("HTTP {}: {text}", status.as_u16()) };
    Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
}

#[tool_router]
impl CnstreamMcp {
    #[tool(name = "cnstream_status", description = "CNStream server status: version, config version, source counts, probe progress, last config error")]
    async fn status(&self) -> Result<CallToolResult, rmcp::ErrorData> {
        tool_result(crate::http::status_response(self.state.clone()).await).await
    }

    #[tool(name = "cnstream_live_platforms", description = "Network live platforms and whether they are supported")]
    async fn live_platforms(&self) -> Result<CallToolResult, rmcp::ErrorData> {
        tool_result(crate::extra::live_platforms(AxumState(self.state.clone()), AxumQuery(std::collections::HashMap::new())).await).await
    }

    #[tool(name = "cnstream_live_rooms", description = "List live rooms of a platform: bilibili, huya, douyu, kuaishou, cc, yy, laifeng, inke, acfun, douyin")]
    async fn live_rooms(&self, Parameters(p): Parameters<PlatformParam>) -> Result<CallToolResult, rmcp::ErrorData> {
        tool_result(crate::extra::live_rooms(AxumState(self.state.clone()), AxumQuery(std::collections::HashMap::from([("platform".to_string(), p.platform)]))).await).await
    }

    #[tool(name = "cnstream_live_resolve", description = "Resolve a live room to its stream URL and a proxied play URL")]
    async fn live_resolve(&self, Parameters(p): Parameters<LiveResolve>) -> Result<CallToolResult, rmcp::ErrorData> {
        tool_result(crate::extra::live_resolve(AxumState(self.state.clone()), AxumPath((p.platform, p.room)), AxumQuery(std::collections::HashMap::new()), axum::http::HeaderMap::new()).await).await
    }

    #[tool(name = "cnstream_vod_sites", description = "Collected VOD sites (maccms API)")]
    async fn vod_sites(&self) -> Result<CallToolResult, rmcp::ErrorData> {
        tool_result(crate::extra::vod_sites_h(AxumState(self.state.clone()), AxumQuery(std::collections::HashMap::new())).await).await
    }

    #[tool(name = "cnstream_vod_search", description = "Search a VOD site by keyword; returns metadata only")]
    async fn vod_search(&self, Parameters(p): Parameters<VodQuery>) -> Result<CallToolResult, rmcp::ErrorData> {
        tool_result(crate::extra::vod_search(AxumState(self.state.clone()), AxumQuery(std::collections::HashMap::from([("site".to_string(), p.site), ("q".to_string(), p.q)]))).await).await
    }

    #[tool(name = "cnstream_vod_detail", description = "VOD detail with episode names (no play URLs)")]
    async fn vod_detail(&self, Parameters(p): Parameters<SiteId>) -> Result<CallToolResult, rmcp::ErrorData> {
        tool_result(crate::extra::vod_detail(AxumState(self.state.clone()), AxumQuery(std::collections::HashMap::from([("site".to_string(), p.site), ("id".to_string(), p.id)]))).await).await
    }

    #[tool(name = "cnstream_vod_resolve", description = "Resolve one episode to its play URL (on demand, never cached). Input: site, id, play_from?, episode?")]
    async fn vod_resolve(&self, Parameters(p): Parameters<crate::extra::VodResolve>) -> Result<CallToolResult, rmcp::ErrorData> {
        tool_result(crate::extra::vod_resolve(AxumState(self.state.clone()), axum::http::HeaderMap::new(), axum::Json(p)).await).await
    }

    #[tool(name = "cnstream_music_platforms", description = "Music platforms and whether downloads are available")]
    async fn music_platforms(&self) -> Result<CallToolResult, rmcp::ErrorData> {
        tool_result(crate::extra::music_platforms().await.into_response()).await
    }

    #[tool(name = "cnstream_music_search", description = "Search songs on netease / qq / kugou")]
    async fn music_search(&self, Parameters(p): Parameters<MusicQuery>) -> Result<CallToolResult, rmcp::ErrorData> {
        tool_result(crate::extra::music_search(AxumState(self.state.clone()), AxumQuery(std::collections::HashMap::from([("platform".to_string(), p.platform), ("q".to_string(), p.q)]))).await).await
    }

    #[tool(name = "cnstream_music_playlist", description = "Tracks of a netease or QQ Music playlist. Input: platform, id")]
    async fn music_playlist(&self, Parameters(p): Parameters<PlatformSong>) -> Result<CallToolResult, rmcp::ErrorData> {
        tool_result(crate::extra::music_playlist(AxumState(self.state.clone()), AxumQuery(std::collections::HashMap::from([("platform".to_string(), p.platform), ("id".to_string(), p.id)]))).await).await
    }

    #[tool(name = "cnstream_live_room_info", description = "Live room metadata without resolving the stream: title, anchor, cover, viewers. Works even for platforms whose stream cannot be resolved (YY/AcFun/Douyin)")]
    async fn live_room_info(&self, Parameters(p): Parameters<LiveResolve>) -> Result<CallToolResult, rmcp::ErrorData> {
        tool_result(crate::extra::live_room_info(AxumPath((p.platform, p.room))).await).await
    }

    #[tool(name = "cnstream_live_categories", description = "Category list of a live platform (bilibili, douyu)")]
    async fn live_categories(&self, Parameters(p): Parameters<PlatformParam>) -> Result<CallToolResult, rmcp::ErrorData> {
        tool_result(crate::extra::live_categories(AxumQuery(std::collections::HashMap::from([("platform".to_string(), p.platform)]))).await).await
    }

    #[tool(name = "cnstream_live_featured", description = "Cross-platform hot live rooms, best first; optional limit")]
    async fn live_featured(&self, Parameters(p): Parameters<LimitParam>) -> Result<CallToolResult, rmcp::ErrorData> {
        tool_result(crate::extra::live_featured(AxumState(self.state.clone()), AxumQuery(std::collections::HashMap::from([("limit".to_string(), p.limit.to_string())]))).await).await
    }

    #[tool(name = "cnstream_vod_match", description = "Does any enabled VOD site carry this title? Input: title, year?")]
    async fn vod_match(&self, Parameters(p): Parameters<MatchQuery>) -> Result<CallToolResult, rmcp::ErrorData> {
        let mut q = std::collections::HashMap::from([("title".to_string(), p.title)]);
        if let Some(y) = p.year { q.insert("year".to_string(), y); }
        tool_result(crate::extra::vod_match(AxumState(self.state.clone()), AxumQuery(q)).await).await
    }

    #[tool(name = "cnstream_music_lyrics", description = "Lyrics from LRCLIB (public): track name + artists")]
    async fn music_lyrics(&self, Parameters(p): Parameters<LyricsQuery>) -> Result<CallToolResult, rmcp::ErrorData> {
        tool_result(crate::extra::music_lyrics(AxumState(self.state.clone()), AxumQuery(std::collections::HashMap::from([("name".to_string(), p.name), ("artists".to_string(), p.artists.unwrap_or_default())]))).await).await
    }

    #[tool(name = "cnstream_music_cover", description = "Cover art via MusicBrainz + Cover Art Archive: artist + album")]
    async fn music_cover(&self, Parameters(p): Parameters<CoverQuery>) -> Result<CallToolResult, rmcp::ErrorData> {
        tool_result(crate::extra::music_cover(AxumQuery(std::collections::HashMap::from([("album".to_string(), p.album), ("artist".to_string(), p.artist.unwrap_or_default())]))).await).await
    }

    #[tool(name = "cnstream_music_resolve", description = "Resolve a song: stream URL, proxied play URL and direct download link (netease only). Input: platform, id, name?")]
    async fn music_resolve(&self, Parameters(p): Parameters<crate::extra::MusicResolve>) -> Result<CallToolResult, rmcp::ErrorData> {
        tool_result(crate::extra::music_resolve(AxumState(self.state.clone()), axum::http::HeaderMap::new(), axum::Json(p)).await).await
    }
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
pub struct PlatformSong { pub platform: String, pub id: String }
#[derive(serde::Deserialize, schemars::JsonSchema)]
pub struct LimitParam { #[serde(default = "default_limit")] pub limit: usize }
fn default_limit() -> usize { 12 }
#[derive(serde::Deserialize, schemars::JsonSchema)]
pub struct MatchQuery { pub title: String, #[serde(default)] pub year: Option<String> }
#[derive(serde::Deserialize, schemars::JsonSchema)]
pub struct LyricsQuery { pub name: String, #[serde(default)] pub artists: Option<String> }
#[derive(serde::Deserialize, schemars::JsonSchema)]
pub struct CoverQuery { pub album: String, #[serde(default)] pub artist: Option<String> }

#[tool_handler(name = "cnstream", version = "0.1.2", instructions = "CNStream local media server. Tools mirror the REST API and return JSON plus proxy URLs; media itself is served over HTTP.")]
impl ServerHandler for CnstreamMcp {}

/// Build the Streamable HTTP service mounted at /mcp.
pub fn service(state: Arc<AppState>) -> StreamableHttpService<CnstreamMcp, LocalSessionManager> {
    let config = StreamableHttpServerConfig::default().with_sse_keep_alive(Some(Duration::from_secs(15)));
    StreamableHttpService::new(move || Ok(CnstreamMcp { state: state.clone() }), Arc::new(LocalSessionManager::default()), config)
}
