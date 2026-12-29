export type DemoEvent = 'demo_review_approved' | 'demo_review_returned' | '$exception'
export type Destination = { region: 'us' | 'eu'; token: string }

export function qaDestination(env: Record<string, string | boolean | undefined>, origin: string,
  doNotTrack?: string | null): Destination | null {
  const { VITE_POSTHOG_REGION: region, VITE_POSTHOG_QA_KEY: token } = env
  if (env.VITE_ANALYTICS_ENV !== 'qa' || doNotTrack === '1' || (region !== 'us' && region !== 'eu')
    || typeof token !== 'string' || !/^phc_[a-zA-Z0-9_-]+$/.test(token) || token === env.VITE_POSTHOG_PRODUCTION_KEY
    || origin !== env.VITE_POSTHOG_QA_ORIGIN || origin === env.VITE_POSTHOG_PRODUCTION_ORIGIN) return null
  try {
    const source = new URL(origin)
    const local = ['localhost', '127.0.0.1', '[::1]'].includes(source.hostname)
    if (source.origin !== origin || (source.protocol !== 'https:' && !(local && source.protocol === 'http:'))) return null
  } catch { return null }
  return { region, token }
}

// Consent creates a fresh random UUID. Never accept an account identifier, URL, review text or raw Error.
const anonymousSession = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i

export async function capture(target: Destination | null, anonymousId: string | null, event: DemoEvent,
  signal: AbortSignal, request: typeof fetch = fetch): Promise<'local' | 'accepted'> {
  if (!target || !anonymousId || !anonymousSession.test(anonymousId) || signal.aborted
    || (event !== 'demo_review_approved' && event !== 'demo_review_returned' && event !== '$exception')) return 'local'

  const endpoint = target.region === 'eu' ? 'https://eu.i.posthog.com/i/v0/e/' : 'https://us.i.posthog.com/i/v0/e/'
  const response = await request(endpoint, {
    method: 'POST', signal, credentials: 'omit', referrerPolicy: 'no-referrer', redirect: 'error', cache: 'no-store',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      token: target.token, event,
      properties: {
        distinct_id: anonymousId, environment: 'qa', $process_person_profile: false, $geoip_disable: true,
        $exception_list: event === '$exception' ? [{
          type: 'Error', value: 'Demo preview failed', mechanism: { handled: true, synthetic: false },
        }] : undefined,
      },
    }),
  })
  if (!response.ok || (await response.json().catch(() => null))?.status !== 1) throw new Error('Capture unavailable')
  return 'accepted'
}
