// Browser entry: loads the texts of the page's language, then mounts the islands of the page.
import './styles/index'
import { mountIslands } from '@/islands/mount'
import { setMessages } from '@/lib/i18n'
import { installStaleReload } from '@/lib/stale-reload'
import { viewer } from '@/lib/viewer'

installStaleReload()

async function start() {
  const link = document.querySelector<HTMLLinkElement>('link[data-kh-messages]')
  if (link) {
    const response = await fetch(link.href)
    if (response.ok) setMessages((await response.json()) as Record<string, string>)
  }
  document.documentElement.dataset.locale = viewer.locale
  await mountIslands()
}

void start()
