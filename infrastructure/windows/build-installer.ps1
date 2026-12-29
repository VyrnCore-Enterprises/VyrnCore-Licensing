# Builds the Windows installer, signed with VyrnCore's self-made certificate.
#   powershell -ExecutionPolicy Bypass -File infrastructure\windows\build-installer.ps1
# Optional, to fix the server addresses inside the application: set COMMERCE_API_URL,
# OIDC_ISSUER and OIDC_CLIENT_ID before running. Otherwise the user enters them at first start.
#
# The private key stays in this Windows account's certificate store and cannot be
# exported. A self-made certificate proves the files are unchanged; it does NOT make
# Windows or SmartScreen trust the publisher on computers that have not accepted it.
$ErrorActionPreference = 'Stop'
# A stray quote in PATH makes cmd.exe lose every folder after it (gh, git, npx).
$env:PATH = $env:PATH.Replace('"', '')
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$tauri = Join-Path $root 'apps\desktop\src-tauri'
$generated = Join-Path $tauri 'installer\generated'
$output = Join-Path $root 'dist-installer'
$subject = 'CN=VyrnCore S.r.l.s., O=VyrnCore S.r.l.s., C=IT'

$certificate = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert |
    Where-Object { $_.Subject -eq $subject -and $_.HasPrivateKey -and $_.NotAfter -gt (Get-Date).AddDays(30) } |
    Sort-Object NotAfter | Select-Object -Last 1
if (-not $certificate) {
    Write-Host "Creating the signing certificate for $subject"
    $certificate = New-SelfSignedCertificate -Type CodeSigningCert -Subject $subject `
        -FriendlyName 'VyrnCore code signing' -CertStoreLocation Cert:\CurrentUser\My `
        -KeyAlgorithm RSA -KeyLength 3072 -HashAlgorithm SHA256 -KeyExportPolicy NonExportable `
        -NotAfter (Get-Date).AddYears(5) -TextExtension @('2.5.29.19={text}')
}
$thumbprint = $certificate.Thumbprint

New-Item -ItemType Directory -Force $generated, $output | Out-Null
Export-Certificate -Cert $certificate -FilePath (Join-Path $generated 'vyrncore.cer') | Out-Null
$hooks = (Get-Content -Raw -Encoding UTF8 (Join-Path $tauri 'installer\hooks.nsh')).Replace('@THUMBPRINT@', $thumbprint)
[IO.File]::WriteAllText((Join-Path $generated 'hooks.nsh'), $hooks, (New-Object Text.UTF8Encoding($true)))
$overlay = @{ bundle = @{
    resources = @{ 'installer/generated/vyrncore.cer' = 'vyrncore.cer' }
    windows = @{
        certificateThumbprint = $thumbprint
        digestAlgorithm = 'sha256'
        timestampUrl = 'http://timestamp.digicert.com'
        nsis = @{ installerHooks = 'installer/generated/hooks.nsh' }
    }
} }
# Updates are signed with a second key; without it the installer builds but cannot be released.
$updateKey = Join-Path $env:USERPROFILE '.vyrncore\updater.key'
if (-not $env:TAURI_SIGNING_PRIVATE_KEY -and (Test-Path $updateKey)) {
    $env:TAURI_SIGNING_PRIVATE_KEY = (Get-Content -Raw $updateKey).Trim()
}
if ($env:TAURI_SIGNING_PRIVATE_KEY) {
    $overlay.bundle.createUpdaterArtifacts = $true
}
[IO.File]::WriteAllText((Join-Path $generated 'signing.json'), ($overlay | ConvertTo-Json -Depth 6))

Push-Location (Join-Path $root 'apps\desktop')
try {
    cmd /c "npx tauri build --ci --bundles nsis --config src-tauri/installer/generated/signing.json"
    if ($LASTEXITCODE -ne 0) { throw 'the build failed' }
} finally { Pop-Location }

$release = Join-Path $tauri 'target\release'
$version = (Get-Content -Raw (Join-Path $tauri 'tauri.conf.json') | ConvertFrom-Json).version
$setup = Get-ChildItem (Join-Path $release "bundle\nsis\*_${version}_*-setup.exe") | Select-Object -First 1
# Tauri signs the application it packs, then puts its unsigned build copy back:
# the installer is the file to check here.
$signature = Get-AuthenticodeSignature $setup.FullName
if ($signature.SignerCertificate.Thumbprint -ne $thumbprint -or $signature.Status -eq 'HashMismatch') {
    throw "the installer is not signed as expected ($($signature.Status))"
}
# GitHub turns spaces in file names into dots: name the files without them.
Get-ChildItem $output -Filter '*-setup.exe*' | Remove-Item
$name = $setup.Name.Replace(' ', '-')
Copy-Item $setup.FullName (Join-Path $output $name)
Copy-Item (Join-Path $generated 'vyrncore.cer') $output -Force
if (Test-Path "$($setup.FullName).sig") { Copy-Item "$($setup.FullName).sig" (Join-Path $output "$name.sig") }
Get-ChildItem $output -Exclude SHA256SUMS | Get-FileHash |
    ForEach-Object { "$($_.Hash)  $(Split-Path $_.Path -Leaf)" } | Set-Content (Join-Path $output 'SHA256SUMS')
Write-Host "Installer: $(Join-Path $output $name)"
Write-Host "Certificate thumbprint: $thumbprint"
