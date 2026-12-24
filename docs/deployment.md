# 运行与部署

> 状态：已定稿

## 1. 运行位置（决定性约束）

探测必须从**国内网络出口**发起。境外 runner 探测国内源会大面积 403/超时，结论完全失真。

| 候选 | 成本 | 优点 | 缺点 | 结论 |
|---|---|---|---|---|
| 家宽 Windows 常开机（现有） | 0 | 真国内家宽，最接近真实播放条件 | 断网/重启需自愈 | **首选** |
| 国内轻量云 | ¥24–60/月 | 稳定、产物可公网访问 | 机房 IP 可能被风控 | 备选 |
| 境外 Oracle ARM（现有） | 0 | 常开 | 国内源基本探测不了 | 只跑广播/官方源 |
| GitHub Actions | 0 | 免费 | 境外 runner，国内源不可用 | 只跑单测与 lint |

建议：家宽机器常驻进程（Windows 任务计划 + WSL 或 Python venv），产物同步到你自己的 R2 桶。

## 2. 定时（按类型分频）

| 任务 | 时间 | 频率 | 说明 |
|---|---|---|---|
| 广播全量 | 03:10 | 每日 | 2,000–4,000 源，P0 + P3 |
| iptv 全量 | 03:40 / 09:40 / 15:40 / 21:40 | 每 6 小时 | HLS 寿命短 |
| vod 接口 | 04:30 | 每日 | 30–200 个接口，P0 + P1，每站间隔 ≥1 小时 |
| live | 不停机 | 手动触发 | 默认关闭，按事件登记 |
| 产物发布 | 全量完成后 | 随之 | 生成 public / report |
| 周度回测 | 周一 05:30 | 每周 | 用近 7 天校准评分权重 |

错峰原因：同一 IP 短时间大量请求容易触发风控。

## 3. 存储

| 数据 | 位置 | 保留 |
|---|---|---|
| `out/streams.private.json` | 本机 + 自建 R2 | 最近 7 份 |
| `out/vod-sites.json` | 本机 + 自建 R2 | 最近 30 份 |
| `out/streams.public.json` | 本机 + 可公开桶 | 覆盖式 |

产物由 `python scripts/export_products.py` 从 `data/state.db` **离线**生成（不联网），生成后按 `schemas/*.json` 校验：

```bash
python scripts/export_products.py          # out/streams.public.json + out/vod-sites.json
python scripts/scan_redlines.py            # 发布前红线扫描（公开产物零域名、vod 无播放地址）
```
| `cache/` 原始响应 | 本机 | 7 天 |
| `data/probe-history/*.jsonl` | 本机 + 自建存储 | 90 天 |
| `report.html` | 本机 | 30 天 |

不要把历史探测结果塞进 git：每天几千行 JSONL，三个月仓库就废了。

## 4. 频道锚点（cnrtinfos，离线）

锚点决定节目单的顺序、分组、`tvg-id` 与广播频率后缀。**运行时与构建时都不联网**，
数据来自 [cnrtinfos](https://github.com/dolacmeo/cnrtinfos) 的 Release 附件，手工投放进本项目。

| 文件 | 来源 | 入库 |
|---|---|---|
| `vendor/cnrtinfos-<版本>.zip` | Release 附件（`dist/` + `images/`，约 125 MB） | ❌ |
| `vendor/SHA256SUMS.txt` | 同一 Release 页面 | ✅ |
| `config/anchor/cnrtinfos.json` | 从 zip 的 `dist/cnrtinfos.json` 导入 | ✅ |
| `config/anchor/source.json` | 导入时生成：版本、包与锚点 sha256、频道数、导入时间 | ✅ |

```bash
# 1) 下载 cnrtinfos-<版本>.zip 与 SHA256SUMS.txt 放进 vendor/（见 vendor/README.md）
# 2) 导入并校验 sha256（写 config/anchor/ 两个文件）
python scripts/import_cnrtinfos.py --zip vendor/cnrtinfos-20261225.zip
# 3) 热加载，不必重启容器
curl -X POST -H "X-CNStream-Admin: $(cat data/admin.token)" http://127.0.0.1:8931/api/v1/admin/reload
# 4) 校验（提交前 / CI）
python scripts/import_cnrtinfos.py --check
```

`config/` 是只读挂载，导入在宿主机完成；服务端只在 `/api/v1/admin/reload` 时重读锚点。
开发机没有 Release 包时，可直接指向 cnrtinfos 仓库：`python scripts/import_cnrtinfos.py --from-dist ../CNRTINFOS/dist`。
上游的 `generatedAt` 不随 Release 变化时（20261223 仍是 2026-12-07；20261224 起已跟上），加 `--version <Release 标签>` 让台账记对版本。

锚点如因映射需要做了本地修订（2026-12-16 删去 3 个频道上与主频道撞键的 9 个别名，上游 20261225 仍带；2026-12-22 补的 2 个屏上台标名上游 20261224 已并入，不再重贴），修订内容与每次重贴结果记在 `config/anchor/source.json` 的 `localPatches`（每条带 `status`），并重算 `anchorSha256` / `anchorBytes`。导入器会整体覆盖锚点与台账、**不保留 `localPatches`**，所以重新导入前先备份 `source.json`，导入后按记录重贴；`python scripts/import_cnrtinfos.py --check` 同时校验哈希。

### 台标（tvg-logo）

导入脚本同时把包里的 `images/channels/x256/*.png`（2,083 张，约 71.2 MB）落到 `data/logos/x256/`，
服务端以 `GET /logos/x256/<台号>.png` 直接托管，**不依赖任何 CDN**。节目单里只有**文件确实存在**的
频道才写 `tvg-logo`，缺图的频道不写这个属性（播放器自己显示占位），避免出现坏图。

`config/rules.d/50-playlist.yaml`：

```yaml
tvg_logo: true
logo_path: "/logos/x256/{number}.png"   # {number} 换成锚点台号；置空或 tvg_logo: false 即关闭
```

- 主机名取自请求的 `Host` 头，与节目单里 `/api/v1/play/` 的地址同源，局域网访问时自动跟着变；
- `data/logos/` 不入库、不进镜像，由 `vendor/` 里的 Release 包重建；
- 换版本后重新导入并 `POST /api/v1/admin/reload` 即可，旧版本多出来的 PNG 会被清掉。

## 5. 凭据

- 按本机规则存 `agentmem`（`agentmem secret add <名字>`），不进 `.env`、不进仓库。
- 通常只需要 R2 / S3 的访问密钥。
- 采集目标一律匿名访问；需要账号的源不接入。
