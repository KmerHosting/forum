// First visit after signing in: the public name and the rules. A member who only has to accept a new
// version of the rules sees that part alone.
import { createEffect, createSignal, on, onCleanup, Show } from 'solid-js'
import { Button } from '@/carbon/button'
import { Checkbox, TextInput } from '@/carbon/form'
import { SignInNote } from '@/components/sign-in-note'
import { failureText } from '@/components/toasts'
import { api, ApiFailure } from '@/lib/api'
import { t } from '@/lib/i18n'
import { href, viewer } from '@/lib/viewer'

const HANDLE = /^[A-Za-z0-9][A-Za-z0-9_-]{1,28}[A-Za-z0-9]$/

/** Where to go afterwards: a page of the forum, never another site. */
export function returnPath(search: string): string {
  const wanted = new URLSearchParams(search).get('return_to') ?? ''
  if (!/^\/(?![/\\])/.test(wanted)) return href('/')
  const url = new URL(wanted, location.origin)
  return url.origin === location.origin && !/\/welcome$/.test(url.pathname) ? `${url.pathname}${url.search}${url.hash}` : href('/')
}

type State = 'empty' | 'checking' | 'free' | 'refused'

export default function Welcome() {
  if (!viewer.signedIn) return <SignInNote refusal="sign_in_required" />
  const newcomer = !viewer.member
  const [name, setName] = createSignal('')
  const [state, setState] = createSignal<State>('empty')
  const [reason, setReason] = createSignal('')
  const [accepted, setAccepted] = createSignal(false)
  const [busy, setBusy] = createSignal(false)
  const [failure, setFailure] = createSignal('')
  let request: AbortController | undefined
  let timer = 0

  const refuse = (text: string) => {
    setReason(text)
    setState('refused')
  }
  createEffect(on(name, (value) => {
    window.clearTimeout(timer)
    request?.abort()
    if (!value) return setState('empty')
    if (!HANDLE.test(value)) return refuse(t('error.handle_invalid'))
    setState('checking')
    timer = window.setTimeout(async () => {
      const mine = new AbortController()
      request = mine
      try {
        const answer = await api<{ available: boolean; code: string | null }>('GET', `/auth/handle?name=${encodeURIComponent(value)}`, undefined, mine.signal)
        if (mine.signal.aborted) return
        if (answer.available) setState('free')
        else refuse(t(answer.code === 'handle_invalid' ? 'error.handle_invalid' : 'error.handle_taken'))
      } catch (error) {
        if (!mine.signal.aborted) refuse(failureText(error))
      }
    }, 350)
  }))
  onCleanup(() => {
    window.clearTimeout(timer)
    request?.abort()
  })

  const ready = () => accepted() && (!newcomer || state() === 'free')
  const submit = async () => {
    if (!ready() || busy()) return
    setBusy(true)
    setFailure('')
    try {
      if (newcomer) await api('POST', '/auth/welcome', { handle: name(), acceptRules: true })
      else await api('POST', '/me/rules')
      location.assign(returnPath(location.search))
    } catch (error) {
      setBusy(false)
      if (error instanceof ApiFailure && error.code.startsWith('handle_')) refuse(error.message)
      else setFailure(failureText(error))
    }
  }

  return (
    <form class="kf-form kf-welcome" onSubmit={(event) => { event.preventDefault(); void submit() }}>
      <Show when={newcomer} fallback={<p>{t('ui.welcome.rules_again')}</p>}>
        <p>{t('ui.welcome.text')}</p>
        <TextInput
          id="kf-welcome-name"
          name="forum-name"
          labelText={t('ui.welcome.name')}
          helperText={t('ui.welcome.name_help')}
          value={name()}
          maxLength={30}
          autocomplete="off"
          autocapitalize="none"
          spellcheck={false}
          dir="ltr"
          invalid={state() === 'refused'}
          invalidText={reason()}
          onChange={(event) => setName(event.currentTarget.value.trim())}
        />
        <p class="kf-welcome__state" aria-live="polite">
          <Show when={state() === 'checking'}>{t('ui.welcome.checking')}</Show>
          <Show when={state() === 'free'}><span class="kf-dot kf-dot--success">{t('ui.welcome.free')}</span></Show>
        </p>
        <p class="kf-quiet">{t('ui.welcome.private')}</p>
      </Show>
      <div>
        <Checkbox data-kh-track="welcome.accept" id="kf-welcome-rules" labelText={t('ui.welcome.accept')} checked={accepted()} onChange={(_event, { checked }) => setAccepted(checked)} />
        <p class="kf-welcome__rules"><a data-kh-track="welcome.read_rules" class="kf-link" href={href('/rules')} target="_blank">{t('ui.welcome.read_rules')}</a></p>
      </div>
      <Show when={failure()}><p class="kf-editor__error" role="alert">{failure()}</p></Show>
      <div class="kf-actions"><Button data-kh-track="welcome.continue" type="submit" disabled={!ready() || busy()}>{busy() ? t('ui.saving') : t('ui.welcome.continue')}</Button></div>
    </form>
  )
}
