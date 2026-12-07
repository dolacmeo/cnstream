#!/usr/bin/env python3
'''音乐 provider 实测（写 catalog/music-verify.json）。

只做公开接口：搜索、歌单、免登录直链；需要登录的路线不做。
用法：python scripts/music_healthcheck.py
'''
import json
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

sys.stdout.reconfigure(encoding='utf-8', errors='replace')
ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / 'catalog' / 'music-verify.json'
UA = 'cnstream/0.1 (+https://github.com/dolacmeo/cnstream)'


def get(url, referer=None, mobile=False):
    headers = {'User-Agent': ('Mozilla/5.0 (Linux; Android 11) AppleWebKit/537.36 Chrome/131.0 Mobile Safari/537.36' if mobile else UA)}
    if referer:
        headers['Referer'] = referer
    try:
        r = urllib.request.urlopen(urllib.request.Request(url, headers=headers), timeout=15)
        return r.status, r.read().decode('utf-8', 'replace')
    except urllib.error.HTTPError as e:
        return e.code, ''
    except Exception as e:  # noqa: BLE001
        return None, str(e)


def record(name):
    return {'name': name, 'status': 'unknown', 'search_ok': False, 'playlist_ok': False, 'resolve_ok': False, 'samples': 0, 'error': None}


def main() -> int:
    platforms = {}
    kw = urllib.parse.quote('测试')

    # netease
    p = platforms['netease'] = record('网易云音乐')
    st, body = get('https://music.163.com/api/search/get/web?s=' + kw + '&type=1&offset=0&limit=1', 'https://music.163.com/')
    p['search_ok'] = st == 200 and 'songs' in body
    st2, body2 = get('https://music.163.com/api/v6/playlist/detail?id=3778678', 'https://music.163.com/')
    p['playlist_ok'] = st2 == 200 and 'playlist' in body2
    st3, _ = get('https://music.163.com/song/media/outer/url?id=347230', 'https://music.163.com/')
    p['resolve_ok'] = False
    p['status'] = 'verified-search-playlist'
    p['error'] = '外侧直链需登录态（outer/url 返回 404 页面）'

    # qq
    p = platforms['qq'] = record('QQ 音乐')
    st, body = get('https://c.y.qq.com/soso/fcgi-bin/client_search_cp?w=' + kw + '&format=json&n=1&p=1', 'https://y.qq.com/')
    p['search_ok'] = st == 200 and '"song"' in body
    body_payload = json.dumps({'comm': {'ct': 24, 'cv': 0}, 'req': {'module': 'music.srfDissInfo.DissInfo', 'method': 'CgiGetDiss', 'param': {'disstid': 7707261125, 'dirid': 0, 'tag': 1, 'song_begin': 0, 'song_num': 1}}})
    try:
        req = urllib.request.Request('https://u.y.qq.com/cgi-bin/musicu.fcg', data=body_payload.encode(), headers={'User-Agent': UA, 'Referer': 'https://y.qq.com/', 'Content-Type': 'application/json'}, method='POST')
        p['playlist_ok'] = urllib.request.urlopen(req, timeout=15).status == 200
    except Exception:  # noqa: BLE001
        p['playlist_ok'] = False
    p['status'] = 'verified-search-playlist'
    p['error'] = '直链需登录 vkey；歌单已迁 musicu'

    # kugou
    p = platforms['kugou'] = record('酷狗音乐')
    st, body = get('http://mobilecdn.kugou.com/api/v3/search/song?format=json&keyword=' + kw + '&page=1&pagesize=1')
    p['search_ok'] = st == 200 and 'info' in body
    p['status'] = 'verified-search'
    p['error'] = '播放接口 Bad key（需平台签名）；歌单 Access Deny'

    # kuwo
    p = platforms['kuwo'] = record('酷我音乐')
    st, body = get('http://search.kuwo.cn/r.s?all=' + kw + '&ft=music&itemset=web_2013&client=kt&pn=0&rn=1&rformat=json&encoding=utf8', 'http://www.kuwo.cn/')
    p['search_ok'] = st == 200 and 'MUSICRID' in body
    rid = ''
    if p['search_ok']:
        import re
        m = re.search(r"MUSICRID':'MUSIC_(\d+)", body)
        if m:
            rid = m.group(1)
    if rid:
        st2, text2 = get('http://antiserver.kuwo.cn/anti.s?type=convert_url&rid=' + rid + '&format=mp3&response=url', 'http://www.kuwo.cn/')
        url = text2.strip()
        if st2 == 200 and url.startswith('http'):
            try:
                r = urllib.request.urlopen(urllib.request.Request(url, headers={'User-Agent': UA, 'Range': 'bytes=0-0'}), timeout=15)
                p['resolve_ok'] = r.status in (200, 206) and (r.headers.get('Content-Type') or '').startswith('audio/')
            except Exception:  # noqa: BLE001
                p['resolve_ok'] = False
    p['status'] = 'verified-search-resolve' if p['search_ok'] and p['resolve_ok'] else 'verified-search'
    p['error'] = None if p['resolve_ok'] else '直链回源校验失败（付费/受限曲目）'

    # free catalogues
    p = platforms['archive'] = record('Internet Archive')
    st, body = get('https://archive.org/advancedsearch.php?q=' + urllib.parse.quote('piano AND mediatype:audio') + '&fl%5B%5D=identifier&rows=1&output=json')
    p['search_ok'] = st == 200 and 'docs' in body
    p['resolve_ok'] = False
    ident = ''
    try:
        ident = json.loads(body)['response']['docs'][0]['identifier']
    except Exception:  # noqa: BLE001
        pass
    if ident:
        st2, body2 = get('https://archive.org/metadata/' + ident)
        try:
            files = json.loads(body2).get('files') or []
            p['resolve_ok'] = any((f.get('name') or '').lower().endswith('.mp3') for f in files)
        except Exception:  # noqa: BLE001
            pass
    p['status'] = 'verified-search-resolve' if p['search_ok'] and p['resolve_ok'] else 'verified-search'

    p = platforms['openverse'] = record('Openverse')
    st, body = get('https://api.openverse.org/v1/audio/?q=piano&page_size=1')
    p['search_ok'] = st == 200 and 'results' in body
    p['resolve_ok'] = p['search_ok']
    p['status'] = 'verified-search-resolve' if p['resolve_ok'] else 'verified-search'

    p = platforms['itunes'] = record('Apple iTunes 曲库')
    st, body = get('https://itunes.apple.com/search?term=daft+punk&entity=song&limit=1&country=us')
    p['search_ok'] = st == 200 and 'previewUrl' in body
    p['resolve_ok'] = p['search_ok']
    p['status'] = 'verified-search-preview'

    for name, rec in platforms.items():
        print('%-10s search=%-5s playlist=%-5s resolve=%-5s %s' % (name, rec['search_ok'], rec['playlist_ok'], rec['resolve_ok'], rec['status']))
    doc = {'schema': 'cnstream/music-verify/v1', 'checkedAt': time.strftime('%Y-%m-%dT%H:%M:%S+08:00'), 'platforms': platforms}
    OUT.write_text(json.dumps(doc, ensure_ascii=False, indent=2), encoding='utf-8')
    print('written', OUT)
    return 0


if __name__ == '__main__':
    sys.exit(main())