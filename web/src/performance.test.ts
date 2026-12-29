import assert from 'node:assert/strict'
import test from 'node:test'
import { names, platform, reporter, supported, update, type Vital } from './demo/performance.ts'
import { capture, qaDestination } from './demo/telemetry.ts'

const origin = 'http://127.0.0.1:5194'
const target = qaDestination({ VITE_ANALYTICS_ENV: 'qa', VITE_POSTHOG_REGION: 'us',
  VITE_POSTHOG_QA_ORIGIN: origin, VITE_POSTHOG_QA_KEY: 'phc_test_qa' }, origin)
const session = crypto.randomUUID()
const signal = new AbortController().signal
const example: Vital = { name: 'CLS', value: 0, rating: 'good', platform: 'android', revision: 1 }

test('classifies OS locally and keeps unavailable readings separate from a measured zero', () => {
  assert.equal(platform('iPhone', 5), 'ios')
  assert.equal(platform('Macintosh', 5), 'ios')
  assert.equal(platform('Macintosh', 0), 'other')
  assert.equal(platform('Macintosh Chrome/160.0.0.0 Safari/537.36', 5), 'other')
  assert.equal(platform('Linux Android 16', 5), 'android')
  assert.equal(supported('INP', ['event'], false), false)
  assert.equal(supported('CLS', ['paint'], true), false)
  assert.equal(supported('LCP', ['largest-contentful-paint'], false), true)
  assert.equal(supported('INP', ['event'], true), true)
  assert.equal(supported('TTFB', [], false), false)
  assert.deepEqual(update({}, example, 'android'), { CLS: example })
})

test('copies scalars, coalesces changes and deduplicates background notifications per consent', () => {
  const input = { ...example, entries: [{ url: 'private' }] }
  const first = update({}, input, 'android')
  input.value = .1
  const second = update(first, input, 'android')
  const last = update(second, { ...input, value: .09 }, 'android')
  assert.equal(update(last, { ...input, value: .09 }, 'android'), last)
  const calls: Vital[] = []
  const send = reporter(sample => calls.push(sample))
  send(first)
  send(first)
  send(last)
  send(last)
  assert.deepEqual(calls, [example, { ...example, value: .09, revision: 3 }])
  reporter(sample => calls.push(sample))(last)
  assert.equal(calls.length, 3)
  assert.deepEqual(update({}, example, 'ios').CLS, { ...example, platform: 'ios' })
})

test('only sends supported scalar metrics with an active anonymous QA session', async () => {
  for (const name of names) {
    const reading = { ...example, name, entries: ['private'], url: '/secret', distinct_id: 'account' }
    assert.equal(await capture(target, session, reading, signal, async (url, init) => {
      assert.equal(url, 'https://us.i.posthog.com/i/v0/e/')
      assert.equal(init?.keepalive, true)
      assert.equal(init?.referrerPolicy, 'no-referrer')
      assert.equal(init?.credentials, 'omit')
      assert.equal(init?.signal, signal)
      assert.deepEqual(JSON.parse(String(init?.body)), {
        token: 'phc_test_qa', event: 'demo_web_vital', properties: {
          metric_name: name, metric_value: 0, metric_rating: 'good', platform: 'android', revision: 1,
          distinct_id: session, environment: 'qa', $process_person_profile: false, $geoip_disable: true,
        },
      })
      return Response.json({ status: 1 })
    }), 'accepted')
  }
  const block = async () => assert.fail('unexpected request')
  for (const change of [{ value: Infinity }, { value: NaN }, { value: -1 }, { revision: 0 }, { revision: .5 },
    { name: 'custom' }, { rating: 'headline' }, { platform: 'user-agent' }]) {
    assert.equal(await capture(target, session, { ...example, ...change } as Vital, signal, block), 'local')
  }
  assert.equal(await capture(null, session, example, signal, block), 'local')
  assert.equal(await capture(target, null, example, signal, block), 'local')
  assert.equal(await capture(target, session, example, AbortSignal.abort(), block), 'local')
  await assert.rejects(capture(target, session, example, signal, async () => Response.json({ status: 0 })))
})
