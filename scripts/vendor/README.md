# scripts/vendor —— 第三方实现留存（默认不接入）

本目录只存放**从开源项目取得的登录/鉴权实现**，用于「有登录态时怎么办」的参考。

## 项目策略

1. **默认不做登录**。所有自动采集路径（`live_platforms.py` / `live_search.py` / `collect_live.py`）**不导入、不调用**本目录任何代码。
2. 该目录代码只在用户明确要求、且自行提供登录态时作为人工步骤参考。
3. 不伪造登录态、不逆向鉴权签名、不绕过访问控制。

## 清单

| 文件 | 上游 | 用途 | 是否被调用 |
|---|---|---|---|
| `douyin_login.py` | Youhai020616/douyin `scripts/douyin_login.py` | Playwright 扫码登录，保存 Cookie | ❌ 否 |
| `ppsport_stream.py` | wbt5/real-url `ppsport.py` | PP体育：DES3+RSA 加密参数取流 | ❌ 否 |
| `sports_iqiyi_stream.py` | wbt5/real-url `sports_iqiyi.py` | 爱奇艺体育：base36 房间号 + md5 签名取流 | ❌ 否 |

## 收录规则

- **需要登录/付费的平台**：只留存上游实现，不接入；采集脚本一律跳过。
- **匿名可用但缺房号列表的**：同样先放 vendor，等列表接口确定再接。

## 为什么放进来

抖音搜索接口（`general/search/single` / `live/search` / `search/item`）在无登录态下恒返回
`status_code=2483「请先登录，再继续搜索吧」`。`a_bogus` 签名已经实现（见 `scripts/ab_sign.py`），
唯一缺的就是登录态。把上游登录脚本留存下来，是为了让这个结论可复现、可交接，而不是为了绕过限制。
