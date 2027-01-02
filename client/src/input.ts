import { equipmentOf, type CombatInput, type Direction, type EntityState, type Gear } from './protocol';
import { recognizeSpell } from './gestures';
import { keymap } from './keymap';

const keys = new Set(['KeyW', 'KeyA', 'KeyS', 'KeyD', 'ShiftLeft', 'KeyQ', 'KeyE', 'KeyC', 'KeyR', 'Tab', 'Space']);
const TOUCH_LOOK_SPEED = 2.5; // Radians per second at full deflection.
const DOUBLE_TAP_MS = 250;
const HOLD_MS = 300;

interface TouchControls {
    stick: HTMLElement;
    thumb: HTMLElement;
    look: HTMLElement;
    lookThumb: HTMLElement;
    drawZone: HTMLElement;
    evade: HTMLElement;
    spell: HTMLElement;
}

export class Input {
    private readonly keys = new Set<string>();
    private points: [number, number][] = [];
    private pointer: [number, number] = [0, 0];
    private readonly ink: CanvasRenderingContext2D;
    private drawStarted = 0;
    private drawStartedAt = 0;
    private movedDuringDraw = false;
    private drawTimer: number | undefined;
    private touchEnabled = false;
    private stickPointer: number | null = null;
    private lookPointer: number | null = null;
    private actionPointer: number | null = null;
    private held: 'bow' | 'melee' | 'spell' | 'guard' | null = null;
    private holdTimer: number | undefined;
    private pendingTap: { timer: number; direction: Direction | null; yaw: number; height: number } | null = null;
    private touchStrike: 'tap' | 'swipe' | 'disabled' | null = null;
    private lastRefresh = 0;
    private selection: [number, number] = [0, 0];
    private focusTimer: number | undefined;
    private spellSelected = false;
    private touchForward = 0;
    private touchStrafe = 0;
    private touchLookX = 0;
    private touchLookY = 0;
    private combatEnabled = false;
    private canEnter = false;
    bow = false;
    private weapon: Gear | null = null;
    private canEvade = false;
    private canStrike = false;
    private canCast = false;
    private lunges = false;
    direction: Direction = 'punch';
    yaw = 0;
    pitch = 0;

    constructor(private readonly canvas: HTMLCanvasElement, onCameraToggle: () => void,
        private readonly gesture: HTMLCanvasElement, private readonly act: (action: CombatInput) => void,
        private readonly touch: TouchControls,
        private readonly strikeHeight: () => number,
        private readonly target: (action: 'cycle' | 'clear' | 'pick', point?: [number, number]) => void) {
        this.ink = gesture.getContext('2d')!;
        this.ink.strokeStyle = '#b6edff';
        this.ink.lineWidth = 4;
        this.ink.lineCap = 'round';
        canvas.tabIndex = 0;
        this.bindTouch();
        canvas.addEventListener('pointerdown', event => {
            if (event.pointerType === 'touch') {
                if (this.touchEnabled && this.canStrike && !this.bow) this.target('pick', [event.clientX, event.clientY]);
                return;
            }
            this.focus();
            if (event.button === 2) this.begin(this.bow ? 'bow' : 'spell', event);
            if (this.locked && event.button === 0) this.begin('melee', event);
        });
        canvas.addEventListener('contextmenu', event => event.preventDefault());
        window.addEventListener('pointerup', event => {
            if (event.pointerType === 'touch') return;
            if (event.button === 2 && (this.drawing || this.drawingBow)) this.release();
            if (event.button === 0 && this.held === 'melee' && !this.keys.has('Space')) this.release();
        });
        window.addEventListener('pointercancel', event => {
            if (event.pointerType !== 'touch') this.cancelAction();
        });
        canvas.addEventListener('click', event => {
            if (!this.touchEnabled && event.pointerType !== 'touch' && !this.held) void this.lockPointer();
        });
        window.addEventListener('keydown', event => {
            if (!this.active || !keys.has(event.code)) return;
            if (event.code === 'Tab' && (!this.canStrike || this.bow || this.lunges)) return;
            event.preventDefault();
            if (event.repeat) return;
            this.keys.add(event.code);
            if (this.drawing && (this.forward || this.strafe)) this.movedDuringDraw = true;
            if (event.code === 'KeyC') onCameraToggle();
            if (event.code === 'KeyE') this.interact();
            if (event.code === 'KeyR') this.thrust();
            if (event.code === 'KeyQ') this.guard(true);
            if (event.code === 'ShiftLeft' || (this.fast && ['KeyA', 'KeyD', 'KeyS'].includes(event.code))) {
                this.evade();
            }
            if (event.code === 'Space' && !this.locked) this.begin('melee');
            if (event.code === 'Tab') {
                this.focusTimer = window.setTimeout(() => {
                    this.target('clear');
                    this.focusTimer = undefined;
                }, 300);
            }
        });
        window.addEventListener('keyup', event => {
            if (!this.keys.delete(event.code)) return;
            if (event.code === 'KeyQ') this.guard(false);
            if (event.code === 'Space' && this.held === 'melee') this.release();
            if (event.code === 'Tab' && this.focusTimer !== undefined) {
                window.clearTimeout(this.focusTimer);
                this.focusTimer = undefined;
                this.target('cycle');
            }
        });
        const clear = () => this.reset(this.yaw, this.pitch);
        window.addEventListener('blur', clear);
        canvas.addEventListener('blur', clear);
        document.addEventListener('visibilitychange', clear);
        document.addEventListener('pointerlockchange', clear);
        document.addEventListener('pointermove', event => {
            if (event.pointerType === 'touch') return;
            if (this.drawing) {
                const dx = this.locked ? event.movementX : event.clientX - this.pointer[0];
                const dy = this.locked ? event.movementY : event.clientY - this.pointer[1];
                this.pointer = [event.clientX, event.clientY];
                this.draw(dx, dy);
                return;
            }
            if (this.held === 'melee') {
                this.selectDirection(event.movementX, event.movementY);
                return;
            }
            // Drag to look without pointer lock. A drawn bow always accepts aim.
            if (!this.locked && !(this.active && ((event.buttons & 1) || this.held === 'bow'))) return;
            this.look(event.movementX, event.movementY, 0.002);
        });
    }

    setTouchEnabled(enabled: boolean): void {
        if (enabled === this.touchEnabled) return;
        this.touchEnabled = enabled;
        this.canvas.classList.toggle('touch-view', enabled);
        if (!enabled) this.reset(this.yaw, this.pitch);
    }

    setCombatState(enabled: boolean, player?: EntityState): void {
        const equipment = player && equipmentOf(player);
        const weapon = equipment?.right ?? null;
        const canStrike = enabled && !!player?.can_attack && weapon !== 'book';
        const canCast = enabled && (equipment?.left === 'book' || equipment?.left === 'wand');
        if (!enabled || weapon !== this.weapon || (!canStrike && !this.drawing) || (!canCast && this.drawing)) {
            this.cancelAction();
        }
        if (weapon !== this.weapon) {
            this.direction = weapon === 'dagger' ? 'thrust' : weapon === 'sword' || weapon === 'mace' ? 'overhead' : 'punch';
            this.weapon = weapon;
        }
        this.combatEnabled = enabled;
        this.canEnter = !!player?.adventurer?.can_enter;
        this.canStrike = canStrike;
        this.canCast = canCast;
        this.canEvade = enabled && !!player?.character && player.movement_scale > 0;
        this.lunges = !!player?.mob && player.type !== 'goblin';
        this.bow = equipment?.left === 'bow' || equipment?.left === 'longbow';
        if (!canStrike || this.bow) this.target('clear');
        this.touch.evade.hidden = !this.canEvade;
        this.touch.spell.hidden = !canCast || !canStrike;
        if (this.touch.spell.hidden) this.selectSpell(false);
        this.touch.drawZone.hidden = !canStrike && !canCast;
        const label = this.bow ? 'Hold to draw bow' : this.spellSelected || !canStrike ? 'Draw a spell' : 'Melee gestures';
        if (this.touch.drawZone.getAttribute('aria-label') !== label) this.touch.drawZone.setAttribute('aria-label', label);
    }

    private get canThrust(): boolean { return this.weapon === 'sword' || this.weapon === 'dagger'; }
    private get canGuard(): boolean { return this.canStrike && (this.canThrust || this.weapon === 'mace'); }
    get drawing(): boolean { return this.held === 'spell'; }
    get meleeDirection(): Direction | null { return this.canGuard && !this.lunges ? this.direction : null; }
    get preparing(): boolean { return this.held === 'melee' && this.touchStrike !== 'disabled'; }
    get drawingBow(): boolean { return this.held === 'bow'; }

    update(dt: number): void {
        this.look(this.touchLookX, this.touchLookY, dt * TOUCH_LOOK_SPEED);
    }

    refresh(): void {
        if (performance.now() - this.lastRefresh < 90) return;
        if (this.held === 'bow') this.sendBow('aim');
        if (this.preparing && !this.lunges) this.sendMelee('prepare');
        if (this.held === 'guard') this.sendGuard(true);
    }

    interact(): void {
        if (this.combatEnabled && (!this.held || this.held === 'guard')) {
            this.clearTap();
            this.act({ type: this.canEnter ? 'enter' : 'talk', yaw: this.yaw });
        }
    }

    get practiceHint(): string {
        if (this.drawing || this.spellSelected) return '';
        if (this.canCast && this.weapon === 'book') {
            return this.touchEnabled
                ? 'Stand still and swipe up in the attack zone to cast Bolt. Open Menu → Inventory to equip the dagger or bow.'
                : 'Stand still and draw upward with right click to cast Bolt. Press I to equip the dagger or bow.';
        }
        if (!this.canStrike) return '';
        if (this.bow) {
            return this.touchEnabled
                ? 'Hold the attack zone to draw. Aim with the right stick and release to shoot.'
                : 'Hold right click to draw the bow. Aim and release to shoot.';
        }
        if (this.touchEnabled) {
            if (!this.canGuard) return 'Tap the attack zone to punch.';
            const hints = ['Swipe in the attack zone.'];
            if (keymap.tap === 'strike') hints.push('Tap to strike.');
            if (this.canThrust && keymap.doubleTap === 'thrust') hints.push('Double-tap to thrust.');
            if (keymap.hold === 'guard') hints.push('Hold still to guard.');
            return hints.join(' ');
        }
        const button = this.locked ? 'left click' : 'Space';
        if (!this.canGuard) return this.locked ? 'Left click to punch.' : 'Press Space to punch.';
        return 'Hold ' + button + ' and move the mouse to choose a cut. Release to strike.' +
            (this.canThrust ? ' Press R to thrust.' : '');
    }

    private sendMelee(action: 'prepare' | 'release'): void {
        this.lastRefresh = performance.now();
        this.act({ type: 'melee', action, direction: this.direction, yaw: this.yaw, height: this.strikeHeight() });
    }

    private sendBow(action: 'start' | 'aim' | 'release'): void {
        this.lastRefresh = performance.now();
        this.act({ type: 'bow', action, yaw: this.yaw, pitch: this.pitch });
    }

    private selectDirection(dx: number, dy: number): void {
        if (this.lunges || !this.canGuard) return;
        this.selection[0] += dx;
        this.selection[1] += dy;
        const [x, y] = this.selection;
        if (Math.hypot(x, y) < 10) return;
        this.selection = [0, 0];
        // The markers sit at 0°, ±60° and ±135° from up. Split the space
        // between adjacent markers at their angular midpoints.
        const angle = Math.atan2(Math.abs(x), -y) * 180 / Math.PI;
        const left = x < 0 || (x === 0 && this.direction === 'lower_left');
        const sector = angle < 30 ? 'overhead'
            : angle < 97.5 ? (left ? 'upper_left' : 'upper_right')
            : left ? 'lower_left' : 'lower_right';
        const preparing = this.preparing;
        let direction: Direction | null = sector;
        if (this.actionPointer !== null) {
            window.clearTimeout(this.holdTimer);
            this.flushTap();
            direction = this.boundDirection(keymap[sector]);
            if (!direction) {
                if (preparing) this.act({ type: 'melee', action: 'cancel' });
                this.touchStrike = 'disabled';
                return;
            }
            this.touchStrike = 'swipe';
        }
        if (preparing && direction === this.direction) return;
        this.direction = direction;
        this.sendMelee('prepare');
    }

    private thrust(): void {
        if (this.drawingBow) {
            this.cancelAction();
            return;
        }
        if (!this.canStrike || !this.canThrust) return;
        this.cancelAction();
        this.direction = 'thrust';
        this.sendMelee('release');
    }

    private sendGuard(active: boolean): void {
        this.lastRefresh = performance.now();
        this.held = active ? 'guard' : null;
        this.act({ type: 'guard', active });
    }

    private guard(active: boolean): void {
        if (active && this.canGuard && this.held !== 'guard') {
            this.cancelAction();
            this.sendGuard(true);
        } else if (!active && this.held === 'guard') {
            this.cancelAction();
        }
    }

    private evade(): void {
        if (!this.canEvade) return;
        const direction = this.forward < 0 && -this.forward >= Math.abs(this.strafe) ? 'back'
            : this.strafe < 0 ? 'left' : this.strafe > 0 ? 'right' : null;
        if (!direction) return;
        this.cancelAction();
        this.act({ type: 'evade', direction });
    }

    private begin(kind: 'melee' | 'bow' | 'spell', event?: PointerEvent): void {
        if ((this.held && this.held !== 'guard') ||
            (kind === 'spell' ? !this.canCast : !this.canStrike || (kind === 'bow') !== this.bow)) return;
        if (this.held === 'guard') this.cancelAction();
        if (kind === 'melee' && event?.pointerType === 'touch' && this.canGuard) this.startTouchMelee();
        else this.clearTap();
        this.held = kind;
        this.selection = [0, 0];
        if (kind === 'spell' && event) this.startDrawing(event);
        if (kind === 'bow') {
            this.target('clear');
            this.sendBow('start');
        }
        if (kind === 'melee' && !this.lunges) this.sendMelee('prepare');
    }

    private release(): void {
        if (this.held === 'bow') this.sendBow('release');
        if (this.held === 'melee') {
            if (this.lunges) this.act({ type: 'lunge', yaw: this.yaw });
            else this.sendMelee('release');
        }
        if (this.drawing) this.finishDrawing();
        this.clearAction();
    }

    private cancelAction(): void {
        this.clearTap();
        if (this.held === 'guard') this.sendGuard(false);
        if (this.held === 'bow') this.act({ type: 'bow', action: 'cancel' });
        if (this.preparing && !this.lunges) this.act({ type: 'melee', action: 'cancel' });
        this.clearAction();
    }

    private clearAction(): void {
        this.held = null;
        window.clearTimeout(this.holdTimer);
        this.touchStrike = null;
        const id = this.actionPointer;
        this.actionPointer = null;
        if (id !== null && this.touch.drawZone.hasPointerCapture(id)) this.touch.drawZone.releasePointerCapture(id);
        window.clearTimeout(this.drawTimer);
        this.drawTimer = undefined;
        this.gesture.hidden = true;
        this.points = [];
        if (this.spellSelected) this.selectSpell(false);
    }

    private selectSpell(selected: boolean): void {
        if (this.spellSelected === selected) return;
        this.spellSelected = selected;
        this.touch.spell.setAttribute('aria-pressed', String(selected));
    }

    exhausted(player: EntityState): void {
        // A release can fail just before the player starts another action.
        // Only interrupt the held action that the server actually stopped.
        const last = player.adventurer?.last_action;
        if (last?.action === 'ranged' && this.drawingBow && !player.motion.draw) this.clearAction();
        if (last?.action === 'guard' && player.combat.guard_since === null && this.held === 'guard') this.clearAction();
    }

    private boundDirection(action: typeof keymap.tap): Direction | null {
        if (action === 'none' || (action === 'thrust' && !this.canThrust)) return null;
        return action === 'strike' ? this.direction : action;
    }

    private clearTap(): void {
        window.clearTimeout(this.pendingTap?.timer);
        this.pendingTap = null;
    }

    private flushTap(): void {
        const tap = this.pendingTap;
        this.clearTap();
        if (!tap?.direction) return;
        const { direction, yaw, height } = tap;
        this.direction = direction;
        this.act({ type: 'melee', action: 'release', direction, yaw, height });
    }

    private startTouchMelee(): void {
        // Wait for the second contact to become a tap, swipe or hold.
        window.clearTimeout(this.pendingTap?.timer);
        this.touchStrike = 'tap';
        this.holdTimer = window.setTimeout(() => {
            this.flushTap();
            this.touchStrike = null;
            if (keymap.hold === 'none') this.cancelAction();
            if (keymap.hold === 'guard') {
                // Keep capture until lift, even if the finger moves after guarding.
                this.act({ type: 'melee', action: 'cancel' });
                this.sendGuard(true);
            }
        }, HOLD_MS);
    }

    private finishTouchMelee(): void {
        if (this.held === 'guard' || this.touchStrike === 'disabled') {
            this.cancelAction();
            return;
        }
        if (this.touchStrike !== 'tap') {
            this.release();
            return;
        }
        const direction = this.boundDirection(this.pendingTap ? keymap.doubleTap : keymap.tap);
        if (!this.pendingTap && this.boundDirection(keymap.doubleTap)) {
            // End preparation now, but keep the aim at lift until the double-tap window closes.
            this.cancelAction();
            this.pendingTap = {
                timer: window.setTimeout(() => this.flushTap(), DOUBLE_TAP_MS),
                direction, yaw: this.yaw, height: this.strikeHeight(),
            };
        } else if (!direction) {
            this.cancelAction();
        } else if (this.pendingTap && keymap.doubleTap === 'thrust') {
            this.thrust();
        } else {
            this.clearTap();
            this.direction = direction;
            this.release();
        }
    }

    private bindTouch(): void {
        const { stick, look, drawZone } = this.touch;
        stick.addEventListener('pointerdown', event => {
            if (!this.touchEnabled || event.pointerType !== 'touch' || this.stickPointer !== null) return;
            this.stickPointer = event.pointerId;
            stick.setPointerCapture(event.pointerId);
            this.moveStick(event);
        });
        stick.addEventListener('pointermove', event => {
            if (event.pointerId === this.stickPointer) this.moveStick(event);
        });
        const endStick = (event: PointerEvent) => {
            if (event.pointerId === this.stickPointer) this.clearStick();
        };
        stick.addEventListener('pointerup', endStick);
        stick.addEventListener('pointercancel', endStick);
        stick.addEventListener('lostpointercapture', endStick);

        look.addEventListener('pointerdown', event => {
            if (!this.touchEnabled || event.pointerType !== 'touch' || this.lookPointer !== null) return;
            this.lookPointer = event.pointerId;
            look.setPointerCapture(event.pointerId);
            this.moveLook(event);
        });
        look.addEventListener('pointermove', event => {
            if (event.pointerId === this.lookPointer) this.moveLook(event);
        });
        const endLook = (event: PointerEvent) => {
            if (event.pointerId === this.lookPointer) this.clearLook();
        };
        look.addEventListener('pointerup', endLook);
        look.addEventListener('pointercancel', endLook);
        look.addEventListener('lostpointercapture', endLook);

        // The zone owns these touches. Native gestures can swallow the next menu tap,
        // and a synthetic mouse press after lift blurs the canvas and clears pending taps.
        drawZone.addEventListener('touchstart', event => event.preventDefault(), { passive: false });
        drawZone.addEventListener('pointerdown', event => {
            if (!this.touchEnabled || event.pointerType !== 'touch' || this.held) return;
            this.begin(this.bow ? 'bow' : this.spellSelected || !this.canStrike ? 'spell' : 'melee', event);
            if (!this.held) return;
            this.actionPointer = event.pointerId;
            drawZone.setPointerCapture(event.pointerId);
            this.pointer = [event.clientX, event.clientY];
        });
        drawZone.addEventListener('pointermove', event => {
            if (event.pointerId !== this.actionPointer) return;
            const dx = event.clientX - this.pointer[0];
            const dy = event.clientY - this.pointer[1];
            this.pointer = [event.clientX, event.clientY];
            if (this.drawing) {
                const scale = this.gesture.width / drawZone.getBoundingClientRect().width;
                this.draw(dx * scale, dy * scale);
            } else if (this.held === 'melee') this.selectDirection(dx, dy);
        });
        drawZone.addEventListener('pointerup', event => {
            if (event.pointerId !== this.actionPointer) return;
            if (this.held === 'melee') this.selectDirection(event.clientX - this.pointer[0], event.clientY - this.pointer[1]);
            const rect = drawZone.getBoundingClientRect();
            if (this.held === 'melee' || this.held === 'guard') this.finishTouchMelee();
            else if (this.drawingBow && (event.clientX < rect.left || event.clientX > rect.right ||
                event.clientY < rect.top || event.clientY > rect.bottom)) this.cancelAction();
            else this.release();
        });
        const cancel = (event: PointerEvent) => {
            if (event.pointerId === this.actionPointer) this.cancelAction();
        };
        drawZone.addEventListener('pointercancel', cancel);
        drawZone.addEventListener('lostpointercapture', cancel);

        const { evade, spell } = this.touch;
        for (const [button, action] of [
            [evade, () => this.evade()],
            [spell, () => { this.clearTap(); this.selectSpell(!this.spellSelected); }],
        ] as const) {
            button.addEventListener('pointerdown', event => {
                event.preventDefault();
                if (this.touchEnabled) action();
            });
        }
    }

    private moveLook(event: PointerEvent): void {
        const { look, lookThumb } = this.touch;
        const rect = look.getBoundingClientRect();
        const x = event.clientX - rect.left - rect.width / 2;
        const y = event.clientY - rect.top - rect.height / 2;
        const travel = (rect.width - lookThumb.offsetWidth) / 2;
        const distance = Math.hypot(x, y);
        const factor = Math.min(1, travel / Math.max(1, distance));
        lookThumb.style.transform = `translate(${x * factor}px, ${y * factor}px)`;
        const deadZone = travel * 0.15;
        const strength = Math.min(1, Math.max(0, (distance - deadZone) / (travel - deadZone)));
        this.touchLookX = strength ? x / distance * strength : 0;
        this.touchLookY = strength ? y / distance * strength : 0;
    }

    private moveStick(event: PointerEvent): void {
        const { left, top, width, height } = this.touch.stick.getBoundingClientRect();
        const radius = width / 2;
        const dx = event.clientX - left - radius;
        const dy = event.clientY - top - height / 2;
        const distance = Math.hypot(dx, dy);
        const travel = (width - this.touch.thumb.offsetWidth) / 2;
        const visual = travel / Math.max(distance, travel);
        this.touch.thumb.style.transform = `translate(${dx * visual}px, ${dy * visual}px)`;
        const deadZone = travel * 0.15;
        const strength = Math.min(1, Math.max(0, (distance - deadZone) / (travel - deadZone)));
        this.touchForward = strength ? -dy / distance * strength : 0;
        this.touchStrafe = strength ? dx / distance * strength : 0;
        if (this.drawing && strength) this.movedDuringDraw = true;
    }

    private clearStick(): void {
        const id = this.stickPointer;
        this.stickPointer = null;
        this.touchForward = this.touchStrafe = 0;
        this.touch.thumb.style.transform = '';
        if (id !== null && this.touch.stick.hasPointerCapture(id)) this.touch.stick.releasePointerCapture(id);
    }

    private clearLook(): void {
        const id = this.lookPointer;
        this.lookPointer = null;
        this.touchLookX = this.touchLookY = 0;
        this.touch.lookThumb.style.transform = '';
        if (id !== null && this.touch.look.hasPointerCapture(id)) this.touch.look.releasePointerCapture(id);
    }

    private look(dx: number, dy: number, sensitivity: number): void {
        this.yaw = (this.yaw - dx * sensitivity) % (2 * Math.PI);
        this.pitch = Math.max(-1.5, Math.min(1.5, this.pitch - dy * sensitivity));
    }

    private startDrawing(event: PointerEvent): void {
        this.drawStarted = performance.now();
        this.drawStartedAt = Date.now();
        this.movedDuringDraw = !!(this.forward || this.strafe);
        window.clearTimeout(this.drawTimer);
        this.drawTimer = window.setTimeout(() => this.cancelAction(), 3000);
        this.pointer = [event.clientX, event.clientY];
        this.points = [[0, 0]];
        this.ink.clearRect(0, 0, 360, 360);
        this.ink.beginPath();
        this.ink.moveTo(180, 180);
        this.gesture.hidden = false;
    }

    private finishDrawing(): void {
        const duration = Math.round(performance.now() - this.drawStarted);
        if (!this.canCast || this.movedDuringDraw || this.points.length < 2 || duration > 3000) return;
        const gesture = recognizeSpell(this.points);
        if (!gesture) return;
        const { yaw, pitch } = this;
        const data = { draw_started_at_ms: this.drawStartedAt, draw_ms: duration };
        if (gesture.kind === 'bolt' || gesture.kind === 'fire_bolt') {
            this.act({ type: 'attack', kind: gesture.kind, yaw, data: { ...data, pitch } });
        } else {
            this.act({ type: 'attack', kind: gesture.kind, yaw, data });
        }
    }

    private draw(dx: number, dy: number): void {
        const [x, y] = this.points[this.points.length - 1];
        const next: [number, number] = [
            Math.max(-1, Math.min(1, x + dx / 180)),
            Math.max(-1, Math.min(1, y + dy / 180)),
        ];
        if (next[0] === x && next[1] === y) return;
        if (this.points.length === 64) this.points = this.points.filter((_, index) => index % 2 === 0);
        this.points.push(next);
        this.ink.lineTo(180 + next[0] * 180, 180 + next[1] * 180);
        this.ink.stroke();
    }

    focus(): void { this.canvas.focus({ preventScroll: true }); }
    get locked(): boolean { return document.pointerLockElement === this.canvas; }
    private get active(): boolean {
        return !document.hidden && (this.locked || document.activeElement === this.canvas);
    }
    private async lockPointer(): Promise<void> {
        if (this.locked || typeof this.canvas.requestPointerLock !== 'function') return;
        try {
            await this.canvas.requestPointerLock();
        } catch (error) {
            // Keyboard movement remains available on the focused canvas.
            console.warn('Pointer lock unavailable; drag to look.', error);
        }
    }
    private axis(positive: string, negative: string): number {
        return this.active ? Number(this.keys.has(positive)) - Number(this.keys.has(negative)) : 0;
    }
    get forward(): number { return this.stickPointer === null ? this.axis('KeyW', 'KeyS') : this.touchForward; }
    get strafe(): number { return this.stickPointer === null ? this.axis('KeyD', 'KeyA') : this.touchStrafe; }
    get vertical(): number { return this.axis('KeyE', 'KeyQ'); }
    get fast(): boolean { return this.active && this.keys.has('ShiftLeft'); }
    reset(yaw = 0, pitch = 0): void {
        this.keys.clear();
        this.clearStick();
        this.clearLook();
        this.cancelAction();
        window.clearTimeout(this.focusTimer);
        this.focusTimer = undefined;
        this.target('clear');
        this.yaw = yaw;
        this.pitch = pitch;
    }
}
