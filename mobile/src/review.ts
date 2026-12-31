import { messages } from './messages.ts'
import { posters, type Poster } from './posters.ts'

type Item = {
  title: string
  subject: { zh: string; en: string }
  artwork: NonNullable<Poster['artwork']>
  decision: 'approved' | 'returned' | null
}
export type ReviewState = { locale: 'zh' | 'en'; index: number; items: Item[] }
export type Action =
  | { type: 'language' | 'approve' | 'return' | 'undo' | 'next' }
  | { type: 'select'; index: number }
  | { type: 'edit'; title: string }

export function createReview(source: readonly Poster[]): ReviewState {
  return {
    locale: 'zh',
    index: 0,
    items: source.map(({ title, subject, artwork }, index) => ({
      title,
      subject: {
        zh: subject?.zh?.trim() || `${messages.zh.poster} ${index + 1}`,
        en: subject?.en?.trim() || `${messages.en.poster} ${index + 1}`,
      },
      artwork: artwork === 'forest' || artwork === 'dunes' ? artwork : 'lake',
      decision: null,
    })),
  }
}

export const initial = createReview(posters)

export function review(state: ReviewState, action: Action): ReviewState {
  const { items, index, locale } = state
  if (action.type === 'language') return { ...state, locale: locale === 'zh' ? 'en' : 'zh' }
  if (action.type === 'select') {
    return Number.isInteger(action.index) && items[action.index] ? { ...state, index: action.index } : state
  }
  const item = items[index]
  if (!item) return state
  function replace(update: Partial<Item>) {
    return { ...state, items: items.map((prev, i) => i === index ? { ...prev, ...update } : prev) }
  }

  switch (action.type) {
    case 'next':
      for (let offset = 1; offset < items.length; offset++) {
        const next = (index + offset) % items.length
        if (!items[next].decision) return { ...state, index: next }
      }
      return state
    case 'edit':
      return item.decision ? state : replace({ title: action.title })
    case 'undo':
      return item.decision ? replace({ decision: null }) : state
    case 'approve':
    case 'return':
      if (item.decision || !item.title.trim()) return state
      return replace({ decision: action.type === 'approve' ? 'approved' : 'returned' })
  }
}
