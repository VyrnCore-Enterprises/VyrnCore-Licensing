# Loads the repository .env into the current PowerShell session:  . .\infrastructure\dev\load-env.ps1
$envFile = Join-Path $PSScriptRoot '..\..\.env'
if (-not (Test-Path $envFile)) { throw ".env not found: run infrastructure\dev\setup-db.ps1 first" }
foreach ($line in Get-Content $envFile) {
    if ($line -match '^\s*([A-Z0-9_]+)=(.*)$') { Set-Item -Path "Env:$($Matches[1])" -Value $Matches[2] }
}
