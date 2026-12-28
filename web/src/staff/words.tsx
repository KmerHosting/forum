// Words and domains that hold a post for a review or refuse it.
import { createSignal, For, Show } from 'solid-js'
import { Button, Form, TextInput } from '@/carbon'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'
import type { WordRule } from '@/staff/types'
import { Choice, createDialog, createLoad, createNotice, Empty, Failure, failureText, Loaded, State, When } from '@/staff/ui'

type Data = { total: number; items: WordRule[] }

export default function Words() {
  const load = createLoad<Data>(() => '/staff/words')
  const [pattern, setPattern] = createSignal('')
  const [match, setMatch] = createSignal<WordRule['match']>('word')
  const [action, setAction] = createSignal<WordRule['action']>('hold')
  const [busy, setBusy] = createSignal(false)
  const [error, setError] = createSignal('')
  const dialog = createDialog()
  const notice = createNotice()
  const add = async (event: Event) => {
    event.preventDefault()
    if (busy() || pattern().trim().length < 2) return
    setBusy(true)
    setError('')
    try {
      await api('POST', '/staff/words', { pattern: pattern().trim(), match: match(), action: action() })
      setPattern('')
      notice.say(t('admin.saved'))
      await load.load()
    } catch (failure) {
      setError(failureText(failure))
    } finally {
      setBusy(false)
    }
  }
  const remove = (rule: WordRule) =>
    dialog.show({
      title: t('admin.words.remove_title', { name: rule.pattern }),
      confirm: t('admin.words.remove'),
      danger: true,
      run: async () => {
        await api('DELETE', `/staff/words/${rule.id}`)
        load.setData((data) => data && { total: data.total - 1, items: data.items.filter((item) => item.id !== rule.id) })
        notice.say(t('admin.saved'))
      },
    })
  const more = async () => {
    try {
      const next = await api<Data>('GET', `/staff/words?before=${load.data()!.items.at(-1)!.id}`)
      load.setData((data) => data && { total: next.total, items: [...data.items, ...next.items] })
    } catch (failure) {
      setError(failureText(failure))
    }
  }
  return (
    <>
      <Form class="kf-staff-form kf-staff-form--row" onSubmit={(event) => void add(event)}>
        <TextInput id="kf-word" labelText={t('admin.words.pattern')} maxlength={120} value={pattern()} onChange={(event) => setPattern(event.currentTarget.value)} />
        <Choice label={t('admin.words.match')} value={match()} onChange={(value) => setMatch(value as WordRule['match'])} options={(['word', 'contains', 'domain'] as const).map((value) => ({ value, text: t(`admin.words.match_${value}`) }))} />
        <Choice label={t('admin.words.action')} value={action()} onChange={(value) => setAction(value as WordRule['action'])} options={(['hold', 'block'] as const).map((value) => ({ value, text: t(`admin.words.action_${value}`) }))} />
        <Button type="submit" disabled={busy() || pattern().trim().length < 2}>{t('admin.words.add')}</Button>
      </Form>
      <Failure text={error()} />
      {notice.view}
      <Loaded load={load}>
        {(data) => (
          <Show when={data.items.length} fallback={<Empty title={t('admin.words.none')} />}>
            <ul class="kf-staff-rows">
              <For each={data.items}>
                {(rule) => (
                  <li class="kf-staff-row kf-staff-row--split">
                    <span class="kf-staff-meta">
                      <span class="kf-staff-row__name">{rule.pattern}</span>
                      <span>{t(`admin.words.match_${rule.match}`)}</span>
                      <State tone={rule.action === 'block' ? 'bad' : 'warning'}>{t(`admin.words.action_${rule.action}`)}</State>
                      <When at={rule.createdAt} />
                      <Show when={rule.by}><span>{t('moderation.by', { name: rule.by! })}</span></Show>
                    </span>
                    <Button kind="ghost" size="sm" aria-label={`${t('admin.words.remove')} ${rule.pattern}`} onClick={() => remove(rule)}>{t('admin.words.remove')}</Button>
                  </li>
                )}
              </For>
            </ul>
            <Show when={data.total > data.items.length}><Button kind="tertiary" onClick={() => void more()}>{t('moderation.more')}</Button></Show>
          </Show>
        )}
      </Loaded>
      {dialog.view}
    </>
  )
}
