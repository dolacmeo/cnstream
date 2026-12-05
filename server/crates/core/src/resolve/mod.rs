//! Platform resolvers for network live rooms, VOD sites (maccms) and music platforms.
//!
//! Only public, login-free interfaces are used. Platform APIs are called with a browser-like User-Agent and the
//! platform's own Referer (the same request a browser visiting the platform makes). Media URLs are forwarded
//! as-is: the proxy never injects Referer / Cookie, so a CDN that demands them is reported as `blocked`.

pub mod live;
pub mod music;
pub mod shared;
pub mod vod;
