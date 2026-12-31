# Heavens Protocol v10

[Architecture](architecture.md) · [Server](server.md) · [Client](client.md)

Each portal serves a single world. `GET /portal` returns the world alias, entry instance and map ID. The `X-Heavens-Server-Version` response header identifies the running server build, for example `v0.0.0`. The browser loads the map JSON and GLB under `/maps/{map}/` and connects to `/ws` on the same origin. The [server](server/src/protocol.rs) and [client](client/src/protocol.ts) types define the wire messages.

## Handshake

Send one JSON object per WebSocket text message. The server limits messages to 4096 bytes and allows 10 seconds for each handshake step.

1. Send `{"type":"hello","version":10,"role":"player"}`. The roles `observer` and `superuser` require a matching `token` configured on the server.
2. Receive `{"type":"welcome","version":10,"role":"player","tick_hz":10}`.
3. Send `{"type":"join_instance"}` to enter the default instance. Superusers and observers may specify `instance_id` within this world.
4. Receive `{"type":"joined","instance_id":"village","npc_id":9}`. Observers receive a null ID and have read-only access.
5. The server sends the latest snapshot and streams updates from the selected instance. Walking through a passage or reviving in town after a sewer defeat sends another `joined` on the same socket with the same NPC ID. Reset the snapshot revision and load the map named by the next snapshot. Revisions and ticks belong to each instance.

## Commands

Each command uses the [same syntax as the terminal](server.md#commands-and-startup). The session supplies the world, instance and controlled NPC. The server rejects unauthorized targets. Examples of browser input follow.

```json
{"type":"command","line":"/aim {\"angle\":0.5}"}
{"type":"command","line":"/draw {\"angle\":0.5,\"strength\":0.4,\"offset\":0,\"pitch\":0.1}"}
{"type":"command","line":"/move {\"forward\":1,\"strafe\":0}"}
{"type":"command","line":"/attack {\"kind\":\"melee\"}"}
{"type":"command","line":"/attack {\"kind\":\"melee\",\"aim\":{\"yaw\":0.5,\"height\":1.2}}"}
{"type":"command","line":"/attack {\"kind\":\"melee\",\"slash\":{\"yaw\":0.5,\"height\":1.2}}"}
{"type":"command","line":"/talk"}
{"type":"command","line":"/stats {\"strength\":4}"}
{"type":"command","line":"/choose {\"choice\":\"information\"}"}
{"type":"command","line":"/spend {\"attribute\":\"vitality\"}"}
{"type":"command","line":"/class {\"class\":\"archer\"}"}
{"type":"command","line":"/equip {\"item\":\"bow\",\"equip\":true}"}
{"type":"command","line":"/draw {\"angle\":0.5,\"strength\":1,\"offset\":0,\"pitch\":0.1}"}
{"type":"command","line":"/attack {\"kind\":\"ranged\",\"data\":{\"strength\":1,\"offset\":0,\"pitch\":0.1}}"}
{"type":"command","line":"/attack {\"kind\":\"bolt\",\"data\":{\"pitch\":0,\"draw_started_at_ms\":1700000000000,\"draw_ms\":400}}"}
```

A successful command returns `{"type":"command_result","result":{"queued":4}}` for gameplay input or a result specific to the command. The ID identifies the actor. A later incompatible order from that actor can replace the queued input before the next tick. An invalid command returns an `error` with a code and message. A failed handshake closes the connection.

The browser sends `/draw` with the current yaw when a gesture begins. A bow draw updates `strength` in [0, 1], `offset` in [−π, π] and `pitch` in [−1.5, 1.5] as the gesture changes. These fields default to zero. Set `cancel` to true to end the draw. A draw expires after three seconds of simulation time and ends when control changes. A ranged attack or Double Shot requires a draw and consumes it on release. A draw and release may arrive in the same tick, in that order. Superusers use `/control` with `args` set to `take` or `release` and exactly one of `id` or `alias`.

Forward and strafe accept values from −1 to 1. Angles are radians around Y in [−2π, 2π]. At yaw zero, forward means −Z and right means +X. The client recognizes strokes and sends the attack kind. Ranged attacks supply strength from 0.1 to 1, horizontal offset in radians and pitch from −1.5 to 1.5 radians. Double Shot supplies strength and pitch. Bolt and Fire Bolt supply pitch, draw_started_at_ms and draw_ms. Mend and Greater Mend supply the two draw timing fields. Melee and Heavy Strike take no data. Spell draw durations must be at most 3000 ms. Wait for `character.change` to become null before drawing. The server resolves [movement and combat](server.md#combat-and-gestures).

## Snapshots

Each snapshot replaces the instance's entity list. Match by ID and remove absent entities. `revision` increases on every published change, including joins, placements and control transfers while `tick` is paused. Observers receive revisions in order, including a running tick followed by a pause at that tick. An observer that falls more than 32 revisions behind resumes from the latest snapshot. Players and superusers can skip intermediate revisions. The `controlled_id` field identifies the NPC this session can command, or null during a takeover or observation.

Coordinates are metres with Y up. `map_id` and `map_revision` must match the loaded assets. `safe_zone` indicates combat protection. Each entity has a `stats` object with unsigned `strength`, `agility`, `vitality`, `intelligence`, `dexterity` and `luck` values. Each defaults to 1. Every entity has an alias, a type (`adventurer`, `guard`, `patrol`, `cockroach`, `dummy` or `bullseye`), level, position, yaw, zone, HP and respawn timing. A defeated NPC remains in the list with zero HP.

Each entity has a `resistances` object with a percentage per damage type. Adventurers also have `character` with class, gold, XP, next threshold, points, inventory, equipment, pending change and party IDs, plus `derived` stats. A hit includes `damage_type` and `critical` in the latest action result.

Players receive `physics` with the current terrain, body and weapon boxes. Observers and superusers receive the same data in `debug.physics`. The weapon frame includes `min_height` in metres and the shoulder, elbow and grip coordinates. Normal melee accepts `aim` with locked yaw and height. Melee and Heavy Strike accept `slash` for a horizontal sweep. Supply at most one of these fields. Without either field the server chooses a height using the current facing.

Each entity supplies `body_height`, `control_radius` in metres, `hostile_zones` with the IDs of opposing zone owners and `slowed` for current overlap. The server sets `in_combat` when a hostile zone owner is nearby, including behind the actor. A weapon frame in the `Ready` phase uses this flag to distinguish a raised guard from a relaxed hold. The `Preparing` frame shows the locked start of the attack.

On the contact tick, `frame.impact` supplies the shoulder, elbow, grip, blade rotation in WXYZ order and the elapsed fraction of that tick at contact. This lets the client show a reversal even when the weapon has already returned to `Ready` by the end of the tick.

The optional `attack` records the tick, kind, yaw and strike height for animation. During knockback, `mob.push` gives the impact `tick` and a unit `direction` in world XZ. It is null outside the three-tick interruption. The snapshot's `hits` list retains individual damage results for ten ticks. Each entry gives the tick, source and target IDs, amount and critical flag.

Each entity's `motion` gives cumulative ground travel in metres (`distance`), speed in metres per second (`speed`), the current bow `draw` or null, and signed equipment progress (`gear`). A negative value represents stowing and a positive value represents drawing the replacement. Zero represents rest or the start of a phase. The client uses this state and the weapon frame to evaluate the same skeleton pose as the server.

Each entity's `parts` array lists the skeleton parts in definition order. Each part gives its `name`, independent `hp`, `max_hp` and configured `on_zero` response. Single-body actors have an empty array. A zero-HP part with `remove` disappears until revival. `movement_scale` is the server's injury multiplier for walking, before control-zone slowing. It is 0 for a stopped actor, 0.5 for one or more injured legs with `halve_speed` and 1 otherwise. `can_attack` indicates whether life and part health allow attacks before equipment, resources and cooldown checks.

Each hit lists the distinct part names in `parts`. A single stroke applies the resolved damage once to the actor and once to each struck part, including on simultaneous contacts. The hit's `amount` is the actor HP lost, or the reported damage on a practice target. Single-body hits list no parts.

The physics `outgoing` list names the actors whose outward sweeps ran this tick, including actors defeated later in the tick. The `contacts` object gives per-tick counts of `sweeps`, possible actor `candidates`, evaluated skeleton poses (`evaluations`), early reversals and newly blocked returns (`revisions`) and opposing blade pairs (`clashes`). An actor can have a null weapon frame when a zero-HP response prevents attacks.

The snapshot's `combat_events` list covers the current tick and the previous two ticks. Each entry has an instance-local `id`, a `tick`, the attack `kind`, `source_id`, `source_type`, `origin`, `position`, nullable `weapon` and arrow `strength`. Accepted melee attacks and lunges produce a `swing` event at animation start. Their contacts produce separate results when resolved. Rejected attacks produce no events.

The `result` is `swing`, `launched`, `healed`, `hit`, `protected`, `blocked` or `miss`. A launch and its impact share a `projectile_id`, even when they happen in the same tick. The nullable `surface` distinguishes `entity`, `ground`, `obstacle`, `edge` and `expired`. Contact and healing events capture `target_id`, `target_type`, `armored`, `amount`, `critical` and `killed` at resolution. A projectile that kills its target still produces a combat event. The `from_behind` flag records whether a hit travelled into the target’s rear half at impact. It is false for other events. Luck can produce a critical hit from any direction.

Use the first snapshot after joining as a baseline for sound. Play each subsequent event once. For a manual advance while paused, use only events from the final tick. The longer-lived projectile impact records support rendering.

Snapshots include active projectiles with IDs, positions and velocities. Active projectiles also include the shooter's `source_id` and launch `origin`. Each `projectile_impacts` entry supplies the position, velocity, result and damage. A false `contact` indicates flight expiration in open air. For a body impact, `attached` gives the contact point in the target's local coordinates. The server retains arrow contacts for 310 ticks and magic contacts for 50 ticks. See [combat rules](combat.md) for the timing.

Adventurers carry an `adventurer` block with stamina, mana, cooldown, the latest spell draw timing and the latest action result. `can_talk` tells the client when E can start a conversation with the selected NPC. The initiator's `dialogue` is null outside a conversation. During a conversation it contains `partner_id`, nullable `question` and `reply` strings, and an `options` list ending in `exit`. The client sends the selected option via `/choose`. The smith supplies a gold `price` and offers `buy_sword`, `buy_longbow` and `buy_wand`. Other conversations have a null price and offer `information`, `another`, `again` or `invite`. The recipient sees the inviter’s ID in `adventurer.invitation` and responds with `/party {"action":"accept","inviter":9}` or `decline`. Use `/party {"action":"leave"}` to leave. A failed `/talk` reports `out_of_reach` or `busy` in `last_action`. Guards, patrols and cockroaches carry a `mob` block with behavior and current target ID. Observers additionally receive `debug` with patrol routes and simulation step duration.
