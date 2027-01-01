// Short feedback ("Link copied") as Carbon toasts in one corner of the page. The islands are
// separate Solid roots, so the region is one more root, made the first time it is needed.
import { createSignal, For } from 'solid-js'
import { render } from 'solid-js/web'
import { ToastNotification } from '@/carbon/notification'
import { ApiFailure } from '@/lib/api'
import { t } from '@/lib/i18n'

export type Notice = { kind: 'success' | 'info' | 'warning' | 'error'; title: string; subtitle?: string }

const [notices, setNotices] = createSignal<Array<Notice & { id: number }>>([])
let sequence = 0
let host: HTMLDivElement | undefined

function start() {
  if (host) return document.body.append(host)
  host = document.createElement('div')
  host.className = 'kf-toasts'
  host.setAttribute('aria-live', 'polite')
  document.body.append(host)
  render(
    () => (
      <For each={notices()}>
        {(notice) => (
          <ToastNotification data-kh-notrack
            kind={notice.kind}
            lowContrast
            role={notice.kind === 'error' ? 'alert' : 'status'}
            title={notice.title}
            subtitle={notice.subtitle}
            // Errors stay longer, so there is time to read them.
            timeout={notice.kind === 'error' || notice.kind === 'warning' ? 8000 : 4000}
            aria-label={t('ui.close')}
            onClose={() => { setNotices((all) => all.filter((item) => item.id !== notice.id)) }}
          />
        )}
      </For>
    ),
    host,
  )
}

export function notify(notice: Notice) {
  start()
  sequence += 1
  setNotices((all) => [...all, { ...notice, id: sequence }].slice(-4))
}

/** The text of a failed call. The server already wrote it in the visitor's language. */
export function failureText(error: unknown): string {
  return error instanceof ApiFailure ? error.message : t('error.unavailable')
}

export function notifyFailure(error: unknown) {
  notify({ kind: 'error', title: failureText(error) })
}
