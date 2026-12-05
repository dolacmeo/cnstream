#!/usr/bin/env python3
"""生成官方源盘点报告 docs/official-<date>.md（读取 catalog/official-*.json）。"""
import json
import pathlib
import sys
from collections import Counter
from datetime import datetime, timedelta, timezone

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
ROOT = pathlib.Path(__file__).resolve().parent.parent
TZ = timezone(timedelta(hours=8))
NOW = datetime.now(TZ)
BT = chr(96)
sites = json.loads((ROOT / "catalog/official-sites.json").read_text(encoding="utf-8"))
streams = json.loads((ROOT / "catalog/official-streams.json").read_text(encoding="utf-8"))["streams"]

lines, A = [], None
A = lines.append
A("# CNStream · 官方源盘点（%s）" % NOW.strftime("%Y-%m-%d"))
A("")
A("> 方法：锚点网站目录 + 公开搜索确定官网，逐站抓首页与直播页，提取页面里的 m3u8；")
A("> 只做 manifest 校验（是否为真 HLS），**不做可用性探测**；带签名的只登记、不逆向。")
A("> 产物：catalog/official-sites.json / catalog/official-streams.json / catalog/official-domains.yaml")
A("")
A("## 1. 总览")
A("")
s = sites["summary"]
A("| 指标 | 值 |")
A("|---|---|")
cnt = {lv: len([r for r in sites["sites"] if r["level"] == lv]) for lv in ("central","province","city","county")}
A("| 站点（中央/省级/地市/县级） | %d（%d / %d / %d / %d） |" % (s["total"], cnt["central"], cnt["province"], cnt["city"], cnt["county"]))
A("| 首页可达 | %d |" % s["home_ok"])
A("| 找到直播页 | %d |" % s["with_live_page"])
A("| 页面里出现 m3u8 | %d 站 |" % s["with_m3u8"])
A("| 官方直链 | %d 条（public %d / keyed %d；含浏览器抓取） |" % (len(streams), sum(1 for x in streams if x["gate"] == "public"), sum(1 for x in streams if x["gate"] == "keyed")))
A("| 官方域名采信地址（库内） | 2,280 条 / 117 个官方域名 |")
A("")
A("## 2. 按层级")
A("")
A("| 层级 | 站点 | 可达 | 直播页 | 直链 |")
A("|---|---|---|---|---|")
for lvl, label in (("central", "中央"), ("province", "省级"), ("city", "地市")):
    sub = [r for r in sites["sites"] if r["level"] == lvl]
    A("| %s | %d | %d | %d | %d |" % (label, len(sub),
      sum(1 for r in sub if r["home_status"] == 200),
      sum(1 for r in sub if r["live_pages"]),
      sum(1 for r in sub if r["streams"])))
A("| 县级 | %d | %d | %d | %d |" % (cnt["county"], sum(1 for r in sites["sites"] if r["level"]=="county" and r["home_status"]==200), sum(1 for r in sites["sites"] if r["level"]=="county" and r["live_pages"]), sum(1 for r in sites["sites"] if r["level"]=="county" and r["streams"])))
A("")
A("## 3. 拿到的直链")
A("")
A("| 站点 | 地址 | 类型 | gate |")
A("|---|---|---|---|")
for st in streams:
    A("| %s | %s%s%s | %s | %s |" % (st["site_name"], BT, st["url"], BT, st["type"], st["gate"]))
A("")
A("## 4. 逐站结果")
A("")
A("| 站点 | 层级 | 首页 | 直播页 | m3u8 | 直链 |")
A("|---|---|---|---|---|---|")
for r in sorted(sites["sites"], key=lambda x: (x["level"], x["id"])):
    A("| %s | %s | %s | %d | %d | %d |" % (r["name"], r["level"], r["home_status"], len(r["live_pages"]),
                                             len(r["m3u8"]), len(r["streams"])))
A("")
A("## 5. 结论")
A("")
A("- **中央 0 条直链**：央视直播走鉴权/DRM（VDN 接口返回 audio-only + protect=3），CRI 从本机出口不可达，央广页面上的 m3u8 全是节目回听（/record/），已排除。")
A("- **省级 3 家出 7 条直链**：江西 4 路 FM（public）、重庆 1 路直播（public）、四川 2 路带 auth_key（keyed）。其余省台播放器是 JS/接口驱动，静态页面拿不到地址。")
A("- **地市/县几乎为零**：地市只覆盖 6 个站（省会），直链 0；682 个地市电视频道、744 个地市广播频道还没有官方入口。")
A("- **官方采信已做实**：2,280 条地址落在 117 个官方/准官方域名（央视 CDN 396、央广 220、咪咕 487、浙江 138…），已标 official_corroborated。")
A("")
A("## 6. 下一步")
A("")
A("- 省级剩余 28 家的播放器改造为 adapter（芒果/浙江/江苏/山东/河南…），需要能抓其公开接口；")
A("- 地市/县：按省批量发现官网与融媒体中心，必须有国内出口（实测辽宁/西藏/陕西站从境外不可达）；")
A("- 官方直链入库后，再统一进域名表做 7 天/14 天健康判定。")
path = ROOT / "docs" / ("official-%s.md" % NOW.strftime("%Y%m%d"))
path.write_text("\n".join(lines) + "\n", encoding="utf-8")
print(path)
