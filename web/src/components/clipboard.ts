import { notify } from '@/components/toasts'
import { t } from '@/lib/i18n'

/** Copies a text and says so. */
export async function copyText(text: string, done: string) {
  try {
    await navigator.clipboard.writeText(text)
    notify({ kind: 'success', title: done })
  } catch {
    notify({ kind: 'error', title: t('ui.copy_failed') })
  }
}
