#!/usr/bin/env python3
'''按 docs/compliance.md §3 重算 source.tier，并让已启用点播站的分级/许可自洽（S-20）。

规则（与 cnstream_core::config::sources 的推导一致）：
  - maccms 聚合站且无明确开源许可 → C（启用属维护者决定，note 留痕）
  - origin = official / commercial：有开源许可 → B，否则 → A（平台自有公开接口）
  - origin = community / personal：有开源许可 → B，否则 → C
无许可（license 为空 / unknown / none）但有显式启用决定的 maccms，写 license = 'unlicensed'。
用法：python scripts/recompute_tiers.py [--apply]（默认 dry-run）
'''
import argparse
import sqlite3
import sys
import time
from pathlib import Path

sys.stdout.reconfigure(encoding='utf-8', errors='replace')
ROOT = Path(__file__).resolve().parent.parent
OPEN_HINTS = ('cc0', 'cc-by', 'mit', 'apache', 'bsd', 'gpl', 'mpl', 'isc', 'unlicense', 'public-domain', 'lgpl', 'agpl')


def is_open(license_text: str) -> bool:
    t = (license_text or '').strip().lower()
    if t in ('', 'unknown', 'none', 'proprietary', 'unlicensed', 'no-license'):
        return False
    return any(h in t for h in OPEN_HINTS)


def tier_for(source_type: str, kind: str, origin: str, license_text: str) -> str:
    if source_type == 'vod' and kind == 'maccms' and not is_open(license_text):
        return 'C'
    if origin in ('official', 'commercial'):
        return 'B' if is_open(license_text) else 'A'
    return 'B' if is_open(license_text) else 'C'


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument('--db', default=str(ROOT / 'data' / 'state.db'))
    ap.add_argument('--apply', action='store_true')
    args = ap.parse_args()
    conn = sqlite3.connect(args.db)
    ts = time.strftime('%Y-%m-%d')
    changed = relabelled = 0
    for source_id, source_type, kind, origin, license_text, tier, enabled in conn.execute(
            'SELECT source_id, type, kind, origin, license, tier, enabled FROM source'):
        new_license = license_text
        if (source_type == 'vod' and kind == 'maccms' and enabled == 1
                and (license_text or '').strip().lower() in ('', 'unknown', 'none')):
            new_license = 'unlicensed'
            relabelled += 1
        new_tier = tier_for(source_type, kind, origin, new_license)
        if new_tier == tier and new_license == license_text:
            continue
        changed += 1
        if args.apply:
            conn.execute('UPDATE source SET tier=?, license=? WHERE source_id=?', (new_tier, new_license, source_id))
    if args.apply:
        conn.commit()
        conn.execute('PRAGMA wal_checkpoint(TRUNCATE)')
    print('recompute: %d sources updated, %d licenses relabelled（%s）' % (changed, relabelled, '已写入' if args.apply else 'dry-run'))
    if args.apply:
        for tier, lic, n in conn.execute('SELECT tier, license, count(*) FROM source GROUP BY 1,2 ORDER BY 3 DESC'):
            print('  tier=%-2s license=%-14s %d' % (tier, lic, n))
        for tier, enabled, n in conn.execute('SELECT tier, enabled, count(*) FROM source GROUP BY 1,2 ORDER BY 1,2'):
            print('  enabled=%d tier=%-2s %d' % (enabled, tier, n))
    conn.close()
    return 0


if __name__ == '__main__':
    sys.exit(main())