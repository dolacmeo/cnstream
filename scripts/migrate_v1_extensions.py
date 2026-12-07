#!/usr/bin/env python3
'''v1 内的加法迁移（不改 schema_version）：补 probe 新列、probe_history、source.tier。

跑法： python scripts/migrate_v1_extensions.py [--db data/state.db]

规则：只增列、只增表，幂等；不改任何既有值。source.tier 仅在为空时按
docs/compliance.md §3 的推导规则写入（与 core 的 derive_tier 一致），已有的显式值不覆盖。
结束后执行 wal_checkpoint(TRUNCATE)，保证主文件含最新事务（docs/rules.md 规则 4）。
'''
import argparse
import sqlite3
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

COLUMNS = [
    ('probe', 'quality', 'INTEGER NOT NULL DEFAULT 0'),
    ('probe', 'protocol', 'TEXT'),
    ('probe', 'codec', 'TEXT'),
    ('probe', 'resolution', 'TEXT'),
    ('probe', 'browser_playable', 'INTEGER'),
    ('source', 'tier', 'TEXT'),
    ('source', 'request_profile', 'TEXT'),
]

PROBE_HISTORY = '''
CREATE TABLE IF NOT EXISTS probe_history (
  id               INTEGER PRIMARY KEY AUTOINCREMENT,
  stream_key       TEXT NOT NULL,
  source_id        TEXT,
  checked_at       TEXT NOT NULL,
  ok               INTEGER NOT NULL CHECK (ok IN (0,1)),
  http_status      INTEGER,
  ttfb_ms          INTEGER,
  error_class      TEXT,
  protocol         TEXT,
  codec            TEXT,
  resolution       TEXT,
  browser_playable INTEGER
);
CREATE INDEX IF NOT EXISTS idx_probe_history_stream  ON probe_history(stream_key, checked_at);
CREATE INDEX IF NOT EXISTS idx_probe_history_checked ON probe_history(checked_at);
'''

OPEN_LICENSE_HINTS = ('cc0', 'cc-by', 'mit', 'apache', 'bsd', 'gpl', 'mpl', 'isc', 'unlicense', 'public-domain')


def is_open_license(license_text: str) -> bool:
    text = (license_text or '').strip().lower()
    if not text or text in ('unknown', 'none', 'proprietary', 'unlicensed', 'no-license'):
        return False
    return any(hint in text for hint in OPEN_LICENSE_HINTS)


def derive_tier(origin: str, license_text: str) -> str:
    open_license = is_open_license(license_text)
    if origin in ('official', 'commercial'):
        return 'B' if open_license else 'A'
    return 'B' if open_license else 'C'


def add_columns(conn: sqlite3.Connection) -> list:
    added = []
    for table, column, ddl in COLUMNS:
        existing = {row[1] for row in conn.execute('PRAGMA table_info(%s)' % table)}
        if column in existing:
            continue
        conn.execute('ALTER TABLE %s ADD COLUMN %s %s' % (table, column, ddl))
        added.append('%s.%s' % (table, column))
    return added


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument('--db', default=str(ROOT / 'data' / 'state.db'))
    args = ap.parse_args()
    path = Path(args.db)
    if not path.exists():
        print('缺少数据库：%s（先跑采集）' % path, file=sys.stderr)
        return 1
    conn = sqlite3.connect(str(path))
    try:
        added = add_columns(conn)
        conn.executescript(PROBE_HISTORY)
        # source.tier 只在为空时按合规分级推导，不覆盖人工填写的值。
        filled = 0
        for source_id, origin, license_text, tier in conn.execute('SELECT source_id, origin, license, tier FROM source'):
            if tier:
                continue
            conn.execute('UPDATE source SET tier=? WHERE source_id=?', (derive_tier(origin, license_text), source_id))
            filled += 1
        conn.execute("INSERT INTO meta(key, value) VALUES ('schema_extensions', 'probe, probe_history, source.tier, source.request_profile (2026-12-07)')"
                     "ON CONFLICT(key) DO UPDATE SET value=excluded.value")
        conn.commit()
        conn.execute('PRAGMA wal_checkpoint(TRUNCATE)')
        print('迁移完成：新增列 %s；probe_history 就绪；填入 tier %d 条' % (', '.join(added) or '无', filled))
        rows = conn.execute('SELECT tier, enabled, COUNT(*) FROM source GROUP BY 1,2 ORDER BY 1,2').fetchall()
        for tier, enabled, count in rows:
            print('  tier=%s enabled=%s count=%d' % (tier, enabled, count))
        risky = conn.execute("SELECT COUNT(*) FROM source WHERE enabled=1 AND (tier IS NULL OR tier IN ('C','D'))").fetchone()[0]
        if risky:
            print('提示：%d 条已启用源的 tier 为 C/D（docs/compliance.md §3 默认应关闭），见本清单 §S-17' % risky)
    finally:
        conn.close()
    return 0


if __name__ == '__main__':
    sys.exit(main())