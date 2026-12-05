//! Command-line interface: serve (default), validate-config, export-schema, healthcheck.

use std::io::{Read, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::{Parser, Subcommand};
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
    let proxy = crate::build_proxy(&config.get().rules.forward)?;
    let state = Arc::new(crate::AppState { config, admin_token, secret, proxy: arc_swap::ArcSwap::from_pointee(proxy), db_path: data_dir.join("state.db"), config_dir: config_dir.to_path_buf(), anchor: arc_swap::ArcSwap::from_pointee(crate::load_anchor(config_dir)), probe: std::sync::Arc::new(tokio::sync::Mutex::new(crate::probe::Progress::default())), started_at: std::time::Instant::now() });
    let snap = state.config.get();
    tracing::info!(version = %cnstream_core::VERSION, config = %snap.version, sources = snap.sources.len(), scripts = snap.scripts.len(), "cnstream-server starting");
    if listen.ip().is_unspecified() {
        tracing::warn!("listening on all interfaces; this server is meant for 127.0.0.1 or an explicit LAN address");
    }
    { let st = state.clone(); tokio::spawn(async move { tokio::time::sleep(std::time::Duration::from_secs(3)).await; crate::probe::run(st.clone(), "tv", 12).await; crate::probe::run(st, "radio", 3).await; }); }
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
