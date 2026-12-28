# The staff area: requests, rows and rules

Owned by `server/src/moderation`, `db/070_moderation.sql` and `web/src/staff`. The TypeScript shapes
are in `web/src/staff/types.ts`. Every handler starts with `context.require_staff(role)`; every SQL
function checks the role and the second step again, and writes one line in the audit log.

"admin" means administrators only; everything else is for moderators and administrators. Dates are
RFC 3339, UTC. No answer holds an e-mail address, an IP address, a hash of one, or an account id.
`reason` has 3 to 1000 characters where it is required.

## Shapes

- **Member**: `{handle, avatar, role, trustLevel, reputation, state: active|suspended|banned, shadowBanned, imported, topicCount, postCount, joinedAt, lastSeenAt}`
- **History**: `{approved, rejected, removed, upheldReports, sanctions}`: numbers, what the staff decided before
- **Post**: `{id, position, state, bodyHtml, createdAt, editedAt, topic: {id, slug, title, kind, state, language, category: {slug, name}}}`

## Requests

| Method and path | Body or query | Answer |
| --- | --- | --- |
| POST /api/reports (any member) | `{postId, reason, note?}`; reason: spam, fraud, illegal, abuse, private_data, off_topic, other (needs a note) | 204, also when already reported |
| GET /api/staff/overview | | `{reviews, oldestReviewAt, reports, topics, topicsBefore, unanswered, medianFirstAnswerSeconds, activeMembers, newMembers, days: [{day, topics, posts, newMembers, activeMembers, solved}]}` (30 days) |
| GET /api/staff/reviews | `?after=<id>` | `{total, items: [{id, reasons[], createdAt, post, author: Member, history, reports: [{reason, note}]}]}`, 20, oldest first |
| POST /api/staff/reviews/{postId} | `{decision: approve\|reject, reason}` (reason for reject) | 204 |
| GET /api/staff/reports | `?state=open\|resolved\|dismissed&cursor=` | `{total, items: [{cursor, post, author, history, reports: [{id, reason, note, createdAt, handledAt, reporter, reporterTrust, handledBy}]}]}`, one line per post, 20 |
| POST /api/staff/reports/{postId} | `{decision: resolve\|dismiss, remove?, reason?}` (reason with remove) | 204 |
| GET /api/staff/members | `?q=&filter=all\|new\|sanctioned\|staff&page=` | `{total, page, pages, items: Member[]}`, 30 |
| GET /api/staff/members/{handle} | | Member and `{bio, solutionCount, history, canSanction, canSetRole, sanctions[], posts[]}` |
| POST /api/staff/members/{handle}/sanctions | `{kind: suspension\|ban\|shadow_ban, days?, reason}`; a suspension needs days (1 to 730) | 204 |
| POST /api/staff/sanctions/{id}/lift | `{reason}` | 204 |
| PUT /api/staff/members/{handle}/role (admin) | `{role: member\|moderator}` | 204 |
| GET /api/staff/topics/{id} | | `{id, slug, title, kind, state, language, replyCount, pinned, locked, category, posts: [{id, position, state, createdAt, author, excerpt}]}` (200 posts) |
| PATCH /api/staff/topics/{id} | `{pinned?, locked?, reason?}` | 204 |
| POST /api/staff/topics/{id}/move | `{category, kind?, reason?}` | 204 |
| POST /api/staff/topics/{id}/merge | `{into, reason?}` | `{id, url}` of the other topic |
| POST /api/staff/topics/{id}/split | `{positions[], title, category, kind, reason?}` | `{id, url}` of the new topic |
| GET /api/staff/categories | | `[{id, slug, name, description, icon, parent, position, topicKinds, postRole, docsUrl, prefersSupport, archived, topicCount, postCount}]` |
| POST /api/staff/categories (admin) | `{slug, name, description, icon, parent, topicKinds, postRole, docsUrl, prefersSupport}` | 201, the category |
| PUT /api/staff/categories/{id} (admin) | the same; the slug is ignored | the category |
| PUT /api/staff/categories/order (admin) | `{slugs[]}`: every category once | 204 |
| PUT /api/staff/categories/{id}/archived (admin) | `{archived}` | 204 |
| GET /api/staff/tags | `?q=&page=` | `{total, page, pages, items: [{slug, topicCount, blocked}]}`, 50 |
| PUT /api/staff/tags/{slug}/name | `{slug}`; an existing name joins the two tags | 204 |
| PUT /api/staff/tags/{slug}/blocked | `{blocked}` | 204 |
| GET /api/staff/words | `?before=<id>` | `{total, items: [{id, pattern, match, action, createdAt, by}]}`, 100 |
| POST /api/staff/words | `{pattern, match: word\|contains\|domain, action: hold\|block}` | 201 `{id}` |
| DELETE /api/staff/words/{id} | | 204 |
| GET /api/staff/settings (admin) | | one value per key |
| PUT /api/staff/settings/{key} (admin) | `{value}` | 204 |
| GET /api/staff/audit | `?before=&actor=&targetType=&targetId=` | `[{id, action, targetType, targetId, reason, before, after, createdAt, actor, post: {topicId, position}}]`, 50 |
| GET /api/staff/posts/{id}/address | | `{known, otherMembers, banned}` |
| POST /api/staff/posts/{id}/address | `{days, reason}`, 1 to 30 days | 204, or `address_unknown` |
| GET /api/staff/addresses | | `[{name, reason, until, createdAt, by}]`; `name` is a digest that says nothing about the address |
| POST /api/staff/addresses/{name}/lift | `{reason}` | 204 |

## Rules

- **Who may act on whom.** Nobody on themselves. A moderator on members only. An administrator on
  members and moderators. Administrators are managed in the KmerHosting dashboard, never here.
  A suspended moderator is a plain member. A moderator does not review or judge a report about their
  own post, and does not change the text of an administrator (`not_allowed`).
- **Reports.** Three open reports by different active members of trust level 1 or more hold the
  post. Posts of the staff are never held that way. Someone whose report was handled cannot report
  the same text again until it is edited.
- **Approve** publishes the post and dismisses its open reports. The caller then runs `notify_post`.
- **Reject** keeps the post `held`, visible to its author with the reason, out of the queue. When
  the author changes the text, it waits for a review again.
- **Uphold** (`resolve`) without `remove` leaves the post as it is. **Dismiss** publishes a post that
  was held only because of reports.
- **Sanctions.** A new one of the same kind replaces the one that runs. A ban ends the sessions. A
  shadow ban is never announced. Timed sanctions end within 10 minutes of their date.
- **Merge** adds the posts after the last reply of the other topic, in their order. Bookmarks,
  follows and notifications go with them. Earlier merges are pointed to the end of the chain.
- **Split** needs a public first reply. Positions of the replies that stay do not change.
- **Settings** are checked one by one in `forum.setting_is_valid`. `rules_version` never goes down.

## What the server does by itself

- 07:00 UTC, `forum.server_close_day()`: numbers of the last finished days (up to 7, once each) and
  cleaning: address hashes after 30 days, ended address bans, drafts after 90 days, notifications
  after 180 days.
- Sanctions: the next end date is kept in memory, looked at every 10 minutes; the database is asked
  only when one is due.
- Embeddings: after each change, and every hour for topics without a current one. Only when
  `FORUM_EMBEDDINGS_DIR` holds `config.json`, `tokenizer.json` and `model.safetensors`.

## Import of the previous forum

1. `sudo scripts/export-sqlite.sh /var/lib/kmerhosting/forum/forum.sqlite /root/forum-export.json`
   (needs the `sqlite3` command; the file holds authors' e-mail addresses, root only).
2. `kmerhosting-forum import-sqlite /root/forum-export.json --dry-run` prints what it found.
3. Before anyone writes in the new forum, as the owner of the database:
   `insert into forum.settings (key, value) values ('import_open', 'true');`
4. The same command without `--dry-run`, with `DATABASE_URL`. It writes everything or nothing, closes
   the import, and may run again after step 3 without adding anything twice.
5. Remove the export file.

Old categories go to: annonces → announcements, entraide → off-topic (discussion), hebergement →
shared-hosting (question). `--map entraide=vps:question` changes one. `--language` (default `fr`) is
the language of the topics. Reports, passwords and sessions are not imported.
