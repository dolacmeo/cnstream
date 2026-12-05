# config/scripts —— 脚本层

脚本是与服务端解耦的第三类配置：上游改版时改脚本即可，不需要重建镜像。
运行时是内嵌的 QuickJS 沙箱，脚本拿到的能力只有下面这些，没有 `fs`、`process` 和裸网络。

## 目录

- `kinds/<kind>.js` —— 覆盖或补充内建解析器（m3u / txt / pls / tvbox / json / maccms），按 `kind` 命名即生效。
- `platforms/<platform>.js` —— 平台专项：直播间解析、签名算法（R5 迁入）。

## 契约

```js
// ES module；default export 必须是对象，函数签名为 resolve(ctx, input)
export default {
  id: "example",
  version: 1,
  async resolve(ctx, input) {
    const page = await ctx.http.json("https://example.invalid/api", { query: { room: input.room } });
    return { protocol: "http-flv", url: page.data.url, expires_in: 300 };
  },
};
```

## ctx 能力

| 能力 | 说明 |
|---|---|
| `ctx.http.json(url, opts)` / `ctx.http.text(url, opts)` | 返回 Promise；opts: `{ method: "GET"|"POST", query, headers, body, timeout_ms }`。真正的请求由服务端发出，受超时、限速和域名策略约束 |
| `ctx.hash.digest(algo, data)` / `ctx.hash.hmac(algo, key, data)` | algo: `md5` / `sha1` / `sha256`，返回 hex |
| `ctx.base64.encode(data, urlSafe = true)` / `ctx.base64.decode(data)` | |
| `ctx.rand.hex(n)` / `ctx.rand.int(lo, hi)` / `ctx.rand.uuid()` | |
| `ctx.now()` | 毫秒时间戳 |
| `ctx.log.info / warn / error(msg)` | 进服务端日志 |

## 限制

- 单次调用 5 秒、16 MB 内存、1 MB 栈；超时会被中断。
- 不支持顶层 `await`。
- 修改或新增脚本后，服务在下一次解析时自动使用；也可以调用 `POST /api/v1/admin/reload` 立即校验并切换。
