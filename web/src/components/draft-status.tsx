import { Show } from 'solid-js'
import type { DraftStatus } from '@/components/drafts'
import { t } from '@/lib/i18n'

/** What happened to the draft, and the way to throw a restored one away. */
export function DraftNote(props: { status: DraftStatus; onDiscard: () => void }) {
  return (
    <p class="kf-draft" aria-live="polite">
      <Show when={props.status !== 'idle'}>
        {t(`ui.draft.${props.status}`)}
        <Show when={props.status === 'restored'}>{' '}<button data-kh-track="draft_note.discard" type="button" class="kf-link" onClick={() => props.onDiscard()}>{t('ui.draft.discard')}</button></Show>
      </Show>
    </p>
  )
}
