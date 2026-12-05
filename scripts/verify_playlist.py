#!/usr/bin/env python3
"""抽查节目单：每个频道取第一个源，经 /p/ 拉取；HLS 再取第一个分片。用法：python scripts/verify_playlist.py tv|radio [条数] [base]"""
from __future__ import annotations
import sys, urllib.request, urllib.error, urllib.parse

def get(u, rng=None, t=12):
    try:
        req = urllib.request.Request(u, headers={"Range": rng} if rng else {})
        with urllib.request.urlopen(req, timeout=t) as r: return r.status, r.read(200000)
    except urllib.error.HTTPError as e: return e.code, b""
    except Exception as e: return 0, b""

def main():
    kind = sys.argv[1] if len(sys.argv) > 1 else "tv"
    limit = int(sys.argv[2]) if len(sys.argv) > 2 else 16
    base = sys.argv[3] if len(sys.argv) > 3 else "http://127.0.0.1:8931"
    st, body = get(f"{base}/api/v1/playlist/{kind}.m3u?top=1", t=30)
    lines = body.decode("utf-8", "replace").split("\n")
    pairs = [(lines[i].split(",", 1)[1], lines[i + 1]) for i in range(len(lines) - 1) if lines[i].startswith("#EXTINF")]
    ok = 0
    for name, u in pairs[:limit]:
        s1, b = get(u)
        good = s1 in (200, 206) and len(b) > 0
        info = f"{s1} {len(b)}B"
        if good and b[:7] == b"#EXTM3U":
            segs = [l for l in b.decode("utf-8", "replace").splitlines() if l and not l.startswith("#")]
            if segs:
                s2, b2 = get(segs[0], "bytes=0-65535")
                good = s2 in (200, 206) and len(b2) > 100
                info += f" seg={s2}/{len(b2)}B"
        ok += good
        print(f"{'OK ' if good else '   '} {name[:20]:<20} {info}")
    print(f"first-source playable: {ok}/{min(limit, len(pairs))} (playlist has {len(pairs)} channels)")
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
