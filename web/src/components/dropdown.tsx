// A button of the header with a panel under it: languages, notifications, account. Closes on
// Escape, on a click outside and when the focus leaves it.
import { createSignal, onCleanup, Show, type JSX } from 'solid-js'
import { uid } from '@/carbon/util'

export function Dropdown(props: {
  'data-kh-track': string
  label: string
  trigger: JSX.Element
  class?: string
  panelClass?: string
  onOpen?: () => void
  children: (close: () => void) => JSX.Element
}) {
  const [open, setOpen] = createSignal(false)
  const id = uid('kf-panel')
  let root!: HTMLDivElement
  let button!: HTMLButtonElement
  const close = () => setOpen(false)
  const outside = (event: PointerEvent) => {
    if (open() && event.target instanceof Node && !root.contains(event.target)) close()
  }
  document.addEventListener('pointerdown', outside)
  onCleanup(() => document.removeEventListener('pointerdown', outside))
  return (
    <div
      ref={root}
      class="kf-dropdown"
      onKeyDown={(event) => {
        if (event.key !== 'Escape' || !open()) return
        event.stopPropagation()
        close()
        button.focus()
      }}
      onFocusOut={(event) => {
        if (event.relatedTarget instanceof Node && !root.contains(event.relatedTarget)) close()
      }}
    >
      <button data-kh-track={props['data-kh-track']}
        ref={button}
        type="button"
        class={props.class ?? 'kf-header__action'}
        aria-label={props.label}
        title={props.label}
        aria-expanded={open()}
        aria-controls={open() ? id : undefined}
        onClick={() => {
          setOpen(!open())
          if (open()) props.onOpen?.()
        }}
      >
        {props.trigger}
      </button>
      <Show when={open()}>
        <div id={id} class={`kf-dropdown__panel ${props.panelClass ?? ''}`} role="group" aria-label={props.label}>{props.children(close)}</div>
      </Show>
    </div>
  )
}
