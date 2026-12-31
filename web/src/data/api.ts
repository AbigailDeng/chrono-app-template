// Only bounded labels leave the transport. Never pass URLs, payloads, actor IDs or exception text to observers.
export type Area = 'configuration' | 'session' | 'permissions' | 'discussions' | 'reports' | 'health'
type Failure = 'timeout' | 'network' | 'invalid'
type Options = {
  method?: string
  body?: unknown
  subject?: string | null
  signal?: AbortSignal
  timeoutMs?: number
}
export type Sample = {
  area: Area
  durationMs: number
  status: number
  outcome: 'ok' | 'http' | Failure
  requestId: string
}
const observers = new Set<(sample: Sample) => void>()
export function observeRequests(listener: (sample: Sample) => void) {
  observers.add(listener)
  return () => { observers.delete(listener) }
}

export class ApiFailure extends Error {
  readonly kind: Failure
  readonly requestId: string
  constructor(kind: Failure, requestId: string) {
    super(kind)
    this.kind = kind
    this.requestId = requestId
  }
}

// Read the body under the same deadline as the headers. The feature owns its
// response schema and HTTP error vocabulary. No request is implicitly replayed.
export async function apiJson<T = unknown>(area: Area, path: string, options: Options = {}, request: typeof fetch = fetch) {
  const { method = 'GET', body, subject, signal, timeoutMs = 15000 } = options
  if (!path.startsWith('/api/')) throw new TypeError('Expected a local API path')
  signal?.throwIfAborted()
  const headers: Record<string, string> = { Accept: 'application/json' }
  if (subject !== undefined) headers['X-Chrono-Expected-Subject'] = encodeURIComponent(subject ?? '')
  if (body !== undefined) headers['Content-Type'] = 'application/json'
  const payload = body === undefined ? undefined : JSON.stringify(body)
  const deadline = AbortSignal.timeout(timeoutMs)
  const active = signal ? AbortSignal.any([signal, deadline]) : deadline
  const start = performance.now()
  let requestId = ''
  let status = 0
  const listeners = [...observers]
  let outcome: Sample['outcome'] = 'network'
  try {
    const response = await request(path, {
      signal: active, method, headers, mode: 'same-origin', redirect: 'error', cache: 'no-store',
      credentials: subject === null || area === 'health' ? 'omit' : 'same-origin',
      body: payload,
    })
    status = response.status
    const id = response.headers.get('x-request-id')
    if (id && /^[a-zA-Z0-9-]{1,64}$/.test(id)) requestId = id
    let data: T | undefined
    if (status !== 204) {
      try { data = await response.json() } catch (cause) {
        // Preserve a known HTTP rejection even if the error page is HTML.
        if (response.ok || active.aborted) throw cause
      }
    }
    active.throwIfAborted()
    outcome = response.ok ? 'ok' : 'http'
    return { ok: response.ok, status, data, requestId }
  } catch (cause) {
    signal?.throwIfAborted()
    outcome = deadline.aborted ? 'timeout' : cause instanceof SyntaxError ? 'invalid' : 'network'
    throw new ApiFailure(outcome, requestId)
  } finally {
    if (!signal?.aborted) {
      const durationMs = Math.round(performance.now() - start)
      for (const notify of listeners) {
        if (!observers.has(notify)) continue
        try { notify({ area, status, durationMs, outcome, requestId }) } catch { /* Observers cannot change the result. */ }
      }
    }
  }
}
