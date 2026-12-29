#!/usr/bin/env bash
# First-time setup on the server: passwords, the database certificate and the env files.
#   bash vps/setup.sh <auth domain> <staff API domain> <public API domain> "<allowed networks>"
# Never overwrites an existing installation.
set -euo pipefail
[ $# -eq 4 ] || { echo 'uso: bash vps/setup.sh accesso.esempio.it admin-api.esempio.it api.esempio.it "203.0.113.7/32"' >&2; exit 2; }
auth=$1 admin=$2 public=$3 allowed=$4
cd "$(dirname "$0")/.."
for file in .env db.env keycloak.env production.env migrate.env vps/certs; do
  [ ! -e "$file" ] || { echo "$file esiste già: installazione non sovrascritta" >&2; exit 1; }
done
umask 077
secret() { openssl rand -hex "${1:-24}"; }

mkdir vps/certs
openssl req -x509 -newkey rsa:3072 -nodes -days 3650 -subj /CN=commerce-db-ca \
  -keyout vps/certs/ca.key -out vps/certs/ca.crt 2>/dev/null
openssl req -newkey rsa:3072 -nodes -subj /CN=db \
  -keyout vps/certs/server.key -out vps/certs/server.csr 2>/dev/null
printf 'subjectAltName=DNS:db\nextendedKeyUsage=serverAuth\n' > vps/certs/server.ext
openssl x509 -req -days 3650 -in vps/certs/server.csr -CA vps/certs/ca.crt -CAkey vps/certs/ca.key \
  -CAcreateserial -extfile vps/certs/server.ext -out vps/certs/server.crt 2>/dev/null
# Nothing else will ever be signed with this authority.
rm vps/certs/ca.key vps/certs/server.csr vps/certs/server.ext vps/certs/ca.srl
# Containers read the public certificate as their own users.
chmod 755 vps/certs
chmod 644 vps/certs/ca.crt vps/certs/server.crt

owner=$(secret) app=$(secret) keycloak=$(secret)
tls='sslmode=verify-full&sslrootcert=/certs/ca.crt'

cat > .env <<END
COMPOSE_FILE=compose.yml:vps/compose.vps.yml
AUTH_DOMAIN=$auth
ADMIN_DOMAIN=$admin
PUBLIC_DOMAIN=$public
ADMIN_ALLOWED_CIDR="$allowed"
END
cat > db.env <<END
POSTGRES_PASSWORD=$(secret)
OWNER_PASSWORD=$owner
APP_PASSWORD=$app
KEYCLOAK_PASSWORD=$keycloak
END
cat > keycloak.env <<END
KC_DB=postgres
KC_DB_URL=jdbc:postgresql://db:5432/keycloak?$tls
KC_DB_USERNAME=keycloak
KC_DB_PASSWORD=$keycloak
KC_HOSTNAME=https://$auth
KC_HTTP_ENABLED=true
KC_PROXY_HEADERS=xforwarded
KC_BOOTSTRAP_ADMIN_USERNAME=admin
KC_BOOTSTRAP_ADMIN_PASSWORD=$(secret)
END
cat > production.env <<END
APP_ENV=production
DATABASE_URL=postgres://commerce_app:$app@db:5432/commerce?$tls
OIDC_ISSUER=https://$auth/realms/vyrncore
OIDC_AUDIENCE=commerce-api
DATA_ENCRYPTION_KEY=$(secret 32)
CORS_ALLOWED_ORIGINS=
RATE_LIMIT_PER_MINUTE=600
END
cat > migrate.env <<END
MIGRATION_DATABASE_URL=postgres://commerce_owner:$owner@db:5432/commerce?$tls
END
echo 'Fatto. Copia DATA_ENCRYPTION_KEY (in production.env) in un posto sicuro, fuori dal server.'
