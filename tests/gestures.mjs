import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import ts from '../client/node_modules/typescript/lib/typescript.js';

const source = await readFile(new URL('../client/src/gestures.ts', import.meta.url), 'utf8');
const javascript = ts.transpileModule(source, {
    compilerOptions: { module: ts.ModuleKind.ES2022, target: ts.ScriptTarget.ES2022 },
}).outputText;
const { recognizeBow, recognizeSpell } = await import(
    'data:text/javascript;base64,' + Buffer.from(javascript).toString('base64')
);

assert.equal(recognizeBow([[0, 0], [0, -0.5]]).kind, 'ranged');
assert.equal(recognizeBow([[0, 0], [0.5, 0], [0, 0]]).kind, 'double_shot');
assert.equal(recognizeBow([[0, 0], [0.01, 0]]), null);
assert.equal(recognizeSpell([[0, 0], [0, -0.5]]).kind, 'bolt');
assert.equal(recognizeSpell([[0, 0], [0, 0.5]]).kind, 'heavy_strike');
assert.equal(recognizeSpell([[0, 0], [0.3, 0.3], [0.6, 0]]).kind, 'mend');
assert.equal(recognizeSpell([[0, 0], [0.4, 0], [0.2, -0.4], [0, 0]]).kind, 'fire_bolt');
assert.equal(recognizeSpell([[0, 0], [0.2, -0.1], [0.3, 0], [0, 0.4],
    [-0.3, 0], [-0.2, -0.1], [0, 0]]).kind, 'greater_mend');
console.log('PASS: bow and spell gesture recognition.');
