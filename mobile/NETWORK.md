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

页面离开或同一查询被替换时，调用 `owner.abort()`。后续请求使用新控制器。默认总期限为 10 秒，包含请求、等待重试和读取响应。调用者可以显式开启 GET 重试，重试次数为 0、1 或 2，默认 0。仅在连接失败或状态码为 408、502、503、504 时按 200 毫秒、400 毫秒退避。收到 Retry-After 时立即把 HTTP 结果交给上层处理。停止共享会中断本次发起的所有 PostHog 请求。

| 失败种类 | 建议处理 |
| --- | --- |
| cancelled | 用户已离开或撤回授权，忽略旧结果 |
| timeout、network | 保留草稿，必要时提示手动重试读取。网络错误不能单独证明设备处于离线状态 |
| http | 按 status 区分权限不足、限流和服务故障 |
| invalid-request | 检查超时、重试次数和请求体是否可序列化 |
| invalid-response | 检查 JSON 格式及字段类型，拒绝使用不符合约定的数据 |

POST 传入 `method: 'POST'`、`body` 和 `validate`。POST 永不自动重发。写入超时或中断后，服务端可能已经处理请求，须核对回执后再决定下一步。接口应返回 JSON，空响应会触发 invalid-response。实际用法见 [PostHog QA 上报](src/telemetry.ts)。

在 mobile 目录运行 `node --test src/http.test.ts src/telemetry.test.ts`。测试使用本机临时 HTTP 服务和模拟传输，覆盖真实的请求与响应、超时、授权撤回、重试上限和异常回执，无需真实项目凭据。
