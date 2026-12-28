import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { createRoot, createSignal } from 'solid-js'
import { render } from 'solid-js/web'
import { fakeApi, openPage, refusal } from '@/components/testing'

beforeEach(() => { vi.useFakeTimers() })
afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals() })

const settle = () => vi.advanceTimersByTimeAsync(0)

async function writer(answers: Parameters<typeof fakeApi>[0]) {
  await openPage()
  const api = fakeApi(answers)
  const { createDraft } = await import('@/components/drafts')
  const [text, setText] = createSignal('')
  let draft!: ReturnType<typeof createDraft<{ body: string }>>
  const dispose = render(() => {
    draft = createDraft<{ body: string }>('topic:7', () => (text() ? { body: text() } : null), (saved) => setText(saved.body))
    return null
  }, document.body.appendChild(document.createElement('div')))
  return { api, draft, text, write: (value: string) => { setText(value); draft.changed() }, dispose }
}

it('saves once, a few seconds after the last change', async () => {
  const { api, draft, write, dispose } = await writer({ 'PUT /api/drafts/topic%3A7': { body: {} } })
  await settle()
  write('H')
  await vi.advanceTimersByTimeAsync(2000)
  write('Hello')
  await vi.advanceTimersByTimeAsync(2000)
  expect(api.to('PUT', '/api/drafts/topic%3A7')).toHaveLength(0)
  await vi.advanceTimersByTimeAsync(1500)
  expect(api.to('PUT', '/api/drafts/topic%3A7').map((call) => call.body)).toEqual([{ payload: { body: 'Hello' } }])
  expect(draft.status()).toBe('saved')
  // The same text is not sent twice.
  write('Hello')
  await vi.advanceTimersByTimeAsync(4000)
  expect(api.to('PUT', '/api/drafts/topic%3A7')).toHaveLength(1)
  dispose()
})

it('brings a draft back, but never over what is being typed', async () => {
  const saved = { 'GET /api/drafts/topic%3A7': { body: { key: 'topic:7', payload: { body: 'Before' }, updatedAt: '' } } }
  const first = await writer(saved)
  await settle()
  expect(first.text()).toBe('Before')
  expect(first.draft.status()).toBe('restored')
  first.dispose()
  const second = await writer(saved)
  second.write('New')
  await settle()
  expect(second.text()).toBe('New')
  second.dispose()
})

it('saves with a call that outlives the page when it is left', async () => {
  const { api, write, dispose } = await writer({ 'PUT /api/drafts/topic%3A7': { body: {} } })
  await settle()
  write('Not finished')
  window.dispatchEvent(new Event('pagehide'))
  expect(vi.mocked(fetch).mock.lastCall?.[1]).toMatchObject({ method: 'PUT', keepalive: true, headers: { 'x-csrf-token': 'token' } })
  // Nothing changed since: leaving again sends nothing.
  window.dispatchEvent(new Event('pagehide'))
  expect(api.to('PUT', '/api/drafts/topic%3A7')).toHaveLength(1)
  dispose()
})

it('deletes the draft of a published text and does not write it again', async () => {
  const { api, draft, write, dispose } = await writer({ 'PUT /api/drafts/topic%3A7': { body: {} }, 'DELETE /api/drafts/topic%3A7': { status: 204 } })
  await settle()
  write('Done')
  await draft.discard()
  await vi.advanceTimersByTimeAsync(5000)
  window.dispatchEvent(new Event('pagehide'))
  expect(api.to('DELETE', '/api/drafts/topic%3A7')).toHaveLength(1)
  expect(api.to('PUT', '/api/drafts/topic%3A7')).toHaveLength(0)
  dispose()
})

it('says when a draft could not be saved', async () => {
  const { draft, write, dispose } = await writer({ 'PUT /api/drafts/topic%3A7': refusal('unavailable', 'Not now', {}, 503) })
  await settle()
  write('Hello')
  await vi.advanceTimersByTimeAsync(3500)
  expect(draft.status()).toBe('failed')
  createRoot(() => dispose())
})
