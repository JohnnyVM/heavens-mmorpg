import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../../', import.meta.url));
const result = spawnSync('cargo', ['build', '--locked', '--release', '--target', 'wasm32-unknown-unknown', '-p', 'heavens-world-display'], { cwd: root, stdio: 'inherit' });
if (result.error) throw result.error;
if (result.status !== 0) process.exit(result.status ?? 1);
const destination = new URL('../public/', import.meta.url);
mkdirSync(destination, { recursive: true });
copyFileSync(new URL('../../target/wasm32-unknown-unknown/release/heavens_world_display.wasm', import.meta.url), new URL('world-display.wasm', destination));
