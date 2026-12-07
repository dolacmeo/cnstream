# 嵌入消费约定（`state.db` 与 `cnstream-core`）

> 状态：已定稿（2026-12-07）
> 对应清单：`docs/doplayer-fixlist.md` §S-12、§S-14。
> 权威定义仍是 `data/schema.sql`（DDL）与 `data-model.md`（语义）；本文只回答「下游怎么只读消费、怎么判断兼容」。

## 1. 适用对象

以本仓库为上游、**不启动 cnstream-server** 的下游程序，例如 doplayer。它们：

- 链接 `cnstream-core`（Rust 库，MIT）；
- 只读打开 `data/state.db`；
- 以子进程运行 `scripts/` 做采集与探测。

它们**不需要**：HTTP 接口、MCP、转发服务；也**不修改**入库规则（[rules.md](rules.md) 规则 4）。

## 2. 兼容承诺

| 承诺 | 内容 |
|---|---|
| 版本键 | `meta.schema_version = cnstream/db/v1`；下游据此判断大版本兼容 |
| 同版本内只增 | v1 内**只新增表、只新增列**，不改名、不删列、不改既有列的语义与 CHECK 取值集合 |
| 扩展留痕 | 每批加法在 `meta.schema_extensions` 记一条（本次：`probe, probe_history, source.tier`） |
| 破坏性变更才升版 | 改列名/删列/改枚举必须升 `v2` 并附 `data/migrations/v1_to_v2.sql` |
| 缺表可判定 | 新表缺失时下游按「功能未启用」处理，而不是当作损坏（见 §5） |

`cnstream-core` 的版本约定见 [library.md](library.md)。

## 3. 下游依赖的表与列

| 表 | 下游会用到的列 | 语义 |
|---|---|---|
| `source` | `source_id` `name` `type` `origin` `priority` `license` `tier` `robots` `request_profile`（JSON，可空） `enabled` `added_at` `last_ok_at` | 源目录；`tier` 见 [compliance.md](compliance.md) §3；`request_profile` 只是头策略，不含登录态 |
| `stream` | `stream_key` `url_norm` `type` `protocol` `codec` `quality` `first_seen` `last_ok_at` `official_corroborated` `source_count` | 去重后的地址记录 |
| `stream_source` | `stream_key` `source_id` `first_seen` `last_seen` `last_ok_at` | 地址 × 来源的 provenance 链（规则 2） |
| `stream_channel` | `stream_key` `channel_id` `media_type` `evidence` `score` `mapped_at` | 地址 → 锚点频道；未命中写 `unmatched` |
| `vod_site` | `source_id` `api_base` `status` `last_ok_at` `checked_at` `classes`（JSON 分类名数组） `total` `last_update` | 点播接口元信息，**无播放地址字段** |
| `probe` | `stream_key` `ok` `http_status` `ttfb_ms` `checked_at` `error_class` `quality` `protocol` `codec` `resolution` `browser_playable` | 每个地址的最新探测结果 |
| `probe_history` | `stream_key` `source_id` `checked_at` `ok` `http_status` `ttfb_ms` `error_class` `protocol` `codec` `resolution` `browser_playable` | 追加式历史；`stream_key` 可 join `stream_source` 回溯来源 |
| `run` / `fetch` | `run_id` `started_at` `finished_at` `stats`；`status` `http_status` `sha256` `raw_path` | 可复现与 diff |
| `meta` | `schema_version` `schema_extensions` | 兼容性判定 |

NULL 语义：缺失即 `NULL`，不用空串；`last_ok_at IS NULL` 表示**从未成功**，不得当成失败（规则 1）。

## 4. 只读连接与并发写

采集器与探测服务会同时写库（WAL 模式，`data/schema.sql` 第 3 行）。下游应当：

```rust
// rusqlite 示例：只读 URI + busy timeout，绝不写
let conn = rusqlite::Connection::open_with_flags(
    std::path::Path::new(&db_path),
    rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI,
)?;
conn.busy_timeout(std::time::Duration::from_secs(5))?;
```

- **`-wal` / `-shm` 文件必须与主文件同目录**，否则 WAL 读不到最新事务。复制工作副本时三个文件一起复制；或先 `PRAGMA wal_checkpoint(TRUNCATE)` 再只取主文件。
- 只读连接**不要**改 `journal_mode`、不要执行 `VACUUM`。
- 长查询读到的是**事务快照**；采集器提交新事务后，下一事务才可见。
- 提交前的强制动作：`PRAGMA wal_checkpoint(TRUNCATE)`（[rules.md](rules.md) 规则 4）。

## 5. 缺表 / 缺列时怎么办

下游首次接触一个数据库时先 `SELECT value FROM meta WHERE key='schema_version'`：

1. 不是 `cnstream/db/v1` → 按大版本不兼容处理，停止读取并提示。
2. 是 v1 但 `probe` / `probe_history` 不存在 → 视为**探测未启用**：只读 `stream.last_ok_at`，把可播性当作未知。
3. 列不存在（例如 `source.tier`）→ 按推导规则现算（见 `cnstream_core::config::sources::derive_tier`），不写回。

## 6. `state.db` 的提交节奏

- `data/state.db` **随仓库提交**（规则 4），只在重建库或里程碑时提交，不随每轮探测提交。
- 下游必须使用**自己的工作副本**，不得把探测结果写回上游库；上游库的更新由上游仓库推送。
- 库是二进制大文件（当前约 60 MB），历史里每次提交都会新增一份；需要新旧对比时用 `git show <commit>:data/state.db` 导出到临时目录再只读打开。
- 仓库**不跟踪** `data/state.db-wal` / `-shm`（`.gitignore` 排除）；提交前已执行 `wal_checkpoint(TRUNCATE)`，主文件自洽。工作时若库正在写，复制工作副本要三件一起取，或先 checkpoint。
- `meta.schema_extensions` 记录 v1 内的加法（当前：`probe, probe_history, source.tier, source.request_profile`），下游可据此判断列是否存在。

## 7. 与其它文档的关系

| 文档 | 说明 |
|---|---|
| [data-model.md](data-model.md) | 表语义、状态机、标签体系 |
| [rules.md](rules.md) | 规则 1/2/4（时间、来源、入库） |
| [compliance.md](compliance.md) | 源分级与红线 |
| [library.md](library.md) | `cnstream-core` 的版本与可链接模块 |
