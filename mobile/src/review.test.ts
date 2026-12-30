import assert from 'node:assert/strict'
import { test } from 'node:test'
import { initial, review, type Action } from './review.ts'
import { messages } from './messages.ts'

const run = (...steps: Action[]) => steps.reduce(review, initial)

test('language switches labels, keeping edited copy and review state', () => {
  const state = run({ type: 'edit', title: 'Sunrise' }, { type: 'approve' }, { type: 'language' })
  assert.equal(state.locale, 'en')
  assert.deepEqual(state.items[0], { title: 'Sunrise', decision: 'approved' })
  assert.deepEqual(Object.keys(messages.zh).sort(), Object.keys(messages.en).sort())
  assert.equal(messages.en.subjects.length, initial.items.length)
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
