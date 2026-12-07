#!/usr/bin/env python3
'''点播站点健康检查（清单 S-16）：实测 maccms 接口并写回 vod_site.status / last_ok_at。

规则 1：last_ok_at 只在**真正取到数据**时写入；失败只写 status 与 checked_at，不清空历史。
规则 4：结束时 wal_checkpoint(TRUNCATE)。

用法：python scripts/vod_healthcheck.py [--limit 60] [--workers 5] [--timeout 8] [--include-disabled]
'''
import argparse
import concurrent.futures
import json
import re
import sqlite3
import sys
import time
import urllib.request
from pathlib import Path

sys.stdout.reconfigure(encoding='utf-8', errors='replace')
ROOT = Path(__file__).resolve().parent.parent
UA = 'cnstream/0.1 (+https://github.com/dolacmeo/cnstream)'


def fetch(api: str, timeout: float):
    sep = '&' if '?' in api else '?'
    url = api + sep + 'ac=list'
    req = urllib.request.Request(url, headers={'User-Agent': UA, 'Accept': 'application/json'})
    started = time.time()
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            body = r.read(200000)
            ttfb = int((time.time() - started) * 1000)
            return r.status, body, ttfb, None
    except Exception as exc:  # noqa: BLE001
        return None, b'', int((time.time() - started) * 1000), type(exc).__name__


def parse(body: bytes):
    text = body.decode('utf-8', 'replace').strip()
    try:
        return json.loads(text)
    except Exception:  # noqa: BLE001
        # maccms 常见未加引号的 key；做最小修复后再解析
        fixed = re.sub(r'([{,]\s*)([A-Za-z_][A-Za-z0-9_]*)\s*:', r'\1"\2":', text)
        try:
            return json.loads(fixed)
        except Exception:  # noqa: BLE001
            return None


def check(row, timeout):
    source_id, api = row
    status, body, ttfb, err = fetch(api, timeout)
    if err:
        return source_id, 'unreachable:%s' % err, None, None, None, ttfb
    doc = parse(body)
    if status != 200:
        return source_id, 'http_%s' % status, None, None, None, ttfb
    if not isinstance(doc, dict):
        return source_id, 'not_json', None, None, None, ttfb
    data = doc.get('data') if isinstance(doc.get('data'), dict) else {}
    classes = doc.get('class') or data.get('class')
    total = doc.get('total') or data.get('total')
    last = doc.get('last') or doc.get('last_update')
    if classes is None and total is None:
        return source_id, 'unexpected_shape', None, None, None, ttfb
    # 存分类名列表（data-model 的 classes = JSON 分类树），不再只存数量。
    names = []
    if isinstance(classes, list):
        for c in classes:
            if isinstance(c, dict):
                name = c.get('type_name') or c.get('name')
                if name:
                    names.append(name)
            elif isinstance(c, str):
                names.append(c)
    return source_id, 'ok', names, total, last, ttfb


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument('--db', default=str(ROOT / 'data' / 'state.db'))
    ap.add_argument('--limit', type=int, default=60)
    ap.add_argument('--workers', type=int, default=5)
    ap.add_argument('--timeout', type=float, default=8.0)
    ap.add_argument('--include-disabled', action='store_true')
    args = ap.parse_args()

    conn = sqlite3.connect(args.db)
    where = "type='vod' AND kind='maccms'" + ('' if args.include_disabled else ' AND enabled=1')
    rows = conn.execute('SELECT source_id, url FROM source WHERE ' + where + ' ORDER BY enabled DESC, source_id LIMIT ?', (args.limit,)).fetchall()
    if not rows:
        print('没有可检查的站点（先启用或加 --include-disabled）', file=sys.stderr)
        return 1
    results = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=args.workers) as pool:
        for out in pool.map(lambda r: check(r, args.timeout), rows):
            results.append(out)
    now = time.strftime('%Y-%m-%dT%H:%M:%S+08:00')
    ok = 0
    for source_id, status, classes, total, last, ttfb in results:
        if status == 'ok':
            ok += 1
            conn.execute(
                'INSERT INTO vod_site(source_id, api_base, classes, total, last_update, checked_at, last_ok_at, status, note) '
                'VALUES(?,?,?,?,?,?,?,?,?) ON CONFLICT(source_id) DO UPDATE SET api_base=excluded.api_base, classes=excluded.classes, '
                'total=excluded.total, last_update=excluded.last_update, checked_at=excluded.checked_at, last_ok_at=excluded.last_ok_at, status=excluded.status',
                (source_id, dict(rows).get(source_id, ''), json.dumps(classes, ensure_ascii=False) if classes else None, total, last, now, now, status, 'ttfb_ms=%s' % ttfb),
            )
        else:
            conn.execute(
                'INSERT INTO vod_site(source_id, api_base, checked_at, status, note) VALUES(?,?,?,?,?) '
                'ON CONFLICT(source_id) DO UPDATE SET checked_at=excluded.checked_at, status=excluded.status, note=excluded.note',
                (source_id, dict(rows).get(source_id, ''), now, status, 'ttfb_ms=%s' % ttfb),
            )
    conn.commit()
    conn.execute('PRAGMA wal_checkpoint(TRUNCATE)')
    print('检查 %d 个站点：可用 %d，不可用 %d' % (len(results), ok, len(results) - ok))
    for source_id, status, _, _, _, ttfb in results:
        print('  %-40s %-28s %5s ms' % (source_id, status, ttfb))
    conn.close()
    return 0


if __name__ == '__main__':
    sys.exit(main())