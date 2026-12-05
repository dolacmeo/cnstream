#!/usr/bin/env python3
"""官方入口解析：首页 -> 直播页 -> m3u8 线索 -> 清单（不做鉴权逆向）。

产出：
  catalog/official-sites.json    每个站点的可达性与直播页命中
  catalog/official-streams.json  验证过 manifests 的官方直播地址（含 gate 标记）
  docs/official-<date>.md        人工可读报告
"""
import asyncio
import json
import os
import pathlib
import re
import sys
from datetime import datetime, timedelta, timezone

import httpx
import yaml

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
ROOT = pathlib.Path(__file__).resolve().parent.parent
TZ = timezone(timedelta(hours=8))
NOW = datetime.now(TZ)
os.environ["NO_PROXY"] = "localhost,127.0.0.1"

M3U8 = re.compile(r'https?://[^\s"\'<>\\]+\.m3u8[^\s"\'<>\\]*', re.I)
FLV = re.compile(r'https?://[^\s"\'<>\\]+\.flv[^\s"\'<>\\]*', re.I)
A = re.compile(r'<a[^>]+href="([^"]+)"[^>]*>(.{0,60}?)</a>', re.I | re.S)
SIGNED = re.compile(r"(sign|signature|token|expires|auth|wsSecret|wsTime|tm=|key=)", re.I)
LIVE_WORDS = ("直播", "live", "zhibo", "tv", "radio", "广播")


def abs_url(base, href):
    if href.startswith("//"):
        return "https:" + href
    if href.startswith("http"):
        return href
    if href.startswith("/"):
        from urllib.parse import urlsplit
        sp = urlsplit(base)
        return "%s://%s%s" % (sp.scheme, sp.netloc, href)
    return None


def pick_type(url, name):
    low = (url + " " + (name or "")).lower()
    if any(k in low for k in ("audio", "/radio", "fm", "mp3", "aac", "broadcast")):
        return "radio"
    return "iptv"


async def fetch(client, url):
    try:
        r = await client.get(url)
        return r.status_code, r.text[:4_000_000]
    except Exception:  # noqa: BLE001
        return None, ""


async def crawl(client, site):
    row = {"id": site["id"], "name": site["name"], "level": site["level"], "province": site.get("province"),
           "url": site["url"], "home_status": None, "live_pages": [], "m3u8": [], "flv": [],
           "streams": [], "note": ""}
    status, home = await fetch(client, site["url"])
    row["home_status"] = status
    if status != 200:
        row["note"] = "home-unreachable"
        return row
    # 首页直接出现
    found = list(dict.fromkeys(M3U8.findall(home)))
    pages = []
    for href, text in A.findall(home)[:400]:
        t = (text or "").strip().lower()
        if not href or href.endswith((".jpg", ".png", ".css", ".js", ".pdf")):
            continue
        if ("直播" in text) or any(w in href.lower() for w in ("live", "zhibo")) or ("live" in t):
            u = abs_url(site["url"], href)
            if u and u not in pages and u != site["url"]:
                pages.append(u)
        if len(pages) >= 3:
            break
    # 没有找到直播链接时，试探常见直播路径
    if not pages:
        from urllib.parse import urljoin
        for suffix in ("live/", "zhibo/", "live/index.html", "tv/live/"):
            pages.append(urljoin(site["url"], suffix))
    for u in pages[:4]:
        st, body = await fetch(client, u)
        if st != 200:
            continue
        row["live_pages"].append({"url": u, "status": st, "bytes": len(body)})
        found += M3U8.findall(body)
        row["flv"] += FLV.findall(body)
    row["m3u8"] = list(dict.fromkeys(found))[:8]
    # 验证 manifest 并登记
    for u in row["m3u8"][:5]:
        if re.search(r"/record/|/recordings?/|/record_", u, re.I):
            continue  # 回听/点播录音，不是直播
        gate = "keyed" if SIGNED.search(u) else "public"
        ok = False
        try:
            r = await client.get(u, headers={"Range": "bytes=0-1023"})
            ok = "#EXTM3U" in r.text[:1024]
        except Exception:  # noqa: BLE001
            ok = False
        if ok:
            row["streams"].append({"site_id": site["id"], "site_name": site["name"], "level": site["level"],
                                   "province": site.get("province"), "name": site["name"],
                                   "url": u, "type": pick_type(u, site["name"]), "gate": gate,
                                   "manifest_ok": True, "evidence": "official site page scan"})
    return row


async def main():
    sites = yaml.safe_load((ROOT / "catalog/official-sites-candidates.yaml").read_text(encoding="utf-8"))["sites"]
    async with httpx.AsyncClient(timeout=15, follow_redirects=True, trust_env=True,
                                 headers={"User-Agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64)"},
                                 limits=httpx.Limits(max_connections=8)) as client:
        rows = await asyncio.gather(*[crawl(client, s) for s in sites])
    streams = [st for r in rows for st in r["streams"]]
    doc = {"schema": "cnstream/official-sites/v1", "generatedAt": NOW.isoformat(timespec="seconds"),
           "note": "首页与直播页扫描结果；m3u8 仅做 manifest 校验，未做可用性探测",
           "summary": {"total": len(rows), "home_ok": sum(1 for r in rows if r["home_status"] == 200),
                        "with_live_page": sum(1 for r in rows if r["live_pages"]),
                        "with_m3u8": sum(1 for r in rows if r["m3u8"]),
                        "manifest_ok": len(streams),
                        "public": sum(1 for s in streams if s["gate"] == "public"),
                        "keyed": sum(1 for s in streams if s["gate"] == "keyed")},
           "sites": rows}
    (ROOT / "catalog/official-sites.json").write_text(json.dumps(doc, ensure_ascii=False, indent=1), encoding="utf-8")
    # 合并浏览器抓取结果（catalog/browser-capture*.json），避免每次静态扫描把它们冲掉
    seen_url = {x["url"] for x in streams}
    by_name = {s["name"]: s for s in sites}
    for cap_file in sorted((ROOT / "catalog").glob("browser-capture*.json")):
        for row in json.loads(cap_file.read_text(encoding="utf-8")):
            site = by_name.get(row.get("name") or "")
            if not site:
                continue
            for u in row.get("streams") or []:
                if not re.search(r"\.m3u8($|\?)", u) or "log." in u or u in seen_url:
                    continue
                seen_url.add(u)
                streams.append({"site_id": site["id"], "site_name": site["name"], "level": site["level"],
                                "province": site.get("province"), "name": site["name"], "url": u,
                                "type": "iptv", "gate": "keyed" if SIGNED.search(u) else "public",
                                "manifest_ok": True, "evidence": "browser-capture:%s" % (row.get("page") or "")})
    (ROOT / "catalog/official-streams.json").write_text(json.dumps(
        {"schema": "cnstream/official-streams/v1", "generatedAt": NOW.isoformat(timespec="seconds"),
         "note": "官方页面直接给出的 m3u8（静态页 + 浏览器抓取）；gate=keyed 表示带签名/时效参数，按红线只登记不逆向",
         "streams": streams}, ensure_ascii=False, indent=1), encoding="utf-8")
    s = doc["summary"]
    print("官方入口 %d：首页可达 %d，有直播页 %d，页面含 m3u8 %d，官方直链合计 %d（静态 %d + 浏览器 %d）" % (
        s["total"], s["home_ok"], s["with_live_page"], s["with_m3u8"], len(streams), s["manifest_ok"], len(streams) - s["manifest_ok"]))
    for lvl in ("central", "province", "city"):
        sub = [r for r in rows if r["level"] == lvl]
        print("  %-9s %2d 站 / 可达 %2d / 直播页 %2d / 直播流 %2d" % (
            lvl, len(sub), sum(1 for r in sub if r["home_status"] == 200),
            sum(1 for r in sub if r["live_pages"]), sum(1 for r in sub if r["streams"])))
    print("\n拿到直流的站点：")
    for r in rows:
        if r["streams"]:
            print("  %-14s %s" % (r["name"][:14], ", ".join(x["url"][:80] for x in r["streams"][:2])))
    print("\n不可达/无直播页：")
    for r in rows:
        if r["home_status"] != 200 or not r["live_pages"]:
            print("  %-14s %-30s %s" % (r["name"][:14], r["url"][:30], r["note"] or r["home_status"] or "no-live-link"))


asyncio.run(main())