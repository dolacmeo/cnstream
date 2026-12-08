#!/usr/bin/env python3
"""把 cnrtinfos 锚点与各补充表合并成一张《频道总表》Excel。

输出列（按 id 升序）：
    id / 归属地 / 频道名称 / 是否在总局认证 / 源数量 / 源列表（一个一行）
    / 是否有频道标志 / 频道标志地址 / 台号 / 来源

规则见 docs/channel-alignment.md。

用法：
    python scripts/build_channel_table.py
    python scripts/build_channel_table.py --out out/频道总表.xlsx
"""
import argparse
import collections
import csv
import json
import os
import re
import sqlite3
import sys
from pathlib import Path

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except (AttributeError, ValueError):
    pass

ROOT = Path(__file__).resolve().parent.parent
SUPP = ROOT / "out" / "cnrtinfos-supplement"
# cnrtinfos 2026-12 起锚点迁到 data/channels/channels.json（config/anchor 已废弃）
ANCHOR = Path(r"C:\Projects\cnrtinfos") / "data" / "channels" / "channels.json"
CNRTINFOS = Path(r"C:\Projects\cnrtinfos")

# 补充表 -> 是否在总局认证
# 2026-12 起，补充表已全部并入 cnrtinfos 锚点（见 out/cnrtinfos-supplement/archive-merged/），
# 不再参与总表构建，否则会与锚点重复。总表 = 锚点 + 本项目特有的非广播内容。
TABLES = [
    ("other-channels.tsv", "不适用", "其他"),
]


CATEGORY_OF = {}  # 来源标签 -> 并入分类


def category_of(tag: str) -> str:
    return CATEGORY_OF.get(tag, "—")


_STRUCT = ("广播电台", "电视台", "广播频道", "频道", "广播", "之声", "频率", "电台", "台")
_NOISE = ("超高清", "高清", "标清", "普清", "超清", "uhd", "hd")


def norm(name: str) -> str:
    """频道名归一化：去质量后缀与结构词，只留地名 + 类型词，用于跨库对齐。"""
    s = name
    for w in _NOISE:
        s = s.replace(w, "").replace(w.upper(), "")
    s = s.replace(" ", "").replace("｜", "").replace("|", "").replace("·", "")
    changed = True
    while changed:
        changed = False
        for w in _STRUCT:
            if s.endswith(w) and len(s) > len(w):
                s = s[:-len(w)]
                changed = True
                break
    return s.lower()


def load_sources(db: Path):
    """频道名 -> (源集合, 流集合, 台标列表)。取电视那一次 run。"""
    con = sqlite3.connect("file:%s?mode=ro" % str(db).replace("\\", "/"), uri=True)
    # 电视与广播是两个独立运行，源要合并统计，否则广播频道会被算成 0 源。
    runs = [r[0] for r in con.execute(
        "SELECT run_id FROM entry GROUP BY run_id ORDER BY COUNT(*) DESC LIMIT 2")]
    src, sk, lg = collections.defaultdict(set), collections.defaultdict(set), collections.defaultdict(list)
    for run in runs:
        for nm, sid, key, ex in con.execute(
                "SELECT e.name, e.source_id, e.stream_key, e.extinf FROM entry e WHERE e.run_id=?", (run,)):
            k = nm.strip()
            if not k:
                continue
            src[k].add(sid)
            if key:
                sk[k].add(key)
            if ex:
                m = re.search(r'tvg-logo="([^"]+)"', ex)
                if m and m.group(1).strip() not in lg[k]:
                    lg[k].append(m.group(1).strip())
    return src, sk, lg, runs


def main() -> int:
    ap = argparse.ArgumentParser(description="生成频道总表 Excel")
    ap.add_argument("--db", type=Path, default=ROOT / "data" / "state.db")
    ap.add_argument("--out", type=Path, default=ROOT / "out" / "频道总表.xlsx")
    args = ap.parse_args()

    from openpyxl import Workbook
    from openpyxl.styles import Font, PatternFill, Alignment, Border, Side
    from openpyxl.utils import get_column_letter

    _a = json.loads(ANCHOR.read_text(encoding="utf-8"))
    anchor = {"channels": _a["channels"] if isinstance(_a, dict) else _a}
    src, sk, lg, run = load_sources(args.db)

    # 未认证频道并入已认证频道后，它的直播源要算到目标头上（docs/channel-alignment.md §6）。
    into = {}
    merge_map = SUPP / "merge-into-anchor.tsv"
    if merge_map.is_file():
        for x in csv.DictReader(merge_map.open(encoding="utf-8"), delimiter="\t"):
            into.setdefault(x["并入id"], []).append(x["频道名"])
        print("并入映射 %d 条" % sum(len(v) for v in into.values()))
    have_png = {f[:-4] for f in os.listdir(CNRTINFOS / "images" / "channels" / "x256") if f.endswith(".png")}
    print("数据源 run=%s，源索引 %d 个频道名" % (",".join(run if isinstance(run, list) else [run]), len(src)))

    # 归一化索引：源清单里没写「频道」后缀时也能对上
    src_n, sk_n, lg_n = {}, {}, {}
    for k in src:
        nk = norm(k)
        if nk:
            src_n.setdefault(nk, set()).update(src[k])
            sk_n.setdefault(nk, set()).update(sk.get(k, set()))

    def mk(id_, place, name, cert, names, media, num, tag):
        s, keys, logos = set(), set(), []
        for n in names:
            s |= src.get(n, set())
            keys |= sk.get(n, set())
            logos += [u for u in lg.get(n, []) if u not in logos]
            nk = norm(n)
            if nk:
                s |= src_n.get(nk, set())
                keys |= sk_n.get(nk, set())
        logo = ("本地 x256/%s.png" % num) if (tag == "cnrtinfos" and num in have_png) else (logos[0] if logos else "")
        return {
            "id": id_, "归属地": place, "频道名称": name, "是否总局认证": cert,
            "并入状态": "已在 cnrtinfos" if tag == "cnrtinfos" else "待并入",
            "并入分类": "—" if tag == "cnrtinfos" else category_of(tag),
            "源数量": len(s), "流数量": len(keys), "源列表": "\n".join(sorted(s)),
            "是否有频道标志": "是" if logo else "否", "频道标志": logo,
            "台号": num, "来源": tag, "媒体": media,
        }

    rows = []
    for c in anchor["channels"]:
        names = [c["name"]] + list(c.get("aliases") or []) + into.get(c["id"], [])
        rows.append(mk(c["id"], c["region"].get("province", "") or "中央", c["name"], "是",
                       names, c["mediaType"], c["number"], "cnrtinfos"))

    for fn, cert, cat in TABLES:
        CATEGORY_OF["补充:" + fn] = cat
        p = SUPP / fn
        if not p.is_file():
            continue
        for x in csv.DictReader(p.open(encoding="utf-8"), delimiter="\t"):
            nm, old = x["频道名"], x.get("原名", "")
            extra = into.get(x.get("提议id", ""), [])
            place = x.get("县区") or x.get("地市") or x.get("省") or ""
            prov = x.get("省") or ""
            if fn == "paid-channels.tsv" and not prov:
                place = "全国（付费轮播）"
            if fn == "hmt-channels.tsv" and not prov:
                place = "港澳台"
            loc = (prov + "·" + place) if prov and prov != place else place
            # 地市 / 省级表带「总局」列：机构持牌 ≠ 该频道在名录里，两者要分开写
            label = x.get("总局") or cert
            media = "radio" if fn.startswith("radio-") else "tv"
            rows.append(mk(x.get("提议id") or ("other:" + nm), loc, nm, label,
                           [n for n in (nm, old) if n] + extra, media, x.get("台号", ""), "补充:" + fn))

    rows.sort(key=lambda r: (r["id"], r["来源"]))

    wb = Workbook()
    ws = wb.active
    ws.title = "频道总表"
    head = ["id", "归属地", "频道名称", "是否在总局认证", "并入状态", "并入分类",
            "源数量", "去重流数", "源列表（一个一行）", "是否有频道标志", "频道标志地址", "台号", "来源"]
    ws.append(head)
    hf = PatternFill("solid", fgColor="2F5597")
    hfont = Font(bold=True, color="FFFFFF")
    thin = Side(style="thin", color="D9D9D9")
    bd = Border(left=thin, right=thin, top=thin, bottom=thin)
    for i in range(1, len(head) + 1):
        c = ws.cell(row=1, column=i)
        c.fill, c.font = hf, hfont
        c.alignment = Alignment(horizontal="center", vertical="center", wrap_text=True)
        c.border = bd
    green = PatternFill("solid", fgColor="E2EFDA")
    red = PatternFill("solid", fgColor="FCE4E4")
    yellow = PatternFill("solid", fgColor="FFF2CC")
    for r in rows:
        ws.append([r["id"], r["归属地"], r["频道名称"], r["是否总局认证"], r["并入状态"], r["并入分类"],
                   r["源数量"], r["流数量"], r["源列表"], r["是否有频道标志"], r["频道标志"], r["台号"], r["来源"]])
        i = ws.max_row
        for col in range(1, len(head) + 1):
            c = ws.cell(row=i, column=col)
            c.border = bd
            c.alignment = Alignment(vertical="top", wrap_text=(col == 9))
        if r["来源"] != "cnrtinfos":
            for col in (1, 2, 3):
                ws.cell(row=i, column=col).fill = yellow
        ws.cell(row=i, column=4).fill = green if r["是否总局认证"] in ("是", "机构持牌") else red
        ws.cell(row=i, column=5).fill = green if r["并入状态"] == "已在 cnrtinfos" else yellow
        ws.cell(row=i, column=10).fill = green if r["是否有频道标志"] == "是" else red
    for i, w in enumerate([22, 18, 32, 14, 16, 10, 8, 9, 44, 14, 50, 14, 30], 1):
        ws.column_dimensions[get_column_letter(i)].width = w
    ws.freeze_panes = "A2"
    ws.auto_filter.ref = "A1:M%d" % ws.max_row

    ws2 = wb.create_sheet("统计")
    ws2.append(["指标", "数值"])
    ws2.append(["频道总数", len(rows)])
    ws2.append(["cnrtinfos 原有", sum(1 for r in rows if r["来源"] == "cnrtinfos")])
    ws2.append(["本次补充", sum(1 for r in rows if r["来源"] != "cnrtinfos")])
    ws2.append(["频道本身在总局名录", sum(1 for r in rows if r["是否总局认证"] == "是")])
    ws2.append(["所属机构持牌（频道未单列）", sum(1 for r in rows if r["是否总局认证"] == "机构持牌")])
    ws2.append(["总局名录无（区县）", sum(1 for r in rows if r["是否总局认证"] == "名录无")])
    ws2.append(["不适用（付费 / 港澳台）", sum(1 for r in rows if r["是否总局认证"] == "不适用")])
    ws2.append(["有采集到源", sum(1 for r in rows if r["源数量"] > 0)])
    ws2.append(["有频道标志", sum(1 for r in rows if r["是否有频道标志"] == "是")])
    ws2.append([])
    ws2.append(["并入状态", "条数"])
    for k, v in collections.Counter(r["并入状态"] for r in rows).most_common():
        ws2.append([k, v])
    ws2.append([])
    ws2.append(["待并入分类", "条数"])
    for k, v in collections.Counter(r["并入分类"] for r in rows if r["并入状态"] != "已在 cnrtinfos").most_common():
        ws2.append([k, v])
    ws2.append([])
    ws2.append(["电视频道", sum(1 for r in rows if r["媒体"] == "tv")])
    ws2.append(["广播频道", sum(1 for r in rows if r["媒体"] == "radio")])
    ws2.append([])
    ws2.append(["补充来源", "条数"])
    for k, v in collections.Counter(r["来源"] for r in rows if r["来源"] != "cnrtinfos").most_common():
        ws2.append([k, v])
    for col in (1, 2):
        c = ws2.cell(row=1, column=col)
        c.fill, c.font = hf, hfont
    ws2.column_dimensions["A"].width = 34
    ws2.column_dimensions["B"].width = 12

    args.out.parent.mkdir(parents=True, exist_ok=True)
    wb.save(args.out)

    names = collections.Counter(r["频道名称"] for r in rows)
    ids = collections.Counter(r["id"] for r in rows)
    nums = collections.Counter(r["台号"] for r in rows if r["台号"])
    print("写出 %s（%d 行）" % (args.out, len(rows)))
    print("  同一名称多 id: %d ；id 重复: %d ；台号重复: %d" % (
        sum(1 for v in names.values() if v > 1), sum(1 for v in ids.values() if v > 1),
        sum(1 for v in nums.values() if v > 1)))
    print("  有源 %d ；有台标 %d" % (sum(1 for r in rows if r["源数量"] > 0),
                                   sum(1 for r in rows if r["是否有频道标志"] == "是")))
    return 0


if __name__ == "__main__":
    sys.exit(main())
