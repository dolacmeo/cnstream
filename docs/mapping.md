# 频道映射

> 状态：已定稿
> 依赖 cnrtinfos 的 `channels.json`、别名表、`scripts/match.py`、频率表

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
2. 去空白与 `-` `·` `.` `_`。
3. 去质量后缀：`高清` `超清` `蓝光` `HD` `FHD` `UHD` `4K` `8K` `1080P` `720P`。
4. 去冗余后缀：`备用` `线路1` `IPV6` `多线` `测试`。
5. 统一数字写法：`CCTV1` = `CCTV-1`。

## 4. 匹配顺序

| 步 | 规则 | 证据 | 自动采用 |
|---|---|---|---|
| 1 | `tvg-id` 与锚点 `id` 完全一致 | `id-equal` | ✅ |
| 2 | 归一化名称与 `name` 完全一致 | `name` | ✅ |
| 3 | 命中别名表（1,371 条） | `alias` | ✅ |
| 4 | 去地域前缀后一致 | `name-norm` | ✅ |
| 5 | 一方包含另一方 | `contain` | ❌ 人工 |
| 6 | 编辑距离 / 拼音相似 | `fuzzy` | ❌ 人工 |

## 5. 广播专项

```
候选 = 名称命中集合
若源元信息含频率（FM88.4 / 88.4 / 调频88.4）
  且该频率在候选频道的 frequencies[] 中 → 置信度 +1 档
若候选不唯一 → 用频率消歧；仍不唯一 → 人工队列
```

频率是广播线独有的强校验（锚点 2,408 条 / 875 频道），也是四类源里唯一能做到「准确定位到市」的手段。

## 6. 输出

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
