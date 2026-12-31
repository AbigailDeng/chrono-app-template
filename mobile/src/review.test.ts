import assert from 'node:assert/strict'
import { test } from 'node:test'
import { createReview, review, type Action } from './review.ts'
import { messages } from './messages.ts'

// Tests must keep working after a project replaces the example posters.
const initial = createReview([{ title: 'Lake' }, { title: 'Dune' }, { title: 'Forest' }])
const run = (...steps: Action[]) => steps.reduce(review, initial)

test('empty queues keep language switching available and ignore every poster action', () => {
  const empty = createReview([])
  const actions: Action[] = [
    { type: 'select', index: 0 }, { type: 'edit', title: 'Lost' }, { type: 'next' },
    { type: 'approve' }, { type: 'return' }, { type: 'undo' },
  ]
  for (const action of actions) assert.equal(review(empty, action), empty)
  assert.equal(review(empty, { type: 'language' }).locale, 'en')
})

test('one poster keeps its own artwork and has no next item, even after approval', () => {
  const state = createReview([{ title: 'Trail', artwork: 'forest', subject: { zh: '山路', en: '  ' } }])
  assert.equal(state.items[0].artwork, 'forest')
  assert.deepEqual(state.items[0].subject, { zh: '山路', en: 'Poster 1' })
  assert.equal(review(state, { type: 'next' }), state)
  const done = review(state, { type: 'approve' })
  assert.equal(done.items[0].decision, 'approved')
  assert.equal(review(done, { type: 'next' }), done)
  assert.deepEqual(review(done, { type: 'undo' }), state)
})

test('invalid selection and stale indices never edit another poster', () => {
  for (const index of [-1, 0.5, 3, NaN, Infinity]) {
    assert.equal(review(initial, { type: 'select', index }), initial)
    const stale = { ...initial, index }
    assert.equal(review(stale, { type: 'edit', title: 'Lost' }), stale)
    assert.equal(review(stale, { type: 'approve' }), stale)
    assert.equal(review(stale, { type: 'next' }), stale)
    assert.deepEqual(review(stale, { type: 'select', index: 0 }), initial)
  }
})

test('language switches labels, keeping edited copy and review state', () => {
  const state = run({ type: 'edit', title: 'Sunrise' }, { type: 'approve' }, { type: 'language' })
  assert.equal(state.locale, 'en')
  assert.deepEqual(state.items[0], { ...initial.items[0], title: 'Sunrise', decision: 'approved' })
  assert.deepEqual(Object.keys(messages.zh).sort(), Object.keys(messages.en).sort())
  assert.equal(review(state, { type: 'language' }).locale, 'zh')
})

test('empty titles block both decisions, even when a tap bypasses the disabled button', () => {
  for (const title of ['', '  ', '　\t']) {
    const state = run({ type: 'edit', title })
    assert.equal(review(state, { type: 'approve' }), state)
    assert.equal(review(state, { type: 'return' }), state)
  }
})

test('a decision locks edits and repeated taps until undo', () => {
  for (const type of ['approve', 'return'] as const) {
    const locked = run({ type })
    assert.equal(locked.items[0].decision, type === 'approve' ? 'approved' : 'returned')
    assert.equal(review(locked, { type: 'edit', title: 'Changed' }), locked)
    assert.equal(review(locked, { type: 'approve' }), locked)
    assert.equal(review(locked, { type: 'return' }), locked)
    assert.deepEqual(review(locked, { type: 'undo' }), initial)
  }
})

test('next wraps, skips completed items and stops at the end of the queue', () => {
  const last = run({ type: 'select', index: 1 }, { type: 'return' }, { type: 'next' })
  assert.equal(last.index, 2)
  const first = review(review(last, { type: 'approve' }), { type: 'next' })
  assert.equal(first.index, 0)
  const done = review(first, { type: 'approve' })
  assert.equal(review(done, { type: 'next' }), done)
  assert.equal(review(done, { type: 'select', index: -1 }), done)
  assert.equal(review(done, { type: 'select', index: 1 }).items[1].decision, 'returned')
})
