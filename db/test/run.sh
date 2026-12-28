#!/usr/bin/env bash
# Rebuilds a test database and runs every *_test.sql on it: run.sh <database name>.
set -euo pipefail
db="${1:?usage: run.sh <database>}"; here="$(cd "$(dirname "$0")" && pwd)"
"$here/reset.sh" "$db" >/dev/null
hostport="${FORUM_TEST_PG:-127.0.0.1:55432}"; export PGHOST="${hostport%:*}" PGPORT="${hostport#*:}" PGPASSWORD=postgres PGOPTIONS='--client-min-messages=warning'
# A superuser, only to become the role each test speaks for: postgres or forum_app.
sql() { psql -qXAt -U supabase_admin -d "$db" -v ON_ERROR_STOP=1 "$@"; }
sql -f "$here/helpers.sql"
failed=0
for f in "$here"/*_test.sql; do
  if sql -f "$f" >/dev/null; then echo "ok      $(basename "$f")"; else echo "FAILED  $(basename "$f")"; failed=1; fi
done
echo "checks passed: $(sql -c 'select last_value - 1 from test.passed')"
exit "$failed"
