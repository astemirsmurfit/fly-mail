# FlyMail 1.1.0 release helper. Verification only unless -Publish is supplied.
[CmdletBinding()]
param(
    [switch]$Publish,
    [string]$Archive = (Join-Path $PSScriptRoot 'fly-mail-1.1.0.tgz')
)
$ErrorActionPreference = 'Stop'
$registry = 'https://registry.npmjs.org/'
$release = 'fly-mail@1.1.0'
$expected = 'F5AB33A45ACA4D74C99754113DE9C97D8002349265961BC3AEFB999B608B3DC6'
$integrity = 'sha512-PYJBLdWZ4UmZrVajGVcPgFyB9Dmf7YRf/ukieeh7NIzmOc9SoBoG4sRL/X8MS7+tGuxSulXvKTFeaPJ1Ea5g6A=='
$npm = if ($env:OS -eq 'Windows_NT') {'npm.cmd'} else {'npm'}
$path = (Resolve-Path -LiteralPath $Archive).ProviderPath
function Assert-FlyMailArchive {
    if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $expected) {
        throw 'Archive checksum mismatch. Use the original release tarball.'
    }
}
Assert-FlyMailArchive
$common = @('publish', $path, '--access=public', '--tag=latest', '--ignore-scripts', "--registry=$registry")
$report = & $npm @common --dry-run --json
if ($LASTEXITCODE -ne 0) { throw 'npm dry run failed.' }
$summary = ($report -join [Environment]::NewLine) | ConvertFrom-Json
if ($summary.id -ne $release -or $summary.integrity -cne $integrity -or $summary.files.Count -ne 33) {
    throw 'Unexpected release identity, integrity or file count.'
}
Write-Host "Verified $release (33 files, SHA-256 and SHA-512)."
if (!$Publish) {
    Write-Host 'Dry run only. Nothing was published.'
    return
}
$account = & $npm whoami "--registry=$registry"
if ($LASTEXITCODE -ne 0) { throw 'Sign in with npm login before publishing.' }
Write-Host "Publishing $release publicly as $account."
Assert-FlyMailArchive
& $npm @common
if ($LASTEXITCODE -ne 0) { throw 'npm did not confirm publication. Check the registry before retrying.' }
foreach ($attempt in 1..5) {
    $actual = & $npm view $release dist.integrity "--registry=$registry" --prefer-online
    if ($LASTEXITCODE -eq 0 -and $actual -ceq $integrity) {
        Write-Host "Verified https://www.npmjs.com/package/fly-mail/v/1.1.0"
        return
    }
    Start-Sleep -Seconds 3
}
throw 'Publication reported success but registry integrity is not verified. Do not republish.'
