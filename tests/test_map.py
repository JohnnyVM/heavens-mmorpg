"""Validate the built-in GLB container, geometry, and matching map revision."""
import json
import struct
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MAP = ROOT / "maps" / "test_world"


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
        for i, rect in enumerate(metadata["obstacles"]):
            mesh = gltf["meshes"][nodes[f"Obstacle {i+1}"]["mesh"]]
            positions = gltf["accessors"][mesh["primitives"][0]["attributes"]["POSITION"]]
            self.assertEqual([positions["min"][0], positions["min"][2]], rect["min"])
            self.assertEqual([positions["max"][0], positions["max"][2]], rect["max"])
        self.assertEqual(len(nodes), len(metadata["obstacles"]) + 6)

    def test_spawn_and_patrol_are_walkable(self):
        metadata = json.loads((MAP / "test_world.json").read_text())
        def contains(rect, p, margin=0):
            return all(rect["min"][i]+margin <= p[i] <= rect["max"][i]-margin for i in range(2))
        def walkable(p):
            return contains(metadata["bounds"], p, 0.35) and not any(contains(r, p, -0.35) for r in metadata["obstacles"])
        self.assertTrue(walkable(metadata["spawn"]))
        self.assertTrue(contains(metadata["safe_zone"], metadata["spawn"]))
        patrol = metadata["patrol"]
        for i, start in enumerate(patrol):
            end = patrol[(i+1) % len(patrol)]
            for n in range(201):
                p = [a+(b-a)*n/200 for a,b in zip(start,end)]
                self.assertTrue(walkable(p), f"Patrol intersects collision at {p}")


if __name__ == "__main__":
    unittest.main()
