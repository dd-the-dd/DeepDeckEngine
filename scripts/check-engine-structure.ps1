$ErrorActionPreference = "Stop"

# Structural guardrails for the engine runtime
# (crates/deepdeck-engine-runtime/src/engine) and the workspace layout.
#
# Crate-local sources: every `#[path = "..."]` module attribute must point
# inside the package that declares it, so each source file is compiled by the
# one crate that owns it.
#
# One engine configuration: the runtime package declares no Cargo features
# and does not depend on the Oracle parser, the card compiler or the card
# catalog. Card definitions it does not find in the game state come from a
# `CardDefinitionSource` (deepdeck-engine-state); its unit tests may use the
# compiler as a dev-dependency.
#
# DecisionProvider dispatch: engine internals take `&mut dyn DecisionProvider`
# so the rules engine is compiled once instead of once per provider type and
# crate. Only the public facade below may stay generic, as a shim that forwards
# to its `<name>_dyn` twin. Any other `P: DecisionProvider` bound or
# `impl DecisionProvider` argument in a production engine file fails here.
# Test files (`*_tests.rs`, `tests.rs`, `tests/`) are not checked.
#
# Executable-IR validators: free `fn *_supported` items belong in
# engine/support/ (or the domain module that owns them), not in engine/mod.rs,
# so validator batches stop colliding in the engine root.
#
# Engine root: engine/mod.rs only declares modules, imports and re-exports
# (at most 400 lines). `GameEngine` methods live in split
# `impl GameEngine` blocks of the domain modules, never in engine/mod.rs.

function Get-RepoRelativePath([string]$Root, [string]$Path) {
    return [IO.Path]::GetFullPath($Path).Substring([IO.Path]::GetFullPath($Root).TrimEnd('\', '/').Length).TrimStart('\', '/').Replace('\', '/')
}

# The package that owns a path: its nearest ancestor directory with a
# Cargo.toml, stopping at the repository root.
function Get-OwningPackage([string]$Root, [string]$Path) {
    $rootFull = [IO.Path]::GetFullPath($Root).TrimEnd('\', '/')
    $directory = [IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($Path))
    while ($directory -and $directory.Length -ge $rootFull.Length) {
        if (Test-Path -LiteralPath (Join-Path $directory 'Cargo.toml') -PathType Leaf) { return $directory }
        $directory = [IO.Path]::GetDirectoryName($directory)
    }
    return $null
}

# Every `#[path = "..."]` in a workspace source whose target is owned by
# another package (or lies outside the repository).
function Get-CrossCrateModulePaths([string]$Root) {
    $sourceRoots = @('src', 'tests', 'examples', 'benches') | ForEach-Object { Join-Path $Root $_ }
    $cratesRoot = Join-Path $Root 'crates'
    if (Test-Path -LiteralPath $cratesRoot -PathType Container) {
        foreach ($crate in Get-ChildItem -LiteralPath $cratesRoot -Directory) {
            $sourceRoots += @('src', 'tests', 'examples', 'benches') | ForEach-Object { Join-Path $crate.FullName $_ }
        }
    }
    $pathAttribute = [regex]'#\[\s*path\s*=\s*"([^"]+)"\s*\]'
    foreach ($sourceRoot in $sourceRoots) {
        if (-not (Test-Path -LiteralPath $sourceRoot -PathType Container)) { continue }
        foreach ($file in Get-ChildItem -LiteralPath $sourceRoot -Recurse -File -Filter '*.rs') {
            $owner = Get-OwningPackage $Root $file.FullName
            $lines = [IO.File]::ReadAllLines($file.FullName)
            for ($index = 0; $index -lt $lines.Length; $index++) {
                foreach ($match in $pathAttribute.Matches($lines[$index])) {
                    $target = [IO.Path]::GetFullPath((Join-Path $file.DirectoryName $match.Groups[1].Value))
                    if ((Get-OwningPackage $Root $target) -eq $owner) { continue }
                    $from = Get-RepoRelativePath $Root $file.FullName
                    $to = if ($target.StartsWith([IO.Path]::GetFullPath($Root).TrimEnd('\', '/'))) { Get-RepoRelativePath $Root $target } else { $target }
                    [pscustomobject]@{ Location = "${from}:$($index + 1)"; Edge = "$from -> $to" }
                }
            }
        }
    }
}

# Features of a package manifest, and normal dependencies on forbidden packages.
function Get-ManifestDependencyViolations([string]$Root, [string]$ManifestPath, [string[]]$ForbiddenDependencies) {
    $relative = Get-RepoRelativePath $Root $ManifestPath
    $section = ''
    $lines = [IO.File]::ReadAllLines($ManifestPath)
    for ($index = 0; $index -lt $lines.Length; $index++) {
        $line = $lines[$index].Trim()
        if ($line -match '^\[([^\]]+)\]$') {
            $section = $Matches[1]
            if ($section -eq 'features') {
                "${relative}:$($index + 1): [features] in the runtime package; the engine compiles in one configuration"
            }
            continue
        }
        if ($section -eq 'dependencies' -and $line -match '^([A-Za-z0-9_-]+)\s*=' -and $ForbiddenDependencies -contains $Matches[1]) {
            "${relative}:$($index + 1): the runtime depends on $($Matches[1]); obtain card definitions through a CardDefinitionSource"
        }
    }
}

# Free `fn *_supported` validators declared at the top level of a module file.
function Get-RootFreeValidators([string]$Root, [string]$Path) {
    $validator = [regex]'^(?:pub(?:\([^)]*\))?\s+)?fn\s+([a-z0-9_]+_supported)\b'
    $lines = [IO.File]::ReadAllLines($Path)
    for ($index = 0; $index -lt $lines.Length; $index++) {
        $match = $validator.Match($lines[$index])
        if ($match.Success) {
            [pscustomobject]@{ Location = "$(Get-RepoRelativePath $Root $Path):$($index + 1)"; Name = $match.Groups[1].Value }
        }
    }
}

# engine/mod.rs above the line limit, and every `impl GameEngine` block in it.
function Get-EngineRootViolations([string]$Root, [string]$Path, [int]$LineLimit) {
    $lines = [IO.File]::ReadAllLines($Path)
    $relative = Get-RepoRelativePath $Root $Path
    if ($lines.Length -gt $LineLimit) {
        "${relative}: $($lines.Length) lines exceed the $LineLimit-line engine-root limit; move code into a domain module"
    }
    for ($index = 0; $index -lt $lines.Length; $index++) {
        if ($lines[$index] -match '^\s*impl(?:<[^>]*>)?\s+GameEngine\b') {
            "${relative}:$($index + 1): impl GameEngine in engine/mod.rs; put the methods in a split impl block of their domain module"
        }
    }
}

$engineRootLineLimit = 400
$repoRoot = Split-Path -Parent $PSScriptRoot
$engineRoot = Join-Path $repoRoot "crates/deepdeck-engine-runtime/src/engine"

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

foreach ($violation in Get-CrossCrateModulePaths $repoRoot) {
    $errors.Add("$($violation.Location): #[path] points outside its crate ($($violation.Edge)); move the source into the crate that compiles it")
}

$runtimeManifest = Join-Path $repoRoot "crates/deepdeck-engine-runtime/Cargo.toml"
foreach ($violation in Get-ManifestDependencyViolations $repoRoot $runtimeManifest @('deepdeck-oracle', 'deepdeck-card-compiler', 'deepdeck-card-catalog')) {
    $errors.Add($violation)
}

foreach ($validator in Get-RootFreeValidators $repoRoot (Join-Path $engineRoot 'mod.rs')) {
    $errors.Add("$($validator.Location): free validator '$($validator.Name)' in engine/mod.rs; put it in engine/support/ or the domain module that owns it")
}

foreach ($violation in Get-EngineRootViolations $repoRoot (Join-Path $engineRoot 'mod.rs') $engineRootLineLimit) {
    $errors.Add($violation)
}

if ($errors.Count -gt 0) {
    $errors | ForEach-Object { Write-Error $_ -ErrorAction Continue }
    throw "engine structure check failed with $($errors.Count) error(s)"
}
Write-Host "engine structure check passed: $($files.Count) engine files, $($facade.Count) generic DecisionProvider facade shims"
