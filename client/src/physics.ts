import * as THREE from 'three/webgpu';
import type { EntityState, Hitbox, PhysicsDebug, Snapshot } from './protocol';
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

interface View {
    yaw: number;
    pitch: number;
}

const focusRange = 6;
const turn = (angle: number) => Math.atan2(Math.sin(angle), Math.cos(angle));

// Camera assistance only. The server resolves every strike from the locked aim.
export class CombatAim {
    private targets: { actor: EntityState; center: THREE.Vector3; distance: number }[] = [];
    private eye = new THREE.Vector3();
    private minHeight = .96;
    private maxHeight = 1.76;
    private focusId: number | null = null;

    clear(): void {
        this.focusId = null;
    }

    apply(frame: Snapshot, player: EntityState): void {
        const physics = frame.physics ?? frame.debug?.physics;
        const actor = physics?.actors.find(a => a.id === player.id);
        this.targets = [];
        if (!physics || !actor) {
            this.clear();
            return;
        }
        this.minHeight = actor.frame?.min_height ?? (player.type === 'goblin' ? 0 : .96);
        this.maxHeight = player.type === 'goblin' ? 1.19 : 1.76;
        this.eye.set(...player.position);
        this.eye.y += eyeHeight(player);
        const walls = physics.walls.map(w => new THREE.Box3().setFromCenterAndSize(
            new THREE.Vector3(...w.center), new THREE.Vector3(...w.half).multiplyScalar(2)));
        const ray = new THREE.Ray();
        for (const other of physics.actors) {
            if (other.id === player.id) continue;
            const target = frame.entities.find(e => e.id === other.id);
            if (!target?.hp) continue;
            const center = new THREE.Vector3(...other.body.center);
            const distance = this.eye.distanceTo(center);
            if (distance > focusRange) continue;
            ray.set(this.eye, center.clone().sub(this.eye).normalize());
            if (walls.some(wall => {
                const hit = ray.intersectBox(wall, new THREE.Vector3());
                return hit && hit.distanceTo(this.eye) < distance;
            })) continue;
            this.targets.push({ actor: target, center, distance });
        }
        if (!this.focused) this.clear();
    }

    private get focused() {
        return this.targets.find(t => t.actor.id === this.focusId);
    }

    select(camera: THREE.PerspectiveCamera, point?: [number, number]): void {
        camera.updateMatrixWorld();
        const candidates = this.targets.flatMap(t => {
            if (t.actor.type !== 'adventurer' && t.actor.type !== 'goblin') return [];
            const p = t.center.clone().project(camera);
            if (Math.abs(p.x) > 1 || Math.abs(p.y) > 1 || Math.abs(p.z) > 1) return [];
            const x = (p.x + 1) * window.innerWidth / 2;
            const y = (1 - p.y) * window.innerHeight / 2;
            const distance = point ? Math.hypot(x - point[0], y - point[1])
                : Math.hypot(x - window.innerWidth / 2, y - window.innerHeight / 2);
            const radius = window.innerHeight / (2 * t.distance * Math.tan(THREE.MathUtils.degToRad(camera.fov / 2)));
            if (point && distance > radius) return [];
            return [{ id: t.actor.id, distance }];
        }).sort((a, b) => a.distance - b.distance || a.id - b.id);
        if (!candidates.length) return;
        const index = candidates.findIndex(t => t.id === this.focusId);
        this.focusId = point ? candidates[0].id === this.focusId ? null : candidates[0].id
            : candidates[(index + 1) % candidates.length].id;
    }

    follow(view: View, dt: number): void {
        const target = this.focused;
        if (!target) return;
        const delta = target.center.clone().sub(this.eye);
        const angle = turn(Math.atan2(-delta.x, -delta.z) - view.yaw);
        if (Math.abs(angle) > 1.3) {
            this.clear();
            return;
        }
        // Keep the opponent in view without overriding deliberate look input.
        view.yaw = (view.yaw + THREE.MathUtils.clamp(angle * 2, -1.2, 1.2) * dt) % (2 * Math.PI);
    }

    height(view: View): number {
        const forward = new THREE.Vector3(-Math.sin(view.yaw), 0, -Math.cos(view.yaw));
        let target = this.focused;
        if (!target) {
            let closest = .4;
            for (const t of this.targets) {
                const offset = t.center.clone().sub(this.eye);
                offset.y = 0;
                const angle = offset.angleTo(forward);
                if (angle < closest) {
                    closest = angle;
                    target = t;
                }
            }
        }
        const distance = target ? Math.max(.5, target.center.clone().sub(this.eye).dot(forward)) : 1;
        const height = Math.abs(view.pitch) > .12 ? this.eye.y + Math.tan(view.pitch) * distance
            : target?.center.y ?? 1.2;
        return THREE.MathUtils.clamp(height, this.minHeight, this.maxHeight);
    }

    marker(camera: THREE.PerspectiveCamera, marker: HTMLElement): void {
        const focus = this.focused;
        marker.hidden = !focus;
        if (!focus) return;
        const point = focus.center.clone();
        point.y = focus.actor.body_height + .12;
        point.project(camera);
        marker.hidden = Math.abs(point.x) > 1 || Math.abs(point.y) > 1 || Math.abs(point.z) > 1;
        marker.style.left = (point.x + 1) * 50 + '%';
        marker.style.top = (1 - point.y) * 50 + '%';
    }

    incoming(view: View, tick: number): EntityState | undefined {
        const forward = new THREE.Vector3(-Math.sin(view.yaw), 0, -Math.cos(view.yaw));
        return this.targets.filter(({ actor, center, distance }) => {
            if (distance > 2.5 || actor.combat.phase !== 'swing' || tick - actor.combat.started_tick > 2) return false;
            const delta = center.clone().sub(this.eye);
            const yaw = actor.attack?.yaw ?? actor.yaw;
            return delta.angleTo(forward) < 1 && delta.x * Math.sin(yaw) + delta.z * Math.cos(yaw) > 0;
        }).sort((a, b) => a.distance - b.distance)[0]?.actor;
    }
}
