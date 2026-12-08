# CNStream Server 接口文档

> 适用版本：v0.1.2
> 机器可读版本：运行中的服务 `GET /openapi.json`，渲染页 `GET /docs`。本文解释概念与约定。

## 1. 基本约定

- 前缀：所有 REST 接口在 `/api/v1/` 下；媒体转发在 `/p/`；MCP 在 `/mcp`。
- 默认只监听 `127.0.0.1:8931`。需要局域网访问时用 `--listen` 指定具体地址，并同步调整 `rules.d/60-forward.yaml`。
- 每个响应都带 `X-Cnstream-Config: <version>`，表示生成该响应时生效的配置版本（配置文件哈希的短哈希）。
- 错误统一用 RFC 9457 `application/problem+json`：

```json
{ "type": "https://github.com/dolacmeo/cnstream/blob/main/docs/api.md#errors", "title": "Unprocessable Entity", "status": 422, "detail": "validate rules.d/70-schedule.yaml: egress: invalid interval 'never'", "code": "config_rejected" }
```

### 错误码

| code | HTTP | 含义 |
|---|---|---|
| `admin_unauthorized` | 401 | 管理接口缺少或错误的 token |
| `config_rejected` | 422 | 新配置未通过校验，旧配置继续生效；`detail` 指出文件与原因 |
| `source_not_enabled` | 403 | `enabled_only=1` 时源被关闭或分级不允许（compliance §3） |
| `live_categories_unsupported` | 501 | 该平台不提供分类列表 |
| `live_categories_failed` | 502 | 平台分类接口失败 |
| `live_list_failed` / `live_resolve_failed` | 502 | 平台列表 / 解析失败；`detail` 是平台返回的原因 |
| `vod_search_failed` / `vod_detail_failed` / `vod_resolve_failed` | 502 | 点播接口失败 |
| `music_resolve_unavailable` | 502 | 该平台无免登录直链；`detail` 说明原因（不伪装成功） |
| `music_resolve_failed` / `music_lyrics_failed` / `music_cover_failed` | 502 | 音乐接口失败 |

## 2. 配置与热更

服务启动时从 `--config` 目录读取四类配置：`sources.d/`、`rules.d/`、`scripts/`、`anchor/`。
修改任一文件后调用 `POST /api/v1/admin/reload`：服务先完整校验，通过后原子切换；失败则保留旧版本，并在 `/api/v1/status` 的 `lastError` 中给出原因。

管理 token 来自环境变量 `CNSTREAM_ADMIN_TOKEN`，或首次启动时生成到 `<data>/admin.token`。请求方式二选一：请求头 `X-CNStream-Admin: <token>`，或请求体 `{"token": "<token>"}`。

## 3. 接口

### GET /api/v1/health

存活探测，供 Docker HEALTHCHECK 与前端探测使用。

```bash
curl -s http://127.0.0.1:8931/api/v1/health
# {"ok":true,"version":"0.1.0","config_version":"0fba59672717"}
```

### GET /api/v1/status

运行状态：配置版本与载入时间、每类源的数量、脚本清单、每个配置文件的 SHA-256、最近一次失败的热更。

```json
{
  "ok": true, "version": "0.1.0", "config_version": "0fba59672717",
  "config_loaded_at": "2025-01-01T12:28:03+08:00", "uptime_seconds": 42,
  "sources_by_type": { "iptv": 59, "radio": 4, "vod": 272, "live": 13, "music": 8 },
  "scripts": [],
  "files": [ { "path": "rules.d/60-forward.yaml", "sha256": "…", "bytes": 412 } ],
  "last_error": null
}
```

### POST /api/v1/admin/reload

重新读取并校验全部配置。

```bash
curl -s -X POST -H "X-CNStream-Admin: $(cat data/admin.token)" http://127.0.0.1:8931/api/v1/admin/reload
# {"ok":true,"config_version":"…","files":13}
```

配置有误时返回 422：

```json
{ "status": 422, "code": "config_rejected", "detail": "validate rules.d/70-schedule.yaml: egress: invalid interval 'never' (expected like 15m, 6h, 1d)" }
```

### GET /openapi.json · GET /docs

OpenAPI 3.1 文档与 Redoc 渲染页。文档由路由类型派生，CI 断言路由全部出现在文档中。Redoc 脚本内置在服务端（`/assets/redoc.standalone.js`），不依赖外部 CDN。

## 4. 媒体转发 `/p/` 与节目单

### GET /p/{exp}/{sig}/{target}

`target` 是经过百分号编码的上游地址，`exp` 是过期的 Unix 时间（秒），`sig = base64url(HMAC-SHA256(secret, exp + 换行 + target))[:22]`。密钥来自环境变量 `CNSTREAM_SECRET`，或首次启动时生成到 `<data>/secret.key`。

- 校验顺序：未过期 → 签名匹配 → 域名白名单 → 端口白名单 → DNS 解析后不是私网 / 回环 / 链路本地 / 组播地址 → 最多跟随 3 次重定向，每一跳重新校验。
- HLS：上游是 m3u8（按 Content-Type 或路径判断）时，清单里的每个地址（分片、子清单、`EXT-X-KEY` / `EXT-X-MAP` / `EXT-X-MEDIA` 等带 `URI=` 的标签）都会改写成指向本服务、重新签名的绝对地址；相对地址按清单地址补全。加密流只改写 `URI`，不接触解密。
- 其他内容原样流式透传：支持 `Range`（返回 206 与 `Content-Range`），转发 `Content-Type` / `Content-Length` / `Accept-Ranges` 和广播的 `icy-*` 头；所有响应 `Cache-Control: no-store`，服务端不缓存任何媒体。
- 代理链接里的主机名取自请求的 `Host` 头（或反向代理的 `X-Forwarded-Host`，协议取 `X-Forwarded-Proto`），所以局域网客户端拿到的节目单同样可用。
- 上游限速：`rules.d/60-forward.yaml` 的 `limits.per_domain_rps` 已实现（每域名最小请求间隔）；并发上限由 `max_concurrency` 控制。
- 请求头：默认不注入任何头。`header_profiles` 可按目标域名附加浏览器自然发送的 Referer / Origin / User-Agent（口径见 [compliance.md](compliance.md) §9）；Cookie、票据与签名不会注入。

| 错误码 | HTTP | 含义 |
|---|---|---|
| `forward_bad_path` | 400 | 路径不是 `/p/{exp}/{sig}/{target}` |
| `forward_bad_target` | 400 | target 不是合法 URL |
| `forward_expired` | 403 | 签名已过期 |
| `forward_bad_signature` | 403 | 签名与 target 不匹配 |
| `forward_host_not_allowed` | 403 | 域名不在 `rules.d/60-forward` 的白名单 |
| `forward_port_not_allowed` | 403 | 端口不在白名单 |
| `forward_scheme_not_allowed` | 403 | 只允许 http / https |
| `forward_private_address` | 403 | 解析到私网 / 回环 / 链路本地 / 组播地址（SSRF 防护） |
| `forward_dns_failed` | 502 | 上游域名无法解析 |
| `forward_upstream_failed` | 502 | 上游读取失败 |
| `forward_upstream_blocked` | 403 | 上游返回 401/403：源站要求 Referer/Cookie，转发层不注入（口径见 compliance §9） |

### GET /api/v1/playlist/{tv|radio}.{m3u|txt}

从最近一次采集的结果生成节目单：**每个频道只有一个条目**，地址是 `http://<主机>/api/v1/play/<频道id>`，由服务端在播放时挑选来源（见下一节）。地址里的主机名取自请求的 `Host` 头。

- 排序与命名以频道锚点 `config/anchor/cnrtinfos.json` 为准：按锚点的频道编号排序；分组为「中央」或所属省份；`tvg-id` 写锚点 id。锚点版本与来源见 `config/anchor/source.json`（由 `scripts/import_cnrtinfos.py` 从 cnrtinfos Release 包离线导入）。广播频道的名称后面附上锚点里登记的频率（最多 3 个，FM 在前），例如 `中国之声 · AM639 / AM756 / AM945 …`。
- 默认列出**所有采集到来源的频道**，按锚点编号排序；加 `ok=1` 只列出至少有一个探测可用来源的频道。
- **两种节目单都只列锚点频道**。电视节目单不含网络直播间等非电视内容；广播节目单也不再附带匹配不到锚点的电台
  （境外台、纯网络电台不属于本项目收录范围）。需要排查那些条目时加 `unmatched=1`，它们会按名称去重追加在末尾，
  直接给出最优来源的转发地址。
- 列出的频道一定能在 `/api/v1/play/{id}` 上拿到候选来源：节目单先算一遍与播放相同的候选集合，没有候选的频道直接不列。
- 名称与分组里的双引号会替换成单引号，避免破坏 M3U 解析。
- `tvg-logo` 指向本服务托管的本地台标 `/logos/x256/<台号>.png`（来源见 [deployment.md](deployment.md) §4）；只有台标文件确实存在的频道才写这个属性，`.txt` 格式不带任何属性。

参数：`group`（只保留分组名或频道名包含该文字的条目）、`format`（`m3u` 或 `txt`，默认按扩展名）、`ok`（见上）、`unmatched`（`1` 时附带未对应到锚点的广播条目）。`kind` 取 `tv` / `radio`，`iptv` 是 `tv` 的别名。

```bash
curl -s "http://127.0.0.1:8931/api/v1/playlist/radio.m3u" > radio.m3u   # 可直接用 VLC / PotPlayer 打开
curl -s "http://127.0.0.1:8931/api/v1/playlist/tv.txt" > tv.txt        # TVBox 的 #genre# 格式
```

### GET /api/v1/play/{channel_id}

播放一个频道。服务端按顺序尝试该频道的来源，选第一个能给出数据的：

- 来源排序：来源清单里 tvg-id 与频道一致的优先；其次是同一个地址出现在两个以上独立清单里的（多个清单互相印证）；再是探测可用的优先于未探测的；然后是探测记录的分辨率（HLS 主清单里的 `RESOLUTION` 高度）高者优先、官方域名优先、域名地址优先于裸 IP、来源优先级。探测记录保存在 `state.db` 的 `probe` 表，每次探测都会更新。
- 命中 HLS 清单：改写成指向本服务的签名地址后返回（`application/vnd.apple.mpegurl`），播放器后续请求的分片都经 `/p/` 转发。
- 命中普通流（MP3 / AAC / FLV / TS 等）：返回 302，跳转到该流的签名 `/p/` 地址，播放器跟随跳转即可。
- 按上述顺序最多尝试 8 个来源，探测已失败的来源直接跳过；全部失败返回 503 `play_no_working_source`；频道没有采集到任何来源返回 404 `play_no_source`。

匹配到锚点频道靠的是归一化后的名称或别名精确匹配（以及来源清单里的 tvg-id）。自动映射（id-equal / name / alias）可用 `cnstream-server map` 落库到 `stream_channel`；模糊匹配仍需人工。

```bash
curl -s "http://127.0.0.1:8931/api/v1/playlist/radio.m3u?ok=1" > radio.m3u   # 只列有可用来源的频道
curl -s "http://127.0.0.1:8931/api/v1/playlist/tv.txt?group=央视" > tv.txt   # TVBox 的 #genre# 格式
```

映射现状：步 1–4（id-equal / name / alias / name-norm）自动落库，规则与三道闸见 [mapping.md](mapping.md) §4；步 5–6（contain / fuzzy）仍为人工队列，未命中进 `unmatched`。

## 5. 命令行

```
cnstream-server [--config DIR] [--data DIR] <command>

  serve                          启动服务（默认）；--listen 127.0.0.1:8931
  validate-config                校验配置并退出
  export-schema                  导出配置 JSON Schema（--out schemas/config）
  openapi                        导出 OpenAPI 文档（--out docs/openapi.json）
  healthcheck                    探测 --base-url 健康状态（HEALTHCHECK 用）
  collect --types iptv,radio     采集源清单/条目/地址（--refresh / --node / --proxy / --cache）
  map [--run ID] [--media tv|radio|all] [--reset-unmatched]   频道映射 → stream_channel / unmatched
  probe --types tv,radio [--per-channel N]  跑一轮探测并写 probe / probe_history
  verify [--platform ID]         实测直播平台列表/解析 → catalog/live-verify.json
```

`state.db` 在 `--data` 目录；`map` 与 `verify` 结束后会自动 `wal_checkpoint(TRUNCATE)`。脚本类入口见 [scripts.md](scripts.md)。

## 6. 网络直播

只使用各平台公开、无需登录的接口。平台接口请求按 [compliance.md](compliance.md) §9 的口径 A 带浏览器 UA 与平台自己的 Referer（每个平台的策略在 `config/sources.d/30-live.yaml` 的 `request_profile` 里可见）；媒体转发默认不注入任何头，所以对来源有防盗链要求的流会转发失败并返回明确的错误。

| 接口 | 说明 |
|---|---|
| `GET /api/v1/live/platforms` | 平台清单。能力字段为显式字段：`supported`、`paginatable`、`has_categories`、`has_cover`、`verify_method`、`auth_required`（`none` / `visitor_ticket` / `risk_control` / `signature`，见 [login-state.md](login-state.md)）；注册表字段：`enabled`、`tier`、`license`、`last_ok_at`、`last_status` |
| `GET /api/v1/live/rooms?platform=&category=&page=&pageSize=&sort=` | 某平台的直播间列表；支持分页与分区筛选（能分页的平台见 `paginatable`） |
| `GET /api/v1/live/categories?platform=` | 平台分区（哔哩哔哩、斗鱼）；不提供时返回 501 `live_categories_unsupported` |
| `GET /api/v1/live/featured?limit=` | 跨平台热门直播间，按平台上报的在线人数排序 |
| `GET /api/v1/live/rooms/{platform}/{room}` | 解析直播间，返回 `url`、`protocol`（`hls` / `http-flv`）与 `proxy_url`；结果缓存不超过 5 分钟 |
| `GET /api/v1/live/rooms/{platform}/{room}/info` | **仅元数据**：`title` `anchor` `cover` `viewers` `category_*` `is_live`。即使拉流不可用（YY/AcFun/抖音）也能取标题与主播：先查近期列表缓存，再查平台详情接口（YY `live/detail`、来疯页面标题），最后做有限列表扫描（CC/AcFun） |

列表项字段：`id` `title` `anchor` `cover` `viewers` `category_id` `category_name` `is_live`（平台没有的字段为 `null`）。

已实现：哔哩哔哩、虎牙、斗鱼、快手、网易CC、YY、来疯、映客、AcFun（访客票据）、抖音（可能要求 cookie，不稳定）。未实现（`supported: false`）：酷狗、秀色、咪咕。

`enabled_only=1` 的含义是**仅已启用**（`tier` / `license` 同时返回，调用方自行决定是否采用）；覆盖范围：`/live/platforms`、`/live/rooms`、`/live/rooms/{p}/{r}`、`/vod/sites`、`/vod/search`、`/vod/detail`、`POST /vod/resolve`（请求体 `enabled_only`）、`/music/search`、`/music/playlist`、`/music/lyrics`、`POST /music/resolve`（请求体 `enabled_only`）。对关闭的源返回 403 `source_not_enabled`；不带参数时行为与旧版一致。

## 7. 点播

站点来自采集到的 maccms（苹果 CMS）资源站，只调用其公开 JSON 接口。播放地址按需解析、不缓存，详情接口不返回播放地址。

| 接口 | 说明 |
|---|---|
| `GET /api/v1/vod/sites` | 资源站列表；字段 `id` `name` `host` `enabled` `tier` `license` `health` `last_ok_at` `total` |
| `GET /api/v1/vod/search?site=&q=&page=` | 单站搜索，返回条目元数据 |
| `GET /api/v1/vod/search?q=&sites=all` | 跨站搜索（合规 §5 修订后的严格限定）：只查**已启用**站点（当前 92 个实测可用的 maccms 站）；查询时内存聚合、不落盘、不缓存、不做排序推荐；**12 并发 / 单站 4s / 总预算 10s**；返回按标题归一化合并的 `{title, year, kind, poster, sites[]}` |
| `GET /api/v1/vod/match?title=&year=` | 只回答「有没有源」，3 秒预算内返回 `{found, sites[]}` |
| `GET /api/v1/vod/detail?site=&id=` | 详情：元数据 + 每个播放来源的集数名称（不含地址） |
| `POST /api/v1/vod/resolve` | 请求体 `{site, id, play_from?, episode?}`，返回该集的 `url` 与 `proxy_url` |

`enabled_only=1` 时只列/只查已启用站点（`tier` / `license` 一并返回）；单站搜索对关闭站点返回 403 `source_not_enabled`。启用决定见 `scripts/enable_vod_sites.py`，许可见 `catalog/source-licenses.yaml`。

**分类过滤**：搜索与匹配默认剔除 `config/settings.yaml` 中 `vod.exclude_categories` 命中的分类（成人/情色/自拍等）；加 `?include_adult=1` 可临时关闭过滤。过滤只影响返回结果，不改库。
站点健康由 `python scripts/vod_healthcheck.py` 实测写入 `vod_site.status` / `last_ok_at`（规则 1：只在真正成功时写 `last_ok_at`）。

## 8. 音乐

每个平台以 provider 形式声明能力与鉴权要求：`capabilities`（search / playlist / resolve / lyrics / cover）与 `auth`（none / api_key / user_cookie）。

| provider | 能力 | 鉴权 | 说明 |
|---|---|---|---|
| `netease` | search / playlist / lyrics / cover | 搜索歌单 none；直链 user_cookie | 直链已改为登录态下发，不实现 |
| `qq` | search / playlist / lyrics / cover | none；直链 user_cookie | 歌单走 `musicu.fcg`（旧端点 404） |
| `kugou` | search / lyrics / cover | none；直链 user_cookie | 播放接口需平台签名 |
| `kuwo` | search / resolve / lyrics / cover | **none** | 免登录直链可用；歌词走 `m.kuwo.cn` 接口 |
| `archive` | search / resolve | none | Internet Archive 公版/CC 音频，可整曲 |
| `openverse` | search / resolve | none | CC 音频聚合（Freesound 等），许可随响应下发 |
| `itunes` | search / resolve | none | **仅 30 秒试听**（Apple 条款：推广用途），不提供下载 |

`Jamendo` 需要免费注册的 `client_id`，按「只做免费无鉴权接口」的约束**未接入**。

| 接口 | 说明 |
|---|---|
| `GET /api/v1/music/platforms` | provider 清单：`capabilities` 与分能力的 `auth` 要求 |
| `GET /api/v1/music/search?platform=&q=&limit=` | 搜索歌曲 |
| `GET /api/v1/music/playlist?platform=&id=` | 歌单曲目（网易云、QQ 音乐） |
| `POST /api/v1/music/resolve` | 请求体 `{platform, id, name?}`，返回结构化结果：`url` `protocol` `headers` `expires_at` `quality` `bitrate` `download_allowed`，以及 `proxy_url`（`download_allowed=true` 时另有 `download_url`） |
| `GET /api/v1/music/lyrics?name=&artists=&duration_s=` | 歌词（LRCLIB 公开接口，无需鉴权） |
| `GET /api/v1/music/lyrics?platform=kuwo&id=` | 平台原生歌词（酷我 `songinfoandlrc`，同步行 + LRC 文本） |
| `GET /api/v1/music/cover?artist=&album=` | 封面（MusicBrainz + Cover Art Archive，公开接口） |

**直链现状（2026-12-07 实测）**：

| 平台 | 直链结果 | `reason` |
|---|---|---|
| 网易云 | `outer/url` 返回 404 页面（登录态下发） | `platform_requires_login` |
| QQ | 匿名请求恒 `code=104003`、`vkey` 为空 | `platform_requires_login` |
| 酷狗 | 播放接口返回 `Bad key` / 30020（需平台签名） | `platform_requires_login` |
| 酷我 | **可用**：`antiserver` 返回纯文本直链，回源校验 `audio/*` 后 200 可播；付费/受限曲目回源失败 | `track_not_playable` |

合规拒绝统一返回 **409** `music_resolve_unavailable`，问题体带机器可读的 `reason`（`platform_requires_login` / `interface_removed` / `track_not_playable` / `upstream_error`），客户端可区分「合规不提供」与「网络失败」；上游错误返回 502 `music_resolve_failed`。

QQ 歌单的旧端点（`c.y.qq.com/qzone/.../fcg_ucc_getcdinf_byid_cp.fcg`）已 404，代码改用 `u.y.qq.com/cgi-bin/musicu.fcg`。
酷我直链短期有效、不缓存文件、不代理音频；如需完全关闭，删除该 provider 的 `resolve` 能力即可。
`download_allowed=false`（iTunes 试听）时接口不返回 `download_url`。
