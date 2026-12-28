import { afterEach, expect, it, vi } from 'vitest'
import { fakeApi, openPage, type } from '@/components/testing'

const pause = (ms = 0) => new Promise((resolve) => setTimeout(resolve, ms))
afterEach(() => vi.unstubAllGlobals())

it('keeps what was typed in the search before its component arrived', async () => {
  await openPage({}, '<kh-island data-name="SearchBox" data-props="{}"><form><input name="q" value=""></form></kh-island>')
  window.history.replaceState({}, '', '/')
  fakeApi({ 'GET /api/search': { body: { results: [] } } })
  type(document.querySelector('input')!, 'ssh')
  const { mountIslands } = await import('@/islands/mount')
  await mountIslands()
  const field = document.querySelector<HTMLInputElement>('input[name="q"]')!
  expect(field.getAttribute('role')).toBe('combobox')
  expect(field.value).toBe('ssh')
  expect(document.activeElement).toBe(field)
})

it('leaves the server HTML when a component is unknown', async () => {
  await openPage({}, '<kh-island data-name="Nothing" data-props="{}"><a href="/x">Link</a></kh-island>')
  const { mountIslands } = await import('@/islands/mount')
  await mountIslands()
  expect(document.querySelector('kh-island a')).not.toBeNull()
})

it('adds one copy button to each code block', async () => {
  await openPage({}, '<div class="kf-prose"><div class="kf-code"><div class="kf-code-head"><span>Bash</span></div><pre><code>ls -l</code></pre></div></div>')
  const write = vi.fn(async () => {})
  Object.defineProperty(navigator, 'clipboard', { value: { writeText: write }, configurable: true })
  const { enhance } = await import('@/components/enhance')
  enhance()
  enhance()
  const buttons = document.querySelectorAll<HTMLButtonElement>('.kf-code-head button')
  expect(buttons).toHaveLength(1)
  buttons[0].click()
  await pause()
  expect(write).toHaveBeenCalledWith('ls -l')
  expect(buttons[0].textContent).toBe('Copied')
})

it('changes one filter and goes back to the first page', async () => {
  const { filterHref } = await import('@/components/list-filters')
  expect(filterHref('kind', 'idea', 'http://x/fr/c/vps?sort=new&page=4')).toBe('/fr/c/vps?sort=new&kind=idea')
  expect(filterHref('kind', '', 'http://x/?kind=idea&page=2')).toBe('/')
})

it('writes tags as the server wants them', async () => {
  const { tagSlug } = await import('@/components/tag-input')
  expect(tagSlug('  Node JS ')).toBe('node-js')
  expect(tagSlug('Réseau')).toBe('reseau')
  expect(tagSlug('ubuntu-24.04')).toBe('ubuntu-24.04')
  expect(tagSlug('a..b--c.')).toBe('a.b-c')
  expect(tagSlug('!!')).toBe('')
})

it('sends a pasted image and puts its Markdown where the text was', async () => {
  await openPage()
  fakeApi({})
  const { render } = await import('solid-js/web')
  const { createSignal } = await import('solid-js')
  const { MarkdownEditor } = await import('@/components/markdown-editor')
  let finish!: () => void
  const headers: Record<string, string> = {}
  vi.stubGlobal('XMLHttpRequest', class extends EventTarget {
    upload = new EventTarget()
    status = 200
    responseText = JSON.stringify({ key: 'k', url: '/media/k', width: 1, height: 1, markdown: '![shot](/media/k/800.webp)' })
    open() {}
    setRequestHeader(name: string, value: string) { headers[name] = value }
    send() { finish = () => this.dispatchEvent(new Event('load')) }
  })
  const [text, setText] = createSignal('Before ')
  const busy: boolean[] = []
  const dispose = render(() => <MarkdownEditor label="Text" value={text()} onChange={setText} onBusy={(value) => busy.push(value)} />, document.body.appendChild(document.createElement('div')))
  const field = document.querySelector<HTMLTextAreaElement>('textarea')!
  field.setSelectionRange(7, 7)
  const paste = new Event('paste', { bubbles: true, cancelable: true })
  Object.assign(paste, { clipboardData: { files: [new File(['x'], 'shot.png', { type: 'image/png' })] } })
  field.dispatchEvent(paste)
  expect(paste.defaultPrevented).toBe(true)
  await pause()
  expect(text()).toMatch(/^Before !\[Sending image \d+\]\(\)$/)
  // The member goes on writing meanwhile.
  type(field, `${text()} after`)
  finish()
  await pause()
  expect(text()).toBe('Before ![shot](/media/k/800.webp) after')
  expect(headers['x-csrf-token']).toBe('token')
  expect(busy).toEqual([true, false])
  dispose()
})
