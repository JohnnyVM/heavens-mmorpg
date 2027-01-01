# Combat rules and tuning

The Heavens server simulates combat at 10 ticks per second. One tick is 100 ms. Distances are in metres. Scripts and players use the same commands, and each instance's clock controls attack timing and impact lifetimes.

## Bodies and movement

Living actors use the dimensions below for movement. A melee weapon, projectile or lunge tests the attached hitboxes of a moving skeleton for damage. Adventurers and cockroaches have skeletons. Slimes and practice targets have a single body box. Defeated actors become passable. Practice targets stay fixed.

| Actor | Width | Length | Height |
| --- | ---: | ---: | ---: |
| Adventurer | 0.58 | 0.58 | 1.77 |
| Slime (guard or patrol) | 0.70 | 0.70 | 0.50 |
| Cockroach | 0.42 | 0.76 | 0.32 |
| Dummy | 0.64 | 0.64 | 1.95 |
| Bullseye | 0.64 | 0.64 | 2.07 |

A full movement input gives 4.5 m/s. Diagonal input has the same maximum speed. A stronger actor can walk into a weaker actor and push it. The weakest Strength advantage in the contact group determines how far it moves. A blocked or immobilized actor stops the group.

## Stance and movement

A visible opponent within the larger melee reach plus 1 m raises the weapon into a ready stance. Opposing scripted teams are hostile from the start. Adventurers outside the same party become opponents for 10 seconds after either damages the other. Further damage refreshes the timer. The ready stance is visual. Guard requires an explicit action.

Evade left, right or backward for 12 stamina. The step covers up to 0.45 m on each of two ticks. Walls and bodies limit the path. Leg injuries scale each step. A strike misses when the defender moves clear of its trajectory.

## Melee

| Weapon | Reach | Stamina | Outward ticks | Base damage | Strength scale | Dexterity scale |
| --- | ---: | ---: | --- | --- | ---: | ---: |
| Fists | 0.58 m | 6 | 3 | 8 Blunt | 0.5 | 0 |
| Dagger | 0.945 m | 8 | 3 | 18 Slash or 24 Piercing | 0.8 | 0.3 |
| Sword | 1.16 m | 12 | 5 cut, 4 thrust | 30 Slash or 26 Piercing | 1.2 | 0.3 |
| Mace | 1.05 m | 16 | 6 | 22 Blunt | 1.1 | 0 |

An overhead cut descends. Upper cuts travel diagonally from the named side and lower cuts rise. A thrust extends the point forward. Change direction while preparing to feint. Release locks direction, yaw and height. A tap prepares for one tick. A prepared strike or riposte can start immediately. A fighter can queue one follow-up during a committed attack.

The first contact with a body part, opposing outward blade or terrain stops the stroke. Terrain and blade clashes take priority over a simultaneous body contact. The return retraces the traveled path and checks terrain. A wall can hold the blade until the shoulder moves clear. Agility shortens the return by 2% per point above 1, up to 50%.

## Defense

A dagger, sword or mace can intercept a strike. A fighter facing a nearby monster lowers the guard. Blocking within the first two ticks costs no stamina and gives three ticks to begin a riposte. A held block costs 10 stamina per interception. Simultaneous interceptions share one resource check. If the defender cannot pay, the guard breaks and the incoming attack continues. Arrows and spells pass through a guard.

## Stamina and exhaustion

The Heavens server charges stamina when a strike, shot, step or block executes. A miss costs the same as a hit. Canceling preparation costs nothing. An unaffordable attempt spends the remaining stamina, stops the attack and starts six ticks of exhaustion. Each fresh failed attempt restarts that pause and flashes the stamina bar. A fighter can move, look and prepare while exhausted.

Recovery begins three ticks after exertion when the weapon is ready and the fighter has ended active preparation, evasion, guard or draw. Exhaustion delays recovery until its cooldown ends. Base recovery is 5 stamina per second. Agility adds 0.5 per point above 1 and Archers recover 5 extra per second.

## Monster attack cycle

Slimes and cockroaches attack without a warning. A monster locks its direction at the start. The lunge sweeps its body forward up to 50 cm. The movement collider limits displacement. The strike can reach a part inside the first blocking actor's collider, within the full 50 cm reach. It hits the first eligible opponent touched once. A damaging lunge pushes a surviving target 10 cm per point of monster Strength advantage. Terrain, other bodies and movement boundaries limit displacement. A damaging weapon hit interrupts a monster’s attack and pursuit for 300 ms. A sidestep or knockback can make the lunge miss.

| Phase | Duration | Movement |
| --- | ---: | --- |
| Attack | 100 ms | Up to 50 cm forward |
| Landing | 100 ms | Hold the contact or stopping point |
| Retreat | 200 ms | Up to 50 cm backward along the original direction |

The slime hops backward and the cockroach scuttles back. Both retreat after a miss or a wall collision. A barrier can shorten the retreat. The cycle counts toward the cooldown. At Agility 1 the interval is 12 ticks, at 11 it is 8 ticks, and the minimum is 3 ticks. The monster finishes its retreat before another attack.

A monster normally detects visible adventurers within 6 m and pursues within 14 m of home. Damage adds threat. Highest threat wins, followed by shortest distance and lowest ID. Allies within 7 m can assist. Chase and flight use 3 m/s. A monster flees at 15 HP or less or against an adventurer at least five levels higher. It returns home at 2 m/s, heals and clears threat when it loses its target.

## Projectiles and impact feedback

Arrows and spells launch at eye height (1.65 m). A projectile stops at the first ground, obstacle, map edge or living actor contact. An expired projectile in open air disappears. A surface impact stays at its contact point. An actor impact follows the actor's position and facing until the actor disappears.

| Projectile | Speed | Maximum flight | Impact |
| --- | ---: | ---: | --- |
| Bow or longbow | Up to 20 m/s | 0.7 s | Arrow remains for 30 s, then fades over 1 s |
| Bolt | 8 m/s | 1.5 s | Electric sparks and a mark fading over 5 s |
| Fire Bolt | 8 m/s | 1.5 s | Embers and a mark fading over 5 s |

Gravity accelerates arrows downward at 9.81 m/s². Hold to draw and aim with the camera. The basic bow reaches full draw in 10 ticks and the longbow in 15. Draw fraction scales speed and damage. A release below 10% cancels. At full draw, holding consumes 5 stamina per second. Sway increases during the hold and doubles while moving. Exhaustion ends the draw without firing. Spells travel straight. The crystal book occupies both hands. Equip a melee weapon before striking or guarding. A wand can channel magic in the left hand while the right holds a weapon. A wand adds 25% to Bolt and Fire Bolt damage.

The arrow shaft shows the launch direction. A temporary bow guide appears in the training yard. Accepted attacks show a brief animation at the center, including misses. Damage appears above each target and critical hits use gold text.

## Abilities and resources

| Ability | Input | Cost | Effect |
| --- | --- | --- | --- |
| Basic bow | Hold and release | 18 stamina | 15 Piercing at full draw |
| Longbow | Hold and release | 24 stamina | 20 Piercing at full draw |
| Bolt | Upward stroke | 25 mana | 30 Electric |
| Fire Bolt | Mage, triangle | 35 mana | 45 Fire |
| Mend | Left-to-right V | 20 mana | Restore up to 30 HP to the caster |
| Greater Mend | Cleric, heart | 35 mana | Restore up to 60 HP to an aimed party member or the caster |

Spell gestures require standing still and expire after 3 seconds. Stowing or drawing a weapon takes 1 second. Replacing one takes 2 seconds. Healing works in safe areas. Damaging attacks require an unprotected source and target. The training yard permits practice hits. Friendly fire applies to melee and projectiles, including party members.

Adventurers start with 100 HP, stamina and mana. Monsters start with 60 HP. Each point above 1 grants 5 HP for Vitality, 5 stamina for Strength or 5 mana for Intelligence. Warriors gain 20 HP and Mages gain 20 mana. Spell cooldown starts at 0.6 seconds and decreases by 0.012 seconds per Dexterity point above 1 to a minimum of 0.3 seconds. Fractional ticks carry forward.

Mana recovery is 10 per second plus 1 per Intelligence point above 1. It resumes when the spell cooldown ends. Wounded adventurers recover 1 HP every 10 seconds.

## Damage and rewards

Weapon scaling uses attribute points above 1. Both bows add 0.2 per Strength point and 0.9 per Dexterity point. Intelligence adds 1 damage per point above 1 to offensive spells. Mages multiply spell damage by 1.2. Clerics multiply healing by 1.3.

A spell hitting the rear half of a target multiplies damage by 1.5 before defense. The incoming direction at contact determines the rear hit.

Physical defense is 0.5 per Vitality point above 1, plus 2 for a Warrior. Magical defense is 0.5 per Intelligence point above 1. Subtract defense, apply armor and damage resistance, then round down. Torso armor reduces Slash by 40%, Piercing by 25% and Blunt by 10%. Damage can reach zero.

Each distinct part takes its own resolved damage once. The actor takes the highest of those amounts once. Part HP is independent of actor HP. The [adventurer](resources/skeletons/adventurer.json) and [cockroach](resources/skeletons/cockroach.json) files specify maximum HP as a percentage of maximum actor HP, rounded up, and the response for each part.

At zero HP, `stop` prevents movement and attacks. `block_attacks` and either disabled arm prevent weapon attacks. One or more legs with `halve_speed` halve walking and evasion speed once. A removed leg loses its hitbox until revival. Healing spells restore actor HP and one attached part, prioritizing disabled parts and then the lowest remaining HP percentage. Revival restores every part.

Practice targets report damage without losing HP or awarding XP. Defeated adventurers revive after 5 seconds and monsters after 10 seconds. The last hit awards XP and gold. Living party members in the instance within 20 m share the reward, with the remainder going to the killer.

## Implementation

- [Combat and projectiles](server/src/world/combat.rs)
- [Body geometry](server/src/world/shape.rs) and [combat stance](server/src/world/control.rs)
- [Monster behavior](server/src/world/monsters.rs)
- [Damage](server/src/world/damage.rs) and [attributes](server/src/world/rpg.rs)
- [Client animation](client/src/actor.ts) and [impact rendering](client/src/rendering.ts)
- [Snapshot fields](Protocol.md)
