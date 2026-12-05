#!/usr/bin/env python3
"""把直播平台（网站级，不是频道级）登记进 source 表。

口径：一个平台 = 一条 source 记录（type=live），只存站点入口与算法说明，不存任何频道流；
enabled=0 表示不作为「清单类源」去抓取（平台是接口型，靠 scripts/live_platforms.py 现取）。
"""
import sqlite3
import sys
import time
import pathlib

import yaml

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
ROOT = pathlib.Path(__file__).resolve().parent.parent
DOC = yaml.safe_load((ROOT / "catalog/live-platforms.yaml").read_text(encoding="utf-8"))
NOW = time.strftime("%Y-%m-%dT%H:%M:%S+08:00")

SITE = {
    "bilibili": "https://live.bilibili.com/", "huya": "https://www.huya.com/",
    "douyu": "https://www.douyu.com/", "acfun": "https://live.acfun.cn/",
    "kuaishou": "https://live.kuaishou.com/", "cc": "https://cc.163.com/",
    "yy": "https://www.yy.com/", "laifeng": "https://www.laifeng.com/",
    "inke": "https://www.inke.cn/", "douyin": "https://live.douyin.com/",
    "kugou": "https://fanxing.kugou.com/", "showself": "https://www.showself.com/",
    "migu": "https://www.miguvideo.com/",
}

conn = sqlite3.connect(ROOT / "data/state.db")
n = 0
for p in DOC.get("platforms", []):
    sid = "live-" + p["id"]
    note = "平台接口：enumerate=%s；resolve=%s；signing=%s；实测 %s" % (
        (p.get("enumerate") or "-")[:120], (p.get("resolve") or "-")[:160],
        (p.get("signing") or "-")[:120], p.get("status"))
    conn.execute(
        "INSERT INTO source(source_id,name,url,type,kind,origin,priority,license,robots,enabled,"
        "scope_hint,expect_format,added_at,last_status,note) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) "
        "ON CONFLICT(source_id) DO UPDATE SET name=excluded.name,url=excluded.url,note=excluded.note,"
        "last_status=excluded.last_status",
        (sid, p.get("name") or p["id"], SITE.get(p["id"], "https://example.invalid/"), "live", "json",
         "commercial", "p2", "unknown", "respect", 0, "cn", "api", NOW, p.get("status"), note))
    n += 1
conn.commit()
print("registered live sources:", n)
print("live in db:", conn.execute("select count(*) from source where type='live'").fetchone()[0])
