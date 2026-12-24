import { PerspectiveCamera, Raycaster, Vector3, type Object3D } from 'three/webgpu';
import type { Input } from './input';

export type CameraMode = 'first_person' | 'third_person' | 'free';

export class CameraManager {
    readonly camera = new PerspectiveCamera(70, 1, 0.05, 180);
    mode: CameraMode = 'first_person';
    private readonly ray = new Raycaster();

    constructor(private readonly input: Input, private readonly map: Object3D) {
        this.camera.rotation.order = 'YXZ';
    }

    startObserver(): void {
        this.mode = 'free';
        this.camera.position.set(0, 18, 30);
        this.input.reset(0, -0.5);
    }
    startPlayer(): void { this.mode = 'first_person'; this.input.reset(); }
    toggle(safeZone: boolean): void {
        if (safeZone && this.mode !== 'free') {
            this.mode = this.mode === 'first_person' ? 'third_person' : 'first_person';
        }
    }
    enforceZone(safeZone: boolean): void {
        if (!safeZone && this.mode === 'third_person') this.mode = 'first_person';
    }
    update(dt: number, position?: Vector3): void {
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
        const eye = position.clone().add(new Vector3(0, 1.65, 0));
        if (this.mode === 'first_person') {
            camera.position.copy(eye);
        } else {
            const backward = new Vector3(0, 0, 1).applyQuaternion(camera.quaternion);
            this.ray.set(eye, backward);
            this.ray.far = 4.5;
            const hit = this.ray.intersectObject(this.map, true)[0];
            camera.position.copy(eye).addScaledVector(backward, hit ? Math.max(0.1, hit.distance - 0.15) : 4.5);
        }
    }
}
