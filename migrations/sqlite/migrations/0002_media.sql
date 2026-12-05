CREATE TABLE "media" (
    "id" INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    "user_id" INTEGER NOT NULL,
    "entry_id" INTEGER,
    "object_key" TEXT NOT NULL,
    "kind" TEXT NOT NULL,
    "mime" TEXT NOT NULL,
    "name" TEXT NOT NULL,
    "size_bytes" BIGINT NOT NULL,
    "created_at" BIGINT NOT NULL,
    "ready" BOOLEAN NOT NULL DEFAULT 0
);

-- #[toasty::breakpoint]
CREATE UNIQUE INDEX "index_media_by_object_key" ON "media" ("object_key");

-- #[toasty::breakpoint]
CREATE INDEX "index_media_by_user" ON "media" ("user_id");

-- #[toasty::breakpoint]
CREATE INDEX "index_media_by_entry" ON "media" ("entry_id");
