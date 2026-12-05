# CNStream Server 接口文档

> 适用版本：v0.1.0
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
- 代理链接里的主机名取自请求的 `Host` 头，所以局域网客户端拿到的节目单同样可用。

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

### GET /api/v1/playlist/{tv|radio}.{m3u|txt}

从最近一次采集的结果生成节目单：**每个频道只有一个条目**，地址是 `http://<主机>/api/v1/play/<频道id>`，由服务端在播放时挑选来源（见下一节）。地址里的主机名取自请求的 `Host` 头。

- 排序与命名以频道锚点 `config/anchor/cnrtinfos.json` 为准：按锚点的频道编号排序；分组为「中央」或所属省份；`tvg-id` 写锚点 id。广播频道的名称后面附上锚点里登记的频率（最多 3 个，FM 在前），例如 `中国之声 · AM639 / AM756 / AM945 …`。
- 默认列出**所有采集到来源的频道**，按锚点编号排序；加 `ok=1` 只列出至少有一个探测可用来源的频道。
- 电视节目单只包含锚点频道（cnrtinfos 里的电视频道）；网络直播间等非电视内容不在其中。
- 广播节目单末尾附带未能对应到锚点的电台（按名称去重，每个名称一个条目，直接给出最优来源的转发地址）。
- 名称与分组里的双引号会替换成单引号，避免破坏 M3U 解析。

参数：`group`（只保留分组名或频道名包含该文字的条目）、`format`（`m3u` 或 `txt`，默认按扩展名）、`ok`（见上）。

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

匹配到锚点频道靠的是归一化后的名称或别名精确匹配（以及来源清单里的 tvg-id）；模糊匹配与映射结果落库尚未实现。

```bash
curl -s "http://127.0.0.1:8931/api/v1/playlist/radio.m3u?top=2" > radio.m3u   # 可直接用 VLC 打开
curl -s "http://127.0.0.1:8931/api/v1/playlist/tv.txt?top=1" > tv.txt        # TVBox 的 #genre# 格式
```

匹配目前是归一化后的精确匹配（名称或别名）；模糊匹配与映射结果落库尚未实现。

## 5. 命令行

```
cnstream-server [--config DIR] [--data DIR] <command>

  serve             启动服务（默认）；--listen 127.0.0.1:8931
  validate-config   校验配置并退出
  export-schema     导出配置的 JSON Schema（--out schemas/config）
  healthcheck       探测 --base-url 的健康状态，供 HEALTHCHECK 使用
```

## 6. 网络直播

只使用各平台公开、无需登录的接口。平台接口请求带浏览器 UA 和平台自己的 Referer；媒体转发不注入 Referer / Cookie，所以对来源有防盗链要求的流会转发失败并返回 `blocked`。

| 接口 | 说明 |
|---|---|
| `GET /api/v1/live/platforms` | 平台列表及是否支持 |
| `GET /api/v1/live/rooms?platform=bilibili` | 某平台的直播间列表（约 20–30 个） |
| `GET /api/v1/live/rooms/{platform}/{room}` | 解析直播间，返回 `url`、`protocol`（`hls` / `http-flv`）和 `proxy_url` |

已支持：哔哩哔哩、虎牙、斗鱼、快手、网易CC、YY、来疯、映客、AcFun（访客票据）、抖音（接口可能要求 cookie，不稳定）。未实现：酷狗、秀色、咪咕（需要客户端签名）。

## 7. 点播

站点来自采集到的 maccms（苹果 CMS）资源站，只调用其公开 JSON 接口。播放地址按需解析、不缓存，详情接口不返回播放地址。

| 接口 | 说明 |
|---|---|
| `GET /api/v1/vod/sites` | 资源站列表（`id` 即来源标识，只显示主机名） |
| `GET /api/v1/vod/search?site=&q=&page=` | 搜索，返回条目元数据 |
| `GET /api/v1/vod/detail?site=&id=` | 详情：元数据 + 每个播放来源的集数名称（不含地址） |
| `POST /api/v1/vod/resolve` | 请求体 `{site, id, play_from?, episode?}`，返回该集的 `url` 与 `proxy_url` |

## 8. 音乐

| 接口 | 说明 |
|---|---|
| `GET /api/v1/music/platforms` | 平台列表及是否提供直链 |
| `GET /api/v1/music/search?platform=&q=&limit=` | 搜索歌曲 |
| `GET /api/v1/music/playlist?platform=&id=` | 歌单曲目（网易云、QQ 音乐） |
| `POST /api/v1/music/resolve` | 请求体 `{platform, id, name?}`，返回 `url`、`proxy_url`、`download_url` |

`download_url` 指向本服务的转发地址并附带 `download=1&name=`，访问时以附件形式下载。**注意：** 目前三家平台的免登录直链接口都已失效（网易云外链接口跳转 404 页，酷狗返回 30020，QQ 需要登录签名），所以 `resolve` 暂时只会返回 `music_resolve_failed`；搜索与歌单接口可用。转发与下载链路已就绪，一旦有可用的免登录直链来源即可接上。


