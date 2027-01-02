import * as THREE from 'three/webgpu';
import { RoundedBoxGeometry } from 'three/addons/geometries/RoundedBoxGeometry.js';
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js';

const sphere = new THREE.SphereGeometry(1, 24, 16);
const goblinSkin = new THREE.MeshStandardMaterial({ color: 0x7d994d, roughness: .8 });
const goblinLeather = new THREE.MeshStandardMaterial({ color: 0x69402c, roughness: .88 });
const goblinScale = 1.2 / 1.77;
const fabric = document.createElement('canvas');
fabric.width = fabric.height = 128;
const weave = fabric.getContext('2d')!;
weave.fillStyle = '#d6d3cc';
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
const cloth = new THREE.MeshStandardMaterial({ color: 0x3f5061, map: linen, roughness: .94 });
const edge = new THREE.MeshStandardMaterial({ color: 0xb48b51, metalness: .52, roughness: .46 });
const leather = new THREE.MeshStandardMaterial({ color: 0x553321, roughness: .71 });
const wornLeather = new THREE.MeshStandardMaterial({ color: 0x805436, roughness: .65 });
const linenTrim = new THREE.MeshStandardMaterial({ color: 0xc8b69b, map: linen });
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

const metal = new THREE.MeshStandardMaterial({ color: 0x919598, metalness: .56, roughness: .43 });
const steel = new THREE.MeshStandardMaterial({ color: 0xbac2c5, metalness: .48, roughness: .32, vertexColors: true });
const iron = new THREE.MeshStandardMaterial({ color: 0x686663, metalness: .48, roughness: .54 });
const crystal = new THREE.MeshStandardMaterial({ color: 0x5da7d2, emissive: 0x134758 });
const straw = new THREE.MeshStandardMaterial({ color: 0xd7ae5e });

function blade(length: number, halfWidth: number, sword: boolean) {
    // Each station describes a cross section from the cutting edge to the central ridge.
    const stations = [[0, 1], [.08, .98], [.58, .77], [.82, .56], [.96, .19], [1, 0]];
    const positions: number[] = [];
    const colors: number[] = [];
    for (const face of [-1, 1]) {
        for (const side of [-1, 1]) {
            const sections = stations.map(([along, width]) => {
                const thickness = .0045 * (1 - along * .66) * face;
                const groove = sword && along > 0 && along < .82;
                return [
                    [side * halfWidth * width, along * length, 0],
                    [side * halfWidth * width * .73, along * length, thickness * .78],
                    [side * halfWidth * width * .24, along * length, thickness],
                    [0, along * length, thickness * (groove ? .54 : 1.12)],
                ];
            });
            const order = face * side > 0 ? [0, 2, 1, 0, 3, 2] : [0, 1, 2, 0, 2, 3];
            for (let i = 1; i < sections.length; i++) {
                const lower = sections[i - 1], upper = sections[i];
                for (let j = 0; j < 3; j++) {
                    const corners = [lower[j], lower[j + 1], upper[j + 1], upper[j]];
                    const shade = j === 0 ? 1 : j === 2 && sword && i < 4 ? .58 : .82;
                    for (const index of order) {
                        positions.push(...corners[index]);
                        colors.push(shade, shade, shade);
                    }
                }
            }
        }
    }
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
    geometry.setAttribute('color', new THREE.Float32BufferAttribute(colors, 3));
    geometry.computeVertexNormals();
    return geometry;
}

function meleeWeapon(name: 'dagger' | 'sword' | 'mace') {
    const weapon = new THREE.Group();
    weapon.name = name;
    const sword = name === 'sword';
    const guard = sword ? .0625 : .0525;
    weapon.userData.guard = guard;
    const base = name === 'dagger' ? -.0525 : -.18;
    const grip = guard - base;
    const handle = mesh(weapon, new THREE.CylinderGeometry(.015, .014, grip, 12), leather, 0, base + grip / 2, 0);
    handle.scale.z = .85;
    const wraps = Math.round(grip / .012);
    for (let i = 0; i < wraps; i++) {
        const wrap = mesh(weapon, new THREE.TorusGeometry(.0145, .0014, 5, 16), wornLeather,
            0, base + grip * (i + .5) / wraps, 0);
        wrap.rotation.x = Math.PI / 2;
        wrap.rotation.z = .12;
        wrap.scale.y = .87;
    }
    const striking = new THREE.Group();
    striking.name = 'striking';
    weapon.add(striking);
    if (name === 'mace') {
        mesh(striking, new THREE.CylinderGeometry(.015, .012, .46, 10), iron, 0, .23, 0);
        for (const y of [.006, .404, .512]) {
            mesh(striking, new THREE.CylinderGeometry(.023, .023, .012, 12), metal, 0, y, 0);
        }
        for (let i = 0; i < 6; i++) {
            const flange = block(striking, metal, 0, .458, 0, .012, .098, .069, .005);
            flange.rotation.y = i * Math.PI / 6;
        }
        block(weapon, iron, 0, base - .008, 0, .034, .018, .034, .006);
    } else {
        const width = sword ? .19 : .082;
        block(weapon, iron, 0, guard, 0, width, .014, .021, .005);
        for (const sign of [-1, 1]) {
            const tip = block(weapon, metal, sign * width * .47, guard - .003, 0, .016, .018, .022, .005);
            tip.rotation.z = -sign * .26;
        }
        const pommel = mesh(weapon, new THREE.CylinderGeometry(.023, .023, .016, 20), iron, 0, base - .018, 0);
        pommel.rotation.x = Math.PI / 2;
        oval(weapon, metal, 0, base - .018, 0, .016, .016, .011);
        mesh(striking, blade(sword ? .72 : .275, sword ? .024 : .016, sword), steel, 0, 0, 0);
    }
    const bounds = new THREE.Box3().setFromObject(striking, true);
    striking.userData = {
        size: bounds.getSize(new THREE.Vector3()).toArray(),
        center: bounds.getCenter(new THREE.Vector3()).toArray(),
    };
    return weapon;
}

export const bowLengths = { bow: .66, longbow: .86 };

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

function mergeHand(group: THREE.Group, skin: THREE.Material) {
    // Both hand poses are rigid at the wrist. Each can be drawn in one call.
    const pieces = group.children.map(part => {
        part.updateMatrix();
        return (part as THREE.Mesh).geometry.clone().applyMatrix4(part.matrix);
    });
    group.clear();
    group.add(new THREE.Mesh(mergeGeometries(pieces), skin));
}

function equipment(hand: THREE.Bone, side: number, skin: THREE.Material, goblin: boolean) {
    const fingers = new THREE.Group();
    fingers.name = 'fingers';
    // Measure the striking surface in grip space before parenting it to the rig.
    fist(fingers, side, skin);
    hand.add(fingers);
    const relaxed = new THREE.Group();
    relaxed.name = 'relaxed';
    relaxed.visible = false;
    hand.add(relaxed);
    oval(relaxed, skin, 0, 0, -.019, .025, .044, .044);
    for (let i = 0; i < 4; i++) {
        const finger = oval(relaxed, skin, -side * .005, .031 - i * .02, -.071, .009, .009, .035 - Math.abs(i - 1) * .004);
        finger.rotation.y = side * .22;
    }
    oval(relaxed, skin, -side * .021, .034, -.038, .012, .012, .031).rotation.x = .33;
    mergeHand(fingers, skin);
    mergeHand(relaxed, skin);
    if (goblin) {
        for (const pose of [fingers, relaxed]) {
            const mesh = pose.children[0] as THREE.Mesh;
            mesh.geometry.scale(goblinScale, goblinScale, goblinScale);
        }
        if (side === 1) hand.add(meleeWeapon('mace'));
        return;
    }
    if (side === 1) {
        for (const name of ['dagger', 'sword', 'mace'] as const) hand.add(meleeWeapon(name));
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
    for (const name of ['bow', 'longbow'] as const) {
        const bow = new THREE.Group();
        bow.name = name;
        hand.add(bow);
        const length = bowLengths[name];
        const stave = new THREE.MeshStandardMaterial({ color: 0x97633b, roughness: .68 });
        mesh(bow, new THREE.CylinderGeometry(.019, .019, .135, 14), leather, 0, 0, 0);
        for (const sign of [-1, 1]) {
            const limb = new THREE.CylinderGeometry(.009, .017, length, 12, 24);
            const vertices = limb.getAttribute('position');
            for (let i = 0; i < vertices.count; i++) {
                const t = vertices.getY(i) / length + .5;
                vertices.setZ(i, vertices.getZ(i) + .24 * t * t);
            }
            limb.computeVertexNormals();
            const wood = mesh(bow, limb, stave, 0, sign * length / 2, 0);
            if (sign < 0) wood.rotation.z = Math.PI;
            const nock = mesh(bow, new THREE.CylinderGeometry(.01, .012, .035, 12),
                dark, 0, sign * length, .24);
            nock.rotation.x = sign * .45;
            const string = mesh(bow, new THREE.CylinderGeometry(.0015, .0015, 1, 5), linenTrim, 0, 0, 0);
            string.name = 'string' + sign;
        }
        const arrow = new THREE.Group();
        arrow.name = 'arrow';
        bow.add(arrow);
        mesh(arrow, new THREE.CylinderGeometry(.005, .005, .76, 8), straw, 0, 0, 0).rotation.x = Math.PI / 2;
        mesh(arrow, new THREE.ConeGeometry(.013, .045, 4), iron, 0, 0, -.4).rotation.x = -Math.PI / 2;
        for (let i = 0; i < 3; i++) {
            const feather = block(arrow, linenTrim, 0, .009, .324, .002, .012, .078, .001);
            feather.rotation.z = i * Math.PI * 2 / 3;
            feather.position.applyAxisAngle(new THREE.Vector3(0, 0, 1), feather.rotation.z);
        }
    }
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

function fist(fingers: THREE.Group, side: number, skin: THREE.Material) {
    oval(fingers, skin, side * .012, 0, .018, .041, .052, .043);
    for (let i = 0; i < 4; i++) {
        const y = .034 - i * .023;
        const knuckle = oval(fingers, skin, side * .012, y, -.015, .034, .013, .023);
        knuckle.rotation.z = side * .09;
        const finger = oval(fingers, skin, -side * .018, y, -.009, .014, .012, .032);
        finger.rotation.y = -side * .38;
    }
    const thumb = oval(fingers, skin, -side * .027, .012, .019, .016, .034, .018);
    thumb.rotation.x = -.52;
    thumb.rotation.z = -side * .38;
    const bounds = new THREE.Box3().setFromObject(fingers, true);
    fingers.userData = {
        size: bounds.getSize(new THREE.Vector3()).toArray(),
        center: bounds.getCenter(new THREE.Vector3()).toArray(),
    };
}

function sleeve(parent: THREE.Bone, length: number, material: THREE.Material) {
    const sleeve = new THREE.CylinderGeometry(.066, .044, length, 24, 20);
    const points = sleeve.getAttribute('position');
    for (let i = 0; i < points.count; i++) {
        const x = points.getX(i), y = points.getY(i), z = points.getZ(i);
        const t = y / length + .5;
        const fold = 1 + .065 * Math.sin(t * 22 + Math.atan2(x, z) * 2) * Math.sin(Math.PI * t);
        points.setXYZ(i, x * fold, y, z * fold);
    }
    sleeve.computeVertexNormals();
    const fabric = mesh(parent, sleeve, material, 0, -length / 2, 0);
    fabric.scale.z = 1.08;
    mesh(parent, new THREE.CylinderGeometry(.046, .044, .017, 24), linenTrim, 0, -length + .002, 0);
    const cuff = mesh(parent, new THREE.CylinderGeometry(.061, .05, .095, 24), leather, 0, -length + .058, 0);
    cuff.scale.z = 1.09;
    for (const offset of [.023, .087]) {
        const radius = offset < .05 ? .054 : .061;
        const strap = mesh(parent, new THREE.CylinderGeometry(radius, radius, .012, 24),
            wornLeather, 0, -length + offset, 0);
        strap.scale.z = 1.09;
        oval(parent, edge, 0, -length + offset, radius * 1.09, .006, .006, .003);
    }
}

const armLength = .34;

function arm(side: number, material: THREE.Material) {
    const shoulder = new THREE.Bone();
    shoulder.name = 'arm' + side;
    shoulder.position.set(side * .2, .44, 0);
    oval(shoulder, material, 0, -.014, 0, .069, .056, .079);
    mesh(shoulder, new THREE.CylinderGeometry(.07, .058, armLength, 20, 8), material, 0, -armLength / 2, 0);
    const elbow = new THREE.Bone();
    elbow.name = 'elbow';
    elbow.position.y = -armLength;
    shoulder.add(elbow);
    oval(elbow, material, 0, 0, 0, 0.059, 0.06, 0.061);
    sleeve(elbow, armLength, material);
    const hand = new THREE.Bone();
    hand.name = 'hand';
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
    mesh(knee, new THREE.CylinderGeometry(.071, .048, .35, 20, 8), leather, 0, -.175, 0);
    mesh(knee, new THREE.CylinderGeometry(.079, .074, .054, 20), wornLeather, 0, -.055, 0);
    for (const y of [-.26, -.31]) {
        mesh(knee, new THREE.CylinderGeometry(.061, .059, .019, 20), wornLeather, 0, y, 0);
        block(knee, edge, side * .038, y, -.044, .025, .02, .009, .003).rotation.y = -side * .68;
    }
    oval(knee, leather, 0, -.38, -.056, .067, .055, .125);
    block(knee, dark, 0, -.444, -.053, .137, .032, .257, .014);
    return hip;
}

type Appearance = 'guide' | 'smith' | 'scout' | 'sellsword' | 'traveler' | 'ranger';
const palettes = {
    guide: [0x38594c, 0x254338, 0x847361, 0xb98a65],
    smith: [0xc1ac8b, 0x74513c, 0x432d24, 0xa16d51],
    scout: [0x46586d, 0x994735, 0x302620, 0xcd9973],
    sellsword: [0x77423c, 0x513932, 0x5d3925, 0xd79c7a],
    traveler: [0x896538, 0x432d45, 0x221b19, 0x805038],
    ranger: [0x405a4f, 0x726040, 0xa47444, 0xe7b48e],
};

function head(style: Appearance) {
    const [, , hairColor, complexion] = palettes[style];
    const hair = new THREE.MeshStandardMaterial({ color: hairColor, roughness: .82 });
    const skin = new THREE.MeshStandardMaterial({ color: complexion, roughness: .7 });
    const beard = style === 'smith' || style === 'sellsword';
    const group = new THREE.Bone();
    group.name = 'head';
    group.position.y = .693;
    mesh(group, new THREE.CylinderGeometry(.055, .066, .16, 24), skin, 0, -.12, 0);
    const profile = [
        [0, -.119], [.034, -.115], [.054, -.099], [.069, -.075], [.076, -.053],
        [.08, -.026], [.082, .004], [.084, .032], [.085, .067], [.077, .105],
        [.048, .129], [0, .138],
    ];
    const face = new THREE.LatheGeometry(profile.map(([r, y]) => new THREE.Vector2(r, y)), 64);
    const vertices = face.getAttribute('position');
    const colors: number[] = [];
    const base = new THREE.Color(complexion);
    const flush = new THREE.Color(0xb46752);
    const stubble = new THREE.Color(hairColor);
    for (let i = 0; i < vertices.count; i++) {
        const x = Math.abs(vertices.getX(i)), y = vertices.getY(i), z = vertices.getZ(i);
        const front = Math.max(0, -z / .085);
        const socket = Math.exp(-(((x - .032) / .025) ** 2 + ((y - .012) / .019) ** 2));
        const cheek = Math.exp(-(((x - .045) / .031) ** 2 + ((y + .017) / .035) ** 2));
        const jaw = Math.max(0, Math.min(1, (-y - .038 + x * .38) / .04));
        const chin = Math.max(0, -y / .119);
        vertices.setZ(i, z * 1.24 + (.015 * socket - .011 * cheek - .024 * chin) * front);
        const tone = base.clone().lerp(flush, .45 * cheek * front).lerp(stubble, jaw * (beard ? .85 : .16));
        tone.multiplyScalar(1 - .3 * socket * front);
        colors.push(tone.r, tone.g, tone.b);
    }
    face.setAttribute('color', new THREE.Float32BufferAttribute(colors, 3));
    face.computeVertexNormals();
    const features = mesh(group, face, new THREE.MeshStandardMaterial({ vertexColors: true, roughness: .71 }), 0, 0, 0);
    features.scale.x = beard ? 1.09 : style === 'guide' ? .94 : 1;

    const white = new THREE.MeshStandardMaterial({ color: 0xe0cdbc });
    const iris = new THREE.MeshStandardMaterial({ color: style === 'guide' || style === 'ranger' ? 0x4c746d : 0x4b3825 });
    const lips = new THREE.MeshStandardMaterial({ color: 0x915043 });
    const highlight = new THREE.MeshBasicMaterial({ color: 0xfff5e5 });
    const bridge = oval(group, skin, 0, -.007, -.104, .01, .034, .012);
    bridge.rotation.x = .33;
    oval(group, skin, 0, -.03, -.117, .012, .011, .013);
    oval(group, lips, 0, -.064, -.103, .021, .004, .004);
    const mouth = new THREE.CatmullRomCurve3([
        new THREE.Vector3(-.024, -.058, -.098), new THREE.Vector3(-.008, -.061, -.105),
        new THREE.Vector3(0, -.062, -.106), new THREE.Vector3(.008, -.061, -.105),
        new THREE.Vector3(.024, -.058, -.098),
    ]);
    mesh(group, new THREE.TubeGeometry(mouth, 16, .0014, 6), dark, 0, 0, 0);
    for (const side of [-1, 1]) {
        oval(group, skin, side * .01, -.032, -.111, .007, .007, .009);
        oval(group, lips, side * .008, -.037, -.116, .0035, .0018, .004);
        oval(group, skin, side * .08, -.014, .001, .011, .026, .014).rotation.x = .2;
        oval(group, lips, side * .087, -.014, -.003, .005, .015, .008);
        const eye = new THREE.Bone();
        eye.name = 'eye' + side;
        eye.position.set(side * .032, .011, -.088);
        eye.rotation.y = -side * .39;
        group.add(eye);
        oval(eye, white, 0, 0, 0, .015, .006, .008);
        oval(eye, iris, 0, 0, -.006, .006, .006, .003);
        oval(eye, dark, 0, 0, -.008, .003, .0035, .0015);
        oval(eye, highlight, -.002, .002, -.009, .0012, .0012, .0006);
        oval(eye, hair, 0, .005, -.003, .016, .0014, .005).rotation.z = side * .06;
        oval(group, hair, side * .031, .031, -.098, .017, beard ? .0055 : .0035, .005).rotation.z = side * (beard ? .24 : .12);
        oval(group, hair, side * .051, .031, -.088, .011, .0025, .004).rotation.z = -side * .22;
        if (beard) {
            oval(group, hair, side * .058, -.064, -.048, .026, .059, .046).rotation.x = -.35;
            oval(group, hair, side * .022, -.047, -.105, .027, .009, .012).rotation.z = -side * .27;
        }
    }

    // A continuous hairline runs from the temples down to the nape.
    const cap = new THREE.SphereGeometry(1, 96, 32, 0, Math.PI * 2, 0, Math.PI / 2);
    const locks = cap.getAttribute('position');
    const hairColors: number[] = [];
    for (let i = 0; i < locks.count; i++) {
        const x = locks.getX(i), y = locks.getY(i), z = locks.getZ(i);
        const angle = Math.atan2(x, -z);
        const sweep = angle * 31 + y * 12;
        const ridge = Math.sin(sweep) * .0015 + Math.sin(sweep * 3) * .0007;
        const hairline = .012 + .06 * Math.cos(angle) - .008 * Math.cos(angle * 3) + .003 * Math.sin(sweep);
        const length = Math.acos((hairline - .02) / .139);
        const tilt = Math.acos(y) * length / (Math.PI / 2);
        const radius = Math.sin(tilt);
        locks.setXYZ(i, (.105 + ridge) * radius * Math.sin(angle), .02 + (.139 + ridge) * Math.cos(tilt),
            -(.132 + ridge) * radius * Math.cos(angle));
        const shade = .8 + .17 * Math.cos(sweep) + .09 * Math.sin(sweep * 5);
        hairColors.push(shade, shade, shade);
    }
    cap.setAttribute('color', new THREE.Float32BufferAttribute(hairColors, 3));
    cap.computeVertexNormals();
    mesh(group, cap, new THREE.MeshStandardMaterial({ color: hairColor, vertexColors: true, roughness: .82 }),
        0, 0, 0);
    if (beard) {
        const length = style === 'smith' ? .084 : .048;
        oval(group, hair, 0, -.106, -.067, .071, length, .057);
        for (const side of [-1, 1]) {
            oval(group, hair, side * .03, -.108, -.09, .029, length * .92, .033).rotation.z = side * .22;
        }
    } else if (style === 'ranger' || style === 'traveler') {
        oval(group, hair, 0, .068, .119, .061, .07, .065);
        for (let i = 0; i < 6; i++) {
            oval(group, hair, (i % 2 ? 1 : -1) * .012, .016 - i * .034, .141, .029, .042, .033);
        }
        oval(group, edge, 0, -.174, .141, .03, .009, .032);
    } else if (style === 'scout') {
        for (let i = 0; i < 5; i++) {
            oval(group, hair, -.043 + i * .021, .096, -.084, .024, .061, .029).rotation.z = -.45;
        }
    }
    return group;
}

function goblinHead() {
    const group = new THREE.Bone();
    group.name = 'head';
    group.position.y = .66;
    const innerEar = new THREE.MeshStandardMaterial({ color: 0x9a6d4b, roughness: .87 });
    const brow = new THREE.MeshStandardMaterial({ color: 0x38402b });
    const amber = new THREE.MeshStandardMaterial({ color: 0xffc549, emissive: 0x8c4009 });
    mesh(group, new THREE.CylinderGeometry(.062, .069, .14, 16), goblinSkin, 0, -.12, 0);
    oval(group, goblinSkin, 0, .026, 0, .109, .134, .117);
    oval(group, goblinSkin, 0, -.066, -.028, .092, .074, .089);
    const nose = oval(group, goblinSkin, 0, -.017, -.123, .024, .044, .036);
    nose.rotation.x = .55;
    oval(group, dark, 0, -.072, -.112, .059, .012, .012);
    for (const side of [-1, 1]) {
        const ear = new THREE.Group();
        ear.position.set(side * .087, .016, .009);
        ear.rotation.z = -side * 1.13;
        group.add(ear);
        const shape = [[.025, -.027], [.041, .004], [.035, .064], [.019, .113], [0, .17]];
        const outer = mesh(ear, new THREE.LatheGeometry(shape.map(([r, y]) => new THREE.Vector2(r, y)), 16),
            goblinSkin, 0, 0, 0);
        outer.scale.z = .5;
        oval(ear, innerEar, 0, .04, -.015, .028, .058, .009);
        const eye = new THREE.Bone();
        eye.name = 'eye' + side;
        eye.position.set(side * .048, .022, -.102);
        eye.rotation.y = -side * .38;
        group.add(eye);
        oval(eye, dark, 0, 0, 0, .034, .021, .009);
        oval(eye, amber, 0, 0, -.006, .025, .014, .008);
        oval(eye, dark, 0, 0, -.013, .006, .014, .003);
        oval(group, brow, side * .045, .046, -.106, .045, .011, .013).rotation.z = side * .34;
        oval(group, goblinSkin, side * .068, -.029, -.079, .032, .027, .031);
        mesh(group, new THREE.ConeGeometry(.009, .032, 8), linenTrim, side * .04, -.067, -.12).rotation.z = -side * .19;
    }
    mesh(group, new THREE.TorusGeometry(.019, .003, 6, 16), edge, -.136, .008, -.003);
    return group;
}

function humanoid(style: Appearance | 'goblin') {
    const goblin = style === 'goblin';
    const smith = style === 'smith';
    const guide = style === 'guide';
    const [tunicColor, scarfColor] = palettes[style === 'goblin' ? 'scout' : style];
    const cloth = new THREE.MeshStandardMaterial({ color: tunicColor, map: linen, roughness: .94 });
    const model = new THREE.Group();
    const torso = new THREE.Bone();
    torso.name = 'torso';
    torso.position.y = 0.92;
    model.add(torso);
    const profile = [
        [0.171, 0], [0.17, 0.1], [0.19, 0.24], [0.218, 0.36],
        [0.221, 0.41], [0.205, 0.45], [0.154, 0.48], [0.075, 0.5],
    ];
    const armor = mesh(torso, new THREE.LatheGeometry([
        new THREE.Vector2(.18, .07), new THREE.Vector2(.19, .18), new THREE.Vector2(.225, .33),
        new THREE.Vector2(.226, .42), new THREE.Vector2(.15, .47),
    ], 32), metal, 0, 0, 0);
    armor.scale.z = .76;
    armor.name = 'armor';
    const panels = new THREE.LatheGeometry(profile.map(([r, y]) => new THREE.Vector2(r, y)), 48);
    const points = panels.getAttribute('position');
    for (let i = 0; i < points.count; i++) {
        const angle = Math.atan2(points.getX(i), points.getZ(i));
        const waist = Math.max(0, 1 - points.getY(i) / .35);
        const fold = 1 + .045 * waist * Math.sin(9 * angle + 2 * waist);
        points.setX(i, points.getX(i) * fold);
        points.setZ(i, points.getZ(i) * fold);
    }
    panels.computeVertexNormals();
    const tunic = mesh(torso, panels, goblin ? goblinLeather : cloth, 0, 0, 0);
    tunic.scale.z = 0.68;
    const skirt = mesh(torso, new THREE.CylinderGeometry(.176, .225, .245, 32), goblin ? goblinLeather : cloth, 0, -.12, 0);
    skirt.scale.z = 0.72;
    const hem = mesh(torso, new THREE.CylinderGeometry(.223, .227, .012, 32), linenTrim, 0, -.235, 0);
    hem.scale.z = .72;
    const belt = mesh(torso, new THREE.CylinderGeometry(0.185, 0.185, 0.069, 24), leather, 0, 0.003, 0);
    belt.scale.z = 0.75;
    block(torso, wornLeather, .059, -.089, -.149, .04, .219, .013, .006).rotation.x = .12;
    const buckle = mesh(torso, new THREE.TorusGeometry(.031, .005, 8, 32), edge, 0, .006, -.148);
    buckle.scale.y = .77;
    block(torso, edge, 0, .007, -.154, .066, .006, .006, .003);
    block(torso, leather, .169, -.047, -.074, .105, .142, .084, .023).rotation.y = -.4;
    block(torso, wornLeather, .163, -.018, -.11, .11, .079, .024, .012).rotation.y = -.4;
    oval(torso, edge, .161, -.035, -.126, .011, .011, .006);
    for (const sign of [-1, 1]) {
        block(torso, linenTrim, sign * .019, .318, -.146, .009, .235, .012, .003).rotation.x = .095;
        for (let i = 0; i < 4; i++) {
            const lace = block(torso, wornLeather, 0, .232 + i * .052, -.153, .045, .007, .007, .003);
            lace.rotation.z = sign * .65;
        }
    }
    const scarf = new THREE.MeshStandardMaterial({ color: scarfColor, map: linen, roughness: .92 });
    const collar = mesh(torso, new THREE.CylinderGeometry(.151, .226, .083, 32), scarf, 0, .446, 0);
    collar.scale.z = .79;
    oval(torso, scarf, 0, 0.479, 0, 0.151, 0.056, 0.137);
    oval(torso, scarf, 0, .455, -.026, .146, .042, .13).rotation.z = -.16;
    oval(torso, scarf, -.018, .488, -.044, .132, .034, .119).rotation.z = .21;
    oval(torso, edge, .095, .465, -.119, .029, .029, .013);
    block(torso, scarf, .065, .303, .149, .101, .33, .025, .012).rotation.z = .12;
    for (const y of [.154, .169]) {
        block(torso, edge, .083, y, .15, .101, .005, .026, .002).rotation.z = .12;
    }
    const face = style === 'goblin' ? goblinHead() : head(style);
    torso.add(face);
    if (guide) {
        // A folded wool hood frames the face, with a small brass pin at the throat.
        const wool = scarf.clone();
        wool.side = THREE.DoubleSide;
        const hood = new THREE.SphereGeometry(1, 44, 26, 0, Math.PI * 2, .79, Math.PI - .79);
        const hoodPoints = hood.getAttribute('position');
        const rim: THREE.Vector3[] = [];
        for (let i = 0; i < hoodPoints.count; i++) {
            const x = hoodPoints.getX(i), y = hoodPoints.getY(i), z = hoodPoints.getZ(i);
            const fold = .004 * Math.cos(13 * x + 3 * z);
            const point = new THREE.Vector3(x * (.158 + fold), z * .213 - .029,
                -y * .204 + .016 + .042 * Math.max(0, -z));
            hoodPoints.setXYZ(i, point.x, point.y, point.z);
            if (i < 44) rim.push(point);
        }
        hood.computeVertexNormals();
        mesh(face, hood, wool, 0, 0, 0);
        mesh(face, new THREE.TubeGeometry(new THREE.CatmullRomCurve3(rim, true), 56, .007, 6, true),
            cloth, 0, 0, 0);
        const mantle = new THREE.LatheGeometry([
            new THREE.Vector2(.281, .323), new THREE.Vector2(.251, .419),
            new THREE.Vector2(.164, .5), new THREE.Vector2(.088, .515),
        ], 40);
        mesh(torso, mantle, scarf, 0, 0, 0).scale.z = .78;
        oval(torso, edge, 0, .411, -.194, .032, .032, .009);
        oval(torso, crystal, 0, .411, -.202, .019, .019, .007);
        // Rolled charts travel on a sling over the shoulder.
        const caseStrap = block(torso, wornLeather, 0, .22, -.167, .043, .495, .018, .006);
        caseStrap.rotation.z = .66;
        caseStrap.rotation.x = .055;
        const chart = new THREE.Group();
        chart.position.set(-.178, -.036, -.115);
        chart.rotation.z = -.32;
        torso.add(chart);
        mesh(chart, new THREE.CylinderGeometry(.036, .036, .304, 20), parchment, 0, 0, 0);
        for (const y of [-.106, .106]) {
            mesh(chart, new THREE.CylinderGeometry(.04, .04, .036, 20), wornLeather, 0, y, 0);
        }
    } else if (style === 'traveler' || style === 'ranger') {
        const cape = new THREE.LatheGeometry([
            new THREE.Vector2(.27, -.33), new THREE.Vector2(.219, .03),
            new THREE.Vector2(.242, .38), new THREE.Vector2(.128, .49),
        ], 24, -1.32, 2.64);
        mesh(torso, cape, scarf, 0, 0, .022).scale.z = .84;
        block(torso, wornLeather, -.157, -.025, -.101, .097, .097, .082, .017).rotation.y = .53;
    } else if (style === 'sellsword') {
        for (const side of [-1, 1]) {
            const pad = oval(torso, wornLeather, side * .222, .413, 0, .081, .092, .106);
            pad.rotation.z = -side * .34;
            oval(torso, edge, side * .242, .412, -.102, .013, .013, .006);
        }
    }
    for (const side of [-1, 1]) {
        torso.add(arm(side, goblin ? goblinSkin : cloth));
        model.add(leg(side));
    }
    if (goblin) {
        const patch = new THREE.Group();
        patch.position.set(-.064, .132, -.126);
        patch.rotation.z = -.16;
        torso.add(patch);
        block(patch, wornLeather, 0, 0, 0, .099, .103, .014, .005);
        for (const y of [-.04, .04]) {
            for (const x of [-.031, 0, .031]) {
                block(patch, linenTrim, x, y, -.008, .005, .019, .004, .002).rotation.z = .38;
            }
        }
    }
    if (smith) {
        const band = mesh(face, new THREE.CylinderGeometry(.11, .112, .029, 32), wornLeather, 0, .073, 0);
        band.scale.z = 1.22;
        const apron = new THREE.LatheGeometry([
            new THREE.Vector2(.217, -.32), new THREE.Vector2(.205, -.12), new THREE.Vector2(.183, .04),
            new THREE.Vector2(.205, .29), new THREE.Vector2(.218, .38),
        ], 24, Math.PI * .65, Math.PI * .7);
        mesh(torso, apron, leather, 0, 0, 0).scale.z = .8;
        block(torso, wornLeather, -.047, .107, -.154, .19, .145, .024, .012);
        block(torso, leather, -.047, .155, -.169, .195, .039, .015, .006);
        for (const x of [-.119, .025]) oval(torso, metal, x, .148, -.179, .009, .009, .004);
        for (const x of [-.062, -.029, .01, .077]) {
            oval(torso, iron, x, .255 + x * .25, -.171, .012, .009, .004);
        }
        for (const side of [-1, 1]) {
            const strap = block(torso, wornLeather, side * .11, .428, -.132, .039, .135, .016, .006);
            strap.rotation.x = .55;
            oval(torso, edge, side * .105, .365, -.153, .011, .011, .006);
        }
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

function bindPart(part: THREE.Mesh, bones: THREE.Bone[], scale: number) {
    const geometry = part.geometry.index ? part.geometry.toNonIndexed() : part.geometry.clone();
    geometry.applyMatrix4(part.matrixWorld);
    let bone = part.parent!;
    while (!(bone instanceof THREE.Bone)) bone = bone.parent!;
    const joint = bone.name === 'elbow' || bone.name === 'knee' ? bone
        : bone.children.find(child => child.name === 'elbow' || child.name === 'knee');
    const upper = joint ? bones.indexOf(joint.parent as THREE.Bone) : bones.indexOf(bone);
    const lower = joint ? bones.indexOf(joint as THREE.Bone) : upper;
    const positions = geometry.getAttribute('position');
    if (!geometry.hasAttribute('color')) {
        geometry.setAttribute('color', new THREE.Float32BufferAttribute(new Float32Array(positions.count * 3).fill(1), 3));
    }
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
    if (scale !== 1) geometry.scale(scale, scale, scale);
    return geometry;
}

function buildHumanoid(variant: Appearance | 'goblin') {
    const rig = humanoid(variant);
    const scale = variant === 'goblin' ? goblinScale : 1;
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
        pieces.push(bindPart(part, bones, scale));
        materials.set(part.material, pieces);
        part.removeFromParent();
    }
    const surfaces = Array.from(sections, ([name, materials]) => {
        const geometry = mergeGeometries(Array.from(materials.values(), pieces => mergeGeometries(pieces)), true);
        return { name, geometry, materials: Array.from(materials.keys()) };
    });
    if (variant === 'goblin') {
        for (const bone of bones) bone.position.multiplyScalar(scale);
    }
    const skin = variant === 'goblin' ? goblinSkin : new THREE.MeshStandardMaterial({ color: palettes[variant][3], roughness: .68 });
    for (const side of [-1, 1]) {
        const hand = rig.getObjectByName('arm' + side)!.getObjectByName('hand') as THREE.Bone;
        equipment(hand, side, skin, variant === 'goblin');
    }
    return { rig, surfaces };
}

const appearances: Appearance[] = ['scout', 'sellsword', 'traveler', 'ranger'];
const templates = new Map<Appearance | 'goblin', ReturnType<typeof buildHumanoid>>();

export function createHumanoid(role: 'guide' | 'smith' | 'goblin' | null, id: number) {
    const style = role ?? appearances[id % appearances.length];
    let source = templates.get(style);
    if (!source) {
        source = buildHumanoid(style);
        templates.set(style, source);
    }
    const model = source.rig.clone();
    model.updateMatrixWorld(true);
    const skeleton = new THREE.Skeleton(bonesOf(model));
    for (const surface of source.surfaces) {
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
