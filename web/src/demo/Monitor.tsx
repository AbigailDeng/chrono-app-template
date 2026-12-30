import { useEffect, useRef, useState } from 'react'
import { Activity, TriangleAlert } from 'lucide-react'
import { messages } from '../messages'
import { Button } from '../ui/Controls'
import { capture, qaDestination, type DemoEvent } from './telemetry'

type Receipt = { id: number; event: DemoEvent; state: 'local' | 'sending' | 'accepted' | 'failed' }

export function useMonitor(locale: string) {
  const t = messages(locale, 'review')
  const session = useRef<{ id: string; controller: AbortController } | null>(null)
  const [enabled, setEnabled] = useState(false)
  const counter = useRef(0)
  const [receipts, setReceipts] = useState<Receipt[]>([])
  const target = typeof window === 'undefined' ? null : qaDestination(import.meta.env, window.location.origin, navigator.doNotTrack)
  useEffect(() => () => session.current?.controller.abort(), [])

  function toggle() {
    if (session.current) {
      session.current.controller.abort()
      session.current = null
    } else if (target) {
      session.current = { id: crypto.randomUUID(), controller: new AbortController() }
    }
    setReceipts([])
    setEnabled(Boolean(session.current))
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
    </section>,
  }
}
