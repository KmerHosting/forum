// The settings: each group is saved on its own, only when it changed.
import { createEffect, createSignal, For, Show, type JSX } from 'solid-js'
import { Button, Toggle } from '@/carbon'
import { api } from '@/lib/api'
import { t, tOr } from '@/lib/i18n'
import type { Level, Limit, Settings as Data } from '@/staff/types'
import { createDialog, createLoad, createNotice, Failure, failureText, Loaded } from '@/staff/ui'

const LEVELS = [0, 1, 2, 3, 4]
const RULES: Array<keyof Level> = ['posts', 'days', 'reputation', 'upheld_reports']
const POINTS = ['vote_up', 'vote_down', 'reaction', 'solution', 'daily_cap']
const SPANS = ['minute', 'hour', 'day'] as const

/** A whole number from a field, or null when the field holds something else. */
export function whole(text: string): number | null {
  return /^-?\d{1,6}$/.test(text.trim()) ? Number(text) : null
}

function NumberField(props: { label: string; value: number | null | undefined; min?: number; max?: number; empty?: string; onInput: (value: number | null) => void }) {
  let input!: HTMLInputElement
  // Only when it differs from what is typed: a lone "-" is not a number yet and must stay.
  createEffect(() => {
    const value = props.value ?? null
    if (whole(input.value) !== value) input.value = value === null ? '' : String(value)
  })
  return (
    <input
      ref={input}
      class="cds--text-input kf-staff-number"
      type="number"
      inputmode="numeric"
      aria-label={props.label}
      title={props.label}
      placeholder={props.empty}
      min={props.min ?? 0}
      max={props.max ?? 100000}
      step="1"
      onInput={(event) => props.onInput(whole(event.currentTarget.value))}
    />
  )
}

/** One setting with its own button. `edit` receives the copy being changed. */
function Group<T>(props: { title: string; text: string; settingKey: string; value: T; saved: (value: T) => void; valid?: (value: T) => boolean; confirm?: (save: () => Promise<void>) => void; children: (value: () => T, set: (value: T) => void) => JSX.Element }) {
  const [draft, setDraft] = createSignal(structuredClone(props.value))
  const [kept, setKept] = createSignal(JSON.stringify(props.value))
  const [error, setError] = createSignal('')
  const [busy, setBusy] = createSignal(false)
  const changed = () => JSON.stringify(draft()) !== kept()
  const save = async () => {
    setBusy(true)
    setError('')
    const value = draft()
    try {
      await api('PUT', `/staff/settings/${props.settingKey}`, { value })
      setKept(JSON.stringify(value))
      props.saved(value)
    } catch (failure) {
      setError(failureText(failure))
    } finally {
      setBusy(false)
    }
  }
  return (
    <section class="kf-staff-group" aria-label={props.title}>
      <h2>{props.title}</h2>
      <p>{props.text}</p>
      {props.children(draft, (value) => setDraft(() => value))}
      <Failure text={error()} />
      <Show when={changed()}>
        <div class="kf-staff-actions">
          <Button size="md" disabled={busy() || !(props.valid?.(draft()) ?? true)} onClick={() => (props.confirm ? props.confirm(save) : void save())}>{t('admin.save')}</Button>
          <Button size="md" kind="ghost" disabled={busy()} onClick={() => setDraft(() => JSON.parse(kept()) as T)}>{t('admin.undo')}</Button>
        </div>
      </Show>
    </section>
  )
}

const isWhole = (value: unknown) => typeof value === 'number' && Number.isInteger(value)
const everyNumber = (value: unknown): boolean => (typeof value === 'object' && value !== null ? Object.values(value).every(everyNumber) : isWhole(value))

/** A table whose cells are fields: levels across, rules down. On a phone it scrolls sideways. */
function Fields(props: { caption: string; columns: string[]; rows: Array<{ name: string; cells: JSX.Element[] }> }) {
  return (
    <div class="kf-staff-scroll" tabindex="0" role="region" aria-label={props.caption}>
      <table class="kf-staff-table">
        <thead><tr><th scope="col">{props.caption}</th><For each={props.columns}>{(name) => <th scope="col">{name}</th>}</For></tr></thead>
        <tbody><For each={props.rows}>{(row) => <tr><th scope="row">{row.name}</th><For each={row.cells}>{(cell) => <td>{cell}</td>}</For></tr>}</For></tbody>
      </table>
    </div>
  )
}

export default function Settings() {
  const load = createLoad<Data>(() => '/staff/settings')
  const dialog = createDialog()
  const notice = createNotice()
  const saved = () => notice.say(t('admin.saved'))
  const level = (value: number) => t(`moderation.trust.${value}`)
  return (
    <>
      {notice.view}
      <Loaded load={load}>
        {(data) => (
          <>
            <Group title={t('admin.setting.registration_open')} text={t('admin.setting.registration_open_text')} settingKey="registration_open" value={data.registration_open} saved={saved}>
              {(value, set) => <Toggle id="kf-set-open" hideLabel labelText={t('admin.setting.registration_open')} labelA={t('admin.no')} labelB={t('admin.yes')} toggled={value()} onToggle={set} />}
            </Group>
            <Group title={t('admin.setting.first_posts_to_review')} text={t('admin.setting.first_posts_to_review_text')} settingKey="first_posts_to_review" value={data.first_posts_to_review as number | null} valid={(value) => isWhole(value) && value! >= 0 && value! <= 20} saved={saved}>
              {(value, set) => <NumberField label={t('admin.setting.first_posts_to_review')} max={20} value={value()} onInput={set} />}
            </Group>
            <Group title={t('admin.setting.embeddings_enabled')} text={t('admin.setting.embeddings_enabled_text')} settingKey="embeddings_enabled" value={data.embeddings_enabled} saved={saved}>
              {(value, set) => <Toggle id="kf-set-meaning" hideLabel labelText={t('admin.setting.embeddings_enabled')} labelA={t('admin.no')} labelB={t('admin.yes')} toggled={value()} onToggle={set} />}
            </Group>
            <Group title={t('admin.setting.rules_version')} text={t('admin.setting.rules_version_text')} settingKey="rules_version" value={data.rules_version as number | null} valid={(value) => isWhole(value) && value! >= 1} saved={saved}
              confirm={(save) => dialog.show({ title: t('admin.setting.rules_title'), text: t('admin.setting.rules_confirm'), confirm: t('admin.save'), run: save })}>
              {(value, set) => <NumberField label={t('admin.setting.rules_version')} min={data.rules_version} max={1000} value={value()} onInput={set} />}
            </Group>
            <Group title={t('admin.setting.trust')} text={t('admin.setting.trust_text')} settingKey="trust" value={data.trust} valid={everyNumber} saved={saved}>
              {(value, set) => (
                <>
                  <Fields caption={t('admin.setting.to_reach')} columns={['1', '2', '3'].map((name) => level(Number(name)))} rows={RULES.map((rule) => ({
                    name: t(`admin.trust.${rule}`),
                    cells: (['1', '2', '3'] as const).map((name) => <NumberField label={`${t(`admin.trust.${rule}`)}, ${level(Number(name))}`} value={value()[name][rule] ?? 0} onInput={(next) => set({ ...value(), [name]: { ...value()[name], [rule]: next } })} />),
                  }))} />
                  <label class="kf-staff-line"><span>{t('admin.trust.report_days')}</span><NumberField label={t('admin.trust.report_days')} max={3650} value={value().report_days} onInput={(next) => set({ ...value(), report_days: next as number })} /></label>
                </>
              )}
            </Group>
            <Group title={t('admin.setting.reputation')} text={t('admin.setting.reputation_text')} settingKey="reputation" value={data.reputation} valid={everyNumber} saved={saved}>
              {(value, set) => <For each={POINTS}>{(name) => <label class="kf-staff-line"><span>{t(`admin.points.${name}`)}</span><NumberField label={t(`admin.points.${name}`)} min={name === 'vote_down' ? -100 : 0} max={name === 'vote_down' ? 0 : 10000} value={value()[name]} onInput={(next) => set({ ...value(), [name]: next as number })} /></label>}</For>}
            </Group>
            <Group title={t('admin.setting.limits')} text={t('admin.setting.limits_text')} settingKey="limits" value={data.limits} valid={(value) => Object.entries(value).every(([name, limit]) => (name === 'links' ? (limit as Array<number | null>).every((item) => item === null || isWhole(item)) : everyNumber(limit)))} saved={saved}>
              {(value, set) => {
                type Line = { name: string; span?: (typeof SPANS)[number] }
                const lists = Object.entries(data.limits).flatMap(([name, limit]): Line[] => (Array.isArray(limit) ? [{ name }] : SPANS.filter((span) => limit[span]).map((span) => ({ name, span }))))
                const list = (name: string, span?: (typeof SPANS)[number]) => (span ? (value()[name] as Limit)[span]! : (value()[name] as Array<number | null>))
                const put = (name: string, span: (typeof SPANS)[number] | undefined, at: number, next: number | null) => {
                  const numbers = list(name, span).map((item, index) => (index === at ? next : item))
                  set({ ...value(), [name]: span ? { ...(value()[name] as Limit), [span]: numbers } : numbers } as Data['limits'])
                }
                return (
                  <Fields caption={t('admin.setting.at_most')} columns={LEVELS.map(level)} rows={lists.map(({ name, span }) => {
                    const label = `${tOr(`admin.limit.${name}`, name)}${span ? `, ${t(`admin.limit.per_${span}`)}` : ''}`
                    return { name: label, cells: LEVELS.map((at) => <NumberField label={`${label}, ${level(at)}`} empty={span ? undefined : t('admin.limit.none')} value={list(name, span)[at]} onInput={(next) => put(name, span, at, next)} />) }
                  })} />
                )
              }}
            </Group>
          </>
        )}
      </Loaded>
      {dialog.view}
    </>
  )
}
