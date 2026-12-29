#!/usr/bin/env bash
# Runs once, when the database volume is empty. In a subshell: the image may source this
# file, and our shell options must not leak into its entrypoint.
(
set -euo pipefail
psql -v ON_ERROR_STOP=1 -U postgres \
  -v owner="$OWNER_PASSWORD" -v app="$APP_PASSWORD" -v keycloak="$KEYCLOAK_PASSWORD" <<'SQL'
CREATE ROLE commerce_owner LOGIN PASSWORD :'owner';
CREATE ROLE commerce_app LOGIN PASSWORD :'app';
CREATE ROLE keycloak LOGIN PASSWORD :'keycloak';
CREATE DATABASE commerce OWNER commerce_owner;
CREATE DATABASE keycloak OWNER keycloak;
REVOKE CONNECT ON DATABASE commerce, keycloak FROM PUBLIC;
GRANT CONNECT ON DATABASE commerce TO commerce_app;
SQL
)
