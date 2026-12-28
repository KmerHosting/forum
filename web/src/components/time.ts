// Dates in the visitor's language, always in UTC with AM and PM. Recent ones are relative, with the
// full date on hover.
import { viewer } from '@/lib/viewer'

const MINUTE = 60_000
const HOUR = 60 * MINUTE
const DAY = 24 * HOUR

export function fullDate(at: Date, locale: string = viewer.locale): string {
  const text = new Intl.DateTimeFormat(locale, { year: 'numeric', month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit', hour12: true, timeZone: 'UTC' }).format(at)
  return `${text} UTC`
}

/** "5 minutes ago" for the last seven days, then the day. */
export function shortDate(at: Date, now: Date = new Date(), locale: string = viewer.locale): string {
  const age = now.getTime() - at.getTime()
  if (age > 7 * DAY || age < -MINUTE) {
    const sameYear = at.getUTCFullYear() === now.getUTCFullYear()
    return new Intl.DateTimeFormat(locale, { month: 'short', day: 'numeric', ...(sameYear ? {} : { year: 'numeric' }), timeZone: 'UTC' }).format(at)
  }
  const relative = new Intl.RelativeTimeFormat(locale, { numeric: 'auto', style: 'short' })
  if (age < MINUTE) return relative.format(0, 'second')
  if (age < HOUR) return relative.format(-Math.floor(age / MINUTE), 'minute')
  if (age < DAY) return relative.format(-Math.floor(age / HOUR), 'hour')
  return relative.format(-Math.floor(age / DAY), 'day')
}

/** Rewrites the dates the server wrote (page::time_tag). */
export function enhanceTimes(root: ParentNode, now: Date = new Date()) {
  for (const element of root.querySelectorAll<HTMLTimeElement>('time[data-kh-time]')) {
    const at = new Date(element.dateTime)
    if (Number.isNaN(at.getTime())) continue
    element.textContent = shortDate(at, now)
    element.title = fullDate(at)
  }
}
