# Delivery verification

This document is a chronological record. Earlier entries describe their original environments and are superseded where later entries report newer results; see `PROJECT_STATUS.md` for current status. In particular, both dependency lockfiles are now committed.

Checks actually executed in the authoring environment:

| Check | Result |
| --- | --- |
| Python map geometry and metadata tests | PASS (2 tests) |
| GLB import using trimesh | PASS (12 meshes; expected map bounds) |
| JavaScript integration test syntax (`node --check`) | PASS |
| TypeScript syntax/transpilation with TypeScript 5.8.3 | PASS (7 files, including Vite configuration) |
| Rust build and unit tests | Not run: Cargo/Rust compiler unavailable |
| npm install, dependency-aware TypeScript check, Vite build | Not run: npm registry DNS resolution failed (`EAI_AGAIN`) |
| Live WebSocket integration test | Not run: requires built Rust server |
| Browser WebGPU rendering and camera behavior | Not run: requires installed dependencies, running server, and target GPU |

No dependency lockfiles were generated. On the first successful local build, commit `Cargo.lock` and `client/package-lock.json`. The provided GitHub Actions workflow runs the Rust and map tests, builds the browser client, and runs the protocol smoke test when pushed. It has not been executed in this delivery. GPU rendering requires manual verification.

This source package is not yet a verified release; the acceptance checklist in `milestone-a.md` remains open.

## Docker update

- Compose and CI YAML parsed successfully using PyYAML.
- Nginx configuration syntax, static page serving, health route, both map downloads (byte-for-byte), and WebSocket upgrade/echo passed against a local mock backend. The test substituted local addresses and a temporary document root for container paths; it did not build images or run the real Rust server.
- Python map tests (2) and Node smoke-test syntax passed again.
- Docker CLI/daemon unavailable: image builds, Compose startup and real WebSocket integration through the containers have not been executed. The added CI job is intended to perform these checks.
- WebGPU rendering remains a manual host-browser acceptance test. Missing lockfiles are still a reproducibility limitation; the Dockerfiles honor them when supplied.


## Movement repair

- PASS: strict TypeScript compilation of `input.ts`, `network.ts`, and `protocol.ts` (no external dependencies needed).
- PASS: actual compiled input/network modules exercised in Chromium on an isolated canvas with an in-memory WebSocket test double and deliberately denied pointer lock. Verified W/D movement messages, release, loss of focus, C camera callback and drag yaw. This is a client-side regression check, not an authoritative world integration test.
- PASS: map geometry tests and syntax checks for the protocol and new browser acceptance tests.
- The real browser movement acceptance test (`tests/browser_smoke.py`) is supplied but has not been executed against the actual game. The authoring environment has no Docker or Cargo, cannot resolve the npm registry, and blocks local browser navigation. The user's Windows filesystem and localhost server are not accessible here.
- The original code required pointer lock for every keyboard movement. The fix separates canvas focus from pointer lock; WebGPU remains mandatory. The exact cause of the reported local failure has not been established without local logs or browser errors.


## Windows validation update (2026-12-24)

Native Rust 1.85.1: 10 unit tests passed; the server started. Client dependencies installed, TypeScript/Vite production build passed, and npm audit found zero vulnerabilities after upgrading Vite to 7.3.8. Python map tests passed (2). The live WebSocket smoke test passed with two player sessions and an observer. The real Chrome browser smoke test passed with a WebGPU canvas, authoritative movement and safe-zone camera transition. The proxy health endpoint returned `ok`. Docker access was denied. Two-browser visual synchronization and the missing WebAssembly integration remain unverified. These results supersede the earlier authoring-environment limitations above, not the remaining manual checklist.


## WebAssembly and two-browser update (2026-12-24)

PASS: 12 Rust unit tests, Rust formatting and Clippy; client production build and actual WASM artifact smoke test; live protocol integration; existing Chrome movement smoke test; new real two-window Chrome test including both-direction movement, disconnect cleanup, and missing-WASM startup failure. Screenshots from both player perspectives were inspected. The WASM module calculates entity display transforms; Three.js draws the scene. The remaining Milestone A manual checklist is not implied by these checks.

Docker validation: isolated Compose build and startup on port 5189 passed; both services became healthy, and protocol plus two-browser WASM/WebGPU smoke tests passed through Nginx. Test containers and network were removed afterward.
