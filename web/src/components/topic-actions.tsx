// Beside a topic's title: follow, bookmark, share.
import { createSignal, Show } from 'solid-js'
import { Bookmark, BookmarkFilled, Share } from '@/carbon/icons'
import { copyText } from '@/components/clipboard'
import FollowButton from '@/components/follow-button'
import { notifyFailure } from '@/components/toasts'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'
import type { Topic } from '@/lib/types'
import { viewer } from '@/lib/viewer'

export default function TopicActions(props: { topic: Topic }) {
  const [saved, setSaved] = createSignal(props.topic.bookmarked)
  const bookmark = async () => {
    const next = !saved()
    setSaved(next)
    try {
      await api('PUT', `/topics/${props.topic.id}/bookmark`, { on: next })
    } catch (error) {
      setSaved(!next)
      notifyFailure(error)
    }
  }
  const share = async () => {
    // One address whatever the language of the interface.
    const url = `${location.origin}/topics/${props.topic.id}/${props.topic.slug}`
    if (navigator.share && matchMedia('(pointer: coarse)').matches) {
      await navigator.share({ title: props.topic.title, url }).catch(() => {})
      return
    }
    await copyText(url, t('ui.topic.link_copied'))
  }
  return (
    <div class="kf-actions">
      <Show when={viewer.member}>
        <FollowButton type="topic" id={props.topic.id} on={props.topic.following} />
        <button data-kh-track="topic_actions.bookmark" type="button" class="kf-button kf-button--quiet" onClick={() => void bookmark()}>
          <Show when={saved()} fallback={<Bookmark />}><BookmarkFilled /></Show>
          {saved() ? t('ui.bookmark.on') : t('ui.bookmark.off')}
        </button>
      </Show>
      <button data-kh-track="topic_actions.share" type="button" class="kf-button kf-button--quiet" onClick={() => void share()}><Share />{t('ui.topic.share')}</button>
    </div>
  )
}
