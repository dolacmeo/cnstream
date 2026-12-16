//! Background reachability probe: probes the playlist candidates of a media type and records results.

use std::sync::Arc;

#[derive(Debug, Clone, Default, serde::Serialize, utoipa::ToSchema)]
pub struct Progress {
    /// True while a probe is running.
    pub running: bool,
    /// Streams checked so far in the current run.
    pub done: usize,
    /// Streams that answered with data in the current run.
    pub ok: usize,
    /// Streams planned for the current run.
    pub total: usize,
    /// When the last run finished (RFC 3339).
    pub finished_at: Option<String>,
}

/// Probe the candidates of one media type ("tv" or "radio"); results go to state.db.
pub async fn run(state: Arc<crate::AppState>, media: &str, per_channel: usize) {
    {
        let mut p = state.probe.lock().await;
        if p.running { return; }
        p.running = true; p.done = 0; p.ok = 0; p.total = 0;
    }
    let candidates = match crate::playlist::probe_candidates(&state, media, per_channel) { Ok(c) => c, Err(e) => { tracing::warn!(error = %e, "probe candidates failed"); state.probe.lock().await.running = false; return; } };
    state.probe.lock().await.total = candidates.len();
    // The probe may reach `forward.probe_ports` (operator IPTV ports /p/ keeps closed); playback
    // still goes through the /p/ proxy. Falls back to the playback proxy when the rule cannot build one.
    let proxy: Arc<cnstream_core::forward::proxy::Proxy> = match crate::build_probe_proxy(&state.config.get().rules.forward, &state.config.get().sources) {
        Ok(p) => Arc::new(p),
        Err(e) => { tracing::warn!(error = %e, "probe proxy build failed; falling back to the /p/ proxy"); state.proxy.load_full() }
    };
    let semaphore = Arc::new(tokio::sync::Semaphore::new(48));
    let (tx, mut rx) = tokio::sync::mpsc::channel::<cnstream_core::probe::ProbeResult>(64);
    let store = match cnstream_core::store::Store::open(&state.db_path) { Ok(s) => s, Err(e) => { tracing::warn!(error = %e, "probe store open failed"); state.probe.lock().await.running = false; return; } };
    let spawn = state.clone();
    let proxy_for_spawn = proxy.clone();
    let join = tokio::spawn(async move {
        for (key, url) in candidates {
            let Ok(parsed) = url::Url::parse(&url) else { continue; };
            let permit = semaphore.clone();
            let proxy = proxy_for_spawn.clone();
            let tx = tx.clone();
            let key = key.clone();
            tokio::spawn(async move {
                let _permit = permit.acquire_owned().await;
                let r = cnstream_core::probe::probe(&proxy, &key, &parsed).await;
                let _ = tx.send(r).await;
            });
        }
    });
    let mut buffer: Vec<cnstream_core::probe::ProbeResult> = Vec::new();
    let mut probed: std::collections::HashSet<String> = std::collections::HashSet::new();
    while let Some(r) = rx.recv().await {
        { let mut p = spawn.probe.lock().await; p.done += 1; if r.ok { p.ok += 1; } }
        probed.insert(r.stream_key.clone());
        buffer.push(r);
        if buffer.len() >= 50 { if let Err(e) = store.record_probes(&buffer, &chrono::Utc::now().to_rfc3339()) { tracing::warn!(error = %e, "probe record failed"); } buffer.clear(); }
    }
    let _ = join.await;
    if !buffer.is_empty() { let _ = store.record_probes(&buffer, &chrono::Utc::now().to_rfc3339()); }
    // Second pass: channels whose probed candidates all failed get up to 40 more attempts.
    if let Ok(again) = crate::playlist::probe_candidates_for(&state, media, 40, Some(&crate::playlist::groups_without_ok(&state, media))) {
        let extra: Vec<_> = again.into_iter().filter(|(k, _)| !probed.contains(k)).collect();
        state.probe.lock().await.total += extra.len();
        let mut tasks = Vec::new();
        for (key, url) in extra {
            let Ok(parsed) = url::Url::parse(&url) else { continue };
            let proxy = proxy.clone();
            tasks.push(tokio::spawn(async move { cnstream_core::probe::probe(&proxy, &key, &parsed).await }));
        }
        let mut buf2 = Vec::new();
        for t in tasks {
            if let Ok(r) = t.await { { let mut p = state.probe.lock().await; p.done += 1; if r.ok { p.ok += 1; } } buf2.push(r); if buf2.len() >= 50 { let _ = store.record_probes(&buf2, &chrono::Utc::now().to_rfc3339()); buf2.clear(); } }
        }
        if !buf2.is_empty() { let _ = store.record_probes(&buf2, &chrono::Utc::now().to_rfc3339()); }
    }
    let mut p = state.probe.lock().await; p.running = false; p.finished_at = Some(chrono::Utc::now().to_rfc3339());
}
