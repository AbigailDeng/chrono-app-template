import { test } from 'node:test'
import assert from 'node:assert/strict'
import { apiJson, ApiFailure, observeRequests } from './api.ts'
import type { Sample } from './api.ts'
import { monitorReliability, renderFailure } from '../modules/diagnostics.ts'
import { loadReports } from '../modules/reports.ts'
import { readUpdates } from '../modules/data.ts'

test('caller cancellation reaches the transport and produces no error sample', async () => {
  const samples: Sample[] = []
  const stop = observeRequests(event => samples.push(event))
  try {
    for (const load of [loadReports.bind(null, 'a', ''), readUpdates.bind(null, 'a', '', '')]) {
      const caller = new AbortController()
      let reached = false
      const promise = load(caller.signal, async (_, init) => {
        assert.ok(init?.signal)
        init.signal.addEventListener('abort', () => { reached = true })
        caller.abort()
        init.signal.throwIfAborted()
        throw Error('not cancelled')
      })
      await assert.rejects(promise, { name: 'AbortError' })
      assert.equal(reached, true)
    }
    assert.deepEqual(samples, [])
  } finally { stop() }
})

test('deadline covers the response body and retains only the request ID', async () => {
  const samples: Sample[] = []
  const stop = observeRequests(event => samples.push(event))
  try {
    const read = apiJson('configuration', '/api/app', { timeoutMs: 15 }, async (_, init) => {
      const body = new ReadableStream({
        start(controller) {
          const timer = setTimeout(() => controller.close(), 500)
          init!.signal!.addEventListener('abort', () => {
            clearTimeout(timer)
            controller.error(init!.signal!.reason)
          })
        },
      })
      return new Response(body, { headers: { 'X-Request-Id': 'req-5' } })
    })
    await assert.rejects(read, error => error instanceof ApiFailure && error.kind === 'timeout' && error.requestId === 'req-5')
    assert.equal(samples.length, 1)
    assert.equal(samples[0].outcome, 'timeout')
  } finally { stop() }
})

test('API diagnostics omit URLs, subjects, payloads and errors and cannot break a request', async () => {
  const samples: Sample[] = []
  const stop = observeRequests(sample => { samples.push(sample); throw Error('observer') })
  try {
    const example = await apiJson('reports', '/api/private?key=secret', { subject: 'secret', body: { secret: 1 }, method: 'POST' },
      async () => new Response('secret', { status: 403, headers: { 'X-Request-Id': 'unsafe value' } }))
    assert.equal(example.status, 403)
    assert.equal(example.requestId, '')
    await assert.rejects(apiJson('session', '/api/session', {}, async () => new Response('secret')),
      error => error instanceof ApiFailure && error.kind === 'invalid')
    await assert.rejects(apiJson('session', 'https://other.test/api/session', {}, async () => assert.fail('external URL')))
    assert.deepEqual(samples.map(s => s.outcome), ['http', 'invalid'])
    assert.doesNotMatch(JSON.stringify(samples), /secret|private|unsafe/)
  } finally { stop() }
})

test('reliability events are bounded, ignore pre-consent requests and stop immediately on withdrawal', async () => {
  const consent = new AbortController()
  const events = new EventTarget()
  const sent: string[] = []
  const before = apiJson('health', '/api/healthz', {}, async () => new Response(null, { status: 403 }))
  monitorReliability({ stage: 'qa', endpoint: 'https://example.test', token: 'phc_fake' }, 'anonymous',
    consent.signal, () => assert.fail('unexpected failure'), events, async (_, options) => {
      assert.equal(options?.credentials, 'omit')
      assert.equal(options?.referrerPolicy, 'no-referrer')
      assert.equal(options?.signal, consent.signal)
      sent.push(String(options?.body))
      return Response.json({ status: 'Ok' })
    })
  await before
  assert.equal(sent.length, 0)
  for (let i = 0; i < 2; i++) {
    await apiJson('discussions', '/api/private', { subject: 'secret' }, async () =>
      Response.json({ error: 'private' }, { status: 503, headers: { 'X-Request-Id': 'trace-1' } }))
    events.dispatchEvent(new CustomEvent('unhandledrejection', { detail: 'secret' }))
    events.dispatchEvent(new Event(renderFailure))
  }
  consent.abort()
  events.dispatchEvent(new Event('error'))
  await apiJson('permissions', '/api/private', {}, async () => new Response(null, { status: 401 }))
  assert.deepEqual(sent.map(s => JSON.parse(s).properties.kind), ['5xx', 'promise', 'render'])
  assert.doesNotMatch(sent.join(''), /private|secret|trace-1|discussions/)
})
