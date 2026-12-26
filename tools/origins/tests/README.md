# Test the live Renzora editor

These ignored Rust tests drive the official MCP Server on
`http://127.0.0.1:47800/mcp`. The Play test checks the full hierarchy, moves one model
and one world surface, saves, and verifies both source IDs in the BSN. It
chooses **Play Current Scene**, waits for the game to acknowledge both edits
and enter gameplay, checks the rendered game frames and stops it. It then
undoes both moves, checks the original transforms, verifies that a second
save contains zero mesh overrides, and plays the restored scene again.
Each Stop must return to the original workspace with the same number of
visible viewport panels.

## Make a disposable project

Follow the [Windows prerequisites and asset export](../../../README.md).
Run these commands from the repository root in PowerShell 7. The lab shares
the exported asset data to keep disk use low. The commands give it separate
editor settings, player saves and scene files. Use fresh shells for these
tests and close them afterwards to drop the environment overrides.
**Never point the test at `target/assets`**. Its `scenes`
directory links back to your working tree.

```powershell
cargo origins stage
cargo origins dist

$ErrorActionPreference = 'Stop'
$assets = (Resolve-Path -LiteralPath target/assets).Path
$lab = Join-Path $PWD 'target/editor-lab'
if (Test-Path -LiteralPath $lab) { throw 'Use a fresh lab folder' }
New-Item -ItemType Directory -Path "$lab/scenes" | Out-Null
Copy-Item -LiteralPath renzora/project.toml -Destination $lab
git show HEAD:renzora/scenes/origins.bsn |
    Set-Content -LiteralPath "$lab/scenes/origins.bsn" -Encoding utf8
foreach ($item in Get-ChildItem -LiteralPath $assets) {
    $dest = Join-Path $lab $item.Name
    if ($item.PSIsContainer -and $item.Name -notin 'scenes','plugins','scripts','.cache','.renzora') {
        New-Item -ItemType Junction -Path $dest -Target $item.FullName | Out-Null
    } elseif ($item.Extension -in '.json','.glb') {
        New-Item -ItemType HardLink -Path $dest -Target $item.FullName | Out-Null
    }
}

# Play Game uses the current player profile. Keep it inside the lab.
$env:HOME = Join-Path $PWD 'target/editor-lab-home'
$env:LOCALAPPDATA = Join-Path $env:HOME 'AppData/Local'
$env:APPDATA = Join-Path $env:HOME 'AppData/Roaming'
New-Item -ItemType Directory -Force -Path $env:LOCALAPPDATA, $env:APPDATA | Out-Null
$env:RUST_LOG = 'warn,renzora_origins=info'
& .\target\renzora\dist\windows-x64\renzora.exe --project $lab
```

## Enable MCP for this lab

If MCP is absent, install Renzora's **MCP Server** from the Marketplace
in the lab. Leave **Use in all projects** unchecked. For the exact version
used here, install the [official 1.9.0 source folder](https://github.com/renzora/plugins/tree/f1426cdee39ea8f66b8ee1858105712edae806f6/mcp)
through **File > Install Plugin**. Follow the
[alpha8 native plugin instructions](https://renzora.com/docs/r1-alpha8/extending/native-plugins)
for trust and restart. The editor builds the plugin with its SDK.
The plugin listens on loopback without a login. Local clients can control
the open editor. Check that the status bar says **MCP 47800** and no other
editor owns the port.

Open only **scenes/origins.bsn** in the lab and wait for the map to load.
Use the English UI, leave the **origins** document name visible in the
top bar and enable **Embed Game in Editor**. Select **Viewport** beside
**Game** to exercise viewport restoration. The test leaves your tab choice
alone, so a run that starts with zero visible viewports can only verify that
they stay hidden. Keep the editor visible and idle.

## Run the Play test

In another PowerShell window at the repository root, set the lab path to
confirm that these scene files can be edited. The tests check the project
path, boot scene, switcher title and lab scene path before editing. They
read the lab's entry in `~/.renzora/settings.toml` because the switcher
only shows a file name. If the path check fails on first launch, select
**scenes/origins.bsn** in the scene switcher so alpha8 records that path.
Keep other scene tabs closed and avoid nested scenes, since saving a host
scene can also write its instances back to their source files.

```powershell
# The editor and tests must read the same per-user settings.
$env:HOME = (Resolve-Path -LiteralPath target/editor-lab-home).Path
$env:ORIGINS_MCP_LAB = (Resolve-Path -LiteralPath target/editor-lab).Path
$env:ORIGINS_MCP_EVIDENCE = '1'
cargo test --locked --manifest-path tools/origins/Cargo.toml --test renzora_editor -- --ignored --nocapture
```

## Read the Play result

Each run needs fresh console acknowledgements, the embedded session's Stop
and Restart controls, and two consecutive visible frames from
**game_screenshot**. Only the game's Live Link image is requested.
Up to twelve samples 750 ms apart allow for presentation to catch up. Each
black frame is logged, including the ones seen during a cold start. The
test samples 2,400 points away from the HUD. On a 0–255 luma scale it
requires a median of at least 8, a 90th percentile of at least 32, and a
spread of at least 16 between the 10th and 90th percentiles. At least four
of sixteen tiles must have 10% of samples at 32 or higher.
The `cargo origins smoke` check uses the same thresholds for
the profiler's final `end.png`. It also checks the gameplay transition in
`runtime.log` and requires at least one recorded game frame in `run.json`.

The log prints these numbers for every frame. With evidence enabled,
`target/origins-editor-<timestamp>` also contains the BSN snapshots,
`edited-*.png`, `replay-*.png`, and each run's console and frame logs.
Omit `ORIGINS_MCP_EVIDENCE` to keep captures in memory only. The thresholds
flag blank, flat and very dark images. Inspect the PNGs to assess lighting,
HUD placement and geometry. The editor stays open after the test.

## Check the opening movie visually

In the lab, press the main **Play** button to start **Play Game**. The
automated test uses **Play Current Scene**, which skips the movie. Live
Link captures the game's render target and cannot show mpv's child window
or confirm that the game window appeared on the desktop.

1. Watch the Game panel during startup. Check for the opening movie with
   synchronized sound inside the panel. **Loading Origins…** may appear
   briefly behind it.
2. When the skip prompt appears, press **Space**. Confirm that Round 1
   appears, the loading label is gone and game controls respond.
3. Click **Stop**. Check that the movie and game audio stop and the original
   workspace returns. Start **Play Game** again and stop during the movie
   to check early cancellation.

## Test zombie path editing separately

Use the same disposable project and environment variables. Run one test at
a time. Show one 3D **Viewport** with the **Edit zombie paths** button
visible and the tool switched off. Start with no path or mesh edits.

```powershell
cargo test --locked --manifest-path tools/origins/Cargo.toml --test renzora_navigation -- --ignored --nocapture
```

The test opens the tool, selects native node 2206 and clicks the floor to
extend its path both ways. It checks the saved waypoint, anchor and both
directed links through Undo and Redo. It then starts **Play Current Scene**,
requires the game to report one new node and two directed links, samples
two visible frames and stops. A final Undo restores the graph. It leaves the lab camera
pointed at the floor. With evidence enabled, compare `paths-extended.bsn`
and `paths-redone.bsn` with `paths-undone.bsn` and `paths-restored.bsn`.
Only the first pair should contain `origins::ZombiePaths`.

To diagnose picking, look for **Ready to edit zombie paths** in the
**Zombie paths** console entries. With the tool active, call MCP `set_view`
with `eye` set to `[69.9008,-7.72087,-140.8016]` and `target` set to
`[68.2752,-8.232648,-136.5504]`. Click the green marker in the viewport
center, choose **Extend both ways**, change only `target` to
`[69.9,-9.011,-136.55]` and click the center again. Expect **Extend zombie
path** and `node.editor.000001` in the console. Undo the edit before saving.

## Reset the lab

To reset after an interrupted run, close the lab editor, rename the
`target/editor-lab` folder in Explorer and repeat setup. Keep the exported
assets intact. Disable MCP in **Settings > Editor > Plugins** when finished.
