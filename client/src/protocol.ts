export const VERSION = 1;
export const INSTANCE_ID = 'instance_001';
export type Role = 'player' | 'observer';
export type Position = [number, number, number];
export interface EntityState {
    id: number;
    level: number;
    type: 'player' | 'mob';
    position: Position;
    yaw: number;
    zone: string;
    safe_zone: boolean;
    hp: number;
    max_hp: number;
    respawn_ticks: number;
    last_hit_tick: number | null;
    player?: {
        stamina: number;
        mana: number;
        cooldown_ticks: number;
        drawing: boolean;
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
    mob_state: string;
    patrol_target: number;
    tick_ms: number;
}
export interface Snapshot {
    type: 'snapshot';
    tick: number;
    instance_id: string;
    map_id: string;
    map_revision: number;
    entities: EntityState[];
    debug?: DebugState;
}
export type ServerMessage = Snapshot
    | { type: 'welcome'; version: number; role: Role; tick_hz: number }
    | { type: 'joined'; instance_id: string; player_id: number | null }
    | { type: 'error'; code: string; message: string };
export type CombatInput =
    | { type: 'attack'; kind: 'melee' | 'ranged'; yaw: number }
    | { type: 'gesture_start' }
    | { type: 'gesture_finish'; yaw: number; points: [number, number][] };
export type ClientMessage =
    | (CombatInput & { sequence: number })
    | { type: 'hello'; version: number; role: Role; token?: string }
    | { type: 'join_instance'; instance_id: string }
    | { type: 'move_input'; sequence: number; forward: number; strafe: number; yaw: number };
export interface Rect { min: [number, number]; max: [number, number] }
export interface MapDefinition {
    id: string;
    revision: number;
    bounds: Rect;
    zones: (Rect & { name: string; color: Position })[];
    safe_zone: Rect;
    obstacles: Rect[];
    spawn: [number, number];
    patrol: [number, number][];
    guards: [number, number][];
}
