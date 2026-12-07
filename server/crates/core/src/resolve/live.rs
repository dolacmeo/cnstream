//! Network live platforms: list rooms (with paging, categories and room fields) and resolve a room to a playable URL.
//! Public, login-free APIs only; the request-header policy is catalogued in config/sources.d/30-live.yaml.

use serde_json::Value;

use super::shared::*;

/// Platform metadata (doplayer fixlist §S-3: capabilities are explicit fields, not inferred from the note).
#[derive(Debug, Clone)]
pub struct Platform {
    /// Stable id used in URLs.
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Free-form note shown to callers.
    pub note: &'static str,
    /// True when this crate implements list + resolve.
    pub supported: bool,
    /// True when [list_page] honours `page` / `page_size`.
    pub paginatable: bool,
    /// True when [categories] returns a real category tree.
    pub has_categories: bool,
    /// True when list items carry a cover image.
    pub has_cover: bool,
    /// How the platform was last verified (`api`, `html`, ...).
    pub verify_method: &'static str,
    /// What resolving needs beyond a plain request: none / visitor_ticket / risk_control / signature.
    /// Reported for capability discovery only; login state is never integrated (docs/login-state.md).
    pub auth_required: &'static str,
}

/// Supported platforms. kugou / showself / migu need client-side signing beyond a plain request and are not implemented.
pub const PLATFORMS: &[Platform] = &[
    Platform { id: "bilibili", name: "哔哩哔哩直播", note: "", supported: true, paginatable: true, has_categories: true, has_cover: true, verify_method: "api", auth_required: "none" },
    Platform { id: "huya", name: "虎牙直播", note: "", supported: true, paginatable: true, has_categories: false, has_cover: true, verify_method: "api", auth_required: "none" },
    Platform { id: "douyu", name: "斗鱼直播", note: "", supported: true, paginatable: true, has_categories: true, has_cover: true, verify_method: "api", auth_required: "none" },
    Platform { id: "kuaishou", name: "快手直播", note: "", supported: true, paginatable: true, has_categories: false, has_cover: true, verify_method: "api", auth_required: "none" },
    Platform { id: "cc", name: "网易CC直播", note: "", supported: true, paginatable: true, has_categories: false, has_cover: true, verify_method: "api", auth_required: "none" },
    Platform { id: "yy", name: "YY直播", note: "", supported: true, paginatable: false, has_categories: false, has_cover: false, verify_method: "api", auth_required: "none" },
    Platform { id: "laifeng", name: "来疯直播", note: "", supported: true, paginatable: true, has_categories: false, has_cover: false, verify_method: "api", auth_required: "none" },
    Platform { id: "inke", name: "映客直播", note: "", supported: true, paginatable: true, has_categories: false, has_cover: true, verify_method: "api", auth_required: "none" },
    Platform { id: "acfun", name: "AcFun直播", note: "访客登录被风控拒绝时无法取流", supported: true, paginatable: true, has_categories: false, has_cover: true, verify_method: "api", auth_required: "visitor_ticket" },
    Platform { id: "douyin", name: "抖音直播", note: "网页接口需要 cookie/风控参数，列表只有房间号", supported: true, paginatable: false, has_categories: false, has_cover: false, verify_method: "html", auth_required: "risk_control" },
    Platform { id: "kugou", name: "酷狗直播", note: "未实现（需要客户端签名）", supported: false, paginatable: false, has_categories: false, has_cover: false, verify_method: "none", auth_required: "signature" },
    Platform { id: "showself", name: "秀色直播", note: "未实现（需要 md5 签名）", supported: false, paginatable: false, has_categories: false, has_cover: false, verify_method: "none", auth_required: "signature" },
    Platform { id: "migu", name: "咪咕体育", note: "未实现（需要 ddCalcu 签名）", supported: false, paginatable: false, has_categories: false, has_cover: false, verify_method: "none", auth_required: "signature" },
];

/// Extract a JSON object/array assigned after `"key":` inside an HTML/JS payload (bracket matching, string aware).
fn json_block_after(text: &str, key: &str) -> Option<Value> {
    let marker = format!("\"{key}\":");
    let start = text.find(&marker)? + marker.len();
    let bytes = text.as_bytes();
    let mut i = start;
    while i < bytes.len() && (bytes[i] as char).is_ascii_whitespace() { i += 1; }
    let (open, close) = match bytes.get(i)? { b'{' => (b'{', b'}'), b'[' => (b'[', b']'), _ => return None };
    let mut depth = 0i32;
    let mut in_str = false;
    let mut escape = false;
    let mut j = i;
    while j < bytes.len() {
        let ch = bytes[j];
        if in_str {
            if escape { escape = false } else if ch == b'\\' { escape = true } else if ch == b'"' { in_str = false }
        } else if ch == b'"' {
            in_str = true;
        } else if ch == open {
            depth += 1;
        } else if ch == close {
            depth -= 1;
            if depth == 0 { return parse_lenient(&text[i..=j]).ok(); }
        }
        j += 1;
    }
    None
}

/// Accept an id that the platform may serialise as a number or as a string.
fn id_of(v: &Value) -> Option<String> {
    v.as_i64().map(|i| i.to_string())
        .or_else(|| v.as_str().map(str::to_string))
        .filter(|s| !s.is_empty())
}

/// YY and others report liveness as `true` / `1` / `"1"`; treat all of them as live.
fn live_flag(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_i64().map(|i| i != 0).unwrap_or(true),
        Value::String(s) => s == "1" || s.eq_ignore_ascii_case("true"),
        Value::Null => true,
        _ => true,
    }
}

/// Kuaishou recommendations are randomised per call, so the play URL only exists in the list response.
/// A short in-memory cache lets a room listed a moment ago still be resolved by id (docs/api.md: <= 5 min).
static KS_CACHE: once_cell::sync::Lazy<std::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, Value)>>> = once_cell::sync::Lazy::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));
const KS_TTL: std::time::Duration = std::time::Duration::from_secs(300);

fn ks_cache_put(rooms: &[Room]) {
    if let Ok(mut map) = KS_CACHE.lock() {
        let now = std::time::Instant::now();
        map.retain(|_, (at, _)| now.duration_since(*at) < KS_TTL);
        for r in rooms { map.insert(r.id.clone(), (now, r.extra.clone())); }
    }
}

/// Room id -> (title, anchor) seen in a recent list response, per platform (5 min).
///
/// Some platforms only carry the title/anchor in their list payload, not in the resolve response.
static ROOM_CACHE: once_cell::sync::Lazy<std::sync::Mutex<std::collections::HashMap<(String, String), (std::time::Instant, String, String)>>> =
    once_cell::sync::Lazy::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

fn room_cache_put(platform: &str, rooms: &[Room]) {
    if let Ok(mut map) = ROOM_CACHE.lock() {
        let now = std::time::Instant::now();
        map.retain(|_, (at, _, _)| now.duration_since(*at) < KS_TTL);
        for r in rooms {
            map.insert((platform.to_string(), r.id.clone()), (now, r.title.clone(), r.anchor.clone()));
        }
    }
}

fn room_cache_get(platform: &str, id: &str) -> Option<(String, String)> {
    let map = ROOM_CACHE.lock().ok()?;
    map.get(&(platform.to_string(), id.to_string()))
        .filter(|(at, _, _)| at.elapsed() < KS_TTL)
        .map(|(_, title, anchor)| (title.clone(), anchor.clone()))
}

fn ks_cache_get(id: &str) -> Option<Value> {
    let map = KS_CACHE.lock().ok()?;
    map.get(id).filter(|(at, _)| at.elapsed() < KS_TTL).map(|(_, v)| v.clone())
}

/// First playable URL inside a Kuaishou room payload (`playUrls[].adaptationSet.representation[].url`).
fn ks_play_url(extra: &Value) -> Option<String> {
    for pu in extra["playUrls"].as_array()? {
        for rep in pu["adaptationSet"]["representation"].as_array()? {
            if let Some(u) = rep["url"].as_str() {
                if u.starts_with("http") && (u.contains(".m3u8") || u.contains(".flv")) { return Some(u.to_string()); }
            }
        }
    }
    None
}

/// A listed room.
#[derive(Debug, Clone)]
pub struct Room {
    /// Platform room id.
    pub id: String,
    /// Room title.
    pub title: String,
    /// Anchor name.
    pub anchor: String,
    /// Cover image URL when the platform provides one (via [list_page]; [list] keeps it in `extra`).
    pub cover: Option<String>,
    /// Live viewers / heat as reported by the platform.
    pub viewers: Option<u64>,
    /// Platform category id.
    pub category_id: Option<String>,
    /// Platform category name.
    pub category_name: Option<String>,
    /// Whether the room is currently live.
    pub is_live: bool,
    /// Raw platform JSON, kept for mapping fields that are not lifted into the struct.
    pub extra: Value,
}

impl Room {
    /// Build a room from the platform JSON, lifting the common fields.
    fn from_value(id: String, title: String, anchor: String, extra: Value, fields: RoomFields) -> Self {
        let cover = fields.cover.as_deref().and_then(|p| s(&extra, p)).map(str::to_string);
        let viewers = fields.viewers.as_deref().and_then(|p| pick(&extra, p)).and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|x| x.parse().ok())));
        let category_id = fields.category_id.as_deref().and_then(|p| pick(&extra, p)).map(|v| v.as_i64().map(|i| i.to_string()).or_else(|| v.as_str().map(str::to_string)).unwrap_or_default()).filter(|v| !v.is_empty());
        let category_name = fields.category_name.as_deref().and_then(|p| s(&extra, p)).map(str::to_string).filter(|v| !v.is_empty());
        let is_live = fields.is_live.as_deref().and_then(|p| pick(&extra, p)).map(live_flag).unwrap_or(true);
        Self { id, title, anchor, cover, viewers, category_id, category_name, is_live, extra }
    }
}

/// Dotted paths of the fields a platform puts in its room JSON (None = the platform does not provide it).
#[derive(Debug, Clone, Copy, Default)]
pub struct RoomFields {
    pub cover: Option<&'static str>,
    pub viewers: Option<&'static str>,
    pub category_id: Option<&'static str>,
    pub category_name: Option<&'static str>,
    pub is_live: Option<&'static str>,
}

/// Paging / filtering for [list_page]. `Default` reproduces the historical first-page behaviour.
#[derive(Debug, Clone, Default)]
pub struct ListOptions {
    /// Platform category (area / cate1) id.
    pub category: Option<String>,
    /// Page number, starting at 1.
    pub page: u32,
    /// Rooms per page.
    pub page_size: u32,
    /// Platform-specific sort key (`online`, `live_time`, `hot`, ...).
    pub sort: Option<String>,
}

impl ListOptions {
    fn page(&self) -> u32 { self.page.max(1) }
    fn size(&self) -> u32 { if self.page_size == 0 { 30 } else { self.page_size.clamp(1, 100) } }
}

/// One platform category.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Category {
    /// Category id understood by [ListOptions::category].
    pub id: String,
    /// Display name.
    pub name: String,
    /// Parent category id when the platform nests categories.
    pub parent_id: Option<String>,
    /// Rooms currently in the category when the platform reports it.
    pub room_count: Option<u64>,
}

/// A resolved stream.
#[derive(Debug, Clone)]
pub struct Stream { pub url: String, pub protocol: &'static str, pub title: String, pub anchor: String }

pub fn platform(id: &str) -> Option<&'static Platform> { PLATFORMS.iter().find(|p| p.id == id) }

/// List the first page of a platform's live rooms (kept for compatibility; equals page 1 of [list_page]).
pub async fn list(c: &reqwest::Client, id: &str) -> Result<Vec<Room>, String> {
    list_page(c, id, &ListOptions::default()).await
}

/// List live rooms of a platform with optional category, page, page size and sort.
pub async fn list_page(c: &reqwest::Client, id: &str, o: &ListOptions) -> Result<Vec<Room>, String> {
    let rooms = list_page_inner(c, id, o).await?;
    room_cache_put(id, &rooms);
    Ok(rooms)
}

/// Implementation of list_page; callers go through [list_page] so the room metadata cache stays warm.
async fn list_page_inner(c: &reqwest::Client, id: &str, o: &ListOptions) -> Result<Vec<Room>, String> {
    let page = o.page();
    let size = o.size();
    match id {
        "bilibili" => {
            let area = o.category.as_deref().unwrap_or("0");
            let sort = o.sort.as_deref().unwrap_or("online");
            let url = format!("https://api.live.bilibili.com/room/v1/area/getRoomList?platform=web&parent_area_id=1&cate_id=0&area_id={area}&sort_type={sort}&page={page}&page_size={size}");
            let v = get_json(c, &url, "https://live.bilibili.com/", false).await?;
            let fields = RoomFields { cover: Some("cover"), viewers: Some("online"), category_id: Some("area_v2_id"), category_name: Some("area_v2_name"), is_live: None };
            Ok(v["data"].as_array().map(|a| a.iter().filter_map(|r| Some(Room::from_value(r["roomid"].as_i64()?.to_string(), r["title"].as_str()?.to_string(), r["uname"].as_str().unwrap_or("").to_string(), r.clone(), fields))).collect()).unwrap_or_default())
        }
        "huya" => {
            let game = o.category.as_deref().unwrap_or("1");
            let url = format!("https://www.huya.com/cache.php?m=LiveList&do=getLiveListByPage&gameId={game}&tagAll=0&page={page}");
            let v = get_json(c, &url, "https://www.huya.com/", false).await?;
            let fields = RoomFields { cover: Some("screenshot"), viewers: Some("totalCount"), category_id: Some("gameId"), category_name: Some("gameFullName"), is_live: None };
            Ok(v["data"]["datas"].as_array().map(|a| a.iter().filter_map(|r| Some(Room::from_value(r["profileRoom"].as_str()?.to_string(), r["introduction"].as_str()?.to_string(), if r["nick"].is_null() { r["userName"].as_str().unwrap_or("").to_string() } else { r["nick"].as_str().unwrap_or("").to_string() }, r.clone(), fields))).collect()).unwrap_or_default())
        }
        "douyu" => {
            let tag = if o.sort.as_deref() == Some("hot") { 2 } else { 1 };
            let cat = o.category.as_deref().unwrap_or("1");
            let url = format!("https://www.douyu.com/gapi/rkc/directory/{tag}_{cat}/{page}");
            let v = get_json(c, &url, "https://www.douyu.com/", false).await?;
            let fields = RoomFields { cover: Some("rs16"), viewers: Some("ol"), category_id: Some("cid2"), category_name: Some("cate2Name"), is_live: None };
            Ok(v["data"]["rl"].as_array().map(|a| a.iter().filter_map(|r| Some(Room::from_value(r["rid"].as_i64()?.to_string(), r["rn"].as_str()?.to_string(), r["nn"].as_str().unwrap_or("").to_string(), r.clone(), fields))).collect()).unwrap_or_default())
        }
        "kuaishou" => {
            let v = get_json(c, &format!("https://live.kuaishou.com/live_api/liveroom/recommend?page={page}"), "https://live.kuaishou.com/", false).await?;
            let fields = RoomFields { cover: Some("poster"), viewers: Some("watchingCount"), category_id: None, category_name: None, is_live: None };
            let rooms: Vec<Room> = v["data"]["list"].as_array().map(|a| a.iter().filter_map(|r| Some(Room::from_value(r["id"].as_str()?.to_string(), r["caption"].as_str().unwrap_or("").to_string(), r["user"]["user_name"].as_str().unwrap_or("").to_string(), r.clone(), fields))).collect()).unwrap_or_default();
            ks_cache_put(&rooms);
            Ok(rooms)
        }
        "cc" => {
            let start = (page - 1) * size;
            let v = get_json(c, &format!("https://cc.163.com/api/category/live/?format=json&start={start}&size={size}"), "https://cc.163.com/", false).await?;
            let fields = RoomFields { cover: Some("cover"), viewers: Some("visitor"), category_id: Some("gametype"), category_name: Some("gametype_name"), is_live: None };
            Ok(v["lives"].as_array().map(|a| a.iter().filter_map(|r| Some(Room::from_value(r["ccid"].as_i64()?.to_string(), r["title"].as_str().unwrap_or("").to_string(), r["nickname"].as_str().unwrap_or("").to_string(), r.clone(), fields))).collect()).unwrap_or_default())
        }
        "yy" => {
            let v = get_json(c, "https://www.yy.com/apiSearch/doSearch.json?q=%E7%83%AD%E9%97%A8&t=120&n=1&s=0", "https://www.yy.com/", false).await?;
            // Fields: ssid (string), liveOn ("1"), name (title), channelName (anchor), posterurl, users.
            let fields = RoomFields { cover: Some("posterurl"), viewers: Some("users"), category_id: None, category_name: None, is_live: Some("liveOn") };
            Ok(v["data"]["searchResult"]["response"]["120"]["docs"].as_array().map(|a| a.iter().filter(|r| live_flag(&r["liveOn"])).filter_map(|r| Some(Room::from_value(id_of(&r["ssid"])?, r["name"].as_str().unwrap_or("").to_string(), r["channelName"].as_str().unwrap_or("").to_string(), r.clone(), fields))).collect()).unwrap_or_default())
        }
        "laifeng" => {
            let info = "{\"clientInfo\":{\"appName\":\"laifengPc\",\"appVersion\":\"1.0.0\",\"appKey\":\"24679788\",\"appId\":1000}}";
            let url = format!("https://yapi.laifeng.com/lftop/mtop.youku.laifeng.rec.pc.attention.get/2.0/?page={page}&pageSize={size}&filter=5&appKey=24679788&info={}", percent_encoding::utf8_percent_encode(info, percent_encoding::NON_ALPHANUMERIC));
            let v = get_json(c, &url, "https://www.laifeng.com/", false).await?;
            let fields = RoomFields::default();
            Ok(v["data"]["itemList"].as_array().map(|a| a.iter().filter(|r| r["isLiving"].as_bool().unwrap_or(false)).filter_map(|r| Some(Room::from_value(r["roomId"].as_i64()?.to_string(), r["title"].as_str().unwrap_or("").to_string(), r["nickname"].as_str().unwrap_or("").to_string(), r.clone(), fields))).collect()).unwrap_or_default())
        }
        "inke" => {
            let v = get_json(c, &format!("https://webapi.busi.inke.cn/web/Live_hot_pc?page={page}&count={size}"), "https://www.inke.cn/", true).await?;
            let fields = RoomFields { cover: Some("portrait"), viewers: Some("live_num"), category_id: None, category_name: None, is_live: None };
            // `uid` is a JSON number and the room title falls back to the anchor name.
            Ok(v["data"]["list"]["recommend"].as_array().map(|a| a.iter().filter_map(|r| Some(Room::from_value(id_of(&r["uid"])?, r["live_name"].as_str().or(r["nick"].as_str()).unwrap_or("").to_string(), r["nick"].as_str().unwrap_or("").to_string(), r.clone(), fields))).collect()).unwrap_or_default())
        }
        "acfun" => {
            let v = get_json(c, &format!("https://live.acfun.cn/api/channel/list?page={page}&pageSize={size}"), "https://live.acfun.cn/", false).await?;
            let fields = RoomFields { cover: Some("cover"), viewers: Some("onlineCount"), category_id: None, category_name: None, is_live: None };
            Ok(v["channelListData"]["liveList"].as_array().map(|a| a.iter().filter_map(|r| Some(Room::from_value(r["authorId"].as_i64()?.to_string(), r["title"].as_str().unwrap_or("").to_string(), r["user"]["name"].as_str().unwrap_or("").to_string(), r.clone(), fields))).collect()).unwrap_or_default())
        }
        "douyin" => {
            let r = c.get("https://live.douyin.com/category/1").header("User-Agent", UA).send().await.map_err(|e| e.to_string())?;
            let html = r.text().await.map_err(|e| e.to_string())?;
            let re = regex::Regex::new(r"live\.douyin\.com/(\d{4,20})").unwrap();
            let mut ids = std::collections::HashSet::new();
            let rooms = re.captures_iter(&html).map(|m| m[1].to_string()).filter(|id| ids.insert(id.clone())).take(20).map(|id| Room { id, title: String::new(), anchor: String::new(), cover: None, viewers: None, category_id: None, category_name: None, is_live: true, extra: Value::Null }).collect();
            Ok(rooms)
        }
        other => Err(format!("platform {other} is not supported")),
    }
}

/// Category tree of a platform (empty id list when the platform exposes none).
pub async fn categories(c: &reqwest::Client, id: &str) -> Result<Vec<Category>, String> {
    match id {
        "bilibili" => {
            let v = get_json(c, "https://api.live.bilibili.com/room/v1/area/getList?parent_area_id=1", "https://live.bilibili.com/", false).await?;
            let mut out = Vec::new();
            for parent in v["data"].as_array().into_iter().flatten() {
                let pid = parent["id"].as_i64().map(|i| i.to_string());
                if let (Some(pid), Some(name)) = (&pid, parent["name"].as_str()) { out.push(Category { id: pid.clone(), name: name.to_string(), parent_id: None, room_count: None }); }
                for sub in parent["list"].as_array().into_iter().flatten() {
                    if let (Some(sid), Some(name)) = (sub["id"].as_str(), sub["name"].as_str()) { out.push(Category { id: sid.to_string(), name: name.to_string(), parent_id: pid.clone(), room_count: None }); }
                }
            }
            Ok(out)
        }
        "douyu" => {
            let v = get_json(c, "https://m.douyu.com/api/cate/list", "https://m.douyu.com/", true).await?;
            Ok(v["data"]["cate1Info"].as_array().map(|a| a.iter().filter_map(|r| Some(Category { id: r["cate1Id"].as_i64()?.to_string(), name: r["cate1Name"].as_str().unwrap_or("").to_string(), parent_id: None, room_count: None })).collect()).unwrap_or_default())
        }
        other => Err(format!("categories are not exposed by {other}")),
    }
}

/// Metadata of one room, resolved without touching the stream (works even when the stream cannot be resolved).
///
/// Order: recent list cache -> platform detail endpoint / page title -> a short list scan.
pub async fn room_detail(c: &reqwest::Client, id: &str, room: &str) -> Result<Room, String> {
    if let Some((title, anchor)) = room_cache_get(id, room) {
        return Ok(Room { id: room.to_string(), title, anchor, cover: None, viewers: None, category_id: None, category_name: None, is_live: true, extra: Value::Null });
    }
    if let Some((title, anchor)) = detail_meta(c, id, room).await {
        return Ok(Room { id: room.to_string(), title, anchor, cover: None, viewers: None, category_id: None, category_name: None, is_live: true, extra: Value::Null });
    }
    // Last resort: a bounded list scan (some platforms only expose metadata in their list payload).
    for page in 1..=3u32 {
        let rooms = list_page(c, id, &ListOptions { page, page_size: 100, ..Default::default() }).await?;
        if let Some(hit) = rooms.into_iter().find(|r| r.id == room) { return Ok(hit); }
    }
    Err(format!("room {room} not found in {id} metadata"))
}

/// Fill title/anchor from a platform detail endpoint or the page title when the resolve response has none.
async fn detail_meta(c: &reqwest::Client, platform: &str, room: &str) -> Option<(String, String)> {
    match platform {
        // Public JSONP room detail; `uid` is optional (nick is null then, roomName/desc are present).
        "yy" => {
            let url = format!("https://www.yy.com/live/detail?sid={room}&ssid={room}&callback=JSONP_1");
            let text = c.get(&url).header("Referer", "https://www.yy.com/").header("User-Agent", UA).send().await.ok()?.text().await.ok()?;
            let start = text.find('{')?;
            let end = text.rfind('}')?;
            let v: Value = parse_lenient(&text[start..=end]).ok()?;
            let d = &v["data"];
            let title = d["roomName"].as_str().filter(|s| !s.is_empty()).or_else(|| d["desc"].as_str())?.to_string();
            let anchor = d["nick"].as_str().unwrap_or("").to_string();
            Some((title, anchor))
        }
        // The room page is server-rendered; its <title> is "<room title>-来疯-...".
        "laifeng" => {
            let html = c.get(format!("https://www.laifeng.com/{room}")).header("User-Agent", UA).send().await.ok()?.text().await.ok()?;
            let title = extract_title(&html)?;
            Some((title, String::new()))
        }
        _ => None,
    }
}

/// Text inside the first <title> tag, with the platform suffix trimmed.
fn extract_title(html: &str) -> Option<String> {
    let start = html.find("<title>")? + "<title>".len();
    let end = html[start..].find("</title>")? + start;
    let raw = html[start..end].trim();
    if raw.is_empty() { return None; }
    let title = raw.split("-来疯").next().unwrap_or(raw).trim().to_string();
    Some(title)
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
                .header("Referer", "https://m.douyu.com/").header("User-Agent", MUA).header("Content-Type", "application/x-www-form-urlencoded").header("rid", room).header("time", &t13).header("auth", md5_hex(&format!("{room}{t13}")))
                .body(format!("rid={room}&did=10000000000000000000000000001501")).send().await.map_err(|e| e.to_string())?;
            let v: Value = r.json().await.map_err(|e| e.to_string())?;
            // hw-h5 returns the CDN base in `rtmp_url` and the signed path in `rtmp_live`.
            let base = v["data"]["rtmp_url"].as_str().ok_or("no stream")?.trim_end_matches('/');
            let live_path = v["data"]["rtmp_live"].as_str().ok_or("no stream")?;
            let url = format!("{base}/{live_path}");
            // Room title / anchor come from the public betard endpoint (the preview response has no metadata).
            let info = get_json(c, &format!("https://www.douyu.com/betard/{room}"), "https://www.douyu.com/", false).await.unwrap_or(Value::Null);
            (url, "hls", s(&info, "room.room_name").unwrap_or("").to_string(), s(&info, "room.nickname").unwrap_or("").to_string())
        }
        "kuaishou" => {
            // Play URLs only come with the list response; use the short cache populated by recent list calls first.
            if let Some(extra) = ks_cache_get(room) {
                if let Some(url) = ks_play_url(&extra) {
                    let proto = if url.contains("m3u8") { "hls" } else { "http-flv" };
                    return Ok(Stream { url, protocol: proto, title: extra["caption"].as_str().unwrap_or("").to_string(), anchor: extra["user"]["user_name"].as_str().unwrap_or("").to_string() });
                }
            }
            let mut found: Option<Value> = None;
            // The recommendation list rotates a few rooms per call; scan a few pages before giving up.
            for page in 1..=10u32 {
                let rooms = list_page(c, "kuaishou", &ListOptions { page, page_size: 100, ..Default::default() }).await?;
                if let Some(hit) = rooms.iter().find(|r| r.id == room) { found = Some(hit.extra.clone()); break; }
                if rooms.is_empty() { break; }
            }
            match found {
                Some(extra) => {
                    let url = ks_play_url(&extra).ok_or("room has no play URL in its list entry")?;
                    let proto = if url.contains("m3u8") { "hls" } else { "http-flv" };
                    return Ok(Stream { url, protocol: proto, title: extra["caption"].as_str().unwrap_or("").to_string(), anchor: extra["user"]["user_name"].as_str().unwrap_or("").to_string() });
                }
                None => {
                    // Fallback: the room page embeds `liveroom.playList` (SSR may report not-live for anonymous visitors).
                    let html = c.get(format!("https://live.kuaishou.com/u/{room}"))
                        .header("User-Agent", UA).header("Referer", "https://live.kuaishou.com/")
                        .send().await.map_err(|e| e.to_string())?.text().await.map_err(|e| e.to_string())?;
                    let liveroom = json_block_after(&html, "liveroom").ok_or("room page did not expose liveroom state")?;
                    let entry = &liveroom["playList"][0];
                    if !live_flag(&entry["isLiving"]) { return Err("room is not live (public page reports isLiving=false)".into()); }
                    let mut url = String::new();
                    if let Some(reps) = entry["liveStream"]["adaptationSet"]["representation"].as_array() {
                        for rep in reps { if let Some(u) = rep["url"].as_str() { if u.starts_with("http") { url = u.to_string(); break; } } }
                    }
                    if url.is_empty() { return Err("room page state has no playable URL".into()); }
                    let proto = if url.contains("m3u8") { "hls" } else { "http-flv" };
                    return Ok(Stream { url, protocol: proto, title: entry["liveStream"]["caption"].as_str().unwrap_or("").to_string(), anchor: entry["author"]["name"].as_str().unwrap_or("").to_string() });
                }
            };
            unreachable!("kuaishou returns from the cache / page scan above")
        }
        "cc" => {
            let v = get_json(c, &format!("https://vapi.cc.163.com/video_play_url/{room}"), "https://cc.163.com/", false).await?;
            let url = v["videourl"].as_str().or(v["bakvideourl"].as_str()).ok_or("no stream")?.to_string();
            let proto = if url.contains("m3u8") { "hls" } else { "http-flv" };
            // The play-URL response carries no title; the room page does not expose one without a login.
            (url, proto, String::new(), String::new())
        }
        "yy" => {
            let r = c.get(format!("https://interface.yy.com/hls/new/{room}/{room}/1200?source=wapyy&callback=jsonp3")).header("Referer", "https://wap.yy.com/").header("User-Agent", MUA).send().await.map_err(|e| e.to_string())?;
            if !r.status().is_success() {
                return Err(format!("YY 的公开拉流接口已下线（interface.yy.com/hls/new 返回 HTTP {}）；列表与封面仍可用", r.status().as_u16()));
            }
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
            let login = c.post("https://id.app.acfun.cn/rest/app/visitor/login").header("User-Agent", MUA).header("Referer", "https://m.acfun.cn/").header("Content-Type", "application/x-www-form-urlencoded").body("sid=acfun.api.visitor").send().await.map_err(|e| e.to_string())?.json::<Value>().await.map_err(|e| e.to_string())?;
            if login.get("acfun.api.visitor_st").is_none() {
                return Err(format!("AcFun 访客登录被风控拒绝（result {}），无登录态无法取流，按红线不伪造票据", login.get("result").map(|v| v.to_string()).unwrap_or_else(|| "unknown".into())));
            }
            let (uid, st) = (login["userId"].as_str().ok_or("visitor login failed")?, login["acfun.api.visitor_st"].as_str().ok_or("visitor login failed")?);
            let r = c.post(format!("https://api.kuaishouzt.com/rest/zt/live/web/startPlay?subBiz=mainApp&kpn=ACFUN_APP&kpf=PC_WEB&userId={uid}&did=H5_&acfun.api.visitor_st={st}")).header("User-Agent", MUA).header("Referer", "https://m.acfun.cn/").body(format!("authorId={room}&pullStreamType=FLV")).send().await.map_err(|e| e.to_string())?;
            let v: Value = r.json().await.map_err(|e| e.to_string())?;
            let vp: Value = parse_lenient(v["data"]["videoPlayRes"].as_str().unwrap_or("{}"))?;
            let url = vp["liveAdaptiveManifest"][0]["adaptationSet"]["representation"][0]["url"].as_str().ok_or("no stream")?.to_string();
            (url, "http-flv", s(&v, "data.title").unwrap_or("").to_string(), String::new())
        }
        "douyin" => {
            let v = get_json(c, &format!("https://live.douyin.com/webcast/room/web/enter/?aid=6383&app_name=douyin_web&live_id=1&device_platform=web&language=zh-CN&enter_from=web_live&web_rid={room}"), &format!("https://live.douyin.com/{room}"), false).await.map_err(|e| if e.starts_with("json") { "抖音网页接口返回 HTML（需要浏览器 cookie / 风控参数）；按红线不伪造 cookie，解析不可用".to_string() } else { e })?;
            let su = &v["data"]["data"][0]["stream_url"];
            let mut cands: Vec<String> = Vec::new();
            for key in ["flv_pull_url", "flv_pull_url_map"] { if let Some(m) = su[key].as_object() { for q in ["FULL_HD1", "HD1", "SD1", "SD2", "ORIGION"] { if let Some(u) = m.get(q).and_then(Value::as_str) { cands.push(u.to_string()); } } for u in m.values().filter_map(Value::as_str) { cands.push(u.to_string()); } } else if let Some(u) = su[key].as_str() { cands.push(u.to_string()); } }
            for key in ["hls_pull_url", "hls_pull_url_map"] { if let Some(m) = su[key].as_object() { for u in m.values().filter_map(Value::as_str) { cands.push(u.to_string()); } } else if let Some(u) = su[key].as_str() { cands.push(u.to_string()); } }
            let url = cands.first().ok_or("no stream (the interface may require browser cookies)")?.clone();
            let proto = if url.contains("flv") { "http-flv" } else { "hls" };
            (url, proto, s(&v, "data.data.0.title").unwrap_or("").to_string(), s(&v, "data.data.0.owner.nickname").unwrap_or("").to_string())
        }
        other => return Err(format!("platform {other} is not supported")),
    };
    if url.is_empty() { return Err("no stream".into()); }
    // Some platforms only carry the title/anchor in their list payload or a detail endpoint.
    let (mut title, mut anchor) = (title, anchor);
    if title.is_empty() || anchor.is_empty() {
        if let Some((t, a)) = room_cache_get(id, room) {
            if title.is_empty() { title = t; }
            if anchor.is_empty() { anchor = a; }
        }
    }
    if title.is_empty() {
        // room_detail covers the platform detail endpoint and a bounded list scan (e.g. CC).
        if let Ok(d) = room_detail(c, id, room).await {
            if title.is_empty() { title = d.title; }
            if anchor.is_empty() { anchor = d.anchor; }
        }
    }
    Ok(Stream { url, protocol, title, anchor })
}