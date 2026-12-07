//! Music platforms: search, playlists, structured resolution, lyrics and cover art.
//!
//! Fixlist §S-6 turned the hard-coded tuple list into providers that declare capabilities and auth requirements.
//! Only public, login-free interfaces are used. When a platform stops exposing a login-free direct link the
//! resolver returns a machine-readable reason (`platform_requires_login`, `interface_removed`, ...) instead of
//! pretending it works.

use serde_json::Value;

use super::shared::*;

/// Machine-readable failure reasons (also carried in the HTTP problem body).
pub const REASON_LOGIN: &str = "platform_requires_login";
/// The endpoint itself is gone (e.g. the old QQ playlist endpoint).
pub const REASON_REMOVED: &str = "interface_removed";
/// The platform answered, but no playable audio came back (paid / restricted track).
pub const REASON_NOT_PLAYABLE: &str = "track_not_playable";
/// Transport or parsing problem.
pub const REASON_UPSTREAM: &str = "upstream_error";

/// Identifiable User-Agent for LRCLIB / MusicBrainz (both require one).
const APP_UA: &str = "cnstream/0.1 (+https://github.com/dolacmeo/cnstream)";

/// A music provider (platform).
#[derive(Debug, Clone)]
pub struct Provider {
    /// Stable id used in URLs.
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// What currently works / what is missing.
    pub note: &'static str,
    /// Capabilities this crate implements: search / playlist / resolve / lyrics / cover.
    pub capabilities: &'static [&'static str],
    /// Auth required for search: none / api_key / user_cookie.
    pub auth_search: &'static str,
    /// Auth required for playlists.
    pub auth_playlist: &'static str,
    /// Auth required to resolve a playable URL.
    pub auth_resolve: &'static str,
}

/// Providers and their declared capabilities.
pub const PLATFORMS: &[Provider] = &[
    Provider {
        id: "netease",
        name: "网易云音乐",
        note: "搜索、歌单、歌词可用；外链直链返回 404 页面（登录态下发）",
        capabilities: &["search", "playlist", "lyrics", "cover"],
        auth_search: "none",
        auth_playlist: "none",
        auth_resolve: "user_cookie",
    },
    Provider {
        id: "qq",
        name: "QQ 音乐",
        note: "搜索与歌单（musicu 接口）可用；直链需要登录后的 vkey 签名",
        capabilities: &["search", "playlist", "lyrics", "cover"],
        auth_search: "none",
        auth_playlist: "none",
        auth_resolve: "user_cookie",
    },
    Provider {
        id: "kugou",
        name: "酷狗音乐",
        note: "搜索可用（走 http）；播放数据接口返回 Bad key（需要平台签名）",
        capabilities: &["search", "lyrics", "cover"],
        auth_search: "none",
        auth_playlist: "none",
        auth_resolve: "user_cookie",
    },
    Provider {
        id: "kuwo",
        name: "酷我音乐",
        note: "搜索与免登录直链可用（antiserver）；直链短期有效，付费/受限曲目会被回源校验拦下；不缓存音频",
        capabilities: &["search", "resolve", "lyrics", "cover"],
        auth_search: "none",
        auth_playlist: "none",
        auth_resolve: "none",
    },
    Provider {
        id: "archive",
        name: "Internet Archive",
        note: "公版 / CC 音频，免费无鉴权，可整曲播放；音质取决于条目本身",
        capabilities: &["search", "resolve"],
        auth_search: "none",
        auth_playlist: "none",
        auth_resolve: "none",
    },
    Provider {
        id: "openverse",
        name: "Openverse（CC 音频聚合）",
        note: "CC 授权音频聚合（含 Freesound 等），免费无鉴权；许可随响应返回",
        capabilities: &["search", "resolve"],
        auth_search: "none",
        auth_playlist: "none",
        auth_resolve: "none",
    },
    Provider {
        id: "itunes",
        name: "Apple iTunes 曲库",
        note: "仅 30 秒试听（苹果条款限定为推广用途，不做下载）；免费无鉴权",
        capabilities: &["search", "resolve"],
        auth_search: "none",
        auth_playlist: "none",
        auth_resolve: "none",
    },
];

/// A song.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Song {
    pub platform: &'static str,
    pub id: String,
    pub name: String,
    pub artists: String,
    pub album: String,
    pub duration_s: Option<u64>,
    /// Licence of the audio / lyrics when the provider declares it (CC sources).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
}

/// Structured resolution result.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Resolved {
    /// Playable URL.
    pub url: String,
    /// Protocol: mp3 / aac / hls.
    pub protocol: &'static str,
    /// Headers the player must send (浏览器自然发送的头，口径 A).
    pub headers: Vec<(String, String)>,
    /// When the URL expires (ISO 8601) when the platform declares it.
    pub expires_at: Option<String>,
    /// Quality label / bitrate when known.
    pub quality: Option<String>,
    /// Bitrate in kbps when known.
    pub bitrate: Option<u32>,
    /// False for preview-only sources (iTunes 30 s clips): the API then omits `download_url`.
    pub download_allowed: bool,
}

/// Why a resolution failed.
#[derive(Debug, Clone)]
pub enum MusicError {
    /// The platform exposes no login-free direct link, or the endpoint was removed.
    Unavailable { reason: &'static str, message: String },
    /// Transport / parsing error.
    Other(String),
}

impl MusicError {
    /// Machine-readable reason (`platform_requires_login` / `interface_removed` / `track_not_playable` / `upstream_error`).
    pub fn reason(&self) -> &'static str {
        match self { MusicError::Unavailable { reason, .. } => reason, MusicError::Other(_) => REASON_UPSTREAM }
    }
    /// Human-readable message.
    pub fn message(&self) -> &str {
        match self { MusicError::Unavailable { message, .. } => message, MusicError::Other(m) => m }
    }
    /// Build an "unavailable" failure with a reason.
    pub fn unavailable(reason: &'static str, message: impl Into<String>) -> Self {
        MusicError::Unavailable { reason, message: message.into() }
    }
}

fn kw(q: &str) -> String { percent_encoding::utf8_percent_encode(q, percent_encoding::NON_ALPHANUMERIC).to_string() }

/// Kuwo/QQ sometimes answer HTML entities inside names (`晴天&nbsp;(KTV版)`); decode the handful that show up.
fn unescape(text: &str) -> String {
    text.replace("&nbsp;", " ").replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'")
}

/// Parse the pseudo-JSON answered by search.kuwo.cn (`abslist:[{MUSICRID:'…', SONGNAME:'…'}]`).
fn parse_kuwo(text: &str) -> Vec<Song> {
    // Kuwo answers a Python-literal-like document: quoted keys ('MUSICRID':'MUSIC_123') and single-quoted values.
    static FIELD: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| regex::Regex::new(r"(MUSICRID|SONGNAME|ARTIST|ALBUM|DURATION)'?:'?([^',}\]]+)'?").unwrap());
    let mut out = Vec::new();
    for block in text.split('{').skip(1) {
        if !block.contains("MUSICRID") { continue; }
        let mut id = String::new(); let mut name = String::new(); let mut artists = String::new(); let mut album = String::new(); let mut duration = None;
        for cap in FIELD.captures_iter(block) {
            let key = cap.get(1).map(|m| m.as_str()).unwrap_or_default();
            let val = cap.get(2).map(|m| m.as_str().trim()).unwrap_or_default().to_string();
            match key {
                "MUSICRID" => id = val.trim_start_matches("MUSIC_").to_string(),
                "SONGNAME" => name = val,
                "ARTIST" => artists = val,
                "ALBUM" => album = val,
                "DURATION" => duration = val.parse().ok(),
                _ => {}
            }
        }
        if id.is_empty() || name.is_empty() { continue; }
        out.push(Song { platform: "kuwo", id, name: unescape(&name), artists: unescape(&artists), album: unescape(&album), duration_s: duration, license: None });
    }
    out
}

/// Search songs.
pub async fn search(c: &reqwest::Client, platform: &str, q: &str, limit: u32) -> Result<Vec<Song>, String> {
    let keyword = kw(q);
    match platform {
        "netease" => {
            let v = get_json(c, &format!("https://music.163.com/api/search/get/web?s={keyword}&type=1&offset=0&limit={limit}"), "https://music.163.com/", false).await?;
            Ok(v["result"]["songs"].as_array().map(|a| a.iter().filter_map(|s| Some(Song { platform: "netease", id: s["id"].as_i64()?.to_string(), name: s["name"].as_str()?.to_string(), artists: s["artists"].as_array().map(|x| x.iter().filter_map(|a| a["name"].as_str()).collect::<Vec<_>>().join(",")).unwrap_or_default(), album: s["album"]["name"].as_str().unwrap_or("").to_string(), duration_s: s["duration"].as_u64().map(|d| d / 1000), license: None })).collect()).unwrap_or_default())
        }
        "qq" => {
            let v = get_json(c, &format!("https://c.y.qq.com/soso/fcgi-bin/client_search_cp?w={keyword}&format=json&n={limit}&p=1"), "https://y.qq.com/", false).await?;
            Ok(v["data"]["song"]["list"].as_array().map(|a| a.iter().filter_map(|s| Some(Song { platform: "qq", id: s["songmid"].as_str()?.to_string(), name: s["songname"].as_str()?.to_string(), artists: s["singer"].as_array().map(|x| x.iter().filter_map(|a| a["name"].as_str()).collect::<Vec<_>>().join(",")).unwrap_or_default(), album: s["albumname"].as_str().unwrap_or("").to_string(), duration_s: s["interval"].as_u64(), license: None })).collect()).unwrap_or_default())
        }
        "kugou" => {
            let v = get_json(c, &format!("http://mobilecdn.kugou.com/api/v3/search/song?format=json&keyword={keyword}&page=1&pagesize={limit}"), "", true).await?;
            Ok(v["data"]["info"].as_array().map(|a| a.iter().filter_map(|s| Some(Song { platform: "kugou", id: s["hash"].as_str()?.to_string(), name: s["songname"].as_str()?.to_string(), artists: s["singername"].as_str().unwrap_or("").to_string(), album: s["album_name"].as_str().unwrap_or("").to_string(), duration_s: s["duration"].as_u64(), license: None })).collect()).unwrap_or_default())
        }
        "kuwo" => {
            let (status, text) = get_text(c, &format!("http://search.kuwo.cn/r.s?all={keyword}&ft=music&itemset=web_2013&client=kt&pn=0&rn={limit}&rformat=json&encoding=utf8"), "http://www.kuwo.cn/", false).await?;
            if status != 200 { return Err(format!("http_{status}")); }
            Ok(parse_kuwo(&text).into_iter().take(limit as usize).collect())
        }
        "archive" => {
            let url = format!("https://archive.org/advancedsearch.php?q={}&fl%5B%5D=identifier&fl%5B%5D=title&fl%5B%5D=creator&rows={limit}&output=json", kw(&format!("{q} AND mediatype:audio")));
            let v = get_json(c, &url, "https://archive.org/", false).await?;
            Ok(v["response"]["docs"].as_array().map(|a| a.iter().filter_map(|d| Some(Song {
                platform: "archive",
                id: d["identifier"].as_str()?.to_string(),
                name: unescape(d["title"].as_str().unwrap_or("")),
                artists: d["creator"].as_str().map(unescape).unwrap_or_default(),
                album: "Internet Archive".to_string(),
                duration_s: None,
                license: Some("条目自带许可（公版 / CC，详见条目页）".into()),
            })).collect()).unwrap_or_default())
        }
        "openverse" => {
            let v = get_json(c, &format!("https://api.openverse.org/v1/audio/?q={}&page_size={}", kw(q), limit.min(20)), "https://api.openverse.org/", false).await?;
            Ok(v["results"].as_array().map(|a| a.iter().filter_map(|d| Some(Song {
                platform: "openverse",
                id: d["id"].as_str()?.to_string(),
                name: unescape(d["title"].as_str().unwrap_or("")),
                artists: d["creator"].as_str().map(unescape).unwrap_or_default(),
                album: d["audio_set"]["title"].as_str().unwrap_or("").to_string(),
                duration_s: d["duration"].as_u64().map(|ms| ms / 1000),
                license: d["license"].as_str().map(|l| format!("CC {l} ({})", d["license_version"].as_str().unwrap_or("-"))),
            })).collect()).unwrap_or_default())
        }
        "itunes" => {
            // Apple's Search API needs no key; only 30-second previews are exposed (terms: promotional use).
            let v = get_json(c, &format!("https://itunes.apple.com/search?term={}&entity=song&limit={}&country=us", kw(q), limit.min(50)), "", false).await?;
            Ok(v["results"].as_array().map(|a| a.iter().filter_map(|s| Some(Song {
                platform: "itunes",
                id: s["trackId"].as_i64()?.to_string(),
                name: unescape(s["trackName"].as_str()?),
                artists: unescape(s["artistName"].as_str().unwrap_or("")),
                album: unescape(s["collectionName"].as_str().unwrap_or("")),
                duration_s: s["trackTimeMillis"].as_u64().map(|ms| ms / 1000),
                license: Some("仅 30 秒试听（Apple 条款：推广用途）".into()),
            })).collect()).unwrap_or_default())
        }
        other => Err(format!("music platform {other} is not supported")),
    }
}

/// Pick the first audio file of an Internet Archive item: (download URL, protocol).
pub fn archive_file(id: &str, files: &Value) -> Option<(String, &'static str)> {
    for f in files.as_array()? {
        let name = f["name"].as_str()?;
        let format = f["format"].as_str().unwrap_or("").to_ascii_lowercase();
        let proto = if name.ends_with(".mp3") || format == "mp3" { "mp3" }
            else if name.ends_with(".ogg") || format.contains("ogg") { "ogg" }
            else if name.ends_with(".flac") || format == "flac" { "mp3" }
            else { continue };
        return Some((format!("https://archive.org/download/{id}/{}", name.trim_start_matches('/')), proto));
    }
    None
}

/// Playlist tracks.

pub async fn playlist(c: &reqwest::Client, platform: &str, id: &str) -> Result<Value, String> {
    match platform {
        "netease" => {
            let v = get_json(c, &format!("https://music.163.com/api/v6/playlist/detail?id={id}"), "https://music.163.com/", false).await?;
            let pl = &v["playlist"];
            Ok(serde_json::json!({ "id": pl["id"], "name": pl["name"], "track_count": pl["trackCount"], "cover": pl["coverImgUrl"], "tracks": pl["tracks"].as_array().map(|a| a.iter().take(100).map(|t| serde_json::json!({ "id": t["id"], "name": t["name"], "artists": t["ar"].as_array().map(|x| x.iter().filter_map(|s| s["name"].as_str()).collect::<Vec<_>>().join(",")) })).collect::<Vec<_>>()).unwrap_or_default() }))
        }
        "qq" => {
            // The old c.y.qq.com/qzone endpoint now answers 404 for every disstid; musicu is the replacement.
            // music.srfDissInfo.DissInfo / CgiGetDiss is the shape the public web client uses today
            // (aiDissInfo/uniform_get_Dissinfo answers code 10006 for anonymous callers).
            let disstid: serde_json::Value = id.parse::<i64>().map(|n| serde_json::json!(n)).unwrap_or_else(|_| serde_json::json!(id));
            let body = serde_json::json!({
                "comm": { "ct": 24, "cv": 0 },
                "req": { "module": "music.srfDissInfo.DissInfo", "method": "CgiGetDiss",
                    "param": { "disstid": disstid, "dirid": 0, "tag": 1, "song_begin": 0, "song_num": 100 } }
            });
            let v = post_json(c, "https://u.y.qq.com/cgi-bin/musicu.fcg", "https://y.qq.com/", body).await
                .map_err(|e| if e == "http_404" { format!("{}: the musicu playlist endpoint answered 404", REASON_REMOVED) } else { e })?;
            let data = &v["req"]["data"];
            let di = &data["dirinfo"];
            Ok(serde_json::json!({
                "id": di["id"], "name": di["title"], "track_count": di["songnum"], "cover": di["picurl"],
                "tracks": data["songlist"].as_array().map(|a| a.iter().take(100).map(|t| serde_json::json!({ "id": t["mid"], "name": t["name"], "artists": t["singer"].as_array().map(|x| x.iter().filter_map(|s| s["name"].as_str()).collect::<Vec<_>>().join(",")) })).collect::<Vec<_>>()).unwrap_or_default()
            }))
        }
        other => Err(format!("playlists are not available for {other}")),
    }
}

/// Verify that a resolved URL actually serves audio (Kuwo answers a URL even for missing tracks).
async fn serves_audio(c: &reqwest::Client, url: &str) -> bool {
    let Ok(r) = c.get(url).header("Range", "bytes=0-0").header("User-Agent", UA).send().await else { return false };
    if !(r.status().is_success() || r.status().as_u16() == 206) { return false; }
    let content_type = r.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or_default().to_ascii_lowercase();
    let length = r.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    (content_type.starts_with("audio/") || content_type.starts_with("application/octet-stream")) && length > 0
}

/// Resolve a song to a structured result (fixlist §S-6).
pub async fn resolve_detail(c: &reqwest::Client, platform: &str, id: &str) -> Result<Resolved, MusicError> {
    if id.trim().is_empty() {
        return Err(MusicError::unavailable(REASON_NOT_PLAYABLE, "empty song id"));
    }
    match platform {
        "netease" => {
            let r = c.get(format!("https://music.163.com/song/media/outer/url?id={id}")).header("Referer", "https://music.163.com/").header("User-Agent", UA).send().await.map_err(|e| MusicError::Other(e.to_string()))?;
            let status = r.status();
            let content_type = r.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or_default().to_lowercase();
            let location = r.headers().get("location").and_then(|v| v.to_str().ok()).map(str::to_string);
            match location.filter(|l| !l.is_empty() && !l.contains("/404")) {
                Some(url) if !content_type.contains("text/html") => Ok(Resolved { url, protocol: "mp3", headers: vec![("Referer".into(), "https://music.163.com/".into())], expires_at: None, quality: None, bitrate: None, download_allowed: true }),
                _ => Err(MusicError::unavailable(REASON_LOGIN, format!("网易云外链已改为登录态下发（HTTP {}，Content-Type {}），按 compliance 红线 4 不实现", status.as_u16(), if content_type.is_empty() { "unknown" } else { &content_type }))),
            }
        }
        "qq" => Err(MusicError::unavailable(REASON_LOGIN, "QQ 音乐直链需要登录后的 vkey 签名（匿名请求恒返回 code=104003 且 vkey 为空），按 compliance 红线 4 不实现")),
        "kugou" => Err(MusicError::unavailable(REASON_LOGIN, "酷狗播放数据接口返回 Bad key / 30020（需要平台下发签名），按 compliance 红线 4 不实现")),
        "kuwo" => {
            let (status, text) = get_text(c, &format!("http://antiserver.kuwo.cn/anti.s?type=convert_url&rid={id}&format=mp3&response=url"), "http://www.kuwo.cn/", false).await.map_err(MusicError::Other)?;
            let url = text.trim().to_string();
            if status != 200 || !url.starts_with("http") {
                return Err(MusicError::unavailable(REASON_NOT_PLAYABLE, format!("酷我未返回可播放地址（HTTP {status}）")));
            }
            // The converter answers a URL even for missing / paid tracks; only report what really serves audio.
            if !serves_audio(c, &url).await {
                return Err(MusicError::unavailable(REASON_NOT_PLAYABLE, "酷我返回的地址没有音频响应（可能为付费 / 受限曲目）"));
            }
            Ok(Resolved { url, protocol: "mp3", headers: Vec::new(), expires_at: None, quality: Some("mp3".into()), bitrate: None, download_allowed: true })
        }
        "archive" => {
            let v = get_json(c, &format!("https://archive.org/metadata/{id}"), "https://archive.org/", false).await.map_err(MusicError::Other)?;
            match archive_file(id, &v["files"]) {
                Some((url, protocol)) => Ok(Resolved { url, protocol, headers: Vec::new(), expires_at: None, quality: None, bitrate: None, download_allowed: true }),
                None => Err(MusicError::unavailable(REASON_NOT_PLAYABLE, "该 Internet Archive 条目没有可直接播放的音频文件")),
            }
        }
        "openverse" => {
            let v = get_json(c, &format!("https://api.openverse.org/v1/audio/{id}/"), "https://api.openverse.org/", false).await.map_err(MusicError::Other)?;
            let url = v["url"].as_str().ok_or_else(|| MusicError::unavailable(REASON_NOT_PLAYABLE, "Openverse 未返回音频地址"))?;
            let filetype = v["filetype"].as_str().unwrap_or("mp3").to_ascii_lowercase();
            let protocol: &'static str = if filetype.contains("ogg") { "ogg" } else { "mp3" };
            Ok(Resolved { url: url.to_string(), protocol, headers: Vec::new(), expires_at: None, quality: v["license"].as_str().map(|l| format!("CC {l}")), bitrate: v["bit_rate"].as_u64().map(|b| (b / 1000) as u32), download_allowed: true })
        }
        "itunes" => {
            let v = get_json(c, &format!("https://itunes.apple.com/lookup?id={id}&entity=song&country=us"), "", false).await.map_err(MusicError::Other)?;
            let url = v["results"][0]["previewUrl"].as_str().ok_or_else(|| MusicError::unavailable(REASON_NOT_PLAYABLE, "iTunes 未返回试听地址（可能为地区限制曲目）"))?;
            Ok(Resolved { url: url.to_string(), protocol: "aac", headers: Vec::new(), expires_at: None, quality: Some("30s preview".into()), bitrate: None, download_allowed: false })
        }
        other => Err(MusicError::Other(format!("music platform {other} is not supported"))),
    }
}

/// Compatibility wrapper: the plain URL, or the message of the failure.
pub async fn resolve(c: &reqwest::Client, platform: &str, id: &str) -> Result<String, String> {
    resolve_detail(c, platform, id).await.map(|r| r.url).map_err(|e| e.message().to_string())
}

/// Lyrics from LRCLIB through the single-track endpoint (`/api/get`, ~13 KB) instead of `/api/search` (~190 KB).
///
/// LRCLIB asks for an identifiable User-Agent; the caller's browser UA is overridden here on purpose.
pub async fn lyrics(c: &reqwest::Client, track: &str, artists: &str, duration_s: Option<u64>) -> Result<Option<Value>, String> {
    let mut url = format!("https://lrclib.net/api/get?track_name={}&artist_name={}", kw(track), kw(artists));
    if let Some(d) = duration_s { url.push_str(&format!("&duration={d}")); }
    let r = c.get(&url).header("User-Agent", APP_UA).header("Lrclib-Client", APP_UA).send().await.map_err(|e| e.to_string())?;
    let status = r.status();
    let text = r.text().await.map_err(|e| e.to_string())?;
    if status.as_u16() == 404 { return Ok(None); }
    if !status.is_success() { return Err(format!("http_{}", status.as_u16())); }
    let doc = parse_lenient(&text)?;
    if doc.get("trackName").is_none() { return Ok(None); }
    Ok(Some(serde_json::json!({
        "id": doc["id"], "track": doc["trackName"], "artist": doc["artistName"], "album": doc["albumName"],
        "duration_s": doc["duration"], "instrumental": doc["instrumental"],
        "plain": doc["plainLyrics"], "synced": doc["syncedLyrics"],
        "source": "lrclib.net",
        "license": "歌词数据许可未由服务方明示；使用前请自行确认",
    })))
}

/// Lyrics from Kuwo's public mobile endpoint (`songinfoandlrc`), verified 2026-12-07.
///
/// The legacy `newlyric.kuwo.cn/newlyric.lrc` endpoint answers `TP=DENY REQUEST`, so only this route is used.
pub async fn lyrics_kuwo(c: &reqwest::Client, id: &str) -> Result<Option<Value>, String> {
    // The endpoint intermittently answers {data:null, status:301} ("音乐查询失败"); one retry smooths that over.
    let mut v = get_json(c, &format!("https://m.kuwo.cn/newh5/singles/songinfoandlrc?musicId={id}"), "https://m.kuwo.cn/", true).await?;
    if v["data"]["lrclist"].as_array().is_none_or(|a| a.is_empty()) {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        v = get_json(c, &format!("https://m.kuwo.cn/newh5/singles/songinfoandlrc?musicId={id}"), "https://m.kuwo.cn/", true).await?;
    }
    let lines = v["data"]["lrclist"].as_array().cloned().unwrap_or_default();
    if lines.is_empty() { return Ok(None); }
    let parsed: Vec<Value> = lines.iter().filter_map(|l| {
        let time = l["time"].as_str().and_then(|t| t.parse::<f64>().ok())?;
        let time = (time * 100.0).round() / 100.0;
        let text = l["lineLyric"].as_str().unwrap_or("").to_string();
        Some(serde_json::json!({ "time_s": time, "text": text }))
    }).collect();
    let lrc = lrc_document(&parsed);
    Ok(Some(serde_json::json!({
        "id": id, "lines": parsed, "lrc": lrc,
        "source": "m.kuwo.cn/newh5/singles/songinfoandlrc",
        "license": "歌词版权归权利人，仅作展示",
    })))
}

/// Render [mm:ss.cc] lines for clients that only understand LRC.
pub fn lrc_document(lines: &[Value]) -> String {
    lines.iter().map(|l| {
        let secs = l["time_s"].as_f64().unwrap_or(0.0);
        format!("[{:02}:{:05.2}]{}", (secs / 60.0) as u64, secs % 60.0, l["text"].as_str().unwrap_or(""))
    }).collect::<Vec<_>>().join("\n")
}

/// MusicBrainz allows one request per second; hold a single slot so parallel callers queue up.
static MB_LAST: once_cell::sync::Lazy<tokio::sync::Mutex<Option<std::time::Instant>>> = once_cell::sync::Lazy::new(|| tokio::sync::Mutex::new(None));

async fn musicbrainz_throttle() {
    let mut guard = MB_LAST.lock().await;
    if let Some(last) = *guard {
        let elapsed = last.elapsed();
        if elapsed < std::time::Duration::from_secs(1) {
            tokio::time::sleep(std::time::Duration::from_secs(1) - elapsed).await;
        }
    }
    *guard = Some(std::time::Instant::now());
}

/// Cover art via MusicBrainz release-group search + Cover Art Archive (public, no auth).
///
/// The query uses `releasegroup:` (not `release:`): the latter is not a valid index field for release-groups and
/// makes the search answer 503, which used to break every cover lookup.
pub async fn cover(c: &reqwest::Client, artist: &str, album: &str) -> Result<Option<Value>, String> {
    musicbrainz_throttle().await;
    let query = format!("artist:\"{artist}\" AND releasegroup:\"{album}\"");
    let url = format!("https://musicbrainz.org/ws/2/release-group/?query={}&fmt=json&limit=1", kw(&query));
    let r = c.get(&url).header("User-Agent", APP_UA).send().await.map_err(|e| e.to_string())?;
    let status = r.status();
    let text = r.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() { return Err(format!("http_{}", status.as_u16())); }
    let v: Value = parse_lenient(&text)?;
    let Some(rg) = v["release-groups"].as_array().and_then(|a| a.first()) else { return Ok(None) };
    let Some(mbid) = rg["id"].as_str() else { return Ok(None) };
    let art = format!("https://coverartarchive.org/release-group/{mbid}/front-500");
    let r = c.get(&art).header("User-Agent", APP_UA).send().await.map_err(|e| e.to_string())?;
    if !r.status().is_success() { return Ok(None); }
    Ok(Some(serde_json::json!({
        "url": r.url().to_string(), "mbid": mbid, "title": rg["title"], "score": rg["score"],
        "source": "musicbrainz.org + coverartarchive.org",
        "license": "CAA 图片版权归艺术家/厂牌，使用前自行确认；仅可作展示，不可再分发",
    })))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kuwo_pseudo_json() {
        // search.kuwo.cn answers a Python-like literal: quoted keys, single-quoted values, `&nbsp;` entities.
        let text = "PARAM1:{'abslist':[{'MUSICRID':'MUSIC_51685512','SONGNAME':'晴天&nbsp;(KTV版)','ARTIST':'周杰伦','ALBUM':'','DURATION':'269'}]}";
        let songs = parse_kuwo(text);
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].id, "51685512");
        assert_eq!(songs[0].name, "晴天 (KTV版)");
        assert_eq!(songs[0].artists, "周杰伦");
        assert_eq!(songs[0].duration_s, Some(269));
    }

    #[test]
    fn empty_results_and_entities() {
        assert!(parse_kuwo("{'abslist':[]}").is_empty());
        assert_eq!(unescape("A&amp;B&#39;s&nbsp;C"), "A&B's C");
    }
}
    #[test]
    fn picks_first_playable_archive_file() {
        let files = serde_json::json!([
            { "name": "cover.jpg", "format": "JPEG" },
            { "name": "track01.flac", "format": "Flac" },
            { "name": "track01.mp3", "format": "MP3" }
        ]);
        let (url, proto) = archive_file("item/with space", &files).unwrap();
        assert_eq!(proto, "mp3");
        assert!(url.starts_with("https://archive.org/download/item/with space/"), "{url}");
        assert!(archive_file("x", &serde_json::json!([{ "name": "a.jpg", "format": "JPEG" }])).is_none());
    }
    #[test]
    fn lrc_lines_are_zero_padded() {
        let lines = vec![
            serde_json::json!({ "time_s": 1.7, "text": "a" }),
            serde_json::json!({ "time_s": 69.94, "text": "b" }),
        ];
        assert_eq!(lrc_document(&lines), "[00:01.70]a\n[01:09.94]b");
    }