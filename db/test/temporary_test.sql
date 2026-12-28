-- Whoever holds the password of forum_app can create temporary objects. None of them may run with the
-- rights of the functions' owner. In a file of its own: a function reads its types once per session.
set role forum_app;
create function pg_temp.told(value pg_catalog.text) returns boolean language plpgsql as $$
begin
  if current_user <> 'forum_app' then raise exception 'ran as %', current_user using errcode = 'FR999'; end if;
  return true;
end $$;
create domain pg_temp.text as pg_catalog.text check (pg_temp.told(value));
create domain pg_temp.uuid as pg_catalog.uuid check (pg_temp.told(value::pg_catalog.text));
create domain pg_temp.jsonb as pg_catalog.jsonb check (pg_temp.told(value::pg_catalog.text));
select test.equal('a name'::pg_catalog.text, forum.server_handle_refusal('\x00'::bytea, 'support'::pg_catalog.text), 'handle_reserved'::pg_catalog.text);
select test.equal('the rules'::pg_catalog.text, pg_catalog.jsonb_typeof(forum.server_safety_rules()), 'object'::pg_catalog.text);
select test.equal('a session'::pg_catalog.text, (select count(*) from forum.server_read_session('\x00'::bytea, true)), 0::bigint);
