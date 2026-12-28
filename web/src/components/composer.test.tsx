import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { render } from 'solid-js/web'
import { button, fakeApi, member, openPage, refusal, type } from '@/components/testing'
import type { Category, TopicRights } from '@/lib/types'

const category = (slug: string, more: Partial<Category> = {}): Category => ({ slug, name: slug.toUpperCase(), icon: 'Forum', description: '', parent: null, topicKinds: ['question', 'discussion'], canPost: true, prefersSupport: false, docsUrl: null, topicCount: 0, following: false, children: [], ...more })
const categories = [category('news', { canPost: false }), category('vps', { children: [category('kvm', { parent: 'vps' })] }), category('ideas', { topicKinds: ['idea'] }), category('billing', { prefersSupport: true })]
const can: TopicRights = { reply: true, replyRefusal: null, edit: false, moderate: false }

const pause = (ms = 0) => new Promise((resolve) => setTimeout(resolve, ms))
const field = <T extends HTMLElement>(selector: string) => document.querySelector<T>(selector)!
const assign = vi.fn()

beforeEach(() => {
  assign.mockReset()
  vi.spyOn(window.location, 'assign').mockImplementation(assign)
  window.history.replaceState({}, '', '/new')
})
afterEach(() => vi.unstubAllGlobals())

async function newTopic(answers: Parameters<typeof fakeApi>[0], visitor = {}) {
  await openPage(visitor)
  const api = fakeApi({ 'GET /api/similar': { body: [] }, 'DELETE /api/drafts/new-topic': { status: 204 }, 'PUT /api/drafts/new-topic': { body: {} }, ...answers })
  const { default: NewTopic } = await import('@/components/new-topic')
  const dispose = render(() => <NewTopic categories={categories} />, document.body.appendChild(document.createElement('div')))
  await pause()
  return { api, dispose }
}

function choose(selector: string, value: string) {
  const select = field<HTMLSelectElement>(selector)
  select.value = value
  select.dispatchEvent(new Event('change', { bubbles: true }))
}

function fill(body = 'My server does not start after the update.') {
  choose('#kf-new-category', 'vps')
  type(field('#kf-new-title'), 'My server does not start')
  type(field('.kf-editor__field'), body)
}

describe('a new topic', () => {
  it('offers only the categories and types the member may use', async () => {
    const { dispose } = await newTopic({})
    expect(Array.from(field<HTMLSelectElement>('#kf-new-category').options, (option) => option.text)).toEqual(['Choose a category', 'VPS', 'VPS: KVM', 'IDEAS', 'BILLING'])
    choose('#kf-new-category', 'ideas')
    expect(Array.from(field<HTMLSelectElement>('#kf-new-kind').options, (option) => option.value)).toEqual(['idea'])
    choose('#kf-new-category', 'billing')
    expect(field<HTMLAnchorElement>('.kf-note a').href).toContain('https://dash.kmerhosting.com/?view=support-requests&new=1')
    dispose()
  })

  it('takes the category from the address of its button', async () => {
    window.history.replaceState({}, '', '/new?category=kvm')
    const { dispose } = await newTopic({})
    expect(field<HTMLSelectElement>('#kf-new-category').value).toBe('kvm')
    dispose()
  })

  it('says what is missing and sends nothing', async () => {
    const { api, dispose } = await newTopic({})
    button('Publish topic').click()
    expect(document.body.textContent).toContain('Choose a category.')
    expect(document.body.textContent).toContain('Write a title of 5 to 160 characters.')
    expect(document.body.textContent).toContain('Write your message first.')
    expect(document.activeElement?.id).toBe('kf-new-category')
    expect(api.to('POST', '/api/topics')).toHaveLength(0)
    dispose()
  })

  it('publishes, deletes the draft and opens the topic', async () => {
    const { api, dispose } = await newTopic({ 'POST /api/topics': { status: 201, body: { id: 4, slug: 'a', state: 'published', url: '/topics/4/a' } } })
    fill()
    button('Publish topic').click()
    await pause(10)
    expect(api.to('POST', '/api/topics')[0].body).toEqual({ category: 'vps', kind: 'question', title: 'My server does not start', language: 'en', body: 'My server does not start after the update.', tags: [] })
    expect(api.to('DELETE', '/api/drafts/new-topic')).toHaveLength(1)
    expect(assign).toHaveBeenCalledWith('/topics/4/a')
    dispose()
  })

  it('explains a topic that waits for a review', async () => {
    const { dispose } = await newTopic({ 'POST /api/topics': { body: { id: 4, slug: 'a', state: 'held', url: '/topics/4/a' } } })
    fill()
    button('Publish topic').click()
    await pause(10)
    expect(assign).not.toHaveBeenCalled()
    expect(field('[role="status"]').textContent).toContain('Our team reads the first posts of new members')
    dispose()
  })

  it('never lets a password through, and an e-mail address only after the warning', async () => {
    let kinds = ['password', 'email']
    const { api, dispose } = await newTopic({ 'POST /api/topics': ({ body }) => (body?.confirmPrivateData ? { body: { id: 4, slug: 'a', state: 'published', url: '/topics/4/a' } } : refusal('private_data', 'Private', { kinds })) })
    fill()
    button('Publish topic').click()
    await pause(10)
    expect(field('.kf-warning').textContent).toContain('A password')
    expect(() => button('Publish anyway')).toThrow()
    expect(field<HTMLAnchorElement>('.kf-warning a').href).toContain('subject=My+server+does+not+start')
    button('Edit my text').click()
    expect(document.querySelector('.kf-warning')).toBeNull()
    expect(document.activeElement?.classList.contains('kf-editor__field')).toBe(true)
    kinds = ['email']
    button('Publish topic').click()
    await pause(10)
    button('Publish anyway').click()
    await pause(10)
    expect(api.to('POST', '/api/topics').at(-1)?.body).toMatchObject({ confirmPrivateData: true })
    expect(assign).toHaveBeenCalledWith('/topics/4/a')
    dispose()
  })

  it('leads to the same post when the text was already published, on this site only', async () => {
    let url = '/topics/2/b#post-1'
    const { dispose } = await newTopic({ 'POST /api/topics': () => refusal('duplicate', 'You already posted this.', { url }, 409) })
    fill()
    button('Publish topic').click()
    await pause(10)
    expect(field('.cds--inline-notification[role="alert"] a').getAttribute('href')).toBe('/topics/2/b#post-1')
    url = '//elsewhere.example'
    button('Publish topic').click()
    await pause(10)
    expect(document.querySelector('.cds--inline-notification[role="alert"] a')).toBeNull()
    dispose()
  })

  it('says how long to wait', async () => {
    const { dispose } = await newTopic({ 'POST /api/topics': refusal('rate_limited', 'Please wait.', { retryAfter: 600 }, 429) })
    fill()
    button('Publish topic').click()
    await pause(10)
    expect(field('.cds--inline-notification[role="alert"]').textContent).toContain('Please wait. Try again in 10 min.')
    dispose()
  })

  it('asks for the captcha only when the server wants it, then sends by itself', async () => {
    const { api, dispose } = await newTopic({ 'POST /api/topics': ({ body }) => (body?.captcha === 'answer' ? { body: { id: 4, slug: 'a', state: 'published', url: '/topics/4/a' } } : refusal('captcha_required')) })
    expect(document.querySelector('script[src*="turnstile"]')).toBeNull()
    // The test page downloads nothing: the script only reports that it loaded.
    let options: Record<string, unknown> = {}
    window.turnstile = { render: (_host, given) => { options = given; return 'w' }, reset: vi.fn(), remove: vi.fn() }
    ;(window as unknown as { happyDOM: { settings: { handleDisabledFileLoadingAsSuccess: boolean } } }).happyDOM.settings.handleDisabledFileLoadingAsSuccess = true
    fill()
    button('Publish topic').click()
    await pause(10)
    expect(document.querySelectorAll('script[src*="turnstile"]')).toHaveLength(1)
    expect(options.sitekey).toBe('site-key')
    ;(options.callback as (token: string) => void)('answer')
    await pause(10)
    expect(api.to('POST', '/api/topics')).toHaveLength(2)
    expect(assign).toHaveBeenCalledWith('/topics/4/a')
    dispose()
    delete window.turnstile
  })

  it('suggests topics like the title and drops the answer of an older title', async () => {
    const { api, dispose } = await newTopic({ 'GET /api/similar': { body: [{ id: 9, slug: 's', title: 'Server stopped', language: 'en', solved: true }] } })
    type(field('#kf-new-title'), 'My server')
    await pause(200)
    type(field('#kf-new-title'), 'My server does not start')
    await pause(500)
    expect(api.to('GET', '/api/similar').map((call) => call.path)).toEqual(['/api/similar?title=My%20server%20does%20not%20start&language=en'])
    expect(field('.kf-similar').textContent).toContain('Server stopped')
    dispose()
  })

  it('shows the next step to someone who cannot write yet', async () => {
    const { dispose } = await newTopic({}, { member: { ...member, rulesAccepted: false } })
    expect(document.querySelector('form')).toBeNull()
    expect(field<HTMLAnchorElement>('.kf-result a').getAttribute('href')).toBe('/welcome?return_to=%2Fnew')
    dispose()
  })
})

describe('a reply', () => {
  const page = `<h2 data-count="0">Replies: 0</h2><div data-replies></div><p data-no-replies></p>
    <article class="kf-post" data-position="2" data-author="grace"><div class="kf-prose" data-body><p id="words">Check the console first.</p></div></article>`

  async function reply(answers: Parameters<typeof fakeApi>[0], rights = can) {
    await openPage({}, page)
    Element.prototype.scrollIntoView = vi.fn()
    const api = fakeApi({ 'DELETE /api/drafts/topic%3A7': { status: 204 }, 'PUT /api/drafts/topic%3A7': { body: {} }, ...answers })
    const { default: ReplyComposer } = await import('@/components/reply-composer')
    const dispose = render(() => <ReplyComposer topicId={7} can={rights} />, document.body.appendChild(document.createElement('div')))
    await pause()
    return { api, dispose }
  }

  it('puts the published reply in the page', async () => {
    const html = '<article class="kf-post" id="post-3"><time datetime="2026-01-01T00:00:00Z" data-kh-time>x</time><kh-island data-name="Unknown"></kh-island></article>'
    const { api, dispose } = await reply({ 'POST /api/topics/7/posts': { body: { id: 30, position: 3, state: 'published', html } } })
    type(field('.kf-editor__field'), 'Try this.')
    button('Publish reply').click()
    await pause(20)
    expect(api.to('POST', '/api/topics/7/posts')[0].body).toEqual({ body: 'Try this.' })
    expect(field('[data-replies] #post-3 time').textContent).not.toBe('x')
    expect(field('[data-replies] kh-island').dataset.mounted).toBe('')
    expect(field('h2').textContent).toBe('Replies: 1')
    expect(document.querySelector('[data-no-replies]')).toBeNull()
    expect(field<HTMLTextAreaElement>('.kf-editor__field').value).toBe('')
    dispose()
  })

  it('quotes the selected words with their author', async () => {
    const { api, dispose } = await reply({ 'POST /api/topics/7/posts': { body: { id: 30, position: 3, state: 'held', html: '<article class="kf-post kf-post--off"></article>' } } })
    const range = document.createRange()
    range.selectNodeContents(field('#words'))
    document.getSelection()!.removeAllRanges()
    document.getSelection()!.addRange(range)
    const { selectedQuote, replyTo } = await import('@/components/reply-events')
    const { target } = selectedQuote()!
    expect(target).toEqual({ position: 2, author: 'grace', quote: 'Check the console first.' })
    replyTo(target)
    expect(field<HTMLTextAreaElement>('.kf-editor__field').value).toBe('> [quote=grace:2]\n> Check the console first.\n\n')
    expect(document.body.textContent).toContain('In reply to #2')
    button('Publish reply').click()
    await pause(20)
    expect(api.to('POST', '/api/topics/7/posts')[0].body).toMatchObject({ replyTo: 2 })
    // A held reply is not counted.
    expect(field('h2').textContent).toBe('Replies: 0')
    expect(document.body.textContent).toContain('Our team will read your reply before it is public.')
    dispose()
  })

  it('keeps the text when the server refuses it', async () => {
    const { dispose } = await reply({ 'POST /api/topics/7/posts': refusal('topic_locked', 'This topic is closed.', {}, 403) })
    type(field('.kf-editor__field'), 'Too late.')
    button('Publish reply').click()
    await pause(10)
    expect(field('.cds--inline-notification[role="alert"]').textContent).toContain('This topic is closed.')
    expect(field<HTMLTextAreaElement>('.kf-editor__field').value).toBe('Too late.')
    dispose()
  })

  it('says why when nobody can reply', async () => {
    const { dispose } = await reply({}, { ...can, reply: false, replyRefusal: 'topic_locked' })
    expect(field('.kf-result').textContent).toBe('This topic is closed to new replies.')
    dispose()
  })
})
