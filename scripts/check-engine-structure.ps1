$ErrorActionPreference = "Stop"

# Structural guardrails for the engine runtime (src/engine, compiled by
# crates/deepdeck-engine-runtime).
#
# DecisionProvider dispatch: engine internals take `&mut dyn DecisionProvider`
# so the rules engine is compiled once instead of once per provider type and
# crate. Only the public facade below may stay generic, as a shim that forwards
# to its `<name>_dyn` twin. Any other `P: DecisionProvider` bound or
# `impl DecisionProvider` argument in a production engine file fails here.
# Test files (`*_tests.rs`, `tests.rs`, `tests/`) are not checked.

$repoRoot = Split-Path -Parent $PSScriptRoot
$engineRoot = Join-Path $repoRoot "src/engine"

$facade = @(
    "activate_canonical_ability",
    "activate_canonical_ability_with_decisions",
    "activate_canonical_mana_ability",
    "activate_canonical_mana_ability_with_decisions",
    "cast_canonical_spell",
    "execute_canonical_rule",
    "play_canonical_land",
    "resolve_canonical_spell",
    "resolve_canonical_top_stack",
    "run",
    "run_from_postcombat_main",
    "run_mulligans",
    "run_next_turn",
    "run_opening_hand_selection",
    "run_until_next_untap"
)
$facadePattern = '^\s*pub fn (' + ($facade -join '|') + ')<P: DecisionProvider>\($'
$blanketPattern = '^impl<T: DecisionProvider \+ \?Sized> DecisionProvider for &mut T \{$'
$boundPattern = '\b[A-Z][A-Za-z0-9_]*\s*:\s*(?:[A-Za-z_][A-Za-z0-9_]*::)*DecisionProvider\b'
$implArgPattern = '\bimpl\s+(?:[A-Za-z_][A-Za-z0-9_]*::)*DecisionProvider\b(?!\s+for\b)'

$errors = [Collections.Generic.List[string]]::new()
$facadeSeen = @{}
$files = Get-ChildItem -LiteralPath $engineRoot -Recurse -File -Filter "*.rs"
foreach ($file in $files) {
    $relative = $file.FullName.Substring($repoRoot.Length + 1).Replace('\', '/')
    if ($relative -match '(_tests\.rs|/tests\.rs)$' -or $relative -match '/tests/') { continue }
    $lines = [IO.File]::ReadAllLines($file.FullName)
    for ($index = 0; $index -lt $lines.Length; $index++) {
        $line = $lines[$index]
        if ($line -match '^\s*//') { continue }
        if ($line -match $facadePattern) {
            $facadeSeen[$Matches[1]] = $true
            continue
        }
        if ($line -match $blanketPattern) { continue }
        if ($line -match $boundPattern -or $line -match $implArgPattern) {
            $errors.Add("${relative}:$($index + 1): generic DecisionProvider outside the public facade; take ``&mut dyn DecisionProvider`` instead: $($line.Trim())")
        }
    }
}
foreach ($name in $facade) {
    if (-not $facadeSeen.ContainsKey($name)) {
        $errors.Add("facade method '$name' was not found as ``pub fn $name<P: DecisionProvider>(``; update scripts/check-engine-structure.ps1")
    }
}

if ($errors.Count -gt 0) {
    $errors | ForEach-Object { Write-Error $_ -ErrorAction Continue }
    throw "engine structure check failed with $($errors.Count) error(s)"
}
Write-Host "engine structure check passed: $($files.Count) engine files, $($facade.Count) generic DecisionProvider facade shims"
