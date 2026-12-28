-- Development only, removed at integration: what db/070_moderation.sql and the search ask from the
-- other parts, created only while the real definition is missing.
do $do$ begin
if to_regprocedure('forum.can_see_topic(forum.topics)') is null then
  create function forum.can_see_topic(p_topic forum.topics) returns boolean language sql stable security definer as $$
    select p_topic.state = 'published' or coalesce(p_topic.author_id = forum.me(), false) or forum.is_staff() $$;
  create function forum.can_see_post(p_post forum.posts) returns boolean language sql stable security definer as $$
    select p_post.state = 'published' or coalesce(p_post.author_id = forum.me(), false) or forum.is_staff() $$;
end if;
if to_regprocedure('forum.handle_is_reserved(text)') is null then
  create function forum.handle_is_reserved(p_handle text) returns boolean language sql immutable as $$
    select lower(p_handle) in ('admin', 'moderator', 'support', 'staff') $$;
end if;
if to_regprocedure('forum.wants_notification(bigint,text)') is null then
  create function forum.wants_notification(p_member bigint, p_kind text) returns boolean language sql stable security definer as $$
    select exists (select 1 from forum.members m where m.id = p_member and m.account_id is not null and m.state <> 'banned') $$;
end if;
if to_regprocedure('forum.setting_defaults()') is null then
  insert into forum.settings (key, value) values ('rules_version', '1'), ('first_posts_to_review', '2'), ('registration_open', 'true'), ('embeddings_enabled', 'true'),
    ('trust', '{"1":{"posts":3,"days":2,"reputation":0,"upheld_reports":0},"2":{"posts":20,"days":14,"reputation":50,"upheld_reports":1},"3":{"posts":100,"days":60,"reputation":300,"upheld_reports":1},"report_days":90}'),
    ('reputation', '{"vote_up":10,"vote_down":-2,"reaction":2,"solution":25,"daily_cap":200}'), ('limits', '{}') on conflict do nothing;
end if;
if not exists (select 1 from pg_proc p where p.proname = 'staff_log' and p.pronargs = 6 and p.prosecdef) then
  create or replace function forum.staff_log(p_action text, p_target_type text, p_target_id text, p_reason text, p_before jsonb, p_after jsonb) returns void language sql security definer as $$
    insert into forum.staff_audit_log (actor_id, action, target_type, target_id, reason, before, after) values (forum.me(), p_action, p_target_type, p_target_id, coalesce(p_reason, ''), p_before, p_after) $$;
end if;
if not exists (select 1 from pg_proc where proname = 'create_topic') then
  create or replace function forum.set_post_state(p_post bigint, p_state text) returns void language sql security definer as $$
    update forum.posts set state = p_state, deleted_by = case when p_state = 'deleted' then forum.me() end where id = p_post;
    update forum.topics set state = p_state where first_post_id = p_post $$;
end if;
-- The search helpers and the read policies of db/020 and db/030.
if to_regprocedure('forum.text_config(text)') is null then
  create function forum.text_config(p_language text) returns regconfig language sql immutable as $$
    select case p_language when 'en' then 'pg_catalog.english'::regconfig when 'fr' then 'pg_catalog.french'::regconfig else 'pg_catalog.simple'::regconfig end $$;
  create function forum.search_query(p_language text, p_query text) returns tsquery language sql stable set search_path = '' as $$
    select websearch_to_tsquery(forum.text_config(p_language), p_query) || websearch_to_tsquery('pg_catalog.simple', extensions.unaccent(p_query)) $$;
  create function forum.stub_search() returns trigger language plpgsql security definer set search_path = '' as $$
  begin
    if tg_table_name = 'topics' then
      new.search := setweight(to_tsvector(forum.text_config(new.language), new.title) || to_tsvector('pg_catalog.simple', extensions.unaccent(new.title)), 'A');
    else
      new.search := (select to_tsvector(forum.text_config(t.language), new.body_md) || to_tsvector('pg_catalog.simple', extensions.unaccent(new.body_md)) from forum.topics t where t.id = new.topic_id);
    end if;
    return new;
  end $$;
  create trigger topics_search before insert or update of title on forum.topics for each row execute function forum.stub_search();
  create trigger posts_search before insert or update of body_md on forum.posts for each row execute function forum.stub_search();
end if;
if not exists (select 1 from pg_policies where schemaname = 'forum') then
  alter table forum.topics enable row level security;
  alter table forum.posts enable row level security;
  create policy topics_read on forum.topics for select to forum_app using (state = 'published' or author_id = (select forum.me()) or (select forum.is_staff()));
  create policy posts_read on forum.posts for select to forum_app using ((state = 'published' and exists (select 1 from forum.topics t where t.id = topic_id)) or author_id = (select forum.me()) or (select forum.is_staff()));
  grant select on forum.topics, forum.posts, forum.categories, forum.tags, forum.topic_tags, forum.embeddings to forum_app;
  grant select (id, handle, avatar_path, role, trust_level, reputation) on forum.members to forum_app;
end if;
grant execute on function forum.me(), forum.is_staff(), forum.is_admin(), forum.setting(text), forum.notify_post(bigint) to forum_app;
end $do$;
