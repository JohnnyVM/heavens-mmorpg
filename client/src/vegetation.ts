import * as THREE from 'three/webgpu';
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js';

type Random = () => number;

function coloredGeometry(vertices: number[], colors: number[]) {
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute('position', new THREE.Float32BufferAttribute(vertices, 3));
    geometry.setAttribute('color', new THREE.Float32BufferAttribute(colors, 3));
    geometry.computeVertexNormals();
    return geometry;
}

export function grassTuft(rng: Random) {
    const vertices: number[] = [], colors: number[] = [];
    for (let i = 0; i < 9; i++) {
        const angle = i * 2.4;
        const x = Math.cos(angle), z = Math.sin(angle);
        const height = .12 + rng() * .15;
        const reach = .06 + rng() * .1;
        const width = .007 + rng() * .006;
        const bend = .035 + rng() * .035;
        const root = new THREE.Vector3(x * .045, 0, z * .045);
        const middle = new THREE.Vector3(x * bend, height * .64, z * bend);
        const tip = new THREE.Vector3(x * reach, height, z * reach);
        const edge = new THREE.Vector3(-z * width, 0, x * width);
        const left = root.clone().sub(edge), right = root.clone().add(edge);
        const midLeft = middle.clone().addScaledVector(edge, -.65);
        const midRight = middle.clone().addScaledVector(edge, .65);
        for (const point of [left, right, midRight, left, midRight, midLeft, midLeft, midRight, tip]) {
            vertices.push(...point.toArray());
            const light = .4 + .6 * point.y / height;
            colors.push(light, light, light);
        }
    }
    return coloredGeometry(vertices, colors);
}

export function wildflower() {
    const vertices: number[] = [], colors: number[] = [];
    const stem = new THREE.CylinderGeometry(.003, .005, .21, 5).toNonIndexed().translate(0, .105, 0);
    stem.deleteAttribute('uv');
    const green = new THREE.Color(0x567138);
    for (let i = 0; i < stem.getAttribute('position').count; i++) {
        colors.push(...green.toArray());
    }
    stem.setAttribute('color', new THREE.Float32BufferAttribute(colors, 3));
    const petals: number[] = [];
    for (let i = 0; i < 5; i++) {
        const angle = i * Math.PI * .4;
        const x = Math.cos(angle), z = Math.sin(angle);
        vertices.push(0, .21, 0, x * .021 - z * .014, .226, z * .021 + x * .014,
            x * .037, .229, z * .037, 0, .21, 0, x * .037, .229, z * .037,
            x * .021 + z * .014, .226, z * .021 - x * .014);
        for (let j = 0; j < 6; j++) petals.push(1, 1, 1);
    }
    return mergeGeometries([stem, coloredGeometry(vertices, petals)]);
}

export function treeModel(rng: Random, pine: boolean) {
    // Build a unit-height tree once so each grove can share the same geometry.
    const parts: THREE.BufferGeometry[] = [];
    const up = new THREE.Vector3(0, 1, 0);
    const bark = new THREE.Color(0x674832);
    const vertices: number[] = [], colors: number[] = [];
    function branch(start: THREE.Vector3, end: THREE.Vector3, base: number, tip: number) {
        const axis = end.clone().sub(start);
        const wood = new THREE.CylinderGeometry(tip, base, axis.length(), 7, 1, true).toNonIndexed();
        wood.deleteAttribute('uv');
        wood.applyQuaternion(new THREE.Quaternion().setFromUnitVectors(up, axis.normalize()));
        wood.translate((start.x + end.x) / 2, (start.y + end.y) / 2, (start.z + end.z) / 2);
        const tones: number[] = [];
        for (let i = 0; i < wood.getAttribute('position').count; i += 6) {
            const shade = .72 + rng() * .4;
            for (let j = 0; j < 6; j++) tones.push(bark.r * shade, bark.g * shade, bark.b * shade);
        }
        wood.setAttribute('color', new THREE.Float32BufferAttribute(tones, 3));
        parts.push(wood);
    }

    function foliage(center: THREE.Vector3, radius: number) {
        const color = new THREE.Color(pine ? 0x38583d : 0x66823e);
        const count = pine ? 65 : 120;
        for (let i = 0; i < count; i++) {
            const angle = i * 2.4;
            const height = rng() * 2 - 1;
            const spread = radius * Math.sqrt(1 - height * height);
            const x = Math.cos(angle), z = Math.sin(angle);
            const origin = new THREE.Vector3(center.x + x * spread, center.y + height * radius * .8,
                center.z + z * spread);
            const size = radius * (.16 + rng() * .24);
            const across = new THREE.Vector3(-z, rng() - .5, x).multiplyScalar(size * .65);
            const tip = origin.clone().add(new THREE.Vector3(x, rng() - .75, z).multiplyScalar(size));
            const middle = origin.clone().lerp(tip, .48).addScaledVector(up, size * .26);
            const left = middle.clone().sub(across), right = middle.clone().add(across);
            const shade = (.6 + .5 * rng()) * (1 + height * .25);
            for (const point of [origin, left, right, left, tip, right]) {
                vertices.push(...point.toArray());
                const light = point === tip ? shade * 1.3 : shade;
                colors.push(color.r * light, color.g * light, color.b * light);
            }
        }
    }

    const foot = new THREE.Vector3(0, -.01, 0);
    const fork = new THREE.Vector3(.025, .32, -.012);
    const crown = new THREE.Vector3(-.018, pine ? .98 : .72, .014);
    branch(foot, fork, .047, .029);
    branch(fork, crown, .028, .006);
    if (pine) {
        for (let i = 0; i < 36; i++) {
            const t = i / 36;
            const angle = i * 2.4;
            const length = (.24 - .19 * t) * (.77 + rng() * .3);
            const start = fork.clone().lerp(crown, t);
            const end = start.clone().add(new THREE.Vector3(Math.cos(angle) * length, -.035, Math.sin(angle) * length));
            branch(start, end, .009, .003);
            foliage(start.clone().lerp(end, .68), length * .48);
        }
        foliage(crown, .045);
    } else {
        for (let i = 0; i < 7; i++) {
            const angle = i * 2.4, spread = .12 + rng() * .12;
            const start = fork.clone().lerp(crown, i * .12);
            const joint = start.clone().add(new THREE.Vector3(Math.cos(angle) * spread, .14, Math.sin(angle) * spread));
            branch(start, joint, .018 - i * .001, .01);
            for (const side of [-1, 1]) {
                const end = joint.clone().add(new THREE.Vector3(Math.cos(angle + side) * .09,
                    .1 + rng() * .09, Math.sin(angle + side) * .09));
                branch(joint, end, .01, .003);
                foliage(end, .115 + rng() * .045);
            }
        }
        foliage(crown, .17);
    }
    parts.push(coloredGeometry(vertices, colors));
    return mergeGeometries(parts);
}
