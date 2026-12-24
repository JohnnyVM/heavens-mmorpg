// Run against the local server or Docker gateway with Node.js 22+.
import assert from 'node:assert/strict';
import { sessions, entity } from './sessions.mjs';

const token = process.env.HEAVENS_OBSERVER_TOKEN;
assert.ok(token, 'Set HEAVENS_OBSERVER_TOKEN to the same value as the server.');
const baseUrl = new URL(process.env.HEAVENS_HTTP_URL || 'http://127.0.0.1:3000');
const { connect, join, close } = sessions(baseUrl);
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
    observer.send({ type: 'attack', sequence: 1, kind: 'melee', yaw: 0 });
    assert.equal((await observer.waitFor(m => m.type === 'error')).code, 'read_only');
    observer.send({ type: 'gesture_start', sequence: 2 });
    assert.equal((await observer.waitFor(m => m.type === 'error')).code, 'read_only');
    const player = await join('player');
    assert.ok(player.id > 1);
    const secondPlayer = await join('player');
    assert.notEqual(secondPlayer.id, player.id);
    await secondPlayer.waitFor(m => m.type === 'snapshot' && entity(m, player.id) && entity(m, secondPlayer.id));
    const start = await player.waitFor(m => m.type === 'snapshot' && entity(m, player.id));
    assert.equal(start.debug, undefined);
    assert.equal(entity(start, player.id).safe_zone, true);
    assert.equal(entity(start, player.id).zone, 'Village');
    assert.equal(entity(start, player.id).hp, 100);
    assert.equal(entity(start, player.id).level, Number(process.env.HEAVENS_PLAYER_LEVEL || 1));
    assert.equal(entity(start, 2).level, 1);
    player.send({ type: 'player', id: player.id, level: 99, immobilized: true });
    assert.equal((await player.waitFor(m => m.type === 'error')).code, 'unexpected_message');
    assert.equal(entity(start, player.id).player.stamina, 100);
    assert.equal(entity(start, 2).mob.state, 'guard');
    player.send({ type: 'attack', sequence: 1, kind: 'ranged', yaw: 0, damage: 999 });
    assert.equal((await player.waitFor(m => m.type === 'error')).code, 'unexpected_message');
    player.send({ type: 'gesture_finish', sequence: 2, yaw: 0, points: [[0, 0], [0, -2]] });
    assert.equal((await player.waitFor(m => m.type === 'error')).code, 'invalid_input');
    player.send({ type: 'attack', sequence: 3, kind: 'ranged', yaw: 0 });
    const protectedFrame = await player.waitFor(m => m.type === 'snapshot' && entity(m, player.id)?.player.last_action?.result === 'protected');
    assert.equal(entity(protectedFrame, player.id).player.stamina, 100);
    assert.equal(entity(start, 1).zone, entity(start, 1).position[2] < -8 ? 'Dungeon Entrance' : 'Meadow');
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
        assert.equal(entity(seenBySecond, player.id).zone, 'Meadow');
        assert.equal(entity(seenBySecond, secondPlayer.id).zone, 'Village');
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
    close();
}
