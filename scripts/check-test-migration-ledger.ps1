$ErrorActionPreference = "Stop"

# Verifies docs/test-migration-ledger.md, the no-loss record of Rust tests
# replaced by data fixtures:
#   * every replacement reference `path/to/fixture.json#id` (or `file.rs::test`) names an existing
#     fixture file and, inside it, a case id (parser fixtures with `cases`) or
#     the fixture id (single-fixture contract/runtime files);
#   * every removed test appears once;
#   * no Rust source carries an `ignore` attribute: quarantined coverage
#     targets live as known-gap fixture rows, not as ignored Rust tests.

$repoRoot = Split-Path -Parent $PSScriptRoot
$ledgerPath = Join-Path $repoRoot "docs/test-migration-ledger.md"
if (-not (Test-Path -LiteralPath $ledgerPath)) { throw "missing docs/test-migration-ledger.md" }

$errors = [Collections.Generic.List[string]]::new()
$fixtureCache = @{}
function Get-FixtureIds([string]$RelativePath) {
    if ($fixtureCache.ContainsKey($RelativePath)) { return $fixtureCache[$RelativePath] }
    $path = Join-Path $repoRoot $RelativePath
    $ids = $null
    if (Test-Path -LiteralPath $path -PathType Leaf) {
        $json = [IO.File]::ReadAllText($path) | ConvertFrom-Json
        $ids = @{}
        if ($null -ne $json.cases) {
            foreach ($case in $json.cases) { $ids[[string]$case.id] = $true }
        } else {
            $ids[[string]$json.id] = $true
        }
    }
    $fixtureCache[$RelativePath] = $ids
    return $ids
}

$removed = @{}
$references = 0
$rows = 0
foreach ($line in [IO.File]::ReadAllLines($ledgerPath)) {
    if ($line -notmatch '^\|\s*`([^`]+::[A-Za-z_][A-Za-z0-9_]*)`\s*\|(.*)$') { continue }
    $rows++
    $test = $Matches[1]
    $rest = $Matches[2]
    if ($removed.ContainsKey($test)) { $errors.Add("ledger lists $test twice") }
    $removed[$test] = $true
    $found = [regex]::Matches($rest, '`([^`#]+\.json)#([^`]+)`')
    $rustReferences = [regex]::Matches($rest, '`([^`]+\.rs)::([A-Za-z_][A-Za-z0-9_]*)`')
    if ($found.Count -eq 0 -and $rustReferences.Count -eq 0) { $errors.Add("${test}: no replacement reference") }
    foreach ($match in $rustReferences) {
        $references++
        $path = Join-Path $repoRoot $match.Groups[1].Value
        $name = $match.Groups[2].Value
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { $errors.Add("${test}: Rust file $($match.Groups[1].Value) does not exist"); continue }
        if (-not [regex]::IsMatch([IO.File]::ReadAllText($path), "#\[test\]\s*(?:#\[[^\]]*\]\s*)*fn\s+$name\s*\(")) {
            $errors.Add("${test}: $($match.Groups[1].Value) has no test fn $name")
        }
    }
    foreach ($match in $found) {
        $references++
        $file = $match.Groups[1].Value
        $id = $match.Groups[2].Value
        $ids = Get-FixtureIds $file
        if ($null -eq $ids) { $errors.Add("${test}: fixture file $file does not exist"); continue }
        if (-not $ids.ContainsKey($id)) { $errors.Add("${test}: $file has no case or fixture id '$id'") }
    }
}
if ($rows -eq 0) { $errors.Add("docs/test-migration-ledger.md has no ledger rows") }

$ignorePattern = [regex]'(?m)(#\[ignore\b|\bignore\s*=\s*")'
foreach ($root in @("src", "crates", "tests")) {
    $directory = Join-Path $repoRoot $root
    if (-not (Test-Path -LiteralPath $directory)) { continue }
    foreach ($file in Get-ChildItem -LiteralPath $directory -Recurse -File -Filter "*.rs") {
        if ($ignorePattern.IsMatch([IO.File]::ReadAllText($file.FullName))) {
            $relative = $file.FullName.Substring($repoRoot.Length).TrimStart([char[]]@('\', '/')).Replace('\', '/')
            $errors.Add("${relative}: ignored Rust test; record a known-gap fixture row instead (docs/test-migration-ledger.md)")
        }
    }
}

if ($errors.Count -ne 0) { throw ($errors -join [Environment]::NewLine) }
Write-Host "Test migration ledger verified: $rows removed tests, $references fixture references, no ignored Rust tests."
