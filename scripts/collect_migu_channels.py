#!/usr/bin/env python3
"""咪咕直播频道（轮播台）采集：42 路，走 302 + CDN 域名替换。

技法来源：bowin6699/migu-live（MIT）。原始频道清单来自 YanG-1989/m3u 的 Migu.m3u。
  - 源站 gslbserv.itv.cmvideo.cn 会 302 到 heidong.cdn.cmvideo.cn（已下线，DNS 指黑洞）
  - 把 302 目标的主机换成 cache.ott.fifalive.itv.cmvideo.cn，路径与 AuthInfo 原样保留
产出一份「可复现的地址」清单；AuthInfo 带时间戳（分钟级），所以只存解析方法，不存快照。
"""
import json
import os
import re
import sys
import time
import pathlib
from urllib.parse import urlsplit, parse_qs

import httpx

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
ROOT = pathlib.Path(__file__).resolve().parent.parent
SRC_HOST = "gslbserv.itv.cmvideo.cn"
CDN_HOST = "cache.ott.fifalive.itv.cmvideo.cn"
UA = "okhttp/3.12.0"
LIST_URL = "https://raw.githubusercontent.com/bowin6699/migu-live/main/Migu-orig.m3u"

c = httpx.Client(timeout=15, trust_env=True, follow_redirects=False, headers={"User-Agent": UA})


def channels():
    txt = httpx.get(LIST_URL, timeout=30, follow_redirects=True, trust_env=True).text
    out, name, group = [], None, None
    for line in txt.splitlines():
        line = line.strip()
        if line.startswith("#EXTINF"):
            name = line.split(",")[-1].strip()
            m = re.search(r'group-title="([^"]*)"', line)
            group = m.group(1) if m else "咪咕"
        elif line.startswith("http") and "Contentid=" in line:
            q = parse_qs(urlsplit(line).query)
            cid = (q.get("Contentid") or [""])[0]
            if cid:
                out.append({"name": name or cid, "group": group or "咪咕", "contentid": cid})
            name, group = None, None
    return out


def resolve(cid):
    u = "http://%s/index.m3u8?channel-id=FifastbLive&Contentid=%s&livemode=1&stbId=cnstream" % (SRC_HOST, cid)
    r = c.get(u)
    loc = r.headers.get("location") or ""
    if not loc:
        return None, "no-302"
    p = urlsplit(loc)
    url = "http://%s%s%s" % (CDN_HOST, p.path, ("?" + p.query) if p.query else "")
    try:
        r2 = c.get(url)
    except Exception as e:  # noqa: BLE001
        return None, type(e).__name__
    if r2.status_code != 200 or "#EXTM3U" not in r2.text:
        return None, "http-%s" % r2.status_code
    first = r2.text.split("\n#EXTINF")[0]
    return {"url": url, "dead_host": p.netloc, "segments": r2.text.count("#EXTINF")}, "ok"


rows = channels()
print("channels", len(rows))
ok = 0
for r0 in rows:
    got, st = resolve(r0["contentid"])
    r0["status"] = st
    if got:
        r0["cdn_path"] = urlsplit(got["url"]).path
        r0["segments"] = got["segments"]
        ok += 1
    time.sleep(0.05)
doc = {"schema": "cnstream/migu-channels/v1",
       "generatedAt": time.strftime("%Y-%m-%dT%H:%M:%S+08:00"),
       "technique": "302 → 换 CDN 主机为 %s（技法来源 bowin6699/migu-live, MIT）" % CDN_HOST,
       "note": "AuthInfo 分钟级失效，只存解析方法；生成 m3u 用 scripts/gen_migu_m3u.py",
       "count": len(rows), "verified": ok, "channels": rows}
(ROOT / "catalog/migu-channels.json").write_text(json.dumps(doc, ensure_ascii=False, indent=1), encoding="utf-8")
print("verified", ok, "/", len(rows))
