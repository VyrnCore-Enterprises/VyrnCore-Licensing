#!/usr/bin/env bash
# Restores a backup into an EMPTY database and an empty asset directory.
#   restore.sh <backup directory>   RESTORE_DATABASE_URL (schema owner)  RESTORE_ASSET_DIR
# The roles commerce_owner and commerce_app must already exist.
set -euo pipefail
backup=${1:?usage: restore.sh <backup directory>}
: "${RESTORE_DATABASE_URL:?}" "${RESTORE_ASSET_DIR:?}"

(cd "$backup" && sha256sum --check --quiet SHA256SUMS)
tables=$(psql "$RESTORE_DATABASE_URL" -Atc \
  "SELECT count(*) FROM pg_tables WHERE schemaname NOT IN ('pg_catalog', 'information_schema')")
[ "$tables" = 0 ] || { echo "the target database is not empty: nothing restored" >&2; exit 1; }
mkdir -p "$RESTORE_ASSET_DIR"
[ -z "$(ls -A "$RESTORE_ASSET_DIR")" ] || { echo "the asset directory is not empty" >&2; exit 1; }

# All or nothing.
pg_restore --single-transaction --exit-on-error --dbname="$RESTORE_DATABASE_URL" "$backup/database.dump"
tar -C "$RESTORE_ASSET_DIR" -xf - < "$backup/assets.tar"
echo "restored $backup"
