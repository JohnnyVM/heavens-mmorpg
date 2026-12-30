import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { entity, sessions } from './sessions.mjs';

const binary = process.env.HEAVENS_SERVER_BINARY ?? (process.platform === 'win32' ? 'target/debug/heavens-server.exe' : 'target/debug/heavens-server');
const token = 'map-crossing-observer';
const server = spawn(binary, [], {
    env: {
        ...process.env,
        HEAVENS_BIND_ADDR: '127.0.0.1:0',
        HEAVENS_OBSERVER_TOKEN: token,
        // The WebSocket test only needs the portal's index file.
        HEAVENS_CLIENT_DIR: process.env.HEAVENS_CLIENT_DIR ?? 'client',
    },
    stdio: ['pipe', 'pipe', 'inherit'],
});
const lines = createInterface({ input: server.stdout })[Symbol.asyncIterator]();
const timeout = setTimeout(() => server.kill(), 90000);
let close;

async function terminal(line) {
    server.stdin.write(line + '\n');
    const reply = await lines.next();
    assert.ok(!reply.done, 'Server exited during startup');
    const result = JSON.parse(reply.value);
    assert.ok(!result.error, result.error);
    return result;
}

// Follow the road through the gate, around the cottages and down the pump house stairs.
const route = [
    ['Meadow', -20, -7],
    ['Dungeon Entrance', -21, -12],
    ['Meadow', -20, -7],
    ['Village', -20, 16],
    ['Village road', -20, 23],
    ['Training yard', -6, 23],
    ['Village road', -20, 23],
    ['Village', -20, 16],
    ['Pump house', -25, 16],
    ['Sewer', -25, 14, 'sewer'],
    ['Sewer corridor', 2.5, 27],
    ['Sewer corridor', 2.5, 20],
    ['Sewer pasture', 6, 20],
    ['Sewer pasture', 6, 15],
    ['Sewer corridor', 6, 20],
    ['Sewer corridor', 2.5, 20],
    ['Sewer stairs', 2.5, 27],
    ['Sewer stairs', 0, 32],
    ['Village', 0, 35.5, 'village'],
];

function report(samples) {
    for (const area of new Set(samples.map(s => s.area))) {
        const group = samples.filter(s => s.area === area);
        console.log(area, group.length, 'moves');
        for (const metric of ['step', 'gap', 'reply']) {
            const sorted = group.filter(s => s[metric] !== undefined).sort((a, b) => a[metric] - b[metric]);
            if (!sorted.length) continue;
            const peak = sorted.at(-1);
            const p95 = sorted[Math.ceil(sorted.length * 0.95) - 1][metric];
            console.log(`  ${metric} p95 ${p95.toFixed(3)} ms, max ${peak[metric].toFixed(3)} ms at ${peak.instance} tick ${peak.tick} (${peak.x.toFixed(2)}, ${peak.z.toFixed(2)})`);
        }
    }
}

async function cross(player, observers) {
    const samples = [];
    const zones = new Set();
    const budget = 100;
    let frame = await player.waitFor(m => m.type === 'snapshot');

    for (const [name, targetX, targetZ, destination] of route) {
        let distance = Infinity;
        let lastProgress = frame.tick;
        while (true) {
            const actor = entity(frame, player.id);
            zones.add(actor.zone);
            const [x, , z] = actor.position;
            const dx = targetX - x;
            const dz = targetZ - z;
            const remaining = Math.hypot(dx, dz);
            if (!destination && remaining < 0.2) break;
            if (remaining < distance - 0.01) {
                lastProgress = frame.tick;
                distance = remaining;
            }
            assert.ok(frame.tick - lastProgress < 10, `Blocked on the way to ${name} at (${x}, ${z})`);

            const scale = Math.max(0.45, remaining);
            const forward = (-dx * Math.sin(actor.yaw) - dz * Math.cos(actor.yaw)) / scale;
            const strafe = (dx * Math.cos(actor.yaw) - dz * Math.sin(actor.yaw)) / scale;
            const sent = performance.now();
            player.command('/move ' + JSON.stringify({ forward, strafe }));
            const reply = await player.waitFor(m => m.type === 'command_result' || m.type === 'error');
            assert.equal(reply.type, 'command_result', reply.message);
            assert.equal(reply.result.queued, player.id);
            const next = await player.waitFor(m => m.type === 'snapshot' || m.type === 'error');
            assert.equal(next.type, 'snapshot', next.message);
            const moved = entity(next, player.id);
            assert.equal(next.controlled_id, player.id);
            assert.ok(moved.hp > 0);
            const sample = {
                area: moved.zone, instance: next.instance_id, tick: next.tick,
                x: moved.position[0], z: moved.position[2],
                reply: reply.received - sent, gap: next.received - frame.received,
            };
            assert.ok(sample.reply < budget, `Slow command at ${JSON.stringify(sample)}`);
            assert.ok(sample.gap < 2 * budget, `Late snapshot at ${JSON.stringify(sample)}`);
            samples.push(sample);
            if (next.instance_id !== frame.instance_id) {
                const joined = await player.waitFor(m => m.type === 'joined');
                assert.equal(joined.npc_id, player.id);
                assert.equal(joined.instance_id, destination);
                assert.equal(next.instance_id, destination);
                frame = next;
                break;
            }
            assert.equal(next.tick, frame.tick + 1, `Skipped tick at ${JSON.stringify(sample)}`);
            const observed = await observers[next.instance_id].waitFor(m =>
                m.type === 'snapshot' && m.revision === next.revision);
            sample.step = observed.debug.tick_ms;
            assert.ok(sample.step < budget, `Slow simulation at ${JSON.stringify(sample)}`);
            frame = next;
        }
    }
    assert.deepEqual([...zones], ['Village', 'Meadow', 'Dungeon Entrance', 'Sewer']);
    report(samples);
}

try {
    await terminal('/world {"resource":"world1","alias":"live"}');
    const { portal } = await terminal('/portal {"world":"live","port":0}');
    const clients = sessions(new URL(portal));
    close = clients.close;
    const observers = {};
    for (const instance of ['village', 'sewer']) {
        observers[instance] = await clients.join('observer', token, instance);
        await terminal(`/time {"world":"live","instance":"${instance}","args":"resume"}`);
    }
    const player = await clients.join('player');
    await cross(player, observers);
} finally {
    clearTimeout(timeout);
    close?.();
    server.kill();
}
