$ErrorActionPreference = 'Stop'

$checkerPath = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\check-unit-test-partitions.ps1'))
$tokens = $null
$parseErrors = $null
$ast = [Management.Automation.Language.Parser]::ParseFile(
    $checkerPath,
    [ref]$tokens,
    [ref]$parseErrors
)
if ($parseErrors.Count) {
    throw "check-unit-test-partitions.ps1 parse errors: $($parseErrors.Message -join '; ')"
}

function Get-FunctionText([string]$Name) {
    $function = $ast.Find({
        param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
            $node.Name -eq $Name
    }, $true)
    if ($null -eq $function) { throw "Missing function $Name." }
    return $function.Extent.Text
}

foreach ($name in @(
    'Get-RelativePath',
    'Test-IsDedicatedEngineTest',
    'Get-AttributeContext',
    'Get-LegacyPartitionReferences',
    'Get-EngineDedicatedTestInventory',
    'Get-IntegrationHarnessInventory'
)) {
    Invoke-Expression (Get-FunctionText $name)
}

function Write-Fixture([string]$RelativePath,[string]$Content) {
    $path = Join-Path $fixtureRoot $RelativePath
    [void][IO.Directory]::CreateDirectory((Split-Path -Parent $path))
    [IO.File]::WriteAllText($path, $Content)
}

function Assert-Fails([scriptblock]$Action,[string]$Pattern,[string]$Label) {
    try {
        [void](& $Action)
    }
    catch {
        if ($_.Exception.Message -match $Pattern) { return }
        throw "$Label failed for the wrong reason: $($_.Exception.Message)"
    }
    throw "$Label unexpectedly passed."
}

$fixtureRoot = Join-Path ([IO.Path]::GetTempPath()) `
    "deepdeck-partition-check-$PID-$([Guid]::NewGuid().ToString('N'))"
try {
    Write-Fixture 'crates/deepdeck-engine-runtime/src/engine/mod.rs' @'
#[cfg(test)]
#[path = "tests.rs"]
mod tests;
'@
    Write-Fixture 'crates/deepdeck-engine-runtime/src/engine/tests.rs' @'
#[path = "tests/good.rs"]
mod good;
'@
    Write-Fixture 'crates/deepdeck-engine-runtime/src/engine/tests/good.rs' @'
#[test]
fn good_test() {}
'@
    Write-Fixture 'crates/deepdeck-engine-runtime/src/engine/tests/orphan.rs' @'
#[test]
fn orphan_test() {}
'@
    Assert-Fails { Get-EngineDedicatedTestInventory $fixtureRoot } `
        'Orphan engine test files' 'Orphan dedicated module'

    Write-Fixture 'crates/deepdeck-engine-runtime/src/engine/tests.rs' @'
#[path = "tests/good.rs"]
mod good;
#[path = "tests/orphan.rs"]
mod orphan;
'@
    $inventory = Get-EngineDedicatedTestInventory $fixtureRoot
    if ($inventory.Files.Count -ne 3 -or $inventory.Count -ne 2) {
        throw 'Valid recursive fixture produced incorrect files or test count.'
    }
    if (@(Get-LegacyPartitionReferences $fixtureRoot).Count -ne 0) {
        throw 'Clean fixture reported a legacy partition cfg.'
    }

    Write-Fixture 'crates/deepdeck-engine-runtime/src/engine/tests/orphan.rs' @'
#[cfg(any(not(feature = "ci-test-partition"), feature = "ci-unit-tests-4"))]
#[test]
fn orphan_test() {}
'@
    if (@(Get-LegacyPartitionReferences $fixtureRoot).Count -ne 1) {
        throw 'A merged legacy ci-unit-tests cfg must be rejected.'
    }

    Write-Fixture 'crates/deepdeck-engine-runtime/src/engine/tests.rs' @'
#[path = "tests/good.rs"]
mod good;
#[path = "tests/orphan.rs"]
mod orphan;
#[path = "tests/does_not_exist.rs"]
mod missing_file;
'@
    Assert-Fails { Get-EngineDedicatedTestInventory $fixtureRoot } `
        'declared test module is missing' 'Missing declared module'

    Write-Fixture 'Cargo.toml' @'
[package]
name = "fixture"
autotests = false

[[test]]
name = "integration"
path = "tests/integration.rs"

[[test]]
name = "isolated"
path = "tests/isolated.rs"
'@
    Write-Fixture 'tests/integration.rs' @'
mod alpha;
'@
    Write-Fixture 'tests/alpha.rs' "#[test]`nfn alpha() {}`n"
    Write-Fixture 'tests/isolated.rs' "#[test]`nfn isolated() {}`n"
    $harness = Get-IntegrationHarnessInventory $fixtureRoot
    if ($harness.Harnesses -ne 2 -or $harness.Modules -ne 1) {
        throw 'Valid harness fixture produced incorrect counts.'
    }
    Write-Fixture 'tests/beta.rs' "#[test]`nfn beta() {}`n"
    Assert-Fails { Get-IntegrationHarnessInventory $fixtureRoot } `
        'not registered in any \[\[test\]\] harness' 'Unregistered integration file'
    Write-Fixture 'tests/integration.rs' "mod alpha;`nmod beta;`nmod gamma;`n"
    Assert-Fails { Get-IntegrationHarnessInventory $fixtureRoot } `
        'module file tests/gamma.rs is missing' 'Missing harness module'
    Write-Fixture 'tests/integration.rs' "mod alpha;`nmod beta;`n"
    Write-Fixture 'tests/isolated.rs' "mod alpha;`n"
    Assert-Fails { Get-IntegrationHarnessInventory $fixtureRoot } `
        'registered by both' 'Doubly registered integration file'
    Write-Fixture 'Cargo.toml' @'
[package]
name = "fixture"
'@
    Assert-Fails { Get-IntegrationHarnessInventory $fixtureRoot } `
        'without `autotests = false`' 'Per-file integration binaries'
}
finally {
    if (Test-Path -LiteralPath $fixtureRoot) {
        Remove-Item -LiteralPath $fixtureRoot -Recurse -Force
    }
}

Write-Host 'Unit-test inventory harness passed.'
