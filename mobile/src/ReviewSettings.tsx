import { useCallback, useState, type ReactNode } from 'react'
import { Keyboard, StyleSheet, Text, TextInput, View } from 'react-native'
import { ArrowLeft, Check, Languages, ListFilter, Search, X } from 'lucide-react-native'
import { Artwork } from './Artwork'
import { Button, colors } from './Controls'
import { ChoiceList, Dialog, Notice, Toast } from './Feedback'
import { messages } from './messages'
import { queueRows } from './queue'
import type { Action, ReviewState } from './review'

type Props = {
  visible: boolean
  note: string
  state: ReviewState
  dispatch: (action: Action) => void
  onClose: () => void
  children?: ReactNode
}

export default function ReviewSettings({ visible, note, state, dispatch, onClose, children }: Props) {
  const [query, setQuery] = useState<string | null>(null)
  const [notice, setNotice] = useState('')
  const dismiss = useCallback(() => setNotice(''), [])
  const t = messages[state.locale]
  const zh = state.locale === 'zh'
  const queueName = zh ? '审核队列' : 'Review queue'
  const search = zh ? '搜索海报或审核状态' : 'Search posters or status'
  const inQueue = query !== null
  const results = inQueue ? queueRows(state, query) : []

  function back() {
    Keyboard.dismiss()
    if (inQueue) setQuery(null)
    else onClose()
  }

  function select(index: number, subject: string) {
    dispatch({ type: 'select', index })
    setNotice(zh ? `已打开${subject}` : `Opened ${subject}`)
    back()
    onClose()
  }

  return (
    <>
      <Dialog visible={visible} title={inQueue ? queueName : t.settings} onClose={back}
        action={inQueue
          ? <Button testID="queue-back" icon={ArrowLeft} variant="link" label={t.settings} onPress={back} />
          : <Button testID="settings-language" icon={Languages} variant="link" label={t.language}
              onPress={() => dispatch({ type: 'language' })} />}>
        {inQueue ? (
          <>
            {!!state.items.length && <View style={styles.search}>
              <Search color={colors.muted} size={18} />
              <TextInput testID="queue-search" accessibilityLabel={search} placeholder={search}
                placeholderTextColor={colors.muted} style={styles.input} value={query}
                onChangeText={setQuery} autoCorrect={false} autoCapitalize="none" returnKeyType="search" />
              {!!query && <Button testID="queue-clear" icon={X} variant="icon"
                label={zh ? '清空搜索' : 'Clear search'} onPress={() => setQuery('')} />}
            </View>}
            {!results.length && <Notice kind="empty" message={!state.items.length
              ? t.emptyQueue : zh ? '没有匹配的海报' : 'No matching posters'} />}
            {results.some(row => !row.title) && <Notice kind="error"
              message={zh ? '有海报缺少标题，点开后可补填。' : 'Open the untitled poster to add a headline.'} />}
            {!!results.length && (
              <ChoiceList choices={results.map(({ index, subject, title, status, artwork }) => ({
                testID: `queue-poster-${index + 1}`,
                label: title || (zh ? '未填写标题' : 'Untitled'),
                detail: `${subject} · ${status}`,
                selected: state.index === index,
                onPress: () => select(index, subject),
                leading: <View style={styles.preview}><Artwork scene={artwork} thumbnail /></View>,
              }))} />
            )}
          </>
        ) : (
          <>
            <Text style={styles.note}>{note}</Text>
            <Button testID="queue-open" label={queueName} icon={ListFilter} variant="secondary" onPress={() => setQuery('')} />
            {children}
            <Button testID="done" label={zh ? '完成' : 'Done'} icon={Check} onPress={back} />
          </>
        )}
      </Dialog>
      {!!notice && <Toast message={notice} onDismiss={dismiss} />}
    </>
  )
}

const styles = StyleSheet.create({
  note: { color: colors.muted, fontSize: 16, lineHeight: 24 },
  search: {
    flexDirection: 'row', alignItems: 'center', gap: 8, paddingLeft: 12,
    backgroundColor: 'white', borderColor: colors.border, borderWidth: 1, borderRadius: 14,
  },
  input: { flex: 1, minHeight: 48, color: colors.ink, fontSize: 16, paddingVertical: 10 },
  preview: { width: 44, height: 44, borderRadius: 10, overflow: 'hidden' },
})
