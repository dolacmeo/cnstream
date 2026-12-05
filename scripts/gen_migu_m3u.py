#!/usr/bin/env python3
"""生成咪咕直播 m3u（现取 302 → 换 CDN 主机）。用法：python scripts/gen_migu_m3u.py [输出路径]"""
import json
import os
import sys
import pathlib
from urllib.parse import urlsplit

import httpx

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
ROOT = pathlib.Path(__file__).resolve().parent.parent
SRC_HOST = "gslbserv.itv.cmvideo.cn"
CDN_HOST = "cache.ott.fifalive.itv.cmvideo.cn"
UA = "okhttp/3.12.0"
c = httpx.Client(timeout=15, trust_env=True, follow_redirects=False, headers={"User-Agent": UA})


def resolve(cid):
    r = c.get("http://%s/index.m3u8?channel-id=FifastbLive&Contentid=%s&livemode=1&stbId=cnstream" % (SRC_HOST, cid))
    loc = r.headers.get("location") or ""
    if not loc:
        return None
    p = urlsplit(loc)
    return "http://%s%s%s" % (CDN_HOST, p.path, ("?" + p.query) if p.query else "")


def main():
    out = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "out/migu-live.m3u"
    doc = json.loads((ROOT / "catalog/migu-channels.json").read_text(encoding="utf-8"))
    lines = ["#EXTM3U"]
    ok = 0
    for ch in doc["channels"]:
        url = resolve(ch["contentid"])
        if not url:
            continue
        lines.append('#EXTINF:-1 group-title="%s",%s' % (ch["group"], ch["name"]))
        lines.append(url)
        ok += 1
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print("wrote %s  channels=%d" % (out, ok))


if __name__ == "__main__":
    main()
