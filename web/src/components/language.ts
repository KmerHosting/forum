// The language of the interface: the cookie the website and the dashboard share, then the same
// page in that language.
import { localeCookie, type KmerLocale } from '@/lib/locales'
import { href, viewer } from '@/lib/viewer'

/** The current page in another language. */
export function languageHref(locale: KmerLocale): string {
  return `${href(viewer.path, locale)}${location.search}${location.hash}`
}

export function rememberLanguage(locale: KmerLocale) {
  const shared = location.hostname.endsWith('.kmerhosting.com') ? '.kmerhosting.com' : undefined
  let cookie = localeCookie(locale, shared)
  if (location.protocol !== 'https:') cookie = cookie.replace('; Secure', '')
  document.cookie = cookie
}
