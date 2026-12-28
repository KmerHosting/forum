import { Show } from 'solid-js'
import type { Author } from '@/lib/types'

/** The same picture, or first letters, as `avatar` in server/src/content/views.rs. */
export function Avatar(props: { author: Pick<Author, 'handle' | 'avatar'>; class?: string }) {
  const tone = () => Array.from(new TextEncoder().encode(props.author.handle)).reduce((sum, byte) => sum + byte, 0) % 6
  const name = () => ['kf-avatar', props.class].filter(Boolean).join(' ')
  return (
    <Show when={props.author.avatar} fallback={<span class={`${name()} kf-avatar--${tone()}`} aria-hidden="true">{props.author.handle.slice(0, 2).toUpperCase()}</span>}>
      <img class={name()} src={props.author.avatar!} alt="" width="40" height="40" loading="lazy" decoding="async" />
    </Show>
  )
}
