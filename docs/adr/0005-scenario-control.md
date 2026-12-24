# 5. Private scenario control and manual ticks

Status: Accepted for local verification.

## Context

Encounter tests need precise initial conditions, stable timing and real multiplayer snapshots. A public property setter would give clients authority over their level, position and combat state.

## Decision

Compile the manual clock and typed setup requests under the opt-in `scenarios` feature. Run a fresh server on an ephemeral loopback port per test. The parent runner sends setup and tick requests through standard input. The world owner handles them in the same queue as gameplay. An input acknowledgement lets the runner advance only after the WebSocket handler has queued the action.

## Alternatives

Fixed sleeps depend on scheduler and network timing. A test-only HTTP endpoint exposes state changes over the network. Direct Rust tests exercise simulation rules but bypass the wire protocol.

## Consequences

Scenarios can change individual levels and immobilize players without exposing these controls to gameplay clients. A completed advance publishes its final frame. Tests that need intermediate results must advance in smaller increments. The regular server retains its real-time clock and the browser tests cover that path.
