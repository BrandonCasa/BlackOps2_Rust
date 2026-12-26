#requires -Version 7.0
[CmdletBinding()]
param(
    [string]$GameDir,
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
if ($GameplayOnly) { Copy-GameplayAssets $runtime; return }

if (!$GameDir) {
    if (!${env:ProgramFiles(x86)}) { throw 'Specify the BO2 installation with -GameDir.' }
    $GameDir = Join-Path ${env:ProgramFiles(x86)} 'Steam/steamapps/common/Call of Duty Black Ops II'
}

$zones = 'code_post_gfx_zm', 'common_zm', 'patch_zm', 'zm_tomb', 'zm_tomb_patch'
$required = @($zones + 'dlc4_load_zm' | ForEach-Object { "zone/all/$_.ff" })
$required += 'zone/english/en_zm_tomb.ff', 'zone/all/base.ipak', 'zone/all/zm.ipak', 'zone/all/dlczm4.ipak',
    'zone/all/patch_zm.ipak', 'sound/zmb_tomb.all.sabl', 'sound/zmb_tomb.english.sabs',
    'video/zm_tomb_load.webm', 'video/zm_tomb_ee.webm'
$missing = $required | Where-Object { !(Test-Path -LiteralPath (Join-Path $GameDir $_) -PathType Leaf) }
if ($missing) {
    throw "Point -GameDir at the English BO2 Zombies installation with Apocalypse. Missing under ${GameDir}: $($missing -join ', ')"
}
$steam = (Resolve-Path -LiteralPath $GameDir).Path
$zone = Join-Path $steam 'zone/all'
$map = Join-Path $zone 'zm_tomb.ff'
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

function Invoke-Exporter($Name, [string[]]$Arguments) {
    Write-Host "Running $Name"
    $log = Join-Path $reports "$Name.log"
    & $python -E -s -u (Join-Path $PSScriptRoot "$Name.py") @Arguments *> $log
    if ($LASTEXITCODE -ne 0) {
        Get-Content -LiteralPath $log -Tail 12 | Out-Host
        throw "$Name failed. See $log"
    }
}

Write-Host 'Setting up local export tools'
Install-Archive 'mpv-0.42.0.zip' 'https://github.com/mpv-player/mpv/releases/download/v0.42.0/mpv-v0.42.0-x86_64-w64-mingw32-full.zip' `
    'C7D4FF6A67DD33659F71D81EFA56335FEA2213C7522FD67235F3ABF0D9EA1DBD' "$tools/mpv" 'mpv.exe'
Install-Archive 'oat-v0.33.0.zip' 'https://github.com/Laupetin/OpenAssetTools/releases/download/v0.33.0/oat-windows.zip' `
    '4BF366CEC03558A4B0F20BC8F197A51F4B9DAD0AA3EDC52B0E40FEF2DD95A4F5' "$tools/oat" 'Unlinker.exe'
$unlinker = Join-Path $tools 'oat/Unlinker.exe'
$revision = '088dac3bdee0e6e653871f877ad8ee4326d314a4'
$external = Join-Path $tools "open-fastfile-$revision"
Install-Archive "open-fastfile-$revision.zip" "https://github.com/eithan1231/open-fastfile/archive/$revision.zip" `
    '4F4CDDDFC36B5CA89CF19E38D8777BBC36B390DCC9BFCDB8E8025887928E27AB' $tools "open-fastfile-$revision/scripts/cod/__main__.py"
Install-Archive 'python-3.13.9.zip' 'https://api.nuget.org/v3-flatcontainer/python/3.13.9/python.3.13.9.nupkg' `
    'EA7541C98F77B6F344460B88DB6E677573069979BCBF0BA18747CC2C125ABA25' "$tools/python-3.13.9" 'tools/python.exe'
$python = Join-Path $tools 'python-3.13.9/tools/python.exe'
$dependencies = Join-Path $tools "python-3.13.9/$revision.ready"
if (!(Test-Path -LiteralPath $dependencies)) {
    & $python -I -m pip install --disable-pip-version-check --no-input --cache-dir "$tools/pip-cache" --only-binary=:all: 'Pillow==11.3.0' 'capstone==5.0.9'
    if ($LASTEXITCODE -ne 0) { throw 'Python dependency installation failed.' }
    New-Item -ItemType File -Path $dependencies | Out-Null
}
$node = Join-Path $tools 'node-v22.21.1-win-x64'
Install-Archive 'node-v22.21.1.zip' 'https://nodejs.org/dist/v22.21.1/node-v22.21.1-win-x64.zip' `
    '3C624E9FBE07E3217552EC52A0F84E2BDC2E6FFA7348F3FDFB9FBF8F42E23FCF' $tools 'node-v22.21.1-win-x64/node.exe'
$gltfTools = Join-Path $tools 'gltf-transform'
$gltfCli = Join-Path $gltfTools 'node_modules/.bin/gltf-transform.cmd'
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

# Build in an empty directory so a previous export cannot hide missing dependencies.
$extracted = Join-Path $target 'extracted'
$stage = Join-Path $extracted ([IO.Path]::GetRandomFileName())
$assets = Join-Path $stage 'assets'
$oat = Join-Path $extracted 'oat'
$oldPath = $env:PATH
try {
    $env:PATH = "$node;$oldPath"
    Copy-GameplayAssets $assets
    if (!$SkipOat) {
        Write-Host 'Extracting models, animations, FX and shaders'
        $oatLog = Join-Path $reports 'oat-assets.log'
        $files = $zones | ForEach-Object { Join-Path $zone "$_.ff" }
        # The native readers below own the complete mip chains and cross-bank audio.
        & $unlinker --no-color --load "$zone/code_post_gfx_zm.ff" --exclude-assets image,soundbank --model-format GLB --image-format DDS --output-folder "$oat/?zone?" --search-path $zone @files *> $oatLog
        if ($LASTEXITCODE -ne 0 -or !(Select-String -LiteralPath $oatLog -Pattern 'Finished with .* 0 errors') -or
            (Select-String -LiteralPath $oatLog -Pattern '^ERROR:')) { throw "OAT extraction failed. See $oatLog" }
    }
    foreach ($name in $zones) {
        Copy-Item -LiteralPath "$oat/$name/model_export" -Destination $assets -Recurse -Force
    }
    New-Item -ItemType Directory -Path "$assets/cinematics" | Out-Null
    foreach ($movie in 'zm_tomb_load', 'zm_tomb_ee') {
        Copy-Item -LiteralPath "$steam/video/$movie.webm" -Destination "$assets/cinematics"
    }
    Invoke-Exporter export_audio @('--tool', $external, '--game', $steam, '--out', $assets)
    Invoke-Exporter export_world_inputs @($assets, $external, $map, $reports)

    Write-Host 'Exporting collision'
    $work = Join-Path $stage 'origins-collision-work'
    $output = Join-Path $stage 'origins-collision'
    $collisionLog = Join-Path $reports 'external-collision.log'
    $collisionArgs = @('-E', '-s', '-m', 'scripts.cod', 'export', 'zm_tomb', '--game', 'bo2', '--game-dir', "bo2=$steam",
        '--zone', $zone, '--search', $zone, '--out', $output, '--work', $work, '--keep-work', '--collision-only')
    Push-Location $external
    try {
        & $python @collisionArgs *> $collisionLog
        # The pinned Windows exporter writes entities under ents but looks under gw.
        $entities = 'maps/mp/zm_tomb.d3dbsp.ents'
        if ($LASTEXITCODE -ne 0 -and (Test-Path -LiteralPath "$work/ents/$entities") -and
            (Select-String -LiteralPath $collisionLog -SimpleMatch "no entity lump")) {
            Copy-Item -LiteralPath "$work/ents/$entities" -Destination "$work/gw/$entities"
            & $python @collisionArgs *>> $collisionLog
        }
        if ($LASTEXITCODE -ne 0) { throw "Collision export failed. See $collisionLog" }
    } finally { Pop-Location }

    $collision = Join-Path $output 'assets/collision.glb'
    Copy-Item -LiteralPath $collision -Destination $assets
    Copy-Item -LiteralPath "$work/clip/maps/mp/zm_tomb.d3dbsp.clipmap.json" -Destination "$assets/clipmap.json"
    & $gltfCli dequantize $collision "$assets/collision-bevy.glb" --pattern '_SURFACE' *> "$reports/collision-bevy.log"
    if ($LASTEXITCODE -ne 0) { throw "Collision conversion failed. See $reports/collision-bevy.log" }

    Invoke-Exporter export_world @($assets, $external, $zone)
    Invoke-Exporter export_animations @(
        '--zone', $map, '--base', "$oat/common_zm", '--oat', "$oat/zm_tomb",
        '--overlay', "$oat/patch_zm", '--overlay', "$oat/zm_tomb_patch",
        '--tool', $external, '--out', $assets, '--game-definition', "$assets/game.json",
        '--report', "$reports/full-animation-coverage.json"
    )
    Invoke-Exporter strip_native_rig_materials @('--assets', $assets, '--report', "$reports/native-rig-material-removal.json")
    Invoke-Exporter repack_ktx2 @('--assets', $assets, '--library', $ktx, '--report', "$reports/ktx2-repack.json")
    Invoke-Exporter export_fx @('--assets', $assets, '--oat', $oat, '--reports', $reports)
    Invoke-Exporter verify_assets @('--assets', $assets, '--reports', $reports, '--mpv', "$tools/mpv/mpv.exe")

    if (Test-Path -LiteralPath $runtime) {
        # Keep unrelated files in an existing asset root.
        Get-ChildItem -LiteralPath $assets | Copy-Item -Destination $runtime -Recurse -Force
    } else {
        Move-Item -LiteralPath $assets -Destination $runtime
    }
    Write-Host "Verified Origins assets staged in $runtime. See $reports/asset-coverage.json"
} finally {
    $env:PATH = $oldPath
    if (Test-Path -LiteralPath $stage) {
        $resolved = (Resolve-Path -LiteralPath $stage).Path
        if ((Split-Path $resolved -Parent) -ne $extracted) { throw "Unexpected staging path $resolved" }
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}
