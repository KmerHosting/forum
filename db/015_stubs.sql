-- Development only, removed at integration: placeholders of the functions other parts own, so each
-- part can be tested before the others are merged. The real definitions come in later files.
create or replace function forum.set_post_state(p_post bigint, p_state text) returns void language sql as $$
  update forum.posts set state = p_state where id = p_post $$;
create or replace function forum.server_account_state(p_account uuid) returns table (email_verified boolean, active boolean, is_admin boolean, language text) language sql as $$
  select u.email_verified_at is not null, u.status = 'active', u.role = 'admin', u.preferred_language from public.dashboard_users u where u.id = p_account $$;
