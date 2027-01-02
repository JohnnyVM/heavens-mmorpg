# Heavens Protocol v14

[Architecture](architecture.md) · [Server](server.md) · [Client](client.md)

Each portal serves a single world. `GET /portal` returns the world alias, entry instance and map ID. The `X-Heavens-Server-Version` response header identifies the running server build, for example `v0.0.0`. The browser loads the map JSON and GLB under `/maps/{map}/` and connects to `/ws` on the same origin. The [server](server/src/protocol.rs) and [client](client/src/protocol.ts) types define the wire messages.

## Handshake

Send one JSON object per WebSocket text message. The server limits messages to 4096 bytes and allows 10 seconds for each handshake step.

1. Send `{"type":"hello","version":14,"role":"player"}`. The roles `observer` and `superuser` require a matching `token` configured on the server.
2. Receive `{"type":"welcome","version":14,"role":"player","tick_hz":10}`.
3. Send `{"type":"join_instance"}` to enter the default instance. Superusers and observers may specify `instance_id` within this world.
4. Receive `{"type":"joined","instance_id":"village","npc_id":9}`. Observers receive a null ID and have read-only access.
5. The server sends the latest snapshot and streams updates from the selected instance. Using the Village door, climbing the sewer stairs or reviving in town after a sewer defeat sends another `joined` on the same socket with the same NPC ID. Reset the snapshot revision and load the map named by the next snapshot. Revisions and ticks belong to each instance.

## Commands

Each command uses the [same syntax as the terminal](server.md#commands-and-startup). The session supplies the world, instance and controlled NPC. The server rejects unauthorized targets. Examples of browser input follow.

```json
{"type":"command","line":"/aim {\"angle\":0.5}"}
{"type":"command","line":"/move {\"forward\":1,\"strafe\":0}"}
{"type":"command","line":"/melee {\"action\":\"prepare\",\"direction\":\"upper_right\",\"yaw\":0.5,\"height\":1.2}"}
{"type":"command","line":"/melee {\"action\":\"release\",\"direction\":\"thrust\",\"yaw\":0.5,\"height\":1.2}"}
{"type":"command","line":"/guard {\"active\":true}"}
{"type":"command","line":"/evade {\"direction\":\"back\"}"}
{"type":"command","line":"/lunge {}"}
{"type":"command","line":"/talk {}"}
{"type":"command","line":"/enter {}"}
{"type":"command","line":"/stats {\"strength\":4}"}
{"type":"command","line":"/choose {\"choice\":\"information\"}"}
{"type":"command","line":"/spend {\"attribute\":\"vitality\"}"}
{"type":"command","line":"/class {\"class\":\"archer\"}"}
{"type":"command","line":"/equip {\"item\":\"bow\",\"equip\":true}"}
{"type":"command","line":"/bow {\"action\":\"start\",\"yaw\":0.5,\"pitch\":0.1}"}
{"type":"command","line":"/bow {\"action\":\"aim\",\"yaw\":0.6,\"pitch\":0.1}"}
{"type":"command","line":"/bow {\"action\":\"release\",\"yaw\":0.6,\"pitch\":0.1}"}
{"type":"command","line":"/attack {\"kind\":\"bolt\",\"data\":{\"pitch\":0,\"draw_started_at_ms\":1700000000000,\"draw_ms\":400}}"}
```

A successful command returns `{"type":"command_result","result":{"queued":4}}` for gameplay input or a result specific to the command. The ID identifies the actor. A later incompatible order from that actor can replace the queued input before the next tick. An invalid command returns an `error` with a code and message. A failed handshake closes the connection.

Forward and strafe accept values from -1 to 1. Yaw is in radians around Y in [-2π, 2π]. At yaw zero, forward means -Z and right means +X. Pitch accepts [-1.5, 1.5] radians.

- `/melee` accepts `prepare` and `release` with yaw, height in metres and a direction. The available directions are `overhead`, `upper_left`, `upper_right`, `lower_left`, `lower_right`, `thrust` and `punch`. The server checks the weapon and reachable height. A release can be sent alone for a tap. A new aim cannot redirect a committed strike. See [melee direction and aim](combat.md#direction-and-aim) for the mapping and weapon restrictions.
- `/bow` accepts `start`, `aim` and `release` with yaw and pitch. A release consumes the live draw. The server computes strength and sway from the draw clock and movement. A same-tick press and release cancels. See [bow draw and release](combat.md#bow-draw-and-release) for the firing threshold and stamina costs.
- Both weapon commands accept `cancel` without aim fields. A connected controller refreshes held preparation, draw or guard within five ticks. Scripts hold until a state change, cancellation or exhaustion.
- `/guard` sets `active` to true or false. `/evade` takes `left`, `right` or `back`. `/lunge` is for controlled slimes and cockroaches. A controlled goblin accepts movement, aim, mace cuts and guard. Its mace can aim from ground level to 1.193 m.
- `/attack` accepts spells. Bolt and Fire Bolt supply pitch, draw_started_at_ms and draw_ms. Mend and Greater Mend supply the two draw timing fields. Spell draw durations must be at most 3000 ms.
- `/equip` takes 10 ticks to stow or draw a weapon and 20 ticks to replace one. Wait for `character.change` to become null before using equipment.

The Village passage sets `requires_interaction` in the map JSON. The owner of a living adventurer can send `/enter` while facing the door from the marked approach. The Heavens server checks eligibility again before transferring the character. The sewer stairs use proximity for the return trip.

Superusers use `/control` with `args` set to `take` or `release` and exactly one of `id` or `alias`. See [combat rules](combat.md) for action costs and timing.

## Snapshots

Each snapshot replaces the instance's entity list. Match by ID and remove absent entities. `revision` increases on every published change, including joins, placements and control transfers while `tick` is paused. Observers receive revisions in order, including a running tick followed by a pause at that tick. An observer that falls more than 32 revisions behind resumes from the latest snapshot. Players and superusers can skip intermediate revisions. The `controlled_id` field identifies the NPC this session can command, or null during a takeover or observation.

Coordinates are metres with Y up. `map_id` and `map_revision` must match the loaded assets. `safe_zone` indicates combat protection. Each entity has a `stats` object with unsigned `strength`, `agility`, `vitality`, `intelligence`, and `dexterity` values. Each defaults to 1. Every entity has an alias, a type (`adventurer`, `guard`, `patrol`, `cockroach`, `goblin`, `dummy` or `bullseye`), level, position, yaw, zone, HP and respawn timing. A defeated NPC remains in the list with zero HP.

Each entity has a `resistances` object with a percentage per damage type. Adventurers also have `character` with class, gold, XP, next threshold, points, inventory, equipment, pending change and party IDs, plus `derived` stats. A hit includes `damage_type` and `critical` in the latest action result.

Players receive `physics` with the current terrain, body and weapon boxes. Observers and superusers receive the same data in `debug.physics`. The weapon frame includes `min_height` in metres and the shoulder, elbow and grip coordinates.

Each entity supplies `body_height`, `training` and `in_combat`. The nullable `dialogue_role` identifies a placed `guide` or `smith`, independent of the current conversation. A ready weapon lifts near a visible opponent. The `Guard` frame shows an active defense. The `Preparing` frame shows the current direction, which locks on release.

The `combat` object reports `phase`, `direction`, `started_tick`, `guard_since`, `riposte_until`, `exhausted_until` and `exhaustion_count`. Phases are ready, preparing, swing, return, guard, draw and evade. The exhaustion count advances on each failed stamina payment so clients can flash the stamina meter even after skipped revisions. A failed melee release can leave the phase at `preparing` while the exhaustion timer runs.

On the contact tick, `frame.impact` supplies the shoulder, elbow, grip, blade rotation in WXYZ order and the elapsed fraction of that tick at contact. This lets the client show a reversal even when the weapon has already returned to `Ready` by the end of the tick.

The optional `attack` records the tick, kind, yaw and strike height for animation. The `mob.interrupted_at` field gives the tick of the hit during a three-tick interruption and is null otherwise. The snapshot's `hits` list retains individual damage results for ten ticks. Each entry gives the tick, source and target IDs, amount and critical flag.

Each entity's `motion` gives cumulative ground travel in metres (`distance`), speed in metres per second (`speed`), the current bow `draw` or null, and signed equipment progress (`gear`). A negative value represents stowing and a positive value represents drawing the replacement. Zero represents rest or the start of a phase. The client uses this state and the weapon frame to evaluate the same skeleton pose as the server.

The `motion.left_hand` value selects a `relaxed`, `raised`, `support` or `occupied` pose. A free hand supports a sword or mace when both arms can attack. It follows the handle 0.115 m toward the pommel within reach and returns toward a raised pose as the weapon moves beyond reach. Equipment transitions and bow poses take precedence. An unarmed dialogue NPC at rest can have a null weapon frame.

Each entity's `parts` array lists the skeleton parts in definition order. Each part gives its `name`, independent `hp`, `max_hp` and configured `on_zero` response. Single-body actors have an empty array. A zero-HP part with `remove` disappears until revival. `movement_scale` is the server's injury multiplier for walking and evasion. It is 0 for a stopped actor, 0.5 for one or more injured legs with `halve_speed` and 1 otherwise. `can_attack` indicates whether life and part health allow attacks before equipment, resources and cooldown checks.

Each hit links to its combat event through `event_id`, even after the event expires. The hit lists the distinct part names in `parts`. Each part takes its own resolved damage once. The actor takes the highest resolved amount once. The hit's `amount` is the actor HP lost, or the reported damage on a practice target. Single-body hits list no parts.

The physics `outgoing` list names the actors whose outward sweeps ran this tick, including actors defeated later in the tick. The `contacts` object gives per-tick counts of `sweeps`, possible actor `candidates`, evaluated skeleton poses (`evaluations`), early reversals and newly blocked returns (`revisions`) and opposing blade pairs (`clashes`). An actor can have a null weapon frame when a zero-HP response prevents attacks.

The snapshot's `combat_events` list covers the current tick and the previous two ticks. Each entry has an instance-local `id`, a `tick`, the attack `kind`, `source_id`, `source_type`, `origin`, `position`, nullable `weapon` and arrow `strength`. Accepted melee attacks and lunges produce a `swing` event at animation start. Their contacts produce separate results when resolved. Rejected attacks produce no swing or launch events.

The `result` is `swing`, `launched`, `healed`, `hit`, `protected`, `blocked` or `miss`. A launch and its impact share a `projectile_id`, even when they happen in the same tick. The nullable `surface` distinguishes `entity`, `ground`, `obstacle`, `edge` and `expired`. Contact and healing events capture `target_id`, `target_type`, `armored`, `amount`, `critical` and `killed` at resolution. A projectile that kills its target still produces a combat event. The `from_behind` flag records whether a hit travelled into the target’s rear half at impact. It is false for other events. Only a spell hitting from behind can score a critical hit.

For a hit, `parts` matches the linked hit record. `armored` is true when the strike touches a covered torso, including a mixed hit on the torso and an exposed limb. Other events have an empty part list and no armor flag set.

The nullable `defense` identifies the outcome of an interception. A held block reports `guard`, a timed block reports `parry`, and a blade pair reports one `clash` with the other wielder as `target_id`. An unpaid interception emits a separate `blocked` event with `defense` set to `break`. The attack continues and can produce a later hit with its own event ID. A teammate stopping a strike has no defense outcome.

The nullable `direction` is the normalized world-space direction of travel at contact. Melee effects use a sampled blade direction and a visual anchor in `position`. For body, guard and blade contacts the anchor projects the contacted box center onto the blade segment. Terrain uses the blade center with the ground height fixed for floor contacts. Lunges use the moving body center. These estimates serve presentation only.

Use the first snapshot after joining as a baseline for sound. Play each subsequent event once. For a manual advance while paused, use only events from the final tick. The longer-lived projectile impact records support rendering.

Snapshots include active projectiles with IDs, positions and velocities. Active projectiles also include the shooter's `source_id` and launch `origin`. Each `projectile_impacts` entry supplies the position, velocity, result and damage. A false `contact` indicates flight expiration in open air. For a body impact, `attached` gives the contact point in the target's local coordinates. The server retains arrow contacts for 310 ticks and magic contacts for 50 ticks. See [combat rules](combat.md) for the timing.

Adventurers carry an `adventurer` block with stamina, mana, cooldown, the latest spell draw timing and the latest action result. `can_talk` tells the client when E can start a conversation with the selected NPC. `can_enter` indicates that the player can use the door. The initiator's `dialogue` is null outside a conversation. During a conversation it contains `partner_id`, nullable `question` and `reply` strings, and an `options` list ending in `exit`. The client sends the selected option via `/choose`. The smith supplies a gold `price` and offers `buy_sword`, `buy_longbow` and `buy_wand`. Other conversations have a null price and offer `information`, `another`, `again` or `invite`. The recipient sees the inviter’s ID in `adventurer.invitation` and responds with `/party {"action":"accept","inviter":9}` or `decline`. Use `/party {"action":"leave"}` to leave. A failed `/talk` reports `out_of_reach` or `busy` in `last_action`. All monsters carry a `mob` block with behavior and current target ID. During `investigate`, the ID identifies the lost target while the monster searches its last known position. A `goblin` also reports `mob.stamina` out of 100. It carries a fixed right-hand mace and has no `character` or `adventurer` block. Observers additionally receive `debug` with patrol routes and simulation step duration.
