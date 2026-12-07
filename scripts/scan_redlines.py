#!/usr/bin/env python3
"""红线扫描：提交前/发布前扫「不该出现的东西」。

检查项：
  1. 公开产物里出现域名或 IP（应只在 private 产物里）
  2. VOD / 短剧产物里出现播放地址（.m3u8 / .mp4 / playUrl）
  3. 任何文件里出现明文凭据样式（sk- / ghp_ / AKIA / password= / token=）
  4. scripts/vendor/ 出现非白名单文件（只允许 MIT 的 douyin_login.py）

用法：python scripts/scan_redlines.py    （有命中则退出码 1）
"""
import re
import sys
import pathlib

sys.stdout.reconfigure(encoding='utf-8', errors='replace')
ROOT = pathlib.Path(__file__).resolve().parent.parent

DOMAIN = re.compile(r'(?<![\w.-])(?:[a-z0-9-]+\.)+(?:com|cn|net|org|tv|cc|io|xyz|top|ai|fit)(?![\w.-])', re.I)
# 锚点频道 id 本身就是域名形态（如 cctv1.cn）；公开产物里的 channelId 是身份键，不是流地址。
# 扫描域名前先把已登记的锚点 id 从文本里去掉，避免把频道 id 误判成域名泄漏。
ANCHOR_IDS = set()
_anchor = ROOT / 'config' / 'anchor' / 'cnrtinfos.json'
if _anchor.exists():
    import json as _json
    for _ch in _json.loads(_anchor.read_text(encoding='utf-8')).get('channels', []):
        if _ch.get('id'):
            ANCHOR_IDS.add(_ch['id'])
PLAY = re.compile(r'\.m3u8|\.mp4|playUrl|play_url|streamUrl|vod_play_url', re.I)
SECRET_A = r'sk-[A-Za-z0-9]{16,}|ghp_[A-Za-z0-9]{20,}|github_pat_|AKIA[0-9A-Z]{16}'
SECRET_B = r'(?:password|passwd|secret|token|api[_-]?key)[ \t]*[=:][ \t]*[^\s]{8,}'
SECRET = re.compile('(' + SECRET_A + '|' + SECRET_B + ')', re.I)
PLACEHOLDER = re.compile(r'%(?:s|d)|\{\{SECRET_|REDACTED|<[A-Za-z_]+>|environ', re.I)
VENDOR_ALLOWED = {'douyin_login.py'}

problems = []


def scan_file(path, checks):
    try:
        text = path.read_text(encoding='utf-8', errors='ignore')
    except OSError:
        return
    # Anchor channel ids are identity keys, not stream domains.
    for anchor_id in ANCHOR_IDS:
        if anchor_id in text:
            text = text.replace(anchor_id, '""')
    for name, rx, msg in checks:
        for m in rx.finditer(text):
            hit = m.group(0)
            if PLACEHOLDER.search(hit):
                continue
            problems.append((str(path.relative_to(ROOT)), name, hit[:60]))
            break


def main():
    for pat, checks in (
        ('out/*.public.json', [('domain', DOMAIN, '公开产物含域名')]),
        ('out/vod-sites.json', [('playurl', PLAY, 'vod 产物含播放地址')]),
        ('catalog/vod-shortdrama-streams.json', [('playurl', PLAY, '短剧产物含播放地址')]),
    ):
        for f in ROOT.glob(pat):
            scan_file(f, checks)

    for sub in ('scripts', 'docs', 'config', 'catalog', 'schemas', 'data'):
        base = ROOT / sub
        if not base.exists():
            continue
        for f in base.rglob('*'):
            if f.is_file() and f.suffix in {'.py', '.md', '.yaml', '.yml', '.json', '.sql', '.toml'}:
                if 'vendor' in f.parts or f.name in {'scan_redlines.py', 'scrub_catalog.py'}:
                    continue
                scan_file(f, [('secret', SECRET, '疑似明文凭据')])

    vend = ROOT / 'scripts/vendor'
    if vend.exists():
        for f in vend.glob('*.py'):
            if f.name not in VENDOR_ALLOWED:
                problems.append(('scripts/vendor/' + f.name, 'vendor', '非白名单文件（仅 MIT 可入库）'))

    if not problems:
        print('红线扫描通过：无域名泄漏、无播放地址、无明文凭据、vendor 仅白名单')
        return 0
    for path, kind, hit in problems:
        print('%-4s %-52s %-8s %s' % ('FAIL', path, kind, hit))
    print('\n%d 处命中' % len(problems))
    return 1


if __name__ == '__main__':
    sys.exit(main())