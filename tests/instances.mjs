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
const stop = setTimeout(() => server.kill(), 90000);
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

async function withPlayers(portal, positions, check) {
    const { join, close } = sessions(new URL(portal));
    const scope = { world: 'empty', instance: 'arena' };
    const setup = (name, args) => run('/' + name + ' ' + JSON.stringify({ ...scope, ...args }));
    try {
        const players = [];
        for (const position of positions) {
            const player = await join('player');
            players.push(player);
            const initial = await snapshot(player, s => s.controlled_id === player.id);
            await setup('set', { alias: entity(initial, player.id).alias, position });
        }

        async function advance(ticks = 1) {
            const { tick } = await setup('time', { args: 'advance', ticks });
            return Promise.all(players.map(player => snapshot(player, s => s.tick === tick)));
        }

        async function invite(leader, partner, angle) {
            await command(leader, '/aim ' + JSON.stringify({ angle }));
            await command(leader, '/talk');
            const [conversation] = await advance();
            assert.equal(entity(conversation, leader.id).adventurer.dialogue?.partner_id, partner.id);
            await command(leader, '/choose {"choice":"invite"}');
            const [invitation] = await advance();
            assert.equal(entity(invitation, partner.id).adventurer.invitation, leader.id);
            await command(partner, '/party ' + JSON.stringify({ action: 'accept', inviter: leader.id }));
            return advance();
        }
        await check({ players, setup, advance, invite });
    } finally {
        close();
    }
}

function checkParty(frames, players) {
    for (const frame of frames) {
        for (const player of players) {
            const { character } = entity(frame, player.id);
            assert.deepEqual(character.party, players.map(p => p.id));
            assert.equal(character.xp, 0);
        }
    }
}

async function checkPartyXp(portal) {
    await withPlayers(portal, [[-20, -1], [-18.5, -1]], async ({ players, setup, advance, invite }) => {
        const [killer, partner] = players;
        checkParty(await invite(killer, partner, -Math.PI / 2), players);

        await command(killer, '/equip {"item":"dagger","equip":true}');
        const [equipped] = await advance(40);
        assert.equal(entity(equipped, killer.id).character.equipment.right, 'dagger');
        await command(killer, '/aim {"angle":0}');
        async function defeatGuard(expectedXp) {
            const { id } = await setup('create', {
                item: 'guard', alias: 'guard', position: [-20, -1.7], level: 1, peaceful: true,
            });
            await setup('set', { alias: 'guard', hp: 1 });
            await command(killer, '/melee {"action":"release","direction":"thrust","yaw":0,"height":0.496}');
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
    });
}

async function checkPassages() {
    await run('/world {"resource":"world1","alias":"passages"}');
    const { portal } = await run('/portal {"world":"passages","port":0}');
    const { join, close } = sessions(new URL(portal));
    const setup = (instance, name, args) => run('/' + name + ' ' + JSON.stringify({
        world: 'passages', instance, ...args,
    }));
    const village = (name, args) => setup('village', name, args);
    const sewer = (name, args) => setup('sewer', name, args);
    try {
        const player = await join('player');
        const partner = await join('player');
        const initial = await snapshot(player, s => entity(s, partner.id));
        const alias = entity(initial, player.id).alias;
        await village('set', { alias, position: [-25, 16.3] });
        const partnerAlias = entity(initial, partner.id).alias;
        await village('set', { alias: partnerAlias, position: [-25, 15.2] });
        await command(player, '/talk');
        await village('time', { args: 'advance', ticks: 1 });
        await snapshot(player, s => entity(s, player.id)?.adventurer.dialogue?.partner_id === partner.id);

        await village('set', { alias: partnerAlias, position: [-24.2, 15.2] });
        await village('set', { alias, position: [-25, 15.2] });
        await command(player, '/enter {}');
        await village('time', { args: 'advance', ticks: 1 });
        const talking = await snapshot(player, s => s.tick === 2);
        assert.equal(entity(talking, player.id).adventurer.dialogue?.partner_id, partner.id);
        assert.equal(entity(talking, player.id).adventurer.can_enter, false);
        await command(player, '/choose {"choice":"exit"}');
        await village('time', { args: 'advance', ticks: 1 });
        const ready = await snapshot(player, s => s.tick === 3);
        assert.equal(entity(ready, player.id).adventurer.dialogue, null);
        assert.equal(entity(ready, player.id).adventurer.can_enter, true);

        await command(player, '/enter {}');
        await village('time', { args: 'advance', ticks: 1 });
        const error = await player.waitFor(m => m.type === 'error');
        assert.equal(error.code, 'travel_unavailable');
        const rejected = await snapshot(player, s => entity(s, player.id)?.adventurer.last_action?.action === 'travel');
        assert.equal(rejected.instance_id, 'village');
        assert.equal(rejected.controlled_id, player.id);
        assert.equal(entity(rejected, player.id).adventurer.can_enter, false);
        console.log('PASS: conversation prevents entry and a paused sewer rejects travel.');

        // A live crossing requires leaving the doorway before trying again.
        await sewer('time', { args: 'advance', ticks: 200 });
        await sewer('time', { args: 'resume' });
        await command(player, '/enter {}');
        await village('time', { args: 'advance', ticks: 1 });
        const stillHere = await snapshot(player, s => s.tick === 5);
        assert.equal(stillHere.instance_id, 'village');
        assert.equal(entity(stillHere, player.id).adventurer.can_enter, false);

        await village('set', { alias, position: [-6, 18] });
        await command(player, '/attack {"kind":"bolt","data":{"pitch":0,"draw_started_at_ms":1,"draw_ms":100}}');
        await village('time', { args: 'advance', ticks: 1 });
        const launch = await snapshot(player, s => s.tick === 6);
        assert.equal(launch.projectiles.length, 1);
        await village('set', { alias, position: [-25.5, 15.2] });
        await village('set', { alias: partnerAlias, position: [-24.5, 15.2] });
        for (const client of [player, partner]) {
            await command(client, '/enter {}');
        }
        await village('time', { args: 'advance', ticks: 1 });
        for (const client of [player, partner]) {
            const joined = await client.waitFor(m => m.type === 'joined');
            assert.equal(joined.instance_id, 'sewer');
            assert.equal(joined.npc_id, client.id);
        }
        const arrived = await snapshot(player, s => s.instance_id === 'sewer' && entity(s, partner.id));
        const a = entity(arrived, player.id);
        const b = entity(arrived, partner.id);
        assert.ok(a.safe_zone && b.safe_zone);
        assert.ok(Math.hypot(a.position[0] - b.position[0], a.position[2] - b.position[2]) >= 0.7 - 1e-5);
        assert.ok(arrived.tick >= 200);
        assert.ok(a.adventurer.cooldown_ticks > 0 && a.adventurer.cooldown_ticks <= 4);
        await village('verify', { alias, exists: false });
        await village('verify', { alias: partnerAlias, exists: false });
        console.log('PASS: competing crossings keep distinct positions, identity and remaining cooldown.');

        const departing = await join('player');
        const before = await snapshot(departing, s => s.controlled_id === departing.id);
        const departingAlias = entity(before, departing.id).alias;
        const closed = once(departing.socket, 'close');
        const joined = departing.waitFor(m => m.type === 'joined');
        departing.socket.addEventListener('message', event => {
            if (JSON.parse(event.data).type === 'joined') departing.socket.close();
        });
        await village('set', { alias: departingAlias, position: [-25, 15.2] });
        await command(departing, '/enter {}');
        await village('time', { args: 'advance', ticks: 1 });
        assert.equal((await joined).instance_id, 'sewer');
        await closed;
        await snapshot(player, s => s.instance_id === 'sewer' && s.tick > arrived.tick && !entity(s, departing.id));
        await village('verify', { alias: departingAlias, exists: false });
        await sewer('verify', { alias: departingAlias, exists: false });
        console.log('PASS: disconnect during a crossing removes the NPC from the destination.');

        await sewer('time', { args: 'stop' });
        // An alias collision blocks revival without filling the whole safe zone.
        await village('create', { item: 'adventurer', alias, position: [-20, 16] });
        await sewer('set', { alias: 'poring-1', position: [-10, -15] });
        await sewer('set', { alias, position: [-10, -14], hp: 1 });
        const failures = [];
        player.socket.addEventListener('message', event => {
            const message = JSON.parse(event.data);
            if (message.type === 'error') failures.push(message.code);
        });
        await sewer('time', { args: 'advance', ticks: 51 });
        const blocked = await player.waitFor(m => m.type === 'error');
        assert.equal(blocked.code, 'travel_unavailable');
        const waiting = await snapshot(player, s => s.instance_id === 'sewer' && entity(s, player.id)?.hp === 0);
        assert.ok(waiting.paused);
        const { tick } = await sewer('time', { args: 'advance', ticks: 1 });
        await snapshot(player, s => s.instance_id === 'sewer' && s.tick === tick);
        await village('remove', { alias });
        const revival = await player.waitFor(m => m.type === 'joined');
        assert.equal(revival.npc_id, player.id);
        assert.equal(revival.instance_id, 'village');
        const home = await snapshot(player, s => s.instance_id === 'village' && s.controlled_id === player.id && s.tick === 8);
        assert.ok(home.paused);
        assert.equal(entity(home, player.id).hp, entity(home, player.id).max_hp);
        assert.deepEqual(failures, ['travel_unavailable']);
        console.log('PASS: a blocked revival retries on destination changes with both clocks paused.');
    } finally {
        close();
    }
}

async function checkLateDestination() {
    await run('/world {"alias":"late"}');
    await run('/instance {"args":"create","world":"late","alias":"sewer","map":"sewer","spawn":[0,32]}');
    const { portal } = await run('/portal {"world":"late","port":0}');
    const { join, close } = sessions(new URL(portal));
    try {
        const player = await join('player');
        const initial = await snapshot(player, s => s.controlled_id === player.id);
        const alias = entity(initial, player.id).alias;
        await run('/create {"world":"late","instance":"sewer","item":"guard","alias":"guard","position":[-10,-15]}');
        await run('/set ' + JSON.stringify({ world: 'late', instance: 'sewer', alias, position: [-10, -14], hp: 1 }));
        await run('/time {"world":"late","instance":"sewer","args":"advance","ticks":51}');
        assert.equal((await player.waitFor(m => m.type === 'error')).code, 'travel_unavailable');
        await snapshot(player, s => entity(s, player.id)?.adventurer.last_action?.action === 'travel');
        await run('/instance {"args":"create","world":"late","alias":"village","map":"village","spawn":[-20,16]}');
        const joined = await player.waitFor(m => m.type === 'joined');
        assert.equal(joined.instance_id, 'village');
        assert.equal(joined.npc_id, player.id);
        const revived = await snapshot(player, s => s.instance_id === 'village');
        assert.equal(revived.tick, 0);
        assert.equal(entity(revived, player.id).hp, 100);
        console.log('PASS: creating the missing destination wakes a blocked revival.');
    } finally {
        close();
    }
}

function distanceXZ(a, b) {
    return Math.hypot(a.position[0] - b.position[0], a.position[2] - b.position[2]);
}

async function withDaggerParty(portal, positions, placements, flankStats, check) {
    await withPlayers(portal, positions, async ({ players, setup, advance, invite }) => {
        const [east, west, center] = players;
        await invite(center, east, -Math.PI / 2);
        const party = await invite(center, west, Math.PI / 2);
        checkParty(party, [center, east, west]);
        for (const player of players) {
            await command(player, '/equip {"item":"dagger","equip":true}');
        }
        const [equipped] = await advance(40);
        for (const player of players) {
            assert.equal(entity(equipped, player.id).character.equipment.right, 'dagger');
        }
        if (flankStats) {
            for (const player of [east, west]) {
                await setup('set', { alias: entity(party[0], player.id).alias, stats: flankStats });
            }
        }

        const enemies = [];
        for (const [index, position] of placements.entries()) {
            const { id } = await setup('create', {
                item: 'cockroach', alias: `cockroach-${index}`, position, level: 1,
                stats: flankStats ? { agility: 11 } : {},
            });
            enemies.push(id);
        }
        let frames = await Promise.all(players.map(player => snapshot(player, s => entity(s, enemies.at(-1)))));
        for (const frame of frames) {
            for (const player of players) {
                const actor = entity(frame, player.id);
                assert.equal(actor.hp, actor.max_hp);
            }
            for (const id of enemies) {
                const enemy = entity(frame, id);
                assert.equal(enemy.type, 'cockroach');
                assert.equal(enemy.level, 1);
                assert.equal(enemy.hp, enemy.max_hp);
                assert.equal(enemy.hp, 60);
            }
        }

        const xp = [0, 0, 0];
        const killers = [];
        const actor = id => entity(frames[0], id);
        function checkXp() {
            for (const frame of frames) {
                assert.deepEqual(players.map(player => entity(frame, player.id).character.xp), xp);
            }
        }

        async function strike(...attacks) {
            for (let i = 0; i < 12; i++) {
                if (attacks.every(([player]) => actor(player.id).adventurer.cooldown_ticks === 0 &&
                    frames[0].physics.actors.find(a => a.id === player.id).frame?.phase === 'Ready')) break;
                await wait(1);
            }
            // Track retreating targets before a strike. A thrust
            // locks its aim, so close the gap before committing to it.
            for (let step = 0; step < 15; step++) {
                let approaching = false;
                for (const [player, target] of attacks) {
                    const [x, , z] = actor(player.id).position;
                    const [tx, , tz] = actor(target).position;
                    const yaw = Math.atan2(x - tx, z - tz);
                    const close = distanceXZ(actor(player.id), actor(target)) < 0.94;
                    await command(player, '/aim ' + JSON.stringify({ angle: yaw }));
                    await command(player, '/move ' + JSON.stringify({ forward: close ? 0 : 1, strafe: 0 }));
                    approaching ||= !close;
                }
                if (!approaching) break;
                await wait(1);
            }
            for (const [player, target] of attacks) {
                const [x, , z] = actor(player.id).position;
                const [tx, , tz] = actor(target).position;
                const yaw = Math.atan2(x - tx, z - tz);
                await command(player, '/aim ' + JSON.stringify({ angle: yaw }));
                if (actor(target).hp <= 15) {
                    await command(player, '/move {"forward":1,"strafe":0}');
                    await command(player, '/melee ' + JSON.stringify({action:'prepare',direction:'thrust',yaw,height:0.16}));
                }
            }
            if (attacks.some(([, target]) => actor(target).hp <= 15)) await wait(1);
            for (const [player, target] of attacks) {
                const [x, , z] = actor(player.id).position;
                const [tx, , tz] = actor(target).position;
                const yaw = Math.atan2(x - tx, z - tz);
                await command(player, '/melee ' + JSON.stringify({action:'release',direction:'thrust',yaw,height:0.16}));
            }
            for (let i = 0; i < 7; i++) {
                frames = await advance();
                if (attacks.every(([player]) => actor(player.id).adventurer.last_action.result !== 'swing')) break;
            }
            for (const [player, target] of attacks) {
                await command(player, '/move {"forward":0,"strafe":0}');
                const hit = actor(player.id).adventurer.last_action;
                assert.equal(hit.action, 'melee');
                assert.equal(hit.result, 'hit', JSON.stringify([hit, actor(player.id).position, actor(target).position, actor(target).mob]));
                assert.ok(attacks.some(([, id]) => id === hit.target_id), JSON.stringify([hit, actor(player.id).position, actor(target).position, actor(hit.target_id).position]));
                assert.ok(hit.amount > 0);
                const lastHit = frames[0].hits.findLast(h => h.target_id === hit.target_id);
                if (actor(hit.target_id).hp === 0 && lastHit.source_id === player.id) {
                    killers.push(player);
                    const eligible = players.filter(member => {
                        const teammate = actor(member.id);
                        return teammate.hp > 0 && distanceXZ(teammate, actor(hit.target_id)) <= 20;
                    });
                    for (const member of eligible) {
                        xp[players.indexOf(member)] += Math.floor(25 / eligible.length);
                    }
                    xp[players.indexOf(player)] += 25 % eligible.length;
                }
            }
            checkXp();
        }

        async function finish(...attacks) {
            for (let round = 0; round < 5; round++) {
                const pending = attacks.filter(([, id]) => actor(id).hp > 0);
                if (!pending.length) break;
                await strike(...pending);
            }
            for (const [, id] of attacks) assert.equal(actor(id).hp, 0);
        }

        async function wait(ticks) {
            frames = await advance(ticks);
            checkXp();
        }

        async function waitForDefeat() {
            const interval = flankStats ? 8 : 12;
            for (let i = 0; i < 3 && actor(center.id).hp > 0; i++) {
                await wait(actor(center.id).last_hit_tick + interval - frames[0].tick);
            }
            assert.equal(actor(center.id).hp, 0);
        }

        await check({ players, enemies, actor, strike, finish, wait, waitForDefeat, killers });
        assert.equal(killers.length, enemies.length);
        for (const frame of frames) {
            const total = players.reduce((sum, player) => sum + entity(frame, player.id).character.xp, 0);
            assert.equal(total, 25 * enemies.length);
        }
        for (const id of enemies) await setup('remove', { alias: actor(id).alias });
    });
}

async function checkCockroachFight(portal) {
    const positions = [[-17.6, 0], [-22.4, 0], [-20, 0]];
    const placements = [[-17.6, -0.75], [-22.4, -0.75]];
    await withDaggerParty(portal, positions, placements, null, async ({ players, enemies, actor, strike, finish, wait, killers }) => {
        const [east, west, center] = players;
        await strike([east, enemies[0]], [west, enemies[1]]);
        for (const [i, id] of enemies.entries()) {
            const enemy = actor(id);
            const victim = actor(players[i].id);
            assert.equal(enemy.mob.target_id, victim.id);
            assert.ok(victim.hp < victim.max_hp);
        }
        await command(center, '/aim {"angle":0}');
        await command(center, '/move {"forward":0.5,"strafe":1}');
        await command(east, '/move {"forward":-1,"strafe":0}');
        await wait(5);
        await command(east, '/move {"forward":0,"strafe":0}');
        await command(center, '/move {"forward":0,"strafe":0}');
        await strike([center, enemies[0]]);
        await finish([east, enemies[0]], [west, enemies[1]]);
        if (killers[0] !== killers[1]) {
            assert.deepEqual(players.map(player => actor(player.id).character.xp).sort(), [16, 17, 17]);
        }
        console.log('PASS: three players fought two full-health cockroaches with daggers and shared 50 XP.');
    });
}

const partyPositions = [[-17.6, 0], [-22.4, 0], [-20, 0]];
const cockroachPositions = [[-17.6, -0.75], [-22.4, -0.75], [-19.35, -0.7], [-20.65, -0.7], [-20, 0.75]];

async function checkPartyDefeat(portal) {
    const flankStats = { agility: 26 };
    await withDaggerParty(portal, partyPositions, cockroachPositions, flankStats, async ({ players, enemies, actor, strike, finish, waitForDefeat }) => {
        const [east, west, center] = players;
        const [outerEast, outerWest, innerEast, innerWest, rear] = enemies;
        await strike([east, outerEast], [west, outerWest], [center, rear]);
        assert.equal(actor(center.id).hp, 73);
        for (const id of [innerEast, innerWest, rear]) {
            assert.equal(actor(id).mob.target_id, center.id);
        }

        await finish([east, outerEast], [west, outerWest]);
        assert.ok(actor(center.id).hp > 0);
        assert.equal(actor(center.id).character.xp, 16);
        await waitForDefeat();
        assert.equal(actor(center.id).character.xp, 16);
        for (const id of [innerEast, innerWest, rear]) assert.ok(actor(id).hp > 0);

        await finish([east, innerEast], [west, innerWest]);
        const survivor = players.find(player => player.id === actor(rear).mob.target_id);
        await finish([survivor, rear]);
        assert.equal(actor(center.id).hp, 0);
        assert.equal(actor(center.id).character.xp, 16);
        console.log('PASS: three players fought five cockroaches. The defeated player kept 16 XP and the survivors split the last three rewards.');
    });
}

async function checkPartyRevival(portal, [x, z], inRange) {
    const positions = [[x + 2.4, z], [x - 2.4, z], [x, z]];
    const placements = [[x + 2.4, z - 0.75], [x - 2.4, z - 0.75], [x + 0.65, z - 0.7], [x - 0.65, z - 0.7], [x, z + 0.75]];
    await withDaggerParty(portal, positions, placements, null, async ({ players, enemies, actor, strike, finish, wait, waitForDefeat }) => {
        const [east, west, center] = players;
        const [outerEast, outerWest, innerEast, innerWest, rear] = enemies;
        const defaults = { strength: 1, agility: 1, intelligence: 1, vitality: 1, dexterity: 1 };
        for (const id of [...players.map(player => player.id), ...enemies]) {
            assert.deepEqual(actor(id).stats, defaults);
        }
        await strike([east, outerEast], [west, outerWest], [center, rear]);
        assert.equal(actor(center.id).hp, 73);
        await finish([east, outerEast], [west, outerWest]);
        assert.equal(actor(center.id).character.xp, 16);
        assert.ok(actor(center.id).hp > 0);
        // The three remaining cockroaches attack every twelve ticks.
        await waitForDefeat();
        assert.equal(actor(center.id).respawn_ticks, 50);
        assert.equal(actor(center.id).character.xp, 16);
        await finish([east, innerEast], [west, innerWest]);
        assert.deepEqual(players.map(player => actor(player.id).character.xp), [42, 42, 16]);
        assert.equal(actor(center.id).hp, 0);
        await wait(actor(center.id).respawn_ticks);
        const revived = actor(center.id);
        assert.equal(revived.hp, revived.max_hp);
        assert.equal(revived.character.xp, 16);
        assert.equal(revived.character.equipment.right, 'dagger');
        assert.deepEqual(revived.character.party, [center.id, east.id, west.id]);
        assert.ok(actor(rear).hp > 0);
        const spawnDistance = distanceXZ(revived, actor(rear));
        assert.equal(spawnDistance <= 20, inRange, `Respawn was ${spawnDistance} m from the last cockroach`);
        const survivor = players.find(player => player.id === actor(rear).mob.target_id);
        await finish([survivor, rear]);
        const distance = distanceXZ(actor(center.id), actor(rear));
        assert.equal(distance <= 20, inRange, `Final kill was ${distance} m from the revived player`);
        const [killerXp, partnerXp, revivedXp] = inRange ? [51, 50, 24] : [55, 54, 16];
        const expected = survivor === east ? [killerXp, partnerXp, revivedXp] : [partnerXp, killerXp, revivedXp];
        assert.deepEqual(players.map(player => actor(player.id).character.xp), expected);
        console.log(`PASS: three novices fought five cockroaches. The revived player finished with ${revivedXp} XP at ${distance.toFixed(2)} m from the last kill.`);
    });
}

try {
    assert.deepEqual(await run('/instance {"args":"list"}'), []);
    assert.match((await terminal('/create {"item":"guard","alias":"g","position":[0,0]}')).error, /world required/);
    await run('/world {"alias":"empty"}');
    assert.match((await terminal('/portal {"world":"empty"}')).error, /entry instance/);
    await run('/instance {"args":"create","world":"empty","alias":"arena","map":"test_world","spawn":[-20,16]}');
    const partyPortal = await run('/portal {"world":"empty","port":0}');
    await checkPartyXp(partyPortal.portal);
    await checkPassages();
    await checkLateDestination();
    await checkCockroachFight(partyPortal.portal);
    await checkPartyDefeat(partyPortal.portal);
    await checkPartyRevival(partyPortal.portal, [-20, 0], true);
    await checkPartyRevival(partyPortal.portal, [-12, -6.5], false);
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
    await command(admin, '/enter {}', /only a player controlling their own character/);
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
    await command(admin, '/bow {"action":"start","yaw":0,"pitch":0}', /ability unavailable/);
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
