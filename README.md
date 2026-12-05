# prefill-journal

An open source, AGPL-3.0 journaling web app built with Rust, Topcoat and Tiptap.

## Current features

- Email/password registration, email verification, login/logout and resend verification
- Forgot/reset password by email
- Real end-to-end encryption: a browser-generated key is wrapped by a separate vault passphrase, and the server stores ciphertext only
- Rich-text entries in a bundled Tiptap editor, with encrypted image, video and audio attachments stored in Cloudflare R2
- A settings modal for theme, typeface, text size and time zone
- Last 7 days, current week and full-archive feeds, with pagination, a month rail and client-side search over decrypted entries
- Create, view, edit and delete entries with per-account ownership checks
- Markdown, HTML, JSON and PDF exports generated in the browser
- Change login password, change the vault passphrase, and delete the account with all of its data
- A dark pixel interface with notched cards, hard offset shadows, checkerboard marks and self-hosted fonts
- SQLite for local development; Postgres in the Docker Compose stack

## Encryption

Entries are encrypted in the browser with AES-256-GCM using a key generated in
the browser and wrapped with your vault passphrase (PBKDF2-SHA256). Only
ciphertext reaches the server. The vault passphrase is separate from the login
password and is never sent to the server. If you lose it, the encrypted entries
cannot be recovered: there is no escrow, reset or recovery code. As with any
web-delivered encryption, the browser code is served by the operator, so E2EE
does not protect against a malicious server; self-host the build you trust.

Media files are encrypted in the browser with the same vault key before they
are uploaded. The server stores ciphertext in R2 plus small metadata rows
(kind, MIME type, size, upload time and the encrypted filename). It never
receives the file plaintext, the filename plaintext or the vault key. Downloads
use short-lived presigned URLs issued only after an ownership check. Losing the
vault passphrase also makes encrypted media unrecoverable.

## Media storage

Cloudflare R2 is the production media store. Create a private bucket and an R2
API token with object read/write access for it, then set `R2_ACCOUNT_ID`,
`R2_ACCESS_KEY_ID`, `R2_SECRET_ACCESS_KEY` and `R2_BUCKET`. The bucket needs a
CORS policy for the journal origin; this is the policy shape:

```json
[
  {
    "AllowedOrigins": ["https://journal.example"],
    "AllowedMethods": ["GET", "HEAD", "PUT"],
    "AllowedHeaders": ["Content-Type"],
    "ExposeHeaders": ["ETag"],
    "MaxAgeSeconds": 3600
  }
]
```

The browser uploads encrypted bytes straight to R2 with a presigned PUT (10
minutes, one unguessable object key) and downloads with a presigned GET (5
minutes). R2 credentials stay in the server process. `R2_ENDPOINT` can point at
another S3-compatible endpoint; it must be `https` unless it is localhost. Use
`R2_REGION=auto` for Cloudflare.

On loopback-only deployments, or when `MEDIA_LOCAL_DIR` is set explicitly,
encrypted files are kept on disk instead (the Compose stack mounts `media`).
Production deployments that are not on localhost must configure R2 or media
uploads stay disabled. `MEDIA_MAX_MB` sets the per-file limit (default 50,
maximum 200). The exports include readable placeholders for media; they do not
embed the decrypted files.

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
Data lives in the `pgdata` named volume, email in the `outbox` volume and
local-development media in the `media` volume. Set the `R2_*` values in `.env`
to store media in Cloudflare R2 instead.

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
| `R2_ACCOUNT_ID` | unset | Cloudflare account id; derives the R2 endpoint |
| `R2_ACCESS_KEY_ID` | unset | R2 API token access key id |
| `R2_SECRET_ACCESS_KEY` | unset | R2 API token secret |
| `R2_BUCKET` | unset | Private R2 bucket for encrypted media |
| `R2_ENDPOINT` | derived | Optional S3-compatible endpoint override |
| `R2_REGION` | `auto` | R2 signing region |
| `MEDIA_MAX_MB` | `50` | Per-file media limit, 1–200 MB |
| `MEDIA_LOCAL_DIR` | `media` on loopback | Local encrypted-media directory; unset disables local storage off loopback |
| `HOST` | `127.0.0.1` | Address Topcoat binds to |
| `PORT` | `3000` | Port Topcoat binds to |

## Design and assets

The UI uses a dark pixel design system in `assets/app.css`: zero border radius,
hard 1px rules, notched card corners, hard offset shadows, checkerboard pixel
marks and a yellow-on-charcoal palette (`#FAE36A` on `#0E0E11`). Active states
are solid blocks, and buttons and tiles press into their shadow instead of
fading or rounding. Labels use Instrument Sans; Spline Sans Mono is reserved for
numbers and technical metadata. Typography stays crisp and readable: self-hosted
Alatsi for display headings and Instrument Sans for body copy. All three fonts
are distributed under the SIL Open Font License (see `assets/fonts/OFL-*.txt`).
The bundled files cover the Latin and Latin Extended subsets; other scripts fall
back to system fonts. Icons are inline SVG in `src/ui.rs`; the app does not call a CDN at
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
