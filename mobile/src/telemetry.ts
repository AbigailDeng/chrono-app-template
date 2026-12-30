const reviews = ['native_review_approved', 'native_review_returned', 'native_review_undone'] as const
const metrics = ['js_to_first_layout_ms', 'resume_to_frame_ms', 'action_to_frame_ms'] as const
const uuidV4 = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i

export type ReviewEvent = typeof reviews[number]
export type Metric = typeof metrics[number]
type Target = { token: string; region: 'us' | 'eu' }
type Result = 'accepted' | 'failed' | 'skipped'
export type Session = {
  track(event: ReviewEvent | '$exception'): Promise<Result>
  measure(name: Metric, elapsedMs: number): Promise<Result>
  stop(): void
}

export function qaTarget(token: string | undefined, region: string | undefined): Target | null {
  if (typeof token !== 'string' || !/^phc_[a-zA-Z0-9_-]+$/.test(token) || (region !== 'us' && region !== 'eu')) {
    return null
  }
  return { token, region }
}

// The caller supplies a new random ID on each opt-in. No persistence, queuing or retries.
export function startSession(target: Target | null, platform: string, id: string, request: typeof fetch = fetch): Session | null {
  const qa = qaTarget(target?.token, target?.region)
  if (!qa || (platform !== 'ios' && platform !== 'android') || typeof id !== 'string' || !uuidV4.test(id)) return null

  const { token, region } = qa
  const endpoint = 'https://' + region + '.i.posthog.com/i/v0/e/'
  const pending = new Set<AbortController>()
  let stopped = false

  async function send(event: ReviewEvent | '$exception' | 'native_performance', metric?: {
    metric_name: Metric; metric_value: number
  }): Promise<Result> {
    if (stopped) return 'skipped'
    const controller = new AbortController()
    pending.add(controller)
    const timeout = setTimeout(() => controller.abort(), 10_000)
    try {
      const response = await request(endpoint, {
        method: 'POST', signal: controller.signal, credentials: 'omit', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          api_key: token, distinct_id: id, event,
          properties: {
            environment: 'qa', platform, $process_person_profile: false, $geoip_disable: true, ...metric,
            $exception_list: event === '$exception' ? [{
              type: 'Error', value: 'Demo preview failed', mechanism: { handled: true, synthetic: false },
            }] : undefined,
          },
        }),
      })
      const accepted = response.ok && (await response.json())?.status === 1
      if (stopped) return 'skipped'
      return accepted && !controller.signal.aborted ? 'accepted' : 'failed'
    } catch {
      return stopped ? 'skipped' : 'failed'
    } finally {
      clearTimeout(timeout)
      pending.delete(controller)
    }
  }

  return {
    async track(event) {
      if (event !== '$exception' && !reviews.includes(event)) return 'skipped'
      return send(event)
    },
    async measure(name, elapsedMs) {
      if (!metrics.includes(name) || !Number.isFinite(elapsedMs) || elapsedMs < 0) return 'skipped'
      return send('native_performance', { metric_name: name, metric_value: elapsedMs })
    },
    stop() {
      stopped = true
      for (const controller of pending) controller.abort()
    },
  }
}
