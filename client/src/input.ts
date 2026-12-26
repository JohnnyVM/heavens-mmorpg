import type { CombatInput } from './protocol';
import { recognizeBow, recognizeSpell } from './gestures';

const keys = new Set(['KeyW', 'KeyA', 'KeyS', 'KeyD', 'ShiftLeft', 'KeyQ', 'KeyE', 'KeyC', 'KeyF']);

interface TouchControls {
    stick: HTMLElement;
    thumb: HTMLElement;
    drawButton: HTMLButtonElement;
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
    private viewPointer: { id: number; drawScale: number } | null = null;
    private touchForward = 0;
    private touchStrafe = 0;
    combatEnabled = false;
    bow = false;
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
            if (event.button === 2 && this.combatEnabled && !this.viewPointer) this.startDrawing(event);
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

    use(action: 'talk' | 'melee'): void {
        if (!this.combatEnabled || this.drawing) return;
        if (action === 'talk') this.act({ type: 'talk', yaw: this.yaw });
        else this.act({ type: 'attack', kind: 'melee', yaw: this.yaw });
    }

    private bindTouch(): void {
        const { stick, drawButton } = this.touch;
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

        drawButton.addEventListener('click', () => {
            if (!this.touchEnabled || !this.combatEnabled || this.drawing) return;
            drawButton.setAttribute('aria-pressed', String(drawButton.getAttribute('aria-pressed') !== 'true'));
        });
        this.canvas.addEventListener('pointerdown', event => {
            if (!this.touchEnabled || event.pointerType !== 'touch' || this.viewPointer || this.drawing) return;
            this.canvas.setPointerCapture(event.pointerId);
            this.pointer = [event.clientX, event.clientY];
            const armed = drawButton.getAttribute('aria-pressed') === 'true';
            drawButton.setAttribute('aria-pressed', 'false');
            let drawScale = 0;
            if (armed && this.combatEnabled) {
                this.startDrawing(event);
                drawScale = this.gesture.width / this.gesture.getBoundingClientRect().width;
            }
            this.viewPointer = { id: event.pointerId, drawScale };
        });
        this.canvas.addEventListener('pointermove', event => {
            if (event.pointerId !== this.viewPointer?.id) return;
            const dx = event.clientX - this.pointer[0];
            const dy = event.clientY - this.pointer[1];
            this.pointer = [event.clientX, event.clientY];
            const { drawScale } = this.viewPointer;
            if (!drawScale) this.look(dx, dy, 0.005);
            else if (this.drawing) this.draw(dx * drawScale, dy * drawScale);
        });
        this.canvas.addEventListener('pointerup', event => {
            if (event.pointerId !== this.viewPointer?.id) return;
            if (this.viewPointer.drawScale && this.drawing && this.combatEnabled) this.finishDrawing();
            this.clearView();
        });
        const cancelView = (event: PointerEvent) => {
            if (event.pointerId === this.viewPointer?.id) this.clearView();
        };
        this.canvas.addEventListener('pointercancel', cancelView);
        this.canvas.addEventListener('lostpointercapture', cancelView);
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
        if (!pointer) return;
        if (pointer.drawScale) this.clearDrawing();
        if (this.canvas.hasPointerCapture(pointer.id)) this.canvas.releasePointerCapture(pointer.id);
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
        this.drawTimer = window.setTimeout(() => this.clearDrawing(), 3000);
        this.pointer = [event.clientX, event.clientY];
        this.points = [[0, 0]];
        this.ink.clearRect(0, 0, 360, 360);
        this.ink.beginPath();
        this.ink.moveTo(180, 180);
        this.gesture.hidden = false;
    }

    private finishDrawing(): void {
        const duration = Math.round(performance.now() - this.drawStarted);
        const gesture = this.points.length >= 2 && duration <= 3000
            ? this.bow ? recognizeBow(this.points) : recognizeSpell(this.points)
            : null;
        this.clearDrawing();
        if (!gesture || (this.movedDuringDraw && !this.bow && gesture.kind !== 'heavy_strike')) return;
        const { yaw, pitch } = this;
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
    private clearDrawing(): void {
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
        this.touch.drawButton.setAttribute('aria-pressed', 'false');
        this.clearDrawing();
        this.yaw = yaw;
        this.pitch = pitch;
    }
}
