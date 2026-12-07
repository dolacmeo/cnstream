#!/usr/bin/env python3
'''按 catalog/source-licenses.yaml 应用源许可复核结果（清单 S-17 / compliance §3）。

只做两件事：
  1. action=keep 且有 license → 写 license，tier 由 origin+license 推导（B）；
  2. action=disable → enabled=0，note 追加复核结论（不删记录，可随时改回）。
默认 dry-run，加 --apply 写库；结束后 checkpoint（规则 4）。
'''
import argparse
import sqlite3
import sys
import time
from pathlib import Path

import yaml

sys.stdout.reconfigure(encoding='utf-8', errors='replace')
ROOT = Path(__file__).resolve().parent.parent
OPEN_HINTS = ('cc0', 'cc-by', 'mit', 'apache', 'bsd', 'gpl', 'mpl', 'isc', 'unlicense', 'public-domain', 'lgpl', 'agpl')


def is_open(lic: str) -> bool:
    t = (lic or '').lower()
    return bool(t) and any(h in t for h in OPEN_HINTS)


def tier_for(origin: str, lic: str, explicit=None) -> str:
    if explicit:
        return explicit
    if origin in ('official', 'commercial'):
        return 'B' if is_open(lic) else 'A'
    return 'B' if is_open(lic) else 'C'


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument('--db', default=str(ROOT / 'data' / 'state.db'))
    ap.add_argument('--apply', action='store_true')
    args = ap.parse_args()
    doc = yaml.safe_load((ROOT / 'catalog' / 'source-licenses.yaml').read_text(encoding='utf-8'))
    conn = sqlite3.connect(args.db)
    ts = time.strftime('%Y-%m-%d')
    kept = disabled = 0
    for rev in doc['reviews']:
        sid = rev['source_id']
        row = conn.execute('SELECT type, origin, license, tier, enabled, note FROM source WHERE source_id=?', (sid,)).fetchone()
        if not row:
            print('skip missing source', sid, file=sys.stderr)
            continue
        _type, origin, lic, tier, enabled, note = row
        if rev['action'] == 'keep':
            lic = rev.get('license') or lic
            tier = tier_for(origin, lic)
            mark = '许可复核 %s：%s（%s）' % (ts, lic, rev.get('repo') or '-')
            kept += 1
        else:
            tier = tier_for(origin, lic)
            mark = '许可复核 %s：停用（%s）' % (ts, rev.get('reason') or '无许可')
            enabled = 0
            disabled += 1
        new_note = (note or '') + '；' + mark
        if args.apply:
            conn.execute('UPDATE source SET license=?, tier=?, enabled=?, note=? WHERE source_id=?', (lic, tier, enabled, new_note, sid))
    if args.apply:
        conn.commit()
        conn.execute('PRAGMA wal_checkpoint(TRUNCATE)')
    print('review: keep %d, disable %d（%s）' % (kept, disabled, '已写入' if args.apply else 'dry-run'))
    if args.apply:
        for tier, enabled, count in conn.execute('SELECT tier, enabled, COUNT(*) FROM source GROUP BY 1,2 ORDER BY 1,2'):
            print('  tier=%s enabled=%s  %d' % (tier, enabled, count))
    conn.close()
    return 0


if __name__ == '__main__':
    sys.exit(main())