import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { createInterface } from 'node:readline';
import { once } from 'node:events';
import { sessions, entity, protocolVersion } from './sessions.mjs';

const binary = process.env.HEAVENS_SERVER_BINARY ?? (process.platform === 'win32' ? 'target/debug/heavens-server.exe' : 'target/debug/heavens-server');
const token = 'integration-superuser';
const env = { ...process.env, HEAVENS_SUPERUSER_TOKEN: token, HEAVENS_BIND_ADDR: '127.0.0.1:0' };

const scripted = spawnSync(binary, ['--script', 'scripts/test.hvn', '--exit-after-script'], { encoding: 'utf8', timeout: 10000 });
assert.equal(scripted.status, 0, scripted.stderr);
assert.match(scripted.stdout, /"verified":true/);
console.log('PASS: scripted combat, placement, independent clocks and NPC control.');

const server = spawn(binary, [], { env, stdio: ['pipe', 'pipe', 'inherit'] });
const lines = createInterface({ input: server.stdout })[Symbol.asyncIterator]();
const stop = setTimeout(() => server.kill(), 30000);
let close;
async function terminal(line) {
    server.stdin.write(line + '\n');
    const response = await lines.next();
    assert.ok(!response.done, 'Server exited during command');
    return JSON.parse(response.value);
}
async function run(line) {
    const reply = await terminal(line);
    assert.ok(!reply.error, reply.error);
    return reply;
}
async function command(client, line, failure) {
    client.command(line);
    const reply = await client.waitFor(m => m.type === 'command_result' || m.type === 'error');
    if (failure) {
        assert.equal(reply.type, 'error');
        assert.match(reply.message, failure);
    } else {
        assert.equal(reply.type, 'command_result', reply.message);
        return reply.result;
    }
}
const snapshot = (client, condition) => client.waitFor(m => m.type === 'snapshot' && condition(m));

async function checkPartyXp(portal) {
    const { join, close } = sessions(new URL(portal));
    const scope = { world: 'empty', instance: 'arena' };
    const setup = (name, args) => run('/' + name + ' ' + JSON.stringify({ ...scope, ...args }));
    try {
        const killer = await join('player');
        const partner = await join('player');
        const players = [killer, partner];
        const initial = await snapshot(killer, s => entity(s, partner.id));
        await setup('set', { alias: entity(initial, killer.id).alias, position: [-20, -1] });
        await setup('set', { alias: entity(initial, partner.id).alias, position: [-18.5, -1] });

        async function advance(ticks = 1) {
            const { tick } = await setup('time', { args: 'advance', ticks });
            return Promise.all(players.map(player => snapshot(player, s => s.tick === tick)));
        }

        await command(killer, '/aim ' + JSON.stringify({ angle: -Math.PI / 2 }));
        await command(killer, '/talk');
        const [conversation] = await advance();
        assert.equal(entity(conversation, killer.id).adventurer.dialogue?.partner_id, partner.id);
        await command(killer, '/choose {"choice":"invite"}');
        const [, invitation] = await advance();
        assert.equal(entity(invitation, partner.id).adventurer.invitation, killer.id);
        await command(partner, '/party ' + JSON.stringify({ action: 'accept', inviter: killer.id }));
        for (const frame of await advance()) {
            for (const player of players) {
                assert.deepEqual(entity(frame, player.id).character.party, [killer.id, partner.id]);
                assert.equal(entity(frame, player.id).character.xp, 0);
            }
        }

        await command(killer, '/aim {"angle":0}');
        async function defeatGuard(expectedXp) {
            const { id } = await setup('create', {
                item: 'guard', alias: 'guard', position: [-20, -1.7], level: 1, peaceful: true,
            });
            await setup('set', { alias: 'guard', hp: 1 });
            await command(killer, '/attack {"kind":"melee","slash":{"yaw":0,"height":0.496}}');
            for (const frame of await advance(7)) {
                assert.equal(entity(frame, id).hp, 0, JSON.stringify(entity(frame, killer.id).adventurer.last_action));
                assert.deepEqual(players.map(player => entity(frame, player.id).character.xp), expectedXp);
            }
            await setup('remove', { alias: 'guard' });
        }

        await defeatGuard([13, 12]);
        await command(partner, '/party {"action":"leave"}');
        for (const frame of await advance()) {
            for (const player of players) {
                assert.deepEqual(entity(frame, player.id).character.party, []);
            }
        }
        await advance(6);
        await defeatGuard([38, 12]);
        console.log('PASS: two players share XP with the remainder going to the killer, then stop sharing after leaving.');
    } finally {
        close();
    }
}

try {
    assert.deepEqual(await run('/instance {"args":"list"}'), []);
    assert.match((await terminal('/create {"item":"guard","alias":"g","position":[0,0]}')).error, /world required/);
    await run('/world {"alias":"empty"}');
    assert.match((await terminal('/portal {"world":"empty"}')).error, /entry instance/);
    await run('/instance {"args":"create","world":"empty","alias":"arena","map":"test_world","spawn":[-20,16]}');
    const partyPortal = await run('/portal {"world":"empty","port":0}');
    await checkPartyXp(partyPortal.portal);
    assert.match((await terminal('/world {"alias":"bad","resource":"../test"}')).error, /invalid name/);
    await run('/world {"resource":"test","alias":"test"}');
    const { portal } = await run('/portal {"world":"test","port":0}');
    const { join, connect, close: disconnect } = sessions(new URL(portal));
    close = disconnect;
    assert.equal((await fetch(portal)).status, 200);
    assert.deepEqual(await (await fetch(portal + '/portal')).json(), { world: 'test', entry: 'village', map: 'test_world' });
    const denied = connect();
    await denied.ready;
    denied.send({ type: 'hello', version: protocolVersion, role: 'superuser', token: 'wrong' });
    assert.equal((await denied.waitFor(m => m.type === 'error')).code, 'access_denied');
    const guest = await join('player');
    const initial = await snapshot(guest, s => s.controlled_id === guest.id);
    assert.equal(initial.tick, 0);
    assert.ok(initial.paused);
    const novice = entity(initial, guest.id);
    const help = await command(guest, '/help');
    assert.ok(help.includes('/move') && !help.includes('/control'));
    await command(guest, '/control {"args":"take","alias":"west"}', /permission denied/);
    await command(guest, '/move {"alias":"west","forward":1,"strafe":0}', /not under your control/);
    const admin = await join('superuser', token);
    const arena = await join('superuser', token, 'arena');
    const empty = await snapshot(arena, s => s.controlled_id === arena.id);
    assert.equal(empty.entities.length, 1);
    await command(arena, '/create {"item":"guard","alias":"west","position":[-20,-5]}');
    await command(arena, '/create {"item":"guard","alias":"blocked","position":[-20,-5]}', /overlaps/);
    await command(arena, '/talk {"alias":"west"}', /not under your control/);
    const changed = await snapshot(arena, s => s.entities.length === 2);
    assert.equal(changed.tick, empty.tick);
    assert.ok(changed.revision > empty.revision);
    const visitor = await join('superuser', token, 'arena');
    const joined = await snapshot(arena, s => entity(s, visitor.id));
    const a = entity(joined, arena.id).position;
    const b = entity(joined, visitor.id).position;
    assert.ok(Math.hypot(a[0] - b[0], a[2] - b[2]) >= 0.58 - 1e-5);
    await command(arena, '/aim ' + JSON.stringify({ angle: Math.atan2(a[0] - b[0], a[2] - b[2]) }));
    await command(arena, '/talk');
    await run('/time {"world":"test","instance":"arena","args":"advance","ticks":1}');
    const conversation = await snapshot(arena, s => entity(s, arena.id).adventurer.dialogue);
    assert.equal(entity(conversation, arena.id).adventurer.dialogue.partner_id, visitor.id);
    assert.equal(entity(conversation, visitor.id).adventurer.dialogue, null);
    visitor.socket.close();
    const ended = await snapshot(arena, s => !entity(s, visitor.id));
    assert.equal(entity(ended, arena.id).adventurer.dialogue, null);
    await command(arena, '/control {"args":"take","alias":"west"}');
    await command(arena, '/talk', /ability unavailable/);
    await command(arena, '/control {"args":"release","alias":"west"}');
    await command(arena, '/remove {"instance":"village","alias":"west"}', /outside current instance/);
    await command(arena, '/time {"args":"resume"}', /permission denied/);
    await command(guest, '/move {"forward":1,"strafe":0}');
    await command(admin, '/control ' + JSON.stringify({ args: 'take', alias: novice.alias }));
    await snapshot(guest, s => s.controlled_id === null);
    await command(guest, '/aim {"angle":1}', /no NPC/);
    await command(admin, '/aim {"angle":1}');
    await run('/time {"world":"test","instance":"village","args":"advance","ticks":1}');
    const taken = await snapshot(guest, s => s.tick === 1);
    assert.deepEqual(entity(taken, guest.id).position, novice.position);
    assert.equal(entity(taken, guest.id).yaw, 1);
    assert.equal(taken.entities.length, 5);
    await run('/verify {"world":"test","instance":"arena","tick":1,"paused":true}');
    await command(admin, '/control ' + JSON.stringify({ args: 'release', alias: novice.alias }));
    await snapshot(guest, s => s.controlled_id === guest.id);
    await command(admin, '/control {"args":"take","alias":"west"}');
    await command(admin, '/attack {"kind":"ranged","data":{"strength":1,"offset":0,"pitch":0}}', /ability unavailable/);
    await command(admin, '/control {"args":"release","alias":"west"}');
    await command(admin, '/control ' + JSON.stringify({ args: 'take', alias: novice.alias }));
    await snapshot(guest, s => s.controlled_id === null);
    admin.socket.close();
    await snapshot(guest, s => s.controlled_id === guest.id && !entity(s, admin.id));
    await command(guest, '/aim {"angle":0}');
    await command(guest, '/move {"forward":1,"strafe":0}');
    await run('/time {"world":"test","instance":"village","args":"advance","ticks":1}');
    const moved = await snapshot(guest, s => s.tick === 2);
    assert.ok(entity(moved, guest.id).position[2] < novice.position[2]);
    const operator = await join('superuser', token);
    await command(operator, '/control ' + JSON.stringify({ args: 'take', alias: novice.alias }));
    await snapshot(operator, s => s.controlled_id === guest.id);
    guest.socket.close();
    await snapshot(operator, s => s.controlled_id === operator.id && !entity(s, guest.id));
    await command(operator, '/move {"forward":1,"strafe":0}');
    assert.match((await terminal('/verify {"world":"test","instance":"village","tick":99}')).error, /expected 99, actual 2/);
    console.log('PASS: empty startup, portal login, privileges, control handoffs, paused snapshots and instance isolation.');
} finally {
    close?.();
    clearTimeout(stop);
    server.kill();
    await once(server, 'exit');
}
