# 2. WebAssembly entity presentation transforms

Status: Accepted for the current foundation.

## Context

The project requires WebAssembly for world display and already has a working Three.js WebGPU scene. The server supplies authoritative positions at 10 Hz; the client renders at its own rate.

## Decision

Build a small Rust module for `wasm32-unknown-unknown` without binding-generation dependencies. It calculates frame-rate-independent entity position and yaw interpolation from server snapshots. The browser must initialize it before joining. Three.js remains responsible for scene construction, cameras, assets and GPU drawing. The module has no gameplay authority. Native npm scripts build the module; the container uses a Rust build stage.

## Alternatives

Replacing the renderer with a full Rust/WASM engine would discard working rendering and introduce a major migration. Keeping every display calculation in TypeScript would leave WebAssembly unused. A JavaScript fallback would hide a failed required module.

## Consequences

The integration is intentionally narrow and testable, not a full WASM rendering engine or a performance claim. Client builds require Rust and the WASM target; containers supply these themselves. WASM initialization failure blocks startup visibly. Presentation transforms and server state remain distinct.
