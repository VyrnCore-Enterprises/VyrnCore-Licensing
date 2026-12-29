// Recreates the throwaway commerce_e2e database, migrates, bootstraps and serves the API.
import { execFileSync, spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { existsSync, readdirSync } from 'node:fs';
import path from 'node:path';

const root = path.resolve(import.meta.dirname, '../../..');
if (existsSync(path.join(root, '.env'))) process.loadEnvFile(path.join(root, '.env'));

const required = (name) => {
  if (!process.env[name]) throw new Error(`${name} is not set (see docs/TESTING.md)`);
  return process.env[name];
};
const database = (url, name) => Object.assign(new URL(url), { pathname: `/${name}` }).toString();

function psqlPath() {
  const windows = 'C:/Program Files/PostgreSQL';
  if (process.platform !== 'win32' || !existsSync(windows)) return 'psql';
  return `${windows}/${readdirSync(windows).sort().at(-1)}/bin/psql.exe`;
}

const owner = required('TEST_OWNER_DATABASE_URL');
for (const sql of ['DROP DATABASE IF EXISTS commerce_e2e WITH (FORCE)', 'CREATE DATABASE commerce_e2e']) {
  execFileSync(psqlPath(), [owner, '-q', '-v', 'ON_ERROR_STOP=1', '-c', sql], { stdio: 'inherit' });
}

const env = {
  ...process.env,
  APP_ENV: 'development',
  ADMIN_BIND: '127.0.0.1:8080',
  OIDC_ISSUER: 'http://127.0.0.1:8090',
  OIDC_AUDIENCE: 'commerce-api',
  REQUIRE_MFA: 'true',
  // Throwaway key and folder for the throwaway database.
  DATA_ENCRYPTION_KEY: randomBytes(32).toString('hex'),
  ASSET_DIR: path.join(root, 'apps/desktop/test-results-assets'),
  DATABASE_URL: database(required('TEST_APP_DATABASE_URL'), 'commerce_e2e'),
  MIGRATION_DATABASE_URL: database(owner, 'commerce_e2e'),
};
const api = path.join(root, 'target/debug/commerce-api');
execFileSync(api, ['migrate'], { env, stdio: 'inherit' });
execFileSync(api, ['bootstrap-admin', 'dev-super-admin', 'admin@example.test', 'Amministratore di prova'], {
  env,
  stdio: 'inherit',
});
spawn(api, ['serve'], { env, stdio: 'inherit' }).on('exit', (code) => process.exit(code ?? 1));
