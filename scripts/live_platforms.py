#!/usr/bin/env python3
"""直播平台适配层：把「接口 + 算法」固化成可复用资产，不存频道快照。

每个平台只做两件事：找到 1-2 个在线房间 -> 解析出可播地址 -> 取 1KB 验证。
结果写 catalog/live-platforms.yaml（接口、参数、签名说明、验证样本、状态）。
"""
import base64
import hashlib
import json
import os
import re
import sys
import time
import pathlib
from urllib.parse import unquote, urlencode

import httpx

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
ROOT = pathlib.Path(__file__).resolve().parent.parent
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
MUA = "Mozilla/5.0 (Linux; Android 11) AppleWebKit/537.36 Chrome/124 Mobile Safari/537.36"
c = httpx.Client(timeout=15, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})


def md5(s):
    return hashlib.md5(s.encode()).hexdigest()


def verify(url, referer=""):
    """用平台自己的 Referer 读 1KB，避免 403。"""
    """只读 1KB，判断是不是真流（#EXTM3U 或 FLV）。"""
    try:
        with c.stream("GET", url, headers={"Referer": referer} if referer else {}) as r:
            if r.status_code != 200:
                return {"ok": False, "status": r.status_code}
            chunk = b""
            for part in r.iter_bytes(1024):
                chunk += part
                if len(chunk) >= 1024:
                    break
        ok = chunk.startswith(b"FLV") or b"#EXTM3U" in chunk
        return {"ok": ok, "status": 200, "head": chunk[:16].decode("latin-1", "replace")}
    except Exception as e:  # noqa: BLE001
        return {"ok": False, "error": type(e).__name__}


def bili():
    r = c.get("https://api.live.bilibili.com/room/v1/area/getRoomList",
              params={"platform": "web", "parent_area_id": 1, "cate_id": 0, "area_id": 0,
                      "sort_type": "online", "page": 1, "page_size": 30},
              headers={"Referer": "https://live.bilibili.com/"})
    rooms = (r.json().get("data") or [])[:3]
    for room in rooms:
        rid = room.get("roomid")
        rr = c.get("https://api.live.bilibili.com/xlive/web-room/v1/playUrl/playUrl",
                   params={"cid": rid, "platform": "web", "qn": 10000, "https_url_req": 1},
                   headers={"Referer": "https://live.bilibili.com/%d" % rid})
        for d in ((rr.json().get("data") or {}).get("durl") or []):
            if d.get("url"):
                return {"room": rid, "url": d["url"], "protocol": "http-flv",
                        "enumerate": "api:room/v1/area/getRoomList", "resolve": "api:xlive/playUrl/playUrl",
                        "signing": "none（服务端 expires）"}, {"title": room.get("title")}
    raise RuntimeError("no-room")


def huya_sign(url):
    i, _, b = url.partition("?")
    parts = [p for p in b.split("&") if p]
    n = {p.split("=")[0]: p.split("=")[1] for p in parts if "=" in p}
    fm = base64.b64decode(unquote(n.get("fm", ""))).decode("utf-8", "replace")
    prefix = fm.split("_")[0]
    stream = re.sub(r"\.(flv|m3u8)$", "", i.split("/")[-1])
    f = str(int(time.time() * 1e7))
    ws = md5("_".join([prefix, "0", stream, f, n.get("wsTime", "")]))
    return "https:%s?wsSecret=%s&wsTime=%s&u=0&seqid=%s&%s" % (i, ws, n.get("wsTime"), f, parts[-1])


def huya():
    ids = list(dict.fromkeys(re.findall(r"www\.huya\.com/(\d{4,10})", c.get("https://www.huya.com/g/1").text)))[:20]
    for rid in ids:
        r = c.get("https://mp.huya.com/cache.php", params={"m": "Live", "do": "profileRoom", "roomid": rid},
                  headers={"Referer": "https://m.huya.com/"})
        try:
            st = ((r.json().get("data") or {}).get("stream") or {})
        except Exception:  # noqa: BLE001
            continue
        for b in (st.get("baseSteamInfoList") or []):
            base, sn, anti = b.get("sFlvUrl"), b.get("sStreamName"), b.get("sFlvAntiCode")
            if not (base and sn and anti):
                continue
            u = "%s/%s.flv?%s" % (base.rstrip("/"), sn, anti)
            if verify(u, "https://www.huya.com/").get("ok"):
                return {"room": rid, "url": u, "protocol": "http-flv", "verified": True,
                        "enumerate": "www.huya.com/g/N → roomid",
                        "resolve": "mp.huya.com/cache.php profileRoom → sFlvUrl/sStreamName/sFlvAntiCode",
                        "signing": "anti-code 由服务端直给，不重算"}, {"title": "huya %s" % rid}
    raise RuntimeError("no-room")


def douyu():
    rids = [it.get("rid") for it in ((c.get("https://www.douyu.com/gapi/rkc/directory/2_1/1").json()
                                      .get("data") or {}).get("rl") or [])][:8]
    for rid in rids:
        t13 = str(int(time.time() * 1000))
        r = c.post("https://playweb.douyucdn.cn/lapi/live/hlsH5Preview/%s" % rid,
                   data={"rid": rid, "did": "10000000000000000000000000001501"},
                   headers={"rid": str(rid), "time": t13, "auth": md5(str(rid) + t13),
                            "User-Agent": MUA, "Referer": "https://m.douyu.com/"})
        rtmp = (r.json().get("data") or {}).get("rtmp_live") or ""
        if rtmp:
            return {"room": rid, "url": "https://hw-tct.douyucdn.cn/live/%s" % rtmp, "protocol": "hls",
                    "enumerate": "www.douyu.com/gapi/rkc/directory/2_1/N",
                    "resolve": "playweb.douyucdn.cn hlsH5Preview → hw-tct.douyucdn.cn/live/<rtmp_live>",
                    "signing": "auth=md5(rid+毫秒)；txSecret 由服务端给"}, {"title": "douyu %s" % rid}
    raise RuntimeError("no-room")


def acfun():
    r = c.get("https://live.acfun.cn/api/channel/list", params={"page": 1, "pageSize": 30},
              headers={"Referer": "https://live.acfun.cn/"})
    items = ((r.json().get("channelListData") or {}).get("liveList") or [])[:2]
    s = httpx.Client(timeout=15, trust_env=True, follow_redirects=True,
                     headers={"User-Agent": MUA, "content-type": "application/x-www-form-urlencoded", "cookie": "_did=H5_", "referer": "https://m.acfun.cn/"})
    login = s.post("https://id.app.acfun.cn/rest/app/visitor/login", data="sid=acfun.api.visitor").json()
    for it in items:
        aid = it.get("authorId")
        rr = s.post("https://api.kuaishouzt.com/rest/zt/live/web/startPlay",
                    params={"subBiz": "mainApp", "kpn": "ACFUN_APP", "kpf": "PC_WEB", "userId": login["userId"],
                            "did": "H5_", "acfun.api.visitor_st": login["acfun.api.visitor_st"]},
                    data="authorId=%s&pullStreamType=FLV" % aid, headers={"referer": "https://m.acfun.cn/"})
        vp = json.loads(((rr.json().get("data") or {}).get("videoPlayRes") or "{}"))
        for man in (vp.get("liveAdaptiveManifest") or []):
            for rep in ((man.get("adaptationSet") or {}).get("representation") or [])[:1]:
                if rep.get("url"):
                    return {"room": aid, "url": rep["url"], "protocol": "http-flv",
                            "enumerate": "live.acfun.cn/api/channel/list",
                            "resolve": "id.app.acfun.cn visitor login -> api.kuaishouzt.com startPlay",
                            "signing": "visitor_st 票据（公开访客接口）"}, {"title": it.get("title")}
    raise RuntimeError("no-room")


def kuaishou():
    r = c.get("https://live.kuaishou.com/live_api/liveroom/recommend", params={"page": 1},
              headers={"Referer": "https://live.kuaishou.com/"})
    for item in ((r.json().get("data") or {}).get("list") or [])[:5]:
        for pu in item.get("playUrls") or []:
            for rep in ((pu.get("adaptationSet") or {}).get("representation") or []):
                u = rep.get("url") or ""
                if u and (".m3u8" in u or ".flv" in u):
                    return {"room": item.get("id"), "url": u, "protocol": "hls" if ".m3u8" in u else "http-flv",
                            "enumerate": "live.kuaishou.com/live_api/liveroom/recommend",
                            "resolve": "同接口 playUrls[].adaptationSet.representation[].url",
                            "signing": "none（服务端直给）"}, {"title": "kuaishou"}
    raise RuntimeError("no-room")


def cc():
    r = c.get("https://cc.163.com/api/category/live/", params={"format": "json", "start": 0, "size": 30},
              headers={"Referer": "https://cc.163.com/"})
    lives = r.json().get("lives") or []
    for room in lives[:8]:
        ccid = room.get("ccid")
        if not ccid:
            continue
        p2 = c.get("https://vapi.cc.163.com/video_play_url/%s" % ccid, headers={"Referer": "https://cc.163.com/"})
        try:
            j = p2.json()
        except Exception:  # noqa: BLE001
            continue
        u = j.get("videourl") or j.get("bakvideourl")
        if u:
            return {"room": ccid, "url": u, "protocol": "hls" if "m3u8" in u else "http-flv",
                    "enumerate": "cc.163.com/api/category/live/?format=json&start=0&size=30",
                    "resolve": "vapi.cc.163.com/video_play_url/<ccid>",
                    "signing": "none（公开接口）"}, {"title": room.get("title") or "cc"}
    raise RuntimeError("no-room")


def yy():
    r = c.get("https://www.yy.com/apiSearch/doSearch.json", params={"q": "热门", "t": 120, "n": 1, "s": 0},
              headers={"Referer": "https://www.yy.com/search?type=120"})
    docs = ((((r.json().get("data") or {}).get("searchResult") or {}).get("response") or {})
            .get("120", {}).get("docs") or [])
    sids = [str(d["ssid"]) for d in docs if isinstance(d, dict) and d.get("liveOn") and d.get("ssid")][:6]
    for rid in sids:
        rr = c.get("https://interface.yy.com/hls/new/get/%s/%s/1200" % (rid, rid),
                   params={"source": "wapyy", "callback": "jsonp3"}, headers={"Referer": "https://wap.yy.com/"})
        t = rr.text.strip()
        if t.startswith("jsonp3("):
            t = t[len("jsonp3("):].rstrip(");")
        try:
            j = json.loads(t)
        except Exception:  # noqa: BLE001
            continue
        u = j.get("hls")
        if u:
            return {"room": rid, "url": u, "protocol": "hls",
                    "enumerate": "www.yy.com/apiSearch/doSearch.json?t=120（docs[].ssid + liveOn）",
                    "resolve": "interface.yy.com/hls/new/get/<ssid>/<ssid>/1200（jsonp3）",
                    "signing": "jsonp 回调，无客户端签名"}, {"title": "yy %s" % rid}
    raise RuntimeError("no-room")


def laifeng():
    info = json.dumps({"clientInfo": {"appName": "laifengPc", "appVersion": "1.0.0", "appKey": "24679788", "appId": 1000}})
    r = c.get("https://yapi.laifeng.com/lftop/mtop.youku.laifeng.rec.pc.attention.get/2.0/",
              params={"page": 1, "pageSize": 6, "filter": 5, "appKey": "24679788", "info": info},
              headers={"Referer": "https://www.laifeng.com/"})
    items = ((r.json().get("data") or {}).get("itemList") or [])
    rooms = [i.get("roomId") for i in items if i.get("isLiving") and i.get("roomId")][:5]
    for rid in rooms:
        rr = c.get("https://yapi.laifeng.com/lftop/mtop.youku.laifeng.live.center.liveplaycontrol/1.0/",
                   params={"liveId": rid, "ccode": "live05010101laifeng", "app": "Pc",
                           "appKey": "24679788", "info": info},
                   headers={"Referer": "https://www.laifeng.com/"}).json()
        data = (rr.get("data") or {}).get("data") or {}
        for mc in ((data.get("micInfo") or {}).get("mcs") or []):
            pi = ((mc.get("ms") or {}).get("playInfo") or {})
            for key in ("hls", "httpFlv"):
                for item in (pi.get(key) or []):
                    u = item.get("Url")
                    if u:
                        return {"room": rid, "url": u, "protocol": "hls" if key == "hls" else "http-flv",
                                "enumerate": "yapi.laifeng.com mtop.youku.laifeng.rec.pc.attention.get",
                                "resolve": "liveplaycontrol → micInfo.mcs[].ms.playInfo.{hls,httpFlv}[].Url",
                                "signing": "auth_key（播放信息内直给）"}, {"title": "laifeng %s" % rid}
    raise RuntimeError("no-room")


def inke():
    h = {"User-Agent": MUA, "Referer": "https://www.inke.cn/", "Origin": "https://www.inke.cn"}
    r = c.get("https://webapi.busi.inke.cn/web/Live_hot_pc", params={"page": 1, "count": 10}, headers=h)
    rec = (((r.json().get("data") or {}).get("list") or {}).get("recommend") or [])[:8]
    for it in rec:
        u = it.get("stream_addr") or it.get("stream_multi_addr")
        if u:
            return {"room": it.get("uid"), "url": u, "protocol": "http-flv" if "flv" in u else "hls",
                    "enumerate": "webapi.busi.inke.cn/web/Live_hot_pc",
                    "resolve": "列表项 stream_addr 直给（无需 live_share_pc）",
                    "signing": "none（公开接口）"}, {"title": it.get("nick") or "inke"}
    raise RuntimeError("no-room")


def douyin():
    html = c.get("https://live.douyin.com/category/1").text
    rids = list(dict.fromkeys(re.findall(r'live\.douyin\.com/(\d{4,20})', html)))[:5]
    for web_rid in rids:
        params = {"aid": 6383, "app_name": "douyin_web", "live_id": 1, "device_platform": "web",
                  "language": "zh-CN", "enter_from": "web_live", "web_rid": web_rid,
                  "cookie_enabled": "true", "browser_language": "zh-CN", "browser_platform": "Win32",
                  "browser_name": "Chrome", "browser_version": "124.0.0.0"}
        r = c.get("https://live.douyin.com/webcast/room/web/enter/", params=params,
                  headers={"Referer": "https://live.douyin.com/%s" % web_rid})
        try:
            room = (((r.json().get("data") or {}).get("data") or [{}])[0] or {})
        except Exception:  # noqa: BLE001
            continue
        su = room.get("stream_url") or {}
        # 优先 FLV：浏览器实测 FLV 可直接 200 读到 FLV 头；HLS 冷 CDN 常被拒
        cands = []
        for key in ("flv_pull_url", "flv_pull_url_map"):
            v = su.get(key)
            if isinstance(v, dict):
                for q in ("FULL_HD1", "HD1", "SD1", "SD2", "ORIGION"):
                    if v.get(q):
                        cands.append(v[q])
                cands += [x for x in v.values() if isinstance(x, str)]
            elif isinstance(v, str) and v:
                cands.append(v)
        for key in ("hls_pull_url", "hls_pull_url_map"):
            v = su.get(key)
            if isinstance(v, dict):
                cands += [x for x in v.values() if isinstance(x, str)]
            elif isinstance(v, str) and v:
                cands.append(v)
        for u in cands[:6]:
            return {"room": web_rid, "url": u, "protocol": "http-flv" if "flv" in u else "hls",
                    "enumerate": "live.douyin.com/category/1 → web_rid",
                    "resolve": "live.douyin.com/webcast/room/web/enter（优先 flv_pull_url）",
                    "signing": "expire/sign 由服务端给，分钟级时效"}, {"title": "douyin %s" % web_rid}
    raise RuntimeError("no-room")


SEED_REF = {"bilibili": "https://live.bilibili.com/", "huya": "https://www.huya.com/",
            "douyu": "https://www.douyu.com/", "acfun": "https://live.acfun.cn/",
            "kuaishou": "https://live.kuaishou.com/", "cc": "https://cc.163.com/",
            "yy": "https://www.yy.com/", "laifeng": "https://www.laifeng.com/",
            "inke": "https://www.inke.cn/", "douyin": "https://live.douyin.com/"}
SEEDS = {"yy": ["1349606469"], "laifeng": ["8032155"], "douyin": ["335354047186"],
         "kuaishou": ["KPL704668133"], "inke": ["5579391"]}


def with_seeds(pid, rids, limit=3):
    out = list(rids)
    for x in SEEDS.get(pid, []):
        if x not in out:
            out.append(x)
    return out[:limit]


def kugou():
    r = c.get("https://fx1.service.kugou.com/mfanxing-home/h5/cdn/room/index/list",
              params={"pid": 0, "kugouId": 0, "doubleLiveFirst": 1, "platform": 7, "version": 99999,
                      "channel": 0, "page": 1, "appid": 1010},
              headers={"Referer": "https://fanxing.kugou.com/"})
    rids = list(dict.fromkeys(re.findall(r'"roomId"\s*:\s*"?(\d{3,12})', r.text)))[:5]
    for rid in rids:
        rr = c.get("https://fx1.service.kugou.com/video/mo/live/pull/h5/v3/streamaddr",
                   params={"roomId": rid, "platform": 18, "version": 1000, "streamType": "3-6",
                           "liveType": 1, "ch": "fx", "ua": "fx-mobile-h5", "kugouId": 0, "layout": 1},
                   headers={"Referer": "https://fanxing.kugou.com/"})
        try:
            j = rr.json()
        except Exception:  # noqa: BLE001
            continue
        for h in ((j.get("data") or {}).get("horizontal") or []):
            for u in (h.get("hls") or []):
                if u:
                    return {"room": rid, "url": u, "protocol": "hls",
                            "enumerate": "fx1.service.kugou.com/mfanxing-home/h5/cdn/room/index/list",
                            "resolve": "fx1.service.kugou.com/video/mo/live/pull/h5/v3/streamaddr",
                            "signing": "txSecret 服务端给"}, {"title": "kugou %s" % rid}
    raise RuntimeError("no-room")


def showself():
    v = c.get("https://service.showself.com/v2/custuser/visitor",
              headers={"Referer": "https://www.showself.com/"}).json()
    d = v.get("data") or {}
    uid, sid = d.get("uid"), d.get("sessionid")
    if not (uid and sid):
        raise RuntimeError("no-visitor")
    r = c.get("https://www.showself.com/json/CommonRooms.json",
              headers={"Referer": "https://www.showself.com/"})
    rids = list(dict.fromkeys(re.findall(r'"(?:roomid|roomId|rid)"\s*:\s*"?(\d{3,12})', r.text)))[:6]
    for rid in rids:
        params = {"accessToken": sid, "tku": uid, "_st1": int(time.time() * 1000)}
        payload = {"groupid": "999", "roomid": rid, "sessionid": sid, "sessionId": sid}
        merged = dict(params, **payload)
        payload["_ajaxData1"] = md5(urlencode(sorted(merged.items())) + "sh0wselfh5")
        r2 = c.post("https://service.showself.com/v2/rooms/%s/members?%s" % (rid, urlencode(params)),
                    json=payload, headers={"Referer": "https://www.showself.com/"})
        try:
            j = r2.json()
        except Exception:  # noqa: BLE001
            continue
        ri = (j.get("data") or {}).get("roomInfo") or {}
        anchor = ri.get("anchor") or [{}]
        media = (anchor[0] or {}).get("media_url")
        if ri.get("live_status") == "1" and media:
            return {"room": rid, "url": media, "protocol": "http-flv",
                    "enumerate": "www.showself.com/json/CommonRooms.json",
                    "resolve": "visitor token → POST /v2/rooms/<rid>/members（_ajaxData1=md5(排序参数+sh0wselfh5)）",
                    "signing": "访客票据 + md5 签名，无需登录"}, {"title": "showself %s" % rid}
    raise RuntimeError("no-room")


MIGU_CACHE = {}


def _migu_ddcalcu_const():
    """从上游公开实现取 ddCalcu 常量（develop202/migu_video utils/ddCalcuURL.js），不落盘。"""
    if MIGU_CACHE:
        return MIGU_CACHE
    src = c.get("https://raw.githubusercontent.com/develop202/migu_video/main/utils/ddCalcuURL.js").text
    blk = re.search(r'"android":\s*\{(.*?)\}', src, re.S).group(1)
    MIGU_CACHE["keys"] = re.search(r'"keys":\s*"([^"]+)"', blk).group(1)
    MIGU_CACHE["words"] = re.findall(r"'([^']*)'", re.search(r'"words":\s*\[(.*?)\]', blk).group(1))
    MIGU_CACHE["third"] = int(re.search(r'"thirdReplaceIndex":\s*(\d+)', blk).group(1))
    MIGU_CACHE["suffix"] = re.search(r'"suffix":\s*"([^"]+)"', blk).group(1)
    return MIGU_CACHE


def _migu_ddcalcu(pu, pid, rate):
    k = MIGU_CACHE
    words = list(k["words"])
    if str(rate) == "2":
        words[0] = "v"
    day = time.strftime("%Y%m%d")
    out = []
    for i in range(len(pu) // 2):
        out.append(pu[len(pu) - i - 1])
        out.append(pu[i])
        if i == 1:
            out.append(words[0])
        elif i == 2:
            out.append(k["keys"][int(day[0])])
        elif i == 3:
            out.append(k["keys"][int(str(pid)[k["third"]])])
        elif i == 4:
            out.append(words[3])
    return "".join(out)


def migu():
    const = _migu_ddcalcu_const()
    mh = {"AppVersion": "2600037000", "TerminalId": "android",
          "X-UP-CLIENT-CHANNEL-ID": "2600037000-99000-200300220100002",
          "appCode": "miguvideo_default_android", "User-Agent": UA}
    lst = c.get("https://v0-sc.miguvideo.com/vms-match/v6/staticcache/basic/match-list/"
                "normal-match-list/0/all/default/1/miguvideo", headers={"Referer": "https://www.miguvideo.com/"}).json()
    cands = []
    for day, arr in ((lst.get("body") or {}).get("matchList") or {}).items():
        for it in arr:
            if it.get("mgdbId") and it.get("matchStatus") == "1":
                cands.append(it["mgdbId"])
    for mgdb in cands[:5]:
        bd = c.get("https://vms-sc.miguvideo.com/vms-match/v6/staticcache/basic/basic-data/%s/miguvideo" % mgdb,
                   headers={"Referer": "https://www.miguvideo.com/"}).json()
        pid = (bd.get("body") or {}).get("pId")
        if not pid:
            continue
        ts = str(int(time.time() * 1000))
        sign = md5(md5(ts + str(pid) + "26000370") + "3ce941cc3cbc40528bfd1c64f9fdf6c0migu0123")
        rj = c.get("https://play.miguvideo.com/playurl/v1/play/playurl",
                   params={"sign": sign, "rateType": 3, "contId": pid, "timestamp": ts,
                           "salt": "1230024", "flvEnable": "true", "super4k": "true"}, headers=mh).json()
        ui = ((rj.get("body") or {}).get("urlInfo") or {})
        u = ui.get("url") or ""
        if not u:
            continue
        rate = ui.get("rateType") or 3
        if "&puData=" in u:
            pu = u.split("&puData=")[1]
            u = u + "&ddCalcu=" + _migu_ddcalcu(pu, pid, rate) + const["suffix"]
        if verify(u, "https://www.miguvideo.com/").get("ok"):
            return ({"room": pid, "url": u, "protocol": "http-flv",
                    "enumerate": "v0-sc.miguvideo.com vms-match/v6 .../normal-match-list（按 matchStatus=1 过滤进行中）",
                    "resolve": "basic-data/<mgdbId>→pId；play.miguvideo.com/playurl/v1 + sign=md5(md5(ts+pid+ver)+suffix) + salt；再拼 ddCalcu（上游 ddCalcuURL.js 交错算法）+ sv=10004&ct=android",
                    "signing": "salt=1230024 + 固定后缀；ddCalcu 指定位交织（无需登录、无需 WASM）"},
                    {"title": "migu %s" % pid})
    raise RuntimeError("no-room")


PLATFORMS = [
    ("bilibili", "哔哩哔哩", bili), ("huya", "虎牙直播", huya), ("douyu", "斗鱼直播", douyu),
    ("acfun", "AcFun 直播", acfun), ("kuaishou", "快手直播", kuaishou), ("cc", "网易 CC", cc),
    ("yy", "YY 直播", yy), ("laifeng", "来疯直播", laifeng), ("inke", "映客直播", inke),
    ("douyin", "抖音直播", douyin), ("kugou", "酷狗直播", kugou), ("showself", "秀色直播", showself), ("migu", "咪咕体育", migu),
]

rows = []
for pid, name, fn in PLATFORMS:
    row = {"id": pid, "name": name, "status": "failed", "error": None, "sample": None}
    try:
        got, meta = fn()
        row.update({k: got[k] for k in ("enumerate", "resolve", "signing", "protocol")})
        v = {"ok": True, "detail": "inline verify"} if got.get("verified") else verify(got["url"], (SEED_REF.get(pid) or ""))
        row["sample"] = {"room": got["room"], "url": got["url"], "protocol": got["protocol"],
                         "verified": v.get("ok"), "detail": v}
        row["status"] = "verified" if v.get("ok") else "resolved-not-verified"
    except Exception as e:  # noqa: BLE001
        row["error"] = "%s: %s" % (type(e).__name__, str(e)[:80])
    rows.append(row)
    print("%-10s %-22s %s" % (pid, row["status"], (row.get("sample") or {}).get("url", row["error"])[:80]))

lines = ["# 注意：本文件由 scripts/live_platforms.py 全量重生成，手工段落请写入 catalog/live-search.yaml",
         "schema: cnstream/live-platforms/v1",
         "updated: \"%s\"" % time.strftime("%Y-%m-%d"),
         "note: 直播平台接口与算法清单；只验证存活样本，不存频道快照。",
         "platforms:"]
for r in rows:
    lines.append("  - id: %s" % r["id"])
    lines.append("    name: %s" % r["name"])
    lines.append("    status: %s" % r["status"])
    for k in ("enumerate", "resolve", "signing", "protocol"):
        if r.get(k):
            lines.append("    %s: \"%s\"" % (k, str(r[k]).replace('"', "'")))
    if r.get("error"):
        lines.append("    error: \"%s\"" % str(r["error"]).replace('"', "'"))
    if r.get("sample"):
        s = r["sample"]
        lines.append("    sample: {room: \"%s\", protocol: %s, verified: %s}" % (s["room"], s["protocol"], str(s["verified"]).lower()))
        lines.append("    sample_url: \"%s\"" % s["url"].replace('"', "%22"))
(ROOT / "catalog/live-platforms.yaml").write_text("\n".join(lines) + "\n", encoding="utf-8")
print("\n->", ROOT / "catalog/live-platforms.yaml")