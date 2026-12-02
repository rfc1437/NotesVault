<#
.SYNOPSIS
Install or update Notes Vault on this machine from the release build.

.DESCRIPTION
Takes the programs straight from the release build (no archive, no 7-Zip) and puts them into
one folder of the user, by default %LOCALAPPDATA%\Programs\NotesVault:

    notes-vault.exe, notes-vault-tui.exe, notes-vault-script.exe
    WebView2Loader.dll    only with the GNU toolchain; the MSVC build links it statically
    LICENSE, README.md

and makes the Start menu shortcut "Notes Vault" point at notes-vault.exe there. Run it again
to update: the folder and the shortcut stay where they are, so pins keep working.

The build is the one release-windows.ps1 makes (same settings), so after packaging this
compiles nothing; without an earlier build it makes one. Close Notes Vault before updating:
Windows does not replace a program that is running.

    .\packaging\install-windows.ps1
    .\packaging\install-windows.ps1 -Destination D:\Apps\NotesVault -NoShortcut

.PARAMETER Destination
Folder to install into. Default: %LOCALAPPDATA%\Programs\NotesVault.

.PARAMETER Target
Rust target triple to build for, e.g. x86_64-pc-windows-msvc. Default: the host toolchain.

.PARAMETER KeepSymbols
Leave the debug symbols in the executables. By default they are stripped, as in the release.

.PARAMETER NoShortcut
Do not create or change the Start menu shortcut.
#>
[CmdletBinding()]
param(
    [string]$Destination = (Join-Path $env:LOCALAPPDATA 'Programs\NotesVault'),
    [string]$Target,
    [switch]$KeepSymbols,
    [switch]$NoShortcut
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
Set-Location (Join-Path $PSScriptRoot '..')

$Bins = 'notes-vault', 'notes-vault-tui', 'notes-vault-script'

# ---------- what we are installing ----------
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

# ---------- nothing of it may be running ----------
$Dest = [IO.Path]::GetFullPath($Destination)
$Running = @(Get-Process -Name $Bins -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -and ([IO.Path]::GetDirectoryName($_.Path) -eq $Dest) })
if ($Running) {
    throw "Notes Vault is running from $Dest ($(($Running | ForEach-Object { "$($_.ProcessName) $($_.Id)" }) -join ', ')). Close it and run this again."
}

# ---------- the release build ----------
Write-Host "==> Building Notes Vault $Version for $Triple"
# the same settings as release-windows.ps1, so a build made for the archive is used as it is
$env:CARGO_PROFILE_RELEASE_STRIP = if ($KeepSymbols) { 'none' } else { 'symbols' }
# Cargo says where the executables are; the path is never guessed.
$BuildArgs = @('build', '--release', '--message-format=json-render-diagnostics')
foreach ($b in $Bins) { $BuildArgs += '--bin', $b }
if ($Target) { $BuildArgs += '--target', $Target }
$Messages = @(& cargo @BuildArgs)
if ($LASTEXITCODE -ne 0) { throw "cargo $($BuildArgs -join ' ') failed with exit code $LASTEXITCODE" }
$Messages = @($Messages | Where-Object { "$_".StartsWith('{') } | ForEach-Object { $_ | ConvertFrom-Json })

$Files = @()
foreach ($b in $Bins) {
    $Found = $Messages |
        Where-Object { $_.reason -eq 'compiler-artifact' -and $_.target.name -eq $b -and $_.target.kind -contains 'bin' -and $_.executable } |
        ForEach-Object { $_.executable } | Select-Object -Last 1
    if (-not $Found) { throw "cargo reported no $b executable" }
    if (-not (Test-Path -LiteralPath $Found)) { throw "build produced no $Found" }
    $Files += $Found
}
if ($Gnu) {
    # The program refuses to start without the WebView2 loader: the one the webview2-com-sys
    # build left in its output folder first, then the copy build.rs puts next to the executable.
    $Dlls = @($Messages |
        Where-Object { $_.reason -eq 'build-script-executed' -and $_.package_id -match '(^|[#/])webview2-com-sys[@ #]' } |
        ForEach-Object { Join-Path (Join-Path $_.out_dir $Arch) 'WebView2Loader.dll' })
    $Dlls += Join-Path (Split-Path -Parent $Files[0]) 'WebView2Loader.dll'
    $Dll = $Dlls | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    if (-not $Dll) { throw "WebView2Loader.dll is missing; the GNU build needs it (see build.rs). Looked in: $($Dlls -join ', ')" }
    $Files += $Dll
}
$Files += (Resolve-Path -LiteralPath LICENSE).Path, (Resolve-Path -LiteralPath README.md).Path

# ---------- install ----------
Write-Host "==> Installing into $Dest"
New-Item -ItemType Directory -Path $Dest -Force | Out-Null
# Everything is copied into a new folder inside the destination first (the same file system),
# so a copy that fails leaves the installed programs as they were. Only that folder is removed.
$Stage = Join-Path $Dest ".install-$([IO.Path]::GetRandomFileName())"
New-Item -ItemType Directory -Path $Stage | Out-Null   # fails when the name is taken
try {
    Copy-Item -LiteralPath $Files -Destination $Stage
    foreach ($f in Get-ChildItem -LiteralPath $Stage -File) {
        $To = Join-Path $Dest $f.Name
        try {
            if (Test-Path -LiteralPath $To -PathType Leaf) {
                [IO.File]::Replace($f.FullName, $To, [NullString]::Value)
            } else {
                [IO.File]::Move($f.FullName, $To)
            }
        } catch {
            throw "could not replace $To (is Notes Vault still running?): $($_.Exception.Message)"
        }
    }
} finally {
    if (Test-Path -LiteralPath $Stage) { Remove-Item -LiteralPath $Stage -Recurse -Force }
}

# ---------- Start menu ----------
if (-not $NoShortcut) {
    $Lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Notes Vault.lnk'
    $Shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($Lnk)
    $Shortcut.TargetPath = Join-Path $Dest 'notes-vault.exe'   # the icon is the executable's own
    $Shortcut.WorkingDirectory = $Dest
    $Shortcut.Description = 'Notes Vault'
    $Shortcut.Save()
    Write-Host "==> Start menu: $Lnk"
}

Get-ChildItem -LiteralPath $Dest -File | Format-Table Name, @{ Label = 'Size'; Expression = { '{0:N1} MB' -f ($_.Length / 1MB) } }, LastWriteTime -AutoSize
Write-Host "==> Done: Notes Vault $Version in $Dest"
