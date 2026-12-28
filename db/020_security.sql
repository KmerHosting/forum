-- Who asks, and what each one may see and write. See docs/CONTRACTS.md, section 1.
set lock_timeout = '2s';

do $$ begin
  if not exists (select 1 from pg_roles where rolname = 'forum_app') then
    -- No password here: the deployment guide sets one. No access outside the schema forum.
    create role forum_app nologin nobypassrls connection limit 8;
  end if;
end $$;
grant usage on schema forum to forum_app;
grant usage on schema extensions to forum_app;

create or replace function forum.me() returns bigint
language sql stable security definer set search_path = '' as $$
  select m.id from forum.members m
  where m.id = nullif(current_setting('forum.member_id', true), '')::bigint and m.state <> 'banned'
$$;

-- Staff rights need the second step at sign-in, and end with a suspension; without them staff are
-- plain members.
create or replace function forum.my_role() returns text
language sql stable security definer set search_path = '' as $$
  select case when m.state = 'active' and current_setting('forum.aal2', true) = '1' then m.role else 'member' end
  from forum.members m where m.id = forum.me()
$$;

create or replace function forum.is_staff() returns boolean
language sql stable security definer set search_path = '' as $$
  select coalesce(forum.my_role() in ('moderator', 'admin'), false)
$$;

create or replace function forum.is_admin() returns boolean
language sql stable security definer set search_path = '' as $$
  select coalesce(forum.my_role() = 'admin', false)
$$;

-- The settings an administrator has not changed. db/080_seed.sql writes them as rows.
-- limits: how many times a member does something in an hour and in a day, one number per trust level
-- (0 to 4); "links": links in one post, null for no limit.
create or replace function forum.setting_defaults() returns jsonb
language sql immutable set search_path = '' as $$
  select '{
    "rules_version": 1,
    "first_posts_to_review": 2,
    "registration_open": true,
    "embeddings_enabled": true,
    "trust": {
      "1": {"posts": 3, "days": 2, "upheld_reports": 0},
      "2": {"posts": 20, "days": 14, "reputation": 50, "upheld_reports": 1},
      "3": {"posts": 100, "days": 60, "reputation": 300, "upheld_reports": 1},
      "report_days": 90
    },
    "reputation": {"vote_up": 10, "vote_down": -2, "reaction": 2, "solution": 25, "daily_cap": 200},
    "limits": {
      "topic": {"hour": [2, 4, 10, 15, 100], "day": [3, 10, 30, 50, 500]},
      "reply": {"hour": [5, 15, 40, 60, 200], "day": [10, 60, 200, 300, 1000]},
      "vote": {"hour": [20, 60, 120, 200, 500], "day": [60, 200, 500, 800, 2000]},
      "reaction": {"hour": [20, 60, 120, 200, 500], "day": [60, 200, 500, 800, 2000]},
      "follow": {"hour": [20, 60, 120, 200, 500], "day": [60, 200, 500, 800, 2000]},
      "bookmark": {"hour": [60, 120, 200, 300, 500], "day": [200, 500, 800, 1000, 2000]},
      "links": [1, 3, 10, null, null]
    }
  }'::jsonb
$$;

create or replace function forum.setting(p_key text) returns jsonb
language sql stable security definer set search_path = '' as $$
  select coalesce((select s.value from forum.settings s where s.key = p_key), forum.setting_defaults() -> p_key)
$$;

-- A whole number inside a setting; anything else counts as the default, so a wrong value in the
-- administration area never stops people from posting.
create or replace function forum.whole_number(p_object jsonb, p_key text, p_default integer) returns integer
language sql immutable set search_path = '' as $$
  select case when jsonb_typeof(p_object -> p_key) = 'number' and abs((p_object ->> p_key)::numeric) < 1000000000
    then trunc((p_object ->> p_key)::numeric)::integer else p_default end
$$;

create or replace function forum.can_write() returns boolean
language sql stable security definer set search_path = '' as $$
  select exists (
    select 1 from forum.members m
    where m.id = forum.me() and m.state = 'active'
      and exists (select 1 from forum.rules_acceptances r where r.member_id = m.id
                  and r.version >= coalesce((forum.setting('rules_version') #>> '{}')::integer, 1)))
$$;

-- The member asking, when they may write; otherwise the reason as a public code.
create or replace function forum.writer_id() returns bigint
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me bigint := forum.me();
begin
  if v_me is null then
    raise exception 'sign_in_required' using errcode = 'FR401';
  end if;
  if exists (select 1 from forum.members m where m.id = v_me and m.state = 'suspended') then
    raise exception 'suspended' using errcode = 'FR403';
  end if;
  if not forum.can_write() then
    raise exception 'rules_not_accepted' using errcode = 'FR403';
  end if;
  return v_me;
end $$;

-- What each one sees -----------------------------------------------------------------------------

create index if not exists members_shadow_banned_idx on forum.members (id) where shadow_banned;

-- Members whose content only they and the staff see. A handful of numbers, read once per query.
create or replace function forum.hidden_authors() returns bigint[]
language sql stable security definer set search_path = '' as $$
  select coalesce(array_agg(m.id), '{}') from forum.members m where m.shadow_banned
$$;

-- For functions. The policies below say the same thing in a form Postgres evaluates once per query
-- instead of once per row: change both together.
create or replace function forum.can_see_topic(p_topic forum.topics) returns boolean
language sql stable security definer set search_path = '' as $$
  select coalesce(p_topic.author_id = forum.me(), false)
    or (p_topic.state = 'published' and p_topic.author_id <> all (forum.hidden_authors()))
    or forum.is_staff()
$$;

create or replace function forum.can_see_post(p_post forum.posts) returns boolean
language sql stable security definer set search_path = '' as $$
  select coalesce(p_post.author_id = forum.me(), false)
    or (p_post.state = 'published' and p_post.author_id <> all (forum.hidden_authors())
        and exists (select 1 from forum.topics t where t.id = p_post.topic_id and t.state = 'published' and forum.can_see_topic(t)))
    or forum.is_staff()
$$;

-- Every table, those without a policy included: nobody reads them except through a function.
do $$
declare
  t text;
begin
  for t in select c.relname from pg_class c where c.relnamespace = 'forum'::regnamespace and c.relkind in ('r', 'p') and not c.relrowsecurity loop
    execute format('alter table forum.%I enable row level security', t);
  end loop;
end $$;

-- "(select forum.me())" and the like are evaluated once per query, not once per row. A policy that
-- asks "exists (select ... from forum.topics)" applies the policy of topics in turn; topics asks no
-- other table, so there is no loop.

-- Public.
drop policy if exists members_read on forum.members;
create policy members_read on forum.members for select to forum_app using (true);
drop policy if exists categories_read on forum.categories;
create policy categories_read on forum.categories for select to forum_app using (true);
drop policy if exists tags_read on forum.tags;
create policy tags_read on forum.tags for select to forum_app using (true);
drop policy if exists badges_read on forum.badges;
create policy badges_read on forum.badges for select to forum_app using (true);
drop policy if exists member_badges_read on forum.member_badges;
create policy member_badges_read on forum.member_badges for select to forum_app using (true);

drop policy if exists topics_read on forum.topics;
create policy topics_read on forum.topics for select to forum_app using (
  (state = 'published' and author_id <> all ((select forum.hidden_authors())::bigint[]))
  or author_id = (select forum.me())
  or (select forum.is_staff()));

drop policy if exists posts_read on forum.posts;
create policy posts_read on forum.posts for select to forum_app using (
  (state = 'published' and author_id <> all ((select forum.hidden_authors())::bigint[])
    and exists (select 1 from forum.topics t where t.id = posts.topic_id and t.state = 'published'))
  or author_id = (select forum.me())
  or (select forum.is_staff()));

-- What belongs to a topic or a post is seen with it.
drop policy if exists topic_tags_read on forum.topic_tags;
create policy topic_tags_read on forum.topic_tags for select to forum_app using (
  exists (select 1 from forum.topics t where t.id = topic_tags.topic_id));
drop policy if exists embeddings_read on forum.embeddings;
create policy embeddings_read on forum.embeddings for select to forum_app using (
  exists (select 1 from forum.topics t where t.id = embeddings.topic_id));
drop policy if exists mentions_read on forum.mentions;
create policy mentions_read on forum.mentions for select to forum_app using (
  exists (select 1 from forum.posts p where p.id = mentions.post_id));
drop policy if exists reactions_read on forum.reactions;
create policy reactions_read on forum.reactions for select to forum_app using (
  member_id = (select forum.me())
  or (select forum.is_staff())
  or (member_id <> all ((select forum.hidden_authors())::bigint[]) and exists (select 1 from forum.posts p where p.id = reactions.post_id)));
drop policy if exists attachments_read on forum.attachments;
create policy attachments_read on forum.attachments for select to forum_app using (
  member_id = (select forum.me())
  or (select forum.is_staff())
  or exists (select 1 from forum.posts p where p.id = attachments.post_id));

-- The author's or the member's own, and the staff's.
drop policy if exists post_revisions_read on forum.post_revisions;
create policy post_revisions_read on forum.post_revisions for select to forum_app using (
  (select forum.is_staff())
  or exists (select 1 from forum.posts p where p.id = post_revisions.post_id and p.author_id = (select forum.me())));
drop policy if exists votes_read on forum.votes;
create policy votes_read on forum.votes for select to forum_app using (
  member_id = (select forum.me()) or (select forum.is_staff()));
drop policy if exists reputation_events_read on forum.reputation_events;
create policy reputation_events_read on forum.reputation_events for select to forum_app using (
  member_id = (select forum.me()) or (select forum.is_staff()));
drop policy if exists rules_acceptances_read on forum.rules_acceptances;
create policy rules_acceptances_read on forum.rules_acceptances for select to forum_app using (
  member_id = (select forum.me()) or (select forum.is_staff()));
drop policy if exists reports_read on forum.reports;
create policy reports_read on forum.reports for select to forum_app using (
  reporter_id = (select forum.me()) or (select forum.is_staff()));
-- A member is never told about a shadow ban.
drop policy if exists sanctions_read on forum.sanctions;
create policy sanctions_read on forum.sanctions for select to forum_app using (
  (member_id = (select forum.me()) and kind <> 'shadow_ban') or (select forum.is_staff()));

-- The member's own only, staff included.
drop policy if exists drafts_own on forum.drafts;
create policy drafts_own on forum.drafts for all to forum_app
  using (member_id = (select forum.me())) with check (member_id = (select forum.me()));
drop policy if exists bookmarks_read on forum.bookmarks;
create policy bookmarks_read on forum.bookmarks for select to forum_app using (member_id = (select forum.me()));
drop policy if exists follows_read on forum.follows;
create policy follows_read on forum.follows for select to forum_app using (member_id = (select forum.me()));
drop policy if exists member_preferences_read on forum.member_preferences;
create policy member_preferences_read on forum.member_preferences for select to forum_app using (member_id = (select forum.me()));
drop policy if exists notifications_read on forum.notifications;
create policy notifications_read on forum.notifications for select to forum_app using (member_id = (select forum.me()));
drop policy if exists notifications_mark on forum.notifications;
create policy notifications_mark on forum.notifications for update to forum_app
  using (member_id = (select forum.me())) with check (member_id = (select forum.me()));

-- Staff only.
drop policy if exists review_queue_read on forum.review_queue;
create policy review_queue_read on forum.review_queue for select to forum_app using ((select forum.is_staff()));
drop policy if exists word_rules_read on forum.word_rules;
create policy word_rules_read on forum.word_rules for select to forum_app using ((select forum.is_staff()));
drop policy if exists staff_audit_log_read on forum.staff_audit_log;
create policy staff_audit_log_read on forum.staff_audit_log for select to forum_app using ((select forum.is_staff()));
drop policy if exists settings_read on forum.settings;
create policy settings_read on forum.settings for select to forum_app using ((select forum.is_staff()));
drop policy if exists daily_stats_read on forum.daily_stats;
create policy daily_stats_read on forum.daily_stats for select to forum_app using ((select forum.is_staff()));

-- Grants -----------------------------------------------------------------------------------------
-- Nothing on sessions, sign_in_codes, ip_bans and rate_events. Writes go through functions, except
-- a member's drafts and the reading of their notifications.

grant select on forum.categories, forum.topics, forum.posts, forum.post_revisions, forum.tags, forum.topic_tags,
  forum.attachments, forum.mentions, forum.votes, forum.reactions, forum.bookmarks, forum.follows, forum.badges,
  forum.member_badges, forum.notifications, forum.reports, forum.review_queue, forum.sanctions, forum.word_rules,
  forum.staff_audit_log, forum.embeddings, forum.settings, forum.daily_stats, forum.rules_acceptances, forum.drafts
  to forum_app;
-- Not account_id and shadow_banned.
grant select (id, handle, avatar_path, bio, role, trust_level, reputation, topic_count, post_count, solution_count,
  state, language, is_imported, created_at, last_seen_at) on forum.members to forum_app;
-- Not unsubscribe_hash.
grant select (member_id, digest, last_digest_at, muted_kinds, topic_languages, updated_at) on forum.member_preferences to forum_app;
-- Not actor_id: it would tell a member who voted against them.
grant select (id, member_id, post_id, kind, points, created_at) on forum.reputation_events to forum_app;
grant insert, delete, update (payload, updated_at) on forum.drafts to forum_app;
grant update (read_at) on forum.notifications to forum_app;

revoke execute on all functions in schema forum from public;
-- hidden_authors is called by the policies themselves, as forum_app.
grant execute on function forum.me(), forum.my_role(), forum.is_staff(), forum.is_admin(), forum.can_write(),
  forum.setting(text), forum.hidden_authors(), forum.can_see_topic(forum.topics), forum.can_see_post(forum.posts)
  to forum_app;
