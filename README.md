# Heavens MMORPG

Heavens is a first-person fantasy MMORPG. The Heavens server runs the shared simulation and the browser client renders the world. Start with [architecture.md](architecture.md) for the system diagram and the flow of a player action. The [server](server.md), [client](client.md) and [protocol](Protocol.md) guides cover each component in detail.

The Village is a safe town. To enter the sewer, face the wooden door of the pump house west of the fountain and press E or tap **Enter sewer**. Walk up the sewer stairs to return to town.

## Talk to the guide

Press E at spawn to talk to the guide. Choose **Get information** with 1 or click the button. Press 2 or Esc to end the conversation. The guide points out the practice yard, smith and sewer entrance.

## Practice in the Village

Go around the fountain and enter the fenced yard through the **Combat practice** gate to the east. You start with a dagger. Press R near a practice dummy to thrust. Hold Space or use the left mouse button with mouse lock, move toward a highlighted direction and release to cut. To cast Bolt, equip the crystal book from the inventory, stand still and draw an upward stroke with the right mouse button held. The dummies show damage without awarding XP.

Press I and equip the bow. After the two-second swap, stand on the 5 m line facing the bullseye. Hold the right mouse button for one second to reach full draw. Aim slightly above the bullseye and release. Press R to cancel. Open the crystal book in the inventory for spell examples. Equip it again to cast.

Fight Porings, cockroaches and a patrolling mace-wielding goblin in the sewer to earn XP and gold. Talk to the smith opposite the pump house to buy a sword, longbow or wand for 50 gold each. Press Esc in town to spend points and choose a class at level 5. See the [combat rules](combat.md) for costs, targeting and cooldowns.

## Start natively on Windows

Use the Cargo toolchain 1.85+ with the `wasm32-unknown-unknown` target, Node.js 22.12+ and a WebGPU-capable browser. From the repository root in PowerShell, build the client and run the [normal startup script](scripts/normal.hvn).

```powershell
rustup target add wasm32-unknown-unknown
npm --prefix client ci
npm --prefix client run build
cargo run --locked -p heavens-server -- --script scripts/normal.hvn
```

Open **http://127.0.0.1:3000** and choose **Join as player**. Each login creates a fresh novice. Set `HEAVENS_OBSERVER_TOKEN` or `HEAVENS_SUPERUSER_TOKEN` before starting the server to enable those roles. Only superusers can open the in-game terminal with `~` and enter `/help` to see their commands.

Running `cargo run --locked -p heavens-server` alone opens an empty terminal. Enter `/instance {"args":"list"}` to inspect the loaded instances. See the [server guide](server.md#commands-and-startup) for commands to construct a world. For client hot reload, run `npm --prefix client run dev` in another terminal and open **http://127.0.0.1:5173**.

## Start with Docker

With Docker Desktop running Linux containers, use PowerShell in the repository root.

```powershell
if (-not (Test-Path .env)) { Copy-Item .env.example .env }
docker compose up --build --wait
```

Compose runs the normal script and publishes its portal on **http://localhost:5173**. Set `HEAVENS_PORT` in `.env` to change the host port. Use `docker compose attach server` to access the terminal. The portal responds to `/health` with `ok`. Run `docker compose down` to stop the server. Restarting clears all worlds.

## Controls

| Action | Player | Observer |
| --- | --- | --- |
| Click the 3D view | Focus movement and request mouse lock | Focus movement and request mouse lock |
| Mouse | Look / orbit (drag when unlocked) | Look (drag when unlocked) |
| WASD | Move on ground | Fly |
| E | Talk to a nearby NPC or enter the sewer | Ascend |
| Left mouse while locked or Space while unlocked | Hold to prepare, move to choose a cut, release to strike | — |
| R | Thrust or cancel bow draw | — |
| Tab | Tap to cycle visible adventurers and goblins, hold to release focus | — |
| I | Inventory, equipment and book | — |
| Hold right click, aim and release | Draw a bow or trace a spell gesture | — |
| Q | Hold to guard | Descend |
| Left Shift plus a side or back direction | Evade | Fly faster |
| Esc | Exit dialogue or open the character menu | Release mouse |

Normal players use first person in every zone. Superusers can press C to switch between first and third person anywhere. The game focuses the canvas when you join, so WASD works immediately without pointer lock. If the browser denies pointer lock, keep the canvas focused and drag the mouse to look around. The player menu shows the actual position reported by the server. Players start in the safe town square. Debug overlays display the map bounds, obstacles, safe zone, patrol route, entity markers, entity IDs/positions, mob AI state and simulation step duration. The observer never spawns or moves an entity.

On a phone, open the game over HTTPS in a WebGPU-capable browser, rotate to landscape and choose **Join as player**. Use the left stick to move and the right stick to look. Tap an opponent to focus. Tap **Talk** to speak to a nearby NPC or **Enter sewer** at the pump house.

Use the gray area above the right stick for combat. With a melee weapon, tap to repeat the selected strike, double-tap to thrust with a dagger or sword, or hold still to guard. Swipe toward a point of the star and release to cut. Move sideways or backward and tap **Evade** to dodge. Open **Menu → Options → Mobile keymap** to change the melee gestures or restore defaults. Changes are saved in this browser.

With a bow, hold the gray area to draw, aim with the right stick and release to shoot. With the crystal book, stand still and draw a spell in the gray area. With a wand and melee weapon, tap **Spell** first.

## Verify

If the default Cargo cannot read the lockfile, select an installed newer toolchain for the current PowerShell session with `$env:RUSTUP_TOOLCHAIN = '1.85.1'`. Use the same toolchain for the WebAssembly build.

From the repository root:

```powershell
cargo fmt --all -- --check
cargo test --workspace --locked
python tests/test_map.py
```

For client type checking and production bundle:

```powershell
Set-Location client
npm run build # Also builds WebAssembly
node ../tests/wasm_smoke.mjs
Set-Location ..
```

Run the [test world](scripts/test.hvn) without a browser. The script exits on its first failed assertion. The integration test also starts a fresh server and checks portal access and instance isolation.

```powershell
cargo run --locked -p heavens-server -- --script scripts/test.hvn --exit-after-script
node tests/instances.mjs
```

For the protocol integration smoke test, leave the server running with the same observer token, disconnect all other player sessions, and use a second terminal:

```powershell
$env:HEAVENS_OBSERVER_TOKEN = 'local-dev-token'
node tests/smoke.mjs
```

For a manual browser check, verify the player and observer see the same movement, collision blocks obstacles, only superusers can switch cameras with C, overlays toggle independently, and an unsupported WebGPU environment cannot join. The client uses Three.js WebGPURenderer, checks for a GPU adapter before initialization, and rejects any non-WebGPU backend after initialization before rendering.

## Browser checks

Install Python Playwright with `python -m pip install playwright`. Run `python tests/browser_smoke.py --channel chrome` for movement and dialogue on the normal server. Run `python tests/browser_combat.py --channel chrome` with the encounter script for combat. Pass `--url http://127.0.0.1:3000` for the native portal.

Add `--headless` to any of the three browser checks to run Chrome without a window. The Linux tests use SwiftShader for WebGPU. The smoke test checks that the game initializes its WebGPU renderer and reads back a value written to a GPU buffer.

Start the server and client as described above, then open the client in two separate Chrome windows. Select **Join as player** in both. Move with WASD in one window and watch that player move in the other; repeat in the opposite direction. Close one window and confirm its representation disappears from the other. The automated two-browser check is `python tests/browser_multiplayer.py --channel chrome` (requires Python Playwright and a running game).
