# Station 09 workshop

The game embeds the eight [runtime glTF files](../../../src/weapons/dead_air/models/).
Each file serves a base weapon and its upgrade. Keep separate objects for
moving parts when editing. The [motion code](../../../src/weapons/dead_air/models/motion.rs)
uses the exported part names to drive reload, firing and handling.

## Hard-surface sources

* [Relay-9](relay.blend) uses millimetres in the workshop. Inspect the coil
  windings, cell housing, dial hardware, vent slots, glazing and identification
  plates separately before applying modifiers. Retain the 4K Cycles bake
  and check both the standard and upgraded assemblies.
* [Riptide-36](riptide.md), [Cutlass](cutlass.md), [Harpoon](harpoon.md) and
  [Corona](corona.md) have individual notes on geometry, material sources,
  export and moving parts. Harpoon shares workshop hardware with Cutlass.

## Reconstructed sources

[Siren](siren.blend), [Morse M4](morse.blend) and [Undertow](undertow.blend)
started from original generated concept images. Local
[TRELLIS.2](https://huggingface.co/Comfy-Org/TRELLIS.2) reconstruction used
the 1024 shape pass, a 640 unsigned distance field remesh and reprojection,
quadric simplification targeting 170,000 triangles and 2048-pixel material maps.

Blender edits separate the moving pieces, remove duplicate details and
repair open areas such as the pressure liner. On the export meshes, merge
coincident vertices within 0.0000001 m and smooth by angle at 0.87 radians
after clearing custom split normals. Check for hard edges on the barrel and
the receiver under grazing light. These three assets carry base color and
metallic/roughness textures. They lack separate baked tangent normals,
occlusion and emission textures.

## In-game checks

Use the [Dead Air guide](../../../docs/dead-air/README.md) for launch and
range selection. The range checks both capacities, source mesh selection,
sight alignment, shot timing and recoil. Set `DEAD_AIR_HAND_DUMP` to an
absolute output directory to collect viewhand rigs and poses for the
[triangle contact checker](../../../tools/ee_validator/contact). The
geometry check cannot judge whether a hand looks natural or floats off a grip.
