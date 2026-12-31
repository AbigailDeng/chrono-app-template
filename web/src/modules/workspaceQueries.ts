import { infiniteQueryOptions, queryOptions } from '@tanstack/react-query'
import { readOrganizations, readUpdates } from './data.ts'

// All workspace reads are private and scoped. A refresh starts at the first
// page, so the app handles visibility and reconnect once for all observers.
const policy = {
  retry: false,
  networkMode: 'always',
  refetchOnWindowFocus: false,
  refetchOnReconnect: false,
} as const

export const workspaceKey = (namespace: string, subject: string | null) =>
  ['workspace', namespace, subject] as const

export function feedOptions(namespace: string, subject: string | null, orgId = '', request: typeof fetch = fetch) {
  return infiniteQueryOptions({
    ...policy,
    queryKey: [...workspaceKey(namespace, subject), 'feed', orgId] as const,
    enabled: Boolean(subject),
    // Reuse personal summaries briefly between Inbox and Activity. A newly
    // selected organization always requires a fresh access check.
    staleTime: orgId ? 0 : 30_000,
    gcTime: orgId || !subject ? 0 : 30_000,
    initialPageParam: '',
    queryFn: ({ pageParam, signal }) => readUpdates(subject ?? '', orgId, pageParam, signal, request),
    getNextPageParam: page => page.nextCursor,
  })
}

export function organizationOptions(namespace: string, subject: string) {
  return queryOptions({
    ...policy,
    queryKey: [...workspaceKey(namespace, subject), 'organizations'] as const,
    staleTime: 0,
    gcTime: 0,
    queryFn: ({ signal }) => readOrganizations(subject, signal),
  })
}
