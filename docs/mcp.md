# CNStream MCP 使用说明

> 适用版本：v0.1.2

服务端内置一个 MCP（Model Context Protocol）服务，传输层为 Streamable HTTP，路径 `/mcp`。工具与 REST 接口共用同一套逻辑，返回 JSON 文本。

## 接入

| 项 | 值 |
|---|---|
| URL | `http://127.0.0.1:8931/mcp` |
| 传输 | Streamable HTTP（`POST` 发送 JSON-RPC，`GET` 接收 SSE 事件流） |
| 认证 | 无（服务只监听本机；局域网部署时依赖网络边界） |

客户端配置示例（以支持 Streamable HTTP 的客户端为准）：

```json
{ "mcpServers": { "cnstream": { "url": "http://127.0.0.1:8931/mcp" } } }
```

## 工具

| 工具 | 入参 | 返回 |
|---|---|---|
| `cnstream_status` | 无 | 版本、配置版本与载入时间、每类源数量、脚本清单、最近一次失败的配置热更 |

返回示例：

```json
{ "version": "0.1.1", "configVersion": "0fba59672717", "configLoadedAt": "2025-01-01T12:28:03+08:00",
  "sourcesByType": { "iptv": 59, "radio": 4, "vod": 272, "live": 13, "music": 8 }, "scripts": [], "lastError": null }
```

## 协议细节

- 请求必须带 `Host` 头，默认只接受 `localhost`、`127.0.0.1`、`::1`（防 DNS 重绑定）。局域网部署时在 `StreamableHttpServerConfig` 中追加允许的 host。
- `POST` 需带 `Accept: application/json, text/event-stream`；非 `initialize` 请求需带 `MCP-Protocol-Version` 头。
- 会话：默认 `legacy_session_mode`，`initialize` 响应头返回 `Mcp-Session-Id`，后续请求带上即可。

## 工具一览

| 工具 | 对应接口 | 说明 |
|---|---|---|
| `cnstream_status` | `GET /api/v1/status` | 运行状态与探测进度 |
| `cnstream_live_platforms` | `GET /api/v1/live/platforms` | 平台能力（`supported`/`auth_required` 等）与注册表状态 |
| `cnstream_live_rooms` | `GET /api/v1/live/rooms?platform=` | 房间列表（分页/分区） |
| `cnstream_live_room_info` | `GET /api/v1/live/rooms/{platform}/{room}/info` | 仅元数据：标题/主播/封面；拉流失败也能用 |
| `cnstream_live_resolve` | `GET /api/v1/live/rooms/{platform}/{room}` | 解析播放地址 |
| `cnstream_live_categories` | `GET /api/v1/live/categories?platform=` | 分区（哔哩哔哩/斗鱼） |
| `cnstream_live_featured` | `GET /api/v1/live/featured?limit=` | 跨平台热门 |
| `cnstream_vod_sites` | `GET /api/v1/vod/sites` | 站点 + 健康状态 |
| `cnstream_vod_search` | `GET /api/v1/vod/search` | 单站或 `sites=all` 跨站（默认过滤成人分类） |
| `cnstream_vod_match` | `GET /api/v1/vod/match` | 只回答「有没有源」 |
| `cnstream_vod_detail` | `GET /api/v1/vod/detail` | 详情（不含播放地址） |
| `cnstream_vod_resolve` | `POST /api/v1/vod/resolve` | 按需解析单集 |
| `cnstream_music_platforms` | `GET /api/v1/music/platforms` | provider 能力与鉴权要求 |
| `cnstream_music_search` | `GET /api/v1/music/search` | 搜索 |
| `cnstream_music_playlist` | `GET /api/v1/music/playlist` | 歌单 |
| `cnstream_music_resolve` | `POST /api/v1/music/resolve` | 结构化解析（含 `reason`） |
| `cnstream_music_lyrics` | `GET /api/v1/music/lyrics` | LRCLIB / 平台原生歌词 |
| `cnstream_music_cover` | `GET /api/v1/music/cover` | MusicBrainz + Cover Art Archive |

工具返回接口的 JSON 文本；接口返回非 200 时文本以 `HTTP <状态码>: ` 开头。经 MCP 调用时生成的转发地址主机名为本机地址。
