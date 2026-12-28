import * as THREE from 'three/webgpu';
import type { EntityState, Equipment, PhysicsFrame } from './protocol';
import { adventurerModel, hands, cockroachModel, slimeModel, dummyModel, previewDummyModel, bullseyeModel } from './models';

const shadow = new THREE.MeshBasicMaterial({
    color: 0x1e2b27, transparent: true, opacity: 0.26, depthWrite: false,
});
const circle = new THREE.CircleGeometry(1, 32);
const sides = [-1, 1];
const down = new THREE.Vector3(0, -1, 0);
const bladeAxis = new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(1, 0, 0), -Math.PI / 2);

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
    if (weapon) {
        // The guard sits at the grip. Only the striking surface spans the box.
        weapon.position.set(-center.x, length - center.y - surface.position.y, -center.z);
        fingers.position.set(0, 0, 0);
        fingers.scale.setScalar(1);
    } else {
        fingers.position.copy(center).negate();
        fingers.position.y += length;
    }
}

export class Actor {
    readonly root = new THREE.Group();
    readonly target: THREE.Vector3;
    yaw: number;
    readonly body: THREE.Group;
    private readonly shade = new THREE.Mesh(circle, shadow);
    private readonly torso?: THREE.Object3D;
    private readonly arms: THREE.Object3D[] = [];
    private readonly elbows: THREE.Object3D[] = [];
    private readonly knees: THREE.Object3D[] = [];
    private readonly legs: THREE.Object3D[] = [];
    private readonly gel?: THREE.Mesh<THREE.BufferGeometry, THREE.MeshPhysicalMaterial>;
    private readonly core?: THREE.Object3D;
    private equipment?: Equipment;
    preview?: PhysicsFrame | null;
    private bowTension = 0;
    private actionTick = -1;
    private hitTick = -1;
    private punchTime = 1;
    private hitTime = 1;
    private side = -1;
    private stride = 0;
    private pace = 0;
    private elapsed = 0;
    private chasing = false;
    private attacking = false;
    private attackHeight = 1.34;
    private attackYaw = 0;
    private lungeTime = 1;
    readonly height: number;

    constructor(state: EntityState, preview: boolean) {
        this.height = state.body_height;
        this.target = new THREE.Vector3(...state.position);
        this.root.position.copy(this.target);
        this.root.rotation.y = this.yaw = state.yaw;
        const model = state.type === 'dummy' ? (preview ? previewDummyModel : dummyModel) : state.type === 'bullseye' ? bullseyeModel
            : state.type === 'cockroach' ? cockroachModel : state.mob ? slimeModel : adventurerModel;
        this.body = model.clone();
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
        } else if (state.adventurer) {
            this.torso = this.body.getObjectByName('torso')!;
            this.arms = sides.map(side => this.torso!.getObjectByName('arm' + side)!);
            this.legs = sides.map(side => this.body.getObjectByName('leg' + side)!);
            this.elbows = this.arms.map(arm => arm.getObjectByName('elbow')!);
            this.knees = this.legs.map(leg => leg.getObjectByName('knee')!);
        }
    }

    get isAdventurer() { return !!this.torso; }

    apply(state: EntityState, tick: number, preview?: PhysicsFrame | null) {
        this.target.set(...state.position);
        this.yaw = state.yaw;
        this.root.visible = state.hp > 0;
        this.equipment = state.character?.equipment;
        this.preview = preview;
        if (preview !== undefined) {
            // The overlay and the model use the same authoritative snapshot.
            this.root.position.copy(this.target);
            this.root.rotation.y = this.yaw;
        }
        if (preview) this.poseArm(preview);
        else if (this.torso && this.arms[1].parent !== this.torso) this.resetArm();
        this.chasing = !!state.mob?.target_id;
        this.attacking = !!state.mob && !!state.attack && tick - state.attack.tick < 4;
        if (state.last_hit_tick !== null && this.hitTick !== state.last_hit_tick) {
            this.hitTick = state.last_hit_tick;
            if (tick - this.hitTick < 3) this.hitTime = 0;
        }
        const action = state.attack;
        if (action && action.tick !== this.actionTick) {
            this.actionTick = action.tick;
            if (action.kind === 'melee' || action.kind === 'heavy_strike') {
                this.attackHeight = action.height;
                this.attackYaw = action.yaw;
                this.side = this.equipment?.right ? 1 : -this.side;
                if (state.mob) this.lungeTime = (tick - action.tick) / 10;
                else this.punchTime = (tick - action.tick) / 10;
            }
        }
        if (!this.root.visible || (state.last_hit_tick === null && this.root.position.distanceTo(this.target) > 8)) {
            this.root.position.copy(this.target);
            this.punchTime = this.hitTime = this.lungeTime = 1;
        }
    }

    private poseArm(frame: PhysicsFrame) {
        const shoulder = this.arms[1];
        const elbow = this.elbows[1];
        const hand = elbow.getObjectByName('hand')!;
        // Keep the posed arm visible when the first-person camera hides the torso.
        if (shoulder.parent !== this.body) this.body.add(shoulder);
        shoulder.position.copy(this.body.worldToLocal(new THREE.Vector3(...frame.shoulder)));
        this.torso!.rotation.y = Math.atan2(-shoulder.position.z, shoulder.position.x);
        const upper = shoulder.worldToLocal(new THREE.Vector3(...frame.elbow));
        shoulder.quaternion.multiply(new THREE.Quaternion().setFromUnitVectors(down, upper.clone().normalize()));
        elbow.position.y = -upper.length();
        shoulder.getObjectByName('upper')!.scale.y = upper.length() / 0.29;
        const lower = elbow.worldToLocal(new THREE.Vector3(...frame.grip));
        elbow.quaternion.multiply(new THREE.Quaternion().setFromUnitVectors(down, lower.clone().normalize()));
        hand.position.y = -lower.length();
        elbow.getObjectByName('lower')!.scale.y = lower.length() / 0.29;
        const [w, x, y, z] = frame.blade.rotation;
        elbow.getWorldQuaternion(hand.quaternion).invert().multiply(new THREE.Quaternion(x, y, z, w)).multiply(bladeAxis);
        fitWeapon(hand, frame);
    }

    private resetArm() {
        const shoulder = this.arms[1];
        const elbow = this.elbows[1];
        const hand = elbow.getObjectByName('hand')!;
        this.torso!.add(shoulder);
        shoulder.position.set(0.215, 0.423, 0);
        shoulder.getObjectByName('upper')!.scale.y = 1;
        elbow.getObjectByName('lower')!.scale.y = 1;
        elbow.position.y = hand.position.y = -0.29;
        hand.rotation.set(-Math.PI / 2, 0, 0);
        for (const part of hand.children) {
            part.position.set(0, 0, 0);
            part.scale.setScalar(1);
            part.getObjectByName('striking')?.scale.setScalar(1);
        }
    }

    animate(dt: number, speed: number, firstPerson: boolean, drawing: boolean) {
        const preview = this.preview;
        this.body.visible = !firstPerson || this.isAdventurer;
        this.shade.visible = !firstPerson;
        this.elapsed += dt;
        this.punchTime += dt;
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
            this.body.rotation.x = preview === undefined ? Math.max(0, 1 - this.hitTime / 0.3) * -0.07 : 0;
            return;
        }
        const bow = this.equipment.left === 'bow' || this.equipment.left === 'longbow';
        const tension = drawing && bow ? 1 : 0;
        this.bowTension += (tension - this.bowTension) * (1 - Math.exp(-dt * (tension ? 9 : 32)));
        this.torso.getObjectByName('armor')!.visible = !!this.equipment.armor;
        const swing = Math.sin(this.stride) * this.pace;
        const bob = 0.014 * Math.sin(this.elapsed * 3) + 0.04 * Math.abs(swing);
        const t = this.punchTime;
        const reach = t < 0.13 ? 1 - (1 - t / 0.13) ** 3 : Math.max(0, 1 - (t - 0.13) / 0.32) ** 2;
        const slash = this.equipment.right === 'dagger' || this.equipment.right === 'sword';
        const twist = this.side * reach;
        this.torso!.visible = !firstPerson;
        this.torso!.position.y = 0.92 + (preview ? 0 : bob);

        if (!preview) this.torso!.rotation.y = twist * 0.39;
        this.torso!.rotation.x = preview ? 0 : reach * 0.1;
        for (const [i, side] of sides.entries()) {
            const punch = side === this.side ? reach : 0;
            const step = side * swing;
            this.legs[i].rotation.x = step * 0.45 + (firstPerson ? 0.12 : 0);
            this.knees[i].rotation.x = -Math.max(0, step) * 0.58 - (firstPerson ? 0.12 : 0);
            if (preview && i) continue;
            const arm = this.arms[i];
            arm.rotation.set(0.08 - 0.3 * step + 1.35 * punch, -side * 0.1 * punch, side * 0.06);
            this.elbows[i].rotation.x = 0.34 * (1 - punch) + 0.1 * Math.abs(step);
            const hand = firstPerson ? hands[i] : this.elbows[i].getObjectByName('hand')!;
            const equipped = i ? this.equipment.right : this.equipment.left;
            for (const part of hand.children) {
                if (part.name && part.name !== 'fingers') part.visible = part.name === equipped;
            }
            if (bow && !i) {
                const pull = this.bowTension * 0.35;
                const weapon = hand.getObjectByName(equipped!)!;
                const arrow = weapon.getObjectByName('arrow')!;
                arrow.visible = this.bowTension > 0.04;
                arrow.position.z = pull - 0.085;
                for (const sign of sides) {
                    const string = weapon.getObjectByName('string' + sign)!;
                    string.position.set(0, sign * 0.31, 0.24 + pull / 2);
                    string.scale.y = Math.hypot(0.62, pull);
                    string.rotation.x = -sign * Math.atan2(pull, 0.62);
                }
            }
            if (bow) {
                arm.rotation.x = i ? 0.85 - this.bowTension * 0.45 : 1.15;
                this.elbows[i].rotation.x = i ? 0.6 : 0.3;
            }
            if (slash && i && t < .4) {
                const sweep = Math.min(1, t / .2);
                const weight = Math.min(1, t / .045, (.4 - t) / .2);
                const angle = this.yaw - this.attackYaw + (0.9 - sweep * 1.8);
                const height = this.attackHeight - 1.34;
                if (firstPerson) {
                    hand.position.set(.56 * Math.sin(angle), -.31 + height * .32, -.56 * Math.cos(angle));
                    hand.rotation.set(.12, -angle, -Math.PI / 2);
                } else {
                    this.torso!.rotation.y = -angle * .5 * weight;
                    arm.rotation.set((Math.PI / 2 + Math.atan2(height, .8)) * weight, -angle * .5 * weight, 0);
                    this.elbows[i].rotation.x = 0;
                    hand.rotation.set(-Math.PI * weight, 0, 0);
                }
                continue;
            }
            if (!firstPerson) hand.rotation.x = -Math.PI / 2;
            if (firstPerson) {
                hand.position.set(side * (0.29 - 0.21 * punch), -0.32 + 0.16 * punch + bob * 0.42,
                    -0.55 - 0.37 * punch + side * swing * 0.017);
                hand.rotation.set(0.39 + 0.08 * punch, side * (0.33 + 0.04 * punch), side * (0.34 + 0.47 * punch));
                if (bow) {
                    hand.position.set(i ? 0.12 : -0.2, -0.22, i ? -0.68 + this.bowTension * 0.35 : -0.78);
                    hand.rotation.set(0, 0, 0);
                } else if (equipped) {
                    // Keep the guide and the centre of the road visible above the held items.
                    hand.position.x += side * 0.075 * (1 - punch);
                    hand.position.y -= 0.105 * (1 - punch);
                    hand.rotation.set(0.12, side * 0.12, side * 0.12);
                }
            }
        }
    }

    dispose() {
        this.gel?.material.dispose();
        this.root.removeFromParent();
    }
}
