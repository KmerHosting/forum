import { afterEach, describe, expect, it, vi } from 'vitest'
import { render } from 'solid-js/web'
import { button, fakeApi, openPage, refusal } from '@/components/testing'
import type { Post } from '@/lib/types'

const rights = { edit: false, delete: false, restore: false, vote: true, react: true, report: true, accept: false, history: false }
const post = (more: Partial<Post> = {}): Post => ({ id: 30, position: 2, author: { handle: 'grace', avatar: null, role: 'member', trustLevel: 1, reputation: 0 }, bodyHtml: '', state: 'published', replyTo: null, score: 3, myVote: 0, reactions: [{ kind: 'like', count: 2, mine: false }], isSolution: false, editCount: 0, editedAt: null, createdAt: '2026-12-28T10:00:00Z', can: rights, ...more })

const pause = (ms = 0) => new Promise((resolve) => setTimeout(resolve, ms))
afterEach(() => vi.unstubAllGlobals())

async function actions(answers: Parameters<typeof fakeApi>[0], more: Partial<Post> = {}, canSignIn = false) {
  await openPage({}, '<article class="kf-post"><div class="kf-prose" data-body><p>Old text</p></div><div id="foot"></div></article>')
  const api = fakeApi(answers)
  const { default: PostActions } = await import('@/components/post-actions')
  const dispose = render(() => <PostActions post={post(more)} topicId={7} canSignIn={canSignIn} />, document.getElementById('foot')!)
  return { api, dispose, score: () => document.querySelector('.kf-vote span')!.textContent }
}

describe('votes and reactions', () => {
  it('counts at once, sends the vote and takes it back on a second press', async () => {
    const { api, score, dispose } = await actions({ 'PUT /api/posts/30/vote': ({ body }) => ({ body: { score: 3 + Number(body?.value), myVote: body?.value } }) })
    button('Vote up').click()
    expect(score()).toBe('4')
    await pause(5)
    expect(button('Vote up').getAttribute('aria-pressed')).toBe('true')
    button('Vote down').click()
    expect(score()).toBe('2')
    await pause(5)
    button('Vote down').click()
    await pause(5)
    expect(score()).toBe('3')
    expect(api.to('PUT', '/api/posts/30/vote').map((call) => call.body?.value)).toEqual([1, -1, 0])
    dispose()
  })
  it('puts everything back when the server refuses', async () => {
    const { score, dispose } = await actions({ 'PUT /api/posts/30/vote': refusal('trust_too_low', 'Not yet.', {}, 403), 'PUT /api/posts/30/reactions/like': refusal('rate_limited', 'Wait.', {}, 429) })
    button('Vote down').click()
    button('Like: 2').click()
    expect(score()).toBe('2')
    expect(button('Like: 3').getAttribute('aria-pressed')).toBe('true')
    await pause(5)
    expect(score()).toBe('3')
    expect(button('Like: 2').getAttribute('aria-pressed')).toBe('false')
    expect(document.querySelector('.kf-toasts')?.textContent).toContain('Not yet.')
    dispose()
  })
  it('sends a visitor to sign in', async () => {
    const assign = vi.spyOn(window.location, 'assign').mockImplementation(() => {})
    const { api, dispose } = await actions({}, {}, true)
    button('Vote up').click()
    expect(assign.mock.lastCall?.[0]).toMatch(/^\/auth\/start\?return_to=/)
    expect(api.calls).toHaveLength(0)
    dispose()
  })
})

describe('the menu', () => {
  const items = () => Array.from(document.querySelectorAll('.kf-menu button'), (item) => item.textContent)
  it('has only what the member may do', async () => {
    const { dispose } = await actions({})
    button('More actions').click()
    expect(items()).toEqual(['Copy link', 'Report'])
    dispose()
    const own = await actions({}, { can: { ...rights, vote: false, report: false, edit: true, delete: true, history: true }, editCount: 1 })
    expect(button('Vote up').disabled).toBe(true)
    button('More actions').click()
    expect(items()).toEqual(['Copy link', 'Edit', 'Edit history', 'Delete'])
    own.dispose()
  })
  it('asks before it deletes', async () => {
    const { api, dispose } = await actions({ 'DELETE /api/posts/30': { status: 204 } }, { can: { ...rights, delete: true } })
    button('More actions').click()
    button('Delete').click()
    await pause(5)
    const dialog = document.querySelector<HTMLElement>('.cds--modal.is-visible')!
    expect(dialog.textContent).toContain('Delete this reply?')
    button('Cancel', dialog).click()
    await pause(5)
    expect(api.calls).toHaveLength(0)
    button('More actions').click()
    button('Delete').click()
    await pause(5)
    button('Delete', document.querySelector<HTMLElement>('.cds--modal.is-visible')!).click()
    await pause(10)
    expect(api.to('DELETE', '/api/posts/30')).toHaveLength(1)
    expect(document.querySelector('.kf-post')).toBeNull()
    dispose()
  })
  it('edits in place', async () => {
    const { api, dispose } = await actions(
      { 'GET /api/posts/30/source': { body: { body: 'Old text' } }, 'DELETE /api/drafts/post%3A30': { status: 204 }, 'PATCH /api/posts/30': { body: { state: 'published', bodyHtml: '<p>New text</p>', editedAt: '2026-12-28T11:00:00Z' } } },
      { can: { ...rights, edit: true } },
    )
    button('More actions').click()
    button('Edit').click()
    await vi.waitFor(() => expect(document.querySelector('.kf-editor__field')).not.toBeNull())
    const text = document.querySelector<HTMLElement>('[data-body]')!
    expect(text.hidden).toBe(true)
    // Nothing to save yet.
    expect(button('Save').disabled).toBe(true)
    const field = document.querySelector<HTMLTextAreaElement>('.kf-editor__field')!
    field.value = 'New text'
    field.dispatchEvent(new Event('input', { bubbles: true }))
    button('Save').click()
    await vi.waitFor(() => expect(text.hidden).toBe(false))
    expect(text.innerHTML).toBe('<p>New text</p>')
    expect(api.to('PATCH', '/api/posts/30')[0].body).toEqual({ body: 'New text' })
    dispose()
  })
})
