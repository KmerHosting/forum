import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import type { Topic } from '@/lib/types'
import { viewer } from '@/lib/viewer'
import Audit from '@/staff/audit'
import Categories, { moved, tree } from '@/staff/categories'
import Members from '@/staff/members'
import { Columns, duration, scaleTop } from '@/staff/overview'
import { openReport } from '@/staff/report-dialog'
import Reports from '@/staff/reports'
import ReviewQueue from '@/staff/reviews'
import Settings, { whole } from '@/staff/settings'
import { button, clean, dialog, isOpen, messages, pick, Refusal, serve, settle, show, type } from '@/staff/testing'
import TopicModeration, { topicNumber } from '@/staff/topic-moderation'
import type { Review, StaffCategory } from '@/staff/types'

const author = { handle: 'ann', avatar: null, role: 'member', trustLevel: 0, reputation: 0, state: 'active', shadowBanned: false, imported: false, topicCount: 1, postCount: 0, joinedAt: '2026-12-01T00:00:00Z', lastSeenAt: '2026-12-28T06:35:00Z' } as const
const history = { approved: 1, rejected: 2, removed: 1, upheldReports: 0, sanctions: 0 }
const post = (id: number) => ({
  id, position: 1, state: 'held' as const, bodyHtml: `<p>Text ${id}</p>`, createdAt: '2026-12-28T06:35:00Z', editedAt: null,
  topic: { id: id * 10, slug: 's', title: `Topic ${id}`, kind: 'question' as const, state: 'held', language: 'en', category: { slug: 'vps', name: 'VPS' } },
})
const review = (id: number): Review => ({ id, reasons: ['first_posts', 'links'], createdAt: '2026-12-28T06:35:00Z', post: post(id), author, history, reports: [] })
const press = (key: string) => (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }))

beforeEach(() => {
  viewer.member = { handle: 'boss', avatar: null, role: 'admin', trustLevel: 4, suspended: false, emailVerified: true, rulesAccepted: true, unread: 0 }
  viewer.csrf = 'token'
})
afterEach(() => {
  clean()
  vi.unstubAllGlobals()
  window.history.replaceState(null, '', '/staff')
})


describe('the review queue', () => {
  it('approves a post and takes it out of the list', async () => {
    const calls = serve({ 'GET /staff/reviews': { total: 2, items: [review(1), review(2)] }, 'POST /staff/reviews/1': null })
    const page = show(() => <ReviewQueue />)
    await settle()
    expect(page.textContent).toContain('One of the first posts of a new member')
    expect(page.textContent).toContain('Refused: 3')
    expect(page.textContent).toContain('Dec 28, 2026, 6:35 AM UTC')
    expect(page.querySelector('.kf-staff-text p')?.textContent).toBe('Text 1')
    button(page, 'Approve').click()
    await settle()
    expect(calls.at(-1)).toEqual({ method: 'POST', path: '/staff/reviews/1', body: { decision: 'approve' } })
    expect(page.querySelectorAll('[data-review]')).toHaveLength(1)
    expect(page.textContent).toContain('Posts waiting: 1')
  })

  it('rejects with a reason only', async () => {
    const calls = serve({ 'GET /staff/reviews': { total: 1, items: [review(1)] }, 'POST /staff/reviews/1': null })
    const page = show(() => <ReviewQueue />)
    await settle()
    button(page, 'Reject').click()
    await settle()
    expect(button(dialog(), 'Reject').disabled).toBe(true)
    button(dialog(), 'Advertising is not allowed here.').click()
    expect(button(dialog(), 'Reject').disabled).toBe(false)
    button(dialog(), 'Reject').click()
    await settle()
    expect(calls.find((call) => call.method === 'POST')?.body).toEqual({ decision: 'reject', reason: 'Advertising is not allowed here.' })
    expect(isOpen()).toBe(false)
  })

  it('keeps the post when the server refuses, and says why', async () => {
    serve({ 'GET /staff/reviews': { total: 1, items: [review(1)] }, 'POST /staff/reviews/1': new Refusal('conflict', 'Someone else decided.') })
    const page = show(() => <ReviewQueue />)
    await settle()
    button(page, 'Approve').click()
    await settle()
    expect(page.querySelector('[role=alert]')?.textContent).toContain('Someone else decided.')
    expect(page.querySelectorAll('[data-review]')).toHaveLength(1)
  })

  it('works from the keyboard', async () => {
    const calls = serve({ 'GET /staff/reviews': { total: 3, items: [review(1), review(2), review(3)] }, 'POST /staff/reviews/2': null })
    show(() => <ReviewQueue />)
    await settle()
    press('a')
    expect(calls).toHaveLength(1)
    press('j')
    press('j')
    expect(document.activeElement?.getAttribute('aria-label')).toBe('Topic 2')
    press('a')
    await settle()
    expect(calls.at(-1)?.path).toBe('/staff/reviews/2')
    // The next post takes the focus, so the work goes on.
    expect(document.activeElement?.getAttribute('aria-label')).toBe('Topic 3')
    press('r')
    await settle()
    expect(isOpen()).toBe(true)
    // Letters typed in the reason decide nothing.
    const field = dialog().querySelector('textarea')!
    field.focus()
    press('a')
    await settle()
    expect(calls.filter((call) => call.method === 'POST')).toHaveLength(1)
  })
})

describe('reports', () => {
  const item = { cursor: 5, post: { ...post(1), state: 'published' }, author, history, reports: [{ id: 5, reason: 'spam', note: 'An advert', createdAt: '2026-12-28T06:35:00Z', handledAt: null, reporter: 'bob', reporterTrust: 1, handledBy: null }] }
  it('upholds a report and removes the post with a reason', async () => {
    const calls = serve({ 'GET /staff/reports?state=open': { total: 1, items: [item] }, 'POST /staff/reports/1': null })
    const page = show(() => <Reports />)
    await settle()
    expect(page.textContent).toContain('An advert')
    button(page, 'Uphold').click()
    await settle()
    expect(button(dialog(), 'Uphold').disabled).toBe(true)
    type(dialog().querySelector('textarea')!, 'Advertising')
    button(dialog(), 'Uphold').click()
    await settle()
    expect(calls.find((call) => call.method === 'POST')?.body).toEqual({ decision: 'resolve', remove: true, reason: 'Advertising' })
  })
  it('dismisses without a reason', async () => {
    const calls = serve({ 'GET /staff/reports?state=open': { total: 1, items: [item] }, 'POST /staff/reports/1': null })
    const page = show(() => <Reports />)
    await settle()
    button(page, 'Dismiss').click()
    await settle()
    button(dialog(), 'Dismiss').click()
    await settle()
    expect(calls.find((call) => call.method === 'POST')?.body).toEqual({ decision: 'dismiss', reason: '' })
  })
})

describe('the report dialog', () => {
  it('asks for a reason, and for a note with "Something else"', async () => {
    const calls = serve({ 'POST /reports': null })
    show(() => null)
    openReport(12)
    await settle()
    const send = () => button(dialog(), 'Send the report')
    expect(send().disabled).toBe(true)
    dialog().querySelector<HTMLInputElement>('input[value=other]')!.click()
    expect(send().disabled).toBe(true)
    type(dialog().querySelector('textarea')!, 'It is odd')
    expect(send().disabled).toBe(false)
    send().click()
    await settle()
    expect(calls).toEqual([{ method: 'POST', path: '/reports', body: { postId: 12, reason: 'other', note: 'It is odd' } }])
    expect(dialog().textContent).toContain('Thank you.')
    button(dialog(), 'Close').click()
    await settle()
    expect(isOpen()).toBe(false)
  })
})

describe('members', () => {
  const details = { ...author, bio: '', solutionCount: 0, history, canSanction: true, canSetRole: true, sanctions: [], posts: [] }
  it('suspends for the days chosen', async () => {
    window.history.replaceState(null, '', '/staff/members?m=ann')
    const calls = serve({ 'GET /staff/members/ann': details, 'POST /staff/members/ann/sanctions': null })
    const page = show(() => <Members />)
    await settle()
    button(page, 'Sanction').click()
    await settle()
    expect(dialog().querySelector('select')!.value).toBe('7')
    pick(dialog().querySelector('select')!, '30')
    type(dialog().querySelector('textarea')!, 'Insults')
    button(dialog(), 'Apply').click()
    await settle()
    expect(calls.find((call) => call.method === 'POST')?.body).toEqual({ kind: 'suspension', days: 30, reason: 'Insults' })
  })
  it('bans without an end by default', async () => {
    window.history.replaceState(null, '', '/staff/members?m=ann')
    const calls = serve({ 'GET /staff/members/ann': details, 'POST /staff/members/ann/sanctions': null })
    const page = show(() => <Members />)
    await settle()
    button(page, 'Sanction').click()
    await settle()
    dialog().querySelector<HTMLInputElement>('input[value=ban]')!.click()
    type(dialog().querySelector('textarea')!, 'Fraud')
    button(dialog(), 'Apply').click()
    await settle()
    expect(calls.find((call) => call.method === 'POST')?.body).toEqual({ kind: 'ban', reason: 'Fraud' })
  })
  it('offers nothing the staff member may not do', async () => {
    window.history.replaceState(null, '', '/staff/members?m=ann')
    serve({ 'GET /staff/members/ann': { ...details, canSanction: false, canSetRole: false } })
    const page = show(() => <Members />)
    await settle()
    expect(page.textContent).toContain('Trust level')
    expect(() => button(page, 'Sanction')).toThrow()
    expect(() => button(page, 'Make moderator')).toThrow()
  })
})

describe('the topic tools', () => {
  const topic = { id: 5, slug: 's', title: 'A topic', kind: 'question', state: 'published', ideaStatus: null, category: { slug: 'vps', name: 'VPS', icon: 'Forum' }, pinned: false, locked: false, posts: [{ id: 50, position: 1 }] } as unknown as Topic
  const other = { id: 7, slug: 'o', title: 'The other', kind: 'question', state: 'published', posts: [] }
  it('reads a topic number or an address', () => {
    expect(topicNumber(' #12 ')).toBe(12)
    expect(topicNumber('https://forum.kmerhosting.com/fr/topics/34/a-b?page=2')).toBe(34)
    for (const bad of ['', 'abc', '0', '12abc', '/topics/', '/topics/1x']) expect(topicNumber(bad)).toBeNull()
  })
  it('pins, then offers to unpin', async () => {
    const calls = serve({ 'PATCH /staff/topics/5': null })
    const page = show(() => <TopicModeration topic={topic} />)
    button(page, 'Pin').click()
    await settle()
    expect(calls[0].body).toEqual({ pinned: true })
    expect(button(page, 'Unpin')).toBeTruthy()
    expect(page.textContent).toContain('The topic is pinned.')
  })
  it('merges only into a topic it has found', async () => {
    const calls = serve({ 'GET /staff/topics/7': other, 'POST /staff/topics/5/merge': { id: 7, url: '#merged' } })
    const page = show(() => <TopicModeration topic={topic} />)
    button(page, 'Merge').click()
    await settle()
    const field = dialog().querySelector<HTMLInputElement>('#kf-merge')!
    type(field, '5')
    await settle()
    expect(dialog().textContent).toContain('Choose another topic than this one.')
    type(field, '99')
    await settle()
    expect(button(dialog(), 'Merge').disabled).toBe(true)
    type(field, '7')
    await settle()
    expect(dialog().textContent).toContain('The other')
    button(dialog(), 'Merge').click()
    await settle()
    expect(calls.at(-1)).toEqual({ method: 'POST', path: '/staff/topics/5/merge', body: { into: 7, reason: '' } })
  })
  it('splits the chosen replies', async () => {
    const full = { ...other, id: 5, posts: [1, 2, 3].map((position) => ({ id: position, position, state: 'published', createdAt: '', author: 'bob', excerpt: `Reply ${position}` })) }
    const calls = serve({
      'GET /staff/topics/5': full,
      'GET /categories': [{ slug: 'vps', name: 'VPS', topicKinds: ['question'], children: [] }, { slug: 'talk', name: 'Talk', topicKinds: ['discussion'], children: [] }],
      'POST /staff/topics/5/split': { id: 8, url: '#split' },
    })
    const page = show(() => <TopicModeration topic={topic} />)
    button(page, 'Split').click()
    await settle()
    expect(dialog().querySelectorAll('input[type=checkbox]')).toHaveLength(2)
    dialog().querySelector<HTMLInputElement>('#kf-split-3')!.click()
    type(dialog().querySelector<HTMLInputElement>('#kf-split-title')!, 'Another subject')
    // The type follows what the category accepts.
    pick(dialog().querySelector('select')!, 'talk')
    button(dialog(), 'Split').click()
    await settle()
    expect(calls.at(-1)?.body).toEqual({ positions: [3], title: 'Another subject', category: 'talk', kind: 'discussion', reason: '' })
  })
  it('only restores a deleted topic', () => {
    serve({})
    const page = show(() => <TopicModeration topic={{ ...topic, state: 'deleted' }} />)
    expect(Array.from(page.querySelectorAll('.kf-staff-tools > .kf-staff-actions button')).map((item) => item.textContent?.trim())).toEqual(['Restore'])
  })
})

describe('categories', () => {
  const category = (id: number, slug: string, position: number, parent: string | null = null) => ({ id, slug, name: slug, description: '', icon: 'Forum', parent, position, topicKinds: ['question'], postRole: 'member', docsUrl: null, prefersSupport: false, archived: false, topicCount: 0, postCount: 0 }) as StaffCategory
  const all = [category(1, 'a', 10), category(2, 'b', 20), category(3, 'b2', 20, 'b'), category(4, 'b1', 10, 'b'), category(5, 'c', 30)]
  it('lists the children under their parent and moves within a level', () => {
    expect(tree(all).map((item) => item.slug)).toEqual(['a', 'b', 'b1', 'b2', 'c'])
    expect(moved(all, 'c', -1)).toEqual(['a', 'c', 'b', 'b1', 'b2'])
    expect(moved(all, 'b1', 1)).toEqual(['a', 'b', 'b2', 'b1', 'c'])
    expect(moved(all, 'a', -1)).toBeNull()
    expect(moved(all, 'b2', 1)).toBeNull()
  })
  it('sends the whole order', async () => {
    const calls = serve({ 'GET /staff/categories': all, 'PUT /staff/categories/order': null })
    const page = show(() => <Categories />)
    await settle()
    page.querySelectorAll<HTMLButtonElement>('.kf-staff-row .cds--btn--icon-only')[1].click()
    await settle()
    expect(calls.find((call) => call.method === 'PUT')?.body).toEqual({ slugs: ['b', 'b1', 'b2', 'a', 'c'] })
  })
})

describe('settings', () => {
  const settings = {
    registration_open: true, embeddings_enabled: true, first_posts_to_review: 2, rules_version: 1,
    trust: { '1': { posts: 3, days: 2 }, '2': { posts: 20, days: 14, reputation: 50 }, '3': { posts: 100, days: 60 }, report_days: 90 },
    reputation: { vote_up: 10, vote_down: -2, reaction: 2, solution: 25, daily_cap: 200 },
    limits: { topic: { day: [3, 10, 30, 50, 500] }, links: [1, 3, 10, null, null] },
  }
  it('reads whole numbers only', () => {
    expect([whole('12'), whole('-2'), whole(''), whole('1.5'), whole('x')]).toEqual([12, -2, null, null, null])
  })
  it('saves only the group that changed', async () => {
    const calls = serve({ 'GET /staff/settings': settings, 'PUT /staff/settings/limits': null })
    const page = show(() => <Settings />)
    await settle()
    expect(() => button(page, 'Save')).toThrow()
    const field = (label: string) => page.querySelector<HTMLInputElement>(`input[aria-label="${label}"]`)!
    type(field('Topics, per day, Member'), '')
    expect(button(page, 'Save').disabled).toBe(true)
    type(field('Topics, per day, Member'), '12')
    type(field('Links in one post, Regular'), '')
    button(page, 'Save').click()
    await settle()
    expect(calls.at(-1)).toEqual({ method: 'PUT', path: '/staff/settings/limits', body: { value: { topic: { day: [3, 12, 30, 50, 500] }, links: [1, 3, null, null, null] } } })
    expect(() => button(page, 'Save')).toThrow()
  })
  it('puts back what was saved', async () => {
    serve({ 'GET /staff/settings': settings })
    const page = show(() => <Settings />)
    await settle()
    const field = page.querySelector<HTMLInputElement>('input[aria-label="First posts to review"]')!
    type(field, '5')
    button(page, 'Undo').click()
    expect(field.value).toBe('2')
  })
})

describe('statistics', () => {
  it('writes durations and scales', () => {
    expect(duration(20)).toBe('1 min')
    expect(duration(7500)).toBe('2 hr 5 min')
    expect(duration(90000)).toBe('1 day 1 hr')
    expect([0, 2, 3, 9, 12, 41, 100, 1200].map(scaleTop)).toEqual([2, 2, 4, 10, 20, 50, 100, 2000])
  })
  it('names each day for the keyboard and in the table', () => {
    const days = [3, 0, 6].map((topics, index) => ({ day: `2026-12-0${index + 1}`, topics, posts: 0, newMembers: 0, activeMembers: 0, solved: 0 }))
    const page = show(() => <Columns days={days} series="topics" />)
    const plot = page.querySelector<HTMLElement>('[role=img]')!
    expect(plot.getAttribute('aria-label')).toContain('Total: 9')
    plot.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true }))
    expect(page.querySelector('.kf-staff-chart__value')?.textContent).toBe('Dec 3: 6')
    expect(page.querySelectorAll('tbody tr')).toHaveLength(3)
    expect(page.querySelectorAll<HTMLElement>('.kf-staff-chart__column')[2].style.blockSize).toBe('60%')
  })
})

describe('the audit log', () => {
  it('says what was done and links to it', async () => {
    serve({ 'GET /staff/audit?': [{ id: 9, action: 'post.reject', targetType: 'post', targetId: '4', reason: 'Spam', before: { state: 'held' }, after: null, createdAt: '2026-12-28T06:35:00Z', actor: 'mod', post: { topicId: 3, position: 31 } }] })
    const page = show(() => <Audit />)
    await settle()
    expect(page.textContent).toContain('Rejected a post')
    expect(Array.from(page.querySelectorAll('a')).map((link) => link.getAttribute('href'))).toContain('/topics/3?page=2#post-31')
  })
})

describe('texts', () => {
  it('has every text the staff area asks for', () => {
    const missing = readdirSync(__dirname)
      .filter((name) => name.endsWith('.tsx') && !name.includes('.test.'))
      .flatMap((name) => Array.from(readFileSync(join(__dirname, name), 'utf8').matchAll(/'((?:moderation|admin)(?:\.[a-z_A-Z0-9]+)+)'/g), (match) => match[1]))
      .filter((key) => !(key in messages))
    expect(missing).toEqual([])
  })
  it('has a text for every value of the lists', () => {
    const groups: Record<string, string[]> = {
      'moderation.section': ['overview', 'reviews', 'reports', 'members', 'tags', 'words', 'addresses', 'categories', 'settings', 'audit'],
      'moderation.lead': ['overview', 'reviews', 'reports', 'members', 'tags', 'words', 'addresses', 'categories', 'settings', 'audit'],
      'moderation.hold': ['first_posts', 'links', 'words', 'duplicate', 'secrets', 'reports', 'new_account'],
      'moderation.post_state': ['published', 'held', 'deleted'],
      'moderation.topic': ['move', 'merge', 'split', 'idea', 'delete', 'restore', 'pinned_on', 'pinned_off', 'locked_on', 'locked_off'],
      'moderation.reason': ['spam', 'fraud', 'illegal', 'abuse', 'private_data', 'off_topic', 'other'].flatMap((name) => [name, `${name}_text`]),
      'admin.limit': ['topic', 'reply', 'edit', 'vote', 'reaction', 'follow', 'report', 'upload', 'links', 'per_minute', 'per_hour', 'per_day'],
      'admin.audit': ['', 'post', 'topic', 'member', 'category', 'tag', 'word_rule', 'setting', 'address'].map((name) => `type_${name || 'all'}`),
    }
    expect(Object.entries(groups).flatMap(([area, names]) => names.map((name) => `${area}.${name}`)).filter((key) => !(key in messages))).toEqual([])
  })
})
