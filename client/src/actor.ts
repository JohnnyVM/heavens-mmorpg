import * as THREE from 'three/webgpu';
import type { BowDraw, EntityState, Motion, PhysicsFrame } from './protocol';
import { createAdventurer, cockroachModel, slimeModel, dummyModel, bullseyeModel } from './models';
import { jointTransforms, type WorldDisplay } from './world-display';

const shadow = new THREE.MeshBasicMaterial({
    color: 0x1e2b27, transparent: true, opacity: 0.26, depthWrite: false,
});
const circle = new THREE.CircleGeometry(1, 32);
const sides = [-1, 1];
const cockroachLegs = ['left_front', 'left_middle', 'left_back', 'right_front', 'right_middle', 'right_back'];

export interface Prediction {
    forward: number;
    strafe: number;
    yaw: number;
    draw: BowDraw | null;
}

export interface Landmarks {
    body: THREE.Vector3;
    grip: THREE.Vector3;
    tip?: THREE.Vector3;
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
    private readonly joints: THREE.Object3D[] = [];
    private readonly hands: THREE.Object3D[] = [];
    private readonly gel?: THREE.Mesh<THREE.BufferGeometry, THREE.MeshPhysicalMaterial>;
    private readonly core?: THREE.Object3D;
    private state: EntityState;
    private frame: PhysicsFrame | null = null;
    private bow?: THREE.Object3D;
    private confirmed?: Float64Array;
    private sinceSnapshot = 0;
    private prediction?: Prediction;
    private actionTick = -1;
    private hitTick = -1;
    private hitTime = 1;
    private stride = 0;
    private pace = 0;
    private elapsed = 0;
    private chasing = false;
    private attacking = false;
    private lungeTime = 1;
    private pushTick = -1;
    private pushTime = 1;
    private previousStance?: Float64Array;
    private corpseAge = 0;
    private readonly surfaces = new Map<THREE.Mesh, THREE.Material | THREE.Material[]>();
    private readonly fading = new Map<THREE.Material, THREE.Material>();
    readonly height: number;

    constructor(state: EntityState, private readonly display: WorldDisplay) {
        this.state = state;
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
                    this.joints.push(this.body.getObjectByName('leg' + side + i)!);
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
            this.joints.push(this.torso);
            for (const side of sides) {
                const shoulder = this.torso.getObjectByName('arm' + side)!;
                const elbow = shoulder.getObjectByName('elbow')!;
                const hand = elbow.getObjectByName('hand')!;
                this.joints.push(shoulder, elbow, hand);
                this.hands.push(hand);
            }
            for (const side of sides) {
                const leg = this.body.getObjectByName('leg' + side)!;
                this.joints.push(leg, leg.getObjectByName('knee')!);
            }
        }
    }

    get alive() { return this.state.hp > 0; }

    apply(state: EntityState, tick: number, frame: PhysicsFrame | null) {
        const newLife = !this.alive && (state.hp > 0 || state.last_hit_tick !== this.state.last_hit_tick);
        if (newLife) {
            this.restoreMaterials();
            this.body.rotation.set(0, 0, 0);
            this.body.position.y = 0;
            this.pushTick = -1;
            this.body.scale.setScalar(1);
            this.corpseAge = 0;
        }
        // Blend the change of guard on the rig, keeping the confirmed pose
        // available immediately for hitbox overlays and prediction checks.
        this.previousStance = this.frame?.phase === 'Ready' && frame?.phase === 'Ready' &&
            this.state.in_combat !== state.in_combat && !newLife ? this.confirmed : undefined;
        this.state = state;
        this.sinceSnapshot = 0;
        this.prediction = undefined;
        this.target.set(...state.position);
        this.yaw = state.yaw;
        this.root.visible = this.alive;
        if (this.joints.length) {
            this.root.position.copy(this.target);
            this.root.rotation.y = this.yaw;
            if (state.type === 'cockroach') {
                for (const [i, name] of cockroachLegs.entries()) {
                    const leg = state.parts.find(part => part.name === name);
                    this.joints[i].visible = leg?.on_zero !== 'remove' || leg.hp > 0;
                }
            }
            const equipment = state.motion.gear > 0 ? state.character?.change?.target : state.character?.equipment;
            this.bow = undefined;
            if (equipment) {
                for (const [i, hand] of this.hands.entries()) {
                    const equipped = i ? equipment.right : equipment.left;
                    for (const part of hand.children) {
                        part.visible = part.name === 'fingers' || part.name === equipped;
                    }
                }
                if (equipment.left === 'bow' || equipment.left === 'longbow') {
                    this.bow = this.hands[0].getObjectByName(equipment.left);
                }
                // During an equipment change the shared solver moves the hands
                // independently of the previous weapon's striking surface.
                const active = this.bow || state.motion.gear ? null : frame;
                if (this.frame && !active) this.resetWeapon();
                this.frame = active;
                if (active) fitWeapon(this.hands[1], active);
            }
            this.confirmed = this.transforms(state.motion);
            this.setTransforms(this.confirmed);
            if (this.bow) this.drawBow(this.bow, state.motion.draw?.strength ?? 0);
        }
        if (!this.alive || newLife) {
            this.root.position.copy(this.target);
            this.root.rotation.y = this.yaw;
            this.hitTime = this.lungeTime = 1;
            this.pace = 0;
            if (!this.alive) {
                const age = state.last_hit_tick === null ? 3 : (tick - state.last_hit_tick) / 10;
                this.corpseAge = Math.max(this.corpseAge, age);
                return;
            }
        }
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
        const push = state.mob?.push;
        if (push) {
            this.lungeTime = 1;
            if (push.tick !== this.pushTick) {
                this.pushTick = push.tick;
                this.pushTime = (tick - push.tick) / 10;
            }
        }
        if (state.last_hit_tick === null && this.root.position.distanceTo(this.target) > 8) {
            this.root.position.copy(this.target);
            this.hitTime = this.lungeTime = 1;
        }
    }

    private animateCorpse(dt: number, firstPerson: boolean) {
        this.corpseAge += dt;
        this.root.visible = !firstPerson && this.corpseAge < 3;
        if (this.corpseAge >= 3) {
            this.restoreMaterials();
            return;
        }
        const collapse = Math.min(1, this.corpseAge / .32) ** 2;
        if (this.torso) {
            this.body.rotation.x = collapse * Math.PI / 2;
            this.body.position.y = collapse * .18;
        } else if (this.gel) {
            this.body.position.y = 0;
            this.body.scale.set(1 + collapse * .3, 1 - collapse * .65, 1 + collapse * .3);
        } else {
            this.body.scale.y = 1 - collapse * .55;
        }
        if (this.corpseAge < 2 || firstPerson) return;
        if (!this.fading.size) this.prepareFade();
        for (const [original, copy] of this.fading) copy.opacity = original.opacity * (3 - this.corpseAge);
    }

    private prepareFade() {
        // The rig shares material arrays with other actors. Replace each array as a whole.
        const clone = (material: THREE.Material) => {
            let copy = this.fading.get(material);
            if (!copy) {
                copy = material.clone();
                copy.transparent = true;
                copy.depthWrite = false;
                this.fading.set(material, copy);
            }
            return copy;
        };
        const isolate = (part: THREE.Object3D) => {
            if (!(part instanceof THREE.Mesh)) return;
            this.surfaces.set(part, part.material);
            part.material = Array.isArray(part.material) ? part.material.map(clone) : clone(part.material);
            part.castShadow = false;
        };
        this.body.traverse(isolate);
        isolate(this.shade);
    }

    private restoreMaterials() {
        for (const [mesh, material] of this.surfaces) {
            mesh.material = material;
            mesh.castShadow = mesh !== this.shade && !this.state.mob;
        }
        this.surfaces.clear();
        for (const copy of this.fading.values()) copy.dispose();
        this.fading.clear();
    }

    private transforms(motion: Motion) {
        return jointTransforms(this.display, !this.torso, this.state.position, this.yaw, motion,
            !!this.bow, this.frame);
    }

    private setTransforms(transforms: Float64Array) {
        for (const [i, joint] of this.joints.entries()) {
            joint.position.fromArray(transforms, i * 7);
            joint.quaternion.fromArray(transforms, i * 7 + 3);
        }
    }

    private blendStance() {
        if (!this.previousStance || this.sinceSnapshot >= .1) return;
        const weight = 1 - this.sinceSnapshot / .1;
        const position = new THREE.Vector3();
        const rotation = new THREE.Quaternion();
        // The right shoulder, elbow and hand follow the torso and left arm.
        for (let i = 4; i <= 6; i++) {
            const joint = this.joints[i];
            joint.position.lerp(position.fromArray(this.previousStance, i * 7), weight);
            joint.quaternion.slerp(rotation.fromArray(this.previousStance, i * 7 + 3), weight);
        }
    }

    private resetWeapon() {
        for (const part of this.hands[1].children) {
            part.position.set(0, 0, 0);
            part.scale.setScalar(1);
            const surface = part.getObjectByName('striking');
            if (surface) {
                surface.position.set(0, 0, 0);
                surface.scale.setScalar(1);
            }
        }
    }

    private drawBow(weapon: THREE.Object3D, strength: number) {
        const pull = strength * 0.35;
        const arrow = weapon.getObjectByName('arrow')!;
        arrow.visible = strength > 0;
        arrow.position.z = pull - 0.085;
        for (const sign of sides) {
            const string = weapon.getObjectByName('string' + sign)!;
            string.position.set(0, sign * 0.31, 0.24 + pull / 2);
            string.scale.y = Math.hypot(0.62, pull);
            string.rotation.x = -sign * Math.atan2(pull, 0.62);
        }
    }

    // Sample the prediction at the incoming tick, even if the last rendered frame
    // was between ticks. apply() immediately replaces it with the confirmed pose.
    predictedLandmarks(next: EntityState): Landmarks | undefined {
        if (!this.prediction || !next.hp) return;
        const displacement = this.target.distanceTo(new THREE.Vector3(...next.position));
        const travel = next.motion.distance - this.state.motion.distance;
        if (displacement > 8 || travel < 0 || displacement > travel + 0.001) return;
        this.predict(this.prediction, .1);
        return this.landmarks();
    }

    landmarks(): Landmarks | undefined {
        if (!this.torso || !this.alive || !this.root.visible) return;
        const hand = this.hands[1];
        const body = this.torso.localToWorld(new THREE.Vector3(0, .28, 0));
        const grip = hand.getWorldPosition(new THREE.Vector3());
        let tip: THREE.Vector3 | undefined;
        if (this.frame) {
            tip = hand.localToWorld(new THREE.Vector3(0, 2 * this.frame.blade.half[2], 0));
        } else if (this.bow) {
            const arrow = this.bow.getObjectByName('arrow')!;
            if (arrow.visible) tip = arrow.localToWorld(new THREE.Vector3(0, 0, -.395));
        }
        return { body, grip, tip };
    }

    private predict(input: Prediction, seconds: number) {
        const { forward, strafe, yaw } = input;
        const magnitude = Math.hypot(forward, strafe);
        const speed = 4.5 * this.state.movement_scale * Math.min(1, magnitude) * (this.state.slowed ? .5 : 1);
        const travel = speed * seconds;
        const scale = magnitude ? travel / magnitude : 0;
        this.root.position.copy(this.target);
        this.root.position.x += scale * (strafe * Math.cos(yaw) - forward * Math.sin(yaw));
        this.root.position.z -= scale * (forward * Math.cos(yaw) + strafe * Math.sin(yaw));
        // A locked slash follows the shoulder's translation, not a new aim.
        this.root.rotation.y = this.frame && this.frame.phase !== 'Ready' ? this.yaw : yaw;
        const motion = this.state.motion;
        const draw = this.bow && this.state.can_attack ? input.draw : null;
        this.setTransforms(this.transforms({ ...motion, distance: motion.distance + travel, speed, draw }));
        if (this.bow) this.drawBow(this.bow, draw?.strength ?? 0);
    }

    animate(dt: number, firstPerson: boolean, prediction?: Prediction) {
        this.body.visible = !firstPerson || !!this.torso;
        this.shade.visible = !firstPerson;
        if (this.bodySurface && this.armor) {
            this.bodySurface.visible = !firstPerson;
            this.armor.visible = !firstPerson && !!this.state.character?.equipment.armor;
        }
        if (!this.alive) {
            this.animateCorpse(dt, firstPerson);
            return;
        }
        this.elapsed += dt;
        this.sinceSnapshot = Math.min(.1, this.sinceSnapshot + dt);
        this.lungeTime += dt;
        this.pushTime += dt;
        this.hitTime += dt;
        if (!this.joints.length) {
            const blend = this.display.display_blend(dt);
            const position = this.root.position;
            const distance = position.distanceTo(this.target);
            position.set(
                this.display.display_position(position.x, this.target.x, blend),
                this.display.display_position(position.y, this.target.y, blend),
                this.display.display_position(position.z, this.target.z, blend),
            );
            this.root.rotation.y = this.display.display_yaw(this.root.rotation.y, this.yaw, blend);
            const speed = distance * blend / Math.max(dt, 0.001);
            this.pace += (Math.min(1, speed / 3) - this.pace) * (1 - Math.exp(-dt * 10));
            this.stride += dt * (5 + this.pace * 6);
        }
        // The root already includes the server's displacement. Tip the model
        // along the incoming push in its local axes, then settle back on its feet.
        const push = this.state.mob?.push;
        const recoil = push && this.pushTime < .3 ? Math.sin(Math.PI * this.pushTime / .3) : 0;
        if (push && recoil) {
            const [dx, dz] = push.direction;
            const sin = Math.sin(this.root.rotation.y), cos = Math.cos(this.root.rotation.y);
            this.body.rotation.x = .48 * recoil * (dx * sin + dz * cos);
            this.body.rotation.z = .48 * recoil * (dz * sin - dx * cos);
            this.body.position.y = .16 * recoil;
        } else if (this.state.mob) {
            this.body.rotation.set(0, 0, 0);
            this.body.position.y = 0;
        }
        if (this.gel) {
            const phase = (this.stride / (2 * Math.PI)) % 1;
            const lift = 4 * phase * (1 - phase);
            const hurt = Math.max(0, 1 - this.hitTime / 0.28);
            const squash = 0.78 + 0.3 * lift - 0.18 * hurt + .2 * recoil;
            this.body.scale.set(1 / Math.sqrt(squash), squash, 1 / Math.sqrt(squash));
            const jump = this.lungeTime < .2 ? Math.max(0, 1 - this.lungeTime / .2) * .17
                : Math.max(0, Math.sin(Math.PI * Math.min(1, (this.lungeTime - .2) / .2))) * .15;
            if (!recoil) this.body.position.y = this.lungeTime < .4 ? jump : lift * (0.08 + 0.22 * this.pace);
            this.core!.rotation.y = this.elapsed * 1.7;
            this.core!.position.y = 0.235 - 0.03 * Math.sin(phase * 2 * Math.PI);
            this.gel.material.emissive.setHex(this.chasing ? 0xff2351 : 0x94104b);
            this.gel.material.emissiveIntensity = 0.3 + 1.8 * hurt + (this.attacking ? 0.55 : 0);
            return;
        }

        if (!this.torso || !this.state.character) {
            if (recoil) return;
            this.body.rotation.x = Math.max(0, 1 - this.hitTime / 0.3) * -0.07;
            if (this.joints.length && this.lungeTime < .4) {
                this.body.rotation.x -= .12 * Math.sin(this.lungeTime * Math.PI * 5);
            }
            return;
        }
        this.prediction = prediction && this.root.visible && !this.state.adventurer?.dialogue ? prediction : undefined;
        if (this.prediction) {
            this.predict(this.prediction, this.sinceSnapshot);
        } else {
            this.root.position.copy(this.target);
            this.root.rotation.y = this.yaw;
            this.setTransforms(this.confirmed!);
            if (this.bow) this.drawBow(this.bow, this.state.motion.draw?.strength ?? 0);
        }
        this.blendStance();
    }

    dispose() {
        this.restoreMaterials();
        this.skeleton?.dispose();
        this.gel?.material.dispose();
        this.root.removeFromParent();
    }
}
