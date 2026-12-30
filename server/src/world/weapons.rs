use super::{
    combat::Strike,
    entity::Body,
    rpg::Gear,
    shape::{dot, forward, right, sub},
    Instance, Map, TICK_HZ,
};
use crate::protocol::{EntityKind, ImpactSurface};
use heavens_physics::{
    first_contact, skeleton, Arm, Motion, Pose, Scalar, Time, Vector, WeaponMotion, WeaponPose,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{mpsc, Arc, LazyLock, OnceLock};
use std::time::Instant;

const SHOULDER: f32 = 1.36;
const GRIP: f64 = 0.48;
const GRIP_DROP: f32 = 0.4;
const MAX_SHOULDER_DROP: f32 = 0.5;
const MAX_DOWNWARD_PITCH: f64 = std::f64::consts::FRAC_PI_4;
const ARM: Arm = Arm {
    upper_length: 0.34,
    forearm_length: 0.34,
    bend_direction: [0., -1., 0.],
};

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slash {
    pub yaw: f32,
    pub height: f32,
}

impl Slash {
    pub(super) fn reachable(self, item: Option<Gear>) -> bool {
        (sweep(item).minimum_height()..=SHOULDER + 0.4).contains(&self.height)
    }
}

#[derive(Clone, Debug, Serialize)]
struct Hitbox {
    center: [f64; 3],
    half: [f64; 3],
    rotation: [f64; 4],
    label: String,
}

impl Hitbox {
    fn block(center: [f64; 3], half: [f64; 3], label: String) -> Self {
        Self {
            center,
            half,
            rotation: [1., 0., 0., 0.],
            label,
        }
    }

    fn motion(&self) -> Motion {
        let pose = Pose {
            pivot: vector(self.center),
            rotation: self.rotation.map(|v| Scalar::from_sample(v).unwrap()),
        };
        Motion::new(vector(self.half), vector([0.; 3]), pose.clone(), pose).unwrap()
    }
}

#[derive(Clone, Debug, Serialize)]
struct Frame {
    min_height: f32,
    phase: &'static str,
    progress: f64,
    shoulder: [f64; 3],
    elbow: [f64; 3],
    grip: [f64; 3],
    blade: Hitbox,
}

#[derive(Clone, Debug, Serialize)]
struct ActorDebug {
    id: u32,
    body: Hitbox,
    frame: Option<Frame>,
    solving: bool,
    contact: Option<String>,
    fraction: Option<f64>,
    solve_ms: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PhysicsDebug {
    walls: Vec<Hitbox>,
    actors: Vec<ActorDebug>,
    outgoing: Vec<u32>,
    comparison: Comparison,
}

#[derive(Clone, Debug, Serialize)]
struct Difference {
    tick: u64,
    attacker: u32,
    live: Option<String>,
    shadow: Vec<String>,
    live_time: Option<f64>,
    shadow_time: Option<f64>,
    relation: &'static str,
    cause: &'static str,
}

#[derive(Clone, Default, Debug, Serialize)]
pub(super) struct Comparison {
    tick: u64,
    submitted: u64,
    pending: u64,
    completed: u64,
    failed: u64,
    sweeps: u64,
    skipped: u32,
    candidates: u64,
    evaluations: u64,
    disagreements: u64,
    revisions: u32,
    causes: BTreeMap<&'static str, u64>,
    differences: VecDeque<Difference>,
}

impl Comparison {
    fn add(&mut self, other: Self) {
        self.sweeps += other.sweeps;
        self.candidates += other.candidates;
        self.evaluations += other.evaluations;
        self.disagreements += other.disagreements;
        for (cause, count) in other.causes {
            *self.causes.entry(cause).or_default() += count;
        }
        self.differences.extend(other.differences);
        const HISTORY: usize = 128;
        if self.differences.len() > HISTORY {
            self.differences.drain(..self.differences.len() - HISTORY);
        }
    }
}

struct ComparisonWorker {
    submit: mpsc::Sender<ComparisonBatch>,
    results: mpsc::Receiver<(u64, Option<Comparison>)>,
}

impl ComparisonWorker {
    fn start() -> std::io::Result<Self> {
        let (submit, queue) = mpsc::channel::<ComparisonBatch>();
        let (output, results) = mpsc::channel();
        std::thread::Builder::new()
            .name("skeleton-comparison".into())
            .spawn(move || {
                for batch in queue {
                    let tick = batch.tick;
                    let result = std::panic::catch_unwind(|| batch.compare()).ok();
                    if output.send((tick, result)).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self { submit, results })
    }
}

/// One FIFO per instance. A busy worker retains incoming immutable snapshots;
/// the simulation only observes finished results, in source-tick order.
#[derive(Default)]
pub(super) struct Comparisons {
    counts: Comparison,
    outgoing: Vec<u32>,
    worker: Option<ComparisonWorker>,
}

impl Comparisons {
    pub(super) fn pending(&self) -> bool {
        self.counts.pending != 0
    }

    pub(super) fn collect(&mut self) -> bool {
        let before = self.counts.pending;
        let Some(worker) = &self.worker else {
            return false;
        };
        loop {
            match worker.results.try_recv() {
                Ok((tick, Some(result))) => {
                    self.counts.pending -= 1;
                    self.counts.tick = tick;
                    self.counts.completed += 1;
                    self.counts.add(result);
                }
                Ok((_, None)) => {
                    self.counts.pending -= 1;
                    self.counts.failed += 1;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.counts.failed += self.counts.pending;
                    self.counts.pending = 0;
                    self.worker = None;
                    break;
                }
            }
        }
        self.counts.pending != before
    }

    fn submit(&mut self, tick: u64, walls: Vec<Hitbox>, jobs: Vec<ComparisonJob>) {
        if jobs.is_empty() {
            return;
        }
        self.outgoing.extend(jobs.iter().map(|job| job.attacker));
        self.counts.submitted += 1;
        if self.worker.is_none() {
            self.worker = ComparisonWorker::start().ok();
        }
        let batch = ComparisonBatch { tick, walls, jobs };
        if self
            .worker
            .as_ref()
            .is_some_and(|worker| worker.submit.send(batch).is_ok())
        {
            self.counts.pending += 1;
        } else {
            self.counts.failed += 1;
        }
    }
}

#[derive(Default)]
pub(super) struct WeaponState {
    stroke: Option<Stroke>,
    frame: Option<Frame>,
    contact: Option<String>,
    fraction: Option<f64>,
    solve_ms: Option<f64>,
    held: bool,
}

struct Stroke {
    strike: Strike,
    aim: Slash,
    started: u64,
    origin: [f32; 2],
    piece: usize,
    returning: Option<Pose>,
}

impl WeaponState {
    pub fn active(&self) -> bool {
        self.stroke.is_some()
    }

    fn prepare_sweep(
        &mut self,
        tick: u64,
        position: [f32; 2],
        map: &Map,
        comparison: &mut Comparison,
    ) -> Option<Stroke> {
        let stroke = self.stroke.as_mut()?;
        if stroke.started + 1 == tick {
            stroke.origin = position;
            return None;
        }
        if stroke.returning.is_some() {
            self.advance_return(position, map, comparison);
            return None;
        }
        self.stroke.take()
    }

    pub(super) fn allows_movement(&self, map: &Map, position: [f32; 2]) -> bool {
        self.stroke.as_ref().is_none_or(|stroke| {
            stroke.returning.is_none() || stroke.next_step(position).clear_of_walls(map)
        })
    }

    fn advance_return(&mut self, position: [f32; 2], map: &Map, comparison: &mut Comparison) {
        let stroke = self.stroke.as_mut().unwrap();
        let step = stroke.next_step(position);
        if !step.clear_of_walls(map) {
            // Rotation alone can be blocked. Hold the last clear pose until
            // the actor moves away and the next part of the arc fits again.
            if let Some(frame) = &mut self.frame {
                if !self.held {
                    comparison.revisions += 1;
                }
                self.held = true;
                frame.phase = "Return";
            }
            return;
        }
        self.held = false;
        if stroke.piece == 0 {
            self.stroke = None;
            self.frame = None;
            return;
        }
        let Ok(weapon) = step.compute_hitbox() else {
            return;
        };
        let Ok(frame) = step.sample_frame(&weapon, &Time::at(1.into()), "Return", step.begin)
        else {
            return;
        };
        self.frame = Some(frame);
        stroke.returning = Some(step.to);
        stroke.piece -= 1;
    }
}

fn vector(values: [f64; 3]) -> Vector {
    values.map(|v| Scalar::from_sample(v).unwrap())
}

fn actor_box(body: &Body) -> Hitbox {
    let [x, z] = body.position;
    let height = body.shape.height as f64;
    let mut box_ = Hitbox::block(
        [x as f64, height / 2., z as f64],
        body.shape.half_extents(),
        body.alias.clone(),
    );
    let (sin, cos) = (f64::from(body.yaw) / 2.).sin_cos();
    box_.rotation = [cos, 0., sin, 0.];
    box_
}

fn shoulder(position: [f32; 2], yaw: f32) -> [f64; 3] {
    let side = right(yaw);
    [
        (position[0] + side[0] * 0.2) as f64,
        SHOULDER as f64,
        (position[1] + side[1] * 0.2) as f64,
    ]
}

fn slash_rotation(yaw: f32, side: i64) -> [Scalar; 4] {
    // Keep a half turn exact. Converting the f32 representation of PI
    // into f64 before taking cos would introduce a tiny nonzero term.
    let (sin, cos) = if yaw.abs() == std::f32::consts::PI {
        (f64::from(yaw.signum()), 0.)
    } else {
        (f64::from(yaw) / 2.).sin_cos()
    };
    let s = Scalar::from_sample(sin).unwrap();
    let c = Scalar::from_sample(cos).unwrap();
    let side = Scalar::from(side);
    let root = Scalar::sqrt3();
    [
        &(&c * &root) - &(&s * &side),
        0.into(),
        &(&s * &root) + &(&c * &side),
        0.into(),
    ]
}

fn ready_weapon(position: [f32; 2], yaw: f32) -> ([f64; 3], WeaponPose) {
    let pivot = shoulder(position, yaw);
    let angle = yaw as f64 - std::f64::consts::FRAC_PI_3;
    let (sin, cos) = angle.sin_cos();
    let (s, c) = (angle / 2.).sin_cos();
    let pose = WeaponPose {
        grip: [pivot[0] - GRIP * sin, 1.2, pivot[2] - GRIP * cos],
        rotation: [c, 0., s, 0.],
    };
    (pivot, pose)
}

fn ready_pose(body: &Body) -> Option<Frame> {
    let character = body.character.as_ref()?;
    if character.change.is_some() || character.equipment.bow().is_some() {
        return None;
    }
    let profile = sweep(character.equipment.melee());
    let (pivot, pose) = ready_weapon(body.position, body.yaw);
    profile.frame("Ready", 0., pivot, pose).ok()
}

impl Body {
    // Capture only the action state here. Resolve the joints on demand after
    // the swept bounds have selected an actor for a precise check.
    pub(super) fn skeleton_input(&self) -> skeleton::Input {
        let motion = self.motion();
        skeleton::Input {
            root: [self.position[0] as f64, 0., self.position[1] as f64],
            yaw: self.yaw as f64,
            distance: motion.distance,
            speed: motion.speed,
            gear: motion.gear,
            draw: motion
                .draw
                .map_or([0.; 3], |d| [d.strength, d.offset, d.pitch]),
            bow: self
                .character
                .as_ref()
                .is_some_and(|c| c.equipment.bow().is_some()),
            weapon: self.combat.weapon.frame.as_ref().map(|frame| {
                (
                    frame.shoulder,
                    frame.elbow,
                    frame.grip,
                    frame.blade.rotation,
                )
            }),
        }
    }
}

fn resolve_ready_arm(mut input: skeleton::Input) -> skeleton::Input {
    if !input.bow && input.gear == 0. && input.weapon.is_none() {
        let (pivot, pose) = ready_weapon(
            [input.root[0] as f32, input.root[2] as f32],
            input.yaw as f32,
        );
        if let Ok(arm) = ARM.solve(pivot, &pose) {
            input.weapon = Some((pivot, arm.elbow, pose.grip, pose.rotation));
        }
    }
    input
}

impl Sweep {
    fn frame(
        &self,
        phase: &'static str,
        progress: f64,
        pivot: [f64; 3],
        pose: WeaponPose,
    ) -> Result<Frame, &'static str> {
        let arm = ARM.solve(pivot, &pose)?;
        let [w, x, y, z] = pose.rotation;
        let center = [
            pose.grip[0] - 2. * (w * y + x * z) * self.half[2],
            pose.grip[1] + 2. * (w * x - y * z) * self.half[2],
            pose.grip[2] - (1. - 2. * (x * x + y * y)) * self.half[2],
        ];
        Ok(Frame {
            min_height: self.minimum_height(),
            phase,
            progress,
            shoulder: pivot,
            elbow: arm.elbow,
            grip: pose.grip,
            blade: Hitbox {
                center,
                half: self.half,
                rotation: pose.rotation,
                label: self.label.into(),
            },
        })
    }
}

// The outward stroke spans six ticks. Each piece bounds one tick of the arc
// so we can skip distant targets before solving contact with the blade itself.
const DEFAULT_TICKS: usize = TICK_HZ as usize * 6 / 10;
const ARC: f64 = 2. * std::f64::consts::PI / 3.;

struct Sweep {
    label: &'static str,
    // Local half-extents in metres, with the blade's length along Z.
    half: [f64; 3],
    pieces: Vec<Piece>,
}

struct Piece {
    end: f64,
    center: [f64; 2],
    half: [f64; 3],
}

struct Sweeps {
    sword: Sweep,
    dagger: Sweep,
    mace: Sweep,
    fists: Sweep,
}

pub(super) fn reach(item: Option<Gear>) -> f32 {
    (GRIP + 2. * sweep(item).half[2]) as f32
}

fn sweep(item: Option<Gear>) -> &'static Sweep {
    static SWEEPS: LazyLock<Sweeps> = LazyLock::new(|| Sweeps {
        sword: Sweep::new("Sword", [0.045, 0.025, 0.34], DEFAULT_TICKS),
        dagger: Sweep::new("Dagger", [0.0315, 0.025, 0.2325], DEFAULT_TICKS),
        mace: Sweep::new("Mace", [0.063, 0.063, 0.285], DEFAULT_TICKS),
        fists: Sweep::new("Fists", [0.05, 0.05, 0.05], DEFAULT_TICKS),
    });
    match item {
        Some(Gear::Sword) => &SWEEPS.sword,
        Some(Gear::Dagger) => &SWEEPS.dagger,
        Some(Gear::Mace) => &SWEEPS.mace,
        _ => &SWEEPS.fists,
    }
}

impl Sweep {
    fn new(label: &'static str, half: [f64; 3], ticks: usize) -> Self {
        let span = ARC / ticks as f64;
        let distance = GRIP + half[2];
        let radius = (distance + half[2]).hypot(half[0]);
        // A corner moves at most this chord length from its mid-arc pose.
        let margin = 2. * radius * (span / 4.).sin() + 0.000001;
        let pieces = (0..ticks)
            .map(|i| {
                let mid = -ARC / 2. + (i as f64 + 0.5) * span;
                let (sin, cos) = mid.sin_cos();
                let angle = mid + span / 2.;
                // Convert the angular boundary to the exact motion's nlerp
                // parameter. Adjacent pieces share the same boundary.
                let end = if i + 1 == ticks {
                    1.
                } else {
                    (1. + 3_f64.sqrt() * (angle / 2.).tan()) / 2.
                };
                Piece {
                    end,
                    center: [-distance * sin, -distance * cos],
                    half: [
                        half[0] * cos.abs() + half[2] * sin.abs() + margin,
                        half[1],
                        half[0] * sin.abs() + half[2] * cos.abs() + margin,
                    ],
                }
            })
            .collect();
        Self {
            label,
            half,
            pieces,
        }
    }
}

struct SlashStep {
    profile: &'static Sweep,
    piece: &'static Piece,
    aim: Slash,
    begin: f64,
    from: Pose,
    to: Pose,
}

struct SweepTarget {
    id: u32,
    body: Hitbox,
    kind: Option<skeleton::Kind>,
    start: skeleton::Input,
    end: skeleton::Input,
    blade: Option<Arc<WeaponMotion>>,
    boxes: OnceLock<Vec<Motion>>,
}

impl SweepTarget {
    fn new(id: u32, kind: EntityKind, body: &Body, blade: Option<Arc<WeaponMotion>>) -> Self {
        let end = body.skeleton_input();
        Self {
            id,
            body: actor_box(body),
            kind: match kind {
                EntityKind::Adventurer => Some(skeleton::Kind::Adventurer),
                EntityKind::Cockroach => Some(skeleton::Kind::Cockroach),
                _ => None,
            },
            start: body.motion_start.unwrap_or(end),
            end,
            blade,
            boxes: OnceLock::new(),
        }
    }

    fn overlaps(&self, min: [f64; 2], max: [f64; 2]) -> bool {
        let radius = self.kind.map_or_else(
            || self.body.half[0].hypot(self.body.half[2]),
            skeleton::radius,
        );
        (0..2).all(|axis| {
            let a = self.start.root[axis * 2];
            let b = self.end.root[axis * 2];
            a.min(b) - radius <= max[axis] && a.max(b) + radius >= min[axis]
        })
    }

    fn moving_body(&self) -> Motion {
        let pose = |input: skeleton::Input| {
            let (sin, cos) = (input.yaw / 2.).sin_cos();
            Pose {
                pivot: vector([input.root[0], self.body.center[1], input.root[2]]),
                rotation: [cos, 0., sin, 0.].map(|x| Scalar::from_sample(x).unwrap()),
            }
        };
        let mut start = pose(self.start);
        let end = pose(self.end);
        if (0.5 * (self.start.yaw - self.end.yaw)).cos() < 0. {
            start.rotation = start.rotation.map(|v| -&v);
        }
        Motion::new(vector(self.body.half), vector([0.; 3]), start, end).unwrap()
    }

    fn boxes(&self) -> &[Motion] {
        self.boxes.get_or_init(|| self.evaluate_boxes())
    }

    fn evaluate_boxes(&self) -> Vec<Motion> {
        if let Some(kind) = self.kind {
            let (mut start, mut end) = (self.start, self.end);
            if matches!(kind, skeleton::Kind::Adventurer) {
                if let Some(blade) = &self.blade {
                    // Use the proposed sweep for both ends, regardless of which
                    // attacker's job runs first. No outcome has been applied yet.
                    for (input, fraction) in [(&mut start, 0), (&mut end, 1)] {
                        if let Ok((pivot, pose)) = blade.sample_world(&Time::at(fraction.into())) {
                            let shoulder = pivot.map(|v| v.sample());
                            if let Ok(arm) = ARM.solve(shoulder, &pose) {
                                input.weapon =
                                    Some((shoulder, arm.elbow, pose.grip, pose.rotation));
                            }
                        }
                    }
                } else {
                    start = resolve_ready_arm(start);
                    end = resolve_ready_arm(end);
                }
            }
            return skeleton::boxes(kind, start, end);
        }
        // A Poring and a practice target retain a single solid box.
        vec![self.moving_body()]
    }
}

#[derive(Default)]
struct Earliest {
    time: Option<Time>,
    pairs: Vec<ContactPair>,
}

#[derive(Debug, PartialEq, Eq)]
enum ContactPair {
    Wall(usize),
    Body(u32, usize),
    Blade(u32),
}

impl Earliest {
    fn check(&mut self, blade: &Motion, target: &Motion, pair: ContactPair) {
        if blade.may_overlap(target) {
            if let Some(time) = first_contact(blade, target) {
                self.include(time, pair);
            }
        }
    }

    fn include(&mut self, time: Time, pair: ContactPair) {
        if let Some(first) = &self.time {
            if time > *first {
                return;
            }
            if time < *first {
                self.pairs.clear();
            }
        }
        self.time = Some(time);
        self.pairs.push(pair);
    }
}

impl SlashStep {
    // Rotate the precomputed bounds into world space. For a pitched blade,
    // search the full horizontal reach around the shoulder instead.
    fn horizontal_bounds(&self) -> ([f64; 2], [f64; 2]) {
        if self.aim.height < SHOULDER - GRIP_DROP {
            let radius = GRIP + 2. * self.profile.half[2] + self.profile.half[0];
            return ([0.; 2], [radius; 2]);
        }
        let [x, z] = self.piece.center;
        let [width, _, depth] = self.piece.half;
        let (sin, cos) = f64::from(self.aim.yaw).sin_cos();
        let center = [x * cos + z * sin, -x * sin + z * cos];
        let half = [
            width * cos.abs() + depth * sin.abs(),
            width * sin.abs() + depth * cos.abs(),
        ];
        (center, half)
    }

    fn swept_bounds(&self) -> ([f64; 2], [f64; 2]) {
        let (center, half) = self.horizontal_bounds();
        let start = [
            self.from.pivot[0].sample() + center[0],
            self.from.pivot[2].sample() + center[1],
        ];
        let end = [
            self.to.pivot[0].sample() + center[0],
            self.to.pivot[2].sample() + center[1],
        ];
        let min = std::array::from_fn(|i| start[i].min(end[i]) - half[i]);
        let max = std::array::from_fn(|i| start[i].max(end[i]) + half[i]);
        (min, max)
    }

    fn nearby_objects<'a>(
        &self,
        walls: &'a [Hitbox],
        targets: &'a [Arc<SweepTarget>],
    ) -> impl Iterator<Item = (Option<u32>, &'a Hitbox)> + 'a {
        let (min, max) = self.swept_bounds();
        let height = f64::from(self.aim.height);
        let half_height = self.piece.half[1];
        let low = self.aim.height < SHOULDER - GRIP_DROP;

        walls
            .iter()
            .map(|wall| (None, wall))
            .chain(targets.iter().map(|target| (Some(target.id), &target.body)))
            .filter(move |(_, object)| {
                let within_height = if low {
                    object.center[1] + object.half[1] >= height - half_height
                } else {
                    (height - object.center[1]).abs() <= half_height + object.half[1] + 0.000001
                };
                let radius = object.half[0].hypot(object.half[2]);
                within_height
                    && [0, 1].into_iter().all(|i| {
                        let coord = object.center[2 * i];
                        min[i] - radius <= coord && coord <= max[i] + radius
                    })
            })
    }

    fn compute_hitbox(&self) -> Result<WeaponMotion, &'static str> {
        // The shoulder is the pivot. The blade extends from the grip along local
        // -Z, placing its center half a blade length beyond the grip.
        let grip = self.profile.grip_offset(self.aim);
        let center = [0., grip[1], grip[2] - self.profile.half[2]];
        let blade = Motion::new(
            vector(self.profile.half),
            vector(center),
            self.from.clone(),
            self.to.clone(),
        )?;
        Ok(WeaponMotion::new(blade, vector(grip)))
    }

    fn clear_of_walls(&self, map: &Map) -> bool {
        let (min, max) = self.swept_bounds();
        let mut walls = map
            .obstacles
            .iter()
            .filter(|wall| {
                (0..2).all(|i| {
                    min[i] <= f64::from(wall.rect.max[i]) && max[i] >= f64::from(wall.rect.min[i])
                })
            })
            .peekable();
        if walls.peek().is_none() {
            return true;
        }
        let Ok(weapon) = self.compute_hitbox() else {
            return false;
        };
        walls.all(|wall| {
            let obstacle = super::physics::obstacle_motion(wall);
            matches!(
                heavens_physics::first_entry(weapon.body(), &obstacle),
                Ok(None)
            )
        })
    }

    fn sample_frame(
        &self,
        weapon: &WeaponMotion,
        time: &Time,
        phase: &'static str,
        progress: f64,
    ) -> Result<Frame, &'static str> {
        let (pivot, pose) = weapon.sample_world(time)?;
        self.profile
            .frame(phase, progress, pivot.map(|v| v.sample()), pose)
    }
}

impl Sweep {
    fn minimum_height(&self) -> f32 {
        let blade_drop = 2. * self.half[2] * MAX_DOWNWARD_PITCH.sin();
        (SHOULDER - GRIP_DROP - MAX_SHOULDER_DROP - blade_drop as f32).max(0.)
    }

    fn pitch(&self, aim: Slash) -> f64 {
        let drop = f64::from(aim.height - (SHOULDER - GRIP_DROP));
        (drop / (2. * self.half[2]))
            .clamp(-1., 0.)
            .asin()
            .max(-MAX_DOWNWARD_PITCH)
    }

    fn pose(&self, aim: Slash, position: [f32; 2], t: f64) -> Pose {
        let start = slash_rotation(aim.yaw, -1);
        let end = slash_rotation(aim.yaw, 1);
        let t = Scalar::from_sample(t).unwrap();
        let mut rotation = std::array::from_fn(|i| &start[i] + &(&(&end[i] - &start[i]) * &t));
        // A low target requires a downward blade. The grip follows the
        // same rotation so the wrist stays within the arm's reach.
        let mut pivot = shoulder(position, aim.yaw);
        if aim.height < SHOULDER - GRIP_DROP {
            let pitch = self.pitch(aim);
            // Lower the shoulder once the blade reaches its steepest angle.
            // This keeps the wrist within reach and leaves forward reach at the tip.
            pivot[1] = f64::from(aim.height + GRIP_DROP) - 2. * self.half[2] * pitch.sin();
            let (sin, cos) = (pitch / 2.).sin_cos();
            let s = Scalar::from_sample(sin).unwrap();
            let c = Scalar::from_sample(cos).unwrap();
            let [w, _, y, _] = rotation;
            rotation = [&w * &c, &w * &s, &y * &c, -&(&y * &s)];
        }
        Pose {
            pivot: vector(pivot),
            rotation,
        }
    }

    fn grip_offset(&self, aim: Slash) -> [f64; 3] {
        let dy = f64::from(aim.height - SHOULDER).max(-f64::from(GRIP_DROP));
        let (sin, cos) = self.pitch(aim).sin_cos();
        [0., dy * cos - GRIP * sin, -dy * sin - GRIP * cos]
    }
}

#[derive(Clone)]
struct Contact {
    time: Time,
    target: Option<u32>,
    label: String,
}

struct MeleeHit {
    time: Time,
    attacker: u32,
    target: u32,
    strike: Strike,
}

struct SweepJob {
    attacker: u32,
    position: [f32; 2],
    stroke: Stroke,
    step: SlashStep,
    weapon: Result<Arc<WeaponMotion>, &'static str>,
    targets: Vec<Arc<SweepTarget>>,
}

struct SolvedSweep {
    attacker: u32,
    stroke: Stroke,
    result: Result<(Frame, Option<Contact>), &'static str>,
    solve_ms: f64,
    comparison: Option<ComparisonJob>,
}

struct ComparisonJob {
    attacker: u32,
    weapon: Arc<WeaponMotion>,
    bounds: ([f64; 2], [f64; 2]),
    targets: Vec<Arc<SweepTarget>>,
    contact: Option<Contact>,
}

struct ComparisonBatch {
    tick: u64,
    walls: Vec<Hitbox>,
    jobs: Vec<ComparisonJob>,
}

type BladeContacts = BTreeMap<(u32, u32), OnceLock<Option<Time>>>;

fn blade_pair(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

impl ComparisonBatch {
    fn compare(self) -> Comparison {
        let walls: Vec<_> = self.walls.iter().map(Hitbox::motion).collect();
        let mut blades = BladeContacts::new();
        for job in &self.jobs {
            for target in &job.targets {
                if target.blade.is_some() {
                    blades
                        .entry(blade_pair(job.attacker, target.id))
                        .or_default();
                }
            }
        }
        let mut result = Comparison::default();
        let workers = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).max(1));
        let chunk = self.jobs.len().div_ceil(workers);
        std::thread::scope(|scope| {
            let mut chunks = self.jobs.chunks(chunk);
            let mut tasks = Vec::new();
            let run = |jobs: &[ComparisonJob]| {
                let mut counts = Comparison::default();
                for job in jobs {
                    job.compare(self.tick, &walls, &blades, &mut counts);
                }
                counts
            };
            let first = chunks.next().unwrap();
            for jobs in chunks {
                tasks.push(scope.spawn(move || run(jobs)));
            }
            result.add(run(first));
            for task in tasks {
                result.add(task.join().unwrap());
            }
        });
        let evaluated: std::collections::BTreeSet<_> = self
            .jobs
            .iter()
            .flat_map(|job| &job.targets)
            .filter(|target| target.kind.is_some() && target.boxes.get().is_some())
            .map(|target| target.id)
            .collect();
        result.evaluations = 2 * evaluated.len() as u64;
        result
    }
}

impl ComparisonJob {
    fn compare(
        &self,
        tick: u64,
        walls: &[Motion],
        blades: &BladeContacts,
        counts: &mut Comparison,
    ) {
        let blade = self.weapon.body();
        let mut first = Earliest::default();
        for (index, wall) in walls.iter().enumerate() {
            first.check(blade, wall, ContactPair::Wall(index));
        }
        for target in &self.targets {
            if let Some(other) = &target.blade {
                let pair = blade_pair(self.attacker, target.id);
                let contact = blades[&pair].get_or_init(|| {
                    blade
                        .may_overlap(other.body())
                        .then(|| first_contact(blade, other.body()))
                        .flatten()
                });
                if let Some(time) = contact {
                    first.include(time.clone(), ContactPair::Blade(target.id));
                }
            }
            if !target.overlaps(self.bounds.0, self.bounds.1) {
                continue;
            }
            counts.candidates += 1;
            for (index, part) in target.boxes().iter().enumerate() {
                first.check(blade, part, ContactPair::Body(target.id, index));
            }
        }
        counts.sweeps += 1;
        if first.agrees(self.contact.as_ref()) {
            return;
        }
        let cause = self.cause(&first, walls);
        let live = self.contact.as_ref();
        let relation = match (live, &first.time) {
            (None, _) => "shadow_only",
            (_, None) => "live_only",
            (Some(hit), Some(time)) => match time.cmp(&hit.time) {
                std::cmp::Ordering::Less => "earlier",
                std::cmp::Ordering::Equal => "equal",
                std::cmp::Ordering::Greater => "later",
            },
        };
        counts.disagreements += 1;
        *counts.causes.entry(cause).or_default() += 1;
        counts.differences.push_back(Difference {
            tick,
            attacker: self.attacker,
            live: live.map(|hit| {
                hit.target.map_or_else(
                    || format!("wall:{}", hit.label.trim_start_matches("Wall ")),
                    |id| format!("actor:{id}/body"),
                )
            }),
            shadow: first.pairs.iter().map(|pair| self.describe(pair)).collect(),
            live_time: live.map(|hit| hit.time.exact_value().sample()),
            shadow_time: first.time.map(|time| time.exact_value().sample()),
            relation,
            cause,
        });
    }

    fn describe(&self, pair: &ContactPair) -> String {
        match *pair {
            ContactPair::Wall(index) => format!("wall:{}", index + 1),
            ContactPair::Blade(id) => format!("blade:{id}"),
            ContactPair::Body(id, index) => {
                let target = self.targets.iter().find(|target| target.id == id).unwrap();
                let (name, box_index) = target
                    .kind
                    .map_or(("body", 0), |kind| skeleton::hitbox_name(kind, index));
                format!("actor:{id}/{name}[{box_index}]")
            }
        }
    }

    fn cause(&self, first: &Earliest, walls: &[Motion]) -> &'static str {
        if let [ContactPair::Body(actor, _), rest @ ..] = first.pairs.as_slice() {
            if !rest.is_empty()
                && rest
                    .iter()
                    .all(|pair| matches!(pair, ContactPair::Body(id, _) if id == actor))
            {
                return "same_actor_tie";
            }
        }
        if first.pairs.len() > 1 {
            return "tie";
        }
        if matches!(first.pairs.first(), Some(ContactPair::Blade(_))) {
            return "blade";
        }
        if matches!(first.pairs.first(), Some(ContactPair::Wall(_)))
            && self
                .contact
                .as_ref()
                .is_some_and(|hit| hit.target.is_none())
        {
            return "terrain";
        }
        // Isolate translation/turning by replaying the same sweep with
        // whole-body boxes moving from the captured start to end pose.
        let mut moving = Earliest::default();
        for (index, wall) in walls.iter().enumerate() {
            moving.check(self.weapon.body(), wall, ContactPair::Wall(index));
        }
        for target in self
            .targets
            .iter()
            .filter(|target| target.overlaps(self.bounds.0, self.bounds.1))
        {
            moving.check(
                self.weapon.body(),
                &target.moving_body(),
                ContactPair::Body(target.id, 0),
            );
        }
        if moving.agrees(self.contact.as_ref()) {
            "body_part"
        } else if moving.time == first.time
            && moving.pairs.len() == first.pairs.len()
            && moving
                .pairs
                .iter()
                .zip(&first.pairs)
                .all(|(a, b)| match (a, b) {
                    (ContactPair::Body(left, _), ContactPair::Body(right, _)) => left == right,
                    _ => a == b,
                })
        {
            "moving_body"
        } else {
            "moving_body_and_part"
        }
    }
}

impl Earliest {
    fn agrees(&self, live: Option<&Contact>) -> bool {
        match (live, &self.time, self.pairs.as_slice()) {
            (None, None, []) => true,
            (Some(hit), Some(time), [pair]) if hit.time == *time => match pair {
                ContactPair::Wall(index) => {
                    hit.target.is_none() && hit.label == format!("Wall {}", index + 1)
                }
                ContactPair::Body(actor, _) => hit.target == Some(*actor),
                ContactPair::Blade(_) => false,
            },
            _ => false,
        }
    }
}

impl SweepJob {
    fn solve(mut self, walls: &[Hitbox]) -> SolvedSweep {
        let start = Instant::now();
        let mut comparison = None;
        let result = self.weapon.and_then(|weapon| {
            let result =
                self.stroke
                    .advance(self.position, &self.step, &weapon, walls, &self.targets)?;
            let bounds = self.step.swept_bounds();
            self.targets
                .retain(|target| target.blade.is_some() || target.overlaps(bounds.0, bounds.1));
            comparison = Some(ComparisonJob {
                attacker: self.attacker,
                bounds,
                weapon,
                targets: self.targets,
                contact: result.1.clone(),
            });
            Ok(result)
        });
        SolvedSweep {
            attacker: self.attacker,
            stroke: self.stroke,
            result,
            comparison,
            solve_ms: start.elapsed().as_secs_f64() * 1000.,
        }
    }
}

// Each worker uses the same tick's geometry. Join in actor order so worker
// scheduling cannot change the order in which the server applies the results.
fn solve_sweeps(jobs: Vec<SweepJob>, walls: &[Hitbox]) -> Vec<SolvedSweep> {
    if jobs.len() <= 1 {
        return jobs.into_iter().map(|job| job.solve(walls)).collect();
    }
    std::thread::scope(|scope| {
        let workers: Vec<_> = jobs
            .into_iter()
            .map(|job| scope.spawn(|| job.solve(walls)))
            .collect();
        workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect()
    })
}

impl Stroke {
    fn next_step(&self, position: [f32; 2]) -> SlashStep {
        let profile = sweep(self.strike.weapon);
        let index = self.piece;
        let piece = &profile.pieces[index];
        let begin = if index == 0 {
            0.
        } else {
            profile.pieces[index - 1].end
        };
        let (from, to) = if let Some(turnaround) = &self.returning {
            (turnaround.clone(), profile.pose(self.aim, position, begin))
        } else {
            (
                profile.pose(self.aim, self.origin, begin),
                profile.pose(self.aim, position, piece.end),
            )
        };
        SlashStep {
            profile,
            piece,
            aim: self.aim,
            begin,
            from,
            to,
        }
    }

    fn advance(
        &mut self,
        position: [f32; 2],
        step: &SlashStep,
        weapon: &WeaponMotion,
        walls: &[Hitbox],
        targets: &[Arc<SweepTarget>],
    ) -> Result<(Frame, Option<Contact>), &'static str> {
        let objects = step.nearby_objects(walls, targets);
        let contact = super::physics::first_box_contact(
            weapon.body(),
            objects.map(|(id, object)| ((id, object), object.motion())),
        );
        let contact = contact.map(|(time, (target, object))| Contact {
            time,
            target,
            label: object.label.clone(),
        });
        let returning = contact.is_some() || self.piece + 1 == step.profile.pieces.len();
        let phase = if returning { "Contact" } else { "Swing" };
        let end = Time::at(1.into());
        let time = contact.as_ref().map_or(&end, |hit| &hit.time);
        // Convert the fraction of this tick to progress along the whole arc.
        let progress = step.begin + (step.piece.end - step.begin) * time.exact_value().sample();
        let frame = step.sample_frame(weapon, time, phase, progress)?;
        self.origin = position;
        if returning {
            self.returning = Some(weapon.body().pose(&time.exact_value()));
        } else {
            self.piece += 1;
        }
        Ok((frame, contact))
    }
}

impl Instance {
    fn walls(&self) -> Vec<Hitbox> {
        self.map
            .obstacles
            .iter()
            .enumerate()
            .map(|(i, obstacle)| {
                let [x, z] = obstacle.rect.min.map(f64::from);
                let [a, b] = obstacle.rect.max.map(f64::from);
                let height = obstacle.height as f64;
                Hitbox::block(
                    [(x + a) / 2., height / 2., (z + b) / 2.],
                    [(a - x) / 2., height / 2., (b - z) / 2.],
                    format!("Wall {}", i + 1),
                )
            })
            .collect()
    }

    fn default_aim(&self, id: u32, profile: &Sweep) -> Slash {
        let entity = &self.entities[&id];
        let body = entity.body();
        let yaw = body.yaw;
        let height = self
            .entities
            .iter()
            .filter_map(|(&other, target)| {
                if other == id
                    || target.body().combat.health.hp == 0
                    || !entity.can_target(target.as_ref())
                {
                    return None;
                }
                let delta = sub(target.body().position, body.position);
                let depth = dot(delta, forward(yaw));
                if depth <= 0.
                    || !self
                        .map
                        .clear_path(body.position, target.body().position, 0.)
                {
                    return None;
                }
                let angle = dot(delta, right(yaw)).abs().atan2(depth);
                Some((
                    angle,
                    delta[0].hypot(delta[1]),
                    target.body().shape.height * 0.5,
                ))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
            .map_or(1.2, |(_, _, height)| {
                height.clamp(profile.minimum_height(), SHOULDER + 0.4)
            });
        Slash { yaw, height }
    }

    pub(super) fn start_slash(&mut self, id: u32, aim: Option<Slash>, strike: Strike) {
        let profile = sweep(strike.weapon);
        let aim = aim.unwrap_or_else(|| self.default_aim(id, profile));
        if !aim.reachable(strike.weapon) {
            return;
        }
        let body = self.entities.get_mut(&id).unwrap().body_mut();
        let combat = &mut body.combat;
        combat.animation = Some(crate::protocol::AttackAnimation {
            tick: self.tick + 1,
            kind: strike.name,
            yaw: aim.yaw,
            height: aim.height,
        });
        combat.report(self.tick, strike.name, "swing", None, 0);
        combat.weapon = WeaponState {
            stroke: Some(Stroke {
                strike,
                aim,
                started: self.tick,
                origin: body.position,
                piece: 0,
                returning: None,
            }),
            ..Default::default()
        };
        self.record_event(id, strike, self.tick + 1, "swing", None);
    }

    pub(super) fn advance_weapons(&mut self) {
        self.comparison.outgoing.clear();
        self.comparison.counts.revisions = 0;
        self.comparison.collect();
        let jobs = self.prepare_sweeps();
        if jobs.is_empty() {
            return;
        }
        let walls = self.walls();
        let mut results = solve_sweeps(jobs, &walls);
        let comparisons = results
            .iter_mut()
            .filter_map(|sweep| sweep.comparison.take())
            .collect();
        self.comparison.submit(self.tick, walls, comparisons);
        let mut hits: Vec<_> = results
            .into_iter()
            .filter_map(|sweep| self.apply_sweep(sweep))
            .collect();
        hits.sort_by(|a, b| a.time.cmp(&b.time));
        for group in hits.chunk_by(|a, b| a.time == b.time) {
            self.resolve_melee_group(group);
        }
    }

    fn prepare_sweeps(&mut self) -> Vec<SweepJob> {
        let active: Vec<_> = self
            .entities
            .iter()
            .filter_map(|(&id, entity)| entity.body().combat.weapon.active().then_some(id))
            .collect();
        let mut jobs = Vec::new();
        let mut blades = BTreeMap::new();
        for attacker in active {
            let body = self.entities.get_mut(&attacker).unwrap().body_mut();
            let position = body.position;
            let Some(stroke) = body.combat.weapon.prepare_sweep(
                self.tick,
                position,
                &self.map,
                &mut self.comparison.counts,
            ) else {
                continue;
            };
            let step = stroke.next_step(position);
            let weapon = step.compute_hitbox().map(Arc::new);
            if let Ok(weapon) = &weapon {
                blades.insert(attacker, Arc::clone(weapon));
            }
            jobs.push(SweepJob {
                attacker,
                position,
                stroke,
                step,
                weapon,
                targets: Vec::new(),
            });
        }
        let mut targets = BTreeMap::new();
        for job in &mut jobs {
            job.targets = self.melee_targets(job.attacker, &blades, &mut targets);
        }
        jobs
    }

    fn melee_targets(
        &self,
        id: u32,
        blades: &BTreeMap<u32, Arc<WeaponMotion>>,
        targets: &mut BTreeMap<u32, Arc<SweepTarget>>,
    ) -> Vec<Arc<SweepTarget>> {
        let attacker = &self.entities[&id];
        self.entities
            .iter()
            .filter(|(&other, entity)| {
                let body = entity.body();
                other != id
                    && body.combat.health.hp > 0
                    && attacker.can_target(entity.as_ref())
                    && attacker.body().in_pasture(&self.map, body.position)
            })
            .map(|(&other, entity)| {
                targets
                    .entry(other)
                    .or_insert_with(|| {
                        Arc::new(SweepTarget::new(
                            other,
                            entity.kind(),
                            entity.body(),
                            blades.get(&other).cloned(),
                        ))
                    })
                    .clone()
            })
            .collect()
    }

    fn apply_sweep(&mut self, sweep: SolvedSweep) -> Option<MeleeHit> {
        let SolvedSweep {
            attacker,
            stroke,
            result,
            solve_ms,
            comparison: _,
        } = sweep;
        if matches!(&result, Ok((_, Some(contact))) if contact.time < Time::at(1.into())) {
            self.comparison.counts.revisions += 1;
        }
        let combat = &mut self.entities.get_mut(&attacker).unwrap().body_mut().combat;
        let strike = stroke.strike;
        let Ok((frame, contact)) = result else {
            combat.report(self.tick, strike.name, "blocked", None, 0);
            combat.weapon = Default::default();
            return None;
        };

        let state = &mut combat.weapon;
        state.solve_ms = Some(solve_ms);
        let returning = stroke.returning.is_some();
        let progress = frame.progress;
        let contact_position = frame.blade.center.map(|value| value as f32);
        state.stroke = Some(stroke);
        state.frame = Some(frame);
        if !returning {
            return None;
        }
        state.fraction = Some(progress);
        let Some(contact) = contact else {
            state.contact = Some("Clear".into());
            combat.report(self.tick, strike.name, "miss", None, 0);
            return None;
        };
        state.contact = Some(contact.label);
        if let Some(target) = contact.target {
            return Some(MeleeHit {
                time: contact.time,
                attacker,
                target,
                strike,
            });
        }
        combat.report(self.tick, strike.name, "blocked", None, 0);
        let event = self.record_event(attacker, strike, self.tick, "blocked", None);
        event.surface = Some(ImpactSurface::Obstacle);
        event.position = contact_position;
        None
    }

    fn resolve_melee_group(&mut self, hits: &[MeleeHit]) {
        // Decide every strike from the same pre-impact state. A lethal hit
        // cannot cancel a strike that connected at the same instant.
        let eligible: Vec<_> = hits
            .iter()
            .filter_map(|hit| {
                self.check_melee_hit(hit)
                    .map(|(direction, critical)| (hit, direction, critical))
            })
            .collect();
        let mut pushes = Vec::new();
        for (hit, direction, critical) in eligible {
            let MeleeHit {
                attacker,
                target,
                strike,
                ..
            } = *hit;
            if self.entities[&target].body().combat.health.hp == 0 {
                continue;
            }
            let amount = self.resolve_hit(attacker, target, strike.damage, critical, 1);
            let event = self.record_event(attacker, strike, self.tick, "hit", Some(target));
            event.amount = amount;
            event.critical = critical;
            if amount > 0 {
                pushes.push((target, direction, strike.push));
            }
            let combat = &mut self.entities.get_mut(&attacker).unwrap().body_mut().combat;
            combat.report(self.tick, strike.name, "hit", Some(target), amount);
            if let Some(action) = &mut combat.last_action {
                action.damage_type = Some(strike.damage.kind);
                action.critical = critical;
            }
        }
        for (target, direction, distance) in pushes {
            self.knockback(target, direction, distance);
        }
    }

    fn check_melee_hit(&mut self, hit: &MeleeHit) -> Option<([f32; 2], bool)> {
        let MeleeHit {
            attacker,
            target,
            strike,
            ..
        } = *hit;
        let entity = &self.entities[&target];
        let source = self.entities[&attacker].body();
        let victim = entity.body();
        if victim.combat.health.hp == 0 || source.combat.health.hp == 0 {
            return None;
        }
        let blocked = if source.team.is_some() && source.team == victim.team {
            Some("blocked")
        } else if !entity.kind().practice()
            && (self.map.safe(source.position) || self.map.safe(victim.position))
        {
            Some("protected")
        } else {
            None
        };
        if let Some(reason) = blocked {
            let combat = &mut self.entities.get_mut(&attacker).unwrap().body_mut().combat;
            combat.report(self.tick, strike.name, reason, Some(target), 0);
            self.record_event(attacker, strike, self.tick, reason, Some(target));
            return None;
        }

        let direction = sub(victim.position, source.position);
        let critical = dot(direction, forward(victim.yaw)) > 0.
            || rand::random_range(0..100)
                < source.derived().map_or(0, |stats| stats.critical_percent);
        Some((direction, critical))
    }

    pub(super) fn physics_debug(&self) -> PhysicsDebug {
        PhysicsDebug {
            walls: self.walls(),
            comparison: self.comparison.counts.clone(),
            outgoing: self.comparison.outgoing.clone(),
            actors: self
                .entities
                .iter()
                .filter(|(_, e)| e.body().combat.health.hp > 0)
                .map(|(&id, e)| {
                    let body = e.body();
                    let state = &body.combat.weapon;
                    ActorDebug {
                        id,
                        body: actor_box(body),
                        frame: state.frame.clone().or_else(|| ready_pose(body)),
                        solving: state
                            .stroke
                            .as_ref()
                            .is_some_and(|s| s.started + 1 == self.tick),
                        contact: state.contact.clone(),
                        fraction: state.fraction,
                        solve_ms: state.solve_ms,
                    }
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Input;
    use heavens_physics::first_entry;
    use std::time::Duration;

    fn diagnostic_job(attacker: u32, targets: Vec<Arc<SweepTarget>>) -> ComparisonJob {
        let point = vector([0., 1., 0.]);
        let weapon = WeaponMotion::new(Motion::segment(point.clone(), point), vector([0.; 3]));
        ComparisonJob {
            attacker,
            weapon: Arc::new(weapon),
            bounds: ([0.; 2], [0.; 2]),
            targets,
            contact: None,
        }
    }

    #[test]
    fn busy_queue_drains_in_tick_order_without_advancing_gameplay() {
        let mut comparisons = Comparisons::default();
        comparisons.counts.revisions = 3;
        for tick in 1..=16 {
            comparisons.outgoing.clear();
            comparisons.submit(tick, vec![], vec![diagnostic_job(7, vec![])]);
        }
        assert_eq!(comparisons.counts.pending, 16);
        let deadline = Instant::now() + Duration::from_secs(5);
        while comparisons.pending() {
            assert!(Instant::now() < deadline, "pending comparisons stalled");
            if !comparisons.collect() {
                std::thread::yield_now();
            }
        }
        let counts = &comparisons.counts;
        assert_eq!(counts.tick, 16);
        assert_eq!(counts.submitted, counts.completed);
        assert_eq!(counts.sweeps, 16);
        assert_eq!(counts.skipped, 0);
        assert_eq!(counts.failed, 0);
        assert_eq!(counts.revisions, 3);
        assert_eq!(comparisons.outgoing, [7]);
        assert!(!comparisons.collect());
    }

    #[test]
    fn a_moving_body_can_cross_a_blade_before_the_live_end_pose() {
        let target = Arc::new(SweepTarget {
            id: 8,
            blade: None,
            boxes: OnceLock::new(),
            body: Hitbox::block([1., 1., 0.], [0.25, 1., 0.25], "actor".into()),
            kind: None,
            start: skeleton::Input {
                root: [-1., 0., 0.],
                ..Default::default()
            },
            end: skeleton::Input {
                root: [1., 0., 0.],
                ..Default::default()
            },
        });
        let batch = ComparisonBatch {
            tick: 20,
            walls: vec![],
            jobs: vec![diagnostic_job(7, vec![target])],
        };
        let result = batch.compare();
        assert_eq!(result.disagreements, 1);
        let difference = &result.differences[0];
        assert_eq!(difference.tick, 20);
        assert_eq!(difference.attacker, 7);
        assert_eq!(difference.live, None);
        assert_eq!(difference.shadow, ["actor:8/body[0]"]);
        assert_eq!(difference.shadow_time, Some(0.375));
        assert_eq!(difference.relation, "shadow_only");
        assert_eq!(difference.cause, "moving_body");
    }

    #[test]
    fn comparison_reuses_skeleton_poses_across_attacking_actors() {
        let target = Arc::new(SweepTarget {
            id: 8,
            blade: None,
            boxes: OnceLock::new(),
            body: Hitbox::block([0., 0.89, 0.], [0.29, 0.89, 0.29], "actor".into()),
            kind: Some(skeleton::Kind::Adventurer),
            start: Default::default(),
            end: Default::default(),
        });
        let batch = ComparisonBatch {
            tick: 21,
            walls: vec![],
            jobs: vec![
                diagnostic_job(1, vec![target.clone()]),
                diagnostic_job(2, vec![target]),
            ],
        };
        let result = batch.compare();
        assert_eq!(result.candidates, 2);
        assert_eq!(result.evaluations, 2);
        assert_eq!(result.sweeps, 2);
        assert_eq!(result.disagreements, 2);
        assert_eq!(result.differences[0].shadow, ["actor:8/torso[0]"]);
        assert_eq!(result.differences[1].attacker, 2);
    }

    #[test]
    fn shadow_contacts_preserve_earliest_ties_and_reject_distant_actors() {
        let blade = Motion::segment(vector([0., 0., 0.]), vector([4., 0., 0.]));
        let wall = Hitbox::block([2., 0., 0.], [0.5; 3], "wall".into()).motion();
        let mut group = Earliest::default();
        group.check(&blade, &wall, ContactPair::Wall(0));
        group.check(&blade, &wall, ContactPair::Body(7, 3));
        group.check(&blade, &wall, ContactPair::Body(7, 4));
        group.check(&blade, &wall, ContactPair::Blade(7));
        assert_eq!(
            group.pairs,
            [
                ContactPair::Wall(0),
                ContactPair::Body(7, 3),
                ContactPair::Body(7, 4),
                ContactPair::Blade(7)
            ]
        );
        assert_eq!(group.time.unwrap().exact_value().sample(), 0.375);

        let mut target = SweepTarget {
            id: 7,
            blade: None,
            boxes: OnceLock::new(),
            body: Hitbox::block([9., 0., 0.], [0.3; 3], "actor".into()),
            kind: Some(skeleton::Kind::Adventurer),
            start: skeleton::Input {
                root: [9., 0., 0.],
                ..Default::default()
            },
            end: skeleton::Input {
                root: [10., 0., 0.],
                ..Default::default()
            },
        };
        assert!(!target.overlaps([0., -1.], [4., 1.]));
        target.start.root[0] = 4.;
        assert!(target.overlaps([0., -1.], [4., 1.]));
    }

    #[test]
    fn walking_during_return_keeps_the_blade_out_of_terrain() {
        let definition =
            serde_json::from_str(include_str!("../../../resources/instances/physics.json"))
                .unwrap();
        let mut world = Instance::new(
            definition,
            include_bytes!("../../../resources/maps/physics/physics.json"),
        )
        .unwrap();
        let attacker = world
            .create(
                serde_json::from_value(serde_json::json!({
                    "item": "adventurer", "alias": "hero", "position": [0.5, 0.25]
                }))
                .unwrap(),
                false,
            )
            .unwrap();
        let slash = Slash {
            yaw: 0.,
            height: 1.2,
        };
        world.act(
            attacker,
            Input::Attack(crate::world::orders::Attack::Melee(Some(slash))),
        );
        for _ in 0..7 {
            world.step();
        }
        let weapon = &world.entities[&attacker].body().combat.weapon;
        assert_eq!(weapon.contact.as_deref(), Some("Clear"));

        world.act(attacker, Input::Move(1., 0.));
        for _ in 0..2 {
            world.step();
            let weapon = &world.entities[&attacker].body().combat.weapon;
            let frame = weapon.frame.as_ref().unwrap();
            assert_eq!(frame.phase, "Return");
            // A stationary box may touch a wall, but starting inside it is an error.
            for wall in world.walls() {
                assert!(
                    first_entry(&frame.blade.motion(), &wall.motion()).is_ok(),
                    "blade inside {} at tick {}",
                    wall.label,
                    world.tick
                );
            }
        }
    }
}
