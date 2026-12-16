//! SQLite persistence (schema v1 from data/schema.sql) for the collect pipeline.

use std::collections::HashMap;
use std::path::Path;

use sha2::Digest;
use rusqlite::{params, Connection, OptionalExtension};

use crate::config::Source;

/// Connection wrapper; all writes go through short transactions.
pub struct Store { conn: Connection }

/// One entry ready to be written.
#[derive(Debug, Clone)]
pub struct EntryRow {
    /// Position in the list.
    pub seq: usize,
    /// Display name.
    pub name: String,
    /// Raw URL.
    pub url_raw: String,
    /// Declared group.
    pub group_declared: Option<String>,
    /// tvg-id.
    pub tvg_id: Option<String>,
    /// Original EXTINF.
    pub extinf: Option<String>,
    /// Tags JSON (entry-level classification).
    pub tags_json: String,
    /// Normalised stream key, or `None` when the URL never became a stream row.
    pub stream_key: Option<String>,
}

/// Stream fields derived from an entry.
#[derive(Debug, Clone)]
pub struct StreamRow {
    /// Dedup key.
    pub stream_key: String,
    /// Normalised URL.
    pub url_norm: String,
    /// Example raw URL.
    pub url_example: String,
    /// Scheme.
    pub scheme: String,
    /// Host with port.
    pub host: String,
    /// Domain.
    pub domain: String,
    /// Path.
    pub path: String,
    /// Normalised query.
    pub query_norm: String,
    /// iptv / radio / ...
    pub source_type: String,
    /// national / province / hmt.
    pub scope: &'static str,
    /// Protocol.
    pub protocol: String,
    /// Quality.
    pub quality: String,
    /// Tags JSON.
    pub tags_json: String,
    /// 1 when official.
    pub official: bool,
}

impl Store {
    /// Open (creating directories) and set pragmas.
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() { std::fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
        let conn = Connection::open(path).map_err(|e| e.to_string())?;
        conn.pragma_update(None, "journal_mode", "WAL").map_err(|e| e.to_string())?;
        conn.pragma_update(None, "foreign_keys", "ON").map_err(|e| e.to_string())?;
        Ok(Self { conn })
    }

    /// Borrow the underlying connection (CLI subcommands and read helpers).
    pub fn connection(&self) -> &Connection { &self.conn }

    /// Apply data/schema.sql (idempotent) and add tables / columns the server needs.
    ///
    /// Databases created before those tables moved into schema.sql keep working: every table is created
    /// with IF NOT EXISTS and every later column is added with a best-effort ALTER TABLE.
    pub fn ensure_schema(&self, schema_sql: &str) -> Result<(), String> {
        // Columns first: schema.sql also (re)creates indexes, and an index over a column that an
        // older database is only just gaining would fail with "no such column".
        self.ensure_columns();
        self.conn.execute_batch(schema_sql).map_err(|e| format!("schema.sql: {e}"))?;
        self.conn.execute_batch(RAW_CACHE_DDL).map_err(|e| e.to_string())?;
        self.conn.execute_batch(PROBE_DDL).map_err(|e| e.to_string())?;
        self.conn.execute_batch(PROBE_HISTORY_DDL).map_err(|e| e.to_string())?;
        self.backfill_entry_stream_key();
        Ok(())
    }

    /// Fill `entry.stream_key` for databases written before the column existed.
    ///
    /// The column was added so playlist / candidate queries can join on the normalised key instead
    /// of the raw URL text. Old rows have NULL there, which would hide every pre-existing entry from
    /// those queries; recomputing the key from `url_raw` restores them without a re-collect.
    /// Only rows the previous code would have kept are filled — `norm_url` still rejects private,
    /// multicast and otherwise invalid addresses, so a NULL stays NULL for those.
    fn backfill_entry_stream_key(&self) {
        let pending: i64 = match self.conn.query_row("SELECT COUNT(*) FROM entry WHERE stream_key IS NULL", [], |r| r.get(0)) { Ok(n) => n, Err(_) => return };
        if pending == 0 { return; }
        let Ok(mut select) = self.conn.prepare("SELECT entry_id, url_raw FROM entry WHERE stream_key IS NULL") else { return };
        let rows: Vec<(String, String)> = match select.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
            Ok(it) => it.flatten().collect(),
            Err(_) => return,
        };
        drop(select);
        let Ok(tx) = self.conn.unchecked_transaction() else { return };
        {
            let Ok(mut exists) = tx.prepare("SELECT 1 FROM stream WHERE stream_key=?") else { return };
            let Ok(mut update) = tx.prepare("UPDATE entry SET stream_key=? WHERE entry_id=?") else { return };
            for (entry_id, url_raw) in rows {
                // Only rows whose stream survived collection: overseas / multicast / invalid URLs never
                // became a stream row, and pointing them at a key that does not exist would be a lie.
                if let Ok(n) = crate::urlnorm::norm_url(&url_raw) {
                    if exists.exists([n.key.as_str()]).unwrap_or(false) {
                        let _ = update.execute(params![n.key, entry_id]);
                    }
                }
            }
        }
        let _ = tx.commit();
    }

    /// Add columns introduced after a database file was first created (SQLite has no ADD COLUMN IF NOT EXISTS).
    fn ensure_columns(&self) {
        for (table, column, ddl) in COLUMN_ADDITIONS {
            let sql = format!("ALTER TABLE {table} ADD COLUMN {column} {ddl}");
            // "duplicate column name" is the expected outcome on an up-to-date database.
            let _ = self.conn.execute_batch(&sql);
        }
    }

    /// Insert a run row.
    pub fn begin_run(&self, run_id: &str, started_at: &str, node: &str, egress_region: Option<&str>, code_version: &str) -> Result<(), String> {
        self.conn.execute("INSERT INTO run(run_id,started_at,node,egress_region,code_version,stats) VALUES(?,?,?,?,?,?)", params![run_id, started_at, node, egress_region, code_version, "{}"]).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Set run completion and stats.
    pub fn finish_run(&self, run_id: &str, finished_at: &str, stats_json: &str, egress_region: Option<&str>) -> Result<(), String> {
        self.conn.execute("UPDATE run SET finished_at=?, stats=?, egress_region=COALESCE(?, egress_region) WHERE run_id=?", params![finished_at, stats_json, egress_region, run_id]).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Register sources from configuration without touching runtime columns.
    pub fn upsert_sources(&self, sources: &[Source]) -> Result<(), String> {
        let tx = self.conn.unchecked_transaction().map_err(|e| e.to_string())?;
        {
            let mut stmt = tx.prepare("INSERT INTO source(source_id,name,url,type,kind,origin,priority,license,tier,robots,request_profile,enabled,scope_hint,expect_format,added_at,note) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(source_id) DO UPDATE SET name=excluded.name, url=excluded.url, type=excluded.type, kind=excluded.kind, origin=excluded.origin, priority=excluded.priority, license=excluded.license, tier=excluded.tier, robots=excluded.robots, request_profile=excluded.request_profile, enabled=excluded.enabled, scope_hint=excluded.scope_hint, expect_format=excluded.expect_format, note=excluded.note").map_err(|e| e.to_string())?;
            for s in sources {
                let j = |v: serde_json::Value| v.as_str().unwrap_or("unknown").to_string();
                let profile = s.request_profile.as_ref().and_then(|p| serde_json::to_string(p).ok());
                stmt.execute(params![s.source_id, s.name, s.url, j(serde_json::to_value(s.source_type).unwrap_or_default()), j(serde_json::to_value(s.kind).unwrap_or_default()), j(serde_json::to_value(s.origin).unwrap_or_default()), j(serde_json::to_value(s.priority).unwrap_or_default()), s.license, j(serde_json::to_value(s.effective_tier()).unwrap_or_default()), j(serde_json::to_value(s.robots).unwrap_or_default()), profile, s.enabled as i64, s.scope_hint, s.expect_format, s.added_at.clone().unwrap_or_else(|| chrono::Utc::now().to_rfc3339()), s.note]).map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())
    }

    /// Record one fetch outcome.
    #[allow(clippy::too_many_arguments)]
    pub fn record_fetch(&self, run_id: &str, source_id: &str, status: &str, http_status: Option<u16>, bytes: usize, sha256: &str, raw_path: Option<&str>, ttfb_ms: u64, fetched_at: &str, error_class: Option<&str>, error_note: Option<&str>) -> Result<(), String> {
        self.conn.execute("INSERT OR REPLACE INTO fetch(run_id,source_id,status,http_status,bytes,sha256,raw_path,ttfb_ms,fetched_at,error_class,error_note) VALUES(?,?,?,?,?,?,?,?,?,?,?)", params![run_id, source_id, status, http_status, bytes as i64, sha256, raw_path, ttfb_ms as i64, fetched_at, error_class, error_note]).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Write entries and streams for one source inside a transaction. Returns (entries, kept, dropped).
    pub fn write_entries(&self, run_id: &str, source_id: &str, now: &str, rows: &[(EntryRow, Option<StreamRow>)]) -> Result<(usize, usize), String> {
        let tx = self.conn.unchecked_transaction().map_err(|e| e.to_string())?;
        let mut kept = 0usize;
        {
            let mut entry_stmt = tx.prepare("INSERT OR IGNORE INTO entry(entry_id,run_id,source_id,seq,name,url_raw,group_declared,tvg_id,extinf,tags,stream_key,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)").map_err(|e| e.to_string())?;
            let mut stream_ins = tx.prepare("INSERT INTO stream(stream_key,url_norm,url_example,scheme,host,domain,path,query_norm,type,scope,protocol,quality,tags,origin_rank,official_corroborated,first_seen,last_seen,last_ok_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)").map_err(|e| e.to_string())?;
            let mut stream_upd = tx.prepare("UPDATE stream SET last_seen=?, last_ok_at=?, official_corroborated=MAX(official_corroborated,?), origin_rank=MIN(origin_rank,?), tags=? WHERE stream_key=?").map_err(|e| e.to_string())?;
            let mut existing_tags = tx.prepare("SELECT tags FROM stream WHERE stream_key=?").map_err(|e| e.to_string())?;
            let mut link = tx.prepare("INSERT INTO stream_source(stream_key,source_id,first_seen,last_seen,last_ok_at,entry_count) VALUES(?,?,?,?,?,1) ON CONFLICT(stream_key,source_id) DO UPDATE SET last_seen=excluded.last_seen, last_ok_at=excluded.last_ok_at, entry_count=entry_count+1").map_err(|e| e.to_string())?;
            for (e, s) in rows {
                let entry_id = hex::encode(sha1::Sha1::digest(format!("{source_id}|{run_id}|{}", e.seq).as_bytes()))[..16].to_string();
                entry_stmt.execute(params![entry_id, run_id, source_id, e.seq as i64, e.name, e.url_raw, e.group_declared, e.tvg_id, e.extinf, e.tags_json, e.stream_key, now]).map_err(|er| er.to_string())?;
                if let Some(s) = s {
                    let prior: Option<String> = existing_tags.query_row([&s.stream_key], |r| r.get(0)).optional().map_err(|er| er.to_string())?;
                    match prior {
                        Some(_) => {
                            let merged = merge_tags(prior.as_deref(), &s.tags_json);
                            stream_upd.execute(params![now, now, s.official as i64, if s.official { 1 } else { 4 }, merged, s.stream_key]).map_err(|er| er.to_string())?;
                        }
                        None => {
                            stream_ins.execute(params![s.stream_key, s.url_norm, s.url_example, s.scheme, s.host, s.domain, s.path, s.query_norm, s.source_type, s.scope, s.protocol, s.quality, s.tags_json, if s.official { 1 } else { 4 }, s.official as i64, now, now, now]).map_err(|er| er.to_string())?;
                        }
                    }
                    link.execute(params![s.stream_key, source_id, now, now, now]).map_err(|er| er.to_string())?;
                    kept += 1;
                }
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok((rows.len(), kept))
    }

    /// Update source runtime columns after a fetch.
    pub fn update_source(&self, source_id: &str, last_fetch_at: &str, last_status: &str, last_ok_at: Option<&str>) -> Result<(), String> {
        self.conn.execute("UPDATE source SET last_fetch_at=?, last_status=?, last_ok_at=COALESCE(?, last_ok_at) WHERE source_id=?", params![last_fetch_at, last_status, last_ok_at, source_id]).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Refresh domain rows from the stream tables (counts are always recomputed).
    pub fn refresh_domains(&self, now: &str, official: &dyn Fn(&str) -> bool) -> Result<usize, String> {
        let domains: Vec<(String, i64, i64)> = {
            let mut stmt = self.conn.prepare("SELECT s.domain, COUNT(*), COUNT(DISTINCT ss.source_id) FROM stream s LEFT JOIN stream_source ss ON ss.stream_key=s.stream_key GROUP BY s.domain").map_err(|e| e.to_string())?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))).map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
        };
        let tx = self.conn.unchecked_transaction().map_err(|e| e.to_string())?;
        let mut n = 0;
        {
            let mut stmt = tx.prepare("INSERT INTO domain(domain,first_seen,last_seen,status,status_changed_at,official,stream_count,source_count) VALUES(?,?,?,'active',?,?,?,?) ON CONFLICT(domain) DO UPDATE SET last_seen=excluded.last_seen, official=MAX(domain.official, excluded.official), stream_count=excluded.stream_count, source_count=excluded.source_count").map_err(|e| e.to_string())?;
            for (d, streams, sources) in &domains {
                stmt.execute(params![d, now, now, now, official(d) as i64, streams, sources]).map_err(|e| e.to_string())?;
                n += 1;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(n)
    }

    /// Per-source entry and stream counts for a run (parity comparison).
    pub fn per_source_counts(&self, run_id: &str) -> Result<HashMap<String, (i64, i64)>, String> {
        let mut out = HashMap::new();
        {
            let mut stmt = self.conn.prepare("SELECT source_id, COUNT(*) FROM entry WHERE run_id=? GROUP BY source_id").map_err(|e| e.to_string())?;
            let rows = stmt.query_map([run_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))).map_err(|e| e.to_string())?;
            for r in rows { let (s, c) = r.map_err(|e| e.to_string())?; out.insert(s, (c, 0)); }
        }
        {
            let mut stmt = self.conn.prepare("SELECT source_id, COUNT(*) FROM stream_source GROUP BY source_id").map_err(|e| e.to_string())?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))).map_err(|e| e.to_string())?;
            for r in rows { let (s, c) = r.map_err(|e| e.to_string())?; out.entry(s).or_insert((0, 0)).1 = c; }
        }
        Ok(out)
    }
    /// Record probe outcomes: one live row per stream plus an append-only probe_history row.
    ///
    /// probe_history carries the same stream_key; rule 2 is satisfied because stream_key joins
    /// stream_source(stream_key, source_id), so every probe stays traceable to its sources.
    pub fn record_probes(&self, results: &[crate::probe::ProbeResult], checked_at: &str) -> Result<usize, String> {
        self.conn.execute_batch(PROBE_DDL).map_err(|e| e.to_string())?;
        self.conn.execute_batch(PROBE_HISTORY_DDL).map_err(|e| e.to_string())?;
        self.ensure_columns();
        let tx = self.conn.unchecked_transaction().map_err(|e| e.to_string())?;
        {
            let mut latest = tx.prepare("INSERT INTO probe(stream_key,ok,http_status,ttfb_ms,checked_at,error_class,quality,protocol,codec,resolution,browser_playable) VALUES(?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(stream_key) DO UPDATE SET ok=excluded.ok, http_status=excluded.http_status, ttfb_ms=excluded.ttfb_ms, checked_at=excluded.checked_at, error_class=excluded.error_class, quality=excluded.quality, protocol=excluded.protocol, codec=excluded.codec, resolution=excluded.resolution, browser_playable=excluded.browser_playable").map_err(|e| e.to_string())?;
            let mut history = tx.prepare("INSERT INTO probe_history(stream_key,source_id,checked_at,ok,http_status,ttfb_ms,error_class,protocol,codec,resolution,browser_playable) VALUES(?,?,?,?,?,?,?,?,?,?,?)").map_err(|e| e.to_string())?;
            for r in results {
                let flag = r.browser_playable.map(|v| v as i64);
                latest.execute(params![r.stream_key, r.ok as i64, r.http_status, r.ttfb_ms as i64, checked_at, r.error_class, r.quality as i64, r.protocol, r.codec, r.resolution, flag]).map_err(|e| e.to_string())?;
                history.execute(params![r.stream_key, Option::<String>::None, checked_at, r.ok as i64, r.http_status, r.ttfb_ms as i64, r.error_class, r.protocol, r.codec, r.resolution, flag]).map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(results.len())
    }

    /// Write stream -> channel mappings for one run (rule 2: stream_key joins stream_source).
    pub fn write_mappings(&self, rows: &[crate::candidates::MappingRow], mapped_at: &str) -> Result<usize, String> {
        let tx = self.conn.unchecked_transaction().map_err(|e| e.to_string())?;
        {
            let mut stmt = tx.prepare("INSERT INTO stream_channel(stream_key,channel_id,media_type,evidence,score,mapped_at) VALUES(?,?,?,?,?,?) ON CONFLICT(stream_key,channel_id) DO UPDATE SET media_type=excluded.media_type, evidence=excluded.evidence, score=excluded.score, mapped_at=excluded.mapped_at").map_err(|e| e.to_string())?;
            for r in rows {
                stmt.execute(params![r.stream_key, r.channel_id, r.media_type, r.evidence, r.score, mapped_at]).map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(rows.len())
    }

    /// Accumulate unmatched entry names for one run (docs/mapping.md: a miss is a clue for the anchor).
    pub fn write_unmatched(&self, rows: &[crate::candidates::UnmatchedRow], seen_at: &str) -> Result<usize, String> {
        let tx = self.conn.unchecked_transaction().map_err(|e| e.to_string())?;
        {
            let mut stmt = tx.prepare("INSERT INTO unmatched(source_id,name_norm,media_hint,count,first_seen,last_seen) VALUES(?,?,?,?,?,?) ON CONFLICT(source_id,name_norm) DO UPDATE SET count=unmatched.count+excluded.count, last_seen=excluded.last_seen, media_hint=COALESCE(excluded.media_hint, unmatched.media_hint)").map_err(|e| e.to_string())?;
            for r in rows {
                stmt.execute(params![r.source_id, r.name_norm, r.media_hint, r.count as i64, seen_at, seen_at]).map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(rows.len())
    }

    /// Drop all unmatched rows so a map run can rebuild them from scratch (S-22).
    pub fn clear_unmatched(&self) -> Result<(), String> {
        self.conn.execute("DELETE FROM unmatched", []).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Map one run's entries to anchor channels: write stream_channel and unmatched (fixlist §S-15).
    pub fn map_channels(&self, anchor: &crate::anchor::AnchorIndex, run_id: &str, mapped_at: &str) -> Result<crate::candidates::MapStats, String> {
        let (mappings, unmatched, mut stats) = crate::candidates::map_run(&self.conn, anchor, run_id)?;
        // P0 (2026-12-16): a stream's mapping is decided by every entry that carries it, so the rows of
        // this run's streams are replaced, not merged — a stream that no longer resolves loses its row.
        let _ = self.conn.execute("DELETE FROM stream_channel WHERE stream_key IN (SELECT stream_key FROM entry WHERE run_id=? AND stream_key IS NOT NULL)", [run_id]);
        stats.mapped = self.write_mappings(&mappings, mapped_at)?;
        // Housekeeping: a mapping must point at an existing stream row (S-22).
        let _ = self.conn.execute("DELETE FROM stream_channel WHERE stream_key NOT IN (SELECT stream_key FROM stream)", []);
        let rows: Vec<crate::candidates::UnmatchedRow> = unmatched.into_values().collect();
        stats.unmatched = self.write_unmatched(&rows, mapped_at)?;
        Ok(stats)
    }

    /// Checkpoint the WAL into the main file so data/state.db can be committed (rules.md 规则 4).
    pub fn checkpoint(&self) -> Result<(), String> {
        self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").map_err(|e| e.to_string())
    }

    /// stream_key -> ok for every probed stream.
    pub fn probe_status(&self) -> Result<HashMap<String, bool>, String> {
        let mut stmt = self.conn.prepare("SELECT stream_key, ok FROM probe").map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? == 1))).map_err(|e| e.to_string())?;
        rows.collect::<Result<HashMap<_, _>, _>>().map_err(|e| e.to_string())
    }

}

/// Open a database for reading only with a busy timeout (docs/embedding.md §4).
pub fn open_read_only(path: &Path) -> Result<Connection, String> {
    let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| e.to_string())?;
    conn.busy_timeout(std::time::Duration::from_secs(5)).map_err(|e| e.to_string())?;
    Ok(conn)
}

/// DDL kept in the crate so a database created without data/schema.sql still gets the tables.
const RAW_CACHE_DDL: &str = "CREATE TABLE IF NOT EXISTS raw_cache (source_id TEXT PRIMARY KEY, url TEXT NOT NULL, fetched_at TEXT NOT NULL, etag TEXT, last_modified TEXT, http_status INTEGER, bytes INTEGER, sha256 TEXT, body_path TEXT);";
/// See data/schema.sql: the authoritative definition of probe.
const PROBE_DDL: &str = "CREATE TABLE IF NOT EXISTS probe (stream_key TEXT PRIMARY KEY, ok INTEGER NOT NULL CHECK (ok IN (0,1)), http_status INTEGER, ttfb_ms INTEGER, checked_at TEXT NOT NULL, error_class TEXT, quality INTEGER NOT NULL DEFAULT 0, protocol TEXT, codec TEXT, resolution TEXT, browser_playable INTEGER);";
/// See data/schema.sql: append-only probe history.
const PROBE_HISTORY_DDL: &str = "CREATE TABLE IF NOT EXISTS probe_history (id INTEGER PRIMARY KEY AUTOINCREMENT, stream_key TEXT NOT NULL, source_id TEXT, checked_at TEXT NOT NULL, ok INTEGER NOT NULL CHECK (ok IN (0,1)), http_status INTEGER, ttfb_ms INTEGER, error_class TEXT, protocol TEXT, codec TEXT, resolution TEXT, browser_playable INTEGER);";

/// Columns added to existing tables after a database was first created.
const COLUMN_ADDITIONS: &[(&str, &str, &str)] = &[
    ("probe", "quality", "INTEGER NOT NULL DEFAULT 0"),
    ("probe", "protocol", "TEXT"),
    ("probe", "codec", "TEXT"),
    ("probe", "resolution", "TEXT"),
    ("probe", "browser_playable", "INTEGER"),
    ("source", "tier", "TEXT"),
    ("source", "request_profile", "TEXT"),
    ("entry", "stream_key", "TEXT"),
    // 2026-12-16：未匹配名称的审计分类（scripts/apply_audit_classification.py）
    ("unmatched", "category", "TEXT"),
    ("unmatched", "suggested_channel_id", "TEXT"),
    ("unmatched", "suggested_name", "TEXT"),
    ("unmatched", "audit_note", "TEXT"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_latest_probe_and_history_with_new_columns() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("state.db")).unwrap();
        store.ensure_schema("").unwrap();
        let result = crate::probe::ProbeResult {
            stream_key: "0123456789abcdef".into(),
            ok: true,
            http_status: Some(200),
            ttfb_ms: 42,
            quality: 1080,
            error_class: None,
            protocol: Some("hls".into()),
            codec: Some("h264".into()),
            resolution: Some("1920x1080".into()),
            browser_playable: Some(true),
        };
        store.record_probes(&[result.clone()], "2026-12-07T00:00:00+08:00").unwrap();
        store.record_probes(&[result], "2026-12-07T01:00:00+08:00").unwrap();

        let (protocol, codec, resolution, flag): (Option<String>, Option<String>, Option<String>, Option<i64>) =
            store.connection().query_row("SELECT protocol, codec, resolution, browser_playable FROM probe", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
        assert_eq!((protocol.as_deref(), codec.as_deref(), resolution.as_deref(), flag), (Some("hls"), Some("h264"), Some("1920x1080"), Some(1)));
        let history: i64 = store.connection().query_row("SELECT COUNT(*) FROM probe_history", [], |r| r.get(0)).unwrap();
        assert_eq!(history, 2, "every probe is appended to probe_history");
    }
}

fn merge_tags(a: Option<&str>, b: &str) -> String {
    let parse = |s: &str| -> Vec<String> { serde_json::from_str::<Vec<String>>(s).unwrap_or_default() };
    let mut set: std::collections::BTreeSet<String> = parse(a.unwrap_or("[]")).into_iter().collect();
    set.extend(parse(b));
    serde_json::to_string(&set.into_iter().collect::<Vec<_>>()).unwrap_or_else(|_| "[]".into())
}