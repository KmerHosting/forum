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
  `forum` except the role and the extensions. The company's own tables are read only inside
  `forum.server_account_state`, `forum.server_dashboard_session_end` and, while an import is open,
  `forum.server_import_author`.

## 2. Files

| Part | Database | Server | Interface |
| --- | --- | --- | --- |
| Tables, roles, settings | `010_schema.sql`, `020_security.sql`, `080_seed.sql`, `090_close.sql` (always last) | `db.rs`, `context.rs`, `error.rs` | |
| Counters | `030_counters.sql` | | |
| Sign-in, safety | `040_auth.sql` | `auth/`, `safety/` | `functions/` (Edge Functions), `/forum/sign-in/` in KmerHosting/dash |
| Content | `050_content.sql` | `content/` | `content/views.rs` with `web/src/styles`, `web/src/components`, `web/src/islands/{shell,content,member}.ts` |
| Community | `060_community.sql` | `community/` | the same islands |
| Staff, search, import | `070_moderation.sql` | `moderation/`, `search/`, `import.rs` | `web/src/staff`, `web/src/islands/staff.ts` |
| Page and shell | | `app.rs`, `page.rs`, `messages.rs` | `web/src/shell.tsx`, `web/src/client.tsx`, `web/src/lib` |

`db/test/stub.sql` and `db/test/dev.sql` stand for the company's tables on a local database; they are never
applied anywhere else.

Interface texts are in `web/messages/<locale>/<area>.json`, one file per area: `community`, `auth`, `safety`,
`content`, `ui`, `moderation`, `admin`, `search` and the others of `web/messages/en`. English is written first;
a text missing in another language fails `bun run test:translations`.

## 3. SQL functions used across parts

| Function | File | Meaning |
| --- | --- | --- |
| `forum.create_topic(p_category text, p_kind text, p_title text, p_slug text, p_language text, p_body_md text, p_body_html text, p_tags text[], p_mentions text[], p_content_hash bytea, p_hold text[]) returns table (topic_id bigint, post_id bigint, state text)` | `050_content.sql` | Creates topic and first post; `p_hold` not empty: state `held` and a review_queue row |
| `forum.create_post(p_topic bigint, p_reply_to integer, p_body_md text, p_body_html text, p_mentions text[], p_content_hash bytea, p_hold text[]) returns table (post_id bigint, post_position integer, state text)` | `050_content.sql` | A reply |
| `forum.edit_post(p_post bigint, p_title text, p_tags text[], p_language text, p_body_md text, p_body_html text, p_mentions text[], p_content_hash bytea, p_hold text[], p_slug text default null) returns text` | `050_content.sql` | Keeps a revision; null title, tags or language: unchanged. Returns the state |
| `forum.delete_post(p_post bigint, p_reason text)`, `forum.restore_post(p_post bigint)` | `050_content.sql` | Soft delete by the author or staff (staff: audit log). Post 1 deletes the topic |
| `forum.notify_post(p_post bigint) returns bigint[]` | `060_community.sql` | Called by the server after a post becomes public, by itself or after an approval: writes reply, quote, mention and new_topic notifications once, returns the members to wake |
| `forum.staff_log(p_action text, p_target_type text, p_target_id text, p_reason text, p_before jsonb, p_after jsonb)` | `060_community.sql` | One line in the audit log, for the staff member asking; every staff action calls it |
| `forum.set_post_state(p_post bigint, p_state text)` | `050_content.sql` | Internal: publishes, holds or deletes and keeps the topic's state in step. Not granted to `forum_app`; called by the staff's functions |
| `forum.server_account_state(p_account uuid) returns table (email_verified boolean, active boolean, is_admin boolean, language text)` | `040_auth.sql` | The only read of the table of accounts by its id |
| `forum.setting(p_key text) returns jsonb` | `020_security.sql` | A setting, or its default |

Settings (defaults in `forum.setting_defaults()`, written as rows by `080_seed.sql`): `rules_version` 1, `first_posts_to_review` 2,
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

| Method and path | Module | Body | Answer |
| --- | --- | --- | --- |
| GET /auth/start?return_to= , /auth/callback?code=&state= | auth | | redirects |
| POST /api/auth/sign-out | auth | | 204 |
| GET /api/auth/handle?name= | auth | | `{available, code}` |
| POST /api/auth/welcome | auth | `{handle, acceptRules, returnTo?}`: `returnTo` is the `return_to` of /welcome | `{handle, next}`: go to `next`, a checked address of this site |
| POST /api/me/rules | auth | | 204 |
| GET, PUT /api/me/settings | auth | `Settings` | `Settings` |
| POST, DELETE /api/me/avatar | content | multipart `file` | `{avatar}` |
| GET /api/categories | content | | `Category[]` |
| GET /api/topics?category=&sort=&kind=&language=&status=&tag=&page= | content | | `{topics: TopicSummary[], page: Paging}` |
| POST /api/topics | content | `{category, kind, title, language, body, tags[], captcha?, website?, confirmPrivateData?}` | `{id, slug, state, url}` |
| GET /api/topics/{id}?page= | content | | `Topic` |
| POST /api/topics/{id}/posts | content | `{body, replyTo?, captcha?, website?, confirmPrivateData?}` | `{id, position, state, html}`: `html` is the reply as the server renders it |
| GET /api/posts/{id}/source | content | | `{body, title?, tags?, language?}` |
| PATCH /api/posts/{id} | content | `{body, title?, tags?, language?, confirmPrivateData?}` | `{state, bodyHtml, editedAt}` |
| DELETE /api/posts/{id}, POST /api/posts/{id}/restore | content | `{reason?}` | 204 |
| GET /api/posts/{id}/history | content | | `[{editor: Author, createdAt, title, body}]` |
| POST /api/preview | content | `{body}` | `{html}` |
| POST /api/uploads | content | multipart `file` | `Upload` |
| GET, PUT, DELETE /api/drafts/{key}; GET /api/drafts | content | `{payload}` | `Draft` |
| GET /api/tags?q= | content | | `[{slug, topicCount}]` |
| GET /api/mentions?q= | content | | `Author[]` (max 8) |
| PUT /api/posts/{id}/vote | community | `{value: -1 / 0 / 1}` | `{score, myVote}` |
| PUT /api/posts/{id}/reactions/{kind} | community | `{on: bool}` | `{reactions: Reaction[]}` |
| PUT /api/topics/{id}/solution | community | `{position: number / null}` | 204 |
| PUT /api/topics/{id}/bookmark, /api/follows/{type}/{id or slug or handle} | community | `{on: bool}` | 204 |
| PUT /api/topics/{id}/idea-status | community (staff) | `{status, note?}` | 204 |
| GET /api/notifications?before= | community | | `{items: Notification[], unread}` |
| POST /api/notifications/read | community | `{ids?: number[]}`; none: all | `{unread}` |
| GET /api/events | community | | event stream: `notification` with `{unread, item}`, a comment every 25 s |
| POST /api/reports | moderation | `{postId, reason, note?}` | 204 |
| GET /api/search?q=&category=&kind=&language=&status=&sort=&page= | search | | `{results: SearchHit[], page: Paging}` |
| GET /api/similar?title=&language= | search | | `TopicSummary[]` (max 5) |
| /api/staff/... | moderation | | staff only: STAFF-API.md |

`website` is the honeypot. A refusal the composer handles: `captcha_required`, `private_data`
(with `kinds: string[]`: password, key, token, email, card, and `canConfirm`: false for a card number
or a private key), `duplicate` (with `url`), `too_many_links` (with `max`), `word_blocked`,
`captcha_failed`, `address_blocked`, `rate_limited` (with `retryAfter` in seconds). The Turnstile
widget is created with the action `forum-post`.

## 6. Pages

Without a language prefix here; `context.href()` adds it. The server answers complete HTML.

| Path | Module | Notes |
| --- | --- | --- |
| `/` , `/c/{slug}`, `/tags`, `/tags/{slug}`, `/ideas` | content | lists; `?sort=` etc. are canonical to the bare path; page 2 and later have their own canonical `?page=N` |
| `/topics/{id}/{slug}` | content | `/topics/{id}` and a wrong slug: 301. 30 posts a page. `#post-{position}` |
| `/u/{handle}` | content | |
| `/search`, `/rules`, `/welcome`, `/new`, `/bookmarks`, `/notifications`, `/settings` | content | noindex except `/rules`. The last ones are `views::application(...)` with one island |
| `/staff`, `/staff/{section}` | moderation | island `StaffArea`; 404 for anyone else |
| `/feed.xml`, `/c/{slug}/feed.xml`, `/sitemap.xml`, `/sitemaps/{n}.xml`, `/robots.txt`, `/llms.txt`, `/og/{id}.png`, `/og/default.png` | content | |
| Old forum: `/?category=`, `/?q=`, `/topics/new`, `/login`, `/register`, `/moderation` | content | 301 |
| `/unsubscribe` | auth | from an e-mail summary, without a session; GET shows, POST ends the summaries |

## 7. Islands

`page::island(name, props, fallback)`. Texts with `t('area.name')`. The visitor is in
`web/src/lib/viewer.ts`. Components of the interface come from `web/src/carbon`.

For everyone: `HeaderActions` (language, theme, notifications bell, account), `PostActions` {post, topicId, canSignIn},
`TopicActions` {topic}, `ReplyComposer` {topicId, can}, `NewTopic` {categories}, `ListFilters` {filters, view},
`SearchBox` {query, filters}, `Welcome`, `SettingsPanel`, `NotificationsPanel`, `Bookmarks`, `FollowButton` {type, id, on}.
For the staff: `StaffArea` {section}, `TopicModeration` {topic} (shown when `can.moderate`), `ReportDialog`
(imported from `web/src/staff/report-dialog.tsx`: `openReport(postId: number)`).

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
  message when the variable is missing.
- Web: `bun run check` (rules, translations, types, tests, build).
- Deployment: `deploy/test/run.sh`, as root.
- Run by hand: `DATABASE_URL=postgres://forum_app:forum_app@127.0.0.1:55432/forum_<name>
  FORUM_ORIGIN=http://127.0.0.1:<port> PORT=<port> FORUM_INSECURE_LOCAL=1 WEB_DIST=web/dist`.
