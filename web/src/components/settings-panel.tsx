// The member's own settings on the forum. Name, e-mail, password and sessions belong to the
// KmerHosting account and are changed in the dashboard.
import { createResource, createSignal, For, Show } from 'solid-js'
import { Button } from '@/carbon/button'
import { Checkbox, TextArea } from '@/carbon/form'
import { InlineLoading } from '@/carbon/layout'
import { Avatar } from '@/components/avatar'
import { FailureBox } from '@/components/empty-box'
import { languageOptions } from '@/components/options'
import { SelectField } from '@/components/select-field'
import { SignInNote } from '@/components/sign-in-note'
import { failureText, notify, notifyFailure } from '@/components/toasts'
import { IMAGE_TYPES, uploadImage } from '@/components/upload'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'
import type { NotificationKind, Settings } from '@/lib/types'
import { viewer } from '@/lib/viewer'

/** Kinds a member may turn off. Decisions of the team are always shown. */
export const MUTABLE_KINDS: NotificationKind[] = ['reply', 'mention', 'quote', 'solution', 'reaction', 'vote', 'new_topic', 'badge', 'idea_status']
const BIO_MAX = 500

function toggled<T>(list: T[], item: T, on: boolean): T[] {
  return on ? [...list.filter((other) => other !== item), item] : list.filter((other) => other !== item)
}

function AvatarField(props: { avatar: string | null }) {
  const [avatar, setAvatar] = createSignal(props.avatar)
  const [percent, setPercent] = createSignal<number | null>(null)
  let file!: HTMLInputElement
  const send = async (image: File | undefined) => {
    if (!image) return
    setPercent(0)
    try {
      const answer = await uploadImage<{ avatar: string | null }>('/me/avatar', image, setPercent)
      setAvatar(answer.avatar)
      notify({ kind: 'success', title: t('ui.settings.avatar_saved') })
    } catch (error) {
      notifyFailure(error)
    } finally {
      setPercent(null)
    }
  }
  const remove = async () => {
    try {
      await api('DELETE', '/me/avatar')
      setAvatar(null)
    } catch (error) {
      notifyFailure(error)
    }
  }
  return (
    <div class="kf-avatar-field">
      <Avatar author={{ handle: viewer.member!.handle, avatar: avatar() }} class="kf-avatar--large" />
      <div>
        <p class="cds--label">{t('ui.settings.avatar')}</p>
        <p class="kf-quiet">{t('ui.settings.avatar_help')}</p>
        <div class="kf-actions">
          <Button data-kh-track="avatar_field.avatar_choose" kind="tertiary" size="sm" disabled={percent() !== null} onClick={() => file.click()}>{t('ui.settings.avatar_choose')}</Button>
          <Show when={avatar()}><Button data-kh-track="avatar_field.avatar_remove" kind="ghost" size="sm" onClick={() => void remove()}>{t('ui.settings.avatar_remove')}</Button></Show>
          <Show when={percent() !== null}><InlineLoading description={`${percent()}%`} /></Show>
        </div>
        <input data-kh-notrack ref={file} type="file" class="cds--visually-hidden" tabIndex={-1} aria-hidden="true" accept={IMAGE_TYPES.join(',')} onChange={(event) => {
          void send(event.currentTarget.files?.[0])
          event.currentTarget.value = ''
        }} />
      </div>
    </div>
  )
}

function SettingsForm(props: { settings: Settings }) {
  const [bio, setBio] = createSignal(props.settings.bio)
  const [digest, setDigest] = createSignal(props.settings.digest)
  const [muted, setMuted] = createSignal(props.settings.mutedKinds)
  const [languages, setLanguages] = createSignal(props.settings.topicLanguages)
  const [busy, setBusy] = createSignal(false)
  const save = async () => {
    setBusy(true)
    try {
      await api<Settings>('PUT', '/me/settings', { ...props.settings, bio: bio().trim(), digest: digest(), mutedKinds: muted(), topicLanguages: languages() })
      notify({ kind: 'success', title: t('ui.settings.saved') })
    } catch (error) {
      notifyFailure(error)
    } finally {
      setBusy(false)
    }
  }
  return (
    <form class="kf-form kf-settings" onSubmit={(event) => { event.preventDefault(); void save() }}>
      <section aria-labelledby="kf-settings-profile">
        <h2 id="kf-settings-profile">{t('ui.settings.profile')}</h2>
        <AvatarField avatar={props.settings.avatar} />
        <TextArea id="kf-settings-bio" labelText={t('ui.settings.bio')} helperText={t('ui.settings.bio_help')} rows={4} maxLength={BIO_MAX} enableCounter maxCount={BIO_MAX} dir="auto" value={bio()} onChange={(event) => setBio(event.currentTarget.value)} />
      </section>
      <section aria-labelledby="kf-settings-notifications">
        <h2 id="kf-settings-notifications">{t('ui.header.notifications')}</h2>
        <fieldset class="kf-choices">
          <legend class="cds--label">{t('ui.settings.kinds')}</legend>
          <For each={MUTABLE_KINDS}>
            {(kind) => <Checkbox data-kh-track="settings_form.notification_kind" id={`kf-kind-${kind}`} labelText={t(`ui.settings.kind.${kind}`)} checked={!muted().includes(kind)} onChange={(_event, { checked }) => setMuted(toggled(muted(), kind, !checked))} />}
          </For>
        </fieldset>
        <SelectField data-kh-track="settings_form.digest"
          id="kf-settings-digest"
          labelText={t('ui.settings.digest')}
          helperText={t('ui.settings.digest_help')}
          value={digest()}
          options={[{ value: 'off', text: t('ui.settings.digest_off') }, { value: 'daily', text: t('ui.settings.digest_daily') }, { value: 'weekly', text: t('ui.settings.digest_weekly') }]}
          onChoose={(value) => setDigest(value as Settings['digest'])}
        />
      </section>
      <section aria-labelledby="kf-settings-languages">
        <h2 id="kf-settings-languages">{t('ui.settings.languages')}</h2>
        <fieldset class="kf-choices kf-choices--columns">
          <legend class="kf-quiet">{t('ui.settings.languages_help')}</legend>
          <For each={languageOptions()}>
            {(item) => <Checkbox data-kh-track="settings_form.language" id={`kf-language-${item.value}`} labelText={item.text} checked={languages().includes(item.value)} onChange={(_event, { checked }) => setLanguages(toggled(languages(), item.value, checked))} />}
          </For>
        </fieldset>
      </section>
      <div class="kf-actions"><Button data-kh-track="settings_form.save" type="submit" disabled={busy()}>{busy() ? t('ui.saving') : t('ui.save')}</Button></div>
      <section aria-labelledby="kf-settings-account">
        <h2 id="kf-settings-account">{t('ui.settings.account')}</h2>
        <p>{t('ui.settings.account_text')}</p>
        <p><a data-kh-track="settings_form.open_dashboard" class="kf-link" href={`${viewer.dashOrigin}/?view=account`}>{t('ui.header.open_dashboard')}</a></p>
      </section>
    </form>
  )
}

export default function SettingsPanel() {
  const [settings, { refetch }] = createResource(() => Boolean(viewer.member), () => api<Settings>('GET', '/me/settings'))
  return (
    <Show when={viewer.member} fallback={<SignInNote refusal={viewer.signedIn ? 'handle_required' : 'sign_in_required'} />}>
      <Show when={!settings.error} fallback={<FailureBox text={failureText(settings.error)} onRetry={() => void refetch()} />}>
        <Show when={settings()} fallback={<InlineLoading description={t('ui.loading')} />}><SettingsForm settings={settings()!} /></Show>
      </Show>
    </Show>
  )
}
