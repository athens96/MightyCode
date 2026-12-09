# Runs the app's timing scenario (native/tauri's perf.rs) in fresh profiles and keeps each run's perf-result.json and perf.log
# under <Out>/<timestamp>-tauri-page-<n>/ (release/perf/ by default). Windows PowerShell 5.1, or PowerShell 7 on Windows and the Mac
# (MC-299: .github/workflows/perf.yml runs it on GitHub's hosted runners).
# The run measures the web shell: the page drives every op, and each phase adds pageLongTasks.
# The app opens its window for the run: leave the computer alone while it runs, as input and other programs change the numbers.
# sendBlockBasic / sendBlockMighty time Enter in the composer until the page draws the sent request (natural submit B1);
# their target is one frame, 50 ms or less, and the table's Target column says whether the run's p95 met it.
# MC-299: each round starts with idle (30 s untouched: the host's and the page engine's CPU and wakeups), each phase ends with
# memory (resident memory) and pushVolume (host -> page messages), and bigState runs every phase again with 20 loops and 200 notices
# shown. docs/performance.md lists the fields.
# -Executable is the Rust + Tauri app's MightyCode.exe, or target/<profile>/MightyCode on the Mac (native/tauri's build). Its host has
# no full renders or garbage collector: fullRenders, the in-place counts and gc read 0.
# Exits 1 when a run wrote no perf-result.json or did not finish every phase.
param(
    [Parameter(Mandatory = $true)][string]$Executable,
    [string]$State,
    [int]$Runs = 1,
    [string]$Out
)
$ErrorActionPreference = 'Stop'
# Windows PowerShell 5.1 has no $IsWindows (and runs only there).
$onWindows = ($PSVersionTable.PSEdition -ne 'Core') -or $IsWindows
$Executable = (Resolve-Path $Executable).Path
if ($State) {
    $State = (Resolve-Path $State).Path
    if (-not (Test-Path (Join-Path $State 'workspace-state.json'))) { throw "No workspace-state.json in $State" }
}
$repo = Split-Path -Parent $PSScriptRoot
if (-not $Out) { $Out = Join-Path (Join-Path $repo 'release') 'perf' }
$mode = 'tauri-page'
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$rows = @()
$failed = 0
# This machine's local data: %LOCALAPPDATA% on Windows, ~/Library/Application Support on the Mac (dirs::data_local_dir).
$localData = if ($onWindows) { $env:LOCALAPPDATA } else { Join-Path ([Environment]::GetFolderPath('UserProfile')) 'Library/Application Support' }
for ($n = 1; $n -le $Runs; $n++) {
    $dir = Join-Path ([System.IO.Path]::GetTempPath()) ("mighty-perf-" + [guid]::NewGuid().ToString('N'))
    # The app wants an empty profile; it creates the folder itself.
    $env:MIGHTY_PERF_STATE = if ($State) { $State } else { '' }
    Write-Host "Run $n/$Runs ($mode): $dir"
    $process = Start-Process -FilePath $Executable -ArgumentList @('--smoke-test', '--perf-scenario', '--smoke-exit', '--profile', "`"$dir`"") -PassThru
    if (-not $process.WaitForExit(1800000)) { $process.Kill(); Write-Warning "Run $n did not end within 30 minutes and was stopped." }
    # What the Tauri app keeps for a profile outside it (its webview data and local stores, as smoke.ps1 removes them) and its
    # read-only run's delegation folder go with the run.
    $name = $dir -replace '[^A-Za-z0-9-]', '_'
    if ($name.Length -gt 80) { $name = $name.Substring($name.Length - 80) }
    foreach ($kind in 'webview', 'browser', 'image-cache', 'file-originals', 'provider-catalog') {
        Remove-Item -Recurse -Force (Join-Path (Join-Path (Join-Path $localData 'dev.mightycode.native') $kind) $name) -ErrorAction SilentlyContinue
    }
    Remove-Item -Recurse -Force (Join-Path ([System.IO.Path]::GetTempPath()) ("mighty-delegation-smoke-" + $process.Id)) -ErrorAction SilentlyContinue
    $runOut = Join-Path $Out ("{0}-{1}-{2}" -f $stamp, $mode, $n)
    New-Item -ItemType Directory -Force -Path $runOut | Out-Null
    foreach ($file in @('perf-result.json', 'perf.log', 'smoke-result.json', 'startup.log')) {
        $path = Join-Path $dir $file
        if (Test-Path $path) { Copy-Item $path $runOut }
    }
    $logs = Join-Path $dir 'tauri-logs'
    if (Test-Path $logs) { Copy-Item -Recurse $logs $runOut }
    $resultFile = Join-Path $runOut 'perf-result.json'
    if (-not (Test-Path $resultFile)) { Write-Warning "Run $n wrote no perf-result.json (see $runOut)."; $failed++; continue }
    $result = Get-Content -Raw -Encoding UTF8 $resultFile | ConvertFrom-Json
    if (-not $result.completed) { Write-Warning "Run $n did not finish every phase (see $runOut)."; $failed++ }
    $rounds = @(@{ Label = ''; Phases = $result.phases })
    if ($result.bigState) { $rounds += @{ Label = 'bigState/'; Phases = $result.bigState.phases } }
    foreach ($round in $rounds) {
        foreach ($phase in $round.Phases.PSObject.Properties) {
            $value = $phase.Value
            $rows += [pscustomobject]@{
                Run         = $n
                Phase       = $round.Label + $phase.Name
                OpMedian    = $value.opMedian
                OpP95       = $value.opP95
                StallSum    = if ($value.stall) { $value.stall.lateBeyond33SumMs } else { '' }
                'Stalls>250' = if ($value.stall) { $value.stall.over250 } else { '' }
                Capped      = $value.capped
                LongTasks   = if ($value.pageLongTasks) { $value.pageLongTasks.count } else { '' }
                LongTaskMax = if ($value.pageLongTasks) { $value.pageLongTasks.maxMs } else { '' }
                HostCpu     = if ($value.host) { "$($value.host.cpuPercent)%" } else { '' }
                WebCpu      = if ($value.web) { "$($value.web.cpuPercent)%" } else { '' }
                HostMB      = if ($value.memory) { $value.memory.hostRssMB } else { '' }
                WebMB       = if ($value.memory) { $value.memory.webRssMB } else { '' }
                PushKB      = if ($value.pushVolume) { [math]::Round($value.pushVolume.bytes / 1024, 1) } else { '' }
                Target      = if ($value.targetMs) { if ($value.opP95 -le $value.targetMs) { "<= $($value.targetMs) ok" } else { "> $($value.targetMs) MISSED" } } else { '' }
            }
        }
    }
    Write-Host ("  {0} panes, {1} log entries, {2} graph runs, UI {3} -> {4}" -f $result.paneCount, $result.totalLogEntries, $result.graphRuns, $result.uiMode, $runOut)
}
Remove-Item Env:MIGHTY_PERF_STATE -ErrorAction SilentlyContinue
$rows | Format-Table -Property * -AutoSize | Out-String -Width 400 | Write-Host
if ($failed -gt 0) { exit 1 }
