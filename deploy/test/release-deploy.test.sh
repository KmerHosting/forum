#!/usr/bin/env bash
# release-deploy.sh in a temporary root: a stand-in for systemctl starts the builds, a small server
# stands in for GitHub. Run as root.
#   release-deploy.test.sh                     with small stand-in builds
#   release-deploy.test.sh <archive.tar.gz>    also installs that real archive, then a broken build
#                                              over it, and expects the real one back
set -Eeuo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
real="${1:+$(readlink -f "$1")}"
[[ "$(id -u)" -eq 0 ]] || { echo "skip  release-deploy.sh runs as root only"; exit 0; }
script="$root/deploy/release-deploy.sh"
T="$(mktemp -d)"
clean() {
  local file
  for file in "$T"/run/*.pid; do [[ ! -f "$file" ]] || kill "$(<"$file")" 2>/dev/null || true; done
  rm -rf -- "$T"
}
trap clean EXIT
mkdir -p "$T"/{bin,run,etc,builds}
passed=0
ok() { passed=$((passed + 1)); echo "ok    $*"; }
fail() { echo "FAIL  $*" >&2; [[ ! -f "$T/out" ]] || sed 's/^/      /' "$T/out" >&2; exit 1; }

# shellcheck disable=SC1091
. "$root/deploy/forum.kmerhosting.com.release.env"
asset="$KH_ASSET"
free_port() { python3 -I -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'; }
port="$(free_port)"; hub="$(free_port)"

# The settings of production, in the temporary root.
sed -e "s#/var/lib/forum.kmerhosting.com#$T/var#; s#127.0.0.1:28792#127.0.0.1:$port#" \
  "$root/deploy/forum.kmerhosting.com.release.env" > "$T/etc/forum.release.env"
echo "KH_HEALTH_TRIES=4" >> "$T/etc/forum.release.env"

cat > "$T/bin/systemctl" <<SYSTEMCTL
#!/usr/bin/env bash
echo "\$*" >> "$T/run/systemctl.log"
[[ "\$1" == restart ]] || exit 0
[[ -f "$T/run/server.pid" ]] && { kill "\$(<"$T/run/server.pid")" 2>/dev/null; while kill -0 "\$(<"$T/run/server.pid")" 2>/dev/null; do sleep 0.05; done; }
[[ -f "$T/run/restart-fails" ]] && { rm "$T/run/restart-fails"; exit 1; }
cd "$T/var/current" || exit 1
env -i PATH="\$PATH" HOST=127.0.0.1 PORT=$port WEB_DIST="$T/var/current/web/dist" DATABASE_URL=postgres://nobody@127.0.0.1:1/none \
  "$T/var/current/bin/kmerhosting-forum" > "$T/run/server.log" 2>&1 9>&- &
echo \$! > "$T/run/server.pid"
SYSTEMCTL
chmod +x "$T/bin/systemctl"

# make <folder> <version> <commit> good|broken: a release archive.
make() {
  local dir="$T/builds/$1" stage; stage="$(mktemp -d "$T/stage.XXXX")"
  mkdir -p "$dir" "$stage/bin"
  if [[ "$4" == good ]]; then
    cat > "$stage/bin/kmerhosting-forum" <<SERVER
#!/usr/bin/env python3
import http.server, os
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200); self.end_headers(); self.wfile.write(b"$2 $3")
    def log_message(self, *a): pass
http.server.HTTPServer(("127.0.0.1", int(os.environ["PORT"])), H).serve_forever()
SERVER
  else
    printf '#!/bin/sh\necho "this build does not start" >&2\nexit 1\n' > "$stage/bin/kmerhosting-forum"
  fi
  chmod +x "$stage/bin/kmerhosting-forum"
  echo "$2" > "$stage/VERSION"; echo "$3" > "$stage/COMMIT"
  tar -C "$stage" -czf "$dir/$asset" .
  (cd "$dir" && sha256sum "$asset" > "$asset.sha256")
}
deploy() { PATH="$T/bin:$PATH" KH_LOCK_DIR="$T/run" KH_GITHUB="http://127.0.0.1:$hub" KH_GITHUB_API="http://127.0.0.1:$hub" bash "$script" "$T/etc/forum.release.env" "$@" > "$T/out" 2>&1; }
live() { basename "$(readlink -f "$T/var/current")"; }
answer() { curl -fs --max-time 3 "http://127.0.0.1:$port/api/health"; }

# --- an archive on this server ---
make one v1.0.0 aaaaaaaaaaaaaaaaaaaa good
make bad v1.0.1 bbbbbbbbbbbbbbbbbbbb broken
make two v1.0.2 cccccccccccccccccccc good
deploy "$T/builds/one/$asset" || fail "the first install"
[[ "$(live)" == v1.0.0+aaaaaaaaaaaa && "$(answer)" == v1.0.0* ]] || fail "the first install is not live"
ok "a local archive is installed"
restarts="$(grep -c ^restart "$T/run/systemctl.log")"
deploy "$T/builds/one/$asset" && grep -q 'already at' "$T/out" && [[ "$(grep -c ^restart "$T/run/systemctl.log")" == "$restarts" ]] || fail "the same archive restarted the service"
ok "the same archive again changes nothing"
if deploy "$T/builds/bad/$asset"; then fail "a build that does not start was accepted"; fi
[[ "$(live)" == v1.0.0+aaaaaaaaaaaa && "$(answer)" == v1.0.0* ]] || fail "the previous build is not back"
grep -q 'previous build is back and healthy' "$T/out" || fail "nothing says that the previous build is back"
ok "a failed health check brings the previous build back"
deploy "$T/builds/bad/$asset" && grep -q 'failed here before' "$T/out" || fail "a failed build was tried again"
ok "a failed build is not tried again by itself"
touch "$T/run/restart-fails"
if deploy "$T/builds/two/$asset"; then fail "a restart that fails was accepted"; fi
[[ "$(live)" == v1.0.0+aaaaaaaaaaaa && "$(answer)" == v1.0.0* ]] || fail "after a failed restart the previous build is not back"
ok "a restart that fails brings the previous build back"
KH_FORCE=1 deploy "$T/builds/two/$asset" && [[ "$(answer)" == v1.0.2* ]] || fail "KH_FORCE=1 did not install"
ok "KH_FORCE=1 tries a failed build again"
cp -r "$T/builds/one" "$T/builds/changed"; echo x >> "$T/builds/changed/$asset"
if deploy "$T/builds/changed/$asset"; then fail "a changed archive was accepted"; fi
grep -q 'SHA-256 mismatch' "$T/out" && [[ "$(answer)" == v1.0.2* ]] || fail "a changed archive changed something"
rm "$T/builds/changed/$asset.sha256"
if deploy "$T/builds/changed/$asset"; then fail "an archive without its checksum was accepted"; fi
ok "a changed archive, or one without its checksum, is refused"

# --- releases on GitHub, public then private ---
token="github_pat_TESTONLY$(openssl rand -hex 8)"
(umask 077; printf '%s\n' "$token" > "$T/etc/token")
make v1.0.3 v1.0.3 99999999999999999999 good
make v1.1.0 v1.1.0 dddddddddddddddddddd good
cat > "$T/run/hub.py" <<'HUB'
import http.server, json, os, sys
port, builds, token, log, asset = int(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4], sys.argv[5]
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def reply(self, code, body=b"", **headers):
        self.send_response(code)
        for k, v in headers.items(): self.send_header(k, v)
        self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body)
    def do_HEAD(self): self.do_GET()
    def do_GET(self):
        auth = self.headers.get("Authorization")
        if self.path.startswith("/files/"):
            open(log, "a").write("token sent to the file host\n" if auth else "file\n")
            return self.reply(200, open(os.path.join(builds, self.path[7:]), "rb").read())
        web = "/KmerHosting/forum/releases/"
        if self.path == web + "latest": return self.reply(302, Location=web + "tag/v1.0.3")
        if self.path == web + "tag/v1.0.3": return self.reply(200)
        if self.path.startswith(web + "download/v1.0.3/"): return self.reply(302, Location="/files/v1.0.3/" + self.path.rsplit("/", 1)[1])
        if auth != "Bearer " + token: return self.reply(404, b"{}")
        prefix = "/repos/KmerHosting/forum/releases/"
        rest = self.path[len(prefix):] if self.path.startswith(prefix) else ""
        if rest.startswith("assets/"):
            name = asset + (".sha256" if rest.endswith("2") else "")
            if self.headers.get("Accept") != "application/octet-stream": return self.reply(200, b"{}")
            return self.reply(302, Location=f"http://localhost:{port}/files/v1.1.0/{name}")
        releases = {"latest": "v1.1.0", "tags/v1.1.0": "v1.1.0", "tags/v1.2.0": "v1.2.0"}
        if rest not in releases: return self.reply(404, b"{}")
        assets = [{"id": 1, "name": asset, "state": "uploaded"}, {"id": 2, "name": asset + ".sha256", "state": "uploaded"}]
        if releases[rest] == "v1.2.0": assets.pop()
        self.reply(200, json.dumps({"tag_name": releases[rest], "assets": assets}).encode())
http.server.ThreadingHTTPServer(("", port), H).serve_forever()
HUB
python3 -I "$T/run/hub.py" "$hub" "$T/builds" "$token" "$T/run/hub.log" "$asset" & echo $! > "$T/run/hub.pid"
for _ in $(seq 50); do curl -s -o /dev/null "http://127.0.0.1:$hub/" && break; sleep 0.1; done
deploy || fail "the latest release of a public repository"
[[ "$(live)" == v1.0.3 && "$(answer)" == v1.0.3* ]] || fail "v1.0.3 is not live"
if deploy v1.0.9; then grep -q 'nothing changed' "$T/out" || fail "an unknown public release changed something"; fi
ok "the latest release of a public repository is installed without a token"
echo "KH_TOKEN_FILE=$T/etc/token" >> "$T/etc/forum.release.env"
deploy || fail "the latest release of a private repository"
[[ "$(live)" == v1.1.0 && "$(answer)" == v1.1.0* ]] || fail "v1.1.0 is not live"
ok "the latest release of a private repository is installed with a token"
! grep -q 'token sent' "$T/run/hub.log" || fail "the token went to the host of the files"
! grep -qF "$token" "$T/out" || fail "the token is in the output"
KH_FORCE=1 PATH="$T/bin:$PATH" KH_LOCK_DIR="$T/run" KH_GITHUB_API="http://127.0.0.1:$hub" bash -x "$script" "$T/etc/forum.release.env" v1.1.0 > "$T/trace" 2>&1 || fail "the same tag with KH_FORCE=1"
! grep -E '^\++ (curl|python3|github) ' "$T/trace" | grep -qF "$token" || fail "the token is on a command line"
ok "the token is in no output, on no command line, and goes to the API only"
deploy v1.2.0 && grep -q 'nothing changed' "$T/out" && [[ "$(live)" == v1.1.0 ]] || fail "a release without its checksum"
ok "a release still being uploaded is left for the next run"
if deploy v9.9.9; then fail "an unknown tag was accepted"; fi
chmod 0644 "$T/etc/token"
if KH_FORCE=1 deploy v1.1.0; then fail "a token that others can read was used"; fi
ok "an unknown tag and a token that others can read are refused"

# --- what stays ---
make four v1.3.0 eeeeeeeeeeeeeeeeeeee good
deploy "$T/builds/four/$asset" || fail "v1.3.0"
[[ "$(find "$T/var/releases" -mindepth 1 -maxdepth 1 -type d | wc -l)" -le 3 && -d "$T/var/releases/v1.1.0" ]] || fail "old releases: $(ls "$T/var/releases")"
ok "the newest releases stay, with the previous one"

# --- a real archive ---
if [[ -n "$real" ]]; then
  deploy "$real" || { cat "$T/run/server.log" >&2; fail "the real archive"; }
  before="$(live)"
  answer | grep -q '"service":"kmerhosting-forum"' || fail "the real server does not answer"
  ok "the real archive is installed: $before"
  make bad2 v9.0.0 ffffffffffffffffffff broken
  if deploy "$T/builds/bad2/$asset"; then fail "the broken build was accepted"; fi
  [[ "$(live)" == "$before" ]] && answer | grep -q '"service":"kmerhosting-forum"' || fail "the real build is not back"
  ok "the real build is back after a broken one"
  sed 's/^/      /' "$T/out"
fi
echo "$passed checks passed"
