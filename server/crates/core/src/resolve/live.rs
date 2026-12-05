//! Network live platforms: list rooms and resolve a room to a playable URL. Public, login-free APIs only.

use serde_json::{json, Value};

use super::shared::*;

/// Platform metadata.
pub struct Platform { pub id: &'static str, pub name: &'static str, pub note: &'static str }

/// Supported platforms. kugou / showself / migu need client-side signing beyond a plain request and are not implemented.
pub const PLATFORMS: &[Platform] = &[
    Platform { id: "bilibili", name: "哔哩哔哩直播", note: "" },
    Platform { id: "huya", name: "虎牙直播", note: "" },
    Platform { id: "douyu", name: "斗鱼直播", note: "" },
    Platform { id: "kuaishou", name: "快手直播", note: "" },
    Platform { id: "cc", name: "网易CC直播", note: "" },
    Platform { id: "yy", name: "YY直播", note: "" },
    Platform { id: "laifeng", name: "来疯直播", note: "" },
    Platform { id: "inke", name: "映客直播", note: "" },
    Platform { id: "acfun", name: "AcFun直播", note: "访客票据（公开接口）" },
    Platform { id: "douyin", name: "抖音直播", note: "接口可能要求浏览器 cookie，成功率不稳定" },
    Platform { id: "kugou", name: "酷狗直播", note: "未实现" },
    Platform { id: "showself", name: "秀色直播", note: "未实现（需要 md5 签名）" },
    Platform { id: "migu", name: "咪咕体育", note: "未实现（需要 ddCalcu 签名）" },
];

/// A listed room.
#[derive(Debug, Clone)]
pub struct Room { pub id: String, pub title: String, pub anchor: String, pub extra: Value }

/// A resolved stream.
#[derive(Debug, Clone)]
pub struct Stream { pub url: String, pub protocol: &'static str, pub title: String, pub anchor: String }

pub fn platform(id: &str) -> Option<&'static Platform> { PLATFORMS.iter().find(|p| p.id == id) }

/// List live rooms of a platform.
pub async fn list(c: &reqwest::Client, id: &str) -> Result<Vec<Room>, String> {
    match id {
        "bilibili" => {
            let v = get_json(c, "https://api.live.bilibili.com/room/v1/area/getRoomList?platform=web&parent_area_id=1&cate_id=0&area_id=0&sort_type=online&page=1&page_size=30", "https://live.bilibili.com/", false).await?;
            Ok(v["data"].as_array().map(|a| a.iter().filter_map(|r| Some(Room { id: r["roomid"].as_i64()?.to_string(), title: r["title"].as_str()?.to_string(), anchor: r["uname"].as_str().unwrap_or("").to_string(), extra: r.clone() })).collect()).unwrap_or_default())
        }
        "huya" => {
            let v = get_json(c, "https://www.huya.com/cache.php?m=LiveList&do=getLiveListByPage&gameId=1&tagAll=0&page=1", "https://www.huya.com/", false).await?;
            Ok(v["data"]["datas"].as_array().map(|a| a.iter().filter_map(|r| Some(Room { id: r["profileRoom"].as_str()?.to_string(), title: r["introduction"].as_str()?.to_string(), anchor: r["nick"].as_str().unwrap_or("").to_string(), extra: r.clone() })).collect()).unwrap_or_default())
        }
        "douyu" => {
            let v = get_json(c, "https://www.douyu.com/gapi/rkc/directory/2_1/1", "https://www.douyu.com/", false).await?;
            Ok(v["data"]["rl"].as_array().map(|a| a.iter().filter_map(|r| Some(Room { id: r["rid"].as_i64()?.to_string(), title: r["rn"].as_str()?.to_string(), anchor: r["nn"].as_str().unwrap_or("").to_string(), extra: r.clone() })).collect()).unwrap_or_default())
        }
        "kuaishou" => {
            let v = get_json(c, "https://live.kuaishou.com/live_api/liveroom/recommend?page=1", "https://live.kuaishou.com/", false).await?;
            Ok(v["data"]["list"].as_array().map(|a| a.iter().filter_map(|r| Some(Room { id: r["id"].as_str()?.to_string(), title: r["caption"].as_str().unwrap_or("").to_string(), anchor: r["user"]["user_name"].as_str().unwrap_or("").to_string(), extra: r.clone() })).collect()).unwrap_or_default())
        }
        "cc" => {
            let v = get_json(c, "https://cc.163.com/api/category/live/?format=json&start=0&size=30", "https://cc.163.com/", false).await?;
            Ok(v["lives"].as_array().map(|a| a.iter().filter_map(|r| Some(Room { id: r["ccid"].as_i64()?.to_string(), title: r["title"].as_str().unwrap_or("").to_string(), anchor: r["nickname"].as_str().unwrap_or("").to_string(), extra: r.clone() })).collect()).unwrap_or_default())
        }
        "yy" => {
            let v = get_json(c, "https://www.yy.com/apiSearch/doSearch.json?q=%E7%83%AD%E9%97%A8&t=120&n=1&s=0", "https://www.yy.com/", false).await?;
            Ok(v["data"]["searchResult"]["response"]["120"]["docs"].as_array().map(|a| a.iter().filter(|r| r["liveOn"].as_bool().unwrap_or(false)).filter_map(|r| Some(Room { id: r["ssid"].as_i64()?.to_string(), title: r["title"].as_str().unwrap_or("").to_string(), anchor: r["nick"].as_str().unwrap_or("").to_string(), extra: r.clone() })).collect()).unwrap_or_default())
        }
        "laifeng" => {
            let info = "{\"clientInfo\":{\"appName\":\"laifengPc\",\"appVersion\":\"1.0.0\",\"appKey\":\"24679788\",\"appId\":1000}}";
            let url = format!("https://yapi.laifeng.com/lftop/mtop.youku.laifeng.rec.pc.attention.get/2.0/?page=1&pageSize=6&filter=5&appKey=24679788&info={}", percent_encoding::utf8_percent_encode(info, percent_encoding::NON_ALPHANUMERIC));
            let v = get_json(c, &url, "https://www.laifeng.com/", false).await?;
            Ok(v["data"]["itemList"].as_array().map(|a| a.iter().filter(|r| r["isLiving"].as_bool().unwrap_or(false)).filter_map(|r| Some(Room { id: r["roomId"].as_i64()?.to_string(), title: r["title"].as_str().unwrap_or("").to_string(), anchor: r["nickname"].as_str().unwrap_or("").to_string(), extra: r.clone() })).collect()).unwrap_or_default())
        }
        "inke" => {
            let v = get_json(c, "https://webapi.busi.inke.cn/web/Live_hot_pc?page=1&count=10", "https://www.inke.cn/", true).await?;
            Ok(v["data"]["list"]["recommend"].as_array().map(|a| a.iter().filter_map(|r| Some(Room { id: r["uid"].as_str()?.to_string(), title: r["live_name"].as_str().unwrap_or("").to_string(), anchor: r["nick"].as_str().unwrap_or("").to_string(), extra: r.clone() })).collect()).unwrap_or_default())
        }
        "acfun" => {
            let v = get_json(c, "https://live.acfun.cn/api/channel/list?page=1&pageSize=30", "https://live.acfun.cn/", false).await?;
            Ok(v["channelListData"]["liveList"].as_array().map(|a| a.iter().filter_map(|r| Some(Room { id: r["authorId"].as_i64()?.to_string(), title: r["title"].as_str().unwrap_or("").to_string(), anchor: r["user"]["name"].as_str().unwrap_or("").to_string(), extra: r.clone() })).collect()).unwrap_or_default())
        }
        "douyin" => {
            let r = c.get("https://live.douyin.com/category/1").header("User-Agent", UA).send().await.map_err(|e| e.to_string())?;
            let html = r.text().await.map_err(|e| e.to_string())?;
            let re = regex::Regex::new(r"live\.douyin\.com/(\d{4,20})").unwrap();
            let mut ids = std::collections::HashSet::new();
            let rooms = re.captures_iter(&html).map(|m| m[1].to_string()).filter(|id| ids.insert(id.clone())).take(20).map(|id| Room { id, title: String::new(), anchor: String::new(), extra: Value::Null }).collect();
            Ok(rooms)
        }
        other => Err(format!("platform {other} is not supported")),
    }
}

/// Resolve a room to a playable URL.
pub async fn resolve(c: &reqwest::Client, id: &str, room: &str) -> Result<Stream, String> {
    let (url, protocol, title, anchor) = match id {
        "bilibili" => {
            let v = get_json(c, &format!("https://api.live.bilibili.com/xlive/web-room/v1/playUrl/playUrl?cid={room}&platform=web&qn=10000&https_url_req=1"), &format!("https://live.bilibili.com/{room}"), false).await?;
            let url = v["data"]["durl"][0]["url"].as_str().ok_or("no stream")?.to_string();
            let info = get_json(c, &format!("https://api.live.bilibili.com/room/v1/room/get_info?room_id={room}"), "https://live.bilibili.com/", false).await.unwrap_or(Value::Null);
            (url, "http-flv", s(&info, "data.title").unwrap_or("").to_string(), s(&info, "data.anchor_name").unwrap_or("").to_string())
        }
        "huya" => {
            let v = get_json(c, &format!("https://mp.huya.com/cache.php?m=Live&do=profileRoom&roomid={room}"), "https://m.huya.com/", true).await?;
            let b = &v["data"]["stream"]["baseSteamInfoList"][0];
            let base = b["sFlvUrl"].as_str().ok_or("no stream")?.trim_end_matches('/');
            (format!("{}/{}.flv?{}", base, b["sStreamName"].as_str().unwrap_or(""), b["sFlvAntiCode"].as_str().unwrap_or("")), "http-flv", s(&v, "data.profileInfo.introduction").unwrap_or("").to_string(), s(&v, "data.profileInfo.nick").unwrap_or("").to_string())
        }
        "douyu" => {
            let t13 = format!("{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
            let r = c.post(format!("https://playweb.douyucdn.cn/lapi/live/hlsH5Preview/{room}"))
                .header("Referer", "https://m.douyu.com/").header("User-Agent", MUA).header("rid", room).header("time", &t13).header("auth", md5_hex(&format!("{room}{t13}")))
                .body(format!("rid={room}&did=10000000000000000000000000001501")).send().await.map_err(|e| e.to_string())?;
            let v: Value = r.json().await.map_err(|e| e.to_string())?;
            (format!("https://hw-tct.douyucdn.cn/live/{}", v["data"]["rtmp_live"].as_str().ok_or("no stream")?), "hls", String::new(), String::new())
        }
        "kuaishou" => {
            let rooms = list(c, "kuaishou").await?;
            let r = rooms.iter().find(|r| r.id == room).ok_or("room not in the live list")?;
            let mut url = String::new();
            if let Some(arr) = r.extra["playUrls"].as_array() {
                for pu in arr {
                    if let Some(reps) = pu["adaptationSet"]["representation"].as_array() {
                        for rep in reps {
                            if let Some(u) = rep["url"].as_str() {
                                if u.ends_with(".m3u8") || u.ends_with(".flv") { url = u.to_string(); break; }
                            }
                        }
                    }
                    if !url.is_empty() { break; }
                }
            }
            let proto = if url.ends_with(".m3u8") { "hls" } else { "http-flv" };
            (url, proto, r.title.clone(), r.anchor.clone())
        }
        "cc" => {
            let v = get_json(c, &format!("https://vapi.cc.163.com/video_play_url/{room}"), "https://cc.163.com/", false).await?;
            let url = v["videourl"].as_str().or(v["bakvideourl"].as_str()).ok_or("no stream")?.to_string();
            let proto = if url.contains("m3u8") { "hls" } else { "http-flv" };
            (url, proto, String::new(), String::new())
        }
        "yy" => {
            let r = c.get(format!("https://interface.yy.com/hls/new/{room}/{room}/1200?source=wapyy&callback=jsonp3")).header("Referer", "https://wap.yy.com/").header("User-Agent", MUA).send().await.map_err(|e| e.to_string())?;
            let mut t = r.text().await.map_err(|e| e.to_string())?;
            t = t.trim().trim_start_matches("jsonp3(").trim_end_matches([';', ')']).to_string();
            let v: Value = serde_json::from_str(&t).map_err(|e| e.to_string())?;
            (v["hls"].as_str().ok_or("no stream")?.to_string(), "hls", String::new(), String::new())
        }
        "laifeng" => {
            let info = "{\"clientInfo\":{\"appName\":\"laifengPc\",\"appVersion\":\"1.0.0\",\"appKey\":\"24679788\",\"appId\":1000}}";
            let url = format!("https://yapi.laifeng.com/lftop/mtop.youku.laifeng.live.center.liveplaycontrol/1.0/?liveId={room}&ccode=live05010101laifeng&app=Pc&appKey=24679788&info={}", percent_encoding::utf8_percent_encode(info, percent_encoding::NON_ALPHANUMERIC));
            let v = get_json(c, &url, "https://www.laifeng.com/", false).await?;
            let mut url = String::new(); let mut proto = "hls";
            if let Some(mcs) = v["data"]["data"]["micInfo"]["mcs"].as_array() {
                for mc in mcs {
                    let pi = &mc["ms"]["playInfo"];
                    for (k, p) in [("hls", "hls"), ("httpFlv", "http-flv")] {
                        if let Some(u) = pi[k].as_array().and_then(|items| items.first()).and_then(|i| i["Url"].as_str()) {
                            url = u.to_string();
                            proto = p;
                            break;
                        }
                    }
                    if !url.is_empty() { break; }
                }
            }
            (url, proto, String::new(), String::new())
        }
        "inke" => {
            let rooms = list(c, "inke").await?;
            let r = rooms.iter().find(|r| r.id == room).ok_or("room not in the live list")?;
            let url = r.extra["stream_addr"].as_str().or(r.extra["stream_multi_addr"].as_str()).ok_or("no stream")?.to_string();
            let proto = if url.contains("flv") { "http-flv" } else { "hls" };
            (url, proto, r.title.clone(), r.anchor.clone())
        }
        "acfun" => {
            let login = c.post("https://id.app.acfun.cn/rest/app/visitor/login").header("User-Agent", MUA).header("Referer", "https://m.acfun.cn/").header("cookie", "_did=H5_").body("sid=acfun.api.visitor").send().await.map_err(|e| e.to_string())?.json::<Value>().await.map_err(|e| e.to_string())?;
            let (uid, st) = (login["userId"].as_str().ok_or("visitor login failed")?, login["acfun.api.visitor_st"].as_str().ok_or("visitor login failed")?);
            let r = c.post(format!("https://api.kuaishouzt.com/rest/zt/live/web/startPlay?subBiz=mainApp&kpn=ACFUN_APP&kpf=PC_WEB&userId={uid}&did=H5_&acfun.api.visitor_st={st}")).header("User-Agent", MUA).header("Referer", "https://m.acfun.cn/").body(format!("authorId={room}&pullStreamType=FLV")).send().await.map_err(|e| e.to_string())?;
            let v: Value = r.json().await.map_err(|e| e.to_string())?;
            let vp: Value = parse_lenient(v["data"]["videoPlayRes"].as_str().unwrap_or("{}"))?;
            let url = vp["liveAdaptiveManifest"][0]["adaptationSet"]["representation"][0]["url"].as_str().ok_or("no stream")?.to_string();
            (url, "http-flv", String::new(), String::new())
        }
        "douyin" => {
            let v = get_json(c, &format!("https://live.douyin.com/webcast/room/web/enter/?aid=6383&app_name=douyin_web&live_id=1&device_platform=web&language=zh-CN&enter_from=web_live&web_rid={room}"), &format!("https://live.douyin.com/{room}"), false).await?;
            let su = &v["data"]["data"][0]["stream_url"];
            let mut cands: Vec<String> = Vec::new();
            for key in ["flv_pull_url", "flv_pull_url_map"] { if let Some(m) = su[key].as_object() { for q in ["FULL_HD1", "HD1", "SD1", "SD2", "ORIGION"] { if let Some(u) = m.get(q).and_then(Value::as_str) { cands.push(u.to_string()); } } for u in m.values().filter_map(Value::as_str) { cands.push(u.to_string()); } } else if let Some(u) = su[key].as_str() { cands.push(u.to_string()); } }
            for key in ["hls_pull_url", "hls_pull_url_map"] { if let Some(m) = su[key].as_object() { for u in m.values().filter_map(Value::as_str) { cands.push(u.to_string()); } } else if let Some(u) = su[key].as_str() { cands.push(u.to_string()); } }
            let url = cands.first().ok_or("no stream (the interface may require browser cookies)")?.clone();
            let proto = if url.contains("flv") { "http-flv" } else { "hls" };
            (url, proto, s(&v, "data.data.0.title").unwrap_or("").to_string(), String::new())
        }
        other => return Err(format!("platform {other} is not supported")),
    };
    if url.is_empty() { return Err("no stream".into()); }
    Ok(Stream { url, protocol, title, anchor })
}

#[allow(dead_code)]
fn _unused() -> Value { json!({}) }
