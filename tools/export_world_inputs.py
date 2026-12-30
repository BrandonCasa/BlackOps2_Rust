"""Keep original world shader inputs through the existing typed zone exporter."""
import json
import struct
import sys
from pathlib import Path

assets, external, zone, reports = map(Path, sys.argv[1:])
sys.path.insert(0, str(external))
from scripts.cod import backends
from scripts.cod.t6.dumpers import gfxworld, material, rawfile
from scripts.cod.materials import material_file_stem
from scripts.cod.iw5.dumpers import xmodel
from native_model_inputs import export_model
from native_visibility import export_visibility
from native_images import source_walks, stage_source_images
from zombie_maps import zones_for

backend = backends.for_fastfile(str(zone))
walk = backend.walk(str(zone))
walk.check()
multiplayer = zone.stem.startswith("mp_")
asset, = walk.by_type("gfxworld")
world = asset.record
surfaces, vertices, indices = gfxworld.convert(world)
data = gfxworld.manifest(asset, surfaces, world["draw.vertexCount"])
# Keep gfxworld.write's count checks when feeding the same manifest directly
# to multiplayer collision, without a second vertex conversion and disk dump.
if len(surfaces) != data["surfaceCount"] or len(data["models"]) != data["modelCount"]:
    raise ValueError(f"{asset.name}: inconsistent surface or brush model count")
if len(indices) != 2 * data["indexCount"] or len(data["staticModels"]) != data["staticModelCount"]:
    raise ValueError(f"{asset.name}: inconsistent index or static model count")
for key, packed in (("vertexFile", vertices), ("indexFile", indices)):
    destination = assets / data[key]
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_bytes(packed)
del vertices, indices, packed

if multiplayer:
    import mp_maps
    import mp_props
    props, static_collision = mp_maps.gameplay(zone, assets, backend, world=data)
elif zone.stem != "zm_tomb":
    from map_navigation import write_endpoints
    write_endpoints(walk, assets)
if not multiplayer:
    material.write(walk, str(assets))


def stage_ordinary_visions(walks):
    required = {f"vision/{zone.stem}.vision"}
    if zone.stem == "zm_tomb":
        required.update(("vision/zm_tomb_rain.vision", "vision/zm_tomb_snow.vision"))
    elif zone.stem == "zm_transit":
        required = {"vision/zm_transit_base_off.vision", "vision/zm_transit_base_on.vision"}
    elif zone.stem == "zm_highrise":
        required.update(("vision/zm_highrise_off.vision", "vision/zm_highrise_on.vision"))
    found = set()
    for source_walk in walks:
        for source_asset in source_walk.by_type("rawfile"):
            if source_asset.name not in required and not (
                zone.stem != "zm_tomb" and source_asset.name.startswith("vision/")
                and source_asset.name.endswith(".vision")
            ):
                continue
            path = assets / source_asset.name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(rawfile.contents(source_asset))
            found.add(source_asset.name)
        yield source_walk
    assert required <= found, f"Missing original ordinary vision files: {sorted(required - found)}"


if multiplayer:
    layers = list(stage_ordinary_visions(mp_maps.layers(zone, walk)))
    mp_props.export(assets, layers, props, static_collision)
sky_model = world["skyBoxModel"]
assert sky_model, f"{zone.stem} GfxWorld has no authored sky model"
data["sky"] = {"model": sky_model}
export_visibility(world, assets)

for stream in (0, 1):
    source = world[f"draw.vd{stream}.data"]
    packed = bytes(source.bytes()) if source is not None else b""
    assert len(packed) == world[f"draw.vertexDataSize{stream}"], f"World stream {stream} size"
    name = f"{asset.name}.gfxworld_vd{stream}.bin"
    destination = assets / name
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_bytes(packed)
    data[f"vertexDataFile{stream}"] = name

# Material alone does not identify a draw binding.
for surface_index, (output, source) in enumerate(zip(data["surfaces"], world["dpvs.surfaces"], strict=True)):
    output["materialFile"] = "materials/" + material_file_stem(output["material"]) + ".json"
    output["reflectionProbeIndex"] = source["reflectionProbeIndex"]
    output["primaryLightIndex"] = source["primaryLightIndex"] & 255
    output["flags"] = source["flags"] & 255
    output["sourceSurfaceIndex"] = surface_index
    output["materialDrawSurf"] = source["material"].record["info.drawSurf.packed"]
    output["materialSortKey"] = source["material"].record["info.sortKey"]
    output["vertexDataOffset0"] = source["tris.vertexDataOffset0"]
    output["vertexDataOffset1"] = source["tris.vertexDataOffset1"]
    output["bounds"] = [list(source.unpack("<3f", f"bounds[{i}]")) for i in (0, 1)]
data["reflectionProbes"] = [
    {
        "origin": list(probe.unpack("<3f", "origin")),
        "lightingSH": list(probe.unpack("<12f", "lightingSH")),
        "reflectionImage": probe["reflectionImage"].name,
        "mipLodBias": probe["mipLodBias"],
        "probeVolumes": [
            [list(volume.unpack("<4f", f"volumePlanes[{i}]")) for i in range(6)]
            for volume in probe["probeVolumes"] or ()
        ],
    }
    for probe in world["draw.reflectionProbes"]
]
data["reflectionCells"] = []
for cell in world["cells"]:
    probes = cell["reflectionProbes"]
    indices = list(bytes(probes.bytes())) if probes is not None else []
    assert len(indices) == (cell["reflectionProbeCount"] & 255)
    assert all(i < len(data["reflectionProbes"]) for i in indices)
    data["reflectionCells"].append(indices)
assert len(data["reflectionCells"]) == world["dpvsPlanes.cellCount"]
data["reflectionPlanes"] = [
    [*plane.unpack("<3f", "normal"), plane["dist"]]
    for plane in world["dpvsPlanes.planes"]
]
assert len(data["reflectionPlanes"]) == world["planeCount"]
node_bytes = bytes(world["dpvsPlanes.nodes"].bytes())
assert len(node_bytes) == world["nodeCount"] * 2
data["reflectionNodes"] = [value for (value,) in struct.iter_unpack("<H", node_bytes)]

data["outdoorImage"] = world["outdoorImage"].name if world["outdoorImage"] is not None else None
data["outdoorLookupMatrix"] = [
    list(world.unpack("<4f", f"outdoorLookupMatrix[{row}]")) for row in range(4)
]

coefficients = world["lightGrid.coeffs"]
coefficient_bytes = bytes(coefficients.bytes()) if coefficients is not None else b""
assert len(coefficient_bytes) == world["lightGrid.coeffCount"] * 54
coefficient_name = f"{asset.name}.lightgrid_coeffs.bin"
(assets / coefficient_name).write_bytes(coefficient_bytes)
data["lightGridCoefficientsFile"] = coefficient_name
data["lightGridCoefficientCount"] = world["lightGrid.coeffCount"]

grid = {
    key: world[f"lightGrid.{key}"]
    for key in ("sunPrimaryLightIndex", "offset", "rowAxis", "colAxis",
                "rawRowDataSize", "entryCount", "colorCount", "coeffCount",
                "skyGridVolumeCount")
}
grid["mins"] = list(world.unpack("<3H", "lightGrid.mins"))
grid["maxs"] = list(world.unpack("<3H", "lightGrid.maxs"))
assert grid["rowAxis"] in range(3) and grid["colAxis"] in range(3)
assert grid["rowAxis"] != grid["colAxis"]
assert all(a <= b for a, b in zip(grid["mins"], grid["maxs"]))
row_count = grid["maxs"][grid["rowAxis"]] - grid["mins"][grid["rowAxis"]] + 1
grid_streams = {}
for field, size in (
    ("rowDataStart", row_count * 2),
    ("rawRowData", grid["rawRowDataSize"]),
    ("entries", grid["entryCount"] * 4),
    ("colors", grid["colorCount"] * 168),
    ("skyGridVolumes", grid["skyGridVolumeCount"] * 40),
):
    source = world[f"lightGrid.{field}"]
    packed = bytes(source.bytes()) if source is not None else b""
    assert len(packed) == size, f"Original light-grid {field} size"
    name = f"{asset.name}.lightgrid_{field}.bin"
    (assets / name).write_bytes(packed)
    grid[field + "File"] = name
    grid_streams[field] = packed

# Row offsets count four-byte units.
raw_rows = grid_streams["rawRowData"]
for (row_offset,) in struct.iter_unpack("<H", grid_streams["rowDataStart"]):
    if row_offset == 0xffff:
        continue
    at = row_offset * 4
    assert at + 12 <= len(raw_rows), "Original light-grid row header range"
    column, width, z_min, z_count, first_entry = struct.unpack_from("<4HI", raw_rows, at)
    at += 12
    consumed = 0
    while consumed < width:
        assert at + 2 <= len(raw_rows), "Original light-grid run range"
        columns, height = struct.unpack_from("<BB", raw_rows, at)
        assert columns > 0 and consumed + columns <= width, "Original light-grid run width"
        if height:
            stride = 4 if z_count > 255 else 3
            assert at + stride <= len(raw_rows), "Original light-grid height range"
            z_offset = struct.unpack_from("<H" if z_count > 255 else "<B", raw_rows, at + 2)[0]
            assert z_offset + height <= z_count, "Original light-grid run height"
            assert first_entry + columns * height <= grid["entryCount"], "Original light-grid entries range"
        else:
            stride = 2
        first_entry += columns * height
        consumed += columns
        at += stride
for colors_index, primary_light, visibility in struct.iter_unpack("<HBB", grid_streams["entries"]):
    assert colors_index < max(grid["coeffCount"], grid["colorCount"]), "Original light-grid sample index"
grid["coefficientsFile"] = coefficient_name
data["lightGrid"] = grid
model_vertex_lighting = bytearray()
for output, source in zip(data["staticModels"], world["dpvs.smodelDrawInsts"], strict=True):
    output["cullDist"] = source["cullDist"]
    output["colorsIndex"] = source["colorsIndex"]
    output["visibility"] = source["visibility"] & 255
    output["reflectionProbeIndex"] = source["reflectionProbeIndex"] & 255
    output["primaryLightIndex"] = source["primaryLightIndex"] & 255
    output["vertexLighting"] = []
    for lod in range(4):
        count = source[f"lmapVertexInfo[{lod}].numLmapVertexColors"]
        colors = source[f"lmapVertexInfo[{lod}].lmapVertexColors"]
        assert colors is not None or count == 0, "Missing static-model vertex lighting"
        packed = bytes(colors.bytes()) if colors is not None else b""
        assert len(packed) == count * 4, "Original model vertex-lighting byte count"
        output["vertexLighting"].append({"byteOffset": len(model_vertex_lighting), "vertexCount": count})
        model_vertex_lighting.extend(packed)
lighting_name = f"{asset.name}.model_vertex_lighting.bin"
(assets / lighting_name).write_bytes(model_vertex_lighting)
data["modelVertexLightingFile"] = lighting_name

# ComWorld owns primary lights. GfxWorld supplies the sun override.
common_world, = walk.by_type("comworld")
primary_lights = list(common_world.record["primaryLights"] or ())
assert len(primary_lights) == common_world.record["primaryLightCount"]
assert len(primary_lights) == world["primaryLightCount"]


def primary_light(light):
    result = {name: light[name] for name in (
        "type", "canUseShadowMap", "exponent", "priority", "cullDist", "useCookie",
        "shadowmapVolume", "radius", "cosHalfFovOuter", "cosHalfFovInner",
        "cosHalfFovExpanded", "rotationLimit", "translationLimit", "mipDistance",
        "dAttenuation", "roundness", "defName",
    )}
    for name in ("color", "dir", "origin"):
        result[name] = list(light.unpack("<3f", name))
    for name in ("diffuseColor", "falloff", "angle", "aAbB", "cookieControl0",
                 "cookieControl1", "cookieControl2"):
        result[name] = list(light.unpack("<4f", name))
    return result


data["primaryLights"] = [primary_light(light) for light in primary_lights]
data["sunPrimaryLightIndex"] = world["sunPrimaryLightIndex"]
sun = world["sunLight"]
data["sunLight"] = {
    "type": sun["type"],
    "dir": list(sun.unpack("<3f", "dir")),
    "diffuseColor": list(sun.unpack("<4f", "diffuseColor")),
} if sun is not None else None
data["lightDefinitions"] = {}
light_definition_names = {light["defName"] for light in primary_lights if light["defName"] is not None}
for surface in data["surfaces"]:
    assert surface["primaryLightIndex"] < len(primary_lights), "World primary-light index"
for placement in data["staticModels"]:
    assert placement["primaryLightIndex"] < len(primary_lights), "Model primary-light index"

water_materials = [surface["material"] for surface in data["surfaces"]
                   if surface["material"] == "wpc/zm_tm_water_slow"]
data["waterTechniques"] = []
if water_materials:
    water, = (item for item in walk.by_type("material") if item.name == water_materials[0])
    technique_set = water.record["techniqueSet"].record
    for slot in range(36):
        technique = technique_set[f"techniques[{slot}]"]
        if technique is not None:
            data["waterTechniques"].append({
                "slot": slot, "name": technique["name"], "flags": technique["flags"],
                "passCount": technique["passCount"],
            })

for placement in data["staticModels"]:
    placement["model"] = placement["model"].lstrip(",")
requested_models = {placement["model"] for placement in data["staticModels"]}
data["modelGeometry"] = {}


def export_static_model(model_asset):
    model = model_asset.record
    model_data = {
        "bounds": [list(model.unpack("<3f", key)) for key in ("mins", "maxs")],
        "lods": [],
    }
    vertices, triangles = bytearray(), bytearray()
    handles = list(model["materialHandles"])
    for lod in range(model["numLods"]):
        lod_data = {"dist": model[f"lodInfo[{lod}].dist"], "surfaces": []}
        first = model[f"lodInfo[{lod}].surfIndex"]
        for index, surface in enumerate(xmodel.surfaces(model, lod)):
            vertex_bytes = bytes(surface["verts0"].bytes())
            index_bytes = bytes(surface["triIndices"].bytes())
            assert len(vertex_bytes) == surface["vertCount"] * 32
            assert len(index_bytes) == surface["triCount"] * 6
            source_material = handles[first + index]
            lod_data["surfaces"].append({
                "vertexByteOffset": len(vertices), "firstIndex": len(triangles) // 2,
                "vertexCount": surface["vertCount"], "triCount": surface["triCount"],
                "baseVertIndex": surface["baseVertIndex"], "flags": surface["flags"],
                "material": source_material.name.lstrip(","),
                "materialFile": "materials/" + material_file_stem(source_material.name.lstrip(",")) + ".json",
                "materialDrawSurf": (None if source_material.name.startswith(",")
                                     else source_material.record["info.drawSurf.packed"]),
            })
            vertices.extend(vertex_bytes)
            triangles.extend(index_bytes)
        model_data["lods"].append(lod_data)
    for key, suffix, contents in (("vertexFile", "vertices", vertices), ("indexFile", "indices", triangles)):
        name = f"model_export/{model_asset.name}.{suffix}.bin"
        destination = assets / name
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(contents)
        model_data[key] = name
    assert model_asset.name not in data["modelGeometry"], "Duplicate original static model"
    data["modelGeometry"][model_asset.name] = model_data


fx_materials = set()
if not multiplayer:
    fx_catalog = json.loads((assets / "fx_catalog.json").read_text(encoding="utf-8"))
    fx_materials.update(fx_catalog["materials"])
model_materials = set()
source_materials = {}
draw_surfaces = {}
source_attachments = {}
material_names = material.ZoneNames()
dynamic_models = {}
models = assets / "model_export"
dynamic_names = {
    path.relative_to(models).as_posix().rsplit("_lod", 1)[0]
    for path in models.rglob("*_lod*.glb")
}
if zone.stem == "zm_tomb":
    bindings = Path(__file__).with_name("origins_model_animation_bindings.json")
    dynamic_names.update(json.loads(bindings.read_bytes()))
dynamic_names.add(sky_model)
if multiplayer:
    dynamic_names.update(prop["model"] for prop in props)


mp_surfaces = {surface['material'].lstrip(',') for surface in data['surfaces']} if multiplayer else set()


def export_zone_inputs(source_walk):
    for model_asset in source_walk.by_type("xmodel"):
        if model_asset.name in requested_models and model_asset.name not in data["modelGeometry"]:
            export_static_model(model_asset)
        if model_asset.name not in dynamic_names:
            continue
        dynamic_models[model_asset.name] = export_model(source_walk, model_asset, assets)
        for model_material in model_asset.record["materialHandles"]:
            model_materials.add(model_material.name.lstrip(","))
    for light in source_walk.by_type("lightdef"):
        if light.name not in light_definition_names:
            continue
        data["lightDefinitions"][light.name] = {
            "attenuationImage": (light.record["attenuation.image"].name
                                 if light.record["attenuation.image"] is not None else None),
            "attenuationSamplerState": light.record["attenuation.samplerState"] & 255,
            "lmapLookupStart": light.record["lmapLookupStart"],
        }
    for source_material in source_walk.by_type("material"):
        # Comma records reference earlier zones. Only concrete definitions can override them.
        if source_material.name.startswith(","):
            continue
        draw_surfaces[source_material.name] = source_material.record["info.drawSurf.packed"]
        source_materials[source_material.name] = material.material_json(source_material, material_names)
        if source_material.name in mp_surfaces:
            definition = source_materials[source_material.name]
            mp_maps.forward_water(definition)
            if definition["techniqueSet"] == "wpc_cod7water_we876z2f":
                data["waterTechniques"] = mp_maps.water_techniques(source_material)
    for attachment in source_walk.by_type("attachment"):
        if attachment.name.startswith(","):
            continue
        record = attachment.record
        source_attachments[attachment.name] = {
            "mmsWeapon": bool(record["mmsWeapon"]),
            "mmsInScope": bool(record["mmsInScope"]),
            "mmsFOV": record["mmsFOV"],
            "mmsAspect": record["mmsAspect"],
            "mmsMaxDist": record["mmsMaxDist"],
        }


if multiplayer:
    for source_walk in layers:
        export_zone_inputs(source_walk)
else:
    def image_sources():
        # The image order is the model order plus an optional DLC loading zone.
        # Consume both in one pass without retaining all of TranZit's districts.
        model_zones = set(zones_for(zone))
        for source_walk in stage_ordinary_visions(source_walks(zone, walk)):
            if Path(source_walk.path).stem in model_zones:
                export_zone_inputs(source_walk)
            yield source_walk

    image_report = stage_source_images(image_sources(), assets)
    image_report_path = reports / "native-images.json"
    image_report_path.parent.mkdir(parents=True, exist_ok=True)
    image_report_path.write_text(json.dumps(image_report, indent=2) + "\n", encoding="utf-8")
    print("Restored source images:", image_report["counts"], flush=True)

assert set(data["modelGeometry"]) == requested_models, (
    f"Missing original static model streams: {sorted(requested_models - data['modelGeometry'].keys())}"
)
if multiplayer:
    mp_props.visible_surfaces(assets, data, dynamic_models, source_materials)

# baseVertIndex addresses LOD colors independently of the PACKED32 byte offset.
for placement in data["staticModels"]:
    lods = data["modelGeometry"][placement["model"]]["lods"]
    for lod_index, lighting in enumerate(placement["vertexLighting"]):
        count = lighting["vertexCount"]
        if count == 0:
            continue
        assert lod_index < len(lods), "Vertex lighting references a missing model LOD"
        for surface in lods[lod_index]["surfaces"]:
            assert surface["baseVertIndex"] + surface["vertexCount"] <= count, (
                f"Incomplete vertex lighting: {placement['model']} LOD {lod_index} "
                f"surface {surface['material']}"
            )

for model in data["modelGeometry"].values():
    for lod in model["lods"]:
        for surface in lod["surfaces"]:
            name = surface["material"]
            model_materials.add(name)
            if surface["materialDrawSurf"] is None:
                surface["materialDrawSurf"] = draw_surfaces[name]

required_materials = fx_materials | model_materials | {
    surface["material"].lstrip(",") for surface in data["surfaces"]
}
assert required_materials <= source_materials.keys(), (
    f"Missing original material definitions: {sorted(required_materials - source_materials.keys())}"
)
for name in sorted(required_materials):
    destination = assets / "materials" / (material_file_stem(name) + ".json")
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_text(json.dumps(source_materials[name], separators=(",", ":")), encoding="utf-8")
print(f"Original FX material definitions: {len(fx_materials)}")
if zone.stem == "zm_tomb":
    assert "mms" in source_attachments, "Missing original MMS attachment inputs"
(assets / "source-attachments.json").write_text(
    json.dumps(source_attachments, separators=(",", ":")), encoding="utf-8"
)
assert set(dynamic_models) == dynamic_names, f"Missing native dynamic models: {sorted(dynamic_names - set(dynamic_models))}"
(assets / "native_models.json").write_text(json.dumps(dynamic_models, separators=(",", ":")), encoding="utf-8")
print(f"Original dynamic model inputs: {len(dynamic_models)}")


def fog(record):
    result = {name: record[name] for name in (
        "baseDist", "halfDist", "baseHeight", "halfHeight", "sunFogPitch",
        "sunFogYaw", "sunFogInner", "sunFogOuter", "fogOpacity", "sunFogOpacity",
    )}
    for name in ("fogColor", "sunFogColor"):
        result[name] = list(record.unpack("<3f", name))
    return result


data["fogTransitionTime"] = world["sunParse.fogTransitionTime"]
data["initWorldFog"] = fog(world["sunParse.initWorldFog[0]"])
data["worldFogVolumes"] = [
    {
        "mins": list(volume.unpack("<3f", "mins")),
        "maxs": list(volume.unpack("<3f", "maxs")),
        "control": volume["control"],
        "controlEx": volume["controlEx"],
        "fogTransitionTime": volume["fogTransitionTime"],
        "volumeWorldFog": fog(volume["volumeWorldFog[0]"]),
    }
    for volume in world["worldFogVolumes"] or ()
]
data["worldFogModifierVolumes"] = [
    {
        **{name: volume[name] for name in (
            "control", "controlEx", "minX", "minY", "minZ", "maxX", "maxY", "maxZ",
            "transitionTime", "depthScale", "heightScale",
        )},
        "colorAdjust": list(volume.unpack("<4f", "colorAdjust")),
    }
    for volume in world["worldFogModifierVolumes"] or ()
]
data["exposureVolumes"] = [
    {name: volume[name] for name in (
        "control", "exposure", "luminanceIncreaseScale", "luminanceDecreaseScale",
        "featherRange", "featherAdjust",
    )}
    for volume in world["exposureVolumes"] or ()
]
for name in ("worldFog", "worldFogModifier", "exposure"):
    data[name + "VolumePlanes"] = [
        list(plane.unpack("<4f", "plane"))
        for plane in world[name + "VolumePlanes"] or ()
    ]

data["shadowGeometry"] = []
data["staticModelCount"] = world["dpvs.smodelCount"]
for geometry in world["shadowGeom"] or ():
    def indices(member, count):
        source = geometry[member]
        assert source is not None or count == 0, f"Missing shadow geometry {member}"
        return [value for (value,) in source.view(0, count).unpack("<H")] if count else []

    surface_indices = indices("sortedSurfIndex", geometry["surfaceCount"])
    model_indices = indices("smodelIndex", geometry["smodelCount"])
    assert all(index < world["surfaceCount"] for index in surface_indices)
    assert all(index < world["dpvs.smodelCount"] for index in model_indices)
    data["shadowGeometry"].append({"surfaceIndices": surface_indices, "staticModelIndices": model_indices})
assert len(data["shadowGeometry"]) == world["primaryLightCount"], "Original primary-light shadow geometry count"
data["shadowMapVolumes"] = [
    {"control": volume["control"]} for volume in world["shadowMapVolumes"] or ()
]
data["shadowMapVolumePlanes"] = [
    list(plane.unpack("<4f", "plane")) for plane in world["shadowMapVolumePlanes"] or ()
]

destination = assets / "world.json"
destination.write_text(json.dumps(data, separators=(",", ":")), encoding="utf-8")
if multiplayer:
    mp_maps.textures(zone, assets, reports, layers, data, source_materials, required_materials)
print(f"World shader inputs: {len(surfaces)} surfaces, "
      f"{len(data['reflectionProbes'])} probes, {len(data['worldFogVolumes'])} fog volumes, "
      f"{len(data['worldFogModifierVolumes'])} fog modifiers, "
      f"{len(data['exposureVolumes'])} exposure volumes")
