# 流水线

> 状态：已定稿

## 1. 总览

```
registry.yaml
   │  type: iptv | radio | live | vod
   │  kind: m3u | txt | pls | tvbox-json | maccms-api | html-page
   │  tier / license / robots / enabled / note
   ▼
[1] fetch   限速 · UA · 缓存 · 退避 · robots
   ▼
[2] parse   按 type 分四个分支，归一成统一条目结构
   ▼
[3] match   iptv/radio → 频道 ID；live/vod → 归类键
   ▼
[4] probe   按 type 选探测级别（见 probing.md）
   ▼
[5] score   频道内排名取 TopN；vod 只算接口分
   ▼
[6] emit    private / public / report / playlist
```

一条流水线，四个分支。注册表、匹配、产物格式是共用的，只有 parse 与 probe 分段不同。

## 2. 源注册表 `sources/registry.yaml`

```yaml
- id: radio-public-a
  type: radio
  kind: m3u
  url: https://example.invalid/radio.m3u
  license: CC0
  tier: B
  robots: respect
  enabled: true
  rate_limit: { per_host: 2, per_sec: 5 }

- id: iptv-public-a
  type: iptv
  kind: tvbox-json
  url: https://example.invalid/config.json
  license: unknown
  tier: C
  robots: respect
  enabled: false

- id: vod-site-a
  type: vod
  kind: maccms-api
  url: https://example.invalid/api.php/provide/vod/
  license: unknown
  tier: C
  robots: respect
  enabled: false
  note: 仅做接口存活校验，不产出播放地址
```

| 字段 | 必填 | 说明 |
|---|---|---|
| `id` | 是 | 稳定短名，日志与缓存目录用它 |
| `type` | 是 | `iptv` / `radio` / `live` / `vod` |
| `kind` | 是 | 解析器类型 |
| `url` | 是 | 列表或接口地址（不是单条流） |
| `tier` | 是 | A 官方 / B 开源许可 / C 聚合站 / D 不可用 |
| `license` | 是 | `CC0` / `MIT` / `unknown` / … |
| `robots` | 是 | `respect` 为默认；`ignore-forbidden` 需显式理由 |
| `enabled` | 是 | 默认 `false`，人工开启 |
| `rate_limit` | 否 | 覆盖默认限速 |
| `headers` | 否 | 源明确要求的公开头；**不得**用于绕过防盗链 |

`type`、`tier`、`license` 缺失的源不入库。

## 3. 各段职责

### 3.1 fetch

- 统一 UA：`cnstream/<version> (+https://github.com/dolacmeo/cnstream)`。
- 每域名 ≤5 req/s，全局并发 ≤50，失败指数退避（3 次后放弃）。
- 响应缓存 `cache/<source_id>/<date>/`，支持离线重放。
- 非 200 / 超时 / 类型异常 → 记 `fetch_error`，不中断整条流水线。

### 3.2 parse（四个分支）

统一中间结构：

```json
{ "type": "iptv", "name": "CCTV-1 综合", "url": "http://…", "group": "央视", "tvg_id": "cctv1.cn", "source": "iptv-public-a", "raw": {} }
```

| type | kind | 要点 |
|---|---|---|
| `iptv` | `m3u` / `txt` / `tvbox-json` | 取 `tvg-id`/`tvg-name`/`group-title`；tvbox 只取 `lives`，忽略 `proxy` 等播放器私有字段 |
| `radio` | `m3u` / `pls` / `txt` | pls 取 `File1=`；广播条目常带 `FM88.4` 之类频率串，留给 match 用 |
| `live` | `html-page` | 只对白名单站点；解析出标题与拉流地址；**不处理签名参数** |
| `vod` | `maccms-api` | 只取 `class`（分类树）、`total`、`last`；**丢弃 `vod_play_url`** |

`vod` 分支的丢弃是代码级硬约束：批量解析返回的条目结构里没有播放地址字段；地址只在按需解析时出现（见 compliance §5）。

### 3.3 match

见 [mapping.md](mapping.md)。

- `iptv` / `radio`：名称 → 别名 → 台号，产出 `channel_id` 与证据。
- `live`：不映射，记 `platform` + `room`。
- `vod`：不映射，记 `site` + `category`。

### 3.4 probe

见 [probing.md](probing.md)。按 type 选级别：

| type | 默认探测 |
|---|---|
| `iptv` | P0 → P1 → P2 → P3（候选）→ P4（产物） |
| `radio` | P0 → P3 |
| `live` | P0 → P1 |
| `vod` | P0 → P1（接口结构，不碰媒体） |

### 3.5 score

`iptv` / `radio` 用同一套：

```
score = 0.35 * success_rate      # 近 7 天成功率
      + 0.20 * stability_days    # 连续可用天数（归一化）
      + 0.15 * codec_bonus       # H.264+AAC 浏览器可播
      + 0.15 * bitrate_norm      # 码率（对数归一化）
      + 0.10 * latency_norm      # 首包时延
      + 0.05 * geo_bonus         # 探测地与用户同省/同网
```

`vod` 用接口分：`可用性 0.6 + 条目数 0.2 + 最近更新 0.2`，不参与播放排序。权重放 `config/scoring.toml`。

### 3.6 emit

| 文件 | 内容 | 去向 |
|---|---|---|
| `out/streams.private.json` | `iptv` / `radio` 频道 + 源 URL + 指标 | 本机 / 自建存储，**gitignore** |
| `out/vod-sites.json` | `vod` 资源站存活表（接口地址 + 结构 + 条目数），**无播放地址** | 本机 / 自建存储 |
| `out/streams.public.json` | 脱敏：`id` / `has_source` / `best.codec` / `best.quality` / `last_ok` | 可公开 |
| `out/playlist.m3u` | 按频道 TopN | 本机 |
| `out/report.html` | 每日 diff | 本机 |
| `out/unmatched.tsv` | 未映射条目 | 回流 cnrtinfos |

`streams.public.json` 示例：

```json
{
  "schema": "cnstream/public/v1",
  "generatedAt": "2025-01-01T03:00:00+08:00",
  "probeRegion": "CN",
  "counts": { "iptv": 1180, "radio": 760, "live": 0, "vod": 34 },
  "channels": [
    { "id": "cctv1.cn", "type": "iptv", "hasSource": true, "sources": 3, "best": { "codec": "h264", "quality": "HD" }, "lastOk": "2025-01-01T02:51:00+08:00" }
  ]
}
```

## 4. 幂等与失败处理

- 同一输入 + 同一日期，两次运行结果一致（除时间戳）。
- 单源失败不影响其他源；整体失败保留上次 `out/`，不写半套。
- 先写 `out.tmp/`，成功后再替换 `out/`。
- 退出码：0 全成功 / 1 部分源失败 / 2 致命错误。

## 5. 目录

```
sources/registry.yaml
cnstream/
  fetch.py  parse/{iptv,radio,live,vod}/  match/  probe/  score.py  emit/
tests/fixtures/<source_id>/
config/scoring.toml
out/            # gitignore
cache/          # gitignore
```
