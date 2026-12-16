//! The reachability probe may reach ports `/p/` refuses (`forward.probe_ports`); playback must still refuse them.

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Minimal origin: an HLS playlist on any path ending in `.m3u8`, a few bytes for anything else.
async fn origin(listener: TcpListener) {
    loop {
        let Ok((mut sock, _)) = listener.accept().await else { return };
        let mut buf = [0u8; 2048];
        let n = sock.read(&mut buf).await.unwrap_or(0);
        let request = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
        let is_playlist = request.lines().next().is_some_and(|l| l.contains(".m3u8"));
        let body: &[u8] = if is_playlist {
            b"#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:2\n#EXTINF:2.0,\nseg.ts\n#EXT-X-ENDLIST\n"
        } else {
            b"\x47\x40\x00\x10"
        };
        let content_type = if is_playlist { "application/vnd.apple.mpegurl" } else { "video/mp2t" };
        let head = format!("HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
        let _ = sock.write_all(head.as_bytes()).await;
        let _ = sock.write_all(body).await;
        let _ = sock.flush().await;
    }
}

#[tokio::test]
async fn probe_reaches_a_port_the_forwarder_refuses() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    assert!(![80u16, 443, 8080].contains(&port), "the OS handed out a forwardable port");
    tokio::spawn(origin(listener));

    let mut rule = cnstream_core::config::rules::ForwardRule::default();
    rule.ports = vec![80, 443, 8080];
    rule.probe_ports = vec![port];
    rule.allow_private_hosts = vec!["127.0.0.1".into()];
    let url = url::Url::parse(&format!("http://127.0.0.1:{port}/live.m3u8")).expect("url");

    // /p/ keeps refusing the port
    let forward = cnstream_core::forward::Policy::new(&rule);
    assert!(matches!(forward.check_static(&url), Err(cnstream_core::forward::Refusal::PortNotAllowed)));
    let playback = cnstream_core::forward::proxy::Proxy::new(rule.clone(), "test".into()).expect("proxy");
    assert!(playback.fetch(&url, None, &[]).await.is_err(), "/p/ must not reach the port");

    // the probe reads the playlist and its first segment
    let probe_proxy = cnstream_core::forward::proxy::Proxy::new_for_probe(rule, "test".into()).expect("probe proxy");
    let result = cnstream_core::probe::probe(&probe_proxy, "k", &url).await;
    assert!(result.ok, "probe failed: {:?}", result.error_class);
    assert_eq!(result.protocol.as_deref(), Some("hls"));

    // a port outside both lists is still refused by the probe
    let other = url::Url::parse(&format!("http://127.0.0.1:{}/live.m3u8", port.wrapping_add(1))).expect("url");
    let refused = cnstream_core::probe::probe(&probe_proxy, "k2", &other).await;
    assert!(!refused.ok);
}