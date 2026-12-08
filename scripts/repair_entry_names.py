#!/usr/bin/env python3
"""用 entry.extinf 里保存的原始 EXTINF 行重算频道名，修复旧解析器截断的名字。

背景：`cnstream-core` 的 M3U 解析器曾经在**第一个**逗号处切分频道名。属性值里本身
带逗号时（`tvg-logo="...resize,w_400,h_500"`，或 `#EXTINF:-1,tvg-id="x",名字` 这种
时长后面紧跟逗号的写法），存下来的 name 就变成了半截属性文本，真实的频道名丢失。

解析器已在 2026-12-08 修好（取最后一个引号外的逗号），但 `entry` 表里存的仍是旧名字。
正常情况下重新 `collect` 一遍即可；当出口网络暂时到不了来源站时，用这个脚本就地重算
——`extinf` 存的就是原始行，用新规则重解析得到的名字与重新采集的结果一致。

用法：
    python scripts/repair_entry_names.py            # 只看会改多少条
    python scripts/repair_entry_names.py --apply    # 写库（结束自动 checkpoint）
"""
import argparse
import os
import sqlite3
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

try:  # Windows 控制台默认 GBK，频道名里的生僻字会直接崩
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.stderr.reconfigure(encoding="utf-8", errors="replace")
except (AttributeError, ValueError):
    pass


def display_name(extinf: str) -> str:
    """与 server/crates/core/src/parse/m3u.rs 的 display_name() 同一规则。"""
    quoted = False
    last = -1
    for i, ch in enumerate(extinf):
        if ch == '"':
            quoted = not quoted
        elif ch == "," and not quoted:
            last = i
    return extinf[last + 1:].strip() if last >= 0 else ""


def legacy_name(extinf: str) -> str:
    """旧解析器的行为：第一个逗号之后。"""
    return extinf.split(",", 1)[1].strip() if "," in extinf else ""


def main() -> int:
    ap = argparse.ArgumentParser(description="用 entry.extinf 重算被截断的频道名")
    ap.add_argument("--data", type=Path, default=ROOT / "data", help="数据目录（含 state.db）")
    ap.add_argument("--apply", action="store_true", help="写库；不加只统计")
    args = ap.parse_args()

    db = args.data / "state.db"
    if not db.is_file():
        print("找不到 %s" % db, file=sys.stderr)
        return 1
    conn = sqlite3.connect(str(db))
    try:
        rows = conn.execute(
            "SELECT entry_id, name, extinf FROM entry WHERE extinf IS NOT NULL AND extinf <> ''"
        ).fetchall()
        # (new name, entry_id)，顺序与 UPDATE 的占位符一致
        fixes = [(display_name(ex), eid) for eid, nm, ex in rows
                 if legacy_name(ex) != display_name(ex) and display_name(ex) != nm]
        print("带 extinf 的条目 %d 条，需要改名的 %d 条" % (len(rows), len(fixes)))
        if not args.apply:
            for new, eid in fixes[:10]:
                print("   %s -> %r" % (eid, new[:60]))
            print("（未写库；确认后加 --apply）")
            return 0
        changed = 0
        with conn:
            for new, eid in fixes:
                changed += conn.execute("UPDATE entry SET name=? WHERE entry_id=?", (new, eid)).rowcount
        if changed != len(fixes):
            print("警告：只有 %d / %d 条匹配到行" % (changed, len(fixes)), file=sys.stderr)
        conn.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        print("已更新 %d 条" % changed)
        return 0
    finally:
        conn.close()


if __name__ == "__main__":
    sys.exit(main())
