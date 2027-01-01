# Agent instructions

Heavens is a browser-based first-person fantasy MMORPG. Read [architecture.md](architecture.md) and [README.md](README.md) before changing the project. Consult the relevant [server](server.md), [client](client.md) and [protocol](Protocol.md) guides.

Before changing combat, read [combat.md](combat.md) for the current rules and [verification cases](combat.md#verification). This includes changes to controls, weapon indicators, equipment, stamina, movement, collision and prediction. Check the rules against the [protocol](Protocol.md) when changing commands or snapshots. Update the combat guide when approved behavior changes.

Read [docs/physics.md](docs/physics.md) before changing movement, collision, attack timing or client prediction. It records the redesign, open solver questions and future work.

`server/` contains the Heavens server, which owns simulation and networking. `client/` contains the browser client and `world-display/` provides its WebAssembly transforms. `resources/maps/` holds shared assets. `tests/` and `tools/` contain validation and asset tooling.

## Redesign priorities

- Make avoiding technical debt the top priority. Break backward compatibility when needed and remove obsolete code. Add compatibility layers only when explicitly requested.
- Assume unlimited resources during development. Prioritize correct behavior and optimize measured bottlenecks when they arise. Keep each actor's latest compatible orders and avoid arbitrary instance-wide order budgets.
- Write or modify tests only when explicitly requested.
- Add or update documentation only to explain a specific detail that needs clarification or to provide a relevant URL or link to external documentation.

## Development

The portal displays separate server and client build versions starting at `v0.0.0`. For development builds, increment the affected package's prerelease suffix from `-beta1` to `-beta2` and so on. Set the version without the leading `v` in `server/Cargo.toml` or `client/package.json` and update the corresponding lockfile.

When debugging or analyzing the browser client, use Chrome with MCP DevTools on the relevant game tab before reproducing the issue. Restart the Heavens server before browser validation so the browser connects to a fresh server process with the current code and assets. Inspect Console errors, Network requests and `/ws` messages, and record a Performance trace for timing issues. Compare the client observations with the Heavens server's snapshots and tick timings.

Use English for code, comments, documentation and identifiers. Preserve unrelated work and behavior outside the requested scope. Keep simulation independent of rendering and network I/O; the server decides gameplay state. Validate untrusted input. Avoid unnecessary dependencies and speculative abstractions. Do not silently decide unresolved game design questions. Do not push without authorization.

Follow the README for setup, formatting, builds and running existing tests. A change is done when relevant checks pass or limitations are explicitly reported and unrelated changes remain intact. Preserve the open decisions in architecture.md and obtain owner approval before irreversible game design decisions.
