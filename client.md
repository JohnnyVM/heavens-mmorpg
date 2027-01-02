# Browser client

[Architecture](architecture.md) · [Server](server.md) · [Protocol](Protocol.md)

The browser owns the controls, session UI, camera and rendered scene. It sends movement axes, aim and actions. The server supplies positions, zone membership, health, combat results and monster behavior. The HUD reads those values directly from snapshots while the scene smooths entity motion between updates.

## Project structure

| File | Responsibility |
| --- | --- |
| [client/index.html](client/index.html) and [style.css](client/src/style.css) | Viewport, join forms, HUD, combat meters, gesture canvas and observer controls. |
| [main.ts](client/src/main.ts) | Initialize the application, coordinate sessions, update the HUD and run the animation loop. |
| [network.ts](client/src/network.ts) | Open the WebSocket, negotiate the session and number movement and action messages. |
| [protocol.ts](client/src/protocol.ts) | Describe the wire messages and map metadata in TypeScript. |
| [input.ts](client/src/input.ts) | Track keys, focus, pointer lock, look angles and gesture samples. |
| [camera.ts](client/src/camera.ts) | Position the first-person, third-person and free cameras. |
| [rendering.ts](client/src/rendering.ts) | Load the map, build the scene, reconcile entity models and draw debug overlays. |
| [world-display.ts](client/src/world-display.ts) | Load the WebAssembly module and check its exported functions. |
| [world-display/src/lib.rs](world-display/src/lib.rs) | Calculate the blend factor and smooth position and yaw. |

## Build and startup

The [npm scripts](client/package.json) run [build-wasm.mjs](client/scripts/build-wasm.mjs) before development and production builds. It compiles `world-display` for `wasm32-unknown-unknown` and copies the binary to `client/public/world-display.wasm`. The [Dockerfile](server/Dockerfile) builds the production bundle and copies it into the server image.

The portal serves the browser bundle, map assets, `/portal`, `/ws` and `/health`. [Vite](client/vite.config.ts) proxies those routes during development. The browser requests these paths from the page's origin.

Before enabling the join buttons, the client displays both build versions and loads the entry map.

1. Read the client version from `client/package.json` and request [GET /portal](Protocol.md). The response body supplies the entry map ID. The `X-Heavens-Server-Version` header supplies the running Heavens server's Cargo package version, including the leading `v` and any prerelease suffix. A missing header displays **Server Unknown**.
2. Load `/world-display.wasm` and verify the three display exports.
3. Obtain a WebGPU adapter in a secure context, initialize Three.js and verify that the active backend is WebGPU.
4. Fetch the entry map JSON and GLB. Compare the GLB's embedded map ID and revision with the JSON, then attach the renderer canvas.

Startup errors appear in the status panel. A later snapshot with a different map ID or revision closes the connection. Reload the page after reloading the world to fetch the new resources.

## Session and input

Selecting a role creates a `Connection`. It checks the version and role in `welcome` and requests the entry instance. The server assigns a novice on login. A snapshot identifies the NPC currently controlled by the user. An observer receives a null ID.

Only superusers can open the terminal with `~`. Enter a command such as `/help` and press Enter. Press Esc or `~` to return to the game. The terminal and keyboard controls both use the same commands. A superuser can take control of an NPC by its displayed alias.

The browser sends `/move` every 50 ms while moving and sends zero axes on release. Opposing keys cancel each other. A focused canvas accepts WASD even when pointer lock is unavailable. Drag with the left button to look in that case. Blur, visibility changes and pointer-lock changes clear held keys and the local drawing.

Mouse movement changes yaw and pitch. Hold left mouse while locked or Space while unlocked to prepare a melee strike. Swipe in the touch attack zone to select a cut. Both inputs use the [same five direction sectors](combat.md#direction-and-aim). The mobile keymap in **Menu → Options** assigns actions to those sectors, tap, double-tap and stationary hold. It defaults to the desktop cuts, the selected strike, thrust and guard respectively. Release commits the selected direction, yaw and height.

In first person the star appears during preparation and when a melee weapon is ready in the training yard or outside a safe zone. A red point marks the selected cut. The red center indicates a thrust. Hide the star during equipment changes, bow draws, spell gestures and menus. The local selection updates immediately. Use the server's combat state and hit records for the outcome.

Hold Q to guard, press R to thrust and use Left Shift with a side or back direction to evade. Tap Tab to cycle visible adventurers and goblins within 6 m. Hold Tab for 300 ms to release focus. On touch, tap an adventurer or goblin to focus and tap again to release.

Holding right mouse with a bow starts a timed draw. The client sends live aim while held. Release fires and R cancels. On touch, the drawing area and look stick accept separate pointers. With a book or wand, trace a spell gesture while standing still. The client recognizes the stroke and sends the attack with its aim and spell draw timing. Spell gestures expire after three seconds.

The browser includes the controlled actor's alias from the latest snapshot in gameplay commands. If control changes before a command arrives, the server rejects an alias that no longer belongs to the controlled actor. On disconnect, the client clears the session, entity models and overlays and offers a new join.

## Snapshots and rendering

The client discards snapshots whose revision is older than or equal to the last accepted revision. `WorldRenderer.apply` matches models by ID, creates missing models, updates their targets and removes models absent from the full list. At zero HP the model collapses, stays visible for two seconds and fades over the next second. The client measures this interval from the last hit tick so joining during a respawn does not replay the full effect. Guards and patrols appear as slimes that squash and brighten on impact. The client animates directional strikes, guards, monster lunges and damage numbers from server poses and contact records. The aim guide appears for spell gestures and training-yard bow draws. See [combat feedback](combat.md#projectiles-and-impact-feedback) for the impact lifetimes.

The bottom HUD shows health, mana and stamina. Esc opens the character menu with progression, party membership and position. I opens the inventory. E opens dialogue with the selected NPC or uses the sewer door when the entry prompt appears. Use the buttons or 1 and 2 to choose a reply. Esc exits the conversation. A notice appears after two seconds without a snapshot while the instance is running. Observer controls independently toggle map outlines and entity markers.

Each animation frame runs in this order.

1. Compute elapsed time in seconds, capped at 0.1.
2. Update the displayed transforms. `display_blend` computes `1 − exp(−22 × dt)`. `display_position` moves each coordinate by that fraction of the remaining distance. `display_yaw` follows the shortest angular path across the wrap.
3. Update the camera from the smoothed player position and current local look angles.
4. Draw the scene with Three.js and WebGPU.

The position in the HUD can lead the visible model because the HUD updates on receipt. The renderer snaps to the target on defeat and on jumps larger than 8 m when the entity has no recorded hit tick.

## Cameras

| Mode | Behavior |
| --- | --- |
| First person | Normal players use this view everywhere. The camera sits 1.65 m above the displayed player position and shows the adventurer's hands and equipped items. |
| Third person | Superusers can toggle this view with C or the camera button in any zone. Cast a ray backward from the eye and shorten the 4.5 m camera distance when map geometry blocks the view. |
| Free | Move the observer camera locally using WASD and Q/E at 9 m/s, or 24 m/s with left Shift. |

The camera ray uses the visible GLB for framing. The server uses the map rectangles for movement and combat.
