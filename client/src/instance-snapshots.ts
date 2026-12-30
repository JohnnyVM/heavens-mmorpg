import type { Snapshot } from './protocol';

interface Join {
    instanceId: string;
    snapshot: Snapshot | null;
    pending: { frame: Snapshot; received: number } | null;
}

export class InstanceSnapshots<T extends { definition: { id: string; revision: number } }> {
    private current: Join | null = null;
    private world: T;

    constructor(
        private readonly loadMap: (id: string) => Promise<T>,
        private readonly activate: (world: T, frame: Snapshot, previous: Snapshot | null, received: number) => void,
        private readonly fail: (error: unknown) => void,
        private readonly entry: T,
    ) {
        this.world = entry;
    }

    get snapshot(): Snapshot | null {
        return this.current?.snapshot ?? null;
    }

    get joined(): boolean {
        return this.current !== null;
    }

    join(instanceId: string): void {
        // A return to the same instance still supersedes its earlier map load.
        this.current = { instanceId, snapshot: null, pending: null };
    }

    clear(): void {
        this.current = null;
        this.world = this.entry;
    }

    receive(frame: Snapshot, received: number): void {
        const join = this.current;
        if (!join || frame.instance_id !== join.instanceId) return;
        const latest = join.pending?.frame ?? join.snapshot;
        if (latest && frame.revision <= latest.revision) return;
        const loading = join.pending !== null;
        join.pending = { frame, received };
        if (loading) return;
        if (join.snapshot || frame.map_id === this.world.definition.id) {
            this.apply(join, this.world);
        } else {
            this.loadMap(frame.map_id).then(
                world => this.apply(join, world),
                error => {
                    if (this.current === join) this.fail(error);
                },
            );
        }
    }

    private apply(join: Join, world: T): void {
        if (this.current !== join || !join.pending) return;
        const { frame, received } = join.pending;
        const previous = join.snapshot;
        join.pending = null;
        if (frame.map_id !== world.definition.id || frame.map_revision !== world.definition.revision) {
            this.fail(new Error('Server map revision does not match the loaded map.'));
            return;
        }
        join.snapshot = frame;
        try {
            this.activate(world, frame, previous, received);
            this.world = world;
        } catch (error) {
            join.snapshot = null;
            this.fail(error);
        }
    }
}
