#requires -Version 5.1
<#
.SYNOPSIS
Rebases the current branch across the source move, which put the engine, the
Oracle parser, the card catalog and the card model into their crates.

.DESCRIPTION
The move commit only renames files (100% similarity), so Git carries the
branch's edits of existing files to their new paths.

Steps:
1. `git -c merge.directoryRenames=true -c diff.renameLimit=0 -c merge.renameLimit=0 rebase --merge <Upstream>`.
2. Files the branch added at a pre-move path (Git's directory rename detection
   does not follow `src/engine/` -> `crates/deepdeck-engine-runtime/src/engine/`
   because `src/` itself keeps other files) are moved with `git mv` to the path
   given by `docs/architecture/source-move-rename-map.tsv`. The moves are left
   staged for you to review and commit (skip with -NoMove).
3. Leftover scan: `#[path]` attributes into the old `src/` tree and old paths in
   Rust, PowerShell, Python, TOML or workflow files, each with its new path.
4. `cargo check --all-targets` (skip with -SkipCheck).

If the rebase stops on a conflict, resolve it, continue with
  git -c merge.directoryRenames=true -c diff.renameLimit=0 -c merge.renameLimit=0 rebase --continue
and rerun this script with -SkipRebase.

.EXAMPLE
git fetch origin; ./scripts/rebase-across-source-move.ps1
#>
param(
    [string]$Upstream = 'origin/main',
    [switch]$SkipRebase,
    [switch]$NoMove,
    [switch]$SkipCheck
)

$ErrorActionPreference = 'Stop'
$repoRoot = (& git rev-parse --show-toplevel).Trim()
if ($LASTEXITCODE -ne 0) { throw 'Not inside a Git work tree.' }
Set-Location -LiteralPath $repoRoot

$renameGitConfig = @('-c', 'merge.directoryRenames=true', '-c', 'diff.renameLimit=0', '-c', 'merge.renameLimit=0')

if (-not $SkipRebase) {
    $dirty = & git status --porcelain --untracked-files=no
    if ($dirty) { throw "Commit or stash tracked changes before rebasing:`n$($dirty -join "`n")" }
    & git @renameGitConfig rebase --merge $Upstream
    if ($LASTEXITCODE -ne 0) {
        Write-Host ''
        Write-Host 'The rebase stopped on a conflict. Resolve it, then run:'
        Write-Host '  git -c merge.directoryRenames=true -c diff.renameLimit=0 -c merge.renameLimit=0 rebase --continue'
        Write-Host 'and rerun this script with -SkipRebase.'
        exit 1
    }
}

# Old file paths and directory prefixes, with their new locations.
$mapPath = Join-Path $repoRoot 'docs/architecture/source-move-rename-map.tsv'
$fileMap = @{}
$prefixes = @()
foreach ($line in [IO.File]::ReadAllLines($mapPath) | Select-Object -Skip 1) {
    $kind, $old, $new = $line -split "`t"
    if ($kind -eq 'file') { $fileMap[$old] = $new }
    elseif ($kind -eq 'prefix') { $prefixes += [pscustomobject]@{ Old = $old; New = $new } }
    elseif ($kind -eq 'deleted') { $fileMap[$old] = $null }
}
function Get-NewPath([string]$Old) {
    if ($fileMap.ContainsKey($Old)) { return $fileMap[$Old] }
    foreach ($prefix in $prefixes) {
        if ($Old.StartsWith($prefix.Old, [StringComparison]::Ordinal)) { return $prefix.New + $Old.Substring($prefix.Old.Length) }
    }
    return $null
}

$leftovers = [Collections.Generic.List[string]]::new()

# Tracked files still at a pre-move path.
$oldPaths = @($prefixes | ForEach-Object { $_.Old.TrimEnd('/') })
$oldPaths += @($fileMap.Keys | Where-Object { $old = $_; -not ($prefixes | Where-Object { $old.StartsWith($_.Old, [StringComparison]::Ordinal) }) })
foreach ($path in & git ls-files -- $oldPaths) {
    $new = Get-NewPath $path
    if (-not $new) {
        $leftovers.Add("${path}: the move deleted this file; port its changes to the crate module root")
    } elseif ($NoMove) {
        $leftovers.Add("${path}: still at its pre-move path; move it to $new")
    } elseif (& git ls-files -- $new) {
        $leftovers.Add("${path}: both it and $new exist; merge them by hand")
    } else {
        [void][IO.Directory]::CreateDirectory((Split-Path -Parent (Join-Path $repoRoot $new)))
        & git mv -- $path $new
        if ($LASTEXITCODE -ne 0) { throw "git mv $path $new failed" }
        Write-Host "moved (staged): $path -> $new"
    }
}

# #[path] attributes into the old src tree, and old paths in code.
$oldPathPattern = '(?<![\w./-])src/(engine|oracle)(/|\b)|(?<![\w./-])src/(oracle|model|model_runtime|card_catalog|game_rules)\.rs\b'
# The ability-catalog provenance locators (and their validator test) keep the
# path each proof was certified with: they are data, not build inputs.
$historical = @('scripts/rebase-across-source-move.ps1', 'scripts/sync-official-ability-words.ps1',
    'scripts/tests/validate-ability-catalog.Tests.ps1')
foreach ($relative in & git ls-files -- '*.rs' '*.ps1' '*.py' '*.toml' '*.yml') {
    if ($historical -contains $relative) { continue }
    $full = Join-Path $repoRoot $relative
    if (-not (Test-Path -LiteralPath $full -PathType Leaf)) { continue }
    $lines = [IO.File]::ReadAllLines($full)
    for ($index = 0; $index -lt $lines.Length; $index++) {
        $line = $lines[$index]
        if ($line -cmatch '#\[\s*path\s*=\s*"[^"]*\.\./src/(engine|oracle|model|model_runtime|card_catalog|game_rules)') {
            $leftovers.Add("${relative}:$($index + 1): #[path] into the pre-move src tree: $($line.Trim())")
        } elseif ($line -cmatch $oldPathPattern) {
            $leftovers.Add("${relative}:$($index + 1): pre-move path: $($line.Trim())")
        }
    }
}

if ($leftovers.Count) {
    Write-Host "Leftovers after the source move ($($leftovers.Count)); see docs/architecture/source-move-rename-map.tsv:"
    $leftovers | ForEach-Object { Write-Host "  $_" }
} else {
    Write-Host 'No pre-move paths left.'
}

$checkFailed = $false
if (-not $SkipCheck) {
    & cargo check --all-targets
    $checkFailed = $LASTEXITCODE -ne 0
}
if ($leftovers.Count -or $checkFailed) { exit 1 }
