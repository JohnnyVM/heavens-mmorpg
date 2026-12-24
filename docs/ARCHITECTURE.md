# Architecture

## Constraints and status

The game is browser-based, with a Rust server, a 10 Hz simulation and a persistent multiplayer world. The client uses a Rust WebAssembly module for displayed entity transform interpolation and TypeScript/Three.js WebGPU for the scene and GPU drawing. Durable persistence is not implemented.

## Existing implementation

The Rust Axum/Tokio process exposes health, map files and JSON WebSocket sessions. One runtime owns an in-memory world; a bounded command channel receives join, leave and movement intents and a watch channel publishes immutable latest snapshots. A fixed-step timer advances the world and patrol, including with no clients. IDs are session-local; one instance supports up to 32 players. World geometry, spawn, bounds, obstacles, zone and patrol come from checked-in JSON; matching GLB is served by the same server. Rectangular collision and player movement are calculated on the server.

The Vite TypeScript browser app initializes the Rust `world-display` WebAssembly module before allowing a connection. It calculates smoothed positions and yaw from server snapshot targets on each animation frame; Three.js owns the scene, camera and GPU rendering. A missing or invalid module stops startup with an error. The app loads that GLB into Three.js WebGPURenderer, checks WebGPU availability, and uses an independently animated camera and smoothed remote entities. Input sends movement intent, not positions. Observer mode is read-only and uses a development token. The client handles WebSocket closure and allows reconnect. The wire contract and handshake are in `protocol/README.md`; full snapshots synchronize state and map revision. The server validates movement ranges, sequence and input expiry, but no production authentication or secure deployment is provided.

HTTP status and stderr/startup messages give basic errors; socket protocol errors are returned to clients. Fatal bind/configuration errors propagate. Map assets are compiled in, so invalid built-in metadata is a startup programming error. Unit, map, protocol smoke and browser smoke tests are present; see status for actual execution. Local-only origin checks and observer token are development controls, not production security.

## Connected zones

The server validates that the ordered zone rectangles cover the map from south to north without gaps or interior overlaps. Each snapshot derives zone membership from the entity's current position. The client displays the server's zone name in the HUD and observer entity list. Map generation uses the same rectangles for terrain and the observer overlay reads them from metadata. See [ADR 0003](adr/0003-connected-zones.md).

## Combat and encounters

The simulation owner validates sequenced actions and resolves hits against authoritative positions. `world/combat.rs` owns resources, cooldowns and gesture recognition. `world/monsters.rs` selects targets before moving any monster, shares eligible targets with nearby allies and resolves attacks. Both use the map's segment intersection check. The browser draws strokes and displays snapshot results. See [ADR 0004](adr/0004-authoritative-combat.md).

## Encounter verification

The optional `scenarios` build binds to a private loopback port and accepts typed setup and tick requests through the parent process's pipes. The world owner validates edits and advances the same simulation used by normal sessions. The runner sends gameplay input over WebSockets and compares snapshots across clients. See [ADR 0005](adr/0005-scenario-control.md) and the [scenario guide](SCENARIO_TESTING.md).

## Proposed evolution

Continue server-authoritative gameplay, simulation/presentation separation, explicit versioned messages, independent rendering frequency, testable simulation and extensible entities. Improve interpolation as needed. Persistent world state, storage, schema and recovery need design and validation. No storage implementation or production trust boundary is implied. Assess authentication, rate limiting, secure transport and resource limits before external deployment. Existing one-process instance ownership is sufficient for the current milestone; do not assume distributed infrastructure.

## Limitations

No durable persistence, production security, interest management or client prediction. Monsters pursue along direct paths with a clear route back to their starting point. WebAssembly handles presentation transforms, not the entire rendering engine. Entire-instance snapshots and local IDs are provisional. Browser/GPU and multiplayer behavior must be validated on the target machine. See `milestone-a.md` for the established milestone and `PROJECT_STATUS.md` for current evidence.
