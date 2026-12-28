#!/usr/bin/env bash
# Builds the release archive, here or in GitHub Actions (artifacts.yml runs this same script):
#   scripts/package.sh [output directory, default release/]
# writes kmerhosting-forum-x86_64-linux.tar.gz and its .sha256. Needs bun, Rust with the target
# x86_64-unknown-linux-musl, musl-gcc (musl-tools), curl, file and a clean checkout.
#
# In the archive: bin/kmerhosting-forum (static, runs on any x86_64 Linux), web/dist (pages, texts
# and files, read at run time), db/ (the SQL of this version and the storage bucket), deploy/,
# scripts/ (what runs on the server), DEPLOY-PROD.md, VERSION and COMMIT. The Edge Functions are not
# in it: they are deployed from KmerHosting/kmerhosting-supabase. The search model is not either:
# see deploy/fetch-search-model.sh.
#
# KH_JOBS=3 limits the compiler. KH_ALLOW_DIRTY=1 packages uncommitted changes (never for a release).
set -Eeuo pipefail
umask 022

root="$(cd "$(dirname "$0")/.." && pwd)"
asset=kmerhosting-forum-x86_64-linux.tar.gz
target=x86_64-unknown-linux-musl
mkdir -p "${1:-$root/release}"
out="$(cd "${1:-$root/release}" && pwd)"

fail() { echo "package.sh: $*" >&2; exit 1; }
for tool in bun cargo musl-gcc curl file git; do command -v "$tool" >/dev/null || fail "$tool is missing"; done
version="$(<"$root/version.txt")"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+([.+-][0-9A-Za-z.+-]+)?$ ]] || fail "version.txt: '$version' is not a version"
[[ -z "$(git -C "$root" status --porcelain)" || "${KH_ALLOW_DIRTY:-0}" == 1 ]] \
  || fail "commit your changes first: the archive must match one commit (KH_ALLOW_DIRTY=1 to go on)"
commit="$(git -C "$root" rev-parse HEAD)"

echo "== web"
(cd "$root/web" && bun install --frozen-lockfile && bun run build)
for file in _pages/en.html _messages/en.json _assets favicon.ico; do
  [[ -e "$root/web/dist/$file" ]] || fail "the web build has no $file"
done

echo "== server"
(cd "$root/server" && cargo build --release --locked --target "$target" ${KH_JOBS:+-j "$KH_JOBS"})
binary="${CARGO_TARGET_DIR:-$root/server/target}/$target/release/kmerhosting-forum"
file -b "$binary" | grep -Eq 'static(-pie|ally)? linked' || fail "the binary is not static: $(file -b "$binary")"
[[ "$("$binary" --version)" == "$version" ]] || fail "server/Cargo.toml is not at $version"

echo "== archive"
work="$(mktemp -d)"
server=""
trap '[[ -z "$server" ]] || kill "$server" 2>/dev/null || true; rm -rf -- "$work"' EXIT
stage="$work/stage"
install -D -m 0755 "$binary" "$stage/bin/kmerhosting-forum"
install -d "$stage/web" "$stage/db" "$stage/scripts"
cp -r "$root/web/dist" "$stage/web/dist"
rm -rf -- "$stage/web/dist/.vite" "$stage/web/dist/media"      # build notes, images of a local run
cp "$root"/db/0*.sql "$root/functions/storage-bucket.sql" "$stage/db/"
cp -r "$root/deploy" "$stage/deploy"
rm -rf -- "$stage/deploy/test"
cp "$root/scripts/export-sqlite.sh" "$stage/scripts/"
cp "$root/DEPLOY-PROD.md" "$stage/"
printf 'v%s\n' "$version" > "$stage/VERSION"
printf '%s\n' "$commit" > "$stage/COMMIT"
# The same files give the same archive: names sorted, one date, no owner.
tar -C "$stage" --owner=0 --group=0 --numeric-owner --sort=name --mode='u=rwX,go=rX' \
  --mtime="@$(git -C "$root" show -s --format=%ct HEAD)" -cf - . | gzip -9n > "$work/$asset"

echo "== check: unpacked elsewhere, it starts and answers without a database"
mkdir "$work/check"
tar -xzf "$work/$asset" -C "$work/check"
port="${KH_CHECK_PORT:-28799}"
(cd / && exec env -i DATABASE_URL=postgres://nobody@127.0.0.1:1/none PORT="$port" WEB_DIST="$work/check/web/dist" \
  "$work/check/bin/kmerhosting-forum") > "$work/server.log" 2>&1 &
server=$!
answer=""
for _ in $(seq 1 100); do
  answer="$(curl -fs --max-time 2 "http://127.0.0.1:$port/api/health" || true)"
  [[ -n "$answer" ]] && break
  kill -0 "$server" 2>/dev/null || break
  sleep 0.2
done
kill -0 "$server" 2>/dev/null && [[ "$answer" == *'"kmerhosting-forum"'*"\"$version\""* ]] \
  || { cat "$work/server.log" >&2; fail "the unpacked server did not answer /api/health with $version"; }
style="$(grep -o '/_assets/[^"]*\.css' "$work/check/web/dist/_pages/en.html" | head -n1)"
[[ -n "$style" && "$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port$style")" == 200 ]] || fail "the style sheet is not served"
kill "$server"; wait "$server" || true; server=""

# The archive first, its checksum last: a server takes both or nothing.
mv -f "$work/$asset" "$out/$asset"
(cd "$out" && sha256sum "$asset" > "$asset.sha256")
echo "v$version ($commit)"
echo "$out/$asset: $(du -h "$out/$asset" | cut -f1)"
cat "$out/$asset.sha256"
