# 1. Single-owner world and JSON WebSockets

Status: Accepted for the existing local foundation.

## Context

Multiple browser clients need to share a world without trusting positions they supply. The repository already implements a Rust runtime and browser-compatible networking.

## Decision

Retain one Rust-owned world, process input through a bounded command channel, publish snapshots and use versioned JSON over WebSockets. The simulation rate is 10 Hz as required; browser rendering remains independent. Existing TypeScript/Three.js WebGPU rendering remains in place. ADR 2 records the subsequent WebAssembly presentation integration.

## Alternatives

Shared mutable state, client-authoritative positions, binary protocols and replacing the existing renderer were considered inappropriate for this foundation without evidence of a need.

## Consequences

The model is testable and simple, but full snapshots, one process, in-memory state and JSON limit scale. It does not provide production authentication or persistence. WebAssembly presentation integration is covered separately by ADR 2.
