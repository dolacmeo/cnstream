//! List parsers. Each returns raw entries; normalisation happens in the collect pipeline.

pub mod m3u;
pub mod pls;
pub mod txt;

/// One parsed line before normalisation.
#[derive(Debug, Clone)]
pub struct RawEntry {
    /// Display name.
    pub name: String,
    /// Raw URL text.
    pub url: String,
    /// Declared group (group-title / #genre# / first tag).
    pub group: Option<String>,
    /// tvg-id when present.
    pub tvg_id: Option<String>,
    /// Original #EXTINF line.
    pub extinf: Option<String>,
}

/// Parse by kind name; unknown kinds yield an error.
pub fn parse_list(kind: &str, text: &str) -> Result<Vec<RawEntry>, String> {
    match kind {
        "m3u" => Ok(m3u::parse(text)),
        "txt" => Ok(txt::parse(text)),
        "pls" => Ok(pls::parse(text)),
        other => Err(format!("unsupported list kind {other}")),
    }
}
