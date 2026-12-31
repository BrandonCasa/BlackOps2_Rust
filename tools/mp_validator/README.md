# Multiplayer BRP gameplay checks

Build the standalone executable with dev tools, then run the checks from the checkout root.
The runner checks the game's process ID before driving it. Rebuild older executables if
the state check reports a different process or an outdated build.
Use game data exported locally for the map under test. The menu and render checks use Vulkan.
Graphical checks open a visible 1600 × 900 window by default. Use `--background` to hide it.
Dedicated servers and headless clients have no game window. The Nuketown render and dive
checks use Pillow to compare weapon and player pixels from the same camera.

Pass `--graphical-clients` to give every admitted player in network and co-op tests
a renderer, including both players in two-client tests. This requires exported levels.
Dedicated hosts continue to run without a renderer.

```powershell
cargo build --locked --features dev-tools --bin origins
python tools/mp_validator/runner.py --suite menu
python tools/mp_validator/runner.py --suite hud match_ui --asset-root target/assets
python tools/mp_validator/runner.py --suite maps render --map mp_nuketown_2020 mp_raid
python tools/mp_validator/runner.py --suite dive --asset-root target/assets
python tools/mp_validator/runner.py --suite mantle --asset-root target/assets
python tools/mp_validator/runner.py --suite mantle --map mp_raid
python tools/mp_validator/runner.py --suite render --map mp_raid --speed 20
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

The default run selects all suites except the opt-in `mantle` check.
Use `--exe` to select a different dev-tools build,
`--log-dir` for a separate result folder or `--stop-on-failure` for a quick diagnosis.
Map filters use multiplayer zone IDs for multiplayer checks and Zombies names for survival.
For example, `--suite maps zombies --map mp_raid origins` checks Raid in multiplayer
and Origins in survival. Each selected map suite needs a matching filter.
The modes suite uses Nuketown and accepts `--mode tdm dom` to select scenarios.

`--speed` accepts integers from 1 to 50 and defaults to 1. It changes virtual game time
for `menu` and the free-running `render-<map>` checks. The runner verifies acceleration
against the BRP speed before each accelerated check. Rendering, loading, and waits
for a fixed number of displayed frames still take real time. Network and co-op checks
keep their normal timing. Paused checks such as `dive`, `combat`, `render-weapons`,
`render-camo`, and `render-ctf` advance exact tick counts and keep their original timing.

| Suite | What the check exercises |
| --- | --- |
| `menu` | Menu navigation, loadout validation, settings, profile and intercepted launch requests |
| `hud` | Visible health, ammunition, reload, clock and score readouts during combat |
| `match_ui` | Visible scoreboard ranks and statistics, match clock under the pause menu, and next-spawn class selection |
| `maps` | Dedicated map loading, live players, collision, grounding and world bounds |
| `combat` | Player inputs, weapons, equipment, streaks and autonomous bot play |
| `arsenal` | Loadout and camo selection, firing, reloading and weapon changes |
| `modes` | Scoring, objectives, wins and match modifiers |
| `network` | Separate host and clients, discovery, controls, replicated weapon slots, slot reuse, bot replacement and late-join rejection |
| `render` | First-person weapon visibility, match overlays and rendered capture-the-flag objectives |
| `dive` | Two visible sprint-to-prone dives in opposite directions on Nuketown, with motion, slide, recovery and camera checks |
| `mantle` | Forward jumps onto high ledges on Nuketown, Raid and Carrier, plus a low ledge and two blocked approaches on Raid |
| `zombies` | A private survival server and two clients, including movement, combat and revives |
| `zombies_goo` | Two visible clients compare a Die Rise floor shot, movement, and live walker damage on a private dedicated host |
| `zombies_bench` | Two visible clients assemble a single Sliquifier, contest the claim and fire the claimed weapon |
| `coop_doors` | Door purchases, late joins and a fresh session on Origins |
| `coop_render` | A graphical survival client connected to a dedicated server |

Each process uses a separate local profile and loopback BRP port. Test commands can pause the simulation,
submit inputs and advance fixed ticks. Use `ORIGINS_MP_MENU_IMAGES=1` to include menu captures.
The runner writes `results.json`, per-process logs, state snapshots and requested PNGs under
`target/reports/mp` by default. A failed check exits nonzero. A menu launch receipt verifies the
selected settings only. Use the appropriate match or network suite to exercise the game itself.

Use a fresh report directory for `match_ui` so its local profile starts on Custom 1.
It holds the scoreboard through the local input resource, uses normal menu commands
to queue Custom 3, and checks the MP7 stays equipped until an enemy kill and respawn.
The test reads the Mk 48 label and ammunition before and after firing. Screenshots
and BRP snapshots are paired at paused ticks. It also lets the match clock run under
the open Match Menu. It does not exercise physical input devices.

Run `python tools/mp_validator/runner.py --suite zombies_goo --map dierise --asset-root target/assets --graphical-clients`
with Pillow and the local map export. The host stages supported positions and equips one
client with the Sliquifier. The clients send ordinary firing, sprint and release inputs.
The check compares a dry coast with both players crossing the same wet pool. It
records the single bolt in flight on the host, checks the shot, impact, and floor
effect on both clients and captures each teammate from the observer's view.
A pistol wound and Sliquifier kill must register on the same live walker.
See `zombies_goo/server/evidence.json` and each client's floor and crossing images.
Where available, playback counters measure dispatched effects across three additional
frames with the host paused. A null playback result means that build lacks counters.
The observer checks the Sliquifier's right-hand grip at rest and during the crossing.
The shaft must stay within 18 mm of the hand, the lever within 40 mm of the trigger
finger and the muzzle within one degree of its animated socket. Null grip records
in older builds provide no alignment evidence.

Switch to `--suite zombies_bench` to test acquisition. The host positions both clients
near supported pickups and the bench. Each client carries one part at a time. Both
must cancel a partial hold and complete two three-second installations together.
The check compares the bench in both clients' screenshots before and after the claim,
verifies a second claim fails and records a shot by the claimant. This route uses
no weapon grant. The host positions the players, so travel between parts remains
untested.

The combat suite stages players with BRP, then uses normal controls to test a match-ending
damage assist, two interceptions by a hacked Trophy and a third unblocked grenade, and
kill credit from an earned RC-XD. For smoke it releases the same bot in the same lane
before and after the cloud expires. The bot matches in Team Deathmatch, Kill Confirmed
and Domination run without placement or input overrides. Movement counts exclude respawns.
Domination checks both teams' captures and every five-second flag payout on exported
Nuketown. The synthetic arena lacks the map's Domination spawns and navigation, so it
skips that bot match. The separate `modes` suite stages players at the objectives.

Run `dive` and `mantle` in visible windows with a current dev-tools build, an active
playback device and effects volume above zero. The asset root must include the shared
`audio.json` and `sound/` export. Both suites record new local `movement_audio` events
for each approach. They check the expected alias, positive gain and the start of the
audio sink, allowing up to eight seconds for loading at each paused checkpoint.
This verifies engine playback. Judging audibility and the mix requires listening.

The two recorded dives share one initial placement and use scripted controls at
60 fixed ticks per second. It saves `dive/trace.json` and first-person screenshots for
sprint, entry, flight, landing, slide, prone and standing. The trace records collider
height and feet position separately. Each pass checks the MP7 hand animation weights
and seek times during entry, flight and slide. After recovery it isolates the weapon
pixels by hiding and restoring only the first-person model at the same paused tick.
Both directions must produce sprint footsteps, a dive launch and a landing in that order.
The check measures deceleration through 18 ticks of sliding and 6 ticks of recovery.
Separate placements test the sprint threshold at 15 and 16 ticks, aiming, releasing
sprint and reversing direction. Only uninterrupted forward sprinting for 16 ticks
qualifies in these cases. See `dive/entry.json` for each attempt and its outcome.
Use `--asset-root` to compare executables against the same exported assets. Reports
mark unavailable dive, hand or camera checks with `dive_flags: false`, `hand_clips: false`
or a null camera. Older builds without dive flags omit the timing measurements and
report `entry: null`. Movement audio telemetry is required in both builds.
The pixel comparison requires the new viewmodel command. These checks exercise gameplay
and rendering through BRP. Physical input and animation smoothness need separate testing.

The mantle check runs in visible, paused matches with exported maps and no bots.
It rejects `--background` and `--arena`. Use `--map` to select one or more of
`mp_nuketown_2020`, `mp_raid` and `mp_carrier`. Each approach places the player once,
then uses movement and a single jump press. The check measures the climb
on every fixed tick and releases forward at the end of the climb or after 40 ticks.
The player must finish standing on the measured ledge at 1.13 m, 1.42 m or 1.37 m
above the start, respectively. High ledges must trigger the mantle sound. On Raid the
low ledge must remain an ordinary jump, and the ceiling and player clip must block
the climb. All three require a jump sound. The full drop at the player clip also
requires a landing sound. Each `mantle-<map>` folder
contains a trace per approach and first-person PNGs with matching BRP snapshots
at the start, in the air and after settling. A second high climb tests the 60°
view limit in both directions and its release after landing in `view-limits.json`.
Raid also compares a forward jump from 57 cm and 64 cm away from the face with
a backward jump at the ledge in `reach.json`. This check requires `mantling` and
`camera_position` telemetry from a current dev-tools build.
