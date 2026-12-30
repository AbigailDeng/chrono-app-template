import { useReducer, useState } from 'react'
import { Modal, ScrollView, StatusBar, StyleSheet, Text, View } from 'react-native'
import { SafeAreaProvider } from 'react-native-safe-area-context'
import { Check, Languages } from 'lucide-react-native'
import { Button, colors } from './src/Controls'
import { messages } from './src/messages'
import ReviewScreen from './src/ReviewScreen'
import { initial, review } from './src/review'

export default function App() {
  const [state, dispatch] = useReducer(review, initial)
  const [settings, setSettings] = useState(false)
  const close = () => setSettings(false)
  const t = messages[state.locale]
  const zh = state.locale === 'zh'
  return (
    <SafeAreaProvider>
      <StatusBar barStyle="dark-content" />
      <ReviewScreen state={state} dispatch={dispatch} onSettings={() => setSettings(true)} />
      <Modal visible={settings} transparent animationType="fade" onRequestClose={close}>
        <View style={styles.overlay}>
          <ScrollView style={styles.dialog} contentContainerStyle={styles.content}>
            <Text style={styles.heading} accessibilityRole="header">{t.settings}</Text>
            <Text style={styles.note}>{zh ? '审核结果只保留在本次运行中，重新加载后重置。' : 'Reviews stay on this device and reset on reload.'}</Text>
            <Button testID="settings-language" label={t.language} icon={Languages}
              variant="secondary" onPress={() => dispatch({ type: 'language' })} />
            <Button testID="done" label={zh ? '完成' : 'Done'} icon={Check} onPress={close} />
          </ScrollView>
        </View>
      </Modal>
    </SafeAreaProvider>
  )
}

const styles = StyleSheet.create({
  overlay: { flex: 1, backgroundColor: '#10292699', justifyContent: 'center', alignItems: 'center', padding: 24 },
  dialog: { backgroundColor: colors.paper, borderRadius: 22, flexGrow: 0, maxHeight: '85%', maxWidth: 440, width: '100%' },
  content: { padding: 24, gap: 18 },
  heading: { fontSize: 24, fontWeight: '700', color: colors.ink },
  note: { color: colors.muted, fontSize: 16, lineHeight: 24 },
})
