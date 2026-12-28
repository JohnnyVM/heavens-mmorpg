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
use std::collections::VecDeque;
use std::sync::LazyLock;
use std::time::Instant;
use tokio::sync::oneshot;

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
    pub(super) fn reachable(self) -> bool {
        (self.height - SHOULDER).abs() <= 0.4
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

struct Plan {
    frames: VecDeque<Frame>,
    contact: String,
    fraction: f64,
    target: Option<u32>,
    solve_ms: f64,
}

#[derive(Default)]
pub(super) struct Preview {
    job: Option<oneshot::Receiver<Result<Plan, &'static str>>>,
    plan: Option<Plan>,
    strike: Option<Strike>,
    frame: Option<Frame>,
}

impl Preview {
    pub fn active(&self) -> bool {
        self.job.is_some() || self.plan.as_ref().is_some_and(|p| !p.frames.is_empty())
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
        let [w, _, y, _] = pose.rotation;
        let center = [
            pose.grip[0] - 2. * w * y * self.half[2],
            pose.grip[1],
            pose.grip[2] - (w * w - y * y) * self.half[2],
        ];
        Ok(Frame {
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
// The current preview uses a 600 ms stroke for all four melee attacks.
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

    fn motion(&self, dy: f64, start: Pose, end: Pose) -> Result<Motion, &'static str> {
        Motion::new(
            vector(self.half),
            vector([0., dy, -GRIP - self.half[2]]),
            start,
            end,
        )
    }
}

impl Piece {
    fn overlaps(&self, b: &Hitbox, yaw: f32, height: f32, start: &Pose, end: &Pose) -> bool {
        let (sin, cos) = f64::from(yaw).sin_cos();
        let [x, z] = self.center;
        let [a, h, c] = self.half;
        let center = [x * cos + z * sin, -x * sin + z * cos];
        let half = [a * cos.abs() + c * sin.abs(), a * sin.abs() + c * cos.abs()];
        (f64::from(height) - b.center[1]).abs() <= h + b.half[1] + 0.000001
            && [0, 2].into_iter().all(|i| {
                let from = start.pivot[i].sample() + center[i / 2];
                let to = end.pivot[i].sample() + center[i / 2];
                let extent = half[i / 2] + b.half[0].hypot(b.half[2]);
                from.min(to) - extent <= b.center[i] && b.center[i] <= from.max(to) + extent
            })
    }
}

fn solve(
    profile: &Sweep,
    aim: Slash,
    start: [f32; 2],
    step: [f32; 2],
    walls: Vec<Hitbox>,
    targets: Vec<(u32, Hitbox)>,
) -> Result<Plan, &'static str> {
    let now = Instant::now();
    let pivot = shoulder(start, aim.yaw);
    let offset = [pivot[0] - start[0] as f64, 0., pivot[2] - start[1] as f64];
    let next = |ticks: f64| {
        vector([
            pivot[0] + step[0] as f64 * ticks,
            pivot[1],
            pivot[2] + step[1] as f64 * ticks,
        ])
    };
    let dy = aim.height as f64 - pivot[1];
    let weapon = WeaponMotion::new(
        profile.motion(
            dy,
            Pose {
                pivot: next(0.),
                rotation: slash_rotation(aim.yaw, -1),
            },
            Pose {
                pivot: next(1.),
                rotation: slash_rotation(aim.yaw, 1),
            },
        )?,
        vector([0., dy, -GRIP]),
    );
    let mut target = None;
    let mut contact = "Clear".to_string();
    let mut frames = VecDeque::new();
    let mut begin = Scalar::from(0);
    let mut from = weapon.body().pose(&begin);
    for piece in &profile.pieces {
        let end = Scalar::from_sample(piece.end).unwrap();
        let to = weapon.body().pose(&end);
        let mut hit = None;
        let mut motion = None;
        // Test terrain first so it wins an exact tie in this preview.
        for (id, box_) in walls
            .iter()
            .map(|b| (None, b))
            .chain(targets.iter().map(|(id, b)| (Some(*id), b)))
        {
            if !piece.overlaps(box_, aim.yaw, aim.height, &from, &to) {
                continue;
            }
            if motion.is_none() {
                motion = Some(profile.motion(dy, from.clone(), to.clone())?);
            }
            if let Some(time) = first_contact(motion.as_ref().unwrap(), &box_.motion()) {
                if hit.as_ref().is_none_or(|first| time < *first) {
                    hit = Some(time);
                    target = id;
                    contact.clone_from(&box_.label);
                }
            }
        }
        let t = if let Some(time) = &hit {
            &begin + &(&(&end - &begin) * &time.exact_value())
        } else {
            end.clone()
        };
        let (pivot, pose) = weapon.sample_world(&Time::at(t.clone()))?;
        frames.push_back(profile.frame(
            "Swing",
            t.sample(),
            pivot.map(|v| v.sample()),
            pose,
            offset,
        )?);
        if hit.is_some() {
            break;
        }
        from = to;
        begin = end;
    }
    let last = frames.back_mut().unwrap();
    last.phase = "Contact";
    let fraction = last.progress;
    // Replay the checked world poses, without a second sweep or another
    // hit at the turnaround. The first frame is the original starting pose.
    let mut returning: Vec<_> = frames.iter().rev().skip(1).cloned().collect();
    for pose in &mut returning {
        pose.phase = "Return";
    }
    frames.extend(returning);
    let (pivot, pose) = weapon.sample_world(&Time::at(0.into()))?;
    frames.push_back(profile.frame("Ready", 0., pivot.map(|v| v.sample()), pose, offset)?);
    Ok(Plan {
        frames,
        fraction,
        target,
        contact,
        solve_ms: now.elapsed().as_secs_f64() * 1000.,
    })
}

impl Instance {
    fn preview_walls(&self) -> Vec<Hitbox> {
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

    pub(super) fn start_preview(&mut self, id: u32, aim: Option<Slash>, strike: Strike) {
        let body = self.entities[&id].body();
        let aim = aim.unwrap_or(Slash {
            yaw: body.yaw,
            height: 1.2,
        });
        let start = body.position;
        let delta = body.requested_step(self.tick);
        let step = super::physics::move_body(body, &self.map, &self.entities, delta, Some(id));
        let step = [step[0] - start[0], step[1] - start[1]];
        let walls = self.preview_walls();
        let targets = self
            .entities
            .iter()
            .filter(|(other, e)| {
                **other != id
                    && e.body().combat.health.hp > 0
                    && self.entities[&id].can_target(e.as_ref())
                    && body.in_pasture(&self.map, e.body().position)
            })
            .map(|(&other, e)| (other, actor_box(e.body())))
            .collect();
        let weapon = strike.weapon;
        let (tx, rx) = oneshot::channel();
        tokio::task::spawn_blocking(move || {
            let _ = tx.send(solve(sweep(weapon), aim, start, step, walls, targets));
        });
        let body = self.entities.get_mut(&id).unwrap().body_mut();
        let preview = body.preview.as_mut().unwrap();
        preview.job = Some(rx);
        preview.plan = None;
        preview.frame = None;
        preview.strike = Some(strike);
        body.combat.report(self.tick, "melee", "swing", None, 0);
    }

    pub(super) fn advance_preview(&mut self) {
        let mut hits = Vec::new();
        for (&id, entity) in &mut self.entities {
            let body = entity.body_mut();
            let Some(preview) = &mut body.preview else {
                continue;
            };
            if let Some(job) = &mut preview.job {
                let result = match job.try_recv() {
                    Ok(result) => result,
                    Err(oneshot::error::TryRecvError::Empty) => continue,
                    Err(oneshot::error::TryRecvError::Closed) => Err("solver failed"),
                };
                preview.job = None;
                match result {
                    Ok(plan) => preview.plan = Some(plan),
                    Err(message) => {
                        eprintln!("Physics preview: {message}");
                        body.combat.report(self.tick, "melee", "blocked", None, 0);
                        preview.strike = None;
                    }
                }
            }
            let Some(plan) = &mut preview.plan else {
                continue;
            };
            let Some(frame) = plan.frames.pop_front() else {
                if preview
                    .frame
                    .as_ref()
                    .is_some_and(|f| f.position != body.position)
                {
                    preview.frame = None;
                }
                continue;
            };
            body.position = frame.position;
            if frame.phase == "Contact" {
                if let Some(strike) = preview.strike.take() {
                    if let Some(other) = plan.target {
                        hits.push((id, other, strike));
                    } else {
                        body.combat.report(
                            self.tick,
                            strike.name,
                            if plan.contact == "Clear" {
                                "miss"
                            } else {
                                "blocked"
                            },
                            None,
                            0,
                        );
                    }
                }
            }
            preview.frame = Some(frame);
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

    pub(super) fn preview_debug(&self) -> PhysicsDebug {
        PhysicsDebug {
            walls: self.preview_walls(),
            actors: self
                .entities
                .iter()
                .filter(|(_, e)| e.body().combat.health.hp > 0)
                .map(|(&id, e)| {
                    let body = e.body();
                    let preview = body.preview.as_ref();
                    let plan = preview.and_then(|p| p.plan.as_ref());
                    ActorDebug {
                        id,
                        body: actor_box(body),
                        frame: preview.and_then(|p| p.frame.clone().or_else(|| ready_pose(body))),
                        solving: preview.is_some_and(|p| p.job.is_some()),
                        contact: plan.map(|p| p.contact.clone()),
                        fraction: plan.map(|p| p.fraction),
                        solve_ms: plan.map(|p| p.solve_ms),
                    }
                })
                .collect(),
        }
    }
}
