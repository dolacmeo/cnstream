//! One-shot migration: recompute `stream_key` for every stored stream with the
//! current URL rules, then merge the rows that collapse onto the same key.
//!
//! Needed because the token-key list in `cnstream_core::urlnorm` grows over time
//! (e.g. `auth_key`, `stbId`, `zhend`). Re-collecting applies the new rules, but it
//! needs the upstream to be reachable; this command applies them in place.
use std::collections::BTreeMap;

use rusqlite::Connection;

use cnstream_core::urlnorm::norm_url;

type Res = Result<(), Box<dyn std::error::Error + Send + Sync>>;

/// Rewrite keys. `dry_run` only reports what would change.
pub fn run(conn: &Connection, dry_run: bool) -> Res {
    // 1. snapshot: old key -> normalised url
    let rows: Vec<(String, String)> = {
        let mut stmt = conn.prepare("SELECT stream_key, url_norm FROM stream")?;
        let it = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        it.collect::<Result<Vec<_>, _>>()?
    };

    // 2. group by the key the current rules produce
    let mut groups: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
    for (old, url) in &rows {
        let (new, url_norm) = match norm_url(url) {
            Ok(n) => (n.key, n.url_norm),
            // a row that no longer parses (should not happen) keeps its key
            Err(_) => (old.clone(), url.clone()),
        };
        let e = groups.entry(new).or_insert_with(|| (url_norm, Vec::new()));
        e.1.push(old.clone());
    }

    // 3. only the groups where something actually moves
    let plans: Vec<(&String, &(String, Vec<String>))> = groups
        .iter()
        .filter(|(new, (_, olds))| !(olds.len() == 1 && olds[0].as_str() == new.as_str()))
        .collect();

    println!("stream rows {}  keys to rewrite/merge {}", rows.len(), plans.len());
    if dry_run {
        for (new, (url, olds)) in plans.iter().take(20) {
            println!("  {} <- {:?}\n      {}", new, olds, url);
        }
        return Ok(());
    }

    let tx = conn.unchecked_transaction()?;
    let mut merged = 0usize;
    for (new, (url_norm, olds)) in &plans {
        // 1. 目标行先就位：从 survivor 复制元数据（url_norm 用当前算法的结果）
        let survivor = olds.iter().find(|o| *o == *new).cloned().unwrap_or_else(|| olds[0].clone());
        if &survivor != *new {
            tx.execute(
                "INSERT INTO stream(stream_key,url_norm,url_example,scheme,host,domain,port,path,query_norm,type,scope,protocol,codec,quality,tags,first_seen,last_seen,last_ok_at,origin_rank,official_corroborated,source_count,note) \
                 SELECT ?1,?2,url_example,scheme,host,domain,port,path,query_norm,type,scope,protocol,codec,quality,tags,first_seen,last_seen,last_ok_at,origin_rank,official_corroborated,source_count,note \
                 FROM stream WHERE stream_key=?3",
                (new.as_str(), url_norm.as_str(), survivor.as_str()),
            )?;
        } else {
            tx.execute("UPDATE stream SET url_norm=?1 WHERE stream_key=?2", (url_norm.as_str(), new.as_str()))?;
        }

        // 2. 所有子行先改指向目标，再删旧父行（外键要求先有父再有子）
        for old in olds.iter() {
            if old.as_str() == new.as_str() {
                continue;
            }
            tx.execute("UPDATE entry SET stream_key=?1 WHERE stream_key=?2", (new.as_str(), old.as_str()))?;
            tx.execute("UPDATE probe_history SET stream_key=?1 WHERE stream_key=?2", (new.as_str(), old.as_str()))?;
            tx.execute(
                "INSERT OR IGNORE INTO stream_source(stream_key,source_id,first_seen,last_seen,last_ok_at,entry_count) \
                 SELECT ?1,source_id,first_seen,last_seen,last_ok_at,entry_count FROM stream_source WHERE stream_key=?2",
                (new.as_str(), old.as_str()),
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO stream_channel(stream_key,channel_id,media_type,evidence,score,mapped_at) \
                 SELECT ?1,channel_id,media_type,evidence,score,mapped_at FROM stream_channel WHERE stream_key=?2",
                (new.as_str(), old.as_str()),
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO probe(stream_key,ok,http_status,ttfb_ms,checked_at,error_class,quality,protocol,codec,resolution,browser_playable) \
                 SELECT ?1,ok,http_status,ttfb_ms,checked_at,error_class,quality,protocol,codec,resolution,browser_playable FROM probe WHERE stream_key=?2",
                (new.as_str(), old.as_str()),
            )?;
            tx.execute("DELETE FROM stream_source WHERE stream_key=?1", (old.as_str(),))?;
            tx.execute("DELETE FROM stream_channel WHERE stream_key=?1", (old.as_str(),))?;
            tx.execute("DELETE FROM probe WHERE stream_key=?1", (old.as_str(),))?;
        }

        // 3. 再删旧父行
        for old in olds.iter() {
            if old.as_str() == new.as_str() {
                continue;
            }
            tx.execute("DELETE FROM stream WHERE stream_key=?1", (old.as_str(),))?;
            merged += 1;
        }

        // 4. 源计数按实际引用重算
        tx.execute(
            "UPDATE stream SET source_count=(SELECT COUNT(DISTINCT source_id) FROM stream_source WHERE stream_key=?1) WHERE stream_key=?1",
            (new.as_str(),),
        )?;
    }
    tx.commit()?;
    println!("rewrote {} keys, merged {} duplicate rows", plans.len(), merged);
    Ok(())
}