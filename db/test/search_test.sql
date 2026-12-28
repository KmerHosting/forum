-- The search vectors: words of the language, words as written, accents, Chinese, code.
begin;
set role postgres;
select test.people();
select test.topic(1, 'anna', 'vps'), test.topic(2, 'anna', 'vps'), test.topic(3, 'anna', 'vps');
update forum.topics set title = 'Installing WordPress on a VPS', language = 'en' where id = 1;
update forum.topics set title = 'Hébergement et serveurs VPS lents', language = 'fr' where id = 2;
update forum.topics set title = '免费VPS无法连接SSH', language = 'zh-Hans' where id = 3;
create function test.found(p_language text, p_query text) returns text language sql as $$
  select coalesce(string_agg(id::text, ' ' order by id), '') from forum.topics where search @@ forum.search_query(p_language, p_query) $$;
create function test.found_posts(p_language text, p_query text) returns text language sql as $$
  select coalesce(string_agg(id::text, ' ' order by id), '') from forum.posts where search @@ forum.search_query(p_language, p_query) $$;

select test.equal('VPS in every language', test.found('de', 'vps'), '1 2 3');
select test.equal('another form of the word', test.found('en', 'install wordpress'), '1');
select test.equal('plural in French', test.found('fr', 'serveur lent'), '2');
select test.equal('without the accent', test.found('en', 'hebergement'), '2');
select test.equal('part of a Chinese sentence', test.found('zh-Hans', '连接'), '3');
select test.equal('two scripts', test.found('zh-Hans', '免费vps'), '3');
select test.equal('left out', test.found('en', 'vps -wordpress'), '2 3');
select test.equal('nothing typed', test.found('en', '  '), '');
select test.equal('signs only', test.found('en', '''"&|!(:*'), '');

insert into forum.tags (slug) values ('node.js'), ('two-factor');
insert into forum.topic_tags select 1, id from forum.tags;
select test.equal('tag', test.found('en', 'node.js') || test.found('en', 'factor'), '11');
delete from forum.topic_tags;
select test.equal('tag removed', test.found('en', 'factor'), '');
update forum.topics set title = 'Something else entirely' where id = 1;
select test.equal('new title', test.found('en', 'wordpress') || test.found('en', 'entirely'), '1');

update forum.posts set body_md = E'The servers were restarting.\n\n```\nECONNREFUSED 10.0.0.1\n```\nSee [the guide](https://example.com/secretpath) and https://example.com/otherpath' where id = 101;
select test.equal('text', test.found_posts('en', 'server restart'), '101');
select test.equal('code', test.found_posts('en', 'econnrefused'), '101');
select test.equal('addresses are left out', test.found_posts('en', 'secretpath') || test.found_posts('en', 'otherpath'), '');
select test.equal('text of a link', test.found_posts('en', 'guide'), '101');
update forum.posts set body_md = 'Les serveurs redémarraient' where id = 201;
select test.equal('read in the topic''s language', test.found_posts('fr', 'redémarrer serveur'), '201');
update forum.topics set language = 'en' where id = 2;
select test.equal('the language changed', test.found_posts('fr', 'redémarrer serveur'), '');
-- Only what everybody can read, the title first.
select test.topic(4, 'shade', 'vps'), test.topic(5, 'ben', 'vps', 'question', 'held'), test.reply(1, 2, 'ben'), test.reply(1, 3, 'shade'), test.reply(1, 4, 'ben', 'held');
update forum.posts set body_md = 'About kubernetes' where id in (102, 103, 104, 401, 501);
update forum.topics set title = 'A kubernetes question' where id in (3, 4, 5);
set role forum_app;
select test.act('shade');
select test.equal('results', (select string_agg(post_id::text, ' ' order by rank desc) from forum.search_candidates('en', 'kubernetes', 10)), '301 102');
select test.equal('at most', (select count(*) from forum.search_candidates('en', 'kubernetes', 1)), 1::bigint);
select test.equal('nothing to look for', (select count(*) from forum.search_candidates('en', '...', 10)), 0::bigint);
set role postgres;
-- As long as a post may be, and as nested as someone may make it.
select test.pass('long texts', length(forum.post_search('en', repeat('``` a ', 6600))) >= 0 and length(forum.post_search('zh-Hans', repeat('中文', 20000))) > 0 and length(forum.post_search('en', repeat('https://', 5000))) >= 0, '');
rollback;
