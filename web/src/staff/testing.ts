// For the tests of this directory: a page with the English texts and an API that answers from a table.
import { render } from 'solid-js/web'
import type { JSX } from 'solid-js'
import { join } from 'node:path'
import { vi } from 'vitest'
import { setMessages } from '@/lib/i18n'
import { loadMessages } from '../../scripts/messages'

export const messages = loadMessages(join(__dirname, '../..'), 'en')

export type Call = { method: string; path: string; body: unknown }

/** Answers by "METHOD /path". A function gets the body; `Refusal` is an error of the server. */
export function serve(answers: Record<string, unknown>) {
  const calls: Call[] = []
  vi.stubGlobal('fetch', async (path: string, options: RequestInit) => {
    const call = { method: options.method ?? 'GET', path: path.replace(/^\/api/, ''), body: options.body ? JSON.parse(String(options.body)) : undefined }
    calls.push(call)
    const answer = answers[`${call.method} ${call.path}`]
    if (answer === undefined) return Response.json({ error: { code: 'not_found', message: `no answer for ${call.method} ${call.path}` } }, { status: 404 })
    if (answer instanceof Refusal) return Response.json({ error: { code: answer.code, message: answer.message } }, { status: 409 })
    return answer === null ? new Response(null, { status: 204 }) : Response.json(answer)
  })
  return calls
}

export class Refusal {
  constructor(public code: string, public message: string) {}
}

let stop: (() => void) | undefined

export function show(view: () => JSX.Element): HTMLElement {
  clean()
  setMessages(messages)
  const host = document.createElement('div')
  document.body.append(host)
  stop = render(view, host)
  return host
}

export function clean() {
  stop?.()
  stop = undefined
  document.body.replaceChildren()
}

/** Lets requests, effects and animation frames finish. */
export async function settle() {
  for (let turn = 0; turn < 4; turn += 1) await new Promise((resolve) => setTimeout(resolve, 5))
}

export function button(root: ParentNode, text: string): HTMLButtonElement {
  const found = Array.from(root.querySelectorAll('button')).find((item) => item.textContent?.trim() === text)
  if (!found) throw new Error(`no button "${text}" among: ${Array.from(root.querySelectorAll('button')).map((item) => item.textContent?.trim()).join(' | ')}`)
  return found
}

export function type(field: HTMLInputElement | HTMLTextAreaElement, text: string) {
  field.value = text
  field.dispatchEvent(new InputEvent('input', { bubbles: true }))
}

export function pick(select: HTMLSelectElement, value: string) {
  select.value = value
  select.dispatchEvent(new Event('change', { bubbles: true }))
}

/** The dialog that is open. */
export function dialog(): HTMLElement {
  const open = document.querySelector<HTMLElement>('.cds--modal.is-visible')
  if (!open) throw new Error('no dialog is open')
  return open
}
export const isOpen = () => document.querySelector('.cds--modal.is-visible') !== null
