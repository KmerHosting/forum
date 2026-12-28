import type { Loader } from '@/islands/registry'

/** The member's own pages. */
export const memberIslands: Record<string, Loader> = {
  Bookmarks: () => import('@/components/bookmarks').then((module) => module.default),
  NotificationsPanel: () => import('@/components/notifications-panel').then((module) => module.default),
  SettingsPanel: () => import('@/components/settings-panel').then((module) => module.default),
  Welcome: () => import('@/components/welcome').then((module) => module.default),
}
