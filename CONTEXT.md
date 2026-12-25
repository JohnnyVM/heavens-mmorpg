# Heavens

The server hosts worlds that players enter through portals.

## Language

**World**:
A collection of instances. A world with a portal has a designated entry instance for arriving users.

**Instance**:
A playable space consisting of a map, an independent clock and a list of elements. Two instances can share a map and have different elements and time.

**Instance definition**:
The saved description of an instance, including its map, player spawn and initial list of elements. The list may be empty.

**Instance clock**:
The simulation time of one instance, measured in ticks. It can run, stop or advance independently of other instances.

**Map**:
The spatial layout of an instance, including its terrain, zones and obstacles.

**Zone**:
An area of a map with attributes that affect the rules for elements inside it. Overlapping zones combine their attributes.

**Safe zone**:
A zone that protects NPCs from combat and excludes monsters.

**Spawn zone**:
A zone where arriving or respawning actors may overlap when there is no free position. Once separated, those actors block each other again.

**Element**:
An individual object or entity in an instance. An element can come from the initial list or be added during play.

**Collider**:
The space an element occupies for movement, which other solid elements cannot pass through. Living NPCs and monsters have solid colliders. Defeated actors are passable.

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
A slime monster found in the Village pasture.

**Pasture**:
A fenced zone that confines its Porings. NPCs can enter through the opening to fight them.

**Adventurer**:
An NPC with the movement, attacks and gestures available to a guest at login.

**Novice**:
The basic adventurer created for a new user at login.

**Login**:
The process of preparing a user's NPC and granting the user control. A returning user's saved NPC includes its location and items. Without persistence, every login starts with a new novice.

**User**:
A person who connects through a portal and can control an NPC.

**Superuser**:
A user with permission to take and release control of NPCs.

**Controller**:
The single source of gameplay commands for an entity at a given moment.

**Takeover**:
An explicit transfer of control that clears pending inputs and suspends autonomous behavior until control is released.

**Alias**:
A name for a loaded world, an instance within a world or an element within an instance. The name is unique within its scope.

**Portal**:
The website through which users enter a particular world.

**Initialization script**:
An ordered list of commands the server executes at startup.
