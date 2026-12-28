// "Reply" and "Quote" on a post speak to the composer, which is another island of the page.
/** `author` goes in the header of a quote. */
export type ReplyTarget = { position: number; author?: string; quote?: string }

const EVENT = 'kf:reply-to'

export function replyTo(target: ReplyTarget) {
  window.dispatchEvent(new CustomEvent<ReplyTarget>(EVENT, { detail: target }))
}

export function onReplyTo(run: (target: ReplyTarget) => void): () => void {
  const listener = (event: Event) => run((event as CustomEvent<ReplyTarget>).detail)
  window.addEventListener(EVENT, listener)
  return () => window.removeEventListener(EVENT, listener)
}

const MAX_QUOTE = 1500

/** The text selected inside one post, or null. */
export function selectedQuote(): { target: ReplyTarget; range: Range } | null {
  const selection = document.getSelection()
  if (!selection || selection.isCollapsed || !selection.rangeCount) return null
  const range = selection.getRangeAt(0)
  const node = range.commonAncestorContainer
  const element = node instanceof Element ? node : node.parentElement
  const post = element?.closest('[data-body]')?.closest<HTMLElement>('[data-position]')
  const quote = selection.toString().trim().slice(0, MAX_QUOTE)
  return post && quote ? { target: { position: Number(post.dataset.position), author: post.dataset.author, quote }, range } : null
}
