# Architecture

How the forum is put together. [CONTRACTS.md](CONTRACTS.md) says what each part promises to the others,
[STAFF-API.md](STAFF-API.md) describes the staff area.

```
Browser --> nginx (TLS, files of the build) --> kmerhosting-forum (Rust, 127.0.0.1:28792)
   |                                                |        |
   |                                                |        +--> Postgres on Supabase, schema "forum",
   |                                                |             role forum_app, at most 5 connections
   |                                                +--> Edge Functions forum-media, forum-mail (signed calls)
   |                                                +--> Cloudflare Turnstile (check of the captcha)
   |
   +--> dash.kmerhosting.com/forum/sign-in/ --> Edge Function forum-auth (sign-in only)
   +--> Supabase Storage, bucket forum-media (images, public to read)
   +--> Cloudflare Turnstile (the captcha itself)
```

One process serves everything. It writes no file. A restart loses only its short caches, the limits
counted per minute and the views of the last minute.

## Server (`server/src`)

| Part | What it does |
| --- | --- |
| `lib.rs`, `main.rs` | The commands: serve (no argument), `import-sqlite`, `--version` |
| `config.rs` | Settings, all from the environment (`deploy/forum.env.example` lists them) |
| `app.rs` | `prepare`, which every request goes through; the security headers; the files of the build |
| `context.rs` | What is known about a request: language, theme, address, session |
| `db.rs` | The pool, and the transaction that tells Postgres who is asking |
| `page.rs`, `messages.rs`, `locale.rs` | Page shells, interface texts, language of an address |
| `ip.rs` | The visitor's address behind nginx and Cloudflare |
| `auth/` | Sign-in, sessions, own settings, e-mail summary |
| `content/` | Topics, replies, Markdown, images, pages, feeds, search engine files, old addresses |
| `community/` | Votes, reactions, solutions, follows, badges, live notifications |
| `safety/` | Limits, captcha, links, private data, word rules, signed calls to the Edge Functions |
| `moderation/` | Reports, reviews, sanctions, administration, daily jobs |
| `search/` | Words, similar words, meaning |
| `import.rs` | The previous forum's topics |

**A request.** `prepare` takes the language prefix off the path (`/fr/topics/12`), finds the session
of the cookie, and refuses a write whose `Origin` is not the forum or whose `x-csrf-token` is not the
session's. The handler opens a transaction with `Db::begin`, which sets `forum.member_id` and
`forum.aal2` for that transaction; from there row level security decides what exists for the visitor.
Pages of anonymous visitors are kept 20 seconds in memory, and forgotten when the staff changes
something. `GET /api/health` never asks the database: it says that the process answers, not that
the forum works.

**What it does by itself.** Views are written every minute. Numbers of the day and cleaning at 07:00 UTC,
e-mail summaries at 07:30 UTC, trust levels every hour, ended sanctions every 10 minutes when one is due,
images nobody used and missing embeddings every hour. There is no pg_cron job. Two servers on the same
database would each keep their own limits per minute and wake only their own tabs: run one.

## Pages (`web/`)

`bun run build` makes the browser bundle, then `scripts/build.ts` renders one empty page shell per
language (`dist/_pages/<locale>.html`) and one file of texts (`dist/_messages/<locale>.json`). The server
reads both at the start and fills the shell's slots with HTML written in Rust (`content/views.rs`). The
interactive parts are Solid islands (`src/islands`): each one replaces a piece of that HTML once the
browser has loaded it. There is no JavaScript server.

Files under `/_assets` and `/_messages` never change under one address and may be kept for a year. A page
that asks for a script of an earlier version gets a small one that reloads the page once.

## Database (`db/`)

Everything is in the schema `forum`. The files run in the order of their numbers and can all run
again. The server connects as `forum_app`, which can read what the policies allow and change almost
nothing directly: writes go through `security definer` functions that check the person, the rights and
the state themselves. Three functions read the company's own tables, and none gives back an e-mail
address: `server_account_state` (is this account verified, active, an administrator), `server_dashboard_session_end`
(is its dashboard session over) and, only while an import is open, `server_import_author`. There is no foreign
key to those tables.

## Sign-in

1. `/auth/start` puts a `state` and a PKCE secret in a short cookie and goes to
   dash.kmerhosting.com/forum/sign-in/.
2. The dashboard signs the person in as always, then asks the function `forum-auth` for a code. It
   refuses an administrator's customer view and shared accounts: nobody posts as somebody else.
3. The code is sealed with AES-256-GCM (`FORUM_AUTH_KEY`), lives 60 seconds and holds the account's id,
   its dashboard session and whether the second step was done. No e-mail address, no Supabase token.
4. `/auth/callback` checks the state, the PKCE secret and that the code was not used, then sets the
   forum's own `HttpOnly`, `Secure`, `SameSite` cookie. The database keeps only its hash.

The account and the dashboard session are looked at on every write and at most a minute apart on
reads: a suspended account, or a sign-out on the dashboard, ends the forum session. Staff rights need
the second step.

## Images, e-mail, notifications

An image is decoded, turned upright, written again without its metadata in a few widths, and sent to
`forum-media`, the only thing that may write in the bucket. `forum-mail` finds the address of an account
and sends the optional summary, so the server never sees an address. Calls to the two carry an HMAC signature
(`FORUM_FUNCTION_SECRET`), a time and an id accepted once.

`/api/events` is a stream of Server-Sent Events. A new notification wakes the member's open tabs; a
comment every 25 seconds keeps the connection, and the browser opens it again after an hour.

## Search

Postgres ranks topics by words (full text) and by nearly the same words (trigrams). When
`FORUM_EMBEDDINGS_DIR` holds a model, a third list goes by meaning: the server turns each public topic and
each question into 384 numbers, and pgvector compares them. The lists are joined by reciprocal rank
fusion. The model is loaded after the start; without it, or while it is busy, the search goes by words.

## What happens when something is missing

| Missing | Effect |
| --- | --- |
| The database | `/api/health` answers, pages say that the forum is not available |
| `FORUM_AUTH_KEY`, the function `forum-auth` or the dashboard's page | Nobody can sign in; reading works |
| `FUNCTIONS_URL`, `FORUM_FUNCTION_SECRET` or `forum-media` | No image upload |
| `forum-mail` | No e-mail summary |
| Turnstile keys | New members cannot post |
| The search model | Search by words |
