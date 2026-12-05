#!/usr/bin/env python3
"""音乐点播平台适配器：搜索 / 歌单 / 下载地址。

已实测可用（2026-12-04）：
  - 网易云音乐：search + playlist + 外链下载（302 → 真实 mp3）
  - QQ 音乐：search + 歌单列表（下载需 vkey 签名，未实现）
  - 酷狗音乐：search（歌单接口 Access Deny；下载需签名，未实现）

不可用/未实现：酷我（需 kw_token+csrf）、咪咕（接口迁移）、千千（SPA）、汽水（需签名）。

用法：
  python scripts/music_platforms.py 搜索 周杰伦
  python scripts/music_platforms.py 歌单 netease
  python scripts/music_platforms.py 下载 33894312
  python scripts/music_platforms.py 验证          # 跑一遍写 catalog/music-verify.json
"""
import json
import os
import sys
import time
import pathlib

import httpx

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
NOW = lambda: time.strftime("%Y-%m-%dT%H:%M:%S+08:00")  # noqa: E731


def client(**kw):
    return httpx.Client(timeout=15, trust_env=True, follow_redirects=True,
                        headers={"User-Agent": UA}, **kw)


# ---------------- 网易云音乐 ----------------
def netease_search(kw, limit=10):
    with client() as c:
        j = c.get("https://music.163.com/api/search/get/web",
                  params={"s": kw, "type": 1, "offset": 0, "limit": limit},
                  headers={"Referer": "https://music.163.com/"}).json()
    songs = ((j.get("result") or {}).get("songs")) or []
    return [{"id": s.get("id"), "name": s.get("name"),
             "artists": ",".join(a.get("name", "") for a in (s.get("artists") or [])),
             "album": (s.get("album") or {}).get("name"),
             "duration_ms": s.get("duration")} for s in songs]


def netease_playlist(pid=3778678):
    with client() as c:
        j = c.get("https://music.163.com/api/v6/playlist/detail", params={"id": pid},
                  headers={"Referer": "https://music.163.com/"}).json()
    pl = j.get("playlist") or {}
    return {"id": pl.get("id"), "name": pl.get("name"), "track_count": pl.get("trackCount"),
            "cover": pl.get("coverImgUrl"), "tracks": [{"id": t.get("id"), "name": t.get("name")}
                                                       for t in (pl.get("tracks") or [])[:10]]}


def netease_download_url(song_id):
    """外链下载：302 → 真实 mp3。仅非 VIP/无版权争议的曲目可用，用 1KB Range 校验。"""
    with client() as c:
        r = c.get("https://music.163.com/song/media/outer/url", params={"id": song_id},
                  headers={"Referer": "https://music.163.com/"}, follow_redirects=False)
        loc = r.headers.get("location") or ""
        ct, got = "", 0
        if loc:
            r2 = c.get(loc, headers={"Range": "bytes=0-1023"})
            ct = r2.headers.get("content-type", "")
            got = len(r2.content)
    return {"id": song_id, "url": loc, "content_type": ct, "bytes": got,
            "ok": got > 0 and ct.startswith("audio/")}


# ---------------- QQ 音乐 ----------------
def qq_search(kw, limit=10):
    with client() as c:
        j = c.get("https://c.y.qq.com/soso/fcgi-bin/client_search_cp",
                  params={"w": kw, "format": "json", "n": limit, "p": 1},
                  headers={"Referer": "https://y.qq.com/"}).json()
    songs = ((j.get("data") or {}).get("song") or {}).get("list") or []
    return [{"id": s.get("songmid"), "name": s.get("songname"),
             "artists": ",".join(a.get("name", "") for a in (s.get("singer") or [])),
             "album": s.get("albumname"), "duration_s": s.get("interval")} for s in songs]


def qq_playlists(category_id=10000000, limit=10):
    with client() as c:
        j = c.get("https://c.y.qq.com/splcloud/fcgi-bin/fcg_get_diss_by_tag.fcg",
                  params={"picmid": 1, "rnd": 0.1, "g_tk": 5381, "loginUin": 0, "hostUin": 0,
                          "format": "json", "inCharset": "utf8", "outCharset": "utf-8",
                          "notice": 0, "platform": "yqq", "needNewCode": 0,
                          "categoryId": category_id, "sortId": 5, "sin": 0, "ein": limit},
                  headers={"Referer": "https://y.qq.com/"}).json()
    lists = ((j.get("data") or {}).get("list")) or []
    return [{"id": x.get("dissid"), "name": x.get("dissname"), "listen": x.get("listennum"),
             "creator": (x.get("creator") or {}).get("name")} for x in lists]


# ---------------- 酷狗音乐 ----------------
def kugou_search(kw, limit=10):
    with client() as c:
        j = c.get("http://mobilecdn.kugou.com/api/v3/search/song",
                  params={"format": "json", "keyword": kw, "page": 1, "pagesize": limit}).json()
    info = ((j.get("data") or {}).get("info")) or []
    return [{"id": s.get("hash"), "name": s.get("songname"),
             "artists": s.get("singername"), "album": s.get("album_name"),
             "duration_s": s.get("duration")} for s in info]


PLATFORMS = {
    "netease": {"name": "网易云音乐", "search": netease_search, "playlist": netease_playlist,
                "download": netease_download_url, "download_probe": 5257138,
                "status": "verified"},
    "qq": {"name": "QQ 音乐", "search": qq_search, "playlist": qq_playlists,
           "download": None, "status": "verified-search-playlist"},
    "kugou": {"name": "酷狗音乐", "search": kugou_search, "playlist": None,
              "download": None, "status": "verified-search"},
}


def search_all(kw, limit=8):
    out = {}
    for pid, p in PLATFORMS.items():
        try:
            out[pid] = p["search"](kw, limit)
        except Exception as exc:  # noqa: BLE001
            out[pid] = {"error": type(exc).__name__}
    return out


def verify():
    """跑一遍真实调用，写 catalog/music-verify.json（规则1：记录最后可用时间）"""
    res = {"schema": "cnstream/music-verify/v1", "checkedAt": NOW(), "platforms": {}}
    for pid, p in PLATFORMS.items():
        row = {"name": p["name"], "status": p["status"], "search_ok": False,
               "playlist_ok": False, "download_ok": False, "samples": 0, "error": None}
        songs = []
        for attempt in range(3):
            try:
                songs = p["search"]("周杰伦", 5)
                break
            except Exception as exc:  # noqa: BLE001
                row["error"] = "search:" + type(exc).__name__
                time.sleep(1 + attempt * 2)
        row["search_ok"] = bool(songs)
        row["samples"] = len(songs)
        row["sample"] = songs[0] if songs else None
        if p.get("playlist"):
            try:
                pl = p["playlist"]()
                row["playlist_ok"] = bool(pl)
            except Exception as exc:  # noqa: BLE001
                row["error"] = (row["error"] or "") + " playlist:" + type(exc).__name__
        if p.get("download"):
            probe_id = p.get("download_probe") or (row["sample"] or {}).get("id")
            try:
                d = p["download"](probe_id)
                row["download_ok"] = d["ok"]
                row["download_probe_id"] = probe_id
            except Exception as exc:  # noqa: BLE001
                row["error"] = (row["error"] or "") + " download:" + type(exc).__name__
        res["platforms"][pid] = row
        print("%-8s %-14s 搜索=%-5s 歌单=%-5s 下载=%-5s 样本=%d %s" % (
            pid, p["name"], row["search_ok"], row["playlist_ok"], row["download_ok"],
            row["samples"], row["error"] or ""))
    out = ROOT / "catalog/music-verify.json"
    out.write_text(json.dumps(res, ensure_ascii=False, indent=1), encoding="utf-8")
    print("\n写出", out.name)
    return res


if __name__ == "__main__":
    argv = sys.argv[1:]
    if not argv or argv[0] == "验证":
        verify()
    elif argv[0] == "搜索" and len(argv) > 1:
        for pid, songs in search_all(argv[1]).items():
            print("\n##", PLATFORMS[pid]["name"])
            for s in (songs if isinstance(songs, list) else [songs])[:5]:
                print("   ", s)
    elif argv[0] == "歌单":
        pid = argv[1] if len(argv) > 1 else "netease"
        print(json.dumps(PLATFORMS[pid]["playlist"](), ensure_ascii=False, indent=1))
    elif argv[0] == "下载" and len(argv) > 1:
        print(json.dumps(netease_download_url(argv[1]), ensure_ascii=False))
    else:
        print(__doc__)
