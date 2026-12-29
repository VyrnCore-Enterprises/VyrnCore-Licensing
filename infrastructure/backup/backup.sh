#!/usr/bin/env bash
# Database + uploaded files, with checksums.
#   BACKUP_DATABASE_URL (schema owner)  ASSET_DIR  BACKUP_DIR
# DATA_ENCRYPTION_KEY is NOT here: keep it in the secret manager. Without it the
# encrypted fields of a restored database cannot be read.
set -euo pipefail
: "${BACKUP_DATABASE_URL:?}" "${ASSET_DIR:?}" "${BACKUP_DIR:?}"
umask 077

target="$BACKUP_DIR/$(date -u +%Y%m%dT%H%M%SZ)"
mkdir -p "$target.partial"
# The database first: files are only ever added, so the copy made after it has them all.
pg_dump --format=custom --file="$target.partial/database.dump" "$BACKUP_DATABASE_URL"
mkdir -p "$ASSET_DIR"
# Through stdout: tar would read a drive letter in the file name as a remote host.
tar -C "$ASSET_DIR" -cf - . > "$target.partial/assets.tar"
(cd "$target.partial" && sha256sum database.dump assets.tar > SHA256SUMS)
mv "$target.partial" "$target"
echo "$target"
