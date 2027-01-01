import { Show, type JSX } from 'solid-js'
import { Chat } from '@/carbon/icons'
import { Avatar } from '@/components/avatar'
import { DateText } from '@/components/date'
import { topicHref } from '@/components/links'
import { t } from '@/lib/i18n'
import type { TopicSummary } from '@/lib/types'
import { href } from '@/lib/viewer'

/** A line of a topic list, as `topic_row` in server/src/content/views.rs, for the pages the browser fills. */
export function TopicRow(props: { topic: TopicSummary; actions?: JSX.Element }) {
  const { topic } = props
  return (
    <li class="kf-row">
      <Avatar author={topic.author} />
      <div class="kf-row__body">
        <h2 class="kf-row__title" lang={topic.language} dir="auto"><a data-kh-track="topic_row.title" href={topicHref(topic)}>{topic.title}</a></h2>
        <div class="kf-row__meta">
          <Show when={topic.solved}><span class="kf-dot kf-dot--success">{t('ui.state.solved')}</span></Show>
          <a data-kh-track="topic_row.category" class="kf-row__category" href={href(`/c/${topic.category.slug}`)}>{topic.category.name}</a>
          <a data-kh-track="topic_row.handle" href={href(`/u/${topic.author.handle}`)}>{topic.author.handle}</a>
          <DateText at={topic.lastActivityAt} />
          <span class="kf-stat"><Chat /><span class="cds--visually-hidden">{t('ui.stat.replies')}: </span>{topic.replyCount}</span>
        </div>
      </div>
      <Show when={props.actions}><div class="kf-row__stats">{props.actions}</div></Show>
    </li>
  )
}
