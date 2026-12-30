import * as THREE from 'three/webgpu';
import type { EntityState, Equipment, PhysicsFrame } from './protocol';
import { armLength, createAdventurer, cockroachModel, slimeModel, dummyModel, bullseyeModel } from './models';

const shadow = new THREE.MeshBasicMaterial({
    color: 0x1e2b27, transparent: true, opacity: 0.26, depthWrite: false,
});
const circle = new THREE.CircleGeometry(1, 32);
const sides = [-1, 1];
const down = new THREE.Vector3(0, -1, 0);
const bladeAxis = new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(1, 0, 0), -Math.PI / 2);

// Joint positions are relative to the torso. Each segment points down in the bind pose.
function poseLimb(shoulder: THREE.Object3D, elbow: THREE.Object3D, wrist: THREE.Object3D,
    joint: THREE.Vector3, grip: THREE.Vector3) {
    const upper = joint.clone().sub(shoulder.position);
    elbow.position.set(0, -upper.length(), 0);
    shoulder.quaternion.setFromUnitVectors(down, upper.normalize());
    const lower = grip.clone().sub(joint).applyQuaternion(shoulder.quaternion.clone().invert());
    wrist.position.set(0, -lower.length(), 0);
    elbow.quaternion.setFromUnitVectors(down, lower.normalize());
}

function fitWeapon(hand: THREE.Object3D, frame: PhysicsFrame) {
    const [width, thickness, length] = frame.blade.half;
    const fingers = hand.getObjectByName('fingers')!;
    const weapon = hand.getObjectByName(frame.blade.label.toLowerCase());
    for (const part of hand.children) part.visible = part === fingers || part === weapon;
    const surface = weapon?.getObjectByName('striking') ?? fingers;
    const [x, y, z] = surface.userData.size;
    // The model's long axis is +Y. The server's blade points along -Z.
    surface.scale.set(2 * width / x, 2 * length / y, 2 * thickness / z);
    const center = new THREE.Vector3().fromArray(surface.userData.center).multiply(surface.scale);
    // Keep the guard at the grip and fit only the striking surface to the box.
    surface.position.copy(center).negate();
    surface.position.y += length;
    if (weapon) {
        fingers.position.set(0, 0, 0);
        fingers.scale.setScalar(1);
    }
}

export class Actor {
    readonly root = new THREE.Group();
    readonly target: THREE.Vector3;
    yaw: number;
    readonly body: THREE.Group;
    private readonly shade = new THREE.Mesh(circle, shadow);
    private readonly skeleton?: THREE.Skeleton;
    private readonly torso?: THREE.Object3D;
    private readonly bodySurface?: THREE.Object3D;
    private readonly armor?: THREE.Object3D;
    private readonly arms: THREE.Object3D[] = [];
    private readonly elbows: THREE.Object3D[] = [];
    private readonly knees: THREE.Object3D[] = [];
    private readonly legs: THREE.Object3D[] = [];
    private readonly gel?: THREE.Mesh<THREE.BufferGeometry, THREE.MeshPhysicalMaterial>;
    private readonly core?: THREE.Object3D;
    private equipment?: Equipment;
    pose: PhysicsFrame | null = null;
    private bowTension = 0;
    private actionTick = -1;
    private hitTick = -1;
    private hitTime = 1;
    private stride = 0;
    private pace = 0;
    private elapsed = 0;
    private chasing = false;
    private attacking = false;
    private lungeTime = 1;
    readonly height: number;

    constructor(state: EntityState) {
        this.height = state.body_height;
        this.target = new THREE.Vector3(...state.position);
        this.root.position.copy(this.target);
        this.root.rotation.y = this.yaw = state.yaw;
        const model = state.type === 'dummy' ? dummyModel : state.type === 'bullseye' ? bullseyeModel
            : state.type === 'cockroach' ? cockroachModel : state.mob ? slimeModel : null;
        if (model) {
            this.body = model.clone();
        } else {
            const adventurer = createAdventurer();
            this.body = adventurer.model;
            this.skeleton = adventurer.skeleton;
        }
        this.body.traverse(part => {
            if (part instanceof THREE.Mesh) {
                part.castShadow = !state.mob;
                part.receiveShadow = true;
            }
        });
        this.shade.rotation.x = -Math.PI / 2;
        this.shade.position.y = 0.024;
        this.shade.scale.set(state.mob ? 0.35 : 0.41, state.mob ? 0.35 : 0.32, 1);
        this.root.add(this.shade, this.body);
        if (state.type === 'cockroach') {
            for (const side of sides) {
                for (const i of [-1, 0, 1]) {
                    this.legs.push(this.body.getObjectByName('leg' + side + i)!);
                }
            }
        } else if (state.mob) {
            this.gel = this.body.getObjectByName('gel') as THREE.Mesh<THREE.BufferGeometry, THREE.MeshPhysicalMaterial>;
            this.gel.material = this.gel.material.clone();
            this.core = this.body.getObjectByName('core')!;
            this.stride = state.id * 2.4;
        } else if (this.skeleton) {
            this.torso = this.body.getObjectByName('torso')!;
            this.bodySurface = this.body.getObjectByName('body')!;
            this.armor = this.body.getObjectByName('armor')!;
            this.arms = sides.map(side => this.torso!.getObjectByName('arm' + side)!);
            this.legs = sides.map(side => this.body.getObjectByName('leg' + side)!);
            this.elbows = this.arms.map(arm => arm.getObjectByName('elbow')!);
            this.knees = this.legs.map(leg => leg.getObjectByName('knee')!);
        }
    }

    get isAdventurer() { return !!this.torso; }

    apply(state: EntityState, tick: number, pose: PhysicsFrame | null) {
        this.target.set(...state.position);
        this.yaw = state.yaw;
        this.root.visible = state.hp > 0;
        this.equipment = state.character?.equipment;
        if (pose) {
            this.root.position.copy(this.target);
            this.root.rotation.y = this.yaw;
            this.poseArm(pose);
        } else if (this.pose) {
            this.resetArm();
        }
        this.pose = pose;
        this.chasing = !!state.mob?.target_id;
        this.attacking = !!state.mob && !!state.attack && tick - state.attack.tick < 4;
        if (state.last_hit_tick !== null && this.hitTick !== state.last_hit_tick) {
            this.hitTick = state.last_hit_tick;
            if (tick - this.hitTick < 3) this.hitTime = 0;
        }
        const action = state.attack;
        if (action && action.tick !== this.actionTick) {
            this.actionTick = action.tick;
            if (state.mob && action.kind === 'melee') this.lungeTime = (tick - action.tick) / 10;
        }
        if (!this.root.visible || (state.last_hit_tick === null && this.root.position.distanceTo(this.target) > 8)) {
            this.root.position.copy(this.target);
            this.hitTime = this.lungeTime = 1;
        }
    }

    private poseArm(frame: PhysicsFrame) {
        const shoulder = this.arms[1];
        const elbow = this.elbows[1];
        const hand = elbow.getObjectByName('hand')!;
        const torso = this.torso!;
        torso.position.y = 0.92;
        const pivot = this.body.worldToLocal(new THREE.Vector3(...frame.shoulder));
        torso.rotation.y = Math.atan2(-pivot.z, pivot.x);
        shoulder.position.copy(torso.worldToLocal(new THREE.Vector3(...frame.shoulder)));
        poseLimb(shoulder, elbow, hand, torso.worldToLocal(new THREE.Vector3(...frame.elbow)),
            torso.worldToLocal(new THREE.Vector3(...frame.grip)));
        const [w, x, y, z] = frame.blade.rotation;
        elbow.getWorldQuaternion(hand.quaternion).invert().multiply(new THREE.Quaternion(x, y, z, w)).multiply(bladeAxis);
        fitWeapon(hand, frame);
    }

    private resetArm() {
        this.skeleton!.pose();
        const hand = this.elbows[1].getObjectByName('hand')!;
        for (const part of hand.children) {
            part.position.set(0, 0, 0);
            part.scale.setScalar(1);
            const surface = part.getObjectByName('striking');
            if (surface) {
                surface.position.set(0, 0, 0);
                surface.scale.setScalar(1);
            }
        }
    }

    private drawBow(weapon: THREE.Object3D) {
        const pull = this.bowTension * 0.35;
        const arrow = weapon.getObjectByName('arrow')!;
        arrow.visible = this.bowTension > 0.04;
        arrow.position.z = pull - 0.085;
        for (const sign of sides) {
            const string = weapon.getObjectByName('string' + sign)!;
            string.position.set(0, sign * 0.31, 0.24 + pull / 2);
            string.scale.y = Math.hypot(0.62, pull);
            string.rotation.x = -sign * Math.atan2(pull, 0.62);
        }
        // The left hand holds the bow, and the right hand follows the string midpoint.
        const grip = new THREE.Vector3(-0.06, 0.39, -0.60);
        for (const i of [0, 1]) {
            const shoulder = this.arms[i];
            const elbow = this.elbows[i];
            const hand = elbow.getObjectByName('hand')!;
            const reach = grip.clone().sub(shoulder.position);
            const bend = down.clone().projectOnPlane(reach.clone().normalize()).normalize();
            const joint = shoulder.position.clone().lerp(grip, 0.5)
                .addScaledVector(bend, Math.sqrt(armLength ** 2 - reach.lengthSq() / 4));
            poseLimb(shoulder, elbow, hand, joint, grip);
            hand.quaternion.copy(shoulder.quaternion).multiply(elbow.quaternion).invert();
            grip.z += pull;
        }
    }

    animate(dt: number, speed: number, firstPerson: boolean, drawing: boolean) {
        const pose = this.pose;
        this.body.visible = !firstPerson || this.isAdventurer;
        this.shade.visible = !firstPerson;
        this.elapsed += dt;
        this.lungeTime += dt;
        this.hitTime += dt;
        this.pace += (Math.min(1, speed / 3) - this.pace) * (1 - Math.exp(-dt * 10));
        this.stride += dt * (5 + this.pace * 6);
        if (this.gel) {
            const phase = (this.stride / (2 * Math.PI)) % 1;
            const lift = 4 * phase * (1 - phase);
            const hurt = Math.max(0, 1 - this.hitTime / 0.28);
            const squash = 0.78 + 0.3 * lift - 0.18 * hurt;
            this.body.scale.set(1 / Math.sqrt(squash), squash, 1 / Math.sqrt(squash));
            const jump = this.lungeTime < .2 ? Math.max(0, 1 - this.lungeTime / .2) * .17
                : Math.max(0, Math.sin(Math.PI * Math.min(1, (this.lungeTime - .2) / .2))) * .15;
            this.body.position.y = this.lungeTime < .4 ? jump : lift * (0.08 + 0.22 * this.pace);
            this.core!.rotation.y = this.elapsed * 1.7;
            this.core!.position.y = 0.235 - 0.03 * Math.sin(phase * 2 * Math.PI);
            this.gel.material.emissive.setHex(this.chasing ? 0xff2351 : 0x94104b);
            this.gel.material.emissiveIntensity = 0.3 + 1.8 * hurt + (this.attacking ? 0.55 : 0);
            return;
        }

        if (!this.torso && this.legs.length) {
            this.legs.forEach((leg, index) => {
                leg.rotation.y = Math.sin(this.stride + index * Math.PI) * .32 * this.pace;
            });
            this.body.rotation.x = Math.max(0, 1 - this.hitTime / .3) * -.23;
            if (this.lungeTime < .4) this.body.rotation.x -= .12 * Math.sin(this.lungeTime * Math.PI * 5);
            return;
        }
        if (!this.torso || !this.equipment) {
            this.body.rotation.x = Math.max(0, 1 - this.hitTime / 0.3) * -0.07;
            return;
        }
        const bow = this.equipment.left === 'bow' || this.equipment.left === 'longbow';
        const tension = drawing && bow ? 1 : 0;
        this.bowTension += (tension - this.bowTension) * (1 - Math.exp(-dt * (tension ? 9 : 32)));
        this.bodySurface!.visible = !firstPerson;
        this.armor!.visible = !firstPerson && !!this.equipment.armor;
        const swing = Math.sin(this.stride) * this.pace;
        const bob = 0.014 * Math.sin(this.elapsed * 3) + 0.04 * Math.abs(swing);
        this.torso!.position.y = 0.92 + (pose ? 0 : bob);

        if (!pose) this.torso!.rotation.y = 0;
        for (const [i, side] of sides.entries()) {
            const step = side * swing;
            this.legs[i].rotation.x = step * 0.45;
            this.knees[i].rotation.x = -Math.max(0, step) * 0.58;
            if (pose && i) continue;
            const hand = this.elbows[i].getObjectByName('hand')!;
            const equipped = i ? this.equipment.right : this.equipment.left;
            for (const part of hand.children) {
                if (part.name && part.name !== 'fingers') part.visible = part.name === equipped;
            }
            if (bow) continue;
            this.arms[i].rotation.set(0.8 - 0.2 * step, 0, side * 0.06);
            this.elbows[i].rotation.x = 0.52 + 0.1 * Math.abs(step);
            hand.rotation.set(-Math.PI / 2, 0, 0);
        }
        if (bow && !pose) this.drawBow(this.arms[0].getObjectByName(this.equipment.left!)!);
    }

    dispose() {
        this.skeleton?.dispose();
        this.gel?.material.dispose();
        this.root.removeFromParent();
    }
}
