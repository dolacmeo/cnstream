#!/usr/bin/env python3
"""直播平台「频道搜索」适配层：把已验证的搜索接口固化下来。

已验证：bilibili(wbi) / cc / yy / douyu(partial)
浏览器方案：huya（搜索结果由客户端渲染，需读 DOM）
登录门槛：douyin（2483 请先登录）
"""
import hashlib
import json
import os
import sys
import time

import httpx

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=20, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})

MIXIN_TAB = [46, 47, 18, 2, 53, 8, 23, 32, 15, 50, 10, 31, 58, 3, 45, 35, 27, 43, 5, 49, 33, 9,
             42, 19, 29, 28, 14, 39, 12, 38, 41, 13, 37, 48, 7, 16, 24, 55, 40, 61, 26, 17,
             0, 1, 60, 51, 30, 4, 22, 25, 54, 21, 56, 59, 6, 63, 57, 62, 11, 36, 20, 34, 44, 52]


def bili_mixin():
    j = c.get("https://api.bilibili.com/x/web-interface/nav").json()
    w = (j.get("data") or {}).get("wbi_img") or {}
    img = w.get("img_url", "").rsplit("/", 1)[-1].split(".")[0]
    sub = w.get("sub_url", "").rsplit("/", 1)[-1].split(".")[0]
    return "".join((img + sub)[i] for i in MIXIN_TAB)[:32]


def bili_sign(params, mixin):
    p = dict(params)
    p["wts"] = int(time.time())
    strip = str.maketrans("", "", "!'()*")
    q = "&".join("%s=%s" % (k, str(v).translate(strip)) for k, v in sorted(p.items()))
    p["w_rid"] = hashlib.md5((q + mixin).encode()).hexdigest()
    return p


def search_bilibili(kw, page=1):
    params = bili_sign({"search_type": "live", "keyword": kw, "page": page, "page_size": 20}, bili_mixin())
    j = c.get("https://api.bilibili.com/x/web-interface/wbi/search/type", params=params,
              headers={"Referer": "https://search.bilibili.com/"}).json()
    res = (j.get("data") or {}).get("result") or {}
    out = []
    for x in res.get("live_room") or []:
        out.append({"platform": "bilibili", "room": x.get("roomid"), "title": (x.get("title") or "").strip(),
                    "url": "https://live.bilibili.com/%s" % x.get("roomid")})
    return out


def search_cc(kw, page=1):
    j = c.get("https://cc.163.com/search/anchor/", params={"page": page, "size": 30, "query": kw},
              headers={"Referer": "https://cc.163.com/"}).json()
    out = []
    for x in (((j.get("webcc_anchor") or {}).get("result")) or []):
        ccid = x.get("ccid") or x.get("uid")
        if ccid:
            out.append({"platform": "cc", "room": ccid,
                        "title": (x.get("nickname") or x.get("nickname_highlight") or "").strip(),
                        "url": "https://cc.163.com/%s" % ccid})
    return out


def search_yy(kw, page=1):
    j = c.get("https://www.yy.com/apiSearch/doSearch.json", params={"q": kw, "t": 120, "n": 1, "s": 0},
              headers={"Referer": "https://www.yy.com/search?type=120"}).json()
    docs = ((((j.get("data") or {}).get("searchResult") or {}).get("response") or {}).get("120", {}).get("docs")) or []
    out = []
    for d in docs:
        if isinstance(d, dict) and d.get("ssid"):
            out.append({"platform": "yy", "room": d.get("ssid"), "title": (d.get("nick") or d.get("name") or "").strip(),
                        "live": bool(d.get("liveOn")), "url": "https://www.yy.com/%s" % d.get("ssid")})
    return out


def search_douyu(kw, page=1):
    j = c.get("https://www.douyu.com/japi/search/api/getSearchRec", params={"kw": kw},
              headers={"Referer": "https://www.douyu.com/"}).json()
    out = []
    for x in ((j.get("data") or {}).get("roomResult") or []):
        rid = x.get("rid")
        if rid:
            out.append({"platform": "douyu", "room": rid,
                        "title": (x.get("nickName") or x.get("cateName") or "").strip(),
                        "live": x.get("isLive") == 2, "url": "https://www.douyu.com/%s" % rid})
    return out


SEARCH = {"bilibili": search_bilibili, "cc": search_cc, "yy": search_yy, "douyu": search_douyu}

if __name__ == "__main__":
    kw = sys.argv[1] if len(sys.argv) > 1 else "游戏"
    result = {}
    for name, fn in SEARCH.items():
        try:
            rows = fn(kw)
            result[name] = {"count": len(rows), "items": rows[:5]}
            print("%-10s %3d  %s" % (name, len(rows), (rows[0]["title"][:20] if rows else "-")))
        except Exception as e:  # noqa: BLE001
            result[name] = {"error": "%s: %s" % (type(e).__name__, str(e)[:60])}
            print("%-10s ERR  %s" % (name, type(e).__name__))
    print(json.dumps({"keyword": kw, "result": result}, ensure_ascii=False)[:600])
