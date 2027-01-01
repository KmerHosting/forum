// Editing a post where it stands. The first post also has the title, the tags and the language.
import { createEffect, createResource, createSignal, on, Show } from 'solid-js'
import { Button } from '@/carbon/button'
import { TextInput } from '@/carbon/form'
import { InlineLoading } from '@/carbon/layout'
import { createDraft } from '@/components/drafts'
import { DraftNote } from '@/components/draft-status'
import { MarkdownEditor, MAX_LENGTH, type EditorHandle } from '@/components/markdown-editor'
import { languageOptions } from '@/components/options'
import { createPublish, PublishNotes } from '@/components/publish'
import { SelectField } from '@/components/select-field'
import { TagInput } from '@/components/tag-input'
import { failureText } from '@/components/toasts'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'

export type Source = { body: string; title?: string | null; tags?: string[] | null; language?: string | null }
export type Edited = { state: string; bodyHtml: string; editedAt: string }

export function PostEditor(props: { postId: number; onDone: (answer: Edited, titleChanged: boolean) => void; onCancel: () => void }) {
  const [source] = createResource(() => api<Source>('GET', `/posts/${props.postId}/source`))
  return (
    <Show when={!source.error} fallback={<p class="kf-quiet" role="alert">{failureText(source.error)} <button data-kh-track="post_editor.cancel" type="button" class="kf-link" onClick={() => props.onCancel()}>{t('ui.cancel')}</button></p>}>
      <Show when={source()} fallback={<InlineLoading description={t('ui.loading')} />}>
        <EditForm {...props} source={source()!} />
      </Show>
    </Show>
  )
}

function EditForm(props: { postId: number; source: Source; onDone: (answer: Edited, titleChanged: boolean) => void; onCancel: () => void }) {
  const { source } = props
  const whole = typeof source.title === 'string'
  const [body, setBody] = createSignal(source.body)
  const [title, setTitle] = createSignal(source.title ?? '')
  const [tags, setTags] = createSignal(source.tags ?? [])
  const [language, setLanguage] = createSignal(source.language ?? 'en')
  const [tried, setTried] = createSignal(false)
  const [sending, setSending] = createSignal(false)
  let editor: EditorHandle | undefined
  const changed = () => body() !== source.body || title() !== (source.title ?? '') || tags().join() !== (source.tags ?? []).join() || language() !== (source.language ?? 'en')
  const draft = createDraft<{ body: string; title: string; tags: string[]; language: string }>(
    `post:${props.postId}`,
    () => (changed() ? { body: body(), title: title(), tags: tags(), language: language() } : null),
    (saved) => {
      if (typeof saved.body === 'string') setBody(saved.body)
      if (!whole) return
      if (saved.title) setTitle(saved.title)
      if (Array.isArray(saved.tags)) setTags(saved.tags)
      if (saved.language) setLanguage(saved.language)
    },
  )
  createEffect(on([body, title, tags, language], () => draft.changed(), { defer: true }))
  const publish = createPublish<Edited>(
    (extra) => api('PATCH', `/posts/${props.postId}`, { body: body(), ...(whole ? { title: title().trim(), tags: tags(), language: language() } : {}), ...(extra.confirmPrivateData ? { confirmPrivateData: true } : {}) }),
    async (answer) => {
      await draft.discard()
      props.onDone(answer, whole && (title().trim() !== source.title || tags().join() !== (source.tags ?? []).join() || language() !== source.language))
    },
  )
  const titleProblem = () => {
    const length = Array.from(title().trim()).length
    return whole && (length < 5 || length > 160) ? t('ui.new.title_invalid', { min: 5, max: 160 }) : ''
  }
  const bodyProblem = () => (!body().trim() ? t('ui.new.body_missing') : Array.from(body()).length > MAX_LENGTH ? t('ui.editor.too_long') : '')
  const submit = () => {
    setTried(true)
    if (!titleProblem() && !bodyProblem() && !sending()) void publish.submit()
  }
  return (
    <div class="kf-form kf-form--inline">
      <Show when={whole}>
        <TextInput id={`kf-edit-title-${props.postId}`} labelText={t('ui.new.title')} value={title()} maxLength={160} dir="auto" invalid={tried() && Boolean(titleProblem())} invalidText={titleProblem()} onChange={(event) => setTitle(event.currentTarget.value)} />
      </Show>
      <MarkdownEditor label={t('ui.new.body')} hideLabel={!whole} value={body()} onChange={setBody} rows={8} invalidText={tried() ? bodyProblem() : ''} onSubmit={submit} onBusy={setSending} handle={(handle) => { editor = handle; handle.focus() }} />
      <Show when={whole}>
        <div class="kf-form__pair">
          <TagInput value={tags()} onChange={setTags} />
          <SelectField data-kh-track="edit_form.language" id={`kf-edit-language-${props.postId}`} labelText={t('ui.new.language')} value={language()} options={languageOptions()} onChoose={setLanguage} />
        </div>
      </Show>
      <PublishNotes publish={publish} subject={title()} onEdit={() => editor?.focus()} />
      <div class="kf-actions">
        <Button data-kh-track="edit_form.save" disabled={publish.busy() || sending() || !changed()} onClick={submit}>{publish.busy() ? t('ui.publish.sending') : t('ui.save')}</Button>
        <Button data-kh-track="edit_form.cancel" kind="ghost" onClick={() => { void draft.discard(); props.onCancel() }}>{t('ui.cancel')}</Button>
        <DraftNote status={draft.status()} onDiscard={() => {
          void draft.discard().then(draft.reopen)
          setBody(source.body)
          setTitle(source.title ?? '')
          setTags(source.tags ?? [])
          setLanguage(source.language ?? 'en')
        }} />
      </div>
    </div>
  )
}
