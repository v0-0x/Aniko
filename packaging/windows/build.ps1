# Builds Sabiko for Windows: the installer and the portable zip, in -Out.
# Needs Rust, a C++ compiler with CMake, NASM, 7-Zip and NSIS.
# -Symbols has a debugger say what the functions are called.
param([string]$Out = "$PSScriptRoot\..\..\target\windows", [switch]$Symbols)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = Resolve-Path "$PSScriptRoot\..\.."

# mpv's own releases have no library for Windows; these builds are what its
# page leads to. Newer ones: change all three.
$mpvName = 'mpv-dev-x86_64-20261210-git-afd386480c.7z'
$mpvUrl = "https://github.com/shinchiro/mpv-winbuild-cmake/releases/download/20261210/$mpvName"
$mpvSum = '9f7cb0c52e4e1297aa5ab2e33fe59273b81646a8d93b9361042d8d4c875d3af5'
# They only start with vulkan-1.dll, which comes with the drivers of most
# graphics cards but not of all: it's in mpv's own release.
$vulkanName = 'mpv-v0.42.0-x86_64-pc-windows-msvc.zip'
$vulkanUrl = "https://github.com/mpv-player/mpv/releases/download/v0.42.0/$vulkanName"
$vulkanSum = '8dd69cbab079086765fa5d873c09513b2834b85d146c1301718a757e8c0595ef'

function Find-Program([string]$name, [string[]]$places) {
    $found = Get-Command $name -ErrorAction SilentlyContinue
    if ($found) { return $found.Source }
    $found = Get-Item $places -ErrorAction SilentlyContinue | Sort-Object FullName | Select-Object -Last 1
    if (-not $found) { throw "$name isn't installed" }
    $found.FullName
}

# Downloads it into the work folder, once, and gives its path.
function Get-Archive([string]$name, [string]$url, [string]$sum) {
    $archive = "$work\$name"
    if (-not (Test-Path $archive)) {
        curl.exe --fail --location --silent --show-error --retry 3 --output $archive $url
    }
    $real = (Get-FileHash -Algorithm SHA256 $archive).Hash
    if ($real -ne $sum) {
        Remove-Item $archive
        throw "$name has another checksum: $real"
    }
    $archive
}

$kits = "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\rc.exe"
$rc = Find-Program 'rc.exe' $kits
$nsis = Find-Program 'makensis.exe' "${env:ProgramFiles(x86)}\NSIS\makensis.exe"
$zip = Find-Program '7z.exe' "$env:ProgramFiles\7-Zip\7z.exe"

$env:SABIKO_COMMIT = git -C $root rev-parse HEAD
$env:SABIKO_VERSION = "0.1.$(git -C $root rev-list --count HEAD)"
$version = $env:SABIKO_VERSION
Write-Host "Sabiko $version ($env:SABIKO_COMMIT)"

New-Item -ItemType Directory -Force $Out | Out-Null
$Out = Resolve-Path $Out
# Those of other versions
Remove-Item "$Out\Sabiko-*"
$work = "$Out\work"
$files = "$work\files"
Remove-Item -Recurse -Force $files -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$files\licenses" | Out-Null

# libmpv
& $zip e -y -bso0 "-o$files" (Get-Archive $mpvName $mpvUrl $mpvSum) libmpv-2.dll
& $zip e -y -bso0 "-o$files" (Get-Archive $vulkanName $vulkanUrl $vulkanSum) vulkan-1.dll
foreach ($name in 'libmpv-2.dll', 'vulkan-1.dll') {
    if (-not (Test-Path "$files\$name")) { throw "There's no $name in what was downloaded" }
}

# Sabiko, with its icon and version
$parts = "$($version.Replace('.', ',')),0"
Set-Content "$work\version.h" "#define VERSION `"$version`"`n#define PARTS $parts"
$resources = "$work\sabiko.res"
$sdk = Split-Path (Split-Path $rc)
$include = $sdk -replace '\\bin\\', '\Include\'
& $rc /nologo /i $work /i "$include\um" /i "$include\shared" /fo $resources "$PSScriptRoot\sabiko.rc"
Push-Location $root
$strip = if ($Symbols) { 'none' } else { 'symbols' }
cargo rustc --release --locked --bin sabiko -- -C "link-arg=$resources" -C "strip=$strip"
Pop-Location
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$root\target" }
Copy-Item "$target\release\sabiko.exe" "$files\Sabiko.exe"

# Microsoft's runtime, for computers without it
$studio = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
$runtime = Get-Item "$studio\VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT" | Sort-Object FullName | Select-Object -Last 1
foreach ($name in 'vcruntime140.dll', 'vcruntime140_1.dll', 'msvcp140.dll') {
    Copy-Item "$runtime\$name" $files
}

Copy-Item "$root\LICENSE" "$files\licenses\Sabiko.txt"
Copy-Item "$root\assets\fonts\*.txt" "$files\licenses"
Copy-Item "$PSScriptRoot\libmpv.txt" "$files\licenses"

$portable = "$Out\Sabiko-$version-windows-x64-portable.zip"
& $zip a -tzip -mx=9 -bso0 $portable "$files\*"
$setup = "$Out\Sabiko-Setup-$version-windows-x64.exe"
Push-Location $PSScriptRoot
& $nsis /V2 "/DVERSION=$version" "/DPARTS=$version.0" "/DFILES=$files" "/DOUT=$setup" installer.nsi
Pop-Location
Get-Item $portable, $setup | ForEach-Object { Write-Host "$($_.Name): $([math]::Round($_.Length / 1MB)) MB" }
