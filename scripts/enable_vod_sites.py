#!/usr/bin/env python3
'''按实测健康状态启用点播站点（清单 S-7 / S-16 的可执行入口）。

默认 **dry-run**：只列出将被启用的站点。加 --apply 才写库与 config/sources.d。
只改 enabled（默认值），不改 license / tier；合规 §3 允许 A 类启用，是否启用由维护者决定。

用法：
    python scripts/enable_vod_sites.py            # 预览
    python scripts/enable_vod_sites.py --apply    # 写库 + 重新导出 config/sources.d
'''
import argparse
import sqlite3
import subprocess
import sys
from pathlib import Path

sys.stdout.reconfigure(encoding='utf-8', errors='replace')
ROOT = Path(__file__).resolve().parent.parent


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument('--db', default=str(ROOT / 'data' / 'state.db'))
    ap.add_argument('--apply', action='store_true')
    args = ap.parse_args()
    conn = sqlite3.connect(args.db)
    rows = conn.execute(
        "SELECT s.source_id, s.name, s.tier, s.license FROM source s JOIN vod_site d ON d.source_id=s.source_id "
        "WHERE s.type='vod' AND s.kind='maccms' AND d.status='ok' AND s.enabled=0 ORDER BY s.source_id"
    ).fetchall()
    print('实测可用但未启用的 maccms 站点：%d 条' % len(rows))
    for source_id, name, tier, license in rows[:20]:
        print('  %-16s %-30s tier=%s license=%s' % (source_id, (name or '')[:28], tier, license))
    if len(rows) > 20:
        print('  …（共 %d 条）' % len(rows))
    if not args.apply:
        print('\n预览模式：加 --apply 写库（并重新导出 config/sources.d）')
        conn.close()
        return 0
    conn.executemany("UPDATE source SET enabled=1 WHERE source_id=?", [(r[0],) for r in rows])
    conn.commit()
    conn.execute('PRAGMA wal_checkpoint(TRUNCATE)')
    conn.close()
    print('已启用 %d 条' % len(rows))
    subprocess.run([sys.executable, str(ROOT / 'scripts' / 'export_sources_d.py')], check=False)
    return 0


if __name__ == '__main__':
    sys.exit(main())