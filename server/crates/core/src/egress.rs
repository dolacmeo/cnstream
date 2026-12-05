//! Egress self-check: which IP / region the requests come from.

use serde::{Deserialize, Serialize};

/// Result of the egress check.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Egress {
    /// Public IP observed.
    pub ip: String,
    /// ISO country code.
    pub country: String,
    /// cn or overseas (only cn is authoritative for probing).
    pub region: String,
}

/// Query the egress region. Uses plain HTTP endpoints reachable from anywhere; never fatal.
pub async fn check(client: &reqwest::Client) -> Option<Egress> {
    #[derive(Deserialize)]
    struct IpApi { #[serde(default)] query: String, #[serde(default, rename = "countryCode")] country_code: String }
    #[derive(Deserialize)]
    struct IpInfo { #[serde(default)] ip: String, #[serde(default)] country: String }
    if let Ok(resp) = client.get("http://ip-api.com/json/?fields=query,countryCode").timeout(std::time::Duration::from_secs(6)).send().await {
        if let Ok(doc) = resp.json::<IpApi>().await {
            if !doc.query.is_empty() {
                let region = if doc.country_code.eq_ignore_ascii_case("CN") { "cn" } else { "overseas" };
                return Some(Egress { ip: doc.query, country: doc.country_code, region: region.into() });
            }
        }
    }
    if let Ok(resp) = client.get("https://ipinfo.io/json").timeout(std::time::Duration::from_secs(6)).send().await {
        if let Ok(doc) = resp.json::<IpInfo>().await {
            let region = if doc.country.eq_ignore_ascii_case("CN") { "cn" } else { "overseas" };
            return Some(Egress { ip: doc.ip, country: doc.country, region: region.into() });
        }
    }
    None
}
