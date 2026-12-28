// The member's notifications, live. One tab holds the connection to /api/events (a browser lock
// names it) and tells the others over a BroadcastChannel, so ten tabs open one stream.
import { createSignal } from 'solid-js'
import { api } from '@/lib/api'
import type { Notification } from '@/lib/types'
import { viewer } from '@/lib/viewer'

const NAME = 'kf-notifications'
const RETRY_MS = 30_000

type Message = { type: 'arrived'; unread: number; item: Notification } | { type: 'read'; unread: number; ids: number[] | null }

const [unread, setUnread] = createSignal(viewer.member?.unread ?? 0)
const [items, setItems] = createSignal<Notification[] | null>(null)
/** The last one that arrived while the page was open. */
const [latest, setLatest] = createSignal<Notification | null>(null)
export { items, latest, unread }

let channel: BroadcastChannel | null = null
let started = false

function receive(message: Message) {
  setUnread(message.unread)
  if (message.type === 'arrived') {
    setItems((all) => (all ? [message.item, ...all.filter((item) => item.id !== message.item.id)] : all))
    setLatest(message.item)
  } else {
    setItems((all) => all && all.map((item) => (!message.ids || message.ids.includes(item.id) ? { ...item, read: true } : item)))
  }
}

function share(message: Message) {
  receive(message)
  channel?.postMessage(message)
}

/** Reads the stream until the tab is closed. The browser reconnects by itself after a cut; when it
 *  gives up (the server refused), this tries again later. */
function listen() {
  let source: EventSource
  const open = () => {
    source = new EventSource('/api/events')
    source.addEventListener('notification', (event) => {
      try {
        const data = JSON.parse((event as MessageEvent<string>).data) as { unread: number; item: Notification }
        if (data.item) share({ type: 'arrived', ...data })
      } catch { /* a line that is not ours */ }
    })
    source.addEventListener('error', () => {
      if (source.readyState === EventSource.CLOSED) window.setTimeout(open, RETRY_MS)
    })
  }
  open()
}

export function startNotifications() {
  if (started || !viewer.member) return
  started = true
  if ('BroadcastChannel' in window) {
    channel = new BroadcastChannel(NAME)
    channel.addEventListener('message', (event: MessageEvent<Message>) => receive(event.data))
  }
  // Without locks (an old browser) every tab listens for itself.
  if (!channel || !navigator.locks) return listen()
  // Held until the tab closes; then the next tab in line gets it.
  void navigator.locks.request(NAME, () => {
    listen()
    return new Promise<void>(() => {})
  })
}

/** The newest ones, or those before the last one shown. Answers whether there may be more. */
export async function loadNotifications(more = false): Promise<boolean> {
  const before = more ? items()?.at(-1)?.id : undefined
  const page = await api<{ items: Notification[]; unread: number }>('GET', `/notifications${before ? `?before=${before}` : ''}`)
  setItems((all) => (before && all ? [...all, ...page.items.filter((item) => !all.some((known) => known.id === item.id))] : page.items))
  setUnread(page.unread)
  return page.items.length > 0
}

/** Marks some as read, or all of them. */
export async function markRead(ids?: number[]) {
  const answer = await api<{ unread: number }>('POST', '/notifications/read', ids ? { ids } : {})
  share({ type: 'read', unread: answer.unread, ids: ids ?? null })
}
