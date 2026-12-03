$ErrorActionPreference = 'Stop'

# Fixture tests for the crate-local #[path], runtime manifest, engine-root
# validator and engine-root size/impl guards of check-engine-structure.ps1.
$checkerPath = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\check-engine-structure.ps1'))
$tokens = $null
$parseErrors = $null
$ast = [Management.Automation.Language.Parser]::ParseFile($checkerPath, [ref]$tokens, [ref]$parseErrors)
if ($parseErrors.Count) { throw "check-engine-structure.ps1 parse errors: $($parseErrors.Message -join '; ')" }
foreach ($name in @('Get-RepoRelativePath', 'Get-OwningPackage', 'Get-CrossCrateModulePaths', 'Get-ManifestDependencyViolations', 'Get-RootFreeValidators', 'Get-EngineRootViolations')) {
    $function = $ast.Find({
        param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq $name
    }, $true)
    if ($null -eq $function) { throw "Missing function $name." }
    Invoke-Expression $function.Extent.Text
}

function Write-Fixture([string]$RelativePath, [string]$Content) {
    $path = Join-Path $fixtureRoot $RelativePath
    [void][IO.Directory]::CreateDirectory((Split-Path -Parent $path))
    [IO.File]::WriteAllText($path, $Content)
}

$fixtureRoot = Join-Path ([IO.Path]::GetTempPath()) "deepdeck-structure-check-$PID-$([Guid]::NewGuid().ToString('N'))"
try {
    Write-Fixture 'Cargo.toml' '[package]'
    Write-Fixture 'src/lib.rs' "#[path = `"local/inner.rs`"]`nmod inner;`n"
    Write-Fixture 'src/local/inner.rs' ''
    Write-Fixture 'tests/root_test.rs' "#[path = `"../src/local/inner.rs`"]`nmod inner;`n"
    Write-Fixture 'crates/a/Cargo.toml' '[package]'
    Write-Fixture 'crates/a/src/lib.rs' "#[path = `"tests_a.rs`"]`nmod tests_a;`n"
    Write-Fixture 'crates/a/src/tests_a.rs' ''
    $clean = @(Get-CrossCrateModulePaths $fixtureRoot)
    if ($clean.Count -ne 0) { throw "Crate-local #[path] modules were rejected: $($clean.Edge -join ', ')" }

    Write-Fixture 'crates/b/Cargo.toml' '[package]'
    Write-Fixture 'crates/b/src/lib.rs' "pub mod ok;`n#[cfg(test)]`n#[path = `"../../../src/local/inner.rs`"]`nmod borrowed;`n"
    Write-Fixture 'src/main.rs' "#[path = `"../crates/a/src/tests_a.rs`"]`nmod sibling;`n"
    $violations = @(Get-CrossCrateModulePaths $fixtureRoot | Sort-Object Edge)
    $expected = @(
        'crates/b/src/lib.rs -> src/local/inner.rs',
        'src/main.rs -> crates/a/src/tests_a.rs'
    )
    if (($violations.Edge -join '|') -cne ($expected -join '|')) {
        throw "Unexpected cross-crate #[path] report: $($violations.Edge -join ', ')"
    }
    if ($violations[0].Location -ne 'crates/b/src/lib.rs:3') { throw "Wrong location: $($violations[0].Location)" }

    $forbidden = @('deepdeck-oracle', 'deepdeck-card-compiler')
    Write-Fixture 'runtime/Cargo.toml' "[package]`nname = `"runtime`"`n`n[dependencies]`nserde = `"1`"`n`n[dev-dependencies]`ndeepdeck-oracle = { path = `"../oracle`" }`n"
    $manifestClean = @(Get-ManifestDependencyViolations $fixtureRoot (Join-Path $fixtureRoot 'runtime/Cargo.toml') $forbidden)
    if ($manifestClean.Count -ne 0) { throw "A dev-dependency on the parser was rejected: $($manifestClean -join '; ')" }
    Write-Fixture 'runtime/Cargo.toml' "[package]`nname = `"runtime`"`n`n[features]`ndefault = []`n`n[dependencies]`ndeepdeck-card-compiler = { path = `"../compiler`" }`n"
    $manifestViolations = @(Get-ManifestDependencyViolations $fixtureRoot (Join-Path $fixtureRoot 'runtime/Cargo.toml') $forbidden)
    if ($manifestViolations.Count -ne 2 -or
        $manifestViolations[0] -notmatch '^runtime/Cargo\.toml:4: \[features\]' -or
        $manifestViolations[1] -notmatch '^runtime/Cargo\.toml:8: the runtime depends on deepdeck-card-compiler') {
        throw "Unexpected runtime manifest report: $($manifestViolations -join '; ')"
    }

    Write-Fixture 'engine/mod.rs' "use support::*;`nfn helper() {}`nimpl GameEngine {`n    fn effect_supported(&self) -> bool { true }`n}`nfn cost_supported(cost: &Value) -> bool { true }`npub(in crate::engine) fn rule_supported(rule: &Value) -> bool { true }`n// fn comment_supported() {}`n"
    $validators = @(Get-RootFreeValidators $fixtureRoot (Join-Path $fixtureRoot 'engine/mod.rs'))
    if (($validators.Name -join '|') -cne 'cost_supported|rule_supported') {
        throw "Unexpected engine-root validator report: $($validators.Name -join ', ')"
    }
    if ($validators[0].Location -ne 'engine/mod.rs:6') { throw "Wrong validator location: $($validators[0].Location)" }

    Write-Fixture 'engine/clean.rs' "mod domain;`npub use domain::GameEngine;`n// impl GameEngine lives in domain.rs`n"
    $clean = @(Get-EngineRootViolations $fixtureRoot (Join-Path $fixtureRoot 'engine/clean.rs') 3)
    if ($clean.Count -ne 0) { throw "A clean engine root was rejected: $($clean -join '; ')" }
    $rootViolations = @(Get-EngineRootViolations $fixtureRoot (Join-Path $fixtureRoot 'engine/mod.rs') 3)
    if ($rootViolations.Count -ne 2 -or
        $rootViolations[0] -notmatch '^engine/mod\.rs: 8 lines exceed the 3-line' -or
        $rootViolations[1] -notmatch '^engine/mod\.rs:3: impl GameEngine') {
        throw "Unexpected engine-root report: $($rootViolations -join '; ')"
    }
}
finally {
    if (Test-Path -LiteralPath $fixtureRoot) { Remove-Item -LiteralPath $fixtureRoot -Recurse -Force }
}
Write-Host 'Engine structure #[path], runtime manifest, validator and engine-root guard harness passed.'
