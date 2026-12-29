#!/usr/bin/env bash
# Creates the first person: the Keycloak account and the Commerce Super Administrator.
#   bash vps/first-admin.sh <email> <nome> <cognome>
set -euo pipefail
[ $# -eq 3 ] || { echo 'uso: bash vps/first-admin.sh email Nome Cognome' >&2; exit 2; }
cd "$(dirname "$0")/.."
password=$(openssl rand -hex 12)
# Values travel as environment variables, never as text inside the script.
id=$(docker compose exec -T -e EMAIL="$1" -e FIRST="$2" -e LAST="$3" -e PASSWORD="$password" keycloak bash -s <<'IN'
set -euo pipefail
kc() { /opt/keycloak/bin/kcadm.sh "$@" --config /tmp/kcadm.config; }
kc config credentials --server http://localhost:8080 --realm master \
  --user "$KC_BOOTSTRAP_ADMIN_USERNAME" --password "$KC_BOOTSTRAP_ADMIN_PASSWORD" >/dev/null 2>&1
id=$(kc create users -r vyrncore -s "username=$EMAIL" -s "email=$EMAIL" -s emailVerified=true \
  -s "firstName=$FIRST" -s "lastName=$LAST" -s enabled=true -i)
kc set-password -r vyrncore --userid "$id" --new-password "$PASSWORD" --temporary
rm /tmp/kcadm.config
echo "$id"
IN
)
docker compose run --rm api bootstrap-admin "$id" "$1" "$2 $3"
echo "Utente creato. Password temporanea (va cambiata al primo accesso): $password"
