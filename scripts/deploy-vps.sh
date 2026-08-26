#!/usr/bin/env bash
set -Eeuo pipefail

APP_DIR="${APP_DIR:-/root/forum.kmerhosting.com}"
LIVE_DIR="${LIVE_DIR:-/var/www/forum.kmerhosting.com}"
DATA_DIR="${DATA_DIR:-/var/lib/kmerhosting/forum}"
SERVICE="${SERVICE:-forum.kmerhosting.com.service}"
BRANCH="${BRANCH:-main}"

cd "$APP_DIR"
git fetch --prune origin "$BRANCH"
[[ -z "$(git status --porcelain --untracked-files=no)" ]] || { echo "Refusing deploy with tracked local changes" >&2; exit 1; }
git merge --ff-only "origin/$BRANCH"
npm ci
npm run typecheck
npm run build
install -d -m 0755 "$DATA_DIR" "$LIVE_DIR"
chown -R www-data:www-data "$DATA_DIR" "$LIVE_DIR"
systemctl restart "$SERVICE"
systemctl is-active --quiet "$SERVICE"
curl --fail --silent --show-error --retry 5 --retry-delay 2 https://forum.kmerhosting.com/ >/dev/null
echo "Forum deployed: $(git rev-parse --short HEAD)"
