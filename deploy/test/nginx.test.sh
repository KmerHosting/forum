#!/usr/bin/env bash
# The nginx site on local ports, in front of a stand-in for the forum's server: what reaches it, what
# is kept, and that events are passed on at once. Skipped without nginx.
set -Eeuo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
export PATH="$PATH:/usr/sbin"
command -v nginx >/dev/null || { echo "skip  nginx is not here"; exit 0; }
T="$(mktemp -d)"
chmod 0755 "$T"
backend=""
trap '[[ -z "$backend" ]] || kill "$backend" 2>/dev/null || true; [[ ! -f "$T/nginx.pid" ]] || nginx -p "$T" -c "$T/nginx.conf" -s stop 2>/dev/null || true; sleep 0.2; rm -rf -- "$T"' EXIT
fail() { echo "FAIL  $*" >&2; tail -n 20 "$T/error.log" >&2 2>/dev/null || true; exit 1; }
ok() { echo "ok    $*"; }
read -r http https app < <(python3 -I -c '
import socket
s = [socket.socket() for _ in range(3)]
[x.bind(("127.0.0.1", 0)) for x in s]
print(*[x.getsockname()[1] for x in s])')

openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=forum.kmerhosting.com -keyout "$T/privkey.pem" -out "$T/fullchain.pem" 2>/dev/null
mkdir -p "$T/cache" "$T/www/.well-known/acme-challenge" "$T/tmp"
echo challenge > "$T/www/.well-known/acme-challenge/kh-test"
render() {
  sed -E "s#listen 80;#listen 127.0.0.1:$http;#; s#listen 443 ssl http2;#listen 127.0.0.1:$https ssl http2;#; /listen \[::\]/d
    s#/etc/letsencrypt/live/forum.kmerhosting.com#$T#; /options-ssl-nginx|ssl_dhparam/d
    s#/var/cache/nginx/forum.kmerhosting.com#$T/cache#; s#/var/www/forum.kmerhosting.com#$T/www#; s#127.0.0.1:28792#127.0.0.1:$app#" "$root/deploy/$1"
}
render forum.kmerhosting.com.conf > "$T/site.conf"
user=""; [[ "$(id -u)" -ne 0 ]] || user="user root;"
cat > "$T/nginx.conf" <<CONF
$user
pid $T/nginx.pid;
error_log $T/error.log;
events {}
http {
  access_log off;
  client_body_temp_path $T/tmp/body; proxy_temp_path $T/tmp/proxy; fastcgi_temp_path $T/tmp/f; uwsgi_temp_path $T/tmp/u; scgi_temp_path $T/tmp/s;
  include $T/site.conf;
}
CONF
cat > "$T/app.py" <<'APP'
import http.server, json, sys, time
count = {}
class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def do_GET(self):
        path = self.path.split("?")[0]
        count[self.path] = count.get(self.path, 0) + 1
        if path == "/api/events":
            self.send_response(200); self.send_header("Content-Type", "text/event-stream"); self.send_header("Connection", "close"); self.end_headers()
            for n in range(2): self.wfile.write(b"data: %d\n\n" % n); self.wfile.flush(); time.sleep(3)
            self.close_connection = True; return
        if path.startswith("/_assets/missing"): cache = "no-store"
        elif path.startswith("/_"): cache = "public, max-age=31536000, immutable"
        else: cache = "private, no-cache"
        size = len(self.rfile.read(int(self.headers.get("Content-Length") or 0)))
        body = json.dumps({"n": count[self.path], "size": size, "headers": {k.lower(): v for k, v in self.headers.items()}}).encode()
        self.send_response(200); self.send_header("Cache-Control", cache); self.send_header("Vary", "accept-encoding"); self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body)
    do_POST = do_GET
http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), H).serve_forever()
APP
nginx -t -q -p "$T" -c "$T/nginx.conf" || fail "nginx refuses forum.kmerhosting.com.conf"
ok "nginx accepts forum.kmerhosting.com.conf"
python3 -I "$T/app.py" "$app" & backend=$!
nginx -p "$T" -c "$T/nginx.conf" || fail "nginx does not start"
# The name is this machine: never through a proxy.
site() { curl -sk --max-time 10 --noproxy forum.kmerhosting.com --resolve "forum.kmerhosting.com:$https:127.0.0.1" "$@"; }
at="https://forum.kmerhosting.com:$https"
for _ in $(seq 50); do [[ "$(site -o /dev/null -w '%{http_code}' "$at/")" == 200 ]] && break; sleep 0.1; done

got="$(curl -s -o /dev/null -w '%{http_code} %{redirect_url}' -H 'Host: forum.kmerhosting.com' "http://127.0.0.1:$http/topics/12?a=1")"
[[ "$got" == "301 https://forum.kmerhosting.com/topics/12?a=1" ]] || fail "plain HTTP answers: $got"
[[ "$(curl -s -H 'Host: forum.kmerhosting.com' "http://127.0.0.1:$http/.well-known/acme-challenge/kh-test")" == challenge ]] || fail "the certificate challenge is not served"
ok "plain HTTP goes to https, the certificate challenge does not"

headers="$(site -H 'X-Forwarded-For: 192.0.2.1' -H 'CF-Connecting-IP: 198.51.100.7' "$at/" | python3 -I -c '
import json, sys
h = json.load(sys.stdin)["headers"]
print(h["x-forwarded-for"], h["cf-connecting-ip"], h["host"], h["x-forwarded-proto"], sep="|")')"
[[ "$headers" == "192.0.2.1, 127.0.0.1|198.51.100.7|forum.kmerhosting.com|https" ]] || fail "headers: $headers"
ok "the caller is the last entry of X-Forwarded-For, CF-Connecting-IP is passed on"

head -c 8404992 /dev/zero > "$T/most"     # 8 MB and the 16 KB of the form
head -c 9500000 /dev/zero > "$T/over"
[[ "$(site --data-binary "@$T/most" "$at/api/uploads" | grep -o '"size": [0-9]*')" == '"size": 8404992' ]] || fail "the largest upload does not pass"
[[ "$(site -o /dev/null -w '%{http_code}' --data-binary "@$T/over" "$at/api/uploads")" == 413 ]] || fail "a body of 9.5 MB passes"
ok "an upload of the largest size passes, more does not"

first="$(site -N --max-time 1 "$at/api/events" || true)"
[[ "$first" == "data: 0"* ]] || fail "the first event did not come at once: '$first'"
ok "an event is passed on at once"

for path in "/_assets/client-abc.js" "/_messages/en.json?v=1"; do
  site "$at$path" > /dev/null; [[ "$(site "$at$path" | grep -o '"n": [0-9]*')" == '"n": 1' ]] || fail "$path is asked again"
done
[[ "$(site "$at/_messages/en.json?v=2" | grep -o '"n": [0-9]*')" == '"n": 1' ]] || fail "another version is not asked"
for path in "/_assets/missing.js" "/"; do
  site "$at$path" > /dev/null; before="$(site "$at$path" | grep -oE '"n": [0-9]+')"; [[ "$(site "$at$path" | grep -oE '"n": [0-9]+')" != "$before" ]] || fail "$path is kept"
done
kill "$backend"; wait "$backend" 2>/dev/null || true; backend=""
[[ "$(site -o /dev/null -w '%{http_code}' "$at/_assets/client-abc.js")" == 200 ]] || fail "a kept file needs the server"
ok "files of the build are kept, pages and missing files are not"

render forum.kmerhosting.com.http.conf > "$T/site.conf"
nginx -t -q -p "$T" -c "$T/nginx.conf" || fail "nginx refuses forum.kmerhosting.com.http.conf"
ok "nginx accepts forum.kmerhosting.com.http.conf"
