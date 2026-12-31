# Watchable Origins Easter egg run

```powershell
python tools/ee_validator/run.py --build --until finale
```

Run `python tools/ee_validator/run.py --until combat --speed 1` for two isolated
MCP/BRP checks in a fresh assisted match. The first tries to fire the Ballista
during and after the bolt cycle. The second tracks the same ragdoll through
at least half a meter of Wind Staff lift.

The runner defaults to 2x gameplay speed. Both runners accept whole numbers from 1
through 50. Use `--speed 20` for accelerated runs or `--speed 1` for normal speed.
The requested rate is an upper target. Check elapsed time and completed ticks
when comparing runs. Short reaction windows can require a lower rate.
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
python tools/ee_validator/campaign.py --side maxis --windowed
python tools/ee_validator/campaign.py --side richtofen --windowed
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
python tools/ee_validator/run.py --map tranzit --side maxis --until finale --windowed --quit
python tools/ee_validator/run.py --map dierise --side richtofen --until finale --windowed --quit
python tools/ee_validator/run.py --map buried --side maxis --until finale --windowed --quit
python tools/ee_validator/run.py --map dierise --until combat --windowed --quit
python tools/ee_validator/run.py --map dierise --until ads-walk --speed 1 --windowed --quit
python tools/ee_validator/run.py --map origins --until ads-walk --all-weapons --speed 50 --windowed --quit
python tools/ee_validator/run.py --map dierise --until sliquifier --speed 1 --windowed --renderer original --quit
python tools/ee_validator/run.py --map dierise --until puddle-union --speed 1 --windowed --renderer original --quit
python tools/ee_validator/run.py --map dierise --until puddle-overlap --speed 1 --windowed --renderer original --quit
python tools/ee_validator/run.py --map dierise --until puddle-growth --speed 1 --windowed --renderer original --quit
python tools/ee_validator/run.py --map dierise --until movement-devices --speed 1 --windowed --quit
python tools/ee_validator/run.py --map dierise --until stations --windowed --quit
python tools/ee_validator/run.py --map dierise --until ejection --speed 1 --windowed --quit
python tools/ee_validator/run.py --map buried --until combat --windowed --quit
python tools/ee_validator/run.py --map tranzit --until equipment --windowed --quit
python tools/ee_validator/run.py --map buried --until collectibles --windowed --quit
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

On any Zombies map, `ads-walk` measures forward and right movement with the
starter pistol before, during and after aiming. Each trial starts on a probed
level floor. Normal inputs control the actual walk. Six consecutive fixed ticks
must agree on velocity and distance traveled at the expected weapon speed.
`--all-weapons` enables protection and equips the remaining aimable weapons
and alternate modes from the player roster. The full check also requires
standing posture at each input boundary. Interrupted trials are recorded and
retried at most twice. A stable speed mismatch fails the check. Inspect
`ads-walk.json` or follow the per-weapon results in `ads-walk.jsonl`.

The Die Rise `sliquifier` check starts a separate round-one match. It equips the
gun, stages the player in the opening lobby and favors an eligible barricade
spawn. The zombies approach under their own control. One floor shot must
produce a nearby pool and new purple pixels in the floor capture. The check
tracks one moving zombie into the goo, through a skid and back to normal movement
without losing health. The shooter then moves to a supported floor outside
melee range and reacquires a pair after the screenshot. A single group shot must produce one direct kill
and at least one delayed goo kill on a different zombie. The check matches each
attacker ID to the player and compares the kill events with the single-shot
counters. Use Pillow and a visible window. Run at 1x so the short recovery
animation can be observed. Review the paired floor PNGs, the slide and recovery
captures, and the recorded positions and kill events in `summary.json`.
After the group shot, a second lane compares identical player inputs on dry
ground and across a fresh floor shot. `player-slide.json` records the approach,
contact, glide after releasing sprint, right turn, exit and stop. This checks
the project's steering and momentum behavior. The precise original slippery
surface constants have not been established.
The last shot uses a clear rooftop sightline. Only this flight check pauses
the game and advances five individual fixed ticks. It verifies one round,
the same moving projectile and a trail of separately drawn droplets. Review
`sliquifier-flight.json` and the three `sliquifier_flight_*.png` captures.
The check requires zero earlier pauses and a successful return to play.

The separate Die Rise `puddle-union` check uses a visible window and Pillow.
It protects the player, equips the Sliquifier and stages supported viewpoints.
Three ordinary trigger presses put two pools near each other and a third off
to the side. The first two are spaced so their original circles leave a gap.
The player must run across both pools with at least one wet step in that gap.
Inspect `puddle-union.json` for the floor positions, firing and contact ticks,
surface draw counts, and brightness and color measurements. The `puddle_*.png`
captures include the clean floor, each shot, a second view of the moving
liquid and a prone view along the join. The image checks flag obvious seams
and static liquid. Review the gloss, edge shape and animation by eye as well.

Run `puddle-overlap` separately to fire two shots about 2.1 m apart. The
route prefers a level lane on the dragon roof and records any fallback to the
lobby. It checks that the player crosses the shared wet interior and that the
second shot leaves a single surface draw without a distinct internal rim or
a second layer of darkening. See `puddle-overlap.json` and the matched PNGs.

The independent `puddle-growth` check pauses before a single firing press
and steps the simulation one tick at a time. The liquid must start at the
first impact and reach its full radius over 0.8 seconds. Compare the clean
floor to the `growth_*.png` frames at impact and 2, 9, 21, 42 and 54 ticks
afterward. `puddle-growth.json` records each intermediate radius, age and
position, plus the visible spread around the impact. The game must return
to normal play after the measured steps.

Use `movement-devices` for a separate assisted Die Rise run through foundation
and preparation. It records the freight car and passenger every physics tick
during the drop. The Trample Steam must launch that player, with the recorded
impulse, through an airborne arc ending in a grounded landing. Review
`freight-ride.json`, `spring-flight.json` and the measured results in
`summary.json`. This extra recording is off during the campaign.

### Check weapon rendering and ray noise

Use the asset exporter's Python environment for its existing Pillow installation.
These isolated matches save their graphics settings, profile, PNGs and measurements
inside the report directory. Each command launches one game and waits for shutdown.

Use a focused render probe to hold a pose and change one rendering contribution.
The window stays visible. These examples use a development build with the local
map library and save a separate report for each run.

```powershell
$render = @("tools/ee_validator/run.py", "--until", "rendering", "--speed", "1", "--windowed", "--quit")
python @render --map buried --renderer original --render-probe contacts
python @render --map tranzit --renderer original --render-probe bloom
python @render --map dierise --renderer original --render-probe muzzle
python @render --map origins --renderer balanced --render-probe emissive
$temporal = @("--map", "origins", "--renderer", "balanced", "--render-probe", "temporal", "--temporal-lighting", "pair")
python @render @temporal --dlss off
python @render @temporal --dlss quality
python @render @temporal --dlss quality --ray-reconstruction
```

* `contacts` compares two off/on pairs for the ballistic knife, AN-94 and
  M1911. Inspect the depth-selected wrist, grip and palm samples in
  `contacts.json`. The measurements use a repeatable Buried pose.
* `muzzle` checks the same M14 shot on any of the four maps, separating
  direct flash from the glow added by the lens. The depth mask distinguishes
  pixels on the weapon from pixels just beside it.
* `bloom` compares matched light sources with and without the convolution
  pass. TranZit adds the stationary depot light and a screen-edge test.
* `emissive` enters the Crazy Place via the gramophone and portal. Compare
  nearby stone and distant controls with each light enabled, disabled and
  restored at two animation phases.
* `temporal` samples a static pose, a one-step turn, a melee swing and a
  revealed background. The paired run compares an identical held scene before
  and after enabling the final lighting history. Renderer counters bracket
  asynchronous captures, so adjacent files may span several GPU frames.
  The `sparks` section measures the largest positive RGB excursion from
  each pixel's temporal median on the weapon, both hands, stairs, wall and
  stone. It records the worst frame and location along with the number of
  pixels exceeding 20 display codes in every image. Check these counts
  separately from luminance RMS, especially on saturated blue reflections.
  The first four motion captures and 24 pairs of pre-film lighting buffers
  use consecutive render frames on builds with those readback hooks.
  Raw depth files use the source resolution and reverse Z. They are separate
  from the display-resolution color captures.

The ordinary rendering check remains the default without `--render-probe`.

```powershell
$python = "target/tools/python-3.13.9/tools/python.exe"
$options = @("tools/ee_validator/run.py", "--until", "rendering", "--speed", "1", "--windowed", "--quit")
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
