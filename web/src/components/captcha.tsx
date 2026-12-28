// Cloudflare Turnstile. Its script is loaded the first time the check is needed.
import { createEffect, on, onCleanup, onMount } from 'solid-js'
import { theme } from '@/components/theme'
import { t } from '@/lib/i18n'
import { viewer } from '@/lib/viewer'

type Turnstile = {
  render: (container: HTMLElement, options: Record<string, unknown>) => string
  reset: (id: string) => void
  remove: (id: string) => void
}
declare global {
  interface Window { turnstile?: Turnstile }
}

const SCRIPT = 'https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit'
let loading: Promise<Turnstile> | null = null

function load(): Promise<Turnstile> {
  loading ??= new Promise<Turnstile>((resolve, reject) => {
    const script = document.createElement('script')
    script.src = SCRIPT
    script.async = true
    script.addEventListener('load', () => (window.turnstile ? resolve(window.turnstile) : reject(new Error('Turnstile did not start'))))
    script.addEventListener('error', () => reject(new Error('Turnstile was not loaded')))
    document.head.append(script)
  }).catch((error: unknown) => {
    loading = null
    throw error
  })
  return loading
}

/** `attempt` changes after each refused try: an answer is good for one use only. */
export function Captcha(props: { attempt: number; onAnswer: (token: string | null) => void; onFailure: (message: string) => void }) {
  let host!: HTMLDivElement
  let widget: string | null = null
  let turnstile: Turnstile | null = null
  let closed = false
  onMount(async () => {
    if (!viewer.turnstileSiteKey) return props.onFailure(t('ui.captcha.unavailable'))
    try {
      turnstile = await load()
      if (closed) return
      widget = turnstile.render(host, {
        sitekey: viewer.turnstileSiteKey,
        theme: theme() === 'g100' ? 'dark' : 'light',
        language: viewer.locale === 'zh-Hans' ? 'zh-cn' : viewer.locale === 'zh-Hant' ? 'zh-tw' : 'auto',
        // The server only accepts answers made for this use.
        action: 'forum-post',
        size: 'flexible',
        callback: (token: string) => props.onAnswer(token),
        'expired-callback': () => props.onAnswer(null),
        'error-callback': () => {
          props.onAnswer(null)
          props.onFailure(t('ui.captcha.unavailable'))
        },
      })
    } catch {
      props.onFailure(t('ui.captcha.unavailable'))
    }
  })
  createEffect(on(() => props.attempt, () => {
    props.onAnswer(null)
    if (turnstile && widget) turnstile.reset(widget)
  }, { defer: true }))
  onCleanup(() => {
    closed = true
    if (turnstile && widget) turnstile.remove(widget)
  })
  return (
    <div class="kf-captcha">
      <p class="cds--label">{t('ui.captcha.label')}</p>
      <div ref={host} />
    </div>
  )
}
