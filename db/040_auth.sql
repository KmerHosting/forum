-- Sign-in, sessions, the member's own settings, the e-mail summary and what the safety checks ask.
-- Every function here is for the server (role forum_app). Those named server_* do the server's own
-- work; the others act for the member set in the transaction (forum.me()).
set lock_timeout = '2s';

create unique index if not exists member_preferences_unsubscribe_key on forum.member_preferences (unsubscribe_hash) where unsubscribe_hash is not null;
create index if not exists member_preferences_digest_idx on forum.member_preferences (member_id) where digest <> 'off';
create index if not exists sign_in_codes_expires_idx on forum.sign_in_codes (expires_at);

-- The KmerHosting account -----------------------------------------------------------------------

-- The only read of the account table.
create or replace function forum.server_account_state(p_account uuid)
returns table (email_verified boolean, active boolean, is_admin boolean, language text)
language sql stable security definer set search_path = '' as $$
  select u.email_verified_at is not null, u.status = 'active', u.role = 'admin', coalesce(u.preferred_language, 'en')
  from public.dashboard_users u where u.id = p_account
$$;

-- The only read of the dashboard's sessions: when this one ends, or null when it is already over.
-- Same rule as the dashboard: 7 days at most.
create or replace function forum.server_dashboard_session_end(p_account uuid, p_session uuid)
returns timestamptz
language sql stable security definer set search_path = '' as $$
  select e.ends_at from auth.sessions s
  cross join lateral (select least(s.created_at + interval '7 days', s.not_after) as ends_at) e
  where s.id = p_session and s.user_id = p_account and e.ends_at > now()
$$;

-- The forum's administrators are the dashboard's: the role follows the account in both directions.
-- Moderators are named in the forum and are left alone.
create or replace function forum.server_sync_admin(p_member bigint, p_is_admin boolean)
returns void
language sql security definer set search_path = '' as $$
  update forum.members set role = case when p_is_admin then 'admin' else 'member' end
  where id = p_member and role = case when p_is_admin then 'member' else 'admin' end
$$;

-- Sessions --------------------------------------------------------------------------------------

-- True the first time a sign-in code is used.
create or replace function forum.server_use_code(p_code uuid, p_expires timestamptz)
returns boolean
language plpgsql security definer set search_path = '' as $$
begin
  insert into forum.sign_in_codes (code_id, expires_at) values (p_code, p_expires) on conflict do nothing;
  return found;
end $$;

-- A new session after sign-in. The browser's previous one, if any, ends.
create or replace function forum.server_open_session(
  p_token_hash bytea, p_previous_hash bytea, p_account uuid, p_auth_session uuid, p_aal text, p_csrf text)
returns table (member_id bigint, expires_at timestamptz)
language plpgsql security definer set search_path = '' as $$
#variable_conflict use_column
declare
  v_account record;
  v_member record;
  v_end timestamptz;
begin
  select * into v_account from forum.server_account_state(p_account);
  if not found or not v_account.active then
    raise exception 'account_unavailable' using errcode = 'FR403';
  end if;
  if not v_account.email_verified then
    raise exception 'email_not_verified' using errcode = 'FR403';
  end if;
  v_end := forum.server_dashboard_session_end(p_account, p_auth_session);
  if v_end is null then
    raise exception 'sign_in_expired' using errcode = 'FR401';
  end if;
  select m.id, m.state into v_member from forum.members m where m.account_id = p_account;
  if v_member.state = 'banned' then
    raise exception 'banned' using errcode = 'FR403';
  end if;
  if v_member.id is not null then
    perform forum.server_sync_admin(v_member.id, v_account.is_admin);
  end if;
  delete from forum.sessions s where s.token_hash = p_previous_hash;
  -- Twenty browsers at most.
  delete from forum.sessions s where s.token_hash in (
    select o.token_hash from forum.sessions o where o.account_id = p_account order by o.last_seen_at desc offset 19);
  insert into forum.sessions (token_hash, member_id, account_id, auth_session_id, aal, csrf_token, expires_at)
  values (p_token_hash, v_member.id, p_account, p_auth_session, p_aal, p_csrf, least(v_end, now() + interval '7 days'));
  return query select v_member.id, least(v_end, now() + interval '7 days');
end $$;

-- Everything a request needs to know about its session, in one call; no row when it is over.
-- p_check_account also reads the account and the dashboard session: the server asks for it before
-- every write, and at most a minute apart for reads. email_verified is null without it.
create or replace function forum.server_read_session(p_token_hash bytea, p_check_account boolean)
returns table (csrf_token text, aal text, member_id bigint, handle text, avatar_path text, role text,
               trust_level smallint, suspended boolean, rules_accepted boolean, unread bigint, email_verified boolean)
language plpgsql security definer set search_path = '' as $$
#variable_conflict use_column
declare
  v_session forum.sessions;
  v_member forum.members;
  v_account record;
  v_verified boolean;
begin
  select * into v_session from forum.sessions s where s.token_hash = p_token_hash;
  if not found then return; end if;
  if v_session.expires_at <= now() or v_session.last_seen_at < now() - interval '24 hours' then
    delete from forum.sessions s where s.token_hash = p_token_hash;
    return;
  end if;
  if p_check_account then
    select * into v_account from forum.server_account_state(v_session.account_id);
    if not found or not v_account.active
       or forum.server_dashboard_session_end(v_session.account_id, v_session.auth_session_id) is null then
      delete from forum.sessions s where s.token_hash = p_token_hash;
      return;
    end if;
    v_verified := v_account.email_verified;
    if v_session.member_id is not null then
      perform forum.server_sync_admin(v_session.member_id, v_account.is_admin);
    end if;
  end if;
  if v_session.member_id is not null then
    select * into v_member from forum.members m where m.id = v_session.member_id;
    if not found or v_member.state = 'banned' then
      delete from forum.sessions s where s.token_hash = p_token_hash;
      return;
    end if;
  end if;
  if v_session.last_seen_at < now() - interval '5 minutes' then
    update forum.sessions s set last_seen_at = now() where s.token_hash = p_token_hash;
    update forum.members m set last_seen_at = now() where m.id = v_session.member_id;
  end if;
  return query select v_session.csrf_token, v_session.aal, v_member.id, v_member.handle, v_member.avatar_path,
    v_member.role, v_member.trust_level, v_member.state = 'suspended',
    exists (select 1 from forum.rules_acceptances r where r.member_id = v_member.id
            and r.version >= coalesce((forum.setting('rules_version') #>> '{}')::integer, 1)),
    (select count(*) from (select 1 from forum.notifications n
                           where n.member_id = v_member.id and n.read_at is null limit 100) u),
    v_verified;
end $$;

create or replace function forum.server_close_session(p_token_hash bytea)
returns void
language sql security definer set search_path = '' as $$
  delete from forum.sessions where token_hash = p_token_hash
$$;

-- What nobody needs any more. Addresses (as keyed hashes) are kept 30 days.
create or replace function forum.server_purge()
returns void
language sql security definer set search_path = '' as $$
  delete from forum.sessions where expires_at <= now() or last_seen_at < now() - interval '24 hours';
  delete from forum.sign_in_codes where expires_at < now() - interval '1 hour';
  delete from forum.rate_events where created_at < now() - interval '30 days';
  delete from forum.ip_bans where until <= now();
$$;

-- Forum names -----------------------------------------------------------------------------------

-- Names that would pass for the company or its team, whatever the separators, the letter case, a
-- number around them or digits written for letters.
create or replace function forum.handle_is_reserved(p_handle text)
returns boolean
language sql immutable set search_path = '' as $$
  with words(word, alone) as (
    -- alone: only the whole name; the others anywhere between separators ("support-team", "joe_admin").
    select unnest('{admin,admins,administrator,administrateur,administrador,root,system,sysadmin,superuser,support,helpdesk,staff,official,officiel,oficial,moderator,moderators,moderateur,moderador,mod,mods,modo,security,abuse,billing,noreply,postmaster,webmaster,hostmaster,customerservice,customersupport,techsupport}'::text[]), false
    union all
    select unnest('{help,helpcenter,team,owner,founder,ceo,sales,contact,info,legal,forum,community,anonymous,deleted,guest,null,undefined,everyone,all,here,new,settings,bot}'::text[]), true
  ), look(plain) as (select lower(p_handle)
  ), forms(form) as (
    -- As written, with digits read as letters, and with "rn" and "vv" read as "m" and "w".
    select plain from look
    union select translate(plain, '0134578', 'oieastb') from look
    union select replace(replace(translate(plain, '0134578', 'oieastb'), 'rn', 'm'), 'vv', 'w') from look
  ), whole(part) as (
    select regexp_replace(form, '[-_]', '', 'g') from forms
    union select trim(regexp_replace(form, '[-_]', '', 'g'), '0123456789') from forms
  ), pieces(part) as (
    select trim(p, '0123456789') from forms, regexp_split_to_table(form, '[-_]+') p
  )
  -- "l" and "i" look the same in capitals.
  select exists (select 1 from whole, words where translate(part, 'l', 'i') = translate(word, 'l', 'i'))
      or exists (select 1 from pieces, words where not alone and translate(part, 'l', 'i') = translate(word, 'l', 'i'))
      or exists (select 1 from whole where part ~ '(kmerh?ost|kmerhq)')
$$;

-- Null when the name is free, or the code that says why not.
create or replace function forum.server_handle_refusal(p_token_hash bytea, p_handle text)
returns text
language sql stable security definer set search_path = '' as $$
  select case
    when p_handle is null or p_handle !~ '^[A-Za-z0-9][A-Za-z0-9_-]{1,28}[A-Za-z0-9]$' then 'handle_invalid'
    -- The company's own accounts may carry its name.
    when forum.handle_is_reserved(p_handle) and not coalesce((
      select a.is_admin from forum.sessions s, forum.server_account_state(s.account_id) a where s.token_hash = p_token_hash), false) then 'handle_reserved'
    when exists (select 1 from forum.members m where lower(m.handle) = lower(p_handle)) then 'handle_taken'
  end
$$;

-- The first visit: a public name, and the community rules accepted.
create or replace function forum.server_register_member(p_token_hash bytea, p_handle text)
returns text
language plpgsql security definer set search_path = '' as $$
declare
  v_session forum.sessions;
  v_account record;
  v_refusal text;
  v_member bigint;
begin
  select * into v_session from forum.sessions s where s.token_hash = p_token_hash and s.expires_at > now();
  if not found then
    raise exception 'sign_in_required' using errcode = 'FR401';
  end if;
  select * into v_account from forum.server_account_state(v_session.account_id);
  if not found or not v_account.active then
    raise exception 'account_unavailable' using errcode = 'FR403';
  end if;
  if not v_account.email_verified then
    raise exception 'email_not_verified' using errcode = 'FR403';
  end if;
  if coalesce(forum.setting('registration_open') #>> '{}', 'true') = 'false' and not v_account.is_admin then
    raise exception 'registration_closed' using errcode = 'FR403';
  end if;
  v_refusal := forum.server_handle_refusal(p_token_hash, p_handle);
  if v_refusal is not null then
    raise exception '%', v_refusal using errcode = case when v_refusal = 'handle_invalid' then 'FR400' else 'FR409' end;
  end if;
  begin
    insert into forum.members (account_id, handle, role, language)
    values (v_session.account_id, p_handle, case when v_account.is_admin then 'admin' else 'member' end, v_account.language)
    returning id into v_member;
  exception when unique_violation then
    if exists (select 1 from forum.members m where m.account_id = v_session.account_id) then
      raise exception 'already_member' using errcode = 'FR409';
    end if;
    raise exception 'handle_taken' using errcode = 'FR409';
  end;
  insert into forum.member_preferences (member_id) values (v_member);
  insert into forum.rules_acceptances (member_id, version)
  values (v_member, coalesce((forum.setting('rules_version') #>> '{}')::integer, 1));
  update forum.sessions set member_id = v_member where account_id = v_session.account_id;
  return p_handle;
end $$;

-- The member's own settings ---------------------------------------------------------------------

create or replace function forum.accept_rules()
returns void
language plpgsql security definer set search_path = '' as $$
begin
  if forum.me() is null then
    raise exception 'sign_in_required' using errcode = 'FR401';
  end if;
  insert into forum.rules_acceptances (member_id, version)
  values (forum.me(), coalesce((forum.setting('rules_version') #>> '{}')::integer, 1))
  on conflict do nothing;
end $$;

create or replace function forum.my_settings()
returns table (bio text, avatar_path text, digest text, muted_kinds text[], topic_languages text[])
language sql stable security definer set search_path = '' as $$
  select m.bio, m.avatar_path, coalesce(p.digest, 'off'), coalesce(p.muted_kinds, '{}'), coalesce(p.topic_languages, '{}')
  from forum.members m left join forum.member_preferences p on p.member_id = m.id
  where m.id = forum.me()
$$;

create or replace function forum.save_my_settings(p_bio text, p_digest text, p_muted_kinds text[], p_topic_languages text[])
returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me bigint := forum.me();
begin
  if v_me is null then
    raise exception 'sign_in_required' using errcode = 'FR401';
  end if;
  if char_length(p_bio) > 500 or p_digest not in ('off', 'daily', 'weekly')
     or cardinality(p_muted_kinds) > 20 or cardinality(p_topic_languages) > 30 then
    raise exception 'invalid' using errcode = 'FR400';
  end if;
  -- The bio is public: it follows the same rule as a post.
  if p_bio is distinct from (select m.bio from forum.members m where m.id = v_me) then
    if not forum.can_write() then
      raise exception 'not_allowed' using errcode = 'FR403';
    end if;
    update forum.members set bio = p_bio where id = v_me;
  end if;
  insert into forum.member_preferences as p (member_id, digest, last_digest_at, muted_kinds, topic_languages)
  values (v_me, p_digest, now(), p_muted_kinds, p_topic_languages)
  on conflict (member_id) do update set
    digest = excluded.digest,
    -- A summary covers what came after it was turned on.
    last_digest_at = case when p.digest = 'off' and excluded.digest <> 'off' then now() else p.last_digest_at end,
    muted_kinds = excluded.muted_kinds, topic_languages = excluded.topic_languages, updated_at = now();
end $$;

-- E-mail summary --------------------------------------------------------------------------------

-- The next members whose summary is due, in the order of their number, with at most 10 unread
-- notifications each. Counted by UTC day, so running it twice a day sends nothing twice.
create or replace function forum.server_digest_due(p_after bigint, p_limit integer)
returns table (member_id bigint, account_id uuid, language text, digest text, last_digest_at timestamptz, items jsonb)
language sql stable security definer set search_path = '' as $$
  select m.id, m.account_id, m.language, p.digest, p.last_digest_at, i.items
  from forum.member_preferences p
  join forum.members m on m.id = p.member_id and m.state <> 'banned' and m.account_id is not null
  cross join lateral forum.server_account_state(m.account_id) a
  cross join lateral (
    select jsonb_agg(jsonb_build_object('kind', x.kind, 'actor', x.handle, 'title', x.title,
                                        'topicId', x.topic_id, 'slug', x.slug, 'position', x.position) order by x.id desc) as items
    from (
      select n.id, n.kind, actor.handle, t.title, t.id as topic_id, t.slug, o.position
      from forum.notifications n
      join forum.topics t on t.id = n.topic_id and t.state = 'published'
      left join forum.posts o on o.id = n.post_id
      left join forum.members actor on actor.id = n.actor_id
      where n.member_id = m.id and n.read_at is null and (o.id is null or o.state = 'published')
        -- Shadow banned since: only they and the staff see it.
        and t.author_id <> all (forum.hidden_authors()) and coalesce(o.author_id, 0) <> all (forum.hidden_authors())
        and not (n.kind = any (p.muted_kinds))
        and n.created_at > coalesce(p.last_digest_at, now() - case p.digest when 'weekly' then interval '7 days' else interval '1 day' end)
      order by n.id desc limit 10
    ) x
  ) i
  where p.digest <> 'off' and p.member_id > p_after
    and (p.last_digest_at is null or p.last_digest_at <
         (date_trunc('day', now() at time zone 'UTC') - case p.digest when 'weekly' then interval '6 days' else interval '0' end) at time zone 'UTC')
    and a.active and a.email_verified and i.items is not null
  order by p.member_id limit least(greatest(p_limit, 1), 200)
$$;

-- Books a summary before it is sent; false when another run took it.
create or replace function forum.server_digest_claim(p_member bigint, p_previous timestamptz, p_unsubscribe_hash bytea)
returns boolean
language plpgsql security definer set search_path = '' as $$
begin
  update forum.member_preferences p set last_digest_at = now(), unsubscribe_hash = p_unsubscribe_hash
  where p.member_id = p_member and p.digest <> 'off' and p.last_digest_at is not distinct from p_previous;
  return found;
end $$;

-- The e-mail was refused: these notifications go in the next summary.
create or replace function forum.server_digest_release(p_member bigint, p_previous timestamptz)
returns void
language sql security definer set search_path = '' as $$
  update forum.member_preferences set last_digest_at = p_previous where member_id = p_member
$$;

create or replace function forum.server_unsubscribe(p_unsubscribe_hash bytea)
returns boolean
language plpgsql security definer set search_path = '' as $$
begin
  update forum.member_preferences set digest = 'off', updated_at = now() where unsubscribe_hash = p_unsubscribe_hash;
  return found;
end $$;

-- Safety ----------------------------------------------------------------------------------------

create or replace function forum.server_safety_rules()
returns jsonb
language sql stable security definer set search_path = '' as $$
  select jsonb_build_object(
    'limits', forum.setting('limits'),
    'firstPosts', forum.setting('first_posts_to_review'),
    'words', (select coalesce(jsonb_agg(jsonb_build_object('pattern', w.pattern, 'match', w.match, 'action', w.action)), '[]')
              from (select * from forum.word_rules order by id limit 5000) w))
$$;

create or replace function forum.server_ip_banned(p_ip bytea)
returns boolean
language sql stable security definer set search_path = '' as $$
  select exists (select 1 from forum.ip_bans b where b.ip_hash = p_ip and (b.until is null or b.until > now()))
$$;

-- Counts one use of an action for a member and for an address. 0: counted. More: over a limit, wait
-- that many seconds, nothing counted. A null limit is no limit.
create or replace function forum.server_count_use(
  p_member bigint, p_ip bytea, p_action text, p_hour integer, p_day integer, p_ip_hour integer, p_ip_day integer)
returns integer
language plpgsql security definer set search_path = '' as $$
declare
  v_wait integer;
begin
  -- One request at a time per member, then per address, so parallel requests cannot pass together.
  if p_member is not null then
    perform pg_advisory_xact_lock(hashtextextended('forum.use.member.' || p_member || '.' || p_action, 0));
  end if;
  if p_ip is not null and (p_ip_hour is not null or p_ip_day is not null) then
    perform pg_advisory_xact_lock(hashtextextended('forum.use.ip.' || encode(p_ip, 'hex') || '.' || p_action, 0));
  end if;
  select max(ceil(extract(epoch from coalesce(w.oldest, now()) + w.span - now())))::integer into v_wait
  from (
    select l.span, l.most, count(e.created_at) as used, min(e.created_at) as oldest
    from (values (true, interval '1 hour', p_hour), (true, interval '1 day', p_day),
                 (false, interval '1 hour', p_ip_hour), (false, interval '1 day', p_ip_day)) l(by_member, span, most)
    left join lateral (
      (select r.created_at from forum.rate_events r
       where l.by_member and r.member_id = p_member and r.action = p_action and r.created_at > now() - l.span
       order by r.created_at desc limit l.most)
      union all
      (select r.created_at from forum.rate_events r
       where not l.by_member and r.ip_hash = p_ip and r.action = p_action and r.created_at > now() - l.span
       order by r.created_at desc limit l.most)
    ) e on true
    where l.most is not null
    group by l.by_member, l.span, l.most
  ) w where w.used >= w.most;
  if v_wait is not null then return greatest(v_wait, 1); end if;
  insert into forum.rate_events (member_id, ip_hash, action) values (p_member, p_ip, p_action);
  return 0;
end $$;

-- What the checks of a text need to know about its author.
create or replace function forum.server_author_facts(p_member bigint, p_hash bytea)
returns table (approved_posts integer, same_topic bigint, same_slug text, same_position integer, same_by_others boolean, recent text[])
language sql stable security definer set search_path = '' as $$
  select
    (select count(*)::integer from (select 1 from forum.posts p where p.author_id = p_member and p.state = 'published' limit 50) a),
    own.topic_id, own.slug, own.position,
    -- Removed ones count too: that is how the same advertisement comes back from a new account.
    exists (select 1 from forum.posts p where p.content_hash = p_hash and p.author_id <> p_member and p.created_at > now() - interval '7 days'),
    array(select left(p.body_md, 4000) from forum.posts p
          where p.author_id = p_member and p.created_at > now() - interval '1 day' and p.state <> 'deleted'
          order by p.created_at desc limit 5)
  from (select 1) one
  left join lateral (
    select p.topic_id, t.slug, p.position from forum.posts p join forum.topics t on t.id = p.topic_id
    where p.content_hash = p_hash and p.author_id = p_member and p.state <> 'deleted' and p.created_at > now() - interval '7 days'
    order by p.created_at desc limit 1) own on true
$$;

-- Rights ----------------------------------------------------------------------------------------

do $$
declare
  f regprocedure;
begin
  foreach f in array array[
    'forum.server_account_state(uuid)', 'forum.server_dashboard_session_end(uuid, uuid)', 'forum.server_sync_admin(bigint, boolean)',
    'forum.server_use_code(uuid, timestamptz)', 'forum.server_open_session(bytea, bytea, uuid, uuid, text, text)',
    'forum.server_read_session(bytea, boolean)', 'forum.server_close_session(bytea)', 'forum.server_purge()',
    'forum.handle_is_reserved(text)', 'forum.server_handle_refusal(bytea, text)', 'forum.server_register_member(bytea, text)',
    'forum.accept_rules()', 'forum.my_settings()', 'forum.save_my_settings(text, text, text[], text[])',
    'forum.server_digest_due(bigint, integer)', 'forum.server_digest_claim(bigint, timestamptz, bytea)',
    'forum.server_digest_release(bigint, timestamptz)', 'forum.server_unsubscribe(bytea)',
    'forum.server_safety_rules()', 'forum.server_ip_banned(bytea)',
    'forum.server_count_use(bigint, bytea, text, integer, integer, integer, integer)', 'forum.server_author_facts(bigint, bytea)'
  ]::regprocedure[] loop
    execute format('revoke all on function %s from public', f);
    -- These two are used inside the functions above only.
    if f not in ('forum.server_dashboard_session_end(uuid, uuid)'::regprocedure, 'forum.server_sync_admin(bigint, boolean)'::regprocedure) then
      execute format('grant execute on function %s to forum_app', f);
    end if;
  end loop;
end $$;
