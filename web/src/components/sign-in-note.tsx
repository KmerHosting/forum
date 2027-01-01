// Shown in place of a form the visitor cannot use yet, with the next step.
import { Show } from 'solid-js'
import { t } from '@/lib/i18n'
import { href, signInHref, viewer } from '@/lib/viewer'

/** Why the visitor cannot write now, as an error code, or null. The server checks it again. */
export function writeRefusal(): string | null {
  if (!viewer.signedIn) return 'sign_in_required'
  if (!viewer.member) return 'handle_required'
  if (viewer.member.suspended) return 'suspended'
  if (!viewer.member.emailVerified) return 'email_not_verified'
  if (!viewer.member.rulesAccepted) return 'rules_not_accepted'
  return null
}

export function SignInNote(props: { refusal: string }) {
  const welcome = () => `${href('/welcome')}?return_to=${encodeURIComponent(location.pathname + location.search)}`
  const step = () => {
    switch (props.refusal) {
      case 'sign_in_required': return { link: signInHref(), text: t('shell.sign_in') }
      case 'handle_required':
      case 'rules_not_accepted': return { link: welcome(), text: t('ui.reply.finish_profile') }
      case 'email_not_verified': return { link: `${viewer.dashOrigin}/?view=account`, text: t('ui.header.open_dashboard') }
      default: return null
    }
  }
  return (
    <div class="kf-result">
      <p>{t(`error.${props.refusal}`)}</p>
      <Show when={step()}><a data-kh-track="sign_in_note.open" class="kf-button" href={step()!.link}>{step()!.text}</a></Show>
    </div>
  )
}
