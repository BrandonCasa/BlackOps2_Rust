"""Contract coverage for tracked map shaders, independent of any installed game."""
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import track_map_shaders as tracking
import dxbc_to_wesl as dxbc
import export_fx_shaders
from map_shaders import (
    MapPort, export, materials, module, named, native_families, technique_name,
    texture_bindings, validate, vertex_fields,
)


class RegisterWrites(unittest.TestCase):
    def setUp(self):
        self.port = object.__new__(dxbc.Port)
        self.port.temp = 0
        self.port.lines = []

    def test_overlapping_assignments_read_the_old_value_once(self):
        for mask, expected in [
            ("", "r0 = r0.wzyx;"),
            (".w", "r0.w = (r0.wzyx).w;"),
            (".xy", "r0 = vec4<f32>((r0.wzyx).xy, r0.zw);"),
            (".yz", "r0 = vec4<f32>(r0.x, (r0.wzyx).yz, r0.w);"),
            (".yzw", "r0 = vec4<f32>(r0.x, (r0.wzyx).yzw);"),
        ]:
            with self.subTest(mask=mask):
                self.port.write("r0" + mask, "r0.wzyx")
                self.assertEqual(self.port.lines.pop().strip(), expected)
                self.assertFalse(self.port.lines)

    def test_split_mask_and_guide_capture_reuse_one_texture_read(self):
        sample = "textureSample(image, linear, r0.xy)"
        for mask, capture in [("xzw", False), ("xyz", True), ("xyzw", True)]:
            with self.subTest(mask=mask):
                name = self.port.write("r0." + mask, sample, capture=capture)
                declaration, assignment = self.port.lines
                self.assertEqual(declaration.strip(), f"let {name} = {sample};")
                self.assertNotIn(sample, assignment)
                if mask == "xyzw":
                    self.assertEqual(assignment.strip(), f"r0 = {name};")
                else:
                    for c in "xyzw":
                        self.assertIn(f"{name if c in mask else 'r0'}.{c}", assignment)
                self.port.lines.clear()


class TextureInstructions(unittest.TestCase):
    @staticmethod
    def translate(opcode, extra="", dimension="cube"):
        port = object.__new__(dxbc.Port)
        port.stage = "ps"
        port.body = f"{opcode} r0.xyzw, r1.xyzx, t15.xyzw, s15{extra}"
        port.lines, port.temp = [], 0
        port.immediates = iter([(0xc0400000,)] if "l(" in extra else [])
        port.resources = {"t15": ("probe", dimension)}
        port.texture_vars = {"t15": "probe"}
        port.sampler_vars = {"s15": "probe_sampler"}
        return port.translate()

    def test_native_sample_lod_and_grad_keep_dimensions_and_operands(self):
        self.assertIn("textureSample(probe, probe_sampler, ((r1).xyzx).xyz)", self.translate("sample"))
        lod = self.translate("sample_l", ", l(-3)")
        self.assertIn("textureSampleLevel(probe, probe_sampler", lod)
        self.assertIn("-3", lod)
        grad = self.translate("sample_d", ", r2.xyzw, r3.xyzw", "2d")
        self.assertIn("textureSampleGrad(probe, probe_sampler", grad)
        self.assertIn("((r2).xyzw).xy, ((r3).xyzw).xy", grad)

    def test_reflection_probe_bias_remains_relative_to_implicit_lod(self):
        bias = self.translate("sample_b", ", l(-3)")
        self.assertIn("textureSampleBias(probe, probe_sampler, ((r1).xyzx).xyz", bias)
        self.assertIn("-3", bias)


class ShaderInputs(unittest.TestCase):
    def test_every_multiplayer_map_has_a_checked_catalog(self):
        from mp_maps import MAPS
        for level in MAPS:
            with self.subTest(level=level):
                modules = json.loads((tracking.catalog(level) / "shader_modules.json").read_bytes())
                self.assertTrue(modules)
                for source in modules.values():
                    if source.startswith("sha256:"):
                        self.assertRegex(source, r"^sha256:[0-9a-f]{64}$")
                    else:
                        self.assertTrue((tracking.SOURCES / source).is_file(), source)

    def test_tracked_programs_match_map_catalogs(self):
        programs = {
            path.relative_to(tracking.SOURCES).as_posix()
            for path in tracking.SOURCES.glob("*/*.wesl")
        }
        references = {
            program
            for catalog in tracking.CATALOGS.rglob("shader_modules.json")
            for program in json.loads(catalog.read_text(encoding="utf-8")).values()
            if not program.startswith("sha256:")
        }
        self.assertTrue(programs)
        self.assertEqual(references, programs)

    def test_source_vertex_inputs_preserve_zombie_layer_layouts(self):
        vs = self.inputs()
        vs.inputs = {0: ("TEXCOORD", 3), 1: ("TEXCOORD", 5)}
        _, layout = vertex_fields(vs, "lit_sm_r0c0n0s0_b1c1n1v1")
        self.assertEqual(layout, dict(uv=1, transforms=1, vertex_lit=False))
        self.assertEqual(vs.fields["TEXCOORD", 5], "input.basis0")
        vs.inputs = {}
        _, layout = vertex_fields(vs, "lit_r0c0n0s0")
        self.assertEqual(layout, dict(uv=0, transforms=0, vertex_lit=False))
        self.assertNotIn(("TEXCOORD", 3), vs.fields)

    def test_fountain_texcoords_are_a_tangent_frame_instead_of_a_second_uv(self):
        vs = self.inputs()
        vs.inputs = {4: ("TEXCOORD", 2), 5: ("TEXCOORD", 3)}
        _, layout = vertex_fields(vs, "wpc_cod7wetblend_7q54z448")
        self.assertEqual(layout, dict(uv=0, transforms=0, vertex_lit=False))
        self.assertEqual(vs.fields["TEXCOORD", 2], "input.normal")
        self.assertEqual(vs.fields["TEXCOORD", 3], "input.tangent")

    def test_lightmapped_blend_without_sm_still_addresses_the_auxiliary_uv(self):
        vs = self.inputs()
        vs.inputs = {0: ("TEXCOORD", 3)}
        _, layout = vertex_fields(vs, "lit_r0c0_t1c1n1")
        self.assertEqual(layout, dict(uv=1, transforms=0, vertex_lit=False))
        self.assertEqual(vs.fields["TEXCOORD", 3], "vec4<f32>(input.layer_uv, 0.0, 1.0)")

    @staticmethod
    def inputs(stage="vs", model=False, code=""):
        def init(port, record, shader_stage):
            port.text, port.stage = code, shader_stage
            port.body, port.lines = code, []
        with patch.object(dxbc.Port, "__init__", init):
            return MapPort(stage, {}, "", model, {})

    def test_scene_matrix_bindings_and_undeclared_code_constants(self):
        vertex = self.inputs()
        self.assertEqual(vertex.operand("cb0[38].xyzw"), "(scene.view_projection_rows[2]).xyzw")
        self.assertEqual(self.inputs(model=True).operand("cb0[20]"), "scene.world.hdr_control0")
        with self.assertRaises(KeyError):
            vertex.operand("cb0[120]")

    def test_bar_lights_use_base_emission_without_cloud_override(self):
        with patch("map_shaders.registers", return_value=[("cloudLayerControl0", 0, 544, 4)]):
            self.assertEqual(self.inputs("ps").operand("cb0[136]"), "vec4<f32>(0.0)")
        with self.assertRaises(KeyError):
            self.inputs("ps").operand("cb0[136]")

    def test_caustics_recover_world_space_from_camera_relative_positions(self):
        for model, scene in ((False, "scene"), (True, "scene.world")):
            self.assertEqual(
                self.inputs(model=model).operand("cb0[117].xyzx"),
                f"(vec4<f32>({scene}.camera_origin, 0.0)).xyzx",
            )

    def test_ocean_uses_separate_wave_controls_and_scene_time(self):
        vertex = self.inputs()
        vertex.water_controls()
        for i in range(120, 124):
            self.assertIn("6.28318531", vertex.operand(f"cb0[{i}]"))
        self.assertIn("scene.game_time.w", vertex.operand("cb0[124].w"))
        self.assertEqual(vertex.operand("cb0[125]"), "vec4<f32>(0.0)")
        self.assertEqual(vertex.operand("cb0[126]"), "vec4<f32>(0.0)")
        with self.assertRaises(KeyError):
            vertex.operand("cb0[127]")

    def translate_without_vertex_fog(self, family, *, mapped=False):
        vs = self.inputs()
        vs.inputs, vs.outputs, vs.output_builtin = {}, {}, 0
        vs.captured.add("position")
        vs.translate = lambda: "    var o0: vec4<f32>;"
        ps = self.inputs("ps")
        body = "    var o0: vec4<f32>;"
        if mapped:
            ps.captured.add("normal")
            body += "\n    surface_normal = vec3<f32>(0.0, 0.0, 1.0);"
        ps.translate = lambda: body
        with patch("map_shaders.MapPort", side_effect=[vs, ps]), patch(
            "map_shaders.texture_bindings", return_value=("", ["lightmapSamplerSecondary"])
        ):
            return module(family, {"vs": {}, "ps": {}}, "", False)

    def test_geometric_normal_only_interpolated_for_fallback(self):
        mapped, layout = self.translate_without_vertex_fog("wpc_cod7water_pool", mapped=True)
        plain, fallback = self.translate_without_vertex_fog("wpc_cod7water_pool")
        self.assertEqual(layout, fallback)
        self.assertNotIn("geometric_normal", mapped)
        self.assertIn("surface_normal = input.geometric_normal", plain)
        self.assertIn("result.geometric_normal =", plain)

    def test_particle_exports_match_common_inputs_and_share_flare_visibility(self):
        shaders = [tracking.RENDERING / "native_fx_source.wesl", *tracking.SOURCES.glob("*_fx.wesl")]
        for path in shaders:
            with self.subTest(shader=path.name):
                text = path.read_text(encoding="utf-8")
                self.assertTrue(text.startswith(export_fx_shaders.HEADER))
                self.assertEqual(text.count("let visible = native_flare_alpha("), text.count("result.flare_uv ="))
                self.assertEqual(text.count("soft_flare_sprite("), text.count("result.flare_uv ="))

    def test_regular_lightmap_requires_primary_fog_and_directional_coverage(self):
        with self.assertRaisesRegex(ValueError, "Missing primary light vertex or fog"):
            self.translate_without_vertex_fog("lit_sm_r0c0")

    def test_projection_registers_are_not_bound_on_regular_world_or_model_inputs(self):
        for model in (False, True):
            for index in (132, 133, 135):
                with self.assertRaises(KeyError):
                    self.inputs("ps", model=model).operand(f"cb0[{index}]")

    def test_material_tint_is_disabled_only_for_the_declared_scene_override(self):
        with patch("map_shaders.registers", return_value=[("materialColor", 0, 400, 4)]):
            self.assertEqual(self.inputs("ps").operand("cb0[100]"), "vec4<f32>(0.0)")
        with self.assertRaises(KeyError):
            self.inputs("ps").operand("cb0[100]")

    def test_two_row_pool_lightmap_preserves_its_own_fragment_fog(self):
        for family in ("wpc_cod7water_pool", "wpc_cod7debrisflow_canal", "wpc_cod7watershore_river",
                       "wpc_cod7wetblend_7q54z448"):
            source, _ = self.translate_without_vertex_fog(family)
            self.assertIn("return native_output(o0);", source)
            self.assertNotIn("primary_vertex", source)

    def test_water_technique_selection_keeps_distinct_authored_passes(self):
        techset = '"unlit": pool;\n"lit":\n"lit dlight glight": pool_refract;'
        self.assertEqual(technique_name("wpc_cod7waterflowreflect_pond", techset, "lit"), "pool")
        self.assertEqual(technique_name("wpc_cod7watershore_river", techset, "lit"), "pool_refract")
        self.assertEqual(technique_name("water", techset, "unlit"), "pool")
        self.assertEqual(technique_name("water", techset, "lit"), "pool_refract")
        with self.assertRaisesRegex(ValueError, "Missing emissive technique"):
            technique_name("water", techset, "emissive")

    def texture_inputs(self, name, assignment, code=""):
        ps = self.inputs("ps", code=code)
        ps.resources = {"t0": ("Diffuse", "2d"), "s0": ("Diffuse", ""),
                        "t1": (name, "2d"), "s1": (name, "")}
        layout = dict(lighting=False, depth=False, probe=False)
        source, textures = texture_bindings(ps, "Diffuse = material.colorMap; " + assignment, layout)
        return ps, source, textures

    def test_material_cube_uses_the_last_image_slot_without_a_scene_probe(self):
        ps = self.inputs("ps")
        ps.resources = {"t0": ("Environment", "cube"), "t1": ("colorMap", "2d")}
        layout = dict(lighting=False, depth=False, probe=False)
        source, textures = texture_bindings(ps, "Environment = material.envMap;", layout)
        self.assertEqual(textures, ["colorMap", "envMap"])
        self.assertEqual(ps.material_images, {"image_0"})
        self.assertTrue(layout["material_cube"])
        self.assertFalse(layout["probe"])
        self.assertIn("@group(2) @binding(2) var image_1: texture_cube<f32>", source)

    def test_a_second_cube_cannot_alias_the_probe_binding(self):
        ps = self.inputs("ps")
        ps.resources = {"t0": ("reflectionProbeSampler", "cube"), "t1": ("envMap", "cube")}
        with self.assertRaisesRegex(ValueError, "one final cube"):
            texture_bindings(ps, "", dict(lighting=False, depth=False, probe=False))

    def test_lightmaps_use_code_samplers_without_a_material_texture(self):
        ps, source, textures = self.texture_inputs("lightmapSamplerSecondary", "")
        self.assertEqual(textures, ["colorMap", "lightmapSamplerSecondary"])
        self.assertEqual(ps.material_images, {"image_0"})
        self.assertEqual(ps.sampler_vars["s1"], "image_1_sampler")
        self.assertIn("@group(2) @binding(3) var image_1_sampler: sampler", source)
        validate({"textures": [{"name": "colorMap"}]}, {"textures": textures, "constants": []})
        with self.assertRaisesRegex(ValueError, "Expected one colorMap binding"):
            validate({"textures": []}, {"textures": textures, "constants": []})

    def test_resolved_scene_aliases_retain_sampler_and_exclude_mip_override(self):
        for alias in ("refractMap", "ResolvedPostSun_Sampler_C0_P0"):
            ps, source, textures = self.texture_inputs(alias, f"{alias} = sampler.resolvedPostSun;")
            self.assertEqual(textures, ["colorMap", "resolvedPostSun"])
            self.assertEqual(ps.material_images, {"image_0"})
            self.assertEqual(ps.sampler_vars["s1"], "image_1_sampler")
            self.assertIn("@group(2) @binding(2) var image_1: texture_2d<f32>", source)
            validate({"textures": [{"name": "colorMap"}]}, {"textures": textures, "constants": []})

    def test_target_size_uses_the_uniforms_available_to_each_pass(self):
        self.assertEqual(self.inputs("ps", model=True).operand("cb0[95]"), "scene.target_size")
        water, _, _ = self.texture_inputs("floatZSampler", "")
        self.assertEqual(water.operand("cb0[95]"), "frame.render_target_size")
        glass, _, _ = self.texture_inputs("refract", "refract = sampler.resolvedPostSun;", "cb0[95].xyxx")
        self.assertEqual(glass.operand("cb0[95]"), "target_size")
        self.assertIn("textureDimensions(image_1)", glass.lines[0])
        self.assertIn("vec2<f32>(1.0) / size", glass.lines[1])
        with self.assertRaises(KeyError):
            self.inputs("ps").operand("cb0[95]")

    def test_soft_depth_reads_use_the_separate_effect_group(self):
        ps, source, textures = self.texture_inputs("floatZSampler", "")
        self.assertEqual(textures, ["colorMap"])
        self.assertEqual(ps.texture_vars["t1"], "float_z")
        self.assertIn("@group(3) @binding(0) var<uniform> frame: NativeFxFrame", source)
        self.assertIn("@group(3) @binding(1) var float_z: texture_2d<f32>", source)

    def test_spillway_preserves_following_instructions_and_rejects_unknown_prefixes(self):
        ps = self.inputs("ps")
        ps.body = "\n".join([
            "div r0.xy, v0.xyxx, cb0[95].xyxx", "sample r0.xyzw, r0.xyxx, t1.xyzw, s1",
            "max r0.x, r0.x, l(0)", "div r0.x, cb0[58].x, r0.x", "add r0.x, r0.x, -v1.w",
            "max r0.y, r0.x, l(0)", "div r0.y, l(1), r0.y", "min r0.y, r0.y, l(1)",
            "mul_sat r0.x, r0.y, r0.x", "add r0.y, -r0.x, l(1)", "mov o0.xyzw, l(2)",
        ])
        ps.resources = {"t1": ("floatZSampler", "2d"), "t2": ("EmissiveMap", "2d")}
        ps.immediates = iter([(0,)] * 5 + [(0x40000000,)])
        ps.spillway_edges()
        self.assertEqual(ps.operand("cb2[5]"), "vec4<f32>(0.0)")
        self.assertEqual(ps.operand("cb2[6]"), "vec4<f32>(0.0)")
        self.assertEqual(list(ps.immediates), [(0x3f800000, 0, 0, 0), (0x40000000,)])
        self.assertEqual(set(ps.resources), {"t2"})
        self.assertTrue(ps.body.endswith("mov o0.xyzw, l(2)"))
        with self.assertRaisesRegex(ValueError, "Unexpected spillway"):
            ps.spillway_edges()

    @staticmethod
    def reflection(dest, source, scale, camera):
        pixel = object.__new__(MapPort)
        pixel.instruction = "mad", [source, scale, camera]
        pixel.previous_rsq = None
        pixel.has_probe = True
        pixel.has_heat = False
        pixel.color_channels = {}
        pixel.lines = []
        pixel.captured = set()
        pixel.operand = lambda value: value
        pixel.trace_inputs(dest)
        return pixel.lines

    def test_probe_uses_filtered_mip_without_changing_material_cube_lod(self):
        pixel = self.inputs("ps")
        pixel.temp = 0
        pixel.texture_vars = {"t15": "reflection_probe", "t1": "image_1"}
        for slot, name in pixel.texture_vars.items():
            pixel.instruction = "sample_l", ["r1.xyzx", slot + ".xyzw", "s15", "r2.wwww"]
            pixel.write("r3.xyzw", f"textureSampleLevel({name}, cube_sampler, r1.xyz, r2.w)")
        code = "\n".join(pixel.lines)
        self.assertIn("reflection_probe, cube_sampler, r1.xyz, probe_mip(surface_normal, r2.w)", code)
        self.assertIn("image_1, cube_sampler, r1.xyz, r2.w", code)
        self.assertNotIn("import ", tracking.common_source())

    def test_probe_normal_requires_an_actual_signed_reflection(self):
        self.assertEqual(self.reflection("r1.xyz", "r2.xyzx", "r1.xxxx", "r3.xyzx"), [])
        self.assertEqual(self.reflection("r1.xyz", "r2.xyzx", "-r1.xyzw", "r3.xyzx"), [])
        self.assertEqual(self.reflection("r1.xy", "r2.xyzx", "-r1.xxxx", "r3.xyzx"), [])

    def test_probe_normal_follows_noncontiguous_reflection_register_channels(self):
        for mask, lanes in (("xyw", "xyxz"), ("xzw", "xxyz")):
            self.assertEqual(
                self.reflection(f"r1.{mask}", f"r2.{lanes}", "-r1.xxxx", f"r3.{lanes}"),
                [f"    surface_normal = (r2.{lanes}).{mask};"],
            )

    def test_capture_normal_before_reflection_overwrites_register(self):
        self.assertEqual(self.reflection("r4.xyz", "r4.xyzx", "-r1.wwww", "r2.xyzx"),
                         ["    surface_normal = (r4.xyzx).xyz;"])
        self.assertEqual(self.reflection("r4.xyz", "r4.xyzx", "r1.wwww", "r2.xyzx"), [])

    def test_tiled_ambient_occlusion_uses_the_packed_yzw_reflection(self):
        self.assertEqual(self.reflection("r5.yzw", "r4.xxyz", "-r3.wwww", "r1.xxyz"),
                         ["    surface_normal = (r4.xxyz).yzw;"])


class MaterialBindings(unittest.TestCase):
    def test_native_techsets_stay_out_of_the_map_translator(self):
        native = native_families()
        for family in (
            "mc_sw4_3d_weapon_camo_7q56e02q", "mc_sw4_3d_zm_elec_disc_w323fq8j",
            "wpc_unlit_replace_4688792e", "mc_sw4_3d_thermal_char_17f49w63",
            "mc_skycubemaphdr_1f117w7u",
        ):
            with self.subTest(family=family):
                self.assertIn(family, native)

    def test_anonymous_hash_is_valid_unless_another_slot_matches(self):
        hashed = {"name": None, "nameHash": 2875883048}
        self.assertIs(named([hashed], "Emissive_Amount"), hashed)
        with self.assertRaisesRegex(ValueError, "found 2"):
            named([hashed, {"name": "emissive_amount"}], "Emissive_Amount")

    def test_map_constants_must_fit_one_register(self):
        material = {"constants": [{"name": "tint"}]}
        for offset, width in [(-1, 1), (0, 0), (2, 3), (4, 1), (0, 1.5), (False, 1)]:
            binding = {"name": "tint", "offset": offset, "width": width}
            with self.subTest(binding=binding), self.assertRaisesRegex(ValueError, "Invalid constant"):
                validate(material, {"textures": [], "constants": [[binding]]})
        validate(material, {"textures": [], "constants": [[{"name": "tint", "offset": 2, "width": 2}]]})


class ShaderCatalog(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        self.library = root / "levels"
        self.reports = root / "reports"
        self.sources = root / "rendering/maps"
        self.gameplay = root / "gameplay"
        context = patch.multiple(tracking, SOURCES=self.sources, CATALOGS=self.gameplay)
        context.start()
        self.addCleanup(context.stop)

    def test_shared_translation_preserves_reports_and_rechecks_bindings_and_overlays(self):
        from test_dxbc_to_wesl import shader

        oat = self.library.parent / "oat"
        common = oat / "shared"
        cache = oat / "cache"
        tracking.write(common / "techsets/demo.techset", '"lit": example;')
        tracking.write(common / "techniques/example.tech",
                       'vertexShader 4.0 "demo"\npixelShader 4.0 "demo"\nimage = material.colorMap;')
        (common / "shader_bin").mkdir()
        for stage in ("vs", "ps"):
            (common / f"shader_bin/{stage}_demo.cso").write_bytes(shader())
        assembly = {
            "vs": "// Input signature:\n// POSITION 0 xyzw 0 NONE float\n// Output signature:\n"
                  "// SV_Position 0 xyzw 0 POS float\nvs_4_0\nmov o0, v0.xyzw\n",
            "ps": "// image texture float 2d t0 1\n// Input signature:\n// Output signature:\nps_4_0\nret\n",
        }

        def export_level(level, textures):
            assets, report = self.library / level, self.reports / level
            tracking.write(assets / "materials/example.json", json.dumps({
                "techniqueSet": "demo", "cameraRegion": "litOpaque", "textures": textures,
            }))
            tracking.write(assets / "world.json", json.dumps({
                "baseName": level, "surfaces": [{"materialFile": "materials/example.json"}], "modelGeometry": {},
            }))
            self.assertEqual(export(assets, oat, report, ["shared", level], cache), 1)
            return {
                path.relative_to(root): path.read_bytes()
                for root in (assets, report) for path in root.rglob("*")
                if path.is_file() and path.name != "world.json"
            }

        valid = [{"name": "colorMap"}]
        with patch("map_shaders.disassemble", side_effect=lambda p: assembly[p.name[:2]]) as disassemble:
            self.assertEqual(export_level("mp_first", valid), export_level("mp_second", valid))
            with self.assertRaisesRegex(ValueError, "Invalid binding"):
                export_level("mp_missing", [])
            self.assertEqual(disassemble.call_count, 2)
            read_bytes = Path.read_bytes

            def locked_entry(path):
                if path.parent == cache:
                    raise PermissionError(path)
                return read_bytes(path)

            with patch.object(Path, "read_bytes", locked_entry):
                recovered = export_level("mp_locked", valid)
            self.assertEqual(disassemble.call_count, 4)
            self.assertEqual(recovered, export_level("mp_after_lock", valid))
            self.assertEqual(disassemble.call_count, 4)
            override = oat / "mp_patch/shader_bin/ps_demo.cso"
            override.parent.mkdir(parents=True)
            override.write_bytes(b"invalid")
            with self.assertRaisesRegex(ValueError, "Cannot translate demo"):
                export_level("mp_patch", valid)

    def stage(self, level, family, body):
        assets, report = self.library / level, self.reports / level
        if level.startswith("mp_"):
            tracking.write(assets / "world.json", json.dumps({
                "baseName": level, "surfaces": [{"materialFile": "materials/example.json"}],
                "modelGeometry": {},
            }))
        tracking.write(assets / "shaders" / f"{family}.wesl", tracking.common_source() + body)
        tracking.write(assets / "materials/example.json", json.dumps({
            "techniqueSet": family, "sourceProgram": {"textures": [], "constants": [], "layout": {"probe": False}},
        }))
        tracking.write(report / "map-shaders.json", json.dumps({
            family: {"materials": ["materials/example.json"]},
        }))
        tracking.write(assets / "fx_shaders.json", "{}")
        tracking.write(assets / "native_fx_source.wesl", f"// {level}")

    def test_material_cube_cannot_be_rebound_as_a_planar_image_or_scene_probe(self):
        level = "mp_test"
        self.stage(level, "reflection",
                   "@group(2) @binding(0) var image_0: texture_2d<f32>;\n"
                   "@group(2) @binding(2) var image_1: texture_cube<f32>;\n")
        assets = self.library / level
        path = assets / "materials/example.json"
        material = json.loads(path.read_text())
        program = material["sourceProgram"]
        material["textures"] = [{"name": "colorMap"}, {"name": "envMap"}]
        tracking.refresh_multiplayer(self.library, self.reports, [level])

        def check(textures, *, probe=False, material_cube=False):
            program["textures"] = textures
            program["layout"] = dict(probe=probe, material_cube=material_cube)
            tracking.write(path, json.dumps(material))
            return tracking.check(level, assets, self.reports / level)

        with self.assertRaisesRegex(ValueError, "texture bindings"):
            check(["colorMap", "envMap"])
        with self.assertRaisesRegex(ValueError, "texture bindings"):
            check(["colorMap"], probe=True)
        with self.assertRaisesRegex(ValueError, "final material cube"):
            check([], material_cube=True)
        with self.assertRaisesRegex(ValueError, "final material cube"):
            check(["colorMap"], probe=True, material_cube=True)
        self.assertEqual(check(["colorMap", "envMap"], material_cube=True), 1)

    def test_three_zombie_maps_share_identical_programs_and_detect_drift(self):
        self.assertEqual(set(tracking.LEVELS), {"tranzit", "buried", "dierise"})
        for level in tracking.LEVELS:
            self.stage(level, "lit_" + level, "fn shared() {}\n")
        tracking.refresh(self.library, self.reports)
        for level in tracking.LEVELS:
            self.assertEqual(tracking.check(level, self.library / level, self.reports / level), 1)
        self.assertEqual(len(list((self.sources / "shared").glob("*.wesl"))), 1)
        level = "dierise"
        assets = self.library / level
        tracking.write(assets / "shaders/lit_dierise.wesl", "stale")
        with self.assertRaisesRegex(ValueError, "differs from the checked-in program"):
            tracking.check(level, assets, self.reports / level)
        tracking.write(assets / "fx_shaders.json", '{"changed":true}')
        with self.assertRaisesRegex(ValueError, "effect bindings differ"):
            tracking.check(level, assets, self.reports / level)

    def test_maps_never_share_same_name_with_different_code(self):
        for level in tracking.LEVELS:
            self.stage(level, "lit", f"// {level}\n")
        tracking.refresh(self.library, self.reports)
        for level in tracking.LEVELS:
            self.assertEqual((self.sources / level / "lit.wesl").read_text(), f"// {level}\n")

    def test_bsp_models_and_effects_supply_shader_families(self):
        assets = self.library / "buried"
        for name in ("floor", "stain", "cart"):
            tracking.write(assets / f"materials/{name}.json", json.dumps({"techniqueSet": name + "_shader"}))
        surface = {"materialFile": "materials/floor.json"}
        tracking.write(assets / "world.json", json.dumps({"surfaces": [surface, surface]}))
        model = {"lods": [{"surfaces": [{"materialFile": "materials/cart.json"}]}]}
        tracking.write(assets / "model_export/cart.native_model", json.dumps(model))
        stain = {"type": 11, "visuals": [{"decal_materials": [None, ",stain"]}]}
        tracking.write(assets / "fx_catalog.json", json.dumps({"effects": {"smoke": {"elements": [stain]}}}))
        self.assertEqual([(name, model) for name, _, model, _ in materials(assets)], [
            ("floor_shader", False), ("stain_shader", False), ("cart_shader", True),
        ])

    def test_alpha_test_family_can_be_visible_or_shadow_only(self):
        family = "wpc_unlit_alphatest_77419488"
        for level, region in (("zm_highrise", "emissiveTrans"), ("mp_express", "emissiveOpaque")):
            assets = self.library / level
            tracking.write(assets / "fx_catalog.json", '{"effects":{}}')
            tracking.write(assets / "world.json", json.dumps({
                "baseName": level, "modelGeometry": {},
                "surfaces": [{"materialFile": "visible.json"}, {"materialFile": "shadow.json"}],
            }))
            for filename, camera in (("visible.json", region), ("shadow.json", "none")):
                tracking.write(assets / filename, json.dumps({"techniqueSet": family, "cameraRegion": camera}))
            self.assertEqual([(f, name) for f, name, _, _ in materials(assets)], [(family, "visible.json")])

    def test_multiplayer_static_model_families_come_from_world_geometry(self):
        assets = self.library / "mp_raid"
        tracking.write(assets / "materials/cart.json", '{"techniqueSet":"cart_shader"}')
        model = {"lods": [{"surfaces": [{"materialFile": "materials/cart.json"},
                                        {"materialFile": "materials/canopy.json"}]}]}
        tracking.write(assets / "materials/canopy.json", json.dumps({
            "techniqueSet": "mlv_treecanopy_sm_4177e58w", "cameraRegion": "none",
        }))
        tracking.write(assets / "materials/gobo.json", '{"techniqueSet":"gobo","cameraRegion":"none"}')
        tracking.write(assets / "world.json", json.dumps({
            "baseName": "mp_raid", "surfaces": [{"materialFile": "materials/gobo.json"}],
            "modelGeometry": {"cart": model},
        }))
        self.assertEqual([(name, model) for name, _, model, _ in materials(assets)], [
            ("cart_shader", True),
        ])

    def test_multiplayer_reuses_existing_zombie_program_without_rewriting_it(self):
        body = "fn shared() {}\n"
        tracking.write(self.sources / "dierise/lit.wesl", body)
        self.stage("mp_raid", "another_family", body)
        self.stage("mp_drone", "another_family", "fn different() {}\n")
        tracking.refresh_multiplayer(self.library, self.reports, ["mp_raid", "mp_drone"])
        for level in ("mp_raid", "mp_drone"):
            self.assertEqual(tracking.check(level, self.library / level, self.reports / level), 1)
        raid = json.loads((tracking.catalog("mp_raid") / "shader_modules.json").read_bytes())
        self.assertEqual(raid, {"another_family": "dierise/lit.wesl"})
        self.assertEqual((self.sources / "dierise/lit.wesl").read_text(), body)
        drone = json.loads((tracking.catalog("mp_drone") / "shader_modules.json").read_bytes())
        self.assertEqual(drone, {"another_family": tracking.fingerprint("fn different() {}\n")})
        self.assertFalse(list((self.sources / "multiplayer").glob("*.wesl")))

    def test_checked_multiplayer_catalog_requires_bound_materials_and_exact_code(self):
        level = "mp_raid"
        assets, reports = self.library / level, self.reports / level
        self.stage(level, "test_lit", "fn lit() {}\n")
        tracking.refresh_multiplayer(self.library, self.reports, [level])
        tracking.write(assets / "materials/example.json", '{"techniqueSet":"test_lit"}')
        with self.assertRaisesRegex(ValueError, "Missing test_lit shader binding"):
            tracking.check(level, assets, reports)
        self.stage(level, "test_lit", "fn changed() {}\n")
        with self.assertRaisesRegex(ValueError, "differs from the checked-in program"):
            tracking.check(level, assets, reports)
        tracking.write(reports / "map-shaders.json", "{}")
        with self.assertRaisesRegex(ValueError, "families differ"):
            tracking.check(level, assets, reports)

    def test_shared_header_refresh_requires_a_verified_map_program(self):
        level = "mp_raid"
        assets, reports = self.library / level, self.reports / level
        body = "struct SourceVertex {\n    position: vec4f,\n}\n"
        self.stage(level, "test_lit", body)
        tracking.refresh_multiplayer(self.library, self.reports, [level])
        path = assets / "shaders/test_lit.wesl"
        current = tracking.text(path)
        stale = "// old lighting\n" + body
        tracking.write(path, stale)
        with self.assertRaisesRegex(ValueError, "program header"):
            tracking.check(level, assets, reports)
        self.assertEqual(tracking.text(path), stale)
        tracking.check(level, assets, reports, refresh_header=True)
        self.assertEqual(tracking.text(path), current)
        changed = stale + "fn changed() {}\n"
        tracking.write(path, changed)
        with self.assertRaisesRegex(ValueError, "program fingerprint"):
            tracking.check(level, assets, reports, refresh_header=True)
        self.assertEqual(tracking.text(path), changed)

    def test_multiplayer_verification_never_creates_or_replaces_a_catalog(self):
        level = "mp_raid"
        assets, reports = self.library / level, self.reports / level
        self.stage(level, "example_lit", "fn lit() {}\n")
        with self.assertRaisesRegex(ValueError, "no tracked shader catalog"):
            tracking.check(level, assets, reports)
        self.assertFalse(tracking.catalog(level).exists())
        tracking.refresh_multiplayer(self.library, self.reports, [level])
        self.assertEqual(tracking.check(level, assets, reports), 1)
        tracking.write(reports / "map-shaders.json", '{"example_lit":{"materials":[]}}')
        with self.assertRaisesRegex(ValueError, "shader coverage"):
            tracking.check(level, assets, reports)
        self.stage(level, "example_lit", "fn changed() {}\n")
        with self.assertRaisesRegex(ValueError, "differs from the checked-in program"):
            tracking.check(level, assets, reports)


if __name__ == "__main__":
    unittest.main()
