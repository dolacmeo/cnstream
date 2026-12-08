#!/usr/bin/env python3
"""导出 PotPlayer 可直接播放的 M3U 列表（电视 / 广播各一份）。

频道定义来自 cnrtinfos 锚点；每个频道挑一个最佳流：
  1. probe.ok=1 的优先，其次按 probe.quality（分辨率）降序
  2. 同等条件下优先域名的 HLS 地址（比裸 IP 稳）
  3. 最后按 last_ok_at 新到旧

用法：
    python scripts/export_playlists.py
    python scripts/export_playlists.py --media tv
"""
import argparse
import collections
import json
import os
import re
import sqlite3
import sys
from pathlib import Path

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except (AttributeError, ValueError):
    pass

ROOT = Path(__file__).resolve().parent.parent
CNRTINFOS = Path(r"C:\Projects\cnrtinfos")
ANCHOR = CNRTINFOS / "data" / "channels" / "channels.json"

_STRUCT = ("广播电台", "电视台", "广播频道", "频道", "广播", "之声", "频率", "电台", "台")
_NOISE = ("超高清", "高清", "标清", "普清", "超清", "uhd", "hd")


def norm(name: str) -> str:
    s = name
    for w in _NOISE:
        s = s.replace(w, "")
    s = s.replace(" ", "").replace("｜", "").replace("|", "").replace("·", "")
    changed = True
    while changed:
        changed = False
        for w in _STRUCT:
            if s.endswith(w) and len(s) > len(w):
                s = s[:-len(w)]
                changed = True
                break
    return s.lower()


def main() -> int:
    ap = argparse.ArgumentParser(description="导出 M3U 播放列表")
    ap.add_argument("--db", type=Path, default=ROOT / "data" / "state.db")
    ap.add_argument("--anchor", type=Path, default=ANCHOR)
    ap.add_argument("--out", type=Path, default=ROOT / "out")
    ap.add_argument("--media", choices=["tv", "radio", "both"], default="both")
    ap.add_argument("--require-probe", action="store_true",
                    help="只输出探活通过的流（能播，但覆盖少）")
    ap.add_argument("--suffix", default="", help="文件名后缀，用来区分严格/全量版")
    args = ap.parse_args()

    doc = json.loads(args.anchor.read_text(encoding="utf-8"))
    channels = doc["channels"] if isinstance(doc, dict) else doc

    con = sqlite3.connect("file:%s?mode=ro" % str(args.db).replace("\\", "/"), uri=True)
    # 条目名 -> 流集合（电视 + 广播两个运行合并）
    runs = [r[0] for r in con.execute("SELECT run_id FROM entry GROUP BY run_id ORDER BY COUNT(*) DESC LIMIT 2")]
    by_name = collections.defaultdict(set)
    for run in runs:
        for nm, key in con.execute("SELECT name, stream_key FROM entry WHERE run_id=? AND stream_key IS NOT NULL", (run,)):
            k = (nm or "").strip()
            if k:
                by_name[k].add(key)

    # 流元数据
    # 只保留与目标媒体同类型的流：CCTV 有一批 type=radio 的「广播伴音」地址，
    # 塞进电视列表会播成纯音频。
    meta = {}
    for key, url, dom, proto, q, last_ok, stype in con.execute(
            "SELECT stream_key, url_norm, domain, protocol, quality, last_ok_at, type FROM stream"):
        meta[key] = (url, dom, proto, q, last_ok, stype)
    MEDIA_TYPE = {"tv": "iptv", "radio": "radio"}
    probed = {}
    for key, ok, qual in con.execute("SELECT stream_key, ok, quality FROM probe"):
        probed[key] = (ok, qual)

    # 临时/一次性推流地址：域名或路径里带这些标记的多半几天后就失效
    EPHEMERAL = re.compile(r"baidubce|bdstatic|merged_\d+|/live/stream_bduid_|\d{13,}", re.I)
    # 这些域名返回的是网页播放器（403），不是流
    WEBPAGE = re.compile(r"radio\.0472\.org|qingting\.fm/live/\?|/player", re.I)
    # 像流的路径
    STREAMISH = re.compile(r"\.(m3u8|m3u|mpd|flv|ts|mp3|aac|ogg)(\?|$)|/live/|/hls/", re.I)

    def score(key):
        url, dom, proto, q, last_ok, _stype = meta.get(key, ("", "", None, None, None, None))
        p_ok, p_q = probed.get(key, (None, 0))
        ip_host = bool(re.fullmatch(r"[\d.]+|\[[0-9a-fA-F:]+\]", dom or ""))
        return (
            1 if (p_ok == 1 and not EPHEMERAL.search(url or "")) else 0,
            1 if not EPHEMERAL.search(url or "") else 0,   # 稳定地址优先于通过探活的临时地址
            p_q or 0,                          # 探活分辨率
            1 if (proto == "hls" or (url or "").endswith(".m3u8")) else 0,
            0 if ip_host else 1,               # 域名优先于裸 IP
            -(len(url or "")),
            last_ok or "",
        )

    normed = collections.defaultdict(set)
    for k, keys in by_name.items():
        nk = norm(k)
        if nk:
            normed[nk] |= keys

    def streams_of(ch):
        keys = set()
        for n in [ch["name"]] + list(ch.get("aliases") or []):
            keys |= by_name.get(n, set())
            nk = norm(n)
            if nk:
                keys |= normed.get(nk, set())
        return keys

    media_wanted = ["tv", "radio"] if args.media == "both" else [args.media]
    args.out.mkdir(parents=True, exist_ok=True)
    summary = []
    for media in media_wanted:
        picked = []
        for ch in channels:
            if ch.get("mediaType") != media:
                continue
            want = MEDIA_TYPE[media]
            keys = set()
            for k in streams_of(ch):
                info = meta.get(k)
                if not info or info[5] != want:
                    continue
                url = info[0] or ""
                if WEBPAGE.search(url):
                    continue
                # 探活通过的照收；没探活的必须像流地址，否则大概率是死链
                p_ok = probed.get(k, (None, 0))[0]
                if args.require_probe:
                    if p_ok == 1:
                        keys.add(k)
                elif p_ok == 1 or STREAMISH.search(url):
                    keys.add(k)
            if not keys:
                continue
            best = max(keys, key=score)
            url = meta[best][0]
            if not url:
                continue
            picked.append((ch, url, len(keys)))
        picked.sort(key=lambda x: x[0]["number"])

        label = "电视" if media == "tv" else "广播"
        path = args.out / ("%s直播%s.m3u" % (label, args.suffix))
        with path.open("w", encoding="utf-8", newline="\n") as f:
            f.write("#EXTM3U\n")
            for ch, url, _n in picked:
                logo = (ch.get("refs") or {}).get("logoSource") or ""
                f.write('#EXTINF:-1 tvg-id="%s" tvg-name="%s" tvg-logo="%s" group-title="%s",%s\n'
                        % (ch["id"], ch["name"], logo, ch.get("region", {}).get("province", ""), ch["name"]))
                f.write(url + "\n")
        total = sum(1 for c in channels if c.get("mediaType") == media)
        print("%s: %d / %d 个频道有可播地址 -> %s" % (label, len(picked), total, path.name))
        summary.append((label, len(picked), total, path))
    return 0


if __name__ == "__main__":
    sys.exit(main())
