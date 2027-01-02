import type { CombatEvent, PhysicsFrame, Snapshot } from './protocol';

export interface ActorFeedback {
    armMs: number;
    recoil: number;
    fatigue: number;
    impacts: CombatEvent[];
    dying: boolean;
    reducedMotion: boolean;
}

type Damage = Snapshot['hits'][number];
export interface CombatFrame {
    actors: Map<number, ActorFeedback>;
    events: CombatEvent[];
    labels: { hit: Damage; age: number }[];
    fatigue: number;
    defeated: boolean;
}

interface Arm {
    pose: PhysicsFrame;
    start: number;
    contact?: number;
    hold: number;
    shown: boolean;
}

function weight(weapon: CombatEvent['weapon']) {
    switch (weapon) {
        case 'mace': return { hold: 85, recoil: 1 };
        case 'sword': return { hold: 50, recoil: .72 };
        case 'dagger': return { hold: 25, recoil: .43 };
        default: return { hold: 18, recoil: .32 };
    }
}

// The display clock is local to one join. Only the server can create contacts.
export class CombatPresentation {
    private readonly tickMs: number;
    private readonly arms = new Map<number, Arm>();
    private readonly impulses = new Map<number, { start: number; strength: number }>();
    private readonly pending = new Map<number, { event: CombatEvent; due: number; expires: number }>();
    private readonly seen = new Map<number, number>();
    private readonly labels = new Map<number, Damage>();
    private tick = -1;
    private controlled: number | null = null;
    private defeated = false;
    private tired = false;
    private effort = 0;
    private fatigue = 0;
    private sampled = 0;
    private entities: Snapshot['entities'] = [];

    constructor(tickHz: number) {
        this.tickMs = 1000 / tickHz;
    }

    accept(snapshot: Snapshot, received: number): void {
        const { tick, controlled_id: player } = snapshot;
        const baseline = this.tick < 0 || this.controlled !== player;
        if (baseline) {
            this.controlled = player;
            this.pending.clear();
            this.impulses.clear();
            this.labels.clear();
            this.tired = false;
            this.fatigue = 0;
        }
        const actor = snapshot.entities.find(entity => entity.id === player);
        this.defeated = actor?.hp === 0;
        if (actor?.hp && actor.adventurer && actor.derived && !snapshot.paused) {
            const ratio = actor.adventurer.stamina / actor.derived.max_stamina;
            this.tired = ratio < (this.tired ? .45 : .32);
            this.effort = actor.combat.exhausted_until > tick ? 1 :
                this.tired ? Math.max(.12, 1 - ratio / .45) : 0;
        } else {
            this.tired = false;
            this.effort = this.fatigue = 0;
        }

        const poses = (snapshot.physics ?? snapshot.debug?.physics)?.actors ?? [];
        const stance = new Map(this.entities.map(entity => [entity.id, entity.in_combat]));
        this.entities = snapshot.entities;
        const changed = new Set(this.entities.filter(entity => stance.get(entity.id) !== entity.in_combat)
            .map(entity => entity.id));
        const live = new Set<number>();
        for (const { id, frame } of poses) {
            if (!frame) continue;
            live.add(id);
            const previous = this.arms.get(id);
            const same = previous?.pose.blade.label === frame.blade.label;
            if (tick === this.tick && same && !changed.has(id)) continue;
            const continuous = same && tick === this.tick + 1;
            const contact = continuous && frame.impact ? frame.impact.fraction * this.tickMs : undefined;
            const settling = continuous && !changed.has(id) && previous?.pose.phase === 'Ready'
                && frame.phase === 'Ready' && !frame.impact;
            this.arms.set(id, {
                pose: frame, start: settling ? previous.start : received, contact, hold: 0, shown: false,
            });
            if (!continuous || frame.phase === 'Preparing' || frame.phase === 'Swing') this.impulses.delete(id);
        }
        for (const id of this.arms.keys()) if (!live.has(id)) this.arms.delete(id);

        // A newer pose supersedes an unrendered interval. Deliver the result once
        // without applying the old weapon's hold to the new pose.
        if (tick !== this.tick) {
            for (const cue of this.pending.values()) cue.due = Math.min(cue.due, received);
        }
        for (const [id, at] of this.seen) if (tick - at >= 10) this.seen.delete(id);
        for (const event of snapshot.combat_events) {
            if (this.seen.has(event.id)) continue;
            this.seen.set(event.id, event.tick);
            if (baseline || (snapshot.paused && tick !== event.tick)) continue;
            const arm = event.tick === tick && event.kind === 'melee' && event.result !== 'swing'
                && event.defense !== 'break' ? this.arms.get(event.source_id) : undefined;
            const due = arm?.contact !== undefined ? arm.start + arm.contact : received;
            const expires = received + (3 - (tick - event.tick)) * this.tickMs;
            this.pending.set(event.id, { event, due, expires });
            if (arm?.contact !== undefined) {
                arm.hold = Math.min(weight(event.weapon).hold, (this.tickMs - arm.contact) * .65);
                if (event.defense === 'clash' && event.target_id !== null) {
                    const other = this.arms.get(event.target_id);
                    if (other?.contact !== undefined) other.hold = arm.hold;
                }
            }
        }
        for (const hit of snapshot.hits) {
            if (hit.tick > this.tick && !baseline && (!snapshot.paused || hit.tick === tick)) {
                this.labels.set(hit.event_id, hit);
            }
        }
        this.tick = tick;
    }

    sample(now: number, reducedMotion: boolean): CombatFrame {
        const elapsed = Math.min(100, now - this.sampled);
        this.sampled = now;
        this.fatigue += (this.effort - this.fatigue) * (1 - Math.exp(-elapsed / 280));
        const frame: CombatFrame = {
            actors: new Map(), events: [], labels: [], fatigue: this.fatigue, defeated: this.defeated,
        };
        const actor = (id: number) => {
            let feedback = frame.actors.get(id);
            if (!feedback) {
                feedback = { armMs: 0, recoil: 0, fatigue: 0, impacts: [], dying: false, reducedMotion };
                frame.actors.set(id, feedback);
            }
            return feedback;
        };
        if (reducedMotion) for (const entity of this.entities) actor(entity.id);
        if (this.controlled !== null) actor(this.controlled).fatigue = this.fatigue;
        for (const [id, arm] of this.arms) {
            let time = Math.max(0, now - arm.start);
            const contact = arm.contact;
            if (contact !== undefined && time >= contact && time <= this.tickMs) {
                // Show even a late contact for one frame, then catch up within
                // the original interval. Never extend the server's return.
                const remaining = this.tickMs - contact;
                const travel = remaining - arm.hold;
                time = !arm.shown || travel <= 0 ? contact :
                    contact + Math.max(0, time - contact - arm.hold) * remaining / travel;
                arm.shown = true;
            }
            actor(id).armMs = time;
        }
        for (const [id, cue] of this.pending) {
            const { event, due, expires } = cue;
            if (now < due) {
                if (event.killed && event.target_id !== null) actor(event.target_id).dying = true;
                if (event.killed && event.target_id === this.controlled) frame.defeated = false;
                continue;
            }
            this.pending.delete(id);
            if (now >= expires) continue;
            frame.events.push(event);
            if (event.result === 'swing' || event.result === 'launched' || event.result === 'healed' ||
                event.surface === 'expired' || event.surface === 'edge') continue;
            actor(event.target_id ?? event.source_id).impacts.push(event);
            if (event.kind === 'melee' && event.defense !== 'break' && event.tick === this.tick) {
                this.impulses.set(event.source_id, { start: now, strength: weight(event.weapon).recoil });
            }
            if (event.defense && event.target_id !== null) {
                this.impulses.set(event.target_id, { start: now, strength: event.defense === 'guard' ? .48 : .82 });
            }
        }
        for (const [id, hit] of this.labels) {
            if (this.pending.has(id)) continue;
            this.labels.delete(id);
            const age = (this.tick - hit.tick) * this.tickMs / 1000;
            if (age < .8) frame.labels.push({ hit, age });
        }
        for (const [id, impulse] of this.impulses) {
            const decay = 1 - (now - impulse.start) / 140;
            if (decay <= 0) this.impulses.delete(id);
            else if (!reducedMotion) actor(id).recoil = impulse.strength * decay ** 2;
        }
        return frame;
    }
}
