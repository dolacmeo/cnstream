#!/usr/bin/env python3
"""网络直播采集 v2：四平台枚举 + 公开接口取流（斗鱼/虎牙签名按开源项目算法实现）。

来源与算法出处（公开开源项目，MIT/未声明）：
  - wbt5/real-url  douyu.py / huya.py / acfun.py
  - B 站 playUrl 公开接口
只登记带时效的播放地址（gate=keyed），不做登录态复用。
"""
import base64
import hashlib
import json
import os
import re
import sys
import time
import pathlib
from urllib.parse import unquote, urlsplit

import httpx

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
ROOT = pathlib.Path(__file__).resolve().parent.parent
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
MUA = "Mozilla/5.0 (Linux; Android 11) AppleWebKit/537.36 Chrome/124 Mobile Safari/537.36"
c = httpx.Client(timeout=20, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})
CAPS = {"bili": 400, "huya": 200, "douyu": 200, "acfun": 120}
streams, stats = [], {}


def md5(s):
    return hashlib.md5(s.encode()).hexdigest()


def add(platform, name, url, page, protocol="hls", gate="keyed", evidence=""):
    streams.append({"site_id": "live-" + platform, "site_name": {"bili": "哔哩哔哩直播", "huya": "虎牙直播",
                    "douyu": "斗鱼直播", "acfun": "AcFun 直播"}[platform], "name": name, "url": url,
                    "type": "live", "gate": gate, "protocol": protocol, "page": page,
                    "group": platform, "evidence": evidence})


def bili():
    rooms = {}
    for area in range(1, 13):
        for page in range(1, 3):
            try:
                r = c.get("https://api.live.bilibili.com/room/v1/area/getRoomList",
                          params={"platform": "web", "parent_area_id": area, "cate_id": 0, "area_id": 0,
                                  "sort_type": "online", "page": page, "page_size": 30},
                          headers={"Referer": "https://live.bilibili.com/"})
                for it in (r.json().get("data") or []):
                    rid = it.get("roomid")
                    if rid and rid not in rooms:
                        rooms[rid] = (it.get("title") or "bilibili 直播间").strip()
            except Exception:  # noqa: BLE001
                pass
            if len(rooms) >= CAPS["bili"]:
                break
        if len(rooms) >= CAPS["bili"]:
            break
    got = 0
    for rid, title in list(rooms.items())[: CAPS["bili"]]:
        try:
            r = c.get("https://api.live.bilibili.com/xlive/web-room/v1/playUrl/playUrl",
                      params={"cid": rid, "platform": "web", "qn": 10000, "https_url_req": 1},
                      headers={"Referer": "https://live.bilibili.com/%d" % rid})
            d = r.json().get("data") or {}
            for u in [x.get("url") for x in (d.get("durl") or []) if x.get("url")][:1]:
                add("bili", title, u, "https://live.bilibili.com/%d" % rid, "http-flv", "keyed", "api:playUrl")
                got += 1
        except Exception:  # noqa: BLE001
            continue
        time.sleep(0.05)
    stats["bili"] = {"rooms": len(rooms), "streams": got}


def huya_sign(url):
    i, _, b = url.partition("?")
    parts = [p for p in b.split("&") if p]
    n = {p.split("=")[0]: p.split("=")[1] for p in parts if "=" in p}
    fm = unquote(n.get("fm", ""))
    u = base64.b64decode(fm).decode("utf-8", "replace")
    prefix = u.split("_")[0]
    stream = re.sub(r"\.(flv|m3u8)$", "", i.split("/")[-1])
    f = str(int(time.time() * 1e7))
    ws_time = n.get("wsTime", "")
    ws = md5("_".join([prefix, "0", stream, f, ws_time]))
    return "https:%s?wsSecret=%s&wsTime=%s&u=0&seqid=%s&%s" % (i, ws, ws_time, f, parts[-1])


def huya():
    ids = []
    for g in range(1, 9):
        try:
            r = c.get("https://www.huya.com/g/%d" % g, headers={"Referer": "https://www.huya.com/"})
            ids += re.findall(r"www\.huya\.com/(\d{4,10})", r.text)
        except Exception:  # noqa: BLE001
            pass
    ids = list(dict.fromkeys(ids))[: CAPS["huya"]]
    got = 0
    for rid in ids:
        try:
            r = c.get("https://m.huya.com/%s" % rid, headers={"User-Agent": MUA})
            m = re.search(r'"liveLineUrl":"([\s\S]*?)",', r.text)
            if not m:
                continue
            line = base64.b64decode(m.group(1)).decode("utf-8", "replace")
            if not line or "replay" in line:
                continue
            url = huya_sign(line)
            add("huya", "虎牙 %s" % rid, url, "https://www.huya.com/%s" % rid, "hls", "keyed", "m.huya.com+sign")
            got += 1
        except Exception:  # noqa: BLE001
            continue
        time.sleep(0.05)
    stats["huya"] = {"rooms": len(ids), "streams": got}


def douyu():
    rids = []
    for page in range(1, 6):
        try:
            r = c.get("https://www.douyu.com/gapi/rkc/directory/2_1/%d" % page, headers={"Referer": "https://www.douyu.com/"})
            for it in ((r.json().get("data") or {}).get("rl") or []):
                if it.get("rid"):
                    rids.append((it["rid"], it.get("rn") or "斗鱼直播间"))
        except Exception:  # noqa: BLE001
            pass
    rids = rids[: CAPS["douyu"]]
    got = 0
    for rid, name in rids:
        try:
            t13 = str(int(time.time() * 1000))
            auth = md5(str(rid) + t13)
            r = c.post("https://playweb.douyucdn.cn/lapi/live/hlsH5Preview/%s" % rid,
                       data={"rid": rid, "did": "10000000000000000000000000001501"},
                       headers={"rid": str(rid), "time": t13, "auth": auth,
                                "User-Agent": MUA, "Referer": "https://m.douyu.com/"})
            d = r.json().get("data") or {}
            rtmp = d.get("rtmp_live") or ""
            key = re.search(r"(\d{1,8}[0-9a-zA-Z]+)_?\d{0,4}(?:/playlist|\.m3u8)", rtmp)
            if not key:
                continue
            url = "http://vplay1a.douyucdn.cn/live/%s.flv" % key.group(1)
            add("douyu", name, url, "https://www.douyu.com/%s" % rid, "http-flv", "keyed", "hlsH5Preview")
            got += 1
        except Exception:  # noqa: BLE001
            continue
        time.sleep(0.05)
    stats["douyu"] = {"rooms": len(rids), "streams": got}


def acfun():
    rooms = {}
    for page in range(1, 4):
        try:
            r = c.get("https://live.acfun.cn/api/channel/list", params={"page": page, "pageSize": 30},
                      headers={"Referer": "https://live.acfun.cn/"})
            for it in ((r.json().get("channelListData") or {}).get("liveList") or []):
                aid = it.get("authorId")
                if aid:
                    rooms[aid] = (it.get("title") or "AcFun 直播间").strip()
        except Exception:  # noqa: BLE001
            pass
    rooms = dict(list(rooms.items())[: CAPS["acfun"]])
    got = 0
    s = httpx.Client(timeout=20, trust_env=True, follow_redirects=True,
                     headers={"content-type": "application/x-www-form-urlencoded", "cookie": "_did=H5_",
                              "referer": "https://m.acfun.cn/"})
    try:
        login = s.post("https://id.app.acfun.cn/rest/app/visitor/login", data="sid=acfun.api.visitor").json()
        userid, ticket = login["userId"], login["acfun.api.visitor_st"]
    except Exception:  # noqa: BLE001
        stats["acfun"] = {"rooms": len(rooms), "streams": 0, "note": "login-failed"}
        return
    for aid, title in rooms.items():
        try:
            r = s.post("https://api.kuaishouzt.com/rest/zt/live/web/startPlay",
                       params={"subBiz": "mainApp", "kpn": "ACFUN_APP", "kpf": "PC_WEB",
                               "userId": userid, "did": "H5_", "acfun.api.visitor_st": ticket},
                       data="authorId=%s&pullStreamType=FLV" % aid,
                       headers={"referer": "https://m.acfun.cn/"})
            d = r.json().get("data") or {}
            vp = json.loads(d.get("videoPlayRes") or "{}")
            for man in (vp.get("liveAdaptiveManifest") or []):
                reps = ((man.get("adaptationSet") or {}).get("representation") or [])
                for rep in reps[:1]:
                    u = rep.get("url")
                    if u:
                        add("acfun", title, u, "https://live.acfun.cn/live/%s" % aid, "http-flv", "keyed", "visitor+startPlay")
                        got += 1
                        break
        except Exception:  # noqa: BLE001
            continue
        time.sleep(0.05)
    stats["acfun"] = {"rooms": len(rooms), "streams": got}


for fn in (bili, huya, douyu, acfun):
    try:
        fn()
    except Exception as e:  # noqa: BLE001
        stats[fn.__name__] = {"error": type(e).__name__}

doc = {"schema": "cnstream/live-streams/v1", "generatedAt": time.strftime("%Y-%m-%dT%H:%M:%S+08:00"),
       "stats": stats, "streams": streams}
(ROOT / "catalog/live-streams.json").write_text(json.dumps(doc, ensure_ascii=False, indent=1), encoding="utf-8")
print(json.dumps(stats, ensure_ascii=False))
print("total live streams:", len(streams))
