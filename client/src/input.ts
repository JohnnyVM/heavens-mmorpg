const movementKeys = new Set(['KeyW', 'KeyA', 'KeyS', 'KeyD', 'ShiftLeft', 'KeyQ', 'KeyE', 'KeyC']);

export class Input {
    private readonly keys = new Set<string>();
    yaw = 0;
    pitch = 0;

    constructor(private readonly canvas: HTMLCanvasElement, onCameraToggle: () => void) {
        canvas.tabIndex = 0;
        canvas.addEventListener('pointerdown', () => this.focus());
        canvas.addEventListener('click', () => { void this.lockPointer(); });
        window.addEventListener('keydown', event => {
            if (!this.active || !movementKeys.has(event.code)) return;
            event.preventDefault();
            this.keys.add(event.code);
            if (event.code === 'KeyC' && !event.repeat) onCameraToggle();
        });
        window.addEventListener('keyup', event => this.keys.delete(event.code));
        window.addEventListener('blur', () => this.keys.clear());
        canvas.addEventListener('blur', () => this.keys.clear());
        document.addEventListener('visibilitychange', () => this.keys.clear());
        document.addEventListener('pointerlockchange', () => this.keys.clear());
        document.addEventListener('mousemove', event => {
            // Drag to look when a browser does not allow pointer lock.
            if (!this.locked && !(this.active && (event.buttons & 1))) return;
            this.yaw = (this.yaw - event.movementX * 0.002) % (2 * Math.PI);
            this.pitch = Math.max(-1.5, Math.min(1.5, this.pitch - event.movementY * 0.002));
        });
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
    reset(yaw = 0, pitch = 0): void { this.keys.clear(); this.yaw = yaw; this.pitch = pitch; }
}
