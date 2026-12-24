# Architecture

## Constraints and status

The game is browser-based, with a Rust server, a 10 Hz simulation and a persistent multiplayer world. The client uses a Rust WebAssembly module for displayed entity transform interpolation and TypeScript/Three.js WebGPU for the scene and GPU drawing. Durable persistence is not implemented.

## Existing implementation

The Rust Axum/Tokio process exposes health, map files and JSON WebSocket sessions. One runtime owns an in-memory world; a bounded command channel receives join, leave and movement intents and a watch channel publishes immutable latest snapshots. A fixed-step timer advances the world and patrol, including with no clients. IDs are session-local; one instance supports up to 32 players. World geometry, spawn, bounds, obstacles, zone and patrol come from checked-in JSON; matching GLB is served by the same server. Rectangular collision and player movement are calculated on the server.

The Vite TypeScript browser app initializes the Rust `world-display` WebAssembly module before allowing a connection. It calculates smoothed positions and yaw from server snapshot targets on each animation frame; Three.js owns the scene, camera and GPU rendering. A missing or invalid module stops startup with an error. The app loads that GLB into Three.js WebGPURenderer, checks WebGPU availability, and uses an independently animated camera and smoothed remote entities. Input sends movement intent, not positions. Observer mode is read-only and uses a development token. The client handles WebSocket closure and allows reconnect. The wire contract and handshake are in `protocol/README.md`; full snapshots synchronize state and map revision. The server validates movement ranges, sequence and input expiry, but no production authentication or secure deployment is provided.

HTTP status and stderr/startup messages give basic errors; socket protocol errors are returned to clients. Fatal bind/configuration errors propagate. Map assets are compiled in, so invalid built-in metadata is a startup programming error. Unit, map, protocol smoke and browser smoke tests are present; see status for actual execution. Local-only origin checks and observer token are development controls, not production security.

## Proposed evolution

Continue server-authoritative gameplay, simulation/presentation separation, explicit versioned messages, independent rendering frequency, testable simulation and extensible entities. Improve interpolation as needed. Persistent world state, storage, schema and recovery need design and validation. No storage implementation or production trust boundary is implied. Assess authentication, rate limiting, secure transport and resource limits before external deployment. Existing one-process instance ownership is sufficient for the current milestone; do not assume distributed infrastructure.

## Limitations

No durable persistence, production security, interest management, client prediction or authoritative combat. WebAssembly handles presentation transforms, not the entire rendering engine. Entire-instance snapshots and local IDs are provisional. Browser/GPU and multiplayer behavior must be validated on the target machine. See `milestone-a.md` for the established milestone and `PROJECT_STATUS.md` for current evidence.
