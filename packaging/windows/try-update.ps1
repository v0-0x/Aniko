# Updates the last Aniko that ran in Electron the way it updates itself, to see
# that this one takes its place and has what it had. -OpenGL is as in try.ps1.
param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$Portable,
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
    Show-Logins
    if ($now.HasExited) { Write-Host "::error::Aniko ended with $($now.ExitCode)" }
    Get-WinEvent -FilterHashtable @{ LogName = 'Application'; StartTime = (Get-Date).AddMinutes(-5) } -ErrorAction SilentlyContinue |
        Where-Object Message -Like '*Aniko*' | ForEach-Object { Write-Host "::notice::$($_.Message -replace '\s+', ' ')" }
    Get-Content "$env:RUNNER_TEMP\log.txt" -ErrorAction SilentlyContinue | Out-Host
    exit 1
}
function Show-Logins { reg.exe query HKCU\Software\Microsoft\Windows\CurrentVersion\Run | Out-Host }
# What an installer starts isn't waited for.
function Install([string]$setup, [string[]]$options) {
    $one = Start-Process $setup $options -PassThru
    if (-not $one.WaitForExit(120000)) {
        Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, CommandLine | Format-Table -AutoSize | Out-String -Width 300 | Out-Host
        throw "$setup doesn't end"
    }
    Write-Host "$setup ended with $($one.ExitCode)"
    $one.ExitCode
}
function Stop-Aniko { Get-Process Aniko -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 3 }

curl.exe --fail --location --silent --show-error --retry 3 --output $before `
    https://github.com/v0-0x/Aniko/releases/download/windows-v3.0.69/Aniko-Setup-3.0.69-windows-x64.exe
if ((Get-FileHash $before).Hash -ne '1279ed079962de1e70ed0e7540334ebe212a173bcf2509af831c113c0f99781a') { throw 'Aniko 3.0.69 has another checksum' }
$null = Install $before '/S'
Start-Process $program
Assert 'Aniko 3.0.69 has its data' { Test-Path "$env:APPDATA\Aniko\aniko.db" }
Start-Sleep 8
Stop-Aniko
if (-not (Test-Path $run)) { $null = New-Item $run }
Set-ItemProperty $run 'app.kumo.desktop' "`"$program`" --background"

# One that isn't installed gets the new files among its own.
$unpacked = "$env:RUNNER_TEMP\unpacked"
Copy-Item -Recurse $folder $unpacked
Expand-Archive -Force $Portable $unpacked
Copy-Item "$OpenGL\*.dll" $unpacked

$code = Install $Setup '--updated', '/S', '--force-run'
Show-Logins
Assert 'the update was installed' { $code -eq 0 -and (Test-Path "$folder\libmpv-2.dll") }
Assert 'it was started' { Get-Process Aniko -ErrorAction SilentlyContinue }
Assert 'nothing is left of the old program' { -not (Test-Path "$folder\resources") -and -not (Test-Path "$folder\Uninstall Aniko.exe") }
$listed = @(Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' | Where-Object DisplayName -Like 'Aniko*')
Assert "Windows lists one Aniko: $($listed.DisplayName)" { $listed.Count -eq 1 }
Stop-Aniko

Copy-Item "$OpenGL\*.dll" $folder
# By itself Mesa would draw with Direct3D, which fails on such computers.
$env:GALLIUM_DRIVER = 'llvmpipe'
$now = Start-Process $program -RedirectStandardError "$env:RUNNER_TEMP\log.txt" -PassThru
$null = $now.Handle
Assert 'it has data of its own' { Test-Path "$env:APPDATA\Sabiko\sabiko.db" }
Assert 'it starts at login in the place of the old one' {
    $entries = Get-ItemProperty $run
    $entries.Aniko -and -not $entries.'app.kumo.desktop'
}
Start-Sleep 5
Stop-Aniko
$query = "import sqlite3, sys; kv = lambda path: dict(sqlite3.connect(path).execute('select key, value from kv where key = ?', ('share:identity',))); old, new = map(kv, sys.argv[1:]); sys.exit(0 if old and old == new else 1)"
$PSNativeCommandUseErrorActionPreference = $false
python -c $query "$env:APPDATA\Aniko\aniko.db" "$env:APPDATA\Sabiko\sabiko.db"
$isSame = $LASTEXITCODE -eq 0
Assert 'other devices know it as the one it was' { $isSame }

$null = Install "$folder\Uninstall.exe" '/S'
Start-Process "$unpacked\Aniko.exe"
Assert 'the unpacked one has nothing left of the old program' {
    -not (Test-Path "$unpacked\resources") -and -not (Test-Path "$unpacked\icudtl.dat") -and (Get-Process Aniko -ErrorAction SilentlyContinue)
}
Stop-Aniko
