# Run once, yourself: gives GitHub what it needs to sign releases automatically.
#   powershell -ExecutionPolicy Bypass -File infrastructure\windows\setup-release-secrets.ps1
# It sends two PRIVATE KEYS to GitHub as encrypted secrets of the "release" environment:
# the update key, and a new, exportable code signing certificate. From then on whoever can
# change main can ship code to every installation. Delete the secrets to stop.
$ErrorActionPreference = 'Stop'
# A stray quote in PATH makes cmd.exe lose every folder after it (gh, git, npx).
$env:PATH = $env:PATH.Replace('"', '')
$repository = 'VyrnCore-Enterprises/VyrnCore-Licensing'
$subject = 'CN=VyrnCore S.r.l.s., O=VyrnCore S.r.l.s., C=IT'
$updateKey = Join-Path $env:USERPROFILE '.vyrncore\updater.key'
if (-not (Test-Path $updateKey)) { throw 'the update key is missing' }
if ((Read-Host "Send the signing keys to $repository ? (yes/no)") -ne 'yes') { return }

function Invoke-Gh([string]$line) {
    cmd /c "gh $line"
    if ($LASTEXITCODE -ne 0) { throw "failed: gh $line" }
}
$work = Join-Path $env:USERPROFILE ".vyrncore\setup-$([guid]::NewGuid())"
New-Item -ItemType Directory $work | Out-Null
try {
    # The environment, usable by main only.
    $policy = Join-Path $work 'environment.json'
    [IO.File]::WriteAllText($policy, '{"deployment_branch_policy":{"protected_branches":false,"custom_branch_policies":true}}')
    Invoke-Gh "api -X PUT repos/$repository/environments/release --input `"$policy`" --silent"
    $branches = cmd /c "gh api repos/$repository/environments/release/deployment-branch-policies -q .branch_policies[].name"
    if ($branches -notcontains 'main') {
        Invoke-Gh "api -X POST repos/$repository/environments/release/deployment-branch-policies -f name=main --silent"
    }

    $certificate = New-SelfSignedCertificate -Type CodeSigningCert -Subject $subject `
        -FriendlyName 'VyrnCore release signing' -CertStoreLocation Cert:\CurrentUser\My `
        -KeyAlgorithm RSA -KeyLength 3072 -HashAlgorithm SHA256 -KeyExportPolicy Exportable `
        -NotAfter (Get-Date).AddYears(5) -TextExtension @('2.5.29.19={text}')
    $bytes = New-Object byte[] 32
    [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
    $password = [Convert]::ToBase64String($bytes)
    $pfx = Join-Path $work 'signing.pfx'
    Export-PfxCertificate -Cert $certificate -FilePath $pfx -Password (ConvertTo-SecureString $password -AsPlainText -Force) | Out-Null

    $encoded = Join-Path $work 'pfx.txt'
    [IO.File]::WriteAllText($encoded, [Convert]::ToBase64String([IO.File]::ReadAllBytes($pfx)))
    $secret = Join-Path $work 'password.txt'
    [IO.File]::WriteAllText($secret, $password)
    Invoke-Gh "secret set SIGNING_PFX --env release --repo $repository < `"$encoded`""
    Invoke-Gh "secret set SIGNING_PFX_PASSWORD --env release --repo $repository < `"$secret`""
    Invoke-Gh "secret set UPDATER_KEY --env release --repo $repository < `"$updateKey`""
} finally {
    Remove-Item -Recurse -Force $work
}
Write-Host 'Done. The next green CI run on main publishes a release.'
