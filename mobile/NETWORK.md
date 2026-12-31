# 移动端 JSON 请求

在项目里从 `src/http.ts` 导入 `requestJson`。仅传入可信服务的 HTTPS 地址。调用者负责按环境选择地址、校验返回数据和显示本地化错误。请求使用 `credentials: 'omit'`，不会记录 URL、请求内容、原始异常或响应文本。

```ts
import { requestJson } from './src/http'

const owner = new AbortController()
const result = await requestJson('https://example.com/queue/count', {
  validate: (value): value is number => typeof value === 'number' && Number.isInteger(value),
  signal: owner.signal,
  timeoutMs: 5000,
  retries: 2,
})
if (result.ok) {
  // result.data has type number
} else if (result.kind !== 'cancelled') {
  // Map result.kind to localized feedback.
}
```

页面离开或同一查询被替换时，调用 `owner.abort()`。停止共享会中断本次发起的所有 PostHog 请求。默认总期限为 10 秒，从进入请求层开始，包含序列化、请求、等待重试、读取响应、解析和校验。同步工作无法中途抢占，结束后会核对剩余时间和取消状态，过期就停止发送或丢弃结果。

调用者可以显式开启 GET 重试，重试次数为 0、1 或 2，默认 0。仅在连接失败或状态码为 408、502、503、504 时按 200 毫秒、400 毫秒退避。收到 Retry-After 时立即把 HTTP 结果交给上层处理。每次尝试使用独立的取消信号，收到错误状态就中断未读的响应体，再决定是否等待重试。

原生端使用 SDK 55 自带的 `expo/fetch`，Node 使用内置 `fetch`。两端均用 `redirect: 'manual'`，将 3xx 作为 HTTP 错误返回，不跟随 Location。React Native 的全局 `fetch` 会忽略该选项，不能用它替换原生传输。测试注入的传输也要遵守重定向、凭据和取消约定。

| 失败种类 | 建议处理 |
| --- | --- |
| cancelled | 用户已离开或撤回授权，忽略旧结果 |
| timeout、network | 保留草稿，必要时提示手动重试读取。网络错误不能单独证明设备处于离线状态 |
| http | 按 status 区分权限不足、限流和服务故障 |
| invalid-request | 检查超时、重试次数和请求体是否可序列化 |
| invalid-response | 检查 JSON 格式及字段类型，拒绝使用不符合约定的数据 |

POST 传入 `method: 'POST'`、`body` 和 `validate`。POST 永不自动重发。写入超时或中断后，服务端可能已经处理请求，须核对回执后再决定下一步。接口应返回 JSON，空响应会触发 invalid-response。实际用法见 [PostHog QA 上报](src/telemetry.ts)。

在 mobile 目录运行 `node --test src/http.test.ts src/telemetry.test.ts src/environment.test.ts`。测试使用本机临时 HTTP 服务和模拟传输，覆盖 307、308 的实际收件次数、同步及异步超时、授权撤回、重试上限和异常回执，无需真实项目凭据。原生传输还需在两端单独核对回环服务的收件和关闭记录。
