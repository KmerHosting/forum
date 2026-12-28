// The staff area: one page per section (/staff, /staff/reviews...), so every view has an address.
import { For, lazy, Show, Suspense } from 'solid-js'
import { Dynamic } from 'solid-js/web'
import { InlineLoading } from '@/carbon'
import { t } from '@/lib/i18n'
import { href, viewer } from '@/lib/viewer'
import './staff.scss'

const sections = {
  overview: lazy(() => import('@/staff/overview')),
  reviews: lazy(() => import('@/staff/reviews')),
  reports: lazy(() => import('@/staff/reports')),
  members: lazy(() => import('@/staff/members')),
  tags: lazy(() => import('@/staff/tags')),
  words: lazy(() => import('@/staff/words')),
  addresses: lazy(() => import('@/staff/addresses')),
  categories: lazy(() => import('@/staff/categories')),
  settings: lazy(() => import('@/staff/settings')),
  audit: lazy(() => import('@/staff/audit')),
}
export type Section = keyof typeof sections
const ADMIN: Section[] = ['categories', 'settings']

export default function StaffArea(props: { section: Section }) {
  const visible = () => (Object.keys(sections) as Section[]).filter((name) => !ADMIN.includes(name) || viewer.member?.role === 'admin')
  return (
    <div class="kf-staff">
      <nav class="kf-staff-nav" aria-label={t('moderation.area')}>
        <ul>
          <For each={visible()}>
            {(name) => (
              <li>
                <a href={href(name === 'overview' ? '/staff' : `/staff/${name}`)} aria-current={name === props.section ? 'page' : undefined}>{t(`moderation.section.${name}`)}</a>
              </li>
            )}
          </For>
        </ul>
      </nav>
      <section class="kf-staff-main">
        <h1>{t(`moderation.section.${props.section}`)}</h1>
        <p class="kf-staff-lead">{t(`moderation.lead.${props.section}`)}</p>
        <Suspense fallback={<InlineLoading description={t('moderation.loading')} />}>
          <Show when={sections[props.section]}>{(view) => <Dynamic component={view()} />}</Show>
        </Suspense>
      </section>
    </div>
  )
}
