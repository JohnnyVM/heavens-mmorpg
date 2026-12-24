# Automated encounter scenarios

Run `node tests/scenarios/run.mjs` from the repository root with Rust and Node 22.12+. The runner builds the `scenarios` feature in `target/scenarios` and runs [the five encounters](../tests/scenarios/encounters.json). Pass a JSON file path to run your own scenario or array of scenarios. No browser, running server or observer token is required.

Each scenario starts its own world, connects scripted players and checks the snapshots a real client receives. The runner compares all clients' entity lists after every advance. A failure reports the scenario, step, last observed tick and entities, then exits with a nonzero status.

## Example scenarios

Names resolve to IDs when the runner joins players or locates monsters at their map spawns. This example starts a healthy guard against a level 6 player. Raising the guard's level reduces the gap from five to four and changes its response.

```json
{
  "name": "A healthy guard flees from a player five levels higher",
  "players": { "hero": { "level": 6, "position": [-20, -1], "immobilized": true } },
  "monsters": { "guard": { "spawn": [-20, -5], "level": 1 } },
  "steps": [
    { "advance": 3 },
    { "expect": "guard", "hp": 60, "state": "flee", "target": "hero", "distance_from": "hero", "min_distance": 4.5 },
    { "set": "guard", "level": 2 },
    { "advance": 1 },
    { "expect": "guard", "level": 2, "state": "chase", "target": "hero" }
  ]
}
```

```json
{
  "name": "A wounded guard retreats from an immobilized player",
  "players": {
    "hero": { "position": [-20, -1], "immobilized": true }
  },
  "monsters": {
    "guard": { "spawn": [-20, -5], "hp": 15 }
  },
  "steps": [
    { "move": "hero", "forward": 1, "strafe": 0, "yaw": 0 },
    { "advance": 3 },
    { "expect": "hero", "position": [-20, -1], "hp": 100 },
    { "expect": "guard", "state": "flee", "target": "hero", "distance_from": "hero", "min_distance": 4.5 }
  ]
}
```

The player starts four metres from the guard. The movement attempt must leave the player in place while the guard moves away. The guard starts at 15 HP because the current rule uses the monster's health. The test checks actual separation as well as the AI state.

```json
{
  "name": "A guard strikes once during its cooldown",
  "players": {
    "hero": { "position": [-21.5, -5], "immobilized": true }
  },
  "monsters": {
    "guard": { "spawn": [-20, -5] }
  },
  "steps": [
    { "advance": 1 },
    { "expect": "guard", "state": "attack", "target": "hero" },
    { "expect": "hero", "hp": 91 },
    { "advance": 11 },
    { "expect": "hero", "hp": 91 },
    { "advance": 1 },
    { "expect": "hero", "hp": 82 }
  ]
}
```

The first attack occurs on tick 1. The next is due on tick 13. The second guard starts far enough away to stay outside melee range during this check. A separate case should verify that both guards can damage the player when they reach melee range.

## Player properties and controls

- Player setup and `set` accept `level`, `position` as [X, Z], `yaw`, `hp`, `stamina`, `mana` and `immobilized`. Monster setup identifies a spawn and accepts `level` and `hp`. Levels are positive integers. Living HP ranges from 1 to 100 for players and 1 to 60 for monsters. Stamina and mana range from 0 to 100.
- Immobilization stops translation while allowing aim, attacks, gestures and incoming damage. Releasing a player requires fresh movement input. For example, `{"set":"hero","immobilized":false}`.
- To test damage, use `{"attack":"hero","kind":"ranged","yaw":0}` and check HP after an advance. Setting HP directly prepares the encounter without adding threat.
- Use `move`, `attack`, `gesture_start` and `gesture_finish` with the actor name and the [normal input fields](../protocol/README.md). The runner supplies sequence numbers. Each input waits for a queue acknowledgement.
- Use `advance` with 1 to 1000 ticks. Only the last tick of that advance publishes a snapshot. Use `expect` after an advance to check level, position, yaw, HP, stamina, mana, drawing, respawn ticks, monster state, target and distance. Positions use a 0.001 m tolerance. Use `min_distance` or `max_distance` with `distance_from`.

## Isolation

The [scenario build](adr/0005-scenario-control.md) uses a private pipe for setup and time control. The runner joins players through the normal WebSocket endpoint on an ephemeral loopback port. CI runs the scenarios alongside the real-time protocol smoke test. The separate Chrome tests in [development](DEVELOPMENT.md) exercise browser controls and rendering.
