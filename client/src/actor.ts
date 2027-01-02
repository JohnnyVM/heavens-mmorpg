import * as THREE from 'three/webgpu';
import { equipmentOf, type CombatEvent, type EntityState, type Motion, type PhysicsFrame } from './protocol';
import type { ActorFeedback } from './combat-presentation';
import { ContactEffects } from './contact-effects';
import { bowLengths, createHumanoid, cockroachModel, slimeModel, dummyModel, bullseyeModel } from './models';
import { jointTransforms, type WorldDisplay } from './world-display';
import { eyeHeight } from './camera';
import { CastingEffect } from './magic';

const shadow = new THREE.MeshBasicMaterial({
    color: 0x1e2b27, transparent: true, opacity: 0.26, depthWrite: false,
});
const circle = new THREE.CircleGeometry(1, 32);
const sides = [-1, 1];
const down = new THREE.Vector3(0, -1, 0);
const right = new THREE.Vector3(1, 0, 0);
const up = new THREE.Vector3(0, 1, 0);
const tickSeconds = .1;
const cockroachLegs = ['left_front', 'left_middle', 'left_back', 'right_front', 'right_middle', 'right_back'];

export interface Prediction {
    forward: number;
    strafe: number;
    yaw: number;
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
    const guard = weapon?.userData.guard ?? 0;
    surface.scale.set(2 * width / x, (2 * length - guard) / y, 2 * thickness / z);
    const center = new THREE.Vector3().fromArray(surface.userData.center).multiply(surface.scale);
    // Keep the guard at the grip and fit only the striking surface to the box.
    surface.position.copy(center).negate();
    surface.position.y += length + guard / 2;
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
    private readonly eyes: THREE.Object3D[] = [];
    private readonly effects = new ContactEffects(this.root);
    private readonly hitDirection = new THREE.Vector3(0, 0, 1);
    private hitParts: readonly string[] = [];
    private hitWeight = 0;
    private readonly head?: THREE.Object3D;
    private readonly practicePost?: THREE.Group;
    private readonly bodySurface?: THREE.Object3D;
    private readonly armor?: THREE.Object3D;
    private readonly joints: THREE.Object3D[] = [];
    private readonly hands: THREE.Object3D[] = [];
    private readonly gel?: THREE.Mesh<THREE.BufferGeometry, THREE.MeshPhysicalMaterial>;
    private readonly core?: THREE.Object3D;
    private state: EntityState;
    private frame: PhysicsFrame | null = null;
    private bow?: THREE.Object3D;
    private book?: THREE.Object3D;
    private focus?: THREE.Object3D;
    private casting?: CastingEffect;
    private bookOpen = 0;
    private castTick = -1;
    private confirmed?: Float64Array;
    private sinceSnapshot = 0;
    private prediction?: Prediction;
    private actionTick = -1;
    private hitTime = 1;
    private stride = 0;
    private pace = 0;
    private elapsed = 0;
    private chasing = false;
    private attacking = false;
    private lungeTime = 1;
    private previousArm?: Float64Array;
    private impactArm?: Float64Array;
    private poseTick = -1;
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
            : state.type === 'cockroach' ? cockroachModel
            : state.type === 'guard' || state.type === 'patrol' ? slimeModel : null;
        if (model) {
            this.body = model.clone();
        } else {
            const variant = state.type === 'goblin' ? 'goblin' : state.dialogue_role;
            const humanoid = createHumanoid(variant, state.id);
            this.body = humanoid.model;
            this.skeleton = humanoid.skeleton;
        }
        this.body.traverse(part => {
            if (part instanceof THREE.Mesh) {
                part.castShadow = !state.mob || state.type === 'goblin';
                part.receiveShadow = true;
            }
        });
        this.shade.rotation.x = -Math.PI / 2;
        this.shade.position.y = 0.024;
        const shadeScale = state.type === 'goblin' ? .68 : 1;
        this.shade.scale.set(state.mob ? 0.35 : 0.41, state.mob ? 0.35 : 0.32, 1).multiplyScalar(shadeScale);
        this.root.add(this.shade, this.body);
        if (state.type === 'dummy' || state.type === 'bullseye') {
            // Leave the base fixed while the post bends at the mounting point.
            this.practicePost = new THREE.Group();
            this.practicePost.position.y = .16;
            for (const part of this.body.children.slice(1)) {
                part.position.y -= .16;
                this.practicePost.add(part);
            }
            this.body.add(this.practicePost);
        }
        if (state.type === 'cockroach') {
            for (const side of sides) {
                for (const i of [-1, 0, 1]) {
                    this.joints.push(this.body.getObjectByName('leg' + side + i)!);
                }
            }
        } else if (state.type === 'guard' || state.type === 'patrol') {
            this.gel = this.body.getObjectByName('gel') as THREE.Mesh<THREE.BufferGeometry, THREE.MeshPhysicalMaterial>;
            this.gel.material = this.gel.material.clone();
            this.core = this.body.getObjectByName('core')!;
            this.stride = state.id * 2.4;
        } else if (this.skeleton) {
            this.torso = this.body.getObjectByName('torso')!;
            this.head = this.torso.getObjectByName('head')!;
            for (const side of sides) this.eyes.push(this.torso.getObjectByName('eye' + side)!);
            this.elapsed = state.id % 5;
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
            this.body.position.set(0, 0, 0);
            this.body.scale.setScalar(1);
            this.corpseAge = 0;
            this.hitDirection.set(0, 0, 1);
            this.effects.dispose();
        }
        // Keep the confirmed pose available immediately for prediction checks.
        // Only blend consecutive samples of the same weapon.
        const sameWeapon = this.frame && frame && this.frame.blade.label === frame.blade.label;
        const changingGuard = this.state.in_combat !== state.in_combat;
        const swinging = this.frame?.phase !== 'Ready' || frame?.phase !== 'Ready' || !!frame?.impact;
        const continuous = !newLife && tick === this.poseTick + 1 && sameWeapon;
        const sameTick = !newLife && tick === this.poseTick && sameWeapon && !changingGuard;
        if (!sameTick && (!continuous || swinging || changingGuard)) {
            this.previousArm = continuous ? this.confirmed : undefined;
            this.impactArm = undefined;
        }
        this.poseTick = tick;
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
            const equipment = state.motion.gear > 0 ? state.character?.change?.target : equipmentOf(state);
            this.bow = this.book = this.focus = undefined;
            if (equipment) {
                const disabled = state.type === 'goblin' && !frame && state.parts.some(p => p.name === 'right_arm' && p.hp === 0);
                for (const [i, hand] of this.hands.entries()) {
                    const equipped = i === 0 ? equipment.left : disabled ? null : equipment.right;
                    const relaxed = state.dialogue_role && !equipped && !state.motion.gear && !frame;
                    for (const part of hand.children) {
                        part.visible = part.name === (relaxed ? 'relaxed' : 'fingers') || part.name === equipped;
                    }
                }
                if (equipment.left === 'bow' || equipment.left === 'longbow') {
                    this.bow = this.hands[0].getObjectByName(equipment.left);
                }
                if (equipment.left === 'book' || equipment.left === 'wand') {
                    const channel = this.hands[0].getObjectByName(equipment.left)!;
                    this.focus = channel.getObjectByName('focus');
                    if (equipment.left === 'book') this.book = channel;
                }
                // During an equipment change the shared solver moves the hands
                // independently of the previous weapon's striking surface.
                const active = this.bow || this.book || state.motion.gear ? null : frame;
                if (this.frame && !active) this.resetWeapon();
                this.frame = active;
                if (active) fitWeapon(this.hands[1], active);
            }
            this.confirmed = this.transforms(state.motion);
            // A short strike can hit and finish its return in a single tick.
            // Sample the contact with the same rig as the two confirmed endpoints.
            const impact = this.frame?.impact;
            if (this.previousArm && this.frame && impact) {
                this.impactArm = this.transforms(state.motion, {
                    ...this.frame, shoulder: impact.shoulder, elbow: impact.elbow, grip: impact.grip,
                    blade: { ...this.frame.blade, rotation: impact.rotation },
                });
            }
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
        const action = state.attack;
        const cast = state.adventurer?.spell_draw;
        if (cast && cast.cast_tick !== this.castTick) {
            this.castTick = cast.cast_tick;
            if (tick - cast.cast_tick <= 3) {
                if (this.book) this.bookOpen = 1;
                this.casting ??= new CastingEffect();
                this.casting.cast(action?.tick === cast.cast_tick ? action.kind : 'bolt');
            }
        }
        if (action && action.tick !== this.actionTick) {
            this.actionTick = action.tick;
            if (state.mob && action.kind === 'lunge') this.lungeTime = (tick - action.tick) / 10;
        }
        if (state.mob?.interrupted_at != null && state.mob.interrupted_at < tick) this.lungeTime = 1;
        if (state.last_hit_tick === null && this.root.position.distanceTo(this.target) > 8) {
            this.root.position.copy(this.target);
            this.hitTime = this.lungeTime = 1;
        }
    }

    private react(event: CombatEvent) {
        if (event.result !== 'hit' || !event.amount || event.target_id !== this.state.id) return;
        const direction = this.hitDirection;
        if (event.direction) direction.set(...event.direction);
        else direction.copy(this.target).sub(new THREE.Vector3(...event.origin));
        direction.y = 0;
        if (direction.lengthSq() < .001) direction.set(0, 0, 1);
        direction.normalize().applyAxisAngle(up, -this.root.rotation.y);
        this.hitTime = 0;
        this.hitParts = event.parts;
        this.hitWeight = event.weapon === 'mace' ? 1.3 : event.weapon === 'dagger' ? .7 : 1;
        if (event.killed) this.hitWeight = 1.45;
        if (this.state.mob) this.lungeTime = 1;
    }

    private animateCorpse(dt: number, firstPerson: boolean, reduced: boolean) {
        this.corpseAge += dt;
        this.root.visible = !firstPerson && this.corpseAge < 3;
        if (this.corpseAge >= 3) {
            this.restoreMaterials();
            return;
        }
        const collapse = reduced ? 1 : Math.min(1, this.corpseAge / .32) ** 2;
        const fall = this.hitDirection;
        if (this.torso) {
            this.body.quaternion.setFromAxisAngle(new THREE.Vector3(fall.z, 0, -fall.x), collapse * Math.PI / 2);
            this.body.position.y = collapse * (this.state.type === 'goblin' ? .12 : .18);
        } else if (this.gel) {
            this.body.position.set(fall.x * collapse * .09, 0, fall.z * collapse * .09);
            this.body.scale.set(1 + collapse * .3, 1 - collapse * .65, 1 + collapse * .3);
        } else {
            this.body.rotation.set(fall.z * collapse * .16, 0, -fall.x * collapse * .16);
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
            mesh.castShadow = mesh !== this.shade && (!this.state.mob || this.state.type === 'goblin');
        }
        this.surfaces.clear();
        for (const copy of this.fading.values()) copy.dispose();
        this.fading.clear();
    }

    private transforms(motion: Motion, frame = this.frame) {
        const kind = this.state.type === 'goblin' ? 'goblin' : this.torso ? 'adventurer' : 'cockroach';
        return jointTransforms(this.display, kind, this.state.position, this.yaw, motion,
            !!this.bow, frame);
    }

    private setTransforms(transforms: Float64Array) {
        for (const [i, joint] of this.joints.entries()) {
            joint.position.fromArray(transforms, i * 7);
            joint.quaternion.fromArray(transforms, i * 7 + 3);
        }
    }

    private blendArm(armMs: number, reduced: boolean) {
        if (!this.previousArm || !this.frame || !this.confirmed) return;
        // Ease the last part of recovery into guard over two ticks. The next
        // attack or an equipment change interrupts this presentation blend.
        const settling = this.frame.phase === 'Ready' && !this.impactArm;
        const duration = settling ? 2 * tickSeconds : tickSeconds;
        const elapsed = armMs / 1000;
        if (elapsed > duration || (elapsed === duration && this.frame.impact?.fraction !== 1)) {
            this.previousArm = undefined;
            return;
        }
        let start = this.previousArm;
        let end = this.confirmed;
        let t = elapsed / duration;
        if (this.impactArm && this.frame.impact) {
            const contact = this.frame.impact.fraction;
            if (t < contact) {
                end = this.impactArm;
                t /= contact;
            } else {
                start = this.impactArm;
                t = contact === 1 ? 1 : (t - contact) / (1 - contact);
            }
            if (!reduced) t *= end === this.impactArm ? .8 + .2 * t : 1.2 - .2 * t;
        } else if (this.frame.phase === 'Ready' || this.frame.phase === 'Preparing') {
            t = THREE.MathUtils.smoothstep(t, 0, 1);
        } else if (!reduced && this.frame.phase === 'Swing') {
            t *= .84 + .16 * t;
        } else if (!reduced && this.frame.phase === 'Return') {
            t *= 1.16 - .16 * t;
        }
        const position = new THREE.Vector3();
        const from = new THREE.Quaternion();
        const to = new THREE.Quaternion();
        const parent = new THREE.Quaternion();
        const rotation = new THREE.Quaternion();
        // Interpolate each segment in torso space. Blending local wrist rotations
        // alone can send the weapon off course as the elbow changes direction.
        for (let i = 1; i <= 6; i++) {
            if (i === 4) {
                from.identity();
                to.identity();
                parent.identity();
            }
            const joint = this.joints[i];
            joint.position.fromArray(start, i * 7).lerp(position.fromArray(end, i * 7), t);
            from.multiply(rotation.fromArray(start, i * 7 + 3));
            to.multiply(rotation.fromArray(end, i * 7 + 3));
            rotation.slerpQuaternions(from, to, t);
            joint.quaternion.copy(parent).invert().multiply(rotation);
            parent.copy(rotation);
        }
    }

    private animateBook(dt: number, drawing: boolean, firstPerson: boolean) {
        this.bookOpen = drawing ? Math.min(1, this.bookOpen + dt * 4) : Math.max(0, this.bookOpen - dt * 2.5);
        const open = this.bookOpen;
        const width = .14 + .11 * open;
        const book = this.book!;
        book.position.x = width + .125 * open;
        book.rotation.x = -.72 - .24 * open;
        book.getObjectByName('hinge')!.rotation.y = -Math.PI * open;
        const lift = .14 * Math.sin(Math.PI * open) + .08 * open;
        this.focus!.position.set(-.125 * open, .01, .024 + lift);
        if (firstPerson) return;
        // Hold both edges in front of the torso as the cover swings open.
        for (const [i, side] of sides.entries()) {
            const yaw = side * (.14 - .2 * open);
            this.joints[1 + i * 3].rotation.set(1.05, yaw, 0);
            this.joints[2 + i * 3].rotation.set(.5, 0, 0);
            this.hands[i].rotation.set(-1.55, -yaw, 0);
        }
    }

    private frameHands(pitch: number) {
        // Frame the visible forearms relative to the eye after sampling the rig.
        // The torso still carries the locked yaw, even when the player looks away.
        const tilt = new THREE.Quaternion().setFromAxisAngle(right, pitch);
        const torso = this.torso!;
        const eye = eyeHeight(this.state);
        const scale = eye / eyeHeight();
        const supporting = this.state.motion.left_hand === 'support' && !!this.frame;
        const armed = !!equipmentOf(this.state)?.right;
        const fists = !armed && this.state.motion.left_hand === 'raised';
        const primary = new THREE.Vector3();
        const primaryWrist = new THREE.Quaternion();
        const pommel = new THREE.Vector3();
        // Frame the dominant hand first. The second grip follows that same
        // handle through pitch, recoil and the change to eye-relative space.
        for (const i of [1, 0]) {
            const side = sides[i];
            const shoulder = this.joints[1 + i * 3];
            const elbow = this.joints[2 + i * 3];
            const hand = this.hands[i];
            const forearm = shoulder.quaternion.clone().multiply(elbow.quaternion);
            const wrist = forearm.clone().multiply(hand.quaternion);
            const direction = down.clone().applyQuaternion(forearm);
            const grip = elbow.position.clone().applyQuaternion(shoulder.quaternion)
                .add(shoulder.position).addScaledVector(direction, -hand.position.y);
            if (this.book) {
                const open = this.bookOpen;
                grip.set(side * (.14 + .11 * open), -.23 + .035 * open, -.82);
                wrist.identity();
            } else if (fists) {
                grip.set(side * .205 + (grip.x - side * .17) * .45,
                    -.185 + (grip.y - .48) * .45, -.31 + grip.z * .57);
            } else if (i && this.frame && armed) {
                if (supporting) {
                    pommel.copy(grip).addScaledVector(up.clone().applyQuaternion(wrist), -.115);
                }
                // Follow the shoulder-to-grip travel. The shoulder itself can drop
                // for a low target, so keep its height contribution smaller.
                const lateral = grip.x - .2 * scale;
                grip.x = .14 + lateral * .92;
                // A forward thrust crosses the center of the screen. Keep the
                // grip above the resource bars with the point aimed inward.
                const thrust = this.state.combat.direction === 'thrust'
                    ? THREE.MathUtils.clamp(1 - lateral / .18, 0, 1) : 0;
                grip.x += .25 * thrust;
                grip.z = -.46 + grip.z * .53;
                grip.y = -.25 + (grip.y - shoulder.position.y) * .48 + (shoulder.position.y - .44 * scale) * .18;
                grip.y = Math.max(grip.y, grip.z * .37);
                const blade = up.clone().applyQuaternion(wrist);
                const elevation = Math.atan2(blade.y, Math.hypot(blade.x, blade.z));
                wrist.multiply(new THREE.Quaternion().setFromAxisAngle(right, .24 - .38 * elevation));
                if (thrust) wrist.premultiply(new THREE.Quaternion().setFromAxisAngle(up, .19 * thrust));
                if (supporting) {
                    grip.x += .215;
                    grip.y = Math.max(grip.y + .05, -.205);
                    primary.copy(grip);
                    primaryWrist.copy(wrist);
                }
            } else if (!i && supporting) {
                // A wide cut can take the handle beyond the supporting arm.
                // Let the same reach limit as the shared rig release the hand.
                const support = 1 - THREE.MathUtils.smoothstep(grip.distanceTo(pommel), .06, .23);
                const anchor = primary.addScaledVector(up.clone().applyQuaternion(primaryWrist), -.115);
                grip.set(-.23 + grip.x * .35, -.27 + (grip.y - .35) * .5, -.32 + grip.z * .5)
                    .lerp(anchor, support);
                wrist.slerp(primaryWrist, support);
                direction.set(1, .15, -.62).normalize();
            } else {
                grip.x += side * .23;
                grip.y += torso.position.y - eye + .09;
                grip.z -= .07;
            }
            // Retain elbow motion while leading the sleeve in from below the view.
            direction.add(new THREE.Vector3(-side * .34, .82, -.44)).normalize();
            forearm.setFromUnitVectors(down, direction);
            shoulder.quaternion.copy(tilt);
            elbow.quaternion.copy(forearm);
            hand.quaternion.copy(forearm).invert().multiply(wrist);
            shoulder.position.copy(grip).addScaledVector(direction, hand.position.y)
                .sub(elbow.position).applyQuaternion(tilt);
            shoulder.position.y += eye - torso.position.y;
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
        const length = weapon.name === 'longbow' ? bowLengths.longbow : bowLengths.bow;
        const arrow = weapon.getObjectByName('arrow')!;
        arrow.visible = strength > 0;
        arrow.position.z = pull - .14;
        for (const sign of sides) {
            const string = weapon.getObjectByName('string' + sign)!;
            string.position.set(0, sign * length / 2, .24 + pull / 2);
            string.scale.y = Math.hypot(length, pull);
            string.rotation.x = -sign * Math.atan2(pull, length);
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
        const body = this.torso.localToWorld(new THREE.Vector3(0, this.state.type === 'goblin' ? .19 : .28, 0));
        const grip = hand.getWorldPosition(new THREE.Vector3());
        let tip: THREE.Vector3 | undefined;
        if (this.frame) {
            tip = hand.localToWorld(new THREE.Vector3(0, 2 * this.frame.blade.half[2], 0));
        } else if (this.bow) {
            const arrow = this.bow.getObjectByName('arrow')!;
            if (arrow.visible) tip = arrow.localToWorld(new THREE.Vector3(0, 0, -.4225));
        }
        return { body, grip, tip };
    }

    private predict(input: Prediction, seconds: number) {
        const { forward, strafe, yaw } = input;
        const magnitude = Math.hypot(forward, strafe);
        const speed = 4.5 * this.state.movement_scale * Math.min(1, magnitude);
        const travel = speed * seconds;
        const scale = magnitude ? travel / magnitude : 0;
        this.root.position.copy(this.target);
        this.root.position.x += scale * (strafe * Math.cos(yaw) - forward * Math.sin(yaw));
        this.root.position.z -= scale * (forward * Math.cos(yaw) + strafe * Math.sin(yaw));
        // Keep the locked attack direction while the shoulder moves.
        this.root.rotation.y = this.frame && this.frame.phase !== 'Ready' ? this.yaw : yaw;
        const motion = this.state.motion;
        this.setTransforms(this.transforms({ ...motion, distance: motion.distance + travel, speed }));
        if (this.bow) this.drawBow(this.bow, motion.draw?.strength ?? 0);
    }

    private animateHands(feedback: ActorFeedback) {
        const { recoil, fatigue, reducedMotion } = feedback;
        if (reducedMotion) return;
        const active = this.frame?.phase === 'Swing' || this.frame?.phase === 'Return' ||
            this.frame?.phase === 'Preparing' || this.frame?.phase === 'Guard';
        if (fatigue && !active && !this.bow && !this.book && !this.state.motion.gear) {
            const breath = (.012 + .006 * Math.sin(this.elapsed * 6)) * fatigue;
            this.joints[1].position.y -= breath;
            this.joints[4].position.y -= breath;
        }
        if (!this.frame) return;
        if (this.frame.phase === 'Preparing' && this.previousArm) {
            const anticipation = .025 * Math.sin(Math.PI * Math.min(1, feedback.armMs / 100));
            this.joints[4].position.z += anticipation;
        }
        const contact = this.frame.impact;
        if (recoil && (!contact || feedback.armMs > contact.fraction * tickSeconds * 1000)) {
            const direction = this.state.combat.direction;
            const side = direction?.endsWith('_left') ? -1 : direction?.endsWith('_right') ? 1 : 0;
            this.joints[4].position.z += recoil * .045;
            this.hands[1].rotateX(recoil * (direction?.startsWith('lower') ? -.095 : .095));
            this.hands[1].rotateZ(side * recoil * .11);
        }
    }

    private flinch() {
        const force = this.hitWeight * Math.max(0, 1 - this.hitTime / .24);
        if (!force) return;
        const { x, z } = this.hitDirection;
        const joint = this.hitParts.includes('head') ? this.head!
            : this.hitParts.includes('left_arm') ? this.joints[1]
            : this.hitParts.includes('right_arm') ? this.joints[4]
            : this.hitParts.includes('left_leg') ? this.joints[7]
            : this.hitParts.includes('right_leg') ? this.joints[9]
            : this.torso!;
        joint.rotateX(z * force * .16);
        joint.rotateZ(-x * force * .16);
    }

    animate(dt: number, viewPitch: number | undefined, drawing: boolean, prediction?: Prediction, feedback?: ActorFeedback) {
        const firstPerson = viewPitch !== undefined;
        const reduced = feedback?.reducedMotion ?? false;
        this.hitTime += dt;
        this.effects.update(dt, feedback?.impacts ?? [], reduced);
        for (const event of feedback?.impacts ?? []) this.react(event);
        this.body.visible = !firstPerson || !!this.torso;
        this.shade.visible = !firstPerson;
        if (this.bodySurface && this.armor) {
            this.bodySurface.visible = !firstPerson;
            this.armor.visible = !firstPerson && !!this.state.character?.equipment.armor;
        }
        if (!this.alive && !feedback?.dying) {
            this.casting?.update(undefined, false, dt);
            this.animateCorpse(dt, firstPerson, reduced);
            return;
        }
        this.root.visible = true;
        this.elapsed += dt;
        this.sinceSnapshot = Math.min(tickSeconds, this.sinceSnapshot + dt);
        this.lungeTime += dt;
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
        if (this.state.mob) {
            this.body.rotation.set(0, 0, 0);
            this.body.position.y = 0;
        }
        const hurt = this.hitWeight * Math.max(0, 1 - this.hitTime / .28);
        const force = reduced ? 0 : hurt;
        const { x, z } = this.hitDirection;
        if (this.gel) {
            const phase = (this.stride / (2 * Math.PI)) % 1;
            const lift = 4 * phase * (1 - phase);
            const rebound = force * Math.cos(this.hitTime * 19);
            const squash = 0.78 + 0.3 * lift - 0.18 * rebound;
            this.body.scale.set(1 / Math.sqrt(squash), squash, 1 / Math.sqrt(squash));
            this.body.rotation.set(z * rebound * .24, 0, -x * rebound * .24);
            this.body.position.x = x * rebound * .07;
            this.body.position.z = z * rebound * .07;
            const jump = this.lungeTime < .2 ? Math.max(0, 1 - this.lungeTime / .2) * .17
                : Math.max(0, Math.sin(Math.PI * Math.min(1, (this.lungeTime - .2) / .2))) * .15;
            this.body.position.y = this.lungeTime < .4 ? jump : lift * (0.08 + 0.22 * this.pace);
            this.core!.rotation.y = this.elapsed * 1.7;
            this.core!.position.y = 0.235 - 0.03 * Math.sin(phase * 2 * Math.PI);
            this.gel.material.emissive.setHex(this.chasing ? 0xff2351 : 0x94104b);
            this.gel.material.emissiveIntensity = 0.3 + 1.8 * hurt + (this.attacking ? 0.55 : 0);
            return;
        }

        if (this.practicePost) {
            const bend = force * .13 * Math.cos(this.hitTime * 23);
            this.practicePost.rotation.set(z * bend, 0, -x * bend);
            return;
        }
        if (!this.torso) {
            this.body.rotation.set(z * force * .24, x * force * .18, -x * force * .24);
            if (this.joints.length) {
                this.setTransforms(this.confirmed!);
                for (const [i, joint] of this.joints.entries()) {
                    const buckle = this.hitParts.includes(cockroachLegs[i]) ? .5 : .22;
                    joint.rotateZ((i < 3 ? 1 : -1) * force * buckle);
                }
            }
            if (this.joints.length && this.lungeTime < .4) {
                this.body.rotation.x -= .12 * Math.sin(this.lungeTime * Math.PI * 5);
            }
            return;
        }
        // Evade follows a server-selected direction for two ticks, independent
        // of subsequent movement input. Predicting ordinary walking would drift.
        this.prediction = prediction && this.root.visible && !this.state.adventurer?.dialogue &&
            this.state.combat.phase !== 'evade' ? prediction : undefined;
        if (this.prediction) {
            this.predict(this.prediction, this.sinceSnapshot);
        } else {
            this.root.position.copy(this.target);
            this.root.rotation.y = this.yaw;
            this.setTransforms(this.confirmed!);
            if (this.bow) this.drawBow(this.bow, this.state.motion.draw?.strength ?? 0);
        }
        const blink = Math.max(0, 1 - Math.abs(this.elapsed % 4.3 - .08) / .08);
        for (const eye of this.eyes) eye.scale.y = 1 - .92 * blink;
        this.blendArm(feedback?.armMs ?? tickSeconds * 1000, reduced);
        if (this.book && !this.state.motion.gear) this.animateBook(dt, drawing, firstPerson);
        if (drawing && this.focus) this.casting ??= new CastingEffect();
        this.casting?.update(this.focus, drawing, dt);
        if (feedback) this.animateHands(feedback);
        if (firstPerson && !this.bow && !this.state.motion.gear) this.frameHands(viewPitch);
        this.head?.quaternion.identity();
        if (!firstPerson && !reduced) this.flinch();
        if (this.frame) {
            const swinging = this.frame.phase === 'Swing' || (!!this.frame.impact &&
                (feedback?.armMs ?? 0) <= this.frame.impact.fraction * tickSeconds * 1000);
            this.effects.blade(this.hands[1], 2 * this.frame.blade.half[2], swinging, reduced);
        }
    }

    dispose() {
        this.effects.dispose();
        this.casting?.dispose();
        this.restoreMaterials();
        this.skeleton?.dispose();
        this.gel?.material.dispose();
        this.root.removeFromParent();
    }
}
