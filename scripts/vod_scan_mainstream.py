#!/usr/bin/env python3
"""主流平台 VOD 元数据扫描 + 筛选演示（只取元数据，不取播放地址）。

用法：python scripts/vod_scan_mainstream.py
覆盖：爱奇艺（channel 1/2/3/4/6）、哔哩哔哩（wbi 视频搜索作对照）
"""
import collections
import hashlib
import json
import os
import sys
import time

import httpx

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from vod_filter import decide  # noqa: E402

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
cli = httpx.Client(timeout=12, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})

IQIYI_CH = {1: "film", 2: "series", 3: "doc", 4: "anime", 6: "variety"}
MIXIN = [46,47,18,2,53,8,23,32,15,50,10,31,58,3,45,35,27,43,5,49,33,9,42,19,29,28,14,39,12,38,
         41,13,37,48,7,16,24,55,40,61,26,17,0,1,60,51,30,4,22,25,54,21,56,59,6,63,57,62,11,36,20,34,44,52]


def iqiyi_page(cid, n=20):
    j = cli.get("https://pcw-api.iqiyi.com/search/recommend/list",
                params={"channel_id": cid, "data_type": 1, "mode": 11, "page_id": 1, "ret_num": n},
                headers={"Referer": "https://www.iqiyi.com/"}).json()
    return ((j.get("data") or {}).get("list")) or []


def bili_mixin():
    nav = cli.get("https://api.bilibili.com/x/web-interface/nav").json()
    w = (nav.get("data") or {}).get("wbi_img") or {}
    img = w.get("img_url", "").rsplit("/", 1)[-1].split(".")[0]
    sub = w.get("sub_url", "").rsplit("/", 1)[-1].split(".")[0]
    return "".join((img + sub)[i] for i in MIXIN)[:32]


def bili_search(kw, n=20):
    p = {"search_type": "video", "keyword": kw, "page": 1}
    p["wts"] = int(time.time())
    strip = str.maketrans("", "", "!'()*")
    q = "&".join("%s=%s" % (k, str(v).translate(strip)) for k, v in sorted(p.items()))
    p["w_rid"] = hashlib.md5((q + bili_mixin()).encode()).hexdigest()
    j = cli.get("https://api.bilibili.com/x/web-interface/wbi/search/type", params=p,
                headers={"Referer": "https://search.bilibili.com/"}).json()
    return ((j.get("data") or {}).get("result")) or []


def run():
    stats = collections.Counter()
    kept = []
    print("== 爱奇艺（成品频道）==")
    for cid, cat in IQIYI_CH.items():
        items = iqiyi_page(cid)
        for it in items:
            rec = {"title": it.get("name"), "albumId": it.get("albumId"),
                   "category_tag": "category/" + cat, "payMark": it.get("payMark")}
            d = decide(rec, "iqiyi")
            stats["iqiyi keep" if d["keep"] else "iqiyi drop"] += 1
            if d["keep"]:
                kept.append(("iqiyi", it.get("name"), d["tags"]))
        print("  channel %d(%s) 取 %2d 条" % (cid, cat, len(items)))
    print("\n== 哔哩哔哩（UGC 对照）==")
    for kw in ("电视剧", "电影"):
        items = bili_search(kw)
        for it in items:
            rec = {"title": it.get("title"), "season_id": it.get("season_id"),
                   "duration": it.get("duration"), "category_tag": "category/series"}
            d = decide(rec, "bilibili")
            stats["bili keep" if d["keep"] else "bili drop"] += 1
        print("  keyword=%s 取 %2d 条" % (kw, len(items)))
    print("\n统计:", dict(stats))
    print("\n保留样例（最多 8 条）:")
    for row in kept[:8]:
        print("  ", row)
    return stats


if __name__ == "__main__":
    run()
