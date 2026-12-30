use super::{
    combat::Strike,
    entity::Body,
    rpg::Gear,
    shape::{dot, forward, right, sub},
    Instance, Map, TICK_HZ,
};
use heavens_physics::{
    first_contact, skeleton, Arm, Motion, Pose, Scalar, Time, Vector, WeaponMotion, WeaponPose,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, OnceLock};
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
    contacts: ContactStats,
}

#[derive(Clone, Default, Debug, Serialize)]
pub(super) struct ContactStats {
    sweeps: usize,
    candidates: usize,
    evaluations: usize,
    revisions: usize,
    clashes: usize,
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
    returning: Option<ReturnPath>,
}

struct ReturnPath {
    pose: Pose,
    // Position on the arc in ticks, including the fraction at contact.
    phase: Scalar,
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
        stats: &mut ContactStats,
    ) -> Option<Stroke> {
        let stroke = self.stroke.as_mut()?;
        if stroke.started + 1 == tick {
            stroke.origin = position;
            return None;
        }
        if stroke.returning.is_some() {
            self.advance_return(position, map, stats, &Scalar::from(1));
            return None;
        }
        self.stroke.take()
    }

    pub(super) fn allows_movement(&self, map: &Map, position: [f32; 2]) -> bool {
        self.stroke.as_ref().is_none_or(|stroke| {
            stroke.returning.is_none()
                || stroke.return_motion(position, &1.into(), map).is_some()
                || stroke.return_motion(position, &0.into(), map).is_some()
        })
    }

    fn advance_return(
        &mut self,
        position: [f32; 2],
        map: &Map,
        stats: &mut ContactStats,
        duration: &Scalar,
    ) -> bool {
        let stroke = self.stroke.as_mut().unwrap();
        let Some((path, frame)) = stroke.return_motion(position, duration, map) else {
            // Rotation alone can be blocked. Hold the last clear pose until
            // the actor moves away and the next part of the arc fits again.
            let shifted = self.shift_return(position, map);
            if let Some(frame) = &mut self.frame {
                if !self.held {
                    stats.revisions += 1;
                }
                self.held = true;
                frame.phase = "Return";
            }
            return shifted;
        };
        self.held = false;
        if path.phase == Scalar::from(0) {
            self.stroke = None;
            self.frame = None;
            return true;
        }
        self.frame = Some(frame);
        stroke.returning = Some(path);
        true
    }

    // A push after the weapon phase changes only the shoulder. Keep the
    // current angle and re-anchor the frame without spending another tick.
    pub(super) fn shift_return(&mut self, position: [f32; 2], map: &Map) -> bool {
        let Some(stroke) = self.stroke.as_mut() else {
            return true;
        };
        if stroke.returning.is_none() {
            return true;
        }
        let Some((path, frame)) = stroke.return_motion(position, &0.into(), map) else {
            return false;
        };
        stroke.returning = Some(path);
        self.frame = Some(frame);
        true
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
    if !body.parts.can_attack() || character.change.is_some() || character.equipment.bow().is_some()
    {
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
    attached: Vec<bool>,
    ready: bool,
    boxes: OnceLock<Vec<Motion>>,
}

impl SweepTarget {
    fn new(id: u32, body: &Body, blade: Option<Arc<WeaponMotion>>) -> Self {
        let end = body.skeleton_input();
        let kind = body.parts.kind();
        Self {
            id,
            body: actor_box(body),
            kind,
            start: body.motion_start.unwrap_or(end),
            end,
            blade,
            attached: kind.map_or_else(Vec::new, |kind| {
                (0..skeleton::parts(kind).len())
                    .map(|i| body.parts.attached(i))
                    .collect()
            }),
            ready: body.parts.can_attack(),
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
                } else if self.ready {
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

impl SweepTarget {
    // A removable part can disappear before a later stroke reaches it.
    // Keep later contacts with other parts of the same actor available.
    fn contacts(&self, moving: &Motion) -> Vec<(Time, Option<usize>)> {
        let mut contacts = Vec::new();
        for (index, shape) in self.boxes().iter().enumerate() {
            let part = self.kind.map(|kind| skeleton::hitbox_part(kind, index).0);
            if part.is_some_and(|i| !self.attached[i]) || !moving.may_overlap(shape) {
                continue;
            }
            if let Some(time) = first_contact(moving, shape) {
                contacts.push((time, part));
            }
        }
        contacts.sort_by(|a, b| a.0.cmp(&b.0));
        contacts
    }

    fn contact(&self, moving: &Motion) -> Option<(Time, Vec<usize>)> {
        let contacts = self.contacts(moving);
        let first = &contacts.first()?.0;
        let mut parts = Vec::new();
        for (_, part) in contacts.iter().take_while(|(time, _)| time == first) {
            if let Some(index) = part {
                if !parts.contains(index) {
                    parts.push(*index);
                }
            }
        }
        Some((first.clone(), parts))
    }
}

/// A projectile or a lunge uses the same moving part geometry as a blade.
pub(super) fn attack_contact(moving: &Motion, body: &Body) -> Option<(Time, Vec<usize>)> {
    let target = SweepTarget::new(0, body, None);
    let bounds = moving.bounds();
    let min = [bounds[0].0, bounds[2].0];
    let max = [bounds[0].1, bounds[2].1];
    if !target.overlaps(min, max) {
        return None;
    }
    target.contact(moving)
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

    fn compute_hitbox(&self) -> Result<WeaponMotion, &'static str> {
        self.profile
            .motion(self.aim, self.from.clone(), self.to.clone())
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

    fn motion(&self, aim: Slash, from: Pose, to: Pose) -> Result<WeaponMotion, &'static str> {
        // The shoulder is the pivot. The blade extends from the grip along local -Z.
        let grip = self.grip_offset(aim);
        let center = [0., grip[1], grip[2] - self.half[2]];
        let blade = Motion::new(vector(self.half), vector(center), from, to)?;
        Ok(WeaponMotion::new(blade, vector(grip)))
    }

    fn pose(&self, aim: Slash, position: [f32; 2], t: f64) -> Pose {
        self.pose_at(aim, position, &Scalar::from_sample(t).unwrap())
    }

    fn pose_at(&self, aim: Slash, position: [f32; 2], t: &Scalar) -> Pose {
        let start = slash_rotation(aim.yaw, -1);
        let end = slash_rotation(aim.yaw, 1);
        let mut rotation = std::array::from_fn(|i| &start[i] + &(&(&end[i] - &start[i]) * t));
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

struct MeleeHit {
    attacker: u32,
    target: u32,
    strike: Strike,
    parts: Vec<usize>,
}

struct SweepJob {
    attacker: u32,
    position: [f32; 2],
    stroke: Stroke,
    step: SlashStep,
    weapon: Arc<WeaponMotion>,
    targets: Vec<Arc<SweepTarget>>,
}

enum Contact {
    Wall(usize),
    Blade(u32),
    Body(u32, Vec<usize>),
}

// Each pair is evaluated once. Keep later candidates until we know which
// blades are still swinging and which targets are alive at that instant.
struct SolvedSweep {
    job: SweepJob,
    solve_ms: f64,
    events: Vec<(Time, Contact)>,
    candidates: usize,
}

impl SweepJob {
    fn solve(self, walls: &[Motion]) -> SolvedSweep {
        let start = Instant::now();
        let blade = self.weapon.body();
        let (min, max) = self.step.swept_bounds();
        let mut events = Vec::new();
        let mut candidates = 0;
        for (index, wall) in walls.iter().enumerate() {
            if blade.may_overlap(wall) {
                if let Some(time) = first_contact(blade, wall) {
                    events.push((time, Contact::Wall(index)));
                }
            }
        }
        for target in &self.targets {
            if self.attacker < target.id {
                if let Some(other) = &target.blade {
                    if blade.may_overlap(other.body()) {
                        if let Some(time) = first_contact(blade, other.body()) {
                            events.push((time, Contact::Blade(target.id)));
                        }
                    }
                }
            }
            if target.overlaps(min, max) {
                candidates += 1;
                for (time, part) in target.contacts(blade) {
                    events.push((time, Contact::Body(target.id, part.into_iter().collect())));
                }
            }
        }
        SolvedSweep {
            job: self,
            solve_ms: start.elapsed().as_secs_f64() * 1000.,
            events,
            candidates,
        }
    }
}

fn solve_sweeps(jobs: Vec<SweepJob>, walls: &[Motion]) -> Vec<SolvedSweep> {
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
    // Returns use the same timed arc as the outward stroke. Their only
    // constraints are solid map geometry and the current shoulder position.
    fn return_motion(
        &self,
        position: [f32; 2],
        duration: &Scalar,
        map: &Map,
    ) -> Option<(ReturnPath, Frame)> {
        let current = self.returning.as_ref()?;
        let profile = sweep(self.strike.weapon);
        let phase = (&current.phase - duration).max(0.into());
        let index = (phase.sample() as usize).min(profile.pieces.len() - 1);
        let begin = if index == 0 {
            0.
        } else {
            profile.pieces[index - 1].end
        };
        let end = profile.pieces[index].end;
        let fraction = &phase - &Scalar::from(index as i64);
        let start = Scalar::from_sample(begin).unwrap();
        let span = &Scalar::from_sample(end).unwrap() - &start;
        let progress = &start + &(&span * &fraction);
        let mut pose = profile.pose_at(self.aim, position, &progress);
        if duration == &Scalar::from(0) {
            pose.rotation = current.pose.rotation.clone();
        }
        let weapon = profile
            .motion(self.aim, current.pose.clone(), pose.clone())
            .ok()?;
        if !super::physics::clear_terrain(weapon.body(), map) {
            return None;
        }
        let (pivot, blade) = weapon.sample_world(&Time::at(1.into())).ok()?;
        let frame = profile
            .frame(
                "Return",
                progress.sample(),
                pivot.map(|p| p.sample()),
                blade,
            )
            .ok()?;
        Some((ReturnPath { pose, phase }, frame))
    }

    fn next_step(&self, position: [f32; 2]) -> SlashStep {
        let profile = sweep(self.strike.weapon);
        let index = self.piece;
        let piece = &profile.pieces[index];
        let begin = if index == 0 {
            0.
        } else {
            profile.pieces[index - 1].end
        };
        let from = profile.pose(self.aim, self.origin, begin);
        let to = profile.pose(self.aim, position, piece.end);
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
        contact: Option<&Time>,
    ) -> Result<Frame, &'static str> {
        let returning = contact.is_some() || self.piece + 1 == step.profile.pieces.len();
        let phase = if returning { "Contact" } else { "Swing" };
        let end = Time::at(1.into());
        let time = contact.unwrap_or(&end);
        // Convert the fraction of this tick to progress along the whole arc.
        let progress = step.begin + (step.piece.end - step.begin) * time.exact_value().sample();
        let frame = step.sample_frame(weapon, time, phase, progress)?;
        self.origin = position;
        if returning {
            let fraction = time.exact_value();
            self.returning = Some(ReturnPath {
                pose: weapon.body().pose(&fraction),
                phase: &Scalar::from(self.piece as i64) + &fraction,
            });
        } else {
            self.piece += 1;
        }
        Ok(frame)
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
    }

    pub(super) fn advance_weapons(&mut self) {
        self.outgoing.clear();
        self.contacts = ContactStats::default();
        let jobs = self.prepare_sweeps();
        if jobs.is_empty() {
            return;
        }
        let walls: Vec<_> = self
            .walls()
            .iter()
            .map(Hitbox::motion)
            .chain(super::physics::weapon_limits(&self.map))
            .collect();
        let mut active = BTreeMap::new();
        let mut timeline = Vec::new();
        let mut evaluated = std::collections::BTreeSet::new();
        for mut sweep in solve_sweeps(jobs, &walls) {
            let attacker = sweep.job.attacker;
            self.outgoing.push(attacker);
            self.contacts.candidates += sweep.candidates;
            for target in &sweep.job.targets {
                if target.kind.is_some() && target.boxes.get().is_some() {
                    evaluated.insert(target.id);
                }
            }
            for (time, contact) in sweep.events.drain(..) {
                timeline.push((time, attacker, contact));
            }
            active.insert(attacker, sweep);
        }
        self.contacts.evaluations = 2 * evaluated.len();
        self.contacts.sweeps = active.len();

        timeline.sort_by(|a, b| a.0.cmp(&b.0));
        for events in timeline.chunk_by(|a, b| a.0 == b.0) {
            let time = &events[0].0;
            // Resolve the whole group before consuming any stroke. A clash
            // requires two live blades at this instant, even if an earlier
            // proposed collision involved a blade that has since stopped.
            let mut contacts: BTreeMap<u32, Vec<Contact>> = BTreeMap::new();
            for (_, attacker, event) in events {
                if !active.contains_key(attacker) {
                    continue;
                }
                match event {
                    Contact::Blade(other) if active.contains_key(other) => {
                        contacts
                            .entry(*other)
                            .or_default()
                            .push(Contact::Blade(*attacker));
                        contacts
                            .entry(*attacker)
                            .or_default()
                            .push(Contact::Blade(*other));
                        self.contacts.clashes += 1;
                    }
                    Contact::Blade(_) => {}
                    Contact::Body(target, parts) => {
                        let body = self.entities[target].body();
                        if body.combat.health.hp == 0
                            || parts.iter().any(|&part| !body.parts.attached(part))
                        {
                            continue;
                        }
                        let group = contacts.entry(*attacker).or_default();
                        if let Some(Contact::Body(_, existing)) = group
                            .iter_mut()
                            .find(|c| matches!(c, Contact::Body(id, _) if id == target))
                        {
                            for &part in parts {
                                if !existing.contains(&part) {
                                    existing.push(part);
                                }
                            }
                        } else {
                            group.push(Contact::Body(*target, parts.clone()));
                        }
                    }
                    Contact::Wall(index) => contacts
                        .entry(*attacker)
                        .or_default()
                        .push(Contact::Wall(*index)),
                }
            }
            let mut hits = Vec::new();
            for (id, contacts) in contacts {
                let sweep = active.remove(&id).unwrap();
                self.apply_sweep(sweep, Some(time), contacts, &mut hits);
            }
            self.resolve_melee_group(&hits);
            active.retain(|&id, _| {
                let body = self.entities[&id].body();
                body.combat.health.hp > 0 && body.parts.can_attack()
            });
        }
        for sweep in active.into_values() {
            self.apply_sweep(sweep, None, Vec::new(), &mut Vec::new());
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
                &mut self.contacts,
            ) else {
                continue;
            };
            let step = stroke.next_step(position);
            let Ok(weapon) = step.compute_hitbox().map(Arc::new) else {
                body.combat
                    .report(self.tick, stroke.strike.name, "blocked", None, 0);
                body.combat.weapon = Default::default();
                continue;
            };
            // A slash whose initial pose already penetrates terrain cannot
            // start a legal return. Reject it before publishing an active blade.
            if stroke.piece == 0 {
                let start = step
                    .profile
                    .motion(step.aim, step.from.clone(), step.from.clone());
                if !start
                    .is_ok_and(|weapon| super::physics::clear_terrain(weapon.body(), &self.map))
                {
                    body.combat
                        .report(self.tick, stroke.strike.name, "blocked", None, 0);
                    body.combat.weapon = Default::default();
                    continue;
                }
            }
            blades.insert(attacker, Arc::clone(&weapon));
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
                            entity.body(),
                            blades.get(&other).cloned(),
                        ))
                    })
                    .clone()
            })
            .collect()
    }

    fn apply_sweep(
        &mut self,
        sweep: SolvedSweep,
        time: Option<&Time>,
        contacts: Vec<Contact>,
        hits: &mut Vec<MeleeHit>,
    ) {
        let SweepJob {
            attacker,
            mut stroke,
            position,
            step,
            weapon,
            ..
        } = sweep.job;
        if time.is_some_and(|time| *time < Time::at(1.into())) {
            self.contacts.revisions += 1;
        }
        let combat = &mut self.entities.get_mut(&attacker).unwrap().body_mut().combat;
        let strike = stroke.strike;
        let origin = stroke.origin;
        let Ok(frame) = stroke.advance(position, &step, &weapon, time) else {
            combat.report(self.tick, strike.name, "blocked", None, 0);
            combat.weapon = Default::default();
            return;
        };
        let state = &mut combat.weapon;
        state.solve_ms = Some(sweep.solve_ms);
        let returning = stroke.returning.is_some();
        let progress = frame.progress;
        state.stroke = Some(stroke);
        state.frame = Some(frame);
        if !returning {
            return;
        }
        state.fraction = Some(progress);
        if let Some(time) = time {
            let remaining = &Scalar::from(1) - &time.exact_value();
            if remaining > Scalar::from(0)
                && !state.advance_return(position, &self.map, &mut self.contacts, &remaining)
            {
                // Neither the returning nor the held blade fits at the
                // requested shoulder. Stop the remaining movement at impact.
                let fraction = time.exact_value().sample();
                let impact = std::array::from_fn(|axis| {
                    let start = f64::from(origin[axis]);
                    (start + (f64::from(position[axis]) - start) * fraction) as f32
                });
                self.clip_shoulder(attacker, impact);
            }
        }
        let combat = &mut self.entities.get_mut(&attacker).unwrap().body_mut().combat;
        let state = &mut combat.weapon;
        if contacts.is_empty() {
            state.contact = Some("Clear".into());
            combat.report(self.tick, strike.name, "miss", None, 0);
            return;
        }
        // Terrain and blades take priority over simultaneous body hits.
        if let Some(label) = contacts.iter().find_map(|contact| match contact {
            Contact::Wall(index) => Some(format!("Wall {}", index + 1)),
            Contact::Blade(other) => Some(format!("Blade {other}")),
            Contact::Body(..) => None,
        }) {
            state.contact = Some(label);
            combat.report(self.tick, strike.name, "blocked", None, 0);
            return;
        }
        for contact in contacts {
            if let Contact::Body(target, parts) = contact {
                state.contact = Some(format!("Actor {target}"));
                hits.push(MeleeHit {
                    attacker,
                    target,
                    strike,
                    parts,
                });
            }
        }
    }

    fn clip_shoulder(&mut self, id: u32, impact: [f32; 2]) {
        let body = self.entities[&id].body();
        let position = body.position;
        // Other actors may already have moved into the space behind us.
        // Only the movement collider checks those actors. The blade itself
        // never tests them on the return.
        let clear = body.can_occupy(&self.map, impact)
            && super::physics::clear_step(
                body.shape,
                body.yaw,
                position,
                impact,
                &self.map,
                &self.entities,
                Some(id),
            );
        let body = self.entities.get_mut(&id).unwrap().body_mut();
        if !clear {
            // A blocked shoulder cannot move back through a following actor.
            // Finish the stroke without leaving a detached blade in the world.
            body.combat.weapon.stroke = None;
            body.combat.weapon.frame = None;
            return;
        }
        body.position = impact;
        let correction = f64::from(super::entity::distance(position, impact));
        body.travel = (body.travel - correction).max(0.);
        body.travel_speed = (body.travel_speed - correction * f64::from(TICK_HZ)).max(0.);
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
            let (attacker, target, strike) = (hit.attacker, hit.target, hit.strike);
            let amount =
                self.resolve_part_hit(attacker, target, strike.damage, critical, 1, &hit.parts);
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
            contacts: self.contacts.clone(),
            outgoing: self.outgoing.clone(),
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
    #[test]
    fn moving_body_crosses_a_blade_before_the_end_pose() {
        let target = SweepTarget {
            id: 8,
            blade: None,
            attached: Vec::new(),
            ready: true,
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
        };
        let point = vector([0., 1., 0.]);
        let blade = Motion::segment(point.clone(), point);
        let (time, parts) = target.contact(&blade).unwrap();
        assert_eq!(time.exact_value().sample(), 0.375);
        assert!(parts.is_empty());
    }

    #[test]
    fn tied_boxes_only_damage_a_part_once() {
        let target = SweepTarget {
            id: 7,
            blade: None,
            attached: vec![true; 6],
            ready: true,
            boxes: OnceLock::new(),
            body: Hitbox::block([0., 1., 0.], [0.29, 0.89, 0.29], "actor".into()),
            kind: Some(skeleton::Kind::Adventurer),
            start: Default::default(),
            end: Default::default(),
        };
        let shape = target.body.motion();
        target.boxes.set(vec![shape.clone(); 5]).unwrap();
        let (time, parts) = target.contact(&shape).unwrap();
        assert_eq!(time, Time::at(0.into()));
        assert_eq!(parts, [0, 1, 2]);
    }

    fn duel() -> (Instance, u32, u32) {
        let definition =
            serde_json::from_str(include_str!("../../../resources/instances/physics.json"))
                .unwrap();
        let mut world = Instance::new(
            definition,
            include_bytes!("../../../resources/maps/physics/physics.json"),
        )
        .unwrap();
        let left = world.login().unwrap();
        let right = world.login().unwrap();
        world.entities.get_mut(&left).unwrap().body_mut().position = [-4., 1.];
        world.entities.get_mut(&right).unwrap().body_mut().position = [-4., -0.5];
        (world, left, right)
    }

    #[test]
    fn simultaneous_lethal_contacts_use_the_pre_impact_state() {
        let (mut world, first, second) = duel();
        for id in [first, second] {
            world
                .entities
                .get_mut(&id)
                .unwrap()
                .body_mut()
                .combat
                .health
                .hp = 1;
        }
        let strike = Strike::monster_melee();
        world.resolve_melee_group(&[
            MeleeHit {
                attacker: first,
                target: second,
                strike,
                parts: vec![2],
            },
            MeleeHit {
                attacker: second,
                target: first,
                strike,
                parts: vec![3],
            },
        ]);
        assert_eq!(world.hits.len(), 2);
        assert_eq!(world.hits[0].parts, ["left_arm"]);
        assert_eq!(world.hits[1].parts, ["right_arm"]);
        assert!([first, second]
            .iter()
            .all(|id| world.entities[id].body().combat.health.hp == 0));
    }

    #[test]
    fn simultaneous_hits_on_one_victim_damage_both_parts() {
        let (mut world, first, victim) = duel();
        let second = world.login().unwrap();
        world
            .entities
            .get_mut(&victim)
            .unwrap()
            .body_mut()
            .combat
            .health
            .hp = 1;
        let strike = Strike::monster_melee();
        world.resolve_melee_group(&[
            MeleeHit {
                attacker: first,
                target: victim,
                strike,
                parts: vec![2],
            },
            MeleeHit {
                attacker: second,
                target: victim,
                strike,
                parts: vec![3],
            },
        ]);
        assert_eq!(world.hits.len(), 2);
        assert_eq!(world.hits[0].amount + world.hits[1].amount, 1);
        let parts = world.entities[&victim].body().parts.snapshot(100);
        assert!(parts[2].hp < 40 && parts[3].hp < 40);
    }

    #[test]
    fn removed_leg_exposes_later_body_contact() {
        let mut target = SweepTarget {
            id: 8,
            blade: None,
            attached: vec![true; 7],
            ready: true,
            boxes: OnceLock::new(),
            body: Hitbox::block([0., 0.16, 0.], [0.21, 0.16, 0.38], "roach".into()),
            kind: Some(skeleton::Kind::Cockroach),
            start: Default::default(),
            end: Default::default(),
        };
        let path = Motion::segment(vector([-1., 0.1, -0.15]), vector([0., 0.1, -0.15]));
        let contacts = target.contacts(&path);
        assert_eq!(contacts[0].1, Some(1));
        assert!(contacts
            .iter()
            .any(|(time, part)| *part == Some(0) && *time > contacts[0].0));
        target.attached[1] = false;
        let (_, parts) = target.contact(&path).unwrap();
        assert_eq!(parts, [0]);
    }

    #[test]
    fn simultaneous_obstruction_blocks_body_damage() {
        for wall in [true, false] {
            let (mut world, first, second) = duel();
            world.act(
                first,
                Input::Attack(crate::world::orders::Attack::Melee(None)),
            );
            world.step();
            world.tick += 1;
            let sweep = world.prepare_sweeps().pop().unwrap().solve(&[]);
            let obstruction = if wall {
                Contact::Wall(0)
            } else {
                Contact::Blade(second)
            };
            let mut hits = Vec::new();
            world.apply_sweep(
                sweep,
                Some(&Time::at(Scalar::ratio(3, 4))),
                vec![Contact::Body(second, vec![2]), obstruction],
                &mut hits,
            );
            assert!(hits.is_empty());
            assert_eq!(world.entities[&second].body().combat.health.hp, 100);
            let state = &world.entities[&first].body().combat.weapon;
            let path = state.stroke.as_ref().unwrap().returning.as_ref().unwrap();
            assert_eq!(path.phase, Scalar::ratio(1, 2));
            assert!(state.frame.as_ref().unwrap().progress < state.fraction.unwrap());
        }
    }

    #[test]
    fn opposing_blades_reverse_without_damage() {
        let (mut world, first, second) = duel();
        world.entities.get_mut(&second).unwrap().body_mut().position = [-4., -1.];
        for (id, yaw) in [(first, 0.), (second, std::f32::consts::PI)] {
            let body = world.entities.get_mut(&id).unwrap().body_mut();
            body.character.as_mut().unwrap().equipment.right = Some(Gear::Sword);
            world.act(
                id,
                Input::Attack(crate::world::orders::Attack::Melee(Some(Slash {
                    yaw,
                    height: 1.2,
                }))),
            );
        }
        for _ in 0..7 {
            world.step();
            if world.contacts.clashes != 0 {
                break;
            }
        }
        assert_eq!(world.contacts.clashes, 1);
        assert!(world.hits.is_empty());
        for id in [first, second] {
            let weapon = &world.entities[&id].body().combat.weapon;
            assert!(weapon.stroke.as_ref().unwrap().returning.is_some());
            assert!(weapon.contact.as_ref().unwrap().starts_with("Blade "));
        }
        // The returning blades can pass through each other without another
        // clash or a second attack, even if a shoulder moves after contact.
        let frame = world.entities[&first]
            .body()
            .combat
            .weapon
            .frame
            .clone()
            .unwrap();
        world.knockback(first, [1., 0.], 0.25);
        let body = world.entities[&first].body();
        let shifted = body.combat.weapon.frame.as_ref().unwrap();
        assert_eq!(shifted.progress, frame.progress);
        assert_eq!(shifted.shoulder, shoulder(body.position, 0.));
        assert_ne!(shifted.shoulder, frame.shoulder);
        for _ in 0..6 {
            world.step();
            assert!(world.outgoing.is_empty());
            assert_eq!(world.contacts.clashes, 0);
            assert!(world.hits.is_empty());
        }
        assert!([first, second]
            .iter()
            .all(|id| !world.entities[id].body().combat.weapon.active()));
    }

    #[test]
    fn a_blade_starting_inside_the_floor_or_map_edge_cannot_get_stuck() {
        for (position, height) in [([-4., 1.], 0.), ([7.5, 1.], 1.2)] {
            let (mut world, attacker, _) = duel();
            let body = world.entities.get_mut(&attacker).unwrap().body_mut();
            body.position = position;
            body.character.as_mut().unwrap().equipment.right = Some(Gear::Sword);
            world.act(
                attacker,
                Input::Attack(crate::world::orders::Attack::Melee(Some(Slash {
                    yaw: 0.,
                    height,
                }))),
            );
            world.step();
            world.step();
            let combat = &world.entities[&attacker].body().combat;
            assert!(!combat.weapon.active());
            assert_eq!(combat.last_action.as_ref().unwrap().result, "blocked");
            assert!(world.hits.is_empty());
        }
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
