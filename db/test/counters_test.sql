-- The counters kept by triggers, against a recount from the rows, after each kind of change and
-- after some hundreds of random ones.
begin;
set role postgres;
select test.people();

create function test.counters() returns jsonb language sql as $$
  select jsonb_build_object(
    'posts', (select jsonb_object_agg(id, jsonb_build_array(score, reaction_count)) from forum.posts),
    'topics', (select jsonb_object_agg(id, jsonb_build_array(reply_count, score, last_activity_at, last_post_member_id, first_answer_at)) from forum.topics),
    'categories', (select jsonb_object_agg(slug, jsonb_build_array(topic_count, post_count)) from forum.categories),
    'tags', (select jsonb_object_agg(slug, topic_count) from forum.tags),
    'members', (select jsonb_object_agg(handle, jsonb_build_array(topic_count, post_count, solution_count, reputation, trust_level)) from forum.members))
$$;
create function test.recounted(p_label text) returns void language plpgsql as $$
declare v_kept jsonb := test.counters(); v_true jsonb; t text; k text;
begin
  perform forum.recount_all();
  v_true := test.counters();
  for t in select jsonb_object_keys(v_true) loop
    if v_true -> t is distinct from v_kept -> t then
      select x into k from jsonb_object_keys(v_true -> t) x where v_true -> t -> x is distinct from v_kept -> t -> x limit 1;
      raise exception 'FAILED: % (% %: kept %, true %)', p_label, t, k, v_kept -> t -> k, v_true -> t -> k;
    end if;
  end loop;
  perform nextval('test.passed');
end $$;
create function test.topic_numbers(p_id bigint) returns text language sql as $$
  select concat_ws(' ', t.reply_count, t.score, (select handle from forum.members where id = t.last_post_member_id)) from forum.topics t where t.id = p_id $$;
create function test.category_numbers(p_slug text) returns text language sql as $$ select concat_ws(' ', topic_count, post_count) from forum.categories where slug = p_slug $$;
create function test.member_numbers(p_handle text) returns text language sql as $$ select concat_ws(' ', topic_count, post_count, solution_count, reputation) from forum.members where handle = p_handle $$;

-- One change at a time, with the numbers written by hand.
select test.topic(1, 'anna', 'vps', 'question', 'published', now() - interval '5 hours');
select test.equal('a new topic is as old as its text', (select last_activity_at from forum.topics where id = 1), now() - interval '5 hours');
select test.reply(1, 2, 'anna', 'published', now() - interval '4 hours'), test.reply(1, 3, 'ben', 'published', now() - interval '3 hours'),
  test.reply(1, 4, 'shade', 'published', now() - interval '2 hours'), test.reply(1, 5, 'carl', 'held', now() - interval '1 hour');
select test.equal('replies of a topic', test.topic_numbers(1), '2 0 ben');
select test.equal('last activity ignores a shadow banned and a held reply', (select last_activity_at from forum.topics where id = 1), now() - interval '3 hours');
select test.equal('first answer is not the author''s own reply', (select first_answer_at from forum.topics where id = 1), now() - interval '3 hours');
select test.equal('category', test.category_numbers('vps'), '1 2');
select test.equal('author', test.member_numbers('anna'), '1 1 0 0');
select test.equal('shadow banned member sees their own number', test.member_numbers('shade'), '0 1 0 0');
select test.equal('held reply', test.member_numbers('carl'), '0 0 0 0');
update forum.posts set state = 'published' where id = 105;
select test.equal('approved reply', test.topic_numbers(1) || ', ' || test.member_numbers('carl') || ', ' || test.category_numbers('vps'), '3 0 carl, 0 1 0 0, 1 3');
insert into forum.review_queue (post_id, reasons, state, decided_at) values (105, '{links}', 'approved', now());
select forum.recount_topics('{1}');
select test.equal('an approved reply is as recent as its approval', (select last_activity_at from forum.topics where id = 1), now());
delete from forum.review_queue;
update forum.posts set state = 'deleted' where id = 105;
select test.equal('removed reply', test.topic_numbers(1) || ', ' || test.member_numbers('carl') || ', ' || test.category_numbers('vps'), '2 0 ben, 0 0 0 0, 1 2');
update forum.topics set category_id = (select id from forum.categories where slug = 'databases') where id = 1;
select test.equal('moved topic', test.category_numbers('vps') || ', ' || test.category_numbers('databases'), '0 0, 1 2');
insert into forum.tags (slug) values ('ssh'), ('dns');
insert into forum.topic_tags select 1, id from forum.tags where slug = 'ssh';
select test.equal('tag', (select topic_count from forum.tags where slug = 'ssh'), 1);
update forum.topics set state = 'deleted' where id = 1;
select test.equal('removed topic', test.category_numbers('databases') || ', ' || test.member_numbers('anna') || ', ' || test.member_numbers('ben') || ', ' || (select topic_count from forum.tags where slug = 'ssh'), '0 0, 0 0 0 0, 0 0 0 0, 0');
update forum.topics set state = 'published' where id = 1;
select test.equal('restored topic', test.category_numbers('databases') || ', ' || test.member_numbers('anna') || ', ' || test.member_numbers('ben') || ', ' || (select topic_count from forum.tags where slug = 'ssh'), '1 2, 1 1 0 0, 0 1 0 0, 1');
update forum.topic_tags set tag_id = (select id from forum.tags where slug = 'dns') where topic_id = 1;
select test.equal('tag replaced', (select string_agg(topic_count::text, ' ' order by slug) from forum.tags), '1 0');

-- Votes and reputation.
insert into forum.votes (member_id, post_id, value) values (test.id('ben'), 101, 1), (test.id('carl'), 101, 1), (test.id('shade'), 101, 1), (test.id('carl'), 103, -1);
select test.equal('votes', test.topic_numbers(1) || ', ' || test.member_numbers('anna') || ', ' || test.member_numbers('ben'), '2 2 ben, 1 1 0 20, 0 1 0 -2');
update forum.votes set value = -1 where member_id = test.id('carl') and post_id = 101;
select test.equal('a vote turned', test.topic_numbers(1) || ', ' || test.member_numbers('anna'), '2 0 ben, 1 1 0 8');
delete from forum.votes where member_id = test.id('carl') and post_id = 101;
select test.equal('a vote taken back', test.topic_numbers(1) || ', ' || test.member_numbers('anna'), '2 1 ben, 1 1 0 10');
insert into forum.reactions (member_id, post_id, kind) values (test.id('ben'), 101, 'like'), (test.id('ben'), 101, 'thanks'), (test.id('shade'), 101, 'like');
select test.equal('two reactions of one member bring points once', (select reaction_count from forum.posts where id = 101) || ', ' || test.member_numbers('anna'), '2, 1 1 0 12');
delete from forum.reactions where member_id = test.id('ben') and kind = 'like';
select test.equal('one of them taken back', test.member_numbers('anna'), '1 1 0 12');
delete from forum.reactions where member_id = test.id('ben');
select test.equal('both taken back', test.member_numbers('anna'), '1 1 0 10');
insert into forum.votes (member_id, post_id, value) values (test.id('anna'), 102, 1);
select test.equal('nothing for one''s own content', test.member_numbers('anna'), '1 1 0 10');
update forum.topics set solution_post_id = 103 where id = 1;
select test.equal('accepted answer', test.member_numbers('ben'), '0 1 1 23');
select test.pass('accepted when', (select solved_at = now() from forum.topics where id = 1), '');
update forum.posts set state = 'held' where id = 103;
select test.equal('a hidden answer is no answer', test.member_numbers('ben') || ' ' || (select (solution_post_id is null and solved_at is null)::text from forum.topics where id = 1), '0 0 0 -2 true');
update forum.posts set state = 'published' where id = 103;
update forum.topics set solution_post_id = 102 where id = 1;
select test.equal('one''s own answer brings nothing', test.member_numbers('anna'), '1 1 0 10');
update forum.topics set solution_post_id = null where id = 1;
select test.recounted('one change at a time');

-- The daily cap: 200 points a day from votes and reactions, accepted answers apart.
savepoint cap;
insert into forum.members (account_id, handle) select gen_random_uuid(), 'fan' || lpad(i::text, 2, '0') from generate_series(1, 30) i;
insert into forum.votes (member_id, post_id, value) select id, 101, 1 from forum.members where handle like 'fan%';
select test.equal('daily cap', (select reputation from forum.members where handle = 'anna'), 200);
select test.equal('the score has no cap', (select score from forum.topics where id = 1), 31);
update forum.reputation_events set created_at = created_at - interval '1 day' where member_id = test.id('anna');
insert into forum.reactions (member_id, post_id, kind) values (test.id('carl'), 101, 'like');
select test.equal('a new day', (select reputation from forum.members where handle = 'anna'), 202);
rollback to cap;

-- A shadow ban that ends and starts again: everything they did counts, then does not.
update forum.sanctions set lifted_at = now() where member_id = test.id('shade');
select test.equal('shadow ban lifted', test.topic_numbers(1) || ', ' || test.member_numbers('anna') || ', ' || test.category_numbers('databases'), '3 2 shade, 1 1 0 22, 1 3');
select test.recounted('shadow ban lifted');
insert into forum.sanctions (member_id, kind, reason, until) values (test.id('shade'), 'shadow_ban', 'Again', now() + interval '1 hour');
select test.equal('shadow banned again', test.topic_numbers(1) || ', ' || test.member_numbers('anna') || ', ' || test.category_numbers('databases'), '2 1 ben, 1 1 0 10, 1 2');

-- Member state.
select test.equal('states', (select string_agg(state, ' ' order by handle) from forum.members where handle in ('anna', 'bad', 'susan')), 'active banned suspended');
insert into forum.sessions (token_hash, member_id, account_id, auth_session_id, csrf_token, expires_at) values ('\x01', test.id('susan'), gen_random_uuid(), gen_random_uuid(), 'x', now() + interval '1 hour');
insert into forum.sanctions (member_id, kind, reason, until) values (test.id('susan'), 'ban', 'Threats', now() + interval '1 day');
select test.equal('a ban wins and signs out', (select state from forum.members where handle = 'susan') || (select count(*) from forum.sessions), 'banned0');
select test.equal('the next end', forum.server_expire_sanctions(), now() + interval '1 hour');
alter table forum.sanctions disable trigger sanctions_changed;
update forum.sanctions set until = now() - interval '1 second' where until is not null;
alter table forum.sanctions enable trigger sanctions_changed;
select test.equal('no other end', forum.server_expire_sanctions(), null::timestamptz);
select test.equal('after the end', (select string_agg(state || shadow_banned, ' ' order by handle) from forum.members where handle in ('bad', 'shade', 'susan')), 'bannedfalse activefalse suspendedfalse');
select test.equal('their votes count again', test.topic_numbers(1), '3 2 shade');

-- Trust levels.
select test.equal('new', (select trust_level from forum.members where handle = 'ben'), 0::smallint);
select test.topic(10, 'ben', 'vps'), test.reply(10, 2, 'ben');
select test.equal('three posts after 30 days', (select trust_level from forum.members where handle = 'ben'), 1::smallint);
insert into forum.reports (reporter_id, post_id, reason) values (test.id('anna'), 1002, 'spam');
select test.equal('an open report changes nothing', (select trust_level from forum.members where handle = 'ben'), 1::smallint);
update forum.reports set state = 'resolved';
select test.equal('an upheld one does', (select trust_level from forum.members where handle = 'ben'), 0::smallint);
update forum.reports set state = 'dismissed';
select test.equal('back', (select trust_level from forum.members where handle = 'ben'), 1::smallint);
update forum.members set created_at = now() - interval '1 day' where handle = 'ben';
select test.equal('too recent', forum.server_refresh_trust(test.id('ben')), 0::smallint);
update forum.members set created_at = now() - interval '20 days' where handle = 'ben';
select test.equal('days pass', forum.server_refresh_trust_levels(), 1);
insert into forum.reputation_events (member_id, kind, points) values (test.id('ben'), 'staff', 60);
select test.equal('reputation without the posts', (select trust_level from forum.members where handle = 'ben'), 1::smallint);
select test.reply(10, i, 'ben') from generate_series(3, 20) i;
select test.equal('regular', (select trust_level from forum.members where handle = 'ben'), 2::smallint);
select test.equal('staff', (select string_agg(trust_level::text, '') from forum.members where role <> 'member'), '44');
update forum.members set role = 'member' where handle = 'mod';
select test.equal('no longer staff', (select trust_level from forum.members where handle = 'mod'), 0::smallint);
update forum.settings set value = '{"1": {"posts": "many"}, "2": 5, "3": null}' where key = 'trust';
select test.equal('a broken setting stops nothing', forum.server_refresh_trust(test.id('ben')), 0::smallint);
update forum.settings set value = forum.setting_defaults() -> 'trust' where key = 'trust';

-- Drafts.
insert into forum.drafts (member_id, key, payload, updated_at) select test.id('anna'), 'topic:' || i, '{}', now() - make_interval(mins => i) from generate_series(1, 55) i;
select test.equal('50 drafts', (select count(*) || min(key) from forum.drafts where key = 'topic:1' or key = 'topic:55'), '1topic:1');
insert into forum.drafts (member_id, key, payload) values (test.id('anna'), 'new-topic', '{}');
select test.equal('the oldest goes', (select count(*) from forum.drafts), 50::bigint);

-- Merges, splits and rows removed for good.
select test.recounted('before a merge');
select test.topic(20, 'carl', 'vps'), test.reply(20, 2, 'anna'), test.reply(20, 3, 'ben');
update forum.topics set solution_post_id = 2003 where id = 20;
update forum.posts set topic_id = 10, position = position + 100 where topic_id = 20;
update forum.topics set state = 'merged', merged_into = 10 where id = 20;
select test.equal('an answer that moved is no answer', (select solution_post_id from forum.topics where id = 20), null::bigint);
select test.recounted('merge');
select test.topic(21, 'anna', 'email', 'question', 'published', now() - interval '1 hour');
update forum.posts set topic_id = 21, position = position - 100 where id in (2002, 2003);
select test.recounted('split');
delete from forum.posts where id = 2003;
select test.recounted('a reply removed for good');
delete from forum.topics where id = 10;
select test.recounted('a topic removed for good');

-- Random changes.
do $$
declare
  i integer; v_topic bigint; v_other bigint; v_post bigint; v_member text; v_id bigint := 1000;
  v_people text[] := array['anna', 'ben', 'carl', 'fresh', 'susan', 'shade', 'boss'];
begin
  perform setseed(0.42);
  alter sequence forum.posts_id_seq restart with 10000000;
  insert into forum.tags (slug) select 'tag' || g from generate_series(1, 6) g;
  for i in 1..900 loop
    v_member := v_people[1 + floor(random() * 7)::integer];
    select id into v_topic from forum.topics where state <> 'merged' order by random() limit 1;
    select id into v_post from forum.posts order by random() limit 1;
    case floor(random() * 15)::integer
      when 0, 1 then
        v_id := v_id + 1;
        perform test.topic(v_id, v_member, (select slug from forum.categories where slug not in ('ideas') order by random() limit 1), 'question', (array['published', 'published', 'held'])[1 + floor(random() * 3)::integer], now() - random() * interval '5 days');
      when 2, 3, 4 then
        insert into forum.posts (topic_id, author_id, position, body_md, body_html, state, created_at)
        select v_topic, test.id(v_people[1 + floor(random() * 7)::integer]), (select max(position) from forum.posts where topic_id = v_topic) + g, 'x', 'x',
          (array['published', 'published', 'held'])[1 + floor(random() * 3)::integer], (select created_at + random() * (now() - created_at) from forum.topics where id = v_topic) from generate_series(1, 1 + floor(random() * 8)::integer) g;
      when 5 then update forum.posts set state = (array['published', 'held', 'deleted'])[1 + floor(random() * 3)::integer] where id = v_post and position > 1;
      when 6 then update forum.topics set state = (array['published', 'held', 'deleted'])[1 + floor(random() * 3)::integer] where id = v_topic;
      when 7 then update forum.topics set category_id = (select id from forum.categories where slug <> 'ideas' order by random() limit 1) where id = v_topic;
      when 8, 9 then insert into forum.votes (member_id, post_id, value) values (test.id(v_member), v_post, case when random() < 0.7 then 1 else -1 end) on conflict (member_id, post_id) do update set value = excluded.value;
      when 10 then
        if random() < 0.5 then delete from forum.votes where member_id = test.id(v_member) and post_id = v_post;
        else delete from forum.reactions where member_id = test.id(v_member); end if;
      when 11 then insert into forum.reactions (member_id, post_id, kind) values (test.id(v_member), v_post, (array['like', 'helpful', 'thanks'])[1 + floor(random() * 3)::integer]) on conflict do nothing;
      when 12 then
        if random() < 0.7 then insert into forum.topic_tags select v_topic, id from forum.tags where random() < 0.4 on conflict do nothing;
        else delete from forum.topic_tags where topic_id = v_topic; end if;
      when 13 then
        update forum.topics t set solution_post_id = (select p.id from forum.posts p where p.topic_id = t.id and p.position > 1 and p.state = 'published' order by random() limit 1) where t.id = v_topic;
      when 14 then
        if random() < 0.3 then
          update forum.sanctions set lifted_at = now() where member_id = test.id(v_member) and kind = 'shadow_ban' and lifted_at is null;
          if not found then insert into forum.sanctions (member_id, kind, reason) values (test.id(v_member), 'shadow_ban', 'Random'); end if;
        elsif random() < 0.6 then
          select id into v_other from forum.topics where state = 'published' and id <> v_topic order by random() limit 1;
          continue when v_other is null;
          update forum.posts set topic_id = v_other, position = position + (select max(position) from forum.posts where topic_id = v_other) where topic_id = v_topic;
          update forum.topics set state = 'merged', merged_into = v_other where id = v_topic;
        elsif random() < 0.5 then delete from forum.posts where id = v_post and position > 1;
        else delete from forum.topics where id = v_topic; end if;
    end case;
    if i % 30 = 0 then perform test.recounted('random changes, ' || i); end if;
  end loop;
end $$;
select test.pass('the random changes left something to count', (select count(*) > 20 and sum(reply_count) > 30 from forum.topics where state = 'published'), (select count(*) || ' topics, ' || sum(reply_count) || ' replies' from forum.topics where state = 'published'));

rollback;
