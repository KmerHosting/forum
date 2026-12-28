-- Numbers and search vectors kept with the content they describe, member state, trust levels and
-- reputation. Triggers on tables of the schema forum only.
--
-- What counts:
--   topic   published, by an author who is not shadow banned
--   reply   published, position over 1, in a published topic, by an author who is not shadow banned
--   vote and reaction   by a member who is not shadow banned
-- A member's own topic_count and post_count ignore their shadow ban, so nothing tells them.
-- post_count is a number of replies, for members and for categories. A category counts its own
-- topics, not those of its subcategories.
--
-- Order of locks, the same everywhere: topic, post, category, member, tag.
set lock_timeout = '2s';

create index if not exists reputation_events_day_idx on forum.reputation_events (member_id, created_at);

-- Search -----------------------------------------------------------------------------------------

create or replace function forum.text_config(p_language text) returns regconfig
language sql immutable parallel safe set search_path = '' as $$
  select case p_language
    when 'en' then 'pg_catalog.english'::regconfig when 'fr' then 'pg_catalog.french'::regconfig
    when 'es' then 'pg_catalog.spanish'::regconfig when 'pt' then 'pg_catalog.portuguese'::regconfig
    when 'de' then 'pg_catalog.german'::regconfig when 'it' then 'pg_catalog.italian'::regconfig
    when 'nl' then 'pg_catalog.dutch'::regconfig when 'ru' then 'pg_catalog.russian'::regconfig
    when 'tr' then 'pg_catalog.turkish'::regconfig when 'ar' then 'pg_catalog.arabic'::regconfig
    when 'id' then 'pg_catalog.indonesian'::regconfig when 'hi' then 'pg_catalog.hindi'::regconfig
    when 'ta' then 'pg_catalog.tamil'::regconfig else 'pg_catalog.simple'::regconfig end
$$;

-- Chinese and Japanese are written without spaces: each character becomes a word.
create or replace function forum.search_words(p_text text) returns text
language sql immutable parallel safe set search_path = '' as $$
  select regexp_replace(p_text, '([\u3040-\u30ff\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff])', ' \1 ', 'g')
$$;

-- Words of the language, plus the same words as written and without accents, so that "VPS" or
-- "hebergement" is found whatever the language of the topic.
create or replace function forum.topic_search(p_language text, p_title text, p_tags text) returns tsvector
language sql stable set search_path = '' as $$
  select setweight(to_tsvector(forum.text_config(p_language), forum.search_words(p_title)), 'A')
      || setweight(to_tsvector('pg_catalog.simple', extensions.unaccent(forum.search_words(p_title))), 'A')
      || setweight(to_tsvector('pg_catalog.simple', translate(p_tags, '-.', '  ') || ' ' || p_tags), 'B')
$$;

-- Addresses of links are left out. Code is found word for word, with the least weight, and only its
-- first 2000 characters: an error message is worth finding, a whole log is not.
create or replace function forum.post_search(p_language text, p_body_md text) returns tsvector
language sql stable set search_path = '' as $$
  select setweight(to_tsvector(forum.text_config(p_language), b.prose), 'B')
      || setweight(to_tsvector('pg_catalog.simple', extensions.unaccent(b.prose)), 'C')
      || setweight(to_tsvector('pg_catalog.simple', b.code), 'D')
  from (select
    forum.search_words(regexp_replace(regexp_replace(p_body_md, '```.*?(```|\Z)', ' ', 'g'), '(https?://|/media/)[^\s)>\]]+', ' ', 'g')) as prose,
    left((select coalesce(string_agg(c.m[1], ' '), '') from regexp_matches(p_body_md, '```(.*?)(?:```|\Z)', 'g') c(m)), 2000) as code) b
$$;

-- The query for both vectors: what a person types, in their language or as written.
create or replace function forum.search_query(p_language text, p_query text) returns tsquery
language sql stable set search_path = '' as $$
  select websearch_to_tsquery(forum.text_config(p_language), q.words) || websearch_to_tsquery('pg_catalog.simple', extensions.unaccent(q.words))
  from (select forum.search_words(left(p_query, 200)) as words) q
$$;

-- What everybody can read that matches, best first: p_limit posts at most, among the 2000 latest that
-- match. A title or a tag counts for the topic's first post.
--
-- Search needs a function like this one: with row level security Postgres never uses an index for
-- @@, % or <=>, because it cannot know that these operators keep the text they read to themselves.
create or replace function forum.search_candidates(p_language text, p_query text, p_limit integer)
returns table (topic_id bigint, post_id bigint, rank real)
language plpgsql stable security definer set search_path = '' as $$
#variable_conflict use_column
declare
  v_query tsquery := forum.search_query(p_language, p_query);
  v_hidden bigint[] := forum.hidden_authors();
begin
  if numnode(v_query) = 0 then return; end if;
  return query
  with titles as (
    select t.id, t.first_post_id, ts_rank(t.search, v_query) as rank from forum.topics t
    where t.search @@ v_query and t.state = 'published' and t.first_post_id is not null and t.author_id <> all (v_hidden) order by t.id desc limit 2000
  ), latest as materialized (
    select p.id from forum.posts p where p.search @@ v_query and p.state = 'published' and p.author_id <> all (v_hidden) order by p.id desc limit 2000
  ), texts as (
    select p.topic_id, p.id, ts_rank(p.search, v_query) as rank from latest l join forum.posts p on p.id = l.id
    join forum.topics t on t.id = p.topic_id and t.state = 'published' and t.author_id <> all (v_hidden)
  )
  select h.topic_id, h.post_id, sum(h.rank)::real as rank
  from (select x.id as topic_id, x.first_post_id as post_id, x.rank from titles x union all select y.topic_id, y.id, y.rank from texts y) h
  group by h.topic_id, h.post_id order by sum(h.rank) desc, h.post_id desc limit least(greatest(p_limit, 1), 1000);
end $$;

create or replace function forum.tag_text(p_topic bigint) returns text
language sql stable security definer set search_path = '' as $$
  select coalesce(string_agg(g.slug, ' ' order by g.slug), '') from forum.topic_tags x join forum.tags g on g.id = x.tag_id where x.topic_id = p_topic
$$;

-- Trust levels -----------------------------------------------------------------------------------

-- The level a member's row and the settings give. An upheld report is a handled report (state
-- "resolved") of the last months; reports of one post count once.
create or replace function forum.trust_of(p_member forum.members) returns smallint
language plpgsql stable security definer set search_path = '' as $$
declare
  v_rules jsonb;
  v_rule jsonb;
  v_upheld integer;
begin
  if p_member.role <> 'member' then return 4; end if;
  -- Nobody reaches level 1 without a post.
  if p_member.topic_count + p_member.post_count = 0 then return 0; end if;
  v_rules := forum.setting('trust');
  for v_level in reverse 3..1 loop
    v_rule := v_rules -> v_level::text;
    continue when v_rule is null
      or p_member.topic_count + p_member.post_count < forum.whole_number(v_rule, 'posts', 1000000)
      or v_rule ? 'reputation' and p_member.reputation < forum.whole_number(v_rule, 'reputation', 1000000)
      or p_member.created_at > now() - make_interval(days => least(forum.whole_number(v_rule, 'days', 36500), 36500));
    if v_upheld is null then
      select count(distinct r.post_id) into v_upheld
      from forum.reports r join forum.posts p on p.id = r.post_id
      where p.author_id = p_member.id and r.state = 'resolved'
        and r.created_at > now() - make_interval(days => least(greatest(forum.whole_number(v_rules, 'report_days', 90), 0), 36500));
    end if;
    if v_upheld <= forum.whole_number(v_rule, 'upheld_reports', 0) then return v_level; end if;
  end loop;
  return 0;
end $$;

create or replace function forum.server_refresh_trust(p_member bigint) returns smallint
language plpgsql security definer set search_path = '' as $$
declare
  v_level smallint;
begin
  select forum.trust_of(m) into v_level from forum.members m where m.id = p_member;
  update forum.members set trust_level = v_level where id = p_member and trust_level <> v_level;
  return v_level;
end $$;

-- Every change of what a level depends on, except the passing of days, updates the member's row.
create or replace function forum.members_trust() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  new.trust_level := forum.trust_of(new);
  return new;
end $$;
create or replace trigger members_trust before insert or update of role, topic_count, post_count, reputation on forum.members
  for each row execute function forum.members_trust();

create or replace function forum.reports_trust() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  perform forum.server_refresh_trust(p.author_id) from forum.posts p where p.id = new.post_id;
  return null;
end $$;
create or replace trigger reports_trust after update of state on forum.reports
  for each row when (old.state is distinct from new.state) execute function forum.reports_trust();

-- Reputation -------------------------------------------------------------------------------------

create or replace function forum.reputation_sum() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  if tg_op <> 'INSERT' and old.points <> 0 then
    update forum.members set reputation = reputation - old.points where id = old.member_id;
  end if;
  if tg_op <> 'DELETE' and new.points <> 0 then
    update forum.members set reputation = reputation + new.points where id = new.member_id;
  end if;
  return null;
end $$;
create or replace trigger reputation_sum after insert or delete or update of points, member_id on forum.reputation_events
  for each row execute function forum.reputation_sum();

-- One event per person, post and kind. Votes and reactions bring at most daily_cap points a day
-- (UTC); nothing comes from one's own content.
create or replace function forum.give_points(p_member bigint, p_actor bigint, p_post bigint, p_kind text, p_at timestamptz) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_rules jsonb := forum.setting('reputation');
  v_points integer := forum.whole_number(v_rules, p_kind, 0);
  v_day timestamptz := date_trunc('day', p_at at time zone 'UTC') at time zone 'UTC';
  v_today integer;
begin
  if p_member is null or p_member = p_actor then return; end if;
  if v_points > 0 and p_kind in ('vote_up', 'reaction') then
    -- One at a time per member, or two votes at once would both see room under the cap.
    perform 1 from forum.members m where m.id = p_member for no key update;
    select coalesce(sum(e.points), 0) into v_today from forum.reputation_events e
    where e.member_id = p_member and e.created_at >= v_day and e.created_at < v_day + interval '1 day' and e.kind in ('vote_up', 'reaction');
    v_points := least(v_points, greatest(forum.whole_number(v_rules, 'daily_cap', 200) - v_today, 0));
  end if;
  insert into forum.reputation_events (member_id, actor_id, post_id, kind, points, created_at)
  values (p_member, p_actor, p_post, p_kind, v_points, p_at) on conflict do nothing;
end $$;

create or replace function forum.is_shadow_banned(p_member bigint) returns boolean
language sql stable security definer set search_path = '' as $$
  select exists (select 1 from forum.members m where m.id = p_member and m.shadow_banned)
$$;

create or replace function forum.votes_counted() returns trigger
language plpgsql security definer set search_path = '' as $$
declare
  v_member bigint := coalesce(new.member_id, old.member_id);
  v_post bigint := coalesce(new.post_id, old.post_id);
  v_change integer := coalesce(new.value, 0) - coalesce(old.value, 0);
  v_author bigint;
begin
  if v_change = 0 or forum.is_shadow_banned(v_member) then return null; end if;
  update forum.posts set score = score + v_change where id = v_post returning author_id into v_author;
  if old.value is not null then
    delete from forum.reputation_events where member_id = v_author and actor_id = v_member and post_id = v_post and kind in ('vote_up', 'vote_down');
  end if;
  if new.value is not null then
    perform forum.give_points(v_author, v_member, v_post, case new.value when 1 then 'vote_up' else 'vote_down' end, now());
  end if;
  return null;
end $$;
create or replace trigger votes_counted after insert or delete or update of value on forum.votes
  for each row execute function forum.votes_counted();

create or replace function forum.reactions_counted() returns trigger
language plpgsql security definer set search_path = '' as $$
declare
  v_author bigint;
begin
  if tg_op = 'INSERT' then
    if forum.is_shadow_banned(new.member_id) then return null; end if;
    update forum.posts set reaction_count = reaction_count + 1 where id = new.post_id returning author_id into v_author;
    perform forum.give_points(v_author, new.member_id, new.post_id, 'reaction', now());
  else
    if forum.is_shadow_banned(old.member_id) then return null; end if;
    update forum.posts set reaction_count = reaction_count - 1 where id = old.post_id returning author_id into v_author;
    if not exists (select 1 from forum.reactions r where r.member_id = old.member_id and r.post_id = old.post_id) then
      delete from forum.reputation_events where member_id = v_author and actor_id = old.member_id and post_id = old.post_id and kind = 'reaction';
    end if;
  end if;
  return null;
end $$;
create or replace trigger reactions_counted after insert or delete on forum.reactions
  for each row execute function forum.reactions_counted();

-- Adding to several rows at once -------------------------------------------------------------------
-- Rows are locked in the order of their number first, so two requests never wait for each other.

create or replace function forum.add_to_members(p_members bigint[], p_topics integer[], p_posts integer[], p_solutions integer[]) returns void
language plpgsql security definer set search_path = '' as $$
begin
  if coalesce(cardinality(p_members), 0) = 0 then return; end if;
  if cardinality(p_members) > 1 then
    perform 1 from forum.members m where m.id = any (p_members) order by m.id for no key update;
  end if;
  update forum.members m set topic_count = m.topic_count + d.topics, post_count = m.post_count + d.posts, solution_count = m.solution_count + d.solutions
  from (select u.id, sum(u.topics) as topics, sum(u.posts) as posts, sum(u.solutions) as solutions
        from unnest(p_members, p_topics, p_posts, p_solutions) u(id, topics, posts, solutions) group by u.id) d
  where m.id = d.id and (d.topics <> 0 or d.posts <> 0 or d.solutions <> 0);
end $$;

create or replace function forum.add_to_tags(p_tags bigint[], p_topics integer[]) returns void
language plpgsql security definer set search_path = '' as $$
begin
  if coalesce(cardinality(p_tags), 0) = 0 then return; end if;
  perform 1 from forum.tags g where g.id = any (p_tags) order by g.id for no key update;
  update forum.tags g set topic_count = g.topic_count + d.topics
  from (select u.id, sum(u.topics) as topics from unnest(p_tags, p_topics) u(id, topics) group by u.id) d
  where g.id = d.id and d.topics <> 0;
end $$;

-- Topics that enter (1) or leave (-1) what counts: the replies of each member and the tags.
create or replace function forum.move_topics(p_topics bigint[], p_sign integer) returns void
language plpgsql security definer set search_path = '' as $$
begin
  if coalesce(cardinality(p_topics), 0) = 0 then return; end if;
  perform forum.add_to_members(array_agg(a.author_id), array_agg(0), array_agg(a.n), array_agg(0))
  from (select p.author_id, p_sign * count(*)::integer as n from forum.posts p
        where p.topic_id = any (p_topics) and p.position > 1 and p.state = 'published' group by p.author_id) a;
  perform forum.add_to_tags(array_agg(a.tag_id), array_agg(a.n))
  from (select x.tag_id, p_sign * count(*)::integer as n from forum.topic_tags x
        join forum.topics t on t.id = x.topic_id join forum.members m on m.id = t.author_id and not m.shadow_banned
        where x.topic_id = any (p_topics) group by x.tag_id) a;
end $$;

-- When a post became public: when it was written, or when its review ended.
create or replace function forum.public_since(p_post bigint, p_created_at timestamptz) returns timestamptz
language sql stable security definer set search_path = '' as $$
  select greatest(p_created_at, (select max(q.decided_at) from forum.review_queue q where q.post_id = p_post and q.state = 'approved'))
$$;

-- What a topic knows of its posts, from the posts themselves.
create or replace function forum.recount_topics(p_topics bigint[]) returns void
language plpgsql security definer set search_path = '' as $$
begin
  if coalesce(cardinality(p_topics), 0) = 0 then return; end if;
  -- The lock comes first: the next statement then sees every reply that was already counted.
  perform 1 from forum.topics t where t.id = any (p_topics) order by t.id for no key update;
  update forum.topics t set reply_count = w.replies, last_activity_at = w.last_at, last_post_member_id = w.last_member,
    first_answer_at = w.first_answer, score = w.score
  from (
    select o.id, coalesce(r.replies, 0) as replies, coalesce(greatest(r.last_at, f.since), o.created_at) as last_at, r.last_member, r.first_answer, coalesce(f.score, 0) as score
    from forum.topics o
    left join lateral (
      select count(*)::integer as replies, max(a.since) as last_at,
        (array_agg(p.author_id order by a.since desc, p.id desc))[1] as last_member,
        min(a.since) filter (where p.author_id <> o.author_id) as first_answer
      from forum.posts p join forum.members m on m.id = p.author_id and not m.shadow_banned
      cross join lateral (select forum.public_since(p.id, p.created_at) as since) a
      where p.topic_id = o.id and p.position > 1 and p.state = 'published') r on true
    left join lateral (
      select p.score, forum.public_since(p.id, o.created_at) as since from forum.posts p where p.topic_id = o.id and p.position = 1) f on true
    where o.id = any (p_topics)) w
  where t.id = w.id and (t.reply_count, t.last_activity_at, t.last_post_member_id, t.first_answer_at, t.score)
    is distinct from (w.replies, w.last_at, w.last_member, w.first_answer, w.score);
end $$;

-- Posts ------------------------------------------------------------------------------------------

create or replace function forum.posts_search() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  new.search := forum.post_search((select t.language from forum.topics t where t.id = new.topic_id), new.body_md);
  return new;
end $$;
create or replace trigger posts_search before insert or update of body_md, topic_id on forum.posts
  for each row execute function forum.posts_search();

-- Once per statement: a merge that moves 500 replies counts each topic once.
create or replace function forum.posts_added() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  update forum.topics t set reply_count = t.reply_count + a.replies,
    last_post_member_id = case when a.last_at >= t.last_activity_at or t.last_post_member_id is null then a.last_member else t.last_post_member_id end,
    last_activity_at = greatest(t.last_activity_at, a.last_at),
    first_answer_at = least(t.first_answer_at, a.first_answer)
  from (
    select n.topic_id, count(*)::integer as replies, max(n.created_at) as last_at,
      (array_agg(n.author_id order by n.created_at desc, n.id desc))[1] as last_member,
      min(n.created_at) filter (where n.author_id <> o.author_id) as first_answer
    from new_rows n join forum.topics o on o.id = n.topic_id join forum.members m on m.id = n.author_id and not m.shadow_banned
    where n.position > 1 and n.state = 'published' group by n.topic_id) a
  where t.id = a.topic_id;
  perform forum.add_to_members(array_agg(a.author_id), array_agg(0), array_agg(a.n), array_agg(0))
  from (select n.author_id, count(*)::integer as n from new_rows n join forum.topics t on t.id = n.topic_id and t.state = 'published'
        where n.position > 1 and n.state = 'published' group by n.author_id) a;
  return null;
end $$;
create or replace trigger posts_added after insert on forum.posts
  referencing new table as new_rows for each statement execute function forum.posts_added();

create or replace function forum.posts_changed() returns trigger
language plpgsql security definer set search_path = '' as $$
declare
  v_posts bigint[];
  v_topics bigint[];
begin
  -- A statement that touches no row fires this too, and the statements below would call each other for ever.
  if not exists (select 1 from new_rows) then return null; end if;
  select array_agg(distinct n.id), array_agg(distinct x.topic_id) into v_posts, v_topics
  from new_rows n join old_rows o on o.id = n.id cross join lateral (values (o.topic_id), (n.topic_id)) x(topic_id)
  where (o.state, o.topic_id, o.position, o.author_id) is distinct from (n.state, n.topic_id, n.position, n.author_id);
  if v_posts is not null then
    -- An accepted answer that is removed or moved elsewhere is no answer any more.
    update forum.topics t set solution_post_id = null from new_rows n
    where n.id = any (v_posts) and t.solution_post_id = n.id and (n.state <> 'published' or n.topic_id <> t.id);
    perform forum.recount_topics(v_topics);
    perform forum.add_to_members(array_agg(d.author_id), array_agg(0), array_agg(d.n), array_agg(0))
    from (select c.author_id, sum(c.n)::integer as n
          from (select o.author_id, o.topic_id, o.position, o.state, -1 as n from old_rows o where o.id = any (v_posts)
                union all select n.author_id, n.topic_id, n.position, n.state, 1 from new_rows n where n.id = any (v_posts)) c
          join forum.topics t on t.id = c.topic_id and t.state = 'published'
          where c.position > 1 and c.state = 'published' group by c.author_id having sum(c.n) <> 0) d;
  end if;
  -- A topic is voted through its first post.
  update forum.topics t set score = n.score from new_rows n
  where n.position = 1 and t.id = n.topic_id and t.score <> n.score;
  return null;
end $$;
create or replace trigger posts_changed after update on forum.posts
  referencing old table as old_rows new table as new_rows for each statement execute function forum.posts_changed();

-- Content is removed with a state; rows go away only by hand. Whatever leaves with its topic was
-- already taken out by topics_leaving.
create or replace function forum.posts_leaving() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  update forum.topics set solution_post_id = null where solution_post_id = old.id;
  return old;
end $$;
create or replace trigger posts_leaving before delete on forum.posts for each row execute function forum.posts_leaving();

create or replace function forum.posts_removed() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  perform forum.recount_topics((select array_agg(distinct o.topic_id) from old_rows o));
  perform forum.add_to_members(array_agg(a.author_id), array_agg(0), array_agg(a.n), array_agg(0))
  from (select o.author_id, -count(*)::integer as n from old_rows o join forum.topics t on t.id = o.topic_id and t.state = 'published'
        where o.position > 1 and o.state = 'published' group by o.author_id) a;
  return null;
end $$;
create or replace trigger posts_removed after delete on forum.posts
  referencing old table as old_rows for each statement execute function forum.posts_removed();

-- Topics -----------------------------------------------------------------------------------------

create or replace function forum.topics_prepare() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  if tg_op = 'INSERT' then
    new.last_activity_at := new.created_at;
    new.search := forum.topic_search(new.language, new.title, '');
  else
    if (new.title, new.language) is distinct from (old.title, old.language) then
      new.search := forum.topic_search(new.language, new.title, forum.tag_text(new.id));
    end if;
    if new.solution_post_id is distinct from old.solution_post_id then
      new.solved_at := case when new.solution_post_id is not null then now() end;
    end if;
  end if;
  return new;
end $$;
create or replace trigger topics_prepare before insert or update of title, language, solution_post_id on forum.topics
  for each row execute function forum.topics_prepare();

-- Published topics that appear (1) or go (-1): their category and their author. Arrays of one entry
-- per topic; null when there is none.
create or replace function forum.count_topics(p_categories bigint[], p_authors bigint[], p_replies integer[], p_signs integer[]) returns void
language plpgsql security definer set search_path = '' as $$
begin
  if coalesce(cardinality(p_categories), 0) = 0 then return; end if;
  if cardinality(p_categories) > 1 then
    perform 1 from forum.categories c where c.id = any (p_categories) order by c.id for no key update;
  end if;
  update forum.categories c set topic_count = c.topic_count + d.topics, post_count = c.post_count + d.replies
  from (select u.category_id, sum(u.sign) as topics, sum(u.sign * u.replies) as replies
        from unnest(p_categories, p_authors, p_replies, p_signs) u(category_id, author_id, replies, sign)
        join forum.members m on m.id = u.author_id and not m.shadow_banned group by u.category_id) d
  where c.id = d.category_id and (d.topics <> 0 or d.replies <> 0);
  perform forum.add_to_members(array_agg(d.author_id), array_agg(d.n), array_agg(0), array_agg(0))
  from (select u.author_id, sum(u.sign)::integer as n from unnest(p_authors, p_signs) u(author_id, sign)
        group by u.author_id having sum(u.sign) <> 0) d;
end $$;

create or replace function forum.topics_added() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  perform forum.count_topics(array_agg(n.category_id), array_agg(n.author_id), array_agg(n.reply_count), array_agg(1))
  from new_rows n where n.state = 'published';
  return null;
end $$;
create or replace trigger topics_added after insert on forum.topics
  referencing new table as new_rows for each statement execute function forum.topics_added();

create or replace function forum.topics_changed() returns trigger
language plpgsql security definer set search_path = '' as $$
declare
  v_ids bigint[];
begin
  -- A statement that touches no row fires this too, and the statements below would call each other for ever.
  if not exists (select 1 from new_rows) then return null; end if;
  select array_agg(n.id) into v_ids from new_rows n join old_rows o on o.id = n.id
  where (o.state, o.category_id, o.author_id, o.reply_count, o.solution_post_id)
    is distinct from (n.state, n.category_id, n.author_id, n.reply_count, n.solution_post_id);
  if v_ids is not null then
    perform forum.count_topics(array_agg(c.category_id), array_agg(c.author_id), array_agg(c.reply_count), array_agg(c.sign))
    from (select o.category_id, o.author_id, o.reply_count, -1 as sign from old_rows o where o.id = any (v_ids) and o.state = 'published'
          union all select n.category_id, n.author_id, n.reply_count, 1 from new_rows n where n.id = any (v_ids) and n.state = 'published') c;
    perform forum.move_topics((select array_agg(o.id) from old_rows o join new_rows n on n.id = o.id where o.state = 'published' and n.state <> 'published'), -1);
    perform forum.move_topics((select array_agg(n.id) from old_rows o join new_rows n on n.id = o.id where o.state <> 'published' and n.state = 'published'), 1);
    -- Accepted answers, except one's own.
    perform forum.add_to_members(array_agg(d.author_id), array_agg(0), array_agg(0), array_agg(d.n))
    from (select p.author_id, sum(c.sign)::integer as n
          from (select o.solution_post_id, o.author_id, -1 as sign from old_rows o where o.id = any (v_ids) and o.state = 'published'
                union all select n.solution_post_id, n.author_id, 1 from new_rows n where n.id = any (v_ids) and n.state = 'published') c
          join forum.posts p on p.id = c.solution_post_id and p.author_id <> c.author_id
          group by p.author_id having sum(c.sign) <> 0) d;
    delete from forum.reputation_events e using old_rows o join new_rows n on n.id = o.id
    where o.solution_post_id is distinct from n.solution_post_id and e.post_id = o.solution_post_id and e.kind = 'solution';
    perform forum.give_points(p.author_id, n.author_id, p.id, 'solution', now())
    from old_rows o join new_rows n on n.id = o.id join forum.posts p on p.id = n.solution_post_id
    where o.solution_post_id is distinct from n.solution_post_id and p.author_id is distinct from forum.me();
  end if;
  -- The replies are read in the language of their topic.
  update forum.posts p set search = forum.post_search(n.language, p.body_md)
  from old_rows o join new_rows n on n.id = o.id where o.language <> n.language and p.topic_id = n.id;
  return null;
end $$;
create or replace trigger topics_changed after update on forum.topics
  referencing old table as old_rows new table as new_rows for each statement execute function forum.topics_changed();

-- Before a topic's row goes away, while its replies and tags are still there.
create or replace function forum.topics_leaving() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  if old.state = 'published' then
    perform forum.move_topics(array[old.id], -1);
    perform forum.add_to_members(array[p.author_id], array[0], array[0], array[-1])
    from forum.posts p where p.id = old.solution_post_id and p.author_id <> old.author_id;
  end if;
  return old;
end $$;
create or replace trigger topics_leaving before delete on forum.topics for each row execute function forum.topics_leaving();

create or replace function forum.topics_removed() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  perform forum.count_topics(array_agg(o.category_id), array_agg(o.author_id), array_agg(o.reply_count), array_agg(-1))
  from old_rows o where o.state = 'published';
  return null;
end $$;
create or replace trigger topics_removed after delete on forum.topics
  referencing old table as old_rows for each statement execute function forum.topics_removed();

-- Tags -------------------------------------------------------------------------------------------

create or replace function forum.count_tags(p_topics bigint[], p_tags bigint[], p_signs integer[]) returns void
language plpgsql security definer set search_path = '' as $$
begin
  perform forum.add_to_tags(array_agg(u.tag_id), array_agg(u.sign))
  from unnest(p_topics, p_tags, p_signs) u(topic_id, tag_id, sign)
  join forum.topics t on t.id = u.topic_id and t.state = 'published' join forum.members m on m.id = t.author_id and not m.shadow_banned;
  update forum.topics t set search = forum.topic_search(t.language, t.title, forum.tag_text(t.id)) where t.id = any (p_topics);
end $$;

create or replace function forum.topic_tags_added() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  perform forum.count_tags(array_agg(n.topic_id), array_agg(n.tag_id), array_agg(1)) from new_rows n having count(*) > 0;
  return null;
end $$;
create or replace trigger topic_tags_added after insert on forum.topic_tags
  referencing new table as new_rows for each statement execute function forum.topic_tags_added();

create or replace function forum.topic_tags_removed() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  perform forum.count_tags(array_agg(o.topic_id), array_agg(o.tag_id), array_agg(-1)) from old_rows o having count(*) > 0;
  return null;
end $$;
create or replace trigger topic_tags_removed after delete on forum.topic_tags
  referencing old table as old_rows for each statement execute function forum.topic_tags_removed();

create or replace function forum.topic_tags_changed() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  perform forum.count_tags(array_agg(c.topic_id), array_agg(c.tag_id), array_agg(c.sign))
  from (select o.topic_id, o.tag_id, -1 as sign from old_rows o union all select n.topic_id, n.tag_id, 1 from new_rows n) c having count(*) > 0;
  return null;
end $$;
create or replace trigger topic_tags_changed after update on forum.topic_tags
  referencing old table as old_rows new table as new_rows for each statement execute function forum.topic_tags_changed();

-- Everything again, from the rows ------------------------------------------------------------------
-- Null: all of them. The rows are locked first, so the count that follows sees every change already
-- added to them.

create or replace function forum.recount_posts(p_posts bigint[]) returns void
language plpgsql security definer set search_path = '' as $$
begin
  perform 1 from forum.posts o where o.id = any (p_posts) order by o.id for no key update;
  update forum.posts p set score = w.score, reaction_count = w.reactions
  from (select o.id,
      (select coalesce(sum(v.value), 0)::integer from forum.votes v join forum.members m on m.id = v.member_id and not m.shadow_banned where v.post_id = o.id) as score,
      (select count(*)::integer from forum.reactions r join forum.members m on m.id = r.member_id and not m.shadow_banned where r.post_id = o.id) as reactions
    from forum.posts o where p_posts is null or o.id = any (p_posts)) w
  where p.id = w.id and (p.score, p.reaction_count) is distinct from (w.score, w.reactions);
end $$;

create or replace function forum.recount_categories(p_categories bigint[]) returns void
language plpgsql security definer set search_path = '' as $$
begin
  perform 1 from forum.categories o where o.id = any (p_categories) order by o.id for no key update;
  update forum.categories c set topic_count = w.topics, post_count = w.replies
  from (select o.id, count(m.id)::integer as topics, coalesce(sum(t.reply_count) filter (where m.id is not null), 0)::integer as replies
    from forum.categories o left join forum.topics t on t.category_id = o.id and t.state = 'published'
    left join forum.members m on m.id = t.author_id and not m.shadow_banned
    where p_categories is null or o.id = any (p_categories) group by o.id) w
  where c.id = w.id and (c.topic_count, c.post_count) is distinct from (w.topics, w.replies);
end $$;

create or replace function forum.recount_tags(p_tags bigint[]) returns void
language plpgsql security definer set search_path = '' as $$
begin
  perform 1 from forum.tags o where o.id = any (p_tags) order by o.id for no key update;
  update forum.tags g set topic_count = w.topics
  from (select o.id, count(m.id)::integer as topics
    from forum.tags o left join forum.topic_tags x on x.tag_id = o.id left join forum.topics t on t.id = x.topic_id and t.state = 'published'
    left join forum.members m on m.id = t.author_id and not m.shadow_banned
    where p_tags is null or o.id = any (p_tags) group by o.id) w
  where g.id = w.id and g.topic_count <> w.topics;
end $$;

create or replace function forum.recount_members(p_members bigint[]) returns void
language plpgsql security definer set search_path = '' as $$
begin
  perform 1 from forum.members o where o.id = any (p_members) order by o.id for no key update;
  update forum.members m set topic_count = w.topics, post_count = w.replies, solution_count = w.solutions, reputation = w.reputation
  from (select o.id,
      (select count(*)::integer from forum.topics t where t.author_id = o.id and t.state = 'published') as topics,
      (select count(*)::integer from forum.posts p join forum.topics t on t.id = p.topic_id and t.state = 'published'
       where p.author_id = o.id and p.state = 'published' and p.position > 1) as replies,
      (select count(*)::integer from forum.posts p join forum.topics t on t.solution_post_id = p.id and t.state = 'published' and t.author_id <> o.id
       where p.author_id = o.id) as solutions,
      (select coalesce(sum(e.points), 0)::integer from forum.reputation_events e where e.member_id = o.id) as reputation
    from forum.members o where p_members is null or o.id = any (p_members)) w
  where m.id = w.id and (m.topic_count, m.post_count, m.solution_count, m.reputation) is distinct from (w.topics, w.replies, w.solutions, w.reputation);
end $$;

-- Writing waits while it runs; reading does not.
create or replace function forum.recount_all() returns void
language plpgsql security definer set search_path = '' set lock_timeout = '5s' as $$
begin
  lock table forum.votes, forum.reactions, forum.posts, forum.topics, forum.topic_tags in share row exclusive mode;
  perform forum.recount_posts(null);
  perform forum.recount_topics((select array_agg(t.id) from forum.topics t));
  perform forum.recount_categories(null);
  perform forum.recount_tags(null);
  perform forum.recount_members(null);
end $$;

create or replace function forum.recount() returns void
language plpgsql security definer set search_path = '' as $$
begin
  if not forum.is_admin() then
    raise exception 'not_allowed' using errcode = 'FR403';
  end if;
  perform forum.recount_all();
end $$;

-- Sanctions --------------------------------------------------------------------------------------

-- A member starts or stops being shadow banned: their votes, reactions, topics and replies start or
-- stop counting for the others.
create or replace function forum.recount_shadow_ban(p_member bigint) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_posts bigint[];
  v_topics bigint[];
begin
  v_posts := array(select v.post_id from forum.votes v where v.member_id = p_member union select r.post_id from forum.reactions r where r.member_id = p_member);
  delete from forum.reputation_events where actor_id = p_member and kind in ('vote_up', 'vote_down', 'reaction');
  perform forum.recount_posts(v_posts);
  if not forum.is_shadow_banned(p_member) then
    perform forum.give_points(p.author_id, p_member, v.post_id, case v.value when 1 then 'vote_up' else 'vote_down' end, v.created_at)
    from forum.votes v join forum.posts p on p.id = v.post_id where v.member_id = p_member;
    perform forum.give_points(p.author_id, p_member, r.post_id, 'reaction', r.created_at)
    from (select x.post_id, min(x.created_at) as created_at from forum.reactions x where x.member_id = p_member group by x.post_id) r
    join forum.posts p on p.id = r.post_id;
  end if;
  v_topics := array(select t.id from forum.topics t where t.author_id = p_member union select p.topic_id from forum.posts p where p.author_id = p_member);
  perform forum.recount_topics(v_topics);
  perform forum.recount_categories(array(select distinct t.category_id from forum.topics t where t.id = any (v_topics)));
  perform forum.recount_tags(array(select distinct x.tag_id from forum.topic_tags x join forum.topics t on t.id = x.topic_id where t.author_id = p_member));
end $$;

create or replace function forum.members_shadow_ban() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  perform forum.recount_shadow_ban(new.id);
  return null;
end $$;
create or replace trigger members_shadow_ban after update of shadow_banned on forum.members
  for each row when (old.shadow_banned is distinct from new.shadow_banned) execute function forum.members_shadow_ban();

-- The member's state, from their sanctions in force.
create or replace function forum.apply_sanctions(p_member bigint) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_state text;
  v_shadow boolean;
begin
  -- One at a time: the next statement then sees every sanction already written.
  perform 1 from forum.members m where m.id = p_member for no key update;
  select case when bool_or(s.kind = 'ban') then 'banned' when bool_or(s.kind = 'suspension') then 'suspended' else 'active' end,
    coalesce(bool_or(s.kind = 'shadow_ban'), false) into v_state, v_shadow
  from forum.sanctions s where s.member_id = p_member and s.lifted_at is null and (s.until is null or s.until > now());
  update forum.members set state = v_state, shadow_banned = v_shadow where id = p_member and (state, shadow_banned) is distinct from (v_state, v_shadow);
  if v_state = 'banned' then
    delete from forum.sessions where member_id = p_member;
  end if;
end $$;

create or replace function forum.sanctions_changed() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  perform forum.apply_sanctions(coalesce(new.member_id, old.member_id));
  return null;
end $$;
create or replace trigger sanctions_changed after insert or update or delete on forum.sanctions
  for each row execute function forum.sanctions_changed();

-- Ends the sanctions whose time has passed. Returns when the next one ends, null when none does.
create or replace function forum.server_expire_sanctions() returns timestamptz
language plpgsql security definer set search_path = '' as $$
begin
  -- The trigger above does the rest.
  update forum.sanctions set lifted_at = until where lifted_at is null and until <= now();
  return (select min(s.until) from forum.sanctions s where s.lifted_at is null);
end $$;

-- Upkeep -----------------------------------------------------------------------------------------

-- Levels also depend on the passing of days: the members seen lately, once in a while.
create or replace function forum.server_refresh_trust_levels() returns integer
language plpgsql security definer set search_path = '' as $$
declare
  v_changed integer;
begin
  update forum.members m set trust_level = w.level
  from (select o.id, forum.trust_of(o) as level from forum.members o
        where o.role = 'member' and o.topic_count + o.post_count > 0 and o.last_seen_at > now() - interval '2 days'
        order by o.last_seen_at desc limit 5000) w
  where m.id = w.id and m.trust_level <> w.level;
  get diagnostics v_changed = row_count;
  return v_changed;
end $$;

-- A member keeps their 50 latest drafts.
create or replace function forum.drafts_bounded() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  delete from forum.drafts d where d.member_id = new.member_id and d.key in (
    select o.key from forum.drafts o where o.member_id = new.member_id order by o.updated_at desc, (o.key = new.key) desc offset 50);
  return null;
end $$;
create or replace trigger drafts_bounded after insert on forum.drafts for each row execute function forum.drafts_bounded();

revoke all on all functions in schema forum from public;
-- The first ones are for the search; the rest does the server's own work.
grant execute on function forum.text_config(text), forum.search_words(text), forum.search_query(text, text), forum.search_candidates(text, text, integer),
  forum.server_refresh_trust(bigint), forum.server_refresh_trust_levels(), forum.server_expire_sanctions(),
  forum.recount() to forum_app;
