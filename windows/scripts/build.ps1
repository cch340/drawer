# Builds Drawer in release mode and installs it to C:\Program Files\Drawer, the way Settings ›
# General › Permissions › Turn On… does: marked as an accessibility app (uiAccess), signed with
# a certificate made on this PC, and in the Start menu. Windows asks for approval once.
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

# As administrator: stop running copies (one with uiAccess can't be stopped from here), then
# let the new build install itself.
$built = Join-Path $workspace 'target\release\Drawer.exe'
$elevated = @"
`$names = 'Drawer', 'Cropmark', 'Clipmark'
Stop-Process -Name `$names -Force -ErrorAction SilentlyContinue
`$deadline = (Get-Date).AddSeconds(10)
while ((Get-Process -Name `$names -ErrorAction SilentlyContinue) -and (Get-Date) -lt `$deadline) { Start-Sleep -Milliseconds 200 }
`$p = Start-Process -FilePath '$($built -replace "'", "''")' -ArgumentList '--set-up-access' -Wait -PassThru
exit `$p.ExitCode
"@
$encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($elevated))
$install = Start-Process powershell.exe -Verb RunAs -Wait -PassThru -WindowStyle Hidden `
    -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-EncodedCommand', $encoded
if ($install.ExitCode -ne 0) { throw "installing failed (exit $($install.ExitCode)); run '$built --set-up-access' in an administrator terminal to see why" }

$exe = Join-Path $env:ProgramFiles 'Drawer\Drawer.exe'
Write-Host "Installed $exe"

foreach ($old in 'Cropmark', 'Clipmark') {
    $dir = Join-Path $env:LOCALAPPDATA "Programs\$old"
    if (Test-Path (Join-Path $dir "$old.exe")) {
        Write-Host "The standalone $old is still in $dir. Drawer replaces it; delete that folder when you're happy."
    }
}

if ($Run) {
    # Through the shell: Windows starts an accessibility app only that way.
    Start-Process $exe
}
