#requires -Version 7.0
[CmdletBinding()]
param(
    [string]$GameDir,
    [string[]]$Map = @('origins'),
    [ValidateRange(1, 32)][int]$Jobs,
    [switch]$SkipOat,
    [switch]$GameplayOnly
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$PSNativeCommandUseErrorActionPreference = $false
$checkout = Split-Path $PSScriptRoot -Parent
$target = Join-Path $checkout 'target'
$tools = Join-Path $target 'tools'
$reports = Join-Path $target 'reports'
$runtime = Join-Path $target 'assets'
$authored = Join-Path $checkout 'gameplay/origins'

function Copy-GameplayAssets($Destination) {
    New-Item -ItemType Directory -Path $Destination -Force | Out-Null
    foreach ($name in 'game.json', 'cinematics.json', 'enemies.json', 'weapons.json', 'audio.json', 'fx_catalog.json', 'ui') {
        Copy-Item -LiteralPath (Join-Path $authored $name) -Destination $Destination -Recurse -Force
    }
}
$definitions = [ordered]@{
    origins = @{ Zone = 'zm_tomb'; Dlc = 4; Bank = 'tomb' }
    dierise = @{ Zone = 'zm_highrise'; Dlc = 1; Bank = 'highrise' }
    buried = @{ Zone = 'zm_buried'; Dlc = 3; Bank = 'buried' }
    tranzit = @{ Zone = 'zm_transit'; Bank = 'classic_transit' }
}
$requested = @($Map -split ',' | ForEach-Object { $_.ToLowerInvariant().Replace(' ', '') -replace '^transit$', 'tranzit' })
$multiplayer = @()
if ($requested -match '^(multiplayer$|mp(?:_|$))') {
    $catalog = Get-Content -Raw -LiteralPath "$checkout/gameplay/multiplayer/maps.json" | ConvertFrom-Json
    $multiplayer = @($catalog | Where-Object { $_.id -in $requested -or 'mp' -in $requested -or 'multiplayer' -in $requested })
}
foreach ($key in $requested) {
    if (!$definitions.Contains($key) -and $key -notin 'all', 'mp', 'multiplayer' -and $key -notin $multiplayer.id) {
        throw "Unknown map '$key'. Choose a Zombies map, all, mp or an installed multiplayer zone such as mp_raid."
    }
}
$selected = @($definitions.Keys | Where-Object { $_ -in $requested -or 'all' -in $requested })
if ($GameplayOnly) {
    if ('origins' -in $selected) { Copy-GameplayAssets $runtime }
    foreach ($key in $selected | Where-Object { $_ -ne 'origins' }) {
        $assets = Join-Path $runtime "levels/$key"
        if (!(Test-Path "$assets/path_endpoints.json")) { throw "Export $key once before refreshing gameplay." }
        & "$tools/python-3.13.9/tools/python.exe" -E -s -u "$PSScriptRoot/map_gameplay.py" --map $key --assets $assets
        if ($LASTEXITCODE -ne 0) { throw "Gameplay refresh failed for $key." }
    }
    if (!$multiplayer) { return }
    $selected = @()
}

if (!$GameDir) {
    if (!${env:ProgramFiles(x86)}) { throw 'Specify the BO2 installation with -GameDir.' }
    $GameDir = Join-Path ${env:ProgramFiles(x86)} 'Steam/steamapps/common/Call of Duty Black Ops II'
}

$shared = 'code_post_gfx_zm', 'common_zm', 'patch_zm'
$required = @()
if (!$GameplayOnly) { $required += 'zone/all/base.ipak' }
if ($selected) {
    $required += @($shared | ForEach-Object { "zone/all/$_.ff" })
    $required += 'zone/all/zm.ipak', 'zone/all/patch_zm.ipak'
}
if ($multiplayer) {
    $mpShared = 'code_post_gfx_mp', 'common_mp', 'common_patch_mp', 'patch_mp'
    $required += @($mpShared | ForEach-Object { "zone/all/$_.ff" })
    if (!$GameplayOnly) {
        $required += 'zone/all/ui_mp.ff', 'zone/all/patch_ui_mp.ff', 'zone/all/mp.ipak', 'zone/all/patch_mp.ipak'
        if ('mp_carrier' -notin $multiplayer.id) { $required += 'zone/all/mp_carrier.ff' }
        $required += 'zone/english/en_code_post_gfx_mp.ff', 'zone/english/en_common_mp.ff',
            'zone/english/en_patch_mp.ff', 'zone/english/en_ui_mp.ff', 'zone/english/en_patch_ui_mp.ff'
    }
    foreach ($entry in $multiplayer) {
        $required += "zone/all/$($entry.id).ff"
        if (!$GameplayOnly -and $null -ne $entry.dlc) {
            $required += "zone/all/dlc$($entry.dlc)_load_mp.ff", "zone/all/dlc$($entry.dlc).ipak"
        }
    }
}
foreach ($key in $selected) {
    $def = $definitions[$key]
    $name = $def.Zone
    $required += "zone/all/$name.ff", "zone/all/$($name)_patch.ff", "zone/english/en_$name.ff",
        "sound/zmb_$($def.Bank).all.sabl", "sound/zmb_$($def.Bank).english.sabs"
    if ($def.Dlc) {
        $required += "zone/all/dlc$($def.Dlc)_load_zm.ff", "zone/all/dlczm$($def.Dlc).ipak", "video/$($name)_load.webm"
    }
    if ($key -eq 'origins') { $required += 'video/zm_tomb_ee.webm' }
    if ($key -in 'tranzit','buried') { $required += "zone/all/so_zclassic_$name.ff" }
    if ($key -eq 'tranzit') {
        foreach ($part in 'bridge','busstation','cornfield','diner','farm','forest','forest2','labs','powerstation','town','tunnel') {
            $required += "zone/all/zm_transit_gump_$part.ff"
        }
    }
}
$missing = $required | Where-Object { !(Test-Path -LiteralPath (Join-Path $GameDir $_) -PathType Leaf) }
if ($missing) {
    throw "Point -GameDir at the English BO2 installation with the selected maps. Missing under ${GameDir}: $($missing -join ', ')"
}
$steam = (Resolve-Path -LiteralPath $GameDir).Path
$zone = Join-Path $steam 'zone/all'
foreach ($directory in $tools, $reports) { New-Item -ItemType Directory -Path $directory -Force | Out-Null }

function Get-VerifiedFile($Name, $Url, $Hash) {
    $path = Join-Path $tools $Name
    if (!(Test-Path -LiteralPath $path) -or (Get-FileHash -LiteralPath $path).Hash -ne $Hash) {
        Write-Host "Downloading $Name"
        Invoke-WebRequest -Uri $Url -OutFile "$path.partial" -MaximumRetryCount 2
        if ((Get-FileHash -LiteralPath "$path.partial").Hash -ne $Hash) { throw "Checksum mismatch for $Name" }
        Move-Item -LiteralPath "$path.partial" -Destination $path -Force
    }
    return $path
}

function Install-Archive($Name, $Url, $Hash, $Destination, $EntryPoint) {
    $marker = Join-Path $tools "$Name.ready"
    $installed = Join-Path $Destination $EntryPoint
    if ((Test-Path -LiteralPath $installed -PathType Leaf) -and
        (Test-Path -LiteralPath $marker) -and (Get-Content -LiteralPath $marker -Raw).Trim() -eq $Hash) { return }
    $archive = Get-VerifiedFile $Name $Url $Hash
    Expand-Archive -LiteralPath $archive -DestinationPath $Destination -Force
    if (!(Test-Path -LiteralPath $installed -PathType Leaf)) { throw "Missing $EntryPoint in $Name" }
    Set-Content -LiteralPath $marker -Value $Hash
}

Write-Host 'Setting up local export tools'
$revision = '088dac3bdee0e6e653871f877ad8ee4326d314a4'
$external = Join-Path $tools "open-fastfile-$revision"
Install-Archive "open-fastfile-$revision.zip" "https://github.com/eithan1231/open-fastfile/archive/$revision.zip" `
    '4F4CDDDFC36B5CA89CF19E38D8777BBC36B390DCC9BFCDB8E8025887928E27AB' $tools "open-fastfile-$revision/scripts/cod/__main__.py"
Install-Archive 'python-3.13.9.zip' 'https://api.nuget.org/v3-flatcontainer/python/3.13.9/python.3.13.9.nupkg' `
    'EA7541C98F77B6F344460B88DB6E677573069979BCBF0BA18747CC2C125ABA25' "$tools/python-3.13.9" 'tools/python.exe'
$python = Join-Path $tools 'python-3.13.9/tools/python.exe'
$dependencies = Join-Path $tools "python-3.13.9/$revision-lzo-1.17.ready"
if (!(Test-Path -LiteralPath $dependencies)) {
    & $python -I -m pip install --disable-pip-version-check --no-input --cache-dir "$tools/pip-cache" --only-binary=:all: 'Pillow==11.3.0' 'capstone==5.0.9' 'python-lzo==1.17'
    if ($LASTEXITCODE -ne 0) { throw 'Python dependency installation failed.' }
    New-Item -ItemType File -Path $dependencies | Out-Null
}
if (!$Jobs) {
    # Each active world can hold a full zone walk, geometry and texture data.
    $memoryJobs = [math]::Max(1, [math]::Floor([GC]::GetGCMemoryInfo().TotalAvailableMemoryBytes / 4GB))
    $Jobs = [math]::Min([Environment]::ProcessorCount, [int][math]::Min(8, $memoryJobs))
}
if ($GameplayOnly) {
    $arguments = @('--tool', $external, '--zone', $zone, '--assets', "$runtime/levels", '--reports', $reports, '--jobs', $Jobs, '--maps')
    $arguments += $multiplayer.id
    $log = Join-Path $reports 'mp_dedicated.log'
    & $python -E -s -u "$PSScriptRoot/mp_dedicated.py" @arguments *> $log
    if ($LASTEXITCODE -ne 0) {
        Get-Content -LiteralPath $log -Tail 12 | Out-Host
        throw "Multiplayer server export failed. See $log"
    }
    Write-Host "Verified $($multiplayer.Count) multiplayer server levels. See $reports/mp_dedicated.log"
    return
}
Install-Archive 'mpv-0.42.0.zip' 'https://github.com/mpv-player/mpv/releases/download/v0.42.0/mpv-v0.42.0-x86_64-w64-mingw32-full.zip' `
    'C7D4FF6A67DD33659F71D81EFA56335FEA2213C7522FD67235F3ABF0D9EA1DBD' "$tools/mpv" 'mpv.exe'
Install-Archive 'oat-v0.33.0.zip' 'https://github.com/Laupetin/OpenAssetTools/releases/download/v0.33.0/oat-windows.zip' `
    '4BF366CEC03558A4B0F20BC8F197A51F4B9DAD0AA3EDC52B0E40FEF2DD95A4F5' "$tools/oat" 'Unlinker.exe'
$node = Join-Path $tools 'node-v22.21.1-win-x64'
Install-Archive 'node-v22.21.1.zip' 'https://nodejs.org/dist/v22.21.1/node-v22.21.1-win-x64.zip' `
    '3C624E9FBE07E3217552EC52A0F84E2BDC2E6FFA7348F3FDFB9FBF8F42E23FCF' $tools 'node-v22.21.1-win-x64/node.exe'
$gltfTools = Join-Path $tools 'gltf-transform'
$gltfCli = Join-Path $gltfTools 'node_modules/@gltf-transform/cli/bin/cli.js'
if (!(Test-Path -LiteralPath $gltfCli)) {
    & "$node/node.exe" "$node/node_modules/npm/bin/npm-cli.js" install --prefix $gltfTools --cache "$tools/npm-cache" --no-audit --no-fund '@gltf-transform/cli@4.5.0' *> "$reports/gltf-transform-install.log"
    if ($LASTEXITCODE -ne 0) { throw "glTF-Transform installation failed. See $reports/gltf-transform-install.log" }
}
$ktx = Join-Path $tools 'ktx/sdk/bin/ktx.dll'
if (!(Test-Path -LiteralPath $ktx)) {
    $reader = Get-VerifiedFile '7zr.exe' 'https://github.com/ip7z/7zip/releases/download/26.06/7zr.exe' 'E80DB2DAD715A6C5ADABE292D31ED54E11F4E9B99CA349827B50573B175891BC'
    $archive = Get-VerifiedFile '7z2606-x64.exe' 'https://github.com/ip7z/7zip/releases/download/26.06/7z2606-x64.exe' '9B697F65ECC2D9B0152F5EE96D72DDE522A7827690349D9307935DACF40F42EC'
    & $reader x $archive "-o$tools/7zip" -y | Out-Null
    if ($LASTEXITCODE -ne 0) { throw '7-Zip extraction failed.' }
    $archive = Get-VerifiedFile 'ktx-4.4.2.exe' 'https://github.com/KhronosGroup/KTX-Software/releases/download/v4.4.2/KTX-Software-4.4.2-Windows-x64.exe' '1F323B0FEC19794F5E6C0425A61D4B1DA396872A10BE862D105F4F4B2D2957FE'
    & "$tools/7zip/7z.exe" x $archive "-o$tools/ktx/sdk" -y | Out-Null
    if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $ktx)) { throw 'KTX SDK extraction failed.' }
}

$arguments = @('--game', $steam, '--tool', $external, '--node', $node, '--jobs', $Jobs)
if ($SkipOat) { $arguments += '--skip-oat' }
$arguments += '--maps'
$arguments += $selected
if ($multiplayer) { $arguments += $multiplayer.id }
& $python -E -s -u "$PSScriptRoot/export_assets.py" @arguments
if ($LASTEXITCODE -ne 0) { throw "Asset export failed. See $reports for stage logs." }
