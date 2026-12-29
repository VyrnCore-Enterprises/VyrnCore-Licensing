#!/usr/bin/env bash
# Proves that a backup can be restored: takes one, restores it into a temporary database
# and compares. Run it on a schedule, on a copy of production or a quiet moment (rows
# written while it runs would show as differences).
#   BACKUP_DATABASE_URL (schema owner, with CREATEDB)  ASSET_DIR
set -euo pipefail
: "${BACKUP_DATABASE_URL:?}" "${ASSET_DIR:?}"
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
database="commerce_restore_test_$$"
target="${BACKUP_DATABASE_URL%/*}/$database"
cleanup() {
  psql "$BACKUP_DATABASE_URL" -qc "DROP DATABASE IF EXISTS $database WITH (FORCE)" || true
  rm -rf "$work"
}
trap cleanup EXIT

backup=$(BACKUP_DIR="$work" bash "$here/backup.sh")
psql "$BACKUP_DATABASE_URL" -qc "CREATE DATABASE $database"
RESTORE_DATABASE_URL="$target" RESTORE_ASSET_DIR="$work/assets" bash "$here/restore.sh" "$backup"

# Rows per table, sequence positions, triggers and the application role's rights.
fingerprint() {
  psql "$1" -At -v ON_ERROR_STOP=1 <<'SQL'
SELECT 'rows', schemaname, tablename,
       (xpath('/row/c/text()', query_to_xml(
          format('SELECT count(*) AS c FROM %I.%I', schemaname, tablename), false, true, '')))[1]
  FROM pg_tables WHERE schemaname IN ('commerce', 'public') ORDER BY 2, 3;
SELECT 'sequence', schemaname, sequencename, last_value FROM pg_sequences ORDER BY 2, 3;
SELECT 'trigger', tgrelid::regclass, tgname, tgenabled FROM pg_trigger
 WHERE NOT tgisinternal ORDER BY 2::text, 3;
SELECT 'grant', table_schema, table_name, privilege_type
  FROM information_schema.role_table_grants WHERE grantee = 'commerce_app' ORDER BY 2, 3, 4;
SELECT 'column grant', table_name, column_name, privilege_type
  FROM information_schema.column_privileges
 WHERE grantee = 'commerce_app' AND table_schema = 'commerce' ORDER BY 2, 3, 4;
SQL
}
fingerprint "$BACKUP_DATABASE_URL" > "$work/source.txt"
fingerprint "$target" > "$work/restored.txt"
diff "$work/source.txt" "$work/restored.txt"
diff -r "$ASSET_DIR" "$work/assets"

echo "OK: $(grep -c '^rows' "$work/source.txt") tables, $(awk -F'|' '$1=="rows"{n+=$4} END{print n}' "$work/source.txt") rows and $(find "$work/assets" -type f | wc -l) files match"
