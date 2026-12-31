use super::{
    combat::Strike,
    entity::Body,
    rpg::Gear,
    shape::{dot, forward, right, sub},
    Instance, Map, TICK_HZ,
};
use crate::protocol::{ActionResult, ImpactSurface};
use heavens_physics::{
    first_contact_from, skeleton, Arm, Motion, Pose, Scalar, Time, Vector, WeaponMotion, WeaponPose,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::Instant;

const SHOULDER: f32 = 1.36;
const SHOULDER_SIDE: f64 = 0.2;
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
    #[serde(skip_serializing_if = "Option::is_none")]
    impact: Option<Impact>,
}

#[derive(Clone, Debug, Serialize)]
struct Impact {
    shoulder: [f64; 3],
    elbow: [f64; 3],
    grip: [f64; 3],
    rotation: [f64; 4],
    fraction: f64,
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
    // The attack can return all the way to Ready in the contact tick.
    impact: Option<(u64, Impact)>,
    solve_ms: Option<f64>,
    held: bool,
}

struct Stroke {
    strike: Strike,
    path: AttackPath,
    started: u64,
    origin: [f32; 2],
    piece: usize,
    returning: Option<ReturnPath>,
}

#[derive(Clone, Copy, PartialEq)]
enum Direction {
    Horizontal,
    Overhead,
    Thrust,
}

#[derive(Clone, Copy)]
struct AttackPath {
    profile: &'static Sweep,
    aim: Slash,
    direction: Direction,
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
            let step = stroke.next_step(position);
            self.frame = step
                .compute_hitbox()
                .ok()
                .and_then(|weapon| weapon.frame(&Time::at(0.into()), "Preparing").ok());
            return None;
        }
        if stroke.returning.is_some() {
            // A held blade cannot clear static terrain until the shoulder
            // moves. Repeating the identical query every tick is expensive.
            if !self.held || stroke.origin != position {
                self.advance_return(position, map, stats, &Scalar::from(1));
            }
            return None;
        }
        self.stroke.take()
    }

    pub(super) fn allows_movement(&self, map: &Map, position: [f32; 2]) -> bool {
        self.stroke.as_ref().is_none_or(|stroke| {
            stroke.returning.is_none()
                || stroke.origin == position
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
        // On the impact tick the saved pose can still be partway along
        // the actor's movement, even though origin is its intended endpoint.
        let stationary = *duration == Scalar::from(1) && stroke.origin == position;
        let Some((path, frame)) = stroke.return_motion(position, duration, map) else {
            // Rotation alone can be blocked. Hold the last clear pose until
            // the actor moves away and the next part of the arc fits again.
            let shifted = stationary || self.shift_return(position, map);
            if let Some(frame) = &mut self.frame {
                if !self.held {
                    stats.revisions += 1;
                }
                self.held = stationary;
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
        stroke.origin = position;
        stroke.returning = Some(path);
        true
    }

    // During melee, active sweeps own their strokes. A later push must
    // re-anchor the saved stroke and frame without advancing its angle.
    pub(super) fn shift_after_push(&mut self, position: [f32; 2], map: &Map) -> bool {
        let Some(stroke) = self.stroke.as_mut() else {
            return true;
        };
        if stroke.returning.is_some() {
            return self.shift_return(position, map);
        }
        if let Some(frame) = &mut self.frame {
            let path = stroke.path;
            let from = path.pose(stroke.origin, frame.progress);
            let to = path.pose(position, frame.progress);
            let Ok(weapon) = path.motion(from, to, frame.progress, frame.progress) else {
                return false;
            };
            if !super::physics::clear_terrain(weapon.body(), map) {
                return false;
            }
            let Ok(shifted) = weapon.frame(&Time::at(1.into()), frame.phase) else {
                return false;
            };
            *frame = shifted;
        }
        stroke.origin = position;
        true
    }

    fn shift_return(&mut self, position: [f32; 2], map: &Map) -> bool {
        let stroke = self.stroke.as_mut().unwrap();
        let Some((path, frame)) = stroke.return_motion(position, &0.into(), map) else {
            return false;
        };
        self.held = false;
        stroke.origin = position;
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
        (position[0] + side[0] * SHOULDER_SIDE as f32) as f64,
        SHOULDER as f64,
        (position[1] + side[1] * SHOULDER_SIDE as f32) as f64,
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

fn ready_pose(body: &Body, in_combat: bool) -> Option<Frame> {
    let character = body.character.as_ref()?;
    if !body.parts.can_attack() || character.change.is_some() || character.equipment.bow().is_some()
    {
        return None;
    }
    let pivot = shoulder(body.position, body.yaw);
    // Keep the grip to the right of the sight line. The relaxed arm carries
    // the blade low, while a nearby opponent brings the wrist up into guard.
    let (offset, reach, height, pitch) = if in_combat {
        (0.35, GRIP, 1.38, 0.06)
    } else {
        (0.42, 0.45, 1.29, -0.07)
    };
    let angle = f64::from(body.yaw) - offset;
    let (sin, cos) = angle.sin_cos();
    let (s, c) = (angle / 2.).sin_cos();
    let (sp, cp) = (pitch / 2_f64).sin_cos();
    let pose = WeaponPose {
        grip: [pivot[0] - reach * sin, height, pivot[2] - reach * cos],
        rotation: [c * cp, c * sp, s * cp, -s * sp],
    };
    let profile = sweep(character.equipment.melee());
    // Let the elbow bend slightly outward when carrying the weapon low.
    let side = right(body.yaw);
    let arm = Arm {
        bend_direction: [0.55 * f64::from(side[0]), -1., 0.55 * f64::from(side[1])],
        ..ARM
    };
    profile.frame_with_arm("Ready", 0., pivot, pose, &arm).ok()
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
            weapon: self
                .combat
                .weapon
                .frame
                .as_ref()
                .map(Frame::joints)
                .or_else(|| ready_pose(self, self.in_combat).map(|frame| frame.joints())),
        }
    }
}

impl Frame {
    fn joints(&self) -> ([f64; 3], [f64; 3], [f64; 3], [f64; 4]) {
        (self.shoulder, self.elbow, self.grip, self.blade.rotation)
    }
}

impl Sweep {
    fn frame(
        &self,
        phase: &'static str,
        progress: f64,
        pivot: [f64; 3],
        pose: WeaponPose,
    ) -> Result<Frame, &'static str> {
        self.frame_with_arm(phase, progress, pivot, pose, &ARM)
    }

    fn frame_with_arm(
        &self,
        phase: &'static str,
        progress: f64,
        pivot: [f64; 3],
        pose: WeaponPose,
        arm: &Arm,
    ) -> Result<Frame, &'static str> {
        let arm = arm.solve(pivot, &pose)?;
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
            impact: None,
            blade: Hitbox {
                center,
                half: self.half,
                rotation: pose.rotation,
                label: self.label.into(),
            },
        })
    }
}

// Each piece bounds one tick of the arc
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
        dagger: Sweep::new("Dagger", [0.0315, 0.025, 0.2325], DEFAULT_TICKS / 2),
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
    path: AttackPath,
    piece: &'static Piece,
    begin: f64,
    from: Pose,
    to: Pose,
}

// A thrust translates the grip itself. Keep its progress alongside the exact
// motion so the skeleton and the contact solver use the same anatomical shoulder.
struct BladeMotion {
    weapon: WeaponMotion,
    path: AttackPath,
    begin: f64,
    end: f64,
}

impl BladeMotion {
    fn body(&self) -> &Motion {
        self.weapon.body()
    }

    fn sample(&self, time: &Time) -> Result<([f64; 3], WeaponPose, f64), &'static str> {
        let progress = self.begin + (self.end - self.begin) * time.exact_value().sample();
        let (pivot, pose) = self.weapon.sample_world(time)?;
        let offset = self.path.pivot_offset(progress);
        let shoulder = std::array::from_fn(|i| pivot[i].sample() - offset[i]);
        Ok((shoulder, pose, progress))
    }

    fn frame(&self, time: &Time, phase: &'static str) -> Result<Frame, &'static str> {
        let (shoulder, pose, progress) = self.sample(time)?;
        self.path.profile.frame(phase, progress, shoulder, pose)
    }
}

struct SweepTarget {
    id: u32,
    body: Hitbox,
    kind: Option<skeleton::Kind>,
    start: skeleton::Input,
    end: skeleton::Input,
    blade: Option<Arc<BladeMotion>>,
    attached: Vec<bool>,
    ready: bool,
    boxes: OnceLock<Vec<Motion>>,
    // Keep an unevaluated path until an incoming blade passes the broad phase.
    previous: Option<(Arc<SweepTarget>, Time, Vector)>,
}

impl SweepTarget {
    fn new(id: u32, body: &Body, blade: Option<Arc<BladeMotion>>) -> Self {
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
            previous: None,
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

    // A push shifts the entire remaining path. A stopped blade also changes
    // the arm's destination, even when its wielder did not move.
    fn revised(
        self: &Arc<Self>,
        time: &Time,
        delta: [f64; 2],
        body: &Body,
        blade: Option<Arc<BladeMotion>>,
    ) -> Self {
        let shift = |point: &mut [f64; 3]| {
            point[0] += delta[0];
            point[2] += delta[1];
        };
        let mut start = self.start;
        let mut end = self.end;
        for input in [&mut start, &mut end] {
            shift(&mut input.root);
            if let Some((shoulder, elbow, grip, _)) = &mut input.weapon {
                shift(shoulder);
                shift(elbow);
                shift(grip);
            }
        }
        let mut collider = self.body.clone();
        shift(&mut collider.center);
        let ready = body.parts.can_attack();
        if self.blade.is_some() && blade.is_none() || self.ready != ready {
            end.weapon = body.skeleton_input().weapon;
        }
        Self {
            id: self.id,
            body: collider,
            kind: self.kind,
            start,
            end,
            blade,
            attached: self.attached.clone(),
            ready,
            boxes: OnceLock::new(),
            previous: Some((
                Arc::clone(self),
                time.clone(),
                vector([delta[0], 0., delta[1]]),
            )),
        }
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
        if let Some((previous, time, delta)) = &self.previous {
            let mut boxes = if delta == &vector([0.; 3]) {
                previous.boxes().to_vec()
            } else {
                previous
                    .boxes()
                    .iter()
                    .map(|shape| shape.translated(delta))
                    .collect()
            };
            if let Some(kind) = self.kind {
                if previous.blade.is_some() && self.blade.is_none() || previous.ready != self.ready
                {
                    let end = self.end;
                    for (shape, confirmed) in boxes.iter_mut().zip(skeleton::boxes(kind, end, end))
                    {
                        *shape = shape.retarget(time, &confirmed);
                    }
                }
            }
            return boxes;
        }
        if let Some(kind) = self.kind {
            let (mut start, mut end) = (self.start, self.end);
            if matches!(kind, skeleton::Kind::Adventurer) {
                if let Some(blade) = &self.blade {
                    // Use the proposed sweep for both ends, regardless of which
                    // attacker's job runs first. No outcome has been applied yet.
                    for (input, fraction) in [(&mut start, 0), (&mut end, 1)] {
                        if let Ok((shoulder, pose, _)) = blade.sample(&Time::at(fraction.into())) {
                            if let Ok(arm) = ARM.solve(shoulder, &pose) {
                                input.weapon =
                                    Some((shoulder, arm.elbow, pose.grip, pose.rotation));
                            }
                        }
                    }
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
    fn contacts(&self, moving: &Motion, start: &Time, changed_only: bool) -> Vec<(Time, usize)> {
        let mut contacts = Vec::new();
        let bounds = moving.bounds();
        for (index, shape) in self.boxes().iter().enumerate() {
            if changed_only && !shape.revised_at(start) {
                continue;
            }
            let part = self.kind.map(|kind| skeleton::hitbox_part(kind, index).0);
            if part.is_some_and(|i| !self.attached[i])
                || bounds
                    .iter()
                    .zip(shape.bounds())
                    .any(|(&(lo, hi), (a, b))| hi < a || b < lo)
            {
                continue;
            }
            if let Some(time) = first_contact_from(moving, shape, start) {
                contacts.push((time, index));
            }
        }
        contacts.sort_by(|a, b| a.0.cmp(&b.0));
        contacts
    }

    fn contact(&self, moving: &Motion) -> Option<(Time, Vec<usize>)> {
        let contacts = self.contacts(moving, &Time::at(0.into()), false);
        let first = &contacts.first()?.0;
        let mut parts = Vec::new();
        for (_, index) in contacts.iter().take_while(|(time, _)| time == first) {
            if let Some(kind) = self.kind {
                let part = skeleton::hitbox_part(kind, *index).0;
                if !parts.contains(&part) {
                    parts.push(part);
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
        if self.path.aim.height < SHOULDER - GRIP_DROP {
            let radius = GRIP + 2. * self.path.profile.half[2] + self.path.profile.half[0];
            return ([0.; 2], [radius; 2]);
        }
        let [x, z] = self.piece.center;
        let [width, _, depth] = self.piece.half;
        let (sin, cos) = f64::from(self.path.aim.yaw).sin_cos();
        let center = [x * cos + z * sin, -x * sin + z * cos];
        let half = [
            width * cos.abs() + depth * sin.abs(),
            width * sin.abs() + depth * cos.abs(),
        ];
        (center, half)
    }

    fn swept_bounds(&self, blade: &Motion) -> ([f64; 2], [f64; 2]) {
        if self.path.direction != Direction::Horizontal {
            let bounds = blade.bounds();
            return ([bounds[0].0, bounds[2].0], [bounds[0].1, bounds[2].1]);
        }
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

    fn compute_hitbox(&self) -> Result<BladeMotion, &'static str> {
        self.path.motion(
            self.from.clone(),
            self.to.clone(),
            self.begin,
            self.piece.end,
        )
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

    fn grip_offset(&self, aim: Slash) -> [f64; 3] {
        let dy = f64::from(aim.height - SHOULDER).max(-f64::from(GRIP_DROP));
        let (sin, cos) = self.pitch(aim).sin_cos();
        [0., dy * cos - GRIP * sin, -dy * sin - GRIP * cos]
    }
}

impl AttackPath {
    fn motion(
        self,
        from: Pose,
        to: Pose,
        begin: f64,
        end: f64,
    ) -> Result<BladeMotion, &'static str> {
        // The blade extends from the grip along local -Z. A thrust uses
        // the grip as the moving pivot, while both arcs pivot at the shoulder.
        let grip = match self.direction {
            Direction::Horizontal => self.profile.grip_offset(self.aim),
            Direction::Overhead => [0., 0., -GRIP],
            Direction::Thrust => [0.; 3],
        };
        let center = [0., grip[1], grip[2] - self.profile.half[2]];
        let body = Motion::new(vector(self.profile.half), vector(center), from, to)?;
        Ok(BladeMotion {
            weapon: WeaponMotion::new(body, vector(grip)),
            path: self,
            begin,
            end,
        })
    }

    fn pivot_offset(self, t: f64) -> [f64; 3] {
        if self.direction != Direction::Thrust {
            return [0.; 3];
        }
        // Draw the elbow back, then extend the hand toward the centerline.
        // Both endpoints are inside the reach sphere, so the whole segment fits.
        let dy = f64::from(self.aim.height - SHOULDER).max(-f64::from(GRIP_DROP));
        let (sin, cos) = self.profile.pitch(self.aim).sin_cos();
        let pull = 0.38 * (1. - t);
        let depth = GRIP - pull * cos;
        let side = right(self.aim.yaw);
        let forward = forward(self.aim.yaw);
        [
            depth * f64::from(forward[0]) - SHOULDER_SIDE * t * f64::from(side[0]),
            dy - pull * sin,
            depth * f64::from(forward[1]) - SHOULDER_SIDE * t * f64::from(side[1]),
        ]
    }

    fn pose(self, position: [f32; 2], t: f64) -> Pose {
        self.pose_at(position, &Scalar::from_sample(t).unwrap())
    }

    fn pose_at(self, position: [f32; 2], t: &Scalar) -> Pose {
        let mut pivot = shoulder(position, self.aim.yaw);
        let mut pitch = self.profile.pitch(self.aim);
        if self.aim.height < SHOULDER - GRIP_DROP {
            pivot[1] =
                f64::from(self.aim.height + GRIP_DROP) - 2. * self.profile.half[2] * pitch.sin();
        }
        let offset = self.pivot_offset(t.sample());
        let interpolate = |start: [Scalar; 4], end: [Scalar; 4]| {
            std::array::from_fn(|i| &start[i] + &(&(&end[i] - &start[i]) * t))
        };
        let rotation = match self.direction {
            Direction::Horizontal => {
                let [w, _, y, _] = interpolate(
                    slash_rotation(self.aim.yaw, -1),
                    slash_rotation(self.aim.yaw, 1),
                );
                let (s, c) = (pitch / 2.).sin_cos();
                let s = Scalar::from_sample(s).unwrap();
                let c = Scalar::from_sample(c).unwrap();
                [&w * &c, &w * &s, &y * &c, -&(&y * &s)]
            }
            Direction::Overhead => {
                let reach = GRIP + 2. * self.profile.half[2];
                let height = f64::from(self.aim.height);
                // Lower the shoulder to reach small enemies without driving
                // the tip into the floor. Aim the arc slightly inward.
                pivot[1] = (height + reach * 0.75)
                    .clamp(f64::from(SHOULDER - MAX_SHOULDER_DROP), f64::from(SHOULDER));
                pitch = ((height - pivot[1]) / reach).clamp(-1., 1.).asin();
                let end = (pitch - 0.16).min(-0.23);
                let yaw = f64::from(self.aim.yaw) + SHOULDER_SIDE.atan2(reach);
                interpolate(tilted_rotation(yaw, 0.95), tilted_rotation(yaw, end))
            }
            Direction::Thrust => tilted_rotation(f64::from(self.aim.yaw), pitch),
        };
        Pose {
            pivot: vector(std::array::from_fn(|i| pivot[i] + offset[i])),
            rotation,
        }
    }
}

fn tilted_rotation(yaw: f64, pitch: f64) -> [Scalar; 4] {
    let (sy, cy) = (yaw / 2.).sin_cos();
    let (sp, cp) = (pitch / 2.).sin_cos();
    [cy * cp, cy * sp, sy * cp, -sy * sp].map(|v| Scalar::from_sample(v).unwrap())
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
    weapon: Arc<BladeMotion>,
    targets: Vec<Arc<SweepTarget>>,
}

enum Contact {
    Wall(usize),
    Blade(u32),
    // Keep the box index until impact. Only some joints may change path.
    Body(u32, usize),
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
        let mut sweep = SolvedSweep {
            job: self,
            solve_ms: 0.,
            events: Vec::new(),
            candidates: 0,
        };
        sweep.find_contacts(walls, &Time::at(0.into()), None);
        sweep
    }

    fn displace(&mut self, map: &Map, time: &Time, position: [f32; 2]) -> bool {
        let delta: [f64; 2] =
            std::array::from_fn(|i| f64::from(position[i]) - f64::from(self.position[i]));
        // Check the blade's translation at the impact angle before moving
        // the actor. A later contact cannot undo a penetrating start pose.
        let from = self.weapon.body().pose(&time.exact_value());
        let mut to = from.clone();
        let offset = delta.map(|v| Scalar::from_sample(v).unwrap());
        for (axis, delta) in offset.iter().enumerate() {
            to.pivot[2 * axis] = &to.pivot[2 * axis] + delta;
        }
        let progress =
            self.weapon.begin + (self.weapon.end - self.weapon.begin) * time.exact_value().sample();
        let translation = self
            .step
            .path
            .motion(from, to, progress, progress)
            .expect("translation preserves weapon geometry");
        if !super::physics::clear_terrain(translation.body(), map) {
            return false;
        }
        // Preserve the locked aim and the original angular interpolation.
        // The entire translated path uses the original tick clock.
        self.position = position;
        self.stroke.origin =
            std::array::from_fn(|i| (f64::from(self.stroke.origin[i]) + delta[i]) as f32);
        for pose in [&mut self.step.from, &mut self.step.to] {
            for (axis, delta) in offset.iter().enumerate() {
                pose.pivot[2 * axis] = &pose.pivot[2 * axis] + delta;
            }
        }
        self.weapon = Arc::new(
            self.step
                .compute_hitbox()
                .expect("translation preserves weapon geometry"),
        );
        true
    }
}

impl SolvedSweep {
    fn find_contacts(
        &mut self,
        walls: &[Motion],
        start: &Time,
        moved: Option<&BTreeMap<u32, [f64; 2]>>,
    ) {
        let before = Instant::now();
        let blade = self.job.weapon.body();
        let (min, max) = self.job.step.swept_bounds(blade);
        let moved_attacker = moved.is_none_or(|ids| ids.contains_key(&self.job.attacker));
        if moved_attacker {
            for (index, wall) in walls.iter().enumerate() {
                if blade.may_overlap(wall) {
                    if let Some(time) = first_contact_from(blade, wall, start) {
                        self.events.push((time, Contact::Wall(index)));
                    }
                }
            }
        }
        for target in &self.job.targets {
            if !moved_attacker && !moved.is_some_and(|ids| ids.contains_key(&target.id)) {
                continue;
            }
            if self.job.attacker < target.id {
                if let Some(other) = &target.blade {
                    if blade.may_overlap(other.body()) {
                        if let Some(time) = first_contact_from(blade, other.body(), start) {
                            self.events.push((time, Contact::Blade(target.id)));
                        }
                    }
                }
            }
            if target.overlaps(min, max) {
                self.candidates += 1;
                let changed_only =
                    !moved_attacker && moved.is_some_and(|ids| ids[&target.id] == [0.; 2]);
                for (time, index) in target.contacts(blade, start, changed_only) {
                    self.events.push((time, Contact::Body(target.id, index)));
                }
            }
        }
        self.solve_ms += before.elapsed().as_secs_f64() * 1000.;
    }
}

fn solve_sweeps(jobs: Vec<SweepJob>, walls: &[Motion]) -> Vec<SolvedSweep> {
    // A small group can finish before a worker wakes up. Keep these
    // batches on the simulation thread, including contact revisions.
    if jobs.len() <= 3 {
        return jobs.into_iter().map(|job| job.solve(walls)).collect();
    }
    // Reuse the pool across ticks and contact groups. Indexed collection
    // keeps the original actor order regardless of worker completion order.
    jobs.into_par_iter().map(|job| job.solve(walls)).collect()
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
        let profile = self.path.profile;
        // The dagger travels twice as fast on the way out. A full return
        // takes six ticks, counting the rest of the impact tick.
        let rate = Scalar::ratio(profile.pieces.len() as i64, DEFAULT_TICKS as i64);
        let phase = (&current.phase - &(duration * &rate)).max(0.into());
        let progress = self.progress_at(&phase);
        let mut pose = self.path.pose_at(position, &progress);
        if duration == &Scalar::from(0) {
            pose.rotation = current.pose.rotation.clone();
        }
        let weapon = self
            .path
            .motion(
                current.pose.clone(),
                pose.clone(),
                self.progress_at(&current.phase).sample(),
                progress.sample(),
            )
            .ok()?;
        if !super::physics::clear_terrain(weapon.body(), map) {
            return None;
        }
        let frame = weapon.frame(&Time::at(1.into()), "Return").ok()?;
        Some((ReturnPath { pose, phase }, frame))
    }

    fn progress_at(&self, phase: &Scalar) -> Scalar {
        let profile = self.path.profile;
        let index = (phase.sample() as usize).min(profile.pieces.len() - 1);
        let begin = if index == 0 {
            0.
        } else {
            profile.pieces[index - 1].end
        };
        let end = profile.pieces[index].end;
        let fraction = phase - &Scalar::from(index as i64);
        let start = Scalar::from_sample(begin).unwrap();
        let span = &Scalar::from_sample(end).unwrap() - &start;
        &start + &(&span * &fraction)
    }

    fn next_step(&self, position: [f32; 2]) -> SlashStep {
        let profile = self.path.profile;
        let index = self.piece;
        let piece = &profile.pieces[index];
        let begin = if index == 0 {
            0.
        } else {
            profile.pieces[index - 1].end
        };
        let from = self.path.pose(self.origin, begin);
        let to = self.path.pose(position, piece.end);
        SlashStep {
            path: self.path,
            piece,
            begin,
            from,
            to,
        }
    }

    fn advance(
        &mut self,
        position: [f32; 2],
        weapon: &BladeMotion,
        contact: Option<&Time>,
    ) -> Result<Frame, &'static str> {
        let returning = contact.is_some() || self.piece + 1 == self.path.profile.pieces.len();
        let phase = if returning { "Contact" } else { "Swing" };
        let end = Time::at(1.into());
        let time = contact.unwrap_or(&end);
        let frame = weapon.frame(time, phase)?;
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
        let direction = if !strike.normal {
            Direction::Horizontal
        } else if matches!(strike.weapon, Some(Gear::Sword | Gear::Mace)) {
            Direction::Overhead
        } else {
            Direction::Thrust
        };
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
                path: AttackPath {
                    profile,
                    aim,
                    direction,
                },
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

        // Earliest event at the back. A push can insert a new contact at
        // the same time, after the entire original group has resolved.
        timeline.sort_by(|a, b| b.0.cmp(&a.0));
        while let Some((time, _, _)) = timeline.last() {
            let time = time.clone();
            let start = timeline.partition_point(|entry| entry.0 > time);
            let events = timeline.split_off(start);
            // Resolve the whole group before consuming any stroke. A clash
            // requires two live blades at this instant, even if an earlier
            // proposed collision involved a blade that has since stopped.
            let mut contacts: BTreeMap<u32, Vec<Contact>> = BTreeMap::new();
            for (_, attacker, event) in &events {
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
                    Contact::Body(target, index) => {
                        let body = self.entities[target].body();
                        let part = body
                            .parts
                            .kind()
                            .map(|kind| skeleton::hitbox_part(kind, *index).0);
                        if body.combat.health.hp == 0
                            || part.is_some_and(|part| !body.parts.attached(part))
                        {
                            continue;
                        }
                        contacts
                            .entry(*attacker)
                            .or_default()
                            .push(Contact::Body(*target, *index));
                    }
                    Contact::Wall(index) => contacts
                        .entry(*attacker)
                        .or_default()
                        .push(Contact::Wall(*index)),
                }
            }
            let mut hits = Vec::new();
            let mut origins = BTreeMap::new();
            for (id, contacts) in contacts {
                let body = self.entities[&id].body();
                origins.insert(id, (body.position, true));
                let sweep = active.remove(&id).unwrap();
                self.apply_sweep(sweep, Some(&time), contacts, &mut hits);
            }
            for hit in &hits {
                let body = self.entities[&hit.target].body();
                origins.entry(hit.target).or_insert((body.position, false));
            }
            for (target, direction, distance) in self.resolve_melee_group(&hits) {
                self.knockback_with(target, direction, distance, |map, position| {
                    active
                        .get_mut(&target)
                        .is_none_or(|sweep| sweep.job.displace(map, &time, position))
                });
            }
            active.retain(|&id, _| {
                let body = self.entities[&id].body();
                body.combat.health.hp > 0 && body.parts.can_attack()
            });
            if active.is_empty() {
                break;
            }
            let revised: BTreeMap<_, _> = origins
                .into_iter()
                .filter_map(|(id, (before, stopped))| {
                    let body = self.entities[&id].body();
                    let after = body.position;
                    let arm_changed = stopped || !body.parts.can_attack();
                    (before != after || arm_changed).then(|| {
                        (
                            id,
                            std::array::from_fn(|i| f64::from(after[i]) - f64::from(before[i])),
                        )
                    })
                })
                .collect();
            if !revised.is_empty() {
                self.refresh_sweeps(&mut active, &mut timeline, &walls, &time, &revised);
            }
        }
        for sweep in active.into_values() {
            self.apply_sweep(sweep, None, Vec::new(), &mut Vec::new());
        }
    }

    // A changed arm invalidates incoming contacts even without displacement.
    // A blocked push alone leaves the original timeline intact.
    fn refresh_sweeps(
        &mut self,
        active: &mut BTreeMap<u32, SolvedSweep>,
        timeline: &mut Vec<(Time, u32, Contact)>,
        walls: &[Motion],
        time: &Time,
        revised: &BTreeMap<u32, [f64; 2]>,
    ) {
        let mut targets = BTreeMap::new();
        for sweep in active.values() {
            for target in &sweep.job.targets {
                if let Some(&delta) = revised.get(&target.id) {
                    targets.entry(target.id).or_insert_with(|| {
                        let blade = active.get(&target.id).map(|s| Arc::clone(&s.job.weapon));
                        Arc::new(target.revised(
                            time,
                            delta,
                            self.entities[&target.id].body(),
                            blade,
                        ))
                    });
                }
            }
        }
        // A stationary reversal leaves other joints on their original
        // trajectories. Preserve those events, including later body hits.
        timeline.retain(|(_, attacker, event)| {
            active.contains_key(attacker)
                && !revised.contains_key(attacker)
                && match event {
                    Contact::Wall(_) => true,
                    Contact::Blade(id) => !revised.contains_key(id),
                    Contact::Body(id, index) => revised.get(id).is_none_or(|delta| {
                        *delta == [0.; 2] && !targets[id].boxes()[*index].revised_at(time)
                    }),
                }
        });
        // Reuse shared target poses and commit results in actor order, as
        // for the original batch. No worker changes the live world.
        let mut jobs = Vec::new();
        for sweep in active.values_mut() {
            let mut changed = revised.contains_key(&sweep.job.attacker);
            let (min, max) = sweep.job.step.swept_bounds(sweep.job.weapon.body());
            for target in &mut sweep.job.targets {
                if let Some(updated) = targets.get(&target.id) {
                    *target = Arc::clone(updated);
                    changed |= target.overlaps(min, max)
                        || (sweep.job.attacker < target.id
                            && target.blade.as_ref().is_some_and(|blade| {
                                sweep.job.weapon.body().may_overlap(blade.body())
                            }));
                }
            }
            if changed {
                jobs.push(sweep);
            }
        }
        let refresh = |sweep: &mut SolvedSweep| {
            let before = sweep.candidates;
            sweep.find_contacts(walls, time, Some(revised));
            sweep.candidates - before
        };
        if jobs.len() <= 3 {
            self.contacts.candidates += jobs.into_iter().map(refresh).sum::<usize>();
        } else {
            self.contacts.candidates += jobs.into_par_iter().map(refresh).sum::<usize>();
        }
        for sweep in active.values_mut() {
            timeline.extend(
                sweep
                    .events
                    .drain(..)
                    .map(|(time, contact)| (time, sweep.job.attacker, contact)),
            );
        }
        self.contacts.evaluations += 2 * targets
            .values()
            .filter(|target| target.kind.is_some() && target.boxes.get().is_some())
            .count();
        timeline.sort_by(|a, b| b.0.cmp(&a.0));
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
                let start =
                    step.path
                        .motion(step.from.clone(), step.from.clone(), step.begin, step.begin);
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
        blades: &BTreeMap<u32, Arc<BladeMotion>>,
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
            weapon,
            ..
        } = sweep.job;
        if time.is_some_and(|time| *time < Time::at(1.into())) {
            self.contacts.revisions += 1;
        }
        let combat = &mut self.entities.get_mut(&attacker).unwrap().body_mut().combat;
        let strike = stroke.strike;
        let origin = stroke.origin;
        let Ok(frame) = stroke.advance(position, &weapon, time) else {
            combat.report(self.tick, strike.name, "blocked", None, 0);
            combat.weapon = Default::default();
            return;
        };
        let state = &mut combat.weapon;
        state.solve_ms = Some(sweep.solve_ms);
        let returning = stroke.returning.is_some();
        let progress = frame.progress;
        let contact_position = frame.blade.center.map(|value| value as f32);
        if let Some(time) = time {
            state.impact = Some((
                self.tick,
                Impact {
                    shoulder: frame.shoulder,
                    elbow: frame.elbow,
                    grip: frame.grip,
                    rotation: frame.blade.rotation,
                    fraction: time.exact_value().sample(),
                },
            ));
        }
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
        let wall = contacts.iter().find_map(|contact| match contact {
            Contact::Wall(index) => Some(*index),
            _ => None,
        });
        let blade = contacts.iter().find_map(|contact| match contact {
            Contact::Blade(id) => Some(*id),
            _ => None,
        });
        if wall.is_some() || blade.is_some() {
            state.contact = wall
                .map(|index| format!("Wall {}", index + 1))
                .or_else(|| blade.map(|other| format!("Blade {other}")));
            combat.report(self.tick, strike.name, "blocked", None, 0);
            if let Some(index) = wall {
                let surface = match index.checked_sub(self.map.obstacles.len()) {
                    None => ImpactSurface::Obstacle,
                    Some(0) => ImpactSurface::Ground,
                    Some(_) => ImpactSurface::Edge,
                };
                let event = self.record_event(attacker, strike, self.tick, "blocked", None);
                event.surface = Some(surface);
                event.position = contact_position;
            }
            // Both blades reverse, but the pair produces one contact event.
            for contact in &contacts {
                if matches!(contact, Contact::Blade(id) if attacker < *id) {
                    self.record_event(attacker, strike, self.tick, "blocked", None)
                        .position = contact_position;
                }
            }
            return;
        }
        let mut touched = BTreeMap::<u32, Vec<usize>>::new();
        for contact in contacts {
            if let Contact::Body(target, index) = contact {
                let parts = touched.entry(target).or_default();
                if let Some(kind) = self.entities[&target].body().parts.kind() {
                    let part = skeleton::hitbox_part(kind, index).0;
                    if !parts.contains(&part) {
                        parts.push(part);
                    }
                }
            }
        }
        let state = &mut self
            .entities
            .get_mut(&attacker)
            .unwrap()
            .body_mut()
            .combat
            .weapon;
        for (target, parts) in touched {
            state.contact = Some(format!("Actor {target}"));
            hits.push(MeleeHit {
                attacker,
                target,
                strike,
                parts,
            });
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
        if let Some(stroke) = &mut body.combat.weapon.stroke {
            stroke.origin = impact;
        }
        let correction = f64::from(super::entity::distance(position, impact));
        body.travel = (body.travel - correction).max(0.);
        body.travel_speed = (body.travel_speed - correction * f64::from(TICK_HZ)).max(0.);
    }

    fn resolve_melee_group(&mut self, hits: &[MeleeHit]) -> Vec<(u32, [f32; 2], f32)> {
        // Decide every strike from the same pre-impact state. A lethal hit
        // cannot cancel a strike that connected at the same instant.
        let eligible: Vec<_> = hits
            .iter()
            .filter_map(|hit| {
                self.check_melee_hit(hit)
                    .map(|(direction, critical, from_behind)| {
                        (hit, direction, critical, from_behind)
                    })
            })
            .collect();
        let mut pushes = Vec::new();
        for (hit, direction, critical, from_behind) in eligible {
            let (attacker, target, strike) = (hit.attacker, hit.target, hit.strike);
            let outcome = self.resolve_hit(attacker, target, strike, critical, &hit.parts);
            self.record_contact(attacker, strike, &outcome, from_behind);
            if outcome.amount > 0 {
                pushes.push((target, direction, strike.push));
            }
            let combat = &mut self.entities.get_mut(&attacker).unwrap().body_mut().combat;
            combat.last_action = Some(outcome);
        }
        pushes
    }

    fn check_melee_hit(&mut self, hit: &MeleeHit) -> Option<([f32; 2], bool, bool)> {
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
        } else if self.protected_contact(target, self.map.safe(source.position)) {
            Some("protected")
        } else {
            None
        };
        if let Some(reason) = blocked {
            let outcome = ActionResult::new(self.tick, strike.name, reason, Some(target), 0);
            self.record_contact(attacker, strike, &outcome, false);
            let combat = &mut self.entities.get_mut(&attacker).unwrap().body_mut().combat;
            combat.last_action = Some(outcome);
            return None;
        }

        let direction = sub(victim.position, source.position);
        let from_behind = dot(direction, forward(victim.yaw)) > 0.;
        let critical = from_behind
            || rand::random_range(0..100)
                < source.derived().map_or(0, |stats| stats.critical_percent);
        Some((direction, critical, from_behind))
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
                    let mut frame = state
                        .frame
                        .clone()
                        .or_else(|| ready_pose(body, self.in_combat(id)));
                    if let (Some(frame), Some((tick, impact))) = (&mut frame, &state.impact) {
                        if *tick == self.tick {
                            frame.impact = Some(impact.clone());
                        }
                    }
                    ActorDebug {
                        id,
                        body: actor_box(body),
                        frame,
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
            previous: None,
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
            previous: None,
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

    // Two swords in the third piece of their outward arcs. The first hit
    // displaces the victim to the right partway through the tick.
    fn crossing_sweeps(x: f32, immobilized: bool) -> (Instance, u32, u32, u32) {
        let (mut world, first, victim) = duel();
        let second = world.login().unwrap();
        let body = world.entities.get_mut(&victim).unwrap().body_mut();
        body.position = [0., 0.];
        body.immobilized = immobilized;
        for (id, position, yaw) in [
            (first, [-1.15, -0.15], -std::f32::consts::FRAC_PI_2),
            (second, [x, 1.2], 0.),
        ] {
            let body = world.entities.get_mut(&id).unwrap().body_mut();
            body.position = position;
            body.yaw = yaw;
            let mut strike = Strike::monster_melee();
            strike.weapon = Some(Gear::Sword);
            strike.push = if id == first { 0.8 } else { 0. };
            world.start_slash(id, Some(Slash { yaw, height: 1.2 }), strike);
            world
                .entities
                .get_mut(&id)
                .unwrap()
                .body_mut()
                .combat
                .weapon
                .stroke
                .as_mut()
                .unwrap()
                .piece = 2;
        }
        world.tick = 2;
        (world, first, victim, second)
    }

    #[test]
    fn knockback_replaces_later_hits_and_can_create_new_ones() {
        for (x, initial_hit, final_hit) in [(0., true, false), (1., false, true)] {
            let (mut world, first, victim, second) = crossing_sweeps(x, false);
            let mut original = BTreeMap::new();
            for job in world.prepare_sweeps() {
                let sweep = job.solve(&[]);
                if let Some((time, _)) = sweep
                    .events
                    .iter()
                    .find(|(_, event)| matches!(event, Contact::Body(id, _) if *id == victim))
                {
                    original.insert(sweep.job.attacker, time.clone());
                }
                world
                    .entities
                    .get_mut(&sweep.job.attacker)
                    .unwrap()
                    .body_mut()
                    .combat
                    .weapon
                    .stroke = Some(sweep.job.stroke);
            }
            assert_eq!(original.contains_key(&second), initial_hit);
            if initial_hit {
                assert!(original[&first] < original[&second]);
            }
            world.advance_weapons();
            assert!(world.entities[&victim].body().position[0] > 0.75);
            assert_eq!(world.outgoing, [first, second]);
            assert_eq!(world.contacts.sweeps, 2);
            assert_eq!(world.hits.len(), if final_hit { 2 } else { 1 });
            assert_eq!(world.hits[0].source_id, first);
            assert!(world.hits.iter().all(|hit| hit.target_id == victim));
            assert_eq!(
                world.hits.iter().any(|hit| hit.source_id == second),
                final_hit
            );
            assert_eq!(
                world.entities[&victim].body().combat.health.hp,
                100 - world.hits.iter().map(|hit| hit.amount).sum::<u32>()
            );
        }
    }

    #[test]
    fn a_stationary_reversal_can_create_or_cancel_a_later_arm_hit() {
        for (position, yaw, height, piece, expected_hit) in [
            ([0.45, 0.7], 0., 1.28, 3, true),
            ([-0.95, -0.9], -std::f32::consts::FRAC_PI_2, 1.26, 2, false),
        ] {
            let (mut world, first, second) = duel();
            for (id, position, yaw, height, piece) in [
                (first, [0., -0.03], 0., 1.2, 2),
                (second, position, yaw, height, piece),
            ] {
                let body = world.entities.get_mut(&id).unwrap().body_mut();
                body.position = position;
                body.yaw = yaw;
                let mut strike = Strike::monster_melee();
                strike.weapon = Some(Gear::Sword);
                strike.push = 0.;
                world.start_slash(id, Some(Slash { yaw, height }), strike);
                let weapon = &mut world
                    .entities
                    .get_mut(&id)
                    .unwrap()
                    .body_mut()
                    .combat
                    .weapon;
                weapon.stroke.as_mut().unwrap().piece = piece;
            }
            world.tick = 2;
            for job in world.prepare_sweeps() {
                if job.attacker == second {
                    let target = job
                        .targets
                        .iter()
                        .find(|target| target.id == first)
                        .unwrap();
                    let predicted = target.contact(job.weapon.body());
                    assert_eq!(predicted.is_some(), !expected_hit);
                    if let Some((_, parts)) = predicted {
                        assert_eq!(parts, [3]);
                    }
                }
                world
                    .entities
                    .get_mut(&job.attacker)
                    .unwrap()
                    .body_mut()
                    .combat
                    .weapon
                    .stroke = Some(job.stroke);
            }
            world.advance_weapons();
            let body = world.entities[&first].body();
            assert_eq!(body.position, [0., -0.03]);
            assert_eq!(world.entities[&second].body().position, position);
            assert_eq!(body.combat.weapon.contact.as_deref(), Some("Wall 1"));
            assert_eq!(world.contacts.clashes, 0);
            assert_eq!(world.hits.len(), usize::from(expected_hit));
            if expected_hit {
                assert_eq!(world.hits[0].source_id, second);
                assert_eq!(world.hits[0].target_id, first);
                assert_eq!(world.hits[0].parts, ["right_arm"]);
            } else {
                assert_eq!(
                    world.entities[&second]
                        .body()
                        .combat
                        .weapon
                        .frame
                        .as_ref()
                        .unwrap()
                        .phase,
                    "Swing"
                );
            }
        }
    }

    #[test]
    fn a_push_at_tick_end_can_create_an_endpoint_contact() {
        let (mut world, _, victim, second) = crossing_sweeps(1., false);
        let job = world
            .prepare_sweeps()
            .into_iter()
            .find(|job| job.attacker == second)
            .unwrap();
        let sweep = job.solve(&[]);
        assert!(!sweep
            .events
            .iter()
            .any(|(_, event)| matches!(event, Contact::Body(id, _) if *id == victim)));
        let mut active = BTreeMap::from([(second, sweep)]);
        let mut timeline = Vec::new();
        let end = Time::at(1.into());
        world.refresh_sweeps(
            &mut active,
            &mut timeline,
            &[],
            &end,
            &BTreeMap::from([(victim, [0.8, 0.1])]),
        );
        assert!(timeline.iter().any(|(time, attacker, event)| {
            *time == end
                && *attacker == second
                && matches!(event, Contact::Body(id, _) if *id == victim)
        }));
    }

    #[test]
    fn a_push_cannot_embed_a_swinging_blade_in_a_wall() {
        let (mut world, attacker, _) = duel();
        let body = world.entities.get_mut(&attacker).unwrap().body_mut();
        body.position = [2.2, 0.];
        let mut strike = Strike::monster_melee();
        strike.weapon = Some(Gear::Sword);
        world.start_slash(
            attacker,
            Some(Slash {
                yaw: 0.,
                height: 1.2,
            }),
            strike,
        );
        world.tick = 2;
        let mut job = world.prepare_sweeps().pop().unwrap();
        let time = Time::at(0.into());
        assert!(!job.displace(&world.map, &time, [2.6, 0.]));
        assert_eq!(job.position, [2.2, 0.]);
        assert!(job.displace(&world.map, &time, [2., 0.]));
        assert_eq!(job.position, [2., 0.]);
    }

    #[test]
    fn a_pushed_attacker_continues_the_same_swing_from_the_new_shoulder() {
        let (mut world, first, victim, _) = crossing_sweeps(0., false);
        let aim = Slash {
            yaw: 0.,
            height: 1.65,
        };
        world.start_slash(victim, Some(aim), Strike::monster_melee());
        world.advance_weapons();
        assert_eq!(world.hits.len(), 1);
        assert_eq!(world.hits[0].source_id, first);
        let body = world.entities[&victim].body();
        assert!(body.position[0] > 0.75);
        let weapon = &body.combat.weapon;
        assert_eq!(weapon.stroke.as_ref().unwrap().origin, body.position);
        let frame = weapon.frame.as_ref().unwrap();
        assert_eq!(frame.phase, "Swing");
        let progress = frame.progress;
        let old_shoulder = frame.shoulder;
        assert!((old_shoulder[0] - shoulder(body.position, aim.yaw)[0]).abs() < 1e-6);

        // A later projectile or lunge moves the actor after the melee phase.
        world.knockback(victim, [1., 0.], 0.25);
        let body = world.entities[&victim].body();
        let weapon = &body.combat.weapon;
        let frame = weapon.frame.as_ref().unwrap();
        assert_eq!(frame.progress, progress);
        assert_ne!(frame.shoulder, old_shoulder);
        assert_eq!(frame.shoulder, shoulder(body.position, aim.yaw));
        let stroke = weapon.stroke.as_ref().unwrap();
        assert_eq!(stroke.origin, body.position);
        assert_eq!(
            stroke
                .next_step(body.position)
                .from
                .pivot
                .map(|p| p.sample()),
            frame.shoulder
        );
    }

    #[test]
    fn an_immobilized_target_keeps_the_original_later_hit() {
        let (mut world, first, victim, second) = crossing_sweeps(0., true);
        world.advance_weapons();
        assert_eq!(world.entities[&victim].body().position, [0., 0.]);
        assert_eq!(world.hits.len(), 2);
        assert_eq!(world.hits[0].source_id, first);
        assert_eq!(world.hits[1].source_id, second);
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
        assert_eq!(world.combat_events.len(), 2);
        assert_eq!(
            world
                .combat_events
                .iter()
                .filter(|event| event.killed)
                .count(),
            1
        );
        let parts = world.entities[&victim].body().parts.snapshot(100);
        assert!(parts[2].hp < 40 && parts[3].hp < 40);
    }

    #[test]
    fn removed_leg_exposes_later_body_contact() {
        let mut target = SweepTarget {
            previous: None,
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
        let contacts = target.contacts(&path, &Time::at(0.into()), false);
        assert_eq!(contacts[0].1, 1);
        assert!(contacts
            .iter()
            .any(|(time, index)| *index == 0 && *time > contacts[0].0));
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
                vec![Contact::Body(second, 2), obstruction],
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
        assert_eq!(
            world
                .combat_events
                .iter()
                .filter(|event| event.result == "blocked")
                .count(),
            1
        );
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
