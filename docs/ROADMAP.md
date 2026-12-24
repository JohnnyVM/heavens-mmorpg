# Roadmap

The established `milestone-a.md` defines the current foundation. The following later sequencing is provisional, not approved game design; dependencies and scope may change. Persistence is a long-term constraint, not currently implemented.

## Milestone 1: Technical foundation and synchronized multiplayer world

- Objective: Shared authoritative movement and browser display.
- Dependencies: None.
- Scope: Runtime, input, networking, minimal world.
- Exclusions: Combat, progression and full content.
- Acceptance: Two browsers see authoritative movement, disconnect cleanup, required WASM display and checks pass.
- Status: Provisional Milestone 1 acceptance exercised locally; established Milestone A manual checks remain open. See project status.

## Milestone 2: World structure and exploration

- Objective: Connected world areas.
- Dependencies: Foundation.
- Scope: Zones and exploration.
- Exclusions: Full combat and progression.
- Acceptance: Players can explore connected areas.
- Status: Provisional acceptance verified locally in two Chrome clients. See project status.

## Milestone 3: Entities and basic physical combat

- Objective: Interactive entities and physical attacks.
- Dependencies: Foundation and world.
- Scope: Basic attacks and entities.
- Exclusions: Advanced AI and magic.
- Acceptance: Physical combat is playable and validated.
- Status: Provisional acceptance verified locally with melee and ranged attacks.

## Milestone 4: Gesture-based magic

- Objective: Draw and cast gestures.
- Dependencies: Foundation and combat.
- Scope: Gesture input and provisional spells.
- Exclusions: Final spell balance.
- Acceptance: Gestures cast tested abilities.
- Status: Provisional acceptance verified locally with Bolt and Mend.

## Milestone 5: Monster AI and coordinated encounters

- Objective: Tactical monster behavior.
- Dependencies: Entities and combat.
- Scope: Threat and group behavior.
- Exclusions: Final balance.
- Acceptance: Monsters make observable tactical decisions.
- Status: Provisional acceptance verified locally with threat selection, assistance, pursuit, retreat and recovery.

## Milestone 6: Loot, inventory and crafting

- Objective: Material and equipment loop.
- Dependencies: Entities and combat.
- Scope: Physical loot, inventory, basic crafting.
- Exclusions: Final economy.
- Acceptance: Players collect materials and craft.
- Status: Not started.

## Milestone 7: Character progression and specialization

- Objective: Provisional character improvement.
- Dependencies: Combat and owner decisions.
- Scope: Progression and specialization.
- Exclusions: Final balance without approval.
- Acceptance: Improvement loop is playable.
- Status: Not started.

## Milestone 8: First playable dungeon and boss

- Objective: Playable dungeon experience.
- Dependencies: World, combat, AI and loot.
- Scope: Village, dungeon and boss.
- Exclusions: Complete game content.
- Acceptance: Players can play the core loop together.
- Status: Not started.

## Milestone 9: Persistence, performance and multiplayer hardening

- Objective: Durable and robust shared world.
- Dependencies: Foundation and storage decisions.
- Scope: Persistence, load and security hardening.
- Exclusions: Production deployment promises.
- Acceptance: Recovery and multiplayer performance are tested.
- Status: Not started.
