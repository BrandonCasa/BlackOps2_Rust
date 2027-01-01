"""Build map-local BSP and model shader modules from the staged technique records."""
import argparse
import hashlib
import json
import re
from pathlib import Path
from tempfile import NamedTemporaryFile

import dxbc_to_wesl as dxbc
from dxbc_to_wesl import registers
from export_fx_shaders import disassemble


RENDERING = Path(__file__).resolve().parents[1] / "src/rendering"
CODE_IMAGES = {"lightmapSamplerSecondary", "resolvedPostSun"}


def source(module, symbol):
    text = (RENDERING / (module + ".wesl")).read_text(encoding="utf-8")
    match = re.search(r"^(?:struct|fn) " + symbol + r"\b.*?^\}", text, re.M | re.S)
    if not match:
        raise ValueError(f"Missing shader declaration {module}::{symbol}")
    return match[0] + "\n"


def common_source():
    # Keep the exported shaders self-contained. Standalone and editor use
    # different Bevy asset sources, while these uniform contracts are identical.
    gbuffer = (RENDERING / "native_gbuffer.wesl").read_text(encoding="utf-8")
    gbuffer = gbuffer.replace("import package::rendering::native_brdf::direct_specular;",
                              source("native_brdf", "direct_specular"))
    projector = "import package::rendering::native_projector::{native_projector, projected_light};"
    if projector in gbuffer:
        gbuffer = gbuffer.replace(projector, (RENDERING / "native_projector.wesl").read_text(encoding="utf-8"))
    return (
        gbuffer
        + source("native_world", "NativeOmniLights")
        + source("native_world", "NativeWorldScene")
        + source("native_world", "sample_material")
        + source("native_world", "NativeWorldObject")
        + source("native_model", "NativeModelObject")
        + source("native_model", "NativeModelScene")
        + source("native_model_draw", "NativeModelDrawMatrices")
        + source("native_scripted_model", "NativeModelScriptInputs")
        + source("native_fx", "NativeFxFrame")
    )


def name_hash(name):
    value = 0
    for char in name:
        value = ((value * 33) ^ (ord(char) | 32)) & 0xffffffff
    return value


def named(entries, name):
    key, hashed = name.lower(), name_hash(name)
    choices = [e for e in entries if (e.get("name") or "").lower() == key or e.get("nameHash") == hashed]
    if len(choices) != 1:
        raise ValueError(f"Expected one {name} binding, found {len(choices)}")
    return choices[0]


class MapPort(dxbc.Port):
    def __init__(self, stage, record, technique, model, constants):
        super().__init__(record, stage)
        self.model = model
        self.scene = scene = "scene.world" if model else "scene"
        self.code_constants = {
            0: "vec4<f32>(1.0, 0.0, 0.0, 0.0)",
            18: scene + ".sun_position", 19: scene + ".sun_diffuse",
            20: scene + ".hdr_control0", 26: scene + ".fog_color",
            27: scene + ".fog_consts", 28: scene + ".fog_consts2",
            29: scene + ".sun_fog_dir", 30: scene + ".sun_fog_color",
            31: scene + ".sun_fog", 56: "scene.lighting_lookup_scale",
            58: "frame.z_near",
            117: f"vec4<f32>({scene}.camera_origin, 0.0)",
            **{i: f"{scene}.view_projection_rows[{i-36}]" for i in range(36, 40)},
            **{i: f"vec4<f32>({', '.join('1.0' if j == i - 144 else '0.0' for j in range(4))})"
               for i in range(144, 147)},
            **{i: f"vec4<f32>({', '.join('1.0' if j == i - 114 else '0.0' for j in range(4))})"
               for i in range(114, 117)},
        }
        if model:
            self.code_constants[95] = "scene.target_size"
        self.dynamic = {
            (1, 8 + i): f"draw.inverse_transpose[{i}]" for i in range(3)
        }
        for i in range(4):
            self.dynamic[1, 23 + i] = f"scripts.vectors[{i}]" if model else "object.color"
        self.dynamic[1, 31] = "draw.parameter0"
        self.dynamic[1, 33] = "vec4<f32>(0.0)"
        self.dynamic[1, 34] = "scripts.weapon3"
        self.dynamic.update({
            (3, 4): "object.grid_lighting_coords_and_vis",
            **{(3, 5 + i): f"object.grid_lighting_sh{i}" for i in range(3)},
            **{(3, 8 + i): f"object.reflection_lighting_sh{i}" for i in range(3)},
            **{(3, i): f"object.world_rows[{i}]" for i in range(4)},
        })
        bindings = dict(re.findall(r"\b(\w+)\s*=\s*material\.(\w+);", technique))
        self.occlusion_amount = None
        for name, buffer, component, width in registers(self.text):
            if buffer == 0 and name == "materialColor":
                # No material debug tint. Alpha zero keeps the authored color.
                self.code_constants[component // 4] = "vec4<f32>(0.0)"
            if buffer == 0 and name == "cloudLayerControl0":
                # Plaza's bar lights interpolate between two authored emission
                # levels. With no cloud-layer script override, keep the base.
                self.code_constants[component // 4] = "vec4<f32>(0.0)"
            if buffer not in (1, 2):
                continue
            key = buffer, component // 4
            if name == "gameTime":
                self.dynamic[key] = scene + ".game_time"
            elif name in bindings:
                index = constants.setdefault((stage, *key), [])
                index.append(dict(name=bindings[name], offset=component % 4, width=width))
                self.dynamic[key] = f"material.values[{list(constants).index((stage, *key))}]"
                if name == "occlusionAmount":
                    self.occlusion_amount = self.dynamic[key] + "." + "xyzw"[component % 4]
        self.material_images = set()
        self.albedo_texture = None
        self.occlusion_texture = None
        self.specular_textures = set()
        self.color_channels = {}
        self.previous_rsq = None
        self.previous_square = None
        self.captured = set()
        self.primary_fog = None
        self.primary_visibility = None
        self.directional_uv = None

    def water_controls(self):
        # Ocean vertex programs reuse postFxControl0..6 for four Gerstner
        # components. MP r_waterWave defaults use unit wavelengths/speeds,
        # zero angles, phases, amplitudes and steepness. The authored normal
        # and foam layers continue to scroll independently via gameTime.
        self.code_constants.update({
            **{i: "vec4<f32>(6.28318531, 0.0, 1.0, 0.0)" for i in range(120, 124)},
            124: f"vec4<f32>({self.scene}.game_time.w * 6.28318531)",
            125: "vec4<f32>(0.0)",
            126: "vec4<f32>(0.0)",
        })

    def spillway_edges(self):
        """Keep Hydro's animated spillway on the world pass with hard intersections."""
        from itertools import chain

        # The separate effect-depth group is bound only on model draws. The
        # spillway computes (soft opacity, 1 - opacity) before applying its
        # distance fade. Start at full opacity and retain that fade and foam.
        lines = [line.strip() for line in self.body.splitlines()
                 if line.strip() and not line.strip().startswith(("dcl_", "//"))]
        prefix = lines[:10]
        if ([line.split()[0] for line in prefix] != [
                "div", "sample", "max", "div", "add", "max", "div", "min", "mul_sat", "add"]
                or not prefix[-1].startswith("add r0.y, -r0.x, ")
                or self.resources.get("t1", (None,))[0] != "floatZSampler"
                or "t1.xyzw" not in prefix[1] or "cb0[58]" not in prefix[3]):
            raise ValueError("Unexpected spillway depth calculation")
        del self.resources["t1"]
        # Hydro's script can override the distortion and two flow offsets via
        # bloomScale and motionblurDirectionAndMagnitude. No override is set
        # for the initial state, so both offsets start at the texture origin.
        self.dynamic[2, 5] = self.dynamic[2, 6] = "vec4<f32>(0.0)"
        for _ in range(sum(line.count("l(") for line in prefix)):
            next(self.immediates)
        self.immediates = chain([(0x3f800000, 0, 0, 0)], self.immediates)
        self.body = "\n".join(["mov r0.xy, l(1.0, 0.0, 0.0, 0.0)", *lines[10:]])

    def trace_inputs(self, dest):
        """Track the source pixel shader's linear diffuse, mapped normal and emitted light."""
        opcode, args = self.instruction
        register, _, mask = dest.partition(".")
        mask = mask or "xyzw"
        previous_rsq = self.previous_rsq
        self.previous_rsq = None
        if opcode == "rsq" and len(mask) == 1:
            self.previous_rsq = register + "." + mask * 4

        def channels(arg):
            name, _, swizzle = arg.lstrip("-").partition(".")
            if not name.startswith("r"):
                return (0, 0, 0, 0)
            swizzle = swizzle or "xyzw"
            return [self.color_channels.get((name, ch), 0) for ch in swizzle.ljust(4, swizzle[-1])]

        # The sample's RGB may later be tinted, multiplied or blended with several
        # layers. Preserve per-channel provenance across partial register writes.
        sample = opcode.startswith("sample")
        values = [0] * 4
        if sample:
            texture = self.texture_vars[args[1].split(".")[0]]
            if texture == self.albedo_texture:
                values = [1, 2, 4, 0]
            elif texture in self.specular_textures:
                values = [8, 16, 32, 0]
        else:
            for arg in args:
                for i, color in enumerate(channels(arg)):
                    values[i] |= color
        active = ["xyzw".index(ch) for ch in mask]
        for i in active:
            self.color_channels[register, "xyzw"[i]] = values[i]
        if len(mask) != 3:
            return None

        # A reflection is N * (-2 * dot(I,N)) + I. Read N before the destination
        # overwrites it. Nonreflective directional lighting instead normalizes N
        # immediately before computing its response to the lightmap.
        if self.has_probe and opcode == "mad" and mask in ("xyz", "xyw", "xzw", "yzw") and (
            re.fullmatch(r"r\d+\.[xyzw]{4}", args[0])
            and re.fullmatch(r"-r\d+\.([xyzw])\1\1\1", args[1])
            and re.fullmatch(r"r\d+\.[xyzw]{4}", args[2])
        ):
            self.lines.append(f"    surface_normal = ({self.operand(args[0])}).{mask};")
            self.captured.add("normal")
        if not self.has_probe and self.has_normal and opcode == "mul" and previous_rsq in args:
            self.captured.add("normal")
            return "surface_normal", mask
        if opcode == "mul" and args[0] == args[1]:
            # The shader squares the combined layers after blending detail and
            # wear. Take the linear result here, even in the xzw packing.
            linear_channels = [values[i] for i in active]
            if linear_channels == [1, 2, 4]:
                self.captured.add("diffuse")
                return "surface_diffuse", mask
            if linear_channels == [8, 16, 32]:
                self.captured.add("reflectance")
                return "reflectance", mask
        if opcode == "mad" and mask == "xyz" and args[2] == register + ".xyzx" and (
            (args[0] == args[1] and args[0].startswith("r")) or
            (self.has_heat and args[1].startswith("r") and self.previous_square == args[0])
        ):
            a, b = (self.operand(arg) for arg in args[:2])
            self.lines.append(f"    capture_emission(({a}).xyz * ({b}).xyz);")
            self.captured.add("emission")
        return None

    def operand(self, arg, integer=False):
        spring = re.fullmatch(r"cb0\[r(\d+)\.(\w) \+ 2\]\.([xyzw]+)", arg)
        if spring:
            index, component, mask = spring.groups()
            phase = f"f32(bitcast<u32>(r{index}.{component})) * 0.3926990817"
            return f"sin(vec4<f32>({self.scene}.game_time.w + {phase}) + vec4<f32>(0.0, 1.57079633, 0.0, 3.14159265)).{mask}"
        return super().operand(arg, integer)

    def write(self, dest, expression):
        # Only authored 2D material reads use the renderer's mip-scale override.
        sample = re.match(r"textureSample(?:Level|Grad)?\((\w+), ", expression)
        if sample and sample[1] in self.material_images:
            expression = expression.replace("textureSample(", f"sample_material({self.scene}.texture_mip_scale, ", 1)
        if "textureSampleLevel(reflection_probe," in expression:
            level = expression.rsplit(", ", 1)[1][:-1]
            expression = expression.rsplit(", ", 1)[0] + f", probe_mip(surface_normal, {level}))"
        guide = None
        opcode, args = self.instruction
        if self.stage == "vs":
            # This is the animated, camera-relative position just before projection.
            if opcode == "dp4" and args[1] == "cb0[36].xyzw":
                self.lines.append(f"    let primary_vertex = ({self.operand(args[0])}).xyz;")
                self.captured.add("position")
            if opcode == "mad" and dest.startswith("o") and dest.endswith(".w") and args[-1] == "l(1.000000)":
                self.primary_fog = dest
            if dest.startswith("o") and args[0].startswith("cb3[4]."):
                # Some techniques replace grid visibility with the vertex light alpha.
                self.primary_visibility = dest.split(".")[0] + ".w"
        else:
            guide = self.trace_inputs(dest)
            # The directional row occupies the last third of the lightmap. Its
            # sample order varies and many shaders overwrite the alpha immediately.
            if opcode == "mad" and "0.666667" in args[2] and "0.333333" in args[2]:
                self.directional_uv = dest.split(".")[0] + ".zwzz"
            self.previous_square = args[0] if opcode == "mul" and args[0] == args[1] else None
        visibility = sample and args[0] == self.directional_uv and args[1] == "t13.xyzw"
        occlusion = sample and sample[1] == self.occlusion_texture
        diffuse = sample and sample[1] == self.albedo_texture and "diffuse" not in self.captured
        value = super().write(dest, expression, capture=guide or visibility or occlusion or diffuse)
        if visibility:
            self.lines.append(f"    capture_primary_visibility({value}.a);")
            self.captured.add("visibility")
        if occlusion:
            # The lit omni and spot passes use red for the specular lobe.
            # Green is the independent reflection probe occlusion.
            self.lines.append(f"    capture_specular_occlusion({value}.r);")
        if guide and guide[0] == "reflectance":
            self.lines.append(f"    capture_reflectance({value}.{guide[1]});")
        elif guide:
            self.lines.append(f"    {guide[0]} = {value}.{guide[1]};")
        elif diffuse:
            self.lines.append(f"    surface_diffuse = {value}.rgb * {value}.rgb;")


def vertex_fields(vs, family):
    model = vs.model
    layers = family.split("_")[2:] if family.startswith("lit_sm_") else []
    # Some lightmapped MP families omit "sm" but still consume blended UVs.
    if not layers and family.startswith("lit_") and any(x[:2] == ("TEXCOORD", 3) for x in vs.inputs.values()):
        layers = family.split("_")[1:]
    extra = layers[1:]
    # The first normal uses the primary tangent frame, regardless of layer order.
    transforms = max(0, sum("n" in layer for layer in layers) - 1)
    vertex_lit = model and any(x[:2] == ("TEXCOORD", 1) for x in vs.inputs.values())
    fields = [
        (0, "position", 4), (1, "color", 4), (2, "uv", 2),
        (3, "normal", 4), (4, "tangent", 4),
    ]
    vs.fields = {
        ("POSITION", 0): "input.position",
        ("COLOR", 0): "input.color",
        ("TEXCOORD", 0): "vec4<f32>(input.uv, 0.0, 1.0)",
        ("NORMAL", 0): "input.normal",
        ("TEXCOORD", 2): "input.tangent",
    }
    if family == "wpc_cod7wetblend_7q54z448":
        # Mirage's fountain binds its tangent frame through two texcoords.
        vs.fields["TEXCOORD", 2] = "input.normal"
        vs.fields["TEXCOORD", 3] = "input.tangent"
    if vertex_lit:
        fields.append((5, "light", 4))
        vs.fields["TEXCOORD", 1] = "input.light"
    if not model:
        fields.append((5, "light", 2))
        vs.fields["TEXCOORD", 1] = "vec4<f32>(input.light, 0.0, 1.0)"
    if extra:
        fields.append((6, "layer_uv", 2 if len(extra) == 1 else 4))
        vs.fields["TEXCOORD", 3] = ("vec4<f32>(input.layer_uv, 0.0, 1.0)"
                                     if len(extra) == 1 else "input.layer_uv")
        if len(extra) == 3:
            fields.append((7, "third_uv", 2))
            vs.fields["TEXCOORD", 4] = "vec4<f32>(input.third_uv, 0.0, 1.0)"
        for i in range(transforms):
            fields.append((8 + i, "basis" + str(i), 4))
            vs.fields["TEXCOORD", 5 + i] = f"input.basis{i}"
    header = "struct SourceVertex {\n" + "".join(
        f"    @location({location}) {name}: vec{width}<f32>,\n" for location, name, width in fields
    ) + "}\n"
    return header, dict(uv=len(extra), transforms=transforms, vertex_lit=vertex_lit)


def texture_bindings(ps, technique, layout):
    ps.texture_vars, ps.sampler_vars = {}, {}
    textures = []
    header = ""
    slots = []
    for register, (name, dimension) in ps.resources.items():
        if not register.startswith("t"):
            continue
        assignment = re.search(r"\b" + re.escape(name) + r"\s*=\s*(?:material\.|sampler\.(?=resolvedPostSun;))(\w+);",
                               technique)
        slot = assignment[1] if assignment else name
        slots.append((slot, register, name, dimension))
    # Binding zero also supplies the albedo for ray hits in the hybrid renderer.
    priority = ["colorMap", "Diffuse_Map", "ColorMap", "diffuse_map", "Diffuse", "Emissive_Map", "Layer1Map"]
    # Group 2 has planar images followed by at most one cube, supplied by
    # either the material or the scene's reflection probe.
    slots.sort(key=lambda row: (row[3] == "cube",
                                priority.index(row[0]) if row[0] in priority else len(priority)))
    for slot, register, name, dimension in slots:
        if slot == "modelLightingSampler":
            layout["lighting"] = True
            variable, group, binding = "model_lighting", 3, 0
        elif slot == "floatZSampler":
            layout["depth"] = True
            variable, group, binding = "float_z", 3, 1
            header += "@group(3) @binding(0) var<uniform> frame: NativeFxFrame;\n"
        else:
            group, binding = 2, len(textures) * 2
            if layout["probe"] or layout.get("material_cube"):
                raise ValueError("Only one final cube is supported in a map material")
            if dimension == "3d":
                raise ValueError(f"Unsupported volume texture in map material: {slot}")
            if slot == "reflectionProbeSampler":
                if dimension != "cube":
                    raise ValueError("Reflection probes require a cube texture")
                layout["probe"] = True
                variable = "reflection_probe"
            else:
                if dimension == "cube":
                    layout["material_cube"] = True
                variable = f"image_{len(textures)}"
                textures.append(slot)
                if dimension == "2d" and slot not in CODE_IMAGES:
                    ps.material_images.add(variable)
                    if "specular" in slot.lower():
                        ps.specular_textures.add(variable)
                    if slot == "occlusionMap":
                        ps.occlusion_texture = variable
                    if not ps.albedo_texture:
                        ps.albedo_texture = variable
        if dimension not in ("2d", "3d", "cube"):
            raise ValueError(f"Unsupported {dimension} source image {name}")
        header += f"@group({group}) @binding({binding}) var {variable}: texture_{dimension}<f32>;\n"
        header += f"@group({group}) @binding({binding+1}) var {variable}_sampler: sampler;\n"
        ps.texture_vars[register] = variable
        for sr, (sn, _) in ps.resources.items():
            if sr.startswith("s") and sn == name:
                ps.sampler_vars[sr] = variable + "_sampler"
    if layout["depth"] and layout["lighting"]:
        raise ValueError("Depth and atlas must not share a bind group")
    # NativeWorldScene has no screen dimensions. Soft particles and water
    # bind the FX frame. Refraction without depth reads the resolved image.
    if not ps.model:
        if layout["depth"]:
            ps.code_constants[95] = "frame.render_target_size"
        elif "resolvedPostSun" in textures and "cb0[95]" in ps.body:
            image = textures.index("resolvedPostSun")
            ps.lines.append(f"    let size = vec2<f32>(textureDimensions(image_{image}));")
            ps.lines.append("    let target_size = vec4<f32>(size, vec2<f32>(1.0) / size);")
            ps.code_constants[95] = "target_size"
    return header, textures


def module(family, records, technique, model):
    constants = {}
    vs, ps = (MapPort(stage, records[stage], technique, model, constants) for stage in ("vs", "ps"))
    if "_cod7water" in family or family.startswith("wpc_sw4_3d_water_simple_"):
        vs.water_controls()
    if family == "wpc_sw4_3d_water_simple_e199ww6q" and not model:
        # No scripted lift or radial displacement is active on the base map.
        vs.code_constants.update({i: "vec4<f32>(0.0)" for i in range(127, 131)})
        ps.spillway_edges()
    fields, layout = vertex_fields(vs, family)
    layout.update(probe=False, lighting=False, depth=False)
    textures_header, textures = texture_bindings(ps, technique, layout)
    ps.has_probe = layout["probe"]
    ps.has_normal = any("normal" in name.lower() for name in textures)
    ps.has_heat = "EmberGlow_Reveal_Map" in textures
    geometry = "NativeModel" if model else "NativeWorld"
    header = fields + textures_header
    header += f"@group(0) @binding(0) var<uniform> scene: {geometry}Scene;\n"
    header += f"@group(1) @binding(0) var<uniform> object: {geometry}Object;\n"
    header += """struct SourceMaterial { values: array<vec4<f32>, 32>, alpha_test: vec4<f32> }
@group(2) @binding(24) var<uniform> material: SourceMaterial;
"""
    vert, pixel = vs.translate(), ps.translate()
    if (ps.has_probe or ps.has_normal) and "normal" not in ps.captured:
        raise ValueError(f"Missing ray tracing normal in {family}")
    layout["grid"] = "object.grid_lighting" in vert
    layout["script"] = "scripts." in vert + pixel
    layout["matrices"] = "draw." in vert + pixel
    layout["animated"] = ".game_time" in vert + pixel
    if layout["script"]:
        header += "@group(1) @binding(1) var<uniform> scripts: NativeModelScriptInputs;\n"
    if layout["matrices"]:
        header += "@group(1) @binding(2) var<uniform> draw: NativeModelDrawMatrices;\n"
    if layout["script"] and layout["matrices"]:
        raise ValueError("Mixed script and draw inputs")
    if len(constants) > 32 or len(textures) > (8 if model else 10):
        raise ValueError("Material exceeds native binding capacity")
    varyings = [i for i in vs.outputs if i != vs.output_builtin and f"input.v{i}" in pixel]
    primary = "unlit" not in family and (vs.primary_visibility is not None or "lightmapSamplerSecondary" in textures)
    # Pools and canals read the first two baked rows and compute fog per pixel.
    # They never sample the third (directional visibility) row for a primary pass.
    water = family.startswith((
        "wpc_cod7water_", "wpc_cod7debrisflow_", "wpc_cod7watershore_", "wpc_cod7waterflowreflect_",
        "wpc_cod7wetblend_7q54z448",
    ))
    if water and ps.directional_uv is None and vs.primary_fog is None:
        primary = False
    if ps.specular_textures and "reflectance" not in ps.captured:
        raise ValueError(f"Missing linear specular color in {family}")
    if primary and not (vs.primary_fog and "position" in vs.captured):
        raise ValueError(f"Missing primary light vertex or fog in {family}")
    if primary and not model and "visibility" not in ps.captured:
        raise ValueError(f"Missing directional lightmap sample in {family}")
    header += "struct SourceVaryings {\n    @builtin(position) position: vec4<f32>,\n"
    for i in varyings:
        header += f"    @location({i}) v{i}: vec4<f32>,\n"
    if primary:
        header += "    @location(13) primary: vec4<f32>,\n"
        if model:
            header += "    @location(14) visibility: f32,\n"
    # The translated pixel program supplies its own normal when present.
    # Only the remaining techniques need an extra vertex transform and varying.
    geometric = "normal" not in ps.captured
    if geometric:
        header += "    @location(12) geometric_normal: vec3<f32>,\n"
    header += """}
@vertex fn vertex(input: SourceVertex) -> SourceVaryings {
"""
    vert += f"\n    var result: SourceVaryings;\n    result.position = o{vs.output_builtin};\n"
    for i in varyings:
        vert += f"    result.v{i} = o{i};\n"
    if primary:
        vert += f"    result.primary = vec4<f32>(primary_vertex, {vs.primary_fog});\n"
        if model:
            vert += f"    result.visibility = {vs.primary_visibility};\n"
    if geometric:
        vert += """    let decoded = select(2.0 * input.normal.xyz, 2.0 * input.normal.xyz - vec3<f32>(2.0),
        input.normal.xyz >= vec3<f32>(0.5));
    result.geometric_normal = vec3<f32>(dot(decoded, object.world_rows[0].xyz),
        dot(decoded, object.world_rows[1].xyz), dot(decoded, object.world_rows[2].xyz));
"""
    vert += """    return result;
}
@fragment fn fragment(input: SourceVaryings) -> NativeOutput {
    var surface_diffuse = vec3<f32>(0.0);
"""
    if geometric:
        vert += "    let surface_normal = input.geometric_normal;\n"
    else:
        vert += "    var surface_normal: vec3<f32>;\n"
    pixel += """
    if material.alpha_test.x == 1.0 && !(o0.a > 0.0) { discard; }
    if material.alpha_test.x == 128.0 && o0.a < 0.501960813999176 { discard; }
    capture_diffuse(surface_normal, surface_diffuse);
"""
    if "Layer1Map" in textures or any(name in family for name in ("char_avogadro_main", "zombie_eyes", "digits_ammo")):
        pixel += "    capture_emission(o0.rgb);\n"
    if primary:
        visibility = "input.visibility" if model else "1.0"
        if ps.occlusion_amount:
            pixel += f"    capture_specular_occlusion({ps.occlusion_amount});\n"
        pixel += f"    return primary_output(o0, object.primary, input.primary.xyz, input.primary.w, {visibility}, {ps.scene}.hdr_control0.x);\n"
    else:
        pixel += "    return native_output(o0);\n"
    pixel += "}\n"
    return header + vert + pixel, dict(layout=layout, textures=textures, constants=list(constants.values()))


def validate(material, program):
    for slot in program["textures"]:
        if slot not in CODE_IMAGES:
            named(material["textures"], slot)
    for group in program["constants"]:
        for constant in group:
            named(material["constants"], constant["name"])
            offset, width = constant["offset"], constant["width"]
            if type(offset) is not int or type(width) is not int or offset < 0 or not 1 <= width <= 4 - offset:
                raise ValueError(f"Invalid constant {constant}")


def native_families():
    """Techsets selected directly by the native binder bypass map translation."""
    files = [RENDERING / "material.rs", *(RENDERING / "material").glob("*.rs")]
    families = {"mc_skycubemaphdr_1f117w7u"}
    for path in files:
        source = path.read_text(encoding="utf-8").partition("#[cfg(test)]")[0]
        families.update(re.findall(r'"((?:mc|mlv|wpc|wc|lit)_[a-zA-Z0-9_]+)"', source))
    return families


def materials(assets, world=None):
    if world is None:
        world = json.loads((assets / "world.json").read_bytes())
    names = {surface["materialFile"] for surface in world["surfaces"]}
    models = set()
    multiplayer = world.get("baseName", "").startswith("mp_")
    if multiplayer:
        models.update(surface["materialFile"] for entry in world["modelGeometry"].values()
                      for lod in entry["lods"] for surface in lod["surfaces"])
    else:
        catalog = json.loads((assets / "fx_catalog.json").read_bytes())
        names.update(
            "materials/" + visual["decal_materials"][1].lstrip(",") + ".json"
            for effect in catalog["effects"].values()
            for element in effect["elements"] if element["type"] == 11
            for visual in element["visuals"] if visual and visual.get("decal_materials")
        )
    for path in sorted((assets / "model_export").rglob("*.native_model")):
        model = json.loads(path.read_bytes())
        models.update(surface["materialFile"] for lod in model["lods"] for surface in lod["surfaces"])
    native = native_families()
    for model, files in ((False, names), (True, models)):
        for name in sorted(files):
            material = json.loads((assets / name).read_bytes())
            family = material["techniqueSet"]
            if multiplayer and material.get("cameraRegion") == "none":
                continue
            # The native world_shadow_only predicate recognizes this family only
            # for shadow volumes. Die Rise and Express use it on visible surfaces.
            visible_alpha = family == "wpc_unlit_alphatest_77419488" and material.get("cameraRegion") != "none"
            if family in native and not visible_alpha:
                continue
            yield family, name, model, material


def technique_name(family, techset, slot):
    # Encore's pond lit pass requires a second projected view and a float-Z
    # input that the world pipeline cannot bind. The same techset supplies
    # a standalone control-map pass using the shallow and deep water colors.
    if family.startswith("wpc_cod7waterflowreflect_") and slot == "lit":
        slot = "unlit"
    match = re.search(r'"' + slot + r'":\s*(?:"[^"\n]+":\s*)*(\w+);', techset)
    if not match:
        raise ValueError(f"Missing {slot} technique for {family}")
    return match[1]


def translate(family, records, technique, model, cache_dir):
    # Resolve overlays first. The same family and filenames can have different
    # bytecode in different maps. Only share identical inputs within this run.
    if cache_dir is not None:
        key = hashlib.sha256(json.dumps([family, model, technique]).encode())
        for record in records.values():
            key.update(hashlib.sha256(record["path"].read_bytes()).digest())
        entry = cache_dir / (key.hexdigest() + ".json")
        try:
            cached = entry.read_bytes()
        except FileNotFoundError:
            pass
        except PermissionError:
            # Windows can briefly lock a cache entry during publication.
            # Translate from the original bytecode without replacing that entry.
            cache_dir = None
        else:
            body, program, assembly = json.loads(cached)
            for stage, text in assembly.items():
                records[stage]["asm"].write_text(text)
            return body, program

    assembly = {}
    for stage, record in records.items():
        assembly[stage] = disassemble(record["path"])
        record["asm"].write_text(assembly[stage])
    body, program = module(family, records, technique, model)
    if cache_dir is not None:
        # Publish a complete record even when several maps compile it at once.
        with NamedTemporaryFile(dir=cache_dir, delete=False) as temporary:
            temporary.write(json.dumps([body, program, assembly]).encode())
        try:
            Path(temporary.name).rename(entry)
        except (FileExistsError, PermissionError):  # Another worker may have the entry open.
            Path(temporary.name).unlink()
    return body, program


def write_module(path, wesl):
    # Replace the file so a refresh never edits a hard-linked installation.
    temporary = path.with_suffix(".wesl.tmp")
    temporary.write_text(wesl, encoding="utf-8")
    temporary.replace(path)


def export(assets, oat, reports, zones, cache_dir=None):
    output = assets / "shaders"
    dump = reports / "map-shaders"
    output.mkdir(exist_ok=True)
    dump.mkdir(parents=True, exist_ok=True)
    if cache_dir is not None:
        cache_dir.mkdir(parents=True, exist_ok=True)
    header = common_source()
    search = [oat / zone for zone in reversed(zones)]

    def find(folder, filename):
        for root in search:
            path = root / folder / filename
            if path.is_file():
                return path
        raise FileNotFoundError(f"Missing {folder}/{filename} under {oat}")

    programs = {}
    coverage = {}
    for family, name, model, material in materials(assets):
        if family not in programs:
            if not re.fullmatch(r"\w+", family):
                raise ValueError(f"Invalid shader family {family}")
            techset = find("techsets", family + ".techset").read_text()
            slot = "emissive" if material["cameraRegion"].startswith("emissive") else "lit"
            selected = technique_name(family, techset, slot)
            technique = find("techniques", selected + ".tech").read_text()
            records = {}
            for stage, shader in re.findall(r'(vertex|pixel)Shader\s+4.0\s+"([^"]+)"', technique):
                prefix = "vs" if stage == "vertex" else "ps"
                path = find("shader_bin", prefix + "_" + shader + ".cso")
                asm = dump / (path.stem + ".asm")
                if prefix in records:
                    raise ValueError(f"Unexpected additional pass in {family}")
                records[prefix] = {"path": path, "asm": asm}
            try:
                body, program = translate(family, records, technique, model, cache_dir)
            except Exception as error:
                raise ValueError(f"Cannot translate {family} in {name}") from error
            wesl = header + body
            module_path = output / (family + ".wesl")
            if not module_path.is_file() or module_path.read_text(encoding="utf-8") != wesl:
                write_module(module_path, wesl)
            programs[family] = program
            coverage[family] = dict(model=model, technique=selected, materials=[])
        try:
            validate(material, programs[family])
        except ValueError as error:
            raise ValueError(f"Invalid binding for {name} in {family}: {error}") from error
        if material.get("sourceProgram") != programs[family]:
            material["sourceProgram"] = programs[family]
            path = assets / name
            # OAT exports can be hard-linked into the staging tree.
            staging = path.with_suffix(".program.tmp")
            staging.write_text(json.dumps(material, separators=(",", ":"), allow_nan=False), encoding="utf-8")
            staging.replace(path)
        coverage[family]["materials"].append(name)
    (reports / "map-shaders.json").write_text(json.dumps(coverage, indent=2), encoding="utf-8")
    return len(programs)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("assets", "oat", "reports"):
        parser.add_argument("--" + arg, type=Path, required=True)
    parser.add_argument("--multiplayer", help="Multiplayer map zone")
    parser.add_argument("--cache-dir", type=Path, help="Private shader cache shared only by maps in this run")
    args = parser.parse_args()
    if args.multiplayer:
        from mp_maps import SHARED
        zones = [*SHARED, args.multiplayer]
    else:
        zones = json.loads((args.assets / "fx_catalog.json").read_bytes())["zones"]
    print(export(args.assets, args.oat, args.reports, zones, args.cache_dir))
