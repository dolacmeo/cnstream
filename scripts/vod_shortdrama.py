#!/usr/bin/env python3
"""短剧元数据采集（只取元数据，不取播放地址）。

已接通的站源（2026-12-04 实测，均无需登录/签名）：
  - 抖音短剧榜  api.amemv.com/aweme/v1/series/billboard/
  - 快手短剧榜  api.e.kuaishou.com/rest/miniSeries/wd/hotRank/queryListNew
  - 爱奇艺成品频道 pcw-api.iqiyi.com/search/recommend/list（长剧，另见 vod_scan_mainstream.py）

产出：catalog/vod-shortdrama-streams.json（元数据 + 筛选结论）
"""
import json
import os
import sys
import time
import pathlib

import httpx

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))
from vod_filter import decide  # noqa: E402

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Linux; Android 13) AppleWebKit/537.36 Chrome/124 Mobile Safari/537.36"
cli = httpx.Client(timeout=15, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})
NOW = time.strftime("%Y-%m-%dT%H:%M:%S+08:00")

DY_BOARDS = {1: "热播", 2: "漫剧", 3: "新剧", 4: "互动", 8: "必看"}
KS_BOARDS = {0: "推荐", 10: "热播", 1: "漫剧", 2: "必看", 11: "星芒", 9: "穿越",
             8: "古风", 7: "脑洞", 6: "家庭", 4: "甜宠", 3: "逆袭", 5: "都市"}


def douyin_board(bt, sub=1, offset=0, count=20):
    j = cli.get("https://api.amemv.com/aweme/v1/series/billboard/",
                params={"billboard_type": bt, "sub_billboard_type": sub,
                        "use_new_billboard": 1, "offset": offset, "count": count}).json()
    return j.get("series_infos") or []


def kuaishou_rank(cid, count=50):
    j = cli.get("https://api.e.kuaishou.com/rest/miniSeries/wd/hotRank/queryListNew",
                params={"classifyId": cid, "sourceType": 0, "count": count}).json()
    d = j.get("data") or {}
    return ((d.get("tabHotListDetail") or {}).get("content")) or []


def norm_douyin(s, board):
    st = s.get("stats") or {}
    return {
        "platform": "douyin",
        "series_id": str(s.get("series_id") or ""),
        "name": s.get("series_name") or "",
        "episodes": st.get("total_episode"),
        "play_count": st.get("play_vv"),
        "desc": (s.get("desc") or "")[:120],
        "board": board,
        "category_tag": "category/short-drama",
        "source": "api.amemv.com/aweme/v1/series/billboard/",
    }


def norm_kuaishou(x, board):
    label = ""
    labs = x.get("computeLabelList") or []
    if labs and isinstance(labs[0], dict):
        label = labs[0].get("desc") or ""
    ep = x.get("episodeDesc") or ""
    try:
        episodes = int("".join(ch for ch in ep if ch.isdigit())[:4] or 0) or None
    except ValueError:
        episodes = None
    return {
        "platform": "kuaishou",
        "series_id": str(x.get("courseId") or ""),
        "name": x.get("courseName") or "",
        "episodes": episodes,
        "play_count": x.get("score"),
        "play_label": label or x.get("scoreStr"),
        "desc": (x.get("desc") or "")[:120],
        "board": board,
        "category_tag": "category/short-drama",
        "source": "api.e.kuaishou.com/rest/miniSeries/wd/hotRank/queryListNew",
    }


def main():
    rows, stats = [], {"douyin": 0, "kuaishou": 0, "kept": 0, "dropped": 0}
    print("== 抖音短剧榜 ==")
    for bt, bname in DY_BOARDS.items():
        try:
            items = douyin_board(bt)
        except Exception as exc:  # noqa: BLE001
            print("  %-4s ERR %s" % (bname, type(exc).__name__))
            continue
        for s in items:
            rec = norm_douyin(s, bname)
            rows.append(rec)
            stats["douyin"] += 1
        print("  %-4s %2d 条" % (bname, len(items)))
    print("== 快手短剧榜 ==")
    for cid, bname in KS_BOARDS.items():
        try:
            items = kuaishou_rank(cid)
        except Exception as exc:  # noqa: BLE001
            print("  %-4s ERR %s" % (bname, type(exc).__name__))
            continue
        for x in items:
            rows.append(norm_kuaishou(x, bname))
            stats["kuaishou"] += 1
        print("  %-4s %2d 条" % (bname, len(items)))

    # 去重（同平台 series_id）+ 筛选
    seen, kept, dropped = set(), [], []
    for rec in rows:
        key = (rec["platform"], rec["series_id"], rec["name"])
        if key in seen or not rec["name"]:
            continue
        seen.add(key)
        d = decide(rec, rec["platform"])
        rec["filter"] = {"keep": d["keep"], "reasons": d["reasons"], "tags": d["tags"]}
        (kept if d["keep"] else dropped).append(rec)
    stats["kept"], stats["dropped"] = len(kept), len(dropped)
    print("\n合计 %d 条 → 保留 %d / 丢弃 %d" % (len(kept) + len(dropped), len(kept), len(dropped)))
    if dropped:
        reasons = {}
        for r in dropped:
            for why in r["filter"]["reasons"]:
                reasons[why] = reasons.get(why, 0) + 1
        print("丢弃原因:", reasons)

    doc = {
        "schema": "cnstream/vod-shortdrama-streams/v1",
        "generatedAt": NOW,
        "note": "短剧元数据（抖音榜/快手榜）。只存名称/集数/简介等元数据，不含任何播放地址。",
        "stats": stats,
        "series": kept,
    }
    out = ROOT / "catalog/vod-shortdrama-streams.json"
    out.write_text(json.dumps(doc, ensure_ascii=False, indent=1), encoding="utf-8")
    print("写出", out, out.stat().st_size, "B")


if __name__ == "__main__":
    main()
