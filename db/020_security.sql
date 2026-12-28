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

-- Staff rights need the second step at sign-in; without it staff are plain members.
create or replace function forum.my_role() returns text
language sql stable security definer set search_path = '' as $$
  select case when m.role = 'member' or current_setting('forum.aal2', true) = '1' then m.role else 'member' end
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

create or replace function forum.setting(p_key text) returns jsonb
language sql stable security definer set search_path = '' as $$
  select s.value from forum.settings s where s.key = p_key
$$;

create or replace function forum.can_write() returns boolean
language sql stable security definer set search_path = '' as $$
  select exists (
    select 1 from forum.members m
    where m.id = forum.me() and m.state = 'active'
      and exists (select 1 from forum.rules_acceptances r where r.member_id = m.id
                  and r.version >= coalesce((forum.setting('rules_version') #>> '{}')::integer, 1)))
$$;

-- A1: visibility helpers, policies and grants follow here.

revoke execute on all functions in schema forum from public;
