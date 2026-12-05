#!/usr/bin/env python3
"""项目规则 1/2 的落地迁移：源与流都要有「录入时间 + 最后可用时间」，并保证来源可回溯。

- source:        added_at（录入时间） + last_ok_at（最后可用时间）
- stream:        first_seen（录入） + last_ok_at（最后可用时间）
- stream_source: first_seen/last_seen + last_ok_at
- vod_site:      checked_at + last_ok_at
幂等：列已存在则跳过；回填只填空值。
"""
import sqlite3
import sys
import time
import pathlib

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
ROOT = pathlib.Path(__file__).resolve().parent.parent
DB = ROOT / "data/state.db"
NOW = time.strftime("%Y-%m-%dT%H:%M:%S+08:00")

conn = sqlite3.connect(DB)

def cols(t):
    return {r[1] for r in conn.execute("PRAGMA table_info(%s)" % t)}

add = [
    ("source", "last_ok_at", "TEXT"),
    ("stream", "last_ok_at", "TEXT"),
    ("stream_source", "last_ok_at", "TEXT"),
    ("vod_site", "last_ok_at", "TEXT"),
]
for table, col, typ in add:
    if col not in cols(table):
        conn.execute("ALTER TABLE %s ADD COLUMN %s %s" % (table, col, typ))
        print("added %s.%s" % (table, col))

# 回填：source 的「最后可用」= 最近一次拉取成功的时间
conn.execute("UPDATE source SET last_ok_at = last_fetch_at "
             "WHERE last_ok_at IS NULL AND last_status = 'ok' AND last_fetch_at IS NOT NULL")
# stream / stream_source 的「最后可用」先取最近一次采集到的时点（可用性探测上线后会被覆盖）
conn.execute("UPDATE stream SET last_ok_at = last_seen WHERE last_ok_at IS NULL")
conn.execute("UPDATE stream_source SET last_ok_at = last_seen WHERE last_ok_at IS NULL")
conn.execute("UPDATE vod_site SET last_ok_at = COALESCE(checked_at, last_update) WHERE last_ok_at IS NULL")
conn.commit()

q = lambda s: conn.execute(s).fetchone()[0]
print("source     total=%d  last_ok_at=%d" % (q("select count(*) from source"),
                                              q("select count(*) from source where last_ok_at is not null")))
print("stream     total=%d  last_ok_at=%d" % (q("select count(*) from stream"),
                                              q("select count(*) from stream where last_ok_at is not null")))
print("stream_src total=%d  last_ok_at=%d" % (q("select count(*) from stream_source"),
                                              q("select count(*) from stream_source where last_ok_at is not null")))
print("vod_site   total=%d  last_ok_at=%d" % (q("select count(*) from vod_site"),
                                              q("select count(*) from vod_site where last_ok_at is not null")))
print("来源可回溯：entry.source_id 非空=%d / %d；stream_source.source_id 非空=%d / %d" % (
    q("select count(*) from entry where source_id is not null"), q("select count(*) from entry"),
    q("select count(*) from stream_source where source_id is not null"), q("select count(*) from stream_source")))
