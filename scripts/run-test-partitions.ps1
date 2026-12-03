<#
.SYNOPSIS
Runs one compiled Rust test binary in deterministic runtime partitions.

.DESCRIPTION
Builds the selected test target once, lists its tests, and splits them into
-Partitions disjoint groups. Each partition is a set of libtest module filters
(`a::b::`), so the same binary is reused by every partition: no Cargo feature,
cfg or rebuild changes between partitions.

A test's group is its parent module path. Because libtest filters are
substring matches, two groups whose filters can select each other's tests are
merged into one class. Classes are assigned largest first to the least-loaded
partition (ties broken by ordinal key order and partition number), which is
deterministic for a given test list. The script then proves that every listed test is selected
by exactly one partition, and after each run it checks libtest's
passed+failed+ignored total against that partition's expected test count. The
run fails if any test would run twice, never, or did not report.

.PARAMETER Package
Cargo package (`-p`).

.PARAMETER Target
`lib` for the library unit-test binary, or the name of a `[[test]]` target.

.PARAMETER Features
Optional comma-separated Cargo features.

.PARAMETER NoDefaultFeatures
Passes --no-default-features.

.PARAMETER Partitions
Number of partitions (default 4).

.PARAMETER Only
Runs only this 1-based partition (still validates the complete partitioning).
Useful on memory-constrained machines or for parallel CI jobs.

.PARAMETER Ignored
Partitions and runs only `#[ignore]` tests (libtest `--ignored`).

.PARAMETER ListOnly
Prints the partition plan without running tests.

.EXAMPLE
./scripts/run-test-partitions.ps1 -Package deepdeck-engine-runtime -Target lib -Partitions 4
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string] $Package,
    [string] $Target = 'lib',
    [string] $Features = '',
    [switch] $NoDefaultFeatures,
    [ValidateRange(1, 64)][int] $Partitions = 4,
    [ValidateRange(0, 64)][int] $Only = 0,
    [switch] $Ignored,
    [switch] $ListOnly
)

$ErrorActionPreference = 'Stop'
if ($Only -gt $Partitions) { throw "-Only $Only exceeds -Partitions $Partitions" }

$cargoArguments = @('test', '--locked', '-p', $Package)
if ($NoDefaultFeatures) { $cargoArguments += '--no-default-features' }
if (-not [string]::IsNullOrWhiteSpace($Features)) { $cargoArguments += @('--features', $Features) }
if ($Target -eq 'lib') { $cargoArguments += '--lib' } else { $cargoArguments += @('--test', $Target) }

function Invoke-Cargo([string[]]$Arguments) {
    # Cargo writes progress to stderr; keep it visible without letting
    # Windows PowerShell promote it to a terminating error.
    $prior = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $output = @(& cargo @Arguments 2>&1 | ForEach-Object { $_.ToString() })
        return [pscustomobject]@{ ExitCode = $LASTEXITCODE; Lines = $output }
    }
    finally { $ErrorActionPreference = $prior }
}

function New-OrdinalMap { return New-Object System.Collections.Hashtable ([StringComparer]::Ordinal) }

# 1. Build once (also proves the binary links before listing).
$timer = [Diagnostics.Stopwatch]::StartNew()
$build = Invoke-Cargo ($cargoArguments + @('--no-run'))
$build.Lines | ForEach-Object { Write-Host $_ }
if ($build.ExitCode -ne 0) { exit $build.ExitCode }
Write-Host ("Built {0} {1} in {2:N1}s" -f $Package, $Target, $timer.Elapsed.TotalSeconds)

# 2. List the tests that this mode will execute.
$listArguments = $cargoArguments + @('--', '--list', '--format', 'terse')
if ($Ignored) { $listArguments += '--ignored' }
$list = Invoke-Cargo $listArguments
if ($list.ExitCode -ne 0) { $list.Lines | ForEach-Object { Write-Host $_ }; exit $list.ExitCode }
$tests = New-Object System.Collections.Generic.List[string]
$seen = New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::Ordinal)
foreach ($line in $list.Lines) {
    if ($line.EndsWith(': test') -and $seen.Add($line.Substring(0, $line.Length - 6))) { $tests.Add($line.Substring(0, $line.Length - 6)) }
}
$tests.Sort([StringComparer]::Ordinal)
if ($tests.Count -eq 0) {
    Write-Host "No $(if ($Ignored) { 'ignored ' })tests in $Package $Target."
    exit 0
}

# 3. Group tests by parent module; merge groups whose filters overlap.
$testSet = New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::Ordinal)
foreach ($test in $tests) { [void]$testSet.Add($test) }
$groupOf = New-OrdinalMap
$groupSet = New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::Ordinal)
$groupKeys = New-Object System.Collections.Generic.List[string]
foreach ($test in $tests) {
    $cut = $test.LastIndexOf('::')
    $key = if ($cut -gt 0) { $test.Substring(0, $cut) } else { $test }
    $groupOf[$test] = $key
    if ($groupSet.Add($key)) { $groupKeys.Add($key) }
}
$filters = New-OrdinalMap
# A group key that is itself a test name keeps its exact name as filter.
foreach ($key in $groupKeys) { $filters[$key] = if ($testSet.Contains($key)) { $key } else { "$key::" } }
$parent = New-OrdinalMap
foreach ($key in $groupKeys) { $parent[$key] = $key }
function Find-Root([string]$Key) {
    while ($parent[$Key] -ne $Key) { $parent[$Key] = $parent[$parent[$Key]]; $Key = $parent[$Key] }
    return $Key
}
# Every (filter, test) selection; libtest filters are ordinal substrings.
$selectors = New-OrdinalMap
foreach ($test in $tests) { $selectors[$test] = New-Object System.Collections.Generic.List[string] }
foreach ($key in $groupKeys) {
    $filter = $filters[$key]
    foreach ($test in $tests) {
        if ($test.IndexOf($filter, [StringComparison]::Ordinal) -ge 0) {
            $selectors[$test].Add($key)
            $a = Find-Root $key; $b = Find-Root $groupOf[$test]
            if ($a -ne $b) { if ([string]::CompareOrdinal($a, $b) -lt 0) { $parent[$b] = $a } else { $parent[$a] = $b } }
        }
    }
}
$classSize = New-OrdinalMap
foreach ($test in $tests) {
    $root = Find-Root $groupOf[$test]
    if ($classSize.ContainsKey($root)) { $classSize[$root]++ } else { $classSize[$root] = 1 }
}
$classes = New-Object System.Collections.Generic.List[string]
foreach ($root in $classSize.Keys) { $classes.Add([string]$root) }
$classes.Sort([Comparison[string]] {
        param($left, $right)
        $bySize = $classSize[$right].CompareTo($classSize[$left])
        if ($bySize -ne 0) { return $bySize }
        return [string]::CompareOrdinal($left, $right)
    })
$load = @{}
foreach ($partition in 1..$Partitions) { $load[$partition] = 0 }
$classBucket = New-OrdinalMap
foreach ($root in $classes) {
    $best = 1
    foreach ($partition in 2..([Math]::Max(2, $Partitions))) {
        if ($partition -le $Partitions -and $load[$partition] -lt $load[$best]) { $best = $partition }
    }
    $classBucket[$root] = $best
    $load[$best] += $classSize[$root]
}
$bucketOf = New-OrdinalMap
foreach ($key in $groupKeys) { $bucketOf[$key] = $classBucket[(Find-Root $key)] }

# 4. Prove every test is selected by exactly one partition.
$expected = @{}
foreach ($partition in 1..$Partitions) { $expected[$partition] = 0 }
foreach ($test in $tests) {
    $selectedBy = @($selectors[$test] | ForEach-Object { $bucketOf[$_] } | Sort-Object -Unique)
    if ($selectedBy.Count -ne 1) {
        throw "Partitioning error: $test is selected by partition(s) [$($selectedBy -join ', ')]"
    }
    $expected[$selectedBy[0]]++
}
$plannedTotal = ($expected.Values | Measure-Object -Sum).Sum
if ($plannedTotal -ne $tests.Count) { throw "Partitioning error: planned $plannedTotal of $($tests.Count) tests" }
Write-Host ("Partition plan for {0} {1}{2}: {3} tests in {4} groups -> {5}" -f $Package, $Target,
    $(if ($Ignored) { ' (ignored)' } else { '' }), $tests.Count, $groupKeys.Count,
    ((1..$Partitions | ForEach-Object { "p${_}=$($expected[$_])" }) -join ', '))
if ($ListOnly) { exit 0 }

# 5. Run each partition with its module filters and verify the reported totals.
$failed = @()
$executed = 0
foreach ($partition in 1..$Partitions) {
    if ($Only -and $partition -ne $Only) { continue }
    if ($expected[$partition] -eq 0) { Write-Host "Partition $partition/$Partitions is empty."; continue }
    $partitionFilters = @($groupKeys | Where-Object { $bucketOf[$_] -eq $partition } | ForEach-Object { $filters[$_] })
    $runArguments = $cargoArguments + @('--') + $partitionFilters
    if ($Ignored) { $runArguments += '--ignored' }
    Write-Host "::group::$Package $Target partition $partition/$Partitions ($($expected[$partition]) tests)"
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $run = Invoke-Cargo $runArguments
    $run.Lines | ForEach-Object { Write-Host $_ }
    Write-Host '::endgroup::'
    $result = @($run.Lines | Where-Object { $_ -match '^test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored;' })
    $reported = -1
    if ($result.Count -eq 1 -and $result[0] -match '^test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored;') {
        $reported = [int]$Matches[1] + [int]$Matches[2] + [int]$Matches[3]
    }
    Write-Host ("Partition {0}/{1}: exit {2}, {3} reported / {4} expected, {5:N1}s" -f $partition, $Partitions,
        $run.ExitCode, $reported, $expected[$partition], $timer.Elapsed.TotalSeconds)
    if ($reported -ne $expected[$partition]) {
        $failed += "partition $partition reported $reported tests, expected $($expected[$partition])"
    }
    elseif ($run.ExitCode -ne 0) { $failed += "partition $partition failed (exit $($run.ExitCode))" }
    if ($reported -gt 0) { $executed += $reported }
}
if ($failed.Count) { Write-Host ($failed -join [Environment]::NewLine); exit 1 }
if (-not $Only -and $executed -ne $tests.Count) { Write-Host "Executed $executed of $($tests.Count) tests"; exit 1 }
Write-Host "All $executed $(if ($Ignored) { 'ignored ' })tests of $Package $Target ran exactly once across $Partitions partition(s)."
exit 0
