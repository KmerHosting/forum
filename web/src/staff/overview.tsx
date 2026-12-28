// Statistics: what waits, how the community does, and thirty days as columns.
import { createMemo, createSignal, For, Show } from 'solid-js'
import { t } from '@/lib/i18n'
import { href, viewer } from '@/lib/viewer'
import type { Day, Overview as Data } from '@/staff/types'
import { Choice, createLoad, Loaded, number, State, When } from '@/staff/ui'

const SERIES = ['topics', 'posts', 'activeMembers', 'newMembers', 'solved'] as const
type Series = (typeof SERIES)[number]

/** "2 h 5 min", in the words of the visitor's language. */
export function duration(seconds: number): string {
  const unit = (value: number, name: 'day' | 'hour' | 'minute') => new Intl.NumberFormat(viewer.locale, { style: 'unit', unit: name, unitDisplay: 'short' }).format(value)
  const minutes = Math.max(1, Math.round(seconds / 60))
  const [days, hours, rest] = [Math.floor(minutes / 1440), Math.floor((minutes % 1440) / 60), minutes % 60]
  const parts = days ? [unit(days, 'day'), hours ? unit(hours, 'hour') : ''] : hours ? [unit(hours, 'hour'), rest ? unit(rest, 'minute') : ''] : [unit(rest, 'minute')]
  return parts.filter(Boolean).join(' ')
}

/** The top of the scale: 1, 2 or 5 times a power of ten, so that its half is easy to read. */
export function scaleTop(highest: number): number {
  if (highest <= 2) return 2
  const power = 10 ** Math.floor(Math.log10(highest))
  return [1, 2, 4, 5, 10].map((step) => step * power).find((top) => top >= highest && top % 2 === 0) ?? 10 * power
}

const dayName = (day: string) => new Intl.DateTimeFormat(viewer.locale, { month: 'short', day: 'numeric', timeZone: 'UTC' }).format(new Date(`${day}T00:00:00Z`))

function Figure(props: { label: string; value: string; note?: string; href?: string }) {
  const content = () => (
    <>
      <span class="kf-staff-figure__label">{props.label}</span>
      <span class="kf-staff-figure__value">{props.value}</span>
      <Show when={props.note}><span class="kf-staff-figure__note">{props.note}</span></Show>
    </>
  )
  return (
    <li>
      <Show when={props.href} fallback={<div class="kf-staff-figure">{content()}</div>}>
        <a class="kf-staff-figure kf-staff-figure--link" href={props.href}>{content()}</a>
      </Show>
    </li>
  )
}

/** One column per day. The day under the pointer or the focus is written above the columns. */
export function Columns(props: { days: Day[]; series: Series }) {
  const [active, setActive] = createSignal<number>()
  const top = createMemo(() => scaleTop(Math.max(0, ...props.days.map((day) => day[props.series]))))
  const total = () => props.days.reduce((sum, day) => sum + day[props.series], 0)
  const shown = () => {
    const day = active() === undefined ? undefined : props.days[active()!]
    return day ? `${dayName(day.day)}: ${number(day[props.series])}` : ''
  }
  const move = (event: KeyboardEvent) => {
    const step = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0
    if (!step) return
    event.preventDefault()
    setActive((at) => Math.min(props.days.length - 1, Math.max(0, (at ?? (step > 0 ? -1 : props.days.length)) + step)))
  }
  return (
    <figure class="kf-staff-chart">
      <p class="kf-staff-chart__value" aria-live="polite">{shown() || t('admin.chart.hint')}</p>
      <div
        class="kf-staff-chart__plot"
        role="img"
        tabindex="0"
        aria-label={t('admin.chart.label', { name: t(`admin.series.${props.series}`), total: number(total()) })}
        onKeyDown={move}
        onMouseLeave={() => setActive(undefined)}
        onBlur={() => setActive(undefined)}
      >
        <span class="kf-staff-chart__line" style={{ 'inset-block-end': '100%' }}><span>{number(top())}</span></span>
        <span class="kf-staff-chart__line" style={{ 'inset-block-end': '50%' }}><span>{number(top() / 2)}</span></span>
        <div class="kf-staff-chart__columns">
          <For each={props.days}>
            {(day, index) => (
              <span class="kf-staff-chart__slot" classList={{ 'is-active': active() === index() }} onMouseEnter={() => setActive(index())} onPointerDown={() => setActive(index())}>
                <span class="kf-staff-chart__column" style={{ 'block-size': `${(day[props.series] / top()) * 100}%` }} />
              </span>
            )}
          </For>
        </div>
      </div>
      <div class="kf-staff-chart__days" aria-hidden="true">
        <Show when={props.days.length}><span>{dayName(props.days[0].day)}</span><span>{dayName(props.days[Math.floor(props.days.length / 2)].day)}</span><span>{t('admin.chart.today')}</span></Show>
      </div>
      <details class="kf-staff-details">
        <summary>{t('admin.chart.table')}</summary>
        <table class="kf-staff-table">
          <thead><tr><th scope="col">{t('admin.chart.day')}</th><th scope="col">{t(`admin.series.${props.series}`)}</th></tr></thead>
          <tbody><For each={[...props.days].reverse()}>{(day) => <tr><td>{dayName(day.day)}</td><td>{number(day[props.series])}</td></tr>}</For></tbody>
        </table>
      </details>
    </figure>
  )
}

export default function Overview() {
  const load = createLoad<Data>(() => '/staff/overview')
  const [series, setSeries] = createSignal<Series>('topics')
  return (
    <Loaded load={load}>
      {(data) => (
        <>
          <h2>{t('admin.waiting')}</h2>
          <ul class="kf-staff-figures">
            <Figure label={t('admin.figure.reviews')} value={number(data.reviews)} href={href('/staff/reviews')} />
            <Figure label={t('admin.figure.reports')} value={number(data.reports)} href={href('/staff/reports')} />
          </ul>
          <Show when={data.oldestReviewAt} fallback={<Show when={!data.reports}><p><State tone="good">{t('admin.nothing_waits')}</State></p></Show>}>
            {(at) => <p class="kf-staff-meta"><State tone="warning">{t('admin.oldest_review')}</State><When at={at()} /></p>}
          </Show>
          <h2>{t('admin.community')}</h2>
          <ul class="kf-staff-figures">
            <Figure label={t('admin.figure.topics')} value={number(data.topics)} note={t('admin.figure.topics_before', { count: number(data.topicsBefore) })} />
            <Figure label={t('admin.figure.unanswered')} value={number(data.unanswered)} href={href('/?sort=unanswered')} />
            <Figure label={t('admin.figure.first_answer')} value={data.medianFirstAnswerSeconds === null ? t('admin.none_yet') : duration(data.medianFirstAnswerSeconds)} note={t('admin.figure.first_answer_note')} />
            <Figure label={t('admin.figure.active')} value={number(data.activeMembers)} note={t('admin.figure.last_seven_days')} />
            <Figure label={t('admin.figure.new_members')} value={number(data.newMembers)} note={t('admin.figure.last_seven_days')} />
          </ul>
          <div class="kf-staff-heading">
            <h2>{t('admin.last_thirty_days')}</h2>
            <Choice label={t('admin.show')} hideLabel value={series()} onChange={(value) => setSeries(value as Series)} options={SERIES.map((name) => ({ value: name, text: t(`admin.series.${name}`) }))} />
          </div>
          <Columns days={data.days} series={series()} />
        </>
      )}
    </Loaded>
  )
}
