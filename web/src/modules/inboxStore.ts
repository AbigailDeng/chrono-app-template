import { createStore } from 'zustand/vanilla'
import { markRead, readReceipts } from './data.ts'
import type { ThreadSummary } from '../discussions.ts'

type InboxPreferences = {
  keys: string[]
  onlyUnread: boolean
  setOnlyUnread: (value: boolean) => void
  mark: (items: ThreadSummary[], read: boolean) => void
}

// One UI store per active identity. Only revision markers survive a reload.
// The query cache owns the threads. Counts are always derived from the loaded rows.
export function createInboxStore(namespace: string, subject: string | null, storage?: Pick<Storage, 'getItem' | 'setItem'>) {
  const key = subject ? 'chrono-app:read:' + JSON.stringify([namespace, subject]) : ''
  let saved = null
  try {
    if (key) saved = (storage ?? sessionStorage).getItem(key)
  } catch { /* Memory works when storage is inaccessible. */ }
  return createStore<InboxPreferences>((set, get) => ({
    keys: readReceipts(saved),
    onlyUnread: false,
    setOnlyUnread: onlyUnread => set({ onlyUnread }),
    mark(items, read) {
      if (!key) return
      const keys = markRead(get().keys, items, read)
      set({ keys })
      try { (storage ?? sessionStorage).setItem(key, JSON.stringify(keys)) } catch { /* Keep in memory. */ }
    },
  }))
}
