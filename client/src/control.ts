import type { EntityState, Snapshot } from './protocol';

export class Control {
    private noviceId: number | null = null;
    private controlledId: number | null | undefined;
    viewedId: number | null = null;

    constructor(private readonly reset: (actor: string | null, angle: number) => void) {}

    join(noviceId: number | null): void {
        this.noviceId = this.viewedId = noviceId;
        this.controlledId = undefined;
    }

    apply(frame: Snapshot): EntityState | undefined {
        const viewedId = frame.controlled_id ?? this.noviceId;
        const player = frame.entities.find(entity => entity.id === viewedId);
        if (this.viewedId !== viewedId || this.controlledId !== frame.controlled_id) {
            this.viewedId = viewedId;
            this.controlledId = frame.controlled_id;
            this.reset(frame.controlled_id === player?.id ? player.alias : null, player?.yaw ?? 0);
        }
        return player;
    }

    clear(): void {
        this.reset(null, 0);
        this.noviceId = this.viewedId = null;
        this.controlledId = undefined;
    }
}
