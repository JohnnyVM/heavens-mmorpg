import * as THREE from 'three/webgpu';
import { equipmentOf, type EntityState, type Motion, type PhysicsFrame } from './protocol';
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
const sparks = new THREE.BufferGeometry();
const streaks: number[] = [];
for (let i = 0; i < 8; i++) {
    const angle = i * Math.PI / 4 + .19;
    for (const radius of [.11, i % 2 ? .18 : .23]) {
        streaks.push(radius * Math.cos(angle), radius * Math.sin(angle), 0);
    }
}
sparks.setAttribute('position', new THREE.Float32BufferAttribute(streaks, 3));
const sparkLight = new THREE.LineBasicMaterial({ color: 0xffdf8b });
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
    private readonly eyes: THREE.Object3D[] = [];
    private readonly impact = new THREE.LineSegments(sparks, sparkLight);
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
    private hitTick = -1;
    private hitTime = 1;
    private stride = 0;
    private pace = 0;
    private elapsed = 0;
    private chasing = false;
    private attacking = false;
    private lungeTime = 1;
    private previousArm?: Float64Array;
    private impactArm?: Float64Array;
    private armElapsed = 0;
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
            const variant = state.type === 'goblin' ? 'goblin' : state.alias === 'weapon-smith' ? 'smith' : 'adventurer';
            const humanoid = createHumanoid(variant);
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
        this.impact.visible = false;
        this.impact.position.y = this.height * .65;
        this.root.add(this.impact);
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

    renderImpact(camera: THREE.Camera, local: boolean) {
        this.impact.visible = !local && this.hitTime < .22;
        if (this.impact.visible) {
            this.impact.quaternion.copy(this.root.quaternion).invert().multiply(camera.quaternion);
            this.impact.scale.setScalar(.55 + this.hitTime * 4);
        }
    }

    apply(state: EntityState, tick: number, frame: PhysicsFrame | null) {
        const newLife = !this.alive && (state.hp > 0 || state.last_hit_tick !== this.state.last_hit_tick);
        if (newLife) {
            this.restoreMaterials();
            this.body.rotation.set(0, 0, 0);
            this.body.position.y = 0;
            this.body.scale.setScalar(1);
            this.corpseAge = 0;
        }
        // Keep the confirmed pose available immediately for prediction checks.
        // Only blend consecutive samples of the same weapon.
        const sameWeapon = this.frame && frame && this.frame.blade.label === frame.blade.label;
        const changingGuard = this.state.in_combat !== state.in_combat;
        const swinging = this.frame?.phase !== 'Ready' || frame?.phase !== 'Ready' || !!frame?.impact;
        const continuous = !newLife && tick === this.poseTick + 1 && sameWeapon;
        if (!continuous || swinging || changingGuard) {
            this.previousArm = continuous ? this.confirmed : undefined;
            this.impactArm = undefined;
            this.armElapsed = 0;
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
                    for (const part of hand.children) {
                        part.visible = part.name === 'fingers' || part.name === equipped;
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
        if (state.last_hit_tick !== null && this.hitTick !== state.last_hit_tick) {
            this.hitTick = state.last_hit_tick;
            if (tick - this.hitTick < 3) this.hitTime = 0;
        }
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
        if (state.mob?.interrupted_at != null) this.lungeTime = 1;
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
            this.body.position.y = collapse * (this.state.type === 'goblin' ? .12 : .18);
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

    private blendArm(dt: number) {
        if (!this.previousArm || !this.frame || !this.confirmed) return;
        this.armElapsed += dt;
        // Ease the last part of recovery into guard over two ticks. The next
        // attack or an equipment change interrupts this presentation blend.
        const settling = this.frame.phase === 'Ready' && !this.impactArm;
        const duration = settling ? 2 * tickSeconds : tickSeconds;
        if (this.armElapsed >= duration) {
            this.previousArm = undefined;
            return;
        }
        let start = this.previousArm;
        let end = this.confirmed;
        let t = this.armElapsed / duration;
        if (this.impactArm && this.frame.impact) {
            const contact = this.frame.impact.fraction;
            if (t < contact) {
                end = this.impactArm;
                t /= contact;
            } else {
                start = this.impactArm;
                t = (t - contact) / (1 - contact);
            }
        } else if (this.frame.phase === 'Ready' || this.frame.phase === 'Preparing') {
            t = THREE.MathUtils.smoothstep(t, 0, 1);
        }
        const position = new THREE.Vector3();
        const from = new THREE.Quaternion();
        const to = new THREE.Quaternion();
        const parent = new THREE.Quaternion();
        const rotation = new THREE.Quaternion();
        // Interpolate each segment in torso space. Blending local wrist rotations
        // alone can send the weapon off course as the elbow changes direction.
        for (let i = 4; i <= 6; i++) {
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
        for (const [i, side] of sides.entries()) {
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
            } else if (i && this.frame) {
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

    animate(dt: number, viewPitch: number | undefined, drawing: boolean, prediction?: Prediction) {
        const firstPerson = viewPitch !== undefined;
        this.body.visible = !firstPerson || !!this.torso;
        this.shade.visible = !firstPerson;
        if (this.bodySurface && this.armor) {
            this.bodySurface.visible = !firstPerson;
            this.armor.visible = !firstPerson && !!this.state.character?.equipment.armor;
        }
        if (!this.alive) {
            this.casting?.update(undefined, false, dt);
            this.animateCorpse(dt, firstPerson);
            return;
        }
        this.elapsed += dt;
        this.sinceSnapshot = Math.min(tickSeconds, this.sinceSnapshot + dt);
        this.lungeTime += dt;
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
        if (this.state.mob) {
            this.body.rotation.set(0, 0, 0);
            this.body.position.y = 0;
        }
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

        if (!this.torso) {
            this.body.rotation.x = Math.max(0, 1 - this.hitTime / 0.3) * -0.07;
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
        this.blendArm(dt);
        if (this.book && !this.state.motion.gear) this.animateBook(dt, drawing, firstPerson);
        if (drawing && this.focus) this.casting ??= new CastingEffect();
        this.casting?.update(this.focus, drawing, dt);
        if (firstPerson && !this.bow && !this.state.motion.gear) this.frameHands(viewPitch);
    }

    dispose() {
        this.casting?.dispose();
        this.restoreMaterials();
        this.skeleton?.dispose();
        this.gel?.material.dispose();
        this.root.removeFromParent();
    }
}
