import assert from 'node:assert/strict'
import { test } from 'node:test'
import { initial, review } from './review.ts'
import { queueRows } from './queue.ts'

test('search uses the current language and keeps original indices after filtering', () => {
  const english = review(initial, { type: 'language' })
  const [match] = queueRows(english, '  dUNE  ')
  assert.equal(match.index, 1)
  assert.equal(match.title, '穿过风吹过的沙丘')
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
