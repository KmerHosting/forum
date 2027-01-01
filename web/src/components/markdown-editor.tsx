// The forum's own Markdown editor: a plain textarea with buttons, shortcuts, images, mentions and a
// preview rendered by the server, so what is shown is what will be published.
import { createEffect, createSignal, For, on, onCleanup, onMount, Show, type JSX } from 'solid-js'
import { Code, Column, Image, Link, ListBulleted, ListNumbered, Quotes, CodeBlock, TextBold, TextItalic } from '@/carbon/icons'
import type { CarbonIcon } from '@/carbon/icon'
import { InlineLoading } from '@/carbon/layout'
import { uid } from '@/carbon/util'
import { Avatar } from '@/components/avatar'
import { caretPosition } from '@/components/caret'
import { changedRange, codeBlock, link, mentionAt, newLine, prefixLines, quote, wrap, type EditorState, type QuoteSource } from '@/components/editor-commands'
import { enhance } from '@/components/enhance'
import { failureText, notify } from '@/components/toasts'
import { IMAGE_TYPES, uploadImage } from '@/components/upload'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'
import type { Author, Upload } from '@/lib/types'
import { viewer } from '@/lib/viewer'

export const MAX_LENGTH = 40_000
const CODE_LANGUAGES = ['bash', 'text', 'json', 'yaml', 'nginx', 'php', 'python', 'javascript', 'html', 'css', 'sql', 'rust', 'ini']
const SPLIT_KEY = 'kf-editor-split'

export type EditorHandle = {
  focus: () => void
  /** Adds a quote where the caret is, with who wrote it and where. */
  quote: (text: string, from?: QuoteSource) => void
}

function remembered() {
  try { return localStorage.getItem(SPLIT_KEY) === '1' } catch { return false }
}

export function MarkdownEditor(props: {
  label: string
  hideLabel?: boolean
  value: string
  onChange: (value: string) => void
  placeholder?: string
  rows?: number
  invalidText?: string
  disabled?: boolean
  onSubmit?: () => void
  /** Images are being sent: publishing now would leave them out. */
  onBusy?: (busy: boolean) => void
  handle?: (handle: EditorHandle) => void
  note?: JSX.Element
}) {
  const id = uid('kf-editor')
  const [mode, setMode] = createSignal<'write' | 'preview'>('write')
  const [split, setSplit] = createSignal(remembered())
  const [html, setHtml] = createSignal('')
  const [previewing, setPreviewing] = createSignal(false)
  const [previewFailure, setPreviewFailure] = createSignal('')
  const [language, setLanguage] = createSignal('bash')
  const [dragging, setDragging] = createSignal(false)
  const [uploads, setUploads] = createSignal<Array<{ id: number; name: string; percent: number }>>([])
  const [people, setPeople] = createSignal<Author[]>([])
  const [active, setActive] = createSignal(0)
  const [spot, setSpot] = createSignal({ left: 0, top: 0 })
  let field!: HTMLTextAreaElement
  let file!: HTMLInputElement
  let preview: HTMLDivElement | undefined
  let previewRequest: AbortController | undefined
  let previewTimer = 0
  let peopleRequest: AbortController | undefined
  let peopleTimer = 0
  let sequence = 0

  const state = (): EditorState => ({ text: field.value, start: field.selectionStart, end: field.selectionEnd })

  /** Changes the text through the browser's own editing, so that undo works. */
  const apply = (next: EditorState) => {
    const { start, end, insert } = changedRange(field.value, next.text)
    field.focus()
    if (start !== end || insert) {
      field.setSelectionRange(start, end)
      const done = typeof document.execCommand === 'function' && (insert ? document.execCommand('insertText', false, insert) : document.execCommand('delete'))
      if (!done || field.value !== next.text) field.value = next.text
    }
    field.setSelectionRange(next.start, next.end)
    props.onChange(field.value)
  }

  /** Changes a part of the text without moving what the member is doing elsewhere in it. */
  const swap = (before: string, after: string) => {
    const at = field.value.indexOf(before)
    if (at === -1) return
    const { selectionStart, selectionEnd } = field
    const shift = (position: number) => (position <= at ? position : position >= at + before.length ? position + after.length - before.length : at + after.length)
    field.value = field.value.slice(0, at) + after + field.value.slice(at + before.length)
    field.setSelectionRange(shift(selectionStart), shift(selectionEnd))
    props.onChange(field.value)
  }

  const mayUpload = Boolean(viewer.member && (viewer.member.trustLevel > 0 || viewer.member.role !== 'member'))
  const refuseImages = () => { notify({ kind: 'warning', title: t('ui.editor.image_new_member') }) }
  const sendImages = async (files: File[]) => {
    if (!files.length) return
    if (!mayUpload) return refuseImages()
    await Promise.all(files.map(async (image) => {
      sequence += 1
      const upload = { id: sequence, name: image.name || t('ui.editor.image'), percent: 0 }
      const mark = `![${t('ui.editor.uploading')} ${sequence}]()`
      setUploads((all) => [...all, upload])
      const now = state()
      apply({ text: `${now.text.slice(0, now.end)}${mark}${now.text.slice(now.end)}`, start: now.end + mark.length, end: now.end + mark.length })
      try {
        const sent = await uploadImage<Upload>('/uploads', image, (percent) => setUploads((all) => all.map((item) => (item.id === upload.id ? { ...item, percent } : item))))
        swap(mark, sent.markdown)
      } catch (error) {
        swap(mark, '')
        notify({ kind: 'error', title: t('ui.editor.image_failed', { name: upload.name }), subtitle: failureText(error) })
      } finally {
        setUploads((all) => all.filter((item) => item.id !== upload.id))
      }
    }))
  }
  createEffect(on(uploads, (all) => props.onBusy?.(all.length > 0), { defer: true }))

  // Preview -----------------------------------------------------------------------------------
  const refresh = async () => {
    previewRequest?.abort()
    const body = props.value
    if (!body.trim()) {
      setHtml('')
      setPreviewing(false)
      return
    }
    const request = new AbortController()
    previewRequest = request
    setPreviewing(true)
    setPreviewFailure('')
    try {
      const answer = await api<{ html: string }>('POST', '/preview', { body }, request.signal)
      setHtml(answer.html)
    } catch (error) {
      if (!request.signal.aborted) setPreviewFailure(failureText(error))
    } finally {
      if (previewRequest === request) setPreviewing(false)
    }
  }
  createEffect(on([() => props.value, split, mode], ([, both, tab]) => {
    window.clearTimeout(previewTimer)
    if (tab === 'preview') void refresh()
    else if (both) previewTimer = window.setTimeout(() => void refresh(), 900)
  }))
  createEffect(on(html, (value) => {
    if (!preview) return
    // Written and cleaned by the server, like a published post.
    preview.innerHTML = value
    enhance(preview)
  }))

  // Mentions ----------------------------------------------------------------------------------
  const closePeople = () => {
    window.clearTimeout(peopleTimer)
    peopleRequest?.abort()
    setPeople([])
  }
  const lookForPeople = () => {
    const found = field.selectionStart === field.selectionEnd ? mentionAt(field.value, field.selectionStart) : null
    if (!found) return closePeople()
    window.clearTimeout(peopleTimer)
    peopleTimer = window.setTimeout(async () => {
      peopleRequest?.abort()
      const request = new AbortController()
      peopleRequest = request
      try {
        const answer = await api<Author[]>('GET', `/mentions?q=${encodeURIComponent(found.query)}`, undefined, request.signal)
        if (request.signal.aborted) return
        const position = caretPosition(field, found.from)
        setSpot({ left: Math.max(0, Math.min(position.left, field.clientWidth - 240)), top: Math.min(position.top, field.clientHeight) })
        setActive(0)
        setPeople(answer.slice(0, 8))
      } catch {
        setPeople([])
      }
    }, 150)
  }
  const choose = (person: Author) => {
    const found = mentionAt(field.value, field.selectionStart)
    closePeople()
    if (!found) return
    const text = `@${person.handle} `
    const caret = found.from + text.length
    apply({ text: field.value.slice(0, found.from) + text + field.value.slice(field.selectionStart), start: caret, end: caret })
  }

  // Buttons and keys --------------------------------------------------------------------------
  const tools: Array<{ label: string; key?: string; hint?: string; icon: CarbonIcon; run: () => void }> = [
    { label: t('ui.editor.bold'), key: 'b', icon: TextBold, run: () => apply(wrap(state(), '**', t('ui.editor.text'))) },
    { label: t('ui.editor.italic'), key: 'i', icon: TextItalic, run: () => apply(wrap(state(), '*', t('ui.editor.text'))) },
    { label: t('ui.editor.link'), key: 'k', icon: Link, run: () => apply(link(state(), t('ui.editor.text'))) },
    { label: t('ui.editor.image'), hint: mayUpload ? undefined : t('ui.editor.image_new_member'), icon: Image, run: () => (mayUpload ? file.click() : refuseImages()) },
    { label: t('ui.editor.list'), icon: ListBulleted, run: () => apply(prefixLines(state(), 'list')) },
    { label: t('ui.editor.ordered'), icon: ListNumbered, run: () => apply(prefixLines(state(), 'ordered')) },
    { label: t('ui.editor.quote'), icon: Quotes, run: () => apply(prefixLines(state(), 'quote')) },
    { label: t('ui.editor.code'), key: 'e', icon: Code, run: () => apply(wrap(state(), '`', t('ui.editor.code_text'))) },
  ]
  const apple = /Mac|iPhone|iPad/.test(navigator.platform)
  const hint = (tool: { label: string; key?: string; hint?: string }) => tool.hint ?? (tool.key ? `${tool.label} (${apple ? 'Cmd' : 'Ctrl'}+${tool.key.toUpperCase()})` : tool.label)

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.isComposing) return
    if (people().length) {
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
        event.preventDefault()
        setActive((active() + (event.key === 'ArrowDown' ? 1 : -1) + people().length) % people().length)
        return
      }
      if (event.key === 'Enter' || event.key === 'Tab') {
        event.preventDefault()
        choose(people()[active()])
        return
      }
      if (event.key === 'Escape') {
        event.preventDefault()
        event.stopPropagation()
        closePeople()
        return
      }
    }
    if ((event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey) {
      if (event.key === 'Enter') {
        event.preventDefault()
        props.onSubmit?.()
        return
      }
      const tool = tools.find((item) => item.key === event.key.toLowerCase())
      if (tool) {
        event.preventDefault()
        tool.run()
      }
      return
    }
    if (event.key === 'Enter' && !event.shiftKey) {
      const next = newLine(state())
      if (next) {
        event.preventDefault()
        apply(next)
      }
    }
  }

  const images = (data: DataTransfer | null) => Array.from(data?.files ?? []).filter((item) => item.type.startsWith('image/'))
  const length = () => Array.from(props.value).length

  onMount(() => props.handle?.({
    focus: () => { setMode('write'); field.focus() },
    quote: (text, from) => { setMode('write'); apply(quote(state(), text, from)) },
  }))
  // The owner changed the text (a draft came back): the field follows.
  createEffect(() => { if (field.value !== props.value) field.value = props.value })
  onCleanup(() => {
    window.clearTimeout(previewTimer)
    previewRequest?.abort()
    closePeople()
  })

  return (
    <div class="kf-editor" classList={{ 'kf-editor--split': split() && mode() === 'write', 'kf-editor--invalid': Boolean(props.invalidText) }}>
      <label class={props.hideLabel ? 'cds--visually-hidden' : 'cds--label'} for={id}>{props.label}</label>
      <div class="kf-editor__frame">
        <div class="kf-editor__bar">
          <div class="kf-editor__modes" role="group" aria-label={t('ui.editor.mode')}>
            <button data-kh-track="markdown_editor.write" type="button" aria-pressed={mode() === 'write'} onClick={() => setMode('write')}>{t('ui.editor.write')}</button>
            <button data-kh-track="markdown_editor.preview" type="button" aria-pressed={mode() === 'preview'} onClick={() => setMode('preview')}>{t('ui.editor.preview')}</button>
          </div>
          <Show when={mode() === 'write'}>
            <div class="kf-editor__tools" role="toolbar" aria-label={t('ui.editor.tools')}>
              <For each={tools}>
                {(tool) => {
                  const Icon = tool.icon
                  return <button data-kh-track="markdown_editor.tool" type="button" class="kf-tool" aria-label={tool.label} title={hint(tool)} disabled={props.disabled} onClick={tool.run}><Icon size={16} /></button>
                }}
              </For>
              <span class="kf-tool-group">
                <button data-kh-track="markdown_editor.code_block" type="button" class="kf-tool" aria-label={t('ui.editor.code_block')} title={t('ui.editor.code_block')} disabled={props.disabled} onClick={() => apply(codeBlock(state(), language() === 'text' ? '' : language()))}><CodeBlock size={16} /></button>
                <select data-kh-track="markdown_editor.code_language" class="kf-tool-select" aria-label={t('ui.editor.code_language')} value={language()} disabled={props.disabled} onChange={(event) => setLanguage(event.currentTarget.value)}>
                  <For each={CODE_LANGUAGES}>{(name) => <option value={name}>{name}</option>}</For>
                </select>
              </span>
              <button data-kh-track="markdown_editor.split" type="button" class="kf-tool kf-tool--split" aria-label={t('ui.editor.split')} title={t('ui.editor.split')} aria-pressed={split()} onClick={() => {
                setSplit(!split())
                try { localStorage.setItem(SPLIT_KEY, split() ? '1' : '0') } catch { /* storage blocked */ }
              }}><Column size={16} /></button>
            </div>
          </Show>
          <input data-kh-track="markdown_editor.from" ref={file} type="file" class="cds--visually-hidden" tabIndex={-1} aria-hidden="true" accept={IMAGE_TYPES.join(',')} multiple onChange={(event) => {
            const chosen = Array.from(event.currentTarget.files ?? [])
            event.currentTarget.value = ''
            void sendImages(chosen)
          }} />
        </div>
        <div class="kf-editor__panes">
          <div class="kf-editor__write" hidden={mode() !== 'write'}>
            <textarea
              ref={field}
              id={id}
              class="kf-editor__field"
              classList={{ 'kf-editor__field--drop': dragging() }}
              rows={props.rows ?? 10}
              placeholder={props.placeholder}
              disabled={props.disabled}
              dir="auto"
              aria-invalid={Boolean(props.invalidText)}
              aria-describedby={`${id}-foot`}
              aria-autocomplete="list"
              aria-controls={people().length ? `${id}-people` : undefined}
              aria-activedescendant={people().length ? `${id}-person-${active()}` : undefined}
              onInput={() => {
                props.onChange(field.value)
                lookForPeople()
              }}
              onKeyDown={onKeyDown}
              onBlur={() => window.setTimeout(closePeople, 150)}
              onPaste={(event) => {
                const found = images(event.clipboardData)
                if (!found.length) return
                event.preventDefault()
                void sendImages(found)
              }}
              onDragOver={(event) => {
                if (!event.dataTransfer?.types.includes('Files')) return
                event.preventDefault()
                setDragging(true)
              }}
              onDragLeave={() => setDragging(false)}
              onDrop={(event) => {
                setDragging(false)
                if (!event.dataTransfer?.files.length) return
                event.preventDefault()
                const found = images(event.dataTransfer)
                if (found.length) void sendImages(found)
                else notify({ kind: 'warning', title: t('ui.editor.image_type') })
              }}
            />
            <Show when={people().length}>
              <ul id={`${id}-people`} class="kf-people" role="listbox" aria-label={t('ui.editor.people')} style={{ left: `${spot().left}px`, top: `${spot().top}px` }}>
                <For each={people()}>
                  {(person, index) => (
                    <li id={`${id}-person-${index()}`} role="option" aria-selected={index() === active()} onPointerDown={(event) => { event.preventDefault(); choose(person) }}>
                      <Avatar author={person} class="kf-avatar--tiny" />
                      {person.handle}
                    </li>
                  )}
                </For>
              </ul>
            </Show>
          </div>
          <Show when={mode() === 'preview' || split()}>
            <div class="kf-editor__preview" role="region" aria-label={t('ui.editor.preview')} aria-busy={previewing()}>
              <Show when={previewFailure()}><p class="kf-quiet" role="alert">{previewFailure()}</p></Show>
              <Show when={!props.value.trim()}><p class="kf-quiet">{t('ui.editor.preview_empty')}</p></Show>
              <div ref={(element) => { preview = element; element.innerHTML = html(); enhance(element) }} class="kf-prose" dir="auto" hidden={!props.value.trim()} />
            </div>
          </Show>
        </div>
        <For each={uploads()}>
          {(upload) => (
            <div class="kf-upload">
              <InlineLoading description={t('ui.editor.sending', { name: upload.name, percent: upload.percent })} />
              <progress value={upload.percent} max="100" aria-label={upload.name} />
            </div>
          )}
        </For>
      </div>
      <div id={`${id}-foot`} class="kf-editor__foot">
        <Show when={props.invalidText} fallback={<span>{t('ui.editor.help')}</span>}><span class="kf-editor__error">{props.invalidText}</span></Show>
        {props.note}
        <span class="kf-editor__count" classList={{ 'kf-editor__error': length() > MAX_LENGTH }}>{t('ui.editor.count', { count: length(), max: MAX_LENGTH })}</span>
      </div>
    </div>
  )
}
