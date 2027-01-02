import { Box3, PerspectiveCamera, Raycaster, Vector3, type Object3D } from 'three/webgpu';
import type { Input } from './input';
import type { CombatEvent, EntityState, PhysicsDebug } from './protocol';

export type CameraMode = 'first_person' | 'third_person' | 'free';
export function eyeHeight(actor?: EntityState) {
    return actor?.type === 'goblin' ? 1.12 : 1.65;
}

export class CameraManager {
    readonly camera = new PerspectiveCamera(70, 1, 0.05, 180);
    mode: CameraMode = 'first_person';
    private readonly ray = new Raycaster();
    private impulseAge = Infinity;
    private roll = 0;
    private pitch = 0;

    constructor(private readonly input: Input, public map: Object3D) {
        this.camera.rotation.order = 'YXZ';
    }

    startObserver(): void {
        this.mode = 'free';
        this.camera.position.set(0, 18, 30);
        this.input.reset(0, -0.5);
    }
    frameArena(physics: PhysicsDebug): void {
        const bounds = new Box3();
        for (const actor of physics.actors) bounds.expandByPoint(new Vector3(...actor.body.center));
        if (bounds.isEmpty()) return;
        const center = bounds.getCenter(new Vector3());
        // Stay inside the arena's tree line and keep the two rows apart.
        const distance = Math.max(5, bounds.getSize(new Vector3()).length() * 1.15);
        const tilt = 1.25;
        this.camera.position.set(center.x, center.y + distance * Math.sin(tilt), center.z + distance * Math.cos(tilt));
        this.input.reset(0, -tilt);
    }
    startPlayer(): void { this.mode = 'first_person'; this.input.reset(); }
    toggle(): void {
        this.mode = this.mode === 'first_person' ? 'third_person' : 'first_person';
    }
    clearImpulse(): void {
        this.impulseAge = Infinity;
    }

    impact(events: readonly CombatEvent[], player: number): void {
        let strongest = 0;
        for (const event of events) {
            const incoming = event.target_id === player;
            if (!incoming && (event.source_id !== player || event.kind !== 'melee')) continue;
            if (!(event.result === 'hit' && event.amount > 0) && !event.defense &&
                event.surface !== 'obstacle' && event.surface !== 'ground') continue;
            const force = incoming ? (event.defense ? .009 : .016) :
                event.weapon === 'mace' ? .012 : event.weapon === 'sword' ? .008 : .004;
            if (force <= strongest) continue;
            strongest = force;
            const direction = event.direction ?? new Vector3(...event.position)
                .sub(new Vector3(...event.origin)).normalize().toArray();
            const lateral = direction[0] * Math.cos(this.input.yaw) - direction[2] * Math.sin(this.input.yaw);
            this.roll = force * lateral * (incoming ? -1 : 1);
            this.pitch = force * (.55 - direction[1] * .45) * (incoming ? 1 : -1);
            this.impulseAge = 0;
        }
    }
    update(dt: number, position?: Vector3, height = eyeHeight()): void {
        const camera = this.camera;
        camera.rotation.set(this.input.pitch, this.input.yaw, 0, 'YXZ');
        if (this.mode === 'free') {
            const forward = new Vector3(0, 0, -1).applyQuaternion(camera.quaternion);
            const right = new Vector3(1, 0, 0).applyQuaternion(camera.quaternion);
            const movement = forward.multiplyScalar(this.input.forward)
                .addScaledVector(right, this.input.strafe);
            movement.y += this.input.vertical;
            if (movement.lengthSq() > 0) camera.position.addScaledVector(movement.normalize(), dt * (this.input.fast ? 24 : 9));
            return;
        }
        if (!position) return;
        const eye = position.clone().add(new Vector3(0, height, 0));
        if (this.mode === 'first_person') {
            camera.position.copy(eye);
        } else {
            const backward = new Vector3(0, 0, 1).applyQuaternion(camera.quaternion);
            this.ray.set(eye, backward);
            this.ray.far = 4.5;
            const hit = this.ray.intersectObject(this.map, true)[0];
            camera.position.copy(eye).addScaledVector(backward, hit ? Math.max(0.1, hit.distance - 0.15) : 4.5);
        }
        // Apply the tremor after framing so it never changes aim or the camera collision ray.
        if (this.impulseAge < .18) {
            const wave = Math.cos(this.impulseAge * 42) * (1 - this.impulseAge / .18) ** 2;
            camera.rotation.x += this.pitch * wave;
            camera.rotation.z = this.roll * wave;
            this.impulseAge += dt;
        }
    }
}
