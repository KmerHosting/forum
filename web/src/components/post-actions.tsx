// Under each post: votes, reactions, reply, and the rest in a menu.
import { createSignal, For, lazy, Show, Suspense } from 'solid-js'
import { CheckmarkOutline, FaceSatisfied, Favorite, FavoriteFilled, Idea, OverflowMenuVertical, Reply, Star, StarFilled, ThumbsDown, ThumbsDownFilled, ThumbsUp, ThumbsUpFilled, FaceSatisfiedFilled, FaceAdd } from '@/carbon/icons'
import type { CarbonIcon } from '@/carbon/icon'
import { copyText } from '@/components/clipboard'
import { confirmDialog } from '@/components/confirm'
import { Dropdown } from '@/components/dropdown'
import { enhance } from '@/components/enhance'
import type { Edited } from '@/components/post-editor'
import { replyTo } from '@/components/reply-events'
import { notify, notifyFailure } from '@/components/toasts'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'
import type { Post, Reaction, ReactionKind } from '@/lib/types'
import { signInHref } from '@/lib/viewer'

// Loaded when they are opened: a page has thirty posts and most are only read.
const PostEditor = lazy(() => import('@/components/post-editor').then((module) => ({ default: module.PostEditor })))
const HistoryDialog = lazy(() => import('@/components/history-dialog').then((module) => ({ default: module.HistoryDialog })))

const REACTIONS: Array<{ kind: ReactionKind; icon: CarbonIcon; on: CarbonIcon }> = [
  { kind: 'like', icon: Favorite, on: FavoriteFilled },
  { kind: 'helpful', icon: Star, on: StarFilled },
  { kind: 'thanks', icon: FaceSatisfied, on: FaceSatisfiedFilled },
  { kind: 'insightful', icon: Idea, on: Idea },
]

export default function PostActions(props: { post: Post; topicId: number; canSignIn: boolean }) {
  const { post } = props
  const [score, setScore] = createSignal(post.score)
  const [vote, setVote] = createSignal(post.myVote)
  const [reactions, setReactions] = createSignal<Reaction[]>(post.reactions)
  const [editing, setEditing] = createSignal(false)
  const [history, setHistory] = createSignal(false)
  const [edits, setEdits] = createSignal(post.editCount)
  let root!: HTMLDivElement
  const article = () => root.closest<HTMLElement>('.kf-post')
  const signIn = () => location.assign(signInHref())

  const castVote = async (value: 1 | -1) => {
    if (props.canSignIn) return signIn()
    const before = { score: score(), vote: vote() }
    const next = before.vote === value ? 0 : value
    setVote(next)
    setScore(before.score - before.vote + next)
    try {
      const answer = await api<{ score: number; myVote: -1 | 0 | 1 }>('PUT', `/posts/${post.id}/vote`, { value: next })
      setScore(answer.score)
      setVote(answer.myVote)
    } catch (error) {
      setVote(before.vote)
      setScore(before.score)
      notifyFailure(error)
    }
  }

  const reaction = (kind: ReactionKind) => reactions().find((item) => item.kind === kind) ?? { kind, count: 0, mine: false }
  const react = async (kind: ReactionKind) => {
    if (props.canSignIn) return signIn()
    const before = reactions()
    const now = reaction(kind)
    const next = { kind, mine: !now.mine, count: now.count + (now.mine ? -1 : 1) }
    setReactions([...before.filter((item) => item.kind !== kind), next])
    try {
      const answer = await api<{ reactions: Reaction[] }>('PUT', `/posts/${post.id}/reactions/${kind}`, { on: next.mine })
      setReactions(answer.reactions)
    } catch (error) {
      setReactions(before)
      notifyFailure(error)
    }
  }

  const accept = async () => {
    try {
      await api('PUT', `/topics/${props.topicId}/solution`, { position: post.isSolution ? null : post.position })
      location.hash = `post-${post.position}`
      location.reload()
    } catch (error) {
      notifyFailure(error)
    }
  }

  const remove = async () => {
    const whole = post.position === 1
    const sure = await confirmDialog({ title: whole ? t('ui.delete.topic_title') : t('ui.delete.post_title'), body: whole ? t('ui.delete.topic_text') : t('ui.delete.post_text'), confirmLabel: t('ui.delete.action'), danger: true })
    if (!sure) return
    try {
      await api('DELETE', `/posts/${post.id}`, {})
      if (whole) location.reload()
      else {
        article()?.remove()
        notify({ kind: 'success', title: t('ui.delete.done') })
      }
    } catch (error) {
      notifyFailure(error)
    }
  }

  const restore = async () => {
    try {
      await api('POST', `/posts/${post.id}/restore`)
      location.reload()
    } catch (error) {
      notifyFailure(error)
    }
  }

  const body = () => article()?.querySelector<HTMLElement>('[data-body]')
  const showEditor = (open: boolean) => {
    setEditing(open)
    const text = body()
    if (text) text.hidden = open
  }
  const edited = (answer: Edited, reload: boolean) => {
    // A new title changes the page's address and heading; a held edit changes what others see.
    if (reload || answer.state !== post.state) return location.reload()
    const text = body()
    if (text) {
      text.innerHTML = answer.bodyHtml
      enhance(text)
    }
    setEdits((count) => count + 1)
    showEditor(false)
    notify({ kind: 'success', title: t('ui.post.saved') })
  }

  const share = () => copyText(`${location.origin}${location.pathname}${location.search}#post-${post.position}`, t('ui.post.link_copied'))
  const report = async () => {
    if (props.canSignIn) return signIn()
    const { openReport } = await import('@/staff/report-dialog')
    openReport(post.id)
  }

  const live = post.state === 'published'
  const mayVote = props.canSignIn || post.can.vote
  const mayReact = props.canSignIn || post.can.react

  return (
    <div ref={root} class="kf-post-actions">
      <Show
        when={!editing()}
        fallback={<Suspense fallback={<p class="kf-quiet">{t('ui.loading')}</p>}><PostEditor postId={post.id} onDone={edited} onCancel={() => showEditor(false)} /></Suspense>}
      >
        <Show when={live}>
          <div class="kf-vote" role="group" aria-label={t('ui.stat.votes')}>
            <button data-kh-track="post_actions.vote_up" type="button" class="kf-tool" aria-label={t('ui.vote.up')} title={t('ui.vote.up')} aria-pressed={vote() === 1} disabled={!mayVote} onClick={() => void castVote(1)}>
              <Show when={vote() === 1} fallback={<ThumbsUp />}><ThumbsUpFilled /></Show>
            </button>
            <span aria-live="polite">{score()}</span>
            <button data-kh-track="post_actions.vote_down" type="button" class="kf-tool" aria-label={t('ui.vote.down')} title={t('ui.vote.down')} aria-pressed={vote() === -1} disabled={!mayVote} onClick={() => void castVote(-1)}>
              <Show when={vote() === -1} fallback={<ThumbsDown />}><ThumbsDownFilled /></Show>
            </button>
          </div>
          <div class="kf-reactions">
            <For each={REACTIONS.filter((item) => reaction(item.kind).count > 0)}>
              {(item) => {
                const state = () => reaction(item.kind)
                const Icon = item.icon
                const On = item.on
                const label = () => `${t(`ui.reaction.${item.kind}`)}: ${state().count}`
                return (
                  <button data-kh-track="post_actions.react" type="button" class="kf-action" aria-pressed={state().mine} aria-label={label()} title={label()} disabled={!mayReact} onClick={() => void react(item.kind)}>
                    <Show when={state().mine} fallback={<Icon />}><On /></Show>{state().count}
                  </button>
                )
              }}
            </For>
            <Show when={mayReact}>
              <Dropdown data-kh-track="post_actions.reaction_menu" label={t('ui.reaction.add')} class="kf-tool" trigger={<FaceAdd />} panelClass="kf-dropdown__panel--start">
                {(close) => (
                  <ul class="kf-menu">
                    <For each={REACTIONS}>
                      {(item) => {
                        const Icon = item.icon
                        const On = item.on
                        return (
                          <li><button data-kh-track="post_actions.reaction_add" type="button" aria-pressed={reaction(item.kind).mine} onClick={() => { close(); void react(item.kind) }}>
                            <Show when={reaction(item.kind).mine} fallback={<Icon />}><On /></Show>{t(`ui.reaction.${item.kind}`)}
                          </button></li>
                        )
                      }}
                    </For>
                  </ul>
                )}
              </Dropdown>
            </Show>
          </div>
          <Show when={document.querySelector('[data-replies]') && document.querySelector('kh-island[data-name="ReplyComposer"]')}>
            <button data-kh-track="post_actions.reply" type="button" class="kf-action" onClick={() => replyTo({ position: post.position })}><Reply />{t('ui.post.reply')}</button>
          </Show>
        </Show>
        <Show when={post.can.accept}>
          <button data-kh-track="post_actions.solution" type="button" class="kf-action" onClick={() => void accept()}><CheckmarkOutline />{post.isSolution ? t('ui.post.unaccept') : t('ui.post.accept')}</button>
        </Show>
        <Dropdown data-kh-track="post_actions.more" label={t('ui.post.more')} class="kf-tool" trigger={<OverflowMenuVertical />}>
          {(close) => {
            const item = (text: string, run: () => void, danger = false) => <li><button data-kh-track="post_actions.menu_action" type="button" class={danger ? 'kf-menu__danger' : undefined} onClick={() => { close(); run() }}>{text}</button></li>
            return (
              <ul class="kf-menu">
                {item(t('ui.post.copy_link'), () => void share())}
                <Show when={post.can.edit}>{item(t('ui.post.edit'), () => showEditor(true))}</Show>
                <Show when={edits() > 0 && (post.can.history || post.can.edit)}>{item(t('ui.history.title'), () => setHistory(true))}</Show>
                <Show when={post.can.restore}>{item(t('ui.post.restore'), () => void restore())}</Show>
                <Show when={props.canSignIn || post.can.report}>{item(t('ui.post.report'), () => void report())}</Show>
                <Show when={post.can.delete}>{item(t('ui.delete.action'), () => void remove(), true)}</Show>
              </ul>
            )
          }}
        </Dropdown>
      </Show>
      <Show when={history()}><Suspense><HistoryDialog postId={post.id} onClose={() => setHistory(false)} /></Suspense></Show>
    </div>
  )
}
