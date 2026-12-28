// The page "Notifications".
import { createSignal, onMount, Show } from 'solid-js'
import { Button } from '@/carbon/button'
import { InlineLoading } from '@/carbon/layout'
import { items, loadNotifications, markRead, startNotifications, unread } from '@/components/live-notifications'
import { NotificationList } from '@/components/notification-list'
import { SignInNote } from '@/components/sign-in-note'
import { failureText, notifyFailure } from '@/components/toasts'
import { t } from '@/lib/i18n'
import { href, viewer } from '@/lib/viewer'

const SHORT_PAGE = 10

export default function NotificationsPanel() {
  const [failure, setFailure] = createSignal('')
  const [busy, setBusy] = createSignal(false)
  const [more, setMore] = createSignal(false)
  const load = async (next: boolean) => {
    setBusy(true)
    setFailure('')
    try {
      // A short page is the last one.
      setMore((await loadNotifications(next)) >= SHORT_PAGE)
    } catch (error) {
      setFailure(failureText(error))
    } finally {
      setBusy(false)
    }
  }
  onMount(() => {
    if (!viewer.member) return
    startNotifications()
    void load(false)
  })
  return (
    <Show when={viewer.member} fallback={<SignInNote refusal={viewer.signedIn ? 'handle_required' : 'sign_in_required'} />}>
      <div class="kf-toolbar">
        <a class="kf-link" href={href('/settings')}>{t('ui.notifications.settings')}</a>
        <Show when={unread() > 0}><Button kind="ghost" size="sm" onClick={() => void markRead().catch(notifyFailure)}>{t('ui.notifications.read_all')}</Button></Show>
      </div>
      <Show when={failure()}><p class="kf-quiet" role="alert">{failure()}</p></Show>
      <Show when={items()} fallback={<Show when={busy()}><InlineLoading description={t('ui.loading')} /></Show>}>
        <Show when={items()!.length} fallback={<div class="kf-empty"><h2>{t('ui.notifications.empty')}</h2><p>{t('ui.notifications.empty_text')}</p></div>}>
          <NotificationList items={items()!} />
          <Show when={more()}><div class="kf-actions"><Button kind="tertiary" size="sm" disabled={busy()} onClick={() => void load(true)}>{t('ui.more')}</Button></div></Show>
        </Show>
      </Show>
    </Show>
  )
}
