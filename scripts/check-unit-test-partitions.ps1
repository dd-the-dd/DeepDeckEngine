$ErrorActionPreference = "Stop"

# Static half of the test-partition guarantee. CI no longer compiles the unit
# tests once per `ci-unit-tests-N` Cargo feature: each library test binary is
# built once and `scripts/run-test-partitions.ps1` splits it at run time,
# proving from `--list` that every compiled test runs exactly once. This script
# proves that every test source is compiled into some binary:
#   * no legacy partition feature/cfg remains (it would silently drop tests);
#   * every dedicated engine test file is reachable from crates/deepdeck-engine-runtime/src/engine/mod.rs;
#   * every integration-test file is registered in exactly one harness of a
#     package that sets `autotests = false`;
#   * the unit-test total matches the reviewed count (update it with the tests).

$repoRoot = Split-Path -Parent $PSScriptRoot
$expectedUnitTestCount = 2954
$expectedDedicatedEngineTestFileCount = 484
$expectedDedicatedEngineTestFileCount = 484

function Get-RelativePath([string]$Root,[string]$Path){return [IO.Path]::GetFullPath($Path).Substring([IO.Path]::GetFullPath($Root).Length).TrimStart([char[]]@('\','/')).Replace('\','/')}
function Test-IsDedicatedEngineTest([string]$RelativePath){return $RelativePath.StartsWith('crates/deepdeck-engine-runtime/src/engine/tests/') -or [IO.Path]::GetFileName($RelativePath) -match '(^tests|_tests)\.rs$'}
function Get-AttributeContext([string[]]$Lines,[int]$LineIndex){$attributes=@();$cursor=$LineIndex-1;$limit=[Math]::Max(0,$LineIndex-30);while($cursor-ge$limit){$trimmed=$Lines[$cursor].Trim();if($trimmed.StartsWith('#[')){$attributes=@($Lines[$cursor])+$attributes;$cursor--;continue};if($trimmed.EndsWith(']')){$block=@();while($cursor-ge$limit-and-not$Lines[$cursor].Trim().StartsWith('#[')){$block=@($Lines[$cursor])+$block;$cursor--};if($cursor-lt$limit){break};$block=@($Lines[$cursor])+$block;$attributes=$block+$attributes;$cursor--;continue};break};return($attributes-join"`n")}

function Get-LegacyPartitionReferences([string]$Root){
    $pattern=[regex]'ci-unit-tests-\d|ci-test-partition'
    $files=@()
    foreach($directory in @('src','crates','tests')){
        $path=Join-Path $Root $directory
        if(Test-Path -LiteralPath $path){$files+=@(Get-ChildItem -LiteralPath $path -Recurse -File|Where-Object{$_.Extension-in@('.rs','.toml')})}
    }
    $rootManifest=Join-Path $Root 'Cargo.toml'
    if(Test-Path -LiteralPath $rootManifest){$files+=Get-Item -LiteralPath $rootManifest}
    $found=@()
    foreach($file in $files){
        $lines=[IO.File]::ReadAllLines($file.FullName)
        for($index=0;$index-lt$lines.Length;$index++){if($pattern.IsMatch($lines[$index])){$found+="$(Get-RelativePath $Root $file.FullName):$($index+1)"}}
    }
    return $found
}

function Get-EngineDedicatedTestInventory([string]$Root){
    $engineRoot=Join-Path $Root 'crates/deepdeck-engine-runtime/src/engine'
    $files=@(Get-ChildItem -LiteralPath $engineRoot -Recurse -File -Filter '*.rs')
    $candidates=@($files|ForEach-Object{Get-RelativePath $Root $_.FullName}|Where-Object{Test-IsDedicatedEngineTest $_}|Sort-Object -Unique)
    $edges=@()
    foreach($file in $files){
        $relative=Get-RelativePath $Root $file.FullName;$lines=[IO.File]::ReadAllLines($file.FullName)
        for($lineIndex=0;$lineIndex-lt$lines.Length;$lineIndex++){
            if($lines[$lineIndex]-notmatch'^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;'){continue}
            $module=$Matches[1];$attributes=Get-AttributeContext $lines $lineIndex;$pathMatch=[regex]::Match($attributes,'path\s*=\s*"([^"]+)"')
            if($pathMatch.Success){$target=[IO.Path]::GetFullPath((Join-Path $file.DirectoryName $pathMatch.Groups[1].Value))}
            else{$base=if($file.Name-eq'mod.rs'){$file.DirectoryName}else{Join-Path $file.DirectoryName $file.BaseName};$flat=Join-Path $base "$module.rs";$nested=Join-Path $base "$module/mod.rs";$target=if(Test-Path -LiteralPath $flat){$flat}elseif(Test-Path -LiteralPath $nested){$nested}else{$flat}}
            $targetRelative=Get-RelativePath $Root $target;$parentDedicated=Test-IsDedicatedEngineTest $relative;$targetDedicated=Test-IsDedicatedEngineTest $targetRelative
            if(-not(Test-Path -LiteralPath $target -PathType Leaf)){
                if($parentDedicated-or$targetDedicated){throw "${relative}:$($lineIndex+1): declared test module is missing: $targetRelative"}
                continue
            }
            $edges+=[pscustomobject]@{Parent=$relative;Child=$targetRelative}
        }
    }
    # Only production modules reachable from engine/mod.rs can make their
    # dedicated tests part of a compiled harness. This keeps abandoned or
    # staged source files visible to ordinary source review without forcing the
    # test guard to wire them into production merely to satisfy inventory.
    $reachableProduction=@{'crates/deepdeck-engine-runtime/src/engine/mod.rs'=$true}
    do{
        $changed=$false
        foreach($edge in $edges|Where-Object{$reachableProduction.ContainsKey($_.Parent)-and-not(Test-IsDedicatedEngineTest $_.Child)}){
            if(-not$reachableProduction.ContainsKey($edge.Child)){$reachableProduction[$edge.Child]=$true;$changed=$true}
        }
    }while($changed)
    $included=@{}
    foreach($edge in $edges|Where-Object{$reachableProduction.ContainsKey($_.Parent)-and(Test-IsDedicatedEngineTest $_.Child)}){$included[$edge.Child]=$true}
    do{
        $changed=$false
        foreach($edge in $edges|Where-Object{$included.ContainsKey($_.Parent)-and(Test-IsDedicatedEngineTest $_.Child)}){
            if(-not$included.ContainsKey($edge.Child)){$included[$edge.Child]=$true;$changed=$true}
        }
    }while($changed)
    $relevantCandidates=@($candidates|Where-Object{
        if($included.ContainsKey($_)){return $true}
        if($_.StartsWith('crates/deepdeck-engine-runtime/src/engine/tests/')-and$included.ContainsKey('crates/deepdeck-engine-runtime/src/engine/tests.rs')){return $true}
        $fileName=[IO.Path]::GetFileName($_)
        if($fileName-match'^(.*)_tests\.rs$'){
            $companion=(Join-Path ([IO.Path]::GetDirectoryName($_)) "$($Matches[1]).rs").Replace('\','/')
            return $reachableProduction.ContainsKey($companion)
        }
        return $false
    })
    $orphans=@($relevantCandidates|Where-Object{-not$included.ContainsKey($_)})
    if($orphans.Count){throw "Orphan engine test files are not included by any test module: $($orphans -join ', ')"}
    $count=0
    foreach($relative in $included.Keys){$lines=[IO.File]::ReadAllLines((Join-Path $Root $relative));foreach($line in $lines){if($line.Trim()-eq'#[test]'){$count++}}}
    return [pscustomobject]@{Count=$count;Files=@($included.Keys|Sort-Object)}
}

# Every tests/*.rs of a package with `autotests = false` must be a [[test]]
# root or a `mod` of exactly one harness root; every declared module must exist.
function Get-IntegrationHarnessInventory([string]$Root){
    $manifests=@(Join-Path $Root 'Cargo.toml')
    $cratesRoot=Join-Path $Root 'crates'
    if(Test-Path -LiteralPath $cratesRoot){$manifests+=@(Get-ChildItem -LiteralPath $cratesRoot -Directory|ForEach-Object{Join-Path $_.FullName 'Cargo.toml'}|Where-Object{Test-Path -LiteralPath $_})}
    $errors=@();$registered=0;$harnesses=0
    foreach($manifest in $manifests){
        $packageRoot=Split-Path -Parent $manifest
        $testsRoot=Join-Path $packageRoot 'tests'
        if(-not(Test-Path -LiteralPath $testsRoot)){continue}
        $text=[IO.File]::ReadAllText($manifest)
        $packageRelative=Get-RelativePath $Root $packageRoot;if(-not$packageRelative){$packageRelative='.'}
        $files=@(Get-ChildItem -LiteralPath $testsRoot -File -Filter '*.rs'|ForEach-Object{$_.Name})
        if($text-notmatch'(?m)^autotests\s*=\s*false\s*$'){
            if($files.Count-gt1){$errors+="${packageRelative}: $($files.Count) integration-test files without ``autotests = false`` link one binary each; register them in a harness"}
            continue
        }
        $roots=@([regex]::Matches($text,'(?ms)^\[\[test\]\].*?^path\s*=\s*"tests/([^"/]+\.rs)"')|ForEach-Object{$_.Groups[1].Value})
        $owners=@{}
        foreach($rootFile in $roots){
            $harnesses++
            $rootPath=Join-Path $testsRoot $rootFile
            if(-not(Test-Path -LiteralPath $rootPath)){$errors+="${packageRelative}: [[test]] path tests/$rootFile is missing";continue}
            foreach($match in [regex]::Matches([IO.File]::ReadAllText($rootPath),'(?m)^\s*mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;')){
                $module="$($match.Groups[1].Value).rs"
                if(-not(Test-Path -LiteralPath (Join-Path $testsRoot $module))){$errors+="${packageRelative}/tests/${rootFile}: module file tests/$module is missing";continue}
                if($owners.ContainsKey($module)){$errors+="${packageRelative}/tests/${module}: registered by both $($owners[$module]) and $rootFile"}
                $owners[$module]=$rootFile
            }
        }
        foreach($file in $files){
            if($roots-contains$file){continue}
            if(-not$owners.ContainsKey($file)){$errors+="${packageRelative}/tests/${file}: not registered in any [[test]] harness (add ``mod $([IO.Path]::GetFileNameWithoutExtension($file));``)"}
            else{$registered++}
        }
    }
    if($errors.Count){throw ($errors -join [Environment]::NewLine)}
    return [pscustomobject]@{Harnesses=$harnesses;Modules=$registered}
}

$legacy=@(Get-LegacyPartitionReferences $repoRoot)
if($legacy.Count){throw "Compile-time ci-unit-tests partitions were replaced by scripts/run-test-partitions.ps1; remove the legacy cfg/feature at: $($legacy -join ', ')"}

$coreTestModules = @(
    "src/agent_protocol.rs",
    "src/analytics.rs",
    "src/history_queue.rs",
    "src/http.rs",
    "src/local_app.rs",
    "src/observation_delta.rs",
    "src/pilot_catalog.rs",
    "src/punching_bag.rs",
    "src/remote_ai.rs",
    "src/session.rs",
    "crates/deepdeck-card-catalog/src/lib.rs",
    "crates/deepdeck-engine-state/src/game_rules.rs",
    "crates/deepdeck-card-compiler/src/lib.rs"
)

# Dedicated unit-test files of crates outside the engine tree, each included
# by its companion module.
$dedicatedCrateTestFiles = @(
    "crates/deepdeck-engine-state/src/state_tests.rs",
    "src/agent_protocol_tests.rs"
)

# The root package plus the crates that own the moved engine, Oracle,
# catalog and card-model sources.
$inlineTestRoots = @("src", "crates/deepdeck-card-catalog/src", "crates/deepdeck-engine-state/src",
    "crates/deepdeck-engine-runtime/src", "crates/deepdeck-card-compiler/src", "crates/deepdeck-oracle/src",
    "crates/deepdeck-oracle-engine-contracts/src")
$discoveredModules = $inlineTestRoots | ForEach-Object { Get-ChildItem (Join-Path $repoRoot $_) -Recurse -Filter "*.rs" } |
    Where-Object {
        [System.IO.File]::ReadAllText($_.FullName) -match '(?m)^\s*mod tests\s*\{'
    } |
    ForEach-Object {
        $_.FullName.Substring($repoRoot.Length).TrimStart([char[]]@('\', '/')).Replace('\', '/')
    }

$unexpectedModules = @($discoveredModules | Where-Object { $_ -notin $coreTestModules })
$missingModules = @($coreTestModules | Where-Object { $_ -notin $discoveredModules })
if ($unexpectedModules.Count -gt 0 -or $missingModules.Count -gt 0) {
    throw "Unit-test module inventory changed. Unexpected: $($unexpectedModules -join ', '); missing: $($missingModules -join ', ')"
}

$coreTestCount = 0
foreach ($relativePath in $coreTestModules) {
    $content = [System.IO.File]::ReadAllText((Join-Path $repoRoot $relativePath))
    $coreTestCount += [regex]::Matches($content, '(?m)^\s*#\[test\]\s*$').Count
}
foreach ($relativePath in $dedicatedCrateTestFiles) {
    $testFile = Join-Path $repoRoot $relativePath
    $companion = Join-Path (Split-Path -Parent $testFile) "$([IO.Path]::GetFileNameWithoutExtension($testFile) -replace '_tests$', '').rs"
    if (-not (Test-Path -LiteralPath $testFile) -or -not (Test-Path -LiteralPath $companion) -or
        [System.IO.File]::ReadAllText($companion) -notmatch "#\[path = `"$([IO.Path]::GetFileName($testFile))`"\]") {
        throw "Dedicated test file $relativePath is missing or not included by its companion module"
    }
    $coreTestCount += [regex]::Matches([System.IO.File]::ReadAllText($testFile), '(?m)^\s*#\[test\]\s*$').Count
}

$engineInventory=Get-EngineDedicatedTestInventory $repoRoot
if($engineInventory.Files.Count-ne$expectedDedicatedEngineTestFileCount){throw "Dedicated engine test file inventory contains $($engineInventory.Files.Count) files; expected $expectedDedicatedEngineTestFileCount"}
$total=$coreTestCount+$engineInventory.Count
if($total-ne$expectedUnitTestCount){throw "Unit-test inventory contains $total tests; expected $expectedUnitTestCount (update `$expectedUnitTestCount with the reviewed change)"}

$harnessInventory=Get-IntegrationHarnessInventory $repoRoot

Write-Host "Unit-test inventory verified: $total tests ($coreTestCount core, $($engineInventory.Count) engine) in $($engineInventory.Files.Count) dedicated engine files; $($harnessInventory.Modules) integration-test files registered in $($harnessInventory.Harnesses) harnesses. Runtime partitions are proved by scripts/run-test-partitions.ps1."
