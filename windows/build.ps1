# Builds the installer and the file that tells ad150 about a new version. Installs nothing.
#   powershell -ExecutionPolicy Bypass -File windows\build.ps1
# Both go in windows\build\upload, laid out as on https://ad150.app: see Releasing in README.md.
#
# Needs Rust, Node, Inno Setup 6, and what aws-lc-sys builds with: Visual Studio's C++ tools, CMake and NASM.
#
# To sign, have the certificate in Windows' store, where a USB token or a signing service's program puts
# it too, and give its thumbprint. This works with a certificate from anyone:
#   -Thumbprint   or AD150_SIGN_THUMBPRINT
#   -Timestamp    or AD150_SIGN_TIMESTAMP, the address of a timestamp server (RFC 3161), if not DigiCert's
#
# -Test makes a debug build that installs beside the real ad150, and knows AD150_ROOTS and AD150_REGISTRY.
# It goes in windows\build\test.
param(
    [string]$Thumbprint = $env:AD150_SIGN_THUMBPRINT,
    [string]$Timestamp = $env:AD150_SIGN_TIMESTAMP,
    [switch]$Test
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$build = Join-Path $PSScriptRoot 'build'
if ($Test) { $build = Join-Path $build 'test' }
$app = Join-Path $build 'ad150'
$upload = Join-Path $build 'upload'
$downloads = Join-Path $upload 'download'
$target = 'x86_64-pc-windows-msvc'
$site = 'https://ad150.app'
if (-not $Timestamp) { $Timestamp = 'http://timestamp.digicert.com' }

# PowerShell carries on after a program that fails.
function Invoke-Checked {
    $program, $rest = $args
    & $program @rest
    if ($LASTEXITCODE -ne 0) { throw "$program failed ($LASTEXITCODE)" }
}

# The first that is there: on the PATH, or where its installer puts it.
function Find-Program($name, $places) {
    $found = Get-Command $name -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Source
    if (-not $found) {
        $found = Get-Item $places -ErrorAction SilentlyContinue | Sort-Object FullName -Descending |
            Select-Object -First 1 -ExpandProperty FullName
    }
    if (-not $found) { throw "$name is not installed" }
    $found
}

$iscc = Find-Program 'ISCC.exe' "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
if ($Thumbprint) {
    $Thumbprint = $Thumbprint -replace '[^0-9A-Fa-f]'
    $signtool = Find-Program 'signtool.exe' "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe"
    $sign = 'sign', '/sha1', $Thumbprint, '/fd', 'SHA256', '/tr', $Timestamp, '/td', 'SHA256', '/d', 'ad150'
}

Push-Location (Join-Path $root 'app')
try {
    # So that nobody needs Microsoft's C++ runtime installed.
    $env:RUSTFLAGS = '-C target-feature=+crt-static'
    $kind = @()
    if (-not $Test) { $kind += '--release' }
    Invoke-Checked cargo build --locked @kind --target $target -p ad150-windows --bin ad150
} finally {
    Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
    Pop-Location
}

foreach ($old in $app, $upload) { if (Test-Path $old) { Remove-Item $old -Recurse -Force } }
New-Item $app, $downloads -ItemType Directory -Force | Out-Null
$folder = if ($Test) { 'debug' } else { 'release' }
Copy-Item (Join-Path $root "app\target\$target\$folder\ad150.exe") $app
Copy-Item (Join-Path $root 'LICENSE') (Join-Path $app 'LICENSE.txt')
Copy-Item (Join-Path $PSScriptRoot 'README.txt') $app
Invoke-Checked node (Join-Path $root 'tools\licences.mjs') $app --windows

$options = @("/DApp=$app", "/DOutput=$downloads", '/Qp')
if ($Test) { $options += '/DTest' }
if ($Thumbprint) {
    Invoke-Checked $signtool @sign (Join-Path $app 'ad150.exe')
    # Inno Setup has the uninstaller signed too. $q is its word for a quote, and $f for the file.
    $options += '/DSign', ('/Sad150=$q' + $signtool + '$q ' + ($sign -join ' ') + ' $f')
}
Invoke-Checked $iscc @options (Join-Path $PSScriptRoot 'installer.iss')

$installer = Get-Item (Join-Path $downloads '*.exe')
if ($Thumbprint) {
    foreach ($file in (Join-Path $app 'ad150.exe'), $installer.FullName) { Invoke-Checked $signtool verify /pa /tw $file }
}
$version = (Get-Item (Join-Path $app 'ad150.exe')).VersionInfo.ProductVersion
# What app\src\releases.rs reads. The last two are for whoever wants to check a download.
$latest = [ordered]@{
    version = $version
    download = "$site/download/$($installer.Name)"
    size = $installer.Length
    sha256 = (Get-FileHash $installer.FullName -Algorithm SHA256).Hash.ToLower()
}
# Not with Set-Content, which would put a mark before the text.
[IO.File]::WriteAllText((Join-Path $upload 'windows.json'), (($latest | ConvertTo-Json) + "`n"))

Get-ChildItem $upload -Recurse -File | Select-Object FullName, Length | Format-List
if (-not $Thumbprint) {
    Write-Warning 'NOTHING IS SIGNED. Windows warns people about this installer, and the Microsoft Store refuses it. See the top of build.ps1.'
}
