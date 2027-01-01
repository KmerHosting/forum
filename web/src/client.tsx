// Browser entry: loads the texts of the page's language, then mounts the islands of the page.
import './styles/index'
import { render } from 'solid-js/web'
import { mountIslands } from '@/islands/mount'
import { setMessages } from '@/lib/i18n'
import { openPreferences } from '@/lib/privacy'
import { installStaleReload } from '@/lib/stale-reload'
import { installUsageStatistics } from '@/lib/usage'
import { viewer } from '@/lib/viewer'

installStaleReload()
installUsageStatistics()

/** "Manage cookies" of the footer: a link to the policy, which opens the settings here. */
document.addEventListener('click', (event) => {
  if (event.ctrlKey || event.metaKey || event.shiftKey || !(event.target instanceof Element) || !event.target.closest('[data-kh-cookies]')) return
  event.preventDefault()
  openPreferences()
})

async function start() {
  const link = document.querySelector<HTMLLinkElement>('link[data-kh-messages]')
  if (link) {
    const response = await fetch(link.href)
    if (response.ok) setMessages((await response.json()) as Record<string, string>)
  }
  document.documentElement.dataset.locale = viewer.locale
  const { default: PrivacyCenter } = await import('@/components/privacy-choices')
  render(() => <PrivacyCenter />, document.body.appendChild(document.createElement('div')))
  await mountIslands()
}

void start()
