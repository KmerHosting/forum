// Tags: rename, merge (rename to a tag that exists), block.
import { createSignal, For, Show } from 'solid-js'
import { Button, Search, TextInput } from '@/carbon'
import { Search as SearchIcon } from '@/carbon/icons'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'
import type { Listed, StaffTag } from '@/staff/types'
import { createDialog, createLoad, createNotice, Empty, Loaded, number, Pager, State } from '@/staff/ui'

const VALID = /^[a-z0-9]+([.-][a-z0-9]+)*$/

export default function Tags() {
  const [query, setQuery] = createSignal('')
  const [page, setPage] = createSignal(1)
  const load = createLoad<Listed<StaffTag>>(() => `/staff/tags?${new URLSearchParams({ q: query(), page: String(page()) })}`)
  const dialog = createDialog()
  const notice = createNotice()
  let timer: number | undefined
  const search = (value: string) => {
    setQuery(value)
    setPage(1)
    window.clearTimeout(timer)
    timer = window.setTimeout(() => void load.load(), 300)
  }
  const rename = (tag: StaffTag) => {
    const [name, setName] = createSignal(tag.slug)
    dialog.show({
      title: t('admin.tags.rename_title', { name: tag.slug }),
      text: t('admin.tags.rename_text'),
      confirm: t('admin.tags.rename'),
      ready: () => name() !== tag.slug && name().length <= 30 && VALID.test(name()),
      fields: () => <TextInput id="kf-tag-name" data-first="" labelText={t('admin.tags.name')} helperText={t('admin.tags.name_help')} maxlength={30} value={name()} onChange={(event) => setName(event.currentTarget.value.trim().toLowerCase())} />,
      run: async () => {
        await api('PUT', `/staff/tags/${encodeURIComponent(tag.slug)}/name`, { slug: name() })
        notice.say(t('admin.saved'))
        await load.load()
      },
    })
  }
  const block = (tag: StaffTag) =>
    dialog.show({
      title: t(tag.blocked ? 'admin.tags.allow_title' : 'admin.tags.block_title', { name: tag.slug }),
      text: t(tag.blocked ? 'admin.tags.allow_text' : 'admin.tags.block_text'),
      confirm: t(tag.blocked ? 'admin.tags.allow' : 'admin.tags.block'),
      danger: !tag.blocked,
      run: async () => {
        await api('PUT', `/staff/tags/${encodeURIComponent(tag.slug)}/blocked`, { blocked: !tag.blocked })
        notice.say(t('admin.saved'))
        await load.load()
      },
    })
  return (
    <>
      <Search labelText={t('admin.tags.search')} placeholder={t('admin.tags.search')} closeButtonLabelText={t('moderation.clear')} value={query()} maxlength={30} onChange={(event) => search(event.target.value)} />
      {notice.view}
      <Loaded load={load}>
        {(data) => (
          <Show when={data.items.length} fallback={<Empty icon={SearchIcon} title={t('admin.tags.none')} />}>
            <ul class="kf-staff-rows">
              <For each={data.items}>
                {(tag) => (
                  <li class="kf-staff-row kf-staff-row--split">
                    <span class="kf-staff-meta"><span class="kf-staff-row__name">{tag.slug}</span><span>{t('admin.tags.topics', { count: number(tag.topicCount) })}</span><Show when={tag.blocked}><State tone="bad">{t('admin.tags.blocked')}</State></Show></span>
                    <span class="kf-staff-actions">
                      <Button kind="ghost" size="sm" aria-label={`${t('admin.tags.rename')} ${tag.slug}`} onClick={() => rename(tag)}>{t('admin.tags.rename')}</Button>
                      <Button kind="ghost" size="sm" aria-label={`${t(tag.blocked ? 'admin.tags.allow' : 'admin.tags.block')} ${tag.slug}`} onClick={() => block(tag)}>{t(tag.blocked ? 'admin.tags.allow' : 'admin.tags.block')}</Button>
                    </span>
                  </li>
                )}
              </For>
            </ul>
            <Pager page={data.page} pages={data.pages} onPage={(next) => { setPage(next); void load.load() }} />
          </Show>
        )}
      </Loaded>
      {dialog.view}
    </>
  )
}
