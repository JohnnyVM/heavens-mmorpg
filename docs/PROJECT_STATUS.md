# Project status

Current: provisional acceptance through Milestone 5 passed locally. The Rust server owns an in-memory world at 10 Hz; browser clients send input and receive authoritative snapshots. A Rust WebAssembly module computes smoothed displayed entity transforms, while Three.js builds and draws the WebGPU scene. Full gameplay and durable persistence remain pending. The separate, established Milestone A checklist still has manual checks outstanding.

Chrome is the supported browser; Edge is not supported.

## Assigned levels and scenario tests on 2026-12-24

The server assigns positive integer levels, defaulting to 1. The provisional five-level difference triggers flight. The [scenario runner](SCENARIO_TESTING.md) supports per-actor level changes and immobilization. The regular server supports a shared starting level through `HEAVENS_PLAYER_LEVEL`.

- PASS: Five repeatable WebSocket scenarios covered pursuit, level-based and wounded retreat, immobilization and release, attack timing, shared damage and monster respawn. Invalid levels, blocked positions and excess HP were rejected.
- PASS: 18 default Rust tests and 19 with the scenario feature, formatting, Clippy, map tests and the production client build. Vite reported the existing large bundle warning.
- PASS: Live protocol smoke at levels 1 and 6, Chrome movement, multiplayer and combat tests at level 1, and a live level 6 Chrome check showing a full-health level 1 guard fleeing. The Docker gateway was not retested for this change.

## Milestones 3–5 validation on 2026-12-24

Map revision 3 adds two Meadow guards alongside the patrol. See [provisional combat rules](GAME_DESIGN.md) and [ADR 0004](adr/0004-authoritative-combat.md). Spell balance, gesture tolerances, threat rules and death penalties remain open.

- PASS: Two Chrome clients on the native server and Vite preview. A ranged attack drew both guards, an upward gesture cast Bolt and triggered flight, a V restored health, and melee landed. The second player saw the shared damage and pursuit.
- PASS: 18 Rust tests including blocked aim, cooldown, replay, gesture cancellation, target changes, return and respawns. Rust formatting, Clippy, both map tests, production client build and WASM smoke passed. Vite reported a large bundle warning.
- PASS: Live WebSocket smoke including read-only observers, protected attacks and invalid combat input. Chrome single-player and multiplayer regression checks passed for movement, camera, exploration, disconnect cleanup and missing WASM.

## Milestone 2 validation on 2026-12-24

Map revision 2 connects the Village, Meadow and Dungeon Entrance. The server reports each entity's current zone in snapshots. The names and layout are provisional. See [ADR 0003](adr/0003-connected-zones.md).

- PASS: Two Chrome clients on the native server and Vite preview. One player crossed both boundaries and returned to the safe plaza. The HUD and the second player's snapshots tracked the trip while the second player stayed in the Village. Reverse movement between clients, disconnect cleanup and missing WASM handling also passed.
- PASS: Chrome single-player movement, stopping and safe-zone camera transition. Live protocol and compiled WASM smoke tests passed.
- PASS: 14 Rust tests, formatting, Clippy, two Python map tests and the production client build. Vite reported the existing large bundle warning.

## Milestone 1 validation on 2026-12-24

- PASS: `cargo +1.85.1 test --workspace --locked --offline` (12 tests), `cargo +1.85.1 fmt --all -- --check`, `cargo +1.85.1 clippy --workspace --all-targets --locked --offline -- -D warnings`, and Python map tests (2).
- PASS: client `npm run build`, actual compiled module `node tests/wasm_smoke.mjs`, native Rust/Vite startup, and live `node tests/smoke.mjs`. The client build warns about a large bundle.
- PASS: the real Chrome single-player browser smoke test with WASM/WebGPU, authoritative movement, stopping and safe-zone camera transition.
- PASS: the real Chrome two-browser test loaded WASM and WebGPU in both windows, exercised movement in both directions and disconnect cleanup, and verified that missing WASM blocks startup. Screenshots from both perspectives were inspected and show each remote player moving.
- PASS: isolated `docker compose up --build --wait` on port 5189; both services became healthy. The protocol and two-browser WASM/WebGPU tests also passed through the Docker gateway. The isolated test containers and network were stopped and removed.

## Provisional Milestone 1 acceptance

| Criterion | Status |
| --- | --- |
| Persistent project context | Implemented |
| Rust server startup | Verified locally |
| 10 Hz simulation target | Implemented and unit tested; wall-clock cadence not benchmarked |
| Browser and world rendering | WASM transform initialization and WebGPU rendering verified in Chrome; Three.js handles drawing |
| Player connection and control | Verified in browser |
| Two clients connected | Verified in two Chrome windows |
| Both clients observe synchronized movement | Verified by two-browser snapshots and inspected captures from both perspectives |
| Server-authoritative state | Implemented and tested |
| Disconnect cleanup | Verified by protocol and browser tests |
| Relevant automated tests | Passed as listed above |
| Local startup README | Updated; native and Docker workflows exercised |
| Status and significant decisions documented | Updated |

Known debt: no durable persistence, production security, interest management, prediction or complete gameplay. World state is lost on restart. WebAssembly currently handles transform interpolation, not the entire rendering engine. The original 20 Hz default was superseded by the 10 Hz requirement. The established Milestone A checklist still has manual observer, collision, mouse and unsupported-WebGPU checks. Open game-design decisions remain in `OPEN_QUESTIONS.md`.

Maintenance: CI checks Rust formatting and Clippy and uses locked Rust and JavaScript dependencies. Docker builds also require the committed lockfiles. The verification log is historical; this status page summarizes current evidence.

Further maintenance candidates: the browser trusts the shape and order of server messages and map metadata rather than validating them at runtime; renderer initialization can leave GPU resources allocated if asset loading fails; and CI does not exercise the real browser/WebGPU acceptance tests. These are separate from the gameplay and deployment limitations above and have not yet been addressed.
