#!/usr/bin/env bash
# Every check of deploy/ (CI runs it, as root because release-deploy.sh asks for it):
#   sudo deploy/test/run.sh
# release-deploy.test.sh also takes a real archive: see its first lines. Nothing here reaches the
# network, /etc, /var/lib or systemd.
set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
failed=0
for test in env units release-deploy nginx; do
  echo "== $test"
  bash "$here/$test.test.sh" || { echo "FAILED: $test"; failed=1; }
done
exit "$failed"
