import * as THREE from 'three/webgpu';
import type { MapDefinition, Rect } from './protocol';

function random(seed: number) {
    return () => {
        seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
        return seed / 4294967296;
    };
}

function canvas(size: number) {
    const surface = document.createElement('canvas');
    surface.width = surface.height = size;
    return surface.getContext('2d')!;
}

function texture(ctx: CanvasRenderingContext2D) {
    const map = new THREE.CanvasTexture(ctx.canvas);
    map.colorSpace = THREE.SRGBColorSpace;
    map.wrapS = map.wrapT = THREE.RepeatWrapping;
    map.anisotropy = 4;
    return map;
}

function sky() {
    const ctx = canvas(1024);
    const gradient = ctx.createLinearGradient(0, 0, 0, 1024);
    gradient.addColorStop(0, '#386999');
    gradient.addColorStop(0.33, '#83afd4');
    gradient.addColorStop(0.5, '#e5e3d6');
    gradient.addColorStop(1, '#e5e3d6');
    ctx.fillStyle = gradient;
    ctx.fillRect(0, 0, 1024, 1024);
    const rng = random(17);
    for (let i = 0; i < 46; i++) {
        const x = rng() * 1024, y = 265 + rng() * 202;
        for (let j = 0; j < 12; j++) {
            const cx = x + rng() * 55, cy = y - rng() * 9;
            const radius = 4 + rng() * 13;
            const cloud = ctx.createRadialGradient(cx, cy, 0, cx, cy, radius);
            cloud.addColorStop(0, 'rgba(255,255,255,0.38)');
            cloud.addColorStop(1, 'rgba(255,255,255,0)');
            ctx.fillStyle = cloud;
            ctx.fillRect(cx - radius, cy - radius, radius * 2, radius * 2);
        }
    }
    const map = texture(ctx);
    map.mapping = THREE.EquirectangularReflectionMapping;
    return map;
}

function grass() {
    const ctx = canvas(512);
    const rng = random(67);
    ctx.fillStyle = '#899244';
    ctx.fillRect(0, 0, 512, 512);
    for (let i = 0; i < 1800; i++) {
        const radius = 5 + rng() * 48;
        const x = rng() * 512, y = rng() * 512;
        const patch = ctx.createRadialGradient(x, y, 0, x, y, radius);
        patch.addColorStop(0, rng() > 0.4 ? '#dbbb6930' : '#253c2342');
        patch.addColorStop(1, '#79814200');
        ctx.fillStyle = patch;
        ctx.fillRect(x - radius, y - radius, radius * 2, radius * 2);
    }
    for (let i = 0; i < 29000; i++) {
        const x = rng() * 512, y = rng() * 512;
        ctx.fillStyle = rng() > 0.5 ? '#f7ec9960' : '#3d662166';
        ctx.fillRect(x, y, 1 + rng() * 2, 1 + rng() * 4);
    }
    return weather(ctx, rng);
}

function weather(ctx: CanvasRenderingContext2D, rng: () => number) {
    const size = ctx.canvas.width;
    const image = ctx.getImageData(0, 0, size, size);
    const pixels = image.data;
    const noise = new Float32Array(size * size);
    // Wrap every octave so weathering continues across the texture edges.
    for (let cells = 4; cells <= size; cells *= 2) {
        const grid = Float32Array.from({ length: cells * cells }, () => rng() - 0.5);
        const amplitude = cells < 32 ? 26 : 17;
        for (let y = 0; y < size; y++) {
            const row = y * cells / size;
            const a = Math.floor(row) * cells, b = (a + cells) % grid.length;
            const v = row % 1;
            for (let x = 0; x < size; x++) {
                const col = x * cells / size;
                const i = Math.floor(col), j = (i + 1) % cells;
                const u = col % 1;
                const top = grid[a+i] * (1-u) + grid[a+j] * u;
                const bottom = grid[b+i] * (1-u) + grid[b+j] * u;
                noise[y * size + x] += (top * (1-v) + bottom * v) * amplitude;
            }
        }
    }
    for (let i = 0; i < noise.length; i++) {
        const value = noise[i] + (rng() - 0.5) * 22;
        for (let c = 0; c < 3; c++) pixels[i*4+c] += value;
    }
    ctx.putImageData(image, 0, 0);
    return texture(ctx);
}

function paving(plaza: boolean) {
    const ctx = canvas(512);
    const rng = random(10);
    ctx.fillStyle = '#514b3d';
    ctx.fillRect(0, 0, 512, 512);
    for (let row = 0; row < 12; row++) {
        const y = row * 512 / 12;
        let x = -rng() * 76;
        const widths = Array.from({ length: 8 }, () => 37 + rng() * 54);
        const scale = 512 / widths.reduce((a,b) => a+b);
        for (const width of widths) {
            const w = width * scale;
            const tint = Math.floor(rng() * 36);
            const radius = 4 + rng() * 8;
            const stone = plaza ? `rgb(${133+tint},${137+tint},${139+tint})` :
                `rgb(${131+tint},${115+tint},${93+tint})`;
            for (const left of [x, x+512]) {
                ctx.fillStyle = '#342e24';
                ctx.beginPath();
                ctx.roundRect(left+1, y+1, w-2, 41, radius);
                ctx.fill();
                ctx.fillStyle = stone;
                ctx.beginPath();
                ctx.roundRect(left+1, y+1, w-3, 38, radius);
                ctx.fill();
                ctx.fillStyle = '#fff6db55';
                ctx.fillRect(left+radius, y+1, w-2*radius, 2);
                ctx.fillStyle = '#49412b33';
                ctx.fillRect(left+4, y+34, w-9, 3);
            }
            x += w;
        }
    }
    for (let i = 0; i < 650; i++) {
        const x = rng() * 512, y = rng() * 512;
        ctx.fillStyle = rng() > .5 ? '#745f3255' : '#383b2844';
        ctx.fillRect(x, y, rng()*5, rng()*3);
    }
    return weather(ctx, rng);
}

function finish(kind: 'wood' | 'plaster' | 'tile' | 'stone' | 'brick') {
    const ctx = canvas(512);
    const rng = random(89);
    ctx.fillStyle = { wood: '#795234', plaster: '#e2cca9', tile: '#a94e32', stone: '#9e927c', brick: '#a86143' }[kind];
    ctx.fillRect(0, 0, 512, 512);
    if (kind === 'wood') {
        for (let i = 0; i < 750; i++) {
            const x = rng()*512, y = rng()*512;
            ctx.strokeStyle = rng() > .5 ? '#40281e65' : '#d4ae7350';
            ctx.lineWidth = rng()*2;
            ctx.beginPath();
            ctx.moveTo(x, y);
            ctx.bezierCurveTo(x+6, y+42, x-6, y+75, x, y+150);
            ctx.stroke();
        }
    } else if (kind === 'tile') {
        for (let x = 0; x < 512; x += 64) {
            const shade = ctx.createLinearGradient(x, 0, x+64, 0);
            shade.addColorStop(0, '#38180c99');
            shade.addColorStop(.28, '#ffb07955');
            shade.addColorStop(.68, '#ffb07922');
            shade.addColorStop(1, '#38180c55');
            ctx.fillStyle = shade;
            ctx.fillRect(x, 0, 64, 512);
            ctx.fillStyle = '#421f1588';
            ctx.fillRect(x, 0, 2, 512);
        }
    } else if (kind !== 'plaster') {
        const h = kind === 'stone' ? 64 : 32;
        for (let y = 0; y < 512; y += h) {
            ctx.fillStyle = '#584b3e';
            ctx.fillRect(0, y, 512, 3);
            for (let x = (y/h % 2)*h; x < 512; x += h*2) {
                ctx.fillStyle = '#665746';
                ctx.fillRect(x, y, 3, h);
                ctx.fillStyle = '#fff6df55';
                ctx.fillRect(x+3, y+3, h*2-3, 2);
                ctx.fillStyle = rng() > .5 ? '#382e2418' : '#fee8c91c';
                ctx.fillRect(x+3, y+5, h*2-3, h-5);
            }
        }
    }
    return weather(ctx, rng);
}

function surface(mesh: THREE.Mesh, material: THREE.MeshStandardMaterial, scale: number) {
    const geometry = mesh.geometry;
    const pos = geometry.getAttribute('position');
    const normal = geometry.getAttribute('normal');
    const uv = new Float32Array(pos.count * 2);
    for (let i = 0; i < pos.count; i++) {
        const top = Math.abs(normal.getY(i)) > 0.5;
        uv[i * 2] = (Math.abs(normal.getX(i)) > 0.5 ? pos.getZ(i) : pos.getX(i)) / scale;
        uv[i * 2 + 1] = (top ? pos.getZ(i) : pos.getY(i)) / scale;
    }
    geometry.setAttribute('uv', new THREE.BufferAttribute(uv, 2));
    mesh.material = material;
}

function contains(rect: Rect, x: number, z: number, margin = 0) {
    return x >= rect.min[0] - margin && z >= rect.min[1] - margin &&
        x <= rect.max[0] + margin && z <= rect.max[1] + margin;
}

function landscape(scene: THREE.Scene, definition: MapDefinition) {
    const rng = random(634);
    const { bounds, areas, obstacles } = definition;
    const tree = new THREE.DodecahedronGeometry(1, 1);
    const leaves = new THREE.DodecahedronGeometry(1, 0);
    const trunk = new THREE.CylinderGeometry(0.13, 0.23, 1, 7);
    const peak = new THREE.ConeGeometry(1, 1, 10);
    const hill = new THREE.DodecahedronGeometry(1, 1);
    const clump = new THREE.BufferGeometry();
    clump.setAttribute('position', new THREE.Float32BufferAttribute([
        -0.07,0,0, 0,0.23,0, 0.02,0,0, 0.01,0,0, 0.13,0.17,0.04, 0.087,0,0,
        0,0,-0.05, 0.02,0.18,-0.08, 0,0,0.04,
    ], 3));
    clump.computeVertexNormals();
    const bloom = new THREE.OctahedronGeometry(1);
    const batches = new Map<THREE.BufferGeometry, {matrix: THREE.Matrix4; color: THREE.Color}[]>();
    const transform = new THREE.Object3D();
    function plant(geometry: THREE.BufferGeometry, color: number, x: number, y: number, z: number,
        w: number, h: number, d: number) {
        transform.position.set(x, y, z);
        transform.rotation.y = rng() * Math.PI * 2;
        transform.scale.set(w, h, d);
        transform.updateMatrix();
        if (!batches.has(geometry)) batches.set(geometry, []);
        batches.get(geometry)!.push({ matrix: transform.matrix.clone(), color: new THREE.Color(color) });
    }
    function grove(x: number, z: number, height: number, pine: boolean) {
        plant(trunk, 0x684639, x, height * 0.31, z, height * 0.19, height * 0.62, height * 0.19);
        if (pine) {
            for (let i = 0; i < 3; i++) {
                const r = height * (0.27 - i * 0.055);
                plant(peak, [0x284332,0x385739,0x556b3e][i], x, height * (0.46 + i * 0.175), z, r, height * 0.44, r);
            }
        } else {
            const r = height * 0.25;
            for (let i = 0; i < 48; i++) {
                const angle = i * 2.4;
                const radius = r * (0.6 + rng() * 0.55);
                const size = r * (0.17 + rng() * 0.28);
                plant(leaves, [0x536b32, 0x6d8039, 0x80873e][i % 3],
                    x + Math.cos(angle) * radius, height * (0.57 + rng() * 0.29),
                    z + Math.sin(angle) * radius, size, size * 0.92, size);
            }
            plant(tree, 0x647b39, x, height * 0.75, z, r, r, r);
            plant(tree, 0x3e5630, x - r * 0.59, height * 0.62, z, r * 0.94, r * 0.77, r * 0.91);
            plant(tree, 0x7d913f, x + r * 0.6, height * 0.69, z + r * 0.26, r * 0.8, r * 0.8, r * 0.8);
        }
    }
    const midX = (bounds.min[0] + bounds.max[0]) / 2;
    const midZ = (bounds.min[1] + bounds.max[1]) / 2;
    const span = Math.max(bounds.max[0]-bounds.min[0],bounds.max[1]-bounds.min[1]);
    for (let i = 0; i < 48; i++) {
        const angle = i * Math.PI / 24;
        const radius = span * (0.91 + rng() * 0.27);
        const h = span * (0.1 + rng() * 0.19);
        plant(hill, 0x526e6b, midX + Math.cos(angle) * radius, h * 0.35 - 1,
            midZ + Math.sin(angle) * radius, span * 0.28, h * 0.65, span * 0.29);
    }
    for (let i = 0; i < 200; i++) {
        const x = midX + (rng() - 0.5) * span * 1.65;
        const z = midZ + (rng() - 0.5) * span * 1.65;
        if (!contains(bounds, x, z, 1.7)) grove(x,z, 4 + rng() * 7, rng() > 0.4);
    }
    for (const rect of obstacles) {
        if (rect.kind) continue;
        const x = (rect.min[0] + rect.max[0]) / 2;
        const z = (rect.min[1] + rect.max[1]) / 2;
        const w = rect.max[0] - rect.min[0], d = rect.max[1] - rect.min[1];
        if (w <= 2 && d <= 2) {
            continue;
        } else {
            const count = Math.ceil(w / 3);
            for (let i = 0; i < count; i++) {
                const h = 2.4 + rng() * 1.8;
                plant(tree, 0x516331, rect.min[0] + w * (i + 0.5) / count, 2.65, z,
                    w / count * 0.6, 0.8, d * 0.55);
                grove(rect.min[0] + w * (i + 0.5) / count, z, h + 3, rng() > 0.5);
            }
        }
    }
    const road = areas.find(r => r.kind === 'spawn');
    const roadX = road ? (road.min[0] + road.max[0]) / 2 : 0;
    if (definition.id === 'village') {
        for (let i = 0; i < 62; i++) {
            const x = bounds.min[0] + i * 2;
            grove(x, bounds.min[1] - 3 - rng() * 9, 3 + rng() * 6, rng() > .65);
        }
    }
    for (let i = 0; i < 32000; i++) {
        const x = bounds.min[0] + rng() * (bounds.max[0] - bounds.min[0]);
        const z = bounds.min[1] + rng() * (bounds.max[1] - bounds.min[1]);
        if (areas.some(r => (r.kind === 'training' || (r.kind === 'safe' && (definition.id !== 'village' || (x >= -33 && x <= 11 && z <= 27)))) && contains(r, x, z)) || obstacles.some(r => contains(r, x, z))) continue;
        if (definition.id === 'village' && Math.abs(x - roadX) < 1.9) continue;
        const size = 0.4 + rng() * 0.85;
        const color = rng() > 0.45 ? 0x667637 : 0x9b9e50;
        plant(clump, color, x, 0, z, size, size, size);
        if (Math.abs(x-roadX) < 6) {
            for (let n = 0; n < 6; n++) {
                plant(clump, color, x + rng()*.15, 0, z + rng()*.15, size, size*(.6+rng()*.6), size);
            }
        }
        if (rng() < 0.08) {
            const color = [0xffe6a4, 0xfffcf6, 0xed8168, 0xb386e8][Math.floor(rng() * 4)];
            plant(bloom, color, x + 0.015, size * 0.19, z, 0.05,0.041,0.05);
        }
    }
    for (const [geometry, items] of batches) {
        const mesh = new THREE.InstancedMesh(geometry, new THREE.MeshStandardMaterial({ side: THREE.DoubleSide }), items.length);
        items.forEach((item, index) => {
            mesh.setMatrixAt(index, item.matrix);
            mesh.setColorAt(index, item.color);
        });
        mesh.receiveShadow = true;
        mesh.castShadow = geometry === tree || geometry === trunk || geometry === leaves;
        scene.add(mesh);
    }
}

export function decorate(scene: THREE.Scene, map: THREE.Object3D, definition: MapDefinition) {
    const underground = definition.id === 'sewer';
    if (underground) {
        scene.background = new THREE.Color(0x101c20);
        scene.fog = new THREE.FogExp2(0x152225, .047);
        scene.add(new THREE.HemisphereLight(0xbad7d5, 0x7d7e71, .58));
        const lamps = [[-3.8, 33], [3.8, 28], [1.2, 23], [-3.2, -23], [3.2, -23], [-23, 3.2], [23, 3.2]];
        for (const x of [-1, 1]) {
            for (const z of [-1, 1]) {
                lamps.push([x * 9.3, z * 7], [x * 28.5, z * 12], [x * 7, z * 9.3], [x * 12, z * 3.3]);
            }
        }
        const glass = new THREE.MeshBasicMaterial({ color: 0xffc064 });
        const cage = new THREE.MeshStandardMaterial({ color: 0x312922 });
        for (const [x, z] of lamps) {
            const lamp = new THREE.Group();
            lamp.position.set(x, 2.45, z);
            lamp.add(new THREE.Mesh(new THREE.CylinderGeometry(.13, .13, .37, 8), glass));
            for (const y of [-.21, .21]) {
                const rim = new THREE.Mesh(new THREE.CylinderGeometry(.18, .18, .07, 8), cage);
                rim.position.y = y;
                lamp.add(rim);
            }
            const light = new THREE.PointLight(0xffaf52, 33, 12);
            const wall = definition.obstacles.find(o => contains(o, x, z, .6));
            if (wall) {
                const dx = x - Math.max(wall.min[0], Math.min(wall.max[0], x));
                const dz = z - Math.max(wall.min[1], Math.min(wall.max[1], z));
                light.position.set(dx * 1.8, -.15, dz * 1.8);
                const bracket = new THREE.Mesh(new THREE.BoxGeometry(.09, .09, .09), cage);
                bracket.scale.set(1 + Math.abs(dx) * 12, 1, 1 + Math.abs(dz) * 12);
                bracket.position.set(-dx / 2, 0, -dz / 2);
                lamp.add(bracket);
            }
            lamp.add(light);
            scene.add(lamp);
        }
    } else {
        scene.background = sky();
    }
    if (!underground) scene.fog = new THREE.FogExp2(0xb9cbd6, 0.009);
    if (!underground) scene.add(new THREE.HemisphereLight(0xfff9ef, 0xb9aa97, 1.6));
    const sun = new THREE.DirectionalLight(0xffedce, 2.4);
    sun.position.set(-15, 24, 10);
    sun.castShadow = true;
    sun.shadow.mapSize.set(2048, 2048);
    Object.assign(sun.shadow.camera, { left: -32, right: 32, top: 32, bottom: -32, near: 1, far: 85 });
    sun.shadow.camera.updateProjectionMatrix();
    sun.shadow.normalBias = 0.026;
    sun.shadow.bias = -0.0002;
    const daylight = new THREE.Group();
    daylight.add(sun, sun.target);
    if (!underground) scene.add(daylight);
    const lawn = grass(), stone = paving(false);
    const ground = new THREE.MeshStandardMaterial({ map: lawn });
    const roadStone = new THREE.MeshStandardMaterial({ map: stone });
    const plaza = new THREE.MeshStandardMaterial({ map: paving(true) });
    const pasture = new THREE.MeshStandardMaterial({ map: lawn, color: 0xe7efd6 });
    const yard = new THREE.MeshStandardMaterial({ map: stone, color: 0xd7ae7b });
    const oak = finish('wood');
    const materials = new Map<string, THREE.MeshStandardMaterial>([
        ['Timber', new THREE.MeshStandardMaterial({ map: oak })],
        ['Oak', new THREE.MeshStandardMaterial({ map: oak, color: 0xc9bdaf })],
        ['Lime plaster', new THREE.MeshStandardMaterial({ map: finish('plaster') })],
        ['Terracotta', new THREE.MeshStandardMaterial({ map: finish('tile') })],
        ['Obstacle stone', new THREE.MeshStandardMaterial({ map: finish('stone') })],
        ['Brick', new THREE.MeshStandardMaterial({ map: finish('brick') })],
    ]);
    map.traverse(child => {
        if (!(child instanceof THREE.Mesh)) return;
        child.receiveShadow = true;
        const source = child.material as THREE.MeshStandardMaterial;
        const material = materials.get(source.name);
        if (material) {
            child.castShadow = true;
            const scale = source.name === 'Terracotta' ? 1.6 : source.name === 'Brick' ? 1.2 : 2.4;
            surface(child, material, scale);
        }
        const zone = definition.zones.find(zone => zone.name === child.name);
        if (zone) {
            surface(child, underground ? roadStone : ground, 5);
        } else if (source.name === 'Water') {
            const ripple = canvas(256);
            ripple.fillStyle = '#accdd4';
            ripple.fillRect(0, 0, 256, 256);
            const rng = random(18);
            for (let i = 0; i < 180; i++) {
                const x = rng() * 256, y = rng() * 256;
                ripple.strokeStyle = i % 2 ? '#f5ffffa0' : '#29525680';
                ripple.lineWidth = .5 + rng() * 2;
                ripple.beginPath();
                ripple.moveTo(x, y);
                ripple.quadraticCurveTo(x + 16, y + 5, x + 24 + rng() * 40, y);
                ripple.stroke();
            }
            source.map = texture(ripple);
            surface(child, source, 3.6);
            source.roughness = .18;
            source.metalness = .22;
            source.emissive.setHex(0x0b282b);
        } else if (source.name === 'Embers') {
            source.emissive.setHex(0xff3404);
        } else if (child.name === 'Training_yard') {
            surface(child, yard, 5);
        } else if (/^\d+_m$/.test(child.name)) {
            const label = canvas(128);
            label.fillStyle = '#45301b';
            label.fillRect(0, 0, 128, 128);
            label.fillStyle = '#fff0bd';
            label.font = 'bold 42px system-ui';
            label.textAlign = 'center';
            label.textBaseline = 'middle';
            label.fillText(child.name.replace('_', ' '), 64, 64);
            const sign = new THREE.Mesh(new THREE.PlaneGeometry(0.7, 0.7),
                new THREE.MeshBasicMaterial({ map: texture(label) }));
            const center = new THREE.Box3().setFromObject(child).getCenter(new THREE.Vector3());
            sign.position.set(center.x + 1.95, 0.026, center.z);
            sign.rotation.x = -Math.PI / 2;
            scene.add(sign);
        } else if (child.name === 'Safe_zone') {
            surface(child, plaza, 4.2);
        } else if (child.name === 'Pasture') {
            surface(child, pasture, 4);
        }
    });
    function sign(text: string, x: number, y: number, z: number, width: number, yaw = 0) {
        const label = canvas(512);
        const height = Math.round(512 * .44 / width);
        label.canvas.height = height;
        label.fillStyle = '#3a251a';
        label.fillRect(0, 0, 512, height);
        label.strokeStyle = '#ceaa69';
        label.lineWidth = 12;
        label.strokeRect(9, 9, 494, height - 18);
        label.fillStyle = '#ffe5ae';
        label.font = 'bold ' + Math.round(height * .64) + 'px Georgia';
        label.textAlign = 'center';
        label.textBaseline = 'middle';
        label.fillText(text, 256, height / 2, 450);
        const board = new THREE.Mesh(new THREE.PlaneGeometry(width, .44),
            new THREE.MeshBasicMaterial({ map: texture(label) }));
        board.position.set(x, y, z);
        board.rotation.y = yaw;
        scene.add(board);
    }
    if (underground) {
        sign('Town', 0, 2.6, 36.9, 2, Math.PI);
        return daylight;
    }
    if (definition.id === 'village') {
        sign('Sewer', -25, 2.68, 14.19, 2.35);
        sign('Meadow', -20, 3.34, 8.67, 2.7);
        sign('Weapons', -26.9, 2.53, 17.04, 2.4, Math.PI);
        sign('Training', -6.9, 2.3, 16, 2.5, -Math.PI / 2);
        const pool = new THREE.MeshStandardMaterial({ color: 0x8dd3eb, transparent: true, opacity: .63 });
        for (let i = 0; i < 10; ++i) {
            const angle = i * Math.PI / 5;
            const stream = new THREE.CatmullRomCurve3([0, .35, .7, 1].map(t =>
                new THREE.Vector3(-16.75 + Math.cos(angle) * (.08 + t * .87),
                    1.86 + .53 * Math.sin(t * Math.PI) - t * 1.33, 16 + Math.sin(angle) * (.08 + t * .87))));
            scene.add(new THREE.Mesh(new THREE.TubeGeometry(stream, 16, .025, 6), pool));
        }
    }
    const safe = definition.areas.find(area => area.kind === 'safe');
    const spawn = definition.areas.find(area => area.kind === 'spawn');
    if (definition.id === 'village' && safe && spawn) {
        const x = (spawn.min[0] + spawn.max[0]) / 2;
        for (const [start, end] of [[definition.bounds.min[1], safe.min[1]], [27, definition.bounds.max[1]]]) {
            const geometry = new THREE.PlaneGeometry(3.8, end-start);
            geometry.rotateX(-Math.PI / 2);
            geometry.translate(x, 0.008, (start+end)/2);
            const road = new THREE.Mesh(geometry, roadStone);
            road.receiveShadow = true;
            surface(road, roadStone, 4.2);
            scene.add(road);
        }
    }
    for (const { min, max, kind } of definition.areas) {
        if (kind !== 'safe' || definition.id === 'village') continue;
        const [x0, z0] = min, [x1, z1] = max;
        const inset = 0.08;
        const ring = new THREE.BufferGeometry();
        ring.setAttribute('position', new THREE.Float32BufferAttribute([
            x0, 0.019, z0, x0, 0.019, z1, x1, 0.019, z1, x1, 0.019, z0,
            x0 + inset, 0.019, z0 + inset, x0 + inset, 0.019, z1 - inset,
            x1 - inset, 0.019, z1 - inset, x1 - inset, 0.019, z0 + inset,
        ], 3));
        ring.setIndex([0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 0, 4, 3, 4, 7]);
        ring.computeVertexNormals();
        const trim = new THREE.Mesh(ring, new THREE.MeshBasicMaterial({ color: 0x83b9d1 }));
        scene.add(trim);
    }
    landscape(scene, definition);
    return daylight;
}
