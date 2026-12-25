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
    gradient.addColorStop(0, '#225990');
    gradient.addColorStop(0.33, '#64b2dd');
    gradient.addColorStop(0.5, '#fff4d6');
    gradient.addColorStop(1, '#fff4d6');
    ctx.fillStyle = gradient;
    ctx.fillRect(0, 0, 1024, 1024);
    const rng = random(17);
    for (let i = 0; i < 46; i++) {
        const x = rng() * 1024, y = 265 + rng() * 202;
        for (let j = 0; j < 12; j++) {
            const cx = x + rng() * 55, cy = y - rng() * 9;
            const radius = 4 + rng() * 16;
            const cloud = ctx.createRadialGradient(cx, cy, 0, cx, cy, radius);
            cloud.addColorStop(0, 'rgba(255,255,255,0.68)');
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
    ctx.fillStyle = '#9bae58';
    ctx.fillRect(0, 0, 512, 512);
    for (let i = 0; i < 1800; i++) {
        const radius = 5 + rng() * 48;
        const x = rng() * 512, y = rng() * 512;
        const patch = ctx.createRadialGradient(x, y, 0, x, y, radius);
        patch.addColorStop(0, rng() > 0.4 ? '#f0d97830' : '#13553c42');
        patch.addColorStop(1, '#78ae5800');
        ctx.fillStyle = patch;
        ctx.fillRect(x - radius, y - radius, radius * 2, radius * 2);
    }
    for (let i = 0; i < 29000; i++) {
        const x = rng() * 512, y = rng() * 512;
        ctx.fillStyle = rng() > 0.5 ? '#f7ec9960' : '#3d662166';
        ctx.fillRect(x, y, 1 + rng() * 2, 1 + rng() * 4);
    }
    return texture(ctx);
}

function paving(plaza: boolean) {
    const ctx = canvas(512);
    const rng = random(10);
    ctx.fillStyle = plaza ? '#507c89' : '#725b46';
    ctx.fillRect(0, 0, 512, 512);
    for (let row = 0; row < 8; row++) {
        for (let col = -1; col < 4; col++) {
            const x = col * 128 + (row % 2) * 64, y = row * 64;
            const tint = Math.floor(rng() * 17);
            ctx.fillStyle = plaza ? `rgb(${133+tint},${183+tint},${190+tint})` : `rgb(${161+tint},${137+tint},${109+tint})`;
            ctx.beginPath();
            ctx.roundRect(x + 1, y + 1, 126, 62, 4);
            ctx.fill();
            ctx.fillStyle = '#ffffff43';
            ctx.fillRect(x + 4, y + 2, 120, 2);
            ctx.fillStyle = '#142c4130';
            ctx.fillRect(x + 4, y + 60, 120, 2);
            for (let k = 0; k < 150; k++) {
                ctx.fillStyle = rng() > 0.5 ? '#5d4c431c' : '#ffffff28';
                ctx.fillRect(x + 4 + rng() * 116, y + 4 + rng() * 54, 1 + rng() * 3, 1 + rng() * 2);
            }
        }
    }
    return texture(ctx);
}

function surface(object: THREE.Object3D, map: THREE.Texture, color: number, scale: number) {
    const mesh = object as THREE.Mesh;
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
    mesh.material = new THREE.MeshStandardMaterial({ color, map });
}

function contains(rect: Rect, x: number, z: number, margin = 0) {
    return x >= rect.min[0] - margin && z >= rect.min[1] - margin &&
        x <= rect.max[0] + margin && z <= rect.max[1] + margin;
}

function landscape(scene: THREE.Scene, definition: MapDefinition) {
    const rng = random(634);
    const { bounds, areas, obstacles } = definition;
    const tree = new THREE.IcosahedronGeometry(1, 0);
    const trunk = new THREE.CylinderGeometry(0.13, 0.23, 1, 7);
    const peak = new THREE.ConeGeometry(1, 1, 7);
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
                plant(peak, [0x245449,0x327056,0x4b8e63][i], x, height * (0.46 + i * 0.175), z, r, height * 0.44, r);
            }
        } else {
            const r = height * 0.25;
            plant(tree, 0x609340, x, height * 0.75, z, r, r, r);
            plant(tree, 0x416f3c, x - r * 0.59, height * 0.62, z, r * 0.94, r * 0.77, r * 0.91);
            plant(tree, 0x89ae42, x + r * 0.6, height * 0.69, z + r * 0.26, r * 0.8, r * 0.8, r * 0.8);
        }
    }
    const midX = (bounds.min[0] + bounds.max[0]) / 2;
    const midZ = (bounds.min[1] + bounds.max[1]) / 2;
    const span = Math.max(bounds.max[0]-bounds.min[0],bounds.max[1]-bounds.min[1]);
    for (let i = 0; i < 48; i++) {
        const angle = i * Math.PI / 24;
        const radius = span * (0.91 + rng() * 0.27);
        const h = span * (0.22 + rng() * 0.32);
        plant(peak, 0x698c94, midX + Math.cos(angle) * radius, h * 0.5 - 1,
            midZ + Math.sin(angle) * radius, span * 0.31, h, span * 0.32);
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
            plant(peak, 0x648268, x, 3.2, z, w * 0.75, 0.85, d * 0.75);
        } else {
            const count = Math.ceil(w / 3);
            for (let i = 0; i < count; i++) {
            const h = 2.4 + rng() * 1.8;
                plant(tree, 0x558743, rect.min[0] + w * (i + 0.5) / count, 2.65, z,
                    w / count * 0.6, 0.8, d * 0.55);
                grove(rect.min[0] + w * (i + 0.5) / count, z, h + 3, rng() > 0.5);
            }
        }
    }
    for (let i = 0; i < 7500; i++) {
        const x = bounds.min[0] + rng() * (bounds.max[0] - bounds.min[0]);
        const z = bounds.min[1] + rng() * (bounds.max[1] - bounds.min[1]);
        if (areas.some(r => (r.kind === 'safe' || r.kind === 'training') && contains(r, x, z)) || obstacles.some(r => contains(r, x, z))) continue;
        const size = 0.45 + rng() * 0.95;
        plant(clump, rng() > 0.45 ? 0x578e39 : 0xb5c54a, x, 0, z, size,size,size);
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
        scene.add(mesh);
    }
}

export function decorate(scene: THREE.Scene, map: THREE.Object3D, definition: MapDefinition) {
    scene.background = sky();
    scene.fog = new THREE.FogExp2(0xc5e0ed, 0.012);
    scene.add(new THREE.HemisphereLight(0xfff9e9, 0xc3bbac, 1.65));
    const sun = new THREE.DirectionalLight(0xffecd0, 2.05);
    sun.position.set(-15, 24, 10);
    const rim = new THREE.DirectionalLight(0xbde9ff, 1.3);
    rim.position.set(6, 7, -15);
    scene.add(sun, rim);
    const lawn = grass(), stone = paving(false), plaza = paving(true);
    map.traverse(child => {
        if (!(child instanceof THREE.Mesh)) return;
        const zone = definition.zones.find(zone => zone.name === child.name);
        if (zone) {
            surface(child, lawn, 0xffffff, 5);
        } else if (child.name === 'Training_yard') {
            surface(child, stone, 0xd7ae7b, 5);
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
            surface(child, plaza, 0xffffff, 6);
        } else if (child.name === 'Pasture') {
            surface(child, lawn, 0xb9db84, 4);
        } else if (child.name.startsWith('Obstacle') && !definition.obstacles[Number(child.name.split('_')[1]) - 1]?.kind) {
            surface(child, stone, 0xffffff, 4);
        }
    });
    for (const { min, max, kind } of definition.areas) {
        if (kind !== 'safe') continue;
        const [x0, z0] = min, [x1, z1] = max;
        const inset = 0.08;
        const ring = new THREE.BufferGeometry();
        ring.setAttribute('position', new THREE.Float32BufferAttribute([
            x0, 0.019, z0, x0, 0.019, z1, x1, 0.019, z1, x1, 0.019, z0,
            x0 + inset, 0.019, z0 + inset, x0 + inset, 0.019, z1 - inset,
            x1 - inset, 0.019, z1 - inset, x1 - inset, 0.019, z0 + inset,
        ], 3));
        ring.setIndex([0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 0, 4, 3, 4, 7]);
        const trim = new THREE.Mesh(ring, new THREE.MeshBasicMaterial({ color: 0xc9fdff }));
        scene.add(trim);
    }
    landscape(scene, definition);
}
