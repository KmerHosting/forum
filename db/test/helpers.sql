-- Checks for the *_test.sql files, and the people and content they share. A failed check raises an
-- exception, which stops the file.
create schema test;
create sequence test.passed;
select nextval('test.passed');

create function test.pass(p_label text, p_ok boolean, p_detail text) returns void language plpgsql as $$
begin
  if p_ok is not true then raise exception 'FAILED: % (%)', p_label, p_detail; end if;
  perform nextval('test.passed');
end $$;
create function test.equal(p_label text, p_got anyelement, p_expected anyelement) returns void language sql as $$
  select test.pass(p_label, p_got is not distinct from p_expected, format('got %s, expected %s', p_got, p_expected))
$$;
-- The number of rows a query gives, or that a write touches.
create function test.rows(p_label text, p_sql text, p_expected bigint) returns void language plpgsql as $$
declare n bigint;
begin
  execute p_sql;
  get diagnostics n = row_count;
  perform test.equal(p_label, n, p_expected);
end $$;
-- The statement is refused with this public code, or with this SQLSTATE.
create function test.refused(p_label text, p_sql text, p_code text) returns void language plpgsql as $$
declare v_state text; v_message text;
begin
  begin
    execute p_sql;
  exception when others then
    get stacked diagnostics v_state = returned_sqlstate, v_message = message_text;
  end;
  perform test.pass(p_label, p_code in (v_state, v_message), format('got %s %s, expected %s', coalesce(v_state, 'no refusal'), v_message, p_code));
end $$;
-- Speaks for a member, as the server does at the start of each request. Null: a visitor.
create function test.act(p_handle text, p_aal2 boolean default false) returns void language sql security definer as $$
  select set_config('forum.member_id', coalesce((select id::text from forum.members where handle = p_handle), ''), false),
         set_config('forum.aal2', case when p_aal2 then '1' else '' end, false)
$$;
create function test.id(p_handle text) returns bigint language sql security definer as $$ select id from forum.members where handle = p_handle $$;
-- A topic and its first post, or a reply, written straight into the tables.
create function test.topic(p_id bigint, p_author text, p_category text, p_kind text default 'question', p_state text default 'published', p_at timestamptz default now())
returns void language plpgsql security definer as $$
begin
  insert into forum.topics (id, category_id, author_id, kind, title, state, idea_status, created_at)
  values (p_id, (select id from forum.categories where slug = p_category), test.id(p_author), p_kind, 'Topic number ' || p_id, p_state,
          case when p_kind = 'idea' then 'open' end, p_at);
  insert into forum.posts (id, topic_id, author_id, position, body_md, body_html, state, created_at)
  values (p_id * 100 + 1, p_id, test.id(p_author), 1, 'Text of topic ' || p_id, '<p>x</p>', case when p_state in ('held', 'deleted') then p_state else 'published' end, p_at);
  update forum.topics set first_post_id = p_id * 100 + 1 where id = p_id;
end $$;
create function test.reply(p_topic bigint, p_position integer, p_author text, p_state text default 'published', p_at timestamptz default now(), p_to bigint default null)
returns void language sql security definer as $$
  insert into forum.posts (id, topic_id, author_id, position, reply_to_post_id, body_md, body_html, state, created_at)
  values (p_topic * 100 + p_position, p_topic, test.id(p_author), p_position, p_to, 'Reply ' || p_position, '<p>x</p>', p_state, p_at)
$$;
-- The accounts of every role. Everybody but "fresh" accepted the rules.
create function test.people() returns void language plpgsql security definer as $$
begin
  insert into forum.members (account_id, handle, role, created_at)
  select gen_random_uuid(), h, case h when 'mod' then 'moderator' when 'boss' then 'admin' else 'member' end, now() - interval '30 days'
  from unnest(array['anna', 'ben', 'carl', 'fresh', 'susan', 'bad', 'shade', 'mod', 'boss']) h;
  insert into forum.members (handle, is_imported) values ('oldtimer', true);
  insert into forum.rules_acceptances (member_id, version) select id, 1 from forum.members where handle not in ('fresh', 'oldtimer');
  insert into forum.sanctions (member_id, kind, reason, created_by)
  values (test.id('susan'), 'suspension', 'Repeated insults', test.id('mod')), (test.id('bad'), 'ban', 'Fraud', test.id('mod')),
         (test.id('shade'), 'shadow_ban', 'Advertising', test.id('mod'));
end $$;
grant usage on schema test to public;
grant usage on sequence test.passed to public;
grant execute on all functions in schema test to public;
grant create on schema test to postgres;
