import * as THREE from 'three/webgpu';
import { RoundedBoxGeometry } from 'three/addons/geometries/RoundedBoxGeometry.js';

const sphere = new THREE.SphereGeometry(1, 24, 16);
const skin = new THREE.MeshStandardMaterial({ color: 0xe9a477, roughness: 0.78 });
const cloth = new THREE.MeshStandardMaterial({ color: 0x265375 });
const edge = new THREE.MeshStandardMaterial({ color: 0xf0bb65 });
const leather = new THREE.MeshStandardMaterial({ color: 0x653832 });
const hair = new THREE.MeshStandardMaterial({ color: 0x432538 });
const dark = new THREE.MeshStandardMaterial({ color: 0x241d37 });

function mesh(parent: THREE.Object3D, geometry: THREE.BufferGeometry, material: THREE.Material,
    x: number, y: number, z: number) {
    const part = new THREE.Mesh(geometry, material);
    part.position.set(x, y, z);
    parent.add(part);
    return part;
}

function oval(parent: THREE.Object3D, material: THREE.Material, x: number, y: number, z: number,
    width: number, height: number, depth: number) {
    const part = mesh(parent, sphere, material, x, y, z);
    part.scale.set(width, height, depth);
    return part;
}

function block(parent: THREE.Object3D, material: THREE.Material, x: number, y: number, z: number,
    width: number, height: number, depth: number, radius: number) {
    return mesh(parent, new RoundedBoxGeometry(width, height, depth, 2, radius), material, x, y, z);
}

function slime() {
    const model = new THREE.Group();
    const profile = [
        [0, 0], [0.19, 0.008], [0.28, 0.04], [0.33, 0.1], [0.35, 0.18],
        [0.34, 0.26], [0.3, 0.34], [0.23, 0.42], [0.14, 0.47], [0.06, 0.49], [0, 0.5],
    ];
    const gel = new THREE.LatheGeometry(profile.map(([r, y]) => new THREE.Vector2(r, y)), 40);
    const colors = [];
    const lower = new THREE.Color(0xf53c88);
    const upper = new THREE.Color(0xffb5dc);
    const position = gel.getAttribute('position');
    for (let i = 0; i < position.count; i++) {
        const color = lower.clone().lerp(upper, position.getY(i) / 0.5);
        colors.push(color.r, color.g, color.b);
    }
    gel.setAttribute('color', new THREE.Float32BufferAttribute(colors, 3));
    const surface = new THREE.MeshPhysicalMaterial({
        vertexColors: true, roughness: 0.18, clearcoat: 1, clearcoatRoughness: 0.12,
        transparent: true, opacity: 0.57, depthWrite: false,
        emissive: 0x94104b, emissiveIntensity: 0.3,
    });
    mesh(model, gel, surface, 0, 0, 0).name = 'gel';

    const core = new THREE.MeshStandardMaterial({
        color: 0xa50c4e, emissive: 0xd61553, emissiveIntensity: 0.55, roughness: 0.32,
    });
    mesh(model, new THREE.IcosahedronGeometry(0.113, 1), core, 0, 0.235, 0).name = 'core';
    return model;
}

const metal = new THREE.MeshStandardMaterial({ color: 0xb9cbd5, metalness: 0.45, roughness: 0.32 });
const crystal = new THREE.MeshStandardMaterial({ color: 0x75edff, emissive: 0x157aaa });
const straw = new THREE.MeshStandardMaterial({ color: 0xd7ae5e });

function equipment(hand: THREE.Group, side: number) {
    if (side === 1) {
        for (const name of ['dagger', 'sword', 'mace']) {
            const weapon = new THREE.Group();
            weapon.name = name;
            hand.add(weapon);
            block(weapon, leather, 0, 0, 0, 0.038, 0.2, 0.04, 0.01);
            block(weapon, edge, 0, 0.095, 0, 0.16, 0.035, 0.055, 0.009);
            const length = name === 'dagger' ? 0.25 : 0.54;
            block(weapon, metal, 0, 0.1 + length / 2, 0, 0.06, length, 0.022, 0.008);
            if (name === 'mace') {
                mesh(weapon, new THREE.IcosahedronGeometry(0.1), metal, 0, length + 0.1, 0);
            } else {
                mesh(weapon, new THREE.ConeGeometry(0.034, 0.082, 4), metal, 0, length + 0.14, 0);
            }
        }
        return;
    }
    const book = new THREE.Group();
    book.name = 'book';
    book.rotation.x = -0.5;
    hand.add(book);
    block(book, leather, 0, 0.12, -0.04, 0.25, 0.32, 0.06, 0.012);
    block(book, edge, 0, 0.12, -0.04, 0.23, 0.305, 0.065, 0.008);
    block(book, cloth, 0, 0.12, 0, 0.24, 0.31, 0.02, 0.008);
    mesh(book, new THREE.OctahedronGeometry(0.055), crystal, 0, 0.13, 0.023);
    const bow = new THREE.Group();
    bow.name = 'bow';
    hand.add(bow);
    const points = [-1, -0.7, -0.35, 0, 0.35, 0.7, 1].map(y =>
        new THREE.Vector3(0, y * 0.62, 0.24 * y * y));
    mesh(bow, new THREE.TubeGeometry(new THREE.CatmullRomCurve3(points), 30, 0.019, 8), leather, 0, 0, 0);
    for (const sign of [-1, 1]) {
        const string = mesh(bow, new THREE.CylinderGeometry(0.003, 0.003, 1, 5), edge, 0, 0, 0);
        string.name = 'string' + sign;
    }
    const arrow = new THREE.Group();
    arrow.name = 'arrow';
    bow.add(arrow);
    mesh(arrow, new THREE.CylinderGeometry(0.009, 0.009, 0.65, 6), straw, 0, 0, 0).rotation.x = Math.PI / 2;
    mesh(arrow, new THREE.ConeGeometry(0.024, 0.07, 6), metal, 0, 0, -0.36).rotation.x = -Math.PI / 2;
}

function practice(bullseye: boolean) {
    const model = new THREE.Group();
    block(model, leather, 0, 0.08, 0, 0.65, 0.16, 0.55, 0.03);
    block(model, leather, 0, 0.75, 0, 0.13, 1.5, 0.13, 0.015);
    if (bullseye) {
        const red = new THREE.MeshStandardMaterial({ color: 0xbb3423 });
        const ivory = new THREE.MeshStandardMaterial({ color: 0xffe6ba });
        for (let i = 0; i < 5; i++) {
            mesh(model, new THREE.CylinderGeometry(0.62 - i * 0.12, 0.62 - i * 0.12, 0.09, 40),
                i % 2 ? ivory : red, 0, 1.45, 0.08 + i * 0.012).rotation.x = Math.PI / 2;
        }
    } else {
        block(model, leather, 0, 1.24, 0, 1.22, 0.1, 0.1, 0.016);
        block(model, straw, 0, 1.15, 0, 0.57, 0.77, 0.36, 0.12);
        oval(model, straw, 0, 1.74, 0, 0.175, 0.21, 0.17);
        for (const y of [0.87, 1.42]) block(model, leather, 0, y, 0, 0.58, 0.05, 0.37, 0.015);
        block(model, cloth, 0, 1.27, 0.185, 0.29, 0.25, 0.025, 0.01);
        block(model, edge, 0, 1.27, 0.2, 0.12, 0.12, 0.025, 0.01).rotation.z = Math.PI / 4;
    }
    return model;
}

function fist(side: number) {
    const hand = new THREE.Group();
    hand.name = "hand";
    equipment(hand, side);
    block(hand, skin, 0, 0, 0, 0.093, 0.1, 0.105, 0.025);
    for (let i = 0; i < 4; i++) {
        const y = 0.036 - i * 0.024;
        block(hand, skin, -side * 0.008, y, -0.045, 0.081, 0.024, 0.064, 0.011);
    }
    const thumb = oval(hand, skin, -side * 0.043, 0.014, -0.029, 0.019, 0.039, 0.023);
    thumb.rotation.x = 0.48;
    thumb.rotation.z = -side * 0.25;
    return hand;
}

function sleeve(parent: THREE.Group, length: number) {
    const fabric = mesh(parent, new THREE.CylinderGeometry(0.064, 0.042, length, 20),
        cloth, 0, -length / 2, 0);
    fabric.scale.z = 1.08;
    mesh(parent, new THREE.CylinderGeometry(0.051, 0.048, 0.065, 20), leather, 0, -length + 0.03, 0);
    mesh(parent, new THREE.CylinderGeometry(0.052, 0.052, 0.012, 20), edge, 0, -length + 0.05, 0);
}

function firstPersonArm(side: number) {
    const hand = fist(side);
    const forearm = new THREE.Group();
    sleeve(forearm, 0.58);
    forearm.rotation.x = -Math.PI / 2;
    forearm.position.z = 0.045;
    hand.add(forearm);
    return hand;
}

function arm(side: number) {
    const shoulder = new THREE.Group();
    shoulder.name = 'arm' + side;
    shoulder.position.set(side * 0.215, 0.423, 0);
    oval(shoulder, cloth, 0, 0, 0, 0.076, 0.075, 0.092);
    mesh(shoulder, new THREE.CylinderGeometry(0.076, 0.058, 0.29, 20), cloth, 0, -0.145, 0);
    const elbow = new THREE.Group();
    elbow.name = 'elbow';
    elbow.position.y = -0.29;
    shoulder.add(elbow);
    oval(elbow, cloth, 0, 0, 0, 0.059, 0.06, 0.061);
    sleeve(elbow, 0.25);
    const hand = fist(side);
    hand.position.y = -0.29;
    hand.rotation.x = -Math.PI / 2;
    elbow.add(hand);
    return shoulder;
}

function leg(side: number) {
    const hip = new THREE.Group();
    hip.name = 'leg' + side;
    hip.position.set(side * 0.1, 0.86, 0);
    mesh(hip, new THREE.CylinderGeometry(0.094, 0.068, 0.4, 20), dark, 0, -0.2, 0);
    const knee = new THREE.Group();
    knee.name = 'knee';
    knee.position.y = -0.4;
    hip.add(knee);
    oval(knee, dark, 0, 0, 0, 0.069, 0.071, 0.072);
    mesh(knee, new THREE.CylinderGeometry(0.072, 0.048, 0.35, 20), leather, 0, -0.175, 0);
    mesh(knee, new THREE.CylinderGeometry(0.079, 0.079, 0.045, 20), leather, 0, -0.055, 0);
    block(knee, leather, 0, -0.384, -0.048, 0.139, 0.109, 0.25, 0.035);
    block(knee, dark, 0, -0.443, -0.05, 0.144, 0.034, 0.258, 0.012);
    return hip;
}

function head() {
    const group = new THREE.Group();
    group.position.y = 0.687;
    mesh(group, new THREE.CylinderGeometry(0.065, 0.072, 0.16, 20), skin, 0, -0.12, 0);
    oval(group, skin, 0, 0, 0, 0.116, 0.147, 0.127);
    oval(group, skin, 0, -0.014, -0.119, 0.019, 0.029, 0.018);
    oval(group, hair, 0, 0.092, 0.012, 0.128, 0.079, 0.135);
    oval(group, hair, 0, 0.025, 0.073, 0.122, 0.11, 0.078);
    for (const side of [-1, 1]) {
        oval(group, skin, side * 0.112, -0.013, 0, 0.019, 0.035, 0.017);
        oval(group, dark, side * 0.045, 0.008, -0.116, 0.012, 0.016, 0.009);
        const brow = oval(group, hair, side * 0.047, 0.033, -0.109, 0.025, 0.006, 0.009);
        brow.rotation.z = side * 0.13;
        const lock = oval(group, hair, side * 0.074, 0.087, -0.069, 0.045, 0.073, 0.06);
        lock.rotation.z = side * 0.65;
    }
    return group;
}

function adventurer() {
    const model = new THREE.Group();
    const torso = new THREE.Group();
    torso.name = 'torso';
    torso.position.y = 0.92;
    model.add(torso);
    const profile = [
        [0.171, 0], [0.17, 0.1], [0.19, 0.24], [0.218, 0.36],
        [0.221, 0.41], [0.205, 0.45], [0.154, 0.48], [0.075, 0.5],
    ];
    const armor = block(torso, metal, 0, 0.29, 0, 0.49, 0.39, 0.34, 0.08);
    armor.name = 'armor';
    const tunic = mesh(torso, new THREE.LatheGeometry(profile.map(([r, y]) => new THREE.Vector2(r, y)), 24),
        cloth, 0, 0, 0);
    tunic.scale.z = 0.68;
    const skirt = mesh(torso, new THREE.CylinderGeometry(0.176, 0.217, 0.16, 24), cloth, 0, -0.077, 0);
    skirt.scale.z = 0.72;
    const belt = mesh(torso, new THREE.CylinderGeometry(0.185, 0.185, 0.069, 24), leather, 0, 0.003, 0);
    belt.scale.z = 0.75;
    block(torso, edge, 0, 0.007, -0.141, 0.085, 0.058, 0.015, 0.006);
    const scarf = new THREE.MeshStandardMaterial({ color: 0xc14b33 });
    oval(torso, scarf, 0, 0.479, 0, 0.151, 0.056, 0.137);
    block(torso, scarf, 0.065, 0.303, 0.143, 0.101, 0.33, 0.035, 0.015).rotation.z = 0.12;
    torso.add(head());
    for (const side of [-1, 1]) {
        torso.add(arm(side));
        model.add(leg(side));
    }
    return model;
}

export const dummyModel = practice(false);
export const bullseyeModel = practice(true);
export const slimeModel = slime();
export const adventurerModel = adventurer();
export const hands = [-1, 1].map(firstPersonArm);
