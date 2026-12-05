#!/usr/bin/env python3
"""从 data/state.db 生成源收集报告（docs/recon-<date>.md）。"""
import json
import pathlib
import sqlite3
import sys
from collections import Counter
from datetime import datetime, timedelta, timezone

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
ROOT = pathlib.Path(__file__).resolve().parent.parent
TZ = timezone(timedelta(hours=8))
NOW = datetime.now(TZ)
c = sqlite3.connect(ROOT / "data/state.db")
q = lambda s, a=(): c.execute(s, a).fetchall()
one = lambda s, a=(): c.execute(s, a).fetchone()[0]
run_id, stats = q("select run_id, stats from run order by started_at desc limit 1")[0]
stats = json.loads(stats)
BT = chr(96)

tot = {
    "sources": one("select count(*) from source"),
    "catalog": one("select count(*) from source where not source_id like 'vod-%' and not source_id like 'cand-%'"),
    "vod": one("select count(*) from source where source_id like 'vod-%'"),
    "cand": one("select count(*) from source where source_id like 'cand-%'"),
    "entries": one("select count(*) from entry"),
    "streams": one("select count(*) from stream"),
    "domains": one("select count(*) from domain"),
}
tag_rows = q("select json_each.value t, count(*) n from stream, json_each(stream.tags) group by 1 order by 2 desc")
unknown = sum(n for t, n in tag_rows if t == "category/unknown")
type_rows = q("select type, count(*) from stream group by 1 order by 2 desc")
proto_rows = q("select protocol, count(*) from stream group by 1 order by 2 desc")
origin_rows = q("""select s.origin, st.type, count(distinct st.stream_key) from stream st
                   join stream_source ss on ss.stream_key=st.stream_key
                   join source s on s.source_id=ss.source_id group by 1,2 order by 3 desc""")
dom_rows = q("select domain, stream_count, source_count from domain order by stream_count desc limit 15")
per_src = q("""select f.source_id, s.type, s.origin, f.status, f.bytes, f.ttfb_ms,
                      (select count(*) from entry e where e.source_id=f.source_id and e.run_id=f.run_id)
               from fetch f join source s on s.source_id=f.source_id
               where f.run_id=? order by 1""", (run_id,))
contrib = dict(q("select source_id, count(*) from stream_source group by 1"))
vod_by_from = Counter()
for (note,) in q("select note from vod_site"):
    vod_by_from[(note or "?").replace("source=", "")] += 1
top5 = sum(n for _, n, _ in dom_rows[:5])
lines = []
A = lines.append
A("# CNStream · 源收集报告（%s）" % NOW.strftime("%Y-%m-%d"))
A("")
A("> 运行：%s%s%s · 出口：overseas（本机代理） · **只收中国内地 + 港澳台；本轮只收集，不做可用性探测**" % (BT, run_id, BT))
A("> 发现方式：GitHub 搜索 + 搜索引擎 + TVBox 配置索引；源清单见 catalog/sources.yaml")
A("> 产物：data/state.db、out/domains.json、out/streams.private.json；本文由 scripts/report.py 自动生成")
A("")
A("## 1. 总览")
A("")
A("| 指标 | 值 |")
A("|---|---|")
A("| 源记录（含派生） | %d（采集清单 %d / TVBox 发现清单 %d / VOD 接口 %d） |" % (tot["sources"], tot["catalog"], tot["cand"], tot["vod"]))
A("| 原始条目 | %d |" % tot["entries"])
A("| 去重流 | **%d** |" % tot["streams"])
A("| 域名 | %d |" % tot["domains"])
A("| VOD 接口（已入库） | %d |" % tot["vod"])
A("| 丢弃：组播/运营商路径 | %d |" % stats["dropped"].get("multicast-path", 0))
A("| 丢弃：私网/非法 | %d |" % stats["dropped"].get("private-or-invalid", 0))
A("| 官方域名采信（official_corroborated） | %d |" % one("select count(*) from stream where official_corroborated=1"))
A("| 丢弃：境外/非国内 | %d |" % stats["dropped"].get("overseas", 0))
A("| 丢弃：成人向接口 | %d |" % stats["dropped"].get("vod-adult", 0))
A("| 丢弃：非 maccms | %d |" % stats["dropped"].get("vod-not-maccms", 0))
A("")
A("## 2. 分类分布")
A("")
A("| 类型 | 去重流 |")
A("|---|---|")
for t, n in type_rows:
    A("| %s%s%s | %d |" % (BT, t, BT, n))
A("")
A("| 地区 scope | 去重流 |")
A("|---|---|")
for sc, n in q("select scope, count(*) from stream group by 1 order by 2 desc"):
    A("| %s%s%s | %d |" % (BT, sc, BT, n))
A("")
A("| 来源性质 × 类型 | 流数 |")
A("|---|---|")
for o, t, n in origin_rows:
    A("| %s / %s | %d |" % (o, t, n))
A("")
A("| 协议 | 流数 |")
A("|---|---|")
for p, n in proto_rows:
    A("| %s%s%s | %d |" % (BT, p, BT, n))
A("")
A("**标签覆盖率**：%d / %d 命中至少一个类别标签（未命中 %d，占 %.0f%%）" % (
    tot["streams"] - unknown, tot["streams"], unknown, 100.0 * unknown / max(1, tot["streams"])))
A("")
A("| 标签 | 流数 |")
A("|---|---|")
for t, n in tag_rows[:16]:
    A("| %s%s%s | %d |" % (BT, t, BT, n))
A("")
A("## 2.1 官方域名采信")
A("")
A("| 官方域名 | 采信地址 |")
A("|---|---|")
for d, n in q("select domain, count(*) from stream where official_corroborated=1 group by 1 order by 2 desc limit 12"):
    A("| %s%s%s | %d |" % (BT, d, BT, n))
A("")
A("## 3. 逐源明细")
A("")
A("| 源 | 类型 | 性质 | 状态 | 字节 | 条目 | 贡献流 |")
A("|---|---|---|---|---|---|---|")
for sid, typ, org, st, by, ms, ent in per_src:
    A("| %s%s%s | %s | %s | %s | %s | %d | %d |" % (BT, sid, BT, typ, org, st, ("%.0f KB" % (by / 1024)) if by else "-", ent, contrib.get(sid, 0)))
A("")
A("## 4. 域名集中度")
A("")
A("top 5 域名覆盖 %d / %d（%.0f%%）——域名健康表（7 天存疑 / 14 天失效）就是为这类集中度准备的。" % (
    top5, tot["streams"], 100.0 * top5 / max(1, tot["streams"])))
A("")
A("| 域名 | 流数 | 源数 |")
A("|---|---|---|")
for d, n, s in dom_rows:
    A("| %s%s%s | %d | %d |" % (BT, d, BT, n, s))
A("")
A("## 5. VOD 接口")
A("")
A("| 来源清单 | 入库接口 |")
A("|---|---|")
for k, n in vod_by_from.most_common():
    A("| %s%s%s | %d |" % (BT, k, BT, n))
A("")
A("只存接口元信息（vod_site.api_base）；成人向按 NSFW/成人/色情/福利/18+/emoji 过滤，非 maccms 路径拒收。")
A("")
A("## 6. 已知问题与下一步")
A("")
A("- **官方直连尚未盘点**：本轮 20 条清单全部是社区来源（p3），官方台官网入口属 C3。")
A("- **组播占比高**：ssili126/tv 的 zbchannel 14,093 条全是运营商 /rtp/239.x 路径，已按红线整源丢弃（条目层仍留档）。")
A("- **协议未知 %d 条**：无扩展名，需 HEAD/content-type 补判（C1）。" % sum(n for p, n in proto_rows if p == "unknown"))
A("- **标签未命中 %d 条（%.0f%%）**：缺台名词典，下一步接锚点映射（anchor 层）与 Guovin 2,770 条别名表。" % (
    unknown, 100.0 * unknown / max(1, tot["streams"])))
A("- **TVBox 发现的 %d 条清单**已在本轮采集；其中 7 条 404/502 已记录，下轮重试或移出。" % tot["cand"])
A("- **未做探测**：域名/流状态全为 active，无 domain_check；不宣称任何源「可用」。")
A("")
A("## 7. 复现")
A("")
A("~~~")
A("python scripts/collect.py         # 采集 20 个源 -> data/state.db + out/")
A("python scripts/discover_tvbox.py  # 从 TVBox 配置索引发现新接口 -> catalog/discovered.json")
A("python scripts/report.py          # 生成本报告")
A("python scripts/check_contracts.py # 契约自检")
A("~~~")
path = ROOT / "docs" / ("recon-%s.md" % NOW.strftime("%Y%m%d"))
path.write_text("\n".join(lines) + "\n", encoding="utf-8")
print(path)