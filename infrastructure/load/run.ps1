# Creates a disposable database, starts a release server on it, runs load.mjs, cleans up.
# Needs .env (see infrastructure/dev/setup-db.ps1) and `cargo build --release -p commerce-api`.
$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '..\..')
. (Join-Path $root 'infrastructure\dev\load-env.ps1')
$psql = Get-ChildItem 'C:\Program Files\PostgreSQL\*\bin\psql.exe' | Sort-Object FullName | Select-Object -Last 1 -ExpandProperty FullName
$exe = Join-Path $root 'target\release\commerce-api.exe'
if (-not (Test-Path $exe)) { throw 'build first: cargo build --release -p commerce-api' }

$owner = $env:MIGRATION_DATABASE_URL -replace '/[^/]+$', '/commerce_load'
$app = $env:DATABASE_URL -replace '/[^/]+$', '/commerce_load'
function Invoke-Admin($sql) {
    & $psql $env:MIGRATION_DATABASE_URL -v ON_ERROR_STOP=1 -q -c $sql
    if ($LASTEXITCODE -ne 0) { throw 'psql failed' }
}

Invoke-Admin 'CREATE DATABASE commerce_load'
$server = $null
try {
    $env:MIGRATION_DATABASE_URL_SAVED = $env:MIGRATION_DATABASE_URL
    $env:MIGRATION_DATABASE_URL = $owner
    & $exe migrate
    $env:MIGRATION_DATABASE_URL = $env:MIGRATION_DATABASE_URL_SAVED
    $env:APP_ENV = 'development'; $env:DATABASE_URL = $app
    $env:ADMIN_BIND = '127.0.0.1:8081'; $env:PUBLIC_BIND = ''
    $env:OIDC_ISSUER = 'http://127.0.0.1:8091'; $env:OIDC_AUDIENCE = 'commerce-api'
    $env:PUBLIC_OIDC_AUDIENCE = 'commerce-public'; $env:RATE_LIMIT_PER_MINUTE = '100000000'
    $env:ASSET_DIR = Join-Path $env:TEMP 'commerce-load-assets'; $env:RUST_LOG = 'warn'
    $env:STRIPE_SECRET_KEY = ''; $env:STRIPE_WEBHOOK_SECRET = ''
    & $exe bootstrap-admin load-admin load@example.test 'Load Admin'
    $server = Start-Process $exe -PassThru -NoNewWindow
    Start-Sleep -Seconds 1
    node (Join-Path $PSScriptRoot 'load.mjs')
    $result = $LASTEXITCODE
    "server memory (MB): " + [math]::Round((Get-Process -Id $server.Id).PeakWorkingSet64 / 1MB)
} finally {
    if ($server) { Stop-Process -Id $server.Id -Confirm:$false; $server.WaitForExit() }
    . (Join-Path $root 'infrastructure\dev\load-env.ps1')
    Invoke-Admin 'DROP DATABASE commerce_load WITH (FORCE)'
}
exit $result
