import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';

const bytes = await readFile(new URL('../client/public/world-display.wasm', import.meta.url));
const { instance } = await WebAssembly.instantiate(bytes);
const { display_blend: blend, display_position: position, display_yaw: yaw } = instance.exports;
assert.equal(blend(0), 0);
assert.ok(Math.abs(position(0, 10, blend(0.1)) - (10 * (1 - Math.exp(-2.2)))) < 1e-10);
assert.ok(Math.abs(yaw(Math.PI - 0.1, -Math.PI + 0.1, 0.5) - Math.PI) < 1e-10);
console.log('PASS: compiled WebAssembly display interpolation and yaw.');
