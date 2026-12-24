import assert from 'node:assert/strict';
import { spawn, execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import { entity, sessions } from '../sessions.mjs';

const root = fileURLToPath(new URL('../../', import.meta.url));
const file = process.argv[2] ?? new URL('./encounters.json', import.meta.url);
const data = JSON.parse(readFileSync(file, 'utf8'));
const scenarios = Array.isArray(data) ? data : [data];
assert.ok(scenarios.length, 'Expected at least one scenario');
execFileSync('cargo', ['build', '--locked', '-p', 'heavens-server', '--features', 'scenarios',
    '--target-dir', 'target/scenarios'], { cwd: root, stdio: 'inherit' });
const server = 'target/scenarios/debug/heavens-server' + (process.platform === 'win32' ? '.exe' : '');

function fields(value, allowed) {
    assert.ok(value && typeof value === 'object' && !Array.isArray(value), 'Expected an object');
    for (const key of Object.keys(value)) assert.ok(allowed.includes(key), 'Unknown field ' + key);
}

function check(step, frame, actors) {
    const { expect, position, state, target, distance_from, min_distance, max_distance, ...properties } = step;
    const current = entity(frame, actors.get(expect)?.id);
    assert.ok(current, 'Missing actor ' + expect);
    const values = { ...current, ...current.player };
    for (const [key, expected] of Object.entries(properties)) {
        assert.ok(['level', 'hp', 'yaw', 'stamina', 'mana', 'drawing', 'respawn_ticks'].includes(key), 'Unknown assertion ' + key);
        assert.equal(values[key], expected, expect + '.' + key);
    }
    const [x, , z] = current.position;
    if (position !== undefined) {
        assert.ok(Array.isArray(position) && position.length === 2 && position.every(Number.isFinite));
        assert.ok(Math.hypot(x - position[0], z - position[1]) < 0.001, 'Unexpected position ' + [x, z]);
    }
    if (state !== undefined) assert.equal(current.mob?.state, state, expect + '.state');
    if (target !== undefined) {
        assert.ok(target === null || actors.has(target), 'Unknown target ' + target);
        assert.equal(current.mob?.target_id, target === null ? null : actors.get(target).id);
    }
    if (distance_from !== undefined || min_distance !== undefined || max_distance !== undefined) {
        const other = entity(frame, actors.get(distance_from)?.id);
        assert.ok(other, 'Unknown distance reference ' + distance_from);
        const distance = Math.hypot(x - other.position[0], z - other.position[2]);
        assert.ok(min_distance !== undefined || max_distance !== undefined, 'Expected a distance bound');
        assert.ok(distance >= (min_distance ?? 0) && distance <= (max_distance ?? Infinity), 'Unexpected distance ' + distance);
    }
    assert.ok(Object.keys(step).length > 1, 'Empty expectation');
}

async function run(scenario) {
    fields(scenario, ['name', 'players', 'monsters', 'steps']);
    assert.ok(typeof scenario.name === 'string' && scenario.name && Array.isArray(scenario.steps)
        && scenario.steps.length, 'Expected a name and steps');
    const child = spawn(server, [], {
        cwd: root, stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, HEAVENS_PLAYER_LEVEL: '1' },
    });
    const output = createInterface({ input: child.stdout });
    const lines = output[Symbol.asyncIterator]();
    const timeout = setTimeout(() => child.kill(), 30000);
    let sockets;
    let frame;
    let stepNumber = 0;
    async function read() {
        const { value, done } = await lines.next();
        assert.ok(!done, 'Scenario server exited');
        const result = JSON.parse(value);
        if (result.error) throw new Error(result.error);
        return result;
    }
    async function control(message) {
        child.stdin.write(JSON.stringify(message) + '\n');
        return (await read()).tick;
    }
    try {
        const { address } = await read();
        const baseUrl = 'http://' + address;
        const map = await (await fetch(baseUrl + '/maps/test_world/test_world.json')).json();
        sockets = sessions(baseUrl);
        const actors = new Map();
        const monsterIds = new Set();
        const players = [];
        async function setup(name, type, id, settings) {
            assert.ok(name && !actors.has(name), 'Duplicate actor ' + name);
            fields(settings, type === 'player'
                ? ['level', 'position', 'yaw', 'hp', 'stamina', 'mana', 'immobilized']
                : ['level', 'hp']);
            await control({ type, id, ...settings });
            actors.set(name, { type, id });
        }
        for (const [name, settings] of Object.entries(scenario.players)) {
            const player = await sockets.join('player');
            players.push(player);
            await setup(name, 'player', player.id, settings);
            actors.get(name).player = player;
        }
        assert.ok(players.length, 'At least one player is required');
        for (const [name, { spawn, ...settings }] of Object.entries(scenario.monsters ?? {})) {
            assert.ok(Array.isArray(spawn) && spawn.length === 2, 'Expected a monster spawn [X, Z]');
            const index = [map.patrol[0], ...map.guards].findIndex(p => p[0] === spawn?.[0] && p[1] === spawn?.[1]);
            assert.ok(index >= 0, 'Unknown monster spawn ' + JSON.stringify(spawn));
            assert.ok(!monsterIds.has(index), 'Duplicate monster spawn ' + JSON.stringify(spawn));
            monsterIds.add(index);
            await setup(name, 'monster', index + 1, settings);
        }
        for (const step of scenario.steps) {
            stepNumber++;
            const operations = ['advance', 'expect', 'set', 'move', 'attack', 'gesture_start', 'gesture_finish']
                .filter(key => Object.hasOwn(step, key));
            assert.equal(operations.length, 1, 'Expected exactly one operation');
            const op = operations[0];
            if (op === 'expect') {
                assert.ok(frame, 'Advance before checking a snapshot');
                check(step, frame, actors);
            } else if (op === 'advance') {
                fields(step, ['advance']);
                const tick = await control({ type: 'advance', ticks: step.advance });
                const snapshots = await Promise.all(players.map(player =>
                    player.waitFor(m => m.type === 'snapshot' && m.tick === tick)));
                frame = snapshots[0];
                for (const snapshot of snapshots) assert.deepEqual(snapshot.entities, frame.entities);
            } else {
                const actor = actors.get(step[op]);
                assert.ok(actor, 'Unknown actor ' + step[op]);
                const values = { ...step };
                delete values[op];
                if (op === 'set') {
                    assert.ok(Object.keys(values).length, 'Empty property change');
                    fields(values, actor.type === 'player'
                        ? ['level', 'position', 'yaw', 'hp', 'stamina', 'mana', 'immobilized']
                        : ['level', 'hp']);
                    await control({ ...values, type: actor.type, id: actor.id });
                } else {
                    assert.ok(actor.player, 'Only players can submit input');
                    fields(values, {
                        move: ['forward', 'strafe', 'yaw'],
                        attack: ['kind', 'yaw'],
                        gesture_start: [],
                        gesture_finish: ['yaw', 'points'],
                    }[op]);
                    actor.sequence = (actor.sequence ?? 0) + 1;
                    actor.player.send({ ...values, sequence: actor.sequence, type: op === 'move' ? 'move_input' : op });
                    const reply = await actor.player.waitFor(m => m.type === 'input_queued' || m.type === 'error');
                    assert.equal(reply.type, 'input_queued', reply.message);
                }
                frame = undefined;
            }
        }
        console.log('PASS ' + scenario.name + ' (' + stepNumber + ' steps)');
    } catch (error) {
        console.error(scenario.name, 'step', stepNumber, 'tick', frame?.tick, JSON.stringify(frame?.entities));
        throw error;
    } finally {
        clearTimeout(timeout);
        sockets?.close();
        child.stdin.end();
        output.close();
        child.kill();
    }
}

for (const scenario of scenarios) await run(scenario);
