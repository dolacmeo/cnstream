#!/usr/bin/env python3
'''把 catalog/live-verify.json 的实测结果合并进 catalog/live-platforms.yaml（清单 S-4）。

只增字段：implemented / last_verified_at / verify_method / last_error。
不改既有段落顺序，不删除任何平台；status 只在实测成功时升为 verified。
用法：python scripts/apply_live_verify.py [--verify catalog/live-verify.json]
'''
import argparse
import datetime as dt
import json
import pathlib
import re
import sys

import yaml

sys.stdout.reconfigure(encoding='utf-8', errors='replace')
ROOT = pathlib.Path(__file__).resolve().parent.parent
CATALOG = ROOT / 'catalog' / 'live-platforms.yaml'
MANAGED_KEYS = ('implemented', 'supported', 'verified_resolve', 'last_verified_at', 'verify_method', 'last_error')

# 代码已实现 list+resolve 的平台；其余三条只有历史样本、未实现。
SUPPORTED = {'bilibili', 'huya', 'douyu', 'kuaishou', 'cc', 'yy', 'laifeng', 'inke', 'acfun', 'douyin'}


def one_line(text: str) -> str:
    """单行化：错误信息里的换行与双引号会破坏 YAML。"""
    flat = ' '.join(str(text).split())
    return flat.replace('"', "'")[:220]


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument('--verify', default=str(ROOT / 'catalog' / 'live-verify.json'))
    args = ap.parse_args()
    verify_path = pathlib.Path(args.verify)
    if not verify_path.exists():
        print('缺少 %s：先跑 cnstream-server verify' % verify_path, file=sys.stderr)
        return 1
    doc = json.loads(verify_path.read_text(encoding='utf-8'))
    records = {r['platform']: r for r in doc.get('platforms', [])}
    text = CATALOG.read_text(encoding='utf-8')
    data = yaml.safe_load(text)
    changed = 0
    for p in data.get('platforms', []):
        rid = p['id']
        rec = records.get(rid)
        if not rec:
            continue
        supported = rid in SUPPORTED
        p['supported'] = supported
        p['implemented'] = supported
        p['verified_resolve'] = bool(rec.get('list_ok') and rec.get('resolve_ok'))
        p['last_verified_at'] = rec.get('verified_at')
        p['verify_method'] = 'cli:cnstream-server verify'
        if rec.get('resolve_ok'):
            p['status'] = 'verified'
            p.pop('last_error', None)
        else:
            p['status'] = 'failed-verify'
            p['last_error'] = one_line(rec.get('error') or 'list failed')
        changed += 1
    data['updated'] = dt.date.today().isoformat()
    # 只在字段层面更新：用手工拼装保持文件头注释与段落顺序。
    lines = text.splitlines()
    out, current = [], None
    for line in lines:
        if line.startswith('  - id: '):
            current = line.split(':', 1)[1].strip()
        rec = records.get(current) if current else None
        if rec and any(line.startswith('    ' + key + ':') for key in MANAGED_KEYS):
            continue  # 由本脚本重写，保证可重复运行
        if rec and line.startswith('    status: '):
            # 实测失败的平台不再保留 verified（S-4：catalog 的 verified 与实测一致）。
            out.append('    status: %s' % ('verified' if rec.get('resolve_ok') else 'failed-verify'))
            indent = '    '
            supported = (current in SUPPORTED)
            out.append('%ssupported: %s' % (indent, 'true' if supported else 'false'))
            out.append('%simplemented: %s' % (indent, 'true' if supported else 'false'))
            out.append('%sverified_resolve: %s' % (indent, 'true' if (rec.get('list_ok') and rec.get('resolve_ok')) else 'false'))
            out.append('%slast_verified_at: "%s"' % (indent, rec.get('verified_at')))
            out.append('%sverify_method: cli:cnstream-server verify' % indent)
            if not rec.get('resolve_ok'):
                out.append('%slast_error: "%s"' % (indent, one_line(rec.get('error') or 'list failed')))
            continue
        out.append(line)
    new_text = '\n'.join(out) + '\n'
    # 未实现的三条平台（无实测记录）也要有 supported / verified_resolve 字段。
    for unsupported in ('kugou', 'showself', 'migu'):
        pattern = re.compile(r'(  - id: ' + unsupported + r'\n    name: [^\n]+\n    status: [^\n]+\n)(.*?)(\n  - id: |\Z)', re.S)
        m = pattern.search(new_text)
        if not m:
            continue
        if 'supported:' in m.group(2):
            continue
        fields = '    supported: false\n    implemented: false\n    verified_resolve: false\n    verify_method: none\n'
        new_text = new_text[:m.start(2)] + fields + m.group(2) + new_text[m.end(2):]
    CATALOG.write_text(new_text, encoding='utf-8')
    print('catalog 已更新 %d 个平台' % changed)
    return 0


if __name__ == '__main__':
    sys.exit(main())