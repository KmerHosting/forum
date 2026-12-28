<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/logo-inline-white.png">
  <img src=".github/assets/logo-inline-blue.png" alt="KmerHosting" height="56">
</picture>

# KmerHosting Community

**The community forum of KmerHosting: a Rust server, SolidJS islands, and Postgres on Supabase.**

[Live](https://forum.kmerhosting.com) · [Architecture](docs/ARCHITECTURE.md) · [Development](docs/DEVELOPMENT.md) · [Production](DEPLOY-PROD.md)

</div>

---

Questions, discussions, tutorials and ideas about KmerHosting services, in 26 languages. Members sign
in with their KmerHosting account; there is no other password. This repository is private.

## Highlights

- **Readable without JavaScript.** The server writes the full HTML of every public page; SolidJS adds the editor, votes and live notifications.
- **One account.** Sign-in goes through dash.kmerhosting.com, with Google, GitHub and two-step sign-in. No token reaches the browser's storage.
- **The database decides.** Row level security and checked functions, tested for each role; the server has no service key.
- **Moderation from the first day.** Trust levels, review of first posts, limits, captcha, word rules, reports and an audit log.
- **Search** by words, by similar words and, when its model is installed, by meaning.
- **One static binary** in production, installed from a checked archive, with an automatic return to the previous release.

## Quick start

Needs Rust 1.94, bun 1.4, Docker and psql ([details](docs/DEVELOPMENT.md)).

```sh
docker run -d --name forum-db -p 127.0.0.1:55432:5432 -e POSTGRES_PASSWORD=postgres supabase/postgres:17.6.1.063
db/test/reset.sh forum_dev
(cd web && bun install --frozen-lockfile && bun run build)
DATABASE_URL=postgres://forum_app:forum_app@127.0.0.1:55432/forum_dev FORUM_ORIGIN=http://127.0.0.1:28792 \
  FORUM_INSECURE_LOCAL=1 cargo run --manifest-path server/Cargo.toml        # http://127.0.0.1:28792
```

## Production

Serves [forum.kmerhosting.com](https://forum.kmerhosting.com). `scripts/package.sh` builds the release
archive, here or in GitHub Actions. `deploy/` holds the systemd units, the nginx site, the settings and
the release deploy script. [DEPLOY-PROD.md](DEPLOY-PROD.md) covers the switch from the previous
application, checks, rollback and updates. Nothing in this repository deploys by itself.
