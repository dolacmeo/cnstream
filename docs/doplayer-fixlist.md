
### §6.1 复核结论的修复（2026-12-07，v0.1.1 之后）

| 核验结论 | 处理 |
|---|---|
| S-1 部分满足（detail/resolve/music 无 `enabled_only`；措辞不一致） | `GET /vod/detail` 与 `POST /vod/resolve`（请求体 `enabled_only`）已加门禁；`/music/search`、`/music/playlist`、`/music/lyrics`、`POST /music/resolve`（请求体）同样支持；`api.md` 写清「仅已启用」及覆盖端点 |
| S-2 部分满足（解析层硬编码；`allow_domains` 仍 `*`；无 `blocked` 原因码） | 口径 A 下解析层保持平台固定策略（`request_profile` 供转发层按域名使用）；新增 `forward_upstream_blocked`（上游 401/403 时返回 403 + 原因）；`allow_domains` 推导保持默认关闭（CDN 域名无法从源登记推导，运营者用 `header_profiles`/`allow_domains` 显式配置） |
| S-4 部分满足（`implemented=7` 与代码 10 不一致） | catalog 字段拆分：`supported`/`implemented` = 代码实现（10），`verified_resolve` = 实测可解析（7），`status` = 实测结果；`apply_live_verify.py` 与 `check_contracts` 同步校验 |
| S-6 部分满足（`music-verify.json` 旧；README/源数不对齐） | 新增 `scripts/music_healthcheck.py` 重测并重写 `catalog/music-verify.json`（7 provider，含酷我/Archive/Openverse/iTunes）；README 音乐行更新；catalog 注明 `music-bilibili` 只是源登记、无 provider |
| S-9 部分满足（新列全空、历史 0 行） | 已跑一轮探测（见 S-19）：列有值、历史 14,166 行 |
| S-11 部分满足（少量文档未更新；catalog 无校验） | `check_contracts` 已校验 catalog↔`live-verify.json`；`docs/api.md`/`mcp.md`/`scripts.md` 本轮同步 |
| S-12 部分满足（缺列；`embedding.md` 体积；契约只查内存 DDL） | S-18 已修；`embedding.md` 体积更新为约 60 MB 并写明 `-wal/-shm` 策略；新增「提交库与契约一致」检查（直接查 `data/state.db`） |
| S-13 部分满足（脚本契约不符） | 见 S-21：`scripts.md` 重写 |
| S-17 部分满足（A 级与许可矛盾、C 级已启用） | S-20：`tier` 重算；A 级仅剩 25 条平台自有接口（unknown 许可属正常，见 compliance §3 新说明）；91 条已启用点播站 `license=unlicensed` + note 留痕 |# doplayer 修正清单

> 状态：待评审（2026-12-07）
> 来源：doplayer（可本地部署的在线播放器）对其上游 cnstream 的依赖缺口。doplayer 项目暂缓启动，先在上游解决。
> 边界：本清单只提建议，不改变 cnstream 现有设计与规则；所有建议都按「只增不改、默认行为不变」写，是否采纳由维护者决定。
> 证据格式：`文件:行号` 相对仓库根目录。
> 优先级：P0 = 不解决则 doplayer 对应栏目无法按需求交付；P1 = 可绕过但会返工或有体验缺口；P2 = 文档与一致性。规模为粗估：小（半天到两天）、中（3–5 天）、大（1–2 周）。

## 0. 实施状态（2026-12-07，本次升级）

> 总览：17 条（S-8 已移除）+ §6 新增 5 条 → **完成 19 · 部分 1（S-4）· 决定不做 1（S-5）**。

| 条目 | 状态 | 落在哪里 |
|---|---|---|
| S-12 嵌入消费约定 | ✅ 完成 | `docs/embedding.md`；`data/schema.sql` 纳入 `probe` / `probe_history`；`scripts/check_contracts.py` 的「嵌入消费契约」 |
| S-15 候选流查询 + 映射落库 | ✅ 完成 | `cnstream-core` 新增 `candidates` 模块；`cnstream-server map` 写 `stream_channel` / `unmatched`（本次实测写入 7,993 条映射）；排序规则见 `docs/mapping.md` §9 |
| S-2 请求头策略（口径 A） | ✅ 完成 | `source.request_profile` + `rules.d/60-forward.yaml` 的 `header_profiles`；转发层按域名附加（默认空 = 不改行为）；`docs/compliance.md` §9 与 §9.1（斗鱼签名依据） |
| S-3 平台直播列表 | ✅ 完成 | `resolve::live::list_page`（分页/分区/排序）、`Room` 增 cover/viewers/category/is_live；`/live/categories`（哔哩哔哩/斗鱼）、`/live/featured`、`/live/rooms` 参数、`/live/platforms` 能力字段；未实现平台返回 501。新增 **`GET /live/rooms/{platform}/{room}/info`**（仅元数据）：YY（`live/detail` JSONP）、来疯（页面标题）、CC/AcFun/快手（列表扫描 + 5 分钟缓存）实测均返回 title/anchor |
| S-4 平台解析与 catalog | ◐ 7/10 可解析，YY 拉流无公开接口 | `cnstream-server verify` + `scripts/apply_live_verify.py` 写回 `implemented` / `last_verified_at` / `verify_method`。2026-12-07 复测：**可解析 7 个**（bilibili / huya / douyu / 快手（列表随机 + 缓存）/ cc / laifeng / inke）。ego 浏览器抓包结论：YY 公开拉流接口 `interface.yy.com/hls/new` 已 404，现役播放走 `stream-manager.yy.com/v3/channel/streams` 的 RTS 签名（页面内 fetch 也返回 403 `ErrAuthNotPass`，FLV 地址带 `rts_tk`/`secret`），不逆向签名无法取流；AcFun 访客登录被风控拒绝；抖音返回 HTML 需 cookie → 均按红线放弃 |
| S-5 聊天/弹幕网关 | ⛔ 不做（维护者决定 2026-12-07） | 只读弹幕网关不实施；见 §3「明确不改」 |
| S-6 音乐 provider 化 | ✅ 完成（调研后修正） | provider 声明 capabilities/auth；`resolve_detail()` 结构化；新增**酷我 provider**（搜索 + `antiserver` 直链，回源校验 `audio/*`、不缓存）；QQ 歌单迁到 `musicu.fcg`（旧端点已 404）；歌词改 `/api/get`（13 KB）并删掉无依据的 CC0 断言；封面查询改 `releasegroup:` + 1 req/s 限速 + 可识别 UA（修掉恒 503）；合规拒绝返回 **409** + 机器可读 `reason` |
| S-7 点播跨站搜索（选项 B） | ✅ 完成 | `GET /vod/search?q=&sites=all`（仅已启用站点、内存聚合、不落盘、12 并发 / 单站 4s / 总预算 10s）；`GET /vod/match`（3s 预算）；`/vod/sites` 增 health 字段；合规 §5 修订。维护者已启用实测可用的 **92 个** maccms 站（`scripts/enable_vod_sites.py --apply`）；其中含成人聚合站，建议按需再加站点级筛选 |
| S-9 探测字段与历史 | ✅ 完成 | `probe` 增 `protocol`/`codec`/`resolution`/`browser_playable`；新增 `probe_history`；HLS `CODECS`/`RESOLUTION` 解析；`probe.enabled` 已入配置并由 `70-schedule.yaml` 的间隔驱动（P0 已实现，P2–P4 仍待做） |
| S-10 转发细节 | ✅ 完成 | `per_domain_rps` 已实现；`X-Forwarded-Proto/Host`；解析结果缓存 300 秒；域名白名单可由源登记推导（开关默认关闭） |
| S-11 catalog/文档对账 | ✅ 完成 | `docs/api.md` 移除不存在的 `top`、补 `iptv` 别名；`source-types.md` 改五类；`catalog/live-platforms.yaml` 增 implemented/last_verified_at；OpenAPI 24 条路径全覆盖（`docs/openapi.json`） |
| S-13 脚本依赖与 CLI 契约 | ✅ 完成 | `requirements.txt`、`docs/scripts.md` |
| S-14 crate 兼容性 | ✅ 完成 | `docs/library.md`（版本约定 / 可链接模块 / rusqlite 约束） |
| S-16 点播站点健康 | ✅ 完成 | `scripts/vod_healthcheck.py` 实测 269 站：可用 92、不可用 177，写入 `vod_site.status` / `last_ok_at`（只在成功时写）；维护者已启用 92 个可用站，177 个不可用站保持停用 |
| S-17 源分级一致 | ✅ 完成 | `source.tier` 已补；41 条不一致源全部复核（`catalog/source-licenses.yaml`）：**14 条**有明确开源许可（MIT / GPL-3.0 / Apache-2.0）→ 记 license、升 B、保留启用；**27 条**上游无许可（含个人直链）→ 停用（C）。`maccms` 聚合站无许可一律 C，启用留痕于 `source.note` |
| S-1 源开关与分级 | ✅ 完成 | `?enabled_only=1`（列表/解析/站点/搜索，含义为「仅已启用」；`tier`/`license` 一并返回供调用方自行过滤）；响应增 `enabled`/`tier`/`license`；`Platform.supported` 改为显式字段 |

| S-18 库缺 `source.request_profile` 列 | ✅ 完成 | `COLUMN_ADDITIONS` 补列；`scripts/migrate_v1_extensions.py` 已运行并刷新 `meta.schema_extensions`（含 `source.request_profile`）；`check_contracts` 新增「提交库与契约一致」 |
| S-19 探测新列无数据 | ✅ 完成 | 新增 `cnstream-server probe --types tv,radio --per-channel 1`；本次实测 tv 11,836 / radio 2,330 条，`probe` 17,981 行、`probe_history` 14,166 行，protocol/resolution/browser_playable 均有值 |
| S-20 `tier` 与许可不一致 | ✅ 完成 | 新增 `scripts/recompute_tiers.py`：maccms 无许可一律 C，已启用点播站 `license=unlicensed`；结果 A/unknown 25（平台自有接口）、B/开放许可 17、C/unlicensed 91、C/unknown 223 |
| S-21 `scripts.md` 与实际不符 | ✅ 完成 | 按脚本真实行为重写：`collect.py` 无参数、读 `catalog/sources.yaml`；`live_probe.py` 只打印不写库；写库探测改用 `cnstream-server probe` |
| S-22 数据卫生 | ✅ 完成 | `map_run` 不再把命中项写进 `unmatched`；`map --reset-unmatched` 重建（16,388 → 12,517）；`map_channels` 删除孤儿 `stream_channel`（25 → 0）；`embedding.md` 写明 `-wal/-shm` 不入库、提交前 checkpoint |

> 决策记录：S-2 选口径 A；S-7 选 B（严格限定）；S-3 选「保留并完善」；S-6 先做 GitHub/接口调研与 provider 化，登录态路线暂不做。
> 2026-12-07 追加决策：启用 92 个实测可用的点播站；41 条 C 级源按许可复核处理（14 升 B、27 停用）；**S-5 弹幕不做**；5 个解析失败平台继续研究。
> 2026-12-07 后续：快手已修好（推荐列表随机 + 5 分钟缓存，实测可解析，7/10）；登录态只保留能力声明、不接入（`docs/login-state.md`）；点播搜索默认过滤成人分类（`vod.exclude_categories`，`include_adult=1` 可绕过）。
> 2026-12-07 收尾：用 ego 浏览器补抓平台接口——YY 详情（`live/detail` JSONP）、来疯页面标题、CC/AcFun 列表元数据，新增 `GET /live/rooms/{platform}/{room}/info`；S-3 完成。YY 拉流确认需 RTS 签名，S-4 保持部分完成。
## 0. doplayer 的依赖边界

- doplayer 嵌入本项目的产出物：`cnstream-core`（Rust 库，MIT，`server/Cargo.toml:8`）、`data/state.db`（`meta.schema_version = cnstream/db/v1`）、`config/`、`catalog/`、`scripts/`。它链接 core 的 `forward`、`parse`、`store`、`probe`、`resolve`，只读 `state.db`，并以子进程运行 `scripts/` 做采集与探测；不启动 cnstream-server，也不经 HTTP 调用它。
- 它需要本项目提供：可作为库链接的稳定接口、可只读消费的数据 schema、可作为子进程调用的脚本，以及平台直播、点播、音乐的解析能力。
- 它不需要本项目：作为独立服务运行；采集或存储运营商专网与组播（`docs/compliance.md:14`、`docs/source-types.md:28`）；改变 `data/state.db` 的入库规则（`docs/rules.md:52-61`）。

## 1. 与本项目现有规则的关系

| 规则 | 本清单如何遵守 |
|---|---|
| 规则 1：录入时间与最后可用时间（`docs/rules.md:6-21`） | 不改变 `last_ok_at`「元数据可用、不等于能播」的语义；探测字段另立 |
| 规则 2：数据可回溯来源（`docs/rules.md:23-34`） | 新增的探测历史表带 `source_id` 或可 join 到 `source` 的键 |
| 规则 3：引用登记与 GPL 边界（`docs/rules.md:36-43`） | 弹幕与音乐适配器若参考第三方实现，登记 `docs/REFERENCES.md`；GPL 项目只借鉴接口形态与签名公式 |
| 规则 4：数据库必须入库（`docs/rules.md:52-61`） | 不提议改动；doplayer 不 vendor `state.db` |
| 提交前检查（`docs/rules.md:63-69`） | 改 schema 的条目同步 `data/schema.sql` 与 `docs/data-model.md`；`python scripts/check_contracts.py` 通过 |

## 2. 条目

### S-1 源开关与许可没有在 API 层生效（P2 · 小 · 对 doplayer 无影响）

**现象与证据**

- 直播平台清单的 `supported` 由备注文字推断：`server/crates/server/src/extra.rs:29`。
- 直播间列表与解析不检查源的 `enabled`：`extra.rs:33-49`。
- 点播站点直接读数据库 `source` 表，不看配置开关：`extra.rs:52-57`。
- 配置现状：`config/sources.d/30-live.yaml` 13 条全部 `enabled: false`；`50-music.yaml` 8 条全部 `enabled: false`；`40-vod.yaml` 269 条关闭、3 条开启。
- 合规文档已定义分级：`docs/compliance.md:21-26`。

**影响**：对 doplayer 无影响，它直接读 `state.db` 的 `enabled`、`license`、`origin` 过滤。只影响 cnstream 自身的独立使用：关闭或无许可的源仍出现在接口结果里。

**建议（兼容做法）**

1. `source` 表已有 `enabled`、`license`、`robots`、`origin`（`data/schema.sql:9-27`），无需增列；把合规文档的 A/B/C/D 分级（`docs/compliance.md:21-26`）映射到 `origin` 与 `license`，或在表中补 `tier` 列，并同步 `docs/data-model.md`。
2. 现有端点默认行为不变（仍返回全部）；新增查询参数 `?enabled_only=1`（或配置 `api.respect_enabled`，默认 `false`），只返回 `enabled=true` 且分级允许的源。
3. 响应条目增加 `enabled`、`tier`、`license`（只增字段）。
4. `live_platforms` 的 `supported` 改为 `Platform` 上的显式字段，不再从 `note` 推断。

**验收**：带 `enabled_only=1` 时关闭的源不出现在列表、也不生成播放地址；不带参数时行为与现在一致；管理口能看到全部。

**不做**：不改变默认返回集合；不把 C、D 类源改为默认开启。

### S-2 解析层与转发层的请求头策略不一致，并与合规红线冲突（P0 · 中 · 需决策）

**现象与证据**

- 解析层对平台接口带浏览器 UA 和平台自己的 Referer：`server/crates/core/src/resolve/shared.rs:15-16`；斗鱼解析另外自算 `auth=md5(rid+time)` 并带 Referer：`resolve/live.rs:105-111`；网易云外链也带 Referer：`resolve/music.rs:58`。
- 转发层不注入 Referer，UA 是 `cnstream/<version>`：`config/rules.d/60-forward.yaml:9-10`。
- 结果：媒体请求被平台 CDN 拒绝并返回 `blocked`（`docs/api.md:149` 已写明）。
- 红线第 2 条「不通过伪造 Referer / UA / Cookie 绕过防盗链」（`docs/compliance.md:13`）与解析层的做法冲突。
- `docs/source-types.md:49` 已写明 live 类「通常带签名参数、需正确 Referer」，`:50`「不做签名逆向」，`:52-54`「默认 `enabled: false`，只保留框架」「建议先不投入实现」，与已实现的 10 个平台解析器（`README.md:13`）不一致。

**影响**：网络直播和在线音乐要么不可播，要么依赖与自家合规文档冲突的实现。

**建议（两条路二选一，由维护者裁决）**

- **A 口径分层**：把「浏览器访问平台公开页面时自然发送的 Referer、Origin、UA」与「伪造 Cookie、票据、逆向签名」分开。前者允许，后者继续禁止。斗鱼的自算签名要么按新口径保留并写明依据与来源，要么移除。
- **B 维持严格口径**：移除解析层的 Referer 与签名，平台不可播时返回明确的 `blocked` 原因。

**无论选哪条都要做**

1. 源登记增加 `request_profile`（`referer`、`origin`、`user_agent`、`extra_headers`），解析层与转发层共用；转发层按目标域名匹配后附加。
2. 域名白名单从 `["*"]` 收紧为源登记推导出的域名集合（`60-forward.yaml:5`）。
3. `docs/compliance.md`、`docs/source-types.md` 与代码对齐。

**验收**：文档与代码一致；每个平台的请求头策略在源配置里可见；被拦截时返回 `blocked` 与原因。

**说明**：平台服务条款与法律风险由维护者与使用者自行评估。嵌入后 doplayer 继承本项目的请求头策略与转发配置（`60-forward.yaml`），不新增签名逆向。

### S-3 直播列表缺分类、分页、封面，详情字段不全（P0 · 大 · 前提：先统一 source-types.md 的结论）

**现象与证据**

- 列表接口只返回 `id / title / anchor / viewers`：`extra.rs:37`；`viewers` 只从 `online` 或 `totalCount` 取。
- `list()` 没有分类与分页参数，各平台写死首页或固定分区：`resolve/live.rs:38-88`（B 站 `page=1&page_size=30`、斗鱼 `directory/2_1/1`、YY 用「热门」搜索、抖音从 HTML 抓房间号且标题为空 `:83`）。
- 详情缺标题与主播：斗鱼、网易 CC、YY、来疯、AcFun 都返回空串（`live.rs:111`、`:136`、`:143`、`:163`、`:179`）。
- `Room.extra` 已保存平台原始 JSON（`live.rs:29`），封面、热度、分区字段都在里面，只是没有映射出来。

**前提**：`docs/source-types.md:52-54` 的结论是 live 类「先不投入实现」。本条目的工作只有在维护者决定「保留并完善平台直播」之后才有意义；否则应改为冻结或下线平台解析器。

**建议（兼容做法）**

1. 保留 `list(c, id)` 签名，新增 `list_page(c, id, opts)`（`category`、`page`、`page_size`、`sort`），旧函数作为 `page=1` 的包装。`cnstream-core` 是库，避免破坏性签名变更。
2. `Room` 增 `cover`、`viewers`、`category_id`、`category_name`、`is_live`，从 `extra` 映射。
3. 新端点：`GET /api/v1/live/categories?platform=`；`GET /api/v1/live/rooms` 增 `category`、`page`、`pageSize`、`sort`（缺省行为不变）；`GET /api/v1/live/featured?limit=` 跨平台热门。
4. 详情补 `title` 与 `anchor`。
5. 平台元数据（catalog）增加 `paginatable`、`has_categories`、`has_cover`，供调用方决定是否显示筛选。

**验收**：斗鱼至少 3 个分区、每区可翻页；列表字段齐全；未实现的平台仍返回 501；不带新参数时行为与现在一致。

**doplayer 侧**：直接调用 `resolve::live` 现有的 `list()`，文字卡加热度，无封面、无分类、无分页。

### S-4 部分平台的解析依赖首页列表；斗鱼状态不一致（P0 · 中）

**现象与证据**

- 快手、映客的解析是「重新拉首页列表，再找这个房间」：`live.rs:114-115`、`:166-167`。房间不在首页就解析失败。
- 斗鱼：catalog 标 `verified`（`catalog/live-platforms.yaml:24-32`），代码已实现（`live.rs:105-112`），但 `TODO.md:19` 记「取不到地址」。
- `TODO.md:20` 记快手、YY、来疯、映客、AcFun、抖音的解析待逐个验证。

**建议**

1. 快手、映客改用房间详情接口，或在列表项里带上播放地址。
2. 斗鱼先实测定位：接口变更、签名失效还是防盗链。
3. catalog 增加 `implemented`、`last_verified_at`、`verify_method`；提供 `cnstream verify --platform <id>`（`server/src/cli.rs` 已有 `healthcheck` 模式可参照），结果写回 catalog。

**验收**：catalog 的 `verified` 与实测一致；房间不在首页也能解析。

### S-5 没有聊天与弹幕接口（P1 · 大 · 需决策）

**现象与证据**：全仓没有 websocket、chat 或弹幕相关代码；`docs/api.md` 第 6 节只列了平台、列表、解析三个接口。

**建议**

1. 新增只读弹幕网关：`WS /api/v1/live/rooms/{platform}/{room}/chat`，统一消息 `{type: chat|gift|enter|system, sender, text, ts}`。
2. 每平台一个适配器，实现 `subscribe(room)`；不提供发送。
3. 配置 `chat.enabled` 默认 `false`；关闭时不暴露端点。
4. 限流、断线重连、单连接队列上限。
5. 按规则 3 登记 `docs/REFERENCES.md`：协议来源与参考实现的许可；GPL 参考实现只借鉴协议形态。

**合规提示**：只做匿名接收，不存储用户标识；平台服务条款风险由使用者自担，并在文档写明。

**验收**：开启后能收到消息；关闭时端点不存在；文档写明许可与风险。

**嵌入后**：由 doplayer 的 `chat` 模块在进程内实现，不经 HTTP。

### S-6 音乐解析全部失效，能力与结构不足（P0 · 大 · 需决策）

**现象与证据**

- 三家免登录直链都失效：网易云外链跳 404、酷狗返回 30020、QQ 需要登录签名（`docs/api.md:179`、`TODO.md:31-33`）。
- QQ 音乐搜索接口返回 500（`TODO.md:32`、`resolve/music.rs:13`）。
- `resolve()` 只返回 URL 字符串，没有请求头、有效期与音质（`music.rs:55-64`）。
- `Song` 没有封面与歌词（`music.rs:9`）；酷狗没有歌单（`music.rs:50`）。
- 平台清单硬编码在 `music.rs:11-15`，与 `config/sources.d/50-music.yaml` 脱节；`README.md:5` 称平台脚本可配置。
- catalog 与文档矛盾：`catalog/music-platforms.yaml:16-18` 称网易云外链可用。

**建议**

1. **平台 provider 化**：每个 provider 声明能力（`search`、`playlist`、`resolve`、`lyrics`、`cover`）与鉴权要求（`none`、`api_key`、`user_cookie`）；`GET /api/v1/music/platforms` 返回这些能力。
2. **解析结果结构化**：新增 `resolve_detail()` 返回 `{url, protocol, headers, expires_at, quality, bitrate}`，旧 `resolve()` 保留为包装；经转发层时带上所需请求头；缓存不超过 5 分钟（`TODO.md:22`）。
3. **音源路线**（按合规风险从低到高，需维护者选择）：
   - 官方开放平台接口（需要注册应用与 key，能力受限，具体待验证）；
   - 用户自备登录态（与 `docs/compliance.md:15`「不采集需要登录才能访问的源」冲突，要走这条路需要先决定是否把红线改成「仅限使用者本人账号、本机存储、不共享」）；
   - 放弃在线播放，只保留搜索与歌单作为发现层。
4. **歌词与封面**：歌词可接开放服务（例如 LRCLIB，无需鉴权，待验证），封面用 MusicBrainz 与 Cover Art Archive；字段与许可随响应下发。
5. 修 catalog，使「外链可用」等描述与实测一致；`docs/source-types.md` 从「四类源」更新为五类（`README.md:3`）。

**验收**：每个 provider 的能力与鉴权要求在接口里可见；解析失败返回 `music_resolve_unavailable` 并给出原因；catalog 与实测一致。

### S-7 点播缺跨站搜索与「有没有源」的匹配（P0 · 中 · 需决策）

**现象与证据**

- 搜索必须指定站点：`docs/api.md:166`、`resolve/vod.rs:65-68`（`wd=` 单站查询）。
- 站点列表来自数据库，不带开关与健康状态：`extra.rs:52-57`。
- `TODO.md:26` 记「确认当前可访问的苹果 CMS 资源站，并用真实站点验证搜索、详情与单集解析」：目前 3 个开启的站点是否真的可用尚未验证。
- 合规文档对点播要求最严：`docs/compliance.md:41-49` 默认禁止「存储、聚合、分发播放地址」与「建影视作品库、做站源切换与镜像发现」。

**doplayer 的期望**：以搜索为主，确定影片名称后再匹配平台是否有源。

**建议（两个选项）**

- **A 不改合规**：保持单站搜索，doplayer 在客户端并发调用并自行聚合。cnstream 无需改动。
- **B 修订合规 §5**：允许「查询时、内存中、仅元数据、仅已启用站点」的跨站搜索，不落盘、不建库、不缓存超过 60 秒、不做排序推荐与镜像发现。接口形态：`GET /api/v1/vod/search?q=&sites=all` 返回按标题归一化聚合的 `{title, year, kind, poster, sites: [{site_id, site_name, id, remark}]}`；`GET /api/v1/vod/match?title=&year=` 只回答「有没有源」。

**无论选哪条都要做**

1. 先完成 `TODO.md:26`：实测可用站点，把不可达的关掉。
2. `GET /api/v1/vod/sites` 增加 `enabled`、`tier`、`license`、`health`、`last_ok_at`（只增字段），默认行为不变。

**验收**：关闭的站点不参与搜索；选 B 时同一影片在多个站点的条目合并为一条，`match` 在 3 秒内返回。

**doplayer 侧**：逐站调用 `resolve::vod::search` 后在进程内聚合。

### S-8 回看字段与映射查询（已移除）

维护者决定：不要求在 cnstream 实现回看功能；IPTV 机顶盒相关内容不在本项目调整，由 IPTV 侧对齐。

### S-9 探测未启用，字段不全（P1 · 中）

**现象与证据**：`TODO.md:7-15` 列了完整探测、探测历史、分频调度、域名生命周期、每域名限速；探测表只留最新一条（`server/crates/server/src/store.rs:80`）；`config/settings.yaml:27-29` 探测关闭；`config/rules.d/70-schedule.yaml` 只校验不调度（`server/crates/core/src/config/rules.rs:361`）；`docs/data-model.md:122` 写「不建探测表」；`docs/source-types.md:25` 已要求记录编码、分辨率、码率并标记浏览器不可播。提交的 `state.db` 里已有 `probe` 表（实测），但 `data/schema.sql` 与 `docs/data-model.md:122` 都没有列它。

**影响**：浏览器能否播放（HEVC、FLV）未知；起播只能顺序试 8 个源（`docs/api.md:120-125`）。

**建议**：开启可达性探测并定时调度；补 `codec`、`resolution`、`protocol`、`browser_playable`；探测历史表带 `source_id`（规则 2）；同步 `data/schema.sql` 与 `docs/data-model.md`。

**验收**：`/api/v1/play/{id}` 优先返回已验证可播的源。

### S-10 转发策略与签名的细节（P1 · 小）

**现象与证据**

- 签名有效期 24 小时、域名白名单 `["*"]`（`config/rules.d/60-forward.yaml:4-5`）。
- `per_domain_rps: 5` 声明了但未实现（`60-forward.yaml:13`；`TODO.md:15`）。
- 转发基址取 Host 头且固定 http（`server/src/forward.rs:57-58`）。
- 解析结果没有短期缓存（`TODO.md:22`）。
- HLS 改写已覆盖分片、`EXT-X-MEDIA`、`EXT-X-KEY`、`EXT-X-MAP`（`server/crates/core/src/forward/hls.rs:27-42`），这部分不需要动。

**建议**：实现或删除每域名限速；支持 `X-Forwarded-Proto` 与 `X-Forwarded-Host`；解析结果缓存不超过 5 分钟；域名白名单由源登记推导。

### S-11 catalog、文档与代码对账（P2 · 小）

- `docs/api.md:129-132` 的示例用了 `top` 参数，实现里没有（`server/src/playlist.rs:18-25`）；`kind=iptv` 别名未写（`playlist.rs:63`）。
- `docs/source-types.md:1-13` 仍写「四类源」，`README.md:3` 已是五类；`docs/source-types.md:41` 的频率数 2,408 与 cnrtinfos 的 2,508 不一致。
- `README.md:5` 称平台脚本可配置，实际硬编码（`resolve/live.rs:10-25`、`resolve/music.rs:11-15`）。
- `catalog/live-platforms.yaml:96-122` 标酷狗、秀色、咪咕 `verified`，代码里是「未实现」（`live.rs:22-24`）。
- OpenAPI 只登记 3 个端点（`server/src/http.rs:23`），与 `docs/api.md:74` 的「路由全覆盖」不符。

**建议**：运行时导出 `openapi.json` 并入库；catalog 增加 `implemented` 与 `last_verified_at`，CI 校验 catalog 与代码一致。

### S-12 `state.db` 的嵌入消费约定（P0 · 小）

**现象与证据**

- `data/schema.sql:6` 有 `meta` 表，实测 `meta.schema_version = cnstream/db/v1`。
- doplayer 只读依赖的表与列：`source`（`enabled`、`license`、`robots`、`origin`）、`stream`、`stream_source`、`stream_channel`、`vod_site`、`probe`。
- `probe` 表由运行时创建（`server/crates/server/src/store.rs:80`），不在 `data/schema.sql` 里。
- 库以 WAL 打开（`data/schema.sql:3`），规则 4 要求提交前 `wal_checkpoint(TRUNCATE)`（`docs/rules.md:58`）。

**建议**

1. 在 `docs/data-model.md` 写明「同版本内只增列、不改不删」，并列出 doplayer 依赖的表与列。
2. 把 `probe` 表纳入 `data/schema.sql` 与 `docs/data-model.md`，或写明它缺失时消费方应如何处理。
3. 写明只读连接与采集器并发写的约定（WAL、只读 URI、`-wal`/`-shm` 文件的处理）。
4. 写明 `state.db` 的提交节奏（规则 4：里程碑提交）与下游工作副本的关系。

**验收**：doplayer 能据文档只读消费，并据 `meta.schema_version` 判断兼容性。

### S-13 脚本的依赖声明与 CLI 契约（P1 · 小）

**现象与证据**：`scripts/` 下有 40 多个 Python 脚本（`collect.py`、`live_probe.py`、`match.py`、`import_cnrtinfos.py`、`check_contracts.py`、`scan_redlines.py` 等），仓库内没有 `requirements.txt` 或 `pyproject.toml`（实测）。

**影响**：doplayer 以子进程运行这些脚本做采集与探测，需要知道依赖、参数、退出码与输出位置。

**建议**：补依赖清单并写明 Python 版本；为 doplayer 会用到的入口写清参数、退出码、输出路径、工作目录约定与是否幂等。

**验收**：doplayer 能以子进程跑 `collect.py` 与 `check_contracts.py` 并据退出码判断结果。

### S-14 `cnstream-core` 作为库的兼容性（P1 · 小）

**现象与证据**：`server/crates/core/Cargo.toml:2-8` 版本为 `0.1.0`，没有变更约定；`resolve::live::list(c, id)` 等签名会被 doplayer 直接调用；依赖 rusqlite 0.37（`Cargo.toml:21`），与 cnepg 的 0.32 并存。

**建议**：写明 crate 版本号随公开接口变更递增；保持现有函数签名，新增能力用新函数（S-3 已按此处理）；在 `docs/` 里说明哪些模块可供外部链接。

**验收**：doplayer 锁定版本后升级不会因签名变化而编译失败。

### S-15 频道到候选流的查询在 server crate，映射未落库（P0 · 中）

**现象与证据**

- `stream_channel` 与 `unmatched` 实测都是 0 行；`scripts/_cnmatch.py` 没有写入，`TODO.md:12` 未完成。
- 候选查询在 server crate：`server/crates/server/src/playlist.rs:33-44`（`Cand`、`channel_candidates`），依赖 `AppState`；分组逻辑在 `playlist.rs:161` 的 `grouped_candidates`。
- 锚点匹配本身在 core：`server/crates/core/src/anchor`（`AnchorIndex::find`）。

**影响**：doplayer 链接 core 后拿不到「某频道的候选流」，选源无法实现。

**建议**

1. 把 `load_items`、`grouped_candidates`、`channel_candidates` 移到 `cnstream-core`，签名改为「数据库连接 + `AnchorIndex` + media + 台号」，不依赖 `AppState`。
2. 完成映射落库（`TODO.md:12`）：把匹配结果写入 `stream_channel`（`evidence`、`score`、`mapped_at`）；模糊匹配仍需人工（`docs/mapping.md:42-43`）。
3. 排序规则（tvg 命中 → 独立来源数 → 探测 → 画质 → 官方 → 裸 IP → 优先级）写进 `docs/data-model.md` 或 `docs/mapping.md`。

**验收**：doplayer 能用 core 的函数取得某频道的候选流并按同一规则排序；`stream_channel` 有数据。

### S-16 点播站点的健康状态为空（P1 · 小）

**现象与证据**：`vod_site` 269 行的 `status` 与 `last_ok_at` 全为空（实测）；`TODO.md:26` 记「确认当前可访问的苹果 CMS 资源站，并用真实站点验证搜索、详情与单集解析」。

**影响**：doplayer 无法从库里判断哪些站点可用。

**建议**：完成 `TODO.md:26` 的实测，把结果写入 `vod_site.status` 与 `last_ok_at`（规则 1：只在真正成功时写入）。

**验收**：可用与不可用的站点在库中可区分。

### S-17 源分级与默认开关不一致（P1 · 小）

**现象与证据**：`docs/compliance.md:25` 规定 C 类（无许可的聚合站/分享仓库）默认关闭；但 `state.db` 里已启用的 38 条 iptv 源中 36 条是 `origin = community` 且 `license = unknown`（实测），已启用的 radio 2 条、vod 3 条同样如此。

**影响**：下游若按合规口径过滤，电视直播初始只剩 2 条源；若按 `enabled` 放行，则多数源许可未注明。

**建议**：复核这批源的许可并更新 `license` 与 `origin`；在 `source` 表补 `tier` 列（A/B/C/D）并让 `enabled` 与分级一致；`docs/compliance.md` 与配置保持一致。

**验收**：每条已启用的源都能说明分级与许可依据。

## 3. 明确不改的部分

- `data/state.db` 继续随仓库提交（规则 4）。
- **不实现聊天/弹幕网关（S-5，维护者 2026-12-07 决定）**；接口文档与 `docs/api.md` 不新增 WS 端点，也不预留骨架。
- 红线第 3、5、6 条（专网与组播、开放代理、VOD 播放地址不落盘）不变。
- `last_ok_at` 的语义不变。
- 现有端点在不带新参数时的返回集合不变。
- 不作为独立服务运行；`state.db` 的提交规则不变（规则 4），doplayer 使用自己的工作副本。
- 不实现回看与机顶盒相关能力；IPTV 机顶盒信息在 IPTV 侧对齐。

## 4. 建议顺序

| 顺序 | 条目 | 解锁 | 规模 |
|---|---|---|---|
| 1 | S-12 `state.db` 的嵌入消费约定 | doplayer 的数据读取 | 小 |
| 2 | S-15 候选流查询与映射落库 | 选源 | 中 |
| 3 | S-2 请求头策略与合规裁决 | 网络直播与音乐的可播性 | 中（需决策） |
| 4 | S-3、S-4 直播列表与解析 | 网络直播的斗鱼形态 | 大 + 中（需先统一 source-types.md） |
| 5 | S-7 点播跨站搜索与匹配、S-16 站点健康 | 视频点播主路径 | 中 + 小（需决策） |
| 6 | S-6 音乐 provider 化 | 在线音乐 | 大（需决策） |
| 7 | S-13 脚本依赖与 CLI 契约、S-14 crate 兼容性 | 刷新任务与长期升级 | 小 |
| 8 | S-5 聊天网关 | 聊天窗口（可选） | 大（需决策） |
| 9 | S-9、S-10、S-11、S-17、S-1 | 稳定性与一致性 | 小到中 |

S-8 已移除（见该节）。

## 5. 采纳后的自检

- [ ] 改 schema 的条目已同步 `data/schema.sql` 与 `docs/data-model.md`
- [ ] 新表可回溯到 `source`（规则 2）
- [ ] 新引用已登记 `docs/REFERENCES.md`（规则 3）
- [ ] `python scripts/check_contracts.py` 通过
- [ ] 现有端点的默认行为未变（新增字段与参数均为可选）
- [ ] `docs/compliance.md`、`docs/source-types.md` 与代码一致
- [ ] `state.db` 的 `meta.schema_version` 与 doplayer 锁定版本一致；`data/schema.sql` 与 `docs/data-model.md` 覆盖 doplayer 依赖的表

## 6. doplayer 侧核验（2026-12-07）

上游已按本清单升级到 v0.1.1（提交 6fc3d9f）。doplayer 侧只读核验：`python scripts/check_contracts.py` 14/14 通过；`state.db` 用只读连接查询。

| 条目 | 结论 | 依据 |
|---|---|---|
| S-1 | 部分满足 | `extra.rs` 已按 enabled 过滤并返回 tier/license；但 `/vod/detail`、`/vod/resolve` 与音乐端点没有 `enabled_only`；`compliant()` 只看 enabled，与 `api.md:23` 的措辞不一致 |
| S-2 | 部分满足 | 源登记有 `request_profile`，转发层按域名附加；但解析层仍硬编码 UA 与 Referer，`allow_domains` 仍为 `["*"]`，媒体 CDN 域名不匹配，无 `blocked` 原因码；斗鱼签名保留并写进 `compliance.md` |
| S-3 | 已满足 | `list_page`、`categories`、封面与详情标题；未实现平台 501 |
| S-4 | 部分满足 | 有 `verify` 命令与 `live-verify.json`；映客、快手解析仍靠列表扫描；catalog 的 `implemented=7` 与代码 10 个平台不一致 |
| S-5 | 不适用 | 维护者决定不做；doplayer 也移除聊天（D-4） |
| S-6 | 部分满足 | provider 能力、结构化解析、歌词封面已做；`music-verify.json` 仍是 12-04 的旧记录；`README.md:15` 未更新；provider 7 个与 `50-music.yaml` 8 条不对齐 |
| S-7 | 已满足 | 跨站搜索与 `match` 端点；只查已启用站点，不落盘 |
| S-8 | 不适用 | 无回看实现 |
| S-9 | 部分满足 | 探测字段、调度与入库已做；但入库的 `probe` 新列全为空、`probe_history` 0 行 |
| S-10 | 已满足 | 每域名限速、`X-Forwarded`、解析缓存、白名单可推导 |
| S-11 | 部分满足 | `docs/openapi.json` 已入库；少量文档未更新；catalog 与代码无校验 |
| S-12 | 部分满足 | schema 与表列基本到位；但 `state.db` 缺 `source.request_profile` 列（见 S-18），`embedding.md` 写「约 35 MB」实为 60.8 MB，契约校验只查内存里的 `schema.sql` |
| S-13 | 部分满足 | `requirements.txt` 与 `docs/scripts.md` 已有；脚本契约描述与实际不符（见 S-21） |
| S-14 | 已满足 | `docs/library.md`；crate 0.1.1；旧签名保留 |
| S-15 | 已满足 | `candidates.rs` 全部以 `&Connection` 与 `&AnchorIndex` 为参数；`stream_channel` 7,993 行 |
| S-16 | 已满足 | `vod_site` 的 `status` 与 `last_ok_at` 已填 |
| S-17 | 部分满足 | `tier` 全非空，已启用源里 community+unknown 为 0；但 A 级与许可矛盾、C 级已启用（见 S-20） |

### 新增条目

- **S-18 `state.db` 缺 `source.request_profile` 列（阻塞 · 小）**：`schema.sql:22` 有该列，`store.rs:117` 的 INSERT 需要它，`COLUMN_ADDITIONS`（`store.rs:294-301`）未补，`migrate_v1_extensions.py:24,93` 有迁移但提交的库没跑过（实测 `meta.schema_extensions` 不含它）。修法：跑一次迁移并重新提交 `state.db`，或把该列加进 `COLUMN_ADDITIONS`。验收：`cnstream-server collect` 在提交的库上能跑通。
- **S-19 探测新列没有数据（P1 · 小）**：`probe` 的 `protocol`、`codec`、`resolution`、`browser_playable` 全为 NULL，`probe_history` 0 行，最近一次探测是 12-06。验收：跑一轮探测并提交。
- **S-20 `tier` 与许可不一致（P1 · 小）**：202 条源 `tier = A` 且 `license = unknown`（其中 177 条 maccms），与 `compliance.md` 的「无许可一律 C」矛盾；91 条已启用的 C 级点播站与「C 默认关闭」只靠 note 解释。验收：每条已启用源的分级与许可自洽。
- **S-21 `docs/scripts.md` 与实际不符（P2 · 小）**：文档写 `collect.py` 有 `--types`、`--refresh` 等参数、`live_probe.py` 会写库，实际这些参数属于 `cnstream-server collect`，两个脚本没有参数解析。验收：文档与脚本一致。
- **S-22 数据卫生（P2 · 小）**：`unmatched` 16,388 行里约 26% 的名称其实已映射（`candidates.rs:230` 在匹配成功分支也调用了 `unmatched_from`；此比例来自核验子代理，未复算）；`stream_channel` 有 25 行 `stream_key` 在 `stream` 表不存在；`state.db` 的 `-wal` 与 `-shm` 未跟踪。验收：映射与未映射不重叠，孤儿键为 0，三文件同提交或明确说明。

### 6.1 第二轮核验（2026-12-07 晚）

维护者的第二轮改动全部在工作区，**未提交、未打标签**（HEAD 仍是 6fc3d9f / v0.1.1）。以下针对工作区当前状态。

| 条目 | 结论 | 缺口 |
|---|---|---|
| S-18 | 部分满足 | 工作区库已有 `source.request_profile` 列，`COLUMN_ADDITIONS`（`store.rs:302-310`）已含该列，`check_contracts.py` 改为校验真实 `state.db`（15/15 通过）；但 `schema.sql:245`、`data-model.md:113`、`embedding.md:23` 的 `meta.schema_extensions` 仍写 3 项，HEAD 的库没有该列 |
| S-19 | 部分满足 | `probe` 17,981 行里 `protocol` 与 `browser_playable` 各 10,779 行非空，`probe_history` 14,166 行；`codec` 只有 13 行、`resolution` 194 行；`browser_playable` 是按 protocol 与 codec 推导的，且有 9,104 行「可播但探测失败」，不能当作实测可播 |
| S-20 | 已满足 | 25 条 A 级且许可未注明都是停用的平台源；91 条已启用 C 级点播源标 `license = unlicensed`，`compliance.md:31-34` 有说明 |
| S-21 | 部分满足 | `scripts.md` §1 已与实际一致；§5（`:99-101`）仍写旧契约；`music_healthcheck.py` 未登记，且结果硬编码、退出码恒 0 |
| S-22 | 已满足 | `unmatched` 与已映射名称的重叠为 0；孤儿键 0；`-wal`、`-shm` 被忽略 |
| S-1 | 部分满足 | 点播详情、解析与音乐端点已加门禁；`/play` 与 `/playlist` 仍不按 `enabled` 过滤 |
| S-2 | 部分满足 | 新增 `forward_upstream_blocked`；解析层仍不读 `request_profile`，`allow_domains` 仍为 `["*"]`，库里 `request_profile` 356 行全为空（配置有 17 条） |
| S-4 | 部分满足 | catalog 与代码的 `implemented` 已对齐（10 个）；映客、快手仍靠列表扫描 |
| S-6 | 部分满足 | `music-verify.json` 已重测但被 gitignore；provider 7 个与 `50-music.yaml` 8 条不对齐 |
| S-11、S-12、S-13 | 部分满足 | `api.md:23` 与 `:28` 的措辞、`meta.schema_extensions` 的 3 处文档、`scripts.md:99-101` |

风险：`export_sources_d.py` 重跑会抹掉配置里的 `request_profile`；探测走转发策略，非 80、443、8080 端口的流永远探测失败；`stream_channel` 没有一条 `id-equal` 证据。

doplayer 侧：暂不能锁新版本（没有提交与标签）；`browser_playable` 按推导值对待。

### 6.2 第三轮核验（v0.1.2，2026-12-07 晚）

已提交 8920fd8 并打标签 v0.1.2，工作区干净，`state.db` 已入库，`check_contracts.py` 15/15 通过。

- S-18 阻塞项已解决；S-20、S-22 已满足；S-19 的 `protocol` 与 `browser_playable` 各 10,779 行，`probe_history` 14,166 行。
- S-4：catalog 拆成 `supported` 与 `implemented`（10）、`verified_resolve`（7）与 `status`；新增 `GET /live/rooms/{platform}/{room}/info`；YY、AcFun、抖音按红线放弃。
- S-6：新增酷我 provider；`music_resolve_unavailable` 返回 409 加 `reason`。
- S-2：解析层保持各平台固定策略，`request_profile` 供转发层按域名使用；`allow_domains` 推导默认关闭。

仍需处理：

1. `data/schema.sql:245`、`docs/data-model.md:113`、`docs/embedding.md:23` 的 `meta.schema_extensions` 仍写 3 项，缺 `source.request_profile`；按 `schema.sql` 新建的库过不了 `check_contracts.py:205`。
2. 库里 `source.request_profile` 全为空（配置有 17 条），`header_profiles` 为空。
3. `docs/api.md:28` 的 502 与代码的 409（`extra.rs:473`）不一致。
4. `docs/scripts.md` §5（`:99-101`）与 §1 矛盾；`music_healthcheck.py` 未登记。
5. `probe` 的 `codec` 13 行、`resolution` 194 行；`browser_playable` 的推导语义未写进文档。
6. `catalog/music-verify.json` 仍被 `.gitignore:49` 忽略。

doplayer 侧：`browser_playable` 按推导值对待；可以锁 v0.1.2。