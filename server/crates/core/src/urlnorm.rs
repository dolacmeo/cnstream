//! URL normalisation and dedup keys, ported from scripts/collect.py (norm_url).

use std::net::Ipv6Addr;

use regex::Regex;
use sha1::{Digest, Sha1};
use url::Url;

/// Why a raw URL never reaches the stream table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropKind {
    /// rtp:// udp:// igmp://
    MulticastScheme,
    /// 239.x / /rtp/ / /udp/ in the path or query
    MulticastPath,
    /// Private, loopback, link-local or otherwise invalid
    PrivateOrInvalid,
}

/// A normalised stream URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormUrl {
    /// sha1(scheme|host|path|query)[:16]
    pub key: String,
    /// Lowercase scheme.
    pub scheme: String,
    /// Host with port when non-default.
    pub host: String,
    /// Bare host (punycode for IDNA).
    pub domain: String,
    /// Path, at least /.
    pub path: String,
    /// Query without volatile token parameters, sorted.
    pub query: String,
    /// Rebuilt URL.
    pub url_norm: String,
    /// Original text.
    pub url_raw: String,
}

fn private_host() -> &'static Regex {
    static RE: once_cell::sync::Lazy<Regex> = once_cell::sync::Lazy::new(|| {
        Regex::new(r"^(127\.|0\.0\.0\.0$|10\.|100\.64\.|172\.(1[6-9]|2\d|3[01])\.|192\.168\.|239\.|169\.254\.|\[?::1\]?$)").unwrap()
    });
    &RE
}

fn bad_scheme() -> &'static Regex {
    static RE: once_cell::sync::Lazy<Regex> = once_cell::sync::Lazy::new(|| Regex::new(r"^(?i)(rtp|udp|igmp)://").unwrap());
    &RE
}

fn multicast_path() -> &'static Regex {
    static RE: once_cell::sync::Lazy<Regex> = once_cell::sync::Lazy::new(|| Regex::new(r"(?i)239\.|/rtp/|/udp/").unwrap());
    &RE
}

/// Query parameters that are volatile or carry credentials; they are stripped before
/// hashing so the same stream fetched from different lists dedupes to one key.
///
/// Besides the classic signature family this covers what Chinese IPTV lists actually
/// ship: empty placeholders (zhend, zzhed), operator tokens (auth_key, migutoken,
/// _upt, tsum) and device identifiers (stbId). Content identifiers such as id,
/// Contentid, channel-id, pid, rid must NOT be listed here - they select the stream
/// rather than authenticate it.
const TOKEN_KEYS: [&str; 21] = [
    "token", "sign", "expires", "auth", "key", "wssecret", "wstime", "t", "ts",
    "auth_key", "migutoken", "_upt", "tsum", "k",
    "zsicd", "zzhed", "zjiangsd", "zhend", "zxinjd",
    "authid", "playlive",
];

/// Normalise a raw URL; Err explains why the entry must be dropped.
pub fn norm_url(raw: &str) -> Result<NormUrl, DropKind> {
    let quote = char::from(39);
    let raw = raw.trim().trim_matches('"').trim_matches(quote).to_string();
    if raw.is_empty() {
        return Err(DropKind::PrivateOrInvalid);
    }
    if bad_scheme().is_match(&raw) {
        return Err(DropKind::MulticastScheme);
    }
    let parsed = Url::parse(&raw).map_err(|_| DropKind::PrivateOrInvalid)?;
    let scheme = parsed.scheme().to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http" | "https" | "rtmp" | "rtsp") {
        return Err(DropKind::PrivateOrInvalid);
    }
    let host_bare = parsed.host_str().map(|h| h.trim_matches('[').trim_matches(']').to_ascii_lowercase().trim_end_matches('.').to_string()).unwrap_or_default();
    if host_bare.is_empty() {
        return Err(DropKind::PrivateOrInvalid);
    }
    if host_bare.contains(':') {
        let ip: Ipv6Addr = host_bare.parse().map_err(|_| DropKind::PrivateOrInvalid)?;
        if ip.is_loopback() || ip.is_multicast() || ip.is_unicast_link_local() || ip.is_unique_local() || ip.is_unspecified() {
            return Err(DropKind::PrivateOrInvalid);
        }
    } else if private_host().is_match(&host_bare) {
        return Err(DropKind::PrivateOrInvalid);
    }
    let path = if parsed.path().is_empty() { "/".to_string() } else { parsed.path().to_string() };
    let query_raw = parsed.query().unwrap_or("");
    if multicast_path().is_match(&format!("{path}?{query_raw}")) {
        return Err(DropKind::MulticastPath);
    }
    let shown = if host_bare.contains(':') { format!("[{host_bare}]") } else { host_bare.clone() };
    let host_net = match parsed.port() {
        Some(p) => format!("{shown}:{p}"),
        None => shown,
    };
    let mut pairs: Vec<(String, String)> = url::form_urlencoded::parse(query_raw.as_bytes())
        .filter(|(k, _)| {
            let k = k.to_ascii_lowercase();
            !TOKEN_KEYS.contains(&k.as_str()) && k != "stbid"
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    pairs.sort();
    let query = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(pairs.iter().map(|(k, v)| (k.as_str(), v.as_str()))).finish();
    let key = hex::encode(Sha1::digest(format!("{scheme}|{host_net}|{path}|{query}").as_bytes()))[..16].to_string();
    let url_norm = if query.is_empty() { format!("{scheme}://{host_net}{path}") } else { format!("{scheme}://{host_net}{path}?{query}") };
    Ok(NormUrl { key, scheme, host: host_net, domain: host_bare, path, query, url_norm, url_raw: raw })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_default_port_and_volatile_tokens() {
        let n = norm_url("http://Example.COM:80/live/a.m3u8?token=abc&b=2&a=1").unwrap();
        assert_eq!(n.host, "example.com");
        assert_eq!(n.query, "a=1&b=2");
        assert_eq!(n.url_norm, "http://example.com/live/a.m3u8?a=1&b=2");
        assert_eq!(n.key.len(), 16);
    }

    #[test]
    fn strips_chinese_iptv_placeholder_and_operator_tokens() {
        let a = norm_url("http://pili-live-hls.hebitv.com/hebi/hebi.m3u8?zhend=").unwrap();
        let b = norm_url("http://pili-live-hls.hebitv.com/hebi/hebi.m3u8").unwrap();
        assert_eq!(a.key, b.key);
        let c = norm_url("http://x.example/a.m3u8?auth_key=abc&id=7").unwrap();
        assert_eq!(c.query, "id=7");
        let d = norm_url("http://x.example/a.m3u8?stbId=3&Contentid=42").unwrap();
        assert_eq!(d.query, "Contentid=42");
    }

    #[test]
    fn rejects_private_and_multicast() {
        assert_eq!(norm_url("http://192.168.1.1/a").unwrap_err(), DropKind::PrivateOrInvalid);
        assert_eq!(norm_url("http://127.0.0.1:8080/a").unwrap_err(), DropKind::PrivateOrInvalid);
        assert_eq!(norm_url("rtp://239.1.1.1:5000").unwrap_err(), DropKind::MulticastScheme);
        assert_eq!(norm_url("http://example.com/udp/239.1.1.1:1234").unwrap_err(), DropKind::MulticastPath);
        assert!(norm_url("https://example.com:443/x").unwrap().host == "example.com");
    }
}
