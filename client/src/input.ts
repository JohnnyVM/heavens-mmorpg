import type { CombatInput } from './protocol';
import { recognizeBow, recognizeSpell } from './gestures';

const keys = new Set(['KeyW', 'KeyA', 'KeyS', 'KeyD', 'ShiftLeft', 'KeyQ', 'KeyE', 'KeyC', 'KeyF']);

export class Input {
    private readonly keys = new Set<string>();
    private points: [number, number][] = [];
    private pointer: [number, number] = [0, 0];
    private readonly ink: CanvasRenderingContext2D;
    private drawStarted = 0;
    private drawStartedAt = 0;
    private movedDuringDraw = false;
    private drawTimer: number | undefined;
    combatEnabled = false;
    bow = false;
    yaw = 0;
    pitch = 0;

    constructor(private readonly canvas: HTMLCanvasElement, onCameraToggle: () => void,
        private readonly gesture: HTMLCanvasElement, private readonly act: (action: CombatInput) => void) {
        this.ink = gesture.getContext('2d')!;
        this.ink.strokeStyle = '#b6edff';
        this.ink.lineWidth = 4;
        this.ink.lineCap = 'round';
        canvas.tabIndex = 0;
        canvas.addEventListener('pointerdown', event => {
            this.focus();
            if (event.button === 2 && this.combatEnabled) {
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
            if (this.locked && this.combatEnabled && !this.drawing && event.button === 0) {
                this.act({ type: 'attack', kind: 'melee', yaw: this.yaw });
            }
        });
        canvas.addEventListener('contextmenu', event => event.preventDefault());
        window.addEventListener('pointerup', event => {
            if (event.button !== 2 || !this.drawing) return;
            const duration = Math.round(performance.now() - this.drawStarted);
            if (this.points.length >= 2 && duration <= 3000) {
                const gesture = this.bow ? recognizeBow(this.points) : recognizeSpell(this.points);
                if (gesture && (!this.movedDuringDraw || this.bow || gesture.kind === 'heavy_strike')) {
                    if (gesture.kind === 'ranged') {
                        this.act({ type: 'attack', kind: gesture.kind, yaw: this.yaw,
                            data: { strength: gesture.strength, offset: gesture.offset, pitch: this.pitch } });
                    } else if (gesture.kind === 'double_shot') {
                        this.act({ type: 'attack', kind: gesture.kind, yaw: this.yaw,
                            data: { strength: gesture.strength, pitch: this.pitch } });
                    } else if (gesture.kind === 'heavy_strike') {
                        this.act({ type: 'attack', kind: gesture.kind, yaw: this.yaw });
                    } else {
                        const data = {
                            draw_started_at_ms: this.drawStartedAt, draw_ms: duration,
                        };
                        if (gesture.kind === 'bolt' || gesture.kind === 'fire_bolt') {
                            this.act({ type: 'attack', kind: gesture.kind, yaw: this.yaw,
                                data: { ...data, pitch: this.pitch } });
                        } else {
                            this.act({ type: 'attack', kind: gesture.kind, yaw: this.yaw, data });
                        }
                    }
                }
            }
            this.clearDrawing();
        });
        canvas.addEventListener('click', () => { if (!this.drawing) void this.lockPointer(); });
        window.addEventListener('keydown', event => {
            if (!this.active || !keys.has(event.code)) return;
            event.preventDefault();
            if (event.repeat) return;
            this.keys.add(event.code);
            if (this.drawing && (this.forward || this.strafe)) this.movedDuringDraw = true;
            if (event.code === 'KeyC') onCameraToggle();
            if (!this.combatEnabled || this.drawing) return;
            if (event.code === 'KeyE') this.act({ type: 'talk', yaw: this.yaw });
            if (event.code === 'KeyF') this.act({ type: 'attack', kind: 'melee', yaw: this.yaw });
        });
        window.addEventListener('keyup', event => { this.keys.delete(event.code); });
        const clear = () => { this.keys.clear(); this.clearDrawing(); };
        window.addEventListener('blur', clear);
        canvas.addEventListener('blur', clear);
        document.addEventListener('visibilitychange', clear);
        document.addEventListener('pointerlockchange', clear);
        document.addEventListener('pointermove', event => {
            if (this.drawing) {
                const dx = this.locked ? event.movementX : event.clientX - this.pointer[0];
                const dy = this.locked ? event.movementY : event.clientY - this.pointer[1];
                this.pointer = [event.clientX, event.clientY];
                this.draw(dx, dy);
                return;
            }
            // Drag to look when a browser does not allow pointer lock.
            if (!this.locked && !(this.active && (event.buttons & 1))) return;
            this.yaw = (this.yaw - event.movementX * 0.002) % (2 * Math.PI);
            this.pitch = Math.max(-1.5, Math.min(1.5, this.pitch - event.movementY * 0.002));
        });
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
    get forward(): number { return this.axis('KeyW', 'KeyS'); }
    get strafe(): number { return this.axis('KeyD', 'KeyA'); }
    get vertical(): number { return this.axis('KeyE', 'KeyQ'); }
    get fast(): boolean { return this.active && this.keys.has('ShiftLeft'); }
    reset(yaw = 0, pitch = 0): void { this.keys.clear(); this.clearDrawing(); this.yaw = yaw; this.pitch = pitch; }
}
