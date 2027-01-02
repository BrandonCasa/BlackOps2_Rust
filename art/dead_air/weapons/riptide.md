# Riptide and Whitewater

[Riptide](riptide.blend) is the editable Blender 5.3.1 source for the [embedded game model](../../../src/weapons/dead_air/models/riptide.glb). Original image-generated concept studies guided the side profile and rear sight view. I shaped the mesh with individual Blender Edit Mode operations through a headless Blender Lab session. The source keeps the mirror seams, subdivision cages, turned parts and the hidden taper die used to form the cowl. The slotted screw heads, pressure scale and hand, fluted grips, release spring, hood and knurled adjusters are geometry. The captions remain editable text.

## Finish

The Cycles finishes use the packed color and ARM scans from Poly Haven’s [Blue Metal Plate](https://polyhaven.com/a/blue_metal_plate) and the normal scan from [Green Metal Rust](https://polyhaven.com/a/green_metal_rust), both released under [CC0](https://polyhaven.com/license). The materials combine these scans with local occlusion, convex-edge wear, oxide and separate masking at the two transfer plates. The export has a 2048-pixel hardware atlas and a 1024-pixel lettering atlas. Each has an sRGB base color, a tangent-space normal, an occlusion/roughness/metallic map in RGB order and an emission map. The front bead and fuel scale remain luminous.

## Export

One Blender unit is a metre. The muzzle datum is the origin, with +X forward, +Z up and −Y right. The peep is at X −147 mm and the front bead at X +30 mm on the 55 mm sight line. The release pivots at X −351 mm, Z +8 mm.

Make an export copy. Reveal the Whitewater text, apply the visible modifiers, convert type, apply transforms and leave the die, camera and lights out. Preserve the separate Body, Magazine, Catch, Bolt, Rotor and Trigger actions. Keep the mutually exclusive `Body_Base_` and `Body_PaP_` titles separate. Unwrap and pack the hardware and type separately before baking. Use the same linear ORM texture for glTF occlusion and metallic-roughness. Triangulate faces with more than four edges and export a Y-up GLB with normals, tangents, UV0 and embedded PNGs. Animation comes from the game’s rigid action pivots.
