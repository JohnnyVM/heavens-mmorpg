import * as THREE from 'three/webgpu';
import { RoundedBoxGeometry } from 'three/addons/geometries/RoundedBoxGeometry.js';
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js';

const sphere = new THREE.SphereGeometry(1, 24, 16);
const skin = new THREE.MeshStandardMaterial({ color: 0xe2a47c, roughness: 0.78 });
const fabric = document.createElement('canvas');
fabric.width = fabric.height = 128;
const weave = fabric.getContext('2d')!;
weave.fillStyle = '#e5e5e5';
weave.fillRect(0, 0, 128, 128);
for (let i = 0; i < 128; i += 2) {
    weave.fillStyle = '#ffffff88';
    weave.fillRect(i, 0, 1, 128);
    weave.fillStyle = '#a8a8a855';
    weave.fillRect(0, i, 128, 1);
}
const linen = new THREE.CanvasTexture(fabric);
linen.wrapS = linen.wrapT = THREE.RepeatWrapping;
linen.repeat.set(3, 3);
const cloth = new THREE.MeshStandardMaterial({ color: 0x354e74, map: linen });
const edge = new THREE.MeshStandardMaterial({ color: 0xc5984d, metalness: 0.3, roughness: 0.45 });
const leather = new THREE.MeshStandardMaterial({ color: 0x593320 });
const hair = new THREE.MeshStandardMaterial({ color: 0x301f19 });
const dark = new THREE.MeshStandardMaterial({ color: 0x292321 });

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
    const lower = new THREE.Color(0xf9618a);
    const upper = new THREE.Color(0xffb5dc);
    const position = gel.getAttribute('position');
    for (let i = 0; i < position.count; i++) {
        const color = lower.clone().lerp(upper, position.getY(i) / 0.5);
        colors.push(color.r, color.g, color.b);
    }
    gel.setAttribute('color', new THREE.Float32BufferAttribute(colors, 3));
    const surface = new THREE.MeshPhysicalMaterial({
        vertexColors: true, roughness: 0.18, clearcoat: 1, clearcoatRoughness: 0.12,
        transparent: true, opacity: 0.43, depthWrite: false,
        emissive: 0x94104b, emissiveIntensity: 0.3,
    });
    mesh(model, gel, surface, 0, 0, 0).name = 'gel';

    const core = new THREE.MeshStandardMaterial({
        color: 0xa50c4e, emissive: 0xd61553, emissiveIntensity: 0.55, roughness: 0.32,
    });
    const gem = mesh(model, new THREE.OctahedronGeometry(0.103), core, 0, 0.235, 0);
    gem.name = 'core';
    gem.scale.y = 1.25;
    return model;
}

const metal = new THREE.MeshStandardMaterial({ color: 0x929996, metalness: 0.58, roughness: 0.42 });
const crystal = new THREE.MeshStandardMaterial({ color: 0x5da7d2, emissive: 0x134758 });
const straw = new THREE.MeshStandardMaterial({ color: 0xd7ae5e });

function spellPage(title: string, gesture: string, mana: number) {
    const canvas = document.createElement('canvas');
    canvas.width = 256;
    canvas.height = 320;
    const ink = canvas.getContext('2d')!;
    ink.fillStyle = '#f4dfae';
    ink.fillRect(0, 0, canvas.width, canvas.height);
    ink.strokeStyle = '#986535';
    ink.lineWidth = 3;
    ink.strokeRect(12, 12, 232, 296);
    ink.textAlign = 'center';
    ink.fillStyle = '#503422';
    ink.font = 'bold 42px Georgia';
    ink.fillText(title, 128, 68);
    ink.font = '30px Georgia';
    ink.fillText(mana + ' mana', 128, 117);
    ink.font = 'bold 110px Georgia';
    ink.fillText(gesture, 128, 236);
    const map = new THREE.CanvasTexture(canvas);
    map.colorSpace = THREE.SRGBColorSpace;
    return new THREE.MeshStandardMaterial({ map });
}

const parchment = new THREE.MeshStandardMaterial({ color: 0xe7d2a0 });
const boltPage = spellPage('Bolt', '↑', 25);
const mendPage = spellPage('Mend', 'V', 20);

function equipment(hand: THREE.Bone, side: number) {
    if (side === 1) {
        for (const name of ['dagger', 'sword', 'mace']) {
            const weapon = new THREE.Group();
            weapon.name = name;
            hand.add(weapon);
            const shaft = name === 'dagger' ? .105 : .13;
            const guardHeight = shaft / 2;
            const bladeLength = name === 'dagger' ? .19 : name === 'sword' ? .39 : .27;
            block(weapon, leather, 0, 0, 0, .027, shaft, .027, .008);
            for (let turn = 0; turn < 5; turn++) {
                const y = (turn - 2) * .019;
                const wrap = block(weapon, dark, 0, y, -.001, .029, .008, .029, .004);
                wrap.rotation.z = .14;
            }
            block(weapon, edge, 0, guardHeight, 0, .074, .01, .021, .004);
            for (const sign of [-1, 1]) {
                const quillon = block(weapon, edge, sign * .031, guardHeight, 0,
                    .012, .017, .021, .004);
                quillon.rotation.z = sign * .3;
            }
            block(weapon, leather, 0, -guardHeight, 0, .023, .017, .025, .006);
            const striking = new THREE.Group();
            striking.name = 'striking';
            if (name === 'mace') {
                mesh(striking, new THREE.CylinderGeometry(.026, .019, bladeLength, 8),
                    metal, 0, bladeLength / 2, 0);
                for (const sign of [-1, 1]) {
                    mesh(striking, new THREE.ConeGeometry(.019, .042, 6), metal,
                        0, sign > 0 ? bladeLength : 0, 0);
                }
            } else {
                const half = name === 'dagger' ? .021 : .03;
                const blade = new THREE.Shape();
                blade.moveTo(-half * .58, 0);
                blade.lineTo(-half, bladeLength * .72);
                blade.lineTo(-half * .44, bladeLength * .91);
                blade.lineTo(0, bladeLength);
                blade.lineTo(half * .44, bladeLength * .91);
                blade.lineTo(half, bladeLength * .72);
                blade.lineTo(half * .58, 0);
                blade.closePath();
                const geometry = new THREE.ExtrudeGeometry(blade, {
                    depth: .012, bevelEnabled: true, bevelSegments: 1,
                    steps: 1, bevelSize: .002, bevelThickness: .002,
                });
                geometry.translate(0, 0, -.006);
                mesh(striking, geometry, metal, 0, 0, 0);
                const fuller = block(striking, dark, 0, bladeLength * .39,
                    .012, .003, bladeLength * .48, .002, .001);
                fuller.rotation.z = .02;
            }
            // Measure the actual beveled mesh, including the mace caps, once.
            const bounds = new THREE.Box3().setFromObject(striking, true);
            striking.userData = {
                size: bounds.getSize(new THREE.Vector3()).toArray(),
                center: bounds.getCenter(new THREE.Vector3()).toArray(),
            };
            weapon.add(striking);
        }
        return;
    }
    const grip = new THREE.Group();
    grip.name = 'book';
    grip.position.set(.14, 0, -.025);
    grip.rotation.x = -.72;
    hand.add(grip);
    block(grip, cloth, 0, 0, -.065, .25, .32, .016, .006);
    block(grip, parchment, 0, 0, -.036, .235, .302, .042, .004);
    mesh(grip, new THREE.PlaneGeometry(.23, .3), boltPage, 0, 0, -.014);
    block(grip, leather, -.125, 0, -.035, .015, .32, .075, .006);
    const hinge = new THREE.Group();
    hinge.name = 'hinge';
    hinge.position.set(-.125, 0, -.01);
    grip.add(hinge);
    const book = new THREE.Group();
    book.position.set(.125, -.12, .01);
    hinge.add(book);
    block(book, parchment, 0, .12, -.014, .235, .302, .012, .004);
    mesh(book, new THREE.PlaneGeometry(.23, .3), mendPage, 0, .12, -.021).rotation.y = Math.PI;
    block(book, cloth, 0, 0.12, 0, 0.24, 0.31, 0.02, 0.008);
    for (const sign of [-1, 1]) {
        block(book, edge, 0, .12 + sign*.137, .011, .208, .006, .004, .002);
        block(book, edge, sign*.101, .12, .011, .006, .27, .004, .002);
        for (const end of [-1, 1]) {
            block(book, edge, sign*.1, .12 + end*.136, .013, .031, .031, .008, .004);
            oval(book, leather, sign*.1, .12 + end*.136, .018, .008, .008, .003);
        }
    }
    block(book, edge, 0, .13, .014, .09, .09, .009, .008).rotation.z = Math.PI / 4;
    mesh(grip, new THREE.OctahedronGeometry(0.048), crystal, 0, .01, .024).name = 'focus';
    const wand = new THREE.Group();
    wand.name = 'wand';
    wand.rotation.x = -.35;
    hand.add(wand);
    mesh(wand, new THREE.CylinderGeometry(.012, .023, .48, 10), leather, 0, .17, 0);
    for (const y of [.05, .34, .4]) {
        mesh(wand, new THREE.CylinderGeometry(.028, .028, .03, 10), edge, 0, y, 0);
    }
    const tip = mesh(wand, new THREE.OctahedronGeometry(.065), crystal, 0, .47, 0);
    tip.name = 'focus';
    tip.scale.y = 1.4;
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
    const longbow = bow.clone();
    longbow.name = 'longbow';
    for (const sign of [-1, 1]) {
        block(longbow, edge, 0, sign * .43, .115, .045, .09, .05, .01).rotation.x = sign * .5;
    }
    hand.add(longbow);
}

function practice(bullseye: boolean) {
    const model = new THREE.Group();
    block(model, leather, 0, 0.08, 0, 0.64, 0.16, 0.64, 0.03);
    block(model, leather, 0, 0.75, 0, 0.13, 1.5, 0.13, 0.015);
    if (bullseye) {
        const red = new THREE.MeshStandardMaterial({ color: 0xbb3423 });
        const ivory = new THREE.MeshStandardMaterial({ color: 0xffe6ba });
        for (let i = 0; i < 5; i++) {
            mesh(model, new THREE.CylinderGeometry(0.62 - i * 0.12, 0.62 - i * 0.12, 0.09, 40),
                i % 2 ? ivory : red, 0, 1.45, 0.08 + i * 0.012).rotation.x = Math.PI / 2;
        }
    } else {
        block(model, leather, 0, 1.24, 0, 0.64, 0.1, 0.1, 0.016);
        block(model, straw, 0, 1.15, 0, 0.57, 0.77, 0.36, 0.12);
        oval(model, straw, 0, 1.74, 0, 0.175, 0.21, 0.17);
        for (const y of [0.87, 1.42]) block(model, leather, 0, y, 0, 0.58, 0.05, 0.37, 0.015);
        block(model, cloth, 0, 1.27, 0.185, 0.29, 0.25, 0.025, 0.01);
        block(model, edge, 0, 1.27, 0.2, 0.12, 0.12, 0.025, 0.01).rotation.z = Math.PI / 4;
    }
    return model;
}

function fist(side: number) {
    const hand = new THREE.Bone();
    hand.name = 'hand';
    const fingers = new THREE.Bone();
    fingers.name = 'fingers';
    hand.add(fingers);
    block(fingers, skin, 0, 0, 0, 0.093, 0.1, 0.105, 0.025);
    for (let i = 0; i < 4; i++) {
        const y = 0.036 - i * 0.024;
        block(fingers, skin, -side * 0.008, y, -0.045, 0.081, 0.024, 0.064, 0.011);
    }
    const thumb = oval(fingers, skin, -side * 0.043, 0.014, -0.029, 0.019, 0.039, 0.023);
    thumb.rotation.x = 0.48;
    thumb.rotation.z = -side * 0.25;
    const bounds = new THREE.Box3().setFromObject(fingers, true);
    fingers.userData = { size: bounds.getSize(new THREE.Vector3()).toArray(), center: bounds.getCenter(new THREE.Vector3()).toArray() };
    return hand;
}

function sleeve(parent: THREE.Bone, length: number) {
    const fabric = mesh(parent, new THREE.CylinderGeometry(0.064, 0.042, length, 20, 8),
        cloth, 0, -length / 2, 0);
    fabric.scale.z = 1.08;
    mesh(parent, new THREE.CylinderGeometry(0.051, 0.048, 0.065, 20), leather, 0, -length + 0.03, 0);
    for (const offset of [.012, .051]) {
        mesh(parent, new THREE.CylinderGeometry(0.053, 0.053, 0.007, 20), edge, 0, -length + offset, 0);
    }
    for (let i = 0; i < 3; i++) {
        const fold = mesh(parent, new THREE.TorusGeometry(.051 + i*.003, .005, 8, 24),
            cloth, 0, -length + .085 + i*.03, 0);
        fold.rotation.set(Math.PI/2, .14 * (i-1), 0);
    }
}

const armLength = 0.34;

function arm(side: number) {
    const shoulder = new THREE.Bone();
    shoulder.name = 'arm' + side;
    shoulder.position.set(side * 0.2, 0.44, 0);
    oval(shoulder, cloth, 0, 0, 0, 0.076, 0.075, 0.092);
    mesh(shoulder, new THREE.CylinderGeometry(0.076, 0.058, armLength, 20, 8), cloth, 0, -armLength / 2, 0);
    const elbow = new THREE.Bone();
    elbow.name = 'elbow';
    elbow.position.y = -armLength;
    shoulder.add(elbow);
    oval(elbow, cloth, 0, 0, 0, 0.059, 0.06, 0.061);
    sleeve(elbow, armLength);
    const hand = fist(side);
    hand.position.y = -armLength;
    hand.rotation.x = -Math.PI / 2;
    elbow.add(hand);
    return shoulder;
}

function leg(side: number) {
    const hip = new THREE.Bone();
    hip.name = 'leg' + side;
    hip.position.set(side * 0.1, 0.86, 0);
    mesh(hip, new THREE.CylinderGeometry(0.094, 0.068, 0.4, 20, 8), dark, 0, -0.2, 0);
    const knee = new THREE.Bone();
    knee.name = 'knee';
    knee.position.y = -0.4;
    hip.add(knee);
    oval(knee, dark, 0, 0, 0, 0.069, 0.071, 0.072);
    mesh(knee, new THREE.CylinderGeometry(0.072, 0.048, 0.35, 20, 8), leather, 0, -0.175, 0);
    mesh(knee, new THREE.CylinderGeometry(0.079, 0.079, 0.045, 20), leather, 0, -0.055, 0);
    block(knee, leather, 0, -0.384, -0.048, 0.139, 0.109, 0.25, 0.035);
    block(knee, dark, 0, -0.443, -0.05, 0.144, 0.034, 0.258, 0.012);
    return hip;
}

function head() {
    const group = new THREE.Bone();
    group.name = 'head';
    group.position.y = 0.687;
    mesh(group, new THREE.CylinderGeometry(0.055, 0.069, 0.16, 20), skin, 0, -0.12, 0);
    const profile = [
        [0,-.126], [.032,-.122], [.055,-.108], [.075,-.084], [.09,-.054],
        [.101,-.021], [.102,.012], [.105,.041], [.104,.079], [.093,.115],
        [.063,.139], [0,.148],
    ];
    const face = new THREE.LatheGeometry(profile.map(([r,y]) => new THREE.Vector2(r,y)), 64);
    const vertices = face.getAttribute('position');
    for (let i = 0; i < vertices.count; i++) {
        const y = vertices.getY(i);
        const z = vertices.getZ(i);
        const x = vertices.getX(i);
        const front = Math.max(0, -z / .1);
        const socket = Math.exp(-(((Math.abs(x)-.042)/.028)**2 + ((y-.018)/.022)**2));
        vertices.setZ(i, z*1.12 + .014*socket*front - .01*Math.max(0,-y/.126)*front);
    }
    face.computeVertexNormals();
    mesh(group, face, skin, 0, 0, 0);
    const white = new THREE.MeshStandardMaterial({ color: 0xffe6cf });
    const iris = new THREE.MeshStandardMaterial({ color: 0x613720 });
    const lips = new THREE.MeshStandardMaterial({ color: 0x8e4637 });
    const highlight = new THREE.MeshBasicMaterial({ color: 0xfff5e5 });
    const strands = new THREE.MeshStandardMaterial({ color: 0x483126 });
    oval(group, skin, 0, -.009, -.106, .014, .032, .015).rotation.x = .27;
    oval(group, skin, 0, -.029, -.116, .015, .012, .011);
    const smile = new THREE.CatmullRomCurve3([
        new THREE.Vector3(-.031, -.059, -.098), new THREE.Vector3(-.015, -.065, -.1),
        new THREE.Vector3(0, -.066, -.101), new THREE.Vector3(.015, -.065, -.1),
        new THREE.Vector3(.031, -.059, -.098),
    ]);
    mesh(group, new THREE.TubeGeometry(smile, 16, .002, 6), lips, 0, 0, 0);
    oval(group, hair, 0, .09, .012, .118, .078, .128);
    oval(group, hair, 0, .026, .067, .113, .105, .066);
    for (const side of [-1, 1]) {
        oval(group, skin, side*.099, -.014, 0, .014, .032, .016);
        oval(group, lips, side*.108, -.014, -.006, .006, .018, .009);
        const eye = new THREE.Group();
        eye.position.set(side*.042, .014, -.096);
        eye.rotation.y = -side*.36;
        group.add(eye);
        oval(eye, white, 0, 0, 0, .022, .011, .009);
        oval(eye, iris, 0, 0, -.007, .01, .01, .004);
        oval(eye, dark, 0, .001, -.01, .0055, .006, .002);
        oval(eye, highlight, -.003, .004, -.012, .0024, .0024, .001);
        oval(eye, hair, 0, .009, -.003, .023, .002, .006).rotation.z = side*.05;
        oval(group, hair, side*.044, .038, -.1, .026, .005, .006).rotation.z = side*.06;
        oval(group, hair, side*.099, .053, -.039, .017, .055, .029).rotation.x = .28;
        for (let i = 0; i < 5; i++) {
            const lock = oval(group, i % 2 ? strands : hair, side*(.019+i*.019),
                .13-i*.012, -.084+i*.011, .019, .064, .032);
            lock.rotation.set(.43, 0, side*(.42+i*.09));
        }
    }
    return group;
}

function adventurer() {
    const model = new THREE.Group();
    const torso = new THREE.Bone();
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
    const hem = mesh(torso, new THREE.CylinderGeometry(.209, .214, .016, 24), edge, 0, -.136, 0);
    hem.scale.z = .72;
    const belt = mesh(torso, new THREE.CylinderGeometry(0.185, 0.185, 0.069, 24), leather, 0, 0.003, 0);
    belt.scale.z = 0.75;
    block(torso, edge, 0, 0.007, -0.141, 0.085, 0.058, 0.015, 0.006);
    block(torso, leather, 0, .007, -.15, .057, .033, .006, .003);
    block(torso, edge, 0, .007, -.154, .051, .009, .006, .003);
    block(torso, leather, .173, -.035, -.074, .1, .142, .09, .025).rotation.y = -.4;
    oval(torso, edge, .18, -.03, -.119, .014, .014, .008);
    for (const sign of [-1, 1]) {
        block(torso, edge, sign*.022, .31, -.146, .009, .29, .012, .003).rotation.x = .095;
        for (let i = 0; i < 3; i++) {
            block(torso, edge, sign*.042, .25+i*.06, -.145-i*.004, .05, .009, .009, .003).rotation.z = sign*.7;
        }
    }
    const scarf = new THREE.MeshStandardMaterial({ color: 0xa64032, map: linen });
    oval(torso, scarf, 0, 0.479, 0, 0.151, 0.056, 0.137);
    oval(torso, scarf, 0, .455, -.026, .146, .042, .13).rotation.z = -.16;
    oval(torso, scarf, -.018, .488, -.044, .132, .034, .119).rotation.z = .21;
    oval(torso, edge, .095, .465, -.119, .029, .029, .013);
    block(torso, scarf, 0.065, 0.303, 0.143, 0.101, 0.33, 0.035, 0.015).rotation.z = 0.12;
    torso.add(head());
    for (const side of [-1, 1]) {
        torso.add(arm(side));
        model.add(leg(side));
    }
    return model;
}

function bonesOf(model: THREE.Group) {
    const bones: THREE.Bone[] = [];
    model.traverse(part => {
        if (part instanceof THREE.Bone) bones.push(part);
    });
    return bones;
}

function bindPart(part: THREE.Mesh, bones: THREE.Bone[]) {
    const geometry = part.geometry.index ? part.geometry.toNonIndexed() : part.geometry.clone();
    geometry.applyMatrix4(part.matrixWorld);
    let bone = part.parent!;
    while (!(bone instanceof THREE.Bone)) bone = bone.parent!;
    const joint = bone.name === 'elbow' || bone.name === 'knee' ? bone
        : bone.children.find(child => child.name === 'elbow' || child.name === 'knee');
    const upper = joint ? bones.indexOf(joint.parent as THREE.Bone) : bones.indexOf(bone);
    const lower = joint ? bones.indexOf(joint as THREE.Bone) : upper;
    const positions = geometry.getAttribute('position');
    const indices = new Uint16Array(positions.count * 4);
    const weights = new Float32Array(positions.count * 4);
    // Both halves of a limb share the same blend across the joint in the rest pose.
    const jointY = joint?.matrixWorld.elements[13] ?? 0;
    for (let i = 0; i < positions.count; i++) {
        const weight = joint ? THREE.MathUtils.smoothstep(jointY - positions.getY(i), -0.06, 0.06) : 0;
        indices[4 * i] = upper;
        indices[4 * i + 1] = lower;
        weights[4 * i] = 1 - weight;
        weights[4 * i + 1] = weight;
    }
    geometry.setAttribute('skinIndex', new THREE.BufferAttribute(indices, 4));
    geometry.setAttribute('skinWeight', new THREE.BufferAttribute(weights, 4));
    return geometry;
}

function buildAdventurer() {
    const rig = adventurer();
    rig.updateMatrixWorld(true);
    const bones = bonesOf(rig);
    const parts: THREE.Mesh[] = [];
    rig.traverse(part => {
        if (part instanceof THREE.Mesh) parts.push(part);
    });
    // Keep the shoulder caps and upper sleeves with the body hidden at eye level.
    const sections = new Map<string, Map<THREE.Material, THREE.BufferGeometry[]>>();
    for (const part of parts) {
        if (Array.isArray(part.material)) throw new Error('Expected a single material per character part');
        let section = part.name === 'armor' ? 'armor' : 'body';
        for (let parent = part.parent; parent; parent = parent.parent) {
            if (parent.name === 'elbow') section = 'arms';
        }
        const materials = sections.get(section) ?? new Map<THREE.Material, THREE.BufferGeometry[]>();
        sections.set(section, materials);
        const pieces = materials.get(part.material) ?? [];
        pieces.push(bindPart(part, bones));
        materials.set(part.material, pieces);
        part.removeFromParent();
    }
    const surfaces = Array.from(sections, ([name, materials]) => {
        const geometry = mergeGeometries(Array.from(materials.values(), pieces => mergeGeometries(pieces)), true);
        return { name, geometry, materials: Array.from(materials.keys()) };
    });
    for (const side of [-1, 1]) {
        const hand = rig.getObjectByName('arm' + side)!.getObjectByName('hand') as THREE.Bone;
        equipment(hand, side);
    }
    return { rig, surfaces };
}

const adventurerModel = buildAdventurer();

export function createAdventurer() {
    const model = adventurerModel.rig.clone();
    model.updateMatrixWorld(true);
    const skeleton = new THREE.Skeleton(bonesOf(model));
    for (const surface of adventurerModel.surfaces) {
        const mesh = new THREE.SkinnedMesh(surface.geometry, surface.materials);
        mesh.name = surface.name;
        // The arm and blade can move outside the bind-pose bounds.
        mesh.frustumCulled = false;
        mesh.bind(skeleton, model.matrixWorld);
        model.add(mesh);
    }
    return { model, skeleton };
}

export const dummyModel = practice(false);
export const bullseyeModel = practice(true);
export const slimeModel = slime();

function cockroach() {
    const model = new THREE.Group();
    const shell = new THREE.MeshStandardMaterial({ color: 0x9b4422, roughness: .34 });
    const eye = new THREE.MeshStandardMaterial({ color: 0xffb03a, emissive: 0x9c4109 });
    oval(model, dark, 0, .17, .03, .207, .115, .33);
    oval(model, hair, 0, .18, -.26, .132, .108, .125);
    for (const side of [-1, 1]) {
        oval(model, shell, side * .086, .236, .068, .105, .083, .293);
        oval(model, eye, side * .096, .214, -.334, .035, .036, .035);
        const antenna = new THREE.CatmullRomCurve3([
            new THREE.Vector3(side * .06, .23, -.33),
            new THREE.Vector3(side * .13, .36, -.43),
            new THREE.Vector3(side * .31, .38, -.57),
        ]);
        mesh(model, new THREE.TubeGeometry(antenna, 12, .009, 5), dark, 0, 0, 0);
        for (const i of [-1, 0, 1]) {
            const leg = new THREE.Group();
            leg.name = 'leg' + side + i;
            leg.position.set(side * .15, .16, i * .15);
            model.add(leg);
            const curve = new THREE.CatmullRomCurve3([
                new THREE.Vector3(), new THREE.Vector3(side * .145, .074, i * .09),
                new THREE.Vector3(side * .24, -.15, i * .16),
            ]);
            mesh(leg, new THREE.TubeGeometry(curve, 8, .019, 6), hair, 0, 0, 0);
        }
    }
    return model;
}
export const cockroachModel = cockroach();
