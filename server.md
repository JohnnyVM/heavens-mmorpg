# Heavens server

[Architecture](architecture.md) · [Client](client.md) · [Protocol](Protocol.md) · [Glossary](CONTEXT.md)

## Commands and startup

The [command registry](server/src/command.rs) defines syntax and privileges for the terminal, startup scripts and browser. Use one command per line with a JSON object. Blank lines and lines beginning with `#` are ignored in scripts. `/help` lists the available commands. The server awaits each result. A script failure reports the file and line and exits with a nonzero status. A terminal error leaves the session open.

The [normal startup script](scripts/normal.hvn) loads World 1, resumes Village and the sewer, and opens its portal. To start from an empty world instead, use these commands.

```text
/world {"alias":"demo"}
/instance {"args":"create","world":"demo","alias":"arena","map":"test_world","spawn":[-20,16]}
/create {"world":"demo","instance":"arena","item":"guard","alias":"west","position":[-20,-5],"angle":0,"level":1}
/instance {"args":"list","world":"demo"}
/time {"world":"demo","instance":"arena","args":"resume"}
/portal {"world":"demo","port":3000}
```

A world resource in `resources/worlds` maps instance aliases to definitions in `resources/instances`. The first dynamically created instance is the entry unless another is selected with `"entry":true` before opening the portal. Each portal needs its own port. The default comes from `HEAVENS_BIND_ADDR` (127.0.0.1:3000). A port of zero selects an available port.

A saved instance's `elements` use the same placement fields as `/create`. The supported items are `adventurer`, `guard`, `patrol`, `cockroach`, `dummy` and `bullseye`. Practice targets require a training area. A patrol needs a closed route with at least two points starting at its position. `/remove` takes an alias. Changes affect the running instance. Terminal commands targeting an instance require `world` and `instance`. Browser commands use the joined instance automatically.

## Control and time

The local operator can issue all commands. A superuser can create, remove, take and release entities in the joined instance. Ordinary users can use `/help` and issue gameplay commands for their own NPC. Observers have read-only access. The server checks privileges for each command.

In the superuser terminal, enter `/stats {"strength":4}` to push strength-1 Porings. The command changes only the supplied attributes of your controlled adventurer. Each value must be an integer from 0 to 65535. Press F3 to see the current values.

The [Entity interface](server/src/world/entity.rs) handles movement and aim for every actor. Each type defines its abilities. An NPC can use ranged attacks and gestures. A guard, patrol monster or cockroach can use a lunge. Both accept the same commands from a script or a user in control.

Login creates a basic novice at the instance spawn and assigns control in the same instance task. Disconnect removes that novice. An operator or superuser must specify exactly one entity ID or local alias for each takeover or release. For example, `/control {"args":"take","id":3}` and `/control {"args":"release","alias":"west"}` target the same guard if its ID is 3. A takeover clears pending input and suspends autonomous behavior. The previous user can watch until control returns. An operator-created adventurer starts under script control. Guards and patrols start with autonomous behavior.

Every instance starts paused at tick zero. `/time` accepts `stop`, `resume` and `advance` with 1–1000 `ticks` while paused. At 10 Hz the [runtime](server/src/runtime.rs) prioritizes due ticks over commands. During a pause, joins, setup changes and control transfers publish new snapshot revisions immediately. Gameplay commands wait for the next tick. Each actor keeps its latest movement, facing, and choice of attack, equipment change or conversation start. A strike or shot carries its own aim. Later look updates steer movement while the committed path stays locked. The remaining orders run in arrival order before movement and autonomous behavior.

## Scripted encounters

The [test script](scripts/test.hvn) loads the [test world](resources/worlds/test.json) with separate instances for chase, flight, immobilization, cooldown and combat. It also checks placement equivalence, independent clocks, takeover, conversation exclusivity, fence collision and crowded monster spawns. Run it with `--exit-after-script` for automation.

```text
/create {"world":"test","instance":"arena","item":"adventurer","alias":"hero","position":[-20,-1]}
/set {"world":"test","instance":"arena","alias":"hero","immobilized":true}
/time {"world":"test","instance":"arena","args":"advance","ticks":3}
/verify {"world":"test","instance":"arena","alias":"hero","tick":3,"hp":100,"position":[-20,-1]}
```

`/set` accepts level, position, angle, HP, stamina, mana and immobilization where applicable. A `stats` object on placement or `/set` supplies the six attributes, with omitted values defaulting to 1. A guard with `"peaceful":true` stays in place and does not initiate combat. `/verify` checks all supplied fields, including existence, tick, pause state, target alias, behavior, action and result. Position tolerance defaults to 0.001 m. Use `distance_from` with `min_distance` or `max_distance` for relative checks. Failed checks report expected and actual values.

Defeat keeps the NPC and its level. Adventurers return to their spawn after 50 ticks with full health and resources. Players defeated in the sewer revive in Village. Monsters return after 100 ticks. IDs are unique within the world and persist across passages.

## Map and movement

The [map JSON](resources/maps/village/village.json) uses metres and XZ pairs. The server validates the zone layout on load. Each zone spans the full map width, names are unique and the strips meet edge to edge from south to north. On a shared boundary the southern zone wins. Crossing a boundary keeps the same entity and connection.

The map's `areas` add overlapping attributes to the named regions. A `safe` area protects NPCs and excludes monsters. The whole Village is safe and the fenced training yard permits practice attacks. A `pasture` confines monsters spawned there. A `spawn` area is the preferred location for arrivals and respawns. Actors never overlap. The instance spawn must be walkable and inside a spawn area.

`/create` and `/set` require an unoccupied position. `/spawn` takes the same fields as `/create` and uses the arrival rules. Login, spawn and revival try the preferred position first, then search the spawn area and nearby map positions on a 0.1 m grid. A respawn waits if no legal position is available.

At yaw zero, forward points along −Z and right along +X. The server rotates the movement axes by yaw and divides by the greater of 1 and their combined length. Full-speed movement covers 0.45 m per tick, including diagonals. Input older than five ticks stops moving the adventurer.

Movement uses the [actor's body dimensions](combat.md#bodies-and-movement). Each step checks the body against map bounds, obstacles and other living actors. The solver sweeps the full displacement and removes the component into the contact surface so actors can slide along walls. A commanded move can push weaker actors. The displacement is the requested step multiplied by the smallest Strength advantage in the group divided by one plus that advantage. Walls, immobilized actors and actors of equal or greater Strength stop the push.

## Conversations

`/talk` selects the closest living NPC in front of the initiator within 2.5 m, with a lateral tolerance of 1.1 m and a clear path. Each participant can belong to one conversation. The initiator stops moving and uses `/choose` to advance or exit. The other NPC can keep playing. The conversation ends on exit, loss of range or sight, defeat, removal or a control change. A player can invite another player to a party through this conversation. The recipient must accept while it remains open.

## Combat and gestures

The [combat rules](combat.md) list weapon reach, defense, attack timing, damage, knockback, resources and projectile lifetimes.

The server checks cooldown, plaza protection and resources before spending the cost. Safe areas permit healing. The training yard also permits attacks against practice targets. Agility shortens weapon recovery and Dexterity shortens spell cooldowns. Exhaustion stops stamina recovery for six ticks. Mana recovers independently. Adventurers recover one HP every ten seconds while wounded.

The server resolves melee and projectiles after movement, then advances monster lunges. The browser recognizes gestures, records the spell draw's start and duration, and cancels spell gestures after three seconds. The server checks movement when a spell is cast.

The [damage calculation](server/src/world/damage.rs) applies weapon scaling and rear spell criticals, subtracts fixed defense, then applies part armor and resistance before rounding down. A hit can deal zero damage. Practice targets report damage without losing HP or awarding XP.

The last hit awards XP and gold. Living party members in the same instance within 20 metres share both, with the remainder going to the killer. Each level grants three points. Players can spend them and choose a class from level 5 in the safe plaza. The cap is level 10. An operator can grant equipment with `/grant {"world":"live","instance":"village","alias":"novice-9","item":"sword"}`.

## Monster decisions

1. **Select.** A living adventurer outside the plaza must be visible and within 14 m of the monster's home. A new target normally enters within 6 m. Existing targets and adventurers with recorded threat can qualify farther away. Highest accumulated damage wins, then shortest distance, then lowest ID.
2. **Assist.** A monster without a direct target can adopt an ally's target within 7 m of that ally if it sees both the ally and the eligible adventurer. All direct choices are computed before assistance, so help travels one hop per tick.
3. **Act.** At 15 HP or less, or against a adventurer at least five levels higher, the monster flees. Otherwise it chases until the gap between bodies is at most 0.5 m, then lunges for 9 base damage. At 1 agility the interval is 12 ticks. At 11 agility it is 8 ticks. Chase and flight use 3 m/s. Each move must stay outside the plaza and preserve a clear route home.
4. **Return.** Without a target, a monster returns at 2 m/s, recovers at home and clears threat. Guards in the pasture wander near their spawn. The patrol resumes its route and updates home as it walks. It takes a local detour around actors on a leg and skips an occupied waypoint. During pursuit, home remains the point where it left the route.
