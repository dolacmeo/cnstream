//! The single network capability scripts get: an injected HTTP bridge.
//! The bridge lives in the server and enforces timeouts, rate limits and the domain policy.

use std::collections::BTreeMap;

use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};

/// A request from a script.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HttpRequest {
    /// HTTP method (GET or POST).
    pub method: String,
    /// Absolute URL.
    pub url: String,
    /// Query parameters appended to the URL.
    #[serde(default)]
    pub query: BTreeMap<String, String>,
    /// Extra headers (the bridge may drop forbidden ones).
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// Body text.
    #[serde(default)]
    pub body: Option<String>,
    /// Per-request timeout.
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

/// A response handed back to the script.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HttpResponse {
    /// Status code.
    pub status: u16,
    /// Response headers (lowercase names).
    pub headers: BTreeMap<String, String>,
    /// Body as text.
    pub body: String,
}

/// Implemented by the server; scripts never do networking themselves.
pub trait HttpBridge: Send + Sync {
    /// Perform the request.
    fn request(&self, req: HttpRequest) -> BoxFuture<'static, Result<HttpResponse, String>>;
}

/// A bridge that always fails; useful for compile-only validation and tests.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoHttp;

impl HttpBridge for NoHttp {
    fn request(&self, _req: HttpRequest) -> BoxFuture<'static, Result<HttpResponse, String>> {
        Box::pin(async { Err("http capability is not available in this context".into()) })
    }
}
