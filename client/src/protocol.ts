export const VERSION = 1;
export const INSTANCE_ID = 'instance_001';
export type Role = 'player' | 'observer';
export type Position = [number, number, number];
export interface EntityState {
    id: number;
    type: 'player' | 'mob';
    position: Position;
    yaw: number;
    safe_zone: boolean;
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
export type ClientMessage =
    | { type: 'hello'; version: number; role: Role; token?: string }
    | { type: 'join_instance'; instance_id: string }
    | { type: 'move_input'; sequence: number; forward: number; strafe: number; yaw: number };
export interface Rect { min: [number, number]; max: [number, number] }
export interface MapDefinition {
    id: string;
    revision: number;
    bounds: Rect;
    safe_zone: Rect;
    obstacles: Rect[];
    spawn: [number, number];
    patrol: [number, number][];
}
