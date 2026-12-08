# 频道映射

> 状态：已定稿
> 依赖 cnrtinfos 的频道锚点（`config/anchor/cnrtinfos.json`：id、台号、别名、频率）与 `scripts/match.py`。
> 锚点由 `scripts/import_cnrtinfos.py` 从 cnrtinfos Release 包离线导入，版本与 sha256 记在 `config/anchor/source.json`。

## 1. 适用范围

只有 **`iptv`** 与 **`radio`** 映射到频道 ID。

| type | 映射键 | 说明 |
|---|---|---|
| `iptv` | `channel_id` | 电视频道 |
| `radio` | `channel_id` + 频率校验 | 广播频率 |
| `live` | `platform` + `room` | 不属频道 |
| `vod` | `site` + `category` | 不属频道 |

## 2. 原则

1. **只认高置信命中**。错配一个源到另一个频道，比没有源更糟。
2. **证据留痕**：每条映射记 `evidence` 与 `score`。
3. **未命中不丢弃**：进 `unmatched.tsv`，作为锚点缺口线索。

## 3. 归一化

与锚点 `gen_aliases.py` 保持同一套规则：

1. 全角转半角，繁转简。
2. 去空白与 `-` `·` `.` `_`，以及节目单里当分隔符用的 `|` `｜`
   （`广东｜卫视` 与 `广东卫视` 是同一个台；不删竖线整块省级频道都对不上）。
3. 去质量后缀：`高清` `超清` `蓝光` `HD` `FHD` `UHD` `1080P` `720P`，以及运营商在名字后面
   缀的码率/分辨率/编码标记（`CCTV1 8M1080HEVC`、`江苏卫视 4M1080`、`深圳卫视55M1080`）。
   注意 `4K` / `8K` 单独出现时**不删**：`CCTV-4K`、`CCTV-8K`、`CCTV-16奥林匹克4K` 是不同频道。
4. 去冗余后缀：`备用` `线路1` `IPV6` `多线` `测试`。
5. 统一数字写法：`CCTV1` = `CCTV-1`。

`tvg-id` 另有一套更简单的归一化：去掉 `@SD` / `@HD` / `@4K` 这类画质后缀再转小写。
锚点 id 是 `cctv1.cn`，而清单里普遍写 `CCTV1.cn@SD`；直接比对原文时这一步从不命中。

## 4. 匹配顺序

| 步 | 规则 | 证据 | 自动采用 |
|---|---|---|---|
| 1 | `tvg-id` 归一化后与锚点 `id` 一致 | `id-equal` | ✅ |
| 2 | 归一化名称与 `name` 完全一致 | `name` | ✅ |
| 3 | 命中别名表（1,736 条） | `alias` | ✅ |
| 4 | 去掉一个**已知**前缀后一致（见下） | `name-norm` | ✅ |
| 5 | 一方包含另一方 | `contain` | ❌ 人工 |
| 6 | 编辑距离 / 拼音相似 | `fuzzy` | ❌ 人工 |

步 1–4 已实现于 `cnstream-core`：`AnchorIndex::match_with_evidence()` 返回 `MatchKind::{IdEqual, Name, Alias, NameNorm}`，
`cnstream_core::candidates::map_run()` 把结果写成 `stream_channel(evidence, score, mapped_at)`；未命中的名称聚合进 `unmatched`。
步 5–6 仍是人工队列：错配一个源比没有源更糟。

### 步 4 的三道闸

清单习惯把频道挂在播出地或运营商名下（`上海动漫秀场`、`CHC家庭影院`、`河南梨园频道`），
剥掉这个前缀后往往就是锚点里的名字。但「随便去前缀」会把 `NewTV超级电视剧` 变成 `电视剧` → CCTV-8，所以只放行满足全部三条的：

1. **前缀必须是已知词**：锚点里出现过的省名、由市级频道名推出的市名，或运营商/平台品牌
   （`chc` `cctv` `cetv` `sitv` `newtv` `tvb` `华数` `iptv` `百视通` …）。任意字符串不算。
2. **剩下的名字必须够独特**：若同一个后缀还挂在该类型两个以上的频道名上（`新闻` `科教` `体育` 这类类型词），拒绝。
   这条挡掉 `哈尔滨娱乐` → CCTV-娱乐、`广安新闻综合频道` → CCTV-13 新闻。
3. **前缀不能和省份矛盾**：前缀若点名了省市，目标频道必须属于该省市。
   这条挡掉 `湖北经视` → 湖南经视频道、`河北荆门新闻` → 荆门新闻综合频道（荆门属湖北）。

三道闸的拒绝样本写进了 `anchor.rs` 的单元测试，改动时会被跑出来。

## 5. 广播专项

```
候选 = 名称命中集合
若源元信息含频率（FM88.4 / 88.4 / 调频88.4）
  且该频率在候选频道的 frequencies[] 中 → 置信度 +1 档
若候选不唯一 → 用频率消歧；仍不唯一 → 人工队列
```

频率是广播线独有的强校验（锚点 2,508 条 / 943 个频道），也是五类源里唯一能做到「准确定位到市」的手段。

## 6. 输出与落库

运行 `cnstream-server map`（默认最新一次运行，`--run <id>` 可指定）把映射写进数据库：

```bash
cnstream-server --config config --data data map            # tv + radio
cnstream-server --config config --data data map --media tv # 只电视
```

写入：`stream_channel(stream_key, channel_id, media_type, evidence, score, mapped_at)` 与 `unmatched(source_id, name_norm, media_hint, count, first_seen, last_seen)`；`--reset-unmatched` 会先清空 `unmatched` 再重建，避免历史行叠加；写入后删除 `stream_key` 不在 `stream` 表的孤儿映射。

`map` 会先跑一遍 `ensure_schema`：它会补上 `entry.stream_key` 列并为历史行回填。
这一列存的是与 `stream.stream_key` 同一套算法的归一化地址键，节目单与候选流查询都靠它 join。
旧库第一次跑 `map` 会自动完成迁移，不需要重新采集。
命中的条目**不会**再写进 `unmatched`（S-22 修复）。
结束后自动 `wal_checkpoint(TRUNCATE)`（规则 4）。命令可重复运行（同键覆盖 / 计数累加）。

`data/mapping/current.tsv` 是给人工看的导出格式（可选）：

`data/mapping/current.tsv`：

```
channel_id	channel_name	type	source_id	source_name	evidence	score	mapped_at
cctv1.cn	CCTV-1 综合	iptv	iptv-public-a	CCTV1	id-equal	1.00	2025-01-01
```

`data/mapping/unmatched.tsv`：

```
source_id	type	source_name	first_seen	count
iptv-public-a	iptv	某某影视	2025-01-01	12
```

## 7. 回流锚点

- 同一名称出现 ≥3 次、公开资料可确认是合法频道 → 建议新增。
- 影视点播 / 测试页 / 广告位 → 不进 issue。
- 同名不同市 → 建议补县级频道或地区别名。

## 8. 质量指标

| 指标 | 目标 |
|---|---|
| 自动映射率（条目级） | ≥ 60% |
| 自动映射准确率（抽查 200 条） | ≥ 99% |
| 未映射条目可解释率 | ≥ 80% |
| 映射表周变更量（稳定后） | < 5% |

## 9. 候选流排序（实现契约）

`cnstream_core::candidates::rank()` 是唯一实现，播放、探测与下游（doplayer）共用同一顺序：

1. `tvg-id` 与锚点 id 一致的优先；
2. 独立来源数多的优先（同一地址出现在两个以上清单，互相印证）；
3. 探测可用的优先于未探测的，未探测的优先于已失败的；
4. 探测记录的画质（HLS 主清单 `RESOLUTION` 高度）高的优先；
5. 官方域名优先；
6. 域名地址优先于裸 IP；
7. 来源优先级（p1 > p2 > p3 > p4）。

`/api/v1/play/{id}` 只尝试探测未失败的候选，最多 8 个；`/api/v1/playlist/*` 的 `ok=1` 只列出至少有一个探测可用来源的频道。
