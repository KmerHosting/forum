// Members: search, one member's record, sanctions and role. Never an e-mail address, an IP address
// or anything of the KmerHosting account: the server does not send them.
import { createSignal, For, Show } from 'solid-js'
import { Button, Search } from '@/carbon'
import { Search as SearchIcon } from '@/carbon/icons'
import { api } from '@/lib/api'
import { t } from '@/lib/i18n'
import { href, viewer } from '@/lib/viewer'
import type { Listed, MemberDetails, Sanction, SanctionKind, StaffMember } from '@/staff/types'
import { Choice, createDialog, createLoad, createNotice, Empty, Loaded, memberHref, MemberState, number, Pager, postHref, Radios, State, When } from '@/staff/ui'

const FILTERS = ['all', 'new', 'sanctioned', 'staff']
const DAYS = [1, 3, 7, 14, 30, 90, 365]
const KINDS: SanctionKind[] = ['suspension', 'ban', 'shadow_ban']

export default function Members() {
  const chosen = new URLSearchParams(location.search).get('m')
  return <Show when={chosen} fallback={<MemberList />}>{(handle) => <MemberRecord handle={handle()} />}</Show>
}

function MemberList() {
  const [query, setQuery] = createSignal('')
  const [filter, setFilter] = createSignal('all')
  const [page, setPage] = createSignal(1)
  const load = createLoad<Listed<StaffMember>>(() => `/staff/members?${new URLSearchParams({ q: query(), filter: filter(), page: String(page()) })}`)
  let timer: number | undefined
  const ask = (wait = 0) => {
    window.clearTimeout(timer)
    timer = window.setTimeout(() => void load.load(), wait)
  }
  const restart = (wait = 0) => {
    setPage(1)
    ask(wait)
  }
  return (
    <>
      <div class="kf-staff-filters">
        <Search labelText={t('moderation.members.search')} placeholder={t('moderation.members.search')} closeButtonLabelText={t('moderation.clear')} value={query()} maxlength={30} onChange={(event) => { setQuery(event.target.value); restart(300) }} />
        <Choice label={t('moderation.members.filter')} hideLabel value={filter()} onChange={(value) => { setFilter(value); restart() }} options={FILTERS.map((value) => ({ value, text: t(`moderation.members.filter_${value}`) }))} />
      </div>
      <Loaded load={load}>
        {(data) => (
          <Show when={data.items.length} fallback={<Empty icon={SearchIcon} title={t('moderation.members.none')} />}>
            <ul class="kf-staff-rows">
              <For each={data.items}>
                {(member) => (
                  <li>
                    <a class="kf-staff-row" href={memberHref(member.handle)}>
                      <span class="kf-staff-row__name">{member.handle}</span>
                      <span class="kf-staff-meta">
                        <MemberState member={member} />
                        <span>{t('moderation.trust_level', { level: member.trustLevel })}</span>
                        <span>{t('moderation.members.posts', { count: number(member.topicCount + member.postCount) })}</span>
                        <span>{t('moderation.members.seen')} <When at={member.lastSeenAt} /></span>
                      </span>
                    </a>
                  </li>
                )}
              </For>
            </ul>
            <Pager page={data.page} pages={data.pages} onPage={(next) => { setPage(next); ask() }} />
          </Show>
        )}
      </Loaded>
    </>
  )
}

function MemberRecord(props: { handle: string }) {
  const load = createLoad<MemberDetails>(() => `/staff/members/${encodeURIComponent(props.handle)}`)
  const dialog = createDialog()
  const notice = createNotice()
  const sanction = (member: MemberDetails) => {
    const [kind, setKind] = createSignal<SanctionKind>('suspension')
    const [days, setDays] = createSignal('7')
    dialog.show({
      title: t('moderation.sanction.title', { name: member.handle }),
      confirm: t('moderation.sanction.apply'),
      danger: true,
      reason: 'required',
      reasonHelp: t('moderation.sanction.reason_help'),
      fields: () => (
        <>
          <Radios legend={t('moderation.sanction.kind')} name="kf-sanction" value={kind()} onChange={(value) => { setKind(value as SanctionKind); setDays(value === 'suspension' ? '7' : '') }}
            options={KINDS.map((value) => ({ value, text: t(`moderation.sanction.${value}`), help: t(`moderation.sanction.${value}_text`) }))} />
          <Choice label={t('moderation.sanction.length')} value={days()} onChange={setDays}
            options={[...(kind() === 'suspension' ? [] : [{ value: '', text: t('moderation.sanction.no_end') }]), ...DAYS.map((value) => ({ value: String(value), text: t('moderation.days', { count: value }) }))]} />
        </>
      ),
      run: async (reason) => {
        await api('POST', `/staff/members/${encodeURIComponent(member.handle)}/sanctions`, { kind: kind(), ...(days() ? { days: Number(days()) } : {}), reason })
        notice.say(t('moderation.sanction.applied'))
        await load.load()
      },
    })
  }
  const lift = (item: Sanction) =>
    dialog.show({
      title: t('moderation.sanction.lift_title'),
      confirm: t('moderation.sanction.lift'),
      reason: 'required',
      run: async (reason) => {
        await api('POST', `/staff/sanctions/${item.id}/lift`, { reason })
        notice.say(t('moderation.sanction.lifted'))
        await load.load()
      },
    })
  const setRole = (member: MemberDetails) => {
    const role = member.role === 'moderator' ? 'member' : 'moderator'
    dialog.show({
      title: t(`moderation.role.${role}_title`, { name: member.handle }),
      text: t(`moderation.role.${role}_text`),
      confirm: t('moderation.confirm'),
      danger: role === 'member',
      run: async () => {
        await api('PUT', `/staff/members/${encodeURIComponent(member.handle)}/role`, { role })
        notice.say(t('moderation.role.changed'))
        await load.load()
      },
    })
  }
  const runs = (item: Sanction) => !item.liftedAt && (!item.until || new Date(item.until) > new Date())
  return (
    <>
      <p><a class="kf-link" href={href('/staff/members')}>{t('moderation.members.back')}</a></p>
      {notice.view}
      <Loaded load={load}>
        {(member) => (
          <>
            <h2>{member.handle}</h2>
            <p class="kf-staff-meta"><MemberState member={member} /><a class="kf-link" href={href(`/u/${member.handle}`)}>{t('moderation.members.profile')}</a></p>
            <Show when={member.bio}><p>{member.bio}</p></Show>
            <dl class="kf-staff-facts">
              <div><dt>{t('moderation.members.joined')}</dt><dd><When at={member.joinedAt} /></dd></div>
              <div><dt>{t('moderation.members.seen')}</dt><dd><When at={member.lastSeenAt} /></dd></div>
              <div><dt>{t('moderation.members.trust')}</dt><dd>{t(`moderation.trust.${member.trustLevel}`)}</dd></div>
              <div><dt>{t('moderation.members.reputation')}</dt><dd>{number(member.reputation)}</dd></div>
              <div><dt>{t('moderation.members.topics')}</dt><dd>{number(member.topicCount)}</dd></div>
              <div><dt>{t('moderation.members.replies')}</dt><dd>{number(member.postCount)}</dd></div>
              <div><dt>{t('moderation.members.solutions')}</dt><dd>{number(member.solutionCount)}</dd></div>
              <div><dt>{t('moderation.members.approved')}</dt><dd>{number(member.history.approved)}</dd></div>
              <div><dt>{t('moderation.members.rejected')}</dt><dd>{number(member.history.rejected + member.history.removed)}</dd></div>
              <div><dt>{t('moderation.members.upheld')}</dt><dd>{number(member.history.upheldReports)}</dd></div>
            </dl>
            <Show when={member.imported}><p>{t('moderation.members.imported')}</p></Show>
            <div class="kf-staff-actions">
              <Show when={member.canSanction}><Button kind="danger--tertiary" onClick={() => sanction(member)}>{t('moderation.sanction.new')}</Button></Show>
              <Show when={member.canSetRole}><Button kind="tertiary" onClick={() => setRole(member)}>{t(member.role === 'moderator' ? 'moderation.role.remove' : 'moderation.role.name')}</Button></Show>
              <Button kind="ghost" href={href(`/staff/audit?type=member&id=${encodeURIComponent(member.handle)}`)}>{t('moderation.members.audit')}</Button>
            </div>
            <Show when={!member.canSanction && member.role === 'admin' && member.handle !== viewer.member?.handle}><p>{t('moderation.members.admin_note')}</p></Show>
            <h3>{t('moderation.sanction.list')}</h3>
            <Show when={member.sanctions.length} fallback={<p>{t('moderation.sanction.none')}</p>}>
              <ul class="kf-staff-rows">
                <For each={member.sanctions}>
                  {(item) => (
                    <li class="kf-staff-row">
                      <span class="kf-staff-meta">
                        <State tone={runs(item) ? 'bad' : 'neutral'}>{t(`moderation.sanction.${item.kind}`)}</State>
                        <Show when={runs(item)} fallback={<span>{item.liftedBy ? t('moderation.sanction.lifted_by', { name: item.liftedBy }) : t('moderation.sanction.over')}</span>}>
                          <Show when={item.until} fallback={<span>{t('moderation.sanction.no_end')}</span>}>{(until) => <span>{t('moderation.sanction.until')} <When at={until()} /></span>}</Show>
                        </Show>
                      </span>
                      <span>{item.reason}</span>
                      <span class="kf-staff-meta"><When at={item.createdAt} /><Show when={item.by}><span>{t('moderation.by', { name: item.by! })}</span></Show></span>
                      <Show when={runs(item) && member.canSanction}><Button kind="ghost" size="sm" onClick={() => lift(item)}>{t('moderation.sanction.lift')}</Button></Show>
                    </li>
                  )}
                </For>
              </ul>
            </Show>
            <h3>{t('moderation.members.last_posts')}</h3>
            <Show when={member.posts.length} fallback={<p>{t('moderation.members.no_post')}</p>}>
              <ul class="kf-staff-rows">
                <For each={member.posts}>
                  {(post) => (
                    <li class="kf-staff-row">
                      <a class="kf-link" href={postHref(post.topic.id, post.position)}>{post.topic.title}</a>
                      <span>{post.excerpt}</span>
                      <span class="kf-staff-meta"><When at={post.createdAt} /><Show when={post.state !== 'published'}><State tone="warning">{t(`moderation.post_state.${post.state}`)}</State></Show></span>
                    </li>
                  )}
                </For>
              </ul>
            </Show>
          </>
        )}
      </Loaded>
      {dialog.view}
    </>
  )
}
