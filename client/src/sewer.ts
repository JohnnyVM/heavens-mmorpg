import * as THREE from 'three/webgpu';
import { canvas, random, texture, weather } from './surfaces';

export function sewerMasonry(brick: boolean) {
    const size = 1024;
    const rng = random(brick ? 91 : 174);
    const color = canvas(size), height = canvas(size), roughness = canvas(size);
    color.fillStyle = '#363b37';
    color.fillRect(0, 0, size, size);
    height.fillStyle = '#303030';
    height.fillRect(0, 0, size, size);
    roughness.fillStyle = '#e0e0e0';
    roughness.fillRect(0, 0, size, size);
    const rows = brick ? 24 : 8;
    const columns = brick ? 12 : 7;
    const width = size / columns, depth = size / rows;
    for (let row = 0; row < rows; row++) {
        const y = row * depth;
        const stagger = row % 2 ? width / 2 : 0;
        for (let column = 0; column <= columns; column++) {
            const x = column * width - stagger;
            const tone = rng() * 26 - 13;
            const base = brick ? [121, 78, 60] : [106, 109, 102];
            const radius = 2.5 + rng() * (brick ? 3 : 8);
            const block = new Path2D();
            block.roundRect(x + 2.5, y + 2.5, width - 5, depth - 5, radius);
            color.fillStyle = 'rgb(' + base.map(channel => channel + tone).join(',') + ')';
            color.fill(block);
            color.strokeStyle = '#30231b66';
            color.lineWidth = 3;
            color.stroke(block);
            height.fillStyle = '#c9c9c9';
            height.fill(block);
            height.strokeStyle = '#797979';
            height.lineWidth = 4;
            height.stroke(block);
        }
    }
    if (brick) {
        // The wall spans one tile vertically, with the dampest courses at floor level.
        const damp = color.createLinearGradient(0, 0, 0, size);
        damp.addColorStop(0, '#162d26a6');
        damp.addColorStop(.24, '#283d3155');
        damp.addColorStop(.6, '#29343000');
        damp.addColorStop(1, '#16191866');
        color.fillStyle = damp;
        color.fillRect(0, 0, size, size);
        for (let i = 0; i < 160; i++) {
            const x = rng() * size, y = rng() * size;
            const length = 50 + rng() * 275;
            const stain = color.createLinearGradient(0, y, 0, y - length);
            stain.addColorStop(0, '#111e1c00');
            stain.addColorStop(.3, '#1b292464');
            stain.addColorStop(1, '#111e1c00');
            color.fillStyle = stain;
            color.fillRect(x, y - length, 2 + rng() * 9, length);
        }
    }
    // Share the same wet patches between the color and roughness maps.
    for (let i = 0; i < 150; i++) {
        const x = rng() * size, y = rng() * size, radius = 24 + rng() * 92;
        for (const ctx of [color, roughness]) {
            const wet = ctx === color ? '#14252445' : brick ? '#8a8a8aa8' : '#686868b5';
            const fade = ctx.createRadialGradient(x, y, 0, x, y, radius);
            fade.addColorStop(0, wet);
            fade.addColorStop(.5, wet);
            fade.addColorStop(1, '#00000000');
            ctx.fillStyle = fade;
            ctx.fillRect(x - radius, y - radius, 2 * radius, 2 * radius);
        }
    }
    height.filter = 'blur(2.5px)';
    height.drawImage(height.canvas, 0, 0);
    return new THREE.MeshStandardMaterial({
        map: weather(color, rng),
        bumpMap: texture(height, THREE.NoColorSpace),
        bumpScale: brick ? .021 : .016,
        roughnessMap: texture(roughness, THREE.NoColorSpace),
        roughness: brick ? .97 : .58,
    });
}

function lanternGlow() {
    const ctx = canvas(128);
    const gradient = ctx.createRadialGradient(64, 64, 0, 64, 64, 64);
    gradient.addColorStop(0, '#ffce6b99');
    gradient.addColorStop(.32, '#ff9e3938');
    gradient.addColorStop(1, '#ff7d1800');
    ctx.fillStyle = gradient;
    ctx.fillRect(0, 0, 128, 128);
    return new THREE.SpriteMaterial({
        map: texture(ctx), transparent: true, depthWrite: false, blending: THREE.AdditiveBlending,
    });
}

export function lightSewer(scene: THREE.Scene) {
    scene.background = new THREE.Color(0x101c20);
    scene.fog = new THREE.FogExp2(0x172b30, .044);
    scene.add(new THREE.HemisphereLight(0xb8d4de, 0x829091, .55));
    const iron = new THREE.MeshStandardMaterial({ color: 0x332e27, metalness: .48, roughness: .5 });
    const glass = new THREE.MeshBasicMaterial({ color: 0xffc364, transparent: true, opacity: .8 });
    const flame = new THREE.MeshBasicMaterial({ color: 0xfff0b2 });
    const glow = lanternGlow();
    const lantern = new THREE.Group();
    function part(geometry: THREE.BufferGeometry, material: THREE.Material, x: number, y: number, z: number) {
        const mesh = new THREE.Mesh(geometry, material);
        mesh.position.set(x, y, z);
        lantern.add(mesh);
    }
    part(new THREE.BoxGeometry(.18, .38, .06), iron, 0, .14, -.39);
    part(new THREE.BoxGeometry(.06, .06, .41), iron, 0, .26, -.21);
    part(new THREE.CylinderGeometry(.13, .12, .35, 8), glass, 0, 0, 0);
    part(new THREE.ConeGeometry(.076, .24, 8), flame, 0, -.024, 0);
    part(new THREE.CylinderGeometry(.05, .2, .14, 8), iron, 0, .23, 0);
    part(new THREE.CylinderGeometry(.17, .11, .08, 8), iron, 0, -.21, 0);
    for (let i = 0; i < 6; i++) {
        const angle = i * Math.PI / 3;
        part(new THREE.BoxGeometry(.022, .36, .022), iron, .135 * Math.cos(angle), 0, .135 * Math.sin(angle));
    }
    const halo = new THREE.Sprite(glow);
    halo.scale.set(1.55, 1.55, 1);
    lantern.add(halo);

    // Mount points are on the wall face. The local positive Z axis points into the passage.
    function mount(x: number, z: number, yaw: number, intensity = 19) {
        const lamp = lantern.clone();
        lamp.position.set(x, 2.24, z);
        lamp.rotation.y = yaw;
        lamp.translateZ(.42);
        const light = new THREE.PointLight(0xffad59, intensity, 9.5);
        light.position.set(0, -.19, .45);
        lamp.add(light);
        scene.add(lamp);
    }
    const east = Math.PI / 2;
    mount(-4, 33, east);
    mount(4, 29, -east);
    mount(1, 23, east);
    mount(-2.5, 18, 0);
    for (const side of [-1, 1]) {
        mount(side * 5, 16.5, side * east, 16);
        mount(side * 5, 24, side * east, 15);
        mount(side * 3, -23, side * east);
        mount(side * 23, 3, 0);
        mount(side * 2.4, 37, Math.PI, 14);
        for (const end of [-1, 1]) {
            mount(side * 9, end * 7, side * east);
            mount(side * 29, end * 12, -side * east);
            mount(side * 7, end * 9, end > 0 ? 0 : Math.PI);
            mount(side * 12, end * 3, end > 0 ? 0 : Math.PI);
        }
    }
}
