# prefill-journal

An open source, AGPL-3.0 journaling web app built with Rust, Topcoat and Tiptap.

## Current features

- Email/password registration, email verification, login/logout and resend verification
- Forgot/reset password by email
- Rich-text journal entries with a bundled Tiptap editor and formatting toolbar
- Journal dashboard with entry, word and writing-day stats
- Search across titles and entry text, with month filtering and a month rail
- Create, view, edit and delete entries with per-account ownership checks
- JSON export of every entry from the settings page
- Change-password flow with current-password verification
- A pixel-inspired, responsive UI with self-hosted fonts and a strict script CSP
- SQLite for local development; Postgres in the Docker Compose stack

## Run locally (SQLite)

```sh
PREFILL_INSECURE_COOKIES=1 cargo run
```

Open <http://127.0.0.1:3000>. Without `RESEND_API_KEY`, verification and reset
emails are written to `outbox/`; open the link from the `.eml` file. The
checked-in `prefill.db` is a local demo fixture used by the walkthrough; delete
it (or point `DATABASE_URL` at a new file) to start with an empty journal. The
demo login is `ada@prefill.local` with password `prefill-demo-pass`; the vault
passphrase is `prefill-vault-pass`. Demo-only credentials; never use this
fixture for production data.

## Run with Docker Compose and Postgres

```sh
cp .env.example .env
# set a URL-safe POSTGRES_PASSWORD in .env
docker compose up -d --wait
```

Open <http://localhost:3001>. The app listens on port 3000 inside its container
and is published on 3001; Postgres is only reachable inside the Compose network.
Data lives in the `pgdata` named volume and email in the `outbox` volume.

```sh
docker compose logs -f app
docker compose exec db psql -U prefill -d prefill
docker compose exec app sh -c 'cat /app/outbox/*.eml'
docker compose down          # stop; keeps data volumes
docker compose down -v       # stop and delete data
```

## Configuration

| Variable | Default | Purpose |
| --- | --- | --- |
| `DATABASE_URL` | `sqlite:prefill.db` | Toasty connection string; Compose uses `postgres://…@db:5432/prefill` |
| `APP_URL` | `http://127.0.0.1:3000` | Base URL used in verification and reset emails |
| `MAIL_FROM` | `noreply@example.com` | Sender address/name for verification and reset emails |
| `PREFILL_INSECURE_COOKIES` | unset | Set to `1` to allow the session cookie over plain HTTP |
| `MAIL_OUTBOX` | `outbox` | Directory for emails when Resend is not configured |
| `RESEND_API_KEY` | unset | Send email through Resend's SMTP endpoint |
| `SMTP_HOST` | `smtp.resend.com` | SMTP host when `RESEND_API_KEY` is set |
| `SMTP_PORT` | `587` | SMTP port |
| `SMTP_USERNAME` | `resend` | SMTP username |
| `HOST` | `127.0.0.1` | Address Topcoat binds to |
| `PORT` | `3000` | Port Topcoat binds to |

## Design and assets

The UI uses a dark pixel design system in `assets/app.css`: zero border radius,
hard 1px rules, notched card corners, hard offset shadows, checkerboard pixel
marks and a yellow-on-charcoal palette (`#FAE36A` on `#0E0E11`). Labels use
Instrument Sans; Spline Sans Mono is reserved for numbers and technical
metadata. Typography stays crisp and readable: self-hosted Alatsi for display
headings and Instrument Sans for body copy. All three fonts are distributed
under the SIL Open Font License (see `assets/fonts/OFL-*.txt`). The bundled files
cover the Latin and Latin Extended subsets; other scripts fall back to system
fonts. Icons are inline SVG in `src/ui.rs`; the app does not call a CDN at
runtime.

## Checks

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo build --locked
cargo test --locked
```

## License

AGPL-3.0-or-later.
