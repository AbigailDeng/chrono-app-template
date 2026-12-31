import { useEffect, useMemo } from 'react'
import { useInfiniteQuery, useQueryClient } from '@tanstack/react-query'
import { useStore } from 'zustand'
import { appendPage, discussionsChanged, errorKey } from '../discussions'
import { revision } from './data'
import { createInboxStore } from './inboxStore'
import { feedOptions, workspaceKey } from './workspaceQueries'
import type { ThreadSummary } from '../discussions'

// Register once in the shell. Multiple observers of the same feed share a
// single reset, including when a write races with an older in-flight read.
export function useWorkspaceSync(namespace: string, subject: string | null) {
  const client = useQueryClient()
  useEffect(() => {
    if (!subject) return
    const queryKey = workspaceKey(namespace, subject)
    const changed = () => { void client.resetQueries({ queryKey: [...queryKey, 'feed'] }) }
    const refresh = () => { void client.resetQueries({ queryKey }) }
    const visible = () => { if (document.visibilityState === 'visible') refresh() }
    window.addEventListener(discussionsChanged, changed)
    window.addEventListener('online', refresh)
    document.addEventListener('visibilitychange', visible)
    return () => {
      window.removeEventListener(discussionsChanged, changed)
      window.removeEventListener('online', refresh)
      document.removeEventListener('visibilitychange', visible)
      client.removeQueries({ queryKey })
    }
  }, [client, namespace, subject])
}

export function useUpdates(subject: string | null, namespace: string, orgId = '') {
  const client = useQueryClient()
  const options = feedOptions(namespace, subject, orgId)
  const query = useInfiniteQuery(options)
  // Never display an older page after a permission failure, even if the
  // rejection came from loading a later page.
  const visible = !query.isError && (!query.isFetching || query.isFetchingNextPage)
  const rows = useMemo(() => visible && query.data
    ? appendPage([], query.data.pages.flatMap(page => page.threads)) : [], [visible, query.data])
  const reload = () => { void client.resetQueries({ queryKey: options.queryKey, exact: true }) }
  const more = query.hasNextPage && !query.isFetching && !query.isError
    ? () => { void query.fetchNextPage({ cancelRefetch: false }) } : undefined
  return { rows, busy: query.isFetching, error: query.isError ? errorKey(query.error) : '', reload, more }
}

export type Updates = ReturnType<typeof useUpdates>

export function useInbox(subject: string | null, namespace: string) {
  const feed = useUpdates(subject, namespace)
  const preferences = useMemo(() => createInboxStore(namespace, subject), [namespace, subject])
  const keys = useStore(preferences, state => state.keys)
  const isUnread = (item: ThreadSummary) => !keys.includes(revision(item))
  const rows = feed.rows.filter(item => item.commentCount > 0)
    .sort((a, b) => Date.parse(b.lastReplyAt ?? b.updatedAt) - Date.parse(a.lastReplyAt ?? a.updatedAt))
    .slice(0, 200)
  return { ...feed, preferences, rows, more: rows.length < 200 ? feed.more : undefined,
    count: rows.filter(isUnread).length, isUnread }
}

export type Inbox = ReturnType<typeof useInbox>
