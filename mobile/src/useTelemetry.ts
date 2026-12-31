import { useLayoutEffect, useRef, useState } from 'react'
import { AppState, Platform } from 'react-native'
import { randomUUID } from 'expo-crypto'
import Constants from 'expo-constants'
import { canPost } from './http'
import type { Action, ReviewState } from './review'
import { qaTarget, startSession, type Session } from './telemetry'

const extra = Constants.expoConfig?.extra
const target = __DEV__ && canPost && extra?.appVariant === 'qa'
  ? qaTarget(extra.posthogQA?.token, extra.posthogQA?.region)
  : null

// These are JS milestones. A frame callback cannot tell us when pixels reached the display.
const moduleStarted = performance.now()

export function useTelemetry(state: ReviewState, dispatch: (action: Action) => void) {
  // Each button belongs to one consent snapshot, including when sharing is off.
  const [consent, setConsent] = useState<{ session: Session | null }>({ session: null })
  const active = useRef(consent)
  const [caught, setCaught] = useState(false)
  const foreground = useRef(0)
  // undefined before layout, null once shared. Rotation must not create another sample.
  const firstLayout = useRef<number | null | undefined>(undefined)
  const pending = useRef<{ since: number; session: Session; before: ReviewState } | null>(null)

  function onLayout() {
    if (target && firstLayout.current === undefined) firstLayout.current = performance.now() - moduleStarted
  }

  function nextFrame(session: Session, metric: 'action_to_frame_ms' | 'resume_to_frame_ms', since: number) {
    const period = foreground.current
    requestAnimationFrame(() => {
      if (period !== foreground.current || session !== active.current.session || AppState.currentState !== 'active') return
      void session.measure(metric, performance.now() - since)
    })
  }

  function startSharing() {
    if (!target || consent.session || consent !== active.current) return
    const session = startSession(target, Platform.OS, randomUUID())
    if (!session) return
    active.current = { session }
    setConsent(active.current)
    if (typeof firstLayout.current === 'number') {
      void session.measure('js_to_first_layout_ms', firstLayout.current)
      firstLayout.current = null
    }
  }

  function invalidate() {
    const { session } = active.current
    active.current = { session: null }
    pending.current = null
    session?.stop()
  }

  function stopSharing() {
    if (!consent.session || consent !== active.current) return
    invalidate()
    setConsent(active.current)
    setCaught(false)
  }

  useLayoutEffect(() => {
    // Fast Refresh can preserve state while running cleanup and setup again.
    setConsent(active.current)
    setCaught(false)
    let previous = AppState.currentState
    const listener = AppState.addEventListener('change', current => {
      if (current !== 'active') {
        foreground.current++
        pending.current = null
      } else if (previous !== 'active' && active.current.session) {
        nextFrame(active.current.session, 'resume_to_frame_ms', performance.now())
      }
      previous = current
    })
    return () => {
      listener.remove()
      invalidate()
    }
  }, [])

  function onAction(action: Action) {
    if (consent === active.current && consent.session &&
        (action.type === 'approve' || action.type === 'return' || action.type === 'undo')) {
      pending.current = { session: consent.session, since: performance.now(), before: state }
    }
    dispatch(action)
  }

  // Only count committed decisions. Rejected actions and repeated taps must not emit events.
  useLayoutEffect(() => {
    const change = pending.current
    pending.current = null
    if (!change || change.session !== active.current.session) return
    const { before, since, session } = change
    const current = state.items[before.index]
    const previous = before.items[before.index]
    if (!current || !previous || current.decision === previous.decision) return
    const decision = current.decision
    nextFrame(session, 'action_to_frame_ms', since)
    void session.track(decision === 'approved' ? 'native_review_approved'
      : decision === 'returned' ? 'native_review_returned' : 'native_review_undone')
  }, [state])

  function testException() {
    if (!consent.session || consent !== active.current) return
    try {
      throw new Error('Demo preview failed')
    } catch {
      // Never serialize arbitrary error messages or stacks.
      setCaught(true)
      void consent.session.track('$exception')
    }
  }

  return { available: !!target, enabled: !!consent.session, caught, startSharing, stopSharing, onLayout, onAction, testException }
}
