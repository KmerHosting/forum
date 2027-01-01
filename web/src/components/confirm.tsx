// The question before an action that cannot be taken back, as a Carbon modal. One root for the page.
import { createSignal, Show } from 'solid-js'
import { render } from 'solid-js/web'
import { Modal } from '@/carbon/modal'
import { t } from '@/lib/i18n'

export type ConfirmOptions = { title: string; body?: string; confirmLabel: string; danger?: boolean }
type Pending = ConfirmOptions & { resolve: (value: boolean) => void }

const [pending, setPending] = createSignal<Pending | null>(null)
const [open, setOpen] = createSignal(false)
let started = false

function finish(value: boolean) {
  if (!open()) return
  setOpen(false)
  pending()?.resolve(value)
}

function start() {
  if (started) return
  started = true
  const host = document.createElement('div')
  document.body.append(host)
  render(
    () => (
      <Modal data-kh-notrack
        open={open()}
        size="xs"
        danger={pending()?.danger}
        modalHeading={pending()?.title ?? ''}
        primaryButtonText={pending()?.confirmLabel ?? ''}
        secondaryButtonText={t('ui.cancel')}
        closeButtonLabel={t('ui.close')}
        onRequestSubmit={() => finish(true)}
        onRequestClose={() => finish(false)}
      >
        <Show when={pending()?.body}><p>{pending()!.body}</p></Show>
      </Modal>
    ),
    host,
  )
}

export function confirmDialog(options: ConfirmOptions): Promise<boolean> {
  start()
  finish(false)
  return new Promise((resolve) => {
    setPending({ ...options, resolve })
    setOpen(true)
  })
}
