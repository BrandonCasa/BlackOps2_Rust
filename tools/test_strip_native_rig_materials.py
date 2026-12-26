import unittest

from strip_native_rig_materials import strip_materials


class RigMaterials(unittest.TestCase):
    def test_drop_texture_extensions_without_removing_geometry_extensions(self):
        names = ["KHR_texture_basisu", "KHR_texture_transform", "EXT_texture_webp",
                 "EXT_texture_avif", "MSFT_texture_dds", "KHR_materials_unlit"]
        rig = {"textures": [{}], "materials": [{}], "extensionsRequired": names,
               "extensionsUsed": names + ["KHR_mesh_quantization"]}
        strip_materials(rig)
        self.assertEqual(rig, {"extensionsUsed": ["KHR_mesh_quantization"]})
        strip_materials(rig)
        self.assertEqual(rig, {"extensionsUsed": ["KHR_mesh_quantization"]})
