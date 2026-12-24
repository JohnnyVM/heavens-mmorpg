# 4. Authoritative combat and gesture input

Status: Accepted for the provisional Milestone 3–5 implementation.

## Context

Multiple players can act on the same monster. Movement and combat must agree on position, visibility and safe areas. The browser samples gestures faster than the simulation ticks.

## Decision

Use the existing bounded command queue for sequenced physical actions and gesture start and finish messages. Send a bounded stroke on release. The world owner recognizes it and resolves the action against the current world in command order. Movement cancels an active draw. Each tick advances players, selects monster targets from the same world state, then updates monsters in stable order. Snapshots contain current combat state and the latest action result.

## Alternatives

Sending spell names or hit IDs would delegate recognition or targeting to clients. Streaming every point would increase traffic and require more per-session state. A separate event stream would need ordering and recovery rules alongside snapshots.

## Consequences

The server controls health, costs, cooldowns and respawns. Clients can recover current state after skipped frames. A later action can replace earlier feedback before a client sees it. The server validates the submitted stroke and movement intent. It cannot verify the physical mouse path. The current rules use horizontal aim and direct pursuit.
