# Makes the Windows files for a GitHub release in dist\ (at the repo root):
#   Drawer-Windows-<version>.zip     Drawer.exe (Cropmark and Clipmark)
#   SHA256SUMS-Windows.txt           its checksum
# The version comes from windows\Cargo.toml. Mac counterpart: macos/scripts/release.sh.
# Usage: powershell -ExecutionPolicy Bypass -File windows\scripts\release.ps1
$ErrorActionPreference = 'Stop'
$windows = Split-Path -Parent $PSScriptRoot
$root = Split-Path -Parent $windows
Set-Location $windows

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { $cargo = 'cargo' }

& $cargo build --release -p drawer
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

$hash = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLower()
"$hash  $(Split-Path -Leaf $zip)" | Set-Content -Encoding ascii (Join-Path $dist 'SHA256SUMS-Windows.txt')

Write-Host ""
Write-Host "Release files for v${version}:"
Get-ChildItem $dist -File | Format-Table Name, Length
