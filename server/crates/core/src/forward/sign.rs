//! Signed proxy URLs: /p/{exp}/{sig}/{percent-encoded target}.

use hmac::{Hmac, Mac};
use base64::Engine;
use hmac::KeyInit;
use sha2::Sha256;

/// Sign a target URL; exp is a unix timestamp in seconds.
pub fn sign(secret: &[u8], exp: u64, target: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("hmac accepts any key length");
    mac.update(exp.to_string().as_bytes());
    mac.update(b"\n");
    mac.update(target.as_bytes());
    let tag = mac.finalize().into_bytes();
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&tag[..16])
}

/// Constant-time comparison of the expected and supplied signatures.
pub fn verify(secret: &[u8], exp: u64, target: &str, supplied: &str) -> bool {
    let expected = sign(secret, exp, target);
    if expected.len() != supplied.len() { return false; }
    expected.bytes().zip(supplied.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

/// Build the proxy path for a target URL.
pub fn proxy_path(secret: &[u8], exp: u64, target: &str) -> String {
    const SET: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');
    format!("/p/{exp}/{}/{}", sign(secret, exp, target), percent_encoding::utf8_percent_encode(target, SET))
}

/// Parse a proxy path (after /p/). Returns (exp, sig, target).
pub fn parse_proxy_path(rest: &str) -> Option<(u64, String, String)> {
    let mut parts = rest.splitn(3, '/');
    let exp: u64 = parts.next()?.parse().ok()?;
    let sig = parts.next()?.to_string();
    let encoded = parts.next()?;
    let target = percent_encoding::percent_decode_str(encoded).decode_utf8().ok()?.into_owned();
    Some((exp, sig, target))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_roundtrip_and_tamper() {
        let secret = b"0123456789abcdef0123456789abcdef";
        let target = "https://example.com/live/a.m3u8?token={{SECRET_abc}}&b=1";
        let path = proxy_path(secret, 1_800_000_000, target);
        let (exp, sig, decoded) = parse_proxy_path(path.trim_start_matches("/p/")).unwrap();
        assert_eq!(exp, 1_800_000_000);
        assert_eq!(decoded, target);
        assert!(verify(secret, exp, &decoded, &sig));
        assert!(!verify(secret, exp, "https://evil.example/", &sig));
        assert!(!verify(b"other", exp, &decoded, &sig));
    }
}
