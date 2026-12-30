#requires -Version 7.0
param(
    [string] $Destination = [Environment]::GetFolderPath('DesktopDirectory')
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$game = Join-Path $root 'target/release/origins.exe'
if (!(Test-Path -LiteralPath $game -PathType Leaf)) {
    throw 'Build the release first with cargo build --release --locked'
}

$folder = [IO.Directory]::CreateDirectory($Destination)
$launcher = Join-Path $PSScriptRoot 'run.ps1'
$powershell = Join-Path $PSHOME 'pwsh.exe'
# Prefer the stable app alias over a versioned Microsoft Store package path.
$aliasPath = Join-Path $env:LOCALAPPDATA 'Microsoft/WindowsApps/pwsh.exe'
if (Test-Path -LiteralPath $aliasPath) { $powershell = $aliasPath }
$shell = New-Object -ComObject WScript.Shell
$modes = [ordered]@{
    Multiplayer = '--menu multiplayer'
    Origins = '--map origins'
    'TranZit' = '--map tranzit'
    'Die Rise' = '--map dierise'
    Buried = '--map buried'
}
foreach ($mode in $modes.GetEnumerator()) {
    $path = Join-Path $folder.FullName "BO2 - $($mode.Key).lnk"
    $shortcut = $shell.CreateShortcut($path)
    if ((Test-Path -LiteralPath $path) -and $shortcut.WorkingDirectory -ne $root) {
        throw "Another shortcut already exists at $path"
    }
    $shortcut.TargetPath = $powershell
    $shortcut.Arguments = "-NoProfile -NonInteractive -WindowStyle Hidden -File `"$launcher`" -Profile release $($mode.Value)"
    $shortcut.WorkingDirectory = $root
    $shortcut.IconLocation = "$game,0"
    $shortcut.Save()
    Write-Output $path
}
