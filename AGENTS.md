# Agent instructions

Heavens is a browser-based first-person fantasy MMORPG. Read `README.md`, `docs/GAME_DESIGN.md`, `docs/ARCHITECTURE.md`, `docs/ROADMAP.md`, `docs/PROJECT_STATUS.md`, `docs/OPEN_QUESTIONS.md` and the relevant milestone and development documents before changing the project.

`server/` owns Rust simulation and networking; `client/` contains the browser client; `protocol/` defines messages; `maps/` holds shared assets; `tests/` and `tools/` contain validation and asset tooling.

Use English for code, comments, documentation and identifiers. Preserve unrelated work and existing behavior. Keep simulation independent of rendering and network I/O; the server decides gameplay state. Validate untrusted input. Avoid unnecessary dependencies and speculative abstractions. Do not silently decide unresolved game design questions. Do not push without authorization.

Follow `docs/DEVELOPMENT.md` for setup, formatting, builds and tests. A change is done when relevant checks pass or limitations are explicitly reported, behavior is documented, and unrelated changes remain intact. Update `docs/PROJECT_STATUS.md` for meaningful progress. Update the relevant design, architecture, protocol and development documents when behavior changes; record significant technical decisions using `docs/adr/README.md`. Preserve open decisions in `docs/OPEN_QUESTIONS.md` and obtain owner approval before irreversible game design decisions.
