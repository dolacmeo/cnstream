# vendor —— 外部 Release 包投放目录

本目录只放**从上游 Release 页面下载的压缩包**，不写代码、不手改内容。

## cnrtinfos

cnstream 的频道锚点（台号 / id / 名称 / 别名 / 频率）来自
[cnrtinfos](https://github.com/dolacmeo/cnrtinfos) 的 Release 附件，离线导入。
本地部署不使用 jsDelivr 或 raw.githubusercontent.com，任何运行期都不联网取锚点。

| 文件 | 用途 | 入库 |
|---|---|---|
| `cnrtinfos-<版本>.zip` | Release 附件：`dist/` 数据与样式表 + `images/` 台标 | ❌ 125 MB，不入库 |
| `cnrtinfos-logos-<版本>.zip` | 台标原图 `images/channels/raw/`（159 MB） | ❌ 用不到，不下 |
| `SHA256SUMS.txt` | 两个 zip 的 sha256，导入时自动校验 | ✅ 可以入库 |

导入会写三处：`config/anchor/cnrtinfos.json`（锚点）、`config/anchor/source.json`（台账）、
`data/logos/x256/*.png`（1,601 张台标，供 `/logos/x256/<台号>.png` 静态托管，不入库）。

```bash
# 1) 从 Releases 下载 cnrtinfos-<版本>.zip 与 SHA256SUMS.txt 放到本目录
#    https://github.com/dolacmeo/cnrtinfos/releases/latest

# 2) 导入锚点（自动校验 sha256；写 config/anchor/{cnrtinfos,source}.json）
python scripts/import_cnrtinfos.py --zip vendor/cnrtinfos-20261206.zip

# 3) 热加载（容器内服务无需重启）
curl -X POST -H "X-CNStream-Admin: $(cat data/admin.token)" \
     http://127.0.0.1:8931/api/v1/admin/reload

# 4) 校验（提交前 / CI）
python scripts/import_cnrtinfos.py --check
```

只想要锚点、不想要 125 MB 压缩包时，开发机可以直接指向 cnrtinfos 仓库的 `dist/`：

```bash
python scripts/import_cnrtinfos.py --from-dist ../CNRTINFOS/dist
```
