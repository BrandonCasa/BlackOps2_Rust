# Cutlass and Broadside

[Cutlass](cutlass-action.blend) contains the editable Blender 5.3.1 scene behind the [embedded game model](../../../src/weapons/dead_air/models/cutlass.glb). An original image-generated concept and close-up renders guided the profile. I made individual Edit Mode selections and changes over a Blender Lab session, with Python carrying the commands to headless Blender. The source keeps the editable control meshes, smoothing and bevel modifiers, two hidden dies and editable type. The raised dial, pressure hand, release, wrapped grip panels, paired tubes, open cage and the individual vent recesses are geometry. Switch off the base badge text and show the Broadside title and induction jacket to preview the upgrade.

## Finish

The studio materials use [Blue Metal Plate](https://polyhaven.com/a/blue_metal_plate), [Rusty Metal 04](https://polyhaven.com/a/rusty_metal_04) and [Black Walnut Veneer 03](https://polyhaven.com/a/black_walnut_veneer_03) from Poly Haven under [CC0](https://polyhaven.com/license). The source keeps the scans packed. The export uses a 2048-pixel atlas with base color, tangent-space normal, RGB occlusion/roughness/metallic and emission maps. A shared material-only Cycles utility baked those maps in the export copy.

## Registration

The muzzle datum is the origin. Use one metre per Blender unit, +X forward, +Z up and −Y right. The front tip is at X −67 mm and the rear notch at X −627 mm on the 38 mm sight line. The notch floor is 34.5 mm high. The action travels 94 mm toward the stock.

## Export

In a copy, show both upgrade meshes. Exclude the two dies, lighting and camera. Convert visible objects and lettering to meshes, apply transforms and consolidate by rigid action. Keep Body, Bolt, Catch, Cell, Pump and Trigger separate. Keep Body_Base_ and Body_PaP_ in two separate batches for the mutually exclusive details. Smart-project and pack a second UV across the selection. Bake from the source UV onto that atlas. Remove the source UV, use the atlas material and triangulate faces with more than four edges. Export only the selected eight meshes from the active scene in Y-up GLB with embedded PNGs, tangents, normals and UV0.
