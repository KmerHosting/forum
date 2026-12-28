# Production switch: forum.kmerhosting.com

Today forum.kmerhosting.com is the previous application (Node, SQLite) on `127.0.0.1:3215`. After the
switch nginx proxies to one static Rust binary, `kmerhosting-forum`, on `127.0.0.1:28792`, which
keeps its data in the schema `forum` of the Supabase project. The two run side by side until step 9.

Do the steps in order. Each one says how to undo it. Run everything as root on the forum's server,
in one shell (some variables are used again later), unless a step says otherwise.

> **Do not merge `rewrite` into `main` before step 1.** The server still builds and deploys whatever
> `main` holds, every two minutes, with the previous application's script.

## What changes

| | Previous application | New forum |
| --- | --- | --- |
| Unit | `forum.kmerhosting.com.service` | `kmerhosting-forum.service` (same user, `kh-forum`) |
| Port | `127.0.0.1:3215` | `127.0.0.1:28792` |
| Code | built on the server from `main` | `/var/lib/forum.kmerhosting.com/current` -> `releases/<tag>` |
| Settings | in its unit | `/etc/forum.kmerhosting.com/forum.env` (root, 0600) |
| Data | `/var/lib/kmerhosting/forum/forum.sqlite` | Supabase, schema `forum`, bucket `forum-media` |
| Accounts | its own | the KmerHosting account, through dash.kmerhosting.com |
| Updates | `forum.kmerhosting.com-auto-deploy.timer` | by hand, or `forum.kmerhosting.com-release-deploy.timer` |
| Health | `/` | `GET /api/health` |

## What is needed from the owner

| What | Why | Cost |
| --- | --- | --- |
| A yes for steps 4 and 5 | they change the production Supabase project (new schema, role, bucket, three functions; no existing table is altered) | none expected on the Pro plan: a few MB, and one function call per sign-in, image or e-mail |
| The database password of the role `postgres`, or a person with access to the SQL editor | step 4 | |
| A Cloudflare Turnstile widget for `forum.kmerhosting.com` (Cloudflare dashboard > Turnstile > Add widget, mode Managed) | without its two keys, new members cannot post | free |
| Release of the dashboard with the page `/forum/sign-in/` | step 5; nobody can sign in without it | |
| Merge of `rewrite` into `main`, after step 1 | releases are made from `main` | GitHub Actions minutes: a private repository uses the plan's included minutes, then they are billed. Step 2 has a way without Actions |
| Someone who reads the review queue every day | the first two posts of each new member wait for a yes | their time |

Not used, because each would cost more: a Supabase branch, the IPv4 add-on of the database (the pooler
answers over IPv4), a third-party search or e-mail service.

## 0. Before you start

```sh
free -m                                        # available memory, see step 11
ss -ltnp 'sport = :28792'                      # nothing: the port is free
apt-get install -y curl ca-certificates openssl python3 postgresql-client sqlite3
systemctl cat forum.kmerhosting.com.service    # the previous unit as it really is: paths, port, user
systemctl list-units --all '*forum*'; systemctl list-timers --all '*forum*'
readlink -f "$(grep -Rl 'server_name forum.kmerhosting.com' /etc/nginx/sites-enabled/ /etc/nginx/conf.d/ | head -n1)"
```

This guide takes the paths above from the repository of the previous application. When the server
says something else, the server is right: write its paths down and use them below.

## 1. Stop the previous automatic deployment

```sh
systemctl disable --now forum.kmerhosting.com-auto-deploy.timer
systemctl stop forum.kmerhosting.com-auto-deploy.service
systemctl is-enabled forum.kmerhosting.com-auto-deploy.timer      # disabled
systemctl is-active forum.kmerhosting.com-auto-deploy.timer       # inactive
crontab -l 2>/dev/null | grep -i forum                            # nothing
curl -fsS -o /dev/null -w '%{http_code}\n' https://forum.kmerhosting.com/    # 200, still the previous application
```

Keep a copy of what runs now:

```sh
install -d -m 0700 /root/forum-before
cp -a /etc/systemd/system/forum.kmerhosting.com* /root/forum-before/
site="$(readlink -f "$(grep -Rl 'server_name forum.kmerhosting.com' /etc/nginx/sites-enabled/ /etc/nginx/conf.d/ | head -n1)")"; echo "${site:?}"
cp -a "$site" /root/forum-before/nginx.conf
sqlite3 -readonly /var/lib/kmerhosting/forum/forum.sqlite ".backup '/root/forum-before/forum.sqlite'"
chmod 0600 /root/forum-before/forum.sqlite
```

Only now may the pull request from `rewrite` be merged into `main`.

*Undo:* `systemctl enable --now forum.kmerhosting.com-auto-deploy.timer`, only while `main` still holds
the previous application.

## 2. Get the archive

`kmerhosting-forum-x86_64-linux.tar.gz` and its `.sha256` hold everything the server runs: the static
binary, the interface, the SQL, `deploy/` and this file. No compiler, bun or Node on this server.

**A. From the GitHub release.** After the merge, once CI has passed, the Release workflow publishes
`v1.0.0` and attaches the two files. The repository is private, so the download needs a token: a
fine-grained one (GitHub > Settings > Developer settings), for `KmerHosting/forum` only, permission
Contents: read-only.

```sh
install -d -m 0755 /etc/kmerhosting
(umask 077; cat > /etc/kmerhosting/forum.github-token)      # paste the token, Enter, Ctrl+D
```

Download the two files from the release page, or with `gh release download v1.0.0 --repo KmerHosting/forum`
on a machine that is signed in, and copy them to `/root/forum-release/`.

**B. Without GitHub Actions** (the hosted runners did not start for private repositories at the last
try, 2026-12-20). On a build machine, not on this server, with bun 1.4, Rust 1.94 or newer with the target
`x86_64-unknown-linux-musl`, and musl-tools:

```sh
git clone https://github.com/KmerHosting/forum && cd forum      # the commit to deploy
scripts/package.sh                                              # about 10 minutes, writes release/
ssh root@SERVER install -d -m 0700 /root/forum-release
scp release/kmerhosting-forum-x86_64-linux.tar.gz* root@SERVER:/root/forum-release/
```

To publish it too, from the same commit of `main`:
`gh release create v1.0.0 release/kmerhosting-forum-x86_64-linux.tar.gz release/kmerhosting-forum-x86_64-linux.tar.gz.sha256 --title v1.0.0 --notes-file CHANGELOG.md`.

**Then, on the server:**

```sh
cd /root/forum-release && sha256sum -c kmerhosting-forum-x86_64-linux.tar.gz.sha256
install -d files && tar -xzf kmerhosting-forum-x86_64-linux.tar.gz -C files
cat files/VERSION files/COMMIT        # the version and commit you mean to deploy
F=/root/forum-release/files
```

*Undo:* nothing runs yet; remove `/root/forum-release`.

## 3. Create the secrets

They are made on this server and typed nowhere else than in the places of this table. Never in Git,
a chat, an issue or a command line that is kept in a log.

| Name | Made with | Goes to |
| --- | --- | --- |
| `FORUM_AUTH_KEY` | `openssl rand -base64 32` | `forum.env` **and** the Edge Function secrets, the same value |
| `FORUM_FUNCTION_SECRET` | `openssl rand -hex 32` | `forum.env` **and** the Edge Function secrets, the same value |
| `FORUM_IP_HASH_KEY` | `openssl rand -hex 32` | `forum.env` only. Keep it: another value forgets the bans by address |
| password of `forum_app` | `deploy/database-password.sh` (step 4) | `DATABASE_URL` in `forum.env` only |
| `TURNSTILE_SITE_KEY`, `TURNSTILE_SECRET_KEY` | the Turnstile widget | `forum.env` only |
| GitHub token | GitHub (step 2) | `/etc/kmerhosting/forum.github-token` |

```sh
install -d -m 0755 /etc/forum.kmerhosting.com
install -m 0600 $F/deploy/forum.env.example /etc/forum.kmerhosting.com/forum.env
env=/etc/forum.kmerhosting.com/forum.env
set_value() { python3 -I -c '
import re, sys
name, path = sys.argv[1:]
value = sys.stdin.read().strip()
text, found = re.subn(f"(?m)^{name}=.*$", lambda _: f"{name}={value}", open(path).read())
assert value and found == 1, name
open(path, "w").write(text)' "$1" "$env"; }
openssl rand -base64 32 | set_value FORUM_AUTH_KEY
openssl rand -hex 32 | set_value FORUM_FUNCTION_SECRET
openssl rand -hex 32 | set_value FORUM_IP_HASH_KEY
editor "$env"                                      # the two TURNSTILE_ keys; check the addresses
grep -vE '^(#|$)' "$env" | cut -d= -f1             # names only
```

The three names that hold a project address (`FUNCTIONS_URL`, `MEDIA_PUBLIC_URL`) or a public address
are already filled in. The model directory stays empty until step 11.

*Undo:* remove `/etc/forum.kmerhosting.com`.

## 4. Database (needs the owner's yes)

**This is the live database of the whole company.** The SQL creates the schema `forum`, the role
`forum_app` and, when they are missing, the extensions `vector`, `pg_trgm` and `unaccent` in the schema
`extensions`. It alters no existing table, function or policy, and takes no lock on them. Every file
waits at most two seconds for a lock and can run again.

The same files are in the forum's pull request of `KmerHosting/kmerhosting-supabase`, as migrations. Apply
them once, one way or the other. Do not start `deploy-supabase.yml` for this: it applies every pending
migration, deploys every function and pushes the Auth settings.

In the Supabase dashboard, button **Connect**, take the address of the **Session pooler** (port 5432;
the direct address needs IPv6, and the transaction pooler on 6543 does not suit this server), and under
Database settings > SSL Configuration download the certificate. If Network Restrictions are on, this
server's address must be in the list.

```sh
install -m 0644 prod-ca-2021.crt /etc/forum.kmerhosting.com/supabase-ca.crt       # the file downloaded
pooler=aws-0-REGION.pooler.supabase.com                                           # from the Connect window
tls="sslmode=verify-full&sslrootcert=/etc/forum.kmerhosting.com/supabase-ca.crt"
export PGPASSFILE=/root/.pgpass-forum
(umask 077; cat > "$PGPASSFILE")      # one line: *:*:*:postgres.igihzeyfgwhnuiflamvn:PASSWORD, Enter, Ctrl+D (write \: for a : in it)
admin="postgresql://postgres.igihzeyfgwhnuiflamvn@$pooler:5432/postgres?$tls"
psql "$admin" -XAtc "select current_user, to_regnamespace('forum')"      # postgres|   : the schema is not there yet

for file in $F/db/0*.sql; do
  echo "$(basename "$file")"
  psql "$admin" -qX -1 -v ON_ERROR_STOP=1 -f "$file" >/dev/null || break
done
```

A file that stops with `lock timeout` changed nothing: wait and run the loop again. Then the password of
the server's role, and the server's connection string:

```sh
$F/deploy/database-password.sh /root/forum-db-password > /root/forum-role.sql
psql "$admin" -qX -v ON_ERROR_STOP=1 -f /root/forum-role.sql
printf 'postgres://forum_app.igihzeyfgwhnuiflamvn:%s@%s:5432/postgres?%s' "$(cat /root/forum-db-password)" "$pooler" "$tls" | set_value DATABASE_URL
rm /root/forum-db-password /root/forum-role.sql
```

Check:

```sh
psql "$admin" -XAt <<'SQL'
select 'tables', count(*) from pg_class where relnamespace = 'forum'::regnamespace and relkind = 'r';                                -- 32
select 'without row level security', count(*) from pg_class where relnamespace = 'forum'::regnamespace and relkind = 'r' and not relrowsecurity;  -- 0
select 'categories', count(*) from forum.categories;                                                                                 -- 15
select 'role', rolcanlogin, rolconnlimit, rolbypassrls from pg_roles where rolname = 'forum_app';                                    -- t|8|f
SQL
(set -a; . <(grep '^DATABASE_URL=' "$env" | sed "s/=\(.*\)/='\1'/"); psql "$DATABASE_URL" -XAtc "select current_user, count(*) from forum.categories")   # forum_app|15
```

If the pull request of kmerhosting-supabase was merged, record its migrations as applied, so that a later
full deployment does not run them again: `supabase migration repair --status applied <the timestamps of
the forum's files>`.

*Undo* (removes every topic of the new forum):
`psql "$admin" -c 'drop schema forum cascade' -c 'revoke usage on schema extensions from forum_app' -c 'drop role forum_app'`.
The extensions may stay.

## 5. Images, Edge Functions and the dashboard (needs the owner's yes)

The bucket (public to read, written only by the function `forum-media`):

```sh
psql "$admin" -qX -v ON_ERROR_STOP=1 -f $F/db/storage-bucket.sql
```

The secrets of the functions, the same values as in `forum.env`. On a machine with the Supabase CLI,
signed in to the project; the file never leaves it:

```sh
(umask 077; grep -E '^FORUM_(AUTH_KEY|FUNCTION_SECRET)=' "$env" > /root/forum-functions.env)
supabase secrets set --env-file /root/forum-functions.env --project-ref igihzeyfgwhnuiflamvn
rm /root/forum-functions.env
supabase secrets list --project-ref igihzeyfgwhnuiflamvn | grep FORUM_        # two names, digests only
```

The three functions, once the pull request is merged in `KmerHosting/kmerhosting-supabase`: Actions >
**Deploy Supabase functions**, functions `forum-auth forum-media forum-mail`, confirm `deploy`; or, from a
checkout of that repository:

```sh
supabase functions deploy forum-auth forum-media forum-mail --project-ref igihzeyfgwhnuiflamvn
```

Their three `verify_jwt = false` lines of `supabase/config.toml` must be there first: `forum-auth` checks
the person's session itself, the two others accept only calls signed by the forum's server.

```sh
functions=https://igihzeyfgwhnuiflamvn.supabase.co/functions/v1
curl -s -o /dev/null -w '%{http_code}\n' -X POST $functions/forum-auth/issue      # 403: not from the dashboard
curl -s -o /dev/null -w '%{http_code}\n' -X POST $functions/forum-mail            # 401: not signed (503: the secret is missing)
curl -s -o /dev/null -w '%{http_code}\n' -X PUT $functions/forum-media/x          # 401
```

Then **release and deploy the dashboard** with the forum's pull request of `KmerHosting/dash` (its own
DEPLOY-PROD.md), and check that https://dash.kmerhosting.com/forum/sign-in/ is not the 404 page. It shows
nothing to customers until the forum sends them there.

*Undo:* `supabase functions delete forum-auth forum-media forum-mail` (one call each), `supabase secrets
unset FORUM_AUTH_KEY FORUM_FUNCTION_SECRET`, delete the bucket `forum-media` in the dashboard's Storage page.
The dashboard's page can stay: it leads nowhere by itself.

## 6. Install the server next to the previous one

```sh
id kh-forum || useradd --system --user-group --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin kh-forum
install -d -m 0755 /etc/kmerhosting /var/lib/forum.kmerhosting.com/releases
install -m 0755 $F/deploy/release-deploy.sh /usr/local/sbin/kh-forum-release-deploy
install -m 0644 $F/deploy/forum.kmerhosting.com.release.env /etc/kmerhosting/
install -m 0644 $F/deploy/systemd/kmerhosting-forum.service /etc/systemd/system/
systemctl daemon-reload && systemctl enable kmerhosting-forum

# The archive of step 2, already on this server (no token used) ...
kh-forum-release-deploy /etc/kmerhosting/forum.kmerhosting.com.release.env /root/forum-release/kmerhosting-forum-x86_64-linux.tar.gz
# ... or the GitHub release, with the token of step 2:
# kh-forum-release-deploy /etc/kmerhosting/forum.kmerhosting.com.release.env v1.0.0
```

The script is the one of the other services with two additions, so it has its own name:
`kh-release-deploy` cannot read a private repository, and is left as it is. It checks the SHA-256,
unpacks into `releases/`, points `current` at it, restarts the service and asks `/api/health`. If that
fails it goes back to the release before; the first time there is none, so read
`journalctl -u kmerhosting-forum -n 50 --no-pager`.

*Undo:* `systemctl disable --now kmerhosting-forum`. The previous application was not touched.

## 7. Check it on its own port (all must pass)

`/api/health` answers without the database, so a healthy service is not enough:

```sh
curl -fsS http://127.0.0.1:28792/api/health; echo
$F/deploy/smoke.sh $F/deploy/smoke-checks.txt http://127.0.0.1:28792      # 34 passed, 0 failed
systemctl show kmerhosting-forum -p MemoryCurrent -p NRestarts            # NRestarts=0
journalctl -u kmerhosting-forum -n 50 --no-pager | grep -E 'WARN|ERROR'   # nothing
```

Signing in cannot be tested here: it returns to https://forum.kmerhosting.com, which is still the
previous application.

## 8. Bring the topics of the previous forum

Topics keep their numbers, so `/topics/12` leads to the same topic. Do steps 8 and 9 without a pause:
the previous application stops here, so that nobody writes in it after the copy. Visitors see an
error for these few minutes. Before you stop it, a trial that writes nothing:

```sh
$F/scripts/export-sqlite.sh /var/lib/kmerhosting/forum/forum.sqlite /root/forum-export-trial.json
/var/lib/forum.kmerhosting.com/current/bin/kmerhosting-forum import-sqlite /root/forum-export-trial.json --dry-run
rm /root/forum-export-trial.json
```

It prints the authors, topics and replies it found and where each topic goes (annonces:
announcements, entraide: off-topic, hebergement: shared-hosting). `--map entraide=vps:question` changes
one; `--language en` says that the topics are not in French. Then for real:

```sh
systemctl stop forum.kmerhosting.com.service
$F/scripts/export-sqlite.sh /var/lib/kmerhosting/forum/forum.sqlite /root/forum-export.json
psql "$admin" -qXc "insert into forum.settings (key, value) values ('import_open', 'true')"
(set -a; . <(grep '^DATABASE_URL=' "$env" | sed "s/=\(.*\)/='\1'/")
 /var/lib/forum.kmerhosting.com/current/bin/kmerhosting-forum import-sqlite /root/forum-export.json)
```

It writes everything or nothing, and closes the import (the setting `import_open` is removed). Compare:

```sh
sqlite3 -readonly /var/lib/kmerhosting/forum/forum.sqlite "select (select count(*) from topics), (select count(*) from replies)"
psql "$admin" -XAtc "select count(*), (select count(*) from forum.posts where position > 1) from forum.topics"      # the same two numbers
psql "$admin" -XAtc "select id, slug from forum.topics order by id"
psql "$admin" -XAtc "select count(*) from forum.settings where key = 'import_open'"                                # 0
for id in $(psql "$admin" -XAtc "select id from forum.topics order by id"); do
  curl -s -o /dev/null -w "%{http_code} %{redirect_url}\n" "http://127.0.0.1:28792/topics/$id"      # 301 to /topics/<id>/<slug>
done
rm /root/forum-export.json          # it holds e-mail addresses
```

An author is linked to their KmerHosting account when the address is verified there; otherwise the
name is shown without an account. Passwords, sessions and reports are not copied.

*Undo:* `systemctl start forum.kmerhosting.com.service`: its database was only read. In the new forum,
imported topics can stay (importing again adds nothing twice), or go with the undo of step 4.

## 9. Switch nginx

The certificate of the previous site is used again. On a server that has none, install
`deploy/forum.kmerhosting.com.http.conf` first and follow the command in it.

```sh
echo "${site:?}"                                               # from step 1
install -d /var/cache/nginx /var/www/forum.kmerhosting.com
# Nothing in the previous site (another name, a location, an include) that the new one should keep?
diff "$site" $F/deploy/forum.kmerhosting.com.conf
ls -l /etc/letsencrypt/live/forum.kmerhosting.com/ /etc/letsencrypt/options-ssl-nginx.conf /etc/letsencrypt/ssl-dhparams.pem
install -m 0644 $F/deploy/forum.kmerhosting.com.conf "$site"
nginx -t && systemctl reload nginx
curl -fsS https://forum.kmerhosting.com/api/health
```

If `nginx -t` complains, put the previous file back at once (below).

*Undo, in seconds:*

```sh
cp -a /root/forum-before/nginx.conf "$site" && nginx -t && systemctl reload nginx
systemctl start forum.kmerhosting.com.service
```

The new forum's topics stay in its database and are not copied back. If members already wrote in it,
tell the owner before you go back.

## 10. Checks after the switch

```sh
$F/deploy/smoke.sh $F/deploy/smoke-checks.txt                              # 34 passed, 0 failed
curl -s -o /dev/null -w '%{http_code} %{redirect_url}\n' 'https://forum.kmerhosting.com/topics/1'      # a topic of the previous forum
curl -sI https://forum.kmerhosting.com/ | grep -ci strict-transport-security      # 1, not 2
certbot renew --dry-run --cert-name forum.kmerhosting.com
```

By hand, in a browser:

- [ ] Sign in with an administrator's KmerHosting account **with two-step sign-in** (without it an
      administrator is an ordinary member here), choose a name, open `/staff`.
- [ ] Sign in with an ordinary account: write a topic with a code block. It waits for a review, the
      captcha shows, and an administrator sees it in the review queue and approves it.
- [ ] The author's open page shows the notification within a few seconds, without a reload. If it only
      comes after a reload, nginx holds the events back.
- [ ] Upload an image as an administrator: it shows, from the Supabase storage address.
- [ ] Sign out on dash.kmerhosting.com: within a minute the forum is signed out too.
- [ ] A phone, the dark theme, French, Arabic (right to left).
- [ ] The addresses are the visitors' own: with two people signed in from two networks, the limits of
      one do not stop the other. `grep -R set_real_ip_from /etc/nginx` says whether this server already
      replaces Cloudflare's addresses; the forum works in both cases.

Then remove the owner's database password from this server: `rm /root/.pgpass-forum`.

Watch `journalctl -fu kmerhosting-forum` for 15 minutes and look again after a day. In the Supabase
dashboard, the role `forum_app` should hold 5 connections at most.

## 11. Search by meaning (optional, later)

Without a model the search goes by words, similar words included, and everything else works. The model
(`intfloat/multilingual-e5-small`, MIT license, 490 MB on disk) also finds topics that say the same thing
otherwise or in another language. **It needs about 900 MB of memory**, 1.3 GB while it loads: measured with a
model of the same size and random numbers, not with the real one. Turn it on only when `free -m` shows
2 GB available with everything running.

```sh
$F/deploy/fetch-search-model.sh          # from huggingface.co, pinned revision
editor "$env"                            # FORUM_EMBEDDINGS_DIR=<the directory it prints>
systemctl restart kmerhosting-forum
journalctl -u kmerhosting-forum -n 20 --no-pager | grep model      # "is ready", with the memory it took
systemctl show kmerhosting-forum -p MemoryCurrent
```

The download was never tried: huggingface.co could not be reached where the script was written, and the
checksums are not known. Send the `SHA256SUMS` it prints back to the repository (its first lines say how).
The unit allows 2 GB; if the model is killed for memory, empty the variable and restart.

*Undo:* empty `FORUM_EMBEDDINGS_DIR` and restart, or turn "embeddings" off in the forum's settings.

## Updates

By hand, one of:

```sh
kh-forum-release-deploy /etc/kmerhosting/forum.kmerhosting.com.release.env vX.Y.Z                 # GitHub, with the token
kh-forum-release-deploy /etc/kmerhosting/forum.kmerhosting.com.release.env /root/<archive>.tar.gz  # a local archive, its .sha256 next to it
```

When `db/` changed (`diff -r` of the `db/` folders of the two releases), apply its files first, with the
loop of step 4: they can all run again, and docs/DEVELOPMENT.md asks that the version before keeps
working with them.

Automatic, every five minutes, once everything has been calm for a few days:

```sh
install -m 0644 $F/deploy/systemd/forum.kmerhosting.com-release-deploy.* /etc/systemd/system/
systemctl daemon-reload && systemctl enable --now forum.kmerhosting.com-release-deploy.timer
```

It does not apply SQL, and it installs whatever becomes the latest release. A release that failed its
health check is not tried again; `KH_FORCE=1` in front of the command does. To pause:
`systemctl disable --now forum.kmerhosting.com-release-deploy.timer`.

**Back to an earlier release:**

```sh
ls /var/lib/forum.kmerhosting.com/releases                     # the last three
ln -sfn /var/lib/forum.kmerhosting.com/releases/<tag> /var/lib/forum.kmerhosting.com/current
systemctl restart kmerhosting-forum && curl -fsS http://127.0.0.1:28792/api/health
```

A setting changed in `forum.env` needs `systemctl restart kmerhosting-forum` (one or two seconds).

## What stays of the previous application, and for how long

| What | Until | Then |
| --- | --- | --- |
| `forum.kmerhosting.com.service` (stopped, not started at boot: `systemctl disable forum.kmerhosting.com.service`), its code | 30 days after the switch | remove the units, the checkout and the build |
| `/var/lib/kmerhosting/forum/forum.sqlite` | 30 days | remove, with the owner's yes: the only copy of its accounts and reports |
| `/root/forum-before/` | 30 days | remove: its SQLite copy holds e-mail addresses and password hashes |
| the auto-deploy timer and its script | disabled since step 1, never to be enabled again: `main` is now another program | remove with the units |
| `main` before the merge | in Git, tag `v0.2.0` and the commit before the merge | |

At the end, `NEW-SERVER.md` in
`KmerHosting/kmerhosting-supabase` needs a line for the forum (port 28792, `kmerhosting-forum.service`,
`/api/health`, `/etc/forum.kmerhosting.com/forum.env`).
