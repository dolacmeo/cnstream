#!/usr/bin/env python3
'''把人工复核过的 URL 证据 token 写进 state.db（v1 内加法：只增表）。

跑法：python scripts/apply_url_tokens.py --tsv <复核过的 TSV> [--db data/state.db] [--dry-run]

TSV 列：token, channel_id, channel_name, media, review, note
只有经过复核的 token 才能进来；解析时（candidates.rs::url_channel）按整词匹配主机与路径，
命中的条目以 evidence='url' 映射到该频道（仅在条目自身媒体类型一致、且与显示名不一致时覆盖）。
'''
import argparse
import csv
import sqlite3
import sys
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DDL = '''
CREATE TABLE IF NOT EXISTS url_token (
  token       TEXT PRIMARY KEY,
  channel_id  TEXT NOT NULL,
  note        TEXT,
  reviewed_at TEXT NOT NULL,
  review      TEXT NOT NULL
);
'''


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument('--db', default=str(ROOT / 'data' / 'state.db'))
    ap.add_argument('--tsv', required=True)
    ap.add_argument('--dry-run', action='store_true')
    args = ap.parse_args()
    path = Path(args.db)
    if not path.exists():
        print('缺少数据库：%s' % path, file=sys.stderr)
        return 1
    rows = []
    with open(args.tsv, encoding='utf-8', newline='') as f:
        for r in csv.DictReader(f, delimiter='\t'):
            token = (r.get('token') or '').strip().lower()
            cid = (r.get('channel_id') or '').strip()
            if len(token) < 4 or not cid:
                continue
            rows.append((token, cid, (r.get('note') or '').strip(), (r.get('review') or '').strip()))
    now = datetime.now(timezone.utc).isoformat()
    conn = sqlite3.connect(str(path))
    conn.isolation_level = None
    try:
        conn.execute('BEGIN IMMEDIATE')
        conn.execute(DDL)
        conn.executemany('INSERT INTO url_token(token, channel_id, note, reviewed_at, review) VALUES(?,?,?,?,?)'
                        'ON CONFLICT(token) DO UPDATE SET channel_id=excluded.channel_id, note=excluded.note, reviewed_at=excluded.reviewed_at, review=excluded.review',
                        [(t, c, n, now, rv) for t, c, n, rv in rows])
        if args.dry_run:
            conn.execute('ROLLBACK')
            print('[dry-run] 将写入 %d 个 token' % len(rows))
            return 0
        conn.execute('COMMIT')
        conn.execute('PRAGMA wal_checkpoint(TRUNCATE)')
        print('完成：url_token %d 个 token' % conn.execute('SELECT COUNT(*) FROM url_token').fetchone()[0])
    finally:
        conn.close()
    return 0


if __name__ == '__main__':
    sys.exit(main())