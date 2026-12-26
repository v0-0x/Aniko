# Installs Sabiko like a user would, and uses it, to see that it works on this
# computer: it opens its window, plays -Video, closes the window, comes back,
# and is uninstalled.
# -Pictures gets pictures of the screen and what Sabiko said. Fails when it
# doesn't open or doesn't go on. -OpenGL is a folder with an opengl32.dll that
# draws without a graphics card, for computers that have none.
param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$Video,
    [Parameter(Mandatory)][string]$Pictures,
    [string]$OpenGL
)

$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Pictures | Out-Null
$Pictures = Resolve-Path $Pictures
$Video = Resolve-Path $Video
$log = "$Pictures\log.txt"
$folder = "$env:LOCALAPPDATA\Programs\Sabiko"
$program = "$folder\Sabiko.exe"
$shortcut = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Sabiko.lnk"
$env:SABIKO_DATA_DIR = "$([IO.Path]::GetTempPath())sabiko-$PID"

Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class Screen {
    delegate bool Seen(IntPtr window, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(Seen seen, IntPtr data);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr window, out int process);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int size);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, uint message, IntPtr a, IntPtr b);
    [DllImport("user32.dll")] public static extern int GetSystemMetrics(int which);

    // The visible window of a process that has a title, or nothing.
    public static IntPtr WindowOf(int process) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((window, _) => {
            int of;
            GetWindowThreadProcessId(window, out of);
            var title = new StringBuilder(200);
            if (of != process || !IsWindowVisible(window) || GetWindowText(window, title, 200) == 0) return true;
            found = window;
            return false;
        }, IntPtr.Zero);
        return found;
    }

    public static void Close(IntPtr window) {
        PostMessage(window, 0x0010, IntPtr.Zero, IntPtr.Zero);
    }
}
'@

function Save-Picture([string]$name) {
    try {
        $picture = [Drawing.Bitmap]::new([Screen]::GetSystemMetrics(0), [Screen]::GetSystemMetrics(1))
        [Drawing.Graphics]::FromImage($picture).CopyFromScreen(0, 0, 0, 0, $picture.Size)
        $picture.Save("$Pictures\$name.png")
    } catch { Write-Host "::notice::no picture of ${name}: $_" }
}
function Get-Log { Get-Content $log, "$log.2", "$log.out" -ErrorAction SilentlyContinue }
function Stop-Trying([string]$why) {
    Write-Host "::error::$why"
    Save-Picture 'failed'
    Get-Log | Select-Object -Last 30 | ForEach-Object { Write-Host "::notice::$_" }
    # What Windows itself says of a program that crashed.
    Get-WinEvent -FilterHashtable @{ LogName = 'Application'; ProviderName = 'Application Error'; StartTime = (Get-Date).AddMinutes(-10) } -ErrorAction SilentlyContinue |
        Select-Object -First 3 | ForEach-Object { Write-Host "::notice::$($_.Message -replace '\s+', ' ')" }
    Stop-Process -Name Sabiko -Force -ErrorAction SilentlyContinue
    exit 1
}
# Starts it for a moment, and says how that went.
function Show-Start([string]$how, [string[]]$arguments) {
    $given = if ($arguments) { @{ ArgumentList = $arguments } } else { @{} }
    $one = Start-Process $program @given -PassThru -RedirectStandardError "$log.3" -RedirectStandardOutput "$log.out"
    $null = $one.Handle
    $went = if ($one.WaitForExit(8000)) { "ends with $($one.ExitCode)" } else { Stop-Process $one -Force; 'goes on' }
    Write-Host "::notice::${how}: it $went. $(Get-Content "$log.3" -ErrorAction SilentlyContinue | Select-Object -First 3)"
}
# Where in the program it ended, by Microsoft's debugger.
function Show-Cause {
    Show-Start 'only serving' 'serve', '--port', '47931'
    if ($OpenGL) {
        Get-ChildItem $OpenGL -Filter *.dll | ForEach-Object { Remove-Item "$folder\$($_.Name)" }
        Show-Start 'with the OpenGL of Windows'
        Copy-Item "$OpenGL\*.dll" $folder
    }
    $debugger = "${env:ProgramFiles(x86)}\Windows Kits\10\Debuggers\x64\cdb.exe"
    if (-not (Test-Path $debugger)) { Write-Host '::notice::there is no debugger here'; return }
    Set-Content "$Pictures\debug.txt" @'
bu ntdll!RtlExitUserProcess "k 60;q"
g
.lastevent
k 60
q
'@
    $symbols = Resolve-Path "$PSScriptRoot\..\..\target\release"
    $one = Start-Process $debugger "-y `"$symbols;$symbols\deps`" -cf `"$Pictures\debug.txt`" `"$program`"" -PassThru -NoNewWindow -RedirectStandardOutput "$Pictures\debugger.txt"
    if (-not $one.WaitForExit(60000)) { Stop-Process $one -Force }
    Get-Content "$Pictures\debugger.txt" | Select-Object -Last 70 | ForEach-Object { Write-Host $_ }
}
function Wait-Until([int]$seconds, [scriptblock]$check) {
    foreach ($n in 1..($seconds * 2)) {
        if (& $check) { return $true }
        Start-Sleep -Milliseconds 500
    }
    $false
}

# Installing
$done = Start-Process $Setup '/S' -Wait -PassThru
if ($done.ExitCode -ne 0) { Stop-Trying "the installer ended with $($done.ExitCode)" }
foreach ($file in $program, "$folder\libmpv-2.dll", "$folder\vulkan-1.dll", "$folder\Uninstall.exe", $shortcut) {
    if (-not (Test-Path $file)) { Stop-Trying "the installer didn't put $file there" }
}
$offered = Get-ItemProperty 'HKCU:\Software\Classes\.mkv\OpenWithProgids' -Name 'Sabiko.Video' -ErrorAction SilentlyContinue
if (-not $offered) { Stop-Trying "Sabiko isn't offered for videos" }
Write-Host "::notice::installed Sabiko $((Get-Item $program).VersionInfo.ProductVersion)"
if ($OpenGL) { Copy-Item "$OpenGL\*.dll" $folder }

# Its window
$sabiko = Start-Process $program -PassThru -RedirectStandardError $log -RedirectStandardOutput "$log.out"
$null = $sabiko.Handle
$has = { $sabiko.HasExited -or [Screen]::WindowOf($sabiko.Id) -ne [IntPtr]::Zero }
$null = Wait-Until 40 $has
if ($sabiko.HasExited) {
    Show-Cause
    Stop-Trying "Sabiko ended by itself with $($sabiko.ExitCode)"
}
if ([Screen]::WindowOf($sabiko.Id) -eq [IntPtr]::Zero) { Stop-Trying 'Sabiko has no window' }
Start-Sleep 8
Save-Picture 'window'

# A video, which a second start hands on
$second = Start-Process $program "`"$Video`"" -PassThru
$null = $second.Handle
if (-not $second.WaitForExit(15000)) { Stop-Trying "a second start didn't hand on its video" }
Start-Sleep 8
Save-Picture 'video'
Start-Sleep 4
Save-Picture 'video-later'
if ($sabiko.HasExited) { Stop-Trying "Sabiko ended when it played a video, with $($sabiko.ExitCode)" }

# Closing the window ends Sabiko, unless it's to keep running
[Screen]::Close([Screen]::WindowOf($sabiko.Id))
if (-not $sabiko.WaitForExit(20000)) { Stop-Trying "Sabiko didn't end with its window" }
if ($sabiko.ExitCode -ne 0) { Stop-Trying "Sabiko ended with $($sabiko.ExitCode)" }

# Kept running, it starts without its window, and shows and closes it as often
# as is wanted
python -c "import json, os, sqlite3; db = sqlite3.connect(os.path.join(os.environ['SABIKO_DATA_DIR'], 'sabiko.db')); db.execute('insert or replace into kv (key, value) values (?, ?)', ('settings', json.dumps({'desktop': {'keepRunning': True}}))); db.commit()"
if ($LASTEXITCODE -ne 0) { Stop-Trying "Sabiko's settings couldn't be written" }
$sabiko = Start-Process $program '--background' -PassThru -RedirectStandardError "$log.2" -RedirectStandardOutput "$log.out"
$null = $sabiko.Handle
Start-Sleep 10
if ($sabiko.HasExited) { Stop-Trying "Sabiko ended without its window, with $($sabiko.ExitCode)" }
if ([Screen]::WindowOf($sabiko.Id) -ne [IntPtr]::Zero) { Stop-Trying 'Sabiko has a window it was not to have' }
foreach ($time in 1, 2) {
    Start-Process $program
    $null = Wait-Until 20 $has
    if ($sabiko.HasExited -or [Screen]::WindowOf($sabiko.Id) -eq [IntPtr]::Zero) { Stop-Trying "Sabiko didn't come back, time $time" }
    Start-Sleep 4
    Save-Picture "back-$time"
    [Screen]::Close([Screen]::WindowOf($sabiko.Id))
    Start-Sleep 4
    if ($sabiko.HasExited) { Stop-Trying "Sabiko ended with its window, though it's to keep running" }
    if ([Screen]::WindowOf($sabiko.Id) -ne [IntPtr]::Zero) { Stop-Trying "Sabiko's window didn't close" }
}
Save-Picture 'closed'
$sabiko.Refresh()
Write-Host "::notice::without its window it uses $([math]::Round($sabiko.WorkingSet64 / 1MB)) MB"
Stop-Process $sabiko
$sabiko.WaitForExit()

if ($failed = Get-Log | Select-String "couldn't|can't|failed|mpv" | Select-Object -First 5) {
    $failed | ForEach-Object { Write-Host "::notice::it said: $_" }
}

# Uninstalling
Start-Process "$folder\Uninstall.exe" '/S' -Wait
$gone = Wait-Until 30 { -not (Test-Path $program) -and -not (Test-Path $shortcut) }
if (-not $gone) { Stop-Trying "Sabiko wasn't uninstalled" }
if (-not (Test-Path "$env:SABIKO_DATA_DIR\sabiko.db")) { Stop-Trying "Sabiko's data isn't there" }
Write-Host '::notice::Sabiko installed, opened, played a video, ended and was uninstalled'
