import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import ts from '../client/node_modules/typescript/lib/typescript.js';

const source = await readFile(new URL('../client/src/instance-snapshots.ts', import.meta.url), 'utf8');
const javascript = ts.transpileModule(source, {
    compilerOptions: { module: ts.ModuleKind.ES2022, target: ts.ScriptTarget.ES2022 },
}).outputText;
const { InstanceSnapshots } = await import(
    'data:text/javascript;base64,' + Buffer.from(javascript).toString('base64')
);

const village = { definition: { id: 'village', revision: 1 } };
const sewer = { definition: { id: 'sewer', revision: 1 } };

function frame(instance, revision, map = instance) {
    return {
        type: 'snapshot', instance_id: instance, revision, tick: revision, paused: false,
        controlled_id: 9, map_id: map, map_revision: 1, entities: [], projectiles: [], projectile_impacts: [],
        combat_events: [], hits: [],
    };
}

function session() {
    const load = Promise.withResolvers();
    const activations = [];
    const errors = [];
    const snapshots = new InstanceSnapshots(
        id => {
            assert.equal(id, 'sewer');
            return load.promise;
        },
        (world, frame, previous, received) => {
            assert.equal(snapshots.snapshot, frame);
            assert.equal(received, frame.revision * 10);
            activations.push({ world, frame, previous });
        },
        error => errors.push(error),
        village,
    );
    const receive = frame => snapshots.receive(frame, frame.revision * 10);
    return { snapshots, receive, load, activations, errors };
}

for (const outcome of ['success', 'failure']) {
    const { snapshots, receive, load, activations, errors } = session();
    const initial = frame('village', 12);
    snapshots.join('village');
    receive(initial);
    snapshots.join('sewer');
    receive(frame('sewer', 50));
    assert.equal(snapshots.snapshot, null);

    const returned = frame('village', 13);
    snapshots.join('village');
    receive(returned);
    if (outcome === 'success') load.resolve(sewer);
    else load.reject(new Error('Late sewer load failure'));
    await Promise.allSettled([load.promise]);
    assert.equal(snapshots.snapshot, returned);
    assert.deepEqual(errors, []);

    const next = frame('village', 14);
    receive(next);
    assert.deepEqual(activations, [
        { world: village, frame: initial, previous: null },
        { world: village, frame: returned, previous: null },
        { world: village, frame: next, previous: returned },
    ]);
}

{
    const { snapshots, receive, load, activations, errors } = session();
    snapshots.join('sewer');
    receive(frame('sewer', 50));
    snapshots.join('village');
    receive(frame('village', 10));
    snapshots.join('sewer');
    receive(frame('sewer', 52));
    const latest = frame('sewer', 54);
    receive(latest);
    receive(frame('sewer', 53));
    receive(frame('village', 60));
    load.resolve(sewer);
    await load.promise;
    assert.deepEqual(errors, []);
    assert.deepEqual(activations.slice(1), [{ world: sewer, frame: latest, previous: null }]);
}

{
    const { snapshots, receive, activations, errors } = session();
    snapshots.join('village');
    receive(frame('village', 12));
    snapshots.join('training');
    const training = frame('training', 1, 'village');
    receive(training);
    receive(frame('training', 1, 'village'));
    assert.deepEqual(errors, []);
    assert.equal(activations.length, 2);
    assert.deepEqual(activations[1], { world: village, frame: training, previous: null });
}

{
    const { snapshots, receive, load, activations, errors } = session();
    snapshots.join('sewer');
    receive(frame('sewer', 1));
    snapshots.clear();
    assert.equal(snapshots.joined, false);
    load.resolve(sewer);
    await load.promise;
    assert.deepEqual(activations, []);
    assert.deepEqual(errors, []);
    assert.equal(snapshots.snapshot, null);
}

{
    const { snapshots, receive, load, activations, errors } = session();
    snapshots.join('sewer');
    receive(frame('sewer', 1));
    const failure = new Error('Current map load failed');
    load.reject(failure);
    await Promise.allSettled([load.promise]);
    assert.deepEqual(errors, [failure]);
    assert.deepEqual(activations, []);
}

{
    const { snapshots, receive, activations, errors } = session();
    snapshots.join('village');
    receive({ ...frame('village', 1), map_revision: 2 });
    assert.match(errors[0].message, /map revision/);
    assert.deepEqual(activations, []);
    assert.equal(snapshots.snapshot, null);
}

console.log('PASS: instance snapshots, delayed map success and failure, rejoining and revision checks.');
