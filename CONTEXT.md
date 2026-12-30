# Heavens

The Heavens server hosts worlds that players enter through portals.

## Language

**World**:
A collection of instances. A world with a portal has a designated entry instance for arriving users.

**Instance**:
A playable space consisting of a map, an independent clock and a list of elements. Two instances can share a map and have different elements and time.

**Instance definition**:
The saved description of an instance, including its map, player spawn and initial list of elements. The list may be empty.

**Instance clock**:
The simulation time of one instance, measured in ticks. It can run, stop or advance independently of other instances.

**Instance snapshot**:
A complete view of an instance at a particular tick and revision, including its entities and active projectiles. Revisions order snapshots within one instance, even when its clock is paused.

**Passage**:
A connection between instances that lets a user move their own NPC through a doorway. The sewer passage also returns defeated players to Village for revival.

**Crossing**:
An NPC's move through a passage into a free, safe position outside the destination doorway. The NPC keeps its identity and party membership, and stays in the source instance if the destination refuses entry.

**Map**:
The spatial layout of an instance, including its terrain, zones and obstacles.

**Zone**:
An area of a map with attributes that affect the rules for elements inside it. Overlapping zones combine their attributes.

**Safe zone**:
A zone where NPCs ignore all damage and monsters cannot enter. Damaging attacks cannot originate there, and an incoming projectile stops on contact with a protected NPC.

**Spawn zone**:
A zone for arriving or respawning actors. When it is full, the search extends to nearby free positions outside the zone.

**Element**:
An individual object or entity in an instance. An element can come from the initial list or be added during play.

**Collider**:
The space an element occupies for movement. Living actors have solid colliders that cannot overlap, including on arrival and revival. Defeated actors are passable.

**Skeleton**:
The connected parts of an actor that move together during an action. During an attack, the weapon's grip determines the wrist position and the arm bends to reach it.

**Pose**:
The position and orientation of every part of a skeleton at one instant.

**Skeleton part**:
A functional part of a skeleton with its own maximum HP and zero-HP response, both configurable per part. An adventurer's arm is one part with separate hitboxes for the upper arm, forearm and hand.

**Zero-HP response**:
The change that takes effect when a skeleton part loses its last HP. A disabled part stays attached and solid until healed, while a removed part loses its hitboxes until revival.

**Hitbox**:
The volume of a skeleton part or weapon surface used to determine contact. Each skeleton part has its own hitbox.

**Actor HP**:
The health of the actor as a whole, independent of the health of its skeleton parts. A stroke damages the actor once, even when it hits several parts.

**Part HP**:
The health of one skeleton part. A stroke applies its resolved damage once to each part it hits, and a part can reach zero HP while its actor remains alive.

**Part healing**:
A healing spell restores Actor HP and heals one attached part, prioritizing disabled parts and then the lowest remaining HP percentage. Revival restores every part.

**Broad phase**:
The initial check for actors and objects that could touch during a time interval. It uses bounds that cover their possible motion throughout the interval.

**Narrow phase**:
The precise check of the candidate hitboxes to determine which parts touch and when.

**Entity**:
An actor in an instance that can receive gameplay commands. Its abilities depend on its type, and its controller can be a user, a script or autonomous behavior.

**NPC**:
An entity with the abilities of an adventurer.

**Conversation**:
An exclusive interaction between two NPCs, whether controlled by users or scripts. Each NPC can participate in only one conversation at a time. The conversation lasts until the initiator exits or the participants lose proximity, sight, life or their current controller.

**Dialogue**:
The choices and scripted replies presented to the NPC that starts a conversation. The other NPC can continue playing without accepting an invitation. Choosing Get information starts a spoken exchange.

**Monster**:
An entity that guards a location or patrols a route when acting autonomously.

**Poring**:
A slime monster found in the Village pasture. It has a single body hitbox and no skeleton.

**Cockroach**:
A monster whose skeleton consists of a body and six legs, each with its own hitbox.

**Pasture**:
A fenced zone that confines its Porings. NPCs can enter through the opening to fight them.

**Training yard**:
A Village practice area east of the safe plaza with two dummies and a shooting lane marked at 5, 10 and 14 metres.

**Practice target**:
A stationary dummy or bullseye that reports damage and critical hits without losing health or awarding XP.

**Adventurer**:
An NPC with a class, a character level and the ability to fight and cast spells.

**Class**:
An adventurer's role, which helps determine their derived stats.

**Advanced class**:
A specialization a Novice can choose from level 5 and keep for the rest of the session. Warrior, Archer, Mage and Cleric retain basic abilities and spent attribute points.

**Adventurer ability**:
An action an adventurer can perform in combat. Melee, Ranged, Bolt, Mend, Heavy Strike, Double Shot, Fire Bolt and Greater Mend are the eight adventurer abilities.

**Attack**:
A combat action of a particular kind, including healing. Bow shots, Bolt and Fire Bolt launch projectiles that deliver their attacks on impact.

**Attack outcome**:
The result of a damaging attack that misses, hits a target or meets safe-zone protection. A hit retains its damage type and critical status even when defense or resistance absorbs all damage.

**Protected contact**:
Contact with a target that cannot take damage because it is in a safe zone or the attack originated in one. Practice targets are exempt, and a projectile stops on protected contact.

**Projectile**:
An independent object that travels until it strikes a surface or a living actor's collider, or reaches its flight limit. Arrows launch at 20 metres per second and magical projectiles at 8 metres per second, both from eye height along the chosen aim. Gravity pulls arrows down while magical projectiles travel straight.

**Projectile origin**:
The launch point in the planned skeleton-based combat rules. An arrow leaves the bow from its position at release and a magical projectile starts at the equipped crystal.

**Friendly fire**:
Damage dealt when a melee attack or projectile hits a friendly NPC, including a party member.

**Advanced skill**:
An ability unlocked on choosing an advanced class and activated by dragging with the right mouse button held. Warriors use Heavy Strike, Archers use Double Shot, Mages use Fire Bolt and Clerics use Greater Mend.

**Bow draw**:
A line drawn with the right mouse button held that sets the shot's horizontal direction relative to the adventurer's facing. Its length determines the pull on the bowstring, the arrow's damage and its flight limit, up to 0.7 seconds at full draw. A bow shot requires a valid draw at release, even when the draw starts and ends in one tick.

**Spell gesture**:
An image drawn while stationary with the right mouse button held that determines which spell the adventurer attempts to cast. Each spell draw has a start time and a duration from press to release.

**Heavy Strike**:
A Warrior's stronger melee attack with an equipped weapon, triggered by a downward stroke.

**Double Shot**:
An Archer's attack that fires straight ahead with a bow and doubles the final damage of a single impact. The gesture is a line drawn from left to right and then back from right to left, with the outward stroke setting the strength.

**Fire Bolt**:
A Mage's attack that channels fire damage through a crystal, triggered by drawing a triangle.

**Greater Mend**:
A Cleric's spell that heals an aimed party member or the caster when no party member is targeted. The gesture is a heart.

**Novice**:
The starting class that lets players try basic melee, ranged and magical play. A Novice starts with a dagger in one hand, a crystal-bearing book in the other and a basic bow in inventory.

**Character level**:
An adventurer's single measure of progression across classes, from level 1 to 10.

**Experience (XP)**:
Progress toward the next character level. A monster's defeat awards XP to the adventurer who landed the last hit, or to that adventurer's party if they belong to one.

**Party**:
A group of two to four adventurers who share XP from kills by any member. Living members within 20 metres of the defeated monster split the XP equally, with any remainder going to the adventurer who landed the last hit.

**Party invitation**:
An offer from a player to an ungrouped player to form or join a party. The recipient must accept during the conversation.

**Inventory**:
The items an adventurer carries.

**Equipment**:
The items an adventurer has equipped for use.

**Hand slot**:
One of an adventurer's two places for holding equipment. A dagger occupies one hand and a bow occupies both.

**Crystal**:
A gem that lets an adventurer channel magic when equipped. The small crystal in the Novice's book channels Bolt and Mend while the book is held.

**Book**:
An item containing a crystal and examples of spell gestures. The Novice's book illustrates Bolt and Mend without limiting which spells the adventurer can cast.

**Equipment change**:
An action that allows movement and aiming while blocking attacks and spells. Stowing and drawing gear each take two seconds of hand motion, paused while an obstacle blocks the gear.

**Attribute point**:
A point an adventurer can save or spend to raise one attribute by one. Each level gained grants three points.

**Attribute**:
One of six primary character values that a player can raise by spending attribute points. The attributes are Strength, Agility, Vitality, Intelligence, Dexterity and Luck.

**Derived stat**:
A character value determined by class and attributes.
_Avoid_: Substat

**Health recovery**:
An adventurer's natural recovery of one HP every ten seconds while alive and below maximum health. The timer starts when HP first drops below maximum and continues through combat and further hits.

**Damage type**:
The kind of harm an attack inflicts. Physical types are Piercing, Slash and Blunt. Magical types are Fire, Ice, Electric, Poison and Holy.

**Defense**:
A fixed reduction in incoming physical or magical damage. Sufficient defense can absorb the entire hit.

**Resistance**:
The percentage of damage a target resists for a particular damage type after defense.

**Holy**:
The magical damage type that includes light damage.
_Avoid_: Light as a separate damage type

**Weapon scaling**:
The bonus to a weapon's base damage from the wielder's attributes. Each weapon has its own multipliers.

**Critical hit**:
A hit that multiplies damage by 1.5 before defense. A hit from behind guarantees a critical hit. Other hits use the attacker's Luck. See the [combat rules](combat.md).

**Login**:
The process of preparing a user's NPC and granting the user control. A returning user's saved NPC includes its location and items. Without persistence, every login starts with a new novice.

**User**:
A person who connects through a portal and can control an NPC.

**Superuser**:
A user with permission to take and release control of NPCs.

**Controller**:
The single source of gameplay commands for an entity at a given moment.

**Actor order**:
A gameplay command accepted for a particular actor and awaiting execution on its instance clock. A later order can replace an incompatible order for the same actor before the next tick.

**Takeover**:
An explicit transfer of control that clears pending inputs and suspends autonomous behavior until control is released.

**Alias**:
A name for a loaded world, an instance within a world or an element within an instance. The name is unique within its scope.

**Portal**:
The website through which users enter a particular world.

**Initialization script**:
An ordered list of commands the server executes at startup.
