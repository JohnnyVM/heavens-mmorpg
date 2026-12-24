# Milestone A — Live World Foundation

## Decisions and scope

Confirmed project decisions: Rust single world server; custom application protocol and browser client; isolated instances with shared simulation logic; predefined maps; TypeScript and Three.js; WebGPU only; first-person gameplay, optional third-person safe zones, privileged live observer camera; maintainability before legacy compatibility. All code and comments in English.

Implementation defaults adopted for A: Tokio, Axum, WebSocket, JSON/Serde, Vite, 10 Hz simulation, full snapshots, plain structs, one instance, in-memory state, conservative rectangular collision, dev-only token for observer access. These choices favor simplicity and are not performance benchmarks. No redundant renderer abstraction, ECS, binary codec, database, or microservice system.

The original 20 Hz implementation default was superseded by the project requirement for 10 Hz. Rust WebAssembly now calculates entity display transforms; Three.js remains responsible for scene and WebGPU drawing.

## Runtime

A bounded command queue separates networking from a single owner of mutable state. The runtime ticks with a fixed 100 ms simulation step even with zero players, skipping catch-up bursts after a scheduler delay. It produces immutable snapshots via `watch`. Every socket receives the latest available snapshot without holding the world lock. A player join creates an entity; close removes it. Observer authorization occurs before subscription and no observer receives a player ID. Input validation, diagonal normalization, stale input expiry, map boundaries, collisions and zone membership are server-side. The client only draws and sends intent.

## Rendering

One Three.js rendering implementation for both roles, with Rust WebAssembly smoothing entity positions and yaw on each animation frame. The test map uses shared GLB geometry and map JSON generated from the same authoritative rectangles. All views share the scene, entity representations and smoothing. The camera controller switches modes independently of the renderer. The official client enforces server-computed zone eligibility and uses a static-scene raycast to shorten third-person camera distance around obstacles. Observer camera movement is local and never a gameplay command.

## Acceptance checklist (verify on target environment)

- [x] Rust build succeeds; unit tests pass.
- [x] Client dependency install, type checking and Vite build succeed.
- [x] Rust instance ticks with no clients; patrol moves autonomously.
- [x] Node smoke test passes (authorization, read-only observer, movement, shared state, disconnect).
- [ ] Browser draws the GLB with WebGPU and rejects unavailable WebGPU.
- [x] Two browser windows see the same live entity positions.
- [ ] WASD and mouse work, obstacles and map bounds block the player.
- [ ] Safe-zone third person can be toggled; leaving restores first person.
- [ ] Observer free camera flies independently; overlays toggle and match live state.
- [ ] README setup is reproducible and generated dependency lockfiles are committed.

Remaining unchecked items require the full manual observer, camera, collision and WebGPU fallback checks. See PROJECT_STATUS.md for the separately scoped Milestone 1 acceptance.
