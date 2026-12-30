import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { AppState, Platform } from 'react-native'
import { randomUUID } from 'expo-crypto'
import Constants from 'expo-constants'
import type { Action, ReviewState } from './review'
import { qaTarget, startSession, type Session } from './telemetry'

const extra = Constants.expoConfig?.extra
const target = __DEV__ && extra?.appVariant === 'qa'
  ? qaTarget(extra.posthogQA?.token, extra.posthogQA?.region)
  : null

// These are JS milestones. A frame callback cannot tell us when pixels reached the display.
const moduleStarted = performance.now()
function nextFrame(session: Session, metric: 'action_to_frame_ms' | 'resume_to_frame_ms', since: number) {
  requestAnimationFrame(() => {
    if (AppState.currentState === 'active') void session.measure(metric, performance.now() - since)
  })
}

export function useTelemetry(state: ReviewState, dispatch: (action: Action) => void) {
  const active = useRef<Session | null>(null)
  const [enabled, setEnabled] = useState(false)
  const [caught, setCaught] = useState(false)
  // undefined before layout, null once shared. Rotation must not create another sample.
  const firstLayout = useRef<number | null | undefined>(undefined)
  const pending = useRef<{ since: number; session: Session; before: ReviewState } | null>(null)

  function onLayout() {
    if (target && firstLayout.current === undefined) firstLayout.current = performance.now() - moduleStarted
  }

  function toggle() {
    if (active.current) {
      active.current.stop()
      active.current = null
      pending.current = null
      setCaught(false)
      setEnabled(false)
      return
    }
    if (!target) return
    const session = startSession(target, Platform.OS, randomUUID())
    if (!session) return
    active.current = session
    setEnabled(true)
    if (typeof firstLayout.current === 'number') {
      void session.measure('js_to_first_layout_ms', firstLayout.current)
      firstLayout.current = null
    }
  }

  useEffect(() => {
    let previous = AppState.currentState
    const listener = AppState.addEventListener('change', current => {
      if (current === 'active' && previous !== 'active' && active.current) {
        nextFrame(active.current, 'resume_to_frame_ms', performance.now())
      }
      previous = current
    })
    return () => {
      listener.remove()
      active.current?.stop()
      active.current = null
    }
  }, [])

  function onAction(action: Action) {
    if (active.current && (action.type === 'approve' || action.type === 'return' || action.type === 'undo')) {
      pending.current = { session: active.current, since: performance.now(), before: state }
    }
    dispatch(action)
  }

  // Only count committed decisions. Rejected actions and repeated taps must not emit events.
  useLayoutEffect(() => {
    const change = pending.current
    pending.current = null
    if (!change || change.session !== active.current) return
    const { before, since, session } = change
    const decision = state.items[before.index].decision
    if (decision === before.items[before.index].decision) return
    nextFrame(session, 'action_to_frame_ms', since)
    void session.track(decision === 'approved' ? 'native_review_approved'
      : decision === 'returned' ? 'native_review_returned' : 'native_review_undone')
  }, [state])

  function testException() {
    if (!active.current) return
    try {
      throw new Error('Demo preview failed')
    } catch {
      // Never serialize arbitrary error messages or stacks.
      setCaught(true)
      void active.current.track('$exception')
    }
  }

  return { available: !!target, enabled, caught, toggle, onLayout, onAction, testException }
}
