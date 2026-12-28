// The audit log: who did what, when, why, and what changed.
import { createSignal, For, Show } from 'solid-js'
import { Button, Form, TextInput } from '@/carbon'
import { Search as SearchIcon } from '@/carbon/icons'
import { api } from '@/lib/api'
import { t, tOr } from '@/lib/i18n'
import { href } from '@/lib/viewer'
import type { AuditLine } from '@/staff/types'
import { Choice, createLoad, Empty, Failure, failureText, Loaded, memberHref, postHref, When } from '@/staff/ui'

const TYPES = ['', 'post', 'topic', 'member', 'category', 'tag', 'word_rule', 'setting', 'address']

function target(line: AuditLine): string | undefined {
  if (line.post) return postHref(line.post.topicId, line.post.position)
  if (line.targetType === 'topic') return href(`/topics/${line.targetId}`)
  if (line.targetType === 'member') return memberHref(line.targetId)
  return undefined
}

const shown = (value: unknown) => JSON.stringify(value, null, 1)

export default function Audit() {
  const address = new URLSearchParams(location.search)
  const [actor, setActor] = createSignal('')
  const [type, setType] = createSignal(TYPES.includes(address.get('type') ?? '') ? (address.get('type') ?? '') : '')
  const [id] = createSignal(address.get('id') ?? '')
  const [end, setEnd] = createSignal(false)
  const [error, setError] = createSignal('')
  const path = (before?: number) => {
    const query = new URLSearchParams()
    if (actor().trim()) query.set('actor', actor().trim())
    if (type()) query.set('targetType', type())
    if (id() && type() === address.get('type')) query.set('targetId', id())
    if (before) query.set('before', String(before))
    return `/staff/audit?${query}`
  }
  const load = createLoad<AuditLine[]>(() => path())
  const search = (event?: Event) => {
    event?.preventDefault()
    setEnd(false)
    void load.load()
  }
  const more = async () => {
    try {
      const next = await api<AuditLine[]>('GET', path(load.data()!.at(-1)!.id))
      if (next.length < 50) setEnd(true)
      load.setData((data) => [...(data ?? []), ...next])
    } catch (failure) {
      setError(failureText(failure))
    }
  }
  return (
    <>
      <Form class="kf-staff-form kf-staff-form--row" onSubmit={search}>
        <TextInput id="kf-audit-actor" labelText={t('admin.audit.actor')} maxlength={30} value={actor()} onChange={(event) => setActor(event.currentTarget.value)} />
        <Choice label={t('admin.audit.type')} value={type()} onChange={(value) => { setType(value); search() }} options={TYPES.map((value) => ({ value, text: t(`admin.audit.type_${value || 'all'}`) }))} />
        <Button type="submit" kind="tertiary">{t('admin.audit.search')}</Button>
      </Form>
      <Failure text={error()} />
      <Loaded load={load}>
        {(data) => (
          <Show when={data.length} fallback={<Empty icon={SearchIcon} title={t('admin.audit.none')} />}>
            <ol class="kf-staff-rows">
              <For each={data}>
                {(line) => (
                  <li class="kf-staff-row">
                    <span class="kf-staff-row__name">{tOr(`admin.action.${line.action}`, line.action)}</span>
                    <span class="kf-staff-meta">
                      <Show when={line.actor} fallback={<span>{t('moderation.unknown_member')}</span>}>{(name) => <a class="kf-link" href={memberHref(name())}>{name()}</a>}</Show>
                      <Show when={target(line)} fallback={<span>{line.targetId}</span>}>{(to) => <a class="kf-link" href={to()}>{line.targetType === 'member' ? line.targetId : `${t(`admin.audit.type_${line.targetType}`)} ${line.targetId}`}</a>}</Show>
                      <When at={line.createdAt} />
                    </span>
                    <Show when={line.reason}><span>{line.reason}</span></Show>
                    <Show when={line.before || line.after}>
                      <details class="kf-staff-details">
                        <summary>{t('admin.audit.changes')}</summary>
                        <div class="kf-staff-changes">
                          <Show when={line.before}><div><p>{t('admin.audit.before')}</p><pre>{shown(line.before)}</pre></div></Show>
                          <Show when={line.after}><div><p>{t('admin.audit.after')}</p><pre>{shown(line.after)}</pre></div></Show>
                        </div>
                      </details>
                    </Show>
                  </li>
                )}
              </For>
            </ol>
            <Show when={!end() && data.length >= 50}><Button kind="tertiary" onClick={() => void more()}>{t('moderation.more')}</Button></Show>
          </Show>
        )}
      </Loaded>
    </>
  )
}
