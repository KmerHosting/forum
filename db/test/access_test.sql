-- Who sees and does what: every role against every table and every function of A1, as forum_app.
begin;
set role postgres;
select test.people();
-- 1: public, with a visible, a shadow banned, a held and a deleted reply. 2: held. 3: deleted.
-- 4: by the shadow banned member. 5: merged into 1. 6: an idea.
select test.topic(1, 'anna', 'vps'), test.topic(2, 'ben', 'vps', 'question', 'held'), test.topic(3, 'anna', 'vps', 'question', 'deleted'),
  test.topic(4, 'shade', 'vps'), test.topic(5, 'ben', 'vps', 'question', 'merged'), test.topic(6, 'carl', 'ideas', 'idea');
update forum.topics set merged_into = 1 where id = 5;
select test.reply(1, 2, 'ben'), test.reply(1, 3, 'shade'), test.reply(1, 4, 'ben', 'held'), test.reply(1, 5, 'carl', 'deleted'), test.reply(3, 2, 'ben'), test.reply(4, 2, 'carl');
insert into forum.tags (slug) values ('ssh');
insert into forum.topic_tags select t.id, g.id from forum.topics t, forum.tags g where t.id in (1, 2, 4);
insert into forum.mentions values (101, test.id('ben')), (104, test.id('anna'));
insert into forum.votes (member_id, post_id, value) values (test.id('ben'), 101, 1), (test.id('anna'), 102, -1);
insert into forum.reactions (member_id, post_id, kind) values (test.id('ben'), 101, 'like'), (test.id('shade'), 101, 'like'), (test.id('mod'), 104, 'like');
insert into forum.post_revisions (post_id, editor_id, body_md) values (101, test.id('anna'), 'before'), (102, test.id('ben'), 'before');
insert into forum.drafts (member_id, key, payload) values (test.id('anna'), 'new-topic', '{}'), (test.id('ben'), 'new-topic', '{}');
insert into forum.bookmarks (member_id, topic_id) values (test.id('anna'), 1), (test.id('ben'), 1);
insert into forum.member_preferences (member_id, unsubscribe_hash) values (test.id('anna'), '\x01'), (test.id('ben'), '\x02');
insert into forum.attachments (member_id, post_id, mime, width, height, bytes) values (test.id('anna'), 101, 'image/webp', 1, 1, 1), (test.id('ben'), null, 'image/webp', 1, 1, 1);
insert into forum.member_badges (member_id, badge_slug) values (test.id('anna'), 'first-topic');
delete from forum.notifications;
insert into forum.notifications (member_id, kind, actor_id, topic_id, post_id) values (test.id('anna'), 'reply', test.id('ben'), 1, 102), (test.id('ben'), 'staff', test.id('mod'), null, null);
insert into forum.reports (reporter_id, post_id, reason) values (test.id('anna'), 102, 'spam');
insert into forum.review_queue (post_id, reasons) values (104, '{links}');
insert into forum.word_rules (pattern) values ('casino');
insert into forum.staff_audit_log (actor_id, action, target_type, target_id) values (test.id('mod'), 'x', 'x', 'x');
insert into forum.embeddings (topic_id, model, content_hash, embedding) select id, 'm', '\x00', array_fill(0.1, array[384])::extensions.vector from forum.topics where id in (1, 2);
insert into forum.daily_stats (day) values (current_date);
insert into forum.sessions (token_hash, member_id, account_id, auth_session_id, csrf_token, expires_at) values ('\x01', test.id('anna'), gen_random_uuid(), gen_random_uuid(), 'x', now() + interval '1 hour');
insert into forum.sign_in_codes (code_id, expires_at) values (gen_random_uuid(), now());
insert into forum.rate_events (action) values ('topic');
insert into forum.ip_bans (ip_hash, reason) values ('\x01', 'x');

-- Rows seen by each role. -1: no access at all.
create temporary table expected (name text, visitor bigint, anna bigint, ben bigint, fresh bigint, susan bigint, bad bigint, shade bigint, plain_mod bigint, mod bigint, boss bigint);
insert into expected values
  -- table                vis anna ben fresh susan bad shade mod- mod boss
  ('members',             10, 10,  10, 10,   10,   10, 10,   10,  10, 10),
  ('categories',          15, 15,  15, 15,   15,   15, 15,   15,  15, 15),
  ('tags',                 1,  1,   1,  1,    1,    1,  1,    1,   1,  1),
  ('badges',              10, 10,  10, 10,   10,   10, 10,   10,  10, 10),
  ('member_badges',        1,  1,   1,  1,    1,    1,  1,    1,   1,  1),
  ('topics',               2,  3,   4,  2,    2,    2,  3,    2,   6,  6),
  -- 101, 102, 601; anna: 301; ben: 104, 201, 302, 501; shade: 103, 401, and 402 is under their own topic
  ('posts',                3,  4,   7,  3,    3,    3,  6,    3,  12, 12),
  ('topic_tags',           1,  1,   2,  1,    1,    1,  2,    1,   3,  3),
  ('embeddings',           1,  1,   2,  1,    1,    1,  1,    1,   2,  2),
  ('mentions',             1,  1,   2,  1,    1,    1,  1,    1,   2,  2),
  -- one is the moderator's, on ben's held post
  ('reactions',            1,  1,   2,  1,    1,    1,  2,    2,   3,  3),
  ('attachments',          1,  1,   2,  1,    1,    1,  1,    1,   2,  2),
  ('votes',                0,  1,   1,  0,    0,    0,  0,    0,   2,  2),
  ('post_revisions',       0,  1,   1,  0,    0,    0,  0,    0,   2,  2),
  ('drafts',               0,  1,   1,  0,    0,    0,  0,    0,   0,  0),
  ('bookmarks',            0,  1,   1,  0,    0,    0,  0,    0,   0,  0),
  -- one's own topics are followed from the start
  ('follows',              0,  2,   2,  0,    0,    0,  1,    0,   0,  0),
  ('notifications',        0,  1,   1,  0,    0,    0,  0,    0,   0,  0),
  ('reports',              0,  1,   0,  0,    0,    0,  0,    0,   1,  1),
  ('review_queue',         0,  0,   0,  0,    0,    0,  0,    0,   1,  1),
  ('sanctions',            0,  0,   0,  0,    1,    0,  0,    0,   3,  3),
  ('word_rules',           0,  0,   0,  0,    0,    0,  0,    0,   1,  1),
  ('staff_audit_log',      0,  0,   0,  0,    0,    0,  0,    0,   1,  1),
  ('settings',             0,  0,   0,  0,    0,    0,  0,    0,   7,  7),
  ('daily_stats',          0,  0,   0,  0,    0,    0,  0,    0,   1,  1),
  ('rules_acceptances',    0,  1,   1,  0,    1,    0,  1,    1,   8,  8),
  ('member_preferences',   0,  1,   1,  0,    0,    0,  0,    0,   0,  0),
  -- what each one received: anna a vote and a reaction, ben a vote down and a reaction
  ('reputation_events',    0,  2,   2,  0,    0,    0,  0,    0,   4,  4),
  ('sessions',            -1, -1,  -1, -1,   -1,   -1, -1,   -1,  -1, -1),
  ('sign_in_codes',       -1, -1,  -1, -1,   -1,   -1, -1,   -1,  -1, -1),
  ('rate_events',         -1, -1,  -1, -1,   -1,   -1, -1,   -1,  -1, -1),
  ('ip_bans',             -1, -1,  -1, -1,   -1,   -1, -1,   -1,  -1, -1);
grant select on expected to forum_app;
select test.equal('every table of the schema is in this test', (select count(*) from expected),
  (select count(*) from pg_tables where schemaname = 'forum'));

set role forum_app;
do $$
declare e record; r record; v_sql text;
begin
  for r in select * from (values ('visitor', null, false), ('anna', 'anna', false), ('ben', 'ben', false), ('fresh', 'fresh', false), ('susan', 'susan', false),
      ('bad', 'bad', false), ('shade', 'shade', false), ('plain_mod', 'mod', false), ('mod', 'mod', true), ('boss', 'boss', true)) v(who, handle, aal2) loop
    perform test.act(r.handle, r.aal2);
    for e in select name, (to_jsonb(x) ->> r.who)::bigint as n from expected x loop
      -- A column everybody may ask for, where whole rows are refused.
      v_sql := format('select %s from forum.%I', case e.name when 'members' then 'handle' when 'member_preferences' then 'digest' when 'reputation_events' then 'points' else '*' end, e.name);
      if e.n < 0 then
        perform test.refused(r.who || ' reads ' || e.name, v_sql, '42501');
      else
        perform test.rows(r.who || ' reads ' || e.name, v_sql, e.n);
      end if;
      -- Nobody writes a table directly, staff included.
      perform test.refused(r.who || ' empties ' || e.name, format('truncate forum.%I', e.name), '42501');
      if e.name <> 'drafts' then
        perform test.refused(r.who || ' deletes from ' || e.name, format('delete from forum.%I', e.name), '42501');
        perform test.refused(r.who || ' inserts into ' || e.name, format('insert into forum.%I default values', e.name), '42501');
      end if;
    end loop;
  end loop;
end $$;

-- The two sentences of the contract on private columns, as staff too.
select test.act('boss', true);
select test.refused('account_id', 'select account_id from forum.members', '42501');
select test.refused('shadow_banned', 'select shadow_banned from forum.members', '42501');
select test.refused('a whole member', 'select m from forum.members m', '42501');
select test.refused('unsubscribe_hash', 'select unsubscribe_hash from forum.member_preferences', '42501');
select test.refused('who voted', 'select actor_id from forum.reputation_events', '42501');
select test.refused('the account table', 'select * from public.dashboard_users', '42501');

-- Attempts to become more than one is.
select test.act('anna', true);
select test.equal('a second step does not make a member staff', forum.is_staff(), false);
select test.refused('own role', 'update forum.members set role = ''admin'' where id = forum.me()', '42501');
select test.refused('own reputation', 'update forum.members set reputation = 9999', '42501');
select test.refused('own trust level', 'update forum.members set trust_level = 4', '42501');
select test.refused('own state', 'update forum.members set state = ''active''', '42501');
select test.refused('a post', 'update forum.posts set body_html = ''<script>''', '42501');
select test.refused('a topic', 'update forum.topics set is_pinned = true', '42501');
select test.refused('a vote for someone else', format('insert into forum.votes (member_id, post_id, value) values (%s, 102, 1)', test.id('carl')), '42501');
select test.refused('a setting', 'update forum.settings set value = ''0''', '42501');
select test.refused('a sanction lifted', 'update forum.sanctions set lifted_at = now()', '42501');
select test.refused('a table of one''s own', 'create table forum.mine (id integer)', '42501');
select test.rows('another member''s draft', format('update forum.drafts set payload = ''{"a":1}'' where member_id = %s', test.id('ben')), 0);
select test.rows('another member''s draft, deleted', format('delete from forum.drafts where member_id = %s', test.id('ben')), 0);
select test.refused('a draft in another name', format('insert into forum.drafts (member_id, key, payload) values (%s, ''topic:1'', ''{}'')', test.id('ben')), '42501');
select test.refused('a draft given away', format('update forum.drafts set member_id = %s', test.id('ben')), '42501');
select test.rows('own draft', 'insert into forum.drafts (member_id, key, payload) values (forum.me(), ''new-topic'', ''{"a":1}'') on conflict (member_id, key) do update set payload = excluded.payload, updated_at = now()', 1);
select test.rows('reading own notifications', 'update forum.notifications set read_at = now()', 1);
select test.refused('changing a notification', 'update forum.notifications set data = ''{}''', '42501');
select test.rows('reading another member''s', format('update forum.notifications set read_at = now() where member_id = %s', test.id('ben')), 0);

-- A banned member, an unknown number and nonsense count as a visitor or fail; never as someone.
select test.act('bad');
select test.equal('banned: nobody', forum.me(), null::bigint);
select test.rows('banned: no draft', 'select * from forum.drafts', 0);
select set_config('forum.member_id', '999999999', false);
select test.equal('unknown number: nobody', forum.me(), null::bigint);
select set_config('forum.member_id', '1 or 1=1', false);
select test.refused('nonsense', 'select forum.me()', '22P02');

-- Functions ----------------------------------------------------------------------------------------

do $$
declare c record; r record; v_expected text;
begin
  -- For each role in this order: visitor, fresh, susan, bad, carl, shade, staff without the second step, moderator, admin.
  for c in select * from (values
    ('set_vote', 'select * from forum.set_vote(101, 1)', array['sign_in_required','rules_not_accepted','suspended','sign_in_required','','','','','']),
    ('set_reaction', 'select forum.set_reaction(101, ''thanks'', true)', array['sign_in_required','rules_not_accepted','suspended','sign_in_required','','','','','']),
    ('set_solution', 'select forum.set_solution(1, 2)', array['sign_in_required','rules_not_accepted','suspended','sign_in_required','not_allowed','not_allowed','not_allowed','','']),
    ('set_bookmark', 'select forum.set_bookmark(1, true)', array['sign_in_required','','','sign_in_required','','','','','']),
    ('set_follow', 'select forum.set_follow(''category'', ''vps'', true)', array['sign_in_required','','','sign_in_required','','','','','']),
    ('set_idea_status', 'select forum.set_idea_status(6, ''planned'', null)', array['not_allowed','not_allowed','not_allowed','not_allowed','not_allowed','not_allowed','not_allowed','','']),
    ('staff_log', 'select forum.staff_log(''a'', ''b'', ''c'', null, null, null)', array['not_allowed','not_allowed','not_allowed','not_allowed','not_allowed','not_allowed','not_allowed','','']),
    ('notify_post', 'select forum.notify_post(101)', array['not_allowed','not_allowed','not_allowed','not_allowed','not_allowed','not_allowed','not_allowed','','']),
    ('recount', 'select forum.recount()', array['not_allowed','not_allowed','not_allowed','not_allowed','not_allowed','not_allowed','not_allowed','not_allowed',''])
  ) v(name, call, answers) loop
    for r in select * from unnest(array[null, 'fresh', 'susan', 'bad', 'carl', 'shade', 'mod', 'mod', 'boss'], array[false, false, false, false, false, false, false, true, true], c.answers) u(handle, aal2, answer) loop
      perform test.act(r.handle, r.aal2);
      if r.answer = '' then
        execute c.call;
        perform test.pass(format('%s calls %s', r.handle, c.name), true, '');
      else
        perform test.refused(format('%s (second step: %s) calls %s', coalesce(r.handle, 'visitor'), r.aal2, c.name), c.call, r.answer);
      end if;
    end loop;
  end loop;
end $$;

-- What nobody sees is not found, whatever the function.
select test.act('carl');
select test.refused('vote on a held post', 'select * from forum.set_vote(104, 1)', 'not_found');
select test.refused('vote in a held topic', 'select * from forum.set_vote(201, 1)', 'not_found');
select test.refused('vote in a deleted topic', 'select * from forum.set_vote(302, 1)', 'not_found');
select test.refused('vote for a shadow banned member', 'select * from forum.set_vote(103, 1)', 'not_found');
select test.refused('react in a shadow banned topic', 'select forum.set_reaction(401, ''like'', true)', 'not_found');
select test.refused('bookmark a held topic', 'select forum.set_bookmark(2, true)', 'not_found');
select test.refused('follow a held topic', 'select forum.set_follow(''topic'', ''2'', true)', 'not_found');
select test.act('anna');
select test.refused('accept a held answer', 'select forum.set_solution(1, 4)', 'not_found');
select test.refused('accept a deleted answer', 'select forum.set_solution(1, 5)', 'not_found');
select test.refused('accept an answer only its author sees', 'select forum.set_solution(1, 3)', 'not_found');
select test.act('mod', true);
select test.refused('staff vote on a held post', 'select * from forum.set_vote(104, 1)', 'not_found');

-- can_see_topic and can_see_post say the same as the policies.
do $$
declare r record; v_seen bigint[]; v_said bigint[];
begin
  for r in select * from (values (null, false), ('anna', false), ('ben', false), ('carl', false), ('bad', false), ('shade', false), ('mod', false), ('mod', true)) v(handle, aal2) loop
    perform test.act(r.handle, r.aal2);
    set local role forum_app;
    v_seen := array(select id from forum.topics order by id) || array(select id from forum.posts order by id);
    set local role postgres;
    v_said := array(select id from forum.topics t where forum.can_see_topic(t) order by id) || array(select id from forum.posts p where forum.can_see_post(p) order by id);
    perform test.equal('helpers and policies agree for ' || coalesce(r.handle, 'a visitor'), v_said, v_seen);
  end loop;
end $$;

-- Rights on functions, whatever file created them.
set role postgres;
select test.equal('no function for everyone', (select string_agg(p.proname, ', ') from pg_proc p cross join lateral aclexplode(coalesce(p.proacl, acldefault('f', p.proowner))) a
  where p.pronamespace = 'forum'::regnamespace and a.grantee = 0 and a.privilege_type = 'EXECUTE'), null);
select test.equal('every function fixes its search path, temporary objects last', (select string_agg(p.proname, ', ') from pg_proc p
  where p.pronamespace = 'forum'::regnamespace and not coalesce(p.proconfig @> array['search_path=pg_catalog, pg_temp'], false)), null);
select test.equal('internal functions stay internal', (select string_agg(p.proname, ', ') from pg_proc p
  where p.pronamespace = 'forum'::regnamespace and has_function_privilege('forum_app', p.oid, 'execute') and p.proname in
    ('set_post_state', 'apply_sanctions', 'give_points', 'notify', 'notify_appreciation', 'award_badges', 'recount_all', 'recount_posts', 'recount_topics', 'recount_members',
     'recount_categories', 'recount_tags', 'recount_shadow_ban', 'add_to_members', 'add_to_tags', 'move_topics', 'count_topics', 'count_tags', 'writer_id', 'post_to_judge', 'is_shadow_banned')), null);
select test.equal('every table has row level security', (select string_agg(relname, ', ') from pg_class where relnamespace = 'forum'::regnamespace and relkind = 'r' and not relrowsecurity), null);
select test.equal('the public roles of the project have no access', (select string_agg(r, ', ') from unnest(array['anon', 'authenticated', 'service_role']) r where has_schema_privilege(r, 'forum', 'usage')), null);
select test.equal('forum_app is an ordinary role', (select (rolsuper, rolbypassrls, rolcreaterole, rolcreatedb)::text from pg_roles where rolname = 'forum_app'), '(f,f,f,f)');
select test.equal('and may become no other', (select string_agg(rolname, ', ') from pg_roles where rolname <> 'forum_app' and pg_has_role('forum_app', oid, 'member')), null);
rollback;
