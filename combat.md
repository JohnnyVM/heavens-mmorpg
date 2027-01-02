# Combat rules and tuning

This guide defines current combat behavior. Use the [protocol](Protocol.md) for message fields, the [client guide](client.md#session-and-input) for controls and the [physics design](docs/physics.md) for solver details. The [verification cases](#verification) connect the rules to existing checks.

## Action timing and authority

Distances are in metres. The Heavens server runs each instance at 10 ticks per second. One tick is 100 ms. Pausing an instance freezes its combat timers. Players and scripts use the same commands. The client chooses input and displays the selected direction. The server validates equipment, aim and resources, resolves contact and publishes the outcome.

1. Validate input before replacing an actor's pending order. Keep compatible movement and facing updates. A later look can turn the actor while a released strike keeps its own direction, yaw and height.
2. Apply pending orders and eligible follow-up strikes. Advance the clock, equipment, held actions, recovery and movement. Resolve weapon sweeps, then projectiles, then monster behavior and lunges.
3. Read the resulting snapshot. A queued command acknowledges receipt. Use the combat phase, hit records and projectile impacts to determine what happened. A late impact can arrive after the shooter has started another action.

A connected player refreshes a held preparation, guard or draw within five ticks. After more than five ticks without a refresh the server clears the hold. A script can hold an action without periodic input. A refresh preserves the original start time.

## Equipment and protection

A novice starts with a dagger in the right hand, an empty left hand and a crystal book and basic bow in inventory. The physics arena can provide a different starting weapon. A bow or book occupies both hands. A wand fits in the left hand alongside a melee weapon.

The Village guide and smith start empty-handed. Their dialogue roles determine their appearance. Players and scripted fighters retain their normal equipment.

Stowing or drawing takes 10 ticks each. A swap takes 20 ticks. In a dagger-to-bow swap, the dagger leaves the hand at tick 10 and the bow occupies both hands at tick 20. Movement and aiming remain available. A successful change cancels an unfinished preparation, guard or draw. Wait for `character.change` to become null before attacking, guarding, evading or casting.

The Village is safe. Its training yard permits attacks against practice targets. Elsewhere in a safe area, damaging attacks are blocked. Healing is available throughout. A projectile launched from the yard can damage only practice targets. A projectile launched outside protection keeps that eligibility if its shooter later enters a safe area. Contact with a protected actor stops the projectile.

Outside safe areas, melee and projectiles can hit other adventurers, including party members. In the physics arena, a scripted teammate stops a melee stroke without taking damage.

## Bodies and movement

Living actors use the dimensions below for movement. A melee weapon, projectile or lunge tests the attached hitboxes of a moving skeleton for damage. Adventurers, goblins and cockroaches have skeletons. Slimes and practice targets have a single body box. Defeated actors become passable. Practice targets stay fixed.

| Actor | Width | Length | Height |
| --- | ---: | ---: | ---: |
| Adventurer | 0.58 | 0.58 | 1.77 |
| Slime (guard or patrol) | 0.70 | 0.70 | 0.50 |
| Goblin | 0.40 | 0.40 | 1.20 |
| Cockroach | 0.42 | 0.76 | 0.32 |
| Dummy | 0.64 | 0.64 | 1.95 |
| Bullseye | 0.64 | 0.64 | 2.07 |

A full movement input gives an adventurer 4.5 m/s. Diagonal input has the same maximum speed. A stronger actor can walk into a weaker actor and push it. The weakest Strength advantage in the contact group determines how far it moves. A blocked or immobilized actor stops the group.

## Stance and movement

A visible opponent within the larger of the two melee reaches plus 1 m raises the weapon into a ready stance. Opposing scripted teams are hostile from the start. Adventurers outside the same party become opponents for 10 seconds after either damages the other. Further damage refreshes the timer. The ready stance is visual. Nearby opponents alone leave walking speed unchanged. Guard requires an explicit action.

A free left hand supports a sword or mace below the right hand while the handle is in reach. A wide cut can release that grip. A wand occupies the left hand and keeps the weapon one-handed. Unarmed fighters raise both fists in combat. The right fist delivers the punch.

Evade left, right or backward for 12 stamina. Evading cancels preparation, guard, bow draw and any riposte opportunity. The step replaces walking for two ticks and covers up to 0.45 m per tick. Walls, bodies and leg injuries limit the displacement. A strike misses only if the defender moves clear of its trajectory.

## Melee

### Direction and aim

Equipping a dagger selects thrust. Equipping a sword or mace selects overhead. A tap uses the current selection. The dagger and sword support all five cuts and thrust. The mace supports the five cuts. Empty hands use punch.

Hold left mouse with pointer lock or Space without it. On touch, swipe in the attack zone. Move toward a point of the star to select a cut. In first person, the star appears during preparation and when a melee weapon is ready in the training yard or outside a safe zone. The red point marks the side the stroke starts from. A red center marks thrust. Press R or double-tap the zone to thrust with a dagger or sword.

These are the defaults in **Menu → Options → Mobile keymap**. When double-tap is available, a single tap waits 250 ms for the next press and keeps the aim from the first lift. A second tap replaces the first strike. A swipe selects a cut immediately and allows direction changes until release. A stationary hold guards after 300 ms. Lift to end guard without striking. Bow draws and spell tracing use the same zone independently of the melee keymap.

Mouse and touch accumulate movement until it reaches 10 pixels, then select the nearest point and reset the accumulated movement. Measure the angle from screen up, positive clockwise. The boundaries are halfway between adjacent points.

| Direction | Marker angle | Example movement in pixels |
| --- | ---: | --- |
| `overhead` | 0° | (0, −30) |
| `upper_left` | −60° | (−18, −26) |
| `upper_right` | +60° | (+18, −26) |
| `lower_left` | −135° | (−24, +24) |
| `lower_right` | +135° | (+24, +24) |

An absolute angle below 30° selects overhead. From 30° up to 97.5° it selects an upper cut. From 97.5° through 180° it selects a lower cut. A straight downward gesture keeps lower left if already selected and otherwise selects lower right. Screen Y increases downward.

Focus assists camera tracking and strike height. Tab cycles visible adventurers and goblins within 6 m. Hold Tab to clear focus or tap the same target again on touch. A strike carries yaw, height and direction. The swept weapon determines the target. The client clamps strike height between the weapon frame's `min_height` and 1.76 m for an adventurer or 1.19 m for a goblin. The server checks that range again.

### Reach and damage

| Weapon | Reach | Stamina | Outward ticks | Base damage | Strength scale | Dexterity scale |
| --- | ---: | ---: | --- | --- | ---: | ---: |
| Fists | 0.58 m | 6 | 3 | 8 Blunt | 0.5 | 0 |
| Dagger | 0.945 m | 8 | 3 | 18 Slash or 24 Piercing | 0.8 | 0.3 |
| Sword | 1.16 m | 12 | 5 cut, 4 thrust | 30 Slash or 26 Piercing | 1.2 | 0.3 |
| Mace | 1.05 m | 16 | 6 | 22 Blunt | 1.1 | 0 |

### Preparation, release and contact

An overhead cut descends. Upper cuts travel diagonally from the named side and lower cuts rise. A thrust extends the point forward.

- **Prepare.** Send `/melee` with `"action":"prepare"` and update the direction to feint. Changing direction or canceling costs nothing.
- **Release.** Send the final direction, yaw and height. The server charges once when the strike starts. A tap adds one preparation tick. A held preparation that has reached its start tick and matches the released direction can start the outward stroke immediately. A riposte also skips that extra tick.
- **Follow-up.** During a committed stroke, keep at most one pending melee release. A newer release replaces it. Check eligibility and charge the follow-up when it starts.
- **Contact.** Test the moving weapon against moving parts, guards, opposing blades and terrain over the whole tick. A stroke stops at the first resolving contact. A sword cannot continue through one target to hit another. A clash reverses both live blades. A blade that already stopped cannot clash later. Simultaneous hits use the same pre-impact state, so two lethal strikes can both land.

For example, prepare an upper-left cut with a dagger, then change to lower right. Stamina stays at 100. Release lower right at yaw 0 and height 1.2 m. The server spends 8 stamina and locks that path. A later turn cannot redirect it. The swing costs 8 even if the target steps clear.

Terrain and blade clashes take priority over simultaneous body contact. The return retraces the traveled path relative to the moving shoulder and checks terrain. A wall can hold the blade until the shoulder moves clear. Agility shortens the return by 2% per point above 1, up to 50%.

## Defense

Hold Q or keep a finger still in the attack zone with a dagger, sword or mace. The weapon must intercept the incoming stroke or lunge. Facing a nearby lunging monster lowers the guard. Arrows and spells pass through it.

The first two guard ticks allow a free parry. Refreshing guard preserves the original window. A parry opens three ticks for a manually released riposte. After the parry window, each interception costs 10 stamina. Test simultaneous interceptions as a group. With 15 stamina and two simultaneous strikes, the defender cannot pay 20. The guard breaks and both attacks continue along their paths.

## Stamina and exhaustion

Start with 100 stamina. Charge a strike, shot, step or block when it executes. A miss costs the same as a hit. Preparation and partial bow draw reserve nothing. Holding a fully drawn bow has its own cost.

An unaffordable attempt spends the remaining stamina and starts six ticks of exhaustion. A failed strike returns to preparation without a swing. A failed shot ends the draw without launching an arrow. Each fresh failed attempt, including one at zero stamina, restarts the pause and increments `exhaustion_count`. Flash the stamina bar on a count change. Movement, looking and preparation remain available.

Recovery begins three ticks after exertion when the weapon is ready and the fighter has ended active preparation, evasion, guard or draw. Exhaustion delays recovery until its cooldown ends. Base recovery is 5 stamina per second. Agility adds 0.5 per point above 1 and Archers recover 5 extra per second.

## Monster attack cycle

Porings and cockroaches attack without a warning. A lunge deals 9 base Blunt damage. A monster locks its direction at the start. The lunge sweeps its body forward up to 50 cm. The movement collider limits displacement. The strike can reach a part inside the first blocking actor's collider, within the full 50 cm reach. It hits the first eligible opponent touched once. A damaging lunge pushes a surviving target 10 cm per point of monster Strength advantage. Adventurer weapon hits and arrows cause no knockback. Terrain, other bodies and movement boundaries limit displacement. A damaging weapon hit interrupts a monster’s attack and pursuit for 300 ms. A sidestep or knockback can make the lunge miss.

| Phase | Duration | Movement |
| --- | ---: | --- |
| Attack | 100 ms | Up to 50 cm forward |
| Landing | 100 ms | Hold the contact or stopping point |
| Retreat | 200 ms | Up to 50 cm backward along the original direction |

The slime hops backward and the cockroach scuttles back. Both retreat after a miss or a wall collision. A barrier can shorten the retreat. The cycle counts toward the cooldown. At Agility 1 the interval is 12 ticks, at 11 it is 8 ticks, and the minimum is 3 ticks. The monster finishes its retreat before another attack.

A monster normally detects visible adventurers within 6 m and pursues within 14 m of home. Damage adds threat. Highest threat wins, followed by shortest distance and lowest ID. Slimes and cockroaches within 7 m can assist each other. Chase and flight use 3 m/s. A monster flees at 15 HP or less or against an adventurer at least five levels higher. After losing sight it investigates the last known position for three seconds before returning home at 2 m/s to heal and clear threat.

The sewer goblin patrols alone. It prepares its mace for three ticks and mixes four overhead cuts with six alternating left and right diagonals per ten strikes. Against a melee weapon it raises guard after the second swing and every third swing thereafter, for up to four ticks. A damaging hit breaks preparation or guard. A released swing keeps its locked path unless the goblin dies or loses the ability to attack. Below 16 stamina the goblin backs off to recover. Its smaller arms give the full-size mace about 0.895 m of reach.

## Projectiles and impact feedback

Arrows and spells launch at eye height (1.65 m). A projectile stops at the first ground, obstacle, map edge or living actor contact. An expired projectile in open air disappears. A surface impact stays at its contact point. An actor impact follows the actor's position and facing until the actor disappears.

| Projectile | Speed | Maximum flight | Impact |
| --- | ---: | ---: | --- |
| Bow or longbow | Up to 20 m/s | 0.7 s | Arrow remains for 30 s, then fades over 1 s |
| Bolt | 8 m/s | 1.5 s | Electric sparks and a mark fading over 5 s |
| Fire Bolt | 8 m/s | 1.5 s | Embers and a mark fading over 5 s |

### Bow draw and release

1. Hold right mouse or the touch attack zone to send `/bow` with `"action":"start"`. Aim with the mouse or the separate look stick. Send `aim` updates while holding. The server measures elapsed ticks from the first start. A repeated start or aim update preserves the draw clock.
2. Draw strength equals elapsed ticks divided by 10 for the basic bow or 15 for the longbow, capped at 1. The server scales launch speed and damage by this fraction. Sway increases during the hold and doubles while moving. At full draw, holding drains 5 stamina per second. Reaching zero ends the draw without firing.
3. Release consumes the live draw. Below 10% strength, including a same-tick press and release, the shot cancels. Otherwise pay the full shot cost once and launch one arrow with the release aim and server-computed sway. A duplicate release cannot fire a second arrow.
4. R, touch cancellation or releasing outside the touch zone cancels the draw. Canceling avoids the shot cost. Stamina already spent holding at full draw stays spent.

For example, a basic bow released after five ticks fires at 10 m/s for 18 stamina. It has half its full-draw damage before defense. Gravity accelerates arrows downward at 9.81 m/s². Spells travel straight.

The arrow shaft shows the launch direction. A temporary bow guide appears in the training yard. Accepted attacks show a brief animation at the center, including misses. Damage appears above each target and critical hits use gold text.

For consecutive melee poses, the browser starts the impact sound, target reaction and damage number when the displayed blade reaches the confirmed contact. The blade briefly holds there before catching up during the same return interval. Skipped poses use the recent result directly. Movement, aim, recovery and the riposte deadline continue on the instance clock.

Parries ring and highlight the available riposte. Armor sounds apply only when the covered torso is struck. Low stamina brings heavier breathing and lowers idle hands until recovery. The player menu can disable camera motion on impact. Reduced motion also suppresses camera impulses, hand fatigue and weapon trails.

## Abilities and resources

| Ability | Input | Cost | Effect |
| --- | --- | --- | --- |
| Basic bow | Hold and release | 18 stamina | 15 Piercing at full draw |
| Longbow | Hold and release | 24 stamina | 20 Piercing at full draw |
| Bolt | Upward stroke | 25 mana | 30 Electric |
| Fire Bolt | Mage, triangle | 35 mana | 45 Fire |
| Mend | Left-to-right V | 20 mana | Restore up to 30 HP to the caster |
| Greater Mend | Cleric, heart | 35 mana | Restore up to 60 HP to an aimed party member or the caster |

Spell gestures require standing still and expire after 3 seconds. Equip the crystal book or a wand to cast. A wand adds 25% to Bolt and Fire Bolt damage.

Adventurers start with 100 HP and 100 mana. Monsters start with 60 HP. Each point above 1 grants 5 HP for Vitality, 5 stamina for Strength or 5 mana for Intelligence. Warriors gain 20 HP and Mages gain 20 mana. Spell cooldown starts at 0.6 seconds and decreases by 0.012 seconds per Dexterity point above 1 to a minimum of 0.3 seconds. Fractional ticks carry forward.

Mana recovery is 10 per second plus 1 per Intelligence point above 1. It resumes when the spell cooldown ends. Wounded adventurers recover 1 HP every 10 seconds.

## Damage and rewards

Weapon scaling uses attribute points above 1. Both bows add 0.2 per Strength point and 0.9 per Dexterity point. Intelligence adds 1 damage per point above 1 to offensive spells. Mages multiply spell damage by 1.2. Clerics multiply healing by 1.3.

Only an offensive spell hitting the rear half of a target scores a critical hit. Multiply its damage by 1.5 before defense. Use the incoming direction at contact. Melee and arrows use their normal damage from every side. Combat uses no Luck roll or weapon proficiency modifier.

Physical defense is 0.5 per Vitality point above 1, plus 2 for a Warrior. Magical defense is 0.5 per Intelligence point above 1. Subtract defense, apply armor and damage resistance, then round down. Torso armor reduces Slash by 40%, Piercing by 25% and Blunt by 10%. Damage can reach zero.

Each distinct part takes its own resolved damage once. The actor takes the highest of those amounts once. Part HP is independent of actor HP. The [adventurer](resources/skeletons/adventurer.json) and [cockroach](resources/skeletons/cockroach.json) files specify maximum HP as a percentage of maximum actor HP, rounded up, and the response for each part.

At zero HP, `stop` prevents movement and attacks. `block_attacks` and either disabled arm prevent weapon attacks. One or more legs with `halve_speed` halve walking and evasion speed once. A removed leg loses its hitbox until revival. Healing spells restore actor HP and one attached part, prioritizing disabled parts and then the lowest remaining HP percentage. Revival restores every part.

Practice targets report damage without losing HP or awarding XP. Defeated adventurers revive after 5 seconds and monsters after 10 seconds. An adventurer earns XP and gold for the last hit on a monster. Defeating another adventurer grants no reward. Living party members in the instance within 20 m of the defeated monster share the reward, with the remainder going to the killer.

## Verification

Use these cases when changing combat. The [verification workflow](.github/workflows/verify.yml) runs the server, integration and browser checks. For a manual check, start a fresh Heavens server and use the [Village practice route](README.md#practice-in-the-village).

| Scenario | Expected result | Existing coverage |
| --- | --- | --- |
| Start with a dagger and switch to the bow | The old weapon leaves at tick 10. The bow is usable after tick 20. | [Equipment tests](server/src/world.rs) |
| Hold a cut, change direction twice, then release | The red point follows the selection. Only the final cut executes and costs stamina. Canceling spends nothing. | [Chrome combat](tests/browser_combat.py) and [server action tests](server/src/world.rs) |
| Try an 8-stamina thrust with 7 remaining, then retry at zero | No swing or damage. The second failure restarts exhaustion. At base recovery the first whole point returns on the seventh tick after the last failure. | [Exhaustion test](server/src/world.rs) |
| Parry a sword or break a held guard | A parry opens a riposte. An unpaid block lets the stroke continue. | [Weapon contacts](server/src/world/weapons.rs) and [combat tests](server/src/world/combat.rs) |
| Swing a sword with two targets along its path | Only the first target takes damage. Proximity alone leaves walking speed unchanged. | [Melee tests](server/src/world.rs) |
| Evade a lunge in the sewer | A side or back step costs 12 stamina. A lunge misses if the step clears its path. | Manual check with a Poring or cockroach |
| Release twice or cancel a draw | One arrow per valid draw. A canceled or stale draw cannot fire. An arrow passes through guard. | [Bow tests](server/src/world.rs) and [Chrome combat](tests/browser_combat.py) |
| Strike a dummy, shoot a bullseye or fight in the sewer | Practice reports damage without reducing HP or granting XP. Monster kills award XP and gold. | [Scripted practice](scripts/test.hvn), [bullseye test](server/src/world.rs) and [party checks](tests/instances.mjs) |
| Cross two blades or land simultaneous lethal hits | A clash reverses both strokes. Simultaneous lethal hits both resolve. | [Weapon tests](server/src/world/weapons.rs) and [live arena](tests/browser_physics.py) |

## Implementation

- [Instance tick](server/src/world.rs) and [order replacement](server/src/world/orders.rs)
- [Combat and projectiles](server/src/world/combat.rs) and [weapon sweeps](server/src/world/weapons.rs)
- [Body geometry](server/src/world/shape.rs) and [combat stance](server/src/world/control.rs)
- [Monster behavior](server/src/world/monsters.rs)
- [Damage](server/src/world/damage.rs) and [attributes](server/src/world/rpg.rs)
- [Mouse and touch input](client/src/input.ts), [focus and aim](client/src/physics.ts) and [combat indicators](client/src/main.ts)
- [Client animation](client/src/actor.ts) and [impact rendering](client/src/rendering.ts)
- [Snapshot fields](Protocol.md)
