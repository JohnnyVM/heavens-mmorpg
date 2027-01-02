import * as THREE from 'three/webgpu';
import type { CombatEvent } from './protocol';

const trailDuration = .085;
const trailSamples = 12;
const particleCount = 12;

function material(event: CombatEvent) {
    if (event.defense === 'parry') return { color: 0xfff5bc, speed: 3.8, duration: .22, streak: .032 };
    if (event.defense || event.armored) return { color: 0xffc15e, speed: 3, duration: .18, streak: .025 };
    if (event.surface === 'obstacle') return { color: 0xcbbaa3, speed: 1.9, duration: .21, streak: .012 };
    if (event.surface === 'ground') return { color: 0x987152, speed: 1.5, duration: .2, streak: .009 };
    switch (event.target_type) {
        case 'dummy':
        case 'bullseye': return { color: 0xe6b966, speed: 2, duration: .24, streak: .022 };
        case 'cockroach': return { color: 0xd8874a, speed: 2.4, duration: .22, streak: .014 };
        case 'patrol':
        case 'guard': return { color: 0xff6880, speed: 2.1, duration: .28, streak: .008 };
        default: return { color: 0xeab29d, speed: 1.4, duration: .14, streak: .014 };
    }
}

class Burst {
    private readonly origin: THREE.Vector3;
    private readonly particles: THREE.Vector3[] = [];
    private readonly positions = new THREE.BufferAttribute(new Float32Array(particleCount * 6), 3);
    private readonly lines: THREE.LineSegments<THREE.BufferGeometry, THREE.LineBasicMaterial>;
    private readonly duration: number;
    private readonly streak: number;
    private age = 0;

    constructor(root: THREE.Group, event: CombatEvent, reduced: boolean) {
        const { color, speed, duration, streak } = material(event);
        this.streak = streak;
        this.duration = reduced ? .09 : duration;
        this.origin = new THREE.Vector3(...event.position);
        const direction = new THREE.Vector3(...(event.direction ?? [0, 0, 0]));
        const velocity = speed * (event.killed ? 1.25 : 1);
        for (let i = 0; i < particleCount; i++) {
            const angle = i * 2.4;
            const outward = new THREE.Vector3(Math.cos(angle), .25 + (i % 4) * .28, Math.sin(angle));
            const impulse = outward.addScaledVector(direction, -.4).multiplyScalar(velocity * (.5 + i % 3 * .25));
            this.particles.push(impulse);
        }
        const geometry = new THREE.BufferGeometry().setAttribute('position', this.positions);
        this.lines = new THREE.LineSegments(geometry, new THREE.LineBasicMaterial({
            color, transparent: true, depthWrite: false,
        }));
        this.lines.frustumCulled = false;
        root.add(this.lines);
        this.update(0, reduced);
    }

    update(dt: number, reduced: boolean) {
        this.age += dt;
        if (this.age >= this.duration) return false;
        const root = this.lines.parent!;
        const anchor = root.worldToLocal(this.origin.clone());
        const rotation = root.quaternion.clone().invert();
        const time = reduced ? .015 : this.age + .015;
        const point = new THREE.Vector3();
        for (const [i, velocity] of this.particles.entries()) {
            point.copy(velocity).applyQuaternion(rotation);
            for (const j of [0, 1]) {
                const t = time + j * (reduced ? .009 : this.streak);
                this.positions.setXYZ(i * 2 + j, anchor.x + point.x * t,
                    anchor.y + point.y * t - 4.9 * t * t, anchor.z + point.z * t);
            }
        }
        this.positions.needsUpdate = true;
        this.lines.material.opacity = 1 - this.age / this.duration;
        return true;
    }

    dispose() {
        this.lines.removeFromParent();
        this.lines.geometry.dispose();
        this.lines.material.dispose();
    }
}

type BladeSample = { inner: THREE.Vector3; tip: THREE.Vector3; age: number };

export class ContactEffects {
    private readonly bursts = new Set<Burst>();
    private readonly samples: BladeSample[] = [];
    private trail?: THREE.Mesh<THREE.BufferGeometry, THREE.MeshBasicMaterial>;

    constructor(private readonly root: THREE.Group) {}

    update(dt: number, events: readonly CombatEvent[], reduced: boolean) {
        for (const burst of this.bursts) {
            if (burst.update(dt, reduced)) continue;
            burst.dispose();
            this.bursts.delete(burst);
        }
        for (const event of events) {
            const hit = event.result === 'hit' && (event.amount > 0 || event.armored);
            const terrain = event.kind === 'melee' && (event.surface === 'ground' || event.surface === 'obstacle');
            if (!hit && !event.defense && !terrain) continue;
            // Spell impacts already have their own particles except on a finishing blow.
            if (event.projectile_id !== null && event.kind !== 'ranged' && !event.killed) continue;
            this.bursts.add(new Burst(this.root, event, reduced));
        }
        for (const sample of this.samples) sample.age += dt;
        while (this.samples.length && this.samples[0].age >= trailDuration) this.samples.shift();
        if (this.trail) this.trail.visible = false;
    }

    blade(hand: THREE.Object3D, length: number, swinging: boolean, reduced: boolean) {
        if (reduced || !swinging) {
            this.samples.length = 0;
            return;
        }
        const tip = hand.localToWorld(new THREE.Vector3(0, length, 0));
        const inner = hand.localToWorld(new THREE.Vector3(0, length * .65, 0));
        const previous = this.samples.at(-1);
        const distance = previous?.tip.distanceTo(tip) ?? 0;
        if (distance > .65) this.samples.length = 0;
        if (this.samples.length >= trailSamples) this.samples.shift();
        this.samples.push({ inner, tip, age: 0 });
        if (!previous || this.samples.length < 2 || distance < previous.age * 2.5) return;
        if (!this.trail) {
            const geometry = new THREE.BufferGeometry();
            geometry.setAttribute('position', new THREE.BufferAttribute(new Float32Array(trailSamples * 6), 3));
            const indices = [];
            for (let i = 0; i < (trailSamples - 1) * 2; i += 2) {
                indices.push(i, i + 1, i + 2, i + 2, i + 1, i + 3);
            }
            geometry.setIndex(indices);
            this.trail = new THREE.Mesh(geometry, new THREE.MeshBasicMaterial({
                color: 0xedf6ff, transparent: true, side: THREE.DoubleSide, depthWrite: false,
            }));
            this.trail.frustumCulled = false;
            this.root.add(this.trail);
        }
        const position = this.trail.geometry.getAttribute('position');
        const point = new THREE.Vector3();
        for (const [i, sample] of this.samples.entries()) {
            const edge = point.copy(sample.inner).lerp(sample.tip, sample.age / trailDuration);
            this.root.worldToLocal(edge);
            position.setXYZ(i * 2, edge.x, edge.y, edge.z);
            this.root.worldToLocal(point.copy(sample.tip));
            position.setXYZ(i * 2 + 1, point.x, point.y, point.z);
        }
        position.needsUpdate = true;
        this.trail.geometry.setDrawRange(0, (this.samples.length - 1) * 6);
        this.trail.material.opacity = Math.min(.25, distance / Math.max(.001, previous.age) * .018);
        this.trail.visible = true;
    }

    dispose() {
        for (const burst of this.bursts) burst.dispose();
        this.bursts.clear();
        this.samples.length = 0;
        this.trail?.removeFromParent();
        this.trail?.geometry.dispose();
        this.trail?.material.dispose();
        this.trail = undefined;
    }
}
