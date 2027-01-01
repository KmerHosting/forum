// Usage statistics of the forum: one fixed key per page and per control, listed in
// docs/tracking-registry.json. Without the audience choice nothing is counted, and a page that has no
// key here is never measured. No member, topic, tag, search or typed text is ever a key.
import { installConsent } from '@/lib/consent'
import { installUsage } from '@/lib/usage-events'
import { viewer } from '@/lib/viewer'

export const WEBSITE = 'https://kmerhosting.com'

/** Key of each address. Null: excluded on purpose. ":id" stands for any part. */
export const PATH_ROUTES: Record<string, string | null> = {
  '/': 'home',
  '/c/:id': 'category',
  '/tags': 'tags',
  '/tags/:id': 'tag',
  '/ideas': 'ideas',
  '/topics/:id': 'topic',
  '/topics/:id/:id': 'topic',
  '/u/:id': 'profile',
  '/search': 'search',
  '/rules': 'rules',
  '/welcome': 'welcome',
  '/new': 'new_topic',
  '/bookmarks': 'bookmarks',
  '/notifications': 'notifications',
  '/settings': 'settings',
  '/staff': null,
  '/staff/:id': null,
}

export function routeOfPath(address: string): string | null {
  const path = address.replace(/[?#].*$/, '').replace(/\/+$/, '') || '/'
  if (path in PATH_ROUTES) return PATH_ROUTES[path] ?? null
  const found = Object.keys(PATH_ROUTES).find((route) => route.includes(':') && new RegExp(`^${route.replace(/:id/g, '[^/]+')}$`).test(path))
  return found ? (PATH_ROUTES[found] ?? null) : null
}

export function installUsageStatistics() {
  installUsage({ surface: 'forum', apiOrigin: WEBSITE, locale: () => viewer.locale, route: () => routeOfPath(viewer.path) })
  void installConsent(WEBSITE)
}
