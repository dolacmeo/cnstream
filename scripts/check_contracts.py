#!/usr/bin/env python3
'''契约自检：词表、DDL、产物 Schema 三者是否一致且可执行。

跑法： python scripts/check_contracts.py
覆盖：YAML 可解析 / taxonomy 与 schema 枚举一致 / DDL 可建库 / CHECK 约束生效 /
      sources.yaml 通过 schema / public 产物拒绝 URL 与域名 / vod 产物拒绝播放地址。
'''
import json, sqlite3, sys, pathlib

sys.stdout.reconfigure(encoding='utf-8', errors='replace')

import yaml
from jsonschema import Draft202012Validator

ROOT = pathlib.Path(__file__).resolve().parent.parent
checks = []

def check(name, fn):
    try:
        fn()
        checks.append((name, 'ok', ''))
    except Exception as exc:  # noqa: BLE001
        checks.append((name, 'FAIL', '%s: %s' % (type(exc).__name__, exc)))

tax = yaml.safe_load((ROOT / 'catalog/taxonomy.yaml').read_text(encoding='utf-8'))
settings = yaml.safe_load((ROOT / 'config/settings.yaml').read_text(encoding='utf-8'))
sources = yaml.safe_load((ROOT / 'catalog/sources.yaml').read_text(encoding='utf-8'))

def t_versions():
    assert tax['schema'] == 'cnstream/taxonomy/v1'
    assert settings['schema'] == 'cnstream/settings/v1'
    assert sources['schema'] == 'cnstream/sources/v1'

def t_settings():
    d = settings['domain']
    assert d['suspect_after_days'] == 7, d
    assert d['dead_after_days'] == 14, d
    assert d['authoritative_region'] == 'cn'

def t_sources_schema():
    sc = json.loads((ROOT / 'schemas/sources.schema.json').read_text(encoding='utf-8'))
    Draft202012Validator.check_schema(sc)
    Draft202012Validator(sc).validate(sources)

def t_all_schemas_valid():
    for p in (ROOT / 'schemas').glob('*.json'):
        sc = json.loads(p.read_text(encoding='utf-8'))
        Draft202012Validator.check_schema(sc)

def t_enum_consistency():
    pairs = [
        ('streams-private.schema.json', 'type', 'type'),
        ('streams-private.schema.json', 'origin', 'origin'),
        ('streams-private.schema.json', 'priority', 'priority'),
        ('streams-private.schema.json', 'domainStatus', 'domain_status'),
    ]
    priv = json.loads((ROOT / 'schemas/streams-private.schema.json').read_text(encoding='utf-8'))
    props = {}
    props.update(priv['properties']['sources']['items']['properties'])
    props.update(priv['properties']['streams']['items']['properties'])
    props.update(priv['properties']['domains']['items']['properties'])
    for _, prop, enum_key in pairs:
        actual = set(props[prop]['enum'])
        expected = set(tax['enums'][enum_key])
        assert actual <= expected, (prop, actual - expected)

def t_ddl():
    conn = sqlite3.connect(':memory:')
    conn.executescript((ROOT / 'data/schema.sql').read_text(encoding='utf-8'))
    tables = {r[0] for r in conn.execute("SELECT name FROM sqlite_master WHERE type IN ('table','view')")}
    need = {'source','run','fetch','entry','stream','stream_source','stream_channel',
            'domain','domain_check','domain_event','domain_blacklist','unmatched','vod_site',
            'v_stream_domain','meta'}
    assert need <= tables, need - tables
    # CHECK 约束真的生效
    conn.execute("INSERT INTO domain(domain,first_seen,last_seen,status,status_changed_at) "
                 "VALUES('example.invalid','2026-12-04T00:00:00+08:00','2026-12-04T00:00:00+08:00','active','2026-12-04T00:00:00+08:00')")
    try:
        conn.execute("INSERT INTO domain(domain,first_seen,last_seen,status,status_changed_at) "
                     "VALUES('bad.invalid','x','x','zombie','x')")
        raise AssertionError('domain.status CHECK 未生效')
    except sqlite3.IntegrityError:
        pass
    conn.execute("INSERT INTO stream(stream_key,url_norm,url_example,scheme,host,domain,path,type,first_seen,last_seen) "
                 "VALUES('0123456789abcdef','http://example.invalid/a.m3u8','http://example.invalid/a.m3u8','http','example.invalid','example.invalid','/a.m3u8','iptv','x','x')")
    try:
        conn.execute("INSERT INTO stream(stream_key,url_norm,url_example,scheme,host,domain,path,type,first_seen,last_seen) "
                     "VALUES('fedcba9876543210','u','u','http','example.invalid','example.invalid','/b','nosuchtype','x','x')")
        raise AssertionError('stream.type CHECK 未生效')
    except sqlite3.IntegrityError:
        pass
    conn.close()

PUBLIC = {
    'schema': 'cnstream/public/v1',
    'generatedAt': '2026-12-04T03:10:00+08:00',
    'egressRegion': 'cn',
    'counts': {'sources': 2, 'entries': 2111, 'streams': 1800, 'domains': 120, 'mappedChannels': 640},
    'channels': [{'channelId': 'cctv1.cn', 'mediaType': 'tv', 'name': 'CCTV-1 综合',
                  'mediaTypeHint': 'tv', 'hasSource': True, 'streamCount': 3, 'lastSeen': '2026-12-04T03:00:00+08:00'}],
    'domains': {'total': 120, 'byStatus': {'active': 100, 'suspect': 12, 'dead': 6, 'blocked': 2}},
}

def t_public_ok():
    sc = json.loads((ROOT / 'schemas/streams-public.schema.json').read_text(encoding='utf-8'))
    doc = json.loads(json.dumps(PUBLIC))
    doc['channels'][0].pop('mediaTypeHint')  # 多余字段本应被 additionalProperties 拒绝，先去掉以验证正常路径
    Draft202012Validator(sc).validate(doc)
    bad = json.loads(json.dumps(PUBLIC))
    bad['channels'][0].pop('mediaTypeHint')
    bad['channels'][0]['domain'] = 'example.invalid'
    try:
        Draft202012Validator(sc).validate(bad)
        raise AssertionError('public 产物允许了 domain 字段')
    except Exception:
        pass

def t_vod_ok():
    sc = json.loads((ROOT / 'schemas/vod-sites.schema.json').read_text(encoding='utf-8'))
    ok = {'schema': 'cnstream/vod-sites/v1', 'generatedAt': '2026-12-04T03:10:00+08:00', 'runId': 'r1',
          'sites': [{'sourceId': 'community-vod-a', 'apiBase': 'https://example.invalid/api.php/provide/vod/',
                     'classes': ['电影', '剧集'], 'total': 1200, 'lastUpdate': '2026-12-03',
                     'checkedAt': '2026-12-04T04:30:00+08:00', 'status': 'ok', 'ttfbMs': 180}]}
    Draft202012Validator(sc).validate(ok)
    bad = json.loads(json.dumps(ok))
    bad['sites'][0]['playUrl'] = 'https://example.invalid/x.m3u8'
    try:
        Draft202012Validator(sc).validate(bad)
        raise AssertionError('vod 产物允许了 playUrl 字段')
    except Exception:
        pass


# ---- 嵌入消费契约（docs/embedding.md，清单 S-12） ----

def t_embedding_contract():
    """doplayer 只读依赖的表与列必须在 data/schema.sql 里定义。"""
    conn = sqlite3.connect(':memory:')
    conn.executescript((ROOT / 'data/schema.sql').read_text(encoding='utf-8'))
    tables = {r[0] for r in conn.execute("SELECT name FROM sqlite_master WHERE type IN ('table','view')")}
    need_tables = {'source', 'stream', 'stream_source', 'stream_channel', 'vod_site', 'probe', 'probe_history'}
    assert need_tables <= tables, need_tables - tables
    columns = {
        'source': {'enabled', 'license', 'robots', 'origin', 'tier', 'added_at', 'last_ok_at'},
        'stream': {'stream_key', 'url_norm', 'type', 'protocol', 'codec', 'quality', 'last_ok_at'},
        'stream_source': {'stream_key', 'source_id', 'first_seen', 'last_seen', 'last_ok_at'},
        'stream_channel': {'stream_key', 'channel_id', 'media_type', 'evidence', 'score', 'mapped_at'},
        'vod_site': {'source_id', 'api_base', 'status', 'last_ok_at', 'checked_at'},
        'probe': {'stream_key', 'ok', 'checked_at', 'protocol', 'codec', 'resolution', 'browser_playable'},
        'probe_history': {'stream_key', 'checked_at', 'ok'},
    }
    for table, need in columns.items():
        actual = {r[1] for r in conn.execute('PRAGMA table_info(%s)' % table)}
        assert need <= actual, (table, need - actual)
    meta = dict(conn.execute('SELECT key, value FROM meta'))
    assert meta.get('schema_version') == 'cnstream/db/v1', meta
    assert 'schema_extensions' in meta, '缺少 meta.schema_extensions'
    conn.close()


# ---- catalog 与实测一致（清单 S-4/S-11） ----

def t_live_catalog_consistency():
    """live-platforms.yaml 的 implemented/status 必须与 cnstream-server verify 的实测记录一致。"""
    import yaml
    catalog = yaml.safe_load((ROOT / 'catalog/live-platforms.yaml').read_text(encoding='utf-8'))
    verify_path = ROOT / 'catalog/live-verify.json'
    assert verify_path.is_file(), '缺少 catalog/live-verify.json（跑 cnstream-server verify）'
    verify = json.loads(verify_path.read_text(encoding='utf-8'))
    by_id = {p['id']: p for p in catalog['platforms']}
    records = verify.get('platforms', [])
    assert records, 'live-verify.json 没有记录'
    for rec in records:
        entry = by_id.get(rec['platform'])
        assert entry is not None, ('catalog 缺少平台', rec['platform'])
        ok = bool(rec.get('list_ok') and rec.get('resolve_ok'))
        assert entry.get('supported') is True, (rec['platform'], 'supported 应为 true')
        assert entry.get('implemented') is True, (rec['platform'], 'implemented（代码实现）应为 true')
        assert bool(entry.get('verified_resolve')) == ok, (
            rec['platform'], 'verified_resolve 与实测不一致', entry.get('verified_resolve'), ok)
        expected_status = 'verified' if rec.get('resolve_ok') else 'failed-verify'
        assert entry.get('status') == expected_status, (
            rec['platform'], 'status 与实测不一致', entry.get('status'), expected_status)
    for unsupported in ('kugou', 'showself', 'migu'):
        entry = by_id.get(unsupported)
        assert entry is not None, ('catalog 缺少平台', unsupported)
        assert entry.get('supported') is False and entry.get('implemented') is False, (unsupported, 'supported/implemented 应为 false')
        assert entry.get('verified_resolve') is False, (unsupported, 'verified_resolve 应为 false')


# ---- 提交的 state.db 与 schema/文档一致（S-12/S-18） ----

def t_db_files():
    """提交的 data/state.db 必须包含文档承诺的扩展列，meta 记下每一批加法。"""
    db = ROOT / 'data/state.db'
    if not db.exists():
        return
    conn = sqlite3.connect(f'file:{db.as_posix()}?mode=ro', uri=True)
    try:
        source_cols = {r[1] for r in conn.execute('PRAGMA table_info(source)')}
        probe_cols = {r[1] for r in conn.execute('PRAGMA table_info(probe)')}
        meta = dict(conn.execute('SELECT key, value FROM meta'))
        assert 'request_profile' in source_cols, 'state.db 缺 source.request_profile（跑 scripts/migrate_v1_extensions.py）'
        assert {'protocol', 'codec', 'resolution', 'browser_playable'} <= probe_cols, 'state.db 缺 probe 新列'
        assert 'request_profile' in meta.get('schema_extensions', ''), 'meta.schema_extensions 未记录 request_profile'
        assert meta.get('schema_version') == 'cnstream/db/v1', meta
    finally:
        conn.close()


# ---- 项目规则 1/2/3 的契约检查 ----

def t_provenance_columns():
    conn = sqlite3.connect(':memory:')
    conn.executescript((ROOT / 'data/schema.sql').read_text(encoding='utf-8'))
    need = {
        'source': {'added_at', 'last_ok_at'},
        'stream': {'first_seen', 'last_ok_at'},
        'stream_source': {'source_id', 'first_seen', 'last_ok_at'},
        'vod_site': {'last_ok_at'},
        'entry': {'source_id'},
    }
    for table, cols in need.items():
        actual = {r[1] for r in conn.execute('PRAGMA table_info(%s)' % table)}
        missing = cols - actual
        assert not missing, (table, missing)
    conn.close()


def t_shortdrama_clean():
    p = ROOT / 'catalog/vod-shortdrama-streams.json'
    if not p.exists():
        return
    doc = json.loads(p.read_text(encoding='utf-8'))
    assert doc.get('schema') == 'cnstream/vod-shortdrama-streams/v1'
    body = json.dumps(doc, ensure_ascii=False)
    for bad in ('.m3u8', '.mp4', 'playUrl', 'play_url', 'streamUrl'):
        assert bad not in body, ('短剧产物含播放地址字段: %s' % bad)


def t_anchor():
    """锚点与 source.json 必须自洽（规则 2：数据可回溯）。"""
    import hashlib
    anchor = ROOT / 'config' / 'anchor' / 'cnrtinfos.json'
    source = ROOT / 'config' / 'anchor' / 'source.json'
    assert anchor.is_file(), 'config/anchor/cnrtinfos.json 缺失（跑 scripts/import_cnrtinfos.py）'
    assert source.is_file(), 'config/anchor/source.json 缺失（跑 scripts/import_cnrtinfos.py）'
    raw = anchor.read_bytes()
    doc = json.loads(raw)
    meta = json.loads(source.read_text(encoding='utf-8'))
    assert doc['schema'] == 'cnrtinfos/v1', doc.get('schema')
    channels = doc['channels']
    assert len(channels) >= 500, len(channels)
    assert meta['schema'] == 'cnstream/anchor-source/v1', meta.get('schema')
    assert hashlib.sha256(raw).hexdigest() == meta['anchorSha256'], '锚点 sha256 与 source.json 不一致（手改过锚点？）'
    assert meta['channels']['total'] == len(channels), (meta['channels']['total'], len(channels))
    ids = [c['id'] for c in channels]
    assert len(ids) == len(set(ids)), '锚点 id 有重复'
    numbers = [c['number'] for c in channels]
    assert len(numbers) == len(set(numbers)), '锚点台号有重复'


def t_rules_docs():
    rules = (ROOT / 'docs/rules.md').read_text(encoding='utf-8')
    refs = (ROOT / 'docs/REFERENCES.md').read_text(encoding='utf-8')
    for kw in ('录入时间', '最后可用时间', '来源', 'GPL'):
        assert kw in rules, ('rules.md 缺 %s' % kw)
    for kw in ('wbt5/real-url', 'ihmily/streamget', 'develop202/migu_video', 'bowin6699/migu-live'):
        assert kw in refs, ('REFERENCES.md 缺 %s' % kw)
    # vendor 里的每个文件都必须在 REFERENCES 里登记
    ALLOWED = {'douyin_login.py'}  # 仅 MIT；GPL 逐字拷贝禁止入库
    for f in (ROOT / 'scripts/vendor').glob('*.py'):
        assert f.name in ALLOWED, ('vendor/%s 不在允许清单（仅 MIT 代码可逐字拷贝）' % f.name)
        assert f.name in refs, ('REFERENCES.md 未登记 vendor/%s' % f.name)


for name, fn in [
    ('provenance 字段齐全（规则1/2）', t_provenance_columns),
    ('嵌入消费契约（S-12）', t_embedding_contract),
    ('提交库与契约一致（S-18）', t_db_files),
    ('catalog 与实测一致（S-4/S-11）', t_live_catalog_consistency),
    ('锚点与 source.json 自洽', t_anchor),
    ('规则与引用文档齐全（规则3）', t_rules_docs),
    ('短剧产物零播放地址', t_shortdrama_clean),
]:
    check(name, fn)

for name, fn in [
    ('YAML 版本行', t_versions),
    ('域名阈值 7/14 + 权威地区 cn', t_settings),
    ('sources.yaml 通过 Schema', t_sources_schema),
    ('全部产物 Schema 自身合法', t_all_schemas_valid),
    ('schema enums subset of taxonomy', t_enum_consistency),
    ('DDL 可建库 + CHECK 生效', t_ddl),
    ('public 产物零域名', t_public_ok),
    ('vod 产物零播放地址', t_vod_ok),
]:
    check(name, fn)

failed = 0
for name, state, msg in checks:
    print('%-4s %s%s' % (state, name, ('  <- ' + msg) if msg else ''))
    failed += state != 'ok'
print('\n%d/%d 通过' % (len(checks) - failed, len(checks)))
sys.exit(1 if failed else 0)