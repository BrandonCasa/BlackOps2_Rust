# Origins

A Rust recreation of **Black Ops II Zombies: Origins** using Bevy and Avian.
Windows x64 / Vulkan. Active development; full visual parity is complete.
Most gameplay systems are complete. Easter egg is fully playable end to end.

**How it works:** export your BO2 installation into `target/assets`, then run the
Rust game. Bevy handles the app, assets, and rendering; Avian handles physics;
gameplay plugins reproduce Origins mechanics on a 60 Hz fixed schedule.
The repository pins its Bevy fork in `vendor/bevy` and dependencies in `Cargo.lock`.

## Features

- Survival rounds, zombie AI, Panzer, combat, points, perks, power-ups, and revives.
- Wall buys, Mystery Box, Pack-a-Punch, weapons, equipment, and buildables.
- Generators, tank, robots, digging, portals, staffs, upgrades, and quest systems.
- Native materials, lighting, shadows, weather, effects, audio, cinematics, and HUD.
- Remappable controls, optional DLSS, profiling, and scripted gameplay validation.

See [validation progress](tools/ee_validator/README.md) for tested gameplay checkpoints.

## Setup

Install Git, PowerShell 7, Rust via rustup, and Visual Studio's C++ build tools
with the Windows SDK. `rust-toolchain.toml` pins Rust **1.99.0**.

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
It verifies the export before copying it into `target/assets`. See
`target/reports/asset-coverage.json` for counts and `target/reports` for stage logs.
Run the same command again after cleaning `target`. Game files stay local.

### HUD artwork

Edit the SVGs in `gameplay/origins/ui/`. The UI entries in `game.json` and
`weapons.json` choose the source for each image. Keep illustrations, photographic
overlays and texture masks on their original paths when drawing them as shapes
would lose detail. The rangefinder uses a separate two-state SVG atlas.

Bevy loads SVGs through resvg on demand and caches the resulting textures with
filtered mip levels. Author outlines with a viewBox and explicit dimensions.
Use paths for lettering and keep the font atlas aligned to its 512 × 1024 design
grid. Run `cargo test --locked --features dev-tools --lib hud::svg` to render and
check the set. For a custom asset root, copy `ui/`, `game.json` and `weapons.json`
together from `target/assets/` after building.

## Build and run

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
