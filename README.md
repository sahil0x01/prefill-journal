# prefill-journal

An open source, end-to-end encrypted journaling web app.

Built with [Topcoat](https://topcoat.dev) (Rust) + Toasty (SQLite). Entries are
encrypted in the browser with AES-GCM (PBKDF2 from a user passphrase) before
being sent to the server; the server stores only ciphertext.

See `demo.gif` for a walkthrough of the UI.
