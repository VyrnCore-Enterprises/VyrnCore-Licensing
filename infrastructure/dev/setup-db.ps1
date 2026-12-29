# Creates the local development roles and database, and completes .env.
# Needs PG_SUPERUSER_PASSWORD in .env (or in the environment). Safe to run again.
$ErrorActionPreference = 'Stop'
$envFile = Join-Path $PSScriptRoot '..\..\.env'
$values = [ordered]@{}
if (Test-Path $envFile) {
    foreach ($line in Get-Content $envFile) {
        if ($line -match '^\s*([A-Z0-9_]+)=(.*)$') { $values[$Matches[1]] = $Matches[2] }
    }
}
function New-Secret {
    $bytes = New-Object byte[] 24
    [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
    -join ($bytes | ForEach-Object { $_.ToString('x2') })
}
$psql = (Get-Command psql -ErrorAction SilentlyContinue).Source
if (-not $psql) {
    $psql = Get-ChildItem 'C:\Program Files\PostgreSQL\*\bin\psql.exe' | Sort-Object FullName | Select-Object -Last 1 -ExpandProperty FullName
}
if (-not $values['PG_SUPERUSER_PASSWORD']) { $values['PG_SUPERUSER_PASSWORD'] = $env:PG_SUPERUSER_PASSWORD }
if (-not $values['PG_SUPERUSER_PASSWORD']) { throw 'PG_SUPERUSER_PASSWORD is not set' }
foreach ($k in 'PG_APP_PASSWORD', 'PG_OWNER_PASSWORD') { if (-not $values[$k]) { $values[$k] = New-Secret } }

$sql = @"
SELECT format('CREATE ROLE %I LOGIN', r) FROM unnest(ARRAY['commerce_owner','commerce_app']) r
 WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = r) \gexec
ALTER ROLE commerce_owner CREATEDB PASSWORD '$($values['PG_OWNER_PASSWORD'])';
ALTER ROLE commerce_app PASSWORD '$($values['PG_APP_PASSWORD'])';
SELECT 'CREATE DATABASE commerce_dev OWNER commerce_owner'
 WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'commerce_dev') \gexec
"@
$env:PGPASSWORD = $values['PG_SUPERUSER_PASSWORD']
try {
    $sql | & $psql -h 127.0.0.1 -U postgres -d postgres -v ON_ERROR_STOP=1 -q
    if ($LASTEXITCODE -ne 0) { throw 'database setup failed' }
} finally { Remove-Item Env:PGPASSWORD }

$app = "postgres://commerce_app:$($values['PG_APP_PASSWORD'])@127.0.0.1:5432/commerce_dev"
$owner = "postgres://commerce_owner:$($values['PG_OWNER_PASSWORD'])@127.0.0.1:5432/commerce_dev"
$defaults = [ordered]@{
    APP_ENV = 'development'; ADMIN_BIND = '127.0.0.1:8080'
    DATABASE_URL = $app; MIGRATION_DATABASE_URL = $owner
    TEST_APP_DATABASE_URL = $app; TEST_OWNER_DATABASE_URL = $owner
    OIDC_ISSUER = 'http://127.0.0.1:8090'; OIDC_AUDIENCE = 'commerce-api'
    OIDC_CLIENT_ID = 'commerce-desktop'; COMMERCE_API_URL = 'http://127.0.0.1:8080'
    CORS_ALLOWED_ORIGINS = 'http://localhost:5173'
    DATA_ENCRYPTION_KEY = (New-Secret) + (New-Secret).Substring(0, 16)
    ASSET_DIR = 'data/assets'
}
foreach ($k in $defaults.Keys) { if (-not $values[$k]) { $values[$k] = $defaults[$k] } }
$values.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" } | Set-Content -Path $envFile -Encoding ascii
Write-Host 'Database commerce_dev ready; .env updated.'
