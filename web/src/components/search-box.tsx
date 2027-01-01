// The search field of the header: the plain form of the shell, with topics suggested while typing.
import { createSignal, For, onCleanup, onMount, Show } from 'solid-js'
import { Search } from '@/carbon/icons'
import { uid } from '@/carbon/util'
import { topicHref } from '@/components/links'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'
import type { SearchHit } from '@/lib/types'
import { href } from '@/lib/viewer'

const DELAY = 250
const SHOWN = 6

export default function SearchBox(props: { query?: string }) {
  const id = uid('kf-search')
  const listId = `${id}-list`
  const [query, setQuery] = createSignal(props.query ?? new URLSearchParams(location.search).get('q') ?? '')
  const [hits, setHits] = createSignal<SearchHit[]>([])
  const [active, setActive] = createSignal(-1)
  const [open, setOpen] = createSignal(false)
  let input!: HTMLInputElement
  let root!: HTMLDivElement
  let timer = 0
  let request: AbortController | undefined

  const suggest = (text: string) => {
    window.clearTimeout(timer)
    request?.abort()
    setActive(-1)
    if (text.trim().length < 3) {
      setHits([])
      return
    }
    timer = window.setTimeout(async () => {
      request = new AbortController()
      try {
        const answer = await api<{ results: SearchHit[] }>('GET', `/search?q=${encodeURIComponent(text.trim())}`, undefined, request.signal)
        setHits(answer.results.slice(0, SHOWN))
        setOpen(true)
      } catch {
        // The form still searches when Enter is pressed.
        setHits([])
      }
    }, DELAY)
  }
  const target = (hit: SearchHit) => topicHref(hit.topic, hit.position)
  const shown = () => open() && hits().length > 0
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape' && shown()) {
      event.preventDefault()
      setOpen(false)
    } else if (shown() && (event.key === 'ArrowDown' || event.key === 'ArrowUp')) {
      event.preventDefault()
      const count = hits().length
      // -1 is the field itself, so the arrows can come back to it.
      setActive(((active() + 1 + (event.key === 'ArrowDown' ? 1 : -1) + count + 1) % (count + 1)) - 1)
    } else if (event.key === 'Enter' && shown() && active() >= 0) {
      event.preventDefault()
      location.assign(target(hits()[active()]))
    }
  }

  onMount(() => {
    const outside = (event: PointerEvent) => { if (event.target instanceof Node && !root.contains(event.target)) setOpen(false) }
    // "/" goes to the search, unless something is being typed.
    const slash = (event: KeyboardEvent) => {
      const element = event.target as HTMLElement
      if (event.key !== '/' || event.ctrlKey || event.metaKey || event.altKey || element.closest('input, textarea, select, [contenteditable]')) return
      if (!input.offsetParent) return
      event.preventDefault()
      input.focus()
    }
    document.addEventListener('pointerdown', outside)
    document.addEventListener('keydown', slash)
    onCleanup(() => {
      window.clearTimeout(timer)
      request?.abort()
      document.removeEventListener('pointerdown', outside)
      document.removeEventListener('keydown', slash)
    })
  })

  return (
    <div ref={root} class="kf-search-box">
      <form class="kf-search" role="search" action={href('/search')} method="get">
        <label class="cds--visually-hidden" for={id}>{t('shell.search')}</label>
        <Search class="kf-search__icon" />
        <input
          ref={input}
          id={id}
          class="kf-search__input"
          type="search"
          name="q"
          maxLength={200}
          placeholder={t('shell.search')}
          autocomplete="off"
          value={query()}
          role="combobox"
          aria-expanded={shown()}
          aria-controls={listId}
          aria-autocomplete="list"
          aria-activedescendant={active() >= 0 ? `${listId}-${active()}` : undefined}
          onInput={(event) => {
            setQuery(event.currentTarget.value)
            suggest(event.currentTarget.value)
          }}
          onFocus={() => setOpen(true)}
          onKeyDown={onKeyDown}
        />
      </form>
      <ul id={listId} class="kf-suggestions" role="listbox" aria-label={t('ui.search.suggestions')} hidden={!shown()}>
        <For each={hits()}>
          {(hit, index) => (
            <li id={`${listId}-${index()}`} role="option" aria-selected={index() === active()}>
              <a data-kh-track="search_box.suggestion" href={target(hit)} tabIndex={-1}>
                <span lang={hit.topic.language} dir="auto">{hit.topic.title}</span>
                <Show when={hit.topic.solved} fallback={<span class="kf-quiet">{hit.topic.category.name}</span>}>
                  <span class="kf-dot kf-dot--success">{t('ui.state.solved')}</span>
                </Show>
              </a>
            </li>
          )}
        </For>
      </ul>
    </div>
  )
}
