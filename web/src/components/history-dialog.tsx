// The versions of an edited post, each compared with the one before.
import { createMemo, createResource, createSignal, For, Show } from 'solid-js'
import { ComposedModal, ModalBody, ModalHeader } from '@/carbon/modal'
import { InlineLoading } from '@/carbon/layout'
import { DateText } from '@/components/date'
import { diffLines } from '@/components/diff'
import { fullDate } from '@/components/time'
import { SelectField } from '@/components/select-field'
import { failureText } from '@/components/toasts'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'
import type { Author } from '@/lib/types'

type Revision = { editor: Author | null; createdAt: string; title: string | null; body: string }
type Source = { body: string; title?: string | null }
export type Change = { editor: Author | null; at: string; titleBefore: string | null; titleAfter: string | null; before: string; after: string }

/** A revision is the text before an edit and who made that edit; the last edit led to the current
 *  text. The newest change comes first. */
export function changesOf(revisions: Revision[], current: Source): Change[] {
  const sorted = [...revisions].sort((a, b) => a.createdAt.localeCompare(b.createdAt))
  return sorted
    .map((revision, index) => {
      const next = sorted[index + 1] ?? { title: current.title ?? null, body: current.body }
      return { editor: revision.editor, at: revision.createdAt, titleBefore: revision.title, titleAfter: next.title, before: revision.body, after: next.body }
    })
    .reverse()
}

export function HistoryDialog(props: { postId: number; onClose: () => void }) {
  const [chosen, setChosen] = createSignal(0)
  const [data] = createResource(async () => {
    const [revisions, source] = await Promise.all([api<Revision[]>('GET', `/posts/${props.postId}/history`), api<Source>('GET', `/posts/${props.postId}/source`)])
    return changesOf(revisions, source)
  })
  const change = createMemo(() => (data.error ? undefined : data()?.[chosen()]))
  return (
    <ComposedModal data-kh-notrack open onClose={props.onClose} size="lg" aria-label={t('ui.history.title')}>
      <ModalHeader title={t('ui.history.title')} iconDescription={t('ui.close')} />
      <ModalBody>
        <Show when={!data.error} fallback={<p role="alert">{failureText(data.error)}</p>}>
          <Show when={!data.loading} fallback={<InlineLoading description={t('ui.loading')} />}>
            <Show when={change()} fallback={<p>{t('ui.history.empty')}</p>}>
              <Show when={(data()?.length ?? 0) > 1}>
                <SelectField data-kh-track="history_dialog.version"
                  id="kf-history-version"
                  labelText={t('ui.history.version')}
                  value={String(chosen())}
                  options={data()!.map((item, index) => ({ value: String(index), text: fullDate(new Date(item.at)) }))}
                  onChoose={(value) => setChosen(Number(value))}
                />
              </Show>
              <p class="kf-quiet">
                {t('ui.history.by', { name: change()!.editor?.handle ?? t('ui.notification.someone') })}{' '}<DateText at={change()!.at} />
              </p>
              <Show when={change()!.titleBefore !== null && change()!.titleAfter !== null && change()!.titleBefore !== change()!.titleAfter}>
                <Diff before={change()!.titleBefore!} after={change()!.titleAfter!} />
              </Show>
              <Diff before={change()!.before} after={change()!.after} />
            </Show>
          </Show>
        </Show>
      </ModalBody>
    </ComposedModal>
  )
}

function Diff(props: { before: string; after: string }) {
  const lines = createMemo(() => diffLines(props.before, props.after))
  return (
    <div class="kf-diff" dir="auto">
      <For each={lines()}>
        {(line) => (
          <div class={`kf-diff__line kf-diff__line--${line.kind}`}>
            <Show when={line.kind !== 'same'}><span class="cds--visually-hidden">{line.kind === 'added' ? t('ui.history.added') : t('ui.history.removed')} </span></Show>
            <For each={line.pieces}>{(piece) => (piece.kind === 'same' ? piece.text : piece.kind === 'added' ? <ins>{piece.text}</ins> : <del>{piece.text}</del>)}</For>
          </div>
        )}
      </For>
    </div>
  )
}
