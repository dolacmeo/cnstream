//! Running one script call on a dedicated blocking thread in a fresh QuickJS runtime with memory and time limits.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use rquickjs::{Context, Module, Promise, Runtime};
use serde_json::Value as J;

use crate::capabilities;
use crate::convert::{json_to_js, js_to_json};
use crate::error::ScriptError;
use crate::http::HttpBridge;

/// Resource limits for one script call.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Wall-clock limit per call.
    pub timeout: Duration,
    /// QuickJS heap limit in bytes.
    pub memory_bytes: usize,
    /// Stack size in bytes.
    pub stack_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { timeout: Duration::from_secs(5), memory_bytes: 16 * 1024 * 1024, stack_bytes: 1024 * 1024 }
    }
}

/// Runs scripts; cheap to clone (shared internals).
#[derive(Clone)]
pub struct ScriptRuntime {
    limits: Limits,
    http: Arc<dyn HttpBridge>,
}

impl ScriptRuntime {
    /// New runtime with the given HTTP bridge.
    pub fn new(limits: Limits, http: Arc<dyn HttpBridge>) -> Self {
        Self { limits, http }
    }

    /// The configured limits.
    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// Compile-only validation used during config load. Never executes the module body.
    pub fn validate(&self, source: &str) -> Result<(), ScriptError> {
        let limits = self.limits;
        let stop = Arc::new(AtomicBool::new(false));
        let watchdog = Watchdog::start(stop.clone(), limits.timeout);
        let stop_js = stop.clone();
        let source = source.to_string();
        let outcome = std::thread::spawn(move || {
            let (_rt, ctx) = fresh_runtime(limits, stop_js)?;
            ctx.with(|ctx| {
                Module::declare(ctx.clone(), "cnstream-script", source.as_bytes())
                    .map(|_| ())
                    .map_err(|e| ScriptError::Compile(fmt_err(&ctx, e)))
            })
        })
        .join();
        drop(watchdog);
        if stop.load(Ordering::SeqCst) {
            return Err(ScriptError::Timeout(limits.timeout));
        }
        outcome.unwrap_or_else(|_| Err(ScriptError::Host("validator thread panicked".into())))
    }

    /// Call export default.{fn_name}(ctx, input) and return its JSON result.
    pub async fn call(&self, source: &str, fn_name: &str, input: J) -> Result<J, ScriptError> {
        let this = self.clone();
        let source = source.to_string();
        let fn_name = fn_name.to_string();
        let handle = tokio::runtime::Handle::current();
        let joined = tokio::task::spawn_blocking(move || this.run(&source, &fn_name, input, handle)).await;
        match joined {
            Ok(r) => r,
            Err(e) => Err(ScriptError::Host(e.to_string())),
        }
    }

    fn run(&self, source: &str, fn_name: &str, input: J, handle: tokio::runtime::Handle) -> Result<J, ScriptError> {
        let limits = self.limits;
        let http = self.http.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let watchdog = Watchdog::start(stop.clone(), limits.timeout);
        let stop_js = stop.clone();
        let handle = handle.clone();
        let source = source.to_string();
        let fn_name = fn_name.to_string();
        let outcome = std::thread::spawn(move || {
            let (_rt, ctx) = fresh_runtime(limits, stop_js)?;
            ctx.with(|ctx| {
                let result = run_body(&ctx, &source, &fn_name, input, http, limits, handle);
                // Never leave a pending JS exception behind: it would keep objects alive past teardown.
                let _ = ctx.catch();
                result
            })
        })
        .join();
        drop(watchdog);
        if stop.load(Ordering::SeqCst) {
            return Err(ScriptError::Timeout(limits.timeout));
        }
        outcome.unwrap_or_else(|_| Err(ScriptError::Host("script thread panicked".into())))
    }
}

fn fresh_runtime(limits: Limits, stop: Arc<AtomicBool>) -> Result<(Runtime, Context), ScriptError> {
    let rt = Runtime::new().map_err(|e| ScriptError::Host(e.to_string()))?;
    rt.set_memory_limit(limits.memory_bytes);
    rt.set_max_stack_size(limits.stack_bytes);
    rt.set_interrupt_handler(Some(Box::new(move || stop.load(Ordering::SeqCst))));
    let ctx = Context::full(&rt).map_err(|e| ScriptError::Host(e.to_string()))?;
    Ok((rt, ctx))
}

fn run_body<'js>(
    ctx: &rquickjs::Ctx<'js>,
    source: &str,
    fn_name: &str,
    input: J,
    http: Arc<dyn HttpBridge>,
    limits: Limits,
    handle: tokio::runtime::Handle,
) -> Result<J, ScriptError> {
    capabilities::install(ctx, http, handle).map_err(|e| ScriptError::Host(e.to_string()))?;
    let module = Module::declare(ctx.clone(), "cnstream-script", source.as_bytes()).map_err(|e| ScriptError::Compile(fmt_err(ctx, e)))?;
    let (module, eval_promise) = module.eval().map_err(|e| ScriptError::Compile(fmt_err(ctx, e)))?;
    match eval_promise.result::<rquickjs::Value>() {
        None => return Err(ScriptError::Compile("top-level await is not supported".into())),
        Some(Err(e)) => return Err(ScriptError::Compile(fmt_err(ctx, e))),
        Some(Ok(_)) => {}
    }
    let default: rquickjs::Value = module.get("default").map_err(|e| ScriptError::Compile(format!("missing default export: {e}")))?;
    let obj = default.as_object().ok_or_else(|| ScriptError::Compile("default export must be an object".into()))?.clone();
    let name: &str = std::ops::Deref::deref(&fn_name);
    let func: rquickjs::Function = obj.get(name).map_err(|_| ScriptError::Compile(format!("default export has no function '{}'", fn_name)))?;
    let cap: rquickjs::Object = ctx.globals().get("ctx").map_err(|e| ScriptError::Host(e.to_string()))?;
    let input_js = json_to_js(ctx, &input).map_err(|e| ScriptError::Host(e.to_string()))?;
    let result: rquickjs::Value = func.call::<_, rquickjs::Value>((cap, input_js)).map_err(|e| ScriptError::Runtime(fmt_err(ctx, e)))?;
    // Awaiting is sequential here: http calls complete before returning, so the promise settles with job pumping alone.
    let final_value = match Promise::from_value(result.clone()) {
        Ok(p) => p.finish::<rquickjs::Value>().map_err(|e| ScriptError::Runtime(format!("script rejected: {}", fmt_err(ctx, e))))?,
        Err(_) => result,
    };
    let _ = limits;
    js_to_json(&final_value).map_err(|e| ScriptError::Runtime(format!("result is not JSON-serialisable: {e}")))
}

fn fmt_err(ctx: &rquickjs::Ctx<'_>, e: rquickjs::Error) -> String {
    match e {
        rquickjs::Error::Exception => {
            let v = ctx.catch();
            let msg = v.as_exception().and_then(|ex| ex.message()).map(|m| m.to_string()).unwrap_or_default();
            if msg.is_empty() {
                v.as_string().map(|s| s.to_string().unwrap_or_default()).unwrap_or_else(|| "script error".into())
            } else {
                msg
            }
        }
        other => other.to_string(),
    }
}

/// Sets the stop flag after the timeout unless it is dropped first.
struct Watchdog {
    tx: Option<mpsc::Sender<()>>,
    handle: Option<JoinHandle<()>>,
}

impl Watchdog {
    fn start(stop: Arc<AtomicBool>, timeout: Duration) -> Self {
        let (tx, rx) = mpsc::channel::<()>();
        let handle = std::thread::spawn(move || {
            if let Err(RecvTimeoutError::Timeout) = rx.recv_timeout(timeout) {
                stop.store(true, Ordering::SeqCst);
            }
        });
        Self { tx: Some(tx), handle: Some(handle) }
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(());
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}
