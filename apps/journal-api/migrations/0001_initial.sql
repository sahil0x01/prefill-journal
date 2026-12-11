-- prefill Journal: accounts, sessions, plans, billing, encrypted records and photo blobs.
--
-- The same shape as prefill Notes ends up with after its own migrations, written as one
-- starting point for a new product. Zero-knowledge throughout: the browser derives two
-- keys from the password with Argon2id. The server only ever receives the *auth key*
-- (and hashes it again); the key that decrypts journals never leaves the browser.
-- Everything below that looks like a key is either public or ciphertext the server
-- can't open.

-- ── Plans ───────────────────────────────────────────────────────────────
-- Every plan has every feature; plans differ only in storage. Prices are US cents.
CREATE TABLE plans (
    id                   TEXT PRIMARY KEY,
    name                 TEXT NOT NULL,
    -- Total ciphertext a user on this plan may store.
    storage_limit_bytes  BIGINT NOT NULL CHECK (storage_limit_bytes > 0),
    price_monthly_cents  INTEGER NOT NULL DEFAULT 0 CHECK (price_monthly_cents >= 0),
    price_yearly_cents   INTEGER NOT NULL DEFAULT 0 CHECK (price_yearly_cents >= 0)
);

INSERT INTO plans (id, name, storage_limit_bytes, price_monthly_cents, price_yearly_cents) VALUES
    ('free', 'Free',    104857600,    0,    0),   -- 100 MB
    ('plus', 'Plus',  10737418240,  300, 3000),   --  10 GB
    ('pro',  'Pro',  107374182400,  800, 8000);   -- 100 GB

-- ── Accounts ────────────────────────────────────────────────────────────
CREATE TABLE users (
    id                            UUID PRIMARY KEY,
    email                         TEXT NOT NULL,
    plan_id                       TEXT NOT NULL DEFAULT 'free' REFERENCES plans (id),
    storage_used_bytes            BIGINT NOT NULL DEFAULT 0 CHECK (storage_used_bytes >= 0),

    -- Login: Argon2id hash of the client-derived auth key (server-side salt).
    auth_salt                     BYTEA NOT NULL,
    auth_hash                     BYTEA NOT NULL,

    -- How the browser turns the password into keys. Public, returned before login.
    kdf_salt                      BYTEA NOT NULL,
    kdf_opslimit                  INTEGER NOT NULL CHECK (kdf_opslimit BETWEEN 2 AND 10),
    kdf_memlimit_kib              INTEGER NOT NULL CHECK (kdf_memlimit_kib BETWEEN 32768 AND 524288),

    -- Key bundle. The account key is random and encrypts everything else; it is
    -- stored wrapped by the password key and, separately, by the recovery key.
    wrapped_account_key           BYTEA NOT NULL,
    recovery_wrapped_account_key  BYTEA NOT NULL,
    -- User keypair, generated now so sharing can be added later without a key
    -- migration. The private half is encrypted with the account key.
    public_key                    BYTEA NOT NULL,
    wrapped_private_key           BYTEA NOT NULL,

    -- Proof of the recovery key: an Argon2id hash of a subkey derived from it in the
    -- browser. The recovery key itself never reaches the server.
    recovery_auth_salt            BYTEA,
    recovery_auth_hash            BYTEA,

    -- A new account starts unverified and can't store anything until the address is
    -- confirmed. Unverified accounts are deleted after a week (see main.rs).
    email_verified_at             TIMESTAMPTZ,

    -- Billing. The payment provider (Polar) owns the money; these only remember who the
    -- user is there, which subscription is theirs and what it grants. `plan_id` stays the
    -- single source of truth for limits.
    billing_customer_id           TEXT UNIQUE,
    billing_subscription_id       TEXT,
    plan_interval                 TEXT CHECK (plan_interval IN ('month', 'year')),
    billing_status                TEXT,
    plan_renews_at                TIMESTAMPTZ,
    plan_cancels                  BOOLEAN NOT NULL DEFAULT false,
    -- Provider events can arrive out of order; an event older than this (ms) is ignored.
    billing_event_at              BIGINT NOT NULL DEFAULT 0,

    created_at                    TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT users_email_key UNIQUE (email)
);

-- ── Sessions ────────────────────────────────────────────────────────────
CREATE TABLE sessions (
    -- SHA-256 of the cookie value, so a database leak doesn't leak sessions.
    token_hash    BYTEA PRIMARY KEY,
    -- Public id for the signed-in devices list.
    id            UUID NOT NULL DEFAULT gen_random_uuid(),
    user_id       UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    -- A plain label such as "Chrome on macOS" from the User-Agent. No IP address is kept.
    device        TEXT NOT NULL DEFAULT 'Unknown device',
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_seen_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at    TIMESTAMPTZ NOT NULL
);
CREATE UNIQUE INDEX sessions_id_idx ON sessions (id);
CREATE INDEX sessions_user_id_idx ON sessions (user_id);
CREATE INDEX sessions_expires_at_idx ON sessions (expires_at);

-- ── Email verification and email changes ────────────────────────────────
CREATE TABLE email_verifications (
    -- SHA-256 of the token in the emailed link, so a database leak doesn't leak links.
    token_hash  BYTEA PRIMARY KEY,
    user_id     UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at  TIMESTAMPTZ NOT NULL
);
CREATE INDEX email_verifications_user_id_idx ON email_verifications (user_id);
CREATE INDEX email_verifications_expires_at_idx ON email_verifications (expires_at);

-- A requested change of address, waiting for the link sent to the NEW address.
-- One pending change per user; a newer request replaces it.
CREATE TABLE email_changes (
    user_id     UUID PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    new_email   TEXT NOT NULL,
    token_hash  BYTEA NOT NULL UNIQUE,
    expires_at  TIMESTAMPTZ NOT NULL
);

-- ── Encrypted records ───────────────────────────────────────────────────
-- Everything a person writes is a record: a journal, a day's page, a photo. What a
-- record *is* lives inside the ciphertext, so the server sees neither content nor
-- structure (not even which journal a page belongs to, or its date).
CREATE SEQUENCE record_seq;

CREATE TABLE records (
    user_id     UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    -- Chosen by the browser. Scoped to the user.
    id          UUID NOT NULL,
    -- Starts at 1, +1 on every write. A write names the version it started from.
    version     INTEGER NOT NULL CHECK (version >= 1),
    -- Position in the user's change feed. Devices ask for "everything after seq N".
    seq         BIGINT NOT NULL,
    ciphertext  BYTEA NOT NULL,
    -- A delete keeps the row (so other devices hear about it) but drops the bytes.
    deleted     BOOLEAN NOT NULL DEFAULT false,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, id)
);
CREATE INDEX records_user_seq_idx ON records (user_id, seq);

-- ── Large files in object storage ───────────────────────────────────────
-- The browser encrypts a photo and uploads the ciphertext straight to the bucket; the
-- server hands out short-lived signed URLs and keeps this ledger so storage is counted.
CREATE TABLE blobs (
    user_id    UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    id         UUID NOT NULL,
    size       BIGINT NOT NULL CHECK (size > 0),
    -- False until the upload is confirmed; unconfirmed rows are cleaned up after an hour.
    committed  BOOLEAN NOT NULL DEFAULT false,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, id)
);
CREATE INDEX blobs_pending_idx ON blobs (created_at) WHERE NOT committed;
