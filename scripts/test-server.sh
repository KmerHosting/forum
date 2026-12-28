#!/usr/bin/env bash
# Runs the server's tests: test-server.sh [database]. Each file of server/tests changes settings and leaves
# rows behind, so each one gets a database built from scratch.
set -euo pipefail
cd "$(dirname "$0")/.."
db="${1:-forum_t}"
(cd server && cargo test --locked --lib --bins)
for file in server/tests/*.rs; do
  name="$(basename "$file" .rs)"
  db/test/reset.sh "$db" > /dev/null
  (cd server && FORUM_TEST_DB="$db" cargo test --locked --test "$name")
done
