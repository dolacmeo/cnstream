//! The collect pipeline: sources -> fetch -> parse -> normalise -> classify -> persist.

use std::collections::HashMap;
use std::path::Path;

use chrono::Utc;
use serde::Serialize;

use crate::classify::{Classifier, Classified};
use crate::config::{ConfigSnapshot, Source, SourceType};
use crate::fetch::{Fetcher, Status};
use crate::parse::parse_list;
use crate::settings::Settings;
use crate::store::{EntryRow, Store, StreamRow};
use crate::urlnorm::{norm_url, DropKind};

/// Options for one collect run.
#[derive(Debug, Clone)]
pub struct Options {
    /// Which source types to collect.
    pub types: Vec<SourceType>,
    /// Bypass the raw cache (conditional GET).
    pub refresh: bool,
    /// Node name recorded on the run.
    pub node: String,
    /// Explicit upstream proxy.
    pub proxy: Option<String>,
}

/// Per-source outcome row.
#[derive(Debug, Clone, Serialize)]
pub struct SourceRow {
    pub source_id: String,
    pub source_type: String,
    pub kind: String,
    pub status: String,
    pub bytes: usize,
    pub http_status: Option<u16>,
    pub ttfb_ms: u64,
    pub from_cache: bool,
    pub entries: usize,
    pub kept: usize,
    pub dropped: HashMap<String, usize>,
}

/// Run summary.
#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub run_id: String,
    pub started_at: String,
    pub finished_at: String,
    pub egress: Option<crate::egress::Egress>,
    pub rows: Vec<SourceRow>,
    pub total_entries: usize,
    pub total_kept: usize,
    pub total_dropped: usize,
}

fn parse_by_source(source: &Source, text: &str) -> Result<Vec<crate::parse::RawEntry>, String> {
    if source.source_type == SourceType::Radio && source.url.contains("radio-browser") {
        return Ok(parse_radio_browser(text));
    }
    parse_list(source_kind(source), text)
}

fn source_kind(source: &Source) -> &'static str {
    serde_json::to_value(source.kind).ok().and_then(|v| v.as_str().map(|s| match s { "m3u" => "m3u", "txt" => "txt", "pls" => "pls", _ => "unsupported" })).unwrap_or("unsupported")
}

fn parse_radio_browser(text: &str) -> Vec<crate::parse::RawEntry> {
    let Ok(items) = serde_json::from_str::<Vec<serde_json::Value>>(text) else { return Vec::new() };
    items.into_iter().filter_map(|st| {
        let url = st.get("url_resolved").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).or_else(|| st.get("url").and_then(|v| v.as_str())).map(|s| s.to_string())?;
        let name = st.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let group = st.get("tags").and_then(|v| v.as_str()).and_then(|t| t.split(",").next()).filter(|t| !t.is_empty()).map(|t| t.to_string());
        Some(crate::parse::RawEntry { name, url, group, tvg_id: None, extinf: None })
    }).collect()
}

fn drop_kind(k: DropKind) -> &'static str {
    match k { DropKind::MulticastScheme => "multicast-scheme", DropKind::MulticastPath => "multicast-path", DropKind::PrivateOrInvalid => "private-or-invalid" }
}

/// Run the pipeline for the selected source types.
pub async fn collect(snapshot: &ConfigSnapshot, classifier: &Classifier, settings: &Settings, schema_sql: &str, db_path: &Path, cache_root: &Path, opts: Options) -> Result<Summary, String> {
    let fetcher = Fetcher::new(settings.fetch.clone(), cache_root.to_path_buf(), opts.proxy.clone())?;
    let store = Store::open(db_path)?;
    store.ensure_schema(schema_sql)?;
    store.upsert_sources(&snapshot.sources)?;
    let started = Utc::now();
    let run_id = started.format("r%Y%m%dT%H%M%S").to_string();
    let egress = crate::egress::check(fetcher.client()).await;
    store.begin_run(&run_id, &started.to_rfc3339(), &opts.node, egress.as_ref().map(|e| e.region.as_str()), crate::VERSION)?;
    let mut rows = Vec::new();
    for source in &snapshot.sources {
        if !source.enabled || !opts.types.contains(&source.source_type) { continue; }
        let now = Utc::now();
        let outcome = fetcher.fetch(source, opts.refresh, now).await;
        let mut row = SourceRow { source_id: source.source_id.clone(), source_type: source.source_type.as_str().to_string(), kind: source_kind(source).to_string(), status: outcome.status.as_str().to_string(), bytes: outcome.body.len(), http_status: outcome.http_status, ttfb_ms: outcome.ttfb_ms, from_cache: outcome.from_cache, entries: 0, kept: 0, dropped: HashMap::new() };
        store.record_fetch(&run_id, &source.source_id, outcome.status.as_str(), outcome.http_status, outcome.body.len(), &outcome.sha256, outcome.raw_path.as_deref().and_then(|p| p.to_str()), outcome.ttfb_ms, &now.to_rfc3339(), outcome.error.as_deref(), outcome.error.as_deref())?;
        if outcome.status == Status::Ok {
            let text = String::from_utf8_lossy(&outcome.body).into_owned();
            match parse_by_source(source, &text) {
                Ok(entries) => {
                    let mut rows_to_write = Vec::with_capacity(entries.len());
                    for (seq, e) in entries.iter().enumerate() {
                        let classified = classifier.classify(&e.name, &e.url, e.group.as_deref());
                        let stream = build_stream(source, e, &classified, classifier, &mut row.dropped);
                        // The entry records the same key the stream table uses, so playlist / candidate
                        // queries can join on it instead of on the raw URL text (which varies per source).
                        let stream_key = stream.as_ref().map(|s| s.stream_key.clone());
                        let entry = EntryRow { seq, name: e.name.clone(), url_raw: e.url.clone(), group_declared: e.group.clone(), tvg_id: e.tvg_id.clone(), extinf: e.extinf.clone(), tags_json: serde_json::to_string(&classified.tags).unwrap_or_else(|_| "[]".into()), stream_key };
                        rows_to_write.push((entry, stream));
                    }
                    let (entries_n, kept) = store.write_entries(&run_id, &source.source_id, &now.to_rfc3339(), &rows_to_write)?;
                    row.entries = entries_n;
                    row.kept = kept;
                }
                Err(err) => { row.status = "parse_error".into(); row.dropped.insert(format!("parse: {err}"), 1); }
            }
        }
        let ok = row.entries > 0;
        let now_text = now.to_rfc3339();
        store.update_source(&source.source_id, &now_text, &row.status, if ok { Some(now_text.as_str()) } else { None })?;
        rows.push(row);
    }
    let official_check = |d: &str| classifier.is_official(d);
    store.refresh_domains(&Utc::now().to_rfc3339(), &official_check)?;
    let finished = Utc::now();
    let total_entries = rows.iter().map(|r| r.entries).sum();
    let total_kept = rows.iter().map(|r| r.kept).sum();
    let total_dropped: usize = rows.iter().map(|r| r.dropped.values().sum::<usize>()).sum();
    let summary = Summary { run_id: run_id.clone(), started_at: started.to_rfc3339(), finished_at: finished.to_rfc3339(), egress: egress.clone(), rows: rows.clone(), total_entries, total_kept, total_dropped };
    store.finish_run(&run_id, &finished.to_rfc3339(), &serde_json::to_string(&summary).unwrap_or_else(|_| "{}".into()), egress.as_ref().map(|e| e.region.as_str()))?;
    Ok(summary)
}

fn build_stream(source: &Source, e: &crate::parse::RawEntry, c: &Classified, classifier: &Classifier, dropped: &mut HashMap<String, usize>) -> Option<StreamRow> {
    let n = match norm_url(&e.url) { Ok(n) => n, Err(k) => { *dropped.entry(drop_kind(k).to_string()).or_default() += 1; return None; } };
    if !classifier.domestic(&e.name, &n.domain, &source.source_id) { *dropped.entry("overseas".to_string()).or_default() += 1; return None; }
    let scope = classifier.scope_of(&e.name, &n.domain);
    let protocol = c.fields.get("protocol").cloned().unwrap_or_else(|| "unknown".to_string());
    let official = classifier.is_official(&n.domain);
    Some(StreamRow { stream_key: n.key.clone(), url_norm: n.url_norm.clone(), url_example: n.url_raw.clone(), scheme: n.scheme.clone(), host: n.host.clone(), domain: n.domain.clone(), path: n.path.clone(), query_norm: n.query.clone(), source_type: source.source_type.as_str().to_string(), scope, protocol, quality: c.quality.clone(), tags_json: serde_json::to_string(&c.tags).unwrap_or_else(|_| "[]".into()), official })
}
