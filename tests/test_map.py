"""Validate the map GLB container, geometry, and matching map revision."""
import json
import struct
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MAP = ROOT / "resources" / "maps" / "test_world"


class MapTest(unittest.TestCase):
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
