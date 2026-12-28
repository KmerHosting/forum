import { expect, it } from 'vitest'
import { enhanceTimes, fullDate, shortDate } from '@/components/time'

const now = new Date('2026-12-28T18:35:00Z')
const spaces = (text: string) => text.replace(/\s/g, ' ')

it('writes full dates in UTC with AM and PM, whatever the language', () => {
  expect(spaces(fullDate(now, 'en'))).toBe('Dec 28, 2026, 6:35 PM UTC')
  expect(spaces(fullDate(now, 'fr'))).toContain('6:35 PM UTC')
  expect(fullDate(now, 'de')).toMatch(/UTC$/)
})
it('is relative for a week, then a day, with the year when it is another one', () => {
  expect(shortDate(new Date(now.getTime() - 5 * 60_000), now, 'en')).toBe('5 min. ago')
  expect(shortDate(new Date(now.getTime() - 3 * 3_600_000), now, 'en')).toBe('3 hr. ago')
  expect(shortDate(new Date(now.getTime() - 26 * 3_600_000), now, 'en')).toBe('yesterday')
  expect(shortDate(new Date('2026-12-01T10:00:00Z'), now, 'en')).toBe('Dec 1')
  expect(shortDate(new Date('2025-12-01T10:00:00Z'), now, 'en')).toBe('Dec 1, 2025')
})
it('does not call the future past', () => {
  expect(shortDate(new Date('2027-01-05T10:00:00Z'), now, 'en')).toBe('Jan 5, 2027')
})
it('rewrites the dates of the page and leaves a broken one alone', () => {
  document.body.innerHTML = '<time datetime="2026-12-28T18:30:00Z" data-kh-time>x</time><time datetime="nope" data-kh-time>as it was</time>'
  enhanceTimes(document, now)
  const [good, bad] = document.querySelectorAll('time')
  expect(good.textContent).toBe('5 min. ago')
  expect(spaces(good.title)).toBe('Dec 28, 2026, 6:30 PM UTC')
  expect(bad.textContent).toBe('as it was')
})
