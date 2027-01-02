import { Vector3, type PerspectiveCamera } from 'three/webgpu';
import { synthesize, type Effect } from './effects';
import type { CombatFrame } from './combat-presentation';
import type { CombatEvent, EntityState, Position, Snapshot } from './protocol';

const recordings = ['poring', 'cockroach', 'swing', 'impact', 'draw', 'release', 'flyby'] as const;
type Clip = typeof recordings[number] | Effect;
interface Voice {
    source: AudioBufferSourceNode;
    gain: GainNode;
    priority: number;
    idleId?: number;
}
interface Cue {
    position: Position;
    priority: number;
    volume?: number;
    rate?: number;
    delay?: number;
    idleId?: number;
}

const muteKey = 'heavens.muted';
const variants = [
    { rate: .91, cutoff: 4800 },
    { rate: 1, cutoff: 8500 },
    { rate: 1.09, cutoff: 12000 },
];
const creature = (type: EntityState['type']) => type === 'goblin' ? 'goblin' : type === 'cockroach' ? 'cockroach' : 'poring';

export class GameAudio {
    private context?: AudioContext;
    private output?: DynamicsCompressorNode;
    private readonly clips = new Map<Clip | 'portal', AudioBuffer>();
    private readonly voices = new Set<Voice>();
    private readonly lastVariant = new Map<Clip, number>();
    private readonly idle = new Map<number, number>();
    private readonly passed = new Set<number>();
    private readonly ear = new Vector3();
    private previous?: Snapshot;
    private theme?: Voice;
    private tension?: Voice;
    private breathing?: Voice;
    private quietUntil = 0;
    private muted = false;
    private joined = false;
    private joining = false;

    constructor(private readonly button: HTMLButtonElement) {
        try { this.muted = localStorage.getItem(muteKey) === 'true'; } catch { /* Storage is optional. */ }
        this.updateButton();
        button.addEventListener('click', () => {
            this.muted = !this.muted;
            try { localStorage.setItem(muteKey, String(this.muted)); } catch { /* Keep the session choice. */ }
            this.updateButton();
            this.sync();
        });
        document.addEventListener('click', () => this.sync());
        document.addEventListener('visibilitychange', () => { if (this.context) this.sync(); });
    }

    private updateButton(): void {
        this.button.children[0].textContent = this.muted ? '🔇' : '🔊';
        this.button.children[1].textContent = this.muted ? 'Unmute' : 'Mute';
    }

    beginJoin(): void {
        this.joining = true;
        this.sync();
    }

    setWorld(joined: boolean): void {
        this.joining = false;
        const entering = joined && !this.joined;
        this.joined = joined;
        this.clearWorld();
        if (entering && this.theme) this.fade(this.theme, 1);
        else if (!joined && this.context) this.sync();
    }

    private sync(): void {
        if (this.muted || document.hidden) {
            this.clearWorld();
            this.theme?.source.stop();
            this.theme = undefined;
            return;
        }
        if (!this.context) {
            if (!window.AudioContext) return;
            this.context = new AudioContext();
            this.output = this.context.createDynamicsCompressor();
            this.output.connect(this.context.destination);
            for (const clip of recordings) void this.load(clip);
            void this.load('portal');
        }
        if (this.context.state === 'suspended') void this.context.resume().catch(() => {});
        this.startTheme();
    }

    private async load(clip: typeof recordings[number] | 'portal'): Promise<void> {
        try {
            const response = await fetch('/assets/' + clip + '.ogg');
            if (!response.ok) return;
            this.clips.set(clip, await this.context!.decodeAudioData(await response.arrayBuffer()));
            if (clip === 'portal') this.startTheme();
        } catch {
            // A missing recording must never block joining or the other effects.
        }
    }

    private startTheme(): void {
        const buffer = this.clips.get('portal');
        if (!buffer || this.theme || this.joining || this.joined || this.muted || document.hidden) return;
        const source = this.context!.createBufferSource();
        const gain = this.context!.createGain();
        source.buffer = buffer;
        source.loop = true;
        gain.gain.value = .16;
        source.connect(gain).connect(this.output!);
        this.theme = { source, gain, priority: 0 };
        source.onended = () => {
            source.disconnect();
            gain.disconnect();
            if (this.theme?.source === source) this.theme = undefined;
            this.startTheme();
        };
        source.start();
    }

    private fade(voice: Voice, seconds: number): void {
        const now = this.context!.currentTime;
        voice.gain.gain.cancelScheduledValues(now);
        voice.gain.gain.linearRampToValueAtTime(0, now + seconds);
        voice.source.stop(now + seconds);
    }

    private clearWorld(): void {
        for (const voice of this.voices) voice.source.stop();
        this.voices.clear();
        this.tension = undefined;
        this.breathing = undefined;
        this.quietUntil = 0;
        this.idle.clear();
        this.passed.clear();
        this.previous = undefined;
    }

    private play(clip: Clip, cue: Cue): Voice | undefined {
        const context = this.context!;
        let buffer = this.clips.get(clip);
        const distance = this.ear.distanceTo(new Vector3(...cue.position));
        const range = cue.idleId === undefined ? 20 : 8;
        if (distance >= range) return;
        if (!buffer && !recordings.includes(clip as typeof recordings[number])) {
            buffer = synthesize(context, clip as Effect);
            this.clips.set(clip, buffer);
        }
        if (!buffer) return;
        if (cue.idleId !== undefined && [...this.voices].filter(v => v.idleId !== undefined).length >= 2) return;
        const priority = cue.priority - distance / range;
        if (this.voices.size >= 16) {
            let quietest: Voice | undefined;
            for (const voice of this.voices) {
                if (!quietest || voice.priority < quietest.priority) quietest = voice;
            }
            if (!quietest || quietest.priority >= priority) return;
            quietest.source.stop();
            this.voices.delete(quietest);
        }
        const source = context.createBufferSource();
        const gain = context.createGain();
        const voice = { source, gain, priority, idleId: cue.idleId };
        source.buffer = buffer;
        let filter: BiquadFilterNode | undefined;
        if (clip === 'draw' || clip === 'breath') {
            source.loop = true;
            source.connect(gain);
        } else {
            const last = this.lastVariant.get(clip) ?? Math.floor(Math.random() * variants.length);
            const index = (last + 1 + Math.floor(Math.random() * 2)) % variants.length;
            this.lastVariant.set(clip, index);
            const variant = variants[index];
            source.playbackRate.value = (cue.rate ?? 1) * variant.rate;
            filter = context.createBiquadFilter();
            filter.frequency.value = variant.cutoff;
            source.connect(filter).connect(gain);
        }
        gain.gain.value = (cue.volume ?? .55) * (1 - distance / range) ** 2;
        let panner: PannerNode | undefined;
        if (distance > .01) {
            panner = context.createPanner();
            panner.panningModel = 'HRTF';
            panner.rolloffFactor = 0;
            [panner.positionX, panner.positionY, panner.positionZ].forEach((axis, i) => axis.value = cue.position[i]);
            gain.connect(panner).connect(this.output!);
        } else {
            gain.connect(this.output!);
        }
        this.voices.add(voice);
        source.onended = () => {
            source.disconnect();
            filter?.disconnect();
            gain.disconnect();
            panner?.disconnect();
            this.voices.delete(voice);
            if (this.tension === voice) this.tension = undefined;
            if (this.breathing === voice) this.breathing = undefined;
        };
        source.start(context.currentTime + (cue.delay ?? 0));
        return voice;
    }

    private draw(strength: number): void {
        if (!strength) {
            if (this.tension) this.fade(this.tension, .07);
            this.tension = undefined;
            return;
        }
        this.tension ??= this.play('draw', { position: this.ear.toArray(), priority: 4, volume: 0 });
        this.tension?.gain.gain.setTargetAtTime(.32 * strength, this.context!.currentTime, .02);
    }

    private breathe(fatigue: number): void {
        if (fatigue < .02) {
            if (this.breathing) this.fade(this.breathing, .1);
            this.breathing = undefined;
            return;
        }
        this.breathing ??= this.play('breath', { position: this.ear.toArray(), priority: 1, volume: 0 });
        if (!this.breathing) return;
        const time = this.context!.currentTime;
        this.breathing.source.playbackRate.setTargetAtTime(.77 + fatigue * .56, time, .15);
        this.breathing.gain.gain.setTargetAtTime(.19 * fatigue, time, .08);
    }

    private attack(event: CombatEvent, priority: number): void {
        const cue = { position: event.origin, priority };
        switch (event.kind) {
            case 'melee':
            case 'lunge': {
                if (event.kind === 'lunge') {
                    this.play(creature(event.source_type), { ...cue, rate: 1.35 });
                } else if (event.weapon === null) {
                    this.play('punch', cue);
                } else {
                    const rate = event.weapon === 'dagger' ? 1.35 : event.weapon === 'mace' ? .74 : 1;
                    this.play('swing', { ...cue, rate });
                    if (event.weapon === 'mace') this.play('punch', { ...cue, rate: .65 });
                }
                break;
            }
            case 'ranged': {
                const strength = event.strength ?? 1;
                const rate = (.82 + .25 * strength) * (event.weapon === 'longbow' ? .8 : 1);
                const release = { ...cue, rate, volume: .25 + .38 * strength };
                this.play('release', release);
                break;
            }
            case 'bolt':
            case 'fire_bolt':
                this.play(event.kind === 'bolt' ? 'bolt' : 'fire', cue);
                break;
            case 'mend':
            case 'greater_mend':
                this.play('mend', { ...cue, volume: .24 });
                if (event.amount > 0) this.play(event.kind === 'mend' ? 'chime' : 'greater',
                    { position: event.position, priority, volume: .3, delay: .1 });
                break;
        }
    }

    private impact(event: CombatEvent, priority: number): void {
        if (event.surface === 'expired' || event.surface === 'edge') return;
        if (event.surface === 'ground' || event.surface === 'obstacle') {
            const clip = event.kind === 'bolt' ? 'bolt' : event.kind === 'fire_bolt' ? 'fire'
                : event.surface === 'ground' ? 'ground' : 'stone';
            this.play(clip, { position: event.position, priority });
            return;
        }
        const cue = { position: event.position, priority };
        if (event.defense) {
            this.play(event.defense, { ...cue, volume: event.defense === 'guard' ? .35 : .49 });
            return;
        }
        if (event.result === 'blocked' || event.result === 'protected' || event.amount === 0) {
            this.play(event.armored ? 'armor' : 'tap', {
                ...cue, volume: .22, rate: event.result === 'protected' ? 1.65 : .85,
            });
            return;
        }
        if (event.killed) {
            this.play('death', { ...cue, volume: .38 });
            if (priority >= 3) {
                const now = this.context!.currentTime;
                this.quietUntil = now + .32;
                for (const voice of this.voices) {
                    if (voice.idleId !== undefined) this.fade(voice, .06);
                }
            }
        }
        if (event.kind === 'melee') {
            const heavy = event.weapon === 'mace';
            this.play('punch', { ...cue, volume: heavy ? .48 : .22, rate: heavy ? .56 : .86 });
        }
        if (event.kind === 'bolt' || event.kind === 'fire_bolt') {
            this.play(event.kind === 'bolt' ? 'bolt' : 'fire', { ...cue, rate: .72 });
        }
        if (event.target_type === 'dummy' || event.target_type === 'bullseye') {
            this.play('wood', cue);
        } else if (event.target_type === 'adventurer') {
            this.play('body', cue);
            if (event.armored) this.play('armor', { ...cue, volume: .21 });
        } else if (event.target_type) {
            this.play(event.target_type === 'goblin' ? 'body' : event.target_type === 'cockroach' ? 'shell' : 'impact', cue);
            this.play(creature(event.target_type), {
                ...cue, rate: event.killed ? .65 : 1.45, volume: .32, delay: .09,
            });
        }
        if (event.critical) this.play('critical', { ...cue, volume: .18 });
    }

    private flyby(projectile: Snapshot['projectiles'][number] | CombatEvent, previous: Snapshot, frame: Snapshot): void {
        const player = frame.controlled_id;
        const id = 'projectile_id' in projectile ? projectile.projectile_id : projectile.id;
        if (id === null || projectile.source_id === player || this.passed.has(id) ||
            projectile.kind !== 'ranged') return;
        if ('target_id' in projectile && player !== null && projectile.target_id === player) return;
        const prior = previous.projectiles.find(p => p.id === id);
        if (!prior && !frame.combat_events.some(e => e.projectile_id === id && e.result === 'launched' && e.tick > previous.tick)) return;
        const start = new Vector3(...(prior?.position ?? projectile.origin));
        const delta = new Vector3(...projectile.position).sub(start);
        const along = this.ear.clone().sub(start).dot(delta) / delta.lengthSq();
        if (!(along >= 0 && along < 1)) return;
        const closest = start.addScaledVector(delta, along);
        if (closest.distanceTo(this.ear) > 1.5) return;
        this.passed.add(id);
        this.play('flyby', { position: closest.toArray(), priority: 3 });
    }

    private enemies(frame: Snapshot, previous: Snapshot): void {
        const active = new Set<number>();
        for (const entity of frame.entities) {
            const { id, mob, hp, position, type } = entity;
            if (!mob || !hp || mob.state === 'controlled') continue;
            if (mob.target_id !== null) {
                const old = previous.entities.find(e => e.id === id);
                if (old?.mob?.target_id === null) {
                    this.play(creature(type), { position, priority: mob.target_id === frame.controlled_id ? 3 : 1, rate: 1.2 });
                }
                continue;
            }
            if (frame.paused) continue;
            active.add(id);
            const next = this.idle.get(id);
            if (next !== undefined && next > frame.tick) continue;
            if (next !== undefined && this.context!.currentTime >= this.quietUntil) {
                this.play(creature(type), { position, priority: 0, volume: .3, idleId: id });
            }
            this.idle.set(id, frame.tick + 80 + Math.floor(Math.random() * 121));
        }
        for (const id of this.idle.keys()) if (!active.has(id)) this.idle.delete(id);
        for (const voice of this.voices) {
            if (voice.idleId !== undefined && !active.has(voice.idleId)) voice.source.stop();
        }
    }

    update(camera: PerspectiveCamera, frame: Snapshot | null, received: number, strength: number, cues?: CombatFrame): void {
        if (!this.context || this.muted || document.hidden || !frame || !this.joined) return;
        this.ear.copy(camera.position);
        const listener = this.context.listener;
        const forward = camera.getWorldDirection(new Vector3());
        const up = new Vector3(0, 1, 0).applyQuaternion(camera.quaternion);
        listener.setPosition(...this.ear.toArray());
        listener.setOrientation(...forward.toArray(), ...up.toArray());
        const previous = this.previous;
        if (frame.paused && !previous?.paused) this.clearWorld();
        this.previous = frame;
        this.draw(frame.paused ? 0 : strength);
        this.breathe(cues?.fatigue ?? 0);
        if (!previous) {
            for (const projectile of frame.projectiles) this.passed.add(projectile.id);
            return;
        }
        const player = frame.controlled_id;
        const current = (tick: number) => tick > previous.tick && (!frame.paused || tick === frame.tick)
            && performance.now() - received + (frame.tick - tick) * 100 < 300;
        for (const event of cues?.events ?? []) {
            const priority = player !== null && (event.source_id === player || event.target_id === player) ? 3 : 1;
            if (event.result === 'swing' || event.result === 'launched' || event.result === 'healed') {
                this.attack(event, priority);
            } else {
                if (!frame.paused && !previous.paused) this.flyby(event, previous, frame);
                this.impact(event, priority);
            }
        }
        if (frame === previous) return;
        if (!frame.paused && !previous.paused && current(frame.tick)) {
            for (const projectile of frame.projectiles) this.flyby(projectile, previous, frame);
        }
        const active = new Set(frame.projectiles.map(p => p.id));
        for (const id of this.passed) if (!active.has(id)) this.passed.delete(id);
        if (current(frame.tick)) this.enemies(frame, previous);
    }
}
