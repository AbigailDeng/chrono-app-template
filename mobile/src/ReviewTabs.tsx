import { useEffect, useState, type ReactNode } from 'react'
import { BackHandler, Keyboard, Linking, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native'
import { SafeAreaView } from 'react-native-safe-area-context'
import Constants from 'expo-constants'
import { isRunningInExpoGo } from 'expo'
import { ArrowLeft, ChevronRight, ClipboardCheck, History, Languages } from 'lucide-react-native'
import { Artwork } from './Artwork'
import { Button, colors } from './Controls'
import { messages } from './messages'
import type { Action, ReviewState } from './review'
import { destination, type Destination } from './routes'

type Props = {
  state: ReviewState
  dispatch: (action: Action) => void
  settingsOpen: boolean
  children: ReactNode
}

export default function ReviewTabs({ state, dispatch, settingsOpen, children }: Props) {
  const [screen, setScreen] = useState<Destination['screen']>('review')
  const zh = state.locale === 'zh'
  const t = messages[state.locale]
  const history = zh ? '审核记录' : 'Review history'
  const completed = state.items.map((item, index) => ({ ...item, index })).filter(item => item.decision)

  function open(target: Destination) {
    Keyboard.dismiss()
    if (target.screen === 'review' && target.index !== undefined) dispatch({ type: 'select', index: target.index })
    setScreen(target.screen)
  }

  // Use the current dispatch for new intents, without re-reading the initial URL after every edit.
  const [initialURL, setInitialURL] = useState<string | null>(null)
  useEffect(() => {
    let live = true
    const listener = Linking.addEventListener('url', ({ url }) => {
      live = false
      setInitialURL(url)
    })
    Linking.getInitialURL().then(url => { if (live) setInitialURL(url) }).catch(() => {})
    return () => { live = false; listener.remove() }
  }, [])
  useEffect(() => {
    if (!initialURL) return
    const scheme = Constants.expoConfig?.scheme
    const target = destination(initialURL, typeof scheme === 'string' ? scheme : '', state.items.length, isRunningInExpoGo())
    setInitialURL(null)
    // Ignore external navigation behind the modal, even when a link points to another item.
    if (target && !settingsOpen) open(target)
  }, [initialURL, settingsOpen])

  useEffect(() => {
    if (screen !== 'history') return
    const back = BackHandler.addEventListener('hardwareBackPress', () => {
      setScreen('review')
      return true
    })
    return () => back.remove()
  }, [screen])

  const goBack = () => open({ screen: 'review' })
  return (
    <View style={styles.root}>
      {screen === 'review' ? children : (
        <SafeAreaView style={styles.root} edges={['top', 'left', 'right']} onAccessibilityEscape={goBack}>
          <ScrollView contentContainerStyle={styles.list}>
            <View style={styles.row}>
              <Button testID="history-back" icon={ArrowLeft} label={zh ? '返回' : 'Back'} variant="link" onPress={goBack} />
              <Button testID="history-language" icon={Languages} label={t.language} variant="link"
                onPress={() => dispatch({ type: 'language' })} />
            </View>
            <Text accessibilityRole="header" style={styles.title}>{history}</Text>
            <Text style={styles.sub}>{t.project}  ·  {completed.length} / {state.items.length}</Text>
            {!completed.length && (
              <View style={styles.empty}>
                <History size={40} color={colors.accent} />
                <Text style={styles.headline}>{zh ? '还没有审核记录' : 'No reviews yet'}</Text>
                <Text style={styles.sub}>{zh ? '通过或退回的海报会显示在这里。' : 'Approved and returned posters will appear here.'}</Text>
                <Button testID="start-review" icon={ClipboardCheck} label={zh ? '去审核' : 'Start reviewing'} onPress={goBack} />
              </View>
            )}
            {completed.map(({ index, title, subject, artwork, decision }) => (
              <Pressable key={index} testID={`decision-${index + 1}`} accessibilityRole="button"
                onPress={() => open({ screen: 'review', index })}
                style={({ pressed }) => [styles.item, pressed && styles.selected]}>
                <View style={styles.poster}><Artwork scene={artwork} thumbnail /></View>
                <View style={styles.labels}>
                  <Text style={styles.headline} numberOfLines={2}>{title}</Text>
                  <Text style={{ color: decision === 'approved' ? colors.accent : colors.error }}>
                    {subject[state.locale]} · {decision && t[decision]}
                  </Text>
                </View>
                <ChevronRight size={18} color={colors.muted} />
              </Pressable>
            ))}
          </ScrollView>
        </SafeAreaView>
      )}
      <SafeAreaView edges={['bottom', 'left', 'right']} style={styles.tabs}>
        {(['review', 'history'] as const).map(key => {
          const active = key === screen
          const Icon = key === 'review' ? ClipboardCheck : History
          const color = active ? colors.accent : colors.muted
          return (
            <Pressable key={key} testID={`tab-${key}`} accessibilityRole="tab" accessibilityState={{ selected: active }}
              style={styles.tab} onPress={() => open({ screen: key })}>
              <View style={[styles.pill, active && styles.selected]}>
                <Icon size={19} color={color} />
                <Text style={[styles.label, { color }]}>{key === 'review' ? (zh ? '审核' : 'Review') : (zh ? '记录' : 'History')}</Text>
              </View>
            </Pressable>
          )
        })}
      </SafeAreaView>
    </View>
  )
}

const styles = StyleSheet.create({
  root: { flex: 1, backgroundColor: colors.paper },
  tabs: { flexDirection: 'row', borderTopWidth: StyleSheet.hairlineWidth, borderTopColor: colors.border, backgroundColor: 'white' },
  tab: { flex: 1, minHeight: 54, justifyContent: 'center', alignItems: 'center' },
  pill: { paddingHorizontal: 18, paddingVertical: 8, flexDirection: 'row', alignItems: 'center', gap: 7, borderRadius: 24 },
  label: { fontSize: 15, fontWeight: '600', flexShrink: 1 },
  selected: { backgroundColor: '#DFEEE6' },
  list: { padding: 20, paddingTop: 6, gap: 14, width: '100%', maxWidth: 600, alignSelf: 'center' },
  row: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  title: { color: colors.ink, fontSize: 30, fontWeight: '800' },
  sub: { color: colors.muted, fontSize: 15, lineHeight: 22 },
  empty: { marginTop: 28, padding: 26, gap: 16, borderRadius: 22, backgroundColor: 'white' },
  item: { flexDirection: 'row', alignItems: 'center', gap: 12, padding: 14, borderRadius: 20, backgroundColor: 'white' },
  poster: { width: 72, height: 68, borderRadius: 13, overflow: 'hidden' },
  labels: { flex: 1, gap: 7 },
  headline: { fontWeight: '700', fontSize: 18, color: colors.ink },
})
