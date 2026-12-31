"""Validate the map GLB container, geometry, and matching map revision."""
import json
import struct
import unittest
from itertools import combinations
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MAP = ROOT / "resources" / "maps" / "test_world"


class MapTest(unittest.TestCase):
    def test_village_floor(self):
        # Inspect the actual triangles sent to the GPU. The plaza used to
        # cover the entire training yard at exactly the same elevation.
        village = MAP.parent / "village"
        metadata = json.loads((village / "village.json").read_text())
        self.assertEqual([zone["name"] for zone in metadata["zones"]], ["Village"])
        areas = {area["kind"]: area for area in metadata["areas"]}
        self.assertNotIn("pasture", areas)
        for edge in ("min", "max"):
            self.assertEqual(areas["safe"][edge], metadata["bounds"][edge])
        self.assertTrue(metadata["passage"]["requires_interaction"])
        obstacles = metadata["obstacles"]
        self.assertEqual(sum(o.get("kind") == "sewer_door" for o in obstacles), 1)
        yard = areas["training"]
        self.assertTrue(any(o.get("kind") == "cottage" and all(
            yard["min"][i] <= o["min"][i] < o["max"][i] <= yard["max"][i] for i in range(2)
        ) for o in obstacles))
        raw = (village / "village.glb").read_bytes()
        length = struct.unpack_from("<I", raw, 12)[0]
        gltf = json.loads(raw[20:20+length])
        self.assertEqual(gltf["extras"]["revision"], metadata["revision"])
        floors = {zone["name"] for zone in metadata["zones"]}
        floors.update({"Safe zone stone", "Packed sand", "Shooting lane", "Road"})
        tiles = []
        for mesh in gltf["meshes"]:
            for primitive in mesh["primitives"]:
                name = gltf["materials"][primitive["material"]]["name"]
                if name not in floors:
                    continue
                positions = gltf["accessors"][primitive["attributes"]["POSITION"]]
                view = gltf["bufferViews"][positions["bufferView"]]
                start = 28 + length + view["byteOffset"]
                vertices = list(struct.iter_unpack("<fff", raw[start:start + 12 * positions["count"]]))
                for i in range(0, len(vertices), 4):
                    x, y, z = zip(*vertices[i:i+4])
                    self.assertEqual(min(y), max(y), name)
                    tiles.append((name, y[0], min(x), max(x), min(z), max(z)))
        for a, b in combinations(tiles, 2):
            x = max(a[2], b[2])
            z = max(a[4], b[4])
            if x < min(a[3], b[3]) and z < min(a[5], b[5]):
                self.fail(f"Overlapping floors {a[0]} and {b[0]} at ({x}, {z})")
        bounds = metadata["bounds"]
        width, depth = (b-a for a, b in zip(bounds["min"], bounds["max"]))
        self.assertAlmostEqual(sum((x1-x0)*(z1-z0) for _, _, x0, x1, z0, z1 in tiles), width*depth)
        for x, z, expected in [(-20, 23, "Safe zone stone"), (-5, 18, "Packed sand"),
                               (6, 16, "Shooting lane"), (-20, 4, "Road"), (-13, 3, "Village")]:
            self.assertEqual([name for name, _, x0, x1, z0, z1 in tiles
                              if x0 <= x < x1 and z0 <= z < z1], [expected], (x, z))

    def test_map_geometry(self):
        metadata = json.loads((MAP / "test_world.json").read_text())
        raw = (MAP / "test_world.glb").read_bytes()
        self.assertEqual(struct.unpack_from("<4sII", raw), (b"glTF", 2, len(raw)))
        length, kind = struct.unpack_from("<I4s", raw, 12)
        self.assertEqual(kind, b"JSON")
        gltf = json.loads(raw[20:20+length])
        binary_length, binary_kind = struct.unpack_from("<I4s", raw, 20+length)
        self.assertEqual(binary_kind, b"BIN\0")
        self.assertEqual(binary_length, gltf["buffers"][0]["byteLength"])
        self.assertEqual(len(raw), 28+length+binary_length)
        self.assertEqual(gltf["extras"], {"map_id": metadata["id"], "revision": metadata["revision"]})
        for view in gltf["bufferViews"]:
            self.assertEqual(view["byteOffset"] % 4, 0)
            self.assertLessEqual(view["byteOffset"] + view["byteLength"], binary_length)
        nodes = {n["name"]: n for n in gltf["nodes"]}
        def check_rect(name, rect):
            mesh = gltf["meshes"][nodes[name]["mesh"]]
            positions = gltf["accessors"][mesh["primitives"][0]["attributes"]["POSITION"]]
            self.assertEqual([positions["min"][0], positions["min"][2]], rect["min"])
            self.assertEqual([positions["max"][0], positions["max"][2]], rect["max"])
            return mesh["primitives"][0]["material"]

        for i, rect in enumerate(metadata["obstacles"]):
            check_rect(f"Obstacle {i+1}", rect)
        check_rect("Safe zone", next(a for a in metadata["areas"] if a["kind"] == "safe"))
        for zone in metadata["zones"]:
            material = gltf["materials"][check_rect(zone["name"], zone)]
            self.assertEqual(material["pbrMetallicRoughness"]["baseColorFactor"], [*zone["color"], 1])
        self.assertEqual(len(nodes), len(metadata["obstacles"]) + len(metadata["zones"]) + 5)

    def test_spawn_and_patrol_are_walkable(self):
        metadata = json.loads((MAP / "test_world.json").read_text())
        def contains(rect, p, margin=0):
            return all(rect["min"][i]+margin <= p[i] <= rect["max"][i]-margin for i in range(2))
        def walkable(p):
            return contains(metadata["bounds"], p, 0.35) and not any(contains(r, p, -0.35) for r in metadata["obstacles"])
        instance = json.loads((ROOT / "resources/instances/encounter.json").read_text())
        self.assertEqual(instance["map"], metadata["id"])
        self.assertFalse({"spawn", "guards", "patrol"} & metadata.keys())
        self.assertTrue(walkable(instance["spawn"]))
        safe = next(a for a in metadata["areas"] if a["kind"] == "safe")
        self.assertTrue(contains(safe, instance["spawn"]))
        for element in instance["elements"]:
            guard = element["position"]
            self.assertTrue(walkable(guard))
            self.assertFalse(contains(safe, guard))
        patrol = next(e["route"] for e in instance["elements"] if e["item"] == "patrol")
        for i, start in enumerate(patrol):
            end = patrol[(i+1) % len(patrol)]
            for n in range(201):
                p = [a+(b-a)*n/200 for a,b in zip(start,end)]
                self.assertTrue(walkable(p), f"Patrol intersects collision at {p}")


if __name__ == "__main__":
    unittest.main()
