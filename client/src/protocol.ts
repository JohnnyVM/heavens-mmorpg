export const VERSION = 14;
export type Role = 'player' | 'observer' | 'superuser';
export type Position = [number, number, number];
export type Choice = 'information' | 'another' | 'again' | 'invite' | 'buy_sword' | 'buy_longbow' | 'buy_wand' | 'exit';
export interface Dialogue {
    partner_id: number;
    question: string | null;
    reply: string | null;
    options: Choice[];
    price: number | null;
}
export type Gear = 'dagger' | 'book' | 'bow' | 'longbow' | 'wand' | 'sword' | 'mace' | 'armor';
export type Class = 'novice' | 'warrior' | 'archer' | 'mage' | 'cleric';
export interface Equipment {
    left: Gear | null;
    right: Gear | null;
    armor: Gear | null;
}
export interface Character {
    class: Class;
    gold: number;
    xp: number;
    next_xp: number | null;
    points: number;
    inventory: Gear[];
    equipment: Equipment;
    change: { remaining: number; total: number; target: Equipment } | null;
    party: number[];
}
export interface BowDraw {
    strength: number;
    offset: number;
    pitch: number;
}
export interface Motion {
    distance: number;
    speed: number;
    draw: BowDraw | null;
    gear: number;
    left_hand: 'relaxed' | 'raised' | 'support' | 'occupied';
}
export interface PartState {
    name: string;
    hp: number;
    max_hp: number;
    on_zero: 'disable' | 'stop' | 'block_attacks' | 'halve_speed' | 'remove';
}
export type Direction = 'overhead' | 'upper_left' | 'upper_right' | 'lower_left' | 'lower_right' | 'thrust' | 'punch';
export interface EntityState {
    id: number;
    level: number;
    stats: { strength: number; agility: number; intelligence: number; vitality: number; dexterity: number };
    character?: Character;
    derived?: {
        max_hp: number;
        max_stamina: number;
        max_mana: number;
        physical_defense: number;
        magic_defense: number;
        stamina_per_second: number;
        mana_per_second: number;
        spell_cooldown: number;
    };
    resistances: Record<string, number>;
    alias: string;
    dialogue_role: 'guide' | 'smith' | null;
    type: 'adventurer' | 'guard' | 'patrol' | 'cockroach' | 'goblin' | 'dummy' | 'bullseye';
    position: Position;
    yaw: number;
    motion: Motion;
    movement_scale: number;
    can_attack: boolean;
    parts: PartState[];
    zone: string;
    safe_zone: boolean;
    hp: number;
    max_hp: number;
    respawn_ticks: number;
    last_hit_tick: number | null;
    body_height: number;
    in_combat: boolean;
    training: boolean;
    combat: {
        phase: 'ready' | 'preparing' | 'swing' | 'return' | 'guard' | 'draw' | 'evade';
        direction: Direction | null;
        started_tick: number;
        guard_since: number | null;
        riposte_until: number;
        exhausted_until: number;
        exhaustion_count: number;
    };
    attack: { tick: number; kind: string; yaw: number; height: number } | null;
    adventurer?: {
        stamina: number;
        mana: number;
        cooldown_ticks: number;
        spell_draw: { started_at_ms: number; duration_ms: number; cast_tick: number } | null;
        dialogue: Dialogue | null;
        can_talk: boolean;
        can_enter: boolean;
        invitation: number | null;
        last_action: {
            tick: number;
            action: string;
            result: string;
            target_id: number | null;
            amount: number;
            damage_type: string | null;
            critical: boolean;
        } | null;
    };
    mob?: {
        state: 'patrol' | 'guard' | 'chase' | 'investigate' | 'attack' | 'flee' | 'return' | 'defeated' | 'controlled';
        stamina?: number;
        target_id: number | null;
        interrupted_at: number | null;
    };
}

export function equipmentOf(actor: EntityState): Equipment | undefined {
    return actor.type === 'goblin' ? { left: null, right: 'mace', armor: null } : actor.character?.equipment;
}

export interface DebugState {
    physics?: PhysicsDebug;
    routes: [number, number][][];
    tick_ms: number;
}
export interface Hitbox {
    center: Position;
    half: Position;
    rotation: [number, number, number, number];
    label: string;
}
export interface PhysicsFrame {
    impact?: {
        shoulder: Position;
        elbow: Position;
        grip: Position;
        rotation: [number, number, number, number];
        fraction: number;
    };
    min_height: number;
    phase: string;
    progress: number;
    shoulder: Position;
    elbow: Position;
    grip: Position;
    blade: Hitbox;
}
export interface PhysicsDebug {
    walls: Hitbox[];
    outgoing: number[];
    contacts: {
        sweeps: number;
        candidates: number;
        evaluations: number;
        revisions: number;
        clashes: number;
    };
    actors: {
        id: number;
        body: Hitbox;
        solving: boolean;
        contact: string | null;
        fraction: number | null;
        solve_ms: number | null;
        frame: PhysicsFrame | null;
    }[];
}
export interface CombatEvent {
    id: number;
    tick: number;
    kind: 'melee' | 'ranged' | 'lunge' | Extract<CombatInput, { type: 'attack' }>['kind'];
    source_id: number;
    source_type: EntityState['type'];
    origin: Position;
    weapon: Gear | null;
    strength: number | null;
    projectile_id: number | null;
    position: Position;
    target_id: number | null;
    target_type: EntityState['type'] | null;
    defense: 'guard' | 'parry' | 'clash' | 'break' | null;
    direction: Position | null;
    parts: string[];
    armored: boolean;
    result: 'swing' | 'launched' | 'hit' | 'miss' | 'protected' | 'healed' | 'blocked';
    surface: 'ground' | 'obstacle' | 'edge' | 'expired' | 'entity' | null;
    amount: number;
    critical: boolean;
    from_behind: boolean;
    killed: boolean;
}
export interface Snapshot {
    type: 'snapshot';
    tick: number;
    instance_id: string;
    revision: number;
    paused: boolean;
    controlled_id: number | null;
    map_id: string;
    map_revision: number;
    entities: EntityState[];
    projectiles: {
        id: number; source_id: number; kind: string; origin: Position; position: Position; velocity: Position;
    }[];
    combat_events: CombatEvent[];
    hits: {
        event_id: number; tick: number; source_id: number; target_id: number; amount: number; critical: boolean; parts: string[];
    }[];
    projectile_impacts: {
        id: number; source_id: number; kind: string; position: Position; velocity: Position; attached: Position | null; contact: boolean;
        tick: number; target_id: number | null; result: string; amount: number; critical: boolean;
    }[];
    debug?: DebugState;
    physics?: PhysicsDebug;
}
export type ServerMessage = Snapshot
    | { type: 'welcome'; version: number; role: Role; tick_hz: number }
    | { type: 'joined'; instance_id: string; npc_id: number | null }
    | { type: 'command_result'; result: unknown }
    | { type: 'error'; code: string; message: string };
export type CombatInput =
    | { type: 'talk' | 'enter'; yaw: number }
    | { type: 'melee' | 'bow'; action: 'cancel' }
    | { type: 'melee'; action: 'prepare' | 'release'; direction: Direction; yaw: number; height: number }
    | { type: 'bow'; action: 'start' | 'aim' | 'release'; yaw: number; pitch: number }
    | { type: 'guard'; active: boolean }
    | { type: 'evade'; direction: 'left' | 'right' | 'back' }
    | { type: 'lunge'; yaw: number }
    | ({ type: 'attack'; yaw: number } & (
        | { kind: 'bolt' | 'fire_bolt'; data: { pitch: number; draw_started_at_ms: number; draw_ms: number } }
        | { kind: 'mend' | 'greater_mend'; data: { draw_started_at_ms: number; draw_ms: number } }
    ));
export type ClientMessage =
    | { type: 'command'; line: string }
    | { type: 'hello'; version: number; role: Role; token?: string }
    | { type: 'join_instance' };
export interface Rect { min: [number, number]; max: [number, number] }
export interface MapDefinition {
    id: string;
    revision: number;
    bounds: Rect;
    zones: (Rect & { name: string; color: Position })[];
    areas: (Rect & { kind: 'safe' | 'spawn' | 'pasture' | 'training' })[];
    passage?: Rect & { destination: string; arrival: [number, number]; angle: number; requires_interaction?: boolean };
    obstacles: (Rect & { height: number; kind?: 'cottage' | 'fence' | 'pump_house' | 'sewer_door' | 'smithy' | 'wall' | 'fountain' })[];
}
