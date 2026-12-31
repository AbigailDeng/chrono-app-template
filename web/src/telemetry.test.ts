import assert from 'node:assert/strict'
import test from 'node:test'
import { capture, qaDestination } from './demo/telemetry.ts'
import type { DemoEvent } from './demo/telemetry.ts'

const origin = 'https://qa.example.org'
const env = { VITE_ANALYTICS_ENV: 'qa', VITE_POSTHOG_REGION: 'eu', VITE_POSTHOG_QA_ORIGIN: origin,
  VITE_POSTHOG_QA_KEY: 'phc_test_qa' }
const target = qaDestination(env, origin)
const session = crypto.randomUUID()
const signal = new AbortController().signal
const blocked = async () => assert.fail('unexpected analytics request')

test('only explicit QA builds with a matching secure origin and a public project key can send', () => {
  assert.deepEqual(target, { region: 'eu', token: env.VITE_POSTHOG_QA_KEY })
  assert.equal(qaDestination({}, origin), null)
  assert.equal(qaDestination(env, origin, '1'), null)
  assert.equal(qaDestination(env, 'https://example.org'), null)
  for (const overrides of [{ VITE_ANALYTICS_ENV: 'production' }, { VITE_POSTHOG_REGION: 'other' },
    { VITE_POSTHOG_QA_KEY: 'phx_personal' }, { VITE_POSTHOG_PRODUCTION_KEY: env.VITE_POSTHOG_QA_KEY },
    { VITE_POSTHOG_PRODUCTION_ORIGIN: origin }]) {
    assert.equal(qaDestination({ ...env, ...overrides }, origin), null)
  }
  for (const site of ['http://qa.example.org', 'http://localhost.example.org', 'ftp://localhost', origin + '/', 'bad']) {
    assert.equal(qaDestination({ ...env, VITE_POSTHOG_QA_ORIGIN: site }, site), null)
  }
  for (const site of ['http://localhost:5173', 'http://127.0.0.1:5173', 'http://[::1]:5173']) {
    assert.ok(qaDestination({ ...env, VITE_POSTHOG_QA_ORIGIN: site }, site))
  }
})

test('missing consent, revoked signals, account data and custom event names stay local', async () => {
  assert.equal(await capture(null, session, '$exception', signal, blocked), 'local')
  for (const id of [null, '', 'name@example.org']) {
    assert.equal(await capture(target, id, 'demo_review_approved', signal, blocked), 'local')
  }
  assert.equal(await capture(target, session, '$exception', AbortSignal.abort(), blocked), 'local')
  assert.equal(await capture(target, session, 'review title' as DemoEvent, signal, blocked), 'local')
})

test('both business actions and the handled exception send only their fixed, anonymous fields', async () => {
  for (const region of ['us', 'eu']) {
    const dest = qaDestination({ ...env, VITE_POSTHOG_REGION: region }, origin)
    for (const event of ['demo_review_approved', 'demo_review_returned', '$exception'] as const) {
      let calls = 0
      const result = await capture(dest, session, event, signal, async (url, init) => {
        calls++
        assert.equal(url, 'https://' + region + '.i.posthog.com/i/v0/e/')
        assert.equal(init?.signal, signal)
        assert.equal(init?.method, 'POST')
        assert.equal(init?.credentials, 'omit')
        assert.equal(init?.referrerPolicy, 'no-referrer')
        assert.equal(init?.redirect, 'error')
        assert.equal(init?.cache, 'no-store')
        assert.deepEqual(init?.headers, { 'Content-Type': 'application/json' })
        const properties = { distinct_id: session, environment: 'qa', $process_person_profile: false, $geoip_disable: true }
        assert.deepEqual(JSON.parse(String(init?.body)), {
          token: env.VITE_POSTHOG_QA_KEY, event,
          properties: event !== '$exception' ? properties : { ...properties, $exception_list: [{
            type: 'Error', value: 'Demo preview failed', mechanism: { handled: true, synthetic: false },
          }] },
        })
        return Response.json({ status: region === 'us' ? 'Ok' : 1 })
      })
      assert.equal(result, 'accepted')
      assert.equal(calls, 1)
    }
  }
})

test('failed HTTP, network errors and missing or negative receipts never claim acceptance', async () => {
  for (const response of [Response.json({ status: 1 }, { status: 400 }), new Response('invalid'),
    Response.json({ status: 0 }), Response.json({}), Response.json({ status: '1' }),
    Response.json({ status: 'Ok' }, { status: 503 }), Response.json({ status: 'OK' })]) {
    await assert.rejects(capture(target, session, '$exception', signal, async () => response), /Capture unavailable/)
  }
  await assert.rejects(capture(target, session, '$exception', signal, async () => { throw new Error('Offline') }), /Offline/)
})
