import type { CombatInput } from './protocol';

const keys = new Set(['KeyW', 'KeyA', 'KeyS', 'KeyD', 'ShiftLeft', 'KeyQ', 'KeyE', 'KeyC', 'KeyF', 'KeyR', 'KeyG']);

export class Input {
    private readonly keys = new Set<string>();
    private points: [number, number][] = [];
    private readonly ink: CanvasRenderingContext2D;
    combatEnabled = false;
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
            if (this.locked && this.combatEnabled && !this.drawing && event.button === 0) {
                this.act({ type: 'attack', kind: 'melee', yaw: this.yaw });
            }
        });
        canvas.addEventListener('click', () => { if (!this.drawing) void this.lockPointer(); });
        window.addEventListener('keydown', event => {
            if (!this.active || !keys.has(event.code)) return;
            event.preventDefault();
            if (event.repeat) return;
            this.keys.add(event.code);
            if (this.forward || this.strafe) this.clearDrawing();
            if (event.code === 'KeyC') onCameraToggle();
            if (!this.combatEnabled || this.drawing) return;
            if (event.code === 'KeyE') this.act({ type: 'talk', yaw: this.yaw });
            if (event.code === 'KeyF' || event.code === 'KeyR') {
                this.act({ type: 'attack', kind: event.code === 'KeyF' ? 'melee' : 'ranged', yaw: this.yaw });
            }
            if (event.code === 'KeyG' && !this.forward && !this.strafe) {
                this.points = [[0, 0]];
                this.ink.clearRect(0, 0, 360, 360);
                this.ink.beginPath();
                this.ink.moveTo(180, 180);
                this.gesture.hidden = false;
                this.act({ type: 'gesture_start' });
            }
        });
        window.addEventListener('keyup', event => {
            this.keys.delete(event.code);
            if (event.code === 'KeyG' && this.drawing) {
                if (this.points.length >= 2) this.act({ type: 'gesture_finish', yaw: this.yaw, points: this.points });
                this.clearDrawing();
            }
        });
        const clear = () => { this.keys.clear(); this.clearDrawing(); };
        window.addEventListener('blur', clear);
        canvas.addEventListener('blur', clear);
        document.addEventListener('visibilitychange', clear);
        document.addEventListener('pointerlockchange', clear);
        document.addEventListener('mousemove', event => {
            if (this.drawing) {
                this.draw(event.movementX, event.movementY);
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
