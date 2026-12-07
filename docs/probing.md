# 探测与评分

> 状态：已定稿

## 1. 分级总表

| 级 | 动作 | 单条成本 | 适用类型 |
|---|---|---|---|
| P0 | 可达性（HTTP 状态 / content-type / TTFB） | 0.2–1s | 全部 |
| P1 | 结构解析（HLS 清单 / 接口 JSON / 页面协议） | 0.3–1s | iptv / vod / live |
| P2 | 数据连续性（拉 2–4 个分片，查 TS 连续计数） | 2–5s | iptv |
| P3 | 内容抽帧（ffprobe 1 帧 / 3 秒音频） | 3–8s | iptv / radio / live |
| P4 | 稳定性（连续 3 次 × 3 天） | 累计 | iptv / radio |

**实现状态（2026-12-07）**：P0 已实现并落库（`probe` + `probe_history`）。
调度：`config/settings.yaml` 的 `probe.enabled: true` 时，服务启动后 3 秒开始首轮探测，之后按 `config/rules.d/70-schedule.yaml` 的 `probe.iptv` / `probe.radio` 间隔循环（间隔下限 5 分钟）。设为 `false` 时不自动探测；手动触发走 `POST /api/v1/admin/probe?types=tv,radio`（不受开关影响）。`probe.levels` 目前只支持 `p0`。P2–P4 仍待实现。

**vod 永远停在 P1。** 不进入媒体层是硬约束，不是优化项。

## 2. P0 可达性

- HTTP 200（允许 206），`Content-Type` 属于预期集合。
- 响应字节 > 0，记录 TTFB 与最终域名。
- 重定向 ≤3 跳。

失败分类：`dns` / `timeout` / `refused` / `404` / `403` / `5xx` / `bad-content-type`。

私有地址（`10.*` `100.64.*` `172.16-31.*` `192.168.*`）直接判 `private-only`，不发起请求。

## 3. `iptv`：P1–P4

### P1 HLS 结构

- 解析 `EXT-X-STREAM-INF`：`RESOLUTION`、`BANDWIDTH`、`CODECS`。
- 无 master 时按 `EXT-X-TARGETDURATION` 与分片数推断。
- 记录 `EXT-X-ENDLIST`（点播伪装直播）与 `EXT-X-KEY`（加密）。

编码映射：`avc1.*` → h264；`hvc1/hev1.*` → h265；`mp4a.*` → aac；`ac-3/ec-3` → 标不兼容浏览器。

### P2 分片连续性

- 取前 2 个 + 最后 1 个分片；每片 200 且 > 1KB。
- TS 包 `0x47` 起始、188 字节对齐；连续计数跳变率 > 2% 判 `unstable`。

### P3 内容抽帧

- `ffprobe -show_streams` 取真实编码/分辨率/帧率/音频。
- 可选截图判黑屏、循环台标（与台标库感知哈希比对）。

### P4 稳定性

- 连续 3 天通过 → `stable_days += 1`；连续 2 天失败 → 移出产物保留历史。

## 4. `radio`：P0 + P3

- P0：取前 8KB，检查 `icy-*` 头或帧同步字（MP3 `0xFFEx`、AAC ADTS `0xFFF`）。
- P1：读 3 秒估算码率。
- P3：`ffprobe` 确认编码与采样率。
- 不需要分片逻辑；多数广播是直连流。

## 5. `live`：P0 + P1

- P0 可达。
- P1：确认协议（flv / hls / rtmp），若 URL 带明显签名参数，记录 `signed: true` 并停止。
- **不做**：签名逆向、token 刷新、平台登录态复用。
- 时效短，探测后 30 分钟内不复用结果。

## 6. `vod`：P0 + P1（接口层）

- P0：接口可达，返回 JSON。
- P1：校验结构——`code` / `total` / `class` 是否存在，分类树深度，`last` 更新时间。
- 记录：条目数、分类数、最近更新时间、响应耗时。
- **不请求详情接口，不解析 `vod_play_url`，不下载媒体。**

评分：`0.6 * 可达性 + 0.2 * log(条目数) 归一 + 0.2 * 最近更新新鲜度`。

## 7. 时间与预算

| 项 | 数值 |
|---|---|
| iptv 源（估） | 3,000–6,000 |
| radio 源（估） | 2,000–4,000 |
| vod 接口（估） | 30–200 |
| iptv P0 全量（并发 50） | 10–20 分钟 |
| iptv P2 候选（约 800） | 10–20 分钟 |
| radio 全量 | 15–25 分钟 |
| vod 全量 | 1–3 分钟 |
| 全流程 | < 1.5 小时 |

## 8. 误判陷阱

| 陷阱 | 表现 | 处理 |
|---|---|---|
| 探测地不对 | 国内源在境外全 403/超时 | 产物标注 `probeRegion`，双地取并集 |
| 运营商内网 | 解析到 10.x / 100.64.x | 直接丢弃 |
| 假 200 | 返回 HTML 错误页 | 校验 content-type + 前 1KB 魔数 |
| 点播伪装直播 | 存在 `EXT-X-ENDLIST` | 标 `vod`，不进直播产物 |
| 防盗链 | 403，加 Referer 可解 | **不绕过**，标 `blocked` |
| 限流误判 | 并发过高导致大面积 503 | 降并发重试一轮 |
| VOD 接口限流 | 频繁 403 | 每站每日 ≤2 次，间隔 ≥1 小时 |

## 9. 落库字段（v1）

`probe` 表（每个地址最新一条）与 `probe_history`（追加式）：

| 列 | 含义 |
|---|---|
| `stream_key` | 地址去重键（join `stream_source` 回溯来源） |
| `ok` / `http_status` / `ttfb_ms` / `checked_at` / `error_class` | 可达性结果 |
| `quality` / `resolution` | HLS 主清单的 `RESOLUTION`（高度与 `WIDTHxHEIGHT`） |
| `protocol` | hls / http-flv / mpegts / dash / mp3 / aac / ogg |
| `codec` | h264 / h265 / avs3 / aac / mp3 / ac3 / eac3 / opus |
| `browser_playable` | 浏览器能否直接播放（FLV/TS 与 HEVC/AVS3 记 0） |

## 10. 产物字段

`streams.private.json` 单条：

```json
{
  "channelId": "cctv1.cn",
  "type": "iptv",
  "sourceId": "iptv-public-a",
  "url": "http://…",
  "protocol": "hls",
  "codec": "h264",
  "audio": "aac",
  "resolution": "1920x1080",
  "bitrate": 3200000,
  "ttfbMs": 180,
  "probeLevel": "P3",
  "probeRegion": "CN",
  "firstSeen": "2025-01-01T03:12:00+08:00",
  "lastOk": "2025-01-01T02:51:00+08:00",
  "stableDays": 5,
  "score": 0.87,
  "flags": []
}
```

`flags`：`vod` / `blocked` / `private-only` / `unstable` / `no-audio` / `hevc` / `signed`。
