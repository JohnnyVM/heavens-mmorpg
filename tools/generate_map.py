"""Generate the placeholder visual map from its authoritative rectangular geometry."""
import json
import struct
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MAPS = ROOT / "resources" / "maps"


def generate(name):
    path = MAPS / name / (name + ".json")
    data = json.loads(path.read_text())
    blob = bytearray()
    document = {"asset": {"version": "2.0", "generator": "Heavens map generator"},
                "scene": 0, "scenes": [{"nodes": []}], "nodes": [], "meshes": [],
                "materials": [], "bufferViews": [], "accessors": []}

    def material(name, color):
        document["materials"].append({"name": name, "pbrMetallicRoughness": {
            "baseColorFactor": [*color, 1], "metallicFactor": 0, "roughnessFactor": 0.9}})
        return len(document["materials"]) - 1

    def accessor(values, fmt, component, kind, target, limits=False):
        while len(blob) % 4:
            blob.append(0)
        offset = len(blob)
        flat = [v for row in values for v in row] if kind == "VEC3" else values
        blob.extend(struct.pack("<" + fmt * len(flat), *flat))
        view = len(document["bufferViews"])
        document["bufferViews"].append({"buffer": 0, "byteOffset": offset,
                                         "byteLength": len(blob)-offset, "target": target})
        item = {"bufferView": view, "componentType": component, "count": len(values), "type": kind}
        if limits:
            item.update(min=[min(v[i] for v in values) for i in range(3)],
                        max=[max(v[i] for v in values) for i in range(3)])
        document["accessors"].append(item)
        return len(document["accessors"]) - 1

    def box(name, x0, x1, y0, y1, z0, z1, mat, *, top_only=False, open_axis=None, omit_bottom=False, bottom_only=False):
        faces = [((0, 0, 1), [(x0,y0,z1),(x1,y0,z1),(x1,y1,z1),(x0,y1,z1)]),
                 ((0, 0,-1), [(x1,y0,z0),(x0,y0,z0),(x0,y1,z0),(x1,y1,z0)]),
                 ((1, 0, 0), [(x1,y0,z1),(x1,y0,z0),(x1,y1,z0),(x1,y1,z1)]),
                 ((-1,0, 0), [(x0,y0,z0),(x0,y0,z1),(x0,y1,z1),(x0,y1,z0)]),
                 ((0, 1, 0), [(x0,y1,z1),(x1,y1,z1),(x1,y1,z0),(x0,y1,z0)]),
                 ((0,-1, 0), [(x0,y0,z0),(x1,y0,z0),(x1,y0,z1),(x0,y0,z1)])]
        positions, normals, indices = [], [], []
        for normal, vertices in faces:
            # Ground overlays need only their top face. Buried bases cannot be seen.
            if bottom_only and normal[1] != -1:
                continue
            if top_only and normal[1] != 1:
                continue
            if open_axis is not None and normal[open_axis]:
                continue
            if (y0 == 0 or omit_bottom) and normal[1] == -1:
                continue
            base = len(positions)
            positions.extend(vertices)
            normals.extend([normal] * 4)
            indices.extend(base + i for i in [0,1,2,0,2,3])
        p = accessor(positions, "f", 5126, "VEC3", 34962, True)
        n = accessor(normals, "f", 5126, "VEC3", 34962)
        i = accessor(indices, "H", 5123, "SCALAR", 34963)
        mesh = len(document["meshes"])
        document["meshes"].append({"primitives": [{"attributes": {"POSITION": p, "NORMAL": n}, "indices": i, "material": mat}]})
        document["scenes"][0]["nodes"].append(len(document["nodes"]))
        document["nodes"].append({"name": name, "mesh": mesh})

    safe = material("Safe zone stone", [0.28,0.48,0.52])
    stone = material("Obstacle stone", [0.55,0.48,0.36])
    border = material("Boundary", [0.24,0.29,0.32])
    def rect(name, r, bottom, top, mat, *, top_only=False):
        box(name, r["min"][0], r["max"][0], bottom, top, r["min"][1], r["max"][1], mat, top_only=top_only)
    for zone in data["zones"]:
        rect(zone["name"], zone, -0.2, 0, material(zone["name"], zone["color"]), top_only=True)
    wood = material("Timber", [0.36, 0.18, 0.08])
    plaster = material("Lime plaster", [0.89, 0.75, 0.53])
    tile = material("Terracotta", [0.55, 0.15, 0.07])
    pasture = material("Pasture", [0.37, 0.51, 0.18])
    for area in data["areas"]:
        if area["kind"] == "safe":
            rect("Safe zone", area, 0, 0.015, safe, top_only=True)
        elif area["kind"] == "training":
            rect("Training yard", area, 0, 0.015, material("Packed sand", [0.61, 0.43, 0.24]), top_only=True)
            lane = material("Shooting lane", [0.4, 0.27, 0.13])
            stripe = material("Distance marker", [0.95, 0.84, 0.55])
            x, z = area["max"][0] - 4, area["min"][1] + 2
            box("Lane", x-1.6, x+1.6, 0, 0.019, z, z+15, lane, top_only=True)
            for distance in (5, 10, 14):
                mark = z + distance
                box(f"{distance} m", x-1.6, x+1.6, 0, 0.023, mark-0.04, mark+0.04, stripe, top_only=True)
        elif area["kind"] == "pasture":
            rect("Pasture", area, 0, 0.012, pasture, top_only=True)
    posts = set()
    for i, obstacle in enumerate(data["obstacles"]):
        label = f"Obstacle {i+1}"
        x, z = obstacle["min"]
        end_x, end_z = obstacle["max"]
        if obstacle.get("kind") == "fence":
            # Share the corner posts and terminate each rail at the post, not inside it.
            across = end_x - x > end_z - z
            length = end_x - x if across else end_z - z
            count = max(1, round(length / 1.5))
            spacing = (length - 0.2) / count
            for n in range(count + 1):
                px = x + (spacing * n if across else 0)
                pz = z + (0 if across else spacing * n)
                key = (round(px, 5), round(pz, 5))
                if key not in posts:
                    box("Post", px, px + 0.2, 0, 1.18, pz, pz + 0.2, wood)
                    posts.add(key)
                if n == count:
                    continue
                for y in (0.36, 0.86):
                    if across:
                        box(label, px + 0.2, px + spacing, y, y + 0.16, pz + 0.045, pz + 0.155, wood, open_axis=0)
                    else:
                        box(label, px + 0.045, px + 0.155, y, y + 0.16, pz + 0.2, pz + spacing, wood, open_axis=2)
        elif obstacle.get("kind") == "cottage":
            # Recess the plaster behind the timber and keep the facing panels outside it.
            inset = 0.04
            box(label, x + inset, end_x - inset, 0, 2.8, z + inset, end_z - inset, plaster)
            for px in (x, end_x - 0.18):
                for pz in (z, end_z - 0.18):
                    box("Beam", px, px + 0.18, 0, 2.79, pz, pz + 0.18, wood)
            face = end_x - inset if x < -20 else x + inset
            center = (z + end_z) / 2
            box("Door", face - 0.02, face + 0.02, 0, 2.1, center - 0.55, center + 0.55, wood)
            for pz in (center - 1.25, center + 1.25):
                box("Window", face - 0.03, face + 0.03, 1, 1.9, pz - 0.35, pz + 0.35, wood)
            # Cover the eaves from below, leaving the wall footprint open.
            for lo, hi in ((x - 0.2, x + inset), (end_x - inset, end_x + 0.2)):
                box("Eave", lo, hi, 2.8, 2.8, z - 0.18, end_z + 0.18, tile, bottom_only=True)
            for lo, hi in ((z - 0.18, z + inset), (end_z - inset, end_z + 0.18)):
                box("Eave", x + inset, end_x - inset, 2.8, 2.8, lo, hi, tile, bottom_only=True)
            for layer in range(8):
                inset = layer * 0.26 - 0.18
                y = 2.8 + layer * 0.19
                box("Roof", x - 0.2, end_x + 0.2, y, y + 0.19, z + inset, end_z - inset, tile,
                    omit_bottom=True)
        else:
            rect(label, obstacle, 0, obstacle["height"], stone)
    x0,z0 = data["bounds"]["min"]
    x1,z1 = data["bounds"]["max"]
    box("North boundary", x0,x1,0,0.65,z0-0.2,z0,border)
    box("South boundary", x0,x1,0,0.65,z1,z1+0.2,border)
    box("West boundary", x0-0.2,x0,0,0.65,z0,z1,border)
    box("East boundary", x1,x1+0.2,0,0.65,z0,z1,border)
    while len(blob) % 4:
        blob.append(0)
    document["buffers"] = [{"byteLength": len(blob)}]
    document["extras"] = {"map_id": data["id"], "revision": data["revision"]}
    encoded = json.dumps(document, separators=(",", ":")).encode()
    encoded += b" " * (-len(encoded) % 4)
    result = struct.pack("<4sII", b"glTF", 2, 12+8+len(encoded)+8+len(blob))
    result += struct.pack("<I4s", len(encoded), b"JSON") + encoded
    result += struct.pack("<I4s", len(blob), b"BIN\0") + blob
    path.with_suffix(".glb").write_bytes(result)


if __name__ == "__main__":
    for name in ("test_world", "village"):
        generate(name)
