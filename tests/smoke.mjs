// Run against the local server or Docker gateway with Node.js 22+.
import assert from 'node:assert/strict';

const token = process.env.HEAVENS_OBSERVER_TOKEN;
assert.ok(token, 'Set HEAVENS_OBSERVER_TOKEN to the same value as the server.');
const baseUrl = new URL(process.env.HEAVENS_HTTP_URL || 'http://127.0.0.1:3000');
const socketUrl = new URL('/ws', baseUrl);
socketUrl.protocol = baseUrl.protocol === 'https:' ? 'wss:' : 'ws:';
const url = socketUrl.toString();
const connections = [];

function connect() {
    const socket = new WebSocket(url);
    connections.push(socket);
    const messages = [];
    socket.addEventListener('message', event => messages.push(JSON.parse(event.data)));
    async function waitFor(predicate, timeoutMs = 6000) {
        const deadline = Date.now() + timeoutMs;
        while (Date.now() < deadline) {
            const index = messages.findIndex(predicate);
            if (index >= 0) return messages.splice(index, 1)[0];
            await new Promise(resolve => setTimeout(resolve, 20));
        }
        throw new Error('Timed out waiting for a matching server message.');
    }
    const ready = new Promise((resolve, reject) => {
        socket.addEventListener('open', resolve, { once: true });
        socket.addEventListener('error', reject, { once: true });
    });
    return { socket, ready, waitFor, send: message => socket.send(JSON.stringify(message)) };
}

async function join(role, observerToken) {
    const client = connect();
    await client.ready;
    client.send({ type: 'hello', version: 1, role, ...(observerToken ? { token: observerToken } : {}) });
    const welcome = await client.waitFor(m => m.type === 'welcome');
    assert.equal(welcome.tick_hz, 10);
    client.send({ type: 'join_instance', instance_id: 'instance_001' });
    const joined = await client.waitFor(m => m.type === 'joined');
    return { ...client, id: joined.player_id };
}
const entity = (snapshot, id) => snapshot.entities.find(e => e.id === id);
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

try {
    assert.equal(await (await fetch(new URL('/health', baseUrl))).text(), 'ok');
    const denied = connect();
    await denied.ready;
    denied.send({ type: 'hello', version: 1, role: 'observer', token: `${token}-wrong` });
    assert.equal((await denied.waitFor(m => m.type === 'error')).code, 'observer_denied');
    const observer = await join('observer', token);
    assert.equal(observer.id, null);
    const initial = await observer.waitFor(m => m.type === 'snapshot');
    assert.ok(initial.debug);
    assert.equal(initial.entities.filter(e => e.type === 'player').length, 0, 'Start with no other players connected.');
    const later = await observer.waitFor(m => m.type === 'snapshot' && m.tick >= initial.tick + 10);
    assert.notDeepEqual(entity(initial, 1).position, entity(later, 1).position);
    observer.send({ type: 'move_input', sequence: 1, forward: 1, strafe: 0, yaw: 0 });
    assert.equal((await observer.waitFor(m => m.type === 'error')).code, 'read_only');
    const player = await join('player');
    assert.ok(player.id > 1);
    const secondPlayer = await join('player');
    assert.notEqual(secondPlayer.id, player.id);
    await secondPlayer.waitFor(m => m.type === 'snapshot' && entity(m, player.id) && entity(m, secondPlayer.id));
    const start = await player.waitFor(m => m.type === 'snapshot' && entity(m, player.id));
    assert.equal(start.debug, undefined);
    assert.equal(entity(start, player.id).safe_zone, true);
    const observed = await observer.waitFor(m => m.type === 'snapshot' && m.tick >= start.tick && entity(m, player.id));
    assert.deepEqual(entity(observed, player.id).position, entity(start, player.id).position);
    player.send({ type: 'move_input', sequence: 1, forward: 2, strafe: 0, yaw: 0 });
    assert.equal((await player.waitFor(m => m.type === 'error')).code, 'invalid_input');
    let sequence = 1;
    const interval = setInterval(() => player.send({ type: 'move_input', sequence: ++sequence, forward: 1, strafe: 0, yaw: 0 }), 50);
    try {
        const outside = await player.waitFor(m => m.type === 'snapshot' && entity(m, player.id)?.safe_zone === false);
        assert.ok(entity(outside, player.id).position[2] < entity(start, player.id).position[2]);
        const seenBySecond = await secondPlayer.waitFor(m => m.type === 'snapshot' && m.tick >= outside.tick && entity(m, player.id)?.safe_zone === false);
        assert.ok(entity(seenBySecond, player.id).position[2] < entity(start, player.id).position[2]);
    } finally { clearInterval(interval); }
    player.send({ type: 'move_input', sequence: ++sequence, forward: 0, strafe: 0, yaw: 0 });
    await sleep(600);
    const afterStop = await player.waitFor(m => m.type === 'snapshot' && m.tick >= start.tick + 25);
    const matching = await observer.waitFor(m => m.type === 'snapshot' && m.tick === afterStop.tick);
    assert.deepEqual(matching.entities, afterStop.entities);
    player.socket.close();
    await observer.waitFor(m => m.type === 'snapshot' && m.tick > afterStop.tick && !entity(m, player.id));
    await secondPlayer.waitFor(m => m.type === 'snapshot' && m.tick > afterStop.tick && !entity(m, player.id));
    console.log('PASS: autonomous world, observer authorization, read-only sessions, player movement, safe zone, shared snapshots, disconnect cleanup.');
} finally {
    for (const socket of connections) socket.close();
}
