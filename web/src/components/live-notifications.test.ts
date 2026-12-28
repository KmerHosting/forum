import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { englishTexts, fakeApi, openPage, member } from '@/components/testing'
import type { Notification } from '@/lib/types'

// Several tabs of one browser: they share the channel and the locks, each has its own modules.
class FakeChannel extends EventTarget {
  static open: FakeChannel[] = []
  constructor(public name: string) {
    super()
    FakeChannel.open.push(this)
  }
  postMessage(data: unknown) {
    for (const other of FakeChannel.open) if (other !== this && other.name === this.name) other.dispatchEvent(new MessageEvent('message', { data }))
  }
}
class FakeSource extends EventTarget {
  static CLOSED = 2
  static open: FakeSource[] = []
  readyState = 1
  constructor(public url: string) {
    super()
    FakeSource.open.push(this)
  }
}
const waiting: Array<() => unknown> = []
const locks = { request: (_name: string, run: () => unknown) => { waiting.push(run); if (waiting.length === 1) run(); return new Promise(() => {}) } }

const item = (id: number, read = false): Notification => ({ id, kind: 'reply', actor: { handle: 'grace', avatar: null, role: 'member', trustLevel: 1, reputation: 0 }, topic: { id: 1, slug: 'a', title: 'A topic' }, position: 45, data: {}, read, createdAt: '2026-12-28T10:00:00Z' })

beforeEach(() => {
  FakeChannel.open = []
  FakeSource.open = []
  waiting.length = 0
  vi.stubGlobal('BroadcastChannel', FakeChannel)
  vi.stubGlobal('EventSource', FakeSource)
  Object.defineProperty(navigator, 'locks', { value: locks, configurable: true })
})
afterEach(() => vi.unstubAllGlobals())

async function tab() {
  await openPage({}, '', true)
  const live = await import('@/components/live-notifications')
  live.startNotifications()
  return live
}

it('opens one stream for all the tabs and tells every one of them', async () => {
  const tabs = [await tab(), await tab(), await tab()]
  expect(FakeSource.open.map((source) => source.url)).toEqual(['/api/events'])
  FakeSource.open[0].dispatchEvent(new MessageEvent('notification', { data: JSON.stringify({ unread: 3, item: item(9) }) }))
  expect(tabs.map((live) => live.unread())).toEqual([3, 3, 3])
  expect(tabs.map((live) => live.latest()?.id)).toEqual([9, 9, 9])
  // The first tab closes: the lock goes to the next one, which opens the stream again.
  waiting[1]()
  expect(FakeSource.open).toHaveLength(2)
})

it('listens in every tab when the browser has no locks', async () => {
  Object.defineProperty(navigator, 'locks', { value: undefined, configurable: true })
  await tab()
  await tab()
  expect(FakeSource.open).toHaveLength(2)
})

it('opens nothing for a visitor', async () => {
  await openPage({ signedIn: false, member: null }, '', true)
  const live = await import('@/components/live-notifications')
  live.startNotifications()
  expect(FakeSource.open).toHaveLength(0)
})

it('tries again later when the server ends the stream, not at once', async () => {
  vi.useFakeTimers()
  await tab()
  FakeSource.open[0].readyState = FakeSource.CLOSED
  FakeSource.open[0].dispatchEvent(new Event('error'))
  vi.advanceTimersByTime(29_000)
  expect(FakeSource.open).toHaveLength(1)
  vi.advanceTimersByTime(2_000)
  expect(FakeSource.open).toHaveLength(2)
  vi.useRealTimers()
})

it('marks as read in every tab and pages back from the last one shown', async () => {
  const [first, second] = [await tab(), await tab()]
  const api = fakeApi({
    'GET /api/notifications': ({ path }) => ({ body: { unread: 2, items: path.includes('before=') ? [item(3)] : [item(5), item(4)] } }),
    'POST /api/notifications/read': { body: { unread: 1 } },
  })
  await first.loadNotifications()
  await second.loadNotifications()
  expect(await first.loadNotifications(true)).toBe(1)
  expect(api.calls.at(-1)?.path).toBe('/api/notifications?before=4')
  expect(first.items()?.map((entry) => entry.id)).toEqual([5, 4, 3])
  await second.markRead([5])
  expect(api.calls.at(-1)?.body).toEqual({ ids: [5] })
  expect(first.unread()).toBe(1)
  expect(first.items()?.map((entry) => entry.read)).toEqual([true, false, false])
})

it('says what happened and leads to the post', async () => {
  await openPage({ member: { ...member } })
  const { notificationHref, notificationText } = await import('@/components/notification-list')
  expect(notificationText(item(1))).toBe('grace replied to a topic you follow.')
  expect(notificationHref(item(1))).toBe('/topics/1/a?post=45#post-45')
  expect(notificationText({ ...item(1), kind: 'reaction', data: { count: 3 } })).toBe('grace reacted to your post. Others: 2')
  expect(notificationText({ ...item(1), kind: 'sanction', actor: null, data: { kind: 'lifted' } })).toBe('A restriction on your account was removed.')
  expect(notificationText({ ...item(1), kind: 'badge', data: { slug: 'custom' } })).toBe('You earned a badge: custom.')
  // Each kind has its text.
  const texts = englishTexts()
  for (const kind of ['reply', 'mention', 'quote', 'solution', 'reaction', 'vote', 'new_topic', 'badge', 'idea_status', 'post_approved', 'post_rejected', 'report_handled', 'sanction', 'staff']) expect(texts).toHaveProperty([`ui.notification.${kind}`])
})
