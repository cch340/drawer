# Builds Drawer (Cropmark and Clipmark in one tray app) in release mode and installs it to
# %LOCALAPPDATA%\Programs\Drawer.
#   -Run  starts the installed copy afterwards.
# Stops a running Drawer first, and any standalone Cropmark.exe or Clipmark.exe from before
# Drawer (Drawer runs both tools now; their settings and history carry over).
param([switch]$Run)

$ErrorActionPreference = 'Stop'
$workspace = Split-Path -Parent $PSScriptRoot
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { $cargo = 'cargo' }

Push-Location $workspace
try {
    & $cargo build --release -p drawer
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed (exit $LASTEXITCODE)" }
} finally {
    Pop-Location
}

# Stop running copies, and wait until they have exited so the file can be replaced.
$names = 'Drawer', 'Cropmark', 'Clipmark'
Stop-Process -Name $names -ErrorAction SilentlyContinue
$deadline = (Get-Date).AddSeconds(10)
while ((Get-Process -Name $names -ErrorAction SilentlyContinue) -and (Get-Date) -lt $deadline) {
    Start-Sleep -Milliseconds 200
}

$dest = Join-Path $env:LOCALAPPDATA 'Programs\Drawer'
New-Item -ItemType Directory -Force -Path $dest | Out-Null
$exe = Join-Path $dest 'Drawer.exe'
Copy-Item -Force (Join-Path $workspace 'target\release\Drawer.exe') $exe
Write-Host "Installed $exe"

foreach ($old in 'Cropmark', 'Clipmark') {
    $dir = Join-Path $env:LOCALAPPDATA "Programs\$old"
    if (Test-Path (Join-Path $dir "$old.exe")) {
        Write-Host "The standalone $old is still in $dir. Drawer replaces it; delete that folder when you're happy."
    }
}

if ($Run) {
    Start-Process $exe
}
