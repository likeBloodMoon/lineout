# Starts the real app, opens and closes the flyout many times, measures memory and checks
# that it quits cleanly. Used by CI; safe to run by hand (it changes no audio settings).
param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [Parameter(Mandatory = $true)][string]$Out
)
$ErrorActionPreference = 'Stop'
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
