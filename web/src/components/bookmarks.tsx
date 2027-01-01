// The page "Bookmarks". The server gives the first page of topics with the page itself.
import { createSignal, For, onMount, Show } from 'solid-js'
import { Button } from '@/carbon/button'
import { Bookmark } from '@/carbon/icons'
import { InlineLoading } from '@/carbon/layout'
import { EmptyBox, FailureBox } from '@/components/empty-box'
import { SignInNote } from '@/components/sign-in-note'
import { failureText, notify, notifyFailure } from '@/components/toasts'
import { TopicRow } from '@/components/topic-row'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'
import type { Paging, TopicSummary } from '@/lib/types'
import { viewer } from '@/lib/viewer'

export default function Bookmarks(props: { topics?: TopicSummary[]; page?: Paging }) {
  const [topics, setTopics] = createSignal<TopicSummary[] | null>(props.topics ?? null)
  const [page, setPage] = createSignal<Paging | null>(props.page ?? null)
  const [busy, setBusy] = createSignal(false)
  const [failure, setFailure] = createSignal('')
  const load = async (number: number) => {
    setBusy(true)
    setFailure('')
    try {
      const answer = await api<{ topics: TopicSummary[]; page: Paging }>('GET', `/topics?bookmarked=1&page=${number}`)
      setTopics((all) => [...(number > 1 ? all ?? [] : []), ...answer.topics])
      setPage(answer.page)
    } catch (error) {
      setFailure(failureText(error))
    } finally {
      setBusy(false)
    }
  }
  const remove = async (topic: TopicSummary) => {
    try {
      await api('PUT', `/topics/${topic.id}/bookmark`, { on: false })
      setTopics((all) => all && all.filter((item) => item.id !== topic.id))
      notify({ kind: 'success', title: t('ui.bookmark.removed') })
    } catch (error) {
      notifyFailure(error)
    }
  }
  onMount(() => { if (viewer.member && !topics()) void load(1) })
  return (
    <Show when={viewer.member} fallback={<SignInNote refusal={viewer.signedIn ? 'handle_required' : 'sign_in_required'} />}>
      <Show when={failure()}><Show when={topics()} fallback={<FailureBox text={failure()} onRetry={() => void load(1)} />}><p class="kf-quiet" role="alert">{failure()}</p></Show></Show>
      <Show when={topics()} fallback={<Show when={busy()}><InlineLoading description={t('ui.loading')} /></Show>}>
        <Show when={topics()!.length} fallback={<EmptyBox icon={Bookmark} title={t('ui.bookmark.empty_title')} text={t('ui.bookmark.empty_text')} />}>
          <ul class="kf-rows">
            <For each={topics()}>{(topic) => <TopicRow topic={topic} actions={<Button data-kh-track="bookmarks.remove" kind="ghost" size="sm" onClick={() => void remove(topic)}>{t('ui.remove')}</Button>} />}</For>
          </ul>
          <Show when={page() && page()!.page < page()!.pages}>
            <div class="kf-actions"><Button data-kh-track="bookmarks.more" kind="tertiary" size="sm" disabled={busy()} onClick={() => void load(page()!.page + 1)}>{t('ui.more')}</Button></div>
          </Show>
        </Show>
      </Show>
    </Show>
  )
}
