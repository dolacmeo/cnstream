# Python 脚本契约

> 对应清单 §S-13。入口是 `scripts/`，依赖见根目录 `requirements.txt`，解释器 **Python 3.10+**。
> 所有脚本都是幂等的（重复运行不会产生重复记录），除非下面单独说明。

## 0. 通用约定

| 项 | 约定 |
|---|---|
| 工作目录 | 仓库根目录（脚本内部用 `Path(__file__).parent.parent` 自行定位，不依赖 cwd） |
| 输出 | 数据写库（`data/state.db`）或 `config/` / `catalog/`；临时文件不写仓库 |
| 退出码 | `0` 成功；`1` 失败（原因写 stderr）；部分脚本另用 `2` / `3` 表示降级（见下） |
| 标准错误 | 人类可读的诊断；**不要**从 stdout 解析数据（数据在库里） |
| 写库后 | 需要提交前跑 `PRAGMA wal_checkpoint(TRUNCATE)`（规则 4）；需要提交库的脚本已内置 |
| 网络 | 只用公开接口；UA 用 `cnstream/0.1 (+https://github.com/dolacmeo/cnstream)`；每域名 ≤5 req/s |

## 1. 采集与探测

### `scripts/collect.py`

```
python scripts/collect.py        # 无参数：读取 catalog/sources.yaml 全量采集
```

| 项 | 值 |
|---|---|
| 参数 | **无**。这是「清单引导」采集器：读取 `catalog/sources.yaml`（以及 `catalog/taxonomy.yaml`、`catalog/official-domains.yaml`），不读 `config/sources.d` |
| 输出 | `data/state.db` 的 `run` / `fetch` / `entry` / `stream` / `stream_source` / `domain`；`cache/<source_id>/raw.txt`；`out/domains.json`；`out/streams.private.json`；`docs/recon-<date>.md`（需配合 `scripts/report.py`） |
| 退出码 | `0` 运行完成；非 0 = 异常（异常会向上抛） |
| 幂等 | 否（每次生成新的 `run_id`，历史保留；地址按 `stream_key` 去重） |
| 注意 | 只处理 `catalog/sources.yaml` 里 `enabled: true` 的源；需要 `catalog/` 与 `data/schema.sql`；**参数化的增删源请用 `cnstream-server collect --types ...`** |

### `scripts/live_probe.py`

**一次性抓包/探测脚本**：无参数，只把各平台接口的返回长度与房间号数量打到 stdout，**不写库**；用于人工核对平台接口是否变化。
要把探测结果入库，用服务端命令：

```bash
cnstream-server probe --types tv,radio --per-channel 1   # 写 probe / probe_history，结束后 checkpoint
```

### `scripts/vod_healthcheck.py`

```
python scripts/vod_healthcheck.py [--limit 60] [--workers 5] [--timeout 8] [--include-disabled]
```

检查 maccms 点播接口，写 `vod_site.status` / `checked_at` / `classes`（分类名 JSON 数组）/ `total`，**只在真正取到数据时**写 `last_ok_at`（规则 1）。默认只查已启用站点。退出码 `0` 完成；`1` 没有可检查的站点。

## 2. 自检与对账

### `scripts/check_contracts.py`

契约自检（词表 / DDL / 产物 Schema / 规则文档 / 锚点 / 嵌入消费契约）。
无参数。**退出码 `0` = 全部通过，`1` = 有失败项**（逐项打印 `ok` / `FAIL`）。doplayer 等下游可直接用退出码判断。幂等、只读。

### `scripts/scan_redlines.py`

红线扫描（私网/组播地址、开放代理配置等）。退出码 `0` 无命中，`1` 有命中（明细在 stdout）。只读。

### `scripts/verify_playlist.py` / `scripts/compare_runs.py`

节目单与运行对比；只读，退出码 `0` / `1`。

## 3. 数据维护

| 脚本 | 作用 | 参数 / 退出码 | 幂等 |
|---|---|---|---|
| `import_cnrtinfos.py` | 从 `vendor/cnrtinfos-<版本>.zip`（或 `--from-dist` 指向 cnrtinfos 仓库的 `dist/`）导入锚点，写 `config/anchor/` 与 `data/logos/x256/` | `--zip` / `--from-dist` / `--version` / `--check` / `--dry-run`；`0`/`1` | 是（覆盖同一版本） |
| `export_sources_d.py` | 从 `state.db`（或 `--from-catalog` 用 `catalog/sources.yaml`）导出 `config/sources.d/*.yaml` | 无参数；`0` | 是（整体重写） |
| `register_live_sources.py` / `register_music_sources.py` | 把 `catalog/*-platforms.yaml` 登记进 `source` 表（type=live/music） | 无参数；`0` | 是 |
| `apply_live_verify.py` | 把 `catalog/live-verify.json` 合并进 `catalog/live-platforms.yaml`：`supported`/`implemented`（代码已实现 10 个）、`verified_resolve`（实测可解析 7 个）、`last_verified_at`、`status` | `--verify`；`0`/`1` | 是 |
| `set_request_profiles.py` | 把各平台请求头策略写进 `config/sources.d/30-live.yaml` / `50-music.yaml` | 无参数；`0` | 是（已存在则跳过） |
| `migrate_v1_extensions.py` | v1 内加法迁移（probe 列、probe_history、source.tier / request_profile） | `--db`；`0`/`1` | 是（只增列） |
| `tier_report.py` | 列出已启用但分级为 C/D 的源，供复核 | `--db`；`0` | 只读 |
| `recompute_tiers.py` | 按 compliance §3 重算 `source.tier`，并把已启用点播站的 `license` 写为 `unlicensed`（S-20） | 默认 dry-run；`--apply` 写库；`0` | 是 |
| `enable_vod_sites.py` | 把实测 `status=ok` 的点播站点改为启用 | 默认预览；`--apply` 写库并重导出 `sources.d`；`0` | 是（只把 0 改 1） |
| `repair_entry_names.py` | 用 `entry.extinf` 里保存的原始 EXTINF 行重算被旧解析器截断的频道名（`--apply` 写库）；出口网络到不了来源站、无法重新 `collect` 时用它 | 默认 dry-run；`--apply` 写库；`0`/`1` | 是（按 extinf 重算，结果确定） |
| `cnstream-server renorm` | 用**当前** URL 归一化规则重算全库 `stream.stream_key`，并把塌缩到同一个 key 的流合并（entry / stream_source / stream_channel / probe / probe_history 一并改指向）。出口网络到不了上游、无法重新 `collect` 时用它 | `--dry-run` 只报告；`0`/非 `0` | 是（跑到收敛为止） |
| `export_products.py` | **离线产物导出**：`out/streams.public.json`（零 URL/零域名）与 `out/vod-sites.json`（无播放地址），生成后按 schema 校验并断言无 `://` | `--db` / `--out` / `--anchor`；`0`/`1` | 是（覆盖重写） |

## 4. 匹配

### `scripts/match.py`（兼容壳，实现体 `_cnmatch.py`）

```
python scripts/match.py "CCTV1高清" [--media tv|radio]
python scripts/match.py --batch epg.tsv [--unmatched out.txt]
python scripts/match.py --demo
```

| 项 | 值 |
|---|---|
| 输入 | 单条查询、`--batch` TSV（`query [tab] 期望台号 [tab] tv|radio`）、或 `-` 读 stdin |
| 输出 | stdout：TSV（`query name id number score method ok`）；退出码 `0` 有命中、`1` 无命中 |
| 依赖 | 锚点 `config/anchor/cnrtinfos.json`（`CNSTREAM_ANCHOR` 可覆盖）；`opencc` 可选 |
| 幂等 | 是（只读） |

## 5. 下游（doplayer）会用到的三个入口

1. `collect.py --types iptv,radio`：刷新源清单（需要网络与可写 `data/`）。
2. `check_contracts.py`：部署前自检，按退出码判断。
3. `live_probe.py`：探测可播性，写 `probe` / `probe_history`。

三者都以子进程运行即可，不需要 cnstream-server。`state.db` 的只读消费见 [embedding.md](embedding.md)。
