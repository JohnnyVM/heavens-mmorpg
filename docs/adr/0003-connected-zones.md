# 3. Connected zones in one instance

Status: Accepted for the provisional Milestone 2 map.

## Context

Players need to explore connected areas together while the server retains authority over movement and camera eligibility.

## Decision

Use contiguous rectangular zones in the existing map. The server validates their coverage at startup and selects the first matching zone in south-to-north order for every entity in a snapshot. The safe plaza retains its own rectangle. The map generator gives each zone a distinct ground material.

## Alternatives

Separate instances and portals would require player transfers and a way to observe players across instances. Client-side position checks would duplicate the server's boundary rules.

## Consequences

Crossing a boundary keeps the same entity, coordinates, connection and snapshot stream. A client can recover the current zone from any snapshot. The current layout requires full-width strips and uses the existing whole-instance broadcast. Other layouts would need revised validation.
