//! Admin token: from CNSTREAM_ADMIN_TOKEN or <data>/admin.token (created on first run).

use std::path::Path;

use rand::RngExt;

/// Header accepted for admin requests.
pub const HEADER: &str = "x-cnstream-admin";

/// Load or create the admin token; the bool is true when a new token was generated.
pub fn load_or_create(data_dir: &Path) -> std::io::Result<(String, bool)> {
    if let Ok(t) = std::env::var("CNSTREAM_ADMIN_TOKEN") {
        if !t.trim().is_empty() {
            return Ok((t.trim().to_string(), false));
        }
    }
    let path = data_dir.join("admin.token");
    if path.exists() {
        let existing = std::fs::read_to_string(&path)?.trim().to_string();
        if !existing.is_empty() {
            return Ok((existing, false));
        }
    }
    std::fs::create_dir_all(data_dir)?;
    let mut bytes = [0u8; 32];
    rand::rng().fill(&mut bytes[..]);
    let token = hex::encode(bytes);
    std::fs::write(&path, &token)?;
    Ok((token, true))
}

/// Load or create the HMAC secret for /p/ signatures (32 random bytes, hex).
pub fn load_or_create_secret(data_dir: &Path) -> std::io::Result<Vec<u8>> {
    if let Ok(s) = std::env::var("CNSTREAM_SECRET") {
        if !s.trim().is_empty() { return Ok(s.trim().as_bytes().to_vec()); }
    }
    let path = data_dir.join("secret.key");
    if path.exists() {
        let existing = std::fs::read_to_string(&path)?.trim().to_string();
        if existing.len() >= 32 { return Ok(match hex::decode(&existing) { Ok(b) => b, Err(_) => existing.into_bytes() }); }
    }
    std::fs::create_dir_all(data_dir)?;
    let mut bytes = [0u8; 32];
    rand::rng().fill(&mut bytes[..]);
    std::fs::write(&path, hex::encode(bytes))?;
    Ok(bytes.to_vec())
}
