# Gets the Inno Setup that makes Drawer-Setup-<version>.exe, into target\tools (nothing is installed on
# this PC), and prints where its compiler is. The version is fixed and its download is checked.
# To move to another version, change both lines: the SHA-256 is on Inno Setup's GitHub release.
$ErrorActionPreference = 'Stop'
$version = '6.7.4'
$sha256 = 'a549929319f9120716677c685535ca4671e4b937b5fdc87e2585f32d8eb30e8c'

$tools = Join-Path (Split-Path -Parent $PSScriptRoot) 'target\tools'
$dir = Join-Path $tools "inno-$version"
$iscc = Join-Path $dir 'ISCC.exe'
if (-not (Test-Path $iscc)) {
    New-Item -ItemType Directory -Force $tools | Out-Null
    $setup = Join-Path $tools "innosetup-$version.exe"
    $ProgressPreference = 'SilentlyContinue'   # the bar makes the download many times slower
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    $url = "https://github.com/jrsoftware/issrc/releases/download/is-$($version -replace '\.', '_')/innosetup-$version.exe"
    Invoke-WebRequest -UseBasicParsing $url -OutFile $setup
    $got = (Get-FileHash -Algorithm SHA256 $setup).Hash
    if ($got -ne $sha256) { Remove-Item $setup; throw "Inno Setup's download isn't the one expected (SHA-256 $got)" }
    $p = Start-Process $setup -Wait -PassThru -ArgumentList '/PORTABLE=1', '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/CURRENTUSER', "/DIR=`"$dir`""
    if ($p.ExitCode -ne 0 -or -not (Test-Path $iscc)) { throw "Inno Setup couldn't be unpacked (exit $($p.ExitCode))" }
}
$iscc
