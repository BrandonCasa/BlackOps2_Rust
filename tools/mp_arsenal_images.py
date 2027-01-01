"""Resolve the textures used by the multiplayer equipment catalog."""

import json
import shutil

from PIL import Image, ImageFilter
import mp_arsenal_catalog as catalog


class Images:
    def __init__(self, sources, output):
        self.output = output
        self.files = {path.stem: path for src in sources for path in (src / "images").glob("*.dds")}
        self.materials = {path.relative_to(src / "materials").with_suffix("").as_posix(): path
                          for src in sources for path in (src / "materials").rglob("*.json")}
        self.bindings = {}
        self.staged = {}
        self.surfaces = set()
        (output / "images").mkdir(parents=True, exist_ok=True)

    def textures(self, name):
        name = name.lstrip(",")
        if name not in self.bindings:
            material = json.loads(self.materials[name].read_bytes())
            self.bindings[name] = {s.get("name"): s["image"] for s in material["textures"]}
        return self.bindings[name]

    def require(self, name):
        if name not in self.staged:
            source = self.files.get(name)
            if not source:
                raise ValueError(f"Missing multiplayer texture {name}")
            destination = self.output / "images" / source.name
            shutil.copyfile(source, destination)
            self.staged[name] = "images/" + source.name
        return self.staged[name]

    def surface_textures(self):
        """Keep the MP pass, constants and texture slots lost in glTF conversion."""
        slots = {"colorMap", "normalMap", "specularMap", "occlusionMap", "detailMap",
                 "Color_Map", "Normal_Map", "Detail_Map", "Specular_Color_Map",
                 "Specular_Gloss_Map", "SpecularAndGloss", "Camo_Detail_Map"}
        images = set()
        for name in sorted(self.surfaces):
            path = self.materials[name]
            surface = json.loads(path.read_bytes())
            target = self.output / "materials" / (name + ".json")
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(json.dumps(surface, separators=(",", ":")), encoding="utf-8")
            for slot in surface["textures"]:
                if slot.get("name") in slots and slot["image"] != "$identitynormalmap":
                    images.add(slot["image"])
        return images

    def menu_textures(self, sources, items):
        labels = catalog.labels(sources)
        requested = {entry["id"] for key in ("weapons", "lethal", "tactical", "attachments",
                                             "perks", "scorestreaks", "wildcards", "camos")
                     for entry in items[key]} - {"none"}
        icons = {}
        for r in catalog.table(sources, "statstable.csv"):
            if r[12] not in ("0", "1"):
                continue
            key = catalog.short_id(r, labels.get(r[3], ""))
            if key in requested:
                icons[key] = r[6]
        for r in catalog.table(sources, "attachmenttable.csv"):
            key = catalog.option_id(r[4])
            if key in requested:
                icons[key] = r[6]
        if missing := requested - icons.keys():
            raise ValueError(f"Missing menu bindings: {sorted(missing)}")
        for key, material in icons.items():
            name = self.textures(material).get("colorMap", material) if material in self.materials else material
            if name.endswith("_32") and name[:-3] in self.files:
                name = name[:-3]
            if name.startswith("ks_menu_") and name.endswith("_64") and name[:-3] + "_256" in self.files:
                name = name[:-3] + "_256"
            icons[key] = name + "_big" if name + "_big" in self.files else name
        return icons

    def write_icons(self, icons):
        output = self.output / "icons"
        output.mkdir(exist_ok=True)
        for key, texture in icons.items():
            with Image.open(self.files[texture]) as image:
                icon = image.convert("RGBA")
                # The large BC1 previews use a black matte. The small alpha sprites
                # use different poses, so derive coverage from the full-size image.
                if texture.startswith("menu_mp_weapons_") and texture.endswith("_big") and icon.getextrema()[3][0] == 255:
                    mask = icon.convert("L").point(lambda x: min(255, max(0, (x - 2) * 32)))
                    mask = mask.filter(ImageFilter.MaxFilter(3)).filter(ImageFilter.MinFilter(3))
                    icon.putalpha(mask)
                icon.save(output / (key + ".png"))

    def write_scopes(self, guns, variants):
        output = self.output / "scopes"
        output.mkdir(exist_ok=True)
        shaders = {record["adsOverlayShader"] for source in (guns, variants)
                   for record in source.values() if record.get("adsOverlayShader")}
        for name in sorted(shaders):
            image = self.textures(name)["colorMap"]
            shutil.copyfile(self.files[image], output / (name + ".dds"))

    def finish(self, material):
        maps = self.textures(material)
        if "Layer1Map" in maps:
            return "toxic", [maps["Layer1Map"], maps["Layer2Map"], maps["Layer3Map_Off"]]
        if "SparkleMap" in maps:
            return "diamond", [maps["SparkleMap"], maps["WarpMap"]]
        if "Ember" in maps:
            return "ember", [maps[k] for k in ("colorMap", "Ember", "RevealMap", "Heat_Map")]
        if "Glow_Map" in maps:
            return "glow", [maps["colorMap"], maps["Glow_Map"]]
        metallic = any(key in material for key in ("gold", "diamond", "armor", "etching"))
        return ("metal" if metallic else "paint"), [maps["colorMap"]]

    def camos(self, sources, items):
        # Weapon option numbers select separate pattern and replacement-material pools.
        options = [(items["camos"][int(r[0])]["id"], int(r[3]), int(r[4]) - 1)
                   for r in catalog.table(sources, "weaponoptions.csv")
                   if r[1] == "camo" and int(r[0])]
        definitions = {p.stem: p for src in sources for p in (src / "camo").glob("*.json")}
        bindings, finishes = {}, {}

        def bind(base, key, effect, textures, scale_offset, material=None):
            # A receiver and an attachment can share images but have different
            # material constants, normal maps or specular/gloss maps.
            signature = (effect, material, *textures)
            index = finishes.setdefault(signature, len(finishes))
            uv = [round(v, 6) for v in scale_offset]
            bindings.setdefault(base, {})[key] = dict(finish=index, uv=uv)

        for path in definitions.values():
            camo = json.loads(path.read_bytes())
            if not camo["camoSets"] and not camo["camoMaterials"]:
                continue
            bases = {}
            for group in camo["camoMaterials"]:
                for entry in group["materials"]:
                    for pair in entry["materialOverrides"]:
                        name = pair["baseMaterial"].lstrip(",")
                        if name in self.materials:
                            detail = self.textures(name).get("colorDetailMap")
                            if detail in ("camo_off_pattern", "camo_off_solid", "weapon_camo_neutral"):
                                bases[name] = detail == "camo_off_solid"
            for key, kind, index in options:
                if kind == 0:
                    pattern = camo["camoSets"][index]
                    scale, offset = pattern["patternScale"], pattern["patternOffset"]
                    for name, solid in bases.items():
                        image = pattern["solidCamoImage" if solid else "patternCamoImage"]
                        uv = [1, 1, 0, 0] if solid else [scale, scale, offset["x"], offset["y"]]
                        bind(name, key, "paint", [image], uv)
                else:
                    for entry in camo["camoMaterials"][index]["materials"]:
                        for pair in entry["materialOverrides"]:
                            base = pair["baseMaterial"].lstrip(",")
                            material = pair["camoMaterial"].lstrip(",")
                            self.surfaces.add(material)
                            effect, images = self.finish(material)
                            bind(base, key, effect, images, entry["shaderConsts"][:4], material)
        styles = [dict(effect=kind, material=material, textures=[self.require(t) for t in images])
                  for kind, material, *images in finishes]
        expected = {item["id"] for item in items["camos"]} - {"none"}
        if set().union(*(b.keys() for b in bindings.values())) != expected:
            raise ValueError("Incomplete multiplayer camo bindings")
        return dict(bindings=bindings, finishes=styles)

    def recover(self, sources, zone, temporary, required):
        """Some DLC and faction images live in an iPak from a different zone."""
        from scripts.cod import backends
        from native_images import _sources
        missing = required - self.files.keys()
        if not missing:
            return
        temporary.mkdir(exist_ok=True, parents=True)
        for src in reversed(sources):
            if not missing:
                break
            needs = {line[6:] for path in (src / "zone_source").glob("*.zone")
                     for line in path.read_text(encoding="utf-8", errors="replace").splitlines()
                     if line.startswith("image,")} & missing
            if not needs:
                continue
            path = str(zone / (src.name + ".ff"))
            walk = backends.for_fastfile(path).walk(path)
            walk.check()
            rows, _, _ = _sources([walk], names=needs)
            for row in rows:
                name = row["name"]
                path = temporary / (name + ".dds")
                path.write_bytes(row["dds"])
                self.files[name] = path
                missing.remove(name)
            del walk
        if missing:
            raise ValueError(f"Could not resolve required multiplayer textures: {sorted(missing)}")
