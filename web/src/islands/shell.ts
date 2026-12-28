import type { Loader } from '@/islands/registry'

/** The header, on every page. */
export const shellIslands: Record<string, Loader> = {
  HeaderActions: () => import('@/components/header-actions').then((module) => module.default),
  SearchBox: () => import('@/components/search-box').then((module) => module.default),
}
