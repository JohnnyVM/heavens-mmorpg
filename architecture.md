# Heavens architecture

The Heavens server starts with a terminal and an empty world registry. A startup script or operator can load worlds and open a portal for each one. Every instance has its own simulation, clock, command queue and latest snapshot. The server decides movement, visibility and combat.

For local setup and controls, see the [README](README.md).

The [combat guide](combat.md) specifies current gameplay, timing and verification cases. The [server guide](server.md#map-and-movement) covers movement and collision. The [3D physics and game engine design](docs/physics.md) describes the redesign and solver work.

## System diagram

```mermaid
flowchart LR
    Terminal["Terminal or script"] --> Commands["Command registry"]
    Browser["Browser input or console"] --> Portal["World portal"]
    Portal --> Commands
    Commands --> Registry["World and instance lookup"]
    Registry --> A["Instance A"]
    Registry --> B["Instance B"]
    Map["Shared map"] --> A
    Map --> B
    A -->|"Instance A snapshots"| Portal
    B -->|"Instance B snapshots"| Portal
    Portal --> Browser
    Browser --> Display["WebAssembly transforms and Three.js"]
```

## Where to make a change

| Guide | Responsibility | Entry point |
| --- | --- | --- |
| [Server](server.md) | Instance ownership, entity lifetimes, movement, combat and monster behavior | [server/src/main.rs](server/src/main.rs) |
| [Combat](combat.md) | Weapon actions, defenses, hit resolution, resources and verification | [Instance tick](server/src/world.rs) and [combat](server/src/world/combat.rs) |
| [Client](client.md) | Input, session UI, camera, entity presentation and WebGPU rendering | [client/src/main.ts](client/src/main.ts) |
| [Protocol](Protocol.md) | Handshake, message fields, validation, snapshots and errors | [Server types](server/src/protocol.rs) and [Client types](client/src/protocol.ts) |

Change a gameplay rule in the simulation. For example, the server derives safe-zone membership from the NPC’s position and uses it for combat protection. The browser offers third person only to superusers, regardless of zone.

When a change crosses the wire, update both message definitions and the protocol guide. The protocol version identifies the message contract. The map revision identifies the content that both sides must load.


## From a key press to a shared result

1. Holding W sends a `/move` command every 50 ms. Mouse movement sends `/aim` when yaw changes. The in-game terminal and scripts use these same commands.
2. The portal identifies the session and checks permissions. Each instance has one Tokio task that owns mutable simulation state. It resolves the controlled NPC and validates input before queuing it.
3. Before the next tick, each actor's newer orders replace duplicate or incompatible ones. The instance applies the remaining commands in order, advances movement and resolves autonomous behavior. Pausing an instance leaves its queue available.
4. The runtime publishes a complete frame through a Tokio watch channel. A slow connection can skip frames and recover from the next complete list. A revision distinguishes changes made at the same tick.
5. The browser updates the HUD from the frame. WebAssembly smooths the models and Three.js draws the scene at the browser's frame rate.

## Shared resources

[World 1](resources/worlds/world1.json) names the [Village instance](resources/instances/village.json) as its entry. That instance supplies the spawn, guide, smith and practice targets. [The Village map](resources/maps/village/village.json) defines the bounds, zones and obstacles. Its [GLB](resources/maps/village/village.glb) supplies the visible geometry. The server reads these files on world load and shares the map assets between instances in that world.

To change the map, edit the JSON, increment `revision` and run `python tools/generate_map.py` from the repository root. The [generator](tools/generate_map.py) writes the GLB with the same map ID and revision. Run `python tests/test_map.py`, reload the world in a fresh server and reload the browser. The client checks the GLB metadata against the JSON and checks each snapshot against the loaded map.

## Current scope and open decisions

Entity IDs and parties span a world. Each session receives snapshots of its current instance. The Village and sewer share characters through a two-way passage and use separate clocks. Restarting the process clears all worlds. The observer and superuser tokens and local origin checks serve development sessions.

The current encounter values are provisional. The following decisions remain open.

- Further skill progression, weapon proficiency and class balance.
- Gesture sampling, recognition tolerances and accessibility, spell selection, failure effects, costs and balance.
- Monster threat, cooperation and encounter balance.
- Loot contention and pickup, professions, recipes, trading, repairs and death penalties.
- PvP inclusion and zone rules, persistent identity, storage, durability and recovery.
- Which additional presentation or rendering responsibilities should move into WebAssembly.

