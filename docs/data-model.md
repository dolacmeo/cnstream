# CNStream · 数据结构 v1

> 状态：**已定稿**
> 权威文件：`catalog/taxonomy.yaml`（枚举与标签词表）、`data/schema.sql`（SQLite DDL）、`schemas/*.json`（产物契约）
> 本文只解释「为什么这样拆」与「状态怎么流转」，字段以那三份文件为准。

---

## 1. 五条设计要点

1. **三层记录，不混用**：`source`（一个清单/接口）→ `entry`（解析出的原始条目）→ `stream`（去重后的地址）。三者各自可查、可回溯，任何一条地址都能追到「哪个源、哪一次运行、原文长什么样」。
2. **三个正交主键**：`channel_id`（锚点频道）、`stream_key`（地址）、`source_id`（来源）。不要试图用频道名串起来——换名就散。
3. **全量入库，标签定级**：能找到的公开源都入库，不设收录门槛；等级只影响排序与产物可见性，不影响是否入库。
4. **域名是独立维度**：域名健康状态横切所有类型，决定「它下面的源还能不能访问」。连续 1 周不在线 → 存疑，连续 2 周 → 失效。
5. **产物两份口径**：`streams.private.json` 带地址（本机生成），`streams.public.json` 零 URL/零域名。schema 层用 `additionalProperties: false` 把字段锁死，防止误加。

## 2. 表清单（`data/schema.sql`）

| 表 | 主键 | 作用 | 写入时机 |
|---|---|---|---|
| `source` | `source_id` | 源目录：类型/形态/来源/优先级/许可/robots | 人工登记 |
| `run` | `run_id` | 一次运行：节点、出口地区、版本、统计 | 每次运行 |
| `fetch` | `(run_id, source_id)` | 抓取结果：状态码、字节数、sha256、快照路径 | 每次抓取 |
| `entry` | `entry_id` | 原始条目（去重前），保留 extinf 原文 | 每次解析 |
| `stream` | `stream_key` | 去重后的统一地址记录 | 首次见到该地址 |
| `stream_source` | `(stream_key, source_id)` | 地址 × 来源，provenance 链 | 每源每地址 |
| `stream_channel` | `(stream_key, channel_id)` | 地址 → 锚点频道 + 证据 + 分数 | 映射时 |
| `domain` | `domain` | 域名健康表（用户要求的独立列表） | 首次见到该域名 |
| `domain_check` | `(domain, checked_at, region)` | 每次检查明细，按地区分开 | 每次检查 |
| `domain_event` | `id` | 状态流转留痕（可审计、可申诉） | 状态变化时 |
| `domain_blacklist` | `domain` | 人工黑名单，永不自动恢复 | 人工决定 |
| `unmatched` | `(source_id, name_norm)` | 未映射条目，回流锚点线索 | 映射失败时 |
| `vod_site` | `source_id` | 点播接口元信息（**无播放地址字段**） | 校验时 |
| `v_stream_domain`（视图） | — | 流 × 域名状态的联查快照 | 查询时 |

## 3. 域名独立列表与状态机（核心）

```
                ┌──────────── 任一次检查成功 ────────────┐
                ▼                                        │
  [见] ──> active ──连续 7 天不在线──> suspect ──连续 14 天──> dead
                                                                 │
                          人工拉黑 ──> blocked <─────────────────┘
```

| 规则 | 取值 | 出处 |
|---|---|---|
| 存疑阈值 | 连续 **7** 天不可达 | 用户口径 |
| 失效阈值 | 连续 **14** 天不可达 | 同上 |
| 恢复 | 任一次成功即回 `active`，计数清零 | `config/settings.yaml: recover_on_any_ok` |
| 人工黑名单 | `blocked`，成功检查也不自动恢复 | `domain_blacklist` 表 |
| 判定地区 | 只有 `authoritative_region: cn` 的检查参与判定 | 境外出口会把国内域名判死（实测假 200/超时），不能作数 |
| 抽样 | 每域名每天检查 1–3 条不同 path 的 URL | 降低「同域不同 path」误杀 |
| 状态影响 | `active` 正常；`suspect` 保留但降权；`dead` 从默认产物剔除；`blocked` 永不入产物 | `v_stream_domain` |

域名表同时是**黑名单载体**：`domain_blacklist` 有记录 ⟺ `domain.status = blocked`。判定是自动的，拉黑是人工的，两者分开存，避免「自动判死」把人工决定冲掉。

## 4. 标签体系

### 4.1 维度标签（枚举，落库校验）

`type` · `kind` · `origin` · `priority` · `scope` · `gate` · `lifecycle` · `protocol` · `codec` · `quality` · `domain_status`

枚举取值见 `catalog/taxonomy.yaml` 的 `enums`。**新增取值必须升 `version`**，否则历史产物无法解释。

### 4.2 内容标签（多值，前缀即族）

- `category/*`：直播源类别（央视频道、卫视、省级地面、城市、港澳台、新闻、财经、体育、影视、音乐、少儿、纪录、戏曲、教育、宗教、购物、生活、测试、未分类）
- `band/*`：广播频段（fm / am / dab）
- `feature/*`：4K、8K、H.265、加密、带签名、点播伪装直播

### 4.3 标签来源与优先级

`curated`（人工） > `anchor`（命中锚点频道后取其 `category`，比名称规则可靠） > `declared`（源自带 group-title / tvbox group / maccms class） > `inferred`（名称与 URL 规则推断）。

- 同族冲突时高优先级覆盖低优先级，但**原始值全部留在 `entry`**，产物里只出裁决后的标签。
- 源自带分组中文名（如「央视频道」「卫视频道」）通过 `group_alias` 映射到标准标签；映射不到就保留原文并标 `category/unknown`。

### 4.4 查询

SQLite JSON1 足够：

```
SELECT json_each.value AS tag, count(*) FROM stream, json_each(stream.tags)
GROUP BY 1 ORDER BY 2 DESC;
```

## 5. 统一与去重

1. host 小写、去默认端口；path 保留大小写。
2. query 去掉易变签名参数（`token sign expires auth key wsSecret wsTime t ts`），其余按 key 排序。
3. `stream_key = sha1(scheme + '|' + host + '|' + path + '|' + norm_query)[:16]`。
4. 黑名单直判 `private-only`，不入 `stream`：`127.` `0.0.0.0` `10.` `100.64.` `172.16-31.` `192.168.` `239.` `::1`。

为什么剥签名参数：token 天天换，若整条 URL 哈希进主键，同一路流每天都会「新增」；而 `?channel=cctv1` 这类语义参数必须保留，否则不同频道会被合并成一条。**同域不同 path 不合并**，因为那通常就是不同频道。

## 6. 产物映射

| 产物 | 来源 | 契约 | 可见性 |
|---|---|---|---|
| `out/sources.json` | `source` + `fetch` | `schemas/sources.schema.json` | 本机 |
| `out/streams.private.json` | `stream` / `stream_source` / `stream_channel` / `domain` | `streams-private` | 本机 |
| `out/streams.public.json` | 同上，剔除 URL 与域名 | `streams-public` | 可脱敏公开 |
| `out/domains.json` | `domain` / `domain_blacklist` / `domain_event` | `domains` | 本机 |
| `out/vod-sites.json` | `vod_site` | `vod-sites` | 本机 |
| `out/unmatched.tsv` | `unmatched` | TSV | 本机 |

## 7. 版本与迁移

- 数据库版本写在 `meta.schema_version`（当前 `cnstream/db/v1`）；词表版本在 `catalog/taxonomy.yaml: version`。
- 加字段：允许，`meta` 记一条；改枚举/删字段：必须升 v2 并写迁移脚本 `data/migrations/v1_to_v2.sql`。
- 首次发布前（尚未有外部消费者）允许在 v1 内补枚举；发布后一律升版。
- 产物 schema 与库版本同号；`generatedAt` 只用于排序，不参与 diff（diff 忽略时间戳）。

## 8. 已定 / 未定

| 项 | 结论 |
|---|---|
| 收录门槛 | 无（能找到的公开源都入库） |
| 入库前清洗 | 不洗；原始层全量、清洗视图另出 |
| 域名失效判定 | 7 天存疑 / 14 天失效 / 人工黑名单永久 |
| 流级可用性探测 | **阶段二**，本版只在 `stream` 上留 `note`，不建探测表 |
| 广播频率字段 | 暂不建表；映射时从锚点 `frequencies` 现取（避免两处漂移） |
| 港澳台归属 | `scope: hmt`，与`overseas`（境外源）区分 |
## 9. 时间与来源字段

| 字段 | 所在表 | 语义 |
|---|---|---|
| `added_at` | source | 录入户的时点 |
| `last_fetch_at` / `last_status` | source | 最近一次拉取时点与结果 |
| `last_ok_at` | source | 拉取成功且解析出条目的最近时点 |
| `first_seen` / `last_seen` | stream、stream_source、domain | 首次/最近一次采集到 |
| `last_ok_at` | stream、stream_source、vod_site、domain | 最近一次确认可用（当前口径=采集成功，探测上线后覆盖） |

来源回溯链：`entry.source_id → source`；`stream_source(stream_key, source_id)`；`fetch(run_id, source_id)` + `cache/<source_id>/raw.txt` 存快照与 sha256。

规则与引用登记见 [rules.md](rules.md)、[REFERENCES.md](REFERENCES.md)。
