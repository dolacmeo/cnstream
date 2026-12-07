//! Shared HTTP/JSON helpers for resolvers.

use serde_json::Value;

/// Browser-like User-Agent for platform APIs (media forwarding never uses it; see proxy).
pub const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";
pub const MUA: &str = "Mozilla/5.0 (Linux; Android 11) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36";

/// Build the resolver client: follows redirects, 15 s timeout, no environment proxy.
pub fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder().user_agent(UA).timeout(std::time::Duration::from_secs(15)).no_proxy().build().map_err(|e| e.to_string())
}

/// GET with browser-like headers, parse JSON (lenient for maccms-style documents).
pub async fn get_json(c: &reqwest::Client, url: &str, referer: &str, mobile: bool) -> Result<Value, String> {
    let r = c.get(url).header("Referer", referer).header("User-Agent", if mobile { MUA } else { UA }).send().await.map_err(|e| e.to_string())?;
    let status = r.status();
    let text = r.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() { return Err(format!("http_{}", status.as_u16())); }
    parse_lenient(&text)
}

/// GET raw text with browser-like headers (used for endpoints that answer plain text, e.g. Kuwo).
pub async fn get_text(c: &reqwest::Client, url: &str, referer: &str, mobile: bool) -> Result<(u16, String), String> {
    let r = c.get(url).header("Referer", referer).header("User-Agent", if mobile { MUA } else { UA }).send().await.map_err(|e| e.to_string())?;
    let status = r.status().as_u16();
    let text = r.text().await.map_err(|e| e.to_string())?;
    Ok((status, text))
}

/// POST JSON with browser-like headers and parse the answer (QQ musicu endpoints).
pub async fn post_json(c: &reqwest::Client, url: &str, referer: &str, body: serde_json::Value) -> Result<Value, String> {
    let r = c.post(url).header("Referer", referer).header("User-Agent", UA).header("Content-Type", "application/json").body(body.to_string()).send().await.map_err(|e| e.to_string())?;
    let status = r.status();
    let text = r.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() { return Err(format!("http_{}", status.as_u16())); }
    parse_lenient(&text)
}

/// Parse JSON; falls back to a lenient parser for maccms documents (unquoted keys, single quotes).
pub fn parse_lenient(text: &str) -> Result<Value, String> {
    let t = text.trim();
    if let Ok(v) = serde_json::from_str::<Value>(t) { return Ok(v); }
    json5::from_str::<Value>(t).map_err(|e| format!("json: {e}"))
}

/// First string at a dotted path (`a.b.0.c`).
pub fn pick<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cur = v;
    for seg in path.split('.') {
        cur = if let Ok(i) = seg.parse::<usize>() { cur.get(i)? } else { cur.get(seg)? };
    }
    Some(cur)
}

/// String at a dotted path.
pub fn s<'a>(v: &'a Value, path: &str) -> Option<&'a str> { pick(v, path).and_then(Value::as_str) }

/// MD5 hex.
pub fn md5_hex(input: &str) -> String { use md5::Md5; use sha2::Digest; let mut h = Md5::new(); h.update(input.as_bytes()); hex::encode(h.finalize()) }