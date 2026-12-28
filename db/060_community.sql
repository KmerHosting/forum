-- Votes, reactions, accepted answers, follows, bookmarks, the idea board, notifications and badges.
-- Functions that notify return the members whose open tabs the server wakes after the commit.
set lock_timeout = '2s';

-- A post tells a member once, whatever the number of reasons.
create unique index if not exists notifications_post_once_key on forum.notifications (member_id, post_id)
  where kind in ('reply', 'quote', 'mention', 'new_topic');
create index if not exists notifications_created_idx on forum.notifications (created_at);
create index if not exists posts_well_liked_idx on forum.posts (author_id) where score >= 10;

-- Staff ------------------------------------------------------------------------------------------

create or replace function forum.staff_log(p_action text, p_target_type text, p_target_id text, p_reason text, p_before jsonb, p_after jsonb)
returns void
language plpgsql security definer set search_path = '' as $$
begin
  if not forum.is_staff() then
    raise exception 'not_allowed' using errcode = 'FR403';
  end if;
  insert into forum.staff_audit_log (actor_id, action, target_type, target_id, reason, before, after)
  values (forum.me(), left(p_action, 60), left(p_target_type, 30), left(p_target_id, 200), left(coalesce(p_reason, ''), 1000), p_before, p_after);
end $$;

-- Notifications ----------------------------------------------------------------------------------

-- A member who has an account, is not banned and did not turn this kind off. What the staff decides
-- about a member always reaches them.
create or replace function forum.wants_notification(p_member bigint, p_kind text) returns boolean
language sql stable security definer set search_path = '' as $$
  select exists (select 1 from forum.members m where m.id = p_member and m.account_id is not null and m.state <> 'banned')
    and (p_kind in ('post_rejected', 'sanction', 'staff')
         or not exists (select 1 from forum.member_preferences f where f.member_id = p_member and p_kind = any (f.muted_kinds)))
$$;

-- One notification. False when it was not written: turned off, for oneself, or from a shadow banned
-- member. Not idempotent: the caller knows whether it already told.
create or replace function forum.notify(p_member bigint, p_kind text, p_actor bigint, p_topic bigint, p_post bigint, p_data jsonb default '{}')
returns boolean
language plpgsql security definer set search_path = '' as $$
begin
  if p_member is null or p_member = p_actor or forum.is_shadow_banned(p_actor) or not forum.wants_notification(p_member, p_kind) then
    return false;
  end if;
  insert into forum.notifications (member_id, kind, actor_id, topic_id, post_id, data)
  values (p_member, p_kind, p_actor, p_topic, p_post, coalesce(p_data, '{}')) on conflict do nothing;
  return found;
end $$;

-- Votes and reactions: one line per post, which counts up until it is read, and for votes at most a
-- new line a day.
create or replace function forum.notify_appreciation(p_member bigint, p_kind text, p_actor bigint, p_topic bigint, p_post bigint, p_count integer)
returns boolean
language plpgsql security definer set search_path = '' as $$
begin
  if forum.is_shadow_banned(forum.me()) or p_member = forum.me() then return false; end if;
  update forum.notifications n set data = jsonb_build_object('count', p_count), actor_id = p_actor
  where n.member_id = p_member and n.post_id = p_post and n.kind = p_kind and n.read_at is null;
  if found or exists (
    select 1 from forum.notifications n where n.member_id = p_member and n.post_id = p_post and n.kind = p_kind
      and (n.actor_id = p_actor or n.created_at > now() - interval '1 day')) then
    return false;
  end if;
  return forum.notify(p_member, p_kind, p_actor, p_topic, p_post, jsonb_build_object('count', p_count));
end $$;

-- Badges -----------------------------------------------------------------------------------------

-- Gives the badges a member has earned and does not have yet; a badge is never taken back. Returns
-- the new ones.
create or replace function forum.award_badges(p_member bigint) returns text[]
language plpgsql security definer set search_path = '' as $$
declare
  v_new text[];
begin
  with earned(slug) as (
    select e.slug from forum.members m cross join lateral (values
      ('first-topic', m.topic_count >= 1),
      ('first-reply', m.post_count >= 1),
      ('first-solution', m.solution_count >= 1),
      ('problem-solver', m.solution_count >= 10),
      ('expert', m.solution_count >= 50),
      ('trusted', m.trust_level = 3),
      ('one-year', m.created_at < now() - interval '1 year' and m.topic_count + m.post_count >= 10),
      ('well-liked', exists (select 1 from forum.posts p where p.author_id = m.id and p.score >= 10 and p.state = 'published')),
      ('guide-writer', exists (select 1 from forum.topics t where t.author_id = m.id and t.kind = 'tutorial' and t.state = 'published' and t.score >= 5)),
      ('bright-idea', exists (select 1 from forum.topics t where t.author_id = m.id and t.kind = 'idea' and t.state = 'published' and t.idea_status = 'done'))
    ) e(slug, earned) where m.id = p_member and e.earned
  ), given as (
    insert into forum.member_badges (member_id, badge_slug)
    select p_member, b.slug from forum.badges b join earned e on e.slug = b.slug on conflict do nothing returning badge_slug
  )
  select coalesce(array_agg(g.badge_slug), '{}') into v_new from given g;
  perform forum.notify(p_member, 'badge', null, null, null, jsonb_build_object('slug', s)) from unnest(v_new) s;
  return v_new;
end $$;

-- Adds a member to those to wake when they have just earned a badge.
create or replace function forum.wake_with_badges(p_wake bigint[], p_member bigint) returns bigint[]
language sql security definer set search_path = '' as $$
  select case when cardinality(forum.award_badges(p_member)) > 0 then array_append(p_wake, p_member) else p_wake end
$$;

-- A public post --------------------------------------------------------------------------------

-- Tells those a new post concerns, each once and for the closest reason they did not turn off:
-- mentioned, quoted, following the topic (its author follows it from the start), or following the
-- category or the author of a new topic. Nothing for a post that is not public. Calling it again
-- after an edit tells only the members newly mentioned.
create or replace function forum.notify_post(p_post bigint) returns bigint[]
language plpgsql security definer set search_path = '' as $$
declare
  v_post forum.posts;
  v_topic forum.topics;
  v_wake bigint[];
begin
  select * into v_post from forum.posts p where p.id = p_post;
  select * into v_topic from forum.topics t where t.id = v_post.topic_id;
  if v_post.author_id is distinct from forum.me() and not forum.is_staff() then
    raise exception 'not_allowed' using errcode = 'FR403';
  end if;
  if v_post.state is distinct from 'published' or v_topic.state <> 'published'
     or forum.is_shadow_banned(v_post.author_id) or forum.is_shadow_banned(v_topic.author_id) then
    return '{}';
  end if;
  with reasons(member_id, kind, rank) as (
    select x.member_id, 'mention', 1 from forum.mentions x where x.post_id = p_post
    union all select q.author_id, 'quote', 2 from forum.posts q where q.id = v_post.reply_to_post_id and q.state = 'published'
    union all select f.member_id, 'reply', 3 from forum.follows f
      where v_post.position > 1 and f.target_type = 'topic' and f.target_id = v_topic.id and f.created_at <= v_post.created_at
    union all select f.member_id, 'new_topic', 4 from forum.follows f
      where v_post.position = 1 and f.target_type = 'category' and f.created_at <= v_post.created_at
        and f.target_id in (select unnest(array[c.id, c.parent_id]) from forum.categories c where c.id = v_topic.category_id)
    union all select f.member_id, 'new_topic', 4 from forum.follows f
      where v_post.position = 1 and f.target_type = 'member' and f.target_id = v_post.author_id and f.created_at <= v_post.created_at
  ), chosen as (
    select distinct on (r.member_id) r.member_id, r.kind from reasons r
    where r.member_id <> v_post.author_id and forum.wants_notification(r.member_id, r.kind) order by r.member_id, r.rank
  ), written as (
    insert into forum.notifications (member_id, kind, actor_id, topic_id, post_id)
    select c.member_id, c.kind, v_post.author_id, v_topic.id, p_post from chosen c on conflict do nothing returning member_id
  )
  select coalesce(array_agg(w.member_id), '{}') into v_wake from written w;
  return forum.wake_with_badges(v_wake, v_post.author_id);
end $$;

create or replace function forum.topics_follow() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  insert into forum.follows (member_id, target_type, target_id) values (new.author_id, 'topic', new.id) on conflict do nothing;
  return null;
end $$;
create or replace trigger topics_follow after insert on forum.topics for each row execute function forum.topics_follow();

-- Votes and reactions ----------------------------------------------------------------------------

-- The public post a member may react to. Its topic is locked first, then the post, as everywhere.
create or replace function forum.post_to_judge(p_post bigint, p_member bigint) returns forum.posts
language plpgsql security definer set search_path = '' as $$
declare
  v_post forum.posts;
begin
  perform 1 from forum.topics t where t.id = (select p.topic_id from forum.posts p where p.id = p_post) for no key update;
  select p.* into v_post from forum.posts p join forum.topics t on t.id = p.topic_id
  where p.id = p_post and p.state = 'published' and t.state = 'published' and forum.can_see_topic(t) and forum.can_see_post(p) for no key update of p;
  if not found then
    raise exception 'not_found' using errcode = 'FR404';
  end if;
  if v_post.author_id = p_member then
    raise exception 'own_content' using errcode = 'FR403';
  end if;
  return v_post;
end $$;

-- 1, -1, or 0 to take the vote back. A vote down needs trust level 1.
create or replace function forum.set_vote(p_post bigint, p_value integer)
returns table (score integer, my_vote integer, wake bigint[])
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.writer_id();
  v_post forum.posts;
  v_wake bigint[] := '{}';
  v_score integer;
begin
  if p_value is null or p_value not in (-1, 0, 1) then
    raise exception 'invalid' using errcode = 'FR400';
  end if;
  v_post := forum.post_to_judge(p_post, v_me);
  if p_value = -1 and (select m.trust_level from forum.members m where m.id = v_me) < 1 then
    raise exception 'trust_too_low' using errcode = 'FR403';
  end if;
  if p_value = 0 then
    delete from forum.votes v where v.member_id = v_me and v.post_id = p_post;
  else
    insert into forum.votes as v (member_id, post_id, value) values (v_me, p_post, p_value)
    on conflict (member_id, post_id) do update set value = excluded.value, created_at = now() where v.value <> excluded.value;
  end if;
  select p.score into v_score from forum.posts p where p.id = p_post;
  if p_value = 1 and v_score > v_post.score then
    -- The author learns the score, not who voted.
    if forum.notify_appreciation(v_post.author_id, 'vote', null, v_post.topic_id, p_post, v_score) then
      v_wake := array[v_post.author_id];
    end if;
    v_wake := forum.wake_with_badges(v_wake, v_post.author_id);
  end if;
  return query select v_score, p_value, v_wake;
end $$;

create or replace function forum.set_reaction(p_post bigint, p_kind text, p_on boolean) returns bigint[]
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.writer_id();
  v_post forum.posts;
begin
  if p_kind is null or p_kind not in ('like', 'helpful', 'thanks', 'insightful') or p_on is null then
    raise exception 'invalid' using errcode = 'FR400';
  end if;
  v_post := forum.post_to_judge(p_post, v_me);
  if not p_on then
    delete from forum.reactions r where r.member_id = v_me and r.post_id = p_post and r.kind = p_kind;
    return '{}';
  end if;
  insert into forum.reactions (member_id, post_id, kind) values (v_me, p_post, p_kind) on conflict do nothing;
  if found and forum.notify_appreciation(v_post.author_id, 'reaction', v_me, v_post.topic_id, p_post,
      (select p.reaction_count from forum.posts p where p.id = p_post)) then
    return array[v_post.author_id];
  end if;
  return '{}';
end $$;

-- Accepted answer --------------------------------------------------------------------------------

-- By the author of the question or the staff; null takes it back.
create or replace function forum.set_solution(p_topic bigint, p_position integer) returns bigint[]
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.writer_id();
  v_topic forum.topics;
  v_post forum.posts;
  v_wake bigint[] := '{}';
begin
  select * into v_topic from forum.topics t where t.id = p_topic for no key update;
  if not found or v_topic.state <> 'published' or not forum.can_see_topic(v_topic) then
    raise exception 'not_found' using errcode = 'FR404';
  end if;
  if v_topic.author_id <> v_me and not forum.is_staff() then
    raise exception 'not_allowed' using errcode = 'FR403';
  end if;
  if v_topic.kind <> 'question' or p_position = 1 then
    raise exception 'invalid' using errcode = 'FR400';
  end if;
  if p_position is not null then
    select * into v_post from forum.posts p where p.topic_id = p_topic and p.position = p_position and p.state = 'published' and forum.can_see_post(p);
    if not found then
      raise exception 'not_found' using errcode = 'FR404';
    end if;
  end if;
  if v_topic.solution_post_id is not distinct from v_post.id then return '{}'; end if;
  update forum.topics set solution_post_id = v_post.id where id = p_topic;
  if v_topic.author_id <> v_me then
    perform forum.staff_log('topic.solution', 'topic', p_topic::text, '',
      jsonb_build_object('post', v_topic.solution_post_id), jsonb_build_object('post', v_post.id));
  end if;
  if v_post.id is not null then
    if not exists (select 1 from forum.notifications n where n.member_id = v_post.author_id and n.post_id = v_post.id and n.kind = 'solution')
       and forum.notify(v_post.author_id, 'solution', v_me, p_topic, v_post.id) then
      v_wake := array[v_post.author_id];
    end if;
    v_wake := forum.wake_with_badges(v_wake, v_post.author_id);
  end if;
  return v_wake;
end $$;

-- Bookmarks and follows --------------------------------------------------------------------------
-- A suspended member may still tidy these: they concern nobody else. At most 1000 of each.

create or replace function forum.set_bookmark(p_topic bigint, p_on boolean) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.me();
begin
  if v_me is null then
    raise exception 'sign_in_required' using errcode = 'FR401';
  end if;
  if not coalesce(p_on, false) then
    delete from forum.bookmarks b where b.member_id = v_me and b.topic_id = p_topic;
    return;
  end if;
  if not exists (select 1 from forum.topics t where t.id = p_topic and t.state <> 'merged' and forum.can_see_topic(t)) then
    raise exception 'not_found' using errcode = 'FR404';
  end if;
  if (select count(*) from forum.bookmarks b where b.member_id = v_me and b.topic_id <> p_topic) >= 1000 then
    raise exception 'too_many' using errcode = 'FR409';
  end if;
  insert into forum.bookmarks (member_id, topic_id) values (v_me, p_topic) on conflict do nothing;
end $$;

-- p_target: the number of a topic, the slug of a category or the name of a member.
create or replace function forum.set_follow(p_type text, p_target text, p_on boolean) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.me();
  v_target bigint;
begin
  if v_me is null then
    raise exception 'sign_in_required' using errcode = 'FR401';
  end if;
  case p_type
    when 'topic' then
      if p_target ~ '^[0-9]{1,18}$' then
        select t.id into v_target from forum.topics t
        where t.id = p_target::bigint and (not coalesce(p_on, false) or t.state <> 'merged' and forum.can_see_topic(t));
      end if;
    when 'category' then select c.id into v_target from forum.categories c where c.slug = p_target;
    when 'member' then select m.id into v_target from forum.members m where lower(m.handle) = lower(p_target);
    else raise exception 'invalid' using errcode = 'FR400';
  end case;
  if v_target is null then
    raise exception 'not_found' using errcode = 'FR404';
  end if;
  if not coalesce(p_on, false) then
    delete from forum.follows f where f.member_id = v_me and f.target_type = p_type and f.target_id = v_target;
    return;
  end if;
  if p_type = 'member' and v_target = v_me then
    raise exception 'own_content' using errcode = 'FR403';
  end if;
  if (select count(*) from forum.follows f where f.member_id = v_me and (f.target_type, f.target_id) <> (p_type, v_target)
      -- One's own topics are followed without asking: they do not count.
      and not (f.target_type = 'topic' and exists (select 1 from forum.topics t where t.id = f.target_id and t.author_id = v_me))) >= 1000 then
    raise exception 'too_many' using errcode = 'FR409';
  end if;
  insert into forum.follows (member_id, target_type, target_id) values (v_me, p_type, v_target) on conflict do nothing;
end $$;

-- Idea board -------------------------------------------------------------------------------------

create or replace function forum.set_idea_status(p_topic bigint, p_status text, p_note text) returns bigint[]
language plpgsql security definer set search_path = '' as $$
declare
  v_topic forum.topics;
  v_wake bigint[];
  v_note text := nullif(btrim(coalesce(p_note, '')), '');
begin
  if not forum.is_staff() then
    raise exception 'not_allowed' using errcode = 'FR403';
  end if;
  if p_status is null or p_status not in ('open', 'planned', 'in_progress', 'done', 'declined') or char_length(v_note) > 500 then
    raise exception 'invalid' using errcode = 'FR400';
  end if;
  select * into v_topic from forum.topics t where t.id = p_topic for no key update;
  if not found or v_topic.state in ('deleted', 'merged') then
    raise exception 'not_found' using errcode = 'FR404';
  end if;
  if v_topic.kind <> 'idea' then
    raise exception 'invalid' using errcode = 'FR400';
  end if;
  if v_topic.idea_status = p_status then return '{}'; end if;
  update forum.topics set idea_status = p_status where id = p_topic;
  perform forum.staff_log('idea.status', 'topic', p_topic::text, v_note,
    jsonb_build_object('status', v_topic.idea_status), jsonb_build_object('status', p_status));
  if v_topic.state <> 'published' or forum.is_shadow_banned(v_topic.author_id) then return '{}'; end if;
  with written as (
    insert into forum.notifications (member_id, kind, actor_id, topic_id, data)
    select f.member_id, 'idea_status', forum.me(), p_topic, jsonb_strip_nulls(jsonb_build_object('status', p_status, 'note', v_note))
    from forum.follows f where f.target_type = 'topic' and f.target_id = p_topic and f.member_id <> forum.me()
      and forum.wants_notification(f.member_id, 'idea_status')
    returning member_id
  )
  select coalesce(array_agg(w.member_id), '{}') into v_wake from written w;
  return forum.wake_with_badges(v_wake, v_topic.author_id);
end $$;

-- The server's own work --------------------------------------------------------------------------

-- Which of these sessions still last: asked before something is sent on an open stream.
create or replace function forum.server_live_sessions(p_tokens bytea[]) returns setof bytea
language sql stable security definer set search_path = '' as $$
  select s.token_hash from forum.sessions s join forum.members m on m.id = s.member_id and m.state <> 'banned'
  where s.token_hash = any (p_tokens) and s.expires_at > now()
$$;

-- Notifications are kept 90 days once read, a year otherwise. Some at a time.
create or replace function forum.server_tidy_notifications() returns integer
language plpgsql security definer set search_path = '' as $$
declare
  v_gone integer;
begin
  delete from forum.notifications n where n.id in (
    select o.id from forum.notifications o
    where o.created_at < now() - interval '90 days' and (o.read_at < now() - interval '90 days' or o.created_at < now() - interval '1 year')
    order by o.created_at limit 5000);
  get diagnostics v_gone = row_count;
  return v_gone;
end $$;

revoke all on all functions in schema forum from public;
grant execute on function forum.staff_log(text, text, text, text, jsonb, jsonb), forum.notify_post(bigint),
  forum.set_vote(bigint, integer), forum.set_reaction(bigint, text, boolean), forum.set_solution(bigint, integer),
  forum.set_bookmark(bigint, boolean), forum.set_follow(text, text, boolean), forum.set_idea_status(bigint, text, text),
  forum.server_live_sessions(bytea[]), forum.server_tidy_notifications() to forum_app;
