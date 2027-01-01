import { afterEach, beforeEach, expect, test } from 'vitest'
import { allowed, consent, onWithdraw, readConsent, saveConsent } from '@/lib/consent'
import { routeOfPath } from '@/lib/usage'

const real = globalThis.fetch
let answer: () => Response | Promise<Response>
const choice = (categories: string[], days = 1) => () => Response.json({ decided: true, categories, expires: new Date(Date.now() + days * 86_400_000).toISOString() })
beforeEach(() => { globalThis.fetch = (async () => answer()) as unknown as typeof fetch; })
afterEach(() => { globalThis.fetch = real; })
const nothing = () => ['a', 'i', 'c', 'm'].every((category) => !allowed(category as 'a'))

test('everything optional is off without a valid choice', async () => {
  expect(nothing()).toBe(true)
  for (const next of [() => Response.json({ decided: false, categories: [] }), choice([]), choice(['a', 'c'], -1), () => new Response('', { status: 500 }), () => Promise.reject(new TypeError('offline'))]) {
    answer = next
    await readConsent()
    expect(nothing()).toBe(true)
  }
}, 20_000)

test('each category is separate, and a withdrawal stops its use at once', async () => {
  answer = choice(['c'])
  expect(await saveConsent(['c'])).toBe(true)
  expect([allowed('c'), allowed('a')]).toEqual([true, false])
  let stopped = 0
  onWithdraw('c', () => { stopped += 1; })
  answer = () => Promise.reject(new TypeError('offline'))
  const saving = saveConsent([])
  expect([stopped, allowed('c')]).toEqual([1, false])
  expect(await saving).toBe(false)
  expect(consent().categories).toEqual([])
})

test('staff pages are never counted, and no member, topic or search becomes a key', () => {
  expect(['/staff', '/staff/reports', '/auth/start', '/unknown'].map(routeOfPath)).toEqual([null, null, null, null])
  expect(['/', '/topics/12/my-topic', '/u/someone', '/search?q=secret'].map(routeOfPath)).toEqual(['home', 'topic', 'profile', 'search'])
})
