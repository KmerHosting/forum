#!/usr/bin/env bash
# Checks and tests the forum's Edge Functions next to the shared files of KmerHosting/kmerhosting-supabase:
# test.sh <clone of that repository> [ref, default origin/main]. Needs deno.
set -euo pipefail
clone="${1:?usage: test.sh <kmerhosting-supabase clone> [ref]}"; ref="${2:-origin/main}"
here="$(cd "$(dirname "$0")" && pwd)"; work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
git -C "$clone" archive "$ref" supabase/functions/_shared | tar -x -C "$work"
for file in "$here"/_shared/*; do
  # Files named forum-* belong to the forum there too, once they are merged; no other name may be taken.
  [[ "$(basename "$file")" == forum-* ]] || { echo "$(basename "$file"): a shared file of the forum is named forum-*" >&2; exit 1; }
done
cp -r "$here"/_shared "$here"/forum-* "$work/supabase/functions/"
cd "$work/supabase/functions"
deno check forum-auth/index.ts forum-media/index.ts forum-mail/index.ts
deno test --allow-env _shared/forum-signature.test.ts forum-auth forum-media forum-mail
