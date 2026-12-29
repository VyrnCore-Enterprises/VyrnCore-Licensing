# Builds, signs and publishes the version in tauri.conf.json as a GitHub release, which the
# installed applications then update to. Older releases are deleted; their git tags stay.
#   powershell -ExecutionPolicy Bypass -File infrastructure\windows\publish-release.ps1
# Needs: a committed and pushed checkout, the GitHub CLI, and the update key.
param([ValidateRange(1, 100)][int]$Keep = 3, [string]$Notes = 'Vedi CHANGELOG.md.')
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
Set-Location $root
$repository = 'VyrnCore-Enterprises/VyrnCore-Licensing'

if (git status --porcelain) { throw 'commit your changes first: a release must match the repository' }
$commit = git rev-parse HEAD
if ($commit -ne (git rev-parse '@{u}')) { throw 'push this branch first' }
if (-not (Test-Path (Join-Path $env:USERPROFILE '.vyrncore\updater.key'))) { throw 'the update key is missing' }
$version = (Get-Content -Raw apps\desktop\src-tauri\tauri.conf.json | ConvertFrom-Json).version
$tag = "v$version"
$published = @(gh release list --repo $repository --limit 100 --json tagName | ConvertFrom-Json)
if ($LASTEXITCODE -ne 0) { throw 'cannot read the releases' }
if ($published.tagName -contains $tag) { throw "$tag is already published: raise the version first" }

& (Join-Path $PSScriptRoot 'build-installer.ps1')
$output = Join-Path $root 'dist-installer'
$setup = Get-ChildItem $output -Filter "*_${version}_*-setup.exe" | Select-Object -First 1
$signature = Join-Path $output "$($setup.Name).sig"
if (-not (Test-Path $signature)) { throw 'the update signature was not produced' }
$manifest = @{
    version = $version
    notes = $Notes
    pub_date = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    platforms = @{ 'windows-x86_64' = @{
        signature = (Get-Content -Raw $signature).Trim()
        url = "https://github.com/$repository/releases/download/$tag/$($setup.Name)"
    } }
}
$latest = Join-Path $output 'latest.json'
[IO.File]::WriteAllText($latest, ($manifest | ConvertTo-Json -Depth 5))

gh release create $tag --repo $repository --target $commit --latest --title "VyrnCore Commerce $version" --notes $Notes `
    $setup.FullName $signature $latest (Join-Path $output 'vyrncore.cer') (Join-Path $output 'SHA256SUMS')
if ($LASTEXITCODE -ne 0) { throw 'the release was not created' }

# Only releases of this application, newest version first.
$old = @(gh release list --repo $repository --limit 100 --json tagName | ConvertFrom-Json) |
    Where-Object { $_.tagName -match '^v\d+\.\d+\.\d+$' } |
    Sort-Object { [version]$_.tagName.Substring(1) } -Descending |
    Select-Object -Skip $Keep
foreach ($release in $old) {
    Write-Host "Deleting the old release $($release.tagName)"
    gh release delete $release.tagName --repo $repository --yes
}
Write-Host "Published https://github.com/$repository/releases/tag/$tag"
