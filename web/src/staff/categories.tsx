// The categories: order, texts, what they accept. Two levels. The address never changes.
import { createSignal, For, Show } from 'solid-js'
import { Button, Checkbox, IconButton, TextArea, TextInput, Toggle } from '@/carbon'
import { ChevronDown, ChevronUp } from '@/carbon/icons'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'
import type { Kind, Role } from '@/lib/types'
import type { StaffCategory } from '@/staff/types'
import { categoryName, Choice, createDialog, createLoad, createNotice, Failure, failureText, Loaded, number, State } from '@/staff/ui'

const KINDS: Kind[] = ['question', 'discussion', 'tutorial', 'idea', 'announcement']
const ROLES: Role[] = ['member', 'moderator', 'admin']
/** Names of @carbon/icons the public pages can draw (server/src/content/icons.rs). */
const ICONS = ['Api', 'Application', 'Bullhorn', 'Catalog', 'Certificate', 'Chat', 'Cloud', 'Code', 'DataBase', 'Debug', 'Development', 'Document', 'Earth', 'Education', 'Email', 'Forum', 'Gift', 'Idea', 'Terminal', 'Tools', 'VirtualMachine']

/** The categories as listed: each one followed by those under it. */
export function tree(all: StaffCategory[]): StaffCategory[] {
  const order = (list: StaffCategory[]) => [...list].sort((a, b) => a.position - b.position || a.id - b.id)
  return order(all.filter((item) => !item.parent)).flatMap((item) => [item, ...order(all.filter((child) => child.parent === item.slug))])
}

/** The slugs after moving a category among those of its level, or null at the end of the list. */
export function moved(all: StaffCategory[], slug: string, step: -1 | 1): string[] | null {
  const list = tree(all)
  const item = list.find((other) => other.slug === slug)
  if (!item) return null
  const level = list.filter((other) => other.parent === item.parent)
  const other = level[level.indexOf(item) + step]
  if (!other) return null
  const swapped = all.map((entry) => (entry === item ? { ...entry, position: level.indexOf(other) } : entry === other ? { ...entry, position: level.indexOf(item) } : { ...entry, position: level.includes(entry) ? level.indexOf(entry) : list.indexOf(entry) }))
  return tree(swapped).map((entry) => entry.slug)
}

export default function Categories() {
  const load = createLoad<StaffCategory[]>(() => '/staff/categories')
  const [error, setError] = createSignal('')
  const [busy, setBusy] = createSignal(false)
  const dialog = createDialog()
  const notice = createNotice()
  const all = () => load.data() ?? []
  const act = async (work: () => Promise<unknown>) => {
    setBusy(true)
    setError('')
    try {
      await work()
      await load.load()
      notice.say(t('admin.saved'))
    } catch (failure) {
      setError(failureText(failure))
    } finally {
      setBusy(false)
    }
  }
  const move = (item: StaffCategory, step: -1 | 1) => {
    const slugs = moved(all(), item.slug, step)
    if (slugs) void act(() => api('PUT', '/staff/categories/order', { slugs }))
  }
  const edit = (item?: StaffCategory) => {
    const [form, setForm] = createSignal({
      slug: item?.slug ?? '', name: item?.name ?? '', description: item?.description ?? '', icon: item?.icon ?? 'Forum', parent: item?.parent ?? '',
      topicKinds: item?.topicKinds ?? (['question', 'discussion'] as Kind[]), postRole: item?.postRole ?? ('member' as Role), docsUrl: item?.docsUrl ?? '', prefersSupport: item?.prefersSupport ?? false,
    })
    const set = (part: Partial<ReturnType<typeof form>>) => setForm((old) => ({ ...old, ...part }))
    const hasChildren = all().some((other) => item && other.parent === item.slug)
    dialog.show({
      title: item ? t('admin.categories.edit_title', { name: categoryName(item) }) : t('admin.categories.new'),
      text: item ? t('admin.categories.address_note', { slug: item.slug }) : undefined,
      confirm: t('admin.save'),
      ready: () => form().name.trim().length >= 2 && form().topicKinds.length > 0 && (Boolean(item) || /^[a-z0-9]+(-[a-z0-9]+)*$/.test(form().slug)),
      fields: () => (
        <>
          <TextInput id="kf-cat-name" data-first="" labelText={t('admin.categories.name')} helperText={t('admin.categories.name_help')} maxlength={60} value={form().name} onChange={(event) => set({ name: event.currentTarget.value })} />
          <Show when={!item}><TextInput id="kf-cat-slug" labelText={t('admin.categories.slug')} helperText={t('admin.categories.slug_help')} maxlength={50} value={form().slug} onChange={(event) => set({ slug: event.currentTarget.value.trim().toLowerCase() })} /></Show>
          <TextArea id="kf-cat-text" labelText={t('admin.categories.description')} rows={2} maxlength={300} value={form().description} onChange={(event) => set({ description: event.currentTarget.value })} />
          <Choice label={t('admin.categories.parent')} value={form().parent} disabled={hasChildren} helperText={hasChildren ? t('admin.categories.parent_fixed') : undefined} onChange={(parent) => set({ parent })}
            options={[{ value: '', text: t('admin.categories.no_parent') }, ...tree(all()).filter((other) => !other.parent && other.slug !== item?.slug).map((other) => ({ value: other.slug, text: categoryName(other) }))]} />
          <fieldset class="kf-staff-checks">
            <legend class="cds--label">{t('admin.categories.kinds')}</legend>
            <For each={KINDS}>{(kind) => <Checkbox id={`kf-cat-${kind}`} labelText={t(`moderation.kind.${kind}`)} checked={form().topicKinds.includes(kind)} onChange={(_event, data) => set({ topicKinds: data.checked ? [...form().topicKinds, kind] : form().topicKinds.filter((other) => other !== kind) })} />}</For>
          </fieldset>
          <Choice label={t('admin.categories.post_role')} value={form().postRole} onChange={(role) => set({ postRole: role as Role })} options={ROLES.map((value) => ({ value, text: t(`admin.categories.post_${value}`) }))} />
          <Choice label={t('admin.categories.icon')} value={form().icon} onChange={(icon) => set({ icon })} options={[...new Set([...ICONS, form().icon])].map((value) => ({ value, text: value }))} />
          <TextInput id="kf-cat-docs" type="url" labelText={t('admin.categories.docs')} helperText={t('admin.categories.docs_help')} maxlength={300} value={form().docsUrl} onChange={(event) => set({ docsUrl: event.currentTarget.value })} />
          <Toggle id="kf-cat-support" labelText={t('admin.categories.support')} labelA={t('admin.no')} labelB={t('admin.yes')} toggled={form().prefersSupport} onToggle={(prefersSupport) => set({ prefersSupport })} />
        </>
      ),
      run: async () => {
        const { slug, docsUrl, parent, ...rest } = form()
        const body = { ...rest, parent: parent || null, docsUrl: docsUrl.trim() || null }
        if (item) await api('PUT', `/staff/categories/${item.id}`, body)
        else await api('POST', '/staff/categories', { ...body, slug })
        notice.say(t('admin.saved'))
        await load.load()
      },
    })
  }
  const archive = (item: StaffCategory) =>
    item.archived
      ? void act(() => api('PUT', `/staff/categories/${item.id}/archived`, { archived: false }))
      : dialog.show({
          title: t('admin.categories.archive_title', { name: categoryName(item) }),
          text: t('admin.categories.archive_text'),
          confirm: t('admin.categories.archive'),
          danger: true,
          run: () => act(() => api('PUT', `/staff/categories/${item.id}/archived`, { archived: true })),
        })
  return (
    <>
      <Button onClick={() => edit()}>{t('admin.categories.new')}</Button>
      {notice.view}
      <Failure text={error()} />
      <Loaded load={load}>
        {() => (
          <ul class="kf-staff-rows">
            <For each={tree(all())}>
              {(item) => (
                <li class="kf-staff-row kf-staff-row--split" classList={{ 'kf-staff-row--child': Boolean(item.parent) }}>
                  <span>
                    <span class="kf-staff-row__name">{categoryName(item)}</span>
                    <span class="kf-staff-meta">
                      <span>{item.slug}</span>
                      <span>{t('admin.tags.topics', { count: number(item.topicCount) })}</span>
                      <Show when={item.postRole !== 'member'}><span>{t(`admin.categories.post_${item.postRole}`)}</span></Show>
                      <Show when={item.archived}><State tone="neutral">{t('admin.categories.archived')}</State></Show>
                    </span>
                  </span>
                  <span class="kf-staff-actions">
                    <IconButton kind="ghost" size="sm" label={t('admin.categories.up', { name: categoryName(item) })} disabled={busy() || !moved(all(), item.slug, -1)} onClick={() => move(item, -1)}><ChevronUp /></IconButton>
                    <IconButton kind="ghost" size="sm" label={t('admin.categories.down', { name: categoryName(item) })} disabled={busy() || !moved(all(), item.slug, 1)} onClick={() => move(item, 1)}><ChevronDown /></IconButton>
                    <Button kind="ghost" size="sm" disabled={busy()} aria-label={`${t('admin.edit')} ${categoryName(item)}`} onClick={() => edit(item)}>{t('admin.edit')}</Button>
                    <Button kind="ghost" size="sm" disabled={busy()} aria-label={`${t(item.archived ? 'admin.categories.reopen' : 'admin.categories.archive')} ${categoryName(item)}`} onClick={() => archive(item)}>{t(item.archived ? 'admin.categories.reopen' : 'admin.categories.archive')}</Button>
                  </span>
                </li>
              )}
            </For>
          </ul>
        )}
      </Loaded>
      {dialog.view}
    </>
  )
}
