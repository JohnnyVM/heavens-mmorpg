import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const output = execFileSync('cargo', [
    'test', '--locked', '--release', '--no-run', '--target', 'wasm32-unknown-unknown',
    '-p', 'heavens-physics', '--test', 'contacts', '--message-format=json',
], { cwd: root, encoding: 'utf8' });
const artifact = output.trim().split('\n').map(line => JSON.parse(line))
    .find(message => message.reason === 'compiler-artifact' && message.target.name === 'contacts');
assert.ok(artifact?.executable?.endsWith('.wasm'), 'Missing WebAssembly contact tests');
const { instance } = await WebAssembly.instantiate(await readFile(artifact.executable));
instance.exports.check_contacts();
console.log('PASS: WebAssembly rotating-box contact tests');
