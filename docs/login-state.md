# 登录态：能力边界与保留清单

> 状态：已定稿（2026-12-07）
> 对应红线：`docs/compliance.md` §2 第 4 条「不采集需要登录才能访问的源」。
> 结论：**保留能力表达，不接入任何登录态**。本文说明「能力在哪里、为什么保留、怎样才算接入」。

## 1. 保留的四种能力（只做声明，不做使用）

| 位置 | 保留形式 | 实际行为 |
|---|---|---|
| 音乐 provider（`resolve/music.rs`） | `auth_resolve: "user_cookie"` 字段 | 接口如实报告「直链需要登录态」；`resolve` 直接返回 409 `platform_requires_login`，**从不读取、发送 cookie** |
| 直播平台（`resolve/live.rs`） | `Platform.auth_required`：`none` / `visitor_ticket` / `risk_control` / `signature` | `/live/platforms` 可见能力缺口；AcFun 只尝试公开访客票据接口，抖音不做 cookie 注入 |
| 源登记（`config/sources.d`） | `request_profile`（Referer / Origin / UA / 普通附加头） | 校验器**禁止** `Cookie` / `Authorization` / `x-csrf-token` 等键，配置含这些头直接报错 |
| 抖音扫码登录（`scripts/vendor/douyin_login.py`） | MIT 许可的 Playwright 脚本，随仓库保留 | 全仓**没有任何 import**；采集与解析流程不会调用它 |

## 2. 代码层的硬约束（已实现）

1. `Source::validate()` 拒绝登录态请求头：
   ```text
   source 'x': headers must not carry login-state header 'cookie' (docs/compliance.md §2)
   ```
2. 解析层没有任何 cookie/Login 分支：`resolve/live.rs` 的请求头只来自 `UA` / `MUA` / 平台 Referer；
3. `scripts/vendor/` 只允许 MIT 的 `douyin_login.py`，且 `check_contracts.py` 断言它不被采集脚本引用（规则 3 的 vendor 校验）；
4. 音频/直播播放地址一律 `blocked` 或 `*_unavailable`，不会因为「补一个 cookie 就能播」而静默降级。

## 3. 如果要接入（需要先改红线）

接入登录态**不是工程问题而是合规决定**。若要启用，必须先修订 `docs/compliance.md` §2 第 4 条为「仅限使用者本人账号、本机存储、不共享、不落盘」，然后：

1. 新增 `config/credentials.d/` 并按机器权限收紧（当前不存在该目录）；
2. 凭据只从环境变量或本机 `agentmem` 读取，**不得**写进 `config/sources.d`；
3. 每个平台一个显式开关，默认 `false`；请求带 cookie 时在响应里标注 `credential_used: true`；
4. 日志与产物一律脱敏；`state.db` 不写入任何凭据；
5. 更新 `docs/REFERENCES.md` 与本文，登记用到的登录态接口形态。

在上述修订完成之前，代码保持「能力可见、使用为零」。