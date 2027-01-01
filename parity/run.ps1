<#
.SYNOPSIS
  Checks that the Rust port draws the same frames as the Swift original.

.DESCRIPTION
  Builds the original saver's simulation (every file in parity/swift:
  upstream 1.9.0's common/Engine and common/Creatures, with the three
  common/Kit files they need, Simd, Options and Scenes) with the Swift
  toolchain for Windows. Then runs that and the Rust `dump` example with the
  same grids, seeds, times, scenes and options and compares the output byte
  for byte: text of every frame, the place and speed of every animal as raw
  float bits, and hashes of the packed cell, glow and backdrop buffers.
  A case is 'COLSxROWS ASPECT SEED T1,T2,... [SCENE [KEY=VALUE,...]]', with
  options by the keys upstream's settings file uses (the Swift dump's
  `keys SCENE` lists them).

  Needs the Swift toolchain for Windows (winget install Swift.Toolchain).
  A change to the simulation on purpose shows up here as a mismatch. A case
  also fails when either side exits nonzero or prints nothing, so a flag
  both sides refuse can't pass as a match. The Rust side is looked up in
  CARGO_TARGET_DIR when that's set.

.EXAMPLE
  pwsh -File parity\run.ps1
#>
param(
    [string[]]$Cases = @(
        '190x62 2 7 0.5,3,14.5,30',
        '214x60 2 1 1,9,22',
        '120x40 2.1 99 2,12',
        '60x190 2 5 4,16',
        '38x14 2 3 1,6',
        '214x60 2 11 20,45 reef fishCount=3,fishSpread=0.3',
        '190x62 2 12 10,30 reef crabCount=3,crabSpread=0.5,outline=true',
        '120x40 2.1 14 15,40 reef jellyCount=2,jellySize=0.5,tentacles=1.5,arms=0.6,weight=0.5,jellySpread=0.4',
        '214x60 2 15 10,40 reef fish=false,jelly=false,lowest=1',
        '120x40 2.1 8 20,45 reef hidden=anemone+fans',
        '190x62 2 16 10,30 reef fishSize=1,crabSize=-0.6,lowest=0.4,lowestSpread=0.3,fishCount=4',
        '214x60 2 17 10,30 reef manta=true,mantaCount=2',
        '190x62 2 7 0.5,3,14.5 aquarium',
        '214x60 2 4 5,30 aquarium fish=true,fishCount=3',
        '120x40 2.1 25 20,45 aquarium crabCount=2,hidden=clam+grass+stones',
        '60x190 2 21 8,30 aquarium jelly=true',
        '38x14 2 5 1,6 aquarium',
        '190x62 2 7 0.5,3,14.5 forest',
        '214x60 2 4 5,30 forest jellyCount=5,jellySpread=0.4',
        '60x190 2 21 8,30 forest hidden=kelp',
        '120x40 2.1 19 10,40 forest fish=true,fishCount=2',
        '38x14 2 5 1,6 forest',
        '190x62 2 7 0.5,3,14.5 surface',
        '214x60 2 4 5,30 surface mantaCount=5,mantaSpread=0.3,mantaColour=chevron',
        '120x40 2.1 9 10,30 surface style=whitecaps,waves=1,tilt=0',
        '60x190 2 21 8,30 surface style=outlines,sunside=-60,sunahead=95,hue=-70,vivid=-1,bright=0.3',
        '214x60 2 13 10,30 surface mantaPace=0.5,mantaLoops=1,mantaSize=0.5,jelly=true',
        '214x60 2 23 10,30 surface mantaCount=4,mantaPace=0.3,mantaLoops=1.5,mantaPaceSpread=0.4,mantaLoopsSpread=0.5',
        '38x14 2 5 1,6 surface style=crests'
    )
)
$ErrorActionPreference = 'Stop'

$here = $PSScriptRoot
$crate = Split-Path $here -Parent
$work = Join-Path $crate 'target\parity'
New-Item -ItemType Directory -Force -Path $work | Out-Null

$swiftc = Get-Command swiftc.exe -ErrorAction SilentlyContinue
if (-not $swiftc) {
    $guess = Get-ChildItem "$env:LOCALAPPDATA\Programs\Swift\Toolchains\*\usr\bin\swiftc.exe" -ErrorAction SilentlyContinue | Select-Object -Last 1
    if (-not $guess) { Write-Error 'swiftc.exe not found. Install it with: winget install Swift.Toolchain'; exit 2 }
    $swiftc = $guess.FullName
} else { $swiftc = $swiftc.Source }
$runtime = Get-ChildItem "$env:LOCALAPPDATA\Programs\Swift\Runtimes\*\usr\bin" -Directory -ErrorAction SilentlyContinue | Select-Object -Last 1
if ($runtime) { $env:Path = "$($runtime.FullName);$env:Path" }

# the original sources, unchanged: they import Apple's simd only where it
# exists, and Simd.swift stands in for it everywhere else
$sources = @(Get-ChildItem (Join-Path $here 'swift') -Filter '*.swift' | Sort-Object Name | ForEach-Object FullName)
if ($sources.Count -eq 0) { Write-Error 'no Swift sources in parity\swift'; exit 1 }
$sources += (Join-Path $here 'main.swift')

$swiftExe = Join-Path $work 'reef-dump-swift.exe'
& $swiftc -O -wmo -swift-version 5 -module-name ReefDump @sources -o $swiftExe
if ($LASTEXITCODE -ne 0) { Write-Error "swiftc failed ($LASTEXITCODE)"; exit 1 }

Push-Location $crate
try {
    # the simulation alone: no windows crate, so this builds in well under 1 GB
    cargo build --release --example dump --no-default-features --quiet
    if ($LASTEXITCODE -ne 0) { Write-Error "cargo build failed ($LASTEXITCODE)"; exit 1 }
} finally { Pop-Location }
# cargo reads a relative CARGO_TARGET_DIR from the crate folder it runs in
$targetDir = Join-Path $crate 'target'
if ($env:CARGO_TARGET_DIR) {
    $targetDir = if ([IO.Path]::IsPathRooted($env:CARGO_TARGET_DIR)) { $env:CARGO_TARGET_DIR } else { Join-Path $crate $env:CARGO_TARGET_DIR }
}
$rustExe = Join-Path $targetDir 'release\examples\dump.exe'

$failed = 0
$i = 0
foreach ($case in $Cases) {
    $argv = $case -split ' '
    $a = Join-Path $work "swift-$i.txt"
    $b = Join-Path $work "rust-$i.txt"
    & $swiftExe @argv > $a
    $ca = $LASTEXITCODE
    & $rustExe @argv > $b
    $cb = $LASTEXITCODE
    $sa = [IO.File]::ReadAllBytes($a)
    $sb = [IO.File]::ReadAllBytes($b)
    # two runs that both refuse a case print the same nothing
    $ran = $ca -eq 0 -and $cb -eq 0 -and $sa.Length -gt 0 -and $sb.Length -gt 0
    $same = $ran -and $sa.Length -eq $sb.Length -and [Linq.Enumerable]::SequenceEqual($sa, $sb)
    if (-not $ran) {
        $failed++
        Write-Host "FAILED  $case  (swift exit $ca, $($sa.Length) bytes; rust exit $cb, $($sb.Length) bytes)"
    } elseif ($same) {
        Write-Host "same    $case"
    } else {
        $failed++
        $la = [IO.File]::ReadAllLines($a)
        $lb = [IO.File]::ReadAllLines($b)
        $n = [Math]::Min($la.Count, $lb.Count)
        $first = 0
        while ($first -lt $n -and $la[$first] -ceq $lb[$first]) { $first++ }
        Write-Host "DIFFER  $case  (first difference on line $($first + 1))"
        Write-Host "  swift: $($la[$first])"
        Write-Host "  rust:  $($lb[$first])"
    }
    $i++
}
if ($failed) { Write-Host "$failed of $($Cases.Count) cases failed or differ; outputs are in $work"; exit 1 }
Write-Host "all $($Cases.Count) cases match"
