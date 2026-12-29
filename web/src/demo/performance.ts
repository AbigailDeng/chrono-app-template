import { onCLS, onFCP, onINP, onLCP, onTTFB, type Metric } from 'web-vitals'

export const names = ['LCP', 'INP', 'CLS', 'FCP', 'TTFB'] as const
type Name = typeof names[number]
type Reading = Pick<Metric, 'name' | 'value' | 'rating'>
export type Vital = Reading & { revision: number; platform: 'ios' | 'android' | 'other' }
export type Samples = Partial<Record<Name, Vital>>

export function platform(agent: string, touches: number): Vital['platform'] {
  if (/Android/i.test(agent)) return 'android'
  if (/iPhone|iPad|iPod/i.test(agent) || (/Macintosh/.test(agent) && touches > 1 && !/Chrome\//.test(agent))) return 'ios'
  return 'other'
}

export function supported(name: Name, types: readonly string[], interaction: boolean) {
  const entry = { LCP: 'largest-contentful-paint', INP: 'event', CLS: 'layout-shift', FCP: 'paint', TTFB: 'navigation' }
  return types.includes(entry[name]) && (name !== 'INP' || interaction) && (name !== 'CLS' || types.includes('paint'))
}

// Copy only the scalar fields. The library mutates its metric and retains browser entries.
export function update(samples: Samples, reading: Reading, platform: Vital['platform']): Samples {
  const { name, value, rating } = reading
  if (!names.includes(name) || !Number.isFinite(value) || value < 0 || samples[name]?.value === value) return samples
  const revision = (samples[name]?.revision ?? 0) + 1
  return { ...samples, [name]: { name, value, rating, platform, revision } }
}

type Listener = (samples: Samples, flush: boolean) => void
let samples: Samples = {}
const listeners = new Set<Listener>()

// Install just once when the standalone demo boots, independent of React and consent toggles.
export function startVitals() {
  const os = platform(navigator.userAgent, navigator.maxTouchPoints)
  function notify(flush: boolean) {
    for (const listener of listeners) listener(samples, flush)
  }
  function measure(metric: Metric) {
    const next = update(samples, metric, os)
    if (next === samples) return
    const first = !samples[metric.name]
    samples = next
    notify(first || document.visibilityState === 'hidden')
  }
  window.addEventListener('pageshow', event => {
    if (event.persisted) {
      samples = {}
      notify(false)
    }
  })
  const options = { reportAllChanges: true }
  onLCP(measure, options)
  onINP(measure, options)
  onCLS(measure, options)
  onFCP(measure)
  onTTFB(measure)
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'hidden') notify(true)
  })
}

export function subscribeVitals(listener: Listener) {
  listeners.add(listener)
  listener(samples, false)
  return () => { listeners.delete(listener) }
}

// Send the latest value on consent, first observation and backgrounding. Coalesce interim changes.
export function reporter(send: (sample: Vital) => void) {
  const sent = new Map<Name, Vital>()
  return (samples: Samples) => {
    for (const sample of Object.values(samples)) {
      if (sent.get(sample.name) === sample) continue
      sent.set(sample.name, sample)
      send(sample)
    }
  }
}
