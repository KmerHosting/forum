-- Local databases only (db/test/reset.sh): a dashboard session for POST /auth/dev, which works only
-- with FORUM_INSECURE_LOCAL=1. The account is created when it does not exist.
create or replace function forum.dev_dashboard_session(p_account uuid, p_aal text) returns uuid
language sql security definer set search_path = pg_catalog, pg_temp as $$
  insert into public.dashboard_users (id, email, full_name, email_verified_at)
  values (p_account, p_account || '@example.test', 'Local account', now()) on conflict (id) do nothing;
  insert into auth.sessions (id, user_id, aal) values (gen_random_uuid(), p_account, p_aal) returning id
$$;
grant execute on function forum.dev_dashboard_session(uuid, text) to forum_app;
revoke execute on function forum.dev_dashboard_session(uuid, text) from public;
