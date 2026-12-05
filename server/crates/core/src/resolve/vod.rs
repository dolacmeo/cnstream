//! VOD sites speaking the maccms (Apple CMS) JSON API: categories, search, detail and on-demand play URL.

use serde_json::Value;

use super::shared::*;

/// One video item.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Item { pub id: String, pub name: String, pub kind: String, pub year: String, pub remark: String, pub pic: String, pub actor: String }

fn item(r: &Value) -> Option<Item> {
    Some(Item { id: r["vod_id"].as_i64().map(|i| i.to_string()).or_else(|| r["vod_id"].as_str().map(str::to_string))?, name: r["vod_name"].as_str().unwrap_or("").to_string(), kind: r["type_name"].as_str().unwrap_or("").to_string(), year: r["vod_year"].as_str().unwrap_or("").to_string(), remark: r["vod_remarks"].as_str().unwrap_or("").to_string(), pic: r["vod_pic"].as_str().unwrap_or("").to_string(), actor: r["vod_actor"].as_str().unwrap_or("").to_string() })
}

/// Call a maccms endpoint and return the parsed document.
async fn api(c: &reqwest::Client, site_api: &str, query: &str) -> Result<Value, String> {
    let sep = if site_api.contains('?') { '&' } else { '?' };
    get_json(c, &format!("{site_api}{sep}{query}"), "", false).await
}

/// Parse a search document into (items, page, pages).
pub fn parse_search(v: &Value) -> (Vec<Item>, u32, u32) {
    let items = v["list"].as_array().map(|a| a.iter().filter_map(item).collect()).unwrap_or_default();
    (items, v["page"].as_u64().unwrap_or(1) as u32, v["pagecount"].as_u64().unwrap_or(1) as u32)
}

/// Parse a detail document: metadata plus episode names per play source (play URLs are deliberately dropped).
pub fn parse_detail(v: &Value) -> Result<Value, String> {
    let d = v["list"][0].as_object().cloned().ok_or("not found")?;
    let sources: Vec<&str> = d.get("vod_play_from").and_then(Value::as_str).unwrap_or("").split("$$$").collect();
    let urls: Vec<&str> = d.get("vod_play_url").and_then(Value::as_str).unwrap_or("").split("$$$").collect();
    let groups: Vec<Value> = sources.iter().enumerate().map(|(i, src)| {
        let eps: Vec<Value> = urls.get(i).map(|u| u.split('#').filter(|e| e.contains('$')).enumerate().map(|(n, e)| { let mut it = e.splitn(2, '$'); serde_json::json!({ "episode": n, "name": it.next().unwrap_or("") }) }).collect()).unwrap_or_default();
        serde_json::json!({ "play_from": src, "episodes": eps })
    }).collect();
    let mut out = serde_json::Map::new();
    for (k, v) in &d { if k != "vod_play_url" { out.insert(k.clone(), v.clone()); } }
    out.insert("play_groups".into(), Value::Array(groups));
    Ok(Value::Object(out))
}

/// Pick one episode's play URL out of a detail document.
pub fn parse_resolve(v: &Value, play_from: Option<&str>, episode: usize) -> Result<(String, String), String> {
    let d = &v["list"][0];
    let sources: Vec<&str> = d["vod_play_from"].as_str().unwrap_or("").split("$$$").collect();
    let urls: Vec<&str> = d["vod_play_url"].as_str().unwrap_or("").split("$$$").collect();
    let idx = match play_from { Some(p) => sources.iter().position(|s| *s == p).ok_or("unknown play_from")?, None => 0 };
    let group = urls.get(idx).ok_or("no play group")?;
    let eps: Vec<&str> = group.split('#').filter(|e| e.contains('$')).collect();
    let e = eps.get(episode).ok_or("episode index out of range")?;
    let mut it = e.splitn(2, '$');
    let name = it.next().unwrap_or("").to_string();
    let url = it.next().unwrap_or("").to_string();
    if url.is_empty() { return Err("empty play url".into()); }
    Ok((url, name))
}

/// Category tree (`ac=list`).
pub async fn categories(c: &reqwest::Client, site_api: &str) -> Result<Vec<(String, String)>, String> {
    let v = api(c, site_api, "ac=list").await?;
    Ok(v["class"].as_array().map(|a| a.iter().filter_map(|x| Some((x["type_id"].as_i64()?.to_string(), x["type_name"].as_str()?.to_string()))).collect()).unwrap_or_default())
}

/// Search (`wd=`); `page` starts at 1.
pub async fn search(c: &reqwest::Client, site_api: &str, q: &str, page: u32) -> Result<(Vec<Item>, u32, u32), String> {
    let v = api(c, site_api, &format!("wd={}&pg={page}", percent_encoding::utf8_percent_encode(q, percent_encoding::NON_ALPHANUMERIC))).await?;
    Ok(parse_search(&v))
}

/// Detail: metadata plus episode names grouped by play source. Play URLs are deliberately not returned.
pub async fn detail(c: &reqwest::Client, site_api: &str, id: &str) -> Result<Value, String> {
    parse_detail(&api(c, site_api, &format!("ac=videolist&ids={id}")).await?)
}

/// Resolve one episode to its play URL (on demand, never cached). `play_from` selects the group; `episode` is its index.
pub async fn resolve(c: &reqwest::Client, site_api: &str, id: &str, play_from: Option<&str>, episode: usize) -> Result<(String, String), String> {
    parse_resolve(&api(c, site_api, &format!("ac=videolist&ids={id}")).await?, play_from, episode)
}

#[allow(dead_code)]
fn _keep() -> Option<Vec<(String, String)>> { None }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_lenient_maccms_documents() {
        // maccms sites often emit unquoted keys and single quotes; the lenient parser must cope.
        let doc = parse_lenient(r"{code:1,page:1,pagecount:3,list:[{vod_id:7,vod_name:'流浪地球2',type_name:'科幻',vod_year:'2023',vod_play_from:'lzm3u8$$$ffm3u8',vod_play_url:'第1集$http://a.example/1.m3u8#第2集$http://a.example/2.m3u8$$$第1集$http://b.example/1.m3u8'}]}").unwrap();
        let (items, page, pages) = parse_search(&doc);
        assert_eq!((items.len(), page, pages), (1, 1, 3));
        assert_eq!(items[0].name, "流浪地球2");
        let d = parse_detail(&doc).unwrap();
        assert!(d.get("vod_play_url").is_none(), "play URLs never appear in detail");
        assert_eq!(d["play_groups"][0]["episodes"].as_array().unwrap().len(), 2);
        assert_eq!(parse_resolve(&doc, Some("ffm3u8"), 0).unwrap().0, "http://b.example/1.m3u8");
        assert_eq!(parse_resolve(&doc, None, 1).unwrap().1, "第2集");
        assert!(parse_resolve(&doc, None, 5).is_err());
    }
}
