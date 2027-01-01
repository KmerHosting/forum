// One notification as a line: who, what, where, when. Used by the panel of the header and the page.
import { For, Show } from 'solid-js'
import { Badge, Bullhorn, Chat, CheckmarkOutline, Favorite, Idea, Information, ThumbsUp } from '@/carbon/icons'
import type { CarbonIcon } from '@/carbon/icon'
import { Avatar } from '@/components/avatar'
import { DateText } from '@/components/date'
import { topicHref } from '@/components/links'
import { markRead } from '@/components/live-notifications'
import { notifyFailure } from '@/components/toasts'
import { t, tOr } from '@/lib/i18n'
import type { Notification, NotificationKind } from '@/lib/types'
import { href } from '@/lib/viewer'

const ICONS: Partial<Record<NotificationKind, CarbonIcon>> = {
  reply: Chat, mention: Chat, quote: Chat, new_topic: Chat, solution: CheckmarkOutline, reaction: Favorite, vote: ThumbsUp,
  badge: Badge, idea_status: Idea, staff: Bullhorn,
}

const text = (value: unknown) => (typeof value === 'string' ? value : '')

/** Badge and idea names have their own texts; `data` only carries their codes. */
export function notificationText(item: Notification): string {
  const name = item.actor?.handle ?? t('ui.notification.someone')
  const badge = text(item.data.slug)
  // Votes and reactions on one post are counted in one notification.
  const others = typeof item.data.count === 'number' ? item.data.count - 1 : 0
  const status = text(item.data.status)
  switch (item.kind) {
    case 'badge': return t('ui.notification.badge', { badge: tOr(`badge.${badge}.name`, badge) })
    case 'idea_status': return t('ui.notification.idea_status', { status: tOr(`ui.idea.${status}`, status) })
    case 'reaction': return others > 0 ? t('ui.notification.reaction_more', { name, count: others }) : t('ui.notification.reaction', { name })
    case 'vote': return others > 0 ? t('ui.notification.vote_more', { count: others + 1 }) : t('ui.notification.vote')
    case 'sanction':
      if (item.data.kind === 'lifted') return t('ui.notification.sanction_lifted')
      return text(item.data.reason) ? t('ui.notification.sanction_reason', { reason: text(item.data.reason) }) : t('ui.notification.sanction')
    case 'post_rejected': return text(item.data.reason) ? t('ui.notification.post_rejected_reason', { reason: text(item.data.reason) }) : t('ui.notification.post_rejected')
    case 'staff':
      if (item.data.role === 'member') return t('ui.notification.role_member')
      if (item.data.role === 'moderator' || item.data.role === 'admin') return t('ui.notification.role_staff')
      return t('ui.notification.staff')
    default: return t(`ui.notification.${item.kind}`, { name })
  }
}

export function notificationHref(item: Notification): string | null {
  if (!item.topic) return item.kind === 'badge' ? href('/settings') : null
  return topicHref(item.topic, item.position)
}

function Line(props: { item: Notification }) {
  const Icon = ICONS[props.item.kind] ?? Information
  const content = () => (
    <>
      <span class="kf-notification__mark">
        <Show when={props.item.actor} fallback={<Icon size={20} />}><Avatar author={props.item.actor!} /></Show>
      </span>
      <span class="kf-notification__text">
        <span>{notificationText(props.item)}</span>
        <Show when={props.item.topic}><strong dir="auto">{props.item.topic!.title}</strong></Show>
        <DateText at={props.item.createdAt} />
      </span>
      <Show when={!props.item.read}><span class="kf-dot kf-dot--info"><span class="cds--visually-hidden">{t('ui.notifications.new')}</span></span></Show>
    </>
  )
  const target = () => notificationHref(props.item)
  const read = () => { if (!props.item.read) void markRead([props.item.id]).catch(notifyFailure) }
  return (
    <li>
      <Show when={target()} fallback={<button data-kh-track="notification_list.mark_read" type="button" class="kf-notification" onClick={read}>{content()}</button>}>
        <a data-kh-track="notification_list.open" class="kf-notification" href={target()!} onClick={read}>{content()}</a>
      </Show>
    </li>
  )
}

export function NotificationList(props: { items: Notification[] }) {
  return <ul class="kf-notifications"><For each={props.items}>{(item) => <Line item={item} />}</For></ul>
}
