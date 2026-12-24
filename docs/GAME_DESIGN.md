# Game design

## Confirmed vision

Heavens is a first-person medieval fantasy MMORPG combining Ragnarok Online's equipment farming and repeatable progression with fast action combat, free aiming, gesture magic and intelligent monsters. Knowledge, preparation, execution and mechanical skill matter; levels represent potential power rather than strict barriers, so a prepared lower-level character can defeat a stronger monster.

The core loop is to prepare in the village, enter the dungeon, explore and select encounters, fight, collect materials and physical loot, improve abilities or craft equipment, and return. It should remain enjoyable without defeating a boss or resetting an instance.

The persistent shared world has connected zones, a village hub and a dungeon with progressively harder areas and a boss. Monsters respawn; multiple players explore and fight together. The dungeon is not a disposable run.

## Movement and characters

The provisional Milestone 2 map connects the Village, Meadow and Dungeon Entrance on foot. From spawn, head north through the meadow and between the two stone pillars. Turn around or walk backwards to return. The HUD shows the current area. Only the blue plaza within the Village allows third-person view. The entrance is a placeholder for later dungeon content.

First-person movement uses WASD and mouse look; aiming is free, with no mandatory target lock. Fast action combat rewards positioning, timing, aim and execution. Physical attacks consume stamina, magical attacks consume mana, and some spells consume items.

Every character starts as a level 1 Novice with basic actions associated with advanced classes. Characters later specialize; Paladin, Archer and Mage are examples, not finalized class trees. Statistics combine automatic progression and manually allocated attributes. Class trees, skills, attributes, experience and specialization mechanics are unresolved.

## Gestures and monsters

Some abilities require holding a designated key and drawing a figure with the mouse. Complex figures can offer greater potential power and difficulty without making simpler styles irrelevant. By default archers can move while drawing; movement resets drawing for other classes unless the skill permits it. Failure is spell-specific and may cause no effect, reduced damage, instability or caster-damaging backfire. Recognition, tolerances, spells, costs and balance remain open.

Monsters assess threat and decide whether to engage, avoid, flee, cooperate, ambush or seek reinforcements; a weak monster may avoid a powerful player. Encounters reward knowledge and tactics. Respawning is intended.

## Provisional combat and encounters

The Milestone 3–5 test encounter gives each player 100 health, stamina and mana. The server resolves attacks against the closest living monster in the horizontal aim corridor with clear sight. Melee reaches 2.5 m with 1.1 m lateral tolerance. Ranged and Bolt use 0.5 m lateral tolerance. Pitch remains visual. The safe plaza prevents hostile actions and monster targeting. Players can overlap and cannot damage one another.

| Action | Cost | Effect |
| --- | --- | --- |
| F or locked left click | 12 stamina | 24 melee damage |
| R | 18 stamina | 15 damage within 14 m |
| Hold G and draw up | 25 mana | Bolt deals 30 damage within 12 m |
| Hold G and draw a V | 20 mana | Mend restores up to 30 health to the caster |

Release G to cast within three seconds. Movement cancels the draw. Unrecognized strokes cost nothing. Accepted actions, including misses, share a six-tick cooldown. Starting on the ready tick, players recover two stamina and one mana per tick up to 100.

Monsters have 60 health. They acquire visible players within 6 m, favoring accumulated damage over proximity. Nearby allies within 7 m can join if they see both the ally and its target. Pursuit is limited to 14 m from the start of the encounter. Monsters strike for 9 damage within 1.6 m every 12 ticks. At 15 health or less they flee. When they lose their target they return to their starting point and recover. Defeated monsters respawn after ten seconds. Defeated players return to the plaza after five seconds with full resources. These are local test values. Progression and death penalties remain open.

### Directly assigned levels

Players and monsters start at level 1 by default. A monster also flees when its selected target is at least five levels higher, even at full health. This provisional threshold uses the level difference. A level 6 player scares a level 1 guard, while a level 2 guard still pursues the same player at full health. Levels survive respawn. The current implementation uses fixed levels for threat assessment. Damage, resources, experience and advancement remain independent of this test rule.

## Equipment and death

Loot is physical and available to any player. Equipment comes primarily from crafting monster materials; players can learn professions. Equipment loses durability through combat and use. Crafting, trading, repair and economy details are unresolved. Death loses skill experience; the amounts and recovery rules are unresolved, and additional penalties require approval. PvP is limited to dedicated zones; MVP inclusion is unresolved.

## Proposed MVP

A small village, persistent dungeon and boss, Novice gameplay, melee/ranged/magic combat, gestures, intelligent monsters, physical loot, basic crafting, provisional improvement and at least two players sharing the world. This is future scope, not a Milestone 1 implementation requirement.
