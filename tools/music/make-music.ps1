#Requires -Version 5.1
<#
.SYNOPSIS
    Regenerates the ambient loop (assets\ambient.m4a) from tools\music\main.swift.

.DESCRIPTION
    The music isn't a recording. main.swift synthesizes the 192-second loop
    and writes a WAV, which ffmpeg encodes to AAC. Change the seed or the
    chords in main.swift to get a different piece, then rebuild the saver
    (the loop is embedded in AsciiReef.scr).

    Needs the Swift toolchain for Windows (winget install Swift.Toolchain)
    and ffmpeg on PATH.

.EXAMPLE
    .\tools\music\make-music.ps1
    .\tools\music\make-music.ps1 -Out $env:TEMP\try.m4a
#>
param(
    [string]$Out
)

$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$repo = Split-Path (Split-Path $here -Parent) -Parent
if (-not $Out) { $Out = Join-Path $repo 'assets\ambient.m4a' }
$Out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
$work = Join-Path $repo 'target\music'
New-Item -ItemType Directory -Force -Path $work | Out-Null

$swiftc = Get-Command swiftc.exe -ErrorAction SilentlyContinue
if (-not $swiftc) {
    $guess = Get-ChildItem "$env:LOCALAPPDATA\Programs\Swift\Toolchains\*\usr\bin\swiftc.exe" -ErrorAction SilentlyContinue | Select-Object -Last 1
    if (-not $guess) { throw 'swiftc.exe not found. Install it with: winget install Swift.Toolchain' }
    $swiftc = $guess.FullName
} else { $swiftc = $swiftc.Source }
$runtime = Get-ChildItem "$env:LOCALAPPDATA\Programs\Swift\Runtimes\*\usr\bin" -Directory -ErrorAction SilentlyContinue | Select-Object -Last 1
if ($runtime) { $env:Path = "$($runtime.FullName);$env:Path" }
$ffmpeg = Get-Command ffmpeg.exe -ErrorAction SilentlyContinue
if (-not $ffmpeg) { throw 'ffmpeg.exe not found on PATH.' }

function Invoke-Native {
    # swiftc, the generator and ffmpeg all report progress on stderr
    $exe = $args[0]
    $rest = @($args | Select-Object -Skip 1)
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    & $exe @rest
    $code = $LASTEXITCODE
    $ErrorActionPreference = $previous
    if ($code -ne 0) { throw "$exe exited with $code" }
}

$exe = Join-Path $work 'reef-music.exe'
$wav = Join-Path $work 'ambient.wav'
Invoke-Native $swiftc -O -wmo -swift-version 5 (Join-Path $here 'main.swift') -o $exe
Invoke-Native $exe $wav
# quoted: PowerShell splits a bare -c:a into "-c:" and "a" when forwarding
Invoke-Native $ffmpeg.Source '-hide_banner' '-loglevel' 'error' '-y' '-i' $wav '-c:a' 'aac' '-b:a' '160k' '-movflags' '+faststart' $Out
Write-Host "wrote $Out"
