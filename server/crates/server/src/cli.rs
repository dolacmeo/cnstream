//! Command-line interface: serve (default), validate-config, export-schema, healthcheck.

use std::io::{Read, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::{Parser, Subcommand};
use utoipa::OpenApi;
use cnstream_core::config::ConfigDirs;

/// cnstream-server
#[derive(Parser, Debug)]
#[command(name = "cnstream-server", version, about = "CNStream local media server: REST + OpenAPI + MCP + forwarding")]
pub struct Cli {
    /// Config directory (sources.d / rules.d / scripts / anchor).
    #[arg(long, default_value = "config")]
    pub config: PathBuf,
    /// Data directory (state.db, admin token, secret).
    #[arg(long, default_value = "data")]
    pub data: PathBuf,
    #[command(subcommand)]
    pub command: Option<Command>,
}

/// Subcommands.
#[derive(Subcommand, Debug, Clone)]
pub enum Command {
    /// Serve HTTP + MCP (default).
    Serve {
        /// Listen address.
        #[arg(long, default_value = "127.0.0.1:8931")]
        listen: SocketAddr,
    },
    /// Validate the configuration and exit.
    ValidateConfig,
    /// Write the OpenAPI document to a file (the same JSON served at /openapi.json).
    Openapi {
        /// Output file.
        #[arg(long, default_value = "docs/openapi.json")]
        out: PathBuf,
    },
    /// Export the JSON Schemas of all configuration types.
    ExportSchema {
        /// Output directory.
        #[arg(long, default_value = "schemas/config")]
        out: PathBuf,
    },
    /// Collect source lists into state.db (fetch, parse, normalise, persist).
    Collect {
        /// Source types to collect, comma separated.
        #[arg(long, value_delimiter = ',', default_value = "radio")]
        types: Vec<String>,
        /// Bypass the raw cache (conditional GET).
        #[arg(long)]
        refresh: bool,
        /// Node name recorded on the run.
        #[arg(long)]
        node: Option<String>,
        /// Explicit upstream proxy.
        #[arg(long)]
        proxy: Option<String>,
        /// Raw cache directory.
        #[arg(long, default_value = "cache")]
        cache: PathBuf,
    },
    /// Verify live platforms end to end (list + resolve one room) and write a machine record.
    Verify {
        /// Platform id; omit to verify every implemented platform.
        #[arg(long)]
        platform: Option<String>,
        /// Output JSON file.
        #[arg(long, default_value = "catalog/live-verify.json")]
        out: PathBuf,
    },
    /// Map the newest run's entries to anchor channels (stream_channel + unmatched).
    Map {
        /// Run id; defaults to the newest run that produced entries.
        #[arg(long)]
        run: Option<String>,
        /// Media type: tv, radio or all.
        #[arg(long, default_value = "all")]
        media: String,
        /// Clear the unmatched table before mapping (rebuild from the latest run).
        #[arg(long)]
        reset_unmatched: bool,
    },
    /// Recompute stream_key across the stored streams with the current URL rules.
    Renorm {
        /// Report what would change without writing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Run one bounded reachability probe round and write probe / probe_history.
    Probe {
        /// Media types to probe.
        #[arg(long, value_delimiter = ',', default_value = "tv,radio")]
        types: Vec<String>,
        /// Candidates per channel (smaller = faster, less complete).
        #[arg(long, default_value = "1")]
        per_channel: usize,
    },
    /// Exit 0 if the server at --base-url is healthy.
    Healthcheck {
        /// Base URL.
        #[arg(long, default_value = "http://127.0.0.1:8931")]
        base_url: String,
    },
}

/// Initialise tracing from RUST_LOG (default: info).
pub fn init_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    tracing_subscriber::fmt().with_env_filter(filter).with_target(false).init();
}

/// Build the config holder plus the script runtime used to validate scripts.
pub fn build_config(config_dir: &Path) -> Result<Arc<cnstream_core::config::ConfigHolder>, Box<dyn std::error::Error + Send + Sync>> {
    let runtime = Arc::new(cnstream_scripts::ScriptRuntime::new(cnstream_scripts::Limits::default(), Arc::new(cnstream_scripts::NoHttp)));
    let validator: cnstream_core::config::ScriptValidator = Arc::new(move |path: &Path| {
        let source = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        runtime.validate(&source).map_err(|e| e.to_string())
    });
    let holder = cnstream_core::config::ConfigHolder::load_initial(ConfigDirs { root: config_dir.to_path_buf() }, validator)?;
    Ok(holder)
}

/// Execute the CLI.
pub async fn dispatch(cli: Cli) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    match cli.command.clone().unwrap_or(Command::Serve { listen: "127.0.0.1:8931".parse().unwrap() }) {
        Command::ValidateConfig => {
            let holder = build_config(&cli.config)?;
            let snap = holder.get();
            println!("config ok: version {} files {} sources {} scripts {}", snap.version, snap.files.len(), snap.sources.len(), snap.scripts.len());
            Ok(())
        }
        Command::Openapi { out } => {
            let doc = crate::http::ApiDoc::openapi();
            if let Some(parent) = out.parent() { std::fs::create_dir_all(parent)?; }
            std::fs::write(&out, serde_json::to_string_pretty(&doc)?)?;
            println!("openapi written to {} ({} paths)", out.display(), doc.paths.paths.len());
            Ok(())
        }
        Command::ExportSchema { out } => {
            let schemas = cnstream_core::config::json_schemas();
            std::fs::create_dir_all(&out)?;
            for (name, schema) in schemas.as_object().into_iter().flatten() {
                if name == "$schema" {
                    continue;
                }
                let file = out.join(format!("{name}.schema.json"));
                let mut doc = serde_json::Map::new();
                doc.insert("$schema".into(), schemas["$schema"].clone());
                if let serde_json::Value::Object(map) = schema {
                    for (k, v) in map {
                        doc.insert(k.clone(), v.clone());
                    }
                }
                std::fs::write(file, serde_json::to_string_pretty(&serde_json::Value::Object(doc))?)?;
            }
            println!("schemas written to {}", out.display());
            Ok(())
        }
        Command::Healthcheck { base_url } => healthcheck(&base_url).await,
        Command::Probe { types, per_channel } => run_probe(&cli, types, per_channel).await,
        Command::Map { run, media, reset_unmatched } => run_map(&cli, run, media, reset_unmatched),
        Command::Verify { platform, out } => run_verify(platform, out).await,
        Command::Renorm { dry_run } => {
            let store = cnstream_core::store::Store::open(&cli.data.join("state.db"))?;
            if let Ok(sql) = std::fs::read_to_string(cli.data.join("schema.sql")) { store.ensure_schema(&sql)?; }
            let r = crate::renorm::run(store.connection(), dry_run);
            let _ = store.checkpoint();
            r
        }
        Command::Collect { types, refresh, node, proxy, cache } => run_collect(&cli, types, refresh, node, proxy, cache).await,
        Command::Serve { listen } => serve(&cli.config, &cli.data, listen).await,
    }
}

async fn serve(config_dir: &Path, data_dir: &Path, listen: SocketAddr) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let config = build_config(config_dir)?;
    let (admin_token, created) = crate::admin::load_or_create(data_dir)?;
    if created {
        tracing::info!(path = %data_dir.join("admin.token").display(), "admin token created");
    }
    // The config directory may be mounted read-only; the manifest is a generated artifact, so it lives next to the data and never aborts startup.
    if let Err(e) = config.write_manifest(&data_dir.join("manifest.json")) {
        tracing::warn!(error = %e, "could not write manifest.json");
    }
    let secret = crate::admin::load_or_create_secret(data_dir)?;
    let proxy = crate::build_proxy(&config.get().rules.forward, &config.get().sources)?;
    let state = Arc::new(crate::AppState { config, admin_token, secret, proxy: arc_swap::ArcSwap::from_pointee(proxy), db_path: data_dir.join("state.db"), config_dir: config_dir.to_path_buf(), anchor: arc_swap::ArcSwap::from_pointee(crate::load_anchor(config_dir)), logos_dir: data_dir.join("logos"), logos: arc_swap::ArcSwap::from_pointee(crate::logos::scan(&data_dir.join("logos"))), probe: std::sync::Arc::new(tokio::sync::Mutex::new(crate::probe::Progress::default())), started_at: std::time::Instant::now() });
    let snap = state.config.get();
    tracing::info!(version = %cnstream_core::VERSION, config = %snap.version, sources = snap.sources.len(), scripts = snap.scripts.len(), "cnstream-server starting");
    if listen.ip().is_unspecified() {
        tracing::warn!("listening on all interfaces; this server is meant for 127.0.0.1 or an explicit LAN address");
    }
    {
        // Periodic reachability probe: off unless settings.yaml turns it on; intervals come from rules.d/70-schedule.yaml.
        let settings = cnstream_core::settings::Settings::load(&config_dir.join("settings.yaml")).unwrap_or_default();
        if settings.probe.enabled {
            let st = state.clone();
            tokio::spawn(async move { tokio::time::sleep(std::time::Duration::from_secs(3)).await; probe_loop(st, "tv", 12, "iptv").await; });
            let st = state.clone();
            tokio::spawn(async move { tokio::time::sleep(std::time::Duration::from_secs(3)).await; probe_loop(st, "radio", 3, "radio").await; });
        } else {
            tracing::info!("reachability probe disabled (settings.yaml probe.enabled: false); POST /api/v1/admin/probe still works");
        }
    }
    let app = crate::http::build_router(state);
    let listener = tokio::net::TcpListener::bind(listen).await?;
    tracing::info!(%listen, "listening");
    axum::serve(listener, app).await?;
    Ok(())
}

async fn healthcheck(base_url: &str) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let host_port = base_url.trim_start_matches("http://").trim_end_matches('/').to_string();
    let mut stream = std::net::TcpStream::connect(&host_port)?;
    stream.set_read_timeout(Some(std::time::Duration::from_secs(3)))?;
    write!(stream, "GET /api/v1/health HTTP/1.1\r\nHost: {host_port}\r\nConnection: close\r\n\r\n")?;
    let mut buf = String::new();
    stream.read_to_string(&mut buf)?;
    let ok = buf.starts_with("HTTP/1.1 200") || buf.starts_with("HTTP/1.0 200");
    if ok {
        println!("healthy");
        Ok(())
    } else {
        Err(format!("unhealthy: {}", buf.lines().next().unwrap_or("no response")).into())
    }
}

/// Build the shared server state without starting the HTTP listener (probe command).
async fn probe_state(cli: &Cli) -> Result<Arc<crate::AppState>, Box<dyn std::error::Error + Send + Sync>> {
    let config = build_config(&cli.config)?;
    let (admin_token, _) = crate::admin::load_or_create(&cli.data)?;
    let secret = crate::admin::load_or_create_secret(&cli.data)?;
    let proxy = crate::build_proxy(&config.get().rules.forward, &config.get().sources)?;
    Ok(Arc::new(crate::AppState {
        config, admin_token, secret,
        proxy: arc_swap::ArcSwap::from_pointee(proxy),
        db_path: cli.data.join("state.db"),
        config_dir: cli.config.clone(),
        anchor: arc_swap::ArcSwap::from_pointee(crate::load_anchor(&cli.config)),
        logos_dir: cli.data.join("logos"),
        logos: arc_swap::ArcSwap::from_pointee(crate::logos::scan(&cli.data.join("logos"))),
        probe: std::sync::Arc::new(tokio::sync::Mutex::new(crate::probe::Progress::default())),
        started_at: std::time::Instant::now(),
    }))
}

/// Run one bounded probe round for each requested media type.
async fn run_probe(cli: &Cli, types: Vec<String>, per_channel: usize) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if per_channel == 0 { return Err("per-channel must be >= 1".into()); }
    let state = probe_state(cli).await?;
    for media in &types {
        let media = match media.trim() { "tv" | "iptv" => "tv", "radio" => "radio", other => return Err(format!("unknown media type {other}").into()) };
        crate::probe::run(state.clone(), media, per_channel).await;
        let p = state.probe.lock().await.clone();
        println!("{media}: done={} ok={} total={}", p.done, p.ok, p.total);
    }
    cnstream_core::store::Store::open(&cli.data.join("state.db"))?.checkpoint()?;
    Ok(())
}

/// Run one media type repeatedly with the interval from rules.d/70-schedule.yaml (`probe.<key>`).
async fn probe_loop(state: std::sync::Arc<crate::AppState>, media: &str, per_channel: usize, key: &str) {
    let mut first = true;
    loop {
        if !first {
            let interval = {
                let snap = state.config.get();
                let raw = match key { "iptv" => &snap.rules.schedule.probe.iptv, _ => &snap.rules.schedule.probe.radio };
                raw.clone()
            };
            let secs = cnstream_core::config::rules::parse_interval(&interval).unwrap_or(6 * 3600).max(300);
            tokio::time::sleep(std::time::Duration::from_secs(secs)).await;
        }
        first = false;
        crate::probe::run(state.clone(), media, per_channel).await;
    }
}

/// Verify one or all live platforms: list one page and resolve the first room, recording the outcome.
///
/// The JSON record is merged into catalog/live-platforms.yaml by scripts/apply_live_verify.py
/// (implemented / last_verified_at / verify_method), which is what fixlist §S-4 asks for.
async fn run_verify(platform: Option<String>, out: std::path::PathBuf) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let client = cnstream_core::resolve::shared::client()?;
    let ids: Vec<String> = match &platform {
        Some(id) => {
            if cnstream_core::resolve::live::platform(id).is_none() { return Err(format!("unknown platform {id}").into()); }
            vec![id.clone()]
        }
        None => cnstream_core::resolve::live::PLATFORMS.iter().filter(|p| p.supported).map(|p| p.id.to_string()).collect(),
    };
    let mut records = Vec::new();
    for id in ids {
        let started = std::time::Instant::now();
        let listed = cnstream_core::resolve::live::list_page(&client, &id, &cnstream_core::resolve::live::ListOptions { page: 1, page_size: 5, ..Default::default() }).await;
        let mut record = serde_json::json!({ "platform": id, "verified_at": chrono::Utc::now().to_rfc3339(), "list_ok": false, "resolve_ok": false, "rooms": 0, "sample_room": null, "error": null, "ms": 0 });
        match listed {
            Ok(rooms) => {
                record["list_ok"] = serde_json::json!(true);
                record["rooms"] = serde_json::json!(rooms.len());
                if let Some(first) = rooms.first() {
                    record["sample_room"] = serde_json::json!(first.id);
                    match cnstream_core::resolve::live::resolve(&client, &id, &first.id).await {
                        Ok(stream) => {
                            record["resolve_ok"] = serde_json::json!(true);
                            record["protocol"] = serde_json::json!(stream.protocol);
                            record["title"] = serde_json::json!(stream.title);
                        }
                        Err(e) => record["error"] = serde_json::json!(e),
                    }
                }
            }
            Err(e) => record["error"] = serde_json::json!(e),
        }
        record["ms"] = serde_json::json!(started.elapsed().as_millis() as u64);
        println!("{:<10} list={:<5} resolve={:<5} rooms={:<3} {}ms", id, record["list_ok"], record["resolve_ok"], record["rooms"], record["ms"]);
        records.push(record);
    }
    if let Some(parent) = out.parent() { std::fs::create_dir_all(parent)?; }
    std::fs::write(&out, serde_json::to_string_pretty(&serde_json::json!({ "schema": "cnstream/live-verify/v1", "generated_at": chrono::Utc::now().to_rfc3339(), "platforms": records }))?)?;
    println!("verify written to {}", out.display());
    Ok(())
}

fn run_map(cli: &Cli, run: Option<String>, media: String, reset_unmatched: bool) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let anchor = crate::load_anchor(&cli.config);
    if anchor.is_empty() {
        return Err("anchor is empty: run scripts/import_cnrtinfos.py first (config/anchor/cnrtinfos.json)".into());
    }
    let store = cnstream_core::store::Store::open(&cli.data.join("state.db"))?;
    // Bring an older database up to date first: `entry.stream_key` is new, and without the
    // backfill every pre-existing entry would look unmapped to the playlist and candidate queries.
    if let Ok(sql) = std::fs::read_to_string(cli.data.join("schema.sql")) { store.ensure_schema(&sql)?; }
    if reset_unmatched { store.clear_unmatched()?; }
    for media in parse_media(&media)? {
        let run_id = match &run {
            Some(id) => id.clone(),
            None => cnstream_core::candidates::latest_run(&store.connection(), media).map_err(|e| format!("no entries for {media}: {e}"))?,
        };
        let stats = store.map_channels(&anchor, &run_id, &chrono::Utc::now().to_rfc3339())?;
        println!("{media}: run {run_id}  entries {}  mapped {}  unmatched {}", stats.entries, stats.mapped, stats.unmatched);
        println!("  noise {}  group_conflict {}  tvg_bulk {}  stream_conflict_entries {}  unresolved_streams {}  inherited {}", stats.noise, stats.group_conflict, stats.tvg_bulk, stats.stream_conflict_entries, stats.unresolved_streams, stats.inherited);
        // Experiment aid: dump the per-entry result so a review can tell which entry is still mapped.
        if let Ok(path) = std::env::var("CNSTREAM_DUMP_ENTRIES") {
            if let Ok(resolved) = cnstream_core::candidates::resolve_run(&store.connection(), &anchor, &run_id) {
                use std::io::Write;
                if let Ok(mut w) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
                    for m in &resolved.entries {
                        let _ = writeln!(w, "{}\t{}\t{}\t{}\t{}\t{}\t{}", m.stream_key, m.source_id, m.name.replace('\t', " "), m.group.clone().unwrap_or_default().replace('\t', " "), m.channel_id.clone().unwrap_or_default(), m.evidence.unwrap_or(""), m.skip.unwrap_or(""));
                    }
                }
            }
        }
    }
    store.checkpoint()?;
    Ok(())
}

fn parse_media(value: &str) -> Result<Vec<&'static str>, Box<dyn std::error::Error + Send + Sync>> {
    match value {
        "all" => Ok(vec!["tv", "radio"]),
        "tv" | "iptv" => Ok(vec!["tv"]),
        "radio" => Ok(vec!["radio"]),
        other => Err(format!("unknown media type {other} (tv / radio / all)").into()),
    }
}

async fn run_collect(cli: &Cli, types: Vec<String>, refresh: bool, node: Option<String>, proxy: Option<String>, cache: PathBuf) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let config = build_config(&cli.config)?;
    let taxonomy = cnstream_core::taxonomy::Taxonomy::load(&cli.config.join("taxonomy.yaml"))?;
    let official = std::fs::read_to_string(cli.config.join("official-domains.yaml"))?;
    let classifier = cnstream_core::classify::Classifier::new(taxonomy, &official)?;
    let settings = cnstream_core::settings::Settings::load(&cli.config.join("settings.yaml"))?;
    let schema_sql = std::fs::read_to_string(cli.data.join("schema.sql"))?;
    let mut selected = Vec::new();
    for t in &types {
        selected.push(match t.as_str() {
            "iptv" => cnstream_core::config::SourceType::Iptv,
            "radio" => cnstream_core::config::SourceType::Radio,
            "vod" => cnstream_core::config::SourceType::Vod,
            "live" => cnstream_core::config::SourceType::Live,
            "music" => cnstream_core::config::SourceType::Music,
            other => return Err(format!("unknown source type {other}").into()),
        });
    }
    let node = node.unwrap_or_else(|| std::env::var("COMPUTERNAME").unwrap_or_else(|_| "local".into()));
    let summary = cnstream_core::collect::collect(&config.get(), &classifier, &settings, &schema_sql, &cli.data.join("state.db"), &cache, cnstream_core::collect::Options { types: selected, refresh, node, proxy }).await?;
    println!("run {}  egress {}", summary.run_id, summary.egress.as_ref().map(|e| format!("{} ({})", e.ip, e.region)).unwrap_or_else(|| "unknown".into()));
    for r in &summary.rows {
        println!("{:<34} {:<10} {:>8} B {:>5} ms  entries {:>5}  kept {:>5}  dropped {}{}", r.source_id, r.status, r.bytes, r.ttfb_ms, r.entries, r.kept, r.dropped.values().sum::<usize>(), if r.from_cache { "  (cache)" } else { "" });
    }
    println!("total entries {}  kept {}  dropped {}", summary.total_entries, summary.total_kept, summary.total_dropped);
    Ok(())
}