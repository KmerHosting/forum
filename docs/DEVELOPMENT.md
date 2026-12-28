# Development guide

The details behind the [README](../README.md): requirements, configuration, checks, CI and releases.
[ARCHITECTURE.md](ARCHITECTURE.md) explains how the parts work together and
[CONTRACTS.md](CONTRACTS.md) what each one promises.

## Requirements

- Rust 1.94 or newer (edition 2024) with `rustfmt` and `clippy`
- [Bun](https://bun.sh) 1.4.0 or newer
- Docker, `psql` and `python3` for the database and the tests
- For a release: the Rust target `x86_64-unknown-linux-musl` and `musl-tools`
- For the Edge Functions: [Deno](https://deno.com) 2 and a clone of `KmerHosting/kmerhosting-supabase`

Never work on the production Supabase project: a local container is enough for everything.

## Getting started

```sh
docker run -d --name forum-db -p 127.0.0.1:55432:5432 -e POSTGRES_PASSWORD=postgres supabase/postgres:17.6.1.063
db/test/reset.sh forum_dev              # builds the database; run it again to start afresh
cd web && bun install --frozen-lockfile && bun run build && cd ..
DATABASE_URL=postgres://forum_app:forum_app@127.0.0.1:55432/forum_dev \
FORUM_ORIGIN=http://127.0.0.1:28792 FORUM_INSECURE_LOCAL=1 \
  cargo run --manifest-path server/Cargo.toml
```

Open http://127.0.0.1:28792 (not `localhost`: a write is accepted from `FORUM_ORIGIN` only). The server
reads `web/dist` at its start: after `bun run build`, restart it.

To sign in without the dashboard, in the browser's console on that page:

```js
await fetch('/auth/dev', { method: 'POST', headers: { 'content-type': 'application/json' },
  body: JSON.stringify({ accountId: '00000000-0000-4000-8000-000000000001', aal2: true }) })
```

then open `/welcome` and choose a name. Another number is another person. For an administrator:
`update public.dashboard_users set role = 'admin'` on the local database, and sign in again with `aal2: true`.

## Configuration

`deploy/forum.env.example` lists every variable the server reads, with one line on each. Only
`DATABASE_URL` is required. `FORUM_INSECURE_LOCAL=1` is for this computer: the server refuses it with a public
`FORUM_ORIGIN`. Images then go to `web/dist/media`, and the captcha always passes. The build of `web/`
reads no variable: the captcha's site key comes from the server.

For the search by meaning, `FORUM_EMBEDDINGS_DIR` names a directory with a model of the e5 family with 384
dimensions (`deploy/fetch-search-model.sh`). The tests use a tiny model with random numbers.

## Checks

| Command | What it does |
| --- | --- |
| `cd web && bun run check` | All of the interface: the lines below |
| `bun run audit` | Rules no compiler checks: colours, fonts, emoji, right-to-left, texts, icons |
| `bun run test:translations` | Every text in every language, with its placeholders (`--allow-missing` while translating) |
| `bun run typecheck`, `bun run test`, `bun run build` | |
| `cd server && cargo fmt --check && cargo clippy --all-targets -- -D warnings` | |
| `db/test/reset.sh forum_t && cd server && FORUM_TEST_DB=forum_t cargo test` | Server; without the variable, tests that need the database are skipped |
| `db/test/run.sh forum_rules` | The database's rules, for a visitor, a member, a moderator, an administrator and a banned member |
| `functions/test.sh ../kmerhosting-supabase` | The Edge Functions, next to the shared files they use |
| `sudo deploy/test/run.sh` | Settings list, systemd units, the release script in a temporary root, the nginx site |
| `deploy/smoke.sh deploy/smoke-checks.txt http://127.0.0.1:28792` | A running server |

## Changing the database

- Every file of `db/` can run again, sets `lock_timeout`, and creates nothing outside the schema `forum`.
  `db/test/reset.sh` runs them twice to prove it.
- The server is replaced after the SQL is applied, and may go back to the release before: a change must
  work with both. Add first; remove in a later release.
- The files are applied by hand, with the owner's yes (DEPLOY-PROD.md, step 4), and copied to
  `KmerHosting/kmerhosting-supabase` as migrations. So are the folders of `functions/`.

## CI

`.github/workflows`, on GitHub's own runners, never on a server of KmerHosting:

- `ci.yml`, for pull requests and pushes to `main`: title, interface, server with a Postgres service,
  `cargo audit`, Edge Functions, scripts and deployment files. The optional secret
  `SUPABASE_SOURCE_TOKEN` (read-only Contents access to `KmerHosting/kmerhosting-supabase`, as in dash) adds the
  checks of the functions that need its shared files.
- `release.yml`, after CI passed on `main`: publishes `v1.0.0` the first time, then works with Release Please.
- `artifacts.yml`: builds the archive of a release and attaches it.
- `smoke.yml`, by hand: is the public site answering as expected.

**No workflow deploys.** The repository is private, so its runs count against the plan's minutes. If the
runners do not start, run the table above by hand and use `scripts/package.sh`.

## Releases

Conventional Commit titles decide the version. Release Please keeps a pull request with the next version
and the changelog (`version.txt`, `server/Cargo.toml`, `server/Cargo.lock`, `web/package.json`); merging it
publishes the release. The server starts at 1.0.0; 0.2.0 was the last version of the previous application.

```sh
scripts/package.sh              # release/kmerhosting-forum-x86_64-linux.tar.gz and .sha256
```

It builds the interface and a static binary, packs them with `db/`, `deploy/` and `DEPLOY-PROD.md`, unpacks
the result elsewhere and starts it. It refuses uncommitted changes. In the archive:

| Path | What |
| --- | --- |
| `bin/kmerhosting-forum` | The server, with the fonts of the link images inside |
| `web/dist` | Page shells, texts, scripts, styles and fonts, read at run time |
| `db/` | The SQL of this version, and `storage-bucket.sql` |
| `deploy/`, `scripts/export-sqlite.sh`, `DEPLOY-PROD.md` | What the server's administrator uses |
| `VERSION`, `COMMIT` | |

Not in it: the Edge Functions (deployed from kmerhosting-supabase) and the search model.

## Layout

```
server/      Rust server (axum); src/, tests/, assets/fonts
web/         SolidJS interface; src/, messages/<locale>/, scripts/, public/
db/          the schema "forum", in the order of the numbers; test/
functions/   Supabase Edge Functions of the forum, and the bucket
deploy/      systemd units, nginx sites, release script, settings; test/
scripts/     packaging, export of the previous forum
docs/        architecture, contracts, staff API, this guide
```

## Workflow

Open an issue, then a pull request that closes it, with a Conventional Commit title and a label. Titles can be
shown to customers: neutral words, no internal or security detail. No secret in the repository.
