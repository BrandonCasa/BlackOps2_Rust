# Dead Air cast

Each Blender file contains the editable outfit, a fitted armature and packed material images. The rendered outfit and the skinned GLB use source inches, with X forward, Y left and Z up in Blender. The GLB uses the glTF Y-up convention. The loader in `stage/exports.rs` matches the weights by joint name to the live player skeleton and uses the live inverse bind matrices. The host supplies animation. No textures or body surfaces from a host character are included in the visible outfit.

## Mara Venn

`mara.blend` was edited in Blender 5.3. Open the Mara Venn scene to fit the clothing or pose the character. The Pattern pieces scene keeps earlier editable clothing and hardware. The pose rig uses the slot 0 Dempsey joint palette. The industrial hard hat, radio headset, smoked visor, microphone, weather covering, storm coat, chest transceiver, hand tools, harness, trousers, gloves and boots were modeled in Blender Edit Mode. A generated costume photograph guided proportions and fittings. The garment surface uses a separate oilskin, denim and leather weathering bake.

To produce a runtime copy, clear pose transforms and select the visible meshes in the fitted scene with Storm coat active. Convert to mesh, join, remove unused material slots and keep UVMap as the active render channel. Keep Salt as the second channel for the wear atlas. Apply a collapse decimation ratio of 0.379 and triangulate with Beauty for both quads and polygons. Add the armature modifier pointing to Mara rig. Limit to four influences per vertex and normalize. Select the rig and mesh together. Set scene unit scale to 1 for GLB export only. Use active scene and selection only, Y up, skin weights, materials, normals, tangents and UVs. Leave export of animations, shape keys, cameras, lights and vertex colors off. The checked export has 97,553 triangles, 25 material primitives, a 122-joint palette and 52 weighted joints.

## Ellis Pike

`ellis.blend` uses the slot 1 Nikolai joint palette. The Ellis patterns scene keeps the diver's editable helmet pressings, eye port, seals, breathing circuit, lifting lugs, breastplate, pressure gauge, weighted harness and air bottles. The drysuit and reinforced boots share the station workwear patterns. The fitting adjusts the body, sleeves, waistline, knee pads, cuffs and toe covers to the heavier suit. The main helmet and hardware were shaped by hand in Edit Mode from a separate square of stock taken from a collar panel.

The Ellis Pike scene contains the fitted surfaces and the second UV set for baked color variation. The pressure hoses blend between the head sockets and the upper spine at the tank valves. The harness uses the suit's interpolated weights. Export from this scene by following Mara's delivery steps with Sea wear active, a collapse ratio of 0.449 and Ellis rig.001 as the armature. The checked GLB has 97,113 triangles, 17 primitives, 122 joints and 52 weighted joints.

## Kit Beaumont

`kit.blend` contains the broadcast parka, shearling boots, cord trousers, goggles, headphones and field recorder. The active Kit Beaumont scene carries the third player's 122-joint armature. The recorder rides the upper spine, the belt hardware follows the lumbar joint, and the record sleeve hangs from the pelvis. The headset follows the head independently.

For export, use the rig in its rest pose. On a copy, apply the garment modifiers with armature deformation off, join the visible pieces with the parka active and bind to Kit rig.001. Normalize to four influences and triangulate. Use UVMap for the first channel and Salt for the second. Export the armature and garment only with the same axis and skin settings as Mara.

## Dr. June Park

`june.blend` fits the fourth survivor slot. June and Mara share the station's
oilskin and protective headgear. June has a longer coat, a shoulder cape,
twin respirator cartridges, reflective trim and a medical bag sling.
Preserve the 122 joint names when editing the outfit. The runtime binds
the skin to the local or remote survivor's existing animation rig.

## Material sources

Poly Haven provides the following CC0 scans. The Blender sources pack the images used for the final materials and bake. The embedded GLBs carry PNG textures, including tangent-space normals and combined occlusion, roughness and metallic maps.

- [Rough Linen](https://polyhaven.com/a/rough_linen) for waxed canvas and edge binding
- [Denim Fabric](https://polyhaven.com/a/denim_fabric) for utility trousers and webbing
- [Brown Leather](https://polyhaven.com/a/brown_leather) for gauntlets and boots
- [Blue Metal Plate](https://polyhaven.com/a/blue_metal_plate) for hardware normal and roughness detail
- [Rusty Metal 04](https://polyhaven.com/a/rusty_metal_04) for localized surface wear in the baked atlas
- [Green Metal Rust](https://polyhaven.com/a/green_metal_rust) for Ellis's weathered enamel
