<#
.SYNOPSIS
Build the Windows release and pack it into dist/NotesVault-<version>-windows-<arch>.7z

.DESCRIPTION
Runs the release build, collects everything the program needs on another machine into one
folder and compresses that folder with 7-Zip. The archive holds a single top-level folder
NotesVault-<version>-windows-<arch>\ with:

    notes-vault.exe       the program
    notes-vault-tui.exe   the same app in the terminal: a console program (cmd, PowerShell,
                          Windows Terminal, an SSH session), which the shell waits for
    notes-vault-script.exe  runs the scripts of a vault for both, in a sandbox; they start it
                          from the folder they are in
    WebView2Loader.dll    only with the GNU toolchain; the MSVC build links it statically
    LICENSE, README.md

On the other machine: unpack the folder anywhere and start notes-vault.exe. The web viewer
needs the WebView2 Runtime, which Windows 10 and 11 ship with.

    .\packaging\release-windows.ps1
    .\packaging\release-windows.ps1 -Target x86_64-pc-windows-msvc

Needs 7-Zip (https://www.7-zip.org) on the PATH or in its usual install folder, and a Rust
toolchain for the chosen target.

.PARAMETER Target
Rust target triple to build for, e.g. x86_64-pc-windows-msvc. Default: the host toolchain.

.PARAMETER KeepSymbols
Leave the debug symbols in the executable. By default they are stripped, which makes the
file a fraction of its size.

.PARAMETER SevenZip
Path to 7z.exe. Default: 7z on the PATH, then the 7-Zip install folder.
#>
[CmdletBinding()]
param(
    [string]$Target,
    [switch]$KeepSymbols,
    [string]$SevenZip
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
Set-Location (Join-Path $PSScriptRoot '..')

$AppName = 'NotesVault'
$Bin = 'notes-vault'
$TuiBin = 'notes-vault-tui'
$ScriptBin = 'notes-vault-script'
$Dist = 'dist'

function Invoke-Checked {
    # Run a native command and stop on a non-zero exit code.
    # ($Args would be PowerShell's own automatic variable and stay empty.)
    param([string]$Exe, [string[]]$Arguments)
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "$Exe $($Arguments -join ' ') failed with exit code $LASTEXITCODE"
    }
}

function Find-SevenZip {
    if ($SevenZip) {
        if (-not (Test-Path -LiteralPath $SevenZip)) { throw "7-Zip not found at $SevenZip" }
        return $SevenZip
    }
    $cmd = Get-Command 7z.exe, 7z -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($cmd) { return $cmd.Source }
    $folders = @($env:ProgramFiles, ${env:ProgramFiles(x86)})
    $reg = Get-ItemProperty -Path 'HKLM:\SOFTWARE\7-Zip', 'HKCU:\SOFTWARE\7-Zip' -Name Path -ErrorAction SilentlyContinue |
        Select-Object -First 1
    if ($reg) { $folders += $reg.Path }
    foreach ($f in $folders) {
        if (-not $f) { continue }
        foreach ($c in (Join-Path $f '7-Zip\7z.exe'), (Join-Path $f '7z.exe')) {
            if (Test-Path -LiteralPath $c) { return $c }
        }
    }
    throw '7-Zip not found. Install it from https://www.7-zip.org or pass -SevenZip <path to 7z.exe>.'
}

# ---------- what we are building ----------
$Version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if (-not $Version) { throw 'version not found in Cargo.toml' }

$Triple = $Target
if (-not $Triple) {
    $Triple = (& rustc -vV | Select-String '^host: (.*)$').Matches[0].Groups[1].Value
}
if ($Triple -notmatch '-windows-') { throw "$Triple is not a Windows target" }
$Arch = switch -Regex ($Triple) {
    '^x86_64-'  { 'x64' }
    '^aarch64-' { 'arm64' }
    '^i686-'    { 'x86' }
    default     { throw "unknown architecture in $Triple" }
}
$Gnu = $Triple -match '-gnu$'

$SevenZipExe = Find-SevenZip
$Name = "$AppName-$Version-windows-$Arch"
$Archive = Join-Path $Dist "$Name.7z"

Write-Host "==> Building $AppName $Version for $Triple"
# cargo profile settings can be given through the environment; this does not touch Cargo.toml
$env:CARGO_PROFILE_RELEASE_STRIP = if ($KeepSymbols) { 'none' } else { 'symbols' }
# Cargo says where the executable is: CARGO_TARGET_DIR and Cargo's configuration move it, and a
# file from an earlier build may still lie in target\release, so the path is never guessed.
$BuildArgs = @('build', '--release', '--message-format=json-render-diagnostics', '--bin', $Bin, '--bin', $TuiBin, '--bin', $ScriptBin)
if ($Target) { $BuildArgs += '--target', $Target }
$Messages = @(& cargo @BuildArgs)
if ($LASTEXITCODE -ne 0) { throw "cargo $($BuildArgs -join ' ') failed with exit code $LASTEXITCODE" }
$Messages = @($Messages | Where-Object { "$_".StartsWith('{') } | ForEach-Object { $_ | ConvertFrom-Json })

function Get-Executable([string]$Name) {
    # the executable of the bin target $Name in Cargo's report
    $Found = $Messages |
        Where-Object { $_.reason -eq 'compiler-artifact' -and $_.target.name -eq $Name -and $_.target.kind -contains 'bin' -and $_.executable } |
        ForEach-Object { $_.executable } | Select-Object -Last 1
    if (-not $Found) { throw "cargo reported no $Name executable" }
    if (-not (Test-Path -LiteralPath $Found)) { throw "build produced no $Found" }
    return $Found
}
$Exe = Get-Executable $Bin
$TuiExe = Get-Executable $TuiBin
$ScriptExe = Get-Executable $ScriptBin
$OutDir = Split-Path -Parent $Exe

# ---------- collect the files ----------
Write-Host "==> Assembling $Name"
# The archive is made in a folder inside dist\ that is new for this run (the same file system,
# so publishing is a rename) and takes the published name only when 7-Zip has made, tested and
# listed it: a run that fails leaves the archive of an earlier run as it was. Only that folder is
# ever removed here, never something that was already there.
$New = $null
try {
    New-Item -ItemType Directory -Path $Dist -Force | Out-Null
    $DistFull = (Resolve-Path -LiteralPath $Dist).Path
    $Candidate = Join-Path $DistFull ".release-$([IO.Path]::GetRandomFileName())"
    New-Item -ItemType Directory -Path $Candidate | Out-Null   # fails when the name is taken
    $New = $Candidate
    $Folder = Join-Path $New $Name
    New-Item -ItemType Directory -Path $Folder | Out-Null

    Copy-Item -LiteralPath $Exe, $TuiExe, $ScriptExe -Destination $Folder
    if ($Gnu) {
        # The program refuses to start without the WebView2 loader. The webview2-com-sys build
        # of this very run leaves one in its output folder, which Cargo reports: that one first.
        # Failing that, the copy build.rs puts next to the executable where it can.
        $Dlls = @($Messages |
            Where-Object { $_.reason -eq 'build-script-executed' -and $_.package_id -match '(^|[#/])webview2-com-sys[@ #]' } |
            ForEach-Object { Join-Path (Join-Path $_.out_dir $Arch) 'WebView2Loader.dll' })
        $Dlls += Join-Path $OutDir 'WebView2Loader.dll'
        $Dll = $Dlls | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
        if (-not $Dll) { throw "WebView2Loader.dll is missing; the GNU build needs it (see build.rs). Looked in: $($Dlls -join ', ')" }
        Copy-Item -LiteralPath $Dll -Destination $Folder
    }
    Copy-Item -LiteralPath LICENSE, README.md -Destination $Folder

    # ---------- pack ----------
    Write-Host "==> Creating $Archive"
    $Stage = Join-Path $New "$Name.7z"
    # -mx=9 best compression, -ms=on solid archive; the folder name becomes the top-level entry
    Invoke-Checked $SevenZipExe @('a', '-t7z', '-mx=9', '-ms=on', '-bso0', '-bsp0', $Stage, $Folder)
    Invoke-Checked $SevenZipExe @('t', '-bso0', '-bsp0', $Stage)
    Get-Item -LiteralPath $Stage | Format-Table Name, @{ Label = 'Size'; Expression = { '{0:N1} MB' -f ($_.Length / 1MB) } } -AutoSize
    Invoke-Checked $SevenZipExe @('l', '-bsp0', $Stage)

    # ---------- publish ----------
    # Only a file is replaced, and by one operation of the file system that leaves it as it was
    # when it fails. (Move-Item would put the archive INTO a folder of that name and call it done.)
    $Published = Join-Path $DistFull "$Name.7z"
    $There = Get-Item -LiteralPath $Published -Force -ErrorAction SilentlyContinue
    if ($There) {
        if ($There.PSIsContainer -or ($There.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "$Archive is there and is not a file; nothing was published"
        }
        [IO.File]::Replace($Stage, $Published, [NullString]::Value)
    } else {
        [IO.File]::Move($Stage, $Published)
    }
} finally {
    if ($New -and (Test-Path -LiteralPath $New)) { Remove-Item -LiteralPath $New -Recurse -Force }
}

Write-Host "==> Done: $Archive"
