#!/usr/bin/env bash
# forum.env.example names exactly the variables the server reads, and holds no secret.
set -Eeuo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
example="$root/deploy/forum.env.example"
fail() { echo "FAIL  $*" >&2; exit 1; }

# config.rs reads each variable by its name: value("X"), origin("X", ...). main.rs: RUST_LOG.
code="$( { sed '/#\[cfg(test)\]/,$d' "$root/server/src/config.rs" | tr -d '\n' | grep -oE '(value|origin|lookup)\( *"[A-Z_]+"' | grep -oE '[A-Z_]{2,}'
  grep -q 'try_from_default_env' "$root/server/src/main.rs" && echo RUST_LOG; } | sort -u)"
listed="$(sed -nE 's/^#?([A-Z_]+)=.*/\1/p' "$example" | sort)"
[[ "$(wc -l <<< "$code")" -ge 17 ]] || fail "the variables of config.rs were not found"
[[ -z "$(uniq -d <<< "$listed")" ]] || fail "listed twice: $(uniq -d <<< "$listed")"
diff <(echo "$code") <(echo "$listed") || fail "forum.env.example and the code differ (<: code, >: example)"
# Another file that asks for a variable would escape this list.
others="$(grep -rln 'std::env::var' "$root/server/src" | grep -v '/config.rs$' | while read -r file; do
  sed '/#\[cfg(test)\]/,$d' "$file" | grep -q 'std::env::var' && echo "$file"; done || true)"
[[ -z "$others" ]] || fail "read outside config.rs: $others"

while read -r name; do
  grep -qE "^$name=\$" "$example" || fail "$name must have no value in the example"
done < <(printf '%s\n' DATABASE_URL FORUM_AUTH_KEY FORUM_FUNCTION_SECRET FORUM_IP_HASH_KEY TURNSTILE_SITE_KEY TURNSTILE_SECRET_KEY FORUM_INSECURE_LOCAL)
echo "ok    $(wc -l <<< "$code") variables"
