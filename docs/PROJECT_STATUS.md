# Project status

Current: the provisional Milestone 1 technical foundation acceptance has been exercised locally. The Rust server owns an in-memory world at 10 Hz; browser clients send input and receive authoritative snapshots. A Rust WebAssembly module computes smoothed displayed entity transforms, while Three.js builds and draws the WebGPU scene. Full gameplay and durable persistence remain pending. The separate, established Milestone A checklist still has manual checks outstanding.

Chrome is the supported browser; Edge is not supported.

## Validation on 2026-12-24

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

Known debt: no durable persistence, production security, interest management, prediction or complete gameplay. World state is lost on restart. WebAssembly currently handles transform interpolation, not the entire rendering engine. The original 20 Hz default was superseded by the 10 Hz requirement. The established Milestone A checklist still has manual observer, collision, mouse and unsupported-WebGPU checks. Open game-design decisions remain in `OPEN_QUESTIONS.md`. Next: validate the remaining Milestone A checklist and plan Milestone 2 world exploration without silently deciding open game design questions.
