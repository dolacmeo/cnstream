#!/usr/bin/env python3
'''列出分级与启用状态不一致的源（清单 S-17）。

只读：不改 enabled、不改 tier。输出按 tier 分组的统计，以及已启用但 tier 为 C/D 的清单，
供维护者逐条复核许可（docs/compliance.md §3）。

用法：python scripts/tier_report.py [--db data/state.db] [--verbose]
'''
import argparse
import sqlite3
import sys
from pathlib import Path

sys.stdout.reconfigure(encoding='utf-8', errors='replace')
ROOT = Path(__file__).resolve().parent.parent


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument('--db', default=str(ROOT / 'data' / 'state.db'))
    ap.add_argument('--verbose', action='store_true')
    args = ap.parse_args()
    conn = sqlite3.connect('file:%s?mode=ro' % Path(args.db).as_posix(), uri=True)
    print('tier / enabled 分布：')
    for tier, enabled, count in conn.execute('SELECT COALESCE(tier, \'?\'), enabled, COUNT(*) FROM source GROUP BY 1,2 ORDER BY 1,2'):
        print('  tier=%-2s enabled=%d  %d' % (tier, enabled, count))
    risky = conn.execute(
        "SELECT source_id, name, type, origin, license FROM source WHERE enabled=1 AND (tier IS NULL OR tier IN ('C','D')) ORDER BY type, source_id"
    ).fetchall()
    print('\n已启用但分级为 C/D：%d 条（默认应关闭；复核许可后再决定）' % len(risky))
    if args.verbose:
        for source_id, name, source_type, origin, license in risky:
            print('  %-10s %-34s %-8s %-10s %s' % (source_type, source_id, origin, license, name))
    else:
        by_type = {}
        for _, _, source_type, _, _ in risky:
            by_type[source_type] = by_type.get(source_type, 0) + 1
        for source_type, count in sorted(by_type.items()):
            print('  %-8s %d' % (source_type, count))
    unknown_license = conn.execute("SELECT COUNT(*) FROM source WHERE enabled=1 AND (license IS NULL OR license='' OR license='unknown')").fetchone()[0]
    print('\n已启用但许可未注明：%d 条' % unknown_license)
    conn.close()
    return 0


if __name__ == '__main__':
    sys.exit(main())