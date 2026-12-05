# 项目规则（data rules）

> 这三条是数据层的硬约束，任何新增源、新增字段、新增脚本都必须满足。
> 改动 schema 时同步改 [schema.sql](../data/schema.sql) 与 [data-model.md](data-model.md)。

## 规则 1：所有源都要有「录入时间 + 最后可用时间」

**原因**：源全部是收集来的，无法保证可用度，必须能回答「这条源什么时候进来的、最后一次确认能用是什么时候」。

| 表 | 录入时间 | 最后可用时间 | 含义 |
|---|---|---|---|
| `source` | `added_at` | `last_ok_at` | 拉取成功**且解析出条目**的最近时点 |
| `stream` | `first_seen` | `last_ok_at` | 最近一次采集到且通过校验的时点 |
| `stream_source` | `first_seen` | `last_ok_at` | 同一流在某源下的最后可用时点 |
| `vod_site` | `added_at`（source） | `last_ok_at` | 接口最近一次可用 |
| `domain` | `first_seen` | `last_ok_at` | 域名最近一次探测可用 |

语义边界（必须诚实）：
- `last_ok_at` 目前由**采集成功**填充，含义是「元数据可用」，**不等于「能播」**；
- 可播性由探测（`scripts/live_probe.py` / 规划的 probe 模块）覆盖，探测成功时覆盖该字段；
- 从未成功过的源，`last_ok_at` 保持 `NULL`，不得填假值。

## 规则 2：所有数据都要能回溯来源

| 数据 | 来源字段 |
|---|---|
| 原始条目 `entry` | `source_id`（必填） + `run_id` + `seq` + `url_raw` |
| 流 `stream` ↔ 源 `source` | `stream_source(stream_key, source_id)` 多对多，含 `first_seen/last_seen` |
| VOD 接口 `vod_site` | `source_id`，`note` 里记 `source=<发现它的清单>` |
| 域名 `domain` | `stream_source` 反查得到全部来源 |
| 采集快照 | `fetch` 表 + `cache/<source_id>/raw.txt` + sha256 |
| 产物 JSON | 每条带 `source_id` 或 `sources` 数组 |

要求：新增任何数据表，必须带 `source_id` 或可 join 到 `source` 的键；不得出现「无来源」的记录。

## 规则 3：引用的开源项目必须登记

- 清单在 [REFERENCES.md](REFERENCES.md)，一项目一行：仓库、许可、用了什么、落在我们哪个文件、方式是重写还是逐字拷贝。
- **逐字拷贝**的代码一律放 `scripts/vendor/`，文件头标 `VENDORED — 不接入`，且采集脚本不得 import。
- **GPL 系**（real-url GPL-2.0、akiralereal/iptv GPL-3.0、bililive-go GPL-3.0、fanmingming/live GPL-3.0）：
  - 只借鉴接口形态与签名公式（这些是事实性信息），代码自行实现；
  - GPL 项目的**逐字拷贝一律不做**；需要其能力时，借鉴方法后自行实现（如 `scripts/live_sports.py` 对 PP体育/爱奇艺体育）。
- 新增引用时，必须同时更新 REFERENCES.md，否则视为未完成。

## 规则 3.1：目标站的采集实现可采用

- 目标站：红果短剧、河马剧场、抖音短剧、快手星芒、爱奇艺/腾讯/优酷/芒果短剧。
- 这些平台**已实现内容获取**的开源项目，其接口与实现可采用（含 App 接口形状、公参、榜单/目录路径）。
- 仍需遵守的上位边界：**不做 DRM 解密、不破解会员、不伪造设备池**；这些若要做需单独确认。
- 采用后必须登记 REFERENCES.md，并说明「采用了哪一部分」（接口事实 / 公参 / 字段）。

## 规则 4：数据库必须入库

`data/state.db` 是采集与探测的结果，**必须随仓库提交**，不得被 `.gitignore` 排除。

- 起因：首版 `.gitignore` 写了 `data/*.db`，导致 `state.db` 从未进入任何一次提交，换机后无法恢复。
- 只允许忽略 SQLite 的临时文件：`data/*.db-wal`、`data/*.db-shm`、`data/*.db-journal`。
- 提交前：先停止写入进程，或执行 `PRAGMA wal_checkpoint(TRUNCATE)`，保证主文件包含最新事务。
- 校验：`git ls-files --error-unmatch data/state.db` 必须成功；`.gitignore` 中不得再出现 `data/*.db` 这类会吞掉主文件的规则。
- 由 `state.db` 派生的 `out/*.json`、`*.m3u` 等产物仍不入库（可由库重建）。
- 提交节奏：`state.db` 是 35 MB 的二进制文件，每次重新提交都会在历史里新增一份副本；只在重建库或里程碑时提交，不随每轮探测提交。

## 检查清单（提交前）

- [ ] 新源有 `added_at`，且 `last_ok_at` 只在真正成功时写入
- [ ] 新表/新产物能回溯到 `source`
- [ ] 新引用项目已登记 REFERENCES.md（含许可与方式）
- [ ] `data/state.db` 已被 git 跟踪（`git ls-files --error-unmatch data/state.db` 成功），且 `.gitignore` 没有 `data/*.db`
- [ ] `python scripts/check_contracts.py` 通过
