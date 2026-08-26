# KmerHosting Forum

Small, self-hosted community forum built with Next.js and Node's built-in SQLite driver (`node:sqlite`). It is intentionally dependency-light: the only persistent data store is a local SQLite file, with no Supabase, PostgreSQL, MongoDB or external service.

## Local development

Requires Node.js 22.5+ (Node 24 recommended).

```bash
npm install
cp .env.example .env.local
npm run dev
```

The database is created and seeded on the first request. For production set `FORUM_DATABASE_PATH` to a persistent path such as `/var/lib/kmerhosting/forum.sqlite`; do not keep it inside a replaceable release directory.

The forum now has the core behaviour expected from a production community: member registration/login with cookie sessions, public read access, authenticated topic/reply creation, search, pinned/locked/archived topic states, reports, moderator/admin controls, user suspension and a published community charter at `/rules`. Moderation is available at `/moderation` for accounts with the `moderator` or `admin` role.

On the VPS, the initial administrator is bootstrapped from the private systemd environment file (`/etc/kmerhosting/forum.env`); never commit those values to Git.
