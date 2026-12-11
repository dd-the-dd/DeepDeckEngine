<#
.SYNOPSIS
Runs every data-driven fixture gate that CI blocks on.

.DESCRIPTION
Builds each stable runner once through its wrapper (shared Cargo lane,
fingerprint metadata), then executes:
  - parser fixtures in NativeOnly mode (crates/deepdeck-parser-fixture-runner/fixtures);
  - parser fixtures and the Full-mode compatibility fixtures in Full mode;
  - contract fixtures (crates/deepdeck-contract-fixture-runner/fixtures);
  - runtime fixtures (crates/deepdeck-runtime-fixture-runner/fixtures,
    `known-gaps` directories excluded by the wrapper).
Known-gap parser rows (fixtures/coverage-targets) assert today's committed
diagnostic, so they pass now and fail as soon as the grammar lands: convert
the row to a success expectation then.

Every gate runs even when an earlier one fails; the script exits non-zero if
any gate failed.
#>
[CmdletBinding()]
param(
    [string] $TargetDirectory
)

$ErrorActionPreference = 'Stop'
$repoRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$parserFixtures = 'crates/deepdeck-parser-fixture-runner/fixtures'
$compatibilityFixtures = 'crates/deepdeck-parser-fixture-runner/compatibility-fixtures'
$commonArguments = @{}
if (-not [string]::IsNullOrWhiteSpace($TargetDirectory)) {
    $commonArguments['TargetDirectory'] = $TargetDirectory
}

$gates = @(
    [pscustomobject]@{
        name = 'parser fixtures (NativeOnly)'
        script = 'run-parser-fixture.ps1'
        arguments = @{ Build = $true; NativeOnly = $true; Fixture = @($parserFixtures) }
    },
    [pscustomobject]@{
        name = 'parser and compatibility fixtures (Full)'
        script = 'run-parser-fixture.ps1'
        arguments = @{ Fixture = @($parserFixtures, $compatibilityFixtures) }
    },
    [pscustomobject]@{
        name = 'contract fixtures'
        script = 'run-contract-fixture.ps1'
        arguments = @{ Build = $true; Fixture = @('crates/deepdeck-contract-fixture-runner/fixtures') }
    },
    [pscustomobject]@{
        name = 'runtime fixtures'
        script = 'run-runtime-fixture.ps1'
        arguments = @{ Build = $true; Fixture = @('crates/deepdeck-runtime-fixture-runner/fixtures') }
    }
)

$failed = @()
Push-Location -LiteralPath $repoRoot
try {
    foreach ($gate in $gates) {
        Write-Host "::group::$($gate.name)"
        $timer = [Diagnostics.Stopwatch]::StartNew()
        $arguments = $gate.arguments.Clone()
        foreach ($key in $commonArguments.Keys) { $arguments[$key] = $commonArguments[$key] }
        # The wrappers stream one JSON line per case; keep only failures and summaries.
        & (Join-Path $PSScriptRoot $gate.script) @arguments |
            Where-Object { $_ -notmatch '"status"\s*:\s*"passed"' -or $_ -match '"type"\s*:\s*"summary"' } |
            ForEach-Object { Write-Host $_ }
        $exitCode = $LASTEXITCODE
        $timer.Stop()
        Write-Host '::endgroup::'
        Write-Host ('{0}: exit={1} wall={2:N1}s' -f $gate.name, $exitCode, $timer.Elapsed.TotalSeconds)
        if ($exitCode -ne 0) { $failed += $gate.name }
    }
}
finally {
    Pop-Location
}

if ($failed.Count -ne 0) {
    Write-Error -ErrorAction Continue ("Fixture gates failed: " + ($failed -join ', '))
    exit 1
}
Write-Host 'All fixture gates passed.'
