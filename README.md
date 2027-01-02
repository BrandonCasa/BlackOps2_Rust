# Origins

A Rust recreation of **Black Ops II Zombies: Origins** for Windows x64 / Vulkan.
The development target is **Renzora r1-alpha8**. The Origins Runtime plugin
runs the game systems in Renzora's app, on its Bevy fork. The old standalone
host remains available for comparisons during the migration.

## Features

- Survival rounds, zombie AI, Panzer, combat, points, perks, power-ups, and revives.
- Wall buys, Mystery Box, Pack-a-Punch, weapons, equipment, and buildables.
- Generators, tank, robots, digging, portals, staffs, upgrades, and quest systems.
- Native materials, lighting, shadows, weather, effects, audio, cinematics, and HUD.
- Remappable keyboard and mouse controls, gamepad support, optional DLSS, profiling, and scripted gameplay validation.

See [validation progress](tools/ee_validator/README.md) for tested gameplay checkpoints.

## Setup

Install Git, PowerShell 7, Rust via rustup, and Visual Studio's C++ build tools
with the Windows SDK. The repository pins Rust **1.99.0** for the build tool
and standalone host. Renzora's workspace selects **1.100.0** through rustup.

The build also needs **DLSS SDK 310.9.1**, **Vulkan SDK**, and **LLVM/Clang**.
Set their locations in your Visual Studio Developer PowerShell:

```powershell
$env:DLSS_SDK = 'C:\SDKs\DLSS-310.9.1'
$env:VULKAN_SDK = 'C:\VulkanSDK\<version>'
$env:LIBCLANG_PATH = 'C:\Program Files\LLVM\bin'

git clone --recurse-submodules https://github.com/BrandonCasa/BlackOps2_Rust.git
cd BlackOps2_Rust
```

For an existing checkout: `git pull --ff-only`, then `git submodule update --init --recursive`.

## Assets

Use PowerShell 7 on Windows x64 with your own English Steam installation of
**BO2 Zombies + Origins/Apocalypse**. Run the exporter from the checkout root.
Point `-GameDir` at the folder containing `zone`, `sound` and `video`.

```powershell
pwsh -File tools/export_assets.ps1 -GameDir 'D:\SteamLibrary\steamapps\common\Call of Duty Black Ops II'
```

Omit `-GameDir` for the default Steam library under `C:\Program Files (x86)`.
The first run needs internet access to set up the export tools locally in
`target/tools`, including Python, Node.js, 7-Zip and the cinematic player.

The exporter reads the installed fastfiles, image packs, sound banks and videos.
It stages the tracked gameplay data and HUD, resolves the FX catalog against the
installed zones, and checks the translated shaders against the renderer.
Each map builds in an empty staging directory and passes its coverage checks
before publication to `target/assets`. See `target/reports/asset-coverage.json`
for Origins and `target/reports/<map>/asset-coverage.json` for other maps.
Run the same command again after cleaning `target`. Game files stay local.

### Parallel export and timing

The exporter runs independent maps and stages together. It defaults to at most
eight workers, limited by logical CPU count and one worker per 4 GiB of RAM.
Use `-Jobs 1` to run serially or lower the worker count if the disk is saturated
or memory is tight. Concurrent maps each need space for a temporary export.
The same worker limit applies to multiplayer server exports.

With all DLC installed, this exports the four Zombies maps and 31 multiplayer maps.
`-Map all` alone selects only Zombies. Omitting `-Map` still selects Origins.

```powershell
./tools/export_assets.ps1 -GameDir $GameDir -Map all,mp -Jobs 6
```

After a successful client export, `target/reports/export-timing.json` records
the map list, worker count, elapsed seconds after tool setup and individual
stage durations. Stages overlap, so use `elapsed_seconds` for total export time.
For a before/after comparison, time the same selection with `Measure-Command`
in separate checkouts on the same machine. Start both with tools installed,
empty asset and extraction directories, and no `-SkipOat`. Check each map's
coverage report. A 75% reduction means the new elapsed time is at most one
quarter of the original.

To compare just the image stage without installed game files, use the exporter's
Python and SDK with an older checkout. The benchmark generates iPak inputs and
checks every DDS checksum and image report against the serial baseline.

```powershell
./target/tools/python-3.13.9/tools/python.exe tools/benchmark_images.py --baseline ../baseline/tools --maps 31 --jobs 4
```

### Standalone menu and multiplayer

Use your local English multiplayer installation with the same exporter.
Choose an installed zone such as `mp_nuketown_2020` or select `mp` for the full set, including DLC.
Even a single client map uses Carrier (`zone/all/mp_carrier.ff`) for shared objective models
and the English multiplayer localization files in `zone/english` for the arsenal.
A dedicated server can use `-GameplayOnly` to prepare collision and match data.

```powershell
./tools/export_assets.ps1 -Map mp_nuketown_2020
cargo run --locked --features dev-tools -- --menu
cargo run --locked --features dev-tools -- --mp --map mp_nuketown_2020 --mode tdm --bots 7
```

Running the standalone game without arguments opens the main menu.
Use `--map origins` for direct solo Zombies. A private Zombies host runs
networked survival. The existing solo route retains quest and cinematic systems.

See [menu controls and profiles](docs/multiplayer-menu.md),
[dedicated hosts and LAN matchmaking](docs/network.md) and
[BRP gameplay checks](tools/mp_validator/README.md).
Each multiplayer map has a reference catalog in `gameplay/multiplayer/<zone>/shader_modules.json`.
Entries point to shared WESL in `src/rendering/maps` or record the SHA-256 of a
local shader body without its common header. The exporter checks both the header
and the body. Normal exports never rewrite the reference catalog. After reviewing
an intentional shader change, refresh a staged map with
`python tools/track_map_shaders.py --multiplayer mp_raid --write`.
Re-export older client maps that use material cubemaps, water refraction or screen
distortion, including Hijacked and Plaza. The client needs the updated texture
bindings and shaders. A gameplay-only export leaves graphics metadata unchanged.

### Gamepad controls

The standalone game uses one controller alongside the keyboard and mouse.
Center the sticks after connecting a pad or returning to the window. The right
stick shares sensitivity, aim sensitivity and vertical inversion with the mouse.
The table uses Xbox button names. Keyboard rebinding leaves these buttons unchanged.

| Control | Action |
| --- | --- |
| Left stick / right stick | Move / look |
| Press left stick / right stick | Sprint / melee |
| LT / RT | Aim / fire, or fire the left / right weapon when dual wielding |
| LB / RB | Tactical / lethal equipment |
| A / B | Jump / crouch |
| X / Y | Reload / cycle weapon |
| D-pad up / down | Interact / prone or dive |
| D-pad left / right | Mine / buildable, or first / second scorestreak |
| Hold View and press D-pad left / right | Drone or third scorestreak / alternate weapon function |
| View | Scoreboard |
| Menu | Pause solo play or open the multiplayer match menu |

Use the D-pad to navigate menus, A to select and B to go back. LB and RB
switch tabs in solo settings. Text entry and keyboard rebinding still use
the keyboard or mouse.

### Dead Air

Dead Air is a solo survival map set on an offshore pirate radio station.
It uses the full Origins client export for the cast, animations, audio and
native rendering inputs. No separate map export is needed. Choose **Dead Air**
under **Zombies → Map**, then **Play Solo**, or launch it directly.

```powershell
cargo run --locked -- --map deadair
```

- The deck starts powered. The M14 wall buy is on the left as you approach
  the tower. Pack-a-Punch is on the back of the tower.
- Follow the amber signs uphill to the Orpheum or the green signs downhill
  to Ward 09. Each building has a central aisle, two side exits and a route
  around the outside. Look for the M1927 behind the theatre and the Galil
  behind the ward. Both rear yards can host the Mystery Box.
- Find the Relay-9 at Turbine and the Siren at Sonar or roll the Mystery Box.
  Drop a Siren beacon to draw a crowd, then shoot the beacon with the Relay-9
  to detonate it early for double damage. Pack-a-Punch turns the Relay-9 into
  Nine Lives and the Siren into Last Broadcast.
- Take either ramp behind spawn up to the stern gallery. Buy Undertow at the
  torpedo rack to pull enemies into a crushing vortex. Electrify it with
  Relay-9 or upgrade it to Maelstrom for a wider reach.
- Look for a glowing fuse on the bow railing near Uplink. Follow the
  floor arrows behind the theatre and ward to find two more at the rails.
  Recover them to power the Pulse console on the gallery. It fires three
  electrical sweeps and recharges at the start of each round.
- Kill five zombies inside each of the three amber relay rings in any order.
  Hold Interact at the tower console to go on air. Score nine kills inside
  the red ring during the rush to earn 3,750 points and the Arc Shield.
  The shield automatically stuns nearby enemies. Five kills recharge it.
- Return to the tower to summon the Jammer. Get clear of the pink rings
  before lightning strikes. Below half health, the Jammer sprints and
  targets three locations at once. Each win awards 2,500 points and boosts
  weapon damage by 15% for the session, up to 75%.
- Open the scoreboard for quest instructions and fuse progress.

See the [Station 09 field guide](docs/dead-air/README.md) for the deck
layout, offscreen Vulkan captures and a close look at the weapon models.

### TranZit, Die Rise and Buried

Export one or more installed maps with PowerShell 7. Origins stays the default.

```powershell
./tools/export_assets.ps1 -Map tranzit,dierise,buried
cargo origins stage --map dierise
cargo run --locked --features dev-tools -- --map dierise
```

Use the same map names in each command. Each export has its own directory in
`target/assets/levels` and report in `target/reports/<map>/asset-coverage.json`.
Use `-GameplayOnly` after a full export to refresh gameplay data and SVGs.

The material and effects shaders for these maps live in `src/rendering/maps`.
`gameplay/<map>/shader_modules.json` maps each material family to a WESL program.
Programs with identical source share a file. Each runtime file gets the common
renderer declarations from `tools/map_shaders.py` before its program body.
The exporter compares the generated code and effects bindings with Git.
After changing the translator, regenerate all three sets with `tools/map_shaders.py`
and refresh the tracked programs with `python tools/track_map_shaders.py --write`.
Run it without `--write` to check the three staged sets. For a staged multiplayer
map, use `python tools/track_map_shaders.py --multiplayer mp_raid` with its zone name.

After changing shared shader declarations or tracked programs, run a full export
for any maps already staged. `-GameplayOnly` leaves the graphics files unchanged.

### Testing from the checkout

After [setup](#setup), run these checks from the repository root. The standalone
library uses the checked-in gameplay fixtures. The build-tool suite covers asset
staging and editor setup. Both can run without a local game export.

```powershell
cargo test --locked --lib --features dev-tools
cargo test --locked --manifest-path tools/origins/Cargo.toml
cargo test --locked --no-default-features --test shaders -- --include-ignored
python -m unittest discover -s tools
python -m unittest discover -s tools/ee_validator
python -m unittest discover -s tools/mp_validator
```

`--include-ignored` on the shader suite compiles the full tracked catalog.
With all four Zombies maps exported, run the library command with
`-- --ignored load_each_zombie_world` appended to check each world's lighting
and brush data. The Python checks for exported world and arsenal files skip
automatically when those files are absent.

For end-to-end checks without exports, build the standalone executable and run
the [arena scenarios](tools/mp_validator/README.md). These use a generated floor
and loopback clients. Each run writes `results.json` in a timestamped directory
under `target/reports/mp/`.

```powershell
cargo build --locked --features dev-tools --bin origins
python tools/mp_validator/runner.py --arena
```

To run a complete assisted route on an exported map, use the same build.

```powershell
python tools/ee_validator/run.py --map dierise --side maxis --until finale --background --quit
```

Choose `maxis` or `richtofen`. Add `--renderer original`, `balanced`, `quality` or
`ultra` to require a specific renderer. Add `--profile <test-save-path>` to
carry Navcards and tower progress between test sessions. Otherwise each run
gets a separate save. The route uses assisted travel, loadouts, points and
invulnerability and reports the completed interactions and milestones.
See the [BRP guide](tools/ee_validator/README.md) for the five-visit linked
campaign, moving machines, survival rounds and renderer checks.

### HUD artwork

Edit the SVGs in `gameplay/origins/ui/`. The UI entries in `game.json` and
`weapons.json` choose the source for each image. Keep illustrations, photographic
overlays and texture masks on their original paths when drawing them as shapes
would lose detail. The rangefinder uses a separate two-state SVG atlas.

Renzora loads SVGs through its built-in loader. `cargo origins stage` writes
the adjacent `.svg.toml` settings for raster size, alpha and mip levels.
Author outlines with a viewBox and explicit dimensions.
Use paths for lettering and keep the font atlas aligned to its 512 × 1024 design
grid. Run `cargo origins test hud::svg` to render and
check the set. For a custom asset root, copy `ui/`, `game.json` and `weapons.json`
together from `target/assets/` after building.

## Build and run with Renzora

After exporting the game, run `cargo origins play` at the repository root.
Use `cargo origins editor` to open the same project in the editor. Play starts
the game in a separate Renzora process. The focused perspective viewport
draws the level with the game's Rust renderer. It reads the same graphics
settings and uses the same world and model shaders, lighting, sky, water,
map effects and film passes. The editor controls the camera and viewport
resolution. The player, weapon, HUD and scripted events start in Play.
Hide **Origins level** to work with just the authored scene objects.
Other views, including orthographic views, keep Renzora's regular renderer.
Renzora's grid can be visible through the broken roof at spawn. Use
**Ctrl+G** in the viewport to toggle the grid when comparing lighting.

Ray tracing defaults to **Off**. Select the level in the hierarchy and open
**Origins Preview**. **Active RT** shows what the viewport is using.
**Preview RT** defaults to **Follow game**, which includes any quality you
saved in the game. **Scene Play RT** shows what Play Current Scene will use.
Choose Off, Balanced, Quality or Ultra on supported
hardware and click **Play Current Scene** to compare. Restart the editor
to change the viewport's ray tracing mode. Brightness updates live.
These preferences stay local to the project. **Reset Preview** returns to
the game's settings. **Play Game** uses the normal game settings.

For a one-launch override in PowerShell, run
`cmd /c "set ORIGINS_RENDERER=quality&& cargo origins editor"`.
This takes precedence over the inspector. Use `original` for Off, or
`balanced`, `quality` or `ultra`.

### Editing a Zombies level

The first map opens the **Origins** workspace from **Scene**. Hierarchy and
Assets share the left column. The full-height viewport shares the center with
Game, and Inspector, History and Console share the right column. Switch back
to **Scene** for your saved layout. Renzora resets plugin layouts on restart.

1. Create an empty scene and choose **Origins Zombies** in the hierarchy.
   Save it in `scenes/`. To start from your existing edits, use **Save As**
   on the open map. Keep one level entity and one default camera.
   Select a prop or a surface in the perspective viewport, or expand
   the level in the hierarchy and search by model or material name.
   The number after the name is its
   index in the original level. The **Map Mesh** inspector shows the source
   kind and index even after a rename.
2. Use **W**, **E** and **R** for move, rotate and scale. The gizmo acts on
   the whole prop across detail levels, or on a single world surface around
   its centre. The hierarchy eye hides it while editing. Play follows
   Renzora's `editor_hidden_in_game` project setting for the eye. Set
   **Visibility** to Hidden for an object that should be hidden in both.
   Duplicate a prop or surface to make an independent copy.
   **Reset local pose** returns its transform to the
   source values relative to the current parent. Use **Ctrl+Z** to undo.
   To recover a deleted original after reopening the map, select the level,
   choose the source under **Deleted Meshes** and click **Restore from export**.
   This brings back the exported object. Use Undo to recover earlier edits.
3. The flag button at the bottom of the hierarchy selects `player_start` and
   moves the viewport to it. Move the marker to set the starting position
   at the player's feet. Rotate around Y to set the starting direction.
   **Player Start** shows the world coordinates, heading and whether the
   player can stand there. A blocked, invalid or ambiguous start falls back
   to the exported spawn in Play. **Reset from export** restores the flag.
4. Select **Edit zombie paths** to edit walk nodes and their connections.
   See the [path editing guide](docs/renzora-navigation.md) for how to add
   routes, move points and check which directions zombies can follow.
5. From the arrow beside **Play**, choose **Play Current Scene** to test the
   open scene without the intro. **Play Game** starts the boot scene with
   the cinematic. Both save before launching. An untitled map opens Save As.
   Cancel the dialog to keep editing. With the live link active, Play Current
   Scene keeps settings changes and achievements in memory for that session.
   Play Game uses your normal profile. The game runs in a separate
   process embedded in the **Game** panel on Windows by default. **Stop**
   restores the editing layout. **Simulate** waits for map collision and
   runs editor physics. Use Play for the player, zombies and scripts.
   A scene without a level marker runs as an ordinary Renzora scene when
   you choose **Play Current Scene**.

The level expands from the local export. The scene stores edited placements,
their groups, deletions, the player start and changes to zombie paths.
It does not copy the triangle data. Keep the same source level when sharing
edits. The exported collision, navigation, lightmaps, triggers and quest
logic are separate data. Moving a visual mesh leaves the original collision
in place. For a new static obstacle, select the moved object or copy and
choose **Map Mesh → Add mesh collider**. A mesh shape uses the object's
geometry. Use a primitive or a convex shape for a dynamic body.
**Show simulated shapes** compares the selected mesh with its original
location. Blue outlines the original bounds. White shows simulated shapes.
Amber shows nearby triangles from the shared collision mesh. The editor
limits this overlay on dense surfaces. Hiding a mesh leaves its collider
active. Avoid a rotated collider under nonuniform parent scale because
the physics shape cannot follow shear.
Use separate collision layers for triggers so weapon and spawn checks
don't treat them as solid obstacles. A variation still uses Origins
gameplay and the Origins export.

The scene directory links back to `renzora/scenes`. Editor changes to
`target/assets/project.toml` stay local until copied into `renzora/project.toml`.

| Command | Purpose |
| --- | --- |
| `cargo origins prepare` | Fetch the pinned alpha8 source in `target/renzora`, register the plugin and check workspace wiring. |
| `cargo origins check` | Type-check the Rust game and its tests against Renzora. |
| `cargo origins test` | Run the runtime and editor plugins' Rust tests. Append a test name to filter. |
| `cargo origins smoke` | Run the exported level through the opening cinematic and capture gameplay with Renzora's profiler. |
| `cargo origins stage` | Refresh authored data and link the scene directory into `target/assets`. |
| `cargo origins dist` | Build the editor and game host with `cargo renzora dist` and stage the DLSS libraries. |
| `cargo origins play` or `cargo origins editor` | Prepare, stage, build and launch. Additional arguments go to Renzora. |

The first build needs internet access, Git, Windows' curl and tar, and space
for a full engine build. The plugin is compiled into this distribution.
To reuse it after a build and stage, run
`target\renzora\dist\windows-x64\renzora.exe --no-editor --project target\assets`.
Use the loose project for now. Some of the game loaders and the cinematic
player still need real files on disk, so packing everything in an rpak is
unsupported.

The smoke test takes about four minutes after compilation. Leave it running
until the game exits. It checks that Origins enters gameplay, the profiler
records frames and `target/origins-smoke-*/end.png` shows a visible image.
Inspect the image for the level, weapon and HUD. The log and capture stay local.

### Developing the runtime

- Follow Renzora's [workspace plugin guide](https://renzora.com/docs/r1-alpha8/extending/plugins).
  The manifest is `renzora/renzora_origins/Cargo.toml`. Its `src` and `gameplay`
  directories are junctions back to this checkout. Edit the originals. The
  build tool runs `cargo renzora sync` and checks the generated plugin list and the Bevy dependency
  with `cargo renzora sync --check` and `cargo renzora check-bevy`.
- Both hosts configure Vulkan and glTF in `src/lib.rs` before renderer creation.
  `src/renzora.rs` selects the Origins project and installs the same 60 Hz game
  systems as the standalone host. The editor can load a scene without running a match.
  The renderer attaches to the default scene camera in `renzora/scenes/origins.bsn`.
- Give new gameplay entities a Bevy `Name`. Alpha8 removes unnamed transforms
  after two frames. The runtime labels late-loaded model roots and uses
  `HideInHierarchy` for internal helpers, leaving named bones intact.
- Renzora owns the audio device. The room mixer submits stereo samples through
  its feed API. Keep `physics.backend_3d = "avian3d"` in the Origins project.
  Renzora's [backend interface](https://renzora.com/docs/r1-alpha8/extending/physics-backends)
  connects editor bodies, queries and commands to the game's simulation.
  The ragdoll solver needs to adjust impulses between substeps and restitution.
- `renzora/engine.patch` contains host setup and editor viewport fixes.
  `vendor.patch` adapts the locked Avian dependencies and the project's Vulkan
  DLSS code to alpha8. `lock.patch` pins the resulting engine dependency graph.
  The build tool checks the engine revision and crate checksums. On an update
  it uses the previous patches to apply the difference to the pinned engine.
  If a local change overlaps, review the reported files in `target/renzora`.
  Changes made only in that checkout won't travel with a pull request.
- The [live editor smoke test](tools/origins/tests/README.md) uses the
  optional MCP plugin and a disposable copy of the project. Keep the
  tracked scenes out of that test.

## Standalone reference build

Run these from the repository root after configuring the SDK paths:

| | Build | Run existing build |
| --- | --- | --- |
| Dev | `cargo build --features dev-tools --locked` | `pwsh -File tools/run.ps1 -Profile dev` |
| Release | `cargo build --release --locked` | `pwsh -File tools/run.ps1 -Profile release` |

Executables are `target/debug/origins.exe` and `target/release/origins.exe`.
Both use `target/assets`. Override it with `origins.exe --asset-root 'D:\Origins\assets'`.
Release builds reject `dev-tools` and profiling features.

The build copies `nvngx_dlss.dll` beside the executable. Neural Rendering additionally
needs `nvngx_dlssnr.dll` there or an `ORIGINS_DLSS_NR_DLL` path; F11 toggles it.
See [DLL compatibility](vendor/bevy/crates/bevy_anti_alias/src/dlss/NEURAL_RENDERING.md).
Cinematics need `<asset-root>/../tools/mpv/mpv.exe`, staged by the exporter.

## Developer reference

| Path | Purpose |
| --- | --- |
| `renzora/`, `src/renzora.rs`, `src/renzora/` | Renzora project, runtime and physics integration. |
| `tools/origins/` | Rust implementation of `cargo origins`. |
| `src/lib.rs`, `src/gameplay.rs` | Plugins, states, gameplay scheduling. |
| `gameplay/origins/` | Authored definitions and source values. |
| `src/origins/`, `src/assets.rs` | Source bindings, loading, collision. |
| `src/rendering/`, `src/native_fx/` | Rendering and effects. |
| Other `src/` modules | Each gameplay system and its state. |
| `tools/` | Export, launch, and validation. |
| `vendor/bevy/` | Pinned engine fork; [dependency workflow](vendor/README.md). |

```powershell
cargo fmt --all -- --check
cargo check --features dev-tools --locked
python tools/ee_validator/run.py --build --until foundation
```

Read [AGENTS.md](AGENTS.md) before contributing. Profiling features:
`profile-tracy`, `profile-tracy-memory`, `profile-chrome` (dev profile only).

- **Logs:** `logs/origins-*.log` beside the executable; export errors in `target/reports`.
- **Settings:** `%LOCALAPPDATA%\Origins\settings.json`. Controls can be remapped in-game.
- **Controls:** WASD move, Shift sprint, Space jump, C crouch, Ctrl prone, mouse fire/aim,
  R reload, F interact, V melee, Q/wheel switch weapon, G/T equipment, Esc pause.
- **Build errors:** check SDK paths and the VS developer shell; initialize submodules for missing Bevy paths.
- **Missing assets:** inspect export reports. Rebuilding Rust does not regenerate extracted content.

### Graphics

The first standalone launch after this lighting update resets Graphics once.
Controls, ADS sensitivity and audio carry over. Later launches and future
builds keep any new graphics choices. The defaults request Quality ray tracing,
DLSS Quality and Ray Reconstruction on supported hardware. The renderer falls
back to raster lighting when the required ray features are unavailable.
Restart the game after changing the renderer or DLSS mode.

In **Settings → Graphics**, contact shadows, emissive lighting, convolution
bloom and lighting stability update during play. The defaults enable both
lighting effects and set bloom and stability to 100%. Bloom can be disabled.
Stability adjusts how long traced illumination is retained. All three levels
keep the lighting filter active, including at native resolution with DLSS off.

## Development approach

The gameplay implementation follows a **clean-room rewrite** approach: original
Rust engineering, assisted by AI, aimed at reproducing functional behavior in a
new Bevy/Avian runtime. The project supports compatibility with locally supplied
game data; original game assets remain separate and retain their own rights.

The project's position is grounded in the distinction between independently
implemented functionality and protected expression recognized by
[17 U.S.C. §102(b)](https://uscode.house.gov/us/usc/119-118/t17/s102/), and, where
applicable, the interoperability provisions of
[§1201(f)](https://uscode.house.gov/us/usc/119-118/t17/s1201/).
Application of these principles depends on the relevant facts and statutory conditions.

## License

Copyright (c) 2026 BrandonCasa and contributors. Original project code is licensed
under [GPL-3.0-only](LICENSE). Third-party code, tools, SDKs, and game assets retain
their own terms. Unofficial project; not affiliated with Activision or Treyarch.
