// Helpers of the tests: a page as the server writes it, and a fake API.
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { vi } from 'vitest'
import type { Viewer } from '@/lib/viewer'

export const member = { handle: 'ada', avatar: null, role: 'member' as const, trustLevel: 1, suspended: false, emailVerified: true, rulesAccepted: true, unread: 0 }

const nobody: Partial<Viewer> = { path: '/', theme: 'white', mfa: false }
const signedIn: Partial<Viewer> = { locale: 'en', path: '/', signedIn: true, csrf: 'token', turnstileSiteKey: 'site-key', member }

/** The English texts, as the build merges them. */
export function englishTexts(): Record<string, string> {
  const directory = join(process.cwd(), 'messages', 'en')
  return Object.assign({}, ...readdirSync(directory).map((name) => JSON.parse(readFileSync(join(directory, name), 'utf8')))) as Record<string, string>
}

/** A new page for this visitor. With `fresh`, the modules imported after it keep nothing from the test
 *  before, like those of a new tab. */
export async function openPage(visitor: Partial<Viewer> = {}, body = '', fresh = false) {
  if (fresh) vi.resetModules()
  document.head.innerHTML = ''
  document.body.innerHTML = `<script type="application/json" id="kh-viewer">${JSON.stringify({ ...signedIn, ...visitor })}</script>${body}`
  const { viewer } = await import('@/lib/viewer')
  Object.assign(viewer, nobody, signedIn, visitor)
  const { setMessages } = await import('@/lib/i18n')
  setMessages(englishTexts())
}

export type Call = { method: string; path: string; body: Record<string, unknown> | undefined }
type Answer = { status?: number; body?: unknown }

/** `answers` maps "POST /api/topics" to what it answers, or to a function of the call. A path that is
 *  not listed answers 404. */
export function fakeApi(answers: Record<string, Answer | ((call: Call) => Answer)>) {
  const calls: Call[] = []
  const fetcher = vi.fn(async (input: string, init: RequestInit = {}) => {
    const url = new URL(input, 'http://localhost')
    const call: Call = { method: init.method ?? 'GET', path: url.pathname + url.search, body: typeof init.body === 'string' ? JSON.parse(init.body) : undefined }
    calls.push(call)
    const found = answers[`${call.method} ${url.pathname}`]
    const { status = 200, body } = typeof found === 'function' ? found(call) : found ?? { status: 404, body: { error: { code: 'not_found', message: 'Not found' } } }
    return new Response(status === 204 ? null : JSON.stringify(body ?? {}), { status, headers: { 'content-type': 'application/json' } })
  })
  vi.stubGlobal('fetch', fetcher)
  return { calls, to: (method: string, path: string) => calls.filter((call) => call.method === method && call.path.split('?')[0] === path) }
}

export const refusal = (code: string, message = code, data: Record<string, unknown> = {}, status = 400): Answer => ({ status, body: { error: { code, message, ...data } } })

/** Types in a field as a person would. */
export function type(field: HTMLInputElement | HTMLTextAreaElement, text: string) {
  field.focus()
  field.value = text
  field.dispatchEvent(new Event('input', { bubbles: true }))
}

export function button(text: string, root: ParentNode = document): HTMLButtonElement {
  const found = Array.from(root.querySelectorAll('button')).find((item) => item.textContent?.trim() === text || item.getAttribute('aria-label') === text)
  if (!found) throw new Error(`No button "${text}" in ${root instanceof Element ? root.outerHTML.slice(0, 400) : 'the page'}`)
  return found
}
