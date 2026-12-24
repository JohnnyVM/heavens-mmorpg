# Heavens Protocol v1

One JSON object per WebSocket text message. Fields use snake_case; `type` is the discriminator. Rust is the authoritative parser. TypeScript mirrors the contract. The local endpoint is `/ws` (Vite proxies to the server). Coordinates are metres, Y-up, +X right, -Z forward when yaw is zero. Yaw is radians around Y.

## Handshake

1. Client sends `{"type":"hello","version":1,"role":"player"}`. An observer sends `role: "observer"` and the `token` supplied by the developer. Token is not in the URL or client bundle.
2. Server sends `{"type":"welcome","version":1,"role":"player","tick_hz":10}` or `error` and closes.
3. Client sends `{"type":"join_instance","instance_id":"instance_001"}`.
4. Server sends `{"type":"joined","instance_id":"instance_001","player_id":4}`. Observer gets `null` and never spawns an entity.
5. Server publishes full dynamic snapshots at 10 Hz. Slow clients can skip intermediate snapshots. Clients discard non-increasing ticks and reject mismatched map revisions.

## Movement

```json
{"type":"move_input","sequence":1,"forward":1,"strafe":0,"yaw":0}
```

Only joined player sessions can send movement. Sequence is an increasing unsigned 32-bit integer per connection. Forward and strafe are finite numbers in [-1, 1]; yaw is in [-2π, 2π]. Server clamps diagonal speed through normalization. Stale input expires after five ticks (500 ms). Positions are never supplied by a client. Observers receive a `read_only` error if they submit movement.

## Combat input

```json
{"type":"attack","sequence":1,"kind":"ranged","yaw":0}
{"type":"gesture_start","sequence":2}
{"type":"gesture_finish","sequence":3,"yaw":0,"points":[[0,0],[0,-0.5]]}
```

Only joined players can act. The three messages share an increasing unsigned 32-bit action sequence independent of movement. Stale actions are ignored. Attack kind is `melee` or `ranged`. Yaw has the same bounds as movement. The server selects targets and resolves damage. Observers receive `read_only`. Unknown fields or malformed messages produce `unexpected_message`, and out-of-range values produce `invalid_input`.

The finish message supplies 2–64 finite XY pairs in [-1, 1], with positive Y down. The browser starts at [0,0]. A draw expires after 30 ticks and movement, an attack or defeat cancels it. A finish consumes the active draw. The server recognizes an upward stroke or a V and applies the [provisional rules](../docs/GAME_DESIGN.md). A finish without an active draw has no effect.

## Snapshot

```json
{
  "type": "snapshot",
  "tick": 150,
  "instance_id": "instance_001",
  "map_id": "test_world",
  "map_revision": 3,
  "entities": [
    {"id": 1, "type": "mob", "level": 1, "position": [8, 0, -15], "yaw": 0, "zone": "Dungeon Entrance", "safe_zone": false,
     "hp": 60, "max_hp": 60, "last_hit_tick": null, "respawn_ticks": 0, "mob": {"state": "patrol", "target_id": null}},
    {"id": 2, "type": "mob", "level": 1, "position": [-20, 0, -5], "yaw": 0, "zone": "Meadow", "safe_zone": false,
     "hp": 60, "max_hp": 60, "last_hit_tick": null, "respawn_ticks": 0, "mob": {"state": "guard", "target_id": null}},
    {"id": 3, "type": "mob", "level": 1, "position": [-16, 0, -5], "yaw": 0, "zone": "Meadow", "safe_zone": false,
     "hp": 60, "max_hp": 60, "last_hit_tick": null, "respawn_ticks": 0, "mob": {"state": "guard", "target_id": null}},
    {"id": 4, "type": "player", "level": 1, "position": [-20, 0, 16], "yaw": 0, "zone": "Village", "safe_zone": true,
     "hp": 100, "max_hp": 100, "last_hit_tick": null, "respawn_ticks": 0,
     "player": {"stamina": 100, "mana": 100, "cooldown_ticks": 0, "drawing": false, "last_action": null}}
  ]
}
```

Observer snapshots additionally contain `"debug":{"mob_state":"patrol","patrol_target":1,"tick_ms":0.03}`. `tick_ms` is measured server simulation-step CPU/wall duration, not network latency. Map JSON and GLB are fixed development assets served by the Rust process. Only observer sessions receive runtime debug information.

Map revision 2 adds `zone` to each entity in the v1 snapshot. The server selects the first matching rectangle in the map's ordered `zones` list using the entity's XZ position. A shared edge belongs to the southern zone. The name is a display string. For players, `safe_zone` independently reports camera eligibility. Clients continue sending movement intent across boundaries and receive the current zone even if they missed an intermediate snapshot.

Revision 3 adds two guards and combat fields. Entities retain their IDs during defeat. At zero HP, `respawn_ticks` counts down to revival. `last_hit_tick` is null until damage occurs. Each entity has exactly one of `player` and `mob`. Monster states are `patrol`, `guard`, `chase`, `attack`, `flee`, `return` and `defeated`. The observer debug waypoint and state refer to monster 1.

The latest player action is null until a result is available. For example, `{"tick":160,"action":"ranged","result":"hit","target_id":2,"amount":15}` reports actual damage. Other results include `healed`, `miss`, `protected`, `cooldown`, `exhausted`, `cancelled` and `unrecognized`. Amount is zero and target is null for actions without a hit or heal. Snapshots can skip intermediate results.

Each entity has a server-assigned `level` in the positive unsigned 32-bit range. This field is read-only for clients. The optional scenario build also sends `{"type":"input_queued"}` after enqueueing valid gameplay input. It acknowledges queue order. The next manually advanced snapshot reports the outcome.

## Errors

`{"type":"error","code":"invalid_input","message":"Movement input is outside allowed ranges."}`. Handshake failures close the socket. Other malformed or unauthorized messages are rejected. Closing a player connection removes its entity. A new connection creates a new entity; no persistence or automatic reconnect in A.
