-- Reports, review queue, sanctions, topic tools, administration, statistics and the import of the
-- previous forum. Every function checks who asks itself and writes the audit log; none returns an
-- e-mail address, an account id or an address hash. The rows are described in docs/STAFF-API.md.
--
-- Functions that write notifications return the members whose open tabs the server then wakes.
set lock_timeout = '2s';

create index if not exists members_handle_trgm_idx on forum.members using gin (handle extensions.gin_trgm_ops);
create index if not exists members_seen_idx on forum.members (last_seen_at desc, id desc);
create index if not exists members_staff_idx on forum.members (role) where role <> 'member';
create index if not exists topics_first_answer_idx on forum.topics (created_at) where state = 'published' and first_answer_at is not null;
create index if not exists sanctions_open_idx on forum.sanctions (member_id) where lifted_at is null;
create index if not exists reports_open_idx on forum.reports (post_id, id) where state = 'open';

-- Internal helpers: not granted ------------------------------------------------------------------

-- The staff member asking, or the reason why not. Admin work needs the administrator role.
create or replace function forum.staff_require(p_admin boolean default false) returns bigint
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me forum.members;
begin
  select * into v_me from forum.members m where m.id = forum.me();
  if v_me.id is null then raise exception 'sign_in_required' using errcode = 'FR401'; end if;
  if v_me.state <> 'active' or v_me.role = 'member' or (p_admin and v_me.role <> 'admin') then
    raise exception 'not_allowed' using errcode = 'FR403';
  end if;
  -- The role is there but not granted for this sign-in: the second step is missing.
  if not forum.is_staff() or (p_admin and not forum.is_admin()) then
    raise exception 'mfa_required' using errcode = 'FR403';
  end if;
  return v_me.id;
end $$;

create or replace function forum.staff_reason(p_reason text) returns text
language plpgsql immutable set search_path = '' as $$
begin
  if char_length(btrim(coalesce(p_reason, ''))) not between 3 and 1000 then
    raise exception 'reason_required' using errcode = 'FR400';
  end if;
  return btrim(p_reason);
end $$;

-- A member as the staff area shows them.
create or replace function forum.staff_author(p_member bigint) returns jsonb
language sql stable security definer set search_path = '' as $$
  select jsonb_build_object('handle', m.handle, 'avatarPath', m.avatar_path, 'role', m.role, 'trustLevel', m.trust_level,
    'reputation', m.reputation, 'state', m.state, 'shadowBanned', m.shadow_banned, 'imported', m.is_imported,
    'topicCount', m.topic_count, 'postCount', m.post_count, 'joinedAt', m.created_at, 'lastSeenAt', m.last_seen_at)
  from forum.members m where m.id = p_member
$$;

create or replace function forum.staff_post(p_post bigint) returns jsonb
language sql stable security definer set search_path = '' as $$
  select jsonb_build_object('id', p.id, 'position', p.position, 'state', p.state, 'bodyHtml', p.body_html, 'createdAt', p.created_at,
    'editedAt', p.edited_at,
    'topic', jsonb_build_object('id', t.id, 'slug', t.slug, 'title', t.title, 'kind', t.kind, 'state', t.state, 'language', t.language,
      'category', jsonb_build_object('slug', c.slug, 'name', c.name)))
  from forum.posts p join forum.topics t on t.id = p.topic_id join forum.categories c on c.id = t.category_id where p.id = p_post
$$;

-- A post, locked after its topic: the order of every function that writes both.
create or replace function forum.lock_post(p_post bigint) returns forum.posts
language plpgsql security definer set search_path = '' as $$
declare
  v_post forum.posts;
begin
  perform 1 from forum.topics t where t.id = (select p.topic_id from forum.posts p where p.id = p_post) for update;
  select * into v_post from forum.posts p where p.id = p_post for update;
  if v_post.id is null then raise exception 'not_found' using errcode = 'FR404'; end if;
  return v_post;
end $$;

-- Before a function that changes posts, then their topics: a category is locked before its members,
-- in the order of create_topic, so that two requests never wait for each other.
create or replace function forum.lock_categories(p_categories bigint[]) returns void
language plpgsql security definer set search_path = '' as $$
begin
  perform 1 from forum.categories c where c.id = any (p_categories) order by c.id for no key update;
end $$;

-- Never says who decided: the interface shows "the team".
create or replace function forum.staff_notify(p_member bigint, p_kind text, p_topic bigint, p_post bigint, p_data jsonb) returns void
language sql security definer set search_path = '' as $$
  insert into forum.notifications (member_id, kind, topic_id, post_id, data)
  select p_member, p_kind, p_topic, p_post, p_data where forum.wants_notification(p_member, p_kind)
$$;

-- A member the asking staff member may act on, locked. Nobody acts on themselves. A moderator acts
-- on members only. Administrators are managed in the KmerHosting dashboard.
create or replace function forum.staff_target(p_handle text) returns forum.members
language plpgsql security definer set search_path = '' as $$
declare
  v_member forum.members;
begin
  select * into v_member from forum.members m where lower(m.handle) = lower(p_handle) for update;
  if v_member.id is null then raise exception 'not_found' using errcode = 'FR404'; end if;
  if v_member.id = forum.me() or v_member.role = 'admin' or (v_member.role = 'moderator' and not forum.is_admin()) then
    raise exception 'not_allowed' using errcode = 'FR403';
  end if;
  return v_member;
end $$;

-- The member's state, from the sanctions that still run.
create or replace function forum.apply_sanctions(p_member bigint) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_state text;
  v_shadow boolean;
begin
  select case when bool_or(s.kind = 'ban') then 'banned' when bool_or(s.kind = 'suspension') then 'suspended' else 'active' end,
         coalesce(bool_or(s.kind = 'shadow_ban'), false)
  into v_state, v_shadow
  from forum.sanctions s where s.member_id = p_member and s.lifted_at is null and (s.until is null or s.until > now());
  update forum.members set state = v_state, shadow_banned = v_shadow
  where id = p_member and (state, shadow_banned) is distinct from (v_state, v_shadow);
  if v_state = 'banned' then
    delete from forum.sessions where member_id = p_member;
  end if;
end $$;

-- Closes the open reports of a post and tells each person who reported it. `p_actor` may be null.
create or replace function forum.close_reports(p_post bigint, p_state text, p_actor bigint) returns bigint[]
language sql security definer set search_path = '' as $$
  with closed as (
    update forum.reports r set state = p_state, handled_by = p_actor, handled_at = now()
    where r.post_id = p_post and r.state = 'open' returning r.reporter_id, r.reason
  ), told as (
    insert into forum.notifications (member_id, kind, topic_id, post_id, data)
    select c.reporter_id, 'report_handled', p.topic_id, p.id, jsonb_build_object('outcome', p_state, 'reason', c.reason)
    from closed c join forum.posts p on p.id = p_post where forum.wants_notification(c.reporter_id, 'report_handled') returning member_id
  )
  select coalesce(array_agg(member_id), '{}') from told
$$;

-- Reports ------------------------------------------------------------------------------------------

-- Any active member may report what they can read, except their own posts. Three open reports by
-- different members of trust level 1 or more hold the post until the staff decide.
create or replace function forum.report_post(p_post bigint, p_reason text, p_note text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me forum.members;
  v_post forum.posts := forum.lock_post(p_post);
  v_note text := btrim(coalesce(p_note, ''));
begin
  select * into v_me from forum.members m where m.id = forum.me();
  if v_me.id is null then raise exception 'sign_in_required' using errcode = 'FR401'; end if;
  if v_me.state <> 'active' then raise exception 'suspended' using errcode = 'FR403'; end if;
  if p_reason is null or p_reason not in ('spam', 'fraud', 'illegal', 'abuse', 'private_data', 'off_topic', 'other')
     or char_length(v_note) > 1000 or (p_reason = 'other' and char_length(v_note) < 3) then
    raise exception 'invalid' using errcode = 'FR400';
  end if;
  if v_post.state <> 'published' or not forum.can_see_post(v_post) then
    raise exception 'not_found' using errcode = 'FR404';
  end if;
  if v_post.author_id = v_me.id then raise exception 'own_content' using errcode = 'FR403'; end if;
  -- The staff already answered this person about this text: nothing new to look at.
  if exists (select 1 from forum.reports r where r.post_id = p_post and r.reporter_id = v_me.id and r.state <> 'open'
             and r.handled_at > coalesce(v_post.edited_at, '-infinity')) then
    return;
  end if;
  insert into forum.reports (reporter_id, post_id, reason, note) values (v_me.id, p_post, p_reason, v_note)
  on conflict (reporter_id, post_id) where state = 'open' do nothing;
  if (select count(distinct r.reporter_id) from forum.reports r join forum.members m on m.id = r.reporter_id
      where r.post_id = p_post and r.state = 'open' and m.trust_level >= 1 and m.state = 'active' and not m.shadow_banned) >= 3
     and not exists (select 1 from forum.members a where a.id = v_post.author_id and a.role <> 'member') then
    insert into forum.review_queue (post_id, reasons) values (p_post, '{reports}')
    on conflict (post_id) where state = 'open' do update
      set reasons = (select array_agg(distinct r order by r) from unnest(forum.review_queue.reasons || '{reports}') r);
    perform forum.set_post_state(p_post, 'held');
  end if;
end $$;

-- Closes every open report of a post. "resolved": the report was right; the post is removed when
-- p_remove is set. "dismissed": it was not; a post held only because of reports comes back.
create or replace function forum.staff_handle_reports(p_post bigint, p_state text, p_remove boolean, p_reason text) returns bigint[]
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_post forum.posts := forum.lock_post(p_post);
  v_reports integer;
  v_wake bigint[] := '{}';
  v_reason text := btrim(coalesce(p_reason, ''));
  v_state text;
begin
  if p_state is null or p_state not in ('resolved', 'dismissed') or char_length(v_reason) > 1000 or (p_state = 'dismissed' and p_remove) then
    raise exception 'invalid' using errcode = 'FR400';
  end if;
  select count(*) into v_reports from forum.reports r where r.post_id = p_post and r.state = 'open';
  if v_reports = 0 then raise exception 'conflict' using errcode = 'FR409'; end if;
  v_state := v_post.state;
  if p_state = 'resolved' and p_remove then
    v_reason := forum.staff_reason(p_reason);
    if v_post.state <> 'deleted' then
      perform forum.set_post_state(p_post, 'deleted');
      perform forum.staff_notify(v_post.author_id, 'post_rejected', v_post.topic_id, p_post, jsonb_build_object('reason', v_reason, 'removed', true));
      v_wake := v_wake || v_post.author_id;
    end if;
    update forum.review_queue set state = 'rejected', decided_by = v_me, decided_at = now() where post_id = p_post and state = 'open';
    v_state := 'deleted';
  elsif p_state = 'dismissed' and v_post.state = 'held'
    and exists (select 1 from forum.review_queue q where q.post_id = p_post and q.state = 'open' and q.reasons = '{reports}') then
    update forum.review_queue set state = 'approved', decided_by = v_me, decided_at = now() where post_id = p_post and state = 'open';
    perform forum.set_post_state(p_post, 'published');
    v_state := 'published';
  end if;
  -- Last: it may change the author's level, and the rows of members are locked after the categories.
  v_wake := v_wake || forum.close_reports(p_post, p_state, v_me);
  perform forum.staff_log(case p_state when 'resolved' then 'report.resolve' else 'report.dismiss' end, 'post', p_post::text, v_reason,
    jsonb_build_object('reports', v_reports, 'state', v_post.state), jsonb_build_object('state', v_state));
  return v_wake;
end $$;

-- Review queue -------------------------------------------------------------------------------------

-- Publishes a held post. The caller then runs forum.notify_post, which tells the followers.
create or replace function forum.staff_approve_post(p_post bigint) returns bigint[]
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_post forum.posts := forum.lock_post(p_post);
  v_wake bigint[];
begin
  if v_post.state <> 'held' then raise exception 'conflict' using errcode = 'FR409'; end if;
  if v_post.author_id = v_me then raise exception 'own_content' using errcode = 'FR403'; end if;
  update forum.review_queue set state = 'approved', decided_by = v_me, decided_at = now() where post_id = p_post and state = 'open';
  perform forum.set_post_state(p_post, 'published');
  v_wake := forum.close_reports(p_post, 'dismissed', v_me) || v_post.author_id;
  perform forum.staff_notify(v_post.author_id, 'post_approved', v_post.topic_id, p_post, '{}');
  perform forum.staff_log('post.approve', 'post', p_post::text, '', jsonb_build_object('state', 'held'), jsonb_build_object('state', 'published'));
  return v_wake;
end $$;

-- The author keeps the post, sees why, and may correct it: see posts_resubmitted below.
create or replace function forum.staff_reject_post(p_post bigint, p_reason text) returns bigint[]
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_reason text := forum.staff_reason(p_reason);
  v_post forum.posts := forum.lock_post(p_post);
  v_wake bigint[];
begin
  if v_post.author_id = v_me then raise exception 'own_content' using errcode = 'FR403'; end if;
  update forum.review_queue set state = 'rejected', decided_by = v_me, decided_at = now() where post_id = p_post and state = 'open';
  if not found or v_post.state <> 'held' then raise exception 'conflict' using errcode = 'FR409'; end if;
  v_wake := forum.close_reports(p_post, 'resolved', v_me) || v_post.author_id;
  perform forum.staff_notify(v_post.author_id, 'post_rejected', v_post.topic_id, p_post, jsonb_build_object('reason', v_reason));
  perform forum.staff_log('post.reject', 'post', p_post::text, v_reason, jsonb_build_object('state', 'held'), jsonb_build_object('state', 'held'));
  return v_wake;
end $$;

-- A rejected post its author corrects waits for a review again.
create or replace function forum.posts_resubmitted() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  insert into forum.review_queue (post_id, reasons)
  select q.post_id, q.reasons from forum.review_queue q where q.post_id = new.id and q.state = 'rejected' order by q.id desc limit 1
  on conflict (post_id) where state = 'open' do nothing;
  return null;
end $$;
create or replace trigger posts_resubmitted after update of body_md on forum.posts
  for each row when (new.state = 'held' and old.body_md is distinct from new.body_md) execute function forum.posts_resubmitted();

-- Sanctions ----------------------------------------------------------------------------------------

create or replace function forum.staff_sanction(p_handle text, p_kind text, p_until timestamptz, p_reason text) returns bigint[]
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_reason text := forum.staff_reason(p_reason);
  v_member forum.members := forum.staff_target(p_handle);
begin
  if p_kind is null or p_kind not in ('suspension', 'ban', 'shadow_ban') or (p_kind = 'suspension' and p_until is null)
     or p_until <= now() or p_until > now() + interval '2 years' then
    raise exception 'invalid' using errcode = 'FR400';
  end if;
  -- A new sanction of the same kind takes the place of the one that runs.
  update forum.sanctions set lifted_at = now(), lifted_by = v_me where member_id = v_member.id and kind = p_kind and lifted_at is null;
  insert into forum.sanctions (member_id, kind, reason, until, created_by) values (v_member.id, p_kind, v_reason, p_until, v_me);
  perform forum.apply_sanctions(v_member.id);
  perform forum.staff_log('member.' || p_kind, 'member', v_member.handle, v_reason,
    jsonb_build_object('state', v_member.state, 'shadowBanned', v_member.shadow_banned),
    (select jsonb_build_object('state', m.state, 'shadowBanned', m.shadow_banned, 'until', p_until) from forum.members m where m.id = v_member.id));
  -- A shadow ban is never announced.
  if p_kind = 'shadow_ban' then return '{}'; end if;
  perform forum.staff_notify(v_member.id, 'sanction', null, null, jsonb_build_object('kind', p_kind, 'reason', v_reason, 'until', p_until));
  return array[v_member.id];
end $$;

create or replace function forum.staff_lift_sanction(p_sanction bigint, p_reason text) returns bigint[]
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_reason text := forum.staff_reason(p_reason);
  v_sanction forum.sanctions;
  v_member forum.members;
begin
  select * into v_sanction from forum.sanctions s where s.id = p_sanction;
  if v_sanction.id is null then raise exception 'not_found' using errcode = 'FR404'; end if;
  v_member := forum.staff_target((select m.handle from forum.members m where m.id = v_sanction.member_id));
  update forum.sanctions set lifted_at = now(), lifted_by = v_me where id = p_sanction and lifted_at is null;
  if not found then raise exception 'conflict' using errcode = 'FR409'; end if;
  perform forum.apply_sanctions(v_member.id);
  perform forum.staff_log('member.lift', 'member', v_member.handle, v_reason,
    jsonb_build_object('kind', v_sanction.kind, 'state', v_member.state, 'shadowBanned', v_member.shadow_banned),
    (select jsonb_build_object('state', m.state, 'shadowBanned', m.shadow_banned) from forum.members m where m.id = v_member.id));
  if v_sanction.kind = 'shadow_ban' then return '{}'; end if;
  perform forum.staff_notify(v_member.id, 'sanction', null, null, jsonb_build_object('kind', 'lifted', 'reason', v_reason));
  return array[v_member.id];
end $$;

-- Ends the sanctions whose date has passed and says when the next one ends (null: none).
create or replace function forum.server_expire_sanctions() returns timestamptz
language plpgsql security definer set search_path = '' as $$
declare
  v_member bigint;
begin
  for v_member in
    with ended as (update forum.sanctions set lifted_at = until where lifted_at is null and until <= now() returning member_id)
    select distinct member_id from ended order by 1
  loop
    perform forum.apply_sanctions(v_member);
  end loop;
  return (select min(s.until) from forum.sanctions s where s.lifted_at is null and s.until is not null);
end $$;

-- Moderators are named here. Administrators are those of the KmerHosting dashboard.
create or replace function forum.staff_set_role(p_handle text, p_role text) returns bigint[]
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require(true);
  v_member forum.members := forum.staff_target(p_handle);
begin
  if p_role is null or p_role not in ('member', 'moderator') then raise exception 'invalid' using errcode = 'FR400'; end if;
  if v_member.role = p_role then return '{}'; end if;
  if p_role = 'moderator' and (v_member.state <> 'active' or v_member.shadow_banned or v_member.account_id is null) then
    raise exception 'conflict' using errcode = 'FR409';
  end if;
  update forum.members set role = p_role, trust_level = case p_role when 'moderator' then 4 else 1 end where id = v_member.id;
  perform forum.staff_log('member.role', 'member', v_member.handle, '', jsonb_build_object('role', v_member.role), jsonb_build_object('role', p_role));
  perform forum.staff_notify(v_member.id, 'staff', null, null, jsonb_build_object('role', p_role));
  return array[v_member.id];
end $$;

-- Topics -------------------------------------------------------------------------------------------

-- Null: unchanged.
create or replace function forum.staff_set_topic(p_topic bigint, p_pinned boolean, p_locked boolean, p_reason text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_topic forum.topics;
begin
  select * into v_topic from forum.topics t where t.id = p_topic for no key update;
  if v_topic.id is null then raise exception 'not_found' using errcode = 'FR404'; end if;
  if v_topic.state in ('deleted', 'merged') then raise exception 'conflict' using errcode = 'FR409'; end if;
  update forum.topics set is_pinned = coalesce(p_pinned, is_pinned), is_locked = coalesce(p_locked, is_locked), updated_at = now() where id = p_topic;
  if p_pinned <> v_topic.is_pinned then
    perform forum.staff_log(case when p_pinned then 'topic.pin' else 'topic.unpin' end, 'topic', p_topic::text, left(p_reason, 1000),
      jsonb_build_object('pinned', v_topic.is_pinned), jsonb_build_object('pinned', p_pinned));
  end if;
  if p_locked <> v_topic.is_locked then
    perform forum.staff_log(case when p_locked then 'topic.lock' else 'topic.unlock' end, 'topic', p_topic::text, left(p_reason, 1000),
      jsonb_build_object('locked', v_topic.is_locked), jsonb_build_object('locked', p_locked));
  end if;
end $$;

-- p_kind null: the topic keeps its type, which the category must accept.
create or replace function forum.staff_move_topic(p_topic bigint, p_category text, p_kind text, p_reason text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_topic forum.topics;
  v_category forum.categories;
  v_kind text;
begin
  select * into v_topic from forum.topics t where t.id = p_topic for update;
  select * into v_category from forum.categories c where c.slug = p_category;
  if v_topic.id is null or v_category.id is null then raise exception 'not_found' using errcode = 'FR404'; end if;
  if v_topic.state in ('deleted', 'merged') then raise exception 'conflict' using errcode = 'FR409'; end if;
  if v_category.is_archived then raise exception 'category_closed' using errcode = 'FR403'; end if;
  v_kind := coalesce(p_kind, v_topic.kind);
  if not v_kind = any (v_category.topic_kinds) then raise exception 'kind_not_allowed' using errcode = 'FR403'; end if;
  update forum.topics set category_id = v_category.id, kind = v_kind, updated_at = now(),
    idea_status = case when v_kind = 'idea' then coalesce(idea_status, 'open') end,
    -- Only a question has an accepted answer.
    solution_post_id = case when v_kind = 'question' then solution_post_id end
  where id = p_topic;
  perform forum.staff_log('topic.move', 'topic', p_topic::text, left(p_reason, 1000),
    jsonb_build_object('category', (select c.slug from forum.categories c where c.id = v_topic.category_id), 'kind', v_topic.kind),
    jsonb_build_object('category', p_category, 'kind', v_kind));
end $$;

-- The posts of p_from become the last replies of p_into, in their order. The old address leads there.
create or replace function forum.staff_merge_topics(p_from bigint, p_into bigint, p_reason text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_from forum.topics;
  v_into forum.topics;
  v_last integer;
  v_posts integer;
begin
  if p_from is null or p_from = p_into then raise exception 'invalid' using errcode = 'FR400'; end if;
  perform 1 from forum.topics t where t.id in (p_from, p_into) order by t.id for update;
  select * into v_from from forum.topics t where t.id = p_from;
  select * into v_into from forum.topics t where t.id = p_into;
  if v_from.id is null or v_into.id is null then raise exception 'not_found' using errcode = 'FR404'; end if;
  if v_from.state <> 'published' or v_into.state <> 'published' then raise exception 'conflict' using errcode = 'FR409'; end if;
  perform forum.lock_categories(array[v_from.category_id, v_into.category_id]);
  select max(p.position) into v_last from forum.posts p where p.topic_id = p_into;
  update forum.topics set first_post_id = null, solution_post_id = null where id = p_from;
  update forum.posts p set topic_id = p_into, position = v_last + n.number
  from (select x.id, row_number() over (order by x.position)::integer as number from forum.posts x where x.topic_id = p_from) n
  where p.id = n.id;
  get diagnostics v_posts = row_count;
  update forum.topics set state = 'merged', merged_into = p_into, is_pinned = false, updated_at = now() where id = p_from;
  -- A topic merged earlier into this one leads straight to the new place.
  update forum.topics set merged_into = p_into where merged_into = p_from;
  insert into forum.bookmarks (member_id, topic_id, created_at) select b.member_id, p_into, b.created_at from forum.bookmarks b where b.topic_id = p_from on conflict do nothing;
  delete from forum.bookmarks where topic_id = p_from;
  insert into forum.follows (member_id, target_type, target_id, created_at)
    select f.member_id, 'topic', p_into, f.created_at from forum.follows f where f.target_type = 'topic' and f.target_id = p_from on conflict do nothing;
  delete from forum.follows where target_type = 'topic' and target_id = p_from;
  update forum.notifications set topic_id = p_into where topic_id = p_from;
  delete from forum.embeddings where topic_id = p_from;
  update forum.topics set updated_at = now() where id = p_into;
  perform forum.staff_log('topic.merge', 'topic', p_from::text, left(p_reason, 1000),
    jsonb_build_object('title', v_from.title, 'posts', v_posts), jsonb_build_object('into', p_into, 'title', v_into.title, 'firstPosition', v_last + 1));
end $$;

-- The chosen replies leave for a new topic; the first one becomes its text and its author the
-- topic's. Positions of the replies that stay do not change.
create or replace function forum.staff_split_topic(
  p_topic bigint, p_positions integer[], p_title text, p_slug text, p_category text, p_kind text, p_reason text) returns bigint
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_topic forum.topics;
  v_category forum.categories;
  v_first forum.posts;
  v_new bigint;
  v_title text := btrim(coalesce(p_title, ''));
  v_positions integer[];
begin
  select array_agg(distinct x order by x) into v_positions from unnest(p_positions) x;
  if coalesce(cardinality(v_positions), 0) not between 1 and 200 or v_positions[1] < 2 or char_length(v_title) not between 5 and 160 then
    raise exception 'invalid' using errcode = 'FR400';
  end if;
  select * into v_topic from forum.topics t where t.id = p_topic for update;
  select * into v_category from forum.categories c where c.slug = p_category;
  if v_topic.id is null or v_category.id is null then raise exception 'not_found' using errcode = 'FR404'; end if;
  if v_topic.state <> 'published' then raise exception 'conflict' using errcode = 'FR409'; end if;
  if v_category.is_archived then raise exception 'category_closed' using errcode = 'FR403'; end if;
  if p_kind is null or not p_kind = any (v_category.topic_kinds) then raise exception 'kind_not_allowed' using errcode = 'FR403'; end if;
  -- Every position must exist, and what opens the new topic must be public.
  if (select count(*) from forum.posts p where p.topic_id = p_topic and p.position = any (v_positions)) <> cardinality(v_positions) then
    raise exception 'conflict' using errcode = 'FR409';
  end if;
  select * into v_first from forum.posts p where p.topic_id = p_topic and p.position = v_positions[1];
  if v_first.state <> 'published' then raise exception 'conflict' using errcode = 'FR409'; end if;
  perform forum.lock_categories(array[v_topic.category_id, v_category.id]);
  insert into forum.topics (category_id, author_id, kind, title, slug, language, idea_status, created_at)
  values (v_category.id, v_first.author_id, p_kind, v_title, coalesce(p_slug, ''), v_topic.language, case when p_kind = 'idea' then 'open' end, v_first.created_at)
  returning id into v_new;
  -- An accepted answer that leaves is no answer any more.
  update forum.topics t set solution_post_id = null
  where t.id = p_topic and exists (select 1 from forum.posts p where p.id = t.solution_post_id and p.position = any (v_positions));
  update forum.posts p set topic_id = v_new, position = n.number
  from (select x.id, row_number() over (order by x.position)::integer as number from forum.posts x where x.topic_id = p_topic and x.position = any (v_positions)) n
  where p.id = n.id;
  update forum.topics set first_post_id = v_first.id where id = v_new;
  -- "In reply to" stays inside one topic.
  update forum.posts p set reply_to_post_id = null from forum.posts o
  where o.id = p.reply_to_post_id and p.topic_id in (p_topic, v_new) and o.topic_id <> p.topic_id;
  update forum.notifications n set topic_id = v_new from forum.posts p where p.id = n.post_id and p.topic_id = v_new and n.topic_id = p_topic;
  update forum.topics set updated_at = now() where id = p_topic;
  perform forum.staff_log('topic.split', 'topic', p_topic::text, left(p_reason, 1000),
    jsonb_build_object('title', v_topic.title, 'positions', to_jsonb(v_positions)), jsonb_build_object('topic', v_new, 'title', v_title, 'category', p_category));
  return v_new;
end $$;

-- Administration -----------------------------------------------------------------------------------

create or replace function forum.category_json(p_category forum.categories) returns jsonb
language sql stable security definer set search_path = '' as $$
  select jsonb_build_object('id', p_category.id, 'slug', p_category.slug, 'name', p_category.name, 'description', p_category.description,
    'icon', p_category.icon, 'parent', (select c.slug from forum.categories c where c.id = p_category.parent_id), 'position', p_category.position,
    'topicKinds', to_jsonb(p_category.topic_kinds), 'postRole', p_category.post_role, 'docsUrl', p_category.docs_url,
    'prefersSupport', p_category.prefers_support, 'archived', p_category.is_archived, 'topicCount', p_category.topic_count, 'postCount', p_category.post_count)
$$;

-- p_id null: a new category. Two levels at most. The address of a category never changes.
create or replace function forum.staff_save_category(p_id bigint, p_slug text, p_name text, p_description text, p_icon text, p_parent text,
  p_kinds text[], p_post_role text, p_docs_url text, p_prefers_support boolean) returns jsonb
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require(true);
  v_old forum.categories;
  v_new forum.categories;
  v_parent forum.categories;
  v_kinds text[];
  v_docs text := nullif(btrim(coalesce(p_docs_url, '')), '');
begin
  select array_agg(distinct k order by k) into v_kinds from unnest(p_kinds) k;
  if char_length(btrim(coalesce(p_name, ''))) not between 2 and 60 or char_length(coalesce(p_description, '')) > 300
     or coalesce(p_icon, '') !~ '^[A-Za-z][A-Za-z0-9_]{1,39}$'
     or coalesce(cardinality(v_kinds), 0) = 0 or not v_kinds <@ '{question,discussion,tutorial,idea,announcement}'
     or coalesce(p_post_role, '') not in ('member', 'moderator', 'admin')
     or (v_docs is not null and (v_docs !~ '^https://([a-z0-9-]+\.)*kmerhosting\.com(/[^\s"<>]*)?$' or char_length(v_docs) > 300)) then
    raise exception 'invalid' using errcode = 'FR400';
  end if;
  if nullif(p_parent, '') is not null then
    select * into v_parent from forum.categories c where c.slug = p_parent;
    if v_parent.id is null then raise exception 'not_found' using errcode = 'FR404'; end if;
    if v_parent.parent_id is not null or v_parent.id = p_id or exists (select 1 from forum.categories c where c.parent_id = p_id) then
      raise exception 'invalid' using errcode = 'FR400';
    end if;
  end if;
  if p_id is null then
    if coalesce(p_slug, '') !~ '^[a-z0-9]+(-[a-z0-9]+)*$' or char_length(p_slug) > 50 then raise exception 'invalid' using errcode = 'FR400'; end if;
    if exists (select 1 from forum.categories c where c.slug = p_slug) then raise exception 'conflict' using errcode = 'FR409'; end if;
    insert into forum.categories (slug, name, description, icon, parent_id, topic_kinds, post_role, docs_url, prefers_support, position)
    values (p_slug, btrim(p_name), btrim(coalesce(p_description, '')), p_icon, v_parent.id, v_kinds, p_post_role, v_docs, coalesce(p_prefers_support, false),
      (select coalesce(max(c.position), 0) + 1 from forum.categories c))
    returning * into v_new;
    perform forum.staff_log('category.create', 'category', v_new.slug, '', null, forum.category_json(v_new));
  else
    select * into v_old from forum.categories c where c.id = p_id for update;
    if v_old.id is null then raise exception 'not_found' using errcode = 'FR404'; end if;
    update forum.categories set name = btrim(p_name), description = btrim(coalesce(p_description, '')), icon = p_icon, parent_id = v_parent.id,
      topic_kinds = v_kinds, post_role = p_post_role, docs_url = v_docs, prefers_support = coalesce(p_prefers_support, false)
    where id = p_id returning * into v_new;
    perform forum.staff_log('category.update', 'category', v_new.slug, '', forum.category_json(v_old), forum.category_json(v_new));
  end if;
  return forum.category_json(v_new);
end $$;

-- The order in which the categories are listed: every category, once.
create or replace function forum.staff_order_categories(p_slugs text[]) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require(true);
  v_before jsonb;
begin
  perform 1 from forum.categories c order by c.id for update;
  if (select count(distinct x) from unnest(p_slugs) x) <> cardinality(p_slugs)
     or (select count(*) from forum.categories c) <> cardinality(p_slugs)
     or exists (select 1 from forum.categories c where not c.slug = any (p_slugs)) then
    raise exception 'conflict' using errcode = 'FR409';
  end if;
  select jsonb_agg(c.slug order by c.position, c.id) into v_before from forum.categories c;
  update forum.categories c set position = o.number from unnest(p_slugs) with ordinality o(slug, number) where o.slug = c.slug and c.position <> o.number;
  perform forum.staff_log('category.order', 'category', 'all', '', v_before, to_jsonb(p_slugs));
end $$;

-- An archived category stays readable and takes no new topic.
create or replace function forum.staff_archive_category(p_id bigint, p_archived boolean) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require(true);
  v_old forum.categories;
begin
  select * into v_old from forum.categories c where c.id = p_id for update;
  if v_old.id is null then raise exception 'not_found' using errcode = 'FR404'; end if;
  if p_archived is null then raise exception 'invalid' using errcode = 'FR400'; end if;
  if v_old.is_archived = p_archived then return; end if;
  update forum.categories set is_archived = p_archived where id = p_id;
  perform forum.staff_log(case when p_archived then 'category.archive' else 'category.reopen' end, 'category', v_old.slug, '',
    jsonb_build_object('archived', v_old.is_archived), jsonb_build_object('archived', p_archived));
end $$;

create or replace function forum.staff_add_word_rule(p_pattern text, p_match text, p_action text) returns bigint
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_pattern text := lower(btrim(coalesce(p_pattern, '')));
  v_id bigint;
begin
  if char_length(v_pattern) not between 2 and 120 or coalesce(p_match, '') not in ('word', 'contains', 'domain') or coalesce(p_action, '') not in ('hold', 'block')
     or (p_match = 'domain' and v_pattern !~ '^([a-z0-9-]+\.)+[a-z0-9-]{2,}$') then
    raise exception 'invalid' using errcode = 'FR400';
  end if;
  if (select count(*) from forum.word_rules) >= 5000 then raise exception 'conflict' using errcode = 'FR409'; end if;
  insert into forum.word_rules (pattern, match, action, created_by) values (v_pattern, p_match, p_action, v_me)
  on conflict (pattern, match) do nothing returning id into v_id;
  if v_id is null then raise exception 'conflict' using errcode = 'FR409'; end if;
  perform forum.staff_log('word.add', 'word_rule', v_id::text, '', null, jsonb_build_object('pattern', v_pattern, 'match', p_match, 'action', p_action));
  return v_id;
end $$;

create or replace function forum.staff_remove_word_rule(p_id bigint) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_old forum.word_rules;
begin
  delete from forum.word_rules w where w.id = p_id returning * into v_old;
  if v_old.id is null then raise exception 'not_found' using errcode = 'FR404'; end if;
  perform forum.staff_log('word.remove', 'word_rule', p_id::text, '', jsonb_build_object('pattern', v_old.pattern, 'match', v_old.match, 'action', v_old.action), null);
end $$;

-- Renames a tag; when the new name is taken, its topics go to that tag.
create or replace function forum.staff_rename_tag(p_slug text, p_new text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_new text := lower(btrim(coalesce(p_new, '')));
  v_tag forum.tags;
  v_target forum.tags;
begin
  if v_new !~ '^[a-z0-9]+([.-][a-z0-9]+)*$' or char_length(v_new) > 30 or v_new = p_slug then raise exception 'invalid' using errcode = 'FR400'; end if;
  perform 1 from forum.tags g where g.slug in (p_slug, v_new) order by g.id for update;
  select * into v_tag from forum.tags g where g.slug = p_slug;
  select * into v_target from forum.tags g where g.slug = v_new;
  if v_tag.id is null then raise exception 'not_found' using errcode = 'FR404'; end if;
  if v_target.is_blocked then raise exception 'conflict' using errcode = 'FR409'; end if;
  if v_target.id is null then
    update forum.tags set slug = v_new where id = v_tag.id;
    perform forum.staff_log('tag.rename', 'tag', p_slug, '', jsonb_build_object('slug', p_slug), jsonb_build_object('slug', v_new));
  else
    insert into forum.topic_tags (topic_id, tag_id) select x.topic_id, v_target.id from forum.topic_tags x where x.tag_id = v_tag.id on conflict do nothing;
    delete from forum.topic_tags where tag_id = v_tag.id;
    delete from forum.tags where id = v_tag.id;
    perform forum.staff_log('tag.merge', 'tag', p_slug, '', jsonb_build_object('slug', p_slug, 'topics', v_tag.topic_count), jsonb_build_object('into', v_new));
  end if;
end $$;

-- A blocked tag leaves its topics and cannot be used again until it is allowed.
create or replace function forum.staff_block_tag(p_slug text, p_blocked boolean) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_tag forum.tags;
begin
  select * into v_tag from forum.tags g where g.slug = p_slug for update;
  if v_tag.id is null then raise exception 'not_found' using errcode = 'FR404'; end if;
  if p_blocked is null then raise exception 'invalid' using errcode = 'FR400'; end if;
  if v_tag.is_blocked = p_blocked then return; end if;
  update forum.tags set is_blocked = p_blocked where id = v_tag.id;
  if p_blocked then delete from forum.topic_tags where tag_id = v_tag.id; end if;
  perform forum.staff_log(case when p_blocked then 'tag.block' else 'tag.allow' end, 'tag', p_slug, '',
    jsonb_build_object('blocked', v_tag.is_blocked, 'topics', v_tag.topic_count), jsonb_build_object('blocked', p_blocked));
end $$;

-- A whole number between two bounds.
create or replace function forum.is_count(p_value jsonb, p_min integer, p_max integer) returns boolean
language sql immutable set search_path = '' as $$
  select case when jsonb_typeof(p_value) = 'number' then (p_value #>> '{}')::numeric between p_min and p_max and trunc((p_value #>> '{}')::numeric) = (p_value #>> '{}')::numeric else false end
$$;

-- Five whole numbers, one per trust level; null (no limit) only where p_open.
create or replace function forum.is_level_list(p_value jsonb, p_open boolean) returns boolean
language sql immutable set search_path = '' as $$
  select case when jsonb_typeof(p_value) = 'array' then jsonb_array_length(p_value) = 5
    and not exists (select 1 from jsonb_array_elements(p_value) x where not (forum.is_count(x, 0, 100000) or (p_open and x = 'null'))) else false end
$$;

-- One entry of "limits": {"minute": [5], "hour": [5], "day": [5], "ipHour": n, "ipDay": n}, each optional.
create or replace function forum.is_limit(p_value jsonb) returns boolean
language sql immutable set search_path = '' as $$
  select case when jsonb_typeof(p_value) = 'object' then not exists (select 1 from jsonb_each(p_value) f where not case
    when f.key in ('minute', 'hour', 'day') then forum.is_level_list(f.value, false)
    when f.key in ('ipHour', 'ipDay') then forum.is_count(f.value, 1, 1000000) else false end) else false end
$$;

-- What a setting accepts. Unknown keys and unknown fields are refused.
create or replace function forum.setting_is_valid(p_key text, p_value jsonb) returns boolean
language plpgsql stable security definer set search_path = '' as $$
begin
  if p_value is null or (p_key in ('trust', 'reputation', 'limits') and jsonb_typeof(p_value) <> 'object') then return false; end if;
  case p_key
    when 'registration_open', 'embeddings_enabled' then return jsonb_typeof(p_value) = 'boolean';
    when 'first_posts_to_review' then return forum.is_count(p_value, 0, 20);
    -- A higher number asks every member to accept the rules again; it never goes down.
    when 'rules_version' then return forum.is_count(p_value, coalesce((forum.setting('rules_version') #>> '{}')::integer, 1), 1000);
    when 'trust' then
      return p_value ?& '{1,2,3,report_days}' and p_value - '{1,2,3,report_days}'::text[] = '{}'
        and forum.is_count(p_value -> 'report_days', 0, 3650)
        and not exists (
          select 1 from jsonb_each(p_value - 'report_days') l where jsonb_typeof(l.value) <> 'object'
            or not case when jsonb_typeof(l.value) = 'object' then l.value ?& '{posts,days}'
              and l.value - '{posts,days,reputation,upheld_reports}'::text[] = '{}'
              and not exists (select 1 from jsonb_each(l.value) f where not forum.is_count(f.value, 0, 100000)) else false end);
    when 'reputation' then
      return p_value ?& '{vote_up,vote_down,reaction,solution,daily_cap}'
        and p_value - '{vote_up,vote_down,reaction,solution,daily_cap}'::text[] = '{}'
        and forum.is_count(p_value -> 'vote_up', 0, 100) and forum.is_count(p_value -> 'vote_down', -100, 0)
        and forum.is_count(p_value -> 'reaction', 0, 100) and forum.is_count(p_value -> 'solution', 0, 500)
        and forum.is_count(p_value -> 'daily_cap', 0, 10000);
    when 'limits' then
      return not exists (select 1 from jsonb_each(p_value) l where not case l.key
        when 'links' then forum.is_level_list(l.value, true) else l.key ~ '^[a-z_]{2,20}$' and forum.is_limit(l.value) end);
    else return false;
  end case;
end $$;

create or replace function forum.staff_save_setting(p_key text, p_value jsonb) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require(true);
  v_before jsonb := forum.setting(p_key);
begin
  if not coalesce(forum.setting_is_valid(p_key, p_value), false) then raise exception 'invalid' using errcode = 'FR400'; end if;
  if v_before = p_value then return; end if;
  insert into forum.settings (key, value, updated_by) values (p_key, p_value, v_me)
  on conflict (key) do update set value = excluded.value, updated_by = excluded.updated_by, updated_at = now();
  perform forum.staff_log('setting.change', 'setting', p_key, '', v_before, p_value);
end $$;

-- Addresses ----------------------------------------------------------------------------------------
-- Known as keyed hashes only, 30 days at most, so a ban lasts 30 days at most. A hash never leaves
-- the database: a ban is named by a digest of it.

-- The address a post was sent from: the author's use of a limit closest to it.
create or replace function forum.post_address(p_post bigint) returns bytea
language sql stable security definer set search_path = '' as $$
  select e.ip_hash from forum.posts p join forum.rate_events e on e.member_id = p.author_id
    and e.created_at between p.created_at - interval '10 minutes' and p.created_at + interval '10 minutes'
  where p.id = p_post and octet_length(e.ip_hash) > 0
  order by abs(extract(epoch from e.created_at - p.created_at)) limit 1
$$;

-- Many people can share an address (mobile networks), so the staff see how many before a ban.
create or replace function forum.staff_post_address(p_post bigint) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_hash bytea := forum.post_address(p_post);
begin
  return jsonb_build_object('known', v_hash is not null,
    'otherMembers', (select count(distinct e.member_id) from forum.rate_events e join forum.posts p on p.id = p_post
                     where e.ip_hash = v_hash and e.member_id <> p.author_id),
    'banned', exists (select 1 from forum.ip_bans b where b.ip_hash = v_hash and (b.until is null or b.until > now())));
end $$;

create or replace function forum.staff_ban_address(p_post bigint, p_days integer, p_reason text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_reason text := forum.staff_reason(p_reason);
  v_hash bytea := forum.post_address(p_post);
begin
  if p_days is null or p_days not between 1 and 30 then raise exception 'invalid' using errcode = 'FR400'; end if;
  if v_hash is null then raise exception 'address_unknown' using errcode = 'FR409'; end if;
  -- The staff never lock themselves out.
  if exists (select 1 from forum.rate_events e join forum.members m on m.id = e.member_id where e.ip_hash = v_hash and m.role <> 'member') then
    raise exception 'not_allowed' using errcode = 'FR403';
  end if;
  insert into forum.ip_bans (ip_hash, reason, until, created_by) values (v_hash, v_reason, now() + make_interval(days => p_days), v_me)
  on conflict (ip_hash) do update set reason = excluded.reason, until = excluded.until, created_by = excluded.created_by, created_at = now();
  perform forum.staff_log('address.ban', 'post', p_post::text, v_reason, null, jsonb_build_object('days', p_days));
end $$;

create or replace function forum.address_name(p_hash bytea) returns text
language sql immutable set search_path = '' as $$ select left(encode(sha256(p_hash), 'hex'), 16) $$;

create or replace function forum.staff_lift_address(p_name text, p_reason text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_reason text := forum.staff_reason(p_reason);
begin
  delete from forum.ip_bans b where forum.address_name(b.ip_hash) = p_name;
  if not found then raise exception 'not_found' using errcode = 'FR404'; end if;
  perform forum.staff_log('address.lift', 'address', p_name, v_reason, null, null);
end $$;

-- Reading ------------------------------------------------------------------------------------------

create or replace function forum.staff_overview() returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_today timestamptz := date_trunc('day', now() at time zone 'UTC') at time zone 'UTC';
begin
  return jsonb_build_object(
    'reviews', (select count(*) from forum.review_queue q where q.state = 'open'),
    'oldestReviewAt', (select q.created_at from forum.review_queue q where q.state = 'open' order by q.id limit 1),
    'reports', (select count(distinct r.post_id) from forum.reports r where r.state = 'open'),
    'topics', (select count(*) from forum.topics t where t.state = 'published' and t.created_at >= v_today - interval '6 days'),
    'topicsBefore', (select count(*) from forum.topics t where t.state = 'published' and t.created_at >= v_today - interval '13 days' and t.created_at < v_today - interval '6 days'),
    'unanswered', (select count(*) from forum.topics t where t.state = 'published' and t.kind = 'question' and t.solution_post_id is null and t.reply_count = 0),
    'medianFirstAnswerSeconds', (select percentile_cont(0.5) within group (order by extract(epoch from t.first_answer_at - t.created_at))::bigint
      from forum.topics t where t.state = 'published' and t.first_answer_at is not null and t.kind = 'question' and t.created_at >= v_today - interval '29 days'),
    'activeMembers', (select count(*) from forum.members m where m.last_seen_at >= v_today - interval '6 days'),
    'newMembers', (select count(*) from forum.members m where not m.is_imported and m.created_at >= v_today - interval '6 days'),
    -- Yesterday and before from the daily table, today as it is now.
    'days', (select jsonb_agg(jsonb_build_object('day', d.day, 'topics', d.topics, 'posts', d.posts, 'newMembers', d.new_members,
        'activeMembers', d.active_members, 'solved', d.solved) order by d.day)
      from (select g.day::date as day, coalesce(s.topics, 0) as topics, coalesce(s.posts, 0) as posts, coalesce(s.new_members, 0) as new_members,
              coalesce(s.active_members, 0) as active_members, coalesce(s.solved, 0) as solved
            from generate_series((v_today at time zone 'UTC')::date - 29, (v_today at time zone 'UTC')::date - 1, interval '1 day') g(day)
            left join forum.daily_stats s on s.day = g.day::date
            union all select (v_today at time zone 'UTC')::date, n.* from forum.count_day((v_today at time zone 'UTC')::date) n(topics, posts, new_members, active_members, solved)) d));
end $$;

-- Posts that wait, oldest first, 20 at a time. p_after: the id of the last one received.
create or replace function forum.staff_reviews(p_after bigint) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
begin
  return jsonb_build_object('total', (select count(*) from forum.review_queue q where q.state = 'open'), 'items', (
    select coalesce(jsonb_agg(jsonb_build_object('id', q.id, 'reasons', to_jsonb(q.reasons), 'createdAt', q.created_at,
      'post', forum.staff_post(q.post_id), 'author', forum.staff_author(p.author_id), 'history', forum.staff_history(p.author_id),
      'reports', (select coalesce(jsonb_agg(jsonb_build_object('reason', r.reason, 'note', r.note) order by r.id), '[]')
                  from (select * from forum.reports x where x.post_id = q.post_id and x.state = 'open' order by x.id limit 20) r)) order by q.id), '[]')
    from (select * from forum.review_queue o where o.state = 'open' and o.id > coalesce(p_after, 0) order by o.id limit 20) q
    join forum.posts p on p.id = q.post_id));
end $$;

-- What the staff decided about this person before.
create or replace function forum.staff_history(p_member bigint) returns jsonb
language sql stable security definer set search_path = '' as $$
  select jsonb_build_object(
    'approved', (select count(*) from forum.review_queue q join forum.posts p on p.id = q.post_id where p.author_id = p_member and q.state = 'approved'),
    'rejected', (select count(*) from forum.review_queue q join forum.posts p on p.id = q.post_id where p.author_id = p_member and q.state = 'rejected'),
    'removed', (select count(*) from forum.posts p where p.author_id = p_member and p.state = 'deleted' and p.deleted_by is distinct from p.author_id),
    'upheldReports', (select count(distinct r.post_id) from forum.reports r join forum.posts p on p.id = r.post_id where p.author_id = p_member and r.state = 'resolved'),
    'sanctions', (select count(*) from forum.sanctions s where s.member_id = p_member))
$$;

-- One line per reported post. Open: the oldest report first. Closed: the last one first.
create or replace function forum.staff_reports(p_state text, p_cursor bigint) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_open boolean := p_state = 'open';
begin
  if p_state is null or p_state not in ('open', 'resolved', 'dismissed') then raise exception 'invalid' using errcode = 'FR400'; end if;
  return (
    select jsonb_build_object('items', coalesce(jsonb_agg(jsonb_build_object('cursor', g.cursor, 'post', forum.staff_post(g.post_id),
      'author', forum.staff_author(p.author_id), 'history', forum.staff_history(p.author_id),
      'reports', (select jsonb_agg(jsonb_build_object('id', r.id, 'reason', r.reason, 'note', r.note, 'createdAt', r.created_at, 'handledAt', r.handled_at,
          'reporter', (select m.handle from forum.members m where m.id = r.reporter_id),
          'reporterTrust', (select m.trust_level from forum.members m where m.id = r.reporter_id),
          'handledBy', (select m.handle from forum.members m where m.id = r.handled_by)) order by r.id)
        from (select * from forum.reports x where x.post_id = g.post_id and x.state = p_state order by x.id desc limit 30) r))
      order by case when v_open then g.cursor else -g.cursor end), '[]'),
      'total', (select count(distinct r.post_id) from forum.reports r where r.state = p_state and v_open))
    from (
      select r.post_id, case when v_open then min(r.id) else max(r.id) end as cursor from forum.reports r where r.state = p_state
      group by r.post_id
      having p_cursor is null or (v_open and min(r.id) > p_cursor) or (not v_open and max(r.id) < p_cursor)
      order by case when v_open then min(r.id) else -max(r.id) end limit 20) g
    join forum.posts p on p.id = g.post_id);
end $$;

-- p_filter: all, staff, sanctioned, new. 30 a page.
create or replace function forum.staff_members(p_query text, p_filter text, p_page integer) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_query text := replace(replace(replace(left(btrim(coalesce(p_query, '')), 30), '\', '\\'), '%', '\%'), '_', '\_');
  v_page integer := least(greatest(coalesce(p_page, 1), 1), 200);
begin
  return (
    with found as (
      select m.* from forum.members m
      where (v_query = '' or m.handle ilike '%' || v_query || '%')
        and case coalesce(p_filter, 'all') when 'staff' then m.role <> 'member' when 'sanctioned' then m.state <> 'active' or m.shadow_banned
          when 'new' then m.created_at > now() - interval '7 days' else true end)
    select jsonb_build_object('total', (select count(*) from found), 'page', v_page, 'pages', greatest((select ceil(count(*) / 30.0) from found), 1),
      'items', coalesce(jsonb_agg(forum.staff_author(l.id) order by l.number), '[]'))
    from (select f.id, row_number() over (order by (lower(f.handle) = lower(v_query)) desc, f.last_seen_at desc, f.id desc) as number from found f
          order by number limit 30 offset (v_page - 1) * 30) l);
end $$;

create or replace function forum.staff_member(p_handle text) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_member forum.members;
begin
  select * into v_member from forum.members m where lower(m.handle) = lower(p_handle);
  if v_member.id is null then raise exception 'not_found' using errcode = 'FR404'; end if;
  return forum.staff_author(v_member.id) || jsonb_build_object('bio', v_member.bio, 'solutionCount', v_member.solution_count,
    'history', forum.staff_history(v_member.id),
    -- What the asking staff member may do here: the same rules as staff_target.
    'canSanction', v_member.id <> v_me and v_member.role <> 'admin' and (v_member.role = 'member' or forum.is_admin()),
    'canSetRole', v_member.id <> v_me and v_member.role <> 'admin' and v_member.account_id is not null and forum.is_admin(),
    'sanctions', (select coalesce(jsonb_agg(jsonb_build_object('id', s.id, 'kind', s.kind, 'reason', s.reason, 'until', s.until, 'createdAt', s.created_at,
        'liftedAt', s.lifted_at, 'by', (select m.handle from forum.members m where m.id = s.created_by),
        'liftedBy', (select m.handle from forum.members m where m.id = s.lifted_by)) order by s.id desc), '[]')
      from (select * from forum.sanctions x where x.member_id = v_member.id order by x.id desc limit 20) s),
    'posts', (select coalesce(jsonb_agg(jsonb_build_object('id', p.id, 'position', p.position, 'state', p.state, 'createdAt', p.created_at,
        'excerpt', left(regexp_replace(p.body_md, '\s+', ' ', 'g'), 200), 'topic', jsonb_build_object('id', t.id, 'slug', t.slug, 'title', t.title)) order by p.created_at desc), '[]')
      from (select * from forum.posts x where x.author_id = v_member.id order by x.created_at desc limit 10) p join forum.topics t on t.id = p.topic_id));
end $$;

-- A topic to merge into or to split: its title and the first words of its replies.
create or replace function forum.staff_topic(p_topic bigint) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_result jsonb;
begin
  select jsonb_build_object('id', t.id, 'slug', t.slug, 'title', t.title, 'kind', t.kind, 'state', t.state, 'language', t.language, 'replyCount', t.reply_count,
    'pinned', t.is_pinned, 'locked', t.is_locked, 'category', jsonb_build_object('slug', c.slug, 'name', c.name),
    'posts', (select coalesce(jsonb_agg(jsonb_build_object('id', p.id, 'position', p.position, 'state', p.state, 'createdAt', p.created_at,
        'author', m.handle, 'excerpt', left(regexp_replace(p.body_md, '\s+', ' ', 'g'), 160)) order by p.position), '[]')
      from (select * from forum.posts x where x.topic_id = t.id order by x.position limit 200) p join forum.members m on m.id = p.author_id))
  into v_result from forum.topics t join forum.categories c on c.id = t.category_id where t.id = p_topic;
  if v_result is null then raise exception 'not_found' using errcode = 'FR404'; end if;
  return v_result;
end $$;

create or replace function forum.staff_categories() returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
begin
  return (select coalesce(jsonb_agg(forum.category_json(c) order by c.position, c.id), '[]') from forum.categories c);
end $$;

create or replace function forum.staff_tags(p_query text, p_page integer) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_query text := replace(replace(replace(lower(left(btrim(coalesce(p_query, '')), 30)), '\', '\\'), '%', '\%'), '_', '\_');
  v_page integer := least(greatest(coalesce(p_page, 1), 1), 200);
begin
  return (
    with found as (select * from forum.tags g where v_query = '' or g.slug like '%' || v_query || '%')
    select jsonb_build_object('total', (select count(*) from found), 'page', v_page, 'pages', greatest((select ceil(count(*) / 50.0) from found), 1),
      'items', coalesce(jsonb_agg(jsonb_build_object('slug', l.slug, 'topicCount', l.topic_count, 'blocked', l.is_blocked) order by l.topic_count desc, l.slug), '[]'))
    from (select * from found order by topic_count desc, slug limit 50 offset (v_page - 1) * 50) l);
end $$;

-- 100 at a time, the last added first. p_before: the id of the last one received.
create or replace function forum.staff_word_rules(p_before bigint) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
begin
  return (select jsonb_build_object('total', (select count(*) from forum.word_rules), 'items', coalesce(jsonb_agg(jsonb_build_object('id', w.id, 'pattern', w.pattern, 'match', w.match,
      'action', w.action, 'createdAt', w.created_at, 'by', (select m.handle from forum.members m where m.id = w.created_by)) order by w.id desc), '[]'))
    from (select * from forum.word_rules x where p_before is null or x.id < p_before order by x.id desc limit 100) w);
end $$;

create or replace function forum.staff_addresses() returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
begin
  return (select coalesce(jsonb_agg(jsonb_build_object('name', forum.address_name(b.ip_hash), 'reason', b.reason, 'until', b.until, 'createdAt', b.created_at,
      'by', (select m.handle from forum.members m where m.id = b.created_by)) order by b.created_at desc), '[]')
    from (select * from forum.ip_bans x where x.until is null or x.until > now() order by x.created_at desc limit 200) b);
end $$;

create or replace function forum.staff_settings() returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require(true);
begin
  return (select jsonb_object_agg(k, forum.setting(k)) from unnest('{registration_open,embeddings_enabled,first_posts_to_review,rules_version,trust,reputation,limits}'::text[]) k);
end $$;

-- 50 lines at a time, the last first. p_before: the id of the last one received.
create or replace function forum.staff_audit(p_before bigint, p_actor text, p_target_type text, p_target_id text) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me bigint := forum.staff_require();
  v_actor bigint;
begin
  if nullif(p_actor, '') is not null then
    select m.id into v_actor from forum.members m where lower(m.handle) = lower(p_actor);
    if v_actor is null then return '[]'; end if;
  end if;
  return (select coalesce(jsonb_agg(jsonb_build_object('id', l.id, 'action', l.action, 'targetType', l.target_type, 'targetId', l.target_id, 'reason', l.reason,
      'before', l.before, 'after', l.after, 'createdAt', l.created_at, 'actor', (select m.handle from forum.members m where m.id = l.actor_id),
      -- Where a post is, so that the line can link to it.
      'post', case when l.target_type = 'post' and l.target_id ~ '^[0-9]{1,18}$' then (select jsonb_build_object('topicId', p.topic_id, 'position', p.position) from forum.posts p where p.id = l.target_id::bigint) end)
      order by l.id desc), '[]')
    from (select * from forum.staff_audit_log x where (p_before is null or x.id < p_before) and (v_actor is null or x.actor_id = v_actor)
      and (nullif(p_target_type, '') is null or x.target_type = p_target_type) and (nullif(p_target_id, '') is null or x.target_id = p_target_id) order by x.id desc limit 50) l);
end $$;

-- The server's daily work --------------------------------------------------------------------------

-- Active: wrote, voted, reacted or signed in that day (UTC), as far as the tables still say.
create or replace function forum.count_day(p_day date) returns table (topics integer, posts integer, new_members integer, active_members integer, solved integer)
language sql stable security definer set search_path = '' as $$
  with bounds as (select p_day::timestamp at time zone 'UTC' as a, (p_day + 1)::timestamp at time zone 'UTC' as b)
  select
    (select count(*)::integer from forum.topics t, bounds where t.state = 'published' and t.created_at >= a and t.created_at < b),
    (select count(*)::integer from forum.posts p, bounds where p.state = 'published' and p.position > 1 and p.created_at >= a and p.created_at < b),
    (select count(*)::integer from forum.members m, bounds where not m.is_imported and m.created_at >= a and m.created_at < b),
    (select count(*)::integer from (
      select p.author_id from forum.posts p, bounds where p.created_at >= a and p.created_at < b
      union select v.member_id from forum.votes v, bounds where v.created_at >= a and v.created_at < b
      union select r.member_id from forum.reactions r, bounds where r.created_at >= a and r.created_at < b
      union select s.member_id from forum.sessions s, bounds where s.member_id is not null and s.created_at < b and s.last_seen_at >= a
      union select m.id from forum.members m, bounds where m.last_seen_at >= a and m.last_seen_at < b) active),
    (select count(*)::integer from forum.topics t, bounds where t.state = 'published' and t.solved_at >= a and t.solved_at < b)
$$;
create index if not exists posts_created_idx on forum.posts (created_at);
create index if not exists topics_solved_idx on forum.topics (solved_at) where solved_at is not null;

-- Writes the numbers of the last finished days and removes what is no longer needed. A day already
-- written keeps its numbers: later days know less about who was active.
create or replace function forum.server_close_day() returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_today date := (now() at time zone 'UTC')::date;
begin
  insert into forum.daily_stats (day, topics, posts, new_members, active_members, solved, median_first_answer_seconds)
  select d.day, n.topics, n.posts, n.new_members, n.active_members, n.solved,
    (select percentile_cont(0.5) within group (order by extract(epoch from t.first_answer_at - t.created_at))::integer from forum.topics t
     where t.state = 'published' and t.first_answer_at is not null and t.created_at >= d.day::timestamp at time zone 'UTC' and t.created_at < (d.day + 1)::timestamp at time zone 'UTC')
  from (select v_today - i as day from generate_series(1, 7) i) d cross join lateral forum.count_day(d.day) n
  where not exists (select 1 from forum.daily_stats s where s.day = d.day)
  on conflict (day) do nothing;
  delete from forum.rate_events where created_at < now() - interval '30 days';
  delete from forum.ip_bans where until <= now();
  delete from forum.drafts where updated_at < now() - interval '90 days';
  delete from forum.notifications where created_at < now() - interval '180 days';
end $$;
create index if not exists notifications_created_idx on forum.notifications (created_at);
create index if not exists drafts_updated_idx on forum.drafts (updated_at);

-- Search by meaning --------------------------------------------------------------------------------

-- Topics whose embedding is missing or older than their text: the text to read, in number order.
create or replace function forum.server_embedding_texts(p_model text, p_after bigint, p_topic bigint, p_limit integer)
returns table (topic_id bigint, title text, body text)
language sql stable security definer set search_path = '' as $$
  select t.id, t.title, left(p.body_md, 4000)
  from forum.topics t join forum.posts p on p.id = t.first_post_id left join forum.embeddings e on e.topic_id = t.id
  where t.state = 'published' and t.id > p_after and (p_topic is null or t.id = p_topic)
    and (e.topic_id is null or e.model <> p_model or e.updated_at < greatest(t.updated_at, coalesce(p.edited_at, p.created_at)))
  order by t.id limit least(greatest(p_limit, 1), 100)
$$;

-- p_embedding null: the text did not change, only the row's date does. False: it did change.
create or replace function forum.server_save_embedding(p_topic bigint, p_model text, p_hash bytea, p_embedding real[]) returns boolean
language plpgsql security definer set search_path = '' as $$
begin
  if p_embedding is null then
    update forum.embeddings set updated_at = now() where topic_id = p_topic and model = p_model and content_hash = p_hash;
    return found;
  end if;
  insert into forum.embeddings (topic_id, model, content_hash, embedding)
  select t.id, p_model, p_hash, p_embedding::extensions.vector(384) from forum.topics t where t.id = p_topic and t.state = 'published'
  on conflict (topic_id) do update set model = excluded.model, content_hash = excluded.content_hash, embedding = excluded.embedding, updated_at = now();
  return found;
end $$;

-- Import of the previous forum ---------------------------------------------------------------------
-- Open only while the setting "import_open" is true (docs/STAFF-API.md): the owner's agent sets it
-- in SQL before the import, and server_import_finish removes it.

create or replace function forum.import_require() returns void
language plpgsql stable security definer set search_path = '' as $$
begin
  if coalesce(forum.setting('import_open'), 'false') <> 'true' then raise exception 'not_allowed' using errcode = 'FR403'; end if;
end $$;

-- The member behind an author of the previous forum. An account is matched only by an address it
-- has verified; the address is not kept. Without a match, the author becomes a member without account.
create or replace function forum.server_import_author(p_name text, p_email text, p_created timestamptz) returns bigint
language plpgsql security definer set search_path = '' as $$
declare
  v_account uuid;
  v_state record;
  v_member bigint;
  v_base text;
  v_handle text;
begin
  perform forum.import_require();
  if nullif(btrim(p_email), '') is not null then
    select u.id into v_account from public.dashboard_users u where lower(u.email) = lower(btrim(p_email)) order by u.created_at limit 1;
  end if;
  select * into v_state from forum.server_account_state(v_account);
  if not coalesce(v_state.email_verified and v_state.active, false) then v_account := null; end if;
  v_base := regexp_replace(regexp_replace(extensions.unaccent(coalesce(p_name, '')), '[^A-Za-z0-9_-]+', '-', 'g'), '^[^A-Za-z0-9]+|[^A-Za-z0-9]+$', '', 'g');
  v_base := regexp_replace(left(v_base, 24), '[^A-Za-z0-9]+$', '');
  if char_length(v_base) < 3 then v_base := rtrim('member-' || v_base, '-'); end if;
  -- A name of the team stays with the team.
  if forum.handle_is_reserved(v_base) and (v_account is null or not v_state.is_admin) then v_base := 'former-member'; end if;
  if v_account is not null then
    select m.id into v_member from forum.members m where m.account_id = v_account;
  else
    -- The same name imported before: the import can run again.
    select m.id into v_member from forum.members m where m.is_imported and m.account_id is null and m.created_at = p_created
      and (lower(m.handle) = lower(v_base) or lower(m.handle) like replace(lower(v_base), '_', '\_') || '-%');
  end if;
  if v_member is not null then return v_member; end if;
  v_handle := v_base;
  for v_number in 2..1000 loop
    exit when not exists (select 1 from forum.members m where lower(m.handle) = lower(v_handle));
    v_handle := v_base || '-' || v_number;
  end loop;
  insert into forum.members (account_id, handle, role, is_imported, language, created_at, last_seen_at)
  values (v_account, v_handle, case when v_account is not null and v_state.is_admin then 'admin' else 'member' end, true,
    case when v_account is not null then v_state.language else 'fr' end, p_created, p_created) returning id into v_member;
  return v_member;
end $$;

-- False: the topic is already there. Another topic with this number stops the import.
create or replace function forum.server_import_topic(p_id bigint, p_category text, p_kind text, p_author bigint, p_title text, p_slug text, p_language text,
  p_body_md text, p_body_html text, p_pinned boolean, p_locked boolean, p_views integer, p_created timestamptz, p_updated timestamptz) returns boolean
language plpgsql security definer set search_path = '' as $$
declare
  v_category bigint;
  v_post bigint;
  v_old timestamptz;
begin
  perform forum.import_require();
  select t.created_at into v_old from forum.topics t where t.id = p_id;
  if found then
    if v_old <> p_created then raise exception 'conflict' using errcode = 'FR409'; end if;
    return false;
  end if;
  select c.id into v_category from forum.categories c where c.slug = p_category;
  if v_category is null then raise exception 'not_found' using errcode = 'FR404'; end if;
  insert into forum.topics (id, category_id, author_id, kind, title, slug, language, is_pinned, is_locked, view_count, created_at, updated_at, last_activity_at)
  values (p_id, v_category, p_author, p_kind, p_title, p_slug, p_language, p_pinned, p_locked, p_views, p_created, p_updated, p_created);
  insert into forum.posts (topic_id, author_id, position, body_md, body_html, created_at) values (p_id, p_author, 1, p_body_md, p_body_html, p_created) returning id into v_post;
  update forum.topics set first_post_id = v_post where id = p_id;
  return true;
end $$;

create or replace function forum.server_import_reply(p_topic bigint, p_position integer, p_author bigint, p_body_md text, p_body_html text,
  p_created timestamptz, p_edited timestamptz, p_deleted boolean) returns boolean
language plpgsql security definer set search_path = '' as $$
begin
  perform forum.import_require();
  insert into forum.posts (topic_id, author_id, position, body_md, body_html, created_at, edited_at, edit_count, state, deleted_at)
  values (p_topic, p_author, p_position, p_body_md, p_body_html, p_created, p_edited, case when p_edited is null then 0 else 1 end,
    case when p_deleted then 'deleted' else 'published' end, case when p_deleted then p_created end)
  on conflict (topic_id, position) do nothing;
  return found;
end $$;

-- New topics take the numbers after the last imported one. The import is then closed.
create or replace function forum.server_import_finish() returns bigint
language plpgsql security definer set search_path = '' as $$
declare
  v_last bigint;
begin
  perform forum.import_require();
  select coalesce(max(t.id), 0) into v_last from forum.topics t;
  perform setval(pg_get_serial_sequence('forum.topics', 'id'), greatest(v_last, (select s.last_value from forum.topics_id_seq s)));
  delete from forum.settings where key = 'import_open';
  return v_last;
end $$;

-- Rights -------------------------------------------------------------------------------------------

do $$
declare
  f regprocedure;
begin
  -- Every function of this file is closed to everyone first.
  for f in select p.oid::regprocedure from pg_proc p where p.pronamespace = 'forum'::regnamespace and p.proname = any (
    '{staff_require,staff_reason,staff_author,staff_post,lock_post,lock_categories,staff_notify,staff_target,staff_history,apply_sanctions,close_reports,posts_resubmitted,category_json,
      is_count,is_level_list,is_limit,setting_is_valid,post_address,address_name,count_day,import_require}'::text[]) loop
    execute format('revoke all on function %s from public, forum_app', f);
  end loop;
  for f in select p.oid::regprocedure from pg_proc p where p.pronamespace = 'forum'::regnamespace and p.proname = any (
    '{report_post,staff_handle_reports,staff_approve_post,staff_reject_post,staff_sanction,staff_lift_sanction,staff_set_role,staff_set_topic,staff_move_topic,
      staff_merge_topics,staff_split_topic,staff_save_category,staff_order_categories,staff_archive_category,staff_add_word_rule,staff_remove_word_rule,staff_rename_tag,
      staff_block_tag,staff_save_setting,staff_post_address,staff_ban_address,staff_lift_address,staff_overview,staff_reviews,staff_reports,staff_members,staff_member,
      staff_topic,staff_categories,staff_tags,staff_word_rules,staff_addresses,staff_settings,staff_audit,
      server_expire_sanctions,server_close_day,server_embedding_texts,server_save_embedding,
      server_import_author,server_import_topic,server_import_reply,server_import_finish,
      search_query,text_config,search_words}'::text[]) loop
    execute format('revoke all on function %s from public', f);
    execute format('grant execute on function %s to forum_app', f);
  end loop;
end $$;
