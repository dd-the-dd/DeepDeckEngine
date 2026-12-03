<#
.SYNOPSIS
Runs a build command and reports its compile resource footprint as JSON.

.DESCRIPTION
Starts the given command (normally a cargo invocation), samples every rustc
and linker process every -IntervalMs milliseconds, and records:
  - total wall time and exit code;
  - the peak working set of every rustc invocation, keyed by --crate-name and
    target kind (lib, bin, test, build-script, ...);
  - the peak concurrent working set summed over all rustc processes and over
    all linker processes.
With -TargetDir it also reports the target directory size, the number of test
executables under <profile>/deps (test harnesses plus bin copies) and the size of the newest rlib per crate.

Example:
  ./scripts/measure-build.ps1 -TargetDir $env:CARGO_TARGET_DIR -OutFile m.json -- cargo test --workspace --no-run
#>
[CmdletBinding(PositionalBinding = $false)]
param(
    [int]$IntervalMs = 200,
    [string]$TargetDir = '',
    [string]$BuildProfile = 'debug',
    [string]$OutFile = '',
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$Command = @()
)

$ErrorActionPreference = 'Stop'

if ($Command.Count -gt 0 -and $Command[0] -eq '--') {
    $Command = @($Command | Select-Object -Skip 1)
}
if ($Command.Count -eq 0) {
    throw 'A command to measure is required, for example: -- cargo test --workspace --no-run'
}

function Format-Argument([string]$Value) {
    if ($Value -eq '') { return '""' }
    if ($Value -notmatch '[\s"]') { return $Value }
    return '"' + ($Value -replace '(\\*)"', '$1$1\"' -replace '(\\+)$', '$1$1') + '"'
}

function Get-RustcIdentity([string]$CommandLine) {
    $crate = 'unknown'
    $kind = 'lib'
    if ($CommandLine -match '--crate-name\s+([A-Za-z0-9_\-]+)') { $crate = $Matches[1] }
    if ($CommandLine -match '\s--test(\s|$)') {
        $kind = 'test'
    } elseif ($crate -eq 'build_script_build' -or $crate -like 'build_script_*') {
        $kind = 'build-script'
    } elseif ($CommandLine -match '--crate-type\s+([A-Za-z\-]+)') {
        $kind = $Matches[1]
    }
    if ($CommandLine -match '--print[\s=]') { $kind = 'probe' }
    return [pscustomobject]@{ crate = $crate; kind = $kind }
}

$linkerNames = @('link', 'lld-link', 'ld', 'ld.lld', 'cc', 'rust-lld')
$tracked = @{}       # pid -> record
$peakRustcTotal = [int64]0
$peakLinkerTotal = [int64]0
$peakConcurrentRustc = 0
$samples = 0

$exe = $Command[0]
$arguments = @($Command | Select-Object -Skip 1 | ForEach-Object { Format-Argument $_ }) -join ' '
$stopwatch = [System.Diagnostics.Stopwatch]::StartNew()
$startInfo = @{ FilePath = $exe; NoNewWindow = $true; PassThru = $true }
if ($arguments -ne '') { $startInfo.ArgumentList = $arguments }
$process = Start-Process @startInfo
$null = $process.Handle  # keep the handle so ExitCode is available after exit

function Update-Samples {
    $rustc = @(Get-Process -Name 'rustc' -ErrorAction SilentlyContinue)
    $script:peakConcurrentRustc = [Math]::Max($script:peakConcurrentRustc, $rustc.Count)
    $unknown = @($rustc | Where-Object { -not $script:tracked.ContainsKey($_.Id) })
    if ($unknown.Count -gt 0) {
        $lines = @{}
        foreach ($row in @(Get-CimInstance Win32_Process -Filter "Name='rustc.exe'" -ErrorAction SilentlyContinue)) {
            $lines[[int]$row.ProcessId] = [string]$row.CommandLine
        }
        foreach ($p in $unknown) {
            $identity = Get-RustcIdentity ($lines[$p.Id])
            $script:tracked[$p.Id] = [pscustomobject]@{
                crate = $identity.crate
                kind = $identity.kind
                peak = [int64]0
                firstSeenMs = $script:stopwatch.ElapsedMilliseconds
                lastSeenMs = $script:stopwatch.ElapsedMilliseconds
            }
        }
    }
    $total = [int64]0
    foreach ($p in $rustc) {
        $record = $script:tracked[$p.Id]
        try {
            $ws = [Math]::Max([int64]$p.WorkingSet64, [int64]$p.PeakWorkingSet64)
        } catch {
            $ws = [int64]$p.WorkingSet64
        }
        $total += [int64]$p.WorkingSet64
        if ($ws -gt $record.peak) { $record.peak = $ws }
        $record.lastSeenMs = $script:stopwatch.ElapsedMilliseconds
    }
    $script:peakRustcTotal = [Math]::Max($script:peakRustcTotal, $total)
    $linkTotal = [int64]0
    foreach ($p in @(Get-Process -Name $script:linkerNames -ErrorAction SilentlyContinue)) {
        $linkTotal += [int64]$p.WorkingSet64
    }
    $script:peakLinkerTotal = [Math]::Max($script:peakLinkerTotal, $linkTotal)
    $script:samples++
}

while (-not $process.HasExited) {
    Update-Samples
    Start-Sleep -Milliseconds $IntervalMs
}
$process.WaitForExit()
$stopwatch.Stop()

$mb = 1MB
$byTarget = @($tracked.Values | Group-Object crate, kind | ForEach-Object {
    $first = $_.Group[0]
    [pscustomobject]@{
        crate = $first.crate
        kind = $first.kind
        invocations = $_.Count
        peakWorkingSetMB = [Math]::Round((($_.Group | Measure-Object peak -Maximum).Maximum) / $mb, 1)
        observedSeconds = [Math]::Round((($_.Group | ForEach-Object { $_.lastSeenMs - $_.firstSeenMs } | Measure-Object -Sum).Sum) / 1000, 1)
    }
} | Sort-Object peakWorkingSetMB -Descending)

$summary = [ordered]@{
    command = ($Command -join ' ')
    exitCode = $process.ExitCode
    wallSeconds = [Math]::Round($stopwatch.Elapsed.TotalSeconds, 1)
    intervalMs = $IntervalMs
    samples = $samples
    rustcInvocations = $tracked.Count
    peakSingleRustcMB = if ($byTarget.Count -gt 0) { $byTarget[0].peakWorkingSetMB } else { 0 }
    peakConcurrentRustcMB = [Math]::Round($peakRustcTotal / $mb, 1)
    peakConcurrentRustcProcesses = $peakConcurrentRustc
    peakConcurrentLinkerMB = [Math]::Round($peakLinkerTotal / $mb, 1)
    rustc = $byTarget
}

if ($TargetDir -ne '') {
    if (-not (Test-Path -LiteralPath $TargetDir)) { throw "Target directory not found: $TargetDir" }
    $files = @(Get-ChildItem -LiteralPath $TargetDir -Recurse -File -Force -ErrorAction SilentlyContinue)
    $deps = Join-Path (Join-Path $TargetDir $BuildProfile) 'deps'
    $depFiles = @()
    if (Test-Path -LiteralPath $deps) { $depFiles = @(Get-ChildItem -LiteralPath $deps -File -ErrorAction SilentlyContinue) }
    $testExes = @($depFiles | Where-Object { $_.Extension -eq '.exe' -or ($_.Extension -eq '' -and $_.Name -match '-[0-9a-f]{16}$') })
    $rlibs = @($depFiles | Where-Object { $_.Extension -eq '.rlib' } | Group-Object { $_.BaseName -replace '-[0-9a-f]{16}$', '' } | ForEach-Object {
        $newest = $_.Group | Sort-Object LastWriteTime -Descending | Select-Object -First 1
        [pscustomobject]@{ crate = ($_.Name -replace '^lib', ''); copies = $_.Count; newestMB = [Math]::Round($newest.Length / $mb, 1) }
    } | Sort-Object newestMB -Descending)
    $summary.target = [ordered]@{
        path = (Resolve-Path -LiteralPath $TargetDir).Path
        profile = $BuildProfile
        totalGB = [Math]::Round((($files | Measure-Object Length -Sum).Sum) / 1GB, 2)
        profileGB = [Math]::Round((($files | Where-Object { $_.FullName.StartsWith((Join-Path $TargetDir $BuildProfile), [System.StringComparison]::OrdinalIgnoreCase) } | Measure-Object Length -Sum).Sum) / 1GB, 2)
        depsExecutables = $testExes.Count
        depsExecutablesGB = [Math]::Round((($testExes | Measure-Object Length -Sum).Sum) / 1GB, 2)
        rlibs = $rlibs
    }
}

$json = $summary | ConvertTo-Json -Depth 6
if ($OutFile -ne '') {
    [System.IO.File]::WriteAllText($OutFile, $json + "`n", (New-Object System.Text.UTF8Encoding($false)))
}
$json
exit $process.ExitCode
