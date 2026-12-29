# Starts the local identity provider, the API and the desktop app.
# Run setup-db.ps1 once before. Closing the desktop app stops the other two.
$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '..\..')
. (Join-Path $PSScriptRoot 'load-env.ps1')
# A stray quote in PATH breaks cmd.exe, and therefore npm scripts.
$env:PATH = "$env:USERPROFILE\.cargo\bin;" + $env:PATH.Replace('"', '')
Set-Location $root

cargo build --workspace
if ($LASTEXITCODE -ne 0) { throw 'build failed' }
& .\target\debug\commerce-api.exe migrate
if ($LASTEXITCODE -ne 0) { throw 'migration failed' }
# Fails harmlessly when an administrator already exists. Under 'Stop', Windows
# PowerShell would turn its redirected error output into a script failure.
$ErrorActionPreference = 'Continue'
& .\target\debug\commerce-api.exe bootstrap-admin dev-super-admin admin@example.test 'Amministratore di sviluppo' 2>$null
$ErrorActionPreference = 'Stop'

$services = @()
try {
    $services += Start-Process .\target\debug\commerce-dev-issuer.exe -PassThru -NoNewWindow
    $services += Start-Process .\target\debug\commerce-api.exe -ArgumentList serve -PassThru -NoNewWindow
    Set-Location (Join-Path $root 'apps\desktop')
    npm run tauri dev
} finally {
    $services | Where-Object { -not $_.HasExited } | ForEach-Object { Stop-Process -Id $_.Id }
}
