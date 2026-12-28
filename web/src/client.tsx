// Browser entry: loads the texts of the page's language, then mounts the islands of the page.
import './styles/index'
import { render } from 'solid-js/web'
import { islands } from '@/islands/registry'
import { setMessages } from '@/lib/i18n'
import { installStaleReload } from '@/lib/stale-reload'
import { viewer } from '@/lib/viewer'

installStaleReload()

export async function mountIslands(root: ParentNode = document) {
  const elements = Array.from(root.querySelectorAll<HTMLElement>('kh-island:not([data-mounted])'))
  await Promise.all(
    elements.map(async (element) => {
      element.dataset.mounted = ''
      const load = islands[element.dataset.name ?? '']
      if (!load) return
      try {
        const Comp = await load()
        const props = JSON.parse(element.dataset.props || '{}') as Record<string, unknown>
        element.replaceChildren()
        render(() => <Comp {...props} />, element)
      } catch (error) {
        console.error(`Island ${element.dataset.name} failed to start`, error)
      }
    }),
  )
}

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
