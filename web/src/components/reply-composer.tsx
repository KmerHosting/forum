// Writing a reply under a topic. The server answers with the reply as it renders it, which is put in
// the page without a reload.
import { createEffect, createSignal, on, onCleanup, onMount, Show } from 'solid-js'
import { Portal } from 'solid-js/web'
import { Close } from '@/carbon/icons'
import { Button } from '@/carbon/button'
import { createDraft } from '@/components/drafts'
import { DraftNote } from '@/components/draft-status'
import { MarkdownEditor, MAX_LENGTH, type EditorHandle } from '@/components/markdown-editor'
import { createPublish, PublishNotes } from '@/components/publish'
import { onReplyTo, selectedQuote, type ReplyTarget } from '@/components/reply-events'
import { SignInNote, writeRefusal } from '@/components/sign-in-note'
import { notify } from '@/components/toasts'
import { mountIslands } from '@/islands/mount'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'
import type { TopicRights } from '@/lib/types'

type Created = { id: number; position: number; state: string; html: string }
type Payload = { body: string; replyTo: number | null }

/** Adds the new reply after the others and shows it. */
export function insertReply(html: string): HTMLElement | null {
  const list = document.querySelector<HTMLElement>('[data-replies]')
  if (!list) return null
  const template = document.createElement('template')
  template.innerHTML = html
  const post = template.content.querySelector<HTMLElement>('.kf-post')
  if (!post) return null
  document.querySelector('[data-no-replies]')?.remove()
  const title = document.querySelector<HTMLElement>('[data-count]')
  if (title && !post.classList.contains('kf-post--off')) {
    title.dataset.count = String(Number(title.dataset.count) + 1)
    title.textContent = t('ui.topic.replies', { count: title.dataset.count })
  }
  list.append(post)
  void mountIslands(post)
  return post
}

export default function ReplyComposer(props: { topicId: number; can: TopicRights }) {
  const [body, setBody] = createSignal('')
  const [replyTo, setReplyTo] = createSignal<number | null>(null)
  const [tried, setTried] = createSignal(false)
  const [sending, setSending] = createSignal(false)
  const [floating, setFloating] = createSignal<{ left: number; top: number; target: ReplyTarget } | null>(null)
  let editor: EditorHandle | undefined
  let root!: HTMLDivElement

  const refusal = props.can.reply ? writeRefusal() : (props.can.replyRefusal ?? 'not_allowed')
  if (refusal) return <SignInNote refusal={refusal} />

  const draft = createDraft<Payload>(
    `topic:${props.topicId}`,
    () => (body().trim() ? { body: body(), replyTo: replyTo() } : null),
    (saved) => {
      setBody(String(saved.body ?? ''))
      setReplyTo(typeof saved.replyTo === 'number' ? saved.replyTo : null)
    },
  )
  createEffect(on([body, replyTo], () => draft.changed(), { defer: true }))

  const publish = createPublish<Created>(
    (extra) => api('POST', `/topics/${props.topicId}/posts`, { body: body(), ...(replyTo() ? { replyTo: replyTo() } : {}), ...extra }),
    async (created) => {
      await draft.discard()
      setBody('')
      setReplyTo(null)
      setTried(false)
      const post = insertReply(created.html)
      if (!post) return location.reload()
      post.scrollIntoView({ block: 'center' })
      post.classList.add('kf-post--new')
      notify(created.state === 'published' ? { kind: 'success', title: t('ui.reply.published') } : { kind: 'info', title: t('ui.held.title'), subtitle: t('ui.held.reply') })
      draft.reopen()
    },
  )

  const problem = () => (!body().trim() ? t('ui.reply.empty') : Array.from(body()).length > MAX_LENGTH ? t('ui.editor.too_long') : '')
  const submit = () => {
    setTried(true)
    if (problem()) editor?.focus()
    else if (!sending()) void publish.submit()
  }

  const answer = (target: ReplyTarget) => {
    // Position 1 is the topic itself: every reply answers it already.
    setReplyTo(target.position > 1 ? target.position : null)
    root.scrollIntoView({ block: 'center' })
    if (target.quote) editor?.quote(target.quote, target.author ? { author: target.author, position: target.position } : undefined)
    else editor?.focus()
  }

  onMount(() => {
    onCleanup(onReplyTo(answer))
    // A small "Quote" button under a text selected in a post.
    const selection = () => {
      const found = selectedQuote()
      if (!found) return setFloating(null)
      const box = found.range.getBoundingClientRect()
      setFloating({ left: box.left + box.width / 2 + window.scrollX, top: box.bottom + window.scrollY, target: found.target })
    }
    let timer = 0
    const later = () => { window.clearTimeout(timer); timer = window.setTimeout(selection, 250) }
    document.addEventListener('selectionchange', later)
    onCleanup(() => {
      window.clearTimeout(timer)
      document.removeEventListener('selectionchange', later)
    })
  })

  return (
    <div ref={root} class="kf-composer">
      <Show when={replyTo()}>
        <p class="kf-composer__target">
          <a data-kh-track="reply_composer.sign_in" class="kf-link" href={`#post-${replyTo()}`}>{t('ui.post.reply_to', { position: replyTo()! })}</a>
          <button data-kh-track="reply_composer.clear_target" type="button" class="kf-tool" aria-label={t('ui.reply.no_target')} title={t('ui.reply.no_target')} onClick={() => setReplyTo(null)}><Close /></button>
        </p>
      </Show>
      <MarkdownEditor
        label={t('ui.reply.label')}
        hideLabel
        value={body()}
        onChange={setBody}
        placeholder={t('ui.reply.placeholder')}
        rows={6}
        invalidText={tried() ? problem() : ''}
        onSubmit={submit}
        onBusy={setSending}
        handle={(handle) => { editor = handle }}
      />
      <PublishNotes publish={publish} onEdit={() => editor?.focus()} />
      <div class="kf-actions">
        <Button data-kh-track="reply_composer.publish" disabled={publish.busy() || sending()} onClick={submit}>{publish.busy() ? t('ui.publish.sending') : t('ui.reply.publish')}</Button>
        <DraftNote status={draft.status()} onDiscard={() => {
          void draft.discard().then(draft.reopen)
          setBody('')
          setReplyTo(null)
        }} />
      </div>
      <Show when={floating()}>
        <Portal><button data-kh-track="reply_composer.quote"
          type="button"
          class="kf-quote-button"
          style={{ left: `${floating()!.left}px`, top: `${floating()!.top}px` }}
          // Before the click takes the selection away.
          onPointerDown={(event) => {
            event.preventDefault()
            const { target } = floating()!
            setFloating(null)
            document.getSelection()?.removeAllRanges()
            answer(target)
          }}
        >{t('ui.reply.quote')}</button></Portal>
      </Show>
    </div>
  )
}
