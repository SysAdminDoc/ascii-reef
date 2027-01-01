<#
.SYNOPSIS
  Checks that the Rust port draws the same frames as the Swift original.

.DESCRIPTION
  Builds the original macOS saver's scene sources (parity/swift: Core,
  CellBuffer, Seabed, Fish, Crab, Anemone, Habitat, Reef, Aquarium, Clam,
  Weed and Scene, from upstream 1.2.0) with the Swift toolchain for Windows,
  plus a small shim for the Apple simd functions they call. Then runs that
  and the Rust `dump` example with the same grids, seeds, times and options
  and compares the output byte for byte: text of every frame, the state of
  every fish and the crab as raw float bits, and hashes of the packed cell
  and glow buffers.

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
        '214x60 2 11 20,75,140',
        '190x62 2 4 30,90 0.5',
        '120x40 2.1 8 45,120 1',
        '190x62 2 21 10,60,180 0 nofish',
        '214x60 2 13 15,50 0 nocrab',
        '120x40 2.1 6 20,90 0 outlined',
        '214x60 2 9 5,30,90 0 count=2',
        '190x62 2 12 10,45,120 0 count=3,spread=0.3',
        '120x40 2.1 14 20,80 0.5 count=4,fishsize=0.5',
        '214x60 2 15 15,60,150 0 count=5,spread=0.5,fishsize=-0.4',
        '60x190 2 17 10,50 0 count=5',
        '190x62 2 16 10,40 0 crabsize=1',
        '120x40 2.1 18 20,70 0 crabsize=-0.6,outlined,count=2,nofish',
        '190x62 2 7 0.5,3,14.5,30 0 aquarium',
        '214x60 2 4 5,40,120 0 aquarium',
        '120x40 2.1 19 10,60 0 aquarium,count=3,spread=0.4',
        '60x190 2 21 8,45 0 aquarium',
        '38x14 2 5 1,6 0 aquarium',
        '214x60 2 25 20,90,160 0.6 aquarium,nocrab,count=2',
        '190x62 2 28 15,70 0 aquarium,outlined,crabsize=0.8,fishsize=1',
        '120x40 2.1 27 30,100 0 aquarium,nofish'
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

# the original sources, unchanged apart from the `import simd` line
$sources = @()
foreach ($name in 'Core', 'CellBuffer', 'Seabed', 'Fish', 'Crab', 'Anemone', 'Habitat', 'Reef', 'Aquarium', 'Clam', 'Weed', 'Scene') {
    $src = Join-Path $here "swift\$name.swift"
    $dst = Join-Path $work "$name.swift"
    $text = [IO.File]::ReadAllText($src) -replace '(?m)^import simd\r?\n', ''
    [IO.File]::WriteAllText($dst, $text)
    $sources += $dst
}
$sources += (Join-Path $here 'shim.swift'), (Join-Path $here 'main.swift')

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
