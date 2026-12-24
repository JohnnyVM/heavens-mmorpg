"""Generate the placeholder visual map from its authoritative rectangular geometry."""
import json
import struct
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MAP = ROOT / "maps" / "test_world"


def generate():
    data = json.loads((MAP / "test_world.json").read_text())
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

    def box(name, x0, x1, y0, y1, z0, z1, mat):
        faces = [((0, 0, 1), [(x0,y0,z1),(x1,y0,z1),(x1,y1,z1),(x0,y1,z1)]),
                 ((0, 0,-1), [(x1,y0,z0),(x0,y0,z0),(x0,y1,z0),(x1,y1,z0)]),
                 ((1, 0, 0), [(x1,y0,z1),(x1,y0,z0),(x1,y1,z0),(x1,y1,z1)]),
                 ((-1,0, 0), [(x0,y0,z0),(x0,y0,z1),(x0,y1,z1),(x0,y1,z0)]),
                 ((0, 1, 0), [(x0,y1,z1),(x1,y1,z1),(x1,y1,z0),(x0,y1,z0)]),
                 ((0,-1, 0), [(x0,y0,z0),(x1,y0,z0),(x1,y0,z1),(x0,y0,z1)])]
        positions, normals, indices = [], [], []
        for normal, vertices in faces:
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
    def rect(name, r, bottom, top, mat):
        box(name, r["min"][0], r["max"][0], bottom, top, r["min"][1], r["max"][1], mat)
    for zone in data["zones"]:
        rect(zone["name"], zone, -0.2, 0, material(zone["name"], zone["color"]))
    rect("Safe zone", data["safe_zone"], 0, 0.015, safe)
    for i, obstacle in enumerate(data["obstacles"]):
        rect(f"Obstacle {i+1}", obstacle, 0, 2.8, stone)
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
    (MAP / "test_world.glb").write_bytes(result)


if __name__ == "__main__":
    generate()
