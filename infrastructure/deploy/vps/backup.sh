#!/usr/bin/env bash
# Both databases and the uploaded files, with checksums:  bash vps/backup.sh <cartella>
# DATA_ENCRYPTION_KEY is not included: keep it apart.
set -euo pipefail
: "${1:?indica la cartella dei backup}"
mkdir -p "$1"
into=$(cd "$1" && pwd)/$(date -u +%Y%m%dT%H%M%SZ)
cd "$(dirname "$0")/.."
umask 077
mkdir "$into.partial"
for database in commerce keycloak; do
  docker compose exec -T db pg_dump -U postgres --format=custom "$database" > "$into.partial/$database.dump"
done
docker compose run --rm --no-deps -T --entrypoint tar api -C /var/lib/commerce/assets -cf - . > "$into.partial/assets.tar"
(cd "$into.partial" && sha256sum commerce.dump keycloak.dump assets.tar > SHA256SUMS)
mv "$into.partial" "$into"
echo "$into"
