use super::{
    combat::Strike,
    entity::Body,
    rpg::Gear,
    shape::{dot, forward, right, sub},
    Instance, TICK_HZ,
};
use heavens_physics::{
    first_contact, Arm, Motion, Pose, Scalar, Time, Vector, WeaponMotion, WeaponPose,
};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use std::time::Instant;

const SHOULDER: f32 = 1.36;
const GRIP: f64 = 0.48;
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
    #[serde(skip)]
    position: [f32; 2],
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
}

#[derive(Default)]
pub(super) struct WeaponState {
    stroke: Option<Stroke>,
    frame: Option<Frame>,
    contact: Option<String>,
    fraction: Option<f64>,
    solve_ms: Option<f64>,
}

struct Stroke {
    strike: Strike,
    aim: Slash,
    started: u64,
    origin: [f32; 2],
    path: Vec<Frame>,
    returning: bool,
}

impl WeaponState {
    pub fn active(&self) -> bool {
        self.stroke.is_some()
    }
}

impl Frame {
    fn translated(mut self, position: [f32; 2]) -> Self {
        let delta = sub(position, self.position);
        for point in [
            &mut self.shoulder,
            &mut self.elbow,
            &mut self.grip,
            &mut self.blade.center,
        ] {
            point[0] += f64::from(delta[0]);
            point[2] += f64::from(delta[1]);
        }
        self.position = position;
        self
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

fn ready_pose(body: &Body) -> Option<Frame> {
    let equipment = body.character.as_ref()?.equipment;
    if equipment.bow().is_some() {
        return None;
    }
    let profile = sweep(equipment.melee());
    let pivot = shoulder(body.position, body.yaw);
    let offset = [
        pivot[0] - body.position[0] as f64,
        0.,
        pivot[2] - body.position[1] as f64,
    ];
    let angle = body.yaw as f64 - std::f64::consts::FRAC_PI_3;
    let (sin, cos) = angle.sin_cos();
    let (s, c) = (angle / 2.).sin_cos();
    let pose = WeaponPose {
        grip: [pivot[0] - GRIP * sin, 1.2, pivot[2] - GRIP * cos],
        rotation: [c, 0., s, 0.],
    };
    profile.frame("Ready", 0., pivot, pose, offset).ok()
}

impl Sweep {
    fn frame(
        &self,
        phase: &'static str,
        progress: f64,
        pivot: [f64; 3],
        pose: WeaponPose,
        offset: [f64; 3],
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
            position: [(pivot[0] - offset[0]) as f32, (pivot[2] - offset[2]) as f32],
        })
    }
}

// Each weapon owns its local box and the swept volume of that box per tick.
// Each outward stroke spans six simulation ticks.
const DEFAULT_TICKS: usize = TICK_HZ as usize * 6 / 10;
const ARC: f64 = 2. * std::f64::consts::PI / 3.;

struct Sweep {
    label: &'static str,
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

    fn motion(&self, grip: [f64; 3], start: Pose, end: Pose) -> Result<Motion, &'static str> {
        Motion::new(
            vector(self.half),
            vector([0., grip[1], grip[2] - self.half[2]]),
            start,
            end,
        )
    }
}

impl Piece {
    fn overlaps(&self, b: &Hitbox, aim: Slash, start: &Pose, end: &Pose, profile: &Sweep) -> bool {
        let (sin, cos) = f64::from(aim.yaw).sin_cos();
        let [x, z] = self.center;
        let [a, h, c] = self.half;
        let center = [x * cos + z * sin, -x * sin + z * cos];
        let half = [a * cos.abs() + c * sin.abs(), a * sin.abs() + c * cos.abs()];
        if aim.height < SHOULDER - 0.4 {
            let radius = GRIP + 2. * profile.half[2] + profile.half[0];
            return b.center[1] + b.half[1] >= f64::from(aim.height) - h
                && [0, 2].into_iter().all(|i| {
                    let from = start.pivot[i].sample();
                    let to = end.pivot[i].sample();
                    let extent = radius + b.half[0].hypot(b.half[2]);
                    from.min(to) - extent <= b.center[i] && b.center[i] <= from.max(to) + extent
                });
        }
        (f64::from(aim.height) - b.center[1]).abs() <= h + b.half[1] + 0.000001
            && [0, 2].into_iter().all(|i| {
                let from = start.pivot[i].sample() + center[i / 2];
                let to = end.pivot[i].sample() + center[i / 2];
                let extent = half[i / 2] + b.half[0].hypot(b.half[2]);
                from.min(to) - extent <= b.center[i] && b.center[i] <= from.max(to) + extent
            })
    }
}

impl Sweep {
    fn minimum_height(&self) -> f32 {
        SHOULDER - 0.4 - (2. * self.half[2]) as f32
    }

    fn pitch(&self, aim: Slash) -> f64 {
        let drop = f64::from(aim.height - (SHOULDER - 0.4));
        (drop / (2. * self.half[2])).clamp(-1., 0.).asin()
    }

    fn pose(&self, aim: Slash, position: [f32; 2], t: f64) -> Pose {
        let start = slash_rotation(aim.yaw, -1);
        let end = slash_rotation(aim.yaw, 1);
        let t = Scalar::from_sample(t).unwrap();
        let mut rotation = std::array::from_fn(|i| &start[i] + &(&(&end[i] - &start[i]) * &t));
        // A low target requires a downward blade. The grip follows the
        // same rotation so the wrist stays within the arm's reach.
        if aim.height < SHOULDER - 0.4 {
            let (sin, cos) = (self.pitch(aim) / 2.).sin_cos();
            let s = Scalar::from_sample(sin).unwrap();
            let c = Scalar::from_sample(cos).unwrap();
            let [w, _, y, _] = rotation;
            rotation = [&w * &c, &w * &s, &y * &c, -&(&y * &s)];
        }
        Pose {
            pivot: vector(shoulder(position, aim.yaw)),
            rotation,
        }
    }

    fn grip_offset(&self, aim: Slash) -> [f64; 3] {
        let dy = f64::from(aim.height - SHOULDER).max(-0.4);
        let (sin, cos) = self.pitch(aim).sin_cos();
        [0., dy * cos - GRIP * sin, -dy * sin - GRIP * cos]
    }
}

struct Contact {
    target: Option<u32>,
    label: String,
}

impl Stroke {
    fn advance(
        &mut self,
        position: [f32; 2],
        walls: &[Hitbox],
        targets: &[(u32, Hitbox)],
    ) -> Result<(Frame, Option<Contact>), &'static str> {
        let profile = sweep(self.strike.weapon);
        let index = self.path.len();
        let piece = &profile.pieces[index];
        let begin = if index == 0 {
            0.
        } else {
            profile.pieces[index - 1].end
        };
        let from = profile.pose(self.aim, self.origin, begin);
        let to = profile.pose(self.aim, position, piece.end);
        let grip = profile.grip_offset(self.aim);
        let weapon = WeaponMotion::new(
            profile.motion(grip, from.clone(), to.clone())?,
            vector(grip),
        );
        let mut first: Option<(Time, Contact)> = None;
        for (id, box_) in walls
            .iter()
            .map(|b| (None, b))
            .chain(targets.iter().map(|(id, b)| (Some(*id), b)))
        {
            if !piece.overlaps(box_, self.aim, &from, &to, profile) {
                continue;
            }
            if let Some(time) = first_contact(weapon.body(), &box_.motion()) {
                if first.as_ref().is_none_or(|(earliest, _)| time < *earliest) {
                    first = Some((
                        time,
                        Contact {
                            target: id,
                            label: box_.label.clone(),
                        },
                    ));
                }
            }
        }
        let (time, contact) = match first {
            Some((time, contact)) => (time, Some(contact)),
            None => (Time::at(1.into()), None),
        };
        let progress = begin + (piece.end - begin) * time.exact_value().sample();
        let (pivot, pose) = weapon.sample_world(&time)?;
        self.returning = contact.is_some() || index + 1 == profile.pieces.len();
        let phase = if self.returning { "Contact" } else { "Swing" };
        let pivot = pivot.map(|v| v.sample());
        let offset = right(self.aim.yaw);
        let frame = profile.frame(
            phase,
            progress,
            pivot,
            pose,
            [f64::from(offset[0] * 0.2), 0., f64::from(offset[1] * 0.2)],
        )?;
        self.origin = position;
        if !self.returning {
            self.path.push(frame.clone());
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
                path: Vec::new(),
                returning: false,
            }),
            ..Default::default()
        };
    }

    pub(super) fn advance_weapons(&mut self) {
        let active: Vec<_> = self
            .entities
            .iter()
            .filter_map(|(&id, entity)| entity.body().combat.weapon.active().then_some(id))
            .collect();
        if active.is_empty() {
            return;
        }
        let walls = self.walls();
        let mut hits = Vec::new();
        let mut jobs = Vec::new();
        for id in active {
            let attacker = &self.entities[&id];
            let body = attacker.body();
            let position = body.position;
            let stroke = body.combat.weapon.stroke.as_ref().unwrap();
            if stroke.started + 1 == self.tick || stroke.returning {
                let state = &mut self.entities.get_mut(&id).unwrap().body_mut().combat.weapon;
                let stroke = state.stroke.as_mut().unwrap();
                if stroke.started + 1 == self.tick {
                    stroke.origin = position;
                } else if let Some(mut frame) = stroke.path.pop() {
                    frame.phase = "Return";
                    state.frame = Some(frame.translated(position));
                } else {
                    state.frame = None;
                    state.stroke = None;
                }
                continue;
            }
            let targets: Vec<_> = self
                .entities
                .iter()
                .filter(|(&other, entity)| {
                    other != id
                        && entity.body().combat.health.hp > 0
                        && attacker.can_target(entity.as_ref())
                        && body.in_pasture(&self.map, entity.body().position)
                })
                .map(|(&other, entity)| (other, actor_box(entity.body())))
                .collect();
            let stroke = self
                .entities
                .get_mut(&id)
                .unwrap()
                .body_mut()
                .combat
                .weapon
                .stroke
                .take()
                .unwrap();
            jobs.push((id, position, stroke, targets));
        }
        let solve = |(id, position, mut stroke, targets): (u32, _, Stroke, Vec<_>)| {
            let now = Instant::now();
            let result = stroke.advance(position, &walls, &targets);
            (id, stroke, result, now.elapsed().as_secs_f64() * 1000.)
        };
        // All workers see the same tick's geometry. Commit in actor order,
        // independently of the order in which the sweeps finish.
        let results: Vec<_> = if jobs.len() <= 1 {
            jobs.into_iter().map(solve).collect()
        } else {
            std::thread::scope(|scope| {
                let workers: Vec<_> = jobs
                    .into_iter()
                    .map(|job| scope.spawn(|| solve(job)))
                    .collect();
                workers
                    .into_iter()
                    .map(|worker| worker.join().unwrap())
                    .collect()
            })
        };
        for (id, stroke, result, solve_ms) in results {
            let body = self.entities.get_mut(&id).unwrap().body_mut();
            let state = &mut body.combat.weapon;
            state.solve_ms = Some(solve_ms);
            let strike = stroke.strike;
            let returning = stroke.returning;
            state.stroke = Some(stroke);
            let Ok((frame, contact)) = result else {
                body.combat
                    .report(self.tick, strike.name, "blocked", None, 0);
                body.combat.weapon = Default::default();
                continue;
            };
            state.frame = Some(frame.clone());
            if returning {
                state.fraction = Some(frame.progress);
                state.contact = Some(
                    contact
                        .as_ref()
                        .map_or_else(|| "Clear".into(), |c| c.label.clone()),
                );
                if let Some(other) = contact.as_ref().and_then(|c| c.target) {
                    hits.push((id, other, strike));
                } else {
                    body.combat.report(
                        self.tick,
                        strike.name,
                        if contact.is_some() { "blocked" } else { "miss" },
                        None,
                        0,
                    );
                }
            }
        }
        for (id, other, strike) in hits {
            if !self.entities.contains_key(&other) {
                continue;
            }
            let source = self.entities[&id].body();
            let target = &self.entities[&other];
            let victim = target.body();
            if victim.combat.health.hp == 0 || source.combat.health.hp == 0 {
                continue;
            }
            if source.team.is_some() && source.team == victim.team {
                self.entities
                    .get_mut(&id)
                    .unwrap()
                    .body_mut()
                    .combat
                    .report(self.tick, strike.name, "blocked", Some(other), 0);
                continue;
            }
            if !target.kind().practice()
                && (self.map.safe(source.position) || self.map.safe(victim.position))
            {
                self.entities
                    .get_mut(&id)
                    .unwrap()
                    .body_mut()
                    .combat
                    .report(self.tick, strike.name, "protected", Some(other), 0);
                continue;
            }
            let direction = sub(victim.position, source.position);
            let critical = dot(direction, forward(victim.yaw)) > 0.
                || rand::random_range(0..100)
                    < source.derived().map_or(0, |stats| stats.critical_percent);
            let amount = self.resolve_hit(id, other, strike.damage, critical, 1);
            if amount > 0 {
                self.knockback(other, direction, strike.push);
            }
            let combat = &mut self.entities.get_mut(&id).unwrap().body_mut().combat;
            combat.report(self.tick, strike.name, "hit", Some(other), amount);
            if let Some(action) = &mut combat.last_action {
                action.damage_type = Some(strike.damage.kind);
                action.critical = critical;
            }
        }
    }

    pub(super) fn physics_debug(&self) -> PhysicsDebug {
        PhysicsDebug {
            walls: self.walls(),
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
