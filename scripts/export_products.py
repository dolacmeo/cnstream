#!/usr/bin/env python3
'''从 data/state.db 离线导出脱敏产物（不联网）：

    out/streams.public.json   零 URL / 零域名（schemas/streams-public.schema.json）
    out/vod-sites.json        只有接口元信息，无播放地址（schemas/vod-sites.schema.json）

用法：python scripts/export_products.py [--out out]
'''
import argparse
import json
import pathlib
import re
import sqlite3
import sys
import time

import jsonschema

sys.stdout.reconfigure(encoding='utf-8', errors='replace')
ROOT = pathlib.Path(__file__).resolve().parent.parent
NOW = time.strftime('%Y-%m-%dT%H:%M:%S+08:00')
STATUS_MAP = [
    ('ok', 'ok'),
    ('HTTPError', 'http_error'),
    ('http_', 'http_error'),
    ('URLError', 'timeout'),
    ('timeout', 'timeout'),
    ('not_json', 'schema_error'),
    ('unexpected_shape', 'schema_error'),
]


def map_status(raw):
    text = (raw or '').strip()
    for needle, out in STATUS_MAP:
        if needle in text:
            return out
    return 'skipped'


def export_public(conn, out_dir, anchor):
    counts = {
        'sources': conn.execute('SELECT count(*) FROM source').fetchone()[0],
        'entries': conn.execute('SELECT count(*) FROM entry').fetchone()[0],
        'streams': conn.execute('SELECT count(*) FROM stream').fetchone()[0],
        'domains': conn.execute('SELECT count(*) FROM domain').fetchone()[0],
        'mappedChannels': conn.execute('SELECT count(DISTINCT channel_id) FROM stream_channel').fetchone()[0],
    }
    rows = conn.execute('''
        SELECT sc.channel_id, sc.media_type, count(DISTINCT sc.stream_key), max(st.last_seen)
        FROM stream_channel sc LEFT JOIN stream st ON st.stream_key = sc.stream_key
        GROUP BY sc.channel_id, sc.media_type ORDER BY sc.channel_id''').fetchall()
    channels = []
    for channel_id, media_type, stream_count, last_seen in rows:
        info = anchor.get(channel_id) or {}
        item = {
            'channelId': channel_id,
            'mediaType': media_type,
            'name': info.get('name') or channel_id,
            'hasSource': stream_count > 0,
            'streamCount': stream_count,
        }
        if last_seen:
            item['lastSeen'] = last_seen
        best = conn.execute('''
            SELECT st.protocol, st.quality, p.codec FROM stream_channel sc
            JOIN stream st ON st.stream_key = sc.stream_key
            LEFT JOIN probe p ON p.stream_key = st.stream_key
            WHERE sc.channel_id = ? ORDER BY (p.ok = 1) DESC, (p.quality IS NULL), p.quality DESC LIMIT 1''', (channel_id,)).fetchone()
        if best:
            b = {}
            if best[0]: b['protocol'] = best[0]
            if best[1]: b['quality'] = best[1]
            if best[2]: b['codec'] = best[2]
            if b:
                item['best'] = b
        channels.append(item)
    by_status = {k: 0 for k in ('active', 'suspect', 'dead', 'blocked')}
    for status, n in conn.execute('SELECT status, count(*) FROM domain GROUP BY 1'):
        if status in by_status:
            by_status[status] = n
    egress = conn.execute('SELECT egress_region FROM run ORDER BY started_at DESC LIMIT 1').fetchone()
    egress = (egress[0] or 'cn') if egress else 'cn'
    doc = {
        'schema': 'cnstream/public/v1',
        'generatedAt': NOW,
        'egressRegion': egress,
        'counts': counts,
        'channels': channels,
        'domains': {'total': counts['domains'], 'byStatus': by_status},
    }
    validate(doc, ROOT / 'schemas/streams-public.schema.json')
    body = json.dumps(doc, ensure_ascii=False)
    assert "://" not in body, "公开产物不得包含 URL"
    path = out_dir / 'streams.public.json'
    path.write_text(json.dumps(doc, ensure_ascii=False, indent=2), encoding='utf-8')
    return path, len(channels)


def export_vod_sites(conn, out_dir):
    run_id = conn.execute('SELECT run_id FROM run ORDER BY started_at DESC LIMIT 1').fetchone()
    run_id = run_id[0] if run_id else 'unknown'
    sites = []
    for source_id, api_base, classes, total, last_update, checked_at, status, note in conn.execute('''
            SELECT d.source_id, d.api_base, d.classes, d.total, d.last_update, d.checked_at, d.status, d.note
            FROM vod_site d ORDER BY d.source_id'''):
        if not api_base or not api_base.startswith(('http://', 'https://')):
            continue
        item = {
            'sourceId': source_id,
            'apiBase': api_base,
            'checkedAt': checked_at or NOW,
            'status': map_status(status),
        }
        try:
            parsed = json.loads(classes) if classes else None
            if isinstance(parsed, list):
                item['classes'] = parsed
        except (ValueError, TypeError):
            pass
        if total is not None:
            item['total'] = int(total)
        if last_update:
            item['lastUpdate'] = str(last_update)
        m = re.search(r'ttfb_ms=(\d+)', note or '')
        if m:
            item['ttfbMs'] = int(m.group(1))
        sites.append(item)
    doc = {'schema': 'cnstream/vod-sites/v1', 'generatedAt': NOW, 'runId': run_id, 'sites': sites}
    validate(doc, ROOT / 'schemas/vod-sites.schema.json')
    path = out_dir / 'vod-sites.json'
    path.write_text(json.dumps(doc, ensure_ascii=False, indent=2), encoding='utf-8')
    return path, len(sites)


def validate(doc, schema_path):
    schema = json.loads(schema_path.read_text(encoding='utf-8'))
    jsonschema.Draft202012Validator(schema).validate(doc)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument('--db', default=str(ROOT / 'data' / 'state.db'))
    ap.add_argument('--out', default=str(ROOT / 'out'))
    ap.add_argument('--anchor', default=str(ROOT / 'config' / 'anchor' / 'cnrtinfos.json'))
    args = ap.parse_args()
    out_dir = pathlib.Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)
    anchor = {}
    anchor_path = pathlib.Path(args.anchor)
    if anchor_path.exists():
        for ch in json.loads(anchor_path.read_text(encoding='utf-8')).get('channels', []):
            anchor[ch['id']] = ch
    conn = sqlite3.connect(f'file:{pathlib.Path(args.db).as_posix()}?mode=ro', uri=True)
    path, n = export_public(conn, out_dir, anchor)
    print('wrote %s（%d 个频道）' % (path, n))
    path, n = export_vod_sites(conn, out_dir)
    print('wrote %s（%d 个站点）' % (path, n))
    conn.close()
    return 0


if __name__ == '__main__':
    sys.exit(main())