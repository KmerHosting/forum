// The filters of a topic list. The server's form needs its "Apply" button; here a choice applies at once.
import { Show } from 'solid-js'
import { SelectField } from '@/components/select-field'
import { KINDS, kindText, languageOptions } from '@/components/options'
import { t } from '@/lib/i18n'

type Filters = { sort: string; kind: string | null; language: string | null; status: string | null; tag: string | null }

/** The current list with one filter changed, back on its first page. */
export function filterHref(name: string, value: string, here: string = location.href): string {
  const url = new URL(here)
  if (value) url.searchParams.set(name, value)
  else url.searchParams.delete(name)
  url.searchParams.delete('page')
  return `${url.pathname}${url.search}`
}

export default function ListFilters(props: { filters: Filters; view: string }) {
  const go = (name: string) => (value: string) => location.assign(filterHref(name, value))
  return (
    <div class="kf-filters" role="group" aria-label={t('ui.filter.label')}>
      <Show when={props.view !== 'ideas'}>
        <SelectField data-kh-track="list_filters.kind"
          id="kf-filter-kind"
          labelText={t('ui.filter.kind')}
          size="sm"
          value={props.filters.kind ?? ''}
          options={[{ value: '', text: t('ui.filter.all_kinds') }, ...KINDS.map((kind) => ({ value: kind as string, text: kindText(kind) }))]}
          onChoose={go('kind')}
        />
        <SelectField data-kh-track="list_filters.status"
          id="kf-filter-status"
          labelText={t('ui.filter.status')}
          size="sm"
          value={props.filters.status ?? ''}
          options={[{ value: '', text: t('ui.filter.all_statuses') }, { value: 'solved', text: t('ui.state.solved') }, { value: 'unsolved', text: t('ui.state.unsolved') }]}
          onChoose={go('status')}
        />
      </Show>
      <SelectField data-kh-track="list_filters.language"
        id="kf-filter-language"
        labelText={t('ui.filter.language')}
        size="sm"
        value={props.filters.language ?? ''}
        options={[{ value: '', text: t('ui.filter.all_languages') }, ...languageOptions()]}
        onChoose={go('language')}
      />
    </div>
  )
}
