import { messages } from './messages.ts'
import type { ReviewState } from './review.ts'

// Keep the original index even when the query hides the first few posters.
export function queueRows(state: ReviewState, query: string) {
  const t = messages[state.locale]
  const term = query.trim().toLowerCase()
  return state.items.map((item, index) => ({
    index,
    subject: item.subject[state.locale],
    artwork: item.artwork,
    title: item.title.trim(),
    status: t[item.decision ?? 'waiting'],
  })).filter(row =>
    [row.subject, row.title, row.status].some(value => value.toLowerCase().includes(term))
  )
}
