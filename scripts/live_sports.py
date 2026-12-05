#!/usr/bin/env python3
"""体育平台取流：自研实现（借鉴公开调用链的方法，不拷贝上游代码）。

覆盖：
  - PP体育/苏宁体育：sectionid → cid → oneplay play 接口 → AES 解密 k → m3u8
  - 爱奇艺体育：base36 房间号 → qpid → /jp/live 请求（vf 需站点 JS，未实现，记录状态）

口径：两个平台都是付费/登录内容，因此只做到「能解析出地址结构」，
不接入采集管道；状态写进 catalog/live-search.yaml。
"""
import base64
import binascii
import hashlib
import json
import os
import re
import sys
import time
from urllib.parse import parse_qsl, urlencode, urlsplit

import httpx
from Crypto.Cipher import AES

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
cli = httpx.Client(timeout=15, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})

# 接口常量（公开调用链上的固定值，非上游代码逻辑）
PPTV_APP = {"type": "mhpptv", "appId": "pptv.web.h5", "appPlt": "web", "appVer": "1.0.4",
            "channel": "sn.cultural", "sdkVer": "1.5.0", "allowFt": "0,1,2,3", "rf": 0,
            "ppi": "302c3530", "o": 0, "ahl_ver": 1,
            "ahl_random": "374b7d5d453b2c4d2e2e327452434168",
            "ahl_signa": "552aed5c0f2d2e561cd55991925ae817add78ceb86ede3ecac08dd4df6a31f78",
            "version": 1, "streamFormat": 1, "videoFormat": "m3u8",
            "vvId": "295b5e4a-4a77-442a-8594-36c47c87d6c5"}
PPTV_SALT = "V8oo0Or1f047NaiMTxK123LMFuINTNeI"


def pptv_section(section_id):
    """sectionid → (liveFlag, cid)"""
    j = cli.get("http://sportlive.suning.com/slsp-web/cms/competitionschedule/v1/detail/section.do",
                params={"sectionid": section_id}).json()
    d = j.get("data") or {}
    flag = d.get("liveFlag")
    lives = ((d.get("sectionInfo") or {}).get("lives") or [{}])
    first = lives[0] if lives else {}
    cid = first.get("cid") if flag == "1" else first.get("afterCid")
    return flag, cid, d


def pptv_play(cid):
    j = cli.get("http://oneplay.api.pptv.com/ups-service/play", params={**PPTV_APP, "cid": cid}).json()
    if j.get("code", 1) != 0:
        return None, "play-code-%s" % j.get("code")
    res = (((j.get("data") or {}).get("program") or {}).get("media") or {}).get("resource") or {}
    return res, "ok"


def pptv_stream(section_id):
    flag, cid, _ = pptv_section(section_id)
    if not flag or not cid:
        return None, "no-live-or-replay(flag=%s)" % flag
    res, st = pptv_play(cid)
    if not res:
        return None, st
    stream = ((res or {}).get("stream") or {})
    key_name = "live2" if flag == "1" else "vod2"
    node = stream.get(key_name) or {}
    items = node.get("item") or []
    if not items:
        return None, "no-items"
    dt = items[-1].get("dt") or {}
    try:
        if flag == "1":
            seed = dt["sh"]["content"] + dt["st"] + dt["bh"]["content"] + dt["iv"] + PPTV_SALT
            host = dt["bh"]["content"]
            path = "live/%s/%s/%s.m3u8" % (node.get("interval"), node.get("delay"),
                                           (items[-1]["rid"]).split(".")[0])
            extra = "?playback=0&"
        else:
            seed = dt["sh"] + dt["st"] + dt["id"] + dt["bh"] + dt["iv"] + PPTV_SALT
            host = dt["bh"]
            path = "%s.m3u8" % (items[-1]["rid"]).split(".")[0]
            extra = "?fpp.ver=1.0.0&"
        key_hex, n = (dt["key"]["content"]).split("-", 1)
        aes_key = binascii.a2b_hex(hashlib.sha256(seed.encode()).hexdigest())
        plain = AES.new(aes_key, AES.MODE_ECB).decrypt(binascii.a2b_hex(key_hex))
        k = binascii.b2a_hex(plain).decode() + "-" + n
    except Exception as e:  # noqa: BLE001
        return None, "decrypt-%s" % type(e).__name__
    q = {"h5vod.ver": "2.1.5", "k": k, "vvid": PPTV_APP["vvId"], "type": "mhpptv", "o": 0, "sv": "4.1.18"}
    return "http://%s/%s%s%s" % (host, path, extra, urlencode(q)), "ok"


B36 = "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ"


def iqiyi_qpid(room_b36):
    """base36 房间号 → qpid（按公开说明做二进制异或折叠）"""
    val = 0
    for i, ch in enumerate(room_b36):
        val += B36.index(ch) * (36 ** (len(room_b36) - i - 1))
    seed = int(binascii.hexlify("upiqgl".encode()), 16)  # 与站点同源的反向字面量
    a, n = format(val, "b"), format(seed, "b")
    a, n = a[-len(n):], n[-len(a):]
    return int("".join("0" if x == y else "1" for x, y in zip(a, n)), 2)


def iqiyi_probe(room_b36):
    qpid = iqiyi_qpid(room_b36)
    uid = "ba4fe551bd889d73f3d321d2fadc6130"
    ve = hashlib.md5(("%sfunction getTime() { [native code] }%s" % (qpid, uid)).encode()).hexdigest()
    q = {"lp": qpid, "src": "01014351010000000000", "ptid": "02037251010000000000", "uid": "",
         "rateVers": "H5_QIYI", "k_uid": uid, "qdx": "n", "qdv": 3, "dfp": "", "ve": ve,
         "v": 1, "k_err_retries": 0, "tm": int(time.time()), "k_ft4": 17179869185,
         "k_ft1": 141287244169216, "k_ft5": 1, "qd_v": 1, "qdy": "a", "qds": 0}
    return qpid, q, "需站点 JS 的 cmd5x 生成 vf（未实现，不伪造签名）"


if __name__ == "__main__":
    print("== PP体育 ==")
    for sid in ("184978",):
        print(sid, pptv_section(sid)[0], pptv_stream(sid))
    print("\n== 爱奇艺体育 ==")
    print(iqiyi_probe("gwbgbfbgc3")[0:2])
