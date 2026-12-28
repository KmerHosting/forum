// The review queue. On a phone the two buttons are wide; with a keyboard A approves, R rejects and
// J or K go to the next or previous post.
import { createSignal, For, onCleanup, onMount, Show } from 'solid-js'
import { Button } from '@/carbon'
import { api } from '@/lib/api'
import { t, tOr } from '@/lib/i18n'
import { openAddressBan } from '@/staff/address-ban'
import type { Review, Reviews as Data } from '@/staff/types'
import { AuthorLine, createDialog, createLoad, createNotice, Empty, Failure, failureText, Loaded, number, PostPlace, PostText, postHref } from '@/staff/ui'

const PRESETS = ['advertising', 'unclear', 'wrong_place', 'private_data', 'rules']

export default function ReviewQueue() {
  const load = createLoad<Data>(() => '/staff/reviews')
  const [busy, setBusy] = createSignal<number>()
  const [error, setError] = createSignal('')
  const dialog = createDialog()
  const notice = createNotice()
  let list: HTMLOListElement | undefined
  const items = () => load.data()?.items ?? []
  const articles = () => Array.from(list?.querySelectorAll<HTMLElement>('[data-review]') ?? [])

  /** Takes a decided post out and puts the focus on the one that takes its place. */
  const done = async (review: Review, text: string) => {
    const at = items().indexOf(review)
    load.setData((data) => data && { total: Math.max(0, data.total - 1), items: data.items.filter((item) => item !== review) })
    notice.say(text)
    if (!items().length && (load.data()?.total ?? 0) > 0) await load.load()
    const rest = articles()
    rest[Math.min(at, rest.length - 1)]?.focus()
  }
  const approve = async (review: Review) => {
    if (busy()) return
    setBusy(review.post.id)
    setError('')
    try {
      await api('POST', `/staff/reviews/${review.post.id}`, { decision: 'approve' })
      await done(review, t('moderation.review.approved'))
    } catch (failure) {
      setError(failureText(failure))
    } finally {
      setBusy(undefined)
    }
  }
  const reject = (review: Review) =>
    dialog.show({
      title: t('moderation.review.reject_title'),
      text: t('moderation.review.reject_text'),
      confirm: t('moderation.review.reject'),
      danger: true,
      reason: 'required',
      presets: PRESETS.map((name) => t(`moderation.preset.${name}`)),
      run: async (reason) => {
        await api('POST', `/staff/reviews/${review.post.id}`, { decision: 'reject', reason })
        await done(review, t('moderation.review.rejected'))
      },
    })
  const more = async () => {
    const last = items().at(-1)
    if (!last) return
    try {
      const next = await api<Data>('GET', `/staff/reviews?after=${last.id}`)
      load.setData((data) => data && { total: next.total, items: [...data.items, ...next.items] })
    } catch (failure) {
      setError(failureText(failure))
    }
  }
  const keys = (event: KeyboardEvent) => {
    const target = event.target as HTMLElement
    if (event.ctrlKey || event.metaKey || event.altKey || dialog.open() || target.closest('input, textarea, select, [contenteditable]')) return
    const all = articles()
    const at = all.findIndex((article) => article.contains(document.activeElement))
    const key = event.key.toLowerCase()
    if (key === 'j' || key === 'k') all[at < 0 ? 0 : Math.min(all.length - 1, Math.max(0, at + (key === 'j' ? 1 : -1)))]?.focus()
    else if (at >= 0 && key === 'a') void approve(items()[at])
    else if (at >= 0 && key === 'r') reject(items()[at])
    else return
    event.preventDefault()
  }
  onMount(() => document.addEventListener('keydown', keys))
  onCleanup(() => document.removeEventListener('keydown', keys))

  return (
    <>
      {notice.view}
      <Failure text={error()} />
      <Loaded load={load}>
        {() => (
          <Show when={items().length} fallback={<Empty title={t('moderation.review.empty')} text={t('moderation.review.empty_text')} />}>
            <p class="kf-staff-meta"><span>{t('moderation.review.waiting', { count: number(load.data()!.total) })}</span><span class="kf-staff-keys">{t('moderation.review.keys')}</span></p>
            <ol class="kf-staff-list" ref={list}>
              <For each={items()}>
                {(review) => (
                  <li>
                    <article class="kf-staff-item" data-review tabindex="-1" aria-label={review.post.topic.title}>
                      <h2><a class="kf-link" href={postHref(review.post.topic.id, review.post.position)}>{review.post.topic.title}</a></h2>
                      <PostPlace post={review.post} />
                      <ul class="kf-staff-reasons">
                        <For each={review.reasons}>{(reason) => <li>{tOr(`moderation.hold.${reason}`, reason)}</li>}</For>
                        <For each={review.reports}>{(report) => <li>{t('moderation.review.report', { reason: t(`moderation.reason.${report.reason}`), note: report.note })}</li>}</For>
                      </ul>
                      <PostText post={review.post} />
                      <AuthorLine author={review.author} history={review.history} />
                      <div class="kf-staff-actions">
                        <Button size="md" disabled={busy() !== undefined} onClick={() => void approve(review)}>{t('moderation.review.approve')}</Button>
                        <Button size="md" kind="danger--tertiary" disabled={busy() !== undefined} onClick={() => reject(review)}>{t('moderation.review.reject')}</Button>
                        <Button size="md" kind="ghost" disabled={busy() !== undefined} onClick={() => void openAddressBan(dialog, review.post.id, notice.say)}>{t('moderation.address.ban')}</Button>
                      </div>
                    </article>
                  </li>
                )}
              </For>
            </ol>
            <Show when={load.data()!.total > items().length}><Button kind="tertiary" onClick={() => void more()}>{t('moderation.more')}</Button></Show>
          </Show>
        )}
      </Loaded>
      {dialog.view}
    </>
  )
}
