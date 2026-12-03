$ErrorActionPreference = 'Stop'

# Fixture test for the crate-local #[path] guard of check-engine-structure.ps1.
$checkerPath = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\check-engine-structure.ps1'))
$tokens = $null
$parseErrors = $null
$ast = [Management.Automation.Language.Parser]::ParseFile($checkerPath, [ref]$tokens, [ref]$parseErrors)
if ($parseErrors.Count) { throw "check-engine-structure.ps1 parse errors: $($parseErrors.Message -join '; ')" }
foreach ($name in @('Get-RepoRelativePath', 'Get-OwningPackage', 'Get-CrossCrateModulePaths')) {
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
}
finally {
    if (Test-Path -LiteralPath $fixtureRoot) { Remove-Item -LiteralPath $fixtureRoot -Recurse -Force }
}
Write-Host 'Engine structure #[path] guard harness passed.'
