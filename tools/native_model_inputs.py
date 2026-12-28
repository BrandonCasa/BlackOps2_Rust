"""Preserve original T6 geometry and deformation inputs without glTF conversion."""
import struct
import json


def local_translations(model):
    """00785ea0 adds packed 12-byte XModel.trans XYZ to each non-root's keys."""
    roots, count = model["numRootBones"], model["numBones"]
    source = model["trans"]
    data = bytes(source.bytes()) if source is not None else b""
    assert 0 <= roots <= count and len(data) >= (count - roots) * 12, "Incomplete source local translations"
    return [[0.0, 0.0, 0.0] for _ in range(roots)] + [
        list(struct.unpack_from("<3f", data, index * 12)) for index in range(count - roots)
    ]


MOVERS = {
    "p6_zm_bu_target",
    "p6_anim_zm_hr_elevator_common", "p6_anim_zm_hr_elevator_freight", "p6_zm_bu_hedge_gate",
    "veh_t6_civ_bus_zombie", "p6_anim_zm_buildable_tramplesteam",
    "p6_anim_zm_buildable_turbine", "p6_anim_zm_buildable_pap",
    "p6_anim_zm_magic_box", "p6_anim_zm_buildable_etrap", "p6_anim_zm_buildable_turret",
    "t6_wpn_zmb_chopper", "t6_wpn_zmb_subwoofer", "t6_wpn_zmb_shield_world",
}


def collision_triangles(surface, *, bounds_tolerance=.01):
    """Recover model-space collision triangles from plane and barycentric coordinates."""
    def cross(a, b):
        return [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]

    def dot(a, b):
        return sum(x*y for x, y in zip(a, b))

    low, high = surface.unpack("<3f", "mins"), surface.unpack("<3f", "maxs")
    for triangle in surface["collTris"] or ():
        plane, s, t = [triangle.unpack("<4f", name) for name in ("plane", "svec", "tvec")]
        axes = [cross(s[:3], t[:3]), cross(t[:3], plane[:3]), cross(plane[:3], s[:3])]
        determinant = dot(plane[:3], axes[0])
        assert abs(determinant) > 1e-12, "Degenerate native mover collision triangle"
        points = [[sum(axis[i]*value for axis, value in zip(axes, (plane[3], s[3]+u, t[3]+v)))/determinant
                   for i in range(3)] for u, v in ((0, 0), (1, 0), (0, 1))]
        assert all(low[i] - bounds_tolerance <= p[i] <= high[i] + bounds_tolerance
                   for p in points for i in range(3)), "Mover collision plane coordinates exceed their native bounds"
        normal = cross([b-a for a,b in zip(points[0], points[1])], [b-a for a,b in zip(points[0], points[2])])
        if dot(normal, plane[:3]) < 0:
            points[1], points[2] = points[2], points[1]
        yield points


def export_collision(model, destination, name, bones):
    vertices, triangles, parts = [], [], []
    for surface in model["collSurfs"] or ():
        if not surface["contents"] & 1:
            continue
        bone = surface["boneIdx"]
        first_triangle = len(triangles)
        for points in collision_triangles(surface):
            first = len(vertices)
            vertices.extend(points)
            triangles.append([first, first+1, first+2])
        if len(triangles) > first_triangle:
            parts.append(dict(bone=bones[bone], start=first_triangle, end=len(triangles)))
    if not triangles and name not in ("veh_t6_dlc_mkiv_tank", "veh_t6_civ_bus_zombie",
                                      "p6_anim_zm_hr_elevator_common", "p6_anim_zm_hr_elevator_freight"):
        return
    assert triangles, f"{name}: original mover collision surfaces are required"
    path = destination / f"model_export/{name}.collision.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps({"vertices":vertices, "triangles":triangles, "parts":parts}, separators=(",", ":")), encoding="utf-8")


def export_model(walk, asset, destination):
    from scripts.cod.iw5.dumpers import xmodel
    from scripts.cod.materials import material_file_stem

    model = asset.record
    names = xmodel.bone_names(walk, model)
    if asset.name == "veh_t6_dlc_mkiv_tank" or asset.name in MOVERS:
        export_collision(model, destination, asset.name, names)
    assert len(names) == model["numBones"], f"{asset.name}: incomplete bone names"
    streams = {name: bytearray() for name in ("vertices", "indices", "blends", "tension")}
    result = {
        "bounds": [list(model.unpack("<3f", key)) for key in ("mins", "maxs")],
        "boneNames": names,
        "rootBoneCount": model["numRootBones"],
        "localTranslations": local_translations(model),
        "lodRampType": model["lodRampType"],
        "lods": [],
    }
    if asset.name.startswith("c_zom_") and model["boneInfo"]:
        result["boneInfo"] = [struct.unpack_from("<10f", bone.bytes()) for bone in model["boneInfo"]]
    handles = list(model["materialHandles"])
    for lod in range(model["numLods"]):
        first = model[f"lodInfo[{lod}].surfIndex"]
        surfaces = xmodel.surfaces(model, lod)
        assert surfaces is not None, f"{asset.name}: missing LOD {lod} surfaces"
        output = {"dist": model[f"lodInfo[{lod}].dist"], "surfaces": []}
        for index, surface in enumerate(surfaces):
            vertex_count, triangle_count = surface["vertCount"], surface["triCount"]
            vertices = bytes(surface["verts0"].bytes())
            indices = bytes(surface["triIndices"].bytes())
            assert len(vertices) == vertex_count * 32, f"{asset.name}: PACKED32 size"
            assert len(indices) == triangle_count * 6, f"{asset.name}: index size"
            assert all(i < vertex_count for (i,) in struct.iter_unpack("<H", indices)), f"{asset.name}: triangle bounds"
            rigid = [
                {key: entry[key] for key in ("boneOffset", "vertCount", "triOffset", "triCount")}
                for entry in surface["vertList"] or ()
            ]
            assert len(rigid) == surface["vertListCount"], f"{asset.name}: rigid list count"
            counts = list(surface["vertInfo.vertCount"])
            assert len(counts) == 4 and all(n >= 0 for n in counts), f"{asset.name}: blend buckets"
            blend = surface["vertInfo.vertsBlend"]
            blends = bytes(blend.bytes()) if blend is not None else b""
            assert len(blends) == sum((2 * n + 1) * count * 2 for n, count in enumerate(counts)), f"{asset.name}: blend size"
            if rigid or blends:
                assert sum(r["vertCount"] for r in rigid) + sum(counts) == vertex_count, f"{asset.name}: skin coverage"
            for entry in rigid:
                assert entry["boneOffset"] % 64 == 0 and entry["boneOffset"] // 64 < len(names), f"{asset.name}: rigid bone"
                assert entry["triOffset"] + entry["triCount"] <= triangle_count, f"{asset.name}: rigid triangle range"
            at = 0
            for influence_count, count in enumerate(counts, start=1):
                for _ in range(count):
                    values = struct.unpack_from(f"<{2 * influence_count - 1}H", blends, at)
                    for offset in (values[0], *values[1::2]):
                        assert offset % 64 == 0 and offset // 64 < len(names), f"{asset.name}: blended bone"
                    at += 2 * len(values)
            tension = surface["vertInfo.tensionData"]
            tension_bytes = bytes(tension.bytes()) if tension is not None else b""
            material = handles[first + index]
            output["surfaces"].append({
                "vertexByteOffset": len(streams["vertices"]),
                "firstIndex": len(streams["indices"]) // 2,
                "vertexCount": vertex_count, "triCount": triangle_count,
                "baseVertIndex": surface["baseVertIndex"], "flags": surface["flags"],
                "material": material.name.lstrip(","),
                "materialFile": "materials/" + material_file_stem(material.name.lstrip(",")) + ".json",
                "materialDrawSurf": material.record["info.drawSurf.packed"],
                "rigidLists": rigid, "blendVertexCounts": counts,
                "blendByteOffset": len(streams["blends"]), "blendByteLength": len(blends),
                "tensionByteOffset": len(streams["tension"]), "tensionByteLength": len(tension_bytes),
            })
            for key, value in (("vertices", vertices), ("indices", indices), ("blends", blends), ("tension", tension_bytes)):
                streams[key].extend(value)
        result["lods"].append(output)
    base = model["baseMat"]
    base_bytes = bytes(base.bytes()) if base is not None else b""
    assert len(base_bytes) == len(names) * 32, f"{asset.name}: bind matrix size"
    streams["bind"] = base_bytes
    for key, contents in streams.items():
        path = f"model_export/{asset.name}.native.{key}.bin"
        output_path = destination / path
        output_path.parent.mkdir(parents=True, exist_ok=True)
        output_path.write_bytes(contents)
        result[key + "File"] = path
    (destination / f"model_export/{asset.name}.native_model").write_text(
        json.dumps(result, separators=(",", ":")), encoding="utf-8"
    )
    return result
