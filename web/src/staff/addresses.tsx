// Blocked addresses. A name stands for each one: the address itself is not kept.
import { For, Show } from 'solid-js'
import { Button } from '@/carbon'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'
import type { AddressBan } from '@/staff/types'
import { createDialog, createLoad, createNotice, Empty, Loaded, When } from '@/staff/ui'

export default function Addresses() {
  const load = createLoad<AddressBan[]>(() => '/staff/addresses')
  const dialog = createDialog()
  const notice = createNotice()
  const lift = (ban: AddressBan) =>
    dialog.show({
      title: t('moderation.address.lift_title'),
      confirm: t('moderation.address.lift'),
      reason: 'required',
      run: async (reason) => {
        await api('POST', `/staff/addresses/${ban.name}/lift`, { reason })
        load.setData((data) => data?.filter((item) => item !== ban))
        notice.say(t('moderation.address.lifted'))
      },
    })
  return (
    <>
      {notice.view}
      <Loaded load={load}>
        {(data) => (
          <Show when={data.length} fallback={<Empty title={t('moderation.address.none')} text={t('moderation.address.none_text')} />}>
            <ul class="kf-staff-rows">
              <For each={data}>
                {(ban) => (
                  <li class="kf-staff-row kf-staff-row--split">
                    <span>
                      <span class="kf-staff-row__name">{ban.reason}</span>
                      <span class="kf-staff-meta">
                        <code>{ban.name}</code>
                        <Show when={ban.until}>{(until) => <span>{t('moderation.sanction.until')} <When at={until()} /></span>}</Show>
                        <Show when={ban.by}><span>{t('moderation.by', { name: ban.by! })}</span></Show>
                      </span>
                    </span>
                    <Button kind="ghost" size="sm" onClick={() => lift(ban)}>{t('moderation.address.lift')}</Button>
                  </li>
                )}
              </For>
            </ul>
          </Show>
        )}
      </Loaded>
      {dialog.view}
    </>
  )
}
