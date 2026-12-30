# Starts the real app, opens and closes the flyout many times, measures memory and checks
# that it quits cleanly. Used by CI; safe to run by hand (it changes no audio settings).
param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [Parameter(Mandatory = $true)][string]$Out
)
$ErrorActionPreference = 'Stop'
trap {
    "FAILED: $_" | Out-File -FilePath (Join-Path $Out 'memory.txt') -Append
    Get-Process lineout -ErrorAction SilentlyContinue | Stop-Process -Force
    break
}
New-Item -ItemType Directory -Force $Out | Out-Null
$report = Join-Path $Out 'memory.txt'
Remove-Item $report -ErrorAction SilentlyContinue

function Send([string]$Argument) {
    $p = Start-Process -FilePath $Exe -ArgumentList $Argument -PassThru -Wait
    if ($p.ExitCode -ne 0) { throw "lineout $Argument exited with $($p.ExitCode)" }
}

function Measure-Memory([string]$Label) {
    $p = Get-Process -Id $script:app.Id
    $line = '{0,-28} private {1,6:N1} MB   working set {2,6:N1} MB   handles {3}' -f `
        $Label, ($p.PrivateMemorySize64 / 1MB), ($p.WorkingSet64 / 1MB), $p.HandleCount
    $line | Tee-Object -FilePath $report -Append
}

$script:app = Start-Process -FilePath $Exe -PassThru
Start-Sleep -Seconds 4
if ($app.HasExited) { throw "lineout exited at startup with code $($app.ExitCode)" }
Measure-Memory 'idle after start'

foreach ($round in 1..3) {
    Send '--toggle'
    Start-Sleep -Seconds 3
    Measure-Memory "flyout open ($round)"
    Send '--toggle'
    Start-Sleep -Seconds 3
    Measure-Memory "idle after close ($round)"
}

# Drive the real window the way a person would, with mouse and keyboard messages, and
# check through a separate process that the sound card really changed. The first output
# device is put back to where it was found.
Add-Type -AssemblyName System.Drawing
Add-Type -Namespace Win -Name Api -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, IntPtr title);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
'@

function First-Output {
    $file = Join-Path $Out 'state.txt'
    $p = Start-Process -FilePath $Exe -ArgumentList '--selftest', $file -PassThru -Wait
    if ($p.ExitCode -ne 0) { throw "selftest exited with $($p.ExitCode)" }
    $lines = Get-Content $file
    $at = [array]::IndexOf($lines, ($lines | Where-Object { $_ -match '^outputs: ' } | Select-Object -First 1))
    if ($lines[$at] -eq 'outputs: 0') { return $null }
    return $lines[$at + 1]
}

# Something has to be playing for an app row, with its icon, to show up. A second
# PowerShell loops a Windows system sound into the virtual sound card.
$player = $null
$wave = Get-ChildItem "$env:SystemRoot\Media\*.wav" -ErrorAction SilentlyContinue | Select-Object -First 1
if ($wave) {
    $loop = "`$p = New-Object System.Media.SoundPlayer '$($wave.FullName)'; `$p.PlayLooping(); Start-Sleep -Seconds 120"
    $player = Start-Process -FilePath (Get-Process -Id $PID).Path -ArgumentList '-NoProfile', '-Command', $loop -PassThru -WindowStyle Hidden
    Start-Sleep -Seconds 3
    $state = Join-Path $Out 'apps.txt'
    $p = Start-Process -FilePath $Exe -ArgumentList '--selftest', $state -PassThru -Wait
    $playing = Select-String -Path $state -Pattern '^    .*, icon$'
    if ($playing) {
        "ok  an app that is playing is listed with its icon -> $($playing[0].Line.Trim())" | Tee-Object -FilePath $report -Append
    } else {
        Get-Content $state | Tee-Object -FilePath $report -Append
        throw 'no playing app was listed with an icon'
    }
} else {
    'no system sound file found: skipped the icon check' | Tee-Object -FilePath $report -Append
}

$before = First-Output
if ($null -eq $before) {
    'no output device: skipped the click-through test' | Tee-Object -FilePath $report -Append
} else {
    Send '--toggle'
    Start-Sleep -Seconds 2
    $window = [Win.Api]::FindWindow('LineoutFlyout', [IntPtr]::Zero)
    if ($window -eq [IntPtr]::Zero) { throw 'the flyout window did not open' }
    $rect = New-Object 'Win.Api+RECT'
    [Win.Api]::GetWindowRect($window, [ref]$rect) | Out-Null
    $width = $rect.Right - $rect.Left
    $height = $rect.Bottom - $rect.Top
    $scale = $width / 372.0
    "flyout window ${width}x${height} at $($rect.Left),$($rect.Top), visible: $([Win.Api]::IsWindowVisible($window))" |
        Tee-Object -FilePath $report -Append
    try {
        $bitmap = New-Object System.Drawing.Bitmap $width, $height
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bitmap.Size)
        $bitmap.Save((Join-Path $Out 'live-flyout.png'))
    } catch {
        "could not capture the screen: $($_.Exception.Message)" | Tee-Object -FilePath $report -Append
    }

    function Post([uint32]$Message, [int]$W, [double]$X, [double]$Y) {
        $l = (([int]($Y * $scale)) -shl 16) -bor ([int]($X * $scale))
        [Win.Api]::PostMessage($window, $Message, [IntPtr]$W, [IntPtr]$l) | Out-Null
    }
    function Click([double]$X, [double]$Y) {
        Post 0x0200 0 $X $Y   # WM_MOUSEMOVE
        Post 0x0201 1 $X $Y   # WM_LBUTTONDOWN
        Post 0x0202 0 $X $Y   # WM_LBUTTONUP
        Start-Sleep -Milliseconds 700
    }
    function Expect([string]$Pattern, [string]$What) {
        $now = First-Output
        if ($now -notmatch $Pattern) { throw "${What}: expected /$Pattern/, the device reports: $now" }
        "ok  $What -> $($now.Trim())" | Tee-Object -FilePath $report -Append
    }

    # The first device's slider runs from x=48 to x=316 (at 100% scaling), centred on y=83.
    Click 182 83
    Expect ': 50%' 'click the middle of the slider'
    Click 24 83
    Expect ': 50%, muted' 'click the speaker button'
    Click 24 83
    Expect ': 50%, \d' 'click it again to unmute'
    # The slider that was clicked has the keyboard focus: Left arrow five times, 2% each.
    foreach ($i in 1..5) { Post 0x0100 0x25 0 0 }
    Start-Sleep -Milliseconds 700
    Expect ': 40%' 'five presses of the left arrow'
    Click 315.9 83
    Expect ': 100%' 'click the right end of the slider'
    Post 0x0100 0x1B 0 0      # Escape
    Start-Sleep -Seconds 1
    if ([Win.Api]::FindWindow('LineoutFlyout', [IntPtr]::Zero) -ne [IntPtr]::Zero) { throw 'Escape did not close the flyout' }
    'ok  Escape closes the flyout' | Tee-Object -FilePath $report -Append
    $after = First-Output
    if ($after -ne $before) { throw "device not restored: was '$before', now '$after'" }
    'ok  device left exactly as found' | Tee-Object -FilePath $report -Append
}

if ($player -and -not $player.HasExited) { $player.Kill() }

# A second copy must leave at once and not disturb the first.
$second = Start-Process -FilePath $Exe -PassThru
if (-not $second.WaitForExit(5000)) { $second.Kill(); throw 'a second copy kept running' }

# Open and close quickly, many times: looks for crashes and for leaks.
foreach ($i in 1..60) { Send '--toggle' }
Start-Sleep -Seconds 3
if ($app.HasExited) { throw "lineout crashed while toggling (code $($app.ExitCode))" }
Measure-Memory 'idle after 60 quick toggles'

Send '--quit'
if (-not $app.WaitForExit(8000)) { $app.Kill(); throw 'lineout did not quit when asked' }
"exit code $($app.ExitCode)" | Tee-Object -FilePath $report -Append
if ($app.ExitCode -ne 0) { throw "lineout quit with code $($app.ExitCode)" }

$log = Join-Path $env:LOCALAPPDATA 'Lineout\lineout.log'
if (Test-Path $log) {
    Copy-Item $log (Join-Path $Out 'lineout.log')
    if (Select-String -Path $log -Pattern 'crash:' -Quiet) { throw 'the app logged a crash' }
}
'smoke test passed' | Tee-Object -FilePath $report -Append
