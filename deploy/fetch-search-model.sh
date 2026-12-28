#!/usr/bin/env bash
# Downloads the model of the search by meaning (intfloat/multilingual-e5-small, MIT license, about
# 490 MB) into <directory>/<revision>, once, on the server:
#   deploy/fetch-search-model.sh [directory, default /var/lib/forum.kmerhosting.com/models/multilingual-e5-small]
# Then set FORUM_EMBEDDINGS_DIR to the directory it prints. The forum works without it, by words.
#
# NOT VERIFIED: huggingface.co could not be reached from the machine that wrote this script, so the
# files were never downloaded there and their checksums are not known. The revision is pinned (the one
# the MTEB benchmark names for this model). The first download writes SHA256SUMS next to the files and
# compares the weights with the SHA-256 that huggingface.co itself announces; that says the download
# is whole, not who made it. Put the sums printed at the end into SUMS below and commit them: from
# then on another file is refused.
set -Eeuo pipefail
umask 022

REPO=intfloat/multilingual-e5-small
REVISION=fd1525a9fd15316a2d503bf26ab031a61d056e98
FILES=(config.json tokenizer.json model.safetensors)
SUMS=""     # lines of sha256sum: "<sha256>  config.json", one per file

base="${1:-/var/lib/forum.kmerhosting.com/models/multilingual-e5-small}"
target="$base/$REVISION"
hub="${KH_MODEL_HUB:-https://huggingface.co}"     # overridable for tests only

if [[ -f "$target/SHA256SUMS" ]] && (cd "$target" && sha256sum --check --strict --quiet SHA256SUMS); then
  echo "already there: $target"
  exit 0
fi
install -d -m 0755 "$base"
work="$(mktemp -d "$base/.download.XXXXXX")"
trap 'rm -rf -- "$work"' EXIT

for file in "${FILES[@]}"; do
  echo "$file"
  curl -fL --retry 3 --proto '=https,http' -o "$work/$file" "$hub/$REPO/resolve/$REVISION/$file"
done

# Large files are answered with a redirect that names their SHA-256.
announced="$(curl -fsSI "$hub/$REPO/resolve/$REVISION/model.safetensors" | tr -d '\r"' | awk 'tolower($1) == "x-linked-etag:" { print $2 }')"
actual="$(sha256sum "$work/model.safetensors" | cut -d' ' -f1)"
if [[ "$announced" =~ ^[0-9a-f]{64}$ ]]; then
  [[ "$announced" == "$actual" ]] || { echo "model.safetensors is not the announced file." >&2; exit 1; }
else
  echo "warning: no SHA-256 was announced for model.safetensors" >&2
fi
if [[ -n "$SUMS" ]]; then
  (cd "$work" && sha256sum --check --strict <<< "$SUMS") || { echo "The files are not the ones this script knows." >&2; exit 1; }
fi
python3 -I -c '
import json, sys
config = json.load(open(sys.argv[1]))
sys.exit(0 if config.get("hidden_size") == 384 else "config.json: the forum needs a model with 384 numbers")
' "$work/config.json"

(cd "$work" && sha256sum "${FILES[@]}" > SHA256SUMS)
chmod 0755 "$work" && chmod 0644 "$work"/*
rm -rf -- "$target"
mv -T "$work" "$target"
trap - EXIT
[[ -n "$SUMS" ]] || { echo "First download, not compared with known checksums. Keep these:"; cat "$target/SHA256SUMS"; }
echo "FORUM_EMBEDDINGS_DIR=$target"
