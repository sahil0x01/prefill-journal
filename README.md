# prefill Journal

Journals that feel like paper, and a server that can't read them. Pages and photos are
encrypted in your browser before they're synced. Open source, and you can run your own server.

Part of prefill, built on the same stack as prefill Notes.

## What's here

| Path | What |
| --- | --- |
| `apps/journal-web` | The Journal app (React 19, Vite, Tailwind v4). Crypto runs in a Web Worker with libsodium |
| `apps/journal-api` | Accounts, sync, photo storage and billing API (Rust, Axum, sqlx, Postgres) |
| `deploy/compose.yml` | A local Postgres for development |
| `deploy/compose.prod.yml` | Production: app + API on the shared VPS network |

## Database: one Postgres, one schema per product

Journal keeps its tables in schema `prefill_journal` of the shared prefill Postgres, reached
through its own login, which owns that schema and nothing else. The API sets `search_path`
to `DATABASE_SCHEMA` (default `prefill_journal`) on every connection and runs its migrations
on startup.

One-time setup on the shared Postgres, as a superuser:

```sql
CREATE ROLE prefill_journal LOGIN PASSWORD '<strong password>';
CREATE SCHEMA prefill_journal AUTHORIZATION prefill_journal;
```

## Run locally

```bash
cp .env.example .env
docker compose -f deploy/compose.yml up -d postgres   # Postgres on localhost:5435
docker exec -i prefill-journal-postgres-1 psql -U prefill -d prefill <<'SQL'
CREATE ROLE prefill_journal LOGIN PASSWORD 'prefill_journal_dev';
CREATE SCHEMA prefill_journal AUTHORIZATION prefill_journal;
SQL

cargo run -p journal-api     # API on :8082, runs migrations in prefill_journal
pnpm install && pnpm dev     # the app on :5182, proxies /api
```

The ports differ from Notes (5434, 8080, 5181), so both can run side by side.

## Tests

```bash
cargo test -p journal-api    # API units
pnpm test                    # real libsodium: login, password change, recovery
```

## How it works

**Accounts and keys.** The same zero-knowledge scheme as Notes. The browser turns the
password into keys with Argon2id and splits the result: only the **auth key** is sent (the
server hashes it again); the **wrap key** never leaves the browser. A random **account key**
encrypts everything and is stored wrapped twice, by the wrap key and by a **recovery key**
shown once at signup. Unlocked keys live only in the Web Worker and are never saved, so a
reload asks for the password again. Email verification, recovery, password change, signed-in
devices, email change, account deletion and Polar billing all work as in Notes; the endpoint
list is the same (`/api/auth/*`, `/api/account/*`, `/api/billing/*`, `/api/me`).

**Records.** Everything a person writes is a *record*: an id, a version and a blob. A
journal (its name, cover, binding, paper, size), a day's page and a photo are all inside the
ciphertext, sealed with the account key and bound to the record id. The server sees neither
content nor structure: not which journal a page belongs to, not its date.

| Endpoint | |
| --- | --- |
| `GET /api/records?since=N` | Encrypted records changed after change-feed position N (paged) |
| `PUT /api/records/{id}` `{base_version, ciphertext}` | Create (`base_version` 0) or update; `409 version_conflict`, `402 storage_full`, `403 email_unverified` |
| `DELETE /api/records/{id}?base_version=N` | Delete a record and free its storage |

**Photos in object storage (Cloudflare R2).** Optional, as in Notes: set `R2_ACCOUNT_ID` (or
`R2_ENDPOINT`), `R2_BUCKET`, `R2_ACCESS_KEY_ID` and `R2_SECRET_ACCESS_KEY` and large photos are
encrypted in the browser and uploaded straight to the bucket over short-lived signed URLs.
Without them, photos stay inside records (25 MB cap).

**Plans.** Every plan has every feature; plans differ only in storage: Free 100 MB, Plus
10 GB ($3/month, $30/year), Pro 100 GB ($8/month, $80/year), self-hosted free. Billing is off
until the `POLAR_*` settings are set (see `.env.example`).

## Deploy

Production runs on the prefill VPS at <https://journal.prefill.here>, next to the other
stacks. Journal brings no Caddy or Postgres of its own:

- `deploy/compose.prod.yml` runs `journal-app` (static files behind a small Caddy with a strict
  CSP, `deploy/app.Caddyfile`) and `journal-api` on the code stack's network.
- The shared Caddy routes `/api/*` to `journal-api`, `/bugs/*` to Bugsink and everything else
  to `journal-app`. Copy `deploy/shared-caddy.Caddyfile` into `/opt/prefill-code/Caddyfile`.

On the server, `/opt/prefill-journal/.env` (mode 600) holds
`DATABASE_URL=postgres://prefill_journal:<password>@postgres:5432/prefill`, `AUTH_SECRET`
(`openssl rand -base64 32`), `APP_URL=https://journal.prefill.here`, `RESEND_API_KEY` and
`MAIL_FROM`.

```bash
cd /opt/prefill-journal && git pull --ff-only
docker compose --env-file .env -f deploy/compose.prod.yml up -d --build
curl -fsS https://journal.prefill.here/api/health
```

**Backups.** `deploy/backup.sh` dumps the Journal schema and keeps the newest 14;
`deploy/restore-check.sh` restores one into a throwaway database and counts what came back.

## License

MIT. See [LICENSE](LICENSE).
