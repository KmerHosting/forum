-- Always the last file: whatever the other files created, no table stays without row level security
-- and no function can be called by a role it was not granted to. Postgres gives every new function
-- to everyone, and a default for one schema cannot take that back.
set lock_timeout = '2s';

do $$
declare
  t text;
begin
  for t in select c.relname from pg_class c where c.relnamespace = 'forum'::regnamespace and c.relkind in ('r', 'p') and not c.relrowsecurity loop
    execute format('alter table forum.%I enable row level security', t);
  end loop;
end $$;

-- With an empty search_path Postgres looks for types and tables in the caller's temporary schema
-- first: a type named "text" created there would run its own checks with the rights of the function's
-- owner. Named last, that schema is never used.
do $$
declare
  f regprocedure;
begin
  for f in select p.oid::regprocedure from pg_proc p where p.pronamespace = 'forum'::regnamespace and p.prokind = 'f' loop
    execute format('alter function %s set search_path = pg_catalog, pg_temp', f);
  end loop;
end $$;

revoke all on all tables in schema forum from public;
revoke all on all functions in schema forum from public;
