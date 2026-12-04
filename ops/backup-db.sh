#!/bin/sh
# Daily backup of the journal database on the shared Postgres container.
# Writes to /root/backups by default and keeps 14 days.
set -eu
umask 077
dir="${BACKUP_DIR:-/root/backups}"
keep="${BACKUP_KEEP_DAYS:-14}"
container="${POSTGRES_CONTAINER:-prefill-code-prod-postgres-1}"
mkdir -p "$dir"
file="$dir/journal-$(date -u +%Y%m%d-%H%M%S).dump"
trap 'rm -f "$file.part"' EXIT
docker exec -i "$container" pg_dump -U prefill_journal -d prefill_journal -Fc > "$file.part"
# A backup that cannot be listed is not a backup.
docker exec -i "$container" pg_restore --list < "$file.part" > /dev/null
mv "$file.part" "$file"
echo "$(date -u +%FT%TZ) saved $file ($(wc -c < "$file") bytes)"
find "$dir" -name 'journal-*.dump' -mtime +"$keep" -delete
