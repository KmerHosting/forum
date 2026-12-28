import { afterEach, describe, expect, it, vi } from 'vitest'
import { render } from 'solid-js/web'
import { button, fakeApi, openPage, refusal, type } from '@/components/testing'

const pause = (ms = 0) => new Promise((resolve) => setTimeout(resolve, ms))
const host = () => document.body.appendChild(document.createElement('div'))
afterEach(() => vi.unstubAllGlobals())

describe('the first visit', () => {
  async function welcome(answers: Parameters<typeof fakeApi>[0], visitor = {}) {
    await openPage({ member: null, ...visitor })
    window.history.replaceState({}, '', '/welcome?return_to=%2Ftopics%2F4%2Fa')
    const assign = vi.spyOn(window.location, 'assign').mockImplementation(() => {})
    const api = fakeApi(answers)
    const { default: Welcome } = await import('@/components/welcome')
    return { api, assign, dispose: render(() => <Welcome />, host()) }
  }
  const name = () => document.querySelector<HTMLInputElement>('#kf-welcome-name')!

  it('checks the name while typing and needs the rules', async () => {
    const { api, assign, dispose } = await welcome({
      'GET /api/auth/handle': ({ path }) => ({ body: path.endsWith('=ada') ? { available: false, code: 'handle_taken' } : { available: true, code: null } }),
      'POST /api/auth/welcome': { body: { handle: 'grace' } },
    })
    type(name(), 'a!')
    expect(document.body.textContent).toContain('Use 3 to 30 letters')
    type(name(), 'ada')
    await pause(400)
    expect(document.body.textContent).toContain('This name is already used.')
    type(name(), 'grace')
    await pause(400)
    expect(document.body.textContent).toContain('This name is available.')
    expect(api.to('GET', '/api/auth/handle')).toHaveLength(2)
    expect(button('Continue').disabled).toBe(true)
    document.querySelector<HTMLInputElement>('#kf-welcome-rules')!.click()
    button('Continue').click()
    await pause(10)
    expect(api.to('POST', '/api/auth/welcome')[0].body).toEqual({ handle: 'grace', acceptRules: true })
    expect(assign).toHaveBeenCalledWith('/topics/4/a')
    dispose()
  })
  it('shows a name taken in the meantime on the field', async () => {
    const { dispose } = await welcome({ 'GET /api/auth/handle': { body: { available: true, code: null } }, 'POST /api/auth/welcome': refusal('handle_reserved', 'This name is reserved.', {}, 409) })
    type(name(), 'support')
    await pause(400)
    document.querySelector<HTMLInputElement>('#kf-welcome-rules')!.click()
    button('Continue').click()
    await pause(10)
    expect(document.querySelector('.cds--form-requirement')?.textContent).toBe('This name is reserved.')
    dispose()
  })
  it('never leaves the forum', async () => {
    await openPage()
    const { returnPath } = await import('@/components/welcome')
    expect(returnPath('?return_to=%2Ffr%2Fnew%3Fcategory%3Dvps')).toBe('/fr/new?category=vps')
    for (const bad of ['', '?return_to=https://evil.example', '?return_to=//evil.example', '?return_to=/%5Cevil.example', '?return_to=/welcome']) expect(returnPath(bad)).toBe('/')
  })
})

describe('settings', () => {
  const settings = { bio: 'Hello', avatar: null, digest: 'off', mutedKinds: ['vote'], topicLanguages: [] }
  it('saves what was changed', async () => {
    await openPage()
    const api = fakeApi({ 'GET /api/me/settings': { body: settings }, 'PUT /api/me/settings': ({ body }) => ({ body }) })
    const { default: SettingsPanel } = await import('@/components/settings-panel')
    const dispose = render(() => <SettingsPanel />, host())
    await pause(5)
    const box = (id: string) => document.querySelector<HTMLInputElement>(`#${id}`)!
    expect(box('kf-kind-vote').checked).toBe(false)
    expect(box('kf-kind-reply').checked).toBe(true)
    box('kf-kind-vote').click()
    box('kf-kind-reply').click()
    box('kf-language-fr').click()
    type(document.querySelector<HTMLTextAreaElement>('#kf-settings-bio')!, ' I run servers. ')
    button('Save').click()
    await pause(5)
    expect(api.to('PUT', '/api/me/settings')[0].body).toEqual({ ...settings, bio: 'I run servers.', mutedKinds: ['reply'], topicLanguages: ['fr'] })
    // Decisions of the team cannot be turned off.
    expect(document.querySelector('#kf-kind-sanction')).toBeNull()
    dispose()
  })
})

describe('bookmarks', () => {
  it('shows the first page it was given and removes one', async () => {
    await openPage()
    const api = fakeApi({ 'PUT /api/topics/4/bookmark': { status: 204 } })
    const topic = { id: 4, slug: 'a', title: 'A <b>topic</b>', kind: 'question' as const, language: 'en', state: 'published' as const, ideaStatus: null, category: { slug: 'vps', name: 'VPS', icon: 'Forum' }, author: { handle: 'ada', avatar: null, role: 'member' as const, trustLevel: 1, reputation: 0 }, tags: [], pinned: false, locked: false, solved: true, score: 0, replyCount: 2, viewCount: 0, createdAt: '2026-12-28T10:00:00Z', lastActivityAt: '2026-12-28T10:00:00Z', lastAuthor: null, excerpt: '' }
    const { default: Bookmarks } = await import('@/components/bookmarks')
    const dispose = render(() => <Bookmarks topics={[topic]} page={{ page: 1, pages: 1, total: 1 }} />, host())
    expect(document.querySelector('.kf-row__title a')?.textContent).toBe('A <b>topic</b>')
    button('Remove').click()
    await pause(5)
    expect(api.calls[0].body).toEqual({ on: false })
    expect(document.body.textContent).toContain('No bookmarks yet')
    dispose()
  })

  it('says why the list could not be read and tries again', async () => {
    await openPage()
    const answers = [{ status: 503, body: { error: { code: 'unavailable', message: 'Not now.' } } }, { body: { topics: [], page: { page: 1, pages: 1, total: 0 } } }]
    fakeApi({ 'GET /api/topics': () => answers.shift()! })
    const { default: Bookmarks } = await import('@/components/bookmarks')
    const dispose = render(() => <Bookmarks />, host())
    await pause(5)
    expect(document.querySelector('.kf-empty[role="alert"] h2')?.textContent).toBe('Not now.')
    button('Try again').click()
    await pause(5)
    expect(document.querySelector('.kf-empty h2')?.textContent).toBe('No bookmarks yet')
    dispose()
  })
})
