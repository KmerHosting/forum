// The theme is a cookie the server reads, so a page never flashes in the other one.
import { createSignal } from 'solid-js'
import { viewer } from '@/lib/viewer'

export type Theme = 'white' | 'g100'
export const THEME_COOKIE = 'kh_forum_theme'

const [theme, setSignal] = createSignal<Theme>(viewer.theme)
export { theme }

export function setTheme(next: Theme) {
  setSignal(next)
  document.documentElement.dataset.carbonTheme = next
  const secure = location.protocol === 'https:' ? '; Secure' : ''
  document.cookie = `${THEME_COOKIE}=${next}; Path=/; Max-Age=31536000; SameSite=Lax${secure}`
}

export const toggleTheme = () => setTheme(theme() === 'g100' ? 'white' : 'g100')
