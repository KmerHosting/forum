-- Development only, removed at integration: placeholders of the functions other parts own, so each
-- part can be tested before the others are merged. The real definitions come in later files.
create or replace function forum.staff_log(p_action text, p_target_type text, p_target_id text, p_reason text, p_before jsonb, p_after jsonb) returns void language sql as $$
  insert into forum.staff_audit_log (action, target_type, target_id, reason, before, after) values (p_action, p_target_type, p_target_id, coalesce(p_reason, ''), p_before, p_after) $$;
create or replace function forum.notify_post(p_post bigint) returns bigint[] language sql as $$ select '{}'::bigint[] $$;
create or replace function forum.set_post_state(p_post bigint, p_state text) returns void language sql as $$
  update forum.posts set state = p_state where id = p_post $$;
create or replace function forum.server_account_state(p_account uuid) returns table (email_verified boolean, active boolean, is_admin boolean, language text) language sql as $$
  select u.email_verified_at is not null, u.status = 'active', u.role = 'admin', u.preferred_language from public.dashboard_users u where u.id = p_account $$;
