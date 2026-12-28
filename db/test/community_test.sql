-- What the community functions do beyond who may call them: limits, notifications, badges, follows.
begin;
set role postgres;
select test.people();
select test.topic(1, 'anna', 'vps'), test.topic(6, 'carl', 'ideas', 'idea');
create function test.told(p_handle text) returns text language sql as $$
  select coalesce(string_agg(n.kind || coalesce(':' || n.post_id, ''), ' ' order by n.id), '') from forum.notifications n where n.member_id = test.id(p_handle) and n.kind <> 'badge' $$;
create function test.names(p_ids bigint[]) returns text language sql as $$ select coalesce(string_agg(handle, ' ' order by handle), '') from forum.members where id = any (p_ids) $$;
select test.reply(1, 2, 'ben'), test.reply(1, 3, 'carl', 'published', now(), 102);

-- Votes and reactions.
select test.act('anna');
select test.refused('own post', 'select * from forum.set_vote(101, 1)', 'own_content');
select test.refused('own reaction', 'select forum.set_reaction(101, ''like'', true)', 'own_content');
select test.refused('vote of two', 'select * from forum.set_vote(102, 2)', 'invalid');
select test.refused('vote of nothing', 'select * from forum.set_vote(102, null)', 'invalid');
select test.refused('unknown reaction', 'select forum.set_reaction(102, ''love'', true)', 'invalid');
select test.refused('vote down of a new member', 'select * from forum.set_vote(102, -1)', 'trust_too_low');
select test.refused('no such post', 'select * from forum.set_vote(999999, 1)', 'not_found');
select test.equal('vote', (select (score, my_vote, test.names(wake))::text from forum.set_vote(102, 1)), '(1,1,ben)');
select test.equal('the same vote again changes nothing', (select (score, my_vote, test.names(wake))::text from forum.set_vote(102, 1)), '(1,1,"")');
select test.equal('the author learns it without a name', (select (kind, actor_id, data)::text from forum.notifications where member_id = test.id('ben') and kind = 'vote'), '(vote,,"{""count"": 1}")');
select test.equal('back to zero', (select (score, my_vote)::text from forum.set_vote(102, 0)), '(0,0)');
select test.equal('on and off again brings one line', (select count(*) from forum.set_vote(102, 1), forum.notifications where member_id = test.id('ben') and kind = 'vote'), 1::bigint);
update forum.members set trust_level = 1 where handle = 'anna';
select test.equal('vote down from level 1', (select (score, my_vote, wake)::text from forum.set_vote(102, -1)), '(-1,-1,{})');
select test.act('carl');
select test.equal('second reader, same line', (select test.names(wake) from forum.set_vote(102, 1)), '');
select test.equal('reaction', test.names(forum.set_reaction(102, 'like', true)), 'ben');
select test.equal('reaction again', test.names(forum.set_reaction(102, 'like', true)), '');
select test.equal('taken back', test.names(forum.set_reaction(102, 'like', false)), '');
update forum.notifications set read_at = now();
select test.equal('on and off after reading brings nothing new', test.names(forum.set_reaction(102, 'like', true)), '');
select test.act('shade');
select test.equal('a shadow banned member votes in silence', (select (score, my_vote, wake)::text from forum.set_vote(101, 1)), '(0,1,{})');
select test.equal('and reacts in silence', forum.set_reaction(101, 'like', true), '{}'::bigint[]);
select test.equal('nobody is told', test.told('anna'), '');
delete from forum.notifications;

-- Accepted answer.
select test.act('anna');
select test.equal('accepted', test.names(forum.set_solution(1, 2)), 'ben');
select test.equal('again', test.names(forum.set_solution(1, 2)), '');
select test.equal('another one', test.names(forum.set_solution(1, 3)), 'carl');
select test.equal('back to the first tells nobody twice', test.names(forum.set_solution(1, 2)), '');
select test.equal('told', test.told('ben') || ', ' || test.told('carl'), 'solution:102, solution:103');
select test.equal('taken back', forum.set_solution(1, null), '{}'::bigint[]);
select test.refused('the question itself', 'select forum.set_solution(1, 1)', 'invalid');
select test.act('carl');
select test.refused('an idea has no solution', 'select forum.set_solution(6, 2)', 'invalid');
select test.act('mod', true);
select test.equal('staff', test.names(forum.set_solution(1, 2)), '');
select test.equal('in the audit log', (select (action, target_id, after)::text from forum.staff_audit_log), '(topic.solution,1,"{""post"": 102}")');
delete from forum.notifications;
delete from forum.member_badges;

-- A new reply: each one is told once, for the closest reason.
select test.act('susan'), forum.set_follow('topic', '1', true);
select test.act('boss'), forum.set_follow('topic', '1', true);
select test.act('shade'), forum.set_follow('topic', '1', true);
select test.act('bad');
insert into forum.follows (member_id, target_type, target_id) values (test.id('bad'), 'topic', 1), (test.id('oldtimer'), 'topic', 1);
select test.reply(1, 4, 'ben', 'published', now(), 103);
insert into forum.mentions (post_id, member_id) values (104, test.id('anna')), (104, test.id('ben')), (104, test.id('fresh'));
select test.act('ben');
select test.equal('who is told', test.names(forum.notify_post(104)), 'anna ben boss carl fresh shade susan');
select test.equal('why', concat_ws(', ', test.told('anna'), test.told('carl'), test.told('boss'), test.told('fresh'), test.told('susan')), 'mention:104, quote:104, reply:104, mention:104, reply:104');
select test.equal('not the author, a banned member or an author without an account', test.told('ben') || test.told('bad') || test.told('oldtimer'), '');
select test.equal('the author is woken for badges', (select string_agg(data ->> 'slug', ' ' order by data ->> 'slug') from forum.notifications where member_id = test.id('ben') and kind = 'badge'), 'first-reply first-solution');
select test.equal('calling it again tells nobody', forum.notify_post(104), '{}'::bigint[]);
insert into forum.mentions (post_id, member_id) values (104, test.id('mod'));
select test.equal('a member mentioned in an edit', test.names(forum.notify_post(104)), 'mod');
insert into forum.follows (member_id, target_type, target_id, created_at) values (test.id('mod'), 'topic', 1, now() + interval '1 second') on conflict do nothing;
select test.equal('a later follower is not told of an old reply', forum.notify_post(104), '{}'::bigint[]);
delete from forum.notifications;

-- Kinds turned off, and the next reason instead.
insert into forum.member_preferences (member_id, muted_kinds) values (test.id('anna'), '{mention}'), (test.id('carl'), '{quote,reply}'), (test.id('boss'), '{reply,sanction}');
select test.equal('muted', concat_ws(', ', test.names(forum.notify_post(104)), test.told('anna')), 'anna fresh mod shade susan, reply:104');
select test.equal('what the staff decides always arrives', forum.notify(test.id('boss'), 'sanction', test.id('mod'), null, null), true);
delete from forum.notifications;
select test.act('anna'), forum.set_follow('topic', '1', false);
select test.act('ben');
select test.equal('the author stopped following', (select test.told('anna') from forum.notify_post(104)), '');
delete from forum.notifications;

-- Nothing for what is not public.
select test.reply(1, 5, 'carl', 'held'), test.reply(1, 6, 'shade');
select test.act('carl');
select test.equal('held reply', forum.notify_post(105), '{}'::bigint[]);
select test.act('shade');
select test.equal('shadow banned author', forum.notify_post(106), '{}'::bigint[]);
select test.act('carl');
select test.refused('another member''s post', 'select forum.notify_post(104)', 'not_allowed');
update forum.posts set state = 'published' where id = 105;
select test.act('mod', true);
select test.equal('after an approval by the staff', test.names(forum.notify_post(105)), 'carl shade susan');
delete from forum.notifications;

-- A new topic: followers of the category, of its parent and of the author.
select test.act('ben'), forum.set_follow('category', 'developers', true), forum.set_follow('member', 'ANNA', true);
select test.act('carl'), forum.set_follow('member', 'anna', true);
select test.act('susan'), forum.set_follow('category', 'vps', true);
select test.topic(7, 'anna', 'api');
select test.act('anna');
select test.equal('followers', test.names(forum.notify_post(701)), 'anna ben carl');
select test.equal('new topic', test.told('ben'), 'new_topic:701');
delete from forum.notifications;

-- Follows and bookmarks.
select test.act('anna');
select test.equal('own topics are followed', (select count(*) from forum.follows where member_id = forum.me() and target_type = 'topic' and target_id = 7), 1::bigint);
select test.refused('oneself', 'select forum.set_follow(''member'', ''anna'', true)', 'own_content');
select test.refused('unknown member', 'select forum.set_follow(''member'', ''nobody'', true)', 'not_found');
select test.refused('unknown kind', 'select forum.set_follow(''tag'', ''ssh'', true)', 'invalid');
select test.refused('not a number', 'select forum.set_follow(''topic'', ''1; drop'', true)', 'not_found');
select forum.set_bookmark(1, true), forum.set_bookmark(1, true);
select test.equal('bookmark', (select count(*) from forum.bookmarks where member_id = forum.me()), 1::bigint);
update forum.topics set state = 'deleted' where id = 1;
select test.act('carl');
insert into forum.bookmarks (member_id, topic_id) values (test.id('carl'), 1);
select forum.set_bookmark(1, false), forum.set_follow('topic', '1', false);
select test.equal('a removed topic can be let go', (select count(*) from forum.bookmarks where member_id = forum.me()), 0::bigint);
update forum.topics set state = 'published' where id = 1;
insert into forum.follows (member_id, target_type, target_id) select test.id('carl'), 'member', 100000 + i from generate_series(1, 999) i;
select test.refused('too many follows', 'select forum.set_follow(''topic'', ''1'', true)', 'too_many');
delete from forum.follows where target_id >= 100000;

-- Idea board.
select test.act('ben'), forum.set_follow('topic', '6', true);
select test.act('mod', true);
select test.refused('unknown status', 'select forum.set_idea_status(6, ''maybe'', null)', 'invalid');
select test.refused('not an idea', 'select forum.set_idea_status(1, ''done'', null)', 'invalid');
select test.refused('a long note', 'select forum.set_idea_status(6, ''done'', repeat(''x'', 501))', 'invalid');
select test.equal('status', test.names(forum.set_idea_status(6, 'planned', ' In January ')), 'ben carl');
select test.equal('with its note', (select data::text from forum.notifications where member_id = test.id('carl') and kind = 'idea_status'), '{"note": "In January", "status": "planned"}');
select test.equal('the same status', forum.set_idea_status(6, 'planned', null), '{}'::bigint[]);
select test.equal('done brings a badge', (select count(*) from forum.set_idea_status(6, 'done', null), forum.member_badges where member_id = test.id('carl') and badge_slug = 'bright-idea'), 0::bigint);
select test.equal('badge', (select count(*) from forum.member_badges where member_id = test.id('carl') and badge_slug = 'bright-idea'), 1::bigint);
select test.equal('before and after are logged', (select (before, after)::text from forum.staff_audit_log where action = 'idea.status' order by id limit 1), '("{""status"": ""open""}","{""status"": ""planned""}")');

-- Badges are given once.
select test.equal('no second time', forum.award_badges(test.id('carl')), '{}'::text[]);
update forum.members set solution_count = 60, created_at = now() - interval '2 years', topic_count = 10 where handle = 'fresh';
select test.equal('all that is earned', (select string_agg(b, ' ' order by b) from unnest(forum.award_badges(test.id('fresh'))) b), 'expert first-solution first-topic one-year problem-solver');

-- The server's own work.
insert into forum.sessions (token_hash, member_id, account_id, auth_session_id, csrf_token, expires_at)
values ('\x01', test.id('anna'), gen_random_uuid(), gen_random_uuid(), 'x', now() + interval '1 hour'), ('\x02', test.id('anna'), gen_random_uuid(), gen_random_uuid(), 'x', now() - interval '1 hour');
select test.equal('sessions that last', (select array_agg(s) from forum.server_live_sessions(array['\x01', '\x02', '\x03']::bytea[]) s), array['\x01']::bytea[]);
delete from forum.notifications;
insert into forum.notifications (member_id, kind, created_at, read_at) values
  (test.id('anna'), 'staff', now() - interval '100 days', now() - interval '99 days'), (test.id('anna'), 'staff', now() - interval '100 days', null),
  (test.id('anna'), 'staff', now() - interval '400 days', null), (test.id('anna'), 'staff', now() - interval '100 days', now());
select test.equal('old notifications', forum.server_tidy_notifications(), 2);
rollback;
