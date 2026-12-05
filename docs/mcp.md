# CNStream MCP 使用说明

> 适用版本：v0.1.0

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
{ "version": "0.1.0", "configVersion": "0fba59672717", "configLoadedAt": "2025-01-01T12:28:03+08:00",
  "sourcesByType": { "iptv": 59, "radio": 4, "vod": 272, "live": 13, "music": 8 }, "scripts": [], "lastError": null }
```

## 协议细节

- 请求必须带 `Host` 头，默认只接受 `localhost`、`127.0.0.1`、`::1`（防 DNS 重绑定）。局域网部署时在 `StreamableHttpServerConfig` 中追加允许的 host。
- `POST` 需带 `Accept: application/json, text/event-stream`；非 `initialize` 请求需带 `MCP-Protocol-Version` 头。
- 会话：默认 `legacy_session_mode`，`initialize` 响应头返回 `Mcp-Session-Id`，后续请求带上即可。

## 工具一览

| 工具 | 对应接口 |
|---|---|
| `cnstream_status` | `GET /api/v1/status` |
| `cnstream_live_platforms` | `GET /api/v1/live/platforms` |
| `cnstream_live_rooms` | `GET /api/v1/live/rooms?platform=` |
| `cnstream_live_resolve` | `GET /api/v1/live/rooms/{platform}/{room}` |
| `cnstream_vod_sites` | `GET /api/v1/vod/sites` |
| `cnstream_vod_search` | `GET /api/v1/vod/search` |
| `cnstream_vod_detail` | `GET /api/v1/vod/detail` |
| `cnstream_vod_resolve` | `POST /api/v1/vod/resolve` |
| `cnstream_music_platforms` | `GET /api/v1/music/platforms` |
| `cnstream_music_search` | `GET /api/v1/music/search` |
| `cnstream_music_playlist` | `GET /api/v1/music/playlist` |
| `cnstream_music_resolve` | `POST /api/v1/music/resolve` |

工具返回接口的 JSON 文本；接口返回非 200 时文本以 `HTTP <状态码>: ` 开头。经 MCP 调用时生成的转发地址主机名为本机地址。

