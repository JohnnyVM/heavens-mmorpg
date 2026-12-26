# Agent instructions

Heavens is a browser-based first-person fantasy MMORPG. Read [architecture.md](architecture.md) and [README.md](README.md) before changing the project. Consult the relevant [server](server.md), [client](client.md) and [protocol](Protocol.md) guides.

`server/` contains the Heavens server, which owns simulation and networking. `client/` contains the browser client and `world-display/` provides its WebAssembly transforms. `resources/maps/` holds shared assets. `tests/` and `tools/` contain validation and asset tooling.

## Redesign priorities

- Make avoiding technical debt the top priority. Break backward compatibility when needed and remove obsolete code. Add compatibility layers only when explicitly requested.
- Assume unlimited resources during development. Prioritize correct behavior and optimize measured bottlenecks when they arise. Keep each actor's latest compatible orders and avoid arbitrary instance-wide order budgets.
- Write or modify tests only when explicitly requested.
- Add or update documentation only to explain a specific detail that needs clarification or to provide a relevant URL or link to external documentation.

## Development

Use English for code, comments, documentation and identifiers. Preserve unrelated work and behavior outside the requested scope. Keep simulation independent of rendering and network I/O; the server decides gameplay state. Validate untrusted input. Avoid unnecessary dependencies and speculative abstractions. Do not silently decide unresolved game design questions. Do not push without authorization.

Follow the README for setup, formatting, builds and running existing tests. A change is done when relevant checks pass or limitations are explicitly reported and unrelated changes remain intact. Preserve the open decisions in architecture.md and obtain owner approval before irreversible game design decisions.
