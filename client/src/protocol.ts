export const VERSION = 4;
export type Role = 'player' | 'observer' | 'superuser';
export type Position = [number, number, number];
export type Choice = 'information' | 'another' | 'again' | 'exit';
export interface Dialogue {
    partner_id: number;
    question: string | null;
    reply: string | null;
    options: [Choice, Choice];
}
export interface EntityState {
    id: number;
    level: number;
    stats: { strength: number; agility: number; intelligence: number; luck: number; resistance: number };
    alias: string;
    type: 'adventurer' | 'guard' | 'patrol';
    position: Position;
    yaw: number;
    zone: string;
    safe_zone: boolean;
    hp: number;
    max_hp: number;
    respawn_ticks: number;
    last_hit_tick: number | null;
    adventurer?: {
        stamina: number;
        mana: number;
        cooldown_ticks: number;
        drawing: boolean;
        dialogue: Dialogue | null;
        can_talk: boolean;
        last_action: {
            tick: number;
            action: string;
            result: string;
            target_id: number | null;
            amount: number;
        } | null;
    };
    mob?: { state: string; target_id: number | null };
}
export interface DebugState {
    routes: [number, number][][];
    tick_ms: number;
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
    debug?: DebugState;
}
export type ServerMessage = Snapshot
    | { type: 'welcome'; version: number; role: Role; tick_hz: number }
    | { type: 'joined'; instance_id: string; npc_id: number | null }
    | { type: 'command_result'; result: unknown }
    | { type: 'error'; code: string; message: string };
export type CombatInput =
    | { type: 'talk'; yaw: number }
    | { type: 'attack'; kind: 'melee' | 'ranged'; yaw: number }
    | { type: 'gesture_start' }
    | { type: 'gesture_finish'; yaw: number; points: [number, number][] };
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
    areas: (Rect & { kind: 'safe' | 'spawn' | 'pasture' })[];
    obstacles: (Rect & { kind?: 'cottage' | 'fence' })[];
}
