import { useReducer, useState } from 'react'
import { StatusBar, StyleSheet, Text, View } from 'react-native'
import { SafeAreaProvider } from 'react-native-safe-area-context'
import { ShieldCheck, TriangleAlert } from 'lucide-react-native'
import { Button, colors } from './src/Controls'
import { messages } from './src/messages'
import ReviewSettings from './src/ReviewSettings'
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
      <ReviewSettings visible={settings} state={state} dispatch={qa.onAction} onClose={close}
        note={zh
          ? '审核结果只保留在本次运行中，重新加载后重置。'
          : 'Reviews stay on this device and reset on reload.'}>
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
      </ReviewSettings>
    </SafeAreaProvider>
  )
}

const styles = StyleSheet.create({
  root: { flex: 1 },
  note: { color: colors.muted, fontSize: 16, lineHeight: 24 },
})
