// The visitor, written by the server in <script type="application/json" id="kh-viewer">
// (server/src/page.rs, viewer_json).
import { normalizeLocale, type KmerLocale } from '@/lib/locales'

export type ViewerMember = {
  handle: string
  avatar: string | null
  role: 'member' | 'moderator' | 'admin'
  trustLevel: number
  suspended: boolean
  emailVerified: boolean
  rulesAccepted: boolean
  unread: number
}

export type Viewer = {
  locale: KmerLocale
  /** Path without the language prefix. */
  path: string
  theme: 'white' | 'g100'
  signedIn: boolean
  csrf: string | null
  /** Signed in with the second step (needed for staff work). */
  mfa: boolean
  turnstileSiteKey: string | null
  dashOrigin: string
  member: ViewerMember | null
}

const nobody: Viewer = { locale: 'en', path: '/', theme: 'white', signedIn: false, csrf: null, mfa: false, turnstileSiteKey: null, dashOrigin: 'https://dash.kmerhosting.com', member: null }

function read(): Viewer {
  if (typeof document === 'undefined') return nobody
  try {
    const data = JSON.parse(document.getElementById('kh-viewer')?.textContent || '{}') as Partial<Viewer>
    return { ...nobody, ...data, locale: normalizeLocale(data.locale) ?? 'en' }
  } catch {
    return nobody
  }
}

export const viewer: Viewer = read()

/** A link of the forum in the page's language. */
export function href(path: string, locale: KmerLocale = viewer.locale): string {
  if (locale === 'en') return path
  return path === '/' ? `/${locale}` : `/${locale}${path}`
}

/** Where "Sign in" goes: back to the current page afterwards. */
export function signInHref(): string {
  const here = typeof location === 'undefined' ? '/' : location.pathname + location.search
  return `/auth/start?return_to=${encodeURIComponent(here)}`
}
