#!/usr/bin/env bash
set -Eeuo pipefail

APP_DIR="${APP_DIR:-/root/forum.kmerhosting.com}"
LIVE_DIR="${LIVE_DIR:-/var/www/forum.kmerhosting.com}"
DATA_DIR="${DATA_DIR:-/var/lib/kmerhosting/forum}"
SERVICE="${SERVICE:-forum.kmerhosting.com.service}"
BRANCH="${BRANCH:-main}"
# Root-owned, outside DATA_DIR: the application must not be able to touch what this script writes.
STATE_DIR="${STATE_DIR:-/var/lib/kmerhosting/forum-deploy}"
APP_USER="${APP_USER:-kh-forum}"
DEPLOYED_SHA_FILE="$STATE_DIR/deployed-sha"

cd "$APP_DIR"
install -d -m 0755 "$STATE_DIR" /run/lock
exec 9>"/run/lock/forum.kmerhosting.com-deploy.lock"
flock -n 9 || { echo "Another forum deployment is running."; exit 0; }
git fetch --prune origin "$BRANCH"
[[ -z "$(git status --porcelain --untracked-files=no)" ]] || { echo "Refusing deploy with tracked local changes" >&2; exit 1; }
git merge --ff-only "origin/$BRANCH"
current_sha="$(git rev-parse HEAD)"
if [[ -f "$DEPLOYED_SHA_FILE" && "$(<"$DEPLOYED_SHA_FILE")" == "$current_sha" ]] && \
   systemctl is-active --quiet "$SERVICE" && curl --fail --silent --show-error --max-time 10 https://forum.kmerhosting.com/ >/dev/null; then
  echo "Forum is already deployed at ${current_sha:0:12}."
  exit 0
fi
npm ci
npm run typecheck
npm run build
install -d -m 0755 "$DATA_DIR" "$LIVE_DIR"
id "$APP_USER" >/dev/null 2>&1 || useradd --system --user-group --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin "$APP_USER"
chown -R -h "$APP_USER:$APP_USER" "$DATA_DIR"
systemctl restart "$SERVICE"
systemctl is-active --quiet "$SERVICE"
curl --fail --silent --show-error --retry 5 --retry-delay 2 https://forum.kmerhosting.com/ >/dev/null
printf '%s\n' "$current_sha" > "$DEPLOYED_SHA_FILE"
echo "Forum deployed: ${current_sha:0:12}"
