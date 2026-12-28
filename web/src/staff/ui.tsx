// Pieces shared by the sections of the staff area and by the topic tools.
import { createEffect, createSignal, For, on, onCleanup, onMount, Show, type JSX } from 'solid-js'
import { Button, InlineLoading, InlineNotification, Modal, Select, SelectItem, TextArea, uid } from '@/carbon'
import type { CarbonIcon } from '@/carbon/icon'
import { Checkmark } from '@/carbon/icons'
import { EmptyBox } from '@/components/empty-box'
import { api, ApiFailure } from '@/lib/api'
import { t, tOr } from '@/lib/i18n'
import { href, viewer } from '@/lib/viewer'
import type { History, StaffMember, StaffPost } from '@/staff/types'
import './staff.scss'

export const REASONS = ['spam', 'fraud', 'illegal', 'abuse', 'private_data', 'off_topic', 'other'] as const

/** "Dec 28, 2026, 6:35 AM UTC" */
export function utc(at: string | Date): string {
  const text = new Intl.DateTimeFormat(viewer.locale, { dateStyle: 'medium', timeStyle: 'short', hour12: true, timeZone: 'UTC' }).format(new Date(at))
  return `${text} UTC`
}

export function When(props: { at: string }) {
  return <time datetime={props.at}>{utc(props.at)}</time>
}

export function number(value: number): string {
  return new Intl.NumberFormat(viewer.locale).format(value)
}

export function failureText(error: unknown): string {
  return error instanceof ApiFailure ? error.message : t('error.unavailable')
}

export const categoryName = (category: { slug: string; name: string }) => tOr(`category.${category.slug}.name`, category.name)

/** Data of one request, with its failure and a way to ask again. The first request starts at once. */
export function createLoad<T>(path: () => string) {
  const [data, setData] = createSignal<T>()
  const [error, setError] = createSignal('')
  const [loading, setLoading] = createSignal(false)
  let running: AbortController | undefined
  const load = async () => {
    running?.abort()
    const mine = new AbortController()
    running = mine
    setLoading(true)
    setError('')
    try {
      const next = await api<T>('GET', path(), undefined, mine.signal)
      if (running === mine) setData(() => next)
    } catch (failure) {
      if (running === mine && !mine.signal.aborted) setError(failureText(failure))
    } finally {
      if (running === mine) setLoading(false)
    }
  }
  onMount(() => void load())
  onCleanup(() => running?.abort())
  return { data, setData, error, setError, loading, load }
}

/** Loading, failure with "Try again", then the content. */
export function Loaded<T>(props: { load: ReturnType<typeof createLoad<T>>; children: (data: T) => JSX.Element }) {
  return (
    <>
      <Show when={props.load.error()}>
        <Failure text={props.load.error()} />
        <Button kind="ghost" size="sm" onClick={() => void props.load.load()}>{t('moderation.try_again')}</Button>
      </Show>
      <Show when={props.load.data()} fallback={<Show when={props.load.loading()}><InlineLoading description={t('moderation.loading')} /></Show>}>
        {(data) => props.children(data() as T)}
      </Show>
    </>
  )
}

export function Failure(props: { text: string }) {
  return (
    <Show when={props.text}>
      <InlineNotification kind="error" lowContrast hideCloseButton role="alert" title={props.text} />
    </Show>
  )
}

export function Empty(props: { title: string; text?: string; icon?: CarbonIcon }) {
  return (
    <EmptyBox icon={props.icon ?? Checkmark} title={props.title} text={props.text} />
  )
}

export type Tone = 'good' | 'warning' | 'bad' | 'neutral' | 'info'

/** A state is a dot and a text. */
export function State(props: { tone: Tone; children: JSX.Element }) {
  return <span class={`kf-staff-state kf-staff-state--${props.tone}`}><span class="kf-staff-state__dot" aria-hidden="true" />{props.children}</span>
}

export function MemberState(props: { member: Pick<StaffMember, 'state' | 'shadowBanned' | 'role'> }) {
  return (
    <>
      <State tone={props.member.state === 'active' ? 'good' : props.member.state === 'banned' ? 'bad' : 'warning'}>{t(`moderation.state.${props.member.state}`)}</State>
      <Show when={props.member.shadowBanned}><State tone="warning">{t('moderation.state.shadow_ban')}</State></Show>
      <Show when={props.member.role !== 'member'}><State tone="info">{t(`moderation.role.${props.member.role}`)}</State></Show>
    </>
  )
}

export function postHref(topic: number, position: number): string {
  return href(position === 1 ? `/topics/${topic}` : `/topics/${topic}?page=${Math.ceil(position / 30)}#post-${position}`)
}

export const memberHref = (handle: string) => href(`/staff/members?m=${encodeURIComponent(handle)}`)

/** The post as its readers see it. The HTML was sanitised by the server when it was written. */
export function PostText(props: { post: StaffPost }) {
  return <div class="kf-staff-text kf-prose" innerHTML={props.post.bodyHtml} />
}

/** Where the post is: topic, category, type, language. */
export function PostPlace(props: { post: StaffPost }) {
  return (
    <p class="kf-staff-meta">
      <span>{categoryName(props.post.topic.category)}</span>
      <span>{t(`moderation.kind.${props.post.topic.kind}`)}</span>
      <span>{props.post.topic.language}</span>
      <span>{props.post.position === 1 ? t('moderation.new_topic') : t('moderation.reply_number', { number: props.post.position })}</span>
      <When at={props.post.createdAt} />
    </p>
  )
}

/** Who wrote it and what the staff decided about them before. */
export function AuthorLine(props: { author: StaffMember; history: History }) {
  const facts = () => [
    t('moderation.trust_level', { level: props.author.trustLevel }),
    t('moderation.history.approved', { count: number(props.history.approved) }),
    t('moderation.history.rejected', { count: number(props.history.rejected + props.history.removed) }),
    ...(props.history.upheldReports ? [t('moderation.history.reports', { count: number(props.history.upheldReports) })] : []),
    ...(props.history.sanctions ? [t('moderation.history.sanctions', { count: number(props.history.sanctions) })] : []),
  ]
  return (
    <p class="kf-staff-meta">
      <a class="kf-link" href={memberHref(props.author.handle)}>{props.author.handle}</a>
      <Show when={props.author.state !== 'active' || props.author.shadowBanned || props.author.role !== 'member'}><MemberState member={props.author} /></Show>
      <For each={facts()}>{(fact) => <span>{fact}</span>}</For>
    </p>
  )
}

/** Previous and next page of a numbered list. */
export function Pager(props: { page: number; pages: number; onPage: (page: number) => void }) {
  return (
    <Show when={props.pages > 1}>
      <nav class="kf-staff-pager" aria-label={t('moderation.pages')}>
        <Button kind="ghost" size="md" disabled={props.page <= 1} onClick={() => props.onPage(props.page - 1)}>{t('moderation.previous')}</Button>
        <span>{t('moderation.page_of', { page: props.page, pages: props.pages })}</span>
        <Button kind="ghost" size="md" disabled={props.page >= props.pages} onClick={() => props.onPage(props.page + 1)}>{t('moderation.next')}</Button>
      </nav>
    </Show>
  )
}

export type Option = { value: string; text: string }

/** Carbon Select with its options as data. The value is set after the options exist: a select
 *  ignores a value it has no option for. */
export function Choice(props: { label: string; value: string; options: Option[]; onChange: (value: string) => void; helperText?: string; hideLabel?: boolean; disabled?: boolean }) {
  const id = uid('kf-choice')
  let host!: HTMLDivElement
  createEffect(on(() => [props.value, props.options] as const, ([value]) => {
    const select = host.querySelector('select')
    if (select) select.value = value
  }))
  return (
    <div ref={host} class="kf-staff-field">
      <Select id={id} labelText={props.label} hideLabel={props.hideLabel} helperText={props.helperText} disabled={props.disabled} onChange={(event) => props.onChange(event.currentTarget.value)}>
        <For each={props.options}>{(option) => <SelectItem value={option.value} text={option.text} />}</For>
      </Select>
    </div>
  )
}

/** One choice among a few, each on its own line with a short explanation. */
export function Radios(props: { legend: string; name: string; value: string; options: Array<Option & { help?: string }>; onChange: (value: string) => void }) {
  return (
    <fieldset class="kf-staff-radios">
      <legend class="cds--label">{props.legend}</legend>
      <For each={props.options}>
        {(option) => (
          <label class="kf-staff-radio">
            <input type="radio" name={props.name} value={option.value} checked={props.value === option.value} onChange={() => props.onChange(option.value)} />
            <span>
              {option.text}
              <Show when={option.help}><span class="kf-staff-help">{option.help}</span></Show>
            </span>
          </label>
        )}
      </For>
    </fieldset>
  )
}

export type Ask = {
  title: string
  confirm: string
  text?: string
  danger?: boolean
  /** Ask for a reason: always, or only offer the field. */
  reason?: 'required' | 'optional'
  reasonHelp?: string
  /** Ready reasons: a press fills the field. */
  presets?: string[]
  /** More fields, above the reason. */
  fields?: () => JSX.Element
  /** Refuses the button while the fields are not complete. */
  ready?: () => boolean
  run: (reason: string) => Promise<unknown>
}

/** One dialog for every action that needs a word or a second look. A failure stays inside it. */
export function createDialog() {
  const [ask, setAsk] = createSignal<Ask>()
  const [open, setOpen] = createSignal(false)
  const [reason, setReason] = createSignal('')
  const [busy, setBusy] = createSignal(false)
  const [error, setError] = createSignal('')
  const id = uid('kf-reason')
  const show = (next: Ask) => {
    setReason('')
    setError('')
    setAsk(next)
    setOpen(true)
  }
  const complete = () => (ask()?.reason !== 'required' || reason().trim().length >= 3) && (ask()?.ready?.() ?? true)
  const submit = async () => {
    const current = ask()
    if (!current || busy() || !complete()) return
    setBusy(true)
    setError('')
    try {
      await current.run(reason().trim())
      setOpen(false)
    } catch (failure) {
      setError(failureText(failure))
    } finally {
      setBusy(false)
    }
  }
  const view = (
    <Modal
      open={open()}
      size="sm"
      class="kf-staff-dialog"
      danger={ask()?.danger}
      modalHeading={ask()?.title}
      aria-label={ask()?.title}
      primaryButtonText={ask()?.confirm}
      secondaryButtonText={t('moderation.cancel')}
      closeButtonLabel={t('moderation.close')}
      primaryButtonDisabled={busy() || !complete()}
      onRequestSubmit={() => void submit()}
      onRequestClose={() => { if (!busy()) setOpen(false) }}
      selectorPrimaryFocus="[data-first]"
    >
      <Show when={open() && ask()}>
        {(current) => (
          <div class="kf-staff-form">
            <Show when={current().text}><p>{current().text}</p></Show>
            {current().fields?.()}
            <Show when={current().reason}>
              <Show when={current().presets?.length}>
                <div class="kf-staff-presets" role="group" aria-label={t('moderation.ready_reasons')}>
                  <For each={current().presets}>{(text) => <Button kind="tertiary" size="sm" onClick={() => setReason(text)}>{text}</Button>}</For>
                </div>
              </Show>
              <TextArea
                id={id}
                data-first=""
                rows={3}
                maxlength={1000}
                labelText={current().reason === 'required' ? t('moderation.reason') : t('moderation.reason_optional')}
                helperText={current().reasonHelp}
                value={reason()}
                onChange={(event) => setReason(event.currentTarget.value)}
              />
            </Show>
            <Failure text={error()} />
          </div>
        )}
      </Show>
    </Modal>
  )
  return { show, view, open }
}

/** Says what was done, for the eye and for screen readers. */
export function createNotice() {
  const [text, setText] = createSignal('')
  let timer: number | undefined
  onCleanup(() => window.clearTimeout(timer))
  const say = (next: string) => {
    setText(next)
    window.clearTimeout(timer)
    timer = window.setTimeout(() => setText(''), 6000)
  }
  const view = <div class="kf-staff-notice" role="status">{text()}</div>
  return { say, view }
}
