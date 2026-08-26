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

This MVP provides categories, topics and replies. It intentionally does not claim authentication or moderation yet; those should be added before opening registration to the public.
