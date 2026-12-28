# What each part promises to the others

Read this with `db/010_schema.sql`, `server/src/context.rs`, `server/src/page.rs`,
`server/src/content/model.rs` and `web/src/lib/types.ts`: they are part of the contract.

## 1. Who asks the database

- The server connects as `forum_app` (no `bypassrls`, grants on the schema `forum` only). Every
  request opens `state.db.begin(&context)`, which sets, for that transaction, `forum.member_id`
  (empty for a visitor) and `forum.aal2` (`1` after two-factor sign-in).
- `db/020_security.sql` gives the helpers every policy and function uses:
  - `forum.me() returns bigint`: the member, null for a visitor, a banned member or an unknown id.
  - `forum.my_role() returns text`: `member`, `moderator`, `admin`, or null. Staff roles only with
    `forum.aal2 = '1'`; without it staff count as members.
  - `forum.is_staff() returns boolean`, `forum.is_admin() returns boolean`.
  - `forum.can_write() returns boolean`: active, not suspended, rules accepted.
  - `forum.can_see_topic(topics) / can_see_post(posts)`: published, or own, or staff. Content of a
    shadow banned member is seen by that member and staff only.
- `forum_app` has `select` on what policies allow, and never on `members.account_id`,
  `members.shadow_banned`, `sessions`, `sign_in_codes`, `ip_bans`, `rate_events`. Plain
  `insert/update/delete` is granted only for a member's own simple rows (drafts, bookmarks,
  follows, preferences, reading a notification). Every other write goes through a
  `security definer` function (`set search_path = ''`, which `db/090_close.sql` turns into
  `pg_catalog, pg_temp` for every function so that temporary objects are never used; `revoke execute ... from public`,
  `grant execute ... to forum_app`) that checks who asks itself.
- Functions for the server's own work are named `forum.server_*`.
- A refusal is `raise exception '<code>' using errcode = 'FR403'` (400, 401, 403, 404, 409, 429).
  The code must be in `KNOWN_CODES` (server/src/error.rs) and have a text `error.<code>`.
- Counters (`topics.reply_count, score, view_count`, `members.topic_count, post_count, reputation`,
  `categories.*_count`, `tags.topic_count`, `posts.score, reaction_count`) are kept by triggers in
  `db/030_counters.sql`, nowhere else. Only published content counts.
- Every file of `db/` can run twice, sets `lock_timeout`, and creates nothing outside the schema
  `forum` except the role and the extensions. No reference to a table of `public` except inside
  `forum.server_account_state`.

## 2. Files and owners

| Part | Files |
| --- | --- |
| A1 database, community | `db/020_security.sql`, `db/030_counters.sql`, `db/060_community.sql`, `db/080_seed.sql`, `db/test/*`, `server/src/community/*` |
| A2 sign-in, safety | `db/040_auth.sql`, `server/src/auth/*`, `server/src/safety/*`, `functions/*`, the dash branch |
| A3 content | `db/050_content.sql`, `server/src/content/*` except `views.rs`, `server/tests/content.rs` |
| A4 interface | `server/src/content/views.rs`, `web/src/shell.tsx`, `web/src/styles/*`, `web/src/carbon/*`, `web/src/components/*`, `web/src/islands/{shell,content,member}.ts` |
| A5 staff, search, import | `db/070_moderation.sql`, `server/src/moderation/*`, `server/src/search/*`, `server/src/import.rs`, `web/src/islands/staff.ts`, `web/src/staff/*` |
| Integrator | everything else: `app.rs`, `page.rs`, `context.rs`, `error.rs`, `config.rs`, `Cargo.toml`, `lib/*.ts`, docs, deploy |

A small addition to a shared file (an error code, a dependency, a config value) is fine: keep it to
that line and list it in your report. Interface texts go in `web/messages/en/<area>.json`, one file
per area: `community`, `auth`, `safety`, `content`, `ui`, `moderation`, `admin`, `search`. English only;
the other languages are written once the texts are final.

## 3. SQL functions used across parts

| Function | Owner | Meaning |
| --- | --- | --- |
| `forum.create_topic(p_category text, p_kind text, p_title text, p_slug text, p_language text, p_body_md text, p_body_html text, p_tags text[], p_mentions text[], p_content_hash bytea, p_hold text[]) returns table (topic_id bigint, post_id bigint, state text)` | A3 | Creates topic and first post; `p_hold` not empty: state `held` and a review_queue row |
| `forum.create_post(p_topic bigint, p_reply_to integer, p_body_md text, p_body_html text, p_mentions text[], p_content_hash bytea, p_hold text[]) returns table (post_id bigint, post_position integer, state text)` | A3 | A reply |
| `forum.edit_post(p_post bigint, p_title text, p_tags text[], p_language text, p_body_md text, p_body_html text, p_mentions text[], p_content_hash bytea, p_hold text[]) returns text` | A3 | Keeps a revision; null title, tags or language: unchanged. Returns the state |
| `forum.delete_post(p_post bigint, p_reason text)`, `forum.restore_post(p_post bigint)` | A3 | Soft delete by the author or staff (staff: audit log). Post 1 deletes the topic |
| `forum.notify_post(p_post bigint) returns bigint[]` | A1 | Called by A3 after a post becomes public, and by A5 after an approval: writes reply, quote, mention and new_topic notifications once, returns the members to wake |
| `forum.staff_log(p_action text, p_target_type text, p_target_id text, p_reason text, p_before jsonb, p_after jsonb)` | A1 | One line in the audit log, for the staff member asking; every staff action calls it |
| `forum.set_post_state(p_post bigint, p_state text)` | A3 | Internal: publishes, holds or deletes and keeps the topic's state in step. Not granted to `forum_app`; called by A5's functions |
| `forum.server_account_state(p_account uuid) returns table (email_verified boolean, active boolean, is_admin boolean, language text)` | A2 | The only read of the account tables |
| `forum.setting(p_key text) returns jsonb` | A1 | A setting, or its default |

Settings (defaults in `db/080_seed.sql`): `rules_version` 1, `first_posts_to_review` 2,
`trust` (thresholds of levels 1 to 3), `limits` (per action and trust level),
`registration_open` true, `embeddings_enabled` true.

## 4. Trust levels

| Level | Name | Gets it | Rights |
| --- | --- | --- | --- |
| 0 | New | start | 3 topics and 10 replies a day, 1 link per post, no image, captcha |
| 1 | Member | 3 approved posts, 2 days, 0 upheld report | images, 3 links, votes down, 10 topics a day |
| 2 | Regular | 20 posts, 14 days, reputation 50 | 10 links, edits tags, 30 topics a day |
| 3 | Trusted | 100 posts, 60 days, reputation 300 | links without `nofollow`, no review |
| 4 | Staff | role | everything of level 3 |

## 5. API

JSON, camelCase, under `/api`. Errors: `{"error":{"code","message",...}}`. Writes need the header
`x-csrf-token` when signed in and always the forum's `Origin` (checked in `app.rs`).

| Method and path | Owner | Body | Answer |
| --- | --- | --- | --- |
| GET /auth/start?return_to= , /auth/callback?code=&state= | A2 | | redirects |
| POST /api/auth/sign-out | A2 | | 204 |
| GET /api/auth/handle?name= | A2 | | `{available, code}` |
| POST /api/auth/welcome | A2 | `{handle, acceptRules, returnTo?}`: `returnTo` is the `return_to` of /welcome | `{handle, next}`: go to `next`, a checked address of this site |
| POST /api/me/rules | A2 | | 204 |
| GET, PUT /api/me/settings | A2 | `Settings` | `Settings` |
| POST, DELETE /api/me/avatar | A3 | multipart `file` | `{avatar}` |
| GET /api/categories | A3 | | `Category[]` |
| GET /api/topics?category=&sort=&kind=&language=&status=&tag=&page= | A3 | | `{topics: TopicSummary[], page: Paging}` |
| POST /api/topics | A3 | `{category, kind, title, language, body, tags[], captcha?, website?, confirmPrivateData?}` | `{id, slug, state, url}` |
| GET /api/topics/{id}?page= | A3 | | `Topic` |
| POST /api/topics/{id}/posts | A3 | `{body, replyTo?, captcha?, website?, confirmPrivateData?}` | `{id, position, state, html}`: `html` is the reply as the server renders it |
| GET /api/posts/{id}/source | A3 | | `{body, title?, tags?, language?}` |
| PATCH /api/posts/{id} | A3 | `{body, title?, tags?, language?, confirmPrivateData?}` | `{state, bodyHtml, editedAt}` |
| DELETE /api/posts/{id}, POST /api/posts/{id}/restore | A3 | `{reason?}` | 204 |
| GET /api/posts/{id}/history | A3 | | `[{editor: Author, createdAt, title, body}]` |
| POST /api/preview | A3 | `{body}` | `{html}` |
| POST /api/uploads | A3 | multipart `file` | `Upload` |
| GET, PUT, DELETE /api/drafts/{key}; GET /api/drafts | A3 | `{payload}` | `Draft` |
| GET /api/tags?q= | A3 | | `[{slug, topicCount}]` |
| GET /api/mentions?q= | A3 | | `Author[]` (max 8) |
| PUT /api/posts/{id}/vote | A1 | `{value: -1 / 0 / 1}` | `{score, myVote}` |
| PUT /api/posts/{id}/reactions/{kind} | A1 | `{on: bool}` | `{reactions: Reaction[]}` |
| PUT /api/topics/{id}/solution | A1 | `{position: number / null}` | 204 |
| PUT /api/topics/{id}/bookmark, /api/follows/{type}/{id or slug or handle} | A1 | `{on: bool}` | 204 |
| PUT /api/topics/{id}/idea-status | A1 (staff) | `{status, note?}` | 204 |
| GET /api/notifications?before= | A1 | | `{items: Notification[], unread}` |
| POST /api/notifications/read | A1 | `{ids?: number[]}`; none: all | `{unread}` |
| GET /api/events | A1 | | event stream: `notification` with `{unread, item}`, a comment every 25 s |
| POST /api/reports | A5 | `{postId, reason, note?}` | 204 |
| GET /api/search?q=&category=&kind=&language=&status=&sort=&page= | A5 | | `{results: SearchHit[], page: Paging}` |
| GET /api/similar?title=&language= | A5 | | `TopicSummary[]` (max 5) |
| /api/staff/... | A5 | | staff only |

`website` is the honeypot. A refusal the composer handles: `captcha_required`, `private_data`
(with `kinds: string[]`: password, key, token, email, card, and `canConfirm`: false for a card number
or a private key), `duplicate` (with `url`), `too_many_links` (with `max`), `word_blocked`,
`captcha_failed`, `address_blocked`, `rate_limited` (with `retryAfter` in seconds). The Turnstile
widget is created with the action `forum-post`.

## 6. Pages

Without a language prefix here; `context.href()` adds it. The server answers complete HTML.

| Path | Owner | Notes |
| --- | --- | --- |
| `/` , `/c/{slug}`, `/tags`, `/tags/{slug}`, `/ideas` | A3 data, A4 view | lists; `?sort=` etc. are canonical to the bare path; page 2 and later have their own canonical `?page=N` |
| `/topics/{id}/{slug}` | A3, A4 | `/topics/{id}` and a wrong slug: 301. 30 posts a page. `#post-{position}` |
| `/u/{handle}` | A3, A4 | |
| `/search`, `/rules`, `/welcome`, `/new`, `/bookmarks`, `/notifications`, `/settings` | A3 routes, A4 view | noindex except `/rules`. The last ones are `views::application(...)` with one island |
| `/staff`, `/staff/{section}` | A5 | island `StaffArea`; 404 for anyone else |
| `/feed.xml`, `/c/{slug}/feed.xml`, `/sitemap.xml`, `/sitemaps/{n}.xml`, `/robots.txt`, `/llms.txt`, `/og/{id}.png`, `/og/default.png` | A3 | |
| Old forum: `/?category=`, `/?q=`, `/topics/new`, `/login`, `/register`, `/moderation` | A3 | 301 |

## 7. Islands

`page::island(name, props, fallback)`. Texts with `t('area.name')`. The visitor is in
`web/src/lib/viewer.ts`. Components of the interface come from `web/src/carbon`.

A4: `HeaderActions` (language, theme, notifications bell, account), `PostActions` {post, topicId, canSignIn},
`TopicActions` {topic}, `ReplyComposer` {topicId, can}, `NewTopic` {categories}, `ListFilters` {filters, view},
`SearchBox` {query, filters}, `Welcome`, `SettingsPanel`, `NotificationsPanel`, `Bookmarks`, `FollowButton` {type, id, on}.
A5: `StaffArea` {section}, `TopicModeration` {topic} (shown by A4's view when `can.moderate`), `ReportDialog`
(imported by A4 from `web/src/staff/report-dialog.tsx`: `openReport(postId: number)`).

## 8. Design and writing rules (from the owner)

- The dashboard's look: rounded, brand blue, calm. Colours only through Carbon tokens (`--cds-*`);
  raw colours live in `_brand.scss`. Fonts Google Sans Flex and Roboto Mono, never IBM Plex.
- No emoji anywhere in the interface: Carbon icons. No decorative arrows. Breadcrumbs use chevrons.
- A state is a dot and a text. A clickable card changes only its background on hover. No boxed or
  embedded-looking content. Mobile first, WCAG AA, light by default.
- Times in UTC with AM and PM (`page::time_tag`). Prices in USD.
- Technical words stay in English in every language: VPS, SSH, DNS, root, snapshot, plan names.
- Never "independent" for KmerHosting. Never a word about e-mail limits or a provider's error.
- Texts are short whole sentences in plain English. "Sign in with your KmerHosting account."

## 9. Tests

- Database: `db/test/reset.sh forum_<name>` builds a database on the local container
  (127.0.0.1:55432, `postgres` and `supabase_admin` with password `postgres`), then `psql -f`.
- Server: `FORUM_TEST_DB=forum_<name> cargo test`. A test that needs the database is skipped with a
  message when the variable is missing. Use your own database name.
- Web: `bun run typecheck`, `bun run test`, `bun run build`.
- Run by hand: `DATABASE_URL=postgres://forum_app:forum_app@127.0.0.1:55432/forum_<name>
  FORUM_ORIGIN=http://127.0.0.1:<port> PORT=<port> FORUM_INSECURE_LOCAL=1 WEB_DIST=web/dist`.
