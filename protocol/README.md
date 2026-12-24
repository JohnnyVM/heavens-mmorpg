# Heavens Protocol v1

One JSON object per WebSocket text message. Fields use snake_case; `type` is the discriminator. Rust is the authoritative parser. TypeScript mirrors the contract. The local endpoint is `/ws` (Vite proxies to the server). Coordinates are metres, Y-up, +X right, -Z forward when yaw is zero. Yaw is radians around Y.

## Handshake

1. Client sends `{"type":"hello","version":1,"role":"player"}`. An observer sends `role: "observer"` and the `token` supplied by the developer. Token is not in the URL or client bundle.
2. Server sends `{"type":"welcome","version":1,"role":"player","tick_hz":10}` or `error` and closes.
3. Client sends `{"type":"join_instance","instance_id":"instance_001"}`.
4. Server sends `{"type":"joined","instance_id":"instance_001","player_id":2}`. Observer gets `null` and never spawns an entity.
5. Server publishes full dynamic snapshots at 10 Hz. Slow clients can skip intermediate snapshots. Clients discard non-increasing ticks and reject mismatched map revisions.

## Movement

```json
{"type":"move_input","sequence":1,"forward":1,"strafe":0,"yaw":0}
```

Only joined player sessions can send movement. Sequence is an increasing unsigned 32-bit integer per connection. Forward and strafe are finite numbers in [-1, 1]; yaw is in [-2π, 2π]. Server clamps diagonal speed through normalization. Stale input expires after five ticks (500 ms). Positions are never supplied by a client. Observers receive a `read_only` error if they submit movement.

## Snapshot

```json
{
  "type": "snapshot",
  "tick": 150,
  "instance_id": "instance_001",
  "map_id": "test_world",
  "map_revision": 1,
  "entities": [
    {"id": 1, "type": "mob", "position": [8, 0, -15], "yaw": 0, "safe_zone": false},
    {"id": 2, "type": "player", "position": [-20, 0, 16], "yaw": 0, "safe_zone": true}
  ]
}
```

Observer snapshots additionally contain `"debug":{"mob_state":"patrol","patrol_target":1,"tick_ms":0.03}`. `tick_ms` is measured server simulation-step CPU/wall duration, not network latency. Map JSON and GLB are fixed development assets served by the Rust process. Only observer sessions receive runtime debug information.

## Errors

`{"type":"error","code":"invalid_input","message":"Movement input is outside allowed ranges."}`. Handshake failures close the socket. Other malformed or unauthorized messages are rejected. Closing a player connection removes its entity. A new connection creates a new entity; no persistence or automatic reconnect in A.
