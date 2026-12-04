ALTER TABLE "users" ADD COLUMN "verification_expires" BIGINT NOT NULL DEFAULT 0;

-- #[toasty::breakpoint]
ALTER TABLE "users" ADD COLUMN "vault_salt" TEXT;

-- #[toasty::breakpoint]
ALTER TABLE "users" ADD COLUMN "vault_iterations" BIGINT NOT NULL DEFAULT 0;

-- #[toasty::breakpoint]
ALTER TABLE "users" ADD COLUMN "vault_iv" TEXT;

-- #[toasty::breakpoint]
ALTER TABLE "users" ADD COLUMN "vault_wrapped" TEXT;

-- #[toasty::breakpoint]
ALTER TABLE "entries" ADD COLUMN "encrypted" BOOLEAN NOT NULL DEFAULT FALSE;

-- #[toasty::breakpoint]
CREATE INDEX "index_entries_by_user_created" ON "entries" ("user_id", "created_at");

-- #[toasty::breakpoint]
CREATE INDEX "index_entries_by_user_encrypted" ON "entries" ("user_id", "encrypted");

-- #[toasty::breakpoint]
CREATE TABLE "sessions" (
    "token_hash" TEXT NOT NULL PRIMARY KEY,
    "user_id" BIGINT NOT NULL,
    "created_at" BIGINT NOT NULL,
    "expires_at" BIGINT NOT NULL
);

-- #[toasty::breakpoint]
CREATE INDEX "index_sessions_by_user" ON "sessions" ("user_id");

-- #[toasty::breakpoint]
CREATE INDEX "index_sessions_by_expiry" ON "sessions" ("expires_at");
