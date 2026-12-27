# Combat rules and tuning

The Heavens server simulates combat at 10 ticks per second. One tick is 100 ms. Distances are in metres. Scripts and players use the same commands, and each instance's clock controls attack timing and impact lifetimes.

## Bodies and movement

Living actors use the same body dimensions for movement, melee, projectiles and lunges. The server approximates the visible body with a vertical cylinder or an elongated capsule footprint. Weapons, antennae, thin legs and cosmetic animation lie outside the body. Defeated actors become passable. Practice targets stay fixed.

| Actor | Width | Length | Height |
| --- | ---: | ---: | ---: |
| Adventurer | 0.58 | 0.58 | 1.77 |
| Slime (guard or patrol) | 0.70 | 0.70 | 0.50 |
| Cockroach | 0.42 | 0.76 | 0.32 |
| Dummy | 0.64 | 0.64 | 1.95 |
| Bullseye | 0.64 | 0.64 | 2.07 |

A full movement input gives 4.5 m/s. Diagonal input has the same maximum speed. A stronger actor can walk into a weaker actor and push it. The weakest Strength advantage in the contact group determines how far it moves. A blocked or immobilized actor stops the group.

## Control zones

Every living melee combatant projects a forward 180° semicircle on the ground, centered on its body. The radius is **melee reach + 0.50 m**. The zone turns with the actor. A bow occupies both hands. A wand adds no reach of its own. An available fist or melee weapon still gives a zone. Equipment changes suspend the zone.

| Attack | Reach | Zone radius | Base damage | Strength scale | Dexterity scale |
| --- | ---: | ---: | ---: | ---: | ---: |
| Fists | 0.58 | 1.08 | 8 Blunt | 0.5 | 0 |
| Dagger | 0.945 | 1.445 | 24 Slash | 0.8 | 0.3 |
| Sword | 1.17 | 1.67 | 30 Slash | 1.2 | 0.3 |
| Mace | 1.05 | 1.55 | 22 Blunt | 1.1 | 0 |
| Monster lunge | 0.50 | 1.00 | 9 Blunt | 0 | 0 |

An enemy moves at **50% speed** while its body overlaps a zone. Only the part of the movement inside the zone costs twice as much time. This applies to retreat, pursuit and flight. Overlapping zones apply the penalty once. Forced movement uses its own distance.

Hostile monsters and adventurers oppose each other immediately. Two adventurers outside the same party become opponents for **10 seconds** after either damages the other. Further damage refreshes the timer. Party members, peaceful guards and practice targets do not slow each other. Safe areas and walls block control effects.

The player sees a ground arc for hostile zones and a Slowed indicator during overlap. The debug overlay shows the filled semicircles.

## Melee

An accepted attack spends stamina and starts the cooldown. The server checks contact after **100 ms** of movement using the original facing. A miss still consumes the cost and cooldown. Reach runs from the attacker's center to the nearest point of the target's body. A wall blocks contact.

Fists, the mace and the dagger hit a single target nearest the center of the view. A dagger turns its horizontal swing toward that target. The sword sweeps from the weapon side across the front. Its attack area is 2.34 m wide and 1.17 m deep, clipped to the 1.17 m reach. Each intersecting target takes one hit.

The first enemy on the weapon side sets the swing height at half its body height. A slime sets the blade at 25 cm and a cockroach at 16 cm. The blade stays horizontal. A low enemy can escape a swing aimed at a taller enemy. Heavy Strike uses the equipped weapon's targeting and multiplies damage by 1.75.

## Knockback

A damaging physical hit pushes a surviving target **10 cm per point of effective Strength**. Melee pushes outward from the attacker. Arrows push along their horizontal travel direction at impact. A wall, another actor or a movement boundary stops displacement. Magic, zero damage and practice hits cause no push. An immobilized actor stays fixed.

| Attack | Effective Strength | Example displacement |
| --- | --- | ---: |
| Melee | Attacker's Strength | 10 cm at Strength 1 |
| Heavy Strike | Attacker's Strength + 4 | 50 cm at Strength 1 |
| Bow | 5 × draw fraction | 50 cm at full draw |
| Longbow | 10 × draw fraction | 1 m at full draw |
| Monster | Monster Strength minus target Strength, minimum 0 | 20 cm at a difference of 2 |

Double Shot pushes once. A pushed monster delays ordinary pursuit for 300 ms. A strike during an attack moves the monster from its current position. It completes the remaining attack motion from there. Player hits resolve before monster lunges on the same tick.

## Monster attack cycle

Slimes and cockroaches attack without a warning. A monster locks its direction at the start. The lunge sweeps its entire body forward up to 50 cm and stops at first solid contact. It hits the first eligible opponent touched once. Equal or higher target Strength prevents the push. A sidestep or knockback can make the lunge miss.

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
| Bow or longbow | 20 m/s | 0.7 s at full draw | Arrow remains for 30 s, then fades over 1 s |
| Bolt | 8 m/s | 1.5 s | Electric sparks and a mark fading over 5 s |
| Fire Bolt | 8 m/s | 1.5 s | Embers and a mark fading over 5 s |

Gravity accelerates arrows downward at 9.81 m/s². Draw strength scales damage, flight time and push. A straight stroke steers the arrow relative to the center of the view. Double Shot uses the outward stroke and doubles the final damage of a single impact. Spells travel straight. A book or wand channels magic. A wand adds 25% to Bolt and Fire Bolt damage.

The center of the view is the aim point. A temporary guide appears during a draw. Accepted attacks show a brief animation at the center, including misses. Damage appears above each target and critical hits use gold text.

## Abilities and resources

| Ability | Input | Cost | Effect |
| --- | --- | --- | --- |
| Melee | F, locked left click or melee tap | 12 stamina | Equipped melee attack |
| Ranged | Bow draw | 18 stamina | Bow 15 or longbow 20 Piercing. Strength scale 0.2, Dexterity scale 0.9 |
| Heavy Strike | Warrior, down | 24 stamina | 1.75× melee damage |
| Double Shot | Archer, right then left | 30 stamina | Twice the resolved arrow damage |
| Bolt | Upward stroke | 25 mana | 30 Electric |
| Fire Bolt | Mage, triangle | 35 mana | 45 Fire |
| Mend | Left-to-right V | 20 mana | Restore up to 30 HP to the caster |
| Greater Mend | Cleric, heart | 35 mana | Restore up to 60 HP to an aimed party member or the caster |

Spell gestures require standing still. Draws expire after 3 seconds. Equipment changes take 4 seconds. Healing works in safe areas. Damaging attacks require an unprotected source and target. The training yard permits practice hits. Friendly fire applies to melee and projectiles, including party members.

Adventurers start with 100 HP, stamina and mana. Monsters start with 60 HP. Each point above 1 grants 5 HP for Vitality, 5 stamina for Strength or 5 mana for Intelligence. Warriors gain 20 HP and Mages gain 20 mana. All abilities share a cooldown. Physical attacks use Agility and spells use Dexterity. The base is 0.6 seconds, reduced by 0.012 seconds per point above 1 to a minimum of 0.3 seconds. Fractional ticks carry forward.

Recovery starts at the ready tick. Base recovery is 20 stamina and 10 mana per second. Agility adds 0.5 stamina and Intelligence adds 1 mana per point above 1. Archers recover 5 extra stamina per second. Wounded adventurers recover 1 HP every 10 seconds.

## Damage and rewards

Weapon scaling uses attribute points above 1. Intelligence adds 1 damage per point above 1 to offensive spells. Mages multiply spell damage by 1.2. Clerics multiply healing by 1.3.

A hit from the rear half of a target guarantees a critical hit. Melee uses the attacker's relative position. Projectiles and lunges use the incoming direction at contact. Other hits use Luck as a percentage, limited to 1–100% for adventurers. A critical hit multiplies damage by 1.5 before defense.

Physical defense is 0.5 per Vitality point above 1, plus 2 for a Warrior and 2 for armor. Magical defense is 0.5 per Intelligence point above 1. Subtract defense, apply the target's resistance percentage and round down. Damage can reach zero.

Practice targets report damage without losing HP or awarding XP. Defeated adventurers revive after 5 seconds and monsters after 10 seconds. The last hit awards XP and gold. Living party members in the instance within 20 m share the reward, with the remainder going to the killer.

## Implementation

- [Combat and projectiles](server/src/world/combat.rs)
- [Body geometry](server/src/world/shape.rs) and [control zones](server/src/world/control.rs)
- [Monster behavior](server/src/world/monsters.rs)
- [Damage](server/src/world/damage.rs) and [attributes](server/src/world/rpg.rs)
- [Client animation](client/src/actor.ts) and [impact rendering](client/src/rendering.ts)
- [Snapshot fields](Protocol.md)
