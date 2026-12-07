#!/usr/bin/env python3
'''把各平台的请求头策略写进 config/sources.d（清单 S-2 的「每个平台请求头策略可见」）。

口径 A（docs/compliance.md §2）：只写浏览器访问平台公开页面时会自然发送的 Referer / UA，
不写 Cookie、票据或任何签名。字段与 core 的 RequestProfile 一致。
用法：python scripts/set_request_profiles.py（可重复运行，幂等）
'''
import pathlib
import re
import sys

sys.stdout.reconfigure(encoding='utf-8', errors='replace')
ROOT = pathlib.Path(__file__).resolve().parent.parent

UA = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36'
MUA = 'Mozilla/5.0 (Linux; Android 11) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36'

PROFILES = {
    'live-bilibili': ('https://live.bilibili.com/', UA),
    'live-huya': ('https://www.huya.com/', UA),
    'live-douyu': ('https://www.douyu.com/', MUA),
    'live-kuaishou': ('https://live.kuaishou.com/', UA),
    'live-cc': ('https://cc.163.com/', UA),
    'live-yy': ('https://www.yy.com/', MUA),
    'live-laifeng': ('https://www.laifeng.com/', UA),
    'live-inke': ('https://www.inke.cn/', MUA),
    'live-acfun': ('https://live.acfun.cn/', UA),
    'live-douyin': ('https://live.douyin.com/', UA),
    'live-kugou': ('https://fanxing.kugou.com/', UA),
    'live-showself': ('https://www.showself.com/', UA),
    'live-migu': ('https://www.miguvideo.com/', UA),
    'music-netease': ('https://music.163.com/', UA),
    'music-qq': ('https://y.qq.com/', UA),
    'music-kugou': ('http://m.kugou.com/', MUA),
    'music-kuwo': ('http://www.kuwo.cn/', UA),
}


def block(src: str, source_id: str):
    pattern = re.compile(r'^- source_id: ' + re.escape(source_id) + r'$(.*?)(?=^- source_id: |\Z)', re.M | re.S)
    return pattern.search(src)


def inject(text: str, source_id: str, referer: str, ua: str) -> tuple[str, bool]:
    m = block(text, source_id)
    if not m:
        return text, False
    body = m.group(1)
    if 'request_profile:' in body:
        return text, False
    lines = ['  request_profile:', '    referer: %s' % referer, '    user_agent: %s' % ua]
    insert_at = m.start(1) + body.find('  added_at:')
    if body.find('  added_at:') < 0:
        insert_at = m.end(1)
    return text[:insert_at] + '\n'.join(lines) + '\n' + text[insert_at:], True


def main() -> int:
    changed = 0
    for name in ('30-live.yaml', '50-music.yaml'):
        path = ROOT / 'config' / 'sources.d' / name
        text = path.read_text(encoding='utf-8')
        for source_id, (referer, ua) in PROFILES.items():
            text, did = inject(text, source_id, referer, ua)
            changed += 1 if did else 0
        path.write_text(text, encoding='utf-8')
    print('request_profile 写入 %d 条' % changed)
    return 0


if __name__ == '__main__':
    sys.exit(main())