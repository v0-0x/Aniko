# Updates the last Aniko that ran in Electron the way it updates itself, to see
# that this one takes its place and has what it had. -OpenGL is as in try.ps1.
param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$OpenGL
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$folder = "$env:LOCALAPPDATA\Programs\Aniko"
$program = "$folder\Aniko.exe"
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$before = "$env:RUNNER_TEMP\before.exe"

function Assert([string]$what, [scriptblock]$check) {
    foreach ($n in 1..60) {
        if (& $check) { Write-Host "::notice::$what"; return }
        Start-Sleep -Milliseconds 500
    }
    Write-Host "::error::not so: $what"
    Get-ChildItem $folder, "$env:APPDATA\Aniko", "$env:APPDATA\Sabiko" -ErrorAction SilentlyContinue | Out-Host
    exit 1
}
function Stop-Aniko { Get-Process Aniko -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 3 }

curl.exe --fail --location --silent --show-error --retry 3 --output $before `
    https://github.com/v0-0x/Aniko/releases/download/windows-v3.0.69/Aniko-Setup-3.0.69-windows-x64.exe
if ((Get-FileHash $before).Hash -ne '1279ed079962de1e70ed0e7540334ebe212a173bcf2509af831c113c0f99781a') { throw 'Aniko 3.0.69 has another checksum' }
Start-Process $before '/S' -Wait
Start-Process $program
Assert 'Aniko 3.0.69 has its data' { Test-Path "$env:APPDATA\Aniko\aniko.db" }
Start-Sleep 8
Stop-Aniko
Set-ItemProperty $run 'app.kumo.desktop' "`"$program`" --background"

$done = Start-Process $Setup '--updated', '/S', '--force-run' -Wait -PassThru
Assert 'the update was installed' { $done.ExitCode -eq 0 -and (Test-Path "$folder\libmpv-2.dll") }
Assert 'it was started' { Get-Process Aniko -ErrorAction SilentlyContinue }
Assert 'nothing is left of the old program' { -not (Test-Path "$folder\resources") -and -not (Test-Path "$folder\Uninstall Aniko.exe") }
$listed = @(Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' | Where-Object DisplayName -Like 'Aniko*')
Assert "Windows lists one Aniko: $($listed.DisplayName)" { $listed.Count -eq 1 }
Stop-Aniko

Copy-Item "$OpenGL\*.dll" $folder
Start-Process $program
Assert 'it has data of its own' { Test-Path "$env:APPDATA\Sabiko\sabiko.db" }
Assert 'it starts at login in the place of the old one' {
    $entries = Get-ItemProperty $run
    $entries.Aniko -and -not $entries.'app.kumo.desktop'
}
Start-Sleep 5
Stop-Aniko
$query = "import sqlite3, sys; kv = lambda path: dict(sqlite3.connect(path).execute('select key, value from kv where key = ''share:identity''')); old, new = map(kv, sys.argv[1:]); sys.exit(0 if old and old == new else 1)"
$PSNativeCommandUseErrorActionPreference = $false
python -c $query "$env:APPDATA\Aniko\aniko.db" "$env:APPDATA\Sabiko\sabiko.db"
$isSame = $LASTEXITCODE -eq 0
Assert 'other devices know it as the one it was' { $isSame }
Start-Process "$folder\Uninstall.exe" '/S' -Wait
