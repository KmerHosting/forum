#!/usr/bin/env bash
# Rebuilds a test database from scratch: reset.sh <database name>.
# FORUM_TEST_PG (default 127.0.0.1:55432) is a throwaway supabase/postgres container.
set -euo pipefail
db="${1:?usage: reset.sh <database>}"; here="$(cd "$(dirname "$0")/.." && pwd)"
[[ "$db" =~ ^forum_[a-z0-9_]+$ ]] || { echo "The database name must start with forum_" >&2; exit 1; }
hostport="${FORUM_TEST_PG:-127.0.0.1:55432}"; export PGHOST="${hostport%:*}" PGPORT="${hostport#*:}" PGPASSWORD=postgres PGOPTIONS='--client-min-messages=warning'
case "$PGHOST" in 127.0.0.1|localhost) ;; *) echo "Tests run on a local database only." >&2; exit 1;; esac
psql -qX -U supabase_admin -d postgres -v ON_ERROR_STOP=1 -c "drop database if exists $db with (force)" -c "create database $db owner postgres"
sql() { psql -qX -U postgres -d "$db" -v ON_ERROR_STOP=1 "$@"; }
sql -c "create schema if not exists auth; create schema if not exists extensions"
sql -f "$here/test/stub.sql"
# Twice: every file must be safe to run again.
for pass in 1 2; do for f in "$here"/0[0-9][0-9]_*.sql; do sql -f "$f" >/dev/null || { echo "failed: $f (pass $pass)" >&2; exit 1; }; done; done
sql -f "$here/test/dev.sql"
psql -qX -U supabase_admin -d postgres -c "do \$\$ begin if exists (select 1 from pg_roles where rolname='forum_app') then alter role forum_app with login password 'forum_app' connection limit 100; end if; end \$\$"
echo "ready: postgres://forum_app:forum_app@$PGHOST:$PGPORT/$db"
