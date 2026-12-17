# Builds a Drawer tool in release mode and installs it to %LOCALAPPDATA%\Programs\<Tool>.
#   -Tool Cropmark (the default) or Clipmark
#   -Run  starts the installed copy afterwards.
param([ValidateSet('Cropmark', 'Clipmark')][string]$Tool = 'Cropmark', [switch]$Run)

$ErrorActionPreference = 'Stop'
$workspace = Split-Path -Parent $PSScriptRoot
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { $cargo = 'cargo' }

Push-Location $workspace
try {
    & $cargo build --release -p $Tool.ToLower()
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed (exit $LASTEXITCODE)" }
} finally {
    Pop-Location
}

# Stop a running copy, and wait until it has exited so the file can be replaced.
Stop-Process -Name $Tool -ErrorAction SilentlyContinue
$deadline = (Get-Date).AddSeconds(10)
while ((Get-Process -Name $Tool -ErrorAction SilentlyContinue) -and (Get-Date) -lt $deadline) {
    Start-Sleep -Milliseconds 200
}

$dest = Join-Path $env:LOCALAPPDATA "Programs\$Tool"
New-Item -ItemType Directory -Force -Path $dest | Out-Null
$exe = Join-Path $dest "$Tool.exe"
Copy-Item -Force (Join-Path $workspace "target\release\$Tool.exe") $exe
Write-Host "Installed $exe"

if ($Run) {
    Start-Process $exe
}
