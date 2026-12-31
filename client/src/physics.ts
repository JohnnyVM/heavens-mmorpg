import * as THREE from 'three/webgpu';
import type { Hitbox, PhysicsDebug } from './protocol';
import { eyeHeight } from './camera';

// The server sends world-space boxes. The display never reconstructs a hit
// from the character animation or the visible terrain mesh.
export class PhysicsOverlay {
    readonly group = new THREE.Group();
    private readonly cube = new THREE.BoxGeometry(1, 1, 1);
    private readonly edges = new THREE.EdgesGeometry(this.cube);
    private readonly boxes: THREE.Group[] = [];
    private readonly joints = new THREE.BufferGeometry().setFromPoints([
        new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3(),
    ]);
    private readonly arm = new THREE.Line(this.joints, new THREE.LineBasicMaterial({
        color: 0xffe6a1, depthTest: false,
    }));
    private readonly materials = [0xff8875, 0x59eaff, 0xffcd52].map(color => ({
        edge: new THREE.LineBasicMaterial({ color, depthTest: false, transparent: true }),
        fill: new THREE.MeshBasicMaterial({ color, transparent: true, opacity: 0.13, depthWrite: false }),
    }));

    constructor() {
        this.arm.frustumCulled = false;
        this.arm.renderOrder = 5;
        this.group.add(this.arm);
        this.group.visible = false;
    }

    apply(debug: PhysicsDebug | undefined, player: number | null): void {
        let count = 0;
        const show = (box: Hitbox, kind: number) => {
            let item = this.boxes[count++];
            const material = this.materials[kind];
            if (!item) {
                item = new THREE.Group();
                const outline = new THREE.LineSegments(this.edges, material.edge);
                outline.renderOrder = 4;
                item.add(new THREE.Mesh(this.cube, material.fill), outline);
                this.group.add(item);
                this.boxes.push(item);
            }
            (item.children[0] as THREE.Mesh).material = material.fill;
            (item.children[1] as THREE.LineSegments).material = material.edge;
            item.visible = true;
            item.position.set(...box.center);
            item.scale.set(...box.half).multiplyScalar(2);
            const [w, x, y, z] = box.rotation;
            item.quaternion.set(x, y, z, w);
        };
        for (const wall of debug?.walls ?? []) show(wall, 0);
        for (const actor of debug?.actors ?? []) {
            show(actor.body, 1);
            if (actor.frame) show(actor.frame.blade, 2);
        }
        for (let i = count; i < this.boxes.length; ++i) this.boxes[i].visible = false;
        const frame = debug?.actors.find(a => a.id === player)?.frame;
        this.arm.visible = !!frame;
        if (frame) {
            const vertices = this.joints.getAttribute('position');
            [frame.shoulder, frame.elbow, frame.grip].forEach((p, i) => vertices.setXYZ(i, ...p));
            vertices.needsUpdate = true;
        }
    }

    dispose(): void {
        this.cube.dispose();
        this.edges.dispose();
        this.joints.dispose();
        this.arm.material.dispose();
        for (const material of this.materials) {
            material.edge.dispose();
            material.fill.dispose();
        }
    }
}

export function strikeHeight(debug: PhysicsDebug, id: number, yaw: number, pitch: number): number {
    const actor = debug.actors.find(a => a.id === id);
    if (!actor) return 1.2;
    const eye = new THREE.Vector3(...actor.body.center);
    eye.y = eyeHeight;
    const view = new THREE.Vector3(0, 0, -1).applyEuler(new THREE.Euler(pitch, yaw, 0, 'YXZ'));
    const ray = new THREE.Ray();
    let height = 1.2;
    let best = Infinity;
    let nearest = Infinity;
    for (const other of debug.actors) {
        if (other.id === id) continue;
        const to = new THREE.Vector3(...other.body.center).sub(eye);
        const distance = to.length();
        const angle = view.angleTo(to);
        if (angle >= Math.PI / 2 || angle > best || (angle === best && distance >= nearest)) continue;
        ray.set(eye, to.normalize());
        if (debug.walls.some(w => {
            const bounds = new THREE.Box3().setFromCenterAndSize(
                new THREE.Vector3(...w.center), new THREE.Vector3(...w.half).multiplyScalar(2));
            const hit = ray.intersectBox(bounds, new THREE.Vector3());
            return hit && hit.distanceTo(eye) < distance;
        })) continue;
        best = angle;
        nearest = distance;
        height = other.body.center[1];
    }
    const min = actor.frame?.min_height ?? 0.96;
    return THREE.MathUtils.clamp(height, min, 1.76);
}
