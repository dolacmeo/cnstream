//! Sandboxed script runtime (QuickJS) with an explicit capability surface.
//!
//! Scripts are ES modules under config/scripts/**.js exporting { id, version, type, resolve(ctx, input) }.
//! The ctx object they receive offers exactly: http, log, now, hash, hmac, base64, rand.
//! There is no fs, no process, no raw net.

pub mod capabilities;
pub mod convert;
pub mod error;
pub mod http;
pub mod runtime;

pub use error::ScriptError;
pub use http::{HttpBridge, HttpRequest, HttpResponse, NoHttp};
pub use runtime::{Limits, ScriptRuntime};
