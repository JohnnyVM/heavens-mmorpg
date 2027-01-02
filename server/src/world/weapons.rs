use super::{
    combat::{unit_direction, Strike},
    entity::Body,
    rpg::Gear,
    shape::{dot, forward, right, sub},
    Instance, Map, TICK_HZ,
};
use crate::protocol::{ActionResult, Defense, ImpactSurface};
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

fn scale(kind: Option<skeleton::Kind>) -> f64 {
    kind.map_or(1., skeleton::Kind::scale)
}

fn arm(scale: f64) -> Arm {
    Arm {
        upper_length: skeleton::ARM_LENGTH * scale,
        forearm_length: skeleton::ARM_LENGTH * scale,
        bend_direction: [0., -1., 0.],
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Aim {
    pub yaw: f32,
    pub height: f32,
}

impl Aim {
    pub(super) fn reachable(self, item: Option<Gear>, kind: Option<skeleton::Kind>) -> bool {
        let scale = scale(kind) as f32;
        (sweep(item).minimum_height(scale)..=(SHOULDER + 0.4) * scale).contains(&self.height)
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
    #[serde(skip)]
    display: ContactDisplay,
}

#[derive(Clone, Debug)]
struct ContactDisplay {
    direction: Option<[f32; 3]>,
    center: [f32; 3],
    anchors: BTreeMap<u32, [f32; 3]>,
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
    preparation_ticks: u64,
    return_rate: Scalar,
    origin: [f32; 2],
    piece: usize,
    returning: Option<ReturnPath>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Overhead,
    UpperLeft,
    UpperRight,
    LowerLeft,
    LowerRight,
    Thrust,
    Punch,
}

impl Direction {
    pub(super) fn valid_for(self, item: Option<Gear>) -> bool {
        match self {
            Self::Punch => item.is_none(),
            Self::Thrust => matches!(item, Some(Gear::Sword | Gear::Dagger)),
            _ => matches!(item, Some(Gear::Sword | Gear::Dagger | Gear::Mace)),
        }
    }

    fn outward_ticks(self, item: Option<Gear>) -> usize {
        match item {
            Some(Gear::Sword) if self == Self::Thrust => 4,
            Some(Gear::Sword) => 5,
            Some(Gear::Mace) => 6,
            _ => 3,
        }
    }

    fn extends(self) -> bool {
        matches!(self, Self::Thrust | Self::Punch)
    }
}

#[derive(Clone, Copy)]
struct AttackPath {
    profile: &'static Sweep,
    scale: f64,
    aim: Aim,
    direction: Direction,
    ticks: usize,
}

struct ReturnPath {
    pose: Pose,
    // Position on the arc in ticks, including the fraction at contact.
    phase: Scalar,
}

impl WeaponState {
    pub(super) fn contact_display(
        &self,
        tick: u64,
        target: Option<u32>,
    ) -> Option<([f32; 3], Option<[f32; 3]>)> {
        let (at, impact) = self.impact.as_ref()?;
        if *at != tick {
            return None;
        }
        let display = &impact.display;
        let position = target
            .and_then(|id| display.anchors.get(&id))
            .copied()
            .unwrap_or(display.center);
        Some((position, display.direction))
    }

    pub fn active(&self) -> bool {
        self.stroke.is_some()
    }

    pub(super) fn phase(&self) -> &'static str {
        match self.frame.as_ref().map(|frame| frame.phase) {
            Some("Preparing") => "preparing",
            Some("Swing") => "swing",
            Some("Return" | "Contact") => "return",
            _ if self.active() => "preparing",
            _ => "ready",
        }
    }

    pub(super) fn direction(&self) -> Option<Direction> {
        self.stroke.as_ref().map(|stroke| stroke.path.direction)
    }

    fn prepare_sweep(
        &mut self,
        tick: u64,
        position: [f32; 2],
        map: &Map,
        stats: &mut ContactStats,
    ) -> Option<Stroke> {
        let stroke = self.stroke.as_mut()?;
        if tick <= stroke.started + stroke.preparation_ticks {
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

    // A monster lunge can move the wielder after the melee phase. Keep
    // the weapon on the same part of its path at the new shoulder.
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

fn shoulder(position: [f32; 2], yaw: f32, scale: f64) -> [f64; 3] {
    let side = right(yaw);
    let offset = (SHOULDER_SIDE * scale) as f32;
    [
        (position[0] + side[0] * offset) as f64,
        f64::from(SHOULDER) * scale,
        (position[1] + side[1] * offset) as f64,
    ]
}

fn ready_pose(body: &Body, in_combat: bool) -> Option<Frame> {
    let equipment = body.melee_equipment()?;
    if !body.parts.can_attack() || equipment.hands_occupied() {
        return None;
    }
    let scale = scale(body.parts.kind());
    let mut pivot = shoulder(body.position, body.yaw, scale);
    // A held guard places the blade across the front of the torso.
    // The idle stance keeps the weapon to the side and cannot intercept.
    let guarding = body.combat.guard_since.is_some();
    let low = guarding && body.low_guard;
    let item = equipment.melee();
    let (offset, reach, height, pitch, blade_yaw) = if low {
        pivot[1] -= 0.4 * scale;
        (0., 0.39, 0.63, -1.1, 0.86)
    } else if guarding {
        (0.06, 0.43, 1.04, 0.38, 1.36)
    } else if in_combat {
        match item {
            Some(Gear::Sword) => (-0.54, 0.46, 1.27, 0.82, 0.36),
            Some(Gear::Mace) => (-0.44, 0.33, 1.17, 1.32, 0.04),
            Some(Gear::Dagger) => (0.16, 0.31, 1.21, 0.52, -0.16),
            _ => (-0.26, 0.26, 1.39, 0.18, 0.),
        }
    } else {
        match item {
            Some(Gear::Sword | Gear::Mace) => (-0.45, 0.31, 1.06, 0.44, 0.22),
            Some(Gear::Dagger) => (0.42, 0.45, 1.29, -0.07, -0.42),
            _ if body.dialogue.is_some() => return None,
            _ => {
                let swing = (body.travel * 2.5).sin() * (body.travel_speed / 3.).clamp(0., 1.);
                let angle = 0.16 - 0.34 * swing;
                (0., 0.66 * angle.sin(), 1.36 - 0.66 * angle.cos(), -1.2, 0.)
            }
        }
    };
    let angle = f64::from(body.yaw) - offset;
    let (sin, cos) = angle.sin_cos();
    let rotation = tilted_rotation(f64::from(body.yaw) + blade_yaw, pitch);
    let pose = WeaponPose {
        grip: [
            pivot[0] - reach * scale * sin,
            height * scale,
            pivot[2] - reach * scale * cos,
        ],
        rotation: rotation.map(|value| value.sample()),
    };
    let profile = sweep(item);
    // Let the elbow bend slightly outward when carrying the weapon low.
    let side = right(body.yaw);
    let mut arm = arm(scale);
    arm.bend_direction = [0.55 * f64::from(side[0]), -1., 0.55 * f64::from(side[1])];
    let phase = if guarding { "Guard" } else { "Ready" };
    profile.frame(phase, 0., pivot, pose, scale, &arm).ok()
}

impl Body {
    pub(super) fn left_hand(&self, in_combat: bool) -> skeleton::LeftHand {
        use skeleton::LeftHand;
        let Some(equipment) = self.melee_equipment() else {
            return if self.character.is_some() {
                LeftHand::Occupied
            } else {
                LeftHand::Relaxed
            };
        };
        if equipment.left.is_some() {
            LeftHand::Occupied
        } else if !self.parts.can_attack() {
            LeftHand::Relaxed
        } else if matches!(equipment.melee(), Some(Gear::Sword | Gear::Mace)) {
            LeftHand::Support
        } else if in_combat
            || self.combat.preparing.is_some()
            || self.combat.weapon.active()
            || self.combat.weapon.frame.is_some()
            || self.combat.guard_since.is_some()
        {
            LeftHand::Raised
        } else {
            LeftHand::Relaxed
        }
    }

    fn weapon_frame(&self, in_combat: bool) -> Option<Frame> {
        if let Some(frame) = &self.combat.weapon.frame {
            return Some(frame.clone());
        }
        if let Some((aim, direction)) = self.combat.preparing {
            let item = self.melee_equipment()?.melee();
            let path = AttackPath::new(item, aim, direction, self.parts.kind());
            let start = path.pose(self.position, 0.);
            let blade = path.motion(start.clone(), start, 0., 0.).ok()?;
            return blade.frame(&Time::at(0.into()), "Preparing").ok();
        }
        ready_pose(self, in_combat)
    }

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
            left_hand: motion.left_hand,
            draw: motion
                .draw
                .map_or([0.; 3], |d| [d.strength, d.offset, d.pitch]),
            bow: self
                .character
                .as_ref()
                .is_some_and(|c| c.equipment.bow().is_some()),
            weapon: self
                .weapon_frame(self.in_combat)
                .map(|frame| frame.joints()),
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
        scale: f64,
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
            min_height: self.minimum_height(scale as f32),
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

struct Sweep {
    label: &'static str,
    // Local half-extents in metres, with the blade's length along Z.
    half: [f64; 3],
}

struct Sweeps {
    sword: Sweep,
    dagger: Sweep,
    mace: Sweep,
    fists: Sweep,
}

pub(super) fn reach(item: Option<Gear>, kind: Option<skeleton::Kind>) -> f32 {
    sweep(item).reach(scale(kind)) as f32
}

fn sweep(item: Option<Gear>) -> &'static Sweep {
    static SWEEPS: LazyLock<Sweeps> = LazyLock::new(|| Sweeps {
        sword: Sweep {
            label: "Sword",
            half: [0.045, 0.025, 0.34],
        },
        dagger: Sweep {
            label: "Dagger",
            half: [0.0315, 0.025, 0.2325],
        },
        mace: Sweep {
            label: "Mace",
            half: [0.063, 0.063, 0.285],
        },
        fists: Sweep {
            label: "Fists",
            half: [0.05, 0.05, 0.05],
        },
    });
    match item {
        Some(Gear::Sword) => &SWEEPS.sword,
        Some(Gear::Dagger) => &SWEEPS.dagger,
        Some(Gear::Mace) => &SWEEPS.mace,
        _ => &SWEEPS.fists,
    }
}

struct AimStep {
    path: AttackPath,
    begin: f64,
    end: f64,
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
        let scale = self.path.scale;
        self.path
            .profile
            .frame(phase, progress, shoulder, pose, scale, &arm(scale))
    }
}

struct SweepTarget {
    id: u32,
    body: Hitbox,
    kind: Option<skeleton::Kind>,
    start: skeleton::Input,
    end: skeleton::Input,
    blade: Option<Arc<BladeMotion>>,
    guard: Option<Motion>,
    attached: Vec<bool>,
    ready: bool,
    boxes: OnceLock<Vec<Motion>>,
    // Keep an unevaluated path until an incoming blade passes the broad phase.
    previous: Option<(Arc<SweepTarget>, Time)>,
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
            guard: None,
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

    fn guard_motion(&self, body: &Body, tick: u64) -> Option<Motion> {
        if !body.combat.guarding(tick) || !body.parts.can_attack() {
            return None;
        }
        let frame = ready_pose(body, true)?;
        let pose = |grip: [f64; 3], rotation: [f64; 4]| Pose {
            pivot: vector(grip),
            rotation: rotation.map(|value| Scalar::from_sample(value).unwrap()),
        };
        let end = pose(frame.grip, frame.blade.rotation);
        // A newly raised guard is active for this interval. A held guard
        // follows the hand from its previous confirmed pose.
        let mut start = match self.start.weapon {
            Some((_, _, grip, rotation)) if body.combat.guard_since != Some(tick) => {
                pose(grip, rotation)
            }
            _ => {
                let mut start = end.clone();
                for axis in [0, 2] {
                    start.pivot[axis] = &start.pivot[axis]
                        + &Scalar::from_sample(self.start.root[axis] - self.end.root[axis])
                            .unwrap();
                }
                start
            }
        };
        if start
            .rotation
            .iter()
            .zip(&end.rotation)
            .map(|(a, b)| a.sample() * b.sample())
            .sum::<f64>()
            < 0.
        {
            start.rotation = start.rotation.map(|v| -&v);
        }
        Motion::new(
            vector(frame.blade.half),
            vector([0., 0., -frame.blade.half[2]]),
            start,
            end,
        )
        .ok()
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

    // A stopped blade changes the arm's destination, even when its
    // wielder does not move. Only the remaining interval is revised.
    fn revised(self: &Arc<Self>, time: &Time, body: &Body) -> Self {
        let mut end = self.end;
        let current = body.skeleton_input();
        end.weapon = current.weapon;
        end.left_hand = current.left_hand;
        Self {
            id: self.id,
            body: self.body.clone(),
            kind: self.kind,
            start: self.start,
            end,
            blade: None,
            guard: None,
            attached: self.attached.clone(),
            ready: body.parts.can_attack(),
            boxes: OnceLock::new(),
            previous: Some((Arc::clone(self), time.clone())),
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
        if let Some((previous, time)) = &self.previous {
            let mut boxes = previous.boxes().to_vec();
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
            if matches!(kind, skeleton::Kind::Adventurer | skeleton::Kind::Goblin) {
                if let Some(blade) = &self.blade {
                    // Use the proposed sweep for both ends, regardless of which
                    // attacker's job runs first. No outcome has been applied yet.
                    for (input, fraction) in [(&mut start, 0), (&mut end, 1)] {
                        if let Ok((shoulder, pose, _)) = blade.sample(&Time::at(fraction.into())) {
                            if let Ok(arm) = arm(blade.path.scale).solve(shoulder, &pose) {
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

pub(super) fn lunge_guard(moving: &Motion, body: &Body, tick: u64) -> Option<Time> {
    let target = SweepTarget::new(0, body, None);
    let guard = target.guard_motion(body, tick)?;
    if !moving.may_overlap(&guard) {
        return None;
    }
    heavens_physics::first_contact(moving, &guard)
}

impl AimStep {
    fn swept_bounds(blade: &Motion) -> ([f64; 2], [f64; 2]) {
        let bounds = blade.bounds();
        ([bounds[0].0, bounds[2].0], [bounds[0].1, bounds[2].1])
    }

    fn compute_hitbox(&self) -> Result<BladeMotion, &'static str> {
        self.path
            .motion(self.from.clone(), self.to.clone(), self.begin, self.end)
    }
}

impl Sweep {
    fn reach(&self, scale: f64) -> f64 {
        GRIP * scale + 2. * self.half[2]
    }

    fn minimum_height(&self, scale: f32) -> f32 {
        let blade_drop = 2. * self.half[2] * MAX_DOWNWARD_PITCH.sin();
        ((SHOULDER - GRIP_DROP - MAX_SHOULDER_DROP) * scale - blade_drop as f32).max(0.)
    }

    fn pitch(&self, aim: Aim, scale: f32) -> f64 {
        let drop = f64::from(aim.height - (SHOULDER - GRIP_DROP) * scale);
        (drop / (2. * self.half[2]))
            .clamp(-1., 0.)
            .asin()
            .max(-MAX_DOWNWARD_PITCH)
    }
}

impl AttackPath {
    fn new(
        item: Option<Gear>,
        aim: Aim,
        direction: Direction,
        kind: Option<skeleton::Kind>,
    ) -> Self {
        Self {
            profile: sweep(item),
            scale: scale(kind),
            aim,
            direction,
            ticks: direction.outward_ticks(item),
        }
    }

    fn motion(
        self,
        from: Pose,
        to: Pose,
        begin: f64,
        end: f64,
    ) -> Result<BladeMotion, &'static str> {
        // The blade extends from the grip along local -Z. A thrust uses
        // the grip as the moving pivot, while both arcs pivot at the shoulder.
        let grip = if self.direction.extends() {
            [0.; 3]
        } else {
            [0., 0., -GRIP * self.scale]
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
        if !self.direction.extends() {
            return [0.; 3];
        }
        // Draw the elbow back, then extend the hand toward the centerline.
        // Both endpoints are inside the reach sphere, so the whole segment fits.
        let scale = self.scale as f32;
        let dy = f64::from(self.aim.height - SHOULDER * scale).max(-f64::from(GRIP_DROP * scale));
        let (sin, cos) = self.profile.pitch(self.aim, scale).sin_cos();
        let pull = 0.38 * (1. - t) * self.scale;
        let depth = GRIP * self.scale - pull * cos;
        let side = right(self.aim.yaw);
        let forward = forward(self.aim.yaw);
        [
            depth * f64::from(forward[0]) - SHOULDER_SIDE * self.scale * t * f64::from(side[0]),
            dy - pull * sin,
            depth * f64::from(forward[1]) - SHOULDER_SIDE * self.scale * t * f64::from(side[1]),
        ]
    }

    fn pose(self, position: [f32; 2], t: f64) -> Pose {
        self.pose_at(position, &Scalar::from_sample(t).unwrap())
    }

    fn pose_at(self, position: [f32; 2], t: &Scalar) -> Pose {
        let scale = self.scale as f32;
        let mut pivot = shoulder(position, self.aim.yaw, self.scale);
        let mut pitch = self.profile.pitch(self.aim, scale);
        if self.aim.height < (SHOULDER - GRIP_DROP) * scale {
            pivot[1] = f64::from(self.aim.height + GRIP_DROP * scale)
                - 2. * self.profile.half[2] * pitch.sin();
        }
        let offset = self.pivot_offset(t.sample());
        let interpolate = |start: [Scalar; 4], end: [Scalar; 4]| {
            std::array::from_fn(|i| &start[i] + &(&(&end[i] - &start[i]) * t))
        };
        let rotation = match self.direction {
            Direction::Overhead => {
                let reach = self.profile.reach(self.scale);
                let height = f64::from(self.aim.height);
                pivot[1] = (height + reach * 0.75).clamp(
                    f64::from((SHOULDER - MAX_SHOULDER_DROP) * scale),
                    f64::from(SHOULDER * scale),
                );
                pitch = ((height - pivot[1]) / reach).clamp(-1., 1.).asin();
                let end = (pitch - 0.16).min(-0.23);
                let yaw = f64::from(self.aim.yaw) + (SHOULDER_SIDE * self.scale).atan2(reach);
                interpolate(tilted_rotation(yaw, 0.95), tilted_rotation(yaw, end))
            }
            Direction::Thrust | Direction::Punch => tilted_rotation(f64::from(self.aim.yaw), pitch),
            side => {
                // Both diagonals cross the locked aim at mid-stroke. Lower
                // cuts rise from below, with the floor limiting the windup.
                let sign = if matches!(side, Direction::UpperLeft | Direction::LowerLeft) {
                    1.
                } else {
                    -1.
                };
                let upper = matches!(side, Direction::UpperLeft | Direction::UpperRight);
                let radius = self.profile.reach(self.scale);
                let height = f64::from(self.aim.height);
                pivot[1] = height.clamp(
                    f64::from((SHOULDER - MAX_SHOULDER_DROP) * scale),
                    f64::from(SHOULDER * scale),
                );
                let center = ((height - pivot[1]) / radius).clamp(-0.85, 0.85).asin();
                let delta = if upper { 0.47 } else { -0.47 };
                let low = ((0.09 - pivot[1]) / radius).clamp(-1., 0.).asin();
                let yaw = f64::from(self.aim.yaw) + (SHOULDER_SIDE * self.scale).atan2(radius);
                let start = tilted_rotation(yaw + sign * 0.85, (center + delta).max(low));
                let end = tilted_rotation(yaw - sign * 0.85, (center - delta).max(low));
                interpolate(start, end)
            }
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
    weapon: Arc<BladeMotion>,
    targets: Vec<Arc<SweepTarget>>,
}

enum Contact {
    Wall(usize),
    Blade(u32),
    Guard(u32, Option<Defense>),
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
    fn display(&self, frame: &Frame, time: &Time, contacts: &[Contact]) -> ContactDisplay {
        let fraction = time.exact_value().sample();
        let sample = |t: f64| {
            let t = Scalar::from_sample(t).unwrap();
            self.weapon
                .body()
                .center(&t)
                .map(|axis| axis.sample() as f32)
        };
        let before = sample((fraction - 0.001).max(0.));
        let after = sample((fraction + 0.001).min(1.));
        let direction = unit_direction(std::array::from_fn(|i| after[i] - before[i]));
        let mut anchors = BTreeMap::new();
        for contact in contacts {
            let id = match *contact {
                Contact::Body(id, _) | Contact::Guard(id, _) | Contact::Blade(id) => id,
                Contact::Wall(_) => continue,
            };
            let Some(target) = self.targets.iter().find(|target| target.id == id) else {
                continue;
            };
            let shape = match *contact {
                Contact::Body(_, index) => target.boxes().get(index),
                Contact::Guard(..) => target.guard.as_ref(),
                Contact::Blade(_) => target.blade.as_ref().map(|blade| blade.body()),
                Contact::Wall(_) => None,
            };
            let Some(shape) = shape else {
                continue;
            };
            // Project the contacted box center onto the blade's length. This
            // is a visual anchor, independent of exact collision decisions.
            let center = shape.center(&time.exact_value()).map(|v| v.sample());
            let axis: [f64; 3] = std::array::from_fn(|i| frame.blade.center[i] - frame.grip[i]);
            let projection = (0..3)
                .map(|i| (center[i] - frame.grip[i]) * axis[i])
                .sum::<f64>();
            let length = axis.iter().map(|d| d * d).sum::<f64>();
            if length <= f64::EPSILON {
                continue;
            }
            let along = (projection / length).clamp(0., 2.);
            let anchor = std::array::from_fn(|i| (frame.grip[i] + along * axis[i]) as f32);
            anchors.entry(id).or_insert(anchor);
        }
        ContactDisplay {
            direction,
            center: frame.blade.center.map(|v| v as f32),
            anchors,
        }
    }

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
}

impl SolvedSweep {
    fn find_contacts(
        &mut self,
        walls: &[Motion],
        start: &Time,
        revised: Option<&std::collections::BTreeSet<u32>>,
    ) {
        let before = Instant::now();
        let blade = self.job.weapon.body();
        let (min, max) = AimStep::swept_bounds(blade);
        if revised.is_none() {
            for (index, wall) in walls.iter().enumerate() {
                if blade.may_overlap(wall) {
                    if let Some(time) = first_contact_from(blade, wall, start) {
                        self.events.push((time, Contact::Wall(index)));
                    }
                }
            }
        }
        for target in &self.job.targets {
            if revised.is_some_and(|ids| !ids.contains(&target.id)) {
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
            if let Some(guard) = &target.guard {
                if blade.may_overlap(guard) {
                    if let Some(time) = first_contact_from(blade, guard, start) {
                        self.events.push((time, Contact::Guard(target.id, None)));
                    }
                }
            }
            if target.overlaps(min, max) {
                self.candidates += 1;
                for (time, index) in target.contacts(blade, start, revised.is_some()) {
                    self.events.push((time, Contact::Body(target.id, index)));
                }
            }
        }
        self.solve_ms += before.elapsed().as_secs_f64() * 1000.;
    }
}

fn solve_sweeps(jobs: Vec<SweepJob>, walls: &[Motion]) -> Vec<SolvedSweep> {
    // A single sweep needs no dispatch. Even two nearby blades can
    // each require exact contacts with several moving parts.
    if jobs.len() <= 1 {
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
        let phase = (&current.phase - &(duration * &self.return_rate)).max(0.into());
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
        phase * &Scalar::ratio(1, self.path.ticks as i64)
    }

    fn next_step(&self, position: [f32; 2]) -> AimStep {
        let begin = self.piece as f64 / self.path.ticks as f64;
        let end = (self.piece + 1) as f64 / self.path.ticks as f64;
        AimStep {
            path: self.path,
            begin,
            end,
            from: self.path.pose(self.origin, begin),
            to: self.path.pose(position, end),
        }
    }

    fn advance(
        &mut self,
        position: [f32; 2],
        weapon: &BladeMotion,
        contact: Option<&Time>,
    ) -> Result<Frame, &'static str> {
        let returning = contact.is_some() || self.piece + 1 == self.path.ticks;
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

    pub(super) fn start_melee(
        &mut self,
        id: u32,
        aim: Aim,
        direction: Direction,
        strike: Strike,
        riposte: bool,
    ) {
        let path = AttackPath::new(
            strike.weapon,
            aim,
            direction,
            self.entities[&id].body().parts.kind(),
        );
        let agility = self.entities[&id].body().stats.agility.saturating_sub(1);
        let recovery = (1. - 0.02 * f64::from(agility)).max(0.5);
        let return_rate = Scalar::from_sample(1. / recovery).unwrap();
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
                path,
                preparation_ticks: u64::from(!riposte),
                return_rate,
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

        // Earliest event at the back. A reversal can introduce a new
        // contact at the same time after the original group has resolved.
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
                    Contact::Guard(id, _) => {
                        if self.entities[id].body().combat.guarding(self.tick) {
                            contacts
                                .entry(*attacker)
                                .or_default()
                                .push(Contact::Guard(*id, None));
                        }
                    }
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
            // Charge simultaneous interceptions together. An exhausted
            // defender cannot block one of two tied attacks by actor ID.
            let mut guards = BTreeMap::<u32, u32>::new();
            for (&attacker, group) in &mut contacts {
                if group
                    .iter()
                    .any(|c| matches!(c, Contact::Wall(_) | Contact::Blade(_)))
                {
                    group.retain(|c| !matches!(c, Contact::Guard(..)));
                    continue;
                }
                group.retain(|contact| {
                    let Contact::Guard(defender, _) = *contact else {
                        return true;
                    };
                    let source = self.entities[&attacker].body();
                    let victim = self.entities[&defender].body();
                    if self.protected_contact(defender, self.map.safe(source.position))
                        || source.team.is_some() && source.team == victim.team
                    {
                        return false;
                    }
                    *guards.entry(defender).or_default() += 1;
                    true
                });
            }
            for (id, count) in guards {
                let defense = self.intercept_guard(id, count);
                for (&attacker, group) in &mut contacts {
                    group.retain_mut(|contact| {
                        let Contact::Guard(target, outcome) = contact else {
                            return true;
                        };
                        if *target != id {
                            return true;
                        }
                        if defense != Defense::Break {
                            *outcome = Some(defense);
                            return true;
                        }
                        // Keep the remaining trajectory and body contacts after a break.
                        let job = &active[&attacker].job;
                        let event = self.record_event(
                            attacker,
                            job.stroke.strike,
                            self.tick,
                            "blocked",
                            Some(id),
                        );
                        event.defense = Some(defense);
                        if let Ok(frame) = job.weapon.frame(&time, "Contact") {
                            let display = job.display(&frame, &time, std::slice::from_ref(contact));
                            event.direction = display.direction;
                            event.position =
                                display.anchors.get(&id).copied().unwrap_or(display.center);
                        }
                        false
                    });
                }
            }
            contacts.retain(|_, group| !group.is_empty());
            let mut hits = Vec::new();
            let mut revised = std::collections::BTreeSet::new();
            for (id, contacts) in contacts {
                revised.insert(id);
                let sweep = active.remove(&id).unwrap();
                self.apply_sweep(sweep, Some(&time), contacts, &mut hits);
            }
            self.resolve_melee_group(&hits);
            for hit in &hits {
                if !self.entities[&hit.target].body().parts.can_attack() {
                    revised.insert(hit.target);
                }
            }
            active.retain(|&id, _| {
                let body = self.entities[&id].body();
                body.combat.health.hp > 0 && body.parts.can_attack()
            });
            if active.is_empty() {
                break;
            }
            if !revised.is_empty() {
                self.refresh_sweeps(&mut active, &mut timeline, &walls, &time, &revised);
            }
        }
        for sweep in active.into_values() {
            self.apply_sweep(sweep, None, Vec::new(), &mut Vec::new());
        }
    }

    // A changed arm invalidates incoming contacts even without displacement.
    fn refresh_sweeps(
        &mut self,
        active: &mut BTreeMap<u32, SolvedSweep>,
        timeline: &mut Vec<(Time, u32, Contact)>,
        walls: &[Motion],
        time: &Time,
        revised: &std::collections::BTreeSet<u32>,
    ) {
        let mut targets = BTreeMap::new();
        for sweep in active.values() {
            for target in &sweep.job.targets {
                if revised.contains(&target.id) {
                    targets.entry(target.id).or_insert_with(|| {
                        Arc::new(target.revised(time, self.entities[&target.id].body()))
                    });
                }
            }
        }
        // A stationary reversal leaves other joints on their original
        // trajectories. Preserve those events, including later body hits.
        timeline.retain(|(_, attacker, event)| {
            active.contains_key(attacker)
                && match event {
                    Contact::Wall(_) => true,
                    Contact::Blade(id) | Contact::Guard(id, _) => !revised.contains(id),
                    Contact::Body(id, index) => {
                        !revised.contains(id) || !targets[id].boxes()[*index].revised_at(time)
                    }
                }
        });
        // Reuse shared target poses and commit results in actor order, as
        // for the original batch. No worker changes the live world.
        let mut jobs = Vec::new();
        for sweep in active.values_mut() {
            let mut changed = false;
            let (min, max) = AimStep::swept_bounds(sweep.job.weapon.body());
            for target in &mut sweep.job.targets {
                if let Some(updated) = targets.get(&target.id) {
                    *target = Arc::clone(updated);
                    changed |= target.overlaps(min, max);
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
        if jobs.len() <= 1 {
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
            // A strike whose initial pose already penetrates terrain cannot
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
                        let body = entity.body();
                        let mut target = SweepTarget::new(other, body, blades.get(&other).cloned());
                        target.guard = target.guard_motion(body, self.tick);
                        Arc::new(target)
                    })
                    .clone()
            })
            .collect()
    }

    fn apply_sweep(
        &mut self,
        mut sweep: SolvedSweep,
        time: Option<&Time>,
        contacts: Vec<Contact>,
        hits: &mut Vec<MeleeHit>,
    ) {
        let attacker = sweep.job.attacker;
        let position = sweep.job.position;
        if time.is_some_and(|time| *time < Time::at(1.into())) {
            self.contacts.revisions += 1;
        }
        let combat = &mut self.entities.get_mut(&attacker).unwrap().body_mut().combat;
        let strike = sweep.job.stroke.strike;
        let origin = sweep.job.stroke.origin;
        let Ok(frame) = sweep.job.stroke.advance(position, &sweep.job.weapon, time) else {
            combat.report(self.tick, strike.name, "blocked", None, 0);
            combat.weapon = Default::default();
            return;
        };
        let state = &mut combat.weapon;
        state.solve_ms = Some(sweep.solve_ms);
        let returning = sweep.job.stroke.returning.is_some();
        let progress = frame.progress;
        if let Some(time) = time {
            state.impact = Some((
                self.tick,
                Impact {
                    shoulder: frame.shoulder,
                    elbow: frame.elbow,
                    grip: frame.grip,
                    rotation: frame.blade.rotation,
                    fraction: time.exact_value().sample(),
                    display: sweep.job.display(&frame, time, &contacts),
                },
            ));
        }
        state.stroke = Some(sweep.job.stroke);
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
        let guard = contacts.iter().find_map(|contact| match contact {
            Contact::Guard(id, Some(defense)) => Some((*id, *defense)),
            _ => None,
        });
        if wall.is_some() || blade.is_some() || guard.is_some() {
            state.contact = wall
                .map(|index| format!("Wall {}", index + 1))
                .or_else(|| blade.map(|other| format!("Blade {other}")))
                .or_else(|| guard.map(|(other, _)| format!("Guard {other}")));
            combat.report(
                self.tick,
                strike.name,
                "blocked",
                guard.map(|(id, _)| id),
                0,
            );
            if let Some((defender, defense)) = guard {
                let event =
                    self.record_event(attacker, strike, self.tick, "blocked", Some(defender));
                event.defense = Some(defense);
            }
            if let Some(index) = wall {
                let surface = match index.checked_sub(self.map.obstacles.len()) {
                    None => ImpactSurface::Obstacle,
                    Some(0) => ImpactSurface::Ground,
                    Some(_) => ImpactSurface::Edge,
                };
                let event = self.record_event(attacker, strike, self.tick, "blocked", None);
                event.surface = Some(surface);
                if matches!(surface, ImpactSurface::Ground) {
                    event.position[1] = 0.;
                }
            }
            // Both blades reverse, but the pair produces one contact event.
            for contact in &contacts {
                if let Contact::Blade(id) = *contact {
                    if attacker < id {
                        self.record_event(attacker, strike, self.tick, "blocked", Some(id))
                            .defense = Some(Defense::Clash);
                    }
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

    fn resolve_melee_group(&mut self, hits: &[MeleeHit]) {
        // Decide every strike from the same pre-impact state. A lethal hit
        // cannot cancel a strike that connected at the same instant.
        let eligible: Vec<_> = hits
            .iter()
            .filter_map(|hit| {
                self.check_melee_hit(hit)
                    .map(|from_behind| (hit, from_behind))
            })
            .collect();
        for (hit, from_behind) in eligible {
            let (attacker, target, strike) = (hit.attacker, hit.target, hit.strike);
            let event = self.resolve_hit(attacker, target, strike, false, &hit.parts);
            event.from_behind = from_behind;
            let outcome = event.action_result(strike);
            self.entities
                .get_mut(&attacker)
                .unwrap()
                .body_mut()
                .combat
                .last_action = Some(outcome);
        }
    }

    fn check_melee_hit(&mut self, hit: &MeleeHit) -> Option<bool> {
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
            self.record_event(attacker, strike, self.tick, reason, Some(target));
            let combat = &mut self.entities.get_mut(&attacker).unwrap().body_mut().combat;
            combat.last_action = Some(outcome);
            return None;
        }

        let direction = sub(victim.position, source.position);
        let from_behind = dot(direction, forward(victim.yaw)) > 0.;
        Some(from_behind)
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
                    let mut frame = body.weapon_frame(self.in_combat(id));
                    if let (Some(frame), Some((tick, impact))) = (&mut frame, &state.impact) {
                        if *tick == self.tick {
                            frame.impact = Some(impact.clone());
                        }
                    }
                    ActorDebug {
                        id,
                        body: actor_box(body),
                        frame,
                        solving: state.stroke.as_ref().is_some_and(|s| {
                            s.preparation_ticks != 0 && s.started + 1 == self.tick
                        }),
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
            guard: None,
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
            guard: None,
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

    fn strike(world: &mut Instance, id: u32, direction: Direction, yaw: f32, height: f32) {
        world.act(
            id,
            Input::Melee(crate::command::Melee::Release {
                direction,
                yaw,
                height,
            }),
        );
    }

    #[test]
    fn goblin_mace_keeps_its_full_blade_and_reachable_grip() {
        let kind = Some(skeleton::Kind::Goblin);
        let mace = Some(Gear::Mace);
        let scale = scale(kind);
        assert!((reach(mace, kind) - 0.895).abs() < 0.001);
        for height in [0., 0.9, 1.19] {
            let aim = Aim { yaw: 0.6, height };
            assert!(aim.reachable(mace, kind));
            for direction in [
                Direction::Overhead,
                Direction::UpperLeft,
                Direction::UpperRight,
                Direction::LowerLeft,
                Direction::LowerRight,
            ] {
                let path = AttackPath::new(mace, aim, direction, kind);
                for step in 0..path.ticks {
                    let start = step as f64 / path.ticks as f64;
                    let end = (step + 1) as f64 / path.ticks as f64;
                    let position = [1., -2.];
                    let blade = path
                        .motion(
                            path.pose(position, start),
                            path.pose(position, end),
                            start,
                            end,
                        )
                        .unwrap();
                    let frame = blade.frame(&Time::at(1.into()), "Swing").unwrap();
                    assert_eq!(frame.blade.half, sweep(mace).half);
                    for (a, b) in [(frame.shoulder, frame.elbow), (frame.elbow, frame.grip)] {
                        let length = a
                            .iter()
                            .zip(b)
                            .map(|(x, y)| (x - y).powi(2))
                            .sum::<f64>()
                            .sqrt();
                        assert!((length - skeleton::ARM_LENGTH * scale).abs() < 1e-10);
                    }
                }
            }
        }
        for height in [-0.01, 1.2] {
            assert!(!Aim { yaw: 0., height }.reachable(mace, kind));
        }
    }

    #[test]
    fn goblin_guard_intercepts_a_low_thrust() {
        let (mut world, _, _) = duel();
        let id = world
            .create(
                serde_json::from_value(serde_json::json!({
                    "item": "goblin", "alias": "goblin", "position": [0., 1.]
                }))
                .unwrap(),
                false,
            )
            .unwrap();
        let body = world.entities.get_mut(&id).unwrap().body_mut();
        let ready = ready_pose(body, true).unwrap();
        assert_eq!(ready.blade.label, "Mace");
        body.combat.guard_since = Some(0);
        let frame = ready_pose(body, true).unwrap();
        assert_eq!(frame.phase, "Guard");
        let probe = Motion::segment(vector([0., 0.8, 0.]), vector([0., 0.8, 1.]));
        assert!(lunge_guard(&probe, body, 0).is_some());
    }

    #[test]
    fn every_weapon_path_can_prepare_swing_and_return() {
        for (gear, direction, ticks) in [
            (None, Direction::Punch, 3),
            (Some(Gear::Dagger), Direction::Thrust, 3),
            (Some(Gear::Dagger), Direction::UpperLeft, 3),
            (Some(Gear::Sword), Direction::Thrust, 4),
            (Some(Gear::Sword), Direction::Overhead, 5),
            (Some(Gear::Sword), Direction::UpperRight, 5),
            (Some(Gear::Sword), Direction::LowerLeft, 5),
            (Some(Gear::Mace), Direction::LowerRight, 6),
        ] {
            let (mut world, first, second) = duel();
            world.entities.get_mut(&second).unwrap().body_mut().position = [-4., -4.];
            let body = world.entities.get_mut(&first).unwrap().body_mut();
            body.character.as_mut().unwrap().equipment.right = gear;
            strike(&mut world, first, direction, 0., 1.2);
            world.step();
            let weapon = &world.entities[&first].body().combat.weapon;
            assert_eq!(weapon.phase(), "preparing", "{direction:?}");
            for _ in 0..ticks {
                world.step();
                assert_eq!(world.outgoing, [first], "{direction:?}");
            }
            assert_eq!(
                world.entities[&first].body().combat.weapon.phase(),
                "return"
            );
            for _ in 0..ticks {
                world.step();
            }
            assert!(!world.entities[&first].body().combat.weapon.active());
            assert!(world.hits.is_empty());
        }
    }

    #[test]
    fn a_lunge_displaces_an_active_weapon_without_advancing_its_progress() {
        let (mut world, first, _) = duel();
        strike(&mut world, first, Direction::Thrust, 0., 1.2);
        world.step();
        world.step();
        let body = world.entities[&first].body();
        let frame = body.combat.weapon.frame.clone().unwrap();
        world.knockback(first, [1., 0.], 0.25);
        let body = world.entities[&first].body();
        let shifted = body.combat.weapon.frame.as_ref().unwrap();
        assert_eq!(shifted.progress, frame.progress);
        assert_ne!(shifted.shoulder, frame.shoulder);
        assert_eq!(
            body.combat.weapon.stroke.as_ref().unwrap().origin,
            body.position
        );
    }

    #[test]
    fn guard_intercepts_the_blade_or_breaks_without_stopping_the_stroke() {
        for reverse in [false, true] {
            for stamina in [100, 4] {
                let (mut world, first, second) = duel();
                let (attacker, defender) = if reverse {
                    (second, first)
                } else {
                    (first, second)
                };
                let body = world.entities.get_mut(&attacker).unwrap().body_mut();
                body.position = [-4., 1.];
                body.character.as_mut().unwrap().equipment.right = Some(Gear::Sword);
                let body = world.entities.get_mut(&defender).unwrap().body_mut();
                body.position = [-4., -0.1];
                body.yaw = std::f32::consts::PI;
                body.combat.stamina = stamina;
                world.act(defender, Input::Guard(true));
                for _ in 0..3 {
                    world.step();
                }
                strike(&mut world, attacker, Direction::Thrust, 0., 1.2);
                for _ in 0..5 {
                    if world.tick == 4 {
                        world.act(defender, Input::Guard(true));
                    }
                    world.step();
                }
                let body = world.entities[&defender].body();
                if stamina >= 10 {
                    assert!(
                        world.hits.is_empty(),
                        "{:?} {:?}",
                        world.hits,
                        body.weapon_frame(true)
                    );
                    assert_eq!(body.combat.stamina, 90);
                } else {
                    assert_eq!(body.combat.stamina, 0);
                    assert!(body.combat.guard_since.is_none());
                    assert!(body.combat.health.hp < 100);
                }
            }
        }
    }

    #[test]
    fn timed_sword_block_opens_a_riposte_without_an_extra_preparation_tick() {
        let (mut world, first, second) = duel();
        for (id, team) in [(first, 1), (second, 2)] {
            world.entities.get_mut(&id).unwrap().body_mut().team = Some(team);
        }
        let defender = world.entities.get_mut(&second).unwrap().body_mut();
        defender.position = [-4., -0.1];
        defender.yaw = std::f32::consts::PI;
        assert!(world.in_combat(first) && world.in_combat(second));
        strike(&mut world, first, Direction::Thrust, 0., 1.2);
        world.step();
        world.act(second, Input::Guard(true));
        world.step();
        let body = world.entities[&second].body();
        assert_eq!(body.combat.stamina, 100);
        assert_eq!(body.combat.riposte_until, world.tick + 3);
        assert!(world.hits.is_empty());
        strike(
            &mut world,
            second,
            Direction::Thrust,
            std::f32::consts::PI,
            1.2,
        );
        world.step();
        assert_eq!(world.outgoing, [second]);
        assert_eq!(world.entities[&second].body().combat.stamina, 88);
        assert!(world
            .hits
            .iter()
            .any(|hit| hit.source_id == second && hit.target_id == first));
    }

    #[test]
    fn a_low_guard_intercepts_a_lunge_before_body_contact() {
        let (mut world, defender, other) = duel();
        world.remove(other);
        let body = world.entities.get_mut(&defender).unwrap().body_mut();
        body.position = [-4., 1.];
        body.character.as_mut().unwrap().equipment.right = Some(Gear::Dagger);
        let monster = world
            .create(
                serde_json::from_value(serde_json::json!({
                    "item": "guard", "alias": "opponent", "position": [-4., 0.]
                }))
                .unwrap(),
                false,
            )
            .unwrap();
        world.act(defender, Input::Guard(true));
        world.step();
        let body = world.entities[&defender].body();
        assert_eq!(body.combat.health.hp, 100);
        assert_eq!(body.combat.riposte_until, world.tick + 3);
        assert_eq!(body.combat.stamina, 100);
        assert!(world
            .combat_events
            .iter()
            .any(|e| e.source_id == monster && e.result == "blocked"));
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
            guard: None,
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
            strike(&mut world, first, Direction::Thrust, 0., 1.2);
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
        world.entities.get_mut(&second).unwrap().body_mut().position = [-4., -0.9];
        for (id, yaw) in [(first, 0.), (second, std::f32::consts::PI)] {
            let body = world.entities.get_mut(&id).unwrap().body_mut();
            body.character.as_mut().unwrap().equipment.right = Some(Gear::Sword);
            strike(&mut world, id, Direction::Thrust, yaw, 1.2);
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
        assert_eq!(shifted.shoulder, shoulder(body.position, 0., 1.));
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
    fn a_blade_starting_inside_the_map_edge_cannot_get_stuck() {
        let position = [7.5, 1.];
        let (mut world, attacker, _) = duel();
        let body = world.entities.get_mut(&attacker).unwrap().body_mut();
        body.position = position;
        body.character.as_mut().unwrap().equipment.right = Some(Gear::Sword);
        strike(&mut world, attacker, Direction::UpperRight, 0., 1.2);
        world.step();
        world.step();
        let combat = &world.entities[&attacker].body().combat;
        assert!(!combat.weapon.active(), "{position:?}");
        assert_eq!(combat.last_action.as_ref().unwrap().result, "blocked");
        assert!(world.hits.is_empty());
    }

    #[test]
    fn low_cuts_keep_the_blade_above_the_floor() {
        let (mut world, attacker, _) = duel();
        strike(&mut world, attacker, Direction::LowerRight, 0., 0.);
        for _ in 0..6 {
            world.step();
            let frame = world.entities[&attacker]
                .body()
                .weapon_frame(false)
                .unwrap();
            assert!(frame.blade.motion().bounds()[1].0 > 0.);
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
        strike(&mut world, attacker, Direction::Thrust, 0., 1.2);
        for _ in 0..4 {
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
