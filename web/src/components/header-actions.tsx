// The end of the header: language, theme, notifications, account. Replaces the plain "Sign in" link
// of the shell.
import { createEffect, createSignal, For, on, onMount, Show } from 'solid-js'
import { Asleep, Checkmark, Light, Notification as Bell } from '@/carbon/icons'
import { InlineLoading } from '@/carbon/layout'
import { Avatar } from '@/components/avatar'
import { Dropdown } from '@/components/dropdown'
import { LanguageFlag } from '@/components/language-flag'
import { languageHref, rememberLanguage } from '@/components/language'
import { items, latest, loadNotifications, markRead, startNotifications, unread } from '@/components/live-notifications'
import { NotificationList, notificationText } from '@/components/notification-list'
import { theme, toggleTheme } from '@/components/theme'
import { failureText, notify, notifyFailure } from '@/components/toasts'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'
import { isRtl, LOCALES } from '@/lib/locales'
import { href, signInHref, viewer } from '@/lib/viewer'

function LanguageMenu() {
  const current = LOCALES.find((entry) => entry.code === viewer.locale)
  return (
    <Dropdown data-kh-track="header.language" label={t('ui.header.language', { language: current?.nativeLabel ?? viewer.locale })} trigger={<LanguageFlag emoji={current?.flag} />} panelClass="kf-languages">
      {() => (
        <ul>
          <For each={LOCALES}>
            {(entry) => (
              <li>
                <a data-kh-track="header.language_choose" href={languageHref(entry.code)} hreflang={entry.code} aria-current={entry.code === viewer.locale ? 'true' : undefined} onClick={() => rememberLanguage(entry.code)}>
                  <LanguageFlag emoji={entry.flag} />
                  <span lang={entry.code} dir={isRtl(entry.code) ? 'rtl' : 'ltr'}>{entry.nativeLabel}</span>
                  <Show when={entry.code === viewer.locale}><Checkmark size={16} /></Show>
                </a>
              </li>
            )}
          </For>
        </ul>
      )}
    </Dropdown>
  )
}

function ThemeButton() {
  const label = () => (theme() === 'g100' ? t('ui.header.light') : t('ui.header.dark'))
  return (
    <button data-kh-track="header.theme" type="button" class="kf-header__action" aria-label={label()} title={label()} onClick={toggleTheme}>
      <Show when={theme() === 'g100'} fallback={<Asleep size={20} />}><Light size={20} /></Show>
    </button>
  )
}

function NotificationMenu() {
  const [failure, setFailure] = createSignal('')
  const load = () => {
    setFailure('')
    void loadNotifications().catch((error) => setFailure(failureText(error)))
  }
  const label = () => (unread() > 0 ? t('ui.header.notifications_unread', { count: unread() }) : t('ui.header.notifications'))
  onMount(startNotifications)
  createEffect(on(latest, (item) => {
    if (item && document.visibilityState === 'visible') notify({ kind: 'info', title: notificationText(item), subtitle: item.topic?.title })
  }, { defer: true }))
  return (
    <Dropdown data-kh-track="header.notifications"
      label={label()}
      onOpen={load}
      panelClass="kf-dropdown__panel--wide"
      trigger={<><Bell size={20} /><Show when={unread() > 0}><span class="kf-count" aria-hidden="true">{unread() > 99 ? '99+' : unread()}</span></Show></>}
    >
      {() => (
        <>
          <div class="kf-dropdown__head">
            <p>{t('ui.header.notifications')}</p>
            <Show when={unread() > 0}>
              <button data-kh-track="notification_menu.read_all" type="button" class="kf-link" onClick={() => void markRead().catch(notifyFailure)}>{t('ui.notifications.read_all')}</button>
            </Show>
          </div>
          <Show when={failure()}><p class="kf-quiet" role="alert">{failure()}</p></Show>
          <Show when={items()} fallback={<Show when={!failure()}><InlineLoading description={t('ui.loading')} /></Show>}>
            <Show when={items()!.length} fallback={<p class="kf-quiet">{t('ui.notifications.empty')}</p>}>
              <NotificationList items={items()!.slice(0, 8)} />
            </Show>
          </Show>
          <a data-kh-track="notification_menu.all" class="kf-dropdown__more" href={href('/notifications')}>{t('ui.notifications.all')}</a>
        </>
      )}
    </Dropdown>
  )
}

function AccountMenu() {
  const member = viewer.member!
  const signOut = async () => {
    try {
      await api('POST', '/auth/sign-out')
      location.reload()
    } catch (error) {
      notifyFailure(error)
    }
  }
  return (
    <Dropdown data-kh-track="header.account" label={t('ui.header.account', { name: member.handle })} class="kf-header__account" trigger={<Avatar author={member} class="kf-avatar--small" />}>
      {() => (
        <>
          <p class="kf-dropdown__name">{member.handle}</p>
          <ul class="kf-menu">
            <li><a data-kh-track="account_menu.profile" href={href(`/u/${member.handle}`)}>{t('ui.header.profile')}</a></li>
            <li><a data-kh-track="account_menu.bookmarks" href={href('/bookmarks')}>{t('ui.header.bookmarks')}</a></li>
            <li><a data-kh-track="account_menu.settings" href={href('/settings')}>{t('ui.header.settings')}</a></li>
            <Show when={member.role !== 'member'}><li><a data-kh-track="account_menu.staff" href={href('/staff')}>{t('ui.header.staff')}</a></li></Show>
            <li><a data-kh-track="account_menu.dashboard" href={viewer.dashOrigin}>{t('shell.dashboard')}</a></li>
            <li><button data-kh-track="account_menu.sign_out" type="button" onClick={signOut}>{t('ui.header.sign_out')}</button></li>
          </ul>
        </>
      )}
    </Dropdown>
  )
}

/** Marks the page being read in the main menu, which is the same HTML on every page. */
function markCurrentPage() {
  for (const link of document.querySelectorAll<HTMLAnchorElement>('.kf-nav a')) {
    if (link.origin === location.origin && !link.hash && link.pathname === location.pathname) link.setAttribute('aria-current', 'page')
  }
}

export default function HeaderActions() {
  onMount(markCurrentPage)
  return (
    <>
      <LanguageMenu />
      <ThemeButton />
      <Show
        when={viewer.signedIn}
        fallback={<a data-kh-track="header.sign_in" class="kf-button kf-button--small" href={signInHref()}>{t('shell.sign_in')}</a>}
      >
        <Show when={viewer.member} fallback={<a data-kh-track="header.choose_name" class="kf-button kf-button--small" href={href('/welcome')}>{t('ui.header.choose_name')}</a>}>
          <NotificationMenu />
          <AccountMenu />
        </Show>
      </Show>
    </>
  )
}
