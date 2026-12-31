import test from 'node:test'
import assert from 'node:assert/strict'
import { destination } from './routes.ts'

test('configured app scheme maps one-based posters to array indexes', () => {
  const resolve = (url: string) => destination(url, 'sample-qa', 3)
  assert.deepEqual(resolve('sample-qa://history'), { screen: 'history' })
  assert.deepEqual(resolve('sample-qa://review'), { screen: 'review' })
  assert.deepEqual(resolve('sample-qa://review/3'), { screen: 'review', index: 2 })
  for (const target of ['sample://history', 'https://review/2', 'sample-qa://review/4',
    'sample-qa://review/0', 'sample-qa://review/-1', 'sample-qa://review/1?approve',
    'sample-qa://history#other', 'sample-qa://review/2/approve', 'sample-qa://review/01']) {
    assert.equal(resolve(target), null)
  }
})

test('only Expo Go accepts the Metro link shape', () => {
  const valid = 'exp://127.0.0.1:8101/--/history'
  assert.equal(destination(valid, 'sample', 3), null)
  assert.deepEqual(destination(valid, 'sample', 3, true), { screen: 'history' })
  assert.equal(destination('exp://localhost/--/foo/--/review/1', 'sample', 3, true), null)
  assert.equal(destination('exp://localhost/--/review/1', 'sample', 0, true), null)
})
