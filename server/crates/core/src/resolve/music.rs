//! Music platforms: search, playlists and (where the platform allows it without login) a direct stream URL.

use serde_json::Value;

use super::shared::*;

/// A song.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Song { pub platform: &'static str, pub id: String, pub name: String, pub artists: String, pub album: String, pub duration_s: Option<u64> }

pub const PLATFORMS: &[(&str, &str, bool, &str)] = &[
    ("netease", "网易云音乐", false, "搜索与歌单可用；直链接口目前只跳转到 404 页（需要登录），暂不提供"),
    ("qq", "QQ 音乐", false, "搜索接口目前返回 500；歌单可查看；直链需要登录签名"),
    ("kugou", "酷狗音乐", false, "搜索可用；播放数据接口返回 30020（需要登录）"),
];

/// Search songs.
pub async fn search(c: &reqwest::Client, platform: &str, q: &str, limit: u32) -> Result<Vec<Song>, String> {
    let kw = percent_encoding::utf8_percent_encode(q, percent_encoding::NON_ALPHANUMERIC).to_string();
    match platform {
        "netease" => {
            let v = get_json(c, &format!("https://music.163.com/api/search/get/web?s={kw}&type=1&offset=0&limit={limit}"), "https://music.163.com/", false).await?;
            Ok(v["result"]["songs"].as_array().map(|a| a.iter().filter_map(|s| Some(Song { platform: "netease", id: s["id"].as_i64()?.to_string(), name: s["name"].as_str()?.to_string(), artists: s["artists"].as_array().map(|x| x.iter().filter_map(|a| a["name"].as_str()).collect::<Vec<_>>().join(",")).unwrap_or_default(), album: s["album"]["name"].as_str().unwrap_or("").to_string(), duration_s: s["duration"].as_u64().map(|d| d / 1000) })).collect()).unwrap_or_default())
        }
        "qq" => {
            let v = get_json(c, &format!("https://c.y.qq.com/soso/fcgi-bin/client_search_cp?w={kw}&format=json&n={limit}&p=1"), "https://y.qq.com/", false).await?;
            Ok(v["data"]["song"]["list"].as_array().map(|a| a.iter().filter_map(|s| Some(Song { platform: "qq", id: s["songmid"].as_str()?.to_string(), name: s["songname"].as_str()?.to_string(), artists: s["singer"].as_array().map(|x| x.iter().filter_map(|a| a["name"].as_str()).collect::<Vec<_>>().join(",")).unwrap_or_default(), album: s["albumname"].as_str().unwrap_or("").to_string(), duration_s: s["interval"].as_u64() })).collect()).unwrap_or_default())
        }
        "kugou" => {
            let v = get_json(c, &format!("http://mobilecdn.kugou.com/api/v3/search/song?format=json&keyword={kw}&page=1&pagesize={limit}"), "", true).await?;
            Ok(v["data"]["info"].as_array().map(|a| a.iter().filter_map(|s| Some(Song { platform: "kugou", id: s["hash"].as_str()?.to_string(), name: s["songname"].as_str()?.to_string(), artists: s["singername"].as_str().unwrap_or("").to_string(), album: s["album_name"].as_str().unwrap_or("").to_string(), duration_s: s["duration"].as_u64() })).collect()).unwrap_or_default())
        }
        other => Err(format!("music platform {other} is not supported")),
    }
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
            let v = get_json(c, &format!("https://c.y.qq.com/qzone/fcg-bin/fcg_ucc_getcdinf_byid_cp.fcg?type=1&json=1&utf8=1&onlysong=0&disstid={id}"), "https://y.qq.com/", false).await?;
            let cd = &v["cdlist"][0];
            Ok(serde_json::json!({ "id": cd["dissid"], "name": cd["dissname"], "track_count": cd["total_song_num"], "cover": cd["logo"], "tracks": cd["songlist"].as_array().map(|a| a.iter().take(100).map(|t| serde_json::json!({ "id": t["songid"], "mid": t["songmid"], "name": t["songname"], "artists": t["singer"].as_array().map(|x| x.iter().filter_map(|s| s["name"].as_str()).collect::<Vec<_>>().join(",")) })).collect::<Vec<_>>()).unwrap_or_default() }))
        }
        other => Err(format!("playlists are not available for {other}")),
    }
}

/// Resolve a song to a direct URL. Only netease exposes a login-free outer URL; others report why they cannot.
pub async fn resolve(c: &reqwest::Client, platform: &str, id: &str) -> Result<String, String> {
    match platform {
        "netease" => {
            let r = c.get(format!("https://music.163.com/song/media/outer/url?id={id}")).header("Referer", "https://music.163.com/").header("User-Agent", UA).send().await.map_err(|e| e.to_string())?;
            match r.headers().get("location").and_then(|l| l.to_str().ok()) { Some(loc) if !loc.is_empty() => Ok(loc.to_string()), _ => Err("no stream: the track is VIP-only or unavailable".into()) }
        }
        "qq" => Err("QQ 音乐直链需要登录后的 vkey 签名，不提供".into()),
        "kugou" => Err("酷狗直链需要签名，不提供".into()),
        other => Err(format!("music platform {other} is not supported")),
    }
}
