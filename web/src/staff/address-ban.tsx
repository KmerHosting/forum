// Blocks the address a post was sent from. The staff never see the address, only how many other
// members use it: a mobile network gives the same one to many people.
import { createSignal } from 'solid-js'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'
import { Choice, type createDialog, number } from '@/staff/ui'

const DAYS = [1, 3, 7, 14, 30]

export async function openAddressBan(dialog: ReturnType<typeof createDialog>, post: number, say: (text: string) => void) {
  const [days, setDays] = createSignal('3')
  let about: { known: boolean; otherMembers: number; banned: boolean }
  try {
    about = await api('GET', `/staff/posts/${post}/address`)
  } catch {
    about = { known: true, otherMembers: 0, banned: false }
  }
  if (!about.known) return say(t('moderation.address.unknown'))
  dialog.show({
    title: t('moderation.address.title'),
    text: about.otherMembers > 0 ? t('moderation.address.shared', { count: number(about.otherMembers) }) : t('moderation.address.text'),
    confirm: t('moderation.address.ban'),
    danger: true,
    reason: 'required',
    fields: () => <Choice label={t('moderation.address.days')} value={days()} onChange={setDays} options={DAYS.map((value) => ({ value: String(value), text: t('moderation.days', { count: value }) }))} />,
    run: async (reason) => {
      await api('POST', `/staff/posts/${post}/address`, { days: Number(days()), reason })
      say(t('moderation.address.banned'))
    },
  })
}
