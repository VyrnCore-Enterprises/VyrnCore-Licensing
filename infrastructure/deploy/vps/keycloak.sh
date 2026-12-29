#!/usr/bin/env bash
# Creates the "vyrncore" realm: desktop client, password + one-time code, both reported in
# the token. Run once, with the services up.
set -euo pipefail
cd "$(dirname "$0")/.."
docker compose exec -T keycloak bash -s <<'IN'
set -euo pipefail
kc() { /opt/keycloak/bin/kcadm.sh "$@" --config /tmp/kcadm.config; }
for attempt in $(seq 1 60); do
  kc config credentials --server http://localhost:8080 --realm master \
    --user "$KC_BOOTSTRAP_ADMIN_USERNAME" --password "$KC_BOOTSTRAP_ADMIN_PASSWORD" >/dev/null 2>&1 && break
  [ "$attempt" -lt 60 ] || { echo 'Keycloak non risponde' >&2; exit 1; }
  sleep 3
done
if kc get realms/vyrncore >/dev/null 2>&1; then echo 'Il realm vyrncore esiste già: nulla da fare.'; exit 0; fi
# Half a configuration must not stay: it could let someone in without the second factor.
trap 'kc delete realms/vyrncore >/dev/null 2>&1 || true' ERR

kc create realms -s realm=vyrncore -s enabled=true -s sslRequired=external \
  -s registrationAllowed=false -s bruteForceProtected=true -s 'passwordPolicy=length(12)' \
  -s ssoSessionIdleTimeout=28800 -s ssoSessionMaxLifespan=36000 \
  -s internationalizationEnabled=true -s 'supportedLocales=["it","en"]' -s defaultLocale=it

# The desktop keeps only the access token, so it lasts one working day.
kc create clients -r vyrncore -f - <<'JSON'
{
  "clientId": "commerce-desktop",
  "name": "VyrnCore Commerce",
  "publicClient": true,
  "standardFlowEnabled": true,
  "directAccessGrantsEnabled": false,
  "redirectUris": ["http://127.0.0.1/callback"],
  "attributes": { "pkce.code.challenge.method": "S256", "access.token.lifespan": "28800" },
  "protocolMappers": [
    { "name": "commerce-api", "protocol": "openid-connect", "protocolMapper": "oidc-audience-mapper",
      "config": { "included.custom.audience": "commerce-api", "access.token.claim": "true", "id.token.claim": "false" } },
    { "name": "amr", "protocol": "openid-connect", "protocolMapper": "oidc-amr-mapper",
      "config": { "access.token.claim": "true", "id.token.claim": "true" } }
  ]
}
JSON

# No browser-session shortcut: every sign-in asks for both factors.
kc create authentication/flows -r vyrncore -s alias=commerce -s providerId=basic-flow -s topLevel=true -s builtIn=false
for step in auth-username-password-form:pwd auth-otp-form:mfa; do
  id=$(kc create authentication/flows/commerce/executions/execution -r vyrncore -s "provider=${step%:*}" -i)
  kc update authentication/flows/commerce/executions -r vyrncore -n -b "{\"id\":\"$id\",\"requirement\":\"REQUIRED\"}"
  # Without a max age Keycloak drops the reference after a second.
  kc create "authentication/executions/$id/config" -r vyrncore \
    -b "{\"alias\":\"commerce-${step#*:}\",\"config\":{\"default.reference.value\":\"${step#*:}\",\"default.reference.maxAge\":\"36000\"}}"
done
kc update realms/vyrncore -s browserFlow=commerce
rm /tmp/kcadm.config
echo 'Realm vyrncore pronto.'
IN
