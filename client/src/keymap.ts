import type { Direction } from './protocol';

type Cut = Exclude<Direction, 'thrust' | 'punch'>;
const cuts = ['overhead', 'upper_left', 'upper_right', 'lower_left', 'lower_right'] as const;
export const gestures = ['tap', 'doubleTap', 'hold', ...cuts] as const;
type Gesture = typeof gestures[number];
type Strike = Cut | 'strike' | 'thrust' | 'none';
type Keymap = Record<Exclude<Gesture, 'hold'>, Strike> & { hold: 'guard' | 'prepare' | 'none' };

export const gestureLabels: Record<Gesture, string> = {
    tap: 'Tap', doubleTap: 'Double tap', hold: 'Stationary hold',
    overhead: '↑ Swipe up', upper_left: '← Swipe left', upper_right: '→ Swipe right',
    lower_left: '↙ Swipe down-left', lower_right: '↘ Swipe down-right',
};
export const actionLabels = {
    strike: 'Selected strike · Click', thrust: 'Thrust · R',
    guard: 'Guard · Q', prepare: 'Prepare · Hold click', none: 'Disabled',
    overhead: 'Overhead · Click + ↑', upper_left: 'Upper left · Click + ←',
    upper_right: 'Upper right · Click + →', lower_left: 'Lower left · Click + ↙',
    lower_right: 'Lower right · Click + ↘',
};

const defaults: Keymap = {
    tap: 'strike', doubleTap: 'thrust', hold: 'guard',
    overhead: 'overhead', upper_left: 'upper_left', upper_right: 'upper_right',
    lower_left: 'lower_left', lower_right: 'lower_right',
};
const storageKey = 'heavens.mobileMelee';
export const keymap = { ...defaults };

export function actionsFor(gesture: Gesture): readonly Keymap[Gesture][] {
    return gesture === 'hold' ? ['guard', 'prepare', 'none'] : ['strike', 'thrust', ...cuts, 'none'];
}

function assign(gesture: Gesture, value: unknown): boolean {
    const action = actionsFor(gesture).find(option => option === value);
    if (!action) return false;
    Object.assign(keymap, { [gesture]: action });
    return true;
}

try {
    const saved = JSON.parse(localStorage.getItem(storageKey) ?? 'null');
    for (const gesture of gestures) assign(gesture, saved?.[gesture]);
} catch { /* Defaults also work when browser storage is unavailable. */ }

export function bindGesture(gesture: Gesture, value: string): boolean {
    if (!assign(gesture, value)) return false;
    try {
        localStorage.setItem(storageKey, JSON.stringify(keymap));
        return true;
    } catch { return false; }
}

export function resetKeymap(): boolean {
    Object.assign(keymap, defaults);
    try {
        localStorage.removeItem(storageKey);
        return true;
    } catch { return false; }
}
