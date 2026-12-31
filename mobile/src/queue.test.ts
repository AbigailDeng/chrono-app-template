import assert from 'node:assert/strict'
import { test } from 'node:test'
import { createReview, review } from './review.ts'
import { queueRows } from './queue.ts'

const initial = createReview([
  { title: '日出', subject: { zh: '湖畔', en: 'Lake' } },
  { title: '穿过风吹过的沙丘', subject: { zh: '沙丘', en: 'Dune walks' }, artwork: 'dunes' },
  { title: '林间' },
])

test('an empty queue never exposes phantom search results', () => {
  assert.deepEqual(queueRows(createReview([]), ''), [])
  assert.deepEqual(queueRows(createReview([]), 'Poster'), [])
})

test('a fourth poster without metadata is searchable, reviewable and wraps to the first', () => {
  const state = createReview([...initial.items, { title: 'Island' }])
  const [match] = queueRows(state, '海报 4')
  assert.deepEqual(match, { index: 3, title: 'Island', subject: '海报 4', artwork: 'lake', status: '待审核' })
  const selected = review(state, { type: 'select', index: match.index })
  const approved = review(review(selected, { type: 'language' }), { type: 'approve' })
  assert.equal(queueRows(approved, 'poster 4')[0].status, 'Approved')
  assert.equal(review(approved, { type: 'next' }).index, 0)
  assert.equal(approved.items[0].decision, null)
})

test('search uses the current language and keeps original indices after filtering', () => {
  const english = review(initial, { type: 'language' })
  const [match] = queueRows(english, '  dUNE  ')
  assert.equal(match.index, 1)
  assert.equal(match.title, '穿过风吹过的沙丘')
  assert.equal(match.artwork, 'dunes')
  const selected = review(english, { type: 'select', index: match.index })
  assert.equal(selected.items[selected.index].title, match.title)
  assert.deepEqual(queueRows(initial, 'no match'), [])
  assert.deepEqual(queueRows(initial, '　 ').map(row => row.index), [0, 1, 2])
})

test('edits, cleared titles and duplicate drafts stay reachable by subject or status', () => {
  const duplicate = review(initial, { type: 'edit', title: initial.items[1].title })
  assert.deepEqual(queueRows(duplicate, '沙丘').map(row => row.index), [0, 1])
  const blank = review(duplicate, { type: 'edit', title: '  ' })
  assert.equal(queueRows(blank, '湖畔')[0].title, '')
  const returned = review(review(blank, { type: 'next' }), { type: 'return' })
  assert.deepEqual(queueRows(returned, '待审核').map(row => row.index), [0, 2])
  assert.deepEqual(queueRows(returned, '已退回').map(row => row.index), [1])
  assert.deepEqual(queueRows(review(returned, { type: 'undo' }), '已退回'), [])
})
