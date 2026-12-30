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

// The timer covers all attempts, backoff and body decoding. No automatic replay of writes.
export async function requestJson<T>(
  url: string,
  options: Options<T>,
  request: typeof fetch = fetch,
): Promise<JsonResult<T>> {
  const { signal, timeoutMs = 10_000, method = 'GET' } = options
  const retries = options.method === 'POST' ? 0 : options.retries ?? 0
  if (signal?.aborted) return { ok: false, kind: 'cancelled' }
  if (!Number.isInteger(timeoutMs) || timeoutMs < 1 || timeoutMs > 2_147_483_647 ||
      !Number.isInteger(retries) || retries < 0 || retries > 2 ||
      (method !== 'GET' && method !== 'POST')) {
    return { ok: false, kind: 'invalid-request' }
  }

  const controller = new AbortController()
  const init: RequestInit = { method, signal: controller.signal, credentials: 'omit' }
  if (options.method === 'POST') {
    init.headers = { 'Content-Type': 'application/json' }
    try {
      init.body = JSON.stringify(options.body)
      if (init.body === undefined) return { ok: false, kind: 'invalid-request' }
    } catch {
      return { ok: false, kind: 'invalid-request' }
    }
  }

  // Some native transports settle late or ignore abort while reading the body.
  const cancel = () => controller.abort()
  const stopped = new Promise<null>(resolve => {
    controller.signal.addEventListener('abort', () => resolve(null), { once: true })
  })
  signal?.addEventListener('abort', cancel)
  const deadline = setTimeout(cancel, timeoutMs)
  try {
    for (let attempt = 0; !controller.signal.aborted; attempt++) {
      if (attempt > 0) {
        const delay = 200 * 2 ** (attempt - 1)
        await new Promise<void>(resolve => {
          const wake = setTimeout(resolve, delay)
          stopped.then(() => {
            clearTimeout(wake)
            resolve()
          })
        })
        if (controller.signal.aborted) break
      }

      let response: Response | null
      try {
        response = await Promise.race([request(url, init), stopped])
      } catch {
        if (controller.signal.aborted) break
        if (attempt < retries) continue
        return { ok: false, kind: 'network' }
      }
      if (!response || controller.signal.aborted) break
      const { status } = response
      if (!response.ok) {
        if (attempt < retries && transient.has(status) && !response.headers.has('Retry-After')) continue
        return { ok: false, kind: 'http', status }
      }

      try {
        const data: unknown = await Promise.race([response.json(), stopped])
        if (controller.signal.aborted) break
        if (options.validate(data)) return { ok: true, status, data }
      } catch {
        if (controller.signal.aborted) break
      }
      return { ok: false, kind: 'invalid-response', status }
    }
    return { ok: false, kind: signal?.aborted ? 'cancelled' : 'timeout' }
  } finally {
    clearTimeout(deadline)
    signal?.removeEventListener('abort', cancel)
  }
}
