import * as THREE from 'three/webgpu';
import type { MapDefinition } from './protocol';
import { canvas, texture } from './surfaces';

function daylight() {
    const ctx = canvas(512);
    const sky = ctx.createLinearGradient(0, 0, 0, 512);
    sky.addColorStop(0, '#85a5bc');
    sky.addColorStop(.53, '#ffe4aa');
    sky.addColorStop(.65, '#fff0bb');
    sky.addColorStop(1, '#92613d');
    ctx.fillStyle = sky;
    ctx.fillRect(0, 0, 512, 512);
    // A view through the arch, with the road narrowing toward the Village.
    for (const side of [-1, 1]) {
        ctx.save();
        ctx.translate(256, 0);
        ctx.scale(side, 1);
        ctx.fillStyle = '#b68d5d';
        ctx.beginPath();
        ctx.moveTo(44, 315);
        ctx.lineTo(44, 246);
        ctx.lineTo(95, 212);
        ctx.lineTo(196, 205);
        ctx.lineTo(256, 150);
        ctx.lineTo(256, 415);
        ctx.fill();
        ctx.fillStyle = '#68402b';
        ctx.beginPath();
        ctx.moveTo(40, 249);
        ctx.lineTo(90, 182);
        ctx.lineTo(256, 101);
        ctx.lineTo(256, 165);
        ctx.fill();
        ctx.fillStyle = '#624333';
        for (let i = 0; i < 4; i++) {
            ctx.fillRect(61 + i * 44, 261 - i * 14, 14 + i * 5, 37 + i * 12);
        }
        ctx.fillStyle = '#756e44';
        ctx.beginPath();
        ctx.moveTo(26, 317);
        ctx.lineTo(256, 355);
        ctx.lineTo(256, 512);
        ctx.lineTo(128, 512);
        ctx.fill();
        ctx.restore();
    }
    const light = ctx.createRadialGradient(256, 290, 0, 256, 290, 235);
    light.addColorStop(0, '#fff7ceff');
    light.addColorStop(.35, '#ffd59090');
    light.addColorStop(1, '#ffd59000');
    ctx.fillStyle = light;
    ctx.fillRect(0, 0, 512, 512);
    return new THREE.MeshBasicMaterial({ map: texture(ctx) });
}

export function markPassage(scene: THREE.Scene, definition: MapDefinition) {
    const passage = definition.passage;
    if (!passage) return;
    const exit = definition.id === 'sewer';
    const center = (passage.min[0] + passage.max[0]) / 2;
    const door = definition.obstacles.find(rect => rect.kind === 'sewer_door');
    const frame = new THREE.Group();
    const z = exit ? definition.bounds.max[1] - 1.04 : (door?.max[1] ?? passage.min[1]) + .08;
    frame.position.set(center, exit ? .6 : 0, z);
    frame.rotation.y = exit ? Math.PI : 0;
    scene.add(frame);

    const radius = exit ? 1.42 : 1.46;
    const spring = exit ? 1.32 : 1.95;
    const rise = exit ? 1.42 : .83;
    const stone = new THREE.MeshStandardMaterial({ color: 0x75634d, roughness: .88 });
    const gold = new THREE.MeshBasicMaterial({ color: 0xffcf77 });
    const edge = new THREE.MeshStandardMaterial({ color: 0x85552f, metalness: .46, roughness: .46 });
    function arch(width: number, height: number) {
        const shape = new THREE.Shape();
        shape.moveTo(-width, 0);
        shape.lineTo(-width, spring);
        shape.absellipse(0, spring, width, height, Math.PI, 0, true, 0);
        shape.lineTo(width, 0);
        shape.closePath();
        return shape;
    }
    function band(offset: number, thickness: number, depth: number, material: THREE.Material) {
        const shape = arch(radius + offset + thickness, rise + offset + thickness);
        shape.holes.push(arch(radius + offset, rise + offset));
        const surface = new THREE.ExtrudeGeometry(shape, { depth, bevelEnabled: false, curveSegments: 32 });
        frame.add(new THREE.Mesh(surface, material));
    }
    band(0, .18, .16, stone);
    band(.02, .032, .175, gold);
    band(.065, .035, .17, edge);
    if (exit) {
        const view = new THREE.ShapeGeometry(arch(radius, rise), 32);
        const points = view.getAttribute('position');
        const uv = view.getAttribute('uv');
        for (let i = 0; i < points.count; i++) {
            uv.setXY(i, .5 + points.getX(i) / (radius * 2), points.getY(i) / (spring + rise));
        }
        const opening = new THREE.Mesh(view, daylight());
        opening.position.z = .012;
        frame.add(opening);
        const sun = new THREE.PointLight(0xffda9b, 15, 5);
        sun.position.set(0, 1.65, .56);
        frame.add(sun);
    }
    for (const side of [-1, 1]) {
        const cap = new THREE.Mesh(new THREE.BoxGeometry(.27, .16, .24), stone);
        cap.position.set(side * (radius + .09), spring, .1);
        frame.add(cap);
        const inset = new THREE.Mesh(new THREE.BoxGeometry(.055, .38, .035), gold);
        inset.position.set(side * (radius + .09), spring - .35, .168);
        frame.add(inset);
    }
    const marker = new THREE.Shape();
    marker.moveTo(-.19, -.09);
    marker.lineTo(0, .1);
    marker.lineTo(.19, -.09);
    marker.lineTo(.11, -.09);
    marker.lineTo(0, .02);
    marker.lineTo(-.11, -.09);
    marker.closePath();
    const cue = new THREE.Mesh(new THREE.ShapeGeometry(marker), gold);
    cue.position.set(0, spring + rise + .05, .2);
    frame.add(cue);
}
