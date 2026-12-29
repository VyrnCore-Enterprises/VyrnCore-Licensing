# Builds, signs and publishes a GitHub release, which the installed applications then update
# to. Older releases are deleted; their git tags stay. Run by .github/workflows/release.yml
# after every green CI run on main, or by hand:
#   powershell -ExecutionPolicy Bypass -File infrastructure\windows\publish-release.ps1
# The version is the one in tauri.conf.json if it is new, otherwise the latest release + 1.
param([ValidateRange(1, 100)][int]$Keep = 3, [string]$Notes, [switch]$DryRun)
$ErrorActionPreference = 'Stop'
# A stray quote in PATH makes cmd.exe lose every folder after it (gh, git, npx).
$env:PATH = $env:PATH.Replace('"', '')
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
Set-Location $root
$repository = 'VyrnCore-Enterprises/VyrnCore-Licensing'
$config = 'apps/desktop/src-tauri/tauri.conf.json'
$package = 'apps/desktop/package.json'

# Windows PowerShell passes a JSON array down the pipeline as one object: unroll it, or the
# comparisons below see all the releases as a single one.
function Get-Releases {
    $json = gh release list --repo $repository --limit 100 --json tagName
    if ($LASTEXITCODE -ne 0) { throw 'cannot read the releases' }
    $list = $json | ConvertFrom-Json
    $list | ForEach-Object { $_ } | Where-Object { $_.tagName -match '^v\d+\.\d+\.\d+$' } |
        Sort-Object { [version]$_.tagName.Substring(1) } -Descending
}

git fetch --quiet --tags origin
$commit = git rev-parse HEAD
if (-not $DryRun -and -not $env:GITHUB_ACTIONS) {
    if (git status --porcelain) { throw 'commit your changes first: a release must match the repository' }
    if ($commit -ne (git rev-parse '@{u}')) { throw 'push first' }
    if (-not (Test-Path (Join-Path $env:USERPROFILE '.vyrncore\updater.key'))) { throw 'the update key is missing' }
}
$newest = Get-Releases | Select-Object -First 1
$latest = if ($newest) { [version]$newest.tagName.Substring(1) }
$version = [version](Get-Content -Raw $config | ConvertFrom-Json).version
if ($latest) {
    # A slower, older run must not replace a newer release with older code.
    git merge-base --is-ancestor $commit "v$latest"
    if ($LASTEXITCODE -eq 0) { Write-Host "Nothing to publish: v$latest already contains $commit"; exit 0 }
    if ($version -le $latest) { $version = [version]"$($latest.Major).$($latest.Minor).$($latest.Build + 1)" }
}
$tag = "v$version"
if (-not $Notes) { $Notes = git log -1 --format=%s }
if ($DryRun) { Write-Host "Would publish $tag from $commit"; exit 0 }

try {
    foreach ($file in $config, $package) {
        $path = Join-Path $root $file
        $text = [regex]::new('"version": "[^"]+"').Replace([IO.File]::ReadAllText($path), "`"version`": `"$version`"", 1)
        [IO.File]::WriteAllText($path, $text)
    }
    & (Join-Path $PSScriptRoot 'build-installer.ps1')
} finally {
    # Checked clean above: this only undoes the version written for the build.
    git checkout --quiet -- $config $package
}
$output = Join-Path $root 'dist-installer'
$setup = Get-ChildItem $output -Filter "*_${version}_*-setup.exe" | Select-Object -First 1
$signature = Join-Path $output "$($setup.Name).sig"
if (-not (Test-Path $signature)) { throw 'the update signature was not produced' }
$manifest = @{
    version = "$version"   # a [version] object would become {Major, Minor, ...}
    notes = $Notes
    pub_date = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    platforms = @{ 'windows-x86_64' = @{
        signature = (Get-Content -Raw $signature).Trim()
        url = "https://github.com/$repository/releases/download/$tag/$($setup.Name)"
    } }
}
$manifestFile = Join-Path $output 'latest.json'
$json = $manifest | ConvertTo-Json -Depth 5
# The installed applications cannot update from a manifest they cannot read.
if (($json | ConvertFrom-Json).version -isnot [string]) { throw 'latest.json: the version must be text' }
[IO.File]::WriteAllText($manifestFile, $json)

gh release create $tag --repo $repository --target $commit --latest --title "VyrnCore Commerce $version" --notes $Notes `
    $setup.FullName $signature $manifestFile (Join-Path $output 'vyrncore.cer') (Join-Path $output 'SHA256SUMS')
if ($LASTEXITCODE -ne 0) { throw 'the release was not created' }

# Only releases of this application, newest version first.
$old = Get-Releases | Select-Object -Skip $Keep
foreach ($release in $old) {
    Write-Host "Deleting the old release $($release.tagName)"
    gh release delete $release.tagName --repo $repository --yes
}
Write-Host "Published https://github.com/$repository/releases/tag/$tag"
