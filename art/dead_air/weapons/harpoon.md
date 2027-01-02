# Harpoon / Leviathan

[Harpoon](harpoon.blend) is the editable Blender 5.3 scene. Its long open stock, centerline marine telescope, banded fore-end, winding drum and fluted muzzle give the rifle its silhouette. The rear optical cone is open for aiming.

## Parts and motion

The local Blender Lab session used individual Edit Mode selections and operations. The transit scope was modeled for Harpoon, with a flared eyepiece, knurled turrets, mounting shoe and stepped objective. The elevation gear provided the starting shape for the larger indexed winding drum. A custom magazine extends from the loading port. Its two sides have six pressed channels each.

The rifle and Cutlass share original workshop parts. The hand guard, grip and trigger come from the Cutlass action. The skeletal stock was lengthened through its middle sections, the receiver was fitted under the scope and a guide tube was reworked into the lance, fore-end and muzzle. A separate shoulder at the breech forms the turning bolt with its tapered grip and brass slide.

| Action | Registration in Blender millimetres |
| --- | --- |
| Sight | X −781, Z 58. Recoils separately from the fixed body |
| Bolt | X −846. Unlocks through 54° and travels 110 mm toward the stock |
| Rotor | X −434, Y 41, Z −29. Drives the indexed winding wheel |
| Magazine | X −764, Z −92 |
| Trigger | X −894, Z −36 |

## Surfaces and export

The packed scans come from Poly Haven under [CC0](https://polyhaven.com/license), including [Blue Metal Plate](https://polyhaven.com/a/blue_metal_plate), [Rusty Metal 04](https://polyhaven.com/a/rusty_metal_04) and [Black Walnut Veneer 03](https://polyhaven.com/a/black_walnut_veneer_03).

Use one metre per Blender unit. The origin marks the muzzle flash, X points forward and Z points up. Keep the concealed loading-port die, camera and lights out of the export. Convert the ten visible meshes in a separate copy. Apply transforms, triangulate, unwrap and pack a shared UV atlas. Use a temporary joined copy for the Cycles bake, then return the four 2048-pixel maps to the individual meshes. Export a Y-up GLB with tangents, normals, UV0 and embedded PNG base color, tangent normal, occlusion/roughness/metallic and emission maps. The game supplies the movement and Leviathan tint.
