import type { Motion, PhysicsFrame, Position } from './protocol';

export interface WorldDisplay {
    memory: WebAssembly.Memory;
    pose_buffer(): number;
    pose(kind: number, distance: number, speed: number, gear: number, strength: number,
        offset: number, pitch: number, bow: number, armed: number): void;
    display_blend(dt: number): number;
    display_position(current: number, target: number, blend: number): number;
    display_yaw(current: number, target: number, blend: number): number;
}

const leftHand = { relaxed: 0, raised: 1, support: 2, occupied: 3 };

// Joint transforms use local XYZ and XYZW. The weapon frame uses world XYZ and WXYZ.
const skeletonKind = { adventurer: 0, cockroach: 1, goblin: 2 };

export function jointTransforms(display: WorldDisplay, kind: keyof typeof skeletonKind, root: Position, yaw: number,
    motion: Motion, bow: boolean, frame: PhysicsFrame | null): Float64Array {
    const pointer = display.pose_buffer();
    const values = new Float64Array(display.memory.buffer, pointer, 128);
    values.set(root);
    values[3] = yaw;
    if (frame) {
        values.set(frame.shoulder, 4);
        values.set(frame.elbow, 7);
        values.set(frame.grip, 10);
        values.set(frame.blade.rotation, 13);
    }
    values[17] = leftHand[motion.left_hand];
    const draw = motion.draw;
    display.pose(skeletonKind[kind], motion.distance, motion.speed, motion.gear, draw?.strength ?? 0,
        draw?.offset ?? 0, draw?.pitch ?? 0, Number(bow), Number(!!frame));
    // The evaluator can grow its memory and the next actor reuses the buffer.
    return new Float64Array(display.memory.buffer, pointer, (kind === 'cockroach' ? 6 : 11) * 7).slice();
}

export async function loadWorldDisplay(): Promise<WorldDisplay> {
    try {
        const response = await fetch('/world-display.wasm', { cache: 'no-store', signal: AbortSignal.timeout(15000) });
        if (!response.ok) throw new Error(`HTTP ${response.status}`);
        const { instance } = await WebAssembly.instantiate(await response.arrayBuffer());
        const exports = instance.exports as unknown as WorldDisplay;
        if (!(exports.memory instanceof WebAssembly.Memory) || typeof exports.pose_buffer !== 'function' ||
            typeof exports.pose !== 'function' || typeof exports.display_blend !== 'function' ||
            typeof exports.display_position !== 'function' || typeof exports.display_yaw !== 'function') {
            throw new Error('Required display functions are missing');
        }
        return exports;
    } catch (error) {
        throw new Error(`Cannot initialize WebAssembly world display. Rebuild the client: ${String(error)}`);
    }
}
