# Builds Cropmark in release mode and installs it to %LOCALAPPDATA%\Programs\Cropmark.
# -Run starts the installed copy afterwards.
param([switch]$Run)

$ErrorActionPreference = 'Stop'
$crate = Split-Path -Parent $PSScriptRoot
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { $cargo = 'cargo' }

Push-Location $crate
try {
    & $cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed (exit $LASTEXITCODE)" }
} finally {
    Pop-Location
}

# Stop a running copy, and wait until it has exited so the file can be replaced.
Stop-Process -Name Cropmark -ErrorAction SilentlyContinue
$deadline = (Get-Date).AddSeconds(10)
while ((Get-Process -Name Cropmark -ErrorAction SilentlyContinue) -and (Get-Date) -lt $deadline) {
    Start-Sleep -Milliseconds 200
}

$dest = Join-Path $env:LOCALAPPDATA 'Programs\Cropmark'
New-Item -ItemType Directory -Force -Path $dest | Out-Null
$exe = Join-Path $dest 'Cropmark.exe'
Copy-Item -Force (Join-Path $crate 'target\release\Cropmark.exe') $exe
Write-Host "Installed $exe"

if ($Run) {
    Start-Process $exe
}
