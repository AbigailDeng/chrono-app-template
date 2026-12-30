type Item = { title: string; decision: 'approved' | 'returned' | null }
export type ReviewState = { locale: 'zh' | 'en'; index: number; items: Item[] }
export type Action =
  | { type: 'language' | 'approve' | 'return' | 'undo' | 'next' }
  | { type: 'select'; index: number }
  | { type: 'edit'; title: string }

export const initial: ReviewState = {
  locale: 'zh',
  index: 0,
  items: ['去湖边，等一场日出', '穿过风吹过的沙丘', '在林间，放慢脚步']
    .map(title => ({ title, decision: null })),
}

export function review(state: ReviewState, action: Action): ReviewState {
  const { items, index, locale } = state
  const item = items[index]
  function replace(update: Partial<Item>) {
    return { ...state, items: items.map((prev, i) => i === index ? { ...prev, ...update } : prev) }
  }

  switch (action.type) {
    case 'language':
      return { ...state, locale: locale === 'zh' ? 'en' : 'zh' }
    case 'select':
      return items[action.index] ? { ...state, index: action.index } : state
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
