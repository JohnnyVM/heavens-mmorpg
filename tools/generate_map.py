"""Generate the visual map from its authoritative rectangular geometry."""
import json
import math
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

    batches = {}

    def emit(name, mat, positions, normals, indices):
        if name is None:
            points, directions, triangles = batches.setdefault(mat, ([], [], []))
            triangles.extend(len(points) + i for i in indices)
            points.extend(positions)
            directions.extend(normals)
            return
        p = accessor(positions, "f", 5126, "VEC3", 34962, True)
        n = accessor(normals, "f", 5126, "VEC3", 34962)
        fmt, component = ("I", 5125) if len(positions) > 65535 else ("H", 5123)
        i = accessor(indices, fmt, component, "SCALAR", 34963)
        mesh = len(document["meshes"])
        document["meshes"].append({"primitives": [{"attributes": {"POSITION": p, "NORMAL": n}, "indices": i, "material": mat}]})
        document["scenes"][0]["nodes"].append(len(document["nodes"]))
        document["nodes"].append({"name": name, "mesh": mesh})

    def box(name, x0, x1, y0, y1, z0, z1, mat, *, top_only=False, open_axis=None, tilt=None):
        faces = [((0, 0, 1), [(x0,y0,z1),(x1,y0,z1),(x1,y1,z1),(x0,y1,z1)]),
                 ((0, 0,-1), [(x1,y0,z0),(x0,y0,z0),(x0,y1,z0),(x1,y1,z0)]),
                 ((1, 0, 0), [(x1,y0,z1),(x1,y0,z0),(x1,y1,z0),(x1,y1,z1)]),
                 ((-1,0, 0), [(x0,y0,z0),(x0,y0,z1),(x0,y1,z1),(x0,y1,z0)]),
                 ((0, 1, 0), [(x0,y1,z1),(x1,y1,z1),(x1,y1,z0),(x0,y1,z0)]),
                 ((0,-1, 0), [(x0,y0,z0),(x1,y0,z0),(x1,y0,z1),(x0,y0,z1)])]
        positions, normals, indices = [], [], []
        for normal, vertices in faces:
            # Ground overlays need only their top face. Buried bases cannot be seen.
            if top_only and normal[1] != 1:
                continue
            if open_axis is not None and normal[open_axis]:
                continue
            if y0 == 0 and normal[1] == -1:
                continue
            if tilt:
                # Rotate the cross section about the ridge axis.
                angle, cy, cz = tilt
                c, s = math.cos(angle), math.sin(angle)
                vertices = [(x, cy + (y-cy)*c - (z-cz)*s, cz + (z-cz)*c + (y-cy)*s)
                            for x, y, z in vertices]
                nx, ny, nz = normal
                normal = (nx, ny*c - nz*s, nz*c + ny*s)
            base = len(positions)
            positions.extend(vertices)
            normals.extend([normal] * 4)
            indices.extend(base + i for i in [0,1,2,0,2,3])
        emit(name, mat, positions, normals, indices)

    safe = material("Safe zone stone", [0.28,0.48,0.52])
    stone = material("Obstacle stone", [0.55,0.48,0.36])
    border = material("Boundary", [0.24,0.29,0.32])
    def rect(name, r, bottom, top, mat, *, top_only=False):
        box(name, r["min"][0], r["max"][0], bottom, top, r["min"][1], r["max"][1], mat, top_only=top_only)
    if name != "village":
        for zone in data["zones"]:
            rect(zone["name"], zone, -0.2, 0, material(zone["name"], zone["color"]), top_only=True)
    wood = material("Timber", [0.36, 0.18, 0.08])
    plaster = material("Lime plaster", [0.89, 0.75, 0.53])
    tile = material("Terracotta", [0.55, 0.15, 0.07])
    iron = material("Wrought iron", [0.065, 0.055, 0.047])
    glass = material("Window glass", [0.045, 0.066, 0.079])
    trim = material("Oak", [0.25, 0.12, 0.05])
    brick = material("Brick", [0.38, 0.15, 0.08])
    green = material("Leaves", [0.09, 0.18, 0.035])
    flowers = material("Geraniums", [0.64, 0.035, 0.016])
    if name == "village":
        areas = {area["kind"]: area for area in data["areas"]}
        yard = areas["training"]
        x, z = yard["max"][0] - 4, yard["min"][1] + 2
        road_x = sum(p[0] for p in (areas["spawn"]["min"], areas["spawn"]["max"])) / 2
        road = material("Road", [0.55, 0.48, 0.36])
        floors = [(zone, material(zone["name"], zone["color"])) for zone in data["zones"]]
        floors.extend([
            ({"min": [road_x - 1.9, data["bounds"]["min"][1]],
              "max": [road_x + 1.9, data["bounds"]["max"][1]]}, road),
            ({"min": [-33, 8], "max": [11, 27]}, safe),
            (yard, material("Packed sand", [0.61, 0.43, 0.24])),
            ({"min": [x-1.6, z], "max": [x+1.6, z+15]}, material("Shooting lane", [0.4, 0.27, 0.13])),
        ])
        # Partition at the surface boundaries. Each point has one visible floor,
        # including where the training yard replaces the plaza and road.
        edges = [sorted({r[edge][axis] for r, _ in floors for edge in ("min", "max")})
                 for axis in (0, 1)]
        for x0, x1 in zip(edges[0], edges[0][1:]):
            for z0, z1 in zip(edges[1], edges[1][1:]):
                for r, mat in reversed(floors):
                    if r["min"][0] <= x0 < r["max"][0] and r["min"][1] <= z0 < r["max"][1]:
                        box(None, x0, x1, -0.2, 0, z0, z1, mat, top_only=True)
                        break
        # The west gate faces the square, with a clear approach to both dummies.
        for post in (16.4, 19.6):
            box(None, -7, -6.8, 0, 2.58, post-.1, post+.1, wood)
            box(None, -7.06, -6.74, 0, .28, post-.16, post+.16, stone)
            box(None, -7.03, -6.77, 2.4, 2.5, post-.13, post+.13, iron)
        box(None, -7.1, -6.7, 2.05, 2.7, 16.2, 19.8, trim)
        box(None, -7.18, -6.62, 2.7, 2.79, 16.1, 19.9, tile)
        stripe = material("Distance marker", [0.95, 0.84, 0.55])
        for distance in (5, 10, 14):
            mark = z + distance
            box(f"{distance} m", x-1.6, x+1.6, 0, 0.023, mark-0.04, mark+0.04, stripe, top_only=True)
    for area in data["areas"]:
        if area["kind"] == "safe" and name not in ("village", "sewer"):
            rect("Safe zone", area, 0, 0.015, safe, top_only=True)
        elif area["kind"] == "pasture" and name not in ("village", "sewer"):
            rect("Pasture", area, 0, 0.012, pasture, top_only=True)
    straw = material("Gilding", [0.78, 0.48, 0.15])
    def cottage(label, x, end_x, z, end_z, height):
        center = (z + end_z) / 2
        half = (end_z - z) / 2
        eave = 2.8
        rise = height - eave
        slope = math.atan2(rise, half)
        box(label, x+.08, end_x-.08, .5, eave, z+.08, end_z-.08, plaster)
        box(None, x, end_x, 0, .5, z, end_z, stone)
        for side in (-1, 1):
            wall = center + side * (half - .08)
            box(None, x, end_x, .5, .66, wall-.085, wall+.085, trim)
            box(None, x, end_x, 2.62, 2.8, wall-.085, wall+.085, trim)
            for px in (x+.09, (x+end_x)/2, end_x-.09):
                box(None, px-.09, px+.09, .5, 2.8, wall-.09, wall+.09, wood)
            angle = side * slope
            length = (half + .32) / math.cos(angle)
            pivot = (angle, height, center)
            start = center if side > 0 else center - length
            box(None, x-.26, end_x+.26, height-.14, height-.04, start, start+length, trim, tilt=pivot)
            rows = math.ceil(length / .25)
            for row in range(rows):
                offset = row * length / rows
                top = height - offset * math.sin(slope)
                edge = center + side * offset * math.cos(slope)
                low = edge - (length / rows if side < 0 else 0)
                box(None, x-.28, end_x+.28, top-.04, top+.025, low, low+length/rows,
                    tile, tilt=(angle + side*.075, top, edge))
        box(None, x-.3, end_x+.3, height-.06, height+.09, center-.11, center+.11, tile)
        chimney = x+.55
        box(None, chimney-.22, chimney+.22, height-.7, height+.62, center+.32, center+.78, brick)
        box(None, chimney-.27, chimney+.27, height+.62, height+.73, center+.27, center+.83, stone)

        for wall, direction in ((x, 1), (end_x, -1)):
            def panel(depth, thickness, bottom, top, left, right, mat, tilt=None):
                a = wall + depth * direction
                b = a + thickness * direction
                box(None, min(a,b), max(a,b), bottom, top, center+left, center+right, mat, tilt=tilt)

            # Gable ends and their diagonal braces.
            a, b = sorted((wall+.08*direction, wall+.16*direction))
            for px, normal in ((a, -1), (b, 1)):
                vertices = [(px,eave,center-half), (px,height,center), (px,eave,center+half)]
                emit(None, plaster, vertices, [(normal,0,0)]*3, [0,2,1] if normal == 1 else [0,1,2])
            panel(0,.17,2.62,2.8,-half,half,trim)
            panel(0,.16,2.8,height-.08,-.08,.08,wood)
            for side in (-1, 1):
                offset = side * (half-.09)
                panel(0,.18,.5,2.8,offset-.09,offset+.09,wood)
                panel(0,.16,.62,2.62,side*.67-.07,side*.67+.07,trim)
                brace = side*(half-.45)
                panel(0,.15,2.25,2.37,brace-.43,brace+.43,wood,
                      (side*.88,2.31,center+brace))
                panel(0,.15,3.32,3.46,side*.74-.98,side*.74+.98,wood,
                      (side*.68,3.39,center+side*.74))
                window = side * (half+.67)/2
                panel(.035,.09,.96,2.03,window-.42,window+.42,trim)
                panel(.015,.03,1.08,1.91,window-.33,window+.33,glass)
                for y in (1.1, 1.55):
                    panel(.01,.012,y,y+.26,window-.3,window-.12,glass)
                panel(-.01,.06,1.08,1.91,window-.027,window+.027,wood)
                panel(-.015,.06,1.46,1.52,window-.33,window+.33,wood)
                panel(-.1,.24,.89,.98,window-.47,window+.47,wood)
                panel(-.21,.2,.77,.94,window-.43,window+.43,trim)
                for n in range(9):
                    p = window - .34 + n*.085
                    for leaf in range(3):
                        angle = math.sin(n*1.8+leaf*2.4)
                        panel(-.2+leaf*.05,.09,.94,1.1,p-.045,p+.045,green,
                              (angle*.85,.96,center+p))
                    y = 1.09+.05*math.sin(n*2.3)
                    panel(-.18,.06,.98,y,p-.012,p+.012,green)
                    for petal in range(4):
                        panel(-.21,.1,y-.037,y+.037,p-.018,p+.018,flowers,
                              (petal*.78,y,center+p))
            panel(.03,.13,0,2.24,-.64,.64,trim)
            for plank in range(7):
                left = -.54 + plank*.155
                panel(.005,.04,0,2.1,left,left+.15,wood)
            for y in (.39, 1.65):
                panel(-.02,.03,y,y+.06,-.55,.29,iron)
                panel(-.04,.05,y-.04,y+.1,-.58,-.5,iron)
            panel(-.055,.065,1.02,1.15,.33,.45,iron)
            panel(-.1,.055,1.06,1.11,.36,.53,iron)
            panel(-.16,.19,0,.09,-.65,.65,stone)

        if x < -20:
            # A projecting sign above the road, clear of the player's eye line.
            box(None,end_x,end_x+.95,2.62,2.72,center-.055,center+.055,trim)
            for px in (end_x+.34, end_x+.78):
                box(None,px-.015,px+.015,2.49,2.65,center-.015,center+.015,iron)
            box(None,end_x+.22,end_x+.9,1.92,2.5,center-.045,center+.045,wood)
            for side in (-1,1):
                for i in range(4):
                    px = end_x+.56+side*(.05+i*.039)
                    y = 2.09+i*.07
                    box(None,px-.018,px+.018,y-.06,y+.06,center-.052,center+.052,straw)
                box(None,end_x+.31,end_x+.81,2.2+side*.225,2.21+side*.225,
                    center-.052,center+.052,straw)
            box(None,end_x+.545,end_x+.575,2.0,2.39,center-.056,center+.056,straw)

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
        elif obstacle.get("kind") == "wall":
            rect(label, obstacle, 0, obstacle["height"], brick)
        elif obstacle.get("kind") == "fountain":
            water = material("Water", [0.09, 0.38, 0.47])
            rect(label, obstacle, 0, .48, stone)
            box(None,x+.12,end_x-.12,.48,.51,z+.12,end_z-.12,water)
            for a,b in [(x,x+.12),(end_x-.12,end_x)]:
                box(None,a,b,.48,.65,z,end_z,stone)
            for a,b in [(z,z+.12),(end_z-.12,end_z)]:
                box(None,x+.12,end_x-.12,.48,.65,a,b,stone)
            cx,cz = (x+end_x)/2,(z+end_z)/2
            box(None,cx-.21,cx+.21,.51,1.3,cz-.21,cz+.21,stone)
            box(None,cx-.46,cx+.46,1.3,1.48,cz-.46,cz+.46,stone)
            box(None,cx-.4,cx+.4,1.48,1.5,cz-.4,cz+.4,water)
            box(None,cx-.1,cx+.1,1.5,1.88,cz-.1,cz+.1,stone)
        elif obstacle.get("kind") == "pump_house":
            rect(label, obstacle, 0, 2.85, brick)
            if x == -28:
                box(None,-28.3,-21.7,2.85,3.15,9.7,14.4,trim)
                box(None,-28.1,-21.9,3.15,3.5,10,14,tile)
                box(None,-26.5,-23.5,2.48,2.85,13.8,14.15,wood)
                for px in (-26.5,-23.5):
                    box(None,px-.12,px+.12,0,2.48,13.8,14.15,wood)
                box(None,-27.65,-26.8,3.5,4.2,10.5,11.4,iron)
                for y in (.8,1.8,2.5):
                    box(None,-28,-26.4,y,y+.12,13.95,14.15,iron)
        elif obstacle.get("kind") == "sewer_door":
            # The solid door is the back of the interaction area. Recess the
            # panels inside the collision box and face the square with ironwork.
            center = (x + end_x) / 2
            rect(label, obstacle, 0, obstacle["height"], trim)
            for i in range(14):
                left = x + i * (end_x - x) / 14
                box(None, left+.008, left+.192, .06, 2.4, end_z, end_z+.018, wood)
            for px in (x, center, end_x):
                box(None, px-.05, px+.05, 0, 2.48, end_z+.018, end_z+.06, trim)
            for y in (.37, 1.94):
                for left, right in ((x, center), (center, end_x)):
                    box(None, left+.06, right-.06, y, y+.095, end_z+.02, end_z+.05, iron)
                    for px in (left+.16, right-.16):
                        box(None, px-.035, px+.035, y+.01, y+.08, end_z+.05, end_z+.07, straw)
            for px in (center-.22, center+.22):
                box(None, px-.12, px+.12, .98, 1.28, end_z+.02, end_z+.06, iron)
                box(None, px-.05, px+.05, 1.05, 1.21, end_z+.06, end_z+.13, straw)
            box(None, x, end_x, 0, .06, z, end_z+.09, stone)
        elif obstacle.get("kind") == "smithy":
            cottage(label, x, end_x, z, end_z, obstacle["height"])
            box(None,-30,-24,2.45,2.63,17.1,19,wood)
            for px in (-29.9,-24.1):
                box(None,px-.1,px+.1,0,2.45,17.2,17.4,trim)
            box(None,-29.3,-27.4,0,.7,17.6,18.9,brick)
            box(None,-29.15,-27.55,.7,.76,17.7,18.8,material("Embers",[.98,.17,.025]))
            box(None,-27.1,-26.4,0,.6,17.9,18.6,trim)
            box(None,-27.03,-26.47,.6,.83,18,18.5,iron)
            box(None,-27.2,-26.3,.83,.97,17.91,18.59,iron)
        elif obstacle.get("kind") == "cottage":
            cottage(label, x, end_x, z, end_z, obstacle["height"])
        else:
            rect(label, obstacle, 0, obstacle["height"], stone)
            if end_x - x <= 2 and end_z - z <= 2:
                for y, size, depth in ((0,.12,.32),(2.6,.15,.2),(2.8,.08,.14)):
                    box(None,x-size,end_x+size,y,y+depth,z-size,end_z+size,stone)
                for px in (x+.18, end_x-.32):
                    box(None,px,px+.14,.3,2.6,end_z,end_z+.07,stone)
                box(None,x+.49,end_x-.49,.85,2.1,end_z,end_z+.05,trim)
                box(None,x+.54,end_x-.54,.91,2.04,end_z+.05,end_z+.07,wood)
                box(None,x+.94,x+1.06,1.12,1.85,end_z+.07,end_z+.09,straw)
                box(None,x+.69,x+1.31,1.42,1.54,end_z+.07,end_z+.09,straw)
    if name == "sewer":
        box("Ceiling",-30,30,4,4.3,-30,38,stone)
        channel = material("Water", [.055,.23,.24])
        for lo,hi in ((-19,-15),(15,19)):
            box(None,lo,hi,0,.055,-19,19,channel,top_only=True)
            for a,b in ((lo-2,lo),(hi,hi+2)):
                box(None,a,b,0,.13,-19,19,stone)
            box(None,-15,15,0,.055,lo,hi,channel,top_only=True)
            for a,b in ((lo-2,lo),(hi,hi+2)):
                box(None,-15,15,0,.13,a,b,stone)
        for z in range(-27,27,3):
            for x in (-28.7,28.7):
                box(None,x-.21,x+.21,2.85,3.35,z,z+3,iron)
                box(None,x-.25,x+.25,2.8,3.4,z,z+.16,trim)
        for z in (-27,24):
            for x in (-17,17):
                for i in range(-5,6):
                    box(None,x+i*.32-.04,x+i*.32+.04,.08,2.5,z,z+.12,iron)
                box(None,x-1.65,x+1.65,2.43,2.6,z,z+.18,iron)
        for i in range(6):
            box(None,-1.7,1.7,0,.1*(i+1),34.8+i*.35,35.15+i*.35,stone)
    for mat, geometry in batches.items():
        emit(document["materials"][mat]["name"], mat, *geometry)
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
    for name in ("test_world", "village", "sewer", "physics"):
        generate(name)
