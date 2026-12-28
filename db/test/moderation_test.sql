-- Staff functions: who may call them and what they do. Run on a database of db/test/reset.sh:
--   psql -h 127.0.0.1 -p 55432 -U supabase_admin -d forum_<name> -v ON_ERROR_STOP=1 -f db/test/moderation_test.sql
-- Everything is rolled back.
\set QUIET on
begin;
create schema forum_test;
grant usage on schema forum_test to forum_app;

create function forum_test.act(p_handle text, p_aal2 boolean default true) returns void language sql as $$
  select set_config('forum.member_id', coalesce((select m.id::text from forum.members m where m.handle = p_handle), ''), true),
         set_config('forum.aal2', case when p_aal2 then '1' else '' end, true) $$;
-- The refusal of a call, or 'ok'. As forum_app, like the server.
create function forum_test.try(p_call text) returns text language plpgsql as $$
begin
  set local role forum_app;
  begin
    execute p_call;
  exception when others then
    reset role;
    return case when sqlstate like 'FR%' then sqlerrm else sqlstate || ' ' || sqlerrm end;
  end;
  reset role;
  return 'ok';
end $$;
create function forum_test.is(p_got anyelement, p_wanted anyelement, p_what text) returns void language plpgsql as $$
begin
  if p_got is distinct from p_wanted then raise exception '%: got %, wanted %', p_what, p_got, p_wanted; end if;
end $$;
create function forum_test.sees(p_call text) returns jsonb language plpgsql as $$
declare v jsonb;
begin
  set local role forum_app; execute 'select ' || p_call into v; reset role; return v;
end $$;

insert into forum.members (handle, account_id, role, created_at) select h, gen_random_uuid(), r, now() - interval '100 days'
from (values ('t-ann', 'member'), ('t-bob', 'member'), ('t-cat', 'member'), ('t-dan', 'member'), ('t-eve', 'member'),
  ('t-mod', 'moderator'), ('t-mod2', 'moderator'), ('t-boss', 'admin'), ('t-boss2', 'admin')) v(h, r);
insert into forum.rules_acceptances (member_id, version) select id, 1 from forum.members where handle like 't-%';
insert into forum.categories (slug, name, topic_kinds) values ('t-help', 'Help', '{question,discussion}'), ('t-ideas', 'Ideas', '{idea}'), ('t-old', 'Old', '{question}');
update forum.categories set is_archived = true where slug = 't-old';

create function forum_test.topic(p_author text, p_title text, p_replies integer, p_state text default 'published') returns bigint language plpgsql as $$
declare v_topic bigint; v_post bigint; v_author bigint := (select id from forum.members where handle = p_author);
begin
  insert into forum.topics (category_id, author_id, title, slug, state, created_at) values ((select id from forum.categories where slug = 't-help'), v_author, p_title, 's', p_state, now() - interval '3 hours') returning id into v_topic;
  insert into forum.posts (topic_id, author_id, position, body_md, body_html, state, created_at) values (v_topic, v_author, 1, p_title || ' text', '<p>x</p>', p_state, now() - interval '3 hours') returning id into v_post;
  update forum.topics set first_post_id = v_post where id = v_topic;
  insert into forum.posts (topic_id, author_id, position, body_md, body_html, created_at)
    select v_topic, (select id from forum.members where handle = 't-bob'), n + 1, 'Reply ' || n, '<p>r</p>', now() - interval '2 hours' + n * interval '1 minute' from generate_series(1, p_replies) n;
  return v_topic;
end $$;
create function forum_test.post(p_topic bigint, p_position integer) returns bigint language sql as $$ select id from forum.posts where topic_id = p_topic and position = p_position $$;

-- 1. Every staff function, as each kind of visitor ------------------------------------------------
do $$
declare
  v_call record; v_name text;
begin
  for v_call in select * from (values
    ('forum.staff_overview()', 'moderator'), ('forum.staff_reviews(null)', 'moderator'), ('forum.staff_reports(''open'', null)', 'moderator'),
    ('forum.staff_members('''', ''all'', 1)', 'moderator'), ('forum.staff_member(''t-ann'')', 'moderator'), ('forum.staff_topic(0)', 'moderator'),
    ('forum.staff_categories()', 'moderator'), ('forum.staff_tags('''', 1)', 'moderator'), ('forum.staff_word_rules(null)', 'moderator'),
    ('forum.staff_addresses()', 'moderator'), ('forum.staff_audit(null, null, null, null)', 'moderator'), ('forum.staff_settings()', 'admin'),
    ('forum.staff_approve_post(0)', 'moderator'), ('forum.staff_reject_post(0, ''reason'')', 'moderator'), ('forum.staff_handle_reports(0, ''dismissed'', false, '''')', 'moderator'),
    ('forum.staff_sanction(''nobody-here'', ''ban'', null, ''reason'')', 'moderator'), ('forum.staff_lift_sanction(0, ''reason'')', 'moderator'),
    ('forum.staff_set_role(''nobody-here'', ''moderator'')', 'admin'), ('forum.staff_set_topic(0, true, null, '''')', 'moderator'),
    ('forum.staff_move_topic(0, ''t-help'', null, '''')', 'moderator'), ('forum.staff_merge_topics(0, 1, '''')', 'moderator'),
    ('forum.staff_split_topic(0, ''{2}'', ''A new title'', ''s'', ''t-help'', ''question'', '''')', 'moderator'),
    ('forum.staff_save_category(0, null, ''Name'', '''', ''Forum'', null, ''{question}'', ''member'', null, false)', 'admin'),
    ('forum.staff_order_categories(''{x}'')', 'admin'), ('forum.staff_archive_category(0, true)', 'admin'),
    ('forum.staff_add_word_rule(''casino'', ''word'', ''hold'')', 'moderator'), ('forum.staff_remove_word_rule(0)', 'moderator'),
    ('forum.staff_rename_tag(''nope'', ''nope2'')', 'moderator'), ('forum.staff_block_tag(''nope'', true)', 'moderator'),
    ('forum.staff_save_setting(''first_posts_to_review'', ''3'')', 'admin'), ('forum.staff_post_address(0)', 'moderator'),
    ('forum.staff_ban_address(0, 7, ''reason'')', 'moderator'), ('forum.staff_lift_address(''x'', ''reason'')', 'moderator')) v(call, needs)
  loop
    v_name := split_part(v_call.call, '(', 1);
    perform forum_test.act(null), forum_test.is(forum_test.try('select ' || v_call.call), 'sign_in_required', v_name || ' as a visitor');
    perform forum_test.act('t-ann'), forum_test.is(forum_test.try('select ' || v_call.call), 'not_allowed', v_name || ' as a member');
    perform forum_test.act('t-mod', false), forum_test.is(forum_test.try('select ' || v_call.call), case v_call.needs when 'admin' then 'not_allowed' else 'mfa_required' end, v_name || ' as a moderator without the second step');
    perform forum_test.act('t-boss', false), forum_test.is(forum_test.try('select ' || v_call.call), 'mfa_required', v_name || ' as an administrator without the second step');
    perform forum_test.act('t-mod');
    if v_call.needs = 'admin' then
      perform forum_test.is(forum_test.try('select ' || v_call.call), 'not_allowed', v_name || ' as a moderator');
    else
      perform forum_test.is(forum_test.try('select ' || v_call.call) in ('ok', 'not_found', 'conflict', 'address_unknown'), true, v_name || ' as a moderator: ' || forum_test.try('select ' || v_call.call));
    end if;
    perform forum_test.act('t-boss');
    perform forum_test.is(forum_test.try('select ' || v_call.call) in ('ok', 'not_found', 'conflict', 'address_unknown'), true, v_name || ' as an administrator: ' || forum_test.try('select ' || v_call.call));
  end loop;
end $$;

-- Every function named staff_* is in the list above or closed to the server.
do $$
declare v text;
begin
  select string_agg(p.proname, ', ') into v from pg_proc p where p.pronamespace = 'forum'::regnamespace and p.proname like 'staff\_%' and p.proname <> 'staff_log'
    and has_function_privilege('forum_app', p.oid, 'execute') and position('staff_require' in p.prosrc) = 0;
  perform forum_test.is(v, null, 'staff functions the server can call without a check');
  select string_agg(p.proname, ', ') into v from pg_proc p where p.pronamespace = 'forum'::regnamespace
    and p.proname in ('staff_author', 'staff_post', 'staff_target', 'apply_sanctions', 'close_reports', 'post_address', 'set_post_state', 'staff_notify') and has_function_privilege('forum_app', p.oid, 'execute')
    and p.proname <> 'set_post_state';
  perform forum_test.is(v, null, 'internal functions the server can call');
end $$;

-- A suspended moderator has no staff right.
do $$ begin
  update forum.members set state = 'suspended' where handle = 't-mod2';
  perform forum_test.act('t-mod2'), forum_test.is(forum_test.try('select forum.staff_reviews(null)'), 'not_allowed', 'a suspended moderator');
  update forum.members set state = 'active' where handle = 't-mod2';
end $$;

-- 2. Reports --------------------------------------------------------------------------------------
do $$
declare v_topic bigint := forum_test.topic('t-ann', 'A topic about reports', 3); v_post bigint := forum_test.post(v_topic, 2); v_state text; v_mods bigint;
begin
  update forum.members set trust_level = 1 where handle in ('t-ann', 't-cat', 't-dan', 't-eve');
  perform forum_test.act(null), forum_test.is(forum_test.try(format('select forum.report_post(%s, ''spam'', '''')', v_post)), 'sign_in_required', 'a visitor reports');
  perform forum_test.act('t-bob'), forum_test.is(forum_test.try(format('select forum.report_post(%s, ''spam'', '''')', v_post)), 'own_content', 'reporting oneself');
  perform forum_test.act('t-cat'), forum_test.is(forum_test.try(format('select forum.report_post(%s, ''nonsense'', '''')', v_post)), 'invalid', 'an unknown reason');
  perform forum_test.is(forum_test.try(format('select forum.report_post(%s, ''other'', '''')', v_post)), 'invalid', '"other" without a word');
  perform forum_test.is(forum_test.try(format('select forum.report_post(%s, ''spam'', '''')', v_post)), 'ok', 'a report');
  perform forum_test.is(forum_test.try(format('select forum.report_post(%s, ''spam'', '''')', v_post)), 'ok', 'the same report again');
  perform forum_test.is((select count(*) from forum.reports where post_id = v_post), 1::bigint, 'one report per person');
  perform forum_test.act('t-dan'), forum_test.try(format('select forum.report_post(%s, ''fraud'', '''')', v_post));
  -- A new member's report is kept but does not count towards the hold.
  update forum.members set trust_level = 0 where handle = 't-eve';
  perform forum_test.act('t-eve'), forum_test.try(format('select forum.report_post(%s, ''spam'', '''')', v_post));
  perform forum_test.is((select state from forum.posts where id = v_post), 'published', 'two trusted reports and one of a new member');
  perform forum_test.act('t-ann'), forum_test.try(format('select forum.report_post(%s, ''spam'', '''')', v_post));
  perform forum_test.is((select state from forum.posts where id = v_post), 'held', 'three trusted reports hold the post');
  perform forum_test.is((select reasons from forum.review_queue where post_id = v_post and state = 'open'), '{reports}', 'the reason of the hold');
  -- Dismissed: the post comes back, everyone who reported is told, and cannot report the same text again.
  perform forum_test.act('t-mod'), forum_test.is(forum_test.try(format('select forum.staff_handle_reports(%s, ''dismissed'', false, '''')', v_post)), 'ok', 'dismissing');
  perform forum_test.is((select state from forum.posts where id = v_post), 'published', 'the post after a dismissal');
  perform forum_test.is((select count(*) from forum.notifications where post_id = v_post and kind = 'report_handled' and data ->> 'outcome' = 'dismissed'), 4::bigint, 'the reporters are told');
  perform forum_test.is((select actor_id from forum.notifications where post_id = v_post and kind = 'report_handled' limit 1), null::bigint, 'the notification does not name the moderator');
  perform forum_test.act('t-cat'), forum_test.is(forum_test.try(format('select forum.report_post(%s, ''spam'', '''')', v_post)), 'ok', 'reporting after a dismissal');
  perform forum_test.is((select count(*) from forum.reports where post_id = v_post and state = 'open'), 0::bigint, 'no new report of a text already judged');
  update forum.posts set edited_at = now() + interval '1 second' where id = v_post;
  perform forum_test.try(format('select forum.report_post(%s, ''spam'', '''')', v_post));
  perform forum_test.is((select count(*) from forum.reports where post_id = v_post and state = 'open'), 1::bigint, 'an edited text may be reported again');
  -- Resolved with removal: a reason is needed, the author is told.
  perform forum_test.act('t-mod'), forum_test.is(forum_test.try(format('select forum.staff_handle_reports(%s, ''resolved'', true, '''')', v_post)), 'reason_required', 'removing without a reason');
  perform forum_test.is(forum_test.try(format('select forum.staff_handle_reports(%s, ''resolved'', true, ''Advertising'')', v_post)), 'ok', 'removing');
  perform forum_test.is((select state from forum.posts where id = v_post), 'deleted', 'the removed post');
  perform forum_test.is((select data ->> 'reason' from forum.notifications where post_id = v_post and kind = 'post_rejected'), 'Advertising', 'the author knows why');
  perform forum_test.is(forum_test.try(format('select forum.staff_handle_reports(%s, ''dismissed'', false, '''')', v_post)), 'conflict', 'nothing left to handle');
  perform forum_test.is((select count(*) from forum.staff_audit_log where target_id = v_post::text and action in ('report.dismiss', 'report.resolve') and actor_id = (select id from forum.members where handle = 't-mod')), 2::bigint, 'the audit log');
  -- A post of the staff is never held by reports alone.
  insert into forum.posts (topic_id, author_id, position, body_md, body_html) values (v_topic, (select id from forum.members where handle = 't-mod2'), 50, 'staff', '<p>s</p>') returning id into v_mods;
  update forum.members set trust_level = 1 where handle in ('t-ann', 't-cat', 't-dan');
  perform forum_test.act(h), forum_test.try(format('select forum.report_post(%s, ''spam'', '''')', v_mods)) from unnest('{t-ann,t-cat,t-dan}'::text[]) h;
  perform forum_test.is((select state from forum.posts where id = v_mods), 'published', 'a post of the staff with three reports');
end $$;

-- 3. Review queue ---------------------------------------------------------------------------------
do $$
declare v_topic bigint := forum_test.topic('t-ann', 'A held topic to approve', 0, 'held'); v_post bigint := forum_test.post(v_topic, 1);
  v_other bigint := forum_test.topic('t-ann', 'A held topic to reject', 0, 'held'); v_bad bigint := forum_test.post(v_other, 1); v_json jsonb;
begin
  insert into forum.review_queue (post_id, reasons) values (v_post, '{first_posts}'), (v_bad, '{links,words}');
  perform forum_test.act('t-mod');
  v_json := forum_test.sees('forum.staff_reviews(null)');
  perform forum_test.is(v_json -> 'items' -> 0 -> 'author' ->> 'handle', 't-ann', 'the queue shows the author');
  perform forum_test.is(v_json::text ~ '(account|email|ip_hash)', false, 'the queue shows nothing private');
  perform forum_test.is(forum_test.try(format('select forum.staff_approve_post(%s)', v_post)), 'ok', 'approving');
  perform forum_test.is((select state from forum.topics where id = v_topic), 'published', 'the topic is public');
  perform forum_test.is((select state from forum.review_queue where post_id = v_post), 'approved', 'the queue line');
  perform forum_test.is((select kind from forum.notifications where post_id = v_post), 'post_approved', 'the author is told');
  perform forum_test.is(forum_test.try(format('select forum.staff_approve_post(%s)', v_post)), 'conflict', 'approving twice');
  perform forum_test.is(forum_test.try(format('select forum.staff_reject_post(%s, '' '')', v_bad)), 'reason_required', 'rejecting without a reason');
  perform forum_test.is(forum_test.try(format('select forum.staff_reject_post(%s, ''Too many links'')', v_bad)), 'ok', 'rejecting');
  perform forum_test.is((select state from forum.posts where id = v_bad), 'held', 'the author keeps the post');
  perform forum_test.is((select data ->> 'reason' from forum.notifications where post_id = v_bad), 'Too many links', 'the reason for the author');
  perform forum_test.is((select count(*) from forum.review_queue where post_id = v_bad and state = 'open'), 0::bigint, 'it left the queue');
  update forum.posts set body_md = 'Corrected' where id = v_bad;
  perform forum_test.is((select reasons from forum.review_queue where post_id = v_bad and state = 'open'), '{links,words}', 'a corrected text waits again');
end $$;

-- 4. Sanctions ------------------------------------------------------------------------------------
do $$
declare v_bob bigint := (select id from forum.members where handle = 't-bob');
begin
  insert into forum.sessions (token_hash, member_id, account_id, auth_session_id, csrf_token, expires_at) values ('\x01', v_bob, gen_random_uuid(), gen_random_uuid(), 'x', now() + interval '1 day');
  perform forum_test.act('t-mod');
  perform forum_test.is(forum_test.try('select forum.staff_sanction(''t-mod'', ''ban'', null, ''reason'')'), 'not_allowed', 'oneself');
  perform forum_test.is(forum_test.try('select forum.staff_sanction(''t-mod2'', ''ban'', null, ''reason'')'), 'not_allowed', 'a moderator by a moderator');
  perform forum_test.is(forum_test.try('select forum.staff_sanction(''t-boss'', ''ban'', null, ''reason'')'), 'not_allowed', 'an administrator by a moderator');
  perform forum_test.is(forum_test.try('select forum.staff_sanction(''t-bob'', ''suspension'', null, ''reason'')'), 'invalid', 'a suspension without an end');
  perform forum_test.is(forum_test.try('select forum.staff_sanction(''t-bob'', ''suspension'', now() - interval ''1 day'', ''reason'')'), 'invalid', 'an end in the past');
  perform forum_test.is(forum_test.try('select forum.staff_sanction(''T-Bob'', ''suspension'', now() + interval ''1 day'', ''Insults'')'), 'ok', 'a suspension');
  perform forum_test.is((select state from forum.members where id = v_bob), 'suspended', 'the state');
  perform forum_test.is((select count(*) from forum.sessions where member_id = v_bob), 1::bigint, 'a suspended member stays signed in');
  perform forum_test.is(forum_test.try('select forum.staff_sanction(''t-bob'', ''shadow_ban'', null, ''Spam ring'')'), 'ok', 'a shadow ban');
  perform forum_test.is((select shadow_banned from forum.members where id = v_bob), true, 'the shadow ban');
  perform forum_test.is((select count(*) from forum.notifications where member_id = v_bob and kind = 'sanction'), 1::bigint, 'only the suspension is announced');
  perform forum_test.is(forum_test.try('select forum.staff_sanction(''t-bob'', ''ban'', null, ''Fraud'')'), 'ok', 'a ban');
  perform forum_test.is((select state from forum.members where id = v_bob), 'banned', 'the state after a ban');
  perform forum_test.is((select count(*) from forum.sessions where member_id = v_bob), 0::bigint, 'a ban closes the sessions');
  -- Lifting the ban leaves the suspension that still runs.
  perform forum_test.is(forum_test.try(format('select forum.staff_lift_sanction(%s, ''Mistake'')', (select id from forum.sanctions where member_id = v_bob and kind = 'ban'))), 'ok', 'lifting');
  perform forum_test.is((select state from forum.members where id = v_bob), 'suspended', 'the suspension still runs');
  perform forum_test.is(forum_test.try(format('select forum.staff_lift_sanction(%s, ''Again'')', (select id from forum.sanctions where member_id = v_bob and kind = 'ban'))), 'conflict', 'lifting twice');
  -- The end date: only the suspension has one.
  update forum.sanctions set until = now() - interval '1 minute' where member_id = v_bob and kind = 'suspension';
  perform forum_test.act(null);
  perform forum_test.is(forum_test.try('select forum.server_expire_sanctions()'), 'ok', 'expiry');
  perform forum_test.is((select state || shadow_banned from forum.members where id = v_bob), 'activetrue', 'after the end of the suspension');
  -- Administrators: moderators yes, other administrators no.
  perform forum_test.act('t-boss');
  perform forum_test.is(forum_test.try('select forum.staff_sanction(''t-boss2'', ''ban'', null, ''reason'')'), 'not_allowed', 'an administrator by an administrator');
  perform forum_test.is(forum_test.try('select forum.staff_sanction(''t-mod2'', ''suspension'', now() + interval ''1 day'', ''reason'')'), 'ok', 'a moderator by an administrator');
  perform forum_test.is(forum_test.try(format('select forum.staff_lift_sanction(%s, ''Mistake'')', (select max(id) from forum.sanctions))), 'ok', 'and back');
  -- Roles.
  perform forum_test.is(forum_test.try('select forum.staff_set_role(''t-cat'', ''admin'')'), 'invalid', 'naming an administrator');
  perform forum_test.is(forum_test.try('select forum.staff_set_role(''t-boss2'', ''member'')'), 'not_allowed', 'removing an administrator');
  perform forum_test.is(forum_test.try('select forum.staff_set_role(''t-bob'', ''moderator'')'), 'conflict', 'naming a shadow banned member');
  perform forum_test.is(forum_test.try('select forum.staff_set_role(''t-cat'', ''moderator'')'), 'ok', 'naming a moderator');
  perform forum_test.is((select role || trust_level from forum.members where handle = 't-cat'), 'moderator4', 'the new moderator');
  perform forum_test.try('select forum.staff_set_role(''t-cat'', ''member'')');
  perform forum_test.is((select role || (trust_level < 4) from forum.members where handle = 't-cat'), 'membertrue', 'a member again');
  perform forum_test.is((select array_agg(distinct action order by action) from forum.staff_audit_log where target_type = 'member'), '{member.ban,member.lift,member.role,member.shadow_ban,member.suspension}', 'the audit log');
  update forum.sanctions set lifted_at = now() where member_id = v_bob; update forum.members set shadow_banned = false where id = v_bob;
end $$;

-- 5. Topic tools ----------------------------------------------------------------------------------
do $$
declare v_a bigint := forum_test.topic('t-ann', 'The first of two topics', 3); v_b bigint := forum_test.topic('t-dan', 'The second of two topics', 2); v_c bigint; v_new bigint; v_n bigint;
begin
  perform forum_test.act('t-mod');
  perform forum_test.is(forum_test.try(format('select forum.staff_set_topic(%s, true, true, '''')', v_a)), 'ok', 'pin and lock');
  perform forum_test.is((select is_pinned and is_locked from forum.topics where id = v_a), true, 'pinned and locked');
  perform forum_test.is((select count(*) from forum.staff_audit_log where target_id = v_a::text and target_type = 'topic'), 2::bigint, 'one line for each');
  perform forum_test.try(format('select forum.staff_set_topic(%s, null, false, '''')', v_a));
  perform forum_test.is((select is_pinned and not is_locked from forum.topics where id = v_a), true, 'null leaves the pin');
  perform forum_test.is(forum_test.try(format('select forum.staff_move_topic(%s, ''t-old'', null, '''')', v_a)), 'category_closed', 'moving to an archived category');
  perform forum_test.is(forum_test.try(format('select forum.staff_move_topic(%s, ''t-ideas'', null, '''')', v_a)), 'kind_not_allowed', 'moving a question among the ideas');
  perform forum_test.is(forum_test.try(format('select forum.staff_move_topic(%s, ''t-ideas'', ''idea'', '''')', v_a)), 'ok', 'moving as an idea');
  perform forum_test.is((select kind || idea_status from forum.topics where id = v_a), 'ideaopen', 'the idea');
  perform forum_test.try(format('select forum.staff_move_topic(%s, ''t-help'', ''question'', '''')', v_a));
  -- Merge: b goes at the end of a.
  insert into forum.bookmarks (member_id, topic_id) select id, v_b from forum.members where handle = 't-cat';
  insert into forum.follows (member_id, target_type, target_id) select id, 'topic', t from forum.members, unnest(array[v_a, v_b]) t where handle = 't-cat';
  perform forum_test.is(forum_test.try(format('select forum.staff_merge_topics(%s, %s, '''')', v_a, v_a)), 'invalid', 'merging a topic into itself');
  perform forum_test.is(forum_test.try(format('select forum.staff_merge_topics(%s, %s, ''Same question'')', v_b, v_a)), 'ok', 'merging');
  perform forum_test.is((select array_agg(position order by position) from forum.posts where topic_id = v_a), '{1,2,3,4,5,6,7}', 'the positions');
  perform forum_test.is((select author_id from forum.posts where topic_id = v_a and position = 5), (select id from forum.members where handle = 't-dan'), 'the old topic opens the added part');
  perform forum_test.is((select state || merged_into from forum.topics where id = v_b), 'merged' || v_a, 'the old topic');
  perform forum_test.is((select count(*) from forum.bookmarks where topic_id = v_a) + (select count(*) from forum.follows f join forum.members m on m.id = f.member_id where f.target_id = v_a and m.handle = 't-cat'), 2::bigint, 'bookmarks and follows moved');
  -- A chain leads straight to the end.
  v_c := forum_test.topic('t-ann', 'The third topic of all', 0);
  perform forum_test.try(format('select forum.staff_merge_topics(%s, %s, '''')', v_a, v_c));
  perform forum_test.is((select merged_into from forum.topics where id = v_b), v_c, 'an older merge');
  perform forum_test.is(forum_test.try(format('select forum.staff_merge_topics(%s, %s, '''')', v_a, v_c)), 'conflict', 'merging a merged topic');
  -- Split: two replies leave for a topic of their own.
  update forum.topics set solution_post_id = forum_test.post(v_c, 3) where id = v_c;
  update forum.posts set reply_to_post_id = forum_test.post(v_c, 3) where topic_id = v_c and position in (4, 5);
  perform forum_test.is(forum_test.try(format('select forum.staff_split_topic(%s, ''{1,2}'', ''A new subject'', ''s'', ''t-help'', ''question'', '''')', v_c)), 'invalid', 'splitting the topic''s own text');
  perform forum_test.is(forum_test.try(format('select forum.staff_split_topic(%s, ''{3,99}'', ''A new subject'', ''s'', ''t-help'', ''question'', '''')', v_c)), 'conflict', 'a reply that does not exist');
  select count(*) into v_n from forum.posts where topic_id = v_c;
  perform forum_test.is(forum_test.try(format('select forum.staff_split_topic(%s, ''{4,3}'', ''A new subject'', ''s'', ''t-help'', ''question'', ''Other subject'')', v_c)), 'ok', 'splitting');
  select max(id) into v_new from forum.topics;
  perform forum_test.is((select array_agg(position order by position) from forum.posts where topic_id = v_new), '{1,2}', 'the new topic');
  perform forum_test.is((select first_post_id from forum.topics where id = v_new), forum_test.post(v_new, 1), 'its text');
  perform forum_test.is((select count(*) from forum.posts where topic_id = v_c), v_n - 2, 'what stays');
  perform forum_test.is((select solution_post_id from forum.topics where id = v_c), null::bigint, 'the answer that left');
  perform forum_test.is((select reply_to_post_id from forum.posts where topic_id = v_new and position = 2), forum_test.post(v_new, 1), 'an answer inside the new topic');
  perform forum_test.is((select reply_to_post_id from forum.posts where topic_id = v_c and position = 5), null::bigint, 'an answer to a reply that left');
  -- With the counters of db/030: every number is what a fresh count gives.
  if to_regprocedure('forum.recount_topics(bigint[])') is not null then
    perform forum_test.is((select count(*) from forum.topics t where t.id in (v_a, v_b, v_c, v_new) and t.reply_count <> (select count(*) from forum.posts p where p.topic_id = t.id and p.position > 1 and p.state = 'published')), 0::bigint, 'the replies of each topic');
    perform forum_test.is((select count(*) from forum.members m where m.handle like 't-%' and m.post_count <> (select count(*) from forum.posts p join forum.topics t on t.id = p.topic_id and t.state = 'published' where p.author_id = m.id and p.position > 1 and p.state = 'published')), 0::bigint, 'the replies of each member');
    perform forum_test.is((select count(*) from forum.members m where m.handle like 't-%' and m.topic_count <> (select count(*) from forum.topics t where t.author_id = m.id and t.state = 'published')), 0::bigint, 'the topics of each member');
    perform forum_test.is((select count(*) from forum.categories c where c.slug like 't-%' and c.topic_count <> (select count(*) from forum.topics t where t.category_id = c.id and t.state = 'published')), 0::bigint, 'the topics of each category');
  end if;
end $$;

-- 6. Administration -------------------------------------------------------------------------------
do $$
declare v_id bigint; v_topic bigint := forum_test.topic('t-ann', 'A topic with some tags', 1); v_slugs text[];
begin
  perform forum_test.act('t-boss');
  perform forum_test.is(forum_test.try($q$select forum.staff_save_category(null, 'Bad Slug', 'Name', '', 'Forum', null, '{question}', 'member', null, false)$q$), 'invalid', 'an invalid address');
  perform forum_test.is(forum_test.try($q$select forum.staff_save_category(null, 't-new', 'Name', '', 'Forum', null, '{question,nothing}', 'member', null, false)$q$), 'invalid', 'an unknown type');
  perform forum_test.is(forum_test.try($q$select forum.staff_save_category(null, 't-new', 'Name', '', 'Forum', null, '{question}', 'member', 'https://example.com/', false)$q$), 'invalid', 'documentation elsewhere');
  perform forum_test.is(forum_test.try($q$select forum.staff_save_category(null, 't-new', 'Name', '', 'Forum', 't-help', '{question}', 'member', 'https://docs.kmerhosting.com/vps', false)$q$), 'ok', 'a new category');
  select id into v_id from forum.categories where slug = 't-new';
  perform forum_test.is(forum_test.try($q$select forum.staff_save_category(null, 't-new', 'Name', '', 'Forum', null, '{question}', 'member', null, false)$q$), 'conflict', 'the same address');
  perform forum_test.is(forum_test.try($q$select forum.staff_save_category(null, 't-deep', 'Name', '', 'Forum', 't-new', '{question}', 'member', null, false)$q$), 'invalid', 'a third level');
  perform forum_test.is(forum_test.try(format($q$select forum.staff_save_category(%s, 'ignored', 'Renamed', '', 'Forum', null, '{discussion}', 'moderator', null, true)$q$, v_id)), 'ok', 'an update');
  perform forum_test.is((select slug || name || post_role from forum.categories where id = v_id), 't-newRenamedmoderator', 'the address stays');
  select array_agg(slug order by slug) into v_slugs from forum.categories;
  perform forum_test.is(forum_test.try(format('select forum.staff_order_categories(%L)', v_slugs)), 'ok', 'the order');
  perform forum_test.is((select array_agg(slug order by position) from forum.categories), v_slugs, 'the new order');
  perform forum_test.is(forum_test.try('select forum.staff_order_categories(''{t-help}'')'), 'conflict', 'an order that forgets some');
  perform forum_test.is(forum_test.try(format('select forum.staff_archive_category(%s, true)', v_id)), 'ok', 'archiving');
  perform forum_test.is((select is_archived from forum.categories where id = v_id), true, 'archived');
  -- Settings.
  perform forum_test.is(forum_test.try($q$select forum.staff_save_setting('first_posts_to_review', '"2"')$q$), 'invalid', 'a text for a number');
  perform forum_test.is(forum_test.try($q$select forum.staff_save_setting('first_posts_to_review', '2.5')$q$), 'invalid', 'half a post');
  perform forum_test.is(forum_test.try($q$select forum.staff_save_setting('import_open', 'true')$q$), 'invalid', 'opening the import');
  perform forum_test.is(forum_test.try($q$select forum.staff_save_setting('rules_version', '2')$q$), 'ok', 'new rules');
  perform forum_test.is(forum_test.try($q$select forum.staff_save_setting('rules_version', '1')$q$), 'invalid', 'older rules');
  perform forum_test.is(forum_test.try($q$select forum.staff_save_setting('trust', '{"1":{"posts":3},"2":{},"3":{},"report_days":90}')$q$), 'invalid', 'incomplete levels');
  perform forum_test.is(forum_test.try(format('select forum.staff_save_setting(%L, %L)', k, v)), 'invalid', k || ' as ' || v) from unnest('{trust,reputation,limits}'::text[]) k, unnest(array['5', '[]', 'null', '"x"']) v;
  perform forum_test.is(forum_test.try(format('select forum.staff_save_setting(''trust'', %L)', jsonb_set(forum.setting('trust'), '{1,posts}', '5'))), 'ok', 'the levels');
  perform forum_test.is(forum_test.try(format('select forum.staff_save_setting(''reputation'', %L)', jsonb_set(forum.setting('reputation'), '{vote_down}', '5'))), 'invalid', 'points for a vote down');
  perform forum_test.is(forum_test.try($q$select forum.staff_save_setting('limits', '{"topic":{"day":[3,10,30,50,500],"ipDay":50},"links":[1,3,10,null,null]}')$q$), 'ok', 'the limits');
  perform forum_test.is(forum_test.try($q$select forum.staff_save_setting('limits', '{"topic":{"day":[3,10,30,50]}}')$q$), 'invalid', 'a level without a limit');
  perform forum_test.is(forum_test.try($q$select forum.staff_save_setting('limits', '{"topic":{"day":[3,10,30,50,null]}}')$q$), 'invalid', 'topics without a limit');
  perform forum_test.is(forum_test.try($q$select forum.staff_save_setting('limits', '{"topic":[]}')$q$), 'invalid', 'a list for a limit');
  -- Tags.
  perform forum_test.act('t-mod');
  insert into forum.tags (slug) values ('t-one'), ('t-two'), ('t-bad');
  insert into forum.topic_tags (topic_id, tag_id) select v_topic, id from forum.tags where slug in ('t-one', 't-bad');
  perform forum_test.is(forum_test.try('select forum.staff_rename_tag(''t-one'', ''T One'')'), 'invalid', 'an invalid tag');
  perform forum_test.is(forum_test.try('select forum.staff_rename_tag(''t-one'', ''t-uno'')'), 'ok', 'renaming');
  perform forum_test.is(forum_test.try('select forum.staff_rename_tag(''t-uno'', ''t-two'')'), 'ok', 'merging');
  perform forum_test.is((select array_agg(g.slug order by g.slug) from forum.topic_tags x join forum.tags g on g.id = x.tag_id where x.topic_id = v_topic), '{t-bad,t-two}', 'the topic follows');
  perform forum_test.is(forum_test.try('select forum.staff_block_tag(''t-bad'', true)'), 'ok', 'blocking');
  perform forum_test.is((select count(*) from forum.topic_tags x where x.topic_id = v_topic), 1::bigint, 'a blocked tag leaves its topics');
  perform forum_test.is(forum_test.try('select forum.staff_rename_tag(''t-two'', ''t-bad'')'), 'conflict', 'merging into a blocked tag');
  -- Words.
  perform forum_test.is(forum_test.try('select forum.staff_add_word_rule(''Free Bitcoin'', ''contains'', ''block'')'), 'ok', 'a word');
  perform forum_test.is(forum_test.try('select forum.staff_add_word_rule(''free bitcoin'', ''contains'', ''hold'')'), 'conflict', 'the same word');
  perform forum_test.is(forum_test.try('select forum.staff_add_word_rule(''not a domain'', ''domain'', ''hold'')'), 'invalid', 'a domain with spaces');
end $$;

-- 7. Addresses ------------------------------------------------------------------------------------
do $$
declare v_topic bigint := forum_test.topic('t-dan', 'A topic from an address', 0); v_post bigint := forum_test.post(v_topic, 1); v_json jsonb;
begin
  perform forum_test.act('t-mod');
  perform forum_test.is(forum_test.try(format('select forum.staff_ban_address(%s, 7, ''Attack'')', v_post)), 'address_unknown', 'an unknown address');
  insert into forum.rate_events (member_id, ip_hash, action, created_at) select m.id, '\xabcdef', 'topic', p.created_at from forum.posts p, forum.members m where p.id = v_post and m.handle in ('t-dan', 't-eve');
  v_json := forum_test.sees(format('forum.staff_post_address(%s)', v_post));
  perform forum_test.is(v_json, '{"known": true, "banned": false, "otherMembers": 1}'::jsonb, 'what the staff see');
  perform forum_test.is(forum_test.try(format('select forum.staff_ban_address(%s, 31, ''Attack'')', v_post)), 'invalid', 'longer than the address is known');
  perform forum_test.is(forum_test.try(format('select forum.staff_ban_address(%s, 7, ''Attack'')', v_post)), 'ok', 'a ban');
  perform forum_test.is((select ip_hash from forum.ip_bans), '\xabcdef'::bytea, 'the banned hash');
  v_json := forum_test.sees('forum.staff_addresses()') || forum_test.sees('forum.staff_audit(null, null, null, null)');
  perform forum_test.is(v_json::text ~ 'abcdef', false, 'the hash stays in the database');
  perform forum_test.is(forum_test.try(format('select forum.staff_lift_address(%L, ''Over'')', v_json -> 0 ->> 'name')), 'ok', 'lifting');
  perform forum_test.is((select count(*) from forum.ip_bans), 0::bigint, 'no ban left');
  -- Never the staff's own address.
  insert into forum.rate_events (member_id, ip_hash, action) select id, '\xabcdef', 'reply' from forum.members where handle = 't-boss';
  perform forum_test.is(forum_test.try(format('select forum.staff_ban_address(%s, 7, ''Attack'')', v_post)), 'not_allowed', 'the address of an administrator');
end $$;

-- 8. The daily work -------------------------------------------------------------------------------
do $$
declare v_ann bigint := (select id from forum.members where handle = 't-ann'); v_yesterday date := (now() at time zone 'UTC')::date - 1;
begin
  insert into forum.rate_events (action, created_at) values ('t', now() - interval '31 days'), ('t', now() - interval '29 days');
  insert into forum.drafts (member_id, key, payload, updated_at) values (v_ann, 'old', '{}', now() - interval '91 days'), (v_ann, 'new', '{}', now());
  insert into forum.notifications (member_id, kind, data, created_at) values (v_ann, 'staff', '{"t":1}', now() - interval '181 days'), (v_ann, 'staff', '{"t":1}', now() - interval '10 days');
  perform forum_test.act(null);
  perform forum_test.is(forum_test.try('select forum.server_close_day()'), 'ok', 'the daily work');
  perform forum_test.is((select count(*) from forum.rate_events where action = 't'), 1::bigint, 'addresses after 30 days');
  perform forum_test.is((select array_agg(key) from forum.drafts where member_id = v_ann), '{new}', 'drafts after 90 days');
  perform forum_test.is((select count(*) from forum.notifications where data ? 't'), 1::bigint, 'notifications after 180 days');
  perform forum_test.is((select count(*) from forum.daily_stats where day between v_yesterday - 6 and v_yesterday), 7::bigint, 'seven days written');
  update forum.daily_stats set topics = 999 where day = v_yesterday;
  perform forum_test.try('select forum.server_close_day()');
  perform forum_test.is((select topics from forum.daily_stats where day = v_yesterday), 999, 'a day is written once');
  perform forum_test.act('t-mod');
  perform forum_test.is(jsonb_array_length(forum_test.sees('forum.staff_overview()') -> 'days'), 30, 'thirty days in the overview');
end $$;

-- 9. The import is closed unless the owner's agent opened it ---------------------------------------
do $$ begin
  perform forum_test.act(null);
  perform forum_test.is(forum_test.try('select forum.server_import_author(''x'', ''y'', now())'), 'not_allowed', 'the import when it is closed');
  perform forum_test.is(forum_test.try('select forum.server_import_finish()'), 'not_allowed', 'the end of the import when it is closed');
end $$;
-- 10. What a suspension, a moderator and a shadow ban do not reach ----------------------------------
do $$
declare
  v_topic bigint := forum_test.topic('t-ann', 'Written by a member', 1); v_boss bigint := forum_test.topic('t-boss', 'Written by an administrator', 0);
  v_own bigint := forum_test.topic('t-mod', 'Written by a moderator', 0); v_held bigint := forum_test.topic('t-ann', 'Waits for a review', 0, 'held'); v_account uuid;
begin
  insert into forum.rules_acceptances (member_id, version) select id, (forum.setting('rules_version') #>> '{}')::integer from forum.members where handle like 't-%' on conflict do nothing;
  -- Suspended, a moderator reads what a member reads and leaves no line in the log.
  update forum.members set state = 'suspended' where handle = 't-mod2';
  perform forum_test.act('t-mod2');
  perform forum_test.is(forum_test.sees('to_jsonb(forum.is_staff())'), 'false', 'a suspended moderator is not staff');
  perform forum_test.is(forum_test.sees(format('to_jsonb((select count(*) from forum.topics where id = %s))', v_held)), '0', 'a suspended moderator sees no held topic');
  perform forum_test.is(forum_test.sees('to_jsonb((select count(*) from forum.staff_audit_log))'), '0', 'nor the audit log');
  update forum.members set state = 'active' where handle = 't-mod2';
  perform forum_test.is(forum_test.sees(format('to_jsonb((select count(*) from forum.topics where id = %s))', v_held)), '1', 'an active one does');

  -- Nobody closes a report about themselves, unless they are the administrator.
  insert into forum.reports (reporter_id, post_id, reason) select m.id, p, 'abuse' from forum.members m, unnest(array[forum_test.post(v_own, 1), forum_test.post(v_boss, 1)]) p where m.handle = 't-ann';
  perform forum_test.act('t-mod'), forum_test.is(forum_test.try(format('select forum.staff_handle_reports(%s, ''dismissed'', false, '''')', forum_test.post(v_own, 1))), 'own_content', 'a moderator dismisses a report about themselves');
  perform forum_test.act('t-boss'), forum_test.is(forum_test.try(format('select forum.staff_handle_reports(%s, ''dismissed'', false, '''')', forum_test.post(v_boss, 1))), 'ok', 'an administrator may be alone');

  -- A moderator corrects a member's text, never an administrator's.
  perform forum_test.act('t-mod');
  perform forum_test.is(forum_test.try(format('select forum.edit_post(%s, null, null, ''fr'', ''new'', ''<p>new</p>'', null, null, null)', forum_test.post(v_topic, 1))), 'ok', 'editing a member');
  perform forum_test.is((select after ->> 'language' from forum.staff_audit_log where action = 'post.edit' order by id desc limit 1), 'fr', 'the log has the new language');
  perform forum_test.is(forum_test.try(format('select forum.edit_post(%s, null, null, null, ''new'', ''<p>new</p>'', null, null, null)', forum_test.post(v_boss, 1))), 'not_allowed', 'a moderator writes for an administrator');
  perform forum_test.act('t-boss2'), forum_test.is(forum_test.try(format('select forum.edit_post(%s, null, null, null, ''new'', ''<p>new</p>'', null, null, null)', forum_test.post(v_boss, 1))), 'ok', 'an administrator edits another');

  -- The e-mail summary says nothing of someone shadow banned since.
  select m.account_id into v_account from forum.members m where m.handle = 't-ann';
  insert into public.dashboard_users (id, email, email_verified_at) values (v_account, 't-ann@example.test', now());
  insert into forum.member_preferences (member_id, digest, last_digest_at) select id, 'daily', now() - interval '2 days' from forum.members where handle = 't-ann';
  delete from forum.notifications where member_id = (select id from forum.members where handle = 't-ann');
  insert into forum.notifications (member_id, kind, actor_id, topic_id, post_id)
    select a.id, 'reply', b.id, v_topic, forum_test.post(v_topic, 2) from forum.members a, forum.members b where a.handle = 't-ann' and b.handle = 't-bob';
  perform forum_test.is((select count(*) from forum.server_digest_due(0, 200) where account_id = v_account), 1::bigint, 'a summary is due');
  insert into forum.sanctions (member_id, kind, reason) select id, 'shadow_ban', 'Advertising' from forum.members where handle = 't-bob';
  perform forum_test.is((select count(*) from forum.server_digest_due(0, 200) where account_id = v_account), 0::bigint, 'nothing to say once the author is shadow banned');
end $$;
rollback;
\echo moderation: ok
