// The privacy card of the home page and the settings behind "Manage cookies". Every button here is
// left out of the statistics: a refusal is never counted.
import { createEffect, createSignal, For, on, Show } from 'solid-js'
import { Close } from '@/carbon/icons'
import { Button, IconButton } from '@/carbon/button'
import { Toggle } from '@/carbon/form'
import { Modal } from '@/carbon/modal'
import { InlineNotification } from '@/carbon/notification'
import { privacySignal, saveConsent, type ConsentCategory } from '@/lib/consent'
import { t } from '@/lib/i18n'
import { cardClosed, choice, closeCard, closePreferences, openPreferences, preferencesOpen } from '@/lib/privacy'
import { WEBSITE } from '@/lib/usage'
import { viewer } from '@/lib/viewer'

const ALL: readonly ConsentCategory[] = ['a', 'i', 'c', 'm']

function CookiePolicyLink() {
  return <a data-kh-notrack="" class="kf-link" href={`${WEBSITE}${viewer.locale === 'en' ? '' : `/${viewer.locale}`}/cookies`} target="_blank" rel="noopener">{t('privacy.policy')}</a>
}

/** The question of the home page, until there is an answer. It never covers the page or blocks it. */
function PrivacyCard() {
  const [failed, setFailed] = createSignal(false)
  const [saving, setSaving] = createSignal(false)
  const save = async (categories: readonly ConsentCategory[]) => {
    setSaving(true)
    setFailed(!(await saveConsent(categories)))
    setSaving(false)
  }
  return (
    <Show when={choice().known && !choice().decided && !cardClosed() && !preferencesOpen()}>
      <section class="privacy-card" aria-labelledby="privacy-card-title" data-kh-notrack="">
        <div class="privacy-card__head">
          <h2 id="privacy-card-title">{t('privacy.title')}</h2>
          <IconButton data-kh-notrack="" kind="ghost" size="sm" label={t('privacy.close')} align="left" onClick={closeCard}><Close /></IconButton>
        </div>
        <p>{t('privacy.body')} <CookiePolicyLink /></p>
        <Show when={failed()}><p class="privacy-card__error" role="alert">{t('privacy.failed')}</p></Show>
        <div class="privacy-card__actions">
          <Button data-kh-notrack="" size="sm" kind="tertiary" disabled={saving()} onClick={() => void save(ALL)}>{t('privacy.accept')}</Button>
          <Button data-kh-notrack="" size="sm" kind="tertiary" disabled={saving()} onClick={() => void save([])}>{t('privacy.reject')}</Button>
          <Button data-kh-notrack="" size="sm" kind="ghost" class="privacy-card__manage" onClick={openPreferences}>{t('privacy.manage')}</Button>
        </div>
      </section>
    </Show>
  )
}

function Preferences() {
  const [wanted, setWanted] = createSignal<readonly ConsentCategory[]>([])
  const [failed, setFailed] = createSignal(false)
  const [saving, setSaving] = createSignal(false)
  // Only what was really accepted is on: nothing is suggested.
  createEffect(on(preferencesOpen, (open) => {
    if (!open) return
    setFailed(false)
    setWanted(choice().categories)
  }))
  const save = async (categories: readonly ConsentCategory[]) => {
    setSaving(true)
    const saved = await saveConsent(categories)
    setSaving(false)
    setFailed(!saved)
    if (saved) closePreferences()
  }
  return (
    <Show when={preferencesOpen()}>
      <Modal open data-kh-notrack passiveModal closeButtonLabel={t('ui.close')} modalHeading={t('privacy.title')} size="sm" onRequestClose={closePreferences} class="privacy-choices">
        <p>{t('privacy.intro')} <CookiePolicyLink /></p>
        <ul class="privacy-choices__list">
          <li>
            <div class="privacy-choices__text">
              <h3>{t('privacy.need')}</h3>
              <p>{t('privacy.need_text')}</p>
            </div>
            <span class="privacy-choices__always">{t('privacy.always')}</span>
          </li>
          <For each={ALL}>
            {(category) => {
              const blocked = () => category === "m" && privacySignal()
              return (
                <li>
                  <div class="privacy-choices__text">
                    <h3 id={`privacy-${category}-title`}>{t(`privacy.${category}`)}</h3>
                    <p>{t(`privacy.${category}_text`)}</p>
                    <Show when={blocked()}><p>{t('privacy.gpc')}</p></Show>
                  </div>
                  <Toggle
                    data-kh-notrack
                    id={`privacy-${category}`}
                    size="sm"
                    hideLabel
                    labelText={t(`privacy.${category}`)}
                    labelA=" "
                    labelB=" "
                    toggled={wanted().includes(category)}
                    disabled={blocked() || saving()}
                    onToggle={(on) => setWanted(on ? [...wanted(), category] : wanted().filter((id) => id !== category))}
                  />
                </li>
              )
            }}
          </For>
        </ul>
        <Show when={failed()}>
          <InlineNotification data-kh-notrack kind="error" lowContrast hideCloseButton role="alert" title={t('privacy.failed')} />
        </Show>
        <div class="privacy-choices__footer">
        <Button data-kh-notrack="" kind="secondary" disabled={saving()} onClick={() => void save([])}>{t('privacy.reject')}</Button>
        <Button data-kh-notrack="" kind="secondary" disabled={saving()} onClick={() => void save(ALL)}>{t('privacy.accept')}</Button>
        <Button data-kh-notrack="" disabled={saving()} onClick={() => void save(wanted())}>{t('privacy.save')}</Button>
        </div>
      </Modal>
    </Show>
  )
}

/** Once per page. The card is asked on the home page only. */
export default function PrivacyCenter() {
  return (
    <>
      <Show when={viewer.path.split('?')[0] === '/'}><PrivacyCard /></Show>
      <Preferences />
    </>
  )
}
