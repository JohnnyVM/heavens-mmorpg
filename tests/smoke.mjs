// Run against the local server or Docker gateway with Node.js 22+.
import assert from 'node:assert/strict';
import { sessions, entity, protocolVersion } from './sessions.mjs';

const token = process.env.HEAVENS_OBSERVER_TOKEN;
assert.ok(token, 'Set HEAVENS_OBSERVER_TOKEN to the same value as the server.');
const baseUrl = new URL(process.env.HEAVENS_HTTP_URL || 'http://127.0.0.1:3000');
const { connect, join, close } = sessions(baseUrl);
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

try {
    assert.equal(await (await fetch(new URL('/health', baseUrl))).text(), 'ok');
    const denied = connect();
    await denied.ready;
    denied.send({ type: 'hello', version: protocolVersion, role: 'observer', token: `${token}-wrong` });
    assert.equal((await denied.waitFor(m => m.type === 'error')).code, 'access_denied');
    const observer = await join('observer', token);
    assert.equal(observer.id, null);
    const initial = await observer.waitFor(m => m.type === 'snapshot');
    assert.ok(initial.debug);
    assert.deepEqual(initial.entities.filter(e => e.type === 'adventurer').map(e => e.alias), ['guide', 'weapon-smith']);
    assert.ok(initial.entities.every(e => e.zone === 'Village' && e.safe_zone && !e.mob));
    const guide = initial.entities.find(e => e.alias === 'guide');
    await observer.waitFor(m => m.type === 'snapshot' && m.tick >= initial.tick + 10 &&
        entity(m, guide.id)?.position.some((coordinate, index) => coordinate !== guide.position[index]), 15000);
    observer.command('/enter {}');
    assert.equal((await observer.waitFor(m => m.type === 'error')).message, 'read only');
    const player = await join('player');
    assert.ok(player.id > 1);
    player.command('/talk');
    const opened = await player.waitFor(m => m.type === 'snapshot' && entity(m, player.id)?.adventurer.dialogue);
    const dialogue = entity(opened, player.id).adventurer.dialogue;
    assert.equal(entity(opened, dialogue.partner_id).alias, 'guide');
    assert.deepEqual(dialogue.options, ['information', 'exit']);
    player.command('/choose {"choice":"information"}');
    const answered = await player.waitFor(m => m.type === 'snapshot' && entity(m, player.id)?.adventurer.dialogue?.reply);
    assert.match(entity(answered, player.id).adventurer.dialogue.reply, /fenced training yard/);
    player.command('/choose {"choice":"another"}');
    const directions = await player.waitFor(m => m.type === 'snapshot' &&
        entity(m, player.id)?.adventurer.dialogue?.reply?.includes('sewer door'));
    assert.match(entity(directions, player.id).adventurer.dialogue.reply, /press E or tap Enter sewer/);
    player.command('/choose {"choice":"exit"}');
    await player.waitFor(m => m.type === 'snapshot' && entity(m, player.id)?.adventurer.last_action?.result === 'exited');
    const secondPlayer = await join('player');
    assert.notEqual(secondPlayer.id, player.id);
    await secondPlayer.waitFor(m => m.type === 'snapshot' && entity(m, player.id) && entity(m, secondPlayer.id));
    const start = await player.waitFor(m => m.type === 'snapshot' && entity(m, player.id));
    assert.equal(start.debug, undefined);
    assert.equal(entity(start, player.id).safe_zone, true);
    assert.equal(entity(start, player.id).zone, 'Village');
    assert.equal(entity(start, player.id).hp, 100);
    assert.equal(entity(start, player.id).level, 1);
    assert.equal(entity(start, player.id).adventurer.can_enter, false);
    player.command('/enter {"alias":"guide"}');
    assert.match((await player.waitFor(m => m.type === 'error')).message, /not under your control/);
    player.command('/set {"alias":"guide","level":99}');
    assert.equal((await player.waitFor(m => m.type === 'error')).message, 'permission denied');
    assert.equal(entity(start, player.id).adventurer.stamina, 100);
    player.command('/bow {"action":"release","yaw":0,"pitch":0,"strength":1}');
    assert.match((await player.waitFor(m => m.type === 'error')).message, /unknown field/);
    player.command('/attack {"kind":"bolt","data":{"pitch":2,"draw_started_at_ms":1,"draw_ms":100}}');
    assert.equal((await player.waitFor(m => m.type === 'error')).message, 'invalid attack data');
    player.command('/equip {"item":"dagger","equip":true}');
    await player.waitFor(m => m.type === 'snapshot' && entity(m, player.id)?.character.equipment.right === 'dagger');
    player.command('/melee {"action":"release","direction":"thrust","yaw":0,"height":1.2}');
    const protectedFrame = await player.waitFor(m => m.type === 'snapshot' && entity(m, player.id)?.adventurer.last_action?.result === 'protected');
    assert.equal(entity(protectedFrame, player.id).adventurer.stamina, 100);
    const observed = await observer.waitFor(m => m.type === 'snapshot' && m.tick >= start.tick && entity(m, player.id));
    assert.deepEqual(entity(observed, player.id).position, entity(start, player.id).position);
    player.command('/move {"forward":2,"strafe":0}');
    assert.equal((await player.waitFor(m => m.type === 'error')).message, 'invalid input');
    const interval = setInterval(() => player.command('/move {"forward":1,"strafe":0}'), 50);
    try {
        const street = await player.waitFor(m => m.type === 'snapshot' && entity(m, player.id)?.position[2] < 5);
        assert.equal(entity(street, player.id).safe_zone, true);
        const seenBySecond = await secondPlayer.waitFor(m => m.type === 'snapshot' && m.tick >= street.tick &&
            entity(m, player.id)?.position[2] < 5);
        assert.equal(entity(seenBySecond, player.id).safe_zone, true);
        assert.equal(entity(seenBySecond, player.id).zone, 'Village');
        assert.equal(entity(seenBySecond, secondPlayer.id).zone, 'Village');
    } finally { clearInterval(interval); }
    player.command('/move {"forward":0,"strafe":0}');
    await sleep(600);
    const afterStop = await player.waitFor(m => m.type === 'snapshot' && m.tick >= protectedFrame.tick + 25);
    const matching = await observer.waitFor(m => m.type === 'snapshot' && m.tick === afterStop.tick);
    assert.deepEqual(matching.entities, afterStop.entities);
    player.socket.close();
    await observer.waitFor(m => m.type === 'snapshot' && m.tick > afterStop.tick && !entity(m, player.id));
    await secondPlayer.waitFor(m => m.type === 'snapshot' && m.tick > afterStop.tick && !entity(m, player.id));
    console.log('PASS: live instance, observer authorization, read-only sessions, player movement, safe zone, shared snapshots, disconnect cleanup.');
} finally {
    close();
}
