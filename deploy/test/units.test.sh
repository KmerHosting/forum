#!/usr/bin/env bash
# The systemd units are valid, and say the same paths and port as the other files of deploy/.
set -Eeuo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
fail() { echo "FAIL  $*" >&2; exit 1; }
unit="$root/deploy/systemd/kmerhosting-forum.service"
# shellcheck disable=SC1091
. "$root/deploy/forum.kmerhosting.com.release.env"
grep -qx "ExecStart=$KH_LINK/bin/$KH_BINARY" "$unit" || fail "ExecStart is not the live build"
grep -qx "Environment=WEB_DIST=$KH_LINK/web/dist" "$unit" || fail "WEB_DIST is not the live build"
port="$(sed -n 's/^Environment=PORT=//p' "$unit")"
[[ "$KH_HEALTH_URL" == "http://127.0.0.1:$port/api/health" ]] || fail "the health check asks another port"
[[ "$(grep -c "proxy_pass http://127.0.0.1:$port;" "$root/deploy/forum.kmerhosting.com.conf")" == 3 ]] || fail "nginx goes to another port"
[[ "$KH_SERVICES" == "$(basename "$unit")" ]] || fail "another service is restarted"

command -v systemd-analyze >/dev/null || { echo "skip  systemd-analyze is not here"; exit 0; }
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
cp "$root"/deploy/systemd/* "$work/"
# The programs are not installed on this machine: any program will do for the check of the syntax.
sed -i -E 's#^(ExecStart=)\S+#\1/bin/true#; s#^(User|Group)=.*#\1=root#; s#^(WorkingDirectory|EnvironmentFile)=.*##' "$work"/*.service
out="$(cd "$work" && systemd-analyze verify --man=no ./*.service ./*.timer 2>&1 | grep -E "$(cd "$work" && printf '%s|' ./* | sed 's#\./##g; s#|$##')" || true)"
[[ -z "$out" ]] || fail "$out"
echo "ok    systemd-analyze verify"
