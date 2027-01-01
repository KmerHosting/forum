import { createSignal } from 'solid-js'
import { Notification, NotificationFilled } from '@/carbon/icons'
import { notifyFailure } from '@/components/toasts'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'

/** Follows a topic, a category or a member: their news arrive in the notifications. */
export default function FollowButton(props: { type: 'topic' | 'category' | 'member'; id: string | number; on: boolean }) {
  const [on, setOn] = createSignal(props.on)
  const [busy, setBusy] = createSignal(false)
  const toggle = async () => {
    const next = !on()
    setBusy(true)
    setOn(next)
    try {
      await api('PUT', `/follows/${props.type}/${encodeURIComponent(props.id)}`, { on: next })
    } catch (error) {
      setOn(!next)
      notifyFailure(error)
    } finally {
      setBusy(false)
    }
  }
  return (
    <button data-kh-track="follow_button.toggle" type="button" class="kf-button kf-button--quiet" disabled={busy()} onClick={toggle}>
      {on() ? <NotificationFilled /> : <Notification />}
      {on() ? t('ui.follow.on') : t('ui.follow.off')}
    </button>
  )
}
