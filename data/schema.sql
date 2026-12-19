-- CNStream 数据结构 v1（SQLite）。权威定义；JSON 产物字段与之对应。
-- 约定：时间一律 ISO 8601 带时区；缺失用 NULL，不用空串；多值用 JSON 数组文本。
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);

-- 源目录：一条记录 = 一个清单/接口（不是一条流）
CREATE TABLE IF NOT EXISTS source (
  source_id     TEXT PRIMARY KEY,
  name          TEXT NOT NULL,
  url           TEXT NOT NULL,
  type          TEXT NOT NULL CHECK (type IN ('iptv','radio','vod','live','music')),
  kind          TEXT NOT NULL CHECK (kind IN ('m3u','txt','pls','tvbox','maccms','html','json')),
  origin        TEXT NOT NULL CHECK (origin IN ('official','commercial','community','personal')),
  priority      TEXT NOT NULL CHECK (priority IN ('p1','p2','p3','p4')),
  license       TEXT NOT NULL DEFAULT 'unknown',
  -- 合规分级 A/B/C/D（docs/compliance.md §3）；NULL = 未评估，按 origin + license 推导
  tier          TEXT CHECK (tier IN ('A','B','C','D')),
  robots        TEXT NOT NULL DEFAULT 'respect' CHECK (robots IN ('respect','ignore')),
  -- 请求头策略 JSON（referer/origin/user_agent/extra_headers；口径 A），见 docs/compliance.md §2
  request_profile TEXT,
  enabled       INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0,1)),
  scope_hint    TEXT,
  expect_format TEXT,
  added_at      TEXT NOT NULL,              -- 录入时间（本项目首次登记该源的时点）
  last_fetch_at TEXT,
  last_ok_at    TEXT,                       -- 最后可用时间（拉取成功且解析出条目）
  last_status   TEXT,
  note          TEXT
);

-- 一次运行（用于可复现与 diff）
CREATE TABLE IF NOT EXISTS run (
  run_id        TEXT PRIMARY KEY,
  started_at    TEXT NOT NULL,
  finished_at   TEXT,
  node          TEXT,
  egress_region TEXT,
  code_version  TEXT,
  stats         TEXT
);

-- 抓取记录：每个 run 每个 source 一条，含快照路径与哈希
CREATE TABLE IF NOT EXISTS fetch (
  run_id      TEXT NOT NULL REFERENCES run(run_id),
  source_id   TEXT NOT NULL REFERENCES source(source_id),
  status      TEXT NOT NULL CHECK (status IN ('ok','http_error','timeout','parse_error','skipped')),
  http_status INTEGER,
  bytes       INTEGER,
  sha256      TEXT,
  raw_path    TEXT,
  ttfb_ms     INTEGER,
  fetched_at  TEXT NOT NULL,
  error_class TEXT,
  error_note  TEXT,
  PRIMARY KEY (run_id, source_id)
);

-- 原始条目：解析后、去重前，保留原文便于回溯
CREATE TABLE IF NOT EXISTS entry (
  entry_id       TEXT PRIMARY KEY,      -- sha1(source_id|run_id|seq)[:16]
  run_id         TEXT NOT NULL REFERENCES run(run_id),
  source_id      TEXT NOT NULL REFERENCES source(source_id),
  seq            INTEGER NOT NULL,
  name           TEXT,
  name_norm      TEXT,
  url_raw        TEXT,
  group_declared TEXT,
  tvg_id         TEXT,
  extinf         TEXT,
  tags           TEXT,                  -- JSON 数组
  -- 归一化地址键；与 stream.stream_key 同一算法。为 NULL 表示该条目没能成为 stream
  -- （境外 / 组播 / 私网 / 非法地址）。节目单与候选流都用它 join，不再用 url_raw 原文。
  stream_key     TEXT,
  created_at     TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_entry_source ON entry(source_id, run_id);
CREATE INDEX IF NOT EXISTS idx_entry_name   ON entry(name_norm);
CREATE INDEX IF NOT EXISTS idx_entry_stream ON entry(stream_key);

-- 域名表：独立列表，健康状态决定其下所有源的可信度
CREATE TABLE IF NOT EXISTS domain (
  domain            TEXT PRIMARY KEY,
  first_seen        TEXT NOT NULL,
  last_seen         TEXT NOT NULL,
  status            TEXT NOT NULL DEFAULT 'active'
                    CHECK (status IN ('active','suspect','dead','blocked')),
  status_changed_at TEXT NOT NULL,
  last_ok_at        TEXT,
  last_fail_at      TEXT,
  fail_streak_days  INTEGER NOT NULL DEFAULT 0,
  official          INTEGER NOT NULL DEFAULT 0 CHECK (official IN (0,1)),
  org_guess         TEXT,
  stream_count      INTEGER NOT NULL DEFAULT 0,
  source_count      INTEGER NOT NULL DEFAULT 0,
  note              TEXT
);

-- 逐次检查：只有 authoritative=1 的地区参与状态判定
CREATE TABLE IF NOT EXISTS domain_check (
  domain        TEXT NOT NULL REFERENCES domain(domain),
  checked_at    TEXT NOT NULL,
  region        TEXT NOT NULL CHECK (region IN ('cn','overseas')),
  authoritative INTEGER NOT NULL DEFAULT 0 CHECK (authoritative IN (0,1)),
  ok            INTEGER NOT NULL CHECK (ok IN (0,1)),
  dns_ok        INTEGER,
  http_status   INTEGER,
  ttfb_ms       INTEGER,
  error_class   TEXT,
  PRIMARY KEY (domain, checked_at, region)
);

-- 状态变更留痕（可审计、可申诉）
CREATE TABLE IF NOT EXISTS domain_event (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  domain      TEXT NOT NULL,
  at          TEXT NOT NULL,
  from_status TEXT,
  to_status   TEXT NOT NULL,
  reason      TEXT,
  evidence    TEXT
);

-- 人工黑名单：与自动 dead 区分，永不自动恢复
CREATE TABLE IF NOT EXISTS domain_blacklist (
  domain    TEXT PRIMARY KEY REFERENCES domain(domain),
  reason    TEXT NOT NULL,
  added_at  TEXT NOT NULL,
  added_by  TEXT,
  until     TEXT,
  note      TEXT
);

-- 统一流表：去重后的地址记录
CREATE TABLE IF NOT EXISTS stream (
  stream_key  TEXT PRIMARY KEY,          -- sha1(scheme|host|path|norm_query)[:16]
  url_norm    TEXT NOT NULL,
  url_example TEXT NOT NULL,
  scheme      TEXT NOT NULL,
  host        TEXT NOT NULL,
  domain      TEXT NOT NULL,
  port        INTEGER,
  path        TEXT NOT NULL,
  query_norm  TEXT,
  type        TEXT NOT NULL CHECK (type IN ('iptv','radio','vod','live','music')),
  scope       TEXT CHECK (scope IN ('national','province','city','county','hmt','overseas')),
  protocol    TEXT CHECK (protocol IN ('hls','http-flv','mpegts','dash','mp3','aac','ogg','rtmp','unknown') OR protocol IS NULL),
  codec       TEXT CHECK (codec IN ('h264','h265','avs3','mpeg2','aac','mp3','ac3','eac3','opus','unknown') OR codec IS NULL),
  quality     TEXT CHECK (quality IN ('sd','hd','fhd','uhd4k','uhd8k','unknown') OR quality IS NULL),
  tags        TEXT,                      -- JSON 数组
  first_seen  TEXT NOT NULL,
  last_seen   TEXT NOT NULL,
  last_ok_at  TEXT,                       -- 最后可用时间（最近一次采集到且校验通过）
  origin_rank INTEGER NOT NULL DEFAULT 4 CHECK (origin_rank BETWEEN 1 AND 4),
  official_corroborated INTEGER NOT NULL DEFAULT 0 CHECK (official_corroborated IN (0,1)),
  source_count INTEGER NOT NULL DEFAULT 1,
  note        TEXT
);
CREATE INDEX IF NOT EXISTS idx_stream_domain ON stream(domain);

-- 地址 × 来源（多对多）：provenance 链
CREATE TABLE IF NOT EXISTS stream_source (
  stream_key TEXT NOT NULL REFERENCES stream(stream_key),
  source_id  TEXT NOT NULL REFERENCES source(source_id),
  first_seen TEXT NOT NULL,
  last_seen  TEXT NOT NULL,
  last_ok_at TEXT,
  entry_count INTEGER NOT NULL DEFAULT 1,
  PRIMARY KEY (stream_key, source_id)
);

-- 地址 → 锚点频道（未命中不写这里，进 unmatched）
CREATE TABLE IF NOT EXISTS stream_channel (
  stream_key TEXT NOT NULL,
  channel_id TEXT NOT NULL,              -- cnrtinfos id
  media_type TEXT NOT NULL CHECK (media_type IN ('tv','radio')),
  evidence   TEXT NOT NULL,              -- id-equal / name / alias / name-norm / place-genre / url / manual-rebind-ai
  score      REAL NOT NULL CHECK (score >= 0 AND score <= 1),
  mapped_at  TEXT NOT NULL,
  PRIMARY KEY (stream_key, channel_id)
);

-- 未映射条目（回流锚点的线索）
CREATE TABLE IF NOT EXISTS unmatched (
  source_id  TEXT NOT NULL,
  name_norm  TEXT NOT NULL,
  media_hint TEXT,
  count      INTEGER NOT NULL DEFAULT 1,
  first_seen TEXT NOT NULL,
  last_seen  TEXT NOT NULL,
  -- 审计分类（2026-12-16，scripts/apply_audit_classification.py）：
  --   gap 合法频道但锚点没有 / map-existing 锚点已有只是写法没匹配上 / noise 不是频道 /
  --   out-of-scope 境外或不收录 / ambiguous 无法定位 / generic 只有类型词。NULL = 未分类。
  -- 取值集合由 name_audit 的 CHECK 约束定义，这里不重复约束，便于对既有库只增列。
  category             TEXT,
  suggested_channel_id TEXT,
  suggested_name       TEXT,
  audit_note           TEXT,
  PRIMARY KEY (source_id, name_norm)
);

-- 点播接口：只存元信息，结构里没有播放地址字段
CREATE TABLE IF NOT EXISTS vod_site (
  source_id   TEXT PRIMARY KEY REFERENCES source(source_id),
  api_base    TEXT NOT NULL,
  classes     TEXT,                      -- JSON 分类树
  total       INTEGER,
  last_update TEXT,
  checked_at  TEXT,
  last_ok_at  TEXT,                       -- 最后可用时间（接口最近一次取到数据）
  status      TEXT,
  note        TEXT
);

-- 流级可达性探测：每个地址只保留最新一条（探测历史见 probe_history）
CREATE TABLE IF NOT EXISTS probe (
  stream_key       TEXT PRIMARY KEY,
  ok               INTEGER NOT NULL CHECK (ok IN (0,1)),
  http_status      INTEGER,
  ttfb_ms          INTEGER,
  checked_at       TEXT NOT NULL,
  error_class      TEXT,
  quality          INTEGER NOT NULL DEFAULT 0,   -- 分辨率高度（0 = 未知）
  protocol         TEXT,                          -- hls / http-flv / mpegts / dash / mp3 / aac / ogg
  codec            TEXT,                          -- h264 / h265 / avs3 / aac / mp3 / ac3 / eac3 / opus
  resolution       TEXT,                          -- WIDTHxHEIGHT
  browser_playable INTEGER CHECK (browser_playable IN (0,1) OR browser_playable IS NULL)
);

-- 探测历史：逐次留痕（规则 2：stream_key 经 stream_source 可回溯到 source）
CREATE TABLE IF NOT EXISTS probe_history (
  id               INTEGER PRIMARY KEY AUTOINCREMENT,
  stream_key       TEXT NOT NULL,
  source_id        TEXT,                          -- 可空；正规路径靠 stream_key join stream_source
  checked_at       TEXT NOT NULL,
  ok               INTEGER NOT NULL CHECK (ok IN (0,1)),
  http_status      INTEGER,
  ttfb_ms          INTEGER,
  error_class      TEXT,
  protocol         TEXT,
  codec            TEXT,
  resolution       TEXT,
  browser_playable INTEGER CHECK (browser_playable IN (0,1) OR browser_playable IS NULL)
);
CREATE INDEX IF NOT EXISTS idx_probe_history_stream  ON probe_history(stream_key, checked_at);
CREATE INDEX IF NOT EXISTS idx_probe_history_checked ON probe_history(checked_at);

-- 派生视图：带域名健康状态的有效性快照
CREATE VIEW IF NOT EXISTS v_stream_domain AS
SELECT s.stream_key, s.type, s.protocol, s.domain, s.url_norm,
       d.status AS domain_status, d.fail_streak_days, d.last_ok_at
FROM stream s LEFT JOIN domain d ON d.domain = s.domain;

-- 未匹配名称的审计分类（2026-12-16）：按归一化名记一次，与来源无关。
-- unmatched 会被 map --reset-unmatched 清空，这里不会被清空；清空后跑
-- `python scripts/apply_audit_classification.py --reapply` 把分类贴回 unmatched。
CREATE TABLE IF NOT EXISTS name_audit (
  name_norm            TEXT PRIMARY KEY,
  category             TEXT NOT NULL CHECK (category IN ('gap','map-existing','noise','out-of-scope','ambiguous','generic')),
  suggested_channel_id TEXT,
  suggested_name       TEXT,
  confidence           TEXT,
  note                 TEXT,
  media                TEXT,
  entries              INTEGER,
  sources              INTEGER,
  audited_at           TEXT NOT NULL,
  audit_source         TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_name_audit_category ON name_audit(category);

-- 未匹配条目 × 审计分类（分类以 name_audit 为准，unmatched 上的四列是回填副本）
CREATE VIEW IF NOT EXISTS v_unmatched_classified AS
SELECT u.source_id, u.name_norm, u.media_hint, u.count, u.first_seen, u.last_seen,
       COALESCE(u.category, a.category) AS category,
       COALESCE(u.suggested_channel_id, a.suggested_channel_id) AS suggested_channel_id,
       COALESCE(u.suggested_name, a.suggested_name) AS suggested_name,
       COALESCE(u.audit_note, a.note) AS audit_note,
       a.confidence AS audit_confidence, a.audited_at, a.audit_source
FROM unmatched u LEFT JOIN name_audit a ON a.name_norm = u.name_norm;

-- URL 证据 token（2026-12-16）：人工复核过的「URL 里的 token → 频道」。
-- scripts/apply_url_tokens.py 写入；candidates.rs::url_channel 按整词匹配主机与路径，
-- 命中且与显示名不一致、媒体类型一致时以 evidence='url' 覆盖。
CREATE TABLE IF NOT EXISTS url_token (
  token       TEXT PRIMARY KEY,
  channel_id  TEXT NOT NULL,
  note        TEXT,
  reviewed_at TEXT NOT NULL,
  review      TEXT NOT NULL
);

INSERT OR IGNORE INTO meta(key, value) VALUES ('schema_version', 'cnstream/db/v1');
-- v1 内只增列 / 只增表；每批扩展记一条（docs/data-model.md §7）
INSERT OR IGNORE INTO meta(key, value) VALUES ('schema_extensions', 'probe, probe_history, source.tier (2026-12-07)');
INSERT OR IGNORE INTO meta(key, value) VALUES ('schema_extension_entry_stream_key', 'entry.stream_key (2026-12-08)：节目单与候选流改用 stream_key 关联，不再用 url_raw 原文');
UPDATE meta SET value = 'probe, probe_history, source.tier, source.request_profile, entry.stream_key (2026-12-08); unmatched.category/suggested_channel_id/suggested_name/audit_note, name_audit, v_unmatched_classified, url_token (2026-12-16)' WHERE key = 'schema_extensions';
