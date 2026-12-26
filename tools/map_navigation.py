"""Complete the PathData fields omitted by the interchange JSON."""
import json
import struct


def write_partitions(clip, source, assets):
    """Preserve the triangles of moving submodels such as the bridge spans."""
    partitions = {i for model in clip["cmodels"][1:] for i in model["partitions"]}
    materials = {leaf["partition"]: clip["materials"][leaf["materialIndex"]]
                 for leaf in clip["aabbTrees"] if not leaf["childCount"] and leaf["partition"] in partitions}
    indices = (source / clip["triFile"]).read_bytes()
    points = (source / clip["vertFile"]).read_bytes()
    result = {}
    for i in sorted(partitions):
        part = clip["partitions"][i]
        faces, vertices, remap = [], [], {}
        for j in range(part["firstTri"], part["firstTri"] + part["triCount"]):
            face = struct.unpack_from("<3H", indices, j * clip["triStride"])
            for index in face:
                if index not in remap:
                    x, y, z = struct.unpack_from("<3f", points, index * clip["vertStride"])
                    remap[index] = len(vertices)
                    vertices.append([x * .0254, z * .0254, -y * .0254])
            faces.append([remap[v] for v in face])
        material = materials[i]
        result[i] = dict(id=f"partition.{i}", contents=material["contents"] & 0xffffffff,
                         surface_flags=material["surfaceFlags"] & 0xffffffff, vertices=vertices, indices=faces)
    (assets / "brush_partitions.json").write_text(json.dumps(result, separators=(",", ":")), encoding="utf-8")


def write_endpoints(walk, assets):
    world, = [a for kind in ("gameworldmp", "gameworldsp") for a in walk.by_type(kind)]
    path = world.record["path"]
    nodes = path["nodes"]
    endpoints = {}
    for index in range(path["nodeCount"]):
        node = nodes[index]
        x, y = node.unpack("<2f", "constant.forward")
        endpoints[index] = {
            "forward": [x, 0.0, -y],
            "radius": node["constant.fRadius"],
            "minimum_use_distance_squared": node["constant.minUseDistSq"],
            "overlap": node["constant.wOverlapNode"],
        }
    (assets / "path_endpoints.json").write_text(json.dumps(endpoints, separators=(",", ":")),
                                                encoding="utf-8")
