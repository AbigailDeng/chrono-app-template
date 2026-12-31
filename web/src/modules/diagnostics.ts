import { observeRequests } from '../data/api.ts'
import { requireCaptureReceipt } from '../posthog.ts'
import type { Destination } from './metrics.ts'

export const renderFailure = 'chrono-app:render-failure'

// First occurrence per category and approximate timing only. A request ID is for local support, never analytics.
export function monitorReliability(target: Destination, id: string, signal: AbortSignal, failed: () => void,
  events: EventTarget = window, request: typeof fetch = fetch) {
  if (signal.aborted) return
  const recorded = new Set<string>()
  function report(kind: 'render' | 'script' | 'promise' | 'timeout' | 'network' | 'invalid' | '4xx' | '5xx' | 'slow',
    durationMs?: number) {
    if (signal.aborted || recorded.has(kind) || navigator.doNotTrack === '1') return
    recorded.add(kind)
    const elapsed = durationMs === undefined ? undefined : durationMs < 1000 ? 'under_1s' : durationMs < 5000 ? '1_to_5s' : '5s_plus'
    void request(target.endpoint, {
      method: 'POST', signal, credentials: 'omit', redirect: 'error', referrerPolicy: 'no-referrer', cache: 'no-store',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        api_key: target.token, distinct_id: id, event: 'web_reliability',
        properties: { environment: target.stage, kind, elapsed, $process_person_profile: false, $geoip_disable: true },
      }),
    }).then(requireCaptureReceipt).catch(() => { if (!signal.aborted) failed() })
  }
  const stop = observeRequests(({ status, outcome, durationMs }) => {
    if (outcome === 'http') report(status >= 500 ? '5xx' : '4xx', durationMs)
    else if (outcome !== 'ok') report(outcome, durationMs)
    else if (durationMs >= 5000) report('slow', durationMs)
  })
  signal.addEventListener('abort', stop, { once: true })
  events.addEventListener(renderFailure, () => report('render'), { signal })
  events.addEventListener('error', () => report('script'), { signal })
  events.addEventListener('unhandledrejection', () => report('promise'), { signal })
}
