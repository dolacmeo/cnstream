//! Integration tests: health / status / reload / docs / MCP, plus the media-forwarding security matrix.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, HeaderMap, Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

const SOURCE: &str = "schema: cnstream/sources/v1\nsources:\n  - source_id: radio-test\n    name: test\n    url: https://example.invalid/radio.m3u\n    type: radio\n    kind: m3u\n    origin: community\n    priority: p3\n    license: unknown\n    robots: respect\n    enabled: true\n";

async fn body_text(res: axum::response::Response) -> String {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Build a state whose forward rule allows the mock upstream on 127.0.0.1 (private hosts are opt-in).
fn state_with_forward(cfg: &std::path::Path, allow_domains: &str, upstream_port: u16) -> Arc<cnstream_server::AppState> {
    std::fs::create_dir_all(cfg.join("rules.d")).unwrap();
    std::fs::create_dir_all(cfg.join("sources.d")).unwrap();
    std::fs::write(cfg.join("rules.d/60-forward.yaml"), format!("kind: forward\nallow_domains: [{allow_domains}]\nports: [80, 443, {upstream_port}]\nallow_private_hosts: [\"127.0.0.1\"]\n")).unwrap();
    std::fs::write(cfg.join("sources.d/20-radio.yaml"), SOURCE).unwrap();
    let config = cnstream_server::cli::build_config(cfg).unwrap();
    let proxy = cnstream_server::build_proxy(&config.get().rules.forward).unwrap();
    Arc::new(cnstream_server::AppState { config, admin_token: "test-token".into(), secret: b"test-secret-0123456789abcdef".to_vec(), proxy: arc_swap::ArcSwap::from_pointee(proxy), db_path: cfg.join("state.db"), config_dir: cfg.to_path_buf(), anchor: arc_swap::ArcSwap::from_pointee(cnstream_core::anchor::AnchorIndex::empty()), probe: std::sync::Arc::new(tokio::sync::Mutex::new(cnstream_server::probe::Progress::default())), started_at: std::time::Instant::now() })
}

fn state(cfg: &std::path::Path) -> Arc<cnstream_server::AppState> {
    state_with_forward(cfg, "\"*\"", 0)
}

#[tokio::test]
async fn health_status_headers_and_docs() {
    let dir = tempfile::tempdir().unwrap();
    let st = state(dir.path());
    let app = cnstream_server::http::build_router(st.clone());

    let res = app.clone().oneshot(Request::builder().uri("/api/v1/health").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()[cnstream_server::http::CONFIG_VERSION_HEADER], st.config.get().version);
    let text = body_text(res).await;
    assert!(text.contains("\"ok\":true"), "{text}");

    let res = app.clone().oneshot(Request::builder().uri("/api/v1/status").body(Body::empty()).unwrap()).await.unwrap();
    let text = body_text(res).await;
    assert!(text.contains("\"radio\":1"), "{text}");
    assert!(text.contains("60-forward.yaml"), "{text}");

    let res = app.clone().oneshot(Request::builder().uri("/openapi.json").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let text = body_text(res).await;
    assert!(text.contains("/api/v1/health") && text.contains("/api/v1/admin/reload"), "{text}");

    let res = app.oneshot(Request::builder().uri("/docs").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn reload_requires_token_and_keeps_old_snapshot_on_bad_config() {
    let dir = tempfile::tempdir().unwrap();
    let st = state(dir.path());
    let app = cnstream_server::http::build_router(st.clone());
    let before = st.config.get().version.clone();

    let res = app.clone().oneshot(Request::builder().method("POST").uri("/api/v1/admin/reload").header(header::CONTENT_TYPE, "application/json").body(Body::from("{\"token\":\"wrong\"}")).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    let res = app.clone().oneshot(Request::builder().method("POST").uri("/api/v1/admin/reload").header(cnstream_server::admin::HEADER, "test-token").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    std::fs::write(dir.path().join("rules.d/70-schedule.yaml"), "kind: schedule\negress: never\n").unwrap();
    let res = app.clone().oneshot(Request::builder().method("POST").uri("/api/v1/admin/reload").header(cnstream_server::admin::HEADER, "test-token").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(st.config.get().version, before, "old snapshot must stay live");
    assert!(st.config.last_error().is_some());

    std::fs::write(dir.path().join("rules.d/70-schedule.yaml"), "kind: schedule\n").unwrap();
    let res = app.oneshot(Request::builder().method("POST").uri("/api/v1/admin/reload").header(cnstream_server::admin::HEADER, "test-token").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_ne!(st.config.get().version, before);
    assert!(st.config.last_error().is_none());
}

#[tokio::test]
async fn mcp_initialize_and_list_tools() {
    let dir = tempfile::tempdir().unwrap();
    let st = state(dir.path());
    let app = cnstream_server::http::build_router(st);
    let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}"#;
    let res = app.clone().oneshot(Request::builder().method("POST").uri("/mcp").header(header::HOST, "127.0.0.1:8931").header(header::CONTENT_TYPE, "application/json").header(header::ACCEPT, "application/json, text/event-stream").body(Body::from(init)).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let session = res.headers().get("mcp-session-id").and_then(|v| v.to_str().ok()).map(|s| s.to_string());
    let text = body_text(res).await;
    assert!(text.contains("cnstream"), "{text}");

    let mut req = Request::builder().method("POST").uri("/mcp").header(header::HOST, "127.0.0.1:8931").header(header::CONTENT_TYPE, "application/json").header(header::ACCEPT, "application/json, text/event-stream").header("MCP-Protocol-Version", "2025-06-18");
    if let Some(s) = &session { req = req.header("mcp-session-id", s); }
    let res = app.oneshot(req.body(Body::from(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let text = body_text(res).await;
    assert!(text.contains("cnstream_status"), "{text}");
}

// ---- media forwarding: security matrix against a mock upstream ----

async fn mock_upstream() -> u16 {
    use axum::routing::get;
    let app = axum::Router::new()
        .route("/live/index.m3u8", get(|| async { ([(header::CONTENT_TYPE, "application/vnd.apple.mpegurl")], "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"\n#EXTINF:6,\nseg.ts\n".to_string()) }))
        .route("/live/key.bin", get(|| async { "KEY" }))
        .route("/live/seg.ts", get(|headers: HeaderMap| async move {
            let body = vec![0x47u8; 188 * 4];
            match headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
                Some(r) if r.contains("bytes=") => (StatusCode::PARTIAL_CONTENT, [(header::CONTENT_TYPE, "video/mp2t"), (header::CONTENT_RANGE, "bytes 0-751/752"), (header::ACCEPT_RANGES, "bytes")], body[188..].to_vec()),
                _ => (StatusCode::OK, [(header::CONTENT_TYPE, "video/mp2t"), (header::ACCEPT_RANGES, "bytes"), (header::CONTENT_LENGTH, "752")], body),
            }
        }))
        .route("/audio.mp3", get(|| async { ([(header::CONTENT_TYPE, "audio/mpeg"), (axum::http::HeaderName::from_static("icy-name"), "Test FM")], vec![0xFFu8; 1024]) }))
        .route("/redirect-private", get(|| async { (StatusCode::FOUND, [(header::LOCATION, "http://192.168.1.1/x")]) }))
        .route("/redirect-ok", get(|| async { (StatusCode::FOUND, [(header::LOCATION, "/audio.mp3")]) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap(); });
    port
}

fn p_url(port: u16, target: &str, exp: u64) -> String {
    format!("http://{port}{}", cnstream_core::forward::proxy_path(b"test-secret-0123456789abcdef", exp, target))
}

#[tokio::test]
async fn forward_playlist_passthrough_range_and_matrix() {
    let port = mock_upstream().await;
    let dir = tempfile::tempdir().unwrap();
    let st = state_with_forward(dir.path(), "\"*\"", port);
    let app = cnstream_server::http::build_router(st);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();

    // playlist: every URI becomes a signed proxy URL on the public host; no raw upstream leaks
    let res = app.clone().oneshot(Request::builder().uri(p_url(port, &format!("http://127.0.0.1:{port}/live/index.m3u8"), now + 600)).header(header::HOST, "127.0.0.1:8931").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let text = body_text(res).await;
    assert!(text.starts_with("#EXTM3U"), "{text}");
    assert!(text.contains("URI=\"http://127.0.0.1:8931/p/"), "{text}");
    assert!(!text.contains(&format!("{port}/live/")), "raw upstream leaked: {text}");
    assert_eq!(text.lines().filter(|l| !l.starts_with('#')).count(), 1);

    // segment passthrough and Range
    let res = app.clone().oneshot(Request::builder().uri(p_url(port, &format!("http://127.0.0.1:{port}/live/seg.ts"), now + 600)).header(header::HOST, "127.0.0.1:8931").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(body_text(res).await.len(), 752);
    let res = app.clone().oneshot(Request::builder().uri(p_url(port, &format!("http://127.0.0.1:{port}/live/seg.ts"), now + 600)).header(header::HOST, "127.0.0.1:8931").header(header::RANGE, "bytes=188-").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(body_text(res).await.len(), 564);

    // audio passthrough keeps ICY headers and is never cached
    let res = app.clone().oneshot(Request::builder().uri(p_url(port, &format!("http://127.0.0.1:{port}/audio.mp3"), now + 600)).header(header::HOST, "127.0.0.1:8931").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["icy-name"], "Test FM");
    assert_eq!(res.headers()[header::CACHE_CONTROL], "no-store");

    // redirects: to a private address refused, to an allowed target followed
    let res = app.clone().oneshot(Request::builder().uri(p_url(port, &format!("http://127.0.0.1:{port}/redirect-private"), now + 600)).header(header::HOST, "127.0.0.1:8931").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let res = app.clone().oneshot(Request::builder().uri(p_url(port, &format!("http://127.0.0.1:{port}/redirect-ok"), now + 600)).header(header::HOST, "127.0.0.1:8931").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // security matrix: every row must be refused with its code
    let forged = {
        let mut u = p_url(port, &format!("http://127.0.0.1:{port}/audio.mp3"), now + 600);
        let p = u.find("/p/").unwrap() + 4;
        let sig_start = p + u[p..].find('/').unwrap() + 1;
        u.replace_range(sig_start..sig_start + 4, "AAAA");
        u
    };
    let cases: Vec<(&str, String, &str)> = vec![
        ("expired", p_url(port, &format!("http://127.0.0.1:{port}/audio.mp3"), now - 1), "forward_expired"),
        ("forged", forged, "forward_bad_signature"),
        ("private-192", p_url(port, "http://192.168.1.1/x", now + 600), "forward_private_address"),
        ("private-10", p_url(port, "http://10.0.0.1/x", now + 600), "forward_private_address"),
        ("loopback-other-port", p_url(port, &format!("http://127.0.0.1:{}/x", port.wrapping_add(1)), now + 600), "forward_port_not_allowed"),
        ("port-22", p_url(port, "http://127.0.0.1:22/x", now + 600), "forward_port_not_allowed"),
        ("scheme", p_url(port, "ftp://127.0.0.1/x", now + 600), "forward_scheme_not_allowed"),
    ];
    for (name, uri, code) in cases {
        let res = app.clone().oneshot(Request::builder().uri(uri).header(header::HOST, "127.0.0.1:8931").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN, "{name}");
        let text = body_text(res).await;
        assert!(text.contains(code), "{name}: {text}");
    }

    // host allowlist: a deployment restricted to example.com refuses the mock upstream
    let dir2 = tempfile::tempdir().unwrap();
    let st2 = state_with_forward(dir2.path(), "example.com", port);
    let app2 = cnstream_server::http::build_router(st2);
    let res = app2.oneshot(Request::builder().uri(p_url(port, &format!("http://127.0.0.1:{port}/audio.mp3"), now + 600)).header(header::HOST, "127.0.0.1:8931").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert!(body_text(res).await.contains("forward_host_not_allowed"));
}

#[tokio::test]
async fn playlist_is_ordered_by_anchor_and_shows_frequencies() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = dir.path().join("config");
    std::fs::create_dir_all(&cfg).unwrap();
    let port = mock_upstream().await;
    let mut st = state_with_forward(&cfg, "\"*\"", port);
    let anchor_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../config/anchor/cnrtinfos.json");
    let anchor = cnstream_core::anchor::AnchorIndex::load(&anchor_path).unwrap_or_else(|e| panic!("{}: {e}", anchor_path.display()));
    let mut st2 = Arc::try_unwrap(st).ok().expect("unique");
    st2.anchor = arc_swap::ArcSwap::from_pointee(anchor);
    st = Arc::new(st2);
    // build a state.db with two radio entries and two tv entries
    let conn = rusqlite::Connection::open(&st.db_path).unwrap();
    conn.execute_batch(include_str!("../../../../data/schema.sql")).unwrap();
    let now = chrono::Utc::now().to_rfc3339();
    conn.execute("INSERT INTO run(run_id,started_at,stats) VALUES('r1',?,'{}')", [&now]).unwrap();
    for (sid, typ, kind) in [("src-radio", "radio", "m3u"), ("src-tv", "iptv", "m3u")] {
        conn.execute("INSERT INTO source(source_id,name,url,type,kind,origin,priority,license,enabled,added_at) VALUES(?,?,?,?,?,?,?,?,1,?)", rusqlite::params![sid, sid, "https://example.invalid/x", typ, kind, "community", "p3", "unknown", now]).unwrap();
    }
    let rows = [("src-radio", 0, "中国之声 FM", "http://a.example/r1.mp3", None), ("src-radio", 1, "某地\"小台", "http://a.example/r2.mp3", Some("地方")), ("src-tv", 0, "CCTV-5", "http://a.example/t1.m3u8", None), ("src-tv", 1, "CCTV-5", &format!("http://127.0.0.1:{port}/live/index.m3u8"), None), ("src-tv", 2, "\"like Gecko) Chrome/144", "http://a.example/t2.m3u8", Some("junk"))];
    for (sid, seq, name, url, group) in rows {
        let eid = format!("e{seq}{sid}");
        conn.execute("INSERT INTO entry(entry_id,run_id,source_id,seq,name,url_raw,group_declared,created_at) VALUES(?,?,?,?,?,?,?,?)", rusqlite::params![eid, "r1", sid, seq, name, url, group, now]).unwrap();
        let parsed = url::Url::parse(url).unwrap();
        let host = parsed.host_str().unwrap_or_default().trim_matches('[').trim_matches(']').to_string();
        // norm_url rejects loopback addresses by design, so the stream row is built by hand here
        conn.execute("INSERT OR IGNORE INTO stream(stream_key,url_norm,url_example,scheme,host,domain,path,type,first_seen,last_seen,origin_rank) VALUES(?,?,?,?,?,?,?,?,?,?,?)", rusqlite::params![format!("s{seq}{sid}"), url, url, "http", host, host, parsed.path(), if sid == "src-tv" { "iptv" } else { "radio" }, now, now, 4]).unwrap();
        conn.execute("INSERT OR IGNORE INTO stream_source(stream_key,source_id,first_seen,last_seen) VALUES(?,?,?,?)", rusqlite::params![format!("s{seq}{sid}"), sid, now, now]).unwrap();
    }
    drop(conn);
    let app = cnstream_server::http::build_router(st);
    let res = app.clone().oneshot(Request::builder().uri("/api/v1/playlist/radio.m3u").header(header::HOST, "127.0.0.1:8931").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let text = body_text(res).await;
    let zhongguo = text.find("中国之声").expect("anchor channel present");
    assert!(text[zhongguo..].contains("AM639") || text[zhongguo..].contains("FM"), "{text}");
    assert!(text.contains("tvg-id=\"zgzs.cn\""), "{text}");
    assert!(text.contains("group-title=\"中央\"") || text.contains("中央"), "{text}");
    assert!(text.contains("某地'小台"), "quotes escaped: {text}");
    assert!(zhongguo < text.find("某地").unwrap(), "anchor channels come first: {text}");
    let res = app.clone().oneshot(Request::builder().uri("/api/v1/playlist/tv.m3u").header(header::HOST, "127.0.0.1:8931").body(Body::empty()).unwrap()).await.unwrap();
    let tv = body_text(res).await;
    assert!(tv.contains("CCTV-5") && !tv.contains("Chrome"), "tv defaults to anchor channels only: {tv}");
    // one entry per channel, pointing at the play endpoint; the play endpoint resolves the best working source
    assert_eq!(tv.matches("/api/v1/play/cctv5.cn").count(), 1, "one entry per channel: {tv}");
    assert!(tv.contains("/api/v1/play/"), "{tv}");
    let cctv5 = anchor_cctv5_id();
    let res = app.clone().oneshot(Request::builder().uri(format!("/api/v1/play/{cctv5}")).header(header::HOST, "127.0.0.1:8931").body(Body::empty()).unwrap()).await.unwrap();
    let play_status = res.status();
    let played = body_text(res).await;
    assert_eq!(play_status, StatusCode::OK, "{played}");
    assert!(played.starts_with("#EXTM3U") && played.contains("127.0.0.1:8931/p/"), "play falls through to the working source: {played}");
    // ?download=1&name= turns a forwarded stream into an attachment (music download links)
    let link = played.lines().find(|l| l.starts_with("http://127.0.0.1:8931/p/")).unwrap().replace("http://127.0.0.1:8931", "") + "?download=1&name=a%20b.m3u8";
    let res = app.clone().oneshot(Request::builder().uri(link).header(header::HOST, "127.0.0.1:8931").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let cd = res.headers().get(header::CONTENT_DISPOSITION).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    assert!(cd.contains("attachment") && cd.contains("a%20b"), "content-disposition: {cd}");
    let res = app.oneshot(Request::builder().uri("/docs").body(Body::empty()).unwrap()).await.unwrap();
    let html = body_text(res).await;
    assert!(html.contains("/assets/redoc.standalone.js") && !html.contains("cdn.redoc.ly"), "{html}");
}

fn anchor_cctv5_id() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../config/anchor/cnrtinfos.json");
    let idx = cnstream_core::anchor::AnchorIndex::load(&path).unwrap();
    idx.find(None, "CCTV-5", "tv").unwrap().id.to_string()
}
