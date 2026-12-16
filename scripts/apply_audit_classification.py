#!/usr/bin/env python3
'''把未匹配名称的审计分类写进 state.db（v1 内的加法：只增列、只增表、只增视图）。

跑法：
  python scripts/apply_audit_classification.py --tsv <分类 TSV> [--db data/state.db] [--dry-run]
  python scripts/apply_audit_classification.py --reapply [--db data/state.db]   # 只把 name_audit 回填到 unmatched

做什么：
  1. unmatched 增列 category / suggested_channel_id / suggested_name / audit_note
  2. 新表 name_audit(name_norm 主键)：分类的持久载体。`map --reset-unmatched` 会清空 unmatched，
     但不会动 name_audit；清空后跑一次 --reapply 即可把分类贴回去
  3. 视图 v_unmatched_classified：unmatched LEFT JOIN name_audit
  4. 导入 TSV → name_audit，再按 name_norm 回填 unmatched 的四列（只动已有分类的名字）
  5. meta.schema_extensions 记一条；结束执行 wal_checkpoint(TRUNCATE)（docs/rules.md 规则 4）

category 取值：
  gap           合法频道，锚点没有（缺口）
  map-existing  锚点里已有，只是写法没匹配上（待补归一化规则或别名）
  noise         不是频道（主播名、影视轮播、节目名、测试、更新时间、直播间代理……）
  out-of-scope  境外或明确不收录
  ambiguous     无法定位到行政区，需人工
  generic       只有类型词或通名

TSV 列：name_norm, category, suggested_channel_id, suggested_name, confidence, note, pack, row_id, media, entries, sources
'''
import argparse
import csv
import json
import sqlite3
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CATEGORIES = {'gap', 'map-existing', 'noise', 'out-of-scope', 'ambiguous', 'generic'}

COLUMNS = [
    ('unmatched', 'category', 'TEXT'),
    ('unmatched', 'suggested_channel_id', 'TEXT'),
    ('unmatched', 'suggested_name', 'TEXT'),
    ('unmatched', 'audit_note', 'TEXT'),
]

NAME_AUDIT_DDL = '''
CREATE TABLE IF NOT EXISTS name_audit (
  name_norm            TEXT PRIMARY KEY,
  category             TEXT NOT NULL CHECK (category IN ('gap','map-existing','noise','out-of-scope','ambiguous','generic')),
  suggested_channel_id TEXT,
  suggested_name       TEXT,
  confidence           TEXT,
  note                 TEXT,
  media                TEXT,
  entries              INTEGER,
  sources              INTEGER,
  audited_at           TEXT NOT NULL,
  audit_source         TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_name_audit_category ON name_audit(category);
'''

VIEW_DDL = '''
CREATE VIEW IF NOT EXISTS v_unmatched_classified AS
SELECT u.source_id, u.name_norm, u.media_hint, u.count, u.first_seen, u.last_seen,
       COALESCE(u.category, a.category) AS category,
       COALESCE(u.suggested_channel_id, a.suggested_channel_id) AS suggested_channel_id,
       COALESCE(u.suggested_name, a.suggested_name) AS suggested_name,
       COALESCE(u.audit_note, a.note) AS audit_note,
       a.confidence AS audit_confidence, a.audited_at, a.audit_source
FROM unmatched u LEFT JOIN name_audit a ON a.name_norm = u.name_norm;
'''


def add_columns(conn):
    added = []
    for table, column, ddl in COLUMNS:
        existing = {row[1] for row in conn.execute('PRAGMA table_info(%s)' % table)}
        if column in existing:
            continue
        conn.execute('ALTER TABLE %s ADD COLUMN %s %s' % (table, column, ddl))
        added.append('%s.%s' % (table, column))
    return added


def load_tsv(path, anchor_ids):
    rows, skipped, bad_id = [], 0, 0
    with open(path, encoding='utf-8', newline='') as f:
        for r in csv.DictReader(f, delimiter='\t'):
            name = (r.get('name_norm') or '').strip()
            cat = (r.get('category') or '').strip()
            if not name or cat not in CATEGORIES:
                skipped += 1
                continue
            sid = (r.get('suggested_channel_id') or '').strip() or None
            if sid and anchor_ids is not None and sid not in anchor_ids:
                # 建议 id 不在锚点里：按缺口处理，不留假 id
                sid = None
                if cat == 'map-existing':
                    cat = 'gap'
                bad_id += 1
            rows.append((name, cat, sid, (r.get('suggested_name') or '').strip() or None,
                         (r.get('confidence') or '').strip() or None, (r.get('note') or '').strip() or None,
                         (r.get('media') or '').strip() or None,
                         int(r.get('entries') or 0) if (r.get('entries') or '').strip().isdigit() else None,
                         int(r.get('sources') or 0) if (r.get('sources') or '').strip().isdigit() else None))
    return rows, skipped, bad_id


def backfill(conn):
    cur = conn.execute('''
        UPDATE unmatched SET
          category = (SELECT category FROM name_audit a WHERE a.name_norm = unmatched.name_norm),
          suggested_channel_id = (SELECT suggested_channel_id FROM name_audit a WHERE a.name_norm = unmatched.name_norm),
          suggested_name = (SELECT suggested_name FROM name_audit a WHERE a.name_norm = unmatched.name_norm),
          audit_note = (SELECT note FROM name_audit a WHERE a.name_norm = unmatched.name_norm)
        WHERE EXISTS (SELECT 1 FROM name_audit a WHERE a.name_norm = unmatched.name_norm)''')
    return cur.rowcount


def report(conn):
    print('name_audit：')
    for cat, n, e in conn.execute('SELECT category, COUNT(*), COALESCE(SUM(entries),0) FROM name_audit GROUP BY category ORDER BY 2 DESC'):
        print('  %-13s 名称 %5d  条目 %6d' % (cat, n, e))
    total, classified = conn.execute('SELECT COUNT(*), SUM(category IS NOT NULL) FROM unmatched').fetchone()
    print('unmatched：%d 行，其中 %d 行已有分类（%.1f%%）' % (total, classified or 0, 100.0 * (classified or 0) / max(total, 1)))
    for cat, n, e in conn.execute('SELECT category, COUNT(*), SUM(count) FROM unmatched WHERE category IS NOT NULL GROUP BY category ORDER BY 2 DESC'):
        print('  %-13s 行 %5d  条目 %6d' % (cat, n, e))


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument('--db', default=str(ROOT / 'data' / 'state.db'))
    ap.add_argument('--tsv', help='分类 TSV（name_norm/category/...）')
    ap.add_argument('--reapply', action='store_true', help='不导入 TSV，只把 name_audit 回填到 unmatched')
    ap.add_argument('--audited-at', default=None, help='审计时点（ISO 8601），默认当前 UTC')
    ap.add_argument('--audit-source', default='20261216-cnstream-直播源匹配审计')
    ap.add_argument('--dry-run', action='store_true')
    args = ap.parse_args()
    if not args.tsv and not args.reapply:
        print('需要 --tsv 或 --reapply', file=sys.stderr)
        return 2
    path = Path(args.db)
    if not path.exists():
        print('缺少数据库：%s' % path, file=sys.stderr)
        return 1
    anchor_ids = None
    anchor_path = ROOT / 'config' / 'anchor' / 'cnrtinfos.json'
    if anchor_path.exists():
        try:
            anchor_ids = {c['id'] for c in json.loads(anchor_path.read_text(encoding='utf-8'))['channels']}
        except Exception:
            anchor_ids = None
    from datetime import datetime, timezone
    audited_at = args.audited_at or datetime.now(timezone.utc).isoformat()
    conn = sqlite3.connect(str(path))
    # 显式事务：DDL 在 SQLite 里也是事务性的，但 sqlite3 模块默认只给 DML 开事务，
    # 不显式 BEGIN 的话 --dry-run 的 rollback 撤不掉 ALTER TABLE / CREATE TABLE。
    conn.isolation_level = None
    try:
        conn.execute('BEGIN IMMEDIATE')
        added = add_columns(conn)
        for stmt in [s.strip() for s in NAME_AUDIT_DDL.split(';') if s.strip()]:
            conn.execute(stmt)
        conn.execute(VIEW_DDL)
        imported = skipped = bad_id = 0
        if args.tsv:
            rows, skipped, bad_id = load_tsv(args.tsv, anchor_ids)
            conn.executemany('''
                INSERT INTO name_audit(name_norm,category,suggested_channel_id,suggested_name,confidence,note,media,entries,sources,audited_at,audit_source)
                VALUES(?,?,?,?,?,?,?,?,?,?,?)
                ON CONFLICT(name_norm) DO UPDATE SET
                  category=excluded.category, suggested_channel_id=excluded.suggested_channel_id,
                  suggested_name=excluded.suggested_name, confidence=excluded.confidence, note=excluded.note,
                  media=excluded.media, entries=excluded.entries, sources=excluded.sources,
                  audited_at=excluded.audited_at, audit_source=excluded.audit_source''',
                [(r + (audited_at, args.audit_source)) for r in rows])
            imported = len(rows)
        filled = backfill(conn)
        conn.execute("INSERT INTO meta(key, value) VALUES ('schema_extensions', 'probe, probe_history, source.tier, source.request_profile, entry.stream_key (2026-12-08); unmatched.category/suggested_channel_id/suggested_name/audit_note, name_audit, v_unmatched_classified (2026-12-16)')"
                     "ON CONFLICT(key) DO UPDATE SET value=excluded.value")
        if args.dry_run:
            conn.execute('ROLLBACK')
            print('[dry-run] 未提交。新增列 %s；导入 %d 条（跳过 %d，建议 id 无效 %d）；回填 unmatched %d 行' % (', '.join(added) or '无', imported, skipped, bad_id, filled))
            return 0
        conn.execute('COMMIT')
        conn.execute('PRAGMA wal_checkpoint(TRUNCATE)')
        print('完成：新增列 %s；导入 %d 条（跳过 %d，建议 id 无效 %d）；回填 unmatched %d 行' % (', '.join(added) or '无', imported, skipped, bad_id, filled))
        report(conn)
    finally:
        conn.close()
    return 0


if __name__ == '__main__':
    sys.exit(main())