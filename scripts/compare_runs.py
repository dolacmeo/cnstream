#!/usr/bin/env python3
"""比较两次采集运行在同一批源上的条目数与新增去重流数（R1 parity 验收）。

用法：python scripts/compare_runs.py <baseline_run_id> <new_run_id>
只比较新运行中出现的源；基线流数按 stream_source.first_seen、新运行按 last_seen 所在日期统计。
"""
from __future__ import annotations

import re
import sqlite3
import sys
from pathlib import Path

DB = Path(__file__).resolve().parent.parent / "data" / "state.db"


def run_date(run_id: str) -> str:
    m = re.match(r"r(\d{8})T", run_id)
    return f"{m.group(1)[:4]}-{m.group(1)[4:6]}-{m.group(1)[6:]}"


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__)
        return 2
    base, new = sys.argv[1], sys.argv[2]
    conn = sqlite3.connect(f"file:{DB.as_posix()}?mode=ro", uri=True)
    new_sources = [r[0] for r in conn.execute("SELECT DISTINCT source_id FROM entry WHERE run_id=?", (new,))]
    base_entries = dict(conn.execute("SELECT source_id, COUNT(*) FROM entry WHERE run_id=? GROUP BY source_id", (base,)))
    new_entries = dict(conn.execute("SELECT source_id, COUNT(*) FROM entry WHERE run_id=? GROUP BY source_id", (new,)))
    bd, nd = run_date(base), run_date(new)
    base_streams = dict(conn.execute("SELECT source_id, COUNT(*) FROM stream_source WHERE substr(first_seen,1,10)=? GROUP BY source_id", (bd,)))
    new_streams = dict(conn.execute("SELECT source_id, COUNT(*) FROM stream_source WHERE substr(last_seen,1,10)=? GROUP BY source_id", (nd,)))
    print(f"{'source':<34} {'entries':>14} {'diff%':>7} {'streams':>14} {'diff%':>7}")
    worst = 0.0
    for s in new_sources:
        b, n = base_entries.get(s, 0), new_entries.get(s, 0)
        sb, sn = base_streams.get(s, 0), new_streams.get(s, 0)
        de = (n - b) / b * 100 if b else float('inf')
        ds = (sn - sb) / sb * 100 if sb else float('inf')
        if b and sb:
            worst = max(worst, abs(de), abs(ds))
        print(f"{s:<34} {b:>6}->{n:<6} {de:>6.1f}% {sb:>6}->{sn:<6} {ds:>6.1f}%")
    verdict = 'PASS' if worst < 2 else 'CHECK'
    print(f"worst |diff| among comparable sources = {worst:.1f}%  -> {verdict} (<2%)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
