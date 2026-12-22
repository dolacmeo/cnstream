
#!/usr/bin/env python3
"""导出 v0.3.0 分组播放列表（电视 / 广播各一份 M3U）。

与 scripts/export_playlists.py 的区别：
  * 不再「每频道挑一条最佳流」，而是导出库里全部源
  * tvg-id 用 cnrtinfos 的**数字台号**（anchor.number），不是字符串 id
  * 分组按 中央 / 省台 / 地方 / 影视(广播为伴音) / 其他
  * tvg-logo 匹配 cnrtinfos 公开台标资源：优先 refs.logoSource，
    其次 dist/logos-{tv,radio}.json 里登记的 x256 图（公开仓库 raw 地址）
  * 广播里映射到**电视**锚点的流（电视伴音）归入「伴音」分组

用法：
    python scripts/export_playlists_v030.py
    python scripts/export_playlists_v030.py --out out --version 0.3.0
"""
import argparse
import collections
import datetime
import json
import sqlite3
import sys
from pathlib import Path

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except (AttributeError, ValueError):
    pass

ROOT = Path(__file__).resolve().parent.parent
CNRTINFOS = Path(r"C:\Projects\cnrtinfos")
CNRTINFOS_RAW = "https://raw.githubusercontent.com/dolacmeo/cnrtinfos/main/"

GROUP_ORDER_TV = ["中央", "省台", "地方", "影视", "其他"]
GROUP_ORDER_RADIO = ["中央", "省台", "地方", "伴音", "其他"]


def load_json(path, default=None):
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except Exception:
        return default


def build_logo_index(media):
    """number -> 公开台标地址"""
    idx = {}
    doc = load_json(CNRTINFOS / "dist" / ("logos-%s.json" % media), {}) or {}
    for number, entry in (doc.get("logos") or {}).items():
        x256 = (entry or {}).get("x256")
        if x256:
            idx[number] = CNRTINFOS_RAW + x256.lstrip("/")
    return idx


def main() -> int:
    ap = argparse.ArgumentParser(description="导出 v0.3.0 分组播放列表")
    ap.add_argument("--db", type=Path, default=ROOT / "data" / "state.db")
    ap.add_argument("--anchor", type=Path, default=ROOT / "config" / "anchor" / "cnrtinfos.json")
    ap.add_argument("--out", type=Path, default=ROOT / "out")
    ap.add_argument("--version", default="0.3.0")
    args = ap.parse_args()

    anchor_doc = load_json(args.anchor, {}) or {}
    anchor = {c["id"]: c for c in anchor_doc.get("channels", [])}
    logo_tv = build_logo_index("tv")
    logo_radio = build_logo_index("radio")

    con = sqlite3.connect("file:%s?mode=ro" % str(args.db).replace("\\", "/"), uri=True)
    cls = dict(con.execute("SELECT stream_key, class FROM stream_class"))
    mapping = {}
    for k, cid in con.execute("SELECT sc.stream_key, sc.channel_id FROM stream_channel sc "
                              "JOIN stream s ON s.stream_key = sc.stream_key"):
        mapping[k] = cid
    names = {}
    for k, n in con.execute("SELECT stream_key, name FROM entry WHERE name IS NOT NULL AND name <> ''"):
        names.setdefault(k, collections.Counter())[n] += 1
    proto = dict(con.execute("SELECT stream_key, protocol FROM probe"))

    w_tv = {r["key"]: r for r in (load_json(ROOT / "cache" / "scored-v4.json", []) or [])}
    w_ra = {r["key"]: r for r in (load_json(ROOT / "cache" / "radio-scored.json", []) or [])}

    def weight(k, stype):
        if stype == "iptv":
            r = w_tv.get(k)
            if r:
                return r["w"] + (0 if "探活OK" in r["tags"] else 300)
            return 500
        r = w_ra.get(k) or w_tv.get(k)
        if r:
            return r["w"] + (0 if "探活OK" in r.get("tags", []) else 300)
        return 500

    def logo_for(cid, media):
        ch = anchor.get(cid) or {}
        src = (ch.get("refs") or {}).get("logoSource")
        if src:
            return src
        num = ch.get("number")
        if num:
            return (logo_tv if media == "tv" else logo_radio).get(num, "")
        return ""

    def group_for(k, stype, cid):
        c = cls.get(k)
        if c == "影视频道":
            return "影视"
        if c == "电视伴音":
            return "伴音"
        if c in ("IPTV增值频道", "其他"):
            return "其他"
        media = (anchor.get(cid) or {}).get("mediaType")
        if cid and stype == "radio" and media == "tv":
            return "伴音"          # 广播流映射到电视锚点＝电视伴音
        if cid and stype == "iptv" and media == "radio":
            return "其他"
        lvl = (anchor.get(cid) or {}).get("level")
        if lvl == "central":
            return "中央"
        if lvl == "province":
            return "省台"
        if lvl in ("city", "county"):
            return "地方"
        return "其他"

    now = datetime.datetime.now().astimezone().replace(microsecond=0).isoformat()
    args.out.mkdir(parents=True, exist_ok=True)
    for media, stype, label, order in (("tv", "iptv", "电视", GROUP_ORDER_TV),
                                       ("radio", "radio", "广播", GROUP_ORDER_RADIO)):
        rows = []
        for k, url in con.execute("SELECT stream_key, url_norm FROM stream WHERE type = ?", (stype,)):
            cid = mapping.get(k)
            ch = anchor.get(cid) or {}
            number = ch.get("number") or ""
            if cid and ch.get("name"):
                name = ch["name"]
            else:
                c = names.get(k)
                name = c.most_common(1)[0][0] if c else "（未命名）"
            rows.append({
                "group": group_for(k, stype, cid),
                "number": number,
                "name": name,
                "logo": logo_for(cid, media) if cid else "",
                "url": url,
                "weight": weight(k, stype),
            })
        rows.sort(key=lambda r: (
            order.index(r["group"]) if r["group"] in order else len(order),
            (0, int(r["number"])) if str(r["number"]).isdigit() else (1, 0),
            -r["weight"],
            r["name"],
            r["url"],
        ))
        path = args.out / ("%s直播-v%s.m3u" % (label, args.version))
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write("#EXTM3U\n")
            f.write("# cnstream v%s · %s直播 · %d 条 · 生成于 %s\n" % (args.version, label, len(rows), now))
            f.write("# 分组：%s；tvg-id=cnrtinfos 数字台号；tvg-logo=cnrtinfos 公开台标资源\n" % "/".join(order))
            for r in rows:
                f.write('#EXTINF:-1 tvg-id="%s" tvg-name="%s" tvg-logo="%s" group-title="%s",%s\n'
                        % (r["number"], r["name"], r["logo"], r["group"], r["name"]))
                f.write(r["url"] + "\n")
        gcount = collections.Counter(r["group"] for r in rows)
        withlogo = sum(1 for r in rows if r["logo"])
        withid = sum(1 for r in rows if r["number"])
        print("%s: %d 条（带数字ID %d，带台标 %d）-> %s" % (label, len(rows), withid, withlogo, path))
        print("   分组:", dict(gcount))
    return 0


if __name__ == "__main__":
    sys.exit(main())
