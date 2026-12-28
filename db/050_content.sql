-- Topics, replies, their history, tags, images and view counts. Every function checks who asks
-- itself; see docs/CONTRACTS.md, section 3. Counters are the triggers' work (030_counters.sql).
set lock_timeout = '2s';

-- Internal helpers: not granted, called by the functions below and by 070_moderation.sql ------

-- The member asking, when they may write. Says why not.
create or replace function forum.require_writer() returns forum.members
language plpgsql stable security definer set search_path = '' as $$
declare v_member forum.members;
begin
  select * into v_member from forum.members m where m.id = forum.me();
  if v_member.id is null then raise exception 'sign_in_required' using errcode = 'FR401'; end if;
  if v_member.state <> 'active' then raise exception 'suspended' using errcode = 'FR403'; end if;
  if not forum.can_write() then raise exception 'rules_not_accepted' using errcode = 'FR403'; end if;
  return v_member;
end $$;

-- How long authors may change their own post: new members a day, members a month, then always.
create or replace function forum.edit_window(p_trust smallint) returns interval
language sql immutable set search_path = '' as $$
  select case when p_trust <= 0 then interval '1 day' when p_trust = 1 then interval '30 days' end
$$;

-- Puts a post in the review queue, or adds the reasons to its open line.
create or replace function forum.hold_post(p_post bigint, p_reasons text[]) returns void
language sql security definer set search_path = '' as $$
  insert into forum.review_queue as q (post_id, reasons) values (p_post, p_reasons)
  on conflict (post_id) where state = 'open' do update
    set reasons = (select array_agg(distinct r order by r) from unnest(q.reasons || excluded.reasons) r)
$$;

-- The tags of a topic: at most five. An unknown one is created, a blocked one is left out.
create or replace function forum.set_topic_tags(p_topic bigint, p_tags text[]) returns void
language plpgsql security definer set search_path = '' as $$
declare v_tags text[];
begin
  select coalesce(array_agg(distinct lower(btrim(x))), '{}') into v_tags
  from unnest(p_tags) x where btrim(coalesce(x, '')) <> '';
  if cardinality(v_tags) > 5
     or exists (select 1 from unnest(v_tags) x where x !~ '^[a-z0-9]+([.-][a-z0-9]+)*$' or char_length(x) > 30) then
    raise exception 'invalid' using errcode = 'FR400';
  end if;
  -- Always in the same order, so that two writers never wait for each other.
  insert into forum.tags (slug) select x from unnest(v_tags) x order by x on conflict (slug) do nothing;
  delete from forum.topic_tags tt using forum.tags g
    where tt.topic_id = p_topic and g.id = tt.tag_id and not (g.slug = any (v_tags));
  insert into forum.topic_tags (topic_id, tag_id)
    select p_topic, g.id from forum.tags g where g.slug = any (v_tags) and not g.is_blocked order by g.id
    on conflict do nothing;
end $$;

create or replace function forum.set_mentions(p_post bigint, p_author bigint, p_handles text[]) returns void
language sql security definer set search_path = '' as $$
  with wanted as (
    select m.id from forum.members m
    where lower(m.handle) in (select lower(h) from unnest(p_handles[1:20]) h) and m.id <> p_author
  ), gone as (
    delete from forum.mentions x where x.post_id = p_post and x.member_id not in (select id from wanted)
  )
  insert into forum.mentions (post_id, member_id) select p_post, id from wanted on conflict do nothing
$$;

-- Ties the images shown in a post to it. One that is no longer shown is free again, and the
-- hourly cleaning removes it.
create or replace function forum.link_attachments(p_post bigint, p_author bigint, p_html text) returns void
language plpgsql security definer set search_path = '' as $$
declare v_keys uuid[];
begin
  select coalesce(array_agg(distinct m[1]::uuid), '{}') into v_keys
  from regexp_matches(p_html, '/([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})/[0-9]{1,4}\.(?:jpg|png|webp)', 'g') m;
  update forum.attachments a set post_id = null where a.post_id = p_post and not (a.key = any (v_keys));
  update forum.attachments a set post_id = p_post
    where a.key = any (v_keys) and a.purpose = 'post' and a.post_id is null and a.member_id in (p_author, forum.me());
end $$;

-- Last activity and first answer, from the replies everyone can read.
create or replace function forum.refresh_topic_activity(p_topic bigint) returns void
language sql security definer set search_path = '' as $$
  update forum.topics t set
    last_activity_at = coalesce(r.last_at, t.created_at),
    last_post_member_id = r.last_member,
    first_answer_at = r.first_answer,
    updated_at = now()
  from forum.topics self
  cross join lateral (
    select max(p.created_at) as last_at,
           (array_agg(p.author_id order by p.position desc))[1] as last_member,
           min(p.created_at) filter (where p.author_id <> self.author_id) as first_answer
    from forum.posts p join forum.members m on m.id = p.author_id
    where p.topic_id = self.id and p.position > 1 and p.state = 'published' and not m.shadow_banned
  ) r
  where self.id = p_topic and t.id = self.id
$$;

-- A reply everyone can read has just appeared.
create or replace function forum.note_reply(p_topic bigint, p_author bigint) returns void
language sql security definer set search_path = '' as $$
  update forum.topics t set
    last_activity_at = now(), last_post_member_id = p_author, updated_at = now(),
    first_answer_at = coalesce(t.first_answer_at, case when t.author_id <> p_author then now() end)
  from forum.members m
  where t.id = p_topic and m.id = p_author and not m.shadow_banned
$$;

-- Publishes, holds or deletes a post and keeps its topic in step. Checks nothing: the caller has.
create or replace function forum.set_post_state(p_post bigint, p_state text) returns void
language plpgsql security definer set search_path = '' as $$
declare v_post forum.posts; v_before text;
begin
  if p_state not in ('published', 'held', 'deleted') then raise exception 'invalid' using errcode = 'FR400'; end if;
  -- The topic first, as every other writer does.
  perform 1 from forum.topics t where t.id = (select p.topic_id from forum.posts p where p.id = p_post) for update;
  select * into v_post from forum.posts p where p.id = p_post for update;
  if v_post.id is null then raise exception 'not_found' using errcode = 'FR404'; end if;
  v_before := v_post.state;
  if v_before = p_state then return; end if;

  update forum.posts p set state = p_state,
    deleted_at = case when p_state = 'deleted' then now() end,
    deleted_by = case when p_state = 'deleted' then forum.me() end
  where p.id = p_post;

  if v_post.position = 1 then
    update forum.topics t set state = p_state, updated_at = now(),
      deleted_at = case when p_state = 'deleted' then now() end,
      deleted_by = case when p_state = 'deleted' then forum.me() end,
      -- A topic approved after a while starts at the top of the lists.
      last_activity_at = case when v_before = 'held' and p_state = 'published' then now() else t.last_activity_at end
    where t.id = v_post.topic_id and t.state <> 'merged';
  elsif p_state = 'published' and v_before = 'held' then
    perform forum.note_reply(v_post.topic_id, v_post.author_id);
  else
    if p_state <> 'published' then
      update forum.topics t set solution_post_id = null, solved_at = null
        where t.id = v_post.topic_id and t.solution_post_id = p_post;
    end if;
    perform forum.refresh_topic_activity(v_post.topic_id);
  end if;
end $$;

-- Writing --------------------------------------------------------------------------------------

create or replace function forum.create_topic(
  p_category text, p_kind text, p_title text, p_slug text, p_language text, p_body_md text, p_body_html text,
  p_tags text[], p_mentions text[], p_content_hash bytea, p_hold text[]
) returns table (topic_id bigint, post_id bigint, state text)
language plpgsql security definer set search_path = '' as $$
#variable_conflict use_column
declare
  v_me forum.members := forum.require_writer();
  v_role text := forum.my_role();
  v_category forum.categories;
  v_state text := case when cardinality(coalesce(p_hold, '{}')) > 0 then 'held' else 'published' end;
  v_topic bigint; v_post bigint;
begin
  select * into v_category from forum.categories c where c.slug = p_category;
  if v_category.id is null then raise exception 'not_found' using errcode = 'FR404'; end if;
  if v_category.is_archived
     or (v_category.post_role = 'moderator' and v_role not in ('moderator', 'admin'))
     or (v_category.post_role = 'admin' and v_role <> 'admin') then
    raise exception 'category_closed' using errcode = 'FR403';
  end if;
  if p_kind is null or not (p_kind = any (v_category.topic_kinds))
     or (p_kind = 'announcement' and v_role not in ('moderator', 'admin')) then
    raise exception 'kind_not_allowed' using errcode = 'FR403';
  end if;
  insert into forum.topics (category_id, author_id, kind, title, slug, language, state, idea_status)
    values (v_category.id, v_me.id, p_kind, p_title, p_slug, p_language, v_state, case when p_kind = 'idea' then 'open' end)
    returning id into v_topic;
  insert into forum.posts (topic_id, author_id, position, body_md, body_html, state, content_hash)
    values (v_topic, v_me.id, 1, p_body_md, p_body_html, v_state, p_content_hash)
    returning id into v_post;
  update forum.topics t set first_post_id = v_post where t.id = v_topic;
  perform forum.set_topic_tags(v_topic, coalesce(p_tags, '{}'));
  perform forum.set_mentions(v_post, v_me.id, coalesce(p_mentions, '{}'));
  perform forum.link_attachments(v_post, v_me.id, p_body_html);
  if v_state = 'held' then perform forum.hold_post(v_post, p_hold); end if;
  return query select v_topic, v_post, v_state;
end $$;

create or replace function forum.create_post(
  p_topic bigint, p_reply_to integer, p_body_md text, p_body_html text, p_mentions text[], p_content_hash bytea, p_hold text[]
) returns table (post_id bigint, post_position integer, state text)
language plpgsql security definer set search_path = '' as $$
#variable_conflict use_column
declare
  v_me forum.members := forum.require_writer();
  v_topic forum.topics;
  v_state text := case when cardinality(coalesce(p_hold, '{}')) > 0 then 'held' else 'published' end;
  v_post bigint; v_position integer; v_reply_to bigint;
begin
  select * into v_topic from forum.topics t where t.id = p_topic for update;
  if v_topic.id is null or v_topic.state in ('deleted', 'merged') or not forum.can_see_topic(v_topic) then
    raise exception 'not_found' using errcode = 'FR404';
  end if;
  -- A topic that waits for its review takes no reply yet.
  if v_topic.state <> 'published' or (v_topic.is_locked and not forum.is_staff()) then
    raise exception 'topic_locked' using errcode = 'FR403';
  end if;
  -- The answered post may have been removed meanwhile: the reply stays, without the reference.
  select p.id into v_reply_to from forum.posts p
    where p.topic_id = p_topic and p.position = p_reply_to and p.state = 'published' and forum.can_see_post(p);
  select coalesce(max(p.position), 0) + 1 into v_position from forum.posts p where p.topic_id = p_topic;
  insert into forum.posts (topic_id, author_id, position, reply_to_post_id, body_md, body_html, state, content_hash)
    values (p_topic, v_me.id, v_position, v_reply_to, p_body_md, p_body_html, v_state, p_content_hash)
    returning id into v_post;
  perform forum.set_mentions(v_post, v_me.id, coalesce(p_mentions, '{}'));
  perform forum.link_attachments(v_post, v_me.id, p_body_html);
  if v_state = 'held' then
    perform forum.hold_post(v_post, p_hold);
  else
    perform forum.note_reply(p_topic, v_me.id);
  end if;
  return query select v_post, v_position, v_state;
end $$;

-- Null title, tags, language or text: unchanged. `p_slug` goes with a new title. Regular members
-- (trust level 2) may change the tags alone of any topic.
create or replace function forum.edit_post(
  p_post bigint, p_title text, p_tags text[], p_language text, p_body_md text, p_body_html text,
  p_mentions text[], p_content_hash bytea, p_hold text[], p_slug text default null
) returns text
language plpgsql security definer set search_path = '' as $$
declare
  v_me forum.members := forum.require_writer();
  v_staff boolean := forum.is_staff();
  v_topic forum.topics; v_post forum.posts;
  v_own boolean; v_tags_only boolean; v_text boolean; v_title boolean; v_language boolean; v_old_tags text[];
begin
  select t.* into v_topic from forum.topics t join forum.posts p on p.topic_id = t.id where p.id = p_post for update of t;
  select * into v_post from forum.posts p where p.id = p_post for update;
  if v_post.id is null or v_post.state = 'deleted' or v_topic.state in ('deleted', 'merged')
     or not forum.can_see_topic(v_topic) or not forum.can_see_post(v_post) then
    raise exception 'not_found' using errcode = 'FR404';
  end if;
  v_own := v_post.author_id = v_me.id;
  v_tags_only := p_tags is not null and p_title is null and p_language is null and p_body_md is null;
  if not v_staff then
    if not v_own and not (v_tags_only and v_post.position = 1 and v_me.trust_level >= 2) then
      raise exception 'not_allowed' using errcode = 'FR403';
    end if;
    if v_topic.is_locked then raise exception 'topic_locked' using errcode = 'FR403'; end if;
    if v_own and v_post.created_at < now() - forum.edit_window(v_me.trust_level) then
      raise exception 'edit_closed' using errcode = 'FR403';
    end if;
  end if;
  if v_post.position > 1 and (p_title is not null or p_tags is not null or p_language is not null) then
    raise exception 'invalid' using errcode = 'FR400';
  end if;

  v_text := p_body_md is not null and p_body_md <> v_post.body_md;
  v_title := p_title is not null and p_title <> v_topic.title;
  v_language := p_language is not null and p_language <> v_topic.language;
  if v_text or v_title then
    insert into forum.post_revisions (post_id, editor_id, title, body_md)
      values (p_post, v_me.id, case when v_post.position = 1 then v_topic.title end, v_post.body_md);
    update forum.posts p set edit_count = p.edit_count + 1, edited_at = now() where p.id = p_post;
  end if;
  if p_body_md is not null then
    update forum.posts p set body_md = p_body_md, body_html = p_body_html, content_hash = p_content_hash where p.id = p_post;
    perform forum.set_mentions(p_post, v_post.author_id, coalesce(p_mentions, '{}'));
    perform forum.link_attachments(p_post, v_post.author_id, p_body_html);
  end if;
  if p_tags is not null then
    select coalesce(array_agg(g.slug order by g.slug), '{}') into v_old_tags
      from forum.topic_tags tt join forum.tags g on g.id = tt.tag_id where tt.topic_id = v_topic.id;
    perform forum.set_topic_tags(v_topic.id, p_tags);
  end if;
  if v_title or v_language or v_text or p_tags is not null then
    update forum.topics t set
      title = coalesce(p_title, t.title),
      slug = case when v_title then coalesce(p_slug, t.slug) else t.slug end,
      language = coalesce(p_language, t.language), updated_at = now()
    where t.id = v_topic.id;
  end if;
  if not v_own then
    perform forum.staff_log(case when v_tags_only then 'topic.tags' else 'post.edit' end, 'post', p_post::text, '',
      jsonb_strip_nulls(jsonb_build_object('title', case when v_title then v_topic.title end, 'tags', to_jsonb(v_old_tags))),
      jsonb_strip_nulls(jsonb_build_object('title', case when v_title then p_title end, 'tags', to_jsonb(p_tags), 'text_changed', v_text)));
  elsif not v_staff and cardinality(coalesce(p_hold, '{}')) > 0 then
    perform forum.hold_post(p_post, p_hold);
    perform forum.set_post_state(p_post, 'held');
  end if;
  return (select p.state from forum.posts p where p.id = p_post);
end $$;

-- An author may remove a topic until another member has answered it.
create or replace function forum.delete_post(p_post bigint, p_reason text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me forum.members := forum.require_writer();
  v_staff boolean := forum.is_staff();
  v_topic forum.topics; v_post forum.posts;
begin
  select t.* into v_topic from forum.topics t join forum.posts p on p.topic_id = t.id where p.id = p_post for update of t;
  select * into v_post from forum.posts p where p.id = p_post for update;
  if v_post.id is null or v_post.state = 'deleted' or v_topic.state = 'merged'
     or not forum.can_see_topic(v_topic) or not forum.can_see_post(v_post) then
    raise exception 'not_found' using errcode = 'FR404';
  end if;
  if not v_staff then
    if v_post.author_id <> v_me.id then raise exception 'not_allowed' using errcode = 'FR403'; end if;
    if v_topic.is_locked then raise exception 'topic_locked' using errcode = 'FR403'; end if;
    if v_post.position = 1 and exists (
      select 1 from forum.posts p where p.topic_id = v_topic.id and p.position > 1 and p.state = 'published' and p.author_id <> v_me.id
    ) then
      raise exception 'has_replies' using errcode = 'FR409';
    end if;
  end if;
  perform forum.set_post_state(p_post, 'deleted');
  update forum.review_queue q set state = 'rejected', decided_by = v_me.id, decided_at = now()
    where q.post_id = p_post and q.state = 'open';
  if v_staff and v_post.author_id <> v_me.id then
    perform forum.staff_log(case when v_post.position = 1 then 'topic.delete' else 'post.delete' end, 'post', p_post::text,
      left(coalesce(p_reason, ''), 1000), jsonb_build_object('state', v_post.state), jsonb_build_object('state', 'deleted'));
  end if;
end $$;

-- Staff restore anything. Authors restore what they removed themselves, and a post that had not
-- passed its review waits for it again.
create or replace function forum.restore_post(p_post bigint) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me forum.members := forum.require_writer();
  v_staff boolean := forum.is_staff();
  v_topic forum.topics; v_post forum.posts; v_reasons text[];
begin
  select t.* into v_topic from forum.topics t join forum.posts p on p.topic_id = t.id where p.id = p_post for update of t;
  select * into v_post from forum.posts p where p.id = p_post for update;
  if v_post.id is null or v_post.state <> 'deleted' or not (v_staff or v_post.author_id = v_me.id) then
    raise exception 'not_found' using errcode = 'FR404';
  end if;
  if not v_staff then
    if v_post.deleted_by is distinct from v_me.id then raise exception 'not_allowed' using errcode = 'FR403'; end if;
    if v_topic.is_locked or (v_post.position > 1 and v_topic.state <> 'published') then
      raise exception 'topic_locked' using errcode = 'FR403';
    end if;
    select case when q.state <> 'approved' then q.reasons end into v_reasons
      from forum.review_queue q where q.post_id = p_post order by q.id desc limit 1;
  end if;
  if v_reasons is null then
    perform forum.set_post_state(p_post, 'published');
  else
    perform forum.hold_post(p_post, v_reasons);
    perform forum.set_post_state(p_post, 'held');
  end if;
  if v_staff and v_post.author_id <> v_me.id then
    perform forum.staff_log(case when v_post.position = 1 then 'topic.restore' else 'post.restore' end, 'post', p_post::text, '',
      jsonb_build_object('state', 'deleted'), jsonb_build_object('state', 'published'));
  end if;
end $$;

-- Where a topic number leads for everyone: 'visible', 'merged' (with the topic it went to), 'gone',
-- or nothing. Never tells that a topic waits for a review.
create or replace function forum.topic_address(p_topic bigint) returns table (outcome text, topic_id bigint, slug text)
language sql stable security definer set search_path = '' as $$
  with recursive way as (
    select t.id, t.slug, t.state, t.merged_into, t.author_id, 0 as step from forum.topics t where t.id = p_topic
    union all
    select t.id, t.slug, t.state, t.merged_into, t.author_id, w.step + 1
    from way w join forum.topics t on t.id = w.merged_into where w.state = 'merged' and w.step < 10
  )
  select case when w.state = 'published' and w.step = 0 then 'visible' when w.state = 'published' then 'merged' else 'gone' end,
         case when w.state = 'published' then w.id end, case when w.state = 'published' then w.slug end
  from way w join forum.members m on m.id = w.author_id
  where w.step = (select max(step) from way) and w.state <> 'held' and not m.shadow_banned
$$;

-- Images ---------------------------------------------------------------------------------------

-- Records an image the server is about to store. From trust level 1.
create or replace function forum.add_attachment(
  p_key uuid, p_purpose text, p_mime text, p_width integer, p_height integer, p_bytes integer, p_widths integer[]
) returns void
language plpgsql security definer set search_path = '' as $$
declare v_me forum.members := forum.require_writer();
begin
  if v_me.trust_level < 1 and not forum.is_staff() then raise exception 'trust_too_low' using errcode = 'FR403'; end if;
  if (select count(*) from forum.attachments a
      where a.member_id = v_me.id and a.post_id is null and a.created_at > now() - interval '1 day') >= 40 then
    raise exception 'rate_limited' using errcode = 'FR429';
  end if;
  insert into forum.attachments (key, member_id, purpose, mime, width, height, bytes, widths)
    values (p_key, v_me.id, p_purpose, p_mime, p_width, p_height, p_bytes, p_widths);
end $$;

-- `<key>/<file>` of an avatar the member uploaded, or null for none.
create or replace function forum.set_avatar(p_path text) returns void
language plpgsql security definer set search_path = '' as $$
declare v_me forum.members := forum.require_writer();
begin
  if p_path is not null and not exists (
    select 1 from forum.attachments a
    where a.member_id = v_me.id and a.purpose = 'avatar' and a.key::text = split_part(p_path, '/', 1)
  ) then
    raise exception 'invalid' using errcode = 'FR400';
  end if;
  update forum.members m set avatar_path = p_path where m.id = v_me.id;
end $$;

-- Images nobody shows a day after they were sent: not in a post, a draft or a profile.
create or replace function forum.server_unused_attachments(p_limit integer) returns table (key uuid, mime text, widths integer[])
language sql stable security definer set search_path = '' as $$
  select a.key, a.mime, a.widths
  from forum.attachments a join forum.members m on m.id = a.member_id
  where a.post_id is null and a.created_at < now() - interval '1 day'
    and not coalesce(m.avatar_path like a.key::text || '/%', false)
    and not exists (select 1 from forum.drafts d where d.member_id = a.member_id and d.payload::text like '%' || a.key::text || '%')
  order by a.id limit least(p_limit, 500)
$$;
create index if not exists attachments_unused_idx on forum.attachments (id) where post_id is null;

create or replace function forum.server_forget_attachments(p_keys uuid[]) returns void
language sql security definer set search_path = '' as $$
  delete from forum.attachments a where a.key = any (p_keys) and a.post_id is null and a.created_at < now() - interval '1 day'
$$;

-- Views ----------------------------------------------------------------------------------------

-- {"<topic id>": <views>}: what the server counted since the last call.
create or replace function forum.server_add_views(p_views jsonb) returns void
language sql security definer set search_path = '' as $$
  update forum.topics t set view_count = t.view_count + v.views
  from (select key::bigint as id, least(greatest(value::integer, 0), 100000) as views from jsonb_each_text(p_views)) v
  where t.id = v.id and t.state = 'published'
$$;

-- Rights ---------------------------------------------------------------------------------------

revoke execute on function
  forum.require_writer(), forum.edit_window(smallint), forum.hold_post(bigint, text[]), forum.set_topic_tags(bigint, text[]),
  forum.set_mentions(bigint, bigint, text[]), forum.link_attachments(bigint, bigint, text),
  forum.refresh_topic_activity(bigint), forum.note_reply(bigint, bigint), forum.set_post_state(bigint, text),
  forum.create_topic(text, text, text, text, text, text, text, text[], text[], bytea, text[]),
  forum.create_post(bigint, integer, text, text, text[], bytea, text[]),
  forum.edit_post(bigint, text, text[], text, text, text, text[], bytea, text[], text),
  forum.delete_post(bigint, text), forum.restore_post(bigint), forum.topic_address(bigint),
  forum.add_attachment(uuid, text, text, integer, integer, integer, integer[]), forum.set_avatar(text),
  forum.server_unused_attachments(integer), forum.server_forget_attachments(uuid[]), forum.server_add_views(jsonb)
from public;
grant execute on function
  forum.create_topic(text, text, text, text, text, text, text, text[], text[], bytea, text[]),
  forum.create_post(bigint, integer, text, text, text[], bytea, text[]),
  forum.edit_post(bigint, text, text[], text, text, text, text[], bytea, text[], text),
  forum.delete_post(bigint, text), forum.restore_post(bigint), forum.topic_address(bigint),
  forum.add_attachment(uuid, text, text, integer, integer, integer, integer[]), forum.set_avatar(text),
  forum.server_unused_attachments(integer), forum.server_forget_attachments(uuid[]), forum.server_add_views(jsonb)
to forum_app;
