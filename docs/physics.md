# 3D physics and game engine

This is the agreed design for the Heavens redesign. Each instance has one 3D physics world. **Physics determines what touches, where and when. The game engine decides what happens next.** The Heavens server validates actions and publishes the authoritative result.

## One interval, one timeline

The world uses XYZ coordinates with Y up. Terrain consists of permanent, immovable solid blocks representing objects and limits. Actors have skeletons with polygonal collision geometry. The first representation uses solid rectangular boxes attached to skeleton parts. A part can have several boxes. Weapons can have several surfaces with different effects.

All actors, weapons and projectiles move on the same timeline. Physics evaluates the full motion between ticks, including rotation and contacts that begin and end between snapshots. Solid volumes cannot penetrate one another. The weapon's grip is an allowed attachment to the wielder.

```mermaid
flowchart TD
    Input["Client, script or AI requests actions"] --> Server["Heavens server validates against confirmed state"]
    Server --> Motion["Game engine supplies motion for every actor"]
    World["Terrain, skeletons and solid boxes at tick n"] --> Solve
    Motion --> Solve["Physics advances all shapes in XYZ"]
    Solve --> Contact{"Contact before or at the end of the interval?"}
    Contact -->|Yes| Batch["Report all contacts at the earliest instant together"]
    Batch --> Rules["Game engine decides damage and motion for all participants"]
    Rules --> Apply["Physics applies the decisions at that instant"]
    Apply -->|Time remains| Solve
    Apply -->|Interval complete| Publish
    Contact -->|No| Publish["Server publishes tick n + 1 and action results"]
```

The game engine supplies each motion's actor, weapon or other shape, starting pose, direction, distance, radius where applicable, rotation and timing. Physics reports the contact time, involved shapes and surfaces, contact points and poses. It groups simultaneous contacts before any gameplay decision. Actor processing order gives no priority.

A push, stop or reversal changes the path immediately. Physics solves the remainder of the interval from the updated poses. For example, in a 100 ms tick, a hit at 35 ms leaves 65 ms to solve. A second hit predicted at 60 ms on the old path may disappear. The next redraw shows the resulting motion.

## Client aim and server validation

The client locks the slash height and direction **at attack input**, before preparation. The selected enemy determines height only. The arc stays centered on the player's initial horizontal aim while the player looks or walks elsewhere.

```mermaid
flowchart TD
    Aim["Read current view, torso and weapon poses"] --> Enemy{"Visible enemy in front?"}
    Enemy -->|Yes| Pick["Smallest angle to view center, then nearest distance"]
    Enemy -->|No| Own["Use the attacker's own torso"]
    Pick --> Height["Use the selected torso center as target height"]
    Own --> Height
    Height --> Reach{"Reachable height along the whole preparation path?"}
    Reach -->|No| Reject["Client keeps current pose and allows retry"]
    Reach -->|Yes| Lock["Lock nearest reachable height relative to shoulder and initial horizontal aim"]
    Lock --> Check{"Server confirms reach from its own poses?"}
    Check -->|No| Correct["Reject and send confirmed pose to client"]
    Check -->|Yes| Prepare["Keep client aim and begin preparation"]
```

The client considers the entire preparation path when choosing the nearest reachable height. The server validates the actor, equipment and requested path using its own confirmed poses and weapon data. If the enemy moves, the server keeps the valid locked aim. Physics determines whether the weapon connects. Future weapons may allow per-tick angle corrections.

## Preparation and attack phases

Each weapon definition provides a fixed starting side and default speeds. The game engine determines the effective values.

| Motion | Timing |
| --- | --- |
| Preparation | Linear speed for the grip and angular speed for the weapon |
| Outward slash | Angular speed along the attack arc |
| Return | Independent angular speed back along the traveled arc |
| Torso alignment | Normal limited turning speed, independent of weapon preparation |

The grip travels directly from its current position to the starting position relative to the shoulder. The weapon rotates as it travels. Both finish together by slowing whichever would finish first. A zero distance or angle contributes zero time.

`preparation duration = max(distance / linear speed, rotation angle / angular speed)`

The weapon drives the wrist and arm. Its grip determines the wrist pose, and inverse kinematics solves the arm pose. Physics checks the swept space of all moving boxes, including the blade as it rotates.

The torso turns toward the locked direction while the weapon prepares. Whichever finishes first holds its pose. The slash begins only when both are ready.

```mermaid
stateDiagram-v2
    [*] --> Ready
    Ready --> Preparing: Valid attack
    Preparing --> Swinging: Both ready
    Swinging --> Returning: Stop or finish
    Returning --> Recovering: Weapon back
    Preparing --> Recovering: Cancel
    Recovering --> Ready: Torso aligned
    Recovering --> Preparing: New attack
```

The slash sweeps **120° about the shoulder**, from 60° on the weapon's starting side to 60° on the other side of the locked aim. The arc follows the shoulder's position. The torso stays aligned with the attack through the return.

When the outward swing stops, the weapon immediately retraces its arc from the contact point. A swing that travels 75° returns through 75°. With no obstruction, return time is the angle traveled divided by return angular speed. The next attack waits for the weapon to reach its starting pose.

Only preparation can be canceled. Terrain or loss of reach cancels it, and a weapon clash can cancel it. Keep the last clear, reachable weapon pose relative to the shoulder. A retry uses the current torso and weapon poses, a new aim and a newly calculated path.

## Walking, looking and recovery

Walking remains available during preparation, the slash and the return. Movement follows the current view direction. The camera turns freely. Walking speed stays normal by default, with any slowdown determined by the game engine for the weapon and phase.

Physics solves walking, torso rotation, shoulder motion, the arm and the weapon together. If walking causes the weapon to hit a wall during preparation, cancel the attack and solve the remaining movement with the weapon held at its last clear pose. During return or after cancellation, block movement that would force the weapon through terrain. Allow movement away or along the wall wherever the body and weapon fit.

After return or cancellation, the torso turns toward the current view at limited speed. Physics checks the turn for collisions and limits it to the last clear angle. A new attack can interrupt that turn and prepare from the actual poses.

## Contact decisions

Physics reports every contact, including non-damaging surfaces and contacts with the wielder outside the grip. The game engine evaluates the weapon, phase, surfaces and affected parts. It returns the resulting motion decisions to physics.

| Contact | Game engine response |
| --- | --- |
| Terrain | Always stops the weapon. Cancel preparation or immediately return from an outward swing. For current weapons, simultaneous terrain contact prevents body damage. |
| Sword guard against an enemy | Stop the outward swing and return without damage. Other weapons can define different responses for their surfaces. |
| Outward hit on a body part | Continue through the part only if the weapon is a dash weapon **and** the hit kills that part. Otherwise stop and return. Terrain still blocks continuation. |
| Weapon against weapon | When two outward blades touch, both return. Neither deals damage at that instant. Preparation rules remain weapon-specific. |
| Wielder or another actor | Decide the response from the weapon and phase, including during return. The grip attachment is allowed. |

```mermaid
flowchart TD
    Group["All contacts at one instant"] --> Resolve["Game engine evaluates weapons, surfaces, phases and body parts together"]
    Resolve --> Damage["Apply eligible damage and determine which parts died"]
    Damage --> Terrain{"Terrain contact for this weapon?"}
    Terrain -->|Yes| Stop["Stop at contact and apply the phase response"]
    Terrain -->|No| Hit{"Outward hit on a body part?"}
    Hit -->|Yes| Dash{"Dash weapon and struck part killed?"}
    Dash -->|No| Stop
    Dash -->|Yes| Continue["Continuation permitted through that part"]
    Hit -->|No| Other["Apply the weapon and phase rules"]
    Stop --> Update["Send all motion decisions together to physics"]
    Continue --> Update
    Other --> Update
```

The diagram shows the constraints on each weapon after the game engine considers the entire contact group. A clash can change both weapons' paths. For current weapons a wall or opposing blade takes priority over a simultaneous body contact.

### Damage by part

Damage eligibility depends on the weapon, contact surface and phase. A weapon can have damaging surfaces during preparation, the outward stroke or the return. Each damageable part can take **one hit per stroke**, even if several boxes on that part touch the weapon.

A damaging return can hit the same part again only after the weapon fully separates from that part and makes fresh contact. Reversing while still touching it does not count as a new hit.

A monster defines which parts have their own health and which share a pool. Three Hydra heads can each take one hit in a stroke, reducing shared health three times if all three hits qualify. A head sharing health counts as killed when the pool reaches zero, unless the game engine specifies a separate rule for that monster. A surviving head stops even a dash weapon.

## Precision and future reconciliation

The requirement is mathematically exact, coherent motion and contact ordering throughout the interval. A fixed set of pose samples can miss a contact. The solver must account for the trajectories of rotating boxes and moving joints as well as translation.

Exact contact times and repeatable results are separate requirements. The numerical representation, contact-time comparison, persistent contact handling and the method for achieving exactness remain open implementation questions. Weapon-specific clash outcomes and monster exceptions belong to game rules.

### Rotating box prototype

The [Rust prototype](../physics/src/lib.rs) solves a single interval with linear pivot motion and normalized linear quaternion interpolation. A fixed local offset makes the box follow the pivot's rotation. Angular speed varies within the stroke. The caller supplies the interval duration, and the solver returns exact fractions of that duration.

The input coordinates and quaternion coefficients use rational numbers and rational multiples of √3. This represents the endpoints of a 120° slash exactly. The solver isolates roots of the separating-axis equations and compares them exactly, including ties between different equations. [Contact intervals](../physics/src/geometry.rs) distinguish a single instant of contact from continuous overlap. The caller must track existing contacts when starting another interval.

The [return stroke](../physics/src/weapon.rs) retains the exact contact root. At fraction `u` of the return duration it evaluates the original arc at `contact × (1 − u)`. The shoulder travels linearly from its world position at contact to the supplied world destination. The other box uses world coordinates over the same return interval. A stationary wall has identical start and end poses. Contact times increase from zero at reversal to one at completion.

The solver represents the return's starting pose with polynomials evaluated at the isolated contact root. This keeps the shoulder and weapon motion exact for collision queries. The [terrain response](../physics/src/wall.rs) stops an outward swing at the first new wall contact and starts the return there. It removes inward shoulder movement while preserving sliding and retreat. It checks the remaining path after each change. If rotation alone would force the weapon through terrain, it holds the last clear angle and reports an incomplete return.

For a new path, the prototype samples the grip and orientation at contact as floating-point values. It uses those values as the new starting pose and solves the next path's contacts exactly from that input. The [two-segment arm solver](../physics/src/arm.rs) calculates the elbow and wrist from each sampled pose and reports unreachable grips.

Every instance uses the box solver for movement, projectiles, lunges and [weapon sweeps](../server/src/world/weapons.rs). Each tick checks one piece of the outward arc against moving skeleton parts, single-body targets, other outward blades and terrain. A stopped blade cannot clash later in the same tick. The return retraces the recorded poses relative to the moving shoulder. The arena accepts a numeric `team` on scripted placements. A teammate stops the weapon without taking damage.

Run the same cases natively and in WebAssembly from the repository root with the [README toolchain](../README.md#start-natively-on-windows).

```powershell
cargo test --locked -p heavens-physics --test contacts
node tests/physics_wasm.mjs
```

Future clients can run the same physics and game rules locally during a disconnection. On reconnect, they compare actions and outcomes against the authoritative server state. A proposed reconciliation method is to restore the confirmed state and replay still-pending actions in order. This requires shared geometry, rules, arithmetic and action ordering.
