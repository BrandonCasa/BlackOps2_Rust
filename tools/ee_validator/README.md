# Watchable Origins Easter egg run

```powershell
python tools/ee_validator/run.py --build --until finale
```

Run `python tools/ee_validator/run.py --until combat --speed 1` for two isolated
MCP/BRP checks in a fresh assisted match. The first tries to fire the Ballista
during and after the bolt cycle. The second tracks the same ragdoll through
at least half a meter of Wind Staff lift.

The runner defaults to 2x gameplay speed. Use `--speed 10` for 10x gameplay,
or select any whole-number speed from 1 through 10. Use `--speed 1` for normal speed.
Single stepping still advances one 1/60-second tick, including native client
physics, and the ending movie always plays at 1x.
Validator launches keep player settings and progression in the run's report folder.
Use `--profile` with a separate test save to carry Victis progress across maps.
Validator launches skip the loading intro movie. The default fullscreen run pauses
on focus loss. Use `--windowed` with `run.py` or `campaign.py` to watch a run
that continues when you switch to another app. Use `--background` to hide the window.
Both options silence desktop audio after mixing so combat checks still measure
weapon peaks. The runner heartbeat stays active.
Use `python tools/ee_validator/control.py abort` to stop
a hidden run and `python tools/ee_validator/control.py quit` to close its paused
game after inspection. A normal visible run also supports F12 to abort.
Walking holds forward continuously and steers toward each waypoint until arrival.
Blocked paths and simulation deadlines release the held controls and fail the run.
Combat queues trigger presses and releases at the equipped weapon's native fire
interval in simulation ticks, with no network round trip between shots.

The development-only bridge uses the normal input owner and physics. A normal
launch does not install it; builds without `dev-tools` exclude it.

### Play the linked Victis quests

With a dev-tools build and the three maps exported, run one campaign per side.

```powershell
python tools/ee_validator/campaign.py --side maxis --background
python tools/ee_validator/campaign.py --side richtofen --background
```

Each campaign starts with a new, isolated profile. The script plays TranZit, Die
Rise and Buried through their respective finales. It then returns to TranZit to
insert the Buried Navcard and to Buried for the red button, faction reward and
reset. Every visit starts a fresh game. Within a map the script checks the session
and tick sequence across all milestones. It passes the exact save written by
one game to the next, keeping the original files and per-visit evidence next to
`campaign.json`. A failed check stops the campaign.

For individual assisted matches use the following commands.

```powershell
python tools/ee_validator/run.py --map tranzit --side maxis --until finale --background --quit
python tools/ee_validator/run.py --map dierise --side richtofen --until finale --background --quit
python tools/ee_validator/run.py --map buried --side maxis --until finale --background --quit
python tools/ee_validator/run.py --map dierise --until combat --background --quit
python tools/ee_validator/run.py --map dierise --until stations --background --quit
python tools/ee_validator/run.py --map dierise --until ejection --speed 1 --background --quit
python tools/ee_validator/run.py --map buried --until combat --background --quit
python tools/ee_validator/run.py --map tranzit --until equipment --background --quit
python tools/ee_validator/run.py --map buried --until collectibles --background --quit
```

The Die Rise combat run leaves power off until round ten and checks the perfect
Jumping Jack reward. The stations run buys all six perks across a Quick Revive
and upgrades a weapon on a moving Pack-a-Punch machine. The ejection run
checks the three patched collision volumes, samples each exit before the
player falls and reenters the roof recess twice. The third ejection from
that recess must leave only the starting pistol. The Buried combat
route uses a powered Subsurface Resonator and plays through round 20 in the
maze. The TranZit equipment route covers ballistic blades, mines and lava.
Use `--until collectibles` on any of the three maps to test the three hidden
objects, one-time interaction and delayed activation. These routes use
assisted travel, points, ammunition, loadouts and invulnerability. They disable
protection for down and revive checks. They also select eligible spawns.
They do not measure ordinary route finding, balance or unassisted play.

### Check weapon rendering and ray noise

Use the asset exporter's Python environment for its existing Pillow installation.
These isolated matches save their graphics settings, profile, PNGs and measurements
inside the report directory. Each command launches one game and waits for shutdown.

```powershell
$python = "target/tools/python-3.13.9/tools/python.exe"
$options = @("tools/ee_validator/run.py", "--until", "rendering", "--speed", "1", "--background", "--quit")
foreach ($map in "tranzit", "dierise", "buried", "origins") {
    & $python @options --map $map --renderer balanced
    if ($LASTEXITCODE -ne 0) { throw "Native RT check failed on $map" }
    & $python @options --map $map --renderer balanced --dlss ultra_performance --ray-reconstruction
    if ($LASTEXITCODE -ne 0) { throw "Ray Reconstruction check failed on $map" }
}
```

Use `--renderer original` for raster or `--renderer balanced --dlss quality`
for Super Resolution without Ray Reconstruction. To check Ray Reconstruction
at native resolution, use `--dlss dlaa --ray-reconstruction`. The route checks completed
weapon material passes when scaling, the ray scene when enabled, and denoiser
selection. It holds the camera through idle, sight release and recovery on
the M14, SVU, Paralyzer or DSR 50. For the two sniper rifles it also checks
the scope mask and visible aperture while holding full aim. On Die Rise and
Buried it then equips the upgraded SVU, and on TranZit the upgraded Barrett.
It switches magnification without releasing aim and checks both masks and
the vertical fields of view corresponding to 15° and 35° at 4:3. Inspect the PNGs
alongside the reported mean one-pixel luma gradients. Weapon sway and lighting
affect those values.

TranZit also captures the Diner door six times. The check fails if more than
5% of the sampled strip changes by 20 or more counts in any RGB channel
between consecutive frames. The strip spans x=380–869 and y=300–408 at
1920 × 1080. Origins checks six frames of the gray pillar near the spawn
lantern. It flags warm speckles if more than 0.5% of that area, on average,
exceeds the surrounding red-minus-blue signal by 12 counts. The test uses
a 13 × 13 neighborhood at 1920 × 1080. These checks run independently of
quest progress.

### Reproduce a weapon setup

During an owned, playing validation session, send a `loadout` action through
`origins/validator/command` using the current session and a fresh command ID.
For example, with the runner's connected client, run

```python
client.send({"op": "loadout", "active": "weapon.dsr50_upgraded_zm",
             "attachment": "vzoom", "secondary": "weapon.fivesevendw_zm"})
```

This replaces the gun inventory and starts the normal equip animation. Omit
`secondary` for one gun and `attachment` for the default sights. Use the full IDs
from `gameplay/origins/weapons.json`. Invalid combinations leave the old inventory
intact. Inspect `player.inventory` and `firing` in the state response before sending
aim or fire input. This assisted setup does not test acquiring the weapons.

The foundation collects a shovel through interaction, shoots an ordinary zombie,
saves screenshots, exercises pause/resume and one-tick stepping, and cancels held
input. It then terminates an actual controlling Python runner and checks that the
game independently releases input, records failure, and pauses. Recovery is explicit.

Control the scene from another terminal:

```powershell
python tools/ee_validator/control.py pause
python tools/ee_validator/control.py step
python tools/ee_validator/control.py resume
python tools/ee_validator/control.py abort
```

`step` advances one gameplay tick and its ordinary frame's physics. Escape pauses
or resumes a healthy run; F12 aborts permanently. Failure keeps the scene paused
for inspection and writes `game-failure.json`. Completing a checkpoint releases
the runner and leaves the game paused.

Reports contain gameplay observations, command completion, screenshots and the
failure reason. Command completion alone does not prove an objective: route
functions check actual gameplay results. There are no source-file gates, hashes,
code-change checks or provenance manifests.

The foundation passed visibly with seed 2818 at 2x speed in
`reports/ee-validator/foundation-20261016-f/summary.json`. Later milestones
extend the same fresh-match prefix. Assisted playthrough
success does not establish survival balance, economy or performance.

`--until generators-tank` adds generator activation and defense, movement onto
the tank, an ordinary paid ride, and the first lightning-part jump and pickup.
The complete fresh-match prefix passed at 10x with seed 2818 in
`reports/ee-validator/generators-20261016-al/summary.json`, including a recorded
native jump from the tank, landing on the near bank, the narrow walking path,
and player-owned part pickup.

With a validator scene paused, inspect first-jump launch combinations through
the read-only native collision query:

```powershell
python tools/ee_validator/probe_jumps.py --output reports/ee-validator/jump-probes.json
```

The query reuses the player's movement collision routine against the frozen
world and excludes the tank by default. Individual BRP candidates can include
`include_tank: true` and `runup_ticks` to inspect ground contact and native sprint
acceleration before jumping from the current vehicle pose. The result contains
each run-up tick and the accepted takeoff, if any. The vehicle remains frozen.
It selects candidates for a real input run;
probe landings cannot complete a milestone or collect a part.

Candidates can also provide a `view` point. The result reports `view_clear` and
the blocking entity using the native world ray query from the landed eye position.
The preparation route uses these observations to choose clear, playable floors
before ordinary pickup interactions or weapon fire. BRP state includes the
ordinary admission owner's failure counters and last rejection reason.

For a full run with no checkpoint skips, use `--until finale` and omit
`--start-at`. The runner plays every scripted step from the opening through
the ending. The gameplay assists below still apply.

- `--until preparation` checks the unpowered Pack-a-Punch rejection, all six
  generators, the 5,000-point M14 upgrade and collection, the gramophone,
  drone, four crystals, robot entries and staff construction.
- `--until upgrades` adds pedestal pickups, the four elemental puzzles,
  excavation rings and orbs, and charging and retrieving the upgraded staffs.
- `--until finale` continues through the rituals, staff placements, seal,
  drone recovery, fist upgrade, final souls and ending playback.

These are assisted runs. The route uses invulnerability, points, ammo, eligible
random choices and collision-checked positioning, including staging near the
second and third lightning parts. Only the first tank jump is played. Inspect
`summary.json` for the actual milestones reached and any failed check.

### Start at a later step

```powershell
python tools/ee_validator/run.py --build --start-at ending
python tools/ee_validator/run.py --start-at fists
python tools/ee_validator/run.py --start-at upgrades --until upgrades
python tools/ee_validator/run.py --start-at seal --setup-only
```

Each later checkpoint starts a new solo match with the earlier steps already
set up. The runner checks the prerequisites, saves `start-state.json` and
lists skipped steps in `summary.json` without counting them as passed.
Round, ammunition, points and position are representative.

| `--start-at` | First step played |
| --- | --- |
| `foundation` | Normal opening and shovel pickup |
| `generators-tank` | Buy the rifle, capture generator one and ride the tank |
| `preparation` | Check unpowered Pack-a-Punch, then power the remaining five generators |
| `upgrades` | Take the first of four built staffs and solve its puzzles |
| `rituals` | Fill the footprint chests and earn One Inch Punch and G-Strike |
| `placements` | Place the upgraded staffs |
| `seal` | Enter Odin, press the button, open the seal and fight the Panzers |
| `recovery` | Earn Zombie Blood and recover Maxis |
| `fists` | Punch the glowing zombies at excavation |
| `finale` | Return all four staffs to their Crazy Place pedestals |
| `rift` | Collect 100 souls |
| `ending` | Send Maxis through the open rift, enter and watch to natural EOF |

Later starts run through the ending unless limited by `--until`. The original
`--until finale` still includes the movie. Use `--setup-only` instead of
`--until` to check the selected starting state and pause for inspection.
