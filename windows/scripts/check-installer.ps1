# Installs, updates, moves and uninstalls Drawer for real, beside the one you use and without touching
# it: a debug build in a sandbox (drawer\src\sandbox.rs), in a folder of its own with other names. Nothing
# asks for an administrator, and no tray icon, tool or keyboard hook runs. Takes about two minutes.
#   powershell -ExecutionPolicy Bypass -File windows\scripts\check-installer.ps1
# Run it after changing installer\drawer.iss, install.rs, updates.rs or make-update-list.sh.
# What it can't check: Windows' administrator prompt, and the certificate that goes with Program Files.
$ErrorActionPreference = 'Stop'
$windows = Split-Path -Parent $PSScriptRoot
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { $cargo = 'cargo' }
# git is in cmd, bin or mingw64\bin of Git's folder.
$git = Split-Path -Parent (Get-Command git).Source
while ($git -and -not (Test-Path (Join-Path $git 'bin\bash.exe'))) { $git = Split-Path -Parent $git }
$bash = if ($git) { Join-Path $git 'bin\bash.exe' }
if (-not $bash) { throw 'Git Bash is needed, for make-update-list.sh' }

Push-Location $windows
try {
    & $cargo build -p drawer
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
} finally { Pop-Location }
$built = Join-Path $windows 'target\debug\Drawer.exe'

$box = Join-Path $env:TEMP "drawer-sandbox-$PID"
New-Item -ItemType Directory $box | Out-Null
$env:DRAWER_SANDBOX = $box
# Without the sandbox, this would quit the Drawer you use.
if ((& $built --version | Out-String) -notmatch '\(sandbox\)') { throw "$built has no sandbox" }

$mine = "$box\Local\Programs\Drawer\Drawer.exe"
$everyones = "$box\ProgramFiles\Drawer\Drawer.exe"
$apps = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\DrawerSandbox_is1'
$registry = 'HKCU:\Software\DrawerSandbox'
$log = "$box\log.txt"
$script:failed = 0
$clock = [Diagnostics.Stopwatch]::StartNew()

function Test-That([string]$what, [bool]$ok) {
    Write-Host ("{0} {1,-60} {2,4:0} s" -f $(if ($ok) { 'PASS' } else { 'FAIL' }), $what, $clock.Elapsed.TotalSeconds)
    if (-not $ok) { $script:failed++ }
}
function Wait-Until([scriptblock]$true_, [int]$seconds = 20) {
    $until = (Get-Date).AddSeconds($seconds)
    while (-not (& $true_)) {
        if ((Get-Date) -gt $until) { return $false }
        Start-Sleep -Milliseconds 100
    }
    $true
}
function Read-Log { if (Test-Path $log) { Get-Content $log -Raw } else { '' } }
function Clear-Log { if (Test-Path $log) { Clear-Content $log } }
function Start-Drawer([string]$exe) {
    Clear-Log
    Start-Process $exe
    Wait-Until { (Read-Log) -match 'started' }
}
function Invoke-Setup([string]$exe, [string[]]$more = @()) {
    (Start-Process $exe -Wait -PassThru -ArgumentList (@('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/CURRENTUSER') + $more)).ExitCode
}
function Get-Length([string]$file) { if (Test-Path $file) { (Get-Item $file).Length } else { 0 } }

# A release: a zip, for make-update-list.sh to sign. The real one is the same exe, 16 bytes longer.
function New-Zip([string]$folder, [bool]$real) {
    $dir = New-Item -ItemType Directory "$box\$folder"
    if ($real) {
        Copy-Item $built "$dir\Drawer.exe"
        $file = [IO.File]::Open("$dir\Drawer.exe", "Append"); $file.Write([byte[]](1..16), 0, 16); $file.Close()
    } else {
        Set-Content "$dir\Drawer.exe" "refused before it is downloaded"
    }
    Compress-Archive "$dir\Drawer.exe" "$dir\Drawer.zip" -CompressionLevel Fastest
    Remove-Item "$dir\Drawer.exe"
}
# Two pairs of keys, and a list for each release: one signed with keys Drawer doesn't trust. In one go,
# because Git Bash is slow to start. openssl comes with Git; a key is the last 32 bytes of its file.
$makeLists = @'
set -euo pipefail
cd "$(dirname "$0")"
for keys in theirs ours; do
    mkdir $keys
    openssl genpkey -algorithm ed25519 -outform DER -out $keys/k.der
    tail -c 32 $keys/k.der | base64 -w0 > $keys/update-key.txt
    openssl pkey -inform DER -in $keys/k.der -pubout -outform DER | tail -c 32 | base64 -w0 > $keys/public.txt
done
list() { DRAWER_KEYS=$PWD/$2 bash "$LISTS" $1/Drawer.zip $3 "$DRAWER_SANDBOX_DOWNLOADS$1/Drawer.zip" "$(cat $2/public.txt)"; }
list foreign theirs 1.3.0; list good ours 1.3.0; list older ours 1.1.0
# A key that isn't the one Drawer trusts must not get as far as a release.
if DRAWER_KEYS=$PWD/theirs bash "$LISTS" good/Drawer.zip 1.3.0 x "$(cat ours/public.txt)"; then exit 1; fi
'@

$server = $null
try {
    $iscc = & (Join-Path $PSScriptRoot 'get-inno.ps1')
    & $iscc /Qp /DSandbox /DVersion=1.2.0 "/DExe=$built" "/DOut=$box" (Join-Path $windows 'installer\drawer.iss')
    if ($LASTEXITCODE -ne 0) { throw 'Inno Setup failed' }
    $setup = "$box\Drawer-Setup-1.2.0.exe"

    # A little web server for this folder, on this PC only.
    $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
    $listener.Start(); $port = $listener.LocalEndpoint.Port; $listener.Stop()
    $server = Start-Job -ArgumentList $box, $port {
        param($box, $port)
        $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, $port)
        $listener.Start()
        while ($true) {
            $client = $listener.AcceptTcpClient(); $stream = $client.GetStream()
            $line = [IO.StreamReader]::new($stream).ReadLine()
            if ($line -match '/stop ') { return }
            $file = Join-Path $box (($line -split ' ')[1].TrimStart('/'))
            $body = if (Test-Path $file) { [IO.File]::ReadAllBytes($file) } else { [byte[]]@() }
            $status = if (Test-Path $file) { '200 OK' } else { '404 Not Found' }
            $head = [Text.Encoding]::ASCII.GetBytes("HTTP/1.1 $status`r`nContent-Length: $($body.Length)`r`nConnection: close`r`n`r`n")
            $stream.Write($head, 0, $head.Length); $stream.Write($body, 0, $body.Length); $stream.Flush(); $client.Close()
        }
    }
    $env:DRAWER_SANDBOX_DOWNLOADS = "http://127.0.0.1:$port/"
    $env:DRAWER_SANDBOX_VERSION = '1.2.0'
    New-Zip 'good' $true; New-Zip 'foreign' $false; New-Zip 'older' $false
    $env:LISTS = (Join-Path $PSScriptRoot 'make-update-list.sh') -replace '\\', '/'
    [IO.File]::WriteAllText("$box\make.sh", ($makeLists -replace "`r", ''))
    & $bash ("$box\make.sh" -replace '\\', '/') | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'make-update-list.sh failed' }
    $env:DRAWER_SANDBOX_KEY = Get-Content "$box\ours\public.txt"
    $foreign, $good, $older = 'foreign', 'good', 'older' | ForEach-Object { "$($env:DRAWER_SANDBOX_DOWNLOADS)$_/windows-update.json" }
    $old = Get-Length $built; $new = $old + 16

    Write-Host ("-- Setup (ready after {0:0} s)" -f $clock.Elapsed.TotalSeconds)
    Test-That 'installs' ((Invoke-Setup $setup) -eq 0 -and (Get-Length $mine) -eq $old)
    Test-That 'adds Start and installed apps' ((Test-Path "$box\Drawer.lnk") -and (Get-ItemProperty $apps).DisplayVersion -eq '1.2.0')
    New-Item "$registry\Microsoft\Windows\CurrentVersion\Run" -Force | Set-ItemProperty -Name Drawer -Value 'elsewhere'
    Test-That 'starts' (Start-Drawer $mine)
    $run = "$registry\Microsoft\Windows\CurrentVersion\Run"
    Test-That 'Open at login starts this copy' ((Get-ItemProperty $run).Drawer -eq "`"$mine`" --signed-in")
    Test-That 'installs again over a running copy, which quits' ((Invoke-Setup $setup) -eq 0 -and (Read-Log) -match 'quit' -and (Get-Length $mine) -eq $old)

    Write-Host '-- updating the copy Setup installed'
    foreach ($case in @(@($foreign, "isn't signed"), @($older, 'nothing newer'), @("$($env:DRAWER_SANDBOX_DOWNLOADS)none.json", 'answered 404'))) {
        $env:DRAWER_SANDBOX_LIST = $case[0]
        New-Item "$box\update-now" | Out-Null
        [void](Start-Drawer $mine)
        Test-That "refuses: $($case[1])" ((Wait-Until { (Read-Log) -match 'no update' }) -and (Read-Log) -match $case[1] -and (Get-Length $mine) -eq $old)
        & $mine --quit | Out-Null
    }
    $env:DRAWER_SANDBOX_LIST = $good
    New-Item "$box\update-now" | Out-Null
    [void](Start-Drawer $mine)
    Test-That 'installs a signed one and starts it' ((Wait-Until { (Read-Log) -match "started .* $new" } 40) -and (Get-Length $mine) -eq $new)
    Test-That 'leaves nothing behind' ((Wait-Until { @(Get-ChildItem (Split-Path $mine) -Filter 'Drawer*.exe').Count -eq 1 }) -and -not (Test-Path "$box\Local\Drawer\update"))

    Write-Host '-- moving to Program Files (Turn On...)'
    Test-That 'installs there' ((Start-Process $mine '--set-up-access' -Wait -PassThru).ExitCode -eq 0 -and (Get-Length $everyones) -eq $new)
    & $mine --quit | Out-Null
    [void](Start-Drawer $everyones)
    Test-That 'removes the copy Setup installed' (Wait-Until { -not (Test-Path (Split-Path $mine)) -and -not (Test-Path $apps) -and -not (Test-Path "$box\Drawer.lnk") })
    Test-That 'and keeps running' ((Read-Log) -notmatch 'quit' -and (Get-ItemProperty $run).Drawer -eq "`"$everyones`" --signed-in")
    Test-That 'is in installed apps' ((Get-ItemProperty "$registry\Installed").UninstallString -eq "`"$everyones`" --uninstall")

    Write-Host '-- with Drawer in Program Files'
    Test-That 'Setup updates that copy' ((Invoke-Setup $setup) -eq 0 -and (Get-Length $everyones) -eq $old -and -not (Test-Path $mine) -and -not (Test-Path $apps))
    New-Item "$box\update-now" | Out-Null
    [void](Start-Drawer $everyones)
    Test-That 'updates itself' ((Wait-Until { (Read-Log) -match "started .* $new" } 40) -and (Get-Length $everyones) -eq $new)
    New-Item -ItemType Directory -Force "$box\Roaming\Clipmark" | Out-Null; Set-Content "$box\Roaming\Clipmark\settings.json" '{}'
    Test-That 'uninstalls' ((Start-Process $everyones '--uninstall', '--quiet' -Wait -PassThru).ExitCode -eq 0 -and (Wait-Until { -not (Test-Path (Split-Path $everyones)) }))
    Test-That 'takes its entries along' (-not (Test-Path "$registry\Installed") -and -not (Get-ItemProperty $run).Drawer -and -not (Test-Path "$box\Drawer for everyone.lnk"))
    Test-That 'keeps the settings' (Test-Path "$box\Roaming\Clipmark\settings.json")

    Write-Host '-- uninstalling the copy Setup installed'
    [void](Invoke-Setup $setup); [void](Start-Drawer $mine)
    [void](Start-Process "$(Split-Path $mine)\unins000.exe" '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -Wait -PassThru)
    Test-That 'quits it and removes everything' ((Wait-Until { -not (Test-Path (Split-Path $mine)) }) -and -not (Test-Path $apps) -and -not (Test-Path "$box\Drawer.lnk") -and (Read-Log) -match 'quit')
    Test-That 'keeps the settings' (Test-Path "$box\Roaming\Clipmark\settings.json")
} finally {
    & $built --quit | Out-Null
    if ($server) {
        # Stopping the job waits for a connection to come in: this is one.
        try { $client = [Net.Sockets.TcpClient]::new('127.0.0.1', $port); $ask = [Text.Encoding]::ASCII.GetBytes("GET /stop HTTP/1.1`r`n"); $client.GetStream().Write($ask, 0, $ask.Length) } catch {}
        [void](Wait-Job $server -Timeout 10)
        Remove-Job $server -Force
    }
    Write-Host "What's left is in $box, and HKCU\Software\DrawerSandbox: delete them when you've looked."
}
if ($script:failed) { Write-Host "$($script:failed) checks failed"; exit 1 }
Write-Host 'All passed'
