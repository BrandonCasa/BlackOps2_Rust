# Corona / Solar Flare

Open [corona.blend](corona.blend) in Blender 5.3. The studio lights and the oblique inspection camera are part of the source scene. The weapon uses twelve independently named mesh objects. Materials and source scans are packed.

## Editing the mechanism

One scene unit represents one millimetre. The origin is the flash datum. The muzzle points down positive X, the top of the sight is at Z 22 and the right side faces negative Y. The lip of the emitter extends 89 mm ahead of the datum.

| Blender object prefix | Motion |
| --- | --- |
| Body | Stationary frame, sight, inlays, nameplate, guard, shroud and coolant line |
| Cylinder | Drum, stepped cartridge caps and extractor. Spins around X at Z −19 |
| Hammer | Cocking spur. Swings 31° about the transverse pin at X −303, Z −12 |
| Trigger | Brass crescent. Swings 17° about the transverse pin at X −286, Z −47 |
| Barrel | Sliding emitter. Recoils 12 mm along the bore |

The runtime supplies the pivots, hand animation and Solar Flare emission tint. Keep all five groups in the same coordinate space when editing. Check the hammer shelf under full cock and the trigger tip against the guard at full travel.

The frame was shaped in Blender Edit Mode through its local MCP bridge. Its contours, the relieved cylinder flutes, grip checkering, cartridge steps, folded star facets, lettering, sight wells and vents are mesh detail. The modifier stacks remain editable in the source. The detached moving parts were fitted from seating faces on the adjacent components.

## Finish and export

The source combines tinted steel, red enamel, brass, walnut and small amber lamps. Scanned components use Poly Haven's CC0 [blue metal plate](https://polyhaven.com/a/blue_metal_plate), [green metal rust](https://polyhaven.com/a/green_metal_rust) and [black walnut veneer 03](https://polyhaven.com/a/black_walnut_veneer_03).

Use a separate copy for the game export. Resolve modifiers on the twelve meshes, triangulate, unwrap and pack the shared UV atlas. Bake at the original millimetre scale so the grain, surface wear and contact shading retain the correct dimensions. The game material uses PNG base color, tangent normal, packed occlusion/roughness/metallic and emission maps. Set scene scale to 1, resize by 0.001 around the origin, then export the selected meshes as glTF binary with positive Y up and tangents enabled. Keep a flat hierarchy, with no animation tracks or skins.
