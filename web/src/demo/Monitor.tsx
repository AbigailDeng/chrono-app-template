import { useEffect, useRef, useState } from 'react'
import { Activity, TriangleAlert } from 'lucide-react'
import { messages } from '../messages'
import { Button } from '../ui/Controls'
import { capture, qaDestination, type DemoEvent } from './telemetry'
import { names, reporter, subscribeVitals, supported, type Samples, type Vital } from './performance'

type Receipt = { id: number; event: DemoEvent; state: 'local' | 'sending' | 'accepted' | 'failed' }
type Session = { id: string; controller: AbortController; report: (samples: Samples) => void }

export function useMonitor(locale: string) {
  const t = messages(locale, 'review')
  const session = useRef<Session | null>(null)
  const [enabled, setEnabled] = useState(false)
  const counter = useRef(0)
  const [receipts, setReceipts] = useState<Receipt[]>([])
  const [samples, setSamples] = useState<Samples>({})
  const [delivery, setDelivery] = useState<Partial<Record<Vital['name'], { sample: Vital; state: Receipt['state'] }>>>({})
  const target = typeof window === 'undefined' ? null : qaDestination(import.meta.env, window.location.origin, navigator.doNotTrack)

  function stop() {
    session.current?.controller.abort()
    session.current = null
    setEnabled(false)
    setReceipts([])
    setDelivery({})
  }

  useEffect(() => {
    const unsubscribe = subscribeVitals((current, flush) => {
      setSamples(current)
      if (flush) session.current?.report(current)
    })
    // A restored page starts a new measurement lifecycle. Ask again before sharing it.
    function restore(event: PageTransitionEvent) {
      if (event.persisted) stop()
    }
    window.addEventListener('pageshow', restore)
    return () => {
      unsubscribe()
      window.removeEventListener('pageshow', restore)
      session.current?.controller.abort()
      session.current = null
    }
  }, [])

  function toggle() {
    if (session.current) return stop()
    if (!target) return
    const id = crypto.randomUUID()
    const controller = new AbortController()
    const report = reporter(sample => {
      const signal = AbortSignal.any([controller.signal, AbortSignal.timeout(8000)])
      function settle(state: Receipt['state']) {
        if (controller.signal.aborted) return
        setDelivery(previous => {
          if (state !== 'sending' && previous[sample.name]?.sample !== sample) return previous
          return { ...previous, [sample.name]: { sample, state } }
        })
      }
      settle('sending')
      void capture(target, id, sample, signal).then(settle, () => settle('failed'))
    })
    session.current = { id, controller, report }
    setReceipts([])
    setEnabled(true)
    report(samples)
  }

  function record(event: DemoEvent) {
    const consent = session.current
    const id = ++counter.current
    const receipt: Receipt = { id, event, state: consent && target ? 'sending' : 'local' }
    setReceipts(previous => [receipt, ...previous].slice(0, 5))
    if (!consent || !target) return
    const signal = AbortSignal.any([consent.controller.signal, AbortSignal.timeout(8000)])
    function settle(state: Receipt['state']) {
      if (consent !== session.current) return
      setReceipts(previous => previous.map(item => item.id === id ? { ...item, state } : item))
    }
    void capture(target, consent.id, event, signal).then(settle, () => settle('failed'))
  }

  function testError() {
    try {
      throw new Error('Demo preview failed')
    } catch {
      // Only this fixed failure is allowed into the QA project. Do not forward the raw Error.
      record('$exception')
    }
  }

  return {
    record,
    panel: <section className="review-monitor" aria-labelledby="monitor-heading">
      <h2 id="monitor-heading"><Activity size={17} aria-hidden="true" />{t.monitor}</h2>
      <p>{target ? t.consent : t.offline}</p>
      {target && <Button color="secondary" onPress={toggle}>{enabled ? t.revoke : t.share}</Button>}
      <Button color="secondary" iconLeading={<TriangleAlert size={15} aria-hidden="true" />} onPress={testError}>{t.testError}</Button>
      <div role="status" aria-live="polite">
        {receipts.length === 0 ? <p>{t.noEvents}</p> : <ol>
          {receipts.map(({ id, event, state }) => <li key={id}>
            <code>{event}</code>
            {event === '$exception' && <span>{t.errorCaught}</span>}
            <span data-state={state}>{t[state]}</span>
          </li>)}
        </ol>}
      </div>
      <div className="review-vitals">
        <h3>{t.vitals}</h3>
        <p>{t.vitalsHint}</p>
        <dl>{names.map(name => {
          const sample = samples[name]
          const available = typeof window === 'undefined' || supported(name, window.PerformanceObserver?.supportedEntryTypes ?? [],
            typeof PerformanceEventTiming !== 'undefined' && 'interactionId' in PerformanceEventTiming.prototype)
          const result = delivery[name]
          return <div key={name}>
            <dt><strong>{name}</strong> {t[name]}</dt>
            <dd>{sample
              ? <><b>{name === 'CLS' ? sample.value.toFixed(3) : Math.round(sample.value) + ' ms'}</b>
                <span data-rating={sample.rating}>{t[sample.rating]}</span></>
              : <span>{available ? t.waitingMetric : t.unsupported}</span>}</dd>
            {enabled && sample && <dd className="review-delivery">{result?.sample === sample
              ? t['metric_' + result.state] : t.pendingMetric}</dd>}
          </div>
        })}</dl>
      </div>
    </section>,
  }
}
