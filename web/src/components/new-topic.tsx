// The page "New topic".
import { createEffect, createMemo, createSignal, For, on, Show } from 'solid-js'
import { Button } from '@/carbon/button'
import { TextInput } from '@/carbon/form'
import { createDraft } from '@/components/drafts'
import { DraftNote } from '@/components/draft-status'
import { topicHref } from '@/components/links'
import { MarkdownEditor, MAX_LENGTH, type EditorHandle } from '@/components/markdown-editor'
import { kindText, languageOptions } from '@/components/options'
import { createPublish, PublishNotes, supportHref } from '@/components/publish'
import { SelectField } from '@/components/select-field'
import { SignInNote, writeRefusal } from '@/components/sign-in-note'
import { createSimilar } from '@/components/similar'
import { TagInput } from '@/components/tag-input'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'
import { normalizeLocale } from '@/lib/locales'
import type { Category, Kind } from '@/lib/types'
import { href, viewer } from '@/lib/viewer'

type Created = { id: number; slug: string; state: string; url: string }
type Payload = { category: string; kind: Kind; title: string; language: string; body: string; tags: string[] }

const TITLE_MIN = 5
const TITLE_MAX = 160

/** Categories and their children in one list, those the member may write in. */
export function openCategories(categories: Category[], parent = ''): Array<{ category: Category; label: string }> {
  return categories.flatMap((category) => {
    const label = parent ? `${parent}: ${category.name}` : category.name
    return [...(category.canPost ? [{ category, label }] : []), ...openCategories(category.children ?? [], category.name)]
  })
}

export default function NewTopic(props: { categories: Category[] }) {
  const query = new URLSearchParams(location.search)
  const choices = createMemo(() => openCategories(props.categories ?? []))
  const known = (slug: string | null) => (choices().some((item) => item.category.slug === slug) ? slug! : '')
  const [category, setCategory] = createSignal(known(query.get('category')))
  const [kind, setKind] = createSignal<Kind>('question')
  const [title, setTitle] = createSignal((query.get('title') ?? '').slice(0, TITLE_MAX))
  const [language, setLanguage] = createSignal<string>(viewer.locale)
  const [body, setBody] = createSignal('')
  const [tags, setTags] = createSignal<string[]>([])
  const [tried, setTried] = createSignal(false)
  const [sending, setSending] = createSignal(false)
  const [held, setHeld] = createSignal<Created | null>(null)
  const similar = createSimilar()
  let editor: EditorHandle | undefined
  let form!: HTMLFormElement

  const refusal = writeRefusal()
  if (refusal) return <SignInNote refusal={refusal} />

  const chosen = () => choices().find((item) => item.category.slug === category())?.category
  const kinds = () => chosen()?.topicKinds ?? (['question', 'discussion'] as Kind[])
  createEffect(on(kinds, (list) => { if (!list.includes(kind())) setKind(list[0]) }))
  createEffect(() => similar.look(title(), language()))

  const read = (): Payload | null => (title().trim() || body().trim() ? { category: category(), kind: kind(), title: title(), language: language(), body: body(), tags: tags() } : null)
  const draft = createDraft<Payload>('new-topic', read, (saved) => {
    // The address may already name a category (the button of a category page).
    if (!category()) setCategory(known(saved.category))
    if (kinds().includes(saved.kind)) setKind(saved.kind)
    if (!title()) setTitle(String(saved.title ?? '').slice(0, TITLE_MAX))
    if (normalizeLocale(saved.language)) setLanguage(normalizeLocale(saved.language)!)
    setBody(String(saved.body ?? ''))
    if (Array.isArray(saved.tags)) setTags(saved.tags.filter((tag) => typeof tag === 'string'))
  })
  createEffect(on([category, kind, title, language, body, tags], () => draft.changed(), { defer: true }))

  const publish = createPublish<Created>(
    (extra) => api('POST', '/topics', { category: category(), kind: kind(), title: title().trim(), language: language(), body: body(), tags: tags(), ...extra }),
    async (created) => {
      await draft.discard()
      if (created.state === 'published') location.assign(created.url)
      else setHeld(created)
    },
  )

  const titleLength = () => Array.from(title().trim()).length
  const problems = () => ({
    category: category() ? '' : t('ui.new.category_missing'),
    title: titleLength() < TITLE_MIN || titleLength() > TITLE_MAX ? t('ui.new.title_invalid', { min: TITLE_MIN, max: TITLE_MAX }) : '',
    body: !body().trim() ? t('ui.new.body_missing') : Array.from(body()).length > MAX_LENGTH ? t('ui.editor.too_long') : '',
  })
  const shown = () => (tried() ? problems() : { category: '', title: '', body: '' })
  const submit = () => {
    setTried(true)
    const { category: noCategory, title: badTitle, body: badBody } = problems()
    if (noCategory || badTitle || badBody) {
      if (noCategory) form.querySelector<HTMLElement>('#kf-new-category')?.focus()
      else if (badTitle) form.querySelector<HTMLElement>('#kf-new-title')?.focus()
      else editor?.focus()
      return
    }
    if (!sending()) void publish.submit()
  }

  return (
    <Show
      when={!held()}
      fallback={
        <div class="kf-result" role="status">
          <div>
            <p class="kf-dot kf-dot--warning">{t('ui.held.title')}</p>
            <p>{t('ui.held.topic')}</p>
          </div>
          <div class="kf-actions">
            <a data-kh-track="new_topic.open_existing" class="kf-button" href={held()!.url}>{t('ui.held.open')}</a>
            <a data-kh-track="new_topic.back_home" class="kf-button kf-button--quiet" href={href('/')}>{t('shell.home')}</a>
          </div>
        </div>
      }
    >
      <form ref={form} class="kf-form" noValidate onSubmit={(event) => { event.preventDefault(); submit() }}>
        <div class="kf-form__pair">
          <SelectField data-kh-track="new_topic.category"
            id="kf-new-category"
            labelText={t('ui.filter.category')}
            value={category()}
            options={[{ value: '', text: t('ui.new.category_choose') }, ...choices().map((item) => ({ value: item.category.slug, text: item.label }))]}
            onChoose={setCategory}
            invalid={Boolean(shown().category)}
            invalidText={shown().category}
          />
          <SelectField data-kh-track="new_topic.kind" id="kf-new-kind" labelText={t('ui.filter.kind')} value={kind()} options={kinds().map((item) => ({ value: item, text: kindText(item) }))} onChoose={(value) => setKind(value as Kind)} />
        </div>
        <Show when={chosen()?.prefersSupport}>
          <div class="kf-note">
            <div>
              <p class="kf-note__title">{t('ui.support.title')}</p>
              <p>{t('ui.support.text')}</p>
              <a data-kh-track="new_topic.support" class="kf-link" href={supportHref(title())}>{t('ui.support.action')}</a>
            </div>
          </div>
        </Show>
        <Show when={chosen()?.docsUrl}><p class="kf-docs"><a data-kh-track="new_topic.docs" class="kf-link" href={chosen()!.docsUrl!} target="_blank" rel="noreferrer">{t('ui.docs.category')}</a></p></Show>
        <TextInput
          id="kf-new-title"
          labelText={t('ui.new.title')}
          helperText={t('ui.new.title_help')}
          value={title()}
          maxLength={TITLE_MAX}
          dir="auto"
          autocomplete="off"
          invalid={Boolean(shown().title)}
          invalidText={shown().title}
          onChange={(event) => setTitle(event.currentTarget.value)}
        />
        <Show when={similar.topics().length}>
          <section class="kf-similar" aria-live="polite" aria-label={t('ui.new.similar')}>
            <p class="kf-note__title">{t('ui.new.similar')}</p>
            <ul>
              <For each={similar.topics()}>
                {(topic) => (
                  <li>
                    <a data-kh-track="new_topic.similar" class="kf-link" href={topicHref(topic)} target="_blank" rel="noreferrer" lang={topic.language} dir="auto">{topic.title}</a>
                    <Show when={topic.solved}><span class="kf-dot kf-dot--success">{t('ui.state.solved')}</span></Show>
                  </li>
                )}
              </For>
            </ul>
          </section>
        </Show>
        <MarkdownEditor
          label={t('ui.new.body')}
          value={body()}
          onChange={setBody}
          placeholder={kind() === 'question' ? t('ui.new.body_question') : t('ui.new.body_other')}
          rows={12}
          invalidText={shown().body}
          onSubmit={submit}
          onBusy={setSending}
          handle={(handle) => { editor = handle }}
        />
        <div class="kf-form__pair">
          <TagInput value={tags()} onChange={setTags} />
          <SelectField data-kh-track="new_topic.language" id="kf-new-language" labelText={t('ui.new.language')} helperText={t('ui.new.language_help')} value={language()} options={languageOptions()} onChoose={setLanguage} />
        </div>
        <PublishNotes publish={publish} subject={title()} onEdit={() => editor?.focus()} />
        <div class="kf-actions">
          <Button data-kh-track="new_topic.publish" type="submit" disabled={publish.busy() || sending()}>{publish.busy() ? t('ui.publish.sending') : t('ui.new.publish')}</Button>
          <DraftNote status={draft.status()} onDiscard={() => {
            void draft.discard().then(draft.reopen)
            setTitle('')
            setBody('')
            setTags([])
          }} />
        </div>
      </form>
    </Show>
  )
}
