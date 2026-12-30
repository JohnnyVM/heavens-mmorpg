import type { BowDraw, CombatInput } from './protocol';
import { bowPull, recognizeBow, recognizeSpell } from './gestures';

const keys = new Set(['KeyW', 'KeyA', 'KeyS', 'KeyD', 'ShiftLeft', 'KeyQ', 'KeyE', 'KeyC', 'KeyF']);
const TOUCH_LOOK_SPEED = 2.5; // Radians per second at full deflection.

interface TouchControls {
    stick: HTMLElement;
    thumb: HTMLElement;
    look: HTMLElement;
    lookThumb: HTMLElement;
    drawZone: HTMLElement;
}

export class Input {
    private readonly keys = new Set<string>();
    private points: [number, number][] = [];
    private pointer: [number, number] = [0, 0];
    private readonly ink: CanvasRenderingContext2D;
    private drawStarted = 0;
    private drawStartedAt = 0;
    private movedDuringDraw = false;
    private drawBow = false;
    private drawTimer: number | undefined;
    private touchEnabled = false;
    private stickPointer: number | null = null;
    private viewPointer: { id: number; target: HTMLElement; drawing: boolean; distance: number } | null = null;
    private touchForward = 0;
    private touchStrafe = 0;
    private touchLookX = 0;
    private touchLookY = 0;
    private combatEnabled = false;
    bow = false;
    private melee = false;
    yaw = 0;
    pitch = 0;

    constructor(private readonly canvas: HTMLCanvasElement, onCameraToggle: () => void,
        private readonly gesture: HTMLCanvasElement, private readonly act: (action: CombatInput) => void,
        private readonly touch: TouchControls) {
        this.ink = gesture.getContext('2d')!;
        this.ink.strokeStyle = '#b6edff';
        this.ink.lineWidth = 4;
        this.ink.lineCap = 'round';
        canvas.tabIndex = 0;
        this.bindTouch();
        canvas.addEventListener('pointerdown', event => {
            if (event.pointerType === 'touch') return;
            this.focus();
            if (event.button === 2 && this.combatEnabled && !this.viewPointer && !this.drawing) this.startDrawing(event);
            if (this.locked && event.button === 0) this.use('melee');
        });
        canvas.addEventListener('contextmenu', event => event.preventDefault());
        window.addEventListener('pointerup', event => {
            if (event.pointerType !== 'touch' && event.button === 2 && !this.viewPointer && this.drawing) {
                this.finishDrawing();
            }
        });
        canvas.addEventListener('click', event => {
            if (!this.touchEnabled && event.pointerType !== 'touch' && !this.drawing) void this.lockPointer();
        });
        window.addEventListener('keydown', event => {
            if (!this.active || !keys.has(event.code)) return;
            event.preventDefault();
            if (event.repeat) return;
            this.keys.add(event.code);
            if (this.drawing && (this.forward || this.strafe)) this.movedDuringDraw = true;
            if (event.code === 'KeyC') onCameraToggle();
            if (event.code === 'KeyE') this.use('talk');
            if (event.code === 'KeyF') this.use('melee');
        });
        window.addEventListener('keyup', event => { this.keys.delete(event.code); });
        const clear = () => this.reset(this.yaw, this.pitch);
        window.addEventListener('blur', clear);
        canvas.addEventListener('blur', () => {
            this.keys.clear();
            if (!this.viewPointer) this.clearDrawing();
        });
        document.addEventListener('visibilitychange', clear);
        document.addEventListener('pointerlockchange', clear);
        document.addEventListener('pointermove', event => {
            if (event.pointerType === 'touch' || this.viewPointer) return;
            if (this.drawing) {
                const dx = this.locked ? event.movementX : event.clientX - this.pointer[0];
                const dy = this.locked ? event.movementY : event.clientY - this.pointer[1];
                this.pointer = [event.clientX, event.clientY];
                this.draw(dx, dy);
                return;
            }
            // Drag to look when a browser does not allow pointer lock.
            if (!this.locked && !(this.active && (event.buttons & 1))) return;
            this.look(event.movementX, event.movementY, 0.002);
        });
    }

    setTouchEnabled(enabled: boolean): void {
        if (enabled === this.touchEnabled) return;
        this.touchEnabled = enabled;
        this.canvas.classList.toggle('touch-view', enabled);
        if (!enabled) this.reset(this.yaw, this.pitch);
    }

    setCombatState(enabled: boolean, bow = false, melee = false): void {
        if (this.drawing && (!enabled || bow !== this.drawBow)) this.clearDrawing();
        this.combatEnabled = enabled;
        this.bow = bow;
        this.melee = melee;
    }

    update(dt: number): void {
        this.look(this.touchLookX, this.touchLookY, dt * TOUCH_LOOK_SPEED);
    }

    use(action: 'talk' | 'melee'): void {
        if (!this.combatEnabled || this.drawing) return;
        if (action === 'talk') this.act({ type: 'talk', yaw: this.yaw });
        else this.act({ type: 'attack', kind: 'melee', yaw: this.yaw });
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

        const bindView = (target: HTMLElement, drawing: boolean) => {
            target.addEventListener('pointerdown', event => {
                if (!this.touchEnabled || event.pointerType !== 'touch' || this.viewPointer || this.drawing || (drawing && !this.combatEnabled)) return;
                target.setPointerCapture(event.pointerId);
                this.pointer = [event.clientX, event.clientY];
                this.viewPointer = { id: event.pointerId, target, drawing, distance: 0 };
                if (drawing) this.startDrawing(event);
                else this.moveLook(event);
            });
            target.addEventListener('pointermove', event => {
                if (event.pointerId !== this.viewPointer?.id) return;
                const dx = event.clientX - this.pointer[0];
                const dy = event.clientY - this.pointer[1];
                this.pointer = [event.clientX, event.clientY];
                this.viewPointer.distance += Math.hypot(dx, dy);
                if (drawing && this.drawing) {
                    const scale = this.gesture.width / drawZone.getBoundingClientRect().width;
                    this.draw(dx * scale, dy * scale);
                } else if (!drawing) {
                    this.moveLook(event);
                }
            });
            target.addEventListener('pointerup', event => {
                if (event.pointerId !== this.viewPointer?.id) return;
                if (drawing && this.drawing && this.combatEnabled) {
                    if (this.viewPointer.distance < 10 && performance.now() - this.drawStarted < 500 && this.melee) {
                        this.clearDrawing();
                        this.use('melee');
                    } else this.finishDrawing();
                }
                this.clearView();
            });
            const cancel = (event: PointerEvent) => {
                if (event.pointerId === this.viewPointer?.id) this.clearView();
            };
            target.addEventListener('pointercancel', cancel);
            target.addEventListener('lostpointercapture', cancel);
        };
        bindView(look, false);
        bindView(drawZone, true);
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

    private clearView(): void {
        const pointer = this.viewPointer;
        this.viewPointer = null;
        this.touchLookX = this.touchLookY = 0;
        if (!pointer) return;
        if (pointer.drawing) this.clearDrawing();
        this.touch.lookThumb.style.transform = '';
        if (pointer.target.hasPointerCapture(pointer.id)) pointer.target.releasePointerCapture(pointer.id);
    }

    private look(dx: number, dy: number, sensitivity: number): void {
        this.yaw = (this.yaw - dx * sensitivity) % (2 * Math.PI);
        this.pitch = Math.max(-1.5, Math.min(1.5, this.pitch - dy * sensitivity));
    }

    private startDrawing(event: PointerEvent): void {
        this.drawBow = this.bow;
        this.drawStarted = performance.now();
        this.drawStartedAt = Date.now();
        this.movedDuringDraw = !!(this.forward || this.strafe);
        window.clearTimeout(this.drawTimer);
        this.drawTimer = window.setTimeout(() => this.clearDrawing(), 3000);
        this.pointer = [event.clientX, event.clientY];
        this.points = [[0, 0]];
        this.act({ type: 'draw', yaw: this.yaw, draw: this.bowDraw ?? undefined });
        this.ink.clearRect(0, 0, 360, 360);
        this.ink.beginPath();
        this.ink.moveTo(180, 180);
        this.gesture.hidden = false;
    }

    private finishDrawing(): void {
        const duration = Math.round(performance.now() - this.drawStarted);
        const gesture = this.combatEnabled && this.bow === this.drawBow && this.points.length >= 2 && duration <= 3000
            ? this.drawBow ? recognizeBow(this.points) : recognizeSpell(this.points)
            : null;
        if (!gesture || (this.movedDuringDraw && !this.bow && gesture.kind !== 'heavy_strike')) {
            this.clearDrawing();
            return;
        }
        this.clearDrawing(false);
        const { yaw, pitch } = this;
        if (gesture.kind === 'ranged' || gesture.kind === 'double_shot') {
            const offset = gesture.kind === 'ranged' ? gesture.offset : 0;
            this.act({ type: 'draw', yaw, draw: { strength: gesture.strength, offset, pitch } });
        }
        if (gesture.kind === 'ranged') {
            this.act({ type: 'attack', kind: gesture.kind, yaw,
                data: { strength: gesture.strength, offset: gesture.offset, pitch } });
        } else if (gesture.kind === 'double_shot') {
            this.act({ type: 'attack', kind: gesture.kind, yaw, data: { strength: gesture.strength, pitch } });
        } else if (gesture.kind === 'heavy_strike') {
            this.act({ type: 'attack', kind: gesture.kind, yaw });
        } else {
            const data = { draw_started_at_ms: this.drawStartedAt, draw_ms: duration };
            if (gesture.kind === 'bolt' || gesture.kind === 'fire_bolt') {
                this.act({ type: 'attack', kind: gesture.kind, yaw, data: { ...data, pitch } });
            } else {
                this.act({ type: 'attack', kind: gesture.kind, yaw, data });
            }
        }
    }

    get drawing(): boolean { return this.points.length > 0; }
    get bowDraw(): BowDraw | null {
        if (!this.drawing || !this.drawBow) return null;
        const { strength, offset } = bowPull(this.points);
        return { strength, offset, pitch: this.pitch };
    }

    private clearDrawing(cancel = true): void {
        if (cancel && this.drawing) this.act({ type: 'draw', yaw: this.yaw, cancel: true });
        window.clearTimeout(this.drawTimer);
        this.drawTimer = undefined;
        this.gesture.hidden = true;
        this.points = [];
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
        this.clearView();
        this.clearDrawing();
        this.yaw = yaw;
        this.pitch = pitch;
    }
}
