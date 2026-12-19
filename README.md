# CNStream

> 自建的中国网络视听源采集与本地转发服务：**电视直播 · 广播 · 网络直播 · 点播 · 音乐** 五类源，频道主键锚定 [cnrtinfos](https://github.com/dolacmeo/cnrtinfos) 的台号与 `id`。

服务端用 Rust 编写，以 Docker 容器运行在本机，只监听 `127.0.0.1`。来源清单、分类规则、转发策略、探测调度和频道锚点都是独立配置文件，可以单独更新，不需要改服务端代码；平台解析器（直播 / 点播 / 音乐）是代码，登记信息在 `catalog/`，接口与算法清单随仓库维护。

## 功能

| 类型 | 现状 | 说明 |
|---|---|---|
| 电视直播 | 可用 | 节目单每频道一个条目，服务端自动选择来源并在失败时切换；HLS / FLV / TS 经本地转发播放 |
| 广播 | 可用 | 同上；节目单附带 cnrtinfos 登记的频率 |
| 网络直播 | 接口可用 | 哔哩哔哩、虎牙、斗鱼、快手、网易CC、YY、来疯、映客、AcFun、抖音的直播间列表（分页 / 分区 / 封面）与地址解析；实测状态见 `catalog/live-platforms.yaml` 的 `implemented` / `last_verified_at` |
| 点播 | 接口可用 | 苹果 CMS（maccms）资源站的搜索、详情与单集地址解析；可用站点取决于资源站本身是否在线 |
| 音乐 | 接口部分可用 | 网易云 / QQ / 酷狗的搜索与歌单；**酷我**免登录直链（回源校验）、Internet Archive / Openverse（CC 曲库，可整曲）、iTunes（30 秒试听）；歌词（LRCLIB / 酷我）与封面（MusicBrainz + Cover Art Archive）。三家主力平台直链均已登录态化，`resolve` 返回 409 + `reason` |

其他能力：

- 启动后自动探测来源的连通性，结果用于节目单排序。
- 完整的接口文档（OpenAPI + 内置 Redoc 页面）。
- MCP 服务，工具与接口一一对应。
- 配置修改后可热加载，无需重启；错误的配置会被拒绝并保留旧配置。

## 快速开始

```bash
# 构建镜像（需要 Docker；脚本会创建一个临时的 BuildKit builder）
bash server/docker-build.sh

# 启动；配置目录只读挂载，数据目录可写；服务监听 http://127.0.0.1:8931
docker compose -f server/docker-compose.yml up -d
```

启动后：

- 接口文档：`http://127.0.0.1:8931/docs`
- 电视节目单：`http://127.0.0.1:8931/api/v1/playlist/tv.m3u`（可用 `.txt`；`?ok=1` 只列有可用来源的频道）
- 广播节目单：`http://127.0.0.1:8931/api/v1/playlist/radio.m3u`
- MCP：`http://127.0.0.1:8931/mcp`（Streamable HTTP）
- 运行状态：`http://127.0.0.1:8931/api/v1/status`
- 台标：`http://127.0.0.1:8931/logos/x256/0000000001.png`（由 Release 包导入，见 `vendor/README.md`）

节目单可以直接用 VLC、PotPlayer 等播放器打开。管理接口（重新加载配置、手动探测）需要请求头 `X-CNStream-Admin`，口令在 `data/admin.token`。

命令行（除 `serve` 外的子命令都直接读写 `data/` 与 `config/`）：

```bash
cnstream-server validate-config                 # 只校验配置
cnstream-server collect --types iptv,radio      # 采集（源清单 / 条目 / 地址）
cnstream-server map                             # 频道映射 → stream_channel / unmatched
cnstream-server verify [--platform douyu]       # 实测平台列表+解析，写 catalog/live-verify.json
cnstream-server openapi --out docs/openapi.json # 导出 OpenAPI
python scripts/vod_healthcheck.py               # 实测点播站点健康 → vod_site.status / last_ok_at
```

Python 脚本依赖见根目录 `requirements.txt`，入口与退出码见 [脚本契约](docs/scripts.md)。

离线产物（不联网，从 `state.db` 生成并按 schema 校验）：

```bash
python scripts/export_products.py   # out/streams.public.json（零 URL/域名）· out/vod-sites.json（无播放地址）
```

重新采集来源（容器内）：

```bash
# 在容器内执行；境外清单需要代理时加 --proxy
docker exec cnstream cnstream-server collect --types tv,radio
```

## 目录

```
config/        来源清单、分类规则、平台脚本、频道锚点（可单独更新；锚点由 scripts/import_cnrtinfos.py 从 cnrtinfos Release 包离线导入）
vendor/       上游 Release 压缩包投放目录（cnrtinfos-<版本>.zip，不入库）
data/          state.db（采集结果与探测记录）、schema.sql、logos/（从 Release 包导入的台标，不入库）
server/        Rust 服务端（core / scripts / server 三个 crate）与 Dockerfile
scripts/       来源导出与维护脚本（Python）
catalog/       来源与平台的登记信息
docs/          说明文档
```

## 文档

- [接口文档](docs/api.md)
- [MCP 使用说明](docs/mcp.md)
- [运行与部署](docs/deployment.md)
- [数据结构](docs/data-model.md)
- [项目规则](docs/rules.md) 与 [合规与姿态](docs/compliance.md)
- [五类源](docs/source-types.md) · [流水线](docs/pipeline.md) · [探测与评分](docs/probing.md) · [频道映射](docs/mapping.md)
- [广播电视源全量核验（2026-12-19）](docs/verification-20261219.md)
- [嵌入消费约定](docs/embedding.md)（`state.db` 只读 / 兼容承诺）· [库与版本](docs/library.md)（`cnstream-core`）· [脚本契约](docs/scripts.md) · [登录态边界](docs/login-state.md) · [OpenAPI](docs/openapi.json)
- [引用与致谢](docs/REFERENCES.md)
- [待办](TODO.md)

## 说明

本项目只收集公开的来源与接口信息，不提供、不存储任何媒体内容；媒体流由服务端在播放时从来源实时转发，不落盘。使用前请阅读 [合规与姿态](docs/compliance.md)。
