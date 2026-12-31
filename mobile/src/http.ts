export type JsonResult<T> =
  | { ok: true; status: number; data: T }
  | { ok: false; kind: 'http' | 'invalid-response'; status: number }
  | { ok: false; kind: 'invalid-request' | 'network' | 'timeout' | 'cancelled' }

type Options<T> = {
  validate: (value: unknown) => value is T
  signal?: AbortSignal
  timeoutMs?: number
} & ({ method?: 'GET'; retries?: number } | { method: 'POST'; body: unknown })

const transient = new Set([408, 502, 503, 504])

type Transport = (url: string, init: RequestInit, deadline: number) => Promise<Response>
type AndroidPostModule = {
  PendingPost: new (url: string, body: string, remainingMs: number) => {
    send(): Promise<{ status: number; body: string | null }>
    cancel(): void
    release(): void
  }
}

// Expo Go cannot mark an OkHttp request body as one-shot. Never fall back to fetch there.
export function androidPostTransport(module: AndroidPostModule | null): Transport | null {
  if (!module?.PendingPost) return null
  return async (url, init, deadline) => {
    const { body, signal } = init
    const remaining = Math.ceil(deadline - performance.now())
    if (typeof body !== 'string' || signal?.aborted || remaining <= 0) throw new Error('Invalid POST')
    const call = new module.PendingPost(url, body, remaining)
    const cancel = () => call.cancel()
    signal?.addEventListener('abort', cancel)
    try {
      if (signal?.aborted || performance.now() >= deadline) throw new Error('POST stopped')
      const reply = await call.send()
      return new Response(reply.body, { status: reply.status })
    } finally {
      signal?.removeEventListener('abort', cancel)
      call.release()
    }
  }
}

// RN's global fetch ignores redirect mode. Expo config and tests also load this module in Node.
const native = typeof navigator !== 'undefined' && navigator.product === 'ReactNative'
const defaultRequest: Transport = native
  ? (require('expo/fetch') as typeof import('expo/fetch')).fetch
  : fetch
const post = native && require('react-native').Platform.OS === 'android'
  ? androidPostTransport((require('expo') as typeof import('expo')).requireOptionalNativeModule<AndroidPostModule>('SinglePost'))
  : defaultRequest
export const canPost = post !== null

export async function requestJson<T>(
  url: string,
  options: Options<T>,
  request: Transport | null = options.method === 'POST' ? post : defaultRequest,
): Promise<JsonResult<T>> {
  const start = performance.now()
  const { signal, timeoutMs = 10_000, method = 'GET' } = options
  const retries = options.method === 'POST' ? 0 : options.retries ?? 0
  if (signal?.aborted) return { ok: false, kind: 'cancelled' }
  if (!request || !Number.isInteger(timeoutMs) || timeoutMs < 1 || timeoutMs > 2_147_483_647 ||
      !Number.isInteger(retries) || retries < 0 || retries > 2 ||
      (method !== 'GET' && method !== 'POST')) {
    return { ok: false, kind: 'invalid-request' }
  }

  // A timer cannot interrupt synchronous serialization, parsing or validation.
  const deadline = start + timeoutMs
  let active: AbortController | undefined
  const controller = new AbortController()
  const interrupted = () => controller.signal.aborted || performance.now() >= deadline
  const failure = () => ({ ok: false, kind: signal?.aborted ? 'cancelled' : 'timeout' } as const)
  const cancel = () => {
    controller.abort()
    active?.abort()
  }
  const stopped = new Promise<null>(resolve => {
    controller.signal.addEventListener('abort', () => resolve(null), { once: true })
  })
  signal?.addEventListener('abort', cancel)
  const timer = setTimeout(cancel, Math.ceil(deadline - performance.now()))
  try {
    const init: RequestInit = { method, credentials: 'omit', redirect: 'manual' }
    if (options.method === 'POST') {
      init.headers = { 'Content-Type': 'application/json' }
      try {
        init.body = JSON.stringify(options.body)
      } catch {
        return interrupted() ? failure() : { ok: false, kind: 'invalid-request' }
      }
      if (interrupted()) return failure()
      if (init.body === undefined) return { ok: false, kind: 'invalid-request' }
    }

    for (let attempt = 0; !interrupted(); attempt++) {
      if (attempt > 0) {
        const delay = 200 * 2 ** (attempt - 1)
        await new Promise<void>(resolve => {
          const wake = setTimeout(resolve, delay)
          stopped.then(() => {
            clearTimeout(wake)
            resolve()
          })
        })
        if (interrupted()) break
      }

      let response: Response | null
      active = new AbortController()
      try {
        response = await Promise.race([request(url, { ...init, signal: active.signal }, deadline), stopped])
      } catch {
        if (interrupted()) break
        if (attempt < retries) continue
        return { ok: false, kind: 'network' }
      }
      if (!response || interrupted()) break
      const { status } = response
      if (!response.ok) {
        const retry = attempt < retries && transient.has(status) && !response.headers.has('Retry-After')
        // Stop the unread body before backoff, without cancelling the next attempt.
        active.abort()
        if (interrupted()) break
        if (retry) continue
        return { ok: false, kind: 'http', status }
      }

      try {
        const data: unknown = await Promise.race([response.json(), stopped])
        if (interrupted()) break
        if (options.validate(data) && !interrupted()) return { ok: true, status, data }
      } catch {
        active.abort()
      }
      if (interrupted()) break
      return { ok: false, kind: 'invalid-response', status }
    }
    active?.abort()
    return failure()
  } finally {
    clearTimeout(timer)
    signal?.removeEventListener('abort', cancel)
  }
}
