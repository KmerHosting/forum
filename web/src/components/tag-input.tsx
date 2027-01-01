// Tags of a topic: typed one by one, with the known ones suggested.
import { createSignal, For, onCleanup, Show } from 'solid-js'
import { DismissibleTag } from '@/carbon/layout'
import { uid } from '@/carbon/util'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'

export const MAX_TAGS = 5

/** "Node JS " is "node-js": lower case letters, digits, dots and dashes, 30 at most. */
export function tagSlug(text: string): string {
  return text.toLowerCase().normalize('NFKD').replace(/[̀-ͯ]/g, '').replace(/[^a-z0-9.]+/g, '-').replace(/[.-]*([.-])[.-]*/g, '$1').slice(0, 30).replace(/^[.-]+|[.-]+$/g, '')
}

export function TagInput(props: { value: string[]; onChange: (tags: string[]) => void; disabled?: boolean }) {
  const id = uid('kf-tags')
  const [text, setText] = createSignal('')
  const [known, setKnown] = createSignal<Array<{ slug: string; topicCount: number }>>([])
  const [active, setActive] = createSignal(-1)
  let input!: HTMLInputElement
  let timer = 0
  let request: AbortController | undefined
  const full = () => props.value.length >= MAX_TAGS
  const close = () => {
    window.clearTimeout(timer)
    request?.abort()
    setKnown([])
    setActive(-1)
  }
  onCleanup(close)
  const add = (raw: string) => {
    const slug = tagSlug(raw)
    close()
    setText('')
    if (slug && !props.value.includes(slug) && !full()) props.onChange([...props.value, slug])
  }
  const suggest = (raw: string) => {
    close()
    const query = tagSlug(raw)
    if (!query) return
    timer = window.setTimeout(async () => {
      request = new AbortController()
      try {
        const answer = await api<Array<{ slug: string; topicCount: number }>>('GET', `/tags?q=${encodeURIComponent(query)}`, undefined, request.signal)
        setKnown(answer.filter((tag) => !props.value.includes(tag.slug)).slice(0, 6))
      } catch {
        setKnown([])
      }
    }, 200)
  }
  return (
    <div class="kf-tag-input">
      <label class="cds--label" for={id}>{t('ui.new.tags')}</label>
      <Show when={props.value.length}>
        <div class="kf-tag-input__chosen">
          <For each={props.value}>
            {(tag) => <DismissibleTag data-kh-track="tag_input.tag_remove" text={tag} type="gray" disabled={props.disabled} title={t('ui.new.tag_remove', { tag })} onClose={() => { props.onChange(props.value.filter((item) => item !== tag)); input.focus() }} />}
          </For>
        </div>
      </Show>
      <input
        ref={input}
        id={id}
        class="cds--text-input"
        type="text"
        maxLength={40}
        autocomplete="off"
        placeholder={full() ? '' : t('ui.new.tags_placeholder')}
        disabled={props.disabled || full()}
        value={text()}
        role="combobox"
        aria-expanded={known().length > 0}
        aria-controls={`${id}-list`}
        aria-autocomplete="list"
        aria-activedescendant={active() >= 0 ? `${id}-${active()}` : undefined}
        aria-describedby={`${id}-help`}
        onInput={(event) => {
          const value = event.currentTarget.value
          if (/[,;\s]$/.test(value) && tagSlug(value)) add(value)
          else {
            setText(value)
            suggest(value)
          }
        }}
        onKeyDown={(event) => {
          if (event.isComposing) return
          if (event.key === 'Enter') {
            event.preventDefault()
            add(active() >= 0 ? known()[active()].slug : text())
          } else if (event.key === 'Escape' && known().length) {
            event.preventDefault()
            close()
          } else if ((event.key === 'ArrowDown' || event.key === 'ArrowUp') && known().length) {
            event.preventDefault()
            setActive((active() + (event.key === 'ArrowDown' ? 1 : -1) + known().length) % known().length)
          } else if (event.key === 'Backspace' && !text() && props.value.length) {
            props.onChange(props.value.slice(0, -1))
          }
        }}
        onBlur={() => {
          // A tag typed but not confirmed is meant to be kept.
          if (text()) add(text())
          close()
        }}
      />
      <ul id={`${id}-list`} class="kf-suggestions" role="listbox" aria-label={t('ui.tags.title')} hidden={!known().length}>
        <For each={known()}>
          {(tag, index) => (
            <li id={`${id}-${index()}`} role="option" aria-selected={index() === active()} onPointerDown={(event) => { event.preventDefault(); add(tag.slug) }}>
              <span>{tag.slug}</span><span class="kf-quiet">{tag.topicCount}</span>
            </li>
          )}
        </For>
      </ul>
      <p id={`${id}-help`} class="cds--form__helper-text">{t('ui.new.tags_help', { max: MAX_TAGS })}</p>
    </div>
  )
}
