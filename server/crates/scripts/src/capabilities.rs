//! The ctx object handed to every script call.
//!
//! None of the JS closures capture a Ctx clone: closures that need the context take it as their
//! first parameter (rquickjs injects it). Capturing a Ctx inside a JS closure keeps objects alive
//! past runtime teardown and trips a QuickJS assertion.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use hmac::{Hmac, KeyInit, Mac};
use rand::RngExt;
use rquickjs::function::Opt;
use rquickjs::{Ctx, Exception, Function, Object, Value};
use sha2::{Digest, Sha256};

use crate::convert::{json_to_js, js_to_json};
use crate::http::{HttpBridge, HttpRequest, HttpResponse};

/// Install the capability object as the global ctx.
pub fn install<'js>(ctx: &Ctx<'js>, http: Arc<dyn HttpBridge>, handle: tokio::runtime::Handle) -> rquickjs::Result<()> {
    let cap = Object::new(ctx.clone())?;
    cap.set("now", Function::new(ctx.clone(), now_ms)?)?;

    let log = Object::new(ctx.clone())?;
    log.set("info", Function::new(ctx.clone(), |m: String| tracing::info!(target: "cnstream::script", "{m}"))?)?;
    log.set("warn", Function::new(ctx.clone(), |m: String| tracing::warn!(target: "cnstream::script", "{m}"))?)?;
    log.set("error", Function::new(ctx.clone(), |m: String| tracing::error!(target: "cnstream::script", "{m}"))?)?;
    cap.set("log", log)?;

    let hash = Object::new(ctx.clone())?;
    hash.set("digest", Function::new(ctx.clone(), |ctx: Ctx<'_>, algo: String, data: String| -> Result<String, rquickjs::Error> {
        digest_hex(&algo, data.as_bytes()).ok_or_else(|| Exception::throw_message(&ctx, &format!("hash.digest: unsupported algorithm '{}'", algo)))
    })?)?;
    hash.set("hmac", Function::new(ctx.clone(), |ctx: Ctx<'_>, algo: String, key: String, data: String| -> Result<String, rquickjs::Error> {
        hmac_hex(&algo, key.as_bytes(), data.as_bytes()).ok_or_else(|| Exception::throw_message(&ctx, &format!("hash.hmac: unsupported algorithm '{}'", algo)))
    })?)?;
    cap.set("hash", hash)?;

    let b64 = Object::new(ctx.clone())?;
    b64.set("encode", Function::new(ctx.clone(), |data: String, url_safe: Opt<bool>| -> String {
        if url_safe.0.unwrap_or(true) {
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(data.as_bytes())
        } else {
            base64::engine::general_purpose::STANDARD.encode(data.as_bytes())
        }
    })?)?;
    b64.set("decode", Function::new(ctx.clone(), |ctx: Ctx<'_>, data: String| -> Result<String, rquickjs::Error> {
        let cleaned: Vec<u8> = data.as_bytes().iter().copied().filter(|b| *b != 61).collect();
        let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(&cleaned)
            .or_else(|_| base64::engine::general_purpose::STANDARD.decode(data.as_bytes()))
            .map_err(|_| Exception::throw_message(&ctx, "base64.decode: invalid input"))?;
        String::from_utf8(decoded).map_err(|_| Exception::throw_message(&ctx, "base64.decode: result is not UTF-8"))
    })?)?;
    cap.set("base64", b64)?;

    let rnd = Object::new(ctx.clone())?;
    rnd.set("hex", Function::new(ctx.clone(), |n: u32| -> String {
        let mut buf = vec![0u8; n.min(1024) as usize];
        rand::rng().fill(&mut buf[..]);
        hex::encode(buf)
    })?)?;
    rnd.set("int", Function::new(ctx.clone(), |lo: i64, hi: i64| -> i64 {
        let (lo, hi) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        rand::rng().random_range(lo..=hi)
    })?)?;
    rnd.set("uuid", Function::new(ctx.clone(), || -> String {
        let mut b = [0u8; 16];
        rand::rng().fill(&mut b[..]);
        b[6] = (b[6] & 0x0f) | 0x40;
        b[8] = (b[8] & 0x3f) | 0x80;
        let h = hex::encode(b);
        format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
    })?)?;
    cap.set("rand", rnd)?;

    let http_obj = Object::new(ctx.clone())?;
    http_obj.set("json", make_http(ctx, http.clone(), handle.clone(), true)?)?;
    http_obj.set("text", make_http(ctx, http, handle, false)?)?;
    cap.set("http", http_obj)?;

    ctx.globals().set("ctx", cap)?;
    Ok(())
}

fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0)
}

fn digest_hex(algo: &str, data: &[u8]) -> Option<String> {
    match algo.to_ascii_lowercase().as_str() {
        "md5" => {
            use md5::Md5;
            let mut h = Md5::new();
            h.update(data);
            Some(hex::encode(h.finalize()))
        }
        "sha1" => {
            use sha1::Sha1;
            let mut h = Sha1::new();
            h.update(data);
            Some(hex::encode(h.finalize()))
        }
        "sha256" => Some(hex::encode(Sha256::digest(data))),
        _ => None,
    }
}

fn hmac_hex(algo: &str, key: &[u8], data: &[u8]) -> Option<String> {
    macro_rules! hm {
        ($t:ty) => {{
            let mut mac = Hmac::<$t>::new_from_slice(key).ok()?;
            mac.update(data);
            Some(hex::encode(mac.finalize().into_bytes()))
        }};
    }
    match algo.to_ascii_lowercase().as_str() {
        "sha256" => hm!(Sha256),
        "sha1" => hm!(sha1::Sha1),
        "md5" => hm!(md5::Md5),
        _ => None,
    }
}

/// Build http.json / http.text. Requests are sequential: the call returns once the bridge answers.
fn make_http<'js>(ctx: &Ctx<'js>, http: Arc<dyn HttpBridge>, handle: tokio::runtime::Handle, as_json: bool) -> rquickjs::Result<Function<'js>> {
    Function::new(ctx.clone(), move |ctx: Ctx<'js>, url: String, opts: Opt<Object<'js>>| -> rquickjs::Result<Value<'js>> {
        let req = build_request(&ctx, &url, opts)?;
        let fut = http.request(req);
        // Runs on a blocking thread (spawn_blocking), so blocking on the bridge future is allowed.
        let resp = handle.block_on(fut)
            .map_err(|e| Exception::throw_message(&ctx, &e))?;
        render(&ctx, resp, as_json).map_err(|e| Exception::throw_message(&ctx, &e))
    })
}

fn render<'js>(ctx: &Ctx<'js>, resp: HttpResponse, as_json: bool) -> Result<Value<'js>, String> {
    if resp.status >= 400 {
        return Err(format!("HTTP {}", resp.status));
    }
    if as_json {
        let v: serde_json::Value = serde_json::from_str(&resp.body).map_err(|e| format!("response is not JSON: {e}"))?;
        json_to_js(ctx, &v).map_err(|e| e.to_string())
    } else {
        let v = serde_json::json!({ "status": resp.status, "headers": resp.headers, "body": resp.body });
        json_to_js(ctx, &v).map_err(|e| e.to_string())
    }
}

fn build_request<'js>(ctx: &Ctx<'js>, url: &str, opts: Opt<Object<'js>>) -> rquickjs::Result<HttpRequest> {
    #[derive(serde::Deserialize)]
    struct Opts {
        #[serde(default)]
        method: Option<String>,
        #[serde(default)]
        query: BTreeMap<String, String>,
        #[serde(default)]
        headers: BTreeMap<String, String>,
        #[serde(default)]
        body: Option<serde_json::Value>,
        #[serde(default)]
        timeout_ms: Option<u64>,
    }
    let mut req = HttpRequest { method: "GET".into(), url: url.to_string(), query: BTreeMap::new(), headers: BTreeMap::new(), body: None, timeout_ms: None };
    if let Some(obj) = opts.0 {
        let v = js_to_json(&obj.into_value())?;
        let o: Opts = serde_json::from_value(v).map_err(|_| Exception::throw_message(ctx, "http: invalid options"))?;
        if let Some(m) = o.method {
            let m = m.to_ascii_uppercase();
            if m != "GET" && m != "POST" {
                return Err(Exception::throw_message(ctx, "http: only GET and POST are allowed"));
            }
            req.method = m;
        }
        req.query = o.query;
        req.headers = o.headers;
        req.body = o.body.map(|b| match b {
            serde_json::Value::String(s) => s,
            other => other.to_string(),
        });
        req.timeout_ms = o.timeout_ms;
    }
    if !(req.url.starts_with("http://") || req.url.starts_with("https://")) {
        return Err(Exception::throw_message(ctx, "http: url must be absolute http(s)"));
    }
    Ok(req)
}
