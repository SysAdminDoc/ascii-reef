#Requires -Version 5.1
<#
.SYNOPSIS
    Fails when an .scr or .exe links to a Windows networking DLL.

.DESCRIPTION
    Reads each file's import and delay-load import tables and exits 1 if
    any of them names ws2_32, winhttp, wininet, iphlpapi, urlmon, dnsapi or
    webio. build.ps1 runs it on the release builds so a new dependency
    can't quietly add network access. It sees static imports only, not a
    DLL loaded later with LoadLibrary or through COM.
#>
param(
    [Parameter(Mandatory)][string[]]$Path
)

$ErrorActionPreference = 'Stop'
$banned = 'ws2_32.dll', 'winhttp.dll', 'wininet.dll', 'iphlpapi.dll', 'urlmon.dll', 'dnsapi.dll', 'webio.dll'

function Get-ImportedDll([string]$file) {
    $b = [IO.File]::ReadAllBytes($file)
    $pe = [BitConverter]::ToInt32($b, 0x3C)
    if ([BitConverter]::ToUInt32($b, $pe) -ne 0x4550) { throw "$file is not a PE file" }
    $sections = [BitConverter]::ToUInt16($b, $pe + 6)
    $optSize = [BitConverter]::ToUInt16($b, $pe + 20)
    $opt = $pe + 24
    $dirs = switch ([BitConverter]::ToUInt16($b, $opt)) {
        0x20b { $opt + 112 }
        0x10b { $opt + 96 }
        default { throw "$file has an unknown optional header" }
    }
    $table = $opt + $optSize
    $toOffset = {
        param([uint32]$rva)
        for ($i = 0; $i -lt $sections; $i++) {
            $s = $table + 40 * $i
            $va = [BitConverter]::ToUInt32($b, $s + 12)
            $size = [Math]::Max([BitConverter]::ToUInt32($b, $s + 8), [BitConverter]::ToUInt32($b, $s + 16))
            if ($rva -ge $va -and $rva -lt $va + $size) {
                return $rva - $va + [BitConverter]::ToUInt32($b, $s + 20)
            }
        }
        throw "RVA 0x{0:X} of $file is in no section" -f $rva
    }
    $name = {
        param([uint32]$rva)
        $at = & $toOffset $rva
        $end = [Array]::IndexOf($b, [byte]0, [int]$at)
        [Text.Encoding]::ASCII.GetString($b, $at, $end - $at)
    }
    # data directory 1 is the import table (20-byte descriptors, the DLL name
    # at +12), 13 the delay-load table (32-byte descriptors, the name at +4)
    foreach ($d in @(@{ Index = 1; Size = 20; NameAt = 12 }, @{ Index = 13; Size = 32; NameAt = 4 })) {
        $rva = [BitConverter]::ToUInt32($b, $dirs + 8 * $d.Index)
        if ($rva -eq 0) { continue }
        $at = & $toOffset $rva
        while ($true) {
            $dll = [BitConverter]::ToUInt32($b, $at + $d.NameAt)
            if ($dll -eq 0) { break }
            & $name $dll
            $at += $d.Size
        }
    }
}

# `-File` hands a list as one comma-joined string, and .NET reads relative
# paths against its own working folder rather than PowerShell's
$files = @($Path | ForEach-Object { $_ -split ',' } | Where-Object { $_ } |
    ForEach-Object { $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($_.Trim()) })
$failed = $false
foreach ($file in $files) {
    $dlls = @(Get-ImportedDll $file | ForEach-Object { $_.ToLowerInvariant() })
    $network = @($dlls | Where-Object { $banned -contains $_ })
    if ($network) {
        Write-Host "$file links to $($network -join ', ')"
        $failed = $true
    } else {
        Write-Host "$file links to no networking DLL ($($dlls.Count) DLLs)"
    }
}
if ($failed) { exit 1 }
exit 0
