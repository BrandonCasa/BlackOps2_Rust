# Station 09 watch

The three performances in [watch.blend](../actions/watch.blend) run on the native zombie rig. The live actor supplies the body, face, wound visibility and lower-body gait. The Diver also wears a pressure helmet and flexible neck seal. Rigger and Signalman currently use their original clothing.

## Diver

Open [diver.blend](diver.blend) in Blender 5.3. The **Diver | workshop** scene keeps the original profile loops, flange, matching bolt seats, open neck and vent bores, crossed grilles, split glass, working hinge clearances, crown ribs, valve slots, pipe bends and bellows. The hard-surface work used individual Edit Mode operations and live Boolean, Mirror, Array, Solidify and Bevel modifiers. The reference was an original generated costume photograph.

The **Diver | bound delivery** scene contains the export selection and its fitted armature. The shell follows `j_head`. The sixteen-loop neck seal blends between `j_head` and `j_neck`. Blender coordinates use source inches with X forward, Y left and Z up. The display scale is 0.0254 in the workshop and 1 for export. No source actor surfaces are in this file.

For [diver.glb](../../../src/maps/dead_air/art/crew/diver.glb), select `Diver.Head`, `Diver.Seal` and `Diver | skeleton` in the bound scene with rest transforms cleared. Export active scene and selection only, glTF Y up, materials and packed images, modifiers applied, skin weights, rest position, normals, tangents and UVs. Omit animations, leaf bones, lights and camera. The exported model has 44,485 triangles, a 73-joint palette and 8,475 blended neck vertices. The runtime uses the current actor's inverse bind matrices.

## Surface credits

Poly Haven's CC0 scans [Rusty Metal 04](https://polyhaven.com/a/rusty_metal_04) and [Rusty Metal 02](https://polyhaven.com/a/rusty_metal_02) supply the shell and hardware finishes. Each uses a packed 1024-pixel diffuse map, OpenGL tangent-space normal map and ambient occlusion, roughness and metallic channels. The brass and glass use their own metal factors.
