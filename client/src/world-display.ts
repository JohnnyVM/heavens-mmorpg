export interface WorldDisplay {
    display_blend(dt: number): number;
    display_position(current: number, target: number, blend: number): number;
    display_yaw(current: number, target: number, blend: number): number;
}

export async function loadWorldDisplay(): Promise<WorldDisplay> {
    try {
        const response = await fetch('/world-display.wasm', { cache: 'no-store', signal: AbortSignal.timeout(15000) });
        if (!response.ok) throw new Error(`HTTP ${response.status}`);
        const { instance } = await WebAssembly.instantiate(await response.arrayBuffer());
        const exports = instance.exports as unknown as WorldDisplay;
        if (typeof exports.display_blend !== 'function' || typeof exports.display_position !== 'function' || typeof exports.display_yaw !== 'function') {
            throw new Error('Required display functions are missing');
        }
        return exports;
    } catch (error) {
        throw new Error(`Cannot initialize WebAssembly world display. Rebuild the client: ${String(error)}`);
    }
}
