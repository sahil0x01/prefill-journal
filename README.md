# prefill-journal

An open source, end-to-end encrypted journaling web app.

Built with [Topcoat](https://topcoat.dev) (Rust). Persistence is PostgreSQL
(via `sqlx`). Entries are encrypted in the browser with AES-GCM (PBKDF2 from a
user passphrase) before being sent to the server; the server stores only
ciphertext. Authentication uses email + password (Argon2).

Rich text editing uses [TipTap](https://tiptap.dev).

## Run

1. Set `DATABASE_URL` (PostgreSQL), e.g.
   `postgres://postgres:postgres@localhost:5432/journal`
2. Build frontend bundle:
   `npm install && npx esbuild frontend/journal.js --bundle --outfile=public/journal.js --format=iife --target=es2020`
3. Build assets + app:
   `topcoat asset bundle && cargo run`
4. Apply migrations automatically on startup.

See `demo.gif`, `demo.webm` and `screenshots/` for a walkthrough of the UI.
