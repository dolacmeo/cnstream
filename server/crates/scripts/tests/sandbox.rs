//! Sandbox contract tests: capability surface, async bridge, limits.

use std::sync::Arc;
use std::time::Duration;

use cnstream_scripts::{HttpBridge, HttpRequest, HttpResponse, Limits, NoHttp, ScriptError, ScriptRuntime};
use futures::future::BoxFuture;
use serde_json::json;

struct EchoAfterDelay;

impl HttpBridge for EchoAfterDelay {
    fn request(&self, req: HttpRequest) -> BoxFuture<'static, Result<HttpResponse, String>> {
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            Ok(HttpResponse { status: 200, headers: Default::default(), body: format!("{{\"url\":\"{}\",\"q\":\"{}\"}}", req.url, req.query.get("a").cloned().unwrap_or_default()) })
        })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn capabilities_surface_and_sync_result() {
    let rt = ScriptRuntime::new(Limits::default(), Arc::new(NoHttp));
    let src = r#"export default {
        id: "t", version: 1,
        async resolve(ctx, input) {
            return {
                n: input.n * 2,
                digest: ctx.hash.digest("sha256", "abc").slice(0, 8),
                b64: ctx.base64.encode("hi"),
                hasProcess: typeof process,
                hasRequire: typeof require,
                hasFs: typeof ctx.fs,
                keys: Object.keys(ctx).sort(),
            };
        },
    };"#;
    let out = rt.call(src, "resolve", json!({ "n": 21 })).await.unwrap();
    assert_eq!(out["n"], 42);
    assert_eq!(out["digest"], "ba7816bf");
    assert_eq!(out["b64"], "aGk");
    assert_eq!(out["hasProcess"], "undefined");
    assert_eq!(out["hasRequire"], "undefined");
    assert_eq!(out["hasFs"], "undefined");
    assert_eq!(out["keys"], json!(["base64", "hash", "http", "log", "now", "rand"]));
}

#[tokio::test(flavor = "multi_thread")]
async fn async_bridge_is_pumped_to_completion() {
    let rt = ScriptRuntime::new(Limits::default(), Arc::new(EchoAfterDelay));
    let src = r#"export default { async resolve(ctx) {
        const r = await ctx.http.json("https://example.invalid/x", { query: { a: "1" } });
        return { url: r.url, q: r.q };
    } };"#;
    let out = rt.call(src, "resolve", json!(null)).await.unwrap();
    assert_eq!(out["url"], "https://example.invalid/x");
    assert_eq!(out["q"], "1");
}

#[tokio::test(flavor = "multi_thread")]
async fn timeout_is_enforced() {
    let rt = ScriptRuntime::new(Limits { timeout: Duration::from_millis(200), ..Limits::default() }, Arc::new(NoHttp));
    let err = rt.call("export default { resolve() { while (true) {} } };", "resolve", json!(null)).await.unwrap_err();
    assert!(matches!(err, ScriptError::Timeout(_)), "{err}");
}

#[tokio::test(flavor = "multi_thread")]
async fn memory_limit_is_enforced() {
    let rt = ScriptRuntime::new(Limits { memory_bytes: 2 * 1024 * 1024, ..Limits::default() }, Arc::new(NoHttp));
    let err = rt.call("export default { resolve() { const a = []; while (true) a.push(new Array(10000).fill(1)); } };", "resolve", json!(null)).await.unwrap_err();
    assert!(matches!(err, ScriptError::Runtime(_)), "{err}");
}

#[test]
fn compile_errors_are_reported_without_running() {
    let rt = ScriptRuntime::new(Limits::default(), Arc::new(NoHttp));
    assert!(matches!(rt.validate("export default {"), Err(ScriptError::Compile(_))));
    assert!(rt.validate("export default { resolve(ctx, input) { return input; } };").is_ok());
}
