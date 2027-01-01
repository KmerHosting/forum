// What happens between "Publish" and the answer, the same for a topic, a reply and an edit: the
// captcha, the warning about private data, a duplicate, a limit.
import { createSignal, For, Show } from 'solid-js'
import { InlineNotification } from '@/carbon/notification'
import { Captcha } from '@/components/captcha'
import { failureText } from '@/components/toasts'
import { ApiFailure } from '@/lib/api'
import { t } from '@/lib/i18n'
import { viewer } from '@/lib/viewer'

/** Added to the body of the call. `website` is the field that people leave empty. */
export type PublishExtra = { captcha?: string; website?: string; confirmPrivateData?: boolean }

export type Refusal = { code: string; message: string; url?: string; kinds?: string[] }

/** The kinds a member may publish after the warning. A password, a key or a card never. */
const MAY_CONFIRM = new Set(['email'])

export const mayPublishAnyway = (kinds: string[]) => kinds.length > 0 && kinds.every((kind) => MAY_CONFIRM.has(kind))

function wait(seconds: number): string {
  return seconds < 90 ? t('ui.publish.wait_seconds', { count: Math.max(1, Math.ceil(seconds)) }) : t('ui.publish.wait_minutes', { count: Math.ceil(seconds / 60) })
}

export function refusalOf(error: unknown): Refusal {
  if (!(error instanceof ApiFailure)) return { code: 'unavailable', message: failureText(error) }
  const { url, kinds, retryAfter } = error.data
  return {
    code: error.code,
    message: error.code === 'rate_limited' && typeof retryAfter === 'number' ? `${error.message} ${wait(retryAfter)}` : error.message,
    // A path of the forum, never another site.
    url: typeof url === 'string' && /^\/(?!\/)/.test(url) ? url : undefined,
    kinds: Array.isArray(kinds) ? kinds.filter((kind): kind is string => typeof kind === 'string') : undefined,
  }
}

export function createPublish<T>(send: (extra: PublishExtra) => Promise<T>, done: (answer: T) => void) {
  const [busy, setBusy] = createSignal(false)
  const [refusal, setRefusal] = createSignal<Refusal | null>(null)
  const [captcha, setCaptcha] = createSignal(false)
  const [attempt, setAttempt] = createSignal(0)
  const [honeypot, setHoneypot] = createSignal('')
  let token: string | null = null
  // Publish was pressed and only the captcha is missing: its answer sends the text.
  let waiting = false
  let confirmed = false

  const run = async () => {
    if (busy()) return
    if (captcha() && !token) {
      waiting = true
      return
    }
    waiting = false
    setBusy(true)
    setRefusal(null)
    const used = token
    try {
      const answer = await send({ ...(used ? { captcha: used } : {}), ...(honeypot() ? { website: honeypot() } : {}), ...(confirmed ? { confirmPrivateData: true } : {}) })
      confirmed = false
      setCaptcha(false)
      token = null
      done(answer)
    } catch (error) {
      const next = refusalOf(error)
      if ((next.code === 'captcha_required' || next.code === 'captcha_failed') && viewer.turnstileSiteKey) {
        // The first time it is only asked for; a second refusal is worth a message.
        if (used) setRefusal(next)
        waiting = !used
        token = null
        setCaptcha(true)
      } else {
        setRefusal(next)
      }
      if (used) {
        token = null
        setAttempt((count) => count + 1)
      }
    } finally {
      setBusy(false)
    }
  }

  return {
    busy,
    refusal,
    captcha,
    attempt,
    honeypot,
    setHoneypot,
    submit: () => { confirmed = false; return run() },
    /** After the warning about an e-mail address. */
    submitAnyway: () => { confirmed = true; return run() },
    /** The member goes back to the text. */
    dismiss: () => setRefusal(null),
    answerCaptcha: (value: string | null) => {
      token = value
      if (value && waiting) void run()
    },
    failCaptcha: (message: string) => {
      waiting = false
      setRefusal({ code: 'captcha_required', message })
    },
  }
}

export type Publish = Pick<ReturnType<typeof createPublish>, 'busy' | 'refusal' | 'captcha' | 'attempt' | 'honeypot' | 'setHoneypot' | 'submitAnyway' | 'dismiss' | 'answerCaptcha' | 'failCaptcha'>

export function supportHref(subject = ''): string {
  const query = new URLSearchParams({ view: 'support-requests', new: '1', ...(subject ? { subject } : {}) })
  return `${viewer.dashOrigin}/?${query}`
}

const kindText = (kind: string) => (['password', 'key', 'token', 'email', 'card'].includes(kind) ? t(`ui.private.${kind}`) : t('ui.private.other'))

function PrivateData(props: { publish: Publish; kinds: string[]; subject?: string; onEdit: () => void }) {
  return (
    <div class="kf-warning" role="alert">
      <p class="kf-note__title">{t('ui.private.title')}</p>
      <p>{t('ui.private.found')}</p>
      <ul><For each={props.kinds}>{(kind) => <li>{kindText(kind)}</li>}</For></ul>
      <p>{mayPublishAnyway(props.kinds) ? t('ui.private.email_text') : t('ui.private.text')}</p>
      <div class="kf-actions">
        <button data-kh-track="private_data.edit" type="button" class="kf-button" onClick={() => { props.publish.dismiss(); props.onEdit() }}>{t('ui.private.edit')}</button>
        <a data-kh-track="private_data.support" class="kf-button kf-button--quiet" href={supportHref(props.subject)}>{t('ui.support.action')}</a>
        <Show when={mayPublishAnyway(props.kinds)}>
          <button data-kh-track="private_data.publish_anyway" type="button" class="kf-button kf-button--quiet" disabled={props.publish.busy()} onClick={() => void props.publish.submitAnyway()}>{t('ui.private.publish')}</button>
        </Show>
      </div>
    </div>
  )
}

/** Everything the server may answer, shown just above the "Publish" button. */
export function PublishNotes(props: { publish: Publish; subject?: string; onEdit: () => void }) {
  const refusal = () => props.publish.refusal()
  return (
    <>
      <div class="kf-trap" aria-hidden="true">
        <label>
          {t('ui.publish.trap')}
          <input type="text" name="website" tabIndex={-1} autocomplete="off" value={props.publish.honeypot()} onInput={(event) => props.publish.setHoneypot(event.currentTarget.value)} />
        </label>
      </div>
      <Show when={props.publish.captcha()}>
        <Captcha attempt={props.publish.attempt()} onAnswer={props.publish.answerCaptcha} onFailure={props.publish.failCaptcha} />
      </Show>
      <Show when={refusal()}>
        <Show
          when={refusal()!.code === 'private_data'}
          fallback={
            <InlineNotification data-kh-track="publish_notes.notice" kind="error" lowContrast hideCloseButton role="alert" title={refusal()!.message}>
              <Show when={refusal()!.url}><a data-kh-track="publish_notes.open_existing" class="kf-link" href={refusal()!.url}>{t('ui.publish.open_existing')}</a></Show>
            </InlineNotification>
          }
        >
          <PrivateData publish={props.publish} kinds={refusal()!.kinds ?? []} subject={props.subject} onEdit={props.onEdit} />
        </Show>
      </Show>
    </>
  )
}
