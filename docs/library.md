# cnstream-core 作为库（版本与可链接模块）

> 对应清单：`docs/doplayer-fixlist.md` §S-14。权威文件：`server/crates/core/Cargo.toml`、`server/crates/core/src/lib.rs`。

## 1. 版本约定

| 变更 | 版本动作 | 例子 |
|---|---|---|
| 新增函数 / 新增字段 / 新增模块 | **patch**（0.1.x → 0.1.y） | `live::list_page()`、`Room.cover`、`candidates` 模块 |
| 公开函数签名变化、删除公开项、改变既有语义 | **minor**（0.1 → 0.2） | `Store::record_probes` 参数变化 |
| 数据库不兼容变化 | **minor + `meta.schema_version` 升版** + 迁移脚本 | v1 → v2 |

约定：

1. **保留既有函数签名**。新能力一律加新函数（`list()` → `list_page()`、`resolve()` → `resolve_detail()`、`channel_candidates` 加参数版本另立），旧函数作为包装继续可用。
2. 结构体加字段是**加法**：`#[non_exhaustive]` 的用法暂未引入，因此下游用 `..` 展开的结构体字面量可能因新字段而编译失败——下游应优先用构造函数/`Default`，这是已知限制。
3. 每次公开项变化在提交信息里写明 `core: public API: ...`，并同步本节。

## 2. 可链接模块（稳定面）

| 模块 | 用途 | 下游会用 |
|---|---|---|
| `config` | `sources.d` / `rules.d` / `settings.yaml` 的加载、校验、快照与热更 | `ConfigHolder`、`ConfigSnapshot`、`Source`、`SourceType`、`Tier`、`derive_tier`、`RequestProfile`、`rules::HeaderProfile`、`rules::parse_interval` |
| `settings` | `settings.yaml` 的 fetch / probe / vod 开关 | `Settings::load`、`ProbeSettings`、`VodSettings` |
| `anchor` | cnrtinfos 频道锚点：id / 台号 / 名称 / 别名 / 频率 | `AnchorIndex::load`、`find`、`match_with_evidence`、`normalize_name` |
| `candidates` | 频道 → 候选流；候选排序；映射落库（§S-15） | `channel_candidates`、`grouped_candidates`、`rank`、`map_run` |
| `store` | SQLite 读写（schema v1） | `Store::open`、`open_read_only`、`ensure_schema`、`record_probes`、`map_channels`、`checkpoint` |
| `resolve` | 平台直播 / 点播 / 音乐解析 | `live::{list,list_page,categories,room_detail,resolve}`、`vod::{search,detail,resolve}`、`music::{search,playlist,resolve_detail,resolve,lyrics,lyrics_kuwo,cover}`、`shared::client` |
| `forward` | `/p/` 签名、HLS 改写、转发策略（`header_profiles`、每域名限速） | `proxy_path`、`verify`、`rewrite_playlist`、`Policy`、`Proxy::fetch` |
| `probe` | 可达性探测（协议/编码/分辨率/浏览器可播） | `probe()`、`ProbeResult`、`browser_playable()`、`master_codec()`、`master_resolution()` |
| `urlnorm` / `classify` / `taxonomy` | 地址归一化、分类、词表 | 条目级处理 |
| `parse` / `collect` | 清单解析与采集流水线 | 子进程之外的替代路径 |

`VERSION` 常量导出 `Cargo.toml` 的版本号。

## 3. 依赖与特性

- `rusqlite 0.37`（`bundled`）：**下游必须用同一大版本**，否则 `Connection` 类型不互通。若你同时依赖 `cnepg`（0.32），两个版本可以并存，但各自打开自己的连接。
- `reqwest 0.12`（rustls、gzip、json、stream）：解析器需要 `reqwest::Client`，由调用方传入（`resolve::shared::client()` 可给出默认配置）。
- `tokio` 多线程运行时：解析与探测是 async，`collect` 需要 `rt-multi-thread`。
- 无 GPL 依赖；`json5` 用于 maccms 的宽松 JSON。

## 4. 下游不应该依赖的部分

- `cnstream-server`（REST/MCP）不是库，只提供 HTTP；需要接口时运行服务，不要链接它。
- `config::snapshot` 的内部实现、`forward::proxy` 的内部字段属于实现细节。
- `data/state.db` 的读取契约见 [embedding.md](embedding.md)，不是 Rust API 的一部分。

## 5. 版本锁定建议

下游在 `Cargo.toml` 里锁定 `cnstream-core = { version = "=0.1.x", ... }`（精确版本），升级时读本节与提交信息；小程序用 `^0.1` 会随 patch 升级，按第 1 条 patch 只加不改，仍应回归一次编译。