import { notify } from '@/components/toasts'
import { t } from '@/lib/i18n'

/** Placeholder until the staff part brings the report dialog. */
export function openReport(_postId: number) {
  notify({ kind: 'info', title: t('error.unavailable') })
}
