import * as THREE from 'three/webgpu';
import type { MapDefinition, Rect } from './protocol';
import { grassTuft, treeModel, wildflower } from './vegetation';
import { fountain } from './fountain';
import { lightSewer, sewerMasonry } from './sewer';
import { markPassage } from './passage';
import { canvas, random, surface, texture, waterTexture, weather } from './surfaces';

function sky(village: boolean) {
    const ctx = canvas(1024);
    const gradient = ctx.createLinearGradient(0, 0, 0, 1024);
    const horizon = village ? '#ffd2a0' : '#e5e3d6';
    gradient.addColorStop(0, village ? '#506993' : '#386999');
    gradient.addColorStop(0.33, village ? '#a7b3cd' : '#83afd4');
    gradient.addColorStop(0.5, horizon);
    gradient.addColorStop(1, horizon);
    ctx.fillStyle = gradient;
    ctx.fillRect(0, 0, 1024, 1024);
    if (!village) drawClouds(ctx);
    const map = texture(ctx);
    map.mapping = THREE.EquirectangularReflectionMapping;
    return map;
}

function drawClouds(ctx: CanvasRenderingContext2D) {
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

function villageMaterials() {
    const rng = random(632);
    const size = 1024;
    function finishSurface(color: CanvasRenderingContext2D, height: CanvasRenderingContext2D,
        grain: number, bumpScale: number, roughness: number) {
        const pixels = color.getImageData(0, 0, size, size);
        for (let i = 0; i < pixels.data.length; i += 4) {
            const noise = (rng() - .5) * grain;
            for (let channel = 0; channel < 3; channel++) pixels.data[i + channel] += noise;
        }
        color.putImageData(pixels, 0, 0);
        return { map: texture(color), bumpMap: texture(height, THREE.NoColorSpace), bumpScale, roughness };
    }

    function cobbles(plaza: boolean) {
        const color = canvas(size), height = canvas(size);
        color.fillStyle = '#594c40';
        color.fillRect(0, 0, size, size);
        height.fillStyle = '#151515';
        height.fillRect(0, 0, size, size);
        const rowHeight = size / 14;
        for (let row = 0; row < 14; row++) {
            const y = row * rowHeight, bottom = y + rowHeight;
            const widths = Array.from({ length: 11 }, () => 60 + rng() * 74);
            const total = widths.reduce((a, b) => a + b);
            let x = -rng() * 96;
            for (const width of widths) {
                const w = width / total * size;
                const tone = rng() * 36 - 18, tint = rng() * 14;
                const base = plaza ? [147 + tint, 144 + tint * .4, 137 - tint * .5] : [144, 123, 98];
                const [tl, tr, br, bl] = Array.from({ length: 4 }, () => 6 + rng() * 16);
                // Wrap the first stone to the far edge of the tile.
                for (const left of [x, x + size]) {
                    const right = left + w;
                    const stone = new Path2D();
                    stone.moveTo(left + tl, y + 3);
                    stone.lineTo(right - tr, y + 2);
                    stone.quadraticCurveTo(right - 4, y + 2, right - 3, y + tr);
                    stone.lineTo(right - 4, bottom - br);
                    stone.quadraticCurveTo(right - 6, bottom - 4, right - br, bottom - 3);
                    stone.lineTo(left + bl, bottom - 3);
                    stone.quadraticCurveTo(left + 4, bottom - 3, left + 3, bottom - bl);
                    stone.lineTo(left + 3, y + tl);
                    stone.quadraticCurveTo(left + 3, y + 4, left + tl, y + 3);
                    color.fillStyle = 'rgb(' + base.map(value => value + tone).join(',') + ')';
                    color.fill(stone);
                    color.save();
                    color.clip(stone);
                    color.strokeStyle = '#51413477';
                    color.lineWidth = 7;
                    color.stroke(stone);
                    for (let i = 0; i < 20; i++) {
                        color.fillStyle = rng() > .5 ? '#fff5de24' : '#3e2d2424';
                        color.beginPath();
                        color.ellipse(left + rng() * w, y + rng() * rowHeight, rng() * 8 + 1, rng() * 4 + 1,
                            rng() * 3, 0, Math.PI * 2);
                        color.fill();
                    }
                    color.restore();
                    height.fillStyle = '#d2d2d2';
                    height.fill(stone);
                    height.strokeStyle = '#5e5e5e';
                    height.lineWidth = 7;
                    height.stroke(stone);
                }
                x += w;
            }
        }
        height.filter = 'blur(3px)';
        height.drawImage(height.canvas, 0, 0);
        return finishSurface(color, height, 30, .018, .8);
    }

    function wood() {
        const color = canvas(size), height = canvas(size);
        color.fillStyle = '#865b37';
        color.fillRect(0, 0, size, size);
        height.fillStyle = '#aaa';
        height.fillRect(0, 0, size, size);
        for (let x = 0; x < size; x += 128) {
            color.fillStyle = rng() > .5 ? '#37231033' : '#d99e6322';
            color.fillRect(x, 0, 128, size);
            color.fillStyle = '#301d14';
            color.fillRect(x, 0, 3, size);
            height.fillStyle = '#292929';
            height.fillRect(x, 0, 4, size);
            color.fillStyle = '#efaf6c77';
            color.fillRect(x + 4, 0, 2, size);
            const knotX = x + 30 + rng() * 68, knotY = rng() * size;
            for (let i = 0; i < 100; i++) {
                const start = x + rng() * 128, phase = rng() * 6.28, amplitude = rng() * 6;
                const distance = start - knotX;
                const bend = distance / Math.max(1, Math.abs(distance)) * Math.max(0, 25 - Math.abs(distance) * .7);
                const grain = new Path2D();
                for (let y = 0; y <= size; y += 8) {
                    const offset = bend * Math.exp(-((y - knotY) ** 2) / 4400);
                    grain.lineTo(start + Math.sin(y / 81 + phase) * amplitude + offset, y);
                }
                color.lineWidth = rng() * 2 + .5;
                color.strokeStyle = rng() > .55 ? '#3e231449' : '#eec48345';
                color.stroke(grain);
                height.strokeStyle = '#66666685';
                height.stroke(grain);
            }
            color.strokeStyle = '#3c211a90';
            color.lineWidth = 2;
            for (let radius = 19; radius > 0; radius -= 3) {
                color.beginPath();
                color.ellipse(knotX, knotY, radius * .5, radius, 0, 0, Math.PI * 2);
                color.stroke();
            }
        }
        return finishSurface(color, height, 22, .006, .74);
    }

    function plaster() {
        const color = canvas(size), height = canvas(size);
        color.fillStyle = '#e3d3b6';
        color.fillRect(0, 0, size, size);
        height.fillStyle = '#a0a0a0';
        height.fillRect(0, 0, size, size);
        for (let i = 0; i < 1200; i++) {
            const x = rng() * size, y = rng() * size, radius = rng() * 64 + 2;
            const patch = color.createRadialGradient(x, y, 0, x, y, radius);
            patch.addColorStop(0, rng() > .5 ? '#fff8dd44' : '#947a5c38');
            patch.addColorStop(1, '#e1ccac00');
            color.fillStyle = patch;
            color.fillRect(x - radius, y - radius, 2 * radius, 2 * radius);
        }
        color.fillStyle = '#9c816333';
        height.fillStyle = '#6b6b6b';
        for (let i = 0; i < 3200; i++) {
            const x = rng() * size, y = rng() * size, radius = rng() * 4 + 1;
            color.fillRect(x, y, radius, radius * .75);
            height.fillRect(x, y, radius, radius * .75);
        }
        return finishSurface(color, height, 20, .002, .96);
    }

    return { plaza: cobbles(true), road: cobbles(false), wood: wood(), plaster: plaster() };
}

function contains(rect: Rect, x: number, z: number, margin = 0) {
    return x >= rect.min[0] - margin && z >= rect.min[1] - margin &&
        x <= rect.max[0] + margin && z <= rect.max[1] + margin;
}

function landscape(scene: THREE.Scene, map: THREE.Object3D, definition: MapDefinition) {
    const rng = random(634);
    const village = definition.id === 'village';
    const shapes = random(6321);
    const broadleaf = village ? [treeModel(shapes, false), treeModel(shapes, false)] : [];
    const conifers = village ? [treeModel(shapes, true), treeModel(shapes, true)] : [];
    const { bounds, areas, obstacles } = definition;
    const tree = new THREE.DodecahedronGeometry(1, 1);
    const leaves = new THREE.DodecahedronGeometry(1, 0);
    const trunk = new THREE.CylinderGeometry(0.13, 0.23, 1, 7);
    const peak = new THREE.ConeGeometry(1, 1, 10);
    const hill = new THREE.DodecahedronGeometry(1, 1);
    const clump = village ? grassTuft(shapes) : new THREE.BufferGeometry();
    const bloom = village ? wildflower() : new THREE.OctahedronGeometry(1);
    if (!village) {
        clump.setAttribute('position', new THREE.Float32BufferAttribute([
            -.07, 0, 0, 0, .23, 0, .02, 0, 0,
            .01, 0, 0, .13, .17, .04, .087, 0, 0,
            0, 0, -.05, .02, .18, -.08, 0, 0, .04,
        ], 3));
        clump.computeVertexNormals();
    }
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
        if (village) {
            const models = pine ? conifers : broadleaf;
            const shape = models[Math.floor(rng() * models.length)];
            const width = height * (.78 + rng() * .32);
            const tint = rng() > .5 ? 0xfff6df : 0xe7f4ed;
            plant(shape, tint, x, 0, z, width, height, width);
            return;
        }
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
        const z = (rect.min[1] + rect.max[1]) / 2;
        const w = rect.max[0] - rect.min[0], d = rect.max[1] - rect.min[1];
        if (w <= 2 && d <= 2) continue;
        const count = Math.ceil(w / 3);
        for (let i = 0; i < count; i++) {
            const x = rect.min[0] + w * (i + 0.5) / count;
            const h = 5.4 + rng() * 1.8;
            if (!village) plant(tree, 0x516331, x, 2.65, z, w / count * .6, .8, d * .55);
            grove(x, z, h, rng() > .5);
        }
    }
    const road = areas.find(r => r.kind === 'spawn');
    const roadX = road ? (road.min[0] + road.max[0]) / 2 : 0;
    if (village) {
        for (let i = 0; i < 62; i++) {
            const x = bounds.min[0] + i * 2;
            grove(x, bounds.min[1] - 3 - rng() * 9, 3 + rng() * 6, rng() > .65);
        }
    }
    const square = map.getObjectByName('Safe_zone_stone');
    const paved = square && new THREE.Box3().setFromObject(square);
    const training = areas.find(area => area.kind === 'training');
    const flowers = [0xffe6a4, 0xfffcf6, 0xed8168, 0xb386e8];
    function plantGrass(x: number, z: number, height: number, color: number) {
        const margin = .17;
        if (Math.abs(x - roadX) < 1.9 + margin) return;
        if (paved && x >= paved.min.x - margin && x <= paved.max.x + margin &&
            z >= paved.min.z - margin && z <= paved.max.z + margin) return;
        if (training && contains(training, x, z, margin)) return;
        if (obstacles.some(rect => contains(rect, x, z, margin))) return;
        plant(clump, color, x, 0, z, 1, height, 1);
        if (rng() < .045) {
            plant(bloom, flowers[Math.floor(rng() * flowers.length)], x, 0, z, 1, height * 1.15, 1);
        }
    }
    for (let i = 0; i < 32000; i++) {
        const x = bounds.min[0] + rng() * (bounds.max[0] - bounds.min[0]);
        const z = bounds.min[1] + rng() * (bounds.max[1] - bounds.min[1]);
        if (!village) {
            if (areas.some(r => (r.kind === 'training' || r.kind === 'safe') && contains(r, x, z)) ||
                obstacles.some(r => contains(r, x, z))) continue;
            const size = .4 + rng() * .85;
            const color = rng() > .45 ? 0x667637 : 0x9b9e50;
            plant(clump, color, x, 0, z, size, size, size);
            if (Math.abs(x - roadX) < 6) {
                for (let n = 0; n < 6; n++) {
                    plant(clump, color, x + rng() * .15, 0, z + rng() * .15, size, size * (.6 + rng() * .6), size);
                }
            }
            if (rng() < .08) {
                plant(bloom, flowers[Math.floor(rng() * flowers.length)], x + .015, size * .19, z, .05, .041, .05);
            }
            continue;
        }
        const patch = Math.sin(x * 1.2 + z * .4) + Math.cos(z * 1.6 - x * .2);
        const size = .66 + patch * .18 + rng() * .38;
        const color = patch > .5 ? 0x8e9b4a : patch < -.5 ? 0x537737 : 0x6f883b;
        plantGrass(x, z, size, color);
        if (Math.abs(x - roadX) < 6) {
            for (let n = 0; n < 4; n++) {
                plantGrass(x + rng() * .55 - .275, z + rng() * .55 - .275, size * (.7 + rng() * .4), color);
            }
        }
    }
    if (village) {
        for (const side of [-1, 1]) {
            for (let z = bounds.min[1]; z < bounds.max[1]; z += .12 + rng() * .22) {
                const x = roadX + side * (2.08 + rng() * .42);
                plantGrass(x, z, .45 + rng() * .54, 0x8b983f);
            }
        }
    }
    for (const [geometry, items] of batches) {
        const material = new THREE.MeshStandardMaterial({ side: THREE.DoubleSide, vertexColors: geometry.hasAttribute('color') });
        const mesh = new THREE.InstancedMesh(geometry, material, items.length);
        items.forEach((item, index) => {
            mesh.setMatrixAt(index, item.matrix);
            mesh.setColorAt(index, item.color);
        });
        mesh.receiveShadow = true;
        mesh.castShadow = village ? geometry !== hill && geometry !== clump && geometry !== bloom
            : geometry === tree || geometry === trunk || geometry === leaves;
        scene.add(mesh);
    }
}

export function decorate(scene: THREE.Scene, map: THREE.Object3D, definition: MapDefinition) {
    const village = definition.id === 'village';
    markPassage(scene, definition);
    if (definition.id === 'sewer') {
        lightSewer(scene);
        const brick = sewerMasonry(true);
        const stone = sewerMasonry(false);
        const ceiling = stone.clone();
        ceiling.roughness = 1;
        ceiling.roughnessMap = null;
        ceiling.color.setHex(0x9ca8a8);
        const oak = new THREE.MeshStandardMaterial({ map: finish('wood'), color: 0xc9bdaf });
        const ripples = waterTexture();
        const water = new THREE.MeshStandardMaterial({
            color: 0x306064, roughness: .2, metalness: .15, bumpMap: ripples, bumpScale: .024,
            emissive: 0x102e30, emissiveMap: ripples,
        });
        map.traverse(child => {
            if (!(child instanceof THREE.Mesh)) return;
            const name = child.material.name;
            if (child.name === 'Ceiling') surface(child, ceiling, 4);
            else if (name === 'Brick') surface(child, brick, 4);
            else if (name === 'Obstacle stone' || name === 'Sewer') surface(child, stone, 4);
            else if (name === 'Water') surface(child, water, 1.5);
            else if (name === 'Oak') surface(child, oak, 2.4);
        });
        sign('Town', 0, 2.65, 36.88, 1.65, Math.PI);
        return {
            daylight: undefined,
            updateWater(dt: number) {
                ripples.offset.x += dt * .018;
                ripples.offset.y -= dt * .008;
            },
        };
    }
    scene.background = sky(village);
    scene.fog = new THREE.FogExp2(village ? 0xe1ba91 : 0xb9cbd6, 0.009);
    scene.add(village
        ? new THREE.HemisphereLight(0xc5d9ff, 0xae938a, 1.45)
        : new THREE.HemisphereLight(0xfff9ef, 0xb9aa97, 1.6));
    const sun = village
        ? new THREE.DirectionalLight(0xffbf74, 3.65)
        : new THREE.DirectionalLight(0xffedce, 2.4);
    if (village) {
        sun.position.set(-27, 11, 8);
        sun.shadow.radius = 1.5;
    } else {
        sun.position.set(-15, 24, 10);
    }
    sun.castShadow = true;
    sun.shadow.mapSize.set(2048, 2048);
    Object.assign(sun.shadow.camera, { left: -32, right: 32, top: 32, bottom: -32, near: 1, far: 85 });
    sun.shadow.camera.updateProjectionMatrix();
    sun.shadow.normalBias = 0.026;
    sun.shadow.bias = -0.0002;
    const daylight = new THREE.Group();
    daylight.add(sun, sun.target);
    scene.add(daylight);
    const lawn = grass(), stone = paving(false);
    const finishes = village ? villageMaterials() : undefined;
    const ground = new THREE.MeshStandardMaterial({ map: lawn });
    const roadStone = new THREE.MeshStandardMaterial(finishes?.road ?? { map: stone });
    const plaza = new THREE.MeshStandardMaterial(finishes?.plaza ?? { map: paving(true) });
    const pasture = new THREE.MeshStandardMaterial({ map: lawn, color: 0xe7efd6 });
    const yard = new THREE.MeshStandardMaterial({ map: stone, color: 0xd7ae7b });
    const oak = finishes?.wood ?? { map: finish('wood') };
    const materials = new Map<string, THREE.MeshStandardMaterial>([
        ['Timber', new THREE.MeshStandardMaterial(oak)],
        ['Oak', new THREE.MeshStandardMaterial({ ...oak, color: 0xc9bdaf })],
        ['Lime plaster', new THREE.MeshStandardMaterial(finishes?.plaster ?? { map: finish('plaster') })],
        ['Terracotta', new THREE.MeshStandardMaterial({ map: finish('tile') })],
        ['Obstacle stone', new THREE.MeshStandardMaterial({ map: finish('stone') })],
        ['Brick', new THREE.MeshStandardMaterial({ map: finish('brick') })],
    ]);
    const basins: THREE.Mesh[] = [];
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
        const zone = definition.zones.find(zone => zone.name === source.name);
        if (zone) {
            surface(child, ground, 5);
        } else if (source.name === 'Water' && village) {
            surface(child, source, .65);
            basins.push(child);
        } else if (source.name === 'Embers') {
            source.emissive.setHex(0xff3404);
        } else if (source.name === 'Packed sand') {
            surface(child, yard, 5);
        } else if (source.name === 'Road') {
            surface(child, roadStone, 4.2);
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
        } else if (source.name === 'Safe zone stone') {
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
    if (village) {
        sign('Sewer', -25, 2.47, 14.45, 1.65);
        sign('Weapons', -26.9, 2.53, 17.04, 2.4, Math.PI);
        sign('Combat practice', -7.11, 2.36, 18, 2.5, -Math.PI / 2);
    }
    for (const { min, max, kind } of definition.areas) {
        if (kind !== 'safe' || village) continue;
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
    landscape(scene, map, definition);
    return { daylight, updateWater: village ? fountain(scene, basins) : undefined };
}
