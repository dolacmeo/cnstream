#!/usr/bin/env python3
"""清理目录文件里带时效的签名/令牌值：把真实值替换成 REDACTED。

保留字段名与结构（它们是接口事实），只抹掉值；项目规则：不存带时效的签名快照。
"""
import re
import sys
import pathlib

sys.stdout.reconfigure(encoding='utf-8', errors='replace')
ROOT = pathlib.Path(__file__).resolve().parent.parent

KEYS = r'(?:token|wsSecret|wsTime|txSecret|txTime|sign|signature|auth|AuthInfo|k|Secret|vkey)'
PAT = re.compile(r'(' + KEYS + r'=)([A-Za-z0-9_\-\.%]{16,})', re.I)

changed = []
for f in list((ROOT / 'catalog').glob('*.json')) + list((ROOT / 'catalog').glob('*.yaml')):
    text = f.read_text(encoding='utf-8', errors='ignore')
    new = PAT.sub(lambda m: m.group(1) + 'REDACTED', text)
    if new != text:
        f.write_text(new, encoding='utf-8')
        changed.append((f.name, len(PAT.findall(text))))

for name, n in changed:
    print('scrubbed %-34s %d 处' % (name, n))
print('共清理 %d 个文件' % len(changed))