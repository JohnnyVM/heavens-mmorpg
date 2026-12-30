import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';

const bytes = await readFile(new URL('../client/public/world-display.wasm', import.meta.url));
const { instance } = await WebAssembly.instantiate(bytes);
const { display_blend: blend, display_position: position, display_yaw: yaw } = instance.exports;
assert.equal(blend(0), 0);
assert.ok(Math.abs(position(0, 10, blend(0.1)) - (10 * (1 - Math.exp(-2.2)))) < 1e-10);
assert.ok(Math.abs(yaw(Math.PI - 0.1, -Math.PI + 0.1, 0.5) - Math.PI) < 1e-10);
console.log('PASS: compiled WebAssembly display interpolation and yaw.');

const native = execFileSync('cargo', [
    'test', '--locked', '-p', 'heavens-world-display', '--test', 'pose', '--', '--nocapture',
], { cwd: fileURLToPath(new URL('../', import.meta.url)), encoding: 'utf8' });
const poses = new Map(Array.from(native.matchAll(/^pose (\w+) (\[.*\])$/gm),
    ([, name, json]) => [name, JSON.parse(json)]));
const { memory, pose_buffer: buffer, pose } = instance.exports;
const cases = {
    walk: [0, 0, 0, 0, 0, 0, 0],
    cockroach: [1, 0, 0, 0, 0, 0, 0],
    stow: [0, -0.75, 0, 0, 0, 0, 0],
    draw: [0, 0, 0.8, -1.5, 0.4, 1, 0],
    swing: [0, 0, 0, 0, 0, 0, 1],
};
for (const [name, [kind, ...action]] of Object.entries(cases)) {
    const pointer = buffer();
    const input = new Float64Array(memory.buffer, pointer, 128);
    input.set([4, 0, -3, 0.7, 4.2, 1.36, -3, 4.2, 1.1, -3.2, 4.2, 1.2, -3.48, 1, 0, 0, 0]);
    pose(kind, 0.6, 4.5, ...action);
    const expected = poses.get(name);
    assert.ok(expected, `Missing native pose for ${name}`);
    const output = new Float64Array(memory.buffer, pointer, expected.length);
    expected.forEach((value, i) => {
        assert.ok(Math.abs(value - output[i]) < 1e-12, `${name} joint value ${i} differs`);
    });
}
console.log('PASS: native Rust and browser WebAssembly agree on walking, gear, draw and swing poses.');
