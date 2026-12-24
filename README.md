# Heavens MMORPG — Milestone 5

From the Village spawn, hold W to cross the Meadow and walk between the two stone pillars into the Dungeon Entrance. Hold S to return. The HUD shows your current zone and whether you are in the blue safe plaza. The three areas share one continuous map.

## Try the Meadow encounter

Walk forward until the HUD shows a Z position near 5. Face the first monster and press R. Its companion can join the fight. Stop moving, hold G, move the mouse straight up and release G to cast Bolt. Draw a V from left to right with the same controls to heal yourself. Press F for melee when close. Retreat to the blue plaza to break pursuit. The HUD shows health, stamina, mana and nearby monster behavior. The [game design](docs/GAME_DESIGN.md) lists the provisional rules.

A minimal live-world implementation: one custom Rust server, one custom JSON/WebSocket protocol, and one TypeScript browser client using Rust WebAssembly for entity display transforms and Three.js with WebGPU only. It is a local development foundation, not a production MMO.

## Test levels and combat

The HUD displays player and monster levels. Set `HEAVENS_PLAYER_LEVEL` to a positive integer before starting the server to change the starting level for all players. At level 6, the level 1 Meadow guards flee. The default is 1.

Run `node tests/scenarios/run.mjs` with Rust and Node 22.12+ to test different levels, immobilization, damage and respawns automatically. The [scenario guide](docs/SCENARIO_TESTING.md) explains how to set individual levels.

## Start with Docker (recommended)

Install Docker Desktop for Windows with Linux containers enabled, then open PowerShell in the repository root. No host Rust or Node.js installation is needed to run the game.

```powershell
if (-not (Test-Path .env)) { Copy-Item .env.example .env }
docker compose up --build --wait
```

Open **http://localhost:5173** in a WebGPU-capable browser. Choose **Join as player**. Open a second window, enter the observer token from `.env` (`local-dev-token` in the example), and choose **Join as observer**. Change the token in `.env` as needed. If the token is unset or blank, observer access is disabled. Never commit `.env`.

Docker builds two images: a release Rust server and the static TypeScript/Three.js client served by Nginx. A Rust build stage compiles the client WebAssembly module. Nginx forwards `/ws`, `/maps/` and `/health` to the Rust server on the private Compose network. Only the client port is published, bound to host loopback. WebGPU runs in the **host browser**, not in a container; no GPU passthrough is needed. This is a local development setup, not an internet-facing deployment. Remote deployment would need HTTPS and production authentication.

```powershell
docker compose ps                 # Inspect health and status
docker compose logs -f             # Follow logs (Ctrl+C exits logs)
docker compose up --build --wait   # Rebuild after source changes
docker compose down                # Stop the world; in-memory state is lost
```

Set `HEAVENS_PORT` in `.env` if port 5173 is occupied; open the corresponding localhost URL. The native development workflow below remains available for hot reload. The Docker workflow serves a compiled client, not the Vite development server.

To verify the Docker gateway using the existing smoke test, with Node.js 22+ on the host and no other players connected:

```powershell
$env:HEAVENS_OBSERVER_TOKEN = 'local-dev-token' # Match .env
$env:HEAVENS_HTTP_URL = 'http://localhost:5173' # Match HEAVENS_PORT
node tests/smoke.mjs
```

## Troubleshooting startup or movement

1. Open the game in a normal desktop Chrome window, not an embedded webview. WebGPU requires an available adapter and a secure context; the client deliberately rejects WebGL.
2. Rebuild both services: `docker compose up --build --wait`.
3. Run `docker compose ps` and `docker compose logs --tail=100` if either service fails to start.
4. Open `http://localhost:5173/health` (adjust for `HEAVENS_PORT`): the response must be `ok`. The main page displays the current startup stage or an error if WebGPU, map loading, or the WebSocket handshake fails.
5. Join as player, hold W, and check that the position shown in the HUD changes. Click the canvas to restore keyboard focus if necessary. If a browser cannot initialize WebGPU, use a WebGPU-capable browser/GPU rather than attempting a WebGL fallback.

The local Rust server checks the WebSocket Origin against the local browser port. Compose passes the configured `HEAVENS_PORT` to the server automatically.

### Automated browser movement acceptance test

With the Docker stack running, Python 3 and desktop Chrome installed, execute:

```powershell
python -m pip install playwright
python tests/browser_smoke.py --channel chrome
```

Use `--url http://localhost:5180` if using a custom port. The test drives a real browser, joins the actual server, uses C to switch to third person, holds W without pointer lock, verifies actual authoritative position changes and exit from the safe zone, then releases W and verifies that the position stops changing. It saves `browser-smoke-failure.png` on failure. No mocked services are used in this acceptance test.

## Native development requirements

- Stable Rust (1.85+ recommended; install via [rustup](https://rustup.rs/)) with the `wasm32-unknown-unknown` target.
- Node.js 22.12+ and npm.
- Desktop Chrome with working WebGPU on compatible hardware. WebGL is not supported.
- Python 3 (optional, for map generation and map tests).

## Start natively on Windows (PowerShell)

Open two terminals in the repository root. Start the server first:

```powershell
$env:HEAVENS_OBSERVER_TOKEN = 'local-dev-token'
cargo run -p heavens-server
```

The server binds to `127.0.0.1:3000` by default; `HEAVENS_BIND_ADDR` overrides the listener for Docker. If the token is unset, observer access is disabled. Choose a different token as desired; do not commit it. The world starts ticking immediately.

Second terminal (install the WebAssembly target once):

```powershell
rustup target add wasm32-unknown-unknown
Set-Location client
npm install
npm run dev # Builds the WebAssembly module automatically
```

Open **http://127.0.0.1:5173** in a WebGPU-capable browser. Choose **Join as player**. Open a second tab or browser window at the same address, enter the observer token, and select **Join as observer**. A separate window is useful for live observation. No account or database setup is required.

The client uses a same-origin WebSocket via the Vite development proxy. The server serves both map assets, so they cannot silently come from different source revisions. Loopback HTTP is a secure context for WebGPU in supported desktop browsers. Do not expose these development endpoints to the public internet.

## Controls

| Action | Player | Observer |
| --- | --- | --- |
| Click the 3D view | Focus movement and request mouse lock | Focus movement and request mouse lock |
| Mouse | Look / orbit (drag when unlocked) | Look (drag when unlocked) |
| WASD | Move on ground | Fly |
| C | Toggle first/third person in safe zone | — |
| F or left click while locked | Melee | — |
| R | Ranged attack | — |
| Hold G, draw, release G | Upward stroke for Bolt, V for Mend | — |
| Q / E | — | Descend / ascend |
| Left Shift | — | Fly faster |
| Esc | Release mouse | Release mouse |

The game focuses the canvas when you join, so WASD works immediately without pointer lock. If the browser denies pointer lock, keep the canvas focused and drag the mouse to look around. The HUD shows the actual position reported by the server. Players start in the blue safe zone. Walking forward from spawn leaves it in roughly two seconds. The client automatically returns to first person on the first snapshot outside the safe zone. Debug overlays display the map bounds, obstacles, safe zone, patrol route, entity markers, entity IDs/positions, mob AI state and simulation step duration. The observer never spawns or moves an entity.

## Verify

From the repository root:

```powershell
cargo fmt --all
cargo test --workspace
python tests/test_map.py
```

For client type checking and production bundle:

```powershell
Set-Location client
npm run build # Also builds WebAssembly
node ../tests/wasm_smoke.mjs
Set-Location ..
```

For the protocol integration smoke test, leave the server running with the same observer token, disconnect all other player sessions, and use a third terminal:

```powershell
$env:HEAVENS_OBSERVER_TOKEN = 'local-dev-token'
node tests/smoke.mjs
```

The browser demonstration is still required: verify the player and observer see the same movement, collision blocks obstacles, C switches camera only inside the safe zone, leaving restores first person, overlays toggle independently, and an unsupported WebGPU environment cannot join. The client uses Three.js WebGPURenderer, checks for a GPU adapter before initialization, and rejects any non-WebGPU backend after initialization before rendering.

## Layout

```text
server/src/     Rust protocol, network sessions, instance runtime, world simulation
client/src/     TypeScript protocol, input, network, camera, rendering, UI
world-display/  Rust WebAssembly presentation transforms
protocol/       Wire contract
maps/test_world/ Predefined GLB and matching collision / zone metadata
tools/          Repeatable placeholder asset generator
tests/          Map, protocol and browser movement acceptance tests
docs/           Architecture decisions and acceptance checklist
```

The single process has one independent instance for A. Only its runtime owns mutable state. WebSocket handlers send commands through a bounded channel; a watch channel publishes immutable latest snapshots. There is no shared mutable world lock. Rendering runs independently of the 10 Hz simulation.

The placeholder GLB is checked in and requires no Blender installation. To regenerate it after changing `test_world.json`, increment `revision` and run `python tools/generate_map.py`, then rebuild the server. The GLB can be imported into Blender; a production Blender export pipeline is not part of this milestone.

## Known limitations

- Development-only authorization, no production authentication, persistence, TLS deployment or account system. Combat uses provisional values and horizontal aiming.
- Flat XZ movement, conservative rectangular collisions, no entity/entity collision or physics engine. Players may overlap. One patrol and two guards share one active instance. Entity IDs are session-local and a maximum of 32 players is allowed.
- Whole-instance snapshots, no interest management, movement prediction, replay, or lag compensation. The client uses simple frame-rate-independent smoothing; visual position can lag the server slightly.
- Safe-zone camera eligibility is calculated by the server, but enforcement in the official client cannot prevent a modified browser client from rendering other views. Full-map static assets are public in this loopback development setup.
- No WebGL render path is maintained. Three.js may internally attempt a fallback during initialization; the application rejects it before starting rendering or networking.
- WebAssembly calculates displayed entity transforms; Three.js still renders the scene. The world is not durable across server restarts. See `docs/PROJECT_STATUS.md` for validation and remaining checks.

## Project context

See [agent instructions](AGENTS.md), [game design](docs/GAME_DESIGN.md), [architecture](docs/ARCHITECTURE.md), [roadmap](docs/ROADMAP.md), [status](docs/PROJECT_STATUS.md), [development](docs/DEVELOPMENT.md), and [open questions](docs/OPEN_QUESTIONS.md). WebAssembly calculates presentation transforms while Three.js renders the scene. The world is not durable across server restarts.

## Test two players

Start the server and client as described above, then open the client in two separate Chrome windows. Select **Join as player** in both. Move with WASD in one window and watch that player move in the other; repeat in the opposite direction. Close one window and confirm its representation disappears from the other. The automated two-browser check is `python tests/browser_multiplayer.py --channel chrome` (requires Python Playwright and a running game).
