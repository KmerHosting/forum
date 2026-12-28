// The staff tools of a topic, shown under its title when the visitor may moderate it.
import { createSignal, For, Show, type JSX } from 'solid-js'
import { Button, Checkbox, InlineLoading, TextInput } from '@/carbon'
import { api } from '@/lib/api'
import { t, tOr } from '@/lib/i18n'
import type { Category, IdeaStatus, Kind, Topic } from '@/lib/types'
import { href } from '@/lib/viewer'
import type { StaffTopic } from '@/staff/types'
import { Choice, createDialog, Failure, failureText } from '@/staff/ui'

const KINDS: Kind[] = ['question', 'discussion', 'tutorial', 'idea', 'announcement']
const IDEA: IdeaStatus[] = ['open', 'planned', 'in_progress', 'done', 'declined']

/** The number of a topic, from the number itself or its address. */
export function topicNumber(text: string): number | null {
  const found = /^\s*#?(\d{1,15})\s*$/.exec(text) ?? /\/topics\/(\d{1,15})(?:[/?#]|\s*$)/.exec(text)
  return found && Number(found[1]) > 0 ? Number(found[1]) : null
}

const flat = (list: Category[]): Category[] => list.flatMap((item) => [item, ...flat(item.children)])

/** Where a topic goes: a category and a type this category accepts. */
function createPlace(first: { category: string; kind: Kind }) {
  const [all, setAll] = createSignal<Category[]>([])
  const [category, setCategory] = createSignal(first.category)
  const [kind, setKind] = createSignal<Kind>(first.kind)
  const kinds = () => KINDS.filter((name) => all().find((item) => item.slug === category())?.topicKinds.includes(name))
  const choose = (slug: string) => {
    setCategory(slug)
    if (!kinds().includes(kind())) setKind(kinds()[0] ?? first.kind)
  }
  const load = async () => {
    setAll(flat(await api<Category[]>('GET', '/categories')))
    choose(category())
  }
  const fields = () => (
    <>
      <Choice label={t('moderation.topic.category')} value={category()} onChange={choose} options={all().map((item) => ({ value: item.slug, text: item.name }))} />
      <Choice label={t('moderation.topic.kind')} value={kind()} onChange={(value) => setKind(value as Kind)} options={kinds().map((value) => ({ value, text: t(`moderation.kind.${value}`) }))} />
    </>
  )
  return { load, fields, category, kind, ready: () => kinds().includes(kind()) }
}

export default function TopicModeration(props: { topic: Topic }) {
  const [pinned, setPinned] = createSignal(props.topic.pinned)
  const [locked, setLocked] = createSignal(props.topic.locked)
  const [busy, setBusy] = createSignal(false)
  const [error, setError] = createSignal('')
  const [said, setSaid] = createSignal('')
  const dialog = createDialog()
  const path = `/staff/topics/${props.topic.id}`
  const reload = () => location.assign(href(`/topics/${props.topic.id}/${props.topic.slug}`))

  /** Work before a dialog opens, or without one. */
  const act = async (work: () => Promise<unknown>) => {
    if (busy()) return
    setBusy(true)
    setError('')
    setSaid('')
    try {
      await work()
    } catch (failure) {
      setError(failureText(failure))
    } finally {
      setBusy(false)
    }
  }
  const flag = (name: 'pinned' | 'locked', value: boolean) =>
    void act(async () => {
      await api('PATCH', path, { [name]: value })
      if (name === 'pinned') setPinned(value)
      else setLocked(value)
      setSaid(t(`moderation.topic.${name}_${value ? 'on' : 'off'}`))
    })
  const move = () =>
    void act(async () => {
      const place = createPlace({ category: props.topic.category.slug, kind: props.topic.kind })
      await place.load()
      dialog.show({
        title: t('moderation.topic.move_title'),
        confirm: t('moderation.topic.move'),
        reason: 'optional',
        fields: place.fields,
        ready: () => place.ready() && (place.category() !== props.topic.category.slug || place.kind() !== props.topic.kind),
        run: async (reason) => {
          await api('POST', `${path}/move`, { category: place.category(), kind: place.kind(), reason })
          reload()
        },
      })
    })
  const merge = () => {
    const [target, setTarget] = createSignal('')
    const [found, setFound] = createSignal<StaffTopic>()
    const [note, setNote] = createSignal('')
    const look = async (text: string) => {
      setTarget(text)
      setFound(undefined)
      setNote('')
      const id = topicNumber(text)
      if (!id) return
      if (id === props.topic.id) return void setNote(t('moderation.topic.merge_same'))
      try {
        const topic = await api<StaffTopic>('GET', `/staff/topics/${id}`)
        // The field may have changed while this one was read.
        if (topicNumber(target()) === id) setFound(topic)
      } catch (failure) {
        if (topicNumber(target()) === id) setNote(failureText(failure))
      }
    }
    dialog.show({
      title: t('moderation.topic.merge_title'),
      text: t('moderation.topic.merge_text'),
      confirm: t('moderation.topic.merge'),
      danger: true,
      reason: 'optional',
      ready: () => found()?.state === 'published',
      fields: () => (
        <>
          <TextInput id="kf-merge" data-first="" labelText={t('moderation.topic.merge_target')} helperText={t('moderation.topic.merge_help')} value={target()} onChange={(event) => void look(event.currentTarget.value)} />
          <p role="status">
            <Show when={found()} fallback={note()}>{(topic) => <>{topic().state === 'published' ? t('moderation.topic.merge_found', { title: topic().title }) : t('moderation.topic.merge_closed')}</>}</Show>
          </p>
        </>
      ),
      run: async (reason) => {
        const result = await api<{ url: string }>('POST', `${path}/merge`, { into: found()!.id, reason })
        location.assign(result.url)
      },
    })
  }
  const split = () =>
    void act(async () => {
      const place = createPlace({ category: props.topic.category.slug, kind: props.topic.kind })
      const [topic] = await Promise.all([api<StaffTopic>('GET', path), place.load()])
      const replies = topic.posts.filter((post) => post.position > 1 && post.state !== 'deleted')
      const [chosen, setChosen] = createSignal<number[]>([])
      const [title, setTitle] = createSignal('')
      dialog.show({
        title: t('moderation.topic.split_title'),
        text: replies.length ? t('moderation.topic.split_text') : t('moderation.topic.split_none'),
        confirm: t('moderation.topic.split'),
        reason: 'optional',
        ready: () => chosen().length > 0 && title().trim().length >= 5 && place.ready(),
        fields: () => (
          <>
            <fieldset class="kf-staff-checks kf-staff-checks--long">
              <legend class="cds--label">{t('moderation.topic.split_replies')}</legend>
              <For each={replies}>
                {(post) => (
                  <Checkbox id={`kf-split-${post.position}`} labelText={`${post.position}. ${post.author}: ${post.excerpt}`} checked={chosen().includes(post.position)}
                    onChange={(_event, data) => setChosen((all) => (data.checked ? [...all, post.position] : all.filter((position) => position !== post.position)))} />
                )}
              </For>
            </fieldset>
            <TextInput id="kf-split-title" labelText={t('moderation.topic.split_name')} maxlength={160} value={title()} onChange={(event) => setTitle(event.currentTarget.value)} />
            {place.fields()}
          </>
        ),
        run: async (reason) => {
          const result = await api<{ url: string }>('POST', `${path}/split`, { positions: chosen(), title: title().trim(), category: place.category(), kind: place.kind(), reason })
          location.assign(result.url)
        },
      })
    })
  const idea = () => {
    const [status, setStatus] = createSignal<IdeaStatus>(props.topic.ideaStatus ?? 'open')
    dialog.show({
      title: t('moderation.topic.idea_title'),
      confirm: t('admin.save'),
      reason: 'optional',
      reasonHelp: t('moderation.topic.idea_help'),
      ready: () => status() !== props.topic.ideaStatus,
      fields: () => <Choice label={t('moderation.topic.idea')} value={status()} onChange={(value) => setStatus(value as IdeaStatus)} options={IDEA.map((value) => ({ value, text: t(`moderation.idea.${value}`) }))} />,
      run: async (reason) => {
        await api('PUT', `/topics/${props.topic.id}/idea-status`, { status: status(), ...(reason ? { note: reason } : {}) })
        reload()
      },
    })
  }
  const firstPost = async () => props.topic.posts.find((post) => post.position === 1)?.id ?? (await api<StaffTopic>('GET', path)).posts[0].id
  const remove = () =>
    dialog.show({
      title: t('moderation.topic.delete_title'),
      text: t('moderation.topic.delete_text'),
      confirm: t('moderation.topic.delete'),
      danger: true,
      reason: 'required',
      run: async (reason) => {
        await api('DELETE', `/posts/${await firstPost()}`, { reason })
        location.reload()
      },
    })
  const restore = () =>
    void act(async () => {
      await api('POST', `/posts/${await firstPost()}/restore`)
      location.reload()
    })
  const gone = () => props.topic.state === 'deleted'
  const tool = (key: string, run: () => void, kind: 'ghost' | 'danger--ghost' = 'ghost'): JSX.Element => <Button kind={kind} size="md" disabled={busy()} onClick={run}>{tOr(`moderation.topic.${key}`, key)}</Button>
  return (
    <section class="kf-staff-tools" aria-label={t('moderation.topic.tools')}>
      <Show
        when={!gone()}
        fallback={<div class="kf-staff-actions">{tool('restore', restore)}</div>}
      >
        <div class="kf-staff-actions">
          <Button kind="ghost" size="md" disabled={busy()} onClick={() => flag('pinned', !pinned())}>{t(pinned() ? 'moderation.topic.unpin' : 'moderation.topic.pin')}</Button>
          <Button kind="ghost" size="md" disabled={busy()} onClick={() => flag('locked', !locked())}>{t(locked() ? 'moderation.topic.unlock' : 'moderation.topic.lock')}</Button>
          {tool('move', move)}
          <Show when={props.topic.state === 'published'}>
            {tool('merge', merge)}
            {tool('split', split)}
          </Show>
          <Show when={props.topic.kind === 'idea'}>{tool('idea', idea)}</Show>
          {tool('delete', remove, 'danger--ghost')}
          <Show when={busy()}><InlineLoading description={t('moderation.loading')} /></Show>
        </div>
      </Show>
      <div role="status">{said()}</div>
      <Failure text={error()} />
      {dialog.view}
    </section>
  )
}
