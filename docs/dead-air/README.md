# Dead Air · Station 09

Start with **Zombies → Map → Dead Air → Play Solo** or run
`cargo run --locked -- --map deadair` with the full Origins client export.
The station starts dark in solo. Face the red tower from spawn, with the theatre
to your left, the ward to your right and the stern gallery behind you.

## Carrier Lock

Start at **Turbine** on the west deck. Shoot the base of the active coil or
work the crank to save ammunition. Each click turns the dish one step. Watch
the counter in the upper left for the number of steps left on that dish.
The starting angle changes with the session seed.

When the beam turns green, follow it to **Uplink** in the north and then
**Sonar** in the east. Each lock powers the immediate area. The third connects
the station, brings Pack-a-Punch online and enables the broadcast once the rings
are charged. You can collect kills in the rings while turning the dishes.

The front gates to the theatre and ward cost 750 points each. Clearing the
wreckage at either side entrance costs 500. You can also circle around for free.

## Survival equipment

| Perk | Cost | Effect |
| --- | ---: | --- |
| Shortwave Soda | 2,250 | Cuts the time between shots by 20% and hip spread by 42% |
| Safe Harbor | 2,500 | Protects against falls and blasts. Reloading an emptier magazine produces a stronger electrical pulse |
| Brass Catcher | 2,000 | Cuts reload time by 15% and returns a quarter magazine to reserve every third qualifying bullet headshot kill |

**Static Field** strikes nearby enemies for 14 seconds. **Hot Feed** replenishes
the active magazine for 12 seconds. **Headline** pays an extra 150 points per
headshot kill for 25 seconds before score multipliers.

Collect a flywheel, hammer and inductor for the **Deck Shaker**, or a manifold,
oxygen tank and regulator for the **Lifeline**. Check the bench for the next
location. Bring all three parts back and hold Interact to assemble the device.
Deploy the Shaker to knock enemies down or the Lifeline to heal. Each device can be
placed once per round.

![Studio overview of the two wing buildings, their service yards and the original transmitter deck](station.jpg)

This studio render shows the deck layout. It omits offshore scenery, overhead
evacuation cars and actors. The views below are offscreen Vulkan captures with
the quest phase set directly, before the final film pass, HUD and exported models.

## West · The Orpheum

Climb the amber approach under the cable cars. Pass between the seats and
use either side exit to escape through the ticket kiosks or projection yard.
The far door under the **ON AIR** sign leads to the M1927 wall buy and
the lighthouse railing. Follow the arrows on the floor to salvage a storm fuse.

| From the transmitter | Inside the auditorium |
| --- | --- |
| ![Uphill approach to the Orpheum marquee](marquee.jpg) | ![Stage masks, curtains, recording equipment and piano](orpheum.jpg) |

## East · Ward 09

Descend past the numbered gantries and look for the red cross. The operating
tables and specimen tanks split the room into short lanes. Use the central
aisle for a clear shot or cut through the side doors. The Galil and another
storm fuse are behind the ward. Keep an eye on the water.

| Down the eastern ramp | Inside the isolation ward |
| --- | --- |
| ![The isolation ward seen across the east approach](triage.jpg) | ![Surgical lamps and a cracked specimen tank](ward.jpg) |
| ![Cargo pier and tide lights beyond the west yard](piers.jpg) | ![Tentacles surfacing beyond the east railing](breach.jpg) |

The piers, crane, cable cars and lighthouse are scenery beyond the playable
routes. The two new Mystery Box pads are on the stern side of the buildings.

## Centre · Go on air

Get five kills inside each amber ring at Turbine, Uplink and Sonar. The coils
fill in any order. Hold Interact at the tower and kill nine zombies inside
the red ring to earn 3,750 points and the Arc Shield. The shield stuns nearby
enemies and recharges after five kills.

The third storm fuse is on the bow railing near Uplink. With all three, fire
the Pulse console on the raised stern gallery once per round. Its three
electrical sweeps travel across both buildings and the transmitter deck.

| Uplink | Stern gallery |
| --- | --- |
| ![Bow relay with illuminated coils](uplink.jpg) | ![Ramp up to the Pulse console and torpedo rack](gallery.jpg) |
| ![Broadcast and lightning over the central tower](on-air.jpg) | ![Shield aurora after the broadcast](shield.jpg) |

Return to the tower to summon the Jammer. Leave the pink rings before the
lightning strikes. At half health it starts sprinting and marks three targets.
Each win awards 2,500 points and adds 15% weapon damage for the session,
up to 75%.

## Wonder weapons

![Studio render of the Relay-9, Siren and Undertow emitters](emitters.jpg)

| Weapon | Wall buy | Pack-a-Punch | Special effect |
| --- | --- | --- | --- |
| Relay-9 | Turbine · 2,750 | Nine Lives | Chains lightning between targets |
| Siren | Sonar · 3,250 | Last Broadcast | Draws zombies toward a beacon that detonates after 2.5 seconds |
| Undertow | Stern gallery · 4,000 | Maelstrom | Pulls ordinary zombies into a crushing vortex |

All three can appear in the Mystery Box. Shoot a live Siren beacon with the
Relay-9 to trigger an early blast for double damage. Shoot the Undertow
vortex with it to electrify the whole current and double its final damage.

## Cargo racks

Look on the inward-facing side of the deck cargo. The explosive Corona
revolver is the cheaper alternative to the three emitters. Aim at a surface
near the group to detonate the shot.

| Weapon | Points | Magazine | Pack-a-Punch | Upgraded magazine |
| --- | ---: | ---: | --- | ---: |
| Cutlass | 1,000 | 7 | Broadside | 10 |
| Riptide-36 | 1,250 | 36 | Whitewater | 54 |
| Harpoon | 1,500 | 5 | Leviathan | 9 |
| Morse M4 | 1,750 | 28 | Mayday | 42 |
| Corona | 2,250 | 6 | Solar Flare | 12 |

## Cast and audio

The original Station 09 dialogue was performed with [ElevenLabs](https://elevenlabs.io/)
using Eleven v4. Mara Venn uses Lily, Ellis Pike uses Harry, Kit Beaumont uses
Callum and Dr. June Park uses Matilda. Each performance has separate takes for
arrival, power, broadcast, an empty weapon, combat and workshop assembly.
Network survival uses the local player's combat and empty-weapon lines.
The station score, radio cues and handling sounds were created with OpenAI Sound.

## Development notes

The gallery above shows earlier development builds. The solo route and
network survival currently have different objectives. The editable Blender
files cover [all eight weapons](../../art/dead_air/weapons/README.md),
[four survivors](../../art/dead_air/cast/README.md) and
[the infected crew](../../art/dead_air/crew/README.md).

For a faster local build on Windows, run these commands in PowerShell at
the repository root with the client assets installed.

```powershell
$env:CARGO_PROFILE_DEV_DEBUG='0'
$env:CARGO_PROFILE_DEV_DEBUG_ASSERTIONS='false'
cargo build --locked --profile dev --config profile.dev.package.origins.opt-level=0 --bin origins
if ($LASTEXITCODE -eq 0) { & .\target\debug\origins.exe --map deadair }
```

The BRP validator requires a separate client built with `--features dev-tools`.
Its `dead-air-range` scenario checks both versions of every weapon by default.
Set `DEAD_AIR_REVIEW_WEAPON` to a comma-separated selection such as
`corona,harpoon` to repeat a subset in one session.
