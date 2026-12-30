import { useReducer, useState } from 'react'
import { Modal, ScrollView, StatusBar, StyleSheet, Text, View } from 'react-native'
import { SafeAreaProvider } from 'react-native-safe-area-context'
import { Check, Languages, ShieldCheck, TriangleAlert } from 'lucide-react-native'
import { Button, colors } from './src/Controls'
import { messages } from './src/messages'
import ReviewScreen from './src/ReviewScreen'
import { useTelemetry } from './src/useTelemetry'
import { initial, review } from './src/review'

export default function App() {
  const [state, dispatch] = useReducer(review, initial)
  const qa = useTelemetry(state, dispatch)
  const [settings, setSettings] = useState(false)
  const close = () => setSettings(false)
  const t = messages[state.locale]
  const zh = state.locale === 'zh'
  return (
    <SafeAreaProvider>
      <StatusBar barStyle="dark-content" />
      <View style={styles.root} onLayout={qa.onLayout}>
        <ReviewScreen settingsOpen={settings} state={state} dispatch={qa.onAction} onSettings={() => setSettings(true)} />
      </View>
      <Modal visible={settings} transparent animationType="fade" onRequestClose={close}>
        <View style={styles.overlay}>
          <ScrollView style={styles.dialog} contentContainerStyle={styles.content}>
            <Text style={styles.heading} accessibilityRole="header">{t.settings}</Text>
            <Text style={styles.note}>{zh ? '审核结果只保留在本次运行中，重新加载后重置。' : 'Reviews stay on this device and reset on reload.'}</Text>
            <Button testID="settings-language" label={t.language} icon={Languages}
              variant="secondary" onPress={() => dispatch({ type: 'language' })} />
            {qa.available && (
              <>
                <Text style={styles.note}>{zh
                  ? '本次可向 PostHog QA 分享匿名审核操作、首次布局等耗时和测试异常。不会发送海报标题，可随时停止。'
                  : 'Share anonymous review actions, timings including initial layout and a sample error with PostHog QA for this session. No titles. Stop at any time.'}</Text>
                <Button key={qa.enabled ? 'stop' : 'start'} testID="qa-consent" variant="secondary" icon={ShieldCheck}
                  label={qa.enabled ? t.stopSharing : t.share} onPress={qa.enabled ? qa.stopSharing : qa.startSharing} />
                {qa.enabled && (
                  <Button testID="qa-exception" variant="link" icon={TriangleAlert}
                    label={qa.caught ? t.caught : t.testException} onPress={qa.testException} />
                )}
              </>
            )}
            <Button testID="done" label={zh ? '完成' : 'Done'} icon={Check} onPress={close} />
          </ScrollView>
        </View>
      </Modal>
    </SafeAreaProvider>
  )
}

const styles = StyleSheet.create({
  root: { flex: 1 },
  overlay: { flex: 1, backgroundColor: '#10292699', justifyContent: 'center', alignItems: 'center', padding: 24 },
  dialog: { backgroundColor: colors.paper, borderRadius: 22, flexGrow: 0, maxHeight: '85%', maxWidth: 440, width: '100%' },
  content: { padding: 24, gap: 18 },
  heading: { fontSize: 24, fontWeight: '700', color: colors.ink },
  note: { color: colors.muted, fontSize: 16, lineHeight: 24 },
})
