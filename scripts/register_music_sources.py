#!/usr/bin/env python3
"""把音乐点播平台登记进 source 表（type=music，网站级，不存曲目）。"""
import sqlite3, sys, time, pathlib
import yaml

sys.stdout.reconfigure(encoding='utf-8', errors='replace')
ROOT = pathlib.Path(__file__).resolve().parent.parent
DOC = yaml.safe_load((ROOT / 'catalog/music-platforms.yaml').read_text(encoding='utf-8'))
NOW = time.strftime('%Y-%m-%dT%H:%M:%S+08:00')
SITE = {'netease': 'https://music.163.com/', 'qq': 'https://y.qq.com/',
        'kugou': 'https://www.kugou.com/', 'kuwo': 'https://www.kuwo.cn/',
        'migu': 'https://music.migu.cn/', 'qianqian': 'https://music.taihe.com/',
        'qishui': 'https://qishui.douyin.com/', 'bilibili': 'https://www.bilibili.com/'}
conn = sqlite3.connect(ROOT / 'data/state.db')
SQL = ('INSERT INTO source(source_id,name,url,type,kind,origin,priority,license,robots,enabled,'
       'scope_hint,expect_format,added_at,last_status,note) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) '
       'ON CONFLICT(source_id) DO UPDATE SET name=excluded.name,note=excluded.note,'
       'last_status=excluded.last_status')
n = 0
for p in DOC['platforms']:
    sid = 'music-' + p['id']
    note = '音乐点播平台 status=%s 搜索=%s 歌单=%s 下载=%s' % (
        p['status'], (p.get('search') or '-')[:110], (p.get('playlist') or '-')[:70],
        (p.get('download') or '-')[:90])
    conn.execute(SQL, (sid, p['name'], SITE.get(p['id'], 'https://example.invalid/'),
                       'music', 'json', 'commercial', 'p2', 'unknown', 'respect', 0,
                       'cn', 'api', NOW, p['status'], note))
    n += 1
conn.commit()
print('registered:', n)
print('music in db:', conn.execute("select count(*) from source where type='music'").fetchone()[0])