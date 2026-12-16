#!/usr/bin/env python3
'''给 stream.tags 追加主机族标签（host/ipv6 或 host/ipv4），幂等，只增标签不改其它标签。

跑法：python scripts/tag_host_family.py [--family ipv6] [--db data/state.db] [--dry-run]

为什么：IPv6 字面量源只在客户端有 IPv6 时才能播；先打标签，让节目单与下游能按标签过滤，
可用性另说（2026-12-16 用户口径：先打标签，暂不处理是否可用）。

判据：stream.host 以 '[' 开头 = IPv6 字面量；host[:端口] 的主机部分是点分四段数字 = IPv4 字面量。
标签沿用现有命名空间（category/*、feature/*、band/*、platform/*）。
'''
import argparse
import json
import re
import sqlite3
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
IPV4 = re.compile(r'^\d{1,3}(\.\d{1,3}){3}$')


def host_family(host: str) -> str:
    if host.startswith('['):
        return 'ipv6'
    bare = host.rsplit(':', 1)[0] if host.count(':') == 1 else host
    return 'ipv4' if IPV4.match(bare) else 'domain'


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument('--db', default=str(ROOT / 'data' / 'state.db'))
    ap.add_argument('--family', choices=['ipv6', 'ipv4'], default='ipv6')
    ap.add_argument('--dry-run', action='store_true')
    args = ap.parse_args()
    path = Path(args.db)
    if not path.exists():
        print('缺少数据库：%s' % path, file=sys.stderr)
        return 1
    tag = 'host/' + args.family
    conn = sqlite3.connect(str(path))
    conn.isolation_level = None
    try:
        rows = conn.execute('SELECT stream_key, host, tags FROM stream').fetchall()
        targets, already, changed = 0, 0, []
        for key, host, tags in rows:
            if host_family(host) != args.family:
                continue
            targets += 1
            try:
                arr = json.loads(tags) if tags else []
            except Exception:
                arr = [tags] if tags else []
            if tag in arr:
                already += 1
                continue
            arr.append(tag)
            changed.append((json.dumps(arr, ensure_ascii=False), key))
        if args.dry_run:
            print('[dry-run] %s 目标 %d 条，已有标签 %d 条，将更新 %d 条' % (tag, targets, already, len(changed)))
            for tags, key in changed[:3]:
                print('  例：%s -> %s' % (key, tags))
            return 0
        conn.execute('BEGIN IMMEDIATE')
        conn.executemany('UPDATE stream SET tags=? WHERE stream_key=?', changed)
        conn.execute('COMMIT')
        conn.execute('PRAGMA wal_checkpoint(TRUNCATE)')
        print('完成：%s 目标 %d 条，已有标签 %d 条，更新 %d 条' % (tag, targets, already, len(changed)))
        n = conn.execute("SELECT COUNT(*) FROM stream, json_each(stream.tags) WHERE json_each.value = ?", (tag,)).fetchone()[0]
        print('校验：带 %s 标签的流 %d 条' % (tag, n))
    finally:
        conn.close()
    return 0


if __name__ == '__main__':
    sys.exit(main())