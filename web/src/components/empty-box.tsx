// A list or a panel with nothing to show, or that could not be read. The server writes the same
// block for its lists (`empty` in content/views.rs).
import { Show, type JSX } from 'solid-js'
import { Dynamic } from 'solid-js/web'
import { Button } from '@/carbon/button'
import type { CarbonIcon } from '@/carbon/icon'
import { Information } from '@/carbon/icons'
import { t } from '@/lib/i18n'

export function EmptyBox(props: { icon: CarbonIcon; title: string; text?: string; alert?: boolean; children?: JSX.Element }) {
  return (
    <div class="kf-empty" role={props.alert ? 'alert' : undefined}>
      <span class="kf-notice__icon"><Dynamic component={props.icon} size={24} /></span>
      <h2>{props.title}</h2>
      <Show when={props.text}><p>{props.text}</p></Show>
      {props.children}
    </div>
  )
}

/** The content could not be read: why, and "Try again". */
export function FailureBox(props: { text: string; onRetry: () => void }) {
  return (
    <EmptyBox icon={Information} title={props.text} alert>
      <Button data-kh-track="failure_box.try_again" kind="ghost" size="sm" onClick={() => props.onRetry()}>{t('moderation.try_again')}</Button>
    </EmptyBox>
  )
}
