# Makes the Windows files for a GitHub release in dist\ (at the repo root):
#   Drawer-Setup-<version>.exe       the installer (installer\drawer.iss)
#   Drawer-Windows-<version>.zip     Drawer.exe by itself: what copies of Drawer download to update, too
#   SHA256SUMS-Windows.txt           their checksums
# These copies of Drawer look for updates; ones built any other way don't. The list they read,
# windows-update.json, is signed by make-update-list.sh, which needs the update key: the release
# workflow runs it (docs/modules/updates.md).
# The version comes from windows\Cargo.toml. Mac counterpart: macos/scripts/release.sh.
# Usage: powershell -ExecutionPolicy Bypass -File windows\scripts\release.ps1
$ErrorActionPreference = 'Stop'
$windows = Split-Path -Parent $PSScriptRoot
$root = Split-Path -Parent $windows
Set-Location $windows

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { $cargo = 'cargo' }

$iscc = & (Join-Path $PSScriptRoot 'get-inno.ps1')
$env:DRAWER_UPDATES = '1'
try { & $cargo build --release -p drawer } finally { Remove-Item Env:DRAWER_UPDATES }
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

$dist = Join-Path $root 'dist'
$stage = Join-Path $dist 'stage-windows'
New-Item -ItemType Directory -Force $dist | Out-Null
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item target\release\Drawer.exe $stage

$zip = Join-Path $dist "Drawer-Windows-$version.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path (Join-Path $stage 'Drawer.exe') -DestinationPath $zip
Remove-Item -Recurse -Force $stage

$setup = Join-Path $dist "Drawer-Setup-$version.exe"
if (Test-Path $setup) { Remove-Item -Force $setup }
& $iscc /Qp "/DVersion=$version" "/DExe=$windows\target\release\Drawer.exe" "/DOut=$dist" installer\drawer.iss
if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed" }

$setup, $zip | ForEach-Object { "$((Get-FileHash -Algorithm SHA256 $_).Hash.ToLower())  $(Split-Path -Leaf $_)" } |
    Set-Content -Encoding ascii (Join-Path $dist 'SHA256SUMS-Windows.txt')

Write-Host ""
Write-Host "Release files for v${version}:"
Get-ChildItem $dist -File | Format-Table Name, Length
