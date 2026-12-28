// Drafts, saved while writing: a few seconds after the last change and when the page is left.
import { createSignal, onCleanup, onMount } from 'solid-js'
import { api, ApiFailure } from '@/lib/api'
import type { Draft } from '@/lib/types'
import { viewer } from '@/lib/viewer'

const DELAY = 3000

export type DraftStatus = 'idle' | 'restored' | 'saving' | 'saved' | 'failed'

/** `read` gives what to keep, or null when there is nothing worth keeping; `restore` puts it back. */
export function createDraft<T extends Record<string, unknown>>(key: string, read: () => T | null, restore: (payload: T) => void) {
  const path = `/drafts/${encodeURIComponent(key)}`
  const [status, setStatus] = createSignal<DraftStatus>('idle')
  let timer = 0
  let saved = 'null'
  let touched = false
  let closed = false

  const save = async () => {
    window.clearTimeout(timer)
    const payload = read()
    const text = JSON.stringify(payload)
    if (closed || text === saved) return
    setStatus('saving')
    try {
      if (payload) await api('PUT', path, { payload })
      else await api('DELETE', path)
      saved = text
      setStatus(payload ? 'saved' : 'idle')
    } catch {
      setStatus('failed')
    }
  }

  /** Called at each change. */
  const changed = () => {
    touched = true
    if (closed) return
    window.clearTimeout(timer)
    timer = window.setTimeout(() => void save(), DELAY)
  }

  /** The page may close before an ordinary call ends: `keepalive` lets this one finish. */
  const leave = () => {
    const payload = read()
    const text = JSON.stringify(payload)
    if (closed || !touched || !payload || text === saved) return
    window.clearTimeout(timer)
    saved = text
    void fetch(`/api${path}`, {
      method: 'PUT',
      keepalive: true,
      credentials: 'same-origin',
      headers: { 'content-type': 'application/json', ...(viewer.csrf ? { 'x-csrf-token': viewer.csrf } : {}) },
      body: JSON.stringify({ payload }),
      // Too long for a last-moment call (64 KB): the regular save a few seconds before has most of it.
    }).catch(() => { saved = 'null' })
  }
  const hidden = () => { if (document.visibilityState === 'hidden') leave() }

  /** Published or thrown away: the draft is deleted and nothing is saved any more until `reopen`. */
  const discard = async () => {
    window.clearTimeout(timer)
    closed = true
    touched = false
    saved = 'null'
    setStatus('idle')
    await api('DELETE', path).catch(() => {})
  }
  const reopen = () => { closed = false }

  onMount(async () => {
    window.addEventListener('pagehide', leave)
    document.addEventListener('visibilitychange', hidden)
    try {
      const draft = await api<Draft | null>('GET', path)
      // What the member typed while the draft was loading is newer.
      if (draft?.payload && !touched && !closed) {
        restore(draft.payload as T)
        saved = JSON.stringify(read())
        setStatus('restored')
      }
    } catch (error) {
      if (error instanceof ApiFailure && error.status === 404) return
      setStatus('failed')
    }
  })
  onCleanup(() => {
    window.clearTimeout(timer)
    window.removeEventListener('pagehide', leave)
    document.removeEventListener('visibilitychange', hidden)
  })
  return { status, changed, save, discard, reopen }
}
