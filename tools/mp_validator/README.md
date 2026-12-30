# Multiplayer BRP gameplay checks

Build the standalone executable with dev tools, then run the checks from the checkout root.
The runner checks the game's process ID before driving it. Rebuild older executables if
the state check reports a different process or an outdated build.
Use game data exported locally for the map under test. The menu and render checks use Vulkan.
Graphical checks open a visible 1600 × 900 window by default. Use `--background` to hide it.
Dedicated servers and headless clients have no game window. The Nuketown render check uses Pillow to compare player and weapon pixels from the same camera before and after a weapon swap and an opponent entering the scene.

Pass `--graphical-clients` to give every admitted player in network and co-op tests
a renderer, including both players in two-client tests. This requires exported levels.
Dedicated hosts continue to run without a renderer.

```powershell
cargo build --locked --features dev-tools --bin origins
python tools/mp_validator/runner.py --suite menu
python tools/mp_validator/runner.py --suite maps render --map mp_nuketown_2020 mp_raid
python tools/mp_validator/runner.py --suite combat arsenal modes network
python tools/mp_validator/runner.py --suite zombies coop_doors coop_render --map origins --graphical-clients
```

To test the headless game without exported data, run
`python tools/mp_validator/runner.py --arena`. This runs combat, arsenal, modes,
network, zombies and coop_doors against the real executable on a generated floor.
Use `--arena --suite network` for the multiplayer host and client checks or
`--arena --suite zombies coop_doors` for co-op.

Each arena lives under the report folder and every result records its arena name.
The multiplayer fixture uses the Nuketown zone ID for scripted placements.
Co-op uses the checked-in Origins rules, weapons and doors with synthetic spawns
and no exported weapon overrides. Map geometry, navigation, source bindings and
graphics require a local export. Arena runs reject `--map` and other suites.

The default run selects all suites. Use `--exe` to select a different dev-tools build,
`--log-dir` for a separate result folder or `--stop-on-failure` for a quick diagnosis.
Map filters use multiplayer zone IDs for multiplayer checks and Zombies names for survival.
For example, `--suite maps zombies --map mp_raid origins` checks Raid in multiplayer
and Origins in survival. Each selected map suite needs a matching filter.
The modes suite uses Nuketown and accepts `--mode tdm dom` to select scenarios.

| Suite | What the check exercises |
| --- | --- |
| `menu` | Menu navigation, loadout validation, settings, profile and intercepted launch requests |
| `maps` | Dedicated map loading, live players, collision, grounding and world bounds |
| `combat` | Player inputs, weapons, equipment, streaks and autonomous bot play |
| `arsenal` | Loadout and camo selection, firing, reloading and weapon changes |
| `modes` | Scoring, objectives, wins and match modifiers |
| `network` | Separate host and clients, discovery, controls, replicated weapon slots, slot reuse, bot replacement and late-join rejection |
| `render` | First-person weapon visibility, match overlays and rendered capture-the-flag objectives |
| `zombies` | A private survival server and two clients, including movement, combat and revives |
| `coop_doors` | Door purchases, late joins and a fresh session on Origins |
| `coop_render` | A graphical survival client connected to a dedicated server |

Each process uses a separate local profile and loopback BRP port. Test commands can pause the simulation,
submit inputs and advance fixed ticks. Use `ORIGINS_MP_MENU_IMAGES=1` to include menu captures.
The runner writes `results.json`, per-process logs, state snapshots and requested PNGs under
`target/reports/mp` by default. A failed check exits nonzero. A menu launch receipt verifies the
selected settings only. Use the appropriate match or network suite to exercise the game itself.
