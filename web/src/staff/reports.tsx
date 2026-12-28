// Reported posts, one line per post with everyone's reports.
import { createSignal, For, Show } from 'solid-js'
import { Button, Checkbox, ContentSwitcher, Switch } from '@/carbon'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'
import { openAddressBan } from '@/staff/address-ban'
import type { ReportedPost, Reports as Data, ReportState } from '@/staff/types'
import { AuthorLine, createDialog, createLoad, createNotice, Empty, Failure, failureText, Loaded, memberHref, number, PostPlace, PostText, postHref, State, When } from '@/staff/ui'

const STATES: ReportState[] = ['open', 'resolved', 'dismissed']

export default function Reports() {
  const [state, setState] = createSignal<ReportState>('open')
  const load = createLoad<Data>(() => `/staff/reports?state=${state()}`)
  const [end, setEnd] = createSignal(false)
  const [error, setError] = createSignal('')
  const dialog = createDialog()
  const notice = createNotice()
  const items = () => load.data()?.items ?? []
  const change = (next: ReportState) => {
    setState(next)
    setEnd(false)
    load.setData(undefined)
    void load.load()
  }
  const done = (item: ReportedPost, text: string) => {
    load.setData((data) => data && { total: Math.max(0, data.total - 1), items: data.items.filter((other) => other !== item) })
    notice.say(text)
    if (!items().length) void load.load()
  }
  const resolve = (item: ReportedPost) => {
    const [remove, setRemove] = createSignal(item.post.state !== 'deleted')
    dialog.show({
      title: t('moderation.reports.resolve_title'),
      text: t('moderation.reports.resolve_text'),
      confirm: t('moderation.reports.resolve'),
      danger: true,
      reason: 'required',
      reasonHelp: t('moderation.reports.reason_help'),
      fields: () => (
        <Show when={item.post.state !== 'deleted'}>
          <Checkbox id="kf-report-remove" labelText={t('moderation.reports.remove')} checked={remove()} onChange={(_event, data) => setRemove(data.checked)} />
        </Show>
      ),
      run: async (reason) => {
        await api('POST', `/staff/reports/${item.post.id}`, { decision: 'resolve', remove: remove(), reason })
        done(item, t('moderation.reports.resolved'))
      },
    })
  }
  const dismiss = (item: ReportedPost) =>
    dialog.show({
      title: t('moderation.reports.dismiss_title'),
      text: t('moderation.reports.dismiss_text'),
      confirm: t('moderation.reports.dismiss'),
      reason: 'optional',
      run: async (reason) => {
        await api('POST', `/staff/reports/${item.post.id}`, { decision: 'dismiss', reason })
        done(item, t('moderation.reports.dismissed'))
      },
    })
  const more = async () => {
    try {
      const next = await api<Data>('GET', `/staff/reports?state=${state()}&cursor=${items().at(-1)?.cursor}`)
      if (next.items.length < 20) setEnd(true)
      load.setData((data) => data && { total: data.total, items: [...data.items, ...next.items] })
    } catch (failure) {
      setError(failureText(failure))
    }
  }
  return (
    <>
      <ContentSwitcher selectedIndex={STATES.indexOf(state())} onChange={(event) => change(STATES[Number(event.index)])} class="kf-staff-switch">
        <For each={STATES}>{(name) => <Switch name={name} text={t(`moderation.reports.state.${name}`)} />}</For>
      </ContentSwitcher>
      {notice.view}
      <Failure text={error()} />
      <Loaded load={load}>
        {() => (
          <Show when={items().length} fallback={<Empty title={t(`moderation.reports.empty.${state()}`)} />}>
            <Show when={state() === 'open'}><p class="kf-staff-meta"><span>{t('moderation.reports.waiting', { count: number(load.data()!.total) })}</span></p></Show>
            <ol class="kf-staff-list">
              <For each={items()}>
                {(item) => (
                  <li>
                    <article class="kf-staff-item">
                      <h2><a class="kf-link" href={postHref(item.post.topic.id, item.post.position)}>{item.post.topic.title}</a></h2>
                      <PostPlace post={item.post} />
                      <Show when={item.post.state !== 'published'}><p><State tone={item.post.state === 'held' ? 'warning' : 'neutral'}>{t(`moderation.post_state.${item.post.state}`)}</State></p></Show>
                      <ul class="kf-staff-reasons">
                        <For each={item.reports}>
                          {(report) => (
                            <li>
                              <strong>{t(`moderation.reason.${report.reason}`)}</strong>
                              <Show when={report.note}><span>{report.note}</span></Show>
                              <span class="kf-staff-meta">
                                <Show when={report.reporter} fallback={<span>{t('moderation.unknown_member')}</span>}>{(handle) => <a class="kf-link" href={memberHref(handle())}>{handle()}</a>}</Show>
                                <When at={report.createdAt} />
                                <Show when={report.handledBy}><span>{t('moderation.reports.handled_by', { name: report.handledBy! })}</span></Show>
                              </span>
                            </li>
                          )}
                        </For>
                      </ul>
                      <PostText post={item.post} />
                      <AuthorLine author={item.author} history={item.history} />
                      <Show when={state() === 'open'}>
                        <div class="kf-staff-actions">
                          <Button size="md" kind="danger" onClick={() => resolve(item)}>{t('moderation.reports.resolve')}</Button>
                          <Button size="md" kind="tertiary" onClick={() => dismiss(item)}>{t('moderation.reports.dismiss')}</Button>
                          <Button size="md" kind="ghost" onClick={() => void openAddressBan(dialog, item.post.id, notice.say)}>{t('moderation.address.ban')}</Button>
                        </div>
                      </Show>
                    </article>
                  </li>
                )}
              </For>
            </ol>
            <Show when={!end() && items().length >= 20}><Button kind="tertiary" onClick={() => void more()}>{t('moderation.more')}</Button></Show>
          </Show>
        )}
      </Loaded>
      {dialog.view}
    </>
  )
}
