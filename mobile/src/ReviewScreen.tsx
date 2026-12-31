import { useCallback, useEffect, useRef } from 'react'
import { Keyboard, KeyboardAvoidingView, Pressable, ScrollView, StyleSheet, Text, View, useWindowDimensions } from 'react-native'
import { SafeAreaView, useSafeAreaInsets } from 'react-native-safe-area-context'
import { ArrowRight, Check, Languages, MountainSnow, RotateCcw, Settings, Undo2 } from 'lucide-react-native'
import app from '../app.json'
import ReviewTabs from './ReviewTabs'
import { Artwork } from './Artwork'
import { Button, colors, TextField } from './Controls'
import { messages } from './messages'
import type { Action, ReviewState } from './review'

type Props = {
  state: ReviewState
  dispatch: (action: Action) => void
  settingsOpen: boolean
  onSettings: () => void
}

const tones = { waiting: '#87510B', approved: colors.accent, returned: colors.error }
const thumbnailWidth = 52
const thumbnailGap = 4

export default function ReviewScreen(props: Props) {
  return (
    <ReviewTabs settingsOpen={props.settingsOpen} state={props.state} dispatch={props.dispatch}>
      <Editor {...props} />
    </ReviewTabs>
  )
}

function Editor({ state, dispatch, onSettings }: Props) {
  const scroll = useRef<ScrollView>(null)
  const thumbnails = useRef<ScrollView>(null)
  const bodyTop = useRef(0)
  const { width, height, fontScale } = useWindowDimensions()
  const insets = useSafeAreaInsets()
  const available = width - insets.left - insets.right - 40
  const columns = available >= 580 && fontScale < 1.45
  const editorWidth = columns ? (Math.min(available, 1040) - 24) / 2 : available
  const compact = height < 760 || width < 360
  const { locale, items, index } = state
  const t = messages[locale]
  const current = items[index]
  const status = current?.decision ?? 'waiting'
  const invalid = !current?.title.trim()
  const count = items.filter(item => item.decision).length
  const progress = `${t.progress} ${count} / ${items.length}`
  const stackActions = editorWidth / fontScale < (locale === 'zh' ? 245 : 320)
  const hasNext = items.some((item, i) => i !== index && !item.decision)
  const editingTitle = useRef(false)
  const revealEditor = useCallback(() => {
    if (!editingTitle.current || !Keyboard.isVisible()) return
    // In two columns the taller poster determines the end, not the editor.
    if (columns) scroll.current?.scrollTo({ y: bodyTop.current, animated: false })
    else scroll.current?.scrollToEnd({ animated: false })
  }, [columns])
  useEffect(() => {
    const listener = Keyboard.addListener('keyboardDidShow', revealEditor)
    return () => listener.remove()
  }, [revealEditor])
  useEffect(() => {
    if (items.length > 3 && items[index]) {
      thumbnails.current?.scrollTo({ x: Math.max(0, index - 1) * (thumbnailWidth + thumbnailGap), animated: false })
    }
  }, [index, items.length])
  const next = () => {
    Keyboard.dismiss()
    dispatch({ type: 'next' })
  }
  function act(type: 'return' | 'approve' | 'undo') {
    Keyboard.dismiss()
    dispatch({ type })
  }

  return (
    <KeyboardAvoidingView style={styles.screen} behavior="padding">
      <SafeAreaView edges={['top', 'left', 'right']} style={styles.screen}>
        <ScrollView
          ref={scroll}
          onLayout={revealEditor}
          onContentSizeChange={revealEditor}
          keyboardShouldPersistTaps="handled"
          keyboardDismissMode="on-drag"
          contentContainerStyle={[styles.content, { maxWidth: columns ? 1080 : 550, gap: compact ? 10 : 18 }]}
        >
          <View style={styles.bar}>
            <View style={styles.brand}>
              <View style={styles.mark}><MountainSnow size={22} color="white" /></View>
              <Text style={styles.wordmark} numberOfLines={1} maxFontSizeMultiplier={1.2}>{app.expo.name}</Text>
            </View>
            <Button testID="language" label={t.language} icon={Languages} variant="link" onPress={() => dispatch({ type: 'language' })} />
            <Button testID="settings" label={t.settings} icon={Settings} variant="icon" onPress={onSettings} />
          </View>
          <View style={styles.heading}>
            <View style={styles.intro}>
              <Text style={styles.project}>{t.project}</Text>
              <Text accessibilityRole="header" style={[styles.title, locale === 'en' && styles.englishTitle]}>{t.title}</Text>
            </View>
            {!!items.length && <View
              testID="progress"
              accessible
              accessibilityRole="progressbar"
              accessibilityLabel={t.progress}
              accessibilityValue={{ min: 0, max: items.length, now: count, text: `${count} / ${items.length}` }}
              style={styles.progress}
            >
              <Text style={styles.counter}>{progress}</Text>
              <View style={styles.track}>
                <View style={[styles.fill, { width: `${100 * count / items.length}%` }]} />
              </View>
            </View>}
          </View>

          {!current ? (
            <View style={styles.empty}>
              <MountainSnow size={42} color={colors.accent} />
              <Text testID="review-empty" style={styles.emptyLabel}>
                {items.length ? t.missingPoster : t.emptyQueue}
              </Text>
              {!!items.length && <Button testID="review-first" icon={ArrowRight} label={t.firstPoster}
                onPress={() => dispatch({ type: 'select', index: 0 })} />}
            </View>
          ) : <View
            style={[styles.body, columns && styles.columns]}
            onLayout={event => {
              bodyTop.current = event.nativeEvent.layout.y
              revealEditor()
            }}
          >
            <View style={[styles.preview, columns && styles.column]}>
              <View style={[styles.poster, { aspectRatio: compact ? 1.6 : 1.32 }]}>
                <View style={StyleSheet.absoluteFill} pointerEvents="none"><Artwork scene={current.artwork} /></View>
                <View style={styles.badge}>
                  <View style={[styles.dot, { backgroundColor: tones[status] }]} />
                  <Text accessibilityLiveRegion="polite" style={[styles.status, { color: tones[status] }]}>{t[status]}</Text>
                </View>
                <View style={styles.caption}>
                  <Text style={styles.subject} numberOfLines={1} maxFontSizeMultiplier={1.25}>
                    {String(index + 1).padStart(2, '0')}   /   {current.subject[locale]}
                  </Text>
                  <Text style={styles.headline} maxFontSizeMultiplier={1.35} numberOfLines={2} adjustsFontSizeToFit minimumFontScale={0.7}>
                    {current.title.trim() || t.headline}
                  </Text>
                </View>
              </View>
              <View style={styles.queue}>
                <ScrollView horizontal ref={thumbnails} style={styles.strip}
                  keyboardShouldPersistTaps="handled" contentContainerStyle={styles.thumbnails}>
                  {items.map((item, i) => {
                    const selected = index === i
                    return (
                      <Pressable
                        key={i}
                        testID={`poster-${i + 1}`}
                        accessibilityRole="button"
                        accessibilityLabel={`${item.subject[locale]}, ${t[item.decision ?? 'waiting']}`}
                        accessibilityState={{ selected }}
                        onPress={() => {
                          Keyboard.dismiss()
                          dispatch({ type: 'select', index: i })
                        }}
                        style={[styles.choice, selected && styles.selected]}
                      >
                        <View style={styles.thumbnail}><Artwork scene={item.artwork} thumbnail /></View>
                        {item.decision && (
                          <View style={[styles.result, { backgroundColor: tones[item.decision] }]}>
                            {item.decision === 'approved' ? <Check size={12} color="white" /> : <Undo2 size={12} color="white" />}
                          </View>
                        )}
                      </Pressable>
                    )
                  })}
                </ScrollView>
                {count === items.length
                  ? <Text accessibilityLiveRegion="polite" style={styles.complete}>{t.complete}</Text>
                  : <Button testID="next" variant="link" label={t.next} icon={ArrowRight} disabled={!hasNext} onPress={next} />}
              </View>
            </View>

            <View style={[styles.editor, columns && { width: editorWidth }, columns && compact && { gap: 8 }]}>
              <TextField
                testID="headline" label={t.headline} locked={!!current.decision}
                onFocusChange={focused => { editingTitle.current = focused }}
                compact={columns && compact}
                value={current.title} error={invalid ? t.empty : undefined}
                onChangeText={title => dispatch({ type: 'edit', title })}
              />
              {current.decision
                ? <Button testID="undo" variant="secondary" icon={RotateCcw} label={t.undo} onPress={() => act('undo')} />
                : <View style={[styles.actions, stackActions && styles.stacked]}>
                    <View style={styles.action}>
                      <Button testID="return" variant="secondary" label={t.return} icon={Undo2} disabled={invalid} onPress={() => act('return')} />
                    </View>
                    <View style={styles.action}>
                      <Button testID="approve" label={t.approve} icon={Check} disabled={invalid} onPress={() => act('approve')} />
                    </View>
                  </View>}
              <Text style={styles.notice}>{t.privacy}</Text>
            </View>
          </View>}
        </ScrollView>
      </SafeAreaView>
    </KeyboardAvoidingView>
  )
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: colors.paper },
  content: { alignSelf: 'center', width: '100%', paddingHorizontal: 20, paddingTop: 6, paddingBottom: 18 },
  bar: { flexDirection: 'row', alignItems: 'center', gap: 10, marginRight: -12 },
  brand: { flexDirection: 'row', alignItems: 'center', flexShrink: 1, gap: 8, marginRight: 'auto' },
  mark: { width: 34, height: 34, backgroundColor: colors.accent, borderRadius: 11, alignItems: 'center', justifyContent: 'center' },
  wordmark: { flexShrink: 1, fontSize: 20, letterSpacing: -0.7, fontWeight: '800', color: colors.ink },
  heading: { flexDirection: 'row', alignItems: 'flex-end', justifyContent: 'space-between', flexWrap: 'wrap', gap: 10 },
  intro: { gap: 3 },
  project: { color: colors.accent, fontSize: 14, fontWeight: '600' },
  title: { fontWeight: '800', fontSize: 30, letterSpacing: -0.6, color: colors.ink },
  englishTitle: { fontSize: 27 },
  progress: { gap: 8, minWidth: 90, paddingBottom: 5 },
  counter: { color: colors.muted, fontWeight: '600', fontSize: 13, fontVariant: ['tabular-nums'] },
  track: { height: 5, borderRadius: 3, backgroundColor: '#DAE2DA' },
  fill: { height: 5, borderRadius: 3, backgroundColor: colors.accent },
  empty: { alignItems: 'center', padding: 32, gap: 16, borderRadius: 20, backgroundColor: 'white' },
  emptyLabel: { color: colors.ink, fontWeight: '600', fontSize: 18, textAlign: 'center' },
  body: { gap: 18 },
  columns: { flexDirection: 'row', gap: 24 },
  column: { flex: 1 },
  preview: { gap: 10 },
  poster: { width: '100%', overflow: 'hidden', borderRadius: 23, padding: 18, backgroundColor: colors.ink, justifyContent: 'space-between' },
  badge: { alignSelf: 'flex-end', flexDirection: 'row', alignItems: 'center', gap: 6, borderRadius: 18, paddingVertical: 6, paddingHorizontal: 11, backgroundColor: colors.paper },
  dot: { width: 6, height: 6, borderRadius: 3 },
  status: { fontSize: 13, fontWeight: '700' },
  caption: { gap: 5 },
  subject: { color: '#FFF2CC', fontSize: 13, fontWeight: '600', letterSpacing: 1 },
  headline: { color: 'white', fontSize: 26, fontWeight: '700' },
  queue: { flexDirection: 'row', flexWrap: 'wrap', alignItems: 'center', justifyContent: 'space-between', gap: 6 },
  strip: { maxWidth: '100%', flexGrow: 0 },
  thumbnails: { gap: thumbnailGap },
  choice: { width: thumbnailWidth, height: 48, padding: 2, borderRadius: 13, borderWidth: 2, borderColor: 'transparent' },
  selected: { borderColor: colors.accent },
  thumbnail: { flex: 1, borderRadius: 9, overflow: 'hidden' },
  result: { position: 'absolute', right: 0, bottom: 0, borderRadius: 12, padding: 3, borderWidth: 1, borderColor: colors.paper },
  complete: { fontSize: 14, fontWeight: '600', color: colors.accent },
  editor: { gap: 16 },
  actions: { flexDirection: 'row', gap: 12 },
  stacked: { flexDirection: 'column' },
  action: { flexGrow: 1 },
  notice: { color: colors.muted, fontSize: 13, textAlign: 'center' },
})
