// Short, dry effects mixed with the recorded weapons and creature sounds.
// Each voice combines a falling or rising tone with a filtered noise burst.
const effects = {
    goblin: { duration: .39, from: 275, to: 147, noise: .32, filter: .14 },
    punch: { duration: .18, from: 160, to: 55, noise: .7, filter: .09 },
    body: { duration: .24, from: 128, to: 42, noise: .35, filter: .06 },
    ground: { duration: .18, from: 86, to: 45, noise: .55, filter: .2 },
    wood: { duration: .2, from: 460, to: 180, noise: .22, filter: .3 },
    stone: { duration: .23, from: 950, to: 610, noise: .55, filter: .6 },
    shell: { duration: .15, from: 1350, to: 480, noise: .8, filter: .75 },
    tap: { duration: .12, from: 260, to: 130, noise: .18, filter: .12 },
    armor: { duration: .25, from: 2400, to: 1700, noise: .28, filter: .5 },
    guard: { duration: .16, from: 830, to: 350, noise: .48, filter: .42 },
    parry: { duration: .48, from: 2190, to: 2070, noise: .12, filter: .62 },
    clash: { duration: .36, from: 1520, to: 1250, noise: .36, filter: .72 },
    break: { duration: .24, from: 370, to: 70, noise: .82, filter: .64 },
    breath: { duration: 1.65, from: 0, to: 0, noise: 1, filter: .16 },
    critical: { duration: .22, from: 1900, to: 2600, noise: .12, filter: .4 },
    bolt: { duration: .35, from: 1800, to: 180, noise: .85, filter: .7 },
    fire: { duration: .55, from: 120, to: 42, noise: .76, filter: .08 },
    mend: { duration: .45, from: 480, to: 720, noise: .04, filter: .2 },
    chime: { duration: .7, from: 880, to: 880, noise: .02, filter: .2 },
    greater: { duration: 1.25, from: 660, to: 660, noise: .02, filter: .2 },
    death: { duration: .7, from: 155, to: 55, noise: .2, filter: .05 },
};

export type Effect = keyof typeof effects;

export function synthesize(context: AudioContext, name: Effect): AudioBuffer {
    const { duration, from, to, noise, filter } = effects[name];
    const { sampleRate } = context;
    const buffer = context.createBuffer(1, Math.ceil(duration * sampleRate), sampleRate);
    const samples = buffer.getChannelData(0);
    let phase = 0;
    let air = 0;
    for (let i = 0; i < samples.length; i++) {
        const progress = i / samples.length;
        if (name === 'breath') {
            // Two noise envelopes, with a darker, longer exhale.
            const inhale = progress < .4;
            const t = inhale ? progress / .4 : (progress - .4) / .6;
            air += (inhale ? .27 : .12) * (Math.random() * 2 - 1 - air);
            samples[i] = Math.sin(Math.PI * t) ** 2 * air * (inhale ? .6 : 1);
            continue;
        }
        const envelope = Math.min(1, i / (sampleRate * .006)) * (1 - progress) ** 2;
        const frequency = from * (to / from) ** progress;
        phase += 2 * Math.PI * frequency / sampleRate;
        air += filter * (Math.random() * 2 - 1 - air);
        let tone = Math.sin(phase);
        if (name === 'goblin') tone *= .65 + .35 * Math.sin(phase * .12);
        if (name === 'bolt') tone *= Math.sin(phase * 1.73) * Math.random();
        if (name === 'armor') tone *= Math.sin(phase * .031);
        if (name === 'parry' || name === 'clash') {
            tone = .45 * tone + .32 * Math.sin(phase * 1.47) + .23 * Math.sin(phase * 2.71);
        }
        if (name === 'chime' || name === 'greater') tone += .34 * Math.sin(phase * 2.01);
        if (name === 'greater') tone += .45 * Math.sin(phase * 1.5);
        samples[i] = envelope * (tone * (1 - noise) + air * noise);
    }
    return buffer;
}
