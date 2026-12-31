import { observeRequests } from './data/api'
import { useCallback, useEffect, useReducer, useRef, useState } from 'react'
import { resolveRoute } from './locale'
import { requestSession, updateBrowserAccount } from './account'
import type { BrowserSession } from './account'
import { checkManagementAccess } from './permissions'

export function useBrowserAccount(checkPermissions: boolean) {
  const [{ session, displayIdentity, lastConfirmedSubject }, updateAccount] = useReducer(updateBrowserAccount, { session: null })
  const [checkingSession, setCheckingSession] = useState(false)
  const [adminSession, setAdminSession] = useState<BrowserSession | null>(null)
  const [error, setError] = useState('')
  const [leaving, setLeaving] = useState(false)
  const current = useRef<AbortController | null>(null)
  const logoutPending = useRef(false)
  const channel = useRef<BroadcastChannel | null>(null)
  const pending = useRef<Promise<void> | null>(null)
  const nextChallengeAt = useRef(0)
  const check = useCallback(async () => {
    if (logoutPending.current) return
    const request = new AbortController()
    current.current = request
    setError('')
    setCheckingSession(true)
    try {
      const next = await requestSession('session', request.signal)
      if (!request.signal.aborted) {
        updateAccount(next)
        setError('')
      }
    } catch {
      if (!request.signal.aborted) { updateAccount('unavailable'); setError('sessionError') }
    } finally {
      if (!request.signal.aborted) setCheckingSession(false)
    }
  }, [])

  // Only share an in-flight check. A tab reporting a changed identity always
  // invalidates the old read, even if it has not returned yet.
  const refresh = useCallback((reason: 'refresh' | 'identity' | 'challenge' = 'refresh') => {
    if (logoutPending.current) return Promise.resolve()
    if (reason !== 'identity' && pending.current && !current.current?.signal.aborted) return pending.current
    current.current?.abort()
    if (reason !== 'challenge') nextChallengeAt.current = 0
    const task = check().finally(() => {
      if (pending.current === task) pending.current = null
    })
    pending.current = task
    return task
  }, [check])

  useEffect(() => observeRequests(({ area, status }) => {
    // A resource may require a stronger grant than the session. Revalidate
    // at most once in 30 seconds to avoid loops while allowing later expiry.
    if (status !== 401 || !session?.user || logoutPending.current || performance.now() < nextChallengeAt.current) return
    if (area === 'permissions' || area === 'discussions' || area === 'reports') {
      nextChallengeAt.current = performance.now() + 30_000
      void refresh('challenge')
    }
  }), [refresh, session])

  const refreshSession = useCallback(() => refresh(), [refresh])
  const accessSession = checkPermissions && !checkingSession && !leaving && !error ? session : null
  useEffect(() => {
    setAdminSession(null)
    if (!accessSession?.user) return
    const request = new AbortController()
    void checkManagementAccess(accessSession.user.subject, request.signal).then(allowed => {
      if (allowed && !request.signal.aborted) setAdminSession(accessSession)
    })
    return () => request.abort()
  }, [accessSession])

  useEffect(() => {
    void refresh()
    try { channel.current = new BroadcastChannel('chrono-app:account') } catch { /* Focus also rechecks the session. */ }
    if (channel.current) {
      channel.current.onmessage = () => {
        updateAccount('changed')
        void refresh('identity')
      }
      // OAuth returns to a new document. Other open tabs may hold the previous account.
      if (resolveRoute(new URL(location.href), null).page === 'account') channel.current.postMessage('refresh')
    }
    const online = () => { void refresh() }
    const visible = () => { if (document.visibilityState === 'visible') void refresh() }
    const restored = (event: PageTransitionEvent) => { if (event.persisted) void refresh() }
    document.addEventListener('visibilitychange', visible)
    window.addEventListener('pageshow', restored)
    window.addEventListener('online', online)
    return () => {
      current.current?.abort()
      channel.current?.close()
      channel.current = null
      document.removeEventListener('visibilitychange', visible)
      window.removeEventListener('pageshow', restored)
      window.removeEventListener('online', online)
    }
  }, [refresh])

  async function logout(expectedSubject: string, signal?: AbortSignal) {
    if (logoutPending.current) throw new Error('Sign-out is already in progress.')
    logoutPending.current = true
    setLeaving(true)
    current.current?.abort()
    try {
      const next = await requestSession('logout', signal, fetch, expectedSubject)
      updateAccount(next)
      setError('')
      try { channel.current?.postMessage('refresh') } catch { /* Other tabs also recheck on return. */ }
      return next
    } catch (cause) {
      updateAccount('changed')
      setError('logoutError')
      throw cause
    } finally {
      logoutPending.current = false
      setCheckingSession(false)
      setLeaving(false)
    }
  }

  const canManagePermissions = accessSession !== null && adminSession === accessSession
  const notice = error === 'sessionError' && displayIdentity ? 'lastSessionError' : error
  return { session, displayIdentity, lastConfirmedSubject, error: notice, canManagePermissions, refresh: refreshSession, logout, leaving }
}

export type BrowserAccount = ReturnType<typeof useBrowserAccount>
